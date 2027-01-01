// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 4x framebuffer objects on the GC7000UL (i.MX8MP), through the GL API into
//! the Vivante back end, on the host (items msaa-pin-gc-file, gc-msaa-fbo).
//!
//! docs/notes/es3-msaa-renderbuffers.md (a), (c3): the back end's
//! `max_samples` is 4 only in a `msaa-fbo` build (src/vivante/backend.rs),
//! and then a 4x renderbuffer's draws render into a supertiled scratch of
//! their own, kept across jobs (src/vivante/msaa_fbo.rs, keyed on the colour
//! target's address), resolved by the RS into the renderbuffer's storage at
//! every job end. Without the feature `max_samples` is 0: `GL_MAX_SAMPLES` is
//! 1, `glRenderbufferStorageMultisample` gives `GL_INVALID_OPERATION` for 2
//! or more samples, one sample is plain storage and draws reach the back end
//! single-sampled. The window's 4x stays behind the `gc_debug_msaa` knob in
//! both builds.
//!
//! The real `yakogl_backend_vivante` runs on the stand-in OSAL and the GPU
//! model of `tests/common/gc_msaa_model.rs` (read its module doc). What the PE
//! rasterises is the test's to say (each queued [`Layer`] is the coverage the
//! GL draw has at 4x); what is checked is the back end's wiring: the scratch
//! it draws into, that the RS reads the same scratch at the same pitch and
//! writes the renderbuffer's storage, which draws it records (a reload draw or
//! none), and the pixels the GL core's resolve blit then reads. How the hardware
//! averages and which sample pattern it uses is a board fact (note (f3)).
//!
//! Every test takes the lock: the online compiler's store is one static.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_msaa_gc
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
/* the pixel helpers serve the `msaa-fbo` tests */
#![cfg_attr(not(feature = "msaa-fbo"), allow(dead_code))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
#[cfg(feature = "msaa-fbo")]
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::backend::yakogl_backend_vivante;
#[cfg(feature = "msaa-fbo")]
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn clear_errors() {
    while err() != GL_NO_ERROR {}
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// Use a program writing the constant `rgba`.
fn colour_program(rgba: [f32; 4]) {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() {{ o = vec4({:?}, {:?}, {:?}, {:?}); }}\n",
        rgba[0], rgba[1], rgba[2], rgba[3]
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
    }
}

/// The error of `glRenderbufferStorageMultisample(.., samples, format, SIZE, SIZE)`
/// on a fresh renderbuffer, and the renderbuffer.
fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
    }
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, SIZE as GLsizei, SIZE as GLsizei) };
    (err(), rb)
}

fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one value; a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    v
}

fn internalformat(format: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, 1, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

struct Fbo {
    fb: GLuint,
    colour: GLuint,
    depth: Option<GLuint>,
}

/// A bound `SIZE` x `SIZE` framebuffer with a `colour_format` renderbuffer of
/// `samples` and, when `depth` names a format, a depth renderbuffer of the
/// same count. A storage error comes back as `Err(error)`.
fn framebuffer_of(samples: GLsizei, colour_format: GLenum, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let (e, colour) = storage(samples, colour_format);
    if e != GL_NO_ERROR {
        return Err(e);
    }
    // SAFETY: a renderbuffer this test made.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour) };
    let depth = match depth {
        Some(f) => {
            let (e, rb) = storage(samples, f);
            if e != GL_NO_ERROR {
                return Err(e);
            }
            let attach = if f == GL_DEPTH24_STENCIL8 { GL_DEPTH_STENCIL_ATTACHMENT } else { GL_DEPTH_ATTACHMENT };
            // SAFETY: a renderbuffer this test made.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, attach, GL_RENDERBUFFER, rb) };
            Some(rb)
        }
        None => None,
    };
    // SAFETY: a plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "samples {samples}");
    Ok(Fbo { fb, colour, depth })
}

/// [`framebuffer_of`] with an RGBA8 colour renderbuffer.
fn framebuffer(samples: GLsizei, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    framebuffer_of(samples, GL_RGBA8, depth)
}

/// Draw the quad `[left, right] x [-1, 1]` at depth `z` in `rgba` and hand
/// back what the back end was given for it. The NDC x of pixel edge `px` is
/// `px / SIZE * 2 - 1`.
fn draw_quad(left: f32, right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    let quad = [left, -1.0, z, 1.0, right, -1.0, z, 1.0, left, 1.0, z, 1.0, right, 1.0, z, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

/// Draw the quad `[-1, right] x [-1, 1]` (see [`draw_quad`]).
fn draw_left_of(right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    draw_quad(-1.0, right, z, rgba)
}

/// A whole-target draw of `rgba`.
fn draw(rgba: [f32; 4]) -> Seen {
    draw_left_of(1.0, 0.5, rgba)
}

fn clear(rgba: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    }
}

/// Resolve blit of `read` into a fresh single-sample framebuffer of the same
/// size (with a depth/stencil renderbuffer), `mask` as the buffers; the GL
/// error and the target, left bound as the read framebuffer.
fn resolve_blit(read: &Fbo, mask: GLbitfield) -> (GLenum, Fbo) {
    let dst = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, mask, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    (e, dst)
}

/// RGBA8 of pixel (`x`, 8) of the bound read framebuffer.
fn pixel(x: i32) -> [u8; 4] {
    let mut p = [0xeeu8; 4];
    // SAFETY: four writable bytes.
    unsafe { glReadPixels(x, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
    p
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/* ---- feature off: the pins of the single-sampled FBOs ----------------------- */

/// Without `msaa-fbo` the table's `max_samples` stays 0 and `GL_MAX_SAMPLES`
/// is 1 (`src/gl/msaa.rs` `max_samples_query`), below ES 3.0's minimum of 4.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn max_samples_stays_zero_without_msaa_fbo() {
    assert_eq!(yakogl_backend_vivante.max_samples, 0);
    const { assert!(!yakogl::vivante::msaa_fbo::ON) };
    on_gc7000(|| assert_eq!(geti(GL_MAX_SAMPLES), 1));
}

/// `glGetInternalformativ`: one sample count, 1, for a renderable format; no
/// counts for an integer one (ES 3.0 4.4.2.1).
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn internalformat_counts_today() {
    on_gc7000(|| {
        for f in [GL_RGBA8, GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_RGB565, GL_R8, GL_RG8, GL_RGBA4, GL_RGB5_A1, GL_RGB8] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 1, "{f:#x}");
            assert_eq!(internalformat(f, GL_SAMPLES), 1, "{f:#x}");
        }
        for f in [GL_R8I, GL_RG16UI, GL_RGBA32I, GL_RGB10_A2UI] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 0, "{f:#x}");
        }
    });
}

