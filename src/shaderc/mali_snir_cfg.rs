// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// Build-script code, `include!`d by the build script of every package that
// reads `cfg(mali_snir)` (the library's, yakogl-shaderc's,
// yakogl-shaderc-mali's and yakogl-shaderc-nir's), so that the rule exists
// once and the packages of one build agree on it.

/// Whether a `gpu-mali` build that names neither `mali-shader-nir` nor
/// `mali-old-walks` takes the shader NIR path. On: the path is the default
/// of a Mali build (issue #11251, docs/notes/mali-shader-nir.md 7.4), so
/// yakogl-shaderc-mali takes yakogl-shaderc-nir with `gpu-mali`, and the
/// library and yakogl-gl forward `gpu-mali` to it, so that every package of
/// a build agrees on the cfg. `mali-old-walks` builds the old walks alone.
const MALI_SNIR_DEFAULT: bool = true;

/// `cfg(mali_snir)`: the Mali's shader NIR compile path (online/mali/snir/)
/// is in the link. On with `mali-shader-nir` (the path asked for by name,
/// which wins over `mali-old-walks`), or in a `gpu-mali` build without
/// `mali-old-walks` once [`MALI_SNIR_DEFAULT`] is on. `mali-old-walks` keeps
/// a Mali build on the old walks alone (nir/, nir_fs/).
fn mali_snir() {
    println!("cargo::rustc-check-cfg=cfg(mali_snir)");
    let on = |f: &str| std::env::var_os(format!("CARGO_FEATURE_{f}")).is_some();
    let by_default = MALI_SNIR_DEFAULT && on("GPU_MALI") && !on("MALI_OLD_WALKS");
    if on("MALI_SHADER_NIR") || by_default {
        println!("cargo:rustc-cfg=mali_snir");
    }
}
