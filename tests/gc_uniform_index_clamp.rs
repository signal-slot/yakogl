// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! On the GC7000 a uniform read at a run-time index is a `load` from the
//! uniform array or block in memory (select.rs `LoadUniformIdx`). The index
//! is clamped to the array first, as the IR says (`ir::Op::LoadUniformIdx`,
//! `eval.rs`): an index past either end reads the last or the first
//! element, never memory after the array.
//!
//! The clamp was a `cmp` and a `select` for each bound, four instructions
//! for every indexed read. It is now one `select` for each bound: integer
//! min and max are a `select.gt` and a `select.lt` on this machine, as
//! Mesa's etnaviv emits them (IOPC(imin, SELECT, GT), IOPC(imax, SELECT,
//! LT)). A map's line vertex shader reads a property block at a run-time
//! offset for every paint property, so it paid the two extra instructions
//! many times per vertex.
//!
//! The pins (the shader below, four indexed reads):
//!
//! - no `cmp` and 8 `select`s: two per read. It was 8 `cmp` and 8
//!   `select`s, 8 instructions more.
//! - 4 `load`s, one per read; 16 instructions in all (it was 24): per
//!   read two `select`s, the `imullo0` of the element's bytes and the
//!   `load`.
//!
//! The values: the program runs in `tests/common`'s interpreter of encoded
//! GC7000 instructions, with the arrays in memory where the constant file
//! says, and each output must be the clamped element, bit for bit, for
//! indices at and past both ends (`i32::MIN`, -1, 0, 7, 8, `i32::MAX`, ...),
//! for an int index and a uint one.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_uniform_index_clamp
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run_mem, Run};
use std::ffi::{c_char, CStr, CString};
use yakogl::shaderc::online::vivante::{decode, isa::Instr};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{
    viv_lane, ShcShader, SHC_STAGE_VERTEX, SHC_VIV_CONST_LITERAL, SHC_VIV_CONST_UBO_ADDR, SHC_VIV_CONST_UNIFORM,
    SHC_VIV_CONST_UNUSED,
};

/// Four reads at a run-time index: a default-block array (int index), a
/// block array (int index), and both again, one through a uint index.
const VS: &str = "#version 300 es
uniform vec4 u_arr[8];
layout(std140) uniform B { vec4 b_arr[8]; } u_b;
in ivec4 a_i;
out vec4 v_a;
out vec4 v_b;
out vec4 v_c;
void main() {
    v_a = u_arr[a_i.x];
    v_b = u_b.b_arr[a_i.y];
    v_c = u_b.b_arr[uint(a_i.w)];
    gl_Position = u_arr[a_i.z];
}
";

const LEN: i32 = 8;

/// Where the interpreter's memory holds the stage's uniform array and the
/// block.
const ARRAY_BASE: u32 = 0x0010_0000;
const BLOCK_BASE: u32 = 0x0020_0000;

/// A temporary's value before the program writes it.
const SENTINEL: u32 = 0x7f7f_0001;

struct Compiled {
    code: Vec<Instr>,
    contents: Vec<u8>,
    data: Vec<u32>,
    /// `u_arr`'s first dword in the stage array.
    arr_dw: usize,
    /// `a_i`'s register and first lane.
    input: (u8, u8),
    /// Each output's register and first lane, by name; `gl_Position` too.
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
    let ins = sh.viv.inputs();
    let k = ins.iter().position(|io| text_of(io.name()) == "a_i").expect("a_i is an input");
    let outs = sh.viv.outputs();
    let mut outputs: Vec<(String, u8, u8)> =
        (0..outs.len()).map(|k| (text_of(outs[k].name()), outs[k].reg, viv_lane(outs, k))).collect();
    outputs.push(("gl_Position".into(), sh.viv.vs_pos_out_reg, 0));
    Compiled {
        code: sh
            .usc_words()
            .chunks(4)
            .map(|c| decode::decode_instr(&c.try_into().expect("four dwords")).expect("decodes"))
            .collect(),
        contents: sh.viv.const_contents().to_vec(),
        data: sh.viv.const_data().to_vec(),
        arr_dw: uniforms.iter().find(|u| text_of(&u.name).starts_with("u_arr")).expect("u_arr").dword_off as usize,
        input: (ins[k].reg, viv_lane(ins, k)),
        outputs,
    }
}

