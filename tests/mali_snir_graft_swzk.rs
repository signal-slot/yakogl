// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GRAFT on the Mali shader NIR path (feature `mali-shader-nir`, issue
//! #11251, docs/notes/mali-shader-nir.md; plan #494, item snir-graft-swzk):
//! a local written once and read once inside a built-in's argument
//! (`in0 = v_in0.yzwx; res = clamp(in0, in1, in2);`). Mesa inlines the
//! built-in replacing each parameter by the argument's dereference
//! (`should_replace_variable`, opt_function_inlining.cpp), and
//! `do_tree_grafting` then moves the local's right-hand side to that read
//! when the body reads it once (opt_tree_grafting.cpp:389-395). The path
//! refused the shape ("a local read once, inside a built-in's argument");
//! it now makes the right-hand side where the body reads the parameter
//! (snir/from_ir/glsl_ir.rs `grafts`, call.rs `Tx::remake`). A body that
//! reads the parameter more than once is no graft: step's body reads both
//! parameters once per lane (`_step`, builtin_functions.cpp:6758-6801;
//! builtins/step.rs `reads`).
//!
//! [`NOT_PASS`] are the programs of this stop among the OK3572-C's
//! not-pass cases at 02d37ba7 (measured with tools/mali/snir_deqp.py);
//! [`MORE`] pins the vector `step` (no graft) and the vertex stage of the
//! same shape. Each is a reference pair under
//! `tools/mali/testdata/deqp_snir_graftswz_<program id>.*` (the harvest's
//! program id; Mesa 26.2.1's words drawn by tools/mali/deqp_ref.sh, the
//! SNIR_DEQP_MESA cache of tools/cts/deps.toml), and the path, reached
//! through `snir::product::compile_program`, must give those words byte for
//! byte in both stages. The FAU words are the product's record's, made
//! after the path, so they are not compared (as tests/mali_snir_fcflow_r0.rs).
//! This moves no class of snir/scope.rs.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_graft_swzk
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The not-pass programs of the stop, with the case that names each in the
/// harvest and whether the old path compiles it.
const NOT_PASS: &[&str] = &[
    /* operator.common_functions.clamp.lowp_vec2_float_fragment (old path: compiles) */
    "deqp_snir_graftswz_b7449fc67926f3a3",
    /* operator.common_functions.clamp.lowp_vec2_fragment (old path: compiles) */
    "deqp_snir_graftswz_0c6a383168aee134",
    /* operator.common_functions.clamp.lowp_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_981a17609f61ac14",
    /* operator.common_functions.clamp.mediump_vec2_float_fragment (old path: compiles) */
    "deqp_snir_graftswz_ded2af5bb054aca3",
    /* operator.common_functions.clamp.mediump_vec2_fragment (old path: compiles) */
    "deqp_snir_graftswz_be2b36b5c48174ec",
    /* operator.common_functions.clamp.mediump_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_59ba6bcc4fe1378c",
    /* operator.common_functions.mix.highp_vec2_float_fragment (old path: refused) */
    "deqp_snir_graftswz_077d5bf6962b870a",
    /* operator.common_functions.mix.highp_vec2_fragment (old path: refused) */
    "deqp_snir_graftswz_b7d7a033916610aa",
    /* operator.common_functions.mix.highp_vec3_float_fragment (old path: refused) */
    "deqp_snir_graftswz_99f383a7eedb51eb",
    /* operator.common_functions.mix.highp_vec3_fragment (old path: refused) */
    "deqp_snir_graftswz_f9a82454082dc959",
    /* operator.common_functions.mix.highp_vec4_float_fragment (old path: refused) */
    "deqp_snir_graftswz_9cce43f2e89c7ca7",
    /* operator.common_functions.mix.highp_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_77c09b624cdfc6dd",
    /* operator.common_functions.mix.lowp_vec3_float_fragment (old path: compiles) */
    "deqp_snir_graftswz_713022cfa6287e18",
    /* operator.common_functions.mix.lowp_vec3_fragment (old path: compiles) */
    "deqp_snir_graftswz_36839463b051c17d",
    /* operator.common_functions.mix.lowp_vec4_float_fragment (old path: refused) */
    "deqp_snir_graftswz_58f7632bd6bf1649",
    /* operator.common_functions.mix.lowp_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_592e02cc4e1842ee",
    /* operator.common_functions.mix.mediump_vec3_float_fragment (old path: compiles) */
    "deqp_snir_graftswz_e1c165ac4e95199c",
    /* operator.common_functions.mix.mediump_vec3_fragment (old path: compiles) */
    "deqp_snir_graftswz_b93b40b1a2d431f0",
    /* operator.common_functions.mix.mediump_vec4_float_fragment (old path: refused) */
    "deqp_snir_graftswz_d5b7a63637927e7d",
    /* operator.common_functions.mix.mediump_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_d694f990814868e4",
    /* operator.common_functions.smoothstep.highp_float_fragment (old path: compiles) */
    "deqp_snir_graftswz_928cfe08f580a2ec",
    /* operator.common_functions.smoothstep.highp_float_vec2_fragment (old path: compiles) */
    "deqp_snir_graftswz_45d584b3e4b97a0e",
    /* operator.common_functions.smoothstep.highp_float_vec3_fragment (old path: compiles) */
    "deqp_snir_graftswz_66460f508c7bb959",
    /* operator.common_functions.smoothstep.highp_float_vec4_fragment (old path: compiles) */
    "deqp_snir_graftswz_8c41035cc2e7a4ab",
    /* operator.common_functions.smoothstep.highp_vec2_fragment (old path: compiles) */
    "deqp_snir_graftswz_1761f7c7d8a5cc43",
    /* operator.common_functions.smoothstep.highp_vec3_fragment (old path: compiles) */
    "deqp_snir_graftswz_a622427824728307",
    /* operator.common_functions.smoothstep.highp_vec4_fragment (old path: compiles) */
    "deqp_snir_graftswz_37e73ce720aafce8",
    /* operator.common_functions.smoothstep.lowp_vec3_fragment (old path: refused) */
    "deqp_snir_graftswz_01c551c01115ffbb",
    /* operator.common_functions.smoothstep.lowp_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_8616ec6d39cdff36",
    /* operator.common_functions.smoothstep.mediump_vec3_fragment (old path: refused) */
    "deqp_snir_graftswz_c6bcd11d585a7168",
    /* operator.common_functions.smoothstep.mediump_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_5af074cd8a52edd7",
    /* operator.common_functions.step.highp_float_vec2_fragment (old path: compiles) */
    "deqp_snir_graftswz_80fd92f1fa117e20",
    /* operator.common_functions.step.lowp_float_vec2_fragment (old path: refused) */
    "deqp_snir_graftswz_f602400b6100fdfc",
    /* operator.common_functions.step.mediump_float_vec2_fragment (old path: refused) */
    "deqp_snir_graftswz_e119c3d1c533d52d",
    /* operator.exponential.exp.highp_float_fragment (old path: refused) */
    "deqp_snir_graftswz_ee063761a11c7dc7",
    /* operator.exponential.exp.highp_vec2_fragment (old path: refused) */
    "deqp_snir_graftswz_70baa0bc7f4f0fd5",
    /* operator.exponential.exp.highp_vec3_fragment (old path: refused) */
    "deqp_snir_graftswz_cfc6bfbe17f85fdd",
    /* operator.exponential.exp.highp_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_e953681bd11e6b8e",
    /* operator.exponential.exp.mediump_float_fragment (old path: compiles) */
    "deqp_snir_graftswz_1c00d8346dde0828",
    /* operator.exponential.exp.mediump_vec2_fragment (old path: refused) */
    "deqp_snir_graftswz_9d871f6b987c05ce",
    /* operator.exponential.exp.mediump_vec3_fragment (old path: refused) */
    "deqp_snir_graftswz_7082c6410fa5b944",
    /* operator.exponential.exp.mediump_vec4_fragment (old path: compiles) */
    "deqp_snir_graftswz_15ac9c08a4cb597c",
    /* operator.exponential.log.highp_float_fragment (old path: refused) */
    "deqp_snir_graftswz_c7bc69fdc6d3aedb",
    /* operator.exponential.log.highp_vec2_fragment (old path: refused) */
    "deqp_snir_graftswz_d6445398083d0df8",
    /* operator.exponential.log.highp_vec3_fragment (old path: refused) */
    "deqp_snir_graftswz_1639b53b7da3d0ec",
    /* operator.exponential.log.highp_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_e326473772c6fa2e",
    /* operator.exponential.pow.highp_float_fragment (old path: refused) */
    "deqp_snir_graftswz_d2e0ebf2a869257b",
    /* operator.exponential.pow.highp_vec2_fragment (old path: refused) */
    "deqp_snir_graftswz_f438e4ec7aef4b2e",
    /* operator.exponential.pow.highp_vec3_fragment (old path: refused) */
    "deqp_snir_graftswz_1d5dcbad74434f8c",
    /* operator.exponential.pow.highp_vec4_fragment (old path: refused) */
    "deqp_snir_graftswz_dc4f01bcdd0a74b4",
    /* operator.exponential.pow.mediump_vec3_fragment (old path: compiles) */
    "deqp_snir_graftswz_dc5682c92f918f2d",
    /* operator.exponential.pow.mediump_vec4_fragment (old path: compiles) */
    "deqp_snir_graftswz_56cb722f5d543485",
    /* random.exponential.fragment.10 (old path: refused) */
    "deqp_snir_graftswz_8568abe8f483198b",
    /* random.exponential.fragment.23 (old path: refused) */
    "deqp_snir_graftswz_ed510990a0ac1dd7",
    /* random.exponential.fragment.63 (old path: refused) */
    "deqp_snir_graftswz_e4f658ab6beda2d7",
];

