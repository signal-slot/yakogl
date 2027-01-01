// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The tiles in flight of a PowerVR kick (CR_ISP_CTL.pipe_enable) are capped
//! by the shared registers its fragment programs take, as Mesa 26.2.1 caps
//! them (`pvr_arch_calc_fscommon_size_and_tiles_in_flight`,
//! vulkan/pvr_arch_device.c): on the BXS-4-64 `7168 / (2 * count)` tiles at
//! most, the count rounded up to 16, beside the cap of the partition store
//! (6 tiles at one sample, 2 at 4x).
//!
//! - both sides of every step, at 1x and at 4x, and the whole register word
//!   up to 592 shared registers, which is the word of before the cap;
//! - the largest program of the frame counts, whatever is drawn after it, and
//!   the next frame starts anew;
//! - a draw that did not fit the frame and went into the next one caps that
//!   one only;
//! - a frame parked at eglMakeCurrent keeps its own count, and the frame
//!   recorded meanwhile its own, whether the parked frame is taken up again
//!   or submitted for a dependent.
//!
//! The steps are drawn through the back end's own entry point, with fragment
//! programs of a chosen count; the parked frames are drawn through GL. The
//! platform is tests/common/pvr_egl_rig.rs.
//!
//! HOST-ONLY: nothing is rasterised; no board was used.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_shared_cap
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::{c_char, c_void};

use yakogl::backend::{GlesAttrib, GlesDraw, GLES_PRIM_TRIANGLES};
use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::{glFinish, glFlush};
use yakogl::gl::texture::glBindTexture;
use yakogl::gl::types::*;
use yakogl::pvr::backend::{pvr_backend_draw, pvr_backend_flush};
use yakogl::shaderc::{ShcShader, SHC_NO_META, SHC_NO_PSIZE};

/// CR_ISP_CTL of a frame without depth/stencil before the cap, at one sample
/// (six tiles) and at 4x (two).
const ISP_CTL_1X: u32 = 0x8003_5000;
const ISP_CTL_4X: u32 = 0x8003_1000;
/// CR_ISP_CTL.pipe_enable: the tiles in flight less one.
const PIPE_ENABLE: u32 = 0xf << 12;

fn tiles(k: &Kick) -> u32 {
    ((k.k.frag.isp_ctl & PIPE_ENABLE) >> 12) + 1
}

/* ---- draws of a chosen count, through the back end's entry point ----------------- */

const GENERAL: u64 = 0x80_0000_0000;
const USC: u64 = 0xE0_0000_0000;

struct Programs {
    vs: ShcShader,
    fs: ShcShader,
}

fn programs() -> Programs {
    let mut vs = ShcShader::ZERO;
    vs.meta_off = SHC_NO_META;
    vs.vs_psize_off = SHC_NO_PSIZE;
    vs.vs_output_size = 4;
    vs.temps = 2;
    let mut fs = ShcShader::ZERO;
    fs.meta_off = SHC_NO_META;
    fs.num_outputs = 1;
    fs.temps = 3;
    Programs { vs, fs }
}

/// Three vertices into a 64x64 target whose fragment program takes
/// `shared` shared registers, all of them uniforms.
fn counted_draw(p: &Programs, samples: u8, shared: u16) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.target_gpu = GENERAL + 0x2000_0000;
    d.target_w = 64;
    d.target_h = 64;
    d.samples = samples;
    d.do_clear = true;
    d.prim = GLES_PRIM_TRIANGLES;
    d.index_count = 3;
    d.vs = &p.vs;
    d.fs = &p.fs;
    d.vs_usc_gpu = USC + 0x10_0000;
    d.fs_usc_gpu = USC + 0x20_0000;
    d.attribs[0] = GlesAttrib { components: 4, stride: 16, buffer_gpu: GENERAL + 0x1000_0000, ..GlesAttrib::ZERO };
    d.num_attribs = 1;
    d.fs_uniform_gpu = GENERAL + 0x1100_0000;
    d.fs_uniform_dwords = shared;
    d.viewport = [0, 0, 64, 64];
    d.depth_range = [0.0, 1.0];
    d.color_write = true;
    d.color_mask = 0xf;
    d.clear_color_mask = 0xf;
    d.line_width = 1.0;
    d
}

fn record(d: &GlesDraw) {
    // SAFETY: a live draw whose programs and arrays outlive the call.
    assert_eq!(unsafe { pvr_backend_draw(d) }, 0, "{:?}", logs());
}