/// Element `e` of `u_arr` and of `b_arr`: lanes no other element shares.
fn arr(e: usize) -> [f32; 4] {
    core::array::from_fn(|l| (e * 10 + l) as f32 + 0.5)
}
fn barr(e: usize) -> [f32; 4] {
    core::array::from_fn(|l| -((e * 10 + l) as f32) - 0.25)
}

/// The outputs of one vertex, by name.
fn run(sh: &Compiled, idx: [i32; 4]) -> Vec<(String, [u32; 4])> {
    let mut array = vec![0u32; sh.arr_dw + 4 * LEN as usize];
    let mut block = vec![0u32; 4 * LEN as usize];
    for e in 0..LEN as usize {
        for l in 0..4 {
            array[sh.arr_dw + 4 * e + l] = arr(e)[l].to_bits();
            block[4 * e + l] = barr(e)[l].to_bits();
        }
    }
    let mut file = vec![[0u32; 4]; sh.contents.len().div_ceil(4).max(1)];
    for (k, (c, d)) in sh.contents.iter().zip(&sh.data).enumerate() {
        file[k / 4][k % 4] = match *c {
            SHC_VIV_CONST_UNUSED => 0,
            SHC_VIV_CONST_LITERAL => *d,
            SHC_VIV_CONST_UNIFORM => array[*d as usize],
            /* 0: the stage's uniform array; 1: the stage's first block */
            SHC_VIV_CONST_UBO_ADDR if *d == 0 => ARRAY_BASE,
            SHC_VIV_CONST_UBO_ADDR if *d == 1 => BLOCK_BASE,
            other => panic!("constant kind {other} ({d}) is not modelled by this test"),
        };
    }
    let mut init = vec![[SENTINEL; 4]; 64];
    let (r, lane) = sh.input;
    for (l, v) in idx.iter().enumerate().take(4 - usize::from(lane)) {
        init[usize::from(r)][usize::from(lane) + l] = *v as u32;
    }
    match run_mem(&sh.code, &init, &file, &[(ARRAY_BASE, &array), (BLOCK_BASE, &block)]) {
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

/// The IR's clamp (`eval.rs`): the index read as a signed int, into
/// `[0, LEN)`.
fn clamp(i: i32) -> usize {
    i.clamp(0, LEN - 1) as usize
}

fn count(code: &[Instr], name: &str) -> usize {
    code.iter().filter(|i| i.op().mnemonic == name).count()
}

#[test]
fn an_index_past_either_end_reads_the_clamped_element() {
    let sh = compile(VS);
    let edges = [i32::MIN, i32::MIN + 1, -9, -8, -1, 0, 1, 6, 7, 8, 9, 1000, i32::MAX - 1, i32::MAX];
    let mut judged = 0;
    for (k, &i) in edges.iter().enumerate() {
        /* each read its own index, so a lane mix-up shows */
        let idx = [i, edges[(k + 3) % edges.len()], edges[(k + 5) % edges.len()], edges[(k + 9) % edges.len()]];
        let got = run(&sh, idx);
        let bits = |v: [f32; 4]| v.map(f32::to_bits);
        let want = [
            ("v_a", bits(arr(clamp(idx[0])))),
            ("v_b", bits(barr(clamp(idx[1])))),
            /* uint(a_i.w): the same bits, and the IR clamps them signed */
            ("v_c", bits(barr(clamp(idx[3])))),
            ("gl_Position", bits(arr(clamp(idx[2])))),
        ];
        for (n, w) in want {
            let g = got.iter().find(|(m, _)| m == n).unwrap_or_else(|| panic!("no output {n}")).1;
            assert_eq!(g, w, "{n}, index {idx:?}");
            judged += 1;
        }
    }
    assert_eq!(judged, 4 * edges.len());
}

/// Revert check: with the clamp as two `cmp`s and two `select`s again
/// (select.rs `LoadUniformIdx`), this sees 8 `cmp`s.
#[test]
fn each_bound_of_the_clamp_is_one_select() {
    let sh = compile(VS);
    let hist = |n: &str| count(&sh.code, n);
    assert_eq!(hist("load"), 4, "one load per indexed read");
    assert_eq!(hist("cmp"), 0, "no compare: min and max are selects");
    assert_eq!(hist("select"), 8, "one select per bound per read");
    assert_eq!(sh.code.len(), 16, "instructions");
}
