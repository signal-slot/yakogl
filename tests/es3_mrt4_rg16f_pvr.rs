// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.

//! RG16F at COLOR_ATTACHMENT3 beside three RGBA8 on the PowerVR (plan #368,
//! item rg16f-pin-pvr; defect D3 of item mesa-rt4-pvr).
//!
//! The GL core keeps RG16F as a four-half surface (`GLES_SURF_RGBA16F`,
//! src/gl/framebuffer.rs), so `surf_out_dwords` gives it two output
//! registers. Mesa 26.2.1's R16G16_FLOAT is F16F16 with F16 accumulation
//! (imagination/vulkan/pvr_arch_formats.c:237, pvr_formats.c:73-78): four
//! bytes, one register. Three RGBA8 targets plus RG16F at attachment 3
//! therefore overrun yakogl's four-register budget while they fit in Mesa.
//!
//! From item pvr-budget-fb (src/gl/framebuffer.rs `pvr_output_budget_ok`:
//! five dwords do not fit the pixel's four output registers) the framebuffer
//! was GL_FRAMEBUFFER_UNSUPPORTED. Since the budget lift (plan #325 item
//! mrt4-budget-lift) the list is a mix (RGBA8 beside RGBA16F's halves) and
//! complete again: attachment 3 is spilled to a tile buffer and emitted from
//! it (four PBE states), and a clear that names it is drawn (plan #274 item
//! spill-load; refused by name, `REFUSE_SPILLED_CLEAR`, until then). Before
//! pvr-budget-fb the framebuffer was
//! COMPLETE and the draw short (three PBE states, the kick's `num_rt` 3,
//! attachment 3 not emitted). The `#[ignore]`d case states what Mesa's
//! layout gives (one register, no spill).
//!
//! Run: cargo test --test es3_mrt4_rg16f_pvr --features
//! host-test,gpu-powervr,shaderc-online,test-knobs
//!
//! gate: test host-test,gpu-powervr,shaderc-online,test-knobs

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
#![allow(dead_code)]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::backend::*;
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

/// A fragment program per class of the fourth output: the first three are
/// RGBA8 float outputs, `o3` is what the attachment-3 format reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Float,
    Int,
    Uint,
}

const CLASSES: [Class; 3] = [Class::Float, Class::Int, Class::Uint];

static mut PROGRAMS: [GLuint; 3] = [0; 3];

const VS: &CStr = c"#version 300 es
layout(location = 0) in vec4 pos;
void main() { gl_Position = pos; }
";

fn fs(class: Class) -> String {
    let (ty, val) = match class {
        Class::Float => ("vec4", "vec4(0.25, 0.5, 0.75, 1.0)"),
        Class::Int => ("ivec4", "ivec4(1, 2, 3, 4)"),
        Class::Uint => ("uvec4", "uvec4(1u, 2u, 3u, 4u)"),
    };
    format!(
        "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out vec4 o0;
layout(location = 1) out vec4 o1;
layout(location = 2) out vec4 o2;
layout(location = 3) out {ty} o3;
void main() {{
    o0 = vec4(1.0, 0.0, 0.0, 1.0);
    o1 = vec4(0.0, 1.0, 0.0, 1.0);
    o2 = vec4(0.0, 0.0, 1.0, 1.0);
    o3 = {val};
}}
"
    )
}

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
/// Four draw targets (the test knob) are on for the whole file.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
            /* R32F as GL_EXT_color_buffer_float makes it (unlisted in the build) */
            yakogl::gl::framebuffer::HOST_R32F_RT.store(true, core::sync::atomic::Ordering::Relaxed);
            let v = shader(GL_VERTEX_SHADER, VS);
            for (i, class) in CLASSES.iter().enumerate() {
                let src = std::ffi::CString::new(fs(*class)).unwrap();
                let f = shader(GL_FRAGMENT_SHADER, &src);
                let p = glCreateProgram();
                glAttachShader(p, v);
                glAttachShader(p, f);
                glLinkProgram(p);
                let mut ok: GLint = 0;
                glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
                assert_eq!(ok, 1, "{class:?}: link failed: {:?}", logs());
                PROGRAMS[i] = p;
            }
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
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

