// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A colour attachment the PowerVR spills to a tile buffer (a list past the
//! pixel's four output registers, `mrt_layout::layout`) is restored by the
//! frame load and cleared in its tile buffer (plan #274 item spill-load).
//!
//! The end-of-tile program stores a spilled attachment from its tile buffer
//! (tile buffer k for the k-th spilled one). Until this item no program but
//! the application's filled it: the frame load wrote output registers only
//! (`record_attachment_loads` logged "is not restored"), so a continued
//! frame, or a draw that does not cover the target, stored the tile
//! buffer's stale dwords for every pixel no draw wrote; and a clear that
//! named a spilled attachment was refused by name (`REFUSE_SPILLED_CLEAR`).
//! Now the load and the clear of a spilled attachment are their own
//! programs (src/pvr/internal.rs `fbload_tb*`, our compiler's fbload
//! sources with the output behind a four-register target, `spill@RT`; and
//! `clear_tb1/2/4`, our encoder's `build_clear_tile`), drawn as the other
//! attachments' load and clear quads are, with the attachment's own tile
//! buffer's address where the program reads tile buffer 0's.
//!
//! Checked here:
//!
//! - the programs (the host byte model, tests/usc_exec): each tile-buffer
//!   load stores, dword for dword, what the register load of its row
//!   writes to the output registers, at the pixel's offsets in the tile
//!   buffer, and writes no output register; each tile-buffer clear stores
//!   the packed colour it is given;
//! - through the GL core and the REAL back end on a host platform (four
//!   draw buffers, RGBA16F, RGBA16F, RGBA8, RGBA8: attachments 2 and 3 in
//!   tile buffers 0 and 1, `eot4_tb2`): a frame that goes on from an
//!   earlier one loads each spilled attachment by the tile-buffer load
//!   program, from the memory its emit stores to, into its own tile buffer,
//!   and emits it from there; a glClearBufferfv of a spilled attachment, and
//!   a glClear of every draw buffer, are drawn (no refusal), the clear
//!   program run on the shared registers the draw DMAs storing the packed
//!   clear colour to the attachment's tile buffer.
//!
//! HOST-ONLY: what the hardware is handed and what the programs do in the
//! byte model; no pixel is drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_spill_load
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(
    feature = "host-test",
    feature = "gpu-powervr",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    not(feature = "no-shader-table"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
/* the stand-ins take the C generators' parameter lists as they are */
#![allow(clippy::too_many_arguments, dead_code)]

mod usc_exec;

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::render::{PvrRenderKick, PvrRenderStatic};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_QUERY_RENDER_STATIC};
use yakogl::pvr::backend::*;
use yakogl::pvr::ffi::*;
use yakogl::pvr::internal::*;

/* ---- the platform ------------------------------------------------------------ */

const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];

