// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_gl`'s GL programs (src/bin/pf_gl.rs): a triangle through YakoGL's
//! EGL and GL entry points, its `gpu-mali` back end on the arch-7 path
//! (src/mali/backend_jm.rs, the frame built by src/mali/jm/) and the
//! programs compiled for the G31 at their link
//! (src/shaderc/online/mali/snir/product_bifrost.rs, feature
//! `mali-bifrost`). No Mesa. The OSAL is whatever is installed: the
//! panfrost one on the board (src/osal.rs), a mock in the host test
//! (tests/gl_tri.rs).
//!
//! The scenes:
//!
//! - [`GlScene::Red`]: tools/mali/panthor's `panthor-gl` in its default
//!   mode, the smallest GL program the G610 path runs on Linux: an ES 2
//!   context on a 64x64 pbuffer, a 64x64 RGBA8 texture filled with a
//!   pattern and attached to an FBO, glClearColor(0, 0, 1, 1) + glClear,
//!   tools/mali/testdata/tri.{vert,frag} with `pos` bound to 0, two
//!   triangles over the left half, glReadPixels. Expect red 2048, blue
//!   2048, other 0, misplaced 0.
//! - [`GlScene::PfTri`]: `pf_tri`'s scene through GL: tri/pf_tri.{vert,frag}
//!   (`pos` at 0, `col` at 1), its three vertices and colours
//!   ([`crate::tri::POSITIONS`], [`crate::tri::COLOURS`]) as client arrays,
//!   the 64x64 FBO cleared to [`crate::tri::CLEAR`]; the read-back is held
//!   to [`crate::tri::check`], `pf_tri`'s own verdict.
//! - [`GlScene::Cells`]: one frame of four large draws, as
//!   dEQP-GLES2.functional.texture.vertex.* draws its cells: tri/pf_tri's
//!   program, the 64x64 FBO cleared to [`CELLS_CLEAR`], then each quarter of
//!   it drawn as a grid of [`CELL_GRID`] x [`CELL_GRID`] quads (four
//!   vertices a quad, 64516 a draw, from client arrays, and glDrawElements
//!   of 16-bit client indices) in its own colour ([`CELL_COLOURS`]). One
//!   draw stages about 2.2 MiB of client data, so the frame's data pool
//!   runs out of chunks at its third draw and the back end goes on in a
//!   second frame (src/mali/backend_jm.rs `add_draw`); the read-back is
//!   held to [`cells_tally`]: every pixel its quarter's colour.

use std::ffi::CString;

use yakogl::gl::consts::*;
use yakogl::gl::draw::{glDrawArrays, glDrawElements};
use yakogl::gl::egl::{
    eglChooseConfig, eglCreateContext, eglCreatePbufferSurface, eglGetDisplay, eglInitialize, eglMakeCurrent,
};
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glCheckFramebufferStatus, glFramebufferTexture2D, glGenFramebuffers, glReadPixels,
};
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramInfoLog, glGetProgramiv, glLinkProgram,
    glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderInfoLog, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glClear, glClearColor, glFinish, glGetError, glViewport};
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};

/// The picture's size (panthor-gl's and `pf_tri`'s).
pub const W: usize = 64;
pub const H: usize = 64;

/// panthor-gl's fill pattern (tools/mali/panthor/src/l1.rs `FILL`): not a
/// clear or draw colour, so an untouched pixel reads as neither.
pub const FILL: [u8; 4] = [0x5a, 0xa5, 0x3c, 0xc3];

/// panthor-gl's six vertices (tools/mali/panthor/src/l1.rs `VERTICES`, the
/// board reference tri.c): two triangles over the left half of clip space.
pub const VERTICES: [f32; 12] = [-1.0, -1.0, 0.0, -1.0, -1.0, 1.0, 0.0, -1.0, 0.0, 1.0, -1.0, 1.0];

const TRI_VS: &str = include_str!("../../testdata/tri.vert");
const TRI_FS: &str = include_str!("../../testdata/tri.frag");
const PF_TRI_VS: &str = include_str!("../tri/pf_tri.vert");
const PF_TRI_FS: &str = include_str!("../tri/pf_tri.frag");

/// Which GL program to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlScene {
    Red,
    PfTri,
    Cells,
}

