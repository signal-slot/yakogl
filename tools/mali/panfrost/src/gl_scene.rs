// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The jm_ref scenes (jm_ref/scenes.txt) drawn through YakoGL's EGL and GL
//! entry points, as tools/mali/gl_ref.py draws them through Mesa's: the
//! same GL calls in the same order for the arguments a scene gives, so the
//! frame the library's arch-7 path builds (src/mali/backend_jm.rs, the
//! frame of src/mali/jm/, the programs our Bifrost compile made at their
//! link) can be walked and compared with Mesa's own frame of the
//! scene (tests/gl_ref.rs). The OSAL is whatever is installed.
//!
//! gl_ref.py's defaults and rules, read from tools/mali/gl_ref.py: a 64x64
//! RGBA8 texture as the FBO's colour attachment (`--target rgb565`: an
//! RGB565 renderbuffer; ES 3.0 formats: one texture an attachment, in an ES
//! 3 context, an integer one cleared with glClearBuffer*), `--depth-stencil` a D24S8 renderbuffer on both
//! attachments; the attributes bound to 0, 1, ... in declaration order,
//! each a client array of six zero vec4s (`--constant-attrib` gives one
//! its current value instead, `--interleaved` one zeroed array buffer);
//! each sampler, a structure's too, a texture at its own unit (a samplerCube gl_test case
//! 113's 16x16 RGBA8 cube of five levels, with `--cube-filter`'s filters
//! and wraps when given, a sampler2D `--tex2d`'s or a 2x2
//! RGBA8; `--etc1` makes each of them GL_ETC1_RGB8_OES blocks, an
//! ascending byte count a block; `--texture` gives the n-th sampler a texture
//! of its own target, format, levels and state, zero texels); `--uniform-values` sets uniform k's component c to 16(k + 1) +
//! c (an int its integer, a bool true where c is even); the viewport and
//! depth range, a clear to opaque blue or `--clear-color` (with depth and stencil, under
//! `--depth-stencil`'s state), the scene's state, six vertices (or
//! `--indices`, from a client array or `--element-buffer`'s element buffer;
//! `--no-colour` leaves the colour attachment out), glFlush; `--second-frame` draws again into the kept
//! target and flushes, after `--second-clear`'s clear (scissored by
//! `--second-clear-scissor`, masked by `--second-clear-mask`) or `--second-clear-buffer`'s. `--instances`, `--divisors`, `--vertices` and `--first` are
//! gl_ref.py's instanced draws, `--occlusion` and `--occlusion-across` its queries around one draw and around both frames'
//! (of an ES 3.00 shader pair: the ES 2.0 extension's calls are not driven here). `--target xrgb8888` (a pbuffer)
//! is not driven here: such a scene is reported as not run.

use std::ffi::CString;
use std::path::Path;

use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::{glDrawArrays, glDrawArraysInstanced, glDrawElements, glDrawElementsInstanced};
use yakogl::gl::egl::{
    eglChooseConfig, eglCreateContext, eglCreatePbufferSurface, eglDestroyContext, eglDestroySurface, eglGetDisplay,
    eglInitialize, eglMakeCurrent,
};
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::{glBeginQuery, glClearBufferfv, glClearBufferiv, glClearBufferuiv, glEndQuery, glGenQueries};
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBindRenderbuffer, glCheckFramebufferStatus, glDrawBuffers, glFramebufferRenderbuffer,
    glFramebufferTexture2D, glGenFramebuffers, glGenRenderbuffers, glRenderbufferStorage,
};
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramInfoLog, glGetProgramiv, glGetUniformLocation,
    glLinkProgram, glUniform1fv, glUniform1i, glUniform1iv, glUniform2fv, glUniform2iv, glUniform3fv, glUniform3iv,
    glUniform4fv, glUniform4iv, glUniformMatrix2fv, glUniformMatrix3fv, glUniformMatrix4fv, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderInfoLog, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{
    glBlendColor, glBlendEquation, glBlendEquationSeparate, glBlendFunc, glBlendFuncSeparate, glClear, glClearColor,
    glColorMask, glCullFace, glDepthFunc, glDepthMask, glDepthRangef, glDisable, glEnable, glFlush, glFrontFace,
    glGetError, glLineWidth, glPolygonOffset, glScissor, glStencilFunc, glStencilFuncSeparate, glStencilMaskSeparate,
    glStencilOp, glStencilOpSeparate, glViewport,
};
use yakogl::gl::texture::{
    glActiveTexture, glBindTexture, glCompressedTexImage2D, glCompressedTexImage3D, glGenTextures, glTexImage2D,
    glTexImage3D, glTexParameterf, glTexParameteri,
};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{
    glEnableVertexAttribArray, glVertexAttrib4f, glVertexAttribDivisor, glVertexAttribIPointer, glVertexAttribPointer,
};

/// One line of jm_ref/scenes.txt.
#[derive(Clone, Debug)]
pub struct Scene {
    pub name: String,
    pub vs: String,
    pub fs: String,
    pub args: Vec<String>,
}

impl Scene {
    /// The scene draws into an ES 3.0 format, in an ES 3 context, which a
    /// `report-es2` build does not make.
    pub fn es3_target(&self) -> bool {
        let t = self.args.iter().position(|a| a == "--target").and_then(|i| self.args.get(i + 1));
        t.is_some_and(|t| t != "rgb565" && t != "xrgb8888")
    }
}

/// The scenes of a scenes.txt.
pub fn scenes(text: &str) -> Vec<Scene> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w.len() >= 3).then(|| Scene {
                name: w[0].into(),
                vs: w[1].into(),
                fs: w[2].into(),
                args: w[3..].iter().map(|s| s.to_string()).collect(),
            })
        })
        .collect()
}

/// What a scene's run came to: the back end's counters over it and its
/// latest refusal.
#[derive(Debug)]
pub struct SceneRun {
    /// glGetError after the draws (a refused draw is GL_INVALID_OPERATION).
    pub error: GLenum,
    pub lost: u32,
    pub refused: u32,
    pub refusal: Option<&'static str>,
}

/// gl_ref.py's names of GL enums.
fn gl_enum(name: &str) -> Result<GLenum, String> {
    Ok(match name {
        "NEVER" => GL_NEVER,
        "LESS" => GL_LESS,
        "EQUAL" => GL_EQUAL,
        "LEQUAL" => GL_LEQUAL,
        "GREATER" => GL_GREATER,
        "NOTEQUAL" => GL_NOTEQUAL,
        "GEQUAL" => GL_GEQUAL,
        "ALWAYS" => GL_ALWAYS,
        "KEEP" => GL_KEEP,
        "ZERO" => GL_ZERO,
        "REPLACE" => GL_REPLACE,
        "INCR" => GL_INCR,
        "DECR" => GL_DECR,
        "INVERT" => GL_INVERT,
        "INCR_WRAP" => GL_INCR_WRAP,
        "DECR_WRAP" => GL_DECR_WRAP,
        "ONE" => GL_ONE,
        "SRC_COLOR" => GL_SRC_COLOR,
        "ONE_MINUS_SRC_COLOR" => GL_ONE_MINUS_SRC_COLOR,
        "SRC_ALPHA" => GL_SRC_ALPHA,
        "ONE_MINUS_SRC_ALPHA" => GL_ONE_MINUS_SRC_ALPHA,
        "DST_ALPHA" => GL_DST_ALPHA,
        "ONE_MINUS_DST_ALPHA" => GL_ONE_MINUS_DST_ALPHA,
        "DST_COLOR" => GL_DST_COLOR,
        "ONE_MINUS_DST_COLOR" => GL_ONE_MINUS_DST_COLOR,
        "SRC_ALPHA_SATURATE" => GL_SRC_ALPHA_SATURATE,
        "CONSTANT_COLOR" => GL_CONSTANT_COLOR,
        "ONE_MINUS_CONSTANT_COLOR" => GL_ONE_MINUS_CONSTANT_COLOR,
        "CONSTANT_ALPHA" => GL_CONSTANT_ALPHA,
        "FUNC_ADD" => GL_FUNC_ADD,
        "FUNC_SUBTRACT" => GL_FUNC_SUBTRACT,
        "FUNC_REVERSE_SUBTRACT" => GL_FUNC_REVERSE_SUBTRACT,
        "MIN" => GL_MIN,
        "MAX" => GL_MAX,
        "ONE_MINUS_CONSTANT_ALPHA" => GL_ONE_MINUS_CONSTANT_ALPHA,
        "NEAREST" => GL_NEAREST,
        "LINEAR" => GL_LINEAR,
        "NEAREST_MIPMAP_NEAREST" => GL_NEAREST_MIPMAP_NEAREST,
        "LINEAR_MIPMAP_NEAREST" => GL_LINEAR_MIPMAP_NEAREST,
        "NEAREST_MIPMAP_LINEAR" => GL_NEAREST_MIPMAP_LINEAR,
        "LINEAR_MIPMAP_LINEAR" => GL_LINEAR_MIPMAP_LINEAR,
        "REPEAT" => GL_REPEAT,
        "CLAMP_TO_EDGE" => GL_CLAMP_TO_EDGE,
        "MIRRORED_REPEAT" => GL_MIRRORED_REPEAT,
        _ => return Err(format!("gl_scene: not a GL name gl_ref.py takes: {name}")),
    })
}

