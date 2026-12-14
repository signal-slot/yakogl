// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A constant matrix column holding -1.0 times a highp vector compiles.
//! 59cea5ab7 sent every constant matrix times a vector through
//! `const_col_chain`; its -1.0 lane reached `MatSum::mk`, which refuses a
//! product with -1.0 (ArithConstant), and the program was refused as
//! ColourForm (`matrix.mul.const_highp_mat2_vec2_fragment`, parent 3764c77ae
//! compiles it). The column goes back to the earlier path.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_const_col_minus_one
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn const_mat2_minus_one_column_compiles() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let vs = std::fs::read_to_string(dir.join("deqp_const_col_minus_one.vert")).unwrap();
    let fs = std::fs::read_to_string(dir.join("deqp_const_col_minus_one.frag")).unwrap();
    if let Err(e) = mali_ref::compile_pair(&vs, &fs) {
        panic!("a constant matrix column holding -1.0 is refused: {e}");
    }
}
