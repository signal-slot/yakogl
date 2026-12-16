// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test of a PowerVR draw into an integer colour attachment
//! beside attachments of another class (plan #361, item mixed-gl-e2e;
//! docs/notes/pvr-int-mixed-targets.md, RC1's "Left on the PowerVR" row).
//!
//! Through the GL core on the host (the real `pvr_backend_draw`, the
//! PowerVR command generators and the kick stood in for, as
//! tests/es3_mrt4_formats_pvr.rs does) each case builds a framebuffer,
//! draws with a fragment shader writing every output, and checks:
//!
//! - the back end accepts the draw: no GL error, one kick of `num_rt`
//!   targets, one end-of-tile program;
//! - the PBE STATE_WORD1 of every attachment (the words of
//!   tests/pvr_pbe_mixed_words.rs, `address_high` masked off);
//! - the key the GL core gave the draw (`gl::target_keys::draw_mixed_key`)
//!   is the mixed key of the formats the framebuffer holds;
//! - the packed pixel output registers: the shader of that key (the online
//!   chain, built here from the same source) run through the host byte
//!   model (tests/usc_exec, as tests/es3_int_out_alu_pvr.rs does) writes
//!   each target's dwords to its own registers. The program is built by the
//!   test, not read back from the back end.
//!
//! The mixes: A, RGBA8 + R32UI; B, R32I + RG32I (two integer layouts, the
//! shape of dEQP's `common.modf`: an `int` output beside an `ivec2` one;
//! registers 0 and 2, 1 is a hole); C, RGBA16F + R32UI + RGBA8. Draws that
//! stay refused by name: a colour mask that keeps some channels, and
//! blending, each with an integer attachment beside another.
//!
//! Past the pixel's four output registers (issue #313, dEQP
//! `fragment_out.array.{int,uint}`): three targets of one integer layout
//! whose last one does not fit store it to tile buffer 0, and the
//! end-of-tile program is the one that loads it back (`eot3_tb`, the static
//! slot `eot_doutu_src0_tb_n[3]`), its PBE state reading from dword 0: D,
//! three RG32UI, and E, three RGBA16I (the layout's own key, compiled per
//! target). Checked: the draw is accepted, the kick's targets, the
//! end-of-tile program, each PBE state, and the record of the key's program
//! (its registers, its tile buffer, its key). The byte model has no
//! tile-buffer store, so a spilled program is not run through it
//! (tests/es3_pvr_mrt4.rs reads the stores). A MIX past the four registers
//! is drawn the same way under its mixed key (`target_key::
//! shc_mixed_layout`): F, RGBA8 beside RGBA32UI (the second in tile buffer
//! 0, `eot2_tb1`); G, `fragment_out.random` seed 9's R32I, R16I, RGBA32UI
//! (the last in tile buffer 0, `eot3_tb`); H, seed 31's RG8UI, RGBA32UI,
//! RG32I (the last two in tile buffers 0 and 1, `eot3_tb12`); I, a mix of
//! float classes alone, RGBA16F, RGBA16F, RGBA8 (`eot3_tb`).
//!
//! SRGB8_ALPHA8 beside an integer attachment has its own slot in the mixed
//! key (`target_key::SHC_TARGET_KEY_SRGB`, slot code 0x04): J, RGBA8I at r0
//! and SRGB8_ALPHA8's clamped halves at r2-r3 (the first two attachments of
//! dEQP `fragment_out.random.1`), whose PBE state reads an F16 source and
//! encodes on store (`gamma`), also cleared per draw buffer (glClearBuffer*)
//! with and without a draw after the clear; K, SRGB8_ALPHA8 as draw buffer
//! 0 at r0-r1 beside R32UI at r2.
//!
//! HOST-ONLY: no GPU runs and no pixel is read back. The draws are made
//! without a colour clear (the clear of a mix is the item pvr-clear-load's).
//! The back end draws the accepted cases (`pvr::backend::
//! int_targets_drawn`) and refuses the others by name.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_pvr_int_mixed_gl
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
use yakogl::gl::es3::{glClearBufferfv, glClearBufferiv};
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
use yakogl::target_key::{
    gles_surf_mixed_target_key, gles_surf_target_key, shc_blend_key_mixed, shc_mixed_layout, shc_mixed_out_layout,
    SHC_TARGET_KEY_SRGB,
};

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
    /// The end-of-tile USC program's DOUTU task control.
    doutu: u64,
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
    DOUTUS.lock().unwrap().clear();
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
    let doutu = DOUTUS.lock().unwrap()[0];
    (GL_NO_ERROR, Some(Frame { emits: emits[0].chunks(2).map(|p| decode(p[1])).collect(), num_rt: kicks[0].0, doutu }))
}

