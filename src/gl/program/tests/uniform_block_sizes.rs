// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! uniform blocks sized at link time (upstream bcef68b).

use super::*;

#[test]
#[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))] /* the PowerVR table's own values */
fn link_sizes_each_block_to_its_stage() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
    assert_eq!((pr.rvs.uniform_dwords, pr.rfs.uniform_dwords), (2, 52));
    /* the FS layout ends at 58 (viewSize behind frag[14]), past the table's 52 */
    assert_eq!((pr.vs_uniform_cap, pr.fs_uniform_cap), (2, 58));
    assert_eq!((pr.vs_block().len(), pr.fs_block().len()), (2, 58));
    assert!(pr.vs_block().iter().chain(pr.fs_block()).all(|f| f.to_bits() == 0), "zeroed");
}

#[test]
fn a_stage_without_uniforms_gets_an_empty_block() {
    let gl = fresh();
    let p = gl.program("passthrough.vert", "interp_color.frag");
    let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
    assert_eq!((pr.vs_uniform_cap, pr.fs_uniform_cap), (0, 0));
    /* calloc(1): a live allocation even for no dwords, as in the C */
    assert!(!pr.vs_uniforms.is_null() && !pr.fs_uniforms.is_null());
    assert!(pr.vs_block().is_empty() && pr.fs_block().is_empty());
}

#[test]
fn a_failed_link_leaves_no_blocks() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    assert!(!gl.ctx().objs().programs[obj_index(p)].fs_uniforms.is_null());
    let fs = gl.ctx().objs().programs[obj_index(p)].fs;
    // SAFETY: plain GL calls.
    unsafe {
        glDetachShader(p, fs);
        glLinkProgram(p);
    }
    let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
    assert!(!pr.linked);
    assert!(pr.vs_uniforms.is_null() && pr.fs_uniforms.is_null());
    assert_eq!((pr.vs_uniform_cap, pr.fs_uniform_cap), (0, 0));
}

#[test]
fn relink_and_delete_release_the_blocks() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform2f(loc(p, "viewSize"), 640.0, 480.0);
        glLinkProgram(p);
    }
    let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
    assert!(pr.linked && pr.fs_block().len() == 58);
    assert_eq!(vs_bits(&gl, p, 0, 2), [0, 0], "a fresh block after the relink");
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteProgram(p);
        glUseProgram(0); /* the current program goes when it stops being current */
    }
    let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
    assert!(pr.vs_uniforms.is_null() && pr.fs_uniforms.is_null() && !pr.used);
}

#[test]
fn the_program_pool_has_512_slots() {
    let gl = fresh();
    assert_eq!(MAX_PROGRAMS, 512);
    // SAFETY: plain GL calls.
    unsafe {
        let handles: Vec<GLuint> = (1..MAX_PROGRAMS).map(|_| glCreateProgram()).collect();
        /* names carry the object kind in the low bit, so program slot i is
         * name 2i: 0 and 1 are never handed out (one name space, 2.10) */
        assert_eq!(handles, (1..MAX_PROGRAMS).map(|i| obj_name(i, OBJ_PROGRAM)).collect::<Vec<_>>());
        assert_eq!(glCreateProgram(), 0, "slot 0 is never handed out");
    }
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
}

#[test]
fn uniforms_the_reflection_places_past_uniform_dwords_are_stored() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let frag = [0.5f32; 56];
    // SAFETY: plain GL calls; frag holds 14 vec4.
    unsafe {
        glUseProgram(p);
        glUniform4fv(loc(p, "frag"), 14, frag.as_ptr());
        glUniform2f(loc(p, "viewSize"), 640.0, 480.0);
    }
    assert_eq!(fs_bits(&gl, p, 0, 1), fbits(&[0.5]));
    assert_eq!(fs_bits(&gl, p, 56, 2), fbits(&[640.0, 480.0]));
}

#[test]
fn block_dwords_covers_the_layout_and_the_table_size() {
    let (mut p, _, _) = blank();
    p.rvs.uniform_dwords = 8;
    set_table(&mut p.rvs, std::vec![uni("a", 0, 4, GL_FLOAT_VEC4, 1), sampler("s", 0)]);
    assert_eq!(block_dwords(&p.rvs), 8, "a table size beyond the layout is kept");
    set_table(&mut p.rvs, std::vec![uni("a", 4, 16, GL_FLOAT_VEC4, 4)]);
    assert_eq!(block_dwords(&p.rvs), 20, "a member past uniform_dwords extends the block");
    p.rvs.uniform_dwords = 0;
    set_table(&mut p.rvs, std::vec![sampler("s", 0)]);
    assert_eq!(block_dwords(&p.rvs), 0, "samplers take no block storage");
    set_table(&mut p.rvs, std::vec![uni("far", 0xfff0, 8, GL_FLOAT_VEC4, 2)]);
    assert_eq!(block_dwords(&p.rvs), context::MAX_STAGE_UNIFORM_DWORDS, "capped");
}

