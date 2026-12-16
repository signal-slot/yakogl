// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES3 precision matrixcompmult and transpose shapes on the
//! PowerVR's spilled-attachment load path: the host pin of plan #337's
//! investigation inv-matprec-fbo for the fix 86ab29e89 ("spilled colour
//! attachments are restored by the frame load, and a spilled clear is
//! drawn").
//!
//! dEQP's shader executor (`FragmentOutExecutor::execute`,
//! glsShaderExecUtil.cpp) writes the bits of each column of the matrix a
//! case returns, `floatBitsToUint(res[c])`, to its own colour attachment:
//! RG32UI for a two-row column, RGBA32UI for three or four rows. It binds
//! the renderbuffers to one framebuffer of `min(GL_MAX_RENDERBUFFER_SIZE,
//! n)` x rows pixels, names every attachment in glDrawBuffers, sets the
//! viewport, and draws n one-pixel points from client arrays (a vec2
//! position, each input matrix column by column with the matrix as its
//! stride) with no clear before it. Every result past `mat2` takes more than
//! the pixel's four output registers, so the attachments past them are
//! stored to tile buffers (`mrt_layout::layout`). With about 16.4k points
//! and 64 bytes or more of client data a point the draw passes half the
//! GENERAL arena and is cut into pieces (`draw_dispatch`), each piece after
//! the first in a kick of its own that goes on from the one before. Before
//! 86ab29e89 such a kick's frame load restored only the attachments in the
//! output registers ("is not restored"), so the tile-buffer attachments
//! kept only the last piece's points: the 66 Fails of AM62P tree rows 7-9
//! (inv-matprec-fbo: every failing shape is two or more kicks, every passing
//! neighbour one).
//!
//! Checked here, through the GL core and the REAL back end on a host
//! platform, for each failing result shape -- matrixcompmult `mat2x3`,
//! `mat2x4`, `mat3`, `mat3x2`, `mat3x4`, `mat4`, `mat4x2`, `mat4x3`, and
//! transpose `mat3x4`, `mat4`, `mat4x3` -- at lowp, mediump and highp, in
//! the vertex and the fragment stage, with `mat2` (one kick, no spill) as
//! the passing neighbour:
//!
//! - the framebuffer setup dEQP checks ("Failed to set up framebuffer
//!   object", glDrawBuffers) raises no GL error and is complete;
//! - the draw is cut into two or more kicks, each emitting every attachment
//!   from the place the layout gives it (register or tile buffer k);
//! - every kick (the first too: there is no clear) loads each spilled
//!   attachment by the tile-buffer load of its integer row (`fbload_tb_u32x2` /
//!   `fbload_tb_u32x4`), into its own tile buffer, from the memory its emit
//!   stores to, and nothing logs "is not restored";
//! - in the byte model (tests/usc_exec), that load run on the shared
//!   registers its object's DMA program fills stores, at pixels of every
//!   row of the target, the texel dwords the register load of the same row
//!   reads from the attachment, at the pixel's offsets in that tile buffer.
//!
//! HOST-ONLY: what the hardware is handed and what the programs do in the
//! byte model; no pixel is drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_matprec_spill_split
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
/* ---- the context ---------------------------------------------------------------- */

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
            CTX = context::gl_context_create(16, 16);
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

/// One common-store DMA program: its kicks (source address, dwords,
/// destination shared register).
type DmaProgram = Vec<(u64, u32, u32)>;

/// What one piece of GL work handed the hardware.
struct Frame {
    kicks: Vec<PvrRenderKick>,
    /// Every end-of-tile data generation: pairs asked for, emit words.
    eot: Vec<(u32, Vec<u32>)>,
    /// The fragment programs of the recorded objects (USC-heap offsets).
    fs: Vec<u64>,
    /// The common-store DMA programs, one per object that has one.
    dma: Vec<DmaProgram>,
    /// The library's log lines.
    log: Vec<String>,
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
        log: logs(),
    }
}

/* ---- the dEQP cases ----------------------------------------------------------------- */

use yakogl::pvr::mrt_layout::{layout, EotProgram, MrtLayout, Place};
use yakogl::shaderc::ShcShader;

/// The built-in a case tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Func {
    /// `matrixCompMult(in0, in1)`, two inputs of the result's type.
    CompMult,
    /// `transpose(in0)`, one input of the transposed type.
    Transpose,
}

