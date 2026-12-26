// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsx_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa's words) on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/nir/, issue #11251, docs/notes/mali-shader-nir.md).
//!
//! They are programs the path refused at a parameter's read of
//! src/shaderc/online/nir/from_ir/ (`NO_RECORD`, `FOLDED`). The light_*
//! programs copy an element of a structure uniform array whole at a
//! parameter's index (`Light light = u_lights[ndx];`): the selects'
//! compares share the parameter's one read (user_calls.rs
//! `index_compare`), and the copy is Mesa's split `copy_deref` of
//! `u_lights[ndx]` (aggregate_uniform.rs `uniform_copy`).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product is byte-equal to the reference in every region.
//! - [`REFUSED`]: the path refuses the program with the exact
//!   refusal text given here; the product refuses it at the gap it
//!   names, or, with no gap named, gives Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsx
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal the light*omni / light*dir programs had: a parameter's
/// read the record does not have (the parameter is the run-time index of
/// a uniform structure array whose element is copied whole).
const NO_RECORD: &str = "glsl_to_nir: a parameter's read the record does not have";

/// The refusal the same family had at a constant argument the front end
/// folded.
const FOLDED: &str = "glsl_to_nir: a parameter's read no operation takes (the front end folded a constant argument into its reader, or GLSL drops the expression; Mesa reads the parameter's variable)";

/// The programs the path compiles to Mesa's words, in the product too.
/// The qualification-order programs: the constant argument's literal is
/// read beside its parameter (user_calls.rs `Emit::operands`); the light_*
/// programs: see the header.
const LOWERED: &[&str] = &[
    "deqp_snsx_light_16dir_vs",
    "deqp_snsx_light_16omni_vs",
    "deqp_snsx_light_4dir_vs",
    "deqp_snsx_light_4omni_vs",
    "deqp_snsx_qual_param_precision_fs",
    "deqp_snsx_qual_param_precision_vs",
    "deqp_snsx_qual_storage_param_fs",
    "deqp_snsx_qual_storage_param_precision_vs",
    "deqp_snsx_qual_storage_param_vs",
    "deqp_snsx_qual_storage_precision_fs",
];

/// What the product (the GL core's compile and link) gives for a pair.
enum Product {
    /// Mesa's words, byte for byte. No pair is refused now (the qual_*
    /// and light_* pairs moved to LOWERED); kept for a pair the path
    /// refuses again.
    #[allow(dead_code)]
    Equal,
    /// It compiles the pair, but not to Mesa's words.
    #[allow(dead_code)]
    Differs,
}

/// A program the path still refuses: its name, the path's refusal text
/// now, and what the product gives.
struct Refused {
    name: &'static str,
    path: &'static str,
    product: Product,
}

/// The programs the path still refuses: none now.
const REFUSED: &[Refused] = &[];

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
fn each_refused_pair_stops_at_its_refusal_text() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match (&r.product, mali_ref::outcome(name)) {
            (Product::Equal, Ok(d)) if d.is_empty() => {}
            (Product::Equal, Ok(d)) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            (Product::Equal, Err(e)) => bad.push(format!("{name}: the product refuses: {e}")),
            (Product::Differs, Ok(d)) if !d.is_empty() => {}
            (Product::Differs, Ok(_)) => bad.push(format!("{name}: the product gives Mesa's words now; mark it Equal")),
            (Product::Differs, Err(e)) => bad.push(format!("{name}: the product refuses: {e}")),
        }
        match path_differences(name) {
            Err(e) if e == r.path => {}
            Err(e) => bad.push(format!("{name}: the path refuses with another text than {:?}: {e}", r.path)),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays pinned: LOWERED pairs are not refused at it.
#[test]
fn no_lowered_reference_is_refused_at_the_site() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e == NO_RECORD || e == FOLDED {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the site:\n{}", bad.join("\n"));
}

/// The tables name every `deqp_snsx_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsx_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_snsx_* reference once");
}