/* ---- the mixes ------------------------------------------------------------------ */

/* PBE packmodes and source formats (csbgen/rogue/pbestate.xml, the values of
 * tests/pvr_pbe_mixed_words.rs and src/pvr/csbgen.rs) */
const U8U8U8U8: u32 = 0x00;
const F16F16F16F16: u32 = 0x0a;
const S32S32: u32 = 0x29;
const S32: u32 = 0x35;
const U32: u32 = 0x34;
const SOURCE_F16: u32 = 0;
const SOURCE_8: u32 = 1;

const fn emit(packmode: u32, norm: u32, source_format: u32, source_pos: u32, mrt_index: u32) -> Emit {
    Emit { packmode, norm, source_format, source_pos, mrt_index }
}

/// One mix: the attachments' formats, the fragment shader writing one
/// output per attachment, the PBE state each attachment must get, the first
/// output register of each target, and the value of every register the
/// program writes (register, dword), in program order.
struct Mix {
    name: &'static str,
    formats: &'static [GLenum],
    fs: &'static str,
    pbe: &'static [Emit],
    starts: &'static [u8],
    regs: &'static [(u32, u32)],
}

/// A: RGBA8 at r0, R32UI at r1. RGBA8 of (1, 0, 1, 0) is the bytes ff 00 ff
/// 00, R in the lowest.
const MIX_A: Mix = Mix {
    name: "A: RGBA8 + R32UI",
    formats: &[GL_RGBA8, GL_R32UI],
    fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out vec4 o0;
layout(location = 1) out uint o1;
void main() {
    o0 = vec4(1.0, 0.0, 1.0, 0.0);
    o1 = 7u;
}
",
    pbe: &[emit(U8U8U8U8, 1, SOURCE_8, 0, 0), emit(U32, 0, SOURCE_8, 1, 1)],
    starts: &[0, 1],
    regs: &[(0, 0x00ff_00ff), (1, 7)],
};

/// B: two integer layouts, the shape of `common.modf`: R32I at r0, RG32I at
/// r2-r3 (a two-register source sits on an even register; r1 is a hole the
/// program does not write).
const MIX_B: Mix = Mix {
    name: "B: R32I + RG32I",
    formats: &[GL_R32I, GL_RG32I],
    fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out int o0;
layout(location = 1) out ivec2 o1;
void main() {
    o0 = -5;
    o1 = ivec2(-6, 7);
}
",
    pbe: &[emit(S32, 0, SOURCE_8, 0, 0), emit(S32S32, 0, SOURCE_8, 2, 1)],
    starts: &[0, 2],
    regs: &[(0, -5i32 as u32), (2, -6i32 as u32), (3, 7)],
};

/// C: RGBA16F at r0-r1 (R, G then B, A as halves), R32UI at r2, RGBA8 at r3.
const MIX_C: Mix = Mix {
    name: "C: RGBA16F + R32UI + RGBA8",
    formats: &[GL_RGBA16F, GL_R32UI, GL_RGBA8],
    fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out vec4 o0;
layout(location = 1) out uint o1;
layout(location = 2) out vec4 o2;
void main() {
    o0 = vec4(1.0, 0.5, 0.25, 2.0);
    o1 = 9u;
    o2 = vec4(0.0, 1.0, 0.0, 1.0);
}
",
    pbe: &[emit(F16F16F16F16, 0, SOURCE_F16, 0, 0), emit(U32, 0, SOURCE_8, 2, 1), emit(U8U8U8U8, 1, SOURCE_8, 3, 2)],
    starts: &[0, 2, 3],
    regs: &[(0, 0x3800_3c00), (1, 0x4000_3400), (2, 9), (3, 0xff00_ff00)],
};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// The fragment program `src` under the variant `key`: the record's
/// `num_outputs` and its USC bytes.
fn compile_for(src: &str, key: u32) -> (u8, Vec<u8>) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).unwrap_or_else(|e| panic!("chain: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        (rec.num_outputs, code.iter().flat_map(|w| w.to_le_bytes()).collect())
    })
    .unwrap()
}

