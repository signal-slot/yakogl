// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_fsint3_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-fsint-next`,
//! `docs/notes/mali-deqp-fsint3.md`) against the Mali online compiler: the
//! fragment-shader shapes of the refusal "Valhall: an integer or boolean
//! value is not lowered yet" that no earlier reference draws at the tip.
//! Every one is refused, so each is `#[ignore]`d with its refusal;
//! `refusals_pinned` runs now and holds each refusal's text, so a lowering
//! must move its pin (and remove the `#[ignore]`).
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
//! | `seqcond` | `shaders.conditionals.if.sequence_condition_fragment` | `if (false, in0 >= 1.0)` comma condition, comma statement body, two `isOk` bools | 22 | refused: an integer or boolean value |
//! | `seqstmt` | `shaders.conditionals.if.sequence_statements_fragment` | `if (in0 >= 1.0) out0 = 1.0, out1 = 0.0;` comma statement body, two `isOk` bools | 22 | refused: an integer or boolean value |
//! | `vc_bfib_bvec4` | `shaders.conversions.vector_combine.bool_float_int_bool_to_bvec4_fragment` | `bvec4(bool, float, int(v*1.0025), bool)` compared with `uniform bvec4` | 24 | refused: an integer or boolean value |
//! | `vc_bfiv2_bvec4` | `shaders.conversions.vector_combine.bool_float_ivec2_to_bvec4_fragment` | `bvec4(bool, float, ivec2(v*1.0025))` compared with `uniform bvec4` | 26 | refused: an integer or boolean value |
//! | `fn_arr_local_bool` | `shaders.functions.array_arguments.local_in_bool_fragment` | local `bool arr[4]` of `!bvec4` lanes passed to a function, then `bvec4(arr[..])` compared with `uniform bvec4` | 24 | refused: an integer or boolean value |
//! | `rnd_cond24` | `shaders.random.conditionals.fragment.24` | random conditionals; the `combined.24` fragment source is byte-equal | 26 | refused: an integer or boolean value |
//! | `rnd_cond76` | `shaders.random.conditionals.fragment.76` | random conditionals; the `combined.76` fragment source is byte-equal | 7 | refused: an integer or boolean value |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsint3
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::IntegerValue`.
const INT_VALUE: &str = "an integer or boolean value";

/// Every reference with its refusal at the tip (all refused), without the
/// `Valhall: ` prefix and the ` is not lowered yet` suffix.
const REFUSED: &[(&str, &str)] = &[
    ("basic91", INT_VALUE),
    ("seqcond", INT_VALUE),
    ("seqstmt", INT_VALUE),
    ("vc_bfib_bvec4", INT_VALUE),
    ("vc_bfiv2_bvec4", INT_VALUE),
    ("fn_arr_local_bool", INT_VALUE),
    ("rnd_cond24", INT_VALUE),
    ("rnd_cond76", INT_VALUE),
];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_fsint3_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = REFUSED.iter().map(|(n, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_fsint3_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| {
            mali_ref::refusal_change(&format!("deqp_fsint3_{name}"), &format!("Valhall: {text} is not lowered yet"))
        })
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
#[ignore = "refused: an integer or boolean value; pinned by refusals_pinned"]
fn basic91() {
    mali_ref::assert_matches("deqp_fsint3_basic91");
}

#[test]
#[ignore = "refused: an integer or boolean value; pinned by refusals_pinned"]
fn seqcond() {
    mali_ref::assert_matches("deqp_fsint3_seqcond");
}

#[test]
#[ignore = "refused: an integer or boolean value; pinned by refusals_pinned"]
fn seqstmt() {
    mali_ref::assert_matches("deqp_fsint3_seqstmt");
}

#[test]
#[ignore = "refused: an integer or boolean value; pinned by refusals_pinned"]
fn vc_bfib_bvec4() {
    mali_ref::assert_matches("deqp_fsint3_vc_bfib_bvec4");
}

#[test]
#[ignore = "refused: an integer or boolean value; pinned by refusals_pinned"]
fn vc_bfiv2_bvec4() {
    mali_ref::assert_matches("deqp_fsint3_vc_bfiv2_bvec4");
}

#[test]
#[ignore = "refused: an integer or boolean value; pinned by refusals_pinned"]
fn fn_arr_local_bool() {
    mali_ref::assert_matches("deqp_fsint3_fn_arr_local_bool");
}

#[test]
#[ignore = "refused: an integer or boolean value; pinned by refusals_pinned"]
fn rnd_cond24() {
    mali_ref::assert_matches("deqp_fsint3_rnd_cond24");
}

#[test]
#[ignore = "refused: an integer or boolean value; pinned by refusals_pinned"]
fn rnd_cond76() {
    mali_ref::assert_matches("deqp_fsint3_rnd_cond76");
}
