// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Four RGBA8 colour targets across PowerVR tile boundaries (tiles4-pvr of
//! plan #368, the PowerVR counterpart of tests/es3_mrt4_tiles_v3d.rs), with
//! the draw-target count at 4.
//!
//! The count is raised by the PowerVR test knob `pvr_debug_set_draw_targets`
//! (the host stand-in `backend::HOST_DRAW_TARGETS` is left unset) and put
//! back to the build's default (`pvr_debug_set_draw_targets(0)`) by the drop
//! guard `Rig` on every path, a panic included.
//!
//! The platform is the one of tests/es3_mrt4_pvr.rs: host memory, the C
//! command generators stood in for, each kick kept. The host has no
//! PowerVR rasteriser, so this file stands in for the one part of the GPU a
//! tile-boundary test needs, the pixel back end's store: at submit,
//! `pbe_store` takes each render target's end-of-tile emit (surface address,
//! `mrt_index`, STATE_WORD0/1) and its PBE register words (REG_WORD0
//! `linestride`, REG_WORD1 `maxclip_x/y`, rogue/pbestate.xml of Mesa 26.2.1)
//! and writes every pixel the PBE would store, tile by tile of the ISP's
//! 16x16 tile, with a marker `[0xA0 | mrt_index, x, y, 0x50 | emit]`. The
//! colours themselves are the USC's and are not computed on the host; the
//! clear objects are checked by the register they write.
//!
//! Each case uses sizes that are not a multiple of the 16-pixel tile
//! (37x21, 70x50, 33x65) and sizes of several whole tiles each way (64x64,
//! 96x80):
//!
//! - glClearBufferfv of each draw buffer with its own colour, then a quad
//!   crossing every tile edge writing a distinct colour to locations 0..3;
//!   one kick a piece of work, `num_rt` 4, each target's PBE clip its own
//!   size, four distinct surfaces at emits 0..3, and each clear object
//!   writing the register of its draw buffer;
//! - glReadBuffer(COLOR_ATTACHMENTi) + glReadPixels of each attachment reads
//!   the store of emit i on both sides of every tile edge and over the last
//!   partial tile (the row pitch GL reads at is the PBE's);
//! - no store reaches past its surface's allocation.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_mrt4_tiles_pvr
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,test-knobs

#![cfg(all(
    feature = "host-test",
    feature = "gpu-powervr",
    feature = "shaderc-online",
    feature = "test-knobs",
    not(feature = "report-es2")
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
use yakogl::gl::es3::*;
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
    /// Every render target the stand-in PBE stored, in order.
    stores: Vec<Store>,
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
    /* the end-of-tile emits of this kick: the last generation before it */
    let eot = EOT.lock().unwrap().last().cloned();
    with_platform(|p| {
        p.fence += 1;
        p.kicks.push(k);
        if let Some((pairs, words)) = eot {
            pbe_store(p, &k, pairs, &words);
        }
        p.fence
    })
}

/// What the stand-in PBE stored for one render target of one kick.
#[derive(Clone, Copy, Debug)]
struct Store {
    /// The emit's index in the end-of-tile data (0..num_rt).
    emit: u32,
    mrt_index: u32,
    address: u64,
    /// Row pitch in pixels, from REG_WORD0 `linestride`.
    pitch: u32,
    /// Last pixel stored, from REG_WORD1 `maxclip_x/y`.
    max_x: u32,
    max_y: u32,
    /// Tiles the store walked (16x16 each, the last ones partial).
    tiles: u32,
    /// Pixels that would have landed outside the surface's allocation.
    outside: u32,
}

const TILE: u32 = 16;

/// REG_WORD0 bits 34-49 `linestride` ((pitch - 1) / 2 for an even pitch),
/// REG_WORD1 bits 32-45 `maxclip_x`, 0-13 `maxclip_y` (pbestate.xml).
fn decode_pbe(reg: [u64; 2]) -> (u32, u32, u32) {
    let linestride = ((reg[0] >> 34) & 0xffff) as u32;
    ((linestride + 1) * 2, ((reg[1] >> 32) & 0x3fff) as u32, (reg[1] & 0x3fff) as u32)
}

