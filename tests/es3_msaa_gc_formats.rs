// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 4x framebuffer objects of each colour-renderable sized format on the
//! GC7000UL (i.MX8MP), through the GL API into the Vivante back end, on the
//! host (item gc-msaa-formats-tests; GPU model of
//! `tests/common/gc_msaa_model.rs`, see its module doc).
//!
//! For RGBA8, RGB8, RGB565, RGBA4, RGB5_A1, RGB10_A2 and SRGB8_ALPHA8: the
//! storage at 4 samples succeeds and reads back 4, the framebuffer is
//! complete, a clear and a draw of a known colour reach the back end at
//! `samples` 4 and are resolved by a blit into a 1x framebuffer of the same
//! format, which reads back the colour within the format's precision. The
//! integer formats report no sample counts and refuse multisample storage, as
//! the GL core decides (`src/gl/msaa.rs`).
//!
//! What the back end keeps in each case is pinned: every one of these
//! formats is stored as RGBA8888 (or the sRGB bytes) by the GL core, so each
//! renderbuffer's storage is the image of its samples, drawn in place, and
//! the resolve blit is the RS 2x2 downsample as A8R8G8B8 (no scratch, and no
//! resolve where a job ends). RGB10_A2 is its
//! own 10/10/10/2 surface at one sample, which the RS has no resolve row for;
//! with 4 samples it is RGBA8888 (`rgb10a2_keeps_its_samples_as_rgba8888`,
//! tests/gc_ms_rgb10a2.rs). The
//! board-unverified part is the same as in es3_msaa_gc.rs: the GPU model
//! stands in for the PE and the RS.
//!
//! SRGB8_ALPHA8 is read as B,G,R,A like RGBA8
//! (the back end stores it A8R8G8B8), so red reads back red
//! (`srgb_red_reads_back_as_red`); the other sRGB tests draw green, which a
//! red/blue swap leaves alone. Every test needs `msaa-fbo`; without it the
//! file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_formats
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![allow(dead_code)]
#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::types::*;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::draw;
use gc_msaa_gl::*;

/* ---- GL helpers ------------------------------------------------------------ */

/* ---- the formats -------------------------------------------------------------- */

/// Each colour-renderable sized format, the surface the GL core stores it in
/// (`GlesDraw::targets[0].1`), and the per-channel tolerance of its
/// precision in 8-bit steps, R,G,B,A: one step of the format's own channel
/// (`ceil(255 / (2^bits - 1))`, 9 for 5 bits, 5 for 6, 17 for 4, 85 for the
/// 2-bit alpha, 255 for the 1-bit alpha), at least 1 for the RS's rounding of
/// an average (es3_msaa_gc.rs `near`).
const FORMATS: [(GLenum, &str, u8, [u8; 4]); 7] = [
    (GL_RGBA8, "RGBA8", GLES_SURF_RGBA8888, [1, 1, 1, 1]),
    (GL_RGB8, "RGB8", GLES_SURF_RGBA8888, [1, 1, 1, 0]),
    (GL_RGB565, "RGB565", GLES_SURF_RGBA8888, [9, 5, 9, 0]),
    (GL_RGBA4, "RGBA4", GLES_SURF_RGBA8888, [17, 17, 17, 17]),
    (GL_RGB5_A1, "RGB5_A1", GLES_SURF_RGBA8888, [9, 9, 9, 255]),
    (GL_SRGB8_ALPHA8, "SRGB8_ALPHA8", GLES_SURF_SRGB8_A8, [1, 1, 1, 1]),
    (GL_RGB10_A2, "RGB10_A2", GLES_SURF_RGBA8888, [1, 1, 1, 85]),
];

/// The colour a format's tests draw, float and bytes: red, but green for
/// sRGB8_ALPHA8, which is symmetric under a red/blue swap (see
/// [`srgb_red_reads_back_as_red`]).
fn colour_of(f: GLenum) -> ([f32; 4], [u8; 4]) {
    if f == GL_SRGB8_ALPHA8 {
        ([0.0, 1.0, 0.0, 1.0], [0, 255, 0, 255])
    } else {
        (RED, RED8)
    }
}

/// A resolve blit of `read` (the whole target) into a fresh 1x framebuffer of
/// `format`; the GL error and the target, left bound as the read framebuffer.
fn resolve_into(read: &Fbo, format: GLenum) -> (GLenum, Fbo) {
    let dst = framebuffer_of(0, format, None).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    (e, dst)
}

fn within(got: [u8; 4], want: [u8; 4], step: [u8; 4]) -> bool {
    (0..4).all(|i| got[i].abs_diff(want[i]) <= step[i])
}

