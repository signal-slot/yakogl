// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
//! PowerVR: the colour-attachment lists past the pixel's four output
//! registers that OpenGL ES 3.0 requires are complete and drawn, their last
//! targets through tile buffers (plan #388 item fix-output-budget, issue
//! #313; the AM62P dEQP-GLES3 family `pvr-output-budget`, 22
//! `fragment_out.random` cases that ended "Framebuffer not supported" at
//! ab961f4e). HOST-ONLY: nothing here ran on a board.
//!
//! What ES 3.0 requires: framebuffer objects of up to MAX_COLOR_ATTACHMENTS
//! colour attachments, each of any required colour-renderable format (ES
//! 3.0.6 section 4.4.4, "Required Framebuffer Formats"; the formats are
//! table 3.13's, section 3.8.3), with MAX_COLOR_ATTACHMENTS and
//! MAX_DRAW_BUFFERS at least 4 (table 6.33), and any draw buffer of the
//! list may be NONE (section 4.2.1). GL_FRAMEBUFFER_UNSUPPORTED (section
//! 4.4.4.2) is left for combinations outside that.
//!
//! Three parts:
//!
//! - The family. Its 22 lists are the four-attachment seeds of
//!   `fragment_out.random` without a GL_EXT_color_buffer_float format, less
//!   the four that fit the registers or were refused for their key (24, 67,
//!   94, 96: tests/pvr_multi_key_mix4.rs). a86d744bb (plan #325 item
//!   mrt4-budget-lift, 2026-12-05) made them complete; here each is drawn
//!   through the GL core with dEQP's own program (status, no GL error, one
//!   kick of four render targets, no refusal line), and its pixels are
//!   checked on the byte model.
//! - The lists this item lifts: a mix, or several attachments of one
//!   integer layout, around a GL_NONE draw buffer. They were
//!   GL_FRAMEBUFFER_UNSUPPORTED with four slots and refused at the draw with
//!   three (`REFUSE_GL_NONE`). `pvr::target_keys::slot_target_keys` now
//!   lists the slot as one output register that is stored nowhere, so the
//!   list has a mixed key, the targets past the registers spill as a dense
//!   list's do, and the end-of-tile program is the one of the attachments
//!   that are emitted. Status, draw, kick, end-of-tile program and PBE
//!   source positions through the GL core; pixels on the byte model.
//! - What stays GL_FRAMEBUFFER_UNSUPPORTED: four attachments of one float
//!   class (RGBA16F is colour-renderable by GL_EXT_color_buffer_half_float,
//!   not by ES 3.0), and -- still, though ES 3.0 requires them -- a list
//!   past the registers whose draw buffer 0 is NONE or whose NONE slot the
//!   layout would spill.
//!
//! The pixels: the fragment program the online compiler builds for the
//! list's key runs at pixels of a tile on the host byte model
//! (tests/usc_exec), then the captured end-of-tile program of the emitted
//! attachments (driver/src/pvr_usc_eot_blob.h, patched as `eot_tb_upload`
//! patches it) runs over the tile, as tests/pvr_fragout_f16_spill.rs runs
//! them; what each emit's pixel outputs hold at the attachment's PBE source
//! position is compared with the values the shader wrote, packed for the
//! attachment's format by this file's own rule (`fields`). The model's tile
//! layout stands in for the hardware's (see that file); what the PBE makes
//! of the dwords is the board's.
//!
//! The case generator is ported from VK-GL-CTS commit
//! 93bca01861b0e3ef3c387027a9791e6d065f900c (tools/cts/deps.toml's),
//! modules/gles3/functional/es3fFragmentOutputTests.cpp `createRandomCase`
//! and `createProgram`, as tests/es3_fragout_random_v3d.rs ports it. Those
//! sources are Copyright 2014 The Android Open Source Project, under the
//! Apache License 2.0, as this file is.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_output_budget
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online every-declared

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
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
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
use yakogl::pvr::mrt_layout::program_for;
use yakogl::pvr::target_keys::{slot_target_keys, spilled_slots_drawn, GAP_SLOT_KEY, REFUSE_GL_NONE};
use yakogl::shaderc::online::powervr::chain::{compile_fragment_targets, mixed_key_targets, TargetPack};
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{SHC_RT_F16, SHC_RT_F16X4, SHC_RT_F32, SHC_RT_RGBA8, SHC_RT_SRGB};
use yakogl::target_key::*;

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
/// The DOUTU and the PBE STATE word pairs of each end-of-tile program built.
static EMITS: Mutex<Vec<(u64, Vec<u32>)>> = Mutex::new(Vec::new());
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