/// 4 (and 2) samples: `GL_INVALID_OPERATION`, past `GL_MAX_SAMPLES`.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn four_samples_is_invalid_operation() {
    on_gc7000(|| {
        assert_eq!(storage(4, GL_RGBA8).0, GL_INVALID_OPERATION);
        assert_eq!(storage(2, GL_RGBA8).0, GL_INVALID_OPERATION);
        assert_eq!(storage(4, GL_DEPTH24_STENCIL8).0, GL_INVALID_OPERATION);
        assert_eq!(framebuffer(4, None).err(), Some(GL_INVALID_OPERATION));
    });
}

/// One sample is plain storage that reads back as 1; zero reads back as 0; the
/// framebuffer of the one-sample storage has "sample buffers" (completeness).
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn one_sample_is_plain_storage_and_reads_back() {
    on_gc7000(|| {
        let none = framebuffer(0, None).unwrap();
        assert_eq!(rb_samples(none.colour), 0);
        assert_eq!((geti(GL_SAMPLE_BUFFERS), geti(GL_SAMPLES)), (0, 0));
        let one = framebuffer(1, None).unwrap();
        assert_eq!(rb_samples(one.colour), 1);
        assert_eq!((geti(GL_SAMPLE_BUFFERS), geti(GL_SAMPLES)), (1, 1));
    });
}

/// A draw into a one-sample framebuffer reaches the back end with
/// `GlesDraw::samples` 1, one target of the renderbuffer's own size, and the
/// RS does not downsample in its kicks.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn a_draw_into_one_sample_reaches_the_back_end_single_sampled() {
    on_gc7000(|| {
        let _fbo = framebuffer(1, Some(GL_DEPTH24_STENCIL8)).unwrap();
        let m = kicked();
        let s = draw(RED);
        assert_eq!(s.samples, 1);
        assert_eq!(s.targets.len(), 1);
        assert_eq!(s.size, (SIZE, SIZE));
        assert!(!downsamples(&kicks_since(m)), "a single-sample draw makes no 4x resolve");
    });
}

/// A resolve blit from a one-sample framebuffer into a single-sample one is
/// the plain CPU copy and gives no error; a blit *into* a one-sample
/// framebuffer (it has sample buffers) is refused by the spec.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn one_sample_blits_today() {
    on_gc7000(|| {
        let one = framebuffer(1, None).unwrap();
        let _ = draw(RED);
        let (e, _dst) = resolve_blit(&one, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        let single = framebuffer(0, None).unwrap();
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, single.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, one.fb);
        }
        clear_errors();
        let n = SIZE as GLint;
        // SAFETY: a plain GL call.
        unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
        assert_eq!(err(), GL_INVALID_OPERATION);
    });
}

/* ---- both builds ------------------------------------------------------------- */

/// A negative count is `GL_INVALID_VALUE`, checked before the limit; an
/// integer format is refused at any count above 0, the spec's rule.
#[test]
fn negative_and_integer_counts_are_refused() {
    on_gc7000(|| {
        assert_eq!(storage(-1, GL_RGBA8).0, GL_INVALID_VALUE);
        assert_eq!(storage(1, GL_RGBA8UI).0, GL_INVALID_OPERATION);
        assert_eq!(storage(4, GL_RGBA32UI).0, GL_INVALID_OPERATION);
    });
}

