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
//! random.79's reference
//! (`tools/mali/testdata/deqp_newtext_values_random79`, Mesa 26.2.1's G610
//! drm-shim, `--zero-uniforms`; `tests/mali_deqp_d/mali_deqp_newtext.rs` keeps it)
//! is byte-equal on the shader NIR path: `mali_deqp_newtext::values_random79`
//! (target `mali_deqp_d`) compares it, so this file has no byte-compare of its
//! own. The old walks (`mali-old-walks`) still refuse it, with
//! `TooManyValues`' text.
//!
//! The old walks' history: past the two tables it was
//! refused next with "an integer or boolean value" (the vsuniarr2
//! compare-chain IntValue, `nir.rs` `vs_chain_step`, plan #377
//! lower-vsuniarr2-rest). Since plan #494 fix-vs-chain-member16 the chain
//! goes to the mixed worklist model, and the shader stops at the vertex
//! NIR's node table instead (nir/nodes.rs `MAX_NODES`: each of its
//! statements leaves its tree in the order until DCE), whose refusal has
//! the front end's `TooManyValues` text. Since plan #494 fix-vs-nodetable
//! the tree a statement replaces leaves that table (nir/nodes.rs
//! `Nir::leave`), and the shader stopped behind it at "an integer or boolean
//! value" again (a vertex bool chain no model took).
//! On the old walks `random79_is_past_the_tables` pins that the refusal is a
//! gap and not the locals table's.
//! random.3 had no pair and no reference when this file was made
//! (spike-res2-3); both are now `tools/mali/testdata/deqp_snir_scratch_r3`.
//! It is byte-equal on the shader NIR path in the product's scratch
//! (`tests/mali_snir_aoa_arena.rs`). The old walks' tables themselves are
//! checked here with made shaders that need more than the old ones and
//! compile: [`many_values_compile`], [`many_locals_compile`], and the new
//! caps.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_irvalues::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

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

/// `uniform_api.random.79` on the old walks (the shader NIR path's words are
/// `mali_deqp_newtext::values_random79`'s to compare, target `mali_deqp_d`):
/// past `MAX_VALUES` and `MAX_LOCALS`, it never
/// meets either table again; its next refusal is a gap (printed), or it
/// compiles (printed). It was past the vertex NIR's node table too while
/// its chain stopped at the 33rd compare factor; with chains of more than
/// 32 factors taken (plan #435 intval-i2-nir) its vertex shader walks on
/// and meets that table at its 38th statement (tests/mali_deqp_c/mali_deqp_intval_i2.rs),
/// which is a gap.
#[cfg(not(mali_snir))]
#[test]
fn random79_is_past_the_tables() {
    let r = mali_ref::Reference::load("deqp_newtext_values_random79");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(_) => println!("random.79 compiles now: byte-compare it (mali_deqp_newtext values_random79)"),
        Err(e) => {
            assert!(!e.contains(TEXT_LOCALS), "random.79 still meets the locals table: {e}");
            assert!(mali_ref::is_gap(&e), "random.79: refused with no gap's message: {e}");
            println!("random.79: refused behind the tables: {e}");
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
