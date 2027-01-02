// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL_R8, GL_RG8 and the unsized GL_RED / GL_RG held in one- and two-byte
//! classes (`GLES_TEXFMT_R8`, `GLES_TEXFMT_RG8`) on the mock back end
//! (issue #29198: seven R8 glyph atlases of a CJK map style, up to
//! 909x894, held as RGBA8 ran the AM62P's pool out).
//!
//! The rule this file states on its own, to check the GL core against: the
//! classes are used where the build's back end samples them
//! (`backend::sampled_texfmts`) and the storage layout does not depend on
//! the texel size (no `mip_level_align`, no `linear_row_align`): the
//! PowerVR and V3D sets. Elsewhere (GC7000, Mali) the texels are RGBA8 as
//! before, and every test below checks that form instead.
//!
//! A texture that becomes a colour render target (glFramebufferTexture2D,
//! glFramebufferTextureLayer) moves to RGBA8 with its texels, (r, 0, 0, 1)
//! and (r, g, 0, 1), and stays there; one that is only sampled stays narrow.
//! The mock back end runs no shader: what a draw samples is the binding it
//! receives (class, address, size), and what is read back is the store.
//!
//! ```text
//! cargo test -p yakogl-gl --no-default-features --features host-test,gpu-powervr,shaderc-online narrow_rg
//! ```

use core::ffi::c_void;
use std::vec;
use std::vec::Vec;

use super::consts::*;
use super::framebuffer::*;
use super::state::glPixelStorei;
use super::texture::*;
use super::types::*;
use crate::backend::{self, GlesTextureBind, GLES_TEXFMT_R8, GLES_TEXFMT_RG8, GLES_TEXFMT_RGBA8};
use crate::testutil::TestGl;

/// Does this build hold GL_R8 / GL_RG8 narrow? (The rule of the header.)
fn narrow_here(class: u8) -> bool {
    backend::sampled_texfmts() & backend::gles_texfmt_bit(class) != 0
        && backend::mip_level_align() == 0
        && backend::linear_row_align() == 0
}

/// The class and bytes a texel of a one- (`channels` 1) or two-channel
/// image is held in by this build.
fn class_of(channels: usize) -> (u8, usize) {
    let class = if channels == 1 { GLES_TEXFMT_R8 } else { GLES_TEXFMT_RG8 };
    if narrow_here(class) {
        (class, channels)
    } else {
        (GLES_TEXFMT_RGBA8, 4)
    }
}

/// The stored bytes of one texel whose channels are `c` (r, or r and g), in
/// a store of `bpp` bytes a texel.
fn stored(c: &[u8], bpp: usize) -> Vec<u8> {
    if bpp == 4 {
        vec![c[0], if c.len() > 1 { c[1] } else { 0 }, 0, 255]
    } else {
        c.to_vec()
    }
}

fn new_tex(target: GLenum) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

fn tex(gl: &TestGl, name: GLuint) -> &'static mut crate::gl::context::GlTexture {
    let t: *mut _ = &mut gl.ctx().objs().textures[name as usize];
    // SAFETY: the slot lives as long as the context the test holds; tests
    // read it between GL calls only.
    unsafe { &mut *t }
}

/// The whole storage of texture `name`.
fn store(gl: &TestGl, name: GLuint) -> Vec<u8> {
    let m = tex(gl, name).mem;
    assert!(!m.impl_.is_null(), "texture {name} has no storage");
    gl.gpu_bytes(m.gpu, m.size)
}

/// Texel (x, y) of `level` (layer `layer` of a stack) as stored.
fn texel(gl: &TestGl, name: GLuint, level: u32, layer: u32, x: u32, y: u32) -> Vec<u8> {
    let t = tex(gl, name);
    let bpp = t.bpp as usize;
    let lh = (t.height >> level).max(1);
    let pitch = t.level_pitch_at(level) as usize;
    let off = t.level_off[level as usize] as usize + (((layer * lh + y) as usize) * pitch + x as usize) * bpp;
    store(gl, name)[off..off + bpp].to_vec()
}

