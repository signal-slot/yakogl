// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_bs_contract_a_*` (plan #494 item
//! fix-bs-contract-a, "contract A" of sites-basic-shader): a vertex
//! `all(equal(a, b))` of 32-bit float lanes that no constant decides,
//! `ball_fequalN` of a vector against constants of different values or of
//! two computed vectors. `vs_feq_chain`
//! (src/shaderc/online/mali/nir/bs_reduce.rs) builds Mesa's
//! `lower_reduction` chain, one `feq` per lane, last lane first, joined by
//! `iand`. Before, glCompileShader refused each of these vertex shaders as
//! Arithmetic at `vs_reduce` (nir/reduce.rs): `.33` in the `ball_fequal2`
//! arm (its constant is not 0.0 in both lanes), `.54` at the last arm.
//!
//! The references, drawn with `tools/mali/deqp_ref.sh --instrument shim`:
//!
//! - `basic_shader33`, `basic_shader54`: the dEQP-GLES2 program verbatim
//!   (its `.license` names the case). Its fragment shader reads none of
//!   the compare's varyings, so the link drops the compare and Mesa's
//!   programs have none: the reference checks the whole route, the vertex
//!   shader's own compile (where the refusal was) included;
//! - `live33`, `live54`: the same vertex shader beside a fragment shader
//!   that writes the varying, so the compare chain is in Mesa's varying
//!   program (`s == vec2(-3.0, -0.5)`: two `FCMP` against their FAU
//!   constants; `p == o` of two attributes: `FCMP_OR` / `FCMP_AND` of w
//!   and z, then y and x with `LSHIFT_AND.i32`). `live33` reads only
//!   `d.x`: `d`'s other lanes are the same constant on both sides of the
//!   `if`, and such a lane is a store in Mesa's vertex shader but a
//!   fragment FAU constant in ours (the link's constant-varying pass, a
//!   cause of its own, not this reduction).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_bs_contract_a
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn basic_shader33() {
    mali_ref::assert_matches("deqp_bs_contract_a_basic_shader33");
}

#[test]
fn basic_shader54() {
    mali_ref::assert_matches("deqp_bs_contract_a_basic_shader54");
}

#[test]
fn live33() {
    mali_ref::assert_matches("deqp_bs_contract_a_live33");
}

#[test]
fn live54() {
    mali_ref::assert_matches("deqp_bs_contract_a_live54");
}
