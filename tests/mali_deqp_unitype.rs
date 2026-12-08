// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_unitype_*` reference (Mesa
//! 26.2.1, plan #377 item `ref-unitype`, `docs/notes/mali-deqp-unitype.md`)
//! against the Mali online compiler. The ones the unitype lowering takes run
//! ([`MATCHED`]); the rest are `#[ignore]`d with their refusal and the
//! family that lowers it. `refusals_pinned` runs now and holds each
//! refusal's exact text (the VS one when the VS refuses, it is compiled
//! first; otherwise the FS one), so a lowering must move its pin;
//! `differences_pinned` holds the ones that compile with other words than
//! Mesa's (the VS fp16 arithmetic of mediump values, which Mesa computes at
//! 16 bits and the vertex walk at 32).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_unitype
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the lowering makes byte-equal (`vsstruct_partial` and
/// `vsstruct_rip` since plan #377's lower-intval-1 took the `isOk` result in
/// the fragment colour, `bool_colour`; `fsmat4_mediump` since its constop
/// lowering took a `vec4(.., 1.0)` colour lane beside a computed one;
/// `fsmat2_mediump`, `vsmat2_mediump` and `vsmat3_mediump` since
/// lower-unitype: the mat2 columns' `vec16.rs` chunks and the vertex
/// walk's fp16 arithmetic of fp16 uniform words and narrowed mediump
/// attributes, nir.rs `vs_alu16u`). Since plan #377's spike-unitype-rest:
/// `vsmat3_lowp` (the 1.0 kept in the flat `.v4` beside fp16 arithmetic
/// of uniforms, nir.rs `uniform_sum16`), `vsapi_mat2` (the fp16 compare
/// of the lanes' `fmax`, `vs_cmp_and`), `vsstruct_add` (`(x + d) - d` is
/// `x`, the unread varying dropped; the two narrowed members one
/// `V2F32_TO_V2F16`), `depthrange_fs` (`diff * 0.5 + 0.5` at fp32,
/// `Leaf::Wide32`), `vsbvec3` (the OR of z and y first, Mesa's FAU order
/// through `bi_opt_reorder_push`), `fsivec4` (`Leaf::IntWide` beside the
/// `.ba` texels; the vertex `mat4 * vec4` in fp16 pairs of every column
/// word, `vs_pair16`) and `vsmat3_light` (a struct array element's member
/// precision, mod.rs `uniform_precision`).
const MATCHED: &[&str] = &[
    "fsmulti",
    "vsmat2_highp",
    "vsmat3_highp",
    "fshighp_color",
    "depthrange_vs",
    "fsmat4_mediump",
    "vsstruct_partial",
    "vsstruct_rip",
    "fsmat2_mediump",
    "vsmat2_mediump",
    "vsmat3_mediump",
    "vsmat3_lowp",
    "vsapi_mat2",
    "vsstruct_add",
    "depthrange_fs",
    "vsbvec3",
    "fsivec4",
    "vsmat3_light",
    /* the column sums of a matrix uniform plus a lane alone (plan #387
     * mali-train-3a, opform O2: nir_fs.rs `uniform_lane_sum`) */
    "fsmat3_mediump",
    /* the fp32 struct members `m0`, `m1.xyzw` narrowed where a mediump
     * reader reads them (plan #377 lower-vsunif-prec: nir.rs `vs_lane16`'s
     * 32-bit uniform arm, `vs_narrow_uniform`), joined `(m0, x)`, `(y, z)`
     * and `w` alone by the block's words, `m1` rebuilt in `MKVEC` pairs for
     * the reads through `compare_vec4`'s parameter (`vs_member_lane16`) */
    "vsapi_struct",
    /* a random-shader reference the compiler already matches */
    "other_expr46",
    /* a uniform's half and a constant as one `vec2` operand in three more
     * places (lower-unitype-other-int, nir_fs.rs `select`'s `drawn`): first
     * in a sum no operation reads, the constant first; first in a product
     * an `ffma` takes, the half first; second in a product with a
     * varying's pair */
    "other_sconv99",
    "other_expr29",
    "intuni_swizzle30",
];

/// The references that compile with other words than Mesa's (none now).
const DIFFERS: &[&str] = &[];

/// Every refused reference with its refusal, without the `Valhall: `
/// prefix and the ` is not lowered yet` suffix.
/// The fragment-shader uniform refusal of the random-shader references
/// (`intuni_*`, `other_*`: Mesa 26.2.1 references of the 37305608 tree's
/// refused cases, made before their lowering; the mediump-uniform family
/// lowers them).
const MEDIUMP_FS_UNIFORM: &str = "a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp";

/// The operand-form refusal: `other_cond55` passes the uniform guard since
/// plan #377's lower-mixprec2-g1 (d66735bf0, the fp32 int sum beside fp16
/// lanes) and stops at a lane's place in a sum.
const FS_OPERAND_FORM: &str = "a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first)";

/// Why each still refuses (lower-unitype-other-int, docs/notes/mali-deqp-unitype.md):
/// `intuni_expr44` Mesa folds `(x + a) + b` into one `FADD_IMM`;
/// `other_sconv13` Mesa adds the constant pair before the varying's;
/// `intuni_sconv45` and `intuni_sconv62` stop at the operand form behind
/// the uniform guard; `intuni_tex141` is another program (no varying load);
/// `intuni_sconv26` and `other_cond26` need the vector negation of the half
/// and its constant and a vector sum beside a constant lane;
/// `intuni_swizzle48` and `other_sconv48` stop at `hp_at_fp16`.
const REFUSED: &[(&str, &str)] = &[
    ("intuni_expr44", MEDIUMP_FS_UNIFORM),
    ("intuni_sconv26", MEDIUMP_FS_UNIFORM),
    ("intuni_sconv45", MEDIUMP_FS_UNIFORM),
    ("intuni_sconv62", MEDIUMP_FS_UNIFORM),
    ("intuni_swizzle48", MEDIUMP_FS_UNIFORM),
    ("intuni_tex141", MEDIUMP_FS_UNIFORM),
    ("other_cond26", MEDIUMP_FS_UNIFORM),
    ("other_cond55", FS_OPERAND_FORM),
    ("other_sconv13", MEDIUMP_FS_UNIFORM),
    ("other_sconv48", MEDIUMP_FS_UNIFORM),
];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_unitype_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = REFUSED
        .iter()
        .map(|(n, _)| *n)
        .chain(MATCHED.iter().copied())
        .chain(DIFFERS.iter().copied())
        .map(str::to_string)
        .collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_unitype_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_unitype_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
fn differences_pinned() {
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_unitype_{name}"));
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        assert!(!mali_ref::differences(&r, &pair).is_empty(), "{name}: now byte-equal; move it to MATCHED");
    }
}

