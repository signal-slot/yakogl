// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex chains of compares of `dEQP-GLES2.functional.uniform_api.
//! random.{2,6,8,21,24,25,41,83,94}` (plan #494 item sf-vs-boolchain,
//! design-smallfam's contract C-f3): `v_vtxOut *= compare_T(..)` of more
//! than three factors, a vector's `==` among them, which nir/chain_step.rs
//! `vs_chain_step` refused as `IntValue` ("an integer or boolean value").
//! The mixed worklist model (`vs_model_mixed`, plan #494
//! fix-vs-chain-member16) takes every one of those chains now; what was
//! left of `random.2` was the place of one `inot`: the `inot` of a
//! `bvec2 == bvec2(false)`'s own `ior` beside the next statement's
//! `ivec3 == ivec3(0)` stands before that `ieq`, as Mesa's two
//! `nir_opt_move` runs leave it (nir/bool_chain.rs
//! `vs_reduction_inot_first`).
//!
//! `random.79`'s vertex shader is `tests/mali_deqp_intval_i1.rs`'s
//! (`deqp_ivtex_rand79`, the same text): past the node table it still stops
//! at an integer or boolean value, which that test pins.
//!
//! The pairs `tools/mali/testdata/deqp_vsboolchain_rnd<n>` are verbatim
//! from the dEQP-GLES2 programs of VK-GL-CTS 93bca018
//! (`tools/cts/deqp-es2-programs.sh`); `rnd2`'s reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`, its struct members set).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsboolchain
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The nine cases, by their number.
const CASES: &[u32] = &[2, 6, 8, 21, 24, 25, 41, 83, 94];

/// The refusal this item's cases had in the vertex chain (`IntValue`).
const INT_VALUE: &str = "an integer or boolean value";

fn pair(n: u32) -> (String, String) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata/deqp_vsboolchain_rnd");
    let read = |ext: &str| {
        let p = format!("{dir}{n}.{ext}");
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
    };
    (read("vert"), read("frag"))
}

/// `uniform_api.random.2`: bool, `bvecN` and `ivecN` compares, float
/// compares and a struct's `mat3` member, twelve factors, the last two
/// `compare_bvec2` then `compare_ivec3`: byte-equal to Mesa's, every
/// region (`LSHIFT_OR.i32 r3, 0x0, 0x0.b00, r3^.not`, then
/// `ICMP_OR.u32.eq.m1`, then their `LSHIFT_AND.i32`).
#[test]
fn rnd2() {
    let r = mali_ref::Reference::load("deqp_vsboolchain_rnd2");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("rnd2 is refused: {e}"));
    /* drawn with its struct members set (`--uniform-values`) */
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "rnd2 differs from its reference:\n{}", d.join("\n"));
}

/// No vertex shader of the nine is refused as `IntValue`: each compiles, or
/// is refused at a gap of another kind, which is printed with the case (a
/// vertex node table's limit and the fragment stage's refusals are other
/// items' work). Never a back-end defect or a panic.
#[test]
fn no_vertex_chain_is_refused() {
    let mut broken = Vec::new();
    for &n in CASES {
        let (vs, fs) = pair(n);
        let r = mali_ref::route(&vs, &fs);
        match &r.vs {
            Ok(()) => {}
            Err((_, log)) if log.contains(INT_VALUE) => broken.push(format!("random.{n}: vertex: {log}")),
            Err((_, log)) if !log.contains(mali_ref::GAP_SUFFIX) => {
                broken.push(format!("random.{n}: vertex, no gap's message: {log}"))
            }
            Err((_, log)) => println!("random.{n}: vertex refused at another gap: {log}"),
        }
        match &r.fs {
            Ok(()) => {}
            Err((_, log)) if !log.contains(mali_ref::GAP_SUFFIX) => {
                broken.push(format!("random.{n}: fragment, no gap's message: {log}"))
            }
            Err((_, log)) => println!("random.{n}: fragment refused: {log}"),
        }
        if let (Ok(()), Ok(()), Err(e)) = (&r.vs, &r.fs, &r.program) {
            println!("random.{n}: refused at {}: {}", e.step.name(), e.log);
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
