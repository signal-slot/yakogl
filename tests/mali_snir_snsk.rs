// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsk_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md): ten dEQP-GLES2
//! `indexing.vector_subscript.*` pairs, a vector written or read at a
//! component, a constant, a loop or a run-time subscript.
//!
//! The path refused each of them at src/shaderc/online/nir/from_ir/
//! int_bool.rs (`int_bool`), "a select (?: is an if in GLSL IR ...)": the
//! `Bcsel` the front end makes of `v[i] = x` and of `v[i]` at a run-time
//! `i` was not a `?:`. GLSL makes them `vector_insert` and
//! `vector_extract`; the shader NIR's from_ir builds them so
//! (`Origin::LaneStore`, `lanes::lane_bcsel`, the cfold5 vecsub lowering)
//! and `int_bool` leaves those selects alone, which made every one of the
//! ten Mesa's words.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`CAPPED`]: the same, but for the kept loop's pass counter
//!   (src/shaderc/online/mali/snir/loop_cap.rs, the back end's one
//!   DELIBERATE deviation, docs/notes/mali-loop-board-failures.md): the
//!   loop bound is a uniform, so Mesa keeps the loop and the product
//!   counts its passes ([`mali_ref::assert_capped`]).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsk
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snsk_v2_dw_dir_f",
    "deqp_snsk_v2_dw_sr_f",
    "deqp_snsk_v2_slw_dr_v",
    "deqp_snsk_v3_dw_dr_f",
    "deqp_snsk_v3_slw_slr_v",
    "deqp_snsk_v4_dw_cr_f",
    "deqp_snsk_v4_dw_dr_f",
    "deqp_snsk_v4_dw_slr_f",
    "deqp_snsk_v4_sw_slr_f",
];

/// The programs that are Mesa's words but for the pass counter of their
/// one kept loop (`for (int i = 0; i < ui_four; i++) res += tmp[i];`).
const CAPPED: &[&str] = &["deqp_snsk_v4_slw_dlr_v"];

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
fn each_capped_pair_is_mesa_s_words_but_for_its_loop_counter() {
    let _one = serial();
    for &name in CAPPED {
        mali_ref::assert_capped(name, 1);
        match mali_ref::outcome(name) {
            Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
            Err(e) => panic!("{name}: the product refuses: {e}"),
        }
    }
}
