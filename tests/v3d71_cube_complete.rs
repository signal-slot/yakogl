// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Pi 5's cube-completeness-image family on the host
//! (tools/cts/pi5-gles2-families/cube-completeness-image.txt): an
//! incomplete cube map, and `textureCubeLod` in the vertex shader on a
//! complete one, driven through the GL core's entry points with
//! `yakogl_backend_v3d71` as `g_backend` (the rig of tests/v3d71_table_tex.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_cube_complete
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2 --test v3d71_cube_complete
//! ```
//!
//! Checked:
//!
//! * dEQP's incomplete cubes (`texture.completeness.cube.missing_level_*`,
//!   `format_mismatch_*`, `npot_size_level_*`) bind the table's black
//!   stand-in, and every one of its six faces holds (0, 0, 0, 1) (ES 2.0
//!   3.7.10, 3.8.2). The stand-in's texels are copied from the GL core's
//!   layered storage, whose 1x1 rows are a whole pixel pair, so face `f` is
//!   at byte 8 * f: with six texels faces 3..5 were read past the array.
//! * `texture.completeness.cube.not_positive_level_0` (a 0x0 level 0 on
//!   every face) leaves the texture with no image, so the GL core passes
//!   the unit no binding: the table's stand-in for such a unit is the six
//!   black faces too, not a one-layer 2D texel a cube look-up reads past.
//!   A 2D sampler with nothing bound gets the same stand-in, unrefused.
//! * `shaders.texture_functions.vertex.texturecubelod`'s texture (256x256,
//!   nine levels, LINEAR_MIPMAP_NEAREST, REPEAT): the copy holds every level
//!   of every face, the record names base level 0, max level 8 and six
//!   layers, and the sampler's wraps are GL's REPEAT in an ES 2.0 build
//!   (the program's keyed face look-up applies them, docs/v3d-noseamless-
//!   cube.md) and CLAMP_TO_EDGE in an ES 3.0 build (seamless, Mesa's state
//!   tracker's rule).
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{kicks, live_allocs, log_lines, logs_with, rig, Rig};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::sampler71;
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};
use yakogl::v3d::texture71;

const W: GLsizei = 64;

const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS_CUBE: &str = "precision mediump float;\nuniform samplerCube u_a;\nvarying vec2 v_uv;\n\
                       void main() { gl_FragColor = textureCube(u_a, vec3(v_uv, 1.0)); }\n\0";
const FS_2D: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                     void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";
/// dEQP's vertex `texturecubelod` in shape: the direction's major axis
/// +Z at 1.01, the level from -1 to 9.
const VS_LOD: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nuniform samplerCube u_a;\nvarying vec4 v_c;\n\
                      void main() { gl_Position = a_pos;\n\
                      v_c = textureCubeLod(u_a, vec3(a_uv * 2.0 - 1.0, 1.01), a_uv.x * 10.0 - 1.0); }\n\0";
const FS_PASS: &str = "precision mediump float;\nvarying vec4 v_c;\nvoid main() { gl_FragColor = v_c; }\n\0";

struct Gl {
    ctx: *mut GlContext,
    /// The texture record arena (the table's fifth allocation at init).
    recs: u32,
    _rig: Rig,
}

