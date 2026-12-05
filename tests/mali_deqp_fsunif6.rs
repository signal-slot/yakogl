// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_fsunif6_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-fsunif6`,
//! `docs/notes/mali-deqp-fsunif6.md`) against the Mali online compiler:
//! shapes of the mediump fragment-shader uniform refusal that neither
//! `deqp_fsunif5` nor any older `deqp_*` reference covers. `mat2_div_float_lowp` and `mat2_sub_float` are taken now (byte-equal at the tip, the
//! first refusal moved on); the other six are `#[ignore]`d, and `refusals_pinned` runs
//! now and holds each one's exact refusal text.
//!
//! HOST-ONLY at 45cc999e7: `tools/mali/deqp-host-measure.sh` over the 5,838
//! cases of `refusals.tsv` of the slices
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`: **146** cases refuse
//! first with this text; 72 of them have a fragment source that no existing
//! reference equals (the other 74 are covered by `deqp_fsunif4/5`,
//! `deqp_unif2_*`, `deqp_fsunires_*`, `deqp_fsunif_*`).
//!
//! | Reference | Shape | Example dEQP case | Cases (same program) | Stands for |
//! |---|---|---|--:|---|
//! | `initial_struct_in_array_fs` | N1i | `uniform_api.value.initial.render.struct_in_array.bool_bvec4_fragment` | 4 | `initial` struct_in_array fragment/both and get_uniform: every compare `false` |
//! | `initial_nested_fs` | N1i | `uniform_api.value.initial.render.nested_structs_arrays.bool_bvec4_fragment` | 4 | `initial` nested_structs_arrays, same |
//! | `mat2_add_float_lowp` | M1 | `shaders.matrix.add.uniform_lowp_mat2_float_fragment` | 1 | lowp mat2 + float |
//! | `mat2_sub_float` | M1 | `shaders.matrix.sub.uniform_mediump_mat2_float_fragment` | 1 | mediump mat2 - varying float |
//! | `mat4_mul_float` | M2 | `shaders.matrix.mul.uniform_mediump_mat4_float_fragment` | 1 | mediump mat4 * float |
//! | `mat2_div_float_lowp` | M3 | `shaders.matrix.div.uniform_lowp_mat2_float_fragment` | 1 | lowp mat2 / float |
//! | `mat4_div_mat4_lowp` | M3 | `shaders.matrix.div.uniform_lowp_mat4_mat4_fragment` | 1 | lowp mat4 / mat4 |
//! | `rsg_basic_expr14` | R1 | `shaders.random.basic_expression.fragment.14` | 2 | random expression, a uniform half beside a constant |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsunif6
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the compiler makes byte-equal: `mat2_div_float_lowp` since the tip moved past 45cc999e7;
/// `mat2_sub_float` since the column-first matrix lanes (plan #377 item lower-fsunif-colfirst,
/// nir_fs.rs `column_first`).
const MATCHED: &[&str] = &["mat2_div_float_lowp", "mat2_sub_float"];

const FS_UNIFORM: &str = "a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp";

const FS_OPERAND: &str = "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet";

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] = &[
    ("initial_struct_in_array_fs", FS_UNIFORM),
    ("initial_nested_fs", FS_UNIFORM),
    ("mat2_add_float_lowp", FS_UNIFORM),
    ("mat4_mul_float", FS_UNIFORM),
    ("mat4_div_mat4_lowp", FS_OPERAND),
    ("rsg_basic_expr14", FS_UNIFORM),
];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_fsunif6_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_fsunif6_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_fsunif6_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// N1i: `initial` struct_in_array fragment/both and get_uniform: every compare `false`.
#[test]
#[ignore = "refused: FsUniform"]
fn initial_struct_in_array_fs() {
    mali_ref::assert_matches("deqp_fsunif6_initial_struct_in_array_fs");
}

/// N1i: `initial` nested_structs_arrays, same.
#[test]
#[ignore = "refused: FsUniform"]
fn initial_nested_fs() {
    mali_ref::assert_matches("deqp_fsunif6_initial_nested_fs");
}

/// M1: lowp mat2 + float.
#[test]
#[ignore = "refused: FsUniform"]
fn mat2_add_float_lowp() {
    mali_ref::assert_matches("deqp_fsunif6_mat2_add_float_lowp");
}

/// M1: mediump mat2 - varying float.
#[test]
fn mat2_sub_float() {
    mali_ref::assert_matches("deqp_fsunif6_mat2_sub_float");
}

/// M2: mediump mat4 * float.
#[test]
#[ignore = "refused: FsUniform"]
fn mat4_mul_float() {
    mali_ref::assert_matches("deqp_fsunif6_mat4_mul_float");
}

/// M3: lowp mat2 / float.
#[test]
fn mat2_div_float_lowp() {
    mali_ref::assert_matches("deqp_fsunif6_mat2_div_float_lowp");
}

/// M3: lowp mat4 / mat4.
#[test]
#[ignore = "refused: FsOperand"]
fn mat4_div_mat4_lowp() {
    mali_ref::assert_matches("deqp_fsunif6_mat4_div_mat4_lowp");
}

/// R1: random expression, a uniform half beside a constant.
#[test]
#[ignore = "refused: FsUniform"]
fn rsg_basic_expr14() {
    mali_ref::assert_matches("deqp_fsunif6_rsg_basic_expr14");
}
