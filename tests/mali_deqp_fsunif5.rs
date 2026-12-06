// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_fsunif5_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-fsunif5`,
//! `docs/notes/mali-deqp-fsunif5.md`) against the Mali online compiler: the
//! shapes of the mediump fragment-shader uniform refusal (`MaliError::
//! FsUniform`) that no earlier reference covers at the tip. The matched ones
//! run in `MATCHED`; each refused one is `#[ignore]`d, and `refusals_pinned`
//! holds its exact refusal text (the fragment shader's), so a lowering must
//! move its pin.
//!
//! Plan #402 item `lower-fsunif5` takes five N1 references: a bool or bvec
//! struct member's words are no fp32 words to pair (`mod.rs`
//! `reads_member_words_apart`), the product's leaves pair in
//! `mix_product`'s rounds (`nir_fs.rs` `bool_product`; a bool word's `inot`
//! the second operand, standing right before its `iand`, `word_not_order`),
//! and with a varying the link keeps (`_both`) the chain is `mix_product`'s
//! with the 16-bit select of the narrowed lane. `array_in_struct_initial`
//! (every member `== false`) is Mesa's De Morgan `inot(ior(..))` of all the
//! words, built since plan #402 lower-fsunif6 (`bool_product` pairs two
//! `inot`s as the `inot` of their `ior`, the `b2f` of it a swapped select).
//! Plan #377 item `lower-fsunif5-n1` brought that `bool_product` change to
//! main and made `GL_BOOL_VEC4` (0x8B59) no float uniform in `mod.rs`
//! `is_float_uniform` (only the `bools` count of `reads_member_words_apart`,
//! `Fs::bool_words_apart`, still takes a `bvec4` member's words).
//!
//! HOST-ONLY at 37c92674: `tools/mali/deqp-host-measure.sh` over the 5,838
//! cases of `refusals.tsv` of the slices
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (VK-GL-CTS 93bca01
//! with the yakogl target). **162** refuse first with this text on the host:
//! 96 of the 272 cases with this board text, and 66 the board refused with
//! another text. Their 127 programs went through `mali_ref::compile_pair` in
//! a scratch copy where every raise of `FsUniform` printed its `file:line`
//! (the last one printed is the site), and the operand arm's catch-all also
//! printed the pair's place and lane kinds. By site (line numbers at
//! 37c92674):
//!
//! | Shape | Site | Cases | Example case | Covered by | Refusal |
//! |---|---|--:|---|---|---|
//! | A1-A6: a uniform half beside a constant or a lane (operand, colour x,y) | `nir_fs.rs:13289` | 71 | `shaders.random.basic_expression.fragment.14` | `deqp_fsunires_*`, `deqp_fsunif4_*`, `deqp_unifmp_rsg_expr10`, `deqp_unif2_fs_other`, ... | `FS_UNIFORM` |
//! | **N1**: bool/bvec4 struct members in the `bool_colour` route, words read apart | `mod.rs:1838` (`:1861` at plan #377 lower-fsunif5-n1) | 46 | `uniform_api.value.assigned.by_value.render.struct_in_array.bool_bvec4_fragment` | **`struct_in_array_fs`, `struct_in_array_both`, `nested_fs`, `nested_both`, `array_in_struct_both`, `array_in_struct_initial`**; `deqp_unif2_fs_struct_uniform` (7) | `FS_UNIFORM` |
//! | B1-B4: halves of two words of one matrix or vector | `nir_fs.rs:13250` | 30 | `shaders.matrix.mul.uniform_lowp_mat4_mat4_fragment` | `deqp_fsunires_*`, `deqp_fsunif_*`, `deqp_unifmp_*`, `deqp_constres_sf_mul_uniform_lowp_mat4` | `FS_UNIFORM` |
//! | **N2**: a `mat2`/`mat4` uniform divided by a float uniform (mat2 lowered by plan #377 lower-fsunif-mat) | `nir_fs.rs:13250` | 4 | `shaders.matrix.div.uniform_mediump_mat2_float_fragment` | **`mat2_div_float`, `mat4_div_float`** | `FS_UNIFORM` |
//! | C1/C2: fp32 words not consecutive (highp mat3, struct members) | `nir_fs.rs:12518` | 8 | `shaders.matrix.mul_assign.dynamic_highp_mat3_fragment` | `deqp_fsunires_*`, `deqp_unifmp_*` | `FS_UNIFORM` |
//! | D: an fp32 member beside a sampler struct's lane | `nir_fs.rs:12535` | 2 | `shaders.struct.uniform.sampler_fragment` | `deqp_fsunires_struct_sampler_array`, `deqp_unifmp_struct_sampler` | `FS_UNIFORM` |
//! | F: a float uniform past the 64th row | `mod.rs:1757` (`:1780` at lower-fsunif5-n1) | 1 | `uniform_api.random.23` | none (no Mesa draw) | `FS_UNIFORM` |
//!
//! The references, each the program dEQP-GLES2 writes for its case, verbatim
//! (`.license` names the case); all drawn with `tools/mali/deqp_ref.sh`
//! (shim, `--uniform-values`):
//!
//! | Reference | Shape | dEQP case | Programs (cases) it stands for |
//! |---|---|---|---|
//! | `struct_in_array_fs` | N1 | `uniform_api.value.assigned.by_value.render.struct_in_array.bool_bvec4_fragment` | `struct_in_array` fragment, assigned (5) |
//! | `struct_in_array_both` | N1 | `...by_value.render.struct_in_array.bool_bvec4_both` | `struct_in_array` both, assigned (5) |
//! | `nested_fs` | N1 | `...by_value.render.nested_structs_arrays.bool_bvec4_fragment` | `nested_structs_arrays` fragment, assigned (5) |
//! | `nested_both` | N1 | `...by_value.render.nested_structs_arrays.bool_bvec4_both` | `nested_structs_arrays` both, assigned (5) |
//! | `array_in_struct_both` | N1 | `...by_value.render.array_in_struct.bool_bvec4_both` | `array_in_struct` both, assigned (7) |
//! | `array_in_struct_initial` | N1 | `uniform_api.value.initial.render.array_in_struct.bool_bvec4_fragment` | the six `initial` programs, every compare against `false` (12) |
//! | `mat2_div_float` | N2 | `shaders.matrix.div.uniform_mediump_mat2_float_fragment` | `div.uniform_{lowp,mediump}_mat2_float` (2) |
//! | `mat4_div_float` | N2 | `shaders.matrix.div.uniform_mediump_mat4_float_fragment` | `div.uniform_{lowp,mediump}_mat4_float` (2) |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsunif5
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the compiler makes byte-equal. `mat2_div_float` since
/// plan #377 lower-fsunif-mat (nir_fs.rs `matrix_halves`); the five N1 ones
/// since plan #402 lower-fsunif5; `array_in_struct_initial` since plan
/// #402 lower-fsunif6.
const MATCHED: &[&str] = &[
    "mat2_div_float",
    "struct_in_array_fs",
    "struct_in_array_both",
    "nested_fs",
    "nested_both",
    "array_in_struct_both",
    "array_in_struct_initial",
];

/// The refusal of every refused one, without the `Valhall: ` prefix and the ` is
/// not lowered yet` suffix.
const FS_UNIFORM: &str = "a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp";

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] = &[("mat4_div_float", FS_UNIFORM)];

