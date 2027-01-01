// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The counters of the PowerVR back end's two options as C reads them, for
//! the `glmark2-counters:` line (docs/notes/glmark2-scene-counters.md):
//! `pvr_vertex_reuse_counters` (feature `pvr-vertex-reuse`) and
//! `pvr_twiddled_copy_counters` (feature `pvr-twiddled-maps`), called by
//! their exported names. Real EGL, GL core and PowerVR back end over the
//! recording platform of tests/common/pvr_egl_rig.rs.
//!
//! - without work every value is zero, and a null pointer is left alone;
//! - index reuse: the second draw of a repeating buffer builds a list, each
//!   later one counts a piece; a write drops it; a buffer without repeats is
//!   rejected;
//! - twiddled copies: the third draw of a mipmapped texture makes the copy,
//!   each later one counts a bind; a write drops it and its bytes; a copy
//!   there is no memory for is refused;
//! - with neither option the two names are free: this file defines them
//!   itself.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_option_counters
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-vertex-reuse --test pvr_option_counters
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-twiddled-maps --test pvr_option_counters
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-vertex-reuse
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-twiddled-maps
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;

/* ---- both options off ------------------------------------------------------------- */

/// A library that exported either name in this build would clash with these
/// at the link.
#[cfg(not(any(feature = "pvr-vertex-reuse", feature = "pvr-twiddled-maps")))]
mod off {
    use super::rig::*;

    #[no_mangle]
    extern "C" fn pvr_vertex_reuse_counters() -> u32 {
        1
    }

    #[no_mangle]
    extern "C" fn pvr_twiddled_copy_counters() -> u32 {
        2
    }

    #[test]
    fn neither_counter_export_is_in_the_library() {
        let _r = rig(Setup::TODAY);
        assert_eq!((pvr_vertex_reuse_counters(), pvr_twiddled_copy_counters()), (1, 2));
    }
}

/* ---- index reuse ------------------------------------------------------------------ */

#[cfg(feature = "pvr-vertex-reuse")]
mod reuse {
    use super::rig::*;
    use core::ffi::c_void;
    use yakogl::gl::buffer::*;
    use yakogl::gl::consts::*;
    use yakogl::gl::state::glFinish;
    use yakogl::gl::types::*;

    extern "C" {
        fn pvr_vertex_reuse_counters(builds: *mut u32, rejected: *mut u32, pieces: *mut u32, dropped: *mut u32);
    }

    /// (builds, rejected, pieces, dropped).
    fn counters() -> [u32; 4] {
        let mut c = [u32::MAX; 4];
        let p = c.as_mut_ptr();
        // SAFETY: four writable words.
        unsafe { pvr_vertex_reuse_counters(p, p.add(1), p.add(2), p.add(3)) };
        c
    }

    const N: usize = 6000;

    /// A buffer of `N` vertices, `distinct` of them different, in use.
    fn buffer(distinct: usize) -> Vec<[f32; 4]> {
        let v: Vec<[f32; 4]> = (0..N).map(|i| [(i % distinct) as f32, 0.0, 0.0, 1.0]).collect();
        let mut b = 0;
        // SAFETY: plain GL calls; `v` is live for the upload.
        unsafe {
            glGenBuffers(1, &mut b);
            glBindBuffer(GL_ARRAY_BUFFER, b);
            glBufferData(GL_ARRAY_BUFFER, size_of_val(&v[..]) as GLsizeiptr, v.as_ptr().cast(), GL_STATIC_DRAW);
        }
        use_vertices(b);
        v
    }

    fn frame() {
        clear();
        draw(N as u32, PAGE);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
    }

    #[test]
    fn a_repeated_draw_builds_one_list_and_counts_its_pieces() {
        let _r = rig(Setup::TODAY);
        page();
        assert_eq!(counters(), [0; 4], "no work yet");
        let v = buffer(35);
        frame();
        assert_eq!(counters(), [0; 4], "the first sight draws in order");
        frame();
        assert_eq!(counters(), [1, 0, 1, 0]);
        frame();
        frame();
        assert_eq!(counters(), [1, 0, 3, 0]);
        // SAFETY: plain GL calls; `v` holds the vertex.
        unsafe { glBufferSubData(GL_ARRAY_BUFFER, 0, 16, v.as_ptr() as *const c_void) };
        frame();
        assert_eq!(counters(), [1, 0, 3, 1], "the write dropped the list");

        /* every null pointer is skipped */
        let mut dropped = 0;
        let null = core::ptr::null_mut();
        // SAFETY: null or writable.
        unsafe { pvr_vertex_reuse_counters(null, null, null, &mut dropped) };
        assert_eq!(dropped, 1);
    }

