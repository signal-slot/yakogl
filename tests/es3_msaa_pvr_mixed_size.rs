// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (BXS-4-64) 4x multisample renderbuffer FBO whose attachments
//! DIFFER IN SIZE (plan #339, item pvr-msaa-mixed-size-tests;
//! docs/notes/es3-msaa-renderbuffers.md, "Host test coverage"), through the
//! GL API over the REAL PowerVR host back end. The rig is the one of
//! tests/es3_msaa_pvr_region.rs.
//!
//! ES 3.0 4.4.4 has no size rule: a 4x FBO with a 64x64 colour and a 32x48
//! depth (and the reverse) is complete; drawing and the resolve are limited
//! to the intersection, the smallest attachment (GL core:
//! `framebuffer::fb_extent` / `clip_to_extent`). The FBO is drawn into and
//! resolved with glBlitFramebuffer into a 1x FBO; the tests check
//!
//! * completeness and the GL errors;
//! * the pixels of the 1x destination: resolved inside the intersection,
//!   untouched outside it;
//! * the submitted 4x kick's size and the memory the "GPU" model wrote: no
//!   write past either attachment's storage.
//!
//! The "GPU" paints memory (it does not rasterise): a 4x kick overwrites its
//! resolve target with the test's paint image, over the kick's own width
//! and height, and a depth-storing kick fills its depth/stencil buffer.
//!
//! HOST-ONLY: the GPU is a stand-in that paints memory; no board was used.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,msaa-fbo --test es3_msaa_pvr_mixed_size
//! ```
//!
//! Not built with `report-es2`.
//!
//! gate: test host-test,gpu-powervr,shaderc-online,msaa-fbo

#![cfg(feature = "msaa-fbo")]
#![cfg(all(
    feature = "host-test",
    feature = "gpu-powervr",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "no-shader-table"),
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
/* the stand-ins take the C generators' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::render::{PvrRenderKick, PvrRenderStatic};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_QUERY_RENDER_STATIC};
use yakogl::pvr::backend::*;
use yakogl::pvr::ffi::*;

/* ---- the platform ------------------------------------------------------------ */

/* The PowerVR's heap layout (src/pvr/backend.rs, HEAP_*_BASE): init refuses
 * a platform that answers another. */
const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];

/// ISP_ZLSCTL.forcezstore: the kick stores its depth/stencil.
const ZLSCTL_FORCEZSTORE: u64 = 1 << 2;

