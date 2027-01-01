// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The INT_VALUE refusal of glmark2 ideas' fs c565 and 1aca on the Mali (plan
//! #367 lower-train-2, from proto-int-value-ideas; docs/notes/mali-ideas.md
//! section 4): the `&&` of two fp16 compares in `unitvec`'s `v1.w == 0.0 &&
//! v2.w == 0.0`, which Mesa keeps as the 16-bit `iand` of the two masks
//! (gm2_ideas_2's fs.fragment: `LSHIFT_AND.v2i16 r4, r7^.h00, 0x0.b00, r4^`
//! of two `FCMP_OR.v2f16.eq.m1`). `nir_fs.rs` `Fs::and16` now takes two
//! `feq` (or two `fneu`) sharing an operand, and `Fs::and_masks` folds
//! `iand(flt(a, b), flt(a, c))` into `flt(a, fmin(b, c))`:
//! deqp_intval3_opfs_logical_and_bool is byte-equal
//! (`tests/mali_deqp_c/mali_deqp_intval3.rs`).
//!
//! Both shaders, and their smaller forms gm2_cf_earlyret_fs and
//! gm2_cf_constloop_struct_fs, then stopped at the selects of the flattened
//! function: FS_OPERAND (c565) and FRAGCOLOR_LANE (1aca). c565 and the
//! smaller forms are byte-equal on the shader NIR path; c565 is on the old
//! walks too, and the smaller forms' pins below are the old walks', so that
//! the item that lowers them there moves them to
//! [`mali_ref::assert_matches`]. 1aca's lane is lowered
//! (`nir_fs/early_return.rs`); where it stands now is pinned in
//! `tests/mali_gm2_ideas_lane.rs`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_int_value_ideas
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

const FS_OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const FRAGCOLOR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// ideas c565 (gm2_ideas_2) is byte-equal. The early returns alone
/// (gm2_cf_earlyret_fs) are byte-equal on the shader NIR path; the old walks
/// are past INT_VALUE and refuse the operand form of the flattened function's
/// selects.
#[test]
fn ideas_c565_is_past_int_value_at_its_operand_form() {
    mali_ref::assert_matches("gm2_ideas_2");
    if cfg!(mali_snir) {
        mali_ref::assert_matches("gm2_cf_earlyret_fs");
        return;
    }
    /* the old walks compile it with the operand order of `dot(n, l)` and of
     * `reflect`'s dot, and `v_nrm`'s load, not Mesa's
     * (docs/notes/mali-ideas.md, section 5.4) */
    let cause = "old walks only: the operand order of two dot products and where v_nrm's load stands";
    let moved = mali_ref::differing_refusal_change("gm2_cf_earlyret_fs", FS_OPERAND, cause);
    assert!(moved.is_none(), "{}", moved.unwrap_or_default());
}

/// ideas 1aca's loop over a struct array alone (gm2_cf_constloop_struct_fs)
/// is byte-equal on the shader NIR path; the old walks are past INT_VALUE and
/// refuse the colour's lanes. 1aca itself (gm2_ideas_3) is past them too
/// (`tests/mali_gm2_ideas_lane.rs`).
#[test]
fn ideas_1aca_struct_loop_is_past_int_value_at_its_colour_lanes() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches("gm2_cf_constloop_struct_fs");
    } else {
        let moved = mali_ref::refusal_change("gm2_cf_constloop_struct_fs", FRAGCOLOR_LANE);
        assert!(moved.is_none(), "{}", moved.unwrap_or_default());
    }
    let past = mali_ref::outcome("gm2_ideas_3").err().is_none_or(|e| !e.contains(FRAGCOLOR_LANE));
    assert!(past, "gm2_ideas_3 is refused at its colour's lanes again");
}

