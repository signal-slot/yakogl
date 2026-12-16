// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
//! dEQP-GLES3 `shaders.builtin_functions.precision.{matrixcompmult,
//! outerproduct,transpose}.{lowp,mediump,highp}_{vertex,fragment}.{mat2x3,
//! mat2x4,mat3x2,mat3,mat3x4}` (90 cases) on the PowerVR online back end,
//! through the GL core on the host: the G2-G4 counterpart of
//! tests/pvr_mat4_precision.rs (docs/notes/pvr-precision-matrix.md, 5.3).
//!
//! dEQP's shader executor (`FragmentOutExecutor`, VK-GL-CTS 93bca01
//! `modules/glshared/glsShaderExecUtil.cpp`, Apache-2.0, Copyright 2014 The
//! Android Open Source Project) writes each column of a matrix result to its
//! own integer output: a `vec2` column to RG32UI, a `vec3` or `vec4` column
//! to RGBA32UI. The attachments of one layout then take more than the
//! pixel's four output registers, and the ones that do not fit are stored to
//! tile buffers (`pvr::mrt_layout`):
//!
//! | sizes | attachments | registers | tile buffers | program |
//! |---|---|---|---|---|
//! | `mat2x3`, `mat2x4` | 2 x RGBA32UI | 4 | 1 | `Eot2Tb1` |
//! | `mat3x2` | 3 x RG32UI | 4 | 1 | `Eot3Tb` |
//! | `mat3`, `mat3x4` | 3 x RGBA32UI | 4 | 2 | `Eot3Tb12` |
//!
//! Each program is drawn through the real `pvr_backend_draw` with the kick
//! stood in for (as tests/pvr_int_spill.rs does) and checked for: no GL error
//! and no refusal line; one kick of every target; the end-of-tile program;
//! each attachment's PBE state (a spilled one's source at dword 0); and the
//! record of the layout's key. The highp fragment cases also run the USC
//! bytes under the R32UI variant through the host byte model (tests/usc_exec
//! `run_binary`) and compare each column's first component with the CPU's.
//! `mat2` (2 x RG32UI, four dwords) stays a plain two-target draw.
//!
//! HOST-ONLY: no GPU runs. The byte model has no tile-buffer store, so the
//! spilled dwords are checked through the PBE state only.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test pvr_mat23_precision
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

use yakogl::backend;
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
use yakogl::pvr::mrt_layout::{layout, EotProgram, Place};
use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key_int_rt, ShcIntRt};
use yakogl::target_key::gles_surf_target_key;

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
/// The PBE STATE word pair of each end-of-tile program built (slot 0).
static EMITS: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());
/// The DOUTU task control (the end-of-tile USC program) of each end-of-tile
/// PDS program built.
static DOUTUS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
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
    DOUTUS.lock().unwrap_or_else(|e| e.into_inner()).push(doutu_src0);
    // SAFETY: the backend's emit words, buffers and sizes.
    unsafe {
        EMITS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(core::slice::from_raw_parts(emit_words, 2 * num_rt as usize).to_vec());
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

fn shader(type_: GLenum, src: &str) -> GLuint {
    let src = std::ffi::CString::new(src).unwrap();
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
/// Four draw buffers are on for the whole file (the test knob
/// `pvr_debug_set_draw_targets(4)`: the executor's four-column matrix results
/// take four, whatever the build's own count is).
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
            yakogl::pvr::debug::pvr_debug_set_draw_targets(4);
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

fn ctx() -> &'static GlContext {
    // SAFETY: set once in `rig`, never freed; read under the lock.
    unsafe { &*CTX }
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
    /// The kick's `num_rt`.
    num_rt: u32,
    /// The end-of-tile USC program's DOUTU task control.
    doutu: u64,
}

/// Draws one triangle over the bound framebuffer with the program of `vs`
/// and `fs` (its position attribute is `a_position`), no clear, then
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
    DOUTUS.lock().unwrap().clear();
    KICKS.lock().unwrap().clear();
    with_platform(|p| p.log.clear());
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed: {:?}", logs());
        let at = glGetAttribLocation(p, c"a_position".as_ptr());
        assert!(at >= 0, "a_position has a location");
        glViewport(0, 0, SIZE, SIZE);
        glUseProgram(p);
        glVertexAttribPointer(at as GLuint, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(at as GLuint);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        let e = glGetError();
        glFlush();
        glDisableVertexAttribArray(at as GLuint);
        glUseProgram(0);
        glDeleteProgram(p);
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
    let doutu = DOUTUS.lock().unwrap()[0];
    (GL_NO_ERROR, Some(Frame { emits: emits[0].chunks(2).map(|p| decode(p[1])).collect(), num_rt: kicks[0].0, doutu }))
}

/* ---- the lists ------------------------------------------------------------------- */

/* PBE packmodes and source format (csbgen/rogue/pbestate.xml) */
const U32U32U32U32: u32 = 0x0b;
const U32U32: u32 = 0x28;
const SOURCE_8: u32 = 1;

/// The stood-in static slots (`p_query`) of the tile-buffer programs.
fn slot(p: EotProgram) -> u64 {
    match p {
        EotProgram::Eot2Tb1 => 0x2002,
        EotProgram::Eot3Tb => 0x2003,
        EotProgram::Eot3Tb12 => 0x2001,
        EotProgram::Eot4Tb { spilled: 1 } => 0x2004,
        EotProgram::Eot4Tb { spilled: 2 } => 0x3002,
        EotProgram::Eot4Tb { .. } => 0x3003,
        EotProgram::Plain { targets } => 0x1000 + u64::from(targets),
    }
}

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// The record of the fragment program `src` under the variant `key`: its
/// `num_outputs`, `num_tile_buffers` and `blend_key`, or the refusal.
fn record_for(src: &str, key: u32) -> Result<(u8, u8, u32), String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| format!("front end: {}", e.msg))?;
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).map_err(|e| format!("chain: {e:?}"))?;
        Ok((rec.num_outputs, rec.num_tile_buffers, rec.blend_key))
    })
    .unwrap()
}