fn floats(v: &str) -> Result<Vec<f32>, String> {
    v.split(',').map(|x| x.parse().map_err(|_| format!("gl_scene: not a number list: {v}"))).collect()
}

fn ints(v: &str) -> Result<Vec<i64>, String> {
    v.split(',').map(|x| x.parse().map_err(|_| format!("gl_scene: not an integer list: {v}"))).collect()
}

/// `FUNC,REF,VALUEMASK,FAIL,ZFAIL,ZPASS,WRITEMASK`.
type StencilArgs = (GLenum, GLint, GLuint, GLenum, GLenum, GLenum, GLuint);

fn stencil(v: &str) -> Result<StencilArgs, String> {
    let w: Vec<&str> = v.split(',').collect();
    if w.len() != 7 {
        return Err(format!("gl_scene: --stencil FUNC,REF,VALUEMASK,FAIL,ZFAIL,ZPASS,WRITEMASK: {v}"));
    }
    let n = |s: &str| s.parse::<u32>().map_err(|_| format!("gl_scene: not a stencil value: {s}"));
    Ok((gl_enum(w[0])?, n(w[1])? as GLint, n(w[2])?, gl_enum(w[3])?, gl_enum(w[4])?, gl_enum(w[5])?, n(w[6])?))
}

/// gl_ref.py's `ES3_TARGETS`: an ES 3.0 colour format's name, internal
/// format, format and type.
#[rustfmt::skip]
const ES3_TARGETS: &[(&str, GLenum, GLenum, GLenum)] = &[
    ("rgba8", GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE),
    ("srgb8_alpha8", GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE),
    ("rgb10_a2", GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV),
    ("r8", GL_R8, GL_RED, GL_UNSIGNED_BYTE),
    ("rg8", GL_RG8, GL_RG, GL_UNSIGNED_BYTE),
    ("r16f", GL_R16F, GL_RED, GL_HALF_FLOAT),
    ("rg16f", GL_RG16F, GL_RG, GL_HALF_FLOAT),
    ("rgba16f", GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT),
    ("r8i", GL_R8I, GL_RED_INTEGER, GL_BYTE),
    ("r8ui", GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE),
    ("r16i", GL_R16I, GL_RED_INTEGER, GL_SHORT),
    ("r16ui", GL_R16UI, GL_RED_INTEGER, GL_UNSIGNED_SHORT),
    ("r32i", GL_R32I, GL_RED_INTEGER, GL_INT),
    ("r32ui", GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT),
    ("rg8i", GL_RG8I, GL_RG_INTEGER, GL_BYTE),
    ("rg8ui", GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE),
    ("rg16i", GL_RG16I, GL_RG_INTEGER, GL_SHORT),
    ("rg16ui", GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT),
    ("rg32i", GL_RG32I, GL_RG_INTEGER, GL_INT),
    ("rg32ui", GL_RG32UI, GL_RG_INTEGER, GL_UNSIGNED_INT),
    ("rgba8i", GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE),
    ("rgba8ui", GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE),
    ("rgba16i", GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT),
    ("rgba16ui", GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT),
    ("rgba32i", GL_RGBA32I, GL_RGBA_INTEGER, GL_INT),
    ("rgba32ui", GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT),
    ("rgb10_a2ui", GL_RGB10_A2UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT_2_10_10_10_REV),
];

/// gl_ref.py's `INT_CLEAR` and `UINT_CLEAR`.
const INT_CLEAR: [GLint; 4] = [0x11, -0x22, 0x33, -0x44];
const UINT_CLEAR: [GLuint; 4] = [0x11, 0x22, 0x33, 1];

/// gl_ref.py's `clear_buffer`: draw buffer `i` alone, by its target's type.
///
/// # Safety
/// A context is current.
unsafe fn clear_buffer(targets: &[String], i: usize) {
    // SAFETY: four values each.
    unsafe {
        match targets.get(i).map_or("rgba8", String::as_str) {
            "none" => {}
            n if n.ends_with("ui") => glClearBufferuiv(GL_COLOR, i as GLint, UINT_CLEAR.as_ptr()),
            n if n.ends_with('i') => glClearBufferiv(GL_COLOR, i as GLint, INT_CLEAR.as_ptr()),
            _ => glClearBufferfv(GL_COLOR, i as GLint, [0.25f32, 0.5, 0.75, 1.0].as_ptr()),
        }
    }
}

/// gl_ref.py's `clear`: glClear, an integer target's colour with
/// glClearBuffer*.
///
/// # Safety
/// A context is current.
unsafe fn clear(targets: &[String], mut bits: GLbitfield) {
    // SAFETY: plain GL calls.
    unsafe {
        if bits & GL_COLOR_BUFFER_BIT != 0 && targets.iter().any(|n| n.ends_with('i')) {
            (0..targets.len()).for_each(|i| clear_buffer(targets, i));
            bits &= !GL_COLOR_BUFFER_BIT;
        }
        if bits != 0 {
            glClear(bits);
        }
    }
}

/// The GL state a scene's arguments set (gl_ref.py's options).
#[derive(Default)]
struct Args {
    prim: GLenum,
    size: (i32, i32),
    viewport: Option<[i32; 4]>,
    depth_range: (f32, f32),
    zs: bool,
    depth_func: GLenum,
    depth_mask: bool,
    stencil: Option<StencilArgs>,
    stencil_back: Option<StencilArgs>,
    /// glBlendFunc's two factors, or glBlendFuncSeparate's four.
    blend: Option<Vec<GLenum>>,
    /// glBlendEquation's mode, or glBlendEquationSeparate's two.
    blend_equation: Option<Vec<GLenum>>,
    blend_color: [f32; 4],
    cull: Option<GLenum>,
    front_face: Option<GLenum>,
    polygon_offset: Option<[f32; 2]>,
    scissor: Option<[i32; 4]>,
    color_mask: Option<[u8; 4]>,
    line_width: Option<f32>,
    indices: Option<(u32, Vec<u32>)>,
    /// `--element-buffer`: the indices in an element buffer from this
    /// byte on, drawn from there (read in place).
    element_offset: Option<usize>,
    /// `--no-colour`: the D24S8 renderbuffer alone, no colour attachment.
    no_colour: bool,
    uniform_values: bool,
    rgb565: bool,
    /// `--target` with ES 3.0 formats: one texture an attachment, `none`
    /// for one left out; empty for the other targets.
    targets: Vec<String>,
    clear_color: [f32; 4],
    /// `--second-clear-buffer N`.
    second_clear_buffer: Option<usize>,
    constant: Option<(String, [f32; 4])>,
    clear_only: bool,
    second: bool,
    /// `--second-clear`: the buffer bits the second frame clears first,
    /// with `--second-clear-scissor`'s box and `--second-clear-mask`.
    second_clear: GLbitfield,
    second_clear_scissor: Option<[i32; 4]>,
    second_clear_mask: Option<[u8; 4]>,
    interleaved: bool,
    tex2d: Option<Tex2d>,
    /// `--cube-filter`: a cube map's min and mag filters, S and T wraps.
    cube_filter: Option<(GLenum, GLenum, GLenum, GLenum)>,
    /// `--etc1`: the textures are GL_ETC1_RGB8_OES blocks.
    etc1: bool,
    /// `--texture`, one a sampler in unit order.
    textures: Vec<TextureSpec>,
    /// `--attrib-bindings`: glBindAttribLocation's (name, location) pairs.
    bindings: Option<Vec<(String, u32)>>,
    /// `--instances N`: the instanced draw calls.
    instances: Option<GLsizei>,
    /// `--divisors`: one an attribute.
    divisors: Option<Vec<u32>>,
    /// `--vertices N` and `--first F`.
    vertices: Option<GLsizei>,
    first: GLint,
    /// `--occlusion`: a query around each draw; `--occlusion-across`: one
    /// around both frames'.
    occlusion: bool,
    across: bool,
    /// `--draws N`: the draw made N times into the frame (1 when absent).
    /// This driver's own, for a frame no excerpt holds (gl_ref.py has no
    /// such option): tests/jm_split.rs.
    draws: Option<u32>,
}

