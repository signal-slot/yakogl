// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glBlitFramebuffer depth and stencil to and from the window (the default
//! framebuffer) over the Mali (Valhall G610) back end, on the host: what a
//! working blit leaves. The window counterpart of tests/es3_blit_ds_mali.rs
//! (renderbuffer blits); the window path itself (`DepthSource::Window`,
//! `PlaneDst::Window`; docs/notes/blit-depth-window.md, "Design") is pinned
//! on a stand-in with all three entries in tests/es3_blit_ds_window.rs.
//!
//! HOST-ONLY: an API verdict of the GL core on the Mali's table and the
//! planes its entries hold; no Mali frame runs and no picture is read
//! (tools/cts/README.md 2b).
//!
//! The Mali's table (`yakogl_backend_mali`, src/mali/backend.rs) has
//! `depth_resolve` and, since mali-ds-write, `ds_write` and
//! `stencil_resolve`. So src/gl/blit.rs copies depth and stencil to and from
//! the window on the CPU, per blit:
//!   - depth or stencil INTO the window from a renderbuffer (or depth from a
//!     depth texture): read through the resolves, written into the window's
//!     plane through `ds_write`, the window's top-down rows mirrored by the
//!     GL core (`PlaneDst::Window`);
//!   - depth or stencil FROM the window into a renderbuffer: the window read
//!     through the resolves, the renderbuffer written through `ds_write`;
//!   - stencil from the window into a D24S8 TEXTURE: the texture's stencil
//!     plane (`texture_plane_id`) written through `ds_write`;
//!   - depth from the window into a depth TEXTURE: the GL core writes the
//!     texels itself (`depth_resolve` alone is enough).
//!
//! Window -> window is GL_INVALID_OPERATION whatever the table (ES 3.0.6
//! 4.3.3: the same buffer read and written). A blit whose mask is only
//! GL_COLOR_BUFFER_BIT raises nothing and writes no plane. Until
//! mali-ds-write the blits through `ds_write` and `stencil_resolve` were
//! `#[ignore]`d twins on a stand-in that kept planes in memory, beside pins
//! of the GL_INVALID_OPERATION refusal; the pins are gone with the refusal.
//!
//! The rig is tests/common/mali_ds_rig.rs: the REAL Mali table over a mock
//! OSAL whose kicks run nothing; each plane is made by a clear and the
//! picture written through the Mali's `ds_write`, and read back through its
//! resolves, in the Mali's row order (the window's memory rows). A depth may
//! be one 24-bit step off (`rig::assert_depth_eq`). The model and helpers
//! (`model_axis`, `model`, `cut_rect`, `mem_row`) are
//! tests/es3_blit_ds_window.rs's. The window is stored top-down unless
//! `GlContext::default_y_up`; each blit runs both.
//!
//! Not in a `report-es2` build: glBlitFramebuffer is GL_INVALID_OPERATION
//! there.
//!
//! Run: `cargo test --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --test
//! es3_blit_ds_window_mali`.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBindRenderbuffer, glBlitFramebuffer, glCheckFramebufferStatus, glDeleteFramebuffers,
    glDeleteRenderbuffers, glFramebufferRenderbuffer, glFramebufferTexture2D, glGenFramebuffers, glGenRenderbuffers,
    glRenderbufferStorage,
};
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::{glDisable, glEnable, glGetError, glPixelStorei, glScissor};
use yakogl::gl::texture::{glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::mali::backend::yakogl_backend_mali;

#[path = "common/mali_ds_rig.rs"]
mod rig;
use rig::{assert_depth_eq, keep_plane, kept_plane};

/// The window's side: `gl_context_create(WIN, WIN)`.
const WIN: u32 = 16;
const D: u32 = backend::DS_PLANE_DEPTH;
const S: u32 = backend::DS_PLANE_STENCIL;

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The test's context on the Mali, with the window stored top-down.
fn context_mali() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: once, before any other GL call; the lock serialises the tests.
    ONCE.call_once(|| unsafe { rig::install(WIN, WIN) });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        glDisable(GL_SCISSOR_TEST);
        while glGetError() != GL_NO_ERROR {}
    }
    window_y_up(false);
    rig::reset();
    g
}