/// A w x h image of `channels` bytes a texel whose source rows are
/// `row_bytes` apart (the unpack alignment's padding is 0xEE), and the
/// texel values: texel (x, y) channel k = (x * 7 + y * 13 + k * 101) & 0xff.
fn image(w: usize, h: usize, channels: usize, row_bytes: usize) -> Vec<u8> {
    let mut v = vec![0xEEu8; row_bytes * h];
    for y in 0..h {
        for x in 0..w {
            for k in 0..channels {
                v[y * row_bytes + x * channels + k] = value(x, y, k);
            }
        }
    }
    v
}

fn value(x: usize, y: usize, k: usize) -> u8 {
    ((x * 7 + y * 13 + k * 101) & 0xff) as u8
}

fn base_format(channels: usize) -> GLenum {
    if channels == 1 {
        GL_RED
    } else {
        GL_RG
    }
}

/// Check every texel of a w x h level against [`value`].
fn check_level(gl: &TestGl, name: GLuint, level: u32, w: usize, h: usize, channels: usize, what: &str) {
    let bpp = tex(gl, name).bpp as usize;
    for y in 0..h {
        for x in 0..w {
            let want: Vec<u8> = (0..channels).map(|k| value(x, y, k)).collect();
            assert_eq!(
                texel(gl, name, level, 0, x as u32, y as u32),
                stored(&want, bpp),
                "{what}: texel ({x}, {y}) of level {level}"
            );
        }
    }
}

fn framebuffer_with(name: GLuint, level: GLint) -> GLuint {
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, level);
    }
    fb
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

const TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];

/// Draw one triangle sampling the 2D texture of unit 0; the binding and the
/// draw the back end received.
fn draw(gl: &TestGl) -> crate::testutil::RecordedDraw {
    let prog = gl.program("uv.vert", "texture.frag");
    gl.clear_recordings();
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        use crate::gl::{draw::*, program::*, vertex::*};
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let mut d = gl.draws();
    assert_eq!(d.len(), 1);
    d.remove(0)
}

fn tex_image_2d(internal: GLenum, w: usize, h: usize, format: GLenum, data: &[u8]) {
    let p = if data.is_empty() { core::ptr::null() } else { data.as_ptr() as *const c_void };
    // SAFETY: `data` holds the image under the current unpack state, or is empty.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, w as GLsizei, h as GLsizei, 0, format, GL_UNSIGNED_BYTE, p)
    };
}

/// The internal formats of the two classes: the unsized pair in every
/// build, the sized one where ES 3.0 is reported.
fn internals() -> Vec<(GLenum, usize)> {
    let mut v = vec![(GL_RED, 1), (GL_RG, 2)];
    if !crate::REPORT_ES2 {
        v.extend([(GL_R8, 1), (GL_RG8, 2)]);
    }
    v
}

/* ---- storage ------------------------------------------------------------- */

/// A layout that is not the RGBA8 one scaled keeps RGBA8, even where the
/// back end samples the classes: the GC7000's (each mip level at 64 bytes)
/// and the Mali's (rows at 64 bytes too). Widening such a store at an
/// attachment would mean laying the levels out again, so the GL core does
/// not hold them narrow there.
#[test]
fn a_layout_that_does_not_scale_keeps_rgba8() {
    let gl = TestGl::new(8, 8);
    for like in [TestGl::backend_like_gc7000, TestGl::backend_like_mali_rows] {
        like(&gl);
        for (internal, channels) in internals() {
            let name = new_tex(GL_TEXTURE_2D);
            // SAFETY: plain GL call.
            unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
            tex_image_2d(internal, 3, 2, base_format(channels), &image(3, 2, channels, 3 * channels));
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(tex(&gl, name).texfmt, GLES_TEXFMT_RGBA8, "0x{internal:x}");
            check_level(&gl, name, 0, 3, 2, channels, "RGBA8");
        }
    }
}

