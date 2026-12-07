// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! HOST-ONLY. The four `ResourceError` rows of the Pi 4 at b1b5b845
//! (`dEQP-GLES3.functional.shaders.texture_functions.texturesize.
//! {sampler2dshadow,samplercubeshadow}_{fragment,vertex}`, images S32c1-S32c4,
//! tools/cts/log/2026-11-pi4-gles3-b1b5b845-s32c/) said "Failed to allocate
//! texture, got GL_OUT_OF_MEMORY.: 'TexStorageXD'".
//!
//! TexStorage was not what ran out. No path of src/gl/texture.rs raises
//! GL_OUT_OF_MEMORY for these sizes: the V3D back end refused the *previous*
//! draw (RET16_OF_32, -ENOTSUP, a size-only look-up of a DEPTH_COMPONENT32F
//! texture), glDrawArrays left GL error 0x505 (GL_OUT_OF_MEMORY is what the
//! GL core reports for a recorded-nothing draw) and dEQP's error check after
//! the next glTexStorage2D read it. Already fixed by 080240bc7 ("v3d: a unit
//! only textureSize reads takes a 32-bit texture without the return-width
//! refusal", plan #380), whose test is es3_shadow_texsize_v3d.rs. This file
//! pins the dEQP order: size-only draw, then glTexStorage2D of large
//! many-level depth textures, with no GL error at either step. It reuses
//! that file's rig.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_oom_shadow_texsize_v3d
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", feature = "host-test", not(feature = "report-es2")))]
// The rig it reuses (es3_shadow_texsize_v3d.rs) drives the 4.2 table, which a
// gpu-v3d71 build does not have.
#![cfg(not(feature = "gpu-v3d71"))]

#[allow(dead_code)]
#[path = "es3_shadow_texsize_v3d.rs"]
mod base;

use base::*;
use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;

/// glTexStorage2D of `levels` levels of a depth texture, as dEQP's
/// texturesize cases allocate it: the GL error.
fn tex_storage(target: GLenum, fmt: GLenum, levels: GLsizei, w: GLsizei, h: GLsizei) -> GLenum {
    let mut t = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
        glTexStorage2D(target, levels, fmt, w, h);
    }
    let e = err();
    // SAFETY: plain GL call.
    unsafe { glDeleteTextures(1, &t) };
    e
}

fn storage_cases() {
    for fmt in [GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT32F, GL_DEPTH24_STENCIL8] {
        for (w, levels) in [(256, 9), (1024, 11), (2048, 12)] {
            assert_eq!(tex_storage(GL_TEXTURE_2D, fmt, levels, w, w), GL_NO_ERROR, "2D {fmt:#x} {w} x{levels}");
        }
        for (w, levels) in [(256, 9), (1024, 11)] {
            assert_eq!(tex_storage(GL_TEXTURE_CUBE_MAP, fmt, levels, w, w), GL_NO_ERROR, "cube {fmt:#x} {w} x{levels}");
        }
    }
}

/// The draw of each of the four cases, then the next case's TexStorage: no
/// GL error in between (the sticky 0x505 was the "OUT_OF_MEMORY").
#[test]
fn size_only_shadow_draw_leaves_no_error_for_the_next_tex_storage() {
    for (sampler, target, w, h, vertex) in [
        ("sampler2DShadow", GL_TEXTURE_2D, 8, 4, false),
        ("sampler2DShadow", GL_TEXTURE_2D, 8, 4, true),
        ("samplerCubeShadow", GL_TEXTURE_CUBE_MAP, 4, 4, false),
        ("samplerCubeShadow", GL_TEXTURE_CUBE_MAP, 4, 4, true),
    ] {
        let _g = rig();
        let t = depth_texture(target, w, h);
        let p = if vertex { program(&size_vs(sampler), PASS_FS) } else { program(VS, &size_fs(sampler)) };
        assert_eq!(draw_triangle(), GL_NO_ERROR, "{sampler} vs={vertex}: {:?}", log_lines());
        assert!(!log_lines().iter().any(|l| l.contains("refused")), "{sampler} vs={vertex}: {:?}", log_lines());
        assert_eq!(err(), GL_NO_ERROR, "{sampler} vs={vertex}: no error left over");
        storage_cases();
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteProgram(p);
            glDeleteTextures(1, &t);
        }
    }
}

/// TexStorage alone, at the sizes of the cases: never GL_OUT_OF_MEMORY.
#[test]
fn depth_tex_storage_of_large_many_level_textures_is_accepted() {
    let _g = rig();
    storage_cases();
}
