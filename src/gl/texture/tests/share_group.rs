// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! what texture.rs keeps for a texture beside its record: the share group's,
//! as the texture is (ES 3.0 2.6.1), so every context of the group reads it.

use super::*;
use crate::backend::GLES_SURF_RGBA8888;
use crate::gl::context::{gl_context_create_for_surface, gl_context_destroy, gl_context_set_current, MAX_CONTEXTS};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};

/// A second context in the share group of the `TestGl` one, current while it
/// lives. Dropping it destroys it and makes the `TestGl` context current
/// again. Declare it after the `TestGl` guard.
struct Sharer {
    ctx: *mut GlContext,
    restore: *mut GlContext,
    surface: OsalGpuMem,
}

impl Sharer {
    /// `None` in a build with one context (`YAKOGL_MAX_CONTEXTS=1`).
    fn new(gl: &TestGl) -> Option<Sharer> {
        if MAX_CONTEXTS < 2 {
            return None;
        }
        let restore = gl.ctx() as *mut GlContext;
        let mut surface = OsalGpuMem::ZERO;
        assert_eq!(osal::gpu_alloc(heap_data(), 4 * 4 * 4, OSAL_MEM_DATA, &mut surface), 0);
        // SAFETY: a live surface; tests are serialised by the TestGl guard.
        let ctx = unsafe { gl_context_create_for_surface(&mut surface, 4, 4, GLES_SURF_RGBA8888, 0, gl.ctx().group) };
        assert!(!ctx.is_null());
        Some(Sharer { ctx, restore, surface })
    }

    fn get(&self) -> &GlContext {
        // SAFETY: the context lives until drop; tests are single-threaded.
        unsafe { &*self.ctx }
    }
}

impl Drop for Sharer {
    fn drop(&mut self) {
        // SAFETY: the context made in `new`; `restore` outlives this guard.
        unsafe {
            gl_context_destroy(self.ctx);
            gl_context_set_current(self.restore);
        }
        osal::gpu_free(&mut self.surface);
    }
}

/// GL_EXT_texture_sRGB_decode exposed while it lives (the `host-test` knob).
#[cfg(feature = "host-test")]
struct SrgbDecodeExposed;

#[cfg(feature = "host-test")]
impl SrgbDecodeExposed {
    fn new() -> Self {
        SRGB_DECODE_FORCED.store(true, core::sync::atomic::Ordering::Relaxed);
        SrgbDecodeExposed
    }
}

#[cfg(feature = "host-test")]
impl Drop for SrgbDecodeExposed {
    fn drop(&mut self) {
        SRGB_DECODE_FORCED.store(false, core::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(feature = "host-test")]
fn srgb_decode() -> GLenum {
    let mut v: GLint = -1;
    // SAFETY: room for one value.
    unsafe { glGetTexParameteriv(GL_TEXTURE_2D, GL_TEXTURE_SRGB_DECODE_EXT, &mut v) };
    v as GLenum
}

#[cfg(feature = "host-test")]
#[test]
fn srgb_decode_is_the_textures_in_every_context_of_its_group() {
    let gl = TestGl::new(4, 4);
    let _exposed = SrgbDecodeExposed::new();
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_SRGB_DECODE_EXT, GL_SKIP_DECODE_EXT as GLint) };
    assert_eq!(srgb_decode(), GL_SKIP_DECODE_EXT);
    {
        let Some(_other) = Sharer::new(&gl) else { return };
        // SAFETY: plain GL calls.
        unsafe { glBindTexture(GL_TEXTURE_2D, name) };
        assert_eq!(srgb_decode(), GL_SKIP_DECODE_EXT, "set by the other context of the group");
        assert_eq!(srgb_decode_bound_2d(0), GL_SKIP_DECODE_EXT, "and a draw of this context reads it");
        // SAFETY: plain GL call.
        unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_SRGB_DECODE_EXT, GL_DECODE_EXT as GLint) };
    }
    assert_eq!(srgb_decode(), GL_DECODE_EXT, "and the first context reads what the second set");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn the_layer_a_depth_plane_holds_is_the_textures_in_every_context_of_its_group() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let ti = name as usize;
    /* a draw of the first context rendered depth into layer 3 */
    stamp_depth_layer(gl.ctx(), &GlAttachment { type_: GL_TEXTURE, name, level: 0, layer: 3 });
    assert_eq!(depth_layer(gl.ctx(), ti), 3);
    {
        let Some(other) = Sharer::new(&gl) else { return };
        assert_eq!(depth_layer(other.get(), ti), 3, "the plane is the texture's, whichever context drew");
        stamp_depth_layer(other.get(), &GlAttachment { type_: GL_TEXTURE, name, level: 0, layer: 1 });
    }
    assert_eq!(depth_layer(gl.ctx(), ti), 1);
    assert_eq!(gl.error(), GL_NO_ERROR);
}
