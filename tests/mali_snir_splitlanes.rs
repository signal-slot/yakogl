// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The split-lane fragment programs that tests/mali_c1_fsplitlanes.rs leaves
//! refused on the old walk (plan #494, item snir-splitlanes; c1 F-CF11 rest),
//! on the Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md), reached through
//! `snir::product::compile_program`. The old walk stops at its operand gate
//! (`FsOperandForm`) on a `vec2` pack of two scalar `FRCP.f16`s second in a
//! product (`Mk` at `MulB`: `tan` vec3/vec4, `smoothstep` vec3) and on
//! `cross`'s negated pack as an `ffma`'s addend (`Mk` at `NegSrc`), and at
//! its mixed-precision gap on highp `tan` vec2. That admission is not added
//! to the old walk (owner's rule of 2026-12-20).
//!
//! - Mesa's words on the path ([`MESA_EQUAL`]): `cross` mediump. The path
//!   needs no new lowering for it.
//! - Stopped before selection by a front-end step that another item of the
//!   plan owns ([`OWNED`]): every `tan` stops at `glsl_to_nir`'s call
//!   to `tan` (Mesa's body, S10c; item snir-tan), and `smoothstep` lowp and
//!   mediump vec3 stop at the local read once inside a built-in's argument
//!   (GLSL's tree grafting; item snir-graft-swzk). No split-lane step is
//!   reached in either, so the test holds them to "the owner's refusal or
//!   Mesa's words", never a compile that differs.
//!
//! References: Mesa 26.2.1's words, all already committed and drawn by
//! tools/mali/deqp_ref.sh (the `deqp_c1_fsplitlanes_*` from the host run's
//! programs, `$CONNECTED_DEPS_DIR/deqp-es2-programs-da11eb6b`). This test
//! reads them and adds none. The FAU words are made by the product's record
//! after the path, so they are not compared here (as
//! tests/mali_snir_fcflow_r0.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_splitlanes
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const MESA_EQUAL: &[&str] = &[
    /* shaders.operator.geometric.cross.mediump_vec3_fragment (old walk: FsOperandForm, Mk at NegSrc) */
    "deqp_arith_op_geometric_cross_fs_mediump",
];

/// `glsl_to_nir`'s refusal of `tan` (item snir-tan).
const TAN: &str = "a call to tan";

/// `glsl_to_nir`'s refusal of a grafted local read (item snir-graft-swzk).
const GRAFT: &str = "a local read once, inside a built-in's argument";

/// The programs another item's front-end step stops, with that refusal.
const OWNED: &[(&str, &str)] = &[
    ("deqp_c1_fsplitlanes_tan_lowp_vec3", TAN),
    ("deqp_c1_fsplitlanes_tan_mediump_vec3", TAN),
    ("deqp_c1_fsplitlanes_tan_lowp_vec4", TAN),
    ("deqp_arithres_fsvec_tan_vec4", TAN),
    ("deqp_highpfs_hp_tan_vec3", TAN),
    ("deqp_c1_fsplitlanes_tan_highp_vec4", TAN),
    ("deqp_c1_fsplitlanes_tan_highp_vec2", TAN),
    ("deqp_c1_fsplitlanes_smoothstep_lowp_vec3", GRAFT),
    ("deqp_c1_fsplitlanes_smoothstep_mediump_vec3", GRAFT),
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("keep");
    let mut buf = vec![0u8; 16 << 20];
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

/// The differences from Mesa's words of `name`'s program on the path, FAU
/// words left out, or its refusal.
fn outcome(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

#[test]
fn split_lane_packs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in MESA_EQUAL {
        match outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each of [`OWNED`] is refused with its owner's message or compiles to
/// Mesa's words (progress, printed: move it to [`MESA_EQUAL`]). A compile
/// that differs, or any other refusal, fails.
#[test]
fn the_rest_stop_at_their_owners_step_or_are_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for (name, owner) in OWNED {
        match outcome(name) {
            Err(e) if e.contains(owner) => {}
            Ok(d) if d.is_empty() => println!("{name}: Mesa's words on the path now; move it to MESA_EQUAL"),
            Ok(d) => bad.push(format!("{name}: compiles, differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: refused otherwise: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}
