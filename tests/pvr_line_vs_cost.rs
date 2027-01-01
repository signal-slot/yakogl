// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR online compiler on a vertex shader shaped like Mapbox GL's
//! line shader (issue #29205), whose length was the AM62P's tiling time:
//! the line program cost about 30 ms of TA a frame.
//!
//! The real shader reads a header block of offsets and a mask, then up to
//! eleven paint properties of the vertex's feature, each under a branch on
//! one mask bit; its colours are decoded with `int / 256`. Two things made
//! it longer than Mesa makes it, and both are pinned here:
//!
//! - the same header row was read from memory again for every property
//!   (an `add64_32`, an `ld` and a wait each); Mesa's `nir_opt_cse` keeps
//!   one `load_ubo` of a place (`prepare::share_common`);
//! - `int / 256` was the general divide (a reciprocal and two corrections,
//!   about twenty groups); Mesa makes a division by a constant shifts, masks
//!   and a multiply-high (`online::idiv_const`, `select::const_divide`).
//!
//! A third pin is the shader with its mask written as a literal 0 (issue
//! #29232): the branches on the mask bits, and the block reads only they
//! used, must fold away, as Mesa folds them.
//!
//! The shader below is ours, written for this test in the shape of the real
//! one. It is compiled through the product's entry and its bytes are run on
//! the byte model (`tests/usc_exec`) with the two blocks in memory at the
//! addresses the record says, and every output is compared with the value
//! the GLSL defines. HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_line_vs_cost
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

mod usc_exec;

use std::collections::BTreeMap;
use std::ffi::{c_char, CStr, CString};
use yakogl::shaderc::online::backend::pvr_ubo_record;
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_VERTEX};

/// Mapbox's `readLinePaintProperties` cut to five properties: a mask and a
/// block size in header row 0, each property's offset in a header lane, a
/// property read under its mask bit, the colour decoded with `/ 256`.
const LINE_VS: &str = "#version 300 es
precision highp float;
layout(std140) uniform Header { uvec4 header[3]; } u_h;
layout(std140) uniform Props { vec4 props[64]; } u_p;
uniform vec4 u_fallback;
in float a_feature_index;
in ivec2 a_pos;
out vec4 v_color;
out vec4 v_floats;
out vec4 v_ints;
out vec4 v_more;
vec2 unpack_float(const float packedValue) {
    int packedIntValue = int(packedValue);
    int v0 = packedIntValue / 256;
    return vec2(v0, packedIntValue - v0 * 256);
}
vec4 decode_color(const vec2 e) { return vec4(unpack_float(e[0]), unpack_float(e[1])); }
vec4 readColor(uint base, bool dd, uint off, vec4 fb) {
    if (!dd) return fb;
    vec4 v = u_p.props[base + off];
    return decode_color(v.xy);
}
float readFloat(uint base, bool dd, uint off, float fb) {
    if (!dd) return fb;
    vec4 s = u_p.props[base + off];
    return s.x + s.y;
}
void main() {
    uint mask = u_h.header[0][0];
    uint blockSize = u_h.header[0][2];
    uint base = uint(a_feature_index) * blockSize;
    v_color = readColor(base, (mask & (1u << 0u)) != 0u, u_h.header[0][3], u_fallback);
    v_floats = vec4(
        readFloat(base, (mask & (1u << 1u)) != 0u, u_h.header[1][0], u_fallback.x),
        readFloat(base, (mask & (1u << 2u)) != 0u, u_h.header[1][1], u_fallback.y),
        readFloat(base, (mask & (1u << 3u)) != 0u, u_h.header[1][2], u_fallback.z),
        readFloat(base, (mask & (1u << 4u)) != 0u, u_h.header[1][3], u_fallback.w));
    uint p = uint(a_pos.y);
    v_ints = vec4(float(a_pos.x / 256), float(a_pos.x / -256), float(p / 256u), float(p % 256u));
    v_more = vec4(float(a_pos.x % 256), float(a_pos.y / 3), float(a_pos.y % 3), float(a_pos.x / 1));
    gl_Position = vec4(vec2(a_pos), float(u_h.header[2].x), 1.0);
}
";

