// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The rig of the `egl_open_frame_*` tests
//! (docs/notes/egl-open-frame-across-make-current.md, section 5): the real
//! EGL, the real GL core and the real PowerVR back end over a host OSAL that
//! records. Two contexts, A with a pbuffer and B with a window, of one share
//! group unless asked otherwise.
//!
//! The "GPU" draws nothing. A kick is kept with the words of its control
//! stream, and it completes when something waits for it (or when the test
//! says so), so a test sees which kicks were submitted, in which order, what
//! each holds and what waited for what. The command generators of the driver
//! (C) are stood in for as in tests/es3_mrt4_pvr.rs; an index list is always
//! four words here, so the draws of a kick can be read back from its stream
//! ([`Kick::draws`]: the vertex count of each).
//!
//! What it cannot show: pixels. Two runs "draw the same" here when their
//! kicks hold the same draws in the same order into the same target with
//! the same background clear and load.

#![allow(dead_code)]
/* the stand-ins take the C generators' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard};

use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::render::{PvrRenderKick, PvrRenderStatic};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_QUERY_PVR_PARTIAL_RENDER, OSAL_QUERY_RENDER_STATIC};
use yakogl::pvr::backend::*;
use yakogl::pvr::ffi::*;

/* ---- the platform ------------------------------------------------------------ */

const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];
/// Where a window's buffer is mapped (`map_phys`), clear of the pool.
const WINDOW_BASE: u64 = HEAP_GENERAL_BASE + 0x3000_0000;

struct Alloc {
    /// u64 backing: every u32 view of it is aligned. Kept after a free: a
    /// kick recorded before it may still be read by the test.
    mem: Box<[u64]>,
    size: usize,
}

/// One kick as the OSAL received it.
#[derive(Clone, Debug)]
pub struct Kick {
    pub fence: i64,
    /// `PvrRenderKick::ctx`: the context the frame began in.
    pub ctx: u32,
    pub width: u32,
    pub height: u32,
    /// The vertex count of each index list of the control stream, in order:
    /// the application's draws and the back end's own quads (4 vertices).
    pub draws: Vec<u32>,
    /// The fragment-side registers that say how the frame starts and what
    /// it stores, less the addresses of per-frame memory.
    pub k: PvrRenderKick,
}

/// What a kick draws, less the addresses of per-frame memory: its target
/// (size and the PBE words, which hold the target's address), how the
/// frame starts (the background object's values, the clear registers, the
/// depth/stencil load and store), and its index lists in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub size: (u32, u32, u32),
    pub draws: Vec<u32>,
    pub pbe: [[u64; 2]; 4],
    pub num_rt: u32,
    pub clear: [u32; 4],
    pub bgobj: (u32, u32),
    pub isp: (u32, u32, u32),
    pub zlsctl: u64,
    pub flags: u32,
}

impl Kick {
    pub fn shape(&self) -> Shape {
        let f = &self.k.frag;
        let mut pbe = [[0u64; 2]; 4];
        for (o, w) in pbe.iter_mut().zip(f.pbe_word.iter()) {
            *o = *w;
        }
        Shape {
            size: (self.width, self.height, self.k.samples),
            draws: self.draws.clone(),
            pbe,
            num_rt: f.num_rt,
            clear: f.usc_clear_register,
            bgobj: (f.isp_bgobjdepth, f.isp_bgobjvals),
            isp: (f.isp_aa, f.isp_ctl, f.usc_pixel_output_ctrl),
            zlsctl: f.isp_zlsctl,
            flags: f.cmd_flags,
        }
    }
}

/// What the OSAL saw, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ev {
    Submit(i64),
    Wait(i64),
    /// A free reached the OSAL: the block's address, and the kick the OSAL
    /// keeps the block for (`pvr_backend_free_fence` of the last kick
    /// submitted, as src/osal/zephyr.c tags it with the pool's reclaim on).
    Free {
        gpu: u64,
        tag: i64,
    },
}

