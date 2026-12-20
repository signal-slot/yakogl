// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 128-bit plane-join variants (GC7000, wide128_select).

use super::*;

/// A 2x2 integer texture of `internal` (RGBA8UI or RGBA32UI), one level,
/// NEAREST (complete), bound to unit 0.
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante", not(feature = "report-es2")))]
pub(super) fn uint_texture(gl: &Gl, internal: GLenum) -> GLuint {
    let ty = if internal == GL_RGBA32UI { GL_UNSIGNED_INT } else { GL_UNSIGNED_BYTE };
    let texels = [0x5au32; 16];
    let mut t = 0;
    // SAFETY: plain GL calls; `texels` holds 2x2 texels of either size.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            internal as GLint,
            2,
            2,
            0,
            GL_RGBA_INTEGER,
            ty,
            texels.as_ptr() as *const c_void,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "the 0x{internal:x} texture");
    t
}

/// The GL core's half of the GC7000's 128-bit sampling, end to end
/// through the GL with RGBA32UI added to the sampled mask (as
/// wide128-flip will): a usampler2D reading an RGBA32UI texture draws
/// the plane-joined fragment variant, its B,A look-up on the companion
/// slot right after the stage's one slot; the same program reading an
/// RGBA8UI texture draws its own shader. The variant is compiled and
/// uploaded once, and the key follows glBindTexture with no hook.
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante", not(feature = "report-es2")))]
#[test]
fn an_rgba32ui_texture_draws_the_plane_joined_variant() {
    const VS: &str = "#version 300 es\nin vec4 p;\nout vec2 uv;\nvoid main() { uv = p.xy; gl_Position = p; }\n";
    const FS: &str = "#version 300 es\nprecision highp float;\nuniform highp usampler2D s;\nin vec2 uv;\n\
                      out uvec4 o;\nvoid main() { o = texture(s, uv); }\n";
    struct Mask;
    impl Drop for Mask {
        fn drop(&mut self) {
            crate::backend::TEST_EXTRA_SAMPLED.store(0, Ordering::Relaxed);
        }
    }
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    let _mask = Mask;
    crate::backend::TEST_EXTRA_SAMPLED.store(gles_texfmt_bit(GLES_TEXFMT_RGBA32UI), Ordering::Relaxed);
    let prog = online_program(VS, FS);
    let own = |gl: &Gl| {
        let p = &gl.ctx().objs_ref().programs[obj_index(prog)];
        (&p.rfs as *const ShcShader, p.rfs.usc_words().to_vec())
    };

    let narrow = uint_texture(&gl, GL_RGBA8UI);
    let d = draw_tri(&gl);
    let pg = prog_gpu(&gl, prog);
    assert_eq!(pg.w128_sense, [0, 1], "the fragment stage samples binding 0");
    assert!(pg.w128_last.iter().all(|k| k.is_empty()), "RGBA8UI is one plane");
    assert_eq!(d.draw.fs, own(&gl).0, "the program's own fragment shader");
    assert!(pg.w128_var.iter().all(|v| !v.used), "nothing compiled");

    let wide = uint_texture(&gl, GL_RGBA32UI);
    let d = draw_tri(&gl);
    assert_eq!(d.draw.num_textures, 1);
    assert!(crate::vivante::texture::wide128_sampled(&d.draw.textures[0]), "two planes");
    let pg = prog_gpu(&gl, prog);
    assert_eq!(pg.w128_last[0], shaderc::Wide128Planes::NONE, "the vertex stage samples nothing");
    assert_eq!(pg.w128_last[1], shaderc::Wide128Planes::NONE.with(0, 1), "binding 0, its B,A plane on slot 1");
    let built: Vec<_> = pg.w128_var.iter().filter(|v| v.used).collect();
    assert_eq!(built.len(), 1, "one variant");
    let v = built[0];
    assert!(!v.missing, "the variant compiled, linked and uploaded");
    assert_eq!((d.draw.fs, d.draw.fs_usc_gpu), (&v.fs as *const ShcShader, v.fs_usc.gpu), "the variant is drawn");
    assert_eq!(d.draw.vs_usc_gpu, pg.vs_usc.gpu, "the program's own vertex shader");
    let code = stage_code(&gl, &d.draw, true);
    assert_ne!(code, own(&gl).1, "the variant's code is not the program's");
    let mut units: Vec<u32> = code
        .chunks(4)
        .filter_map(|c| crate::shaderc::online::vivante::decode::decode_instr(&c.try_into().unwrap()).ok())
        .filter(|i| i.op().name.starts_with("tex"))
        .filter_map(|i| i.get("TEX_ID"))
        .collect();
    units.sort();
    assert_eq!(units, [0, 1], "the R,G plane on slot 0, the B,A plane on its companion");
    let (gpu, stamp) = (v.fs_usc.gpu, v.stamp);

    /* the same key again: the same upload, no compile */
    let d = draw_tri(&gl);
    let pg = prog_gpu(&gl, prog);
    let v = pg.w128_var.iter().find(|v| v.used).unwrap();
    assert_eq!((d.draw.fs_usc_gpu, pg.w128_var.iter().filter(|v| v.used).count()), (gpu, 1));
    assert_ne!(v.stamp, stamp, "used again");

    /* back to RGBA8UI: the program's own shader, the variant kept */
    // SAFETY: plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, narrow) };
    let d = draw_tri(&gl);
    let pg = prog_gpu(&gl, prog);
    assert_eq!(d.draw.fs, own(&gl).0);
    assert_eq!(d.draw.fs_usc_gpu, pg.fs_usc.gpu);
    assert!(pg.w128_last[1].is_empty());
    let _ = wide;
}

