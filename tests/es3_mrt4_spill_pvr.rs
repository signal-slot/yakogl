// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR end-of-tile emit when two or three of four targets spill to
//! tile buffers (item spill4-pin-pvr of plan #368; docs/notes/pvr-mrt4-
//! budget.md section 4.2; defect D2 of item mesa-rt4-pvr), through the GL
//! core and the REAL back end on a host platform, at four draw targets
//! (the test knob `pvr_debug_set_draw_targets(4)`), single sample.
//!
//! `mrt_layout::layout` picks `Eot4Tb { spilled: 2 | 3 }` for four targets
//! whose last two or three do not fit the four output registers, and the
//! driver uploads `eot4_tb2` / `eot4_tb3`; but the back end emits only the
//! LAST attachment from a tile buffer (`b.frame_tile_buffers` and `i + 1 ==
//! nrt_want`), so the end-of-tile emit stops at the first target past the
//! registers. Mesa emits every spilled target from its tile buffer
//! (pvr_arch_cmd_buffer.c). Pinned here:
//!
//! - passing: widths (2,2,2) (three RGBA16F targets, one spill, at the last
//!   target, `Eot3Tb`) give three PBE states, the three-emit tile-buffer
//!   program, and the spilled target emitted from tile buffer 0;
//! - (pins now assert the refusal, see `assert_refused_over_budget`) defect D2: four RGBA16F targets (2,2,2,2, `eot4_tb2`)
//!   must give four PBE states, a four-pair end-of-tile program with both
//!   spilled emits reading tile buffers, and both spilled targets stored;
//! - (same) measured earlier: one spill at the last of FOUR
//!   targets (1,1,1,2, `eot4_tb1`) is not emitted either (`num_rt` 3);
//! - three spills (4,2,2,2, `eot4_tb3`): the only width-4 first target that
//!   can sit beside float targets is RGBA32F, which this tip refuses
//!   (GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, not colour-renderable), so the
//!   refusal is pinned instead of the end-of-tile emit.
//!
//! - four-target mixes (plan #325 item mrt4-mix-backend): dEQP
//!   `fragment_out.random.24` and `.94` (four one-register targets, integer
//!   beside float) are drawn through the plain four-target program.
//! - four-target mixes past the registers (plan #325 item mrt4-budget-lift,
//!   inv-mrt4-budget step 4): complete, drawn with the last targets spilled
//!   to tile buffers (`eot4_tb`, `eot4_tb2`, `eot4_tb3`), and a clear that
//!   names a spilled target is refused by name (`REFUSE_SPILLED_CLEAR`).
//!   Four targets of ONE float class past the registers (four RGBA16F) are
//!   no mix and stay GL_FRAMEBUFFER_UNSUPPORTED.
//!
//! The expected values are what `mrt_layout::layout` returns. Item
//! pvr-budget-fb (running beside this one) may make glCheckFramebufferStatus
//! answer GL_FRAMEBUFFER_UNSUPPORTED for lists past the four 32-bit output
//! registers, which is every list here. On this tip none of them is refused
//! for that; the passing case accepts GL_FRAMEBUFFER_UNSUPPORTED as the
//! other allowed answer (and says so on stderr), the ignored defect cases
//! need the list complete. Not measurable on the host: what the PBE stores.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_mrt4_spill_pvr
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
#![allow(clippy::too_many_arguments, dead_code)]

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
use yakogl::pvr::internal::{PVR_INTERNAL_CLEAR_ATTACH1, PVR_INTERNAL_FBLOAD, PVR_INTERNAL_TABLE};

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

/// An FBO with a renderbuffer of each of `formats` at COLOR_ATTACHMENT0..,
/// every one a draw buffer, bound for drawing.
fn fbo(formats: &[GLenum]) -> GLuint {
    let mut fbo = 0;
    // SAFETY: plain GL calls; room for the names.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for (i, f) in formats.iter().enumerate() {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *f, SIZE, SIZE);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, ATT[i], GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(formats.len() as GLsizei, ATT.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    fbo
}

