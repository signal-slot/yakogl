// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test of a PowerVR draw into an RGB10_A2 colour attachment
//! beside other attachments (item rgb10a2-mrt, plan #325; dEQP-GLES3
//! `fragment_out.array.fixed.rgb10_a2_*` and the `fragment_out.random`
//! cases that pick the format, refused before with
//! `REFUSE_RGB10A2_MRT`).
//!
//! RGB10_A2 has its own per-target key on the PowerVR
//! (`target_key::SHC_TARGET_KEY_RGB10A2`): in the mixed key of a list its
//! colour is four halves in two pixel output dwords on an even register,
//! RGBA16F's output, as Mesa writes R10G10B10A2_UNORM
//! (pco_nir_pvfio.c:103-104 `to_pbe_format`: R16G16B16A16_FLOAT, no fsat),
//! and its PBE state is Mesa's `FORMAT(R10G10B10A2_UNORM, A2R10B10G10, F16)`
//! (pvr_arch_formats.c:223): packmode A2R10B10G10 (14), normalised, F16 per
//! channel. A list of RGB10_A2 attachments alone is a mix too: the GL core's
//! one-class key of several targets is the RGBA8 class's bytes.
//!
//! Through the GL core on the host (the real `pvr_backend_draw`, the PowerVR
//! command generators and the kick stood in for, as
//! tests/es3_pvr_float_mix_gl.rs does) each case builds a framebuffer, draws
//! with a fragment shader writing every output, and checks: no GL error and
//! no refusal, one kick of every target, the PBE STATE_WORD1 of every
//! attachment (its packmode, normalisation, source format and source
//! register), the key the GL core gave the draw (the mixed key of the
//! per-target keys), and the packed pixel output registers of that key's
//! program run through the host byte model (tests/usc_exec).
//!
//! Lists: RGBA8 + RGB10_A2 (r0, r2-r3), RGB10_A2 + RGBA16F (r0-r1, r2-r3),
//! three RGB10_A2 (dEQP's array.fixed: r0-r1, r2-r3, the third spilled to
//! tile buffer 0). Blending stays refused by name (the mixed key carries no
//! blend). HOST-ONLY: no GPU runs and no pixel is read back.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_pvr_rgb10a2_mrt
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
use yakogl::target_key::{gles_surf_target_key, shc_blend_key_mixed, shc_mixed_layout, SHC_TARGET_KEY_RGB10A2};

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
    _doutu_src0: u64,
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

const VS: &CStr = c"#version 300 es
layout(location = 0) in vec4 pos;
void main() { gl_Position = pos; }
";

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
}

/// Draws one triangle over the bound framebuffer with `fs`, no clear, then
/// submits; the frame, or the GL error of the draw.
fn drawn(fs: &str) -> Result<Frame, GLenum> {
    let (e, frame) = try_draw(fs);
    match (e, frame) {
        (GL_NO_ERROR, Some(f)) => Ok(f),
        (GL_NO_ERROR, None) => panic!("no error and no frame: {:?}", logs()),
        (e, _) => Err(e),
    }
}

/// [`drawn`] without the assertion that a frame came out: the GL error and,
/// when the back end recorded the draw, its frame. A draw the back end
/// refuses gives an error or, for a variant it cannot build, no frame.
fn try_draw(fs: &str) -> (GLenum, Option<Frame>) {
    EMITS.lock().unwrap().clear();
    KICKS.lock().unwrap().clear();
    with_platform(|p| p.log.clear());
    let src = std::ffi::CString::new(fs).unwrap();
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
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
    (GL_NO_ERROR, Some(Frame { emits: emits[0].chunks(2).map(|p| decode(p[1])).collect(), num_rt: kicks[0].0 }))
}

/* ---- the lists ------------------------------------------------------------------ */

const U8U8U8U8: u32 = 0x00;
const F16F16F16F16: u32 = 0x0a;
const A2R10B10G10: u32 = 14;
const SOURCE_F16: u32 = 0;
const SOURCE_8: u32 = 1;

const fn emit(packmode: u32, norm: u32, source_format: u32, source_pos: u32, mrt_index: u32) -> Emit {
    Emit { packmode, norm, source_format, source_pos, mrt_index }
}

