// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin; host only):
//! every 4x default surface owns the image of its samples, and its draws use
//! it (issue #24, plan #583 item ms-surface-samples).
//!
//! All top-down 4x windows shared the back end's one sample scratch, so
//! drawing surfaces A, B, A started A's second pass on B's samples; a 4x
//! pbuffer's samples were a slot of the sample store; and a 4x surface lent
//! through the C entries was drawn single-sampled unless `gc_debug_msaa` was
//! on, although GL_SAMPLES said 4. Now an EGL window, a pbuffer and a lent
//! surface each have an image of samples beside their depth
//! (`vivante::ms_colour::layout_of`; gl/framebuffer.rs `WINDOW_SAMPLES`):
//! every draw into the default framebuffer goes into it, and the back end
//! averages it into the surface's rows where the stream leaves the surface
//! and at the end of each kick (`vivante::backend`'s `MsSurface`). This file
//! checks, through EGL and GL:
//!
//! - two 4x surfaces drawn in turn (top-down windows, bottom-up windows,
//!   pbuffers) draw into different images, and the second pass on the first
//!   one finds its own samples;
//! - a double-buffered window keeps one image for all of its colour
//!   buffers: a swap reloads nothing, whether the buffers are destroyed or
//!   preserved, and a preserved frame is carried over by rows;
//! - a framebuffer object drawn between two draws into the window: the
//!   window's rows are averaged before the object is drawn, the object is
//!   drawn single-sampled in its own storage, and the window's second draw
//!   finds its samples;
//! - glReadPixels and glBlitFramebuffer from the window read averaged rows;
//! - a size off the resolve engine's 16 x 4 pixels and a view into a wider
//!   buffer: the picture is right and the pixels beside the view are left
//!   alone; such a window without a CPU view is not created
//!   (EGL_BAD_MATCH), and such a lent surface has one sample;
//! - a failed allocation of the samples on each path (window, pbuffer, lent
//!   at creation, lent by a bind) leaves nothing allocated and the surface
//!   before it bound;
//! - the samples are freed with the surface, with the context that owns
//!   them and by a bind that replaces them, and kept by a bind of a surface
//!   of the same size and sample count;
//! - a lent 4x surface is drawn with 4 samples with `gc_debug_msaa` off, in
//!   every build; the pixels in its rows before it is bound are not loaded
//!   (the documented limit).
//!
//! The 4x EGL config is offered only with `gc_debug_msaa` on, so the EGL
//! cases need `test-knobs`; the lent ones run in every build. None needs
//! `msaa-fbo`.
//!
//! The stand-in OSAL and its model of the pixel and resolve engines are
//! those of `tests/common/gc_msaa_model.rs`, with a table in front that maps
//! a native window and can refuse one allocation. Each draw's coverage is
//! the layer the case queues for it. What the part draws with these words
//! is the Armadillo-X2's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ms_surface
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_ms_surface
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs,msaa-fbo --test gc_ms_surface
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
/* the GL helpers are those of tests/es3_msaa_gc.rs; this file uses part of
 * them, and less without `test-knobs` */
#![allow(dead_code, unused_imports)]

use core::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use yakogl::backend::{GLES_SURF_RGB565, GLES_SURF_RGBA8888};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{self, osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::ms_colour;
use yakogl::vivante::msaa_fbo;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the OSAL in front of the model's: windows, and one refused allocation */

/// The model's table, which the entries below forward to.
static BASE: AtomicUsize = AtomicUsize::new(0);
/// A mapped window has no CPU view.
static BLIND: AtomicBool = AtomicBool::new(false);
/// Bytes a mapped window starts past an address of 64.
static ROWS_OFF: AtomicU64 = AtomicU64::new(0);
/// Allocations of exactly this many bytes are counted; 0: none.
static COUNT_BYTES: AtomicUsize = AtomicUsize::new(0);
static COUNTED: AtomicUsize = AtomicUsize::new(0);
/// The counted allocation that is refused, from 1; 0: none.
static REFUSE_AT: AtomicUsize = AtomicUsize::new(0);
/// The buffers `present` was given, in order.
static PRESENTED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn base() -> &'static OsalOps {
    // SAFETY: the model's static table, stored by `install`.
    unsafe { &*(BASE.load(Ordering::Relaxed) as *const OsalOps) }
}

unsafe extern "C" fn x_init(_platform: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn x_gpu_alloc(heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == COUNT_BYTES.load(Ordering::Relaxed)
        && COUNTED.fetch_add(1, Ordering::Relaxed) + 1 == REFUSE_AT.load(Ordering::Relaxed)
    {
        return -12;
    }
    // SAFETY: the caller's arguments, handed on.
    unsafe { base().gpu_alloc.expect("the model allocates")(heap, size, flags, out) }
}

/// The window's pages: memory of the model's, so that its resolve engine can
/// write them, at `ROWS_OFF` past an address of 64 and with a CPU view unless
/// `BLIND`. The library never frees a window's mapping.
unsafe extern "C" fn x_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    let off = ROWS_OFF.load(Ordering::Relaxed);
    // SAFETY: the caller's descriptor; the allocation holds `size + 64` bytes.
    unsafe {
        let rc = base().gpu_alloc.expect("the model allocates")(heap, size + 64, flags, out);
        if rc != 0 {
            return rc;
        }
        let o = &mut *out;
        core::slice::from_raw_parts_mut(o.cpu as *mut u8, size + 64).fill(SENTINEL);
        o.gpu += off;
        o.cpu = if BLIND.load(Ordering::Relaxed) {
            core::ptr::null_mut()
        } else {
            (o.cpu as *mut u8).add(off as usize).cast()
        };
        o.phys = phys;
        o.size = size;
        o.impl_ = core::ptr::null_mut();
    }
    0
}

