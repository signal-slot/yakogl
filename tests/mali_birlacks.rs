// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The forms the passes after selection refused as `MaliError::BirLacksOp`
//! (src/shaderc/online/mali/opt.rs; plan #494 item mali-birlacks,
//! gles2-triage group O9, contract C-BIRLACKS), on the Mali shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). Mesa lowers each to an instruction the
//! BIR did not have:
//!
//! - `CSEL.v2u16`: a 16-bit `MUX` whose three sources are unswizzled
//!   (`va_lower_isel`'s `bi_csel_from_mux`, va_lower_isel.c:112-116), the
//!   `bcsel_pan` of an fp16 pair on a whole-word condition. Every program
//!   here stopped at it: a dynamic index's write into a mediump local
//!   array or matrix (`nir_lower_indirect_derefs`' select per element) and
//!   `atan`'s range reduction of a mediump pair;
//! - `V2U8_TO_V2U16` and `LSHIFT_OR.v4i8`: a byte vector
//!   (`bi_lower_mkvec_swz`, bi_lower_mkvec_swz.c:131-166). No program of
//!   the dEQP-GLES2 harvest reaches either; opt.rs' and pack.rs' unit
//!   tests hold them.
//!
//! [`LOWERED`] are the programs of the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml) of the contract's cases that stopped at the
//! refusal, measured with tools/mali/snir_deqp.py: the path compiles each
//! to Mesa's words in both stages (the FAU words, which the product's
//! record fills after the path, left out). The contract's six
//! `operator.angle_and_trigonometry.atan2.mediump_*` cases are not here:
//! their programs stop before selection (`atan(y, x)`'s body is not
//! translated, glsl_to_nir).
//!
//! Each reference is `tools/mali/testdata/<name>.{vert,frag,expect.json}`,
//! Mesa 26.2.1's words of `tools/mali/deqp_ref.sh` (panfrost on the
//! drm-shim). A program with a reference of the same sources already is
//! pinned by that reference's name; the others are
//! `deqp_birlk_<program id>`, each `.license` naming its case. The comment
//! beside each row is the harvest's case of the program.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_birlacks
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_birlk_e43b162946a7cf31", /* indexing.matrix_subscript.mat3_dynamic_write_dynamic_loop_read_fragment */
    "deqp_birlk_e44987d854da0c21", /* indexing.matrix_subscript.mat3_dynamic_write_dynamic_read_fragment */
    "deqp_birlk_0d19987a92d9c6e7", /* indexing.matrix_subscript.mat3_dynamic_write_static_loop_read_fragment */
    "deqp_birlk_f8bf4113df0412d1", /* indexing.matrix_subscript.mat3_dynamic_write_static_read_fragment */
    "deqp_birlk_be9bf11f6e329360", /* indexing.matrix_subscript.mat4_dynamic_write_dynamic_loop_read_fragment */
    "deqp_birlk_0d1cef90ae2115a0", /* indexing.matrix_subscript.mat4_dynamic_write_dynamic_read_fragment */
    "deqp_birlk_f805e8e9afcc5def", /* indexing.matrix_subscript.mat4_dynamic_write_static_loop_read_fragment */
    "deqp_fsintres_idx_mat4_dyn_static", /* indexing.matrix_subscript.mat4_dynamic_write_static_read_fragment */
    "deqp_birlk_9821f57326aab1d7", /* indexing.tmp_array.vec2_dynamic_write_dynamic_loop_read_fragment */
    "deqp_birlk_47573b54bc851b3f", /* indexing.tmp_array.vec2_dynamic_write_dynamic_read_fragment */
    "deqp_fsintres_idx_vec2_static_loop", /* indexing.tmp_array.vec2_dynamic_write_static_loop_read_fragment */
    "deqp_birlk_9a17208c0fdc4e84", /* indexing.tmp_array.vec2_dynamic_write_static_read_fragment */
    "deqp_birlk_5eb908021d30773a", /* indexing.tmp_array.vec3_dynamic_write_dynamic_loop_read_fragment */
    "deqp_birlk_71cfaf4eeb12fc75", /* indexing.tmp_array.vec3_dynamic_write_dynamic_read_fragment */
    "deqp_birlk_74edb4967049797d", /* indexing.tmp_array.vec3_dynamic_write_static_loop_read_fragment */
    "deqp_intval3_idx_tmp_vec3_dynwrite_fs", /* indexing.tmp_array.vec3_dynamic_write_static_read_fragment */
    "deqp_fsintres_idx_vec4_dyn_loop", /* indexing.tmp_array.vec4_dynamic_write_dynamic_loop_read_fragment */
    "deqp_fsintres_idx_vec4_dyn_dyn", /* indexing.tmp_array.vec4_dynamic_write_dynamic_read_fragment */
    "deqp_birlk_1052992de90e9fb8", /* indexing.tmp_array.vec4_dynamic_write_static_loop_read_fragment */
    "deqp_birlk_b112cf212ebb5b99", /* indexing.tmp_array.vec4_dynamic_write_static_read_fragment */
    "deqp_arith_random_fsqrt_fs_mediump", /* random.all_features.fragment.0 */
    "deqp_birlk_173b22c815f510f9", /* random.all_features.fragment.42 */
    "deqp_texmiscres_tk_allf_proj_atan", /* random.all_features.fragment.74 */
    "deqp_birlk_f85f5dd5a88a6135", /* random.all_features.fragment.84 */
    "deqp_sncf4_j2_fragment_86",   /* random.all_features.fragment.86 */
    "deqp_birlk_f7c49d0f23259ce5", /* random.all_features.vertex.22 */
    "deqp_fsrcp_trig0",            /* random.trigonometric.fragment.0 */
    "deqp_birlk_51f5d66d3d05faf8", /* random.trigonometric.fragment.19 */
    "deqp_birlk_4e71a7d881590428", /* random.trigonometric.fragment.22 */
    "deqp_fsrcp_trig39",           /* random.trigonometric.fragment.39 */
    "deqp_birlk_ea931d1d00bc26b2", /* random.trigonometric.fragment.43 */
    "deqp_birlk_c62514ffc85f2d68", /* random.trigonometric.fragment.52 */
    "deqp_birlk_4fab62e2327acd9c", /* random.trigonometric.fragment.54 */
    "deqp_birlk_6fddf93031371712", /* random.trigonometric.fragment.56 */
    "deqp_fsrcp_trig76",           /* random.trigonometric.fragment.76 */
    "deqp_birlk_0d98659aa202c2ae", /* random.trigonometric.fragment.81 */
    "deqp_birlk_65e788247b1fb91f", /* random.trigonometric.fragment.94 */
    "deqp_birlk_ca3c50eaf71ea762", /* random.trigonometric.fragment.98 */
    "deqp_fsrcp_trig99",           /* random.trigonometric.fragment.99 */
    "deqp_birlk_d0649fa95108af3d", /* random.trigonometric.vertex.38 */
    "deqp_fmares2_k11_random_trig94", /* random.trigonometric.vertex.94 */
];

/// The refusal's text (mali_codegen.rs `MaliError::BirLacksOp`).
const SITE: &str = "V2U8_TO_V2U16, LSHIFT_OR.v4i8 or CSEL.v2u16";

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    /* the uniform rows are the record's, like the FAU words: none here */
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Each `deqp_birlk_*` reference on disk is a row of [`LOWERED`].
#[test]
fn every_reference_is_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("deqp_birlk_"))
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        LOWERED.iter().filter(|n| n.starts_with("deqp_birlk_")).map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_birlk_* reference is not listed, or a listed one is not on disk");
}

/// Both stages of each program are Mesa's words, and Mesa's fragment or
/// vertex program has the `CSEL.v2u16` the refusal stood for (so a
/// reference that no longer reaches the form is seen).
#[test]
fn each_program_is_mesa_s_words_in_both_stages() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        let r = mali_ref::Reference::load(name);
        if !r.json.contains("CSEL.v2u16.eq") {
            bad.push(format!("{name}: Mesa's program has no CSEL.v2u16"));
        }
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) if e.contains(SITE) => bad.push(format!("{name}: refused as BirLacksOp again: {e}")),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
