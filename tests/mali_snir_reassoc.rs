// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GLSL's `reassociate_constant` forms of plan #494's gles2-triage group O3
//! (C-REASSOC) on the Mali shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251, docs/notes/mali-shader-nir.md):
//! the OK3572-C dEQP-GLES2 `shaders.random` cases the path refused at
//! origin/main 5e05e7b79 in nir/glsl_const.rs (`reassociation`) and
//! nir/from_ir/reassoc.rs. Plan #494 item snir-reassoc.
//!
//! - A sum or product of two constant operands, a literal and a tree of the
//!   same operation with a literal in it (`(vec4(..) * p) * vec4(..)` of
//!   `const vec4 p`): GLSL moves nothing there (opt_algebraic.cpp:266-283)
//!   and Mesa 26.2.1's do_common_optimization folds no constant before
//!   do_algebraic, so NIR folds the tree in the source's order.
//!   glsl_const.rs `reassociated` makes the tree the literal of NIR's value
//!   (`stepped`: fp16 steps in a lowered tree), and `glsl::passes_nir` has
//!   nothing left to move.
//! - A constant expression that is no literal, beside a tree whose constant
//!   GLSL's walk meets is a `const` variable's read
//!   (random.all_features.vertex.14): the read is made its literal first,
//!   so the outer operand is made its value as beside a literal.
//! - A lane or lanes read out of a wider value (`(a + b).z`) is a swizzle
//!   in GLSL's tree, where `reassociate_constant`'s walk ends
//!   (from_ir/reassoc.rs `Walk::node`); only a scalar read whole into a
//!   vector operation is a change of width GLSL's `update_type` makes.
//! - An integer tree of identities round one leaf whose constant `1` the
//!   module shares as a wider literal (from_ir/reassoc.rs
//!   `identities_of_one_leaf`, random.exponential.fragment.43).
//!
//! Each entry is the dEQP pair as the boards' dEQP writes it (the host's
//! random shader generator built with the boards' FMA contraction,
//! tools/mali/selftest-host-rsg-fma.sh) with Mesa 26.2.1's words drawn by
//! `tools/mali/deqp_ref.sh --instrument shim` as
//! `tools/mali/testdata/deqp_snir_reassoc_*`. The path, reached through
//! `snir::product::compile_program`, must give those words byte for byte,
//! and so must the product. The FAU words are the product's record's, made
//! after the path, so the path's are not compared (as
//! tests/mali_snir_matop.rs).
//!
//! `random.all_features.fragment.6` of the group has no reference here: the
//! front end refuses its fragment shader (a texture look-up of a shape it
//! does not lower), and a committed pair whose stage the front end refuses
//! stops nir/from_ir_tests.rs `the_classifier_counts_the_committed_pairs`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_reassoc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

const PREFIX: &str = "deqp_snir_reassoc_";

/// The programs the path and the product compile to Mesa's words, without
/// the prefix (`rnd_<group>_<stage>_<seed>`: the case
/// `shaders.random.<group>.<stage>.<seed>`).
const EQUAL: &[&str] = &[
    "rnd_all_features_fragment_14",
    "rnd_all_features_fragment_28",
    "rnd_all_features_fragment_38",
    "rnd_all_features_fragment_45",
    "rnd_all_features_fragment_50",
    "rnd_all_features_fragment_55",
    "rnd_all_features_fragment_78",
    "rnd_all_features_fragment_80",
    "rnd_all_features_fragment_82",
    "rnd_all_features_vertex_14",
    "rnd_all_features_vertex_38",
    "rnd_all_features_vertex_5",
    "rnd_all_features_vertex_90",
    "rnd_basic_expression_combined_0",
    "rnd_basic_expression_combined_24",
    "rnd_basic_expression_combined_39",
    "rnd_basic_expression_combined_5",
    "rnd_basic_expression_fragment_24",
    "rnd_basic_expression_fragment_5",
    "rnd_comparison_ops_fragment_5",
    "rnd_conditionals_combined_88",
    "rnd_conditionals_combined_92",
    "rnd_conditionals_combined_94",
    "rnd_conditionals_fragment_88",
    "rnd_conditionals_vertex_43",
    "rnd_exponential_fragment_1",
    "rnd_exponential_fragment_43",
    "rnd_scalar_conversion_combined_5",
    "rnd_scalar_conversion_combined_63",
    "rnd_scalar_conversion_fragment_5",
];

/// The programs the path compiles to other words than Mesa's, each with
/// the region that differs first. None now: `rnd_all_features_fragment_80`
/// (the fp16 conversion of `float(int(r))` and its product with -0.25 in
/// another place than Mesa's around the inlined `atan` block) gives Mesa's
/// words at origin/main 115445207.
const DIFFERS: &[(&str, &str)] = &[];

/// The programs the path still refuses, each with its stop. None now:
/// `rnd_all_features_vertex_5` (stopped in the selection at a load_ubo of
/// 1, 8 or 64 bits) compiles to Mesa's words at origin/main 115445207
/// (the selection takes a 64-bit load_ubo since 9d7ff6e00).
const REFUSED: &[(&str, &str)] = &[];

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

/// The path's differences from Mesa's words, the FAU words left out.
fn path_differences(r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    mali_ref::differences(r, pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Every `deqp_snir_reassoc_*` reference is listed once.
#[test]
fn every_reference_is_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| Some(n.strip_prefix(PREFIX)?.strip_suffix(".expect.json")?.to_string()))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = EQUAL
        .iter()
        .copied()
        .chain(DIFFERS.iter().map(|(n, _)| *n))
        .chain(REFUSED.iter().map(|(n, _)| *n))
        .map(str::to_string)
        .collect();
    listed.sort();
    assert_eq!(listed, on_disk, "the lists and the references differ");
}

#[test]
fn equal_programs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for n in EQUAL {
        let name = format!("{PREFIX}{n}");
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
            Ok(pair) => {
                let d = path_differences(&r, &pair);
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn equal_programs_are_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for n in EQUAL {
        let name = format!("{PREFIX}{n}");
        match mali_ref::outcome(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn differing_programs_still_differ_where_named() {
    let _one = serial();
    for (n, region) in DIFFERS {
        let name = format!("{PREFIX}{n}");
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Err(e) => panic!("{name}: the path refuses: {e}"),
            Ok(pair) => {
                let d = path_differences(&r, &pair);
                assert!(!d.is_empty(), "{name} gives Mesa's words: move it to EQUAL");
                assert!(d[0].starts_with(region), "{name}: another difference first: {}", d[0]);
            }
        }
    }
}

#[test]
fn refused_programs_stop_by_name() {
    let _one = serial();
    for (n, stop) in REFUSED {
        let name = format!("{PREFIX}{n}");
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Err(e) => assert!(e.contains(stop), "{name}: another refusal: {e}"),
            Ok(_) => panic!("{name} compiles: list it as equal or with its new stop"),
        }
    }
}
