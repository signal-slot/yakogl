// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! textures.

use super::*;

/// The binding an upload passes to `texture_uploaded` carries the key a
/// backend files a copy of the texels under, and a later draw of the same
/// texture carries the same key: a copy built at the upload is found at
/// the draw. A parameter change after the upload (here the min filter)
/// changes the sampling fields, never the key, so the sampling fields of
/// an upload are not part of the key.
#[test]
fn the_upload_hooks_key_is_the_draws() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let tex = texture_rgba(3, 8); /* pitch 4 texels: stride_texels != width */
    let up = gl.uploads();
    assert_eq!(up.len(), 1, "one RGBA / UNSIGNED_BYTE upload, one call");
    let ub = up[0].b;
    let key = |b: &GlesTextureBind| {
        (b.base_gpu, b.content_gen, b.width, b.height, b.stride_texels, b.bytes, b.format, b.bgra)
    };
    assert_ne!(ub.content_gen, 0, "0 is 'no stamp' and is never cached");
    assert_eq!(ub.content_gen, gl.ctx().objs().textures[tex as usize].content_gen);
    let tb = draw_tri(&gl).draw.textures[0];
    assert_eq!(key(&ub), key(&tb));
    assert_eq!((ub.mip_filter, ub.mip_levels, ub.min_linear), (tb.mip_filter, tb.mip_levels, tb.min_linear));
    // SAFETY: plain GL call on the bound texture.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint) };
    let tb = draw_tri(&gl).draw.textures[0];
    assert_eq!(key(&ub), key(&tb), "a parameter change is not a texel write");
    assert_ne!((ub.mip_filter, ub.min_linear), (tb.mip_filter, tb.min_linear));
    assert!(gl.uploads().is_empty());
}

#[test]
fn bound_texture_is_wired_to_its_sampler_binding() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let tex = texture_rgba(4, 8);
    // SAFETY: plain GL call.
    unsafe { glFlush() }; /* kick id 1 */
    let d = draw_tri(&gl).draw;
    assert_eq!(d.num_textures, 1);
    let tb = d.textures[0];
    assert_eq!(tb.unit, 0);
    assert_eq!(tb.format, GLES_TEXFMT_RGBA8);
    assert_eq!(tb.base_gpu, gl.ctx().objs().textures[tex as usize].mem.gpu);
    assert_eq!((tb.width, tb.height), (4, 8));
    assert_eq!(tb.stride_texels, 4);
    assert_eq!(tb.bytes, 4 * 8 * 4);
    assert_eq!(tb.bgra, 0);
    assert_eq!(gl.ctx().objs().textures[tex as usize].last_use, 1);
    /* the texels' write stamp reaches the backend (a backend keeping a
     * copy of the texels keys on it) */
    assert_ne!(tb.content_gen, 0);
    assert_eq!(tb.content_gen, gl.ctx().objs().textures[tex as usize].content_gen);
}

#[test]
fn default_texture_parameters() {
    /* GL defaults: MAG LINEAR, MIN NEAREST_MIPMAP_LINEAR, WRAP REPEAT;
     * with a single level the mipmap filter cannot be honoured */
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(4, 4);
    let tb = draw_tri(&gl).draw.textures[0];
    assert_eq!(tb.linear_filter, 1);
    assert_eq!(tb.min_linear, 0);
    assert_eq!(tb.wrap_s, GLES_WRAP_REPEAT);
    assert_eq!(tb.mip_levels, 1);
    assert_eq!(tb.mip_filter, 0, "no chain: sampled from level 0");
}

#[test]
fn filters_and_wrap_are_resolved() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(4, 4);
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
    }
    let tb = draw_tri(&gl).draw.textures[0];
    assert_eq!((tb.linear_filter, tb.min_linear, tb.wrap_s, tb.mip_filter), (0, 1, GLES_WRAP_CLAMP_TO_EDGE, 0));
}

