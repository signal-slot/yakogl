// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glCopyTexImage2D / glCopyTexSubImage2D.

use super::*;

/// With GL_UNPACK_ROW_LENGTH wider than the upload (femtovg's ES 3.0 path
/// uploads a sub-rectangle of a larger image this way) the hook's stride
/// is the row length's, not the upload width's: the caller's rows are
/// that far apart, and a backend tiling from them at w*4 would read the
/// wrong texels.
#[test]
#[cfg(not(feature = "report-es2"))]
fn the_upload_hooks_stride_follows_unpack_row_length() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    tex_image(0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(64));
    gl.uploads();
    /* a 3x2 box out of rows 7 texels long: 28 bytes, not 12 */
    let src = ramp(7 * 2);
    // SAFETY: plain GL calls.
    unsafe { glPixelStorei(GL_UNPACK_ROW_LENGTH, 7) };
    tex_sub_image(0, 1, 1, 3, 2, GL_RGBA, &src);
    let up = gl.uploads();
    assert_eq!((up.len(), up[0].rect, up[0].stride), (1, [1, 1, 3, 2], 28));
    assert_eq!(up[0].first_row, src[..12], "the box's first row is the caller's first 3 texels");
    /* and the alignment still rounds it: 5 texels, 20 bytes, at 8: 24 */
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ROW_LENGTH, 5);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 8);
    }
    tex_sub_image(0, 0, 0, 2, 2, GL_RGBA, &ramp(6 + 2));
    let up = gl.uploads();
    assert_eq!((up.len(), up[0].stride), (1, 24));
    // SAFETY: plain GL calls; one valid name.
    unsafe {
        glPixelStorei(GL_UNPACK_ROW_LENGTH, 0);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
        glDeleteTextures(1, &name);
    }
}

/// A copy from the framebuffer does not reach `texture_uploaded`: it is
/// not the caller's rows, and a backend keeps its lazy path for it (the
/// tile-at-upload decision, docs/online-shaderc/v3d-backend.md).
#[test]
fn a_copy_does_not_reach_the_upload_hook() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    new_tex();
    copy_tex_image(GL_RGBA, 0, 0, 4, 2);
    // SAFETY: plain GL call on the bound texture.
    unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 4, 2) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.uploads().is_empty());
}

#[test]
fn copy_tex_image_reads_the_default_surface_bottom_up() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    copy_tex_image(GL_RGBA, 1, 0, 2, 2);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.format, t.type_), (2, 2, GL_RGBA, GL_UNSIGNED_BYTE));
    /* GL row 0 is the surface's last stored row */
    let want: Vec<u8> = [surf_texel(1, 3), surf_texel(2, 3), surf_texel(1, 2), surf_texel(2, 2)].concat();
    assert_eq!(storage(&gl, name)[..16], want[..]);
}

#[test]
fn copy_tex_image_into_an_odd_width_texture_uses_the_even_pitch() {
    /* (an odd-width surface from gl_context_create cannot be used here: it is allocated
     * w * h texels but read at the pair pitch) */
    let gl = TestGl::new(6, 3);
    fill_surface(&gl, 6, 3);
    let name = new_tex();
    copy_tex_image(GL_RGBA, 1, 0, 5, 3);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, name);
    assert_eq!(s.len(), 6 * 3 * 4);
    for y in 0..3u32 {
        for x in 0..5u32 {
            let o = ((y * 6 + x) * 4) as usize;
            assert_eq!(s[o..o + 4], surf_texel(x + 1, 2 - y), "texel ({x},{y})");
        }
    }
}

#[test]
fn copy_tex_image_wider_than_one_chunk() {
    let gl = TestGl::new(100, 2);
    fill_surface(&gl, 100, 2);
    let name = new_tex();
    copy_tex_image(GL_RGBA, 0, 0, 100, 2);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, name);
    for x in [0u32, 63, 64, 65, 99] {
        assert_eq!(s[(x * 4) as usize..][..4], surf_texel(x, 1), "texel ({x},0)");
        assert_eq!(s[((100 + x) * 4) as usize..][..4], surf_texel(x, 0), "texel ({x},1)");
    }
}

