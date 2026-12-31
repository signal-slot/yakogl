// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 7.1 table admits a draw against what it kept of the open job,
//! not by filling the whole queue again (src/v3d/table71.rs `rec::admit`,
//! `rec::Kept`; issue #34069): draws through the GL core's entry points
//! with `yakogl_backend_v3d71` as `g_backend`, and after every one the
//! table's own comparison (`table71::admission_check`).
//!
//! While the comparison is switched on, each admission is run three times:
//!
//! * as the draw path runs it: the new draw alone, on the kept state;
//! * by the same steps with nothing kept, from the frame's history: the
//!   result, the kept state it leaves (fill71's `Running`, the jobs' tally,
//!   the open job's sums and texture plan) and the kept records must be
//!   the same, value for value;
//! * by the dry run of the whole queue as it was before anything was kept
//!   (`rec::dry_run_full`: `fill71::fill_each` over every queued draw, one
//!   sink call a job, `plan_views` over a textured job): the tally, or the
//!   refusal with its module and reason, must be the same.
//!
//! A difference is a line of `Found::differences`; every test ends with
//! none. The sequences are the ones that move the kept state: draws that
//! change state, clears the tile buffer does and clear quads, a whole clear
//! behind queued draws (a second job, so the queue is submitted), the draw
//! budget and lists that do not fit, arrays that fill the data arena,
//! textured and untextured draws in one job with textures and samplers
//! changing, a draw refused by the dry run behind queued draws with the
//! draws after it, and a history that moves under a queue (the whole queue
//! is then filled again, once).
//!
//! The OSAL is the mock of tests/v3d71_table_rig/mod.rs and the C builder
//! the real driver/src/v3d/v3d_job71.c.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{log_lines, logs_with, osal_counts, rig, set_draws_per_job, Rig};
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
use yakogl::v3d::table71::{self, admission_check, REFUSAL_PREFIX};

const W: GLsizei = 64;

const VS: &str = "attribute vec4 a_pos;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_pos.xy; }\n\0";
const FS: &str = "precision mediump float;\nuniform vec4 u_c;\nvarying vec2 v_uv;\n\
                  void main() { gl_FragColor = u_c + vec4(v_uv, 0.0, 1.0); }\n\0";
const FS_TEX: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                      void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";
const FS_TEX2: &str = "precision mediump float;\nuniform sampler2D u_a;\nuniform sampler2D u_b;\n\
                       varying vec2 v_uv;\n\
                       void main() { gl_FragColor = texture2D(u_a, v_uv) + texture2D(u_b, v_uv.yx); }\n\0";
/// A uniform array read at an index the shader computes: its stream has a
/// word the 7.1 fill does not write, uniform71's refusal inside the dry run.
const FS_INDEXED: &str = "precision mediump float;\nuniform vec4 u_w[96];\nvarying vec2 v_uv;\n\
                          void main() {\n  vec4 c = vec4(v_uv, 0.0, 1.0);\n\
                          \x20 for (int i = 0; i < 96; i++) c += u_w[i];\n  gl_FragColor = c;\n}\n\0";

/// 96 vec4 the fragment stream reads, each at a constant index: a draw's
/// share of the indirect buffer is then well over the 1024 bytes a draw the
/// arena is sized by.
fn fs_wide() -> String {
    let sum: Vec<String> = (0..96).map(|i| format!("u_w[{i}]")).collect();
    format!(
        "precision mediump float;\nuniform vec4 u_w[96];\nvarying vec2 v_uv;\n\
         void main() {{ gl_FragColor = vec4(v_uv, 0.0, 1.0) + {}; }}\n\0",
        sum.join(" + ")
    )
}

struct Gl {
    ctx: *mut GlContext,
    _rig: Rig,
}

impl Gl {
    /// The table initialised (with a draw budget of `budget`, 0: its own),
    /// a context current, a triangle in a buffer object bound, and the
    /// comparison switched on.
    fn new(budget: u32) -> Gl {
        let rig = rig();
        set_draws_per_job(budget);
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        // SAFETY: the context is current.
        unsafe {
            let v: [f32; 6] = [-1.0, -1.0, 1.0, -1.0, 0.0, 1.0];
            let mut vbo: GLuint = 0;
            glGenBuffers(1, &mut vbo);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(
                GL_ARRAY_BUFFER,
                core::mem::size_of_val(&v) as GLsizeiptr,
                v.as_ptr() as *const c_void,
                GL_STATIC_DRAW,
            );
            glVertexAttribPointer(0, 2, GL_FLOAT, 0, 8, core::ptr::null());
            glEnableVertexAttribArray(0);
        }
        admission_check::switch(true);
        Gl { ctx, _rig: rig }
    }

