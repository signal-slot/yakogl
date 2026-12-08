// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3 `fbo.invalidate.{sub,whole}.unbind_blit_msaa_{color,stencil}`
//! on the PowerVR (BXS-4-64, AM62P), through the GL API over the REAL
//! PowerVR host back end (plan #400, item fbo-inval-msaa;
//! docs/es3/fbo-fix-designs.md section 7).
//!
//! The case (VK-GL-CTS es3fFboInvalidateTests.cpp, InvalidateFboUnbindBlitCase,
//! from memory: the source was not on this machine) renders into a 4x FBO
//! with an RGBA8 colour and a DEPTH24_STENCIL8 renderbuffer at the depth and
//! stencil points, with the depth test on and stencil REPLACE 1. It
//! invalidates the named attachment (`whole`: glInvalidateFramebuffer,
//! `sub`: glInvalidateSubFramebuffer), binds framebuffer 0 as the draw
//! framebuffer and blits from the FBO **the buffers it did not
//! invalidate**: `msaa_color` blits depth and stencil, `msaa_stencil` colour
//! and depth. Then it draws into the window, tested against what was blitted.
//!
//! The design (section 7) suspected the GL core's refusal of a depth/stencil
//! blit into a plane the back end holds no buffer for, and named the change
//! "fbo-msaablit's, extended to the window as the destination". What this
//! file finds at the tip, on the host:
//! * fbo-msaablit's change (976310792, src/pvr/ds_stage.rs) already covers
//!   the window: a blit into a window plane no buffer holds is staged, one
//!   into a held window buffer is written in place, and the next window
//!   draw loads it. No src/pvr change is needed for that arm; the tests
//!   below pin it for both window states, both invalidate forms and the
//!   four 4x cases ([`the_preserved_buffers_reach_the_window`],
//!   [`the_next_window_draw_loads_the_blitted_planes`]).
//! * One host defect is left, outside src/pvr: a WHOLE invalidate of one
//!   plane of the D24S8 renderbuffer drops the other plane too
//!   ([`today_a_whole_invalidate_of_one_plane_drops_the_other`]), so
//!   `whole.unbind_blit_msaa_stencil` copies no depth. The change is in
//!   src/gl/framebuffer.rs `multisample_contents_gone`: name an object to
//!   `backend::attachment_gone` only when every point it is attached at was
//!   invalidated (the backend entry carries no plane). Its expected
//!   behaviour is [`a_whole_invalidate_of_one_plane_keeps_the_other`],
//!   ignored until that change lands.
//! * `sub.*` and `whole.unbind_blit_msaa_color` pass here. What the board
//!   still gets wrong for them is BOARD-UNVERIFIED: the depth these cases
//!   blit varies per pixel (stencil and colour do not), and the 4x depth is
//!   read as sample 0 of each pixel (`ds_sample0`: word `(y * aw + x) * 4`,
//!   a pixel's 4 samples side by side, the layout measured on the AM62P by
//!   plan #337 item probe-msaa-ds; tests/pvr_msaa_ds_layout.rs).
//!
//! HOST-ONLY: the GPU is a stand-in that paints memory; no board was used.
//! The rig is the one of tests/pvr_msaa_ds_blit.rs. The PowerVR table is
//! copied with `max_samples` 4, as the `msaa-fbo` feature sets it, so the
//! file runs without that feature:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_invalidate_unbind_blit_msaa
//! ```
//!
//! Not built with `report-es2`.
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(
    feature = "host-test",
    feature = "gpu-powervr",
    feature = "shaderc-online",
    not(feature = "no-shader-table"),
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
/* the stand-ins take the C generators' parameter lists as they are */
#![allow(clippy::too_many_arguments)]
/* the rig is the one of tests/pvr_msaa_ds_blit.rs; this file uses part of it */
#![allow(dead_code)]

use core::ffi::{c_char, c_void, CStr};

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::backend::YakoglBackend;
use yakogl::gl::consts::*;
use yakogl::gl::context;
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
    /// Per kick: its CR_ISP_ZLSCTL and the words of its depth/stencil buffer
    /// as the kick found them (before the "GPU" stores), from its base to
    /// the allocation's end.
    loads: Vec<(u64, Vec<u32>)>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The ZLS tile (`ZLS_TILE` in src/pvr/backend.rs): a depth/stencil
/// buffer's rows are its width aligned to it, 4 words a pixel at 4x.
const ZLS_TILE: u32 = 32;

/// The D24S8 word the "GPU" stores at (X, Y) of a depth/stencil buffer, in
/// the buffer's own coordinates (at 4x X is 4 * x + sample, a pixel's
/// samples side by side as the BXS-4-64 stores them): a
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
/// its depth/stencil buffer, rows the target's ZLS-aligned width (4 words a
/// pixel at 4x, its samples side by side) apart; a 4x kick writes `paint`
/// over the surface of its first emit, as the PBE's `downscale` store
/// resolves into it.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<PvrRenderKick>() {
        return -22;
    }
    // SAFETY: a PvrRenderKick (the length says so).
    let k = unsafe { *(kick as *const PvrRenderKick) };
    with_platform(|p| {
        p.fence += 1;
        p.kicks.push(k);
        /* 4x: a pixel's 4 samples are 4 words side by side (the board's
         * layout, plan #337 probe-msaa-ds), so word X of a row is sample
         * X % 4 of pixel X / 4 */
        let scale = if k.samples == 4 { 4 } else { 1 };
        let row = (k.width.div_ceil(ZLS_TILE) * ZLS_TILE * scale) as usize;
        let zs = k.frag.isp_zload_store_base;
        let found = p.allocs.range(..=zs).next_back().filter(|_| zs != 0).map(|(&base, a)| {
            let off = (zs - base) as usize;
            let first = (a.mem.as_ptr() as *const u8).wrapping_add(off) as *const u32;
            // SAFETY: the words from `zs` to the allocation's end.
            unsafe { core::slice::from_raw_parts(first, a.size.saturating_sub(off) / 4) }.to_vec()
        });
        p.loads.push((k.frag.isp_zlsctl, found.unwrap_or_default()));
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
const CANVAS: (i32, i32) = (48, 40);

/// The REAL PowerVR table, with `max_samples` 4 as the `msaa-fbo` feature
/// makes it (src/pvr/backend.rs): every entry point is the back end's own,
/// so this file runs with or without that feature.
fn backend_ms4() -> &'static YakoglBackend {
    // SAFETY: a bitwise copy of a static table of function pointers and
    // plain values (no Drop); the original stays as it is.
    let mut t = unsafe { core::ptr::read(&yakogl_backend_pvr) };
    t.max_samples = 4;
    Box::leak(Box::new(t))
}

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
            yakogl::backend::g_backend = backend_ms4();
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
        p.loads.clear();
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

/// The FBO's size, and the rectangle dEQP blits (inside the window).
const W: i32 = 32;
const H: i32 = 32;

/// A 24-bit depth word's denominator (`n / 16777215`).
const MAXD: f32 = 16_777_215.0;

/// The packed RGBA8 colour the "GPU" resolves a 4x kick into.
const PAINT: u32 = 0xff20_40c0;

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/// A `W` x `H` renderbuffer of `format` with `samples` requested.
fn renderbuffer(format: GLenum, samples: i32) -> GLuint {
    let mut rb = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, W, H);
    }
    assert_eq!(err(), GL_NO_ERROR, "{samples} samples of {format:#x}: {:?}", logs());
    rb
}

fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one GLint; plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    v
}

/// The id the back end keeps the window's depth and stencil under
/// (`blit.rs::window_ds_id`: the surface's page).
fn window_ds_id() -> u32 {
    let c = context::current().expect("a current context");
    0x8000_0000 | (c.default_surface.gpu >> 12) as u32
}

/// The window's depth (as 24-bit words) and stencil through the back end's
/// resolves, over the whole window, with their return codes.
fn window_planes() -> ((i32, Vec<u32>), (i32, Vec<u8>)) {
    let (w, h) = (CANVAS.0 as u32, CANVAS.1 as u32);
    let id = window_ds_id();
    let mut depth = vec![-1.0f32; (w * h) as usize];
    let mut stencil = vec![0xeeu8; (w * h) as usize];
    // SAFETY: `h` rows of `w` floats and of `w` bytes.
    let (rd, rs) = unsafe {
        (
            pvr_backend_depth_resolve(id, depth.as_mut_ptr(), w, h, w),
            pvr_backend_stencil_resolve(id, stencil.as_mut_ptr(), w, h, w),
        )
    };
    ((rd, depth.iter().map(|d| (d * MAXD).round() as u32).collect()), (rs, stencil))
}

/// Where GL pixel (x, y) of the window is in [`window_planes`]' rows: the
/// window's planes are kept top-down (`GlContext::default_y_up` false).
fn window_at(x: u32, y: u32) -> usize {
    (CANVAS.1 as u32 - 1 - y) as usize * CANVAS.0 as usize + x as usize
}

