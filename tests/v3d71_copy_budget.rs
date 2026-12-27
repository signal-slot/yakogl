// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A texture whose texels change every frame keeps one live tiled copy in
//! the V3D 7.1 table (src/v3d/table71tex.rs, "Superseded copies").
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_copy_budget
//! ```
//!
//! On the Raspberry Pi 5, glmark2's `[desktop] effect=shadow` was refused at
//! its first draws with `REF_MEMORY` ("out of GPU memory for a texture's
//! tiled copy", GL error 0x502; slice
//! tools/cts/log/2026-12-23-pi5-glmark2-0e958d2a, entry 16): the scene
//! before it, `[desktop] effect=blur`, renders its screen-sized window
//! textures every frame and samples them, and each render moved the
//! texture's stamp (`target_kick`), so each draw made a new copy. The older
//! copies of the same storage, which no key could name again, stayed live
//! until the least-recently-used eviction at `MAX_COPIES`: dozens of 1.9 MB
//! copies held the carve-out. Checked, through the GL core's entry points
//! on tests/v3d71_table_rig/mod.rs:
//!
//! * a texture rendered into (an FBO) and then sampled, frame after frame,
//!   more frames than `MAX_COPIES`: at most one live copy of its storage at
//!   any time, the copies of the frames before are dead and freed once
//!   nothing runs, and the GPU memory the copies hold stays that of the two
//!   textures;
//! * the same for a texture written by `glTexSubImage2D` every frame;
//! * every copy a submitted job samples was allocated when the job was
//!   submitted, and the last job samples the newest copy (a superseded copy
//!   is marked dead, never freed early).
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::collections::BTreeMap;
use std::ffi::c_void;

use v3d71_table_rig::{is_live, kicks, live_allocs, log_lines, logs_with, rig, Rig};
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
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};
use yakogl::v3d::table71tex::{copy_bytes, CopyInfo, MAX_COPIES, REF_MEMORY};

const W: GLsizei = 64;
/// More frames than the cache keeps live copies: without the rule, the
/// superseded copies alone fill it.
const FRAMES: u32 = MAX_COPIES as u32 + 16;

const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                  void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";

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
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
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

/// Compile and link [`FS`] with [`VS`], `u_a` on unit 0, and bind a
/// full-screen quad (position, uv).
unsafe fn program_and_quad() {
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

fn texels(n: u32) -> Vec<u8> {
    (0..(W * W) as u32).flat_map(|i| [i as u8, (i >> 8) as u8, n as u8, 0xff]).collect()
}

/// A `W` x `W` RGBA8 2D texture on the active unit with `texels(n)`.
unsafe fn tex2d(n: u32) -> GLuint {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    let px = texels(n);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, W, W, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    t
}

fn no_errors(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{what}: {:?}", logs_with(REFUSAL_PREFIX));
    assert!(logs_with(REF_MEMORY).is_empty(), "{what}: {:?}", logs_with(REF_MEMORY));
}

/// The live copies of each storage (by its GPU address).
fn live_per_storage(copies: &[CopyInfo]) -> BTreeMap<u64, usize> {
    let mut m = BTreeMap::new();
    for c in copies.iter().filter(|c| !c.dead) {
        *m.entry(c.base_gpu).or_insert(0) += 1;
    }
    m
}

/// No storage has more than one live copy, now.
fn one_live_copy_each(what: &str) {
    let copies = table71::texture_copies();
    for (base, n) in live_per_storage(&copies) {
        assert!(n <= 1, "{what}: {n} live copies of the storage at {base:#x}: {copies:?}");
    }
}

/// Every copy a submitted job samples was allocated when it was submitted.
fn sampled_copies_were_live() {
    for (k, kick) in kicks().iter().enumerate() {
        for gpu in table71::sampled_by(k as u32 + 1).unwrap_or_default() {
            assert!(
                kick.live.iter().any(|&(a, len)| gpu >= a && ((gpu - a) as usize) < len),
                "job {} samples the copy at {gpu:#x}, which was freed before it was submitted",
                k + 1
            );
        }
    }
}

/// After the frames and a glFinish: nothing dead is left, one live copy of
/// each of the `storages` textures, one of them sampled by the last job, and
/// the copies' GPU memory is theirs alone.
fn settled(what: &str, storages: usize) {
    let left = table71::texture_copies();
    assert!(left.iter().all(|c| !c.dead), "{what}: the dead are freed once nothing runs: {left:?}");
    assert_eq!(left.len(), storages, "{what}: one copy per texture: {left:?}");
    let copy_pages = copy_bytes(texture71_size());
    let held = live_allocs().iter().filter(|&&(a, len)| len == copy_pages && left.iter().any(|c| c.gpu == a)).count();
    assert_eq!(held, storages, "{what}: the copies' memory: {:?}", live_allocs());
    let last = kicks().len() as u32;
    let sampled = table71::sampled_by(last).expect("the last job's copies");
    assert!(left.iter().all(|c| is_live(c.gpu)));
    assert!(left.iter().any(|c| sampled.contains(&c.gpu)), "{what}: the last job samples a live copy: {sampled:?}");
    sampled_copies_were_live();
}

fn texture71_size() -> u32 {
    yakogl::v3d::texture71::layout(W as u32, W as u32, 1, 4, 1).unwrap().size
}

/// glmark2 desktop's pattern: each frame renders into a texture (an FBO
/// pass that samples a static texture) and then samples it into the
/// default framebuffer.
#[test]
fn a_texture_rendered_into_every_frame_keeps_one_live_copy() {
    let _g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program_and_quad();
        glActiveTexture(GL_TEXTURE0);
        let source = tex2d(1);
        let target = tex2d(2);
        let mut fbo: GLuint = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, target, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        for f in 0..FRAMES {
            /* the window pass: render into `target` */
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glBindTexture(GL_TEXTURE_2D, source);
            glClearColor(f as f32 / FRAMES as f32, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            /* the screen pass: sample it */
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glBindTexture(GL_TEXTURE_2D, target);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            one_live_copy_each(&format!("frame {f}"));
        }
        glFinish();
    }
    no_errors("the frames");
    assert!(kicks().len() as u32 >= FRAMES, "each render into the texture is a job of its own");
    settled("rendered into", 2);
}

/// The same with the texels written on the CPU every frame
/// (`content_gen`).
#[test]
fn a_texture_written_every_frame_keeps_one_live_copy() {
    let _g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program_and_quad();
        glActiveTexture(GL_TEXTURE0);
        let t = tex2d(1);
        for f in 0..FRAMES {
            let px = texels(f + 2);
            glBindTexture(GL_TEXTURE_2D, t);
            glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, W, W, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            one_live_copy_each(&format!("frame {f}"));
        }
        glFinish();
    }
    no_errors("the frames");
    settled("written", 1);
}
