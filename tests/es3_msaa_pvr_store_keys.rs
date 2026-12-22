// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR's sample stores across kicks are keyed by their target
//! (pvr-msaa-store-rekey): draws that alternate between several 4x
//! framebuffers keep each one's samples, a target beyond the stores takes
//! the least recently stored one's, and a kick that writes a target without
//! its samples drops that target's store only. Through the GL API on the
//! host.
//!
//! Needs `msaa-fbo`: the REAL PowerVR back end on the host platform of
//! tests/es3_msaa_pvr_switch.rs (copied), whose "GPU" paints memory. What is
//! checked is where each 4x kick stores its samples (its end-of-tile
//! program's second emit, `MsStore` in src/pvr/backend.rs) and what the
//! next kick into the same target loads back: the image its frame load
//! binds, read from the texture descriptors the kick's common-store DMA
//! programs copy (the address words of `texture_descriptor`). A load of the
//! target's own store reads its samples; a load of the renderbuffer reads
//! its resolved colour. HOST-ONLY; nothing is board-verified (#1289).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,msaa-fbo --test es3_msaa_pvr_store_keys
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,msaa-fbo

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-powervr",
    feature = "msaa-fbo",
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
/* the stand-ins take the C generators' parameter lists as they are */
#![allow(clippy::too_many_arguments)]
/* rig helpers copied from tests/es3_msaa_pvr_switch.rs that this file does not use */
#![allow(dead_code)]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesTextureBind, GLES_TEXFMT_RGBA8, GLES_WRAP_CLAMP_TO_EDGE};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::gl::{context, names};

/// What the back end was handed by one draw.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `GlesDraw::samples`.
    samples: u8,
    /// `GlesDraw::target_id` / `target_gen`: the GL core's identity of the colour target.
    target: (u32, u32),
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
/// The ids `attachment_gone` was told, in order.
static GONE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// The back end's draw: recorded, then, then the PowerVR's.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes a live draw.
    let d = unsafe { &*d };
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        samples: d.samples,
        target: (d.target_id, d.target_gen),
    });
    yakogl::pvr::backend::pvr_backend_draw(d)
}

unsafe extern "C" fn b_gone(id: u32) {
    GONE.lock().unwrap().push(id);
    yakogl::pvr::backend::pvr_backend_attachment_gone(id);
}

/* ---- with msaa-fbo: the REAL PowerVR back end on a host platform ----------- */

/// The platform and the C command generators of tests/pvr_msaa_rb.rs
/// (copied), with a "GPU" that writes what this file's draws store: a 4x
/// kick writes [`rig::Platform::paint`] over the surface of its first emit
/// (the PBE's `downscale` store resolves into the renderbuffer there) and,
/// when it stores depth, the depth of the [`EDGE`] quad into the 4x plane.
mod rig {
    use core::ffi::{c_char, c_void, CStr};
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use yakogl::osal::render::{PvrRenderKick, PvrRenderStatic};
    use yakogl::osal::{OsalGpuMem, OsalOps, OSAL_QUERY_RENDER_STATIC};
    use yakogl::pvr::ffi::*;