#[derive(Default)]
struct Platform {
    bump: [u64; 3],
    windows: u64,
    allocs: BTreeMap<u64, Alloc>,
    fence: i64,
    completed: i64,
    kicks: Vec<Kick>,
    events: Vec<Ev>,
    /// Allocations of this size are refused once (0: none).
    refuse_bytes: usize,
    /// Allocations of this size get no CPU view once (0: none).
    blind_bytes: usize,
    /// Allocations served.
    served: u32,
    log: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_init(_arg: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let Some(h) = HEAPS.iter().position(|&b| b == heap_base) else { return -22 };
    with_platform(|p| {
        if size == 0 || size > 1 << 30 {
            return -12;
        }
        if p.refuse_bytes == size {
            p.refuse_bytes = 0;
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = heap_base + 0x1000 + p.bump[h];
        p.bump[h] += (size as u64).div_ceil(4096) * 4096;
        let impl_ = mem.as_mut_ptr() as *mut c_void;
        let cpu = if p.blind_bytes == size { core::ptr::null_mut() } else { impl_ };
        if cpu.is_null() {
            p.blind_bytes = 0;
        }
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_ } };
        p.allocs.insert(gpu, Alloc { mem, size });
        p.served += 1;
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { &mut *mem };
    if !m.impl_.is_null() {
        let last = with_platform(|p| p.fence);
        let tag = i64::from(pvr_backend_free_fence(last as u32));
        with_platform(|p| p.events.push(Ev::Free { gpu: m.gpu, tag }));
    }
    *m = OsalGpuMem { cpu: core::ptr::null_mut(), gpu: 0, phys: 0, size: 0, impl_: core::ptr::null_mut() };
    0
}

/// A window's buffer: the application's memory, at an address of its own.
unsafe extern "C" fn p_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        let gpu = WINDOW_BASE + p.windows;
        p.windows += (size as u64).div_ceil(4096) * 4096;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu: phys as *mut c_void, gpu, phys, size, impl_: core::ptr::null_mut() } };
        0
    })
}

/// Where the platform keeps an allocation's bytes: its CPU view, or, for
/// one made without a view ([`blind_alloc`]), the block behind it.
fn store(m: &OsalGpuMem) -> *mut u8 {
    (if m.cpu.is_null() { m.impl_ } else { m.cpu }) as *mut u8
}

unsafe extern "C" fn p_gpu_write(mem: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    let at = store(&m);
    if at.is_null() || off.checked_add(n).is_none_or(|e| e > m.size) {
        return -22;
    }
    // SAFETY: inside the allocation (checked above).
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, at.add(off), n) };
    0
}

unsafe extern "C" fn p_gpu_read(mem: *mut OsalGpuMem, off: usize, dst: *mut c_void, n: usize) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    let at = store(&m);
    if at.is_null() || off.checked_add(n).is_none_or(|e| e > m.size) {
        return -22;
    }
    // SAFETY: inside the allocation (checked above).
    unsafe { core::ptr::copy_nonoverlapping(at.add(off) as *const u8, dst as *mut u8, n) };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

const W_TERM: u32 = 0xE000_0000;
const W_INDEX: u32 = 0xC000_0000;

/// The vertex counts of the index lists of the control stream at `base`.
fn stream_draws(p: &Platform, base: u64) -> Vec<u32> {
    let Some((&start, a)) = p.allocs.range(..=base).next_back() else { panic!("no stream at {base:#x}") };
    let words = a.mem.as_ptr() as *const u32;
    let n = a.size / 4;
    let mut i = ((base - start) / 4) as usize;
    let mut draws = Vec::new();
    while i < n {
        // SAFETY: inside the allocation.
        let w = unsafe { *words.add(i) };
        i += match w & 0xFF00_0000 {
            0xA000_0000 => 2,
            0xB000_0000 => 3,
            0xB100_0000 => 5,
            W_INDEX => {
                // SAFETY: an index list is four words (the stand-in below).
                draws.push(unsafe { *words.add(i + 2) });
                4
            }
            W_TERM => return draws,
            _ => panic!("word {w:#x} at {i} of the control stream is no stand-in's"),
        };
    }
    panic!("the control stream has no terminate");
}

/// The "GPU" draws nothing: the kick is kept, and completes when waited for.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<PvrRenderKick>() {
        return -22;
    }
    // SAFETY: a PvrRenderKick (the length says so).
    let k = unsafe { *(kick as *const PvrRenderKick) };
    with_platform(|p| {
        p.fence += 1;
        let draws = stream_draws(p, k.geom.vdm_ctrl_stream_base);
        p.kicks.push(Kick { fence: p.fence, ctx: k.ctx, width: k.width, height: k.height, draws, k });
        p.events.push(Ev::Submit(p.fence));
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        assert!(fence <= p.fence, "a wait for kick {fence}, which was never submitted (last {})", p.fence);
        p.events.push(Ev::Wait(fence));
        p.completed = p.completed.max(fence);
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed)
}

