// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A host draw of a 16384-byte uniform block on the PowerVR build: plan
//! #378's acceptance c4 ("a host draw reads a full 16384-byte block at its
//! first and last dword"), item `ubo-backend`.
//!
//! Design: docs/notes/pvr-ubo-memory-load.md §8.5 and §9. The compiler
//! reads block members with `ld` from the addresses in shared-register pairs
//! it names (from `ubo_addr_off1 - 1` on): first the pair of the stage's
//! flat array, then one pair per uniform block of the stage. Per draw the
//! back end DMAs the array's default prefix (`uniform_sh_dwords`) into the
//! shared registers and writes the pairs with one more DMA kick: the
//! array's snapshot in the GENERAL arena, and for each block the bound
//! buffer range itself (issue #29062: no CPU copy of the block's bytes).
//!
//! The draws go through the REAL GL core and PowerVR back end on a platform
//! written here (as tests/es3_pvr_instanceid.rs: GPU memory is host memory,
//! the C generators are stand-ins). The common-store DMA stand-in records
//! every kick and does what the PDS would: it copies each kick's source
//! dwords into a shared-register file. The vertex program then runs in
//! `usc_exec` over that file, with the allocations the pairs point into as
//! `ld`'s memory, as they are before the frame ends. So "the reads resolve
//! to the right bytes" is what the compiled program computes, not an
//! address formula of the test's. The expected values come from the std140
//! rules, written out in each case.
//!
//! The 16384-byte block is `vec4 a[255]; b[255]; c[255]; d[255]; e[4];`
//! (4096 dwords; reflect.rs `fit_u8` caps an array at 255 elements). Buffer
//! dword k holds 0xA5000000 | k. Two default ints, `ia` and `ie`, declared
//! before the block, are the run-time indices and stay in the shared
//! registers.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_ubo_draw_16k
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-powervr",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
/* the stand-ins take the C generators' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use yakogl::backend::{GlesDraw, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::render::{PvrRenderKick, PvrRenderStatic};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_QUERY_RENDER_STATIC};
use yakogl::pvr::backend::*;
use yakogl::pvr::ffi::*;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT};

mod usc_exec;

/* ---- the platform ------------------------------------------------------------ */

/* The PowerVR's heap layout (src/pvr/backend.rs, HEAP_*_BASE). */
const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];

/// The USC's shared registers (chain.rs `LIMITS.shared`).
const SHARED_REGS: usize = 2048;

struct Alloc {
    /// u64 backing: every u32 view of it is aligned.
    mem: Box<[u64]>,
    size: usize,
}

/// One common-store DMA program the back end built: its kicks
/// `(address, dwords, dest_offset)` and the shared-register file they fill
/// (unwritten registers read as `UNWRITTEN`). The memory the pairs point
/// into is read when a test checks it ([`regions`]), not here: a buffer
/// written after the draw was recorded must not change what the draw reads.
#[derive(Clone)]
struct Dma {
    kicks: Vec<(u64, u32, u32)>,
    shared: Vec<u32>,
}

#[derive(Default)]
struct Platform {
    bump: [u64; 3],
    allocs: BTreeMap<u64, Alloc>,
    fence: i64,
    dmas: Vec<Dma>,
    /// `usc_common_size_bytes` of every vertex-stage PDS state.
    vs_common_bytes: Vec<u32>,
    log: Vec<String>,
}

const UNWRITTEN: u32 = 0xDEAD_5EED;

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The allocation holding device address `gpu`: (its base, its dwords).
fn alloc_of(p: &Platform, gpu: u64) -> Option<(u64, &[u32])> {
    let (&base, a) = p.allocs.range(..=gpu).next_back()?;
    if gpu - base >= a.size as u64 {
        return None;
    }
    // SAFETY: u64 backing of `size` bytes; read as dwords.
    Some((base, unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, a.size / 4) }))
}

/// `n` dwords at device address `gpu`.
fn words(p: &Platform, gpu: u64, n: usize) -> Vec<u32> {
    let (base, w) = alloc_of(p, gpu).unwrap_or_else(|| panic!("a DMA source 0x{gpu:x} outside every allocation"));
    let at = ((gpu - base) / 4) as usize;
    assert!(at + n <= w.len(), "a DMA of {n} dwords at 0x{gpu:x} runs past its allocation");
    w[at..at + n].to_vec()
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
    with_platform(|p| p.vs_common_bytes.push(ps.usc_common_size_bytes));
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
    // SAFETY: the backend's streams, buffers (8 data words a stream + 10,
    // n + 5 code words) and record.
    unsafe {
        core::ptr::copy_nonoverlapping([0x7E70_0000, 0, 0].as_ptr(), data_out, 3);
        for i in 0..n {
            let s = *streams.add(i);
            let w = [s.address as u32, (s.address >> 32) as u32, s.stride, s.dma_size, s.dst_reg, s.per_instance, 0, 0];
            core::ptr::copy_nonoverlapping(w.as_ptr(), data_out.add(3 + 8 * i), 8);
        }
        for i in 0..n + 2 {
            *code_out.add(i) = 0x7C00_0000 | i as u32;
        }
        *info = PvrPdsRenderVertexInfo {
            data_size_dw: 3 + 8 * n as u32,
            code_size_dw: n as u32 + 2,
            temps_used: 1,
            ..Default::default()
        };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_coeff_program(
    uses_w: i32,
    uses_z: i32,
    uses_pntc: i32,
    varyings: *const PvrPdsCoeffVarying,
    num_varyings: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsCoeffInfo,
) -> i32 {
    let n = num_varyings as usize;
    let mut data = vec![0u32, uses_w as u32, uses_z as u32, uses_pntc as u32];
    for i in 0..n {
        // SAFETY: the backend passes num_varyings records.
        let v = unsafe { *varyings.add(i) };
        data.extend([v.components, v.interp, v.vtxout_off]);
    }
    let code = [0xC0DE_0000 | num_varyings, 0xC0DE_FFFF];
    data[0] = 0xC0EF_0000 | (data.len() + code.len()) as u32;
    // SAFETY: the backend's buffers and record.
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), data_out, data.len());
        core::ptr::copy_nonoverlapping(code.as_ptr(), code_out, code.len());
        *info = PvrPdsCoeffInfo {
            data_size_dw: data.len() as u32,
            code_size_dw: code.len() as u32,
            coeff_dwords: 4 * num_varyings,
            pds_varyingsize: num_varyings + 1,
            usc_varyingsize: num_varyings + 2,
        };
    }
    0
}