#[test]
fn s_and_t_wrap_reach_the_backend_separately() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(4, 4);
    for (s, t, want) in [
        (GL_REPEAT, GL_REPEAT, (GLES_WRAP_REPEAT, GLES_WRAP_REPEAT)),
        (GL_CLAMP_TO_EDGE, GL_REPEAT, (GLES_WRAP_CLAMP_TO_EDGE, GLES_WRAP_REPEAT)),
        (GL_REPEAT, GL_CLAMP_TO_EDGE, (GLES_WRAP_REPEAT, GLES_WRAP_CLAMP_TO_EDGE)),
        (GL_CLAMP_TO_EDGE, GL_CLAMP_TO_EDGE, (GLES_WRAP_CLAMP_TO_EDGE, GLES_WRAP_CLAMP_TO_EDGE)),
        /* GL_MIRRORED_REPEAT used to be silently GL_REPEAT */
        (GL_MIRRORED_REPEAT, GL_REPEAT, (GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_REPEAT)),
        (GL_REPEAT, GL_MIRRORED_REPEAT, (GLES_WRAP_REPEAT, GLES_WRAP_MIRRORED_REPEAT)),
        (GL_MIRRORED_REPEAT, GL_CLAMP_TO_EDGE, (GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_CLAMP_TO_EDGE)),
    ] {
        // SAFETY: plain GL calls.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, s as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, t as GLint);
        }
        let tb = draw_tri(&gl).draw.textures[0];
        assert_eq!((tb.wrap_s, tb.wrap_t), want, "wrap 0x{s:x}/0x{t:x}");
    }
}

/// An ETC1 chain (gl_test 126 etcmip's: 16x16, five levels) reaches the
/// backend as one: its format, a mipmap filter and all five levels
/// (the PowerVR's twiddled descriptor walks `mip_levels`).
#[test]
fn an_etc1_chain_reaches_the_backend_with_its_levels() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let blocks = [0u8; 16 * 8];
    // SAFETY: plain GL calls; `blocks` holds the largest level's 16 blocks.
    unsafe {
        let mut tex = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        for l in 0..5 {
            let side = 16 >> l;
            let n = ((side + 3) / 4) * ((side + 3) / 4) * 8;
            glCompressedTexImage2D(
                GL_TEXTURE_2D,
                l,
                GL_ETC1_RGB8_OES,
                side,
                side,
                0,
                n,
                blocks.as_ptr() as *const c_void,
            );
        }
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    let tb = draw_tri(&gl).draw.textures[0];
    assert_eq!((tb.format, tb.mip_filter, tb.mip_levels), (GLES_TEXFMT_ETC2_RGB, 1, 5));
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn the_sampler_stops_at_the_last_level_anyone_filled() {
    /* glTexStorage2D declares the whole chain; only the levels the
     * application uploads may be sampled (Qt prefilters part of a light
     * probe's chain and caps the rest with GL_TEXTURE_MAX_LEVEL). */
    let gl = Gl::new(16, 16);
    textured(&gl);
    let px = [0u8; 8 * 8 * 4];
    // SAFETY: plain GL calls; `px` outlives them.
    unsafe {
        let mut tex = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexStorage2D(GL_TEXTURE_2D, 4, GL_RGBA8, 8, 8);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(draw_tri(&gl).draw.textures[0].mip_levels, 1, "declared, nothing written");
    // SAFETY: as above; the level-1 upload is 4x4 RGBA8.
    unsafe {
        glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    }
    assert_eq!(draw_tri(&gl).draw.textures[0].mip_levels, 2, "levels 0 and 1 hold texels");
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(draw_tri(&gl).draw.textures[0].mip_levels, 4, "the whole chain");
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 1) };
    assert_eq!(draw_tri(&gl).draw.textures[0].mip_levels, 2, "the application capped the sampler");
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 0) };
    assert_eq!(draw_tri(&gl).draw.textures[0].mip_levels, 1);
}

#[test]
fn rendering_into_a_level_marks_it_written() {
    /* Qt prefilters a light probe level by level through an FBO. */
    let gl = Gl::new(16, 16);
    textured(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        let (mut tex, mut fb) = (0, 0);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexStorage2D(GL_TEXTURE_2D, 4, GL_RGBA8, 8, 8);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 2);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(draw_tri(&gl).draw.textures[0].mip_levels, 3, "levels 0..2 exist now");
}

#[test]
fn mipmap_filters_need_and_use_the_chain() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(4, 4);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    /* (min filter) -> (min_linear, mip_filter) */
    let table = [
        (GL_NEAREST, 0, 0),
        (GL_LINEAR, 1, 0),
        (GL_NEAREST_MIPMAP_NEAREST, 0, 1),
        (GL_LINEAR_MIPMAP_NEAREST, 1, 1),
        (GL_NEAREST_MIPMAP_LINEAR, 0, 2),
        (GL_LINEAR_MIPMAP_LINEAR, 1, 2),
    ];
    for (filter, min_linear, mip_filter) in table {
        // SAFETY: plain GL call.
        unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, filter as GLint) };
        let tb = draw_tri(&gl).draw.textures[0];
        assert_eq!(tb.mip_levels, 3, "4x4 -> 2x2 -> 1x1");
        assert_eq!((tb.min_linear, tb.mip_filter), (min_linear, mip_filter), "min filter 0x{filter:x}");
    }
}