    /// What the comparisons found, with none of them a difference.
    fn found(&self) -> admission_check::Found {
        let f = admission_check::found();
        assert!(f.differences.is_empty(), "{:#?}", f.differences);
        f
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        admission_check::switch(false);
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

/// The linked program of `fs`, not yet in use.
unsafe fn program(fs: &str) -> GLuint {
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
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    prog
}

/// A `W` x `W` RGBA8 texture of one byte value, nearest filters.
unsafe fn texture(value: u8) -> GLuint {
    let texels = vec![value; (W * W * 4) as usize];
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    glTexImage2D(
        GL_TEXTURE_2D,
        0,
        GL_RGBA as GLint,
        W,
        W,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        texels.as_ptr() as *const c_void,
    );
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    t
}

/// A framebuffer object of a colour texture and a D24S8 renderbuffer, bound:
/// `(framebuffer, colour texture, renderbuffer)`.
unsafe fn fbo() -> (GLuint, GLuint, GLuint) {
    let colour = texture(0);
    let (mut f, mut rb) = (0, 0);
    glGenRenderbuffers(1, &mut rb);
    glBindRenderbuffer(GL_RENDERBUFFER, rb);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, W, W);
    glGenFramebuffers(1, &mut f);
    glBindFramebuffer(GL_FRAMEBUFFER, f);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    (f, colour, rb)
}

/// One `glDrawArrays` the table takes.
fn draw(what: &str) {
    let refused = table71::refused_draws();
    // SAFETY: a current context, a linked program and three vertices bound.
    let e = unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glGetError()
    };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert_eq!(table71::refused_draws(), refused, "{what}: {:?}", logs_with(REFUSAL_PREFIX));
}

/// `u_c` of the program in use.
unsafe fn colour(prog: GLuint, c: [f32; 4]) {
    glUniform4f(glGetUniformLocation(prog, c"u_c".as_ptr()), c[0], c[1], c[2], c[3]);
}

/* ---- the tests ------------------------------------------------------------------------ */

/// Draws of one frame whose state changes between them: each behind the
/// first goes on from the kept state, and the queue is one job at the end.
#[test]
fn draws_that_change_state_go_on_from_the_kept_state() {
    let g = Gl::new(0);
    // SAFETY: a current context.
    unsafe {
        let p = program(FS);
        glUseProgram(p);
        for n in 0..40 {
            colour(p, [n as f32 / 40.0, 0.0, 0.0, 1.0]);
            match n % 8 {
                1 => glEnable(GL_BLEND),
                2 => glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA),
                3 => {
                    glEnable(GL_SCISSOR_TEST);
                    glScissor(n, n, 8, 8);
                }
                4 => glEnable(GL_DEPTH_TEST),
                5 => {
                    glEnable(GL_STENCIL_TEST);
                    glStencilFunc(GL_ALWAYS, n, 0xff);
                    glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
                }
                6 => {
                    glDisable(GL_BLEND);
                    glDisable(GL_SCISSOR_TEST);
                    glViewport(n, 0, W - n, W);
                }
                7 => {
                    glDisable(GL_DEPTH_TEST);
                    glDisable(GL_STENCIL_TEST);
                    glColorMask(1, (n % 16 == 7) as GLboolean, 1, 1);
                }
                _ => {}
            }
            draw("a draw of the frame");
        }
    }
    assert_eq!(osal_counts().0, 0, "one open job, nothing submitted");
    let f = g.found();
    assert_eq!((f.kept, f.whole, f.refused), (f.admissions - 1, 0, 0), "{f:?}");
    assert!(f.admissions >= 40, "{f:?}");
    // SAFETY: a current context.
    unsafe { glFinish() };
    assert_eq!(osal_counts().0, 1, "{:?}", log_lines());
    /* the kept state went with the queue: the next frame starts its own */
    for _ in 0..3 {
        draw("a draw of the next frame");
    }
    let f2 = g.found();
    assert_eq!((f2.kept - f.kept, f2.admissions - f.admissions, f2.whole), (2, 3, 0), "{f2:?}");
}

