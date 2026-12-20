// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! An `if` the GC7000 back end turns into `select`s (select.rs
//! `if_convert`) tests its condition with `select.nz`, which picks its first
//! answer when the condition is not zero. It took the condition as a
//! boolean, so a map's line vertex shader paid for one it did not need on
//! every paint property: `if (!dd) return fallback;` with `dd = (mask &
//! bit) != 0` was an `and`, a `cmp.ne`, a `not` and the `select`.
//!
//! The condition is now read through (`Sel::select_condition`), as Mesa's
//! `nir_opt_algebraic` does for `bcsel`: `!c` swaps the select's answers,
//! and `x != 0` / `x == 0` on an integer is `x` itself (swapped for `==`).
//! A float compare is kept: `-0.0 != 0.0` is false but its bits are not 0.
//!
//! The pins (the shader below):
//!
//! - no `not`; 2 `cmp`s: the float compare, and `c`, which is also read as
//!   a number. It was 8 `cmp`s and 6 `not`s.
//! - 21 instructions (it was 49; 37 until each arm's value was read by
//!   its join directly, tests/gc_if_join_operands.rs).
//!
//! The values: the program runs in `tests/common`'s interpreter of encoded
//! GC7000 instructions and each output must be what the GLSL says, bit for
//! bit, for integers 0, 1, -1, `i32::MIN`, `i32::MAX` and others, and for
//! floats 0.0, -0.0 and 1.0.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_select_condition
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

/// `pick` is the map shader's shape: a `bool` parameter tested negated.
const VS: &str = "#version 300 es
in ivec4 a_i;
in vec4 a_f;
uniform vec4 u_fb;
out vec4 v_0;
out vec4 v_1;
out vec4 v_2;
float pick(bool dd, float v, float fb) {
    if (!dd) return fb;
    return v;
}
void main() {
    v_0 = vec4(pick((a_i.x & 1) != 0, a_f.x, u_fb.x),
               pick((a_i.y & 6) != 0, a_f.y, u_fb.y),
               pick(a_i.z == 0, a_f.z, u_fb.z),
               pick(0u != uint(a_i.w), a_f.w, u_fb.w));
    float r = u_fb.x;
    if (a_i.x != 0) r = a_f.y;
    float q = u_fb.y;
    if (!(0 == a_i.w)) q = a_f.x; else q = a_f.z;
    v_1 = vec4(r, q, 0.0, 1.0);
    bool b = a_f.x != 0.0;
    float s = u_fb.y;
    if (!b) s = a_f.z;
    bool c = a_i.y == 0;
    float t = u_fb.z;
    if (c) t = a_f.w;
    v_2 = vec4(s, t, c ? 1.0 : 2.0, float(c));
}
";

/// The fallback uniform.
const FB: [f32; 4] = [-1.0, -2.0, -3.0, -4.0];

/// A temporary's value before the program writes it.
const SENTINEL: u32 = 0x7f7f_0001;

struct Compiled {
    code: Vec<Instr>,
    contents: Vec<u8>,
    data: Vec<u32>,
    fb_dw: usize,
    /// Each input's register and first lane, by name.
    inputs: Vec<(String, u8, u8)>,
    /// Each output's register and first lane, by name.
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
    let (ins, outs) = (sh.viv.inputs(), sh.viv.outputs());
    Compiled {
        code: sh
            .usc_words()
            .chunks(4)
            .map(|c| decode::decode_instr(&c.try_into().expect("four dwords")).expect("decodes"))
            .collect(),
        contents: sh.viv.const_contents().to_vec(),
        data: sh.viv.const_data().to_vec(),
        fb_dw: uniforms.iter().find(|u| text_of(&u.name) == "u_fb").expect("u_fb").dword_off as usize,
        inputs: (0..ins.len()).map(|k| (text_of(ins[k].name()), ins[k].reg, viv_lane(ins, k))).collect(),
        outputs: (0..outs.len()).map(|k| (text_of(outs[k].name()), outs[k].reg, viv_lane(outs, k))).collect(),
    }
}

/// The outputs of one vertex, by name.
fn run(sh: &Compiled, ai: [i32; 4], af: [f32; 4]) -> Vec<(String, [u32; 4])> {
    let mut array = vec![0u32; sh.fb_dw + 4];
    for (l, v) in FB.iter().enumerate() {
        array[sh.fb_dw + l] = v.to_bits();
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
fn want(ai: [i32; 4], af: [f32; 4]) -> [(&'static str, [u32; 4]); 3] {
    let pick = |dd: bool, v: f32, fb: f32| if dd { v } else { fb };
    let v0 = [
        pick(ai[0] & 1 != 0, af[0], FB[0]),
        pick(ai[1] & 6 != 0, af[1], FB[1]),
        pick(ai[2] == 0, af[2], FB[2]),
        pick(ai[3] != 0, af[3], FB[3]),
    ];
    let r = if ai[0] != 0 { af[1] } else { FB[0] };
    let q = if 0 != ai[3] { af[0] } else { af[2] };
    let b = af[0] != 0.0;
    let s = if !b { af[2] } else { FB[1] };
    let c = ai[1] == 0;
    let t = if c { af[3] } else { FB[2] };
    let v2 = [s, t, if c { 1.0 } else { 2.0 }, if c { 1.0 } else { 0.0 }];
    let bits = |v: [f32; 4]| v.map(f32::to_bits);
    [("v_0", bits(v0)), ("v_1", bits([r, q, 0.0, 1.0])), ("v_2", bits(v2))]
}

fn count(code: &[Instr], name: &str) -> usize {
    code.iter().filter(|i| i.op().mnemonic == name).count()
}

#[test]
fn a_condition_read_through_picks_what_the_glsl_says() {
    let sh = compile(VS);
    let ints = [0, 1, -1, 2, 4, 6, 7, i32::MIN, i32::MIN + 1, i32::MAX, 0x7fff_fffe, -2];
    let floats = [0.0f32, -0.0, 1.0];
    let mut judged = 0;
    for (k, &x) in ints.iter().enumerate() {
        for (j, &f) in floats.iter().enumerate() {
            /* every lane its own value, so a lane mix-up shows */
            let ai = [x, ints[(k + 1) % ints.len()], ints[(k + 2 + j) % ints.len()], ints[(k + 5) % ints.len()]];
            let af = [f, 10.5, 20.25, 30.125];
            let got = run(&sh, ai, af);
            for (n, w) in want(ai, af) {
                let g = got.iter().find(|(m, _)| m == n).unwrap_or_else(|| panic!("no output {n}")).1;
                assert_eq!(g, w, "{n}, a_i {ai:?}, a_f {af:?}");
                judged += 1;
            }
        }
    }
    assert_eq!(judged, 3 * ints.len() * floats.len());
}

/// Revert check: with `if_convert` taking the condition as it is again,
/// this sees 6 `not`s and 8 `cmp`s.
#[test]
fn a_select_tests_the_integer_itself() {
    let sh = compile(VS);
    let hist = |n: &str| count(&sh.code, n);
    assert_eq!(hist("not"), 0, "a negation swaps the select's answers");
    assert_eq!(hist("cmp"), 2, "only the float compare and `c`, which is read as a number too");
    assert_eq!(sh.code.len(), 21, "instructions");
}
