// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `glClear` and `glClearBufferfv` on a 4x framebuffer object of the PowerVR
//! (BXS-4-64), then a resolve blit, through the GL API on the host
//! (pvr-msaa-clear-tests, plan #339).
//!
//! The cases of tests/es3_msaa_gl_clear.rs (GL-core stand-in) on the REAL
//! PowerVR back end with `msaa-fbo`, over the host platform of
//! tests/es3_msaa_pvr_order.rs (copied: the rig, the C generators stood in
//! for, the helpers). A clear of a 4x FBO reaches the back end at the flush
//! as a `GlesDraw` with no vertices and becomes one 4x kick (CR_ISP_AA 4X,
//! the PBE's `downscale` store into the renderbuffer). The "GPU" of this
//! file executes, for a 4x kick, what the kick and the draws handed for it
//! say:
//!
//! * the background object: when a whole colour clear (`do_clear`, not
//!   `clear_quad`) was handed for the frame, every pixel of the first emit's
//!   surface becomes the kick's `usc_clear_register[0]` (the colour as the
//!   back end packed it: `clear_uniform`);
//! * a clear quad (`clear_quad`, a scissored clear): the pixels of its
//!   `scissor_rect`, the back end's packing of its `clear_rgba`;
//! * an application draw: the test's `paint` image, pixel by pixel, where
//!   it is not [`rig::KEEP`] (the stand-in runs no shader);
//! * depth, when the kick stores it: the kick's `isp_bgobjdepth` (the clear
//!   depth word) in the samples no draw covered, and [`rig::DEPTH_COVERED`]
//!   in those the [`EDGE`] quad covers when a draw was handed.
//!
//! So the clear colour that reaches the pixels is the PowerVR's own packing
//! and the frame's order (background, quads, draws) is the kick's; what is
//! checked beyond that is the GL core's part: the clear's handoff (scissor
//! rectangle, clear target mask, depth) and the resolve blit's copy.
//! HOST-ONLY: the stand-in runs no depth test (a draw behind the clear
//! depth is not modelled), keeps no samples (the resolved image stands in
//! for them, so a frame that reloads 4x samples is not modelled) and
//! averages nothing; BOARD-UNVERIFIED.
//!
//! Every case gives the ES 3.0 result today: none is `#[ignore]`d.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,msaa-fbo --test es3_msaa_pvr_clear
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,msaa-fbo

#![cfg(feature = "msaa-fbo")]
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
#![allow(dead_code)]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::GlesDraw;
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::glClearBufferfv;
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
    do_clear: bool,
    clear_quad: bool,
    clear_rgba: [f32; 4],
    clear_target_mask: u8,
    scissor: bool,
    scissor_rect: [i32; 4],
    do_clear_depth: bool,
    clear_depth: f32,
    depth_test: bool,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
/// The ids `attachment_gone` was told, in order.
static GONE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// The back end's draw: recorded, its ops queued for the "GPU", then the PowerVR's.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes a live draw.
    let d = unsafe { &*d };
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        samples: d.samples,
        target: (d.target_id, d.target_gen),
        do_clear: d.do_clear,
        clear_quad: d.clear_quad,
        clear_rgba: d.clear_rgba,
        clear_target_mask: d.clear_target_mask,
        scissor: d.scissor,
        scissor_rect: d.scissor_rect,
        do_clear_depth: d.do_clear_depth,
        clear_depth: d.clear_depth,
        depth_test: d.depth_test,
    });
    /* a clear the GL core folds into the draw that follows it comes first */
    let mut ops = Vec::new();
    if d.do_clear && d.clear_quad {
        let packed = yakogl::pvr::backend::clear_uniform(d.target_format, &d.clear_rgba)[0];
        ops.push(rig::Op::Quad(d.scissor_rect, packed));
    } else if d.do_clear {
        ops.push(rig::Op::Background);
    }
    if d.index_count != 0 {
        ops.push(rig::Op::Draw);
    }
    rig::with_platform(|p| p.pending.extend(ops));
    yakogl::pvr::backend::pvr_backend_draw(d)
}

unsafe extern "C" fn b_gone(id: u32) {
    GONE.lock().unwrap().push(id);
    yakogl::pvr::backend::pvr_backend_attachment_gone(id);
}

