// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The six `deqp_sncf4_*` references (sncf4-refs: the programs of the
//! glsl_const groups sncf-refs3 skipped, refused then in
//! src/shaderc/online/nir/glsl_const.rs at GLSL's reassociate_constant)
//! on the Mali's shader NIR path (feature `mali-shader-nir`, issue
//! #11251, docs/notes/mali-shader-nir.md). The references are
//! tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's words; each
//! program is a random.all_features program of the dEQP-GLES2 harvest
//! verbatim (the case is named in each `.license`).
//!
//! sncf4-refs found int_fragment_30 and int_vertex_62 already Mesa's
//! words. It found int_fragment_87 refused at from_ir/glsl_ir.rs
//! `operators` ("a subtraction or division of another form than the
//! front end's"), and the three J2 programs (j2_fragment_5, 62, 86) at a
//! 16-bit swizzle of a constant. At 0e5a0f0ee all six compile to Mesa's
//! words on the path and in the product: later items lowered those
//! steps. No program is refused.
//!
//! [`LOWERED`]: the path compiles the program to Mesa's words, and the
//! product (the GL core's compile and link, `mali_ref::outcome`) is
//! byte-equal to the reference in every region, the FAU words included.
//!
//! Every `deqp_sncf4_*` reference on disk is in the list.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sncf4
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* Mesa's words when sncf4-refs drew the references */
    "deqp_sncf4_int_fragment_30",
    "deqp_sncf4_int_vertex_62",
    /* refused when sncf4-refs drew them: glsl_ir.rs `operators` */
    "deqp_sncf4_int_fragment_87",
    /* refused when sncf4-refs drew them: a 16-bit swizzle of a constant
     * (J2) */
    "deqp_sncf4_j2_fragment_5",
    "deqp_sncf4_j2_fragment_62",
    "deqp_sncf4_j2_fragment_86",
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
        .filter(|n| n.starts_with("deqp_sncf4_"))
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = LOWERED.iter().map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_sncf4_* reference is not listed, or a listed one is not on disk");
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
