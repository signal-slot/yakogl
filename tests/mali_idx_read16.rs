// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fp16 read ladder of a run-time index (design-indexing item IDX-2,
//! part B1): the dEQP-GLES2 `shaders.indexing.{tmp_array,matrix_subscript,
//! vector_subscript}.*_dynamic*_read_fragment` cases of a mediump local
//! array, matrix or vector read at a `uniform int` index (or a kept loop's
//! counter). Mesa's indirect-deref lowering (`nir_lower_indirect_derefs`,
//! `nir_vector_extract`) makes the read a ladder of selects on 32-bit
//! compares of the index: `ICMP_OR.s32.lt.m1` against 1, 3 and 2, each mask
//! read by `MUX.v2i16` through its low half, over fp16 pairs or lanes
//! (`MUX.v2i16 r10, r2, r0, r9.h00`). The fragment walk takes such a select
//! of fp16 or mediump varying sides (`nir_fs/instr_int.rs`' `Bcsel` arm),
//! and the pair graph makes its compare as one node (`nir_fs/lane_tree.rs`
//! `int_mask`, `icmp_node`), placed right before its first select as
//! `nir_move_comparisons` places it. The leftover lanes of two `vec3`
//! products pair across their instructions as `nir_opt_vectorize` pairs
//! them (`nir_fs/mates.rs` `lone_mates`; `mat3_sd`'s `FMA.v2f16 r4, r0.h10,
//! u3.w1, 0x0.neg`).
//!
//! The references `tools/mali/testdata/deqp_idx_read16_*` were drawn on
//! Mesa 26.2.1's drm-shim with `tools/mali/deqp_ref.sh --instrument shim`
//! from the program pairs of `tools/cts/deqp-es2-programs.sh`:
//!
//! - `tmp_vec4_sd`: `tmp_array.vec4_static_write_dynamic_read_fragment`;
//! - `mat3_sd`: `matrix_subscript.mat3_static_write_dynamic_read_fragment`;
//! - `vec4_direct_d`:
//!   `vector_subscript.vec4_direct_write_dynamic_subscript_read_fragment`;
//! - `vec2_ss_dl`:
//!   `vector_subscript.vec2_static_subscript_write_dynamic_loop_subscript_read_fragment`,
//!   whose loop Mesa keeps: compared with the kept-loop cap's edits
//!   ([`CapEdit`], the form of `tests/mali_deqp_loopundef.rs`);
//! - `vec2_dl_d`, `vec4_comp_d`: two cases left refused ([`PINNED`]).
//!
//! `contract` checks every `deqp_idx_read16_*` reference on disk
//! (`mali_ref::assert_contract`); [`PINNED`] holds the references of the
//! B1 cases this lowering leaves refused, each with its refusal and site.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_idx_read16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references byte-equal to Mesa's words.
const MATCHED: &[&str] = &["tmp_vec4_sd", "mat3_sd", "vec4_direct_d"];

#[test]
fn matched() {
    for name in MATCHED {
        mali_ref::assert_matches(&format!("deqp_idx_read16_{name}"));
    }
}

/// One change the kept-loop cap makes to a Mesa 26.2.1 fragment program, as
/// `tests/mali_deqp_loopundef.rs`' `CapEdit`: positions are of the result,
/// the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap inserted here: the pre-header's `IADD_IMM.i32
    /// .reconverge rc, 0x0, #0x1000`, the header's `IADD_IMM.i32 rc, rc^,
    /// #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`.
    Add(usize, u64),
    /// The reference's word here, rewritten: the counter's start losing the
    /// pre-header's `.reconverge`, the head test's third source `rs^`, a
    /// register the counter moved, a branch offset over the cap's words.
    Fix(usize, u64),
}

/// The words of the cap ([`CapEdit::Add`]), whatever their registers.
fn cap_word(w: u64) -> bool {
    let start = w & 0xffff_00ff_ffff_ffff == 0x5110_0000_0010_00c0;
    let step = w & 0xffff_00ff_ffff_ff00 == 0x0110_00ff_ffff_ff00;
    let stop = w & 0xffff_00ff_ffff_ff00 == 0x00f8_0004_80c0_c000;
    start || step || stop
}

/// `json` with the words of its `fs.fragment` region edited by `edits`.
fn capped_json(json: &str, edits: &[CapEdit]) -> String {
    let region = json.find("\"fs.fragment\"").expect("an fs.fragment region");
    let open = region + json[region..].find("\"words\": [").expect("its words") + "\"words\": [".len();
    let close = open + json[open..].find(']').expect("the end of its words");
    let mut words: Vec<u64> =
        json[open..close].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect();
    for &e in edits {
        match e {
            CapEdit::Add(at, w) => {
                assert!(cap_word(w), "{e:?}: {w:016x} is not a word of the loop cap");
                words.insert(at, w);
            }
            CapEdit::Fix(at, w) => {
                assert_ne!(words[at], w, "{e:?}: the reference already has the word");
                words[at] = w;
            }
        }
    }
    let list: Vec<String> = words.iter().map(|w| format!("\n    \"{w:016x}\"")).collect();
    format!("{}{}\n   {}", &json[..open], list.join(","), &json[close..])
}