/// One accepted mix, end to end.
fn check(m: &Mix) {
    let _g = rig();
    let _f = Fbo::new(m.formats);
    let n = m.formats.len();

    /* the per-target keys of the formats the framebuffer holds, the key the
     * GL core gave this draw, and the register starts of the layout */
    let targets: Vec<u32> = (0..n)
        .map(|i| {
            gles_surf_target_key(fb_target_format_n(ctx(), i as u8)).unwrap_or_else(|| panic!("{}: a key", m.name))
        })
        .collect();
    let key = shc_blend_key_mixed(&targets).unwrap_or_else(|| panic!("{}: a mixed key", m.name));
    assert_eq!(yakogl::gl::target_keys::draw_mixed_key(ctx()), Some(key), "{}: the GL core's key", m.name);
    let (starts, span) = shc_mixed_out_layout(&targets).expect("a layout");
    assert_eq!(&starts[..n], m.starts, "{}: register starts", m.name);

    /* the draw is accepted: one kick of every target, the PBE state of each */
    let frame = drawn(m.fs).unwrap_or_else(|e| panic!("{}: draw error {e:#x}: {:?}", m.name, logs()));
    assert_eq!(frame.num_rt as usize, n, "{}: kick num_rt", m.name);
    assert_eq!(frame.emits[..n], *m.pbe, "{}: PBE states", m.name);
    assert!(frame.emits[n..].iter().all(|e| *e == decode(0)), "{}: no further state", m.name);

    /* the packed output registers the program of the key writes */
    let (num_outputs, image) = compile_for(m.fs, key);
    assert_eq!(num_outputs, span, "{}: the program's registers", m.name);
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
fn mix_a_rgba8_beside_r32ui_draws() {
    check(&MIX_A);
}

#[test]
fn mix_b_r32i_beside_rg32i_draws() {
    check(&MIX_B);
}

#[test]
fn mix_c_rgba16f_r32ui_rgba8_draws() {
    check(&MIX_C);
}

/* ---- past the four output registers: the last target in a tile buffer ----------- */

const S16S16S16S16: u32 = 0x09;
const U32U32: u32 = 0x28;
/// The stood-in static slot (`p_query`) `eot_doutu_src0_tb_n[3]`: three
/// emits with the last from tile buffer 0 (`eot3_tb`).
const DOUTU_EOT3_TB: u64 = 0x2003;

/// One list whose last target spills: the attachments' formats, the
/// fragment shader, the PBE state of each attachment (the spilled one from
/// dword 0), the registers the program's register targets span and the
/// end-of-tile program.
struct Spill {
    name: &'static str,
    formats: &'static [GLenum],
    fs: &'static str,
    pbe: &'static [Emit],
    span: u8,
    doutu: u64,
}

/// D: three RG32UI (dEQP `fragment_out.array.uint.rg32ui_*`): r0-r1, r2-r3,
/// tile buffer 0.
const SPILL_D: Spill = Spill {
    name: "D: RG32UI x3",
    formats: &[GL_RG32UI, GL_RG32UI, GL_RG32UI],
    fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out uvec2 o[3];
void main() {
    o[0] = uvec2(1u, 2u);
    o[1] = uvec2(3u, 4u);
    o[2] = uvec2(5u, 6u);
}
",
    pbe: &[emit(U32U32, 0, SOURCE_8, 0, 0), emit(U32U32, 0, SOURCE_8, 2, 1), emit(U32U32, 0, SOURCE_8, 0, 2)],
    span: 4,
    doutu: DOUTU_EOT3_TB,
};

/// E: three RGBA16I (dEQP `fragment_out.array.int.rgba16i_*`): two dwords
/// each, the same places.
const SPILL_E: Spill = Spill {
    name: "E: RGBA16I x3",
    formats: &[GL_RGBA16I, GL_RGBA16I, GL_RGBA16I],
    fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out ivec4 o[3];
void main() {
    o[0] = ivec4(1, -2, 3, -4);
    o[1] = ivec4(5, -6, 7, -8);
    o[2] = ivec4(9, -10, 11, -12);
}
",
    pbe: &[
        emit(S16S16S16S16, 0, SOURCE_8, 0, 0),
        emit(S16S16S16S16, 0, SOURCE_8, 2, 1),
        emit(S16S16S16S16, 0, SOURCE_8, 0, 2),
    ],
    span: 4,
    doutu: DOUTU_EOT3_TB,
};

/// The record of the fragment program `src` under the variant `key`: its
/// `num_outputs`, `num_tile_buffers` and `blend_key`.
fn record_for(src: &str, key: u32) -> (u8, u8, u32) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).unwrap_or_else(|e| panic!("chain: {e:?}"));
        (rec.num_outputs, rec.num_tile_buffers, rec.blend_key)
    })
    .unwrap()
}