/// One list: the attachments' formats, the fragment shader writing one
/// output per attachment, the PBE state each attachment must get, the first
/// output register of each target (0 for a spilled one), the targets
/// spilled to tile buffers, and the value of every output register the
/// program writes (register, dword), in program order (a list with a spill
/// is not run through the byte model, which has no tile-buffer store).
struct Mix {
    name: &'static str,
    formats: &'static [GLenum],
    fs: &'static str,
    pbe: &'static [Emit],
    starts: &'static [u8],
    spilled: u8,
    regs: &'static [(u32, u32)],
}

/// RGBA8 at r0 (bytes ff 00 ff 00), RGB10_A2 at r2-r3 as halves (1.0, 0.5,
/// 0.25, 0.0): a two-register source sits on an even register.
const RGBA8_RGB10A2: Mix = Mix {
    name: "RGBA8 + RGB10_A2",
    formats: &[GL_RGBA8, GL_RGB10_A2],
    fs: "#version 300 es
precision highp float;
layout(location = 0) out vec4 o0;
layout(location = 1) out vec4 o1;
void main() {
    o0 = vec4(1.0, 0.0, 1.0, 0.0);
    o1 = vec4(1.0, 0.5, 0.25, 0.0);
}
",
    pbe: &[emit(U8U8U8U8, 1, SOURCE_8, 0, 0), emit(A2R10B10G10, 1, SOURCE_F16, 2, 1)],
    starts: &[0, 2],
    spilled: 0,
    regs: &[(0, 0x00ff_00ff), (2, 0x3800_3c00), (3, 0x0000_3400)],
};

/// RGB10_A2 at r0-r1, RGBA16F at r2-r3: both halves, each its own PBE pack.
const RGB10A2_RGBA16F: Mix = Mix {
    name: "RGB10_A2 + RGBA16F",
    formats: &[GL_RGB10_A2, GL_RGBA16F],
    fs: "#version 300 es
precision mediump float;
layout(location = 0) out vec4 o0;
layout(location = 1) out vec4 o1;
void main() {
    o0 = vec4(0.25, 1.0, 0.5, 1.0);
    o1 = vec4(1.0, 0.5, 0.25, 2.0);
}
",
    pbe: &[emit(A2R10B10G10, 1, SOURCE_F16, 0, 0), emit(F16F16F16F16, 0, SOURCE_F16, 2, 1)],
    starts: &[0, 2],
    spilled: 0,
    regs: &[(0, 0x3c00_3400), (1, 0x3c00_3800), (2, 0x3800_3c00), (3, 0x4000_3400)],
};

/// Three RGB10_A2 written from an output array (dEQP
/// `fragment_out.array.fixed.rgb10_a2_*`): r0-r1, r2-r3, the third past the
/// pixel's four registers, stored to tile buffer 0 and read back by the
/// end-of-tile program of that layout (`eot3_tb`).
const THREE_RGB10A2: Mix = Mix {
    name: "3 x RGB10_A2",
    formats: &[GL_RGB10_A2, GL_RGB10_A2, GL_RGB10_A2],
    fs: "#version 300 es
precision highp float;
layout(location = 0) out vec4 o[3];
void main() {
    o[0] = vec4(1.0, 0.5, 0.25, 0.0);
    o[1] = vec4(0.25, 1.0, 0.5, 1.0);
    o[2] = vec4(0.5, 0.0, 1.0, 1.0);
}
",
    pbe: &[
        emit(A2R10B10G10, 1, SOURCE_F16, 0, 0),
        emit(A2R10B10G10, 1, SOURCE_F16, 2, 1),
        emit(A2R10B10G10, 1, SOURCE_F16, 0, 2),
    ],
    starts: &[0, 2, 0],
    spilled: 1,
    regs: &[],
};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// The fragment program `src` under the variant `key`: the record's
/// `num_outputs`, `num_tile_buffers` and its USC bytes.
fn compile_for(src: &str, key: u32) -> (u8, u8, Vec<u8>) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).unwrap_or_else(|e| panic!("chain: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        (rec.num_outputs, rec.num_tile_buffers, code.iter().flat_map(|w| w.to_le_bytes()).collect())
    })
    .unwrap()
}

