// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vlx_*` reference (Mesa
//! 26.2.1 drm-shim, plan #387 item `vlx-refs`, `docs/notes/mali-vlx-lowering.md`)
//! against the Mali online compiler: the vertex-loop cases "VL-X" of
//! `docs/notes/mali-lowering-schedule.md` 5.6b that had no reference.
//!
//! VL-X is 26 cases: the 12 `loops.*_iterations.{sequence,function_call_inout}_vertex`
//! (all 12 already have references, [`ITERATIONS`], pinned by
//! `tests/mali_deqp_loops2.rs` and `tests/mali_deqp_vsloop3.rs`), the 10
//! `indexing.{tmp_array,matrix_subscript,vector_subscript}` `dynamic` write /
//! `dynamic_loop` read vertex cases, and the 6 `struct.{local,uniform}` (4 of which are NotSupported on the board)
//! `*dynamic_loop*_vertex` cases (two of them, [`SHARED`], have references already). The 10 references here are the shapes
//! `deqp_loops2_vs_idx_*` and `deqp_idxloc_*` did not draw: sources are
//! rebuilt from `es2fShaderIndexingTests.cpp` and `es2fShaderStructTests.cpp`
//! of VK-GL-CTS 05ca62d (templates and parameters line for line; the same
//! rebuild reproduces `deqp_loops2_vs_idx_{mat3_dynw_dlr,tmp_vec4_dynw_dlr,
//! vec3_dynsubw_dlr}` apart from the type, checked by diff).
//!
//! Each reference is in one of two states at the tip, both pinned here
//! (`refusals_pinned`, `compiled_differs_pinned`), so a lowering must move
//! its pin. The ones a lowering takes are `#[ignore]`d `assert_matches`
//! tests at the end.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vlx
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The 12 `*_iterations.{sequence,function_call_inout}_vertex` cases: their
/// references exist already (not redrawn here).
const ITERATIONS: &[&str] = &[
    "deqp_loops2_vs_for_dyn_sequence",
    "deqp_loops2_vs_wh_uni_sequence",
    "deqp_loops2_vs_do_dyn_sequence",
    "deqp_vsloop3_for_uni_sequence",
    "deqp_vsloop3_wh_dyn_sequence",
    "deqp_vsloop3_do_uni_sequence",
    "deqp_loops2_vs_for_uni_function_call_inout",
    "deqp_loops2_vs_wh_dyn_function_call_inout",
    "deqp_loops2_vs_do_uni_function_call_inout",
    "deqp_vsloop3_for_dyn_function_call_inout",
    "deqp_vsloop3_wh_uni_function_call_inout",
    "deqp_vsloop3_do_dyn_function_call_inout",
];

/// The two `struct.uniform.dynamic_loop_*_vertex` shapes are the sources of
/// references that exist already (byte-equal `.vert`): the nested array is
/// `deqp_vsloop2_struct_dyn_nested_array` (110 words, kept outer loop), the
/// struct array `deqp_posvaryres_struct_unif_dloop` (40 words, no loop, two
/// guarded uniform loads; ours is 22 words, see the note's section 4).
const SHARED: &[&str] = &["deqp_vsloop2_struct_dyn_nested_array", "deqp_posvaryres_struct_unif_dloop"];

const NO_ATTRIBUTE: &str = "a varying lane computed from no attribute";
const LOOP_VERTEX: &str = "a loop in a vertex shader";
const EQUAL_LANES: &str = "two varying lanes of equal value";

/// References whose compile is refused, with the refusal's text.
const REFUSED: &[(&str, &str)] = &[
    ("struct_local_dynamic_loop_assignment", NO_ATTRIBUTE),
    ("struct_local_nested_dynamic_loop_assignment", NO_ATTRIBUTE),
    ("struct_local_dynamic_loop_nested_struct_array", LOOP_VERTEX),
    ("struct_local_dynamic_loop_struct_array", LOOP_VERTEX),
    ("vec_vec2_dynsubw_dlr", EQUAL_LANES),
    ("vec_vec4_dynsubw_dlr", EQUAL_LANES),
];