/// The pixel back end's store at the end of every tile, stood in for: each
/// emit `i` of `pairs` writes the marker of `(mrt_index, x, y, i)` into
/// every 32-bit pixel of its surface inside the clip, tile by tile.
fn pbe_store(p: &mut Platform, k: &PvrRenderKick, pairs: u32, words: &[u32]) {
    let n = (k.frag.num_rt.max(1)).min(pairs) as usize;
    for i in 0..n {
        let (w0, w1) = (words[2 * i], words[2 * i + 1]);
        if (w1 >> 6) & 1 != 0 {
            continue; /* emptytile: the PBE writes nothing */
        }
        let address = (u64::from(w1 & 0x3f) << 34) | (u64::from(w0) << 2);
        let mrt_index = (w1 >> 16) & 7;
        let (pitch, max_x, max_y) = decode_pbe(k.frag.pbe_word[i]);
        let mut s = Store { emit: i as u32, mrt_index, address, pitch, max_x, max_y, tiles: 0, outside: 0 };
        /* the allocation the surface starts in bounds every pixel of it */
        let Some((&base, a)) = p.allocs.range_mut(..=address).next_back() else {
            s.outside = u32::MAX;
            p.stores.push(s);
            continue;
        };
        let tiles_x = k.width.div_ceil(TILE);
        let tiles_y = k.height.div_ceil(TILE);
        for ty in 0..tiles_y {
            for tx in 0..tiles_x {
                s.tiles += 1;
                for y in ty * TILE..((ty + 1) * TILE).min(max_y + 1) {
                    for x in tx * TILE..((tx + 1) * TILE).min(max_x + 1) {
                        let px = [0xA0 | mrt_index as u8, x as u8, y as u8, 0x50 | i as u8];
                        let at = address + 4 * (u64::from(y) * u64::from(pitch) + u64::from(x));
                        let off = (at - base) as usize;
                        if off + 4 > a.size {
                            s.outside += 1;
                            continue;
                        }
                        // SAFETY: inside the allocation (checked above).
                        unsafe {
                            core::ptr::copy_nonoverlapping(px.as_ptr(), (a.mem.as_mut_ptr() as *mut u8).add(off), 4)
                        };
                    }
                }
            }
        }
        p.stores.push(s);
    }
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

/* ---- the programs ------------------------------------------------------------- */

/// A distinct colour at each of locations 0..3.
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

/// The four-output program, linked once and kept.
fn use_fs4() {
    static PROG: Mutex<GLuint> = Mutex::new(0);
    let mut p = PROG.lock().unwrap();
    if *p == 0 {
        let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS4));
        // SAFETY: plain GL calls.
        unsafe {
            *p = glCreateProgram();
            glAttachShader(*p, v);
            glAttachShader(*p, f);
            glLinkProgram(*p);
            let mut ok: GLint = 0;
            glGetProgramiv(*p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "the program links");
        }
    }
    // SAFETY: a program this file linked.
    unsafe { glUseProgram(*p) };
}

/// A quad over the whole viewport: it crosses every tile edge.
fn draw_quad() {
    static QUAD: [f32; 24] = [
        -1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, //
        -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0,
    ];
    // SAFETY: QUAD is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }
}

/* ---- the objects the kicks ran ------------------------------------------------- */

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
/// register r, a one-dword clear writing register r, or another program.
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

/* ---- the context, the knob guard and the framebuffers ------------------------- */

const ATT: [GLenum; 4] = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];

/// Sizes that are not a multiple of the 16-pixel tile, then sizes of
/// several whole tiles each way.
const PARTIAL: [(u32, u32); 3] = [(37, 21), (70, 50), (33, 65)];
const MANY: [(u32, u32); 2] = [(64, 64), (96, 80)];

