// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Fragment `faceforward` and `pow` (plan #494, item fix-fs-ffwd-pow;
//! `src/shaderc/online/mali/nir_fs/ffwd_pow.rs`), byte-compared against
//! the Mesa 26.2.1 references `tools/mali/testdata/deqp_ffwd_pow_*`: the
//! dEQP-GLES2 programs verbatim, drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (G610 drm-shim, `--uniform-values`).
//!
//! * `deqp_ffwd_pow_ffwd_mediump_float`:
//!   `shaders.operator.geometric.faceforward.mediump_float_fragment`. The
//!   front end's `bcsel(flt(fmul(nref, i), 0.0), n, fneg(n))` was refused
//!   at the select arm (`nir_fs/instr_int.rs`, `MaliError::Arithmetic`);
//!   it is Mesa's `FMA.v2f16` product, `FCMP_OR.v2f16.lt.m1` and
//!   `MUX.v2i16`, the select placed as the expression it is (GLSL's
//!   `ir_triop_csel`, not a `?:`'s `if`: `nir_fs/order.rs`).
//! * `deqp_ffwd_pow_pow_mediump_vec3`, `_vec4`:
//!   `shaders.operator.exponential.pow.mediump_vec{3,4}_fragment`. Each
//!   lane's `fpow` of two varyings' fp32 words was refused in the colour's
//!   pair graph (`nir_fs/vectorise.rs`, a kernel beside another lane); the
//!   lanes are now one vector's kernels (`nir_fs/mates.rs`
//!   `vector_lanes`), as `sin`'s and `log2`'s are: the three or four
//!   `FREXPE`..`FLOGD` kernels, then each lane's `FMA_RSCALE.f32` and
//!   `FEXP.f32`, narrowed and packed as Mesa's colour words are.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_ffwd_pow
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references this item made byte-equal, without the prefix.
const LOWERED: &[&str] = &["ffwd_mediump_float", "pow_mediump_vec3", "pow_mediump_vec4"];

/// Mesa's form of each lowering, read from the references' disassembly.
const MESA_FORMS: &[(&str, &[&str])] = &[
    ("ffwd_mediump_float", &["FMA.v2f16", "FCMP_OR.v2f16.lt.m1", "MUX.v2i16"]),
    ("pow_mediump_vec3", &["FLOGD.f32", "FMA_RSCALE.f32", "FEXP.f32", "MKVEC.v2i16"]),
    ("pow_mediump_vec4", &["FLOGD.f32", "FMA_RSCALE.f32", "FEXP.f32", "MKVEC.v2i16"]),
];

#[test]
fn references_parse() {
    let root = env!("CARGO_MANIFEST_DIR");
    for (name, ops) in MESA_FORMS {
        let dir = format!("{root}/tools/mali/testdata/deqp_ffwd_pow_{name}");
        for ext in ["vert", "frag"] {
            assert!(std::path::Path::new(&format!("{dir}.{ext}")).is_file(), "{name}.{ext} is missing");
        }
        let json = std::fs::read_to_string(format!("{dir}.expect.json")).expect("expect.json");
        let fs = json.split("\"fs.fragment\"").nth(1).unwrap_or_else(|| panic!("{name}: no fs.fragment region"));
        for op in *ops {
            assert!(fs.contains(op), "{name}: Mesa's fragment program has no {op}");
        }
    }
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_ffwd_pow_", LOWERED, &[]);
}

#[test]
fn ffwd_mediump_float() {
    mali_ref::assert_matches("deqp_ffwd_pow_ffwd_mediump_float");
}

#[test]
fn pow_mediump_vec3() {
    mali_ref::assert_matches("deqp_ffwd_pow_pow_mediump_vec3");
}

#[test]
fn pow_mediump_vec4() {
    mali_ref::assert_matches("deqp_ffwd_pow_pow_mediump_vec4");
}
