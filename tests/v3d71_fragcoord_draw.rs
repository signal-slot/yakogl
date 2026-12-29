// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A V3D 7.1 draw gets its framebuffer y transform (the fragcoord-y family
//! of tools/cts/pi5-gles2-families/fragcoord-y.txt): the draw-time uniform
//! fills of src/v3d/fill71.rs, backend71.rs and backend71tex.rs fill the
//! `FB_WPOS_Y_*` / `FB_PNTC_Y_*` words (contents 0x10000..0x10003) with the
//! draw's `Wpos` (`uniform71::word_y`), and fill71 gives the job state the
//! same `wpos`, which v3d_job71.c's `v3d_wpos_uniform` fills the streams
//! from. Before, they called `uniform71::word` (no transform) and every
//! such draw was refused with "the draw gives no framebuffer y transform".
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2 --test v3d71_fragcoord_draw
//! ```
//!
//! `report-es2`: the dEQP-GLES2 images' build (tools/cts/deqp-tree-images.sh),
//! the one in which the GL core keys an ES 2.0 cube (`crate::REPORT_ES2`
//! in src/shaderc/online/backend.rs's sampler sense).
//!
//! Through the GL core with `yakogl_backend_v3d71` (the rig of
//! tests/v3d71_table_rig, which builds the job with the C builder):
//!
//! * a gl_FragCoord shader drawn to the window gives the fragment stream
//!   `uniform71::fill_y` predicts for `Wpos::gl(true, height)` (-1.0, the
//!   height), and drawn to a framebuffer object the one for
//!   `Wpos::gl(false, height)` (1.0, 0.0); the other one is not in the job;
//! * a fragment shader that samples a cube map with LINEAR filters, and
//!   reads no gl_FragCoord, is no longer refused. Its stream carries
//!   0x10000 legitimately: ES 2.0 cube filtering is per face, the GL core
//!   keys such a binding `LodKey::cube_noseam` (src/gl/draw.rs,
//!   `cube_filters_see_seams`), the 7.1 compiler then computes the level
//!   from FDX/FDY of the direction (src/shaderc/online/v3d/prepare.rs,
//!   `cube_lod`), and its FDY scales the operand by `FB_WPOS_Y_SCALE`
//!   (select.rs, Mesa's lower_ddy in nir_lower_wpos_ytransform). The test
//!   pins that the compiler emits that word for this shader.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online", feature = "report-es2"))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{kicks, log_lines, logs_with, rig, Rig};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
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
use yakogl::v3d::uniform71::{self, Word, Wpos};

/// The window: a height no other word of the job is likely to carry.
const WIN_W: u32 = 64;
const WIN_H: u32 = 40;
/// The framebuffer object's colour texture.
const FBO_W: u32 = 32;
const FBO_H: u32 = 24;

const VS: &str = "attribute vec4 a_pos;\nattribute vec3 a_dir;\nvarying vec3 v_dir;\n\
                  void main() { gl_Position = a_pos; v_dir = a_dir; }\n";
/// gl_FragCoord with no GL uniform: its stream is constants and y words.
const FS_FRAGCOORD: &str = "precision mediump float;\nvarying vec3 v_dir;\n\
                            void main() { gl_FragColor = vec4(gl_FragCoord.x * 0.015625, gl_FragCoord.y * 0.03125, \
                            gl_FragCoord.z, 1.0); }\n";
/// dEQP's cube look-up (TextureRenderer's ES 2.0 cube fragment shader).
const FS_CUBE: &str = "precision mediump float;\nuniform samplerCube u_sampler;\nvarying vec3 v_dir;\n\
                       void main() { gl_FragColor = textureCube(u_sampler, v_dir); }\n";

fn nul(s: &str) -> String {
    format!("{s}\0")
}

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