/// What one piece of GL work handed the hardware.
struct Frame {
    kicks: Vec<PvrRenderKick>,
    /// Every end-of-tile data generation: pairs asked for, emit words.
    eot: Vec<(u32, Vec<u32>)>,
    /// The fragment programs of the recorded objects (USC-heap offsets).
    fs: Vec<u64>,
}

/// The kicks, end-of-tile generations and fragment programs of `f`.
fn frame_of(f: impl FnOnce()) -> Frame {
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    with_platform(|p| p.kicks.clear());
    EOT.lock().unwrap().clear();
    KICK_FS.lock().unwrap().clear();
    f();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    Frame {
        kicks: with_platform(|p| p.kicks.clone()),
        eot: EOT.lock().unwrap().clone(),
        fs: KICK_FS.lock().unwrap().clone(),
    }
}

fn clear_all() -> Frame {
    frame_of(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(C[0], C[1], C[2], C[3]);
            glClear(GL_COLOR_BUFFER_BIT);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
    })
}

const C: [f32; 4] = [1.0, 0.5, 0.25, 1.0];

/// The PBE STATE_WORD1 fields of one emit: `source_pos` (the first output
/// register) and `mrt_index` (pbestate.xml).
fn source_and_index(w1: u32) -> (u32, u32) {
    ((w1 >> 14) & 3, (w1 >> 16) & 7)
}

/// The (source_pos, mrt_index) of the first `n` emits of one generation.
fn emits(words: &[u32], n: usize) -> Vec<(u32, u32)> {
    words.chunks(2).take(n).map(|p| source_and_index(p[1])).collect()
}

/* ---- the programs the objects ran ----------------------------------------------- */

fn table_words(i: usize) -> &'static [u32] {
    let sh = &PVR_INTERNAL_TABLE[i].shader;
    // SAFETY: a row of the generated table points at its own words.
    unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }
}

/// `words` against `base`: Some(k) when they are `base` with every byte that
/// differs moved up by the same `k` (the back end moves a program's pixel
/// output writes by rewriting their destination bytes), 0 when equal.
fn moved_by(words: &[u32], base: &[u32]) -> Option<u8> {
    if words.len() != base.len() {
        return None;
    }
    let bytes = |w: &[u32]| w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let (a, b) = (bytes(words), bytes(base));
    let mut k = None;
    for (x, y) in a.iter().zip(&b) {
        if x != y {
            let d = x.wrapping_sub(*y);
            if *k.get_or_insert(d) != d {
                return None;
            }
        }
    }
    Some(k.unwrap_or(0))
}

/// What the object of fragment program `off` is: a frame load writing from
/// register r, or a one-dword clear writing register r.
#[derive(Debug, PartialEq, Eq)]
enum Object {
    Load(u8),
    Clear(u8),
    Other,
}

fn object(off: u64) -> Object {
    let load = table_words(PVR_INTERNAL_FBLOAD);
    let clear = &PVR_INTERNAL_CLEAR_ATTACH1[..];
    let gpu = HEAP_USC_BASE + off;
    if let Some(r) = gpu_words(gpu, load.len()).and_then(|w| moved_by(&w, load)) {
        return Object::Load(r);
    }
    if let Some(r) = gpu_words(gpu, clear.len()).and_then(|w| moved_by(&w, clear)) {
        return Object::Clear(r);
    }
    Object::Other
}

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

/* ---- the cases ---------------------------------------------------------------------- */

/// The output-register dwords of a colour format here (`surf_out_dwords`).
fn dwords(f: GLenum) -> u8 {
    match f {
        GL_RGBA32F | GL_RGBA32UI | GL_RGBA32I => 4,
        GL_RGBA16F | GL_RG32I | GL_RG32UI | GL_RGBA16I | GL_RGBA16UI => 2,
        _ => 1,
    }
}