/// `vec2_ss_dl`: `res += tmp[i]` in the loop `ui_two` keeps, one
/// `ICMP_OR.s32.lt.m1` of the counter against 1 and one `MUX.v2i16` of the
/// two lanes a pass. The cap's three words follow the counter's start and
/// move every register after r3 up by one.
const VEC2_SS_DL: &[CapEdit] = &[
    CapEdit::Fix(4, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(5, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Add(6, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(7, 0x00f8c50480c0c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(8, 0x00f8c50280458403), // ICMP_OR.s32.ge.m1 r5, r3, u2.w0, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, u2.w0, 0x0)
    CapEdit::Fix(9, 0x501fc02000000545), // BRANCHZ.reconverge r5^.h0, offset:5 (Mesa: BRANCHZ.reconverge r4^.h0, offset:5)
    CapEdit::Fix(10, 0x00f8c5049cc0c403), // ICMP_OR.s32.lt.m1 r5, r3, 0x1000000.b3, 0x0 (Mesa: .. r4, ..)
    CapEdit::Fix(11, 0x00b9c50100450001), // MUX.v2i16 r5, r1.h00, r0.h00, r5^.h00 (Mesa: MUX.v2i16 r4, .., r4^.h00)
    CapEdit::Fix(12, 0x00a5c20000004542), // FADD.v2f16 r2, r2^.h00, r5^.h00 (Mesa: FADD.v2f16 r2, r2^.h00, r4^.h00)
    CapEdit::Fix(14, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: offset:-7)
];

/// The kept-loop references, byte-equal to Mesa's words with the cap's edits.
const CAPPED: &[(&str, &[CapEdit])] = &[("vec2_ss_dl", VEC2_SS_DL)];

#[test]
fn capped() {
    for (name, edits) in CAPPED {
        let full = format!("deqp_idx_read16_{name}");
        let r = mali_ref::Reference::load(&full);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{full}: the pair is refused: {e}"));
        let r = mali_ref::Reference { json: capped_json(&r.json, edits), ..r };
        let d = mali_ref::differences(&r, &pair);
        assert!(d.is_empty(), "{full}: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
    }
}

/// The B1 cases left refused, one reference per cause, with the text of
/// their refusal (a gap's, `mali_ref::is_gap`). The lowering that lifts one
/// moves it to [`MATCHED`] or [`CAPPED`] in the same commit.
///
/// - `vec2_dl_d`
///   (`vector_subscript.vec2_dynamic_loop_subscript_write_dynamic_subscript_read_fragment`,
///   and its `vec4` twin): the ladder's sides are the phis of the lanes a
///   kept loop wrote (`tmp[i] = coords.x`), read after it. The pairing of
///   the loop's fp16 phis leaves those phis without a value, a back-end
///   defect at `nir_fs/words.rs` `src32`'s fp16 phi arm (`IrIndex`), so the
///   select keeps the `Arithmetic` refusal of `nir_fs/instr_int.rs`'
///   `Bcsel` arm.
/// - `vec4_comp_d`
///   (`vector_subscript.vec4_component_write_dynamic_subscript_read_fragment`;
///   `vec4_static_subscript_write_dynamic_subscript_read`,
///   `matrix_subscript.mat{3,4}_{static,dynamic}_loop_write_dynamic_read`
///   refuse at the same site): the colour's scalar products `coords.y *
///   0.5` and `coords.z * 0.25` are paired by `nir_fs/mates.rs` `mates`,
///   whose rule shares two lanes of one varying load from different
///   aligned pairs, so `nir_fs/vectorise.rs`' pair of two varying lanes
///   meets lanes 1 and 2 of one load (`ColourForm`). Mesa pairs `z` and
///   `w`, one conversion's value, and leaves `y` alone (`FMA.v2f16 r2,
///   r0.h11, 0x38000000.h11, 0x0.neg`, `FMA.v2f16 r1, r1^, u4.w0, 0x0.neg`).
const PINNED: &[(&str, &str)] = &[
    ("vec2_dl_d", "arithmetic other than +, -, * and a dot or matrix product"),
    ("vec4_comp_d", "a gl_FragColor lane other than the varying's own lane or a constant"),
];

#[test]
fn pinned() {
    let moved: Vec<String> = PINNED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_idx_read16_{name}"), text))
        .collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// The contract of every `deqp_idx_read16_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let capped: Vec<&str> = CAPPED.iter().map(|c| c.0).collect();
    mali_ref::assert_contract("deqp_idx_read16_", MATCHED, &capped);
}
