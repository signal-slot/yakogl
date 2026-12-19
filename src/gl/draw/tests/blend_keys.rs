// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! blend keys, colour mask, FS variants.

use super::*;

#[test]
fn blend_key_is_zero_without_blending_or_masking() {
    let gl = Gl::new(8, 8);
    assert_eq!(current_blend_key(gl.ctx()), 0);
    assert_eq!(disabled_channels(gl.ctx()), 0);
}

/// An integer colour target selects the variant that packs the integer
/// output for its layout, blending or not (ES 3.0 4.1.7), and keeps the
/// mask of its own channels; with every channel off it is the ISP's.
#[test]
fn an_integer_target_keys_its_layout_never_a_blend() {
    if crate::REPORT_ES2 {
        return;
    }
    let gl = Gl::new(8, 8);
    let mut rb: GLuint = 0;
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RG16I, 8, 8);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let rt = ShcIntRt { channels: 2, bits: 16, signed: true };
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_int_rt(rt), "no blend in the key");
    assert_eq!(ShcIntRt::of_key(current_blend_key(gl.ctx())), Some(rt));
    // SAFETY: plain GL calls.
    unsafe { glColorMask(GL_TRUE_B, GL_FALSE_B, GL_TRUE_B, GL_TRUE_B) };
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_int_rt(rt) | shc_blend_key_mask_off(0b10), "green off");
    // SAFETY: plain GL calls.
    unsafe { glColorMask(GL_TRUE_B, GL_TRUE_B, GL_FALSE_B, GL_FALSE_B) };
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_int_rt(rt), "blue and alpha it does not have");
    // SAFETY: plain GL calls.
    unsafe { glColorMask(GL_FALSE_B, GL_FALSE_B, GL_FALSE_B, GL_FALSE_B) };
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_int_rt(rt), "every channel off: the ISP's");
}

/// RC1's case: attachment 0 RGBA8 and attachment 1 RGBA8UI key each
/// output's own layout (the mixed key, `crate::target_key`), not
/// attachment 0's class for both; either attachment drawn alone keeps
/// its one-target key.
#[test]
#[cfg(not(feature = "report-es2"))] /* glDrawBuffers and integer targets are ES 3.0 */
fn an_integer_target_beside_rgba8_keys_each_layout() {
    use crate::target_key::{shc_blend_key_mixed_targets, shc_mixed_out_layout};
    let rgba8ui = ShcIntRt { channels: 4, bits: 8, signed: false };
    let a01 = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];

    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_RGBA8, GL_RGBA8UI], &a01);
    let key = current_blend_key(gl.ctx());
    /* tag [25], slot 0 RGBA8 (code 0x10) [10:14], slot 1 four 8-bit
     * unsigned channels (code 3) [15:19] */
    assert_eq!(key, 0x0201_C000);
    let (t, n) = shc_blend_key_mixed_targets(key).unwrap();
    assert_eq!(&t[..n], &[shc_blend_key_rt(SHC_RT_RGBA8), shc_blend_key_int_rt(rgba8ui)]);
    assert_eq!(ShcIntRt::of_key(t[1]), Some(rgba8ui), "output 1 is the integer layout");
    assert_eq!(shc_mixed_out_layout(&t[..n]), Some(([0, 1, 0, 0], 2)), "one register each");

    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_RGBA8, GL_RGBA8UI], &a01[..1]);
    assert_eq!(current_blend_key(gl.ctx()), 0, "RGBA8 alone");
    drop(gl);
    let gl = Gl::new(8, 8);
    mixed_fbo(&gl, &[GL_RGBA8UI, GL_RGBA8], &a01[..1]);
    assert_eq!(current_blend_key(gl.ctx()), shc_blend_key_int_rt(rgba8ui), "RGBA8UI alone");
    assert_eq!(shc_blend_key_int_rt(rgba8ui), 0x60, "the one-target key as before");
}

#[test]
fn blend_key_of_one_zero_is_a_plain_replace() {
    let gl = Gl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ZERO);
    }
    assert_eq!(current_blend_key(gl.ctx()), 0, "ONE/ZERO ADD needs no variant");
}

