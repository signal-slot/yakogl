// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A 4x colour target keeps its samples when a later draw names more draw
//! buffers, on the GC7000UL (i.MX8MP), through the GL API into the Vivante
//! back end, on the host (issue #24).
//!
//! The shape: a 4x framebuffer with two colour renderbuffers draws to one
//! draw buffer, then `glDrawBuffers` enables the second and draws again.
//! While a 4x renderbuffer was linear rows with a scratch, the second draw
//! was single-sampled, straight into the rows, and the scratch had to be
//! resolved before it. Each 4x colour renderbuffer now holds its samples in
//! its own storage (`vivante::ms_colour`), and a draw of several such
//! targets is drawn 4x in place like a draw of one
//! (`vivante::backend`'s `ms_in_place`). So the hazard is gone with its
//! cause: no draw of the sequence is single-sampled, none writes one sample
//! a pixel over the samples, and nothing is resolved between the draws or
//! where a stream ends.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs`. What is checked is the order in the
//! kicked streams (4x draws only, into the renderbuffers' own storage, no
//! RS downsample) and, through a resolve blit, that the first target holds
//! the samples of every draw. Nothing here runs `glFinish` between the two
//! draws.
//!
//! Without `msaa-fbo` there is no 4x framebuffer object and so no such order
//! to keep; that build checks only that.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ms_resolve_before_single
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_resolve_before_single
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
/* the GL helpers are those of tests/es3_msaa_gc.rs; this file uses part of them */
#![allow(dead_code, unused_imports)]

use yakogl::gl::consts::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn there_is_no_4x_framebuffer_without_msaa_fbo() {
    on_gc7000(|| assert_eq!(framebuffer(4, None).err(), Some(GL_INVALID_OPERATION)));
}

#[cfg(feature = "msaa-fbo")]
mod order {
    use super::*;
    use core::ffi::c_void;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use yakogl::gl::draw::*;
    use yakogl::gl::framebuffer::*;
    use yakogl::gl::state::*;
    use yakogl::gl::types::*;
    use yakogl::gl::vertex::*;
    use yakogl::vivante::regs::*;

    /// A whole-target draw that leaves the stream open (`draw_quad` of the
    /// shared helpers finishes it), and what the back end was given for it.
    fn draw_no_finish(rgba: [f32; 4]) -> Seen {
        static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
        colour_program(rgba);
        SEEN.lock().unwrap().clear();
        // SAFETY: plain GL calls; the quad is a static.
        unsafe {
            glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let s = core::mem::take(&mut *SEEN.lock().unwrap());
        s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
    }

    fn draw_buffers(bufs: &[GLenum]) {
        // SAFETY: `bufs.len()` enums.
        unsafe { glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR);
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Job {
        /// A draw into a supertiled colour surface (an image of 4x samples),
        /// by its first colour surface.
        Draw4x(u64),
        /// Any other draw, by its first colour surface.
        Draw1x(u64),
        /// An RS 2x2 downsample, by its destination.
        Resolve(u64),
    }

    /// The draws and resolves of the streams kicked since `mark`, in order,
    /// and how many streams they were.
    fn jobs_since(mark: usize) -> (Vec<Job>, usize) {
        let streams = kicked() - mark;
        let regs = RefCell::new(BTreeMap::<u32, u32>::new());
        let jobs = RefCell::new(Vec::new());
        let reg = |r: u32| regs.borrow().get(&r).copied().unwrap_or(0);
        with_platform(|p| {
            for words in &p.kicks[mark..] {
                walk(
                    words,
                    |r, v| {
                        regs.borrow_mut().insert(r, v);
                        let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
                        if r == GC_RS_KICKER && reg(GC_RS_CONFIG) & both == both {
                            jobs.borrow_mut().push(Job::Resolve(u64::from(reg(rs_pipe_dest_addr(0)))));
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
            }
        });
        (jobs.into_inner(), streams)
    }

    /// The draw with two draw buffers is a 4x draw into both renderbuffers'
    /// own samples: it follows the 4x draws of one draw buffer with no
    /// resolve and no single-sampled draw in between, and the samples of
    /// the first target hold all three draws afterwards.
    #[test]
    fn a_draw_with_more_draw_buffers_draws_on_in_the_samples() {
        on_gc7000(|| {
            let a = framebuffer(4, None).unwrap();
            let (e, second) = storage(4, GL_RGBA8);
            assert_eq!(e, GL_NO_ERROR);
            // SAFETY: a renderbuffer this test made, on the bound framebuffer.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_RENDERBUFFER, second) };
            // SAFETY: a plain GL call.
            assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
            let (first, other) = (samples_of(a.colour), samples_of(second));
            assert_ne!(first, other, "each renderbuffer has storage of its own");

            let (mark, r) = (kicked(), resolves());
            /* the clear and the first draw; then the draw of both buffers,
             * one layer a target: the left half of the first, all of the second */
            expect_layers([all(BLACK8), all(RED8), left_half_edge(BLUE8), all(BLUE8)]);
            clear(BLACK);
            let one = draw_no_finish(RED);
            assert_eq!(one.targets.len(), 1);
            assert_in_place(&one, first, "one draw buffer");

            draw_buffers(&[GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1]);
            let two = draw_no_finish(BLUE);
            assert_eq!(two.targets.len(), 2, "both draw buffers reach the back end");
            assert_in_place(&two, first, "two draw buffers: the first colour target did not change");
            assert_eq!(two.targets[1].0, other, "and the second is its renderbuffer's own samples");

            let (jobs, _streams) = jobs_since(mark);
            assert_eq!(
                jobs,
                [Job::Draw4x(first), Job::Draw4x(first), Job::Draw4x(first)],
                "the clear and both draws at 4x in the storage: no resolve, no single-sampled draw"
            );
            assert_eq!(resolves_since(r), [], "nothing is resolved where a stream ends");
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no scratch is kept for a renderbuffer");

            /* back to one draw buffer: the draw goes on in the same samples,
             * with no reload draw */
            draw_buffers(&[GL_COLOR_ATTACHMENT0]);
            let at = ms_draws();
            expect_layers([right_half_edge(RED8)]);
            assert_in_place(&draw_no_finish(RED), first, "one draw buffer again");
            assert_eq!(ms_draws_since(at), [first], "the draw alone: nothing to reload");

            /* the first target holds every draw's samples: blue left of the
             * edge from the second draw, red right of it from the third */
            let (e, _dst) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
            assert_eq!(e, GL_NO_ERROR);
            assert_eq!(pixel(3), BLUE8);
            assert_eq!(pixel(13), RED8);
            let edge = pixel(8);
            assert!(near(edge, [128, 0, 128, 255]), "two blue samples, two red: {edge:?}");
        });
    }
}