/// [`mali_ref::assert_matches`] of a reference whose struct members
/// gl_ref.py set (`--uniform-values`): its FAU words are compared with the
/// members' values (`mali_ref::differences_members`).
fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_fsunif5_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_fsunif5_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_fsunif5_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// N1: `uniform structType u_var[3]` of `{ bool m0; bvec4 m1; }`, every
/// member compared with a constant; the varying is the vertex shader's 1.0.
#[test]
fn struct_in_array_fs() {
    assert_matches_members("deqp_fsunif5_struct_in_array_fs");
}

/// N1: the same struct array, read by both stages; the varying is the
/// vertex shader's product of its own compares.
#[test]
fn struct_in_array_both() {
    assert_matches_members("deqp_fsunif5_struct_in_array_both");
}

/// N1: a struct of a bool, a struct (bvec4, bool[2], struct[2] of bool and
/// bvec4) and a bvec4, every leaf compared with a constant.
#[test]
fn nested_fs() {
    assert_matches_members("deqp_fsunif5_nested_fs");
}

/// N1: the nested struct, read by both stages.
#[test]
fn nested_both() {
    assert_matches_members("deqp_fsunif5_nested_both");
}

/// N1: `{ bool m0; bvec4 m1; bool m2[3]; bvec4 m3[3]; }`, read by both
/// stages (its fragment-only twin is `deqp_unif2_fs_struct_uniform`).
#[test]
fn array_in_struct_both() {
    assert_matches_members("deqp_fsunif5_array_in_struct_both");
}

/// N1: the `initial` form: every member compared with `false`, so Mesa ORs
/// the words and selects 0.0 or 1.0 once (plan #402 lower-fsunif6).
#[test]
fn array_in_struct_initial() {
    assert_matches_members("deqp_fsunif5_array_in_struct_initial");
}

/// N2: `mediump mat2 u_in0 / float u_in1`: `FRCP.f16` of the float's half,
/// then `FMA.v2f16` of the matrix's single halves (`.h00`, `.h11`): each
/// product a lane alone, the colour's word packed (plan #377
/// lower-fsunif-mat, nir_fs.rs `matrix_halves`).
#[test]
fn mat2_div_float() {
    mali_ref::assert_matches("deqp_fsunif5_mat2_div_float");
}

/// N2: `mediump mat4 u_in0 / float u_in1`, the same over four columns.
/// Mesa factors `a * r + b * r` into `(a + b) * r` and pairs some column
/// lanes again (`FMA.v2f16 r1, u4.w1, r0.h00, r1^`); a sum of two halves of
/// one column's two words is still refused (group B, `nir_fs.rs:13704`).
#[test]
#[ignore = "refused: FsUniform (halves of two words of one matrix, nir_fs.rs:13704)"]
fn mat4_div_float() {
    mali_ref::assert_matches("deqp_fsunif5_mat4_div_float");
}