/// `--tex2d`: size, levels, min and mag filters, S and T wraps.
type Tex2d = ((i32, i32), u32, GLenum, GLenum, GLenum, GLenum);

/// One `--texture TARGET,FORMAT,WxH[xD],LEVELS[,KEY=VALUE...]`.
struct TextureSpec {
    target: GLenum,
    format: TexelsOf,
    size: Vec<i32>,
    levels: i32,
    ints: Vec<(GLenum, GLint)>,
    floats: Vec<(GLenum, f32)>,
}

/// An internal format and what an upload of it is made of.
#[derive(Clone, Copy)]
enum TexelsOf {
    /// (internal format, format, type)
    Texels(GLenum, GLenum, GLenum),
    /// (internal format, bytes a 4x4 block)
    Blocks(GLenum, i32),
}

/// gl_ref.py's TEXTURE_FORMATS.
fn texture_format(name: &str) -> Result<TexelsOf, String> {
    use TexelsOf::{Blocks, Texels};
    Ok(match name {
        "RGBA8" => Texels(GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE),
        "SRGB8_ALPHA8" => Texels(GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE),
        "R16F" => Texels(GL_R16F, GL_RED, GL_HALF_FLOAT),
        "RGBA16F" => Texels(GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT),
        "R32F" => Texels(GL_R32F, GL_RED, GL_FLOAT),
        "RGBA32F" => Texels(GL_RGBA32F, GL_RGBA, GL_FLOAT),
        "R11F_G11F_B10F" => Texels(GL_R11F_G11F_B10F, GL_RGB, GL_UNSIGNED_INT_10F_11F_11F_REV),
        "RGB9_E5" => Texels(GL_RGB9_E5, GL_RGB, GL_UNSIGNED_INT_5_9_9_9_REV),
        "RGB10_A2UI" => Texels(GL_RGB10_A2UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT_2_10_10_10_REV),
        "R8_SNORM" => Texels(GL_R8_SNORM, GL_RED, GL_BYTE),
        "RG8_SNORM" => Texels(GL_RG8_SNORM, GL_RG, GL_BYTE),
        "RGBA8_SNORM" => Texels(GL_RGBA8_SNORM, GL_RGBA, GL_BYTE),
        "R8UI" => Texels(GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE),
        "R8I" => Texels(GL_R8I, GL_RED_INTEGER, GL_BYTE),
        "RG8UI" => Texels(GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE),
        "RG8I" => Texels(GL_RG8I, GL_RG_INTEGER, GL_BYTE),
        "RGBA8UI" => Texels(GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE),
        "RGBA8I" => Texels(GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE),
        "R16UI" => Texels(GL_R16UI, GL_RED_INTEGER, GL_UNSIGNED_SHORT),
        "R16I" => Texels(GL_R16I, GL_RED_INTEGER, GL_SHORT),
        "RG16UI" => Texels(GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT),
        "RG16I" => Texels(GL_RG16I, GL_RG_INTEGER, GL_SHORT),
        "RGBA16UI" => Texels(GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT),
        "RGBA16I" => Texels(GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT),
        "R32UI" => Texels(GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT),
        "R32I" => Texels(GL_R32I, GL_RED_INTEGER, GL_INT),
        "RG32UI" => Texels(GL_RG32UI, GL_RG_INTEGER, GL_UNSIGNED_INT),
        "RG32I" => Texels(GL_RG32I, GL_RG_INTEGER, GL_INT),
        "RGBA32UI" => Texels(GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT),
        "RGBA32I" => Texels(GL_RGBA32I, GL_RGBA_INTEGER, GL_INT),
        "DEPTH_COMPONENT32F" => Texels(GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT),
        "DEPTH_COMPONENT24" => Texels(GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT),
        "RGB8_ETC2" => Blocks(GL_COMPRESSED_RGB8_ETC2, 8),
        "SRGB8_ETC2" => Blocks(GL_COMPRESSED_SRGB8_ETC2, 8),
        "RGB8_A1_ETC2" => Blocks(GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2, 8),
        "RGBA8_ETC2_EAC" => Blocks(GL_COMPRESSED_RGBA8_ETC2_EAC, 16),
        "SRGB8_ALPHA8_ETC2_EAC" => Blocks(GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC, 16),
        _ => return Err(format!("gl_scene: --texture of {name}")),
    })
}