/// The window's colour in the blitted rectangle, by glReadPixels.
fn window_colour() -> Vec<u32> {
    let mut px = vec![0u32; (W * H) as usize];
    // SAFETY: room for W x H RGBA8 pixels; plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels: {:?}", logs());
    px
}

/// Sample 0 of pixel (x, y) of the 4x source as the fake GPU stored it: the
/// first of the pixel's 4 words, X = 4x of its row.
fn sample0(x: u32, y: u32) -> u32 {
    ds_word(4 * x, y)
}

/// CR_ISP_ZLSCTL with only `zloaden` or `sloaden` set, by Mesa's packer.
fn zlsctl_load(depth: bool) -> u64 {
    use yakogl::pvr::csbgen as csb;
    let v = csb::ROGUE_CR_ISP_ZLSCTL { zloaden: depth, sloaden: !depth, ..Default::default() };
    let mut dw = [0u32; 2];
    // SAFETY: the packer reads one initialised structure and writes its two dwords.
    unsafe { csb::ROGUE_CR_ISP_ZLSCTL_pack(dw.as_mut_ptr().cast(), &v) };
    u64::from(dw[0]) | u64::from(dw[1]) << 32
}

/* ---- the cases -------------------------------------------------------------- */

/// How the case invalidates: dEQP's `whole` (glInvalidateFramebuffer) or
/// `sub` (glInvalidateSubFramebuffer of part of the FBO).
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Whole,
    Sub,
}

/// What the window's depth/stencil holds before the case: no buffer
/// (`Unheld`: dropped through the back end, as a new surface's), or a buffer a
/// window kick stored (`Held`: the fake GPU's `ds_word` pattern, unlike
/// [`sample0`] everywhere but (0, 0)).
#[derive(Clone, Copy, Debug)]
enum Window {
    Unheld,
    Held,
}

/// One case of InvalidateFboUnbindBlitCase at 4 samples: its name, the
/// attachments it invalidates and the buffers it then blits (the ones it
/// did not invalidate). `msaa_color` and `msaa_stencil` are the AM62P fails;
/// `msaa_depth` and `msaa_depth_stencil` passed on the board and are kept as
/// controls.
const CASES: [(&str, &[GLenum], GLbitfield); 4] = [
    ("msaa_color", &[GL_COLOR_ATTACHMENT0], GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT),
    ("msaa_stencil", &[GL_STENCIL_ATTACHMENT], GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT),
    ("msaa_depth", &[GL_DEPTH_ATTACHMENT], GL_COLOR_BUFFER_BIT | GL_STENCIL_BUFFER_BIT),
    ("msaa_depth_stencil", &[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT], GL_COLOR_BUFFER_BIT),
];

/// The cases a whole invalidate gets wrong today: it names one plane of the
/// D24S8 renderbuffer, and the other plane goes with it
/// ([`today_a_whole_invalidate_of_one_plane_drops_the_other`]).
fn drops_the_other_plane(how: How, name: &str) -> bool {
    how == How::Whole && matches!(name, "msaa_stencil" | "msaa_depth")
}

/// Every (how, window, case) this file runs, less [`drops_the_other_plane`]'s.
fn kept_cases() -> Vec<(How, Window, &'static str, &'static [GLenum], GLbitfield)> {
    let mut v = Vec::new();
    for how in [How::Whole, How::Sub] {
        for window in [Window::Unheld, Window::Held] {
            for (name, invalidate, mask) in CASES {
                if !drops_the_other_plane(how, name) {
                    v.push((how, window, name, invalidate, mask));
                }
            }
        }
    }
    v
}

