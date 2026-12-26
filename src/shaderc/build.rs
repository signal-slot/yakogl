// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What this crate's build needs beside its Rust:
//!
//! * `cfg(mesa_reference)` (mesa_reference_cfg.rs, the one rule the library's
//!   build script shares).
//! * `cfg(mali_snir)`: the Mali's shader NIR path in the link (mali_snir_cfg.rs,
//!   shared the same way).
//! * `precompiled-shaders`: the table named by YAKOGL_PRECOMPILED_TABLE as
//!   `shaderc::precompiled::table`.
//! * `gpu-v3d`: Mesa 26.2.1's QPU packer
//!   (`third_party/mesa-26.2.1/src/broadcom/qpu/{qpu_pack.c,qpu_instr.c}`,
//!   unmodified) and its adapter `online/v3d/qpu_mesa.c`
//!   (docs/source-form.md, F1), which the V3D code generator calls
//!   (online/v3d/qpu_ffi.rs).
//!
//! A build compiles only its own GPU's C, so no image carries another
//! GPU's; the PowerVR, GC7000 and Mali-G610 code generators have none.
//!
//! One rule for every target: the host tests, the Zephyr archive and a
//! bare-metal one all go through this script, and the C build systems do not
//! compile these files a second time. The compiler is the `cc` crate's
//! choice, which the C builds steer through its environment variables
//! (`CC_<target>`, `CFLAGS_<target>`, `AR_<target>`; capi/yakogl_capi.cmake
//! passes the Zephyr toolchain's, baremetal.mk its own). On a target with no
//! operating system (`target_os = "none"`) the files are compiled
//! freestanding, with the few C library declarations they include taken from
//! `online/v3d/freestanding/` (the definitions are the platform's: Zephyr's
//! libc, or the bare-metal application's), and, when nothing names a
//! compiler, with clang (`--target` from the Rust triple), since a host has
//! no `aarch64-none-elf-gcc` as a rule. NDEBUG as Mesa's release builds, on a
//! target with no operating system.

use std::env;
use std::path::{Path, PathBuf};

include!("mesa_reference_cfg.rs");
include!("mali_snir_cfg.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=mesa_reference_cfg.rs");
    println!("cargo:rerun-if-changed=mali_snir_cfg.rs");
    mesa_reference();
    mali_snir();
    precompiled_table();
    if env::var_os("CARGO_FEATURE_GPU_V3D").is_some() {
        v3d_qpu();
    }
}

/// `precompiled-shaders`: the table yakogl-precompile wrote, named by
/// YAKOGL_PRECOMPILED_TABLE, compiled in as `shaderc::precompiled::table`
/// through `$OUT_DIR/precompiled_table.rs` (one `#[path]` module line: the
/// table is a module file with inner attributes, which `include!` cannot
/// take). Rebuilt when the variable or the file changes.
fn precompiled_table() {
    println!("cargo:rerun-if-env-changed=YAKOGL_PRECOMPILED_TABLE");
    if env::var_os("CARGO_FEATURE_PRECOMPILED_SHADERS").is_none() {
        return;
    }
    let Some(path) = env::var_os("YAKOGL_PRECOMPILED_TABLE") else {
        panic!(
            "feature `precompiled-shaders` needs YAKOGL_PRECOMPILED_TABLE: the table yakogl-precompile wrote \
             (cargo run -p yakogl-precompile --features gpu-<gpu> -- -o <file>; tools/README.md)"
        );
    };
    // A relative path is from the repository's root, where the builds that
    // name one run cargo (a build script runs in its package's directory).
    let path = root().join(path);
    let abs = path.canonicalize().unwrap_or_else(|e| panic!("YAKOGL_PRECOMPILED_TABLE={}: {e}", path.display()));
    let text = abs.to_str().unwrap_or_else(|| panic!("YAKOGL_PRECOMPILED_TABLE={}: not UTF-8", abs.display()));
    assert!(!text.contains('"'), "YAKOGL_PRECOMPILED_TABLE={text}: a path with a quote");
    println!("cargo:rerun-if-changed={text}");
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("precompiled_table.rs");
    std::fs::write(&out, format!("#[path = \"{text}\"]\nmod table;\n"))
        .unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}

/// The repository's root: this package's directory is its `src/shaderc`.
fn root() -> PathBuf {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    dir.ancestors().nth(2).expect("src/shaderc has two parents").to_path_buf()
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

fn v3d_qpu() {
    let root = root();
    let mesa = root.join("third_party/mesa-26.2.1");
    let adapter = root.join("src/shaderc/online/v3d");
    let files = [
        mesa.join("src/broadcom/qpu/qpu_pack.c"),
        mesa.join("src/broadcom/qpu/qpu_instr.c"),
        adapter.join("qpu_mesa.c"),
    ];
    for dep in files.iter().cloned().chain([
        mesa.join("src/broadcom/qpu/qpu_instr.h"),
        mesa.join("src/broadcom/common/v3d_device_info.h"),
        mesa.join("src/util"),
        mesa.join("include"),
        adapter.join("freestanding"),
    ]) {
        println!("cargo:rerun-if-changed={}", dep.display());
    }

    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mut b = cc::Build::new();
    b.files(&files)
        .include(mesa.join("src"))
        .include(mesa.join("include"))
        // What Mesa's meson.build finds on every compiler we use; without
        // them util/bitscan.h declares ffs()/ffsll() as library calls.
        .define("HAVE___BUILTIN_FFS", None)
        .define("HAVE___BUILTIN_FFSLL", None)
        .std("gnu11")
        .warnings(true)
        .extra_warnings(false)
        // Mesa's own flag for these files (src/broadcom/qpu/meson.build,
        // no_override_init_args): qpu_instr.c's designated initialisers
        // override on purpose. gcc and clang both take this spelling.
        .flag("-Wno-override-init");
    if os == "none" {
        b.define("NDEBUG", None);
    }
    freestanding(&mut b, &adapter.join("freestanding"));
    b.compile("yakogl_v3d_qpu");
}