/// The companion facts follow the GC7000 back end's slot packing: the
/// fragment stage's companions after its highest bound or declared
/// binding, ranked in unit order; the vertex stage's after the fragment
/// stage's slots and companions, numbered from its VS_SAMPLER_BASE; and
/// none past slot 31 or for a texture that is one plane.
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
#[test]
fn the_companion_slots_are_the_back_ends() {
    let t = |unit: u8, format: u8| GlesTextureBind { unit, format, ..GlesTextureBind::ZERO };
    let wide = |t: &GlesTextureBind| crate::vivante::texture::is_wide128(t.format);
    let none = ShcShader::ZERO;
    let fs = [t(2, GLES_TEXFMT_RGBA32F), t(0, GLES_TEXFMT_RGBA8), t(1, GLES_TEXFMT_RGBA32UI)];
    let vs = [t(1, GLES_TEXFMT_RGBA32I), t(0, GLES_TEXFMT_RGBA8)];
    let c = wide128_companions(&vs, &none, &fs, &none, wide);
    /* fragment: 3 slots, companions 3 (unit 1) and 4 (unit 2) */
    assert_eq!(&c[1][..4], &[None, Some(3), Some(4), None]);
    /* vertex: base 3 + 2 = 5, 2 slots, its companion at 5 + 2 = 7, stage slot 2 */
    assert_eq!(&c[0][..3], &[None, Some(2), None]);
    /* no slot left: 16 fragment slots, 16 companions would end at 31 */
    let many: Vec<_> = (0..16).map(|u| t(u, GLES_TEXFMT_RGBA32F)).collect();
    let c = wide128_companions(&[t(0, GLES_TEXFMT_RGBA32F)], &none, &many, &none, wide);
    assert_eq!(c[1][15], Some(31), "the last slot");
    assert_eq!(c[0][0], None, "the vertex stage's would be past slot 31");
    let c = wide128_companions(&[], &none, &many, &none, |_| false);
    assert!(c.iter().flatten().all(|s| s.is_none()), "one-plane textures have no companion");
}