/// A texture whose GL base format has no alpha says so on the bind
/// (`no_alpha`), so a backend can read alpha 1 whatever the RGBA8
/// storage's alpha byte holds; RGBA does not.
#[test]
fn a_texture_without_alpha_says_so_on_the_bind() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let rgb = [0u8; 4 * 4 * 3];
    // SAFETY: `rgb` holds the 4x4 RGB image; plain GL calls.
    unsafe {
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGB as GLint,
            4,
            4,
            0,
            GL_RGB,
            GL_UNSIGNED_BYTE,
            rgb.as_ptr() as *const c_void,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    assert_eq!(draw_tri(&gl).draw.textures[0].no_alpha, 1);
    texture_rgba(4, 4);
    assert_eq!(draw_tri(&gl).draw.textures[0].no_alpha, 0);
}

/// A depth texture is sampled as luminance, (d, d, d, 1), where
/// GL_OES_depth_texture is claimed (`depth_luminance`), and as ES 3.0's
/// red, (d, 0, 0, 1), elsewhere; a colour texture never is.
#[test]
fn a_depth_texture_samples_as_luminance_where_the_extension_is_claimed() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let want = u8::from(crate::gl::state::DEPTH_TEXTURE_EXTENSIONS);
    for (fmt, ty) in [(GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT), (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8)] {
        let px = [0u8; 4 * 4 * 4];
        // SAFETY: `px` covers a 4x4 image of up to 4 bytes a texel.
        unsafe {
            glTexImage2D(GL_TEXTURE_2D, 0, fmt as GLint, 4, 4, 0, fmt, ty, px.as_ptr() as *const c_void);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let tb = draw_tri(&gl).draw.textures[0];
        assert_eq!((tb.format, tb.depth_luminance), (GLES_TEXFMT_R32F, want), "0x{fmt:x}");
    }
    texture_rgba(4, 4);
    assert_eq!(draw_tri(&gl).draw.textures[0].depth_luminance, 0);
}

/// The depth texel (x, y) of level 0 of texture `name`.
fn depth_texel(gl: &Gl, name: GLuint, x: usize, y: usize) -> f32 {
    let t = &gl.ctx().objs().textures[name as usize];
    let pitch = t.level_pitch(t.width) as usize;
    // SAFETY: the level's storage holds its rows of R32F texels.
    unsafe { (t.mem.cpu as *const f32).add(t.level_off[0] as usize / 4 + y * pitch + x).read() }
}

/// Depth a draw renders into a depth texture stays in the backend's
/// buffer until the texture is next read: a draw that samples it first
/// has the kick that rendered it waited for and the backend's depth
/// written into the texels (`backend::depth_resolve`, once per render),
/// whose stamp moves; a sub-image write resolves before it writes, so the
/// rest of the level keeps the rendered depth; a backend that holds
/// nothing leaves the texels, and is not asked again for that render.
#[test]
fn rendered_depth_reaches_the_texels_when_the_texture_is_next_read() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let mut depth: GLuint = 0;
    let zeros = [0u16; 64];
    // SAFETY: room for one name; `zeros` holds an 8x8 GL_UNSIGNED_SHORT image.
    unsafe {
        glGenTextures(1, &mut depth);
        glBindTexture(GL_TEXTURE_2D, depth);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            (if crate::REPORT_ES2 { GL_DEPTH_COMPONENT } else { GL_DEPTH_COMPONENT16 }) as GLint,
            8,
            8,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_SHORT,
            zeros.as_ptr() as *const c_void,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    let colour = texture_rgba(8, 8); /* bound to unit 0 while rendering: no feedback loop */
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glEnable(GL_DEPTH_TEST);
    }
    let render = || {
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glBindTexture(GL_TEXTURE_2D, colour);
        }
        draw_tri(&gl);
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glBindTexture(GL_TEXTURE_2D, depth);
        }
    };
    let id = context::ds_object_id(gl.ctx().objs().textures[depth as usize].serial, true);
    let pitch = gl.ctx().objs().textures[depth as usize].level_pitch(8);
    render();
    assert!(gl.depth_resolves().is_empty(), "rendering resolves nothing");
    /* (a) sampled: resolved once, after the render's kick completed */
    gl.set_resolve_depth(Some(0.5));
    let gen = gl.ctx().objs().textures[depth as usize].content_gen;
    let finishes = gl.finishes();
    let tb = draw_tri(&gl).draw.textures[0];
    let r = gl.depth_resolves();
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!((r[0].id, r[0].w, r[0].h, r[0].pitch), (id, 8, 8, pitch));
    assert!(r[0].finishes > finishes, "the render was waited for first");
    assert_ne!(tb.content_gen, gen, "the texels' stamp moved");
    assert_eq!((depth_texel(&gl, depth, 0, 0), depth_texel(&gl, depth, 7, 7)), (0.5, 0.5));
    draw_tri(&gl);
    assert!(gl.depth_resolves().is_empty(), "no render since: nothing to resolve");
    if crate::REPORT_ES2 && !crate::gl::state::DEPTH_TEXTURE_EXTENSIONS {
        return; /* no depth sub-image on an ES 2.0 surface without the extensions (the V3D's) */
    }
    /* (b) a sub-image write: resolved before the write */
    render();
    gl.set_resolve_depth(Some(0.75));
    let one = [0xffffu16];
    // SAFETY: `one` holds a 1x1 GL_UNSIGNED_SHORT image.
    unsafe {
        glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            0,
            0,
            1,
            1,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_SHORT,
            one.as_ptr() as *const c_void,
        )
    };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.depth_resolves().len(), 1);
    assert_eq!((depth_texel(&gl, depth, 0, 0), depth_texel(&gl, depth, 1, 0)), (1.0, 0.75));
    draw_tri(&gl);
    assert!(gl.depth_resolves().is_empty(), "the write did not ask again");
    /* (c) the backend holds nothing: the texels stay, asked once */
    render();
    gl.set_resolve_depth(None);
    draw_tri(&gl);
    draw_tri(&gl);
    assert_eq!(gl.depth_resolves().len(), 1);
    assert_eq!((depth_texel(&gl, depth, 0, 0), depth_texel(&gl, depth, 1, 0)), (1.0, 0.75));
}

