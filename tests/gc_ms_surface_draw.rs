// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): the back end draws a 4x
//! surface in its own samples and averages them into the surface's rows
//! (issue #24, `vivante::backend`'s `MsSurface`).
//!
//! A draw names such a surface with no field of its own: `target_gpu` is the
//! image of its samples (`vivante::ms_colour`), `target_resolve_gpu` and
//! `target_resolve_pitch` are its rows, `target_cpu` the CPU view of the
//! rows. The GL core hands every 4x default surface over this way
//! (tests/gc_ms_surface.rs checks that through EGL and the lend entries).
//! Here the back end's side is checked on shapes of the test's choice: the
//! draws are the GL core's own draws into a 4x framebuffer with those fields
//! replaced on the way into `gc_draw` (the table's `draw` hook). What is
//! checked:
//!
//! - the samples are the pixel engine's target and the rows the resolve
//!   engine's, bottom-up and top-down, with no scratch, slot or reload;
//! - an XRGB8888 surface resolves with RS_CONFIG 0x05e5;
//! - one resolve where the stream leaves the surface and one at the end of
//!   every kick that drew into it, and none in any other kick;
//! - rows the resolve engine cannot write (a size off 16 x 4 pixels, an
//!   address off 64 bytes) go through the padded temporary and the CPU copy,
//!   and leaving such a surface ends the kick;
//! - a draw that does not fit the stream is taken back and drawn in the
//!   next one, and the full stream still holds its whole resolve, for a
//!   surface that owns its samples and for one in linear rows drawn through
//!   a scratch (a 4x pbuffer today; no renderbuffer has a scratch, each
//!   holds its samples in its own storage);
//! - a stream too full for the scratch's resolve, entered from another
//!   target with an occlusion query armed, keeps the query's suspend: the
//!   room is asked for inside the draw's roll-back.
//!
//! The stand-in OSAL and its model of the pixel and resolve engines are
//! those of `tests/common/gc_msaa_model.rs`. What the part draws with these
//! words is a board's to show.
//!
//! A 4x surface needs no `msaa-fbo`: a lent surface has four samples in
//! every build. Without the feature the GL core has no 4x framebuffer object
//! to take the draws from, so that build checks one draw, handed over with
//! four samples by the hook: it is drawn in the samples and averaged into
//! the rows, not refused.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ms_surface_draw
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_surface_draw
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
/* the GL helpers are those of tests/es3_msaa_gc.rs; this file uses part of them */
#![allow(dead_code, unused_imports)]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{g_backend, GlesDraw, GLES_SURF_RGBA8888, GLES_SURF_XRGB8888};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::ms_colour;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the draw hook: a colour target replaced by a surface ---------------- */

/// What the hook puts in the place of the colour target at `from`.
#[derive(Clone, Copy)]
struct Image {
    /// The GL core's storage of the target.
    from: u64,
    /// The image of samples (`target_gpu`).
    samples: u64,
    /// The surface's rows (`target_resolve_gpu`), their pitch in pixels and
    /// their CPU view; no rows (0) for a 4x image that is no surface.
    rows: u64,
    pitch: u32,
    rows_cpu: usize,
    /// The surface is top-down (a window).
    flip_y: bool,
    format: u8,
    /// `samples` is no image of samples but linear rows, with `rows_cpu`
    /// their CPU view and no `rows`: the shape of a 4x pbuffer's draw, which
    /// the back end draws through a scratch of its sample store.
    linear: bool,
}

struct Swap {
    /// The table's own `draw` (the model's recorder), which the hook calls.
    inner: unsafe extern "C" fn(*const GlesDraw) -> i32,
    images: Vec<Image>,
    /// Hand every replaced draw over with four samples (the build without
    /// `msaa-fbo`, whose GL core has no 4x framebuffer object).
    force_samples: bool,
}

static SWAP: Mutex<Option<Swap>> = Mutex::new(None);

unsafe extern "C" fn swapped_draw(draw: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes one live draw.
    let mut d = unsafe { *draw };
    let inner = {
        let g = SWAP.lock().unwrap_or_else(|e| e.into_inner());
        let s = g.as_ref().expect("the hook is installed with its state");
        if let Some(i) = s.images.iter().find(|i| i.from == d.target_gpu && d.target_gpu != 0) {
            d.target_gpu = i.samples;
            d.targets[0].gpu = i.samples;
            if i.linear {
                /* rows at the packed pitch, in no layout of the back end's */
                d.target_tiled &= !1;
                d.target_layers[0] = 0;
                d.target_pitch = 0;
                d.target_pitches[0] = 0;
            } else {
                d.target_tiled |= 1;
            }
            d.target_format = i.format;
            d.targets[0].format = i.format;
            d.target_resolve_gpu = i.rows;
            d.target_resolve_pitch = if i.rows != 0 { i.pitch } else { 0 };
            d.target_cpu = i.rows_cpu as *mut c_void;
            d.flip_y = i.flip_y;
            if s.force_samples {
                d.samples = 4;
            }
        }
        s.inner
    };
    // SAFETY: a copy of the GL core's draw, live for the call.
    unsafe { inner(&d) }
}

