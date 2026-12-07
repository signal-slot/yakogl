// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mesa 26.2.1 references of the dEQP-GLES2 `shaders.indexing.*` cases
//! whose first refusal is a loop text and which index a local array, a
//! vector, a matrix, a uniform or a varying array at the loop's counter
//! (steps S2, S7 and S11 of `docs/notes/mali-loops-lowering.md`; plan #387
//! item idxloc-ref), and the four `struct` loops of S7. One reference per
//! shape of `docs/notes/mali-deqp-idxloc.md`, for a type no
//! `deqp_loops*_idx_*` reference covers. Each was drawn on Mesa's drm-shim
//! with `tools/mali/deqp_ref.sh --instrument shim`; the sources are rebuilt
//! from the dEQP generators (`es2fShaderIndexingTests.cpp`,
//! `es2fShaderStructTests.cpp`), as each `.license` says.
//!
//! [`refusals_pinned`] asserts each refused pair's exact first refusal;
//! [`matched`] byte-compares [`MATCHED`], [`differences_pinned`] pins
//! [`DIFFERS`]. The note gives the refusal measured
//! after the loop (the loop folded by hand) per shape. The lowering that
//! lifts one moves its entry from [`REFUSALS`] to [`MATCHED`] in the same
//! commit. Mesa keeps a loop in eight of them (`fs_tmp_float_cd`,
//! `fs_vec2_dl_static`, `fs_vec3_component_dl`, `vs_vec3_dl_component` and
//! the four `fs_struct_*`): those carry the pass counter the walk adds, so
//! compare them with `CapEdit` as `tests/mali_deqp_loops.rs` says; the other
//! ten have no loop in Mesa's words and are plain
//! [`mali_ref::assert_matches`]. `fs_struct_uni_nested_array` has
//! struct-member uniforms: its compare needs its name in `mali_ref`'s
//! `STRUCT_VALUES`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_idxloc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::LoopMediump`.
const LOOP_MEDIUMP: &str =
    "a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge)";

/// The arithmetic refusal of a fragment shader.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs)";
/// A gl_FragColor lane that is not the varying's own or a constant.
const FRAGCOLOR: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
/// A uniform read at a run-time index of another form.
const UNIFORM_INDEXED: &str = "a uniform read at a run-time index other than a float array's element or a mediump fragment shader's vec4 array first in the block read once, indexed by an int uniform,";
/// Control flow.
const CTRL: &str = "control flow (if, a loop, a return before the end)";
/// A loop past Mesa's unroll limits.
const UNROLL: &str = "a loop past Mesa's unroll limits or with two run-time breaks, or a kept loop with more than two breaks, a continue other than the step's at its top or the colour written inside,";
/// A constant product Mesa's algebraic rules move or fold (the next refusal
/// of the vertex references once the unrolled counter's integer constants
/// fold, ConstantFold step A).
const CONST_PRODUCT: &str = "a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add)";

/// Every reference (without the `deqp_idxloc_` prefix) still refused, with the
/// first refusal of its pair at the tip, without the "Valhall: " prefix and
/// the " is not lowered yet" suffix.
const REFUSALS: &[(&str, &str)] = &[
    ("fs_mat2_dd", ARITH),
    ("fs_mat3_dl_sl", FRAGCOLOR),
    ("fs_struct_loop_assign", LOOP_MEDIUMP),
    ("fs_struct_nested_array", LOOP_MEDIUMP),
    ("fs_struct_nested_loop_assign", CTRL),
    ("fs_struct_uni_nested_array", LOOP_MEDIUMP),
    ("fs_tmp_float_cd", LOOP_MEDIUMP),
    ("fs_uni_vec3", UNIFORM_INDEXED),
    ("fs_var_float_sd", ARITH),
    ("fs_var_vec3_sd", ARITH),
    ("fs_vec2_dl_static", UNROLL),
    ("fs_vec3_component_dl", ARITH),
    ("vs_mat2_dl_d", CONST_PRODUCT),
    ("vs_tmp_vec2_dl_sl", CONST_PRODUCT),
];

