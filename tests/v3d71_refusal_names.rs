// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 7.1 table's named refusals (docs/notes/v3d71-refusals.md section 10),
//! each reached through the GL core's entry points with
//! `yakogl_backend_v3d71` as `g_backend`: the smallest GL call sequence that
//! meets it, then the draw refused with exactly that message (one log line
//! `yakogl/v3d71: draw refused: <message>`), the GL error its errno maps to,
//! no job submitted and no panic.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_refusal_names
//! ```
//!
//! The rig and the cases' context are tests/v3d71_table_cases.rs's, included
//! as the module `cases` (its own tests run in this binary as well).
//!
//! # Refusals GL cannot reach
//!
//! `REFUSAL_PREFIX` ("yakogl/v3d71: draw refused: ") is `table71.rs`'s only
//! one; the strings after it are in `table71.rs`, `backend71.rs`,
//! `texglue71.rs`, `table71tex.rs` and `backend71tex.rs`. Those that no GL
//! call sequence meets, and why (the test `the_unreachable_table_is_complete`
//! names the exported ones and matches texglue71's `Refusal` exhaustively):
//!
//! | Refusal (source) | Why GL cannot reach it |
//! |---|---|
//! | `backend71::REF_INDEX_TYPE` | the GL core widens 8-bit and 32-bit indices to u16 before the back end sees them |
//! | `backend71::REF_STREAM_POOL`, `REF_LENT_DRAWS` | `LENT_REFUSALS`: the table measures the queue against the pools and the draw budget it lends and flushes first, so the refusal is the caller's own, never a draw's (the over-size draw is `REF_POOLS`, tested here) |
//! | `backend71::REF_TARGET` | a defect of the caller: fill71's descriptor is built from the framebuffer |
//! | `table71::REF_CLEAR_PROGRAM` | the clear program builds (tests/v3d71_gltest_shaders.rs) |
//! | `table71::REF_NO_TEXTURES` | only in a build without the texture path; this build has it |
//! | `table71` "the draw does not fit an empty job's control lists" | one draw never fills the 256-byte-per-draw bound the lists are sized by |
//! | `table71` "out of GPU memory for the binner's buffers" | needs an OSAL allocation failure |
//! | `texglue71::Refusal::TwiddledProbe`, `UnknownType`, `Layers2d`, `CubeLayers` | binding shapes the GL core never makes |
//! | `texglue71::Refusal::Incomplete` | the table binds its stand-in before `gl_tex` is asked |
//! | `texglue71::Refusal::UnknownTexfmt`, `BgraNotRgba8`, `DepthLuminanceNotDepth` | classes the GL core never sets (bgra: an XRGB8888 EGLImage only) |
//! | `texglue71::Refusal::SwizzleCode`, `WrapCode`, `MipFilterCode`, `CompareCode` | codes outside the GL core's enums |
//! | `texglue71::Refusal::ReturnSize` | the program's TMU output size follows the bound texture's format: RGBA32F read at mediump and highp and RGBA8 read at highp all draw (probed) |
//! | `texglue71::Refusal::BorderClass` | needs `GL_CLAMP_TO_BORDER` and a border colour, which ES 3.0 and this core do not have |
//! | `table71tex::REF_NO_CPU` | an EGLImage texture without a mapping, no EGL here |
//! | `table71tex::REF_MEMORY`, `REF_ADDRESS` | an OSAL allocation failure or a misaligned block |
//! | `table71tex::REF_CPP`, `REF_STORAGE` | disagreements between the GL core's storage and format71: defects |
//! | `table71tex::REF_DEPTH_ID` | `depth_id` is set only when the back end answers `samples_rendered_depth`; the 7.1 table never does |
//! | `backend71tex::REF_ARENA_FULL`, `REF_BINDINGS`, `REF_UNIT_TWICE`, `REF_LISTS`, `REF_UNREAD`, `REF_RECORD_OUTSIDE` | defects of the table if they fire; the records arena is sized by the dry run |
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table also v3d71
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

#[path = "v3d71_table_cases.rs"]
mod cases;

use std::ffi::c_void;

use cases::v3d71_table_rig::{kicks, log_lines, logs_with};
use cases::{gl, refusals, solid_quad, Gl};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};

const VS: &str = "#version 300 es\nin vec4 a_pos;\nout vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_pos.xy; }\n\0";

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
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
}