/// `TEST_EXTRA_SAMPLED` holding the fixed-point depth words' class while it
/// lives (made after the rig, whose lock keeps other tests out).
#[cfg(not(feature = "report-es2"))]
struct DepthWords;
#[cfg(not(feature = "report-es2"))]
impl DepthWords {
    fn sampled() -> DepthWords {
        use crate::backend::{gles_texfmt_bit, GLES_TEXFMT_Z24X8, TEST_EXTRA_SAMPLED};
        TEST_EXTRA_SAMPLED.store(gles_texfmt_bit(GLES_TEXFMT_Z24X8), core::sync::atomic::Ordering::Relaxed);
        DepthWords
    }
}
#[cfg(not(feature = "report-es2"))]
impl Drop for DepthWords {
    fn drop(&mut self) {
        crate::backend::TEST_EXTRA_SAMPLED.store(0, core::sync::atomic::Ordering::Relaxed);
    }
}

/// On a back end that samples `GLES_TEXFMT_Z24X8` a fixed-point depth
/// texture is 24-bit words from its upload on, a float one R32F as
/// elsewhere, and every way depth takes keeps the value: an upload; the
/// texels a draw hands the back end's plane (`GlesDraw::depth_texels`, told
/// apart by `depth_texels_unorm24`); the rendered depth resolved into them,
/// around which a sub-image leaves the rest, and which stays as it was
/// when the back end holds nothing; a depth blit between two of them (to
/// and from a renderbuffer's plane: tests/es3_blit_ds.rs).
#[test]
#[cfg(not(feature = "report-es2"))] /* a blit, the sized depth formats */
fn a_fixed_point_depth_texture_is_words_where_the_back_end_samples_them() {
    use crate::backend::{GLES_TEXFMT_R32F, GLES_TEXFMT_Z24X8};
    use crate::gl::framebuffer::glBlitFramebuffer;
    const TOP: u32 = 0xff_ffff;
    let gl = Gl::new(16, 16);
    let _words = DepthWords::sampled();
    textured(&gl);
    let word = |t: GLuint, x: usize, y: usize| depth_texel(&gl, t, x, y).to_bits();
    let texfmt = |t: GLuint| gl.ctx().objs().textures[t as usize].texfmt;
    let depth_tex = |ifmt: GLenum, format: GLenum, type_: GLenum, texel: &[u8]| {
        let mut t: GLuint = 0;
        let px = texel.repeat(64);
        // SAFETY: room for one name; `px` holds an 8x8 image of (format, type_).
        unsafe {
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, 8, 8, 0, format, type_, px.as_ptr() as *const c_void);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{ifmt:x}");
        t
    };
    /* uploads: the depth of each transfer type to 24 bits */
    let d16 = depth_tex(GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, &0x4000u16.to_ne_bytes());
    let d24 = depth_tex(GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, &u32::MAX.to_ne_bytes());
    let word_24_8 = 0x1234_5677u32.to_ne_bytes();
    let d24s8 = depth_tex(GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, &word_24_8);
    let d32f = depth_tex(GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT, &0.25f32.to_ne_bytes());
    for t in [d16, d24, d24s8] {
        assert_eq!(texfmt(t), GLES_TEXFMT_Z24X8);
    }
    assert_eq!(texfmt(d32f), GLES_TEXFMT_R32F);
    let sixteen = (f64::from(0x4000) / 65535.0 * f64::from(TOP)).round() as u32;
    assert_eq!((word(d16, 0, 0), word(d24, 7, 7), word(d24s8, 3, 2)), (sixteen, TOP, 0x12_3456));
    assert_eq!(depth_texel(&gl, d32f, 7, 7), 0.25);

    /* a render: the first draw hands the uploaded words over */
    let colour = texture_rgba(8, 8);
    let mut fbo = [0 as GLuint; 2];
    // SAFETY: room for two names, plain GL calls.
    unsafe {
        glGenFramebuffers(2, fbo.as_mut_ptr());
        glBindFramebuffer(GL_FRAMEBUFFER, fbo[0]);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, d16, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glEnable(GL_DEPTH_TEST);
        glBindTexture(GL_TEXTURE_2D, d32f);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.depth_texels_unorm24 && !d.depth_texels.is_null());
    // SAFETY: a texel of the live texture's rows.
    assert_eq!(unsafe { d.depth_texels.read() }.to_bits(), sixteen);
    assert!(draw_tri(&gl).draw.depth_texels.is_null(), "handed over once");
    let sample = |t: GLuint| {
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glBindTexture(GL_TEXTURE_2D, t);
        }
        draw_tri(&gl)
    };
    /* the back end holds nothing for it: the words stay */
    gl.set_resolve_depth(None);
    sample(d16);
    assert_eq!((gl.depth_resolves().len(), word(d16, 5, 5)), (1, sixteen));
    /* the rendered depth, then a sub-image over a texel of it */
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, d32f);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo[0]);
    }
    draw_tri(&gl);
    gl.set_resolve_depth(Some(0.5));
    assert_eq!(sample(d16).draw.textures[0].format, GLES_TEXFMT_Z24X8);
    let one = [0xffffu16];
    // SAFETY: `one` holds a 1x1 GL_UNSIGNED_SHORT image.
    unsafe {
        let px = one.as_ptr() as *const c_void;
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, px);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!((word(d16, 0, 0), word(d16, 1, 0), word(d16, 7, 7)), (TOP, 0x80_0000, 0x80_0000));

    /* a depth blit of the whole image (into another D16: a D24 destination
     * is another format) */
    let to = depth_tex(GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, &0x4000u16.to_ne_bytes());
    // SAFETY: plain GL calls.
    unsafe {
        for (target, f, t) in [(GL_READ_FRAMEBUFFER, fbo[0], d16), (GL_DRAW_FRAMEBUFFER, fbo[1], to)] {
            glBindFramebuffer(target, f);
            glFramebufferTexture2D(target, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, 0, 0);
            glFramebufferTexture2D(target, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, t, 0);
        }
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_DEPTH_BUFFER_BIT, GL_NEAREST);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!((word(to, 0, 0), word(to, 1, 0)), (TOP, 0x80_0000));
}

