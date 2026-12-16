// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Draws that switch VAOs and attribute divisors between calls on the
//! PowerVR (the dEQP attrib_divisor pattern; P3, opt-in cargo feature
//! `pvr-instance-divisor`, docs/notes/instanceid-per-draw.md, issue #18):
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_divisor_vao
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-instance-divisor --test es3_pvr_divisor_vao
//! ```
//!
//! (1) one VAO drawn with divisor 2, glVertexAttribDivisor to 3, drawn again;
//! (2) two VAOs with different divisors alternated over four draws; (3)
//! divisor 0, 1, 0 on one attribute; (4) two streams that share a buffer and
//! coalesce, then a divisor change on one of them, which must split them.
//!
//! Every GL draw is checked on its own: each instance reads, from every array
//! with a divisor, element floor(instance / divisor) of the divisor the array
//! had *at that draw*, by a CPU reference fetch of the recorded PDS stream
//! (instance base + i, divided) or the constant of a split draw. Under the
//! feature the streams' recorded divisors are asserted too; without it the
//! GL core splits the draw per instance and the same elements come out. The
//! harness is copied from tests/es3_pvr_divisor_edges.rs. What the GPU draws
//! is the AM62P board check.
//! with its `draw` recorded, stand-ins for the C command generators). What
//! the GPU draws is the AM62P board check.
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
/* the no-feature arm uses only the table */
#![cfg_attr(not(feature = "pvr-instance-divisor"), allow(dead_code))]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::backend::{GlesDraw, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vao::*;
use yakogl::gl::vertex::*;
use yakogl::osal::render::{PvrRenderKick, PvrRenderStatic};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_QUERY_RENDER_STATIC};
use yakogl::pvr::backend::*;
use yakogl::pvr::ffi::*;

/* ---- the platform ------------------------------------------------------------ */

/* The PowerVR's heap layout (src/pvr/backend.rs, HEAP_*_BASE). */
const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];

struct Alloc {
    /// u64 backing: every u32 view of it is aligned.
    mem: Box<[u64]>,
    size: usize,
}

/// One vertex-fetch stream as the back end handed it to the PDS generator,
/// with its first element's words read back from the arena.
#[derive(Debug, Clone, PartialEq)]
struct Stream {
    address: u64,
    dst_reg: u32,
    stride: u32,
    dma_size: u32,
    per_instance: u32,
    divisor: u32,
    first: Vec<f32>,
    /// The words from `address` on (up to 512), for the reference fetch.
    tail: Vec<u32>,
}

/// What the back end wrote for one draw of the table: its VDM index lists
/// (vertex count, instance count) and the vertex streams of its last vertex
/// program. The first draw of a frame also writes the frame-start quad (an
/// index list of 6) ahead of its own: [`Hw::own`] leaves it out.
#[derive(Debug, Clone, Default)]
struct Hw {
    lists: Vec<(u32, u32)>,
    streams: Vec<Stream>,
    /// Each index list with the vertex program generated last before it
    /// (the one it runs).
    chunks: Vec<Chunk>,
}

/// One vertex program as the generator was asked for it (read by the
/// feature arm).
#[derive(Debug, Clone, Default)]
struct VertexRec {
    streams: Vec<Stream>,
    instance_id_reg: u32,
    instance_id_base: u32,
}

/// One index list: its vertex and instance counts and its vertex program.
#[derive(Debug, Clone)]
struct Chunk {
    vertices: u32,
    instances: u32,
    vertex: VertexRec,
}

#[derive(Default)]
struct Platform {
    bump: [u64; 3],
    allocs: BTreeMap<u64, Alloc>,
    fence: i64,
    /// The table draw being recorded (its index in `TableRec`s), or None
    /// outside a draw (a flush's own blocks).
    current: Option<usize>,
    hw: Vec<Hw>,
    /// The vertex program generated last.
    vertex: VertexRec,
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

unsafe extern "C" fn p_submit(_kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<PvrRenderKick>() {
        return -22;
    }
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

/// `n` words at GPU address `gpu`, as the arena holds them now.
fn words_at(p: &Platform, gpu: u64, n: usize) -> Vec<u32> {
    let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an address outside every allocation");
    let at = (gpu - base) as usize;
    assert!(at.is_multiple_of(4) && at + 4 * n <= a.size, "0x{gpu:x} + {n} words runs past its allocation");
    // SAFETY: inside the allocation (checked above); u64 backing, 4-aligned offset.
    unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(at) as *const u32, n) }.to_vec()
}

