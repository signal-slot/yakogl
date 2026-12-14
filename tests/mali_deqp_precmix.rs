// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_precmix_*` reference
//! (Mesa 26.2.1 drm-shim, plan #402 item `ref-precmix`,
//! `docs/notes/mali-deqp-precmix.md`) against the Mali online compiler.
//! HOST-ONLY run of `tools/mali/deqp-host-measure.sh` at 7a91313bb over the
//! slices `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (VK-GL-CTS
//! 93bca01), for the 218 cases the board first-refused with the mixed-precision
//! or the fragment-varying-load text: 84 still refuse on the host, 13 of them
//! with MIX (the rest: other refusals that other items own). Of those 13, 12
//! have a fragment shader byte-equal to an existing reference's
//! (`deqp_mixprec6_*`, `deqp_mixres_*`, `deqp_mixcol_*`, `deqp_mixprec2_*`,
//! `deqp_t3gap_*`); one has none:
//!
//! ```text
//! reference   dEQP-GLES2.functional.shaders.*   the shape
//! rnd_cond97  random.conditionals.fragment.97   no highp text; mediump varyings, int uniforms under if/else, swizzled constructors
//! ```
//!
//! No varying-load case (the 50 board refusals) is first-refused by that
//! text on the host any more. The reference is refused at the tip (since its
//! constant float `if`-conditions fold before the walks, issue #11309, past
//! MIX at [`FS_UNIFORM`]), so its test is `#[ignore]`d and [`refusals_pinned`] (running) pins its refusal and
//! checks that every `deqp_precmix_*` reference on disk is listed. The
//! lowering that lifts it removes the `ignore` and moves it from [`REFUSED`]
//! to [`MATCHED`] in the same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_precmix
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `rnd_cond97`'s refusal since its `if (d)` and `if (bvec3(j, i,
/// h).xyz.p)` fold (cfdead.rs through `nir::fold_f32`; it was the
/// mixed-precision text).
const FS_UNIFORM: &str = "Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp, is not lowered yet";

/// The references byte-equal now: none yet.
const MATCHED: &[&str] = &[];

/// Every refused reference with its whole refusal text.
const REFUSED: &[(&str, &str)] = &[("rnd_cond97", FS_UNIFORM)];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_precmix_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_precmix_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_precmix_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
#[ignore = "refused: a mediump fragment shader uniform of a form no reference draws; pinned by refusals_pinned"]
fn rnd_cond97() {
    mali_ref::assert_matches("deqp_precmix_rnd_cond97");
}