/// Put the window's depth/stencil into `window`'s state.
fn prepare_window(window: Window) {
    pvr_backend_attachment_gone(window_ds_id());
    if let Window::Held = window {
        // SAFETY: plain GL calls; `PROGRAM` is set once in `rig`.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glViewport(0, 0, CANVAS.0, CANVAS.1);
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_ALWAYS);
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, 0x40, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
            draw_tri(PROGRAM);
            glDepthFunc(GL_LESS);
            glDisable(GL_STENCIL_TEST);
            glDisable(GL_DEPTH_TEST);
            glFinish();
        }
        let ((rd, d), (rs, _)) = window_planes();
        assert_eq!((rd, rs), (0, 0), "the window's kick stored its planes: {:?}", logs());
        assert_ne!(d[window_at(1, 0)], sample0(1, 0) & 0xff_ffff, "the held window differs from the source");
    } else {
        let ((rd, _), (rs, _)) = window_planes();
        assert_eq!((rd, rs), (1, 1), "the window holds no depth/stencil");
    }
}

/// dEQP's render() up to and including its blit: a 4x RGBA8 + DEPTH24_STENCIL8
/// framebuffer object cleared and drawn into with depth test and stencil
/// replace, the named attachments invalidated, framebuffer 0 bound as the
/// draw framebuffer and the preserved buffers blitted into the window; then
/// framebuffer 0 bound for reading too. The blit's GL error, and the
/// names to release.
fn draw_invalidate_unbind_blit(how: How, invalidate: &[GLenum], mask: GLbitfield) -> (GLenum, GLuint, [GLuint; 2]) {
    let (c, ds) = (renderbuffer(GL_RGBA8, 4), renderbuffer(GL_DEPTH24_STENCIL8, 4));
    assert_eq!((rb_samples(c), rb_samples(ds)), (4, 4), "4x storage");
    let mut fb = 0;
    with_platform(|p| p.paint = PAINT);
    // SAFETY: room for one name; plain GL calls; `PROGRAM` is set in `rig`.
    let e = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, c);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        glViewport(0, 0, W, H);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
        draw_tri(PROGRAM);
        match how {
            How::Whole => glInvalidateFramebuffer(GL_FRAMEBUFFER, invalidate.len() as i32, invalidate.as_ptr()),
            How::Sub => {
                glInvalidateSubFramebuffer(GL_FRAMEBUFFER, invalidate.len() as i32, invalidate.as_ptr(), 4, 4, 16, 16)
            }
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "invalidate: {:?}", logs());
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
        glBlitFramebuffer(0, 0, W, H, 0, 0, W, H, mask, GL_NEAREST);
        let e = glGetError();
        glBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
        glDisable(GL_STENCIL_TEST);
        glDisable(GL_DEPTH_TEST);
        glFinish();
        e
    };
    (e, fb, [c, ds])
}

fn release(fb: GLuint, rbs: [GLuint; 2]) {
    // SAFETY: names these tests made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(2, rbs.as_ptr());
    }
}

/// Check the window after a blit of `mask`: inside the rectangle the 4x
/// colour's resolve and sample 0 of each pixel's depth and stencil; outside
/// it, for a window that held nothing, depth 1.0 and stencil 0.
fn check_window(tag: &str, window: Window, mask: GLbitfield) {
    let ((rd, d), (rs, s)) = window_planes();
    let (depth, stencil) = (mask & GL_DEPTH_BUFFER_BIT != 0, mask & GL_STENCIL_BUFFER_BIT != 0);
    if depth {
        assert_eq!(rd, 0, "{tag}: window depth resolve: {:?}", logs());
    }
    if stencil {
        assert_eq!(rs, 0, "{tag}: window stencil resolve: {:?}", logs());
    }
    let colour = (mask & GL_COLOR_BUFFER_BIT != 0).then(window_colour);
    for y in 0..CANVAS.1 as u32 {
        for x in 0..CANVAS.0 as u32 {
            let (i, inside) = (window_at(x, y), x < W as u32 && y < H as u32);
            let (want_d, want_s) = match (inside, window) {
                (true, _) => (sample0(x, y) & 0xff_ffff, sample0(x, y) >> 24),
                (false, Window::Unheld) => (0xff_ffff, 0),
                (false, Window::Held) => continue,
            };
            if depth && rd == 0 {
                assert_eq!(d[i], want_d, "{tag}: window depth at ({x}, {y})");
            }
            if stencil && rs == 0 {
                assert_eq!(u32::from(s[i]), want_s, "{tag}: window stencil at ({x}, {y})");
            }
            if let (Some(px), true) = (&colour, inside) {
                assert_eq!(px[(y * W as u32 + x) as usize], PAINT, "{tag}: window colour at ({x}, {y})");
            }
        }
    }
}

