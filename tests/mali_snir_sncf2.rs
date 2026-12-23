// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The twelve `deqp_sncf2_*` references (sncf-refs2: the programs the
//! shader NIR path refused as "a folded constant read through a swizzle"
//! at 6ace852eb^, src/shaderc/online/nir/glsl_const.rs `swizzled_reads`)
//! on the Mali's shader NIR path (feature `mali-shader-nir`, issue
//! #11251, docs/notes/mali-shader-nir.md). The references are
//! tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's words drawn by
//! `tools/mali/deqp_ref.sh --instrument shim`; each program is a
//! random.all_features program of the dEQP-GLES2 harvest verbatim (the
//! case is named in each `.license`).
//!
//! sncf-lower took the swizzled read itself: none of the twelve stops there
//! now. Five of them then stopped at an unread compiler temporary (an
//! expression statement's constructor, `bvec3(1, ab < exp2(x), y);`) of a
//! tree with a built-in's call in it ("an assignment to a variable nothing
//! reads, of a call", from_ir/statements.rs `dropped`). GLSL inlines the
//! built-in's body as assignments to temporaries nothing else reads, and
//! its dead code removes them with the constructor's: the path drops such
//! a temporary's tree as it drops an r-value's (`builtin_tree`). A named
//! local of the source assigned a call stays refused.
//!
//! Three more (fragment 89, vertex 58 and 7) give Mesa's words since the
//! path's later work on main. Two (fragment 49 and 95) stopped at a swizzle
//! of a constant in a 16-bit tree (from_ir/precision.rs, item J2); since the
//! path reads that constant and then swizzles it, as Mesa's glsl_to_nir does
//! (tests/mali_snir_stmt_misc.rs), they give Mesa's words too. Fragment 71
//! stays refused at a mediump `!b` of one lane (`bi_emit_alu: inot`, 16
//! bits, one lane): selecting it (`LSHIFT_OR.v2i16 #0, a.not, #0`) gives
//! fragment 71 Mesa's words, but it also lets random.all_features.fragment.5
//! (deqp_snir_stmisc_c82bb72fd717c223, deqp_constres_nzb_allfeat_fragment_5)
//! through to other words than Mesa's: a mediump sum of a folded constant
//! and `atan`'s lanes that is read as a highp texture coordinate is added
//! in 16 bits and then converted, where Mesa converts `atan`'s lanes and
//! adds the constant in 32 bits (`FADD_IMM.f32`). The row waits for that.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the product refuses the program at the gap it names
//!   (`mali_ref::refusal_change`: a gap that closes or moves is printed,
//!   not a failure); the path refuses it at a later step of its own (named
//!   in the comment, when the test was written), never at the swizzled
//!   read, or, when it compiles the program, gives Mesa's words.
//!
//! Every `deqp_sncf2_*` reference on disk is in one of the two lists.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sncf2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* past the swizzled read since sncf-lower */
    "deqp_sncf2_af_fragment_46",
    "deqp_sncf2_af_vertex_45",
    "deqp_sncf2_af_vertex_55",
    "deqp_sncf2_af_vertex_88",
    /* an unread constructor temporary of a tree with a built-in's call
     * (exp2; log) */
    "deqp_sncf2_af_fragment_77",
    "deqp_sncf2_af_vertex_26",
    /* the integer sum or product GLSL's reassociate_constant reorders,
     * and the chain of three or more additions or multiplications: Mesa's
     * words since the path's later work */
    "deqp_sncf2_af_fragment_89",
    "deqp_sncf2_af_vertex_58",
    "deqp_sncf2_af_vertex_7",
    /* a swizzle of a constant in a 16-bit tree (item J2), read and then
     * swizzled */
    "deqp_sncf2_af_fragment_49",
    "deqp_sncf2_af_fragment_95",
];

/// The product's gap of the program still refused.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// The programs still refused, each with the product's gap; the path's
/// own step, when the test was written, in the comment.
const REFUSED: &[(&str, &str)] = &[
    /* the path: `bi_emit_alu: inot`, a mediump `!b` of one lane (past the
     * integer sum GLSL's reassociate_constant reorders); the row waits for
     * random.all_features.fragment.5's 16-bit sum before a texture
     * coordinate (this file's head) */
    ("deqp_sncf2_af_fragment_71", ARITH),
];

/// The refusal the references were drawn for: no program stops there.
const SITE: &str = "a folded constant read through a swizzle";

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
fn every_reference_has_an_outcome_here() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("deqp_sncf2_"))
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        LOWERED.iter().map(|n| n.to_string()).chain(REFUSED.iter().map(|(n, _)| n.to_string())).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_sncf2_* reference is in no list, or a listed one is not on disk");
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
fn each_refused_pair_goes_past_the_swizzled_read_and_stays_at_a_gap() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, gap) in REFUSED {
        if let Some(m) = mali_ref::refusal_change(name, gap) {
            bad.push(m);
        }
        match path_differences(name) {
            Err(e) if e.contains(SITE) => bad.push(format!("{name}: the path still refuses the swizzled read: {e}")),
            Err(e) => println!("{name}: the path refuses: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