/// One list whose last target spills, end to end.
fn check_spill(m: &Spill) {
    let _g = rig();
    let _f = Fbo::new(m.formats);
    let n = m.formats.len();

    /* the key the GL core gives the draw: every attachment has one integer
     * layout, so the layout's own key and no mixed key */
    let targets: Vec<u32> = (0..n)
        .map(|i| {
            gles_surf_target_key(fb_target_format_n(ctx(), i as u8)).unwrap_or_else(|| panic!("{}: a key", m.name))
        })
        .collect();
    assert_eq!(shc_mixed_out_layout(&targets), None, "{}: past the four registers", m.name);
    assert!(targets.iter().all(|t| *t == targets[0]), "{}: one layout everywhere", m.name);
    assert_eq!(shc_blend_key_mixed(&targets), None, "{}: no mixed key", m.name);
    assert_eq!(yakogl::gl::target_keys::draw_mixed_key(ctx()), None, "{}: the GL core's mixed key", m.name);
    let key = targets[0];

    /* the draw is accepted: one kick of every target, the end-of-tile
     * program that loads the last one back from tile buffer 0, and each
     * attachment's PBE state, the spilled one's source at dword 0 */
    let frame = drawn(m.fs).unwrap_or_else(|e| panic!("{}: draw error {e:#x}: {:?}", m.name, logs()));
    assert_eq!(frame.num_rt as usize, n, "{}: kick num_rt", m.name);
    assert_eq!(frame.doutu, m.doutu, "{}: the end-of-tile program", m.name);
    assert_eq!(frame.emits[..n], *m.pbe, "{}: PBE states", m.name);
    assert!(frame.emits[n..].iter().all(|e| *e == decode(0)), "{}: no further state", m.name);
    let bad = ["refused", "no fragment shader variant", "not emitted"];
    assert!(!logs().iter().any(|l| bad.iter().any(|b| l.contains(b))), "{}: {:?}", m.name, logs());

    /* the program of the key: the registers of the targets that fit, one
     * tile buffer, and the key the back end checks the draw against */
    assert_eq!(record_for(m.fs, key), (m.span, 1, key), "{}: the record", m.name);
}

#[test]
fn spill_d_three_rg32ui_draw() {
    check_spill(&SPILL_D);
}

#[test]
fn spill_e_three_rgba16i_draw() {
    check_spill(&SPILL_E);
}

/// A colour mask that keeps some channels is still refused with an integer
/// attachment beside another: no frame, no kick.
#[test]
fn partial_color_mask_stays_refused_by_name() {
    let _g = rig();
    let _f = Fbo::new(MIX_A.formats);
    // SAFETY: plain GL call; `rig` restores the mask.
    unsafe { glColorMask(1, 0, 1, 1) };
    let (e, frame) = try_draw(MIX_A.fs);
    assert!(frame.is_none(), "refused, not drawn: {e:#x}: {:?}", logs());
    assert!(logs().iter().any(|l| l.contains("refused")), "named: {:?}", logs());
    assert!(KICKS.lock().unwrap().is_empty(), "no kick");
}

/* ---- a mix past the four output registers ---------------------------------------- */

const U32U32U32U32: u32 = 0x0b;
const S16: u32 = 0x32;
const U8U8: u32 = 0x23;
/// `eot_doutu_src0_tb_n[2]`: two emits, the second from tile buffer 0
/// (`eot2_tb1`).
const DOUTU_EOT2_TB1: u64 = 0x2002;
/// `eot_doutu_src0_tb_n[1]`: three emits, the last two from tile buffers 0
/// and 1 (`eot3_tb12`).
const DOUTU_EOT3_TB12: u64 = 0x2001;

/// One mix whose attachments past the registers spill: as [`Spill`], and
/// how many attachments the program stores to tile buffers.
struct MixSpill {
    list: Spill,
    spilled: u8,
}

/// F: RGBA8 at r0 beside RGBA32UI in tile buffer 0 (five dwords; refused by
/// name until the mixed key had a layout for it).
const SPILL_F: MixSpill = MixSpill {
    list: Spill {
        name: "F: RGBA8 + RGBA32UI",
        formats: &[GL_RGBA8, GL_RGBA32UI],
        fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out vec4 o0;
layout(location = 1) out uvec4 o1;
void main() {
    o0 = vec4(1.0);
    o1 = uvec4(1u, 2u, 3u, 4u);
}
",
        pbe: &[emit(U8U8U8U8, 1, SOURCE_8, 0, 0), emit(U32U32U32U32, 0, SOURCE_8, 0, 1)],
        span: 1,
        doutu: DOUTU_EOT2_TB1,
    },
    spilled: 1,
};