/// The common-store DMA program: its words are its kicks, and it records
/// what the PDS would do with them ([`Dma`]): each kick's source dwords,
/// read from the platform's memory now, into the shared-register file at
/// its `dest_offset`.
#[no_mangle]
unsafe extern "C" fn pvr_pds_render_dma_program(
    kicks: *const PvrPdsDmaKick,
    num_kicks: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderColorUploadInfo,
) -> i32 {
    // SAFETY: the backend's kicks.
    let ks: Vec<PvrPdsDmaKick> = (0..num_kicks as usize).map(|i| unsafe { *kicks.add(i) }).collect();
    with_platform(|p| {
        let mut shared = vec![UNWRITTEN; SHARED_REGS];
        for k in &ks {
            let src = words(p, k.address, k.dwords as usize);
            let at = k.dest_offset as usize;
            assert!(at + src.len() <= SHARED_REGS, "a kick writes past sh{SHARED_REGS}: {} at {at}", src.len());
            shared[at..at + src.len()].copy_from_slice(&src);
        }
        p.dmas.push(Dma { kicks: ks.iter().map(|k| (k.address, k.dwords, k.dest_offset)).collect(), shared });
    });
    // SAFETY: the backend's buffers and record.
    unsafe {
        for (i, k) in ks.iter().enumerate() {
            core::ptr::copy_nonoverlapping(
                [k.address as u32, k.dwords, k.dest_offset].as_ptr(),
                data_out.add(3 * i),
                3,
            );
            *code_out.add(i) = 0xD0A0_0000 | i as u32;
        }
        *code_out.add(ks.len()) = 0;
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

/* ---- the wrapper back end: what each draw handed over ------------------------- */

/// Each draw the PowerVR back end saw: its vertex record and its return code.
#[derive(Clone, Copy)]
struct Drawn {
    vs: *const ShcShader,
    rc: i32,
    /// The FS uniform array the core handed over.
    fs_uniform_cpu: usize,
    fs_uniform_dwords: u16,
}
// SAFETY: the records are the linked programs', which the tests never
// delete; the lock serialises every use.
unsafe impl Send for Drawn {}

static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

unsafe extern "C" fn wrap_draw(d: *const GlesDraw) -> i32 {
    let real = yakogl_backend_pvr.draw.expect("the PowerVR back end draws");
    // SAFETY: the core's draw, for the call.
    let rc = unsafe { real(d) };
    // SAFETY: as above.
    let d = unsafe { &*d };
    let (fs_uniform_cpu, fs_uniform_dwords) = (d.fs_uniform_cpu as usize, d.fs_uniform_dwords);
    DRAWN.lock().unwrap().push(Drawn { vs: d.vs, rc, fs_uniform_cpu, fs_uniform_dwords });
    rc
}

fn wrapper() -> &'static YakoglBackend {
    static ONCE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *ONCE.get_or_init(|| {
        // SAFETY: a bitwise copy of a table of plain data and fn pointers.
        let mut b: YakoglBackend = unsafe { core::ptr::read(&yakogl_backend_pvr) };
        b.draw = Some(wrap_draw);
        Box::leak(Box::new(b)) as *const YakoglBackend as usize
    });
    // SAFETY: leaked above, never freed.
    unsafe { &*(p as *const YakoglBackend) }
}

/* ---- context, shaders, draws -------------------------------------------------- */

static LOCK: Mutex<()> = Mutex::new(());

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

/// The context, after the previous test's frame has finished (a test reads
/// the memory of its draws before the frame ends, and does not end it).
fn context() -> MutexGuard<'static, ()> {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: statics; the lock serialises every GL call of the file.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(osal());
            yakogl::backend::g_backend = wrapper();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            let ctx = context::gl_context_create(64, 48);
            assert!(!ctx.is_null(), "{:?}", logs());
            context::gl_context_set_current(ctx);
        });
        glFinish();
    }
    with_platform(|p| {
        p.dmas.clear();
        p.vs_common_bytes.clear();
    });
    DRAWN.lock().unwrap().clear();
    g
}

/// The 16384-byte std140 block: 4 * 255 + 4 = 1024 vec4.
const BLOCK_16K: &str =
    "layout(std140) uniform B { vec4 a[255]; vec4 b[255]; vec4 c[255]; vec4 d[255]; vec4 e[4]; };\n";
/// A 256-byte block (16 vec4).
const BLOCK_256: &str = "layout(std140) uniform B { vec4 a[16]; };\n";
/// The run-time indices, default uniforms declared before the block.
const INDICES: &str = "uniform int ia;\nuniform int ie;\n";

/// A vertex stage over `decls` (default uniforms and blocks) that puts the
/// four float expressions `reads` in gl_Position (`p` is 0 at every vertex,
/// so each output is the value read, bit for bit).
fn vs_reads(decls: &str, reads: [&str; 4]) -> String {
    let [x, y, z, w] = reads;
    format!(
        "#version 300 es\nin vec4 p;\nstruct S {{ vec3 a; float b; ivec2 c; }};\n{decls}\
         void main() {{ gl_Position = p + vec4({x}, {y}, {z}, {w}); }}\n"
    )
}

