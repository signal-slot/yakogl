// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What this crate's build needs beside its Rust:
//!
//! * `cfg(mesa_reference)` (src/shaderc/mesa_reference_cfg.rs, the one rule
//!   every package that reads the cfg shares): mod.rs holds Mesa's programs
//!   for the back end's own jobs under it.
//! * The backend's csbgen packers. backend.rs packs its texture, PBE and
//!   fragment-register words with Mesa 26.2.1's csbgen packers
//!   (driver/src/pvr/generated/csbgen/rogue/, Mesa's generator over the
//!   vendored XML). Those are static inline C functions; bindgen's
//!   `--wrap-static-fns` made non-static wrappers for the ones the backend
//!   calls (driver/src/pvr/generated/csbgen_wrap.c, committed with its Rust
//!   side csbgen.rs by `yakogl-tools csbgen-bindings`), and this script
//!   compiles them. Nothing here runs bindgen: no build needs libclang.
//!
//! Only a `gpu-powervr` build compiles the C (without the feature the crate
//! is empty), so no image carries another GPU's.
//!
//! One rule for every target: the host tests, the Zephyr archive and a
//! bare-metal one all go through this script, and the C build systems do
//! not compile the file a second time. The compiler is the `cc` crate's
//! choice, which the C builds steer through its environment variables
//! (`CC_<target>`, `CFLAGS_<target>`, `AR_<target>`; capi/yakogl_capi.cmake
//! passes the Zephyr toolchain's, baremetal.mk its own). On a target with no
//! operating system (`target_os = "none"`) the file is compiled
//! freestanding, with the few C library declarations it includes taken from
//! `driver/compat/freestanding/` (the definitions are the platform's:
//! Zephyr's libc, or the bare-metal application's), and, when nothing names
//! a compiler, with clang (`--target` from the Rust triple), since a host
//! has no `aarch64-none-elf-gcc` as a rule. NDEBUG as Mesa's release builds,
//! on every target, so a packer shifts a value into its field without
//! asserting its width, which is what the hand-written words it replaced
//! did.

use std::env;
use std::path::{Path, PathBuf};

include!("../shaderc/mesa_reference_cfg.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../shaderc/mesa_reference_cfg.rs");
    mesa_reference();
    if env::var_os("CARGO_FEATURE_GPU_POWERVR").is_some() {
        pvr_csbgen();
    }
}

/// The repository's root: this package's directory is its `src/pvr`.
fn root() -> PathBuf {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    dir.ancestors().nth(2).expect("src/pvr has two parents").to_path_buf()
}

/// Freestanding flags and the default compiler for a target with no
/// operating system; nothing on a hosted one.
fn freestanding(b: &mut cc::Build, decls: &Path) {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os != "none" {
        return;
    }
    b.include(decls).flag("-ffreestanding").flag("-fno-stack-protector");
    let target = env::var("TARGET").expect("cargo sets TARGET");
    let named = [format!("CC_{target}"), format!("CC_{}", target.replace('-', "_")), "TARGET_CC".to_string()]
        .iter()
        .any(|v| env::var_os(v).is_some());
    if !named {
        b.compiler("clang");
    }
}

fn pvr_csbgen() {
    let root = root();
    let mesa = root.join("third_party/mesa-26.2.1");
    let compat = root.join("driver/compat");
    let generated = root.join("driver/src/pvr/generated");
    let wrap = generated.join("csbgen_wrap.c");
    for dep in [
        wrap.clone(),
        generated.join("csbgen"),
        compat.join("pvr_csbgen_rs.h"),
        compat.join("pvr_mesa.h"),
        compat.join("freestanding"),
        mesa.join("src/imagination/csbgen/pvr_packet_helpers.h"),
        mesa.join("src/imagination/include/pvr_types.h"),
    ] {
        println!("cargo:rerun-if-changed={}", dep.display());
    }

    let mut b = cc::Build::new();
    b.file(&wrap)
        .include(&compat)
        .include(&generated)
        .include(mesa.join("src/imagination"))
        .include(mesa.join("src"))
        .include(mesa.join("include"))
        .define("NDEBUG", None)
        .std("gnu11")
        .warnings(true)
        .extra_warnings(false);
    freestanding(&mut b, &compat.join("freestanding"));
    b.compile("yakogl_pvr_csbgen");
}
