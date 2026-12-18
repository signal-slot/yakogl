// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A read at a run-time index of a mediump local in a fragment shader
//! (dEQP-GLES2 `shaders.indexing.tmp_array.*_write_dynamic_read_fragment`,
//! `matrix_subscript.*_write_dynamic_read_fragment` and
//! `vector_subscript.*_write_dynamic*_subscript_read_fragment`; plan #494
//! item fix-idx2-read16, the fp16 read ladder of design-indexing's IDX-2).
//!
//! `nir_lower_indirect_derefs` turns `arr[ui_one]` into a ladder of selects
//! on the index's 32-bit compares (`idx < 1`, `idx < 3`, `idx < 2` for four
//! elements). Each select is an fp16 one whose sides are fp16 lanes or a
//! mediump varying's lanes as loaded, and reads the compare's mask through
//! its low half: `ICMP_OR.s32.lt.m1 r9, u2.w0, 0x1000000.b3, r8`, then
//! `MUX.v2i16 r10, r2, r0, r9.h00` (the `0x0` third source is a `MOV.i32`,
//! the uniform and the constants being of two FAU pages). The walk's `Bcsel`
//! arm (nir_fs/instr_int.rs) makes the select and takes the program through
//! the route of a loop unrolled by the array it reads (`read16`), whose
//! `vectorize16` pairs the selects of one mask (nir_fs/vector16.rs).
//!
//! The four references were drawn on Mesa's drm-shim with
//! `tools/mali/deqp_ref.sh --instrument shim` from the pairs dEQP writes:
//!
//! * `tmp_vec4` (`tmp_array.vec4_static_write_dynamic_read_fragment`) and
//!   `vec4_direct` (`vector_subscript.vec4_direct_write_dynamic_subscript_
//!   read_fragment`): byte-equal ([`MATCHED`]).
//! * `vec2_dynloop` (`vector_subscript.vec2_static_subscript_write_dynamic_
//!   loop_subscript_read_fragment`): Mesa keeps the loop, so the program
//!   carries the pass counter the walk adds (nir_fs.rs `loop_cap_limit`, a
//!   deliberate deviation from Mesa). It is Mesa's words plus the cap's
//!   edits, every other word, region and fact byte for byte ([`CAPPED`], the
//!   form of `tests/mali_deqp_loopundef.rs`).
//! * `mat3` (`matrix_subscript.mat3_static_write_dynamic_read_fragment`):
//!   compiles with other words ([`DIFFERS`]). A matrix column is a NIR
//!   `vec3` of lanes of different products, and Mesa's select of columns
//!   stays a `vec2` and a scalar (`nir_lower_alu_width` splits it; nothing
//!   scalarises it), its sides the `MKVEC.v2i16` of two lanes; Mesa also
//!   stands the three ladders' `idx < 2` compares first. The walk makes a
//!   select a lane and pairs only lanes of one value, so its selects of a
//!   column stay apart, in the ladders' order.
//!
//! `contract` checks every `deqp_idx_read16_*` reference on disk
//! (`mali_ref::assert_contract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_idx_read16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// References whose pair compiles and matches Mesa's words byte for byte.
const MATCHED: &[&str] = &["tmp_vec4", "vec4_direct"];

/// References that compile with other words than Mesa's (the module text).
const DIFFERS: &[&str] = &["mat3"];

/// One change the kept-loop cap makes to a Mesa 26.2.1 fragment program, as
/// `tests/mali_deqp_loopundef.rs` `CapEdit`: positions are of the result,
/// the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap inserted here: the pre-header's `IADD_IMM.i32
    /// .reconverge rc, 0x0, #0x1000`, the header's `IADD_IMM.i32 rc, rc^,
    /// #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`.
    Add(usize, u64),
    /// The reference's word here, rewritten: the counter's start losing
    /// the `.reconverge` the pre-header's last word takes, the head test's
    /// third source `rs^`, a register the cap moved, a branch offset over
    /// the cap's words.
    Fix(usize, u64),
}

/// The words of the cap ([`CapEdit::Add`]), whatever their registers.
fn cap_word(w: u64) -> bool {
    let start = w & 0xffff_00ff_ffff_ffff == 0x5110_0000_0010_00c0;
    let step = w & 0xffff_00ff_ffff_ff00 == 0x0110_00ff_ffff_ff00;
    let stop = w & 0xffff_00ff_ffff_ff00 == 0x00f8_0004_80c0_c000;
    start || step || stop
}

/// The words of `json`'s `fs.fragment` region with `edits` applied, written
/// back into a copy of `json`.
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

/// `res += coords[i]` in the kept loop, `coords` a `vec2` written before
/// it: one `MUX.v2i16` on the counter's `idx < 1` mask. The cap's three
/// words follow the counter's start and move the registers after r3 up by
/// one.
const VEC2_DYNLOOP: &[CapEdit] = &[
    CapEdit::Fix(4, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(5, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Add(6, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(7, 0x00f8c50480c0c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(8, 0x00f8c50280458403), // ICMP_OR.s32.ge.m1 r5, r3, u2.w0, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, u2.w0, 0x0)
    CapEdit::Fix(9, 0x501fc02000000545), // BRANCHZ.reconverge r5^.h0, offset:5 (Mesa: BRANCHZ.reconverge r4^.h0, offset:5)
    CapEdit::Fix(10, 0x00f8c5049cc0c403), // ICMP_OR.s32.lt.m1 r5, r3, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r4, r3, 0x1000000.b3, 0x0)
    CapEdit::Fix(11, 0x00b9c50100450001), // MUX.v2i16 r5, r1.h00, r0.h00, r5^.h00 (Mesa: MUX.v2i16 r4, r1.h00, r0.h00, r4^.h00)
    CapEdit::Fix(12, 0x00a5c20000004542), // FADD.v2f16 r2, r2^.h00, r5^.h00 (Mesa: FADD.v2f16 r2, r2^.h00, r4^.h00)
    CapEdit::Fix(14, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
];

/// The references that are Mesa's words with the kept-loop cap's.
const CAPPED: &[(&str, &[CapEdit])] = &[("vec2_dynloop", VEC2_DYNLOOP)];

fn full(name: &str) -> String {
    format!("deqp_idx_read16_{name}")
}

#[test]
fn matched() {
    for name in MATCHED {
        mali_ref::assert_matches(&full(name));
    }
}

/// Each of [`CAPPED`] is byte-equal to its expect.json with the cap's edits
/// on the fragment words.
#[test]
fn capped() {
    for (name, edits) in CAPPED {
        let r = mali_ref::Reference::load(&full(name));
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
        let r = mali_ref::Reference { json: capped_json(&r.json, edits), ..r };
        let d = mali_ref::differences(&r, &pair);
        assert!(d.is_empty(), "{name}: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
    }
}

/// The contract of every `deqp_idx_read16_*` reference
/// (`mali_ref::assert_contract`): [`MATCHED`] stay byte-equal, [`CAPPED`]
/// and [`DIFFERS`] keep compiling.
#[test]
fn contract() {
    let compiled: Vec<&str> = CAPPED.iter().map(|c| c.0).chain(DIFFERS.iter().copied()).collect();
    mali_ref::assert_contract("deqp_idx_read16_", MATCHED, &compiled);
}