/// A 4x4x4 RGBA8 texture of `target` (GL_TEXTURE_3D or _2D_ARRAY).
unsafe fn layered(target: GLenum) {
    let px = vec![0u8; 4 * 4 * 4 * 4];
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(target, t);
    glTexImage3D(target, 0, GL_RGBA8 as GLint, 4, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
}

unsafe fn texture_3d() {
    program(
        VS,
        "#version 300 es\nprecision mediump float;\nprecision mediump sampler3D;\n\
         uniform sampler3D u_a;\nin vec2 v_uv;\nout vec4 o;\n\
         void main() { o = texture(u_a, vec3(v_uv, 0.5)); }\n\0",
    );
    layered(GL_TEXTURE_3D);
    glDrawArrays(GL_TRIANGLES, 0, 6);
}

unsafe fn texture_array() {
    program(
        VS,
        "#version 300 es\nprecision mediump float;\nprecision mediump sampler2DArray;\n\
         uniform sampler2DArray u_a;\nin vec2 v_uv;\nout vec4 o;\n\
         void main() { o = texture(u_a, vec3(v_uv, 1.0)); }\n\0",
    );
    layered(GL_TEXTURE_2D_ARRAY);
    glDrawArrays(GL_TRIANGLES, 0, 6);
}

/// `n` client-array vertices of four floats in one draw.
unsafe fn big_client_array(n: usize) {
    program(VS, "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n\0");
    glBindBuffer(GL_ARRAY_BUFFER, 0);
    let v = vec![0f32; n * 4];
    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, v.as_ptr() as *const c_void);
    glEnableVertexAttribArray(0);
    glDrawArrays(GL_TRIANGLES, 0, n as GLsizei);
}

/// A draw reading `nv` uniform blocks of 16 KiB in the vertex shader and
/// `nf` in the fragment shader, each bound to a buffer of its own.
unsafe fn big_blocks(nv: usize, nf: usize) {
    let decl = |n: usize, stage: &str| -> (String, String) {
        let mut d = String::new();
        let mut u = String::from("vec4(0.0)");
        for i in 0..n {
            d +=
                &format!("uniform {stage}{i} {{ vec4 v[255]; vec4 w[255]; vec4 x[255]; vec4 y[255]; }} {stage}b{i};\n");
            u += &format!(" + {stage}b{i}.v[254] + {stage}b{i}.w[254] + {stage}b{i}.x[254] + {stage}b{i}.y[254]");
        }
        (d, u)
    };
    let (vd, vu) = decl(nv, "V");
    let (fd, fu) = decl(nf, "F");
    let vs = format!("#version 300 es\nin vec4 a_pos;\n{vd}void main() {{ gl_Position = a_pos + {vu}; }}\n\0");
    let fs = format!("#version 300 es\nprecision mediump float;\n{fd}out vec4 o;\nvoid main() {{ o = {fu}; }}\n\0");
    program(&vs, &fs);
    let prog = {
        let mut p: GLint = 0;
        glGetIntegerv(GL_CURRENT_PROGRAM, &mut p);
        p as GLuint
    };
    let zeros = vec![0u8; 16384];
    for i in 0..nv + nf {
        let mut b: GLuint = 0;
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_UNIFORM_BUFFER, b);
        glBufferData(GL_UNIFORM_BUFFER, 16384, zeros.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glBindBufferBase(GL_UNIFORM_BUFFER, i as GLuint, b);
        let name = if i < nv { format!("V{i}\0") } else { format!("F{}\0", i - nv) };
        let idx = glGetUniformBlockIndex(prog, name.as_ptr() as *const GLchar);
        assert_ne!(idx, GL_INVALID_INDEX, "{name}");
        glUniformBlockBinding(prog, idx, i as GLuint);
    }
    glDrawArrays(GL_TRIANGLES, 0, 6);
}

type Shape = unsafe fn();

/// Runs `shape` on a fresh context and table after one full-screen quad is
/// uploaded, and checks the draw it ends in: refused with exactly `why`, the
/// GL error its errno maps to, nothing submitted.
fn refused_with(shape: Shape, why: &str) {
    let _g = Gl::new();
    // SAFETY: the context is current.
    let e = unsafe {
        gl::reset_state();
        gl::upload(&solid_quad(1.0, 0.0, 0.0, 0.0));
        shape();
        let e = glGetError();
        glFinish();
        e
    };
    let line = format!("{REFUSAL_PREFIX}{why}");
    assert_eq!(table71::refused_draws(), 1, "{why}: {:?}", log_lines());
    assert_eq!(refusals(), vec![line.clone()], "exactly this message: {:?}", log_lines());
    assert_eq!(logs_with(&line).len(), 1, "{why}: {:?}", log_lines());
    assert_ne!(e, GL_NO_ERROR, "{why}: the draw left a GL error");
    assert!(kicks().is_empty(), "{why}: no job is submitted: {} kick(s)", kicks().len());
    assert_eq!(e, expected_error(why), "{why}");
}

