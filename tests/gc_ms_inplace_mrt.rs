// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): the back end draws several
//! 4x colour targets of one draw straight into their own samples (issue #24,
//! `vivante::backend`'s `ms_in_place` and `owned_mrt`). One such target is
//! tests/gc_ms_inplace_draw.rs, whose header says what the images are and why
//! the GL core's draws get them through the table's `draw` hook. What is
//! checked:
//!
//! - two and four targets: each is drawn at its own address with its own
//!   padded row of samples and both SUPER_TILED bits, with no OVERWRITE, no
//!   scratch, no slot and no resolve; each holds its own output's samples,
//!   which a later stream draws on from and the averaged read gives back;
//! - a 4x depth/stencil renderbuffer beside them is drawn in its own storage,
//!   with the early depth test off as for one target;
//! - a draw buffer set to GL_NONE, in the middle or first, is no target;
//! - glClearBufferfv clears the samples of its own target only;
//! - a draw that differs from the one before in a later target's address, or
//!   in its targets being single-sampled, writes that target's words again;
//! - targets of different sizes, one image on two draw buffers, and a
//!   half-float target beside one of samples are refused, and nothing of the
//!   draw reaches the GPU.
//!
//! The words are Mesa's (etnaviv_state.c); no board has run a draw with the
//! bank's SUPER_TILED bits yet, and what the part draws with them is a
//! board's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_inplace_mrt
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use core::ffi::c_void;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use yakogl::backend::{
    g_backend, read_texels, GlesDraw, GlesTextureBind, TexelRect, GLES_MAX_TARGETS, GLES_SURF_RGBA16F,
    GLES_SURF_RGBA8888, GLES_TEXBIND_OWNED_MS, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D_MS, HOST_DRAW_TARGETS,
};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::glClearBufferfv;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA;
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::regs::*;
use yakogl::vivante::{ms_colour, msaa_fbo};

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
#[allow(dead_code)]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the draw hook: colour targets replaced by images of samples --------- */

/// What the hook puts in the place of a colour target.
#[derive(Clone, Copy)]
struct Image {
    /// The GL core's storage it stands for.
    from: u64,
    gpu: u64,
    format: u8,
}

/// What the hook does to a draw on its way into the back end.
struct Swap {
    /// The table's own `draw` (the model's recorder), which the hook calls.
    inner: unsafe extern "C" fn(*const GlesDraw) -> i32,
    images: Vec<Image>,
}

static SWAP: Mutex<Option<Swap>> = Mutex::new(None);

unsafe extern "C" fn swapped_draw(draw: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes one live draw.
    let mut d = unsafe { *draw };
    let inner = {
        let g = SWAP.lock().unwrap_or_else(|e| e.into_inner());
        let s = g.as_ref().expect("the hook is installed with its state");
        let n = usize::from(d.num_targets.max(1)).min(GLES_MAX_TARGETS);
        for slot in 0..n {
            let from = if slot == 0 { d.target_gpu } else { d.targets[slot].gpu };
            let Some(to) = s.images.iter().find(|i| i.from == from && from != 0) else { continue };
            d.targets[slot].gpu = to.gpu;
            d.targets[slot].format = to.format;
            d.target_tiled |= 1 << slot;
            if slot == 0 {
                d.target_gpu = to.gpu;
                d.target_format = to.format;
                d.target_cpu = core::ptr::null_mut();
            }
        }
        s.inner
    };
    // SAFETY: a copy of the GL core's draw, live for the call.
    unsafe { inner(&d) }
}

/// Run `case` with the hook in front of the table [`on_gc7000`] installs and
/// with four draw buffers.
fn with_hook(case: impl FnOnce()) {
    on_gc7000(|| {
        HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
        assert_eq!(geti(GL_MAX_DRAW_BUFFERS), 4);
        // SAFETY: the model's lock serialises the tests; the table is a
        // static of plain data, copied bitwise and leaked.
        unsafe {
            let mut t = core::ptr::read(g_backend);
            let inner = t.draw.expect("the table draws");
            *SWAP.lock().unwrap_or_else(|e| e.into_inner()) = Some(Swap { inner, images: Vec::new() });
            t.draw = Some(swapped_draw);
            g_backend = Box::leak(Box::new(t));
        }
        case();
    });
}

fn swap_in(from: u64, gpu: u64, format: u8) {
    SWAP.lock().unwrap().as_mut().unwrap().images.push(Image { from, gpu, format });
}