/// Vector `step` (each lane reads both parameters: no graft) and the
/// vertex stage of the shape.
const MORE: &[&str] = &[
    /* operator.common_functions.clamp.highp_vec4_vertex (old path: compiles) */
    "deqp_snir_graftswz_eb2b931cf123e7e5",
    /* operator.common_functions.mix.mediump_vec4_float_vertex (old path: compiles) */
    "deqp_snir_graftswz_1b46755e0ec7535e",
    /* operator.common_functions.step.mediump_vec2_fragment (old path: compiles) */
    "deqp_snir_graftswz_107a954c08c80d32",
    /* operator.common_functions.step.lowp_vec3_fragment (old path: compiles) */
    "deqp_snir_graftswz_1c6a9a6009c87667",
    /* operator.common_functions.step.highp_vec4_fragment (old path: compiles) */
    "deqp_snir_graftswz_5edd95a58287f9ff",
    /* operator.common_functions.step.mediump_float_vec4_fragment (old path: compiles) */
    "deqp_snir_graftswz_5ea414d6baaff913",
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("keep");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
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

#[test]
fn every_reference_is_listed() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("deqp_snir_graftswz_"))
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = NOT_PASS.iter().chain(MORE).map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_snir_graftswz_* reference is in no list, or a listed one is not on disk");
}

#[test]
fn each_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in NOT_PASS.iter().chain(MORE) {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