/// One dEQP case shape: the built-in and the matrix type it returns,
/// `matCxR` (C columns of R rows), which names the case.
#[derive(Clone, Copy, Debug)]
struct Shape {
    func: Func,
    cols: usize,
    rows: usize,
}

const fn shape(func: Func, cols: usize, rows: usize) -> Shape {
    Shape { func, cols, rows }
}

/// The result shapes of the 66 AM62P Fails inv-matprec-fbo traced to the
/// split draw (tree rows 7-9): matrixcompmult at every size but `mat2`,
/// transpose at the three four-column ones.
const SPILLING: [Shape; 11] = [
    shape(Func::CompMult, 2, 3),
    shape(Func::CompMult, 2, 4),
    shape(Func::CompMult, 3, 3),
    shape(Func::CompMult, 3, 2),
    shape(Func::CompMult, 3, 4),
    shape(Func::CompMult, 4, 4),
    shape(Func::CompMult, 4, 2),
    shape(Func::CompMult, 4, 3),
    shape(Func::Transpose, 3, 4),
    shape(Func::Transpose, 4, 4),
    shape(Func::Transpose, 4, 3),
];

/// The precision qualifiers and the stages every shape runs at.
const PRECISIONS: [&str; 3] = ["lowp", "mediump", "highp"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// dEQP's vertex case: the vertex shader computes, a flat varying
    /// carries the result, the fragment shader writes its bits.
    Vertex,
    /// dEQP's fragment case: flat varyings carry the inputs, the fragment
    /// shader computes and writes the bits.
    Fragment,
}

/// The points dEQP draws: 16,384 random samples (`addBuiltinPrecisionTests`'
/// default) and the fixed ones, about 16.4k as inv-matprec-fbo counted.
const VALUES: usize = 16_400;
/// GL_MAX_RENDERBUFFER_SIZE on the PowerVR (src/gl/state.rs): the
/// framebuffer's width, `min(max, n)`.
const FB_W: usize = 4096;
const FB_H: usize = VALUES.div_ceil(FB_W);

fn type_name(cols: usize, rows: usize) -> String {
    if cols == rows {
        format!("mat{cols}")
    } else {
        format!("mat{cols}x{rows}")
    }
}

impl Shape {
    fn result(&self) -> String {
        type_name(self.cols, self.rows)
    }

    /// The case's name in the dEQP tree, under
    /// `functional.shaders.builtin_functions.precision`.
    fn case(&self, prec: &str, stage: Stage) -> String {
        let func = match self.func {
            Func::CompMult => "matrixcompmult",
            Func::Transpose => "transpose",
        };
        let st = if stage == Stage::Vertex { "vertex" } else { "fragment" };
        format!("{func}.{prec}_{st}.{}", self.result())
    }

    /// The (columns, rows) of each input.
    fn inputs(&self) -> Vec<(usize, usize)> {
        match self.func {
            Func::CompMult => vec![(self.cols, self.rows); 2],
            Func::Transpose => vec![(self.rows, self.cols)],
        }
    }

