// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_varyload2_*` reference
//! (Mesa 26.2.1 on drm-shim, GPU g610, plan #402 item `ref-varyload2`,
//! `docs/notes/mali-deqp-varyload2.md`) against the Mali online compiler.
//! The references are the shapes of the refusal "a fragment varying load or
//! conversion of a form no reference draws" (LOAD) that are still refused at
//! the tip 37c926741 and that neither an existing `deqp_*` fragment shader
//! (byte-identical text) nor plan #402's `lower-mixprec5` (d819732ed, in
//! review) covers. Each source is the verbatim shader pair of a HOST-ONLY
//! `tools/mali/deqp-host-measure.sh` run at the tip over the slices
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (VK-GL-CTS 93bca01),
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (`--uniform-values`).
//!
//! HOST-ONLY shape table of the 53 cases the tip first-refuses with LOAD:
//!
//! ```text
//! shape / reference   cases  dEQP-GLES2.functional.shaders.*                                 covered by
//! rnd46               4      random.{conditionals,scalar_conversion,swizzle,texture}         deqp_varyload2_rnd46 (new)
//!                            .fragment.46: gl_FragColor = vec4(0, c * b, a, 0), two mediump
//!                            float varyings as one v2 f32 load, converted as a pair
//! rnd46_comb          1      random.scalar_conversion.combined.46: the same fragment shader, deqp_varyload2_rnd46_comb (new)
//!                            `a` a constant the link folds into a FAU word, `b` alone
//! rnd_other           2      random.comparison_ops.fragment.46, random.swizzle.fragment.41   deqp_misc2_algebraic_random46, deqp_varyload_swz41
//! op_vec_scalar       38     operator.binary_operator.{add,sub,mul,div}{,_assign_effect,     identical text (deqp_varyres_st_*, deqp_mixprec3_hp_vec3_sum,
//!                            _assign_result}.highp_{float_vec2,float_vec3,vec2_float,          deqp_mixprec5_*) or lower-mixprec5: all 38 compile on d819732ed
//!                            vec3_float}, common_functions.{clamp,max,min}.highp_{vec2,vec3}_float
//! mix_vec_float       2      common_functions.mix.highp_{vec2,vec3}_float                    deqp_varyres_st_mix_vec{2,3}; MIX / operand text on d819732ed
//! fn_lane             6      common_functions.{mod,smoothstep}.highp_*, geometric.refract    deqp_mixprec5_*, deqp_highpfs_*, deqp_varyres_st_smooth_vec2;
//!                                                                                            FRAGCOLOR_LANE text on d819732ed
//! ```
//!
//! 4+1+2+38+2+6 = 53. Both new references are refused at the tip with LOAD,
//! and on d819732ed too, so their tests are `#[ignore]`d and
//! [`refusals_pinned`] (running) holds the refusal and checks that every
//! `deqp_varyload2_*` reference on disk is listed. The lowering that lifts one
//! removes its `ignore` and moves it from [`REFUSED`] to [`MATCHED`] in the
//! same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_varyload2
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const LOAD: &str = "Valhall: a fragment varying load or conversion of a form no reference draws (a colour lane of unmeasured precision beside a mediump varying, an aligned pair converted apart, lanes converted out of Mesa's order) is not lowered yet";

/// The references byte-equal now: none yet.
const MATCHED: &[&str] = &[];

/// Every refused reference with its whole refusal text.
const REFUSED: &[(&str, &str)] = &[("rnd46", LOAD), ("rnd46_comb", LOAD)];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_varyload2_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_varyload2_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_varyload2_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// `random.conditionals.fragment.46`: `vec4(0, c * b, a, 0)` from two
/// mediump float varyings that Mesa loads as one `v2` f32 pair and converts
/// with one `V2F32_TO_V2F16`.
#[test]
#[ignore = "refused: a fragment varying load or conversion of a form no reference draws; pinned by refusals_pinned"]
fn rnd46() {
    mali_ref::assert_matches("deqp_varyload2_rnd46");
}

/// `random.scalar_conversion.combined.46`: the same fragment shader, but the
/// vertex shader writes `a` a constant, so Mesa's link folds it into a FAU
/// word (fp16 1.0) and loads `b` alone, converted by an `FADD.f32` into a
/// half.
#[test]
#[ignore = "refused: a fragment varying load or conversion of a form no reference draws; pinned by refusals_pinned"]
fn rnd46_comb() {
    mali_ref::assert_matches("deqp_varyload2_rnd46_comb");
}
