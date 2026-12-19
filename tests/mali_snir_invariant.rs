// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Invariant outputs on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/from_ir/invariant.rs,
//! issue #11251): Mesa's `propagate_invariance` and glsl_to_nir's `exact |
//! preserve_nan | preserve_inf` on each assignment to an invariant
//! variable, which the rule passes honour as nir_search does. Each program
//! here is the new path's (both records carry one program key) and Mesa's
//! in words, against its committed drm-shim reference:
//!
//! - the exact bits keep an invariant `gl_Position`'s `a * 0.0 + b` and a
//!   loop's sum from Mesa's folds and fusions (deqp_foldvs_exact_mulzero,
//!   deqp_loops2_vs_inv_highp_1);
//! - a matrix product's temporaries, made by `do_mat_op_to_vec` after the
//!   propagation, are fast math on the way to an invariant output
//!   (deqp_foldvs_invzero_mat3);
//! - two programs whose words the old path gets wrong
//!   (route_zero_invariant, deqp_unifmp_inv_mediump_cse2);
//! - `#pragma STDGL invariant(all)` does not make `gl_FragColor` invariant
//!   (ast_to_hir applies it to declared outputs only): `w * 0.0` folds
//!   (route_zero_pragma).
//!
//! An invariant output beside a user-defined function call is refused by
//! name: the program is the old path's.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_invariant
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// One stage through `SHC_ONLINE.compile`.
fn compile(stage: u32, src: &str) -> ShcShader {
    let z = format!("{src}\0");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", text(&log));
    sh
}

/// The program key of the linked pair's two records (0: the old path's),
/// through glLinkProgram's two steps.
fn program_of(vs_src: &str, fs_src: &str) -> u64 {
    let (vs, mut fs) = (compile(SHC_STAGE_VERTEX, vs_src), compile(SHC_STAGE_FRAGMENT, fs_src));
    let z = format!("{vs_src}\0");
    let mut log = [0 as c_char; 1024];
    let mut out = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: a NUL-terminated source, no map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr().cast(), core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), log.len()) };
    assert!(rc == 0 || rc == 1, "{}", text(&log));
    let vs = if rc == 0 {
        release(&vs);
        out
    } else {
        vs
    };
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}", text(&log));
    let (vp, fp) = (MaliShader::of(&vs).expect("a record").program, MaliShader::of(&fs).expect("a record").program);
    release(&vs);
    release(&fs);
    assert_eq!(vp, fp, "one program");
    vp
}

/// Committed pair `name` is the new path's and Mesa's.
fn new_path_and_mesa(name: &str) {
    let _one = serial();
    let p = program_of(&testdata(&format!("{name}.vert")), &testdata(&format!("{name}.frag")));
    assert_ne!(p, 0, "{name}: the new path's");
    mali_ref::assert_matches(name);
}

#[test]
fn an_invariant_position_is_exact() {
    new_path_and_mesa("deqp_foldvs_exact_mulzero");
}

#[test]
fn an_invariant_position_from_a_loop_is_exact() {
    new_path_and_mesa("deqp_loops2_vs_inv_highp_1");
}

#[test]
fn a_matrix_product_s_temporaries_are_fast_math() {
    new_path_and_mesa("deqp_foldvs_invzero_mat3");
}

#[test]
fn programs_the_old_path_gets_wrong_are_mesa_s() {
    new_path_and_mesa("route_zero_invariant");
    new_path_and_mesa("deqp_unifmp_inv_mediump_cse2");
}

#[test]
fn the_pragma_leaves_gl_fragcolor_alone() {
    new_path_and_mesa("route_zero_pragma");
}

#[test]
fn an_invariant_output_beside_a_call_is_the_old_path_s() {
    const VS: &str = "invariant gl_Position;\nattribute highp vec4 a_position;\nattribute highp vec4 a_in0;\n\
                      varying highp vec4 v_in0;\nhighp vec4 f(highp vec4 x) { return x * 2.0; }\n\
                      void main()\n{\n\tgl_Position = a_position;\n\tv_in0 = f(a_in0);\n}\n";
    const FS: &str = "varying highp vec4 v_in0;\nvoid main() { gl_FragColor = v_in0; }\n";
    let _one = serial();
    assert_eq!(program_of(VS, FS), 0, "the old path's");
}