struct Alloc {
    /// u64 backing: every u32 view of it is aligned.
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    bump: [u64; 3],
    allocs: BTreeMap<u64, Alloc>,
    fence: i64,
    /// Every kick submitted, in order.
    kicks: Vec<PvrRenderKick>,
    log: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The dwords at GPU address `gpu`, `n` of them, from the allocation that
/// holds them.
fn gpu_words(gpu: u64, n: usize) -> Option<Vec<u32>> {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back()?;
        let off = (gpu - base) as usize;
        if off + 4 * n > a.size {
            return None;
        }
        // SAFETY: inside the allocation (checked above); u64 backing, so the
        // u32 view is aligned for any 4-byte offset.
        let w = unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off) as *const u32, n) };
        Some(w.to_vec())
    })
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let Some(h) = HEAPS.iter().position(|&b| b == heap_base) else { return -22 };
    with_platform(|p| {
        if size == 0 || size > 1 << 30 {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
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

/// The "GPU" draws nothing: the kick is kept and completes at once.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<PvrRenderKick>() {
        return -22;
    }
    // SAFETY: a PvrRenderKick (the length says so).
    let k = unsafe { *(kick as *const PvrRenderKick) };
    with_platform(|p| {
        p.fence += 1;
        p.kicks.push(k);
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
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
 * same stand-ins as tests/es3_mrt4_clear_pvr.rs, two of them recording. */

/// Every end-of-tile data generation: the pairs asked for and the emit words.
static EOT: Mutex<Vec<(u32, Vec<u32>)>> = Mutex::new(Vec::new());
/// The USC-heap offset of every fragment program a kick-USC PDS program was
/// built for, in order.
static KICK_FS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// Every common-store DMA program built, one per object that has one: its
/// kicks (source address, dwords, destination shared register).
static DMA: Mutex<Vec<Vec<(u64, u32, u32)>>> = Mutex::new(Vec::new());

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
    KICK_FS.lock().unwrap().push(fs_usc_exec_offset);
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
    let mut program = Vec::new();
    // SAFETY: the backend's kicks, buffers and record.
    unsafe {
        for i in 0..num_kicks as usize {
            let k = *kicks.add(i);
            program.push((k.address, k.dwords, k.dest_offset));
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
    DMA.lock().unwrap().push(program);
    0
}

/// The generator's real data layout is the driver's (pinned by
/// tests/pvr_render_rt4.rs and tests/pvr_eot_words_pin.rs); this one keeps
/// what the back end asked for: `num_rt` pairs of emit words.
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
    // SAFETY: the backend's emit words (2 * num_rt), buffers and sizes.
    unsafe {
        let emit = core::slice::from_raw_parts(emit_words, 2 * num_rt as usize).to_vec();
        EOT.lock().unwrap().push((num_rt, emit));
        core::ptr::copy_nonoverlapping([*emit_words, *emit_words.add(1), 0, 0].as_ptr(), data_out, 4);
        core::ptr::copy_nonoverlapping([0x0E0E_0000, 0].as_ptr(), code_out, 2);
        *data_size_dw = 4;
        *code_size_dw = 2;
    }
    0
}
/* ---- the context and the framebuffer ------------------------------------------ */

const SIZE: i32 = 16;

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

/// The one context of the file, the back end brought up at the build's four
/// draw targets. The tests take turns.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_pvr;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            CTX = context::gl_context_create(SIZE as u32, SIZE as u32);
            assert!(!CTX.is_null(), "{:?}", logs());
        }
    });
    assert_eq!(pvr_backend_eot_pairs(), 4, "the build's four draw targets: {:?}", logs());
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glUseProgram(0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with_platform(|p| {
        p.kicks.clear();
        p.log.clear();
    });
    g
}

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn error() -> GLenum {
    // SAFETY: a plain GL call on the current context.
    unsafe { glGetError() }
}

const ATT: [GLenum; 4] = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];

/// The list of the cases: two RGBA16F attachments fill the four output
/// registers, so the two RGBA8 ones after them are spilled to tile buffers 0
/// and 1 (`eot4_tb2`).
const FORMATS: [GLenum; 4] = [GL_RGBA16F, GL_RGBA16F, GL_RGBA8, GL_RGBA8];
/// Each attachment's place: an output register, or the tile buffer.
const SPILLED: [Option<usize>; 4] = [None, None, Some(0), Some(1)];