#[test]
#[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))] /* the PowerVR table's own values */
fn femtovg_frag_array_reaches_the_draw_and_the_upload_keeps_the_table_size() {
    /* the Slint UI on the device: FemtoVG's fill shaders set frag[14] with one glUniform4fv; the upload is the
     * 52 dwords the shader reads, now holding the application's values */
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let frag: Vec<f32> = (1..=56).map(|i| i as f32).collect();
    let verts: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    // SAFETY: plain GL calls; the client arrays outlive the draw.
    unsafe {
        use crate::gl::{draw::glDrawArrays, vertex::*};
        glUseProgram(p);
        glUniform4fv(loc(p, "frag"), 14, frag.as_ptr());
        glUniform2f(loc(p, "viewSize"), 640.0, 480.0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 1);
    assert_eq!(draws[0].draw.fs_uniform_dwords, 52);
    assert_eq!(draws[0].fs_uniforms, fbits(&frag[..52]));
    assert_eq!(draws[0].vs_uniforms, fbits(&[640.0, 480.0]));
}

#[test]
fn uniform_fv_with_count_one_matches_the_scalar_forms() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v = [1.0f32, 2.0, 3.0, 4.0];
    // SAFETY: v holds four floats.
    unsafe {
        glUniform1fv(loc(p, "f1"), 1, v.as_ptr());
        glUniform2fv(loc(p, "v2"), 1, v.as_ptr());
        glUniform3fv(loc(p, "v3"), 1, v.as_ptr());
        glUniform4fv(loc(p, "v4"), 1, v.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(vs_bits(&gl, p, 0, 2), bits(&[Some(1.0), None]));
    assert_eq!(vs_bits(&gl, p, 2, 2), fbits(&[1.0, 2.0]));
    assert_eq!(vs_bits(&gl, p, 4, 4), bits(&[Some(1.0), Some(2.0), Some(3.0), None]));
    assert_eq!(vs_bits(&gl, p, 8, 4), fbits(&v));
}

#[test]
fn uniform_1fv_array_is_tight_and_count_is_clamped() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v: Vec<f32> = (1..=9).map(|i| i as f32).collect();
    // SAFETY: v holds the floats announced.
    unsafe {
        glUniform1fv(loc(p, "fa"), 2, v.as_ptr());
        assert_eq!(vs_bits(&gl, p, 12, 4), bits(&[Some(1.0), Some(2.0), None, None]));
        glUniform1fv(loc(p, "fa"), 9, v.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "GL: elements beyond the array are ignored");
    assert_eq!(vs_bits(&gl, p, 12, 5), bits(&[Some(1.0), Some(2.0), Some(3.0), Some(4.0), None]));
}

#[test]
fn uniform_2fv_and_4fv_arrays_are_tight_and_clamped() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v: Vec<f32> = (1..=16).map(|i| i as f32).collect();
    // SAFETY: v holds the floats announced.
    unsafe {
        glUniform2fv(loc(p, "v2a[0]"), 8, v.as_ptr());
        glUniform4fv(loc(p, "v4a"), 4, v.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(
        vs_bits(&gl, p, 16, 8),
        bits(&[Some(1.0), Some(2.0), Some(3.0), Some(4.0), Some(5.0), Some(6.0), None, None])
    );
    assert_eq!(vs_bits(&gl, p, 36, 8), fbits(&v[..8]));
    assert_eq!(vs_bits(&gl, p, 44, 1), [SENTINEL], "m2 behind v4a is untouched");
}

#[test]
fn uniform_3fv_array_uses_vec4_strides() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v: Vec<f32> = (1..=15).map(|i| i as f32).collect();
    // SAFETY: v holds the floats announced.
    unsafe {
        glUniform3fv(loc(p, "v3a"), 2, v.as_ptr());
        assert_eq!(
            vs_bits(&gl, p, 24, 12),
            bits(&[
                Some(1.0),
                Some(2.0),
                Some(3.0),
                None,
                Some(4.0),
                Some(5.0),
                Some(6.0),
                None,
                None,
                None,
                None,
                None
            ])
        );
        glUniform3fv(loc(p, "v3a"), 5, v.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(vs_bits(&gl, p, 32, 5), bits(&[Some(7.0), Some(8.0), Some(9.0), None, None]), "clamped to 3 elements");
}

#[test]
fn uniform_fv_ignores_zero_count_and_null_values() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v = [1.0f32; 16];
    // SAFETY: nothing is read for count 0 or a null pointer.
    unsafe {
        glUniform1fv(loc(p, "fa"), 0, v.as_ptr());
        glUniform3fv(loc(p, "v3a"), 0, v.as_ptr());
        glUniform4fv(loc(p, "v4"), 1, core::ptr::null());
        glUniform1iv(loc(p, "ia"), 0, v.as_ptr() as *const GLint);
        glUniform1iv(loc(p, "ia"), 1, core::ptr::null());
        glUniformMatrix4fv(loc(p, "m4"), 0, GL_FALSE_B, v.as_ptr());
        glUniformMatrix4fv(loc(p, "m4"), 1, GL_FALSE_B, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(vs_bits(&gl, p, 0, 160).iter().all(|b| *b == SENTINEL));
}

#[test]
fn uniform_negative_count_is_invalid_value() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v = [1.0f32; 16];
    // SAFETY: nothing is read for a negative count.
    unsafe {
        glUniform1fv(loc(p, "fa"), -1, v.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glUniform1iv(loc(p, "ia"), -1, v.as_ptr() as *const GLint);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glUniformMatrix4fv(loc(p, "m4"), -1, GL_FALSE_B, v.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
}
