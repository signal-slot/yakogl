// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The geometric built-ins on the Mali shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md; plan
//! #494 item snir-geom): `faceforward`, `refract`, `distance`, and the
//! float overloads of `reflect`, `length` and `normalize` are Mesa's
//! GLSL bodies (builtin_functions.cpp), built at the call by the
//! translation (src/shaderc/online/mali/snir/builtins.rs):
//!
//! - faceforward and refract return from both sides of an `if`; GLSL's
//!   inlining assigns the call's `<name>_retval` in each branch
//!   (opt_function_inlining.cpp `replace_return_with_assignment`), and
//!   refract's `n_dot_i` and `k` are temporaries of their own;
//! - distance of vectors keeps its `p = p0 - p1` temporary, of floats is
//!   `abs(p0 - p1)`;
//! - reflect of floats is one reduction of `*`, which `do_rebalance_tree`
//!   balances to `(2.0 * N) * (I * N)`;
//! - a call of constant arguments alone is evaluated as GLSL's constant
//!   expression evaluator runs the body (src/shaderc/online/mali/snir/
//!   glsl_const.rs).
//!
//! Each program is a reference pair `tools/mali/testdata/<name>.{vert,frag,
//! expect.json}`, drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim` (Mesa 26.2.1, panfrost on the drm-shim); each
//! `.license` names its dEQP-GLES2 case. The `ffwd_*`, `dist_*` and
//! `norm_*` pairs read the call's arguments from the varyings: the dEQP
//! programs read them from locals read once, which GLSL grafts into the
//! body, a stop of its own on the path (the GRAFT class of issue #11251's
//! map), not of these bodies. The path is reached through
//! `snir::product::compile_program`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_geom
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The reference pairs, each a dEQP-GLES2 program (or one with its
/// arguments read from the varyings, see the module's doc).
const PROGRAMS: &[&str] = &[
    /* operator.geometric.refract.*_fragment: the temporaries and the if */
    "deqp_snir_geom_refract_hp_float",
    "deqp_snir_geom_refract_mp_vec2",
    "deqp_snir_geom_refract_hp_vec3",
    "deqp_snir_geom_refract_mp_vec4",
    /* reflect and length of floats */
    "deqp_snir_geom_reflect_hp_float",
    "deqp_snir_geom_reflect_mp_float",
    "deqp_snir_geom_length_hp_float",
    "deqp_snir_geom_length_mp_float",
    /* constant_expressions.builtin_functions.geometric.*_fragment */
    "deqp_snir_geom_const_distance_float",
    "deqp_snir_geom_const_distance_vec3",
    "deqp_snir_geom_const_faceforward_float",
    "deqp_snir_geom_const_faceforward_vec2",
    "deqp_snir_geom_const_refract_float",
    "deqp_snir_geom_const_refract_vec4",
    /* faceforward, distance and normalize of a float, of varyings */
    "deqp_snir_geom_ffwd_highp_float",
    "deqp_snir_geom_ffwd_highp_vec2",
    "deqp_snir_geom_ffwd_mediump_vec3",
    "deqp_snir_geom_ffwd_mediump_vec4",
    "deqp_snir_geom_dist_highp_float",
    "deqp_snir_geom_dist_mediump_vec2",
    "deqp_snir_geom_dist_highp_vec4",
    "deqp_snir_geom_norm_highp_float",
    "deqp_snir_geom_norm_mediump_float",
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
    /* the FAU words are not compared (below): no uniform rows */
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
fn each_geometric_program_is_mesa_s_words_on_the_path() {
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

const VS: &str = "attribute highp vec4 a_position;\nattribute highp vec4 a_in0;\nattribute highp vec4 a_in1;\n\
                  varying highp vec4 v_in0;\nvarying highp vec4 v_in1;\n\
                  void main() { gl_Position = a_position; v_in0 = a_in0; v_in1 = a_in1; }\n";

fn fs(precision: &str, body: &str) -> String {
    format!(
        "precision {precision} float;\nvarying {precision} vec4 v_in0;\nvarying {precision} vec4 v_in1;\n\
         void main() {{\n    gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);\n{body}\n}}\n"
    )
}

/// The shapes whose Mesa body another GLSL pass changes with the call's
/// arguments are refused by name, not built another way.
#[test]
fn a_body_another_glsl_pass_changes_is_refused_by_name() {
    let _one = serial();
    /* GLSL's constant folding runs into the body with the constant */
    const KONST: &str = "glsl_to_nir: a call to distance, faceforward or refract with a constant argument (GLSL's \
                         constant folding runs into the body)";
    for call in [
        "gl_FragColor.xy = faceforward(v_in0.xy, vec2(1.0, -1.0), v_in1.zw);",
        "gl_FragColor.xy = refract(v_in0.xy, v_in1.zy, 0.5);",
        "gl_FragColor.x = distance(v_in0.xy, vec2(0.5));",
    ] {
        assert_eq!(program(VS, &fs("highp", call)).err().as_deref(), Some(KONST), "{call}");
    }
    /* do_rebalance_tree reads into a product I */
    let product = fs("highp", "gl_FragColor.y = reflect(v_in0.z * v_in1.x, v_in1.y);");
    assert_eq!(
        program(VS, &product).err().as_deref(),
        Some("glsl_to_nir: a call to reflect of floats whose I is a product or a constant (GLSL's do_rebalance_tree)")
    );
    /* a lowered body's f2fmp of a varying stops do_rebalance_tree */
    let converted = fs("mediump", "gl_FragColor.y = reflect(v_in0.z, v_in1.y);");
    assert_eq!(
        program(VS, &converted).err().as_deref(),
        Some(
            "glsl_to_nir: a call to reflect of floats whose N lower_precision converts (do_rebalance_tree leaves \
             the body's product)"
        )
    );
}
