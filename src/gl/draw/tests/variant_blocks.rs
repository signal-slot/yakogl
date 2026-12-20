// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A program's blend, sampler-state and 128-bit plane variants live in heap
//! blocks taken by the first draw that needs one ([`VarSlots`], issue
//! #30166), not in the draw path's static: a program that never needs one
//! takes none, and a program's deletion gives its blocks back.

use super::*;

/// The draw path's static holds no variant by value: 2 x 512 program slots
/// of 32,008 bytes each made it 32.8 MB in the Vivante build, starving the
/// application of RAM on a 256 MiB board.
#[test]
fn a_program_slot_holds_no_shader_variant_inline() {
    let (pg, st) = (core::mem::size_of::<ProgGpu>(), core::mem::size_of::<DrawState>());
    assert!(pg < 1024, "ProgGpu is {pg} bytes");
    assert!(st < 1 << 20, "DrawState is {st} bytes");
}

/// A program drawn with blending off and no texture asks for no variant:
/// it takes no block, before and after its deletion.
#[test]
fn a_program_that_needs_no_variant_takes_no_block() {
    let gl = Gl::new(16, 16);
    let blocks = live_shader_variant_blocks();
    let prog = basic(&gl);
    draw_tri(&gl);
    draw_tri(&gl);
    assert_eq!(live_shader_variant_blocks(), blocks, "no variant, no block");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(prog);
    }
    assert_eq!(live_shader_variant_blocks(), blocks);
}

/// The PowerVR lowers blending into the fragment shader: the program's
/// first blended draw takes the blend variants' block, a second draw takes
/// no other, and the program's deletion gives it back.
#[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))]
#[test]
fn a_blend_variant_takes_a_block_until_the_program_goes() {
    let gl = Gl::new(16, 16);
    let blocks = live_shader_variant_blocks();
    let prog = basic(&gl);
    let own = draw_tri(&gl).draw.fs_usc_gpu;
    assert_eq!(live_shader_variant_blocks(), blocks, "blending off: no variant");
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    }
    let d = draw_tri(&gl);
    assert_ne!(d.draw.fs_usc_gpu, own, "the blend variant is drawn");
    assert_eq!(live_shader_variant_blocks(), blocks + 1, "the first variant takes the block");
    // SAFETY: plain GL call.
    unsafe { glBlendFunc(GL_ONE, GL_ONE) };
    draw_tri(&gl);
    assert_eq!(live_shader_variant_blocks(), blocks + 1, "a second key, the same block");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(prog);
    }
    assert_eq!(live_shader_variant_blocks(), blocks, "the program's deletion gives it back");
}

/// A sampler-state variant (the PowerVR's switch-off program for a texture
/// without a mipmap filter) takes the sampler-state variants' block; the
/// program's deletion gives it back with the variant's code.
#[cfg(all(feature = "shaderc-online", feature = "gpu-powervr"))]
#[test]
fn a_sampler_state_variant_takes_a_block_until_the_program_goes() {
    const VS: &str = "attribute vec4 p; varying vec2 uv; void main(){ uv = p.xy; gl_Position = p; }";
    const FS: &str = "precision mediump float; uniform sampler2D s; varying vec2 uv; \
                      void main(){ gl_FragColor = texture2D(s, uv); }";
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    let blocks = live_shader_variant_blocks();
    let prog = online_program(VS, FS);
    let t = mipmapped_texture(0, GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR);
    let own = draw_tri(&gl).draw.fs_usc_gpu;
    assert_eq!(live_shader_variant_blocks(), blocks, "a mipmap filter: the program's own shaders");
    set_filters(t, 0, GL_LINEAR, GL_LINEAR);
    let d = draw_tri(&gl);
    assert_ne!(d.draw.fs_usc_gpu, own, "no mipmap filter: the variant is drawn");
    assert_eq!(prog_gpu(&gl, prog).lod_var.iter().filter(|v| v.used && !v.missing).count(), 1);
    assert_eq!(live_shader_variant_blocks(), blocks + 1, "the first variant takes the block");
    gl.mem_events();
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(prog);
    }
    assert_eq!(live_shader_variant_blocks(), blocks, "the program's deletion gives it back");
    assert!(frees(&gl.mem_events()).contains(&d.draw.fs_usc_gpu), "and the variant's code");
    assert!(prog_gpu(&gl, prog).lod_var.is_empty(), "no slot left");
}

/// A 128-bit plane variant (GC7000) takes the plane variants' block; the
/// program's deletion gives it back with the variant's code.
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante", not(feature = "report-es2")))]
#[test]
fn a_plane_variant_takes_a_block_until_the_program_goes() {
    const VS: &str = "#version 300 es\nin vec4 p;\nout vec2 uv;\nvoid main() { uv = p.xy; gl_Position = p; }\n";
    const FS: &str = "#version 300 es\nprecision highp float;\nuniform highp usampler2D s;\nin vec2 uv;\n\
                      out uvec4 o;\nvoid main() { o = texture(s, uv); }\n";
    struct Mask;
    impl Drop for Mask {
        fn drop(&mut self) {
            crate::backend::TEST_EXTRA_SAMPLED.store(0, Ordering::Relaxed);
        }
    }
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    let _mask = Mask;
    crate::backend::TEST_EXTRA_SAMPLED.store(gles_texfmt_bit(GLES_TEXFMT_RGBA32UI), Ordering::Relaxed);
    let blocks = live_shader_variant_blocks();
    let prog = online_program(VS, FS);
    let _narrow = super::wide128_variants::uint_texture(&gl, GL_RGBA8UI);
    draw_tri(&gl);
    assert_eq!(live_shader_variant_blocks(), blocks, "RGBA8UI is one plane: no variant");
    let _wide = super::wide128_variants::uint_texture(&gl, GL_RGBA32UI);
    let d = draw_tri(&gl);
    assert_eq!(prog_gpu(&gl, prog).w128_var.iter().filter(|v| v.used && !v.missing).count(), 1);
    assert_eq!(live_shader_variant_blocks(), blocks + 1, "the first variant takes the block");
    gl.mem_events();
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(prog);
    }
    assert_eq!(live_shader_variant_blocks(), blocks, "the program's deletion gives it back");
    assert!(frees(&gl.mem_events()).contains(&d.draw.fs_usc_gpu), "and the variant's code");
    assert!(prog_gpu(&gl, prog).w128_var.is_empty(), "no slot left");
}
