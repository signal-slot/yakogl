// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2.functional.shaders.random.texture.* draws (image RT of
//! the Pi 5's dEQP-GLES2 tree; first filed as the no-texture family, now
//! the `shaders.random.texture.*` rule of
//! tools/cts/pi5-gles2-families/fragcoord-y.txt) record on the V3D 7.1
//! table with no refusal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2 --test v3d71_random_texture
//! ```
//!
//! On the board (slice tools/cts/log/2026-12-20-pi5-gles2-05f6abcc-rows01-16,
//! RT.console.txt) 37 of these cases ended with GL_INVALID_OPERATION at
//! glsRandomShaderCase.cpp:611, the glDrawElements of the case: the table
//! refused each draw with uniform71's "gl_FragCoord/gl_PointCoord y
//! transform (contents 0x10000)" (logged once, the repeats counted) and the
//! GL core logged "glDrawElements was not recorded (-134)" (capped at eight
//! lines). None of the 37 fragment shaders reads gl_FragCoord: each calls
//! `textureCube` on a cube with LINEAR filters (glsRandomShaderCase.cpp's
//! TEXTURE_MIN_FILTER / TEXTURE_MAG_FILTER), which the ES 2.0 GL core keys
//! `LodKey::cube_noseam`, whose level the 7.1 compiler computes from FDY,
//! which reads `FB_WPOS_Y_SCALE` (the fragcoord-y family's cube
//! explanation, tests/v3d71_fragcoord_draw.rs). The fragcoord-y fix gives
//! every 7.1 draw its y transform, and on the host no draw of the 200
//! random.texture cases is refused after it: no other cause is left.
//!
//! The pairs below are representative failing cases, copied from the
//! dEQP-GLES2 program harvest of tools/cts/deqp-es2-programs.sh (CTS
//! 93bca01, the one the board's images build): one with a 2D and a cube
//! sampler on unit 1, one with a vec3 GL uniform in the direction, one with
//! a bias, and two with int and float uniforms around the look-up. Each is
//! drawn as RandomShaderCase does it (a 64x64 viewport inside the window,
//! every sampler bound to a complete texture with CLAMP_TO_EDGE and LINEAR,
//! GL_TRIANGLES from GL_UNSIGNED_SHORT indices), and the test checks:
//!
//! * under the draw's key the fragment list carries `FB_WPOS_Y_SCALE`
//!   (the word the board refused), and without the cube key it does not;
//! * the draw records: no GL error, no table refusal, no "not recorded"
//!   line, one job.
//!
//! The arrays and the indices are buffer objects: the rig cannot reset the
//! GL core's client-array scratch between tests (tests/v3d71_data_spill.rs).
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online", feature = "report-es2"))]

mod v3d71_table_rig;

use std::ffi::{c_void, CStr, CString};

use v3d71_table_rig::{kicks, log_lines, logs_with, rig, Rig};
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
use yakogl::shaderc::online::store;
use yakogl::shaderc::online::v3d::link71::link_sources71;
use yakogl::shaderc::{LodKey, ShcV3dUniform};
use yakogl::v3d::table71::REFUSAL_PREFIX;
use yakogl::v3d::uniform71;

/// A window larger than the case's viewport, as on the board.
const WIN_W: u32 = 96;
const WIN_H: u32 = 80;
/// glsRandomShaderCase.cpp's VIEWPORT_WIDTH / VIEWPORT_HEIGHT.
const VP: i32 = 64;

/// One harvested case: its name under dEQP-GLES2.functional.shaders.random.texture.
struct Pair {
    case: &'static str,
    vs: &'static str,
    fs: &'static str,
}