/// The expected readback of `rgba` in a format: alpha is 1 where the format
/// has none (RGB8, RGB565), and the readback is the format's own precision.
fn expected(name: &str, rgba: [u8; 4]) -> [u8; 4] {
    match name {
        "RGB8" | "RGB565" => [rgba[0], rgba[1], rgba[2], 255],
        _ => rgba,
    }
}

/// The count 4 for every format, and the storage keeps it: the renderbuffer
/// reads back 4 samples, the framebuffer is complete (`framebuffer_of` checks
/// it) and reports 4 samples and one sample buffer.
#[test]
fn every_format_keeps_four_samples() {
    on_gc7000(|| {
        for (f, name, _, _) in FORMATS {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 1, "{name}");
            assert_eq!(internalformat(f, GL_SAMPLES), 4, "{name}");
            let (e, rb) = storage(4, f);
            assert_eq!(e, GL_NO_ERROR, "{name}: 4 samples are legal storage");
            assert_eq!(rb_samples(rb), 4, "{name}");
            let fbo = framebuffer_of(4, f, None).unwrap_or_else(|e| panic!("{name}: {e:#x}"));
            assert_eq!(rb_samples(fbo.colour), 4, "{name}");
            assert_eq!((geti(GL_SAMPLE_BUFFERS), geti(GL_SAMPLES)), (1, 4), "{name}");
        }
    });
}

/// A clear then a draw of a known colour into a 4x FBO of each format, then
/// the resolve blit into a 1x FBO of the same format: the draw reaches the
/// back end at `samples` 4 on the surface named in [`FORMATS`], into the
/// renderbuffer's own samples; the job ends in no resolve, the blit is the
/// RS's one 2x2 downsample, as A8R8G8B8, and the colour reads back.
#[test]
fn every_format_draws_four_samples_and_resolves() {
    on_gc7000(|| {
        let a8r8g8b8 = yakogl::msaa_hw::gc::rs_config_resolve(yakogl::msaa_hw::gc::RS_FORMAT_A8R8G8B8);
        for (f, name, surf, step) in FORMATS {
            let fbo = framebuffer_of(4, f, None).unwrap_or_else(|e| panic!("{name}: {e:#x}"));
            let own = samples_of(fbo.colour);
            let (m, r) = (kicked(), resolves());
            let (c, c8) = colour_of(f);
            with_platform(|p| p.layers.extend([all(BLACK8), all(c8)]));
            clear(BLACK);
            let s = draw(c);
            assert_eq!((s.samples, s.targets.len(), s.targets[0].1), (4, 1, surf), "{name}");
            assert_in_place(&s, own, name);
            assert!(!downsamples(&kicks_since(m)), "{name}: the job does not end in a resolve");
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "{name}: no scratch for the 4x target");
            let m = kicked();
            let (e, _dst) = resolve_into(&fbo, f);
            assert_eq!(e, GL_NO_ERROR, "{name}");
            let w = kicks_since(m);
            let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
            let cfg: Vec<u32> = w.iter().filter(|(r, v)| *r == GC_RS_CONFIG && v & both == both).map(|w| w.1).collect();
            /* a format whose channels all have 8 bits is written straight
             * into the TILED destination; one stored wider than it is goes
             * through the temporary and the CPU's rounding to its bits */
            let straight = matches!(f, GL_RGBA8 | GL_RGB8 | GL_RG8 | GL_R8 | GL_SRGB8_ALPHA8);
            let tiled = if straight { GC_RS_DEST_TILED } else { 0 };
            assert_eq!(cfg, [a8r8g8b8 | tiled], "{name}: the blit is one downsample, as A8R8G8B8");
            let made = resolves_since(r);
            assert_eq!(made.len(), 1, "{name}: {made:x?}");
            assert_eq!(made[0].0, own, "{name}: the RS reads the storage");
            for x in [0, 8, 15] {
                let got = pixel(x);
                assert!(within(got, expected(name, c8), step), "{name} x={x}: {got:?}");
            }
            clear_errors();
        }
        with_platform(|p| assert!(p.layers.is_empty(), "every queued 4x draw was made"));
    });
}