/// A colour texture and a depth texture (8x8) attached to a new
/// framebuffer object, left bound; the depth texture's name second.
fn colour_depth_fbo() -> (GLuint, GLuint, GLuint) {
    let mut depth: GLuint = 0;
    let zeros = [0u16; 64];
    // SAFETY: room for one name; `zeros` holds an 8x8 GL_UNSIGNED_SHORT image.
    unsafe {
        glGenTextures(1, &mut depth);
        glBindTexture(GL_TEXTURE_2D, depth);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            (if crate::REPORT_ES2 { GL_DEPTH_COMPONENT } else { GL_DEPTH_COMPONENT16 }) as GLint,
            8,
            8,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_SHORT,
            zeros.as_ptr() as *const c_void,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    let colour = texture_rgba(8, 8);
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    (fbo, colour, depth)
}

/// Context A of a share group renders into a colour and a depth texture,
/// its kick is submitted and still running, and then context B of the
/// same group (made current with no wait, as eglMakeCurrent does) uses
/// the textures. B sees A's render kick: B's draw sampling the colour
/// texture carries it as the binding's `target_kick` (what a backend's
/// copy of the texels waits for and is keyed on), and B's write into the
/// texture waits for it first. Kept per context, B saw 0 and only a
/// finish at every context switch kept it right (three.js drawn into a
/// Slint window: a page context renders, Slint's context samples).
#[test]
fn a_context_of_the_share_group_sees_the_render_another_context_left_running() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let (_fbo, colour, depth) = colour_depth_fbo();
    let render = draw_tri(&gl);
    // SAFETY: plain GL call.
    unsafe { glFlush() };
    assert!(gl.kick_pending(render.kick), "A's render is submitted and still running");
    let a: *mut GlContext = gl.ctx();
    let (group, mut surface, format) = (gl.ctx().group, gl.ctx().default_surface, gl.ctx().default_format);
    // SAFETY: A's surface outlives B; tests are serialised; A is made current again below.
    let b = unsafe { context::gl_context_create_for_surface(&mut surface, 16, 16, format, 1, group) };
    assert!(!b.is_null());
    // SAFETY: `b` is the live context just made, current now.
    let bc = unsafe { &*b };
    assert_eq!(bc.group, group);
    for (what, ti) in [("colour", colour), ("depth", depth)] {
        assert_eq!(framebuffer::texture_target_use(bc, ti as usize), render.kick, "B sees A's {what} render");
    }
    gl.clear_recordings();
    textured(&gl);
    // SAFETY: plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, colour) };
    let sampled = draw_tri(&gl);
    assert_eq!(sampled.draw.textures[0].target_kick, render.kick, "B's draw names A's render kick");
    let finishes = gl.finishes();
    let texel = [0u8; 4];
    // SAFETY: `texel` holds one RGBA pixel.
    unsafe {
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, texel.as_ptr() as *const c_void)
    };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.finishes() > finishes, "B's write waited for the GPU first");
    assert!(!gl.kick_pending(render.kick), "A's render is done before B writes the texels");
    // SAFETY: `b` is ours; A is live.
    unsafe {
        context::gl_context_destroy(b);
        context::gl_context_set_current(a);
    }
}