fn sizes() -> impl Iterator<Item = (u32, u32)> {
    PARTIAL.into_iter().chain(MANY)
}

/// A distinct clear colour for each draw buffer.
const CLEARS: [[f32; 4]; 4] = [[0.5, 0.0, 0.0, 1.0], [0.0, 0.5, 0.0, 1.0], [0.0, 0.0, 0.5, 1.0], [0.5, 0.5, 0.0, 1.0]];

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

/// Holds the file's lock with the count at 4 and puts the build's default
/// back when dropped, on a panic too (`pvr_debug_set_draw_targets(0)`).
struct Rig {
    _g: MutexGuard<'static, ()>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        yakogl::pvr::debug::pvr_debug_set_draw_targets(0);
    }
}

/// The one context of the file, four draw targets set and the back end
/// brought up for them (a change of count restarts it, as a board does).
fn rig() -> Rig {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let r = Rig { _g: g };
    yakogl::pvr::debug::pvr_debug_set_draw_targets(4);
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
        p.stores.clear();
        p.log.clear();
    });
    r
}

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn error() -> GLenum {
    // SAFETY: a plain GL call on the current context.
    unsafe { glGetError() }
}

/// The FBO and renderbuffers of the last `fbo`, deleted by the next one so
/// the host heaps are not run out by a loop over sizes.
static LIVE: Mutex<Vec<(GLuint, [GLuint; 4])>> = Mutex::new(Vec::new());

/// A bound FBO of four RGBA8 renderbuffers of `w` x `h`, all four draw
/// buffers on, the viewport over it.
fn fbo(w: u32, h: u32) {
    for (f, rbs) in LIVE.lock().unwrap().drain(..) {
        // SAFETY: names this file made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &f);
            glDeleteRenderbuffers(4, rbs.as_ptr());
        }
    }
    let (wi, hi) = (w as GLsizei, h as GLsizei);
    let mut fbo = 0;
    let mut names = [0; 4];
    // SAFETY: plain GL calls; room for the names.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glGenRenderbuffers(4, names.as_mut_ptr());
        for (a, rb) in ATT.into_iter().zip(names) {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, wi, hi);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, a, GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(4, ATT.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{w}x{h}: {:?}", logs());
        glViewport(0, 0, wi, hi);
        assert_eq!(glGetError(), GL_NO_ERROR, "{w}x{h}: {:?}", logs());
    }
    LIVE.lock().unwrap().push((fbo, names));
}

/// What one piece of GL work handed the hardware.
struct Frame {
    kicks: Vec<PvrRenderKick>,
    /// Every end-of-tile data generation: pairs asked for, emit words.
    eot: Vec<(u32, Vec<u32>)>,
    /// The fragment programs of the recorded objects (USC-heap offsets).
    fs: Vec<u64>,
    /// What the stand-in PBE stored.
    stores: Vec<Store>,
}

fn frame_of(f: impl FnOnce()) -> Frame {
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    with_platform(|p| {
        p.kicks.clear();
        p.stores.clear();
    });
    EOT.lock().unwrap().clear();
    KICK_FS.lock().unwrap().clear();
    f();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    Frame {
        kicks: with_platform(|p| p.kicks.clone()),
        eot: EOT.lock().unwrap().clone(),
        fs: KICK_FS.lock().unwrap().clone(),
        stores: with_platform(|p| p.stores.clone()),
    }
}

