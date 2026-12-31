// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_halfswap_rest_*`
//! reference (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag>
//! <prefix> --instrument shim`, `.nir.sha` by `tools/mali/nir_refs.sh`)
//! against the Mali online compiler: the fp16 swizzle forms of contracts C7
//! and C8 of plan #494's design-halfswap-rest, which were refused as
//! `MaliError::ColourForm` (plan #494 item `fix-halfswap-rest`; the code is
//! `src/shaderc/online/mali/nir_fs/halfswap_rest.rs`). Each pair is the
//! dEQP-GLES2 program verbatim, its `.license` names the case.
//!
//! - **C8** (`c8_*`, group S4): a varying's lane read alone (a lane beside a
//!   constant, a splat) while the colour or a tree also reads its aligned
//!   pair whole. `select`'s conversion forms refused the lane converted both
//!   alone and in a pair; Mesa's `nir_opt_vectorize` makes the pair one
//!   `f2f16`, and the lone reads are that conversion's halves
//!   (`basic_expression.combined.16`'s `vec4(b, float(a), a, a)`: one
//!   `V2F32_TO_V2F16 r0, r0^, r1^`, then `IADD.v2u16 r1, r0.h11, 0x0`).
//! - **C7** (`c7_*`, group S3b): a uniform matrix divided by a float, whose
//!   column sum is the dividend of `divided_pair`: Mesa sums the uniform's
//!   words, then multiplies by the reciprocal's half (`FADD.v2f16 r1, u2.w0,
//!   u2.w1`, `FMA.v2f16 r1, r0.h00, r1^, 0x0.neg`). A constant matrix stays
//!   refused there ([`const_mat3`], [`const_mat4`]).
//!
//! | reference | dEQP-GLES2 case | verdict |
//! |---|---|---|
//! | `c8_bexpr_fragment_16` | `random.basic_expression.fragment.16` | byte-equal |
//! | `c8_bexpr_vertex_16` | `random.basic_expression.vertex.16` | byte-equal |
//! | `c8_bexpr_combined_16` | `random.basic_expression.combined.16` | fragment byte-equal; the vertex shader's mediump product is fp32 (Mesa `FMA.v2f16`, the vertex fp16 work) |
//! | `c8_bexpr_combined_4` | `random.basic_expression.combined.4` | compiles: two `FADD_IMM.v2f16` per word where Mesa folds the constants into one |
//! | `c8_cmp_fragment_1` | `random.comparison_ops.fragment.1` | compiles: Mesa converts the pair odd lane low (`V2F32_TO_V2F16 r0, r1^, r0^`), C1's conversion order |
//! | `c8_cond_combined_63` | `random.conditionals.combined.63` | compiles: the vertex shader stores fewer varying lanes than Mesa's |
//! | `c7_div_uniform_lowp_mat3` | `matrix.div.uniform_lowp_mat3_float_fragment` | byte-equal |
//! | `c7_div_uniform_mediump_mat3` | `matrix.div.uniform_mediump_mat3_float_fragment` | byte-equal |
//! | `c7_div_const_mediump_mat3` | `matrix.div.const_mediump_mat3_float_fragment` | refused (`ColourForm`): byte-equal once admitted, but the site cannot tell it from `const_mat4` |
//! | `c7_div_const_mediump_mat4` | `matrix.div.const_mediump_mat4_float_fragment` | refused (`ColourForm`): Mesa multiplies each column and re-pairs halves (`MKVEC.v2i16 r0, r0^.h0, r2^.h0`); the walk folds the columns first |
//!
//! `random.basic_expression.fragment.4` is `deqp_constres_nsz_basic_expression
//! _fragment_4` and `random.conditionals.fragment.63` is `deqp_mixcol_lz_rnd`
//! (drawn again here: equal but for the `trace` name, so not committed
//! twice). fragment.4 compiles now with Mesa's instructions in another order;
//! fragment.63 is refused next at the link ('a varying at different
//! offsets', 'b').
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_halfswap_rest::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that are byte-equal: each has a plain test below.
const MATCHED: &[&str] =
    &["c7_div_uniform_lowp_mat3", "c7_div_uniform_mediump_mat3", "c8_bexpr_fragment_16", "c8_bexpr_vertex_16"];

/// The references that compile with other words than Mesa's, each for a
/// cause outside C7 and C8 (the table above).
const DIFFERS: &[&str] = &["c8_bexpr_combined_16", "c8_bexpr_combined_4", "c8_cmp_fragment_1", "c8_cond_combined_63"];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["c7_div_const_mediump_mat4"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

#[test]
fn uniform_lowp_mat3() {
    mali_ref::assert_matches("deqp_halfswap_rest_c7_div_uniform_lowp_mat3");
}

#[test]
fn uniform_mediump_mat3() {
    mali_ref::assert_matches("deqp_halfswap_rest_c7_div_uniform_mediump_mat3");
}

#[test]
fn bexpr_fragment_16() {
    mali_ref::assert_matches("deqp_halfswap_rest_c8_bexpr_fragment_16");
}

#[test]
fn bexpr_vertex_16() {
    mali_ref::assert_matches("deqp_halfswap_rest_c8_bexpr_vertex_16");
}

/// `vec4(b, float(a), a, a)`: the fragment program is Mesa's, byte for byte
/// (one pair conversion, its high half in both lanes of the second word).
#[test]
fn bexpr_combined_16_fragment() {
    let name = "deqp_halfswap_rest_c8_bexpr_combined_16";
    let d = mali_ref::outcome(name).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    let fs: Vec<&String> = d.iter().filter(|d| d.starts_with("fs")).collect();
    assert!(fs.is_empty(), "{name}: the fragment program differs:\n{fs:?}");
}

#[test]
fn const_mat3() {
    mali_ref::assert_matches("deqp_halfswap_rest_c7_div_const_mediump_mat3");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn const_mat4() {
    mali_ref::assert_matches("deqp_halfswap_rest_c7_div_const_mediump_mat4");
}

/// The contract of every `deqp_halfswap_rest_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_halfswap_rest_", &[MATCHED, SNIR_LOWERED].concat(), DIFFERS);
}
