// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): a shadow-shaped frame adds nothing to the CPU-pass
//! counter of glmark2's PERF page 4 v3
//! (`yakogl_gc_fallback_stats().carveout_cpu_bytes`, mipmap.rs), the one the
//! CPU mipmap filter adds to.
//!
//! The counter also took the bytes a CPU depth resolve read from a surface
//! of the back end's depth table (`ds_cache::resolve_depth`, one D24S8 word
//! a resolved texel). No GL path selects such a surface any more: a depth
//! texture is owned D24S8 storage, drawn and sampled in place. Pinned here:
//! a depth pass into a depth texture adds nothing and runs no CPU resolve,
//! whether or not a draw samples the texture afterwards.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_resolve_bytes_counter
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use gc_scenes::*;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::{glBindFramebuffer, glFramebufferTexture2D};
use yakogl::gl::state::{glClear, glColorMask, glViewport};
use yakogl::gl::types::*;
use yakogl::vivante::mipmap::{yakogl_gc_fallback_stats, YakoglGcFallbackStats};

/// The counter's value now.
fn bytes() -> u64 {
    let mut s = YakoglGcFallbackStats::default();
    // SAFETY: a valid out.
    assert_eq!(unsafe { yakogl_gc_fallback_stats(&mut s) }, 0);
    s.carveout_cpu_bytes
}

/// The counter and the OSAL are process-wide: one test at a time.
static LOCK: Mutex<()> = Mutex::new(());

/* ---- the shadow-shaped frame --------------------------------------------------------- */

const W: u32 = 96;
const H: u32 = 80;

/// A depth pass into a depth texture; the sampling draw only when `sample`.
fn shadow_frame(sample: bool) -> Box<dyn FnMut()> {
    let depth_tex = depth_texture(W, H);
    let fbo = framebuffer(None, Depth::Texture(depth_tex), W, H);
    let depth_prog = program(MODEL_VS, FLAT_FS, &[]);
    let ground_prog = program(QUAD_VS, GROUND_FS, &[("ShadowMap", 0)]);
    let horse = model_vbo();
    let ground = quad_vbo();
    Box::new(move || {
        step("depth pass");
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth_tex, 0);
            glViewport(0, 0, W as GLsizei, H as GLsizei);
            glColorMask(0, 0, 0, 0);
            glClear(GL_DEPTH_BUFFER_BIT);
        }
        draw(depth_prog, horse, GL_TRIANGLES, 96);
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glViewport(0, 0, CANVAS_W as GLsizei, CANVAS_H as GLsizei);
            glColorMask(1, 1, 1, 1);
        }
        if sample {
            step("ground");
            bind(GL_TEXTURE0, depth_tex);
            draw(ground_prog, ground, GL_TRIANGLE_STRIP, 4);
            bind(GL_TEXTURE0, 0);
        }
    })
}

/// One run of the frame; returns the counter's growth and the CPU resolves
/// the counted frames ran.
fn run_frames(sample: bool) -> (u64, u32) {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let before = bytes();
    let (counts, _) = run(Gpu::Done, move || shadow_frame(sample));
    (bytes() - before, counts.iter().map(|c| c.resolves).sum())
}

#[test]
fn a_shadow_frame_resolves_nothing_and_adds_nothing() {
    for sample in [false, true] {
        let (grown, resolves) = run_frames(sample);
        assert_eq!(resolves, 0, "sampling draw {sample}: no CPU resolve of an owned depth texture");
        assert_eq!(grown, 0, "sampling draw {sample}: the counter does not grow");
    }
}
