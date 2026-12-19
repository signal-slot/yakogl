// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment shader's system values on the Mali's shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/mali/snir/from_ir/sysvals.rs,
//! issue #11251): gl_FragCoord, gl_FrontFacing and gl_PointCoord are
//! system value variables, as Mesa's GLSL front end declares them on
//! panfrost, and Mesa's passes lower them (`st_nir_lower_wpos_ytransform`,
//! `nir_lower_system_values`, `nir_lower_frag_coord_to_pixel_coord`,
//! `pan_nir_lower_var_special_pan`). Each program below is the path's in
//! both stages and Mesa 26.2.1's in every region (words, work registers,
//! preload, FAU words, the varying program).
//!
//! The programs are the dEQP-GLES2 cases `shaders.builtin_variable.*` that
//! read them: fragcoord_xyz (mediump gl_FragCoord, x, y and z) and
//! frontfacing (gl_FrontFacing in an `if`) are references of
//! tools/mali/testdata; fragcoord_w (gl_FragCoord.w, which the old path
//! refuses) and pointcoord (gl_PointCoord) are this test's fixtures,
//! tests/fixtures/mali_snir_sysval/, drawn by tools/mali/corpus_diff.py's
//! ref stage.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sysval
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use mali_ref::{Pair, Reference};
use yakogl::shaderc::online::mali::snir::product::Sources;
use yakogl::shaderc::online::mali::{compile_program_stage, MaliShader};
use yakogl::shaderc::online::store;
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// A fixture of tests/fixtures/mali_snir_sysval/, drawn with
/// `--uniform-values` as corpus_diff.py draws every reference.
fn fixture(name: &str) -> Reference {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_sysval");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    Reference { name: name.into(), vs: read("vert"), fs: read("frag"), json: read("expect.json"), uniform_values: true }
}

/// The program of `r` through the shader NIR path alone
/// (`compile_program_stage`, the product's entry at glLinkProgram), both
/// stages of one program.
fn snir_pair(r: &Reference) -> Pair {
    /* the keep region the records live in, for as long as they are read
     * (and the compiler's lock) */
    let _keep = store::test_keep();
    let src = Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
    let mut stages = [SHC_STAGE_VERTEX, SHC_STAGE_FRAGMENT].map(|stage| {
        store::with_scratch(|scratch| {
            let (sh, _) = compile_program_stage(stage, src, 1, scratch, store::keep())
                .unwrap_or_else(|e| panic!("{}: the shader NIR path refuses stage {stage}: {e:?}", r.name));
            let rec = MaliShader::of(&sh).expect("a Mali record");
            assert_eq!(rec.program, 1, "{}: the stage is the program's", r.name);
            mali_ref::stage_of(&sh)
        })
    });
    Pair { vs: stages[0].take().expect("the vertex stage"), fs: stages[1].take().expect("the fragment stage") }
}

fn assert_snir_matches(r: &Reference) {
    let d = mali_ref::differences(r, &snir_pair(r));
    assert!(d.is_empty(), "{}: the shader NIR path's program differs from Mesa's:\n{}", r.name, d.join("\n"));
}

/// gl_FragCoord (mediump in GLSL ES 1.00): x and y through the pixel
/// coordinate and the y flip of `gl_FbWposYTransform`, z through
/// `LD_VAR_SPECIAL.frag_z`.
#[test]
fn frag_coord_xyz_is_mesas() {
    assert_snir_matches(&Reference::load("deqp_misc_fragcoord_xyz"));
}

/// gl_FragCoord.w (`LD_VAR_SPECIAL.frag_w`) in a division: a program the
/// old path refuses, which the product then compiles on the shader NIR
/// path, also to Mesa's words.
#[test]
fn frag_coord_w_is_mesas_and_the_products() {
    let r = fixture("fragcoord_w");
    assert_snir_matches(&r);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("the product compiles the program");
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "the product's program differs from Mesa's:\n{}", d.join("\n"));
}

/// gl_FrontFacing: `load_front_face`, the primitive flags compared with 0,
/// as the condition of an `if`.
#[test]
fn front_facing_is_mesas() {
    assert_snir_matches(&Reference::load("deqp_ctrlflow_fs_frontfacing"));
}

/// gl_PointCoord: `load_point_coord`, `LD_VAR_SPECIAL.point`, beside a
/// vertex shader that writes gl_PointSize.
#[test]
fn point_coord_is_mesas() {
    assert_snir_matches(&fixture("pointcoord"));
}
