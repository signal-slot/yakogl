// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_FrontFacing as a shader variant.

use super::*;

/// basic(), with the fragment shader marked as reading gl_FrontFacing, and
/// a backend that compiles the winding in. Returns the key the draw asked
/// the shader backend for (0 = it asked for none), read out of the log the
/// miss leaves: no offline table here holds a variant of basic().
#[cfg(not(feature = "no-shader-table"))]
fn front_facing_key(flip_y: bool, front_face: GLenum) -> u32 {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    let prog = basic(&gl);
    gl.ctx().objs().programs[obj_index(prog)].rfs.reads_front_facing = 1;
    if !flip_y {
        /* a texture is stored bottom-up, so rendering into one does not flip */
        fbo_8x8();
    }
    // SAFETY: plain GL call.
    unsafe { glFrontFace(front_face) };
    gl.logs();
    // SAFETY: the arrays the fixtures set up are statics.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.draws();
    let logs = gl.logs();
    let line = logs.iter().find(|l| l.contains("no fragment shader variant for blend key 0x"));
    match line {
        Some(l) => {
            let hex = l.split("blend key 0x").nth(1).unwrap();
            let digits: String = hex.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            u32::from_str_radix(&digits, 16).unwrap()
        }
        None => 0,
    }
}

#[test]
#[cfg(not(feature = "no-shader-table"))] /* reads the table's "no variant" miss log; the online compiler makes the variant */
fn a_compiled_in_winding_takes_a_variant_when_exactly_one_of_two_things_holds() {
    /* upstream 6c8044b: this GPU hands the fragment a raw 0.0/1.0 for
     * gl_FrontFacing and the comparison is compiled in, so there is one
     * binary per winding. glFrontFace picks one; a y-flipped target
     * reverses the winding the rasteriser sees and picks the other. Both
     * together cancel, which is the same asymmetry the cull direction
     * needed. */
    assert_eq!(front_facing_key(true, GL_CCW), SHC_VIV_KEY_FRONT_FLIPPED, "the flip alone");
    assert_eq!(front_facing_key(false, GL_CW), SHC_VIV_KEY_FRONT_FLIPPED, "glFrontFace alone");
    assert_eq!(front_facing_key(true, GL_CW), 0, "both: back to the base binary");
    assert_eq!(front_facing_key(false, GL_CCW), 0, "neither");
}

#[test]
fn a_shader_that_never_reads_gl_frontfacing_keeps_its_one_binary() {
    let gl = Gl::new(16, 16);
    gl.backend_like_gc7000();
    basic(&gl); /* reads_front_facing stays 0 */
    gl.logs();
    draw_tri(&gl);
    assert!(gl.logs().iter().all(|l| !l.contains("no fragment shader variant")), "no variant was asked for");
}

#[test]
fn a_backend_with_a_front_face_register_asks_for_no_variant() {
    /* the PowerVR writes the front-face op into a shared register at draw
     * time, so one binary serves both windings whatever the shader reads */
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    gl.ctx().objs().programs[obj_index(prog)].rfs.reads_front_facing = 1;
    gl.logs();
    draw_tri(&gl);
    assert!(gl.logs().iter().all(|l| !l.contains("no fragment shader variant")));
}

#[test]
#[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))] /* a table row with no blend variant */
fn blend_state_without_a_variant_refuses_the_draw_and_logs_once() {
    /* Drawn with the plain FS, the draw would be a picture of another
     * blend state (the PowerVR's subtract variants, 2026-09-24): refused,
     * counted, logged once per program and key. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_DST_COLOR, GL_ZERO); /* modulate: not in the offline table */
    }
    gl.logs();
    assert_eq!(refused_tri(&gl), 1);
    /* DST_COLOR 5 | ZERO 0x11 << 5 | 5 << 10 | 0x11 << 15 */
    let logs = gl.logs();
    assert!(logs.iter().any(|l| l.contains("no fragment shader variant for blend key 0x89625")), "logged: {logs:?}");
    gl.mem_events();
    assert_eq!(refused_tri(&gl), 1, "every refused draw is counted");
    assert!(gl.logs().iter().all(|l| !l.contains("no fragment shader variant")), "the miss is remembered");
    assert!(gl.mem_events().is_empty());
    /* blending off: the plain shader is the right one again */
    // SAFETY: plain GL call.
    unsafe { glDisable(GL_BLEND) };
    draw_tri(&gl);
}