/// Which builds hold the formats narrow: the PowerVR (TPU U8 / U8U8) and
/// the V3D (TMU R8 / RG8, 4.2 and 7.1) do; the GC7000 (its mip levels are
/// 64-byte aligned, so a narrow layout is not the RGBA8 one scaled) and the
/// Mali (it samples no narrow class) keep RGBA8. The other tests follow the
/// rule; this one pins its answer per build.
#[test]
fn the_powervr_and_v3d_builds_hold_them_narrow() {
    let _gl = TestGl::new(1, 1);
    let want = cfg!(any(feature = "gpu-powervr", feature = "gpu-v3d"))
        && !cfg!(any(feature = "gpu-vivante", feature = "gpu-mali"));
    assert_eq!(narrow_here(GLES_TEXFMT_R8), want, "R8");
    assert_eq!(narrow_here(GLES_TEXFMT_RG8), want, "RG8");
}

/// The class each name is stored in, and its texels: one or two bytes a
/// texel at the level's pitch (3 wide: a pitch of 4 texels).
#[test]
fn red_and_rg_images_are_held_in_their_class() {
    let gl = TestGl::new(8, 8);
    for (internal, channels) in internals() {
        let name = new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL call.
        unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
        tex_image_2d(internal, 3, 2, base_format(channels), &image(3, 2, channels, 3 * channels));
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{internal:x}");
        let (class, bpp) = class_of(channels);
        let t = tex(&gl, name);
        assert_eq!((t.texfmt, t.bpp as usize), (class, bpp), "0x{internal:x}");
        assert!(!t.render_wide);
        check_level(&gl, name, 0, 3, 2, channels, &std::format!("0x{internal:x}"));
    }
}

/// The glyph atlas shape: 909 texels a row (odd), uploaded with an unpack
/// alignment of 1 (Mapbox's) and of 4 (GL's default, three bytes of padding
/// after each R8 row of the source). Every texel lands where it belongs.
#[test]
fn an_odd_width_uploads_under_both_alignments() {
    let gl = TestGl::new(8, 8);
    for (internal, channels) in internals() {
        for align in [1usize, 4] {
            let name = new_tex(GL_TEXTURE_2D);
            let row = (909 * channels).next_multiple_of(align);
            // SAFETY: plain GL call.
            unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, align as GLint) };
            tex_image_2d(internal, 909, 5, base_format(channels), &image(909, 5, channels, row));
            assert_eq!(gl.error(), GL_NO_ERROR);
            check_level(&gl, name, 0, 909, 5, channels, &std::format!("0x{internal:x} align {align}"));
        }
    }
}

/// glTexSubImage2D of GL_RED / GL_RG data into an odd-width texture, under
/// both alignments: the rectangle changes, nothing around it does.
#[test]
fn a_sub_image_writes_its_rectangle_only() {
    let gl = TestGl::new(8, 8);
    for (internal, channels) in internals() {
        for align in [1usize, 4] {
            let name = new_tex(GL_TEXTURE_2D);
            // SAFETY: plain GL call.
            unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
            tex_image_2d(internal, 909, 6, base_format(channels), &image(909, 6, channels, 909 * channels));
            /* a 5 x 3 rectangle at (3, 2), each texel 0x40 + k */
            let row = (5 * channels).next_multiple_of(align);
            let mut sub = vec![0xEEu8; row * 3];
            for y in 0..3 {
                for x in 0..5 {
                    for k in 0..channels {
                        sub[y * row + x * channels + k] = 0x40 + k as u8;
                    }
                }
            }
            // SAFETY: `sub` holds the 5 x 3 image under the alignment set.
            unsafe {
                glPixelStorei(GL_UNPACK_ALIGNMENT, align as GLint);
                glTexSubImage2D(
                    GL_TEXTURE_2D,
                    0,
                    3,
                    2,
                    5,
                    3,
                    base_format(channels),
                    GL_UNSIGNED_BYTE,
                    sub.as_ptr().cast(),
                );
            }
            assert_eq!(gl.error(), GL_NO_ERROR);
            let bpp = tex(&gl, name).bpp as usize;
            for y in 0..6usize {
                for x in 0..909usize {
                    let inside = (3..8).contains(&x) && (2..5).contains(&y);
                    let want: Vec<u8> =
                        (0..channels).map(|k| if inside { 0x40 + k as u8 } else { value(x, y, k) }).collect();
                    assert_eq!(
                        texel(&gl, name, 0, 0, x as u32, y as u32),
                        stored(&want, bpp),
                        "({x}, {y}) align {align}"
                    );
                }
            }
        }
    }
}

