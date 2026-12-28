// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_fscubeharn_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words; plan #435, items fscubeharn-refs, fscubeharn-lower
//! and cubeharn-snir) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md). The old
//! fragment walk refuses each of them at its colour pair
//! (tests/mali_deqp_fscubeharn.rs); the owner's rule of 2026-12-20 sends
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
//! - [`LOWERED`]: the path compiles the program to Mesa's words; the
//!   product (the GL core's compile and link, `mali_ref::outcome`) gives
//!   Mesa's words too, or, where a gap is named, is still refused at that
//!   gap of the old walk's (the path's program is not what it takes yet).
//! - [`REFUSED`]: the path refuses the program as a gap or gives Mesa's
//!   words (`mali_ref::unlowered_change`; its site when this test was
//!   written is printed, never compared); the product is Mesa's words
//!   when the struct members are compared by value
//!   (`differences_members(.., true)`), so it is not marked Differs.
//! - [`OTHER_FAMILIES`]: references of other families with the same
//!   vertex struct-sampler look-ups (`deqp_fsarr_*`), on the path only.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_cubeharn
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::product;

/// The product's gap (the old walk's) of the programs it still refuses.
const FRAGCOLOR: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

/// A program the path compiles to Mesa's words, and the product's gap
/// (`None`: the product gives Mesa's words too).
struct Lowered {
    name: &'static str,
    product: Option<&'static str>,
}

/// The programs the path compiles to Mesa's words.
const LOWERED: &[Lowered] = &[
    /* random.texture.*: a cube look-up beside other look-ups */
    Lowered { name: "deqp_fscubeharn_rtex139", product: None },
    Lowered { name: "deqp_fscubeharn_rtex24", product: None },
    Lowered { name: "deqp_fscubeharn_rtex86", product: None },
    /* a structure of a sampler2D and a samplerCube, read in the fragment
     * shader, or in both stages */
    Lowered { name: "deqp_fscubeharn_sbasic_both", product: None },
    Lowered { name: "deqp_fscubeharn_sbasic_frag", product: None },
    /* the structure nested in a structure */
    Lowered { name: "deqp_fscubeharn_snest_both", product: Some(FRAGCOLOR) },
    Lowered { name: "deqp_fscubeharn_snest_frag", product: Some(FRAGCOLOR) },
    /* the structure in an array of structures */
    Lowered { name: "deqp_fscubeharn_ssia_both", product: Some(FRAGCOLOR) },
    Lowered { name: "deqp_fscubeharn_ssia_frag", product: Some(FRAGCOLOR) },
];

/// A program the path still refuses: its name, the path's refusal when
/// the test was written (a site of its own), and the product's gap.
struct Refused {
    name: &'static str,
    path: &'static str,
    product: &'static str,
}

/// The programs the path still refuses, each at a site of its own (both
/// are the structure-uniform work of plan #494, snir-struct-uniform).
const REFUSED: &[Refused] = &[
    /* a samplerCube declared after a structure of matrices */
    Refused {
        name: "deqp_fscubeharn_uapi48",
        path: "a sampler uniform after a uniform of a structure type",
        product: FRAGCOLOR,
    },
    /* a structure of a samplerCube and a vec3, both read */
    Refused {
        name: "deqp_fscubeharn_uapi51",
        path: "a structure holding a sampler and a value of the uniform block",
        product: FRAGCOLOR,
    },
];

/// References of other families the vertex struct-sampler look-ups make
/// equal on the path (a sampler array in an array of structures, read in
/// both stages). Their product stays refused at the old walk's colour
/// pair (tests/mali_deqp_fsarr.rs).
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
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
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
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true))
}

/// The product of `name` gives Mesa's words, or the failure.
fn product_is_mesa_s(name: &str) -> Option<String> {
    match mali_ref::outcome(name) {
        Ok(d) if d.is_empty() => None,
        Ok(d) => Some(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
        Err(e) => Some(format!("{name}: the product refuses: {e}")),
    }
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for l in LOWERED {
        bad.extend(path_is_mesa_s(l.name));
        match l.product {
            None => bad.extend(product_is_mesa_s(l.name)),
            Some(gap) => bad.extend(mali_ref::refusal_change(l.name, gap)),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_refused_pair_is_a_gap_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        /* the product compiles both now, and gives Mesa's words when the
         * struct members are compared by value, not in order */
        bad.extend(mali_ref::unlowered_change(name, &product_by_members(name), mali_ref::Product::Equal, r.product));
        bad.extend(mali_ref::unlowered_change(name, &path_differences(name), mali_ref::Product::Equal, r.path));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_other_families_vertex_struct_samplers_are_mesa_s_words_on_the_path() {
    let _one = serial();
    let bad: Vec<String> = OTHER_FAMILIES.iter().filter_map(|n| path_is_mesa_s(n)).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The tables name every `deqp_fscubeharn_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_fscubeharn_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> =
        LOWERED.iter().map(|l| l.name.to_string()).chain(REFUSED.iter().map(|r| r.name.to_string())).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_fscubeharn_* reference once");
}
