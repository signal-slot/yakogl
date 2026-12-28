// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the library reports on a G31 (arch 7, over the mock OSAL) is what
//! src/mali/jm/ draws (issue #34284): the bring-up installs arch 7's table
//! (`mali::backend::jm_table`) and the facts beside it, over the installed
//! one (pf_deqp's instrument has wrapped it by then), so an ES 3.0 context
//! is told of four draw buffers, no samples and no 4x config, where arch 10's
//! table reports each. An instanced draw is one draw of jm/, whatever its
//! divisors, and an occlusion query counts it. Every sized texture format of
//! ES 3.0 is stored, and a texture of each colour-renderable one is an
//! attachment. No mipmap chain is drawn by the
//! GPU: the table has no `generate_mipmap` entry, so glGenerateMipmap is the
//! GL core's CPU filter, and arch 10's entry called all the same answers 0
//! under `mipmap::NOT_ARCH10` (src/mali/mipmap.rs). When jm/ gains one of
//! these, its table and this test change together.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_caps`
#![cfg(not(feature = "report-es2"))]

use std::ffi::CStr;

use yakogl::backend::{
    rt_format_drawable, yakogl_draws_refused, GlesTextureBind, GLES_SURF_INT_FIRST, GLES_SURF_INT_LAST,
    GLES_SURF_RGB10_A2, GLES_SURF_RGBA8888, GLES_SURF_SRGB8_A8, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D,
    GLES_WRAP_CLAMP_TO_EDGE,
};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArraysInstanced;
use yakogl::gl::egl::{eglChooseConfig, eglGetDisplay, eglTerminate};
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::{glBeginQuery, glEndQuery, glGenQueries, glGetQueryObjectuiv};
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glCheckFramebufferStatus, glDeleteFramebuffers, glFramebufferTextureLayer, glGenFramebuffers,
};
use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::{glGetError, glGetIntegerv, glGetString};
use yakogl::gl::texture::{
    glBindTexture, glCompressedTexImage2D, glDeleteTextures, glGenTextures, glGenerateMipmap, glTexImage2D,
    glTexStorage2D, glTexStorage3D,
};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribDivisor, glVertexAttribPointer};
use yakogl::mali::backend::mipmap;
use yakogl_mali_panfrost::gl_tri::{self, GlScene};
use yakogl_mali_panfrost::{instrument, mock_g31};

/// The depth formats of [`FORMATS`].
const DEPTH: [GLenum; 5] =
    [GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT32F, GL_DEPTH24_STENCIL8, GL_DEPTH32F_STENCIL8];

/// The sized internal formats of ES 3.0.6 tables 3.13 and 3.14.
const FORMATS: [GLenum; 54] = [
    GL_R8,
    GL_R8_SNORM,
    GL_RG8,
    GL_RG8_SNORM,
    GL_RGB8,
    GL_RGB8_SNORM,
    GL_RGB565,
    GL_RGBA4,
    GL_RGB5_A1,
    GL_RGBA8,
    GL_RGBA8_SNORM,
    GL_RGB10_A2,
    GL_RGB10_A2UI,
    GL_SRGB8,
    GL_SRGB8_ALPHA8,
    GL_R16F,
    GL_RG16F,
    GL_RGB16F,
    GL_RGBA16F,
    GL_R32F,
    GL_RG32F,
    GL_RGB32F,
    GL_RGBA32F,
    GL_R11F_G11F_B10F,
    GL_RGB9_E5,
    GL_R8I,
    GL_R8UI,
    GL_R16I,
    GL_R16UI,
    GL_R32I,
    GL_R32UI,
    GL_RG8I,
    GL_RG8UI,
    GL_RG16I,
    GL_RG16UI,
    GL_RG32I,
    GL_RG32UI,
    GL_RGB8I,
    GL_RGB8UI,
    GL_RGB16I,
    GL_RGB16UI,
    GL_RGB32I,
    GL_RGB32UI,
    GL_RGBA8I,
    GL_RGBA8UI,
    GL_RGBA16I,
    GL_RGBA16UI,
    GL_RGBA32I,
    GL_RGBA32UI,
    GL_DEPTH_COMPONENT16,
    GL_DEPTH_COMPONENT24,
    GL_DEPTH_COMPONENT32F,
    GL_DEPTH24_STENCIL8,
    GL_DEPTH32F_STENCIL8,
];