/// Holds the RGB10A2 class in (`GLES_SURF_RGB10_A2` drawable) or out of
/// the sampled mask for a test and puts both knobs back, also when an
/// assert panics. The knobs are process-wide: take it after
/// `TestGl::new` (the serial lock) and declare it after the context, so
/// it is dropped first, as `OwnClass` is. The RGBA8 class, the fallback,
/// is in the mask either way (the Mali's mask holds no class yet).
#[cfg(not(feature = "report-es2"))]
struct Rgb10a2Class;
#[cfg(not(feature = "report-es2"))]
impl Rgb10a2Class {
    fn set(sampled: bool) -> Rgb10a2Class {
        use crate::backend::{gles_texfmt_bit, TEST_EXTRA_SAMPLED, TEST_HIDDEN_SAMPLED};
        use core::sync::atomic::Ordering::Relaxed;
        let bit = gles_texfmt_bit(GLES_TEXFMT_RGB10A2);
        let rgba8 = gles_texfmt_bit(GLES_TEXFMT_RGBA8);
        TEST_EXTRA_SAMPLED.store(if sampled { bit | rgba8 } else { rgba8 }, Relaxed);
        TEST_HIDDEN_SAMPLED.store(if sampled { 0 } else { bit }, Relaxed);
        Rgb10a2Class
    }
}
#[cfg(not(feature = "report-es2"))]
impl Drop for Rgb10a2Class {
    fn drop(&mut self) {
        use crate::backend::{TEST_EXTRA_SAMPLED, TEST_HIDDEN_SAMPLED};
        use core::sync::atomic::Ordering::Relaxed;
        TEST_EXTRA_SAMPLED.store(0, Relaxed);
        TEST_HIDDEN_SAMPLED.store(0, Relaxed);
    }
}

/// The words of a 2 x 2 GL_RGB10_A2 renderbuffer made the read buffer
/// (row-major from GL row 0): 10-bit values that no byte holds.
#[cfg(not(feature = "report-es2"))]
const COPYTEX_WORDS: [u32; 4] = [
    1 | 2 << 10 | 3 << 20 | 1 << 30,
    1023 | 513 << 10 | 5 << 20 | 3 << 30,
    0x156 | 0x2a9 << 10 | 0x3fe << 20,
    7 | 1000 << 10 | 999 << 20 | 2 << 30,
];

/// Make a 2 x 2 RGB10_A2 renderbuffer holding `COPYTEX_WORDS` (row-major
/// from GL row 0) the read framebuffer's colour attachment.
#[cfg(not(feature = "report-es2"))]
fn rgb10a2_read_buffer(gl: &TestGl) {
    use crate::gl::framebuffer::{
        glBindRenderbuffer, glFramebufferRenderbuffer, glGenRenderbuffers, glRenderbufferStorage,
    };
    let (mut fbo, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB10_A2, 2, 2);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let m = gl.ctx().objs().renderbuffers[rb as usize].mem;
    let mut px = gl.gpu_bytes(m.gpu, m.size);
    for (i, w) in COPYTEX_WORDS.iter().enumerate() {
        px[i * 4..][..4].copy_from_slice(&w.to_le_bytes());
    }
    gl.gpu_render(m.gpu, &px);
}

/// The 2 x 2 level 0 of the bound texture, as words, GL row 0 first.
#[cfg(not(feature = "report-es2"))]
fn copytex_level_words(gl: &TestGl, name: GLuint) -> Vec<u32> {
    let s = storage(gl, name);
    s[..16].as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// glCopyTexImage2D from an RGB10_A2 read buffer into a GL_RGB10_A2
/// texture keeps the words; the same copy into GL_RGB decodes to bytes. Into
/// GL_RGBA there is none: no format's sizes are all at most, or all at least,
/// 10/10/10/2 (ES 3.0.6 3.8.5).
#[test]
#[cfg(not(feature = "report-es2"))]
fn rgb10a2_copytex_image_keeps_the_words_in_the_class() {
    let gl = TestGl::new(4, 4);
    let _class = Rgb10a2Class::set(true);
    rgb10a2_read_buffer(&gl);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGB10_A2, 0, 0, 2, 2, 0) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().textures[name as usize].texfmt, GLES_TEXFMT_RGB10A2);
    assert_eq!(copytex_level_words(&gl, name), COPYTEX_WORDS);

    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 0, 0, 2, 2, 0) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    // SAFETY: plain GL call.
    unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGB, 0, 0, 2, 2, 0) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let f = |v: u32, max: u32| ((v * 255 + max / 2) / max) as u8;
    let w = COPYTEX_WORDS[1];
    let want = [f(w & 0x3ff, 1023), f(w >> 10 & 0x3ff, 1023), f(w >> 20 & 0x3ff, 1023), 0xff];
    assert_eq!(storage(&gl, name)[4..8], want, "the RGBA8 store keeps the decode");
}