/// A 4x RGB10_A2 framebuffer is drawn with its samples: the GL core stores
/// it as RGBA8888 (`framebuffer::renderbuffer_surf_format` of 4 samples, as
/// Mesa's etnaviv), so its storage is the image of its samples and the draw
/// goes straight into it. A single-sample one stays `GLES_SURF_RGB10_A2`.
#[test]
fn rgb10a2_keeps_its_samples_as_rgba8888() {
    on_gc7000(|| {
        let fbo = framebuffer_of(4, GL_RGB10_A2, None).unwrap_or_else(|e| panic!("RGB10_A2: {e:#x}"));
        let own = samples_of(fbo.colour);
        let (m, d) = (kicked(), ms_draws());
        with_platform(|p| p.layers.extend([all(BLACK8), all(RED8)]));
        clear(BLACK);
        let s = draw(RED);
        assert_eq!((s.samples, s.targets.len(), s.targets[0].1), (4, 1, GLES_SURF_RGBA8888));
        assert_in_place(&s, own, "RGB10_A2");
        assert_eq!(ms_draws_since(d), [own, own], "the clear and the draw at 4x, into the storage");
        assert!(!downsamples(&kicks_since(m)), "the job does not end in a resolve");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0);

        let _one = framebuffer_of(0, GL_RGB10_A2, None).unwrap_or_else(|e| panic!("RGB10_A2: {e:#x}"));
        let s = draw(RED);
        assert_eq!((s.samples.max(1), s.targets[0].1), (1, GLES_SURF_RGB10_A2));
    });
}

/// The same with a half-covered edge: the pixel the edge crosses averages
/// two red and two black samples in every format; interior and outside stay
/// exact.
#[test]
fn every_format_averages_a_half_covered_edge() {
    on_gc7000(|| {
        for (f, name, _, step) in FORMATS {
            let fbo = framebuffer_of(4, f, None).unwrap_or_else(|e| panic!("{name}: {e:#x}"));
            let (c, c8) = colour_of(f);
            with_platform(|p| p.layers.extend([all(BLACK8), left_half_edge(c8)]));
            clear(BLACK);
            assert_eq!(draw_left_of(HALF_EDGE_X, 0.5, c).samples, 4, "{name}");
            let (e, _dst) = resolve_into(&fbo, f);
            assert_eq!(e, GL_NO_ERROR, "{name}");
            assert!(within(pixel(3), expected(name, c8), step), "{name}: interior");
            assert!(within(pixel(13), expected(name, BLACK8), step), "{name}: outside");
            let edge = pixel(8);
            assert!(
                within(
                    edge,
                    expected(name, [c8[0] / 2 + c8[0] % 2, c8[1] / 2 + c8[1] % 2, c8[2] / 2 + c8[2] % 2, 255]),
                    step
                ),
                "{name}: edge {edge:?}"
            );
            clear_errors();
        }
    });
}

/// The integer formats have no sample counts and refuse multisample storage
/// at any count above 0 (ES 3.0 4.4.2.1, `GL_INVALID_OPERATION`); at 0 they
/// are plain storage. Pinned as the GL core does it today.
#[test]
fn integer_formats_report_no_samples_and_refuse_storage() {
    on_gc7000(|| {
        for (f, name) in [
            (GL_R8I, "R8I"),
            (GL_R8UI, "R8UI"),
            (GL_RG16UI, "RG16UI"),
            (GL_RGBA8I, "RGBA8I"),
            (GL_RGBA8UI, "RGBA8UI"),
            (GL_RGBA32I, "RGBA32I"),
            (GL_RGBA32UI, "RGBA32UI"),
            (GL_RGB10_A2UI, "RGB10_A2UI"),
        ] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 0, "{name}");
            for n in [1, 2, 4] {
                assert_eq!(storage(n, f).0, GL_INVALID_OPERATION, "{name} at {n}");
            }
        }
    });
}

/// Red drawn into a 4x SRGB8_ALPHA8 FBO and resolved into a 1x one.
fn srgb_red_resolved() -> [u8; 4] {
    let fbo = framebuffer_of(4, GL_SRGB8_ALPHA8, None).unwrap();
    with_platform(|p| p.layers.extend([all(BLACK8), all(RED8)]));
    clear(BLACK);
    assert_eq!(draw(RED).samples, 4);
    let (e, _dst) = resolve_into(&fbo, GL_SRGB8_ALPHA8);
    assert_eq!(e, GL_NO_ERROR);
    pixel(8)
}

/// Expected: red into a 4x SRGB8_ALPHA8 FBO reads back as red. Owner: the
/// GL core's read of an sRGB renderbuffer on a back end whose PE stores
/// B,G,R,A (`gl/blit.rs`, `gl/framebuffer.rs` read-back); or
/// the Vivante back end, if the board's PE stores the sRGB format R,G,B,A
/// after all (GC7000UL board check, es3-msaa-renderbuffers.md (f3)).
#[test]
fn srgb_red_reads_back_as_red() {
    on_gc7000(|| assert_eq!(srgb_red_resolved(), RED8));
}