/// An FBO of `formats` (no completeness assert): the status, the name.
fn try_fbo(formats: &[GLenum]) -> GLenum {
    // SAFETY: plain GL calls; room for the names.
    unsafe {
        let mut fbo = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for (i, f) in formats.iter().enumerate() {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *f, SIZE, SIZE);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, ATT[i], GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(formats.len() as GLsizei, ATT.as_ptr());
        let st = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        while glGetError() != GL_NO_ERROR {}
        st
    }
}

/// What a four-output draw into `formats` handed the hardware, or the
/// framebuffer status when the list is refused.
fn draw(formats: &[GLenum]) -> Result<Frame, GLenum> {
    let st = try_fbo(formats);
    if st != GL_FRAMEBUFFER_COMPLETE {
        return Err(st);
    }
    let mut fs = String::from("#version 300 es\nprecision mediump float;\n");
    for i in 0..formats.len() {
        fs += &format!("layout(location = {i}) out vec4 o{i};\n");
    }
    fs += "void main() {\n";
    for i in 0..formats.len() {
        fs += &format!("o{i} = vec4({}.0, 0.5, 0.25, 1.0);\n", i % 2);
    }
    fs += "}\n";
    use_program(&fs);
    Ok(frame_of(|| {
        // SAFETY: plain GL call.
        unsafe { glViewport(0, 0, SIZE, SIZE) };
        draw_triangle();
    }))
}

use yakogl::pvr::mrt_layout::{layout, EotProgram};

/// The CR_EVENT_PIXEL_PDS_INFO of the tile-buffer programs the stand-in
/// driver reports (`event_pixel_pds_info_tb_n[targets]`, as the back end
/// takes it by the number of targets).
fn tb_info(p: EotProgram) -> u32 {
    match p {
        EotProgram::Eot2Tb1 => 0x72,
        EotProgram::Eot3Tb | EotProgram::Eot3Tb12 => 0x73,
        EotProgram::Eot4Tb { .. } => 0x74,
        EotProgram::Plain { .. } => panic!("not a tile-buffer program"),
    }
}

/// What `mrt_layout::layout` says the frame of `formats` must be, checked
/// against the kick and the end-of-tile data of `f`.
fn assert_layout_emitted(formats: &[GLenum], f: &Frame) {
    let d: Vec<u8> = formats.iter().map(|&x| dwords(x)).collect();
    let l = layout(&d).expect("the layout exists");
    let n = l.targets as usize;
    assert_eq!(error(), GL_NO_ERROR, "{:?}", logs());
    assert_eq!(f.kicks.len(), 1, "{formats:x?}: {:?}", logs());
    let k = &f.kicks[0];
    assert_eq!(k.frag.num_rt as usize, n, "{formats:x?}: one PBE state per target: {:?}", logs());
    for (rt, word) in k.frag.pbe_word.iter().enumerate().take(n) {
        assert_ne!(*word, [0, 0], "{formats:x?}: render target {rt}: its PBE words");
    }
    assert_eq!(k.frag.event_pixel_pds_info, tb_info(l.program), "{formats:x?}: {:?}", l.program);
    assert_eq!(f.eot.len(), 1, "{formats:x?}");
    let (pairs, words) = &f.eot[0];
    assert_eq!(*pairs, 4, "{formats:x?}");
    let want: Vec<(u32, u32)> = (0..n).map(|i| (u32::from(l.place[i].source_pos()), i as u32)).collect();
    assert_eq!(emits(words, n), want, "{formats:x?}: (source_pos, mrt_index) per emit: {words:x?}");
    assert!(words[..2 * n].iter().all(|&w| w != 0), "{formats:x?}: every spilled target is stored: {words:x?}");
    assert!(words[2 * n..].iter().all(|&w| w == 0), "{formats:x?}: {words:x?}");
}