unsafe extern "C" fn p_present(_mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    0
}

/// The driver's partial-render knob as the OSAL answers it; -1: it does not.
static PR_KNOB: AtomicI32 = AtomicI32::new(-1);

/// What the next back end init is told of the driver's partial-render knob
/// (`None`: an OSAL that does not answer the query).
pub fn set_driver_pr_knob(on: Option<bool>) {
    PR_KNOB.store(on.map_or(-1, i32::from), Ordering::Relaxed);
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    let knob = PR_KNOB.load(Ordering::Relaxed);
    if what == OSAL_QUERY_PVR_PARTIAL_RENDER && out_sz == size_of::<u32>() && knob >= 0 {
        // SAFETY: the caller's buffer is a u32 (the size says so).
        unsafe { *(out as *mut u32) = knob as u32 };
        return 0;
    }
    if what != OSAL_QUERY_RENDER_STATIC || out_sz != size_of::<PvrRenderStatic>() {
        return -22;
    }
    let st = PvrRenderStatic {
        eot_doutu_src0: 0x1234,
        event_pixel_pds_info: 0x55,
        eot_doutu_src0_n: [0, 0x1001, 0x1002, 0x1003, 0x1004],
        event_pixel_pds_info_n: [0, 0x61, 0x62, 0x63, 0x64],
        eot_doutu_src0_tb_n: [0, 0x2001, 0x2002, 0x2003, 0x2004],
        event_pixel_pds_info_tb_n: [0, 0x71, 0x72, 0x73, 0x74],
        eot_doutu_src0_tb4_k: [0, 0x2004, 0x3002, 0x3003],
        tile_buffer_gpu: [
            HEAP_GENERAL_BASE + 0x3E00_0000,
            HEAP_GENERAL_BASE + 0x3E00_8000,
            HEAP_GENERAL_BASE + 0x3E01_0000,
        ],
        border_gpu: HEAP_GENERAL_BASE + 0x3F00_0000,
        heap_base: HEAPS,
    };
    // SAFETY: the caller's buffer is a PvrRenderStatic (the size says so).
    unsafe { *(out as *mut PvrRenderStatic) = st };
    0
}

/// The library logs every line as `log("%s", line)` (`osal::log_str`).
unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: the library passes a NUL-terminated line.
    let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
    with_platform(|p| p.log.push(s));
}

type LogFn = unsafe extern "C" fn(*const c_char, ...);

fn osal() -> &'static OsalOps {
    // SAFETY: see p_log2: the library only ever calls it with ("%s", line).
    let log = unsafe { core::mem::transmute::<unsafe extern "C" fn(*const c_char, *const c_char), LogFn>(p_log2) };
    Box::leak(Box::new(OsalOps {
        init: Some(p_init),
        shutdown: None,
        gpu_alloc: Some(p_gpu_alloc),
        gpu_free: Some(p_gpu_free),
        mmu_map: None,
        map_phys: Some(p_map_phys),
        gpu_write: Some(p_gpu_write),
        gpu_read: Some(p_gpu_read),
        cache_flush: Some(p_cache),
        cache_invd: Some(p_cache),
        submit: Some(p_submit),
        wait: Some(p_wait),
        completed: Some(p_completed),
        reg_read: None,
        reg_write: None,
        query: Some(p_query),
        log: Some(log),
        wait_vblank: None,
        present: Some(p_present),
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    }))
}

/* ---- the PowerVR's command generators (driver/src/pvr, C), stood in for -------
 * Each writes words of the count the backend expects and returns it; the
 * stand-ins of tests/es3_mrt4_clear_pvr.rs, with a four-word index list. */

#[no_mangle]
unsafe extern "C" fn pvr_ppp_build_block(
    _input: *const c_void,
    _st: *const c_void,
    out: *mut u32,
    out_count: *mut u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: the backend's buffer holds a PPP block (12 words here).
    unsafe {
        for i in 0..12 {
            *out.add(i) = 0x5050_5000 | i as u32;
        }
        *out_count = 12;
    }
    12
}

#[no_mangle]
unsafe extern "C" fn pvr_ppp_build_terminate_block(
    w: u32,
    h: u32,
    out: *mut u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: room for the terminate block.
    unsafe { core::ptr::copy_nonoverlapping([0x7E7E_0000, w, h].as_ptr(), out, 3) };
    3
}

