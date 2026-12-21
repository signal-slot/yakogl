// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2.functional.shaders.random.all_features.vertex.55 on the
//! Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The program is
//! `deqp_snv55_af_vertex_55` (tools/mali/testdata, harvest id
//! a5e9a86144fb4a63), its reference Mesa 26.2.1's words drawn by
//! `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! The case passed on the NanoPC-T6 at 78864907 (the old walks) and was
//! refused with the feature at b6411377 ("control flow ... is not lowered
//! yet"). That refusal is the old walks', not the path's: the path refused
//! the program, so the product compiled it with the old walks as before,
//! and since 3cd91ea23 (vsfold) their `vs_fold_differs` guard refuses a
//! `frcp` of an `exp2` lane (`atan(exp2(..))`), which they would compile
//! with words that are not Mesa's. So the program needs the path, which
//! stopped at these steps, each lowered on the path now, each a shape pair
//! in [`LOWERED`]:
//!
//! 1. `atan` and `tan` of a computed operand: Mesa's bodies (`nir_atan`;
//!    `_tan`'s `sin / cos`), builtins/atan.rs and builtins/tan.rs.
//! 2. `(7.625 + d) + -3.5 * log2(4.0)`: GLSL's `reassociate_constant`
//!    swaps the constant expression `-3.5 * 2.0` with `7.625`
//!    (glsl_const.rs `reassociated`).
//! 3. `(vec4(ad, l, ac, 1.25) * z) * aa.agbr * ab` of a `const` vector
//!    `ab` and a chain with no constant: GLSL moves nothing, nor does the
//!    path (glsl_const.rs `reassociation`).
//! 4. `vec4(b, -4, 2.5, e).zxwy.wzyx.zywx`: a swizzle of a swizzle of a
//!    swizzle, three `mov`s (ir.rs `Splat::Chain`'s `mid`, statements.rs
//!    `inner_swizzle`).
//! 5. a constant `if` condition's `!=` of `ivec3`s, which GLSL's
//!    do_if_simplification removes with the `if`: its reduction is dropped
//!    with it (int_bool.rs).
//! 6. `if (i < cos(m).y)`: a built-in's call inside an `if`'s condition,
//!    whose `cos_retval` GLSL keeps as a statement before the `if`
//!    (cf.rs `cond_retval`).
//!
//! The `snir_vertex55_*` references are vertex.55's computed `atan` calls,
//! each reduced to a program of its own, with Mesa 26.2.1's words
//! (`tools/mali/testdata/<name>.expect.json`);
//! [`each_atan_program_is_mesa_s_words_on_the_path_and_in_the_product`]
//! holds them, and [`vertex_55_is_not_refused_at_atan`] the program as the
//! vsfold pair (`deqp_vsfold_all_features_vertex_55`).
//!
//! [`the_program_compiles_to_mesa_s_words_on_the_path_and_in_the_product`]
//! holds the whole program byte-equal to Mesa,
//! [`each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product`]
//! each shape.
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

/// The shapes of the program the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* step 2: a constant expression GLSL's reassociate_constant moves */
    "deqp_snv55_moved_const",
    /* step 3: a `const` operand of a chain with no constant */
    "deqp_snv55_const_chain",
    /* step 5: a constant `if` condition's reduction, dropped */
    "deqp_snv55_const_reduction",
    /* step 1: atan of a computed operand (highp vector and float), and
     * tan (highp, and a mediump fragment one) */
    "deqp_snv55_atan",
    "deqp_snv55_atan_scalar",
    "deqp_snv55_tan_fs",
    "deqp_snv55_tan",
    /* step 4: a swizzle of a swizzle of a swizzle */
    "deqp_snv55_swizzle3",
    /* step 6: a built-in's call in an if's condition */
    "deqp_snv55_cond_cos",
];

/// The program.
const PROGRAM: &str = "deqp_snv55_af_vertex_55";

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
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for &name in LOWERED {
        mali_ref::assert_matches(name);
    }
}

#[test]
fn the_program_compiles_to_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    match path_differences(PROGRAM) {
        Ok(d) => assert!(d.is_empty(), "{PROGRAM}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  ")),
        Err(e) => panic!("{PROGRAM}: the path refuses: {e}"),
    }
    mali_ref::assert_matches(PROGRAM);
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
