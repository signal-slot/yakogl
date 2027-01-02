// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): the cache upkeep of the
//! tiled storage the back end owns (issue #24,
//! docs/notes/gc-tiled-storage.md), on a stand-in platform whose CPU view
//! and device view are two copies of memory (tests/common/two_copy_gc.rs).
//!
//! - texels the GPU changed behind the CPU are read back as it left them
//!   (`read_texels` invalidates): RGBA8, RGBA16F, both planes of RGBA32F, and
//!   a D24S8 depth texture;
//! - after glGenerateMipmap of a chain the CPU filters (L8, LA8) the device
//!   view holds every level and layer (the chain is flushed);
//! - after glTexImage2D, and again after glTexSubImage2D, the device view
//!   holds the new texels (`write_texels` flushes).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_cache_upkeep
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

#[path = "common/two_copy_gc.rs"]
mod two_copy_gc;

use two_copy_gc::*;
use yakogl::backend::{
    read_texels, write_texels, GlesTextureBind, TexelAspect, TexelRect, GLES_TEXBIND_OWNED_DEPTH, GLES_TEXFMT_D24S8,
    GLES_TEXFMT_L8, GLES_TEXFMT_LA8, GLES_TEXFMT_R32F, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8,
    GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_CUBE,
};
use yakogl::gl::consts::*;
use yakogl::gl::state::{glGetError, glPixelStorei};
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::vivante::owned::{self, Kind, Layout};

/// `n` bytes that name `seed` and their place.
fn pattern(seed: u32, n: usize) -> Vec<u8> {
    (0..n as u32).map(|i| (i.wrapping_mul(2654435761).wrapping_add(seed.wrapping_mul(97)) >> 13) as u8).collect()
}

/// [`pattern`] as GL's upload keeps it: for half and single floats, values in
/// [1, 2), which no conversion changes.
fn gl_pattern(seed: u32, n: usize, data_type: GLenum) -> Vec<u8> {
    let raw = pattern(seed, n);
    match data_type {
        GL_HALF_FLOAT => {
            raw.chunks(2).flat_map(|c| (0x3c00 | (u16::from_le_bytes([c[0], c[1]]) & 0x3ff)).to_le_bytes()).collect()
        }
        GL_FLOAT => raw
            .chunks(4)
            .flat_map(|c| (0x3f80_0000 | (u32::from_le_bytes([c[0], c[1], c[2], c[3]]) & 0x7f_ffff)).to_le_bytes())
            .collect(),
        _ => raw,
    }
}

/// A binding of a fresh resource of `layout`'s bytes, as the GL core makes it.
fn bind(type_: u8, format: u8, w: u32, h: u32, layers: u16, layout: &Layout) -> GlesTextureBind {
    let m = alloc(layout.bytes as usize);
    GlesTextureBind {
        format,
        type_,
        layers,
        owned: 1,
        base_gpu: m.gpu,
        cpu: m.cpu as *const _,
        width: w,
        height: h,
        bytes: layout.bytes,
        mip_levels: layout.levels,
        ..GlesTextureBind::ZERO
    }
}

/// Rectangle `r` of `b`, `bpp` bytes a texel, rows packed.
fn read(b: &GlesTextureBind, r: &TexelRect, bpp: u32) -> Vec<u8> {
    let mut out = vec![0u8; (r.w * r.h * bpp) as usize];
    // SAFETY: `out` holds the rectangle's rows; the binding's CPU view is the resource.
    assert!(unsafe { read_texels(b, r, out.as_mut_ptr(), r.w * bpp) }, "read_texels");
    out
}

fn write(b: &GlesTextureBind, r: &TexelRect, texels: &[u8]) {
    let pitch = texels.len() as u32 / r.h;
    // SAFETY: `texels` holds the rectangle's rows; the binding's CPU view is the resource.
    unsafe { write_texels(b, r, texels.as_ptr(), pitch) };
}

/// The storage of a `w x h`, one-level 2D layout holding `texels`.
fn tiled(layout: &Layout, w: u32, h: u32, texels: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; layout.bytes as usize];
    owned::write_rect(layout, &mut out, 0, 0, 0, 0, w, h, texels, (w * layout.bpp) as usize);
    out
}

