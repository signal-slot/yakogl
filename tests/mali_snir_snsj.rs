// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsj_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snsite-j measured the path refusing each of them at from_ir/glsl_ir.rs
//! `grafts` ("a grafted right-hand side with a shared value or a matrix
//! product"): a local read once whose right-hand side reads the read of
//! an earlier grafted local (`float k = l; float c = k;`, `int e = f;
//! float b = float(e);`). GLSL's opt_tree_grafting grafts both, the inner
//! one into the outer (opt_tree_grafting.cpp:384-398). Since 8c94fea12 `grafts`
//! records such a read as nested in the outer graft (`Tx::nested`, at
//! most `MAX_NEST` levels) and the walk makes it with the outer
//! right-hand side, so the site is lowered for all ten
//! ([`no_reference_is_refused_as_a_grafted_right_hand_side`]).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the product still refuses the program at the gap it
//!   names, past this site, for the reason given. The path compiles the
//!   whole program to Mesa's words or refuses it at a later site of its
//!   own, never this one.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsj
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, scope, PassError};

/// The refusal of the site these references were made for.
const SITE: &str = "a grafted right-hand side with a shared value or a matrix product";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snsj_basic95",
    "deqp_snsj_bec95",
    "deqp_snsj_exp0",
    "deqp_snsj_exp36",
    "deqp_snsj_exp40",
    "deqp_snsj_exp74",
    "deqp_snsj_expv0",
    "deqp_snsj_sconv10",
    "deqp_snsj_trigv51",
];

/// The product's gap (the old walk's) of the program it still refuses.
const PRECISION_UNKNOWN: &str = "a value whose precision class the front end does not know";

/// A program the product still refuses past this site: its name, the
/// refusal that keeps the path from the program (the stage-alone
/// classifier's, `scope::owns`, when the test was written), and the
/// product's gap.
struct Refused {
    name: &'static str,
    path: &'static str,
    product: &'static str,
}

/// The programs the product still refuses, each past this site.
const REFUSED: &[Refused] = &[
    /* The path compiles the whole program to Mesa's words
     * (product::compile_program), but the old walk refuses the fragment
     * shader and the stage-alone classifier does not keep it for the
     * link: the front end's precision table gives the operand of asin
     * (`gl_FragColor - vec4(c, -8, b, a)`, a mediump Fadd of a highp
     * constant tree and a vector with a constant int's float) no class
     * (Prec::Unknown), which scope::owns refuses. */
    Refused {
        name: "deqp_snsj_trig51",
        path: "a value of unknown precision (Prec::Unknown)",
        product: PRECISION_UNKNOWN,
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
fn each_refused_pair_stays_at_a_gap_past_this_site() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        if let Some(m) = mali_ref::refusal_change(name, r.product) {
            bad.push(m);
        }
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
            Err(e) if e.contains(SITE) => bad.push(format!("{name}: the path refuses at this site again: {e}")),
            Err(e) => println!("{name}: the path refuses: {e}"),
        }
        let r_ = mali_ref::Reference::load(name);
        let both = owns_alone(yakogl::shaderc::SHC_STAGE_VERTEX, &r_.vs)
            .and_then(|()| owns_alone(yakogl::shaderc::SHC_STAGE_FRAGMENT, &r_.fs));
        match both {
            Err(e) if e.contains(r.path) => println!("{name}: the classifier refuses a stage alone: {e}"),
            Err(e) => println!("{name}: the classifier refuses at another site than {:?}: {e}", r.path),
            Ok(()) => println!("{name}: the classifier keeps both stages now; see whether it moves to LOWERED"),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The stage-alone classifier's verdict (scope::owns, as
/// product::owns_alone asks it) on `src` of stage `stage`.
fn owns_alone(stage: u32, src: &str) -> Result<(), String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let l = yakogl::shaderc::online::codegen::lower_source_nir(stage, src.as_bytes(), &[], &a)
        .map_err(|_| "the front end refuses the stage".to_string())?;
    /* no program of REFUSED declares a uniform, so no name is a mediump
     * or lowp one */
    scope::owns(&l.module, &|_: &str| false).map_err(|e| format!("{e:?}"))
}

/// The site stays lowered: no reference is refused as a grafted
/// right-hand side with a shared value or a matrix product.
#[test]
fn no_reference_is_refused_as_a_grafted_right_hand_side() {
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
    assert!(bad.is_empty(), "refused at the glsl_ir.rs grafts site:\n{}", bad.join("\n"));
}

/// The tables name every `deqp_snsj_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsj_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_snsj_* reference once");
}
