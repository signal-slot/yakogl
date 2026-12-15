// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A struct local assigned in a vertex loop of a uniform bound, stored to a
//! varying: `dEQP-GLES2.functional.shaders.struct.local.`
//! `{,nested_}dynamic_loop_assignment_vertex`, refused at 8156fb8d0 with
//! `MaliError::VaryingNotFromAttribute` (the walk's arm "no attribute behind
//! it, a phi of uniforms").
//!
//! The varying's last lane is the `int` member `s.c` (`s.c - s.b.a` in the
//! nested case): the loop's header phi of `ui_zero` / `ui_one`, converted to
//! float, no attribute behind it. It is convergent, and Mesa 26.2.1's link
//! fills the free word of `v_color`'s interpolated vec4 with it, beside the
//! attribute lanes: `S32_TO_F32` then the store, no `FMA x, 0, x` of a lane
//! promoted to a flat vec4 of its own (the references' `vs.varying`). A
//! varying of such loop lanes alone, which Mesa promotes to flat, stays
//! refused (`tests/mali_glmark2_cfl_draw.rs`, `the_form_still_refused`;
//! measured on the shim: `.src_flat32` and `FMA x, 0, x`). The references
//! are the dEQP programs verbatim, drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (each `.license` sibling names
//! its case), their NIR in the `.nir.sha` siblings (`tools/mali/nir_refs.sh`).
//!
//! Each loop is kept, so our `vs.varying` carries the pass counter of every
//! kept loop (`LOOP_CAP`, the DELIBERATE deviation of
//! docs/notes/mali-loop-board-failures.md). The compare applies the cap's
//! edits to Mesa's words first, as `src/shaderc/online/mali/tests.rs`
//! `CapEdit` does; every other word, region and fact is Mesa's.
//!
//! Not here: `indexing.tmp_array.float_const_write_dynamic_loop_read_vertex`
//! (`deqp_varylink2_loop_uniform`, `deqp_posvary_loop_phi_array`): its
//! loop reads a local array at a run-time index, which Mesa keeps in
//! thread-local storage; it stays refused (`tmp_array_stays_refused`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsloopvary
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

/// An edit of the kept-loop cap to Mesa's `vs.varying` words, at a
/// position of the result, applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap inserted: the pre-header's `IADD_IMM.i32.reconverge
    /// rc, 0x0, #0x1000`, the header's `IADD_IMM.i32 rc, rc^, #0xFFFFFFFF`
    /// and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`.
    Add(usize, u64),
    /// Mesa's word rewritten: the pre-header word whose `.reconverge` the
    /// counter's start takes, the head test whose third source is `rs^`, a
    /// register the counter moved, a branch offset over the cap's words.
    Fix(usize, u64),
}

fn text(w: u64) -> String {
    let mut s = String::new();
    match isa::describe_word(w, &mut s) {
        Ok(()) => s,
        Err(e) => format!("{e:?}"),
    }
}

/// Mesa's `vs.varying` words of `json` with `edits` applied.
fn capped(json: &str, edits: &[CapEdit]) -> (String, Vec<u64>) {
    let at = json.find("\"vs.varying\"").expect("the reference has vs.varying");
    let open = at + json[at..].find("\"words\": [").expect("vs.varying words") + "\"words\": [".len();
    let close = open + json[open..].find(']').expect("the end of the words");
    let mut words: Vec<u64> = json[open..close]
        .split(',')
        .map(|w| u64::from_str_radix(w.trim().trim_matches('"'), 16).expect("a hex word"))
        .collect();
    for &e in edits {
        match e {
            CapEdit::Add(i, w) => {
                let t = text(w);
                let cap = (t.starts_with("IADD_IMM.i32.reconverge ") && t.ends_with(", 0x0, #0x1000"))
                    || (t.starts_with("IADD_IMM.i32 ") && t.ends_with("^, #0xFFFFFFFF"))
                    || (t.starts_with("ICMP_OR.s32.lt.m1 ") && t.ends_with(", 0x0, 0x0"));
                assert!(cap, "{e:?}: `{t}` is not a word of the loop cap");
                words.insert(i, w);
            }
            CapEdit::Fix(i, w) => words[i] = w,
        }
    }
    let list: Vec<String> = words.iter().map(|w| format!("\"{w:016x}\"")).collect();
    (format!("{}{}{}", &json[..open], list.join(", "), &json[close..]), words)
}

