// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_posvaryres_*` (plan #387, item
//! posvaryres-refs, `docs/notes/mali-posvaryres-lowering.md`): the
//! dEQP-GLES2 programs whose vertex shader is still refused at `7183f671`
//! with one of the three texts of the posvary family (HOST-ONLY,
//! `tools/mali/deqp-host-measure.sh`, 59 first-refusal cases) and that no
//! earlier reference draws:
//!
//! * `a varying lane left unwritten` (52 cases, 49 references here): a store
//!   at a `uniform int` index into a local vector, matrix or array or into a
//!   varying array, and a local array written at the counter of an unrolled
//!   loop;
//! * `a gl_Position lane left unwritten` (3 cases, 3 references): the same
//!   store into a local vector that `dot` then reads whole (the text is
//!   misnamed, the site is `alu_sized`'s undef operand);
//! * `a varying lane computed from no attribute ...` (4 cases, 3 references;
//!   the fourth is `deqp_posvary_loop_phi_array`): random programs whose
//!   varyings are constants and uniforms alone.
//!
//! Four more cases are the pairs of `deqp_vsunif_{vec2_dynwrite,tmp_dynwrite,
//! mat2_dynwrite,varying_array}` (`tests/mali_deqp_nir/mali_deqp_vsunif.rs`). Every pair is
//! the case's own, verbatim from the `.qpa`; every reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`) and `tools/mali/nir_refs.sh` wrote the `.nir.sha`.
//! `tests/mali_ref` does the compare.
//!
//! `contract` checks every `deqp_posvaryres_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`LOWERED`] and, on the shader NIR
//! path, [`SNIR_LOWERED`] stays byte-equal, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. `references_parse`
//! checks every file and the word counts the note quotes ([`WORDS`]).
//!
//! The shader NIR path, the default of a Mali build, gives Mesa's words for
//! every reference here. On the old walks:
//!
//! Item lower-dynwrite (plan #377) folds a select with one undef arm to its
//! other arm in the vertex walk (`nir_opt_undef`'s `opt_undef_csel`), so the
//! first store at a run-time index into a local takes its value: the two
//! texts above have no reference left here. `struct_local_loop` and
//! `struct_unif_loop` are byte-equal, and `rnd_scalar15` since PV6
//! (mali-train-5f: a lone vertex shader whose only refusal is a kept-flat
//! constant lane beside an interpolated one waits for the link). A store
//! at a run-time index into a four-element varying array takes Mesa's `ilt`
//! tree (nir/index_tree.rs, item posvaryres-diff), so `var_float_static`,
//! `var_float_sloop`, `var_vec2_static` and `var_vec4_sloop` are byte-equal,
//! and `var_vec2_sloop` since its second load stands at its first reader (plan
//! #336 diff-row9), as `var_vec3_static` is. Of the others, the `var_*` loop
//! and dynamic reads are refused or differ; the rest compile at fp32 where Mesa
//! narrows to fp16 (vsunif V3) and with an equality select per element
//! where Mesa bisects the index with `lt`
//! (`docs/notes/mali-deqp-varylink.md`, lower-dynwrite).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_posvaryres::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_posvaryres_` prefix.
const LOWERED: &[&str] = &[
    "rnd_scalar15",
    "rnd_scalar37",
    "struct_local_loop",
    "var_float_sloop",
    "var_float_static",
    "var_vec2_static",
    "var_vec4_sloop",
    /* plan #494 fix-fsopform-twins: byte-equal since fix-fsopform-admit's
     * measure; its test no longer ignored (cdf62204b) */
    "rnd_basic70",
    /* plan #336 diff-row9: the second load sunk past the first pass's sum
     * to its first reader, as Mesa's `nir_opt_move` */
    "var_vec2_sloop",
    "var_vec3_static",
];