#[test]
fn blend_key_packs_factors_in_5_bit_fields() {
    let gl = Gl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    }
    /* [0:4] src 3, [5:9] dst 0x13, [10:14] src_a 3, [15:19] dst_a 0x13 */
    assert_eq!(current_blend_key(gl.ctx()), 0x3 | (0x13 << 5) | (0x3 << 10) | (0x13 << 15));
    assert_eq!(current_blend_key(gl.ctx()), 0x98e63);
}

#[test]
fn blend_key_separates_rgb_and_alpha_factors_and_equations() {
    let gl = Gl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFuncSeparate(GL_DST_COLOR, GL_ZERO, GL_ONE, GL_ONE_MINUS_DST_ALPHA);
        glBlendEquationSeparate(GL_FUNC_SUBTRACT, GL_FUNC_REVERSE_SUBTRACT);
    }
    /* src DST_COLOR 5, dst ZERO 0x11, src_a ONE 1, dst_a INV_DST_ALPHA 0x14,
     * [20:22] eq_rgb SUBTRACT 1, [23:25] eq_a REVERSE_SUBTRACT 2 */
    let want = 0x5 | (0x11 << 5) | (0x1 << 10) | (0x14 << 15) | (1 << 20) | (2 << 23);
    assert_eq!(current_blend_key(gl.ctx()), want);
}

#[test]
fn blend_key_ignores_the_blend_state_while_blending_is_disabled() {
    let gl = Gl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe { glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA) };
    assert_eq!(current_blend_key(gl.ctx()), 0);
}

#[test]
fn colour_mask_bits_go_to_bits_26_to_29_of_the_replace_key() {
    let gl = Gl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe { glColorMask(1, 1, 1, 0) };
    assert_eq!(disabled_channels(gl.ctx()), 0b1000);
    /* REPLACE = ONE(1) | ZERO(0x11) << 5 | ONE << 10 | ZERO << 15 = 0x88621 */
    assert_eq!(current_blend_key(gl.ctx()), 0x88621 | (0b1000 << 26));
    // SAFETY: plain GL calls.
    unsafe { glColorMask(0, 1, 0, 1) };
    assert_eq!(disabled_channels(gl.ctx()), 0b0101);
    assert_eq!(current_blend_key(gl.ctx()), 0x88621 | (0b0101 << 26));
}

#[test]
fn colour_mask_bits_combine_with_a_blend_state() {
    let gl = Gl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        glColorMask(1, 1, 1, 0);
    }
    assert_eq!(current_blend_key(gl.ctx()), 0x98e63 | (0b1000 << 26));
}

#[test]
fn fully_masked_colour_is_not_a_variant() {
    let gl = Gl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe { glColorMask(0, 0, 0, 0) };
    assert_eq!(disabled_channels(gl.ctx()), 0xf);
    assert_eq!(current_blend_key(gl.ctx()), 0, "all-off is the ISP's colour-write disable");
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn unblended_draw_uses_the_programs_own_fragment_shader() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    let d = draw_tri(&gl).draw;
    let p = &gl.ctx().objs_ref().programs[obj_index(prog)];
    assert!(core::ptr::eq(d.vs, &p.rvs));
    assert!(core::ptr::eq(d.fs, &p.rfs));
    assert!(!d.blend);
    assert_eq!(d.vs_output_size_dwords, 8, "passthrough.vert: position + one vec4 varying");
}