    fn expr(&self) -> &'static str {
        match self.func {
            Func::CompMult => "matrixCompMult(in0, in1)",
            Func::Transpose => "transpose(in0)",
        }
    }

    /// The renderbuffer format of each column's attachment
    /// (`getRenderbufferFormatForOutput`: no RGB variant).
    fn format(&self) -> GLenum {
        if self.rows == 2 {
            GL_RG32UI
        } else {
            GL_RGBA32UI
        }
    }

    /// The dwords a pixel of each attachment takes.
    fn dwords(&self) -> Vec<u8> {
        vec![if self.rows == 2 { 2 } else { 4 }; self.cols]
    }

    /// The two shaders of the case, as dEQP's generators write them
    /// (`generateVertexShader`, `generateFragmentShader`,
    /// `generatePassthroughFragmentShader`), integer outputs.
    fn sources(&self, prec: &str, stage: Stage) -> (String, String) {
        let ins = self.inputs();
        let res = self.result();
        let uvec = format!("uvec{}", self.rows);
        let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\n");
        let mut fs = String::from("#version 300 es\n");
        for (i, &(c, r)) in ins.iter().enumerate() {
            vs += &format!("in {prec} {} a_in{i};\n", type_name(c, r));
        }
        let outs: String =
            (0..self.cols).map(|c| format!("layout(location = {c}) out highp {uvec} o_out0_{c};\n")).collect();
        let writes: String = (0..self.cols).map(|c| format!("\to_out0_{c} = floatBitsToUint(out0[{c}]);\n")).collect();
        match stage {
            Stage::Vertex => {
                vs += &format!("flat out {prec} {res} vtx_out0;\n");
                vs += "void main (void)\n{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
                for (i, &(c, r)) in ins.iter().enumerate() {
                    vs += &format!("    {prec} {} in{i} = a_in{i};\n", type_name(c, r));
                }
                vs += &format!("    {prec} {res} out0;\n    out0 = {};\n    vtx_out0 = out0;\n}}\n", self.expr());
                fs += &format!("flat in {prec} {res} vtx_out0;\n{outs}void main (void)\n{{\n");
                fs += &format!("\t{prec} {res} out0 = vtx_out0;\n{writes}}}\n");
            }
            Stage::Fragment => {
                for (i, &(c, r)) in ins.iter().enumerate() {
                    vs += &format!("flat out {prec} {} vtx_in{i};\n", type_name(c, r));
                    fs += &format!("flat in {prec} {} vtx_in{i};\n", type_name(c, r));
                }
                vs += "void main (void)\n{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
                for i in 0..ins.len() {
                    vs += &format!("    vtx_in{i} = a_in{i};\n");
                }
                vs += "}\n";
                fs += &format!("{outs}void main (void)\n{{\n");
                for (i, &(c, r)) in ins.iter().enumerate() {
                    fs += &format!("\t{prec} {} in{i} = vtx_in{i};\n", type_name(c, r));
                }
                fs += &format!("\t{prec} {res} out0;\n\tout0 = {};\n{writes}}}\n", self.expr());
            }
        }
        (vs, fs)
    }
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
        assert_eq!(ok, 1, "{text}\ndid not compile: {:?}", logs());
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
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links:\n{vs}\n{fs}\n{:?}", logs());
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

fn attrib(p: GLuint, name: &str) -> GLuint {
    let c = std::ffi::CString::new(name).unwrap();
    // SAFETY: a plain GL call; a NUL-terminated name.
    let loc = unsafe { glGetAttribLocation(p, c.as_ptr()) };
    assert!(loc >= 0, "{name} is an active attribute");
    loc as GLuint
}

/// The GL objects of one case, deleted when it ends.
struct Case {
    prog: GLuint,
    fbo: GLuint,
    rbs: Vec<GLuint>,
    locs: Vec<GLuint>,
}

impl Drop for Case {
    fn drop(&mut self) {
        // SAFETY: plain GL calls on names this case made.
        unsafe {
            for &l in &self.locs {
                glDisableVertexAttribArray(l);
            }
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glUseProgram(0);
            glDeleteFramebuffers(1, &self.fbo);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glDeleteProgram(self.prog);
            glFinish();
        }
    }
}

/// dEQP's framebuffer setup for `s`: a renderbuffer of the column's format
/// for each column, FB_W x FB_H, attached in order; then glDrawBuffers of
/// all of them. Each step's GL error is checked as dEQP checks it.
fn setup(s: &Shape, prog: GLuint) -> Case {
    let mut c = Case { prog, fbo: 0, rbs: vec![0; s.cols], locs: Vec::new() };
    // SAFETY: plain GL calls; room for the names.
    unsafe {
        glGenFramebuffers(1, &mut c.fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, c.fbo);
        glGenRenderbuffers(s.cols as GLsizei, c.rbs.as_mut_ptr());
        for (i, &rb) in c.rbs.iter().enumerate() {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, s.format(), FB_W as GLsizei, FB_H as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as GLenum, GL_RENDERBUFFER, rb);
        }
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        assert_eq!(glGetError(), GL_NO_ERROR, "{}: Failed to set up framebuffer object: {:?}", s.result(), logs());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        let bufs: Vec<GLenum> = (0..s.cols).map(|i| GL_COLOR_ATTACHMENT0 + i as GLenum).collect();
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glGetError(), GL_NO_ERROR, "{}: glDrawBuffers(): {:?}", s.result(), logs());
        glUseProgram(prog);
    }
    c
}

