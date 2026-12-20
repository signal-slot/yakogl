// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `tan` and one-argument `atan` on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/builtins.rs, issue
//! #11251): Mesa's body of `tan`, `sin(theta) / cos(theta)`
//! (builtin_functions.cpp:6511-6519), whose `fdiv` is the FRCP of a
//! computed lane, and of `atan`, `ir_unop_atan`, which glsl_to_nir makes
//! with `nir_atan` (nir_builtin_builder.c:250-298: the FRCP of the range
//! reduction, the polynomial in `ffma_weak`, the integer `nir_copysign`).
//! The old path refuses each program of [`LOWERED`] (its fragment or
//! vertex walk's arithmetic gap, nir_fs/instr_float.rs); the shader NIR
//! path takes it, and its words, FAU words and facts are its committed
//! drm-shim reference's (tools/mali/testdata/deqp_fsrcp_*, and the `tan`
//! references of the arithmetic, transcendental and kernel families).
//!
//! The rest is pinned ([`PINNED`], `mali_ref::refusal_change`): the shader
//! NIR path refuses them further on, so the old path's refusal stands. The
//! causes when this was written, on the shader NIR path:
//!
//! - `atan` of a mediump vector: `nir_copysign`'s `iand` and `ior` of a
//!   16-bit pair have no row in the selection (snir/rows.rs, emit.rs
//!   NIR_ROWS), and after them the range reduction's `bcsel` of a pair with
//!   unswizzled sources is `CSEL.v2u16` in Mesa (va_lower_isel's
//!   `bi_csel_from_mux`), which the BIR has no op for (opt.rs
//!   `lower_isel`): deqp_fsrcp_trig0, 39, 76, 99;
//! - a swizzle of a constant in a 16-bit tree (from_ir/precision.rs, item
//!   J2): deqp_fsrcp_trig45;
//! - `acos`'s body, not translated (from_ir/call.rs): deqp_intrnd_trunc_atan_fs;
//! - a local read once inside a built-in's argument, which GLSL grafts into
//!   the body: deqp_kfold_k5_atan_mediump_vec2_vs;
//! - deqp_fmavs2_trig_random_vertex_1, whose stages the shader NIR measure
//!   (snir/deqp_measure_tests.rs) selects to Mesa's words but the product
//!   route does not take.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fsrcp
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

/// The programs byte-equal to their references on the shader NIR path.
const LOWERED: &[&str] = &[
    "deqp_fsrcp_trig14",
    "deqp_fsrcp_trig17",
    "deqp_fsrcp_trig18",
    "deqp_fsrcp_trig63",
    "deqp_arith_op_angle_tan_fs_highp",
    "deqp_arithres_fsvec_tan_vec4",
    "deqp_arithres_vswide_tan_vec3",
    "deqp_fmares2_k12_random_trig4",
    "deqp_fstransc_tan_sin",
    "deqp_highpfs_hp_tan_vec3",
    "deqp_mixres_hp_tan",
    "deqp_vskern16_tan_vec2",
];

/// The old path's arithmetic gap (nir_fs/instr_float.rs and the vertex
/// walk), the refusal a program the shader NIR path does not take keeps.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// The programs still refused, each with the refusal it is pinned with.
const PINNED: &[(&str, &str)] = &[
    ("deqp_fsrcp_trig0", ARITH),
    ("deqp_fsrcp_trig39", ARITH),
    ("deqp_fsrcp_trig45", ARITH),
    ("deqp_fsrcp_trig76", ARITH),
    ("deqp_fsrcp_trig99", ARITH),
    ("deqp_intrnd_trunc_atan_fs", ARITH),
    ("deqp_kfold_k5_atan_mediump_vec2_vs", ARITH),
    ("deqp_fmavs2_trig_random_vertex_1", ARITH),
];

#[test]
fn tan_and_atan_of_computed_lanes_are_mesa_s() {
    let mut broken = Vec::new();
    for name in LOWERED {
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => broken.push(format!("{name}: differs from its reference: {}", d[0])),
            Err(e) => broken.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

#[test]
fn the_rest_keeps_its_refusal() {
    let broken: Vec<String> = PINNED.iter().filter_map(|(name, gap)| mali_ref::refusal_change(name, gap)).collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// Every deqp_fsrcp_* reference on disk is in one of the two lists.
#[test]
fn every_fsrcp_reference_is_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let listed = |n: &str| LOWERED.contains(&n) || PINNED.iter().any(|p| p.0 == n);
    let unlisted: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").filter(|n| n.starts_with("deqp_fsrcp_")).map(str::to_string))
        .filter(|n| !listed(n))
        .collect();
    assert!(unlisted.is_empty(), "not listed: {unlisted:?}");
}
