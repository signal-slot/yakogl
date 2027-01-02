// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): a 4x framebuffer whose images
//! differ in size or in format is drawn, or glCheckFramebufferStatus says
//! GL_FRAMEBUFFER_UNSUPPORTED; none is complete and then refused (issue #24).
//!
//! The walk: every ordered pair of the colour formats the back end stores
//! with 4 samples, in three pairs of sizes (equal; one inside the other; each
//! larger on one axis), without depth and with a depth/stencil image of a
//! third size. For a complete list:
//!
//! - glClear, glClearBufferfv of each draw buffer, glClearBufferfi and a draw
//!   give no error, and neither the back end nor the GL core counts a refusal;
//! - each draw names every image at its own address, with its own row of
//!   samples, and the SE scissor is the area all images share (ES 3.0 4.4.1);
//! - each attachment is resolved by glBlitFramebuffer and read: the draw's
//!   colour inside the shared area, and what the image held before outside.
//!
//! The lists that are GL_FRAMEBUFFER_UNSUPPORTED are exactly those with a
//! half-float image beside another surface or beside depth: the resolve
//! engine averages no half float, so such an image has one sample a pixel
//! where the others have four, and the core has one sample count for a draw.
//! A list of half floats of one surface is drawn single-sampled.
//!
//! The same with draw buffers set to GL_NONE, where the images left decide.
//!
//! The stand-in GPU is tests/common/gc_msaa_model.rs; it paints what the test
//! queues, so the shared area is checked in the words, and what the part
//! draws with them is a board's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_mixed_targets
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use core::ffi::c_void;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::{glClearBufferfi, glClearBufferfv};
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::layout::Layout;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
#[allow(dead_code)]
mod gc_msaa_gl;
use gc_msaa_gl::*;

type Size = (u32, u32);

/// Every format that may be colour-renderable; [`formats_4x`] keeps those
/// stored with 4 samples.
const FORMATS: [GLenum; 20] = [
    GL_R8,
    GL_RG8,
    GL_RGB8,
    GL_RGBA8,
    GL_RGB565,
    GL_RGBA4,
    GL_RGB5_A1,
    GL_RGB10_A2,
    GL_SRGB8_ALPHA8,
    GL_R16F,
    GL_RG16F,
    GL_RGB16F,
    GL_RGBA16F,
    GL_R32F,
    GL_RG32F,
    GL_RGBA32F,
    GL_R11F_G11F_B10F,
    GL_RGBA8UI,
    GL_RGBA16I,
    GL_RGB10_A2UI,
];

/// The sizes of a list's two colour images.
const SIZES: [[Size; 2]; 3] = [[(16, 16), (16, 16)], [(16, 16), (16, 7)], [(37, 8), (16, 16)]];
/// The depth/stencil image's: smaller than every pair's shared width.
const DEPTH_SIZE: Size = (13, 32);

/// What an image holds before the list is drawn, and what it is drawn in:
/// channels of 0 and 1, which every format stores exactly.
const BEFORE: [f32; 4] = [0.0, 1.0, 1.0, 1.0];
const DRAWN: [[f32; 4]; 2] = [RED, [1.0, 1.0, 0.0, 1.0]];

/// The surface a half-float format is drawn as, which the resolve engine does
/// not average.
fn half(f: GLenum) -> Option<u8> {
    match f {
        GL_R16F => Some(1),
        GL_RG16F | GL_RGB16F | GL_RGBA16F => Some(4),
        _ => None,
    }
}

/// Must the list of `formats` be GL_FRAMEBUFFER_UNSUPPORTED?
fn mixes_half(formats: &[GLenum], depth: bool) -> bool {
    formats.iter().any(|&f| half(f).is_some()) && (depth || formats.iter().any(|&f| half(f) != half(formats[0])))
}

fn rb_of(samples: GLsizei, f: GLenum, (w, h): Size) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, f, w as GLsizei, h as GLsizei);
    }
    rb
}

fn formats_4x() -> Vec<GLenum> {
    let all: Vec<GLenum> = FORMATS
        .into_iter()
        .filter(|&f| {
            let rb = rb_of(4, f, (16, 16));
            let ok = err() == GL_NO_ERROR && rb_samples(rb) == 4;
            clear_errors();
            // SAFETY: a name made above.
            unsafe { glDeleteRenderbuffers(1, &rb) };
            ok
        })
        .collect();
    for f in [GL_RGBA8, GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_RGBA16F, GL_R16F] {
        assert!(all.contains(&f), "{f:#x} is stored with 4 samples");
    }
    all
}

