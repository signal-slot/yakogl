// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsconst3_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-vsconst-next`,
//! `docs/notes/mali-deqp-vsconst3.md`) against the Mali online compiler: the
//! vertex-shader shapes of the refusal "a constant operation on or to a value
//! that is not a finite normal float" that no earlier reference draws at the
//! tip. The reference is refused, so its test is `#[ignore]`d with the
//! refusal; `refusals_pinned` runs now and holds its text, so a lowering must
//! move the pin (and remove the `#[ignore]`).
//!
//! HOST-ONLY at `8ebe4fc8e` (`tools/mali/deqp-host-measure.sh` over the cases
//! of `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv`):
//! 8 cases first refuse with this text, 7 of them in the fragment shader
//! (not this item) and one in the vertex shader.
//!
//! | shape | reference here | cases, HOST-ONLY | board |
//! |---|---|---|---|
//! | VC3-A random program mixing `log2`/`log`/`exp` of constants with integer constant folding (`random_mixed`) | `random_vertex56` | `shaders.random.all_features.vertex.56` (1) | 1 Fail (arithmetic) |
//!
//! The sources are verbatim from the host run's `.qpa` (VK-GL-CTS 93bca01).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsconst3
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::ConstantFold`.
const CONST_FOLD: &str = "Valhall: a constant operation on or to a value that is not a finite normal float";

/// Every reference with its refusal at the tip (all refused).
const REFUSED: &[(&str, &str)] = &[("random_vertex56", CONST_FOLD)];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_vsconst3_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = REFUSED.iter().map(|(n, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vsconst3_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_vsconst3_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
#[ignore = "refused: a constant operation on or to a value that is not a finite normal float (VC3-A: dEQP random all_features vertex.56), mali-deqp-vsconst3.md"]
fn random_vertex56() {
    mali_ref::assert_matches("deqp_vsconst3_random_vertex56");
}