/// One kick of `w` x `h` at four targets, each target's PBE state its own
/// size and pitch, four distinct surfaces at emits 0..3 (mrt index i at
/// source register i), every tile stored and nothing past a surface.
fn check_frame(f: &Frame, w: u32, h: u32, what: &str) {
    assert_eq!(f.kicks.len(), 1, "{what} {w}x{h}: one kick, {:?}", logs());
    let k = &f.kicks[0];
    assert_eq!((k.width, k.height, k.frag.num_rt), (w, h, 4), "{what} {w}x{h}");
    let pitch = (w + 1) & !1;
    for (rt, word) in k.frag.pbe_word.iter().enumerate().take(4) {
        let (p, mx, my) = decode_pbe(*word);
        assert_eq!((p, mx, my), (pitch, w - 1, h - 1), "{what} {w}x{h}: render target {rt}'s pitch and clip");
        assert_eq!((word[0] >> 32) & 3, 0, "{what} {w}x{h}: render target {rt} is linear");
    }
    assert_eq!(f.eot.len(), 1, "{what} {w}x{h}");
    let (pairs, words) = &f.eot[0];
    assert_eq!(*pairs, 4, "{what} {w}x{h}");
    for i in 0..4 {
        let w1 = words[2 * i + 1];
        assert_eq!(((w1 >> 14) & 3, (w1 >> 16) & 7), (i as u32, i as u32), "{what} {w}x{h}: emit {i}");
    }
    assert_eq!(f.stores.len(), 4, "{what} {w}x{h}: {:?}", f.stores);
    let tiles = w.div_ceil(TILE) * h.div_ceil(TILE);
    for (i, s) in f.stores.iter().enumerate() {
        assert_eq!(
            (s.emit, s.mrt_index, s.pitch, s.max_x, s.max_y, s.tiles, s.outside),
            (i as u32, i as u32, pitch, w - 1, h - 1, tiles, 0),
            "{what} {w}x{h}: {s:?}"
        );
        for t in &f.stores[..i] {
            assert_ne!(t.address, s.address, "{what} {w}x{h}: emits {} and {i} share a surface", t.emit);
        }
    }
}

/// The pixels a tile-boundary check reads: both sides of every tile edge,
/// the first and last pixel of the last (partial) tile, and the corners.
fn probes(n: u32) -> Vec<u32> {
    let mut v = vec![0, n - 1];
    for e in (TILE..n).step_by(TILE as usize) {
        v.extend([e - 1, e]);
    }
    v.push((n - 1) / TILE * TILE);
    v.sort_unstable();
    v.dedup();
    v
}