struct Alloc {
    /// u64 backing: every u32 view of it is aligned.
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    bump: [u64; 3],
    allocs: BTreeMap<u64, Alloc>,
    /// Submits so far: the last fence.
    fence: i64,
    /// Completed through this fence while `hold` is set.
    completed_to: i64,
    /// Kicks complete only when waited for (a GPU still busy).
    hold: bool,
    log: Vec<String>,
    /// Every kick submitted, in order.
    kicks: Vec<PvrRenderKick>,
    /// The PBESTATE_STATE_WORD0/1 pairs of each end-of-tile program built
    /// (`pvr_pds_generate_pixel_event_tq`), in order: the kick submitted
    /// next is the one they belong to.
    emits: Vec<Vec<[u32; 2]>>,
    /// The packed RGBA8 colour a 4x kick resolves into its first emit's
    /// surface (the end-of-tile `downscale` store), 0 for none.
    paint: u32,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The ZLS tile (`ZLS_TILE` in src/pvr/backend.rs): a depth/stencil
/// buffer's rows are its width aligned to it, doubled at 4x.
const ZLS_TILE: u32 = 32;

/// The D24S8 word the "GPU" stores at (X, Y) of a depth/stencil buffer, in
/// the buffer's own coordinates (the ISP's 2-by-2 scaled image at 4x): a
/// depth that differs per word in bits 23..0 and a stencil byte (31..24)
/// that differs too, never 0.
fn ds_word(x: u32, y: u32) -> u32 {
    let d = (x * 7 + y * 131 + 5_000) & 0x00ff_ffff;
    let s = ((x * 3 + y * 5) & 0x7f) + 1;
    d | s << 24
}

/// The surface address of a PBESTATE_STATE_WORD0/1 pair (pbestate.h:
/// address_low is address bits 33..2 in word 0, address_high bits 39..34 in
/// word 1's bits 5..0).
fn emit_address(w: [u32; 2]) -> u64 {
    (w[0] as u64) << 2 | ((w[1] & 0x3f) as u64) << 34
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let Some(h) = HEAPS.iter().position(|&b| b == heap_base) else { return -22 };
    with_platform(|p| {
        if size == 0 || size > 1 << 30 {
            return -12;
        }
        /* never-written memory reads as NaN floats and as an unmistakable depth word */
        let mut mem = vec![0xFFC0_0000_FFC0_0000u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = heap_base + 0x1000 + p.bump[h];
        p.bump[h] += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| p.allocs.remove(&m.gpu));
    }
    0
}

unsafe extern "C" fn p_gpu_write(mem: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if m.cpu.is_null() || off.checked_add(n).is_none_or(|e| e > m.size) {
        return -22;
    }
    // SAFETY: inside the allocation (checked above).
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, (m.cpu as *mut u8).add(off), n) };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The "GPU": a kick that stores depth leaves `ds_word` in every word of
/// its depth/stencil buffer, rows the target's ZLS-aligned width (twice that
/// at 4x) apart; a 4x kick writes `paint` over the surface of its first
/// emit, as the PBE's `downscale` store resolves into it.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<PvrRenderKick>() {
        return -22;
    }
    // SAFETY: a PvrRenderKick (the length says so).
    let k = unsafe { *(kick as *const PvrRenderKick) };
    with_platform(|p| {
        p.fence += 1;
        p.kicks.push(k);
        let scale = if k.samples == 4 { 2 } else { 1 };
        let row = (k.width.div_ceil(ZLS_TILE) * ZLS_TILE * scale) as usize;
        let zs = k.frag.isp_zload_store_base;
        let stores = zs != 0 && k.frag.isp_zlsctl & ZLSCTL_FORCEZSTORE != 0;
        if let Some((&base, a)) = p.allocs.range_mut(..=zs).next_back().filter(|_| stores) {
            let off = (zs - base) as usize;
            if off < a.size {
                let first = (a.mem.as_mut_ptr() as *mut u8).wrapping_add(off) as *mut u32;
                // SAFETY: the words from `zs` to the allocation's end.
                let words = unsafe { core::slice::from_raw_parts_mut(first, (a.size - off) / 4) };
                for (i, w) in words.iter_mut().enumerate() {
                    *w = ds_word((i % row) as u32, (i / row) as u32);
                }
            }
        }
        let target = p.emits.last().and_then(|e| e.first()).map_or(0, |&w| emit_address(w));
        let paint = p.paint;
        if k.samples == 4 && paint != 0 && target != 0 {
            if let Some((&base, a)) = p.allocs.range_mut(..=target).next_back() {
                let off = (target - base) as usize;
                let n = (k.height * k.width.next_multiple_of(2)) as usize;
                if off + n * 4 <= a.size {
                    let first = (a.mem.as_mut_ptr() as *mut u8).wrapping_add(off) as *mut u32;
                    // SAFETY: n words from `target`, inside the allocation.
                    unsafe { core::slice::from_raw_parts_mut(first, n) }.fill(paint);
                }
            }
        }
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| p.completed_to = p.completed_to.max(fence));
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| if p.hold { p.completed_to } else { p.fence })
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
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

/// The library logs every line as `log("%s", line)` (`osal::log_str`), so a
/// two-pointer function takes it; on x86-64 and AArch64 Linux a variadic call
/// passes those two arguments as a plain one does.
unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: the library passes a NUL-terminated line.
    let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
    with_platform(|p| p.log.push(s));
}

type LogFn = unsafe extern "C" fn(*const c_char, ...);

/// The platform's table (made once, at run time: the log hook is a cast).
fn osal() -> &'static OsalOps {
    // SAFETY: see p_log2: the library only ever calls it with ("%s", line).
    let log = unsafe { core::mem::transmute::<unsafe extern "C" fn(*const c_char, *const c_char), LogFn>(p_log2) };
    Box::leak(Box::new(OsalOps {
        init: None,
        shutdown: None,
        gpu_alloc: Some(p_gpu_alloc),
        gpu_free: Some(p_gpu_free),
        mmu_map: None,
        map_phys: None,
        gpu_write: Some(p_gpu_write),
        gpu_read: None,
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
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    }))
}