/// The pair of `name` compiles to Mesa's program with the cap's `edits`.
fn assert_capped(name: &str, edits: &[CapEdit]) {
    let r = mali_ref::Reference::load(name);
    let (json, _) = capped(&r.json, edits);
    let r = mali_ref::Reference { json, ..r };
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from Mesa's words with the loop cap:\n{}", d.join("\n"));
}

/// `S s = S(a_coords.x, a_coords.yzw, ui_zero)`, `s` replaced whole when
/// `i == ui_one`; `v_color = vec4(s.a, s.b.xy, s.c)`.
#[test]
fn dynamic_loop_assignment_is_mesa_26_2_1_with_the_loop_cap() {
    use CapEdit::*;
    assert_capped(
        "deqp_vsloopvary_dynamic_loop_assignment",
        &[
            Fix(4, 0x0110c700000000c0),  // IADD_IMM.i32 r7, 0x0, #0x0
            Add(5, 0x5110c800001000c0),  // IADD_IMM.i32.reconverge r8, 0x0, #0x1000
            Add(6, 0x0110c8ffffffff48),  // IADD_IMM.i32 r8, r8^, #0xFFFFFFFF
            Add(7, 0x00f8c90480c0c008),  // ICMP_OR.s32.lt.m1 r9, r8, 0x0, 0x0
            Fix(8, 0x00f8c90280498d07),  // ICMP_OR.s32.ge.m1 r9, r7, u6.w1, r9^
            Fix(9, 0x501fc02000000749),  // BRANCHZ.reconverge r9^.h0, offset:7
            Fix(10, 0x00f0c90080c08c07), // ICMP_OR.u32.eq.m1 r9, r7, u6.w0, 0x0
            Fix(11, 0x0150c4008c44c009), // CSEL.u32.eq r4, r9, 0x0, r4^, u6.w0
            Fix(12, 0x0150c5000245c009), // CSEL.u32.eq r5, r9, 0x0, r5^, r2
            Fix(13, 0x0150c6000146c009), // CSEL.u32.eq r6, r9, 0x0, r6^, r1
            Fix(14, 0x0150c0000340c049), // CSEL.u32.eq r0, r9^, 0x0, r0^, r3
            Fix(16, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11
        ],
    );
}

/// `S s = S(a_coords.x, T(ui_one, a_coords.yz), ui_one)`, `s.b` replaced
/// when `i == ui_one`; `v_color = vec4(s.a, s.b.b, s.c - s.b.a)`.
#[test]
fn nested_dynamic_loop_assignment_is_mesa_26_2_1_with_the_loop_cap() {
    use CapEdit::*;
    assert_capped(
        "deqp_vsloopvary_nested_dynamic_loop_assignment",
        &[
            Fix(3, 0x0110c600000000c0),  // IADD_IMM.i32 r6, 0x0, #0x0
            Add(4, 0x5110c700001000c0),  // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
            Add(5, 0x0110c7ffffffff47),  // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
            Add(6, 0x00f8c80480c0c007),  // ICMP_OR.s32.lt.m1 r8, r7, 0x0, 0x0
            Fix(7, 0x00f8c80280488d06),  // ICMP_OR.s32.ge.m1 r8, r6, u6.w1, r8^
            Fix(8, 0x501fc02000000648),  // BRANCHZ.reconverge r8^.h0, offset:6
            Fix(9, 0x00f0c80080c08c06),  // ICMP_OR.u32.eq.m1 r8, r6, u6.w0, 0x0
            Fix(10, 0x0150c1000241c008), // CSEL.u32.eq r1, r8, 0x0, r1^, r2
            Fix(11, 0x0150c4000344c008), // CSEL.u32.eq r4, r8, 0x0, r4^, r3
            Fix(12, 0x0150c5008b45c048), // CSEL.u32.eq r5, r8^, 0x0, r5^, u5.w1
            Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10
        ],
    );
}

/// The local-array loop of `tmp_array.float_const_write_dynamic_loop_read_vertex`
/// keeps its refusal: Mesa keeps the array in thread-local storage (a later
/// item), so the varying of its loop is no lane of this shape.
#[test]
fn tmp_array_stays_refused() {
    for name in ["deqp_varylink2_loop_uniform", "deqp_posvary_loop_phi_array"] {
        mali_ref::assert_refused_ref(name, "a varying lane computed from no attribute");
    }
}
