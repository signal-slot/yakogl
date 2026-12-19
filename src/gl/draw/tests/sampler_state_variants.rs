// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! sampler-state variants (shaderc::LodKey).

use super::*;

/// Switch (a), end to end through the GL: a fragment shader that samples
/// a varying with exact gradients runs them while the bound texture has
/// a mipmap filter, and runs the program `pvr_proj_lod = 0` compiles --
/// dword for dword, uploaded -- while it has none; the key follows
/// glTexParameter, a sampler object and glUniform1i re-pointing the
/// sampler at another unit, with no hook, and a variant is compiled
/// and uploaded once.
#[cfg(all(feature = "shaderc-online", feature = "gpu-powervr"))]
#[test]
fn a_plain_texture_draws_the_fragment_shader_without_gradients() {
    const VS: &str = "attribute vec4 p; varying vec2 uv; void main(){ uv = p.xy; gl_Position = p; }";
    const FS: &str = "precision mediump float; uniform sampler2D s; varying vec2 uv; \
                      void main(){ gl_FragColor = texture2D(s, uv); }";
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    /* the reference: the fragment shader as pvr_proj_lod = 0 compiles it,
     * released before the program compiles (the cache keys on the text) */
    let off = {
        crate::shaderc::pvr_set_proj_lod(0);
        let src = std::format!("{FS}\0");
        let mut sh = ShcShader::ZERO;
        let compile = crate::shaderc::online::SHC_ONLINE.compile.unwrap();
        // SAFETY: a NUL-terminated source and a real output; no log.
        let rc = unsafe {
            compile(crate::shaderc::SHC_STAGE_FRAGMENT, src.as_ptr() as *const _, &mut sh, core::ptr::null_mut(), 0)
        };
        assert_eq!(rc, 0);
        let code = sh.usc_words().to_vec();
        shaderc::release_shader(&sh);
        crate::shaderc::pvr_set_proj_lod(crate::shaderc::PVR_PROJ_LOD_DEFAULT);
        code
    };
    let prog = online_program(VS, FS);
    let own = gl.ctx().objs().programs[obj_index(prog)].rfs.usc_words().to_vec();
    assert_ne!(own, off, "the program samples with gradients");
    let t0 = mipmapped_texture(0, GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR);
    let t1 = mipmapped_texture(1, GL_LINEAR, GL_LINEAR);

    let d = draw_tri(&gl).draw;
    assert_eq!(stage_code(&gl, &d, true), own, "a mipmap filter: the gradients");
    assert_eq!(prog_gpu(&gl, prog).lod_sense, [0, 1], "binding 0 of the fragment stage, mip_free");

    set_filters(t0, 0, GL_LINEAR, GL_LINEAR);
    let d = draw_tri(&gl).draw;
    assert_eq!(stage_code(&gl, &d, true), off, "no mipmap filter: the switch-off program");
    let plain_usc = d.fs_usc_gpu;

    set_filters(t0, 0, GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR);
    let d = draw_tri(&gl).draw;
    assert_eq!(stage_code(&gl, &d, true), own, "a mipmap filter again");

    /* a sampler object's filters replace the texture's (ES 3.0 3.8.2) */
    let mut smp: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::es3::glGenSamplers(1, &mut smp);
        crate::gl::es3::glSamplerParameteri(smp, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        crate::gl::es3::glBindSampler(0, smp);
    }
    gl.mem_events();
    let d = draw_tri(&gl).draw;
    assert_eq!(stage_code(&gl, &d, true), off, "the sampler object has no mipmap filter");
    assert_eq!(d.fs_usc_gpu, plain_usc, "the same key: the variant uploaded before");
    assert!(gl.mem_events().is_empty(), "nothing compiled or uploaded again");
    // SAFETY: plain GL call.
    unsafe { crate::gl::es3::glBindSampler(0, 0) };

    /* the sampler uniform re-pointed at unit 1, which holds a plain texture */
    // SAFETY: plain GL calls on the current program.
    unsafe { glUniform1i(glGetUniformLocation(prog, c"s".as_ptr()), 1) };
    let d = draw_tri(&gl).draw;
    assert_eq!(stage_code(&gl, &d, true), off, "unit 1: no mipmap filter");
    // SAFETY: as above.
    unsafe { glUniform1i(glGetUniformLocation(prog, c"s".as_ptr()), 0) };
    let d = draw_tri(&gl).draw;
    assert_eq!(stage_code(&gl, &d, true), own, "unit 0: the gradients");

    /* the switch off: the sensitivity is asked after the next link */
    crate::shaderc::shc_set_lod_variants(0, -1);
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(prog) };
    set_filters(t0, 0, GL_LINEAR, GL_LINEAR);
    let d = draw_tri(&gl).draw;
    crate::shaderc::shc_set_lod_variants(1, -1);
    assert_eq!(stage_code(&gl, &d, true), own, "switch (a) off: the program's own");
    let _ = t1;
}