/// The references byte-equal when the compare sets the struct members'
/// values as the draw did (`mali_ref::differences_members(.., true)`;
/// `mali_ref::differences` compares struct uniforms against zeros).
const LOWERED_MEMBERS: &[&str] = &["struct_unif_loop"];

// The old walks give other words than Mesa's for some references, or refuse
// them: no list of theirs names those (they only have to compile or be refused
// as a gap), and their tests are ignored on the old walks. The shader NIR path
// (feature `mali-shader-nir`, issue #11251) gives Mesa's words for each:

/// The references byte-equal on the shader NIR path only.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "mat2_dyn",
    "mat2_sloop",
    "mat3_dyn",
    "mat3_sloop",
    "mat3_static",
    "mat4_dyn",
    "mat4_sloop",
    "mat4_static",
    "tmp_float_dyn",
    "tmp_float_sloop",
    "tmp_float_static",
    "tmp_vec2_dyn",
    "tmp_vec2_sloop",
    "tmp_vec2_static",
    "tmp_vec3_dyn",
    "tmp_vec3_sloop",
    "tmp_vec3_static",
    "tmp_vec4_dyn",
    "tmp_vec4_sloop",
    "var_float_dloop",
    "var_vec2_dloop",
    "var_vec3_dloop",
    "var_vec3_sloop",
    "var_vec4_dloop",
    "var_vec4_dyn",
    "vec2_direct",
    "vec2_dyn",
    "vec2_sloop",
    "vec2_static",
    "vec3_comp",
    "vec3_direct",
    "vec3_dyn",
    "vec3_sloop",
    "vec3_static",
    "vec4_comp",
    "vec4_direct",
    "vec4_dyn",
    "vec4_sloop",
    "vec4_static",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// [`SNIR_LOWERED`]'s like for [`LOWERED_MEMBERS`].
#[cfg(mali_snir)]
const SNIR_LOWERED_MEMBERS: &[&str] = &["struct_unif_dloop"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED_MEMBERS: &[&str] = &[];

/// The words of each reference's `vs.varying` (0: Mesa makes no varying
/// program) and `fs.fragment` regions (the tail and the blend branch
/// included).
const WORDS: &[(&str, usize, usize)] = &[
    ("mat2_dyn", 31, 7),
    ("mat2_sloop", 29, 7),
    ("mat3_dyn", 62, 7),
    ("mat3_sloop", 52, 7),
    ("mat3_static", 52, 7),
    ("mat4_dyn", 113, 7),
    ("mat4_sloop", 92, 7),
    ("mat4_static", 92, 7),
    ("rnd_basic70", 0, 7),
    ("rnd_scalar15", 20, 10),
    ("rnd_scalar37", 0, 7),
    ("struct_local_loop", 19, 7),
    ("struct_unif_dloop", 40, 7),
    ("struct_unif_loop", 22, 7),
    ("tmp_float_dyn", 77, 7),
    ("tmp_float_sloop", 65, 7),
    ("tmp_float_static", 65, 7),
    ("tmp_vec2_dyn", 78, 7),
    ("tmp_vec2_sloop", 66, 7),
    ("tmp_vec2_static", 66, 7),
    ("tmp_vec3_dyn", 105, 7),
    ("tmp_vec3_sloop", 84, 7),
    ("tmp_vec3_static", 84, 7),
    ("tmp_vec4_dyn", 109, 7),
    ("tmp_vec4_sloop", 88, 7),
    ("var_float_dloop", 58, 23),
    ("var_float_dyn", 58, 39),
    ("var_float_sloop", 58, 12),
    ("var_float_static", 58, 12),
    ("var_vec2_dloop", 90, 28),
    ("var_vec2_dyn", 90, 59),
    ("var_vec2_sloop", 90, 14),
    ("var_vec2_static", 90, 14),
    ("var_vec3_dloop", 121, 41),
    ("var_vec3_dyn", 121, 82),
    ("var_vec3_sloop", 121, 22),
    ("var_vec3_static", 121, 22),
    ("var_vec4_dloop", 151, 44),
    ("var_vec4_dyn", 151, 114),
    ("var_vec4_sloop", 151, 22),
    ("vec2_direct", 20, 8),
    ("vec2_dyn", 24, 8),
    ("vec2_sloop", 20, 8),
    ("vec2_static", 20, 8),
    ("vec3_comp", 31, 8),
    ("vec3_direct", 31, 8),
    ("vec3_dyn", 43, 8),
    ("vec3_sloop", 31, 8),
    ("vec3_static", 31, 8),
    ("vec4_comp", 44, 8),
    ("vec4_direct", 44, 8),
    ("vec4_dyn", 68, 8),
    ("vec4_sloop", 44, 8),
    ("vec4_static", 44, 8),
];

/// `indexing.matrix_subscript.mat2_dynamic_write_dynamic_read_vertex`: a local `mat2` whose columns are written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn mat2_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_mat2_dyn");
}

