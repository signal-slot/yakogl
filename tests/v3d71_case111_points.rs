// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test case 111 (`points`, driver/tools/pvrlab/gl_test.c `case_points`)
//! through the V3D 7.1 table: a vertex shader's gl_PointSize reaches the
//! point draw, and `v3d_psiz_draws()` (what the case reads to see it) says
//! so on a `gpu-v3d71` build.
//!
//! The Pi 5 wide run (tools/cts/log/2026-12-24-pi5-gltest-0e958d2a-wide/)
//! gave "points window: NOT EXERCISED: no draw carried the point size", the
//! same for the FBO. The 7.1 compile was not the cause: the 7.1 link sets
//! `writes_psiz` for the case's VS, table71 puts it into the shader-state
//! record's `point_size` (v3d_job71.c's `vs_writes_psiz`). The counter the
//! case reads was the 4.2 table's (src/v3d/backend.rs), which a `gpu-v3d71`
//! build never records a draw into, so it stayed 0. table71 now counts the
//! draws it queues with the bit set and exports `v3d_psiz_draws` itself.
//!
//! The test, with case 111's shaders (driver/tools/pvrlab/
//! gl_test_shaders_es100.h `gl_test_points_vs_src`,
//! `gl_test_psizvpm_plain_vs_src`, `gl_test_interp_fs_src`):
//!
//! * the 7.1 link reports `writes_psiz` for the vertex and coordinate
//!   shaders of the gl_PointSize VS, and not for the plain VS;
//! * through the GL core with `yakogl_backend_v3d71` (the rig of
//!   tests/v3d71_table_rig), a `glDrawArrays(GL_POINTS, 0, 3)` with the
//!   gl_PointSize VS, on the window and on an RGBA texture FBO, grows
//!   `v3d_psiz_draws()` (read through its C symbol, as gl_test.c does) by
//!   one, the same draw with the plain VS does not, no draw is refused and
//!   each `glFinish` submits a job.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_case111_points
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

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
use yakogl::shaderc::LodKey;
use yakogl::v3d::table71::REFUSAL_PREFIX;

extern "C" {
    /// The counter gl_test.c declares (`extern uint32_t v3d_psiz_draws(void)`).
    fn v3d_psiz_draws() -> u32;
}

/// gl_test's target size (TW, TH).
const TW: u32 = 64;
const TH: u32 = 64;

/// `gl_test_points_vs_src` (gl_test_shaders_es100.h).
const VS_PSIZ: &str = "#version 100\nattribute vec4 a_pos;\nattribute vec4 a_color;\nattribute float a_size;\n\
                       varying vec4 v_color;\n\
                       void main() {\n    gl_Position = a_pos;\n    gl_PointSize = a_size;\n    v_color = a_color;\n}\n";
/// `gl_test_psizvpm_plain_vs_src`: the same without gl_PointSize.
const VS_PLAIN: &str = "#version 100\nattribute vec4 a_pos;\nattribute vec4 a_color;\nvarying vec4 v_color;\n\
                        void main() {\n    gl_Position = a_pos;\n    v_color = a_color;\n}\n";
/// `gl_test_interp_fs_src`.
const FS: &str = "#version 100\nprecision mediump float;\nvarying vec4 v_color;\n\
                  void main() {\n    gl_FragColor = v_color;\n}\n";

fn nul(s: &str) -> String {
    format!("{s}\0")
}

#[test]
fn the_71_link_reports_the_point_size_output() {
    let _keep = store::begin_keep().expect("keep");
    let got = |vs: &str| {
        store::with_scratch(|a| {
            let (sh, _) = link_sources71(vs.as_bytes(), None, LodKey::NONE, FS.as_bytes(), &[], a, store::keep())
                .unwrap_or_else(|e| panic!("link: {e:?}"));
            (sh.v3d.vs.writes_psiz, sh.v3d.cs.writes_psiz)
        })
        .expect("scratch")
    };
    assert_eq!(got(VS_PSIZ), (1, 1), "the gl_PointSize VS: vs and cs write the point size");
    assert_eq!(got(VS_PLAIN), (0, 0), "the plain VS writes no point size");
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
        let ctx = unsafe { gl_context_create(TW, TH) };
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

/// Link `vs` with gl_test's interpolating FS, attributes at 0, 1 and 2.
unsafe fn program(vs: &str) -> GLuint {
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
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, FS));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_color".as_ptr());
    glBindAttribLocation(prog, 2, c"a_size".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    prog
}