/// References that compile to other words than Mesa's: the words of
/// `vs.varying`, ours and Mesa's (Mesa's has the loop unrolled to a
/// compare-and-select ladder in fp16; ours keeps a loop in fp32,).
const COMPILED_DIFFERS: &[(&str, usize, usize)] = &[
    ("mat2_dynw_dlr", 41, 35),
    ("mat4_dynw_dlr", 119, 107),
    ("tmp_vec2_dynw_dlr", 82, 76),
    ("tmp_vec3_dynw_dlr", 100, 99),
];

fn full(name: &str) -> String {
    format!("deqp_vlx_{name}")
}

#[test]
fn references_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_vlx_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = REFUSED
        .iter()
        .map(|(n, _)| *n)
        .chain(COMPILED_DIFFERS.iter().map(|(n, _, _)| *n))
        .map(str::to_string)
        .collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vlx_* reference has a pin");
    for n in ITERATIONS.iter().chain(SHARED) {
        assert!(dir.join(format!("{n}.expect.json")).exists(), "{n}: the reference of an `iterations` case is gone");
    }
}

#[test]
fn refusals_pinned() {
    let changed: Vec<String> =
        REFUSED.iter().filter_map(|(name, text)| mali_ref::refusal_change(&full(name), text)).collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
fn compiled_differs_pinned() {
    let mut moved = Vec::new();
    for &(name, ours, mesa) in COMPILED_DIFFERS {
        let r = mali_ref::Reference::load(&full(name));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                let want = format!("vs.varying: {ours} words ours, {mesa} reference");
                if !d.iter().any(|l| l.starts_with(&want)) {
                    moved.push(format!(
                        "{name}: expected `{want}`, got:\n{}",
                        d.iter().map(|l| l.lines().next().unwrap_or("")).collect::<Vec<_>>().join("\n")
                    ));
                }
            }
            Err(e) => moved.push(format!("{name}: refused now: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

macro_rules! lowered {
    ($($fn:ident => $name:literal, $why:literal;)*) => {$(
        #[test]
        #[ignore = $why]
        fn $fn() {
            mali_ref::assert_matches(concat!("deqp_vlx_", $name));
        }
    )*};
}

lowered! {
    m_mat2_dynw_dlr => "mat2_dynw_dlr", "ladder in fp16, no loop (mali-vlx-lowering.md X1)";
    m_mat4_dynw_dlr => "mat4_dynw_dlr", "ladder in fp16, no loop (mali-vlx-lowering.md X1)";
    m_tmp_vec2_dynw_dlr => "tmp_vec2_dynw_dlr", "ladder in fp16, no loop (mali-vlx-lowering.md X1)";
    m_tmp_vec3_dynw_dlr => "tmp_vec3_dynw_dlr", "ladder in fp16, no loop (mali-vlx-lowering.md X1)";
    m_vec_vec2_dynsubw_dlr => "vec_vec2_dynsubw_dlr", "kept loop with equal varying lanes (mali-vlx-lowering.md X2)";
    m_vec_vec4_dynsubw_dlr => "vec_vec4_dynsubw_dlr", "kept loop with equal varying lanes (mali-vlx-lowering.md X2)";
    m_struct_local_assignment => "struct_local_dynamic_loop_assignment", "kept loop of CSELs, constant-only lane (mali-vlx-lowering.md X3)";
    m_struct_local_nested_assignment => "struct_local_nested_dynamic_loop_assignment", "kept loop of CSELs, constant-only lane (mali-vlx-lowering.md X3)";
    m_struct_local_nested_array => "struct_local_dynamic_loop_nested_struct_array", "kept loop of MUXes (mali-vlx-lowering.md X4)";
    m_struct_local_struct_array => "struct_local_dynamic_loop_struct_array", "unrolled, no loop (mali-vlx-lowering.md X5)";
}