#[test]
fn colour_texels_the_gpu_changed_are_read_back() {
    on_gc7000(|| {
        let (w, h) = (24u32, 12u32);
        for (format, bpp) in [(GLES_TEXFMT_RGBA8, 4), (GLES_TEXFMT_RGBA16F, 8), (GLES_TEXFMT_RGBA32F, 16)] {
            let layout = owned::layout_of(GLES_TEXTYPE_2D, format, w, h, 1, 1).expect("an owned class");
            let b = bind(GLES_TEXTYPE_2D, format, w, h, 1, &layout);
            let whole = TexelRect { level: 0, layer: 0, x: 0, y: 0, w, h, ..Default::default() };
            let n = (w * h * bpp) as usize;
            let old = pattern(1, n);
            write(&b, &whole, &old);
            assert_eq!(read(&b, &whole, bpp), old, "{bpp} bytes a texel: before the GPU writes");

            /* a rectangle within one tile row, then the whole image */
            for (seed, r) in [(2, TexelRect { x: 3, y: 5, w: 6, h: 1, ..whole }), (3, whole)] {
                let new = pattern(seed, n);
                gpu_writes(b.base_gpu, &tiled(&layout, w, h, &new));
                let want: Vec<u8> = (r.y..r.y + r.h)
                    .flat_map(|y| {
                        let at = ((y * w + r.x) * bpp) as usize;
                        new[at..at + (r.w * bpp) as usize].to_vec()
                    })
                    .collect();
                let got = read(&b, &r, bpp);
                if bpp == 16 {
                    /* a texel's R,G are in plane 0, its B,A in plane 1 */
                    for (plane, half) in [(0, 0..8), (1, 8..16)] {
                        let of = |t: &[u8]| t.chunks(16).flat_map(|p| p[half.clone()].to_vec()).collect::<Vec<_>>();
                        assert_eq!(of(&got), of(&want), "RGBA32F, {}x{}: plane {plane}", r.w, r.h);
                    }
                }
                assert_eq!(got, want, "{bpp} bytes a texel, {}x{}: what the GPU wrote", r.w, r.h);
            }
        }
    });
}

#[test]
fn depth_the_gpu_changed_is_read_back() {
    on_gc7000(|| {
        let (w, h) = (80u32, 70u32);
        let layout = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_D24S8, w, h, 1, 1).expect("a depth layout");
        let b = GlesTextureBind {
            owned: GLES_TEXBIND_OWNED_DEPTH,
            ..bind(GLES_TEXTYPE_2D, GLES_TEXFMT_R32F, w, h, 1, &layout)
        };
        let whole = TexelRect { level: 0, layer: 0, x: 0, y: 0, w, h, aspect: TexelAspect::Depth };
        /* exact Z24 values */
        let depths = |seed: u32| -> Vec<u8> {
            (0..w * h).flat_map(|i| (((i * 7 + seed * 1009) % 257) as f32 / 256.0).to_le_bytes()).collect()
        };
        let stored = |texels: &[u8]| {
            let mut out = vec![0u8; layout.bytes as usize];
            owned::write_depth_rect(&layout, &mut out, 0, 0, 0, 0, w, h, TexelAspect::Depth, texels, w as usize * 4);
            out
        };
        /* the reference: the same words read from host memory */
        let expect = |storage: &[u8]| {
            let mut out = vec![0u8; (w * h * 4) as usize];
            owned::read_depth_rect(&layout, storage, 0, 0, 0, 0, w, h, TexelAspect::Depth, &mut out, w as usize * 4);
            out
        };
        write(&b, &whole, &depths(1));
        assert_eq!(read(&b, &whole, 4), expect(&stored(&depths(1))), "before the GPU writes");
        let new = stored(&depths(2));
        gpu_writes(b.base_gpu, &new);
        assert_eq!(read(&b, &whole, 4), expect(&new), "the depth the GPU wrote");
    });
}