/// The driver's static objects as this platform answers them: a distinct
/// DOUTU per end-of-tile program slot, so the program a frame took shows.
fn render_static() -> PvrRenderStatic {
    PvrRenderStatic {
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
    }
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    if what != OSAL_QUERY_RENDER_STATIC || out_sz != size_of::<PvrRenderStatic>() {
        return -22;
    }
    let st = render_static();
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

/// Records the DOUTU and the PBE STATE word pairs of each end-of-tile program.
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

/* ---- de::Random (deRandom.c, deRandom.hpp) -------------------------------- */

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

/* ---- createRandomCase and createProgram ----------------------------------- */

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

/// The formats of GL_EXT_color_buffer_float, which the default build does
/// not claim: a case with one is NotSupported.
const UNCLAIMED: [GLenum; 4] = [GL_RGBA32F, GL_RG32F, GL_R32F, GL_R11F_G11F_B10F];

/// `FragmentOutput`: one `out` of the fragment shader.
#[derive(Clone, Debug)]
struct Output {
    ty: usize,
    precision: &'static str,
    location: u32,
    /// 0: not an array.
    array_len: u32,
}

impl Output {
    fn vectors(&self) -> u32 {
        self.array_len.max(1)
    }
    fn class(&self) -> Class {
        TYPES[self.ty].1
    }
}

#[derive(Clone, Debug)]
struct Case {
    seed: u32,
    outputs: Vec<Output>,
    /// One per colour attachment, attachment n at location n.
    formats: Vec<GLenum>,
}

impl Case {
    /// Four targets: the cases that need the fourth draw buffer.
    fn rc14(&self) -> bool {
        self.formats.len() == 4
    }
    fn not_supported(&self) -> bool {
        self.formats.iter().any(|f| UNCLAIMED.contains(f))
    }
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
        cur += o.vectors();
        out_types.extend((0..o.vectors()).map(|_| ty));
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

/// createProgram: (vertex, fragment) sources. Attribute `in<n>` or
/// `in<n>_<e>` feeds varying `var<n>[_<e>]`, flat for an integer type.
fn sources(c: &Case) -> (String, String) {
    let mut vtx = String::from("#version 300 es\nin highp vec4 a_position;\n");
    let mut frag = String::from("#version 300 es\n");
    for (n, o) in c.outputs.iter().enumerate() {
        let name = TYPES[o.ty].0;
        let float = o.class() == Class::Float;
        let interp = if float { "smooth" } else { "flat" };
        let ip = if float { "highp" } else { o.precision };
        if o.array_len > 0 {
            for e in 0..o.array_len {
                vtx += &format!("in {ip} {name} in{n}_{e};\n{interp} out {ip} {name} var{n}_{e};\n");
                frag += &format!("{interp} in {ip} {name} var{n}_{e};\n");
            }
            frag += &format!("layout(location = {}) out {} {name} out{n}[{}];\n", o.location, o.precision, o.array_len);
        } else {
            vtx += &format!("in {ip} {name} in{n};\n{interp} out {ip} {name} var{n};\n");
            frag += &format!(
                "{interp} in {ip} {name} var{n};\nlayout(location = {}) out {} {name} out{n};\n",
                o.location, o.precision
            );
        }
    }
    vtx += "\nvoid main()\n{\n    gl_Position = a_position;\n";
    frag += "\nvoid main()\n{\n";
    for (n, o) in c.outputs.iter().enumerate() {
        if o.array_len > 0 {
            for e in 0..o.array_len {
                vtx += &format!("\tvar{n}_{e} = in{n}_{e};\n");
                frag += &format!("\tout{n}[{e}] = var{n}_{e};\n");
            }
        } else {
            vtx += &format!("\tvar{n} = in{n};\n");
            frag += &format!("\tout{n} = var{n};\n");
        }
    }
    vtx += "}\n";
    frag += "}\n";
    (vtx, frag)
}

/* ---- the lists ---------------------------------------------------------------- */

/// A framebuffer's colour attachments, its draw buffers and the fragment
/// outputs drawn into it.
struct Shape {
    what: String,
    /// The renderbuffer format at each colour attachment.
    attached: Vec<GLenum>,
    /// Draw buffer i names attachment i (`true`) or GL_NONE.
    written: Vec<bool>,
    outputs: Vec<Output>,
}

impl Shape {
    /// dEQP's case: every attachment a draw buffer.
    fn of_case(c: &Case) -> Shape {
        Shape {
            what: format!("fragment_out.random.{}", c.seed),
            attached: c.formats.clone(),
            written: vec![true; c.formats.len()],
            outputs: c.outputs.clone(),
        }
    }

    /// One `highp` output of the format's own vector type at every location
    /// of `outs`; `attached[i]` with draw buffer i GL_NONE where `written`
    /// says so.
    fn new(what: &str, attached: &[GLenum], written: &[bool], outs: &[usize]) -> Shape {
        let ty = |f: GLenum| match class_of(f) {
            Class::Float => 3,
            Class::Int => 7,
            Class::Uint => 11,
        };
        Shape {
            what: what.into(),
            attached: attached.to_vec(),
            written: written.to_vec(),
            outputs: outs
                .iter()
                .map(|&l| Output { ty: ty(attached[l]), precision: "highp", location: l as u32, array_len: 0 })
                .collect(),
        }
    }

    /// The draw-buffer slots as the back end lists them: the surface of a
    /// written attachment, `None` for a GL_NONE draw buffer.
    fn slots(&self) -> Vec<Option<u8>> {
        self.attached.iter().zip(&self.written).map(|(&f, &w)| w.then(|| surf_of(f))).collect()
    }

    fn draw_buffers(&self) -> Vec<GLenum> {
        (0..self.attached.len())
            .map(|i| if self.written[i] { GL_COLOR_ATTACHMENT0 + i as u32 } else { GL_NONE })
            .collect()
    }

    /// The output type (`TYPES` index) at each location, `None` where the
    /// shader has no output.
    fn types(&self) -> Vec<Option<usize>> {
        let mut t = vec![None; self.attached.len()];
        for o in &self.outputs {
            for e in 0..o.vectors() {
                t[(o.location + e) as usize] = Some(o.ty);
            }
        }
        t
    }

    /// The list's keys, mixed key and layout, as the back end's rule gives
    /// them.
    fn keyed(&self) -> Keyed {
        let slots = self.slots();
        let (keys, n) = slot_target_keys(&slots).unwrap_or_else(|e| panic!("{}: no keys: {e}", self.what));
        let key = shc_blend_key_mixed(&keys[..n]).unwrap_or_else(|| panic!("{}: no mixed key", self.what));
        let lay = shc_mixed_layout(&keys[..n]).unwrap_or_else(|| panic!("{}: no layout", self.what));
        let (packs, m) = mixed_key_targets(key).unwrap_or_else(|| panic!("{}: the key does not decode", self.what));
        assert_eq!(m, n, "{}: the key carries every slot", self.what);
        Keyed { n, key, lay, packs: packs[..n].to_vec(), present: slots.iter().map(Option::is_some).collect() }
    }
}

struct Keyed {
    /// Slots of the list, up to the last written one.
    n: usize,
    key: u32,
    lay: ShcMixedLayout,
    packs: Vec<TargetPack>,
    present: Vec<bool>,
}

impl Keyed {
    /// The slots that are emitted, in emit order: (slot, PBE source
    /// position, dwords).
    fn emits(&self) -> Vec<(usize, u32, u32)> {
        (0..self.n)
            .filter(|&i| self.present[i])
            .map(|i| {
                let pos = if self.lay.is_spilled(self.n, i) { 0 } else { u32::from(self.lay.start[i]) };
                (i, pos, self.packs[i].dwords())
            })
            .collect()
    }

    /// The captured end-of-tile program of the emitted attachments.
    fn program(&self) -> yakogl::pvr::mrt_layout::EotProgram {
        program_for(self.emits().len() as u8, self.lay.spilled).expect("a captured end-of-tile program")
    }
}

fn class_of(f: GLenum) -> Class {
    if INT_FORMATS.contains(&f) {
        Class::Int
    } else if UINT_FORMATS.contains(&f) {
        Class::Uint
    } else {
        Class::Float
    }
}

/// The surface the GL core keeps a renderbuffer of `f` as on the PowerVR
/// (`gl::framebuffer::renderbuffer_surf_format`); the draws below hold this
/// table to the core's own key.
fn surf_of(f: GLenum) -> u8 {
    match f {
        GL_RGBA16F | GL_RG16F => GLES_SURF_RGBA16F,
        GL_R16F => GLES_SURF_R16F,
        GL_SRGB8_ALPHA8 => GLES_SURF_SRGB8_A8,
        GL_RGB10_A2 => GLES_SURF_RGB10_A2,
        GL_R8I => GLES_SURF_R8I,
        GL_R8UI => GLES_SURF_R8UI,
        GL_R16I => GLES_SURF_R16I,
        GL_R16UI => GLES_SURF_R16UI,
        GL_R32I => GLES_SURF_R32I,
        GL_R32UI => GLES_SURF_R32UI,
        GL_RG8I => GLES_SURF_RG8I,
        GL_RG8UI => GLES_SURF_RG8UI,
        GL_RG16I => GLES_SURF_RG16I,
        GL_RG16UI => GLES_SURF_RG16UI,
        GL_RG32I => GLES_SURF_RG32I,
        GL_RG32UI => GLES_SURF_RG32UI,
        GL_RGBA8I => GLES_SURF_RGBA8I,
        GL_RGBA8UI => GLES_SURF_RGBA8UI,
        GL_RGBA16I => GLES_SURF_RGBA16I,
        GL_RGBA16UI => GLES_SURF_RGBA16UI,
        GL_RGBA32I => GLES_SURF_RGBA32I,
        GL_RGBA32UI => GLES_SURF_RGBA32UI,
        GL_RGB10_A2UI => GLES_SURF_RGB10_A2UI,
        _ => GLES_SURF_RGBA8888,
    }
}

/// The family: the seeds whose four attachments, none of
/// GL_EXT_color_buffer_float, ended "Framebuffer not supported" on the
/// AM62P at ab961f4e (tools/cts/log/2026-12-03-am62p-gles3-ab961f4e-notpass).
const FAMILY: &[u32] = &[0, 8, 17, 21, 25, 29, 33, 41, 45, 55, 56, 66, 70, 71, 72, 75, 78, 79, 82, 86, 88, 90];
/// The four-attachment seeds that were not in it (tests/pvr_multi_key_mix4.rs).
const KEYED_BEFORE: &[u32] = &[24, 67, 94, 96];

fn family() -> Vec<Case> {
    FAMILY.iter().map(|&s| random_case(s)).collect()
}

/// The lists this item lifts: a GL_NONE draw buffer between written ones.
/// Every format is a required colour-renderable one (ES 3.0.6 table 3.13).
fn gap_shapes() -> Vec<(Shape, &'static str)> {
    const W: bool = true;
    const N: bool = false;
    vec![
        /* RGB10_A2's halves at r0-r1, the NONE slot r2, RGBA8 at r3, the
         * last attachment in tile buffer 0 */
        (
            Shape::new(
                "RGB10_A2, NONE, RGBA8, RGBA8",
                &[GL_RGB10_A2, GL_RGBA8, GL_RGBA8, GL_RGBA8],
                &[W, N, W, W],
                &[0, 2, 3],
            ),
            "eot3_tb",
        ),
        /* r0, the NONE slot r1, then four dwords: both later ones spilled;
         * the attachment behind the NONE draw buffer is a wide integer one,
         * which the list does not see */
        (
            Shape::new(
                "RGBA8, NONE, RGBA32UI, RGBA8",
                &[GL_RGBA8, GL_RGBA32I, GL_RGBA32UI, GL_RGBA8],
                &[W, N, W, W],
                &[0, 2, 3],
            ),
            "eot3_tb12",
        ),
        /* one integer layout around the NONE slot */
        (
            Shape::new(
                "RG32UI, NONE, RG32UI, RG32UI",
                &[GL_RG32UI, GL_RG32UI, GL_RG32UI, GL_RG32UI],
                &[W, N, W, W],
                &[0, 2, 3],
            ),
            "eot3_tb12",
        ),
        /* the NONE slot third, at r2; the shader writes an integer output
         * there too, which is stored nowhere */
        (
            Shape::new(
                "RGBA8, R32I, NONE, RGBA16I",
                &[GL_RGBA8, GL_R32I, GL_R8UI, GL_RGBA16I],
                &[W, W, N, W],
                &[0, 1, 2, 3],
            ),
            "eot3_tb",
        ),
        /* three slots: complete before, its draw refused (`REFUSE_GL_NONE`) */
        (Shape::new("R32UI, NONE, RGBA32UI", &[GL_R32UI, GL_RGBA8, GL_RGBA32UI], &[W, N, W], &[0, 2]), "eot2_tb1"),
        /* nothing past the registers: the plain program of two emits */
        (Shape::new("SRGB8_ALPHA8, NONE, R16I", &[GL_SRGB8_ALPHA8, GL_RGBA8, GL_R16I], &[W, N, W], &[0, 2]), "eot2"),
    ]
}

/* ---- the values ---------------------------------------------------------------- */

#[derive(Clone, Copy, Debug)]
enum Val {
    F(f32),
    I(i32),
    U(u32),
}

/// What the shader writes to component `c` of the output at location `loc`:
/// floats that are exact bytes of an 8-bit target and within [0, 1], small
/// integers that fit every layout's field (an alpha of two bits included).
fn value(class: Class, loc: usize, c: usize) -> Val {
    let small = if c == 3 { 1 + (loc as u32) % 3 } else { 5 + 9 * loc as u32 + 3 * c as u32 };
    match class {
        Class::Float => Val::F([51.0, 102.0, 153.0, 204.0, 255.0][(2 * loc + c) % 5] / 255.0),
        Class::Uint => Val::U(small),
        Class::Int if (loc + c) % 2 == 1 && c != 3 => Val::I(-(small as i32)),
        Class::Int => Val::I(small as i32),
    }
}

/// The fragment shader of `outputs` (dEQP's declarations, `createProgram`),
/// every output vector assigned [`value`]'s constants.
fn const_source(outputs: &[Output]) -> String {
    let mut frag = String::from("#version 300 es\n");
    let mut body = String::new();
    for (n, o) in outputs.iter().enumerate() {
        let (name, class, comps) = TYPES[o.ty];
        let ctor = |loc: usize| {
            let v: Vec<String> = (0..comps as usize)
                .map(|c| match value(class, loc, c) {
                    Val::F(x) => format!("{x:?}"),
                    Val::I(x) => format!("{x}"),
                    Val::U(x) => format!("{x}u"),
                })
                .collect();
            format!("{name}({})", v.join(", "))
        };
        if o.array_len > 0 {
            frag += &format!("layout(location = {}) out {} {name} out{n}[{}];\n", o.location, o.precision, o.array_len);
            for e in 0..o.array_len {
                body += &format!("\tout{n}[{e}] = {};\n", ctor((o.location + e) as usize));
            }
        } else {
            frag += &format!("layout(location = {}) out {} {name} out{n};\n", o.location, o.precision);
            body += &format!("\tout{n} = {};\n", ctor(o.location as usize));
        }
    }
    frag + "\nvoid main()\n{\n" + &body + "}\n"
}

/// Where component `c` of a colour lands in a target's dwords and what it
/// holds: (bit offset from the target's first dword, width, bits). `None`
/// for a component the target has no field for. This is the test's own
/// statement of the packing: an integer layout's channels side by side at
/// their own width, the 10/10/10/2 one with a two-bit alpha
/// (pco_nir_pvfio.c's packed integer formats); an 8-bit normalised target's
/// bytes, red lowest, clamped and rounded; RGBA16F's four halves, which
/// RGB10_A2 and an sRGB slot beside an integer target take too (the PBE
/// packs or encodes them), the sRGB slot's clamped; R16F's one half.
fn field(pack: TargetPack, c: u32, v: Val) -> Option<(u32, u32, u32)> {
    let sat = |x: f32| x.clamp(0.0, 1.0);
    let half = |x: f32| u32::from(usc_exec::f32_to_f16(x));
    match (pack, v) {
        (TargetPack::Int(rt), Val::I(_) | Val::U(_)) => {
            if c >= u32::from(rt.channels) {
                return None;
            }
            let bits = match v {
                Val::I(x) => x as u32,
                Val::U(x) => x,
                Val::F(_) => unreachable!(),
            };
            let (at, width) = match rt.bits {
                32 => (32 * c, 32),
                16 => (16 * c, 16),
                8 => (8 * c, 8),
                _ => (10 * c, if c == 3 { 2 } else { 10 }),
            };
            Some((at, width, if width == 32 { bits } else { bits & ((1 << width) - 1) }))
        }
        (TargetPack::Class(SHC_RT_RGBA8), Val::F(x)) => Some((8 * c, 8, (sat(x) * 255.0).round() as u32)),
        (TargetPack::Class(SHC_RT_F16X4), Val::F(x)) => Some((16 * c, 16, half(x))),
        (TargetPack::Class(SHC_RT_SRGB), Val::F(x)) => Some((16 * c, 16, half(sat(x)))),
        (TargetPack::Class(SHC_RT_F16), Val::F(x)) => (c == 0).then(|| (0, 16, half(x))),
        (TargetPack::Class(SHC_RT_F32), Val::F(x)) => (c == 0).then(|| (0, 32, x.to_bits())),
        (p, v) => panic!("{p:?} written from {v:?}: dEQP pairs an output's class with its format's"),
    }
}

/* ---- the end-of-tile programs, as the driver uploads them -------------------- */

const BLOB: &str = include_str!("../driver/src/pvr_usc_eot_blob.h");

/// A `#define NAME value` of the blob header.
fn define(name: &str) -> u32 {
    let line = BLOB.lines().find(|l| l.starts_with(&format!("#define {name} "))).expect(name);
    let v = line.split_whitespace().nth(2).unwrap().trim_end_matches('u');
    v.strip_prefix("0x").map(|h| u32::from_str_radix(h, 16)).unwrap_or_else(|| v.parse()).unwrap()
}

/// The words of `pvr_usc_<program>_words`, with the sentinel immediates
/// `PVR_USC_EOT_TB_ADDR_LO/HI` as their values.
fn program_words(program: &str) -> Vec<u32> {
    let head = format!("uint32_t pvr_usc_{program}_words[] = {{");
    let at = BLOB.find(&head).unwrap_or_else(|| panic!("{program} in the blob header"));
    let body = &BLOB[at + head.len()..];
    let body = &body[..body.find("};").unwrap()];
    body.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| match t {
            "PVR_USC_EOT_TB_ADDR_LO" => define("PVR_USC_EOT_TB_ADDR_LO"),
            "PVR_USC_EOT_TB_ADDR_HI" => define("PVR_USC_EOT_TB_ADDR_HI"),
            h => u32::from_str_radix(h.trim_start_matches("0x").trim_end_matches('u'), 16).unwrap(),
        })
        .collect()
}

/// The byte offsets `eot_tb_upload` patches in `program`, one (lo, hi) per
/// spilled emit, from the rows of `pvr_usc_eot_tb_n_addr_bytes` and
/// `pvr_usc_eot4_tb_k_addr_bytes` the header names by comment; none for a
/// program that reads no tile buffer.
fn addr_bytes(program: &str) -> Vec<(usize, usize)> {
    let tag = format!("/* {program} */");
    let Some(line) = BLOB.lines().find(|l| l.trim_end().ends_with(&tag)) else { return Vec::new() };
    let n: Vec<usize> =
        line.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty()).map(|t| t.parse().unwrap()).collect();
    /* the trailing comment holds the program's digits: three pairs first */
    n[..6].chunks(2).map(|p| (p[0], p[1])).filter(|p| *p != (0, 0)).collect()
}