/// Link `vs` and `fs` and use the program; a sampler named `u_sampler` is
/// bound to unit 0.
unsafe fn program(vs: &str, fs: &str) {
    let compile = |ty: GLenum, src: &str| {
        let src = nul(src);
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
    glBindAttribLocation(prog, 1, c"a_dir".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
    let loc = glGetUniformLocation(prog, c"u_sampler".as_ptr());
    if loc >= 0 {
        glUniform1i(loc, 0);
    }
}

/// A full-target quad: position and a direction towards +X.
unsafe fn quad() {
    let v: [[f32; 7]; 6] = [
        [-1.0, -1.0, 0.0, 1.0, 1.0, -0.5, -0.5],
        [1.0, -1.0, 0.0, 1.0, 1.0, -0.5, 0.5],
        [1.0, 1.0, 0.0, 1.0, 1.0, 0.5, 0.5],
        [-1.0, -1.0, 0.0, 1.0, 1.0, -0.5, -0.5],
        [1.0, 1.0, 0.0, 1.0, 1.0, 0.5, 0.5],
        [-1.0, 1.0, 0.0, 1.0, 1.0, 0.5, -0.5],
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
    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 28, core::ptr::null());
    glVertexAttribPointer(1, 3, GL_FLOAT, 0, 28, 16usize as *const c_void);
    glEnableVertexAttribArray(0);
    glEnableVertexAttribArray(1);
}

/// A complete 8x8 RGBA8 cube map on unit 0 with LINEAR filters (the
/// filters ES 2.0 filters per face: `LodKey::cube_noseam`).
unsafe fn cube_texture() {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_CUBE_MAP, t);
    for face in 0..6u32 {
        let px: Vec<u8> = (0..64u32).flat_map(|i| [(i * 4) as u8, (face * 40) as u8, 7, 0xff]).collect();
        glTexImage2D(
            GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
            0,
            GL_RGBA as GLint,
            8,
            8,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        );
    }
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
}

/// A framebuffer object with an `FBO_W` x `FBO_H` RGBA8 colour texture,
/// bound, its viewport set.
unsafe fn fbo() {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    glTexImage2D(
        GL_TEXTURE_2D,
        0,
        GL_RGBA as GLint,
        FBO_W as GLsizei,
        FBO_H as GLsizei,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        core::ptr::null(),
    );
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    let mut f: GLuint = 0;
    glGenFramebuffers(1, &mut f);
    glBindFramebuffer(GL_FRAMEBUFFER, f);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    glViewport(0, 0, FBO_W as GLsizei, FBO_H as GLsizei);
}

/// The fragment list of `vs` + `fs` as the 7.1 link gives it.
fn fs_list(vs: &str, fs: &str, fs_key: LodKey) -> Vec<Word> {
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
        unsafe { core::slice::from_raw_parts(u, n as usize) }
            .iter()
            .map(|u| Word { contents: u.contents, data: u.data })
            .collect()
    })
    .expect("scratch");
    yakogl::shaderc::set_compile_lod_key(old);
    l
}

/// The stream `fill_y` writes for `list` (no GL uniform, no viewport word)
/// with `wpos` on an `h`-row framebuffer.
fn stream(list: &[Word], wpos: Wpos, h: u32) -> Vec<u32> {
    let mut out = vec![0u32; list.len()];
    uniform71::fill_y(list, &uniform71::Viewport::default(), &wpos, h, &[], &mut out).expect("fill_y");
    out
}

/// Is `needle` a run of 32-bit little-endian words of the one job's memory?
fn job_has(needle: &[u32]) -> bool {
    let ks = kicks();
    assert_eq!(ks.len(), 1, "one job: {:?}", log_lines());
    let words: Vec<u32> = ks[0].mem().as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
    words.windows(needle.len()).any(|w| w == needle)
}

/// The draw went through: no refusal, no GL error, one job.
fn admitted(what: &str) {
    // SAFETY: the context is current.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{what}: {:?}", logs_with(REFUSAL_PREFIX));
    assert_eq!(kicks().len(), 1, "{what}: one job: {:?}", log_lines());
}