/// An FBO with a renderbuffer of each of [`FORMATS`], every one a draw
/// buffer, bound for drawing, and a program writing all four.
fn fbo_and_program() {
    // SAFETY: plain GL calls; room for the names.
    unsafe {
        let mut fbo = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for (i, f) in FORMATS.iter().enumerate() {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *f, SIZE, SIZE);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, ATT[i], GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(4, ATT.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    let d: Vec<u8> = vec![2, 2, 1, 1];
    let l = layout(&d).expect("the layout");
    assert_eq!(l.program, EotProgram::Eot4Tb { spilled: 2 });
    for (i, s) in SPILLED.iter().enumerate() {
        let want = match s {
            Some(k) => Place::TileBuffer { index: *k as u8 },
            None => l.place[i],
        };
        assert_eq!(l.place[i], want, "attachment {i}");
    }
    use_program(FS4);
}

/// What one piece of GL work handed the hardware.
struct Frame {
    kicks: Vec<PvrRenderKick>,
    /// Every end-of-tile data generation: pairs asked for, emit words.
    eot: Vec<(u32, Vec<u32>)>,
    /// The fragment programs of the recorded objects (USC-heap offsets).
    fs: Vec<u64>,
    /// The common-store DMA programs, one per object that has one.
    dma: Vec<Vec<(u64, u32, u32)>>,
}

/// The kicks, end-of-tile generations, fragment programs and DMA programs
/// of `f`, which ends with a glFinish.
fn frame_of(f: impl FnOnce()) -> Frame {
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    with_platform(|p| {
        p.kicks.clear();
        p.log.clear();
    });
    EOT.lock().unwrap().clear();
    KICK_FS.lock().unwrap().clear();
    DMA.lock().unwrap().clear();
    f();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    Frame {
        kicks: with_platform(|p| p.kicks.clone()),
        eot: EOT.lock().unwrap().clone(),
        fs: KICK_FS.lock().unwrap().clone(),
        dma: DMA.lock().unwrap().clone(),
    }
}

const C: [f32; 4] = [1.0, 0.5, 0.25, 1.0];

const FS4: &str = "#version 300 es\nprecision mediump float;\n\
    layout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
    layout(location = 2) out vec4 o2;\nlayout(location = 3) out vec4 o3;\n\
    void main() { o0 = vec4(1.0, 0.0, 0.0, 1.0); o1 = vec4(0.0, 1.0, 0.0, 1.0);\n\
    o2 = vec4(0.0, 0.0, 1.0, 1.0); o3 = vec4(1.0, 1.0, 0.0, 1.0); }\n";
const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";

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
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

fn use_program(fs: &str) {
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glUseProgram(p);
    }
}

/// A triangle over the lower-left half of the target: a draw that does not
/// cover it, whose other pixels the frame load must keep.
fn draw_half() {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0];
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glViewport(0, 0, SIZE, SIZE);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
}

/* ---- the programs ----------------------------------------------------------------- */

use yakogl::pvr::mrt_layout::{layout, EotProgram, Place};
use yakogl::shaderc::ShcShader;

fn row(i: usize) -> &'static ShcShader {
    &PVR_INTERNAL_TABLE[i].shader
}

fn table_words(i: usize) -> &'static [u32] {
    let sh = row(i);
    // SAFETY: a row of the generated table points at its own words.
    unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }
}

fn bytes(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|d| d.to_le_bytes()).collect()
}

/// The frame load's rows (src/pvr/backend.rs `FBLOAD_ROWS`) beside their
/// tile-buffer twins (`FBLOAD_TB_ROWS`), and the dwords each writes.
const LOAD_ROWS: [(&str, usize, usize, usize); 7] = [
    ("rgba8", PVR_INTERNAL_FBLOAD, PVR_INTERNAL_FBLOAD_TB, 1),
    ("f16x4", PVR_INTERNAL_FBLOAD_F16X4, PVR_INTERNAL_FBLOAD_TB_F16X4, 2),
    ("f16", PVR_INTERNAL_FBLOAD_F16, PVR_INTERNAL_FBLOAD_TB_F16, 1),
    ("f32", PVR_INTERNAL_FBLOAD_F32, PVR_INTERNAL_FBLOAD_TB_F32, 1),
    ("u32", PVR_INTERNAL_FBLOAD_U32, PVR_INTERNAL_FBLOAD_TB_U32, 1),
    ("u32x2", PVR_INTERNAL_FBLOAD_U32X2, PVR_INTERNAL_FBLOAD_TB_U32X2, 2),
    ("u32x4", PVR_INTERNAL_FBLOAD_U32X4, PVR_INTERNAL_FBLOAD_TB_U32X4, 4),
];

/// The tile buffer the byte-model runs store to.
const TB: u64 = 0x80_3E00_8000;