/// `program` as `eot_tb_upload` leaves it: tile buffer k's address patched
/// in at its byte offsets.
fn uploaded(program: &str, buffers: &[u64]) -> Vec<u8> {
    let mut bytes: Vec<u8> = program_words(program).iter().flat_map(|w| w.to_le_bytes()).collect();
    let at = addr_bytes(program);
    assert_eq!(at.len(), buffers.len(), "{program}: one patched pair per spilled emit");
    for (&(lo, hi), &tb) in at.iter().zip(buffers) {
        bytes[lo..lo + 4].copy_from_slice(&(tb as u32).to_le_bytes());
        bytes[hi..hi + 4].copy_from_slice(&((tb >> 32) as u32).to_le_bytes());
    }
    bytes
}

/// The temporaries a program names (sources and destinations).
fn temps_named(image: &[u8]) -> u32 {
    const TEMP: u32 = 1;
    let mut off = 0usize;
    let mut n = 0;
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        let s = [g.lower.as_ref().map(srcs), g.upper.as_ref().map(srcs)].into_iter().flatten().flatten();
        let d = g.dst.as_ref().map(dsts).into_iter().flatten();
        for o in s.chain(d).flatten() {
            if o.bank == TEMP {
                n = n.max(o.index + 1);
            }
        }
        off += g.total;
    }
    n
}

