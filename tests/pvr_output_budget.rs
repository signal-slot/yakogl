// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
//! The `legit-notsupported-pvr-output-budget` family of the AM62P dEQP-GLES3
//! run (plan #388 item fix-output-budget, issue #313): 22 cases of
//! `dEQP-GLES3.functional.fragment_out.random` the board answered
//! NotSupported, "Framebuffer not supported" (es3fFragmentOutputTests.cpp
//! :290), because `glCheckFramebufferStatus` said GL_FRAMEBUFFER_UNSUPPORTED
//! for four attachments past the pixel's four 32-bit output registers
//! (src/gl/framebuffer.rs `pvr_output_budget_ok`).
//!
//! ES 3.0.6 section 4.4.4.2 lets an implementation answer
//! FRAMEBUFFER_UNSUPPORTED for "the combination of internal formats of the
//! attached images" only outside what it must support; its "Required
//! Framebuffer Formats" says: "Implementations must support framebuffer
//! objects with up to MAX_COLOR_ATTACHMENTS color attachments, and a depth
//! and stencil attachment. Each color attachment may be in any of the
//! required color formats for textures and renderbuffers described in
//! sections 3.8.3.1 and 4.4.2.2." The required colour-renderable formats are
//! those Table 3.13 marks colour-renderable (R8, RG8, RGB8, RGB565, RGBA4,
//! RGB5_A1, RGBA8, RGB10_A2, RGB10_A2UI, SRGB8_ALPHA8 and the 8/16/32-bit
//! signed and unsigned integer R, RG, RGBA formats). The 16-bit float
//! formats are colour-renderable only through GL_EXT_color_buffer_half_float
//! or GL_EXT_color_buffer_float, which add them to no required set.
//!
//! So 19 of the 22 (every attachment of a required format) must be complete
//! and drawn: seeds 0, 8, 17, 21, 25, 29, 33, 41, 45, 55, 56, 66, 70, 72,
//! 75, 78, 86, 88 and 90. Three (71: RG16F, RGBA16I, RG16F, R16F; 79:
//! RG32UI, RGB10_A2UI, RGBA16F, RG16I; 82: R32UI, R8, RGB10_A2, RGBA16F)
//! hold a half-float attachment, so GL_FRAMEBUFFER_UNSUPPORTED stays an
//! allowed answer for them; they are pinned at what this tree answers.
//!
//! The budget lift (plan #325's four-slot mixed key, the back end's mixed
//! spill to tile buffers and `pvr_output_budget_ok`'s `pvr_mix_spills`)
//! makes the 19 complete. Each is drawn here as dEQP draws it (its
//! renderbuffers, its fragment outputs: types, precisions, locations and
//! arrays from the case generator; constants for values) through the GL
//! core and the REAL PowerVR back end on a host platform at four draw
//! targets (the test knob `pvr_debug_set_draw_targets(4)`): the framebuffer
//! is complete, the draw raises no error and is refused by no rule, and it
//! is one kick of four PBE states whose end-of-tile program emits all four
//! attachments in order. HOST-ONLY: what the PBE stores is not seen.
//!
//! The case generator is ported from VK-GL-CTS commit
//! 93bca01861b0e3ef3c387027a9791e6d065f900c,
//! modules/gles3/functional/es3fFragmentOutputTests.cpp (`createRandomCase`)
//! with de::Random (deRandom.c), as tests/es3_fragout_random_v3d.rs ports
//! them. Those sources are Copyright 2014 The Android Open Source Project,
//! under the Apache License 2.0, as this file is. The platform and command
//! generator stand-ins are tests/es3_mrt4_spill_pvr.rs's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test pvr_output_budget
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

/* ---- the platform ------------------------------------------------------------ */

const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];

