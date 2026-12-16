// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Four-target mixed render-target lists get a mixed key on the PowerVR
//! (plan #388 item fix-mixkey4; issue #313). dEQP-GLES3
//! `fragment_out.random.24`, `.67`, `.94` and `.96` ended in
//! GL_INVALID_OPERATION at es3fFragmentOutputTests.cpp:810 on the AM62P and
//! on the host model: the bit-25 mixed key carried three draw buffers, so a
//! fourth refused the draw (`REFUSE_MIX_TARGETS`). The key now carries four
//! and stays 32 bits (e8b76d364): slots 0..2 at [10:24], slot 3 at [26:30]
//! (`target_key::shc_mixed_slot_shift`), bit 31 clear. Targets past the
//! pixel's four output registers spill to tile buffers (a86d744bb,
//! `eot4_tb`, `eot4_tb2`, `eot4_tb3`); seeds 67 and 96 spill their last.
//!
//! The test encodes and decodes every four-target mix of the per-target
//! keys, pins the key of the four seeds, and draws each seed's attachment
//! shape through the GL core on the host (the real `pvr_backend_draw`, the
//! command generators and the kick stood in for, as
//! tests/es3_pvr_srgb_int_mix.rs does): no GL error, one kick of four
//! render targets, no refusal line. HOST-ONLY: nothing runs on a GPU and
//! no pixel is read back.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test pvr_multi_key_mix4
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
use yakogl::pvr::target_keys::{draw_mixed_key, draw_target_keys};
use yakogl::shaderc::ShcShader;
use yakogl::target_key::*;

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

/* ---- the seeds --------------------------------------------------------------- */

/// What a fragment output of an attachment is declared as.
#[derive(Clone, Copy)]
enum Out {
    Float,
    Int,
    Uint,
}

/// One attachment of a seed: the GL internal format, the surface the GL
/// core keeps it as, and its output type.
type Att = (GLenum, u8, Out);

/// `fragment_out.random.<n>`: the four attachments of each seed (the lists
/// of tests/es3_pvr_int_beside.rs; RGBA4 and RGB565 are RGBA8888 surfaces).
const SEEDS: &[(u32, [Att; 4])] = &[
    (
        24,
        [
            (GL_RGBA4, GLES_SURF_RGBA8888, Out::Float),
            (GL_R8UI, GLES_SURF_R8UI, Out::Uint),
            (GL_RG16I, GLES_SURF_RG16I, Out::Int),
            (GL_RG16UI, GLES_SURF_RG16UI, Out::Uint),
        ],
    ),
    (
        67,
        [
            (GL_SRGB8_ALPHA8, GLES_SURF_SRGB8_A8, Out::Float),
            (GL_RG16UI, GLES_SURF_RG16UI, Out::Uint),
            (GL_RGB10_A2UI, GLES_SURF_RGB10_A2UI, Out::Uint),
            (GL_R16I, GLES_SURF_R16I, Out::Int),
        ],
    ),
    (
        94,
        [
            (GL_RGBA8, GLES_SURF_RGBA8888, Out::Float),
            (GL_R32I, GLES_SURF_R32I, Out::Int),
            (GL_R8I, GLES_SURF_R8I, Out::Int),
            (GL_RGBA8, GLES_SURF_RGBA8888, Out::Float),
        ],
    ),
    (
        96,
        [
            (GL_R8I, GLES_SURF_R8I, Out::Int),
            (GL_RGB565, GLES_SURF_RGBA8888, Out::Float),
            (GL_RGB10_A2UI, GLES_SURF_RGB10_A2UI, Out::Uint),
            (GL_SRGB8_ALPHA8, GLES_SURF_SRGB8_A8, Out::Float),
        ],
    ),
];

fn seed_keys(atts: &[Att; 4]) -> [u32; 4] {
    atts.map(|a| gles_surf_mixed_target_key(a.1).expect("a per-target key"))
}

/// A back-end draw of the seed's surfaces, one triangle, every channel
/// written, no blend.
fn backend_draw(atts: &[Att; 4]) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.target_gpu = 0x1000;
    d.target_format = atts[0].1;
    d.target_w = 64;
    d.target_h = 64;
    d.num_targets = 4;
    d.index_count = 3;
    d.color_write = true;
    d.color_mask = 0xf;
    for (i, a) in atts.iter().enumerate() {
        d.targets[i] = GlesDrawTarget { gpu: 0x1000 * (i as u64 + 1), w: 64, h: 64, format: a.1, out_shift: 0 };
    }
    d
}

/* ---- the key ----------------------------------------------------------------- */