/// gl_ref.py's `parse_texture`.
fn texture_spec(text: &str) -> Result<TextureSpec, String> {
    let bad = || format!("gl_scene: --texture {text}");
    let mut w = text.split(',');
    let mut next = || w.next().ok_or_else(bad);
    let target = match next()? {
        "2d" => GL_TEXTURE_2D,
        "cube" => GL_TEXTURE_CUBE_MAP,
        "3d" => GL_TEXTURE_3D,
        "array" => GL_TEXTURE_2D_ARRAY,
        _ => return Err(bad()),
    };
    let format = texture_format(next()?)?;
    let size: Vec<i32> = next()?.split('x').map(|x| x.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
    let levels = next()?.parse().map_err(|_| bad())?;
    let (mut ints, mut floats) = (Vec::new(), Vec::new());
    for item in w {
        let (k, v) = item.split_once('=').ok_or_else(bad)?;
        let int = || v.parse::<GLint>().map_err(|_| bad());
        let float = || v.parse::<f32>().map_err(|_| bad());
        match k {
            "min" => ints.push((GL_TEXTURE_MIN_FILTER, gl_enum(v)? as GLint)),
            "mag" => ints.push((GL_TEXTURE_MAG_FILTER, gl_enum(v)? as GLint)),
            "s" => ints.push((GL_TEXTURE_WRAP_S, gl_enum(v)? as GLint)),
            "t" => ints.push((GL_TEXTURE_WRAP_T, gl_enum(v)? as GLint)),
            "r" => ints.push((GL_TEXTURE_WRAP_R, gl_enum(v)? as GLint)),
            "base" => ints.push((GL_TEXTURE_BASE_LEVEL, int()?)),
            "max" => ints.push((GL_TEXTURE_MAX_LEVEL, int()?)),
            "minlod" => floats.push((GL_TEXTURE_MIN_LOD, float()?)),
            "maxlod" => floats.push((GL_TEXTURE_MAX_LOD, float()?)),
            "swizzle" => {
                for (pname, c) in
                    [GL_TEXTURE_SWIZZLE_R, GL_TEXTURE_SWIZZLE_G, GL_TEXTURE_SWIZZLE_B, GL_TEXTURE_SWIZZLE_A]
                        .into_iter()
                        .zip(v.chars())
                {
                    let source = match c {
                        'R' => GL_RED,
                        'G' => GL_GREEN,
                        'B' => GL_BLUE,
                        'A' => GL_ALPHA,
                        '0' => GL_ZERO,
                        '1' => GL_ONE,
                        _ => return Err(bad()),
                    };
                    ints.push((pname, source as GLint));
                }
            }
            "func" => {
                ints.push((GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint));
                ints.push((GL_TEXTURE_COMPARE_FUNC, gl_enum(v)? as GLint));
            }
            _ => return Err(bad()),
        }
    }
    let layered = matches!(target, GL_TEXTURE_3D | GL_TEXTURE_2D_ARRAY);
    if size.len() != if layered { 3 } else { 2 } {
        return Err(bad());
    }
    Ok(TextureSpec { target, format, size, levels, ints, floats })
}

/// gl_ref.py's `give_texture`: the texture `spec` as `name`, bound to the
/// active unit, its texels zero.
fn give_texture(name: GLuint, spec: &TextureSpec) {
    let target = spec.target;
    let faces: Vec<GLenum> = if target == GL_TEXTURE_CUBE_MAP {
        (0..6).map(|f| GL_TEXTURE_CUBE_MAP_POSITIVE_X + f).collect()
    } else {
        vec![target]
    };
    // SAFETY: plain GL calls; `zeros` covers 16 bytes a texel of the level,
    // its rows padded.
    unsafe {
        glBindTexture(target, name);
        for level in 0..spec.levels {
            let (w, h) = ((spec.size[0] >> level).max(1), (spec.size[1] >> level).max(1));
            let depth = spec.size.get(2).map(|&d| if target == GL_TEXTURE_3D { (d >> level).max(1) } else { d });
            let zeros = vec![0u8; (16 * (w + 4) * (h + 4) * depth.unwrap_or(1)) as usize];
            let p = zeros.as_ptr().cast();
            for &face in &faces {
                match (spec.format, depth) {
                    (TexelsOf::Blocks(ifmt, bytes), None) => {
                        glCompressedTexImage2D(face, level, ifmt, w, h, 0, ((w + 3) / 4) * ((h + 3) / 4) * bytes, p)
                    }
                    (TexelsOf::Blocks(ifmt, bytes), Some(d)) => {
                        let n = ((w + 3) / 4) * ((h + 3) / 4) * d * bytes;
                        glCompressedTexImage3D(face, level, ifmt, w, h, d, 0, n, p)
                    }
                    (TexelsOf::Texels(ifmt, fmt, ty), None) => {
                        glTexImage2D(face, level, ifmt as GLint, w, h, 0, fmt, ty, p)
                    }
                    (TexelsOf::Texels(ifmt, fmt, ty), Some(d)) => {
                        glTexImage3D(face, level, ifmt as GLint, w, h, d, 0, fmt, ty, p)
                    }
                }
            }
        }
        for &(pname, value) in &spec.ints {
            glTexParameteri(target, pname, value);
        }
        for &(pname, value) in &spec.floats {
            glTexParameterf(target, pname, value);
        }
    }
}

/// A scene this driver does not draw: the reason.
pub const NOT_DRIVEN: &str = "gl_scene: not driven here";

fn parse(args: &[String]) -> Result<Args, String> {
    let mut g = Args {
        prim: GL_TRIANGLES,
        size: (64, 64),
        depth_range: (0.0, 1.0),
        depth_func: GL_LESS,
        depth_mask: true,
        clear_color: [0.0, 0.0, 1.0, 1.0],
        ..Args::default()
    };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let v = args.get(i + 1).map(String::as_str).unwrap_or("");
        i += 2;
        match a {
            "--prim" => {
                g.prim = match v {
                    "triangles" => GL_TRIANGLES,
                    "lines" => GL_LINES,
                    "points" => GL_POINTS,
                    _ => return Err(format!("gl_scene: --prim {v}")),
                }
            }
            "--size" => {
                let (w, h) = v.split_once('x').ok_or("gl_scene: --size WxH")?;
                g.size = (w.parse().map_err(|_| "--size")?, h.parse().map_err(|_| "--size")?);
            }
            "--viewport" => {
                let x = ints(v)?;
                g.viewport = Some([x[0] as i32, x[1] as i32, x[2] as i32, x[3] as i32]);
            }
            "--depth-range" => {
                let x = floats(v)?;
                g.depth_range = (x[0], x[1]);
            }
            "--depth-stencil" => {
                g.zs = true;
                i -= 1;
            }
            "--depth-func" => g.depth_func = gl_enum(v)?,
            "--depth-mask" => g.depth_mask = v == "1",
            "--stencil" => g.stencil = Some(stencil(v)?),
            "--stencil-back" => g.stencil_back = Some(stencil(v)?),
            "--blend-func" => {
                let f = v.split(',').map(gl_enum).collect::<Result<Vec<_>, _>>()?;
                if f.len() != 2 && f.len() != 4 {
                    return Err(String::from("gl_scene: --blend-func SRC,DST[,SRC_A,DST_A]"));
                }
                g.blend = Some(f);
            }
            "--blend-equation" => {
                let e = v.split(',').map(gl_enum).collect::<Result<Vec<_>, _>>()?;
                if e.len() != 1 && e.len() != 2 {
                    return Err(String::from("gl_scene: --blend-equation MODE[,MODE_A]"));
                }
                g.blend_equation = Some(e);
            }
            "--blend-color" => {
                let x = floats(v)?;
                g.blend_color = [x[0], x[1], x[2], x[3]];
            }
            "--cull" => {
                g.cull = Some(match v {
                    "back" => GL_BACK,
                    "front" => GL_FRONT,
                    _ => return Err(format!("gl_scene: --cull {v}")),
                })
            }
            "--front-face" => g.front_face = Some(if v == "cw" { GL_CW } else { GL_CCW }),
            "--polygon-offset" => {
                let x = floats(v)?;
                g.polygon_offset = Some([x[0], x[1]]);
            }
            "--scissor" => {
                let x = ints(v)?;
                g.scissor = Some([x[0] as i32, x[1] as i32, x[2] as i32, x[3] as i32]);
            }
            "--color-mask" => {
                let x = ints(v)?;
                g.color_mask = Some([x[0] as u8, x[1] as u8, x[2] as u8, x[3] as u8]);
            }
            "--line-width" => g.line_width = Some(floats(v)?[0]),
            "--indices" => {
                let (ty, list) = v.split_once(':').ok_or("gl_scene: --indices u8|u16|u32:I,...")?;
                let size = match ty {
                    "u8" => 1,
                    "u16" => 2,
                    "u32" => 4,
                    _ => return Err(format!("gl_scene: --indices {v}")),
                };
                g.indices = Some((size, ints(list)?.into_iter().map(|x| x as u32).collect()));
            }
            "--element-buffer" => g.element_offset = Some(v.parse().map_err(|_| "gl_scene: --element-buffer OFFSET")?),
            "--no-colour" => {
                g.no_colour = true;
                i -= 1;
            }
            "--texture" => g.textures.push(texture_spec(v)?),
            "--uniform-values" => {
                g.uniform_values = true;
                i -= 1;
            }
            "--target" => match v {
                "rgb565" => g.rgb565 = true,
                "xrgb8888" => return Err(format!("{NOT_DRIVEN}: --target {v}")),
                _ => {
                    g.targets = v.split(',').map(String::from).collect();
                    let known = |n: &String| n == "none" || ES3_TARGETS.iter().any(|t| t.0 == n);
                    if g.targets[0] == "none" || !g.targets.iter().all(known) {
                        return Err(format!("gl_scene: --target {v}"));
                    }
                }
            },
            "--clear-color" => {
                let x = floats(v)?;
                g.clear_color = [x[0], x[1], x[2], x[3]];
            }
            "--second-clear-buffer" => {
                g.second_clear_buffer = Some(v.parse().map_err(|_| "gl_scene: --second-clear-buffer N")?)
            }
            "--constant-attrib" => {
                let (n, x) = v.split_once('=').ok_or("gl_scene: --constant-attrib NAME=X,Y,Z,W")?;
                let x = floats(x)?;
                g.constant = Some((n.to_string(), [x[0], x[1], x[2], x[3]]));
            }
            "--clear-only" => {
                g.clear_only = true;
                i -= 1;
            }
            "--instances" => g.instances = Some(v.parse().map_err(|_| "gl_scene: --instances N")?),
            "--divisors" => g.divisors = Some(ints(v)?.iter().map(|&d| d as u32).collect()),
            "--vertices" => g.vertices = Some(v.parse().map_err(|_| "gl_scene: --vertices N")?),
            "--first" => g.first = v.parse().map_err(|_| "gl_scene: --first F")?,
            "--occlusion" => {
                g.occlusion = true;
                i -= 1;
            }
            "--occlusion-across" => {
                g.across = true;
                i -= 1;
            }
            "--draws" => g.draws = Some(v.parse().map_err(|_| "gl_scene: --draws N")?),
            "--second-frame" => {
                g.second = true;
                i -= 1;
            }
            "--second-clear" => {
                g.second_clear = match v {
                    "colour" => GL_COLOR_BUFFER_BIT,
                    "depth" => GL_DEPTH_BUFFER_BIT,
                    "stencil" => GL_STENCIL_BUFFER_BIT,
                    _ => return Err(format!("gl_scene: --second-clear {v}")),
                }
            }
            "--second-clear-scissor" => {
                let n = ints(v)?;
                g.second_clear_scissor = Some([n[0] as i32, n[1] as i32, n[2] as i32, n[3] as i32]);
            }
            "--second-clear-mask" => {
                let n = ints(v)?;
                g.second_clear_mask = Some([n[0] as u8, n[1] as u8, n[2] as u8, n[3] as u8]);
            }
            "--interleaved" => {
                g.interleaved = true;
                i -= 1;
            }
            "--etc1" => {
                g.etc1 = true;
                i -= 1;
            }
            "--attrib-bindings" => {
                let mut b = Vec::new();
                for item in v.split(',') {
                    let (n, l) = item.split_once('=').ok_or_else(|| format!("gl_scene: --attrib-bindings: {item}"))?;
                    b.push((n.to_string(), l.parse().map_err(|_| format!("gl_scene: --attrib-bindings: {item}"))?));
                }
                g.bindings = Some(b);
            }
            "--cube-filter" => {
                let w = v.split(',').map(gl_enum).collect::<Result<Vec<_>, _>>()?;
                let &[min, mag, s, t] = &w[..] else { return Err(format!("gl_scene: --cube-filter: {v}")) };
                g.cube_filter = Some((min, mag, s, t));
            }
            "--tex2d" => {
                let w: Vec<&str> = v.split(',').collect();
                let (x, y) = w[0].split_once('x').ok_or("gl_scene: --tex2d WxH,...")?;
                g.tex2d = Some((
                    (x.parse().map_err(|_| "--tex2d")?, y.parse().map_err(|_| "--tex2d")?),
                    w[1].parse().map_err(|_| "--tex2d")?,
                    gl_enum(w[2])?,
                    gl_enum(w[3])?,
                    gl_enum(w[4])?,
                    gl_enum(w[5])?,
                ));
            }
            _ => return Err(format!("{NOT_DRIVEN}: {a}")),
        }
    }
    /* gl_ref.py's rules for the two */
    if g.element_offset.is_some_and(|o| g.indices.as_ref().is_none_or(|(size, _)| o % *size as usize != 0)) {
        return Err("gl_scene: --element-buffer needs --indices, at a multiple of the index size".into());
    }
    if g.no_colour && (!g.zs || g.rgb565 || !g.targets.is_empty()) {
        return Err("gl_scene: --no-colour needs --depth-stencil and no --target".into());
    }
    if g.bindings.is_some() && (g.interleaved || g.constant.is_some()) {
        return Err(format!("{NOT_DRIVEN}: --attrib-bindings with --interleaved or --constant-attrib"));
    }
    Ok(g)
}

