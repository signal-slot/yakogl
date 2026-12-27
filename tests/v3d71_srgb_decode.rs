// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL_TEXTURE_SRGB_DECODE_EXT through the V3D 7.1 table: the texture
//! record's transfer function follows the GL core's `srgb_decode` of the
//! bound texture (src/v3d/table71tex.rs `bound_srgb_decode`, which reads
//! `gl::texture::srgb_decode_for_unit`: the bound sampler's value first).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_srgb_decode
//! ```
//!
//! Mesa's rule: the 7.1 transfer function is `util_format_is_srgb` of the
//! sampler view's format (`TRANSFER_FUNC_SRGB : TRANSFER_FUNC_NONE` at
//! `V3D_VERSION >= 71`, v3dx_state.c:1023-1029), and SKIP_DECODE makes that
//! format linear first (src/mesa/state_tracker/st_sampler_view.c:359-361,
//! `util_format_linear`). Both files are Mesa 26.2.1's, which third_party/
//! vendors only in part (v3dx_format_table.c); the lines are the ones
//! src/v3d/format71.rs `record_bits71` cites, the per-revision rule the
//! bind goes through (texglue71 -> texture71 -> record_bits71), re-read in
//! a full Mesa 26.2.1 tree. The expected words come from the reference README
//! (tools/v3d/pi5/README.md, the record table): `gl_texfmt` job 1 is the
//! `GL_SRGB8_ALPHA8` record (transfer func 1 in bits 2..4 of word 0) and
//! `gl_tex2d` job 1 the RGBA8 one; the texture type is RGBA8 for both
//! (v3dx_format_table.c:67), so SKIP_DECODE on the sRGB texture must give
//! the RGBA8 record's flag bits and its words 1 and 2. Checked: DECODE (the
//! default) and SKIP_DECODE on the texture, a bound sampler's value over
//! the texture's, SKIP_DECODE on an RGBA8 texture (no change), and the
//! default when the extension is not exposed.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
// sRGB texture formats and the sampler object are ES 3.0 core: out of an ES 2.0 (report-es2) build.
#![cfg(not(feature = "report-es2"))]

mod v3d71_table_rig;

use std::ffi::c_void;
use std::sync::atomic::Ordering;

use v3d71_table_rig::{kicks, live_allocs, log_lines, logs_with, rig, Rig};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const W: GLsizei = 64;

fn hex(s: &str) -> u32 {
    let s = s.trim().trim_start_matches("0x");
    u32::from_str_radix(s, 16).unwrap_or_else(|_| panic!("not a hex word: {s}"))
}

/// The texture record words of `shape` job `job` in the README's record table.
fn readme_texture(shape: &str, job: u32) -> [u32; 6] {
    let text = std::fs::read_to_string(format!("{ROOT}/tools/v3d/pi5/README.md")).unwrap();
    let head = format!("| `{shape}` {job} |");
    let row = text.lines().find(|l| l.starts_with(&head)).unwrap_or_else(|| panic!("no README row {head}"));
    let cells: Vec<&str> = row.split('|').map(str::trim).collect();
    let w: Vec<u32> = cells[2].trim_matches('`').split_whitespace().map(hex).collect();
    w.try_into().unwrap_or_else(|_| panic!("{shape} {job}: not six words"))
}

