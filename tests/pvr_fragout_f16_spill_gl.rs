// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: half-float colour outputs past the pixel's four output
//! registers draw through tile buffer 0 from the GL core (issue #313,
//! family `pvr-f16-array-tilebuffer-spill`: the 24 dEQP-GLES3
//! `fragment_out.array.float.{rg16f,rgba16f}_{lowp,mediump,highp}_{float,
//! vec2,vec3,vec4}` Fails of AM62P tree row 4, docs/notes/
//! pvr-fragout-array-float.md). Three RG16F or RGBA16F attachments (RG16F
//! is kept on the RGBA16F surface) take two output dwords each: r0-1, r2-3
//! and tile buffer 0, layout (3, 1), end-of-tile program `eot3_tb` -- the
//! same path as three RG32I / RGBA16I attachments (tests/pvr_int_spill.rs).
//!
//! tests/pvr_fragout_f16_spill.rs runs the compiler's program and pco's
//! end-of-tile reload through the byte model, from the compiler's side.
//! This file takes the GL core's side (the real `pvr_backend_draw`, the
//! PowerVR command generators and the kick stood in for, as
//! tests/pvr_f16_mrt_gl.rs does):
//!
//! - every one of dEQP's 24 shapes (`layout(location = 0) out <prec> <T>
//!   out0[3]`, each element from a varying) draws: no GL error, no refusal
//!   and no "writes N output(s)" or "not emitted" line (the frame-load quads
//!   of attachments 0 and 1 no longer log a missing output); one kick of
//!   three targets; PBE F16F16F16F16 states at r0, r2 and the tile buffer
//!   (`source_pos` 0); `eot3_tb`; the record of the key's program (four
//!   registers, one tile buffer) whose tile buffer 0 address pair the draw
//!   uploads to `tile_buffer_sh`;
//! - the key's program (the GL core's key, 0x40088621) run through the
//!   host byte model writes elements 0 and 1 to r0-1 and r2-3 as halves,
//!   and element 2's two dwords to tile buffer 0 at the pixel's
//!   `TILED_ST_COMP0` and `1` offsets, under the coverage mask (`vm`
//!   single-sampled, `icm` multisampled), for constant and for varying
//!   elements alike;
//! - the three-RG32I program (the integer `eot3_tb` layout) stores through
//!   the same addresses and masks: the half-float spill is the integer one.
//!
//! HOST-ONLY: no GPU runs and no pixel is read back; the board confirms the
//! picture (AM62P tree row 4).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test pvr_fragout_f16_spill_gl
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,test-knobs every-declared

#![cfg(all(
    feature = "host-test",
    feature = "test-knobs",
    feature = "gpu-powervr",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    not(feature = "no-shader-table"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
/* the stand-ins take the C generators' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::render::{PvrRenderKick, PvrRenderStatic, PVR_RENDER_EOT_MAX_RT};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_QUERY_RENDER_STATIC};
use yakogl::pvr::backend::*;
use yakogl::pvr::ffi::*;
use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key_int_rt, shc_blend_key_rt, ShcIntRt, SHC_BLEND_KEY_REPLACE, SHC_RT_F16X4};

mod usc_exec;

/* ---- the platform ------------------------------------------------------------ */

/* The PowerVR's heap layout (src/pvr/backend.rs, HEAP_*_BASE): init refuses
 * a platform that answers another. */
const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];