/* ---- the PowerVR's command generators (driver/src/pvr, C), stood in for -------
 * Each writes words of the count the backend expects and returns it; the
 * same stand-ins the backend's unit tests link (src/pvr/backend_tests.rs). */

const W_TERM: u32 = 0xE000_0000;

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
    let mut w = vec![0xC000_0000 | topology];
    if addr != 0 {
        w.push(addr as u32);
    }
    w.push(count);
    if instance_count > 1 {
        w.push(instance_count - 1);
    }
    // SAFETY: room for an index list (at most four words).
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

#[no_mangle]
unsafe extern "C" fn pvr_pds_generate_pixel_event_tq(
    _doutu_src0: u64,
    emit_words: *const u32,
    num_rt: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    data_size_dw: *mut u32,
    code_size_dw: *mut u32,
) -> i32 {
    // SAFETY: the backend passes `num_rt` state pairs.
    let pairs = (0..num_rt as usize).map(|i| unsafe { [*emit_words.add(2 * i), *emit_words.add(2 * i + 1)] });
    let pairs: Vec<[u32; 2]> = pairs.collect();
    with_platform(|p| p.emits.push(pairs));
    // SAFETY: the backend's emit words, buffers and sizes.
    unsafe {
        core::ptr::copy_nonoverlapping([*emit_words, *emit_words.add(1), 0, 0].as_ptr(), data_out, 4);
        core::ptr::copy_nonoverlapping([0x0E0E_0000, 0].as_ptr(), code_out, 2);
        *data_size_dw = 4;
        *code_size_dw = 2;
    }
    0
}

/* ---- the context ------------------------------------------------------------- */

/// The default framebuffer's size.
const CANVAS: (i32, i32) = (64, 64);

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut PROGRAM: GLuint = 0;

/// The one context and backend of the file, set up once; the tests take
/// turns. Each starts with every kick submitted and completed.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_pvr;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            assert!(!context::gl_context_create(CANVAS.0 as u32, CANVAS.1 as u32).is_null(), "{:?}", logs());
            PROGRAM = program("passthrough.vert", "uniform_color.frag");
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with_platform(|p| {
        p.completed_to = p.fence;
        p.hold = false;
        p.log.clear();
        p.kicks.clear();
        p.emits.clear();
        p.paint = 0;
    });
    g
}

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn shader(type_: GLenum, name: &str) -> GLuint {
    let cname = std::ffi::CString::new(name).unwrap();
    // SAFETY: a NUL-terminated name; the answer is a static row or null.
    let src = unsafe { yakogl::shaderc::offline::gles_offline_shader_source(cname.as_ptr()) };
    assert!(!src.is_null(), "{name}: not in the offline shader table");
    // SAFETY: plain GL calls; `src` is a NUL-terminated string.
    unsafe {
        let s = glCreateShader(type_);
        glShaderSource(s, 1, &src, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{name}: compile failed");
        s
    }
}

fn program(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls on valid handles.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{vs} + {fs}: link failed");
        p
    }
}

/* a triangle at z = 0 covering the whole target, (x, y, z, w) per vertex */
static POS: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
static UV: [f32; 6] = [0.0, 0.0, 2.0, 0.0, 0.0, 2.0];

fn draw_tri(prog: GLuint) {
    // SAFETY: plain GL calls; the arrays are statics.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, UV.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
}

/* ---- helpers ------------------------------------------------------------------ */

const PAINT: u32 = 0xff33_66cc;
/// The destination's pixels before a blit: a colour no resolve leaves.
const SENTINEL: [u8; 4] = [10, 20, 30, 40];
const RESOLVED: [u8; 4] = [0xcc, 0x66, 0x33, 0xff];
/// The 1x destination's size (the canvas's): at least every attachment's.
const DW: usize = CANVAS.0 as usize;
const DH: usize = CANVAS.1 as usize;

type Size = (i32, i32);

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn renderbuffer(size: Size, samples: i32, fmt: GLenum) -> GLuint {
    let mut rb = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, fmt, size.0, size.1);
    }
    assert_eq!(err(), GL_NO_ERROR, "{size:?} {samples} samples: {:?}", logs());
    rb
}