/// Those of [`FORMATS`] that are texture formats only (ES 3.0.6 table 3.13);
/// R16F, RG16F, RGB16F and RGBA16F are colour-renderable by
/// GL_EXT_color_buffer_half_float.
const NOT_RENDERABLE: [GLenum; 17] = [
    GL_R8_SNORM,
    GL_RG8_SNORM,
    GL_RGB8_SNORM,
    GL_RGBA8_SNORM,
    GL_SRGB8,
    GL_R32F,
    GL_RG32F,
    GL_RGB32F,
    GL_RGBA32F,
    GL_R11F_G11F_B10F,
    GL_RGB9_E5,
    GL_RGB8I,
    GL_RGB8UI,
    GL_RGB16I,
    GL_RGB16UI,
    GL_RGB32I,
    GL_RGB32UI,
];

fn geti(p: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: a plain GL query of one integer.
    unsafe { glGetIntegerv(p, &mut v) };
    v
}

fn table() -> *const yakogl::backend::YakoglBackend {
    // SAFETY: the one test of this binary runs on one thread.
    unsafe { yakogl::backend::g_backend }
}

#[test]
fn a_g31_reports_what_the_job_manager_path_draws() {
    mock_g31::install();
    // SAFETY: single-threaded, before the first EGL or GL call, once.
    unsafe { instrument::install_backend() };
    let wrapped = table();
    /* EGL, a context, a program of attributes 0 and 1, one frame */
    gl_tri::run(GlScene::PfTri).expect("the triangle runs");
    // SAFETY: both are the installed tables, live statics.
    let (jm, base) = unsafe { (&*table(), &*wrapped) };
    assert!(!core::ptr::eq(jm, base), "the bring-up installs arch 7's table");
    assert_eq!(jm.draw.map(|f| f as usize), base.draw.map(|f| f as usize), "with the instrument's draw");
    assert!(base.generate_mipmap.is_some() && base.return_mipmap_chain.is_some(), "arch 10 draws a mipmap chain");
    assert!(jm.generate_mipmap.is_none() && jm.return_mipmap_chain.is_none(), "which jm/ does not");

    // SAFETY: plain GL and EGL calls on the thread the context is current on.
    unsafe {
        let version = CStr::from_ptr(glGetString(GL_VERSION).cast()).to_string_lossy();
        assert!(version.starts_with("OpenGL ES 3.0"), "{version}");
        assert_eq!(geti(GL_MAX_DRAW_BUFFERS), 4);
        assert_eq!(geti(GL_MAX_COLOR_ATTACHMENTS), 4);
        assert_eq!(geti(GL_MAX_SAMPLES), 1);
        assert_eq!(glGetError(), GL_NO_ERROR);

        assert!(rt_format_drawable(GLES_SURF_RGBA8888));
        assert!(rt_format_drawable(GLES_SURF_SRGB8_A8), "which arch 10 does not render");
        assert!((GLES_SURF_INT_FIRST..=GLES_SURF_INT_LAST).all(rt_format_drawable), "every integer surface");
        assert!(rt_format_drawable(GLES_SURF_RGB10_A2));

        /* every sized format ES 3.0 requires has a storage class jm/ samples
         * (`gpu::mali::SAMPLED_TEXFMTS_JM`), whatever the target */
        for f in FORMATS {
            for target in [GL_TEXTURE_2D, GL_TEXTURE_CUBE_MAP, GL_TEXTURE_2D_ARRAY, GL_TEXTURE_3D] {
                let mut t = 0;
                glGenTextures(1, &mut t);
                glBindTexture(target, t);
                match target {
                    GL_TEXTURE_2D | GL_TEXTURE_CUBE_MAP => glTexStorage2D(target, 3, f, 12, 12),
                    /* a depth format has no 3D texture (ES 3.0.6 3.8.4) */
                    GL_TEXTURE_3D if DEPTH.contains(&f) => {}
                    _ => glTexStorage3D(target, 3, f, 12, 12, 5),
                }
                assert_eq!(glGetError(), GL_NO_ERROR, "format {f:#x}, target {target:#x}");
                glDeleteTextures(1, &t);
            }
        }
        /* a texture of every colour-renderable format of ES 3.0.6 table 3.13
         * is an attachment, at any level and layer, and no other format's */
        for f in FORMATS {
            if DEPTH.contains(&f) {
                continue;
            }
            let (mut t, mut fb) = (0, 0);
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D_ARRAY, t);
            glTexStorage3D(GL_TEXTURE_2D_ARRAY, 3, f, 12, 12, 5);
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            for (level, layer) in [(0, 0), (2, 3)] {
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, level, layer);
                let complete = glCheckFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE;
                assert_eq!(complete, !NOT_RENDERABLE.contains(&f), "format {f:#x}, level {level}, layer {layer}");
            }
            glDeleteFramebuffers(1, &fb);
            glDeleteTextures(1, &t);
            assert_eq!(glGetError(), GL_NO_ERROR, "format {f:#x}");
        }
        for f in [
            GL_COMPRESSED_R11_EAC,
            GL_COMPRESSED_SIGNED_R11_EAC,
            GL_COMPRESSED_RG11_EAC,
            GL_COMPRESSED_SIGNED_RG11_EAC,
            GL_COMPRESSED_RGB8_ETC2,
            GL_COMPRESSED_SRGB8_ETC2,
            GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2,
            GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2,
            GL_COMPRESSED_RGBA8_ETC2_EAC,
            GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC,
        ] {
            let mut t = 0;
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            /* one image of 3 x 3 blocks, 16 bytes a block at the most */
            let bytes = match f {
                GL_COMPRESSED_RG11_EAC
                | GL_COMPRESSED_SIGNED_RG11_EAC
                | GL_COMPRESSED_RGBA8_ETC2_EAC
                | GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC => 144,
                _ => 72,
            };
            let blocks = [0u8; 144];
            glCompressedTexImage2D(GL_TEXTURE_2D, 0, f, 12, 12, 0, bytes, blocks.as_ptr().cast());
            assert_eq!(glGetError(), GL_NO_ERROR, "blocks {f:#x}");
            glDeleteTextures(1, &t);
        }

        let dpy = eglGetDisplay(core::ptr::null_mut());
        let (mut cfg, mut n) = (core::ptr::null_mut(), -1);
        assert_ne!(eglChooseConfig(dpy, [EGL_SAMPLES, 4, EGL_NONE].as_ptr(), &mut cfg, 1, &mut n), 0);
        assert_eq!(n, 0, "no 4x config");

        /* the triangle's program is still current; the arrays are fresh:
         * colours advance every second instance */
        let pos = yakogl_mali_panfrost::tri::POSITIONS;
        let col = [[1.0f32, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]];
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, pos.as_ptr().cast());
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, col.as_ptr().cast());
        let refused = yakogl_draws_refused();
        for divisor in [1, 2, 3] {
            glVertexAttribDivisor(1, divisor);
            glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2 * divisor as GLsizei);
            assert_eq!((glGetError(), yakogl_draws_refused() - refused), (GL_NO_ERROR, 0), "divisor {divisor}");
        }
        /* the mock runs no draw, so the counter keeps the 0 of its begin */
        for target in [GL_ANY_SAMPLES_PASSED, GL_ANY_SAMPLES_PASSED_CONSERVATIVE] {
            let (mut q, mut passed) = (0, 7);
            glGenQueries(1, &mut q);
            glBeginQuery(target, q);
            glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
            glEndQuery(target);
            glGetQueryObjectuiv(q, GL_QUERY_RESULT, &mut passed);
            assert_eq!((glGetError(), yakogl_draws_refused() - refused, passed), (GL_NO_ERROR, 0, 0), "{target:#x}");
        }

        /* glGenerateMipmap is the GL core's CPU filter: the Mali is not
         * asked, so it counts no chain, drawn or left */
        let chains = mipmap::mip_chains();
        let not_arch10 = || {
            let k = mipmap::REFUSALS.iter().position(|r| *r == mipmap::NOT_ARCH10).expect("a cause of REFUSALS");
            mipmap::refusals()[k]
        };
        let left = not_arch10();
        let mut t = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let texels = [0x80u8; 32 * 32 * 4];
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 32, 32, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(glGetError(), GL_NO_ERROR, "glGenerateMipmap");
        assert_eq!(mipmap::mip_chains(), chains, "the chain is not offered to the Mali");
        glDeleteTextures(1, &t);
        /* arch 10's entry, reached by a table that kept it, takes no chain on
         * this GPU, whatever the binding: 0 is the CPU filter, counted under
         * its own name and under no other */
        let bind = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            type_: GLES_TEXTYPE_2D,
            layers: 1,
            base_gpu: 0x10_0000,
            width: 32,
            height: 32,
            stride_texels: 32,
            bytes: 2 * 32 * 32 * 4,
            linear_filter: 1,
            min_linear: 1,
            mip_filter: 1,
            mip_levels: 6,
            wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
            wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
            ..GlesTextureBind::ZERO
        };
        assert_eq!(mipmap::mali_generate_mipmap(&bind, 6), 0, "the CPU filter's");
        assert_eq!(not_arch10(), left + 1, "counted under '{}'", mipmap::NOT_ARCH10);
        assert_eq!(mipmap::mip_chains(), (chains.0, chains.1 + 1), "and under nothing else");
        assert_eq!((glGetError(), yakogl_draws_refused() - refused), (GL_NO_ERROR, 0));

        glUseProgram(0);
        assert_ne!(eglTerminate(dpy), 0);
    }
    /* eglTerminate leaves the GPU up for the next eglInitialize */
    yakogl::backend::shutdown();
    assert!(core::ptr::eq(table(), wrapped), "the shutdown puts the table back");
}