/// The cube key's filter rule (`cube_filters_see_seams`): any LINEAR tap
/// (mag LINEAR, or min LINEAR / LINEAR_MIPMAP_*) is keyed, NEAREST with
/// NEAREST or NEAREST_MIPMAP_NEAREST is not, and NEAREST_MIPMAP_LINEAR
/// is keyed only by a LINEAR mag filter (its taps are NEAREST texels).
#[test]
fn the_cube_key_follows_the_filters() {
    for (min, mag, keyed) in [
        (GL_NEAREST, GL_NEAREST, false),
        (GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST, false),
        (GL_NEAREST_MIPMAP_LINEAR, GL_NEAREST, false),
        (GL_NEAREST_MIPMAP_LINEAR, GL_LINEAR, true),
        (GL_NEAREST, GL_LINEAR, true),
        (GL_LINEAR, GL_NEAREST, true),
        (GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST, true),
        (GL_LINEAR_MIPMAP_LINEAR, GL_NEAREST, true),
        (GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR, true),
    ] {
        assert_eq!(cube_filters_see_seams(min, mag), keyed, "min {min:#x} mag {mag:#x}");
    }
}

/// `LodKey::ret32` from the draw's state: of the bindings the
/// sensitivity names, those whose bound texture is stored R32F (a depth
/// texture, `GL_DEPTH_COMPONENT`) take the bit, and an RGBA8 texture or a
/// binding outside the sensitivity does not. GPU-independent (the V3D's
/// program records ask for it), so checked in the online build these
/// helpers run in. Revert check: without the texfmt test every texture
/// takes the bit.
#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d"), not(feature = "report-es2")))]
#[test]
fn the_ret32_key_bit_follows_the_bound_textures_format() {
    const VS: &str = "attribute vec4 p; varying vec2 v; void main(){ v = p.xy; gl_Position = p; }";
    const FS: &str = "precision mediump float; varying vec2 v; uniform sampler2D s; \
                      void main(){ gl_FragColor = texture2D(s, v); }";
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    let prog = online_program(VS, FS);
    let sense = shaderc::LodKey { ret32: 1, ..shaderc::LodKey::NONE };
    let key = |gl: &Gl| -> shaderc::LodKey {
        let c = gl.ctx();
        let p = &c.objs_ref().programs[obj_index(prog)];
        stage_lod_key(c, sense, &p.rfs, &p.fs_sampler_unit)
    };
    let _rgba = texture_rgba(4, 4);
    assert_eq!(key(&gl).ret32, 0, "an RGBA8 texture at binding 0");
    let mut depth = 0;
    // SAFETY: plain GL calls; a 4x4 depth texture with no data.
    unsafe {
        glGenTextures(1, &mut depth);
        glBindTexture(GL_TEXTURE_2D, depth);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            (if crate::REPORT_ES2 { GL_DEPTH_COMPONENT } else { GL_DEPTH_COMPONENT24 }) as GLint,
            4,
            4,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(key(&gl).ret32, 1, "a depth texture (R32F) at binding 0");
    let c = gl.ctx();
    let p = &c.objs_ref().programs[obj_index(prog)];
    let none = shaderc::LodKey::NONE;
    assert_eq!(stage_lod_key(c, none, &p.rfs, &p.fs_sampler_unit), none, "no sensitivity, no key");
}

/// `LodKey::mip_free` on a shadow binding (issue #29129): a shadow
/// look-up is sensitive to it whatever its coordinate (its compare per
/// texel reads the level(s) the filter picks,
/// `powervr::select::pcf_reads_levels`), and the GL core keys it for a
/// depth texture of one level only while the minification and
/// magnification filters are the same within the level and the compare
/// mode is on, with `shadow_linear` saying which filter (the variant
/// compiles that filter's look-up alone). Revert check: without the
/// sensitivity the fragment stage's is 0 here (the coordinate is
/// computed, so it takes no exact gradients); without the filter rule
/// the mixed pairs are keyed; without the compare rule compare mode
/// NONE is keyed; without `shadow_linear` the LINEAR pairs read (1, 0).
#[cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
#[test]
fn a_shadow_binding_is_mip_free_while_one_filter_reads_one_level() {
    const VS: &str = "#version 300 es\nin vec4 p; out vec3 v; void main(){ v = p.xyz; gl_Position = p; }";
    const FS: &str = "#version 300 es\nprecision mediump float; uniform mediump sampler2DShadow s; in vec3 v; \
                      out vec4 o; void main(){ o = vec4(texture(s, v * 0.5 + 0.25)); }";
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    let prog = online_program(VS, FS);
    let mut depth = 0;
    // SAFETY: plain GL calls; a 4x4 depth texture of one level, no data.
    unsafe {
        glGenTextures(1, &mut depth);
        glBindTexture(GL_TEXTURE_2D, depth);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT24 as GLint,
            4,
            4,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
    }
    set_filters(depth, 0, GL_LINEAR, GL_LINEAR);
    draw_tri(&gl);
    let sense = shaderc::LodKey::from_bits(prog_gpu(&gl, prog).lod_sense[1]);
    assert_eq!((sense.mip_free, sense.shadow_linear), (1, 1), "the shadow look-up's binding 0");
    let key = |gl: &Gl| -> (u32, u32) {
        let c = gl.ctx();
        let p = &c.objs_ref().programs[obj_index(prog)];
        let k = stage_lod_key(c, sense, &p.rfs, &p.fs_sampler_unit);
        (k.mip_free, k.shadow_linear)
    };
    /* (mip_free, shadow_linear) */
    for (min, mag, keyed) in [
        (GL_LINEAR, GL_LINEAR, (1, 1)),
        (GL_NEAREST, GL_NEAREST, (1, 0)),
        (GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR, (1, 1)),
        (GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST, (1, 0)),
        (GL_NEAREST, GL_LINEAR, (0, 0)),
        (GL_LINEAR, GL_NEAREST, (0, 0)),
        (GL_NEAREST_MIPMAP_LINEAR, GL_LINEAR, (0, 0)),
    ] {
        set_filters(depth, 0, min, mag);
        assert_eq!(key(&gl), keyed, "min {min:#x} mag {mag:#x}");
    }
    /* the compare function bound now (`compare_func`), with either
     * filter: LESS .. GEQUAL keyed, NEVER and ALWAYS read when the
     * shader runs; none where the binding is not keyed mip_free.
     * Revert check: without the key's function `compare_func` is 0. */
    let func = |gl: &Gl| -> u64 {
        let c = gl.ctx();
        let p = &c.objs_ref().programs[obj_index(prog)];
        stage_lod_key(c, sense, &p.rfs, &p.fs_sampler_unit).compare_func
    };
    assert_eq!(func(&gl), 0, "the default function LEQUAL, but no mip_free here (NEAREST_MIPMAP_LINEAR)");
    for (min, mag) in [(GL_LINEAR, GL_LINEAR), (GL_NEAREST, GL_NEAREST)] {
        set_filters(depth, 0, min, mag);
        assert_eq!(func(&gl), 4, "the default function: LEQUAL, 1 + 3");
        for f in GL_NEVER..=GL_ALWAYS {
            // SAFETY: a plain GL call on the bound texture.
            unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_FUNC, f as GLint) };
            let want = if f == GL_NEVER || f == GL_ALWAYS { 0 } else { u64::from(1 + f - GL_NEVER) };
            assert_eq!(func(&gl), want, "min {min:#x} mag {mag:#x} function {f:#x}");
        }
        // SAFETY: a plain GL call on the bound texture.
        unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_FUNC, GL_LEQUAL as GLint) };
    }
    /* a sampler object's function replaces the texture's (ES 3.0 3.8.2) */
    let mut smp: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        crate::gl::es3::glGenSamplers(1, &mut smp);
        crate::gl::es3::glSamplerParameteri(smp, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        crate::gl::es3::glSamplerParameteri(smp, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        crate::gl::es3::glSamplerParameteri(smp, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
        crate::gl::es3::glSamplerParameteri(smp, GL_TEXTURE_COMPARE_FUNC, GL_GREATER as GLint);
        crate::gl::es3::glBindSampler(0, smp);
    }
    assert_eq!(key(&gl), (1, 1));
    assert_eq!(func(&gl), 5, "the sampler object's GREATER, 1 + 4");
    // SAFETY: plain GL call.
    unsafe { crate::gl::es3::glBindSampler(0, 0) };
    assert_eq!(func(&gl), 4, "the texture's LEQUAL again");
    /* a draw takes the variant of that key, both words through the
     * back end's `sampler_variant` */
    set_filters(depth, 0, GL_LINEAR, GL_LINEAR);
    draw_tri(&gl);
    let keyed = prog_gpu(&gl, prog)
        .lod_var
        .iter()
        .any(|v| v.used && !v.missing && v.key[1].shadow_linear == 1 && v.key[1].compare_func == 4);
    assert!(keyed, "the draw's variant is keyed LINEAR and LEQUAL, and compiled");

    /* the compare mode NONE: the base program, which returns the depth */
    set_filters(depth, 0, GL_LINEAR, GL_LINEAR);
    // SAFETY: a plain GL call on the bound texture.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_MODE, GL_NONE as GLint) };
    assert_eq!(key(&gl), (0, 0), "compare mode NONE");
    assert_eq!(func(&gl), 0, "compare mode NONE: no function");
}