#[test]
#[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))] /* a table row with no blend variant */
fn a_refused_draw_leaves_its_pending_clear_for_the_next() {
    /* The glClear fused into a draw must not vanish with the draw. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 1.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glEnable(GL_BLEND);
        glBlendFunc(GL_DST_COLOR, GL_ZERO);
    }
    assert_eq!(refused_tri(&gl), 1);
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_BLEND);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    let d = one(&gl).draw;
    assert!(d.do_clear, "the clear rides the next draw");
    assert_eq!(d.clear_rgba, [0.0, 1.0, 0.0, 1.0]);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn partial_colour_mask_selects_a_mask_variant() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe { glColorMask(0, 1, 0, 1) };
    let d = draw_tri(&gl).draw;
    // SAFETY: the variant lives in the draw path's static cache.
    assert_eq!(unsafe { (*d.fs).blend_key }, 0x88621 | (0b0101 << 26));
    assert!(d.color_write);
    assert!(!d.blend);
}

#[test]
fn fully_masked_colour_disables_colour_write_without_a_variant() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: plain GL calls.
    unsafe { glColorMask(0, 0, 0, 0) };
    let d = draw_tri(&gl).draw;
    assert!(!d.color_write);
    assert!(core::ptr::eq(d.fs, &gl.ctx().objs_ref().programs[obj_index(prog)].rfs));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn fully_masked_discard_shader_runs_the_zero_one_variant_with_colour_write_on() {
    /* the stencil-only pass of a shader with `discard` (femtovg): the ISP
     * tag write must stay enabled or the stencil op never happens */
    let gl = Gl::new(16, 16);
    let prog = gl.program("main.vert", "fvgtest_discard.frag");
    assert_eq!(gl.ctx().objs().programs[obj_index(prog)].rfs.uses_discard, 1);
    // SAFETY: plain GL calls; both vec2 inputs read their constants.
    unsafe {
        glUseProgram(prog);
        glColorMask(0, 0, 0, 0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl).draw;
    assert!(d.color_write);
    /* ZERO 0x11 | ONE 1 << 5 | ZERO << 10 | ONE << 15 */
    // SAFETY: the variant lives in the draw path's static cache.
    assert_eq!(unsafe { (*d.fs).blend_key }, 0x11 | (1 << 5) | (0x11 << 10) | (1 << 15));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn constant_colour_variant_reads_glblendcolor_after_the_app_uniforms() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: plain GL calls; valid NUL-terminated name.
    unsafe {
        glUniform4f(glGetUniformLocation(prog, c"u_color".as_ptr()), 1.0, 2.0, 3.0, 4.0);
        glEnable(GL_BLEND);
        glBlendFunc(GL_CONSTANT_COLOR, GL_ONE_MINUS_CONSTANT_COLOR);
        glBlendColor(0.125, 0.25, 0.5, 1.0);
    }
    let d = draw_tri(&gl);
    assert_eq!(d.draw.fs_uniform_dwords, 8, "u_color + the 4 blend constants");
    assert_eq!(d.fs_uniforms, bits(&[1.0, 2.0, 3.0, 4.0, 0.125, 0.25, 0.5, 1.0]));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn fifth_blend_state_recycles_the_first_variant_slot() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe { glEnable(GL_BLEND) };
    let mut uscs = Vec::new();
    for (s, d) in [
        (GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA),
        (GL_ONE, GL_ONE_MINUS_SRC_ALPHA),
        (GL_ONE, GL_ONE),
        (GL_SRC_ALPHA, GL_ONE),
    ] {
        // SAFETY: plain GL call.
        unsafe { glBlendFunc(s, d) };
        uscs.push(draw_tri(&gl).draw.fs_usc_gpu);
    }
    assert!(frees(&gl.mem_events()).is_empty(), "four variants fit");
    // SAFETY: plain GL call.
    unsafe { glBlendFunc(GL_ZERO, GL_ONE) };
    let fifth = draw_tri(&gl).draw;
    assert_eq!(frees(&gl.mem_events()), [uscs[0]], "the table is full: slot 0 is recycled");
    // SAFETY: the variant lives in the draw path's static cache.
    assert_eq!(unsafe { (*fifth.fs).blend_key }, 0x11 | (1 << 5) | (0x11 << 10) | (1 << 15));
}

#[test]
#[cfg(feature = "gpu-powervr")] /* blends in the shader */
fn variant_upload_failure_refuses_the_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    draw_tri(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE);
    }
    gl.fail_alloc_in(1);
    assert_eq!(refused_tri(&gl), 1);
}