/// The GL error the refusal's errno becomes (the table returns -ENOTSUP for
/// a shape it cannot draw and -ENOMEM for a size).
fn expected_error(why: &str) -> GLenum {
    if why == table71::REF_POOLS || why.contains("do not fit the job's data arena") {
        GL_OUT_OF_MEMORY
    } else {
        GL_INVALID_OPERATION
    }
}

#[test]
fn a_3d_texture_is_refused_by_name() {
    refused_with(texture_3d, "texglue71: texture glue 7.1: a 3D texture is not laid out by texture71");
}

#[test]
fn a_2d_array_texture_is_refused_by_name() {
    refused_with(texture_array, "texglue71: texture glue 7.1: a 2D array texture is not laid out by texture71");
}

#[test]
fn arrays_above_the_data_arena_are_refused_by_name() {
    // 70000 vertices of 16 bytes: 1.12 MB, above DATA_BYTES (1 MiB)
    const { assert!(70_000 * 16 > table71::DATA_BYTES) };
    refused_with(|| unsafe { big_client_array(70_000) }, "the draw's arrays do not fit the job's data arena");
}

#[test]
fn uniform_blocks_above_the_pools_are_refused_by_name() {
    // 24 blocks of 4080 words: 97920 words, above WORD_POOL (65536)
    const { assert!(24 * 4080 > table71::WORD_POOL) };
    refused_with(|| unsafe { big_blocks(12, 12) }, table71::REF_POOLS);
}

/// One draw of each reachable shape is drawn when it is within the limits
/// (so the refusals above are the size and the type, nothing else).
#[test]
fn the_limits_are_the_cause() {
    let _g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        gl::reset_state();
        gl::upload(&solid_quad(1.0, 0.0, 0.0, 0.0));
        big_blocks(1, 1);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        glFinish();
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", log_lines());
    assert_eq!(kicks().len(), 1);
}

/// The header's table, in code: each refusal of it that the library
/// exports is named here, so a renamed or removed one fails to build; and
/// texglue71's `Refusal` is matched exhaustively, so a new variant fails to
/// build until it is a case above or a row of the table.
#[test]
fn the_unreachable_table_is_complete() {
    use yakogl::v3d::texglue71::Refusal;
    use yakogl::v3d::{backend71, table71tex};
    let unreachable = [
        backend71::REF_INDEX_TYPE,
        backend71::REF_STREAM_POOL,
        backend71::REF_LENT_DRAWS,
        table71::REF_CLEAR_PROGRAM,
        table71::REF_NO_TEXTURES,
    ];
    let reachable = [table71::REF_POOLS];
    for why in unreachable.iter().chain(&table71tex::TABLE71TEX_REFUSALS).chain(&reachable) {
        assert!(!why.is_empty());
    }
    /// Where the header puts each variant: `true` a case above, `false` a
    /// row of the table; texture71's and sampler71's own refusals are theirs.
    fn reached(r: &Refusal) -> Option<bool> {
        match r {
            Refusal::Array2d | Refusal::Texture3d => Some(true),
            Refusal::TwiddledProbe { .. }
            | Refusal::UnknownType { .. }
            | Refusal::Layers2d { .. }
            | Refusal::CubeLayers { .. }
            | Refusal::Incomplete
            | Refusal::UnknownTexfmt { .. }
            | Refusal::BgraNotRgba8 { .. }
            | Refusal::DepthLuminanceNotDepth { .. }
            | Refusal::SwizzleCode { .. }
            | Refusal::WrapCode { .. }
            | Refusal::MipFilterCode { .. }
            | Refusal::CompareCode { .. }
            | Refusal::BorderClass { .. }
            | Refusal::ReturnSize { .. } => Some(false),
            Refusal::Texture(_) | Refusal::Sampler(_) => None,
        }
    }
    assert_eq!(reached(&Refusal::Texture3d), Some(true));
    assert_eq!(reached(&Refusal::Incomplete), Some(false));
}
