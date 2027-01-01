// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `glGenerateMipmap` of a render target on the V3D 7.1 table (issue
//! #34069): the binding it offers the back end names the level 0 render it
//! reads (`GlesTextureBind::target_kick`), so the copy the TFU makes the
//! chain in is the one the next draw samples. With no stamp the two keys of
//! src/v3d/table71tex.rs differ, and level 0 is tiled a second time.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_mip_stamp
//! ```
//!
//! The OSAL is tests/v3d71_table_rig/mod.rs's mock, which runs no job: the
//! test writes the texels a render would store where the job stores them,
//! the texture's storage or, once the target is rendered into its tiled
//! image (src/v3d/table71tex.rs, "A rendered colour target's home image"),
//! level 0 of that image.
//! A tiled copy is counted as it is made: the table's list holds a copy until
//! the next point where nothing runs, so it is read before `glFinish`.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{gpu_read, gpu_write, live_allocs, log_lines, logs_with, rig, tfu_jobs, Rig};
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
use yakogl::v3d::table71tex::CopyInfo;
use yakogl::v3d::texture71;

const W: GLsizei = 64;
/// The render target's side: 64 rows of 64 texels, so level 0 has no pad.
const T: usize = 64;

const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS_PAINT: &str = "precision mediump float;\nvarying vec2 v_uv;\n\
                        void main() { gl_FragColor = vec4(v_uv, 0.5, 1.0); }\n\0";
const FS_SAMPLE: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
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
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    prog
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

/// The texels "render" `n` leaves in level 0.
fn rendered(n: u8) -> Vec<u8> {
    (0..T * T).flat_map(|i| [(i & 0xff) as u8, (i >> 8) as u8, n, 0xff]).collect()
}

/// A render target with a mip filter, its framebuffer and the two programs.
struct Scene {
    tex: GLuint,
    fbo: GLuint,
    paint: GLuint,
    sample: GLuint,
    /// The texture storage's GPU address (level 0 first).
    base: u32,
}

impl Scene {
    unsafe fn new() -> Scene {
        let (paint, sample) = (program(FS_PAINT), program(FS_SAMPLE));
        quad();
        let before = live_allocs();
        let mut tex: GLuint = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            T as GLsizei,
            T as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        let new: Vec<_> = live_allocs().into_iter().filter(|a| !before.contains(a)).collect();
        assert_eq!(new.len(), 1, "the texture's storage: {new:?}");
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        let mut fbo: GLuint = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        Scene { tex, fbo, paint, sample, base: new[0].0 }
    }

    /// Render into the texture, the storage or the target's tiled image then
    /// holding `rendered(n)`, and make its chain.
    unsafe fn render_and_generate(&self, n: u8) {
        glBindFramebuffer(GL_FRAMEBUFFER, self.fbo);
        glViewport(0, 0, T as GLsizei, T as GLsizei);
        glUseProgram(self.paint);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        match self.copies().iter().find(|c| c.home && !c.dead) {
            Some(image) => store_level0(image.gpu, &rendered(n)),
            None => gpu_write(self.base, &rendered(n)),
        }
        glBindTexture(GL_TEXTURE_2D, self.tex);
        glGenerateMipmap(GL_TEXTURE_2D);
    }

    /// Sample the texture into the window.
    unsafe fn sample(&self) {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, W, W);
        glUseProgram(self.sample);
        glBindTexture(GL_TEXTURE_2D, self.tex);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }

    /// Every copy of the texture the table lists, dead ones included.
    fn copies(&self) -> Vec<CopyInfo> {
        table71::texture_copies().into_iter().filter(|c| c.base_gpu == u64::from(self.base)).collect()
    }
}

/// `texels` tiled into level 0 of the copy at `gpu`.
fn store_level0(gpu: u32, texels: &[u8]) {
    let layout = texture71::layout(T as u32, T as u32, 7, 4, 1).unwrap();
    let s0 = layout.slices[0];
    let mut image = gpu_read(gpu + s0.offset, s0.size as usize);
    let mut texels = texels.to_vec();
    let b: [i32; 5] = [0, T as i32, 0, T as i32, 1 << 16];
    // SAFETY: the level's bytes and a raster buffer of T rows of T texels.
    unsafe {
        v3d71_table_rig::v3d_store_tiled_image(
            image.as_mut_ptr() as *mut c_void,
            s0.stride,
            texels.as_mut_ptr() as *mut c_void,
            (T * 4) as u32,
            s0.tiling as i32,
            4,
            s0.padded_height,
            b.as_ptr() as *const c_void,
        )
    };
    gpu_write(gpu + s0.offset, &image);
}

/// Level 0 of the copy at `gpu`, untiled.
fn level0(gpu: u32) -> Vec<u8> {
    let layout = texture71::layout(T as u32, T as u32, 7, 4, 1).unwrap();
    let mut image = gpu_read(gpu, layout.size as usize);
    let s0 = layout.slices[0];
    let mut back = vec![0u8; T * T * 4];
    let b: [i32; 5] = [0, T as i32, 0, T as i32, 1 << 16];
    // SAFETY: the level's bytes and a raster buffer of T rows of T texels.
    unsafe {
        v3d71_table_rig::v3d_load_tiled_image(
            back.as_mut_ptr() as *mut c_void,
            (T * 4) as u32,
            image.as_mut_ptr().add(s0.offset as usize) as *mut c_void,
            s0.stride,
            s0.tiling as i32,
            4,
            s0.padded_height,
            b.as_ptr() as *const c_void,
        )
    };
    back
}

fn no_errors(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{what}: {:?}", logs_with(REFUSAL_PREFIX));
}

#[test]
fn a_render_target_is_tiled_once_for_its_chain_and_its_sample() {
    let _g = Gl::new();
    // SAFETY: the context is current.
    let s = unsafe { Scene::new() };

    for (frame, n) in [(1usize, 0x21u8), (2, 0x42)] {
        // SAFETY: as above.
        unsafe { s.render_and_generate(n) };
        no_errors("the render and its chain");
        assert_eq!(tfu_jobs().len(), frame, "the TFU made this chain: {:?}", log_lines());
        let made = s.copies();
        let live: Vec<_> = made.iter().filter(|c| !c.dead).collect();
        assert_eq!(live.len(), 1, "frame {frame}: {made:?}");
        assert!(live[0].chain);
        let gpu = live[0].gpu;

        // SAFETY: as above.
        unsafe { s.sample() };
        no_errors("the sampling draw");
        /* no second tiled copy: the draw found the one the chain is in */
        assert_eq!(s.copies(), made, "frame {frame}: the sample tiled level 0 again");
        assert_eq!(level0(gpu), rendered(n), "frame {frame}: the copy holds this render's texels");

        // SAFETY: as above.
        unsafe { glFinish() };
        no_errors("glFinish");
        assert_eq!(table71::sampled_by(table71_kicks()), Some(vec![gpu]), "frame {frame}: the job samples it");
    }
}

/// The number of the last job submitted, as `table71::sampled_by` counts.
fn table71_kicks() -> u32 {
    v3d71_table_rig::kicks().len() as u32
}