/// The first and last dword of the 16384-byte block at constant indices
/// (x, y), and at the run-time indices `a[ia].x`, `e[ie].w` (z, w).
fn vs_16k() -> String {
    vs_reads(&format!("{INDICES}{BLOCK_16K}"), ["a[0].x", "e[3].w", "a[ia].x", "e[ie].w"])
}
fn fs_16k() -> String {
    format!(
        "#version 300 es\nprecision highp float;\n{INDICES}{BLOCK_16K}out vec4 o;\n\
         void main() {{ o = vec4(a[0].x, e[3].w, a[ia].x, e[ie].w); }}\n"
    )
}

const VS_PLAIN: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS_PLAIN: &str = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";

fn pat(k: usize) -> u32 {
    0xA500_0000 | k as u32
}

/// `n` buffer dwords of the pattern: dword k holds `pat(k)`.
fn pattern(n: usize) -> Vec<u32> {
    (0..n).map(pat).collect()
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = std::ffi::CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        glShaderSource(s, 1, &c.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut info = [0 as c_char; 512];
        glGetShaderInfoLog(s, info.len() as GLsizei, core::ptr::null_mut(), info.as_mut_ptr());
        assert_eq!(ok, 1, "compile failed: {:?}\n{text}", CStr::from_ptr(info.as_ptr()));
        s
    }
}

fn link(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut info = [0 as c_char; 512];
        glGetProgramInfoLog(p, info.len() as GLsizei, core::ptr::null_mut(), info.as_mut_ptr());
        assert_eq!(ok, 1, "link failed: {:?}", CStr::from_ptr(info.as_ptr()));
        glUseProgram(p);
        p
    }
}

/// A uniform buffer holding `words`.
fn buffer(words: &[u32]) -> GLuint {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    // SAFETY: plain GL calls; the bytes outlive the call.
    unsafe {
        let mut ub = 0;
        glGenBuffers(1, &mut ub);
        glBindBuffer(GL_UNIFORM_BUFFER, ub);
        glBufferData(GL_UNIFORM_BUFFER, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
        ub
    }
}

/// Block `name` of `prog` at binding point `binding`.
fn block_binding(prog: GLuint, name: &CStr, binding: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        let idx = glGetUniformBlockIndex(prog, name.as_ptr());
        assert_ne!(idx, GL_INVALID_INDEX, "the program has block {name:?}");
        glUniformBlockBinding(prog, idx, binding);
    }
}

fn set_int(prog: GLuint, name: &CStr, v: GLint) {
    // SAFETY: plain GL calls.
    unsafe { glUniform1i(glGetUniformLocation(prog, name.as_ptr()), v) };
}

/// The device address of buffer `ub`'s storage now.
fn buffer_gpu(ub: GLuint) -> u64 {
    context::current().expect("a current context").buffer_ref(ub).expect("a buffer").mem.gpu
}

/// One triangle with the bound program, `p` = 0 at every vertex, the frame
/// left open; checks the GL error and the back end's return code and gives
/// the draw's vertex record.
fn draw_triangle(prog: GLuint) -> &'static ShcShader {
    static ZERO: [f32; 12] = [0.0; 12];
    // SAFETY: plain GL calls; the array is static.
    let e = unsafe {
        let loc = glGetAttribLocation(prog, c"p".as_ptr());
        assert!(loc >= 0, "the program reads p");
        glVertexAttribPointer(loc as GLuint, 4, GL_FLOAT, 0, 0, ZERO.as_ptr() as *const c_void);
        glEnableVertexAttribArray(loc as GLuint);
        while glGetError() != GL_NO_ERROR {}
        glDrawArrays(GL_TRIANGLES, 0, 3);
        let e = glGetError();
        glDisableVertexAttribArray(loc as GLuint);
        e
    };
    assert_eq!(e, GL_NO_ERROR, "{:?}", logs());
    let d = *DRAWN.lock().unwrap().last().expect("the draw reached the back end");
    assert_eq!(d.rc, 0, "the back end recorded the draw: {:?}", logs());
    // SAFETY: the linked program's record, which the tests never delete.
    unsafe { &*d.vs }
}

/// `name`'s dword offset in the stage's flat array (the record's uniform
/// table).
fn dword_off(sh: &ShcShader, name: &str) -> usize {
    let us = sh.uniform_table();
    let i = (0..us.len())
        .find(|&k| yakogl::shaderc::uniform_row_name(sh, k) == name.as_bytes())
        .unwrap_or_else(|| panic!("no uniform {name}"));
    us[i].dword_off as usize
}

/// A stage's pair table: its first register (the record's
/// `ubo_addr_off1 - 1`), its block count and the default prefix the shared
/// registers hold.
#[derive(Clone, Copy, Debug)]
struct Table {
    lo: u32,
    blocks: u32,
    prefix: u32,
}

fn table_of(sh: &ShcShader) -> Table {
    let r = yakogl::shaderc::online::backend::pvr_ubo_record(sh).expect("a stage that declares a block has a record");
    assert_ne!(r.ubo_addr_off1, 0, "a stage that declares a block carries the pairs");
    Table { lo: u32::from(r.ubo_addr_off1) - 1, blocks: u32::from(r.blocks), prefix: u32::from(sh.uniform_sh_dwords) }
}

/// The common-store DMA programs that wrote `t`'s pairs, in draw order:
/// each with one kick of the whole table (the array's pair and one pair per
/// block) at its first register.
fn table_dmas(t: Table) -> Vec<Dma> {
    let dmas = with_platform(|p| p.dmas.clone());
    let n = 2 + 2 * t.blocks;
    let out: Vec<Dma> = dmas.iter().filter(|d| d.kicks.iter().any(|k| k.1 == n && k.2 == t.lo)).cloned().collect();
    assert!(
        !out.is_empty(),
        "no DMA program writes the {n}-dword table at sh{}: {:?}",
        t.lo,
        dmas.iter().map(|d| &d.kicks).collect::<Vec<_>>()
    );
    out
}

