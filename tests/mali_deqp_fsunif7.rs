// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_fsunif7_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-fsunif7`,
//! `docs/notes/mali-deqp-fsunif7.md`) against the Mali online compiler: the
//! shapes of the mediump fragment-shader uniform refusal (`MaliError::
//! FsUniform`) that neither `deqp_fsunif5` nor `deqp_fsunif6` (nor an older
//! reference) covers. Plan #377 item `lower-res3-select` made G4 and G8
//! byte-equal (`MATCHED`, `docs/notes/mali-deqp-misc.md`); every other
//! reference is `#[ignore]`d, and `refusals_pinned` runs now and holds each
//! one's exact refusal text (the fragment shader's), so a lowering must move
//! its pin.
//!
//! HOST-ONLY at 6bcdc354: `tools/mali/deqp-host-measure.sh` over the 5,838
//! cases of `refusals.tsv` of the slices
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (VK-GL-CTS 93bca01
//! with the yakogl target). **151** refuse first with this text on the host.
//! 89 have a refusing fragment source equal to an existing `deqp_*`
//! reference's (`deqp_fsunif6_*` of the pending `ref-fsunif6` included);
//! **62** do not. Those went through `mali_ref::compile_pair` in a scratch
//! copy where every raise of `FsUniform` printed its `file:line` (the last
//! one printed is the site) and the operand arms printed the offending pair
//! node. A shape is (site, operation, which operand is the uniform's half,
//! the other operand's kind). Sites are line numbers at 6bcdc354:
//!
//! | Shape | Site | Cases | Example case | Reference |
//! |---|---|--:|---|---|
//! | **G1**: half times a constant pair, the constant not first (`FMUL`/`FFMA`) | `nir_fs.rs:17374` | 7 | `shaders.random.basic_expression.fragment.26` | **`mul_const_bexpr26`** |
//! | **G2**: half plus a constant pair, the constant first | `nir_fs.rs:17374` | 6 | `shaders.random.scalar_conversion.fragment.34` | **`add_const_sconv34`** |
//! | **G3**: `initial` bool/bvec4 `multiple_nested_structs_arrays`, words read apart | `mod.rs:1856` | 4 | `uniform_api.value.initial.render.multiple_nested_structs_arrays.fragment` | **`initial_multi_nested_fs`** |
//! | **G4**: half times a converted lane (`Mk`) | `nir_fs.rs:17374` | 4 | `shaders.random.basic_expression.fragment.80` | **`mul_mk_bexpr80`** |
//! | **G5**: half plus a lane (`Mk` or a varying's half) | `nir_fs.rs:17374` | 4 | `shaders.random.conditionals.fragment.78` | **`add_lane_cond78`** |
//! | **G6**: a half-and-lane `vec2` in a sum | `nir_fs.rs:17392` | 4 | `shaders.random.basic_expression.fragment.34` | **`add_pack_bexpr34`** |
//! | **G7**: half times an `FFMA` tree | `nir_fs.rs:17374` | 3 | `shaders.random.basic_expression.fragment.24` | **`mul_tree_bexpr24`** |
//! | **G8**: a lane or a varying pair times the half (second) | `nir_fs.rs:17374` | 3 | `shaders.random.scalar_conversion.fragment.76` | **`mul_lane_sconv76`** |
//! | left: matrix halves of two words (mat2*float, mat4*mat4, vec2*mat2, dynamic mat2*mat2, mul_assign dynamic mat2) | `nir_fs.rs:14856` | 10 | `shaders.matrix.mul.uniform_mediump_mat2_float_fragment` | none (2 cases each) |
//! | left: lowp twins of referenced mediump matrix programs | `nir_fs.rs:14856` | 6 | `shaders.matrix.mul.uniform_lowp_vec3_mat3_fragment` | the mediump twin's |
//! | left: fp32 words not consecutive (`mul_assign.dynamic_highp_mat3`, `struct.uniform.dynamic_loop_struct_array`) | `nir_fs.rs:13991` | 2 | `shaders.matrix.mul_assign.dynamic_highp_mat3_fragment` | `deqp_fsunires_{highp_mat3_dyn_mul,struct_loop_array}` (same site) |
//! | left: smaller operand forms (`FADD` of an `FNEG`, a negated half, colour) | `nir_fs.rs:17374`, `:14344`, `:14954` | 7 | `shaders.random.scalar_conversion.fragment.62` | none / `deqp_texmiscres_fcm_rnd_cmp_ops` |
//! | left: `texture.fragment.141` (`deqp_fsunif4_s5_conv_fs_63`'s form) | `nir_fs.rs:17392` | 1 | | `deqp_fsunif4_s5_conv_fs_63` |
//! | left: a float uniform past the 64th row | `mod.rs:1775` | 1 | `uniform_api.random.23` | none (no Mesa draw) |
//!
//! The references, each the program dEQP-GLES2 writes for its case,
//! verbatim (`.license` names the case); all drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`
//! (`--uniform-values`). A `_fragment` case and its `_combined` twin share
//! the fragment shader.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsunif7
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the compiler makes byte-equal.
const MATCHED: &[&str] = &[
    /* lower-res3-select: a product of two `vec2`s beside constants, one of
     * a uniform's half, the second factor's `MKVEC` made first */
    "mul_mk_bexpr80",
    "mul_lane_sconv76",
];

/// The refusal of every refused one, without the `Valhall: ` prefix and the
/// ` is not lowered yet` suffix.
const FS_UNIFORM: &str = "a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp";

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] = &[
    ("mul_const_bexpr26", FS_UNIFORM),
    ("add_const_sconv34", FS_UNIFORM),
    ("initial_multi_nested_fs", FS_UNIFORM),
    ("add_lane_cond78", FS_UNIFORM),
    ("add_pack_bexpr34", FS_UNIFORM),
    ("mul_tree_bexpr24", FS_UNIFORM),
];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_fsunif7_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_fsunif7_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_fsunif7_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// G1: a uniform's half times a constant pair, the constant second
/// (`FMUL`, and the `FFMA` it folds into); stands for
/// `basic_expression.{fragment,combined}.{26,29}`,
/// `scalar_conversion.*.48`, `swizzle.fragment.48` (7 cases).
#[test]
#[ignore = "refused: FsUniform (half times a constant, nir_fs.rs:17374)"]
fn mul_const_bexpr26() {
    mali_ref::assert_matches("deqp_fsunif7_mul_const_bexpr26");
}