/// A bound framebuffer of `colour` with every draw buffer on.
fn fbo(colour: &[GLuint], depth: Option<GLuint>) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (k, &rb) in colour.iter().enumerate() {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k as GLenum, GL_RENDERBUFFER, rb);
        }
        if let Some(rb) = depth {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
    }
    draw_buffers(colour.len(), &[]);
    fb
}

/// Every one of `n` draw buffers on but those in `none`.
fn draw_buffers(n: usize, none: &[usize]) {
    let list: Vec<GLenum> =
        (0..n).map(|k| if none.contains(&k) { GL_NONE } else { GL_COLOR_ATTACHMENT0 + k as GLenum }).collect();
    // SAFETY: the list outlives the call.
    unsafe { glDrawBuffers(n as GLsizei, list.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR, "glDrawBuffers");
}

fn status() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/// A program that writes `DRAWN[k]` to output `k`.
fn program() -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let (mut outs, mut body) = (String::new(), String::new());
    for (k, [r, g, b, a]) in DRAWN.iter().enumerate() {
        outs += &format!("layout(location = {k}) out vec4 o{k};\n");
        body += &format!("  o{k} = vec4({r:?}, {g:?}, {b:?}, {a:?});\n");
    }
    let fs = format!("#version 300 es\nprecision highp float;\n{outs}void main() {{\n{body}}}\n");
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
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

fn quad(prog: GLuint) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

fn refusals() -> (u32, u64) {
    (gc_refused_draws(), yakogl::backend::draws_refused() as u64)
}

/// The samples of the pixels inside `w` x `h`, in `c`.
fn inside((w, h): Size, c: [f32; 4]) -> Layer {
    Layer::Paint(Box::new(move |sx, sy| (sx < 2 * w && sy < 2 * h).then_some(bytes8(c))))
}

/// `c` as glReadPixels gives it from format `f`.
fn as_read(f: GLenum, c: [f32; 4]) -> [u8; 4] {
    let [r, g, b, _] = bytes8(c);
    match f {
        GL_R8 => [r, 0, 0, 255],
        GL_RG8 => [r, g, 0, 255],
        _ => [r, g, b, 255],
    }
}

/// Attachment `k` of `read`, of format `f`, resolved over `area` into a
/// single-sampled image of the same format and read back. The values of a
/// half float, which the model does not draw, are not handed back.
fn resolve(read: GLuint, k: usize, f: GLenum, (w, h): Size, what: &str) -> Option<Vec<[u8; 4]>> {
    let (rb, n) = (rb_of(0, f, (w, h)), (w * h) as usize);
    let dst = fbo(&[rb], None);
    let (x, y) = (w as GLint, h as GLint);
    let (mut bytes, mut floats) = (vec![0xeeu8; 4 * n], vec![0f32; 4 * n]);
    // SAFETY: plain GL calls; both buffers hold `n` pixels of four values.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glReadBuffer(GL_COLOR_ATTACHMENT0 + k as GLenum);
        glBlitFramebuffer(0, 0, x, y, 0, 0, x, y, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the resolve of attachment {k}");
        glBindFramebuffer(GL_READ_FRAMEBUFFER, dst);
        let (ty, to) = match half(f) {
            Some(_) => (GL_FLOAT, floats.as_mut_ptr() as *mut c_void),
            None => (GL_UNSIGNED_BYTE, bytes.as_mut_ptr() as *mut c_void),
        };
        glReadPixels(0, 0, x, y, GL_RGBA, ty, to);
        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the read of attachment {k}");
        glDeleteFramebuffers(1, &dst);
        glDeleteRenderbuffers(1, &rb);
    }
    half(f).is_none().then(|| bytes.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect())
}

/// The list of `formats` at `sizes`, with a depth/stencil image or not.
fn walk_list(prog: GLuint, formats: [GLenum; 2], sizes: [Size; 2], depth: bool) -> Result<(), String> {
    let what = format!("{:#x} {:?} + {:#x} {:?}, depth {depth}", formats[0], sizes[0], formats[1], sizes[1]);
    let samples = formats.iter().all(|&f| half(f).is_none());
    let rbs: [GLuint; 2] = core::array::from_fn(|k| rb_of(4, formats[k], sizes[k]));
    let ds = depth.then(|| rb_of(4, GL_DEPTH24_STENCIL8, DEPTH_SIZE));
    assert_eq!(err(), GL_NO_ERROR, "{what}: storage");

    let alone = rbs.map(|rb| fbo(&[rb], None));
    for k in 0..2 {
        bind(alone[k]);
        if half(formats[k]).is_none() {
            expect_layers([inside(sizes[k], BEFORE)]);
        }
        clear(BEFORE);
    }
    let _ = kicked();
    let fb = fbo(&rbs, ds);
    let free = || {
        // SAFETY: names made above.
        unsafe {
            glDeleteFramebuffers(2, alone.as_ptr());
            glDeleteFramebuffers(1, &fb);
            glDeleteRenderbuffers(2, rbs.as_ptr());
            if let Some(rb) = ds {
                glDeleteRenderbuffers(1, &rb);
            }
        }
        assert_eq!(err(), GL_NO_ERROR);
        with_platform(|p| p.layers.clear());
    };
    let want = if mixes_half(&formats, depth) { GL_FRAMEBUFFER_UNSUPPORTED } else { GL_FRAMEBUFFER_COMPLETE };
    assert_eq!(status(), want, "{what}");
    if want != GL_FRAMEBUFFER_COMPLETE {
        free();
        return Ok(());
    }

    let mut area = (sizes[0].0.min(sizes[1].0), sizes[0].1.min(sizes[1].1));
    if depth {
        area = (area.0.min(DEPTH_SIZE.0), area.1.min(DEPTH_SIZE.1));
    }
    let (mark, before) = (kicked(), refusals());
    let at = with_platform(|p| p.target_draws.len());
    if samples {
        /* glClear; glClearBufferfv of each draw buffer; the draw */
        expect_layers([BLACK, BLACK, GREEN, GREEN, DRAWN[0], DRAWN[1]].map(|c| inside(area, c)));
    }
    let mut errors = Vec::new();
    let mut check = |call: &str| match err() {
        GL_NO_ERROR => {}
        e => errors.push(format!("{call} {e:#x}")),
    };
    // SAFETY: plain GL calls; the values hold four floats.
    unsafe {
        glClearDepthf(1.0);
        clear(BLACK);
        glFinish();
        check("glClear");
        for k in 0..2 {
            glClearBufferfv(GL_COLOR, k, GREEN.as_ptr());
            glFinish();
            check("glClearBufferfv");
        }
        if depth {
            glClearBufferfi(GL_DEPTH_STENCIL, 0, 1.0, 0);
            glFinish();
            check("glClearBufferfi");
            glEnable(GL_DEPTH_TEST);
        }
        quad(prog);
        glDisable(GL_DEPTH_TEST);
        glFinish();
        check("the draw");
    }
    if !errors.is_empty() || refusals() != before {
        free();
        return Err(format!("{what}: complete, then refused: {errors:?}"));
    }

    /* the words are in pixels for a 4x target too (`vp_scale`) */
    let w = kicks_since(mark);
    let written = |reg: u32| w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect::<Vec<_>>();
    for (reg, edge, margin) in [
        (GC_SE_SCISSOR_RIGHT, area.0, GC_SE_SCISSOR_MARGIN_RIGHT),
        (GC_SE_SCISSOR_BOTTOM, area.1, GC_SE_SCISSOR_MARGIN_BOTTOM),
    ] {
        let v = written(reg);
        let want = (edge << 16) + margin;
        assert!(!v.is_empty() && v.iter().all(|&v| v == want), "{what}: scissor {v:x?}, not {want:#x}");
    }
    if samples {
        let own: Vec<_> = (0..2).map(|k| samples_of_sized(rbs[k], sizes[k])).collect();
        with_platform(|p| {
            assert!(p.model_errors.is_empty(), "{what}: the GPU model: {:?}", p.model_errors);
            assert!(p.layers.is_empty(), "{what}: {} layers not drawn", p.layers.len());
            for targets in &p.target_draws[at..] {
                assert_eq!(targets.len(), 2, "{what}");
                for (t, (gpu, l)) in targets.iter().zip(&own) {
                    assert_eq!((t.addr, t.stride, t.layout), (*gpu, l.pitch, Layout::SuperTiled), "{what}");
                }
            }
        });
    }
    for k in 0..2 {
        let f = formats[k];
        let drawn = as_read(f, DRAWN[k]);
        if let Some(px) = resolve(fb, k, f, area, &what) {
            assert!(px.iter().all(|p| *p == drawn), "{what}: attachment {k} of the list");
        }
        if let Some(px) = resolve(alone[k], 0, f, sizes[k], &what) {
            for (i, p) in px.iter().enumerate() {
                let (x, y) = (i as u32 % sizes[k].0, i as u32 / sizes[k].0);
                let want = if x < area.0 && y < area.1 { drawn } else { as_read(f, BEFORE) };
                assert_eq!(*p, want, "{what}: image {k}, pixel ({x},{y})");
            }
        }
    }
    free();
    Ok(())
}

fn walk_all(depth: bool) {
    on_gc7000(|| {
        /* larger than every image: the layers say where they paint */
        with_platform(|p| p.extent = Some((40, 32)));
        let (formats, prog) = (formats_4x(), program());
        let mut refused = Vec::new();
        for &a in &formats {
            for &b in &formats {
                for sizes in SIZES {
                    refused.extend(walk_list(prog, [a, b], sizes, depth).err());
                }
            }
        }
        assert!(refused.is_empty(), "{} complete lists are refused:\n{}", refused.len(), refused.join("\n"));
    });
}

#[test]
fn every_pair_of_formats_and_sizes_is_drawn_or_unsupported() {
    walk_all(false);
}

#[test]
fn every_pair_beside_depth_is_drawn_or_unsupported() {
    walk_all(true);
}

/// The draw buffers that are on decide: with one or both set to GL_NONE, a
/// complete framebuffer still draws and clears.
#[test]
fn a_list_with_draw_buffers_off_is_drawn_or_unsupported() {
    on_gc7000(|| {
        with_platform(|p| p.extent = Some((40, 32)));
        let (formats, prog) = (formats_4x(), program());
        let mut refused = Vec::new();
        for (&a, &b) in formats.iter().flat_map(|a| formats.iter().map(move |b| (a, b))) {
            for (none, depth) in [&[0][..], &[1], &[0, 1]].into_iter().flat_map(|n| [(n, false), (n, true)]) {
                let (formats, sizes) = ([a, b], SIZES[2]);
                let what = format!("{a:#x} + {b:#x}, {none:?} off, depth {depth}");
                let rbs: [GLuint; 2] = core::array::from_fn(|k| rb_of(4, formats[k], sizes[k]));
                let ds = depth.then(|| rb_of(4, GL_DEPTH24_STENCIL8, DEPTH_SIZE));
                let fb = fbo(&rbs, ds);
                draw_buffers(2, none);
                let on: Vec<GLenum> = (0..2).filter(|k| !none.contains(k)).map(|k| formats[k]).collect();
                let want = if mixes_half(&on, depth) { GL_FRAMEBUFFER_UNSUPPORTED } else { GL_FRAMEBUFFER_COMPLETE };
                assert_eq!(status(), want, "{what}");
                if want == GL_FRAMEBUFFER_COMPLETE {
                    /* enough for every draw; what is drawn is the walk's */
                    expect_layers((0..8).map(|_| inside((1, 1), BLACK)));
                    let before = refusals();
                    clear(BLACK);
                    // SAFETY: plain GL calls.
                    unsafe {
                        glFinish();
                        if depth {
                            glClearBufferfi(GL_DEPTH_STENCIL, 0, 1.0, 0);
                            glFinish();
                            glEnable(GL_DEPTH_TEST);
                        }
                        quad(prog);
                        glDisable(GL_DEPTH_TEST);
                        glFinish();
                    }
                    let e = err();
                    if e != GL_NO_ERROR || refusals() != before {
                        refused.push(format!("{what}: {e:#x}"));
                    }
                    clear_errors();
                    with_platform(|p| p.layers.clear());
                }
                // SAFETY: names made above.
                unsafe {
                    glDeleteFramebuffers(1, &fb);
                    glDeleteRenderbuffers(2, rbs.as_ptr());
                    if let Some(rb) = ds {
                        glDeleteRenderbuffers(1, &rb);
                    }
                }
            }
        }
        assert!(refused.is_empty(), "{} complete lists are refused:\n{}", refused.len(), refused.join("\n"));
    });
}
