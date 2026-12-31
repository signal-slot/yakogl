// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_irindex3_*` (plan #402, item
//! ref-irindex3): matrix shapes of the `Defect(IrIndex)` cases of the
//! 8ff01055 whole-tree run
//! (`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv`) that
//! `deqp_irindex_*` (`tests/mali_deqp_c/mali_deqp_irindex.rs`), `deqp_irindex2_*`
//! (`tests/mali_deqp_c/mali_deqp_irindex2.rs`) and `deqp_defects*` do not draw.
//!
//! The refusals.tsv has no trigonometry case among its IrIndex, LaneCycle and
//! Encode rows: the only non-matrix, non-swizzle, non-conversion rows are
//! `shaders.random.*` (basic_expression 4 and 58, comparison_ops 29, covered
//! by `deqp_irindex2_op_val`, `deqp_irindex_*` and `deqp_defects_lanecycle_fs`),
//! so no trigonometry reference is drawn.
//!
//! Shape table (the matrix.* IrIndex rows are 40 of the 206 cases; the
//! first-refusal column was measured on the host at the tip 53b04621 with
//! `tests/mali_ref::compile_pair`; LaneCycle did not fire on any of these
//! programs):
//!
//! | shape | matrix.* cases (approximate, counted by eye from refusals.tsv) | reference | tip refusal |
//! |---|--:|---|---|
//! | mat4 + mat4, both varyings (`add/sub.dynamic_{lowp,mediump,highp}_mat4_mat4`) | 9 | **`deqp_irindex3_mat4_mat4`** | IrIndex |
//! | `res += mat4` (`add_assign/sub_assign.dynamic_*_mat4`) | 6 | **`deqp_irindex3_mat4_addassign`** | IrIndex |
//! | `++m` of a mat4 (`pre/post_increment/decrement.dynamic_{lowp,mediump}_mat4`) | 8 | **`deqp_irindex3_mat4_preinc`** | IrIndex |
//! | mat3 + float (`add/sub.dynamic_*_mat3_float`) | 4 | none: compiles at the tip | none |
//! | mat3 * float (`mul.*_mat3_float`) | 7 | none: refused as the algebraic rewrite (`matrix.mul.*`) | not IrIndex |
//! | mat4 + float (`add/sub/mul.dynamic_*_mat4_float`) | 10 | `deqp_irindex_mat4_pair_unread` | covered |
//!
//! HAND-WRITTEN SOURCES: the host-only dEQP build (VK-GL-CTS) was not
//! available on this machine, so the three shader pairs are written in the
//! form of dEQP's matrix shaders (a `mediump` varying pair per operand, a
//! sum of the column swizzles to `gl_FragColor`), not taken verbatim from a
//! `.qpa`; their `.license` files say so. The dEQP cases they stand for
//! should be re-confirmed by the item that fixes IrIndex.
//!
//! The references were drawn with `tools/mali/deqp_ref.sh <in>.vert <in>.frag
//! tools/mali/testdata/deqp_irindex3_<shape> --instrument shim`
//! (`$CONNECTED_DEPS_DIR/mesa-shim`); `tests/mali_ref` does the compare. The
//! fix (plan #402 item fix-irindex) took the defect: a refused one is
//! refused as a gap, its test `#[ignore]`d. `contract` checks every
//! `deqp_irindex3_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and
//! every other one compiles or is refused as a gap, never a back-end defect
//! or a panic. A lowering moves a shape to [`LOWERED`] (or [`DIFFERS`]) in
//! the same commit and drops its `#[ignore]`.
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_irindex3::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the fix made byte-equal, without the `deqp_irindex3_`
/// prefix: each has a byte-compare test below that is not ignored.
/// `mat4_preinc` since plan #387 mali-train-5a (step IR-R1, nir_fs.rs
/// `vector_mates`): the column sums of a varying and a constant.
const LOWERED: &[&str] = &["mat4_preinc"];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["mat4_addassign", "mat4_mat4"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn mat4_mat4() {
    mali_ref::assert_matches("deqp_irindex3_mat4_mat4");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn mat4_addassign() {
    mali_ref::assert_matches("deqp_irindex3_mat4_addassign");
}

#[test]
fn mat4_preinc() {
    mali_ref::assert_matches("deqp_irindex3_mat4_preinc");
}

/// The contract of every `deqp_irindex3_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_irindex3_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
