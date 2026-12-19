// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL's incomplete texture (GL ES 2.0 section 3.7.10).

use super::*;

/// A minification filter that uses mipmaps needs the whole chain. Without
/// it the texture is incomplete and samples (0,0,0,1); the core used to
/// demote the filter and sample level 0 instead, which showed an
/// application's mistake as a picture rather than as black.
#[test]
fn a_mipmap_filter_without_a_chain_is_an_incomplete_texture() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(4, 4); /* one level */
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint) };
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 1);

    /* a filter that does not use mipmaps makes it complete again */
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint) };
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 0);
}

/// The counters a board record carries (issue #13: the i.MX8MP has no
/// console, so its glmark2 record said "0 failed" while terrain raised
/// GL errors and sampled an incomplete texture). Read as differences:
/// they are process-wide totals.
#[test]
fn the_record_counters_count_incomplete_texture_draws_and_gl_errors() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(4, 4); /* one level */
    let draws = incomplete_texture_draws();
    let (raised, recorded) = (context::gl_errors_raised(), context::gl_errors_recorded());

    /* incomplete under a mipmap filter: counted once per draw */
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint) };
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 1);
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 1);
    assert_eq!(incomplete_texture_draws() - draws, 2, "two draws sampled an incomplete texture");
    /* complete again: not counted */
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint) };
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 0);
    assert_eq!(incomplete_texture_draws() - draws, 2, "a complete texture is not counted");
    assert_eq!(
        (context::gl_errors_raised() - raised, context::gl_errors_recorded() - recorded),
        (0, 0),
        "nothing so far raised a GL error"
    );

    /* two errors with no glGetError between them: both raised, only the
     * first recorded (ES 2.0 2.5, the first error is kept) */
    // SAFETY: plain GL calls; the enum is invalid on purpose.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, 0x1234, 0);
        glTexParameteri(GL_TEXTURE_2D, 0x1234, 0);
    }
    assert_eq!(context::gl_errors_raised() - raised, 2);
    assert_eq!(context::gl_errors_recorded() - recorded, 1, "the second error was masked by the first");
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    /* after the read, the next error is recorded again */
    // SAFETY: as above.
    unsafe { glTexParameteri(GL_TEXTURE_2D, 0x1234, 0) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    assert_eq!((context::gl_errors_raised() - raised, context::gl_errors_recorded() - recorded), (3, 2));
    /* the C views read the same counters */
    assert_eq!(yakogl_incomplete_texture_draws(), incomplete_texture_draws());
    assert_eq!(context::yakogl_gl_errors_raised(), context::gl_errors_raised());
    assert_eq!(context::yakogl_gl_errors_recorded(), context::gl_errors_recorded());
}

/// The counters saturate instead of wrapping.
#[test]
fn a_record_counter_stays_at_its_maximum() {
    let n = AtomicU32::new(u32::MAX - 1);
    context::count_saturating(&n);
    assert_eq!(n.load(Ordering::Relaxed), u32::MAX);
    context::count_saturating(&n);
    assert_eq!(n.load(Ordering::Relaxed), u32::MAX, "no wrap to 0");
}

/// A cube map needs all six faces at one size.
#[test]
#[cfg_attr(
    all(feature = "no-shader-table", feature = "report-es2"),
    ignore = "GLSL ES 3.00 test shader (cube.vert) in a build that reports ES 2.0"
)]
fn a_cube_map_missing_a_face_is_incomplete() {
    let gl = Gl::new(16, 16);
    es3_prog(&gl, "cube.frag");
    let px = std::vec![0u8; 4 * 4 * 4];
    bind_new_tex(GL_TEXTURE_CUBE_MAP);
    // SAFETY: `px` holds each 4x4 face.
    unsafe {
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        for f in 0..5u32 {
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                4,
                4,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
        }
    }
    assert_eq!(draw_strip(&gl).draw.textures[0].incomplete, 1, "five faces of six");

    // SAFETY: `px` holds the sixth 4x4 face.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
            0,
            GL_RGBA as GLint,
            4,
            4,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        )
    };
    assert_eq!(draw_strip(&gl).draw.textures[0].incomplete, 0, "all six at one size");
}

