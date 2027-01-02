// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Where frames into the slices of a narrow 3D texture are written, and where
//! the next frame's preload reads them: each slice at an address of its own
//! on 64 bytes, with room for its rows before the next one. On the Mali-G31 a
//! preload from a slice 32 bytes into a row was a DATA_INVALID_FAULT (issue
//! #37636).
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_volume_slice`
#![cfg(not(feature = "report-es2"))]

use std::ptr::{null, null_mut};

use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::mali::genxml::v7::{
    Draw, FragmentJob, FragmentJobPayload, FramebufferParameters, RgbRenderTarget, SurfaceWithStride, Texture,
};
use yakogl_mali_panfrost::mock_g31;

fn bytes_at<const N: usize>(at: u64) -> [u8; N] {
    mock_g31::with(|m| {
        let (gpu, mem, _) = m
            .bufs
            .iter()
            .find(|(gpu, mem, _)| at >= *gpu && at - gpu + N as u64 <= mem.len() as u64)
            .unwrap_or_else(|| panic!("no buffer holds {N} bytes at {at:#x}"));
        mem[(at - gpu) as usize..][..N].try_into().unwrap()
    })
}

/// An address and a row stride.
type Image = (u64, u32);

/// The last frame's first `n` colour targets, as it writes them and as its
/// preload reads them (none when it starts from a clear).
fn targets(n: u64) -> (Vec<Image>, Option<Vec<Image>>) {
    let job = mock_g31::with(|m| m.kicks.last().expect("a kick").fragment);
    let tagged = FragmentJobPayload::unpack(&bytes_at(job + FragmentJob::PAYLOAD_OFFSET as u64)).unwrap().framebuffer;
    let fbd = tagged & !63;
    let first = fbd + 128 + if tagged & 2 != 0 { 64 } else { 0 };
    let written = (0..n).map(|k| {
        let t = RgbRenderTarget::unpack(&bytes_at(first + k * RgbRenderTarget::LENGTH as u64)).unwrap();
        (t.writeback_buffer.base, t.writeback_buffer.row_stride)
    });
    let dcds = FramebufferParameters::unpack(&bytes_at(fbd)).unwrap().frame_shader_dcds;
    let read = (dcds != 0).then(|| {
        let textures = Draw::unpack(&bytes_at(dcds)).unwrap().textures;
        let image = |k: u64| {
            let t = Texture::unpack(&bytes_at(textures + k * Texture::LENGTH as u64)).unwrap();
            let s = SurfaceWithStride::unpack(&bytes_at(t.surfaces)).unwrap();
            (s.pointer, s.row_stride as u32)
        };
        (0..n).map(image).collect()
    });
    (written.collect(), read)
}

/// A frame from a clear, then one from the old images with a part clear,
/// which is a quad: where the slices are.
unsafe fn two_frames(n: u64, what: &str) -> Vec<Image> {
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
    glDisable(GL_SCISSOR_TEST);
    glClear(GL_COLOR_BUFFER_BIT);
    glFinish();
    assert_eq!(glGetError(), GL_NO_ERROR, "{what}");
    let (cleared, none) = targets(n);
    assert!(none.is_none(), "{what}: a frame that starts from a clear loads nothing");
    glEnable(GL_SCISSOR_TEST);
    glScissor(1, 1, 2, 2);
    glClear(GL_COLOR_BUFFER_BIT);
    glFinish();
    assert_eq!(glGetError(), GL_NO_ERROR, "{what}: from the old image");
    assert_eq!(targets(n), (cleared.clone(), Some(cleared.clone())), "{what}: read back and written");
    cleared
}

#[test]
fn a_slice_is_written_and_read_back_at_its_own_address() {
    const SLICES: i32 = 16;
    const ROWS: i32 = 6;
    // SAFETY: EGL's and GL's calls on this thread, their pointers live.
    unsafe {
        mock_g31::install();
        let dpy = eglGetDisplay(null_mut());
        assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
        let attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let (mut cfg, mut n) = (null_mut(), 0);
        assert!(eglChooseConfig(dpy, attribs.as_ptr(), &mut cfg, 1, &mut n) == 1 && n == 1);
        let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
        let ctx = eglCreateContext(dpy, cfg, null_mut(), [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE].as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surf, surf, ctx), 1);
        let mut fbo = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for (name, w, inner, format, ty, bytes) in [
            ("RGBA8, 8 wide", 8, GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
            ("RGBA8, 5 wide", 5, GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
            ("R8, 8 wide", 8, GL_R8, GL_RED, GL_UNSIGNED_BYTE, 1),
            ("RGBA16F, 8 wide", 8, GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, 8),
            ("RGBA16F, 4 wide", 4, GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, 8),
        ] {
            let mut t = 0;
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_3D, t);
            glTexImage3D(GL_TEXTURE_3D, 0, inner as i32, w, ROWS, SLICES, 0, format, ty, null());
            let mut slices = Vec::new();
            for z in 0..SLICES {
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 0, z);
                let at = two_frames(1, &format!("{name}, slice {z}"))[0];
                assert!(
                    at.0.is_multiple_of(64) && at.1.is_multiple_of(64),
                    "{name}: slice {z} at {:#x}, {} bytes a row",
                    at.0,
                    at.1
                );
                slices.push(at);
            }
            /* no byte belongs to two slices */
            let rows = |&(base, stride): &(u64, u32)| {
                (0..ROWS as u64).map(move |y| base + y * u64::from(stride)).collect::<Vec<_>>()
            };
            let mut all: Vec<u64> = slices.iter().flat_map(rows).collect();
            all.sort_unstable();
            assert!(all.windows(2).all(|p| p[1] - p[0] >= (w * bytes) as u64), "{name}: slices lie over one another");

            /* two slices at once, as two targets */
            glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1].as_ptr());
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 0, 2);
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + 1, t, 0, 5);
            assert_eq!(two_frames(2, name), [slices[2], slices[5]], "{name}: two targets");
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + 1, 0, 0, 0);
            glDrawBuffers(1, [GL_COLOR_ATTACHMENT0].as_ptr());
        }
    }
}