/// A 4x FBO with an RGBA8 colour of `colour` and, when `ds` is given, a
/// DEPTH24_STENCIL8 attachment of that size. Returns (fb, renderbuffers).
fn fbo_4x(colour: Size, ds: Option<Size>) -> (GLuint, Vec<GLuint>) {
    let mut fb = 0;
    let mut rbs = vec![renderbuffer(colour, 4, GL_RGBA8)];
    if let Some(d) = ds {
        rbs.push(renderbuffer(d, 4, GL_DEPTH24_STENCIL8));
    }
    // SAFETY: room for one name; plain GL calls on names just made.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rbs[0]);
        if ds.is_some() {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rbs[1]);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    (fb, rbs)
}

/// Clear the bound framebuffer and draw the triangle over it with the depth
/// test on when `depth` (the kick then stores the depth/stencil buffer).
fn clear_and_draw(depth: bool) {
    // SAFETY: plain GL calls; `PROGRAM` is set once in `rig`.
    unsafe {
        glViewport(0, 0, CANVAS.0, CANVAS.1);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | if depth { GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT } else { 0 });
        if depth {
            glEnable(GL_DEPTH_TEST);
        }
        draw_tri(PROGRAM);
        glDisable(GL_DEPTH_TEST);
    }
}

fn release(fbs: &[GLuint], rbs: &[GLuint]) {
    // SAFETY: names these tests made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(fbs.len() as i32, fbs.as_ptr());
        glDeleteRenderbuffers(rbs.len() as i32, rbs.as_ptr());
    }
}

/// The destination-sized RGBA pixels of framebuffer `fb`.
fn read(fb: GLuint) -> Vec<[u8; 4]> {
    let mut px = vec![[0x11u8; 4]; DW * DH];
    // SAFETY: room for DW x DH RGBA/UNSIGNED_BYTE pixels.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadPixels(0, 0, CANVAS.0, CANVAS.1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    px
}

fn blit(read_fb: GLuint, draw_fb: GLuint, src: [GLint; 4], dst: [GLint; 4]) -> GLenum {
    // SAFETY: plain GL calls on names these tests made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read_fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw_fb);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(
            src[0],
            src[1],
            src[2],
            src[3],
            dst[0],
            dst[1],
            dst[2],
            dst[3],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
        );
    }
    err()
}

/// A 1x FBO of the canvas's size whose colour attachment is a texture
/// holding SENTINEL everywhere (the "GPU" never executes a 1x clear, so the
/// pixels are uploaded). Returns (fb, texture).
fn sentinel_1x() -> (GLuint, GLuint) {
    let (mut fb, mut tex) = (0, 0);
    let data = vec![SENTINEL; DW * DH];
    // SAFETY: room for one name each; `data` holds DW x DH RGBA8 pixels.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8 as GLint,
            CANVAS.0,
            CANVAS.1,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            data.as_ptr() as *const c_void,
        );
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
    }
    let px = read(fb);
    assert!(px.iter().all(|p| *p == SENTINEL), "the 1x FBO holds the sentinel: {:?} {:?}", px[0], logs());
    (fb, tex)
}

/// The smallest of the sizes: the framebuffer's extent.
fn extent(colour: Size, ds: Size) -> (usize, usize) {
    (colour.0.min(ds.0) as usize, colour.1.min(ds.1) as usize)
}

/// Every pixel of `px` is RESOLVED inside the w x h corner and SENTINEL
/// outside it.
fn assert_corner(px: &[[u8; 4]], (w, h): (usize, usize)) {
    for y in 0..DH {
        for x in 0..DW {
            let p = px[y * DW + x];
            if x < w && y < h {
                assert_eq!(p, RESOLVED, "({x}, {y}) resolved");
            } else {
                assert_eq!(p, SENTINEL, "({x}, {y}) outside the {w}x{h} extent is untouched");
            }
        }
    }
}

/// The 4x kicks submitted so far.
fn kicks_4x() -> Vec<PvrRenderKick> {
    with_platform(|p| p.kicks.iter().copied().filter(|k| k.samples == 4).collect())
}

