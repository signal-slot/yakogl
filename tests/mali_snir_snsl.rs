// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsl_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/ and
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snsite-l measured the path refusing each of them at
//! from_ir/aggregates.rs (`holders`), "a structure with a mediump or lowp
//! float member". The ten dEQP-GLES2 `shaders.struct.local.*` programs
//! needed four things the translation did not build:
//!
//! - A structure is never stored at 16 bits (`can_lower_type`,
//!   lower_precision.cpp:153-182): its slots are 32-bit whatever its
//!   members' qualifiers (aggregates.rs `in_structure`, precision.rs
//!   `local_bits`), a mediump member's read in a lowered tree converted
//!   where it is read (`f2fmp`) and a lowered tree stored to it converted
//!   back. A constructor of mediump values is then no special case.
//! - GLSL assigns a constructor's `record_ctor` after every argument is
//!   made (`process_parameters`, then emit_inline_record_constructor):
//!   a field's store waits for the constructor's last store when another
//!   variable's store stands between (aggregates.rs
//!   `record_ctor_fields`, `Chain::CtorLater`), so the statements of a
//!   later vector argument come first. An argument that is a structure's
//!   own constructor (`S(x, T(p, q), c)`) fills a `record_ctor` of its
//!   own, copied into the field in its turn (`ctor_fields`).
//! - A structure's `==` is `logic_and` of each field's `all_equal`, its
//!   `!=` `logic_or` of each field's `any_nequal`, a structure field's
//!   compares joined among themselves first (`do_comparison`,
//!   ast_to_hir.cpp:1158-1226); the front end folds the leaves flat and
//!   makes `!=` the `Bnot` of `==` (int_bool.rs `structure_and`,
//!   `structure_ne`, `Tx::structure_join`).
//! - Each field's compare is a tree of the field's own precision
//!   (lower_precision.cpp:361-369), recorded in Mesa's classes
//!   (lower.rs `leaf_compare_class`), so two mediump floats compare at 16
//!   bits.
//!
//! [`LOWERED`]: the path compiles the program to Mesa's words (a kept
//! loop's pass counter, the path's one deliberate deviation, left out:
//! `mali_ref::differences_but_cap`), and the product (the GL core's
//! compile and link, `mali_ref::outcome`) is byte-equal to the reference
//! in every region, the FAU words included. No reference stays refused.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsl
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal of the site these references were made for.
const SITE: &str = "a structure with a mediump or lowp float member";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snsl_arrmem_fs",
    "deqp_snsl_basiceq_fs",
    "deqp_snsl_basiceq_vs",
    "deqp_snsl_basicne_fs",
    "deqp_snsl_loopasg_fs",
    "deqp_snsl_nestcond_fs",
    "deqp_snsl_nestdynloop_fs",
    "deqp_snsl_nesteq_vs",
    "deqp_snsl_nestne_fs",
    "deqp_snsl_structarrdyn_fs",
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
/// words, which the product's record fills after the path, and the kept
/// loops' pass counter.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences_but_cap(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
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
/// structure with a mediump or lowp float member.
#[test]
fn no_reference_is_refused_as_a_structure_with_a_mediump_member() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the aggregates.rs structure site:\n{}", bad.join("\n"));
}

/// The table names every `deqp_snsl_*` reference on disk, once.
#[test]
fn the_table_names_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsl_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = LOWERED.iter().map(|s| s.to_string()).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED names each deqp_snsl_* reference once");
}
