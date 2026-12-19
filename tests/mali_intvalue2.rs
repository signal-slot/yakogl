// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_intvalue2_*` (plan #543, item
//! intvalue: the `MaliError::IntValue` class, "an integer or boolean value
//! is not lowered yet"). `tests/mali_ref` does the compare.
//!
//! The host measure of the T6's non-Pass dEQP-GLES2 cases
//! (`tools/mali/deqp-host-measure.sh --cases`, the cases
//! `tools/cts/slices.py state --board t6 --set gles2 --cases Fail,NotSupported`
//! names) finds three fragment cases whose first refusal is this text, in two
//! shapes:
//!
//! - `fragment_ops.interaction.basic_shader.91`: `vec4(c, o, c, n) ==
//!   vec4(m, l, a, k)`, a lane of which compares a mediump varying with the
//!   float of a `uniform mediump int` (nir_fs/instr_float.rs refused the
//!   varying's 32-bit lane). lower_precision lowers a whole expression or
//!   none of it, and no integer conversion, so Mesa's compare is fp32 in
//!   every lane (`int_float_varying`); the constant lanes fold out of the
//!   reduction (`iand(a, ~0)` is `a`, fs_bool.rs `mask_op`). Its own
//!   reference, `deqp_fsint3_basic91`, now stops at the `if` (control flow,
//!   not this class).
//! - `shaders.random.conditionals.{fragment,combined}.44`: `vec2(j, i) != h`,
//!   an `ior` of a 16-bit mask (`i`, an fp16 uniform, against `h.y`) and a
//!   compare of two varying lanes. Mesa vectorises the two compares into one
//!   `FCMP_OR.v2f16.ne` (the late fp32 rule does not reach a vector) and
//!   keeps the varying slot's `v4` load; neither is lowered here, so
//!   [`rsg_cond44`] stays refused with this text.
//!
//! The references were drawn with `tools/mali/deqp_ref.sh` (Mesa's G610
//! drm-shim, `--uniform-values`). The four hand-written pairs follow the
//! random generator's form of basic_shader.91; the `rsg_*` pairs are the
//! cases' programs verbatim. `rsg_cmp27`
//! (`shaders.random.comparison_ops.fragment.27`) is why the fold of a constant
//! that drops the other operand (`ior(a, ~0)`, `iand(a, 0)`) is not made
//! where that operand reads a varying: Mesa's link packs the lanes the
//! dropped compares read before the fold, and its `LD_VAR` keeps them (`v3`
//! where we would load one lane).
//!
//! The constant fold also makes `shaders.random.comparison_ops.fragment.32`
//! byte-equal ([`rsg_cmp32`]; it compiled before with other words).
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_intvalue2_*` reference on disk (`mali_ref::assert_contract`): each
//! of [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and
//! every other one compiles or is refused as a gap, never a back-end defect
//! or a panic. The step that lifts one moves it to [`LOWERED`] or
//! [`DIFFERS`] and drops its `#[ignore]`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_intvalue2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references this lowering made byte-equal, without the
/// `deqp_intvalue2_` prefix.
const LOWERED: &[&str] = &["ball2_int_float", "ball4_consts", "eq_int_float", "rsg_cmp32", "sel_int_float"];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// Every reference of the prefix, the refused ones too.
const ALL: &[&str] =
    &["ball2_int_float", "ball4_consts", "eq_int_float", "rsg_cmp27", "rsg_cmp32", "rsg_cond44", "sel_int_float"];

/// `bool r = c == float(a)` into `vec4(r, r, r, 1.0)`: the varying's fp32
/// lane against the int's float, `S32_TO_F32` and `FCMP_OR.f32.eq.m1`, the
/// colour's `MUX.v2i16`.
#[test]
fn eq_int_float() {
    mali_ref::assert_matches("deqp_intvalue2_eq_int_float");
}

/// `(c == float(a)) ? 1.0 : 0.0`: the same program as [`eq_int_float`]
/// (`bcsel(b, 1.0, 0.0)` is `b2f(b)`).
#[test]
fn sel_int_float() {
    mali_ref::assert_matches("deqp_intvalue2_sel_int_float");
}

/// `vec2(c, b) == vec2(float(a), 0.5)`: both lanes fp32, `b == 0.5` too
/// (one expression, one precision), the `ball`'s `iand` fused into
/// `FCMP_AND.f32.eq.m1`.
#[test]
fn ball2_int_float() {
    mali_ref::assert_matches("deqp_intvalue2_ball2_int_float");
}

/// `vec4(c, 1.0, c, 7.0) == vec4(b, 1.0, float(a), 7.0)`: the two constant
/// lanes are true and fold out of the `ball` (`iand(a, ~0)` is `a`).
#[test]
fn ball4_consts() {
    mali_ref::assert_matches("deqp_intvalue2_ball4_consts");
}

/// `shaders.random.comparison_ops.fragment.32`, which compiled before this
/// step with other words: `b == a` of two `ivec4`s, a lane of which is true
/// by its constants, now folds out of the `ball` as Mesa's does.
#[test]
fn rsg_cmp32() {
    mali_ref::assert_matches("deqp_intvalue2_rsg_cmp32");
}

/// `shaders.random.conditionals.fragment.44` (and `.combined.44`, the same
/// fragment shader): refused, see the header.
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn rsg_cond44() {
    mali_ref::assert_matches("deqp_intvalue2_rsg_cond44");
}

/// `shaders.random.comparison_ops.fragment.27`: refused, see the header.
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn rsg_cmp27() {
    mali_ref::assert_matches("deqp_intvalue2_rsg_cmp27");
}

/// Every reference of [`ALL`] parses: both shaders have a `main`, the trace
/// is the reference's own (`deqp_ref.sh` names it after the prefix), and the
/// two programs' regions are there.
#[test]
fn references_parse() {
    let mut bad = Vec::new();
    for name in ALL {
        let r = mali_ref::Reference::load(&format!("deqp_intvalue2_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_intvalue2_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_intvalue2_{name}.trace"));
        }
        for region in ["vs.position", "fs.fragment"] {
            if !r.json.contains(&format!("\"{region}\": {{")) {
                bad.push(format!("{name}: no {region}"));
            }
        }
    }
    for name in LOWERED.iter().chain(DIFFERS) {
        if !ALL.contains(name) {
            bad.push(format!("{name}: not in ALL"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The contract of every `deqp_intvalue2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_intvalue2_", LOWERED, DIFFERS);
}
