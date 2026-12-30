// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! attribute locations at the edge of the table.

use super::*;

/// basic(), with a_pos (VS input 0) moved to GLSL `location` and read from generic attribute 0.
fn a_pos_at_location(gl: &Gl, location: u8) -> RecordedDraw {
    let prog = basic(gl);
    {
        let p = &mut gl.ctx().objs().programs[obj_index(prog)];
        let i = (0..p.rvs.num_attribs as usize).find(|&i| p.rvs.attribs[i].location == 0).unwrap();
        p.rvs.attribs[i].location = location;
        keep_vertex_inputs(p);
        if location < 16 {
            p.attrib_app_index[location as usize] = 0;
        }
    }
    // SAFETY: TRI is a static.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    one(gl)
}

/// Native cube step C: the table's cube program is pco's native cube
/// (glsl2usc hands pco a real samplerCube; emit.rs sets the flag), and
/// the draw binds the TPU's twiddled copy for it by default, with no
/// switch involved -- on the PowerVR only.
#[test]
#[cfg(feature = "gpu-powervr")]
fn the_tables_cube_program_is_native_and_gets_the_copy() {
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true);
    let p = es3_prog(&gl, "cube.frag");
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].rfs.native_cube, 1, "the table row says native");
    let cube = bind_new_tex(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_CUBE_MAP, 1, GL_RGBA8, 4, 4) };
    let _ = cube;
    let d = draw_strip(&gl).draw;
    assert_eq!(d.textures[0].type_, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, "the TPU's own cube");
}

#[test]
#[cfg_attr(
    all(feature = "no-shader-table", feature = "report-es2"),
    ignore = "GLSL ES 3.00 test shader (cube.vert) in a build that reports ES 2.0"
)]
fn a_sampler_cube_reads_the_units_cube_map_as_one_tall_texture() {
    let gl = Gl::new(16, 16);
    /* glTexStorage leaves the texels undefined: the test checks the binding only */
    gl.allow_uninit_reads(true);
    stacked_cube_prog(&gl);
    /* a 2D texture on the same unit is not what the samplerCube reads */
    texture_rgba(8, 8);
    let cube = bind_new_tex(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_CUBE_MAP, 1, GL_RGBA8, 3, 3) };
    let d = draw_strip(&gl).draw;
    assert_eq!(d.num_textures, 1);
    let t = &d.textures[0];
    let tex = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.base_gpu, t.width, t.height, t.stride_texels), (tex.mem.gpu, 3, 18, 4));
    assert_eq!(t.bytes, 4 * 18 * 4, "the stacked rows at the pair-padded pitch");
    assert_eq!(t.format, GLES_TEXFMT_RGBA8);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR's native cube */
fn a_native_cube_is_copied_again_after_a_render_into_it_without_a_rebind() {
    /* gl::native_cube: the copy's staleness is asked at every draw. A
     * cube bound once, rendered into through a framebuffer and sampled
     * by the next draw -- no rebind, no CPU write -- is copied again. */
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true);
    let cube_prog = es3_prog(&gl, "cube.frag");
    let cube = bind_new_tex(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_CUBE_MAP, 1, GL_RGBA8, 4, 4) };
    /* the program says it samples the TPU's own cube (what the online
     * compiler records with pvr_native_cube on) */
    gl.ctx().objs().programs[obj_index(cube_prog)].rfs.native_cube = 1;
    let copies = crate::gl::native_cube::copies;
    let n0 = copies();
    let d = draw_strip(&gl).draw;
    assert_eq!(d.textures[0].type_, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, "the TPU's own cube");
    assert_eq!(copies() - n0, 1, "copied once");
    draw_strip(&gl);
    assert_eq!(copies() - n0, 1, "the same texels: kept");
    /* render into its +X face; the cube stays bound on its unit */
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_X, cube, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    basic(&gl);
    draw_tri(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFlush();
        glUseProgram(cube_prog);
    }
    gl.draws();
    let d = draw_strip(&gl).draw;
    assert_eq!(d.textures[0].type_, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE);
    assert_eq!(copies() - n0, 2, "the render made the copy stale: copied again");
    gl.ctx().objs().programs[obj_index(cube_prog)].rfs.native_cube = 0;
    let d = draw_strip(&gl).draw;
    assert_eq!(d.textures[0].type_, GLES_TEXTYPE_CUBE, "a stacked-cube program: the stacked image");
}

/// The PowerVR's native 2D array (gl::native_array, pvr_native_array;
/// docs/es3/pvr-2darray.md section 10, test 11): a program whose record
/// says native array (bit 1) binds the twiddled layer-major copy -- one
/// layer's size, `layers` layers of 4 KiB each -- copied once and kept
/// while the texels stand; a stacked program (the flag clear, the
/// table's rows) binds the stacked image as before; and the cube bit
/// alone does not touch an array.
#[test]
#[cfg(all(feature = "gpu-powervr", not(feature = "report-es2")))] /* an ES 3.0 target, entry point or type */
fn a_native_array_program_binds_the_twiddled_layer_major_copy() {
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true);
    let prog = es3_prog(&gl, "array.frag");
    let arr = bind_new_tex(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, 4, 2, 3) };
    let tex_gpu = gl.ctx().objs_ref().textures[arr as usize].mem.gpu;
    /* the table's row samples the stacked image */
    assert_eq!(gl.ctx().objs().programs[obj_index(prog)].rfs.native_cube, 0);
    let d = draw_strip(&gl).draw;
    assert_eq!((d.textures[0].type_, d.textures[0].height, d.textures[0].layers), (GLES_TEXTYPE_2D_ARRAY, 6, 3));
    /* what the online compiler records with pvr_native_array on */
    gl.ctx().objs().programs[obj_index(prog)].rfs.native_cube = 2;
    let copies = crate::gl::native_array::copies;
    let n0 = copies();
    let d = draw_strip(&gl).draw;
    let t = &d.textures[0];
    assert_eq!(t.type_, GLES_TEXTYPE_2D_ARRAY_TWIDDLED, "the TPU's own layers");
    assert_eq!((t.width, t.height, t.stride_texels, t.layers), (4, 2, 4, 3), "one layer's size, the count");
    assert_eq!(t.bytes, 3 * crate::gl::native_array::LAYER_ALIGN, "three layers, 4 KiB each");
    assert_ne!(t.base_gpu, tex_gpu, "the copy, not the storage");
    assert_eq!(t.content_gen, 0, "a copy kept by the GL core: no stamp");
    assert_eq!(copies() - n0, 1, "copied once");
    draw_strip(&gl);
    assert_eq!(copies() - n0, 1, "the same texels: kept");
    /* the cube bit alone is not an array program */
    gl.ctx().objs().programs[obj_index(prog)].rfs.native_cube = 1;
    let d = draw_strip(&gl).draw;
    assert_eq!(d.textures[0].type_, GLES_TEXTYPE_2D_ARRAY, "a native-cube flag binds no array copy");
}