/// Store the window bottom-up (`true`, a pbuffer) or top-down (`false`).
fn window_y_up(up: bool) {
    let c = context::current().expect("a current context");
    assert_eq!((c.target_w, c.target_h), (WIN, WIN));
    c.default_y_up = up;
}

/// The id the back ends keep the window's depth and stencil under
/// (the formula of gl/draw.rs: 0x8000_0000 | (default_surface.gpu >> 12)).
fn window_id() -> u32 {
    let c = context::current().expect("a current context");
    assert!(c.default_surface_valid);
    0x8000_0000 | (c.default_surface.gpu >> 12) as u32
}

/// The memory row of the window's GL row `g` (the mirror is an involution).
fn mem_row(g: u32, y_up: bool) -> u32 {
    if y_up {
        g
    } else {
        WIN - 1 - g
    }
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn blit(s: [i32; 4], d: [i32; 4], mask: GLbitfield, filter: GLenum) {
    // SAFETY: plain GL call.
    unsafe { glBlitFramebuffer(s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], mask, filter) };
}

fn bind(read: GLuint, draw: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
    }
}

/* ---- objects ----------------------------------------------------------- */

/// A `w` x `h` D24S8 renderbuffer at GL_DEPTH_STENCIL_ATTACHMENT of a new
/// framebuffer: (framebuffer, renderbuffer). The window is D24S8, so the
/// formats of 4.3.3 agree.
fn renderbuffer_fbo(w: i32, h: i32) -> (GLuint, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, w, h);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    (fb, rb)
}

/// A `w` x `h` D24S8 texture, depth (x, y) = `f(x, y)`, at
/// GL_DEPTH_STENCIL_ATTACHMENT of a new framebuffer: (framebuffer, texture).
fn texture_fbo(w: u32, h: u32, f: impl Fn(u32, u32) -> f32) -> (GLuint, GLuint) {
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: room for one name each; no pixels (the texels are written below).
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH24_STENCIL8 as GLint,
            w as i32,
            h as i32,
            0,
            GL_DEPTH_STENCIL,
            GL_UNSIGNED_INT_24_8,
            core::ptr::null(),
        );
        assert_eq!(err(), GL_NO_ERROR);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    for y in 0..h {
        for x in 0..w {
            // SAFETY: inside the texture's host allocation (texel_ptr checks).
            unsafe { texel_ptr(tex, x, y).write(f(x, y)) };
        }
    }
    (fb, tex)
}

/// The R32F texel (x, y) of level 0 of depth texture `tex`, as stored.
fn texel_ptr(tex: GLuint, x: u32, y: u32) -> *mut f32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, tex).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    assert!(x < t.width && y < t.height);
    let off = t.level_off[0] as usize + (y as usize * t.level_pitch_at(0) as usize + x as usize) * 4;
    assert!(off + 4 <= t.mem.size);
    (t.mem.cpu as *mut u8).wrapping_add(off) as *mut f32
}

fn picture(tex: GLuint, w: u32, h: u32) -> Vec<f32> {
    // SAFETY: inside the texture's host allocation (texel_ptr checks).
    (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| unsafe { texel_ptr(tex, x, y).read() }).collect()
}

/// The id the back ends keep renderbuffer `rb`'s depth and stencil under.
fn renderbuffer_ds_id(rb: GLuint) -> u32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
}

fn release(fbs: &[GLuint], texs: &[GLuint], rbs: &[GLuint]) {
    // SAFETY: names these tests made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(fbs.len() as i32, fbs.as_ptr());
        glDeleteTextures(texs.len() as i32, texs.as_ptr());
        glDeleteRenderbuffers(rbs.len() as i32, rbs.as_ptr());
    }
}

/* ---- the model ----------------------------------------------------------- */

/// The source texel destination pixel `o` takes on one axis, or None when
/// its sample point is outside the source cut to `[0, n)`.
fn model_axis(o: i64, s0: i64, s1: i64, d0: i64, d1: i64, n: i64) -> Option<i64> {
    let p = s0 as f64 + (o as f64 + 0.5 - d0 as f64) * (s1 - s0) as f64 / (d1 - d0) as f64;
    let (lo, hi) = (s0.min(s1).max(0), s0.max(s1).min(n));
    let t = p.floor() as i64;
    (p >= lo as f64 && p < hi as f64).then_some(t)
}