/// A window whose pages are put behind a pool range: the model has no page
/// tables, so the range's own memory stands for them.
unsafe extern "C" fn x_mmu_map(_gpu: u64, _phys: u64, _size: usize, _flags: u32) -> i32 {
    0
}

unsafe extern "C" fn x_present(mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    // SAFETY: the library passes one of its buffers.
    PRESENTED.lock().unwrap().push(unsafe { (*mem).gpu });
    0
}

/// How the board maps a native window.
#[derive(Clone, Copy, PartialEq)]
enum Map {
    /// `map_phys`: the pages at an address of their own.
    Phys,
    /// `mmu_map` alone: behind a pool range, with no CPU view.
    Mmu,
}

/// Put a table in front of the model's (which `on_gc7000` just installed):
/// a native window is mapped as `map` says, and the board can show a buffer
/// when `present`, which makes EGL double-buffer a window.
fn install(map: Map, present: bool) {
    let model = osal::ops().expect("the model's table") as *const OsalOps;
    BASE.store(model as usize, Ordering::Relaxed);
    for flag in [&COUNT_BYTES, &COUNTED, &REFUSE_AT] {
        flag.store(0, Ordering::Relaxed);
    }
    BLIND.store(false, Ordering::Relaxed);
    ROWS_OFF.store(0, Ordering::Relaxed);
    PRESENTED.lock().unwrap().clear();
    // SAFETY: a bitwise copy of a static table of plain data, leaked; the
    // model's lock serialises the tests.
    unsafe {
        let mut t = core::ptr::read(model);
        t.init = Some(x_init);
        t.gpu_alloc = Some(x_gpu_alloc);
        t.map_phys = (map == Map::Phys).then_some(x_map_phys as _);
        t.mmu_map = (map == Map::Mmu).then_some(x_mmu_map as _);
        t.present = present.then_some(x_present as _);
        osal_set_ops(Box::leak(Box::new(t)));
    }
}

/// Refuse the `nth` allocation of `bytes` bytes from here on (1: the next).
fn refuse(bytes: usize, nth: usize) {
    COUNT_BYTES.store(bytes, Ordering::Relaxed);
    COUNTED.store(0, Ordering::Relaxed);
    REFUSE_AT.store(nth, Ordering::Relaxed);
}

fn refuse_none() {
    REFUSE_AT.store(0, Ordering::Relaxed);
}

/* ---- what the cases look at ---------------------------------------------- */

/// The image of samples of a `w` x `h` RGBA8888 surface.
fn ms_layout(w: u32, h: u32) -> ms_colour::Layout {
    ms_colour::layout_of(w, h, GLES_SURF_RGBA8888).expect("a layout of samples")
}

/// The start of every live allocation.
fn live() -> Vec<u64> {
    with_platform(|p| p.sizes.keys().copied().collect())
}

/// Pixel (`x`, `y`) of rows at `gpu`, `pitch` pixels apart, as GL R,G,B,A
/// (the pixel engine stores B,G,R,A).
fn row_px(gpu: u64, pitch: u32, x: u32, y: u32) -> [u8; 4] {
    with_platform(|p| {
        let b = bytes(p, gpu + u64::from((y * pitch + x) * 4), 4);
        [b[2], b[1], b[0], b[3]]
    })
}

/// The rows of the current context's default surface.
fn rows() -> u64 {
    context::current().expect("a current context").default_surface.gpu
}

/// GL_SAMPLES and GL_SAMPLE_BUFFERS of the bound framebuffer.
fn samples() -> (GLint, GLint) {
    (geti(GL_SAMPLES), geti(GL_SAMPLE_BUFFERS))
}

