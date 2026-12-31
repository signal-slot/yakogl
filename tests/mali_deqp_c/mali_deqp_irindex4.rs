// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_irindex4_*` (plan #402, item
//! ref-irindex4). They cover the two `Defect(IrIndex)` shapes U1 and U2,
//! which `deqp_irindex_*`, `deqp_irindex2_*`, `deqp_irindex3_*` and
//! `deqp_defects*` do not cover (docs/notes/mali-deqp-irindex4.md).
//!
//! Shape table. Every row was measured HOST-ONLY at c28470db with
//! `tests/mali_ref::compile_pair`. The "8ff01055" column is the case's text in
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv`.
//!
//! | shape | site at c28470db | dEQP cases (fragment) | 8ff01055 | reference |
//! |---|---|---|---|---|
//! | U1: a `?` on `index` in a `vectorise` match guard fails the shader instead of making the arm not apply | `nir_fs.rs:11014` (from `vectorise`'s product arm `:10965`, `pair_node` `:11791`) | `matrix.div.dynamic_{lowp,mediump}_mat4_mat4`, `matrix.div_assign.dynamic_{lowp,mediump}_mat4` (4) | "arithmetic other than +, -, *" | **`deqp_irindex4_u1_div_mediump`**, **`deqp_irindex4_u1_divassign_mediump`** |
//! | U2: the value of a 16-bit `B2f` lane the colour reads is not there | `nir_fs.rs:13498` (`src32`'s 16-bit arm; `defect` built at `:13485`) | `operator.bool_compare.not.{bvec3,bvec4}` (2) | IrIndex | **`deqp_irindex4_u2_not_bvec3`**, **`deqp_irindex4_u2_not_bvec4`** |
//!
//! The lowp U1 cases draw the same Mesa words as the mediump ones, apart from
//! the precision names in their sources, so they have no reference of their
//! own. `div` and `div_assign` also draw the same words. Both are kept because
//! they are different dEQP programs.
//!
//! The other 20 IrIndex cases of dEQP's matrix fragment set at c28470db
//! (`add`, `sub`, `add_assign`, `sub_assign`, `pre_*`, `post_*` of a
//! `dynamic_{lowp,mediump}_mat4`) fail in `split_lanes` (`nir_fs.rs:10491`).
//! That is the root cause 5.2 of docs/notes/mali-deqp-irindex.md, already
//! drawn by `deqp_irindex_mat4_pair_unread`. The IrIndex conversions
//! (`matrix_to_matrix.mat3_*`, `vector_combine.vec3_vec3_vec3_to_mat3`) and
//! `functions.datatypes.float_mat3` are its 5.3 (`load_mat3`).
//!
//! RECONSTRUCTED SOURCES. This machine had no host dEQP build, so no `.qpa`
//! was available. Each pair was written by a script that follows dEQP's
//! generator (`ShaderMatrixCase::init`, `ShaderOperatorCase`; VK-GL-CTS
//! 05ca62d). The same script reproduces `deqp_irindex_b2f16_pair`, which was
//! taken from a `.qpa`, byte for byte. Their `.license` files say so.
//!
//! Since plan #402's fix-irindex neither shape meets the defect. U2 is
//! byte-equal ([`LOWERED`]): `select_highp` reads the colour's lanes again
//! where `vectorize16` moved them to their pair's halves. U1 is refused by
//! name as a gap: a lane no root reads is no pair's lane (`nir_fs.rs`
//! `placed`, `split_lanes`, `vectorise`'s `Leaf::Splat`), and what stops it
//! next is the operand form of a packed pair of `FRCP.f16`. The smallest
//! refusing shader of each shape (`minimal_pairs`, the note) compiles now, so
//! its row went with the fix.
//!
//! The references were drawn with `tools/mali/deqp_ref.sh <in>.vert <in>.frag
//! tools/mali/testdata/deqp_irindex4_<shape> --instrument shim`
//! (`$CONNECTED_DEPS_DIR/mesa-shim`), and their `.nir.sha` with
//! `tools/mali/nir_refs.sh 'deqp_irindex4_*'`. `tests/mali_ref` does the
//! compare. A lowering moves a shape to [`LOWERED`] (or [`DIFFERS`]) in the
//! same commit and drops its `#[ignore]`. `contract` checks every
//! `deqp_irindex4_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic.
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_irindex4::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the fix made byte-equal, without the `deqp_irindex4_`
/// prefix: each has a byte-compare test below that is not ignored.
const LOWERED: &[&str] = &["u2_not_bvec3", "u2_not_bvec4"];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["u1_div_mediump", "u1_divassign_mediump"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn u1_div_mediump() {
    mali_ref::assert_matches("deqp_irindex4_u1_div_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn u1_divassign_mediump() {
    mali_ref::assert_matches("deqp_irindex4_u1_divassign_mediump");
}

/// `vec3(not(bvec3))`: the colour's `float(b)` lanes are the halves of
/// the two-lane `B2f.16` the pairing made (`FCMP_OR.v2f16.ge.f1`).
#[test]
fn u2_not_bvec3() {
    mali_ref::assert_matches("deqp_irindex4_u2_not_bvec3");
}

/// `vec4(not(bvec4))`: as `u2_not_bvec3`, two pairs.
#[test]
fn u2_not_bvec4() {
    mali_ref::assert_matches("deqp_irindex4_u2_not_bvec4");
}

/// The contract of every `deqp_irindex4_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_irindex4_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
