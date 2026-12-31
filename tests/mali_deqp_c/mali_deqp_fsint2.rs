// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_fsint2_*` reference (Mesa
//! 26.2.1, plan #402 item `ref-fsint2`) against the Mali online compiler: the
//! extra fragment-shader integer/boolean references design-fsint asked for
//! beside `deqp_fsint_*` (`tests/mali_deqp_c/mali_deqp_fsint.rs`). Each pair is the one
//! dEQP-GLES2 (VK-GL-CTS 93bca01) writes, verbatim from the `.qpa` of a
//! HOST-ONLY `tools/mali/deqp-host-measure.sh` run at ab919063 (the slices of
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`), drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! The ones the compiler makes byte-equal run ([`MATCHED`]: since plan
//! #402 item lower-fsint, `fn_bvec2_ne`'s `inot` of a 16-bit `ieq` and
//! `step_lowp_float`'s fp32 compare of two varyings' lanes; since plan #377
//! item lower-intval-fs-rest, `step_lowp_vec2`); the rest are
//! `#[ignore]`d. `contract` checks every `deqp_fsint2_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal and
//! every other one compiles or is refused as a gap, never a back-end defect or
//! a panic.
//!
//! HOST-ONLY shapes at ab919063 (board verdict: every case below refused "an
//! integer or boolean value" on the board at 8ff01055; `fs` the words of
//! Mesa's `fs.fragment` region):
//!
//! | reference | case | shape | fs | verdict at the tip |
//! |---|---|---|---|---|
//! | `rnd_cond9` | `random.conditionals.fragment.9` | dead `if`/`else` over int, ivec and bool globals and uniforms (Mesa drops every uniform; the colour is `vec4(s, 0.5, 1, r < q)`, `s` 0 and `q` -1.0) | 9 | byte-equal: its dead `if`/`else` is removed before the walk (cfdead.rs, plan #387 mali-train-4) |
//! | `rnd_trig93` | `random.trigonometric.fragment.93` | int and bool constants and globals into `gl_FragColor`, then `asin(vec4) * tan(vec4)` overwrites it | 48 | refused: arithmetic other than +, -, * and abs (the integer/boolean text until lower-fsint) |
//! | `fn_bvec2_ne` | `functions.datatypes.bool_bvec2_fragment` | `bvec2(v_in0)` into a user function `!(a.x == a.y)`, compared with `uniform bool ref_out0` (`isOk`), the bool in three colour lanes | 14 | byte-equal (lower-fsint) |
//! | `step_lowp_float` | `operator.common_functions.step.lowp_float_fragment` | lowp `step(float, float)`, one lane, `* 0.5 + 0.25` | 12 | byte-equal (lower-fsint) |
//! | `step_lowp_vec2` | `operator.common_functions.step.lowp_vec2_fragment` | lowp `step(vec2, vec2)`, two lanes, `* 0.5 + 0.25` | 17 | byte-equal (plan #377 lower-intval-fs-rest: the colour's `vec2(0.0, b2f)` operand) |
//!
//! Not drawn: `operator.binary_operator.logical_or.bool_fragment`, whose
//! pair is byte for byte `deqp_intval4_logical_or_fs` (pinned refused, "an
//! integer or boolean value", in `tests/mali_deqp_c/mali_deqp_intval4.rs`).
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_fsint2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the compiler makes byte-equal.
const MATCHED: &[&str] = &["fn_bvec2_ne", "step_lowp_float", "step_lowp_vec2", "rnd_cond9"];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["rnd_trig93"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The contract of every `deqp_fsint2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fsint2_", &[MATCHED, SNIR_LOWERED].concat(), &[]);
}

#[test]
fn rnd_cond9() {
    mali_ref::assert_matches("deqp_fsint2_rnd_cond9");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn rnd_trig93() {
    mali_ref::assert_matches("deqp_fsint2_rnd_trig93");
}

/// Drawn with `--uniform-values`: `ref_out0` is true.
#[test]
fn fn_bvec2_ne() {
    mali_ref::assert_matches("deqp_fsint2_fn_bvec2_ne");
}

#[test]
fn step_lowp_float() {
    mali_ref::assert_matches("deqp_fsint2_step_lowp_float");
}

#[test]
fn step_lowp_vec2() {
    mali_ref::assert_matches("deqp_fsint2_step_lowp_vec2");
}
