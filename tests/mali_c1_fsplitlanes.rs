// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of tipmeasure-c1's contracts F-TAN and F-CF11 (plan
//! #494, item fix-c1-fsplitlanes): a vector `tan`, `cross` or `smoothstep`
//! of varyings read through the operator suite's swizzle (`in0 =
//! v_in0.yzwx`), whose lanes `vector_mates` took apart. `lane_tree`
//! refused a lane of such an operation other than `add`, `mul`, `fma`,
//! `min` or `max`: `tan`'s `frcp` of the `cos` kernels as Arithmetic
//! (F-TAN, 9 cases), `cross`'s `fneg` and `smoothstep`'s `frcp` as
//! ColourForm (F-CF11, 3 cases). `nir_fs/split_lanes.rs` builds the `frcp`
//! and `fneg` lanes alone, as Mesa does (each `cos` at fp32, the loads'
//! pairs narrowed by `V2F32_TO_V2F16`, one `FRCP.f16` per half, the colour
//! pairs `MKVEC.v2i16`), and keeps the refusal for any other operation.
//!
//! - byte-equal: `tan` lowp and mediump vec2 ([`vec2_tan_is_byte_equal`]);
//! - stopped at the next refusal ([`NEXT`]): the selection's operand gate
//!   (`FsOperandForm`) for the `vec2` of the reciprocals second in a
//!   product (`tan` vec3 and vec4, `smoothstep` vec3) and for `cross`'s
//!   negated `vec2` an `ffma`'s addend; the mixed-precision gap for highp
//!   `tan` vec2.
//!
//! References: deqp_arithres_fsvec_tan_vec4 (mediump vec4),
//! deqp_highpfs_hp_tan_vec3 and deqp_arith_op_geometric_cross_fs_mediump
//! are committed; the nine `deqp_c1_fsplitlanes_*` are the host run's
//! programs (`$CONNECTED_DEPS_DIR/deqp-es2-programs-da11eb6b`) drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`, which drew the three
//! committed ones again byte for byte.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fsplitlanes
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `tan.lowp_vec2_fragment` and `tan.mediump_vec2_fragment`, `tan(v_in0.wy)`:
/// each lane's `sin` and `cos` at fp32, each narrowed alone (`FADD.f32
/// r2.h0, r4^, 0x0.neg`), `FRCP.f16 r2, r2^.h00` and `FRCP.f16 r3,
/// r3^.h00` of the `cos` halves, `MKVEC.v2i16 r2, r3^.h0, r2^.h0` of the
/// reciprocals, then `FMA.v2f16 r0, r0^, r2^, 0x0.neg`.
#[test]
fn vec2_tan_is_byte_equal() {
    mali_ref::assert_matches("deqp_c1_fsplitlanes_tan_lowp_vec2");
    mali_ref::assert_matches("deqp_c1_fsplitlanes_tan_mediump_vec2");
}

/// The operand gate's message (`MaliError::FsOperandForm`).
const OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";

/// The mixed-precision gap's message (`MaliError::MixedPrecision`).
const MIXED: &str = "mixes highp and mediump or lowp float values";

/// The cases whose split lanes now build and that stop at the next
/// refusal, with its message:
///
/// - `tan` lowp/mediump vec3 and vec4, highp vec3 and vec4, `smoothstep`
///   lowp/mediump vec3: the `vec2` of the per-lane `FRCP.f16`s second in
///   the product (`Mk` at `MulB`; deqp_c1_fsplitlanes_tan_lowp_vec3's
///   `MKVEC.v2i16 r1, r1^.h0, r3^.h0`, `FMA.v2f16 r1, r2^, r1^, 0x0.neg`);
/// - `cross` mediump: the negated `vec2` of two products as an `ffma`'s
///   addend (`MKVEC.v2i16 r4, r4^.h0, r5^.h0`, `FMA.v2f16 r0, r0^, r2^,
///   r4^.neg`; `Mk` at `NegSrc`, `Neg` at `FmaC`);
/// - `tan` highp vec2: the mixed-precision gap.
const NEXT: &[(&str, &str)] = &[
    ("deqp_c1_fsplitlanes_tan_lowp_vec3", OPERAND),
    ("deqp_c1_fsplitlanes_tan_mediump_vec3", OPERAND),
    ("deqp_c1_fsplitlanes_tan_lowp_vec4", OPERAND),
    ("deqp_arithres_fsvec_tan_vec4", OPERAND),
    ("deqp_highpfs_hp_tan_vec3", OPERAND),
    ("deqp_c1_fsplitlanes_tan_highp_vec4", OPERAND),
    ("deqp_c1_fsplitlanes_tan_highp_vec2", MIXED),
    ("deqp_c1_fsplitlanes_smoothstep_lowp_vec3", OPERAND),
    ("deqp_c1_fsplitlanes_smoothstep_mediump_vec3", OPERAND),
    ("deqp_arith_op_geometric_cross_fs_mediump", OPERAND),
];

/// Each of [`NEXT`] is refused with its message; one that compiles
/// byte-equal is progress, printed. Any other refusal (the old Arithmetic
/// or ColourForm of `lane_tree` among them), or a compile that differs,
/// fails.
#[test]
fn the_rest_stop_at_the_next_refusal() {
    let mut bad = Vec::new();
    for (name, next) in NEXT {
        match mali_ref::outcome(name) {
            Err(e) if e.contains(next) => {}
            Ok(d) if d.is_empty() => println!("{name}: compiles byte-equal now; pin it with assert_matches"),
            Ok(d) => bad.push(format!("{name}: compiles, differs: {}", d.join("; "))),
            Err(e) => bad.push(format!("{name}: refused otherwise: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every `deqp_c1_fsplitlanes_*` reference compiles byte-equal or is
/// refused as a gap, never a defect.
#[test]
fn references_compile_or_are_gaps() {
    mali_ref::assert_contract(
        "deqp_c1_fsplitlanes_",
        &["deqp_c1_fsplitlanes_tan_lowp_vec2", "deqp_c1_fsplitlanes_tan_mediump_vec2"],
        &[],
    );
}
