// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 `uniform_api.random` fragment programs of tipmeasure-c1's
//! contract F-CF8 (plan #494, item fix-c1-fcf8b): dEQP's uniform check
//! colour `vec4(result, result, result, 1.0)` of `result *= compare_T(u,
//! K)` over struct, array and plain uniforms, which the fragment lane
//! tree's last arm refused (ColourForm) because the product of its masks
//! was not built on the boolean route (`nir_fs/fs_bool.rs`
//! `Fs::mix_product`, `nir_fs/vector16.rs` `bool_colour`).
//!
//! Lowered, byte-equal ([`random50`]): `uniform_api.random.50`, a `bvec4`
//! and a `bool` against false (De Morgan's `inot(ior(..))` of the five
//! words, `LSHIFT_OR.i32 r1, 0x0, 0x0.b00, r1^.not`), then a `mat4`, an
//! `ivec4` and a `vec4` against zeros. The masks above the word's `inot`
//! pair among themselves (`LSHIFT_AND.v2i16` of the `vec4` and `ivec4`
//! masks, then of the `mat4` one) and their product is the first source of
//! one last `LSHIFT_AND.v2i16` with the booleans' mask.
//!
//! Left refused ([`gaps`]): `random.8`, `.13`, `.29` and `.81`, products
//! of 13 to 30 factors (past `MAX_MIX_LEAVES`, bool words beside float and
//! int masks, texture look-ups) whose arrangements no measure pins. Each
//! is checked to refuse as a gap or to compile; one that compiles prints
//! its verdict against its reference.
//!
//! The `deqp_c1_fcf8_*` references are the dEQP programs of the host run
//! (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`), drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (`--uniform-values`, the
//! struct members set) twice with the same bytes. `random50` is the same
//! program as `deqp_fcf2c_random_50`, whose expect.json equals it but for
//! the trace's name.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fcf8
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The gap that refuses the cases left (`MaliError::ColourForm`'s message).
const COLOUR_FORM: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

/// The differences of reference `name`'s pair, its struct members set as
/// gl_ref.py sets them (every `deqp_c1_fcf8_*` reference was drawn so), or
/// the refusal.
fn outcome(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members(&r, &pair, true))
}

/// `uniform_api.random.50`: `bvec4 == false`, `bool == false`, then `mat4`,
/// `ivec4` and `vec4` against zeros.
#[test]
fn random50() {
    match outcome("deqp_c1_fcf8_random50") {
        Ok(d) => assert!(d.is_empty(), "deqp_c1_fcf8_random50: differs from its reference:\n{}", d.join("\n")),
        Err(e) => panic!("deqp_c1_fcf8_random50: the pair is refused: {e}"),
    }
}

/// The CF8 programs left: each is refused as a gap or compiles.
#[test]
fn gaps() {
    for name in ["deqp_c1_fcf8_random8", "deqp_c1_fcf8_random13", "deqp_c1_fcf8_random29", "deqp_c1_fcf8_random81"] {
        match outcome(name) {
            Ok(d) if d.is_empty() => println!("{name}: compiles byte-equal now (was refused: {COLOUR_FORM})"),
            Ok(d) => println!("{name}: compiles now (was refused: {COLOUR_FORM}), not byte-equal: {}", d[0]),
            Err(e) => {
                assert!(mali_ref::is_gap(&e), "{name}: refused with no gap's message: {e}");
                if !e.contains(COLOUR_FORM) {
                    println!("{name}: refused at another gap than {COLOUR_FORM:?}: {e}");
                }
            }
        }
    }
}

/// Every reference of the family parses, and its fragment program is
/// there.
#[test]
fn references_parse() {
    for name in [
        "deqp_c1_fcf8_random8",
        "deqp_c1_fcf8_random13",
        "deqp_c1_fcf8_random29",
        "deqp_c1_fcf8_random50",
        "deqp_c1_fcf8_random81",
    ] {
        let r = mali_ref::Reference::load(name);
        assert!(r.json.contains("\"fs.fragment\""), "{name}: no fs.fragment region");
    }
}