/// The blit of the preserved buffers is accepted, and the window then holds
/// them, whether it held a buffer before or not.
#[test]
fn the_preserved_buffers_reach_the_window() {
    for (how, window, name, invalidate, mask) in kept_cases() {
        let _g = rig();
        prepare_window(window);
        let (e, fb, rbs) = draw_invalidate_unbind_blit(how, invalidate, mask);
        let tag = format!("{how:?} {name}, window {window:?}");
        assert_eq!(e, GL_NO_ERROR, "{tag}: the blit: {:?}", logs());
        check_window(&tag, window, mask);
        release(fb, rbs);
    }
}

/// dEQP's next step: a draw into the window tested against the planes the
/// blit wrote (stencil EQUAL 1 where stencil was kept, the depth test where
/// depth was). Its kick loads the blitted planes (zloaden / sloaden), and the
/// buffer it loads holds sample 0 of each pixel inside the rectangle, in the
/// window's top-down rows.
#[test]
fn the_next_window_draw_loads_the_blitted_planes() {
    for (how, window, name, invalidate, mask) in kept_cases() {
        let (depth, stencil) = (mask & GL_DEPTH_BUFFER_BIT != 0, mask & GL_STENCIL_BUFFER_BIT != 0);
        if !depth && !stencil {
            continue;
        }
        let _g = rig();
        prepare_window(window);
        let (e, fb, rbs) = draw_invalidate_unbind_blit(how, invalidate, mask);
        let tag = format!("{how:?} {name}, window {window:?}");
        assert_eq!(e, GL_NO_ERROR, "{tag}: the blit: {:?}", logs());
        with_platform(|p| p.loads.clear());
        // SAFETY: plain GL calls; `PROGRAM` is set once in `rig`.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glViewport(0, 0, CANVAS.0, CANVAS.1);
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(if depth { GL_LESS } else { GL_ALWAYS });
            glDepthMask(0);
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(if stencil { GL_EQUAL } else { GL_ALWAYS }, 1, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
            draw_tri(PROGRAM);
            glFinish();
            glDepthMask(1);
            glDepthFunc(GL_LESS);
            glDisable(GL_STENCIL_TEST);
            glDisable(GL_DEPTH_TEST);
        }
        let loads = with_platform(|p| p.loads.clone());
        assert_eq!(loads.len(), 1, "{tag}: one kick");
        let (zlsctl, words) = &loads[0];
        if depth {
            assert_ne!(zlsctl & zlsctl_load(true), 0, "{tag}: zloaden");
        }
        if stencil {
            assert_ne!(zlsctl & zlsctl_load(false), 0, "{tag}: sloaden");
        }
        let row = (CANVAS.0 as u32).div_ceil(ZLS_TILE) as usize * ZLS_TILE as usize;
        let m = (if depth { 0x00ff_ffff } else { 0 }) | if stencil { 0xff00_0000u32 } else { 0 };
        for y in 0..H as u32 {
            for x in 0..W as u32 {
                let got = words[(CANVAS.1 as usize - 1 - y as usize) * row + x as usize];
                assert_eq!(got & m, sample0(x, y) & m, "{tag}: loaded at ({x}, {y})");
            }
        }
        release(fb, rbs);
    }
}