/// G2: a uniform's half plus a constant pair, the constant first; stands
/// for `scalar_conversion.*.{34,99}`, `basic_expression.*.44` (6 cases).
#[test]
#[ignore = "refused: FsUniform (half plus a constant, constant first, nir_fs.rs:17374)"]
fn add_const_sconv34() {
    mali_ref::assert_matches("deqp_fsunif7_add_const_sconv34");
}

/// G3: the `initial` form of `multiple_nested_structs_arrays` (every bool
/// leaf compared with `false`; its `assigned` twin is
/// `deqp_fsunif2_multi_nested`); stands for `value.initial.{get_uniform,
/// render}.multiple_nested_structs_arrays.{fragment,both}` (4 cases).
#[test]
#[ignore = "refused: FsUniform (bool struct members read apart, mod.rs:1856)"]
fn initial_multi_nested_fs() {
    mali_ref::assert_matches("deqp_fsunif7_initial_multi_nested_fs");
}

/// G4: a uniform's half times a converted lane (`Mk`); stands for
/// `basic_expression.*.80`, `conditionals.*.55` (4 cases).
#[test]
fn mul_mk_bexpr80() {
    mali_ref::assert_matches("deqp_fsunif7_mul_mk_bexpr80");
}

/// G5: a uniform's half plus a lane (a converted lane, a varying's half);
/// stands for `conditionals.*.78`, `scalar_conversion.*.13` (4 cases).
#[test]
#[ignore = "refused: FsUniform (half plus a lane, nir_fs.rs:17374)"]
fn add_lane_cond78() {
    mali_ref::assert_matches("deqp_fsunif7_add_lane_cond78");
}

/// G6: the `vec2` of a uniform's half and another lane in a sum
/// (`Pairs::half_lane`, drawn only in a product); stands for
/// `basic_expression.*.34`, `scalar_conversion.*.45` (4 cases).
#[test]
#[ignore = "refused: FsUniform (half-and-lane vec2 in a sum, nir_fs.rs:17392)"]
fn add_pack_bexpr34() {
    mali_ref::assert_matches("deqp_fsunif7_add_pack_bexpr34");
}

/// G7: a uniform's half times an `FFMA` tree; stands for
/// `basic_expression.*.24`, `fragment_ops.interaction.basic_shader.99`
/// (3 cases).
#[test]
#[ignore = "refused: FsUniform (half times an FFMA tree, nir_fs.rs:17374)"]
fn mul_tree_bexpr24() {
    mali_ref::assert_matches("deqp_fsunif7_mul_tree_bexpr24");
}

/// G8: a lane or a varying pair times a uniform's half, the half second;
/// stands for `scalar_conversion.*.76`, `swizzle.fragment.30` (3 cases).
#[test]
fn mul_lane_sconv76() {
    mali_ref::assert_matches("deqp_fsunif7_mul_lane_sconv76");
}