/* ---- with msaa-fbo: the REAL PowerVR back end on a host platform ----------- */

/// The platform and the C command generators of tests/pvr_msaa_rb.rs
/// (copied), with a "GPU" that executes a 4x kick's [`rig::Op`]s over the
/// surface of its first emit (the PBE's `downscale` store resolves into the
/// renderbuffer there) and, when the kick stores depth, the clear depth and
/// the depth of the [`EDGE`] quad into the 4x plane (`p_submit`).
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

    /// What the draws handed since the last kick ask the "GPU" to do, in order.
    #[derive(Clone, Copy, Debug)]
    pub enum Op {
        /// A whole colour clear: the frame's background object.
        Background,
        /// A clear quad over `[x, y, w, h]` (window coordinates) of this packed colour.
        Quad([i32; 4], u32),
        /// An application draw: the test's `paint` image.
        Draw,
    }

    /// A `paint` word that leaves the pixel as it is.
    pub const KEEP: u32 = 0x5eed_c0de;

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
        /// the target's even width) an application draw of a 4x kick
        /// resolves into its first emit's surface, [`KEEP`] where it leaves
        /// the pixel; none, the draw writes nothing.
        pub paint: Option<Vec<u32>>,
        /// The ops of the frame the next kick submits ([`Op`]).
        pub pending: Vec<Op>,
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

    /// The "GPU" (the file header says what it executes). A kick that stores
    /// depth leaves in its depth buffer (rows the ZLS-aligned width apart, 4
    /// words a pixel at 4x: its samples side by side, the board's layout)
    /// the kick's clear depth word (`isp_bgobjdepth`, 1.0 = 2^24, clamped to
    /// the D24 maximum), and at 4x with a draw handed [`DEPTH_COVERED`] in
    /// the samples the [`super::EDGE`] quad covers: every sample of pixel
    /// columns 0..=2 and the even samples (0 and 2, the left half of the
    /// stand-in's pattern) of pixel column 3. A 4x kick writes its ops over its first emit's surface (rows
    /// at the target's even width). Every kick completes at once.
    unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
        if len != size_of::<PvrRenderKick>() {
            return -22;
        }
        // SAFETY: a PvrRenderKick (the length says so).
        let k = unsafe { *(kick as *const PvrRenderKick) };
        with_platform(|p| {
            p.fence += 1;
            p.kicks.push(k);
            let ops = core::mem::take(&mut p.pending);
            let ms = k.samples == 4;
            let drew = ops.iter().any(|o| matches!(o, Op::Draw));
            let scale = if ms { 4 } else { 1 };
            let row = (k.width.div_ceil(ZLS_TILE) * ZLS_TILE * scale) as usize;
            let zs = k.frag.isp_zload_store_base;
            let bg_depth = k.frag.isp_bgobjdepth.min(DEPTH_CLEAR);
            if zs != 0 && k.frag.isp_zlsctl & ZLSCTL_FORCEZSTORE != 0 {
                if let Some(words) = words_at(p, zs) {
                    for (i, w) in words.iter_mut().enumerate() {
                        /* sample x % 4 of pixel column x / 4 at 4x */
                        let x = (i % row) as u32;
                        let covered = ms && drew && (x / 4 < 3 || (x / 4 == 3 && x.is_multiple_of(2)));
                        *w = if covered { DEPTH_COVERED } else { bg_depth };
                    }
                }
            }
            let target = p.emits.last().and_then(|e| e.first()).map_or(0, |&w| emit_address(w));
            if !ms || target == 0 {
                return p.fence;
            }
            let (w, h) = (k.width.next_multiple_of(2) as usize, k.height as usize);
            let paint = p.paint.clone();
            let Some(words) = words_at(p, target) else { return p.fence };
            let n = (w * h).min(words.len());
            for op in ops {
                match op {
                    Op::Background => words[..n].fill(k.frag.usc_clear_register[0]),
                    Op::Quad([x0, y0, qw, qh], c) => {
                        for y in y0.max(0) as usize..((y0 + qh).max(0) as usize).min(h) {
                            for x in x0.max(0) as usize..((x0 + qw).max(0) as usize).min(k.width as usize) {
                                if y * w + x < n {
                                    words[y * w + x] = c;
                                }
                            }
                        }
                    }
                    Op::Draw => {
                        if let Some(img) = &paint {
                            for (d, &s) in words[..n].iter_mut().zip(img) {
                                if s != KEEP {
                                    *d = s;
                                }
                            }
                        }
                    }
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
        p.pending.clear();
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

/// The error of `glRenderbufferStorageMultisample(.., samples, format, 8, 8)`
/// on a fresh renderbuffer, and the renderbuffer.
fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, 8, 8);
    }
    (err(), rb)
}

/// A bound 8x8 framebuffer with one RGBA8 colour renderbuffer of `samples`
/// and, with `depth`, a DEPTH_COMPONENT24 one of the same count. A storage
/// error comes back as `Err(error)`.
fn framebuffer(samples: GLsizei, depth: bool) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL call.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let mut fbo = Fbo { fb, rbs: Vec::new() };
    let (e, rb) = storage(samples, GL_RGBA8);
    fbo.rbs.push(rb);
    if e != GL_NO_ERROR {
        return Err(e);
    }
    // SAFETY: a renderbuffer this test made.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb) };
    if depth {
        let (e, rb) = storage(samples, GL_DEPTH_COMPONENT24);
        fbo.rbs.push(rb);
        if e != GL_NO_ERROR {
            return Err(e);
        }
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb) };
    }
    let buf = GL_COLOR_ATTACHMENT0;
    // SAFETY: plain GL calls.
    unsafe {
        glDrawBuffers(1, &buf);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(
            glCheckFramebufferStatus(GL_FRAMEBUFFER),
            GL_FRAMEBUFFER_COMPLETE,
            "{samples} samples, depth {depth}"
        );
    }
    Ok(fbo)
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