/// Up to `n` words from GPU address `gpu` to the end of its allocation.
fn tail_at(p: &Platform, gpu: u64, n: usize) -> Vec<u32> {
    let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an address outside every allocation");
    let left = (a.size - (gpu - base) as usize) / 4;
    words_at(p, gpu, left.min(n))
}

/// The current table draw's hardware record.
fn hw_of(p: &mut Platform) -> Option<&mut Hw> {
    let i = p.current?;
    p.hw.get_mut(i)
}

/* ---- the PowerVR's command generators (driver/src/pvr, C), stood in for ------- */

const W_TERM: u32 = 0xE000_0000;

#[no_mangle]
unsafe extern "C" fn pvr_ppp_build_block(
    _input: *const PvrPppFragInputs,
    _st: *const PvrPppState,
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

/// Records the index list's vertex and instance counts (0 and 1 both mean
/// one instance).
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
    with_platform(|p| {
        let vertex = p.vertex.clone();
        if let Some(hw) = hw_of(p) {
            hw.lists.push((count, instance_count.max(1)));
            hw.chunks.push(Chunk { vertices: count, instances: instance_count.max(1), vertex });
        }
    });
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
    sample_rate: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderKickUscInfo,
) -> i32 {
    // SAFETY: the backend's buffers (8 data words, 1 code word) and record.
    unsafe {
        let w = [0x4B00_0009, fs_usc_exec_offset as u32, fs_temps, sample_rate, 0x4B4B_0004, 5, 6, 7];
        core::ptr::copy_nonoverlapping(w.as_ptr(), data_out, 8);
        *code_out = 0x4BC0_DE00;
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

/// Records the draw's vertex streams, each with its first element read back
/// from the arena (up to four words), and the instance register and base.
#[no_mangle]
unsafe extern "C" fn pvr_pds_render_vertex_program_ids_base(
    _vs_usc_exec_offset: u64,
    _vs_temps: u32,
    streams: *const PvrPdsVertexStream,
    num_streams: u32,
    _has_slc_mcu_cache_controls: i32,
    _vertex_id_reg: u32,
    instance_id_reg: u32,
    instance_id_base: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderVertexInfo,
) -> i32 {
    let n = num_streams as usize;
    // SAFETY: the backend passes num_streams streams.
    let st: Vec<PvrPdsVertexStream> = (0..n).map(|i| unsafe { *streams.add(i) }).collect();
    with_platform(|p| {
        let rec: Vec<Stream> = st
            .iter()
            .map(|s| Stream {
                address: s.address,
                dst_reg: s.dst_reg,
                stride: s.stride,
                dma_size: s.dma_size,
                per_instance: s.per_instance,
                divisor: s.divisor,
                first: words_at(p, s.address, (s.dma_size as usize / 4).min(16))
                    .into_iter()
                    .map(f32::from_bits)
                    .collect(),
                tail: tail_at(p, s.address, 512),
            })
            .collect();
        p.vertex = VertexRec { streams: rec.clone(), instance_id_reg, instance_id_base };
        if let Some(hw) = hw_of(p) {
            hw.streams = rec;
        }
    });
    // SAFETY: the backend's buffers (8 data words a stream, n + 2 code words)
    // and record.
    unsafe {
        for (i, s) in st.iter().enumerate() {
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
    _varyings: *const PvrPdsCoeffVarying,
    num_varyings: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsCoeffInfo,
) -> i32 {
    // SAFETY: the backend's buffers (at least 4 data words, 2 code words) and
    // record.
    unsafe {
        core::ptr::copy_nonoverlapping([0xC0EF_0006, 0, 0, 0].as_ptr(), data_out, 4);
        core::ptr::copy_nonoverlapping([0xC0DE_0000 | num_varyings, 0xC0DE_FFFF].as_ptr(), code_out, 2);
        *info = PvrPdsCoeffInfo {
            data_size_dw: 4,
            code_size_dw: 2,
            coeff_dwords: 4 * num_varyings,
            pds_varyingsize: num_varyings + 1,
            usc_varyingsize: num_varyings + 2,
        };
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
    _num_rt: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    data_size_dw: *mut u32,
    code_size_dw: *mut u32,
) -> i32 {
    // SAFETY: the backend's emit words, buffers and sizes.
    unsafe {
        core::ptr::copy_nonoverlapping([*emit_words, *emit_words.add(1), 0, 0].as_ptr(), data_out, 4);
        core::ptr::copy_nonoverlapping([0x0E0E_0000, 0].as_ptr(), code_out, 2);
        *data_size_dw = 4;
        *code_size_dw = 2;
    }
    0
}

/* ---- the table: the PowerVR's own, its draws recorded ------------------------ */

/// One per-instance array of a draw as the table saw it: its vtxin register,
/// and either its divisor (fetched per instance) or its value (a constant).
#[derive(Debug, Clone, PartialEq)]
enum Arr {
    Fetched { vi_reg: u8, divisor: u16 },
    Constant { vi_reg: u8, value: [f32; 4] },
}

/// One draw of the table.
#[derive(Debug, Clone)]
struct TableRec {
    instance_count: u32,
    instance_id: u32,
    /// Every array but the position (vtxin register 0..4), in register order.
    arrays: Vec<Arr>,
    rc: i32,
}

static DRAWS: Mutex<Vec<TableRec>> = Mutex::new(Vec::new());

/// Records the draw, then hands it to the real PowerVR back end with the
/// platform's `current` set, so the stand-ins file what it writes under it.
unsafe extern "C" fn rec_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core's draw, valid for the call.
    let dr = unsafe { &*d };
    let attribs = &dr.attribs[..(dr.num_attribs as usize).min(dr.attribs.len())];
    let mut arrays: Vec<Arr> = attribs
        .iter()
        .filter_map(|a| {
            if a.per_instance != 0 {
                Some(Arr::Fetched { vi_reg: a.vi_reg, divisor: a.divisor.max(1) })
            } else if a.stride == 0 && a.cpu_bytes == 16 && !a.cpu.is_null() {
                // SAFETY: the core stages 16 bytes (one vec4) at a.cpu.
                let value = unsafe { *(a.cpu as *const [f32; 4]) };
                Some(Arr::Constant { vi_reg: a.vi_reg, value })
            } else {
                None
            }
        })
        .collect();
    arrays.sort_by_key(|a| match a {
        Arr::Fetched { vi_reg, .. } | Arr::Constant { vi_reg, .. } => *vi_reg,
    });
    let at = {
        let mut g = DRAWS.lock().unwrap();
        g.push(TableRec { instance_count: dr.instance_count, instance_id: dr.instance_id, arrays, rc: 0 });
        g.len() - 1
    };
    with_platform(|p| {
        p.hw.resize(at + 1, Hw::default());
        p.current = Some(at);
    });
    // SAFETY: the real back end's draw, with the core's draw.
    let rc = unsafe { (yakogl_backend_pvr.draw.unwrap())(d) };
    with_platform(|p| p.current = None);
    DRAWS.lock().unwrap()[at].rc = rc;
    rc
}

/// The PowerVR table, its `draw` recorded and forwarded (struct update, so
/// every other field, `max_instance_divisor` included, is the PowerVR's).
static PVR_RECORDED: YakoglBackend = YakoglBackend { draw: Some(rec_draw), ..yakogl_backend_pvr };

/* ---- the context ------------------------------------------------------------- */

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut context::GlContext = core::ptr::null_mut();
static mut PROG: GLuint = 0;

const VS: &str = "#version 300 es
layout(location = 0) in highp vec4 a_pos;
layout(location = 1) in highp vec4 a_1;
layout(location = 2) in highp vec4 a_2;
layout(location = 3) in highp vec4 a_3;
out highp vec4 v;
void main() { gl_Position = a_pos; v = a_1 + a_2 + a_3; }
";
const FS: &str = "#version 300 es
precision mediump float;
in highp vec4 v;
layout(location = 0) out mediump vec4 o;
void main() { o = v; }
";

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn shader(type_: GLenum, src: &str) -> GLuint {
    let csrc = std::ffi::CString::new(src).unwrap();
    // SAFETY: plain GL calls; a NUL-terminated source.
    unsafe {
        let s = glCreateShader(type_);
        let p = csrc.as_ptr();
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{src}: compile failed ({:?})", logs());
        s
    }
}

/// The context and the program, set up once; the tests take turns. Each
/// starts with nothing pending and the recorders empty.
fn rig() -> (MutexGuard<'static, ()>, GLuint) {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &PVR_RECORDED;
            /* the ES 3.00 program is not in the offline table */
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            CTX = context::gl_context_create(64, 48);
            assert!(!CTX.is_null(), "{:?}", logs());
            context::gl_context_set_current(CTX);
            let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS));
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "the program: link failed ({:?})", logs());
            PROG = p;
        }
    });
    // SAFETY: set once above, read under the lock; plain GL calls.
    let prog = unsafe {
        context::gl_context_set_current(CTX);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
        PROG
    };
    DRAWS.lock().unwrap().clear();
    with_platform(|p| {
        p.hw.clear();
        p.current = None;
        p.vertex = VertexRec::default();
    });
    (g, prog)
}

