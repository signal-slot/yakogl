// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The numbers a PowerVR stage's code reads from the shared registers past
//! its uniform array (`shaderc::compiler_constants`): the array a draw hands
//! the back end ends with them (tests/pvr_const_in_place.rs runs the code).

use super::*;
use crate::shaderc::compiler_constants;

const VS: &str = "attribute vec4 p;\nuniform vec4 move;\nvarying vec2 uv;\n\
    void main() { uv = p.xy * 0.37 + 0.63; gl_Position = p + move; }\n";
const FS: &str = "precision highp float;\nvarying vec2 uv;\nuniform vec4 tint;\n\
    void main() { gl_FragColor = vec4(uv.x * 0.3 + 0.7 + uv.y * tint.x); }\n";

/// `array` is `app` followed by what `sh` names, which is not nothing.
#[track_caller]
fn ends_with_constants(array: &[u32], app: &[f32], sh: *const ShcShader) {
    // SAFETY: a record of a program this test keeps linked.
    let consts = compiler_constants(unsafe { &*sh });
    assert!(!consts.is_empty(), "the shader has constants");
    assert_eq!(array, [&bits(app)[..], consts].concat());
}

#[test]
fn a_draws_arrays_end_with_the_codes_constants() {
    let gl = Gl::new(16, 16);
    let _be = OnlineBackEnd::install();
    let prog = online_program(VS, FS);
    let (shift, tint) = ([0.5, 0.25, 0.0, 0.0], [1.0, 2.0, 3.0, 4.0]);
    let blend = [0.125, 0.25, 0.75, 1.0];
    // SAFETY: plain GL calls; valid names and arrays of four floats.
    unsafe {
        glUniform4fv(glGetUniformLocation(prog, c"move".as_ptr()), 1, shift.as_ptr());
        glUniform4fv(glGetUniformLocation(prog, c"tint".as_ptr()), 1, tint.as_ptr());
        glBlendColor(blend[0], blend[1], blend[2], blend[3]);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        /* a variant of the same program: glBlendColor first */
        glEnable(GL_BLEND);
        glBlendFunc(GL_CONSTANT_COLOR, GL_ONE);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        /* and the plain shader again, behind the variant's */
        glDisable(GL_BLEND);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let draws = gl.draws();
    assert_eq!(draws.len(), 3);
    for (d, blends) in draws.iter().zip([false, true, false]) {
        ends_with_constants(&d.vs_uniforms, &shift, d.draw.vs);
        let app = if blends { [tint, blend].concat() } else { tint.to_vec() };
        ends_with_constants(&d.fs_uniforms, &app, d.draw.fs);
        assert_eq!(usize::from(d.draw.fs_uniform_dwords), d.fs_uniforms.len());
    }
    /* the application's values are its own */
    let mut got = [0.0f32; 4];
    // SAFETY: a valid name; `got` has the four floats of a vec4.
    unsafe { glGetUniformfv(prog, glGetUniformLocation(prog, c"tint".as_ptr()), got.as_mut_ptr()) };
    assert_eq!(got, tint);
}