impl Gl {
    fn new() -> Gl {
        let rig = rig();
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        let allocs = live_allocs();
        assert_eq!(allocs[4].1, table71::RECS_BYTES);
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        Gl { ctx, recs: allocs[4].0, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

/// Compile and link `vs` and `fs`; the sampler `u_a` is unit 0.
unsafe fn program(vs: &str, fs: &str) {
    let compile = |ty: GLenum, src: &str| {
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, vs));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
    glUniform1i(glGetUniformLocation(prog, c"u_a".as_ptr()), 0);
}

/// A full-screen quad: position, uv.
unsafe fn quad() {
    let v: [[f32; 6]; 6] = [
        [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, -1.0, 0.0, 1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
        [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
        [-1.0, 1.0, 0.0, 1.0, 0.0, 1.0],
    ];
    let mut vbo: GLuint = 0;
    glGenBuffers(1, &mut vbo);
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glBufferData(
        GL_ARRAY_BUFFER,
        core::mem::size_of_val(&v) as GLsizeiptr,
        v.as_ptr() as *const c_void,
        GL_STATIC_DRAW,
    );
    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 24, core::ptr::null());
    glVertexAttribPointer(1, 2, GL_FLOAT, 0, 24, 16usize as *const c_void);
    glEnableVertexAttribArray(0);
    glEnableVertexAttribArray(1);
}

/// Level `level` of face `face` of a cube: every texel says which.
fn texels(face: u32, level: u32, side: u32) -> Vec<u8> {
    (0..side * side).flat_map(|i| [level as u8, face as u8, (i & 0xff) as u8, 0x80]).collect()
}

/// One face level, RGBA8 unless `format` says otherwise.
unsafe fn face_level(face: u32, level: i32, side: i32, format: GLenum) {
    let bytes = if format == GL_RGB { 3 } else { 4 };
    let px: Vec<u8> = texels(face, level as u32, side as u32).chunks(4).flat_map(|p| p[..bytes].to_vec()).collect();
    glTexImage2D(
        GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
        level,
        format as GLint,
        side,
        side,
        0,
        format,
        GL_UNSIGNED_BYTE,
        px.as_ptr() as *const c_void,
    );
}

fn no_errors(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{what}: {:?}", logs_with(REFUSAL_PREFIX));
}

/// The bits `[start, start + size)` of a little-endian record.
fn bits(rec: &[u8], start: u32, size: u32) -> u32 {
    let mut v = 0u64;
    for k in 0..size {
        let b = start + k;
        v |= u64::from((rec[(b / 8) as usize] >> (b % 8)) & 1) << k;
    }
    v as u32
}

/// dEQP's incomplete cubes, by the way each one breaks completeness: a
/// 64x64 cube whose every face has its full chain, but for `hole`.
#[derive(Clone, Copy, Debug)]
enum Hole {
    /// level 1 missing on every face (`missing_level_1`)
    Level1,
    /// level 3 missing on -Y only (`missing_level_3_neg_y`)
    Level3NegY,
    /// level 0 of +Z RGB, the rest RGBA (`format_mismatch_rgb_rgba_level_0_pos_z`)
    FormatPosZ,
    /// a 63x63 level 0 with a mipmap filter (`npot_size_level_0`, ES 2.0's
    /// NPOT rule; ES 3.0 asks for the chain of 63, which is not given)
    Npot,
    /// a 0x0 level 0 on every face, the chain of 64 from level 1
    /// (`not_positive_level_0`: a size of 0 is no GL error, ES 2.0 3.7.1)
    Level0Zero,
}

unsafe fn incomplete_cube(hole: Hole) {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_CUBE_MAP, t);
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    for face in 0..6u32 {
        for level in 0..7 {
            let side = match hole {
                Hole::Npot if level == 0 => 63,
                Hole::Level0Zero if level == 0 => 0,
                _ => 64 >> level,
            };
            let skip = match hole {
                Hole::Level1 => level == 1,
                Hole::Level3NegY => level == 3 && face == 3,
                _ => false,
            };
            if skip {
                continue;
            }
            let rgb = matches!(hole, Hole::FormatPosZ) && level == 0 && face == 4;
            face_level(face, level, side, if rgb { GL_RGB } else { GL_RGBA });
        }
    }
}

#[test]
fn an_incomplete_cube_samples_black_on_every_face() {
    for hole in [Hole::Level1, Hole::Level3NegY, Hole::FormatPosZ, Hole::Npot, Hole::Level0Zero] {
        let _g = Gl::new();
        // SAFETY: the context is current.
        unsafe {
            program(VS, FS_CUBE);
            quad();
            incomplete_cube(hole);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            glFinish();
        }
        no_errors(&format!("{hole:?}"));
        let copies = table71::texture_copies();
        assert_eq!(copies.len(), 1, "{hole:?}");
        assert_eq!(copies[0].base_gpu, 0, "{hole:?}: the stand-in, not the texture");
        let layout = texture71::layout(1, 1, 1, 4, 6).unwrap();
        assert_eq!(copies[0].bytes, layout.size as usize, "{hole:?}: six faces");
        let k = &kicks()[0];
        for face in 0..6 {
            let at = copies[0].gpu + layout.offset(0, face).unwrap();
            assert_eq!(k.at(at, 4), &[0, 0, 0, 255], "{hole:?}: face {face} is (0, 0, 0, 1)");
        }
    }
}

#[test]
fn a_2d_sampler_with_nothing_bound_samples_the_same_black_stand_in() {
    let _g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program(VS, FS_2D);
        quad();
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    no_errors("the unbound 2D draw");
    let copies = table71::texture_copies();
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].base_gpu, 0, "the stand-in");
    let layout = texture71::layout(1, 1, 1, 4, 6).unwrap();
    assert_eq!(copies[0].bytes, layout.size as usize, "six black faces, whatever the look-up");
    let k = &kicks()[0];
    assert_eq!(k.at(copies[0].gpu + layout.offset(0, 0).unwrap(), 4), &[0, 0, 0, 255], "layer 0 is (0, 0, 0, 1)");
}

