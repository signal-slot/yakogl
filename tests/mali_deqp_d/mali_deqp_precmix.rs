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
//! text on the host any more. The reference is byte-equal on the shader NIR path; its test is
//! `#[ignore]`d on the old walks. `contract`
//! checks every `deqp_precmix_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal and
//! every other one compiles or is refused as a gap, never a back-end defect or
//! a panic. The old walks' [`MATCHED`] is empty.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_precmix::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references byte-equal now: `rnd_cond97`, on the shader NIR path only.
#[cfg(mali_snir)]
const MATCHED: &[&str] = &["rnd_cond97"];
#[cfg(not(mali_snir))]
const MATCHED: &[&str] = &[];

/// The contract of every `deqp_precmix_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_precmix_", MATCHED, &[]);
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn rnd_cond97() {
    mali_ref::assert_matches("deqp_precmix_rnd_cond97");
}