/* ---- one tile on the byte model ----------------------------------------------- */

struct Rec {
    num_outputs: u8,
    num_tile_buffers: u8,
    tile_buffer_sh: u16,
    image: Vec<u8>,
}

/// `src` through the chain for the per-target list `targets` (draw buffer i
/// written from location i), as the back end asks for a framebuffer's list.
fn compile(what: &str, src: &str, targets: &[TargetPack]) -> Rec {
    /* the compiler keeps its output in one arena that every compile
     * resets, the GL core's compiles included: one at a time */
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l =
            lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{what}: front end: {}", e.msg));
        let rec = compile_fragment_targets(&l.module, &l.reflection, a, targets)
            .unwrap_or_else(|e| panic!("{what}: {targets:?}: chain: {e:?}"));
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

/// Output registers a pixel has and pixels of a tile (16 x 16).
const REGS: u32 = 4;
const TILE_PIXELS: u32 = 256;
/// The pixels of the tile the lists run at: the first, its neighbour, one a
/// row down and the last.
const PIXELS: [u32; 4] = [0, 1, 17, 255];

/// What a dword of the model's memory or pixel outputs holds before anything
/// wrote it: distinct per place, so a dword read from the wrong one shows.
fn poison(tag: u32, i: u32) -> u32 {
    0xdead_0000 ^ (tag << 12) ^ i
}

/// The PBE state pair the end-of-tile PDS puts in shared registers 2j, 2j+1
/// for emit j: markers here, so each emit's pair shows.
fn state_of(j: usize) -> [u32; 2] {
    [0x5e00_0000 | (2 * j as u32), 0x5e00_0000 | (2 * j as u32 + 1)]
}

/// Draws `shape` on the byte model and checks the dwords every emitted
/// attachment ends with at each pixel of [`PIXELS`]: the fragment program
/// of the list's key (its registers, its stores to the tile buffers), then
/// the end-of-tile program of the emitted attachments over the tile.
fn check_pixels(shape: &Shape) {
    let what = &shape.what;
    let k = shape.keyed();
    let types = shape.types();
    let rec = compile(what, &const_source(&shape.outputs), &k.packs);
    assert_eq!(rec.num_outputs, k.lay.span, "{what}: the registers the list spans");
    assert_eq!(rec.num_tile_buffers, k.lay.spilled, "{what}: one tile buffer per spilled target");
    let spilled = usize::from(k.lay.spilled);
    let buffers: Vec<u64> = (0..spilled).map(|b| render_static().tile_buffer_gpu[b]).collect();

    /* the fragment program, pixel by pixel */
    let mut mem: Vec<(u64, Vec<u32>)> = buffers
        .iter()
        .enumerate()
        .map(|(b, &addr)| (addr, (0..REGS * TILE_PIXELS).map(|i| poison(b as u32 + 1, i)).collect()))
        .collect();
    let mut pixout: Vec<u32> = (0..REGS * TILE_PIXELS).map(|i| poison(0xf, i)).collect();
    let spilled_dwords: usize =
        (0..k.n).filter(|&i| k.lay.is_spilled(k.n, i)).map(|i| k.packs[i].dwords() as usize).sum();
    for &p in &PIXELS {
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        let sh = usize::from(rec.tile_buffer_sh);
        for (b, &addr) in buffers.iter().enumerate() {
            inp.shared[sh + 2 * b] = addr as u32;
            inp.shared[sh + 2 * b + 1] = (addr >> 32) as u32;
        }
        inp.samples = 1;
        inp.savmsk = 1;
        usc_exec::set_tile_store(usc_exec::TileStore { comp: usc_exec::tiled_st_comp_of(p, REGS), icm: 0 });
        usc_exec::take_tile_stores();
        let regs = usc_exec::run_binary(&rec.image, &inp, true);
        usc_exec::set_tile_store(usc_exec::TILE_STORE_DEFAULT);
        let regs = regs.unwrap_or_else(|e| panic!("{what}: fragment program at pixel {p}: {e}"));
        let stores = usc_exec::take_tile_stores();
        assert_eq!(stores.len(), spilled_dwords, "{what}: pixel {p}: every spilled dword stored once");
        for (&r, &v) in &regs {
            if r < REGS {
                pixout[(REGS * p + r) as usize] = v;
            }
        }
        for &(addr, data, mask) in &stores {
            assert_eq!(mask & 1, 1, "{what}: pixel {p}: the store's mask covers the single sample: {mask:#x}");
            let (b, words) = mem
                .iter_mut()
                .find(|(b, w)| addr >= *b && addr < *b + 4 * w.len() as u64)
                .unwrap_or_else(|| panic!("{what}: pixel {p}: a store to {addr:#x}, in no tile buffer"));
            words[((addr - *b) / 4) as usize] = data;
        }
    }

    /* the end-of-tile program of the emitted attachments over the tile */
    let emits = k.emits();
    let program = k.program().name();
    let eot = uploaded(program, &buffers);
    assert!(temps_named(&eot) <= define("PVR_USC_EOT_TB_TEMPS"), "{what}: {program} fits its temporaries");
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    for j in 0..emits.len() {
        inp.shared[2 * j..2 * j + 2].copy_from_slice(&state_of(j));
    }
    inp.mem = mem;
    usc_exec::set_eot_tile(pixout);
    usc_exec::run_binary(&eot, &inp, true).unwrap_or_else(|e| panic!("{what}: {program}: {e}"));
    let got = usc_exec::take_emits();
    assert_eq!(got.len(), emits.len(), "{what}: {program} emits every written attachment");
    for (j, (e, &(slot, pos, dwords))) in got.iter().zip(&emits).enumerate() {
        assert_eq!(e.state, state_of(j), "{what}: emit {j} reads its own PBE state pair");
        let Some(ty) = types[slot] else { continue };
        let (_, class, comps) = TYPES[ty];
        for &p in &PIXELS {
            let d: Vec<u32> = (0..dwords).map(|c| e.pixout[(REGS * p + pos + c) as usize]).collect();
            for c in 0..comps {
                let Some((at, width, want)) = field(k.packs[slot], c, value(class, slot, c as usize)) else {
                    continue;
                };
                let mask = if width == 32 { u32::MAX } else { (1 << width) - 1 };
                let have = (d[(at / 32) as usize] >> (at % 32)) & mask;
                assert_eq!(
                    have, want,
                    "{what}: attachment {slot} ({:#x}, {:?}) component {c} at pixel {p}: dwords {d:x?}",
                    shape.attached[slot], k.packs[slot]
                );
            }
        }
    }
}

/* ---- the draws through the GL core --------------------------------------------- */

const CANVAS: i32 = 16;
const SIZE: i32 = 16;

/// Serialises the GL calls of the file and the byte model's compiles.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn shader(type_: GLenum, src: &str) -> GLuint {
    let src = CString::new(src).unwrap();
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

fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let v = shader(GL_VERTEX_SHADER, vs);
        let f = shader(GL_FRAGMENT_SHADER, fs);
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed: {:?}", logs());
        p
    }
}

fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_pvr;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            CTX = context::gl_context_create(CANVAS as u32, CANVAS as u32);
            assert!(!CTX.is_null(), "{:?}", logs());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with_platform(|p| p.log.clear());
    g
}

static POS: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

/// Renderbuffers of `attached` at colour attachments 0.., `bufs` the draw
/// buffers, bound.
struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
    status: GLenum,
}

impl Fbo {
    fn new(attached: &[GLenum], bufs: &[GLenum]) -> Fbo {
        let (mut fb, mut rbs) = (0, vec![0; attached.len()]);
        // SAFETY: room for the names; plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenRenderbuffers(rbs.len() as i32, rbs.as_mut_ptr());
            for (i, &rb) in rbs.iter().enumerate() {
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, attached[i], SIZE, SIZE);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
            }
            glDrawBuffers(bufs.len() as i32, bufs.as_ptr());
            assert_eq!(glGetError(), GL_NO_ERROR, "framebuffer setup of {attached:x?} / {bufs:x?}");
            Fbo { fb, rbs, status: glCheckFramebufferStatus(GL_FRAMEBUFFER) }
        }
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

/// What one draw of `prog` handed the hardware.
struct Frame {
    /// `num_rt` of each kick.
    kicks: Vec<u32>,
    /// The DOUTU and PBE state pairs of the last end-of-tile program built.
    eot: Option<(u64, Vec<u32>)>,
}

