// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) on dEQP-GLES2 `shaders.matrix.mul.*`
//! programs of a matrix times a vector, `m * v`, that it refused in
//! glsl_to_nir (snir-remeasure5's groups 2, 5 and 11):
//!
//! - "a variable read once for several users (v * m, or a built-in's
//!   expansion)" (from_ir/alu.rs): the matrix a `const` global, an
//!   attribute or a varying. The front end reads the vector once for the
//!   terms of every column (`fmul(m[1], v.y)`, then `ffma(m[j], v[j], _)`),
//!   and from_ir/matrix.rs `mat_vec_chains` took the terms of a uniform
//!   matrix only; it now takes the columns of a matrix local or input too
//!   (`product_column`).
//! - "a grafted right-hand side with a shared value or a matrix product"
//!   (from_ir/glsl_ir.rs `grafts`): `highp vec3 res = m * v;` read once, in
//!   `vec4(res, 1.0)`. do_tree_grafting moves the product to the read
//!   before do_mat_op_to_vec flattens it (glsl_parser_extras.cpp :2291,
//!   :2318), so the product is flattened ahead of the constructor's
//!   assignment, after its constant lane. The product is now a leaf of the
//!   grafted right-hand side (`whole_product`) and the statement the read
//!   is in holds it (`graft_held_products`).
//! - "a mediump matrix product" (from_ir/matrix.rs `mat_vec`): a lowp or
//!   mediump product. GLSL's `lower_precision` lowers the tree: a 32-bit
//!   matrix is `f2fmp` of it, flattened into its own `flattening_tmp`
//!   first; a 32-bit vector variable's read is `f2fmp` of it, which
//!   do_mat_op_to_vec stores in a `mat_op_to_vec` temporary
//!   (lower_mat_op_to_vec.cpp:385-412); then `do_mul_mat_vec` at 16 bits
//!   (`Tx::var_mat_vec`).
//!
//! Each program is the pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), its
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_matshared/<name> --instrument shim` (Mesa
//! 26.2.1, panfrost on the drm-shim, uniform values on). The shader NIR
//! path takes each, and through the back end's entry points (the GL core's
//! compile and link, `tests/mali_ref`) it is Mesa's words in every region.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_matshared
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The programs of "a variable read once for several users": `m * v` of a
/// `const` matrix, an attribute or a varying (mat2 and mat4).
const READ_ONCE: &[&str] = &[
    "const_lowp_mat4_vec4_fragment",
    "const_highp_mat2_vec2_vertex",
    "dynamic_mediump_mat4_vec4_vertex",
    "dynamic_highp_mat4_vec4_fragment",
    "dynamic_lowp_mat2_vec2_fragment",
];

/// The programs of "a grafted right-hand side with a shared value or a
/// matrix product": the mat3 product read once in `vec4(res, 1.0)`.
const GRAFTED: &[&str] = &[
    "const_mediump_mat3_vec3_fragment",
    "dynamic_highp_mat3_vec3_vertex",
    "uniform_lowp_mat3_vec3_fragment",
    "uniform_highp_mat3_vec3_vertex",
];

/// The programs of "a mediump matrix product": a lowp or mediump uniform
/// matrix times a vector.
const MEDIUMP: &[&str] = &["uniform_lowp_mat2_vec2_fragment", "uniform_mediump_mat4_vec4_vertex"];

/// Fixture `name` of `tests/fixtures/mali_snir_matshared/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_matshared");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// Every program of `names`: the path takes it, and the product is Mesa's
/// words in every region.
fn mesa_words(names: &[&str]) {
    let mut bad = Vec::new();
    for name in names {
        let r = load(name);
        let verdict = path_verdict(&r.vs, &r.fs);
        if verdict != "ok" {
            bad.push(format!("{name}: the shader NIR path refuses it: {verdict}"));
            continue;
        }
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Err(e) => bad.push(format!("{name}: the pair is refused: {e}")),
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    bad.push(format!("{name}: differs from its reference:\n{}", d.join("\n")));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `m * v` of a `const` global, an attribute or a varying matrix, its
/// vector read again for each column's term.
#[test]
fn a_matrix_local_or_input_times_a_vector_is_mesas_words() {
    mesa_words(READ_ONCE);
}

/// `res = m * v;` read once: the product grafted to the read and
/// flattened ahead of the constructor's assignment.
#[test]
fn a_grafted_matrix_product_is_flattened_where_it_is_read() {
    mesa_words(GRAFTED);
}

/// A lowp or mediump uniform matrix times a vector: the 16-bit product,
/// its vector's `f2fmp` in `mat_op_to_vec`.
#[test]
fn a_mediump_matrix_product_is_mesas_words() {
    mesa_words(MEDIUMP);
}