#[test]
fn texturecubelod_samples_the_whole_chain_with_the_contexts_wraps() {
    let g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program(VS_LOD, FS_PASS);
        quad();
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_CUBE_MAP, t);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        for face in 0..6 {
            for level in 0..9 {
                face_level(face, level, 256 >> level, GL_RGBA);
            }
        }
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    no_errors("the textureCubeLod draw");
    let copies = table71::texture_copies();
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0].base_gpu, 0, "a complete cube: the texture, not the stand-in");
    let layout = texture71::layout(256, 256, 9, 4, 6).unwrap();
    assert_eq!(copies[0].bytes, layout.size as usize, "nine levels of six faces");
    let k = &kicks()[0];
    /* the copy untiled: every level of every face is the one uploaded */
    for face in 0..6u32 {
        for level in 0..9u32 {
            let s = layout.slices[level as usize];
            let side = 256u32 >> level;
            let image = k.at(copies[0].gpu + layout.offset(level, face).unwrap(), s.size as usize).to_vec();
            let mut back = vec![0u8; (side * side * 4) as usize];
            let b: [i32; 5] = [0, side as i32, 0, side as i32, 1 << 16];
            // SAFETY: the slice's bytes and a raster buffer of `side` rows.
            unsafe {
                v3d71_table_rig::v3d_load_tiled_image(
                    back.as_mut_ptr() as *mut c_void,
                    side * 4,
                    image.as_ptr() as *mut c_void,
                    s.stride,
                    s.tiling as i32,
                    4,
                    s.padded_height,
                    b.as_ptr() as *const c_void,
                )
            };
            assert_eq!(back, texels(face, level, side), "face {face} level {level}");
        }
    }
    /* the texture record (v3d_packet.xml:1633-1707): six layers a face
     * apart, levels 0..8 */
    let tex = k.at(g.recs, 24).to_vec();
    assert_eq!(bits(&tex, 0, 32), copies[0].gpu + layout.slices[0].offset, "level 0 of +X");
    assert_eq!(bits(&tex, 33, 24) * 64, layout.layer_stride, "array stride");
    assert_eq!((bits(&tex, 58, 14), bits(&tex, 72, 14), bits(&tex, 86, 14)), (256, 256, 6));
    assert_eq!((bits(&tex, 124, 4), bits(&tex, 120, 4)), (0, 8), "base level 0, max level 8");
    /* the sampler record (:1709-1734): LINEAR, mip NEAREST, the LOD range
     * whole, and the wraps the context's cube rule gives */
    let smp = k.at(g.recs + 24, 24).to_vec();
    assert_eq!(bits(&smp, 0, 3), 0b100, "mag LINEAR, min LINEAR, mip NEAREST");
    assert_eq!((bits(&smp, 8, 12), bits(&smp, 20, 12)), (0, 15 << 8), "LOD 0..15");
    let want = if yakogl::REPORT_ES2 { sampler71::WRAP_REPEAT } else { sampler71::WRAP_CLAMP };
    assert_eq!(
        (bits(&smp, 48, 3), bits(&smp, 51, 3)),
        (want, want),
        "wrap S, T: GL's REPEAT for ES 2.0's keyed face look-up, CLAMP_TO_EDGE when seamless"
    );
}
