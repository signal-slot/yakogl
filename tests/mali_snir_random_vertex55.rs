// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! One-argument `atan` of a computed vertex value on the Mali shader NIR
//! path (feature `mali-shader-nir`, src/shaderc/online/nir/builtins/atan.rs,
//! issue #11251, docs/notes/mali-shader-nir.md): the path's refusal of the
//! vertex shader of dEQP-GLES2.functional.shaders.random.all_features
//! .vertex.55, "a call to atan (Mesa's body is not translated yet, S10c)".
//! The call is GLSL's `ir_unop_atan`, which glsl_to_nir makes with
//! `nir_atan` (nir_builtin_builder.c:250-298).
//!
//! The `snir_vertex55_*` references are vertex.55's computed `atan` calls,
//! each reduced to a program of its own (the case's other shapes left
//! out), with Mesa 26.2.1's words drawn by `tools/mali/deqp_ref.sh
//! --instrument shim` (`tools/mali/testdata/<name>.expect.json`). The path
//! (`snir::product::compile_program`) compiles each to Mesa's words (the
//! FAU words, which the product's record fills after the path, left out),
//! and the product (the GL core's compile and link,
//! `mali_ref::assert_matches`) is byte-equal to the reference in every
//! region.
//!
//! The whole vertex.55 (`deqp_vsfold_all_features_vertex_55`) is still
//! refused by the path at a later step, which is not `atan`'s; the product
//! compiles it on the old walks, to Mesa's words (tests/mali_deqp_vsfold.rs
//! `vertex_55`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_random_vertex55
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// vertex.55's `atan` calls, each a reference pair.
const PROGRAMS: &[&str] = &[
    /* `atan` of an attribute, a float and a vec4, into the mediump varying */
    "snir_vertex55_atan_float",
    "snir_vertex55_atan_vec4",
    /* `v_color = atan(h * vec4(g, 0.75, f, 0.75) - v_color).qspt`: of a
     * highp difference that reads the varying, through a swizzle */
    "snir_vertex55_atan_swizzle",
    /* `vec4 m = atan(z.gabr * vec4(..).rabg.agbr)` and `cos(m)` after */
    "snir_vertex55_atan_local_cos",
    /* `if (e) v_color = atan(exp2(vec4(..) * vec4(..).wyxz))`: inside an
     * `if` whose condition is no constant */
    "snir_vertex55_atan_if_then",
    /* in one branch of an if/else that assigns the varying in the other,
     * and of the varying after the join */
    "snir_vertex55_atan_if_else",
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_atan_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path), not the
                 * path's: every other difference */
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for name in PROGRAMS {
        mali_ref::assert_matches(name);
    }
}

/// The whole vertex.55: the path no longer stops at `atan`, and the
/// product's program is Mesa's.
#[test]
fn vertex_55_is_not_refused_at_atan() {
    let _one = serial();
    let name = "deqp_vsfold_all_features_vertex_55";
    let r = mali_ref::Reference::load(name);
    if let Err(e) = program(&r.vs, &r.fs) {
        assert!(!e.contains("a call to atan"), "{e}");
    }
    mali_ref::assert_matches(name);
}
