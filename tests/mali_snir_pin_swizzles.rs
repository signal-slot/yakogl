// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.conditionals.if` and
//! `shaders.swizzles.vector_swizzles` that `mali_snir_pin_conditionals` does not
//! pin (fixture names are the cases' last name component). They compile to Mesa's words in the
//! stage named; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_swizzles/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_swizzles/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_swizzles
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_swizzles/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_swizzles");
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

/// The shader NIR path takes the program, and through the back end's entry
/// points it is Mesa's words in every region.
fn gives_mesas_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn complex_condition_vertex() {
    gives_mesas_words("complex_condition_vertex");
}

#[test]
fn compound_statement_fragment() {
    gives_mesas_words("compound_statement_fragment");
}

#[test]
fn compound_statement_vertex() {
    gives_mesas_words("compound_statement_vertex");
}

#[test]
fn if_else_fragment() {
    gives_mesas_words("if_else_fragment");
}

#[test]
fn if_elseif_else_fragment() {
    gives_mesas_words("if_elseif_else_fragment");
}

#[test]
fn if_elseif_else_vertex() {
    gives_mesas_words("if_elseif_else_vertex");
}

#[test]
fn if_elseif_vertex() {
    gives_mesas_words("if_elseif_vertex");
}

#[test]
fn mixed_if_elseif_else_fragment() {
    gives_mesas_words("mixed_if_elseif_else_fragment");
}

#[test]
fn mixed_if_elseif_else_vertex() {
    gives_mesas_words("mixed_if_elseif_else_vertex");
}

#[test]
fn sequence_condition_fragment() {
    gives_mesas_words("sequence_condition_fragment");
}

#[test]
fn sequence_statements_fragment() {
    gives_mesas_words("sequence_statements_fragment");
}

#[test]
fn sequence_statements_vertex() {
    gives_mesas_words("sequence_statements_vertex");
}

#[test]
fn single_statement_fragment() {
    gives_mesas_words("single_statement_fragment");
}

#[test]
fn single_statement_vertex() {
    gives_mesas_words("single_statement_vertex");
}

#[test]
fn mediump_bvec2_gggg_fragment() {
    gives_mesas_words("mediump_bvec2_gggg_fragment");
}

#[test]
fn mediump_bvec2_rr_vertex() {
    gives_mesas_words("mediump_bvec2_rr_vertex");
}

#[test]
fn mediump_bvec2_tttt_vertex() {
    gives_mesas_words("mediump_bvec2_tttt_vertex");
}

#[test]
fn mediump_bvec2_yyyy_vertex() {
    gives_mesas_words("mediump_bvec2_yyyy_vertex");
}

#[test]
fn mediump_bvec3_grg_vertex() {
    gives_mesas_words("mediump_bvec3_grg_vertex");
}

#[test]
fn mediump_bvec3_r_vertex() {
    gives_mesas_words("mediump_bvec3_r_vertex");
}

#[test]
fn mediump_bvec3_sp_vertex() {
    gives_mesas_words("mediump_bvec3_sp_vertex");
}

#[test]
fn mediump_bvec3_xxx_vertex() {
    gives_mesas_words("mediump_bvec3_xxx_vertex");
}

#[test]
fn mediump_bvec3_zyx_vertex() {
    gives_mesas_words("mediump_bvec3_zyx_vertex");
}

#[test]
fn mediump_bvec4_aaaa_vertex() {
    gives_mesas_words("mediump_bvec4_aaaa_vertex");
}

#[test]
fn mediump_bvec4_bbab_vertex() {
    gives_mesas_words("mediump_bvec4_bbab_vertex");
}

#[test]
fn mediump_bvec4_qpt_vertex() {
    gives_mesas_words("mediump_bvec4_qpt_vertex");
}

#[test]
fn mediump_bvec4_rgba_vertex() {
    gives_mesas_words("mediump_bvec4_rgba_vertex");
}

#[test]
fn mediump_bvec4_ttq_vertex() {
    gives_mesas_words("mediump_bvec4_ttq_vertex");
}

#[test]
fn mediump_bvec4_wz_vertex() {
    gives_mesas_words("mediump_bvec4_wz_vertex");
}