/// Clears between draws: the tile buffer's, clear quads (scissored, under a
/// partial mask, of depth and stencil), and whole clears behind queued
/// draws, which open a job and so submit the queue.
#[test]
fn clears_and_clear_quads_between_draws() {
    let g = Gl::new(0);
    // SAFETY: a current context.
    unsafe {
        let p = program(FS);
        glUseProgram(p);
        colour(p, [0.0, 0.5, 0.0, 1.0]);
        glClearColor(0.25, 0.5, 0.75, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        draw("behind the frame's first clear");
        draw("a second draw");
        /* clear quads: they join the open job */
        glEnable(GL_SCISSOR_TEST);
        glScissor(4, 4, 16, 16);
        glClear(GL_COLOR_BUFFER_BIT);
        draw("behind a scissored clear");
        glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        draw("behind a scissored depth and stencil clear");
        glDisable(GL_SCISSOR_TEST);
        glColorMask(1, 0, 1, 0);
        glClear(GL_COLOR_BUFFER_BIT);
        glColorMask(1, 1, 1, 1);
        draw("behind a masked clear");
        glStencilMask(0x0f);
        glClear(GL_STENCIL_BUFFER_BIT);
        glStencilMask(0xff);
        glEnable(GL_DEPTH_TEST);
        draw("behind a stencil clear through a mask");
        /* whole clears of one buffer behind draws that use the others */
        glClear(GL_COLOR_BUFFER_BIT);
        draw("behind a whole colour clear");
        glClear(GL_DEPTH_BUFFER_BIT);
        draw("behind a whole depth clear");
        let before = osal_counts().0;
        /* a whole clear of everything behind queued draws: a job of its own */
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        draw("behind a whole clear");
        assert_eq!(osal_counts().0, before + 1, "the queue went before the clear: {:?}", log_lines());
        draw("a draw of the second job");
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glClear(GL_COLOR_BUFFER_BIT);
        draw("behind two whole clears");
        assert_eq!(osal_counts().0, before + 2, "{:?}", log_lines());
        draw("the last draw");
        glFinish();
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", logs_with(REFUSAL_PREFIX));
    let f = g.found();
    assert!(f.kept >= 8 && f.whole == 0 && f.refused == 0, "{f:?}");
}

/// The draw budget ends a job, and so do lists that do not fit: with a
/// budget of 8 the indirect buffer holds four draws of the wide program.
#[test]
fn the_draw_budget_and_lists_that_do_not_fit_end_a_job() {
    let g = Gl::new(8);
    // SAFETY: a current context.
    unsafe {
        let p = program(FS);
        let wide = program(&fs_wide());
        glUseProgram(p);
        colour(p, [0.0, 0.0, 0.5, 1.0]);
        for n in 0..30 {
            if n % 5 == 0 {
                glEnable(GL_SCISSOR_TEST);
                glScissor(0, 0, 8, 8);
                glClear(GL_COLOR_BUFFER_BIT);
                glDisable(GL_SCISSOR_TEST);
            }
            draw("a draw under the budget of 8");
        }
        let budget = osal_counts().0;
        assert!(budget >= 3, "30 draws of 8 a job: {budget} submitted, {:?}", log_lines());
        glFinish();
        let before = osal_counts().0;
        glUseProgram(wide);
        let values = [0.01f32; 96 * 4];
        glUniform4fv(glGetUniformLocation(wide, c"u_w[0]".as_ptr()), 96, values.as_ptr());
        for _ in 0..7 {
            draw("a draw of 96 vec4");
        }
        assert!(osal_counts().0 > before, "seven wide draws do not fit one job's indirect buffer");
        glUseProgram(p);
        draw("a small draw behind them");
        glFinish();
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", logs_with(REFUSAL_PREFIX));
    let f = g.found();
    assert!(f.kept >= 20 && f.whole == 0 && f.refused == 0, "{f:?}");
}

/// Arrays from client memory fill the data arena: the queue is submitted
/// and the draw staged again as the next queue's first.
#[test]
fn arrays_that_fill_the_data_arena_end_a_job() {
    let g = Gl::new(0);
    /* 100 KiB of vec2 a draw: a few fit the 1 MiB arena, 25 do not */
    let big = vec![0.5f32; 100 * 1024 / 4];
    // SAFETY: a current context; `big` outlives the draws.
    unsafe {
        let p = program(FS);
        glUseProgram(p);
        colour(p, [0.5, 0.0, 0.0, 1.0]);
        draw("from the buffer object");
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 8, big.as_ptr() as *const c_void);
        for _ in 0..25 {
            glDrawArrays(GL_TRIANGLES, 0, (big.len() / 2) as GLsizei);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        }
        assert!(osal_counts().0 >= 2, "the arena filled more than once: {:?}", log_lines());
        glFinish();
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", logs_with(REFUSAL_PREFIX));
    let f = g.found();
    assert!(f.kept >= 20 && f.whole == 0 && f.refused == 0, "{f:?}");
}

/// Textured and untextured draws in one job: the job's texture plan starts
/// with its first draw, whatever it samples, and grows a draw at a time,
/// with the texture, the filters and the program changing between them.
#[test]
fn textures_and_samplers_change_between_draws() {
    let g = Gl::new(0);
    // SAFETY: a current context.
    unsafe {
        let plain = program(FS);
        let one = program(FS_TEX);
        let two = program(FS_TEX2);
        let (a, b, c) = (texture(0x40), texture(0x80), texture(0xc0));
        glUseProgram(two);
        glUniform1i(glGetUniformLocation(two, c"u_a".as_ptr()), 0);
        glUniform1i(glGetUniformLocation(two, c"u_b".as_ptr()), 1);
        /* untextured draws first: the first textured draw joins their job */
        glUseProgram(plain);
        colour(plain, [0.0, 0.0, 0.0, 1.0]);
        draw("an untextured draw");
        draw("a second untextured draw");
        glUseProgram(one);
        glActiveTexture(GL_TEXTURE0);
        for n in 0..12 {
            glBindTexture(GL_TEXTURE_2D, [a, b, c][n % 3]);
            if n % 4 == 3 {
                let f = if n % 8 == 3 { GL_LINEAR } else { GL_NEAREST };
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, f as GLint);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
            }
            draw("a textured draw");
            if n % 5 == 4 {
                glUseProgram(plain);
                draw("an untextured draw between textured ones");
                glUseProgram(one);
            }
        }
        /* two units, the second bound to each texture in turn */
        glUseProgram(two);
        for t in [a, b, c, a] {
            glActiveTexture(GL_TEXTURE1);
            glBindTexture(GL_TEXTURE_2D, t);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, c);
            draw("a draw of two units");
        }
        /* a clear quad in a textured job, then the texels change */
        glEnable(GL_SCISSOR_TEST);
        glScissor(8, 8, 8, 8);
        glClear(GL_COLOR_BUFFER_BIT);
        glDisable(GL_SCISSOR_TEST);
        let texels = vec![0x20u8; (W * W * 4) as usize];
        glBindTexture(GL_TEXTURE_2D, c);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, W, W, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr() as *const c_void);
        draw("a draw of the texels written since");
        glUseProgram(plain);
        draw("the last, untextured");
        glFinish();
        /* a texture a job rendered, sampled by the next frame */
        let (f, rendered, _) = fbo();
        glUseProgram(plain);
        draw("into the framebuffer object");
        draw("and again");
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glUseProgram(one);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, rendered);
        draw("sampling what the framebuffer object's job rendered");
        glBindTexture(GL_TEXTURE_2D, a);
        draw("and another texture behind it");
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glFinish();
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", logs_with(REFUSAL_PREFIX));
    let f = g.found();
    assert!(f.kept >= 20 && f.whole == 0 && f.refused == 0, "{f:?}");
}

