// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the dEQP-GLES2 programs of `bvec3` and `bvec4` compares, selects and
//! constructors, and on `shaders.random.all_features.fragment.71`'s 16-bit
//! `inot` (issue #31799).
//!
//! A 1-bit vector operation is left whole by the `nir_lower_alu_width`
//! passes before `pan_nir_lower_bool_to_bitsize` (`bi_vectorize_filter`
//! gives 1-bit operations width 0, bifrost_nir.c:174-178). That pass makes
//! a 1-bit compare its `_pan` twin of 32 or 16 bits
//! (pan_nir_lower_bool_to_bitsize.c:166-183), and the
//! `nir_lower_alu_width` right after it (bifrost_nir.c:350-351) splits the
//! vector into one `_pan` compare per lane. Those opcodes were outside
//! `REACHABLE` (tools/mali/snir_ops.txt), so the builder refused the split
//! with "arithmetic other than +, -, * ..." (`MaliError::Arithmetic`); they
//! are in the reachable set now, and the algebraic tables are regenerated
//! (tools/mali/gen_nir_tables.py). `all_features.fragment.71` keeps an
//! `inot` of one mediump lane, which had no selection row: it is
//! `bi_lshift_or_to(b, 16, dst, bi_zero(), bi_not(s0), bi_imm_u8(0))`
//! (bifrost_compile.c:3387-3388), `LSHIFT_OR.v2i16 r0, 0x0, 0x0.b00,
//! r0^.not`.
//!
//! This test pins that: the path refuses nothing of each program, and
//! through the back end's entry points each is Mesa 26.2.1's in words, FAU
//! words and facts.
//!
//! The fixtures are `tests/fixtures/mali_snir_boolvec/<name>.{vert,frag,
//! expect.json}`: each pair as dEQP-GLES2 (VK-GL-CTS 93bca01) writes it,
//! from the DEQP_ES2_PROGRAMS harvest (the case is named in each
//! `.license`), each `expect.json` drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (tools/mali/corpus_diff.py's ref stage, the
//! SNIR_DEQP_MESA cache of tools/mali/snir_deqp.py). `tests/mali_ref` does
//! the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_boolvec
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

/// Fixture `name` of `tests/fixtures/mali_snir_boolvec/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_boolvec");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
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

/// Why fixture `name` is not the shader NIR path's with Mesa's words, or
/// `None` when it is (the path refuses nothing of it, and through the back
/// end's entry points it is byte-equal to its reference in every region).
fn not_taken_or_not_mesa(name: &str) -> Option<String> {
    let _one = serial();
    let r = load(name);
    let v = path_verdict(&r.vs, &r.fs);
    if v != "ok" {
        return Some(format!("{name}: the shader NIR path refuses it: {v}"));
    }
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(&r, &pair);
            (!d.is_empty()).then(|| format!("{name}: differs from its reference:\n{}", d.join("\n")))
        }
        Err(e) => Some(format!("{name}: the pair is refused: {e}")),
    }
}

/// Every fixture of `names` is taken with Mesa's words; the failures of all
/// of them are named together.
fn all_taken_and_mesa(names: &[&str]) {
    let bad: Vec<String> = names.iter().filter_map(|n| not_taken_or_not_mesa(n)).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `shaders.operator.binary_operator.{equal,not_equal}.bvec{3,4}_{vertex,fragment}`:
/// `==` and `!=` of two `bvec3` or `bvec4`.
#[test]
fn binary_operator_equal_and_not_equal() {
    all_taken_and_mesa(&[
        "binop_equal_bvec3_fs",
        "binop_equal_bvec3_vs",
        "binop_equal_bvec4_fs",
        "binop_equal_bvec4_vs",
        "binop_not_equal_bvec3_fs",
        "binop_not_equal_bvec3_vs",
        "binop_not_equal_bvec4_fs",
        "binop_not_equal_bvec4_vs",
    ]);
}

/// `shaders.operator.bool_compare.{equal,notEqual,not}.bvec{3,4}_{vertex,fragment}`:
/// `equal`, `notEqual` and `not` of `bvec3` and `bvec4`.
#[test]
fn bool_compare() {
    all_taken_and_mesa(&[
        "boolcmp_equal_bvec3_fs",
        "boolcmp_equal_bvec3_vs",
        "boolcmp_equal_bvec4_fs",
        "boolcmp_equal_bvec4_vs",
        "boolcmp_not_bvec3_fs",
        "boolcmp_not_bvec3_vs",
        "boolcmp_not_bvec4_fs",
        "boolcmp_not_bvec4_vs",
        "boolcmp_notequal_bvec3_fs",
        "boolcmp_notequal_bvec3_vs",
        "boolcmp_notequal_bvec4_fs",
        "boolcmp_notequal_bvec4_vs",
    ]);
}

/// `shaders.operator.selection.bvec{3,4}_{vertex,fragment}`: `?:` of two
/// `bvec3` or `bvec4`.
#[test]
fn selection() {
    all_taken_and_mesa(&["selection_bvec3_fs", "selection_bvec3_vs", "selection_bvec4_fs", "selection_bvec4_vs"]);
}

/// `shaders.conversions.vector_combine.*bool*_fragment`: vectors built of
/// booleans, and boolean vectors built of floats and ints.
#[test]
fn vector_combine() {
    all_taken_and_mesa(&[
        "vcomb_bool_bool_bool_bool_to_bvec4_fs",
        "vcomb_bool_bool_bool_bool_to_ivec4_fs",
        "vcomb_bool_bool_bool_bool_to_vec4_fs",
        "vcomb_bool_bool_bool_to_bvec3_fs",
        "vcomb_bool_bool_bool_to_ivec3_fs",
        "vcomb_bool_bool_bool_to_vec3_fs",
        "vcomb_bool_bool_to_bvec2_fs",
        "vcomb_bool_bool_to_ivec2_fs",
        "vcomb_bool_bool_to_vec2_fs",
        "vcomb_bool_float_int_bool_to_bvec4_fs",
        "vcomb_bool_float_int_to_bvec3_fs",
        "vcomb_bool_float_ivec2_to_bvec4_fs",
        "vcomb_float_bool_to_bvec2_fs",
        "vcomb_float_float_float_float_to_bvec4_fs",
        "vcomb_float_float_float_to_bvec3_fs",
        "vcomb_float_float_to_bvec2_fs",
    ]);
}

/// `shaders.operator.sequence.side_effects.*_vec4_ivec4_bvec4_{vertex,fragment}`:
/// a `bvec4` beside a `vec4` and an `ivec4` in a sequence.
#[test]
fn sequence_side_effects() {
    all_taken_and_mesa(&[
        "seqfx_highp_vec4_ivec4_bvec4_fs",
        "seqfx_highp_vec4_ivec4_bvec4_vs",
        "seqfx_lowp_vec4_ivec4_bvec4_fs",
        "seqfx_lowp_vec4_ivec4_bvec4_vs",
        "seqfx_mediump_vec4_ivec4_bvec4_fs",
        "seqfx_mediump_vec4_ivec4_bvec4_vs",
    ]);
}

/// `dEQP-GLES2.functional.shaders.random.all_features.fragment.71`: an
/// `inot` of one mediump lane (of the `iand` of two nested `if`s'
/// compares, read beside the `iand` itself), `LSHIFT_OR.v2i16 r0, 0x0,
/// 0x0.b00, r0^.not`.
#[test]
fn all_features_fragment_71() {
    all_taken_and_mesa(&["allfeat_fs_71"]);
}