/// glTexStorage2D: the immutable chain is laid out in the class, every level
/// at its own offset, and glTexSubImage2D fills each one.
#[test]
#[cfg(not(feature = "report-es2"))] /* GL_R8 / GL_RG8 are ES 3.0 names */
fn immutable_storage_holds_its_chain_in_the_class() {
    let gl = TestGl::new(8, 8);
    for (internal, channels) in [(GL_R8, 1usize), (GL_RG8, 2)] {
        let name = new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL calls.
        unsafe {
            glTexStorage2D(GL_TEXTURE_2D, 3, internal, 9, 7);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let (class, bpp) = class_of(channels);
        assert_eq!(tex(&gl, name).texfmt, class);
        for (level, w, h) in [(0u32, 9usize, 7usize), (1, 4, 3), (2, 2, 1)] {
            let data = image(w, h, channels, w * channels);
            // SAFETY: `data` holds the w x h image.
            unsafe {
                glTexSubImage2D(
                    GL_TEXTURE_2D,
                    level as GLint,
                    0,
                    0,
                    w as GLsizei,
                    h as GLsizei,
                    base_format(channels),
                    GL_UNSIGNED_BYTE,
                    data.as_ptr().cast(),
                )
            };
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
        for (level, w, h) in [(0u32, 9usize, 7usize), (1, 4, 3), (2, 2, 1)] {
            check_level(&gl, name, level, w, h, channels, &std::format!("0x{internal:x}"));
        }
        let t = tex(&gl, name);
        assert_eq!(t.bpp as usize, bpp);
        assert!(t.immutable && t.immutable_levels == 3);
    }
}

/// glGenerateMipmap of a narrow texture: the GL core's box filter, per
/// channel, every level in the class.
#[test]
fn generated_levels_average_each_channel() {
    let gl = TestGl::new(8, 8);
    for (internal, channels) in internals() {
        let name = new_tex(GL_TEXTURE_2D);
        /* a 4 x 4 level 0 whose 2 x 2 quads hold 0, 4, 8, 12 apart from
         * a base: the average is the base + 6 in every channel */
        let mut data = vec![0u8; 16 * channels];
        for y in 0..4 {
            for x in 0..4 {
                for k in 0..channels {
                    let quad = (y / 2) * 2 + x / 2;
                    data[(y * 4 + x) * channels + k] = (quad * 40 + k * 20 + ((y % 2) * 2 + x % 2) * 4) as u8;
                }
            }
        }
        // SAFETY: plain GL calls.
        unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
        tex_image_2d(internal, 4, 4, base_format(channels), &data);
        // SAFETY: plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        let (class, bpp) = class_of(channels);
        assert_eq!(tex(&gl, name).texfmt, class, "the chain does not change the class");
        for y in 0..2u32 {
            for x in 0..2u32 {
                let quad = (y * 2 + x) as usize;
                let want: Vec<u8> = (0..channels).map(|k| (quad * 40 + k * 20 + 6) as u8).collect();
                assert_eq!(texel(&gl, name, 1, 0, x, y), stored(&want, bpp), "0x{internal:x} level 1 ({x}, {y})");
            }
        }
        /* level 2: the four averages averaged */
        let want: Vec<u8> = (0..channels).map(|k| (60 + k * 20 + 6) as u8).collect();
        assert_eq!(texel(&gl, name, 2, 0, 0, 0), stored(&want, bpp), "0x{internal:x} level 2");
    }
}

/// A draw that samples the texture hands the back end the class, the
/// storage's address and its size in that class.
#[test]
fn a_draw_samples_the_class() {
    let gl = TestGl::new(8, 8);
    for (internal, channels) in internals() {
        let name = new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL calls.
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        }
        tex_image_2d(internal, 5, 3, base_format(channels), &image(5, 3, channels, 5 * channels));
        let (class, bpp) = class_of(channels);
        let b: GlesTextureBind = draw(&gl).draw.textures[0];
        assert_eq!(b.format, class, "0x{internal:x}");
        assert_eq!(b.base_gpu, tex(&gl, name).mem.gpu);
        /* 5 wide: a pitch of 6 texels */
        assert_eq!((b.width, b.height, b.stride_texels), (5, 3, 6));
        assert_eq!(b.bytes as usize, 6 * 3 * bpp);
    }
}

/* ---- render targets ------------------------------------------------------ */

/// Attaching a narrow texture moves it to RGBA8 for good, every level's
/// texels as (r, 0, 0, 1) / (r, g, 0, 1) at four times its offset; the
/// framebuffer is complete, a draw renders into the RGBA8 store, and
/// glReadPixels reads the texels back.
#[test]
fn an_attached_texture_is_widened_with_its_texels() {
    let gl = TestGl::new(8, 8);
    for (internal, channels) in internals() {
        let name = new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL call.
        unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
        tex_image_2d(internal, 8, 4, base_format(channels), &image(8, 4, channels, 8 * channels));
        let lvl1 = image(4, 2, channels, 4 * channels);
        // SAFETY: `lvl1` holds the 4 x 2 level 1.
        unsafe {
            glTexImage2D(
                GL_TEXTURE_2D,
                1,
                internal as GLint,
                4,
                2,
                0,
                base_format(channels),
                GL_UNSIGNED_BYTE,
                lvl1.as_ptr().cast(),
            )
        };
        assert_eq!(gl.error(), GL_NO_ERROR);
        let (_, bpp) = class_of(channels);
        let (gpu, off1) = (tex(&gl, name).mem.gpu, tex(&gl, name).level_off[1]);

        let fb = framebuffer_with(name, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let t = tex(&gl, name);
        assert!(t.render_wide, "0x{internal:x}");
        assert_eq!((t.texfmt, t.bpp), (GLES_TEXFMT_RGBA8, 4), "0x{internal:x}: attached, RGBA8");
        assert_eq!(t.level_off[1] as usize, off1 as usize * 4 / bpp, "level 1 keeps its place, scaled");
        if bpp < 4 {
            assert_ne!(t.mem.gpu, gpu, "new storage");
        }
        check_level(&gl, name, 0, 8, 4, channels, "attached level 0");
        check_level(&gl, name, 1, 4, 2, channels, "attached level 1");
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "0x{internal:x}");

        /* glReadPixels of the attachment: the texels, absent channels 0, 0, 1 */
        let mut px = [0u8; 8 * 4 * 4];
        // SAFETY: `px` holds 8 x 4 RGBA bytes.
        unsafe { glReadPixels(0, 0, 8, 4, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        for y in 0..4 {
            for x in 0..8 {
                let want: Vec<u8> = (0..channels).map(|k| value(x, y, k)).collect();
                assert_eq!(px[(y * 8 + x) * 4..][..4].to_vec(), stored(&want, 4), "read ({x}, {y})");
            }
        }

        /* a draw into it renders the RGBA8 store */
        let other = new_tex(GL_TEXTURE_2D);
        tex_image_2d(GL_RGBA, 2, 2, GL_RGBA, &[0u8; 16]);
        let d = draw(&gl).draw;
        assert_eq!(d.target_format, backend::GLES_SURF_RGBA8888, "0x{internal:x}");
        assert_eq!(d.target_gpu, tex(&gl, name).mem.gpu);

        /* detached and specified again: still RGBA8 */
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fb);
            glBindTexture(GL_TEXTURE_2D, name);
        }
        tex_image_2d(internal, 3, 3, base_format(channels), &image(3, 3, channels, 3 * channels));
        assert_eq!(tex(&gl, name).texfmt, GLES_TEXFMT_RGBA8, "0x{internal:x}: a render target once");
        check_level(&gl, name, 0, 3, 3, channels, "specified again");
        // SAFETY: plain GL call.
        unsafe { glDeleteTextures(1, &other) };
    }
}

/// A texture attached before it has an image gets its GL_R8 / GL_RG8 image
/// in RGBA8, and the framebuffer is complete.
#[test]
fn a_texture_attached_before_its_image_is_held_wide() {
    let gl = TestGl::new(8, 8);
    for (internal, channels) in internals() {
        let name = new_tex(GL_TEXTURE_2D);
        framebuffer_with(name, 0);
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, name);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        }
        tex_image_2d(internal, 4, 4, base_format(channels), &image(4, 4, channels, 4 * channels));
        assert_eq!(tex(&gl, name).texfmt, GLES_TEXFMT_RGBA8, "0x{internal:x}");
        check_level(&gl, name, 0, 4, 4, channels, "attached first");
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "0x{internal:x}");
    }
}