/// The one DMA program of the one draw with table `t`.
fn the_dma(t: Table) -> Dma {
    let ds = table_dmas(t);
    assert_eq!(ds.len(), 1, "one DMA program writes the pairs: {:?}", ds.iter().map(|d| &d.kicks).collect::<Vec<_>>());
    ds[0].clone()
}

/// Pair `k` of the table: 0 the flat array's snapshot, 1 + b block b's range.
fn pair(d: &Dma, t: Table, k: u32) -> u64 {
    let at = (t.lo + 2 * k) as usize;
    d.shared[at] as u64 | (d.shared[at + 1] as u64) << 32
}

/// Block `b`'s pair: dword-aligned and inside the GENERAL heap, where the
/// buffers and the arena live.
fn block_pair(d: &Dma, t: Table, b: u32) -> u64 {
    assert!(b < t.blocks, "block {b} of {}", t.blocks);
    let v = pair(d, t, 1 + b);
    assert_eq!(v & 3, 0, "block {b}'s pair 0x{v:x} is dword-aligned");
    assert!((HEAP_GENERAL_BASE..HEAP_PDS_BASE).contains(&v), "block {b}'s pair 0x{v:x} points into the GENERAL heap");
    v
}

/// The dword at device address `addr`, as the memory holds it now.
fn mem_word(addr: u64) -> u32 {
    with_platform(|p| {
        let (base, w) = alloc_of(p, addr).unwrap_or_else(|| panic!("0x{addr:x} is in no allocation"));
        w[((addr - base) / 4) as usize]
    })
}

/// The allocations the table's pairs point into, as they are now: `ld`'s
/// memory.
fn regions(d: &Dma, t: Table) -> Vec<(u64, Vec<u32>)> {
    let mut out: Vec<(u64, Vec<u32>)> = Vec::new();
    with_platform(|p| {
        for k in 0..=t.blocks {
            let v = pair(d, t, k);
            if let Some((base, w)) = alloc_of(p, v) {
                if !out.iter().any(|r| r.0 == base) {
                    out.push((base, w.to_vec()));
                }
            }
        }
    });
    out
}

/// The vertex program over the shared registers the DMA filled and the
/// memory its pairs point into: gl_Position's four dwords.
fn run_vs(sh: &ShcShader, d: &Dma, t: Table) -> [u32; 4] {
    let image: Vec<u8> = sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut inp = usc_exec::Inputs::new(1);
    inp.shared = d.shared.clone();
    inp.vtxin = vec![0; 128];
    inp.mem = regions(d, t);
    let out =
        usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("the vertex program does not run: {e}"));
    core::array::from_fn(|i| *out.get(&(i as u32)).unwrap_or_else(|| panic!("no vertex output {i}: {out:?}")))
}

/// The shared-register DMA carries the default prefix and the pairs but no
/// block dword: fewer dwords than one 16384-byte block, and no four
/// pattern dwords in a row.
fn assert_no_block_in_shared(d: &Dma, t: Table) {
    let total: u32 = d.kicks.iter().map(|k| k.1).sum();
    assert!(total < 4096, "the shared-register DMA carries {total} dwords: {:?}", d.kicks);
    assert!(
        !d.shared.windows(4).any(|w| w.iter().enumerate().all(|(i, &x)| x == pat(i))),
        "the block's first dwords reached the shared registers"
    );
    assert!(
        t.prefix == 0 || d.kicks.iter().any(|k| k.1 == t.prefix && k.2 == 0),
        "one kick is the {}-dword default prefix: {:?}",
        t.prefix,
        d.kicks
    );
}

fn f(v: f32) -> u32 {
    v.to_bits()
}

/* ---- the 16384-byte block -------------------------------------------------- */