/// ES 2.0 without GL_OES_texture_npot: a non-power-of-two texture is
/// complete only when it is clamped on both axes and filtered without
/// mipmaps. ES 3.0 dropped the rule, and so does the extension, which
/// the ES 2.0 surface claims (texture::NPOT_RESTRICTED).
#[test]
fn a_npot_texture_is_complete_only_where_the_version_allows_it() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(5, 4);
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint) };

    /* repeat on both axes: ES 2.0 without the extension says incomplete */
    let want = u8::from(crate::gl::texture::NPOT_RESTRICTED);
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, want, "NPOT, repeat");

    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    }
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 0, "NPOT, clamped on both axes");

    /* one axis left repeating is not enough */
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT as GLint) };
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, want, "NPOT, T repeats");

    /* S alone, and mirrored repeat, are the same rule (dEQP
     * texture.completeness.2d.npot_s_repeat, npot_mirrored_repeat) */
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT as GLint);
    }
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, want, "NPOT, S repeats");
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_MIRRORED_REPEAT as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_MIRRORED_REPEAT as GLint);
    }
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, want, "NPOT, mirrored repeat");
}

/// Level `level` of a 2D texture, `w x h` texels of `format`.
fn level_image(level: GLint, w: i32, h: i32, format: GLenum) {
    let bpp = match format {
        GL_RGBA => 4,
        GL_RGB => 3,
        GL_LUMINANCE_ALPHA => 2,
        _ => 1,
    };
    let texels = std::vec![0x40u8; (w * h * bpp).max(4) as usize];
    // SAFETY: `texels` holds the image at unpack alignment 1.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(
            GL_TEXTURE_2D,
            level,
            format as GLint,
            w,
            h,
            0,
            format,
            GL_UNSIGNED_BYTE,
            texels.as_ptr() as *const c_void,
        );
    }
}

/// A `size x size` texture with a mipmap min filter and every level of
/// its chain, except `skip`; level `other` in `other_format`. dEQP
/// texture.completeness.2d's set-up, which `dEQP-GLES2.functional.
/// texture.completeness.2d.*` on the i.MX8MP (99fc5c9d) found this GL
/// core misjudging: 12 named cases sampled a picture where ES 2.0 3.7.10
/// requires (0,0,0,1), or raised an error 3.7.1 does not have.
fn mip_chain(size: i32, skip: Option<GLint>, other: Option<(GLint, GLenum)>) -> GLuint {
    let t = bind_new_tex(GL_TEXTURE_2D);
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    let levels = 1 + (31 - (size as u32).leading_zeros()) as GLint;
    for l in 0..levels {
        if Some(l) == skip {
            continue;
        }
        let format = match other {
            Some((k, f)) if k == l => f,
            _ => GL_RGBA,
        };
        level_image(l, (size >> l).max(1), (size >> l).max(1), format);
    }
    t
}

/// A level of the chain never specified (missing_level_1, missing_level_3):
/// incomplete until it is, whatever the highest level uploaded.
///
/// Revert check: take `level_defined` out of `incomplete_reason` and the
/// hole is invisible (`levels` is 7 either way).
#[test]
fn a_hole_in_the_mip_chain_is_incomplete() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    for skip in [1, 3] {
        mip_chain(64, Some(skip), None);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 1, "level {skip} missing");
        level_image(skip, 64 >> skip, 64 >> skip, GL_RGBA);
        assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 0, "level {skip} supplied");
    }
}

/// A level of another format than level 0 (format_mismatch_rgb_rgba and
/// the three others): incomplete under a mipmap filter, no GL error.
#[test]
fn a_level_of_another_format_is_incomplete() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    for (base, other) in
        [(GL_RGB, GL_RGBA), (GL_RGBA, GL_RGB), (GL_LUMINANCE, GL_LUMINANCE_ALPHA), (GL_LUMINANCE_ALPHA, GL_LUMINANCE)]
    {
        let t = bind_new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL calls.
        unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint) };
        for l in 0..5 {
            level_image(l, 16 >> l, 16 >> l, if l == 1 { other } else { base });
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "no error for a mismatched level (3.7.1)");
        assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 1, "{base:#x} with level 1 as {other:#x}");
        /* the same level in level 0's format makes it complete */
        level_image(1, 8, 8, base);
        assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 0, "texture {t}");
    }
}

/// A level 0 with a zero side (not_positive_level_0): the levels after it
/// are no error, and the texture is incomplete.
#[test]
fn a_zero_sized_level_0_is_incomplete_and_later_levels_are_no_error() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    bind_new_tex(GL_TEXTURE_2D);
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint) };
    level_image(0, 0, 0, GL_RGBA);
    assert_eq!(gl.error(), GL_NO_ERROR);
    for l in 1..5 {
        level_image(l, 16 >> l, 16 >> l, GL_RGBA);
        assert_eq!(gl.error(), GL_NO_ERROR, "level {l} after a 0x0 level 0 is no error");
    }
    /* A 0x0 level 0 lays out no storage, so the draw binds nothing for
     * the unit: the back end's unbound-sampler rule samples (0,0,0,1)
     * (gc-backend 00d8b62f). The later levels must not have changed
     * that by giving the texture storage of their own. */
    let t = &gl.ctx().objs().textures[gl.ctx().bound_texture_2d[0] as usize];
    assert_eq!((t.level_defined & 1, t.level_bad & 1, t.width, t.height), (1, 1, 0, 0));
    assert_eq!(draw_tri(&gl).draw.num_textures, 0, "no storage: left to the back end's black");
    /* and without a mipmap filter too: level 0 has nothing to sample */
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint) };
    assert_eq!(draw_tri(&gl).draw.num_textures, 0);
}