/// The same for the zero-sample framebuffer: one sample, and no slot kept.
#[test]
fn a_draw_into_zero_samples_reaches_the_back_end_single_sampled() {
    on_gc7000(|| {
        let _fbo = framebuffer(0, None).unwrap();
        assert_eq!(draw(RED).samples, 1);
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0);
    });
}

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/// The pixel `[r, g, b, a]` lies within one step of `want` on each channel
/// (the RS's rounding of an average of two is a board fact).
#[cfg(feature = "msaa-fbo")]
fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

#[cfg(feature = "msaa-fbo")]
const RED8: [u8; 4] = [255, 0, 0, 255];
#[cfg(feature = "msaa-fbo")]
const BLUE8: [u8; 4] = [0, 0, 255, 255];
#[cfg(feature = "msaa-fbo")]
const BLACK8: [u8; 4] = [0, 0, 0, 255];

/// The table says 4 under `msaa-fbo` (note (a), (b)1).
#[cfg(feature = "msaa-fbo")]
#[test]
fn max_samples_is_four() {
    assert_eq!(yakogl_backend_vivante.max_samples, 4);
    on_gc7000(|| assert_eq!(geti(GL_MAX_SAMPLES), 4));
}

/// The count 4 for the multisample-renderable formats, none for integer ones.
#[cfg(feature = "msaa-fbo")]
#[test]
fn internalformat_counts_four() {
    on_gc7000(|| {
        for f in [GL_RGBA8, GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_RGB565, GL_R8, GL_RG8] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 1, "{f:#x}");
            assert_eq!(internalformat(f, GL_SAMPLES), 4, "{f:#x}");
        }
        for f in [GL_R8I, GL_RGBA32UI] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 0, "{f:#x}");
        }
    });
}

/// A 4x RGBA8 framebuffer: storage is legal, reads back 4, the framebuffer is
/// complete, and the draw reaches the back end with `samples` 4. It renders
/// into the target's own scratch (not the window's `msaa`), whose first job
/// starts from the storage in every sample (no samples kept yet, no clear:
/// the reload draw, then the draw), and the job ends in the RS's 2x2
/// downsample of that scratch into the renderbuffer's storage, after which
/// the slot's samples count (note (c3), (b)7).
#[cfg(feature = "msaa-fbo")]
#[test]
fn rgba8_4x_fbo_draws_four_samples_and_resolves() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        assert_eq!(rb_samples(fbo.colour), 4);
        assert_eq!(geti(GL_SAMPLES), 4);
        let (m, d) = (kicked(), ms_draws());
        /* the reload reads the target's storage, whose address the draw
         * names: the layers are queued between the draw and the finish,
         * since the model runs at the submit */
        colour_program(RED);
        SEEN.lock().unwrap().clear();
        let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
        // SAFETY: plain GL calls; `quad` outlives the finish below.
        unsafe {
            glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        let s = SEEN.lock().unwrap().iter().rev().find(|s| s.draws).cloned().expect("the draw reached the back end");
        let target = s.targets[0].0;
        expect_layers([Layer::Broadcast { src: target }, all(RED8)]);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert_eq!((s.samples, s.targets.len(), s.size), (4, 1, (SIZE, SIZE)));
        let w = kicks_since(m);
        assert!(downsamples(&w), "the job ends in the RS downsample");
        let (scratch, loadable) = yakogl::vivante::msaa_fbo::kept(target).expect("a slot for the 4x target");
        assert!(loadable, "the submitted job's samples count");
        assert_eq!(ms_draws_since(d), [scratch, scratch], "the reload and the draw, into the slot's scratch");
        let scratch_pe = w.iter().filter(|(r, _)| *r == pe_pipe_color_addr(0)).any(|(_, v)| u64::from(*v) == scratch);
        assert!(scratch_pe, "the PE is pointed at the slot's scratch");
        assert_eq!(with_platform(|p| p.resolves.last().copied()), Some((scratch, target)));
        let src_stride = w.iter().rev().find(|(r, _)| *r == GC_RS_SOURCE_STRIDE).unwrap().1;
        let pe_stride = w.iter().rev().find(|(r, _)| *r == GC_PE_COLOR_STRIDE).unwrap().1;
        assert_eq!((src_stride & !(0x8000_0000 | 0x0800_0000)) >> 2, pe_stride, "the RS reads the PE's pitch");
        assert_eq!(pe_stride, yakogl::msaa_hw::gc::scratch_pitch(SIZE, 4));
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(0), RED8);
        assert_eq!(pixel(15), RED8);
    });
}

/// A 4x RGBA8 FBO cleared and drawn with a half-covered edge, resolved by a
/// blit into a 1x FBO: the pixel the edge crosses averages its four samples
/// (two red, two black), the interior is exact. A job that begins with a
/// whole clear needs no reload: the clear and the draw are its two 4x draws.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_half_covered_edge_resolves_to_the_average() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        let s = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(s.samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2, "the clear and the draw, no reload");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8, "interior, exact");
        assert_eq!(pixel(13), BLACK8, "outside, exact");
        let edge = pixel(8);
        assert!(near(edge, [128, 0, 0, 255]), "two of four samples red: {edge:?}");
    });
}