/// One accepted list, end to end.
fn check(m: &Mix) {
    let _g = rig();
    let _f = Fbo::new(m.formats);
    let n = m.formats.len();

    /* the per-target keys of the formats the framebuffer holds (RGB10_A2's
     * own), the key the GL core gave this draw, and the layout */
    let targets: Vec<u32> = (0..n)
        .map(|i| {
            gles_surf_target_key(fb_target_format_n(ctx(), i as u8)).unwrap_or_else(|| panic!("{}: a key", m.name))
        })
        .collect();
    for (i, &f) in m.formats.iter().enumerate() {
        assert_eq!(f == GL_RGB10_A2, targets[i] == SHC_TARGET_KEY_RGB10A2, "{}: target {i}'s key", m.name);
    }
    let key = shc_blend_key_mixed(&targets).unwrap_or_else(|| panic!("{}: a mixed key", m.name));
    assert_eq!(yakogl::gl::target_keys::draw_mixed_key(ctx()), Some(key), "{}: the GL core's key", m.name);
    let lay = shc_mixed_layout(&targets).expect("a layout");
    assert_eq!(&lay.start[..n], m.starts, "{}: register starts", m.name);
    assert_eq!(lay.spilled, m.spilled, "{}: spilled targets", m.name);

    /* the draw is accepted: no refusal, one kick of every target, the PBE
     * state of each */
    let frame = drawn(m.fs).unwrap_or_else(|e| panic!("{}: draw error {e:#x}: {:?}", m.name, logs()));
    assert!(!logs().iter().any(|l| l.contains("refused")), "{}: no refusal: {:?}", m.name, logs());
    assert_eq!(frame.num_rt as usize, n, "{}: kick num_rt", m.name);
    assert_eq!(frame.emits[..n], *m.pbe, "{}: PBE states", m.name);
    assert!(frame.emits[n..].iter().all(|e| *e == decode(0)), "{}: no further state", m.name);

    /* the packed output registers the program of the key writes */
    let (num_outputs, tile_buffers, image) = compile_for(m.fs, key);
    assert_eq!((num_outputs, tile_buffers), (lay.span, lay.spilled), "{}: the program's registers", m.name);
    /* the byte model runs no tile-buffer store: a spilling program is held
     * to its record's registers and tile buffers above, its spilled store
     * by tests/pvr_int_spill.rs's walk of the same chain */
    if m.spilled != 0 {
        return;
    }
    let inp = usc_exec::sentinel_inputs(1.0e30);
    usc_exec::take_pixout_writes();
    let out = usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("{}: byte model: {e}", m.name));
    let order: Vec<u32> = m.regs.iter().map(|r| r.0).collect();
    assert_eq!(usc_exec::take_pixout_writes(), order, "{}: registers written, in order", m.name);
    for (reg, want) in m.regs {
        assert_eq!(out.get(reg), Some(want), "{}: register {reg}: {out:x?}", m.name);
    }
    assert_eq!(out.len(), m.regs.len(), "{}: nothing else written: {out:x?}", m.name);
}

/* ---- the tests ----------------------------------------------------------------- */

#[test]
fn rgba8_beside_rgb10a2_draws() {
    check(&RGBA8_RGB10A2);
}

#[test]
fn rgb10a2_beside_rgba16f_draws() {
    check(&RGB10A2_RGBA16F);
}

#[test]
fn three_rgb10a2_draw_with_the_last_spilled() {
    check(&THREE_RGB10A2);
}

/// Blending into a list with RGB10_A2 is refused by name (the mixed key
/// carries no blend): an error or no frame, and no kick.
#[test]
fn blending_stays_refused_by_name() {
    let _g = rig();
    let _f = Fbo::new(RGBA8_RGB10A2.formats);
    // SAFETY: plain GL calls; `rig` turns blending off again.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    }
    let (e, frame) = try_draw(RGBA8_RGB10A2.fs);
    assert!(frame.is_none(), "refused, not drawn: {e:#x}: {:?}", logs());
    assert!(logs().iter().any(|l| l.contains("refused")), "named: {:?}", logs());
    assert!(KICKS.lock().unwrap().is_empty(), "no kick");
}

/// A single RGB10_A2 attachment keeps its one-target key (no mixed key).
#[test]
fn one_rgb10a2_has_no_mixed_key() {
    let _g = rig();
    let _f = Fbo::new(&[GL_RGB10_A2]);
    assert_eq!(yakogl::gl::target_keys::draw_mixed_key(ctx()), None);
}