/// `n` attachments of one integer format drawn with `vs` and `fs`, end to
/// end: the layout is `mrt_layout::layout`'s for the format's dwords, and
/// the draw, the kick, the end-of-tile program, the PBE states and the
/// record of the layout's key all follow it. `want` is the end-of-tile
/// program and the tile buffers the caller expects of the list.
fn check(name: &str, format: GLenum, packmode: u32, n: usize, vs: &str, fs: &str, want: (EotProgram, u8)) {
    let _g = rig();
    let _f = Fbo::new(&vec![format; n]);

    /* one layout everywhere: no mixed key, the layout's own key */
    let surf = fb_target_format_n(ctx(), 0);
    assert!((1..n).all(|i| fb_target_format_n(ctx(), i as u8) == surf), "{name}: one surface format");
    let key = gles_surf_target_key(surf).unwrap_or_else(|| panic!("{name}: a key"));
    let l = backend::gles_surf_int_layout(surf).unwrap_or_else(|| panic!("{name}: an integer layout"));
    let rt = ShcIntRt { channels: l.channels, bits: l.bits, signed: l.signed };
    assert_eq!(key, shc_blend_key_int_rt(rt), "{name}: the layout's key");
    assert_eq!(yakogl::gl::target_keys::draw_mixed_key(ctx()), None, "{name}: no mixed key");

    /* where each attachment goes, and the program that emits that */
    let lay = layout(&vec![rt.dwords() as u8; n]).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    assert_eq!((lay.program, lay.tile_buffers), want, "{name}: the layout");
    assert!(lay.tile_buffers != 0, "{name}: past the four registers");

    /* the draw is accepted: one kick of every target, the end-of-tile
     * program of the layout, each attachment's PBE state */
    let frame = drawn(vs, fs).unwrap_or_else(|e| panic!("{name}: draw error {e:#x}: {:?}", logs()));
    assert_eq!(frame.num_rt as usize, n, "{name}: kick num_rt");
    assert_eq!(frame.doutu, slot(lay.program), "{name}: the end-of-tile program ({})", lay.program.name());
    let pbe: Vec<Emit> = (0..n)
        .map(|i| Emit {
            packmode,
            norm: 0,
            source_format: SOURCE_8,
            source_pos: u32::from(lay.place[i].source_pos()),
            mrt_index: i as u32,
        })
        .collect();
    assert_eq!(frame.emits[..n], pbe[..], "{name}: PBE states");
    assert!(frame.emits[n..].iter().all(|e| *e == decode(0)), "{name}: no further state");
    let spilled = (0..n).filter(|&i| matches!(lay.place[i], Place::TileBuffer { .. })).count();
    assert_eq!(spilled, usize::from(lay.tile_buffers), "{name}: the spilled attachments");
    assert!((n - spilled..n).all(|i| pbe[i].source_pos == 0), "{name}: a spilled source is at dword 0");
    let bad = ["refused", "no fragment shader variant", "not emitted"];
    assert!(!logs().iter().any(|l| bad.iter().any(|b| l.contains(b))), "{name}: {:?}", logs());

    /* the program of the key: the registers of the attachments that fit,
     * the tile buffers of the others, and the key the back end checks */
    assert_eq!(record_for(fs, key), Ok((lay.output_regs, lay.tile_buffers, key)), "{name}: the record");
}

