// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex dEQP-GLES2 cases whose shader NIR path stopped at "a local
//! read once, inside a built-in's argument" (snir-map-vertex group G3,
//! plan #494 item snir-vertex-g3) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The programs are the `deqp_snir_vg3_*`
//! references (tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's
//! words): `operator.common_functions.clamp.*_vertex`,
//! `operator.exponential.{exp,log}.mediump_*_vertex` and
//! `random.exponential.vertex.{10,23}`, each a case that does not pass on
//! the OK3572-C at 02d37ba7.
//!
//! Each program stores a local once and reads it once, as an argument of a
//! built-in (`in0 = a_in0.yzwx; res = clamp(in0, in1, in2);`). GLSL's
//! inlining puts a built-in's argument itself where the body reads the
//! parameter (`should_replace_variable` is true for every built-in,
//! opt_function_inlining.cpp:124-125), and `do_tree_grafting` then moves
//! the local's right-hand side to that read. The path does the same
//! (snir/from_ir/glsl_ir.rs `grafts`, call.rs `remake`): the graft's
//! right-hand side is made where the body reads the argument.
//!
//! A built-in body that reads a parameter more than once keeps the local:
//! `step` of a vector reads `x` and `edge` once per lane
//! (builtin_functions.cpp:6773-6799, snir/builtins/step.rs `reads`), which
//! `deqp_snir_vg3_step_mediump_vec4` guards.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//!
//! Every `deqp_snir_vg3_*` reference on disk is in the list.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_vertex_g3
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* clamp(in0, in1, in2): min(max(x, minVal), maxVal), each argument a
     * grafted local */
    "deqp_snir_vg3_clamp_lowp_float",
    "deqp_snir_vg3_clamp_lowp_vec2",
    "deqp_snir_vg3_clamp_lowp_vec2_float",
    "deqp_snir_vg3_clamp_lowp_vec3",
    "deqp_snir_vg3_clamp_lowp_vec3_float",
    "deqp_snir_vg3_clamp_lowp_vec4",
    "deqp_snir_vg3_clamp_lowp_vec4_float",
    "deqp_snir_vg3_clamp_mediump_float",
    "deqp_snir_vg3_clamp_mediump_vec2",
    "deqp_snir_vg3_clamp_mediump_vec2_float",
    "deqp_snir_vg3_clamp_mediump_vec3",
    "deqp_snir_vg3_clamp_mediump_vec3_float",
    "deqp_snir_vg3_clamp_mediump_vec4",
    "deqp_snir_vg3_clamp_mediump_vec4_float",
    /* exp(in0), log(in0): glsl_to_nir's fexp2 and flog2 bodies */
    "deqp_snir_vg3_exp_mediump_float",
    "deqp_snir_vg3_exp_mediump_vec2",
    "deqp_snir_vg3_exp_mediump_vec3",
    "deqp_snir_vg3_exp_mediump_vec4",
    "deqp_snir_vg3_log_mediump_float",
    "deqp_snir_vg3_log_mediump_vec2",
    "deqp_snir_vg3_log_mediump_vec3",
    "deqp_snir_vg3_log_mediump_vec4",
    /* random.exponential.vertex.10 and .23 */
    "deqp_snir_vg3_random_exp_vertex_10",
    "deqp_snir_vg3_random_exp_vertex_23",
    /* step(in0, in1) of a vec4: each argument read four times, no graft */
    "deqp_snir_vg3_step_mediump_vec4",
];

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

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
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
        .filter(|n| n.starts_with("deqp_snir_vg3_"))
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = LOWERED.iter().map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_snir_vg3_* reference is not listed, or a listed one is not on disk");
}

#[test]
fn each_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