/// Each tile-buffer load writes the record's metadata its register twin
/// does (the uniform block, gl_FragCoord's pair, so the back end binds both
/// the same way) and names one tile buffer at a pair after them.
#[test]
fn the_tile_buffer_loads_are_their_register_rows_with_one_tile_buffer() {
    for (name, reg, tb, _) in LOAD_ROWS {
        let (r, t) = (row(reg), row(tb));
        assert_eq!(t.num_tile_buffers, 1, "{name}");
        assert_eq!(r.num_tile_buffers, 0, "{name}");
        assert_eq!(t.uniform_dwords, r.uniform_dwords, "{name}: u_flip");
        assert_eq!(t.fragcoord_ytf_off1, r.fragcoord_ytf_off1, "{name}: gl_FragCoord's pair");
        assert!(
            u32::from(t.tile_buffer_sh) > u32::from(t.fragcoord_ytf_off1),
            "{name}: the tile buffer's pair after everything the program reads"
        );
        assert_eq!(t.meta_off, r.meta_off, "{name}: no ISP feedback word");
    }
}

/// In the byte model, on the same pixels, flipped and not: each tile-buffer
/// load stores what its register row writes to the output registers, dword
/// k at the pixel's offset of dword k in the tile buffer whose address the
/// record names, under the pixel's coverage, and writes no output register.
#[test]
fn a_tile_buffer_load_stores_what_its_register_row_writes() {
    use usc_exec::{run_binary, set_tile_store, take_tile_stores, Inputs, TILE_STORE_DEFAULT};
    let h = 48u32;
    let mut runs = 0;
    set_tile_store(TILE_STORE_DEFAULT);
    for (name, reg, tb, n) in LOAD_ROWS {
        let (r, t) = (row(reg), row(tb));
        let ytf = r.fragcoord_ytf_off1 as usize;
        let sh = t.tile_buffer_sh as usize;
        for flip in [false, true] {
            let pair = if flip { [-1.0f32, h as f32] } else { [1.0, 0.0] };
            for (x, y) in [(0u32, 0u32), (5, 7), (47, 0), (31, 16), (47, 47)] {
                let mut inp = Inputs::new(x * 64 + y + 1);
                inp.nearest = true;
                inp.samples = 1;
                let (xp, yp) = ((x as f32 + 0.5).to_bits(), (y as f32 + 0.5).to_bits());
                inp.frag_xy = [xp, xp, yp, yp];
                inp.shared[20] = pair[0].to_bits();
                inp.shared[21] = pair[1].to_bits();
                inp.shared[ytf - 1] = pair[0].to_bits();
                inp.shared[ytf] = pair[1].to_bits();
                inp.shared[sh] = TB as u32;
                inp.shared[sh + 1] = (TB >> 32) as u32;
                let what = format!("{name} flip={flip} pixel ({x}, {y})");
                let want = run_binary(&bytes(table_words(reg)), &inp, true)
                    .unwrap_or_else(|e| panic!("{what}: the register row runs: {e}"));
                assert_eq!(want.keys().copied().collect::<Vec<_>>(), (0..n as u32).collect::<Vec<_>>(), "{what}");
                let _ = take_tile_stores();
                let got = run_binary(&bytes(table_words(tb)), &inp, true)
                    .unwrap_or_else(|e| panic!("{what}: the tile-buffer load runs: {e}"));
                assert!(got.is_empty(), "{what}: no output register written: {got:x?}");
                let stores = take_tile_stores();
                let expect: Vec<(u64, u32, u32)> =
                    (0..n).map(|c| (TB + u64::from(TILE_STORE_DEFAULT.comp[c]), want[&(c as u32)], 1)).collect();
                assert_eq!(stores, expect, "{what}: (address, dword, mask) stored");
                runs += 1;
            }
        }
    }
    assert!(runs > 0);
}

