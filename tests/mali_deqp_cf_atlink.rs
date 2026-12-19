// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! reference `tools/mali/testdata/deqp_cfatlink_cond28` (plan #494 item
//! nc-cf-atlink, S3d NC-CF-ATLINK): dEQP-GLES2.functional.shaders.random.
//! conditionals.fragment.28, its pair from the host dEQP
//! (`tools/mali/deqp-host-measure.sh --cases`), the reference drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! The fragment shader's `if (bool(e == e))` of a mediump `vec3` varying
//! joins the colour at 32 bits (its else side stores `a.bgra.arbg`). The
//! walk refused that condition, the `all()` of three lane compares, so the
//! shader compiled only with its varyings as undefs and the link refused it
//! (`ControlFlowAtLink`) beside this vertex shader, which writes `e`. Mesa
//! pairs the `.x`/`.y` compares (`FCMP_OR.v2f16.eq.m1 r0, r0^.h10,
//! r0^.h10`), takes the lone `.z` back to fp32 (`FCMP_OR.f32.eq.m1`), and
//! joins them in a 32-bit `LSHIFT_AND.i32` chain of `S16_TO_S32`-widened
//! halves (walk_if.rs `lanes_cond32`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cf_atlink
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/* the whole program, both stages, Mesa's words */
#[test]
fn cond28_vec_eq_condition() {
    mali_ref::assert_matches("deqp_cfatlink_cond28");
}

/* the fragment shader compiles by itself: glCompileShader no longer needs
 * the record with undef varyings that the link refused */
#[test]
fn cond28_fragment_compiles_alone() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata/deqp_cfatlink_cond28");
    let vs = std::fs::read_to_string(format!("{dir}.vert")).expect("the vertex shader");
    let fs = std::fs::read_to_string(format!("{dir}.frag")).expect("the fragment shader");
    let r = mali_ref::route(&vs, &fs);
    assert!(r.fs.is_ok(), "{:?}", r.fs);
    assert!(r.program.is_ok(), "{:?}", r.program.err().map(|e| e.log));
}
