// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! float setters.

use super::*;

#[test]
fn uniform_1f_to_4f_store_their_components() {
    let gl = fresh();
    let p = setter_program(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glUniform1f(loc(p, "f1"), 1.5);
        glUniform2f(loc(p, "v2"), 2.5, -0.0);
        glUniform3f(loc(p, "v3"), 3.5, 4.5, 5.5);
        glUniform4f(loc(p, "v4"), 6.5, 7.5, 8.5, f32::INFINITY);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(
        vs_bits(&gl, p, 0, 12),
        bits(&[
            Some(1.5),
            None,
            Some(2.5),
            Some(-0.0),
            Some(3.5),
            Some(4.5),
            Some(5.5),
            None,
            Some(6.5),
            Some(7.5),
            Some(8.5),
            Some(f32::INFINITY),
        ])
    );
}

#[test]
fn uniform_in_both_stages_is_written_to_both_blocks() {
    let gl = fresh();
    let p = setter_program(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glUniform4f(loc(p, "v4"), 1.0, 2.0, 3.0, 4.0);
        glUniform1f(loc(p, "fonly"), 9.0);
        glUniform1f(loc(p, "f1"), 8.0);
    }
    assert_eq!(vs_bits(&gl, p, 8, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
    assert_eq!(fs_bits(&gl, p, 20, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
    /* single-stage uniforms stay out of the other block: fonly is FS dword 0, f1 VS dword 0 */
    assert_eq!(fs_bits(&gl, p, 0, 1), fbits(&[9.0]));
    assert_eq!(vs_bits(&gl, p, 0, 1), fbits(&[8.0]));
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn real_shared_uniform_lands_at_each_stages_own_offset() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform2f(loc(p, "viewSize"), 640.0, 480.0);
    }
    /* blobs.rs: viewSize is VS dword 0 and FS dword 56 (behind frag[14]); the table reports a 52-dword FS
     * block, the block sized at link time reaches the end of the layout (58) */
    assert_eq!(vs_bits(&gl, p, 0, 2), fbits(&[640.0, 480.0]));
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_block().len(), 58);
    assert_eq!(fs_bits(&gl, p, 56, 2), fbits(&[640.0, 480.0]));
}