/// The current program: one float output of `colour`, vertices at depth `z`
/// (clip space; 0.5 is window depth 0.75).
fn program(colour: [f32; 4], z: f32) {
    let [r, g, b, a] = colour;
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o0;\nvoid main() {{ o0 = vec4({r:?}, {g:?}, {b:?}, {a:?}); }}\n"
    );
    let vs = format!("#version 300 es\nin vec4 p;\nvoid main() {{ gl_Position = vec4(p.xy, {z:?}, 1.0); }}\n");
    let v = shader(GL_VERTEX_SHADER, &vs);
    let f = shader(GL_FRAGMENT_SHADER, &fs);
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

/// The 8x8 target's whole area: one oversized triangle.
static FULL: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
/// Left of x = -0.125: three whole columns of 8 (0..=2) and the left half of
/// column 3, so a 4x pixel there has two of its four samples covered.
static EDGE: [f32; 24] = [
    -1.0, -1.0, 0.0, 1.0, -0.125, -1.0, 0.0, 1.0, -0.125, 1.0, 0.0, 1.0, -1.0, -1.0, 0.0, 1.0, -0.125, 1.0, 0.0, 1.0,
    -1.0, 1.0, 0.0, 1.0,
];

/// Draw `verts` (`n` vertices of 4 floats) and hand back what the back end was
/// given for it.
fn draw(verts: &'static [f32], n: GLsizei) -> Seen {
    SEEN.lock().unwrap().clear();
    // SAFETY: `verts` is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, n);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

fn clear(colour: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(colour[0], colour[1], colour[2], colour[3]);
        glClearDepthf(1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR);
}

const COLOUR: [f32; 4] = [0.25, 0.5, 0.75, 1.0];
/// COLOUR as bytes (round to nearest).
const COLOUR8: [u8; 4] = [64, 128, 191, 255];

/// The packed RGBA8 word of `p` as the PBE stores it (R in the low byte).
fn packed(p: [u8; 4]) -> u32 {
    u32::from_le_bytes(p)
}

/// The resolved image of the [`EDGE`] draw of `COLOUR` over a 0 clear, as the
/// PBE's `downscale` store leaves it (8x8, row-major from the bottom left):
/// columns 0..=2 the colour, column 3 two of four samples (half of every
/// channel), the rest the clear.
fn edge_image() -> Vec<u32> {
    (0..64)
        .map(|i| match i % 8 {
            0..=2 => packed(COLOUR8),
            3 => packed(EDGE8),
            _ => 0,
        })
        .collect()
}

/// Two of four samples of COLOUR over a 0 clear.
const EDGE8: [u8; 4] = [32, 64, 96, 128];
/* ---- resolve and setup ---------------------------------------------------- */

/// The current program (made once per test, reused by every draw).
fn use_program() {
    program(COLOUR, 0.0);
}

/// `glRenderbufferStorageMultisample` on `rb` (bound by this call).
fn restore(rb: GLuint, samples: GLsizei, w: GLsizei, h: GLsizei) -> GLenum {
    // SAFETY: a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w, h);
    }
    err()
}