#[test]
#[cfg_attr(
    all(feature = "no-shader-table", feature = "report-es2"),
    ignore = "GLSL ES 3.00 test shader (cube.vert) in a build that reports ES 2.0"
)]
fn a_backend_that_reads_layers_itself_is_given_one_face_and_the_count() {
    /* upstream 976c632: the GC7000's texture unit has a cube map type and
     * a slice stride, so the binding names one face and how many there
     * are; the tall stack above is what a unit without them samples. */
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true);
    gl.backend_like_gc7000();
    stacked_cube_prog(&gl);
    let cube = bind_new_tex(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_CUBE_MAP, 1, GL_RGBA8, 3, 3) };
    let d = draw_strip(&gl).draw;
    assert_eq!(d.num_textures, 1);
    let t = &d.textures[0];
    assert_eq!((t.type_, t.layers), (GLES_TEXTYPE_CUBE, 6));
    assert_eq!((t.width, t.height), (3, 3), "one face, not the stack");
    assert_eq!(t.stride_texels, 4);
    assert_eq!(t.bytes, 4 * 3 * 6 * 4, "the six faces are still in there");
    assert_eq!(gl.ctx().objs().textures[cube as usize].mem.gpu, t.base_gpu);
}

/// A sampler object bound to the unit replaces the texture's filters and
/// wraps at the draw, completeness included, and the texture's own come
/// back when it is unbound (ES 3.0 3.8.2). The draw ignored samplers
/// until 2026-09-24.
#[test]
fn a_bound_sampler_object_overrides_the_textures_filters_and_wraps() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(4, 4); /* min filter NEAREST_MIPMAP_LINEAR, one level: incomplete */
    assert_eq!(draw_tri(&gl).draw.textures[0].incomplete, 1);
    let mut s: GLuint = 0;
    // SAFETY: plain GL calls; `s` is one name.
    unsafe {
        crate::gl::es3::glGenSamplers(1, &mut s);
        crate::gl::es3::glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        crate::gl::es3::glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        crate::gl::es3::glSamplerParameteri(s, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        crate::gl::es3::glBindSampler(0, s);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = draw_tri(&gl).draw.textures[0];
    assert_eq!(t.incomplete, 0, "the sampler's LINEAR needs no chain");
    assert_eq!((t.min_linear, t.linear_filter, t.mip_filter), (1, 0, 0));
    assert_eq!((t.wrap_s, t.wrap_t), (GLES_WRAP_CLAMP_TO_EDGE, GLES_WRAP_REPEAT));
    // SAFETY: plain GL call.
    unsafe { crate::gl::es3::glBindSampler(0, 0) };
    let t = draw_tri(&gl).draw.textures[0];
    assert_eq!((t.incomplete, t.wrap_s), (1, GLES_WRAP_REPEAT), "the texture's own again");
}

/// The depth compare a draw hands the backend (`compare_op`): the
/// texture's GL_TEXTURE_COMPARE_FUNC less GL_NEVER under
/// GL_COMPARE_REF_TO_TEXTURE, 16 (no compare: the depth itself) under
/// GL_NONE, and a bound sampler object's pair in place of the texture's
/// (ES 3.0.6 3.8.2).
/// Revert check: without the fill every draw carries 0 (NEVER).
/// The draw needs the offline table's `uv.vert` (the known gap of a
/// no-table build); what it checks does not depend on the GPU.
#[cfg(not(feature = "no-shader-table"))]
#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn the_depth_compare_comes_from_the_texture_or_the_bound_sampler() {
    let gl = Gl::new(16, 16);
    textured(&gl);
    texture_rgba(4, 4);
    let op = |gl: &Gl| draw_tri(gl).draw.textures[0].compare_op;
    assert_eq!(op(&gl), 16, "GL_NONE by default: no compare");
    // SAFETY: plain GL calls on the bound texture.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
    }
    assert_eq!(op(&gl), 3, "the default function, GL_LEQUAL");
    // SAFETY: as above.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_FUNC, GL_GREATER as GLint) };
    assert_eq!(op(&gl), 4);
    let mut s: GLuint = 0;
    // SAFETY: plain GL calls; `s` is one name.
    unsafe {
        crate::gl::es3::glGenSamplers(1, &mut s);
        crate::gl::es3::glSamplerParameteri(s, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
        crate::gl::es3::glSamplerParameteri(s, GL_TEXTURE_COMPARE_FUNC, GL_NOTEQUAL as GLint);
        crate::gl::es3::glBindSampler(0, s);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(op(&gl), 5, "the sampler's GL_NOTEQUAL, not the texture's GL_GREATER");
    // SAFETY: plain GL call.
    unsafe { crate::gl::es3::glBindSampler(0, 0) };
    assert_eq!(op(&gl), 4, "the texture's own again");
    /* a fixed-point depth texture sets bit 3 (its reference is
     * clamped); a float one does not */
    for (ifmt, fmt, ty, want) in [
        (GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, 4 | 8),
        (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, 4 | 8),
        (GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT, 4),
    ] {
        if crate::REPORT_ES2 && ifmt == GL_DEPTH_COMPONENT32F {
            continue; /* ES 3.0's: no float depth texture on the ES 2.0 surface */
        }
        let px = [0u8; 4 * 4 * 8];
        // SAFETY: `px` covers a 4x4 image of up to 8 bytes a texel.
        unsafe {
            glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, 4, 4, 0, fmt, ty, px.as_ptr() as *const c_void);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{ifmt:x}");
        assert_eq!(op(&gl), want, "0x{ifmt:x}");
    }
}

/// dEQP-GLES2 texture.completeness.cube.extra_level binds its texture to
/// GL_TEXTURE_2D and then specifies six cube faces: they land in the
/// default cube map (binding 0), which the samplerCube then reads and
/// must find complete. Binding 0 sampled nothing before 2026-09-24.
#[test]
#[cfg_attr(
    all(feature = "no-shader-table", feature = "report-es2"),
    ignore = "GLSL ES 3.00 test shader (cube.vert) in a build that reports ES 2.0"
)]
fn a_sampler_reads_the_default_texture_object_at_binding_0() {
    let gl = Gl::new(16, 16);
    stacked_cube_prog(&gl);
    bind_new_tex(GL_TEXTURE_2D);
    let px = [7u8; 2 * 2 * 4];
    for level in 0..2 {
        for f in 0..6 {
            let side = 2 >> level;
            // SAFETY: `px` holds the 2x2 RGBA image, more than the 1x1 reads.
            unsafe {
                glTexImage2D(
                    GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                    level,
                    GL_RGBA as GLint,
                    side,
                    side,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    px.as_ptr() as *const c_void,
                )
            };
        }
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = draw_strip(&gl).draw;
    assert_eq!(d.num_textures, 1, "the default cube map is bound");
    let t = d.textures[0];
    let default = &gl.ctx().objs().textures[crate::gl::texture::default_slot(GL_TEXTURE_CUBE_MAP).unwrap()];
    assert_eq!((t.base_gpu, t.type_, t.incomplete), (default.mem.gpu, GLES_TEXTYPE_CUBE, 0));
}

#[test]
#[cfg_attr(
    all(feature = "no-shader-table", feature = "report-es2"),
    ignore = "GLSL ES 3.00 test shader (cube.vert) in a build that reports ES 2.0"
)]
fn an_etc1_cube_binding_names_level_0_of_all_six_faces() {
    /* the GC7000 descriptor steps from level 0 to level 1 by `bytes`, and
     * a compressed cube's level 0 is six block grids back to back */
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    stacked_cube_prog(&gl);
    let cube = bind_new_tex(GL_TEXTURE_CUBE_MAP);
    let blocks = [7u8; 4 * 8];
    for f in 0..6 {
        // SAFETY: `blocks` holds the 8x8 face's four ETC1 blocks.
        unsafe {
            glCompressedTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_ETC1_RGB8_OES,
                8,
                8,
                0,
                32,
                blocks.as_ptr() as *const c_void,
            )
        };
    }
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = draw_strip(&gl).draw.textures[0];
    assert_eq!((t.type_, t.layers, t.width, t.height), (GLES_TEXTYPE_CUBE, 6, 8, 8));
    assert_eq!((t.format, t.incomplete), (GLES_TEXFMT_ETC2_RGB, 0));
    assert_eq!(t.bytes, 6 * 4 * 8);
    assert_eq!(gl.ctx().objs().textures[cube as usize].mem.gpu, t.base_gpu);
}

