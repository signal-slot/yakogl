// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glBlitFramebuffer between depth/stencil renderbuffers through the GL API
//! over the Mali (Valhall G610) back end, on the host: the 16
//! `fbo.blit.depth_stencil` shapes of dEQP-GLES3, each checked at what a
//! working blit leaves.
//!
//! HOST-ONLY: an API verdict of the GL core on the Mali's table and the
//! planes its entries hold; no Mali frame runs and no picture is read
//! (tools/cts/README.md 2b).
//!
//! The Mali's table (`yakogl_backend_mali`, src/mali/backend.rs) has
//! `depth_resolve` (`mali_depth_resolve`, docs/notes/mali-depth-only.md) and,
//! since mali-ds-write, `ds_write` (`mali_ds_write`) and `stencil_resolve`
//! (`mali_stencil_resolve`). So src/gl/blit.rs copies every shape on the
//! CPU: it reads the source plane through the resolves and writes the
//! destination's rectangle through `ds_write`. The destinations here were
//! cleared, so the probe finds their planes Cleared, and the write first
//! makes a buffer of their own filled with the clear. Until mali-ds-write
//! each shape's `reads_back_the_source` was `#[ignore]`d beside an
//! `is_refused_today` pin of the GL_INVALID_OPERATION refusal
//! (REFUSED_DEPTH_DST / REFUSED_STENCIL); the pins are gone with the
//! refusal. tests/es3_blit_ds_v3d.rs has the same 16 shapes over the V3D.
//!
//! The rig is tests/common/mali_ds_rig.rs: the REAL Mali table over a mock
//! OSAL whose kicks run nothing. A source's depth is a clear and then the
//! source picture written through the Mali's `ds_write`; its stencil and
//! the destination's planes are clears. Everything is read back through
//! the Mali's own resolves; a depth may be one 24-bit step off (the D24S8
//! words).
//!
//! The renderbuffer formats and framebuffer completeness are the GL core's:
//! every shape is complete here, so none is pinned as rejected.
//!
//! Not in a `report-es2` build: glBlitFramebuffer is GL_INVALID_OPERATION
//! there.
//!
//! Run: `cargo test --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --test es3_blit_ds_mali`.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{DS_PLANE_DEPTH, DS_PLANE_STENCIL};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::mali::backend::yakogl_backend_mali;

#[path = "common/mali_ds_rig.rs"]
mod rig;

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context_mali() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: once, before any other GL call; the lock serialises the tests.
    ONCE.call_once(|| unsafe { rig::install(16, 16) });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        while glGetError() != GL_NO_ERROR {}
    }
    rig::reset();
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/// The destination's depth and stencil clears, and the source's stencil.
const DST_DEPTH: f32 = 0.75;
const DST_STENCIL: u8 = 0x11;
const SRC_STENCIL: u8 = 0x3c;

/// The source depth at (x, y): differs per texel.
fn src_depth(x: u32, y: u32) -> f32 {
    (x * 7 + y * 13 + 5) as f32 / 1024.0
}

/// One `fbo.blit.depth_stencil.*` case: the renderbuffer format on both
/// sides, where it attaches, the blit mask, and whether the destination is
/// another size than the source (the `_scale` cases).
#[derive(Clone, Copy)]
struct Shape {
    format: GLenum,
    point: GLenum,
    mask: GLbitfield,
    scale: bool,
}

impl Shape {
    fn has_depth(&self) -> bool {
        self.format != GL_STENCIL_INDEX8
    }
    fn has_stencil(&self) -> bool {
        matches!(self.format, GL_DEPTH24_STENCIL8 | GL_DEPTH32F_STENCIL8 | GL_STENCIL_INDEX8)
    }
    /// 32x32 -> 20x40 when scaled (a non-integer factor in each axis).
    fn sizes(&self) -> ((i32, i32), (i32, i32)) {
        ((32, 32), if self.scale { (20, 40) } else { (32, 32) })
    }
}

const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;

/// A `w` x `h` renderbuffer of `format` at `point` of a new framebuffer,
/// checked complete and bound: (framebuffer, renderbuffer).
fn ds_fbo(format: GLenum, point: GLenum, w: i32, h: i32) -> (GLuint, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, format, w, h);
        assert_eq!(glGetError(), GL_NO_ERROR, "storage 0x{format:x}");
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "0x{format:x}");
    }
    (fb, rb)
}

