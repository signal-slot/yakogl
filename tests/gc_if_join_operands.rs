// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! An `if` the GC7000 back end turns into `select`s (select.rs
//! `if_convert`) gives each slot its arms write one `select` at the join.
//! Each arm's store was a `mov` into a register (the THEN arm's own, or the
//! slot's for the ELSE arm) that the `select` then read, so `if (!dd)
//! return fallback; return v;`, a map's line vertex shader's shape for
//! every paint property, was a `mov` of the fallback uniform, a `mov` of
//! the value (unless the instruction that made it could write the register
//! itself) and the `select`. Mesa's `nir_opt_peephole_select` makes such
//! an `if` one `bcsel` of the two values where they are.
//!
//! An arm whose only touch of a slot is one store of all its lanes now
//! gives the join that value directly (`Sel::arm_store`,
//! `Sel::join_operand`): the `select` reads it, and the store emits
//! nothing. A slot an arm reads, or writes only some lanes of, or stores
//! twice, keeps the `mov`; so does a value that is, or may stand for, a
//! read of a slot (`Sel::stays_put`).
//!
//! The pins (the shader below):
//!
//! - 14 `mov`s and 40 instructions. It was 29 `mov`s and 55 instructions,
//!   then 19 and 45 until `peephole.rs` `retarget_producers` retargeted a
//!   producer past an earlier write of its value in a program without
//!   branches (plan #370 item gc-noise-fix-7, O).
//!   The `mov`s left: the negated input (a `select` passes bits, no
//!   modifier), one of the two uniform registers of `c`'s `select` (one
//!   constant register an instruction), the slots kept on purpose and the
//!   output rows' moves.
//!
//! The values: the program runs in `tests/common`'s interpreter of encoded
//! GC7000 instructions and each output must be what the GLSL says, bit for
//! bit, for both outcomes of every condition, with an integer and a float
//! input of edge values (0, -1, `i32::MIN`, `i32::MAX`; 0.0, -0.0, NaN
//! bits as data).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_if_join_operands
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run_mem, Run};
use std::ffi::{c_char, CStr, CString};
use yakogl::shaderc::online::vivante::{decode, isa::Instr};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{
    viv_lane, ShcShader, SHC_STAGE_VERTEX, SHC_VIV_CONST_LITERAL, SHC_VIV_CONST_UNIFORM, SHC_VIV_CONST_UNUSED,
};

/// Each `if` is one way a join can read its arms. The conditions are bits
/// of `a_i.x`, so one input picks a mix of outcomes.
const VS: &str = "#version 300 es
in ivec4 a_i;
in vec4 a_f;
uniform vec4 u_a;
uniform vec4 u_b;
out vec4 v_0;
out vec4 v_1;
out vec4 v_2;
out vec4 v_3;
float pick(bool dd, float v, float fb) {
    if (!dd) return fb;
    return v;
}
void main() {
    int m = a_i.x;
    /* the map's shape: a uniform on one side, an input on the other */
    v_0 = vec4(pick((m & 1) != 0, a_f.x, u_a.x),
               pick((m & 2) != 0, a_f.y, u_a.y),
               pick((m & 4) != 0, -a_f.z, u_b.z),
               pick((m & 8) != 0, a_f.w * 2.0, u_b.w));
    /* a vec4 slot, two uniforms of different registers */
    vec4 c;
    if ((m & 16) != 0) c = u_a; else c = u_b.wzyx;
    v_1 = c;
    /* stores the join must not read directly: a partial write, a read of
     * the slot in the arm, a store twice, a slot read as the value */
    vec4 p = a_f;
    float q = u_a.x;
    float r = a_f.y;
    float s = u_b.y;
    if ((m & 32) != 0) {
        p.y = u_a.w;
        q = q + 1.0;
        r = 5.0;
        r = r * a_f.x;
        s = q;
    }
    v_2 = vec4(p.x + p.y, q, r, s);
    /* only the else arm stores, from a value made in the arm; and a value
     * that stands for a slot read (`k * 1.0`) of a slot stored after it */
    float t = a_f.z;
    float k = a_f.x;
    float l = u_b.x;
    if ((m & 64) == 0) {} else {
        t = float(a_i.y) * 0.5;
        l = k * 1.0;
        k = 5.0;
    }
    v_3 = vec4(t, float(a_i.y), l, k);
}
";