/// `indexing.matrix_subscript.mat2_dynamic_write_static_loop_read_vertex`: a local `mat2` whose columns are written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn mat2_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_mat2_sloop");
}

/// `indexing.matrix_subscript.mat3_dynamic_write_dynamic_read_vertex`: a local `mat3` whose columns are written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn mat3_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_mat3_dyn");
}

/// `indexing.matrix_subscript.mat3_dynamic_write_static_loop_read_vertex`: a local `mat3` whose columns are written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn mat3_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_mat3_sloop");
}

/// `indexing.matrix_subscript.mat3_dynamic_write_static_read_vertex`: a local `mat3` whose columns are written at `uniform int` indices, read at constant indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn mat3_static() {
    mali_ref::assert_matches("deqp_posvaryres_mat3_static");
}

/// `indexing.matrix_subscript.mat4_dynamic_write_dynamic_read_vertex`: a local `mat4` whose columns are written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn mat4_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_mat4_dyn");
}

/// `indexing.matrix_subscript.mat4_dynamic_write_static_loop_read_vertex`: a local `mat4` whose columns are written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn mat4_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_mat4_sloop");
}

/// `indexing.matrix_subscript.mat4_dynamic_write_static_read_vertex`: a local `mat4` whose columns are written at `uniform int` indices, read at constant indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn mat4_static() {
    mali_ref::assert_matches("deqp_posvaryres_mat4_static");
}

/// `random.basic_expression.combined.70`: the random program, every varying lane a constant or a uniform.
#[test]
fn rnd_basic70() {
    mali_ref::assert_matches("deqp_posvaryres_rnd_basic70");
}

/// `random.scalar_conversion.combined.15`: the random program, every varying lane a constant or a uniform
/// (PV6: the fragment shader reads `e` alone, its four lanes flat).
#[test]
fn rnd_scalar15() {
    mali_ref::assert_matches("deqp_posvaryres_rnd_scalar15");
}

/// `random.scalar_conversion.combined.37`: the random program, every varying lane a constant or a uniform
/// (PV5: 19 constant lanes, more than the 16 `link::MAX_CONSTS` was).
#[test]
fn rnd_scalar37() {
    mali_ref::assert_matches("deqp_posvaryres_rnd_scalar37");
}

/// `struct.local.loop_struct_array_vertex`: `rgb[i] = s[2-i].a` in a `for (i < 3)` over a local struct array.
#[test]
fn struct_local_loop() {
    mali_ref::assert_matches("deqp_posvaryres_struct_local_loop");
}

/// `struct.uniform.dynamic_loop_struct_array_vertex`: `rgb[i] = s[2-i].a` in a `for (i < ui_three)` over a uniform struct array.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: no guarded region for the uniform loop bound (PV4b)")]
fn struct_unif_dloop() {
    let r = mali_ref::Reference::load("deqp_posvaryres_struct_unif_dloop");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

/// `struct.uniform.loop_struct_array_vertex`: `rgb[i] = s[2-i].a` in a `for (i < 3)` over a uniform struct array.
#[test]
fn struct_unif_loop() {
    let r = mali_ref::Reference::load("deqp_posvaryres_struct_unif_loop");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

/// `indexing.tmp_array.float_dynamic_write_dynamic_read_vertex`: a local `float` array written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_float_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_float_dyn");
}

/// `indexing.tmp_array.float_dynamic_write_static_loop_read_vertex`: a local `float` array written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_float_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_float_sloop");
}