/// glmark2 shadow's frame on the PowerVR (pvr-depth-resolve): the frame
/// open on the window when the render into a depth texture starts is
/// submitted by that draw (the backend's frame split), and the render is
/// the NEXT kick. The stamps the draw took while it was built named the
/// kick being recorded then, the window's; they move to the kick the
/// backend put the draw in (`restamp_draw`): the render-into stamps of
/// both attachments and the sampled texture's last use. So the draw that
/// samples the depth submits that kick and waits for it before the
/// resolve. With kicks that complete at their submit (linux.c, and the
/// usual case on the board) the window's kick is done by then, and a
/// stamp left on it waited for nothing: the resolve ran while the render
/// was still being recorded.
#[test]
fn a_render_that_ends_the_open_frame_is_stamped_with_the_kick_holding_it() {
    let gl = Gl::new(16, 16);
    gl.set_kick_lag(Some(0));
    textured(&gl);
    let (fbo, colour, depth) = colour_depth_fbo();
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    draw_tri(&gl);
    let window = gl.kick_id();
    assert!(gl.kick_pending(window), "the window's frame is open");
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glBindTexture(GL_TEXTURE_2D, colour); /* sampled while rendering into it: only stamps here */
    }
    let render = draw_tri(&gl);
    assert_eq!(gl.submitted(), window, "the render's draw submitted the window's frame");
    assert!(!gl.kick_pending(window), "and it completed at once");
    assert_eq!(render.kick, window + 1, "the render is the next kick");
    for (what, ti) in [("depth", depth), ("colour", colour)] {
        assert_eq!(framebuffer::texture_target_use(gl.ctx(), ti as usize), render.kick, "{what} render-into stamp");
    }
    assert_eq!(gl.ctx().objs().textures[colour as usize].last_use, render.kick, "the sampled texture's last use");
    /* the ground: back to the window, sampling the depth */
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, depth);
    }
    gl.set_resolve_depth(Some(0.5));
    let flushes = gl.flushes();
    draw_tri(&gl);
    let r = gl.depth_resolves();
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0].flushes > flushes, "the render's kick was submitted before the resolve: {r:?}");
    assert_eq!(depth_texel(&gl, depth, 7, 7), 0.5);
}

