// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! snir-map-s1's group E on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md): the OK3572-C S1 not-pass cases at
//! 02d37ba7 that the old path refuses and that the path stopped at
//! `scope::owns` "a local of several slots" (plan #494, issue #27010).
//!
//! The plan named them programs with local structure variables. They are
//! not: `tools/mali/snir_deqp.py` on the S1 slices finds the group's
//! cases all `uniform_api.random.*`, and the local of several slots in
//! each stopped stage is the `in` matrix parameter `a` of dEQP's
//! `compare_matN(mat a, mat b)`, read column by column (`a[0]`). The front
//! end refused such a parameter in its call record too ("a parameter of
//! several slots"). glsl_to_nir makes it one variable `param` of the
//! matrix type and `nir_copy_deref(param, argument)`, which
//! `nir_lower_var_copies` makes a load and a store per column: the
//! record now names the parameter (`CallParam::Matrix`), its column
//! stores are an assignment to the whole matrix, and the translation
//! builds the copy as any whole matrix copy, of a matrix variable, of a
//! constant argument's `const_temp`, and of a 16-bit (lowered) variable
//! through lower_precision's 32-bit `lowerp`
//! (src/shaderc/online/nir/from_ir/matrix_params.rs).
//!
//! The shapes `deqp_snir_lstruct_shape_*` (a mediump `mat3` uniform
//! against another, a `mat3` and a `mat4` uniform against constants, a
//! `mat2` against constants and another uniform, the same in a vertex
//! shader) are Mesa's words on the path and in the product.
//!
//! No group-E program gives words on the path yet: each stage that
//! stopped at the matrix parameter now goes on to a later site, owned
//! elsewhere. At this commit (on main; the third column with snir-s1-bcd's
//! result 05fef8a6 applied as well, measured on a local merge):
//!
//! | dEQP-GLES2.functional.uniform_api.random. | next stop on main | with snir-s1-bcd |
//! |---|---|---|
//! | 4, 13, 20, 27, 48, 54, 62, 80, 81, 89 | fs: a matrix argument that is a structure's member, an array's element or an expression | same |
//! | 8, 24, 25, 41, 74, 75, 94 | vs, fs: the same | same |
//! | 3 | vs: the same | same |
//! | 9, 23 | fs: a call's argument the IR shares with a value made before the call (site C) | fs: the matrix argument above |
//! | 21, 79 | vs, fs: site C | vs, fs: the matrix argument above |
//! | 70 | vs, fs: a built-in's call inside an if's condition (site D) | vs, fs: nir_opt_varyings, a code motion through a uniform array or structure element |
//!
//! (The other stage of a program stops at `nir_link_varying_precision`,
//! the stage beside it not translated.)
//!
//! The matrix argument above is a structure uniform's member in all of
//! them but .80, whose arguments are uniform arrays' elements (`u_var0[2]`).
//! `deqp_snir_lstruct_rnd70` and `_rnd80` (uniform_api.random.70 and .80,
//! the two that pass no structure member as a matrix argument) are kept
//! with Mesa's words for the items after this one; here they only must not
//! stop at the matrix parameter
//! ([`the_group_e_programs_pass_the_matrix_parameter`]).
//!
//! The references (tools/mali/testdata/, Mesa 26.2.1's G610 drm-shim) were
//! drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_lstruct_<name> --instrument shim`,
//! the dEQP ones from the sources of the program set of
//! tools/cts/deqp-es2-programs.sh, the shapes from their own files.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_localstruct
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The shapes (`deqp_snir_lstruct_shape_<name>`).
const SHAPES: &[&str] = &[
    "deqp_snir_lstruct_shape_uni",
    "deqp_snir_lstruct_shape_const",
    "deqp_snir_lstruct_shape_mat2",
    "deqp_snir_lstruct_shape_mat4",
    "deqp_snir_lstruct_shape_vsm",
];

/// Group E's programs kept with their references.
const GROUP_E: &[&str] = &["deqp_snir_lstruct_rnd70", "deqp_snir_lstruct_rnd80"];

/// The refusals of a matrix parameter before this change.
const MATRIX_PARAMETER_STOPS: &[&str] = &[
    "a local of several slots",
    "a parameter of several slots",
    "a matrix constructor of constants",
    "a 16-bit matrix copied to a 32-bit one",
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
fn each_matrix_parameter_shape_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in SHAPES {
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

/// uniform_api.random.70 and .80 no longer stop at their matrix
/// parameter; a program of them the path compiles is Mesa's words.
#[test]
fn the_group_e_programs_pass_the_matrix_parameter() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in GROUP_E {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) if MATRIX_PARAMETER_STOPS.iter().any(|s| e.contains(s)) => {
                bad.push(format!("{name}: the path stops at the matrix parameter: {e}"))
            }
            Err(_) => {}
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// What the path does not build of a matrix parameter is refused by name.
#[test]
fn what_is_not_built_is_refused_by_name() {
    let _one = serial();
    const VS: &str = "attribute highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
    let fs = |decl: &str, call: &str| {
        format!(
            "precision mediump float;\n{decl}\n\
             float f(mat2 m) {{ return m[0].x * m[1].y; }}\n\
             void main() {{ float r = {call}; gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }}\n"
        )
    };
    let cases = [
        /* glsl_to_nir copies a member through its deref chain; the path
         * declares no structure uniform (matrix_params.rs) */
        (
            fs("struct S { mat2 a; float b; };\nuniform S s;", "f(s.a) * s.b"),
            "a matrix argument that is a structure uniform's member",
        ),
        /* ast_function.cpp's mat_ctor of a constructor of no constants */
        (fs("uniform vec4 u;", "f(mat2(u))"), "a matrix argument that is a constructor of no constants"),
        /* an out matrix parameter: the record's own refusal */
        (
            "precision mediump float;\nuniform mat2 u;\n\
             void g(out mat2 m) { m = u; }\n\
             void main() { mat2 t; g(t); gl_FragColor = vec4(t[0], t[1]); }\n"
                .to_string(),
            "a parameter of several slots",
        ),
        /* a matrix parameter the body writes by column */
        (
            "precision highp float;\nuniform mat2 u;\n\
             float h(mat2 m) { m[0] = m[1]; return m[0].x; }\n\
             void main() { float r = h(u); gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }\n"
                .to_string(),
            "a local of several slots",
        ),
    ];
    let mut bad = Vec::new();
    for (src, want) in cases {
        match program(VS, &src) {
            Err(e) if e.contains(want) => {}
            Err(e) => bad.push(format!("{src}: {e}, not a refusal for {want:?}")),
            Ok(_) => bad.push(format!("{src}: compiles, not a refusal for {want:?}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