#[no_mangle]
unsafe extern "C" fn pvr_isp_build_scissor_word(
    xmin: u32,
    xmax: u32,
    ymin: u32,
    ymax: u32,
    out: *mut u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: room for the two scissor words.
    unsafe { core::ptr::copy_nonoverlapping([(xmin << 16) | xmax, (ymin << 16) | ymax].as_ptr(), out, 2) };
    2
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_ppp_state(dw: *mut u32, addr: u64, n: u32, _why: *mut PvrVdmFieldRefusal) -> i32 {
    // SAFETY: room for the words.
    unsafe { core::ptr::copy_nonoverlapping([0xA000_0000 | n, addr as u32].as_ptr(), dw, 2) };
    2
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_pds_state(
    dw: *mut u32,
    ps: *const PvrVdmPdsState,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: the backend's state.
    let ps = unsafe { *ps };
    // SAFETY: room for the words.
    unsafe { core::ptr::copy_nonoverlapping([0xB000_0000, ps.pds_data_offset, ps.pds_code_offset].as_ptr(), dw, 3) };
    3
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_vdm_state(
    dw: *mut u32,
    vs: *const PvrVdmVsState,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: the backend's state.
    let v = unsafe { *vs };
    let w = [0xB100_0000, v.vs_pds_data_offset, v.vs_pds_code_offset, v.vs_output_size_bytes, v.vs_input_size_bytes];
    // SAFETY: room for the words.
    unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), dw, 5) };
    5
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_index_list(
    dw: *mut u32,
    topology: u32,
    addr: u64,
    count: u32,
    why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: as the instanced emitter.
    unsafe { pvr_vdm_emit_index_list_instanced(dw, topology, addr, count, 0, 2, why) }
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_index_list_instanced(
    dw: *mut u32,
    topology: u32,
    addr: u64,
    count: u32,
    instance_count: u32,
    _index_size: u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    /* always four words, so a test can walk the stream */
    let w = [W_INDEX | topology, addr as u32, count, instance_count];
    // SAFETY: room for an index list (four words).
    unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), dw, w.len()) };
    w.len() as i32
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_terminate(dw: *mut u32) -> u32 {
    // SAFETY: room for one word.
    unsafe { *dw = W_TERM };
    1
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_kick_usc_program(
    fs_usc_exec_offset: u64,
    fs_temps: u32,
    _sample_rate: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderKickUscInfo,
) -> i32 {
    // SAFETY: the backend's buffers (8 data words, 1 code word) and record.
    unsafe {
        for i in 0..8 {
            *data_out.add(i) = 0x4B00_0000 | i as u32;
        }
        *data_out = fs_usc_exec_offset as u32;
        *code_out = fs_temps;
        *info = PvrPdsRenderKickUscInfo { data_size_dw: 8, code_size_dw: 1, doutu_offset: 0 };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_color_upload_program(
    color_buf_addr: u64,
    dma_dword_count: u32,
    _dest_offset: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderColorUploadInfo,
) -> i32 {
    // SAFETY: the backend's buffers and record.
    unsafe {
        core::ptr::copy_nonoverlapping([color_buf_addr as u32, dma_dword_count, 0].as_ptr(), data_out, 3);
        core::ptr::copy_nonoverlapping([0x0C0C_0000, 0].as_ptr(), code_out, 2);
        *info = PvrPdsRenderColorUploadInfo { data_size_dw: 3, code_size_dw: 2, temps_used: 1 };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_vertex_program_ids_base(
    _vs_usc_exec_offset: u64,
    _vs_temps: u32,
    streams: *const PvrPdsVertexStream,
    num_streams: u32,
    _has_slc_mcu_cache_controls: i32,
    _vertex_id_reg: u32,
    _instance_id_reg: u32,
    _instance_id_base: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderVertexInfo,
) -> i32 {
    let n = num_streams as usize;
    // SAFETY: the backend's streams, buffers (8 data words a stream, n + 2
    // code words) and record.
    unsafe {
        for i in 0..n {
            let s = *streams.add(i);
            let w = [s.address as u32, (s.address >> 32) as u32, s.stride, s.dma_size, s.dst_reg, s.per_instance, 0, 0];
            core::ptr::copy_nonoverlapping(w.as_ptr(), data_out.add(8 * i), 8);
        }
        for i in 0..n + 2 {
            *code_out.add(i) = 0x7C00_0000 | i as u32;
        }
        *info = PvrPdsRenderVertexInfo {
            data_size_dw: 8 * n as u32,
            code_size_dw: n as u32 + 2,
            temps_used: 1,
            ..Default::default()
        };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_coeff_program(
    _uses_w: i32,
    _uses_z: i32,
    _uses_pntc: i32,
    _varyings: *const c_void,
    num_varyings: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsCoeffInfo,
) -> i32 {
    let (nd, nc) = (2 * (num_varyings + 2) + 2, num_varyings + 2);
    // SAFETY: the backend's buffers and record.
    unsafe {
        for i in 0..nd as usize {
            *data_out.add(i) = 0xC0EF_0000 | i as u32;
        }
        for i in 0..nc as usize {
            *code_out.add(i) = 0xC0DE_0000 | i as u32;
        }
        *info = PvrPdsCoeffInfo { data_size_dw: nd, code_size_dw: nc, ..Default::default() };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_dma_program(
    kicks: *const PvrPdsDmaKick,
    num_kicks: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderColorUploadInfo,
) -> i32 {
    // SAFETY: the backend's kicks, buffers and record.
    unsafe {
        for i in 0..num_kicks as usize {
            let k = *kicks.add(i);
            core::ptr::copy_nonoverlapping(
                [k.address as u32, k.dwords, k.dest_offset].as_ptr(),
                data_out.add(3 * i),
                3,
            );
            *code_out.add(i) = 0xD0A0_0000 | i as u32;
        }
        *code_out.add(num_kicks as usize) = 0;
        *info = PvrPdsRenderColorUploadInfo { data_size_dw: 3 * num_kicks, code_size_dw: num_kicks + 1, temps_used: 1 };
    }
    0
}

/// The generator's real data layout is the driver's (pinned by
/// tests/pvr_render_rt4.rs and tests/pvr_eot_words_pin.rs); this one keeps
/// what the back end asked for: `num_rt` pairs of emit words.
#[no_mangle]
unsafe extern "C" fn pvr_pds_generate_pixel_event_tq(
    _doutu_src0: u64,
    emit_words: *const u32,
    _num_rt: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    data_size_dw: *mut u32,
    code_size_dw: *mut u32,
) -> i32 {
    // SAFETY: the backend's emit words (2 * num_rt), buffers and sizes.
    unsafe {
        core::ptr::copy_nonoverlapping([*emit_words, *emit_words.add(1), 0, 0].as_ptr(), data_out, 4);
        core::ptr::copy_nonoverlapping([0x0E0E_0000, 0].as_ptr(), code_out, 2);
        *data_size_dw = 4;
        *code_size_dw = 2;
    }
    0
}

/* ---- what the tests read ------------------------------------------------------- */

pub fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

/// Every kick submitted since the last [`forget`].
pub fn kicks() -> Vec<Kick> {
    with_platform(|p| p.kicks.clone())
}

/// Every event since the last [`forget`].
pub fn events() -> Vec<Ev> {
    with_platform(|p| p.events.clone())
}

/// The index lists of a kick's control stream, in order: each list's GPU
/// address (lists lie in the general heap, whose low word the stand-in
/// keeps) and its vertex count.
pub fn index_lists(k: &Kick) -> Vec<(u64, u32)> {
    with_platform(|p| {
        let base = k.k.geom.vdm_ctrl_stream_base;
        let (&start, a) = p.allocs.range(..=base).next_back().expect("the kick's control stream");
        let words = a.mem.as_ptr() as *const u32;
        let mut i = ((base - start) / 4) as usize;
        let mut lists = Vec::new();
        loop {
            assert!(i < a.size / 4, "the control stream has no terminate");
            // SAFETY: inside the allocation.
            let w = unsafe { *words.add(i) };
            i += match w & 0xFF00_0000 {
                0xA000_0000 => 2,
                0xB000_0000 => 3,
                0xB100_0000 => 5,
                W_INDEX => {
                    // SAFETY: an index list is four words (the stand-in).
                    let (lo, n) = unsafe { (*words.add(i + 1), *words.add(i + 2)) };
                    lists.push((HEAP_GENERAL_BASE | u64::from(lo), n));
                    4
                }
                W_TERM => return lists,
                _ => panic!("word {w:#x} at {i} of the control stream is no stand-in's"),
            };
        }
    })
}

/// `n` 16-bit indices at GPU address `gpu`, as the platform's memory holds
/// them now (a freed block keeps its bytes).
pub fn read_u16s(gpu: u64, n: usize) -> Vec<u16> {
    with_platform(|p| {
        let (&start, a) = p.allocs.range(..=gpu).next_back().expect("an allocation at the address");
        let off = (gpu - start) as usize;
        assert!(off + n * 2 <= a.size, "{n} indices at {gpu:#x} lie inside the allocation");
        // SAFETY: inside the allocation, whose u64 backing aligns a u16 at
        // an even offset.
        (0..n)
            .map(|i| unsafe { ((a.mem.as_ptr() as *const u8).add(off + i * 2) as *const u16).read_unaligned() })
            .collect()
    })
}

/// Start a new record: the kicks and events so far are dropped.
pub fn forget() {
    with_platform(|p| {
        p.kicks.clear();
        p.events.clear();
    });
}

/// The last fence submitted, and the last completed.
pub fn fences() -> (i64, i64) {
    with_platform(|p| (p.fence, p.completed))
}

/// The GPU finishes every kick submitted.
pub fn complete_all() {
    with_platform(|p| p.completed = p.fence);
}

/// Allocations the OSAL has served.
pub fn allocations() -> u32 {
    with_platform(|p| p.served)
}

/// Is kick `fence` among the events, and where.
pub fn submit_at(ev: &[Ev], fence: i64) -> Option<usize> {
    ev.iter().position(|e| *e == Ev::Submit(fence))
}

/// The next allocation of exactly `bytes` is refused, once.
pub fn refuse_alloc(bytes: usize) {
    with_platform(|p| p.refuse_bytes = bytes);
}

/// The size [`refuse_alloc`] still waits for (0: its refusal happened, or
/// none was asked for).
pub fn allocation_refusals_left() -> usize {
    with_platform(|p| p.refuse_bytes)
}

/// The next allocation of exactly `bytes` has no CPU view, once: the
/// library reaches its bytes through the platform's write and read only (a
/// board whose GPU memory is not mapped for the CPU).
pub fn blind_alloc(bytes: usize) {
    with_platform(|p| p.blind_bytes = bytes);
}

/// Frames parked, taken up again, and submitted for a dependent, so far.
pub fn parked_counters() -> (u32, u32, u32) {
    let (mut parks, mut resumes, mut submits) = (0, 0, 0);
    // SAFETY: three valid out-parameters.
    unsafe { pvr_backend_parked_counters(&mut parks, &mut resumes, &mut submits) };
    (parks, resumes, submits)
}

/* ---- EGL: two contexts ------------------------------------------------------------ */

/// The page texture's side, the window's and the pbuffer's: a kick's size
/// says which target it renders.
pub const PAGE: u32 = 64;
pub const WINDOW: u32 = 32;
pub const PBUFFER: u32 = 16;
/// The vertices of a quad the back end records itself (a frame's colour
/// load, a depth/stencil initialisation, a clear quad): no test draws 6.
pub const QUAD: u32 = 6;

static SERIAL: Mutex<()> = Mutex::new(());

/// EGL brought up for one test: context A current on its pbuffer.
pub struct Rig {
    pub dpy: EGLDisplay,
    pub a: EGLContext,
    pub b: EGLContext,
    pub sa: EGLSurface,
    pub sb: EGLSurface,
    /// `PvrRenderKick::ctx` of A's and B's frames.
    pub id_a: u32,
    pub id_b: u32,
    _pixels: Vec<u8>,
    _win: Box<GlesNativeWindow>,
    _serial: MutexGuard<'static, ()>,
}

/// What a test asks of the rig.
#[derive(Clone, Copy)]
pub struct Setup {
    /// `egl_set_open_frame_parks`.
    pub parks: bool,
    /// B shares A's objects.
    pub shared: bool,
    /// B's window is double-buffered by EGL (else rendered in place).
    pub back: bool,
    /// The back end's frame sets (`pvr_backend_set_frame_arenas`).
    pub sets: u32,
}

impl Setup {
    pub const PARKS: Setup = Setup { parks: true, shared: true, back: true, sets: 4 };
    pub const TODAY: Setup = Setup { parks: false, shared: true, back: true, sets: 4 };
}

pub fn rig(setup: Setup) -> Rig {
    let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    *PLATFORM.lock().unwrap_or_else(|e| e.into_inner()) = Some(Platform::default());
    let mut pixels = vec![0u8; (WINDOW * WINDOW * 4) as usize + 4096];
    let phys = (pixels.as_mut_ptr() as u64 + 4095) & !4095;
    let mut win = Box::new(GlesNativeWindow {
        phys,
        width: WINDOW,
        height: WINDOW,
        stride_bytes: WINDOW * 4,
        format: GLES_NATIVE_FORMAT_XRGB8888,
    });
    #[rustfmt::skip]
    let cfg_list = [
        EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_DEPTH_SIZE, 16,
        EGL_SURFACE_TYPE, EGL_WINDOW_BIT | EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE,
    ];
    let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
    let pb_list = [EGL_WIDTH, PBUFFER as EGLint, EGL_HEIGHT, PBUFFER as EGLint, EGL_NONE];
    let single = [EGL_RENDER_BUFFER, EGL_SINGLE_BUFFER, EGL_NONE];
    // SAFETY: the tests are serialised; the tables are static or leaked;
    // every pointer passed is live for its call.
    unsafe {
        osal_set_ops(osal());
        yakogl::backend::g_backend = &yakogl_backend_pvr;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(pvr_backend_set_frame_arenas(setup.sets, 1024, 768), 0);
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "{:?}", logs());
        assert_eq!(pvr_backend_init(), 0, "{:?}", logs());
        assert_eq!(egl_set_open_frame_parks(setup.parks as i32), setup.parks as i32);
        let mut cfg = core::ptr::null_mut();
        let mut n = 0;
        assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a config");
        let sa = eglCreatePbufferSurface(dpy, cfg, pb_list.as_ptr());
        let attribs = if setup.back { core::ptr::null() } else { single.as_ptr() };
        let sb = eglCreateWindowSurface(dpy, cfg, &mut *win, attribs);
        assert!(!sa.is_null() && !sb.is_null(), "surfaces: {:#x} {:?}", eglGetError(), logs());
        let a = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_list.as_ptr());
        let share = if setup.shared { a } else { core::ptr::null_mut() };
        let b = eglCreateContext(dpy, cfg, share, ctx_list.as_ptr());
        assert!(!a.is_null() && !b.is_null(), "contexts: {:#x} {:?}", eglGetError(), logs());
        assert_eq!(eglMakeCurrent(dpy, sb, sb, b), 1, "{:?}", logs());
        let id_b = yakogl::gl::context::current_id();
        assert_eq!(eglMakeCurrent(dpy, sa, sa, a), 1, "{:?}", logs());
        let id_a = yakogl::gl::context::current_id();
        glFinish();
        complete_all();
        forget();
        Rig { dpy, a, b, sa, sb, id_a, id_b, _pixels: pixels, _win: win, _serial: serial }
    }
}

impl Rig {
    pub fn to_a(&self) {
        // SAFETY: live handles.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, self.sa, self.sa, self.a) }, 1, "{:?}", logs());
    }

    pub fn to_b(&self) {
        // SAFETY: live handles.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, self.sb, self.sb, self.b) }, 1, "{:?}", logs());
    }

    /// eglSwapBuffers of B's window (B is current).
    pub fn swap_b(&self) {
        // SAFETY: live handles.
        assert_eq!(unsafe { eglSwapBuffers(self.dpy, self.sb) }, 1, "{:?}", logs());
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // SAFETY: live handles; the test holds the serial lock.
        unsafe {
            eglTerminate(self.dpy);
            egl_set_open_frame_parks(0);
            /* the next rig starts the back end and the platform anew */
            pvr_backend_shutdown();
        }
    }
}

/* ---- GL: a page, programs, draws --------------------------------------------------- */

pub fn gl_error() -> GLenum {
    // SAFETY: a plain GL call on the current context.
    unsafe { glGetError() }
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = std::ffi::CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile: {:?}", logs());
        s
    }
}

fn program(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links: {:?}", logs());
        p
    }
}

/* GLSL ES 1.00: the tests run in a build that reports OpenGL ES 2.0
 * (`report-es2`) as well, where a 3.00 source is refused */
const VS: &str = "attribute vec4 p;\nvarying vec2 uv;\nvoid main() { uv = p.xy; gl_Position = p; }\n";
const FS_FLAT: &str = "precision mediump float;\nvarying vec2 uv;\n\
    void main() { gl_FragColor = vec4(uv, 0.5, 1.0); }\n";
const FS_TEX: &str = "precision mediump float;\nuniform sampler2D t;\nvarying vec2 uv;\n\
    void main() { gl_FragColor = texture2D(t, uv); }\n";

/// A program that samples no texture.
pub fn program_flat() -> GLuint {
    program(VS, FS_FLAT)
}

/// A program that samples the 2D texture of unit 0.
pub fn program_tex() -> GLuint {
    let p = program(VS, FS_TEX);
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"t".as_ptr()), 0);
    }
    p
}

/// A vertex buffer of 64 vertices (vec4), bound as attribute 0 of the
/// current context.
pub fn vertices() -> GLuint {
    let v = [0.25f32; 4 * 64];
    let mut b = 0;
    // SAFETY: plain GL calls; `v` is live for the upload.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glBufferData(GL_ARRAY_BUFFER, size_of_val(&v) as GLsizeiptr, v.as_ptr() as *const c_void, GL_STATIC_DRAW);
    }
    use_vertices(b);
    b
}

/// Bind buffer `b` as attribute 0 of the current context.
pub fn use_vertices(b: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(0);
    }
}