const PRECISIONS: [&str; 3] = ["lowp", "mediump", "highp"];

/// Columns and rows of a GLSL matrix or vector type (a vector: one column).
fn shape(t: &str) -> (usize, usize) {
    match t {
        "vec2" => (1, 2),
        "vec3" => (1, 3),
        "vec4" => (1, 4),
        "mat2" => (2, 2),
        "mat2x3" => (2, 3),
        "mat2x4" => (2, 4),
        "mat3x2" => (3, 2),
        "mat3" => (3, 3),
        "mat3x4" => (3, 4),
        "mat4x2" => (4, 2),
        "mat4x3" => (4, 3),
        _ => panic!("no shape for {t}"),
    }
}

/// One case shape: the function, the argument types, the return type (the
/// case's name) and the statement.
struct Case {
    func: &'static str,
    ins: &'static [&'static str],
    out: &'static str,
    stmt: &'static str,
}

const MCM: &str = "out0 = matrixCompMult(in0, in1);";
const OUTER: &str = "out0 = outerProduct(in0, in1);";
const TRANS: &str = "out0 = transpose(in0);";

/// The 15 shapes of G2-G4 (`mat2x3`, `mat2x4`, `mat3x2`, `mat3`, `mat3x4`,
/// three functions each).
const CASES: &[Case] = &[
    Case { func: "matrixcompmult", ins: &["mat2x3", "mat2x3"], out: "mat2x3", stmt: MCM },
    Case { func: "matrixcompmult", ins: &["mat2x4", "mat2x4"], out: "mat2x4", stmt: MCM },
    Case { func: "matrixcompmult", ins: &["mat3x2", "mat3x2"], out: "mat3x2", stmt: MCM },
    Case { func: "matrixcompmult", ins: &["mat3", "mat3"], out: "mat3", stmt: MCM },
    Case { func: "matrixcompmult", ins: &["mat3x4", "mat3x4"], out: "mat3x4", stmt: MCM },
    Case { func: "outerproduct", ins: &["vec3", "vec2"], out: "mat2x3", stmt: OUTER },
    Case { func: "outerproduct", ins: &["vec4", "vec2"], out: "mat2x4", stmt: OUTER },
    Case { func: "outerproduct", ins: &["vec2", "vec3"], out: "mat3x2", stmt: OUTER },
    Case { func: "outerproduct", ins: &["vec3", "vec3"], out: "mat3", stmt: OUTER },
    Case { func: "outerproduct", ins: &["vec4", "vec3"], out: "mat3x4", stmt: OUTER },
    Case { func: "transpose", ins: &["mat3x2"], out: "mat2x3", stmt: TRANS },
    Case { func: "transpose", ins: &["mat4x2"], out: "mat2x4", stmt: TRANS },
    Case { func: "transpose", ins: &["mat2x3"], out: "mat3x2", stmt: TRANS },
    Case { func: "transpose", ins: &["mat3"], out: "mat3", stmt: TRANS },
    Case { func: "transpose", ins: &["mat4x3"], out: "mat3x4", stmt: TRANS },
];

/// The regression row: `mat2` fits the registers.
const MAT2: &[Case] = &[
    Case { func: "matrixcompmult", ins: &["mat2", "mat2"], out: "mat2", stmt: MCM },
    Case { func: "outerproduct", ins: &["vec2", "vec2"], out: "mat2", stmt: OUTER },
    Case { func: "transpose", ins: &["mat2"], out: "mat2", stmt: TRANS },
];