struct Alloc {
    /// The backing the "GPU" address points at, kept until freed.
    _mem: Box<[u64]>,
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
        p.allocs.insert(gpu, Alloc { _mem: mem });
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
 * same stand-ins as tests/es3_mrt4_spill_pvr.rs, the end-of-tile one recording. */

/// Every end-of-tile data generation: the pairs asked for and the emit words.
static EOT: Mutex<Vec<(u32, Vec<u32>)>> = Mutex::new(Vec::new());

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
    unsafe { pvr_vdm_emit_index_list_instanced(dw, topology, addr, count, 0, why) }
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_index_list_instanced(
    dw: *mut u32,
    topology: u32,
    addr: u64,
    count: u32,
    instance_count: u32,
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

/* ---- the context, the stand-in and the framebuffers --------------------------- */

const SIZE: i32 = 16;

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

/// The one context of the file, with `targets` draw targets set by the
/// knob (0: the build's own count) and the back end brought up for it: a change of
/// count restarts the back end, as a board brings the driver and the back
/// end up after the knob. The tests take turns.
fn rig(targets: u8) -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::pvr::debug::pvr_debug_set_draw_targets(i32::from(targets));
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
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glUseProgram(0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    if pvr_backend_eot_pairs() != eot_pds_pairs(eot_four_rt()) {
        pvr_backend_shutdown();
        assert_eq!(pvr_backend_init(), 0, "{:?}", logs());
    }
    pvr_backend_set_option(PVR_BACKEND_OPT_PARTIAL_RENDER, 0);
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

/// What one piece of GL work handed the hardware.
struct Frame {
    kicks: Vec<PvrRenderKick>,
    /// Every end-of-tile data generation: pairs asked for, emit words.
    eot: Vec<(u32, Vec<u32>)>,
}

/// The kicks and end-of-tile generations of `f`.
fn frame_of(f: impl FnOnce()) -> Frame {
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    with_platform(|p| p.kicks.clear());
    EOT.lock().unwrap().clear();
    f();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    Frame { kicks: with_platform(|p| p.kicks.clone()), eot: EOT.lock().unwrap().clone() }
}

/// The PBE STATE_WORD1 fields of one emit: `source_pos` (the first output
/// register) and `mrt_index` (pbestate.xml).
fn source_and_index(w1: u32) -> (u32, u32) {
    ((w1 >> 14) & 3, (w1 >> 16) & 7)
}

/// The (source_pos, mrt_index) of the first `n` emits of one generation.
fn emits(words: &[u32], n: usize) -> Vec<(u32, u32)> {
    words.chunks(2).take(n).map(|p| source_and_index(p[1])).collect()
}
/* ---- de::Random and createRandomCase (es3fFragmentOutputTests.cpp) ----------- */

struct Random {
    x: u32,
    y: u32,
    z: u32,
    w: u32,
}

impl Random {
    /// deRandom_init.
    fn new(seed: u32) -> Self {
        Random {
            x: ((seed as i32).wrapping_neg() as u32) ^ 123456789,
            y: 362436069u32.wrapping_mul(seed),
            z: 521288629 ^ (seed >> 7),
            w: 88675123 ^ (seed << 3),
        }
    }
    /// deRandom_getUint32.
    fn get_u32(&mut self) -> u32 {
        let w = self.w;
        let t = self.x ^ (self.x << 11);
        self.x = self.y;
        self.y = self.z;
        self.z = w;
        self.w = (w ^ (w >> 19)) ^ (t ^ (t >> 8));
        self.w
    }
    /// deRandom_getFloat: [0, 1[.
    fn get_float(&mut self) -> f32 {
        (self.get_u32() & 0x0FFF_FFFF) as f32 / (0x0FFF_FFFFu32 + 1) as f32
    }
    /// de::Random::getInt: [min, max].
    fn get_int(&mut self, min: i32, max: i32) -> i32 {
        min.wrapping_add((self.get_u32() % ((max as u32).wrapping_sub(min as u32).wrapping_add(1))) as i32)
    }
    /// de::Random::choose<T>(first, last): reservoir sampling of one item.
    fn choose<T: Copy>(&mut self, items: &[T]) -> T {
        let mut val = items[0];
        for (ndx, item) in items.iter().enumerate().skip(1) {
            if self.get_int(0, ndx as i32) < 1 {
                val = *item;
            }
        }
        val
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Float,
    Int,
    Uint,
}

/// `outputTypes`: (GLSL name, class, components).
const TYPES: [(&str, Class, u32); 12] = [
    ("float", Class::Float, 1),
    ("vec2", Class::Float, 2),
    ("vec3", Class::Float, 3),
    ("vec4", Class::Float, 4),
    ("int", Class::Int, 1),
    ("ivec2", Class::Int, 2),
    ("ivec3", Class::Int, 3),
    ("ivec4", Class::Int, 4),
    ("uint", Class::Uint, 1),
    ("uvec2", Class::Uint, 2),
    ("uvec3", Class::Uint, 3),
    ("uvec4", Class::Uint, 4),
];
const PRECISIONS: [&str; 3] = ["lowp", "mediump", "highp"];
const FLOAT_FORMATS: [GLenum; 16] = [
    GL_RGBA32F,
    GL_RGBA16F,
    GL_R11F_G11F_B10F,
    GL_RG32F,
    GL_RG16F,
    GL_R32F,
    GL_R16F,
    GL_RGBA8,
    GL_SRGB8_ALPHA8,
    GL_RGB10_A2,
    GL_RGBA4,
    GL_RGB5_A1,
    GL_RGB8,
    GL_RGB565,
    GL_RG8,
    GL_R8,
];
const INT_FORMATS: [GLenum; 9] =
    [GL_RGBA32I, GL_RGBA16I, GL_RGBA8I, GL_RG32I, GL_RG16I, GL_RG8I, GL_R32I, GL_R16I, GL_R8I];
const UINT_FORMATS: [GLenum; 10] =
    [GL_RGBA32UI, GL_RGBA16UI, GL_RGBA8UI, GL_RGB10_A2UI, GL_RG32UI, GL_RG16UI, GL_RG8UI, GL_R32UI, GL_R16UI, GL_R8UI];

/// `FragmentOutput`: one `out` of the fragment shader.
#[derive(Clone, Debug)]
struct Output {
    ty: usize,
    precision: &'static str,
    location: u32,
    /// 0: not an array.
    array_len: u32,
}

#[derive(Clone, Debug)]
struct Case {
    seed: u32,
    outputs: Vec<Output>,
    /// One per colour attachment, attachment n at location n.
    formats: Vec<GLenum>,
}

/// createRandomCase(context, 2, 4, seed).
fn random_case(seed: u32) -> Case {
    let mut rnd = Random::new(seed);
    let num_targets = rnd.get_int(2, 4) as u32;
    let types: Vec<usize> = (0..TYPES.len()).collect();
    let mut outputs = Vec::new();
    let mut out_types = Vec::new();
    let mut cur = 0;
    while cur < num_targets {
        let use_array = rnd.get_float() < 0.3;
        let array_len = if use_array { rnd.get_int(1, (num_targets - cur) as i32) as u32 } else { 0 };
        let ty = rnd.choose(&types);
        let precision = rnd.choose(&PRECISIONS);
        let o = Output { ty, precision, location: cur, array_len };
        cur += o.array_len.max(1);
        out_types.extend((0..o.array_len.max(1)).map(|_| ty));
        outputs.push(o);
    }
    let formats = out_types
        .iter()
        .map(|&t| match TYPES[t].1 {
            Class::Float => rnd.choose(&FLOAT_FORMATS),
            Class::Int => rnd.choose(&INT_FORMATS),
            Class::Uint => rnd.choose(&UINT_FORMATS),
        })
        .collect();
    Case { seed, outputs, formats }
}

/// The case's fragment shader: dEQP's outputs (type, precision, location,
/// array), each written a constant of its type (dEQP passes its values
/// through varyings; the outputs, which decide the layout, are the same).
fn fragment_shader(c: &Case) -> String {
    let mut fs = String::from("#version 300 es\n");
    let mut body = String::new();
    for (n, o) in c.outputs.iter().enumerate() {
        let (name, class, comps) = TYPES[o.ty];
        let value = match class {
            Class::Float => format!("{name}({})", ["0.25", "0.5", "0.75", "1.0"][..comps as usize].join(", ")),
            Class::Int => format!("{name}({})", ["1", "-2", "3", "-4"][..comps as usize].join(", ")),
            Class::Uint => format!("{name}({})", ["1u", "2u", "3u", "4u"][..comps as usize].join(", ")),
        };
        if o.array_len > 0 {
            fs += &format!("layout(location = {}) out {} {name} out{n}[{}];\n", o.location, o.precision, o.array_len);
            for e in 0..o.array_len {
                body += &format!("\tout{n}[{e}] = {value};\n");
            }
        } else {
            fs += &format!("layout(location = {}) out {} {name} out{n};\n", o.location, o.precision);
            body += &format!("\tout{n} = {value};\n");
        }
    }
    fs + "\nvoid main()\n{\n" + &body + "}\n"
}

/* ---- the family and the spec ----------------------------------------------------- */

/// docs/es3/am62p-gles3-notpass.tsv's `legit-notsupported-pvr-output-budget`.
const FAMILY: [u32; 22] = [0, 8, 17, 21, 25, 29, 33, 41, 45, 55, 56, 66, 70, 71, 72, 75, 78, 79, 82, 86, 88, 90];
/// The cases whose every attachment is of a required format: ES 3.0 makes
/// them complete.
const REQUIRED: [u32; 19] = [0, 8, 17, 21, 25, 29, 33, 41, 45, 55, 56, 66, 70, 72, 75, 78, 86, 88, 90];
/// The cases with a half-float attachment (GL_EXT_color_buffer_half_float):
/// GL_FRAMEBUFFER_UNSUPPORTED stays allowed.
const HALF_FLOAT: [u32; 3] = [71, 79, 82];

/// ES 3.0.6 Table 3.13: the sized internal formats marked colour-renderable
/// that the generator draws from (the required colour formats of 4.4.4.2).
fn required_color_renderable(f: GLenum) -> bool {
    matches!(
        f,
        GL_R8
            | GL_RG8
            | GL_RGB8
            | GL_RGB565
            | GL_RGBA4
            | GL_RGB5_A1
            | GL_RGBA8
            | GL_RGB10_A2
            | GL_RGB10_A2UI
            | GL_SRGB8_ALPHA8
    ) || INT_FORMATS.contains(&f)
        || UINT_FORMATS.contains(&f)
}

/// The family is the four-attachment cases, and the spec splits it 19 / 3:
/// every attachment of a required format, or one of RG16F, R16F, RGBA16F.
#[test]
fn the_family_splits_19_required_and_3_half_float() {
    for s in FAMILY {
        assert_eq!(random_case(s).formats.len(), 4, "seed {s}: four attachments");
    }
    let required: Vec<u32> =
        FAMILY.into_iter().filter(|&s| random_case(s).formats.iter().all(|&f| required_color_renderable(f))).collect();
    assert_eq!(required, REQUIRED);
    for s in HALF_FLOAT {
        let c = random_case(s);
        let half: Vec<GLenum> = c.formats.iter().copied().filter(|f| !required_color_renderable(*f)).collect();
        assert!(!half.is_empty(), "seed {s}");
        assert!(half.iter().all(|f| [GL_R16F, GL_RG16F, GL_RGBA16F].contains(f)), "seed {s}: {half:x?}");
    }
    // the generator is dEQP's: seed 21 is tests/es3_mrt4_spill_pvr.rs's
    // RG8I, RG32I, RG16I, RG16I; seed 71 the half-float mix the TSV names
    assert_eq!(random_case(21).formats, [GL_RG8I, GL_RG32I, GL_RG16I, GL_RG16I]);
    assert_eq!(random_case(71).formats, [GL_RG16F, GL_RGBA16I, GL_RG16F, GL_R16F]);
}

/// A framebuffer of `c`'s renderbuffers (es3fFragmentOutputTests.cpp `init`:
/// one renderbuffer an attachment, attachment n at COLOR_ATTACHMENT n, every
/// one a draw buffer), bound for drawing; its status.
fn case_fbo(c: &Case) -> GLenum {
    // SAFETY: plain GL calls; room for the names.
    unsafe {
        let mut fbo = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for (i, f) in c.formats.iter().enumerate() {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *f, SIZE, SIZE);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, ATT[i], GL_RENDERBUFFER, rb);
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "seed {}: framebuffer setup: {:?}", c.seed, logs());
        glDrawBuffers(c.formats.len() as GLsizei, ATT.as_ptr());
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    }
}

/// The framebuffer of `c` with its attachments and the framebuffer deleted.
fn release_fbo() {
    // SAFETY: plain GL calls on names the bound framebuffer holds.
    unsafe {
        let mut fbo: GLint = 0;
        glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &mut fbo);
        for a in ATT {
            let mut rb: GLint = 0;
            glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, a, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME, &mut rb);
            if rb != 0 {
                glDeleteRenderbuffers(1, &(rb as GLuint));
            }
        }
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &(fbo as GLuint));
        while glGetError() != GL_NO_ERROR {}
    }
}

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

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
        assert_eq!(ok, 1, "{text}\ndid not compile");
        s
    }
}