const UA: [f32; 4] = [-1.0, -2.0, -3.0, -4.0];
const UB: [f32; 4] = [10.5, 20.5, 30.5, 40.5];

/// A temporary's value before the program writes it.
const SENTINEL: u32 = 0x7f7f_0001;

struct Compiled {
    code: Vec<Instr>,
    contents: Vec<u8>,
    data: Vec<u32>,
    /// `u_a`'s and `u_b`'s first dwords.
    ua: usize,
    ub: usize,
    inputs: Vec<(String, u8, u8)>,
    outputs: Vec<(String, u8, u8)>,
}

fn text_of(name: &[c_char]) -> String {
    name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(src: &str) -> Compiled {
    let text = CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    // SAFETY: the online back end's entry; valid source, output and log.
    let rc =
        unsafe { SHC_ONLINE.compile.unwrap()(SHC_STAGE_VERTEX, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    // SAFETY: the log is NUL-terminated by the entry.
    assert_eq!(rc, 0, "{:?}", unsafe { CStr::from_ptr(log.as_ptr()) });
    // SAFETY: the record's rows live as long as the compile's keep.
    let uniforms = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
    let row = |n: &str| uniforms.iter().find(|u| text_of(&u.name) == n).expect("a uniform").dword_off as usize;
    let (ins, outs) = (sh.viv.inputs(), sh.viv.outputs());
    Compiled {
        code: sh
            .usc_words()
            .chunks(4)
            .map(|c| decode::decode_instr(&c.try_into().expect("four dwords")).expect("decodes"))
            .collect(),
        contents: sh.viv.const_contents().to_vec(),
        data: sh.viv.const_data().to_vec(),
        ua: row("u_a"),
        ub: row("u_b"),
        inputs: (0..ins.len()).map(|k| (text_of(ins[k].name()), ins[k].reg, viv_lane(ins, k))).collect(),
        outputs: (0..outs.len()).map(|k| (text_of(outs[k].name()), outs[k].reg, viv_lane(outs, k))).collect(),
    }
}

/// The outputs of one vertex, by name.
fn run(sh: &Compiled, ai: [i32; 4], af: [f32; 4]) -> Vec<(String, [u32; 4])> {
    let mut array = vec![0u32; sh.ua.max(sh.ub) + 4];
    for l in 0..4 {
        array[sh.ua + l] = UA[l].to_bits();
        array[sh.ub + l] = UB[l].to_bits();
    }
    let mut file = vec![[0u32; 4]; sh.contents.len().div_ceil(4).max(1)];
    for (k, (c, d)) in sh.contents.iter().zip(&sh.data).enumerate() {
        file[k / 4][k % 4] = match *c {
            SHC_VIV_CONST_UNUSED => 0,
            SHC_VIV_CONST_LITERAL => *d,
            SHC_VIV_CONST_UNIFORM => array[*d as usize],
            other => panic!("constant kind {other} is not modelled by this test"),
        };
    }
    let mut init = vec![[SENTINEL; 4]; 64];
    for (name, r, lane) in &sh.inputs {
        let v: [u32; 4] = match name.as_str() {
            "a_i" => ai.map(|x| x as u32),
            "a_f" => af.map(f32::to_bits),
            other => panic!("an input this test does not feed: {other}"),
        };
        for (l, x) in v.iter().enumerate().take(4 - usize::from(*lane)) {
            init[usize::from(*r)][usize::from(*lane) + l] = *x;
        }
    }
    match run_mem(&sh.code, &init, &file, &[]) {
        Run::Done { regs, .. } => sh
            .outputs
            .iter()
            .map(|(n, r, lane)| {
                let row = regs[usize::from(*r)];
                (n.clone(), core::array::from_fn(|l| row[(usize::from(*lane) + l).min(3)]))
            })
            .collect(),
        Run::Unsupported(why) => panic!("the interpreter cannot run it: {why}"),
    }
}

/// What the GLSL says for these inputs.
fn want(ai: [i32; 4], af: [f32; 4]) -> [(&'static str, [u32; 4]); 4] {
    let m = ai[0];
    let pick = |dd: bool, v: f32, fb: f32| if dd { v } else { fb };
    let v0 = [
        pick(m & 1 != 0, af[0], UA[0]),
        pick(m & 2 != 0, af[1], UA[1]),
        pick(m & 4 != 0, -af[2], UB[2]),
        pick(m & 8 != 0, af[3] * 2.0, UB[3]),
    ];
    let v1 = if m & 16 != 0 { UA } else { [UB[3], UB[2], UB[1], UB[0]] };
    let (mut p, mut q, mut r, mut s) = (af, UA[0], af[1], UB[1]);
    if m & 32 != 0 {
        p[1] = UA[3];
        q += 1.0;
        r = 5.0;
        r *= af[0];
        s = q;
    }
    let (t, l, k) = if m & 64 == 0 { (af[2], UB[0], af[0]) } else { (ai[1] as f32 * 0.5, af[0], 5.0) };
    let bits = |v: [f32; 4]| v.map(f32::to_bits);
    [
        ("v_0", bits(v0)),
        ("v_1", bits(v1)),
        ("v_2", bits([p[0] + p[1], q, r, s])),
        ("v_3", bits([t, ai[1] as f32, l, k])),
    ]
}

fn count(code: &[Instr], name: &str) -> usize {
    code.iter().filter(|i| i.op().mnemonic == name).count()
}

#[test]
fn a_join_that_reads_its_arms_values_directly_picks_what_the_glsl_says() {
    let sh = compile(VS);
    let ints = [0, -1, 1, i32::MIN, i32::MAX, 3, 5];
    let floats = [0.0f32, -0.0, 1.5, f32::from_bits(0x7fc0_0001)];
    let mut judged = 0;
    for mask in 0..128 {
        for (k, &f) in floats.iter().enumerate() {
            let ai = [mask, ints[(mask as usize + k) % ints.len()], 0, 0];
            let af = [f, -7.25, 3.0, floats[(k + 1) % floats.len()]];
            let got = run(&sh, ai, af);
            for (n, w) in want(ai, af) {
                let g = got.iter().find(|(o, _)| o == n).unwrap_or_else(|| panic!("no output {n}")).1;
                /* a NaN is data here: compared as bits where the GLSL only
                 * moves it, skipped where it computes with it (`* 2.0`, a
                 * sum), whose NaN bits the IR does not fix */
                for l in 0..4 {
                    let computed = matches!((n, l), ("v_0", 3) | ("v_2", 0) | ("v_2", 2));
                    if computed && f32::from_bits(w[l]).is_nan() {
                        assert!(f32::from_bits(g[l]).is_nan(), "{n}.{l}: a NaN, got {:#x}", g[l]);
                        continue;
                    }
                    assert_eq!(g[l], w[l], "{n}.{l}, a_i {ai:?}, a_f {af:?}");
                }
                judged += 1;
            }
        }
    }
    assert_eq!(judged, 4 * 128 * floats.len());
}

/// Revert check: with every arm's store a `mov` into the register the
/// join reads again (`if_convert` without `direct_then` / `direct_else`),
/// this sees 29 `mov`s and 55 instructions.
#[test]
fn a_join_reads_its_arms_values_where_they_are() {
    let sh = compile(VS);
    assert_eq!(count(&sh.code, "mov"), 14, "movs");
    assert_eq!(sh.code.len(), 40, "instructions");
}