/// glCopyTexSubImage2D into an RGB10_A2 texture keeps the words of a
/// sub-rectangle, and leaves the rest alone.
#[test]
#[cfg(not(feature = "report-es2"))]
fn rgb10a2_copytex_sub_image_keeps_the_words_in_the_class() {
    let gl = TestGl::new(4, 4);
    let _class = Rgb10a2Class::set(true);
    rgb10a2_read_buffer(&gl);
    let name = new_tex();
    let zero = [0u8; 16];
    // SAFETY: `zero` holds the 2 x 2 RGB10_A2 words; plain GL calls.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGB10_A2 as GLint,
            2,
            2,
            0,
            GL_RGBA,
            GL_UNSIGNED_INT_2_10_10_10_REV,
            zero.as_ptr() as *const c_void,
        );
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 1, 0, 0, 1, 1, 1);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(copytex_level_words(&gl, name), [0, COPYTEX_WORDS[2], 0, 0]);
}

/// Where the class is not stored (no sampled bit) an RGB10_A2 copy
/// destination is RGBA8 and the decoded bytes are what it holds.
#[test]
#[cfg(not(feature = "report-es2"))]
fn rgb10a2_copytex_stays_rgba8_without_the_class() {
    let gl = TestGl::new(4, 4);
    let _class = Rgb10a2Class::set(false);
    rgb10a2_read_buffer(&gl);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGB10_A2, 0, 0, 2, 2, 0) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().textures[name as usize].texfmt, GLES_TEXFMT_RGBA8);
}

#[test]
fn copy_tex_image_rgb_drops_alpha() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    copy_tex_image(GL_RGB, 2, 3, 1, 1);
    let [r, g, b, _] = surf_texel(2, 0);
    assert_eq!(storage(&gl, name)[..4], [r, g, b, 255]);
    assert_eq!(gl.ctx().objs().textures[name as usize].format, GL_RGB);
}

/* The V3D stores L8/A8/LA8 narrow and tiled for its TMU (board cases
 * 132 narrowla and 135 texnarrow PASS), so its storage bytes are not
 * these. The GC7000 stores them narrow and linear (`narrow_la_texels`),
 * the PowerVR test build expanded into RGBA8: both are checked. */
#[cfg(not(feature = "gpu-v3d"))]
#[test]
fn copy_tex_image_luminance_takes_red() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    copy_tex_image(GL_LUMINANCE, 2, 3, 1, 1);
    let [r, _, _, a] = surf_texel(2, 0);
    let narrow = crate::backend::narrow_la_texels();
    if narrow {
        assert_eq!(storage(&gl, name)[..1], [r]);
    } else {
        assert_eq!(storage(&gl, name)[..4], [r, r, r, 255]);
    }
    copy_tex_image(GL_LUMINANCE_ALPHA, 2, 3, 1, 1);
    if narrow {
        assert_eq!(storage(&gl, name)[..2], [r, a]);
    } else {
        assert_eq!(storage(&gl, name)[..4], [r, r, r, a]);
    }
}

/* The V3D stores L8/A8/LA8 narrow and tiled for its TMU (board cases
 * 132 narrowla and 135 texnarrow PASS), so its storage bytes are not
 * these. The GC7000 stores them narrow and linear (`narrow_la_texels`),
 * the PowerVR test build expanded into RGBA8: both are checked. */
#[cfg(not(feature = "gpu-v3d"))]
#[test]
fn copy_tex_image_alpha_keeps_alpha_only() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    copy_tex_image(GL_ALPHA, 3, 0, 1, 1);
    if crate::backend::narrow_la_texels() {
        assert_eq!(storage(&gl, name)[..1], [surf_texel(3, 3)[3]]);
    } else {
        assert_eq!(storage(&gl, name)[..4], [0, 0, 0, surf_texel(3, 3)[3]]);
    }
}

