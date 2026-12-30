// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsi_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/ and
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snsite-i measured the path refusing each of them at
//! from_ir/glsl_ir.rs (`grafts`), "a grafted right-hand side with a
//! shared value or a matrix product". In all ten the value that refused
//! was neither: it was the read of another local grafted before (`int e =
//! f; float b = float(e); .. b ..`, `float k = l; float c = k; .. c ..`),
//! which `grafts` had marked as that local's read (`Chain::GraftRead`).
//! GLSL's `do_tree_grafting` visits the assignments in order
//! (opt_tree_grafting.cpp:384-398): it grafts `e`'s right-hand side into
//! `b`'s assignment, then `b`'s, now holding both, into `b`'s read. The
//! inner read is now recorded as nested in the outer graft (`Tx::nested`):
//! made at the outer read, as a graft read of its own store (alu.rs
//! `Tx::instr`), in the IR's order; a store between the outer store and
//! its read to a local the nested right-hand side reads keeps the outer
//! local ungrafted, as GLSL's kill check does (`reads_local`). The
//! nesting is bounded (`MAX_NEST`).
//! [`no_reference_is_refused_as_a_grafted_right_hand_side_with_a_shared_value`]
//! holds the site lowered for all ten.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - every other `deqp_snsi_*` reference: Mesa's words or a refusal as a
//!   gap, on the path and in the product (`mali_ref::unlisted_changes`,
//!   which prints it).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsi
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::product;

/// The refusal of the site these references were made for.
const SITE: &str = "a grafted right-hand side with a shared value or a matrix product";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snsi_basic95c",
    "deqp_snsi_basic95f",
    "deqp_snsi_exp0",
    "deqp_snsi_exp36",
    "deqp_snsi_exp40",
    "deqp_snsi_exp74",
    "deqp_snsi_expv0",
    "deqp_snsi_sconv10",
    "deqp_snsi_trigv51",
    "deqp_snsi_trigf51",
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
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays lowered: no stage of any reference is refused as a
/// grafted right-hand side with a shared value or a matrix product.
#[test]
fn no_reference_is_refused_as_a_grafted_right_hand_side_with_a_shared_value() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in mali_ref::on_disk("deqp_snsi_") {
        let r = mali_ref::Reference::load(&name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the glsl_ir.rs grafts site:\n{}", bad.join("\n"));
}

/// A `deqp_snsi_*` reference that [`LOWERED`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes("deqp_snsi_", LOWERED, &[], path_differences, mali_ref::outcome);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
