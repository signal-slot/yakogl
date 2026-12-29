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
//! - every other `deqp_snsc_*` reference: Mesa's words or a refusal as a
//!   gap, on the path and in the product (`mali_ref::unlisted_changes`,
//!   which prints it).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsc
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::product;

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
    "deqp_snsc_allf40",
    "deqp_snsc_tex24",
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(e) => return Err(mali_ref::path_refusal(e)),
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
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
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

/// A `deqp_snsc_*` reference that [`LOWERED`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes("deqp_snsc_", LOWERED, &[], path_differences, mali_ref::outcome);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