#[test]
#[cfg_attr(
    all(feature = "no-shader-table", feature = "report-es2"),
    ignore = "GLSL ES 3.00 test shader (cube.vert) in a build that reports ES 2.0"
)]
fn the_sampler_type_names_the_binding_even_for_a_plain_backend() {
    /* the type travels whatever the backend does with the layers: the
     * PowerVR table ignores it, the GC7000 table picks the descriptor. */
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true);
    stacked_cube_prog(&gl);
    bind_new_tex(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_CUBE_MAP, 1, GL_RGBA8, 3, 3) };
    let t = draw_strip(&gl).draw.textures[0];
    assert_eq!((t.type_, t.layers), (GLES_TEXTYPE_CUBE, 6));
    assert_eq!((t.width, t.height), (3, 18), "the stack, as before");
}

#[test]
#[cfg_attr(
    all(feature = "no-shader-table", feature = "report-es2"),
    ignore = "GLSL ES 3.00 test shader (cube.vert) in a build that reports ES 2.0"
)]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_sampled_cube_map_is_dumped_face_by_face_and_level_by_level() {
    /* upstream 7d1e16c: a light probe that renders flat is either flat in
     * memory, prefiltered into fewer levels than the sampler is allowed
     * past, or stacked in the wrong order, and the binding line cannot
     * tell those apart. */
    let gl = Gl::new(16, 16);
    es3_prog(&gl, "cube.frag");
    let cube = bind_new_tex(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_CUBE_MAP, 2, GL_RGBA16F, 2, 2) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* face f holds the half value f + 1 in R, G and B */
    for f in 0..6u32 {
        let texel: [u16; 4] = [float_to_half(f as f32 + 1.0); 4];
        let px: Vec<u8> = (0..4).flat_map(|_| texel.iter().flat_map(|h| h.to_le_bytes())).collect();
        // SAFETY: four RGBA16F texels.
        unsafe {
            glTexSubImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                0,
                0,
                2,
                2,
                GL_RGBA,
                GL_HALF_FLOAT,
                px.as_ptr() as *const c_void,
            )
        };
    }
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_CUBE_MAP) };
    gl.logs();
    /* off by default: a draw that samples the cube map logs nothing */
    draw_strip(&gl);
    assert!(!gl.logs().iter().any(|l| l.contains("cube")), "the dump is opt-in");
    super::debug_dump_cubes();
    assert!(!gl.logs().iter().any(|l| l.contains("cube")), "the swap's dump too");
    // SAFETY: the library's debug switch; tests are serialised.
    unsafe { super::gl_debug_set_cube_dump(1) };
    draw_strip(&gl);
    let logs = gl.logs();
    let gpu = gl.ctx().objs().textures[cube as usize].mem.gpu;
    assert!(logs.iter().any(|l| l.contains(&std::format!("cube-bind: 0x{gpu:x} unit 0"))), "{logs:?}");
    /* one mean per face, per level: each face keeps its own value */
    let level0 = logs.iter().find(|l| l.contains("cube(draw) level 0")).expect("a level 0 line");
    assert!(level0.contains("(2x2 @0x0): 1.0000 2.0000 3.0000 4.0000 5.0000 6.0000"), "{level0}");
    let level1 = logs.iter().find(|l| l.contains("cube(draw) level 1")).expect("a level 1 line");
    assert!(level1.ends_with(" 1.0000 2.0000 3.0000 4.0000 5.0000 6.0000"), "{level1}");

    let mut measurements = 1; /* the level lines above are one look */

    /* the same atlas is not looked at again until four kicks later, and
     * the binding line is printed every time */
    draw_strip(&gl);
    let logs = gl.logs();
    assert_eq!(logs.iter().filter(|l| l.contains("cube-bind")).count(), 1);
    assert_eq!(logs.iter().filter(|l| l.contains("cube(draw) level 0")).count(), 0, "one look per four kicks");

    /* The swap looks again, from a point where the GPU is provably idle
     * (eglSwapBuffers calls this after the frame's kicks have
     * completed). The same four-kick spacing applies, so the atlas is
     * measured again only once the frame has moved on. */
    super::debug_dump_cubes();
    let logs = gl.logs();
    assert!(logs.iter().any(|l| l.contains("cube-bind") && l.contains("(swap)")), "{logs:?}");
    assert!(!logs.iter().any(|l| l.contains("cube(swap) level")), "too soon: {logs:?}");
    /* five looks at one atlas, and no more, however many draws and swaps
     * sample it (the swap adds a budget of three frames on top) */
    for _ in 0..40 {
        // SAFETY: plain GL call.
        unsafe { glFlush() };
        draw_strip(&gl);
        super::debug_dump_cubes();
        measurements += gl.logs().iter().filter(|l| l.contains("level 0 (2x2")).count();
    }
    assert_eq!(measurements, 5, "the budget of one atlas");
}