/// A second job drawing into the same 4x FBO without a clear draws on in the
/// samples the first one kept: the same scratch, no reload draw, and pixel 8
/// ends with two red samples from job 1 and two blue ones from job 2.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_second_job_draws_on_in_the_kept_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        let target = draw_left_of(HALF_EDGE_X, 0.5, RED).targets[0].0;
        let first = ms_draws_since(d);
        let (scratch, loadable) = yakogl::vivante::msaa_fbo::kept(target).expect("a slot");
        assert!(loadable);
        assert_eq!(first, [scratch, scratch]);

        /* job 2: the other half, no clear */
        let d = ms_draws();
        expect_layers([right_half_edge(BLUE8)]);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).samples, 4);
        assert_eq!(ms_draws_since(d), [scratch], "one draw, into the kept scratch: no reload");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLUE8);
        let edge = pixel(8);
        assert!(near(edge, [128, 0, 128, 255]), "two red samples kept, two blue drawn: {edge:?}");
    });
}

/// A target whose slot was evicted (more live 4x targets than
/// `msaa_store::MSAA_SLOTS`) starts its next job from its resolved storage
/// in every sample: the reload draw comes first, so pixel 8 is its resolved
/// average in two samples and blue in two.
#[cfg(feature = "msaa-fbo")]
#[test]
fn an_evicted_target_reloads_its_resolved_image() {
    on_gc7000(|| {
        let a = framebuffer(4, None).expect("4 samples are legal storage");
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        let target = draw_left_of(HALF_EDGE_X, 0.5, RED).targets[0].0;
        for _ in 0..yakogl::msaa_store::MSAA_SLOTS {
            let _other = framebuffer(4, None).unwrap();
            expect_layers([all(BLACK8), all(BLACK8)]);
            clear(BLACK);
            let _ = draw(BLACK);
            let _ = ms_draws_since(0);
        }
        assert!(yakogl::vivante::msaa_fbo::kept(target).is_none(), "evicted");
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, a.fb) };
        let d = ms_draws();
        expect_layers([Layer::Broadcast { src: target }, right_half_edge(BLUE8)]);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2, "the reload, then the draw");
        let (e, _dst) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLUE8);
        let edge = pixel(8);
        assert!(near(edge, [64, 0, 128, 255]), "the resolved edge reloaded in two samples, blue in two: {edge:?}");
    });
}

/// After the storage is specified again at the same size (the stand-in hands
/// back the same address), the slot is gone with the old storage
/// (`texture_released`), so no sample of the old storage comes back: the
/// next job reloads the new, zeroed storage, and a draw after a clear shows
/// only what was drawn since. A deleted and re-made renderbuffer at the same
/// address is the same.
#[cfg(feature = "msaa-fbo")]
#[test]
fn no_stale_samples_after_a_same_size_respecification() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        expect_layers([all(BLACK8), all(RED8)]);
        clear(BLACK);
        let old = draw(RED).targets[0].0;
        assert!(yakogl::vivante::msaa_fbo::kept(old).is_some_and(|k| k.1));
        let gone = GONE.lock().unwrap().len();
        // SAFETY: a renderbuffer this test made; the same size and format again.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, fbo.colour);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(GONE.lock().unwrap().len(), gone + 1, "the back end is told the colour samples are gone");
        assert!(yakogl::vivante::msaa_fbo::kept(old).is_none(), "the slot went with the storage");

        /* no clear: the job starts from the new storage, not the old samples */
        let d = ms_draws();
        expect_layers([Layer::Broadcast { src: old }, left_half_edge(BLUE8)]);
        let s = draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        assert_eq!(s.targets[0].0, old, "the stand-in gave the storage its old address back");
        assert_eq!(ms_draws_since(d).len(), 2, "a reload: nothing kept");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLUE8, "no red from the old storage");
        assert_eq!(pixel(13), [0, 0, 0, 0], "the new storage's zeros");
        let edge = pixel(8);
        assert!(near(edge, [0, 0, 128, 128]), "no red in the edge pixel: {edge:?}");

        /* with a clear */
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
        expect_layers([all(BLACK8), left_half_edge(BLUE8)]);
        clear(BLACK);
        let _ = draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLUE8);
        assert!(near(pixel(8), [0, 0, 128, 255]));

        /* deleted and made again: the same address, no samples */
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
            glDeleteRenderbuffers(1, &fbo.colour);
        }
        assert!(yakogl::vivante::msaa_fbo::kept(old).is_none(), "deleted: the slot went too");
        let (e, rb) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb) };
        let d = ms_draws();
        expect_layers([Layer::Broadcast { src: old }, left_half_edge(RED8)]);
        let s = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(s.targets[0].0, old, "the new renderbuffer at the old address");
        assert_eq!(ms_draws_since(d).len(), 2, "a reload, not the deleted one's samples");
        let fbo2 = Fbo { fb: fbo.fb, colour: rb, depth: None };
        let (e, _dst) = resolve_blit(&fbo2, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), [0, 0, 0, 0], "no blue from the deleted renderbuffer");
    });
}