/// A GLSL ES 1.00 source's uniform declarations in order, each name once
/// (gl_ref.py `uniforms`): `uniform [precision] TYPE a, b;`.
fn uniforms(texts: &[&str]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for text in texts {
        for l in text.lines() {
            let Some(rest) = l.trim().strip_prefix("uniform ") else { continue };
            let mut w =
                rest.trim_end_matches(';').split_whitespace().filter(|w| !["highp", "mediump", "lowp"].contains(w));
            let Some(ty) = w.next() else { continue };
            let names: String = w.collect::<Vec<_>>().join(" ");
            for n in names.split(',') {
                let n = n.trim().to_string();
                if !out.iter().any(|(m, _)| *m == n) {
                    out.push((n, ty.to_string()));
                }
            }
        }
    }
    out
}

/// The struct types of GLSL ES 1.00 sources written one member a line,
/// each once: (name, its members' (name, type, array length)).
type Structs = Vec<(String, Vec<(String, String, Option<usize>)>)>;

/// `a` or `a[3]`: the name and the array's length.
fn declarator(d: &str) -> (String, Option<usize>) {
    match d.trim().split_once('[') {
        Some((n, l)) => (n.trim().to_string(), l.trim_end_matches(']').trim().parse().ok()),
        None => (d.trim().to_string(), None),
    }
}

fn struct_types(texts: &[&str]) -> Structs {
    let mut out: Structs = Vec::new();
    for text in texts {
        let mut lines = text.lines().map(str::trim);
        while let Some(l) = lines.next() {
            let Some(name) = l.strip_prefix("struct ").and_then(|r| r.strip_suffix('{')) else { continue };
            let mut members = Vec::new();
            for m in lines.by_ref().take_while(|m| *m != "};") {
                let mut w =
                    m.trim_end_matches(';').split_whitespace().filter(|w| !["highp", "mediump", "lowp"].contains(w));
                let (Some(ty), d) = (w.next(), w.collect::<Vec<_>>().join(" ")) else { continue };
                members.extend(d.split(',').map(declarator).map(|(n, len)| (n, ty.to_string(), len)));
            }
            if !out.iter().any(|(n, _)| n == name.trim()) {
                out.push((name.trim().to_string(), members));
            }
        }
    }
    out
}

fn is_sampler(ty: &str) -> bool {
    ty.trim_start_matches(['i', 'u']).starts_with("sampler")
}

/// The samplers to bind, in unit order (gl_ref.py `sampler_leaves`): the
/// plain sampler uniforms and the sampler leaves of the struct uniforms,
/// element by element and depth first, each at its declaration's place.
fn sampler_leaves(texts: &[&str]) -> Vec<(String, String)> {
    fn expand(name: &str, ty: &str, len: Option<usize>, structs: &Structs, out: &mut Vec<(String, String)>) {
        let elements = match len {
            None => vec![name.to_string()],
            Some(n) => (0..n).map(|k| format!("{name}[{k}]")).collect(),
        };
        for e in elements {
            match structs.iter().find(|s| s.0 == ty) {
                Some((_, members)) => {
                    for (n, t, l) in members {
                        expand(&format!("{e}.{n}"), t, *l, structs, out);
                    }
                }
                None => out.push((e, ty.to_string())),
            }
        }
    }
    let structs = struct_types(texts);
    let mut out = Vec::new();
    for (name, ty) in uniforms(texts) {
        if structs.iter().any(|s| s.0 == ty) {
            let (n, len) = declarator(&name);
            expand(&n, &ty, len, &structs, &mut out);
        } else {
            out.push((name, ty));
        }
    }
    out.retain(|(_, ty)| is_sampler(ty));
    out
}

/// `#version 300 es` on the first line that is not blank (gl_ref.py
/// `is_es3`).
fn is_es3(text: &str) -> bool {
    text.lines().find(|l| !l.trim().is_empty()).is_some_and(|l| l.trim().starts_with("#version 300 es"))
}

/// The integer array type of each attribute, `None` for a float's (gl_ref.py
/// `attribute_integers_es3`).
fn attribute_integers(vs: &str) -> Vec<Option<GLenum>> {
    attribute_lines(vs)
        .map(|l| match l.trim_end_matches(';').split_whitespace().rev().nth(1) {
            Some("int" | "ivec2" | "ivec3" | "ivec4") => Some(GL_INT),
            Some("uint" | "uvec2" | "uvec3" | "uvec4") => Some(GL_UNSIGNED_INT),
            _ => None,
        })
        .collect()
}

/// The components of each attribute, float to vec4 (gl_ref.py
/// `attribute_sizes_es3`).
fn attribute_sizes(vs: &str) -> Result<Vec<GLint>, String> {
    let size = |l: &str| match l.trim_end_matches(';').split_whitespace().rev().nth(1) {
        Some("float") => Ok(1),
        Some("vec2") => Ok(2),
        Some("vec3") => Ok(3),
        Some("vec4") => Ok(4),
        _ => Err(format!("{NOT_DRIVEN}: --divisors with {l}")),
    };
    attribute_lines(vs).map(size).collect()
}

/// The attribute declarations of a vertex shader without their storage
/// qualifier, one a line: `attribute`, or `in` in GLSL ES 3.00.
fn attribute_lines(vs: &str) -> impl Iterator<Item = &str> {
    let q = if is_es3(vs) { "in " } else { "attribute " };
    vs.lines().filter_map(move |l| l.trim().strip_prefix(q))
}