#[test]
#[cfg_attr(
    all(feature = "no-shader-table", feature = "report-es2"),
    ignore = "GLSL ES 3.00 test shader (cube.vert) in a build that reports ES 2.0"
)]
fn a_sampler_cube_without_a_cube_map_binds_nothing() {
    let gl = Gl::new(16, 16);
    es3_prog(&gl, "cube.frag");
    texture_rgba(8, 8);
    assert_eq!(draw_strip(&gl).draw.num_textures, 0);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn an_array_sampler_gets_its_layer_count_in_the_same_draw() {
    let gl = Gl::new(16, 16);
    /* glTexStorage leaves the texels undefined: the test checks the binding only */
    gl.allow_uninit_reads(true);
    es3_prog(&gl, "array.frag");
    /* no array bound: the hidden uniform reads 1 (no division by zero) */
    let d = draw_strip(&gl);
    assert_eq!(d.draw.num_textures, 0);
    assert_eq!(d.fs_uniforms[0], 1.0f32.to_bits(), "pvr_layers_layers");

    let arr = bind_new_tex(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, 2, 4, 5) };
    let d = draw_strip(&gl);
    assert_eq!(d.fs_uniforms[0], 5.0f32.to_bits(), "the first draw that binds the array already carries it");
    let t = &d.draw.textures[0];
    assert_eq!(
        (t.base_gpu, t.width, t.height, t.bytes),
        (gl.ctx().objs().textures[arr as usize].mem.gpu, 2, 20, 2 * 20 * 4)
    );
    /* the array on another unit: the sampler's unit has none */
    let prog = gl.ctx().cur_program;
    // SAFETY: plain GL calls.
    unsafe {
        let loc = glGetUniformLocation(prog, c"layers".as_ptr());
        glUniform1i(loc, 2);
        assert_eq!(gl.error(), GL_NO_ERROR, "glUniform1i sets a sampler2DArray");
    }
    let d = draw_strip(&gl);
    assert_eq!((d.draw.num_textures, d.fs_uniforms[0]), (0, 1.0f32.to_bits()));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_vertex_stage_array_sampler_gets_its_layer_count_too() {
    /* Qt Quick 3D's morph targets are a sampler2DArray read in the
     * VERTEX shader (texelFetch indexed by gl_VertexID): its block needs
     * the hidden layer count as much as the fragment stage's, or the
     * shader divides the stacked texture's height by zero. The table has
     * no such vertex shader, so array.frag's reflection stands in for
     * one (as vol_prog does below). */
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true); /* glTexStorage leaves the texels undefined */
    let prog = es3_prog(&gl, "array.frag");
    {
        let p = &mut gl.ctx().objs().programs[obj_index(prog)];
        let table: &'static [ShcUniform] = Vec::leak(p.rfs.uniform_table().to_vec());

        p.rvs.uniforms = table.as_ptr();
        p.rvs.num_uniforms = table.len() as u16;
        p.rvs.uniform_dwords = p.rvs.uniform_dwords.max(1);
        p.vs_sampler_unit = p.fs_sampler_unit;
        if p.vs_uniform_cap == 0 {
            // SAFETY: the program owns its blocks (C heap); the old one
            // is freed and replaced by one the same allocator made.
            unsafe {
                util::free(p.vs_uniforms as *mut c_void);
                p.vs_uniforms = util::calloc(4, 4) as *mut f32;
            }
            p.vs_uniform_cap = 4;
        }
    }
    bind_new_tex(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, 2, 4, 5) };
    let d = draw_strip(&gl);
    assert_eq!(d.vs_uniforms[0], 5.0f32.to_bits(), "the vertex block carries pvr_layers_layers");
    assert_eq!(d.fs_uniforms[0], 5.0f32.to_bits(), "and so does the fragment block");
}

/// array.frag with its sampler reported as a sampler3D: what the translator makes of vol.frag (a sampler2D
/// plus the hidden pvr_layers_ count), which upstream's committed table does not carry.
#[cfg(feature = "gpu-powervr")] /* only the PowerVR table has these shaders */
#[cfg(not(feature = "report-es2"))] /* only the ES 3.0 tests use it */
fn vol_prog(gl: &Gl) -> GLuint {
    let prog = es3_prog(gl, "array.frag");
    let p = &mut gl.ctx().objs().programs[obj_index(prog)];
    let mut table: Vec<ShcUniform> = p.rfs.uniform_table().to_vec();
    let s = table.iter_mut().find(|u| u.dword_off == SHC_UNIFORM_NO_BLOCK).expect("the sampler");
    assert_eq!(s.gl_type, GL_SAMPLER_2D_ARRAY_T);
    s.gl_type = GL_SAMPLER_3D_T;
    let table: &'static [ShcUniform] = Vec::leak(table);
    p.rfs.uniforms = table.as_ptr();
    prog
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_sampler3d_reads_the_3d_binding_as_its_grid() {
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true); /* glTexStorage leaves the texels undefined */
    vol_prog(&gl);
    let d = draw_strip(&gl);
    assert_eq!((d.draw.num_textures, d.fs_uniforms[0]), (0, 1.0f32.to_bits()), "nothing bound: one slice");
    /* a 2D array on the unit is not what a sampler3D reads */
    bind_new_tex(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, 2, 2, 7) };
    let d = draw_strip(&gl);
    assert_eq!((d.draw.num_textures, d.fs_uniforms[0]), (0, 1.0f32.to_bits()));

    let vol = bind_new_tex(GL_TEXTURE_3D);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 3, 2, 5) };
    let d = draw_strip(&gl);
    assert_eq!(d.fs_uniforms[0], 5.0f32.to_bits(), "the slice count, in the same draw");
    assert_eq!(d.draw.num_textures, 1);
    let t = &d.draw.textures[0];
    /* 3 columns x 2 rows of 3x2 slices, sampled as one 9x4 texture at the pair-padded pitch */
    assert_eq!(
        (t.base_gpu, t.width, t.height, t.stride_texels, t.bytes, t.mip_levels),
        (gl.ctx().objs().textures[vol as usize].mem.gpu, 9, 4, 10, 10 * 4 * 4, 1)
    );
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_3d_texture_is_not_sampled_by_a_2d_array_sampler() {
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true);
    es3_prog(&gl, "array.frag");
    bind_new_tex(GL_TEXTURE_3D);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 2, 2, 4) };
    let d = draw_strip(&gl);
    assert_eq!((d.draw.num_textures, d.fs_uniforms[0]), (0, 1.0f32.to_bits()));
}

