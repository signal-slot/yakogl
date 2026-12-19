// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali online compiler's `if` under a 32-bit mask in a mediump
//! fragment shader, against Mesa 26.2.1's words (plan #543, item
//! controlflow; issue #11251): dEQP-GLES2 shapes whose first refusal was
//! `MaliError::ControlFlow` at `nir_fs/walk_if.rs` `walk_if16`, "the
//! condition is no mask the walk knows" and "a lane the select has no arm
//! for".
//!
//! What the lowering takes (`src/shaderc/online/mali/nir_fs`):
//!
//! - an fp32 compare of varying lanes as loaded, constants and an int
//!   uniform's float, and the `ior` / `iand` chain of a `vec != vec` /
//!   `vec == vec` of them, as the condition: a 32-bit mask as an integer
//!   compare's (`fs_int.rs` `Fs::mask32`), the colour joined at 32 bits;
//! - `bcsel(a, 1.0, -0.0)` at that join as `b2f(a)`, which gives +0.0
//!   (`walk_if.rs` `bcsel32`);
//! - a lane of a reduction the constants decide beside run-time lanes
//!   (`ior(a, true)`, `iand(a, true)`, ...; `fs_bool.rs` `Fs::mask_op`);
//! - an integer local's 32-bit uniform words on the two sides, a 32-bit
//!   `bcsel` (`walk_if.rs` `walk_if16`).
//!
//! The fixtures are `tests/fixtures/mali_controlflow2/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` (VK-GL-CTS 93bca01; the case is named
//! in its `.license`), each `expect.json` drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tests/fixtures/mali_controlflow2/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_controlflow2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_controlflow2/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_controlflow2");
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

/// What fixture `name` gives: its differences from Mesa's words when it
/// compiles (none when byte-equal), or its refusal.
fn outcome(name: &str) -> mali_ref::Outcome {
    let r = load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences(&r, &pair))
}

/// Fixture `name` compiles byte-equal to Mesa's words in every region.
fn assert_matches(name: &str) {
    match outcome(name) {
        Ok(d) => assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n")),
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// Fixture `name` is byte-equal to Mesa's words, or refused as a gap: never
/// compiled to other words, never a back-end defect.
fn assert_equal_or_gap(name: &str) {
    match outcome(name) {
        Ok(d) => assert!(d.is_empty(), "{name}: compiles with other words than Mesa's:\n{}", d.join("\n")),
        Err(e) => assert!(mali_ref::is_gap(&e), "{name}: refused with no gap's message: {e}"),
    }
}

/// `dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.43`: `if (a
/// != float(1.0)) gl_FragColor = ..` of a varying float, one
/// `FCMP_OR.f32.ne.m1` of the lane as loaded.
#[test]
fn float_ne_const() {
    assert_matches("float_ne_const");
}

/// `dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.36`: a
/// `vec4 != vec4` of a varying against constants and `float(int uniform)`,
/// four `FCMP_OR.f32.ne.m1`, each the `ior` of the one before.
#[test]
fn vec_ne_uniform() {
    assert_matches("vec_ne_uniform");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.fragment.20`: a
/// `vec4 != vec4` of constants against a varying, the colour's sides a
/// varying's lanes and constants.
#[test]
fn vec_ne_const() {
    assert_matches("vec_ne_const");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.combined.20`: the
/// fragment shader of [`vec_ne_const`] with a vertex shader that writes the
/// selected varying as constants, so a lane's sides are 1.0 and the
/// shader's -0.0: Mesa's `b2f`, `MUX.v2i16 r0, 0x0, 0x3C000000.h11`. The
/// fragment program is byte-equal. The vertex shader's varying program,
/// which compiled before as well, has two independent instructions in the
/// other order (`FMA.f32 r2` before `FADD.f32 r1` in Mesa's), not control
/// flow: no other region may differ.
#[test]
fn vec_ne_link_const() {
    match outcome("vec_ne_link_const") {
        Ok(d) => {
            let other: Vec<&String> = d.iter().filter(|x| !x.starts_with("vs.varying")).collect();
            assert!(other.is_empty(), "vec_ne_link_const: differs outside vs.varying:\n{other:#?}");
        }
        Err(e) => panic!("vec_ne_link_const: the pair is refused: {e}"),
    }
}

/// Shapes beside the ones taken that Mesa compiles to words the walk does
/// not build: each stays a gap until it is byte-equal.
///
/// - `widened_sum_cond` (`random.conditionals.combined.24`): the compare
///   reads an fp16 sum widened to fp32 (`float(l) <= c + 0.001`), and the
///   program differs past the `if` (the lanes' pairing, a link constant's
///   product by 0.0).
/// - `dropped_varying_lane` (`random.comparison_ops.fragment.27`): an
///   `ivec4 != ivec4` a constant lane decides, whose other lanes read
///   varyings: the fold takes their compares away, but the link kept the
///   lanes and Mesa's load stays `.v3`.
#[test]
fn shapes_not_taken_stay_gaps() {
    for name in ["widened_sum_cond", "dropped_varying_lane"] {
        assert_equal_or_gap(name);
    }
}

/// Shapes whose `if` the lowering takes and whose shader another refusal
/// class holds next (an operand form, a colour lane, arithmetic): byte-equal
/// once that class is lowered, a gap until then.
///
/// - `const_lane_eq` (`fragment_ops.interaction.basic_shader.4`): an
///   `ivec4 ==` with a lane of two constants, `iand(true, a)` is `a`.
/// - `const_lane_ne_true` (`random.conditionals.fragment.86`): an `ivec4
///   !=` a constant lane makes true, its `if` taken in place.
/// - `struct_select` and `struct_nested_select`
///   (`struct.local.conditional_assignment_fragment`,
///   `.nested_conditional_assignment_fragment`): a struct's int members
///   assigned under a float compare.
#[test]
fn shapes_waiting_for_another_class() {
    for name in ["const_lane_eq", "const_lane_ne_true", "struct_select", "struct_nested_select"] {
        assert_equal_or_gap(name);
    }
}
