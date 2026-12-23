// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) selects a 16-bit `iand` and `ior` of two
//! lanes as Mesa's bifrost compiler does: `LSHIFT_AND.v2i16` and
//! `LSHIFT_OR.v2i16` with a zero shift (`bi_emit_alu`,
//! bifrost_compile.c:3375-3385; snir/rows.rs, emit.rs `NIR_ROWS`).
//!
//! `atan` of a mediump vector ends in `nir_copysign` (`nir_atan`,
//! nir_builtin_builder.c): the operand's sign bit and the polynomial's
//! magnitude, each an `iand` with a mask, joined by an `ior`, of two 16-bit
//! lanes that `bi_vectorize_filter` keeps together. Without these rows
//! every such program stopped in the back end at `bi_emit_alu: iand`.
//!
//! Each fixture is a dEQP-GLES2
//! `shaders.operator.angle_and_trigonometry.atan.mediump_vec{2,3,4}_*`
//! program in both stages; each reference holds `LSHIFT_AND.v2i16` and
//! `LSHIFT_OR.v2i16`. The path takes the program, and through the back
//! end's entry points it is Mesa's words, FAU words and facts.
//! (tests/mali_snir_atanmp.rs checks the vertex programs again, from the
//! old path's references; this file adds the fragment stage. The
//! `atan(y, x)` programs come in once the front end translates that body
//! at 16 bits.)
//!
//! The fixtures are `tests/fixtures/mali_snir_iand16/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_iand16/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_iand16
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
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_iand16")
}

/// Fixture `name` of `tests/fixtures/mali_snir_iand16/`.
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

/// Every fixture, by name.
fn fixtures() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .expect("the fixture directory")
        .filter_map(|e| Some(e.ok()?.file_name().into_string().ok()?.strip_suffix(".expect.json")?.to_string()))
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

/// The mediump `atan` programs of two and four lanes, both stages, are
/// among the fixtures, and each reference selects the two-lane rows.
#[test]
fn the_fixtures_hold_the_mediump_vec2_and_vec4_atan_programs() {
    let names = fixtures();
    for want in [
        "atan_mediump_vec2_fragment",
        "atan_mediump_vec2_vertex",
        "atan_mediump_vec4_fragment",
        "atan_mediump_vec4_vertex",
    ] {
        assert!(names.iter().any(|n| n == want), "no fixture {want}");
    }
    for name in &names {
        let json = load(name).json;
        for op in ["LSHIFT_AND.v2i16", "LSHIFT_OR.v2i16"] {
            assert!(json.contains(op), "{name}: Mesa's words hold no {op}");
        }
    }
}

/// Every fixture is the shader NIR path's (no `bi_emit_alu: iand` or any
/// other stop), and through the back end's entry points it is Mesa's
/// words in every region.
#[test]
fn each_mediump_atan_vector_program_is_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in &fixtures() {
        let r = load(name);
        let v = path_verdict(&r.vs, &r.fs);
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