/// dEQP's draw: FB_W x FB_H viewport, VALUES one-pixel points at the centre
/// of pixel (i % FB_W, i / FB_W), positions and inputs from client arrays,
/// each matrix input column by column at its locations with the whole
/// matrix as the stride.
fn draw(s: &Shape, c: &mut Case) {
    let positions: Vec<f32> = (0..VALUES)
        .flat_map(|i| {
            let (x, y) = ((i % FB_W) as f32, (i / FB_W) as f32);
            [-1.0 + 2.0 * (x + 0.5) / FB_W as f32, -1.0 + 2.0 * (y + 0.5) / FB_H as f32]
        })
        .collect();
    let inputs: Vec<Vec<f32>> = s
        .inputs()
        .iter()
        .enumerate()
        .map(|(k, &(cols, rows))| {
            (0..VALUES * cols * rows).map(|j| ((j * 7 + k * 3) % 97) as f32 * 0.125 - 6.0).collect()
        })
        .collect();
    // SAFETY: the arrays outlive the draw (it ends with the caller's glFinish,
    // and the core stages client arrays when it draws).
    unsafe {
        glViewport(0, 0, FB_W as GLsizei, FB_H as GLsizei);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        let lp = attrib(c.prog, "a_position");
        glVertexAttribPointer(lp, 2, GL_FLOAT, 0, 0, positions.as_ptr() as *const c_void);
        glEnableVertexAttribArray(lp);
        c.locs.push(lp);
        for (k, &(cols, rows)) in s.inputs().iter().enumerate() {
            let base = attrib(c.prog, &format!("a_in{k}"));
            let stride = (cols * rows * 4) as GLsizei;
            for col in 0..cols {
                let l = base + col as GLuint;
                let ptr = inputs[k][col * rows..].as_ptr();
                glVertexAttribPointer(l, rows as GLint, GL_FLOAT, 0, stride, ptr as *const c_void);
                glEnableVertexAttribArray(l);
                c.locs.push(l);
            }
        }
        glDrawArrays(GL_POINTS, 0, VALUES as GLsizei);
        glFinish();
    }
}

/* ---- what the kicks must show ------------------------------------------------------- */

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

