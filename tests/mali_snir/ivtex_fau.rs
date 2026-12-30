// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `deqp_ivtex_rand37` and `deqp_ivtex_rand72` (dEQP-GLES2
//! `functional.uniform_api.random.37` and `.72`, a
//! vertex shader with `texture2D` and `textureCube` look-ups through
//! samplers in structs and other struct-member uniforms;
//! tools/mali/testdata/deqp_ivtex_rand{37,72}.{vert,frag,expect.json},
//! Mesa 26.2.1's words) on the Mali's shader NIR path
//! (src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! The old walks refuse both pairs at the fragment colour (a
//! `gl_FragColor` lane other than the varying's own lane;
//! tests/mali_deqp_intval_i1.rs pins that refusal). The shader NIR path
//! compiles them to Mesa's words, facts and FAU words in every region.
//!
//! Both references were drawn with gl_ref.py's `--uniform-values` with
//! the struct members set (the default of `tools/mali/deqp_ref.sh`): the
//! reference's FAU table holds the plain `bool u_var2`'s true
//! (`ffffffff`) of `.37` and the member values of `u_var2.m2.*` of `.72`.
//! Neither is in `mali_ref::STRUCT_VALUES`, so `mali_ref::differences`
//! reads them against every uniform 0 and reports the uniform words of
//! `vs.position` (the first FAU difference) although the program is
//! Mesa's; `tools/mali/route.sh` (rule `either`) measures both `EQUAL`.
//! The pins compare with the members set
//! (`mali_ref::differences_members(.., true)`, as
//! tests/mali_deqp_pinned_refs.rs does), and
//! [`zero_reading_differs_in_uniform_words_only`] keeps the cause in view:
//! read against every uniform 0, only FAU words differ.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
use crate::mali_ref;

const NAMES: [&str; 2] = ["deqp_ivtex_rand37", "deqp_ivtex_rand72"];

/// The pair of `name` through the product's route (`mali_ref::compile_pair`:
/// the GL core's compile and link) and its differences from the reference,
/// read with the struct members set or against every uniform 0.
fn differences(name: &str, members_set: bool) -> Vec<String> {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    mali_ref::differences_members(&r, &pair, members_set)
}

fn assert_byte_equal(name: &str) {
    let d = differences(name, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `uniform_api.random.37`: `texture2D` and `textureCube` through a
/// struct's two samplers, a `bvec2[5]` and a `bool`.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 reads the cube look-ups of this vertex shader as six array layers (docs/notes/mali-cube-noseam.md), other words than Mesa's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn rand37_is_byte_equal() {
    assert_byte_equal("deqp_ivtex_rand37");
}

/// `uniform_api.random.72`: a nested struct's sampler, `ivec4`, `int`,
/// `bvec4` and `ivec3[3]` members, a `vec3[4]`, a `vec3` and a
/// `samplerCube`.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 reads the cube look-ups of this vertex shader as six array layers (docs/notes/mali-cube-noseam.md), other words than Mesa's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn rand72_is_byte_equal() {
    assert_byte_equal("deqp_ivtex_rand72");
}

/// Read against every uniform 0 (what `mali_ref::differences` does for a
/// reference with struct-member rows outside `STRUCT_VALUES`), each pair
/// differs, and only in FAU words: the reference is a members-set draw,
/// not a different program.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 reads the cube look-ups of both vertex shaders as six array layers (docs/notes/mali-cube-noseam.md), other words than Mesa's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn zero_reading_differs_in_uniform_words_only() {
    for name in NAMES {
        let d = differences(name, false);
        assert!(!d.is_empty(), "{name}: equal with every uniform 0; the reference is not a members-set draw");
        let other: Vec<&String> = d.iter().filter(|l| !l.contains(": FAU words ours")).collect();
        assert!(other.is_empty(), "{name}: differs in more than FAU words:\n{other:?}");
    }
}
