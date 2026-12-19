// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! uniforms.

use super::*;

#[test]
fn fs_uniforms_reach_the_draw_and_gpu_memory() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: plain GL calls; valid NUL-terminated name.
    unsafe { glUniform4f(glGetUniformLocation(prog, c"u_color".as_ptr()), 0.5, -1.0, 2.0, 8.0) };
    let d = draw_tri(&gl);
    assert_eq!(d.draw.fs_uniform_dwords, 4);
    assert_eq!(d.fs_uniforms, bits(&[0.5, -1.0, 2.0, 8.0]));
    assert_eq!(f32s(&gl.gpu_bytes(d.draw.fs_uniform_gpu, 16)), [0.5, -1.0, 2.0, 8.0]);
    /* passthrough.vert has no uniforms */
    assert_eq!(d.draw.vs_uniform_dwords, 0);
    assert_eq!(d.draw.vs_uniform_gpu, 0);
    assert!(d.draw.vs_uniform_cpu.is_null());
    assert!(d.vs_uniforms.is_empty());
}

#[test]
fn vs_block_comes_first_and_the_fs_block_follows_16_byte_aligned() {
    let gl = Gl::new(16, 16);
    let prog = gl.program("mvp.vert", "uniform_color.frag");
    let mvp: [f32; 16] = core::array::from_fn(|i| i as f32 + 1.0);
    // SAFETY: plain GL calls; valid names; `mvp` has the 16 floats of one mat4.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glUniformMatrix4fv(glGetUniformLocation(prog, c"u_mvp".as_ptr()), 1, 0, mvp.as_ptr());
        glUniform4f(glGetUniformLocation(prog, c"u_color".as_ptr()), 9.0, 8.0, 7.0, 6.0);
    }
    let d = draw_tri(&gl);
    assert_eq!(d.draw.vs_uniform_dwords, 16);
    assert_eq!(d.vs_uniforms, bits(&mvp));
    assert_eq!(d.draw.fs_uniform_dwords, 4);
    assert_eq!(d.fs_uniforms, bits(&[9.0, 8.0, 7.0, 6.0]));
    assert_eq!(d.draw.fs_uniform_gpu, d.draw.vs_uniform_gpu + 64, "16 dwords = 64 bytes, already aligned");
    assert_eq!(f32s(&gl.gpu_bytes(d.draw.vs_uniform_gpu, 64)), mvp);
    assert_eq!(f32s(&gl.gpu_bytes(d.draw.fs_uniform_gpu, 16)), [9.0, 8.0, 7.0, 6.0]);
}

#[test]
#[cfg(all(feature = "gpu-powervr", not(feature = "no-shader-table")))] /* the PowerVR table's own values */
fn odd_sized_vs_block_pads_the_fs_block_to_16_bytes() {
    let gl = Gl::new(16, 16);
    /* femtovg main.vert: uniform vec2 viewSize (2 dwords) */
    let prog = gl.program("main.vert", "fvgtest_discard.frag");
    // SAFETY: plain GL calls; valid name.
    unsafe {
        glUseProgram(prog);
        glUniform2f(glGetUniformLocation(prog, c"viewSize".as_ptr()), 640.0, 480.0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.vs_uniforms, bits(&[640.0, 480.0]));
    assert_eq!(d.draw.fs_uniform_gpu, d.draw.vs_uniform_gpu + 16);
    assert_eq!(d.draw.fs_uniform_dwords, 52);
}

#[test]
fn uniforms_are_snapshotted_per_draw() {
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: plain GL calls; valid NUL-terminated name.
    unsafe {
        let loc = glGetUniformLocation(prog, c"u_color".as_ptr());
        glUniform4f(loc, 1.0, 0.0, 0.0, 1.0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glUniform4f(loc, 0.0, 1.0, 0.0, 1.0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    let draws = gl.draws();
    assert_eq!(draws[0].fs_uniforms, bits(&[1.0, 0.0, 0.0, 1.0]));
    assert_eq!(draws[1].fs_uniforms, bits(&[0.0, 1.0, 0.0, 1.0]));
    assert!(!draws[0].draw.fs_uniform_cpu.is_null(), "the backend gets the CPU block to copy");
}