/// Switch (b), end to end through the GL, in a build that reports ES
/// 2.0 (in any other the program's own code runs, checked too): a vertex
/// shader's explicit level is remapped exactly while the bound sampler
/// has mag LINEAR and min NEAREST_MIPMAP_*, and the program's own code
/// runs otherwise; the
/// variant keeps the vertex inputs. The variants a program keeps are
/// bounded: three keys cycled through two slots recompile from the keep
/// region's cache, whose use does not grow.
#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
#[test]
fn a_nearest_mipmap_sampler_draws_the_remapped_vertex_shader() {
    const VS: &str = "attribute vec4 p; uniform highp float u_lod; uniform sampler2D s0; uniform sampler2D s1; \
                      varying vec4 v; void main(){ v = texture2DLod(s0, p.xy, u_lod) + \
                      texture2DLod(s1, p.yx, u_lod); gl_Position = p; }";
    const FS: &str = "precision mediump float; varying vec4 v; void main(){ gl_FragColor = v; }";
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    let prog = online_program(VS, FS);
    // SAFETY: plain GL calls on the current program.
    unsafe {
        glUniform1i(glGetUniformLocation(prog, c"s0".as_ptr()), 0);
        glUniform1i(glGetUniformLocation(prog, c"s1".as_ptr()), 1);
    }
    let own_vs = gl.ctx().objs().programs[obj_index(prog)].rvs.usc_words().to_vec();
    let own_fs = gl.ctx().objs().programs[obj_index(prog)].rfs.usc_words().to_vec();
    let t0 = mipmapped_texture(0, GL_LINEAR_MIPMAP_NEAREST, GL_LINEAR);
    let t1 = mipmapped_texture(1, GL_LINEAR_MIPMAP_NEAREST, GL_LINEAR);

    let base = draw_tri(&gl);
    assert_eq!(stage_code(&gl, &base.draw, false), own_vs, "no NEAREST_MIPMAP_* with LINEAR: the own");
    let sense = prog_gpu(&gl, prog).lod_sense;
    assert_eq!(sense[1], 0, "the fragment stage samples nothing");
    if !crate::REPORT_ES2 {
        /* an ES 3 report: no remap, whatever the filters */
        assert_eq!(sense[0], 0, "no sensitivity outside an ES 2.0 report");
        set_filters(t0, 0, GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR);
        set_filters(t1, 1, GL_NEAREST_MIPMAP_LINEAR, GL_LINEAR);
        let d = draw_tri(&gl).draw;
        assert_eq!(stage_code(&gl, &d, false), own_vs, "ES 3 report: the own program");
        return;
    }
    assert_eq!(shaderc::LodKey::from_bits(sense[0]).mag_switch, 0b11, "both bindings of the vertex stage");

    let mut codes = Vec::new();
    for (m0, m1) in [
        (GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR_MIPMAP_NEAREST),
        (GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST_MIPMAP_LINEAR),
        (GL_NEAREST_MIPMAP_LINEAR, GL_NEAREST_MIPMAP_NEAREST),
    ] {
        set_filters(t0, 0, m0, GL_LINEAR);
        set_filters(t1, 1, m1, GL_LINEAR);
        let d = draw_tri(&gl);
        let code = stage_code(&gl, &d.draw, false);
        assert_ne!(code, own_vs, "{m0:#x}/{m1:#x}: remapped");
        assert_eq!(stage_code(&gl, &d.draw, true), own_fs, "the fragment stage is the program's own");
        assert_eq!(d.draw.num_attribs, base.draw.num_attribs, "the vertex inputs are the program's");
        codes.push(code);
    }
    assert!(codes[0] != codes[1] && codes[1] != codes[2] && codes[0] != codes[2], "three keys, three programs");

    /* mag NEAREST: c = 0 is GL's switch too, the own program */
    set_filters(t0, 0, GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST);
    set_filters(t1, 1, GL_NEAREST_MIPMAP_LINEAR, GL_NEAREST);
    let d = draw_tri(&gl).draw;
    assert_eq!(stage_code(&gl, &d, false), own_vs, "mag NEAREST: the own program");

    /* bounded: the three keys in turn, many times */
    let keep = || crate::shaderc::online::store::keep_in_use();
    let mut after_warm_up = 0;
    for round in 0..20 {
        for (k, (m0, m1)) in [
            (GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR_MIPMAP_NEAREST),
            (GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST_MIPMAP_LINEAR),
            (GL_NEAREST_MIPMAP_LINEAR, GL_NEAREST_MIPMAP_NEAREST),
        ]
        .into_iter()
        .enumerate()
        {
            set_filters(t0, 0, m0, GL_LINEAR);
            set_filters(t1, 1, m1, GL_LINEAR);
            let d = draw_tri(&gl).draw;
            assert_eq!(stage_code(&gl, &d, false), codes[k], "round {round}, key {k}");
            let used = prog_gpu(&gl, prog).lod_var.iter().filter(|v| v.used).count();
            assert!(used <= PROG_MAX_LOD_VARIANTS);
        }
        if round == 1 {
            after_warm_up = keep();
        }
    }
    assert_eq!(keep(), after_warm_up, "the keep region does not grow");
    /* the program's end: its variants go with it */
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(prog);
    }
    assert!(prog_gpu(&gl, prog).lod_var.iter().all(|v| !v.used));
}