struct Alloc {
    /// u64 backing: every u32 view of it is aligned.
    #[allow(dead_code)]
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    bump: [u64; 3],
    allocs: BTreeMap<u64, Alloc>,
    fence: i64,
    log: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// The USC program (`doutu_src0`) and the PBE STATE word pairs of each
/// end-of-tile program built.
static EMITS: Mutex<Vec<(u64, Vec<u32>)>> = Mutex::new(Vec::new());
/// Every PDS DMA kick of the fragment's shared-register upload: (address,
/// dwords, destination register).
static DMAS: Mutex<Vec<(u64, u32, u32)>> = Mutex::new(Vec::new());
/// The PBE REG word pair of attachment 0 of each kick submitted.
static KICKS: Mutex<Vec<(u32, [[u64; 2]; PVR_RENDER_EOT_MAX_RT])>> = Mutex::new(Vec::new());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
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
        p.allocs.insert(gpu, Alloc { mem });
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

/// The "GPU": records the kick's PBE REG words and completes it.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<PvrRenderKick>() {
        return -22;
    }
    // SAFETY: a PvrRenderKick (the length says so).
    let k = unsafe { *(kick as *const PvrRenderKick) };
    KICKS.lock().unwrap_or_else(|e| e.into_inner()).push((k.frag.num_rt, k.frag.pbe_word));
    with_platform(|p| {
        p.fence += 1;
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
            DMAS.lock().unwrap_or_else(|e| e.into_inner()).push((k.address, k.dwords, k.dest_offset));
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

/// Records the first PBE STATE word pair of each end-of-tile program.
#[no_mangle]
unsafe extern "C" fn pvr_pds_generate_pixel_event_tq(
    doutu_src0: u64,
    emit_words: *const u32,
    num_rt: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    data_size_dw: *mut u32,
    code_size_dw: *mut u32,
) -> i32 {
    // SAFETY: the backend's emit words, buffers and sizes.
    unsafe {
        EMITS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((doutu_src0, core::slice::from_raw_parts(emit_words, 2 * num_rt as usize).to_vec()));
        core::ptr::copy_nonoverlapping([*emit_words, *emit_words.add(1), 0, 0].as_ptr(), data_out, 4);
        core::ptr::copy_nonoverlapping([0x0E0E_0000, 0].as_ptr(), code_out, 2);
        *data_size_dw = 4;
        *code_size_dw = 2;
    }
    0
}

/* ---- the context ------------------------------------------------------------- */

const CANVAS: i32 = 16;
/// The target's size: a whole tile, so the stride is the width.
const SIZE: i32 = 16;

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn shader(type_: GLenum, src: &CStr) -> GLuint {
    let p = src.as_ptr();
    // SAFETY: plain GL calls; `p` is a NUL-terminated string.
    unsafe {
        let s = glCreateShader(type_);
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "shader compile failed: {:?}", logs());
        s
    }
}

/// The one context and backend of the file, set up once; the tests take turns.
/// Three draw buffers are on for the whole file.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    /* a refusal another test of the file logged first through glog_once!
     * logs again */
    yakogl::osal::new_log_epoch();
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_pvr;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            yakogl::pvr::debug::pvr_debug_set_draw_targets(3);
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            CTX = context::gl_context_create(CANVAS as u32, CANVAS as u32);
            assert!(!CTX.is_null(), "{:?}", logs());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_BLEND);
        glColorMask(1, 1, 1, 1);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

static POS: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

/// A framebuffer of `SIZE`-square renderbuffers of the given formats on
/// attachments 0.., every one a draw buffer, bound.
struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Fbo {
    fn new(formats: &[GLenum]) -> Fbo {
        let n = formats.len();
        let (mut fb, mut rbs) = (0, vec![0; n]);
        // SAFETY: room for the names; plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenRenderbuffers(n as i32, rbs.as_mut_ptr());
            let mut bufs = Vec::new();
            for (i, (&rb, &f)) in rbs.iter().zip(formats).enumerate() {
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, f, SIZE, SIZE);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
                bufs.push(GL_COLOR_ATTACHMENT0 + i as u32);
            }
            glDrawBuffers(n as i32, bufs.as_ptr());
            assert_eq!(glGetError(), GL_NO_ERROR, "building the framebuffer");
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        }
        Fbo { fb, rbs }
    }
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names made by `new`.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as i32, self.rbs.as_ptr());
            glFinish();
        }
    }
}