/// glReadBuffer(COLOR_ATTACHMENTi) and glReadPixels of the whole attachment.
fn read_attachment(i: usize, w: u32, h: u32) -> Vec<u8> {
    let mut px = vec![0xEEu8; (w * h * 4) as usize];
    // SAFETY: room for w x h RGBA8 pixels.
    unsafe {
        glReadBuffer(ATT[i]);
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(error(), GL_NO_ERROR, "{w}x{h}: read of attachment {i}: {:?}", logs());
    px
}

/// Attachment i holds emit i's store at every probed pixel and at every
/// pixel of the last partial tile.
fn check_read_back(w: u32, h: u32, what: &str) {
    for i in 0..4 {
        let px = read_attachment(i, w, h);
        let at = |x: u32, y: u32| -> [u8; 4] {
            let o = ((y * w + x) * 4) as usize;
            [px[o], px[o + 1], px[o + 2], px[o + 3]]
        };
        let want = |x: u32, y: u32| [0xA0 | i as u8, x as u8, y as u8, 0x50 | i as u8];
        for y in probes(h) {
            for x in probes(w) {
                assert_eq!(at(x, y), want(x, y), "{what} {w}x{h}: attachment {i} at ({x}, {y})");
            }
        }
        let (lx, ly) = ((w - 1) / TILE * TILE, (h - 1) / TILE * TILE);
        for y in ly..h {
            for x in lx..w {
                assert_eq!(at(x, y), want(x, y), "{what} {w}x{h}: attachment {i}, last tile, ({x}, {y})");
            }
        }
    }
}

/* ---- the tests ------------------------------------------------------------------ */

#[test]
fn probes_cover_both_sides_of_each_edge() {
    assert_eq!(probes(37), vec![0, 15, 16, 31, 32, 36]);
    assert_eq!(probes(64), vec![0, 15, 16, 31, 32, 47, 48, 63]);
    assert_eq!(probes(21), vec![0, 15, 16, 20]);
}

/// Each draw buffer cleared to its own colour: one kick each, all four
/// targets stored, the clear object writing that draw buffer's register,
/// and each attachment read back through its own read buffer.
#[test]
fn distinct_clears_across_tiles() {
    let _r = rig();
    for (w, h) in sizes() {
        fbo(w, h);
        for (k, c) in CLEARS.iter().enumerate() {
            let f = frame_of(|| {
                // SAFETY: four floats.
                unsafe { glClearBufferfv(GL_COLOR, k as GLint, c.as_ptr()) };
                assert_eq!(error(), GL_NO_ERROR, "{w}x{h}: {:?}", logs());
            });
            check_frame(&f, w, h, &format!("glClearBufferfv({k})"));
            let objects: Vec<Object> = f.fs.iter().map(|&o| object(o)).collect();
            assert!(
                objects.contains(&Object::Clear(k as u8)),
                "{w}x{h} buffer {k}: a clear object writing register {k}: {objects:?}"
            );
        }
        check_read_back(w, h, "clears");
    }
}

/// The four clears, then a quad over every tile edge writing a distinct
/// colour at each location: the draw's kick stores four targets, and each
/// attachment reads back its own store on both sides of every edge.
#[test]
fn clears_then_a_four_output_quad_across_tiles() {
    let _r = rig();
    for (w, h) in sizes() {
        fbo(w, h);
        use_fs4();
        for (k, c) in CLEARS.iter().enumerate() {
            // SAFETY: four floats.
            unsafe { glClearBufferfv(GL_COLOR, k as GLint, c.as_ptr()) };
        }
        assert_eq!(error(), GL_NO_ERROR, "{w}x{h}: {:?}", logs());
        let f = frame_of(|| {
            draw_quad();
            assert_eq!(error(), GL_NO_ERROR, "{w}x{h}: {:?}", logs());
        });
        check_frame(&f, w, h, "quad");
        check_read_back(w, h, "quad");
    }
}

/// glClear of all four, then the quad, in one frame: every kick of it is the
/// frame's size at four targets with four stores, and the read-back is the
/// last kick's.
#[test]
fn clear_and_quad_in_one_frame() {
    let _r = rig();
    for (w, h) in sizes() {
        fbo(w, h);
        use_fs4();
        let f = frame_of(|| {
            // SAFETY: plain GL calls.
            unsafe {
                glClearColor(0.25, 0.5, 0.75, 1.0);
                glClear(GL_COLOR_BUFFER_BIT);
            }
            draw_quad();
            assert_eq!(error(), GL_NO_ERROR, "{w}x{h}: {:?}", logs());
        });
        assert!(!f.kicks.is_empty() && f.kicks.len() <= 2, "{w}x{h}: {} kicks, {:?}", f.kicks.len(), logs());
        for k in &f.kicks {
            assert_eq!((k.width, k.height, k.frag.num_rt), (w, h, 4), "{w}x{h}");
        }
        assert_eq!(f.stores.len(), 4 * f.kicks.len(), "{w}x{h}: {:?}", f.stores);
        assert!(f.stores.iter().all(|s| s.outside == 0), "{w}x{h}: {:?}", f.stores);
        check_read_back(w, h, "clear + quad");
    }
}

/// The guard puts the default back on a panic: after one the count is the
/// build's again (read under the file's lock, which the unwind released).
#[test]
fn the_guard_restores_the_default_after_a_panic() {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _r = Rig { _g: g };
        yakogl::pvr::debug::pvr_debug_set_draw_targets(2);
        assert_eq!(yakogl::backend::draw_targets(), 2);
        panic!("a test failing with the count raised");
    }));
    assert!(r.is_err());
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(yakogl::backend::draw_targets(), yakogl::backend::DRAW_TARGETS, "the default is back");
}