/// A framebuffer of four `SIZE`-square renderbuffers: RGBA8 at 0-2 and
/// `internal` at attachment 3, all four draw buffers on, bound.
struct Fbo {
    fb: GLuint,
    rbs: [GLuint; 4],
    /// glCheckFramebufferStatus, and the first GL error of building it.
    status: GLenum,
    build_err: GLenum,
}

impl Fbo {
    fn new(internal: GLenum) -> Fbo {
        Fbo::with([GL_RGBA8, GL_RGBA8, GL_RGBA8, internal])
    }

    /// Four renderbuffer attachments of the given formats, 0..3, all four
    /// draw buffers written.
    fn with(formats: [GLenum; 4]) -> Fbo {
        let (mut fb, mut rbs) = (0, [0; 4]);
        // SAFETY: room for the names; plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenRenderbuffers(4, rbs.as_mut_ptr());
            for (i, &rb) in rbs.iter().enumerate() {
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, formats[i], SIZE, SIZE);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
            }
            let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];
            glDrawBuffers(4, bufs.as_ptr());
            let build_err = glGetError();
            Fbo { fb, rbs, status: glCheckFramebufferStatus(GL_FRAMEBUFFER), build_err }
        }
    }
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names made by `new`.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(4, self.rbs.as_ptr());
            glFinish();
        }
    }
}

/// The PBE STATE word pair of one emit, decoded (pbestate.xml STATE_WORD1).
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

/// What one frame of a four-target draw handed the hardware.
#[derive(Debug)]
struct Frame {
    /// Every PBE STATE pair the one end-of-tile program was built from,
    /// `PVR_RENDER_MAX_RT` of them (unused ones zero).
    emits: Vec<Emit>,
    /// The kick's `num_rt`.
    num_rt: u32,
    /// PBESTATE_REG_WORD0 `gamma` (bit 4, pbestate.xml:268) of each of the
    /// kick's `num_rt` register word pairs.
    gamma: Vec<bool>,
}

/// Clears and draws over the bound framebuffer with the program of `class`,
/// then submits.
fn drawn(class: Class) -> Result<Frame, GLenum> {
    EMITS.lock().unwrap().clear();
    KICKS.lock().unwrap().clear();
    let prog = CLASSES.iter().position(|c| *c == class).unwrap();
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glViewport(0, 0, SIZE, SIZE);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glUseProgram(PROGRAMS[prog]);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        let e = glGetError();
        if e != GL_NO_ERROR {
            glFlush();
            return Err(e);
        }
        glFlush();
    }
    let emits = EMITS.lock().unwrap().clone();
    let kicks = KICKS.lock().unwrap().clone();
    assert_eq!(emits.len(), 1, "one end-of-tile program: {:?}", logs());
    assert_eq!(kicks.len(), 1, "one kick: {:?}", logs());
    let (num_rt, words) = kicks[0];
    let gamma = words.iter().take(num_rt as usize).map(|w| w[0] & 1 << 4 != 0).collect();
    Ok(Frame { emits: emits[0].chunks(2).map(|p| decode(p[1])).collect(), num_rt, gamma })
}

/* ---- helpers ------------------------------------------------------------------- */

/// PBE packmodes and source formats (csbgen/rogue/pbestate.xml).
const PACKMODE_U8U8U8U8: u32 = 0;
const PACKMODE_F16F16: u32 = 39;
const SOURCE_8_PER_CHANNEL: u32 = 1;

fn rgba8_emit(reg: u32) -> Emit {
    Emit { packmode: PACKMODE_U8U8U8U8, norm: 1, source_format: SOURCE_8_PER_CHANNEL, source_pos: reg, mrt_index: reg }
}

