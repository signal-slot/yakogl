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
//! - [`REFUSED`]: the path compiles the program to Mesa's words, but the
//!   product does not ask it: the stage's compile, which the old path
//!   refuses, leaves the stage to the link only when the classifier
//!   (`nir::scope::owns`, through `snir::product::owns_alone`) keeps the
//!   stage alone, and the classifier refuses it (the reason). The product
//!   stays at the old path's gap, or gives Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsi
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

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
];

/// The old path's gaps of the programs the product still refuses.
const PRECISION_UNKNOWN: &str = "a value whose precision class the front end does not know";

/// A program the path compiles to Mesa's words and the product does not
/// ask it for: its name, the stage the classifier refuses alone, the
/// classifier's refusal when the test was written (the reason), and the
/// product's gap (the old path's).
struct Refused {
    name: &'static str,
    stage: u32,
    reason: &'static str,
    product: &'static str,
}

/// The fragment shader stage (`SHC_STAGE_FRAGMENT`).
const FRAGMENT: u32 = 1;

/// The programs the product still refuses, each with its reason.
const REFUSED: &[Refused] = &[
    /* the fragment shader alone: the classifier finds a value the front
     * end left of unknown precision (the old path refuses the same value,
     * PrecisionUnknown); in the program the path takes it (Mesa's words) */
    Refused {
        name: "deqp_snsi_trigf51",
        stage: FRAGMENT,
        reason: "a value of unknown precision (Prec::Unknown)",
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

/// The classifier's verdict on stage `stage` of `glsl` alone: its
/// refusal's text, or None when it keeps the stage.
fn classifier_refusal(stage: u32, glsl: &str) -> Option<String> {
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let l = match yakogl::shaderc::online::codegen::lower_source_nir(stage, glsl.as_bytes(), &[], &a) {
        Ok(l) => l,
        Err(_) => return Some("the front end refuses the stage".to_string()),
    };
    yakogl::shaderc::online::nir::scope::owns(&l.module, &|_: &str| false).err().map(|e| format!("{e:?}"))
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
fn each_refused_pair_is_mesa_s_words_on_the_path_and_stays_at_its_gap_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        if let Some(m) = mali_ref::refusal_change(name, r.product) {
            bad.push(m);
        }
        let src = mali_ref::Reference::load(name);
        let glsl = if r.stage == FRAGMENT { &src.fs } else { &src.vs };
        match classifier_refusal(r.stage, glsl) {
            Some(e) if e.contains(r.reason) => println!("{name}: the classifier refuses the stage alone: {e}"),
            Some(e) => {
                println!("{name}: the classifier refuses the stage alone at another site than {:?}: {e}", r.reason)
            }
            None => {
                println!("{name}: the classifier keeps the stage alone now; move it to LOWERED if the product matches")
            }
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

/// The tables name every `deqp_snsi_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsi_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_snsi_* reference once");
}
