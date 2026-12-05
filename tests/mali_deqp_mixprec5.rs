// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_mixprec5_*` reference
//! (Mesa 26.2.1 drm-shim, plan #402 item `ref-mixprec5`,
//! `docs/notes/mali-deqp-mixprec5.md`) against the Mali online compiler.
//! The references are shapes of the two refusals "a fragment shader that
//! mixes highp and mediump or lowp float values" (MIX, 168 Fail on the board)
//! and "a fragment varying load or conversion of a form no reference draws"
//! (LOAD, 50 Fail) at 8ff01055 (`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-
//! 8ff01055/refusals.tsv`) that no existing `deqp_*` fragment shader draws:
//! each source is the verbatim shader of a HOST-ONLY run of
//! `tools/mali/deqp-host-measure.sh` at the tip (VK-GL-CTS 93bca01), checked
//! byte for byte against every `tools/mali/testdata/*.frag`. Drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (GPU g610, `--uniform-values`).
//!
//! ```text
//! reference         dEQP-GLES2.functional.shaders.operator.*       text  the shape
//! mulasg_vec3_float binary_operator.*_assign_*.highp_vec3_float   LOAD  `vec3 *= float` (mul_assign_result), highp varyings, into color.xyz
//! div_vec2_float    binary_operator.div.highp_vec2_float          LOAD  `vec2 / float`, highp varyings, into color.yz
//! refract_vec2      geometric.refract.highp_vec2_float            LOAD  refract(vec2, vec2, float), three highp varyings, into color.yz
//! length_vec3       geometric.length.highp_vec3                   LOAD  length of a highp vec3, into color.x
//! mod_vec2_float    common_functions.mod.highp_vec2_float         LOAD  mod(vec2, float), into color.yz
//! lt_vec3           float_compare.lessThan.highp_vec3             MIX   lessThan on a highp vec3 pair, bvec3 into color.xyz
//! ```
//!
//! Since plan #402's `lower-mixprec3`, `lt_vec3` is byte-equal
//! ([`MATCHED`]) and `length_vec3` meets the MIX text past its varying load;
//! since plan #377's `lower-mixprec2-4c` it is byte-equal too.
//! Since plan #402's `lower-mixprec5`, `mulasg_vec3_float` and
//! `div_vec2_float` are byte-equal, and `refract_vec2` and `mod_vec2_float`
//! meet the gl_FragColor lane text past their varying loads. Since plan
//! #377's `lower-mixprec2-g23`, `mod_vec2_float` is byte-equal (group G3).
//! Every other reference is refused at the tip, so its test is `#[ignore]`d
//! and [`refusals_pinned`] (running) holds its refusal and checks that every
//! `deqp_mixprec5_*` reference on disk is listed. The lowering that lifts one
//! removes its `ignore` and moves it from [`REFUSED`] to [`MATCHED`] in the
//! same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_mixprec5
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const FORM: &str = "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The references byte-equal now: `lt_vec3` since plan #402's
/// lower-mixprec3 (its highp compare kept fp32, `FCMP_OR.f32`, nir_fs.rs
/// `walk_nodes`); `mulasg_vec3_float` and `div_vec2_float` since plan
/// #402's lower-mixprec5 (the whole highp `v_in0` beside the read `v_in1.x`
/// packed in one slot as Mesa's link does, nir_fs.rs `layout`);
/// `length_vec3` since plan #377's lower-mixprec2-4c (M2-4c: `sqrt` of the
/// highp sum of squares stays fp32, `FRSQ.f32` then `FRCP.f32`, nir_fs.rs
/// `hp32_op`); `mod_vec2_float` since plan #377's lower-mixprec2-g23
/// (G3: the `mod`'s `ffma` stays fp32 with the negation moved to `y`,
/// nir_fs.rs `hp_mod`).
const MATCHED: &[&str] = &["lt_vec3", "mulasg_vec3_float", "div_vec2_float", "length_vec3", "mod_vec2_float"];

/// Every refused reference with its whole refusal text.
const REFUSED: &[(&str, &str)] = &[
    /* its varying load lowered since plan #402's lower-mixprec5: the
     * highp result's lanes into the mediump colour's `* 0.5 + 0.5` are next.
     * Left by plan #377's lower-mixprec2-g23 (G3): the island needs the
     * compare and the select (`FCMP_OR.f32.lt`, `CSEL.u32`), and Mesa's
     * words reassociate `eta * eta * x` as `eta * (eta * x)`
     * (docs/notes/mali-mixprec2-lowering.md section 9) */
    ("refract_vec2", FORM),
];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_mixprec5_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_mixprec5_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_mixprec5_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
fn mulasg_vec3_float() {
    mali_ref::assert_matches("deqp_mixprec5_mulasg_vec3_float");
}

#[test]
fn div_vec2_float() {
    mali_ref::assert_matches("deqp_mixprec5_div_vec2_float");
}

#[test]
#[ignore = "refused: a gl_FragColor lane other than the varying's own lane or a constant; pinned by refusals_pinned"]
fn refract_vec2() {
    mali_ref::assert_matches("deqp_mixprec5_refract_vec2");
}

#[test]
fn length_vec3() {
    mali_ref::assert_matches("deqp_mixprec5_length_vec3");
}

#[test]
fn mod_vec2_float() {
    mali_ref::assert_matches("deqp_mixprec5_mod_vec2_float");
}

#[test]
fn lt_vec3() {
    mali_ref::assert_matches("deqp_mixprec5_lt_vec3");
}