    /* The PowerVR's heap layout (src/pvr/backend.rs, HEAP_*_BASE): init
     * refuses a platform that answers another. */
    const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
    const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
    const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
    const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];

    /// ISP_ZLSCTL.forcezstore: the kick stores its depth/stencil.
    const ZLSCTL_FORCEZSTORE: u64 = 1 << 2;

    /// The ZLS tile (`ZLS_TILE` in src/pvr/backend.rs): a depth/stencil
    /// buffer's rows are its width aligned to it, doubled at 4x.
    const ZLS_TILE: u32 = 32;

    /// The D24 word the "GPU" stores for a sample the [`super::EDGE`] quad
    /// covers (depth 0.25) and for one it leaves at the clear (1.0).
    pub const DEPTH_COVERED: u32 = 0x40_0000;
    pub const DEPTH_CLEAR: u32 = 0xff_ffff;

    struct Alloc {
        /// u64 backing: every u32 view of it is aligned.
        mem: Box<[u64]>,
        size: usize,
    }

    #[derive(Default)]
    pub struct Platform {
        bump: [u64; 3],
        allocs: BTreeMap<u64, Alloc>,
        /// Submits so far: the last fence.
        fence: i64,
        pub log: Vec<String>,
        /// Every kick submitted, in order.
        pub kicks: Vec<PvrRenderKick>,
        /// The PBESTATE_STATE_WORD0/1 pairs of each end-of-tile program built
        /// (`pvr_pds_generate_pixel_event_tq`), in order: the kick submitted
        /// next is the one they belong to.
        pub emits: Vec<Vec<[u32; 2]>>,
        /// The packed RGBA8 pixels (row-major from the bottom left, rows at
        /// the target's even width) a 4x kick resolves into its first emit's
        /// surface; none, nothing written.
        pub paint: Option<Vec<u32>>,
        /// The same for a one-sample kick (a 1x framebuffer or the window).
        pub paint1: Option<Vec<u32>>,
        /// The words each common-store DMA program built since the last
        /// submit copies (`pvr_pds_render_dma_program`: texture descriptors
        /// and uniforms), as they were when it was built.
        pub dma_pending: Vec<Vec<u32>>,
        /// Those of each kick submitted, in order (beside `kicks`).
        pub dmas: Vec<Vec<Vec<u32>>>,
        /// Refuse every allocation of at least this many bytes (the sample
        /// store of a big target); 0, none.
        pub refuse_from: usize,
    }

    static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

    pub fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
        let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(Platform::default))
    }

    /// The surface address of a PBESTATE_STATE_WORD0/1 pair (pbestate.h:
    /// address_low is address bits 33..2 in word 0, address_high bits 39..34
    /// in word 1's bits 5..0).
    pub fn emit_address(w: [u32; 2]) -> u64 {
        (w[0] as u64) << 2 | ((w[1] & 0x3f) as u64) << 34
    }

    /// The kicks submitted so far with four samples, with the emit pairs of
    /// the end-of-tile program built for each.
    pub fn four_sample_kicks() -> Vec<(PvrRenderKick, Vec<[u32; 2]>)> {
        with_platform(|p| {
            assert_eq!(p.kicks.len(), p.emits.len(), "one end-of-tile program a kick");
            p.kicks.iter().zip(&p.emits).filter(|(k, _)| k.samples == 4).map(|(k, e)| (*k, e.clone())).collect()
        })
    }

    /// The platform's allocation accounting: (live allocations, live bytes).
    /// Freed memory leaves the table at once (`p_gpu_free`).
    pub fn live() -> (usize, usize) {
        with_platform(|p| (p.allocs.len(), p.allocs.values().map(|a| a.size).sum()))
    }

    /// Is the allocation at `gpu` still live (not freed)?
    pub fn is_live(gpu: u64) -> bool {
        with_platform(|p| p.allocs.contains_key(&gpu))
    }

    pub fn logs() -> Vec<String> {
        with_platform(|p| p.log.clone())
    }

    /// The words from `gpu` to the end of its allocation.
    fn words_at(p: &mut Platform, gpu: u64) -> Option<&mut [u32]> {
        let (&base, a) = p.allocs.range_mut(..=gpu).next_back()?;
        let off = (gpu - base) as usize;
        if off >= a.size {
            return None;
        }
        let first = (a.mem.as_mut_ptr() as *mut u8).wrapping_add(off) as *mut u32;
        // SAFETY: the words from `gpu` to the allocation's end.
        Some(unsafe { core::slice::from_raw_parts_mut(first, (a.size - off) / 4) })
    }

    unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        let Some(h) = HEAPS.iter().position(|&b| b == heap_base) else { return -22 };
        with_platform(|p| {
            if size == 0 || size > 1 << 30 || (p.refuse_from != 0 && size >= p.refuse_from) {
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

    /// The "GPU". A kick that stores depth leaves, in its depth buffer (rows
    /// the ZLS-aligned width apart, twice that and twice the rows at 4x),
    /// [`DEPTH_CLEAR`] everywhere at one sample; at 4x, [`DEPTH_COVERED`] in
    /// the samples the [`super::EDGE`] quad covers: every sample of pixel
    /// columns 0..=2 and the left sample column (even X of the 2-by-2 scaled
    /// image) of pixel column 3. A 4x kick writes `paint` over its first
    /// emit's surface. Every kick completes at once.
    unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
        if len != size_of::<PvrRenderKick>() {
            return -22;
        }
        // SAFETY: a PvrRenderKick (the length says so).
        let k = unsafe { *(kick as *const PvrRenderKick) };
        with_platform(|p| {
            p.fence += 1;
            p.kicks.push(k);
            let dmas = core::mem::take(&mut p.dma_pending);
            p.dmas.push(dmas);
            let ms = k.samples == 4;
            let scale = if ms { 2 } else { 1 };
            let row = (k.width.div_ceil(ZLS_TILE) * ZLS_TILE * scale) as usize;
            let zs = k.frag.isp_zload_store_base;
            if zs != 0 && k.frag.isp_zlsctl & ZLSCTL_FORCEZSTORE != 0 {
                if let Some(words) = words_at(p, zs) {
                    for (i, w) in words.iter_mut().enumerate() {
                        let x = (i % row) as u32;
                        let covered = ms && (x / 2 < 3 || (x / 2 == 3 && x.is_multiple_of(2)));
                        *w = if covered { DEPTH_COVERED } else { DEPTH_CLEAR };
                    }
                }
            }
            let target = p.emits.last().and_then(|e| e.first()).map_or(0, |&w| emit_address(w));
            let img = if ms { p.paint.clone() } else { p.paint1.clone() };
            if let (Some(img), true) = (img, target != 0) {
                if let Some(words) = words_at(p, target) {
                    let n = img.len().min(words.len());
                    words[..n].copy_from_slice(&img[..n]);
                }
            }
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

    /// The library logs every line as `log("%s", line)` (`osal::log_str`), so
    /// a two-pointer function takes it; on x86-64 and AArch64 Linux a
    /// variadic call passes those two arguments as a plain one does.
    unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
        // SAFETY: the library passes a NUL-terminated line.
        let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
        with_platform(|p| p.log.push(s));
    }

    type LogFn = unsafe extern "C" fn(*const c_char, ...);

    /// The platform's table (made once, at run time: the log hook is a cast).
    pub fn osal() -> &'static OsalOps {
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

    /// Install the platform and the PowerVR's table with this file's draw
    /// and `attachment_gone` (each records, then calls the PowerVR's).
    ///
    /// # Safety
    /// Once, with the file's lock held: it swaps the process's back end.
    pub unsafe fn install() {
        yakogl::osal::osal_set_ops(osal());
        // SAFETY: a table of entry points and plain values; the copy is
        // leaked, so it outlives every call through it.
        let mut t = unsafe { core::ptr::read(&yakogl::pvr::backend::yakogl_backend_pvr) };
        assert_eq!(t.max_samples, 4, "msaa-fbo turns the PowerVR's 4x framebuffer objects on");
        t.draw = Some(super::b_draw);
        t.attachment_gone = Some(super::b_gone);
        // SAFETY: the caller holds the lock; the table is leaked.
        unsafe { yakogl::backend::g_backend = Box::leak(Box::new(t)) };
        assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
    }

    /* ---- the PowerVR's command generators (driver/src/pvr, C), stood in for */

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
        unsafe {
            core::ptr::copy_nonoverlapping([0xB000_0000, ps.pds_data_offset, ps.pds_code_offset].as_ptr(), dw, 3)
        };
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
        let w =
            [0xB100_0000, v.vs_pds_data_offset, v.vs_pds_code_offset, v.vs_output_size_bytes, v.vs_input_size_bytes];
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
                let w =
                    [s.address as u32, (s.address >> 32) as u32, s.stride, s.dma_size, s.dst_reg, s.per_instance, 0, 0];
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
        // SAFETY: the backend's kicks.
        let ks: Vec<PvrPdsDmaKick> = (0..num_kicks as usize).map(|i| unsafe { *kicks.add(i) }).collect();
        with_platform(|p| {
            for k in &ks {
                let n = k.dwords as usize;
                let words = words_at(p, k.address).map(|w| w[..n.min(w.len())].to_vec()).unwrap_or_default();
                p.dma_pending.push(words);
            }
        });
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
            *info =
                PvrPdsRenderColorUploadInfo { data_size_dw: 3 * num_kicks, code_size_dw: num_kicks + 1, temps_used: 1 };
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
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above
        // serialises the tests.
        unsafe {
            rig::install();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_DEPTH_TEST);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    GONE.lock().unwrap().clear();
    rig::with_platform(|p| {
        p.log.clear();
        p.kicks.clear();
        p.emits.clear();
        p.paint = None;
        p.paint1 = None;
        p.dma_pending.clear();
        p.dmas.clear();
        p.refuse_from = 0;
    });
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/* ---- framebuffers, the program, the draw ------------------------------- */

struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

/* ---- framebuffers, the program, the draw ------------------------------- */

/// A bound `w` x `h` framebuffer with one 4x RGBA8 colour renderbuffer.
fn fbo4(w: GLsizei, h: GLsizei) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls; one name each.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, w, h);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        let buf = GL_COLOR_ATTACHMENT0;
        glDrawBuffers(1, &buf);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    Fbo { fb, rbs: vec![rb] }
}

/// The colour storage of renderbuffer `rb`: the 4x target's address.
fn rb_gpu(rb: GLuint) -> u64 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Renderbuffer, rb).expect("a renderbuffer name");
    c.renderbuffer_object(slot).expect("a renderbuffer").mem.gpu
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// The current program: one flat colour.
fn use_program() {
    let fs = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o0;\nvoid main() { o0 = vec4(0.25, 0.5, 0.75, 1.0); }\n";
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = vec4(p.xy, 0.0, 1.0); }\n";
    let v = shader(GL_VERTEX_SHADER, vs);
    let f = shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
    }
}