/// The two records of one matrix attribute -- etna_shc's rows x
/// columns components and ours of one column -- give the same inputs,
/// one per column, as tall as the matrix's rows.
#[test]
fn both_records_of_a_matrix_attribute_give_the_same_columns() {
    let rec = |components: u8, gl_type: u32| {
        let mut sh = ShcShader::ZERO;
        sh.num_attribs = 2;
        sh.attribs[0] = ShcAttrib { location: 0, components: 4, vi_reg: 0, gl_type: 0x8b52, ..ShcAttrib::ZERO };
        sh.attribs[1] = ShcAttrib { location: 1, components, vi_reg: 1, gl_type: gl_type as u16, ..ShcAttrib::ZERO };
        util::set_name(&mut sh.attribs[0].name, b"pos");
        util::set_name(&mut sh.attribs[1].name, b"xf");
        let (v, n) = vertex_inputs(&sh);
        v[..n].iter().map(|a| (a.location, a.components, a.vi_reg)).collect::<Vec<_>>()
    };
    if cfg!(not(feature = "gpu-powervr")) {
        let mat4 = [(0, 4, 0), (1, 4, 1), (2, 4, 2), (3, 4, 3), (4, 4, 4)];
        assert_eq!(rec(16, GL_FLOAT_MAT4), mat4, "etna_shc's record");
        assert_eq!(rec(4, GL_FLOAT_MAT4), mat4, "the in-process compiler's");
        let mat3 = [(0, 4, 0), (1, 3, 1), (2, 3, 2), (3, 3, 3)];
        assert_eq!(rec(9, GL_FLOAT_MAT3), mat3);
        assert_eq!(rec(3, GL_FLOAT_MAT3), mat3);
        /* ES 3.00's matCxR: C columns of R components (a mat4x3 is four
         * locations of three, a mat2x4 two of four), whichever way the
         * record counts the components. Before, a non-square matrix was
         * one input: its other columns were never fetched. */
        let mat4x3 = [(0, 4, 0), (1, 3, 1), (2, 3, 2), (3, 3, 3), (4, 3, 4)];
        assert_eq!(rec(12, GL_FLOAT_MAT4x3), mat4x3);
        assert_eq!(rec(3, GL_FLOAT_MAT4x3), mat4x3);
        assert_eq!(rec(4, GL_FLOAT_MAT2x4), [(0, 4, 0), (1, 4, 1), (2, 4, 2)]);
        assert_eq!(rec(2, GL_FLOAT_MAT3x2), [(0, 4, 0), (1, 2, 1), (2, 2, 2), (3, 2, 3)]);
    } else {
        assert_eq!(rec(16, GL_FLOAT_MAT4), [(0, 4, 0), (1, 16, 1)], "the PowerVR path is unchanged");
    }
    assert_eq!(rec(2, 0x8b50), [(0, 4, 0), (1, 2, 1)], "a vec2 is one input");
}