/// The executor's integer outputs of `out0`: their declarations and the
/// per-column writes.
fn outputs(out: &str) -> (String, String) {
    let (cols, rows) = shape(out);
    let mut decl = String::new();
    let mut write = String::new();
    for c in 0..cols {
        decl += &format!("layout(location = {c}) out highp uvec{rows} o_out0_{c};\n");
        write += &format!("    o_out0_{c} = floatBitsToUint(out0[{c}]);\n");
    }
    (decl, write)
}

/// The `_vertex` case: the vertex shader evaluates, a flat varying carries
/// the result, the fragment shader writes its columns.
fn vertex_case(p: &str, c: &Case) -> (String, String) {
    let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\n");
    for (i, t) in c.ins.iter().enumerate() {
        vs += &format!("in {p} {t} a_in{i};\n");
    }
    vs += &format!("flat out {p} {} vtx_out_out0;\nvoid main (void)\n{{\n", c.out);
    vs += "    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
    for (i, t) in c.ins.iter().enumerate() {
        vs += &format!("    {p} {t} in{i} = a_in{i};\n");
    }
    vs += &format!("    {p} {} out0;\n    {}\n    vtx_out_out0 = out0;\n}}\n", c.out, c.stmt);
    let (decl, write) = outputs(c.out);
    let fs = format!(
        "#version 300 es\nflat in {p} {o} vtx_out_out0;\n{decl}void main (void)\n{{\n    {p} {o} out0 = vtx_out_out0;\n{write}}}\n",
        o = c.out
    );
    (vs, fs)
}

/// The `_fragment` case: flat varyings carry the arguments, the fragment
/// shader evaluates and writes the columns.
fn fragment_case(p: &str, c: &Case) -> (String, String) {
    let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\n");
    for (i, t) in c.ins.iter().enumerate() {
        vs += &format!("in {p} {t} a_in{i};\nflat out {p} {t} vtx_out_in{i};\n");
    }
    vs += "void main (void)\n{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
    for i in 0..c.ins.len() {
        vs += &format!("    vtx_out_in{i} = a_in{i};\n");
    }
    vs += "}\n";
    let (decl, write) = outputs(c.out);
    let mut fs = String::from("#version 300 es\n");
    for (i, t) in c.ins.iter().enumerate() {
        fs += &format!("flat in {p} {t} vtx_out_in{i};\n");
    }
    fs += &decl;
    fs += "void main (void)\n{\n";
    for (i, t) in c.ins.iter().enumerate() {
        fs += &format!("    {p} {t} in{i} = vtx_out_in{i};\n");
    }
    fs += &format!("    {p} {} out0;\n    {}\n{write}}}\n", c.out, c.stmt);
    (vs, fs)
}

/// Every attachment of the case is of one format: RG32UI for a `vec2`
/// column, RGBA32UI for `vec3` and `vec4`.
fn format_of(out: &str) -> (GLenum, u32) {
    match shape(out).1 {
        2 => (GL_RG32UI, U32U32),
        _ => (GL_RGBA32UI, U32U32U32U32),
    }
}

/// The end-of-tile program and tile buffers dEQP's executor needs of `out`.
fn want_of(out: &str) -> (EotProgram, u8) {
    match (shape(out).0, shape(out).1) {
        (2, 3 | 4) => (EotProgram::Eot2Tb1, 1),
        (3, 2) => (EotProgram::Eot3Tb, 1),
        (3, 3 | 4) => (EotProgram::Eot3Tb12, 2),
        s => panic!("no spilled layout for {s:?}"),
    }
}

/* ---- the 90 cases through the GL core --------------------------------------------- */

/// `precision.{matrixcompmult,outerproduct,transpose}.{lowp,mediump,highp}_
/// {vertex,fragment}.{mat2x3,mat2x4,mat3x2,mat3,mat3x4}`: every program
/// links and draws at the build's draw-target count, with the layout, the
/// end-of-tile program, the PBE states and the record of the table above.
#[test]
fn the_90_matrix_executor_cases_draw_with_a_tile_buffer_spill() {
    let mut drawn = 0;
    for p in PRECISIONS {
        for c in CASES {
            let (format, packmode) = format_of(c.out);
            let want = want_of(c.out);
            let n = shape(c.out).0;
            for (stage, (vs, fs)) in [("vertex", vertex_case(p, c)), ("fragment", fragment_case(p, c))] {
                let name = format!("precision.{}.{p}_{stage}.{}", c.func, c.out);
                check(&name, format, packmode, n, &vs, &fs, want);
                drawn += 1;
            }
        }
    }
    assert_eq!(drawn, 90);
}