    #[test]
    fn a_buffer_without_repeats_is_rejected() {
        let _r = rig(Setup::TODAY);
        page();
        buffer(N);
        for _ in 0..4 {
            frame();
        }
        assert_eq!(counters(), [1, 1, 0, 0]);
    }
}

/* ---- twiddled copies -------------------------------------------------------------- */

#[cfg(feature = "pvr-twiddled-maps")]
mod twiddled {
    use super::rig::*;
    use core::ffi::c_void;
    use yakogl::gl::consts::*;
    use yakogl::gl::program::glUseProgram;
    use yakogl::gl::texture::*;
    use yakogl::gl::types::*;
    use yakogl::pvr::twiddled_copy::{copy_bytes, QUIET_BINDS};

    extern "C" {
        fn pvr_twiddled_copy_counters(
            copies: *mut u32,
            dropped: *mut u32,
            refused: *mut u32,
            binds: *mut u32,
            bytes: *mut u32,
        );
    }

    /// (copies, dropped, refused, binds, bytes).
    fn counters() -> [u32; 5] {
        let mut c = [u32::MAX; 5];
        let p = c.as_mut_ptr();
        // SAFETY: five writable words.
        unsafe { pvr_twiddled_copy_counters(p, p.add(1), p.add(2), p.add(3), p.add(4)) };
        c
    }

    const SIDE: GLsizei = 64;

    /// The page, a sampling program, and a trilinear `SIDE` x `SIDE` texture
    /// with its whole chain, bound.
    fn scene() -> (Rig, Page) {
        let r = rig(Setup::TODAY);
        let page = page();
        let p = program_tex();
        let texels = vec![0x40u8; (SIDE * SIDE * 4) as usize];
        let mut t = 0;
        // SAFETY: plain GL calls; `texels` holds level 0, the largest.
        unsafe {
            glUseProgram(p);
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
            let (mut side, mut level) = (SIDE, 0);
            while side != 0 {
                let px = texels.as_ptr() as *const c_void;
                glTexImage2D(GL_TEXTURE_2D, level, GL_RGBA as GLint, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
                (side, level) = (side / 2, level + 1);
            }
        }
        assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
        (r, page)
    }

    fn sample(times: u32) {
        for _ in 0..times {
            draw(6, PAGE);
        }
        assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
    }

    fn write_a_texel() {
        let px = [9u8; 4];
        // SAFETY: plain GL calls; `px` holds the texel.
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast()) };
    }

    #[test]
    fn a_mipmapped_texture_sampled_often_enough_gets_a_counted_copy() {
        let _s = scene();
        let bytes = copy_bytes(SIDE as u32, SIDE as u32);
        assert_eq!(counters(), [0; 5], "no work yet");
        sample(QUIET_BINDS - 1);
        assert_eq!(counters(), [0; 5]);
        sample(1);
        assert_eq!(counters(), [1, 0, 0, 1, bytes]);
        sample(4);
        assert_eq!(counters(), [1, 0, 0, 5, bytes]);
        write_a_texel();
        sample(1);
        assert_eq!(counters(), [1, 1, 0, 5, 0], "the write dropped the copy");

        /* every null pointer is skipped */
        let mut binds = 0;
        let null = core::ptr::null_mut();
        // SAFETY: null or writable.
        unsafe { pvr_twiddled_copy_counters(null, null, null, &mut binds, null) };
        assert_eq!(binds, 5);
    }

    #[test]
    fn a_copy_without_memory_is_counted_as_refused() {
        let _s = scene();
        refuse_alloc(copy_bytes(SIDE as u32, SIDE as u32) as usize);
        sample(QUIET_BINDS + 2);
        assert_eq!(counters(), [0, 0, 1, 0, 0]);
    }
}