/// Put the hook in front of the table `on_gc7000` installed. The next
/// `on_gc7000` installs its own table again.
fn install_hook(force_samples: bool) {
    // SAFETY: the model's lock serialises the tests; the table is a static
    // of plain data, copied bitwise and leaked.
    unsafe {
        let mut t = core::ptr::read(g_backend);
        let inner = t.draw.expect("the table draws");
        *SWAP.lock().unwrap_or_else(|e| e.into_inner()) = Some(Swap { inner, images: Vec::new(), force_samples });
        t.draw = Some(swapped_draw);
        g_backend = Box::leak(Box::new(t));
    }
}

/// The heap the images and rows are asked from (the back end's data heap).
const HEAP: u64 = 0x4000_0000;

fn alloc(bytes: usize, align: u32) -> OsalGpuMem {
    let mut mem = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc_aligned(HEAP, bytes, align, OSAL_MEM_DATA, &mut mem), 0, "{bytes} bytes");
    assert!(mem.gpu.is_multiple_of(u64::from(align)));
    with_platform(|p| gc_msaa_model::bytes(p, mem.gpu, bytes).fill(SENTINEL));
    mem
}

/// A surface as the tests make it.
#[derive(Clone, Copy)]
struct Surface {
    l: ms_colour::Layout,
    samples: u64,
    rows: u64,
    /// The rows' pitch in pixels.
    pitch: u32,
    w: u32,
    h: u32,
}

/// How a surface differs from the plain one: `SIZE` x `SIZE` RGBA8888,
/// bottom-up, rows at an address of 64 bytes with a CPU view.
#[derive(Clone, Copy)]
struct Shape {
    w: u32,
    h: u32,
    format: u8,
    flip_y: bool,
    /// Bytes the rows start past an address of 64.
    rows_off: u64,
    /// Pixels the rows' pitch is longer than the width.
    pitch_extra: u32,
    cpu: bool,
}

const PLAIN: Shape =
    Shape { w: SIZE, h: SIZE, format: GLES_SURF_RGBA8888, flip_y: false, rows_off: 0, pitch_extra: 0, cpu: true };

/// A surface of `shape` that the hook puts in the place of the colour target
/// at `from`: its samples and its rows, every byte of both [`SENTINEL`].
fn surface(from: u64, shape: Shape) -> Surface {
    let l = ms_colour::layout_of(shape.w, shape.h, shape.format).expect("a layout of samples");
    let samples = alloc(l.bytes as usize, l.align);
    let pitch = shape.w + shape.pitch_extra;
    let mem = alloc((pitch * shape.h * 4) as usize + 64, 64);
    let rows = mem.gpu + shape.rows_off;
    let rows_cpu = if shape.cpu { mem.cpu as usize + shape.rows_off as usize } else { 0 };
    SWAP.lock().unwrap().as_mut().unwrap().images.push(Image {
        from,
        samples: samples.gpu,
        rows,
        pitch,
        rows_cpu,
        flip_y: shape.flip_y,
        format: shape.format,
        linear: false,
    });
    Surface { l, samples: samples.gpu, rows, pitch, w: shape.w, h: shape.h }
}

/// A 4x image of samples with no rows (a renderbuffer's, drawn in place and
/// never resolved) in the place of the colour target at `from`.
fn sample_image(from: u64) -> u64 {
    let l = ms_colour::layout_of(SIZE, SIZE, GLES_SURF_RGBA8888).expect("a layout of samples");
    let samples = alloc(l.bytes as usize, l.align);
    SWAP.lock().unwrap().as_mut().unwrap().images.push(Image {
        from,
        samples: samples.gpu,
        rows: 0,
        pitch: 0,
        rows_cpu: 0,
        flip_y: false,
        format: GLES_SURF_RGBA8888,
        linear: false,
    });
    samples.gpu
}

/// `SIZE` x `SIZE` linear RGBA8888 rows with a CPU view in the place of the
/// colour target at `from`: the draw of a 4x surface that does not own its
/// samples (a 4x pbuffer's, until the GL core gives it samples of its own).
/// The back end draws it through a scratch of its sample store and resolves
/// the scratch into these rows where a stream ends. No renderbuffer is drawn
/// that way: the GL core stores a 4x colour renderbuffer as its samples.
fn linear_rows(from: u64) -> u64 {
    let mem = alloc((SIZE * SIZE * 4) as usize, 64);
    SWAP.lock().unwrap().as_mut().unwrap().images.push(Image {
        from,
        samples: mem.gpu,
        rows: 0,
        pitch: 0,
        rows_cpu: mem.cpu as usize,
        flip_y: false,
        format: GLES_SURF_RGBA8888,
        linear: true,
    });
    mem.gpu
}

