// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on `refract` and
//! `faceforward`, whose bodies are an `if`, beside other statements, held to
//! Mesa 26.2.1's words for the Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/branch_call/, beside Mesa's
//! words for the G31, which product_bifrost_tests.rs reads; the G310's
//! references are in tools/mali/testdata/g310/branch_call/, each drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument shim`.

/// `refract` and `faceforward` stay where they are called: a local is read
/// after them, not grafted past them, and what follows them is after their
/// `if`.
#[test]
fn a_built_in_with_an_if_ends_its_block() {
    crate::compare_order::programs_are_mesa_s("branch_call");
}

/// As many `if`s as the old path's table holds, inside one more: the old
/// path, which glCompileShader asks first, refuses the fragment shader
/// (issue #37652), and the shader NIR path takes the program.
#[test]
fn a_full_table_of_ifs_leaves_the_program_to_the_shader_nir_path() {
    let _one = yakogl::shaderc::online::store::test_lock();
    let vs = "attribute vec4 p; varying vec4 v; void main() { v = p; gl_Position = p; }";
    let ifs = "if (v.x > h) r = min(v.y, v.z); ".repeat(32);
    let fs = format!(
        "precision highp float; varying vec4 v; uniform float h; void main() {{ float r = v.z; \
         if (v.w > h) {{ {ifs} }} gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }}"
    );
    if let Err(e) = crate::mali_ref::compile_pair(vs, &fs) {
        panic!("{e}");
    }
}