#[test]
fn vsmat2_highp() {
    mali_ref::assert_matches("deqp_unitype_vsmat2_highp");
}

#[test]
fn vsmat3_highp() {
    mali_ref::assert_matches("deqp_unitype_vsmat3_highp");
}

#[test]
fn vsmat3_light() {
    mali_ref::assert_matches("deqp_unitype_vsmat3_light");
}

#[test]
fn vsmat2_mediump() {
    mali_ref::assert_matches("deqp_unitype_vsmat2_mediump");
}

#[test]
fn vsmat3_mediump() {
    mali_ref::assert_matches("deqp_unitype_vsmat3_mediump");
}

#[test]
fn vsmat3_lowp() {
    mali_ref::assert_matches("deqp_unitype_vsmat3_lowp");
}

#[test]
fn vsapi_mat2() {
    mali_ref::assert_matches("deqp_unitype_vsapi_mat2");
}

#[test]
fn vsstruct_partial() {
    mali_ref::assert_matches("deqp_unitype_vsstruct_partial");
}

#[test]
fn vsstruct_add() {
    mali_ref::assert_matches("deqp_unitype_vsstruct_add");
}

#[test]
fn vsstruct_rip() {
    mali_ref::assert_matches("deqp_unitype_vsstruct_rip");
}

#[test]
fn vsapi_struct() {
    mali_ref::assert_matches("deqp_unitype_vsapi_struct");
}

/// Drawn with `--uniform-values`: the bvec3 is true, false, true.
#[test]
fn vsbvec3() {
    mali_ref::assert_matches("deqp_unitype_vsbvec3");
}

#[test]
fn fshighp_color() {
    mali_ref::assert_matches("deqp_unitype_fshighp_color");
}

#[test]
fn depthrange_vs() {
    mali_ref::assert_matches("deqp_unitype_depthrange_vs");
}

#[test]
fn depthrange_fs() {
    mali_ref::assert_matches("deqp_unitype_depthrange_fs");
}

#[test]
fn fsmat2_mediump() {
    mali_ref::assert_matches("deqp_unitype_fsmat2_mediump");
}

/// Byte-equal since plan #387 mali-train-3a (opform O2): the column sums
/// of `u_in0 + v_coords`, an operation second in a sum (the shader is
/// deqp_opform_matadd_uniform's).
#[test]
fn fsmat3_mediump() {
    mali_ref::assert_matches("deqp_unitype_fsmat3_mediump");
}

#[test]
fn fsmat4_mediump() {
    mali_ref::assert_matches("deqp_unitype_fsmat4_mediump");
}

#[test]
fn other_expr46() {
    mali_ref::assert_matches("deqp_unitype_other_expr46");
}

#[test]
fn other_sconv99() {
    mali_ref::assert_matches("deqp_unitype_other_sconv99");
}

#[test]
fn other_expr29() {
    mali_ref::assert_matches("deqp_unitype_other_expr29");
}

#[test]
fn intuni_swizzle30() {
    mali_ref::assert_matches("deqp_unitype_intuni_swizzle30");
}

#[test]
fn fsivec4() {
    mali_ref::assert_matches("deqp_unitype_fsivec4");
}

/// Its float, ivec3, mat3 and bvec2 compares in one product, the varying a
/// constant the link propagates: byte-equal since plan #387 mali-train-5d,
/// step F2C-5 (nir_fs.rs `Fs::mix_product`).
#[test]
fn fsmulti() {
    mali_ref::assert_matches("deqp_unitype_fsmulti");
}