/// G: dEQP `fragment_out.random.9`: R32I at r0, R16I at r1 and RGBA32UI,
/// four dwords, in tile buffer 0.
const SPILL_G: MixSpill = MixSpill {
    list: Spill {
        name: "G: R32I + R16I + RGBA32UI",
        formats: &[GL_R32I, GL_R16I, GL_RGBA32UI],
        fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out highp int o0;
layout(location = 1) out highp int o1;
layout(location = 2) out highp uvec4 o2;
void main() {
    o0 = -5;
    o1 = 7;
    o2 = uvec4(1u, 2u, 3u, 4u);
}
",
        pbe: &[emit(S32, 0, SOURCE_8, 0, 0), emit(S16, 0, SOURCE_8, 1, 1), emit(U32U32U32U32, 0, SOURCE_8, 0, 2)],
        span: 2,
        doutu: DOUTU_EOT3_TB,
    },
    spilled: 1,
};

/// H: dEQP `fragment_out.random.31`: RG8UI at r0, then RGBA32UI and RG32I,
/// which both spill (a register target never follows a spilled one).
const SPILL_H: MixSpill = MixSpill {
    list: Spill {
        name: "H: RG8UI + RGBA32UI + RG32I",
        formats: &[GL_RG8UI, GL_RGBA32UI, GL_RG32I],
        fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out highp uvec2 o0;
layout(location = 1) out highp uvec4 o1;
layout(location = 2) out highp ivec2 o2;
void main() {
    o0 = uvec2(1u, 2u);
    o1 = uvec4(3u, 4u, 5u, 6u);
    o2 = ivec2(-7, 8);
}
",
        pbe: &[emit(U8U8, 0, SOURCE_8, 0, 0), emit(U32U32U32U32, 0, SOURCE_8, 0, 1), emit(S32S32, 0, SOURCE_8, 0, 2)],
        span: 1,
        doutu: DOUTU_EOT3_TB12,
    },
    spilled: 2,
};

/// I: a mix of float classes alone gets the same key and the same spill:
/// RGBA16F at r0-r1 and r2-r3, RGBA8 in tile buffer 0 (before, the draw
/// was refused by name: several outputs of one float class beside an
/// attachment of another class).
const SPILL_I: MixSpill = MixSpill {
    list: Spill {
        name: "I: RGBA16F + RGBA16F + RGBA8",
        formats: &[GL_RGBA16F, GL_RGBA16F, GL_RGBA8],
        fs: "#version 300 es
precision highp float;
layout(location = 0) out vec4 o0;
layout(location = 1) out vec4 o1;
layout(location = 2) out vec4 o2;
void main() {
    o0 = vec4(1.0, 0.5, 0.25, 2.0);
    o1 = vec4(4.0, 8.0, 16.0, 32.0);
    o2 = vec4(0.0, 1.0, 0.0, 1.0);
}
",
        pbe: &[
            emit(F16F16F16F16, 0, SOURCE_F16, 0, 0),
            emit(F16F16F16F16, 0, SOURCE_F16, 2, 1),
            emit(U8U8U8U8, 1, SOURCE_8, 0, 2),
        ],
        span: 4,
        doutu: DOUTU_EOT3_TB,
    },
    spilled: 1,
};