/// The destination (GL row order, `dw` x `dh`) after the blit `s` -> `d` of
/// the `sw` x `sh` source `src` (GL row order) into a destination that held
/// `keep`, with the scissor box `scissor` (None: off). Values are f32
/// (stencil bytes ride in them exactly).
fn model(
    src: &dyn Fn(u32, u32) -> f32,
    (sw, sh): (u32, u32),
    keep: &dyn Fn(u32, u32) -> f32,
    (dw, dh): (u32, u32),
    s: [i32; 4],
    d: [i32; 4],
    scissor: Option<[i32; 4]>,
) -> Vec<f32> {
    let mut out = Vec::new();
    for y in 0..dh {
        for x in 0..dw {
            let (xi, yi) = (x as i64, y as i64);
            let in_dst = xi >= d[0].min(d[2]) as i64
                && xi < d[0].max(d[2]) as i64
                && yi >= d[1].min(d[3]) as i64
                && yi < d[1].max(d[3]) as i64;
            let in_scissor = scissor.is_none_or(|[sx, sy, w, h]| {
                xi >= sx as i64 && xi < (sx + w) as i64 && yi >= sy as i64 && yi < (sy + h) as i64
            });
            let from = (in_dst && in_scissor)
                .then(|| {
                    let tx = model_axis(xi, s[0] as i64, s[2] as i64, d[0] as i64, d[2] as i64, sw as i64)?;
                    let ty = model_axis(yi, s[1] as i64, s[3] as i64, d[1] as i64, d[3] as i64, sh as i64)?;
                    Some((tx as u32, ty as u32))
                })
                .flatten();
            out.push(match from {
                Some((tx, ty)) => src(tx, ty),
                None => keep(x, y),
            });
        }
    }
    out
}

/// The destination rectangle (x, y, w, h) in GL rows, cut to a `dw` x `dh`
/// image and the scissor box.
fn cut_rect(d: [i32; 4], scissor: Option<[i32; 4]>, (dw, dh): (i32, i32)) -> (u32, u32, u32, u32) {
    let (mut x0, mut x1) = (d[0].min(d[2]).max(0), d[0].max(d[2]).min(dw));
    let (mut y0, mut y1) = (d[1].min(d[3]).max(0), d[1].max(d[3]).min(dh));
    if let Some([sx, sy, w, h]) = scissor {
        (x0, x1, y0, y1) = (x0.max(sx), x1.min(sx + w), y0.max(sy), y1.min(sy + h));
    }
    (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)
}

/// Depth of the sources and of what the destinations held: distinct
/// everywhere, exact in f32.
fn src_depth(x: u32, y: u32) -> f32 {
    (y * 32 + x) as f32 / 1024.0
}
fn dst_depth(x: u32, y: u32) -> f32 {
    0.75 + (y * 16 + x) as f32 / 4096.0
}
/// The window's depth as the plane holds it at memory (x, r).
fn win_depth(x: u32, r: u32) -> f32 {
    (r * 16 + x + 1) as f32 / 512.0
}
/// Stencil values: a byte, never 0, different on every pixel of a side.
fn src_stencil(x: u32, y: u32) -> f32 {
    (10 + y * 8 + x) as f32
}
/// The destination's stencil is a byte in the Mali's D24S8 words: 1..=255,
/// wrapping past 255 (one pair of the 256 pixels of a `WIN` side repeats).
fn dst_stencil(x: u32, y: u32) -> f32 {
    (1 + (99 + y * 16 + x) % 255) as f32
}
fn win_stencil(x: u32, r: u32) -> f32 {
    (1 + (r * 16 + x) % 250) as f32
}

fn bits(f: impl Fn(u32, u32) -> f32) -> impl Fn(u32, u32) -> u32 {
    move |x, y| f(x, y).to_bits()
}
fn byte(f: impl Fn(u32, u32) -> f32) -> impl Fn(u32, u32) -> u32 {
    move |x, y| f(x, y) as u32
}
fn floats(v: Vec<u32>) -> Vec<f32> {
    v.into_iter().map(f32::from_bits).collect()
}
fn bytes(v: Vec<u32>) -> Vec<f32> {
    v.into_iter().map(|b| b as f32).collect()
}

/// The window's memory plane (as `f` of (x, memory row)) in GL row order.
fn gl_order(f: impl Fn(u32, u32) -> f32, y_up: bool) -> impl Fn(u32, u32) -> f32 {
    move |x, g| f(x, mem_row(g, y_up))
}