/// The attributes of a vertex shader in declaration order.
fn attributes(vs: &str) -> Vec<String> {
    attribute_widths(vs).into_iter().map(|(n, _)| n).collect()
}

/// [`attributes`] with the locations each covers (a matN N, any other 1).
fn attribute_widths(vs: &str) -> Vec<(String, u32)> {
    attribute_lines(vs)
        .filter_map(|l| {
            let w: Vec<&str> = l.trim_end_matches(';').split_whitespace().collect();
            let width = match w.iter().rev().nth(1).copied() {
                Some("mat2") => 2,
                Some("mat3") => 3,
                Some("mat4") => 4,
                _ => 1,
            };
            w.last().map(|n| (n.to_string(), width))
        })
        .collect()
}

/// gl_ref.py's `attribute_locations`: each name's location, `bindings` as
/// given and the others in declaration order at the lowest locations no
/// bound attribute covers; without bindings 0, w0, w0 + w1, ...
fn attribute_locations(names: &[(String, u32)], bindings: Option<&[(String, u32)]>) -> Result<Vec<u32>, String> {
    let bound = bindings.unwrap_or(&[]);
    if let Some((n, _)) = bound.iter().find(|(n, _)| !names.iter().any(|(m, _)| m == n)) {
        return Err(format!("gl_scene: --attrib-bindings: not an attribute of the vertex shader: {n}"));
    }
    let width = |n: &str| names.iter().find(|(m, _)| m == n).map_or(1, |(_, w)| *w);
    let mut used: std::collections::BTreeSet<u32> =
        bound.iter().flat_map(|(n, l)| (0..width(n)).map(move |k| l + k)).collect();
    let (mut locs, mut next) = (Vec::new(), 0u32);
    for (n, w) in names {
        if let Some((_, l)) = bound.iter().find(|(m, _)| m == n) {
            locs.push(*l);
            continue;
        }
        if bindings.is_some() {
            while (0..*w).any(|k| used.contains(&(next + k))) {
                next += 1;
            }
        }
        locs.push(next);
        used.extend((0..*w).map(|k| next + k));
        next += w;
    }
    Ok(locs)
}

fn info_log(get: unsafe extern "C" fn(GLuint, GLsizei, *mut GLsizei, *mut GLchar), o: GLuint) -> String {
    let mut buf = [0u8; 1024];
    let mut n: GLsizei = 0;
    // SAFETY: a buffer of the size passed.
    unsafe { get(o, buf.len() as GLsizei, &mut n, buf.as_mut_ptr().cast()) };
    String::from_utf8_lossy(&buf[..n.max(0) as usize]).into_owned()
}

fn shader(ty: GLenum, src: &str) -> Result<GLuint, String> {
    let text = CString::new(src).map_err(|e| e.to_string())?;
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok != 1 {
            return Err(format!("compile: {}", info_log(glGetShaderInfoLog, s)));
        }
        Ok(s)
    }
}

fn gl_error(at: &str) -> Result<(), String> {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    if e != GL_NO_ERROR {
        return Err(format!("{at}: GL error {e:#x}"));
    }
    Ok(())
}

/// The previous scene's surface and context.
static CURRENT: std::sync::Mutex<Option<(usize, usize)>> = std::sync::Mutex::new(None);

/// EGL up, and a fresh context of ES `version` on a 64x64 pbuffer current: each
/// scene starts from GL's initial state, as each gl_ref.py run does. The
/// previous scene's context and surface are destroyed first (an OSAL that
/// keeps freed memory, as the host test's mock, keeps their frames).
fn egl(version: EGLint) -> Result<(), String> {
    // SAFETY: plain EGL calls on this thread.
    unsafe {
        let dpy = eglGetDisplay(core::ptr::null_mut());
        if eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()) == 0 {
            return Err("eglInitialize failed (the OSAL or the backend did not come up)".into());
        }
        let mut cur = CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((surf, ctx)) = cur.take() {
            let none = core::ptr::null_mut();
            eglMakeCurrent(dpy, none, none, none);
            eglDestroyContext(dpy, ctx as EGLContext);
            eglDestroySurface(dpy, surf as EGLSurface);
        }
        let cfg_attrs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let mut cfg: EGLConfig = core::ptr::null_mut();
        let mut n = 0;
        if eglChooseConfig(dpy, cfg_attrs.as_ptr(), &mut cfg, 1, &mut n) == 0 || n < 1 {
            return Err("eglChooseConfig: no pbuffer ES 2 config".into());
        }
        let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
        let ctx =
            eglCreateContext(dpy, cfg, core::ptr::null_mut(), [EGL_CONTEXT_CLIENT_VERSION, version, EGL_NONE].as_ptr());
        if surf.is_null() || ctx.is_null() || eglMakeCurrent(dpy, surf, surf, ctx) == 0 {
            return Err("pbuffer, context or eglMakeCurrent failed".into());
        }
        *cur = Some((surf as usize, ctx as usize));
    }
    Ok(())
}

/// The value gl_ref.py's `--uniform-values` gives component `c` of
/// uniform `k`.
fn uniform_value(k: usize, c: usize) -> f32 {
    (16 * (k + 1) + c) as f32
}