/// The slot is keyed on `(target_id, target_gen)`: respecifying the
/// renderbuffer bumps the generation and drops the samples, deleting it frees
/// the slot, and a new renderbuffer at the same address loads nothing stale.
#[cfg(feature = "msaa-fbo")]
#[test]
fn slots_follow_the_attachment_identity() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        expect_layers([all(BLACK8), all(RED8)]);
        clear(BLACK);
        let s = draw(RED);
        let (id, gen) = s.ident;
        assert_ne!(id, 0, "a renderbuffer has an identity");
        let (_, kept_gen, loadable) = yakogl::vivante::msaa_fbo::kept_id(id).expect("a slot keyed on the id");
        assert_eq!(kept_gen, gen);
        assert!(loadable);
        let slots = yakogl::vivante::msaa_fbo::slots();

        /* respecified: the generation moves, the samples are dropped */
        // SAFETY: a renderbuffer this test made.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, fbo.colour);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none(), "the samples went with the old generation");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots - 1);
        expect_layers([Layer::Broadcast { src: s.targets[0].0 }, left_half_edge(BLUE8)]);
        let s2 = draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        assert_eq!(s2.ident.0, id, "the same renderbuffer");
        assert!(s2.ident.1 > gen, "the generation moved: {} then {}", gen, s2.ident.1);
        let (_, kept_gen, _) = yakogl::vivante::msaa_fbo::kept_id(id).expect("a new slot");
        assert_eq!(kept_gen, s2.ident.1);

        /* deleted: the slot is freed */
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
            glDeleteRenderbuffers(1, &fbo.colour);
        }
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none(), "deleted: the slot is freed");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots - 1);

        /* a new renderbuffer, perhaps at the same address: another id, no stale samples */
        let (e, rb) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb) };
        let d = ms_draws();
        expect_layers([Layer::Broadcast { src: s.targets[0].0 }, left_half_edge(RED8)]);
        let s3 = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_ne!(s3.ident.0, id, "a new renderbuffer is a new identity");
        assert_eq!(ms_draws_since(d).len(), 2, "a reload, not the deleted one's samples");
        let fbo2 = Fbo { fb: fbo.fb, colour: rb, depth: None };
        let (e, _dst) = resolve_blit(&fbo2, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), [0, 0, 0, 0], "no blue from the deleted renderbuffer");
    });
}

/// sRGB: the RS averages the encoded bytes as A8R8G8B8 (note (f3), (f5):
/// pinned here; whether that is inside dEQP's tolerance is a board fact),
/// so an SRGB8_ALPHA8 4x FBO resolves through the same words as RGBA8.
/// A 4x RGB10_A2 renderbuffer is stored as RGBA8888 (gl/framebuffer.rs
/// `rgb10a2_renderbuffer_surface`), since the RS has no row for the packed
/// 10/10/10/2 word, and resolves through those words too. A 4x float FBO
/// (RGBA16F) draws single-sampled: no downsample in its kick and no slot.
#[cfg(feature = "msaa-fbo")]
#[test]
fn srgb_and_rgb10_a2_resolve_as_a8r8g8b8_and_float_draws_single_sampled() {
    on_gc7000(|| {
        let a8r8g8b8 = yakogl::msaa_hw::gc::rs_config_resolve(yakogl::msaa_hw::gc::RS_FORMAT_A8R8G8B8);
        for (f, surf) in [(GL_SRGB8_ALPHA8, GLES_SURF_SRGB8_A8), (GL_RGB10_A2, GLES_SURF_RGBA8888)] {
            let _fbo = framebuffer_of(4, f, None).expect("4x storage");
            let m = kicked();
            expect_layers([all(BLACK8), all(RED8)]);
            clear(BLACK);
            let s = draw(RED);
            assert_eq!((s.samples, s.targets[0].1), (4, surf), "{f:#x}");
            let w = kicks_since(m);
            let cfg = w.iter().rev().find(|(r, _)| *r == GC_RS_CONFIG).map(|w| w.1);
            assert_eq!(cfg, Some(a8r8g8b8));
            assert!(yakogl::vivante::msaa_fbo::kept(s.targets[0].0).is_some());
            assert_eq!(ms_draws_since(0).len() % 2, 0);
        }

        {
            let (f, surf) = (GL_RGBA16F, GLES_SURF_RGBA16F);
            let _fbo = framebuffer_of(4, f, None).expect("4x storage");
            let m = kicked();
            let s = draw(BLUE);
            assert_eq!((s.samples, s.targets[0].1), (4, surf), "{f:#x}: the GL core promised 4 samples");
            assert!(!downsamples(&kicks_since(m)), "{f:#x}: drawn single-sampled, nothing to resolve");
            assert!(yakogl::vivante::msaa_fbo::kept(s.targets[0].0).is_none(), "{f:#x}");
        }
    });
}

