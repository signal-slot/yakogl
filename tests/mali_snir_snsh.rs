// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsh_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snsite-h measured the path refusing each of them at
//! from_ir/int_bool.rs (`int_bool`), "a reduction (Ball, Bany) of no
//! compare of its own": a `==` or `!=` of vectors whose value GLSL drops
//! (an expression statement, or one in the branch an `if` of a constant
//! condition does not take). Nine of the ten reach that site, and the
//! same `int_bool` arms that lowered the `deqp_snsd_*` references take
//! them: a reduction marked `Chain::Dead` by statements.rs `dropped`, or
//! one left with no reader, is never made, nor its compare (GLSL makes no
//! instruction of it, ast_to_hir.cpp:2357-2358, do_if_simplification).
//! `deqp_snsh_cond_combined_94` stops at glsl_const before `int_bool`.
//! [`no_reference_is_refused_as_a_reduction_of_no_compare`] holds the
//! site lowered for all ten.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the path refuses the program at a later site of its own
//!   (the reason), or, when it compiles the program, gives Mesa's words;
//!   the product refuses it at the gap it names, or, with no gap named,
//!   gives Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsh
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal of the site these references were made for.
const SITE: &str = "a reduction (Ball, Bany) of no compare of its own";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snsh_allf_fragment_23",
    "deqp_snsh_bshader_10",
    "deqp_snsh_cond_combined_43",
    "deqp_snsh_cond_combined_78",
    "deqp_snsh_cond_combined_86",
    "deqp_snsh_cond_fragment_13",
];

/// The product's gaps (the old walk's) of the programs it still refuses.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";
const ALGEBRAIC: &str = "a shape Mesa's algebraic rules rewrite without a reference";
const CONTROL_FLOW: &str = "control flow (if, a loop, a return before the end)";

/// A program the path still refuses past this site: its name, the path's
/// refusal when the test was written (a site of its own), and the
/// product's gap (`None`: the product gives Mesa's words).
struct Refused {
    name: &'static str,
    path: &'static str,
    product: Option<&'static str>,
}

/// The programs the path still refuses, each at a later site of its own.
const REFUSED: &[Refused] = &[
    /* GLSL keeps a built-in's _retval variable when the call is inside an
     * if's condition (`if (log2(..) != exp(..))`); the same site as
     * deqp_snsd_allf_fs66 */
    Refused {
        name: "deqp_snsh_allf_fragment_66",
        path: "a built-in's call inside an if's condition",
        product: Some(ARITH),
    },
    /* the fragment shader reads a flat (int) varying; the product's
     * frame has no provoking-vertex rule for it yet */
    Refused {
        name: "deqp_snsh_bshader_61",
        path: "a flat varying (the frame's provoking-vertex rule)",
        product: Some(ALGEBRAIC),
    },
    /* a swizzle of a constant inside a mediump (16-bit) tree */
    Refused { name: "deqp_snsh_cond_combined_10", path: "a swizzle of a constant in a 16-bit tree", product: None },
    /* glsl_const refuses before int_bool: a literal times or plus a
     * constant expression of the same operation with a literal in it */
    Refused {
        name: "deqp_snsh_cond_combined_94",
        path: "a literal times or plus a constant expression of the same operation",
        product: Some(CONTROL_FLOW),
    },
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

/// Every reference of the file, the lowered and the refused.
fn every_name() -> impl Iterator<Item = &'static str> {
    LOWERED.iter().copied().chain(REFUSED.iter().map(|r| r.name))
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
fn each_refused_pair_stays_at_a_site_of_its_own_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match r.product {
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
            Err(e) if e.contains(r.path) => println!("{name}: the path refuses: {e}"),
            Err(e) => println!("{name}: the path refuses at another site than {:?}: {e}", r.path),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays lowered: no stage of any reference is refused as a
/// reduction of no compare of its own.
#[test]
fn no_reference_is_refused_as_a_reduction_of_no_compare() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the int_bool reduction site:\n{}", bad.join("\n"));
}

/// The tables name every `deqp_snsh_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsh_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_snsh_* reference once");
}