#[test]
fn only_a_partial_sample_mask_or_alpha_to_coverage_on_multisample_needs_the_kill_variant() {
    let mut d = GlesDraw::ZERO;
    let mut fs = ShcShader::ZERO;
    (d.samples, d.sample_mask) = (4, 0xf);
    assert!(!needs_sample_kill(&d, &fs), "every sample");
    d.sample_mask = 0x3;
    assert!(needs_sample_kill(&d, &fs), "glSampleCoverage(0.5)");
    fs.uses_discard = 1;
    assert!(!needs_sample_kill(&d, &fs), "a discarding shader has the epilogue");
    fs.uses_discard = 0;
    (d.sample_mask, d.alpha_to_coverage) = (0xf, true);
    assert!(needs_sample_kill(&d, &fs), "alpha to coverage");
    d.samples = 1;
    assert!(!needs_sample_kill(&d, &fs), "one sample: GL ignores both");
    (d.samples, d.sample_mask, d.alpha_to_coverage) = (2, 0x3, false);
    assert!(!needs_sample_kill(&d, &fs), "both of two samples");
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn blended_draw_selects_the_precompiled_fbfetch_variant() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    let plain = draw_tri(&gl).draw;
    gl.mem_events();
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.blend);
    // SAFETY: the variant lives in the draw path's static cache.
    let fs = unsafe { &*d.fs };
    assert_eq!(fs.blend_key, 0x98e63);
    assert_eq!(fs.uses_fbfetch, 1, "blending is lowered into the FS: it reads the destination");
    assert!(!core::ptr::eq(d.fs, &gl.ctx().objs_ref().programs[obj_index(prog)].rfs));
    assert_ne!(d.fs_usc_gpu, plain.fs_usc_gpu);
    assert_eq!(d.vs_usc_gpu, plain.vs_usc_gpu, "the vertex shader has no variants");
    /* its USC was uploaded to the shader heap */
    assert_eq!(shader_allocs(&gl.mem_events()), [fs.usc_dw as usize * 4]);
    assert!(d.fs_usc_gpu >= HEAP_SHADER);
    assert_eq!(gl.gpu_bytes(d.fs_usc_gpu, fs.usc_dw as usize * 4), dword_bytes(fs.usc_words()));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn a_blend_variant_is_linked_to_the_vertex_shader_like_the_base_shader() {
    /* The variant is a fresh copy from the offline table and carries the
     * fragment shader's own varying packing; without the link it
     * iterates the wrong vertex outputs. */
    let gl = Gl::new(16, 16);
    let prog = textured(&gl);
    /* This pair happens to pack its varyings the same way in both
     * stages, so move the vertex shader's outputs: the link has to
     * follow them, an unlinked variant keeps the table's offsets. */
    let n = gl.ctx().objs().programs[obj_index(prog)].rfs.num_varyings as usize;
    assert!(n > 0);
    let table_off: Vec<u8> =
        (0..n).map(|i| gl.ctx().objs().programs[obj_index(prog)].rfs.varyings[i].vtxout_off).collect();
    {
        let p = &mut gl.ctx().objs().programs[obj_index(prog)];
        for k in 0..p.rvs.num_varyings as usize {
            p.rvs.varyings[k].vtxout_off += 3;
        }
        p.rvs.vs_output_size += 3; /* the outputs moved up, the block grew */
        for v in p.rfs.varyings.iter_mut().take(n) {
            v.vtxout_off += 3; /* as glLinkProgram would have left it */
        }
    }
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    }
    let d = draw_tri(&gl).draw;
    // SAFETY: the variant lives in the draw path's static cache.
    let var = unsafe { &*d.fs };
    assert_ne!(var.blend_key, 0, "a variant was selected");
    assert_eq!(var.num_varyings as usize, n);
    for (i, &off) in table_off.iter().enumerate() {
        assert_eq!(
            var.varyings[i].vtxout_off,
            off + 3,
            "varying {i} is iterated from the vertex shader's slot, not the table's"
        );
    }
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn blend_variant_is_uploaded_once_and_dropped_when_blending_stops() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE);
    }
    let first = draw_tri(&gl).draw;
    gl.mem_events();
    let second = draw_tri(&gl).draw;
    assert!(gl.mem_events().is_empty(), "the variant is cached per (program, key)");
    assert_eq!(first.fs_usc_gpu, second.fs_usc_gpu);
    // SAFETY: plain GL call.
    unsafe { glDisable(GL_BLEND) };
    let plain = draw_tri(&gl).draw;
    assert_ne!(plain.fs_usc_gpu, first.fs_usc_gpu);
    // SAFETY: the shader is the program's own.
    assert_eq!(unsafe { (*plain.fs).blend_key }, 0);
}