/// A resolve blit that is scaled, or whose regions differ, is
/// `GL_INVALID_OPERATION` (ES 3.0 4.3.3).
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_scaled_or_shifted_resolve_is_invalid_operation() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let dst = framebuffer(0, None).unwrap();
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        }
        for (s, d) in [([0, 0, 16, 16], [0, 0, 8, 8]), ([0, 0, 8, 8], [4, 4, 12, 12]), ([0, 0, 16, 16], [0, 0, 16, 15])]
        {
            clear_errors();
            // SAFETY: a plain GL call.
            unsafe {
                glBlitFramebuffer(s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], GL_COLOR_BUFFER_BIT, GL_NEAREST)
            };
            assert_eq!(err(), GL_INVALID_OPERATION, "{s:?} -> {d:?}");
        }
    });
}

/// Depth and stencil of a 4x framebuffer resolve to one sample a pixel
/// (note (b)8: which sample is the implementation's, ES 3.0 4.3.3). The blit
/// is legal and the resolved framebuffer stays complete and drawable.
///
/// The GPU model runs neither the depth test nor a 1x draw, so the colour
/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of the
/// single-sampled `SIZE` x `SIZE` depth renderbuffer `rb`, row-major: a 1x
/// depth or stencil renderbuffer is one owned SUPER_TILED D24S8 resource
/// (`vivante::owned`), so its planes are its storage's words, untiled
/// (`owned::read_rect`).
#[cfg(feature = "msaa-fbo")]
fn owned_storage<'a>(rb: GLuint) -> (yakogl::vivante::owned::Layout, &'a mut [u8]) {
    owned_storage_at(rb, 1)
}

/// [`owned_storage`] of a renderbuffer stored at `scale` texels a pixel each
/// way: 1, or 2 for a 4x one, whose level holds its samples.
#[cfg(feature = "msaa-fbo")]
fn owned_storage_at<'a>(rb: GLuint, scale: u32) -> (yakogl::vivante::owned::Layout, &'a mut [u8]) {
    use yakogl::gl::context;
    use yakogl::gl::names::{self, Kind};
    use yakogl::vivante::owned;
    let n = SIZE * scale;
    let l = owned::depth_layout(owned::Kind::Tex2D, n, n, 1, 1).expect("an owned depth layout");
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    let m = c.renderbuffer_object(slot).expect("a renderbuffer").mem;
    assert!(!m.cpu.is_null() && m.size >= l.bytes as usize, "the renderbuffer has owned storage at scale {scale}");
    // SAFETY: the stand-in's allocation of `size` bytes, live for the case.
    (l, unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) })
}

/// The address of renderbuffer `rb`'s own storage.
#[cfg(feature = "msaa-fbo")]
fn rb_gpu(rb: GLuint) -> u64 {
    use yakogl::gl::context;
    use yakogl::gl::names::{self, Kind};
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    c.renderbuffer_object(slot).expect("a renderbuffer").mem.gpu
}

/// Every depth surface the register writes `w` name (both pipes; address 0
/// is a draw with no depth image) is one of `storages`, and all of those
/// are named: the depth is drawn in its renderbuffer's own storage and in
/// no other surface.
#[cfg(feature = "msaa-fbo")]
fn assert_depth_drawn_in(w: &[(u32, u32)], storages: &[u64], what: &str) {
    let at: Vec<u64> = w
        .iter()
        .filter(|(r, v)| (*r == pe_pipe_depth_addr(0) || *r == pe_pipe_depth_addr(1)) && *v != 0)
        .map(|(_, v)| u64::from(*v))
        .collect();
    assert!(at.iter().all(|a| storages.contains(a)), "{what}: depth surfaces {at:x?}, not all of {storages:x?}");
    assert!(storages.iter().all(|s| at.contains(s)), "{what}: depth surfaces {at:x?}, not every one of {storages:x?}");
}