/// One triangle over the framebuffer with `prog`, flushed; the GL error
/// instead when the draw raised one.
fn drawn(prog: GLuint) -> Result<Frame, GLenum> {
    EMITS.lock().unwrap().clear();
    KICKS.lock().unwrap().clear();
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glViewport(0, 0, SIZE, SIZE);
        glUseProgram(prog);
        let loc = glGetAttribLocation(prog, c"a_position".as_ptr());
        assert!(loc >= 0, "a_position");
        glVertexAttribPointer(loc as u32, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(loc as u32);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        let e = glGetError();
        glFlush();
        glDisableVertexAttribArray(loc as u32);
        if e != GL_NO_ERROR {
            return Err(e);
        }
    }
    Ok(Frame { kicks: KICKS.lock().unwrap().iter().map(|k| k.0).collect(), eot: EMITS.lock().unwrap().last().cloned() })
}

const PLAIN_VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

/// Draws `shape` with the program (`vs`, `fs`) through the GL core and the
/// real back end: the framebuffer is complete, the draw raises no GL error
/// and no refusal line, the GL core keys it with the list's mixed key, one
/// kick carries every written attachment, its end-of-tile program is the
/// one of the emitted attachments, and each PBE state reads the source
/// position the layout gives.
fn check_draw(shape: &Shape, vs: &str, fs: &str) {
    let what = &shape.what;
    let k = shape.keyed();
    let _g = rig();
    let prog = program(vs, fs);
    let f = Fbo::new(&shape.attached, &shape.draw_buffers());
    assert_eq!(f.status, GL_FRAMEBUFFER_COMPLETE, "{what}: status");
    let frame = drawn(prog).unwrap_or_else(|e| panic!("{what}: draw error {e:#x}: {:?}", logs()));
    assert!(!logs().iter().any(|l| l.contains("refused")), "{what}: {:?}", logs());
    // SAFETY: the context the rig made.
    let key = yakogl::gl::target_keys::draw_mixed_key(unsafe { &*CTX });
    assert_eq!(key, Some(k.key), "{what}: the GL core's key of the draw");
    let emits = k.emits();
    assert_eq!(frame.kicks, [emits.len() as u32], "{what}: one kick of every written attachment: {:?}", logs());
    let (doutu, states) = frame.eot.unwrap_or_else(|| panic!("{what}: no end-of-tile program"));
    assert_eq!(doutu, k.program().doutu(&render_static()), "{what}: the end-of-tile program {}", k.program().name());
    for (j, &(slot, pos, _)) in emits.iter().enumerate() {
        /* PBESTATE_STATE_WORD1: source_pos at [14:15] */
        assert_eq!((states[2 * j + 1] >> 14) & 3, pos, "{what}: attachment {slot}'s PBE source position");
    }
    drop(f);
    // SAFETY: a program made above.
    unsafe { glDeleteProgram(prog) };
}

