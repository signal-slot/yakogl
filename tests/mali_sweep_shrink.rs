// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The sweep_passsets SHRINK cases of plan #367's acceptance check c4
//! (`python3 tools/mali/sweep_passsets.py --delta tools/cts/log`), pinned
//! (docs/notes/mali-sweep-shrink.md).
//!
//! The 21 cases reported (149, 177, 178, 179, 206, 215, 229 to 240, 243,
//! 248, 249) were mis-keyed: the tool ordered the records by the first ten
//! characters of their names, so `2026-11-t6-sweep-1a22bd38` (no day)
//! sorted after `2026-11-26-t6-sweep-d9efa418` and was taken for the
//! newest; all 21 PASS in d9efa418, the real newest.
//! [`the_board_records_pass_sets_only_grow`] pins the ordering fix on the
//! committed records. With the order right, one case the wrong order hid
//! shrank against all eight earlier records: 128 uniidxj, a real regression
//! of the compiler (REFUSED compile, FsVaryingLoad, at d9efa418; PASS at
//! 1a22bd38 and before). [`uniidx_j_is_byte_equal_to_mesa_26_2_1`] pins its fix
//! against a Mesa 26.2.1 drm-shim reference
//! (`tools/mali/testdata/sweep_uniidx_j.*`, drawn with `tools/mali/deqp_ref.sh
//! --instrument shim`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_sweep_shrink
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::path::Path;
use std::process::Command;

/// gl_test case 128's pair as the sweep builds it: the passthrough vertex
/// shader and `tools/shaders/es100/uniidx_j.frag`.
const CASE_VS: &str = include_str!("../tools/shaders/gl_test_es100/passthrough.vert");
const CASE_FS: &str = include_str!("../tools/shaders/es100/uniidx_j.frag");

/// The reference: the colour's two varying lanes beside the indexed
/// element's `.ba` keep the varying whole (`LD_VAR_BUF_IMM ... .v4`), and
/// the element's second word alone is loaded (`IADD_IMM.i32 #0x4`, then
/// `LD_PKA.i32`), every word, fact and FAU word equal.
#[test]
fn uniidx_j_is_byte_equal_to_mesa_26_2_1() {
    mali_ref::assert_matches("sweep_uniidx_j");
}

/// The sweep's own sources (the reference's with other comments) compile
/// to the same program, compared against the same reference.
#[test]
fn gl_test_case_128_compiles_as_its_reference() {
    let r = mali_ref::Reference::load("sweep_uniidx_j");
    let case = mali_ref::Reference { vs: CASE_VS.to_string(), fs: CASE_FS.to_string(), ..r };
    let pair = mali_ref::compile_pair(&case.vs, &case.fs).unwrap_or_else(|e| panic!("case 128 is refused: {e}"));
    let d = mali_ref::differences(&case, &pair);
    assert!(d.is_empty(), "case 128 differs from sweep_uniidx_j:\n{}", d.join("\n"));
}

/// c4: every earlier board record's PASS set is a subset of the newest's,
/// with the records in date order (a month-only name dated by the commit
/// that added it) and case 128 counted fixed only while d9efa418 is the
/// newest record (`tools/mali/sweep-fixed.txt`).
#[test]
fn the_board_records_pass_sets_only_grow() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("python3")
        .args(["-I", "tools/mali/sweep_passsets.py", "--delta", "tools/cts/log"])
        .current_dir(top)
        .output()
        .expect("python3 runs");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "sweep_passsets --delta failed:\n{text}{}", String::from_utf8_lossy(&out.stderr));
    assert!(!text.contains("SHRINK"), "{text}");
    /* the month-only records sort before the dated one of the same month
     * (their order among themselves is their commits' in a full clone, their
     * names' in a shallow one, so it is not pinned here) */
    let at = |name: &str| text.find(name).unwrap_or_else(|| panic!("{name} not listed:\n{text}"));
    let newest = at("2026-11-26-t6-sweep-d9efa418");
    assert!(at("2026-11-t6-sweep336") < newest, "{text}");
    assert!(at("2026-11-t6-sweep-1a22bd38") < newest, "{text}");
}