/// The 4x renderbuffer's own planes after each invalidate, through the
/// back end's resolves: (depth rc, depth (0, 0), stencil rc).
fn source_planes_after(how: How, invalidate: &[GLenum]) -> (i32, u32, i32) {
    let (c, ds) = (renderbuffer(GL_RGBA8, 4), renderbuffer(GL_DEPTH24_STENCIL8, 4));
    let id = {
        let cx = context::current().expect("a current context");
        let slot = yakogl::gl::names::slot_of(cx, yakogl::gl::names::Kind::Renderbuffer, ds).expect("a name");
        context::ds_object_id(cx.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
    };
    let mut fb = 0;
    let mut d = vec![-1.0f32; (W * H) as usize];
    let mut s = vec![0u8; (W * H) as usize];
    // SAFETY: room for one name, W x H floats and bytes; plain GL calls.
    let (rd, rs) = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, c);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
        glViewport(0, 0, W, H);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        draw_tri(PROGRAM);
        glDisable(GL_DEPTH_TEST);
        match how {
            How::Whole => glInvalidateFramebuffer(GL_FRAMEBUFFER, invalidate.len() as i32, invalidate.as_ptr()),
            How::Sub => {
                glInvalidateSubFramebuffer(GL_FRAMEBUFFER, invalidate.len() as i32, invalidate.as_ptr(), 0, 0, W, H)
            }
        }
        glFinish();
        (
            pvr_backend_depth_resolve(id, d.as_mut_ptr(), W as u32, H as u32, W as u32),
            pvr_backend_stencil_resolve(id, s.as_mut_ptr(), W as u32, H as u32, W as u32),
        )
    };
    release(fb, [c, ds]);
    (rd, (d[0] * MAXD).round() as u32, rs)
}

/// TODAY (a pin of a defect outside src/pvr): a whole invalidate of the
/// stencil attachment alone of a 4x DEPTH24_STENCIL8 renderbuffer attached
/// at both points also drops its depth, and one of the depth attachment its
/// stencil. src/gl/framebuffer.rs `multisample_contents_gone` names the
/// renderbuffer to `backend::attachment_gone`, which carries no plane, and
/// `pvr_backend_attachment_gone` frees both planes of that id. The blit
/// then reads "nothing held" (1) for the kept plane and copies nothing, with
/// no GL error: dEQP `whole.unbind_blit_msaa_stencil` loses the depth it
/// blits (and `whole.unbind_blit_msaa_depth` the stencil, which passed on
/// the board only because the case before it left stencil 1 in the window).
/// The sub-rectangle form and a colour invalidate keep both planes.
#[test]
fn today_a_whole_invalidate_of_one_plane_drops_the_other() {
    for (att, what) in [(GL_STENCIL_ATTACHMENT, "stencil only"), (GL_DEPTH_ATTACHMENT, "depth only")] {
        let _g = rig();
        assert_eq!(source_planes_after(How::Whole, &[att]), (1, 0, 1), "{what}: both gone");
    }
    let _g = rig();
    for (how, att) in
        [(How::Sub, GL_STENCIL_ATTACHMENT), (How::Sub, GL_DEPTH_ATTACHMENT), (How::Whole, GL_COLOR_ATTACHMENT0)]
    {
        let (rd, d0, rs) = source_planes_after(how, &[att]);
        assert_eq!((rd, rs), (0, 0), "{how:?} {att:#x}: both kept");
        assert_eq!(d0, sample0(0, 0) & 0xff_ffff, "{how:?} {att:#x}: depth kept");
    }
}

/// EXPECTED, ignored until the src/gl change named in
/// [`today_a_whole_invalidate_of_one_plane_drops_the_other`] lands: the two
/// whole cases keep the plane they did not name and blit it into the window.
#[test]
#[ignore = "needs src/gl multisample_contents_gone to keep a plane that was not named"]
fn a_whole_invalidate_of_one_plane_keeps_the_other() {
    for window in [Window::Unheld, Window::Held] {
        for (name, invalidate, mask) in CASES.into_iter().filter(|c| drops_the_other_plane(How::Whole, c.0)) {
            let _g = rig();
            prepare_window(window);
            let (e, fb, rbs) = draw_invalidate_unbind_blit(How::Whole, invalidate, mask);
            let tag = format!("Whole {name}, window {window:?}");
            assert_eq!(e, GL_NO_ERROR, "{tag}: the blit: {:?}", logs());
            check_window(&tag, window, mask);
            release(fb, rbs);
        }
    }
}
