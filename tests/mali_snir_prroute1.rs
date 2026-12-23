// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Contract C-PR1 of product-route-find (plan #494, gles2-triage O15,
//! C-PRODUCT-ROUTE): the programs the shader NIR measure
//! (tools/mali/snir_deqp.py) lowered fully while the Mali product
//! (feature `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md)
//! declined them, because the stage-alone classifier (`nir::scope::owns`,
//! asked by `snir::product::owns_alone` from `mali::compile_linked_blocks`)
//! read the old walk's precision table. That table records no class
//! (`Prec::Unknown`) for a rounding Mesa's NIR folds itself (the argument
//! of a mediump asin, acos or pow not known to vary, lower.rs
//! `full_width_args`), so `owns_alone` was false and the old refusal
//! stood. The measure applied Mesa's classes (`from_ir::mesa_classes`)
//! before the classifier, so it did not see this. 40f533d53 made the
//! classifier read Mesa's classes, and the product build (`mali-shader-nir`
//! without `host-test`) now has `mesa_classes` too.
//!
//! [`PRR1`] holds the 18 programs of the 17 cases, each with its reference
//! `tools/mali/testdata/deqp_snir_prr1_<name>`: the dEQP program (its key,
//! the first 16 hex digits of sha256 of vs\0fs, beside it) and Mesa
//! 26.2.1's words for it, drawn by `tools/mali/deqp_ref.sh --instrument
//! shim`. For each program:
//!
//! - the classifier keeps both stages alone (`product::owns_alone`, in the
//!   product's 4 MiB of scratch), while the old walk's table of the stage
//!   it declined still records a value of unknown precision, so the pin
//!   holds the condition that declined it;
//! - the path (`product::compile_program`) gives Mesa's words in every
//!   region but the FAU words (the record's, made after the path);
//! - the product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_prroute1
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ir::{Prec, ValueId};
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// One program of C-PR1: the dEQP case (dEQP-GLES2.functional.shaders.
/// <case>), the reference's name after `deqp_snir_prr1_`, and the stage
/// the classifier declined on the old walk's table.
struct Prr1 {
    case: &'static str,
    name: &'static str,
    declined: u32,
}

const fn vs(case: &'static str, name: &'static str) -> Prr1 {
    Prr1 { case, name, declined: SHC_STAGE_VERTEX }
}

const fn fs(case: &'static str, name: &'static str) -> Prr1 {
    Prr1 { case, name, declined: SHC_STAGE_FRAGMENT }
}

/// The programs of C-PR1; the program key in the comment.
const PRR1: &[Prr1] = &[
    /* c8d01c0e403641e8: the case's first program (the shared b) */
    vs("invariance.lowp.common_subexpression_2", "invariance_lowp_cse2_0"),
    /* 9410d09ebb84f677: its second (deqp_cfinv_i3_1's pair) */
    vs("invariance.lowp.common_subexpression_2", "invariance_lowp_cse2_1"),
    /* be2baf4a3c7d8a09 */
    fs("random.all_features.fragment.48", "all_features_fragment_48"),
    /* 20fbdfe1843c1bc7 */
    fs("random.trigonometric.fragment.3", "trigonometric_fragment_3"),
    /* 822d77586f03705a */
    fs("random.trigonometric.fragment.5", "trigonometric_fragment_5"),
    /* e4c5df6f36ba67cf */
    fs("random.trigonometric.fragment.26", "trigonometric_fragment_26"),
    /* 770d3f23ca85471b */
    fs("random.trigonometric.fragment.28", "trigonometric_fragment_28"),
    /* f1dc19f45dceb376 */
    fs("random.trigonometric.fragment.32", "trigonometric_fragment_32"),
    /* 9b1e51048143835f */
    fs("random.trigonometric.fragment.42", "trigonometric_fragment_42"),
    /* 6d8d82c17da17f53 */
    fs("random.trigonometric.fragment.51", "trigonometric_fragment_51"),
    /* 075f9e76576dc4c7 */
    fs("random.trigonometric.fragment.61", "trigonometric_fragment_61"),
    /* ccd8040d5cc5e83e */
    fs("random.trigonometric.fragment.64", "trigonometric_fragment_64"),
    /* fe7c12c56e98f5b1 */
    fs("random.trigonometric.fragment.74", "trigonometric_fragment_74"),
    /* 26d6c5dac01d7c93 */
    fs("random.trigonometric.fragment.93", "trigonometric_fragment_93"),
    /* 1a40fa2b330963dd */
    vs("random.trigonometric.vertex.26", "trigonometric_vertex_26"),
    /* ad176e2850db053a */
    vs("random.trigonometric.vertex.28", "trigonometric_vertex_28"),
    /* d4fd4c495410664c */
    vs("random.trigonometric.vertex.64", "trigonometric_vertex_64"),
    /* 793e08d9bb1fc10c */
    vs("random.trigonometric.vertex.81", "trigonometric_vertex_81"),
];