/// Draws 3 vertices whose a_color comes from a 4-component client array of
/// `type_`; returns the staged floats of a_color.
#[cfg(feature = "gpu-powervr")] /* only the PowerVR table has these shaders */
fn staged_colour(gl: &Gl, type_: GLenum, normalized: bool, data: &[u8]) -> Vec<f32> {
    // SAFETY: `data` outlives the draw and holds 3 vertices.
    unsafe {
        glVertexAttribPointer(1, 4, type_, normalized as GLboolean, 0, data.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(gl);
    let a = d.draw.attribs[1];
    assert_eq!((a.vi_reg, a.components, a.format), (4, 4, 0));
    assert_eq!((a.stride, a.offset, a.cpu_bytes), (16, 0, 48));
    f32s(&d.attrib_data[1])
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn unsigned_byte_normalized_array_is_staged_as_unit_floats() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let data: [u8; 12] = [255, 0, 51, 255, 0, 255, 102, 255, 1, 2, 3, 4];
    let want: Vec<f32> = data.iter().map(|b| *b as f32 / 255.0).collect();
    let got = staged_colour(&gl, GL_UNSIGNED_BYTE, true, &data);
    assert_eq!(got, want);
    assert_eq!(&got[..4], [1.0, 0.0, 0.2, 1.0]);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn unsigned_byte_unnormalized_array_is_staged_as_its_values() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let data: [u8; 12] = [255, 0, 51, 255, 0, 255, 102, 255, 1, 2, 3, 4];
    let want: Vec<f32> = data.iter().map(|b| *b as f32).collect();
    assert_eq!(staged_colour(&gl, GL_UNSIGNED_BYTE, false, &data), want);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn byte_arrays_are_staged_signed() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let data: [i8; 12] = [127, -128, -127, 0, 1, -1, 64, -64, 2, 3, 4, 5];
    let raw: Vec<u8> = data.iter().map(|v| *v as u8).collect();
    let plain: Vec<f32> = data.iter().map(|v| *v as f32).collect();
    assert_eq!(staged_colour(&gl, GL_BYTE, false, &raw), plain);
    let norm: Vec<f32> = data.iter().map(|v| (*v as f32 / 127.0).max(-1.0)).collect();
    let got = staged_colour(&gl, GL_BYTE, true, &raw);
    assert_eq!(got, norm);
    assert_eq!(&got[..4], [1.0, -1.0, -1.0, 0.0]);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn short_arrays_are_staged_normalized_and_not() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let data: [i16; 12] = [32767, -32768, -32767, 0, 300, -300, 16384, 1, 2, 3, 4, 5];
    let plain: Vec<f32> = data.iter().map(|v| *v as f32).collect();
    assert_eq!(staged_colour(&gl, GL_SHORT, false, dword_bytes(&data)), plain);
    let norm: Vec<f32> = data.iter().map(|v| (*v as f32 / 32767.0).max(-1.0)).collect();
    let got = staged_colour(&gl, GL_SHORT, true, dword_bytes(&data));
    assert_eq!(got, norm);
    assert_eq!(&got[..4], [1.0, -1.0, -1.0, 0.0]);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn unsigned_short_and_fixed_arrays_are_staged_as_floats() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let us: [u16; 12] = [65535, 0, 13107, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    let norm: Vec<f32> = us.iter().map(|v| *v as f32 / 65535.0).collect();
    assert_eq!(staged_colour(&gl, GL_UNSIGNED_SHORT, true, dword_bytes(&us)), norm);
    let fixed: [i32; 12] = [0x1_8000, -0x2_4000, 0x1_0000, 0, 1, 2, 3, 4, 5, 6, 7, 8];
    let want: Vec<f32> = fixed.iter().map(|v| *v as f32 / 65536.0).collect();
    let got = staged_colour(&gl, GL_FIXED, false, dword_bytes(&fixed));
    assert_eq!(got, want);
    assert_eq!(&got[..3], [1.5, -2.25, 1.0]);
}

#[test]
fn integer_attribute_array_is_staged_as_widened_integer_bits() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let data: [i16; 12] = [-1, 2, -300, 400, 5, 6, 7, 8, 9, 10, 11, 12];
    // SAFETY: `data` outlives the draw and holds 3 vertices.
    unsafe {
        glVertexAttribIPointer(1, 4, GL_SHORT, 0, data.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
    }
    let d = draw_tri(&gl);
    let got: Vec<u32> = d.attrib_data[1].as_chunks::<4>().0.iter().map(|c| u32::from_ne_bytes(*c)).collect();
    let want: Vec<u32> = data.iter().map(|v| *v as i32 as u32).collect();
    assert_eq!(got, want);
}

#[test]
fn packed_vbo_array_is_converted_from_the_buffer_with_offset_and_stride() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    /* 2 bytes of lead-in, then per vertex: 4 colour bytes + 1 pad */
    let bytes: [u8; 17] = [9, 9, 255, 0, 0, 255, 7, 0, 255, 0, 255, 7, 0, 0, 255, 51, 7];
    buffer_with(GL_ARRAY_BUFFER, &bytes);
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 5, 2 as *const c_void);
        glEnableVertexAttribArray(1);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
    }
    let d = draw_tri(&gl);
    assert_eq!(f32s(&d.attrib_data[1]), [1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.2]);
    assert_eq!(d.draw.attribs[1].offset, 0);
    assert_eq!(d.draw.attribs[1].stride, 16);
}

