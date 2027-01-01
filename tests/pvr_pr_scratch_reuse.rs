// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! PowerVR partial render: gl_test case 271's order of frames before its
//! sweep in arm i (driver/tools/pvrlab/gl_test_prvariants.inc,
//! `prv_kept_wh`), through the GL core into the real back end, and arm g's
//! (`prv_reuse_wh`) beside it. A 1024x1024 RGBA8 target with a D16 depth
//! buffer, four other sizes, the target again: the target takes over the slot
//! of the first of the four.
//!
//! - arm i: that slot's scratch (1088x1024) is larger than the target's, and
//!   its memory is kept: the target's kick names the same address, nothing is
//!   freed, and the KiB the back end holds (`pvr_backend_pool_owners`) are
//!   unchanged;
//! - arm g: that slot's scratch (96x80) is too small: another address, and
//!   more KiB held.
//!
//! The rig is tests/common/pvr_egl_rig.rs: no pixels, every submit complete
//! when waited for. Nothing here ran on a board.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_pr_scratch_reuse
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;

use rig::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::{glClear, glFinish, glViewport};
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::pvr::backend::*;

const TARGET: (u32, u32) = (1024, 1024);
const ARM_I: [(u32, u32); 4] = [(1088, 1024), (128, 96), (160, 112), (192, 128)];
const ARM_G: [(u32, u32); 4] = [(96, 80), (128, 96), (160, 112), (192, 128)];

struct Fbo {
    fbo: GLuint,
    tex: GLuint,
    depth: GLuint,
}

fn sized((w, h): (u32, u32)) -> Fbo {
    let mut f = Fbo { fbo: 0, tex: 0, depth: 0 };
    let (w, h) = (w as GLsizei, h as GLsizei);
    // SAFETY: plain GL calls on the current context.
    unsafe {
        glGenTextures(1, &mut f.tex);
        glBindTexture(GL_TEXTURE_2D, f.tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenRenderbuffers(1, &mut f.depth);
        glBindRenderbuffer(GL_RENDERBUFFER, f.depth);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, w, h);
        glGenFramebuffers(1, &mut f.fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, f.fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, f.tex, 0);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, f.depth);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
    }
    f
}

fn delete(f: Fbo) {
    // SAFETY: plain GL calls; the names are this test's.
    unsafe {
        glDeleteFramebuffers(1, &f.fbo);
        glDeleteRenderbuffers(1, &f.depth);
        glDeleteTextures(1, &f.tex);
    }
}

/// One cleared, finished frame into `f`; the scratch its kick names (address,
/// bytes).
fn frame(f: &Fbo, (w, h): (u32, u32)) -> (u64, u32) {
    forget();
    // SAFETY: plain GL calls on the current context.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, f.fbo);
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
    draw_full(w, h);
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let k = kicks();
    assert_eq!(k.len(), 1, "{:?}", logs());
    let p = k[0].k.frag_pr;
    (p.spm_scratch_gpu, p.spm_scratch_bytes)
}

fn draw_full(w: u32, h: u32) {
    // SAFETY: plain GL calls on the current context.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        yakogl::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 6);
    }
    assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
}

struct Run {
    /// The target's first frame, the first other size's, the target again.
    first: (u64, u32),
    holder: (u64, u32),
    again: (u64, u32),
    /// `pvr_backend_pool_owners` before and after the target's second frame.
    held: (u64, u64),
    freed: Vec<u64>,
}

fn run(others: [(u32, u32); 4]) -> Run {
    let _r = rig(Setup::TODAY);
    pvr_backend_set_option(PVR_BACKEND_OPT_PARTIAL_RENDER, 1);
    let _page = page(); /* the program and the vertices */
    let target = sized(TARGET);
    let first = frame(&target, TARGET);
    let mut holder = (0, 0);
    for (i, &size) in others.iter().enumerate() {
        let f = sized(size);
        let s = frame(&f, size);
        assert_eq!(s.1, size.0 * size.1 * 4, "{size:?} got a scratch of its size");
        if i == 0 {
            holder = s;
        }
        delete(f);
    }
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, target.fbo) };
    let before = pvr_backend_pool_owners();
    let again = frame(&target, TARGET);
    let freed = events()
        .iter()
        .filter_map(|e| match *e {
            Ev::Free { gpu, .. } => Some(gpu),
            _ => None,
        })
        .collect();
    let held = (before, pvr_backend_pool_owners());
    delete(target);
    Run { first, holder, again, held, freed }
}

#[test]
fn arm_i_keeps_the_slots_memory_and_arm_g_replaces_it() {
    let mib4 = 1024 * 1024 * 4;

    let i = run(ARM_I);
    println!(
        "arm i: target {:#x}, 1088x1024 {:#x} ({} bytes), target again {:#x} ({} bytes), held {} -> {} KiB",
        i.first.0, i.holder.0, i.holder.1, i.again.0, i.again.1, i.held.0, i.held.1
    );
    assert_eq!((i.first.1, i.holder.1, i.again.1), (mib4, 1088 * 1024 * 4, mib4));
    assert_ne!(i.first.0, i.holder.0);
    assert_eq!(i.again.0, i.holder.0, "the first other size's memory, kept");
    assert!(!i.freed.contains(&i.holder.0), "{:x?}", i.freed);
    assert_eq!(i.held.0, i.held.1, "nothing allocated or given back");

    let g = run(ARM_G);
    println!(
        "arm g: target {:#x}, 96x80 {:#x} ({} bytes), target again {:#x} ({} bytes), held {} -> {} KiB",
        g.first.0, g.holder.0, g.holder.1, g.again.0, g.again.1, g.held.0, g.held.1
    );
    assert_ne!(g.again.0, g.holder.0, "too small: replaced");
    assert!(g.held.1 > g.held.0, "{:?}", g.held);
}
