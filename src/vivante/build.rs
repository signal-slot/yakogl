// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What this crate's build needs beside its Rust: `cfg(mesa_reference)`
//! (src/shaderc/mesa_reference_cfg.rs, the one rule every package that reads
//! the cfg shares). mod.rs holds etnaviv's clear shaders under it, which the
//! host tests hold the back end's own to. The GC7000 build compiles no C
//! here.

include!("../shaderc/mesa_reference_cfg.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../shaderc/mesa_reference_cfg.rs");
    mesa_reference();
}
