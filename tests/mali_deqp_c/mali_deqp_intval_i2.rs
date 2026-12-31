// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//!
//! INTVAL I2, step B (plan #435, item intval-i2-nir): the vertex statement
//! chains of `dEQP-GLES2.functional.uniform_api.random.3` (144 compare
//! factors) and `.random.79` (69), `tools/mali/testdata/deqp_ivtex_rand3*`
//! and `deqp_ivtex_rand79*`, against Mesa 26.2.1.
//!
//! Mesa has no bound on the factors of a product (each statement `v *=
//! compare_x(..)` is one more `fmul`). nir/mask_chain.rs held 32
//! (`MAX_MASK_CHAIN`, a `u32` bit per factor), and the 33rd statement was
//! refused with the integer/boolean text. It holds 192 now (a bit set,
//! `Bits`), and nir/model_mixed.rs takes the tree of every leaf of them.
//! The tree is made again at each statement; where an earlier statement's
//! join reads a pair of fp16 lanes, nir/vectorize16.rs no longer moves the
//! pair after that reader (`uniform_api.random.3` at its 32nd statement: an
//! `FABS` read the two-lane `fadd` before it stood, a back-end defect).
//!
//! What was measured on the old walks, cutting each case's `main` after its
//! first k statements and drawing the cut pair on Mesa's drm-shim
//! (`tools/mali/deqp_ref.sh`, the case's plain fragment shader):
//!
//! * `random.3` is byte-equal up to k = 30 and `random.79` up to k = 24.
//!   After that the vertex NIR's node table (nir/types.rs `MAX_NODES`,
//!   1536) has no new slot: the trees each statement replaced left theirs
//!   (nir/nodes.rs `Nir::slot`), and a node in a slot taken again comes
//!   out one instruction off (`FADD_IMM.v2f16` of a texel's second pair
//!   after the first pair's `FMAX`, where Mesa has both `FADD_IMM` first).
//!   With a table of 4096 every cut of `random.3` up to k = 45 is
//!   byte-equal.
//! * Past that the cases stop at the tables behind the chain: the vertex
//!   node table (`random.3` from k = 47, `random.79` from k = 38), the
//!   scratch arena, the back end's 1536-instruction table, and the
//!   scheduler's 512-instruction block (sched.rs `MAX_BLOCK_INSTRS`; Mesa's
//!   varying programs are one block of 1474 and 860 instructions).
//!   `random.79`'s own fragment shader (825 instructions) is refused at
//!   the fragment walk's table too.
//!
//! So the old walks compile neither whole reference, and
//! [`refusals_pinned`] holds each to the table that refuses it. The shader
//! NIR path (the default build) compiles both: [`rand3_matches`] runs
//! there, and [`rand79_matches`] stays ignored for its reference's FAU
//! words (below). [`long_chains_compile`] pins what this step
//! lifted: cuts of more than 32 factors compile.
//!
//! The references were drawn with `--uniform-values`. `random.3`'s has
//! every struct member set, so its FAU words are compared with the members'
//! values (`mali_ref::differences_members`). `random.79`'s holds 0 in those
//! words, and `tests/mali_deqp_nir/mali_deqp_intval_i1.rs` compares it so;
//! [`rand79_matches`] compares with the values set, so it differs in the
//! FAU words alone.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_intval_i2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

const TOO_LARGE: &str =
    "Valhall: a shader of more than 2048 IR values (or 1536 instructions before selection) is not lowered yet";
const INT_VALUE: &str = "Valhall: an integer or boolean value is not lowered yet";

/// A fragment shader that reads the cases' varying and nothing else
/// (`random.3`'s own).
const PLAIN_FS: &str = "varying mediump float v_vtxOut;\n\
    void main (void) { gl_FragColor = vec4(v_vtxOut, v_vtxOut, v_vtxOut, 1.0); }\n";

/// `vs` with only its first `k` statements `v_vtxOut *= ..` kept.
fn cut(vs: &str, k: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    for l in vs.lines() {
        if l.trim_start().starts_with("v_vtxOut *=") {
            n += 1;
            if n > k {
                continue;
            }
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// The statements `v_vtxOut *= ..` of `vs`.
fn statements(vs: &str) -> usize {
    vs.lines().filter(|l| l.trim_start().starts_with("v_vtxOut *=")).count()
}

fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name} is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name} differs from its reference:\n{}", d.join("\n"));
}

/// `uniform_api.random.3`: 144 factors, Mesa's varying program one block
/// of 1474 instructions.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
#[cfg_attr(
    all(feature = "report-es2", mali_snir),
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn rand3_matches() {
    assert_matches_members("deqp_ivtex_rand3");
}

/// `uniform_api.random.79`: 69 factors in the vertex shader (860
/// instructions), the same chain in the fragment shader (825).
#[test]
#[ignore = "the reference's struct-member uniform words are 0 and this test compares them set (the code words are equal; mali_deqp_nir intval_i1 compares it as drawn); the old walks refuse the pair"]
fn rand79_matches() {
    assert_matches_members("deqp_ivtex_rand79");
}

/// Each case's shaders are refused at a table (the vertex shader against a
/// plain fragment shader, the fragment shader against a plain vertex
/// shader), no longer at the chain of more than 32 factors: refused with
/// the integer value's text again ([`INT_VALUE`]), or with no gap's
/// message, it fails. A shader that compiles now, or one refused at another
/// gap (the table lifted, a later one met), is printed: the change that
/// makes it moves its test out of the ignored ones.
#[test]
fn refusals_pinned() {
    const PLAIN_VS: &str = "attribute highp vec4 a_position;\nvarying mediump float v_vtxOut;\n\
        void main (void) { gl_Position = a_position; v_vtxOut = 1.0; }\n";
    let mut changed = Vec::new();
    for n in [3, 79] {
        let r = mali_ref::Reference::load(&format!("deqp_ivtex_rand{n}"));
        for (stage, vs, fs) in [("vertex", r.vs.as_str(), PLAIN_FS), ("fragment", PLAIN_VS, r.fs.as_str())] {
            if stage == "fragment" && n == 3 {
                continue; /* random.3's fragment shader is the plain one */
            }
            match mali_ref::compile_pair(vs, fs) {
                Err(e) if e == TOO_LARGE => {}
                Err(e) if e.contains(INT_VALUE) || !mali_ref::is_gap(&e) => {
                    changed.push(format!("random.{n}'s {stage} shader: refused with {e}"))
                }
                Err(e) => println!("random.{n}'s {stage} shader: refused at another gap: {e}"),
                Ok(_) => println!("random.{n}'s {stage} shader compiles now"),
            }
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// Cuts of both cases with more than 32 factors compile (each was refused
/// with [`INT_VALUE`] at its 33rd statement): `random.3` up to 46
/// statements, `random.79` up to 37, the last before the node table.
#[test]
fn long_chains_compile() {
    for (n, last) in [(3, 46), (79, 37)] {
        let r = mali_ref::Reference::load(&format!("deqp_ivtex_rand{n}"));
        assert!(statements(&r.vs) > last, "random.{n} has more than {last} statements");
        for k in [33, last] {
            match mali_ref::compile_pair(&cut(&r.vs, k), PLAIN_FS) {
                Ok(_) => {}
                Err(e) => panic!("random.{n} cut after {k} statements is refused: {e}"),
            }
        }
        /* the next cut meets the node table, not the chain */
        if let Err(e) = mali_ref::compile_pair(&cut(&r.vs, last + 1), PLAIN_FS) {
            assert_ne!(e, INT_VALUE, "random.{n} cut after {} statements", last + 1);
        }
    }
}