#[test]
fn a_gl_fragcoord_draw_to_the_window_gets_the_flipped_transform() {
    let list = fs_list(VS, FS_FRAGCOORD, LodKey::NONE);
    assert!(list.iter().any(|w| w.contents == uniform71::FB_WPOS_Y_SCALE), "{list:?}");
    assert!(list.iter().any(|w| w.contents == uniform71::FB_WPOS_Y_OFFSET), "{list:?}");
    assert!(list.iter().all(|w| w.contents == uniform71::CONSTANT || w.contents >= 0x1_0000), "{list:?}");
    let _g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program(VS, FS_FRAGCOORD);
        quad();
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    admitted("gl_FragCoord to the window");
    let flipped = stream(&list, Wpos::gl(true, WIN_H), WIN_H);
    assert!(job_has(&flipped), "the window's stream (-1.0, {WIN_H}.0) is not in the job: {flipped:x?}");
    assert!(!job_has(&stream(&list, Wpos::gl(false, WIN_H), WIN_H)), "an FBO's stream in a window job");
}

#[test]
fn a_gl_fragcoord_draw_to_a_framebuffer_object_gets_the_unflipped_transform() {
    let list = fs_list(VS, FS_FRAGCOORD, LodKey::NONE);
    let _g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program(VS, FS_FRAGCOORD);
        quad();
        fbo();
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    admitted("gl_FragCoord to an FBO");
    let plain = stream(&list, Wpos::gl(false, FBO_H), FBO_H);
    assert!(job_has(&plain), "the FBO's stream (1.0, 0.0) is not in the job: {plain:x?}");
    assert!(!job_has(&stream(&list, Wpos::gl(true, FBO_H), FBO_H)), "a window's stream in an FBO job");
}

#[test]
fn a_linear_cube_shader_reads_the_y_scale_through_its_level() {
    /* why the cube draws of dEQP carried 0x10000: the per-face cube's
     * level reads FDY, which scales by the y transform's scale */
    let plain = fs_list(VS, FS_CUBE, LodKey::NONE);
    assert!(!plain.iter().any(|w| w.contents >= 0x1_0000), "a seamless cube reads no y word: {plain:?}");
    let noseam = fs_list(VS, FS_CUBE, LodKey { cube_noseam: 1, ..LodKey::NONE });
    assert!(noseam.contains(&Word { contents: uniform71::FB_WPOS_Y_SCALE, data: 0 }), "{noseam:?}");
    assert!(
        noseam.iter().filter(|w| w.contents >= 0x1_0000).all(|w| w.contents == uniform71::FB_WPOS_Y_SCALE),
        "only the y scale: {noseam:?}"
    );
}

#[test]
fn a_linear_cube_draw_is_not_refused() {
    for to_fbo in [false, true] {
        let _g = Gl::new();
        // SAFETY: the context is current.
        unsafe {
            program(VS, FS_CUBE);
            quad();
            if to_fbo {
                fbo();
            }
            glActiveTexture(GL_TEXTURE0);
            cube_texture();
            glDrawArrays(GL_TRIANGLES, 0, 6);
            glFinish();
        }
        admitted(if to_fbo { "a cube draw to an FBO" } else { "a cube draw to the window" });
    }
}

#[test]
fn a_transform_names_its_framebuffer_height() {
    assert_eq!(Wpos::gl(true, WIN_H).fb_height(), WIN_H);
    assert_eq!(Wpos::gl(false, FBO_H).fb_height(), 0);
    assert_eq!(Wpos::ABSENT.fb_height(), 0);
    assert_eq!(Wpos { y_scale: -1.0, y_offset: 2.5 }.fb_height(), 0);
    assert_eq!(Wpos { y_scale: -1.0, y_offset: -4.0 }.fb_height(), 0);
    /* an offset that is no height is still refused by the word */
    let w = Wpos { y_scale: -1.0, y_offset: 2.5 };
    assert!(matches!(
        uniform71::fb_y_word(uniform71::FB_WPOS_Y_OFFSET, 0, &w, w.fb_height()),
        Err(uniform71::Refusal::FragCoordYTransform { .. })
    ));
}