/// The PowerVR's native 3D texture (gl::native_vol, pvr_native_3d;
/// docs/notes/pvr-3d-native.md): a program whose record says native 3D
/// (bit 2) binds the twiddled copy -- the volume's own size and depth, the
/// levels a mipmap filter walks (the GL core counts one for a grid) -- and
/// kept while the texels stand; the grid program (the flag clear) binds
/// the grid; and the cube bit alone does not touch a volume. A program
/// that only asks `textureSize` of the volume records bit 2 too
/// (`SelOp::VolSize`), so it binds the same copy.
#[test]
#[cfg(all(feature = "gpu-powervr", not(feature = "report-es2")))] /* an ES 3.0 target, entry point or type */
fn a_native_3d_program_binds_the_twiddled_volume_with_its_levels() {
    use crate::gl::native_vol;
    let gl = Gl::new(16, 16);
    gl.allow_uninit_reads(true);
    let prog = vol_prog(&gl);
    let vol = bind_new_tex(GL_TEXTURE_3D);
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage3D(GL_TEXTURE_3D, 3, GL_RGBA8, 4, 4, 4);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_WRAP_R, GL_MIRRORED_REPEAT as GLint);
    }
    let tex_gpu = gl.ctx().objs_ref().textures[vol as usize].mem.gpu;
    /* the grid program: the grid, one level, as before */
    assert_eq!(gl.ctx().objs().programs[obj_index(prog)].rfs.native_cube, 0);
    let d = draw_strip(&gl).draw;
    assert_eq!((d.textures[0].type_, d.textures[0].mip_levels, d.textures[0].mip_filter), (GLES_TEXTYPE_3D, 1, 0));
    /* what the online compiler records with pvr_native_3d on: for a
     * sample, and for a textureSize with no sample alike (bit 2) */
    gl.ctx().objs().programs[obj_index(prog)].rfs.native_cube = 4;
    let n0 = native_vol::copies();
    let d = draw_strip(&gl).draw;
    let t = &d.textures[0];
    assert_eq!(t.type_, GLES_TEXTYPE_3D_TWIDDLED, "the TPU's own 3D texture");
    assert_eq!((t.width, t.height, t.layers), (4, 4, 4), "level 0's size and the depth");
    assert_eq!((t.mip_levels, t.mip_filter), (3, 2), "three levels, LINEAR for the mip filter");
    assert_eq!(t.wrap_r, GLES_WRAP_MIRRORED_REPEAT, "the third axis's wrap reaches the back end");
    assert_eq!(t.bytes, native_vol::copy_bytes((4, 4, 4), 4, 3), "the whole chain to 1x1x1");
    assert_ne!(t.base_gpu, tex_gpu, "the copy, not the storage");
    assert_eq!(t.content_gen, 0, "a copy kept by the GL core: no stamp");
    assert_eq!(native_vol::copies() - n0, 1, "copied once");
    draw_strip(&gl);
    assert_eq!(native_vol::copies() - n0, 1, "the same texels: kept");
    /* no mipmap filter: level 0 alone */
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint) };
    let d = draw_strip(&gl).draw;
    let t = &d.textures[0];
    assert_eq!((t.mip_levels, t.mip_filter, t.bytes), (1, 0, 4 * 4 * 4 * 4), "one level");
    /* the cube bit alone is not a volume program */
    gl.ctx().objs().programs[obj_index(prog)].rfs.native_cube = 1;
    let d = draw_strip(&gl).draw;
    assert_eq!(d.textures[0].type_, GLES_TEXTYPE_3D, "a native-cube flag binds no volume copy");
}

/// `gl_DepthRange`'s rows are found wherever they sit, and they get
/// glDepthRangef's near, far and far - near; nothing else in the block
/// is written.
///
/// Revert check: make `stage_depth_range_rows` find nothing and the
/// three dwords stay at their sentinel.
#[test]
fn the_depth_range_rows_are_filled_from_gl_depth_range() {
    let row = |name: &str, off: u16| ShcUniform {
        name: crate::util::cname(name),
        dword_off: off,
        dwords: 1,
        gl_type: 0x1406,
        ..ShcUniform::ZERO
    };
    let rows = [row("k", 0), row("gl_DepthRange.far", 2), row("gl_DepthRange.near", 1), row("gl_DepthRange.diff", 3)];
    let sh = ShcShader { uniforms: rows.as_ptr(), num_uniforms: rows.len() as u16, ..ShcShader::ZERO };
    assert_eq!(stage_depth_range_rows(&sh), [1, 2, 3]);
    assert_eq!(stage_depth_range_rows(&ShcShader::ZERO), [SHC_UNIFORM_NO_BLOCK; 3]);

    let gl = Gl::new(4, 4);
    let prog = basic(&gl);
    let p = &mut gl.ctx().objs().programs[obj_index(prog)];
    // SAFETY: the program owns its blocks (C heap); the old one is freed
    // and replaced by one the same allocator made.
    unsafe {
        util::free(p.vs_uniforms as *mut c_void);
        p.vs_uniforms = util::calloc(5, 4) as *mut f32;
    }
    p.vs_uniform_cap = 5;
    let (vs, fs) = p.blocks_mut();
    vs.fill(-9.0);
    fs.fill(-9.0);
    let none = [SHC_UNIFORM_NO_BLOCK; 3];
    write_depth_range_rows(p, &[[1, 2, 3], none], [0.25, 0.75]);
    assert_eq!(p.vs_block(), [-9.0, 0.25, 0.75, 0.5, -9.0]);
    assert!(p.fs_block().iter().all(|&v| v == -9.0), "nothing else");
}

