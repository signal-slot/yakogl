// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP), issue #24: a kick that did not reach the GPU does not
//! make the kept samples of its 4x target loadable.
//!
//! `vivante::msaa_fbo` keeps the samples of a 4x framebuffer object between
//! jobs and says whether the next job may draw on from them. A job whose
//! stream is lost stored nothing: samples that were older than the resolved
//! image before it still are, and the next job must start from that image (the
//! reload draw). Drawn on from instead, they would be resolved over it.
//!
//! The shape: a 4x draw, a single-sampled draw over it (two draw buffers,
//! `msaa_fbo::unsupported`), which leaves the kept samples older than the
//! storage, then a 4x draw whose kick is lost, then a 4x draw of the left
//! half. The right half must still be the single-sampled draw's. The kick is
//! lost both ways `frame_submit` can lose one: `submit` returns an error, and
//! the OSAL has no `submit` at all. A last case loses a job on samples that
//! were loadable: they stay so, and no edge is averaged for nothing.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs`. Without `msaa-fbo` there is no 4x
//! framebuffer object; that build checks only that.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_lost_kick_4x_state
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_lost_kick_4x_state
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
/* the shared helpers; this file uses part of them */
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
mod lost {
    use super::*;
    use core::ffi::c_void;
    use yakogl::gl::framebuffer::*;
    use yakogl::gl::types::*;
    use yakogl::osal::{self, osal_set_ops, OsalOps};
    use yakogl::vivante::msaa_fbo::kept;

    type Submit = unsafe extern "C" fn(*const c_void, usize) -> i64;

    unsafe extern "C" fn refuse(_kick: *const c_void, _len: usize) -> i64 {
        -5
    }

    /// Run `f` with `submit` in the place of the stand-in's own.
    fn with_submit<R>(submit: Option<Submit>, f: impl FnOnce() -> R) -> R {
        let own = osal::ops().expect("the stand-in OSAL");
        // SAFETY: a bitwise copy of a table of function pointers, leaked and
        // never mutated after it is installed; `on_gc7000` holds the lock.
        unsafe {
            let mut t: OsalOps = core::ptr::read(own);
            t.submit = submit;
            osal_set_ops(Box::leak(Box::new(t)));
        }
        let r = f();
        // SAFETY: the table installed before, a static of the model.
        unsafe { osal_set_ops(own) };
        r
    }

    fn draw_buffers(bufs: &[GLenum]) {
        // SAFETY: `bufs.len()` enums.
        unsafe { glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR);
    }

    /// RGBA of pixel (`x`, 8) of the linear RGBA8 storage at `gpu`, which the
    /// pixel engine keeps as B,G,R,A. Not glReadPixels: the first read after a
    /// lost kick withholds its data.
    fn stored_pixel(gpu: u64, x: u32) -> [u8; 4] {
        with_platform(|p| {
            let b = bytes(p, gpu + u64::from((8 * SIZE + x) * 4), 4);
            [b[2], b[1], b[0], b[3]]
        })
    }

    /// A draw whose kick `submit` loses: no stream reaches the model.
    fn lose_a_draw(submit: Option<Submit>) {
        let before = kicked();
        assert_eq!(with_submit(submit, || draw(RED)).samples, 4);
        assert_eq!(kicked(), before, "the kick was lost");
    }

    fn samples_older_than_the_storage(submit: Option<Submit>) {
        on_gc7000(|| {
            with_platform(|p| p.single_sampled = true);
            framebuffer(4, None).unwrap();
            let (e, second) = storage(4, GL_RGBA8);
            assert_eq!(e, GL_NO_ERROR);
            // SAFETY: a renderbuffer this test made, on the bound framebuffer.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_RENDERBUFFER, second) };

            /* kept samples: green */
            expect_layers([all(BLACK8), all(GREEN_PX)]);
            clear(BLACK);
            let seen = draw(GREEN);
            let target = seen.targets[0].0;
            assert!(!seen.tiled, "linear storage, as `stored_pixel` reads it");
            assert_eq!(kept(target).map(|k| k.1), Some(true));

            /* the storage: blue, written without the samples */
            draw_buffers(&[GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1]);
            expect_layers([all(BLUE8), all(BLUE8)]);
            draw(BLUE);
            draw_buffers(&[GL_COLOR_ATTACHMENT0]);
            assert_eq!(kept(target).map(|k| k.1), Some(false));
            assert_eq!(stored_pixel(target, 12), BLUE8);

            lose_a_draw(submit);
            assert_eq!(kept(target).map(|k| k.1), Some(false), "a lost job stored no samples");

            /* the next job starts from the storage */
            let mark = ms_draws();
            expect_layers([Layer::Broadcast { src: target }, left_half_edge(RED8)]);
            draw_left_of(HALF_EDGE_X, 0.5, RED);
            assert_eq!(stored_pixel(target, 2), RED8);
            assert_eq!(stored_pixel(target, 12), BLUE8, "the pixels the draw does not cover are kept");
            assert_eq!(ms_draws_since(mark).len(), 2, "the reload and the draw");
            assert_eq!(kept(target).map(|k| k.1), Some(true), "a job that was submitted did store them");
        });
    }

    #[test]
    fn a_failed_submit_does_not_make_old_samples_loadable() {
        samples_older_than_the_storage(Some(refuse));
    }

    #[test]
    fn a_kick_with_no_submit_op_does_not_make_old_samples_loadable() {
        samples_older_than_the_storage(None);
    }

    #[test]
    fn samples_loadable_before_a_lost_kick_stay_loadable() {
        on_gc7000(|| {
            framebuffer(4, None).unwrap();
            /* pixel 8 is half green */
            expect_layers([all(BLACK8), left_half_edge(GREEN_PX)]);
            clear(BLACK);
            let target = draw_left_of(HALF_EDGE_X, 0.5, GREEN).targets[0].0;

            lose_a_draw(Some(refuse));
            assert_eq!(kept(target).map(|k| k.1), Some(true));

            let mark = ms_draws();
            expect_layers([right_half_edge(GREEN_PX)]);
            draw_quad(HALF_EDGE_X, 1.0, 0.5, GREEN);
            assert_eq!(ms_draws_since(mark).len(), 1, "no reload");
            assert_eq!(stored_pixel(target, 8), GREEN_PX, "both halves of the edge pixel are kept");
        });
    }
}