/// Resolve `read` (bound colour attachment 0) into a fresh single-sample
/// `w` x `h` framebuffer; the error and the pixels, bottom-left first.
fn resolve_n(read: GLuint, w: GLsizei, h: GLsizei) -> (GLenum, Vec<[u8; 4]>, Fbo) {
    let mut fb = 0;
    let mut rb = 0;
    // SAFETY: plain GL calls; names made here and owned by the Fbo.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        assert_eq!(restore(rb, 0, w, h), GL_NO_ERROR);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        let buf = GL_COLOR_ATTACHMENT0;
        glDrawBuffers(1, &buf);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, w, h, 0, 0, w, h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    let e = err();
    let mut v = vec![[0u8; 4]; (w * h) as usize];
    // SAFETY: room for w * h RGBA8 pixels.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void);
    }
    (e, v, Fbo { fb, rbs: vec![rb] })
}

/// The same program, uniform colour of `COLOUR` (the "GPU" paints what the
/// test says; the program only has to compile and bind).
fn setup() -> MutexGuard<'static, ()> {
    let g = context();
    use_program();
    g
}

/* ---- the clear tests ------------------------------------------------------ */

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const REDF: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREENF: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// Left of x = 0: pixel columns 0..=3 of 8, every sample.
static LEFT: [f32; 24] = [
    -1.0, -1.0, 0.0, 1.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, -1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, -1.0, 1.0,
    0.0, 1.0,
];

/// Every channel within `tol`.
fn near(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a.iter().zip(&b).all(|(x, y)| x.abs_diff(*y) <= tol)
}

fn same(got: &[[u8; 4]], want: impl Fn(usize, usize) -> [u8; 4], what: &str) {
    assert_eq!(got.len(), 64);
    for (i, g) in got.iter().enumerate() {
        let (x, y) = (i % 8, i / 8);
        assert!(near(*g, want(x, y), 1), "{what}: pixel {x} {y} is {g:?}, want {:?}", want(x, y));
    }
}

/// The GPU address of renderbuffer `rb`'s storage.
fn rb_gpu(rb: GLuint) -> u64 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Renderbuffer, rb).expect("a renderbuffer name");
    c.renderbuffer_object(slot).expect("a renderbuffer").mem.gpu
}

/// The id the back end keeps renderbuffer `rb`'s depth under.
fn ds_id(rb: GLuint) -> u32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Renderbuffer, rb).expect("a renderbuffer name");
    context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
}

/// What the back end was handed since the last take: the clears alone (no
/// vertices), and the draws (a clear the GL core folds into the draw after
/// it arrives as that draw's `do_clear` / `do_clear_depth`).
fn take_seen() -> (Vec<Seen>, Vec<Seen>) {
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().partition(|s| !s.draws)
}

/// The 4x kicks so far, each storing into renderbuffer `rb`.
fn kicks_into(rb: GLuint) -> Vec<yakogl::osal::render::PvrRenderKick> {
    let ks = rig::four_sample_kicks();
    for (_, e) in &ks {
        assert_eq!(rig::emit_address(e[0]), rb_gpu(rb), "a 4x kick stores into the renderbuffer");
    }
    ks.into_iter().map(|(k, _)| k).collect()
}