/// A draw finds the program's `gl_DepthRange` rows by name once after
/// the link, not at every draw, and still fills them with the range of
/// the draw: glDepthRangef between two draws reaches the second one
/// without another lookup, and a link looks again.
///
/// Revert check: look the rows up at every draw (call
/// `fill_depth_range_uniforms` in `build_common`) and the lookups are
/// two a draw.
#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
#[test]
fn a_program_looks_its_depth_range_rows_up_once_a_link() {
    const VS: &str = "attribute vec4 p; varying float d; \
                      void main(){ d = gl_DepthRange.diff; gl_Position = p; }";
    const FS: &str = "precision mediump float; varying float d; \
                      void main(){ gl_FragColor = vec4(gl_DepthRange.near, gl_DepthRange.far, d, 1.0); }";
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    let prog = online_program(VS, FS);
    let rows = |sh: &ShcShader| stage_depth_range_rows(sh);
    let (vs_rows, fs_rows) = {
        let p = &gl.ctx().objs_ref().programs[obj_index(prog)];
        (rows(&p.rvs), rows(&p.rfs))
    };
    assert_ne!(vs_rows[2], SHC_UNIFORM_NO_BLOCK, "the vertex shader reads gl_DepthRange.diff: {vs_rows:?}");
    assert_ne!(fs_rows[0], SHC_UNIFORM_NO_BLOCK, "the fragment shader reads gl_DepthRange.near: {fs_rows:?}");
    let value = |u: &[u32], row: u16| f32::from_bits(u[usize::from(row)]);

    let scans = || DEPTH_ROW_SCANS.with(|n| n.get());
    let n0 = scans();
    // SAFETY: plain GL call.
    unsafe { crate::gl::state::glDepthRangef(0.25, 0.75) };
    for _ in 0..8 {
        let d = draw_tri(&gl);
        assert_eq!(value(&d.vs_uniforms, vs_rows[2]), 0.5);
        assert_eq!((value(&d.fs_uniforms, fs_rows[0]), value(&d.fs_uniforms, fs_rows[1])), (0.25, 0.75));
    }
    assert_eq!(scans() - n0, 2, "one lookup a stage for eight draws");

    // SAFETY: plain GL call.
    unsafe { crate::gl::state::glDepthRangef(0.0, 0.5) };
    let d = draw_tri(&gl);
    assert_eq!(value(&d.vs_uniforms, vs_rows[2]), 0.5);
    assert_eq!((value(&d.fs_uniforms, fs_rows[0]), value(&d.fs_uniforms, fs_rows[1])), (0.0, 0.5));
    assert_eq!(scans() - n0, 2, "a new range needs no lookup");

    // SAFETY: plain GL calls on the program this test made.
    unsafe {
        glLinkProgram(prog);
        glUseProgram(prog);
    }
    let d = draw_tri(&gl);
    assert_eq!(value(&d.fs_uniforms, fs_rows[1]), 0.5);
    assert_eq!(scans() - n0, 4, "a link looks again");
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn layer_uniform_name_is_matched_on_the_raw_bytes() {
    let gl = Gl::new(16, 16);
    let prog = es3_prog(&gl, "array.frag");
    let arr = bind_new_tex(GL_TEXTURE_2D_ARRAY);
    let p = &mut gl.ctx().objs().programs[obj_index(prog)];
    p.blocks_mut().1[0] = 0.0;
    let mut bound = [0; crate::gl::context::CAP_COMBINED_TEXTURE_UNITS];
    bound[0] = arr;
    let c = gl.ctx();
    c.objs().textures[arr as usize].layers = 7;
    let textures = unsafe { &*(&c.objs_ref().textures as *const [GlTexture; TEXTURE_SLOTS]) };
    fill_sampler_layer_uniforms(&mut c.objs().programs[obj_index(prog)], textures, &bound, &[0; 8]);
    assert_eq!(gl.ctx().objs().programs[obj_index(prog)].fs_block()[0], 7.0);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn a_float_render_target_selects_the_variant_packed_for_its_class() {
    let gl = Gl::new(16, 16);
    let prog = es3_prog(&gl, "cube.frag");
    let plain = draw_strip(&gl).draw;
    assert!(core::ptr::eq(plain.fs, &gl.ctx().objs_ref().programs[obj_index(prog)].rfs));
    /* R32F as GL_EXT_color_buffer_float makes it */
    crate::gl::framebuffer::HOST_R32F_RT.store(true, core::sync::atomic::Ordering::Relaxed);
    for (internal, cls) in [(GL_RGBA16F, 1u32), (GL_R16F, 2), (GL_R32F, 3)] {
        let tex = bind_new_tex(GL_TEXTURE_2D);
        let mut fbo: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glTexStorage2D(GL_TEXTURE_2D, 1, internal, 8, 8);
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        }
        assert_eq!(current_blend_key(gl.ctx()), SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(cls));
        let d = draw_strip(&gl).draw;
        // SAFETY: the variant lives in the draw path's static cache.
        let fs = unsafe { &*d.fs };
        assert_eq!(fs.blend_key >> SHC_BLEND_KEY_RT_SHIFT, cls, "0x{internal:x}");
        assert_eq!(d.target_format, [0, GLES_SURF_RGBA16F, GLES_SURF_R16F, GLES_SURF_R32F][cls as usize]);
        assert_eq!(d.target_gpu, gl.ctx().objs().textures[tex as usize].mem.gpu);
    }
    /* back on the RGBA8 window: the base shader again */
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    assert_eq!(current_blend_key(gl.ctx()), 0);
}

/// An sRGB renderbuffer (docs/es3/srgb.md): the draw targets the sRGB
/// surface and keys the sRGB class, with the blend and the colour mask
/// (alpha's included) read back from the key; a one-channel float target
/// drops the mask bits of channels it lacks, so no such key is ever an
/// sRGB one; the clear colour reaches the back end linear, unchanged.
#[test]
fn an_srgb_target_keys_the_srgb_class_and_clears_linear() {
    if crate::REPORT_ES2 {
        return;
    }
    let gl = Gl::new(8, 8);
    let mut rb: GLuint = 0;
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_SRGB8_ALPHA8, 8, 8);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(framebuffer::fb_target_format(gl.ctx()), GLES_SURF_SRGB8_A8);
    let key = current_blend_key(gl.ctx());
    assert_eq!(key, SHC_BLEND_KEY_REPLACE | shc_blend_key_target(SHC_RT_SRGB, 0), "a plain replace is a variant");
    assert_eq!((shc_blend_key_class(key), shc_blend_key_masked(key)), (SHC_RT_SRGB, 0));
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        glColorMask(GL_TRUE_B, GL_FALSE_B, GL_TRUE_B, GL_FALSE_B);
    }
    let key = current_blend_key(gl.ctx());
    assert_eq!((shc_blend_key_class(key), shc_blend_key_masked(key)), (SHC_RT_SRGB, 0b1010));
    assert_eq!(
        key & 0x3ff_ffff,
        shc_blend_key(SHC_BF_SRC_ALPHA, SHC_BF_INV_SRC_ALPHA, SHC_BF_SRC_ALPHA, SHC_BF_INV_SRC_ALPHA, 0, 0)
    );
    /* a back end that renders the class (the PowerVR is one; the host
     * stands in for the others) */
    backend::HOST_SRGB_RT.store(true, Ordering::Relaxed);
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_BLEND);
        glColorMask(GL_TRUE_B, GL_TRUE_B, GL_TRUE_B, GL_TRUE_B);
        glClearColor(0.2, 1.5, -0.5, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    let d = one(&gl).draw;
    assert!(d.do_clear);
    assert_eq!(d.target_format, GLES_SURF_SRGB8_A8);
    assert_eq!(d.clear_rgba, [0.2, 1.5, -0.5, 1.0], "linear and unclamped: the back end clamps and encodes");
    /* an R16F target with alpha (and green, blue) masked keys red's bit only */
    let tex = bind_new_tex(GL_TEXTURE_2D);
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_R16F, 8, 8);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glColorMask(GL_TRUE_B, GL_FALSE_B, GL_FALSE_B, GL_FALSE_B);
    }
    let key = current_blend_key(gl.ctx());
    assert_eq!(key, SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(SHC_RT_F16));
    assert_eq!(shc_blend_key_class(key), SHC_RT_F16);
}