/// The frame is submitted: the one kick since the last call.
fn submit() -> Kick {
    assert_eq!(pvr_backend_flush(), 0, "{:?}", logs());
    let k = kicks();
    assert_eq!(k.len(), 1, "{k:?}");
    forget();
    k[0].clone()
}

/// One frame of draws with the given counts; only the first clears.
fn frame(p: &Programs, samples: u8, counts: &[u16]) -> Kick {
    for (i, &n) in counts.iter().enumerate() {
        let mut d = counted_draw(p, samples, n);
        d.do_clear = i == 0;
        record(&d);
    }
    let k = submit();
    assert_eq!(k.k.samples.max(1), u32::from(samples));
    assert!(k.draws.ends_with(&vec![3; counts.len()]), "{:?}", k.draws);
    k
}

#[test]
fn the_tiles_in_flight_step_down_with_the_shared_registers() {
    let _r = rig(Setup::TODAY);
    let p = programs();
    /* (the last count before a step, the tiles up to it, the tiles after) */
    for (last, before, after) in [(592, 6, 5), (704, 5, 4), (896, 4, 3), (1184, 3, 2), (1792, 2, 1)] {
        assert_eq!(tiles(&frame(&p, 1, &[last])), before, "{last} registers");
        assert_eq!(tiles(&frame(&p, 1, &[last + 1])), after, "{last} + 1 registers, a unit of 16 more");
        assert_eq!(tiles(&frame(&p, 1, &[last + 16])), after, "{last} + 16 registers");
        /* 4x: the partition store's two tiles, until one is all that fits */
        assert_eq!(tiles(&frame(&p, 4, &[last])), before.min(2), "{last} registers at 4x");
        assert_eq!(tiles(&frame(&p, 4, &[last + 1])), after.min(2), "{last} + 1 registers at 4x");
        assert_eq!(tiles(&frame(&p, 4, &[last + 16])), after.min(2), "{last} + 16 registers at 4x");
    }
    /* never less than one tile: the most an ES 2.0 program reaches, and a
     * count past the store */
    for n in [1860, 4000] {
        assert_eq!((tiles(&frame(&p, 1, &[n])), tiles(&frame(&p, 4, &[n]))), (1, 1), "{n} registers");
    }
}

#[test]
fn up_to_592_registers_the_word_is_the_one_of_before() {
    let _r = rig(Setup::TODAY);
    let p = programs();
    /* 149: glmark2's largest program */
    for n in [0, 1, 16, 149, 256, 591, 592] {
        assert_eq!(frame(&p, 1, &[n]).k.frag.isp_ctl, ISP_CTL_1X, "{n} registers");
        assert_eq!(frame(&p, 4, &[n]).k.frag.isp_ctl, ISP_CTL_4X, "{n} registers at 4x");
    }
    /* and past it only the tiles change */
    assert_eq!(frame(&p, 1, &[1000]).k.frag.isp_ctl & !PIPE_ENABLE, ISP_CTL_1X & !PIPE_ENABLE);
}

#[test]
fn the_frames_largest_program_counts_and_the_next_frame_starts_anew() {
    let _r = rig(Setup::TODAY);
    let p = programs();
    for (samples, free, capped) in [(1, 6, 1), (4, 2, 1)] {
        assert_eq!(tiles(&frame(&p, samples, &[1808, 16])), capped, "a small draw after the large one");
        assert_eq!(tiles(&frame(&p, samples, &[16, 1808, 0])), capped, "between two small ones");
        assert_eq!(tiles(&frame(&p, samples, &[16])), free, "the next frame");
    }
    assert_eq!(tiles(&frame(&p, 1, &[720, 1200, 912])), 2, "the largest of three");
}