/// The product's scratch for one stage's compile
/// (`store::SCRATCH_BYTES`).
const PRODUCT_SCRATCH: usize = 4 << 20;

fn reference(p: &Prr1) -> String {
    format!("deqp_snir_prr1_{}", p.name)
}

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; PRODUCT_SCRATCH];
    let a = Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    /* the uniform rows are the record's, like the FAU words: none here */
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

/// The classifier's verdict on stage `stage` of `src`, as the product
/// asks it.
fn owns_alone(stage: u32, src: &str) -> bool {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; PRODUCT_SCRATCH];
    let a = Arena::new(&mut buf);
    product::owns_alone(stage, src.as_bytes(), &a)
}

/// Whether the old walk's precision table of stage `stage` of `src` (the
/// front end's, before Mesa's classes) records a value of unknown
/// precision.
fn old_table_has_unknown(stage: u32, src: &str) -> Result<bool, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = Arena::new(&mut buf);
    let l = yakogl::shaderc::online::codegen::lower_source_nir(stage, src.as_bytes(), &[], &a)
        .map_err(|_| "the front end refuses the stage".to_string())?;
    let m = &l.module;
    Ok((0..m.instrs.len()).any(|i| m.prec_of(ValueId(i as u32)) == Prec::Unknown))
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn the_classifier_keeps_both_stages_where_the_old_table_has_no_class() {
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR1 {
        let r = mali_ref::Reference::load(&reference(p));
        let declined = if p.declined == SHC_STAGE_VERTEX { &r.vs } else { &r.fs };
        match old_table_has_unknown(p.declined, declined) {
            Ok(true) => {}
            Ok(false) => bad.push(format!(
                "{} ({}): the old table of the declined stage has no Prec::Unknown value any more; \
                 the pin no longer holds C-PR1's condition",
                p.case, p.name
            )),
            Err(e) => bad.push(format!("{} ({}): {e}", p.case, p.name)),
        }
        for (stage, src, which) in [(SHC_STAGE_VERTEX, &r.vs, "vertex"), (SHC_STAGE_FRAGMENT, &r.fs, "fragment")] {
            if !owns_alone(stage, src) {
                bad.push(format!("{} ({}): the classifier declines the {which} shader", p.case, p.name));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_prr1_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR1 {
        let name = reference(p);
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path) */
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{} ({name}): the path differs:\n  {}", p.case, d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{} ({name}): the path refuses: {e}", p.case)),
        }
        match mali_ref::outcome(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{} ({name}): the product differs:\n  {}", p.case, d.join("\n  "))),
            Err(e) => bad.push(format!("{} ({name}): the product refuses: {e}", p.case)),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The table names every `deqp_snir_prr1_*` reference on disk, once.
#[test]
fn the_table_names_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snir_prr1_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = PRR1.iter().map(reference).collect();
    named.sort();
    assert_eq!(named, on_disk, "PRR1 names each deqp_snir_prr1_* reference once");
}