/// The layout of a `SIZE` x `SIZE` image of samples.
fn samples_layout() -> ms_colour::Layout {
    ms_colour::layout_of(SIZE, SIZE, GLES_SURF_RGBA8888).expect("a layout of samples")
}

/// A `w` x `h` image of samples, every byte [`SENTINEL`], in the place of the
/// colour target at `from`; its address.
fn sample_image(from: u64, w: u32, h: u32) -> u64 {
    /* the back end's data heap */
    const HEAP: u64 = 0x4000_0000;
    let l = ms_colour::layout_of(w, h, GLES_SURF_RGBA8888).expect("a layout of samples");
    let mut mem = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc_aligned(HEAP, l.bytes as usize, l.align, OSAL_MEM_DATA, &mut mem), 0, "the image");
    with_platform(|p| bytes(p, mem.gpu, l.bytes as usize).fill(SENTINEL));
    swap_in(from, mem.gpu, GLES_SURF_RGBA8888);
    mem.gpu
}

/* ---- framebuffers and draws ----------------------------------------------- */

/// Every output's colour, as drawn and as read.
const COLOURS: [[f32; 4]; 4] = [RED, GREEN, BLUE, [1.0, 1.0, 0.0, 1.0]];
const OTHERS: [[f32; 4]; 4] = [[0.0, 1.0, 1.0, 1.0], [1.0, 0.0, 1.0, 1.0], [1.0; 4], RED];

/// A 4x RGBA8 renderbuffer whose storage the hook replaces by an image of
/// samples, and the image's address.
fn image_rb() -> (GLuint, u64) {
    let (e, rb) = storage(4, GL_RGBA8);
    assert_eq!(e, GL_NO_ERROR);
    (rb, sample_image(rb_gpu(rb), SIZE, SIZE))
}

/// A bound framebuffer of the colour renderbuffers `rbs`, every draw buffer
/// on but those in `none`, and a depth/stencil renderbuffer when given.
fn fbo(rbs: &[GLuint], none: &[usize], depth: Option<GLuint>) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls on names this test made; `bufs` is a list of
    // its own length.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let mut bufs = Vec::new();
        for (k, &rb) in rbs.iter().enumerate() {
            let at = GL_COLOR_ATTACHMENT0 + k as GLenum;
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, rb);
            bufs.push(if none.contains(&k) { GL_NONE } else { at });
        }
        if let Some(rb) = depth {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR);
    fb
}

