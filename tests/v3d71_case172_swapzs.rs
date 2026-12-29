// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test case 172 swapzs on the V3D 7.1 table (Raspberry Pi 5): the frame
//! after `eglSwapBuffers` starts from undefined depth, not from the depth the
//! frame before stored (src/v3d/table71.rs `surface_swapped`).
//!
//! EGL 1.5 3.10.1: "The contents of ancillary buffers are always undefined
//! after calling eglSwapBuffers." gl_test asserts each backend's own
//! answer (driver/tools/pvrlab/gl_test.c `case_swapzs`, header comment of
//! case 172): the V3D drops the window's depth at the swap, so frame 2's
//! green quad at depth 0.5 with `GL_LESS` and no depth clear passes over the
//! whole window. The 4.2 table drops it (src/v3d/backend.rs
//! `v3d_surface_swapped`); the 7.1 table had no `surface_swapped` entry, so
//! frame 2's job loaded frame 1's stored depth (0.25 over the left half) and
//! the left half stayed black on the Pi 5
//! (tools/cts/log/2026-12-24-pi5-gltest-0e958d2a-wide/, check 6).
//!
//! Nothing renders on the host (tests/v3d71_table_cases.rs), so this looks
//! at the jobs: frame 2's job does not load the window's kept depth/stencil
//! image and clears its tile buffer depth to 1.0 (zskeep71's
//! `UNDEFINED_Z_BITS`, the start of an undefined depth). The control is case
//! 173 splitzs's half: a frame split by `glFinish` and no swap still loads
//! the depth its first job stored.
//!
//! The swap is the call `eglSwapBuffers` makes before its flush
//! (src/gl/egl.rs: `backend::surface_swapped` of the window's buffer, then
//! the flush); the rig's context has no EGL surface, so the test makes the
//! two calls itself. The rig and the case helpers are
//! tests/v3d71_table_cases.rs's, included as the module `cases` as
//! tests/v3d71_depth_seed.rs includes it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_case172_swapzs
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

#[path = "v3d71_table_cases.rs"]
mod cases;

use cases::v3d71_table_rig::{all_allocs, kicks, log_lines, Kick, GPU_BASE, GPU_BYTES};
use cases::{gl, refusals, Gl};
use yakogl::backend;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::v3d::table71;

/// gl_test's window, TW x TH (gl_test.c:1088-1089).
const SIZE: i32 = 64;

/// The window's kept 64x64 D24S8 buffer's allocation: 16 KiB and 4 KiB of
/// alignment; the image starts at its first 4 KiB boundary.
const KEPT_64: usize = 64 * 64 * 4 + 4096;

/// `Start Address of Generic Tile List` (code 20) and `Load Tile Buffer
/// General` (code 30, the Address field at bit 64 after the code byte), as
/// tests/v3d71_depth_seed.rs reads them.
const GENERIC_TILE_LIST: u8 = 20;
const LOAD: u8 = 30;
const ADDRESS_AT: usize = 1 + 8;

/// `Tile Rendering Mode Cfg (ZS Clear Values)` at version 71 (v3d_packet.xml:
/// code 121, sub-id 1 in bits 0..4, Z Clear Value a float at bit 16).
const RENDERING_MODE_CFG: u8 = 121;
const ZS_CLEAR_SUB_ID: u8 = 1;

fn generic_tile_list(k: &Kick) -> Vec<u8> {
    let rcl = k.rcl();
    let word = |i: usize| u32::from_le_bytes(rcl[i..i + 4].try_into().unwrap());
    let (start, end) = (0..rcl.len().saturating_sub(8))
        .filter(|&i| rcl[i] == GENERIC_TILE_LIST)
        .map(|i| (word(i + 1), word(i + 5)))
        .find(|&(s, e)| s >= GPU_BASE && s < e && ((e - GPU_BASE) as usize) <= GPU_BYTES && e - s < 4096)
        .expect("the render list names no generic tile list");
    k.at(start, (end - start) as usize).to_vec()
}

fn loads(list: &[u8], address: u32) -> bool {
    (0..list.len().saturating_sub(ADDRESS_AT + 4))
        .any(|i| list[i] == LOAD && list[i + ADDRESS_AT..i + ADDRESS_AT + 4] == address.to_le_bytes())
}