/// glClear of a 4x RGBA8 FBO, then a resolve to 1x: the clear colour
/// everywhere. The clear is the frame's background object (no quad, no
/// vertices, four samples), one 4x kick that starts every tile from the
/// packed colour and stores into the renderbuffer.
#[test]
fn a_clear_of_a_4x_fbo_resolves_to_the_clear_colour() {
    let _g = setup();
    let fbo = framebuffer(4, false).expect("4x storage");
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(COLOUR[0], COLOUR[1], COLOUR[2], COLOUR[3]);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let (e, px, _d) = resolve_n(fbo.fb, 8, 8);
    assert_eq!(e, GL_NO_ERROR, "{:?}", rig::logs());
    let (clears, draws) = take_seen();
    assert!(draws.is_empty(), "{draws:?}");
    assert_eq!(clears.len(), 1, "{clears:?}");
    let c = &clears[0];
    assert!(c.do_clear && !c.clear_quad && !c.scissor, "{c:?}");
    /* bit 0: the framebuffer's one draw buffer (glDrawBuffers {COLOR_ATTACHMENT0}) */
    assert_eq!((c.samples, c.clear_rgba, c.clear_target_mask), (4, COLOUR, 1));
    let ks = kicks_into(fbo.rbs[0]);
    assert_eq!(ks.len(), 1, "one 4x kick: {:?}", rig::logs());
    assert_eq!(ks[0].frag.usc_clear_register[0], packed(COLOUR8), "the packed clear colour");
    same(&px, |_, _| COLOUR8, "resolved clear");
}

/// A whole clear to red, then a scissored clear to green of (2, 1) 3x4:
/// after the resolve only the rectangle is green. The scissored clear is a
/// clear quad of the scissor rectangle in the same 4x frame.
#[test]
fn a_scissored_clear_changes_only_the_rectangle() {
    let _g = setup();
    let fbo = framebuffer(4, false).expect("4x storage");
    clear(REDF);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(2, 1, 3, 4);
        glClearColor(GREENF[0], GREENF[1], GREENF[2], GREENF[3]);
        glClear(GL_COLOR_BUFFER_BIT);
        glDisable(GL_SCISSOR_TEST);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let (e, px, _d) = resolve_n(fbo.fb, 8, 8);
    assert_eq!(e, GL_NO_ERROR, "{:?}", rig::logs());
    let (clears, _) = take_seen();
    let quads: Vec<&Seen> = clears.iter().filter(|c| c.clear_quad).collect();
    assert_eq!(quads.len(), 1, "one clear quad: {clears:?}");
    assert!(quads[0].scissor && quads[0].samples == 4, "{:?}", quads[0]);
    assert_eq!((quads[0].scissor_rect, quads[0].clear_rgba), ([2, 1, 3, 4], GREENF));
    assert!(clears.iter().any(|c| c.do_clear && !c.clear_quad && c.clear_rgba == REDF), "{clears:?}");
    assert_eq!(kicks_into(fbo.rbs[0]).len(), 1, "one 4x frame: {:?}", rig::logs());
    let inside = |x: usize, y: usize| (2..5).contains(&x) && (1..5).contains(&y);
    same(&px, |x, y| if inside(x, y) { GREEN } else { RED }, "scissored clear");
}