impl GlScene {
    /// The line the binary prints before and with its verdict.
    pub fn what(self) -> &'static str {
        match self {
            GlScene::Red => "GL triangle (expect red 2048 blue 2048 other 0 misplaced 0)",
            GlScene::PfTri => "GL pf_tri scene (expect pf_tri's verdict: every sure pixel within tolerance)",
            GlScene::Cells => "GL cells: four draws of 64516 vertices in one frame (expect every quarter its colour)",
        }
    }
}

/// panthor-gl's two-colour tally of a read-back (row 0 GL's bottom): the
/// left half red with a draw, blue elsewhere.
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct Tally {
    pub red: usize,
    pub green: usize,
    pub blue: usize,
    pub other: usize,
    pub fill: usize,
    pub misplaced: usize,
}

/// [`GlScene::Red`]'s count (panthor-gl's `tally`).
pub fn tally(px: &[u8]) -> Tally {
    let mut t = Tally::default();
    for y in 0..H {
        for x in 0..W {
            let p: [u8; 4] = px[(y * W + x) * 4..][..4].try_into().expect("four bytes");
            match p {
                [0xff, 0, 0, 0xff] => t.red += 1,
                [0, 0xff, 0, 0xff] => t.green += 1,
                [0, 0, 0xff, 0xff] => t.blue += 1,
                _ => t.other += 1,
            }
            if p == FILL {
                t.fill += 1;
            }
            let want = if x < W / 2 { [0xff, 0, 0, 0xff] } else { [0, 0, 0xff, 0xff] };
            if p != want {
                t.misplaced += 1;
            }
        }
    }
    t
}

/// [`GlScene::Cells`]'s grid: the quads a side of one draw (dEQP's
/// `GRID_SIZE_2D`, es2fVertexTextureTests.cpp).
pub const CELL_GRID: usize = 127;

/// [`GlScene::Cells`]'s clear colour (dEQP's, es2fVertexTextureTests.cpp
/// `iterate`), and the colour of each quarter in draw order: bottom left,
/// bottom right, top left, top right (row 0 is GL's bottom).
pub const CELLS_CLEAR: [f32; 4] = [0.125, 0.25, 0.5, 1.0];
pub const CELL_COLOURS: [[u8; 4]; 4] =
    [[0xff, 0, 0, 0xff], [0, 0xff, 0, 0xff], [0xff, 0xff, 0, 0xff], [0xff, 0xff, 0xff, 0xff]];

/// One cell draw of [`GlScene::Cells`]: quarter `q`'s positions and
/// colours (vec4s, four vertices a quad) and its indices (two triangles a
/// quad, 0 1 2 1 3 2, as dEQP's `PosTexCoordQuadGrid`).
pub fn cell(q: usize) -> (Vec<[f32; 4]>, Vec<[f32; 4]>, Vec<u16>) {
    let (x0, y0) = ((q % 2) as f32 - 1.0, (q / 2) as f32 - 1.0);
    let c = CELL_COLOURS[q].map(|v| f32::from(v) / 255.0);
    let n = CELL_GRID;
    let (mut pos, mut idx) = (Vec::with_capacity(4 * n * n), Vec::with_capacity(6 * n * n));
    for y in 0..n {
        for x in 0..n {
            let at = |i: usize| (i as f32) / n as f32;
            let first = pos.len() as u16;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                pos.push([x0 + at(x + dx), y0 + at(y + dy), 0.0, 1.0]);
            }
            idx.extend([0, 1, 2, 1, 3, 2].map(|k| first + k));
        }
    }
    let col = vec![c; pos.len()];
    (pos, col, idx)
}

/// [`GlScene::Cells`]'s verdict of a read-back: the pixels of their
/// quarter's colour and the others.
pub fn cells_tally(px: &[u8]) -> (usize, usize) {
    let (mut right, mut wrong) = (0, 0);
    for y in 0..H {
        for x in 0..W {
            let p: [u8; 4] = px[(y * W + x) * 4..][..4].try_into().expect("four bytes");
            let q = usize::from(x >= W / 2) + 2 * usize::from(y >= H / 2);
            if p == CELL_COLOURS[q] {
                right += 1;
            } else {
                wrong += 1;
            }
        }
    }
    (right, wrong)
}

