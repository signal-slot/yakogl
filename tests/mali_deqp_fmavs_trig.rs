// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fmavs2_trig_*` (plan #435, items
//! fmavs-trig-refs2 and fmavs-lower-trig): the vertex shaders of
//! `asin`, `acos`, `atan`, `atan(y, x)`, `refract` and
//! `random.trigonometric.vertex.*` whose first refusal was the vertex
//! walk's fused multiply-add catch-all (`MaliError::FusedMultiplyAdd`).
//! Every reference was drawn with `tools/mali/deqp_ref.sh` (Mesa 26.2.1's
//! G610 drm-shim, `--uniform-values`); `tests/mali_ref` does the compare.
//!
//! The lowering (nir.rs, the vertex walk, as the design read
//! fmavs-trig-design orders it):
//! * T1, `asin` and `acos` at fp32 at every precision, as Mesa's
//!   `build_asin`: the polynomial's and the Taylor term's `ffma`s
//!   (`is_asin_term`); the front end puts the sign first in its product
//!   and writes the Taylor term `ffma(x * 1/6, x, 1.0)` (builtin_call.rs).
//! * T2, highp `atan` and `atan(y, x)`: the polynomial, bias and
//!   `b2f(flip) * pi/2` `ffma`s (`is_atan_term`), the copysign of
//!   `nir_copysign` (nir_fs.rs `atan_sign`), atan2's `fneg` before its
//!   `fmin` (nir_fs.rs `atan2_fneg`), `fabs` of a value not negative
//!   dropped (`vs_not_negative`); `|y|` made just before its compare
//!   (builtin_call.rs).
//! * T3, highp `refract`: `eta * (eta * b)` of a run-time `eta`
//!   (`refract_eta_square`), every lane's `t * N` before the sums
//!   (`is_refract`).
//! * The built-in's last value stored to a mediump local is narrowed where
//!   the local takes it (`vs_stored_sum`, `vs_builtin_tail`).
//!
//! The mediump `atan`, `atan2` and `refract` are fp16 in Mesa (T5, T6 of
//! the design) and stay refused at the catch-all.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit and drops its `#[ignore]`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fmavs_trig
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fmavs2_trig_` prefix.
const LOWERED: &[&str] = &[
    "acos_highp_vec3",
    "acos_highp_vec4",
    "acos_mediump_float",
    "acos_mediump_vec3",
    "acos_mediump_vec4",
    "asin_highp_float",
    "asin_highp_vec2",
    "asin_highp_vec3",
    "asin_mediump_float",
    "asin_mediump_vec2",
    "asin_mediump_vec3",
    "asin_mediump_vec4",
    "atan2_highp_vec2",
    "atan2_highp_vec3",
    "atan2_highp_vec4",
    "atan_highp_float",
    "atan_highp_vec2",
    "atan_highp_vec3",
    "atan_highp_vec4",
    "random_vertex_22",
    "refract_highp_vec2_float",
    "refract_highp_vec3_float",
    "refract_highp_vec4_float",
];

/// The references that compile with other words than Mesa's: a two-lane
/// `acos`, whose square roots Mesa makes both `FRSQ.f32` and then both
/// `FRCP.f32` and ours lane by lane (T1b of the design, the vertex `Fsqrt`
/// arm).
const DIFFERS: &[&str] = &["acos_highp_vec2", "acos_mediump_vec2"];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[
    ("atan2_mediump_float", TEXT_FMA),
    ("atan2_mediump_vec2", TEXT_FMA),
    ("atan2_mediump_vec3", TEXT_FMA),
    ("atan2_mediump_vec4", TEXT_FMA),
    ("atan_mediump_vec2", TEXT_FMA),
    ("atan_mediump_vec3", TEXT_FMA),
    ("atan_mediump_vec4", TEXT_FMA),
    ("random_vertex_0", TEXT_POSLANE),
    ("random_vertex_1", TEXT_ARITH),
    ("random_vertex_10", TEXT_FMA),
    ("random_vertex_14", TEXT_ARITH),
    ("random_vertex_23", TEXT_PREC),
    ("random_vertex_26", TEXT_POSLANE),
    ("random_vertex_3", TEXT_ARITH),
    ("random_vertex_30", TEXT_CPROD),
    ("random_vertex_36", TEXT_ARITH),
    ("refract_mediump_float_float", TEXT_FMA),
    ("refract_mediump_vec2_float", TEXT_FMA),
    ("refract_mediump_vec3_float", TEXT_FMA),
    ("refract_mediump_vec4_float", TEXT_FMA),
];

const TEXT_ARITH: &str =
    "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";
const TEXT_CPROD: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is not lowered yet";
const TEXT_FMA: &str =
    "Valhall: a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet";
const TEXT_POSLANE: &str = "Valhall: a gl_Position lane left unwritten is not lowered yet";
const TEXT_PREC: &str =
    "Valhall: a value whose precision class the front end does not know (a folded constant a full-width built-in reads, a constant shared at two widths) is not lowered yet";

/// `operator.angle_and_trigonometry.acos.highp_vec2_vertex`.
#[test]
#[ignore = "differs; pinned by refusals_pinned"]
fn acos_highp_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_highp_vec2");
}

/// `operator.angle_and_trigonometry.acos.highp_vec3_vertex`.
#[test]
fn acos_highp_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_highp_vec3");
}

/// `operator.angle_and_trigonometry.acos.highp_vec4_vertex`.
#[test]
fn acos_highp_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_highp_vec4");
}

/// `operator.angle_and_trigonometry.acos.mediump_float_vertex`.
#[test]
fn acos_mediump_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_mediump_float");
}

/// `operator.angle_and_trigonometry.acos.mediump_vec2_vertex`.
#[test]
#[ignore = "differs; pinned by refusals_pinned"]
fn acos_mediump_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_mediump_vec2");
}

/// `operator.angle_and_trigonometry.acos.mediump_vec3_vertex`.
#[test]
fn acos_mediump_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_mediump_vec3");
}

/// `operator.angle_and_trigonometry.acos.mediump_vec4_vertex`.
#[test]
fn acos_mediump_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_mediump_vec4");
}

/// `operator.angle_and_trigonometry.asin.highp_float_vertex`.
#[test]
fn asin_highp_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_highp_float");
}

/// `operator.angle_and_trigonometry.asin.highp_vec2_vertex`.
#[test]
fn asin_highp_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_highp_vec2");
}

/// `operator.angle_and_trigonometry.asin.highp_vec3_vertex`.
#[test]
fn asin_highp_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_highp_vec3");
}

/// `operator.angle_and_trigonometry.asin.mediump_float_vertex`.
#[test]
fn asin_mediump_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_mediump_float");
}

/// `operator.angle_and_trigonometry.asin.mediump_vec2_vertex`.
#[test]
fn asin_mediump_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_mediump_vec2");
}

/// `operator.angle_and_trigonometry.asin.mediump_vec3_vertex`.
#[test]
fn asin_mediump_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_mediump_vec3");
}

/// `operator.angle_and_trigonometry.asin.mediump_vec4_vertex`.
#[test]
fn asin_mediump_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_mediump_vec4");
}

/// `operator.angle_and_trigonometry.atan2.highp_vec2_vertex`.
#[test]
fn atan2_highp_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_highp_vec2");
}

/// `operator.angle_and_trigonometry.atan2.highp_vec3_vertex`.
#[test]
fn atan2_highp_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_highp_vec3");
}

/// `operator.angle_and_trigonometry.atan2.highp_vec4_vertex`.
#[test]
fn atan2_highp_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_highp_vec4");
}

/// `operator.angle_and_trigonometry.atan2.mediump_float_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn atan2_mediump_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_mediump_float");
}

