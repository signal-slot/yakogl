// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali constant-product refusal (`MaliError::ArithConstant`), plan
//! #543 class 2: `-2.0 * a` of a mediump matrix, whose one negated literal
//! `fneg(2.0)` every column's product reads. glsl.rs `Tree::neg_products`
//! has no place for a product per column there (`Tree::hoist_operand`
//! declines a literal read by more than one product), so it leaves the
//! products to the walks with the negated literal first, and each walk makes
//! Mesa's `fneg(fmul(2.0, column))` (nir_opt_algebraic.py:2387), the late
//! `fmul(a, 2.0)` an `fadd(a, a)`: the vertex walk on a mediump column pair
//! (`nir/alu16.rs` `vs_alu16`), the mediump fragment walk on a column of two
//! or four lanes (`nir_fs/fs_rules.rs` `Fs::op`). Every other form of it
//! keeps the refusal by name.
//!
//! The references are Mesa 26.2.1's (the G610 drm-shim,
//! `tools/mali/deqp_ref.sh --instrument shim`), each the pair of one
//! dEQP-GLES2 case verbatim from the `.qpa`; `tests/mali_ref` does the
//! compare. [`LOWERED`] are byte-equal, and on the shader NIR path so are
//! [`REFUSED`], which on the old walks are refused as a gap
//! or become byte-equal (`mali_ref::unlowered_change`; the text is printed,
//! never compared); one that compiles with other words fails here:
//! `deqp_arithconst2_negmat3_fs`, a mat3's columns in the fragment walk,
//! loses the products of its odd lanes when it is let through.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_arithconst2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The constant-product refusal's message.
const TEXT_CPROD: &str = "a constant product in a shape Mesa's algebraic rules move or fold";

/// The references the lowering made byte-equal (whole names).
const LOWERED: &[&str] = &[
    /* `-2.0 * a` of a mediump mat2, vertex (`functions.datatypes.mat2_vertex`):
     * `FADD.v2f16 r0, r0^, r0^`, `FADD.v2f16 r0, r0^.neg, 0x0.neg` per column */
    "deqp_constprod_litfirst_mat_vs",
    /* the same, fragment (`mat2_fragment`): the isOk harness's subtraction
     * fuses, `FMA.v2f16 r0, 0x40000000.neg.h11, r0^, u2.w0.neg`, the
     * literal first */
    "deqp_constprod_litfirst_mat_fs",
    "deqp_cfold4_fn_datatypes_mat2_fs",
    /* a mat4's columns, fragment (`mat4_fragment`): two pairs each */
    "deqp_arithconst2_negmat4_fs",
];

/// The references the old walks refuse, with the text that refused them when
/// written (printed only). The shader NIR path gives Mesa's words.
const REFUSED: &[(&str, &str)] = &[
    /* a mat3's columns, fragment (`mat3_fragment`): glsl.rs refuses */
    ("deqp_arithconst2_negmat3_fs", TEXT_CPROD),
    /* a mat3's and a mat4's columns, vertex (`mat3_vertex`, `mat4_vertex`):
     * the fp16 pair arm does not take them, the fp32 walk refuses */
    ("deqp_cfold3_fn_datatypes_mat3_vs", TEXT_CPROD),
    ("deqp_arithconst2_negmat4_vs", TEXT_CPROD),
];

#[test]
fn litfirst_mat_vs() {
    mali_ref::assert_matches("deqp_constprod_litfirst_mat_vs");
}

#[test]
fn litfirst_mat_fs() {
    mali_ref::assert_matches("deqp_constprod_litfirst_mat_fs");
}

#[test]
fn cfold4_fn_datatypes_mat2_fs() {
    mali_ref::assert_matches("deqp_cfold4_fn_datatypes_mat2_fs");
}

#[test]
fn negmat4_fs() {
    mali_ref::assert_matches("deqp_arithconst2_negmat4_fs");
}

/// Each of [`LOWERED`] is byte-equal. Each of [`REFUSED`] is byte-equal on
/// the shader NIR path; on the old walks it is refused as a gap or
/// byte-equal, never compiled to other words.
#[test]
fn outcomes() {
    let mut bad = Vec::new();
    for name in LOWERED {
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: no longer byte-equal: {}", d[0])),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    for (name, text) in REFUSED {
        if cfg!(mali_snir) {
            mali_ref::assert_matches(name);
        } else {
            bad.extend(mali_ref::unlowered_change(name, &mali_ref::outcome(name), mali_ref::Product::Equal, text));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every `deqp_arithconst2_*` reference on disk has its outcome here.
#[test]
fn every_reference_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_owned))
        .filter(|n| n.starts_with("deqp_arithconst2_"))
        .collect();
    on_disk.sort_unstable();
    let mut listed: Vec<String> = LOWERED
        .iter()
        .copied()
        .chain(REFUSED.iter().map(|(n, _)| *n))
        .filter(|n| n.starts_with("deqp_arithconst2_"))
        .map(str::to_owned)
        .collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_arithconst2_* reference has no outcome here");
}