/// References whose pair compiles and matches Mesa's words byte for byte
/// (`mali_ref::assert_matches`). `fs_tmp_vec3_sl_dl`: a mediump loop that
/// reads a local array by its counter under a run-time bound, unrolled by
/// the array's length (nir_fs.rs `read_trips`; docs/notes/mali-deqp-loops.md
/// section 15). `fs_tmp_vec2_dl_sl`: its second fp16 `FMA` took its
/// operands in the other order until the pair's `fmul(#a, fmul(b, #c))` was
/// reassociated as nir_opt_algebraic.py:2406 does, the folded constant
/// first (nir_fs.rs `walk_nodes`; plan #387 mali-train-fsunires, step FR1).
/// `vs_var_float_dl_s`: `coords = coords * 0.5` at fp16, each pass's
/// constants folded and `var[2]`, `var[3]` one two-lane product (nir.rs
/// `vs_chain16`, `vectorize_cprod16`; docs/notes/mali-deqp-constop.md
/// section 17).
const MATCHED: &[&str] = &["fs_tmp_vec3_sl_dl", "fs_tmp_vec2_dl_sl", "vs_var_float_dl_s"];

fn refusal(name: &str) -> Result<(), String> {
    let r = mali_ref::Reference::load(&format!("deqp_idxloc_{name}"));
    mali_ref::compile_pair(&r.vs, &r.fs).map(|_| ())
}

#[test]
fn refusals_pinned() {
    for (name, text) in REFUSALS {
        match refusal(name) {
            Ok(()) => panic!("{name} now compiles: add its byte compare and move it to MATCHED"),
            Err(e) => assert_eq!(
                e.strip_prefix("Valhall: ").and_then(|e| e.strip_suffix(" is not lowered yet")),
                Some(*text),
                "{name}: the refusal moved: {e}"
            ),
        }
    }
}

/// The compares that become the gate once a refusal is lifted (`--ignored`).
/// Each fails at the tip with its refusal.
#[test]
#[ignore = "refused at the tip: steps S2, S7 and S11 of mali-loops-lowering.md, then the next refusals of mali-deqp-idxloc.md"]
fn compares() {
    for (name, _) in REFUSALS {
        mali_ref::assert_matches(&format!("deqp_idxloc_{name}"));
    }
}

/// References that compile at the tip with other words than Mesa's. Not
/// refused, so not in [`REFUSALS`]. `vs_vec3_dl_component` (plan #402
/// `lower-vsloop4`, the VL4-D form of `docs/notes/mali-deqp-vsloop4.md`):
/// Mesa's instructions with the kept-loop cap's (`vs.varying` 36 words
/// ours, 33 Mesa's), some of them in another order, as
/// `deqp_vsloop4_idx_vec3_dl_direct`.
const DIFFERS: &[&str] = &["vs_vec3_dl_component"];

#[test]
fn differences_pinned() {
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_idxloc_{name}"));
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        assert!(!mali_ref::differences(&r, &pair).is_empty(), "{name}: now byte-equal; add it to MATCHED");
    }
}

#[test]
fn matched() {
    for name in MATCHED {
        mali_ref::assert_matches(&format!("deqp_idxloc_{name}"));
    }
}

#[test]
fn matched_compile() {
    for name in MATCHED {
        refusal(name).unwrap_or_else(|e| panic!("{name} is MATCHED but is refused: {e}"));
    }
}

#[test]
fn references_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.strip_prefix("deqp_idxloc_").and_then(|n| n.strip_suffix(".expect.json")).map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = REFUSALS
        .iter()
        .map(|(n, _)| n.to_string())
        .chain(MATCHED.iter().chain(DIFFERS).map(|n| n.to_string()))
        .collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_idxloc_* reference is not listed, or the other way round");
}