/// A 1x1 image past the chain's last level (extra_level): ignored, as
/// 3.7.10 ignores levels past q; no error, and the texture is complete.
/// It was GL_INVALID_VALUE, which failed the dEQP case on the error.
#[test]
fn a_level_past_the_chain_is_ignored_and_no_error() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    mip_chain(64, None, None);
    level_image(8, 1, 1, GL_RGBA);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 0);
    /* one that is not 1x1 does not fit anything and is recorded as such */
    level_image(8, 2, 2, GL_RGBA);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 0, "past the chain: not part of it");
}

/// A non-power-of-two base with a mipmap filter (npot_size): ES 2.0
/// 3.7.1 without GL_OES_texture_npot refuses a level above 0 that is not
/// a power of two with GL_INVALID_VALUE. With the extension (and in ES
/// 3.0) the level is taken, and the texture is incomplete until its whole
/// chain is there (15x15: 7x7, 3x3, 1x1), then complete under REPEAT.
#[test]
fn a_npot_level_above_0_follows_the_version() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    bind_new_tex(GL_TEXTURE_2D);
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint) };
    level_image(0, 15, 15, GL_RGBA);
    assert_eq!(gl.error(), GL_NO_ERROR);
    level_image(1, 7, 7, GL_RGBA);
    let restricted = crate::gl::texture::NPOT_RESTRICTED;
    let want = if restricted { GL_INVALID_VALUE } else { GL_NO_ERROR };
    assert_eq!(gl.error(), want, "a NPOT level 1");
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 1, "levels 2 and 3 missing");
    level_image(2, 3, 3, GL_RGBA);
    level_image(3, 1, 1, GL_RGBA);
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, u8::from(restricted), "the whole chain");
}

/// GL_OES_texture_npot, glmark2's terrain: an 800x600 RGBA texture,
/// glGenerateMipmap, LINEAR_MIPMAP_LINEAR and REPEAT (or MIRRORED_REPEAT)
/// on both axes is complete, with no GL error, in every build. Every
/// backend holds the chain (`npot_mip_chains`) and the draw samples all
/// ten levels with a linear mip filter: the GC7000's shape at its one
/// 800-texel chain pitch, the PowerVR's at the 1024 of the power-of-two
/// extent it lays the chain out in (texture.rs `pot_chain_layout`; it
/// sampled the base level alone until 2026-10-08). The wrap is the
/// application's either way.
///
/// Revert check: put `crate::REPORT_ES2` back for NPOT_RESTRICTED in
/// texture.rs and the report-es2 builds fail here on the error and on
/// the incomplete flag.
#[test]
fn a_generated_npot_chain_is_complete_with_repeat() {
    for holds_chain in [false, true] {
        let gl = Gl::new(16, 16);
        if holds_chain {
            gl.backend_like_gc7000();
        }
        textured(&gl);
        texture_rgba(800, 600);
        // SAFETY: plain GL calls.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT as GLint);
        }
        assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 1, "{holds_chain}: no chain yet");
        // SAFETY: plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(gl.error(), GL_NO_ERROR, "{holds_chain}: glGenerateMipmap of 800x600");
        let b = draw_tri(&gl).draw.textures[0];
        assert_eq!(b.incomplete, 0, "{holds_chain}: complete, mipmapped, REPEAT");
        assert_eq!((b.width, b.height), (800, 600));
        assert_eq!((b.wrap_s, b.wrap_t), (GLES_WRAP_REPEAT, GLES_WRAP_REPEAT));
        assert_eq!((b.linear_filter, b.min_linear), (1, 1));
        assert_eq!((b.mip_levels, b.mip_filter), (10, 2), "{holds_chain}: levels sampled, mip filter");
        assert_eq!(b.stride_texels, if holds_chain { 800 } else { 1024 }, "{holds_chain}: stride");
        // SAFETY: plain GL calls.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_MIRRORED_REPEAT as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_MIRRORED_REPEAT as GLint);
        }
        let b = draw_tri(&gl).draw.textures[0];
        assert_eq!(b.incomplete, 0, "{holds_chain}: MIRRORED_REPEAT");
        assert_eq!((b.wrap_s, b.wrap_t), (GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_MIRRORED_REPEAT));
    }
}

