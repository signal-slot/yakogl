// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vs_reduce_zeros2_*` (plan #494
//! item fix-vs-reduce-zeros, cause U7 of design-uniform-api): a vertex
//! `ivecN == ivecN(..)` of an int uniform's words against a constant with
//! two or more zero lanes. `lower_reduction` makes `ball_iequalN` the chain
//! `iand(iand(ieq(w), ieq(z)), ieq(y))..`; nir_opt_algebraic.py:1381 turns
//! an `iand` of two `ieq(_, 0)` into `ieq(umax(a, b), 0)`, which only the
//! zero lanes opening the chain (the last lanes) meet. `vs_reduce`
//! (src/shaderc/online/mali/nir/reduce.rs) builds that `umax` run and puts
//! every other zero lane in the chain as its own `ieq(x, 0)`. Before, a
//! compare with two zero lanes and a non-zero one was refused as
//! Arithmetic.
//!
//! Each vertex shader is dEQP's (its `.license` names the case) or our
//! reduction of it; each fragment shader is ours and only writes the
//! varying (dEQP's reads the same uniforms and is refused elsewhere).
//! Drawn with `tools/mali/deqp_ref.sh --instrument shim`:
//!
//! - `nested`: dEQP's vertex shader of
//!   uniform_api.*.multiple_nested_structs_arrays.both, `ivec4(0, 0, 2,
//!   -2)` among its other compares: no zero run, two `ieq(x, 0)`;
//! - `3z`: `ivec4(0, 5, 0, 0)`: `umax(w, z) == 0`, then y's and x's;
//! - `run3`: `ivec4(5, 0, 0, 0)`: `umax(umax(w, z), y) == 0`, then x's;
//! - `split`: `ivec4(0, 0, 7, 0)`: a lone zero w, then z, y and x;
//! - `ivec3`: `.xyz == ivec3(1, 0, 0)`: `umax(z, y) == 0`, then x's.
//!
//! The draws set the struct members' values (`--uniform-values`), so the
//! FAU words are compared against them ([`mali_ref::differences_members`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_reduce_zeros
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn nested() {
    assert_matches_members("deqp_vs_reduce_zeros2_nested");
}

#[test]
fn three_zeros() {
    assert_matches_members("deqp_vs_reduce_zeros2_3z");
}

#[test]
fn run3() {
    assert_matches_members("deqp_vs_reduce_zeros2_run3");
}

#[test]
fn split() {
    assert_matches_members("deqp_vs_reduce_zeros2_split");
}

#[test]
fn ivec3() {
    assert_matches_members("deqp_vs_reduce_zeros2_ivec3");
}