/// Links `fs` beside [`VS`] and makes it current; the program's name.
fn use_program(fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{fs}\ndid not link");
        glDeleteShader(v);
        glDeleteShader(f);
        glUseProgram(p);
        p
    }
}

fn draw_triangle() {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
}

/// Draws case `c` into its framebuffer (complete): the frame, the draw's
/// GL error and the back end's log of it.
fn draw_case(c: &Case) -> (Frame, GLenum, Vec<String>) {
    let p = use_program(&fragment_shader(c));
    with_platform(|p| p.log.clear());
    let mut err = GL_NO_ERROR;
    let f = frame_of(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glViewport(0, 0, SIZE, SIZE);
            while glGetError() != GL_NO_ERROR {}
        }
        draw_triangle();
        err = error();
    });
    let log = logs();
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(p);
    }
    (f, err, log)
}

/// The 19 cases ES 3.0 requires: complete, and each draw is one kick of four
/// PBE states through a four-target end-of-tile program (the plain one or
/// the tile-buffer one, 0x64 / 0x74 in the stand-in driver's record), whose
/// four emits are attachments 0..3 in order, every one stored. No rule of
/// the back end refuses it (its log names none).
#[test]
fn the_required_layouts_are_complete_and_drawn() {
    let _g = rig(4);
    let mut failed = Vec::new();
    for s in REQUIRED {
        let c = random_case(s);
        let st = case_fbo(&c);
        if st != GL_FRAMEBUFFER_COMPLETE {
            failed.push(format!("seed {s} {:x?}: status {st:#x}", c.formats));
            release_fbo();
            continue;
        }
        let (f, err, log) = draw_case(&c);
        let why = (|| {
            if err != GL_NO_ERROR {
                return Some(format!("draw error {err:#x}"));
            }
            if log.iter().any(|l| l.contains("refused") || l.contains("not emitted")) {
                return Some("refused by the back end".into());
            }
            if f.kicks.len() != 1 {
                return Some(format!("{} kicks", f.kicks.len()));
            }
            let k = &f.kicks[0];
            if k.frag.num_rt != 4 || k.frag.pbe_word[..4].contains(&[0, 0]) {
                return Some(format!("{} PBE states {:x?}", k.frag.num_rt, &k.frag.pbe_word[..4]));
            }
            if ![0x64, 0x74].contains(&k.frag.event_pixel_pds_info) {
                return Some(format!("end-of-tile program info {:#x}", k.frag.event_pixel_pds_info));
            }
            let [(pairs, words)] = &f.eot[..] else { return Some(format!("{} end-of-tile programs", f.eot.len())) };
            let idx: Vec<u32> = emits(words, 4).into_iter().map(|(_, i)| i).collect();
            if *pairs != 4 || idx != [0, 1, 2, 3] || words[..8].contains(&0) {
                return Some(format!("emits {pairs} pairs {words:x?}"));
            }
            None
        })();
        if let Some(why) = why {
            failed.push(format!("seed {s} {:x?}: {why}: {log:?}", c.formats));
        }
        release_fbo();
    }
    assert!(failed.is_empty(), "{} of 19 not drawn:\n{}", failed.len(), failed.join("\n"));
}

/// The three half-float cases: ES 3.0 allows GL_FRAMEBUFFER_UNSUPPORTED for
/// them, so either answer is right; pinned at this tree's (all three are
/// mixes the four-slot key carries, so they are complete and drawn like the
/// 19), and where complete, the draw raises no error.
#[test]
fn the_half_float_layouts_are_pinned_at_this_trees_answer() {
    let _g = rig(4);
    for s in HALF_FLOAT {
        let c = random_case(s);
        let st = case_fbo(&c);
        assert_eq!(st, GL_FRAMEBUFFER_COMPLETE, "seed {s} {:x?}: {:?}", c.formats, logs());
        let (f, err, log) = draw_case(&c);
        assert_eq!(err, GL_NO_ERROR, "seed {s}: {log:?}");
        assert_eq!(f.kicks.len(), 1, "seed {s}: {log:?}");
        assert_eq!(f.kicks[0].frag.num_rt, 4, "seed {s}: {log:?}");
        release_fbo();
    }
}