/// A framebuffer of `formats.len()` renderbuffers, attachments 0.., all
/// drawn, bound; `status` is its completeness.
fn fbo(formats: &[GLenum]) -> Fbo {
    let n = formats.len();
    let (mut fb, mut rbs) = (0, [0; 4]);
    // SAFETY: room for the names; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(4, rbs.as_mut_ptr());
        let mut bufs = [GL_NONE; 4];
        for (i, &rb) in rbs.iter().enumerate().take(n) {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, formats[i], SIZE, SIZE);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
            bufs[i] = GL_COLOR_ATTACHMENT0 + i as u32;
        }
        glDrawBuffers(n as i32, bufs.as_ptr());
        let build_err = glGetError();
        Fbo { fb, rbs, status: glCheckFramebufferStatus(GL_FRAMEBUFFER), build_err }
    }
}

/* ---- pinned today: what holds on this tip --------------------------------------- */

/// The GL core hands RG16F over as four halves, which the back end places in
/// two output registers; RGBA8 and every other one-register format take one.
/// Register-only placement of [R, R, R, RG16F] overruns the four registers at
/// the fourth target (it was UNSUPPORTED from item pvr-budget-fb); since the
/// budget lift the fourth target spills, so the framebuffer is complete.
#[test]
fn rg16f_at_attachment_3_is_placed_with_width_2() {
    let _g = rig();
    let f = fbo(&[GL_RGBA8, GL_RGBA8, GL_RGBA8, GL_RG16F]);
    assert_eq!((f.build_err, f.status), (GL_NO_ERROR, GL_FRAMEBUFFER_COMPLETE));
    for a in 0..3 {
        assert_eq!(fb_target_format_n(ctx(), a), GLES_SURF_RGBA8888, "attachment {a}");
    }
    let surf = fb_target_format_n(ctx(), 3);
    assert_eq!(surf, GLES_SURF_RGBA16F, "RG16F is kept as four halves");
    let dw: Vec<u8> = (0..4).map(|a| surf_out_dwords(fb_target_format_n(ctx(), a)) as u8).collect();
    assert_eq!(dw, [1, 1, 1, 2], "output dwords per target");

    use yakogl::pvr::mrt_layout::{register_layout, LayoutError};
    assert_eq!(
        register_layout(&dw).err(),
        Some(LayoutError::OutputRegs { target: 3, first: 4, dwords: 2 }),
        "a two-dword target aligns to register 4, past the fourth register"
    );
    /* RG16F beside only two RGBA8 targets does fit: 1 + 1 + 2 */
    let l = register_layout(&dw[..2].iter().copied().chain([2]).collect::<Vec<_>>()).unwrap();
    assert_eq!(l.output_regs, 4);
}

