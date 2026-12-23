// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `random.all_features.fragment.20`, which compiled to words
//! other than Mesa's (snir_deqp.py's `differ`). Its fragment shader has
//!
//! ```glsl
//! if (log(e * float(j)) * -0.0 + 0.001 >= exp(vec3(k, j, c)).g + (i - float(h)))
//! ```
//!
//! GLSL makes the statements of that condition in the order of the
//! expression (ast_function.cpp `generate_call`, then
//! `emit_inline_vector_constructor`): `log_retval = log(e * j)`, then the
//! `vec_ctor` stores of `vec3(k, j, c)`, then `exp_retval`. The front end's
//! IR has them in that order too, but the translation built the
//! constructor's stores at their own statements and the `log` call's
//! `_retval` statement only when it walked the condition, after them
//! (from_ir/cf.rs `Tx::cond_retval` put it ahead of the condition's
//! operands only). So `j` was loaded first for `vec_ctor`, after `k`, not
//! for the `log`, whose `* -0.0` nir_opt_algebraic later removes. The two
//! loads that are left are converted to 16 bits as one vector in the order
//! of their loads, and `exp`'s `fmul` reads it swizzled: the words had
//! `V2F32_TO_V2F16 r4, r11, r10` where Mesa has `r10, r11` (and `.h10` on
//! the `FMA.v2f16`). Now the `_retval` statement also goes ahead of the
//! condition's statements that the IR made after the call
//! (`Tx::cond_stmts_after`).
//!
//! The fixture is `tests/fixtures/mali_snir_frag20/fragment20.{vert,frag,
//! expect.json}`: the pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_frag20/fragment20 --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_frag20
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_frag20/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_frag20");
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

/// `dEQP-GLES2.functional.shaders.random.all_features.fragment.20`: the
/// shader NIR path takes it, and through the back end's entry points it is
/// Mesa's words in every region; the two varying lanes `exp` and `log`
/// read are converted in the order of Mesa's loads (`j`, then `k`).
#[test]
fn fragment_20_loads_the_varyings_in_the_order_of_the_condition() {
    let r = load("fragment20");
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}