/// The vertex stage reads dword 0 and dword 4095 of a 16384-byte block by
/// constant and by run-time index: the draw records with no error, its
/// shared-register DMA holds the default prefix and the pairs but no block
/// dword, the block's pair is the bound buffer itself, and the program, run
/// over those registers and that memory, puts dword 0 and 4095 in
/// gl_Position.
#[test]
fn vertex_stage_reads_the_first_and_last_dword_of_a_16384_byte_block() {
    let _g = context();
    let prog = link(&vs_16k(), FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ia", 0);
    set_int(prog, c"ie", 3);
    let sh = draw_triangle(prog);
    let t = table_of(sh);
    assert_eq!(t.blocks, 1, "one block");
    let d = the_dma(t);
    assert_no_block_in_shared(&d, t);
    assert_eq!(block_pair(&d, t, 0), buffer_gpu(ub), "the block's pair is the buffer's storage");
    let common = with_platform(|p| p.vs_common_bytes.clone());
    assert!(
        common.iter().any(|&c| c >= 4 * (t.lo + 2 + 2 * t.blocks) && (c as usize) <= 4 * SHARED_REGS),
        "the vertex common store covers the pairs and fits: {common:?}"
    );
    assert_eq!(run_vs(sh, &d, t), [pat(0), pat(4095), pat(0), pat(4095)], "a[0].x, e[3].w, a[ia].x, e[ie].w");
}

/// The same block in the fragment stage: the fragment DMA program carries
/// the prefix and the pairs, not the block, and the block's pair is the
/// buffer, which holds dword 0 and 4095 at byte 0 and 16380.
#[test]
fn fragment_stage_pair_points_at_the_first_and_last_dword_of_a_16384_byte_block() {
    let _g = context();
    let prog = link(VS_PLAIN, &fs_16k());
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ie", 3);
    draw_triangle(prog);
    let fs = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    let sh: &'static mut ShcShader = Box::leak(Box::new(ShcShader::ZERO));
    let mut log = [0 as c_char; 512];
    let src = format!("{}\0", fs_16k());
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    assert_eq!(unsafe { fs(SHC_STAGE_FRAGMENT, src.as_ptr() as *const c_char, sh, log.as_mut_ptr(), log.len()) }, 0);
    let t = table_of(sh);
    let d = the_dma(t);
    assert_no_block_in_shared(&d, t);
    let b = block_pair(&d, t, 0);
    assert_eq!(b, buffer_gpu(ub), "the block's pair is the buffer's storage");
    assert_eq!((mem_word(b), mem_word(b + 16380)), (pat(0), pat(4095)));
    let ie = dword_off(sh, "ie");
    assert!(ie < t.prefix as usize, "the run-time index is in the shared prefix");
    assert_eq!(d.shared[ie], 3, "ie in the shared prefix");
}

/// A default uniform declared after the block lies past the shared prefix:
/// the code reads it from the flat array's snapshot, through the array's
/// pair, and indexes the block with it.
#[test]
fn a_default_past_the_prefix_is_read_from_the_array_snapshot() {
    let _g = context();
    let vs = vs_reads(&format!("{BLOCK_16K}uniform int ib;\n"), ["a[ib].y", "e[3].w", "float(ib)", "0.0"]);
    let prog = link(&vs, FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ib", 7);
    let sh = draw_triangle(prog);
    let t = table_of(sh);
    let d = the_dma(t);
    let ib = dword_off(sh, "ib");
    assert!(ib >= t.prefix as usize, "ib (dword {ib}) is past the {}-dword prefix", t.prefix);
    let snap = pair(&d, t, 0);
    assert!((HEAP_GENERAL_BASE..HEAP_PDS_BASE).contains(&snap), "the array's pair 0x{snap:x} is a snapshot");
    assert_eq!(mem_word(snap + 4 * ib as u64), 7, "the snapshot holds ib");
    assert_eq!(run_vs(sh, &d, t), [pat(4 * 7 + 1), pat(4095), f(7.0), 0]);
}

/// A stage that declares the 16384-byte block and reads none of it (the
/// planner's case: a block declared in both stages, read in one): the
/// pairs are laid out all the same, the shared-register DMA carries no
/// block dword, and the defaults before the block still reach the program
/// through the shared prefix.
#[test]
fn a_stage_that_declares_a_block_it_never_reads_keeps_only_its_default_prefix_in_shared_registers() {
    let _g = context();
    let vs = vs_reads(&format!("{INDICES}{BLOCK_16K}"), ["float(ia)", "float(ie)", "0.0", "0.0"]);
    let prog = link(&vs, FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ia", 0);
    set_int(prog, c"ie", 3);
    let sh = draw_triangle(prog);
    let t = table_of(sh);
    assert_eq!(t.prefix, 2, "ia and ie, declared before the block");
    let d = the_dma(t);
    assert_no_block_in_shared(&d, t);
    assert_eq!(block_pair(&d, t, 0), buffer_gpu(ub));
    assert_eq!(run_vs(sh, &d, t), [f(0.0), f(3.0), 0, 0]);
}

/// A program without uniform blocks is as before: one uniform kick of the
/// whole array, no pair.
#[test]
fn a_default_only_program_dmas_its_whole_array_and_no_pair() {
    let _g = context();
    let vs = "#version 300 es\nin vec4 p;\nuniform vec4 u[3];\nvoid main() { gl_Position = p + u[0] + u[2]; }\n";
    let prog = link(vs, FS_PLAIN);
    let sh = draw_triangle(prog);
    assert_eq!(yakogl::shaderc::online::backend::pvr_ubo_addr_off1(sh), 0, "no ld, no pair");
    let dmas = with_platform(|p| p.dmas.clone());
    let n = sh.uniform_dwords as u32;
    let vs_dma: Vec<&Dma> = dmas.iter().filter(|d| d.kicks.iter().any(|k| k.1 == n && k.2 == 0)).collect();
    assert_eq!(
        vs_dma.len(),
        1,
        "one DMA program takes the {n}-dword array: {:?}",
        dmas.iter().map(|d| &d.kicks).collect::<Vec<_>>()
    );
    assert_eq!(vs_dma[0].kicks.len(), 1, "one kick, the whole array, no pair: {:?}", vs_dma[0].kicks);
    assert_eq!(&vs_dma[0].shared[..12], &[0; 12], "u[0..3] as the core holds them (unset: zero)");
}

/// Each draw's uniform arrays reach the program from the host arrays: the
/// back end snapshots them into the frame's arena, so the GL core copies
/// nothing into the program's GPU buffer (on the AM62P a write to memory
/// mapped non-cacheable and a cache flush, every draw; issue #29264). Two
/// draws with other values each DMA their own.
#[test]
fn a_draws_uniforms_go_from_the_host_array_to_the_snapshot_only() {
    let _g = context();
    let vs = "#version 300 es\nin vec4 p;\nuniform vec4 u[3];\nvoid main() { gl_Position = p + u[0] + u[2]; }\n";
    let prog = link(vs, FS_PLAIN);
    // SAFETY: plain GL call.
    let loc = unsafe { glGetUniformLocation(prog, c"u".as_ptr()) };
    for (k, base) in [1.0f32, 100.0].into_iter().enumerate() {
        let v: Vec<f32> = (0..12).map(|i| base + i as f32).collect();
        // SAFETY: plain GL calls; `v` holds three vec4s.
        unsafe {
            glUseProgram(prog);
            glUniform4fv(loc, 3, v.as_ptr());
        }
        let uploads = uniform_uploads();
        let sh = draw_triangle(prog);
        assert_eq!(uniform_uploads().wrapping_sub(uploads), 0, "draw {k}: no copy into the program's GPU buffer");
        let n = sh.uniform_dwords as u32;
        let dmas = with_platform(|p| p.dmas.clone());
        let vs_dma: Vec<&Dma> = dmas.iter().filter(|d| d.kicks.iter().any(|k| k.1 == n && k.2 == 0)).collect();
        assert_eq!(vs_dma.len(), k + 1, "one DMA of the array a draw");
        let want: Vec<u32> = v.iter().map(|x| x.to_bits()).collect();
        assert_eq!(&vs_dma[k].shared[..12], &want[..], "draw {k}: u[0..3] as set");
    }
}

/* ---- issue #29062: the block is read where it is ------------------------------ */

/// Mapbox's line program has a 16384-byte block (`vec4 properties[1024]`).
/// Each of its draws cost 2.5 ms of CPU on the AM62P: the GL core copied
/// the block word by word from the buffer (mapped non-cacheable there) into
/// the stage array at every draw (`program::copy_block_member`). Three
/// draws of such a program copy no block word on the CPU.
#[test]
fn three_draws_of_a_16384_byte_block_copy_no_block_word_on_the_cpu() {
    let _g = context();
    let vs = "#version 300 es\nin vec4 p;\nuniform int i;\n\
              layout(std140) uniform Big { vec4 v[1024]; };\n\
              void main() { gl_Position = p + vec4(v[0].x, v[1023].w, v[i].y, 0.0); }\n";
    let prog = link(vs, FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"Big", 0);
    let before = block_words_copied();
    for _ in 0..3 {
        draw_triangle(prog);
    }
    assert_eq!(DRAWN.lock().unwrap().len(), 3, "three draws reached the back end");
    assert_eq!(block_words_copied().wrapping_sub(before), 0, "block words the CPU copied in three draws");
}

/// glBufferSubData between two draws of one frame: the first draw still
/// reads the old bytes, the second the new ones. The draw stamps the buffer
/// (`draw_stamp`), so the write finds a pending kick and moves the buffer
/// to new storage (`buffer::writable`); the old storage stays until the
/// frame's kick completes.
#[test]
fn a_buffer_sub_data_between_two_draws_leaves_the_first_draw_its_bytes() {
    let _g = context();
    let prog = link(&vs_16k(), FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ia", 0);
    set_int(prog, c"ie", 3);
    let sh = draw_triangle(prog);
    let (first, last) = (0x1111_1111u32, 0x2222_2222u32);
    // SAFETY: plain GL calls; the words outlive the calls.
    unsafe {
        glBindBuffer(GL_UNIFORM_BUFFER, ub);
        glBufferSubData(GL_UNIFORM_BUFFER, 0, 4, (&first as *const u32).cast());
        glBufferSubData(GL_UNIFORM_BUFFER, 16380, 4, (&last as *const u32).cast());
    }
    draw_triangle(prog);
    let t = table_of(sh);
    let ds = table_dmas(t);
    assert_eq!(ds.len(), 2, "two draws, two tables");
    let (b1, b2) = (block_pair(&ds[0], t, 0), block_pair(&ds[1], t, 0));
    assert_ne!(b1, b2, "the write moved the buffer to new storage");
    assert_eq!(b2, buffer_gpu(ub), "the second draw reads the buffer's new storage");
    assert_eq!(run_vs(sh, &ds[0], t), [pat(0), pat(4095), pat(0), pat(4095)], "the first draw: the old bytes");
    assert_eq!(run_vs(sh, &ds[1], t), [first, last, first, last], "the second draw: the new bytes");
}

/// Reads of one block member: the member's declaration in block B after a
/// `uint mk` (byte 0), four reads, and the byte offsets the std140 rules
/// give for them.
struct Reads {
    name: &'static str,
    decl: &'static str,
    reads: [&'static str; 4],
    bytes: [u32; 4],
}

/// The std140 byte of element [c][r] of a matrix at byte `at`: a column
/// (column_major) or a row (row_major) is 16 bytes, whatever its size.
fn cm(at: u32, c: u32, r: u32) -> u32 {
    at + 16 * c + 4 * r
}
fn rm(at: u32, c: u32, r: u32) -> u32 {
    at + 16 * r + 4 * c
}

/// Draw each case with block B bound to a buffer of the pattern, `i` = 1:
/// the program reads the pattern dword at each std140 byte.
fn run_reads(cases: &[Reads]) {
    for c in cases {
        let _g = context();
        let decls = format!("uniform int i;\nlayout(std140) uniform B {{ uint mk; {} }};\n", c.decl);
        let prog = link(&vs_reads(&decls, c.reads), FS_PLAIN);
        let ub = buffer(&pattern(64));
        // SAFETY: plain GL call.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 1, ub) };
        block_binding(prog, c"B", 1);
        set_int(prog, c"i", 1);
        let sh = draw_triangle(prog);
        let t = table_of(sh);
        let d = the_dma(t);
        assert_eq!(block_pair(&d, t, 0), buffer_gpu(ub), "{}: in place", c.name);
        let want = c.bytes.map(|b| pat(b as usize / 4));
        assert_eq!(run_vs(sh, &d, t), want, "{}: {:?} at bytes {:?}", c.name, c.reads, c.bytes);
    }
}

/// Matrices of both majors, square and not: a row_major matrix's element
/// [c][r] is at row r, column c of the buffer.
#[test]
fn matrices_of_both_majors_read_their_std140_bytes() {
    run_reads(&[
        Reads {
            name: "column_major mat4",
            decl: "layout(column_major) mat4 m;",
            reads: ["m[1][2]", "m[3][0]", "m[0][3]", "m[2][1]"],
            bytes: [cm(16, 1, 2), cm(16, 3, 0), cm(16, 0, 3), cm(16, 2, 1)],
        },
        Reads {
            name: "row_major mat4",
            decl: "layout(row_major) mat4 m;",
            reads: ["m[1][2]", "m[3][0]", "m[0][3]", "m[2][1]"],
            bytes: [rm(16, 1, 2), rm(16, 3, 0), rm(16, 0, 3), rm(16, 2, 1)],
        },
        Reads {
            name: "column_major mat2x3",
            decl: "layout(column_major) mat2x3 m;",
            reads: ["m[1][2]", "m[0][1]", "m[1][0]", "m[0][2]"],
            bytes: [cm(16, 1, 2), cm(16, 0, 1), cm(16, 1, 0), cm(16, 0, 2)],
        },
        Reads {
            name: "row_major mat2x3",
            decl: "layout(row_major) mat2x3 m;",
            reads: ["m[1][2]", "m[0][1]", "m[1][0]", "m[0][2]"],
            bytes: [rm(16, 1, 2), rm(16, 0, 1), rm(16, 1, 0), rm(16, 0, 2)],
        },
        Reads {
            name: "column_major mat3x2",
            decl: "layout(column_major) mat3x2 m;",
            reads: ["m[2][1]", "m[1][0]", "m[0][1]", "m[2][0]"],
            bytes: [cm(16, 2, 1), cm(16, 1, 0), cm(16, 0, 1), cm(16, 2, 0)],
        },
        Reads {
            name: "row_major mat3x2",
            decl: "layout(row_major) mat3x2 m;",
            reads: ["m[2][1]", "m[1][0]", "m[0][1]", "m[2][0]"],
            bytes: [rm(16, 2, 1), rm(16, 1, 0), rm(16, 0, 1), rm(16, 2, 0)],
        },
        Reads {
            name: "column_major mat2",
            decl: "layout(column_major) mat2 m;",
            reads: ["m[1][1]", "m[0][1]", "m[1][0]", "m[0][0]"],
            bytes: [cm(16, 1, 1), cm(16, 0, 1), cm(16, 1, 0), cm(16, 0, 0)],
        },
        Reads {
            name: "row_major mat2",
            decl: "layout(row_major) mat2 m;",
            reads: ["m[1][1]", "m[0][1]", "m[1][0]", "m[0][0]"],
            bytes: [rm(16, 1, 1), rm(16, 0, 1), rm(16, 1, 0), rm(16, 0, 0)],
        },
    ]);
}

/// Arrays read at a run-time index (`i` = 1): a float array (stride 16), an
/// array of mat3 of both majors (stride 48) and an array of structs
/// (`S { vec3 a; float b; ivec2 c; }`: a at 0, b at 12, c at 16, stride
/// 32), each next to a constant index.
#[test]
fn arrays_at_a_run_time_index_read_their_std140_bytes() {
    run_reads(&[
        Reads {
            name: "float[5]",
            decl: "float fa[5];",
            reads: ["fa[i]", "fa[4]", "fa[i + 2]", "fa[0]"],
            bytes: [16 + 16, 16 + 64, 16 + 48, 16],
        },
        Reads {
            name: "column_major mat3[3]",
            decl: "layout(column_major) mat3 ms[3];",
            reads: ["ms[i][2][1]", "ms[i][0][0]", "ms[2][1][2]", "ms[i][1][0]"],
            bytes: [cm(16 + 48, 2, 1), cm(16 + 48, 0, 0), cm(16 + 96, 1, 2), cm(16 + 48, 1, 0)],
        },
        Reads {
            name: "row_major mat3[3]",
            decl: "layout(row_major) mat3 ms[3];",
            reads: ["ms[i][2][1]", "ms[i][0][0]", "ms[2][1][2]", "ms[i][1][0]"],
            bytes: [rm(16 + 48, 2, 1), rm(16 + 48, 0, 0), rm(16 + 96, 1, 2), rm(16 + 48, 1, 0)],
        },
        Reads {
            name: "S[3]",
            decl: "S s[3];",
            reads: ["s[i].b", "s[i].a.y", "intBitsToFloat(s[i].c.y)", "s[2].a.z"],
            bytes: [16 + 32 + 12, 16 + 32 + 4, 16 + 32 + 20, 16 + 64 + 8],
        },
    ]);
}

/// Bools are any non-zero word in the buffer: 2, 7 and 1 read true, 0
/// false, as a condition, as a float and in a vector compare.
#[test]
fn bools_read_true_for_any_non_zero_word() {
    let _g = context();
    let decls = "layout(std140) uniform B { uint mk; bool b0; bool b1; bvec3 bv; };\n";
    let reads = ["b0 ? 1.0 : 0.5", "float(b1)", "float(bv.x)", "bv == bvec3(true, false, true) ? 1.0 : 0.5"];
    let prog = link(&vs_reads(decls, reads), FS_PLAIN);
    /* b0 at byte 4, b1 at 8, bv at 16 (a bvec3 is 16-aligned) */
    let mut w = pattern(8);
    (w[1], w[2], w[4], w[5], w[6]) = (2, 0, 7, 0, 1);
    let ub = buffer(&w);
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 2, ub) };
    block_binding(prog, c"B", 2);
    let sh = draw_triangle(prog);
    let t = table_of(sh);
    let d = the_dma(t);
    assert_eq!(block_pair(&d, t, 0), buffer_gpu(ub));
    assert_eq!(run_vs(sh, &d, t), [f(1.0), f(0.0), f(1.0), f(1.0)]);
}

/// A range at an offset that holds the whole block is read in place: the
/// pair is the buffer's address plus the offset.
#[test]
fn a_whole_block_range_at_an_offset_is_read_in_place() {
    let _g = context();
    let prog = link(&vs_reads(&format!("{INDICES}{BLOCK_256}"), ["a[0].x", "a[15].w", "a[ia].x", "a[ie].w"]), FS_PLAIN);
    let ub = buffer(&pattern(128));
    // SAFETY: plain GL call.
    unsafe { glBindBufferRange(GL_UNIFORM_BUFFER, 0, ub, 256, 256) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ia", 0);
    set_int(prog, c"ie", 15);
    let sh = draw_triangle(prog);
    let t = table_of(sh);
    let d = the_dma(t);
    assert_eq!(block_pair(&d, t, 0), buffer_gpu(ub) + 256, "the range itself");
    assert_eq!(run_vs(sh, &d, t), [pat(64), pat(127), pat(64), pat(127)]);
}

/// A range shorter than the block: the back end reads a copy of the range
/// followed by zeros, so a read past the range reads 0 and never leaves the
/// copy. The copy is the one place a block's bytes are copied at a draw.
#[test]
fn a_short_range_reads_zero_past_its_end() {
    let _g = context();
    let prog = link(&vs_reads(&format!("{INDICES}{BLOCK_256}"), ["a[0].x", "a[3].w", "a[4].x", "a[ie].w"]), FS_PLAIN);
    let ub = buffer(&pattern(128));
    /* 64 bytes from byte 64: a[0..4] of the block's 16 elements */
    // SAFETY: plain GL call.
    unsafe { glBindBufferRange(GL_UNIFORM_BUFFER, 0, ub, 64, 64) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ie", 15);
    let sh = draw_triangle(prog);
    let t = table_of(sh);
    let d = the_dma(t);
    let b = block_pair(&d, t, 0);
    let buf = buffer_gpu(ub);
    assert!(!(buf..buf + 512).contains(&b), "a copy, not the buffer: 0x{b:x}");
    assert_eq!((mem_word(b), mem_word(b + 60), mem_word(b + 64), mem_word(b + 252)), (pat(16), pat(31), 0, 0));
    assert_eq!(run_vs(sh, &d, t), [pat(16), pat(31), 0, 0]);
}

/// A block with no buffer bound to its binding point reads zeros.
#[test]
fn an_unbound_block_reads_zero() {
    let _g = context();
    let prog = link(&vs_reads(&format!("{INDICES}{BLOCK_256}"), ["a[0].x", "a[15].w", "a[ie].y", "1.0"]), FS_PLAIN);
    block_binding(prog, c"B", 7);
    set_int(prog, c"ie", 9);
    let sh = draw_triangle(prog);
    let t = table_of(sh);
    let d = the_dma(t);
    let b = block_pair(&d, t, 0);
    assert_eq!((mem_word(b), mem_word(b + 252)), (0, 0));
    assert_eq!(run_vs(sh, &d, t), [0, 0, 0, f(1.0)]);
}

/// Two blocks in one stage: each pair is its own buffer, in the order of
/// the stage's block table.
#[test]
fn two_blocks_read_each_from_its_own_buffer() {
    let _g = context();
    let decls = "layout(std140) uniform P { vec4 x[4]; };\nlayout(std140) uniform Q { uint q0; float q1; };\n";
    let prog = link(&vs_reads(decls, ["x[3].z", "q1", "x[0].x", "uintBitsToFloat(q0)"]), FS_PLAIN);
    let up = buffer(&pattern(16));
    /* Q's data size is 16 bytes (a std140 block rounds up to a vec4) */
    let uq = buffer(&[0x0BAD_F00D, 0x0C0F_FEE0, 0, 0]);
    // SAFETY: plain GL calls.
    unsafe {
        glBindBufferBase(GL_UNIFORM_BUFFER, 3, up);
        glBindBufferBase(GL_UNIFORM_BUFFER, 4, uq);
    }
    block_binding(prog, c"P", 3);
    block_binding(prog, c"Q", 4);
    let sh = draw_triangle(prog);
    let t = table_of(sh);
    assert_eq!(t.blocks, 2);
    let d = the_dma(t);
    let mut got = [block_pair(&d, t, 0), block_pair(&d, t, 1)];
    got.sort();
    let mut want = [buffer_gpu(up), buffer_gpu(uq)];
    want.sort();
    assert_eq!(got, want, "one pair per block, each its buffer");
    assert_eq!(run_vs(sh, &d, t), [pat(14), 0x0C0F_FEE0, pat(0), 0x0BAD_F00D]);
}

/// The fragment stage's default uniforms go from the host array too, but for
/// a block larger than the program's array (`fs_dw > fs_uniform_alloc`): the
/// draw then reads it from the program's GPU buffer, which the GL core still
/// fills. No compiled variant is that large, so the second draw shortens the
/// array's recorded length.
#[test]
fn a_fragment_block_larger_than_its_array_is_still_copied_and_read() {
    let _g = context();
    let fs = "#version 300 es\nprecision highp float;\nuniform vec4 c[3];\nout vec4 o;\n\
              void main() { o = c[0] + c[2]; }\n";
    let prog = link(VS_PLAIN, fs);
    let v: [f32; 12] = core::array::from_fn(|i| 1.0 + i as f32);
    // SAFETY: plain GL calls; `v` holds three vec4s.
    unsafe {
        glUseProgram(prog);
        glUniform4fv(glGetUniformLocation(prog, c"c".as_ptr()), 3, v.as_ptr());
    }
    let want: Vec<u32> = v.iter().map(|x| x.to_bits()).collect();
    let pg = &mut context::objects(context::current().expect("a context").group).programs[context::obj_index(prog)];
    let (array, alloc) = (pg.fs_uniforms as *const c_void, pg.fs_uniform_alloc);
    for too_large in [false, true] {
        if too_large {
            pg.fs_uniform_alloc = 8;
        }
        with_platform(|p| p.dmas.clear());
        let uploads = uniform_uploads();
        draw_triangle(prog);
        let copies = uniform_uploads().wrapping_sub(uploads);
        let d = *DRAWN.lock().unwrap().last().expect("the draw reached the back end");
        pg.fs_uniform_alloc = alloc;
        assert_eq!(copies, u32::from(too_large), "copies into the program's GPU buffer");
        assert_eq!(d.fs_uniform_cpu == array as usize, !too_large, "where the back end reads the block");
        let n = u32::from(d.fs_uniform_dwords);
        assert!(n >= 12, "the block holds c[0..3]: {n} dwords");
        let dmas = with_platform(|p| p.dmas.clone());
        let dma = dmas.iter().find(|d| d.kicks.iter().any(|k| k.1 == n && k.2 == 0)).expect("the FS uniform DMA");
        assert_eq!(&dma.shared[..12], &want[..], "c[0..3] as set (too large: {too_large})");
    }
}