/// `indexing.tmp_array.float_dynamic_write_static_read_vertex`: a local `float` array written at `uniform int` indices, read at constant indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_float_static() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_float_static");
}

/// `indexing.tmp_array.vec2_dynamic_write_dynamic_read_vertex`: a local `vec2` array written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_vec2_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_vec2_dyn");
}

/// `indexing.tmp_array.vec2_dynamic_write_static_loop_read_vertex`: a local `vec2` array written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_vec2_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_vec2_sloop");
}

/// `indexing.tmp_array.vec2_dynamic_write_static_read_vertex`: a local `vec2` array written at `uniform int` indices, read at constant indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_vec2_static() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_vec2_static");
}

/// `indexing.tmp_array.vec3_dynamic_write_dynamic_read_vertex`: a local `vec3` array written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_vec3_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_vec3_dyn");
}

/// `indexing.tmp_array.vec3_dynamic_write_static_loop_read_vertex`: a local `vec3` array written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_vec3_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_vec3_sloop");
}

/// `indexing.tmp_array.vec3_dynamic_write_static_read_vertex`: a local `vec3` array written at `uniform int` indices, read at constant indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_vec3_static() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_vec3_static");
}

/// `indexing.tmp_array.vec4_dynamic_write_dynamic_read_vertex`: a local `vec4` array written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_vec4_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_vec4_dyn");
}

/// `indexing.tmp_array.vec4_dynamic_write_static_loop_read_vertex`: a local `vec4` array written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles, not Mesa's: fp32 and an equality select per element where Mesa narrows to fp16 (vsunif V3) and bisects the index with `lt`"
)]
fn tmp_vec4_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_tmp_vec4_sloop");
}

/// `indexing.varying_array.float_dynamic_write_dynamic_loop_read`: a `float` varying array written at `uniform int` indices, read in a `for (i < ui_four)` in the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn var_float_dloop() {
    mali_ref::assert_matches("deqp_posvaryres_var_float_dloop");
}

/// `indexing.varying_array.float_dynamic_write_dynamic_read`: a `float` varying array written at `uniform int` indices, read at `uniform int` indices in the fragment shader.
#[test]
fn var_float_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_var_float_dyn");
}

/// `indexing.varying_array.float_dynamic_write_static_loop_read`: a `float` varying array written at `uniform int` indices, read in a `for` of a constant bound in the fragment shader.
#[test]
fn var_float_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_var_float_sloop");
}

/// `indexing.varying_array.float_dynamic_write_static_read`: a `float` varying array written at `uniform int` indices, read at constant indices in the fragment shader.
#[test]
fn var_float_static() {
    mali_ref::assert_matches("deqp_posvaryres_var_float_static");
}

/// `indexing.varying_array.vec2_dynamic_write_dynamic_loop_read`: a `vec2` varying array written at `uniform int` indices, read in a `for (i < ui_four)` in the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn var_vec2_dloop() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec2_dloop");
}

/// `indexing.varying_array.vec2_dynamic_write_dynamic_read`: a `vec2` varying array written at `uniform int` indices, read at `uniform int` indices in the fragment shader.
#[test]
fn var_vec2_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec2_dyn");
}

/// `indexing.varying_array.vec2_dynamic_write_static_loop_read`: a `vec2` varying array written at `uniform int` indices, read in a `for` of a constant bound in the fragment shader.
#[test]
fn var_vec2_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec2_sloop");
}