/// Three RGBA16F targets (2,2,2): two in the registers, one spill at the
/// last target, `Eot3Tb`: three PBE states, the three-emit tile-buffer
/// program (info 0x73), the third emit read from tile buffer 0.
#[test]
fn three_rgba16f_targets_emit_the_last_from_a_tile_buffer() {
    let _g = rig(4);
    let formats = [GL_RGBA16F; 3];
    let l = layout(&[2, 2, 2]).unwrap();
    assert_eq!(l.program, EotProgram::Eot3Tb);
    assert_eq!((l.output_regs, l.tile_buffers), (4, 1));
    let f = match draw(&formats) {
        Ok(f) => f,
        Err(GL_FRAMEBUFFER_UNSUPPORTED) => {
            eprintln!("(2,2,2) refused with GL_FRAMEBUFFER_UNSUPPORTED (item pvr-budget-fb): no end-of-tile pin");
            return;
        }
        Err(st) => panic!("(2,2,2): status 0x{st:x}: {:?}", logs()),
    };
    assert_layout_emitted(&formats, &f);
    assert_eq!(emits(&f.eot[0].1, 3), [(0, 0), (2, 1), (0, 2)]);
}

/// A colour set past the four 32-bit output registers is refused by the
/// framebuffer (`pvr_output_budget_ok`, item pvr-budget-fb): the status is
/// GL_FRAMEBUFFER_UNSUPPORTED, a draw and a clear raise
/// GL_INVALID_FRAMEBUFFER_OPERATION, and nothing reaches the back end.
///
/// NOTE: a spilled layout (`Eot4Tb`, defect D2 of item mesa-rt4-pvr) is thus
/// not reachable through GL today. When a later item implements spilling and
/// the check admits these lists, these pins turn back into layout checks:
/// `draw(..)` complete, then `assert_layout_emitted` (the rig helpers above
/// stay for that).
fn assert_refused_over_budget(formats: &[GLenum]) {
    assert_eq!(try_fbo(formats), GL_FRAMEBUFFER_UNSUPPORTED, "{formats:x?}: {:?}", logs());
    let fs = {
        let mut fs = String::from("#version 300 es\nprecision mediump float;\n");
        for i in 0..formats.len() {
            fs += &format!("layout(location = {i}) out vec4 o{i};\n");
        }
        fs += "void main() {\n";
        for i in 0..formats.len() {
            fs += &format!("o{i} = vec4({}.0, 0.5, 0.25, 1.0);\n", i % 2);
        }
        fs + "}\n"
    };
    use_program(&fs);
    let (mut draw_err, mut clear_err) = (0, 0);
    let f = frame_of(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glViewport(0, 0, SIZE, SIZE);
            while glGetError() != GL_NO_ERROR {}
        }
        draw_triangle();
        draw_err = error();
        // SAFETY: plain GL calls.
        unsafe {
            while glGetError() != GL_NO_ERROR {}
            glClearColor(C[0], C[1], C[2], C[3]);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        clear_err = error();
    });
    assert_eq!(draw_err, GL_INVALID_FRAMEBUFFER_OPERATION, "{formats:x?}: draw: {:?}", logs());
    assert_eq!(clear_err, GL_INVALID_FRAMEBUFFER_OPERATION, "{formats:x?}: clear: {:?}", logs());
    assert!(f.kicks.is_empty(), "{formats:x?}: no draw reaches the back end");
    assert!(f.eot.is_empty(), "{formats:x?}: no end-of-tile program is generated");
}

/// Four RGBA16F targets (2,2,2,2) would be `Eot4Tb { spilled: 2 }`.
#[test]
fn four_rgba16f_targets_are_unsupported_over_the_register_budget() {
    let _g = rig(4);
    let l = layout(&[2, 2, 2, 2]).unwrap();
    assert_eq!(l.program, EotProgram::Eot4Tb { spilled: 2 });
    assert_eq!(l.program.spilled_mask(), 0b1100);
    assert_refused_over_budget(&[GL_RGBA16F; 4]);
}

