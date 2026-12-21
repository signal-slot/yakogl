// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `faceforward` of local arguments on the Mali shader NIR path
//! (feature `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md;
//! plan #557 item snir-faceforward). The body is Mesa's GLSL one
//! (src/shaderc/online/mali/snir/builtins/faceforward.rs): an `if` on
//! `dot(Nref, I) < 0.0` that assigns `N` or `-N`, made a `bcsel` by
//! nir_opt_peephole_select. GLSL's tree grafting does not enter that
//! condition (opt_tree_grafting.cpp `visit_enter(ir_if *)`), so a local
//! argument (`mediump float in1 = v_in1.x; ... faceforward(in0, in1, in2)`)
//! keeps its input load at its assignment, in the source's order, not
//! where the body reads it (builtins.rs `grafts`). Each program is
//! `shaders.operator.geometric.faceforward.<prec>_<type>_<stage>` of
//! dEQP-GLES2 and the path's words and facts are Mesa 26.2.1's
//! (`tools/mali/testdata/<name>.expect.json`). The path is reached here
//! through `snir::product::compile_program`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_faceforward
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs that call `faceforward` with local arguments, each a
/// reference pair.
const PROGRAMS: &[&str] = &[
    /* faceforward of mediump floats */
    "deqp_arith_op_geometric_faceforward_fs_mediump",
    "deqp_ffwd_pow_ffwd_mediump_float",
    /* faceforward of mediump vec2s */
    "deqp_fsarx_af_faceforward_vec2",
    "deqp_fssel_faceforward",
    "deqp_snbody_faceforward_fs_mediump_vec2",
    /* the same body in a vertex shader: highp vec2 locals of attributes,
     * whose loads stay at their assignments as well */
    "deqp_snbody_faceforward_vs_highp_vec2",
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_faceforward_program_is_mesa_s_words_on_the_path() {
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
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