/// Every four-target list of per-target keys that has a mixed key decodes
/// to itself, keeps bit 31 clear and puts slot 3 at [26:30]; every key the
/// decoder accepts with slot 3 present is the one the list builds.
#[test]
fn four_target_keys_round_trip() {
    let mut pool = vec![
        gles_surf_target_key(GLES_SURF_RGBA8888).unwrap(),
        gles_surf_target_key(GLES_SURF_RGBA16F).unwrap(),
        SHC_TARGET_KEY_SRGB,
        SHC_TARGET_KEY_RGB10A2,
    ];
    for f in GLES_SURF_INT_FIRST..=GLES_SURF_INT_LAST {
        pool.extend(gles_surf_target_key(f));
    }
    let mut built = 0;
    for &a in &pool {
        for &b in &pool {
            for &c in &pool {
                for &d in &pool {
                    let l = [a, b, c, d];
                    let Some(k) = shc_blend_key_mixed(&l) else { continue };
                    built += 1;
                    assert_eq!(k >> 31, 0, "{k:#x}");
                    assert_eq!(k & 0x3ff, 0, "{k:#x}");
                    assert_ne!(k & SHC_BLEND_KEY_MIXED_TAG, 0, "{k:#x}");
                    assert_ne!((k >> shc_mixed_slot_shift(3)) & 0x1f, 0, "slot 3 present: {k:#x}");
                    /* with no integer target the sRGB slot is keyed as RGBA8's */
                    let int = l.iter().any(|&t| yakogl::shaderc::ShcIntRt::of_key(t).is_some());
                    let rgba8 = gles_surf_target_key(GLES_SURF_RGBA8888).unwrap();
                    let listed = l.map(|t| if !int && t == SHC_TARGET_KEY_SRGB { rgba8 } else { t });
                    assert_eq!(shc_blend_key_mixed_targets(k), Some((listed, 4)), "{k:#x}");
                    let lay = shc_mixed_layout(&l).expect("a keyed list has a layout");
                    assert!(lay.spilled <= 3, "{l:x?}: {lay:?}");
                    assert_eq!(lay.spilled_slots(4).count_ones(), u32::from(lay.spilled), "{l:x?}: {lay:?}");
                }
            }
        }
    }
    assert!(built > 1000, "{built} four-target keys");
    for v in 1u32..32 {
        for low in [0x10u32 | 0x09 << 5 | 0x10 << 10, 0x0A | 0x19 << 5 | 0x14 << 10] {
            let k = SHC_BLEND_KEY_MIXED_TAG | low << 10 | v << 26;
            if let Some((o, n)) = shc_blend_key_mixed_targets(k) {
                assert_eq!(n, 4);
                assert_eq!(shc_blend_key_mixed(&o), Some(k), "{k:#x}");
            }
        }
    }
}

/// The four seeds' lists: their keys, their layouts and what the back end
/// makes of them.
#[test]
fn the_four_seeds_have_mixed_keys() {
    for (case, atts) in SEEDS {
        let l = seed_keys(atts);
        let k = shc_blend_key_mixed(&l).unwrap_or_else(|| panic!("random.{case}: no mixed key"));
        /* slot i's code at `shc_mixed_slot_shift(i)`, the tag, nothing else */
        let mut rest = k & !SHC_BLEND_KEY_MIXED_TAG;
        for i in 0..4 {
            assert_ne!((k >> shc_mixed_slot_shift(i)) & 0x1f, 0, "random.{case}: slot {i}");
            rest &= !(0x1f << shc_mixed_slot_shift(i));
        }
        assert_eq!(rest, 0, "random.{case}: {k:#x}");
        assert_eq!(shc_blend_key_mixed_targets(k), Some((l, 4)), "random.{case}");
        let d = backend_draw(atts);
        assert_eq!(draw_target_keys(&d), Ok((l, 4)), "random.{case}");
        assert_eq!(draw_mixed_key(&d), Ok(k), "random.{case}");
        let lay = shc_mixed_layout(&l).unwrap();
        /* 24 and 94: four one-register targets at r0..r3; 67 and 96: the
         * last past the registers, in tile buffer 0 (`eot4_tb`) */
        let spilled = u8::from(matches!(case, 67 | 96));
        assert_eq!(lay.spilled, spilled, "random.{case}: {lay:?}");
        let fs = ShcShader { blend_key: k, num_outputs: lay.span, num_tile_buffers: lay.spilled, ..ShcShader::ZERO };
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()), "random.{case}");
    }
    let l = seed_keys(&SEEDS[0].1);
    assert_eq!(shc_mixed_layout(&l), Some(ShcMixedLayout { start: [0, 1, 2, 3], span: 4, spilled: 0 }), "random.24");
    let l = seed_keys(&SEEDS[3].1);
    assert_eq!(
        shc_mixed_layout(&l),
        Some(ShcMixedLayout { start: [0, 1, 2, 0], span: 3, spilled: 1 }),
        "random.96: the sRGB slot's two registers spill"
    );
    /* more than the last of four past the registers is keyed too, the two
     * last targets in tile buffers (`eot4_tb2`, a86d744bb) */
    let atts = [
        (GL_RGBA16F, GLES_SURF_RGBA16F, Out::Float),
        (GL_RGBA16F, GLES_SURF_RGBA16F, Out::Float),
        (GL_R32UI, GLES_SURF_R32UI, Out::Uint),
        (GL_RGBA8, GLES_SURF_RGBA8888, Out::Float),
    ];
    let l = seed_keys(&atts);
    let d = backend_draw(&atts);
    assert_eq!(draw_mixed_key(&d), shc_blend_key_mixed(&l).ok_or(""));
    let lay = shc_mixed_layout(&l).expect("a layout");
    assert_eq!((lay.spilled, lay.spilled_slots(4)), (2, 0b1100), "{lay:?}");
}