const PAIRS: &[Pair] = &[
    Pair {
        case: "fragment.49",
        vs: "attribute vec4 dEQP_Position;\nattribute float a_h;\nattribute float a_l;\n\
             varying mediump float h;\nvarying mediump float l;\n\n\
             void main()\n{\n\tgl_Position = dEQP_Position;\n\th = a_h;\n\tl = a_l;\n}\n",
        fs: "precision mediump float;\n\
             float b = (vec4(0.5, true, 9.25, -3).r);\n\
             const bool c = bvec3(false, 1.0, 0.0).gb.t;\n\
             const float d = (-6.0) * float(-0.75);\n\
             const bool e = (bvec4(c, 1, 1, true)).p;\n\
             const vec4 f = vec4(-20.0, -2.5, 5, -3.5) - vec4(-7, -1, 2.0, 4) + (vec4(5, 2.5, -3.5, 3.0));\n\
             uniform sampler2D g;\nvarying mediump float h;\nconst bool i = (true);\n\
             uniform samplerCube j;\nconst bool k = bool((0));\nvarying mediump float l;\n\n\
             void main()\n{\n\
             \tgl_FragColor = textureCube(j, (vec3(c, l, k)));\n\
             \tvec4 a = texture2D(g, vec2(bool(i), h));\n\
             \ta = f + vec4(3.5, -4.0, e, d) - vec4(-3, c, -4.5, b).psqt;\n}\n",
    },
    Pair {
        case: "fragment.111",
        vs: "attribute vec4 dEQP_Position;\nattribute vec3 a_c;\nvarying mediump vec3 c;\n\n\
             void main()\n{\n\tgl_Position = dEQP_Position;\n\tc = a_c;\n}\n",
        fs: "precision mediump float;\nuniform samplerCube a;\nuniform mediump vec3 b;\n\
             varying mediump vec3 c;\n\n\
             void main()\n{\n\tgl_FragColor = textureCube(a, c - b);\n}\n",
    },
    Pair {
        case: "fragment.0",
        vs: "attribute vec4 dEQP_Position;\nattribute float a_b;\nattribute float a_g;\n\
             varying mediump float b;\nvarying mediump float g;\n\n\
             void main()\n{\n\tgl_Position = dEQP_Position;\n\tb = a_b;\n\tg = a_g;\n}\n",
        fs: "precision mediump float;\nuniform samplerCube a;\nvarying mediump float b;\n\
             uniform mediump float c;\nuniform mediump int d;\n\
             int e = ivec2(10.0, -13).s + -4;\nvarying mediump float g;\n\
             vec4 h = (vec4(true, 4.0, false, 1.25)) + vec4(5.0, -3, false, -13).arbg;\n\
             float i = (float(int(true)));\nconst bool j = bvec3(true, true, 0.5).x;\n\
             int k = int(-11) + int(j) - -2 * 1;\n\n\
             void main()\n{\n\
             \th = vec4(k, b, j, i).argb.qtsp;\n\tfloat f = b;\n\te = (e + int(-3));\n\tf = g;\n\
             \tgl_FragColor = textureCube(a, (vec3(e, d, c)), b + b);\n}\n",
    },
    Pair {
        case: "fragment.10",
        vs: "attribute vec4 dEQP_Position;\nattribute vec3 a_b;\nattribute float a_h;\n\
             varying mediump vec3 b;\nvarying mediump float h;\n\n\
             void main()\n{\n\tgl_Position = dEQP_Position;\n\tb = a_b;\n\th = a_h;\n}\n",
        fs: "precision mediump float;\nvec4 k = ((vec4(0.5, -13.2, false, -3)));\n\
             uniform samplerCube a;\nvarying mediump vec3 b;\nuniform mediump vec3 d;\n\
             const float e = 2.625 - -4.0 * float(-1);\nconst float f = 5.0 * -1.0;\n\
             uniform mediump int g;\nvarying mediump float h;\n\
             const bool i = bool(int(6) + int(f));\nuniform mediump float j;\n\n\
             void main()\n{\n\
             \tgl_FragColor = k.ragb;\n\
             \tgl_FragColor = (vec4(8.3, -10.75, j, i) - gl_FragColor);\n\tb;\n\
             \tvec3 c = vec3(3.5, h, int(g)) + vec3(1.25, f, e) * d;\n\
             \tgl_FragColor = textureCube(a, c - b);\n}\n",
    },
    Pair {
        case: "fragment.4",
        vs: "attribute vec4 dEQP_Position;\nattribute float a_b;\nattribute vec3 a_l;\n\
             attribute vec4 a_m;\nattribute float a_q;\n\
             varying mediump float b;\nvarying mediump vec3 l;\nvarying mediump vec4 m;\n\
             varying mediump float q;\n\n\
             void main()\n{\n\tgl_Position = dEQP_Position;\n\tb = a_b;\n\tl = a_l;\n\tm = a_m;\n\tq = a_q;\n}\n",
        fs: "precision mediump float;\nuniform samplerCube a;\nvarying mediump float b;\n\
             const bool d = bvec4(0.75, true, 1, true).ywxz.x;\n\
             const float e = (float(6.625) + 1.0);\nuniform mediump float f;\n\
             const int g = int((0));\nconst float h = vec3(-5.25, false, d).r * float(-1);\n\
             uniform mediump int i;\nconst bool k = bool(float(-7) - float(-7.0));\n\
             varying mediump vec3 l;\nvarying mediump vec4 m;\nint n = ((g));\n\
             const float o = vec3(g, 20.3, bool(0.5)).y;\nvarying mediump float q;\n\n\
             void main()\n{\n\
             \tint p = int(float(-17.0) + q);\n\
             \tgl_FragColor = vec4(p, float(n), o, float(n)).rabg;\n\
             \tgl_FragColor = (gl_FragColor) - m;\n\tfloat j = float(l.x);\n\
             \tgl_FragColor = vec4(float(k), j, int(i), h) - vec4(g, 37.125, f, e) * vec4(d, b, -0.5, -1.0);\n\
             \tint c = 0;\n\tgl_FragColor = textureCube(a, vec3(bool(c), b, float(-4)));\n}\n",
    },
];