/// A GL-ordered picture (`WIN` x `WIN`) as the memory-ordered plane.
fn to_memory(pic: &[f32], y_up: bool) -> Vec<f32> {
    (0..WIN)
        .flat_map(|r| (0..WIN).map(move |x| (x, r)))
        .map(|(x, r)| pic[(mem_row(r, y_up) * WIN + x) as usize])
        .collect()
}

/// One blit: the source rectangle, the destination rectangle, the scissor.
type WindowCase = ([i32; 4], [i32; 4], Option<[i32; 4]>);

/// The blits of the window: whole, scaled and flipped past the edge, and cut
/// by the scissor. Every sample point of the destination rectangle (cut to the
/// window) is inside the source (a `sw` x `sh` image).
fn window_cases(sw: i32, sh: i32) -> Vec<WindowCase> {
    vec![
        ([0, 0, sw, sh], [0, 0, WIN as i32, WIN as i32], None),
        ([0, 0, sw, sh], [20, 14, 4, 6], None),
        ([sw, 0, 0, sh], [0, 0, WIN as i32, WIN as i32], Some([3, 5, 6, 4])),
        ([1, 2, sw - 1, sh - 2], [2, 3, 10, 11], None),
    ]
}

/// A `WIN` x `WIN` picture of `f`.
fn filled(f: &dyn Fn(u32, u32) -> f32) -> Vec<f32> {
    (0..WIN).flat_map(|y| (0..WIN).map(move |x| (x, y))).map(|(x, y)| f(x, y)).collect()
}

/// `blit` with the scissor box of `scissor` (None: off), restored after.
fn blit_scissored(s: [i32; 4], d: [i32; 4], mask: GLbitfield, scissor: Option<[i32; 4]>) {
    if let Some([x, y, w, h]) = scissor {
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SCISSOR_TEST);
            glScissor(x, y, w, h);
        }
    }
    blit(s, d, mask, GL_NEAREST);
    // SAFETY: plain GL call.
    unsafe { glDisable(GL_SCISSOR_TEST) };
}

/// The window's two planes as seeded (memory order).
fn seed_window(wid: u32) {
    keep_plane(0, wid, D, WIN, WIN, bits(win_depth));
    keep_plane(0, wid, S, WIN, WIN, byte(win_stencil));
}

/// The depth plane `id` holds, against `want`, to one 24-bit step.
#[track_caller]
fn assert_plane_depth(id: u32, want: &[f32], what: &str) {
    assert_depth_eq(&floats(kept_plane(id, D)), want, what);
}

/// The table the blits go through: the Mali's has all three plane entries
/// (`ds_write` and `stencil_resolve` since mali-ds-write).
#[test]
fn the_mali_table_has_both_entries() {
    assert!(yakogl_backend_mali.depth_resolve.is_some());
    assert!(yakogl_backend_mali.ds_write.is_some(), "the Mali's ds_write (mali_ds_write)");
    assert!(yakogl_backend_mali.stencil_resolve.is_some(), "the Mali's stencil_resolve (mali_stencil_resolve)");
}

/* ---- (a) what no table changes ------------------------------------------- */

/// The window to the window is GL_INVALID_OPERATION (4.3.3, the same buffer)
/// for each of depth and stencil, nothing read or written.
#[test]
fn the_window_to_the_window_is_an_error() {
    let _g = context_mali();
    seed_window(window_id());
    for y_up in [false, true] {
        window_y_up(y_up);
        for mask in [GL_DEPTH_BUFFER_BIT, GL_STENCIL_BUFFER_BIT, GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT] {
            bind(0, 0);
            blit([0, 0, 8, 8], [8, 8, 16, 16], mask, GL_NEAREST);
            assert_eq!(err(), GL_INVALID_OPERATION, "y_up {y_up}, mask {mask:#x}");
            assert_eq!(err(), GL_NO_ERROR, "y_up {y_up}, mask {mask:#x}: exactly one error");
        }
    }
    assert!(rig::writes().is_empty(), "nothing written");
    assert_plane_depth(window_id(), &filled(&win_depth), "the window");
}

