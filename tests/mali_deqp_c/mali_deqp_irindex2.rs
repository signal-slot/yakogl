// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_irindex2_*` (plan #402, item
//! ref-irindex2): the shapes of the `Defect(IrIndex)`, `Defect(LaneCycle)`
//! and `Defect(Encode)` cases of the 8ff01055 whole-tree run
//! (`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv`: 206 +
//! 9 + 6 = 221 cases) that the nine `deqp_irindex_*` references
//! (`tests/mali_deqp_c/mali_deqp_irindex.rs`, `docs/notes/mali-deqp-irindex.md`) and the
//! four `deqp_defects_*` references (`tests/mali_deqp_b/mali_deqp_defects.rs`) do not
//! cover.
//!
//! HOST-ONLY re-measure at the tip 51af40b3 (`tools/mali/deqp-host-measure.sh`,
//! features host-test,gpu-mali,shaderc-online,no-shader-table, `--cases` the
//! 221 cases), every site from a scratch copy of the tip whose
//! `Defect::IrIndex` constructions print their `file:line` and a backtrace.
//! What the 221 cases meet at the tip, by shape:
//!
//! | shape (first refusal at the tip) | cases | site (file:line, 51af40b3) | reference |
//! |---|--:|---|---|
//! | `bvec2(v)` pair, the second lane unread (conversions `bvecN_to_*`, `ivecN_to_int`) | 64 | `nir_fs.rs:9642` `index` from `src32` | `deqp_irindex_pair_hi_unread` |
//! | the same, the first lane unread (swizzles `vector_swizzles`) | 60 | `nir_fs.rs:9642` `index` from `load_lane` | `deqp_irindex_pair_lo_unread` |
//! | mediump/lowp mat4 column pair (`shaders.matrix.*dynamic_*mat4*`) | 20 | `nir_fs.rs:9642` `index` from `split_lanes` | `deqp_irindex_mat4_pair_unread` |
//! | a matrix or vector built from conversions: a varying's load never emitted | 18 | `nir_fs.rs:12702` `src32` | `deqp_irindex_load_mat3` |
//! | two-lane `B2f.16` (`bvecN` into `vec`/`mat`) | 15 | `emit.rs:489` `emit` from `row` | `deqp_irindex_b2f16_pair` |
//! | an fp16 fabs of a uniform (`preprocessor.*`, `datatypes.float_mat4`) | 5 | `nir_fs.rs:12709` `src32` | `deqp_irindex_val16_abs_fold` |
//! | `Defect(LaneCycle)` (`shaders.random.*`) | 8 | `nir_fs::lane_tree` | `deqp_defects_lanecycle_fs` |
//! | `Defect(Encode)` (`attribute_location.bind_aliasing.max_cond_*`) | 6 | vertex shader encode | `deqp_defects_encode_max_cond_float` |
//! | highp vec3 compare (past the defect: mixes highp and mediump) | 6 | `nir_fs.rs:14139` | `deqp_irindex_load_vec3_cmp` |
//! | `P::Op`'s value is not there when an operand reads it (a constant-folded mediump expression) | 2 | `nir_fs.rs:15732` `operand` from `op`, `select` | **`deqp_irindex2_op_val`** |
//! | not a defect now: algebraic-rewrite refusal (`matrix.mul.*`, `random.4`) | 8 | `nir_fs.rs:7678` (1), no site (7) | `deqp_irindex_mat3_uniform_conv` (the uniform one); the rest are the misc family |
//! | no refusal on the host (compile_pair succeeds) | 9 | `motion.rs:174` only builds the value | none |
//!
//! Only `op_val` is uncovered, so it is the only reference drawn: the
//! `dEQP-GLES2.functional.shaders.random.scalar_conversion.fragment.56` pair
//! (its `combined.56` partner has the same fragment shader), whose first
//! refusal is `Defect(IrIndex)` at the `operand` site that `sqrt_op_value`
//! met at 3497799a (that reference is past it now, [`MIXED`] in
//! `tests/mali_deqp_c/mali_deqp_irindex.rs`). Its shape: a mediump fragment shader whose
//! colour reads constants, two int uniforms and a dead ivec3 assignment.
//!
//! The reference was drawn with
//! `MESA_SHIM_WORK="$CONNECTED_DEPS_DIR/mesa-shim" tools/mali/deqp_ref.sh
//! <case>.vert <case>.frag tools/mali/testdata/deqp_irindex2_op_val --instrument shim`;
//! `tests/mali_ref` does the compare. `contract` checks every `deqp_irindex2_*`
//! reference on disk (`mali_ref::assert_contract`): each of [`LOWERED`] stays
//! byte-equal, each of [`DIFFERS`] keeps compiling, and every other one
//! compiles or is refused as a gap, never a back-end defect or a panic. The fix
//! (plan #402 item fix-irindex) moves a shape to [`LOWERED`] (or [`DIFFERS`])
//! in the same commit and drops the `#[ignore]`.
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_irindex2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the fix made byte-equal, without the `deqp_irindex2_`
/// prefix: each has a byte-compare test below that is not ignored.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's.
/// `op_val` since plan #402's fix-irindex: the int uniform pair has its
/// value where an operation reads it (nir_fs.rs `op`'s `Leaf::IntWide`
/// arm, `int_wide`). Mesa subtracts at fp32 and narrows each lane
/// (`FADD.f32 r0, u3.w0, r0^.neg`; ours `S32_TO_F32` of both words, one
/// `V2F32_TO_V2F16`, then `FADD.v2f16`: 10 `fs.fragment` words, Mesa's 12).
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["op_val"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["op_val"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn op_val() {
    mali_ref::assert_matches("deqp_irindex2_op_val");
}

/// The contract of every `deqp_irindex2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_irindex2_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