struct Gl {
    ctx: *mut GlContext,
    _rig: Rig,
}

impl Gl {
    fn new() -> Gl {
        let rig = rig();
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(WIN_W, WIN_H) };
        assert!(!ctx.is_null());
        Gl { ctx, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

/// The contents codes of the fragment list of `vs` + `fs` as the 7.1 link
/// gives it under `fs_key`.
fn fs_contents(vs: &str, fs: &str, fs_key: LodKey) -> Vec<u32> {
    /* the compile key and the store are the process's: a turn with the tests
     * that draw, so the caller holds no `Gl` */
    let _turn = rig();
    let old = yakogl::shaderc::set_compile_lod_key(fs_key);
    let _keep = store::begin_keep().expect("keep");
    let l = store::with_scratch(|a| {
        let (sh, _) = link_sources71(vs.as_bytes(), None, LodKey::NONE, fs.as_bytes(), &[], a, store::keep())
            .unwrap_or_else(|e| panic!("link: {e:?}"));
        let (u, n): (*const ShcV3dUniform, u32) = (sh.v3d.fs.uniforms, sh.v3d.fs.num_uniforms);
        if n == 0 {
            return Vec::new();
        }
        // SAFETY: the program's list of `n` entries, in the open keep.
        unsafe { core::slice::from_raw_parts(u, n as usize) }.iter().map(|u| u.contents).collect()
    })
    .expect("scratch");
    yakogl::shaderc::set_compile_lod_key(old);
    l
}

/// Compile, link and use `p`; returns the program.
unsafe fn program(p: &Pair) -> GLuint {
    let compile = |ty: GLenum, src: &str| {
        let src = CString::new(src).unwrap();
        let s = glCreateShader(ty);
        let ptr = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &ptr, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "{}: shader {ty:#x} did not compile: {:?}", p.case, log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, p.vs));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, p.fs));
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "{}: the program did not link: {:?}", p.case, log_lines());
    glUseProgram(prog);
    prog
}

