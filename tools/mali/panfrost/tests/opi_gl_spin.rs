// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Zephyr image `opi_gl_spin`'s GL program (tools/probes/orangepi_zero2w/
//! opi_gl_spin/src/spin_scene.c, compiled by build.rs) over the G31 mock with a
//! display: nothing refused, a kick a frame, and a buffer that is on the screen,
//! or was until the show before, is not drawn into.
//!
//! `cargo test -p yakogl-mali-panfrost --test opi_gl_spin -- --nocapture`
//! prints the GPU memory the program takes.

use std::ffi::{c_char, CStr};

use yakogl::gl::egl::{GlesNativeWindow, GLES_NATIVE_FORMAT_RGBA8888};
use yakogl::osal::OsalGpuMem;
use yakogl_mali_panfrost::jm_walk::{walk_addresses, Memory};
use yakogl_mali_panfrost::mock_g31;

const BYTES: usize = 1280 * 720 * 4;

extern "C" {
    fn spin_scene_open(win: *const GlesNativeWindow, line: extern "C" fn(*const c_char), alive: extern "C" fn())
        -> i32;
    fn spin_scene_draw(n: u32);
    fn spin_scene_swap() -> i32;
    fn spin_scene_check() -> u32;
}

extern "C" fn line(text: *const c_char) {
    // SAFETY: spin_scene.c gives a NUL-terminated line.
    println!("opi_gl_spin: {}", unsafe { CStr::from_ptr(text) }.to_string_lossy());
}
extern "C" fn alive() {}

/// The colour buffer kick `n` draws into, as its fragment job says.
fn target(n: usize) -> u64 {
    mock_g31::with(|m| {
        let mut mem = Memory::new();
        for (gpu, bytes, _) in &m.bufs {
            mem.add(*gpu, bytes.to_vec());
        }
        let (_, named) = walk_addresses(&[(m.kicks[n].fragment, &mem)]);
        let at: Vec<u64> =
            named.iter().filter(|(_, path)| path.ends_with("rt/0/writeback_buffer/base")).map(|(a, _)| *a).collect();
        assert_eq!(at.len(), 1, "one colour buffer in {named:#?}");
        at[0]
    })
}

#[test]
fn no_frame_is_drawn_into_a_buffer_the_display_may_read() {
    mock_g31::install_with_display();
    // SAFETY: the installed table's op, as include/gles_osal.h says; then the
    // program's calls in their order (spin_scene.h).
    unsafe {
        let mut w = OsalGpuMem::ZERO;
        assert_eq!((yakogl::osal::ops().unwrap().gpu_alloc.unwrap())(0, BYTES, 0, &mut w), 0);
        let win = GlesNativeWindow {
            phys: w.phys,
            width: 1280,
            height: 720,
            stride_bytes: 1280 * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888,
        };
        assert_eq!(spin_scene_open(&win, line, alive), 0);
        for n in 0..12 {
            spin_scene_draw(n);
            assert_eq!(spin_scene_swap(), 0);
            let (kicks, shown) = mock_g31::with(|m| (m.kicks.len(), m.shown.clone()));
            assert_eq!((kicks, shown.len()), (n as usize + 1, n as usize), "a kick a frame, shown one swap later");
            let t = target(n as usize);
            // the one on the screen, and the one the display engine may still
            // read if it takes an address only at its next frame
            for s in shown.iter().rev().take(2) {
                assert_ne!(t, s.0, "frame {n}");
            }
            if n > 0 {
                assert_eq!(shown[n as usize - 1].0, target(n as usize - 1), "the frame before is the one shown");
            }
        }
        /* no GPU ran it: every point is wrong but none is an error */
        spin_scene_draw(0);
        assert_eq!(spin_scene_check(), 16);
    }
    assert_eq!(yakogl::backend::yakogl_gpu_work_lost(), 0);
    assert_eq!(yakogl::backend::yakogl_draws_refused(), 0);
    let total = mock_g31::with(|m| m.peak);
    println!("opi_gl_spin: {total} bytes of GPU memory at most, {} of them the window's three buffers", 3 * BYTES);
}
