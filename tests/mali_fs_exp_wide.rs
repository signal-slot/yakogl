// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `exp2` of a fragment lane that is not fp16 (U5o, plan #494 item
//! fix-fs-exp-wide): `random.exponential.fragment.{43,55,65,68,76}` were
//! refused at the `exp2` arm's "other" line
//! (`src/shaderc/online/mali/nir_fs/instr_builtin.rs`, `MaliError::
//! Arithmetic`) for an `I2f(..)` lane or an fp32 `Fmul(I2f | F2f32 | Fadd,
//! log2(e))` lane. `nir_fs/exp_wide.rs` now builds them as Mesa's NIR has
//! them: `ldexp(1.0, a)` of an int's float, the fp16 product and `exp2` of a
//! lane a mediump variable narrowed, and fp32 `exp2` narrowed alone of any
//! other 32-bit lane.
//!
//! The references are Mesa 26.2.1 on the G610 drm-shim (`tools/mali/
//! deqp_ref.sh --instrument shim`, `drm_shim_ref.sh run ... --uniform-values`),
//! the pairs verbatim from the dEQP-GLES2 programs: `deqp_exp_wide_rnd43`,
//! `_rnd55`, `_rnd65`, `_rnd68` (`.76` is `deqp_intval3_rsg_exp76_fs`), and
//! three shapes of their lanes alone without the constant lanes:
//! `deqp_exp_wide_int` (`exp(vec4(c))` of a stored `uniform int`, case 43's
//! form), `deqp_exp_wide_lanes` (`exp` of a stored vector of an int's float,
//! a widened fp16 sum and a varying, case 68's form) and
//! `deqp_exp_wide_ldexp` (`exp2(vec4(c))`, `LDEXP.f32`, case 76's lane).
//! Case 55's program is its lanes alone already.
//!
//! None compiles yet: past the arm each stops at the colour's pair graph
//! (`nir_fs/vectorise.rs`, `nir_fs/lane_tree.rs`), and cases 43, 65 and 68
//! also at the arm's constant line (`exp2` of a constant lane, item
//! fix-fs-constbuiltin). [`NEXT`] pins where each goes now; the byte-compares
//! are `#[ignore]`d, and `contract` checks that every `deqp_exp_wide_*`
//! reference compiles or is refused as a gap.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_exp_wide
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The `exp2` arm's refusal (`MaliError::Arithmetic`).
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";
/// A colour lane of no pair form (`MaliError::ColourForm`).
const COLOUR: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
/// An operand of no pair form (`MaliError::FsOperandForm`).
const OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";

/// Each reference and the refusal it reaches past the `exp2` arm's U5o
/// line. Cases 43, 65 and 68 keep the arm's refusal for their constant
/// lanes only (`exp2(0.0)` beside the int's float, `sqrt(exp2(-1.0))`,
/// `exp(-0.625)`): their other lanes are the forms of `int`, `ldexp` and
/// `lanes`, which pass.
const NEXT: &[(&str, &str)] = &[
    ("deqp_exp_wide_int", COLOUR),
    ("deqp_exp_wide_lanes", COLOUR),
    ("deqp_exp_wide_ldexp", COLOUR),
    ("deqp_exp_wide_rnd55", COLOUR),
    ("deqp_intval3_rsg_exp76_fs", OPERAND),
    ("deqp_exp_wide_rnd43", ARITH),
    ("deqp_exp_wide_rnd65", ARITH),
    ("deqp_exp_wide_rnd68", ARITH),
];

#[test]
fn each_reference_reaches_its_next_refusal() {
    let moved: Vec<String> = NEXT.iter().filter_map(|(name, text)| mali_ref::refusal_change(name, text)).collect();
    assert!(moved.is_empty(), "moved:\n{}", moved.join("\n"));
}

/// Mesa's form of each lowering, read from the references' disassembly: the
/// shapes this lowering builds the operands for.
const MESA_FORMS: &[(&str, &[&str])] = &[
    ("deqp_exp_wide_ldexp", &["LDEXP.f32", "FADD.f32"]),
    ("deqp_exp_wide_int", &["S32_TO_F32", "FMA.v2f16", "F16_TO_F32", "FEXP.f32", "V2F32_TO_V2F16"]),
    ("deqp_exp_wide_lanes", &["S32_TO_F32", "FMA.v2f16", "F16_TO_F32", "FEXP.f32", "V2F32_TO_V2F16"]),
    ("deqp_exp_wide_rnd55", &["S32_TO_F32", "FMA.f32", "FMA_RSCALE.f32", "FEXP.f32", "MKVEC.v2i16"]),
    ("deqp_exp_wide_rnd43", &["S32_TO_F32", "FMA.v2f16", "FEXP.f32", "V2F32_TO_V2F16"]),
    ("deqp_exp_wide_rnd65", &["S32_TO_F32", "FMA_RSCALE.f32", "FEXP.f32"]),
    ("deqp_exp_wide_rnd68", &["S32_TO_F32", "FMA.v2f16", "FEXP.f32", "V2F32_TO_V2F16"]),
];

#[test]
fn references_parse() {
    let root = env!("CARGO_MANIFEST_DIR");
    for (name, ops) in MESA_FORMS {
        let dir = format!("{root}/tools/mali/testdata/{name}");
        for ext in ["vert", "frag"] {
            assert!(std::path::Path::new(&format!("{dir}.{ext}")).is_file(), "{name}.{ext} is missing");
        }
        let json = std::fs::read_to_string(format!("{dir}.expect.json")).expect("expect.json");
        assert!(json.contains(&format!("\"{name}.trace\"")), "{name}: the trace is not its own");
        let fs = json.split("\"fs.fragment\"").nth(1).unwrap_or_else(|| panic!("{name}: no fs.fragment region"));
        for op in *ops {
            assert!(fs.contains(op), "{name}: Mesa's fragment program has no {op}");
        }
    }
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_exp_wide_", &[], &[]);
}

#[test]
#[ignore = "refused as a gap; checked by contract"]
fn ldexp() {
    mali_ref::assert_matches("deqp_exp_wide_ldexp");
}

#[test]
#[ignore = "refused as a gap; checked by contract"]
fn int() {
    mali_ref::assert_matches("deqp_exp_wide_int");
}

#[test]
#[ignore = "refused as a gap; checked by contract"]
fn lanes() {
    mali_ref::assert_matches("deqp_exp_wide_lanes");
}

#[test]
#[ignore = "refused as a gap; checked by contract"]
fn rnd43() {
    mali_ref::assert_matches("deqp_exp_wide_rnd43");
}

#[test]
#[ignore = "refused as a gap; checked by contract"]
fn rnd55() {
    mali_ref::assert_matches("deqp_exp_wide_rnd55");
}

#[test]
#[ignore = "refused as a gap; checked by contract"]
fn rnd65() {
    mali_ref::assert_matches("deqp_exp_wide_rnd65");
}

#[test]
#[ignore = "refused as a gap; checked by contract"]
fn rnd68() {
    mali_ref::assert_matches("deqp_exp_wide_rnd68");
}