/// glTexStorage3D of a GL_R8 2D array, a layer attached: every layer moves.
#[test]
#[cfg(not(feature = "report-es2"))]
fn an_attached_array_layer_widens_every_layer() {
    let gl = TestGl::new(8, 8);
    let name = new_tex(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_R8, 5, 3, 3);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
    }
    let layers: Vec<u8> = (0..5 * 3 * 3).map(|i| i as u8 + 1).collect();
    // SAFETY: `layers` holds the three 5 x 3 layers.
    unsafe {
        glTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 0, 5, 3, 3, GL_RED, GL_UNSIGNED_BYTE, layers.as_ptr().cast())
    };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(tex(&gl, name).texfmt, class_of(1).0);
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, 0, 1);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(tex(&gl, name).texfmt, GLES_TEXFMT_RGBA8);
    for z in 0..3u32 {
        for y in 0..3u32 {
            for x in 0..5u32 {
                let v = layers[(z * 15 + y * 5 + x) as usize];
                assert_eq!(texel(&gl, name, 0, z, x, y), [v, 0, 0, 255], "layer {z} ({x}, {y})");
            }
        }
    }
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
}

/// glCopyTexImage2D and glCopyTexSubImage2D from a framebuffer into GL_RED /
/// GL_RG textures: the copy keeps the channels the format has, and a store
/// of RGBA8 bytes (a texture that was a render target, or a back end that
/// holds the formats so) gets 0, 0, 1 in the others, not the read
/// buffer's green, blue and alpha.
#[test]
fn copies_keep_the_channels_of_the_format() {
    let gl = TestGl::new(8, 8);
    /* the source: an RGBA8 texture of distinct bytes, attached */
    let src = new_tex(GL_TEXTURE_2D);
    let rgba: Vec<u8> = (0..4 * 4 * 4).map(|i| (i * 3 + 1) as u8).collect();
    tex_image_2d(GL_RGBA, 4, 4, GL_RGBA, &rgba);
    framebuffer_with(src, 0);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let at = |x: usize, y: usize, k: usize| rgba[(y * 4 + x) * 4 + k];
    for (internal, channels) in internals() {
        /* glCopyTexImage2D into a new texture */
        let dst = new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL call.
        unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 0, internal, 0, 0, 4, 4, 0) };
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{internal:x}");
        let (class, bpp) = class_of(channels);
        assert_eq!(tex(&gl, dst).texfmt, class);
        for y in 0..4 {
            for x in 0..4 {
                let want: Vec<u8> = (0..channels).map(|k| at(x, y, k)).collect();
                assert_eq!(texel(&gl, dst, 0, 0, x as u32, y as u32), stored(&want, bpp), "copy ({x}, {y})");
            }
        }
        /* glCopyTexSubImage2D into one that was a render target (RGBA8) */
        let wide = new_tex(GL_TEXTURE_2D);
        tex_image_2d(internal, 4, 4, base_format(channels), &[]);
        let fb2 = framebuffer_with(wide, 0);
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteFramebuffers(1, &fb2);
            glBindTexture(GL_TEXTURE_2D, wide);
        }
        framebuffer_with(src, 0);
        // SAFETY: plain GL call.
        unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 1, 1, 0, 0, 2, 2) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(tex(&gl, wide).texfmt, GLES_TEXFMT_RGBA8);
        for y in 0..2 {
            for x in 0..2 {
                let want: Vec<u8> = (0..channels).map(|k| at(x, y, k)).collect();
                assert_eq!(texel(&gl, wide, 0, 0, x as u32 + 1, y as u32 + 1), stored(&want, 4), "sub copy ({x}, {y})");
            }
        }
    }
}