/// The same stamps protect a CPU write: glTexSubImage2D into a texture
/// a split-off render still has open, and glBufferSubData into the
/// buffer that render reads, wait for (or step around) the render's kick
/// rather than the completed one before it. The mock flags a write that
/// lands under a kick still to run.
#[test]
fn a_cpu_write_after_a_render_that_ended_the_open_frame_waits_for_its_kick() {
    let gl = Gl::new(16, 16);
    gl.set_kick_lag(Some(0));
    let prog = gl.program("uv.vert", "texture.frag");
    let vbo = buffer_with(GL_ARRAY_BUFFER, dword_bytes(&TRI));
    // SAFETY: plain GL calls; the vertices come from `vbo`.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(0);
    }
    let sampled = texture_rgba(4, 4);
    let (fbo, colour, _) = colour_depth_fbo();
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, sampled);
    }
    draw_tri(&gl);
    let window = gl.kick_id();
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo) };
    let render = draw_tri(&gl);
    assert_eq!((gl.submitted(), render.kick), (window, window + 1));
    assert_eq!(gl.ctx().buffer_record(vbo).unwrap().last_use, render.kick, "the vertex buffer's last use");
    assert_eq!(gl.ctx().objs().textures[sampled as usize].last_use, render.kick);
    /* the render target, written by the CPU while its kick is open */
    let flushes = gl.flushes();
    let px = [0xffu8; 4];
    // SAFETY: `px` holds a 1x1 RGBA image; `TRI` covers the bytes passed.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, colour);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
        glBufferSubData(GL_ARRAY_BUFFER, 0, 16, TRI.as_ptr() as *const c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.flushes() > flushes, "the render's kick was submitted before the write");
    assert!(!gl.kick_pending(render.kick));
    assert_eq!(gl.take_faults(), Vec::<String>::new());
}

#[test]
fn odd_width_texture_reports_the_even_row_pitch() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(5, 3);
    let tb = draw_tri(&gl).draw.textures[0];
    assert_eq!((tb.width, tb.height), (5, 3));
    assert_eq!(tb.stride_texels, 6, "rows are padded to whole pixel pairs");
}

#[test]
/* a BUG test until upstream fixed it (7e76640) */
fn odd_width_texture_bytes_cover_the_padded_rows() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(5, 3);
    assert_eq!(draw_tri(&gl).draw.textures[0].bytes, 6 * 3 * 4);
}

#[test]
fn external_xrgb_texture_is_flagged_bgra() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let mut t: GLuint = 0;
    let surface = gl.ctx().default_surface; /* any live allocation will do */
    gl.gpu_render(surface.gpu, &[0; 16 * 16 * 4]); /* the image holds pixels */
    // SAFETY: valid out pointer and descriptor; plain calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        assert_eq!(gl_texture_attach_external(&surface, 16, 16, GLES_SURF_XRGB8888, core::ptr::null_mut()), 0);
    }
    let tb = draw_tri(&gl).draw.textures[0];
    assert_eq!(tb.bgra, 1);
    forget_external(&gl, t);
    assert_eq!(tb.format, GLES_TEXFMT_RGBA8);
    assert_eq!(tb.base_gpu, surface.gpu);
    assert_eq!(tb.bytes, 16 * 16 * 4);
}

#[test]
fn external_rgb565_texture_is_two_bytes_per_texel() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let mut t: GLuint = 0;
    let surface = gl.ctx().default_surface;
    gl.gpu_render(surface.gpu, &[0; 16 * 8 * 2]); /* the image holds pixels */
    // SAFETY: valid out pointer and descriptor; plain calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        assert_eq!(gl_texture_attach_external(&surface, 16, 8, GLES_SURF_RGB565, core::ptr::null_mut()), 0);
    }
    let tb = draw_tri(&gl).draw.textures[0];
    assert_eq!(tb.format, GLES_TEXFMT_RGB565);
    assert_eq!(tb.bytes, 16 * 8 * 2);
    assert_eq!(tb.bgra, 0);
    forget_external(&gl, t);
}

#[test]
fn samplers_follow_their_gluniform1i_units() {
    let gl = Gl::new(16, 16);
    let prog = gl.program("uv.vert", "texture2.frag");
    // SAFETY: plain GL calls; valid names; TRI is a static.
    let (a, b) = unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glActiveTexture(GL_TEXTURE3);
        let a = texture_rgba(2, 2);
        glActiveTexture(GL_TEXTURE1);
        let b = texture_rgba(8, 8);
        glUniform1i(glGetUniformLocation(prog, c"u_tex0".as_ptr()), 3);
        glUniform1i(glGetUniformLocation(prog, c"u_tex1".as_ptr()), 1);
        (a, b)
    };
    let d = draw_tri(&gl).draw;
    assert_eq!(d.num_textures, 2);
    let by_binding = |n: u8| d.textures[..2].iter().find(|t| t.unit == n).expect("sampler binding");
    /* GlesTextureBind::unit is the sampler binding, not the GL unit */
    assert_eq!(by_binding(0).base_gpu, gl.ctx().objs().textures[a as usize].mem.gpu);
    assert_eq!(by_binding(0).width, 2);
    assert_eq!(by_binding(1).base_gpu, gl.ctx().objs().textures[b as usize].mem.gpu);
    assert_eq!(by_binding(1).width, 8);
}