/// The tile-buffer clears: the packed colour in shared registers 0.. (what
/// the back end DMAs there, `clear_uniform`) stored to the tile buffer at
/// shared registers `CLEAR_TB_SH`, dword for dword, no output register
/// written; the back end's record of them is the encoder's.
#[test]
fn a_tile_buffer_clear_stores_the_packed_colour() {
    use usc_exec::{run_binary, set_tile_store, take_tile_stores, Inputs, TILE_STORE_DEFAULT};
    use yakogl::shaderc::online::powervr::assemble::{CLEAR_TILE_SH, CLEAR_TILE_TEMPS};
    assert_eq!((CLEAR_TB_SH, CLEAR_TB_TEMPS), (CLEAR_TILE_SH, CLEAR_TILE_TEMPS));
    set_tile_store(TILE_STORE_DEFAULT);
    for (words, n) in
        [(&PVR_INTERNAL_CLEAR_TB1[..], 1usize), (&PVR_INTERNAL_CLEAR_TB2[..], 2), (&PVR_INTERNAL_CLEAR_TB4[..], 4)]
    {
        for seed in 1..4u32 {
            let mut inp = Inputs::new(seed);
            let colour = [0x1122_3344u32.wrapping_mul(seed), 0xdead_beef ^ seed, 0x0102_0304 + seed, 0x8000_0001];
            inp.shared[..4].copy_from_slice(&colour);
            let sh = CLEAR_TB_SH as usize;
            inp.shared[sh] = TB as u32;
            inp.shared[sh + 1] = (TB >> 32) as u32;
            let _ = take_tile_stores();
            let got = run_binary(&bytes(words), &inp, true).unwrap_or_else(|e| panic!("clear of {n}: runs: {e}"));
            assert!(got.is_empty(), "clear of {n}: no output register written: {got:x?}");
            let expect: Vec<(u64, u32, u32)> =
                (0..n).map(|c| (TB + u64::from(TILE_STORE_DEFAULT.comp[c]), colour[c], 1)).collect();
            assert_eq!(take_tile_stores(), expect, "clear of {n} dwords");
        }
    }
}

/* ---- through the GL core and the back end ---------------------------------------- */