#[cfg(feature = "msaa-fbo")]
fn owned_words(rb: GLuint) -> Vec<u32> {
    let (l, st) = owned_storage(rb);
    let n = SIZE;
    let mut out = vec![0u8; (n * n * 4) as usize];
    yakogl::vivante::owned::read_rect(&l, st, 0, 0, 0, 0, n, n, &mut out, n as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// checks are the colour resolve's, and the depth and stencil are checked in
/// the renderbuffers' storage: the 4x renderbuffer is one owned SUPER_TILED
/// D24S8 resource that holds its samples (twice the width and height,
/// gl/framebuffer.rs `ms_depth_scale`; every draw names that storage as its
/// depth surface), its
/// words are seeded with a different value in each sample, and the
/// destination's words hold each pixel's sample 0 (the top-left word of its
/// 2x2 block, gl/framebuffer.rs `owned_read`). The 1x
/// destination is one owned SUPER_TILED D24S8 resource too (`vivante::owned`):
/// the GL core writes the planes through the texel hooks into its storage,
/// which the test untiles ([`owned_words`]).
#[cfg(feature = "msaa-fbo")]
#[test]
fn depth_resolve_keeps_one_sample() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        assert_eq!(rb_samples(fbo.depth.unwrap()), 4);
        let mark = kicked();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
            /* the draw writes stencil too, so both planes are live */
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, 0x40, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        }
        let s = draw_left_of(HALF_EDGE_X, 0.0, RED);
        assert_eq!(s.samples, 4);
        /* the level's words: sample (i, j) of pixel (x, y) is texel row
         * 2y + j, column 2x + i, at its super-tiled place */
        let word = |r: usize, c: usize| ((r * 131 + c * 7 + 1) as u32) << 8 | ((r & 1) << 1 | (c & 1)) as u32 | 0x40;
        let (l, st) = owned_storage_at(fbo.depth.unwrap(), 2);
        assert!(l.is_super_tiled(), "a 4x depth image is super-tiled");
        let g = 2 * SIZE as usize;
        let src: Vec<u8> = (0..g * g).flat_map(|k| word(k / g, k % g).to_le_bytes()).collect();
        yakogl::vivante::owned::write_rect(&l, st, 0, 0, 0, 0, g as u32, g as u32, &src, g * 4);
        let (e, dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8, "the colour interior");
        /* the destination's planes: sample 0 of each pixel */
        let n = SIZE as usize;
        let got = owned_words(dst.depth.unwrap());
        for y in 0..n {
            for x in 0..n {
                let (w, g) = (word(2 * y, 2 * x), got[y * n + x]);
                /* the depth went through a float: within one step of 24 bits */
                assert!((g >> 8).abs_diff(w >> 8) <= 1, "depth at ({x}, {y}): {:#x} for {:#x}", g >> 8, w >> 8);
                assert_eq!(g & 0xff, w & 0xff, "stencil at ({x}, {y}): sample 0's");
            }
        }
        /* and the resolved framebuffer is drawable at one sample */
        // SAFETY: plain GL calls on a name this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, dst.fb) };
        assert_eq!(draw_left_of(1.0, 0.0, BLUE).samples, 1);
        /* the samples were drawn in the 4x renderbuffer's own storage and
         * the 1x draw in the destination's: no other depth surface */
        let storages = [rb_gpu(fbo.depth.unwrap()), rb_gpu(dst.depth.unwrap())];
        assert_depth_drawn_in(&kicks_since(mark), &storages, "the 4x draw and the 1x draw");
        // SAFETY: plain GL calls.
        unsafe {
            glDisable(GL_DEPTH_TEST);
            glDisable(GL_STENCIL_TEST);
        }
    });
}

/* ---- gc-msaa-pad: 4x FBOs of sizes that are not multiples of 16 x 4 -------- */

/// What the model writes into the padding of a 4x scratch
/// (`Platform::pad_garbage`): no resolve may carry it into a target.
#[cfg(feature = "msaa-fbo")]
const GARBAGE8: [u8; 4] = [0x11, 0x22, 0x33, 0x44];
/// What a test fills a 4x target's whole storage allocation with before the
/// job: the bytes outside the target's rectangle must keep it.
#[cfg(feature = "msaa-fbo")]
const SENTINEL: u8 = 0x5a;

/// A bound `w` x `h` framebuffer with a 4x RGBA8 colour renderbuffer, or a
/// 1x one at `samples` 0.
#[cfg(feature = "msaa-fbo")]
fn framebuffer_sized(samples: GLsizei, w: u32, h: u32) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    }
    assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples}");
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(rb_samples(rb), samples);
    Fbo { fb, colour: rb, depth: None }
}

/// The resolved pixel `(x, y)` of [`pad_pattern`], as GL R,G,B,A: blue in
/// the last column and the last row (the RS window's padding begins right
/// after them), red left of pixel 10, pixel 10 half red, black elsewhere.
#[cfg(feature = "msaa-fbo")]
fn pad_expected(w: u32, h: u32, x: u32, y: u32) -> [u8; 4] {
    if x == w - 1 || y == h - 1 {
        BLUE8
    } else if x < 10 {
        RED8
    } else if x == 10 {
        [128, 0, 0, 255]
    } else {
        BLACK8
    }
}

/// The samples the PE writes for [`pad_expected`] over a black clear: pixel
/// 10's left two samples (sample column 20) red, its right two untouched.
#[cfg(feature = "msaa-fbo")]
fn pad_pattern(w: u32, h: u32) -> Layer {
    Layer::Paint(Box::new(
        move |sx, sy| {
            if sx / 2 == w - 1 || sy / 2 == h - 1 {
                Some(BLUE8)
            } else {
                (sx <= 20).then_some(RED8)
            }
        },
    ))
}