/// What the compile of [`LINE_VS`] is pinned to. A change that moves one
/// moves it here, with its reason in the commit.
///
/// - 9 `ld`: header rows 0, 1 and 2 once each, `u_fallback` once (a
///   default uniform declared after a block is read from the draw's array,
///   not a shared register), and the five properties. It was 18 before the
///   same read was shared: row 0 was read three times, row 1 four times,
///   `u_fallback` five times.
/// - 189 groups, 201 before an output's components were placed in
///   consecutive registers (issue #1199). It was 338 with every divide by
///   a power of two the general divide, 257 until the front end folded the constant `1u << k` of
///   each mask test (`dead_branch.rs`, issue #29232), and 250 until every
///   constant divisor took the shared forms (`online::idiv_const`, issue
///   #31114: `/ -256`, `/ 3`, `% 3` were the general divide, a signed
///   `/ 256` and `% 256` `|x|` and a select on the sign).
const LDS: usize = 9;
const GROUPS: usize = 189;

fn compile(src: &str) -> ShcShader {
    let text = CString::new(src).unwrap();
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    // SAFETY: the online back end's entry; valid source, output and log.
    let rc =
        unsafe { SHC_ONLINE.compile.unwrap()(SHC_STAGE_VERTEX, text.as_ptr(), &mut out, log.as_mut_ptr(), log.len()) };
    // SAFETY: the log is NUL-terminated by the entry.
    assert_eq!(rc, 0, "{:?}", unsafe { CStr::from_ptr(log.as_ptr()) });
    out
}