/// The bytes of pixel (`x`, `y`) of the surface's rows; `x` may be in the
/// pitch's padding.
fn row_px(s: &Surface, x: u32, y: u32) -> [u8; 4] {
    with_platform(|p| {
        let mut px = [0; 4];
        px.copy_from_slice(bytes(p, s.rows + u64::from((y * s.pitch + x) * 4), 4));
        px
    })
}

/// The bytes of sample (`sx`, `sy`) of the surface.
fn sample_at(s: &Surface, sx: u32, sy: u32) -> [u8; 4] {
    let off = layout::offset(Layout::SuperTiled, sx, sy, ms_colour::BPP, s.l.pitch) as u64;
    with_platform(|p| {
        let mut px = [0; 4];
        px.copy_from_slice(bytes(p, s.samples + off, 4));
        px
    })
}

/// The live allocations of exactly `size` bytes.
fn allocations_of(size: usize) -> usize {
    with_platform(|p| p.sizes.values().filter(|(_, s)| *s == size).count())
}

/// A draw or a resolve of a kicked stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    /// A draw into a super-tiled colour surface, by its address.
    Draw4x(u64),
    /// Any other draw, by its colour surface.
    Draw1x(u64),
    /// A resolve engine job, by its destination.
    Rs(u64),
}

/// The draws and resolve engine jobs of a stream.
fn jobs_of(words: &[u32]) -> Vec<Job> {
    let regs = core::cell::RefCell::new(BTreeMap::<u32, u32>::new());
    let jobs = core::cell::RefCell::new(Vec::new());
    let reg = |r: u32| regs.borrow().get(&r).copied().unwrap_or(0);
    walk(
        words,
        |r, v| {
            regs.borrow_mut().insert(r, v);
            if r == GC_RS_KICKER {
                jobs.borrow_mut().push(Job::Rs(u64::from(reg(rs_pipe_dest_addr(0)))));
            }
        },
        || {
            let at = u64::from(reg(pe_pipe_color_addr(0)));
            jobs.borrow_mut().push(if reg(GC_PE_COLOR_FORMAT) & GC_PE_COLOR_FORMAT_SUPER_TILED != 0 {
                Job::Draw4x(at)
            } else {
                Job::Draw1x(at)
            })
        },
    );
    jobs.into_inner()
}

/// [`jobs_of`] each stream kicked since `mark`, after a finish.
fn streams_since(mark: usize) -> Vec<Vec<Job>> {
    let _ = kicked();
    with_platform(|p| p.kicks[mark..].iter().map(|w| jobs_of(w)).collect())
}