/// The internal-table row whose words are the program at USC-heap offset
/// `off`, among `rows`.
fn program_at(off: u64, rows: &[(usize, &'static [u32])]) -> Option<usize> {
    rows.iter().find(|(_, w)| gpu_words(HEAP_USC_BASE + off, w.len()).is_some_and(|g| g == *w)).map(|(i, _)| *i)
}

/// The tile buffers of the stand-in driver (`p_query`).
fn tile_buffer_gpu() -> [u64; 3] {
    [HEAP_GENERAL_BASE + 0x3E00_0000, HEAP_GENERAL_BASE + 0x3E00_8000, HEAP_GENERAL_BASE + 0x3E01_0000]
}

/// The 64-bit address a two-dword DMA kick moves.
fn pair_at(k: (u64, u32, u32)) -> u64 {
    let w = gpu_words(k.0, 2).expect("the DMA source");
    u64::from(w[0]) | u64::from(w[1]) << 32
}

/// The tile-buffer addresses the frame's DMA programs put at shared
/// register `sh` (a tile-buffer program's pair), in order.
fn tile_pairs(f: &Frame, sh: u16) -> Vec<u64> {
    f.dma.iter().flatten().filter(|k| k.2 == u32::from(sh) && k.1 == 2).map(|&k| pair_at(k)).collect()
}

/// The frame's one kick emits the four attachments as the layout places
/// them: 0 and 1 from registers 0 and 2, 2 and 3 from dword 0 of their tile
/// buffers, through the four-target program of two spilled.
fn assert_four_emitted(f: &Frame) {
    assert_eq!(f.kicks.len(), 1, "{:?}", logs());
    assert_eq!(f.kicks[0].frag.num_rt, 4, "every attachment emitted: {:?}", logs());
    assert_eq!(f.eot.len(), 1);
    let (pairs, words) = &f.eot[0];
    assert_eq!(*pairs, 4);
    let got: Vec<(u32, u32)> = words.chunks(2).take(4).map(|p| ((p[1] >> 14) & 3, (p[1] >> 16) & 7)).collect();
    assert_eq!(got, [(0, 0), (2, 1), (0, 2), (0, 3)], "(source_pos, mrt_index) per emit");
}

/// The image a DMA program's texture descriptor (shared registers 0..,
/// image word 1's `texaddr` at bits 16..53, the address over four) names.
fn texture_of(dma: &[(u64, u32, u32)]) -> Option<u64> {
    let &(src, n, _) = dma.iter().find(|k| k.2 == 0 && k.1 >= 4)?;
    let w = gpu_words(src, n as usize)?;
    let iw1 = u64::from(w[2]) | u64::from(w[3]) << 32;
    Some(((iw1 >> 16) & 0x3F_FFFF_FFFF) << 2)
}

/// A frame that goes on from an earlier one (no clear) over a draw that
/// covers half the target: every attachment is loaded first, the two in
/// the registers into their registers and the two spilled ones -- each by
/// the tile-buffer load of its row, from the memory the emit stores it to
/// -- into their own tile buffers 0 and 1; then the frame emits all four,
/// the spilled ones from those tile buffers. The draw's program stores its
/// own spilled outputs there only where it covers, so the half it does
/// not cover keeps the earlier frame's pixels (before this item: the stale
/// dwords of the tile buffer, "is not restored" logged).
#[test]
fn a_spilled_attachment_is_restored_by_the_frame_load() {
    let _g = rig();
    fbo_and_program();
    /* the earlier frame: cleared and drawn */
    let first = frame_of(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(C[0], C[1], C[2], C[3]);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        draw_half();
    });
    assert_eq!(error(), GL_NO_ERROR, "{:?}", logs());
    assert_four_emitted(&first);
    /* the frame that goes on */
    let f = frame_of(draw_half);
    assert_eq!(error(), GL_NO_ERROR, "{:?}", logs());
    assert!(!logs().iter().any(|l| l.contains("not restored") || l.contains("refused")), "{:?}", logs());
    assert_four_emitted(&f);
    /* the programs: the spilled ones' loads are the RGBA8 row's
     * tile-buffer program (its kick program is built once for both) */
    let tb_rows: Vec<(usize, &[u32])> = LOAD_ROWS.iter().map(|&(_, _, t, _)| (t, table_words(t))).collect();
    let tb_loads: Vec<usize> = f.fs.iter().filter_map(|&o| program_at(o, &tb_rows)).collect();
    assert_eq!(tb_loads, [PVR_INTERNAL_FBLOAD_TB], "the RGBA8 tile-buffer load");
    /* two objects, each into its own tile buffer */
    let tbs = tile_buffer_gpu();
    let sh = row(PVR_INTERNAL_FBLOAD_TB).tile_buffer_sh;
    assert_eq!(tile_pairs(&f, sh), [tbs[0], tbs[1]], "{:?}", f.dma);
    /* each reading the memory its attachment's emit stores to */
    let emits = &f.eot[0].1;
    for (i, s) in SPILLED.iter().enumerate() {
        let Some(k) = *s else { continue };
        let dma = f
            .dma
            .iter()
            .find(|p| p.iter().any(|&q| q.2 == u32::from(sh) && q.1 == 2 && pair_at(q) == tbs[k]))
            .unwrap_or_else(|| panic!("attachment {i}: the load into tile buffer {k}"));
        let addr = texture_of(dma).unwrap_or_else(|| panic!("attachment {i}: its load's texture: {dma:x?}"));
        assert_ne!(addr, 0, "attachment {i}");
        let want = pbe_emit_words(addr, yakogl::backend::GLES_SURF_RGBA8888, 0, i as u32);
        let elsewhere = pbe_emit_words(addr + 0x1_0000, yakogl::backend::GLES_SURF_RGBA8888, 0, i as u32);
        assert_ne!(want[0], elsewhere[0], "the emit's first word names the address");
        assert_eq!(emits[2 * i], want[0], "attachment {i}: loaded from 0x{addr:x}, where its emit stores");
    }
}

/// glClearBufferfv of draw buffer 3 (spilled to tile buffer 1) is drawn: no
/// error, no refusal, one kick emitting all four attachments; its object
/// runs the one-dword tile-buffer clear with tile buffer 1's address at its
/// pair, and that program, run in the byte model on the shared registers the
/// object's DMA program fills, stores the clear colour packed for RGBA8 to
/// tile buffer 1 (`REFUSE_SPILLED_CLEAR` until this item).
#[test]
fn a_clear_of_a_spilled_attachment_stores_its_colour_in_its_tile_buffer() {
    use usc_exec::{run_binary, set_tile_store, take_tile_stores, Inputs, TILE_STORE_DEFAULT};
    let _g = rig();
    fbo_and_program();
    let f = frame_of(|| {
        // SAFETY: plain GL calls; four floats.
        unsafe { yakogl::gl::es3::glClearBufferfv(GL_COLOR, 3, C.as_ptr()) };
    });
    assert_eq!(error(), GL_NO_ERROR, "{:?}", logs());
    assert!(!logs().iter().any(|l| l.contains("refused") || l.contains("not cleared")), "{:?}", logs());
    assert_four_emitted(&f);
    let clear_rows = [(PVR_INTERNAL_TABLE.len(), &PVR_INTERNAL_CLEAR_TB1[..])];
    let clears = f.fs.iter().filter(|&&o| program_at(o, &clear_rows).is_some()).count();
    assert_eq!(clears, 1, "the one-dword tile-buffer clear");
    let tbs = tile_buffer_gpu();
    assert_eq!(tile_pairs(&f, CLEAR_TB_SH), [tbs[1]], "tile buffer 1's address at the clear's pair");
    /* the clear's object: its DMA program fills the shared registers */
    let dma = f
        .dma
        .iter()
        .find(|p| p.iter().any(|k| k.2 == u32::from(CLEAR_TB_SH) && k.1 == 2))
        .expect("the clear's DMA program");
    let mut inp = Inputs::new(7);
    for &(src, n, dst) in dma {
        let w = gpu_words(src, n as usize).expect("the DMA source");
        inp.shared[dst as usize..(dst + n) as usize].copy_from_slice(&w);
    }
    set_tile_store(TILE_STORE_DEFAULT);
    let _ = take_tile_stores();
    let got = run_binary(&bytes(&PVR_INTERNAL_CLEAR_TB1), &inp, true).expect("the clear runs");
    assert!(got.is_empty(), "no output register: {got:x?}");
    let packed = clear_uniform(yakogl::backend::GLES_SURF_RGBA8888, &C)[0];
    assert_eq!(packed, 0xff40_80ff, "RGBA8 (1, 0.5, 0.25, 1) packed");
    assert_eq!(take_tile_stores(), [(tbs[1], packed, 1)], "the colour stored to tile buffer 1");
}

/// glClear of every draw buffer is drawn too: each spilled attachment gets
/// a tile-buffer clear at its own tile buffer (0 for attachment 2, 1 for
/// attachment 3), and all four attachments are emitted.
#[test]
fn a_clear_of_every_draw_buffer_clears_both_tile_buffers() {
    let _g = rig();
    fbo_and_program();
    let f = frame_of(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(C[0], C[1], C[2], C[3]);
            glClear(GL_COLOR_BUFFER_BIT);
        }
    });
    assert_eq!(error(), GL_NO_ERROR, "{:?}", logs());
    assert!(!logs().iter().any(|l| l.contains("refused") || l.contains("not cleared")), "{:?}", logs());
    assert_four_emitted(&f);
    let tbs = tile_buffer_gpu();
    assert_eq!(tile_pairs(&f, CLEAR_TB_SH), [tbs[0], tbs[1]], "{:?}", f.dma);
}