/// A colour-only blit into the window raises no error and writes no plane.
#[test]
fn a_colour_only_blit_into_the_window_is_no_error() {
    let _g = context_mali();
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 8, 8);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    seed_window(window_id());
    for y_up in [false, true] {
        window_y_up(y_up);
        bind(fb, 0);
        blit([0, 0, 8, 8], [0, 0, 16, 16], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(err(), GL_NO_ERROR, "y_up {y_up}");
    }
    assert!(rig::writes().is_empty(), "no plane written");
    assert_plane_depth(window_id(), &filled(&win_depth), "the window");
    release(&[fb], &[], &[rb]);
}

/* ---- (b) what a working blit leaves -------------------------------------- */

/// Depth from the window into a depth renderbuffer, the window top-down and
/// y-up: the destination takes the model's values of the window in GL row
/// order; one ds_write per blit carries the cut rectangle; the window is read,
/// not written.
#[test]
fn depth_from_the_window_into_a_renderbuffer() {
    let _g = context_mali();
    let (dfb, drb) = renderbuffer_fbo(WIN as i32, WIN as i32);
    let (wid, did) = (window_id(), renderbuffer_ds_id(drb));
    for y_up in [false, true] {
        window_y_up(y_up);
        let win = gl_order(win_depth, y_up);
        for (s, d, scissor) in window_cases(WIN as i32, WIN as i32) {
            keep_plane(0, wid, D, WIN, WIN, bits(win_depth));
            keep_plane(dfb, did, D, WIN, WIN, bits(dst_depth));
            rig::reset();
            bind(0, dfb);
            blit_scissored(s, d, GL_DEPTH_BUFFER_BIT, scissor);
            let what = format!("y_up {y_up}: {s:?} -> {d:?} scissor {scissor:?}");
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            let want = model(&win, (WIN, WIN), &dst_depth, (WIN, WIN), s, d, scissor);
            assert_plane_depth(did, &want, &what);
            let (x, y, w, h) = cut_rect(d, scissor, (WIN as i32, WIN as i32));
            assert_eq!(rig::writes(), [(did, D, x, y, w, h, WIN)], "{what}");
            assert_plane_depth(wid, &filled(&win_depth), &format!("{what}: the window is read, not written"));
        }
    }
    release(&[dfb], &[], &[drb]);
}

/// Depth from the window into a depth texture, which the GL core holds
/// itself (`depth_resolve` alone is enough, through the GL core's window
/// path, gl-ds-window). The window is read whole under its id, once per
/// blit, mirrored by the core.
#[test]
fn depth_from_the_window_into_a_texture() {
    let _g = context_mali();
    let (dfb, tex) = texture_fbo(WIN, WIN, dst_depth);
    let wid = window_id();
    for y_up in [false, true] {
        window_y_up(y_up);
        let win = gl_order(win_depth, y_up);
        for (s, d, scissor) in window_cases(WIN as i32, WIN as i32) {
            keep_plane(0, wid, D, WIN, WIN, bits(win_depth));
            rig::reset();
            for y in 0..WIN {
                for x in 0..WIN {
                    // SAFETY: inside the texture (texel_ptr checks).
                    unsafe { texel_ptr(tex, x, y).write(dst_depth(x, y)) };
                }
            }
            bind(0, dfb);
            blit_scissored(s, d, GL_DEPTH_BUFFER_BIT, scissor);
            let what = format!("y_up {y_up}: {s:?} -> {d:?} scissor {scissor:?}");
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            assert_eq!(rig::resolves(), [(wid, WIN, WIN, WIN)], "{what}: one read");
            /* the window's depth went through the D24S8 words */
            let want = model(&win, (WIN, WIN), &dst_depth, (WIN, WIN), s, d, scissor);
            assert_depth_eq(&picture(tex, WIN, WIN), &want, &what);
        }
    }
    release(&[dfb], &[tex], &[]);
}