/// The PBE STATE word 1 of one emit, decoded (pbestate.xml STATE_WORD1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Emit {
    packmode: u32,
    norm: u32,
    source_format: u32,
    /// The first output register of the source (`source_pos`, in dwords).
    source_pos: u32,
    mrt_index: u32,
}

fn decode(w1: u32) -> Emit {
    Emit {
        packmode: (w1 >> 7) & 0x3f,
        norm: (w1 >> 13) & 1,
        source_format: (w1 >> 19) & 1,
        source_pos: (w1 >> 14) & 3,
        mrt_index: (w1 >> 16) & 7,
    }
}

/// What one frame of a draw handed the hardware.
#[derive(Debug)]
struct Frame {
    /// Every PBE STATE pair the one end-of-tile program was built from.
    emits: Vec<Emit>,
    /// The end-of-tile program's USC code (the stand-in's addresses).
    eot: u64,
    /// The kick's `num_rt`.
    num_rt: u32,
    /// The shared-register uploads of the draw: (address, dwords, register).
    dmas: Vec<(u64, u32, u32)>,
}

/// Draws one triangle over the bound framebuffer with `vs` and `fs`, no clear, then
/// submits; the frame, or the GL error of the draw.
fn drawn(vs: &str, fs: &str) -> Result<Frame, GLenum> {
    let (e, frame) = try_draw(vs, fs);
    match (e, frame) {
        (GL_NO_ERROR, Some(f)) => Ok(f),
        (GL_NO_ERROR, None) => panic!("no error and no frame: {:?}", logs()),
        (e, _) => Err(e),
    }
}

/// [`drawn`] without the assertion that a frame came out: the GL error and,
/// when the back end recorded the draw, its frame. A draw the back end
/// refuses gives an error or, for a variant it cannot build, no frame.
fn try_draw(vs: &str, fs: &str) -> (GLenum, Option<Frame>) {
    EMITS.lock().unwrap().clear();
    KICKS.lock().unwrap().clear();
    DMAS.lock().unwrap().clear();
    with_platform(|p| p.log.clear());
    let src = std::ffi::CString::new(fs).unwrap();
    let vsrc = std::ffi::CString::new(vs).unwrap();
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, &vsrc));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &src));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed: {:?}", logs());
        glViewport(0, 0, SIZE, SIZE);
        glUseProgram(p);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        let e = glGetError();
        glFlush();
        if e != GL_NO_ERROR {
            return (e, None);
        }
    }
    let emits = EMITS.lock().unwrap().clone();
    let kicks = KICKS.lock().unwrap().clone();
    if emits.is_empty() && kicks.is_empty() {
        return (GL_NO_ERROR, None);
    }
    assert_eq!(emits.len(), 1, "one end-of-tile program: {:?}", logs());
    assert_eq!(kicks.len(), 1, "one kick: {:?}", logs());
    let dmas = DMAS.lock().unwrap().clone();
    let (eot, words) = &emits[0];
    let emits = words.chunks(2).map(|p| decode(p[1])).collect();
    (GL_NO_ERROR, Some(Frame { emits, eot: *eot, num_rt: kicks[0].0, dmas }))
}

/* ---- the cases ----------------------------------------------------------------- */

/* PBE packmodes and source formats (csbgen/rogue/pbestate.xml, the values of
 * src/pvr/csbgen.rs `ROGUE_PBESTATE_PACKMODE_*`) */
const F16F16F16F16: u32 = 0x0a;
const SOURCE_F16: u32 = 0;

const fn emit(packmode: u32, source_pos: u32, mrt_index: u32) -> Emit {
    Emit { packmode, norm: 0, source_format: SOURCE_F16, source_pos, mrt_index }
}

/// What the chain built for one key.
struct Rec {
    num_outputs: u8,
    num_tile_buffers: u8,
    tile_buffer_sh: u16,
    image: Vec<u8>,
}

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// The fragment program `src` under the variant `key`.
fn compile_for(src: &str, key: u32) -> Rec {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).unwrap_or_else(|e| panic!("chain: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        Rec {
            num_outputs: rec.num_outputs,
            num_tile_buffers: rec.num_tile_buffers,
            tile_buffer_sh: rec.tile_buffer_sh,
            image: code.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    })
    .unwrap()
}

