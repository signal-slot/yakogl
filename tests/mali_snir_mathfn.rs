// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) builds the GLSL ES 1.00 built-ins it
//! refused by name before, as Mesa 26.2.1 does (src/shaderc/online/nir/
//! builtins/):
//!
//! - `radians(x)`: `x * 0.0174532925f` (builtin_functions.cpp:6487-6494),
//!   and `degrees(x)`: `x * 57.29578f` (:6497-6504), glsl_to_nir's `fmul`
//!   of the parameter and a float constant read broadcast
//!   (builtins/radians.rs, builtins/degrees.rs). The path refused them
//!   with "a call to radians (Mesa's body is not translated yet, S10c)"
//!   and the same for degrees.
//! - `atan(y, x)`: `ir_binop_atan2` (:6866-6871), which glsl_to_nir makes
//!   with `nir_atan2` (nir_builtin_builder.c:300-389): signed zeros and
//!   infinities preserved, `nir_atan` of the scaled quotient
//!   (builtins/atan.rs `Kind::Two`). The path refused it with "a call to
//!   a built-in of an overload whose Mesa body is not translated".
//!
//! Each fixture is a dEQP-GLES2
//! `shaders.operator.angle_and_trigonometry.{radians,degrees,atan2}.*`
//! program, at each precision, width and stage: the path takes it in
//! both stages, and through the back end's entry points it is Mesa's
//! words, FAU words and facts. The six mediump atan2 programs of two to
//! four lanes ([`AT_SELECTION`]) pass the call and stop at a later step:
//! the selection has no row for `nir_copysign`'s `iand` and `ior` of two
//! 16-bit lanes (`bi_emit_alu: iand`, the one-argument atan's mediump
//! vectors' gap too); the test checks they no longer stop at the call,
//! and compares them with Mesa once the path takes them.
//!
//! The fixtures are `tests/fixtures/mali_snir_mathfn/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_mathfn/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_mathfn
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_mathfn")
}

/// Fixture `name` of `tests/fixtures/mali_snir_mathfn/`.
fn load(name: &str) -> mali_ref::Reference {
    let read = |ext: &str| {
        let p = dir().join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

/// The fixtures of the built-in `prefix` (`radians_`, `degrees_`,
/// `atan2_`), by name.
fn fixtures(prefix: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .expect("the fixture directory")
        .filter_map(|e| {
            let n = e.ok()?.file_name().into_string().ok()?;
            let n = n.strip_suffix(".expect.json")?;
            n.starts_with(prefix).then(|| n.to_string())
        })
        .collect();
    v.sort();
    v
}

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// The mediump atan2 programs of two to four lanes: past the call, they
/// stop at the selection of the 16-bit `iand` of two lanes.
const AT_SELECTION: &[&str] = &[
    "atan2_mediump_vec2_fragment",
    "atan2_mediump_vec2_vertex",
    "atan2_mediump_vec3_fragment",
    "atan2_mediump_vec3_vertex",
    "atan2_mediump_vec4_fragment",
    "atan2_mediump_vec4_vertex",
];

/// Every fixture of `prefix` is the shader NIR path's (it refuses nothing
/// of it), and through the back end's entry points it is Mesa's words in
/// every region; one of [`AT_SELECTION`] is past the call, or else as the
/// others.
fn assert_taken_and_mesa(prefix: &str) {
    let _one = serial();
    let names = fixtures(prefix);
    assert!(!names.is_empty(), "no fixture {prefix}*");
    let mut bad = Vec::new();
    for name in &names {
        let r = load(name);
        let v = path_verdict(&r.vs, &r.fs);
        if AT_SELECTION.contains(&name.as_str()) && v != "ok" {
            if v.contains("a call to") || v.contains("overload") {
                bad.push(format!("{name}: still stops at the call: {v}"));
            }
            continue;
        }
        if v != "ok" {
            bad.push(format!("{name}: the shader NIR path refuses it: {v}"));
            continue;
        }
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    bad.push(format!("{name}: differs from its reference:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the pair is refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `operator.angle_and_trigonometry.radians.*`: `radians(in0)` of a
/// varying's or an attribute's lane or lanes.
#[test]
fn each_radians_program_is_mesa_s_words() {
    assert_taken_and_mesa("radians_");
}

/// `operator.angle_and_trigonometry.degrees.*`: `degrees(in0)`.
#[test]
fn each_degrees_program_is_mesa_s_words() {
    assert_taken_and_mesa("degrees_");
}

/// `operator.angle_and_trigonometry.atan2.*`: `atan(in0, in1)`.
#[test]
fn each_atan2_program_is_mesa_s_words() {
    assert_taken_and_mesa("atan2_");
}