/// One mix past the registers, end to end.
fn check_mix_spill(c: &MixSpill) {
    let m = &c.list;
    let _g = rig();
    let _f = Fbo::new(m.formats);
    let n = m.formats.len();

    /* the key the GL core gives the draw: the mixed key of the list, whose
     * layout keeps the targets that fit in the registers and spills the
     * rest; no register-only layout exists */
    let targets: Vec<u32> = (0..n)
        .map(|i| {
            gles_surf_target_key(fb_target_format_n(ctx(), i as u8)).unwrap_or_else(|| panic!("{}: a key", m.name))
        })
        .collect();
    assert_eq!(shc_mixed_out_layout(&targets), None, "{}: past the four registers", m.name);
    let lay = shc_mixed_layout(&targets).unwrap_or_else(|| panic!("{}: a layout", m.name));
    assert_eq!((lay.span, lay.spilled), (m.span, c.spilled), "{}: the layout", m.name);
    let key = shc_blend_key_mixed(&targets).unwrap_or_else(|| panic!("{}: a mixed key", m.name));
    assert_eq!(yakogl::gl::target_keys::draw_mixed_key(ctx()), Some(key), "{}: the GL core's key", m.name);

    /* the draw is accepted: one kick of every target, the end-of-tile
     * program of the layout, and each attachment's PBE state, a spilled
     * one's source at dword 0 */
    let frame = drawn(m.fs).unwrap_or_else(|e| panic!("{}: draw error {e:#x}: {:?}", m.name, logs()));
    assert_eq!(frame.num_rt as usize, n, "{}: kick num_rt", m.name);
    assert_eq!(frame.doutu, m.doutu, "{}: the end-of-tile program", m.name);
    assert_eq!(frame.emits[..n], *m.pbe, "{}: PBE states", m.name);
    assert!(frame.emits[n..].iter().all(|e| *e == decode(0)), "{}: no further state", m.name);
    let bad = ["refused", "no fragment shader variant", "not emitted"];
    assert!(!logs().iter().any(|l| bad.iter().any(|b| l.contains(b))), "{}: {:?}", m.name, logs());

    /* the program of the key: the registers of the targets that fit, the
     * tile buffers of the others, and the key the back end checks */
    assert_eq!(record_for(m.fs, key), (m.span, c.spilled, key), "{}: the record", m.name);
}

#[test]
fn spill_f_rgba8_beside_rgba32ui_draws() {
    check_mix_spill(&SPILL_F);
}

#[test]
fn spill_g_seed_9_r32i_r16i_rgba32ui_draws() {
    check_mix_spill(&SPILL_G);
}

#[test]
fn spill_h_seed_31_rg8ui_rgba32ui_rg32i_draws() {
    check_mix_spill(&SPILL_H);
}

#[test]
fn spill_i_rgba16f_rgba16f_rgba8_draws() {
    check_mix_spill(&SPILL_I);
}

/// A mix past the registers under a colour mask that keeps some channels
/// stays refused by name: the mixed key carries no mask.
#[test]
fn a_spilled_mix_under_a_partial_color_mask_stays_refused_by_name() {
    let _g = rig();
    let _f = Fbo::new(SPILL_F.list.formats);
    // SAFETY: plain GL call; `rig` restores the mask.
    unsafe { glColorMask(1, 0, 1, 1) };
    let (e, frame) = try_draw(SPILL_F.list.fs);
    assert!(frame.is_none() && e == GL_INVALID_OPERATION, "refused, not drawn: {e:#x}: {:?}", logs());
    assert!(logs().iter().any(|l| l.contains("draw refused")), "named: {:?}", logs());
    assert!(KICKS.lock().unwrap().is_empty(), "no kick");
}

/* ---- SRGB8_ALPHA8 beside an integer attachment ------------------------------------ */

const S8S8S8S8: u32 = 0x01;

/// J: RGBA8I at r0, SRGB8_ALPHA8 at r2-r3 (dEQP `fragment_out.random.1`'s
/// first two attachments). The sRGB colour is clamped and written as halves
/// (R, G then B, A): (2, 0.5, -1, 1) is (1, 0.5, 0, 1); the PBE encodes them.
const MIX_J: Mix = Mix {
    name: "J: RGBA8I + SRGB8_ALPHA8",
    formats: &[GL_RGBA8I, GL_SRGB8_ALPHA8],
    fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out ivec4 o0;
layout(location = 1) out vec4 o1;
void main() {
    o0 = ivec4(1, -2, 3, -4);
    o1 = vec4(2.0, 0.5, -1.0, 1.0);
}
",
    pbe: &[emit(S8S8S8S8, 0, SOURCE_8, 0, 0), emit(U8U8U8U8, 1, SOURCE_F16, 2, 1)],
    starts: &[0, 2],
    regs: &[(0, 0xfc03_fe01), (2, 0x3800_3c00), (3, 0x3c00_0000)],
};

/// K: SRGB8_ALPHA8 as draw buffer 0 at r0-r1, R32UI at r2 (the shape of
/// dEQP `fragment_out.random.69`, an sRGB attachment before an integer one).
const MIX_K: Mix = Mix {
    name: "K: SRGB8_ALPHA8 + R32UI",
    formats: &[GL_SRGB8_ALPHA8, GL_R32UI],
    fs: "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out vec4 o0;
layout(location = 1) out uint o1;
void main() {
    o0 = vec4(0.25, 0.5, 0.75, 1.5);
    o1 = 9u;
}
",
    pbe: &[emit(U8U8U8U8, 1, SOURCE_F16, 0, 0), emit(U32, 0, SOURCE_8, 2, 1)],
    starts: &[0, 2],
    regs: &[(0, 0x3800_3400), (1, 0x3c00_3a00), (2, 9)],
};