/// Three RGBA8 targets and an RGBA16F last (1,1,1,2): `Eot4Tb { spilled: 1 }`.
/// A float-class mix, so drawn since the budget lift
/// (`four_target_mixes_past_the_registers_are_drawn_spilled`); before it,
/// GL_FRAMEBUFFER_UNSUPPORTED like four RGBA16F.
#[test]
fn four_targets_with_one_spill_are_drawn_since_the_budget_lift() {
    let _g = rig(4);
    let formats = [GL_RGBA8, GL_RGBA8, GL_RGBA8, GL_RGBA16F];
    let l = layout(&[1, 1, 1, 2]).unwrap();
    assert_eq!(l.program, EotProgram::Eot4Tb { spilled: 1 });
    let f = draw(&formats).unwrap_or_else(|st| panic!("status 0x{st:x}: {:?}", logs()));
    assert_layout_emitted(&formats, &f);
    assert_eq!(emits(&f.eot[0].1, 4), [(0, 0), (1, 1), (2, 2), (0, 3)]);
}

/// Three spills (4,2,2,2: RGBA32F first, `Eot4Tb { spilled: 3 }`): the
/// framebuffer is refused on this tip (GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT:
/// RGBA32F is not colour-renderable without a float-render extension), so
/// the refusal is pinned and no end-of-tile pin exists; GL_FRAMEBUFFER_
/// UNSUPPORTED (item pvr-budget-fb, if its check answers first) is the other
/// allowed refusal. When the list becomes complete this test fails: replace
/// it by the `eot4_tb2` case's checks with `assert_layout_emitted` (all
/// three spilled emits, info 0x74), ignored while D2 stands.
#[test]
fn three_spills_are_refused_by_the_framebuffer() {
    let _g = rig(4);
    let formats = [GL_RGBA32F, GL_RGBA16F, GL_RGBA16F, GL_RGBA16F];
    let l = layout(&[4, 2, 2, 2]).unwrap();
    assert_eq!(l.program, EotProgram::Eot4Tb { spilled: 3 });
    assert_eq!(l.program.spilled_mask(), 0b1110);
    let st = draw(&formats).err();
    assert!(
        matches!(st, Some(GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT | GL_FRAMEBUFFER_UNSUPPORTED)),
        "(4,2,2,2): {st:x?}: {:?}",
        logs()
    );
}

/* ---- four-target mixes (plan #325 item mrt4-mix-backend) ------------------------------ */

/// Whether `f` is an integer format, and signed.
fn int_kind(f: GLenum) -> Option<bool> {
    match f {
        GL_R8I | GL_R16I | GL_R32I | GL_RG8I | GL_RG16I | GL_RG32I | GL_RGBA8I | GL_RGBA16I | GL_RGBA32I => Some(true),
        GL_R8UI | GL_R16UI | GL_R32UI | GL_RG8UI | GL_RG16UI | GL_RG32UI | GL_RGBA8UI | GL_RGBA16UI | GL_RGBA32UI
        | GL_RGB10_A2UI => Some(false),
        _ => None,
    }
}

/// A fragment shader writing each target `formats[i]` from location `i`
/// with the output type its format takes.
fn typed_fs(formats: &[GLenum]) -> String {
    let ty = |f: GLenum| match int_kind(f) {
        Some(true) => "ivec4",
        Some(false) => "uvec4",
        None => "vec4",
    };
    let mut fs = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    for (i, &f) in formats.iter().enumerate() {
        fs += &format!("layout(location = {i}) out highp {} o{i};\n", ty(f));
    }
    fs += "void main() {\n";
    for (i, &f) in formats.iter().enumerate() {
        let t = ty(f);
        fs += &format!("o{i} = {t}({});\n", if t == "vec4" { "0.0, 0.5, 0.25, 1.0" } else { "1, 2, 3, 4" });
    }
    fs + "}\n"
}