/// A draw whose vertex uniforms do not fit what is left of the frame's arena
/// is taken back after its fragment program was counted, and recorded in the
/// next frame: the frame it left is not capped for it.
#[test]
fn a_draw_that_moved_to_the_next_frame_caps_that_one_only() {
    let _r = rig(Setup::TODAY);
    let p = programs();
    let block = vec![0u32; 60_000];
    let mut small = counted_draw(&p, 1, 16);
    small.vs_uniform_dwords = block.len() as u16;
    small.vs_uniform_cpu = block.as_ptr() as *const c_void;
    let mut large = counted_draw(&p, 1, 1808);
    large.do_clear = false;
    large.vs_uniform_dwords = small.vs_uniform_dwords;
    large.vs_uniform_cpu = small.vs_uniform_cpu;
    /* four blocks of 240000 bytes fit the arena of 1 MiB, a fifth does not */
    for i in 0..4 {
        small.do_clear = i == 0;
        record(&small);
    }
    assert!(kicks().is_empty(), "one frame so far");
    record(&large);
    assert_eq!(pvr_backend_flush(), 0);
    let k = kicks();
    assert_eq!(k.len(), 2, "{k:?}");
    assert_eq!((&k[0].draws[..], tiles(&k[0])), (&[3, 3, 3, 3][..], 6), "the frame the draw left");
    assert_eq!((k[1].draws.last(), tiles(&k[1])), (Some(&3), 1), "the frame it is in");
}

/* ---- parked frames, through GL --------------------------------------------------- */

const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
/// 200 vectors: 800 shared registers and the few the compiler adds, which
/// is four tiles (705 to 896).
const FS_LARGE: &str = "precision mediump float;\nuniform vec4 u[200];\n\
    void main() { gl_FragColor = u[0] + u[199]; }\n";
const LARGE_TILES: u32 = 4;

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = std::ffi::CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        s
    }
}

/// A program of many shared registers (shared by the contexts).
fn program_large() -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS_LARGE));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links: {:?}", logs());
        p
    }
}

fn use_program(p: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glUseProgram(p) };
}

/// A page whose first draw uses the large program when `large_page`, parked
/// at the switch to B; B draws a window frame with the other program.
/// Returns what a test needs to go on, with B current and its frame open.
fn page_parked_and_window_open(large_page: bool) -> (Rig, Page, GLuint) {
    let r = rig(Setup::PARKS);
    let pg = page();
    let tex = program_tex();
    let large = program_large();
    r.to_b();
    use_vertices(pg.vbo);
    r.to_a();
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    complete_all();
    forget();
    let (of_page, of_window) = if large_page { (large, pg.flat) } else { (pg.flat, large) };
    use_program(of_page);
    clear();
    draw(3, PAGE);
    r.to_b();
    assert_eq!(parked_counters(), (1, 0, 0), "the page is parked: {:?}", logs());
    use_program(of_window);
    clear();
    draw(15, WINDOW);
    assert!(kicks().is_empty(), "both frames are open");
    (r, pg, tex)
}

/// The tiles in flight of the one kick of `size`, which holds `draws`.
fn tiles_of(size: u32, draws: &[u32]) -> u32 {
    let k = kicks_of(size);
    assert_eq!(k.len(), 1, "{:?}", kicks());
    assert!(k[0].draws.ends_with(draws), "{:?}", k[0].draws);
    tiles(&k[0])
}

#[test]
fn a_parked_frame_taken_up_again_keeps_its_own_count() {
    for (large_page, page_tiles, window_tiles) in [(true, LARGE_TILES, 6), (false, 6, LARGE_TILES)] {
        let (r, pg, _) = page_parked_and_window_open(large_page);
        r.swap_b();
        r.to_a();
        /* the rest of the page is small either way */
        use_program(pg.flat);
        draw(9, PAGE);
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        let (parks, resumes, _) = parked_counters();
        assert_eq!((parks, resumes), (1, 1), "the page was taken up again");
        assert_eq!(tiles_of(PAGE, &[3, 9]), page_tiles, "the page, large: {large_page}");
        assert_eq!(tiles_of(WINDOW, &[15]), window_tiles, "the window, large: {}", !large_page);
    }
}

#[test]
fn a_parked_frame_submitted_for_a_dependent_keeps_its_own_count() {
    for (large_page, page_tiles, window_tiles) in [(true, LARGE_TILES, 6), (false, 6, LARGE_TILES)] {
        let (r, pg, tex) = page_parked_and_window_open(large_page);
        /* B's open frame samples the page: the page goes out around it */
        use_program(tex);
        // SAFETY: a plain GL call.
        unsafe { glBindTexture(GL_TEXTURE_2D, pg.tex) };
        draw(21, WINDOW);
        assert_eq!(parked_counters(), (1, 0, 1), "the page was submitted for B's draw");
        assert_eq!(tiles_of(PAGE, &[3]), page_tiles, "the page, large: {large_page}");
        r.swap_b();
        assert_eq!(tiles_of(WINDOW, &[15, 21]), window_tiles, "the window, large: {}", !large_page);
    }
}
