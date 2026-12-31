// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `glGenerateMipmap` with GL_TEXTURE_BASE_LEVEL 2 on the V3D 7.1 table
//! (issue #34069). ES 3.0.6 3.8.10.5: the levels after the base level derive
//! from it, and every other level, the base level included, stays as it is.
//! The texture is a 16x16 GL_RGBA one (2D, then a cube) with one colour a
//! level.
//!
//! * Through the GL core: no TFU job is submitted (a chain is offered to the
//!   back end at base level 0 alone), levels 0 to 2 of the storage hold the
//!   uploaded colours and levels 3 and 4 follow level 2.
//! * The table asked directly with such a binding (src/v3d/table71tex.rs
//!   `try_generate`): the level its TFU job reads was tiled into the copy
//!   from the storage before the job. Only level 0 was, and the job read
//!   memory nobody had written.
//!
//! The OSAL is tests/v3d71_table_rig/mod.rs's mock, which records a TFU job
//! and runs none.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_genmip_base_level
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
#![cfg(all(
    feature = "gpu-v3d71",
    feature = "host-test",
    feature = "shaderc-online",
    not(feature = "report-es2") // no GL_TEXTURE_BASE_LEVEL there
))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{gpu_read, log_lines, rig, tfu_jobs, Rig};
use yakogl::backend::{self, MipChain, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, gl_context_create, gl_context_destroy, GlContext, GlTexture};
use yakogl::gl::draw::texture_bind_2d;
use yakogl::gl::state::glGetError;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::v3d::table71;
use yakogl::v3d::texture71;

const SIDE: usize = 16;
const LEVELS: usize = 5;
const BASE: usize = 2;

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
        let ctx = unsafe { gl_context_create(64, 64) };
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

/// The colour level `l` of face `f` is uploaded with.
fn colour(l: usize, f: usize) -> [u8; 4] {
    [40 + 40 * l as u8, 10 * f as u8, 200 - 30 * l as u8, 255]
}

fn faces(target: GLenum) -> usize {
    if target == GL_TEXTURE_CUBE_MAP {
        6
    } else {
        1
    }
}

/// A texture of `target` with every level uploaded and base level [`BASE`].
fn upload(target: GLenum) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls on the current context; the texels outlive each
    // upload.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
        for l in 0..LEVELS {
            let w = SIDE >> l;
            for f in 0..faces(target) {
                let image =
                    if target == GL_TEXTURE_CUBE_MAP { GL_TEXTURE_CUBE_MAP_POSITIVE_X + f as u32 } else { target };
                let texels = colour(l, f).repeat(w * w);
                let (w, p) = (w as GLsizei, texels.as_ptr() as *const c_void);
                glTexImage2D(image, l as GLint, GL_RGBA as GLint, w, w, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
            }
        }
        glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, BASE as GLint);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
    }
    name
}

fn texture(name: GLuint) -> &'static GlTexture {
    &context::current().expect("the context").objs_ref().textures[name as usize]
}

/// Level `l` of face `f` in the GL core's storage, rows packed.
fn stored(t: &GlTexture, l: usize, f: usize) -> Vec<u8> {
    let (w, pitch) = (SIDE >> l, t.level_pitch_at(l as u32) as usize);
    let at = t.mem.gpu as usize + t.level_off[l] as usize;
    (0..w).flat_map(|y| gpu_read((at + (f * w + y) * pitch * 4) as u32, w * 4)).collect()
}

#[test]
fn the_uploaded_levels_stay_and_the_later_ones_follow_the_base_level() {
    let _g = Gl::new();
    for target in [GL_TEXTURE_2D, GL_TEXTURE_CUBE_MAP] {
        let name = upload(target);
        // SAFETY: plain GL calls.
        unsafe {
            glGenerateMipmap(target);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        }
        assert_eq!(tfu_jobs().len(), 0, "{target:#x}: the TFU makes no chain that starts above level 0");
        for l in 0..LEVELS {
            for f in 0..faces(target) {
                let want = colour(l.min(BASE), f).repeat((SIDE >> l) * (SIDE >> l));
                assert_eq!(stored(texture(name), l, f), want, "{target:#x} level {l} face {f}");
            }
        }
        // SAFETY: a plain GL call.
        unsafe { glDeleteTextures(1, &name) };
    }
}

#[test]
fn a_tfu_job_asked_for_above_level_0_reads_a_level_that_was_written() {
    let _g = Gl::new();
    for target in [GL_TEXTURE_2D, GL_TEXTURE_CUBE_MAP] {
        let name = upload(target);
        let mut bind = texture_bind_2d(texture(name));
        let layers = faces(target);
        if target == GL_TEXTURE_CUBE_MAP {
            (bind.type_, bind.layers) = (GLES_TEXTYPE_CUBE, 6);
        }
        assert_eq!(usize::from(bind.base_level), BASE);
        let before = tfu_jobs().len();
        assert_eq!(backend::generate_mipmap(&bind, LEVELS as u32), MipChain::Whole, "{:?}", log_lines());
        let jobs = tfu_jobs().split_off(before);
        assert_eq!(jobs.len(), layers, "{target:#x}: one job a face");

        let copy = table71::texture_copies()
            .into_iter()
            .find(|c| !c.dead && c.chain && c.base_gpu == bind.base_gpu)
            .expect("the copy the chain is in");
        let layout = texture71::layout(SIDE as u32, SIDE as u32, LEVELS as u32, 4, layers as u32).unwrap();
        for (f, job) in jobs.iter().enumerate() {
            for l in 0..=BASE {
                let at = copy.gpu + layout.offset(l as u32, f as u32).unwrap();
                if l == BASE {
                    assert_eq!(job.iia, at, "{target:#x} face {f}: the job reads the base level");
                }
                let (w, s) = (SIDE >> l, layout.slices[l]);
                let mut tiled = gpu_read(at, (s.stride * s.padded_height) as usize);
                let mut back = vec![0u8; w * w * 4];
                let b: [i32; 5] = [0, w as i32, 0, w as i32, 1 << 16];
                // SAFETY: the level's bytes and a raster buffer of w rows of
                // w texels.
                unsafe {
                    v3d71_table_rig::v3d_load_tiled_image(
                        back.as_mut_ptr() as *mut c_void,
                        (w * 4) as u32,
                        tiled.as_mut_ptr() as *mut c_void,
                        s.stride,
                        s.tiling as i32,
                        4,
                        s.padded_height,
                        b.as_ptr() as *const c_void,
                    )
                };
                assert_eq!(back, colour(l, f).repeat(w * w), "{target:#x} face {f}: level {l} of the copy");
            }
        }
        // SAFETY: a plain GL call.
        unsafe { glDeleteTextures(1, &name) };
    }
}