#[test]
fn converted_vbo_array_running_past_the_buffer_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    buffer_with(GL_ARRAY_BUFFER, &[0u8; 11]); /* one byte short of 3 RGBA8 vertices */
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 0, core::ptr::null());
        glEnableVertexAttribArray(1);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(gl.draws().is_empty());
    // SAFETY: plain GL call; 2 vertices fit.
    unsafe { glDrawArrays(GL_LINES, 0, 2) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.draws().len(), 1);
}

#[test]
fn attribute_buffer_without_storage_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let mut b: GLuint = 0;
    // SAFETY: valid out pointer; plain GL calls.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ARRAY_BUFFER, b); /* never glBufferData'd */
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(gl.draws().is_empty());
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn disabled_array_reads_the_current_attribute_as_a_zero_stride_constant() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL call.
    unsafe { glVertexAttrib4f(1, 0.1, 0.2, 0.3, 0.4) };
    let d = draw_tri(&gl);
    assert_eq!(d.draw.num_attribs, 2);
    let a = d.draw.attribs[1];
    assert_eq!(a.vi_reg, 4);
    assert_eq!(a.components, 4);
    assert_eq!((a.stride, a.offset), (0, 0), "every vertex reads the same dwords");
    assert_eq!(a.cpu_bytes, 16);
    assert_eq!(f32s(&d.attrib_data[1]), [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(f32s(&gl.gpu_bytes(a.buffer_gpu, 16)), [0.1, 0.2, 0.3, 0.4]);
}

#[test]
fn untouched_current_attribute_is_0_0_0_1() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    assert_eq!(f32s(&draw_tri(&gl).attrib_data[1]), [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn constant_of_a_vec2_input_is_two_components_wide() {
    let gl = Gl::new(16, 16);
    let prog = gl.program("uv.vert", "texture.frag"); /* vec4 a_pos @0, vec2 a_uv @1 */
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttrib2f(1, 0.5, 0.25);
    }
    let d = draw_tri(&gl);
    assert_eq!(d.draw.attribs[1].components, 2);
    assert_eq!(d.draw.attribs[1].stride, 0);
    assert_eq!(&f32s(&d.attrib_data[1])[..2], [0.5, 0.25]);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn attributes_follow_glbindattriblocation() {
    let gl = Gl::new(16, 16);
    let vs = gl.shader(GL_VERTEX_SHADER, "passthrough.vert");
    let fs = gl.shader(GL_FRAGMENT_SHADER, "uniform_color.frag");
    // SAFETY: plain GL calls; valid names; TRI is a static.
    unsafe {
        let prog = glCreateProgram();
        glAttachShader(prog, vs);
        glAttachShader(prog, fs);
        glBindAttribLocation(prog, 5, c"a_pos".as_ptr());
        glBindAttribLocation(prog, 3, c"a_color".as_ptr());
        glLinkProgram(prog);
        glUseProgram(prog);
        glVertexAttribPointer(5, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(5);
        glVertexAttrib4f(3, 4.0, 3.0, 2.0, 1.0);
        /* decoys on the GLSL locations: must not be read */
        glVertexAttrib4f(0, 9.0, 9.0, 9.0, 9.0);
        glVertexAttrib4f(1, 8.0, 8.0, 8.0, 8.0);
    }
    let d = draw_tri(&gl);
    assert_eq!(d.draw.num_attribs, 2);
    assert_eq!(d.draw.attribs[0].vi_reg, 0, "a_pos still lands in its VS register");
    assert_eq!(f32s(&d.attrib_data[0]), TRI);
    assert_eq!(d.draw.attribs[1].vi_reg, 4);
    assert_eq!(f32s(&d.attrib_data[1]), [4.0, 3.0, 2.0, 1.0]);
}

#[test]
fn only_the_vertex_shaders_inputs_become_attributes() {
    let gl = Gl::new(16, 16);
    let prog = gl.program("mvp.vert", "uniform_color.frag"); /* a_pos only */
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glUseProgram(prog);
        for i in 0..4 {
            glVertexAttribPointer(i, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
            glEnableVertexAttribArray(i);
        }
    }
    assert_eq!(draw_tri(&gl).draw.num_attribs, 1);
}

#[test]
fn attribute_staging_failure_is_out_of_memory() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    draw_tri(&gl); /* program uploads done; scratch exists for 3 vertices */
    let verts = [0.0f32; 64];
    gl.fail_alloc_in(1);
    // SAFETY: `verts` outlives the draw: 16 vertices need a larger scratch.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLES, 0, 15);
    }
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(gl.draws().is_empty());
}

#[test]
fn attribute_scratch_grows_by_replacing_the_block() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let small = draw_tri(&gl).draw.attribs[0].buffer_gpu;
    gl.mem_events();
    draw_tri(&gl);
    assert!(gl.mem_events().is_empty(), "the scratch is reused while it is large enough");
    let verts = [0.0f32; 64];
    // SAFETY: `verts` outlives the draw: 16 vertices.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLES, 0, 15);
    }
    let ev = gl.mem_events();
    assert_eq!(frees(&ev), [small]);
    assert!(ev.iter().any(|e| matches!(e, MemEvent::Alloc { heap: HEAP_DATA, size: 240, .. })), "{ev:?}");
}

#[test]
fn attrib_dump_logs_the_vertices_of_an_in_place_stream() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    buffer_with(GL_ARRAY_BUFFER, dword_bytes(&TRI));
    // SAFETY: plain GL call; the pointer is a buffer offset.
    unsafe { glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null()) };
    let _dump = AttribDump::on();
    gl.logs();
    draw_tri(&gl);
    let logs = gl.logs();
    assert!(logs.iter().any(|l| l.contains("attrib vi0 (in place) v0: -1 -1 0 1")), "{logs:?}");
    assert!(logs.iter().any(|l| l.contains("attrib vi0 (in place) v2: 0 1 0 1")), "{logs:?}");

    /* the C printed the components with %g, not with Rust's {} */
    let odd: [f32; 4] = [1.0e-7, 1234567.0, 0.1, -0.0];
    buffer_with(GL_ARRAY_BUFFER, dword_bytes(&odd));
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glDrawArrays(GL_POINTS, 0, 1);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let logs = gl.logs();
    assert!(logs.iter().any(|l| l.contains("v0: 1e-07 1.23457e+06 0.1 -0")), "{logs:?}");
}