/// The PBE REG word 0 `gamma` bit (pbestate.xml REG_WORD0, bit 4) of
/// attachment `i` of the last kick.
fn kick_gamma(i: usize) -> u64 {
    let kicks = KICKS.lock().unwrap();
    (kicks.last().expect("a kick").1[i][0] >> 4) & 1
}

/// [`check`] for a list with an sRGB attachment: the per-target keys are
/// the mixed list's ([`gles_surf_mixed_target_key`]), the sRGB one
/// [`SHC_TARGET_KEY_SRGB`] (slot code 0x04); the GL core keys the draw with
/// their mixed key, the back end draws it with nothing refused, the record
/// of the key spans the layout, and the program writes each target's dwords
/// where the emit reads them. `gamma` is set on the sRGB attachments alone.
fn check_srgb(m: &Mix) {
    let _g = rig();
    let _f = Fbo::new(m.formats);
    let n = m.formats.len();
    let targets: Vec<u32> =
        (0..n).map(|i| gles_surf_mixed_target_key(fb_target_format_n(ctx(), i as u8)).unwrap()).collect();
    let srgb: Vec<u64> = m.formats.iter().map(|&f| u64::from(f == GL_SRGB8_ALPHA8)).collect();
    for (i, t) in targets.iter().enumerate() {
        assert_eq!(*t == SHC_TARGET_KEY_SRGB, srgb[i] == 1, "{}: target {i}'s key", m.name);
    }
    let key = shc_blend_key_mixed(&targets).unwrap_or_else(|| panic!("{}: a mixed key", m.name));
    let at = srgb.iter().position(|&s| s == 1).unwrap();
    assert_eq!((key >> (10 + 5 * at)) & 0x1f, 0x04, "{}: the sRGB slot code", m.name);
    assert_eq!(yakogl::gl::target_keys::draw_mixed_key(ctx()), Some(key), "{}: the GL core's key", m.name);
    let (starts, span) = shc_mixed_out_layout(&targets).expect("a layout");
    assert_eq!(&starts[..n], m.starts, "{}: register starts", m.name);

    let frame = drawn(m.fs).unwrap_or_else(|e| panic!("{}: draw error {e:#x}: {:?}", m.name, logs()));
    assert_eq!(frame.num_rt as usize, n, "{}: kick num_rt", m.name);
    assert_eq!(frame.emits[..n], *m.pbe, "{}: PBE states", m.name);
    assert!(frame.emits[n..].iter().all(|e| *e == decode(0)), "{}: no further state", m.name);
    let gammas: Vec<u64> = (0..n).map(kick_gamma).collect();
    assert_eq!(gammas, srgb, "{}: the PBE encodes the sRGB attachment alone", m.name);
    let bad = ["refused", "no fragment shader variant", "not emitted"];
    assert!(!logs().iter().any(|l| bad.iter().any(|b| l.contains(b))), "{}: {:?}", m.name, logs());

    assert_eq!(record_for(m.fs, key), (span, 0, key), "{}: the record", m.name);
    let (num_outputs, image) = compile_for(m.fs, key);
    assert_eq!(num_outputs, span, "{}: the program's registers", m.name);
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

#[test]
fn mix_j_srgb_beside_rgba8i_draws() {
    check_srgb(&MIX_J);
}

#[test]
fn mix_k_srgb_first_beside_r32ui_draws() {
    check_srgb(&MIX_K);
}

/// L: RGBA8I, SRGB8_ALPHA8 and RGB10_A2 (the three attachments of dEQP
/// `fragment_out.random.1`). Rule A: the shape is accepted -- no GL error,
/// nothing refused -- and drawn by the program of its mixed key, the sRGB
/// attachment through its own slot (code 0x04, `gamma` on it alone) and the
/// RGB10_A2 one through `SHC_TARGET_KEY_RGB10A2` (slot code 0x08).
/// `REFUSE_RGB10A2_MRT` is left for the lists the mixed key does not carry.
#[test]
fn mix_l_srgb_beside_rgba8i_and_rgb10a2_draws_through_the_srgb_slot() {
    let formats = [GL_RGBA8I, GL_SRGB8_ALPHA8, GL_RGB10_A2];
    let fs = "#version 300 es
precision highp float;
precision highp int;
layout(location = 0) out ivec4 o0;
layout(location = 1) out vec4 o1;
layout(location = 2) out vec4 o2;
void main() {
    o0 = ivec4(1, -2, 3, -4);
    o1 = vec4(2.0, 0.5, -1.0, 1.0);
    o2 = vec4(0.25, 0.5, 0.75, 1.0);
}
";
    let _g = rig();
    let _f = Fbo::new(&formats);
    let targets: Vec<u32> =
        (0..3).map(|i| gles_surf_mixed_target_key(fb_target_format_n(ctx(), i as u8)).unwrap()).collect();
    assert_eq!(targets[1], SHC_TARGET_KEY_SRGB, "the sRGB attachment's key");
    assert_eq!(targets[2], yakogl::target_key::SHC_TARGET_KEY_RGB10A2, "the RGB10_A2 attachment's key");
    let key = shc_blend_key_mixed(&targets).expect("a mixed key");
    assert_eq!((key >> (10 + 5)) & 0x1f, 0x04, "the sRGB slot code");
    assert_eq!((key >> (10 + 10)) & 0x1f, 0x08, "the RGB10_A2 slot code");
    assert_eq!(yakogl::gl::target_keys::draw_mixed_key(ctx()), Some(key), "the GL core's key");

    let frame = drawn(fs).unwrap_or_else(|e| panic!("draw error {e:#x}: {:?}", logs()));
    assert_eq!(frame.num_rt, 3, "kick num_rt");
    assert_eq!(frame.emits[0], emit(S8S8S8S8, 0, SOURCE_8, 0, 0), "the RGBA8I attachment's PBE state");
    assert_eq!(frame.emits[1], emit(U8U8U8U8, 1, SOURCE_F16, 2, 1), "the sRGB attachment's PBE state");
    assert_eq!((kick_gamma(0), kick_gamma(1), kick_gamma(2)), (0, 1, 0), "gamma on the sRGB attachment alone");
    let bad = ["refused", "no fragment shader variant", "not emitted"];
    assert!(!logs().iter().any(|l| bad.iter().any(|b| l.contains(b))), "{:?}", logs());
}

/// J's list cleared per draw buffer (glClearBufferiv on the RGBA8I
/// attachment, glClearBufferfv on the sRGB one), alone and then with a draw
/// after it: no error, nothing refused or left uncleared, one frame of both
/// attachments with the sRGB one's PBE state and `gamma`. The sRGB
/// attachment's clear is its own quad of the linear colour's clamped halves
/// (src/pvr/backend_tests.rs
/// `an_srgb_attachment_beside_an_integer_one_clears_and_stores_its_own_halves`
/// reads it).
#[test]
fn mix_j_clears_per_draw_buffer() {
    let m = &MIX_J;
    let bad = ["refused", "not cleared", "not emitted"];
    let ic: [GLint; 4] = [5, -6, 7, -8];
    let fc: [GLfloat; 4] = [0.2, 1.5, -0.5, 1.0];
    for then_draw in [false, true] {
        let _g = rig();
        let _f = Fbo::new(m.formats);
        EMITS.lock().unwrap().clear();
        KICKS.lock().unwrap().clear();
        with_platform(|p| p.log.clear());
        // SAFETY: plain GL calls; the colours outlive them.
        unsafe {
            glClearBufferiv(GL_COLOR, 0, ic.as_ptr());
            glClearBufferfv(GL_COLOR, 1, fc.as_ptr());
            assert_eq!(glGetError(), GL_NO_ERROR, "the clears: {:?}", logs());
        }
        assert!(!logs().iter().any(|l| bad.iter().any(|b| l.contains(b))), "the clears: {:?}", logs());
        let emits = if then_draw {
            let frame = drawn(m.fs).unwrap_or_else(|e| panic!("draw error {e:#x}: {:?}", logs()));
            assert_eq!(frame.num_rt, 2);
            frame.emits
        } else {
            // SAFETY: plain GL call.
            unsafe { glFlush() };
            let emits = EMITS.lock().unwrap().clone();
            assert_eq!(emits.len(), 1, "one end-of-tile program: {:?}", logs());
            emits[0].chunks(2).map(|p| decode(p[1])).collect()
        };
        assert_eq!(emits[..2], *m.pbe, "PBE states (draw {then_draw})");
        assert_eq!((kick_gamma(0), kick_gamma(1)), (0, 1), "gamma (draw {then_draw})");
        assert!(!logs().iter().any(|l| bad.iter().any(|b| l.contains(b))), "draw {then_draw}: {:?}", logs());
    }
}