/// Draw `scene` (its shaders relative to `dir`) on the installed OSAL.
pub fn run(dir: &Path, scene: &Scene) -> Result<SceneRun, String> {
    let g = parse(&scene.args)?;
    let read = |p: &str| std::fs::read_to_string(dir.join(p)).map_err(|e| format!("{p}: {e}"));
    let (vs_text, fs_text) = (read(&scene.vs)?, read(&scene.fs)?);
    let es3 = is_es3(&vs_text) || is_es3(&fs_text);
    egl(if es3 || !g.targets.is_empty() { 3 } else { 2 })?;
    let lost0 = yakogl::backend::yakogl_gpu_work_lost();
    let refused0 = yakogl::backend::yakogl_draws_refused();
    let (w, h) = g.size;
    let vertices = g.vertices.unwrap_or(6);
    let held = (g.first + vertices).max(6) as usize;
    let zeros = vec![0f32; held * 16];
    // SAFETY: plain GL calls on this thread, in order; every client array
    // lives until the flush that builds the frame reading it.
    unsafe {
        let mut fbo = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        if g.no_colour {
            /* the depth/stencil renderbuffer below alone */
        } else if g.rgb565 {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB565, w, h);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        } else if !g.targets.is_empty() {
            for (i, name) in g.targets.iter().enumerate() {
                let Some(&(_, ifmt, fmt, ty)) = ES3_TARGETS.iter().find(|t| t.0 == name) else { continue };
                let mut tex = 0;
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, w, h, 0, fmt, ty, core::ptr::null());
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as GLenum, GL_TEXTURE_2D, tex, 0);
            }
            if g.targets.len() > 1 {
                let bufs: Vec<GLenum> = (g.targets.iter().enumerate())
                    .map(|(i, n)| if n == "none" { GL_NONE } else { GL_COLOR_ATTACHMENT0 + i as GLenum })
                    .collect();
                glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
            }
            gl_error("targets")?;
        } else {
            let mut tex = 0;
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        }
        if g.zs {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8_OES, w, h);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
        let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        if status != GL_FRAMEBUFFER_COMPLETE {
            return Err(format!("FBO status {status:#x}"));
        }
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, &vs_text)?);
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs_text)?);
        let names = attributes(&vs_text);
        let widths = attribute_widths(&vs_text);
        let integers = attribute_integers(&vs_text);
        let locs = match &g.bindings {
            /* the declaration order, one location a name (as before) */
            None => (0..names.len() as u32).collect(),
            Some(b) => attribute_locations(&widths, Some(b))?,
        };
        for (n, l) in names.iter().zip(&locs) {
            let c = CString::new(n.as_str()).map_err(|e| e.to_string())?;
            glBindAttribLocation(p, *l, c.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            return Err(format!("link: {}", info_log(glGetProgramInfoLog, p)));
        }
        glUseProgram(p);
        let decls = uniforms(&[&vs_text, &fs_text]);
        let loc = |n: &str| -> Result<GLint, String> {
            let c = CString::new(n).map_err(|e| e.to_string())?;
            Ok(glGetUniformLocation(p, c.as_ptr()))
        };
        /* the samplers, a texture each at its own unit */
        let mut unit = 0;
        for (name, ty) in &sampler_leaves(&[&vs_text, &fs_text]) {
            let mut t = 0;
            glActiveTexture(GL_TEXTURE0 + unit);
            glGenTextures(1, &mut t);
            if let Some(spec) = g.textures.get(unit as usize) {
                give_texture(t, spec);
                glUniform1i(loc(name)?, unit as GLint);
                unit += 1;
                continue;
            }
            let red = |n: i32| -> Vec<u8> { (0..n).flat_map(|_| [255u8, 0, 0, 255]).collect() };
            /* a level of ETC1 blocks (8 bytes a 4x4 block), glCompressedTexImage2D */
            let etc1 = |target: GLenum, level: i32, w: i32, h: i32| {
                let n = 8 * ((w + 3) / 4) * ((h + 3) / 4);
                let blocks: Vec<u8> = (0..n).map(|k| k as u8).collect();
                glCompressedTexImage2D(target, level, GL_ETC1_RGB8_OES, w, h, 0, n, blocks.as_ptr().cast());
            };
            let (target, min, mag, wrap) = if ty == "samplerCube" {
                glBindTexture(GL_TEXTURE_CUBE_MAP, t);
                for level in 0..5 {
                    let n = 16 >> level;
                    let texels = red(n * n);
                    for face in 0..6 {
                        if g.etc1 {
                            etc1(GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, level, n, n);
                            continue;
                        }
                        glTexImage2D(
                            GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                            level,
                            GL_RGBA as GLint,
                            n,
                            n,
                            0,
                            GL_RGBA,
                            GL_UNSIGNED_BYTE,
                            texels.as_ptr().cast(),
                        );
                    }
                }
                let (min, mag, s, t) = g.cube_filter.unwrap_or((
                    GL_NEAREST_MIPMAP_NEAREST,
                    GL_NEAREST,
                    GL_CLAMP_TO_EDGE,
                    GL_CLAMP_TO_EDGE,
                ));
                (GL_TEXTURE_CUBE_MAP, min, mag, (s, t))
            } else if let Some(((tw, th), levels, min, mag, ws, wt)) = g.tex2d {
                glBindTexture(GL_TEXTURE_2D, t);
                for level in 0..levels as i32 {
                    let (lw, lh) = ((tw >> level).max(1), (th >> level).max(1));
                    if g.etc1 {
                        etc1(GL_TEXTURE_2D, level, lw, lh);
                        continue;
                    }
                    let texels = red(lw * lh);
                    glTexImage2D(
                        GL_TEXTURE_2D,
                        level,
                        GL_RGBA as GLint,
                        lw,
                        lh,
                        0,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        texels.as_ptr().cast(),
                    );
                }
                (GL_TEXTURE_2D, min, mag, (ws, wt))
            } else {
                glBindTexture(GL_TEXTURE_2D, t);
                let texels = red(4);
                if g.etc1 {
                    etc1(GL_TEXTURE_2D, 0, 2, 2);
                } else {
                    glTexImage2D(
                        GL_TEXTURE_2D,
                        0,
                        GL_RGBA as GLint,
                        2,
                        2,
                        0,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        texels.as_ptr().cast(),
                    );
                }
                (GL_TEXTURE_2D, GL_NEAREST, GL_NEAREST, (GL_CLAMP_TO_EDGE, GL_CLAMP_TO_EDGE))
            };
            for (pname, value) in [
                (GL_TEXTURE_MIN_FILTER, min),
                (GL_TEXTURE_MAG_FILTER, mag),
                (GL_TEXTURE_WRAP_S, wrap.0),
                (GL_TEXTURE_WRAP_T, wrap.1),
            ] {
                glTexParameteri(target, pname, value as GLint);
            }
            glUniform1i(loc(name)?, unit as GLint);
            unit += 1;
        }
        glActiveTexture(GL_TEXTURE0);
        gl_error("textures")?;
        if g.uniform_values {
            for (k, (name, ty)) in decls.iter().enumerate() {
                let l = loc(name)?;
                let f = |n: usize| -> Vec<f32> { (0..n).map(|c| uniform_value(k, c)).collect() };
                let i = |n: usize| -> Vec<GLint> { (0..n).map(|c| uniform_value(k, c) as GLint).collect() };
                let b = |n: usize| -> Vec<GLint> { (0..n).map(|c| 1 - (c % 2) as GLint).collect() };
                match ty.as_str() {
                    _ if is_sampler(ty) => {}
                    "float" => glUniform1fv(l, 1, f(1).as_ptr()),
                    "vec2" => glUniform2fv(l, 1, f(2).as_ptr()),
                    "vec3" => glUniform3fv(l, 1, f(3).as_ptr()),
                    "vec4" => glUniform4fv(l, 1, f(4).as_ptr()),
                    "mat2" => glUniformMatrix2fv(l, 1, 0, f(4).as_ptr()),
                    "mat3" => glUniformMatrix3fv(l, 1, 0, f(9).as_ptr()),
                    "mat4" => glUniformMatrix4fv(l, 1, 0, f(16).as_ptr()),
                    "int" => glUniform1iv(l, 1, i(1).as_ptr()),
                    "ivec2" => glUniform2iv(l, 1, i(2).as_ptr()),
                    "ivec3" => glUniform3iv(l, 1, i(3).as_ptr()),
                    "ivec4" => glUniform4iv(l, 1, i(4).as_ptr()),
                    "bool" => glUniform1iv(l, 1, b(1).as_ptr()),
                    "bvec2" => glUniform2iv(l, 1, b(2).as_ptr()),
                    "bvec3" => glUniform3iv(l, 1, b(3).as_ptr()),
                    "bvec4" => glUniform4iv(l, 1, b(4).as_ptr()),
                    _ => return Err(format!("{NOT_DRIVEN}: --uniform-values of a {ty}")),
                }
            }
            gl_error("uniforms")?;
        }
        /* the indices in an element buffer, 0xff before them */
        if let (Some(off), Some((size, idx))) = (g.element_offset, &g.indices) {
            let mut data = vec![0xffu8; off];
            for &x in idx {
                data.extend_from_slice(&x.to_ne_bytes()[..*size as usize]);
            }
            let mut ebo = 0;
            glGenBuffers(1, &mut ebo);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
            glBufferData(GL_ELEMENT_ARRAY_BUFFER, data.len() as GLsizeiptr, data.as_ptr().cast(), GL_STATIC_DRAW);
            gl_error("element buffer")?;
        }
        /* the attributes: `held` zero vec4s each, or one zeroed buffer */
        let vbo_bytes = vec![0u8; held * 16 * names.len().max(1)];
        if g.interleaved {
            let stride = 16 * names.len() as GLsizei;
            let mut vbo = 0;
            glGenBuffers(1, &mut vbo);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(
                GL_ARRAY_BUFFER,
                (held as GLsizei * stride) as GLsizeiptr,
                vbo_bytes.as_ptr().cast(),
                GL_STATIC_DRAW,
            );
            for k in 0..names.len() {
                glVertexAttribPointer(k as GLuint, 4, GL_FLOAT, 0, stride, (16 * k) as *const core::ffi::c_void);
                glEnableVertexAttribArray(k as GLuint);
            }
            glBindBuffer(GL_ARRAY_BUFFER, 0);
        } else if let Some(divisors) = &g.divisors {
            /* gl_ref.py `instance_layout`: a buffer of the vertices' floats
             * and one of the instances' */
            let sizes = attribute_sizes(&vs_text)?;
            if sizes.len() != divisors.len() {
                return Err("gl_scene: --divisors: one an attribute".into());
            }
            let mut stride = [0usize; 2];
            let places: Vec<(usize, usize)> = sizes
                .iter()
                .zip(divisors)
                .map(|(&n, &d)| {
                    let b = usize::from(d != 0);
                    stride[b] += 4 * n as usize;
                    (b, stride[b] - 4 * n as usize)
                })
                .collect();
            let least = divisors.iter().filter(|&&d| d != 0).min();
            let records = least.map_or(0, |&d| (g.instances.unwrap_or(1) as u32).div_ceil(d) as usize);
            let mut vbos = [0; 2];
            glGenBuffers(2, vbos.as_mut_ptr());
            for (b, bytes) in [held * stride[0], records * stride[1]].into_iter().enumerate() {
                if bytes != 0 {
                    let data = vec![0u8; bytes];
                    glBindBuffer(GL_ARRAY_BUFFER, vbos[b]);
                    glBufferData(GL_ARRAY_BUFFER, bytes as GLsizeiptr, data.as_ptr().cast(), GL_STATIC_DRAW);
                }
            }
            for (k, ((&n, &d), (b, off))) in sizes.iter().zip(divisors).zip(places).enumerate() {
                let (k, at) = (k as GLuint, core::ptr::without_provenance(off));
                glBindBuffer(GL_ARRAY_BUFFER, vbos[b]);
                glVertexAttribPointer(k, n, GL_FLOAT, 0, stride[b] as GLsizei, at);
                glEnableVertexAttribArray(k);
                glVertexAttribDivisor(k, d);
            }
            glBindBuffer(GL_ARRAY_BUFFER, 0);
        } else if g.bindings.is_some() {
            /* gl_ref.py: every location up to the highest bound one gets
             * a vec4 array of zeros, enabled */
            let nloc = locs.iter().zip(&widths).map(|(l, (_, w))| l + w).max().unwrap_or(0);
            for k in 0..nloc {
                glVertexAttribPointer(k, 4, GL_FLOAT, 0, 0, zeros.as_ptr().cast());
                glEnableVertexAttribArray(k);
            }
        } else {
            for (k, n) in names.iter().enumerate() {
                match &g.constant {
                    Some((c, v)) if c == n => glVertexAttrib4f(k as GLuint, v[0], v[1], v[2], v[3]),
                    _ => {
                        match integers.get(k).copied().flatten() {
                            Some(t) => glVertexAttribIPointer(k as GLuint, 4, t, 0, zeros.as_ptr().cast()),
                            None => glVertexAttribPointer(k as GLuint, 4, GL_FLOAT, 0, 0, zeros.as_ptr().cast()),
                        }
                        glEnableVertexAttribArray(k as GLuint);
                    }
                }
            }
        }
        gl_error("attributes")?;
        let [vx, vy, vw, vh] = g.viewport.unwrap_or([0, 0, w, h]);
        glViewport(vx, vy, vw, vh);
        glDepthRangef(g.depth_range.0, g.depth_range.1);
        let c = g.clear_color;
        glClearColor(c[0], c[1], c[2], c[3]);
        if g.zs {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, 1, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        }
        let zs_bits = if g.zs { GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT } else { 0 };
        clear(&g.targets, GL_COLOR_BUFFER_BIT | zs_bits);
        if g.zs {
            glDepthFunc(g.depth_func);
            glDepthMask(u8::from(g.depth_mask));
            for (faces, st) in [(GL_FRONT_AND_BACK, g.stencil), (GL_BACK, g.stencil_back)] {
                if let Some((func, r, vmask, sfail, zfail, zpass, wmask)) = st {
                    glStencilFuncSeparate(faces, func, r, vmask);
                    glStencilOpSeparate(faces, sfail, zfail, zpass);
                    glStencilMaskSeparate(faces, wmask);
                }
            }
        }
        if let Some(f) = &g.blend {
            glEnable(GL_BLEND);
            let c = g.blend_color;
            glBlendColor(c[0], c[1], c[2], c[3]);
            if let [s, d, sa, da] = f[..] {
                glBlendFuncSeparate(s, d, sa, da);
            } else {
                glBlendFunc(f[0], f[1]);
            }
            match g.blend_equation.as_deref() {
                Some(&[m, ma]) => glBlendEquationSeparate(m, ma),
                Some(&[m]) => glBlendEquation(m),
                _ => {}
            }
        }
        if let Some(c) = g.cull {
            glEnable(GL_CULL_FACE);
            glCullFace(c);
        }
        if let Some(f) = g.front_face {
            glFrontFace(f);
        }
        if let Some([factor, units]) = g.polygon_offset {
            glEnable(GL_POLYGON_OFFSET_FILL);
            glPolygonOffset(factor, units);
        }
        if let Some([x, y, sw, sh]) = g.scissor {
            glEnable(GL_SCISSOR_TEST);
            glScissor(x, y, sw, sh);
        }
        if let Some(m) = g.color_mask {
            glColorMask(m[0], m[1], m[2], m[3]);
        }
        if let Some(lw) = g.line_width {
            glLineWidth(lw);
        }
        gl_error("state")?;
        let ty = |size: u32| match size {
            1 => GL_UNSIGNED_BYTE,
            4 => GL_UNSIGNED_INT,
            _ => GL_UNSIGNED_SHORT,
        };
        let elements = |n: usize, ty: GLenum, at: *const core::ffi::c_void| match g.instances {
            Some(i) => glDrawElementsInstanced(g.prim, n as GLsizei, ty, at, i),
            None => glDrawElements(g.prim, n as GLsizei, ty, at),
        };
        let mut query = 0;
        if g.occlusion || g.across {
            glGenQueries(1, &mut query);
        }
        let draw = || {
            if g.occlusion {
                glBeginQuery(GL_ANY_SAMPLES_PASSED, query);
            }
            match (&g.indices, g.element_offset) {
                (Some((size, idx)), Some(off)) => {
                    elements(idx.len(), ty(*size), core::ptr::without_provenance(off));
                }
                (Some((4, idx)), None) => elements(idx.len(), GL_UNSIGNED_INT, idx.as_ptr().cast()),
                (Some((1, idx)), None) => {
                    let idx8: Vec<u8> = idx.iter().map(|&x| x as u8).collect();
                    elements(idx8.len(), GL_UNSIGNED_BYTE, idx8.as_ptr().cast());
                }
                (Some((_, idx)), None) => {
                    let idx16: Vec<u16> = idx.iter().map(|&x| x as u16).collect();
                    elements(idx16.len(), GL_UNSIGNED_SHORT, idx16.as_ptr().cast());
                }
                (None, _) if g.instances.is_some() || g.divisors.is_some() => {
                    glDrawArraysInstanced(g.prim, g.first, vertices, g.instances.unwrap_or(1));
                }
                (None, _) => glDrawArrays(g.prim, g.first, vertices),
            }
            if g.occlusion {
                glEndQuery(GL_ANY_SAMPLES_PASSED);
            }
        };
        if g.across {
            glBeginQuery(GL_ANY_SAMPLES_PASSED, query);
        }
        if !g.clear_only {
            for _ in 0..g.draws.unwrap_or(1) {
                draw();
            }
        }
        glFlush();
        if g.second {
            if g.second_clear != 0 {
                if let Some([x, y, sw, sh]) = g.second_clear_scissor {
                    glEnable(GL_SCISSOR_TEST);
                    glScissor(x, y, sw, sh);
                }
                if let Some(m) = g.second_clear_mask {
                    glColorMask(m[0], m[1], m[2], m[3]);
                }
                clear(&g.targets, g.second_clear);
                /* the draw's own scissor and colour mask again */
                if g.second_clear_scissor.is_some() {
                    match g.scissor {
                        Some([x, y, sw, sh]) => glScissor(x, y, sw, sh),
                        None => glDisable(GL_SCISSOR_TEST),
                    }
                }
                if g.second_clear_mask.is_some() {
                    let m = g.color_mask.unwrap_or([1; 4]);
                    glColorMask(m[0], m[1], m[2], m[3]);
                }
                gl_error("second clear")?;
            }
            if let Some(i) = g.second_clear_buffer {
                clear_buffer(&g.targets, i);
                gl_error("second clear")?;
            }
            draw();
            if g.across {
                glEndQuery(GL_ANY_SAMPLES_PASSED);
            }
            glFlush();
        }
    }
    // SAFETY: a plain GL call.
    let error = unsafe { glGetError() };
    let refused = yakogl::backend::yakogl_draws_refused().wrapping_sub(refused0);
    Ok(SceneRun {
        error,
        lost: yakogl::backend::yakogl_gpu_work_lost() - lost0,
        refused,
        refusal: if refused != 0 { yakogl::mali::backend::latest_refusal() } else { None },
    })
}