fn fragment_text(fs: &str) -> String {
    let vs = "attribute vec4 p; attribute vec4 a; varying vec4 v; void main() { gl_Position = p; v = a; }";
    let pair = mali_ref::compile_pair(vs, fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let mut s = String::new();
    for w in &pair.fs.code {
        if *w != 0 {
            isa::describe_word(*w, &mut s).unwrap();
            s.push('\n');
        }
    }
    s
}

/// `a > 0.0 && b > 0.0` of two varyings' lanes is one compare of the
/// minimum (nir_opt_algebraic.py:1157), deqp_intval3_opfs_logical_and_bool's
/// shape: no `iand` is left.
#[test]
fn and_of_two_lt_with_a_common_first_operand_is_one_compare_of_fmin() {
    mali_ref::assert_matches("deqp_intval3_opfs_logical_and_bool");
    let t = std::fs::read_to_string("tools/mali/testdata/deqp_intval3_opfs_logical_and_bool.expect.json").unwrap();
    assert!(t.contains("FMIN.v2f16"), "the reference's form");
}

/// `unitvec`'s condition alone, as a select of two constants: the `&&` of a
/// varying's and a uniform's `.w == 0.0`. The old walks build it as the
/// 16-bit `iand` of two `FCMP_OR.v2f16.eq.m1` masks, as in gm2_ideas_2.
/// Mesa does not: here the first `feq` is used once, and
/// nir_opt_algebraic.py:1213 folds `iand(feq(a, 0), feq(b, 0))` into
/// `feq(fabs(a) + fabs(b), 0)` (one `FADD.v2f16` of the two `.abs`, one
/// `FCMP_OR`; [`AND16_MESA`]). The old walks' form is pinned for them alone.
#[cfg(not(mali_snir))]
#[test]
fn and_of_two_fp16_equalities_is_one_16_bit_iand() {
    let fs = "precision mediump float; varying vec4 v; uniform vec4 u; \
              void main() { float s = 0.5; if (v.w == 0.0 && u.w == 0.0) s = 1.0; \
              gl_FragColor = vec4(s, s, s, 1.0); }";
    let t = fragment_text(fs);
    assert_eq!(t.matches("FCMP_OR.v2f16.eq").count(), 2, "{t}");
    assert!(t.contains("LSHIFT_AND.v2i16"), "{t}");
}

/// [`and_of_two_fp16_equalities_is_one_16_bit_iand`]'s shader as Mesa
/// 26.2.1 builds it: its `fs.fragment` words, drawn with
/// `tools/mali/deqp_ref.sh <vs> <fs> <out> --instrument shim` (the vertex
/// shader of `fragment_text`):
///
/// ```text
/// LD_VAR_BUF_IMM.f32.slot0.v4.src_f32.center.store.wait0 @r0:r1:r2:r3, r61^, index:0x0
/// FADD.f32.discard r0.h0, r3^, 0x0.neg
/// FADD.v2f16 r0, r0^.abs.h00, u2.w1.abs.h11
/// FCMP_OR.v2f16.eq.m1 r0, r0^.h00, 0x0, 0x0
/// MUX.v2i16.wait0126 r0, 0x38000000.h11, 0x3C000000.h11, r0^.h00
/// ATEST.wait0 @r60, r60^, 0x3F800000, atest_datum.w0
/// IADD.v2u16 r1, r0.h00, 0x0
/// MKVEC.v2i16 r2, r0^.h0, u3.w0.h0
/// MOV.i32 r0, r1^
/// MOV.i32.wait r1, r2^
/// BLEND.slot1.v4.f16.end @r0:r1, blend_descriptor_0.w0, r60, target:0x0
/// IADD_IMM.i32 r48, 0x0, #0x0
/// BRANCHZI.eq.absolute 0x0, blend_descriptor_0.w1
/// ```
#[cfg_attr(not(mali_snir), allow(dead_code))]
const AND16_MESA: [u64; 13] = [
    0x085c80083200007d,
    0x68a440100000c043,
    0x00a5c0a00c008540,
    0x00f5c00088c0c040,
    0x40b9c0013c40dbda,
    0x087dbc0200ead07c,
    0x00a1c1000800c000,
    0x00a1c20000058640,
    0x0091c00000000041,
    0x4891c10000000042,
    0x787f4004733c00f0,
    0x0110f000000000c0,
    0x002fc1100000f1c0,
];

/// The same shader on the shader NIR path (feature `mali-shader-nir`):
/// Mesa's fold and Mesa's words ([`AND16_MESA`]).
#[cfg(mali_snir)]
#[test]
fn and_of_two_fp16_equalities_folds_as_mesa_does() {
    let vs = "attribute vec4 p; attribute vec4 a; varying vec4 v; void main() { gl_Position = p; v = a; }";
    let fs = "precision mediump float; varying vec4 v; uniform vec4 u; \
              void main() { float s = 0.5; if (v.w == 0.0 && u.w == 0.0) s = 1.0; \
              gl_FragColor = vec4(s, s, s, 1.0); }";
    let pair = mali_ref::compile_pair(vs, fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let end = pair.fs.code.iter().rposition(|w| *w != 0).map_or(0, |i| i + 1);
    assert_eq!(pair.fs.code[..end], AND16_MESA, "{}", fragment_text(fs));
}

/// The `||` of two fp16 masks (deqp_intval4_logical_or_fs, Mesa's `fmax`
/// rewrite) was not this step's; plan #377's report-draft-2 lowered it
/// (`nir_fs.rs` `logic_masks`): byte-equal.
#[test]
fn or_of_two_fp16_compares_matches_its_reference() {
    mali_ref::assert_matches("deqp_intval4_logical_or_fs");
}
