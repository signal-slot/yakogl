// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_fscubeharn_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words; plan #435, items fscubeharn-refs, fscubeharn-lower
//! and cubeharn-snir) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md). The old
//! fragment walk refuses each of them at its colour pair
//! (tests/mali_deqp_c/mali_deqp_fscubeharn.rs); the owner's rule of 2026-12-20 sends
//! the shape to this path.
//!
//! The struct-sampler shapes read a `sampler2D` and a `samplerCube` of a
//! structure uniform (`u_var.m0`, `u_var.m1`; nested, `snest`; in an array
//! of structures, `ssia`), split out of the structure at the look-up
//! (from_ir/tex.rs). Their `_both` forms make the same compare chain in
//! the vertex shader, whose look-ups the selection now takes as the
//! fragment shader's (`bi_emit_tex_valhall` does not read the stage;
//! `va_lower_tex` gives a vertex look-up the zero level, `.zero`, and the
//! helper analysis that sets `.skip` is the fragment shader's), and the
//! vertex cube look-up's `cubeface_pan`, `cube_ssel_pan` and
//! `cube_tsel_pan` are selected in the vertex shader too
//! (bifrost_compile.c:2109-2137, every stage).
//!
//! - [`LOWERED`]: the path and the product (the GL core's compile and
//!   link) compile the program to Mesa's words, the product's struct
//!   members compared by value (`differences_members(.., true)`).
//! - every other `deqp_fscubeharn_*` reference: Mesa's words or a refusal as a
//!   gap, on the path and in the product (`mali_ref::unlisted_changes`,
//!   which prints it).
//! - [`OTHER_FAMILIES`]: references of other families with the same
//!   vertex struct-sampler look-ups (`deqp_fsarr_*`), on the path only.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_cubeharn
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
use crate::{es2, mali_ref};

use yakogl::shaderc::online::mali::snir::product;

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* random.texture.*: a cube look-up beside other look-ups */
    "deqp_fscubeharn_rtex139",
    "deqp_fscubeharn_rtex24",
    "deqp_fscubeharn_rtex86",
    /* a structure of a sampler2D and a samplerCube, read in the fragment
     * shader, or in both stages */
    "deqp_fscubeharn_sbasic_both",
    "deqp_fscubeharn_sbasic_frag",
    /* the structure nested in a structure */
    "deqp_fscubeharn_snest_both",
    "deqp_fscubeharn_snest_frag",
    /* the structure in an array of structures */
    "deqp_fscubeharn_ssia_both",
    "deqp_fscubeharn_ssia_frag",
    "deqp_fscubeharn_uapi48",
    "deqp_fscubeharn_uapi51",
];

/// References of other families the vertex struct-sampler look-ups make
/// equal on the path (a sampler array in an array of structures, read in
/// both stages). Their product stays refused at the old walk's colour
/// pair (tests/mali_deqp_b/mali_deqp_fsarr.rs).
const OTHER_FAMILIES: &[&str] = &["deqp_fsarr_arrstruct_both", "deqp_fsarr_init_arrstruct_both"];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(e) => return Err(mali_ref::path_refusal(e)),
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
    let d = es2::compared(&r, mali_ref::differences(&r, &pair));
    Ok(d.into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

/// `name`'s path is Mesa's words, or the failure.
fn path_is_mesa_s(name: &str) -> Option<String> {
    match path_differences(name) {
        Ok(d) if d.is_empty() => None,
        Ok(d) => Some(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
        Err(e) => Some(format!("{name}: the path refuses: {e}")),
    }
}

/// The product's outcome for `name` with gl_ref.py's struct members set
/// (`differences_members(.., true)`, member order not part of the
/// comparison): the reference was drawn with `--uniform-values`.
fn product_by_members(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs)
        .map(|pair| es2::compared(&r, mali_ref::differences_members_but_cap(&r, &pair, true)))
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        bad.extend(path_is_mesa_s(name));
        match product_by_members(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_other_families_vertex_struct_samplers_are_mesa_s_words_on_the_path() {
    let _one = serial();
    let bad: Vec<String> = OTHER_FAMILIES.iter().filter_map(|n| path_is_mesa_s(n)).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A `deqp_fscubeharn_*` reference that [`LOWERED`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes("deqp_fscubeharn_", LOWERED, &[], path_differences, product_by_members);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