/// `operator.angle_and_trigonometry.atan2.mediump_vec2_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn atan2_mediump_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_mediump_vec2");
}

/// `operator.angle_and_trigonometry.atan2.mediump_vec3_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn atan2_mediump_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_mediump_vec3");
}

/// `operator.angle_and_trigonometry.atan2.mediump_vec4_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn atan2_mediump_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_mediump_vec4");
}

/// `operator.angle_and_trigonometry.atan.highp_float_vertex`.
#[test]
fn atan_highp_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_highp_float");
}

/// `operator.angle_and_trigonometry.atan.highp_vec2_vertex`.
#[test]
fn atan_highp_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_highp_vec2");
}

/// `operator.angle_and_trigonometry.atan.highp_vec3_vertex`.
#[test]
fn atan_highp_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_highp_vec3");
}

/// `operator.angle_and_trigonometry.atan.highp_vec4_vertex`.
#[test]
fn atan_highp_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_highp_vec4");
}

/// `operator.angle_and_trigonometry.atan.mediump_vec2_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn atan_mediump_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_mediump_vec2");
}

/// `operator.angle_and_trigonometry.atan.mediump_vec3_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn atan_mediump_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_mediump_vec3");
}

/// `operator.angle_and_trigonometry.atan.mediump_vec4_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn atan_mediump_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_mediump_vec4");
}

/// `random.trigonometric.vertex.0`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_0() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_0");
}

/// `random.trigonometric.vertex.1`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_1() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_1");
}

/// `random.trigonometric.vertex.10`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_10() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_10");
}

/// `random.trigonometric.vertex.14`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_14() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_14");
}

/// `random.trigonometric.vertex.22`.
#[test]
fn random_vertex_22() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_22");
}

/// `random.trigonometric.vertex.23`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_23() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_23");
}

/// `random.trigonometric.vertex.26`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_26() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_26");
}

/// `random.trigonometric.vertex.3`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_3");
}

/// `random.trigonometric.vertex.30`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_30() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_30");
}

/// `random.trigonometric.vertex.36`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_vertex_36() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_36");
}

/// `operator.geometric.refract.highp_vec2_float_vertex`.
#[test]
fn refract_highp_vec2_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_highp_vec2_float");
}

/// `operator.geometric.refract.highp_vec3_float_vertex`.
#[test]
fn refract_highp_vec3_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_highp_vec3_float");
}

/// `operator.geometric.refract.highp_vec4_float_vertex`.
#[test]
fn refract_highp_vec4_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_highp_vec4_float");
}

/// `operator.geometric.refract.mediump_float_float_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn refract_mediump_float_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_mediump_float_float");
}

/// `operator.geometric.refract.mediump_vec2_float_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn refract_mediump_vec2_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_mediump_vec2_float");
}

/// `operator.geometric.refract.mediump_vec3_float_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn refract_mediump_vec3_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_mediump_vec3_float");
}

/// `operator.geometric.refract.mediump_vec4_float_vertex`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn refract_mediump_vec4_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_mediump_vec4_float");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fmavs2_trig_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_fmavs2_trig_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fmavs2_trig_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_fmavs2_trig_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                changed.push(format!("{name}: now compiles; move it to {to}"));
            }
            Err(e) => {
                if e != *refused {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_fmavs2_trig_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if mali_ref::differences(&r, &pair).is_empty() {
                    changed.push(format!("{name}: now byte-equal; move it to LOWERED"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    for name in LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_fmavs2_trig_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    changed.push(format!("{name}: no longer byte-equal: {}", d[0]));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