/// `n` dwords of the platform's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u32> {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an allocation");
        let off = (gpu - base) as usize;
        // SAFETY: the allocation's u64 backing, read as the u32s it holds.
        let words = unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, a.mem.len() * 2) };
        words[off / 4..off / 4 + n].to_vec()
    })
}

/// No line of the draw says its variant was missing or the draw refused.
fn assert_not_refused(what: &str) {
    let l = logs();
    assert!(!l.iter().any(|s| s.contains("no fragment shader variant") || s.contains("refused")), "{what}: {l:?}");
}

const TYPES: [(&str, usize); 4] = [("float", 1), ("vec2", 2), ("vec3", 3), ("vec4", 4)];

/// A shader of dEQP's `array.float` shape: `out0[3]` of `<prec> <ty>`,
/// element k given the values `vals[k]` (the components `ty` has).
fn const_fs(prec: &str, ty: &str, n: usize, vals: [[f32; 4]; 3]) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\n");
    s += &format!("layout(location = 0) out {prec} {ty} out0[3];\nvoid main() {{\n");
    for (k, v) in vals.iter().enumerate() {
        let c: Vec<String> = v[..n].iter().map(|x| format!("{x:?}")).collect();
        s += &format!("  out0[{k}] = {ty}({});\n", c.join(", "));
    }
    s + "}\n"
}

/// dEQP's own pair for `array.float.<format>_<prec>_<ty>`
/// (es3fFragmentOutputTests.cpp): each element of `out0[3]` from a varying
/// `var0_k` the vertex shader passes on.
fn varying_shaders(prec: &str, ty: &str) -> (String, String) {
    let mut vs = String::from("#version 300 es\nlayout(location = 0) in highp vec4 pos;\n");
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    for k in 0..3 {
        vs += &format!("out {prec} {ty} var0_{k};\n");
        fs += &format!("in {prec} {ty} var0_{k};\n");
    }
    vs += "void main() {\n  gl_Position = pos;\n";
    fs += &format!("layout(location = 0) out {prec} {ty} out0[3];\nvoid main() {{\n");
    for k in 0..3 {
        vs += &format!("  var0_{k} = {ty}({}.0);\n", k + 1);
        fs += &format!("  out0[{k}] = var0_{k};\n");
    }
    (vs + "}\n", fs + "}\n")
}

/// Three distinct elements, every component exact as a half.
const VALS: [[f32; 4]; 3] = [[1.0, 0.5, 0.25, 2.0], [-1.0, 4.0, 0.125, 0.75], [3.0, -0.5, 8.0, 0.0625]];

fn half(x: f32) -> u32 {
    u32::from(usc_exec::f32_to_f16(x))
}

const KEY: u32 = SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(SHC_RT_F16X4);