/// An RGBA8 texture of `size` x `size`, one level, nearest.
pub fn texture(size: u32) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            size as GLsizei,
            size as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    t
}

/// A framebuffer object of the current context with `tex` as its colour
/// attachment, bound. Framebuffer objects are not shared: each context
/// makes its own for a shared texture.
pub fn fbo(tex: GLuint) -> GLuint {
    let mut f = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
    }
    f
}

/// Draw `n` vertices as triangles with the current program into the bound
/// framebuffer (viewport `size`): a draw a kick's stream shows as `n`.
pub fn draw(n: u32, size: u32) {
    // SAFETY: plain GL calls.
    unsafe {
        glViewport(0, 0, size as GLsizei, size as GLsizei);
        glDrawArrays(GL_TRIANGLES, 0, n as GLsizei);
    }
    assert_eq!(gl_error(), GL_NO_ERROR, "draw of {n}: {:?}", logs());
}

/// The page of the tests: a texture of [`PAGE`], a framebuffer object of
/// the current context on it (bound), a flat program (in use) and the
/// vertices.
pub struct Page {
    pub tex: GLuint,
    pub fbo: GLuint,
    pub flat: GLuint,
    pub vbo: GLuint,
}

pub fn page() -> Page {
    let tex = texture(PAGE);
    let flat = program_flat();
    let vbo = vertices();
    let fbo = fbo(tex);
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(flat) };
    Page { tex, fbo, flat, vbo }
}

