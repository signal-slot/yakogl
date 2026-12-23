// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The two programs of dEQP-GLES2 `functional.shaders.invariance.{lowp,mediump}.
//! common_subexpression_1` against Mesa 26.2.1's words, on the shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md); plan #494 item snir-invar-pin.
//!
//! The cases failed on the OK3572-C at 02d37ba7 ("Detected variance between
//! two invariant values"). snir-invar-find found both programs of both
//! precisions Mesa-equal on the path since 8c94fea12; this test keeps them so.
//! Program 1 is the one whose `v_unrelated` is live (`a + b + c + d + e`),
//! program 2 the one that zeroes it; both are in the product too.
//!
//! The references are `tools/mali/testdata/deqp_snir_invar_*`, drawn with
//! tools/mali/deqp_ref.sh --instrument shim from the dEQP programs; lowp
//! program 1 is word-for-word `deqp_constres_rb_invariance_lowp_cse1`'s.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_invar
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

const PREFIX: &str = "deqp_snir_invar_";

/// The programs the path compiles to Mesa's words.
const EQUAL: &[&str] = &["lowp_cse1_p1", "lowp_cse1_p2", "mediump_cse1_p1", "mediump_cse1_p2"];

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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Every `deqp_gcfold_*` reference is listed once.
#[test]
fn every_reference_is_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| Some(n.strip_prefix(PREFIX)?.strip_suffix(".expect.json")?.to_string()))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = EQUAL.iter().map(|n| n.to_string()).collect();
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
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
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