/// `indexing.varying_array.vec2_dynamic_write_static_read`: a `vec2` varying array written at `uniform int` indices, read at constant indices in the fragment shader.
#[test]
fn var_vec2_static() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec2_static");
}

/// `indexing.varying_array.vec3_dynamic_write_dynamic_loop_read`: a `vec3` varying array written at `uniform int` indices, read in a `for (i < ui_four)` in the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn var_vec3_dloop() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec3_dloop");
}

/// `indexing.varying_array.vec3_dynamic_write_dynamic_read`: a `vec3` varying array written at `uniform int` indices, read at `uniform int` indices in the fragment shader.
#[test]
fn var_vec3_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec3_dyn");
}

/// `indexing.varying_array.vec3_dynamic_write_static_loop_read`: a `vec3` varying array written at `uniform int` indices, read in a `for` of a constant bound in the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn var_vec3_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec3_sloop");
}

/// `indexing.varying_array.vec3_dynamic_write_static_read`: a `vec3` varying array written at `uniform int` indices, read at constant indices in the fragment shader.
#[test]
fn var_vec3_static() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec3_static");
}

/// `indexing.varying_array.vec4_dynamic_write_dynamic_loop_read`: a `vec4` varying array written at `uniform int` indices, read in a `for (i < ui_four)` in the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn var_vec4_dloop() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec4_dloop");
}

/// `indexing.varying_array.vec4_dynamic_write_dynamic_read`: a `vec4` varying array written at `uniform int` indices, read at `uniform int` indices in the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's, on the old walks")]
fn var_vec4_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec4_dyn");
}

/// `indexing.varying_array.vec4_dynamic_write_static_loop_read`: a `vec4` varying array written at `uniform int` indices, read in a `for` of a constant bound in the fragment shader.
#[test]
fn var_vec4_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_var_vec4_sloop");
}

/// `indexing.vector_subscript.vec2_dynamic_subscript_write_direct_read_vertex`: a local `vec2` whose components are written at `uniform int` indices, read whole by `dot`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec2_direct() {
    mali_ref::assert_matches("deqp_posvaryres_vec2_direct");
}

/// `indexing.vector_subscript.vec2_dynamic_subscript_write_dynamic_subscript_read_vertex`: a local `vec2` whose components are written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec2_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_vec2_dyn");
}

/// `indexing.vector_subscript.vec2_dynamic_subscript_write_static_loop_subscript_read_vertex`: a local `vec2` whose components are written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec2_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_vec2_sloop");
}

/// `indexing.vector_subscript.vec2_dynamic_subscript_write_static_subscript_read_vertex`: a local `vec2` whose components are written at `uniform int` indices, read at constant indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec2_static() {
    mali_ref::assert_matches("deqp_posvaryres_vec2_static");
}

/// `indexing.vector_subscript.vec3_dynamic_subscript_write_component_read_vertex`: a local `vec3` whose components are written at `uniform int` indices, read by component.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec3_comp() {
    mali_ref::assert_matches("deqp_posvaryres_vec3_comp");
}

/// `indexing.vector_subscript.vec3_dynamic_subscript_write_direct_read_vertex`: a local `vec3` whose components are written at `uniform int` indices, read whole by `dot`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec3_direct() {
    mali_ref::assert_matches("deqp_posvaryres_vec3_direct");
}

/// `indexing.vector_subscript.vec3_dynamic_subscript_write_dynamic_subscript_read_vertex`: a local `vec3` whose components are written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec3_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_vec3_dyn");
}

/// `indexing.vector_subscript.vec3_dynamic_subscript_write_static_loop_subscript_read_vertex`: a local `vec3` whose components are written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec3_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_vec3_sloop");
}

/// `indexing.vector_subscript.vec3_dynamic_subscript_write_static_subscript_read_vertex`: a local `vec3` whose components are written at `uniform int` indices, read at constant indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec3_static() {
    mali_ref::assert_matches("deqp_posvaryres_vec3_static");
}

