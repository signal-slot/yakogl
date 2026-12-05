// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_mpunif_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-mpunif`,
//! `docs/notes/mali-deqp-mpunif.md`) against the Mali online compiler: the
//! shapes of the mediump fragment-shader uniform refusal (`MaliError::
//! FsUniform`) that no existing `deqp_*` reference covers. One is taken by
//! a lowering (`sub_lp_mat2_float`); the rest are `#[ignore]`d, and `refusals_pinned`
//! runs now and holds each one's exact refusal text, so a lowering must move
//! its pin.
//!
//! HOST-ONLY at 7a91313bb: `tools/mali/deqp-host-measure.sh` over the 5,838
//! cases of `refusals.tsv` of `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`
//! (VK-GL-CTS 93bca01). 118 refuse first with this text (stage `fs`); 74 have
//! a refusing fragment source equal to an existing `deqp_*` reference's, 44
//! do not. The shapes of those 44 (counts are cases; the programs of
//! mediump/lowp twins differ only in the precision):
//!
//! | Shape | Cases | Example case | Reference |
//! |---|--:|---|---|
//! | mediump `mat2` uniform times a varying `float` | 2 | `shaders.matrix.mul.uniform_mediump_mat2_float_fragment` | **`mul_mat2_float`** |
//! | varying `vec2` times a `mat2` uniform | 2 | `shaders.matrix.mul.uniform_mediump_vec2_mat2_fragment` | **`mul_vec2_mat2`** |
//! | varying `mat4` times a `mat4` uniform | 2 | `shaders.matrix.mul.uniform_mediump_mat4_mat4_fragment` | **`mul_mat4_mat4`** |
//! | varying `mat2` times a `mat2` uniform | 2 | `shaders.matrix.mul.dynamic_mediump_mat2_mat2_fragment` | **`mul_dyn_mat2`** |
//! | `res *= u_in1` with a `mat2` uniform | 2 | `shaders.matrix.mul_assign.dynamic_mediump_mat2_fragment` | **`muas_dyn_mat2`** |
//! | lowp `mat4` uniform divided by a `float` uniform | 1 | `shaders.matrix.div.uniform_lowp_mat4_float_fragment` | **`div_lp_mat4_float`** |
//! | `matrixCompMult` of a varying and a `mat4` uniform, lowp | 1 | `shaders.matrix.matrixcompmult.dynamic_lowp_mat4_mat4_fragment` | **`cmult_dyn_lp_mat4`** |
//! | lowp `mat2` uniform minus a varying `float` | 1 | `shaders.matrix.sub.uniform_lowp_mat2_float_fragment` | **`sub_lp_mat2_float`** |
//! | left: lowp twins of the mediump matrix programs above (`mul.*_lowp_{mat2_mat2,vec3_mat3,vec4_mat4}`) | 3 | `shaders.matrix.mul.uniform_lowp_vec3_mat3_fragment` | the mediump twin's |
//! | left: random programs of the fsunif7 shapes G1-G8 (other seeds, `combined` twins) | 22 | `shaders.random.basic_expression.combined.29` | `deqp_fsunif7_*` |
//! | left: `fragment_ops.interaction.basic_shader.99`, `random.swizzle.fragment.30` | 2 | `shaders.random.swizzle.fragment.30` | none (operand forms) |
//! | left: `random.texture.fragment.141`, `matrix.mul_assign.dynamic_highp_mat3`, `struct.uniform.dynamic_loop_struct_array`, `uniform_api.random.23` | 4 | `uniform_api.random.23` | `deqp_fsunif4_s5_conv_fs_63`, `deqp_fsunires_*`, none (no Mesa draw) |
//!
//! All eight draw with `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim` (`--uniform-values`); the shaders are the programs
//! dEQP-GLES2 writes, verbatim.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_mpunif
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the compiler makes byte-equal: `sub_lp_mat2_float`, the
/// column-first matrix lanes (plan #377 item lower-fsunif-colfirst, nir_fs.rs
/// `column_first`).
const MATCHED: &[&str] = &["sub_lp_mat2_float"];

/// The refusal of every refused one, without the `Valhall: ` prefix and the
/// ` is not lowered yet` suffix.
const FS_UNIFORM: &str = "a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp";

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] = &[
    ("mul_mat2_float", FS_UNIFORM),
    ("mul_vec2_mat2", FS_UNIFORM),
    ("mul_mat4_mat4", FS_UNIFORM),
    ("mul_dyn_mat2", FS_UNIFORM),
    ("muas_dyn_mat2", FS_UNIFORM),
    ("div_lp_mat4_float", FS_UNIFORM),
    ("cmult_dyn_lp_mat4", FS_UNIFORM),
];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_mpunif_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_mpunif_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_mpunif_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// mediump `mat2` uniform times a varying `float`; stands for `mul.uniform_{mediump,lowp}_mat2_float_fragment`, `sub.uniform_lowp_mat2_float` family (mat2 half pair times a varying float) (2 cases).
#[test]
#[ignore = "refused: FsUniform (matrix halves of two words)"]
fn mul_mat2_float() {
    mali_ref::assert_matches("deqp_mpunif_mul_mat2_float");
}

/// varying `vec2` times a `mat2` uniform; stands for `mul.uniform_{mediump,lowp}_vec2_mat2_fragment` (2 cases).
#[test]
#[ignore = "refused: FsUniform (matrix halves of two words)"]
fn mul_vec2_mat2() {
    mali_ref::assert_matches("deqp_mpunif_mul_vec2_mat2");
}

/// varying `mat4` times a `mat4` uniform; stands for `mul.uniform_{mediump,lowp}_mat4_mat4_fragment` (2 cases).
#[test]
#[ignore = "refused: FsUniform (matrix halves of two words)"]
fn mul_mat4_mat4() {
    mali_ref::assert_matches("deqp_mpunif_mul_mat4_mat4");
}

/// varying `mat2` times a `mat2` uniform; stands for `mul.dynamic_{mediump,lowp}_mat2_mat2_fragment` (2 cases).
#[test]
#[ignore = "refused: FsUniform (matrix halves of two words)"]
fn mul_dyn_mat2() {
    mali_ref::assert_matches("deqp_mpunif_mul_dyn_mat2");
}

/// `res *= u_in1` with a `mat2` uniform; stands for `mul_assign.dynamic_{mediump,lowp}_mat2_fragment` (2 cases).
#[test]
#[ignore = "refused: FsUniform (matrix halves of two words)"]
fn muas_dyn_mat2() {
    mali_ref::assert_matches("deqp_mpunif_muas_dyn_mat2");
}

/// lowp `mat4` uniform divided by a `float` uniform; stands for `div.uniform_lowp_mat4_float_fragment` (1 case).
#[test]
#[ignore = "refused: FsUniform (matrix halves of two words)"]
fn div_lp_mat4_float() {
    mali_ref::assert_matches("deqp_mpunif_div_lp_mat4_float");
}

/// `matrixCompMult` of a varying and a `mat4` uniform, lowp; stands for `matrixcompmult.dynamic_lowp_mat4_mat4_fragment` (1 case).
#[test]
#[ignore = "refused: FsUniform (matrix halves of two words)"]
fn cmult_dyn_lp_mat4() {
    mali_ref::assert_matches("deqp_mpunif_cmult_dyn_lp_mat4");
}

/// lowp `mat2` uniform minus a varying `float`; stands for `sub.uniform_lowp_mat2_float_fragment` (1 case).
#[test]
fn sub_lp_mat2_float() {
    mali_ref::assert_matches("deqp_mpunif_sub_lp_mat2_float");
}