/// A 4x RGBA8 FBO of `w` x `h`, a size the RS cannot take as its window
/// (gc-msaa-pad): its draws keep 4 samples in the target's own scratch (no
/// single-sample fallback), the job ends in the RS's 2x2 downsample over the
/// padded rectangle (`rs_resolve_extent`) into a temporary at the padded
/// pitch (never the storage), and the storage then holds exactly the
/// resolved `w` x `h`: every byte of its allocation outside that rectangle
/// (the odd width's pitch column, the bytes past the last row) keeps what
/// it held, and the scratch's padding (garbage here) reaches nothing. A
/// resolve blit into a 1x FBO of the same size reads the same pixels back.
#[cfg(feature = "msaa-fbo")]
fn a_padded_4x_fbo_resolves_exactly_its_rectangle(w: u32, h: u32) {
    use yakogl::msaa_hw::gc::{resolve_pad_pitch, rs_resolvable, rs_resolve_extent, rs_window_resolve};
    assert!(!rs_resolvable(w, h), "{w}x{h} is a padded size");
    on_gc7000(|| {
        with_platform(|p| {
            p.extent = Some((w, h));
            p.pad_garbage = Some(GARBAGE8);
        });
        let fbo = framebuffer_sized(4, w, h);
        let (m, d) = (kicked(), ms_draws());
        colour_program(RED);
        SEEN.lock().unwrap().clear();
        let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
        /* the clear and the draw are recorded, not submitted, until the
         * finish below: the storage is filled and the layers queued between */
        // SAFETY: plain GL calls; `quad` outlives the finish.
        unsafe {
            glViewport(0, 0, w as GLsizei, h as GLsizei);
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let seen = SEEN.lock().unwrap().iter().rev().find(|s| s.draws).cloned();
        let s = seen.expect("the draw reached the back end");
        assert_eq!((s.samples, s.targets.len(), s.size), (4, 1, (w, h)));
        let target = s.targets[0].0;
        /* the whole allocation holding the storage */
        let (base, len) = with_platform(|p| {
            let (&base, a) = p.allocs.range_mut(..=target).next_back().expect("the storage's allocation");
            // SAFETY: the allocation's own bytes.
            let all = unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) };
            all.fill(SENTINEL);
            (base, all.len())
        });
        let stride = ((w + 1) & !1) * 4;
        assert!(target - base + u64::from(stride * h) <= len as u64, "the storage fits its allocation");
        expect_layers([all(BLACK8), pad_pattern(w, h)]);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };

        /* kept at 4x: the clear and the draw into the slot's scratch */
        let (scratch, loadable) = yakogl::vivante::msaa_fbo::kept(target).expect("a slot for the padded 4x target");
        assert!(loadable, "the submitted job's samples count");
        assert_eq!(ms_draws_since(d), [scratch, scratch], "the clear and the draw at 4x, no single-sample fallback");

        /* the resolve: the padded window, into the temporary at its pitch */
        let kicked_words = kicks_since(m);
        assert!(downsamples(&kicked_words), "the job ends in the RS downsample");
        let last = |reg: u32| kicked_words.iter().rev().find(|(r, _)| *r == reg).map(|w| w.1);
        let (ew, eh) = rs_resolve_extent(w, h);
        assert_eq!(last(GC_RS_WINDOW_SIZE), Some(rs_window_resolve(ew, eh)), "{ew}x{eh} pixels, in samples");
        assert_eq!(last(GC_RS_DEST_STRIDE), Some(resolve_pad_pitch(w, 4)));
        let (src, pad) = with_platform(|p| p.resolves.last().copied()).expect("a resolve");
        assert_eq!(src, scratch, "the RS reads the slot's scratch");
        assert!(!(base..base + len as u64).contains(&pad), "the RS writes the temporary, never the storage");

        /* the storage: the rectangle resolved, every other byte untouched */
        with_platform(|p| {
            let all = bytes(p, base, len).to_vec();
            let mut wrong = Vec::new();
            for (i, &b) in all.iter().enumerate() {
                let off = i as i64 - (target - base) as i64;
                let (y, x) = (off.div_euclid(i64::from(stride)), off.rem_euclid(i64::from(stride)) / 4);
                let want = if off >= 0 && (y as u32) < h && (x as u32) < w {
                    let [r, g, b, a] = pad_expected(w, h, x as u32, y as u32);
                    [b, g, r, a][(off % 4) as usize]
                } else {
                    SENTINEL
                };
                if b.abs_diff(want) > 1 && wrong.len() < 8 {
                    wrong.push((x, y, off % 4, b, want));
                }
            }
            assert!(wrong.is_empty(), "{w}x{h}: (x, y, byte, got, want) {wrong:?}");
        });

        /* the GL resolve blit reads the same pixels */
        let dst = framebuffer_sized(0, w, h);
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            let (wi, hi) = (w as GLint, h as GLint);
            glBlitFramebuffer(0, 0, wi, hi, 0, 0, wi, hi, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: room for w x h RGBA8 pixels.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let got: [u8; 4] = px[i..i + 4].try_into().unwrap();
                let want = pad_expected(w, h, x, y);
                assert!(near(got, want), "{w}x{h} pixel ({x}, {y}): {got:?}, want {want:?}");
            }
        }
    });
}

/// dEQP fbo.msaa's size (gc-msaa-pad): neither axis aligned.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_119x131_4x_fbo_is_kept_and_resolves_exactly_its_rectangle() {
    a_padded_4x_fbo_resolves_exactly_its_rectangle(119, 131);
}

/// dEQP renderbuffer_resize's size: the height aligned, the width not.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_40x40_4x_fbo_is_kept_and_resolves_exactly_its_rectangle() {
    a_padded_4x_fbo_resolves_exactly_its_rectangle(40, 40);
}
