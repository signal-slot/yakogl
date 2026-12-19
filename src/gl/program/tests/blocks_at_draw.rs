// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the draw sees the blocks.

use super::*;

#[test]
fn draw_receives_both_stage_blocks() {
    let gl = fresh();
    let p = gl.program("mvp.vert", "uniform_color.frag");
    let verts: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    let m: Vec<f32> = (0..16).map(|i| i as f32 * 0.5).collect();
    // SAFETY: plain GL calls; the client vertex array outlives the draw.
    unsafe {
        use crate::gl::{draw::glDrawArrays, vertex::*};
        glUseProgram(p);
        glUniformMatrix4fv(loc(p, "u_mvp"), 1, GL_FALSE_B, m.as_ptr());
        glUniform4f(loc(p, "u_color"), 0.25, 0.5, 0.75, 1.0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 1);
    assert_eq!(draws[0].vs_uniforms, fbits(&m));
    assert_eq!(draws[0].fs_uniforms, fbits(&[0.25, 0.5, 0.75, 1.0]));
}