/// The name, size and type of active entry `i` of `prog`.
unsafe fn active(
    prog: GLuint,
    i: GLuint,
    get: unsafe extern "C" fn(GLuint, GLuint, GLsizei, *mut GLsizei, *mut GLint, *mut GLenum, *mut GLchar),
) -> (CString, GLenum) {
    let mut name = [0 as GLchar; 64];
    let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
    get(prog, i, name.len() as GLsizei, &mut len, &mut size, &mut ty, name.as_mut_ptr());
    (CStr::from_ptr(name.as_ptr()).to_owned(), ty)
}

/// A complete 64x64 RGBA8 2D texture on `unit`, CLAMP_TO_EDGE / LINEAR.
unsafe fn texture_2d(unit: u32) {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glActiveTexture(GL_TEXTURE0 + unit);
    glBindTexture(GL_TEXTURE_2D, t);
    let px: Vec<u8> = (0..64 * 64u32).flat_map(|i| [i as u8, (i >> 6) as u8, 0x40, 0xff]).collect();
    glTexImage2D(
        GL_TEXTURE_2D,
        0,
        GL_RGBA as GLint,
        64,
        64,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        px.as_ptr() as *const c_void,
    );
    sampler_params(GL_TEXTURE_2D);
}

/// A complete 16x16 RGBA8 cube map on `unit`, CLAMP_TO_EDGE / LINEAR.
unsafe fn texture_cube(unit: u32) {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glActiveTexture(GL_TEXTURE0 + unit);
    glBindTexture(GL_TEXTURE_CUBE_MAP, t);
    for face in 0..6u32 {
        let px: Vec<u8> = (0..256u32).flat_map(|i| [i as u8, (face * 40) as u8, 7, 0xff]).collect();
        glTexImage2D(
            GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
            0,
            GL_RGBA as GLint,
            16,
            16,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        );
    }
    sampler_params(GL_TEXTURE_CUBE_MAP);
}

