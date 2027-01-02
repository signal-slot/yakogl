// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): the back end draws one 4x
//! colour target straight into its own samples (issue #24,
//! `vivante::backend`'s `ms_in_place`).
//!
//! The target is the image of `vivante::ms_colour`: one SUPER_TILED level of
//! 2 x 2 samples a pixel. The GL core does not allocate 4x colour that way
//! yet (a 4x RGBA8 renderbuffer is linear rows, drawn through a scratch and
//! resolved), so the draws here are the GL core's own draws into a 4x
//! framebuffer with their colour target replaced on the way into `gc_draw`
//! (the table's `draw` hook): the address of an image laid out by
//! `ms_colour::layout_of`, marked as owned. What is checked:
//!
//! - the pixel engine draws at the image's own address with the words of a
//!   4x draw, and there is no scratch, no kept-sample slot and no resolve
//!   where the stream ends;
//! - a second draw, in a later stream, draws on from the samples of the
//!   first with no reload, and the image read back averaged has both;
//! - a 4x depth/stencil renderbuffer beside it is drawn in its own storage;
//! - a single-sampled draw after it starts a new stream;
//! - two such targets in one draw are refused;
//! - a 4x RGBA16F renderbuffer, owned too but one sample a pixel, is still
//!   drawn single-sampled.
//!
//! The stand-in OSAL and its model of the pixel and resolve engines are
//! those of `tests/common/gc_msaa_model.rs`. What the part draws with these
//! words is a board's to show.
//!
//! Without `msaa-fbo` there is no 4x framebuffer object, so no draw is in
//! place; that build checks only that.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ms_inplace_draw
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_inplace_draw
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
/* the GL helpers are those of tests/es3_msaa_gc.rs; this file uses part of them */
#![allow(dead_code, unused_imports)]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{
    g_backend, read_texels, GlesDraw, GlesTextureBind, TexelRect, GLES_MAX_TARGETS, GLES_SURF_RGBA8888,
    GLES_TEXBIND_OWNED_MS, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D_MS,
};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::ms_colour;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the draw hook: a colour target replaced by an image of samples ------ */

/// What the hook does to a draw on its way into the back end.
struct Swap {
    /// The table's own `draw` (the model's recorder), which the hook calls.
    inner: unsafe extern "C" fn(*const GlesDraw) -> i32,
    /// Colour targets to replace, (the GL core's storage, the image).
    images: Vec<(u64, u64)>,
    /// Hand every draw into a replaced target over with four samples (the
    /// build without `msaa-fbo`, whose GL core has none).
    force_samples: bool,
}

static SWAP: Mutex<Option<Swap>> = Mutex::new(None);