/// Every value written to `reg`.
fn written(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

/// A whole-target draw that leaves the stream open (`draw_quad` of the
/// shared helpers finishes it); the GL error is the caller's to read.
fn draw_no_finish(rgba: [f32; 4]) {
    static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    colour_program(rgba);
    // SAFETY: plain GL calls; the quad is a static.
    unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

/// R,G,B,A as the pixel engine stores it in a 32-bit target: B,G,R,A.
fn stored([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    [b, g, r, a]
}

#[cfg(feature = "msaa-fbo")]
mod surface_draws {
    use super::*;
    use yakogl::msaa_hw::gc as hw;
    use yakogl::vivante::msaa_fbo;

    /// A bound 4x framebuffer of the shape's size whose colour renderbuffer
    /// the hook replaces by a surface.
    fn target(shape: Shape) -> (Fbo, Surface) {
        let fb = framebuffer_sized(4, shape.w, shape.h);
        with_platform(|p| p.extent = Some((shape.w, shape.h)));
        let s = surface(rb_gpu(fb.colour), shape);
        (fb, s)
    }

    /// The words of the one resolve in `w`: (config, source, source stride,
    /// destination, destination stride, window).
    fn one_resolve(w: &[(u32, u32)]) -> (u32, u32, u32, u32, u32, u32) {
        assert_eq!(written(w, GC_RS_KICKER).len(), 1, "one resolve engine job");
        let last = |reg: u32| *written(w, reg).last().unwrap_or_else(|| panic!("register {reg:#x} is written"));
        (
            last(GC_RS_CONFIG),
            last(rs_pipe_source_addr(0)),
            last(GC_RS_SOURCE_STRIDE),
            last(rs_pipe_dest_addr(0)),
            last(GC_RS_DEST_STRIDE),
            last(GC_RS_WINDOW_SIZE),
        )
    }

    /// The samples are the render target and the rows the resolve target, in
    /// both row orientations.
    #[test]
    fn the_samples_are_drawn_and_averaged_into_the_rows() {
        for flip_y in [false, true] {
            on_gc7000(|| {
                install_hook(false);
                let (_fb, s) = target(Shape { flip_y, pitch_extra: 2, ..PLAIN });
                let refused = gc_refused_draws();
                let (mark, at) = (kicked(), ms_draws());
                let surfaces = allocations_of(s.l.bytes as usize);

                /* two streams (each helper draw ends in a finish) */
                expect_layers([left_half_edge(RED8)]);
                let seen = draw_left_of(HALF_EDGE_X, 0.5, RED);
                assert_eq!((seen.samples, seen.tiled), (4, true), "the draw the back end got");
                expect_layers([right_half_edge(BLUE8)]);
                draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE);
                assert_eq!(gc_refused_draws(), refused, "flip_y {flip_y}: neither draw is refused");

                /* the samples, with the words of a 4x draw */
                assert_eq!(ms_draws_since(at), [s.samples, s.samples], "two 4x draws into the samples, no reload");
                let w = kicks_since(mark);
                for pipe in 0..2 {
                    let a = written(&w, pe_pipe_color_addr(pipe));
                    assert!(!a.is_empty() && a.iter().all(|v| u64::from(*v) == s.samples), "pipe {pipe}: {a:x?}");
                }
                let both = GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW;
                let formats = written(&w, GC_PE_COLOR_FORMAT);
                assert!(formats.iter().all(|v| v & both == both), "PE_COLOR_FORMAT: super-tiled: {formats:x?}");
                assert_eq!(written(&w, GC_PE_COLOR_STRIDE), [s.l.pitch; 2], "a padded row of samples, never negative");
                let configs = written(&w, GC_GL_MULTI_SAMPLE_CONFIG);
                assert!(!configs.is_empty() && configs.iter().all(|v| v & 3 == GC_MSAA_SAMPLES_4X), "{configs:x?}");
                let logic = written(&w, GC_PE_LOGIC_OP);
                assert!(
                    logic.iter().all(|v| v & pe_logic_op_single_buffer(3) == pe_logic_op_single_buffer(2)),
                    "flip_y {flip_y}: SINGLE_BUFFER 2 whatever the knob says: {logic:x?}"
                );
                assert!(written(&w, nte_descriptor_addr(0)).is_empty(), "no texture is sampled: no reload draw");
                assert_eq!(allocations_of(s.l.bytes as usize), surfaces, "no scratch of the samples' size");
                assert_eq!(msaa_fbo::slots(), 0, "no kept-sample slot");

                /* the rows are the resolve engine's, once a kick */
                let streams = streams_since(mark);
                let kick = vec![Job::Draw4x(s.samples), Job::Rs(s.rows)];
                assert_eq!(streams, [kick.clone(), kick], "each kick: the draw, then the resolve into the rows");
                let first = with_platform(|p| writes(&p.kicks[mark]));
                let (config, src, src_stride, dst, dst_stride, window) = one_resolve(&first);
                assert_eq!(config, 0x0000_06e6, "A8R8G8B8 both sides, tiled source, 2 x 2, no flip");
                assert_eq!(config & GC_RS_CONFIG_FLIP, 0);
                assert_eq!(u64::from(src), s.samples);
                assert_eq!(src_stride, hw::rs_source_stride_resolve(s.l.pitch));
                assert_eq!(u64::from(dst), s.rows);
                assert_eq!(dst_stride, s.pitch * 4, "the rows' own pitch");
                assert_eq!(window, hw::rs_window_resolve(SIZE, SIZE));

                /* both draws' samples, and their average in the rows */
                for sy in 0..2 * SIZE {
                    assert_eq!(sample_at(&s, 16, sy), stored(RED8), "sample (16,{sy}): the first draw's");
                    assert_eq!(sample_at(&s, 17, sy), stored(BLUE8), "sample (17,{sy}): the second draw's");
                }
                for y in 0..SIZE {
                    assert_eq!(row_px(&s, 7, y), stored(RED8), "pixel (7,{y})");
                    assert_eq!(row_px(&s, 8, y), stored([128, 0, 128, 255]), "pixel (8,{y}): two samples of each");
                    assert_eq!(row_px(&s, 9, y), stored(BLUE8), "pixel (9,{y})");
                    assert_eq!(row_px(&s, SIZE, y), [SENTINEL; 4], "row {y}: the pitch's padding is not written");
                }
            });
        }
    }

    #[test]
    fn an_xrgb_surface_resolves_with_0x05e5() {
        on_gc7000(|| {
            install_hook(false);
            with_platform(|p| p.xrgb_resolves = true);
            let (_fb, s) = target(Shape { format: GLES_SURF_XRGB8888, flip_y: true, ..PLAIN });
            let mark = kicked();
            expect_layers([all(RED8)]);
            draw(RED);
            let w = kicks_since(mark);
            let formats = written(&w, GC_PE_COLOR_FORMAT);
            assert!(
                !formats.is_empty() && formats.iter().all(|v| v & 0xf == GC_PE_FORMAT_X8R8G8B8),
                "PE_COLOR_FORMAT: X8R8G8B8: {formats:x?}"
            );
            assert_eq!(one_resolve(&w).0, 0x0000_05e5, "RS_CONFIG: X8R8G8B8 both sides");
            assert_eq!(streams_since(mark), [[Job::Draw4x(s.samples), Job::Rs(s.rows)]]);
            for (x, y) in [(0, 0), (SIZE - 1, SIZE - 1)] {
                assert_eq!(row_px(&s, x, y), stored(RED8), "pixel ({x},{y})");
            }
        });
    }

    #[test]
    fn one_resolve_where_the_stream_leaves_the_surface_and_one_a_kick() {
        on_gc7000(|| {
            install_hook(false);
            let single = framebuffer(0, None).unwrap();
            let single_at = rb_gpu(single.colour);
            let other = framebuffer(4, None).unwrap();
            let image = sample_image(rb_gpu(other.colour));
            let (b_fb, b) = target(PLAIN);
            let (a_fb, a) = target(PLAIN);
            let mark = kicked();

            /* no finish between the draws: only the back end ends a stream */
            expect_layers((0..6).map(|_| all(RED8)));
            draw_no_finish(RED);
            draw_no_finish(RED);
            bind(other.fb);
            draw_no_finish(RED);
            bind(a_fb.fb);
            draw_no_finish(RED);
            bind(b_fb.fb);
            draw_no_finish(RED);
            bind(a_fb.fb);
            draw_no_finish(RED);
            bind(single.fb);
            draw_no_finish(BLUE);
            draw_no_finish(BLUE);
            assert_eq!(err(), GL_NO_ERROR);

            let (da, db) = (Job::Draw4x(a.samples), Job::Draw4x(b.samples));
            let streams = streams_since(mark);
            assert_eq!(
                streams,
                [
                    vec![
                        da,
                        da,
                        Job::Rs(a.rows), /* left for a 4x image that is no surface */
                        Job::Draw4x(image),
                        da,
                        Job::Rs(a.rows), /* left for another surface */
                        db,
                        Job::Rs(b.rows), /* left for the first again */
                        da,
                        Job::Rs(a.rows), /* the kick ends: a single-sampled draw follows */
                    ],
                    /* a kick with no draw into a surface resolves none */
                    vec![Job::Draw1x(single_at), Job::Draw1x(single_at)],
                ],
                "one resolve a leave and one a kick"
            );
            assert_eq!(row_px(&a, 3, 3), stored(RED8));
            assert_eq!(row_px(&b, 3, 3), stored(RED8));

            /* the same samples with other rows (a window's next buffer) is
             * another surface: the first rows are resolved before */
            let (c_fb, c) = target(PLAIN);
            let c2 = Surface { rows: alloc((SIZE * SIZE * 4) as usize, 64).gpu, ..c };
            let mark = kicked();
            expect_layers([all(RED8), all(BLUE8)]);
            bind(c_fb.fb);
            draw_no_finish(RED);
            SWAP.lock().unwrap().as_mut().unwrap().images.iter_mut().find(|i| i.samples == c.samples).unwrap().rows =
                c2.rows;
            draw_no_finish(BLUE);
            let dc = Job::Draw4x(c.samples);
            assert_eq!(streams_since(mark), [[dc, Job::Rs(c.rows), dc, Job::Rs(c2.rows)]]);
            assert_eq!(row_px(&c, 3, 3), stored(RED8), "the first rows: the samples as they were then");
            assert_eq!(row_px(&c2, 3, 3), stored(BLUE8), "the second rows: the samples at the end");
        });
    }

    /// The padded temporary of a `w` x `h` surface: its bytes.
    fn pad_bytes(w: u32, h: u32) -> usize {
        hw::resolve_pad_bytes(w, h, 4) as usize
    }

    #[test]
    fn rows_the_resolve_engine_cannot_write_go_through_the_pad() {
        /* a size off 16 x 4 pixels, and an address off 64 bytes */
        for shape in [Shape { w: 20, h: 6, pitch_extra: 3, ..PLAIN }, Shape { rows_off: 16, flip_y: true, ..PLAIN }] {
            on_gc7000(|| {
                install_hook(false);
                let other = framebuffer(4, None).unwrap();
                let image = sample_image(rb_gpu(other.colour));
                let (fb, s) = target(shape);
                let (ew, eh) = hw::rs_resolve_extent(s.w, s.h);
                let mark = kicked();

                /* the draw after it is a 4x draw in place: a surface the
                 * resolve engine writes would share the stream with it (the
                 * model paints the surface's extent in both) */
                expect_layers([all(RED8)]);
                draw_no_finish(RED);
                bind(other.fb);
                expect_layers([all(BLUE8)]);
                draw_no_finish(BLUE);
                assert_eq!(err(), GL_NO_ERROR);

                let streams = streams_since(mark);
                assert_eq!(streams.len(), 2, "leaving the surface ends the kick: {streams:?}");
                assert_eq!(streams[1], [Job::Draw4x(image)]);
                let first = with_platform(|p| writes(&p.kicks[mark]));
                let (config, src, _, dst, dst_stride, window) = one_resolve(&first);
                assert_eq!(streams[0], [Job::Draw4x(s.samples), Job::Rs(u64::from(dst))]);
                assert_eq!(config, 0x0000_06e6);
                assert_eq!(u64::from(src), s.samples);
                assert_ne!(u64::from(dst), s.rows, "not into the rows");
                let pad = with_platform(|p| p.sizes.get(&u64::from(dst)).copied());
                assert_eq!(pad.map(|(_, size)| size), Some(pad_bytes(s.w, s.h)), "into the padded temporary");
                assert_eq!(dst_stride, ew * 4, "the temporary's padded row");
                assert_eq!(window, hw::rs_window_resolve(ew, eh), "the padded window");

                /* the CPU copied the surface's rectangle and nothing else */
                for y in 0..s.h {
                    for x in 0..s.pitch {
                        let want = if x < s.w { stored(RED8) } else { [SENTINEL; 4] };
                        assert_eq!(row_px(&s, x, y), want, "pixel ({x},{y})");
                    }
                }
                let after = with_platform(|p| bytes(p, s.rows + u64::from(s.pitch * s.h * 4), 4).to_vec());
                assert_eq!(after, [SENTINEL; 4], "past the last row");

                /* and the next kick's draws are resolved the same way */
                bind(fb.fb);
                expect_layers([all(BLUE8)]);
                let mark = kicked();
                draw_no_finish(BLUE);
                assert_eq!(streams_since(mark), [[Job::Draw4x(s.samples), Job::Rs(u64::from(dst))]]);
                assert_eq!(row_px(&s, s.w - 1, s.h - 1), stored(BLUE8));
            });
        }
    }

    #[test]
    fn a_surface_that_cannot_be_resolved_is_refused() {
        on_gc7000(|| {
            install_hook(false);
            /* rows off the resolve engine's alignment and no CPU view */
            let (_fb, s) = target(Shape { w: 20, h: 6, cpu: false, ..PLAIN });
            let (mark, refused) = (kicked(), gc_refused_draws());
            draw_no_finish(RED);
            assert_eq!(gc_refused_draws(), refused + 1, "refused by name, not drawn another way");
            clear_errors();
            assert_eq!(streams_since(mark), [[]; 0], "nothing is drawn");
            assert_eq!(sample_at(&s, 0, 0), [SENTINEL; 4]);
            assert_eq!(row_px(&s, 0, 0), [SENTINEL; 4]);
        });
    }

    /* ---- full streams ---------------------------------------------------- */

    /// The words of a stream: the command buffer less the kick's tail.
    const STREAM_WORDS: usize = 128 * 1024 - yakogl::vivante::kick::GC_KICK_TAIL_BYTES as usize / 4;
    /// The words of one resolve engine job.
    const RESOLVE_WORDS: usize = 44;

    /// The word index of every draw command of a stream.
    fn draw_offsets(words: &[u32]) -> Vec<usize> {
        let (mut i, mut out) = (0usize, Vec::new());
        while i < words.len() {
            let w = words[i];
            i += match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => 1 + ((w >> 16) & 0x3ff) as usize,
                GC_OP_DRAW_INSTANCED => {
                    out.push(i);
                    4
                }
                GC_OP_STALL => 2,
                _ => 1,
            };
        }
        out
    }

    /// Draw into the bound 4x target until the back end ends a stream
    /// because a draw does not fit, `shift` clears first (they move where
    /// the stream ends). Returns the full stream, the one after it (ended
    /// by a finish) and the draws made.
    fn fill(shift: usize) -> (Vec<u32>, Vec<u32>, usize) {
        let mark = kicked();
        /* one program and one quad for every draw */
        expect_layers([all(RED8)]);
        draw_no_finish(RED);
        let mut draws = 1;
        // SAFETY: the draw above left its program and its static quad bound.
        let again = || unsafe { glDrawArrays(GL_TRIANGLE_STRIP, 0, 4) };
        for _ in 0..shift {
            expect_layers([all(BLACK8), all(RED8)]);
            clear(BLACK);
            again();
            draws += 2;
        }
        while with_platform(|p| p.kicks.len()) == mark {
            expect_layers([all(RED8)]);
            again();
            draws += 1;
            assert!(draws < 100_000, "the stream never fills");
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(kicked(), mark + 2, "the full stream, and the one the finish ended");
        with_platform(|p| (p.kicks[mark].clone(), p.kicks[mark + 1].clone(), draws))
    }

    /// Fill streams until one ends where only the room kept for the resolve
    /// stopped the draws (one more draw would have fit the stream itself,
    /// and would have left less than a resolve). Every full stream holds
    /// its whole resolve into `dest`, and the draw that did not fit is the
    /// first of the next stream, drawn once.
    fn full_streams_keep_their_resolve(target: u64, dest: u64) {
        assert!(allocations_of((STREAM_WORDS + 2) * 4) > 0, "the command buffers are 128 Ki words");
        let mut sharp = false;
        for shift in 0..48 {
            let (full, next, draws) = fill(shift);
            assert!(full.len() <= STREAM_WORDS, "shift {shift}: {} words in a stream of {STREAM_WORDS}", full.len());
            let jobs = jobs_of(&full);
            let (resolve, drawn) = jobs.split_last().expect("a full stream");
            assert_eq!(*resolve, Job::Rs(dest), "shift {shift}: the full stream ends with its resolve");
            assert!(drawn.iter().all(|j| *j == Job::Draw4x(target)), "shift {shift}: and holds no other");
            /* the resolve is whole: its kick, and the register after it */
            let w = writes(&full);
            assert_eq!(w.last(), Some(&(GC_RS_SINGLE_BUFFER, 0)), "shift {shift}: the resolve's last word");
            assert_eq!(written(&w[w.len() - 22..], GC_RS_KICKER).len(), 1, "shift {shift}");

            /* the draw taken back is drawn once, in the next stream */
            let after = jobs_of(&next);
            assert_eq!(after, [Job::Draw4x(target), Job::Rs(dest)], "shift {shift}: the next stream");
            assert_eq!(drawn.len() + 1, draws, "shift {shift}: every draw once");

            /* where the draws ended, and the size of the draw that did not fit */
            let at = draw_offsets(&full);
            let one = at[at.len() - 1] - at[at.len() - 2];
            let used = full.len() - RESOLVE_WORDS;
            assert!(used + RESOLVE_WORDS <= STREAM_WORDS);
            if STREAM_WORDS - used >= one {
                assert!(STREAM_WORDS - used - one < RESOLVE_WORDS, "shift {shift}: one more draw leaves no resolve");
                sharp = true;
                break;
            }
        }
        assert!(sharp, "no stream ended in the room kept for the resolve: the case is not reached");
    }

    #[test]
    fn a_full_stream_holds_the_surfaces_whole_resolve_and_the_draw_is_taken_back() {
        on_gc7000(|| {
            install_hook(false);
            let (_fb, s) = target(PLAIN);
            full_streams_keep_their_resolve(s.samples, s.rows);
            assert_eq!(row_px(&s, 5, 5), stored(RED8));
        });
    }

    /// The same room for a 4x surface in linear rows drawn through a scratch
    /// (the shape of a 4x pbuffer's draw, [`linear_rows`]), whose resolve
    /// ends the stream as well.
    #[test]
    fn a_full_stream_holds_the_scratchs_whole_resolve() {
        on_gc7000(|| {
            install_hook(false);
            let fb = framebuffer(4, None).unwrap();
            let rows = linear_rows(rb_gpu(fb.colour));
            /* the first draw makes the scratch; a whole clear, so no reload */
            let at = ms_draws();
            expect_layers([all(BLACK8), all(RED8)]);
            clear(BLACK);
            draw_no_finish(RED);
            let scratch = ms_draws_since(at)[0];
            assert_eq!(msaa_fbo::kept(rows).map(|k| k.0), Some(scratch), "a scratch of the sample store");
            full_streams_keep_their_resolve(scratch, rows);
        });
    }

    /// Bind `plain`, begin `query` and draw the bound quad into it, `shift`
    /// draws that change between the two `programs` first (they move where
    /// the stream ends): `limit` draws, or with none until a draw does not
    /// fit and ends the stream. Returns the draws made; the query is left
    /// active.
    fn counted_draws(plain: &Fbo, query: GLuint, programs: [GLuint; 2], shift: usize, limit: Option<usize>) -> usize {
        bind(plain.fb);
        let mark = kicked();
        // SAFETY: a query this test made, and none is active; the caller's
        // programs and its static quad.
        let again = |program: GLuint| unsafe {
            glUseProgram(program);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4)
        };
        // SAFETY: as above.
        unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, query) };
        let mut draws = 0;
        for k in 0..=shift {
            again(programs[(shift - k) % 2]);
            draws += 1;
        }
        while limit.map_or(with_platform(|p| p.kicks.len()) == mark, |n| draws < n) {
            again(programs[0]);
            draws += 1;
            assert!(draws < 100_000, "the stream never fills");
        }
        assert_eq!(err(), GL_NO_ERROR);
        draws
    }

    /// A 4x target with a scratch (a surface in linear rows,
    /// [`linear_rows`]) may be entered where the stream has room
    /// for the target boundary and not for the scratch's resolve. The draw
    /// then does not fit; taking it back gives the resolve's room back, so
    /// the kick that ends there still stores the count of the query armed in
    /// it. (Asked for before the roll-back mark, the room stayed taken in a
    /// stream with no resolve, and the suspend did not fit: the count was
    /// never stored.)
    #[test]
    fn a_scratch_entered_in_a_nearly_full_stream_leaves_an_armed_query_its_suspend() {
        on_gc7000(|| {
            install_hook(false);
            let ms = framebuffer(4, None).unwrap();
            let dest = linear_rows(rb_gpu(ms.colour));
            /* the first draw makes the scratch; a whole clear, so no reload */
            let at = ms_draws();
            expect_layers([all(BLACK8), all(RED8)]);
            clear(BLACK);
            draw_no_finish(RED);
            let scratch = ms_draws_since(at)[0];
            assert_eq!(msaa_fbo::kept(dest).map(|k| k.0), Some(scratch), "a scratch of the sample store");
            /* that draw's program and quad, and a second program */
            let red = geti(GL_CURRENT_PROGRAM) as GLuint;
            colour_program(BLUE);
            let blue = geti(GL_CURRENT_PROGRAM) as GLuint;
            let plain = framebuffer(0, None).unwrap();
            let mut query = 0;
            // SAFETY: room for one name.
            unsafe { glGenQueries(1, &mut query) };

            let mut reached = false;
            for shift in 0..48 {
                /* the draws a stream takes, then that stream one draw short */
                let fits = counted_draws(&plain, query, [red, blue], shift, None) - 1;
                // SAFETY: the query begun above.
                unsafe { glEndQuery(GL_ANY_SAMPLES_PASSED) };
                let mark = kicked();
                assert_eq!(counted_draws(&plain, query, [red, blue], shift, Some(fits)), fits);
                assert_eq!(with_platform(|p| p.kicks.len()), mark, "shift {shift}: the stream is still open");

                bind(ms.fb);
                expect_layers([all(BLUE8)]);
                // SAFETY: a program and the static quad of the draws above.
                unsafe {
                    glUseProgram(blue);
                    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                }
                assert_eq!(err(), GL_NO_ERROR);
                // SAFETY: the query begun above.
                unsafe { glEndQuery(GL_ANY_SAMPLES_PASSED) };
                assert_eq!(ms_draws_since(at).last(), Some(&scratch), "shift {shift}");
                let streams = with_platform(|p| p.kicks[mark..].to_vec());

                let mut draws_4x = 0;
                for (k, words) in streams.iter().enumerate() {
                    assert!(words.len() <= STREAM_WORDS, "shift {shift}, stream {k}: {} words", words.len());
                    let w = writes(words);
                    assert_eq!(
                        written(&w, GC_GL_OCCLUSION_QUERY_CONTROL).len(),
                        written(&w, GC_GL_OCCLUSION_QUERY_ADDR).len(),
                        "shift {shift}, stream {k}: every count armed in a stream is stored in it"
                    );
                    let jobs = jobs_of(words);
                    if jobs.contains(&Job::Draw4x(scratch)) {
                        draws_4x += jobs.iter().filter(|j| **j == Job::Draw4x(scratch)).count();
                        assert_eq!(
                            jobs.last(),
                            Some(&Job::Rs(dest)),
                            "shift {shift}, stream {k}: ends with its resolve"
                        );
                        assert_eq!(w.last(), Some(&(GC_RS_SINGLE_BUFFER, 0)), "shift {shift}: the resolve is whole");
                    } else {
                        assert!(!jobs.contains(&Job::Rs(dest)), "shift {shift}, stream {k}: no resolve without a draw");
                    }
                }
                assert_eq!(draws_4x, 1, "shift {shift}: the 4x draw is drawn once");

                /* the case: the first stream took the target boundary behind
                 * its last draw, and the 4x draw went to the next one */
                let first = &streams[0];
                let last_draw = *draw_offsets(first).last().expect("the stream's draws");
                let tail = writes(&first[last_draw + 4..]);
                if !jobs_of(first).contains(&Job::Draw4x(scratch))
                    && !written(&tail, GC_NTE_DESCRIPTOR_FLUSH).is_empty()
                {
                    assert_eq!(streams.len(), 2, "shift {shift}");
                    assert_eq!(tail.last().map(|t| t.0), Some(GC_GL_OCCLUSION_QUERY_CONTROL), "shift {shift}");
                    reached = true;
                }
            }
            assert!(reached, "no stream was entered with room for the boundary only: the case is not reached");
        });
    }
}

/// A 4x surface does not depend on `msaa-fbo` (a lent surface has four
/// samples in every build): without the feature a draw of that shape is
/// drawn in the surface's samples and averaged into its rows as with it,
/// not refused and not drawn single-sampled over the samples.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn without_msaa_fbo_a_surface_draw_is_drawn_in_its_samples() {
    on_gc7000(|| {
        install_hook(true);
        /* GL_MAX_SAMPLES is 1 here: the hook gives the draw its four samples */
        let fb = framebuffer(0, None).unwrap();
        let s = surface(rb_gpu(fb.colour), PLAIN);
        let (mark, refused) = (kicked(), gc_refused_draws());
        expect_layers([all(RED8)]);
        draw_no_finish(RED);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(streams_since(mark), [vec![Job::Draw4x(s.samples), Job::Rs(s.rows)]], "the samples, then the rows");
        assert_eq!(gc_refused_draws(), refused, "not refused");
        assert_eq!(sample_at(&s, 0, 0), stored(RED8), "the samples");
        assert_eq!(row_px(&s, 0, 0), stored(RED8), "averaged into the rows");
        assert_eq!(row_px(&s, SIZE - 1, SIZE - 1), stored(RED8));
    });
}