/// Stencil from the window into a D24S8 texture: the texture's stencil
/// plane (`texture_plane_id`; the GL core clears it first, no frame having
/// drawn it) takes the model's values of the window in GL row order through
/// one ds_write; the texture's depth texels are not touched.
#[test]
fn stencil_from_the_window_into_a_texture() {
    let _g = context_mali();
    let (tfb, tex) = texture_fbo(WIN, WIN, dst_depth);
    let wid = window_id();
    for y_up in [false, true] {
        window_y_up(y_up);
        seed_window(wid);
        rig::reset();
        bind(0, tfb);
        blit([0, 0, 16, 16], [0, 0, 16, 16], GL_STENCIL_BUFFER_BIT, GL_NEAREST);
        assert_eq!(err(), GL_NO_ERROR, "y_up {y_up}");
        let writes = rig::writes();
        assert_eq!(writes.len(), 1, "y_up {y_up}: one ds_write: {writes:?}");
        let (tid, plane, x, y, w, h, pitch) = writes[0];
        assert_eq!((plane, x, y, w, h, pitch), (S, 0, 0, WIN, WIN, WIN), "y_up {y_up}: the whole texture");
        let want = model(
            &gl_order(win_stencil, y_up),
            (WIN, WIN),
            &|_, _| 0.0,
            (WIN, WIN),
            [0, 0, 16, 16],
            [0, 0, 16, 16],
            None,
        );
        assert_eq!(bytes(rig::kept_plane_of(tid, S, WIN, WIN)), want, "y_up {y_up}: the texture's stencil");
        assert_eq!(picture(tex, WIN, WIN), filled(&dst_depth), "y_up {y_up}: the texture's depth is as it was");
    }
    release(&[tfb], &[tex], &[]);
}

/// What the source of a blit into the window is.
#[derive(Clone, Copy, Debug)]
enum Source {
    Renderbuffer,
    Texture,
}

/// Depth into the window from an 8x8 source, for each `window_cases` blit,
/// top-down and y-up: every pixel takes the model's value (GL row order,
/// mapped to memory rows) and the one ds_write is the cut rectangle at the
/// memory rows `WIN - (y + h) .. WIN - y` (top-down) or `y .. y + h` (y-up).
fn check_depth_into_window(source: Source) {
    let _g = context_mali();
    let wid = window_id();
    let (sfb, srb, tex) = match source {
        Source::Renderbuffer => {
            let (fb, rb) = renderbuffer_fbo(8, 8);
            (fb, rb, 0)
        }
        Source::Texture => {
            let (fb, tex) = texture_fbo(8, 8, src_depth);
            (fb, 0, tex)
        }
    };
    for y_up in [false, true] {
        window_y_up(y_up);
        let keep = gl_order(win_depth, y_up);
        for (s, d, scissor) in window_cases(8, 8) {
            keep_plane(0, wid, D, WIN, WIN, bits(win_depth));
            if srb != 0 {
                keep_plane(sfb, renderbuffer_ds_id(srb), D, 8, 8, bits(src_depth));
            }
            rig::reset();
            bind(sfb, 0);
            blit_scissored(s, d, GL_DEPTH_BUFFER_BIT, scissor);
            let what = format!("{source:?}, y_up {y_up}: {s:?} -> {d:?} scissor {scissor:?}");
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            let gl_pic = model(&src_depth, (8, 8), &keep, (WIN, WIN), s, d, scissor);
            assert_plane_depth(wid, &to_memory(&gl_pic, y_up), &format!("{what}: the window plane, memory order"));
            let (x, y, w, h) = cut_rect(d, scissor, (WIN as i32, WIN as i32));
            let row = if y_up { y } else { WIN - (y + h) };
            assert_eq!(rig::writes(), [(wid, D, x, row, w, h, WIN)], "{what}: the ds_write");
        }
    }
    let rbs = if srb != 0 { vec![srb] } else { vec![] };
    release(&[sfb], &[tex], &rbs);
}

#[test]
fn depth_from_a_renderbuffer_into_the_window() {
    check_depth_into_window(Source::Renderbuffer);
}

#[test]
fn depth_from_a_texture_into_the_window() {
    check_depth_into_window(Source::Texture);
}

