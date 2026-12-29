// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Zephyr image `opi_gl_tri`'s GL program (src/opi_gl.rs) over the G31
//! mock: compiled, linked and drawn with nothing refused, one kick; the
//! kick's job chains as `path: value` lines (src/jm_walk.rs) are
//! tests/opi_gl.walk. driver/rust's test of the Zephyr OSAL
//! (board::orangepi_zero2w_osal) makes the same calls over that OSAL's logic
//! and holds its frame to the same file.
//!
//! `cargo test -p yakogl-mali-panfrost --test opi_gl -- --nocapture` prints
//! the compile's and the draw's times on this machine and the most the
//! compile held of the heap. OPI_GL_WALK=write rewrites the file: do so in
//! the commit of the change that moves it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use yakogl_mali_panfrost::jm_walk::{walk, Memory};
use yakogl_mali_panfrost::{mock_g31, opi_gl};

/// The system's allocator, its bytes in use counted: what a Zephyr image's
/// heap must hold (capi/src/lib.rs's allocator).
struct Counted;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: the system's allocator, unchanged.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        PEAK.fetch_max(NOW.fetch_add(l.size(), Relaxed) + l.size(), Relaxed);
        // SAFETY: the caller's contract.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        // SAFETY: the caller's contract.
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static HEAP: Counted = Counted;

/// From GL_SCENE_STEP_COMPILE to GL_SCENE_STEP_SETUP: the compile and the
/// link, during which the mock allocates nothing.
extern "C" fn measure(step: u32) {
    static BEFORE: AtomicUsize = AtomicUsize::new(0);
    if step == 2 {
        BEFORE.store(NOW.load(Relaxed), Relaxed);
        PEAK.store(NOW.load(Relaxed), Relaxed);
    } else if step == 4 {
        println!("opi_gl: the compile held {} bytes of the heap at most", PEAK.load(Relaxed) - BEFORE.load(Relaxed));
    }
}

#[test]
fn the_image_s_program_draws_one_frame_with_nothing_refused() {
    mock_g31::install();
    let d = opi_gl::run(measure).expect("a window");
    assert_eq!(d.step, 0, "the step that failed (gl_scene.h)");
    assert_eq!(yakogl::backend::yakogl_gpu_work_lost(), 0);
    assert_eq!(yakogl::backend::yakogl_draws_refused(), 0);
    let (lines, allocated) = mock_g31::with(|m| {
        assert_eq!(m.kicks.len(), 1, "one kick");
        let mut mem = Memory::new();
        for (gpu, bytes, _) in &m.bufs {
            mem.add(*gpu, bytes.to_vec());
        }
        let k = m.kicks[0];
        (walk(&[(k.vertex_tiler, &mem), (k.fragment, &mem)]), m.bufs.iter().map(|b| b.1.len()).sum::<usize>())
    });
    println!("opi_gl: {allocated} bytes of GPU memory, the window's {} among them", opi_gl::BYTES);
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/opi_gl.walk");
    let head = "# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n\
                # The job chains of opi_gl_tri's frame (tests/opi_gl.rs writes and reads this).\n";
    let text = format!("{head}{}\n", lines.join("\n"));
    if std::env::var("OPI_GL_WALK").as_deref() == Ok("write") {
        std::fs::write(path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(path).unwrap();
    for (a, b) in kept.lines().zip(text.lines()) {
        assert_eq!(a, b, "tests/opi_gl.walk against this tree's frame (OPI_GL_WALK=write)");
    }
    assert_eq!(kept.lines().count(), text.lines().count());
    /* no GPU ran it: the window is as it was zeroed, and every point that is
     * not black in the picture is wrong */
    let (wrong, _) = opi_gl::check(&d);
    assert_eq!(wrong, 37);
}

#[test]
fn the_check_accepts_the_picture_and_nothing_near_it() {
    let good = picture();
    let mut out = opi_gl::Drawn { step: 0, window: yakogl::osal::OsalGpuMem::ZERO };
    let mut check = |px: &mut Vec<u8>| {
        out.window.cpu = px.as_mut_ptr().cast();
        opi_gl::check(&out).0
    };
    assert_eq!(check(&mut good.clone()), 0);
    let rows: Vec<&[u8]> = good.chunks(1280 * 4).collect();
    let mut upside_down = rows.iter().rev().flat_map(|r| r.to_vec()).collect();
    assert!(check(&mut upside_down) > 10, "upside down");
    let mut mirrored = rows.iter().flat_map(|r| r.chunks(4).rev().flatten().copied().collect::<Vec<u8>>()).collect();
    assert!(check(&mut mirrored) > 10, "mirrored");
    let mut swapped = good.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    assert!(check(&mut swapped) > 10, "red and blue swapped");
}

/// gl_scene.h's picture, drawn by hand.
fn picture() -> Vec<u8> {
    let mut px = Vec::with_capacity(opi_gl::BYTES);
    const F: [u8; 8] = [0x00, 0x7e, 0x60, 0x60, 0x7c, 0x60, 0x60, 0x00];
    let corner = |u: f32, v: f32| -> [f32; 3] {
        // the triangles bottom left - bottom right - top left, and top right
        let (bl, br, tl, tr) = ([255., 0., 0.], [0., 255., 0.], [0., 0., 255.], [255., 255., 0.]);
        std::array::from_fn(|c: usize| {
            let (bl, br, tl, tr): (f32, f32, f32, f32) = (bl[c], br[c], tl[c], tr[c]);
            if u + v <= 1.0 {
                bl * (1.0 - u - v) + br * u + tl * v
            } else {
                tr * (u + v - 1.0) + tl * (1.0 - u) + br * (1.0 - v)
            }
        })
    };
    for y in 0..720usize {
        for x in 0..1280usize {
            let p: [u8; 3] = if (272..528).contains(&x) && (104..360).contains(&y) {
                if F[(y - 104) / 32] >> (7 - (x - 272) / 32) & 1 == 1 {
                    [255, 128, 0]
                } else {
                    [0; 3]
                }
            } else if (128..1152).contains(&x) && (72..648).contains(&y) {
                let u = (x as f32 - 127.5) / 1024.0;
                let v = 1.0 - (y as f32 - 71.5) / 576.0;
                corner(u, v).map(|c| (c + 0.5) as u8)
            } else {
                [0, 64, 72]
            };
            px.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
    }
    px
}