#[test]
fn copy_tex_image_partly_outside_the_surface_copies_the_inside() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    copy_tex_image(GL_RGBA, -1, 3, 2, 2);
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* texel (1,0) = window (0,3) = stored row 0; the rest is undefined */
    assert_eq!(storage(&gl, name)[4..8], surf_texel(0, 0));
}

#[test]
fn copy_tex_image_argument_errors() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL calls.
    unsafe {
        glCopyTexImage2D(GL_TEXTURE_CUBE_MAP, 0, GL_RGBA, 0, 0, 2, 2, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        /* a depth name: no such copy format in ES 2.0 (GL_INVALID_ENUM),
         * a name with no colour to copy in ES 3.0 (3.8.5, GL_INVALID_OPERATION) */
        glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_DEPTH_COMPONENT, 0, 0, 2, 2, 0);
        assert_eq!(gl.error(), if crate::REPORT_ES2 { GL_INVALID_ENUM } else { GL_INVALID_OPERATION });
        glCopyTexImage2D(GL_TEXTURE_2D, -1, GL_RGBA, 0, 0, 2, 2, 0);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 0, 0, -2, 2, 0);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 0, 0, 2, 2, 1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
    assert!(gl.ctx().objs().textures[name as usize].mem.impl_.is_null());
}

#[test]
fn copy_tex_image_without_a_binding_defines_the_default_texture_object() {
    let gl = TestGl::new(4, 4);
    copy_tex_image(GL_RGBA, 0, 0, 2, 2);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = &gl.ctx().objs_ref().textures[MAX_TEXTURES];
    assert_eq!((d.used, d.width, d.height), (true, 2, 2));
}

#[test]
fn copy_tex_image_from_incomplete_framebuffer() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut fb = 0u32;
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    copy_tex_image(GL_RGBA, 0, 0, 2, 2);
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    assert!(gl.ctx().objs().textures[name as usize].mem.impl_.is_null());
}

#[test]
fn copy_tex_image_zero_size_defines_an_empty_level() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    copy_tex_image(GL_RGBA, 0, 0, 0, 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().textures[name as usize].width, 0);
}

#[test]
fn copy_tex_image_is_not_affected_by_a_stale_error() {
    /* GL: an error flag set by an earlier command does not change what later commands do */
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    tex_image(0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, &[0, 0, 0, 0]);
    // SAFETY: plain GL call (raises GL_INVALID_ENUM, not fetched).
    unsafe { glBindTexture(BAD_TARGET, 0) };
    copy_tex_image(GL_RGBA, 0, 0, 1, 1);
    assert_eq!(storage(&gl, name)[..4], surf_texel(0, 3));
    assert_eq!(gl.error(), GL_INVALID_ENUM);
}

#[test]
fn copy_tex_sub_image_places_the_block() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    tex_image(0, 5, 3, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 60]);
    // SAFETY: plain GL call.
    unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 3, 1, 2, 1, 2, 2) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, name);
    let mut want = pad_texels_unwritten([0u8; 72], 6);
    /* window rows 1, 2 = stored rows 2, 1; the texture's pitch is 6 */
    want[(6 + 3) * 4..][..8].copy_from_slice(&[surf_texel(2, 2), surf_texel(3, 2)].concat());
    want[(12 + 3) * 4..][..8].copy_from_slice(&[surf_texel(2, 1), surf_texel(3, 1)].concat());
    assert_eq!(s[..72], want);
}

#[test]
fn copy_tex_sub_image_converts_to_the_textures_format() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGB, GL_UNSIGNED_BYTE, &[]);
    // SAFETY: plain GL call.
    unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 3, 1, 1) };
    let [r, g, b, _] = surf_texel(1, 0);
    assert_eq!(storage(&gl, name)[..4], [r, g, b, 255]);
}

#[test]
fn copy_tex_sub_image_errors() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no texture bound");
        new_tex();
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no storage");
        tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
        glCopyTexSubImage2D(GL_TEXTURE_CUBE_MAP, 0, 0, 0, 0, 0, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glCopyTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 0, 0, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "level without texels");
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 3, 0, 0, 0, 2, 1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, -1, 0, 0, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 1, -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        let mut fb = 0u32;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    }
}