/// An array of samplers is ONE row (the online compiler's
/// `reflect::sampler_row`) whose element k reads binding `binding + k`,
/// and every element is bound: texture2.frag's two samplers stand in as
/// `u_tex[2]`. Binding only the row's own binding -- the loop before
/// 2026-09-23 -- drew with element 1 unbound.
#[test]
fn every_element_of_a_sampler_array_is_bound() {
    let gl = Gl::new(16, 16);
    let prog = gl.program("uv.vert", "texture2.frag");
    {
        let p = &mut gl.ctx().objs().programs[obj_index(prog)];
        let mut table: Vec<ShcUniform> =
            p.rfs.uniform_table().iter().filter(|u| u.dword_off != SHC_UNIFORM_NO_BLOCK).copied().collect();
        let mut row = *p.rfs.uniform_table().iter().find(|u| u.dword_off == SHC_UNIFORM_NO_BLOCK).unwrap();
        util::set_name(&mut row.name, b"u_tex");
        (row.binding, row.array_len, row.dwords) = (0, 2, 2);
        table.push(row);
        let table: &'static [ShcUniform] = Vec::leak(table);
        p.rfs.uniforms = table.as_ptr();
        p.rfs.num_uniforms = table.len() as u16;
        (p.fs_sampler_unit[0], p.fs_sampler_unit[1]) = (3, 1);
    }
    // SAFETY: plain GL calls; valid names; TRI is a static.
    let (a, b) = unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glActiveTexture(GL_TEXTURE3);
        let a = texture_rgba(2, 2);
        glActiveTexture(GL_TEXTURE1);
        let b = texture_rgba(8, 8);
        (a, b)
    };
    let d = draw_tri(&gl).draw;
    assert_eq!(d.num_textures, 2, "both elements are bound");
    let by_binding = |n: u8| d.textures[..2].iter().find(|t| t.unit == n).expect("sampler binding");
    assert_eq!(by_binding(0).base_gpu, gl.ctx().objs().textures[a as usize].mem.gpu);
    assert_eq!(by_binding(1).base_gpu, gl.ctx().objs().textures[b as usize].mem.gpu);
}

/// The GC7000's sixteen vertex units (`GLES_VS_TEX_UNITS`) at the draw:
/// a vertex stage with a sampler array of `n` (9..16) elements on units
/// 0..n-1 carries all `n` bindings, each its own texture.
#[cfg(feature = "gpu-vivante")]
#[test]
fn the_gc7000_vertex_stage_carries_up_to_sixteen_samplers() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    let textures: Vec<GLuint> = (0..16u32)
        .map(|k| {
            // SAFETY: plain GL call.
            unsafe { glActiveTexture(GL_TEXTURE0 + k) };
            texture_rgba(k as i32 + 1, 1)
        })
        .collect();
    for n in 9..=16u8 {
        {
            let p = &mut gl.ctx().objs().programs[obj_index(prog)];
            let mut table: Vec<ShcUniform> =
                p.rvs.uniform_table().iter().filter(|u| u.dword_off != SHC_UNIFORM_NO_BLOCK).copied().collect();
            let mut row = ShcUniform::ZERO;
            util::set_name(&mut row.name, b"u_s");
            (row.dword_off, row.gl_type, row.binding, row.array_len, row.dwords) =
                (SHC_UNIFORM_NO_BLOCK, GL_SAMPLER_2D as u16, 0, u16::from(n), u16::from(n));
            table.push(row);
            let table: &'static [ShcUniform] = Vec::leak(table);
            p.rvs.uniforms = table.as_ptr();
            p.rvs.num_uniforms = table.len() as u16;
            for k in 0..16u8 {
                p.vs_sampler_unit[k as usize] = k;
            }
            keep_sampler_facts(p); /* the program linked without one */
        }
        let d = draw_tri(&gl).draw;
        assert_eq!(d.num_vs_textures, n, "{n} vertex samplers");
        for k in 0..n {
            let t = d.vs_textures[..n as usize].iter().find(|t| t.unit == k).expect("sampler binding");
            assert_eq!(t.base_gpu, gl.ctx().objs().textures[textures[k as usize] as usize].mem.gpu, "binding {k}");
            assert_eq!(t.width, k as u32 + 1, "binding {k}");
        }
    }
}

#[test]
fn sampler_without_a_usable_texture_is_left_to_the_backend() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    assert_eq!(draw_tri(&gl).draw.num_textures, 0, "nothing bound");
    let mut t: GLuint = 0;
    // SAFETY: valid out pointer; plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t); /* no glTexImage2D: no storage */
    }
    assert_eq!(draw_tri(&gl).draw.num_textures, 0, "no storage");
}

#[test]
fn program_without_samplers_binds_no_texture() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    texture_rgba(4, 4);
    assert_eq!(draw_tri(&gl).draw.num_textures, 0);
}