fn words_of(b: &[u8]) -> [u32; 6] {
    core::array::from_fn(|i| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
}

const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                  void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";

/// A GL context on the 7.1 table, with the extension exposed or not;
/// the knob is put back on drop.
struct Gl {
    ctx: *mut GlContext,
    recs: u32,
    _rig: Rig,
}

impl Gl {
    fn new(exposed: bool) -> Gl {
        let rig = rig();
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        let allocs = live_allocs();
        assert_eq!(allocs.len(), 5, "the job arenas");
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        SRGB_DECODE_FORCED.store(exposed, Ordering::Relaxed);
        Gl { ctx, recs: allocs[4].0, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        SRGB_DECODE_FORCED.store(false, Ordering::Relaxed);
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

unsafe fn program() {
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
    glAttachShader(prog, compile(GL_VERTEX_SHADER, VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, FS));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
    glUniform1i(glGetUniformLocation(prog, c"u_a".as_ptr()), 0);
}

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

/// A 64x64 NEAREST texture of `internal` on unit 0.
unsafe fn tex(internal: GLenum) -> GLuint {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    let px: Vec<u8> = (0..W * W).flat_map(|i| [(i & 0xff) as u8, (i >> 8) as u8, 7, 0x80]).collect();
    glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, W, W, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    t
}

/// Draw the bound texture once; the words of the job's texture record.
fn draw_record(g: &Gl) -> [u32; 6] {
    let n = kicks().len();
    // SAFETY: the context is current.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
    }
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", logs_with(REFUSAL_PREFIX));
    let ks = kicks();
    assert_eq!(ks.len(), n + 1);
    words_of(ks[n].at(g.recs, 24))
}

fn transfer_func(w0: u32) -> u32 {
    (w0 >> 2) & 3
}

/// The record of a sRGB texture draw against Mesa's two references.
fn assert_srgb(w: [u32; 6]) {
    let m = readme_texture("gl_texfmt", 1);
    assert_eq!(transfer_func(w[0]), 1, "transfer func SRGB");
    assert_eq!(w[0] & 0x3f, m[0] & 0x3f, "flag bits as gl_texfmt job 1");
    assert_eq!(w[1..3], m[1..3]);
}

fn assert_linear(w: [u32; 6]) {
    let m = readme_texture("gl_tex2d", 1);
    assert_eq!(transfer_func(w[0]), 0, "transfer func NONE");
    assert_eq!(w[0] & 0x3f, m[0] & 0x3f, "flag bits as gl_tex2d job 1");
    assert_eq!(w[1..3], m[1..3]);
}

fn set_tex_decode(v: GLenum) {
    // SAFETY: a plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_SRGB_DECODE_EXT, v as GLint) };
}

#[test]
fn references_differ_only_in_the_transfer_function() {
    let (s, l) = (readme_texture("gl_texfmt", 1), readme_texture("gl_tex2d", 1));
    assert_eq!(transfer_func(s[0]), 1);
    assert_eq!(transfer_func(l[0]), 0);
    assert_eq!(s[0] & 0x3f & !0xc, l[0] & 0x3f & !0xc);
    assert_eq!(s[1..3], l[1..3]);
}

#[test]
fn decode_is_the_default_and_gives_the_srgb_record() {
    let g = Gl::new(true);
    // SAFETY: the context is current.
    unsafe {
        program();
        quad();
        tex(GL_SRGB8_ALPHA8);
    }
    assert_srgb(draw_record(&g));
}

#[test]
fn skip_decode_gives_the_linear_record() {
    let g = Gl::new(true);
    // SAFETY: the context is current.
    unsafe {
        program();
        quad();
        tex(GL_SRGB8_ALPHA8);
    }
    set_tex_decode(GL_SKIP_DECODE_EXT);
    assert_linear(draw_record(&g));
    /* and back */
    set_tex_decode(GL_DECODE_EXT);
    assert_srgb(draw_record(&g));
}

#[test]
fn a_bound_sampler_overrides_the_texture() {
    let g = Gl::new(true);
    let mut s: GLuint = 0;
    // SAFETY: the context is current.
    unsafe {
        program();
        quad();
        tex(GL_SRGB8_ALPHA8);
        glGenSamplers(1, &mut s);
        /* the sampler's own filters: its default min filter is a mipmap one,
         * which would make this one-level texture incomplete */
        glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glSamplerParameteri(s, GL_TEXTURE_SRGB_DECODE_EXT, GL_SKIP_DECODE_EXT as GLint);
        glBindSampler(0, s);
    }
    assert_linear(draw_record(&g));
    /* a DECODE sampler over a SKIP texture */
    set_tex_decode(GL_SKIP_DECODE_EXT);
    // SAFETY: plain GL calls.
    unsafe { glSamplerParameteri(s, GL_TEXTURE_SRGB_DECODE_EXT, GL_DECODE_EXT as GLint) };
    assert_srgb(draw_record(&g));
    /* unbound: the texture's SKIP again */
    // SAFETY: a plain GL call.
    unsafe { glBindSampler(0, 0) };
    assert_linear(draw_record(&g));
}

#[test]
fn skip_decode_leaves_an_rgba8_texture_alone() {
    let g = Gl::new(true);
    // SAFETY: the context is current.
    unsafe {
        program();
        quad();
        tex(GL_RGBA8);
    }
    assert_linear(draw_record(&g));
    set_tex_decode(GL_SKIP_DECODE_EXT);
    assert_linear(draw_record(&g));
}

#[test]
fn without_the_extension_the_value_is_decode() {
    let g = Gl::new(false);
    // SAFETY: the context is current.
    unsafe {
        program();
        quad();
        tex(GL_SRGB8_ALPHA8);
    }
    /* the parameter is not accepted: the draw stays sRGB */
    assert_srgb(draw_record(&g));
    let _ = table71::texture_copies();
}