/// dEQP-GLES3 `fragment_out.random.24` and `.94`: four one-register
/// targets, integer ones beside a float one, within the pixel's four
/// output registers. Before the four-slot key (item mrt4-key) the draw was
/// refused as "past the three draw buffers a mixed key carries"
/// (GL_INVALID_OPERATION). Now it is drawn under the key's program: one
/// kick of four PBE states, attachment i from output register i, through
/// the plain four-target end-of-tile program (no tile buffer).
#[test]
fn four_target_mixes_within_the_registers_are_drawn() {
    let _g = rig(4);
    for (name, formats) in
        [("random.24", [GL_RGBA4, GL_R8UI, GL_RG16I, GL_RG16UI]), ("random.94", [GL_RGBA8, GL_R32I, GL_R8I, GL_RGBA8])]
    {
        assert_eq!(layout(&[1, 1, 1, 1]).map(|l| l.program), Ok(EotProgram::Plain { targets: 4 }));
        assert_eq!(try_fbo(&formats), GL_FRAMEBUFFER_COMPLETE, "{name}: {:?}", logs());
        use_program(&typed_fs(&formats));
        with_platform(|p| p.log.clear());
        let f = frame_of(|| {
            // SAFETY: plain GL call.
            unsafe { glViewport(0, 0, SIZE, SIZE) };
            draw_triangle();
            assert_eq!(error(), GL_NO_ERROR, "{name}: {:?}", logs());
        });
        assert!(!logs().iter().any(|l| l.contains("refused") || l.contains("not emitted")), "{name}: {:?}", logs());
        assert_eq!(f.kicks.len(), 1, "{name}: {:?}", logs());
        let k = &f.kicks[0];
        assert_eq!(k.frag.num_rt, 4, "{name}: one PBE state per target");
        for (rt, word) in k.frag.pbe_word.iter().enumerate().take(4) {
            assert_ne!(*word, [0, 0], "{name}: render target {rt}: its PBE words");
        }
        assert_eq!(k.frag.event_pixel_pds_info, 0x64, "{name}: the plain four-target end-of-tile program");
        assert_eq!(f.eot.len(), 1, "{name}");
        assert_eq!(emits(&f.eot[0].1, 4), [(0, 0), (1, 1), (2, 2), (3, 3)], "{name}: (source_pos, mrt_index)");
    }
}

/// Four-target mixes past the registers (the budget lift, plan #325 item
/// mrt4-budget-lift, inv-mrt4-budget step 4): dEQP `fragment_out.random.21`
/// (RG8I, RG32I, RG16I, RG16I, `eot4_tb2`), a float-class mix (RGBA16F,
/// RGBA16F, RGBA8, RGBA8, `eot4_tb2`), `random.41`'s RG8UI, RGBA8UI,
/// RGBA16I, R32I (`eot4_tb`), three RGBA8 and an RGBA16F (`eot4_tb`), and
/// four 128-bit integer targets of two layouts (RGBA32UI, RGBA32I,
/// RGBA32UI, RGBA32I: `eot4_tb3`, one target in the registers and three in
/// tile buffers). Each framebuffer is complete, and a draw is one kick of
/// four PBE states through the four-target tile-buffer program: the targets
/// that fit at their registers, every spilled one from dword 0 of its tile
/// buffer (`mrt_layout::layout`), and the fragment program is the mixed
/// key's, storing as many tile buffers as the layout spills.
#[test]
fn four_target_mixes_past_the_registers_are_drawn_spilled() {
    let _g = rig(4);
    for (formats, program) in [
        ([GL_RG8I, GL_RG32I, GL_RG16I, GL_RG16I], EotProgram::Eot4Tb { spilled: 2 }),
        ([GL_RGBA16F, GL_RGBA16F, GL_RGBA8, GL_RGBA8], EotProgram::Eot4Tb { spilled: 2 }),
        ([GL_RG8UI, GL_RGBA8UI, GL_RGBA16I, GL_R32I], EotProgram::Eot4Tb { spilled: 1 }),
        ([GL_RGBA8, GL_RGBA8, GL_RGBA8, GL_RGBA16F], EotProgram::Eot4Tb { spilled: 1 }),
        ([GL_RGBA32UI, GL_RGBA32I, GL_RGBA32UI, GL_RGBA32I], EotProgram::Eot4Tb { spilled: 3 }),
    ] {
        let d: Vec<u8> = formats.iter().map(|&f| dwords(f)).collect();
        assert_eq!(layout(&d).map(|l| l.program), Ok(program), "{formats:x?}");
        let f = draw_typed(&formats).unwrap_or_else(|st| panic!("{formats:x?}: status 0x{st:x}: {:?}", logs()));
        assert!(
            !logs().iter().any(|l| l.contains("refused") || l.contains("not emitted")),
            "{formats:x?}: {:?}",
            logs()
        );
        assert_layout_emitted(&formats, &f);
    }
}

