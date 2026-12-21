// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsf_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! When the references were taken (d9404b923) the path refused each of
//! them at snir/from_ir/int_bool.rs (`int_bool`, now
//! src/shaderc/online/nir/from_ir/int_bool.rs), "a reduction (Ball, Bany)
//! of no compare of its own": a `==` or `!=` of vectors whose value GLSL
//! drops (one in the branch an `if` of a constant condition does not
//! take, `else if (l == (k))` of cond_comb43, or an expression
//! statement). The snsd lowering (b64a524f1, tests/mali_snir_snsd.rs)
//! made `int_bool` leave such a dead reduction alone, as GLSL makes no
//! instruction of it (ast_to_hir.cpp:2357-2358, do_if_simplification);
//! no program here reaches that refusal any more. The ones left stop at
//! other sites, named in [`REFUSED`].
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the path refuses the program at a step of its own (in
//!   the comment), or, when it compiles the program, gives Mesa's words;
//!   the product refuses it at the gap it names, or, with no gap named,
//!   is byte-equal to the reference.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsf
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snsf_cond_comb43",
    "deqp_snsf_cond_comb78",
    "deqp_snsf_cond_frag13",
    "deqp_snsf_cond_frag78",
    "deqp_snsf_cond_frag86",
    "deqp_snsf_cond_frag94",
    "deqp_snsf_allf_frag23",
    "deqp_snsf_fops_bs10",
];

/// The product's gaps of the programs it still refuses (the old walk's).
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";
const FRAGCOLOR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
const ALGEBRAIC: &str = "a shape Mesa's algebraic rules rewrite without a reference";

/// The programs the path still refuses, each with the product's gap
/// (`None`: the product gives Mesa's words); the path's own step, when the
/// test was written, in the comment.
const REFUSED: &[(&str, Option<&str>)] = &[
    /* the path: glsl_to_nir, a swizzle of a constant in a 16-bit tree
     * (the constant's GLSL form, item J2) */
    ("deqp_snsf_cond_comb10", None),
    /* the path: glsl_to_nir, a built-in's call inside an if's condition
     * (GLSL keeps its _retval variable; the cf.rs site of glcfif) */
    ("deqp_snsf_allf_frag66", Some(ARITH)),
    ("deqp_snsf_allf_frag69", Some(FRAGCOLOR_LANE)),
    /* the path: the product's shader NIR program, a flat varying (the
     * frame's provoking-vertex rule) */
    ("deqp_snsf_fops_bs61", Some(ALGEBRAIC)),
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

#[test]
fn each_refused_pair_stays_at_a_gap_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, gap) in REFUSED {
        match gap {
            Some(gap) => {
                if let Some(m) = mali_ref::refusal_change(name, gap) {
                    bad.push(m);
                }
            }
            None => match mali_ref::outcome(name) {
                Ok(d) if d.is_empty() => {}
                Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
                Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
            },
        }
        match path_differences(name) {
            Err(e) => println!("{name}: the path refuses: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
