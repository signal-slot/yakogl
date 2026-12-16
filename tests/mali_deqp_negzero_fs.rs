// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment `NegZeroShared` cases of dEQP-GLES2
//! (`shaders.random.all_features.fragment.5` and `.85`; plan #494 item
//! negzero-fs) against Mesa 26.2.1 references drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! The -0.0 rules of `glsl.rs` (`Tree::plus_zero`) refused `.85` where
//! Mesa's copy propagation leaves no -0.0 at the compare: `atan(tan(
//! gl_FragColor)).t` under two `if`s reads the one store before them, a
//! uniform's lanes, but `Tree::reaching_stores` knew no load outside
//! `main`'s own block, so the load was every store of the local, the
//! constant lanes the outer `else` stores later among them, and the
//! compare's operand a value that may fold to -0.0. A load under `if`s now
//! reads the stores before it in its own block and before each `if` around
//! it. Shapes: `deqp_negzero_fs_if_load_lane` and `_if_load_splat` (`c.x <
//! -z` under an `if` whose `else` stores `z = 0.0`).
//!
//! `.5` met the fragment arithmetic text first at the tip already; its
//! reference is the constres one (plan #387), the same pair.
//!
//! Each case in [`PAST`] either compiles byte-equal to its reference or
//! meets a gap that is not the -0.0 one; the shapes are byte-equal.
//! `contract` checks every `deqp_negzero_fs_*` reference
//! (`mali_ref::assert_contract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_negzero_fs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The text of `MaliError::NegZeroShared`: no case meets it any more.
const NEG_ZERO_SHARED: &str = "a -0.0 that a comparison reads through a variable";

/// The cases the -0.0 rules no longer stop and another gap may still stop.
/// Which gap it is belongs to the item that lifts it, not to this test: a
/// fold or a lowering elsewhere moves a case from one gap to the next.
const PAST: &[&str] = &["deqp_constres_nzb_allfeat_fragment_5", "deqp_negzero_fs_allfeat_fragment_85"];

/// The references the -0.0 rules make byte-equal, without the
/// `deqp_negzero_fs_` prefix.
const LOWERED: &[&str] = &["if_load_lane", "if_load_splat"];

/// The case is byte-equal to its reference, or refused by a gap that is not
/// the -0.0 one.
fn case(name: &str) {
    assert!(PAST.contains(&name), "{name}: a case of PAST");
    match mali_ref::outcome(name) {
        Ok(d) => assert!(d.is_empty(), "{name}: compiles, but differs from its reference:\n{}", d.join("\n")),
        Err(e) => {
            assert!(!e.contains(NEG_ZERO_SHARED), "{name}: refused by the -0.0 rules again: {e}");
            assert!(mali_ref::is_gap(&e), "{name}: refused by something other than a gap: {e}");
        }
    }
}

/// `random.all_features.fragment.5`.
#[test]
fn allfeat_fragment_5() {
    case("deqp_constres_nzb_allfeat_fragment_5");
}

/// `random.all_features.fragment.85`: a compare under two `if`s of a
/// colour stored before them.
#[test]
fn allfeat_fragment_85() {
    case("deqp_negzero_fs_allfeat_fragment_85");
}

/// `vec4(c.x < -z, c.yzw)` under an `if` whose `else` stores `z = 0.0`:
/// the load reads `z = d`, and the compare is Mesa's `FCMP` of the varying.
#[test]
fn if_load_lane() {
    mali_ref::assert_matches("deqp_negzero_fs_if_load_lane");
}

/// The same compare as all four lanes of the colour.
#[test]
fn if_load_splat() {
    mali_ref::assert_matches("deqp_negzero_fs_if_load_splat");
}

/// The contract of every `deqp_negzero_fs_*` reference; each pair also has
/// its `.license`.
#[test]
fn contract() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    for name in PAST.iter().map(|n| n.to_string()).chain(LOWERED.iter().map(|n| format!("deqp_negzero_fs_{n}"))) {
        for ext in ["vert", "frag"] {
            assert!(dir.join(format!("{name}.{ext}.license")).is_file(), "{name}: no .{ext}.license");
        }
    }
    mali_ref::assert_contract("deqp_negzero_fs_", LOWERED, &[]);
}
