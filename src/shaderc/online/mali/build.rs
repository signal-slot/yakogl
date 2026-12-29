// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `cfg(mali_snir)`, the Mali's shader NIR path in the link: the rule of
//! src/shaderc/mali_snir_cfg.rs, which yakogl-shaderc and the library share,
//! so that this package reads the cfg as they do.

include!("../../mali_snir_cfg.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../mali_snir_cfg.rs");
    mali_snir();
}
