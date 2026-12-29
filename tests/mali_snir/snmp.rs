// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! By-value matrix parameters of inlined user calls (the `deqp_snmp_*`
//! references, tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's
//! words; dEQP-GLES2.functional.shaders.functions.datatypes, issue
//! #25304) on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! Each reference passes a matrix varying or attribute to an `in` matrix
//! parameter: `float func(matN a)` or `matN func(matN a)`. snloc-rest-scan
//! found the classifier (scope.rs) refusing them as "a local of several
//! slots". glsl_to_nir makes the parameter one variable `param` and
//! `nir_copy_deref(param, in0)`, and the translation now builds that copy
//! (src/shaderc/online/nir/from_ir/matrix_params.rs, `CallParam::Matrix`
//! in from_ir/user_calls.rs `expand`). The classifier takes every stage
//! of every reference
//! ([`no_reference_is_refused_as_a_local_of_several_slots`]).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::assert_matches`)
//!   is byte-equal to the reference in every region.
//! - every other `deqp_snmp_*` reference: Mesa's words or a refusal as a
//!   gap, on the path and in the product (`mali_ref::unlisted_changes`,
//!   which prints it).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snmp
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::{product, scope};

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snmp_float_mat2_fs",
    "deqp_snmp_float_mat2_vs",
    "deqp_snmp_float_mat3_fs",
    "deqp_snmp_float_mat4_vs",
    "deqp_snmp_mat2_fs",
    "deqp_snmp_mat2_vs",
    "deqp_snmp_mat3_fs",
    "deqp_snmp_mat3_vs",
    "deqp_snmp_mat4_fs",
    "deqp_snmp_mat4_vs",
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
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) => assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  ")),
            Err(e) => panic!("{name}: the path refuses: {e}"),
        }
        mali_ref::assert_matches(name);
    }
}

/// The classifier takes every stage of every reference: none is refused
/// as a local of several slots, nor at any other condition of
/// `scope::owns` (the path refuses the ones it still refuses later, at a
/// step of its own).
#[test]
fn no_reference_is_refused_as_a_local_of_several_slots() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in mali_ref::on_disk("deqp_snmp_") {
        let r = mali_ref::Reference::load(&name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.starts_with(scope::PASS) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused by the classifier:\n{}", bad.join("\n"));
}

/// A `deqp_snmp_*` reference that [`LOWERED`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes("deqp_snmp_", LOWERED, &[], path_differences, mali_ref::outcome);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