/// Bytes of the model's allocation containing GPU address `a`: the storage
/// a write at `a` has to stay inside.
fn storage_from(a: u64) -> Option<usize> {
    with_platform(|p| p.allocs.range(..=a).next_back().and_then(|(&b, al)| al.size.checked_sub((a - b) as usize)))
}

/// One mixed-size 4x FBO, drawn into and resolved into a sentinel 1x FBO.
/// Returns what the kick and the destination show.
struct Run {
    kicks: Vec<PvrRenderKick>,
    /// Bytes of storage from each kick's depth/stencil base to its
    /// allocation's end (taken before the objects are deleted).
    zs_bytes: Vec<Option<usize>>,
    /// The 1x destination's pixels after the blit.
    px: Vec<[u8; 4]>,
}

/// Draw into a 4x FBO of `colour` (and `ds`), blit rectangle `r` (source =
/// destination) into a sentinel 1x FBO, and return the kicks and the 1x
/// pixels.
fn draw_and_resolve(colour: Size, ds: Option<Size>, r: [GLint; 4]) -> Run {
    with_platform(|p| {
        p.paint = PAINT;
        p.kicks.clear();
    });
    let (fb, rbs) = fbo_4x(colour, ds);
    clear_and_draw(ds.is_some());
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let kicks = kicks_4x();
    let zs_bytes = kicks.iter().map(|k| storage_from(k.frag.isp_zload_store_base)).collect();
    let (one_fb, one) = sentinel_1x();
    assert_eq!(blit(fb, one_fb, r, r), GL_NO_ERROR, "{colour:?} / {ds:?} blit {r:?}: {:?}", logs());
    let px = read(one_fb);
    release(&[fb, one_fb], &rbs);
    // SAFETY: the texture this helper made.
    unsafe { glDeleteTextures(1, &one) };
    Run { kicks, zs_bytes, px }
}

/* ---- the tests ---------------------------------------------------------------- */

/// The two orders of the issue: colour larger than the depth, and smaller.
const ORDERS: [(Size, Size); 2] = [((64, 64), (32, 48)), ((32, 48), (64, 64))];

/// Bytes the ISP stores for a kick's depth/stencil buffer: rows of the width
/// aligned to the ZLS tile, doubled at 4x, 4 bytes a word.
fn zls_bytes(k: &PvrRenderKick) -> usize {
    let scale = if k.samples == 4 { 2 } else { 1 };
    let row = (k.width.div_ceil(ZLS_TILE) * ZLS_TILE * scale) as usize;
    row * (k.height * scale) as usize * 4
}

/// ES 3.0 4.4.4: attachments of different sizes make a complete
/// framebuffer, in both orders, with no GL error.
#[test]
fn four_x_fbo_with_attachments_of_different_sizes_is_complete() {
    for (c, d) in ORDERS {
        let _g = rig();
        let (fb, rbs) = fbo_4x(c, Some(d));
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{c:?} / {d:?}");
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        release(&[fb], &rbs);
    }
}

/// Drawing submits one 4x kick (the draw's), and the kick's colour size is
/// the colour attachment's or smaller, so the model's paint stays inside the
/// colour's storage.
#[test]
fn the_draw_submits_one_4x_kick_inside_the_colour_size() {
    for (c, d) in ORDERS {
        let _g = rig();
        let run = draw_and_resolve(c, Some(d), [0, 0, c.0.min(d.0), c.1.min(d.1)]);
        assert_eq!(run.kicks.len(), 1, "{c:?} / {d:?}: {:?}", logs());
        let k = run.kicks[0];
        assert!(k.width <= c.0 as u32 && k.height <= c.1 as u32, "{c:?} / {d:?}: kick {}x{}", k.width, k.height);
    }
}

/// The resolve of the whole of the larger attachment's size is clipped to the
/// intersection: the pixels inside it hold the resolved colour, the rest of
/// the 1x destination stays untouched.
#[test]
fn a_full_size_resolve_is_limited_to_the_intersection() {
    for (c, d) in ORDERS {
        let _g = rig();
        let run = draw_and_resolve(c, Some(d), [0, 0, CANVAS.0, CANVAS.1]);
        assert_corner(&run.px, extent(c, d));
    }
}