/// Clear the bound framebuffer's colour.
pub fn clear() {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
}

/// The kicks that render a target of `size`.
pub fn kicks_of(size: u32) -> Vec<Kick> {
    kicks().into_iter().filter(|k| k.width == size && k.height == size).collect()
}

/// The state most tests start from: A drew `[3]` into the page after a
/// clear and B is current, with the page's vertices bound. With parking on
/// the page is parked; nothing was submitted since the record began.
pub struct Parked {
    pub r: Rig,
    pub pg: Page,
    /// A program that samples unit 0 (shared; B uses it to sample).
    pub tex: GLuint,
}

pub fn parked_page(setup: Setup) -> Parked {
    let r = rig(setup);
    let pg = page();
    let tex = program_tex();
    r.to_b();
    use_vertices(pg.vbo);
    r.to_a();
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(pg.flat);
        glFinish();
    }
    complete_all();
    forget();
    clear();
    draw(3, PAGE);
    r.to_b();
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(pg.flat) };
    if setup.parks {
        assert_eq!(parked_counters(), (1, 0, 0), "the page is parked: {:?}", logs());
        assert!(kicks().is_empty(), "nothing submitted at the switch");
    }
    Parked { r, pg, tex }
}

impl Parked {
    /// The page's kicks so far.
    pub fn page_kicks(&self) -> Vec<Kick> {
        kicks_of(PAGE)
    }

    /// The page's one kick so far, which holds A's first draw.
    pub fn page_kick(&self) -> Kick {
        let k = kicks_of(PAGE);
        assert_eq!(k.len(), 1, "the page was submitted once: {:?}", kicks());
        assert_eq!(k[0].draws, [3]);
        k[0].clone()
    }

    /// A takes the page up again and draws the rest; everything is finished.
    pub fn rest_of_page(&self) {
        self.r.to_a();
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(self.pg.flat);
            glBindFramebuffer(GL_FRAMEBUFFER, self.pg.fbo);
        }
        draw(9, PAGE);
        // SAFETY: plain GL calls.
        unsafe { glFinish() };
    }
}