fn setup() -> MutexGuard<'static, ()> {
    let g = context();
    use_program();
    g
}

/// The target's whole area: one oversized triangle.
static FULL: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

/// One kick as the "GPU" saw it.
struct Kick {
    samples: u32,
    /// The render targets it emits (`frag.num_rt`): the first of `emits`.
    num_rt: u32,
    /// Its end-of-tile program's emits (as many as the driver's static
    /// program moves): the target, then (a kick that stores every sample)
    /// the sample store.
    emits: Vec<[u32; 2]>,
    /// The words its common-store DMA programs copy.
    dmas: Vec<Vec<u32>>,
}

/// Record [`FULL`] into `fb` (`w` x `h`), after a colour clear with `clear`
/// (else the frame loads the target's colour back), without submitting.
fn record(fb: &Fbo, w: GLsizei, h: GLsizei, clear: bool) {
    // SAFETY: plain GL calls; FULL is static and outlives the draw.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb.fb);
        glViewport(0, 0, w, h);
        if clear {
            glClearColor(0.0, 0.0, 0.0, 0.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, FULL.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// Submit what is recorded: the one 4x kick that makes.
fn submit() -> Kick {
    let before = rig::with_platform(|p| p.kicks.len());
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    assert_eq!(err(), GL_NO_ERROR);
    rig::with_platform(|p| {
        assert_eq!(p.kicks.len(), p.emits.len(), "one end-of-tile program a kick");
        assert_eq!(p.kicks.len(), p.dmas.len());
        let mut fours: Vec<Kick> = (before..p.kicks.len())
            .filter(|&i| p.kicks[i].samples == 4)
            .map(|i| Kick {
                samples: p.kicks[i].samples,
                num_rt: p.kicks[i].frag.num_rt,
                emits: p.emits[i].clone(),
                dmas: p.dmas[i].clone(),
            })
            .collect();
        assert_eq!(fours.len(), 1, "one 4x kick for the recorded draw: {:?}", p.log);
        fours.pop().unwrap()
    })
}

/// Draw [`FULL`] into the 8x8 `fb` and submit it.
fn draw_into(fb: &Fbo, clear: bool) -> Kick {
    record(fb, 8, 8, clear);
    submit()
}

/// Where kick `k` stored every sample of its target: its second emit's
/// surface, none when it stored the resolved colour only.
fn stored_at(k: &Kick) -> Option<u64> {
    assert_eq!(k.samples, 4);
    match k.num_rt {
        1 => None,
        2 => Some(rig::emit_address(k.emits[1])),
        n => panic!("{n} emits for one colour attachment"),
    }
}

/// The descriptor of the 8x8 RGBA8 image at `gpu` as a frame load binds it.
fn image_at(gpu: u64) -> Vec<u32> {
    let t = GlesTextureBind {
        format: GLES_TEXFMT_RGBA8,
        base_gpu: gpu,
        width: 8,
        height: 8,
        stride_texels: 8,
        mip_levels: 1,
        wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
        wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
        ..GlesTextureBind::ZERO
    };
    yakogl::pvr::backend::texture_descriptor(&t).to_vec()
}

/// The bits of a descriptor that hold the image's address: those that
/// change with it.
fn address_mask() -> Vec<u32> {
    const BASE: u64 = 0x80_0000_0000;
    let base = image_at(BASE);
    let mut mask = vec![0u32; base.len()];
    for bit in 2..39 {
        for (m, (a, b)) in mask.iter_mut().zip(image_at(BASE | 1 << bit).iter().zip(&base)) {
            *m |= a ^ b;
        }
    }
    assert!(mask.iter().any(|&m| m != 0), "the descriptor holds the address");
    mask
}

/// Does kick `k` bind the image at `gpu` (a texture descriptor of its DMA
/// programs addresses it)?
fn loads(k: &Kick, gpu: u64) -> bool {
    let mask = address_mask();
    let want: Vec<u32> = image_at(gpu).iter().zip(&mask).map(|(w, m)| w & m).collect();
    k.dmas.iter().any(|block| {
        block.chunks_exact(mask.len()).any(|d| d.iter().zip(&mask).zip(&want).all(|((w, m), x)| w & m == *x))
    })
}

/* ---- the tests ------------------------------------------------------------ */

/// Draws alternating between two 4x framebuffers, each kick its own frame:
/// each target keeps its own store, and a kick into one loads that
/// target's samples back, not its resolved colour nor the other's samples.
#[test]
fn alternating_4x_framebuffers_keep_their_own_samples() {
    let _g = setup();
    let a = fbo4(8, 8);
    let b = fbo4(8, 8);
    let (ga, gb) = (rb_gpu(a.rbs[0]), rb_gpu(b.rbs[0]));

    let ka = draw_into(&a, true);
    let sa = stored_at(&ka).expect("A's kick stores its samples");
    assert!(!loads(&ka, sa) && !loads(&ka, ga), "a cleared frame loads nothing");
    let kb = draw_into(&b, true);
    let sb = stored_at(&kb).expect("B's kick stores its samples");
    assert_ne!(sa, sb, "a store a target");

    for round in 0..3 {
        let ka = draw_into(&a, false);
        assert!(loads(&ka, sa), "round {round}: A's kick loads A's samples");
        assert!(!loads(&ka, ga), "round {round}: not A's resolved colour");
        assert!(!loads(&ka, sb), "round {round}: not B's samples");
        assert_eq!(stored_at(&ka), Some(sa), "round {round}: A stores into its own store again");

        let kb = draw_into(&b, false);
        assert!(loads(&kb, sb), "round {round}: B's kick loads B's samples");
        assert!(!loads(&kb, gb), "round {round}: not B's resolved colour");
        assert!(!loads(&kb, sa), "round {round}: not A's samples");
        assert_eq!(stored_at(&kb), Some(sb), "round {round}: B stores into its own store again");
    }
}

/// A 4x framebuffer and a 1x one between two 4x draws: the 1x kick takes no
/// store and leaves the 4x target's alone.
#[test]
fn a_1x_framebuffer_between_leaves_the_store() {
    let _g = setup();
    let a = fbo4(8, 8);
    let sa = stored_at(&draw_into(&a, true)).expect("A's samples stored");
    let mut fb1 = 0;
    let mut rb1 = 0;
    // SAFETY: plain GL calls; names made and deleted here.
    unsafe {
        glGenFramebuffers(1, &mut fb1);
        glBindFramebuffer(GL_FRAMEBUFFER, fb1);
        glGenRenderbuffers(1, &mut rb1);
        glBindRenderbuffer(GL_RENDERBUFFER, rb1);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 8, 8);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb1);
        glClear(GL_COLOR_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let ka = draw_into(&a, false);
    assert!(loads(&ka, sa), "A still loads its samples");
    // SAFETY: names made above.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb1);
        glDeleteRenderbuffers(1, &rb1);
    }
}

/// Five 4x targets for four stores: the fifth takes the store stored least
/// recently (the first target's), whose next kick then reloads its resolved
/// colour and binds no store -- no other target's samples. The targets
/// still stored keep loading their own samples.
#[test]
fn more_targets_than_stores_evict_the_least_recent() {
    let _g = setup();
    let fbs: Vec<Fbo> = (0..5).map(|_| fbo4(8, 8)).collect();
    let gpus: Vec<u64> = fbs.iter().map(|f| rb_gpu(f.rbs[0])).collect();
    let stores: Vec<u64> = fbs.iter().map(|f| stored_at(&draw_into(f, true)).expect("samples stored")).collect();
    for i in 0..4 {
        for j in 0..i {
            assert_ne!(stores[i], stores[j], "targets {j} and {i} have stores of their own");
        }
    }
    assert_eq!(stores[4], stores[0], "the fifth target took the first one's store");

    for i in [4, 3, 2] {
        let k = draw_into(&fbs[i], false);
        assert!(loads(&k, stores[i]), "target {i} loads its own samples");
        assert!(!loads(&k, gpus[i]), "target {i}: not its resolved colour");
        assert_eq!(stored_at(&k), Some(stores[i]));
    }

    /* the first target's store is the fifth's: its resolved colour, no samples */
    let k = draw_into(&fbs[0], false);
    assert!(loads(&k, gpus[0]), "target 0 reloads its resolved colour");
    for (j, s) in stores.iter().enumerate() {
        assert!(!loads(&k, *s), "target 0 binds no store (target {j}'s)");
    }
    /* and it took the store of the least recent one now, target 1 */
    assert_eq!(stored_at(&k), Some(stores[1]), "target 0 takes target 1's store");
    let k = draw_into(&fbs[1], false);
    assert!(loads(&k, gpus[1]), "target 1 reloads its resolved colour");
    for (j, s) in stores.iter().enumerate() {
        assert!(!loads(&k, *s), "target 1 binds no store (target {j}'s)");
    }
    /* target 0 kept its new store through that */
    let k = draw_into(&fbs[0], false);
    assert!(loads(&k, stores[1]), "target 0 loads its samples from its new store");
}

/// A kick that writes a target without storing its samples (here the frame
/// of a surface being swapped: `pvr_backend_surface_swapped`) drops that
/// target's store only: its next kick reloads the resolved colour, the
/// other target's next kick still loads its samples.
#[test]
fn a_write_without_samples_drops_only_that_target() {
    let _g = setup();
    let a = fbo4(8, 8);
    let b = fbo4(8, 8);
    let ga = rb_gpu(a.rbs[0]);
    let sa = stored_at(&draw_into(&a, true)).expect("A's samples stored");
    let sb = stored_at(&draw_into(&b, true)).expect("B's samples stored");

    record(&a, 8, 8, false);
    yakogl::pvr::backend::pvr_backend_surface_swapped(ga);
    let k = submit();
    assert!(loads(&k, sa), "the frame itself still loaded A's samples");
    assert_eq!(stored_at(&k), None, "the swapped frame stores no samples");

    let k = draw_into(&b, false);
    assert!(loads(&k, sb), "B still loads its samples");
    assert_eq!(stored_at(&k), Some(sb));

    let k = draw_into(&a, false);
    assert!(loads(&k, ga), "A reloads its resolved colour");
    assert!(!loads(&k, sa) && !loads(&k, sb), "A binds no store");
    assert_eq!(stored_at(&k), Some(sa), "A stores its samples again, in its own slot");
    let k = draw_into(&a, false);
    assert!(loads(&k, sa), "and loads them on its next kick");
}

/// Deleting a 4x renderbuffer gives its store's memory back; the other
/// target's store stays and still holds its samples.
#[test]
fn a_deleted_target_frees_only_its_store() {
    let _g = setup();
    let a = fbo4(8, 8);
    let b = fbo4(8, 8);
    let sa = stored_at(&draw_into(&a, true)).expect("A's samples stored");
    let sb = stored_at(&draw_into(&b, true)).expect("B's samples stored");
    assert!(rig::is_live(sa) && rig::is_live(sb));
    drop(a);
    assert!(!rig::is_live(sa), "A's store went back with A");
    assert!(rig::is_live(sb), "B's store stays");
    use_program(); /* the drop unbound it */
    let k = draw_into(&b, false);
    assert!(loads(&k, sb), "B still loads its samples");
    assert_eq!(stored_at(&k), Some(sb));
}

/// No room for a target's store: the kick stores its resolved colour only,
/// the next one reloads it (named once in the log), and the other target's
/// store is untouched.
#[test]
fn no_room_for_a_store_reloads_the_resolved_colour() {
    let _g = setup();
    let b = fbo4(8, 8);
    let sb = stored_at(&draw_into(&b, true)).expect("B's samples stored");
    let big = fbo4(64, 64);
    let gbig = rb_gpu(big.rbs[0]);
    /* the 64x64 target's store: 64 KiB of samples; nothing else asks that much */
    rig::with_platform(|p| p.refuse_from = 64 * 64 * 4 * 4);
    record(&big, 64, 64, true);
    let k = submit();
    assert_eq!(stored_at(&k), None, "no store for the big target");
    record(&big, 64, 64, false);
    let k = submit();
    assert_eq!(stored_at(&k), None);
    assert!(loads(&k, gbig), "the big target reloads its resolved colour");
    let named = rig::logs().iter().filter(|l| l.contains("no sample store for the 64x64 4x target")).count();
    assert_eq!(named, 1, "named once: {:?}", rig::logs());
    let k = draw_into(&b, false);
    assert!(loads(&k, sb), "B still loads its samples");
    assert!(!loads(&k, gbig));
    rig::with_platform(|p| p.refuse_from = 0);
}