/// The id the back end keeps renderbuffer `rb`'s depth and stencil under.
fn ds_id(rb: GLuint) -> u32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
}

/// The depth plane of `rb` through the Mali's `depth_resolve`.
fn read_depth(rb: GLuint, w: i32, h: i32) -> Vec<f32> {
    rig::kept_plane_of(ds_id(rb), DS_PLANE_DEPTH, w as u32, h as u32).into_iter().map(f32::from_bits).collect()
}

/// The stencil plane of `rb` through the Mali's `stencil_resolve`.
fn read_stencil(rb: GLuint, w: i32, h: i32) -> Vec<u8> {
    rig::kept_plane_of(ds_id(rb), DS_PLANE_STENCIL, w as u32, h as u32).into_iter().map(|b| b as u8).collect()
}

struct Pair {
    src_fb: GLuint,
    src_rb: GLuint,
    dst_fb: GLuint,
    dst_rb: GLuint,
}

/// The source (depth `src_depth` where the format has depth, stencil
/// `SRC_STENCIL` where it has stencil) and the destination (`DST_DEPTH`,
/// `DST_STENCIL`), each plane made in the Mali by a clear and the picture
/// written through its `ds_write` ([`rig::keep_plane`]), bound as read and
/// draw framebuffers of the blit.
fn pair(s: &Shape) -> Pair {
    let ((sw, sh), (dw, dh)) = s.sizes();
    let (src_fb, src_rb) = ds_fbo(s.format, s.point, sw, sh);
    let (dst_fb, dst_rb) = ds_fbo(s.format, s.point, dw, dh);
    let ((sw, sh), (dw, dh)) = ((sw as u32, sh as u32), (dw as u32, dh as u32));
    let (sid, did) = (ds_id(src_rb), ds_id(dst_rb));
    if s.has_depth() {
        rig::keep_plane(src_fb, sid, DS_PLANE_DEPTH, sw, sh, |x, y| src_depth(x, y).to_bits());
        rig::keep_plane(dst_fb, did, DS_PLANE_DEPTH, dw, dh, |_, _| DST_DEPTH.to_bits());
    }
    if s.has_stencil() {
        rig::keep_plane(src_fb, sid, DS_PLANE_STENCIL, sw, sh, |_, _| u32::from(SRC_STENCIL));
        rig::keep_plane(dst_fb, did, DS_PLANE_STENCIL, dw, dh, |_, _| u32::from(DST_STENCIL));
    }
    rig::reset();
    // SAFETY: plain GL calls on live names.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src_fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst_fb);
    }
    Pair { src_fb, src_rb, dst_fb, dst_rb }
}

fn blit(s: &Shape) -> GLenum {
    let ((sw, sh), (dw, dh)) = s.sizes();
    // SAFETY: plain GL calls.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, sw, sh, 0, 0, dw, dh, s.mask, GL_NEAREST);
    }
    err()
}

fn release(p: &Pair) {
    // SAFETY: names the test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(2, [p.src_fb, p.dst_fb].as_ptr());
        glDeleteRenderbuffers(2, [p.src_rb, p.dst_rb].as_ptr());
    }
}

/// The source pixel nearest-filtering gives destination pixel `o` of `d`
/// over `s` (ES 3.0.6 4.3.3, the whole source onto the whole destination).
fn src_of(o: i32, s: i32, d: i32) -> i32 {
    (((o as f64 + 0.5) * s as f64 / d as f64).floor() as i32).min(s - 1)
}