/* ---- the draws --------------------------------------------------------------- */

const CANVAS: i32 = 16;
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

/// A program writing every output of the seed's four attachments.
fn program(atts: &[Att; 4]) -> GLuint {
    let mut fs = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    let mut body = String::new();
    for (i, a) in atts.iter().enumerate() {
        let (ty, val) = match a.2 {
            Out::Float => ("vec4", "vec4(0.25, 0.5, 0.75, 1.0)"),
            Out::Int => ("ivec4", "ivec4(-1, 2, -3, 1)"),
            Out::Uint => ("uvec4", "uvec4(1u, 2u, 3u, 1u)"),
        };
        fs += &format!("layout(location = {i}) out {ty} o{i};\n");
        body += &format!("    o{i} = {val};\n");
    }
    fs += &format!("void main() {{\n{body}}}\n");
    let fs = CString::new(fs).unwrap();
    // SAFETY: plain GL calls.
    unsafe {
        let v = shader(GL_VERTEX_SHADER, VS);
        let f = shader(GL_FRAGMENT_SHADER, &fs);
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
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

/// Four renderbuffer attachments, all four draw buffers written, bound.
struct Fbo {
    fb: GLuint,
    rbs: [GLuint; 4],
    status: GLenum,
}

impl Fbo {
    fn new(atts: &[Att; 4]) -> Fbo {
        let (mut fb, mut rbs) = (0, [0; 4]);
        // SAFETY: room for the names; plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenRenderbuffers(4, rbs.as_mut_ptr());
            for (i, &rb) in rbs.iter().enumerate() {
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, atts[i].0, SIZE, SIZE);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
            }
            let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];
            glDrawBuffers(4, bufs.as_ptr());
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
            glDeleteRenderbuffers(4, self.rbs.as_ptr());
            glFinish();
        }
    }
}

/// The kick of one draw with `prog`: its `num_rt` and PBE register words.
fn drawn(prog: GLuint) -> Result<(u32, [[u64; 2]; PVR_RENDER_EOT_MAX_RT]), GLenum> {
    EMITS.lock().unwrap().clear();
    KICKS.lock().unwrap().clear();
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glViewport(0, 0, SIZE, SIZE);
        glUseProgram(prog);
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
    let kicks = KICKS.lock().unwrap().clone();
    assert_eq!(kicks.len(), 1, "one kick: {:?}", logs());
    Ok(kicks[0])
}

/// Each seed's attachment shape draws through the GL core with no GL error
/// and no refusal line, in one kick of four render targets, the GL core
/// keying the draw with the seed's mixed key.
#[test]
fn the_four_seeds_draw_without_a_gl_error() {
    for (case, atts) in SEEDS {
        let _g = rig();
        let prog = program(atts);
        let f = Fbo::new(atts);
        assert_eq!(f.status, GL_FRAMEBUFFER_COMPLETE, "random.{case}");
        let k = drawn(prog).unwrap_or_else(|e| panic!("random.{case}: draw error {e:#x}: {:?}", logs()));
        assert_eq!(k.0, 4, "random.{case}: kick num_rt");
        assert!(!logs().iter().any(|l| l.contains("draw refused")), "random.{case}: {:?}", logs());
        // SAFETY: the context the rig made.
        let key = yakogl::gl::target_keys::draw_mixed_key(unsafe { &*CTX });
        assert_eq!(key, shc_blend_key_mixed(&seed_keys(atts)), "random.{case}");
        drop(f);
        // SAFETY: a program made above.
        unsafe { glDeleteProgram(prog) };
    }
}