/// A resolve of exactly the intersection copies the same pixels.
#[test]
fn a_resolve_of_exactly_the_intersection_copies_it() {
    for (c, d) in ORDERS {
        let _g = rig();
        let e = extent(c, d);
        let run = draw_and_resolve(c, Some(d), [0, 0, e.0 as i32, e.1 as i32]);
        assert_corner(&run.px, e);
    }
}

/// A resolve of a rectangle that is inside the colour but past the depth's
/// extent copies only the part inside the intersection.
#[test]
fn a_rectangle_straddling_the_extent_is_cut_at_it() {
    for (c, d) in ORDERS {
        let _g = rig();
        let (ex, ey) = extent(c, d);
        let r = [ex as i32 - 8, ey as i32 - 8, ex as i32 + 8, ey as i32 + 8];
        let run = draw_and_resolve(c, Some(d), r);
        for y in 0..DH {
            for x in 0..DW {
                let want = if (ex - 8..ex).contains(&x) && (ey - 8..ey).contains(&y) { RESOLVED } else { SENTINEL };
                assert_eq!(run.px[y * DW + x], want, "{c:?} / {d:?}: ({x}, {y})");
            }
        }
    }
}

/// A rectangle wholly outside the intersection (but inside the larger
/// attachment) writes nothing and raises no error.
#[test]
fn a_rectangle_outside_the_extent_writes_nothing() {
    for (c, d) in ORDERS {
        let _g = rig();
        let (ex, ey) = extent(c, d);
        let run = draw_and_resolve(c, Some(d), [ex as i32, 0, CANVAS.0, CANVAS.1]);
        assert!(run.px.iter().all(|p| *p == SENTINEL), "{c:?} / {d:?}: right of the extent");
        let run = draw_and_resolve(c, Some(d), [0, ey as i32, CANVAS.0, CANVAS.1]);
        assert!(run.px.iter().all(|p| *p == SENTINEL), "{c:?} / {d:?}: above the extent");
    }
}

/// No write lands outside an attachment's storage: the depth/stencil store
/// of the kick (its ZLS rows at 4x) fits in the buffer the back end gave it,
/// whichever of the two attachments is the larger.
#[test]
fn the_depth_store_stays_inside_its_buffer() {
    for (c, d) in ORDERS {
        let _g = rig();
        let run = draw_and_resolve(c, Some(d), [0, 0, CANVAS.0, CANVAS.1]);
        let k = run.kicks[0];
        assert_ne!(ZLSCTL_FORCEZSTORE & k.frag.isp_zlsctl, 0, "{c:?} / {d:?}: the kick stores depth");
        let have = run.zs_bytes[0].expect("the kick's depth base is in a buffer");
        assert!(zls_bytes(&k) <= have, "{c:?} / {d:?}: the store needs {} bytes, the buffer has {have}", zls_bytes(&k));
    }
}

/// A depth attachment larger than the colour does not make the kick bigger:
/// a 32x48 colour beside a 64x64 depth kicks 32x48.
#[test]
fn a_larger_depth_leaves_the_kick_at_the_colour_size() {
    let _g = rig();
    let run = draw_and_resolve((32, 48), Some((64, 64)), [0, 0, 32, 48]);
    assert_eq!((run.kicks[0].width, run.kicks[0].height), (32, 48));
}

/// ES 3.0 says the framebuffer is the smallest attachment, and the GL core's
/// note says a back end renders that intersection: the kick of the 64x64
/// colour beside a 32x48 depth should be 32x48. TODAY the PowerVR back end
/// kicks the colour's 64x64 (and sizes the depth buffer by it, which keeps
/// the store inside the buffer; the resolve blit is clipped by the GL core
/// whatever the kick's size), so this is pinned, not fixed.
#[test]
#[ignore = "PowerVR kicks the colour size (64x64), not the intersection (32x48) of a 4x FBO with a smaller depth"]
fn the_kick_is_the_intersection_when_the_depth_is_smaller() {
    let _g = rig();
    let run = draw_and_resolve((64, 64), Some((32, 48)), [0, 0, 32, 48]);
    assert_eq!((run.kicks[0].width, run.kicks[0].height), (32, 48));
}