/// Since the budget lift a draw (no clear) kicks four PBE states, 0-2 on
/// registers 0-2 and attachment 3 from dword 0 of tile buffer 0
/// (`source_pos` 0, `mrt_index` 3, `eot4_tb`). A draw after a glClear of
/// every draw buffer is drawn too, the same four PBE states (plan #274 item
/// spill-load; the clear names the spilled attachment and was refused by
/// name, `REFUSE_SPILLED_CLEAR`, until then). From item
/// pvr-budget-fb until the lift both were GL_INVALID_FRAMEBUFFER_OPERATION;
/// before it the draw was short: three PBE states, `num_rt` 3, the fourth
/// pair zero.
#[test]
fn rg16f_at_attachment_3_is_drawn_from_a_tile_buffer() {
    let _g = rig();
    let f = fbo(&[GL_RGBA8, GL_RGBA8, GL_RGBA8, GL_RG16F]);
    assert_eq!(f.status, GL_FRAMEBUFFER_COMPLETE);
    let cleared = drawn(Class::Float).unwrap_or_else(|e| panic!("clear and draw: {e:#x}: {:?}", logs()));
    assert_eq!(cleared.num_rt, 4, "cleared kick num_rt: {:?}", logs());
    assert_eq!((cleared.emits[3].source_pos, cleared.emits[3].mrt_index), (0, 3), "cleared: attachment 3");
    EMITS.lock().unwrap().clear();
    KICKS.lock().unwrap().clear();
    let prog = CLASSES.iter().position(|c| *c == Class::Float).unwrap();
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glUseProgram(PROGRAMS[prog]);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glFlush();
    }
    let kicks = KICKS.lock().unwrap().clone();
    assert_eq!(kicks.len(), 1, "one kick: {:?}", logs());
    assert_eq!(kicks[0].0, 4, "kick num_rt");
    let emits: Vec<Emit> = EMITS.lock().unwrap()[0].chunks(2).map(|p| decode(p[1])).collect();
    assert_eq!(&emits[..3], [rgba8_emit(0), rgba8_emit(1), rgba8_emit(2)], "PBE states 0-2");
    assert_eq!((emits[3].source_pos, emits[3].mrt_index), (0, 3), "attachment 3 from its tile buffer");
    assert_ne!(emits[3].packmode, PACKMODE_U8U8U8U8, "attachment 3 is packed as halves");
}

/// RG16F alone at attachment 0 works: complete, one PBE state, one target,
/// source register 0, F16 halves (the four-half surface's pack mode).
#[test]
fn rg16f_at_attachment_0_alone_works() {
    let _g = rig();
    let f = fbo(&[GL_RG16F]);
    assert_eq!((f.build_err, f.status), (GL_NO_ERROR, GL_FRAMEBUFFER_COMPLETE));
    assert_eq!(surf_out_dwords(fb_target_format_n(ctx(), 0)), 2);
    let frame = drawn(Class::Float).unwrap_or_else(|e| panic!("draw error {e:#x}: {:?}", logs()));
    assert_eq!(frame.num_rt, 1, "kick num_rt");
    let e = frame.emits[0];
    assert_eq!((e.source_pos, e.mrt_index, e.norm), (0, 0, 0), "PBE state of attachment 0");
    assert_ne!(e.packmode, PACKMODE_U8U8U8U8);
    assert_eq!(&frame.emits[1..], [decode(0); 3], "no other pair");
}

/* ---- defect D3 ------------------------------------------------------------------ */

/// What Mesa 26.2.1 gives: R16G16_FLOAT is F16F16 on one output register, so
/// RG16F at attachment 3 draws as a fourth target: COMPLETE, four PBE states,
/// RT 3 packed F16F16 from register 3, `num_rt` 4.
#[test]
#[ignore = "defect: RG16F is a four-half surface (two output registers) so it does not fit as target 3 beside three RGBA8; Mesa's R16G16_FLOAT is F16F16, one register (pvr_arch_formats.c:237)"]
fn rg16f_at_attachment_3_draws_four_targets_in_one_register() {
    let _g = rig();
    let f = fbo(&[GL_RGBA8, GL_RGBA8, GL_RGBA8, GL_RG16F]);
    assert_eq!((f.build_err, f.status), (GL_NO_ERROR, GL_FRAMEBUFFER_COMPLETE));
    let frame = drawn(Class::Float).unwrap_or_else(|e| panic!("draw error {e:#x}: {:?}", logs()));
    assert_eq!(frame.emits.len(), 4);
    assert_eq!(frame.num_rt, 4, "kick num_rt");
    assert_eq!(&frame.emits[..3], [rgba8_emit(0), rgba8_emit(1), rgba8_emit(2)]);
    assert_eq!(frame.emits[3].packmode, PACKMODE_F16F16, "RT 3 pack mode");
    assert_eq!((frame.emits[3].source_pos, frame.emits[3].mrt_index), (3, 3));
    assert_eq!(surf_out_dwords(fb_target_format_n(ctx(), 3)), 1, "one output register");
}