/// Case 111's frame (`points_frame`): clear black, three points of sizes 1,
/// 3 and 5 from client arrays, `glFinish`.
unsafe fn points_frame(prog: GLuint) {
    #[repr(C)]
    struct Pv {
        pos: [f32; 4],
        color: [f32; 4],
        size: f32,
    }
    let at = [[8u32, 8], [40, 24], [50, 52]];
    let pv: Vec<Pv> = at
        .iter()
        .zip([1.0f32, 3.0, 5.0])
        .zip([[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]])
        .map(|((p, size), color)| Pv {
            pos: [(p[0] as f32 + 0.5) / TW as f32 * 2.0 - 1.0, 1.0 - (p[1] as f32 + 0.5) / TH as f32 * 2.0, 0.0, 1.0],
            color,
            size,
        })
        .collect();
    let stride = core::mem::size_of::<Pv>() as GLsizei;
    glUseProgram(prog);
    glBindBuffer(GL_ARRAY_BUFFER, 0);
    glVertexAttribPointer(0, 4, GL_FLOAT, 0, stride, pv[0].pos.as_ptr() as *const c_void);
    glVertexAttribPointer(1, 4, GL_FLOAT, 0, stride, pv[0].color.as_ptr() as *const c_void);
    glVertexAttribPointer(2, 1, GL_FLOAT, 0, stride, &pv[0].size as *const f32 as *const c_void);
    for i in 0..3 {
        glEnableVertexAttribArray(i);
    }
    glClearColor(0.0, 0.0, 0.0, 1.0);
    glClear(GL_COLOR_BUFFER_BIT);
    glDrawArrays(GL_POINTS, 0, 3);
    glFinish();
    for i in 0..3 {
        glDisableVertexAttribArray(i);
    }
    assert_eq!(glGetError(), GL_NO_ERROR);
}

/// An RGBA8 TW x TH texture FBO, bound (case 111's second target).
unsafe fn fbo() {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    glTexImage2D(
        GL_TEXTURE_2D,
        0,
        GL_RGBA as GLint,
        TW as GLsizei,
        TH as GLsizei,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        core::ptr::null(),
    );
    let mut f: GLuint = 0;
    glGenFramebuffers(1, &mut f);
    glBindFramebuffer(GL_FRAMEBUFFER, f);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
}

#[test]
fn case111_point_draws_carry_the_point_size() {
    let _gl = Gl::new();
    // SAFETY: the context is current (`Gl::new`); every pointer handed to GL
    // lives across the call that reads it (client arrays until glFinish).
    unsafe {
        let psiz = program(VS_PSIZ);
        let plain = program(VS_PLAIN);
        for target in ["window", "fbo"] {
            if target == "fbo" {
                fbo();
            }
            let jobs = kicks().len();
            let before = v3d_psiz_draws();
            points_frame(psiz);
            assert_eq!(
                v3d_psiz_draws().wrapping_sub(before),
                1,
                "{target}: the gl_PointSize draw carries the point size (gl_test: NOT EXERCISED otherwise): {:?}",
                log_lines()
            );
            assert!(kicks().len() > jobs, "{target}: glFinish submitted the points job");
            let before = v3d_psiz_draws();
            points_frame(plain);
            assert_eq!(v3d_psiz_draws(), before, "{target}: a VS without gl_PointSize is not counted");
        }
    }
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "no draw refused: {:?}", logs_with(REFUSAL_PREFIX));
}