/// `mat2` (two RG32UI, four dwords) fits the registers: it stays the plain
/// two-target program, four registers, no tile buffer.
#[test]
fn mat2_stays_a_plain_two_target_draw() {
    let mut drawn = 0;
    for p in PRECISIONS {
        for c in MAT2 {
            let _g = rig();
            let _f = Fbo::new(&[GL_RG32UI, GL_RG32UI]);
            let name = format!("precision.{}.{p}.mat2", c.func);
            let surf = fb_target_format_n(ctx(), 0);
            let key = gles_surf_target_key(surf).unwrap_or_else(|| panic!("{name}: a key"));
            let lay = layout(&[2, 2]).unwrap();
            assert_eq!((lay.program, lay.tile_buffers, lay.output_regs), (EotProgram::Plain { targets: 2 }, 0, 4));
            for (stage, (vs, fs)) in [("vertex", vertex_case(p, c)), ("fragment", fragment_case(p, c))] {
                let frame = drawn_frame(&vs, &fs, &name, stage);
                assert_eq!(frame.num_rt, 2, "{name}_{stage}: kick num_rt");
                assert_eq!(frame.doutu, slot(lay.program), "{name}_{stage}: the end-of-tile program");
                assert_eq!(record_for(&fs, key), Ok((4, 0, key)), "{name}_{stage}: the record");
                drawn += 1;
            }
        }
    }
    assert_eq!(drawn, 18);
}

fn drawn_frame(vs: &str, fs: &str, name: &str, stage: &str) -> Frame {
    drawn(vs, fs).unwrap_or_else(|e| panic!("{name}_{stage}: draw error {e:#x}: {:?}", logs()))
}

/* ---- the byte model --------------------------------------------------------------- */

/// A fragment shader's USC bytes under the variant `key`.
fn build(src: &str, key: u32) -> Result<(u8, Vec<u8>), String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| format!("front end: {}", e.msg))?;
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).map_err(|e| format!("chain: {e:?}"))?;
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        Ok((rec.num_outputs, code.iter().flat_map(|w| w.to_le_bytes()).collect()))
    })
    .unwrap()
}

/// The CPU's `out0`, column-major, from the arguments (column-major each).
fn reference(c: &Case, args: &[Vec<f32>]) -> Vec<f32> {
    let (cols, rows) = shape(c.out);
    let mut out = vec![0f32; cols * rows];
    for col in 0..cols {
        for row in 0..rows {
            out[col * rows + row] = match c.func {
                "matrixcompmult" => args[0][col * rows + row] * args[1][col * rows + row],
                "outerproduct" => args[0][row] * args[1][col],
                _ => args[0][row * cols + col],
            };
        }
    }
    out
}

/// The highp fragment cases under R32UI (3 or 2 columns fit the registers):
/// each column's first component is bit-equal to the CPU's. The arguments
/// are small integers and halves, so every product is exact.
#[test]
fn highp_fragment_cases_match_the_cpu_in_the_byte_model() {
    let _g = rig();
    let r32ui = shc_blend_key_int_rt(ShcIntRt { channels: 1, bits: 32, signed: false });
    for c in CASES {
        let name = format!("{}.{}", c.func, c.out);
        let (_, fs) = fragment_case("highp", c);
        let (n, img) = build(&fs, r32ui).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(n as usize, shape(c.out).0, "{name}: one pixel output a column");
        let args: Vec<Vec<f32>> = c
            .ins
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let (cols, rows) = shape(t);
                (0..cols * rows).map(|k| (k as f32 + 1.0) * if i == 0 { 0.5 } else { -1.0 } + i as f32).collect()
            })
            .collect();
        /* flat varyings from coefficient 4, one 4-wide plane a component */
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        let mut at = 4;
        for a in &args {
            for v in a {
                inp.coeff[at..at + 4].fill(v.to_bits());
                at += 4;
            }
        }
        let want = reference(c, &args);
        let (cols, rows) = shape(c.out);
        let out = usc_exec::run_binary(&img, &inp, true).unwrap_or_else(|e| panic!("{name}: byte model: {e}"));
        for col in 0..cols as u32 {
            let got = *out.get(&col).unwrap_or_else(|| panic!("{name}: nothing in output {col}: {out:?}"));
            assert_eq!(f32::from_bits(got), want[col as usize * rows], "{name}: column {col}");
        }
    }
}
