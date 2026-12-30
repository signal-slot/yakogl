// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): the CPU reads the exact 24-bit depth of a depth texture
//! out of its owned SUPER_TILED D24S8 storage (`vivante::owned`, issue #24,
//! docs/notes/gc-tiled-storage.md), and no CPU resolve runs for it.
//!
//! glmark2 shadow's shape on the real GL core and Vivante back end over the
//! stand-in OSAL of `gc_scenes.rs`: a depth pass into a depth texture, then a
//! draw that samples it in the window, plain and with each kind of
//! GL_TEXTURE_COMPARE_FUNC. The stand-in GPU writes no texel, so the test
//! puts a distinct D24S8 word at every texel's super-tiled place after the
//! depth pass, as the pixel engine would have. After the sampling draw
//!
//! - the draw was taken (no GL error, nothing refused);
//! - the back end's `depth_resolve` was never called;
//! - `read_texels` gives `unorm24_depth` of every word bit for bit, and its
//!   stencil byte;
//! - the storage holds the same words.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_depth_exact_readers
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use core::ffi::c_void;
use gc_scenes::*;
use yakogl::backend::{
    read_texels, GlesTextureBind, TexelAspect, TexelRect, GLES_TEXBIND_OWNED_DEPTH, GLES_TEXFMT_D24S8,
    GLES_TEXFMT_R32F, GLES_TEXTYPE_2D,
};
use yakogl::ds_retention::unorm24_depth;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlTexture};
use yakogl::gl::framebuffer::glBindFramebuffer;
use yakogl::gl::names;
use yakogl::gl::state::{glClear, glColorMask, glViewport};
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::layout::{depth_offset, Layout};
use yakogl::vivante::owned;

/// 64-aligned in neither axis: the level is padded to 128 x 128 words.
const W: u32 = 100;
const H: u32 = 70;

/// A distinct depth for every texel, and a stencil.
fn pattern(x: u32, y: u32) -> u32 {
    let d = (x.wrapping_mul(0x9e37).wrapping_add(y.wrapping_mul(0x1_0f3b)).wrapping_add(0x1234)) & 0xff_ffff;
    d << 8 | ((x ^ y) & 0xff)
}

fn record(name: GLuint) -> &'static GlTexture {
    let c = context::current().expect("a context");
    let slot = names::slot_of(c, names::Kind::Texture, name).expect("a texture name");
    c.texture_object(slot).expect("a texture object")
}

/// The words of texture `name`'s allocation.
fn storage(name: GLuint) -> &'static mut [u32] {
    let t = record(name);
    // SAFETY: the texture's live, page-aligned CPU mapping; the stand-in GPU never writes it.
    unsafe { core::slice::from_raw_parts_mut(t.mem.cpu as *mut u32, t.mem.size / 4) }
}

/// Every texel of `name` read through `read_texels` in `aspect`'s form.
fn read(name: GLuint, aspect: TexelAspect) -> Vec<u8> {
    let t = record(name);
    let b = GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: t.mem.gpu,
        cpu: t.mem.cpu as *const c_void,
        width: W,
        height: H,
        bytes: t.mem.size as u32,
        mip_levels: 1,
        owned: GLES_TEXBIND_OWNED_DEPTH,
        ..GlesTextureBind::ZERO
    };
    let row = W * owned::depth_texel_bytes(aspect);
    let mut got = vec![0u8; (row * H) as usize];
    let r = TexelRect { level: 0, layer: 0, x: 0, y: 0, w: W, h: H, aspect };
    // SAFETY: `got` holds H rows of `row` bytes; `b` names live storage.
    unsafe { read_texels(&b, &r, got.as_mut_ptr(), row) };
    got
}

/// The depth pass, the words, the sampling draw under `func`
/// (GL_TEXTURE_COMPARE_FUNC; `None`: no compare mode), and the reads.
fn case(func: Option<GLenum>) {
    let layout = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_D24S8, W, H, 1, 1).expect("an owned depth layout");
    assert!(layout.is_super_tiled());
    let tex = depth_texture(W, H);
    let fbo = framebuffer(None, Depth::Texture(tex), W, H);
    let depth_prog = program(MODEL_VS, FLAT_FS, &[]);
    let ground_prog = program(QUAD_VS, GROUND_FS, &[("ShadowMap", 0)]);
    let (model, ground) = (model_vbo(), quad_vbo());
    let (refused, resolves) = (gc_refused_draws(), snapshot().resolves);

    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glColorMask(0, 0, 0, 0);
        glClear(GL_DEPTH_BUFFER_BIT);
    }
    draw(depth_prog, model, GL_TRIANGLES, 96);
    for y in 0..H {
        for x in 0..W {
            let at = depth_offset(Layout::SuperTiled, x, y, 4, layout.level[0].pitch);
            storage(tex)[at / 4] = pattern(x, y);
        }
    }
    let words = storage(tex).to_vec();

    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, CANVAS_W as GLsizei, CANVAS_H as GLsizei);
        glColorMask(1, 1, 1, 1);
        glBindTexture(GL_TEXTURE_2D, tex);
        if let Some(f) = func {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_FUNC, f as GLint);
        }
    }
    bind(GL_TEXTURE0, tex);
    draw(ground_prog, ground, GL_TRIANGLE_STRIP, 4);
    no_error("the sampling draw");
    assert_eq!(gc_refused_draws(), refused, "{func:?}: a draw was refused");

    let depth = read(tex, TexelAspect::Depth);
    let stencil = read(tex, TexelAspect::Stencil);
    for y in 0..H {
        for x in 0..W {
            let (i, word) = ((y * W + x) as usize, pattern(x, y));
            let got = u32::from_le_bytes(depth[4 * i..4 * i + 4].try_into().unwrap());
            assert_eq!(got, unorm24_depth(word >> 8).to_bits(), "{func:?}: depth ({x}, {y})");
            assert_eq!(stencil[i], word as u8, "{func:?}: stencil ({x}, {y})");
        }
    }
    assert_eq!(snapshot().resolves, resolves, "{func:?}: a CPU resolve ran");
    assert!(storage(tex) == words.as_slice(), "{func:?}: the storage changed");
}

#[test]
fn an_owned_depth_texture_reads_back_exactly_without_a_resolve() {
    for func in [None, Some(GL_LESS), Some(GL_LEQUAL), Some(GL_NOTEQUAL), Some(GL_ALWAYS)] {
        run(Gpu::Done, || {
            case(func);
            Box::new(|| {})
        });
    }
}