/// RGBA8 of pixel (`x`, `y`) of the read framebuffer.
fn read_px(x: i32, y: i32) -> [u8; 4] {
    let mut p = [0xeeu8; 4];
    // SAFETY: four writable bytes.
    unsafe { glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels");
    p
}

/// Red left of pixel column 8, blue right of it, and half of each in it:
/// what [`left_half_edge`] over a whole red surface resolves to, turned
/// round (`all(BLUE8)`, then `left_half_edge(RED8)`).
fn assert_red_blue(px: impl Fn(u32) -> [u8; 4], what: &str) {
    assert_eq!(px(2), RED8, "{what}: left of the edge");
    assert_eq!(px(13), BLUE8, "{what}: right of the edge");
    let edge = px(8);
    assert!(near(edge, [128, 0, 128, 255]), "{what}: the edge pixel has two samples of each: {edge:?}");
}

/// A whole-surface draw and a half-covering one that leave the stream open
/// (`draw_quad` of the shared helpers finishes it).
fn draw_open(right: f32, rgba: [f32; 4]) {
    let quad = [-1.0, -1.0, 0.5, 1.0, right, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, right, 1.0, 0.5, 1.0];
    colour_program(rgba);
    // SAFETY: plain GL calls; the draw copies the vertices before it returns.
    unsafe {
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(err(), GL_NO_ERROR, "the draw");
}

/// The application draws of `case` as the back end got them. `case` draws
/// with [`draw_open`]: the shared `draw_quad` takes the record itself.
fn seen(case: impl FnOnce()) -> Vec<Seen> {
    SEEN.lock().unwrap().clear();
    case();
    core::mem::take(&mut *SEEN.lock().unwrap()).into_iter().filter(|s| s.draws).collect()
}

/// A context the case made on a lent surface: destroyed when it goes, also
/// by a failed assertion (the pool has one slot beside the model's own).
struct Lent(*mut GlContext);

impl Drop for Lent {
    fn drop(&mut self) {
        // SAFETY: a context `create` made; no reference to it is held.
        unsafe {
            glFinish();
            context::gl_context_destroy(self.0);
        }
    }
}

/* ---- lent surfaces (every build) ------------------------------------------ */

/// The heap the cases' own rows come from.
const LENT_HEAP: u64 = 0x1000_0000;

/// Rows for a `w` x `h` RGBA8888 surface of the caller's, `pitch` pixels
/// apart, every byte [`SENTINEL`].
fn lend(pitch: u32, h: u32) -> OsalGpuMem {
    let mut m = OsalGpuMem::ZERO;
    let bytes = (pitch * h * 4) as usize;
    assert_eq!(osal::gpu_alloc(LENT_HEAP, bytes, 0, &mut m), 0, "{bytes} bytes");
    with_platform(|p| gc_msaa_model::bytes(p, m.gpu, bytes).fill(SENTINEL));
    m
}

/// A context on the lent surface `m`, current; `None` when it is refused.
fn try_create(m: &OsalGpuMem, w: u32, h: u32, samples: u8) -> Option<Lent> {
    let mut m = *m;
    // SAFETY: a live descriptor, read during the call; no reference to a
    // context is held.
    let c = unsafe {
        context::gl_context_create_for_surface(&mut m, w, h, GLES_SURF_RGBA8888, samples, context::GROUP_NONE)
    };
    (!c.is_null()).then_some(Lent(c))
}

fn create(m: &OsalGpuMem, w: u32, h: u32, samples: u8) -> Lent {
    try_create(m, w, h, samples).expect("a context on the lent surface")
}

fn bind_lent(m: &OsalGpuMem, w: u32, h: u32, samples: u8) -> i32 {
    let mut m = *m;
    // SAFETY: as above.
    unsafe { context::gl_context_bind_surface(&mut m, w, h, GLES_SURF_RGBA8888, samples) }
}

fn destroy(c: Lent) {
    drop(c);
}

/// A lent 4x surface is drawn with its four samples whatever `gc_debug_msaa`
/// says (it is off here), in every build: GL_SAMPLES is 4, the draws go
/// into an image of samples the context made beside the depth, and the
/// resolve engine averages them into the lent rows. Before, such a surface
/// was top-down and so followed the window's knob: drawn single-sampled with
/// GL_SAMPLES 4.
#[test]
fn a_lent_4x_surface_is_drawn_with_4_samples_with_the_knob_off() {
    on_gc7000(|| {
        let m = lend(SIZE, SIZE);
        let before = live();
        let c = create(&m, SIZE, SIZE, 4);
        assert_eq!(samples(), (4, 1));
        let made: Vec<u64> = live().into_iter().filter(|a| !before.contains(a)).collect();
        assert_eq!(made.len(), 2, "the depth and the samples: {made:x?}");

        let (mark, refused, r0) = (ms_draws(), gc_refused_draws(), resolves());
        expect_layers([all(BLUE8), left_half_edge(RED8)]);
        let s = [draw(BLUE), draw_left_of(HALF_EDGE_X, 0.5, RED)];
        let into = ms_draws_since(mark);
        assert_eq!(gc_refused_draws(), refused, "nothing refused");
        assert_eq!(into.len(), 2, "both draws are 4x draws");
        assert!(into[0] == into[1] && made.contains(&into[0]) && into[0] != m.gpu, "into the samples: {into:x?}");
        assert_eq!(into[0] % u64::from(ms_layout(SIZE, SIZE).align), 0, "on the layout's alignment");
        for d in &s {
            assert_eq!((d.samples, d.tiled, d.targets[0].0), (4, true, into[0]), "what the back end got");
            assert_eq!(d.pitch, ms_layout(SIZE, SIZE).pitch / 4, "a row of samples");
        }
        let res = resolves_since(r0);
        assert!(!res.is_empty() && res.iter().all(|&r| r == (into[0], m.gpu)), "averaged into the lent rows: {res:x?}");
        assert_red_blue(|x| row_px(m.gpu, SIZE, x, 8), "the lent rows");
        assert_red_blue(|x| read_px(x as i32, 8), "glReadPixels");
        assert_eq!(msaa_fbo::slots(), 0, "the sample store keeps nothing for it");
        destroy(c);
        assert!(!allocation_live(into[0]), "the samples go with the context");
        assert!(allocation_live(m.gpu), "the lent rows are the caller's");
    });
}

/// The documented limit: what is in a lent 4x surface's rows before it is
/// bound is not loaded into the samples. A draw that covers half of the
/// surface leaves the other half as the new image was (zero), not as the
/// rows were.
#[test]
fn pixels_in_a_lent_4x_surface_before_it_is_bound_are_not_loaded() {
    on_gc7000(|| {
        let m = lend(SIZE, SIZE);
        let c = create(&m, SIZE, SIZE, 4);
        assert_eq!(row_px(m.gpu, SIZE, 13, 8), [SENTINEL; 4], "the caller's pixels");
        let mark = ms_draws();
        expect_layers([left_half_edge(RED8)]);
        draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(ms_draws_since(mark).len(), 1, "the draw alone: no draw loads the rows");
        assert_eq!(row_px(m.gpu, SIZE, 2, 8), RED8);
        assert_eq!(row_px(m.gpu, SIZE, 13, 8), [0; 4], "the image's zero, not the rows' pixels");
        destroy(c);
    });
}

/// A bind keeps the samples by the depth's rule: a surface of the same size
/// and sample count has the same image with its contents (the next colour
/// buffer of a swap); any other one frees it, and a 4x one gets a new,
/// zeroed image.
#[test]
fn a_bind_keeps_the_samples_of_a_surface_of_the_same_size() {
    on_gc7000(|| {
        let (a, b) = (lend(SIZE, SIZE), lend(SIZE, SIZE));
        let c = create(&a, SIZE, SIZE, 4);
        let mark = ms_draws();
        expect_layers([all(BLUE8)]);
        draw(BLUE);
        let first = ms_draws_since(mark)[0];

        let before = live();
        assert_eq!(bind_lent(&b, SIZE, SIZE, 4), 0);
        assert_eq!(live(), before, "the same size and count: nothing allocated or freed");
        let (mark, r0) = (ms_draws(), resolves());
        expect_layers([left_half_edge(RED8)]);
        draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(ms_draws_since(mark), [first], "into the same image");
        assert_eq!(resolves_since(r0).last(), Some(&(first, b.gpu)), "averaged into the new rows");
        assert_red_blue(|x| row_px(b.gpu, SIZE, x, 8), "the samples' contents came along");

        /* one sample: no image; then four again: a new one, zeroed */
        assert_eq!(bind_lent(&a, SIZE, SIZE, 1), 0);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert!(!allocation_live(first), "a surface of one sample keeps no image");
        assert_eq!(samples(), (0, 0));
        assert_eq!(bind_lent(&b, SIZE, SIZE, 4), 0);
        let mark = ms_draws();
        expect_layers([left_half_edge(RED8)]);
        draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(ms_draws_since(mark).len(), 1);
        assert_eq!(row_px(b.gpu, SIZE, 13, 8), [0; 4], "a new image starts zeroed");
        destroy(c);
    });
}

/// A lent surface whose rows the resolve engine cannot write (a size off
/// 16 x 4 pixels) and that has no CPU view to copy through has one sample:
/// GL_SAMPLES says so and its draws are single-sampled draws into the rows.
/// With a CPU view the same size keeps its four samples, and the picture
/// goes through the padded temporary into a view of a wider buffer without
/// touching the pixels beside it.
#[test]
fn an_unaligned_lent_surface_needs_a_cpu_view_for_its_samples() {
    const W: u32 = 20;
    const H: u32 = 10;
    const PITCH: u32 = 32;
    on_gc7000(|| {
        with_platform(|p| p.extent = Some((W, H)));
        let m = lend(PITCH, H);

        /* with the CPU view: four samples, through the temporary */
        let before = live();
        let c = create(&m, W, H, 4);
        let made: Vec<u64> = live().into_iter().filter(|a| !before.contains(a)).collect();
        assert_eq!(made.len(), 2, "the depth and the samples: {made:x?}");
        assert_eq!(samples(), (4, 1));
        assert_eq!(context::set_default_pitch(PITCH), 0, "a view into a wider buffer");
        let (mark, refused) = (ms_draws(), gc_refused_draws());
        expect_layers([all(RED8)]);
        let s = draw(RED);
        assert_eq!((ms_draws_since(mark).len(), gc_refused_draws()), (1, refused), "drawn 4x, not refused");
        assert_eq!(s.samples, 4);
        for (x, y) in [(0, 0), (W - 1, 0), (7, H - 1), (W - 1, H - 1)] {
            assert_eq!(row_px(m.gpu, PITCH, x, y), RED8, "({x}, {y}) of the view");
        }
        for (x, y) in [(W, 0), (PITCH - 1, 3), (W, H - 1)] {
            assert_eq!(row_px(m.gpu, PITCH, x, y), [SENTINEL; 4], "({x}, {y}) beside the view is left alone");
        }
        destroy(c);
        assert!(made.iter().all(|&a| !allocation_live(a)), "the depth and the samples are freed");

        /* without it: one sample, and a log line */
        let blind = OsalGpuMem { cpu: core::ptr::null_mut(), ..m };
        let c = create(&blind, W, H, 4);
        assert_eq!(samples(), (0, 0), "one sample");
        let (mark, refused) = (ms_draws(), gc_refused_draws());
        let s = draw(RED);
        assert_eq!((ms_draws_since(mark).len(), gc_refused_draws()), (0, refused), "drawn, single-sampled");
        assert_eq!((s.samples, s.tiled, s.targets[0].0), (1, false, m.gpu), "into the rows");
        /* by a bind too, in place of a 4x surface */
        let aligned = lend(SIZE, SIZE);
        assert_eq!(bind_lent(&aligned, SIZE, SIZE, 4), 0);
        assert_eq!(samples(), (4, 1));
        assert_eq!(bind_lent(&blind, W, H, 4), 0);
        assert_eq!(samples(), (0, 0), "one sample by a bind");
        /* a size the resolve engine writes needs no CPU view */
        let blind16 = OsalGpuMem { cpu: core::ptr::null_mut(), ..aligned };
        assert_eq!(bind_lent(&blind16, SIZE, SIZE, 4), 0);
        assert_eq!(samples(), (4, 1), "16 x 16 at an address of 64 bytes");
        destroy(c);
    });
}

/// With no memory for the samples a lent surface is not taken: the creation
/// answers null and keeps nothing, and the bind answers `-ENOMEM`, keeps
/// nothing and leaves the surface before it bound with its depth.
#[test]
fn a_lent_surface_without_memory_for_its_samples_is_refused() {
    on_gc7000(|| {
        install(Map::Phys, false);
        let m = lend(SIZE, SIZE);
        let bytes = ms_layout(SIZE, SIZE).bytes as usize;
        let before = live();
        /* the depth of a 4x surface has the same bytes and comes first */
        refuse(bytes, 2);
        assert!(try_create(&m, SIZE, SIZE, 4).is_none(), "no memory for the samples");
        assert_eq!(COUNTED.load(Ordering::Relaxed), 2, "the depth, then the samples");
        assert_eq!(live(), before, "the depth is given back");
        refuse_none();

        /* the context slot was not taken by the failure */
        let c = create(&m, SIZE, SIZE, 1);
        let other = lend(SIZE, SIZE);
        let with_other = live();
        refuse(bytes, 2);
        assert_eq!(bind_lent(&other, SIZE, SIZE, 4), -12, "-ENOMEM");
        refuse_none();
        assert_eq!(live(), with_other, "nothing kept, nothing of the bound surface freed");
        let ctx = context::current().expect("a current context");
        assert_eq!((ctx.default_surface.gpu, ctx.default_samples), (m.gpu, 1), "the surface before it is bound");
        let s = draw(RED);
        assert_eq!((s.samples, s.targets[0].0), (1, m.gpu), "and drawn as before");
        assert_eq!(err(), GL_NO_ERROR);
        destroy(c);
    });
}

/* ---- EGL surfaces (the 4x config needs `gc_debug_msaa`: test-knobs) ------- */

#[cfg(feature = "test-knobs")]
mod egl_surfaces {
    use super::*;
    use yakogl::gl::es3::*;
    use yakogl::vivante::backend::gc_debug_set_msaa;

    struct Rig {
        dpy: EGLDisplay,
        cfg: EGLConfig,
        ctx: EGLContext,
    }

    /// The RGBA8888 config of four samples.
    fn config_4x(dpy: EGLDisplay) -> EGLConfig {
        let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
        let mut n = 0;
        // SAFETY: room for eight configs and one value.
        unsafe {
            assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
            all[..n as usize]
                .iter()
                .copied()
                .find(|&c| {
                    let get = |a| {
                        let mut v = 0;
                        assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
                        v
                    };
                    get(EGL_SAMPLES) == 4 && get(EGL_RED_SIZE) == 8
                })
                .expect("a 4x config")
        }
    }

    /// Run `case` on the model with the window table of `map` and `present`
    /// in front, EGL up, `gc_debug_msaa` on (the 4x config is offered only
    /// then) and a context of the 4x config.
    fn on_egl(map: Map, present: bool, case: impl FnOnce(&Rig)) {
        on_gc7000(|| {
            install(map, present);
            gc_debug_set_msaa(1);
            // SAFETY: the model's lock serialises the tests; plain EGL calls
            // with an EGL_NONE-terminated list.
            let rig = unsafe {
                let dpy = eglGetDisplay(core::ptr::null_mut());
                assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
                let cfg = config_4x(dpy);
                let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
                let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
                assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
                Rig { dpy, cfg, ctx }
            };
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&rig)));
            // SAFETY: a live display.
            unsafe { eglTerminate(rig.dpy) };
            gc_debug_set_msaa(0);
            if let Err(e) = r {
                std::panic::resume_unwind(e);
            }
        });
    }

    /// A native window of `w` x `h` RGBA8888 pixels, `pitch` pixels a row.
    #[derive(Clone, Copy)]
    struct Win {
        w: u32,
        h: u32,
        pitch: u32,
        bottom_up: bool,
        /// Rendered in place (EGL_SINGLE_BUFFER), as every window is where
        /// the board shows no buffer.
        single: bool,
    }

    const PLAIN: Win = Win { w: SIZE, h: SIZE, pitch: SIZE, bottom_up: false, single: true };

    impl Rig {
        /// eglCreateWindowSurface of `win` on the 4x config.
        fn try_window(&self, win: Win) -> EGLSurface {
            let mut native = GlesNativeWindow {
                phys: 0x8000_0000,
                width: win.w,
                height: win.h,
                stride_bytes: win.pitch * 4,
                format: GLES_NATIVE_FORMAT_RGBA8888 | if win.bottom_up { GLES_NATIVE_WINDOW_BOTTOM_UP } else { 0 },
            };
            let list = [EGL_RENDER_BUFFER, if win.single { EGL_SINGLE_BUFFER } else { EGL_BACK_BUFFER }, EGL_NONE];
            // SAFETY: a native window description, read during the call.
            unsafe { eglCreateWindowSurface(self.dpy, self.cfg, &mut native, list.as_ptr()) }
        }

        fn window(&self, win: Win) -> EGLSurface {
            let s = self.try_window(win);
            // SAFETY: a plain EGL call.
            assert!(!s.is_null(), "a 4x window {}x{}: 0x{:x}", win.w, win.h, unsafe { eglGetError() });
            s
        }

        fn try_pbuffer(&self, w: u32, h: u32) -> EGLSurface {
            let list = [EGL_WIDTH, w as EGLint, EGL_HEIGHT, h as EGLint, EGL_NONE];
            // SAFETY: the attribute list ends with EGL_NONE.
            unsafe { eglCreatePbufferSurface(self.dpy, self.cfg, list.as_ptr()) }
        }

        fn pbuffer(&self) -> EGLSurface {
            let s = self.try_pbuffer(SIZE, SIZE);
            // SAFETY: a plain EGL call.
            assert!(!s.is_null(), "a 4x pbuffer: 0x{:x}", unsafe { eglGetError() });
            s
        }

        fn current(&self, s: EGLSurface) {
            // SAFETY: a surface and a context of this display.
            unsafe { assert_eq!(eglMakeCurrent(self.dpy, s, s, self.ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError()) };
            assert_eq!(samples(), (4, 1), "a 4x surface");
        }

        fn release(&self) {
            let none = core::ptr::null_mut();
            // SAFETY: a live display.
            unsafe { assert_eq!(eglMakeCurrent(self.dpy, none, none, none), 1) };
        }

        fn destroy(&self, s: EGLSurface) {
            // SAFETY: a surface of this display.
            unsafe { assert_eq!(eglDestroySurface(self.dpy, s), 1, "eglDestroySurface: 0x{:x}", eglGetError()) };
        }

        fn swap(&self, s: EGLSurface) {
            // SAFETY: the current surface of this display.
            unsafe { assert_eq!(eglSwapBuffers(self.dpy, s), 1, "eglSwapBuffers: 0x{:x}", eglGetError()) };
        }
    }

    fn egl_error() -> EGLint {
        // SAFETY: a plain EGL call.
        unsafe { eglGetError() }
    }

    /// Two 4x surfaces drawn in turn, A, B, A, without a clear in A's second
    /// pass: each has an image of samples of its own, and A's second pass
    /// finds A's samples. With the one shared scratch, A's second pass
    /// started on B's samples.
    #[test]
    fn two_4x_surfaces_drawn_in_turn_use_different_samples() {
        #[derive(Clone, Copy, Debug)]
        enum Kind {
            TopDown,
            BottomUp,
            Pbuffer,
        }
        for kind in [Kind::TopDown, Kind::BottomUp, Kind::Pbuffer] {
            on_egl(Map::Phys, false, |rig| {
                let what = format!("{kind:?}");
                let make = || match kind {
                    Kind::TopDown => rig.window(PLAIN),
                    Kind::BottomUp => rig.window(Win { bottom_up: true, ..PLAIN }),
                    Kind::Pbuffer => rig.pbuffer(),
                };
                let (a, b) = (make(), make());
                let (mark, r0, refused) = (ms_draws(), resolves(), gc_refused_draws());

                rig.current(a);
                let rows_a = rows();
                expect_layers([all(BLUE8)]);
                assert_eq!(draw(BLUE).samples, 4, "{what}");
                rig.current(b);
                let rows_b = rows();
                expect_layers([all(GREEN_PX)]);
                draw(GREEN);
                rig.current(a);
                expect_layers([left_half_edge(RED8)]);
                draw_left_of(HALF_EDGE_X, 0.5, RED);

                let into = ms_draws_since(mark);
                assert_eq!(into.len(), 3, "{what}: three draws, none to load samples back");
                assert_eq!(into[0], into[2], "{what}: A's second pass is in A's samples");
                assert_ne!(into[0], into[1], "{what}: B has samples of its own");
                assert!(![rows_a, rows_b].contains(&into[0]) && ![rows_a, rows_b].contains(&into[1]), "{what}");
                assert_eq!(
                    resolves_since(r0),
                    [(into[0], rows_a), (into[1], rows_b), (into[0], rows_a)],
                    "{what}: each averaged into its own rows"
                );
                assert_red_blue(|x| row_px(rows_a, SIZE, x, 8), &format!("{what}: A's rows"));
                assert_red_blue(|x| read_px(x as i32, 8), &format!("{what}: glReadPixels of A"));
                assert_eq!(row_px(rows_b, SIZE, 13, 8), GREEN_PX, "{what}: B");
                assert_eq!(gc_refused_draws(), refused, "{what}: nothing refused");
                assert_eq!(msaa_fbo::slots(), 0, "{what}: the sample store keeps nothing");

                /* the samples are freed with their surface, also a current one's */
                rig.destroy(b);
                assert!(!allocation_live(into[1]), "{what}: B's samples go with B");
                assert!(allocation_live(into[0]), "{what}: A's stay");
                rig.destroy(a);
                assert!(!allocation_live(into[0]), "{what}: A's samples go with A");
            });
        }
    }

    /// A double-buffered window has one image of samples for all of its
    /// colour buffers. After a swap the next frame goes into the same image
    /// and is averaged into the next buffer: nothing is marked or loaded
    /// back. With EGL_BUFFER_PRESERVED the frame is also carried over by
    /// rows, so a swap with nothing drawn shows it again.
    #[test]
    fn a_swap_keeps_the_samples_with_destroyed_and_preserved_buffers() {
        on_egl(Map::Phys, true, |rig| {
            let w = rig.window(Win { single: false, ..PLAIN });
            rig.current(w);
            let (mark, r0) = (ms_draws(), resolves());
            let first = rows();
            expect_layers([all(BLUE8)]);
            draw(BLUE);
            rig.swap(w);
            let second = rows();
            assert_ne!(first, second, "the next frame goes into another buffer");
            /* EGL_BUFFER_DESTROYED: no clear, half a frame */
            expect_layers([left_half_edge(RED8)]);
            draw_left_of(HALF_EDGE_X, 0.5, RED);
            let into = ms_draws_since(mark);
            assert_eq!(into.len(), 2, "the two draws: a swap loads nothing back");
            assert_eq!(into[0], into[1], "one image for every buffer");
            assert_eq!(resolves_since(r0), [(into[0], first), (into[0], second)]);
            assert_red_blue(|x| row_px(second, SIZE, x, 8), "the second buffer: the samples are the last frame's");
            assert_eq!(row_px(first, SIZE, 2, 8), BLUE8, "the first buffer keeps its frame");

            /* EGL_BUFFER_PRESERVED: the frame is carried over by rows */
            // SAFETY: a plain EGL call on the current surface.
            unsafe {
                assert_eq!(eglSurfaceAttrib(rig.dpy, w, EGL_SWAP_BEHAVIOR, EGL_BUFFER_PRESERVED), 1);
            }
            let (mark, r0) = (ms_draws(), resolves());
            rig.swap(w);
            let third = rows();
            assert!(third != second, "another buffer again");
            assert_red_blue(|x| row_px(third, SIZE, x, 8), "the carried frame");
            assert_red_blue(|x| read_px(x as i32, 8), "glReadPixels of the carried frame");
            /* and the samples still hold it: a draw over its right half */
            expect_layers([right_half_edge(GREEN_PX)]);
            draw_quad(HALF_EDGE_X, 1.0, 0.5, GREEN);
            assert_eq!(ms_draws_since(mark), [into[0]], "the draw alone, into the same image");
            assert_eq!(resolves_since(r0), [(into[0], third)]);
            assert_eq!(row_px(third, SIZE, 2, 8), RED8);
            assert_eq!(row_px(third, SIZE, 13, 8), GREEN_PX);
            assert!(near(row_px(third, SIZE, 8, 8), [128, 128, 0, 255]), "{:?}", row_px(third, SIZE, 8, 8));
            assert!(PRESENTED.lock().unwrap().contains(&first), "the first frame was shown");

            rig.destroy(w);
            assert!(!allocation_live(into[0]), "the samples go with the window");
        });
    }

    /// A framebuffer object drawn between two draws into the window, with no
    /// flush of the application's: the window's rows are averaged before the
    /// object is drawn (a single-sampled draw after 4x ones starts a kick),
    /// the object's draw is a single-sampled one into its own storage, and
    /// the window's second draw finds its samples.
    #[test]
    fn a_framebuffer_object_between_two_window_draws() {
        on_egl(Map::Phys, false, |rig| {
            let w = rig.window(PLAIN);
            rig.current(w);
            let rows_w = rows();
            let fb = framebuffer(0, None).expect("a single-sampled framebuffer");
            let rb = rb_gpu(fb.colour);
            bind(0);
            // SAFETY: a plain GL call.
            unsafe { glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei) };
            let (mark, r0, refused) = (ms_draws(), resolves(), gc_refused_draws());

            expect_layers([all(BLUE8), left_half_edge(RED8)]);
            let s = seen(|| {
                draw_open(1.0, BLUE);
                bind(fb.fb);
                draw_open(1.0, GREEN);
                bind(0);
                draw_open(HALF_EDGE_X, RED);
            });
            let into = ms_draws_since(mark);
            assert_eq!(into.len(), 2, "the window's two draws are the 4x draws");
            assert_eq!(into[0], into[1], "both into the window's samples");
            assert_eq!(
                s.iter().map(|d| (d.samples, d.targets[0].0)).collect::<Vec<_>>(),
                [(4, into[0]), (1, rb), (4, into[0])],
                "the samples, the object's storage, the samples"
            );
            assert_eq!(
                resolves_since(r0),
                [(into[0], rows_w), (into[0], rows_w)],
                "averaged before the object is drawn and after the window's second draw"
            );
            assert_red_blue(|x| row_px(rows_w, SIZE, x, 8), "the window");
            assert_eq!(gc_refused_draws(), refused, "nothing refused");
        });
    }

    /// glReadPixels and a blit out of the window read its rows, averaged,
    /// once the kick that drew them is done.
    #[test]
    fn reads_and_blits_from_the_window_are_averaged() {
        for bottom_up in [false, true] {
            on_egl(Map::Phys, false, |rig| {
                let what = format!("bottom_up {bottom_up}");
                let w = rig.window(Win { bottom_up, ..PLAIN });
                rig.current(w);
                // SAFETY: a plain GL call.
                unsafe { glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei) };
                expect_layers([all(BLUE8), left_half_edge(RED8)]);
                draw_open(1.0, BLUE);
                draw_open(HALF_EDGE_X, RED);
                /* the read itself ends the kick and waits for it */
                assert_red_blue(|x| read_px(x as i32, 8), &format!("{what}: glReadPixels"));

                /* a blit into a single-sampled object, straight after a draw */
                expect_layers([right_half_edge(GREEN_PX)]);
                draw_open(1.0, GREEN);
                let dst = framebuffer(0, None).expect("a single-sampled framebuffer");
                let n = SIZE as GLint;
                // SAFETY: plain GL calls on names this test made.
                unsafe {
                    glBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
                    glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
                    glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST);
                    assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the blit");
                    glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
                }
                assert_eq!(read_px(2, 8), RED8, "{what}: the blit, left");
                assert_eq!(read_px(13, 8), GREEN_PX, "{what}: the blit, right");
                assert!(near(read_px(8, 8), [128, 128, 0, 255]), "{what}: the blit's edge pixel {:?}", read_px(8, 8));
                assert!(with_platform(|p| p.layers.is_empty()), "{what}: every draw was made");
            });
        }
    }

    /// A window of a size off the resolve engine's 16 x 4 pixels, and a
    /// window that is a view into a wider buffer, at an address off 64
    /// bytes: the samples are averaged through the padded temporary, the
    /// picture is whole and the pixels beside the view are left alone.
    #[test]
    fn an_unaligned_window_and_a_view_into_a_wider_buffer() {
        for (w, h, pitch, off) in [(20, 10, 20, 0), (20, 10, 32, 0), (SIZE, SIZE, 32, 0), (SIZE, SIZE, 24, 8)] {
            on_egl(Map::Phys, false, |rig| {
                let what = format!("{w}x{h}, pitch {pitch}, {off} bytes off");
                with_platform(|p| p.extent = Some((w, h)));
                ROWS_OFF.store(off, Ordering::Relaxed);
                let s = rig.window(Win { w, h, pitch, ..PLAIN });
                rig.current(s);
                let rows_s = rows();
                assert_eq!(rows_s % 64, off, "{what}");
                let (mark, r0, refused) = (ms_draws(), resolves(), gc_refused_draws());
                expect_layers([all(RED8)]);
                assert_eq!(draw(RED).samples, 4, "{what}");
                let into = ms_draws_since(mark);
                assert_eq!((into.len(), gc_refused_draws()), (1, refused), "{what}: drawn 4x, not refused");
                let res = resolves_since(r0);
                assert_eq!(res.len(), 1, "{what}");
                let direct = w % 16 == 0 && h % 4 == 0 && off == 0;
                assert_eq!(
                    res[0] == (into[0], rows_s),
                    direct,
                    "{what}: straight into the rows, or through the temporary"
                );
                for (x, y) in [(0, 0), (w - 1, 0), (7, h / 2), (0, h - 1), (w - 1, h - 1)] {
                    assert_eq!(row_px(rows_s, pitch, x, y), RED8, "{what}: ({x}, {y})");
                    assert_eq!(read_px(x as i32, y as i32), RED8, "{what}: glReadPixels ({x}, {y})");
                }
                for (x, y) in [(w, 0), (pitch - 1, h / 2), (w, h - 1)] {
                    if x >= w && x < pitch {
                        assert_eq!(row_px(rows_s, pitch, x, y), [SENTINEL; 4], "{what}: ({x}, {y}) beside the view");
                    }
                }
            });
        }
    }

    /// Rows the resolve engine cannot write, with no CPU view to copy
    /// through: the window is not created (EGL_BAD_MATCH) and nothing stays
    /// allocated for it, neither where the board maps it with no view nor
    /// where it is put behind a pool range (which is then never taken). A
    /// size the engine writes is created and drawn without a view.
    #[test]
    fn an_unaligned_window_without_a_cpu_view_is_not_created() {
        for map in [Map::Phys, Map::Mmu] {
            on_egl(map, false, |rig| {
                BLIND.store(true, Ordering::Relaxed);
                let bytes = ms_layout(20, 10).bytes as usize;
                let before = live_allocations_of(bytes);
                let all_before = live_allocations();
                assert!(rig.try_window(Win { w: 20, h: 10, pitch: 20, ..PLAIN }).is_null());
                assert_eq!(egl_error(), EGL_BAD_MATCH);
                assert_eq!(live_allocations_of(bytes), before, "the depth and the samples are given back");
                if map == Map::Mmu {
                    assert_eq!(live_allocations(), all_before, "refused before the pool range is taken");
                }

                with_platform(|p| p.extent = None);
                let w = rig.window(PLAIN);
                rig.current(w);
                let rows_w = rows();
                let (mark, r0) = (ms_draws(), resolves());
                expect_layers([all(BLUE8)]);
                draw(BLUE);
                let into = ms_draws_since(mark);
                assert_eq!(resolves_since(r0), [(into[0], rows_w)], "straight into the rows");
                assert_eq!(row_px(rows_w, SIZE, 5, 5), BLUE8);
            });
        }
    }

    /// With no memory for the samples neither a window nor a pbuffer is
    /// created: EGL_BAD_ALLOC, and what was allocated before them (the depth,
    /// a pbuffer's colour) is given back.
    #[test]
    fn a_surface_without_memory_for_its_samples_is_not_created() {
        on_egl(Map::Phys, false, |rig| {
            let bytes = ms_layout(SIZE, SIZE).bytes as usize;
            let rows_bytes = (SIZE * SIZE * 4) as usize;
            let before = (live_allocations_of(bytes), live_allocations_of(rows_bytes));
            /* the depth of a 4x surface has the same bytes and comes first */
            refuse(bytes, 2);
            assert!(rig.try_pbuffer(SIZE, SIZE).is_null());
            assert_eq!((egl_error(), COUNTED.load(Ordering::Relaxed)), (EGL_BAD_ALLOC, 2), "a pbuffer");
            assert_eq!(
                (live_allocations_of(bytes), live_allocations_of(rows_bytes)),
                before,
                "a pbuffer keeps nothing"
            );
            refuse(bytes, 2);
            assert!(rig.try_window(PLAIN).is_null());
            assert_eq!((egl_error(), COUNTED.load(Ordering::Relaxed)), (EGL_BAD_ALLOC, 2), "a window");
            assert_eq!(live_allocations_of(bytes), before.0, "a window keeps nothing");
            refuse_none();
            /* and the slots were not taken */
            let (p, w) = (rig.pbuffer(), rig.window(PLAIN));
            rig.current(p);
            rig.current(w);
        });
    }
}