/// The read-back of a run, and the back end's counters over it.
pub struct Readback {
    pub px: Vec<u8>,
    /// GPU work the back end lost, draws it refused.
    pub lost: u32,
    pub refused: u32,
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

/// Run `scene` on the installed OSAL: EGL up, the FBO, the clear, the
/// draw, the read-back.
pub fn run(scene: GlScene) -> Result<Readback, String> {
    let lost0 = yakogl::backend::yakogl_gpu_work_lost();
    let refused0 = yakogl::backend::yakogl_draws_refused();
    // SAFETY: plain EGL and GL calls on this thread, in order; the client
    // arrays live until the read-back, where the frame that reads them is
    // built.
    unsafe {
        let dpy = eglGetDisplay(core::ptr::null_mut());
        if eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()) == 0 {
            return Err("eglInitialize failed (the OSAL or the backend did not come up)".into());
        }
        let cfg_attrs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let mut cfg: EGLConfig = core::ptr::null_mut();
        let mut n = 0;
        if eglChooseConfig(dpy, cfg_attrs.as_ptr(), &mut cfg, 1, &mut n) == 0 || n < 1 {
            return Err("eglChooseConfig: no pbuffer ES 2 config".into());
        }
        let surf_attrs = [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE];
        let surf = eglCreatePbufferSurface(dpy, cfg, surf_attrs.as_ptr());
        let ctx_attrs = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_attrs.as_ptr());
        if surf.is_null() || ctx.is_null() || eglMakeCurrent(dpy, surf, surf, ctx) == 0 {
            return Err("pbuffer, context or eglMakeCurrent failed".into());
        }
        let fill: Vec<u8> = (0..W * H).flat_map(|_| FILL).collect();
        let (mut tex, mut fbo) = (0, 0);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            W as GLsizei,
            H as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            fill.as_ptr().cast(),
        );
        gl_error("glTexImage2D")?;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        if status != GL_FRAMEBUFFER_COMPLETE {
            return Err(format!("FBO status {status:#x}"));
        }
        gl_error("FBO")?;
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        match scene {
            GlScene::Red => glClearColor(0.0, 0.0, 1.0, 1.0),
            GlScene::PfTri => {
                let c = crate::tri::CLEAR.map(|v| f32::from(v) / 255.0);
                glClearColor(c[0], c[1], c[2], c[3]);
            }
            GlScene::Cells => glClearColor(CELLS_CLEAR[0], CELLS_CLEAR[1], CELLS_CLEAR[2], CELLS_CLEAR[3]),
        }
        glClear(GL_COLOR_BUFFER_BIT);
        gl_error("glClear")?;
        let (vs, fs) = match scene {
            GlScene::Red => (TRI_VS, TRI_FS),
            GlScene::PfTri | GlScene::Cells => (PF_TRI_VS, PF_TRI_FS),
        };
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs)?);
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs)?);
        glBindAttribLocation(p, 0, c"pos".as_ptr());
        if scene != GlScene::Red {
            glBindAttribLocation(p, 1, c"col".as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            return Err(format!("link: {}", info_log(glGetProgramInfoLog, p)));
        }
        glUseProgram(p);
        let (pos, col) = (crate::tri::POSITIONS, crate::tri::COLOURS);
        let cells: Vec<_> = if scene == GlScene::Cells { (0..4).map(cell).collect() } else { Vec::new() };
        match scene {
            GlScene::Red => {
                glEnableVertexAttribArray(0);
                glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, VERTICES.as_ptr().cast());
                glDrawArrays(GL_TRIANGLES, 0, 6);
            }
            GlScene::PfTri => {
                glEnableVertexAttribArray(0);
                glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, pos.as_ptr().cast());
                glEnableVertexAttribArray(1);
                glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, col.as_ptr().cast());
                glDrawArrays(GL_TRIANGLES, 0, 3);
            }
            GlScene::Cells => {
                glEnableVertexAttribArray(0);
                glEnableVertexAttribArray(1);
                for (pos, col, idx) in &cells {
                    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, pos.as_ptr().cast());
                    glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, col.as_ptr().cast());
                    glDrawElements(GL_TRIANGLES, idx.len() as GLsizei, GL_UNSIGNED_SHORT, idx.as_ptr().cast());
                    gl_error("glDrawElements")?;
                }
            }
        }
        gl_error("glDrawArrays")?;
        let mut px = vec![0u8; W * H * 4];
        glReadPixels(0, 0, W as GLsizei, H as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
        gl_error("glReadPixels")?;
        glFinish();
        Ok(Readback {
            px,
            lost: yakogl::backend::yakogl_gpu_work_lost() - lost0,
            refused: yakogl::backend::yakogl_draws_refused().wrapping_sub(refused0),
        })
    }
}