/// glClearBufferfv(GL_COLOR, 0, ..) on colour attachment 0 of a 4x FBO: the
/// colour everywhere after the resolve. Handed as a whole clear of draw
/// buffer 0 (`clear_target_mask` bit 0), the background object.
#[test]
fn glclearbufferfv_on_colour_attachment_0_resolves_to_the_colour() {
    let _g = setup();
    let fbo = framebuffer(4, false).expect("4x storage");
    // SAFETY: four floats.
    unsafe { glClearBufferfv(GL_COLOR, 0, COLOUR.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
    let (e, px, _d) = resolve_n(fbo.fb, 8, 8);
    assert_eq!(e, GL_NO_ERROR, "{:?}", rig::logs());
    let (clears, _) = take_seen();
    assert_eq!(clears.len(), 1, "{clears:?}");
    let c = &clears[0];
    assert!(c.do_clear && !c.clear_quad, "{c:?}");
    assert_eq!((c.samples, c.clear_rgba), (4, COLOUR));
    assert_eq!(c.clear_target_mask, 1, "draw buffer 0 alone: {c:?}");
    let ks = kicks_into(fbo.rbs[0]);
    assert_eq!(ks.len(), 1, "{:?}", rig::logs());
    assert_eq!(ks[0].frag.usc_clear_register[0], packed(COLOUR8));
    same(&px, |_, _| COLOUR8, "glClearBufferfv");
}

/// A clear to red, then a draw of green over the left half (columns 0..=3),
/// then the resolve: green left, red right. Clear and draw are one 4x frame.
#[test]
fn a_clear_then_a_draw_over_half_resolves_to_both() {
    let _g = setup();
    let fbo = framebuffer(4, false).expect("4x storage");
    let img: Vec<u32> = (0..64).map(|i| if i % 8 < 4 { packed(GREEN) } else { rig::KEEP }).collect();
    rig::with_platform(|p| p.paint = Some(img));
    clear(REDF);
    assert_eq!(draw(&LEFT, 6).samples, 4);
    let (e, px, _d) = resolve_n(fbo.fb, 8, 8);
    assert_eq!(e, GL_NO_ERROR, "{:?}", rig::logs());
    let ks = kicks_into(fbo.rbs[0]);
    assert_eq!(ks.len(), 1, "the clear and the draw are one 4x frame: {:?}", rig::logs());
    assert_eq!(ks[0].frag.usc_clear_register[0], packed(RED));
    same(&px, |x, _| if x < 4 { GREEN } else { RED }, "clear then half draw");
}

/// A depth clear to 0.5, then a depth-tested (LESS) draw of the edge quad at
/// window depth 0.25: the 4x kick's background depth is 0.5, and the depth
/// resolve into a 1x FBO keeps sample 0: the drawn depth in columns 0..=2,
/// the clear depth in columns 4..=7, column 3 one of the two in every row.
/// The colour (the clear, then the draw over columns 0..=2 and half of 3)
/// resolves with the edge averaged.
#[test]
fn a_depth_clear_then_a_depth_tested_draw() {
    let _g = setup();
    let fbo = framebuffer(4, true).expect("4x storage");
    rig::with_platform(|p| p.paint = Some(edge_image()));
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 0.0, 0.0, 0.0);
        glClearDepthf(0.5);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
    }
    program(COLOUR, -0.5);
    let d = draw(&EDGE, 6);
    /* the clear is folded into the draw (one GlesDraw, `do_clear_depth`) */
    assert!(d.depth_test && d.samples == 4, "{d:?}");
    assert!(d.do_clear_depth && d.clear_depth == 0.5, "{d:?}");
    let ks = kicks_into(fbo.rbs[0]);
    assert_eq!(ks.len(), 1, "{:?}", rig::logs());
    assert_eq!(ks[0].frag.isp_bgobjdepth, 0x80_0000, "the background depth is 0.5 (1.0 = 2^24)");
    let (e, px, _d) = resolve_n(fbo.fb, 8, 8);
    assert_eq!(e, GL_NO_ERROR, "{:?}", rig::logs());
    same(
        &px,
        |x, _| match x {
            0..=2 => COLOUR8,
            3 => EDGE8,
            _ => [0; 4],
        },
        "colour",
    );
    let dst = framebuffer(0, true).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glDisable(GL_DEPTH_TEST);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_DEPTH_BUFFER_BIT, GL_NEAREST);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", rig::logs());
        glFinish();
    }
    let mut depth = vec![-1.0f32; 64];
    // SAFETY: 8 rows of 8 floats.
    let rc = unsafe { yakogl::pvr::backend::pvr_backend_depth_resolve(ds_id(dst.rbs[1]), depth.as_mut_ptr(), 8, 8, 8) };
    assert_eq!(rc, 0, "{:?}", rig::logs());
    let word = |d: f32| (d * 16_777_215.0).round() as u32;
    let (drawn, cleared) = (rig::DEPTH_COVERED, 0x80_0000);
    let col3 = word(depth[3]);
    assert!(col3 == drawn || col3.abs_diff(cleared) <= 1, "column 3 is one sample: {col3:#x}");
    for y in 0..8 {
        for x in 0..8 {
            let d = word(depth[y * 8 + x]);
            match x {
                0..=2 => assert_eq!(d, drawn, "drawn depth ({x},{y})"),
                3 => assert_eq!(d, col3, "column 3 is sample 0's in every row ({x},{y})"),
                _ => assert!(d.abs_diff(cleared) <= 1, "cleared depth 0.5 ({x},{y}): {d:#x}"),
            }
        }
    }
}