/// The 17th depth/stencil object gets no kept buffer (`table71::ZS_BUFS`
/// are taken), so its planes live in the tile buffer of one job: bound,
/// with one job that wrote its stencil submitted.
unsafe fn tile_only_fbo(p: GLuint) -> GLuint {
    glUseProgram(p);
    colour(p, [0.0, 0.0, 0.0, 1.0]);
    glEnable(GL_STENCIL_TEST);
    glStencilFunc(GL_ALWAYS, 1, 0xff);
    glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
    for _ in 0..table71::ZS_BUFS {
        fbo();
        draw("a draw that takes a kept buffer");
    }
    glFinish();
    assert_eq!(table71::kept_zs(), table71::ZS_BUFS, "{:?}", log_lines());
    let (_, _, rb) = fbo();
    draw("a draw that writes stencil in the tile buffer only");
    glFinish();
    assert_eq!(table71::kept_zs(), table71::ZS_BUFS);
    rb
}

/// A draw the dry run refuses behind queued draws (it reads stencil an
/// earlier job wrote and nothing kept: zskeep71's, found when the job's
/// planes are decided) leaves the queue and its kept state as they were:
/// the draws after it go on from it, and the job holds the draws admitted.
#[test]
fn a_draw_the_dry_run_refuses_leaves_the_kept_state() {
    let g = Gl::new(0);
    let want = "the draw reads stencil an earlier job wrote, and the target has no depth/stencil buffer to keep it in";
    // SAFETY: a current context.
    unsafe {
        let p = program(FS);
        let indexed = program(FS_INDEXED);
        tile_only_fbo(p);
        let before = g.found();
        let kicks = osal_counts().0;
        glDisable(GL_STENCIL_TEST);
        draw("a draw that reads no stencil");
        draw("a second");
        for round in 0..2 {
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_EQUAL, 1, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
            let refused = table71::refused_draws();
            glDrawArrays(GL_TRIANGLES, 0, 3);
            let _ = glGetError();
            assert_eq!(table71::refused_draws(), refused + 1, "round {round}: {:?}", log_lines());
            assert_eq!(logs_with(want), [format!("{REFUSAL_PREFIX}{want}")], "{:?}", log_lines());
            glDisable(GL_STENCIL_TEST);
            colour(p, [0.1, 0.2, 0.3, 1.0]);
            draw("a draw behind the refused one");
            /* a word of the uniform stream the fill does not write:
             * uniform71's, found when the draw is filled */
            glUseProgram(indexed);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            let _ = glGetError();
            assert_eq!(table71::refused_draws(), refused + 2, "round {round}: {:?}", log_lines());
            assert_eq!(logs_with("uniform71: uniform contents").len(), 1, "{:?}", log_lines());
            glUseProgram(p);
            glEnable(GL_SCISSOR_TEST);
            glScissor(0, 0, 4, 4);
            glClear(GL_COLOR_BUFFER_BIT);
            glDisable(GL_SCISSOR_TEST);
            draw("and one behind a clear quad");
        }
        assert_eq!(osal_counts().0, kicks, "no refusal submitted anything");
        let f = g.found();
        assert_eq!(f.refused - before.refused, 4, "{f:?}");
        assert_eq!(f.whole, 0, "{f:?}");
        /* every draw behind the first went on from the kept state, the
         * refused ones too */
        assert_eq!(f.kept - before.kept, f.admissions - before.admissions - 1, "{f:?}");
        assert!(f.kept - before.kept >= 11, "{f:?}");
        glFinish();
        assert_eq!(osal_counts().0, kicks + 1, "one job of the draws admitted: {:?}", log_lines());
    }
    g.found();
}

/// The frame's history moves under its queue when the GL core says an
/// object's contents are gone and the object has no kept buffer: the kept
/// state was made from the history before, so the next draw fills the whole
/// queue from the new one, once.
#[test]
fn a_history_that_moves_under_the_queue_fills_it_again() {
    let g = Gl::new(0);
    // SAFETY: a current context.
    unsafe {
        let p = program(FS);
        let rb = tile_only_fbo(p);
        glDisable(GL_STENCIL_TEST);
        draw("a draw that reads no stencil");
        draw("a second");
        let before = g.found();
        assert_eq!(before.whole, 0, "{before:?}");
        /* the renderbuffer's storage again: its contents are gone */
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, W, W);
        draw("the draw behind the respecified renderbuffer");
        draw("and the one behind it");
        let f = g.found();
        assert_eq!(table71::refused_draws(), 0, "{:?}", logs_with(REFUSAL_PREFIX));
        assert_eq!((f.whole, f.kept - before.kept), (1, 1), "{f:?}: {:?}", log_lines());
        /* the stencil is untouched again: a draw that tests it is taken */
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_EQUAL, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        draw("a draw that tests the stencil nothing wrote since");
        glFinish();
    }
    g.found();
}
