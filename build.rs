// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the library's build needs beside its Rust: `cfg(mesa_reference)`
//! (src/shaderc/mesa_reference_cfg.rs, the one rule every package that reads
//! the cfg shares). tests/ reads it (tests/internal_programs.rs): the tests
//! are this package's.
//!
//! The C a build compiles is its crates': the PowerVR's csbgen packers are
//! yakogl-pvr's script (src/pvr/build.rs), the precompiled table and, for
//! `gpu-v3d`, Mesa's QPU packer yakogl-shaderc's (src/shaderc/build.rs).

include!("src/shaderc/mesa_reference_cfg.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/shaderc/mesa_reference_cfg.rs");
    mesa_reference();
}