/// An integer attachment beside another class keys the mixed key of the
/// per-target list, before the integer branch. It carries neither blend
/// nor colour mask (the back end refuses a draw that has either).
#[test]
#[cfg(not(feature = "report-es2"))] /* glDrawBuffers and integer targets are ES 3.0 */
fn mixed_integer_draw_buffers_key_the_mixed_key() {
    let rgba8 = gles_surf_target_key(GLES_SURF_RGBA8888).unwrap();
    let u32k = gles_surf_target_key(GLES_SURF_R32UI).unwrap();
    let i32k = gles_surf_target_key(GLES_SURF_R32I).unwrap();
    let r16f = gles_surf_target_key(GLES_SURF_R16F).unwrap();
    let a01 = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];

    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_RGBA8, GL_R32UI], &a01);
    let mixed = shc_blend_key_mixed(&[rgba8, u32k]).unwrap();
    assert_eq!(current_blend_key(gl.ctx()), mixed);
    assert!(shc_blend_key_is_mixed(mixed));
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        glColorMask(GL_FALSE_B, GL_TRUE_B, GL_TRUE_B, GL_TRUE_B);
    }
    assert_eq!(current_blend_key(gl.ctx()), mixed, "blend and mask are the back end's to refuse");

    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_R32UI, GL_RGBA8], &a01);
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_mixed(&[u32k, rgba8]).unwrap());

    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_R32UI, GL_R32I], &a01);
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_mixed(&[u32k, i32k]).unwrap());

    drop(gl);
    let gl = Gl::new(8, 8);
    let a012 = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2];
    mixed_fbo(&gl, &[GL_RGBA8, GL_R32UI, GL_R16F], &a012);
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_mixed(&[rgba8, u32k, r16f]).unwrap());

    /* a list that starts at attachment 1 is keyed by the dense list */
    drop(gl);
    let gl = Gl::new(8, 8);
    let bufs = [GL_NONE, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2];
    mixed_fbo(&gl, &[0, GL_RGBA8, GL_R32UI], &bufs);
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_mixed(&[rgba8, u32k]).unwrap());
}

/// A list that is not a mix, or that the mixed key cannot carry (a
/// `GL_NONE` gap, but on the PowerVR in a mix), keeps the key it had.
#[test]
#[cfg(not(feature = "report-es2"))] /* glDrawBuffers and integer targets are ES 3.0 */
fn non_mixed_draw_buffers_keep_their_keys() {
    let a01 = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    let rt = ShcIntRt { channels: 1, bits: 32, signed: false };

    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_R32UI, GL_R32UI], &a01);
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_int_rt(rt), "one layout: the integer key");

    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_RGBA8, GL_RGBA8], &a01);
    assert_eq!(current_blend_key(gl.ctx()), 0);

    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_SRGB8_ALPHA8, GL_R32UI], &a01);
    assert!(shc_blend_key_is_mixed(current_blend_key(gl.ctx())), "an sRGB slot is keyed as RGBA8");
    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_R32UI, GL_SRGB8_ALPHA8], &a01);
    assert!(shc_blend_key_is_mixed(current_blend_key(gl.ctx())), "an sRGB slot is keyed as RGBA8");

    drop(gl);
    let gl = Gl::new(8, 8);
    let gap = [GL_COLOR_ATTACHMENT0, GL_NONE, GL_COLOR_ATTACHMENT2];
    mixed_fbo(&gl, &[GL_RGBA8, 0, GL_RGBA8], &gap);
    assert_eq!(current_blend_key(gl.ctx()), 0, "a gap: attachment 0's key as before");

    /* a gap in a mix: the PowerVR's back end lists the slot as one
     * register stored nowhere (`pvr::target_keys::slot_target_keys`), so
     * the list has a mixed key there; the other GPUs keep attachment 0's */
    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_RGBA8, 0, GL_R32UI], &gap);
    #[cfg(feature = "gpu-powervr")]
    {
        let rgba8 = gles_surf_target_key(GLES_SURF_RGBA8888).unwrap();
        let u32k = gles_surf_target_key(GLES_SURF_R32UI).unwrap();
        let gap_key = crate::pvr::target_keys::GAP_SLOT_KEY;
        assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_mixed(&[rgba8, gap_key, u32k]).unwrap());
    }
    #[cfg(not(feature = "gpu-powervr"))]
    assert_eq!(current_blend_key(gl.ctx()), 0, "a gap: attachment 0's key as before");

    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_RGBA8, GL_R32UI], &a01[..1]);
    assert_eq!(current_blend_key(gl.ctx()), 0, "one target");
    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_R32UI, GL_RGBA8], &a01[..1]);
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_int_rt(rt), "one target");
}

