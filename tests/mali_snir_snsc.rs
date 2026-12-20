// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump variable of one lane read alone at 32 bits (the shader NIR
//! path's refusal in snir/from_ir/statements.rs `lone_medium_reads`, "a
//! mediump variable of one lane read alone at 32 bits") on the Mali's
//! shader NIR path (feature `mali-shader-nir`, src/shaderc/online/mali/snir/,
//! issue #11251, docs/notes/mali-shader-nir.md). The programs are the
//! `deqp_snsc_*` references (tools/mali/testdata/<name>.expect.json, Mesa
//! 26.2.1's words drawn by `tools/mali/deqp_ref.sh --instrument shim`), each
//! a dEQP-GLES2 program verbatim (the case is named in each `.license`).
//!
//! `float(b)` of a one-lane mediump variable stored at 32 bits (an input,
//! a varying) is no operation in GLSL IR: ast_function makes no
//! constructor of one scalar of its own type, so the read is a bare
//! `ir_dereference_variable`, which `find_precision_visitor::handle_rvalue`
//! leaves as it is (lower_precision.cpp:837-843). The front end's
//! precision table has it in a 16-bit tree all the same; the path now
//! takes such a read as the 32-bit `load_deref` its 32-bit reader reads,
//! with no `f2fmp` and no `f2f32` (statements.rs `lone_medium_reads`).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words (the FAU
//!   words, which the product's record fills after the path, left out), and
//!   the product (the GL core's compile and link, `mali_ref::assert_matches`)
//!   is byte-equal to the reference in every region.
//! - [`REFUSED`]: the path goes past the lone read and stops at a later
//!   step (named in the comment, when the test was written); the product
//!   refuses the program at the gap it names (`mali_ref::refusal_change`: a
//!   gap that closes or moves is printed, not a failure). When the path
//!   compiles one, it must give Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_snsc_basic99",
    "deqp_snsc_bec1",
    "deqp_snsc_bec48",
    "deqp_snsc_condc81",
    "deqp_snsc_condf5",
    "deqp_snsc_exp38",
    "deqp_snsc_sconv4",
    "deqp_snsc_sconv47",
];

/// The product's gaps of the programs still refused.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";
const FRAGCOLOR: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

/// The programs still refused, each with the product's gap; the path's
/// own step, when the test was written, in the comment.
const REFUSED: &[(&str, &str)] = &[
    /* the path: a value read through two different swizzles of swizzles
     * (statements.rs `chains`) */
    ("deqp_snsc_allf40", ARITH),
    /* the path: a look-up and a uniform of the block (where Mesa declares
     * the sampler among the uniforms, #25284) */
    ("deqp_snsc_tex24", FRAGCOLOR),
];

/// The refusal this file is about: no program of it stops there any more.
const SITE: &str = "a mediump variable of one lane read alone at 32 bits";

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
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for &name in LOWERED {
        mali_ref::assert_matches(name);
    }
}

#[test]
fn each_refused_pair_goes_past_the_lone_read_and_stays_at_a_gap() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, gap) in REFUSED {
        if let Some(m) = mali_ref::refusal_change(name, gap) {
            bad.push(m);
        }
        match path_differences(name) {
            Err(e) if e.contains(SITE) => bad.push(format!("{name}: the path still refuses the lone read: {e}")),
            Err(e) => println!("{name}: the path refuses: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
