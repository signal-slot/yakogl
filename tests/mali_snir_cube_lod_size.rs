// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! cube_lod_fs against its Mesa 26.2.1 reference
//! (`tools/mali/testdata/cube_lod_fs.expect.json`, drawn with
//! `tools/mali/testdata/vs_cube_edge_ref.sh`) on the shader NIR path (issue
//! #11251). The draw is 256x256, not gl_ref.py's 64x64, so the viewport's
//! FAU words are 128.0 (`tests/mali_ref` `DRAWN_AT`); every region is
//! byte-equal. The reference is of an ES 3.x context and the fragment
//! shader is GLSL ES 3.00, which a `report-es2` build does not take, so the
//! test is left out there.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_snir_cube_lod_size
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir, not(feature = "report-es2")))]
mod mali_ref;

#[test]
fn cube_lod_fs_matches_its_reference() {
    mali_ref::assert_matches("cube_lod_fs");
}
