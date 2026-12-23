// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A value read through a swizzle of a swizzle on the Mali shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/mali/snir/, issue
//! #11251, docs/notes/mali-shader-nir.md; plan #494 item snir-swzswz).
//! GLSL has an `ir_swizzle` of an `ir_swizzle`, which glsl_to_nir makes
//! two `mov`s (glsl_to_nir.cpp:2623-2628); the IR composes them into one
//! swizzle. The translation (src/shaderc/online/nir/from_ir/statements.rs
//! `chains`) refused every such value but a variable's read of one reader
//! ("a swizzle of a swizzle (GLSL's two ir_swizzles; the IR composes
//! them)", "a value read through two different swizzles of swizzles").
//! It now reads these through the IR's composed swizzle, as nir_copy_prop
//! and nir_opt_constant_folding compose the `mov`s:
//!
//! - a value nothing reads (an expression statement, `v.wzyx.xy;`, of
//!   which GLSL emits no instruction): dead code;
//! - a constant (`d.ywzx.rbga` of a `const ivec4`): one constant of the
//!   lanes read;
//! - a computed value of one reader (`sqrt(x).wzyx.xy`);
//! - a variable's read through two different inner swizzles.
//!
//! A value of several readers that is no constant, and an inner swizzle
//! naming a lane twice, are still refused by name.
//!
//! The programs are every dEQP-GLES2 program of the DEQP_ES2_PROGRAMS
//! harvest (tools/cts/deps.toml) that stopped at the first of those
//! refusals, measured with tools/mali/snir_deqp.py; no program stopped at
//! the second first.
//!
//! - [`LOWERED`]: the path compiles each program to Mesa's words (the FAU
//!   words, which the product's record fills after the path, left out).
//! - [`REFUSED`]: the path goes past the swizzles and stops at another
//!   class's step (named in each row, when the test was written). A program
//!   that stops at another step or compiles to Mesa's words is printed, not
//!   a failure; one that compiles to other words, or stops at this file's
//!   refusal again, fails.
//! - [`DIFFERS`]: the path goes past the swizzles and compiles to other
//!   words than Mesa's, parting in the region named in each row; one that
//!   compiles to Mesa's words is printed, one that is refused or parts
//!   elsewhere fails.
//!
//! Each reference is `tools/mali/testdata/<name>.{vert,frag,expect.json}`,
//! Mesa 26.2.1's words drawn by the gather and ref stages of
//! tools/mali/corpus_diff.py (`tools/mali/deqp_ref.sh`, panfrost on the
//! drm-shim). A program with a reference of the same sources already is
//! pinned by that reference's name; the others are
//! `deqp_snir_swzswz_<program id>`, each `.license` naming its case. The
//! comment beside each row is the harvest's first case of the program.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_swzswz
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_snir_swzswz_f995428d1ddfacf5",           /* random.all_features.fragment.9 */
    "deqp_snir_swzswz_200eb258afe1cf26",           /* random.all_features.vertex.36 (flat varying) */
    "deqp_snir_explog_5dec10211fab342e",           /* random.all_features.fragment.81 */
    "deqp_vs_oldeq_random_all_features_vertex_4",  /* random.all_features.vertex.4 */
    "deqp_arith_random_bany_vs_none",              /* random.all_features.vertex.30 */
    "deqp_snir_swzswz_9021f25b418432c7",           /* random.all_features.vertex.37 */
    "deqp_vs_oldeq_random_all_features_vertex_41", /* random.all_features.vertex.41 */
    "deqp_sncf2_af_vertex_45",                     /* random.all_features.vertex.45 */
    "deqp_snir_swzswz_f471feb5c4e0fd59",           /* random.all_features.vertex.64 */
    "deqp_snir_swzswz_a19c3e8999f25624",           /* random.all_features.vertex.80 */
    "deqp_sncf2_af_vertex_88",                     /* random.all_features.vertex.88 */
    "deqp_cfrand_r3_all_features_vertex_94",       /* random.all_features.vertex.94 */
    "deqp_constrnd_atan_const_vs",                 /* random.all_features.vertex.95 */
    "deqp_snir_swzswz_16960b68e403682f",           /* random.conditionals.combined.7 */
    "deqp_linkvs_cond37",                          /* random.conditionals.combined.37 */
    "deqp_fsopform_tw_rnd_cond42_combined",        /* random.conditionals.combined.42 */
    "deqp_snso_cond_v46",                          /* random.conditionals.combined.46 */
    "deqp_snir_swzswz_c8aa770c99377f70",           /* random.conditionals.combined.68 */
    "deqp_snir_swzswz_9082dc4c3d786d55",           /* random.conditionals.combined.70 */
    "deqp_snir_swzswz_3d1319dfa3f5fc7b",           /* random.conditionals.combined.77 */
    "deqp_snir_swzswz_40a677677700782a",           /* random.conditionals.combined.83 */
    "deqp_snso_cond_v97",                          /* random.conditionals.combined.97 */
    "deqp_fr6u_cond_frag70",                       /* random.conditionals.fragment.70 */
    "deqp_snir_swzswz_f4492e98a75feef5",           /* random.conditionals.vertex.66 */
    "deqp_snir_swzswz_55fb7b73fe2ba805",           /* random.conditionals.vertex.70 */
    "deqp_ctrlres_vs_peep_cond_96",                /* random.conditionals.vertex.96 */
    "deqp_fsopform_mafma_rnd_exp9",                /* random.exponential.fragment.9 */
    "deqp_fcfp16_rnd_exp15",                       /* random.exponential.fragment.15 */
    "deqp_snir_swzswz_7398a6c59fda2ea9",           /* random.exponential.fragment.45 */
    "deqp_snso_exp_f58",                           /* random.exponential.fragment.58 */
    "deqp_snir_swzswz_2869035dfcc1c424",           /* random.exponential.vertex.11 */
    "deqp_snir_swzswz_1253f6e5feea76c5",           /* random.exponential.vertex.38 */
    "deqp_snir_swzswz_a3849fc2064cebba",           /* random.exponential.vertex.58 */
    "deqp_snir_swzswz_553f9d6a7cf79f54",           /* random.swizzle.vertex.24 */
    "deqp_texcoord_rnd_2d_const_sub",              /* random.texture.fragment.43 */
    "deqp_fs16const_texture_fragment_88",          /* random.texture.fragment.88 */
    "deqp_snir_swzswz_069255560d370acf",           /* random.texture.fragment.146 */
    "deqp_snso_trig_f12",                          /* random.trigonometric.fragment.12 */
    "deqp_cfrand_r2_trigonometric_fragment_30",    /* random.trigonometric.fragment.30 */
    "deqp_snso_trig_f58",                          /* random.trigonometric.fragment.58 */
    "deqp_snir_swzswz_16f2498f46a15104",           /* random.trigonometric.vertex.12 */
    "deqp_cfrand_r2_trigonometric_vertex_30",      /* random.trigonometric.vertex.30 */
    "deqp_snir_swzswz_014205b79f9e6999",           /* random.trigonometric.vertex.58 */
    "deqp_snsc_allf40",                            /* random.all_features.fragment.40 */
    "deqp_snir_swzswz_5dc343b44c57297b",           /* random.all_features.vertex.15 */
    "deqp_snir_swzswz_a4fed2b783a57de5",           /* random.all_features.vertex.47 */
    "deqp_vs_oldeq_random_all_features_vertex_85", /* random.all_features.vertex.85 */
    "deqp_snso_allf_f61",                          /* random.all_features.fragment.61 */
    "deqp_snir_swzswz_b4bdb4e9356e169b",           /* random.all_features.fragment.47 */
    "deqp_snir_swzswz_5d4d7aabae8db564",           /* random.all_features.vertex.62 */
    "deqp_snir_swzswz_817a48dfe1eecce6",           /* random.all_features.vertex.71 */
    "deqp_sncf_af_fragment_10",                    /* random.all_features.fragment.10 */
    "deqp_snir_swzswz_3a936506c5d4c532",           /* random.all_features.fragment.32 */
    "deqp_sncf_af_fragment_64",                    /* random.all_features.fragment.64 */
    "deqp_snso_allf_f72",                          /* random.all_features.fragment.72 */
    "deqp_fmaloc_tc_2d_scalar",                    /* random.texture.fragment.12 */
    "deqp_snir_swzswz_2c56f6da0165841e",           /* random.texture.fragment.28 */
    "deqp_tc5_rnd_58",                             /* random.texture.fragment.58 */
    "deqp_varyload_tex110",                        /* random.texture.fragment.110 */
    "deqp_snir_swzswz_cea298566704879f",           /* random.texture.vertex.43 */
];

