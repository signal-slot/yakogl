// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A 4x colour target is resolved before a later single-sampled draw to it,
//! on the GC7000UL (i.MX8MP), through the GL API into the Vivante back end,
//! on the host (issue #24).
//!
//! The shape: a 4x framebuffer with two colour renderbuffers draws to one
//! draw buffer, then `glDrawBuffers` enables the second and draws again. The
//! first colour target does not change, so the stream goes on; the second
//! draw has two targets, so it is drawn single-sampled, straight into the
//! storage (`vivante::msaa_fbo::unsupported`). The resolve of the first
//! draw's scratch must come before it: at the end of the stream it would
//! copy the older samples over the newer pixels.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs`. The model does not draw single-sampled
//! draws, so what is checked is the order in the kicked streams: 4x draw,
//! RS downsample into the first target, single-sampled draw, and no
//! downsample after it. Nothing here runs `glFinish` between the two draws:
//! a finish would end the stream itself.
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
        /// A draw into a supertiled (4x scratch) colour surface.
        Draw4x,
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
                        jobs.borrow_mut().push(if reg(GC_PE_COLOR_FORMAT) & GC_PE_COLOR_FORMAT_SUPER_TILED != 0 {
                            Job::Draw4x
                        } else {
                            Job::Draw1x(u64::from(reg(pe_pipe_color_addr(0))))
                        })
                    },
                );
            }
        });
        (jobs.into_inner(), streams)
    }

    #[test]
    fn a_draw_with_more_draw_buffers_comes_after_the_resolve() {
        on_gc7000(|| {
            let a = framebuffer(4, None).unwrap();
            let (e, second) = storage(4, GL_RGBA8);
            assert_eq!(e, GL_NO_ERROR);
            // SAFETY: a renderbuffer this test made, on the bound framebuffer.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_RENDERBUFFER, second) };
            // SAFETY: a plain GL call.
            assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);

            let mark = kicked();
            expect_layers([all(BLACK8), all(RED8)]);
            clear(BLACK);
            let one = draw_no_finish(RED);
            assert_eq!((one.samples, one.targets.len()), (4, 1));
            let first = one.targets[0].0;

            draw_buffers(&[GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1]);
            let two = draw_no_finish(BLUE);
            assert_eq!(two.targets.len(), 2, "both draw buffers reach the back end");
            assert_eq!(two.targets[0].0, first, "the first colour target did not change");

            let (jobs, streams) = jobs_since(mark);
            assert_eq!(
                jobs,
                [Job::Draw4x, Job::Draw4x, Job::Resolve(first), Job::Draw1x(first)],
                "the clear and the draw at 4x, their resolve, then the single-sampled draw"
            );
            assert_eq!(streams, 2, "the resolve ends the first stream");
            assert_eq!(
                yakogl::vivante::msaa_fbo::kept(first).map(|k| k.1),
                Some(false),
                "the kept samples are older than the storage"
            );

            /* back to one draw buffer: the samples are taken from the storage
             * again (a reload draw), not drawn on from the older scratch */
            draw_buffers(&[GL_COLOR_ATTACHMENT0]);
            let at = ms_draws();
            expect_layers([all(BLACK8), all(RED8)]);
            assert_eq!(draw_no_finish(RED).samples, 4);
            assert_eq!(ms_draws_since(at).len(), 2, "the reload and the draw");
            let _ = a;
        });
    }
}