#[test]
fn a_chain_the_cpu_made_is_in_the_device_view() {
    on_gc7000(|| {
        for (format, external, bpp, type_, kind, layers) in [
            (GLES_TEXFMT_L8, GL_LUMINANCE, 1usize, GLES_TEXTYPE_CUBE, Kind::Cube, 6u32),
            (GLES_TEXFMT_LA8, GL_LUMINANCE_ALPHA, 2, GLES_TEXTYPE_2D_ARRAY, Kind::Array2D, 3),
        ] {
            let (w, h, levels) = (16u32, 16u32, 5u8);
            let layout = owned::layout_of(type_, format, w, h, layers, levels).expect("an owned class");
            assert_eq!(layout.kind, kind);
            let mut level0 = Vec::new();
            /* what the storage must hold, built beside it in host memory */
            let mut want = vec![0u8; layout.bytes as usize];
            for layer in 0..layers {
                let mut level = pattern(layer + 1, (w * h) as usize * bpp);
                level0.extend_from_slice(&level);
                owned::write_rect(&layout, &mut want, 0, layer, 0, 0, w, h, &level, w as usize * bpp);
                for l in 1..levels {
                    /* the 2x2 box, round half up; every level here halves both sides */
                    let s = (w >> (l - 1)) as usize;
                    let d = s / 2;
                    let mut next = vec![0u8; d * d * bpp];
                    for (i, out) in next.iter_mut().enumerate() {
                        let (x, y, c) = (i / bpp % d, i / bpp / d, i % bpp);
                        let at = |dx: usize, dy: usize| u32::from(level[((2 * y + dy) * s + 2 * x + dx) * bpp + c]);
                        *out = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                    }
                    level = next;
                    owned::write_rect(&layout, &mut want, l, layer, 0, 0, d as u32, d as u32, &level, d * bpp);
                }
            }
            let target = if kind == Kind::Cube { GL_TEXTURE_CUBE_MAP } else { GL_TEXTURE_2D_ARRAY };
            let mut name: GLuint = 0;
            // SAFETY: plain GL calls; `level0` holds every layer's image.
            unsafe {
                glGenTextures(1, &mut name);
                glBindTexture(target, name);
                glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
                let (wi, hi, ifmt) = (w as GLsizei, h as GLsizei, external as GLint);
                if kind == Kind::Cube {
                    for (f, face) in level0.chunks((w * h) as usize * bpp).enumerate() {
                        let face_target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f as GLenum;
                        let p = face.as_ptr().cast();
                        glTexImage2D(face_target, 0, ifmt, wi, hi, 0, external, GL_UNSIGNED_BYTE, p);
                    }
                } else {
                    let (d, p) = (layers as GLsizei, level0.as_ptr().cast());
                    glTexImage3D(target, 0, ifmt, wi, hi, d, 0, external, GL_UNSIGNED_BYTE, p);
                }
                glGenerateMipmap(target);
                assert_eq!(glGetError(), GL_NO_ERROR);
            }
            let t = &yakogl::gl::context::current().expect("the context").objs_ref().textures[name as usize];
            assert_eq!((t.texfmt, t.chain_in_backend), (format, false), "the CPU filters the chain");
            let got = device(t.mem.gpu, layout.bytes as usize);
            for l in 0..levels {
                let lv = &layout.level[usize::from(l)];
                for layer in 0..lv.layers {
                    let at = layout.layer_offset(l, layer);
                    let range = at..at + lv.layer_stride as usize;
                    assert_eq!(got[range.clone()], want[range], "{bpp} bytes a texel: level {l} layer {layer}");
                }
            }
        }
    });
}

#[test]
fn an_upload_and_a_sub_upload_reach_the_device_view() {
    on_gc7000(|| {
        let (w, h) = (24u32, 12u32);
        for (internal, data_type, format, bpp) in [
            (GL_RGBA8, GL_UNSIGNED_BYTE, GLES_TEXFMT_RGBA8, 4u32),
            (GL_RGBA16F, GL_HALF_FLOAT, GLES_TEXFMT_RGBA16F, 8),
            (GL_RGBA32F, GL_FLOAT, GLES_TEXFMT_RGBA32F, 16),
        ] {
            let layout = owned::layout_of(GLES_TEXTYPE_2D, format, w, h, 1, 1).expect("an owned class");
            let bytes = layout.bytes as usize;
            let mut texels = gl_pattern(1, (w * h * bpp) as usize, data_type);
            let before = allocations();
            // SAFETY: plain GL calls; `texels` holds the image.
            unsafe {
                let mut name: GLuint = 0;
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                let (wi, hi) = (w as GLsizei, h as GLsizei);
                let p = texels.as_ptr().cast();
                glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, wi, hi, 0, GL_RGBA, data_type, p);
                assert_eq!(glGetError(), GL_NO_ERROR, "glTexImage2D");
            }
            let new: Vec<_> = allocations()
                .into_iter()
                .filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096)
                .collect();
            assert_eq!(new.len(), 1, "one allocation for the texture: {new:x?}");
            let gpu = new[0].0;
            assert_eq!(device(gpu, bytes), tiled(&layout, w, h, &texels), "{bpp} bytes a texel: the upload");

            /* within one tile row, from x = 3 into the third tile */
            let (x, y, sw, sh) = (3u32, 5u32, 6u32, 1u32);
            let sub = gl_pattern(2, (sw * sh * bpp) as usize, data_type);
            let at = ((y * w + x) * bpp) as usize;
            texels[at..at + sub.len()].copy_from_slice(&sub);
            // SAFETY: as above; `sub` holds the rectangle.
            unsafe {
                let p = sub.as_ptr().cast();
                glTexSubImage2D(
                    GL_TEXTURE_2D,
                    0,
                    x as GLint,
                    y as GLint,
                    sw as GLsizei,
                    sh as GLsizei,
                    GL_RGBA,
                    data_type,
                    p,
                );
                assert_eq!(glGetError(), GL_NO_ERROR, "glTexSubImage2D");
            }
            assert_eq!(device(gpu, bytes), tiled(&layout, w, h, &texels), "{bpp} bytes a texel: the sub-upload");
        }
    });
}