/// `indexing.vector_subscript.vec4_dynamic_subscript_write_component_read_vertex`: a local `vec4` whose components are written at `uniform int` indices, read by component.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec4_comp() {
    mali_ref::assert_matches("deqp_posvaryres_vec4_comp");
}

/// `indexing.vector_subscript.vec4_dynamic_subscript_write_direct_read_vertex`: a local `vec4` whose components are written at `uniform int` indices, read whole by `dot`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec4_direct() {
    mali_ref::assert_matches("deqp_posvaryres_vec4_direct");
}

/// `indexing.vector_subscript.vec4_dynamic_subscript_write_dynamic_subscript_read_vertex`: a local `vec4` whose components are written at `uniform int` indices, read at `uniform int` indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec4_dyn() {
    mali_ref::assert_matches("deqp_posvaryres_vec4_dyn");
}

/// `indexing.vector_subscript.vec4_dynamic_subscript_write_static_loop_subscript_read_vertex`: a local `vec4` whose components are written at `uniform int` indices, read in a `for` of a constant bound.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec4_sloop() {
    mali_ref::assert_matches("deqp_posvaryres_vec4_sloop");
}

/// `indexing.vector_subscript.vec4_dynamic_subscript_write_static_subscript_read_vertex`: a local `vec4` whose components are written at `uniform int` indices, read at constant indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's: fp32 where Mesa narrows to fp16 (vsunif V3)")]
fn vec4_static() {
    mali_ref::assert_matches("deqp_posvaryres_vec4_static");
}

/// The words of `region` in an expect.json, or None when the region is
/// absent; a word that is not 16 hex digits is an error.
fn region_words(json: &str, region: &str) -> Option<Result<usize, String>> {
    let at = json.find(&format!("\"{region}\": {{"))?;
    let rest = &json[at..];
    let words = match rest.find("\"words\": [") {
        Some(w) => &rest[w + "\"words\": [".len()..],
        None => return Some(Err(format!("{region}: no words"))),
    };
    let list = &words[..words.find(']').unwrap_or(0)];
    let mut n = 0;
    for w in list.split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty()) {
        if w.len() != 16 || !w.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(Err(format!("{region}: {w:?} is not a 64-bit hex word")));
        }
        n += 1;
    }
    Some(Ok(n))
}

/// Every reference on disk parses: both shaders are there and not empty,
/// the trace is the reference's own (`deqp_ref.sh` names it after the
/// prefix), `vs.position` and `fs.fragment` have 64-bit hex words, and
/// `vs.varying` and `fs.fragment` have the counts of [`WORDS`].
#[test]
fn references_parse() {
    let mut bad = Vec::new();
    for (name, vs_words, fs_words) in WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_posvaryres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_posvaryres_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_posvaryres_{name}.trace"));
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            let want = match region {
                "vs.varying" => Some(*vs_words),
                "fs.fragment" => Some(*fs_words),
                _ => None,
            };
            match region_words(&r.json, region) {
                None if region == "vs.varying" && *vs_words == 0 => {}
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(n)) => {
                    if want.is_some_and(|w| w != n) {
                        bad.push(format!("{name}: {region} has {n} words, WORDS says {}", want.unwrap_or(0)));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The contract of every `deqp_posvaryres_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let members = [LOWERED_MEMBERS, SNIR_LOWERED_MEMBERS].concat();
    let lowered = [LOWERED, SNIR_LOWERED, &members].concat();
    mali_ref::assert_contract_with("deqp_posvaryres_", &lowered, &[], |name| {
        let r = mali_ref::Reference::load(name);
        let members = members.iter().any(|n| name.strip_prefix("deqp_posvaryres_") == Some(n));
        mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| {
            if members {
                mali_ref::differences_members(&r, &pair, true)
            } else {
                mali_ref::differences(&r, &pair)
            }
        })
    });
}