#[test]
fn mediump_bvec4_yyw_fragment() {
    gives_mesas_words("mediump_bvec4_yyw_fragment");
}

#[test]
fn mediump_ivec2_r_vertex() {
    gives_mesas_words("mediump_ivec2_r_vertex");
}

#[test]
fn mediump_ivec2_stss_vertex() {
    gives_mesas_words("mediump_ivec2_stss_vertex");
}

#[test]
fn mediump_ivec2_xyxx_vertex() {
    gives_mesas_words("mediump_ivec2_xyxx_vertex");
}

#[test]
fn mediump_ivec3_bbbb_vertex() {
    gives_mesas_words("mediump_ivec3_bbbb_vertex");
}

#[test]
fn mediump_ivec3_pppp_vertex() {
    gives_mesas_words("mediump_ivec3_pppp_vertex");
}

#[test]
fn mediump_ivec3_rggr_vertex() {
    gives_mesas_words("mediump_ivec3_rggr_vertex");
}

#[test]
fn mediump_ivec3_stts_vertex() {
    gives_mesas_words("mediump_ivec3_stts_vertex");
}

#[test]
fn mediump_ivec3_xzx_vertex() {
    gives_mesas_words("mediump_ivec3_xzx_vertex");
}

#[test]
fn mediump_ivec3_zzzz_vertex() {
    gives_mesas_words("mediump_ivec3_zzzz_vertex");
}

#[test]
fn mediump_ivec4_abg_vertex() {
    gives_mesas_words("mediump_ivec4_abg_vertex");
}

#[test]
fn mediump_ivec4_q_vertex() {
    gives_mesas_words("mediump_ivec4_q_vertex");
}

#[test]
fn mediump_ivec4_qqqt_vertex() {
    gives_mesas_words("mediump_ivec4_qqqt_vertex");
}

#[test]
fn mediump_ivec4_stpq_fragment() {
    gives_mesas_words("mediump_ivec4_stpq_fragment");
}

#[test]
fn mediump_ivec4_wwwy_fragment() {
    gives_mesas_words("mediump_ivec4_wwwy_fragment");
}

#[test]
fn mediump_ivec4_xxxx_fragment() {
    gives_mesas_words("mediump_ivec4_xxxx_fragment");
}

#[test]
fn mediump_vec2_gggg_vertex() {
    gives_mesas_words("mediump_vec2_gggg_vertex");
}

#[test]
fn mediump_vec2_ss_vertex() {
    gives_mesas_words("mediump_vec2_ss_vertex");
}

#[test]
fn mediump_vec2_xx_vertex() {
    gives_mesas_words("mediump_vec2_xx_vertex");
}

#[test]
fn mediump_vec3_bb_vertex() {
    gives_mesas_words("mediump_vec3_bb_vertex");
}

#[test]
fn mediump_vec3_pp_vertex() {
    gives_mesas_words("mediump_vec3_pp_vertex");
}

#[test]
fn mediump_vec3_rbr_vertex() {
    gives_mesas_words("mediump_vec3_rbr_vertex");
}

#[test]
fn mediump_vec3_sss_vertex() {
    gives_mesas_words("mediump_vec3_sss_vertex");
}

#[test]
fn mediump_vec3_xyz_vertex() {
    gives_mesas_words("mediump_vec3_xyz_vertex");
}

#[test]
fn mediump_vec3_zzz_vertex() {
    gives_mesas_words("mediump_vec3_zzz_vertex");
}

#[test]
fn mediump_vec4_abba_vertex() {
    gives_mesas_words("mediump_vec4_abba_vertex");
}

#[test]
fn mediump_vec4_q_fragment() {
    gives_mesas_words("mediump_vec4_q_fragment");
}

#[test]
fn mediump_vec4_qqqt_fragment() {
    gives_mesas_words("mediump_vec4_qqqt_fragment");
}

#[test]
fn mediump_vec4_ssss_fragment() {
    gives_mesas_words("mediump_vec4_ssss_fragment");
}

#[test]
fn mediump_vec4_wwww_fragment() {
    gives_mesas_words("mediump_vec4_wwww_fragment");
}

#[test]
fn mediump_vec4_x_fragment() {
    gives_mesas_words("mediump_vec4_x_fragment");
}
