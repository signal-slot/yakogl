// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// Build-script code, `include!`d by the build script of every package that
// reads `cfg(mesa_reference)` (this crate's build.rs and the library's), so
// that the rule exists once.

/// `cfg(mesa_reference)`: the Mesa reference table (`tests/reference/`) is
/// compiled into this build. Two builds take it: one that asks for it as its
/// shader table (`mesa-reference-table`, the measurement images), and the host
/// tests (`host-test`), which compare our compiler with it, unless they ask
/// for no table (`no-shader-table`, or a `gpu-v3d` / `gpu-mali` build: they have
/// no reference table). No other build compiles it, so no other
/// product build can link a Mesa-built row (tools/check.sh, "no Mesa
/// reference in the artefact").
fn mesa_reference() {
    println!("cargo::rustc-check-cfg=cfg(mesa_reference)");
    let on = |f: &str| std::env::var_os(format!("CARGO_FEATURE_{f}")).is_some();
    // The V3D and the Mali have no Mesa reference table (src/shaderc/lib.rs
    // refuses them with it), so a host-test build of either takes none.
    let no_ref_gpu = on("GPU_V3D") || on("GPU_MALI");
    if on("MESA_REFERENCE_TABLE") || (on("HOST_TEST") && !on("NO_SHADER_TABLE") && !no_ref_gpu) {
        println!("cargo:rustc-cfg=mesa_reference");
    }
}