/// The frame load's integer rows (src/pvr/backend.rs `FBLOAD_ROWS`,
/// `FBLOAD_TB_ROWS`) for an attachment of `dwords` dwords: (register load,
/// tile-buffer load).
fn load_rows(dwords: u8) -> (usize, usize) {
    match dwords {
        2 => (PVR_INTERNAL_FBLOAD_U32X2, PVR_INTERNAL_FBLOAD_TB_U32X2),
        4 => (PVR_INTERNAL_FBLOAD_U32X4, PVR_INTERNAL_FBLOAD_TB_U32X4),
        d => panic!("no integer row of {d} dwords"),
    }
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

/// The image a DMA program's texture descriptor (shared registers 0..,
/// image word 1's `texaddr` at bits 16..53, the address over four) names.
fn texture_of(dma: &[(u64, u32, u32)]) -> Option<u64> {
    let &(src, n, _) = dma.iter().find(|k| k.2 == 0 && k.1 >= 4)?;
    let w = gpu_words(src, n as usize)?;
    let iw1 = u64::from(w[2]) | u64::from(w[3]) << 32;
    Some(((iw1 >> 16) & 0x3F_FFFF_FFFF) << 2)
}

/// The tile-buffer load objects of the frame in the order recorded: the
/// tile buffer each one's DMA program puts at the load program's pair, and
/// the DMA program.
fn tile_loads(f: &Frame, sh: u16) -> Vec<(u64, &DmaProgram)> {
    f.dma.iter().filter_map(|p| p.iter().find(|k| k.2 == u32::from(sh) && k.1 == 2).map(|&k| (pair_at(k), p))).collect()
}

/// The attachments `l` spills, (attachment, tile buffer), in order.
fn spilled(l: &MrtLayout) -> Vec<(usize, usize)> {
    l.place
        .iter()
        .take(l.targets as usize)
        .enumerate()
        .filter_map(|(i, p)| match p {
            Place::TileBuffer { index } => Some((i, *index as usize)),
            Place::Register { .. } => None,
        })
        .collect()
}

/// Runs one case and checks what its kicks hand the hardware; returns the
/// number of kicks.
fn run(s: &Shape, prec: &str, stage: Stage) -> usize {
    let name = s.case(prec, stage);
    let (vs, fs) = s.sources(prec, stage);
    let prog = program(&vs, &fs);
    let mut c = setup(s, prog);
    let f = frame_of(|| draw(s, &mut c));
    assert_eq!(error(), GL_NO_ERROR, "{name}: Error in draw: {:?}", f.log);
    let bad = ["not restored", "refused", "not drawn", "does not fit", "could not record"];
    assert!(!f.log.iter().any(|l| bad.iter().any(|b| l.contains(b))), "{name}: {:?}", f.log);

    let dwords = s.dwords();
    let l = layout(&dwords).unwrap_or_else(|e| panic!("{name}: the layout: {e:?}"));
    let sp = spilled(&l);
    let surf = if s.rows == 2 { yakogl::backend::GLES_SURF_RG32UI } else { yakogl::backend::GLES_SURF_RGBA32UI };

    /* every kick emits every attachment from the place the layout gives it */
    assert!(!f.kicks.is_empty(), "{name}: drawn");
    assert_eq!(f.eot.len(), f.kicks.len(), "{name}: one end of tile a kick");
    for (n, k) in f.kicks.iter().enumerate() {
        assert_eq!(k.frag.num_rt as usize, s.cols, "{name}: kick {n} emits every attachment");
    }
    let want: Vec<(u32, u32)> = (0..s.cols).map(|i| (u32::from(l.place[i].source_pos()), i as u32)).collect();
    for (n, (_, words)) in f.eot.iter().enumerate() {
        let got: Vec<(u32, u32)> = words.chunks(2).take(s.cols).map(|p| ((p[1] >> 14) & 3, (p[1] >> 16) & 7)).collect();
        assert_eq!(got, want, "{name}: kick {n}: (source_pos, mrt_index) per emit");
    }
    if sp.is_empty() {
        return f.kicks.len();
    }

    /* the draw is cut, and every kick loads each spilled attachment into
     * its own tile buffer by its row's tile-buffer load */
    assert!(f.kicks.len() >= 2, "{name}: a draw of {VALUES} points from client arrays is cut into kicks");
    let (reg_row, tb_row) = load_rows(dwords[sp[0].0]);
    let tb_sh = row(tb_row).tile_buffer_sh;
    let tbs = tile_buffer_gpu();
    let loads = tile_loads(&f, tb_sh);
    let per_kick: Vec<u64> = sp.iter().map(|&(_, k)| tbs[k]).collect();
    let got: Vec<u64> = loads.iter().map(|l| l.0).collect();
    /* (the first kick loads too: dEQP draws with no clear, so the frame
     * starts from what the renderbuffers hold) */
    assert_eq!(got.len(), f.kicks.len() * sp.len(), "{name}: {} kicks, tile-buffer loads {got:x?}", f.kicks.len());
    assert!(
        got.chunks(sp.len()).all(|c| c == per_kick),
        "{name}: each kick loads tile buffers {per_kick:x?}: {got:x?}"
    );
    let tb_programs: Vec<u64> = f
        .fs
        .iter()
        .copied()
        .filter(|&o| gpu_words(HEAP_USC_BASE + o, table_words(tb_row).len()).is_some_and(|w| w == table_words(tb_row)))
        .collect();
    assert!(!tb_programs.is_empty(), "{name}: the {}-dword tile-buffer load runs", dwords[sp[0].0]);

    /* each load reads the memory its attachment's emit stores to */
    let last = &f.eot.last().unwrap().1;
    for (n, chunk) in loads.chunks(sp.len()).enumerate() {
        for (&(i, k), &(tb, dma)) in sp.iter().zip(chunk) {
            assert_eq!(tb, tbs[k]);
            let addr = texture_of(dma).unwrap_or_else(|| panic!("{name}: load {n} of attachment {i}: its texture"));
            assert_ne!(addr, 0);
            let emit = pbe_emit_words(addr, surf, 0, i as u32);
            assert_eq!(
                last[2 * i],
                emit[0],
                "{name}: load {n}: attachment {i} read from 0x{addr:x}, where its emit stores"
            );
        }
    }

    /* the byte model: the last kick's load of each spilled attachment, on
     * the shared registers its DMA program fills, stores what the register
     * load of the same row reads, into the attachment's tile buffer */
    use usc_exec::{run_binary, set_tile_store, take_tile_stores, Inputs, TILE_STORE_DEFAULT};
    set_tile_store(TILE_STORE_DEFAULT);
    let nd = dwords[sp[0].0] as usize;
    for (&(i, k), &(_, dma)) in sp.iter().zip(&loads[loads.len() - sp.len()..]) {
        for (x, y) in [(0u32, 0u32), (4095, 0), (1234, 2), (4095, 3), (15, FB_H as u32 - 1)] {
            let what = format!("{name}: attachment {i} (tile buffer {k}) pixel ({x}, {y})");
            let mut inp = Inputs::new(x * 8 + y + 1);
            inp.nearest = true;
            inp.samples = 1;
            for &(src, n, dst) in dma.iter() {
                let w = gpu_words(src, n as usize).expect("the DMA source");
                inp.shared[dst as usize..(dst + n) as usize].copy_from_slice(&w);
            }
            let (xp, yp) = ((x as f32 + 0.5).to_bits(), (y as f32 + 0.5).to_bits());
            inp.frag_xy = [xp, xp, yp, yp];
            let reg = run_binary(&bytes(table_words(reg_row)), &inp, true)
                .unwrap_or_else(|e| panic!("{what}: the register load runs: {e}"));
            assert_eq!(reg.len(), nd, "{what}: {reg:x?}");
            let _ = take_tile_stores();
            let got = run_binary(&bytes(table_words(tb_row)), &inp, true)
                .unwrap_or_else(|e| panic!("{what}: the tile-buffer load runs: {e}"));
            assert!(got.is_empty(), "{what}: no output register written: {got:x?}");
            let expect: Vec<(u64, u32, u32)> =
                (0..nd).map(|c| (tbs[k] + u64::from(TILE_STORE_DEFAULT.comp[c]), reg[&(c as u32)], 1)).collect();
            assert_eq!(take_tile_stores(), expect, "{what}: (address, dword, mask) stored");
        }
    }
    f.kicks.len()
}

/// The layouts the shapes take (inv-matprec-fbo's table): which attachments
/// spill, and the end-of-tile program.
#[test]
fn the_shapes_spill_as_the_investigation_tabled() {
    use EotProgram::*;
    let table: [((usize, usize), EotProgram, usize); 7] = [
        ((2, 3), Eot2Tb1, 1),
        ((2, 4), Eot2Tb1, 1),
        ((3, 2), Eot3Tb, 1),
        ((3, 3), Eot3Tb12, 2),
        ((3, 4), Eot3Tb12, 2),
        ((4, 2), Eot4Tb { spilled: 2 }, 2),
        ((4, 4), Eot4Tb { spilled: 3 }, 3),
    ];
    for s in SPILLING {
        let l = layout(&s.dwords()).unwrap();
        let key = (s.cols, if s.rows == 3 { 4 } else { s.rows });
        let &(_, prog, n) = table.iter().find(|t| t.0 == key).unwrap();
        assert_eq!((l.program, spilled(&l).len()), (prog, n), "{}", s.result());
    }
    let l = layout(&shape(Func::CompMult, 2, 2).dwords()).unwrap();
    assert_eq!(l.program, Plain { targets: 2 }, "mat2 fits the registers");
}

/// Every failing shape at every precision and stage: no setup error, the
/// draw cut into two or more kicks, each continuation restoring every
/// spilled attachment into its tile buffer (the fix of 86ab29e89).
#[test]
fn the_precision_matrix_cases_restore_their_spilled_columns_across_kicks() {
    let _g = rig();
    for s in SPILLING {
        for prec in PRECISIONS {
            for stage in [Stage::Vertex, Stage::Fragment] {
                let kicks = run(&s, prec, stage);
                assert!(kicks >= 2, "{}", s.case(prec, stage));
            }
        }
    }
}

/// The passing neighbour: `mat2` fits the four output registers, nothing
/// spills, and its draw is one kick.
#[test]
fn the_mat2_neighbour_is_one_kick_without_a_spill() {
    let _g = rig();
    for prec in PRECISIONS {
        for stage in [Stage::Vertex, Stage::Fragment] {
            assert_eq!(run(&shape(Func::CompMult, 2, 2), prec, stage), 1, "{prec} {stage:?}");
        }
    }
}
