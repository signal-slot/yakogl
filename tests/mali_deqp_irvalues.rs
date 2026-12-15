// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The misc `ir_values` shape (plan #377 lower-irvalues, from spike-res2-3;
//! docs/notes/mali-deqp-misc.md section 3): `uniform_api.random.3` and
//! `.79`, two vertex shaders past the front end's tables, `TooManyValues`
//! at `nir.rs` `MAX_VALUES` (2048 then) and behind it `MAX_LOCALS` (256
//! then). random.79's vertex shader takes 3272 IR values and 391 locals; the
//! tables are now 4608 and 512 (`nir.rs`), with the tables that grew past
//! the stack's room in the scratch arena (`nir_fs.rs` `local_table`,
//! `Fs::grafted`), so `tests/mali_locals.rs`'s survey stays under its
//! 240 KiB.
//!
//! No byte-compare passes yet. random.79's reference
//! (`tools/mali/testdata/deqp_newtext_values_random79`, Mesa 26.2.1's G610
//! drm-shim, `--zero-uniforms`; `tests/mali_deqp_newtext.rs` keeps it) was
//! refused next with "an integer or boolean value" (the vsuniarr2
//! compare-chain IntValue, `nir.rs` `vs_chain_step`, plan #377
//! lower-vsuniarr2-rest). Since plan #494 fix-vs-chain-member16 the chain
//! goes to the mixed worklist model, and the shader stopped at the vertex
//! NIR's node table instead (nir/nodes.rs `MAX_NODES`: each of its
//! statements left its tree in the order until DCE). Since plan #494
//! fix-vs-nodetable a statement's tree takes the slots of the one it
//! replaces (nir/model_mixed.rs `vs_model_mixed`), and the vertex shader
//! stops at an integer or boolean value, past every table;
//! [`random79_is_past_the_tables`] pins it.
//! random.3 has no reference and no pair in the tree: `gl_ref.py` cannot
//! draw its struct sampler members (spike-res2-3), and its pair is in no
//! committed log. So the tables themselves are checked with made shaders
//! that need more than the old ones and compile: [`many_values_compile`],
//! [`many_locals_compile`], and the new caps.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_irvalues
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The tables' refusal (`MaliError::TooManyValues`: the front end's value
/// table and the vertex NIR's node table), which random.79 no longer meets.
const TEXT_NODES: &str =
    "Valhall: a shader of more than 2048 IR values (or 1536 instructions before selection) is not lowered yet";
/// The refusal random.79 stops at once past the tables: its vertex
/// shader's integer or boolean value (`MaliError::IntValue`).
const TEXT_INT: &str = "Valhall: an integer or boolean value is not lowered yet";
/// The locals table's own refusal, which random.79 no longer meets.
const TEXT_LOCALS: &str = "a shader with more than 256 local variables";

const FS: &str = "precision highp float; void main() { gl_FragColor = vec4(1.0); }";

/// `n` float locals no one reads, each a sum of two products of the
/// attribute's lanes: about eight IR values a local, which the walk keeps
/// lanes for and `nir_opt_dce` removes (no immediate, no instruction, so
/// no other table fills first).
fn dead(n: usize) -> String {
    (0..n).map(|i| format!("float z{i} = p.x * p.y + p.z * p.w; ")).collect()
}

fn vs(n: usize) -> String {
    format!("attribute vec4 p; void main() {{ {} gl_Position = p; }}", dead(n))
}

/// `uniform_api.random.79`: past `MAX_VALUES` and `MAX_LOCALS` and past the
/// vertex NIR's node table (plan #494 fix-vs-nodetable), its next refusal
/// is an integer or boolean value of its vertex shader.
#[test]
fn random79_is_past_the_tables() {
    let r = mali_ref::Reference::load("deqp_newtext_values_random79");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(_) => panic!("random.79 now compiles: byte-compare it (mali_deqp_newtext values_random79)"),
        Err(e) => {
            assert!(!e.contains(TEXT_LOCALS), "random.79 still meets the locals table: {e}");
            assert_ne!(e, TEXT_NODES, "random.79 still meets the node table");
            assert_eq!(e, TEXT_INT, "random.79: expected the integer or boolean value's refusal");
        }
    }
}

/// A vertex shader of more than the old 2048 IR values and 256 locals
/// (random.79's size) compiles; with 2048 values it was `TooManyValues`.
#[test]
fn many_values_compile() {
    let n = 400;
    mali_ref::compile_pair(&vs(n), FS).unwrap_or_else(|e| panic!("{n} unread locals: {e}"));
}

/// 512 locals compile in both stages, the 513th is the refusal (its text
/// is still the board logs' and `tools/cts/mali-family-refusals.txt`'s).
#[test]
fn many_locals_compile() {
    let plain = |n: usize, first: &str| -> String {
        (0..n)
            .map(|i| if i == 0 { format!("float a0 = {first}; ") } else { format!("float a{i} = a{}; ", i - 1) })
            .collect()
    };
    let vs =
        |n: usize| format!("attribute vec4 p; void main() {{ {} gl_Position = vec4(a{}); }}", plain(n, "p.x"), n - 1);
    let fs = |n: usize| {
        format!(
            "precision highp float; varying float v; void main() {{ {} gl_FragColor = vec4(a{}); }}",
            plain(n, "v"),
            n - 1
        )
    };
    const VS: &str = "attribute vec4 p; varying float v; void main() { v = p.x; gl_Position = p; }";
    mali_ref::compile_pair(&vs(512), FS).unwrap_or_else(|e| panic!("512 vertex locals: {e}"));
    mali_ref::compile_pair(VS, &fs(512)).unwrap_or_else(|e| panic!("512 fragment locals: {e}"));
    mali_ref::assert_refused(&vs(513), FS, TEXT_LOCALS);
    mali_ref::assert_refused(VS, &fs(513), TEXT_LOCALS);
}
