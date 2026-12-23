// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_glcfif_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words): glmark2-es2 shading=cel fragment shaders and
//! dEQP-GLES2 vertex shaders with a built-in's call inside an `if`'s
//! condition, on the Mali's shader NIR
//! path (feature `mali-shader-nir`, src/shaderc/online/nir/, issue
//! #11251, docs/notes/mali-shader-nir.md).
//!
//! GLSL makes each call of a condition a `<name>_retval` statement before
//! the `if`, in the order of the expression, and tree grafting moves a
//! local read once into that statement as into any assignment, not into
//! the condition (opt_tree_grafting.cpp:243-253). The path refused two
//! calls in one condition ("two built-ins' calls inside one if's
//! condition", from_ir/cf.rs) and took glmark2's `dot(V, N) < mix(..)`
//! only through cond_calls.rs, which made the calls where they are, so
//! `maxNdotL` was made before `V` (`deqp_glcfif_cel_both` compiled to
//! other words), and a local grafted into a built-in's argument could not
//! carry a grafted local of its own (`maxNdotL = max(NdotL, 0.0)`, "a
//! grafted right-hand side with a shared value or a matrix product",
//! from_ir/glsl_ir.rs, `deqp_glcfif_cel_mix`). cf.rs `mark_condition` now
//! makes every call of an `if`'s own condition its statement, in order
//! (cond_calls.rs is gone), the mediump call a highp operation reads last
//! (lower_precision's `lowerp` temporary, which the graft fills), and
//! glsl_ir.rs nests the graft inside an argument.
//!
//! The `deqp_glcfif_not_*` references are vertex shaders of dEQP-GLES2
//! `shaders.random.all_features.vertex.0` and `.78` (verbatim) and their
//! shape minimised: two calls in the condition of an `if` whose
//! then-branch is empty, which do_if_simplification turns into the `!` of
//! the condition with the else-branch as its then-branch
//! (opt_if_simplification.cpp:77-127). The calls' statements stay ahead
//! of the `if` in the expression's order; the path refused them ("two
//! built-ins' calls inside a condition of more than one if") and now
//! takes the `!` of one `if`'s condition as the condition itself (cf.rs
//! `one_retval`).
//!
//! Every reference is in [`LOWERED`]: the path compiles the program to
//! Mesa's words, and the product (the GL core's compile and link,
//! `mali_ref::outcome`) is byte-equal to the reference in every region,
//! the FAU words included. None is left refused, so the file has no
//! refused table; a reference of the prefix that is refused gets one
//! (tests/mali_snir_snsh.rs's `REFUSED`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_glcfif
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusals of the sites these references were made for.
const SITES: &[&str] = &[
    "two built-ins' calls inside one if's condition",
    "two built-ins' calls inside a condition of more than one if",
    "a grafted right-hand side with a shared value or a matrix product",
];

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_glcfif_cel_and",
    "deqp_glcfif_cel_both",
    "deqp_glcfif_cel_dot",
    "deqp_glcfif_cel_length",
    "deqp_glcfif_cel_mix",
    "deqp_glcfif_not_allf_vertex_0",
    "deqp_glcfif_not_allf_vertex_78",
    "deqp_glcfif_not_min",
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

/// Every reference of the file: each is lowered.
fn every_name() -> impl Iterator<Item = &'static str> {
    LOWERED.iter().copied()
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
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

/// The sites stay lowered: no stage of any reference is refused at them.
#[test]
fn no_reference_is_refused_at_the_sites() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if SITES.iter().any(|s| e.contains(s)) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at a site of the call inside a condition:\n{}", bad.join("\n"));
}

/// The table names every `deqp_glcfif_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_glcfif_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED names each deqp_glcfif_* reference once");
}