/// The 24 dEQP cases: three RG16F or RGBA16F attachments draw through tile
/// buffer 0, as designed.
#[test]
fn the_24_deqp_array_float_cases_draw_through_tile_buffer_0() {
    let _g = rig();
    assert_eq!(KEY, 0x4008_8621, "the GL core's key of the draw");
    let mut n = 0;
    for format in [GL_RG16F, GL_RGBA16F] {
        let _f = Fbo::new(&[format; 3]);
        for prec in ["lowp", "mediump", "highp"] {
            for (ty, _) in TYPES {
                let what = format!("{format:#x} {prec} {ty}");
                let (vs, fs) = varying_shaders(prec, ty);
                let frame = drawn(&vs, &fs).unwrap_or_else(|e| panic!("{what}: draw error {e:#x}: {:?}", logs()));
                assert_not_refused(&what);
                let l = logs();
                assert!(!l.iter().any(|s| s.contains("but the fragment shader writes")), "{what}: {l:?}");
                assert!(!l.iter().any(|s| s.contains("not emitted")), "{what}: {l:?}");
                assert_eq!(frame.num_rt, 3, "{what}: kick num_rt");
                let want = [emit(F16F16F16F16, 0, 0), emit(F16F16F16F16, 2, 1), emit(F16F16F16F16, 0, 2)];
                assert_eq!(frame.emits[..3], want, "{what}: PBE states r0-1, r2-3, the tile buffer");
                assert!(frame.emits[3..].iter().all(|e| *e == decode(0)), "{what}: {:?}", frame.emits);
                assert_eq!(frame.eot, 0x2003, "{what}: eot3_tb");

                let rec = compile_for(&fs, KEY);
                assert_eq!((rec.num_outputs, rec.num_tile_buffers), (4, 1), "{what}: r0-r3 and one tile buffer");
                let sh = u32::from(rec.tile_buffer_sh);
                let &(addr, _, _) = frame
                    .dmas
                    .iter()
                    .find(|d| d.1 == 2 && d.2 == sh)
                    .unwrap_or_else(|| panic!("{what}: two dwords to sh{sh}: {:x?}", frame.dmas));
                let tb0 = HEAP_GENERAL_BASE + 0x3E00_0000;
                assert_eq!(read_gpu(addr, 2), [tb0 as u32, (tb0 >> 32) as u32], "{what}: tile buffer 0");
                n += 1;
            }
        }
    }
    assert_eq!(n, 24);
}

/// The tile stores of one byte-model run: (address, data dword, mask).
type Stores = Vec<(u64, u32, u32)>;

/// Tile buffer 0's address as the byte-model runs place it.
const TB0: u64 = 0x80_3E00_0000;

/// The byte model's run of `rec` with tile buffer 0 at [`TB0`] (the shared
/// pair the record names), `samples` per pixel, the iterated values `coeff`
/// (or the sentinel): the pixel outputs and the tile stores.
fn run_spill(rec: &Rec, samples: u32, coeff: Option<Vec<u32>>) -> (BTreeMap<u32, u32>, Stores) {
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    let sh = rec.tile_buffer_sh as usize;
    inp.shared[sh] = TB0 as u32;
    inp.shared[sh + 1] = (TB0 >> 32) as u32;
    inp.samples = samples;
    inp.savmsk = 0x1;
    if let Some(c) = coeff {
        inp.coeff = c;
    }
    usc_exec::set_tile_store(usc_exec::TileStore { comp: [0x40, 0x44, 0x48, 0x4c, 0, 0, 0, 0], icm: 0xb });
    usc_exec::take_tile_stores();
    usc_exec::take_pixout_writes();
    let out = usc_exec::run_binary(&rec.image, &inp, true);
    usc_exec::set_tile_store(usc_exec::TILE_STORE_DEFAULT);
    let out = out.unwrap_or_else(|e| panic!("byte model: {e}"));
    assert_eq!(usc_exec::take_pixout_writes().len(), 4, "r0-r3 written once each");
    (out, usc_exec::take_tile_stores())
}

/// The four dwords of elements 0 and 1 in r0-r3 and the two of element 2
/// stored to tile buffer 0 at `TILED_ST_COMP0` and `1`: `want(k, c)` is
/// component c of element k, of which the first `n` are checked.
fn check_spill(
    what: &str,
    out: &BTreeMap<u32, u32>,
    stores: &[(u64, u32, u32)],
    n: usize,
    want: impl Fn(usize, usize) -> f32,
) {
    let regs = [out[&0], out[&1], out[&2], out[&3]];
    let st: Vec<u32> = stores.iter().map(|s| s.1).collect();
    assert_eq!(stores.len(), 2, "{what}: two tile stores: {stores:x?}");
    assert_eq!((stores[0].0, stores[1].0), (TB0 + 0x40, TB0 + 0x44), "{what}: TILED_ST_COMP0 and 1 in tile buffer 0");
    for k in 0..3 {
        let dw = if k < 2 { [regs[2 * k], regs[2 * k + 1]] } else { [st[0], st[1]] };
        for c in 0..n {
            let h = (dw[c / 2] >> (16 * (c % 2))) & 0xffff;
            assert_eq!(h, half(want(k, c)), "{what}: element {k} component {c}: r {regs:x?} tile {st:x?}");
        }
    }
}

