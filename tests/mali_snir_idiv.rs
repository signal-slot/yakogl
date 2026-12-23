// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! integer division: the dEQP-GLES2 `shaders.operator.binary_operator.div`,
//! `div_assign_effect` and `div_assign_result` programs, an `int` or
//! `ivecN` divided by an `int` or `ivecN` that is no constant, in either
//! stage (issue #31799: 144 programs stopped at the guard
//! "nir_lower_idiv: an integer division").
//!
//! `bifrost_postprocess_nir` runs `nir_lower_idiv` with
//! `allow_fp16 = true` (bifrost_nir.c:1078-1081): the port
//! (src/shaderc/online/nir/lower_idiv.rs) builds `emit_idiv`'s sign and
//! `emit_udiv`'s reciprocal estimate with its two refinement steps. Its
//! two `umul_high`s are split into 16-bit halves by `nir_lower_alu`
//! (`lower_mul_high`, bifrost_nir.c:1084; src/shaderc/online/nir/
//! lower_alu.rs), and `nir_opt_algebraic`'s `only_lower_16_bits_used`
//! rules then ask `nir_def_bits_used` (src/shaderc/online/nir/
//! range_analysis.rs), which the search refused by name before.
//!
//! Each program is the path's own (`product::compile_program` refuses
//! nothing of it) and Mesa 26.2.1's in words, FAU words and facts: the
//! path's program and the product's are each byte-equal to the reference
//! (`mali_ref::differences`; these programs have no loop, so no loop cap).
//!
//! The fixtures are `tests/fixtures/mali_snir_idiv/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_idiv/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_idiv
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Fixture `name` of `tests/fixtures/mali_snir_idiv/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_idiv");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// Fixture `name` is the shader NIR path's, and both its program and the
/// product's are Mesa's words.
fn assert_taken_and_mesa(name: &str) {
    let r = load(name);
    {
        let _one = serial();
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    }
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair is refused on the path: {e:?}"));
    let d = mali_ref::differences(&r, &plain);
    assert!(d.is_empty(), "{name}: the path's program differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: the product's program differs from its reference:\n{}", d.join("\n"));
}

/// One test of each operand shape, the division in the vertex shader
/// (`_vs`) and in the fragment shader (`_fs`).
macro_rules! programs {
    ($($test:ident: $name:literal;)*) => {
        $(
            #[test]
            fn $test() {
                assert_taken_and_mesa(concat!($name, "_vs"));
                assert_taken_and_mesa(concat!($name, "_fs"));
            }
        )*
    };
}

programs! {
    /* int / int */
    div_highp_int: "div_highp_int";
    /* ivec2 / ivec2 */
    div_mediump_ivec2: "div_mediump_ivec2";
    /* ivec3 / int: the divisor's one component for each lane */
    div_lowp_ivec3_int: "div_lowp_ivec3_int";
    /* int / ivec4: the dividend's one component for each lane */
    div_highp_int_ivec4: "div_highp_int_ivec4";
    /* ivec4 /= ivec4, the result written back */
    div_assign_effect_mediump_ivec4: "div_assign_effect_mediump_ivec4";
}