/// What a blit that works leaves: no error; every destination pixel takes
/// the nearest source pixel in each plane the mask names; a plane it does not
/// name keeps its clear.
fn check_readback(s: Shape) {
    let _g = context_mali();
    let p = pair(&s);
    let ((sw, sh), (dw, dh)) = s.sizes();
    assert_eq!(blit(&s), GL_NO_ERROR);
    if s.has_depth() {
        let got = read_depth(p.dst_rb, dw, dh);
        for y in 0..dh {
            for x in 0..dw {
                let want = if s.mask & DEPTH != 0 {
                    src_depth(src_of(x, sw, dw) as u32, src_of(y, sh, dh) as u32)
                } else {
                    DST_DEPTH
                };
                let g = got[(y * dw + x) as usize];
                assert!((g - want).abs() <= 1.0 / 16_777_215.0, "depth ({x},{y}): {g} want {want}");
            }
        }
    }
    if s.has_stencil() {
        let want = if s.mask & STENCIL != 0 { SRC_STENCIL } else { DST_STENCIL };
        assert!(read_stencil(p.dst_rb, dw, dh).iter().all(|&b| b == want), "the stencil plane is 0x{want:x}");
    }
    /* the GL core wrote each plane the mask names once, through ds_write */
    let planes = [(DEPTH, s.has_depth(), DS_PLANE_DEPTH), (STENCIL, s.has_stencil(), DS_PLANE_STENCIL)];
    let want: Vec<u32> = planes.iter().filter(|(bit, has, _)| s.mask & bit != 0 && *has).map(|p| p.2).collect();
    let mut got: Vec<u32> = rig::writes().iter().map(|w| w.1).collect();
    got.sort();
    assert_eq!(got, want, "one ds_write a plane the mask names");
    assert!(rig::writes().iter().all(|w| w.0 == ds_id(p.dst_rb)), "into the destination");
    release(&p);
}

/// The table the blits go through: the Mali's has all three plane entries
/// (`ds_write` and `stencil_resolve` since mali-ds-write).
#[test]
fn the_mali_table_has_both_entries() {
    assert!(yakogl_backend_mali.depth_resolve.is_some());
    assert!(yakogl_backend_mali.ds_write.is_some(), "the Mali's ds_write (mali_ds_write)");
    assert!(yakogl_backend_mali.stencil_resolve.is_some(), "the Mali's stencil_resolve (mali_stencil_resolve)");
}

macro_rules! shapes {
    ($($name:ident: $format:expr, $point:expr, $mask:expr, $scale:expr;)*) => {$(
        mod $name {
            use super::*;
            const S: Shape = Shape { format: $format, point: $point, mask: $mask, scale: $scale };
            #[test]
            fn reads_back_the_source() {
                check_readback(S);
            }
        }
    )*};
}

const D: GLenum = GL_DEPTH_ATTACHMENT;
const DS: GLenum = GL_DEPTH_STENCIL_ATTACHMENT;
const DS_MASK: GLbitfield = DEPTH | STENCIL;

shapes! {
    depth_component16_basic: GL_DEPTH_COMPONENT16, D, DEPTH, false;
    depth_component16_scale: GL_DEPTH_COMPONENT16, D, DEPTH, true;
    depth_component24_basic: GL_DEPTH_COMPONENT24, D, DEPTH, false;
    depth_component24_scale: GL_DEPTH_COMPONENT24, D, DEPTH, true;
    depth_component32f_basic: GL_DEPTH_COMPONENT32F, D, DEPTH, false;
    depth_component32f_scale: GL_DEPTH_COMPONENT32F, D, DEPTH, true;
    depth24_stencil8_basic: GL_DEPTH24_STENCIL8, DS, DS_MASK, false;
    depth24_stencil8_scale: GL_DEPTH24_STENCIL8, DS, DS_MASK, true;
    depth24_stencil8_depth_only: GL_DEPTH24_STENCIL8, DS, DEPTH, false;
    depth24_stencil8_stencil_only: GL_DEPTH24_STENCIL8, DS, STENCIL, false;
    depth32f_stencil8_basic: GL_DEPTH32F_STENCIL8, DS, DS_MASK, false;
    depth32f_stencil8_scale: GL_DEPTH32F_STENCIL8, DS, DS_MASK, true;
    depth32f_stencil8_depth_only: GL_DEPTH32F_STENCIL8, DS, DEPTH, false;
    depth32f_stencil8_stencil_only: GL_DEPTH32F_STENCIL8, DS, STENCIL, false;
    stencil_index8_basic: GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT, STENCIL, false;
    stencil_index8_scale: GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT, STENCIL, true;
}