/// The key's program puts elements 0 and 1 in r0-1 and r2-3 and stores
/// element 2's two dwords to tile buffer 0 at the pixel's offsets, under
/// the coverage mask: constant elements and dEQP's varyings alike.
#[test]
fn the_spilled_element_is_stored_to_tile_buffer_0() {
    /* the GL tests compile through the same arena */
    let _g = rig();
    for (ty, n) in TYPES {
        let rec = compile_for(&const_fs("highp", ty, n, VALS), KEY);
        assert_eq!((rec.num_outputs, rec.num_tile_buffers), (4, 1), "{ty}");
        let (out, stores) = run_spill(&rec, 1, None);
        check_spill(ty, &out, &stores, n, |k, c| VALS[k][c]);
        assert_eq!((stores[0].2, stores[1].2), (1, 1), "{ty}: single-sampled: the vm mask");
        let (_, stores) = run_spill(&rec, 4, None);
        assert_eq!(stores.iter().map(|s| s.2).collect::<Vec<_>>(), [0xb, 0xb], "{ty}: multisampled: the icm mask");

        /* dEQP's varyings: coefficient i iterates to i, so element k's
         * component c is its plane's first coefficient + 4c */
        let (_, fs) = varying_shaders("mediump", ty);
        let rec = compile_for(&fs, KEY);
        let coeff = (0..256).map(|i| (i as f32).to_bits()).collect();
        let (out, stores) = run_spill(&rec, 1, Some(coeff));
        let base = |k: usize| -> f32 {
            let dw = match k {
                0 => out[&0],
                1 => out[&2],
                _ => stores[0].1,
            };
            usc_exec::f16_to_f32((dw & 0xffff) as u16)
        };
        let b = [base(0), base(1), base(2)];
        assert!(b[0] != b[1] && b[1] != b[2] && b[0] != b[2], "{ty}: three varyings: {b:?}");
        check_spill(&format!("{ty} varyings"), &out, &stores, n, |k, c| b[k] + 4.0 * c as f32);
    }
}

/// Three RG32I attachments (the integer `eot3_tb` layout, issue #313's
/// integer spill) store through the same tile-buffer addresses and masks
/// as three RGBA16F: the half-float spill is the integer one.
#[test]
fn the_f16_spill_is_the_integer_spill() {
    let _g = rig();
    let f16 = compile_for(&const_fs("highp", "vec4", 4, VALS), KEY);
    let ints = "#version 300 es\nlayout(location = 0) out highp ivec2 out0[3];\nvoid main() {\n  out0[0] = ivec2(1, 2);\n  out0[1] = ivec2(3, 4);\n  out0[2] = ivec2(5, -6);\n}\n";
    let key = shc_blend_key_int_rt(ShcIntRt { channels: 2, bits: 32, signed: true });
    let int = compile_for(ints, key);
    assert_eq!((int.num_outputs, int.num_tile_buffers), (4, 1), "RG32I x3: r0-r3 and one tile buffer");
    let (out, si) = run_spill(&int, 1, None);
    assert_eq!((out[&0], out[&1], out[&2], out[&3]), (1, 2, 3, 4), "RG32I elements 0 and 1: {out:x?}");
    assert_eq!(si.iter().map(|s| s.1).collect::<Vec<_>>(), [5, (-6i32) as u32], "RG32I element 2");
    let (_, sf) = run_spill(&f16, 1, None);
    let shape = |s: &[(u64, u32, u32)]| s.iter().map(|&(a, _, m)| (a, m)).collect::<Vec<_>>();
    assert_eq!(shape(&sf), shape(&si), "the same addresses and masks");
}
