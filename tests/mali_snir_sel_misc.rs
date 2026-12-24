// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The OK3572-C dEQP-GLES2 programs of gles2-triage O13 (C-SNIR-SEL-MISC,
//! plan #494, issues #27010 and #11251) on the Mali's shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/mali/snir/,
//! docs/notes/mali-shader-nir.md).
//!
//! At origin/main 5e05e7b79 (gles2-triage) and 6f0248aaf the path refused
//! each of them before any word, at one of three sites:
//!
//! - `opt_vectorize` (bi_optimize_late), "arithmetic other than +, -, *
//!   ..." (`MaliError::Arithmetic`): pan_nir_lower_bool_to_bitsize turns
//!   each 1-bit compare into its `_pan` form in place, and
//!   nir_opt_vectorize rebuilds two 16-bit `flt_pan` lanes as one pair
//!   with the builder, which refused an opcode outside `REACHABLE`. Now
//!   tools/mali/snir_ops.txt names every opcode that pass makes, and the
//!   generated tables (nir/opcodes.rs, snir/rules_bifrost.rs) follow.
//!   Cases: `shaders.operator.sequence.side_effects.{highp,mediump,lowp}_vec4_ivec4_bvec4_fragment`.
//! - `bi_emit_alu: inot` of one 16-bit lane (a mediump `!c` read as an
//!   int): now the row `LSHIFT_OR.v2i16 #0, a.not, #0`
//!   (bifrost_compile.c:3387-3388; emit.rs `NIR_ROWS`, snir/rows.rs),
//!   drawn by `deqp_snir_selmisc_inot16` in snir/select_alu_tests.rs.
//!   Case: `shaders.random.all_features.fragment.71`.
//! - glsl.rs `rebalance`, "three or more additions or multiplications in
//!   a chain" (`MaliError::Rebalance`): every integer `iadd` or `imul`
//!   chain of three was refused, because `Tree::dsw` builds float trees
//!   only. Now a chain that GLSL's `is_reduction` (opt_rebalance_tree.cpp:
//!   201-257) finds is no reduction (a second constant, an expression of
//!   another operation or width) is left as GLSL leaves it
//!   (`Tree::int_reduction`); an integer reduction of three or more is
//!   still refused. Cases: `shaders.random.all_features.{fragment.93,
//!   vertex.13, vertex.93}`, and `fragment.22`, which then stops at the
//!   next site below.
//!
//! The three sites stopped other programs of the harvest too
//! (tools/mali/snir_deqp.py over every program, before and after this
//! change, with Mesa's words of the programs that moved): each that the
//! path now selects gives Mesa's words.
//!
//! `all_features.fragment.5` (snir-allf5-precision) compiled after this
//! item's sites with one word apart: it added the constant -4.5 to an fp16
//! pair (`FADD_IMM.v2f16`) before `F16_TO_F32`, where Mesa widens first
//! and adds at fp32 (`FADD_IMM.f32 -4.5`). The add is a root inside the
//! coordinate of `texture2DProj(a, C + b + atan(..) - vec3(..))`, an
//! argument of a built-in call whose result is mediump: Mesa's
//! `find_precision_visitor` lowers such an argument only when it is a root
//! itself, inlines the call and does not visit below it
//! (lower_precision.cpp:859-893), so `C + b + atan(..)` stays at 32 bits
//! (precision.rs `Precs::mesa_instr`, the shader NIR path's
//! `Module::mesa_prec`). It is pinned with the equal programs.
//!
//! The programs that are now Mesa's words in both stages are pinned on the
//! path and in the product (the GL core's compile and link under
//! `mali-shader-nir`, `mali_ref::outcome`). [`the_rest_pass_this_item_s_sites`]
//! holds only that the others stop at none of the three sites; at this
//! commit:
//!
//! | reference | case | next stop |
//! |---|---|---|
//! | allf_f22 | shaders.random.all_features.fragment.22 | glsl_to_nir: a grafted local read by a matrix product |
//!
//! `uniform_api.random.{4,60,80}` (the selection's "a uniform other than a
//! float, vec2, vec3, vec4 or mat4") are the uniform layout's (snir-ubo,
//! tests/mali_snir_ubo.rs), not this file's.
//!
//! The references `deqp_snir_selmisc_<name>` (tools/mali/testdata/, Mesa
//! 26.2.1's G610 drm-shim, `--uniform-values`) were drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_selmisc_<name> --instrument shim`
//! from the sources of each case in the program set of
//! tools/cts/deqp-es2-programs.sh (`allf_f5` through tools/mali/corpus_diff.py's
//! ref stage, the same draw); `inot16` is a pair of ours.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sel_misc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs that are Mesa's words in both stages.
const EQUAL: &[&str] = &[
    "deqp_snir_selmisc_seq_side_hp",
    "deqp_snir_selmisc_seq_side_mp",
    "deqp_snir_selmisc_seq_side_lp",
    "deqp_snir_selmisc_allf_f71",
    "deqp_snir_selmisc_allf_f93",
    "deqp_snir_selmisc_allf_v13",
    "deqp_snir_selmisc_allf_v93",
    "deqp_snir_selmisc_inot16",
    /* random.all_features.fragment.5: tests/mali_snir_stmt_misc.rs's
     * reference deqp_snir_stmisc_c82bb72fd717c223 (its later stop there
     * was `bi_emit_alu: inot`), moved here; Mesa's words since
     * snir-allf5-precision (this file's head) */
    "deqp_snir_selmisc_allf_f5",
];

/// The other programs (this file's head).
const REST: &[&str] = &["deqp_snir_selmisc_allf_f22"];

/// The refusal texts of the three sites at 6f0248aaf.
const SITES: &[&str] = &[
    "arithmetic other than +, -, * and a dot or matrix product",
    "bi_emit_alu: inot",
    "three or more additions or multiplications in a chain",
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
        Err(PassError::Mali(e)) => return Err(e.message().to_string()),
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The path's words against Mesa's; the path's program carries no uniform
/// values (`uniforms` empty), so its FAU words are the product's to check.
#[test]
fn the_equal_programs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    for name in EQUAL {
        let r = mali_ref::Reference::load(name);
        let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the path refuses: {e}"));
        let d: Vec<String> =
            mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
        assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
    }
}

#[test]
fn the_equal_programs_are_mesa_s_words_in_the_product() {
    let _one = serial();
    for name in EQUAL {
        match mali_ref::outcome(name) {
            Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
            Err(e) => panic!("{name}: the product refuses: {e}"),
        }
    }
}

/// None of the other programs stops at this item's sites; where one
/// compiles, its first differing word is printed.
#[test]
fn the_rest_pass_this_item_s_sites() {
    let _one = serial();
    for name in REST {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                println!("{name}: compiles; {}", d.first().map_or("Mesa's words", String::as_str));
            }
            Err(e) => {
                assert!(!SITES.iter().any(|s| e.contains(s)), "{name}: still stops at this item's site: {e}");
                println!("{name}: {e}");
            }
        }
    }
}

/// Every reference of the prefix is in one list.
#[test]
fn every_reference_is_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    for e in std::fs::read_dir(&dir).expect("tools/mali/testdata") {
        let f = e.expect("an entry").file_name().into_string().expect("a UTF-8 name");
        if let Some(n) = f.strip_suffix(".expect.json").filter(|n| n.starts_with("deqp_snir_selmisc_")) {
            assert!(EQUAL.contains(&n) || REST.contains(&n), "{n}: in no list");
        }
    }
}