/// glmark2 terrain's path on the PowerVR's shape: a NPOT texture whose
/// chain was laid out (glGenerateMipmap) is rendered into through a
/// framebuffer. The render target is level 0 at the chain's power-of-two
/// pitch (`GlesDraw::target_pitch` 16 for a 10-wide level 0 of the 16x8
/// chain), and glReadPixels reads its rows at that pitch. Before, a
/// level whose pitch was not its pair-padded width was no render target.
#[test]
fn a_powervr_npot_chain_renders_at_its_power_of_two_pitch() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    let tex = texture_rgba(10, 6);
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let (gpu, off1) = {
        let t = &gl.ctx().objs_ref().textures[tex as usize];
        assert_eq!((t.pot_chain, t.chain_levels, t.level_pitch_at(0)), (true, 4, 16));
        (t.mem.gpu, t.level_off[1])
    };
    let src = texture_rgba(4, 4);
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindTexture(GL_TEXTURE_2D, src);
    }
    let d = draw_tri(&gl).draw;
    assert_eq!((d.target_gpu, d.target_w, d.target_h, d.target_pitch), (gpu, 10, 6, 16));
    assert_eq!(crate::backend::draw_pitch(&d), 16);
    /* level 1 (5x3) is a target too, at its pitch of 8 */
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 1);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    let d = draw_tri(&gl).draw;
    assert_eq!((d.target_gpu, d.target_w, d.target_h, d.target_pitch), (gpu + off1 as u64, 5, 3, 8));
    /* what the pixel engine wrote at the 16-texel pitch reads back */
    // SAFETY: plain GL calls.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0) };
    let row1: Vec<u8> = (0..40u8).collect();
    gl.gpu_render(gpu + 16 * 4, &row1);
    let mut px = [0u8; 40];
    // SAFETY: `px` holds the 10x1 RGBA8 read.
    unsafe { glReadPixels(0, 1, 10, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(px[..], row1[..], "row 1 at the 16-texel pitch");
}

/// dEQP-GLES2 multisample's draws with alpha to coverage on a 4x target
/// and alpha masked (the constancy cases): every draw, the first one
/// too, runs the same fragment program, the sample-kill variant's blend
/// variant for the colour mask -- the kill epilogue, never the program's
/// own code -- whatever colour the draw's vertices carry. A first draw
/// compiled without the epilogue would draw where its twin later does
/// not (the constancy cases' green quad under the red one).
#[cfg(all(feature = "shaderc-online", feature = "gpu-powervr"))]
#[test]
fn every_alpha_to_coverage_draw_runs_the_sample_kill_variant_from_the_first() {
    const VS: &str = "attribute highp vec4 p; attribute mediump vec4 a_color; varying mediump vec4 v_color; \
                      void main(){ gl_Position = p; v_color = a_color; }";
    const FS: &str = "varying mediump vec4 v_color;\nvoid main()\n{\n    gl_FragColor = v_color;\n}\n";
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    gl.ctx().default_samples = 4;
    let prog = online_program(VS, FS);
    let own = gl.ctx().objs().programs[obj_index(prog)].rfs.usc_words().to_vec();
    let colours: [[f32; 12]; 2] = [
        [0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5, 0.0, 1.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.5, 1.0, 0.0, 0.0, 1.0],
    ];
    // SAFETY: a NUL-terminated name.
    let ca = unsafe { glGetAttribLocation(prog, c"a_color".as_ptr()) };
    assert!(ca >= 0);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_SAMPLE_ALPHA_TO_COVERAGE);
        glColorMask(1, 1, 1, 0);
        glEnableVertexAttribArray(ca as GLuint);
    }
    let key = shaderc::SHC_BLEND_KEY_REPLACE | shaderc::shc_blend_key_mask_off(0b1000);
    let mut first = None;
    for k in 0..8 {
        // SAFETY: as above.
        unsafe { glVertexAttribPointer(ca as GLuint, 4, GL_FLOAT, 0, 0, colours[k % 2].as_ptr() as *const c_void) };
        let d = draw_tri(&gl).draw;
        // SAFETY: the variant lives in the draw path's cache.
        let fs = unsafe { &*d.fs };
        assert_eq!((fs.uses_discard, fs.blend_key, d.alpha_to_coverage), (1, key, true), "draw {k}");
        assert_ne!(fs.usc_words(), &own[..], "draw {k}: not the program's own code");
        let at = (d.fs_usc_gpu, fs.usc_words().to_vec());
        assert_eq!(first.get_or_insert_with(|| at.clone()), &at, "draw {k}: the first draw's program");
    }
}