/* ---- the family ---------------------------------------------------------------- */

/// The generator gives the board's split: the four-attachment seeds without
/// a GL_EXT_color_buffer_float format are the family and the four seeds
/// that were keyed before it, and every format of the family is one ES 3.0
/// requires as colour-renderable (table 3.13) or a half-float one
/// (GL_EXT_color_buffer_half_float: seeds 71, 79 and 82).
#[test]
fn the_family_is_the_four_attachment_seeds() {
    let mut four: Vec<u32> =
        (0..100).map(random_case).filter(|c| c.rc14() && !c.not_supported()).map(|c| c.seed).collect();
    four.retain(|s| !KEYED_BEFORE.contains(s));
    assert_eq!(four, FAMILY);
    let half_float = [GL_RGBA16F, GL_RG16F, GL_R16F];
    let with_half: Vec<u32> =
        family().iter().filter(|c| c.formats.iter().any(|f| half_float.contains(f))).map(|c| c.seed).collect();
    assert_eq!(with_half, [71, 79, 82]);
}

/// Every seed of the family is complete and drawn with dEQP's own program:
/// no "Framebuffer not supported", no GL error, one kick of four render
/// targets, the end-of-tile program of its layout.
#[test]
fn every_seed_of_the_family_is_complete_and_drawn() {
    for c in family() {
        let (vs, fs) = sources(&c);
        check_draw(&Shape::of_case(&c), &vs, &fs);
    }
}

/// Every seed's attachments end with the values its outputs were given, the
/// ones past the registers through their tile buffers.
#[test]
fn every_seed_of_the_family_stores_its_values() {
    for c in family() {
        check_pixels(&Shape::of_case(&c));
    }
}