/// The job's Z clear value: the first ZS clear values packet of its render
/// list (the frame's setup, before any tile).
fn z_clear(k: &Kick) -> f32 {
    let rcl = k.rcl();
    let at = (0..rcl.len().saturating_sub(7))
        .find(|&i| rcl[i] == RENDERING_MODE_CFG && rcl[i + 1] & 0xf == ZS_CLEAR_SUB_ID)
        .expect("the render list has no ZS clear values packet");
    f32::from_le_bytes(rcl[at + 3..at + 7].try_into().unwrap())
}

/// The window's kept depth/stencil image.
fn window_depth_image() -> u32 {
    let images: Vec<u32> =
        all_allocs().into_iter().filter(|a| a.1 == KEPT_64 && !a.2).map(|a| a.0.next_multiple_of(4096)).collect();
    assert_eq!(images.len(), 1, "one kept depth/stencil image, the window's: {:x?}", all_allocs());
    images[0]
}

/// The buffer the window draws into (what `eglSwapBuffers` names to
/// `backend::surface_swapped`).
fn window_gpu() -> u64 {
    context::current().expect("a current context").default_surface.gpu
}

/// What ends frame 1 in a run of the case.
#[derive(Clone, Copy, PartialEq)]
enum End {
    /// eglSwapBuffers: `surface_swapped` of the window, then the flush.
    Swap,
    /// glFinish, no swap (case 173 splitzs).
    Finish,
}

/// Case 172's GL calls (gl_test.c `case_swapzs`) with frame 1 ended by
/// `end`: frame 2's job, and the window's kept depth image.
///
/// # Safety
/// A context is current.
unsafe fn run(end: End) -> (Kick, u32) {
    glUseProgram(gl::link_program());
    /* frame 1: red at depth 0.25 (gl_test's covers the left half; what is
     * looked at here is the jobs' depth, not where it was drawn); frame 2:
     * green over the whole window at depth 0.5 (NDC z -0.5 and 0.0) */
    let mut v = cases::solid_quad(1.0, 0.0, 0.0, -0.5);
    v.extend(cases::solid_quad(0.0, 1.0, 0.0, 0.0));
    gl::upload(&v);
    glViewport(0, 0, SIZE, SIZE);
    glEnable(GL_DEPTH_TEST);
    glDepthFunc(GL_LESS);
    glClearColor(0.0, 0.0, 0.0, 1.0);
    glClearDepthf(1.0);

    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    glDrawArrays(GL_TRIANGLES, 0, 6);
    match end {
        End::Swap => {
            backend::surface_swapped(window_gpu());
            glFlush();
        }
        End::Finish => glFinish(),
    }
    assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
    let image = window_depth_image();

    /* frame 2: no depth clear */
    let before = kicks().len();
    glClear(GL_COLOR_BUFFER_BIT);
    glDrawArrays(GL_TRIANGLES, 6, 6);
    glFinish();
    assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
    assert!(refusals().is_empty(), "{:?}", refusals());
    assert_eq!(table71::refused_draws(), 0, "{:?}", log_lines());
    let k = kicks();
    assert_eq!(k.len(), before + 1, "frame 2 is one job: {:?}", log_lines());
    (k[k.len() - 1].clone(), image)
}

/// Frame 2 after a swap: no load of the window's depth, the tile buffer's
/// depth starts at 1.0, so the green quad at 0.5 passes on the left too.
#[test]
fn the_frame_after_a_swap_starts_from_the_undefined_depth() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    let (job, image) = unsafe { run(End::Swap) };
    assert!(
        !loads(&generic_tile_list(&job), image),
        "frame 2's job does not load the depth frame 1 stored at {image:#x} (EGL 1.5 3.10.1: undefined after the swap)"
    );
    assert_eq!(z_clear(&job), 1.0, "frame 2 starts its depth at 1.0, not at frame 1's");
}

/// The control (case 173 splitzs): a frame split by glFinish keeps its
/// depth, so the second job loads what the first stored.
#[test]
fn a_frame_split_by_glfinish_still_loads_its_depth() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    let (job, image) = unsafe { run(End::Finish) };
    assert!(loads(&generic_tile_list(&job), image), "the second job loads the depth the first stored at {image:#x}");
}