fn buffer(bytes: &[u8]) -> GLuint {
    let mut b = 0;
    // SAFETY: plain GL calls; `bytes` outlives the call.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glBufferData(GL_ARRAY_BUFFER, bytes.len() as isize, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
    }
    b
}

fn bytes_of(v: &[f32]) -> &[u8] {
    // SAFETY: a plain-old-data slice of f32.
    unsafe { core::slice::from_raw_parts(v.as_ptr() as *const u8, core::mem::size_of_val(v)) }
}

const TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];

/// Element `e` of array `k` (location k, 1..=3): four distinct words.
fn element(k: usize, e: usize) -> [f32; 4] {
    let x = (100 * k + e) as f32;
    [x, x + 0.25, x + 0.5, x + 0.75]
}

/// The stream of `streams` that loads vtxin register `reg..reg + 4`.
fn stream_at(streams: &[Stream], reg: u32) -> &Stream {
    streams
        .iter()
        .find(|s| s.dst_reg <= reg && reg + 4 <= s.dst_reg + s.dma_size / 4)
        .unwrap_or_else(|| panic!("no stream loads vtxin {reg}: {streams:?}"))
}

/// The CPU reference fetch: the four words a stream gives vtxin register
/// `reg` for element `e` (`address + e * stride`).
fn fetch(s: &Stream, reg: u32, e: usize) -> [f32; 4] {
    let at = (e * s.stride as usize + 4 * (reg - s.dst_reg) as usize) / 4;
    let w = &s.tail[at..at + 4];
    [f32::from_bits(w[0]), f32::from_bits(w[1]), f32::from_bits(w[2]), f32::from_bits(w[3])]
}