/// The path's stops of the programs still refused, each another class's.
/// The sampler order of a look-up beside a uniform of the block (#25284).
const TEX_UBLOCK: &str = "a look-up and a uniform of the block";
/// A built-in's call inside an if's condition whose body is built.
const COND_CALL: &str = "a built-in's call inside an if's condition whose body is built";
/// GLSL's reassociate_constant on an integer tree.
const INT_REASSOC: &str = "an integer sum or product GLSL's reassociate_constant reorders";
/// A swizzle of a constant in a 16-bit tree (item J2).
const KONST16: &str = "a swizzle of a constant in a 16-bit tree";
/// A grafted local read by a matrix product.
const GRAFT_MAT: &str = "a grafted local read by a matrix product";
/// A look-up's argument of constants other than a literal.
const TEX_KARG: &str = "a look-up's argument of constants other than a literal";

/// The programs the path refuses at another class's step, with that step.
const REFUSED: &[(&str, &str)] = &[
    ("deqp_sncf2_af_fragment_49", COND_CALL), /* random.all_features.fragment.49 */
    ("deqp_snir_swzswz_f24278bdd93d2a45", COND_CALL), /* random.all_features.vertex.5 */
    ("deqp_snso_tex_f15", GRAFT_MAT),         /* random.texture.fragment.15 */
    ("deqp_snso_cond_v88", INT_REASSOC),      /* random.conditionals.combined.88 */
    ("deqp_fsconstb_all_features_62", KONST16), /* random.all_features.fragment.62 */
    ("deqp_c1_vredchain_rnd_conditionals_combined_34", KONST16), /* random.conditionals.combined.34 */
    ("deqp_fs_reduce_cond_combined_64", KONST16), /* random.conditionals.combined.64 */
    ("deqp_fs_reduce_cond_fragment_64", KONST16), /* random.conditionals.fragment.64 */
    ("deqp_cfold2_random_mixed_rcp16", TEX_KARG), /* random.texture.fragment.40 */
    ("deqp_arith_random_fsqrt_fs_mediump", TEX_UBLOCK), /* random.all_features.fragment.0 */
    ("deqp_snir_swzswz_1edd611ba9b7c39e", TEX_UBLOCK), /* random.all_features.fragment.86 */
    ("deqp_snso_allf_f88", TEX_UBLOCK),       /* random.all_features.fragment.88 */
    ("deqp_snir_swzswz_2c185c367687e2c8", TEX_UBLOCK), /* random.texture.vertex.12 */
];