/// A clear of a four-target mix that spills (RGBA16F, RGBA16F, RGBA8, RGBA8:
/// attachments 2 and 3 in tile buffers) is refused by name
/// (`REFUSE_SPILLED_CLEAR`) when it names a spilled attachment: glClear of
/// every draw buffer, or glClearBufferfv of draw buffer 3. The pending clear
/// is not recorded (GL_INVALID_OPERATION when it is flushed) and nothing is
/// kicked for it. A glClearBufferfv of draw buffer 0, which sits in the
/// registers, is drawn.
#[test]
fn a_clear_of_a_spilled_target_is_refused_by_name() {
    use yakogl::pvr::target_keys::REFUSE_SPILLED_CLEAR;
    let _g = rig(4);
    let formats = [GL_RGBA16F, GL_RGBA16F, GL_RGBA8, GL_RGBA8];
    assert_eq!(try_fbo(&formats), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
    let refused = |f: &dyn Fn()| {
        with_platform(|p| p.log.clear());
        let mut err = GL_NO_ERROR;
        let fr = frame_of(|| {
            f();
            /* a clear is pending until the next draw or the flush, which
             * records it (and raises its error) */
            // SAFETY: plain GL call.
            unsafe { glFinish() };
            err = error();
        });
        (err, fr.kicks.len(), logs().iter().any(|l| l.contains(REFUSE_SPILLED_CLEAR)))
    };
    // SAFETY: plain GL calls.
    let (err, kicks, named) = refused(&|| unsafe {
        glClearColor(C[0], C[1], C[2], C[3]);
        glClear(GL_COLOR_BUFFER_BIT);
    });
    assert_eq!(err, GL_INVALID_OPERATION, "glClear of every draw buffer: {:?}", logs());
    assert_eq!(kicks, 0, "glClear: nothing kicked");
    assert!(named, "glClear: {:?}", logs());
    // SAFETY: plain GL calls; four floats.
    let (err, kicks, named) = refused(&|| unsafe { yakogl::gl::es3::glClearBufferfv(GL_COLOR, 3, C.as_ptr()) });
    assert_eq!(err, GL_INVALID_OPERATION, "glClearBufferfv(3): {:?}", logs());
    assert_eq!(kicks, 0, "glClearBufferfv(3): nothing kicked");
    /* the refusal line is logged once (`glog_once!`): the clear's own
     * failure (-95, ENOTSUP) is logged each time */
    let _ = named;
    assert!(
        logs().iter().any(|l| l.contains("pending clear was not recorded (-95)")),
        "glClearBufferfv(3): {:?}",
        logs()
    );
    // SAFETY: plain GL calls; four floats.
    let (err, kicks, named) = refused(&|| unsafe { yakogl::gl::es3::glClearBufferfv(GL_COLOR, 0, C.as_ptr()) });
    assert_eq!(err, GL_NO_ERROR, "glClearBufferfv(0): {:?}", logs());
    assert_eq!(kicks, 1, "glClearBufferfv(0) is drawn");
    assert!(!named, "glClearBufferfv(0): {:?}", logs());
}

/// What a four-output draw into `formats` with the output type each format
/// takes ([`typed_fs`]) handed the hardware, or the framebuffer status when
/// the list is refused.
fn draw_typed(formats: &[GLenum]) -> Result<Frame, GLenum> {
    let st = try_fbo(formats);
    if st != GL_FRAMEBUFFER_COMPLETE {
        return Err(st);
    }
    use_program(&typed_fs(formats));
    with_platform(|p| p.log.clear());
    Ok(frame_of(|| {
        // SAFETY: plain GL call.
        unsafe { glViewport(0, 0, SIZE, SIZE) };
        draw_triangle();
    }))
}