/// A whole-target draw that writes `colours[k]` to output `k` and leaves the
/// stream open; the GL error is the caller's to read.
fn draw_outputs(colours: &[[f32; 4]]) {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    let (mut outs, mut body) = (String::new(), String::new());
    for (k, [r, g, b, a]) in colours.iter().enumerate() {
        outs += &format!("layout(location = {k}) out vec4 o{k};\n");
        body += &format!("  o{k} = vec4({r:?}, {g:?}, {b:?}, {a:?});\n");
    }
    let fs = format!("#version 300 es\nprecision highp float;\n{outs}void main() {{\n{body}}}\n");
    // SAFETY: plain GL calls; the quad is a static.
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
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

/* ---- what came of them ------------------------------------------------------ */

/// R,G,B,A as the pixel engine stores it in an RGBA8888 target: B,G,R,A.
fn stored([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    [b, g, r, a]
}

/// Sample (`sx`, `sy`) of the `SIZE` x `SIZE` image at `gpu`.
fn sample_at(gpu: u64, sx: u32, sy: u32) -> [u8; 4] {
    let off = layout::offset(Layout::SuperTiled, sx, sy, ms_colour::BPP, samples_layout().pitch) as u64;
    with_platform(|p| <[u8; 4]>::try_from(&*bytes(p, gpu + off, 4)).unwrap())
}

/// Every sample of the image at `gpu` holds the bytes `want`.
fn assert_samples(gpu: u64, want: [u8; 4], what: &str) {
    for (sx, sy) in (0..2 * SIZE).flat_map(|y| (0..2 * SIZE).map(move |x| (x, y))) {
        assert_eq!(sample_at(gpu, sx, sy), want, "{what}: sample ({sx},{sy})");
    }
}

/// The targets of the draws the model made since `mark`, after a finish.
fn targets_since(mark: usize) -> Vec<Vec<Target>> {
    let _ = kicked();
    with_platform(|p| {
        assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors);
        assert!(p.layers.is_empty(), "{} queued layers were not drawn", p.layers.len());
        p.target_draws[mark..].to_vec()
    })
}

fn target_mark() -> usize {
    let _ = kicked();
    with_platform(|p| p.target_draws.len())
}

/// The target a whole-mask draw has for the image at `gpu`.
fn in_samples(gpu: u64) -> Target {
    Target {
        addr: gpu,
        stride: samples_layout().pitch,
        layout: Layout::SuperTiled,
        format: GC_PE_FORMAT_A8R8G8B8,
        mask: 0xf,
    }
}

fn whole(images: &[u64]) -> Vec<Target> {
    images.iter().map(|&i| in_samples(i)).collect()
}

/// Every value written to `reg`.
fn written(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

/// `reg` was written, and every value passes `ok`.
fn every(w: &[(u32, u32)], reg: u32, what: &str, ok: impl Fn(u32) -> bool) {
    let v = written(w, reg);
    assert!(!v.is_empty() && v.iter().all(|v| ok(*v)), "{what}: {v:x?}");
}

/// The words of 4x draws in place into `n` targets, and nothing of a scratch.
fn assert_words(w: &[(u32, u32)], n: usize) {
    let both = GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW;
    every(w, GC_PE_COLOR_FORMAT, "target 0: super-tiled, no OVERWRITE", |v| {
        v & both == both && v & GC_PE_COLOR_FORMAT_OVERWRITE == 0
    });
    let pitch = samples_layout().pitch;
    for rt in 1..n as u32 {
        /* Mesa's literal bits (etnaviv_state.c:332, :336) */
        let want = rt_config_stride(pitch) | rt_config_format(GC_PE_FORMAT_A8R8G8B8) | 0x1000_0000 | 0x0400_0000;
        every(w, pe_rt_config_8(rt), "RT_CONFIG", |v| v == want);
        every(w, pe_halti5_rt_colormask(rt), "no OVERWRITE on a multisampled target", |v| {
            v & GC_PE_HALTI5_RT_COLORMASK_OVERWRITE == 0
        });
    }
    every(w, GC_GL_MULTI_SAMPLE_CONFIG, "4x", |v| v & 3 == GC_MSAA_SAMPLES_4X);
    every(w, GC_PE_LOGIC_OP, "SINGLE_BUFFER 2", |v| v & pe_logic_op_single_buffer(3) == pe_logic_op_single_buffer(2));
    assert!(written(w, GC_RS_KICKER).is_empty(), "no resolve engine job");
    assert_eq!(msaa_fbo::slots(), 0, "no kept-sample slot");
}

/// The image at `gpu` read back averaged: R,B-swapped bytes, row by row.
fn averaged(gpu: u64) -> Vec<[u8; 4]> {
    let bind = GlesTextureBind {
        format: GLES_TEXFMT_RGBA8,
        type_: GLES_TEXTYPE_2D_MS,
        layers: 1,
        mip_levels: 1,
        base_gpu: gpu,
        width: SIZE,
        height: SIZE,
        bytes: samples_layout().bytes,
        owned: GLES_TEXBIND_OWNED_MS,
        ..GlesTextureBind::ZERO
    };
    let r = TexelRect { x: 0, y: 0, w: SIZE, h: SIZE, ..Default::default() };
    let mut out = vec![0xeeu8; (SIZE * SIZE * 4) as usize];
    // SAFETY: `SIZE` rows of `SIZE` pixels, `SIZE * 4` bytes apart.
    assert!(unsafe { read_texels(&bind, &r, out.as_mut_ptr(), SIZE * 4) }, "the averaged read");
    out.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

/* ---- the tests ---------------------------------------------------------------- */

/// `n` targets: one draw over all of them, then in a later stream one over
/// the right half, whose edge splits pixel column 8.
fn several(n: usize) {
    with_hook(|| {
        let (rbs, images): (Vec<_>, Vec<_>) = (0..n).map(|_| image_rb()).unzip();
        fbo(&rbs, &[], None);
        let rows = |rb: &GLuint| with_platform(|p| bytes(p, rb_gpu(*rb), (SIZE * SIZE * 4) as usize).to_vec());
        let before: Vec<_> = rbs.iter().map(rows).collect();
        let (refused, mark, at) = (gc_refused_draws(), kicked(), target_mark());

        expect_layers((0..n).map(|k| all(bytes8(COLOURS[k]))));
        draw_outputs(&COLOURS[..n]);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(targets_since(at), [whole(&images)], "one draw, every target its own image");
        for (k, &image) in images.iter().enumerate() {
            assert_samples(image, stored(bytes8(COLOURS[k])), &format!("target {k} of {n}"));
        }

        /* a later stream draws on from the samples, with no reload */
        expect_layers((0..n).map(|k| right_half_edge(bytes8(OTHERS[k]))));
        draw_outputs(&OTHERS[..n]);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(targets_since(at), [whole(&images), whole(&images)], "two draws and no other");
        assert_eq!(kicked(), mark + 2, "two streams");
        assert_eq!(gc_refused_draws(), refused);
        assert_words(&kicks_since(mark), n);

        for (k, &image) in images.iter().enumerate() {
            let (first, second) = (bytes8(COLOURS[k]), bytes8(OTHERS[k]));
            let px = averaged(image);
            for y in 0..SIZE {
                let at = |x: u32| px[(y * SIZE + x) as usize];
                assert_eq!((at(7), at(9)), (stored(first), stored(second)), "target {k} of {n}, row {y}");
                let half: [u8; 4] =
                    core::array::from_fn(|c| (u16::from(first[c]) + u16::from(second[c])).div_ceil(2) as u8);
                assert!(near(at(8), stored(half)), "target {k} of {n}: pixel (8,{y}) is {:?}", at(8));
            }
        }
        let after: Vec<_> = rbs.iter().map(rows).collect();
        assert_eq!(after, before, "nothing is written to the renderbuffers' linear rows");
    });
}

#[test]
fn two_targets_are_drawn_in_their_own_samples() {
    several(2);
}

#[test]
fn four_targets_are_drawn_in_their_own_samples() {
    several(4);
}

/// The clear (a quad over every target) and a depth-tested draw.
fn with_depth(n: usize) {
    with_hook(|| {
        let (rbs, images): (Vec<_>, Vec<_>) = (0..n).map(|_| image_rb()).unzip();
        let (e, depth) = storage(4, GL_DEPTH24_STENCIL8);
        assert_eq!(e, GL_NO_ERROR);
        fbo(&rbs, &[], Some(depth));
        let (mark, at) = (kicked(), target_mark());

        expect_layers((0..n).map(|_| all(BLACK8)).chain((0..n).map(|k| all(bytes8(COLOURS[k])))));
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
        }
        clear(BLACK);
        draw_outputs(&COLOURS[..n]);
        // SAFETY: a plain GL call.
        unsafe { glDisable(GL_DEPTH_TEST) };
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(targets_since(at), [whole(&images), whole(&images)], "the clear's quad and the draw");
        for (k, &image) in images.iter().enumerate() {
            assert_samples(image, stored(bytes8(COLOURS[k])), &format!("target {k} of {n}"));
        }

        let w = kicks_since(mark);
        assert_words(&w, n);
        assert_depth_drawn_in(&w, &[rb_gpu(depth)], "several 4x targets in place");
        every(&w, GC_PE_DEPTH_CONFIG, "super-tiled depth, the early test off", |v| {
            v & GC_PE_DEPTH_SUPER_TILED != 0 && v & GC_PE_DEPTH_EARLY_Z == 0
        });
        every(&w, GC_PE_DEPTH_STRIDE, "a row of samples", |v| v == samples_layout().pitch);
        every(&w, GC_RA_EARLY_DEPTH, "LATE_DEPTH_MSAA", |v| v & RA_EARLY_DEPTH_LATE_DEPTH_MSAA != 0);
    });
}

#[test]
fn a_4x_depth_renderbuffer_beside_two_targets_is_drawn_in_its_own_storage() {
    with_depth(2);
}

#[test]
fn a_4x_depth_renderbuffer_beside_four_targets_is_drawn_in_its_own_storage() {
    with_depth(4);
}

#[test]
fn a_draw_buffer_set_to_none_is_no_target() {
    for none in [1, 0] {
        with_hook(|| {
            let (rbs, images): (Vec<_>, Vec<_>) = (0..3).map(|_| image_rb()).unzip();
            fbo(&rbs, &[none], None);
            let on: Vec<usize> = (0..3).filter(|k| *k != none).collect();
            let (mark, at) = (kicked(), target_mark());
            expect_layers(on.iter().map(|&k| all(bytes8(COLOURS[k]))));
            draw_outputs(&COLOURS[..3]);
            assert_eq!(err(), GL_NO_ERROR);
            let drawn: Vec<u64> = on.iter().map(|&k| images[k]).collect();
            assert_eq!(targets_since(at), [whole(&drawn)], "draw buffer {none} is GL_NONE");
            assert_words(&kicks_since(mark), 2);
            for &k in &on {
                assert_samples(images[k], stored(bytes8(COLOURS[k])), &format!("target {k}, {none} off"));
            }
            assert_samples(images[none], [SENTINEL; 4], "the image of the draw buffer that is off");
        });
    }
}

#[test]
fn a_clear_of_one_draw_buffer_clears_its_own_samples_only() {
    with_hook(|| {
        let (rbs, images): (Vec<_>, Vec<_>) = (0..2).map(|_| image_rb()).unzip();
        fbo(&rbs, &[], None);
        let mark = kicked();
        expect_layers([all(bytes8(GREEN))]);
        // SAFETY: four floats in.
        unsafe { glClearBufferfv(GL_COLOR, 1, GREEN.as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR);
        assert_words(&kicks_since(mark), 2);
        assert_samples(images[1], stored(bytes8(GREEN)), "the draw buffer cleared");
        assert_samples(images[0], [SENTINEL; 4], "the other one");
    });
}

/// The state the back end skips when it did not change must not hide a later
/// target's address or mode.
#[test]
fn a_change_of_a_later_target_alone_is_written() {
    with_hook(|| {
        let ((a, ia), (b, ib), (c, ic)) = (image_rb(), image_rb(), image_rb());
        let (first, second) = (fbo(&[a, b], &[], None), fbo(&[a, c], &[], None));
        let (mark, at) = (kicked(), target_mark());
        expect_layers([&COLOURS[0], &COLOURS[1], &COLOURS[0], &COLOURS[1]].map(|c| all(bytes8(*c))));
        for fb in [first, second] {
            bind(fb);
            draw_outputs(&COLOURS[..2]);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(targets_since(at), [whole(&[ia, ib]), whole(&[ia, ic])], "target 1's address follows the draw");
        assert_eq!(kicked(), mark + 1, "both in one stream");

        /* single-sampled targets after them: a stream of their own, TILED */
        let singles = [(); 2].map(|()| storage(0, GL_RGBA8).1);
        fbo(&singles, &[], None);
        with_platform(|p| p.single_sampled = true);
        let (mark, at) = (kicked(), target_mark());
        expect_layers([&COLOURS[0], &COLOURS[1], &COLOURS[2], &COLOURS[3]].map(|c| all(bytes8(*c))));
        bind(first);
        draw_outputs(&COLOURS[..2]);
        fbo(&singles, &[], None);
        draw_outputs(&COLOURS[2..]);
        assert_eq!(err(), GL_NO_ERROR);
        let draws = targets_since(at);
        assert_eq!(draws.len(), 2);
        assert_eq!(draws[0], whole(&[ia, ib]));
        let got: Vec<_> = draws[1].iter().map(|t| (t.addr, t.layout)).collect();
        assert_eq!(got, singles.map(|rb| (rb_gpu(rb), Layout::Tiled)), "no target keeps a SUPER_TILED bit");
        assert_eq!(kicked(), mark + 2, "the single-sampled draw starts a stream");
    });
}

/// A draw into the bound framebuffer is refused, and none of it reaches the
/// GPU.
fn assert_refused(what: &str) {
    let (refused, at) = (gc_refused_draws(), target_mark());
    draw_outputs(&COLOURS[..2]);
    assert_eq!(gc_refused_draws(), refused + 1, "{what}: refused");
    assert_ne!(err(), GL_NO_ERROR, "{what}: the GL core reports it");
    assert!(targets_since(at).is_empty(), "{what}: nothing reaches the GPU");
}

#[test]
fn lists_that_cannot_be_drawn_in_place_are_still_refused() {
    with_hook(|| {
        with_platform(|p| p.single_sampled = true);
        let (a, ia) = image_rb();

        /* a smaller second image */
        let small = framebuffer_sized(4, SIZE, SIZE / 2).colour;
        sample_image(rb_gpu(small), SIZE, SIZE / 2);
        fbo(&[a, small], &[], None);
        assert_refused("two sizes");

        /* the first target's image again */
        let (e, again) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        swap_in(rb_gpu(again), ia, GLES_SURF_RGBA8888);
        fbo(&[a, again], &[], None);
        assert_refused("one image twice");

        /* an owned half-float target, one sample a pixel, second and first */
        let (e, half) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        let (_, rows) = image_rb();
        swap_in(rb_gpu(half), rows, GLES_SURF_RGBA16F);
        fbo(&[a, half], &[], None);
        assert_refused("a half-float target second");
        fbo(&[half, a], &[], None);
        assert_refused("a half-float target first");
        assert_samples(ia, [SENTINEL; 4], "the image of samples in every list");
    });
}