/// The programs the path goes past the swizzles and compiles to other
/// words than Mesa's: the region where the words part.
const DIFFERS: &[(&str, &str)] = &[
    /* random.all_features.fragment.5: texture2DProj's coordinate adds
     * `-6.625` and `-4.5` to the 16-bit `atan` lanes; Mesa converts each
     * lane and adds at 32 bits (`F16_TO_F32`, `FADD_IMM.f32`), the path
     * adds the pair at 16 bits (`FADD_IMM.v2f16`) and converts after
     * (tests/mali_snir_stmt_misc.rs, the same program) */
    ("deqp_constres_nzb_allfeat_fragment_5", "fs.fragment"),
];

/// This file's refusals: no program stops at either any more.
const SITES: &[&str] =
    &["a swizzle of a swizzle (GLSL's two ir_swizzles", "a value read through two different swizzles of swizzles"];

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
fn each_program_read_through_swizzles_of_swizzles_is_mesa_s_words_on_the_path() {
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
}

#[test]
fn each_program_of_another_class_goes_past_the_swizzles() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, stop) in REFUSED {
        match path_differences(name) {
            Err(e) if SITES.iter().any(|s| e.contains(s)) => bad.push(format!("{name}: refused here again: {e}")),
            Err(e) if e.contains(stop) => {}
            Err(e) => println!("{name}: the path stops elsewhere now: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

const VS: &str = "attribute highp vec4 a_position;\nattribute highp vec4 a_coords;\nvarying mediump vec4 v_coords;\n\
                  void main() { gl_Position = a_position; v_coords = a_coords; }\n";

/// Each composed shape is built, not refused by this file's names: a
/// value nothing reads, a constant, a computed value of one reader.
#[test]
fn the_composed_shapes_are_not_refused_by_name() {
    let _one = serial();
    for body in [
        "v_coords.wzyx.xy; gl_FragColor = v_coords;",
        "gl_FragColor = v_coords * vec4(1.0, 2.0, 3.0, 4.0).wzyx.yxwz;",
        "gl_FragColor = sqrt(v_coords).wzyx.yxzw;",
    ] {
        let fs = format!("precision mediump float;\nvarying mediump vec4 v_coords;\nvoid main() {{ {body} }}\n");
        if let Err(e) = program(VS, &fs) {
            assert!(!SITES.iter().any(|s| e.contains(s)), "{body}: {e}");
        }
    }
}

#[test]
fn each_program_that_differs_parts_where_its_row_says() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, region) in DIFFERS {
        match path_differences(name) {
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => {
                if let Some(x) = d.iter().find(|x| !x.starts_with(region)) {
                    bad.push(format!("{name}: the path differs outside {region}:\n  {x}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