/// When the RGBA8 storage cannot be had at the attachment the texture stays
/// narrow, the call raises GL_OUT_OF_MEMORY and the framebuffer is
/// incomplete; attached again with memory to spare, it is widened.
#[test]
fn a_refused_widening_leaves_the_texture_narrow() {
    if !narrow_here(GLES_TEXFMT_R8) {
        return; /* nothing to widen in this build */
    }
    let gl = TestGl::new(8, 8);
    let name = new_tex(GL_TEXTURE_2D);
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
    tex_image_2d(GL_RED, 4, 4, GL_RED, &image(4, 4, 1, 4));
    let gpu = tex(&gl, name).mem.gpu;
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    framebuffer_with(name, 0);
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    let t = tex(&gl, name);
    assert_eq!((t.texfmt, t.mem.gpu), (GLES_TEXFMT_R8, gpu), "kept as it was");
    check_level(&gl, name, 0, 4, 4, 1, "refused");
    assert_ne!(status(), GL_FRAMEBUFFER_COMPLETE);
    gl.set_pool_budget(None);
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(tex(&gl, name).texfmt, GLES_TEXFMT_RGBA8);
    check_level(&gl, name, 0, 4, 4, 1, "widened");
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
}

/* ---- memory -------------------------------------------------------------- */

/// The issue's atlas: glTexStorage2D(GL_R8, 1 level, 909 x 894) takes a
/// quarter of the GPU memory of the same image in GL_RGBA8 (GL_RG8 a half)
/// where the class is used; the same elsewhere.
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_glyph_atlas_takes_a_quarter_of_the_memory() {
    let gl = TestGl::new(8, 8);
    let bytes_of = |internal: GLenum| {
        let before = gl.live_bytes();
        let name = new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL call.
        unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, internal, 909, 894) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        let after = gl.live_bytes();
        (name, after - before)
    };
    let (_, rgba8) = bytes_of(GL_RGBA8);
    /* 909 texels a row at a pitch of 910 */
    assert_eq!(rgba8, 910 * 894 * 4);
    for (internal, channels) in [(GL_R8, 1usize), (GL_RG8, 2)] {
        let (_, b) = bytes_of(internal);
        let (class, bpp) = class_of(channels);
        assert_eq!(b, 910 * 894 * bpp, "0x{internal:x}");
        if class != GLES_TEXFMT_RGBA8 {
            assert_eq!(b * 4, rgba8 * channels, "0x{internal:x}: {channels}/4 of RGBA8");
        }
    }
}