unsafe fn sampler_params(target: GLenum) {
    glTexParameteri(target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
    glTexParameteri(target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
    glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
}

/// Set every active uniform of `prog`: samplers to their own unit with a
/// complete texture bound, the rest to small values. Returns the cube units.
unsafe fn uniforms(p: &Pair, prog: GLuint) -> Vec<u32> {
    let mut n: GLint = 0;
    glGetProgramiv(prog, GL_ACTIVE_UNIFORMS, &mut n);
    let (mut unit, mut cubes) = (0u32, Vec::new());
    for i in 0..n as GLuint {
        let (name, ty) = active(prog, i, glGetActiveUniform);
        let loc = glGetUniformLocation(prog, name.as_ptr());
        assert!(loc >= 0, "{}: {name:?}", p.case);
        match ty {
            GL_SAMPLER_2D | GL_SAMPLER_CUBE => {
                if ty == GL_SAMPLER_2D {
                    texture_2d(unit);
                } else {
                    texture_cube(unit);
                    cubes.push(unit);
                }
                glUniform1i(loc, unit as GLint);
                unit += 1;
            }
            GL_INT => glUniform1i(loc, -1),
            GL_FLOAT => glUniform1f(loc, 0.25),
            GL_INT_VEC2 => glUniform2i(loc, 1, -2),
            GL_INT_VEC4 => glUniform4i(loc, 1, -2, 0, 3),
            GL_FLOAT_VEC2 => glUniform2f(loc, 0.5, -0.25),
            GL_FLOAT_VEC3 => glUniform3f(loc, 0.5, -0.25, 0.75),
            GL_FLOAT_VEC4 => glUniform4f(loc, 0.5, -0.25, 0.75, 1.0),
            other => panic!("{}: uniform {name:?} of type {other:#x}", p.case),
        }
    }
    assert!(!cubes.is_empty(), "{}: no cube sampler", p.case);
    cubes
}

/// A 2x2 grid of vertices (dEQP's grid at its smallest): every active
/// attribute from a buffer object, `dEQP_Position` spanning clip space.
unsafe fn attributes(p: &Pair, prog: GLuint) {
    let mut n: GLint = 0;
    glGetProgramiv(prog, GL_ACTIVE_ATTRIBUTES, &mut n);
    for i in 0..n as GLuint {
        let (name, ty) = active(prog, i, glGetActiveAttrib);
        let comps = match ty {
            GL_FLOAT => 1,
            GL_FLOAT_VEC2 => 2,
            GL_FLOAT_VEC3 => 3,
            GL_FLOAT_VEC4 => 4,
            other => panic!("{}: attribute {name:?} of type {other:#x}", p.case),
        };
        let pos = name.as_bytes() == b"dEQP_Position";
        let corners = [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
        let data: Vec<f32> = corners
            .iter()
            .enumerate()
            .flat_map(|(v, &(x, y))| {
                (0..comps).map(move |c| match (pos, c) {
                    (true, 0) => x,
                    (true, 1) => y,
                    (true, 2) => 0.0,
                    (true, _) => 1.0,
                    (false, _) => 0.125 * (v as f32 + 1.0) - 0.25 * c as f32,
                })
            })
            .collect();
        let mut vbo: GLuint = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            core::mem::size_of_val(data.as_slice()) as GLsizeiptr,
            data.as_ptr() as *const c_void,
            GL_STATIC_DRAW,
        );
        let loc = glGetAttribLocation(prog, name.as_ptr());
        assert!(loc >= 0, "{}: {name:?}", p.case);
        glVertexAttribPointer(loc as GLuint, comps, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(loc as GLuint);
    }
}

/// Two triangles of the grid from a GL_UNSIGNED_SHORT element buffer.
unsafe fn draw_elements() {
    let idx: [u16; 6] = [0, 1, 2, 2, 1, 3];
    let mut ebo: GLuint = 0;
    glGenBuffers(1, &mut ebo);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
    glBufferData(
        GL_ELEMENT_ARRAY_BUFFER,
        core::mem::size_of_val(&idx) as GLsizeiptr,
        idx.as_ptr() as *const c_void,
        GL_STATIC_DRAW,
    );
    glViewport(11, 7, VP, VP);
    glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
    glFlush();
    glFinish();
}

#[test]
fn the_failing_pairs_read_the_y_scale_only_through_the_cube_key() {
    for p in PAIRS {
        let plain = fs_contents(p.vs, p.fs, LodKey::NONE);
        assert!(!plain.contains(&uniform71::FB_WPOS_Y_SCALE), "{}: no y word without the cube key: {plain:x?}", p.case);
        /* the draw's key: every cube unit filtered per face */
        let keyed = fs_contents(p.vs, p.fs, LodKey { cube_noseam: 0x7fff, ..LodKey::NONE });
        assert!(keyed.contains(&uniform71::FB_WPOS_Y_SCALE), "{}: the board's refused word: {keyed:x?}", p.case);
        assert!(
            keyed.iter().filter(|&&c| c >= 0x1_0000).all(|&c| c == uniform71::FB_WPOS_Y_SCALE),
            "{}: only the y scale among the y words: {keyed:x?}",
            p.case
        );
    }
}

#[test]
fn the_failing_pairs_record_with_no_refusal() {
    for p in PAIRS {
        let _g = Gl::new();
        // SAFETY: the context is current.
        let err = unsafe {
            let prog = program(p);
            let cubes = uniforms(p, prog);
            assert!(!cubes.is_empty());
            attributes(p, prog);
            draw_elements();
            glGetError()
        };
        assert_eq!(err, GL_NO_ERROR, "{}: the case's glDrawElements: {:?}", p.case, log_lines());
        assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{}: {:?}", p.case, logs_with(REFUSAL_PREFIX));
        assert!(logs_with("not recorded").is_empty(), "{}: {:?}", p.case, logs_with("not recorded"));
        assert_eq!(kicks().len(), 1, "{}: one job: {:?}", p.case, log_lines());
    }
}