unsafe extern "C" fn swapped_draw(draw: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes one live draw.
    let mut d = unsafe { *draw };
    let inner = {
        let g = SWAP.lock().unwrap_or_else(|e| e.into_inner());
        let s = g.as_ref().expect("the hook is installed with its state");
        let n = usize::from(d.num_targets.max(1)).min(GLES_MAX_TARGETS);
        for slot in 0..n {
            let from = if slot == 0 { d.target_gpu } else { d.targets[slot].gpu };
            let Some(&(_, to)) = s.images.iter().find(|(f, _)| *f == from && from != 0) else { continue };
            d.targets[slot].gpu = to;
            d.target_tiled |= 1 << slot;
            if slot == 0 {
                d.target_gpu = to;
                d.target_cpu = core::ptr::null_mut();
            }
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

/// The heap the images are asked from (the back end's data heap).
const HEAP: u64 = 0x4000_0000;

/// A `SIZE` x `SIZE` image of samples, every byte [`SENTINEL`], that the
/// hook puts in the place of the colour target at `from`.
fn sample_image(from: u64) -> (ms_colour::Layout, u64) {
    let l = ms_colour::layout_of(SIZE, SIZE, GLES_SURF_RGBA8888).expect("a layout of samples");
    let mut mem = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc_aligned(HEAP, l.bytes as usize, l.align, OSAL_MEM_DATA, &mut mem), 0, "the image");
    assert!(mem.gpu.is_multiple_of(u64::from(l.align)), "the image starts on its alignment");
    with_platform(|p| bytes(p, mem.gpu, l.bytes as usize).fill(SENTINEL));
    SWAP.lock().unwrap().as_mut().unwrap().images.push((from, mem.gpu));
    (l, mem.gpu)
}

/// The bytes of sample (`sx`, `sy`) of the image at `gpu`.
fn sample_at(l: &ms_colour::Layout, gpu: u64, sx: u32, sy: u32) -> [u8; 4] {
    let off = layout::offset(Layout::SuperTiled, sx, sy, ms_colour::BPP, l.pitch) as u64;
    with_platform(|p| {
        let mut px = [0; 4];
        px.copy_from_slice(bytes(p, gpu + off, 4));
        px
    })
}

/// The live allocations of exactly `size` bytes.
fn allocations_of(size: usize) -> usize {
    with_platform(|p| p.sizes.values().filter(|(_, s)| *s == size).count())
}

/// A draw or a resolve of a kicked stream.
#[derive(Debug, PartialEq, Eq)]
enum Job {
    /// A draw into a super-tiled colour surface, by its address.
    Draw4x(u64),
    /// Any other draw, by its colour surface.
    Draw1x(u64),
    /// A resolve engine job, by its destination.
    Rs(u64),
}

/// The draws and resolve engine jobs of each stream kicked since `mark`.
fn streams_since(mark: usize) -> Vec<Vec<Job>> {
    let _ = kicked();
    with_platform(|p| {
        p.kicks[mark..]
            .iter()
            .map(|words| {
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
            })
            .collect()
    })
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

/// R,G,B,A as the pixel engine stores it in an RGBA8888 target: B,G,R,A.
fn stored([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    [b, g, r, a]
}

#[cfg(feature = "msaa-fbo")]
mod in_place {
    use super::*;
    use yakogl::vivante::backend::gc_refused_draws;
    use yakogl::vivante::early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA;
    use yakogl::vivante::msaa_fbo;

    /// A bound 4x framebuffer whose colour renderbuffer the hook replaces by
    /// an image of samples: the framebuffer, the image's layout and address,
    /// and the address of the renderbuffer's linear rows.
    fn target(depth: Option<GLenum>) -> (Fbo, ms_colour::Layout, u64, u64) {
        let fb = framebuffer(4, depth).unwrap();
        let rows = rb_gpu(fb.colour);
        let (l, image) = sample_image(rows);
        (fb, l, image, rows)
    }

    #[test]
    fn the_target_is_drawn_at_its_own_address_with_no_scratch_and_no_resolve() {
        on_gc7000(|| {
            install_hook(false);
            let (_fb, l, image, rows) = target(None);
            let rows_before = with_platform(|p| bytes(p, rows, (SIZE * SIZE * 4) as usize).to_vec());
            let refused = gc_refused_draws();
            let (mark, at) = (kicked(), ms_draws());
            /* a scratch would be a surface of the image's own size */
            let surfaces = allocations_of(l.bytes as usize);

            expect_layers([all(RED8)]);
            let seen = draw(RED);
            assert_eq!((seen.samples, seen.tiled, seen.targets[0].0), (4, true, image), "the draw the back end got");
            assert_eq!(gc_refused_draws(), refused, "the draw is not refused");

            /* its own address, with the words of a 4x draw */
            assert_eq!(ms_draws_since(at), [image], "one draw into a super-tiled surface: the image itself");
            let w = kicks_since(mark);
            for pipe in 0..2 {
                let a = written(&w, pe_pipe_color_addr(pipe));
                assert!(
                    !a.is_empty() && a.iter().all(|v| u64::from(*v) == image),
                    "PE_PIPE_COLOR_ADDR({pipe}): {a:x?}"
                );
            }
            let both = GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW;
            let formats = written(&w, GC_PE_COLOR_FORMAT);
            assert!(formats.iter().all(|v| v & both == both), "PE_COLOR_FORMAT: super-tiled: {formats:x?}");
            assert!(
                formats.iter().all(|v| v & GC_PE_COLOR_FORMAT_OVERWRITE == 0),
                "no OVERWRITE on a multisampled target: {formats:x?}"
            );
            assert_eq!(written(&w, GC_PE_COLOR_STRIDE), [l.pitch], "PE_COLOR_STRIDE: a padded row of samples");
            let configs = written(&w, GC_GL_MULTI_SAMPLE_CONFIG);
            assert!(!configs.is_empty() && configs.iter().all(|v| v & 3 == GC_MSAA_SAMPLES_4X), "4x: {configs:x?}");
            let logic = written(&w, GC_PE_LOGIC_OP);
            assert!(
                logic.iter().all(|v| v & pe_logic_op_single_buffer(3) == pe_logic_op_single_buffer(2)),
                "SINGLE_BUFFER 2, a surface that is not linear: {logic:x?}"
            );

            /* no scratch, no slot, no resolve where the stream ended */
            assert_eq!(
                allocations_of(l.bytes as usize),
                surfaces,
                "no surface of the image's size is made: no scratch"
            );
            assert_eq!(msaa_fbo::slots(), 0, "no kept-sample slot");
            assert!(written(&w, GC_RS_KICKER).is_empty(), "no resolve engine job in the stream");
            assert_eq!(streams_since(mark), [[Job::Draw4x(image)]], "one stream: the draw and nothing after it");

            /* every sample is the draw's, where it was drawn; the linear
             * rows of the renderbuffer the GL core made are not written */
            let n = 2 * SIZE;
            for (sx, sy) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
                assert_eq!(sample_at(&l, image, sx, sy), stored(RED8), "sample ({sx},{sy})");
            }
            let rows_after = with_platform(|p| bytes(p, rows, (SIZE * SIZE * 4) as usize).to_vec());
            assert_eq!(rows_after, rows_before, "nothing is resolved into the renderbuffer's rows");
        });
    }

    #[test]
    fn a_second_draw_in_a_later_stream_keeps_the_samples_of_the_first() {
        on_gc7000(|| {
            install_hook(false);
            let (_fb, l, image, _) = target(None);
            let (mark, at) = (kicked(), ms_draws());

            /* two streams (each helper draw ends in a finish); the model has
             * one layer for each, so a reload draw would find none */
            expect_layers([left_half_edge(RED8)]);
            draw_left_of(HALF_EDGE_X, 0.5, RED);
            expect_layers([right_half_edge(BLUE8)]);
            draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE);

            assert_eq!(ms_draws_since(at), [image, image], "two 4x draws, both into the image, and no reload");
            assert_eq!(
                streams_since(mark),
                [[Job::Draw4x(image)], [Job::Draw4x(image)]],
                "two streams, neither with a resolve"
            );
            let w = kicks_since(mark);
            assert!(written(&w, nte_descriptor_addr(0)).is_empty(), "no texture is sampled: no reload draw");
            assert_eq!(msaa_fbo::slots(), 0, "no kept-sample slot");

            /* the samples of both draws, side by side in pixel column 8 */
            for sy in 0..2 * SIZE {
                assert_eq!(sample_at(&l, image, 16, sy), stored(RED8), "sample (16,{sy}): the first draw's");
                assert_eq!(sample_at(&l, image, 17, sy), stored(BLUE8), "sample (17,{sy}): the second draw's");
                assert_eq!(sample_at(&l, image, 0, sy), stored(RED8), "sample (0,{sy})");
                assert_eq!(sample_at(&l, image, 2 * SIZE - 1, sy), stored(BLUE8), "the last sample of row {sy}");
            }

            /* read back averaged, as the GL core will read such an image */
            let bind = GlesTextureBind {
                format: GLES_TEXFMT_RGBA8,
                type_: GLES_TEXTYPE_2D_MS,
                layers: 1,
                mip_levels: 1,
                base_gpu: image,
                width: SIZE,
                height: SIZE,
                bytes: l.bytes,
                owned: GLES_TEXBIND_OWNED_MS,
                ..GlesTextureBind::ZERO
            };
            let r = TexelRect { x: 0, y: 0, w: SIZE, h: SIZE, ..Default::default() };
            let mut out = vec![0xeeu8; (SIZE * SIZE * 4) as usize];
            // SAFETY: `SIZE` rows of `SIZE` pixels, `SIZE * 4` bytes apart.
            assert!(unsafe { read_texels(&bind, &r, out.as_mut_ptr(), SIZE * 4) }, "the averaged read");
            let px = |x: u32, y: u32| {
                let i = ((y * SIZE + x) * 4) as usize;
                [out[i], out[i + 1], out[i + 2], out[i + 3]]
            };
            for y in 0..SIZE {
                assert_eq!(px(7, y), stored(RED8), "pixel (7,{y}): the first draw");
                assert_eq!(px(8, y), stored([128, 0, 128, 255]), "pixel (8,{y}): two samples of each draw");
                assert_eq!(px(9, y), stored(BLUE8), "pixel (9,{y}): the second draw");
            }
        });
    }

    #[test]
    fn a_4x_depth_renderbuffer_beside_it_is_drawn_in_its_own_storage() {
        on_gc7000(|| {
            install_hook(false);
            let (fb, l, image, _) = target(Some(GL_DEPTH24_STENCIL8));
            let depth = rb_gpu(fb.depth.unwrap());
            let refused = gc_refused_draws();
            let (mark, at) = (kicked(), ms_draws());

            /* the clear is a quad, a 4x draw like the other */
            expect_layers([all(BLACK8), all(RED8)]);
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_DEPTH_TEST);
                glDepthFunc(GL_LESS);
            }
            clear(BLACK);
            draw(RED);
            // SAFETY: a plain GL call.
            unsafe { glDisable(GL_DEPTH_TEST) };
            assert_eq!(gc_refused_draws(), refused, "neither is refused");
            assert_eq!(ms_draws_since(at), [image, image], "the clear quad and the draw, both into the image");

            let w = kicks_since(mark);
            assert!(written(&w, GC_RS_KICKER).is_empty(), "the clear is a quad, and nothing is resolved");
            assert_depth_drawn_in(&w, &[depth], "a 4x draw in place");
            let configs = written(&w, GC_PE_DEPTH_CONFIG);
            assert!(
                !configs.is_empty() && configs.iter().all(|v| v & GC_PE_DEPTH_SUPER_TILED != 0),
                "PE_DEPTH_CONFIG: super-tiled: {configs:x?}"
            );
            let strides = written(&w, GC_PE_DEPTH_STRIDE);
            assert!(
                !strides.is_empty() && strides.iter().all(|v| *v == l.pitch),
                "PE_DEPTH_STRIDE: a row of samples, as the colour image's: {strides:x?}"
            );
            let early = written(&w, GC_RA_EARLY_DEPTH);
            assert!(
                !early.is_empty() && early.iter().all(|v| v & RA_EARLY_DEPTH_LATE_DEPTH_MSAA != 0),
                "RA_EARLY_DEPTH: LATE_DEPTH_MSAA on a 4x draw with depth: {early:x?}"
            );
            for pipe in 0..2 {
                let a = written(&w, pe_pipe_color_addr(pipe));
                assert!(a.iter().all(|v| u64::from(*v) == image), "PE_PIPE_COLOR_ADDR({pipe}): {a:x?}");
            }
        });
    }

    #[test]
    fn a_single_sampled_draw_after_it_starts_a_new_stream() {
        on_gc7000(|| {
            install_hook(false);
            let single = framebuffer(0, None).unwrap();
            let single_at = rb_gpu(single.colour);
            let (ms, _, image, _) = target(None);
            let mark = kicked();

            /* no finish between the two: only the back end ends the stream */
            expect_layers([all(RED8)]);
            draw_no_finish(RED);
            bind(single.fb);
            draw_no_finish(BLUE);
            assert_eq!(err(), GL_NO_ERROR);

            let streams = streams_since(mark);
            assert_eq!(
                streams,
                [vec![Job::Draw4x(image)], vec![Job::Draw1x(single_at)]],
                "the 4x draw ends its stream (with no resolve); the single-sampled draw is the next one's"
            );
            let second = with_platform(|p| writes(&p.kicks[mark + 1]));
            let configs = written(&second, GC_GL_MULTI_SAMPLE_CONFIG);
            assert!(configs.iter().all(|v| v & 3 == GC_MSAA_SAMPLES_NONE), "the second stream is single-sampled");

            /* and two 4x draws in place share a stream */
            bind(ms.fb);
            let mark = kicked();
            expect_layers([all(RED8), all(BLUE8)]);
            draw_no_finish(RED);
            draw_no_finish(BLUE);
            assert_eq!(err(), GL_NO_ERROR);
            assert_eq!(streams_since(mark), [[Job::Draw4x(image), Job::Draw4x(image)]], "one stream, no resolve");
        });
    }

    #[test]
    fn two_such_targets_in_one_draw_are_refused() {
        on_gc7000(|| {
            install_hook(false);
            let (_fb, _, _, _) = target(None);
            let (e, second) = storage(4, GL_RGBA8);
            assert_eq!(e, GL_NO_ERROR);
            // SAFETY: a renderbuffer this test made, on the bound framebuffer.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_RENDERBUFFER, second) };
            // SAFETY: a plain GL call.
            assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
            let _ = sample_image(rb_gpu(second));
            let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
            // SAFETY: two enums.
            unsafe { glDrawBuffers(2, bufs.as_ptr()) };
            assert_eq!(err(), GL_NO_ERROR);

            let refused = gc_refused_draws();
            let mark = kicked();
            draw_no_finish(RED);
            assert_eq!(gc_refused_draws(), refused + 1, "the draw is refused");
            assert_ne!(err(), GL_NO_ERROR, "and the GL core reports it");
            let drawn: usize = streams_since(mark).iter().map(Vec::len).sum();
            assert_eq!(drawn, 0, "nothing of it reaches the GPU");
        });
    }

    /// The format test: a 4x RGBA16F renderbuffer is owned as well, as one
    /// TILED level of one sample a pixel, and has no layout of samples.
    #[test]
    fn a_4x_half_float_target_is_still_drawn_single_sampled() {
        on_gc7000(|| {
            install_hook(false);
            let fb = framebuffer_of(4, GL_RGBA16F, None).unwrap();
            let rows = rb_gpu(fb.colour);
            let mark = kicked();
            let seen = draw(RED);
            assert_eq!((seen.samples, seen.tiled), (4, true), "a 4x framebuffer on owned storage");
            assert_eq!(streams_since(mark), [[Job::Draw1x(rows)]], "drawn in place, single-sampled, unresolved");
            let configs = written(&kicks_since(mark), GC_GL_MULTI_SAMPLE_CONFIG);
            assert!(configs.iter().all(|v| v & 3 == GC_MSAA_SAMPLES_NONE), "one sample: {configs:x?}");
        });
    }
}

/// Without `msaa-fbo` no framebuffer object is 4x, so a draw handed over
/// with four samples and an owned 32-bit target is not drawn in place as
/// samples: it is a single-sampled draw into a TILED level.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn without_msaa_fbo_no_draw_is_in_place() {
    on_gc7000(|| {
        install_hook(true);
        /* GL_MAX_SAMPLES is 1 here: the hook gives the draw its four samples */
        let fb = framebuffer(0, None).unwrap();
        let (_, image) = sample_image(rb_gpu(fb.colour));
        let mark = kicked();
        draw_no_finish(RED);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(streams_since(mark), [[Job::Draw1x(image)]], "single-sampled");
        let configs = written(&kicks_since(mark), GC_GL_MULTI_SAMPLE_CONFIG);
        assert!(configs.iter().all(|v| v & 3 == GC_MSAA_SAMPLES_NONE), "one sample: {configs:x?}");
    });
}