/// Stencil from the window into a D24S8 renderbuffer (`stencil_resolve`, then
/// `ds_write` of the renderbuffer): the stencil plane takes the model's values
/// of the window in GL row order; the depth plane is not touched.
#[test]
fn stencil_from_the_window() {
    let _g = context_mali();
    let (dfb, drb) = renderbuffer_fbo(WIN as i32, WIN as i32);
    let (wid, did) = (window_id(), renderbuffer_ds_id(drb));
    for y_up in [false, true] {
        window_y_up(y_up);
        let win = gl_order(win_stencil, y_up);
        for (s, d, scissor) in window_cases(WIN as i32, WIN as i32) {
            keep_plane(0, wid, S, WIN, WIN, byte(win_stencil));
            keep_plane(dfb, did, S, WIN, WIN, byte(dst_stencil));
            keep_plane(dfb, did, D, WIN, WIN, bits(dst_depth));
            rig::reset();
            bind(0, dfb);
            blit_scissored(s, d, GL_STENCIL_BUFFER_BIT, scissor);
            let what = format!("y_up {y_up}: {s:?} -> {d:?} scissor {scissor:?}");
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            let want = model(&win, (WIN, WIN), &dst_stencil, (WIN, WIN), s, d, scissor);
            assert_eq!(bytes(kept_plane(did, S)), want, "{what}");
            let (x, y, w, h) = cut_rect(d, scissor, (WIN as i32, WIN as i32));
            assert_eq!(rig::writes(), [(did, S, x, y, w, h, WIN)], "{what}");
            assert_plane_depth(did, &filled(&dst_depth), &format!("{what}: depth untouched"));
        }
    }
    release(&[dfb], &[], &[drb]);
}

/// Stencil from an 8x8 D24S8 renderbuffer into the window: the cut rectangle
/// written at its memory rows; the window's depth plane stays.
#[test]
fn stencil_into_the_window() {
    let _g = context_mali();
    let (sfb, srb) = renderbuffer_fbo(8, 8);
    let (wid, sid) = (window_id(), renderbuffer_ds_id(srb));
    for y_up in [false, true] {
        window_y_up(y_up);
        let keep = gl_order(win_stencil, y_up);
        for (s, d, scissor) in window_cases(8, 8) {
            seed_window(wid);
            keep_plane(sfb, sid, S, 8, 8, byte(src_stencil));
            rig::reset();
            bind(sfb, 0);
            blit_scissored(s, d, GL_STENCIL_BUFFER_BIT, scissor);
            let what = format!("y_up {y_up}: {s:?} -> {d:?} scissor {scissor:?}");
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            let gl_pic = model(&src_stencil, (8, 8), &keep, (WIN, WIN), s, d, scissor);
            assert_eq!(bytes(kept_plane(wid, S)), to_memory(&gl_pic, y_up), "{what}");
            let (x, y, w, h) = cut_rect(d, scissor, (WIN as i32, WIN as i32));
            let row = if y_up { y } else { WIN - (y + h) };
            assert_eq!(rig::writes(), [(wid, S, x, row, w, h, WIN)], "{what}");
            assert_plane_depth(wid, &filled(&win_depth), &format!("{what}: depth untouched"));
        }
    }
    release(&[sfb], &[], &[srb]);
}

/// Depth and stencil in one call into the window: both planes, each with its
/// own ds_write at the same memory rows.
#[test]
fn depth_and_stencil_into_the_window_together() {
    let _g = context_mali();
    let (sfb, srb) = renderbuffer_fbo(8, 8);
    let (wid, sid) = (window_id(), renderbuffer_ds_id(srb));
    let (s, d) = ([0, 0, 8, 8], [2, 3, 10, 11]);
    for y_up in [false, true] {
        window_y_up(y_up);
        seed_window(wid);
        keep_plane(sfb, sid, D, 8, 8, bits(src_depth));
        keep_plane(sfb, sid, S, 8, 8, byte(src_stencil));
        rig::reset();
        bind(sfb, 0);
        blit(s, d, GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT, GL_NEAREST);
        assert_eq!(err(), GL_NO_ERROR, "y_up {y_up}");
        let depth = model(&src_depth, (8, 8), &gl_order(win_depth, y_up), (WIN, WIN), s, d, None);
        let stencil = model(&src_stencil, (8, 8), &gl_order(win_stencil, y_up), (WIN, WIN), s, d, None);
        assert_plane_depth(wid, &to_memory(&depth, y_up), &format!("y_up {y_up}: depth"));
        assert_eq!(bytes(kept_plane(wid, S)), to_memory(&stencil, y_up), "y_up {y_up}: stencil");
        let (x, y, w, h) = cut_rect(d, None, (WIN as i32, WIN as i32));
        let row = if y_up { y } else { WIN - (y + h) };
        let mut writes = rig::writes();
        writes.sort();
        assert_eq!(writes, [(wid, D, x, row, w, h, WIN), (wid, S, x, row, w, h, WIN)], "y_up {y_up}");
    }
    release(&[sfb], &[], &[srb]);
}