fn image(sh: &ShcShader) -> Vec<u8> {
    sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// Groups, and how many hold each operation.
fn census(sh: &ShcShader) -> (usize, BTreeMap<&'static str, usize>) {
    let mut ops = BTreeMap::new();
    let n = for_each_group(&image(sh), |_, g| {
        for (_, phase, r) in g.instrs() {
            if let Some(o) = ops_for(r, phase).next() {
                *ops.entry(o.name).or_insert(0) += 1;
            }
        }
        Ok(())
    })
    .unwrap();
    (n, ops)
}

fn name(n: &[c_char]) -> String {
    n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// The byte address the model places block `k` at: above 4 GiB, so an
/// address whose high word is lost reads outside memory.
fn block_addr(k: u64) -> u64 {
    0x0000_0081_0000_0000 + k * 0x10_0000
}

/// One vertex of [`LINE_VS`] on the byte model: its outputs by name.
fn run(sh: &ShcShader, header: &[u32; 12], props: &[u32], feature: f32, pos: [i32; 2]) -> BTreeMap<String, [u32; 4]> {
    let rec = pvr_ubo_record(sh).expect("a shader that declares blocks has a record");
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    /* u_fallback, the one default uniform: in the shared prefix */
    // SAFETY: the record's rows live as long as the compile's keep.
    let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
    let fb = rows.iter().find(|u| name(&u.name) == "u_fallback").expect("u_fallback").dword_off as usize;
    for (k, v) in [-1.0f32, -2.0, -3.0, -4.0].iter().enumerate() {
        inp.shared[fb + k] = v.to_bits();
    }
    /* the pairs: the array's at ubo_addr_off1 - 1, then one per block in
     * declaration order (Header, Props) */
    let pair = rec.ubo_addr_off1 as usize - 1;
    let array = 0x0000_0080_0000_0000u64;
    inp.shared[pair] = array as u32;
    inp.shared[pair + 1] = (array >> 32) as u32;
    for k in 0..rec.blocks as usize {
        let a = block_addr(k as u64);
        inp.shared[pair + 2 + 2 * k] = a as u32;
        inp.shared[pair + 3 + 2 * k] = (a >> 32) as u32;
    }
    inp.mem.push((array, inp.shared[..sh.uniform_dwords as usize].to_vec()));
    inp.mem.push((block_addr(0), header.to_vec()));
    inp.mem.push((block_addr(1), props.to_vec()));
    let attribs = &sh.attribs[..sh.num_attribs as usize];
    for a in attribs {
        let r = a.vi_reg as usize;
        match name(&a.name).as_str() {
            "a_feature_index" => inp.vtxin[r] = feature.to_bits(),
            "a_pos" => {
                inp.vtxin[r] = pos[0] as u32;
                inp.vtxin[r + 1] = pos[1] as u32;
            }
            other => panic!("an attribute this test does not feed: {other}"),
        }
    }
    let out = usc_exec::run_binary(&image(sh), &inp, true).expect("the model runs it");
    let mut by_name = BTreeMap::new();
    for v in &sh.varyings[..sh.num_varyings as usize] {
        let o = v.vtxout_off as u32;
        by_name.insert(name(&v.name), core::array::from_fn(|c| out.get(&(o + c as u32)).copied().unwrap_or(0)));
    }
    by_name
}

fn f(v: f32) -> u32 {
    v.to_bits()
}

/// The header: mask, block size and the five offsets, then row 2.
fn header(mask: u32) -> [u32; 12] {
    [mask, 0, 6, 1, 2, 3, 4, 5, f(7.5), 0, 0, 0]
}

/// 64 vec4s, element e = (e*1000 + 517.0, -(e*3 + 0.25), e, 0): a colour
/// whose first lane is not a multiple of 256, and a float pair.
fn props() -> Vec<u32> {
    (0..64u32).flat_map(|e| [f(e as f32 * 1000.0 + 517.0), f(-(e as f32 * 3.0 + 0.25)), f(e as f32), 0]).collect()
}

fn unpack(x: f32) -> [f32; 2] {
    let i = x as i32;
    let v0 = i / 256;
    [v0 as f32, (i - v0 * 256) as f32]
}

/// The outputs the GLSL defines for `mask`, feature 2 (base 12) and `pos`.
fn want(mask: u32, pos: [i32; 2]) -> BTreeMap<String, [u32; 4]> {
    let p = props();
    let el = |e: usize| [f32::from_bits(p[4 * e]), f32::from_bits(p[4 * e + 1])];
    let base = 2 * 6;
    let color = if mask & 1 != 0 {
        let [x, y] = el(base + 1);
        let (a, b) = (unpack(x), unpack(y));
        [a[0], a[1], b[0], b[1]].map(f)
    } else {
        [-1.0f32, -2.0, -3.0, -4.0].map(f)
    };
    let floats: [u32; 4] = core::array::from_fn(|k| {
        if mask & (2 << k) != 0 {
            let [x, y] = el(base + 2 + k);
            f(x + y)
        } else {
            f(-(k as f32) - 1.0)
        }
    });
    let u = pos[1] as u32;
    let ints = [f((pos[0] / 256) as f32), f((pos[0] / -256) as f32), f((u / 256) as f32), f((u % 256) as f32)];
    /* the IR's `%` takes the dividend's sign (GLSL ES 3.00 leaves a
     * negative operand's undefined), as Rust's does */
    let more = [f((pos[0] % 256) as f32), f((pos[1] / 3) as f32), f((pos[1] % 3) as f32), f(pos[0] as f32)];
    BTreeMap::from([
        ("v_color".into(), color),
        ("v_floats".into(), floats),
        ("v_ints".into(), ints),
        ("v_more".into(), more),
    ])
}

/// Every output is what the GLSL says, for every mask of the five
/// properties and dividends of both signs, the ends of the range included.
/// Mutation checks, each alone, each fails here: an `ld` shared whatever
/// its address; a shared `ld`'s burst renamed in its first register only;
/// the quotient's sign taken from the dividend for a divisor that is not a
/// positive constant (`x / -256`); the shift one too far; the remainder's
/// mask `d` instead of `d - 1`.
#[test]
fn the_line_shader_computes_what_the_glsl_says() {
    let sh = compile(LINE_VS);
    let p = props();
    let positions = [[0, 0], [517, 255], [-517, -1], [-256, 256], [i32::MAX, i32::MIN], [i32::MIN, -257], [255, -256]];
    let mut judged = 0;
    for mask in 0..32u32 {
        for pos in positions {
            let got = run(&sh, &header(mask), &p, 2.0, pos);
            for (k, w) in want(mask, pos) {
                assert_eq!(got[&k], w, "{k}, mask {mask:#x}, pos {pos:?}");
            }
            judged += 1;
        }
    }
    assert_eq!(judged, 32 * positions.len());
}

/// The compile's `ld`s and groups are pinned ([`LDS`], [`GROUPS`]): a
/// header row read again, or a divide by 256 made general again, shows
/// here before it shows on the board. Revert check: `share_common` not
/// sharing `SelOp::Add64` and `SelOp::Ld` gives 18 `ld`s.
#[test]
fn the_line_shader_reads_each_header_row_once() {
    let sh = compile(LINE_VS);
    let (groups, ops) = census(&sh);
    let lds = ops.get("ld").copied().unwrap_or(0);
    assert_eq!(lds, LDS, "ld count; every op: {ops:?}");
    assert_eq!(ops.get("wdf").copied().unwrap_or(0), LDS, "one wdf per ld; every op: {ops:?}");
    assert_eq!(groups, GROUPS, "groups; every op: {ops:?}");
}

/// [`LINE_VS`] with the header's mask and block size written as literal
/// 0s: what a vertex variant keyed on the header would compile (issue
/// #29232). Every property then takes its fallback.
fn line_vs_mask0() -> String {
    let s = LINE_VS
        .replace("uint mask = u_h.header[0][0];", "uint mask = 0u;")
        .replace("uint blockSize = u_h.header[0][2];", "uint blockSize = 0u;");
    assert_ne!(s, LINE_VS);
    s
}

/// The literal-mask compile ([`line_vs_mask0`]) is what the GLSL says,
/// whatever mask the header holds, and it is pinned: every `If` on a mask
/// bit is gone, with the reads of the header rows and properties only
/// those branches used (`dead_branch.rs`, Mesa's `nir_opt_dead_cf` and
/// `nir_opt_dce`).
///
/// - 2 `ld`: header row 2 (`gl_Position.z`) and `u_fallback`. It was 9,
///   the general shader's: rows 0 and 1 and the five properties were
///   still read for branches that cannot run.
/// - 55 groups, and 55 run: no branch is left. It was 258 static and
///   176 run, 111 until every constant divisor took the shared forms
///   (issue #31114), and 63 until the components of one output were placed
///   in consecutive registers and written by one group (issue #1199).
///
/// Revert check: without `dead_branch::fold` in `compile_powervr` this
/// gives 9 `ld` and more groups.
#[test]
fn a_literal_mask_folds_its_branches_and_their_reads() {
    const LDS_MASK0: usize = 2;
    const GROUPS_MASK0: usize = 55;
    let sh = compile(&line_vs_mask0());
    let (groups, ops) = census(&sh);
    assert_eq!(ops.get("ld").copied().unwrap_or(0), LDS_MASK0, "ld count; every op: {ops:?}");
    assert_eq!(groups, GROUPS_MASK0, "groups; every op: {ops:?}");
    let p = props();
    let positions = [[0, 0], [517, 255], [-517, -1], [i32::MAX, i32::MIN]];
    for mask in [0, 0x1f] {
        for pos in positions {
            let got = run(&sh, &header(mask), &p, 2.0, pos);
            assert_eq!(usc_exec::last_steps(), GROUPS_MASK0, "every group runs once");
            for (k, w) in want(0, pos) {
                assert_eq!(got[&k], w, "{k}, header mask {mask:#x}, pos {pos:?}");
            }
        }
    }
}
