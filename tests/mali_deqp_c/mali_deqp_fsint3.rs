// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_fsint3_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-fsint-next`,
//! `docs/notes/mali-deqp-fsint3.md`) against the Mali online compiler: the
//! fragment-shader shapes of the refusal "Valhall: an integer or boolean
//! value is not lowered yet" that no earlier reference draws at the tip.
//! Every one was refused when drawn; a lowered one has a plain test and is
//! in `MATCHED`, a refused one is `#[ignore]`d. `contract` checks every
//! `deqp_fsint3_*` reference on disk (`mali_ref::assert_contract`): each of
//! `MATCHED` stays byte-equal, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic.
//!
//! HOST-ONLY at `8ebe4fc8e` (`tools/mali/deqp-host-measure.sh` over the
//! refusals of `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`): 17
//! cases still first refuse in the fragment shader with this text (board
//! verdict at `8ff01055`: Fail). Nine of them have a byte-equal fragment
//! source among the earlier references (`deqp_intval3_cond_{complex,compound}_fs`,
//! `deqp_fsint_conv_bool_float_int_to_bvec3`, `deqp_fsintres_*`,
//! `deqp_intrnd_int_uniform_lanes_fs`). The other eight are drawn here;
//! `combined.24` and `combined.76` have the fragment source of `fragment.24`
//! and `fragment.76`. Sources are verbatim from the host run's `.qpa`
//! (VK-GL-CTS 93bca01; each `.license` sibling names its case).
//!
//! | reference | case (`dEQP-GLES2.functional.`) | shape | fs words | verdict at the tip |
//! |---|---|---|--:|---|
//! | `basic91` | `fragment_ops.interaction.basic_shader.91` | random-style: int/bool varyings compared as `vec4(..)==vec4(..)` and `ivec2(b,b)==ivec2(true,c)`, `if`/`else` on `gl_FragColor` | 33 | refused: an integer or boolean value |
//! | `seqcond` | `shaders.conditionals.if.sequence_condition_fragment` | `if (false, in0 >= 1.0)` comma condition, comma statement body, two `isOk` bools | 22 | byte-equal (`lower-fsint3`) |
//! | `seqstmt` | `shaders.conditionals.if.sequence_statements_fragment` | `if (in0 >= 1.0) out0 = 1.0, out1 = 0.0;` comma statement body, two `isOk` bools | 22 | byte-equal (`lower-fsint3`) |
//! | `vc_bfib_bvec4` | `shaders.conversions.vector_combine.bool_float_int_bool_to_bvec4_fragment` | `bvec4(bool, float, int(v*1.0025), bool)` compared with `uniform bvec4` | 24 | byte-equal (`lower-fsint-next`) |
//! | `vc_bfiv2_bvec4` | `shaders.conversions.vector_combine.bool_float_ivec2_to_bvec4_fragment` | `bvec4(bool, float, ivec2(v*1.0025))` compared with `uniform bvec4` | 26 | byte-equal (`lower-fsint-next`) |
//! | `fn_arr_local_bool` | `shaders.functions.array_arguments.local_in_bool_fragment` | local `bool arr[4]` of `!bvec4` lanes passed to a function, then `bvec4(arr[..])` compared with `uniform bvec4` | 24 | byte-equal (`lower-fsint-next`) |
//! | `rnd_cond24` | `shaders.random.conditionals.fragment.24` | random conditionals; the `combined.24` fragment source is byte-equal | 26 | refused: an integer or boolean value |
//! | `rnd_cond76` | `shaders.random.conditionals.fragment.76` | random conditionals; the `combined.76` fragment source is byte-equal | 7 | byte-equal (`lower-fsint3`) |
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_fsint3::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering made byte-equal (plan #402 item
/// `lower-fsint3`, then `lower-fsint-next`): each has a plain byte-compare
/// test below.
const MATCHED: &[&str] = &["rnd_cond76", "seqcond", "seqstmt", "vc_bfib_bvec4", "vc_bfiv2_bvec4", "fn_arr_local_bool"];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["basic91", "rnd_cond24"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn basic91() {
    mali_ref::assert_matches("deqp_fsint3_basic91");
}

#[test]
fn seqcond() {
    mali_ref::assert_matches("deqp_fsint3_seqcond");
}

#[test]
fn seqstmt() {
    mali_ref::assert_matches("deqp_fsint3_seqstmt");
}

#[test]
fn vc_bfib_bvec4() {
    mali_ref::assert_matches("deqp_fsint3_vc_bfib_bvec4");
}

#[test]
fn vc_bfiv2_bvec4() {
    mali_ref::assert_matches("deqp_fsint3_vc_bfiv2_bvec4");
}

#[test]
fn fn_arr_local_bool() {
    mali_ref::assert_matches("deqp_fsint3_fn_arr_local_bool");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn rnd_cond24() {
    mali_ref::assert_matches("deqp_fsint3_rnd_cond24");
}

#[test]
fn rnd_cond76() {
    mali_ref::assert_matches("deqp_fsint3_rnd_cond76");
}

/// The contract of every `deqp_fsint3_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fsint3_", &[MATCHED, SNIR_LOWERED].concat(), &[]);
}
