// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex mediump kernels of vectors and of computed operands (`exp`,
//! `log` and `tan` of a vec3 or vec4, and dEQP-GLES2 random programs whose
//! `exp2`, `log`, `sin` and `tan` take a computed vector) on the Mali's
//! shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The programs are the `deqp_vskern2_*`
//! references (tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's
//! words). The fragment shader of every pair is the colour pass-through,
//! so the vertex words are what the compare is about.
//!
//! Mesa keeps `fexp2`, `flog2`, `fsin` and `fcos` fp32 kernels: a mediump
//! operand is widened before each kernel (`f2f32`) and the result narrowed
//! after it (`f2f16`); the 16-bit operations around the kernels are joined
//! in pairs (`nir_lower_alu_width` leaves a vec3 a pair and a lone lane).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the product refuses the program at the gap it names
//!   (`mali_ref::refusal_change`: a gap that closes or moves is printed,
//!   not a failure); the path refuses it at a step of its own, or, when it
//!   compiles the program, gives Mesa's words.
//!
//! Every `deqp_vskern2_*` reference on disk is in one of the two lists.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_vskern
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The product's gap of the program still refused (the old vertex walk's
/// kernel checks).
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* exponential.{exp,log}.mediump_{vec3,vec4}_vertex */
    "deqp_vskern2_exp_vec3",
    "deqp_vskern2_exp_vec4",
    "deqp_vskern2_log_vec3",
    "deqp_vskern2_log_vec4",
    /* angle_and_trigonometry.tan.mediump_vec4_vertex */
    "deqp_vskern2_tan_mediump_vec4",
    /* random programs: exp2, log, log2 and sqrt of computed vectors */
    "deqp_vskern2_rnd_exp10",
    "deqp_vskern2_rnd_exp17",
    "deqp_vskern2_rnd_exp52",
    "deqp_vskern2_rnd_exp86",
    /* tan(sin(a)) of a constant global, then tan of its swizzle */
    "deqp_vskern2_rnd_trig86",
];

/// The programs still refused, each with the product's gap; the path's
/// own step, when the test was written, in the comment.
const REFUSED: &[(&str, &str)] = &[
    /* `v_color = tan(exp2(a.abgr).wzyx)` of a uniform `a`: the varying is
     * the same at every vertex, so Mesa's nir_opt_varyings makes the
     * fragment shader's load flat (`LD_VAR_BUF_IMM ... src_flat32`). The
     * path builds that program, and refuses it in the product on the
     * record's flag: "the product's shader NIR program: a flat varying
     * (the frame's provoking-vertex rule)" (snir/product.rs
     * `fragment_code`). The kernels themselves are not what stops it */
    ("deqp_vskern2_rnd_all67", ARITH),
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
fn every_reference_has_an_outcome_here() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("deqp_vskern2_"))
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        LOWERED.iter().map(|n| n.to_string()).chain(REFUSED.iter().map(|(n, _)| n.to_string())).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_vskern2_* reference is in no list, or a listed one is not on disk");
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
        if let Some(m) = mali_ref::refusal_change(name, gap) {
            bad.push(m);
        }
        match path_differences(name) {
            Err(e) => println!("{name}: the path refuses: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