/// Every seed of the family passes the registers: its layout spills.
#[test]
fn every_seed_of_the_family_spills() {
    for c in family() {
        let k = Shape::of_case(&c).keyed();
        assert!(k.lay.spilled >= 1, "random.{}: {:?}", c.seed, k.lay);
    }
}

/* ---- the lifted lists ---------------------------------------------------------- */

/// A mix around a GL_NONE draw buffer has keys: the slot is
/// [`GAP_SLOT_KEY`], one register, and the targets past the registers spill
/// as the dense list's do; the end-of-tile program is the one of the
/// emitted attachments.
#[test]
fn a_none_draw_buffer_in_a_mix_is_a_slot_of_the_key() {
    for (shape, program) in gap_shapes() {
        let what = &shape.what;
        let slots = shape.slots();
        let (keys, n) = slot_target_keys(&slots).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(n, slots.len(), "{what}");
        for (i, s) in slots.iter().enumerate() {
            match s {
                Some(f) => assert_eq!(Some(keys[i]), gles_surf_mixed_target_key(*f), "{what}: slot {i}"),
                None => assert_eq!(keys[i], GAP_SLOT_KEY, "{what}: slot {i}"),
            }
        }
        let k = shape.keyed();
        assert_eq!(k.program().name(), program, "{what}: {:?}", k.lay);
        /* the NONE slot stays in the registers and has no emit */
        for i in (0..n).filter(|&i| slots[i].is_none()) {
            assert!(!k.lay.is_spilled(n, i), "{what}: slot {i}");
            assert!(k.emits().iter().all(|e| e.0 != i), "{what}: slot {i}");
        }
        if n == 4 && k.lay.spilled != 0 {
            assert!(spilled_slots_drawn(&slots), "{what}: complete");
        }
    }
}

/// Each lifted list is complete and drawn through the GL core.
#[test]
fn a_mix_around_a_none_draw_buffer_is_complete_and_drawn() {
    for (shape, _) in gap_shapes() {
        check_draw(&shape, PLAIN_VS, &const_source(&shape.outputs));
    }
}

/// Each lifted list's written attachments end with their outputs' values.
#[test]
fn a_mix_around_a_none_draw_buffer_stores_its_values() {
    for (shape, _) in gap_shapes() {
        check_pixels(&shape);
    }
}

/* ---- what stays refused -------------------------------------------------------- */

/// The lists that stay GL_FRAMEBUFFER_UNSUPPORTED (ES 3.0.6 section
/// 4.4.4.2), and a draw into one is GL_INVALID_FRAMEBUFFER_OPERATION with
/// nothing kicked:
///
/// - four RGBA16F: one float class past the registers. RGBA16F is not a
///   colour-renderable format of ES 3.0 (table 3.13); it is one here by
///   GL_EXT_color_buffer_half_float, which section 4.4.4's required
///   framebuffer formats do not cover.
/// - still, though their formats are required ones: a list past the
///   registers whose NONE draw buffer the layout would spill (the target
///   before it already passes the registers), and one whose draw buffer 0
///   is NONE.
#[test]
fn lists_es30_does_not_require_and_two_it_does_stay_unsupported() {
    const W: bool = true;
    const N: bool = false;
    let shapes = [
        Shape::new("four RGBA16F", &[GL_RGBA16F; 4], &[W, W, W, W], &[0, 1, 2, 3]),
        Shape::new(
            "RGBA32UI, RGBA8, NONE, RGBA8",
            &[GL_RGBA32UI, GL_RGBA8, GL_RGBA8, GL_RGBA8],
            &[W, W, N, W],
            &[0, 1, 3],
        ),
        Shape::new(
            "NONE, RGB10_A2, RGBA8, RGBA8",
            &[GL_RGBA8, GL_RGB10_A2, GL_RGBA8, GL_RGBA8],
            &[N, W, W, W],
            &[1, 2, 3],
        ),
    ];
    for shape in &shapes {
        let what = &shape.what;
        assert!(!spilled_slots_drawn(&shape.slots()), "{what}");
        let _g = rig();
        let prog = program(PLAIN_VS, &const_source(&shape.outputs));
        let f = Fbo::new(&shape.attached, &shape.draw_buffers());
        assert_eq!(f.status, GL_FRAMEBUFFER_UNSUPPORTED, "{what}: status");
        assert_eq!(drawn(prog).err(), Some(GL_INVALID_FRAMEBUFFER_OPERATION), "{what}: the draw");
        assert!(KICKS.lock().unwrap().is_empty(), "{what}: nothing kicked");
        drop(f);
        // SAFETY: a program made above.
        unsafe { glDeleteProgram(prog) };
    }
    /* the two gap lists are refused by the gap's name; the dense lists of
     * the same attachments are keyed */
    assert_eq!(slot_target_keys(&shapes[1].slots()), Err(REFUSE_GL_NONE));
    assert_eq!(slot_target_keys(&shapes[2].slots()), Err(REFUSE_GL_NONE));
    let dense = [GLES_SURF_RGBA32UI, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888].map(Some);
    assert!(slot_target_keys(&dense).is_ok());
}

/// A GL_NONE draw buffer among attachments of one normalised class is no
/// slot of a key: that list keeps its class's program, as before.
#[test]
fn a_none_draw_buffer_among_one_class_has_no_keys() {
    let rgba8 = Some(GLES_SURF_RGBA8888);
    assert_eq!(slot_target_keys(&[rgba8, None, rgba8]), Err(REFUSE_GL_NONE));
    let f16 = Some(GLES_SURF_RGBA16F);
    assert_eq!(slot_target_keys(&[f16, None, f16]), Err(REFUSE_GL_NONE));
}