/// A draw buffer list that starts at attachment 1 (`out_shift` 1): the
/// first target is attachment 1, so two sRGB attachments key the encoding
/// variant and attachment 1 alone is one target (the one-target key).
#[test]
#[cfg(not(feature = "report-es2"))] /* glDrawBuffers and sRGB are ES 3.0 */
fn srgb_draw_buffers_from_attachment_1_key_by_the_dense_list() {
    let gl = Gl::new(8, 8);
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    }
    for i in 1..3 {
        let tex = bind_new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL calls.
        unsafe {
            glTexStorage2D(GL_TEXTURE_2D, 1, GL_SRGB8_ALPHA8, 8, 8);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i, GL_TEXTURE_2D, tex, 0);
        }
    }
    let bufs = [GL_NONE, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2];
    // SAFETY: three draw buffers.
    unsafe { glDrawBuffers(3, bufs.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(framebuffer::frame_attachment(gl.ctx()), 1);
    assert_eq!(current_blend_key(gl.ctx()), SHC_BLEND_KEY_SRGB_ENCODED);
    let one = SHC_BLEND_KEY_REPLACE | shc_blend_key_target(SHC_RT_SRGB, 0);
    // SAFETY: two draw buffers.
    unsafe { glDrawBuffers(2, bufs.as_ptr()) };
    assert_eq!(current_blend_key(gl.ctx()), one, "attachment 1 alone is one target");
}

/// Several sRGB draw buffers key the variant that encodes in the shader
/// (`SHC_BLEND_KEY_SRGB_ENCODED`), for a replace with every channel
/// written (or none: the ISP's); a blend or a partial colour mask keys the
/// one-target sRGB key, which the PowerVR refuses for several attachments.
/// One sRGB draw buffer keeps the one-target key.
#[test]
#[cfg(not(feature = "report-es2"))] /* glDrawBuffers and sRGB are ES 3.0 */
fn several_srgb_draw_buffers_key_the_encoding_variant() {
    let gl = Gl::new(8, 8);
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    }
    for i in 0..2 {
        let tex = bind_new_tex(GL_TEXTURE_2D);
        // SAFETY: plain GL calls.
        unsafe {
            glTexStorage2D(GL_TEXTURE_2D, 1, GL_SRGB8_ALPHA8, 8, 8);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i, GL_TEXTURE_2D, tex, 0);
        }
    }
    /* a new object draws to attachment 0 alone: both are named
     * (`framebuffer::fb_target_n`) */
    let both = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, both.as_ptr()) };
    assert_eq!(current_blend_key(gl.ctx()), SHC_BLEND_KEY_SRGB_ENCODED);
    let one = SHC_BLEND_KEY_REPLACE | shc_blend_key_target(SHC_RT_SRGB, 0);
    // SAFETY: one draw buffer.
    unsafe { glDrawBuffers(1, [GL_COLOR_ATTACHMENT0].as_ptr()) };
    assert_eq!(current_blend_key(gl.ctx()), one, "draw buffer 0 alone: the one-target key");
    let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    // SAFETY: two draw buffers.
    unsafe { glDrawBuffers(2, bufs.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(current_blend_key(gl.ctx()), SHC_BLEND_KEY_SRGB_ENCODED);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ZERO);
    }
    assert_eq!(current_blend_key(gl.ctx()), SHC_BLEND_KEY_SRGB_ENCODED, "ONE/ZERO is a replace");
    // SAFETY: plain GL call.
    unsafe { glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA) };
    let key = current_blend_key(gl.ctx());
    assert_ne!(key, SHC_BLEND_KEY_SRGB_ENCODED, "a blend reads the pixel");
    assert_eq!(shc_blend_key_class(key), SHC_RT_SRGB);
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_BLEND);
        glColorMask(GL_TRUE_B, GL_FALSE_B, GL_TRUE_B, GL_TRUE_B);
    }
    assert_eq!(current_blend_key(gl.ctx()), one | shc_blend_key_target(SHC_RT_SRGB, 0b0010), "a partial mask");
    // SAFETY: plain GL call.
    unsafe { glColorMask(GL_FALSE_B, GL_FALSE_B, GL_FALSE_B, GL_FALSE_B) };
    assert_eq!(current_blend_key(gl.ctx()), SHC_BLEND_KEY_SRGB_ENCODED, "every channel off: the ISP's");
}

/// A draw into an sRGB target runs the variant the online compiler built
/// for the sRGB class: two output dwords of halves, the record keyed by
/// the sRGB key.
#[test]
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]
fn a_draw_into_an_srgb_target_runs_the_srgb_variant() {
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = Gl::new(16, 16);
    /* the online compiler builds the class's variant (no table row has
     * one) */
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let _prog = es3_prog(&gl, "cube.frag");
    let tex = bind_new_tex(GL_TEXTURE_2D);
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_SRGB8_ALPHA8, 8, 8);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
    }
    let d = draw_strip(&gl).draw;
    // SAFETY: the variant lives in the draw path's static cache.
    let fs = unsafe { &*d.fs };
    assert_eq!(shc_blend_key_class(fs.blend_key), SHC_RT_SRGB);
    assert_eq!(fs.num_outputs, 2, "the linear halves");
    assert_eq!(d.target_format, GLES_SURF_SRGB8_A8);
    assert_eq!(d.target_gpu, gl.ctx().objs().textures[tex as usize].mem.gpu);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_draw_into_an_array_layer_targets_the_layer() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let arr = bind_new_tex(GL_TEXTURE_2D_ARRAY);
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, 4, 4, 3);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, arr, 0, 1);
    }
    let d = draw_tri(&gl).draw;
    assert_eq!(d.target_gpu, gl.ctx().objs().textures[arr as usize].mem.gpu + 4 * 4 * 4);
    assert_eq!((d.target_w, d.target_h, d.flip_y), (4, 4, false));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn a_vertex_shader_reading_gl_vertexid_carries_its_register() {
    let gl = Gl::new(16, 16);
    let prog = gl.program("vid.vert", "vcolor.frag");
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
    }
    let d = draw_tri(&gl).draw;
    // SAFETY: the program's resolved VS lives as long as the program.
    let vs = unsafe { &*d.vs };
    /* vi0..3 hold the position; the compiler reads the vertex id from vi4 */
    assert_eq!((vs.vs_vertex_id_reg1, vs.vs_instance_id_reg1), (5, 0));
    assert_eq!(d.attribs[0].vi_reg, 0);
}

#[test]
fn the_last_attribute_location_is_fed() {
    let gl = Gl::new(16, 16);
    let d = a_pos_at_location(&gl, 15);
    assert_eq!(d.draw.num_attribs, 2);
    let i = (0..2).find(|&i| d.draw.attribs[i].vi_reg == 0).expect("a_pos is fed");
    assert_eq!(f32s(&d.attrib_data[i]), TRI);
}

#[test]
fn a_location_beyond_the_table_is_not_fed() {
    let gl = Gl::new(16, 16);
    let d = a_pos_at_location(&gl, 16);
    assert_eq!(d.draw.num_attribs, 1, "only a_color");
    assert_ne!(d.draw.attribs[0].vi_reg, 0);
}