/// The triangle's own index lists of a hardware record.
fn own(h: &Hw) -> Vec<&Chunk> {
    h.chunks.iter().filter(|c| c.vertices == 3).collect()
}

/// One VAO of a scene: arrays 1..=3 have the divisors `divs` (the current
/// ones, updated by [`Scene::set_div`]) and are laid out in buffers by
/// `groups`; array 0 is the position.
struct VaoSpec {
    divs: [GLuint; 3],
    groups: &'static [&'static [usize]],
}

const SEPARATE: &[&[usize]] = &[&[1], &[2], &[3]];
const ELEMS: usize = 16;

/// One GL draw of a scene: the divisors then, its instance count and its
/// range of table draws.
struct Step {
    divs: [GLuint; 3],
    instances: usize,
    range: core::ops::Range<usize>,
}

/// The VAOs of a test and the draws made so far.
struct Scene {
    _g: MutexGuard<'static, ()>,
    vaos: Vec<GLuint>,
    specs: Vec<VaoSpec>,
    bufs: Vec<GLuint>,
    steps: Vec<Step>,
}

impl Scene {
    fn new(specs: Vec<VaoSpec>) -> Scene {
        let (g, prog) = rig();
        let (mut vaos, mut bufs) = (vec![], vec![]);
        // SAFETY: plain GL calls; every pointer outlives its call.
        unsafe {
            glUseProgram(prog);
            let pb = buffer(bytes_of(&TRI));
            bufs.push(pb);
            for s in &specs {
                let mut v = 0;
                glGenVertexArrays(1, &mut v);
                glBindVertexArray(v);
                vaos.push(v);
                glBindBuffer(GL_ARRAY_BUFFER, pb);
                glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
                glEnableVertexAttribArray(0);
                for gr in s.groups {
                    let data: Vec<f32> = (0..ELEMS).flat_map(|e| gr.iter().flat_map(move |&k| element(k, e))).collect();
                    let b = buffer(bytes_of(&data));
                    bufs.push(b);
                    for (n, &k) in gr.iter().enumerate() {
                        let stride = 16 * gr.len() as GLsizei;
                        glVertexAttribPointer(k as GLuint, 4, GL_FLOAT, 0, stride, (16 * n) as *const c_void);
                        glEnableVertexAttribArray(k as GLuint);
                        glVertexAttribDivisor(k as GLuint, s.divs[k - 1]);
                    }
                }
            }
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        Scene { _g: g, vaos, specs, bufs, steps: vec![] }
    }

    /// glVertexAttribDivisor on attribute `k` of VAO `v`.
    fn set_div(&mut self, v: usize, k: usize, d: GLuint) {
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArray(self.vaos[v]);
            glVertexAttribDivisor(k as GLuint, d);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        self.specs[v].divs[k - 1] = d;
    }

    /// glDrawArraysInstanced of the triangle with VAO `v` bound.
    fn draw(&mut self, v: usize, instances: usize) {
        let before = DRAWS.lock().unwrap().len();
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArray(self.vaos[v]);
            glDrawArraysInstanced(GL_TRIANGLES, 0, 3, instances as GLsizei);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        let after = DRAWS.lock().unwrap().len();
        self.steps.push(Step { divs: self.specs[v].divs, instances, range: before..after });
    }

    /// Flushes and returns the records of every table draw.
    fn finish(&mut self) -> (Vec<TableRec>, Vec<Hw>) {
        // SAFETY: plain GL calls.
        unsafe { glFlush() };
        let draws = DRAWS.lock().unwrap().clone();
        let hw = with_platform(|p| p.hw.clone());
        for (i, d) in draws.iter().enumerate() {
            assert_eq!(d.rc, 0, "draw {i} refused by the back end: {d:?} ({:?})", logs());
        }
        assert_eq!(hw.len(), draws.len(), "a hardware record per table draw");
        (draws, hw)
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        // SAFETY: plain GL calls, under the rig's lock.
        unsafe {
            glBindVertexArray(0);
            glUseProgram(0);
            glDeleteVertexArrays(self.vaos.len() as GLsizei, self.vaos.as_ptr());
            glDeleteBuffers(self.bufs.len() as GLsizei, self.bufs.as_ptr());
        }
    }
}

/// One GL draw, with the divisors `divs` it was made with: every instance
/// gets, from every array k with a divisor, element floor(instance / divisor)
/// (the constant of a split draw, or the reference fetch of the stream its
/// chunk's vertex program was given); an array of divisor 0 is a per-vertex
/// stream. Returns the number of instances drawn and the number fetched
/// through a stream (hardware divisors).
fn check_draw(divs: [GLuint; 3], draws: &[TableRec], hw: &[Hw]) -> (usize, usize) {
    let (mut fetched, mut seen) = (0, 0usize);
    let ks: Vec<usize> = (1..=3).filter(|&k| divs[k - 1] != 0).collect();
    for (d, h) in draws.iter().zip(hw) {
        assert_eq!(d.arrays.len(), ks.len(), "every array with a divisor is a per-instance array: {d:?}");
        let mut inst0 = d.instance_id as usize;
        for c in own(h) {
            let base = c.vertex.instance_id_base as usize;
            for k in (1..=3).filter(|&k| divs[k - 1] == 0) {
                let st = stream_at(&c.vertex.streams, k as u32 * 4);
                assert_eq!((st.per_instance, st.divisor), (0, 0), "array {k} (divisor 0) is a vertex stream: {st:?}");
            }
            for (a, &k) in d.arrays.iter().zip(&ks) {
                let div = divs[k - 1] as usize;
                match a {
                    Arr::Constant { value, .. } => {
                        assert_eq!(c.instances, 1, "a constant is a one-instance draw: {d:?}");
                        assert_eq!(*value, element(k, inst0 / div), "array {k}: the constant of instance {inst0}");
                    }
                    Arr::Fetched { vi_reg, divisor } => {
                        assert_eq!(*divisor as usize, div, "array {k}: the table's divisor");
                        let st = stream_at(&c.vertex.streams, *vi_reg as u32);
                        assert_eq!(st.per_instance, 1, "array {k}: {st:?}");
                        if cfg!(feature = "pvr-instance-divisor") {
                            let flag = c.vertex.instance_id_reg & PVR_PDS_ID_BASE_TO_STREAMS;
                            assert_ne!(flag, 0, "the instance base goes to the streams: {:?}", c.vertex);
                            assert_eq!(st.divisor as usize, div, "array {k}: the PDS stream's divisor: {st:?}");
                        }
                        for i in 0..c.instances as usize {
                            let got = fetch(st, *vi_reg as u32, (base + i) / div);
                            assert_eq!(got, element(k, (inst0 + i) / div), "array {k}, instance {}", inst0 + i);
                        }
                        if k == ks[0] {
                            fetched += c.instances as usize;
                        }
                    }
                }
            }
            inst0 += c.instances as usize;
            seen += c.instances as usize;
        }
    }
    (seen, fetched)
}

/// Checks every GL draw of the scene against the divisors it was made with.
/// Returns, per GL draw, the table draws' records.
fn check_all(sc: &mut Scene) -> Vec<(Vec<TableRec>, Vec<Hw>)> {
    let (draws, hw) = sc.finish();
    let mut out = vec![];
    for (i, st) in sc.steps.iter().enumerate() {
        let (d, h) = (&draws[st.range.clone()], &hw[st.range.clone()]);
        let (seen, fetched) = check_draw(st.divs, d, h);
        assert_eq!(seen, st.instances, "draw {i} {:?}: every instance is drawn once", st.divs);
        if cfg!(feature = "pvr-instance-divisor") {
            assert_eq!(d.len(), 1, "draw {i} {:?}: one table draw under the feature: {d:?}", st.divs);
            assert_eq!(d[0].instance_count as usize, st.instances, "draw {i}: the table's instance count");
            if st.divs.iter().any(|&x| x != 0) {
                assert_eq!(fetched, st.instances, "draw {i} {:?}: every instance fetched through a stream", st.divs);
            }
        } else if st.divs.iter().any(|&x| x > 1) {
            assert_eq!(d.len(), st.instances, "draw {i} {:?}: split per instance without the feature", st.divs);
        }
        out.push((d.to_vec(), h.to_vec()));
    }
    out
}

/// The per-instance streams of the draw's last own chunk, by register.
#[cfg(feature = "pvr-instance-divisor")]
fn per_instance(h: &Hw) -> Vec<Stream> {
    let c = own(h).pop().expect("a chunk");
    let mut v: Vec<Stream> = c.vertex.streams.iter().filter(|s| s.per_instance == 1).cloned().collect();
    v.sort_by_key(|s| s.dst_reg);
    v
}

/// The divisors of a draw's per-instance streams, by register.
#[cfg(feature = "pvr-instance-divisor")]
fn stream_divs(h: &Hw) -> Vec<u32> {
    per_instance(h).iter().map(|s| s.divisor).collect()
}

/// The table draws of each GL draw (no-feature arm).
#[cfg(not(feature = "pvr-instance-divisor"))]
fn counts(r: &[(Vec<TableRec>, Vec<Hw>)]) -> Vec<usize> {
    r.iter().map(|x| x.0.len()).collect()
}

/* ---- the tests ----------------------------------------------------------------- */

/// (1) One VAO: divisor 2, then glVertexAttribDivisor to 3 on every array.
#[test]
fn a_one_vao_divisor_2_then_3() {
    let mut sc = Scene::new(vec![VaoSpec { divs: [2, 2, 2], groups: SEPARATE }]);
    sc.draw(0, 7);
    for k in 1..=3 {
        sc.set_div(0, k, 3);
    }
    sc.draw(0, 7);
    sc.draw(0, 10);
    let r = check_all(&mut sc);
    #[cfg(feature = "pvr-instance-divisor")]
    {
        assert_eq!(stream_divs(&r[0].1[0]), [2, 2, 2]);
        assert_eq!(stream_divs(&r[1].1[0]), [3, 3, 3]);
        assert_eq!(stream_divs(&r[2].1[0]), [3, 3, 3]);
    }
    #[cfg(not(feature = "pvr-instance-divisor"))]
    assert_eq!(counts(&r), [7, 7, 10]);
}

/// (2) Two VAOs with different divisors, alternated over four draws.
#[test]
fn b_two_vaos_alternated() {
    let mut sc =
        Scene::new(vec![VaoSpec { divs: [2, 2, 2], groups: SEPARATE }, VaoSpec { divs: [4, 3, 2], groups: SEPARATE }]);
    for (v, n) in [(0, 7), (1, 9), (0, 5), (1, 8)] {
        sc.draw(v, n);
    }
    let r = check_all(&mut sc);
    #[cfg(feature = "pvr-instance-divisor")]
    {
        let got: Vec<Vec<u32>> = r.iter().map(|x| stream_divs(&x.1[0])).collect();
        assert_eq!(got, [vec![2, 2, 2], vec![4, 3, 2], vec![2, 2, 2], vec![4, 3, 2]]);
    }
    #[cfg(not(feature = "pvr-instance-divisor"))]
    assert_eq!(counts(&r), [7, 9, 5, 8]);
}

/// (3) Divisor 0, 1, 0 on attribute 1 (arrays 2 and 3 keep divisor 2): the
/// attribute is a vertex stream, an instance stream, a vertex stream again.
#[test]
fn c_divisor_0_1_0_on_one_attribute() {
    let mut sc = Scene::new(vec![VaoSpec { divs: [0, 2, 2], groups: SEPARATE }]);
    sc.draw(0, 5);
    sc.set_div(0, 1, 1);
    sc.draw(0, 5);
    sc.set_div(0, 1, 0);
    sc.draw(0, 5);
    let r = check_all(&mut sc);
    #[cfg(feature = "pvr-instance-divisor")]
    {
        assert_eq!(stream_divs(&r[0].1[0]), [2, 2]);
        assert_eq!(stream_divs(&r[1].1[0]), [1, 2, 2]);
        assert_eq!(stream_divs(&r[2].1[0]), [2, 2]);
    }
    #[cfg(not(feature = "pvr-instance-divisor"))]
    assert_eq!(counts(&r), [5, 5, 5]);
}

/// (4) Arrays 1 and 2 share a buffer and the same divisor 3: the back end
/// may coalesce them. After glVertexAttribDivisor(2, 2) they must be two
/// streams, one per divisor; arrays 1 and 3 keep 3.
#[test]
fn d_a_divisor_change_splits_a_coalesced_pair() {
    let mut sc = Scene::new(vec![VaoSpec { divs: [3, 3, 3], groups: &[&[1, 2], &[3]] }]);
    sc.draw(0, 12);
    sc.set_div(0, 2, 2);
    sc.draw(0, 12);
    sc.set_div(0, 2, 3);
    sc.draw(0, 12);
    let r = check_all(&mut sc);
    #[cfg(feature = "pvr-instance-divisor")]
    {
        let first = per_instance(&r[0].1[0]);
        assert!(first.iter().all(|s| s.divisor == 3), "{first:?}");
        assert_eq!(first.iter().map(|s| s.dma_size).sum::<u32>(), 48, "{first:?}");
        let second = per_instance(&r[1].1[0]);
        assert_eq!(second.iter().map(|s| s.divisor).collect::<Vec<_>>(), [3, 2, 3], "one stream a divisor: {second:?}");
        let third = per_instance(&r[2].1[0]);
        assert!(third.iter().all(|s| s.divisor == 3), "{third:?}");
        assert_eq!(third.iter().map(|s| s.dma_size).sum::<u32>(), 48, "{third:?}");
    }
    #[cfg(not(feature = "pvr-instance-divisor"))]
    assert_eq!(counts(&r), [12, 12, 12]);
}
