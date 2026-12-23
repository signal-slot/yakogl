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
//! - [`DIFFERS`]: the path compiles the program, but not to Mesa's words;
//!   the comment says where the words part.
//! - [`REFUSED`]: the path refuses the program at a step after the
//!   parameter's copy, whose text each entry names. The second field is
//!   the product's gap, or None when the product (the old walk) already
//!   gives Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snmp
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, scope, PassError};

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &["deqp_snmp_float_mat2_fs", "deqp_snmp_float_mat2_vs"];

/// The programs the path compiles to other words than Mesa's, each with
/// where they part.
const DIFFERS: &[(&str, &str)] = &[
    /* the 16-bit conversion (`V2F32_TO_V2F16`) of the parameter's next
     * column pair comes before the first `FADD.v2f16` of the sum; Mesa
     * converts each pair just before the sum reads it */
    ("deqp_snmp_float_mat3_fs", "fs.fragment"),
    /* the same order of conversions and sums, column by column */
    ("deqp_snmp_float_mat4_vs", "vs.varying"),
];

/// The front end's record of a call whose function returns a matrix
/// (lower.rs `inline_body`, `UserCall::refused`), which from_ir/
/// user_calls.rs refuses by name.
const MATRIX_RESULT: &str = "a function that returns a matrix, a structure or an array (not built)";
/// The product's gap (the old walk's).
const CONST_PRODUCT: &str = "a constant product in a shape Mesa's algebraic rules move or fold";

/// The programs the path still refuses: the path's refusal, then the
/// product's gap (None: the product gives Mesa's words).
const REFUSED: &[(&str, &str, Option<&str>)] = &[
    /* `mat2 func(mat2 a) { return -2.0*a; }`: Mesa's `return_tmp` and
     * `func_retval` of the matrix type, stored column by column; the
     * front end returns the columns' values bare */
    ("deqp_snmp_mat2_fs", MATRIX_RESULT, None),
    ("deqp_snmp_mat2_vs", MATRIX_RESULT, None),
    ("deqp_snmp_mat3_fs", MATRIX_RESULT, Some(CONST_PRODUCT)),
    ("deqp_snmp_mat3_vs", MATRIX_RESULT, Some(CONST_PRODUCT)),
    ("deqp_snmp_mat4_fs", MATRIX_RESULT, None),
    ("deqp_snmp_mat4_vs", MATRIX_RESULT, Some(CONST_PRODUCT)),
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

/// Every reference of the file.
fn every_name() -> impl Iterator<Item = &'static str> {
    LOWERED.iter().copied().chain(DIFFERS.iter().map(|r| r.0)).chain(REFUSED.iter().map(|r| r.0))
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

#[test]
fn each_differing_pair_compiles_on_the_path_and_parts_where_named() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, region) in DIFFERS {
        match path_differences(name) {
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) if d.iter().all(|x| x.starts_with(region)) => {}
            Ok(d) => bad.push(format!("{name}: the path differs outside {region}:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_refused_pair_stays_at_its_step_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, step, gap) in REFUSED {
        match gap {
            Some(gap) => {
                if let Some(m) = mali_ref::refusal_change(name, gap) {
                    bad.push(m);
                }
            }
            None => mali_ref::assert_matches(name),
        }
        match path_differences(name) {
            Err(e) if e.contains(step) => {}
            Err(e) => println!("{name}: the path refuses at another step than {step:?}: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The classifier takes every stage of every reference: none is refused
/// as a local of several slots, nor at any other condition of
/// `scope::owns` (the path refuses the ones it still refuses later, at a
/// step of its own).
#[test]
fn no_reference_is_refused_as_a_local_of_several_slots() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.starts_with(scope::PASS) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused by the classifier:\n{}", bad.join("\n"));
}

/// Every `deqp_snmp_*` reference on disk is in one of the tables.
#[test]
fn every_snmp_reference_is_in_a_table() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut missing = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let f = e.expect("a directory entry").file_name().into_string().expect("a UTF-8 file name");
        if let Some(name) = f.strip_suffix(".expect.json").filter(|n| n.starts_with("deqp_snmp_")) {
            if !every_name().any(|n| n == name) {
                missing.push(name.to_string());
            }
        }
    }
    assert!(missing.is_empty(), "deqp_snmp_* references in no table: {missing:?}");
}
