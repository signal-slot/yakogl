// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex-input variants in the IR: the vertex stage decodes an attribute
//! array's source format from the raw words the vertex fetch moved
//! ([`crate::shaderc::VtxKey`], issue #29188).
//!
//! The PowerVR's vertex fetch is a DMA of whole dwords into the input
//! registers; it converts nothing. Until this pass the GL core converted
//! every array that was not float32 as wide as its input to float32 on the
//! CPU at each draw (`gl::draw::convert_attrib`), and to know how many
//! vertices to convert it read an indexed draw's indices on the CPU first.
//! On the AM62P every GL buffer is uncached, so both passes cost a Mapbox
//! line draw 8.6 ms (issue #29188). Mesa's pvr driver does what this pass
//! does: the PDS DMAs the element's bytes, `DIV_ROUND_UP(blocksize, 4)`
//! dwords (pvr_arch_pipeline.c `pvr_graphics_pipeline_setup_vertex_dma`),
//! and the vertex shader unpacks them by the pipeline's format
//! (pco_nir_pvfio.c `pco_nir_pvi` / `unpack_from_format`: an `unpck` per
//! dword, or a bit-field extract for a pure integer format, then the
//! missing components 0, 0, 0, 1).
//!
//! Here the decode is written in IR integer and float operations the back
//! ends already select (shifts, masks, conversions, a multiply), with the
//! lane-wise constants `builtin_call::unpack2x16` uses, so the IR evaluator
//! runs it on the host against the CPU conversion (the tests below and the
//! GL core's). Each `LoadInput` of a keyed location becomes: a `LoadInput`
//! of the raw words, the decode, and in place of the original load the
//! decode's last operation, so every reader of the input reads the decoded
//! value under its own id. The new instructions are numbered right before
//! the load they replace, as `lodkey::remap_mag_switch` numbers its own.

use super::arena::{AVec, Arena, ArenaError};
use super::ir::{self, AluOp, InstrId, IoSlot, Module, Node, Op, Prec, Range, Src, ValueId};
use crate::shaderc::{
    VtxFormat, VtxKey, VTX_BYTE, VTX_FIXED, VTX_FLOAT, VTX_HALF, VTX_INT, VTX_INT_2_10_10_10, VTX_SHORT, VTX_UBYTE,
    VTX_UINT, VTX_UINT_2_10_10_10, VTX_USHORT,
};

/// Does an input of format `f` need decoding? Not when the words are
/// already the input's: no key, and four components of float32 or of a
/// 32-bit integer array read as integers (glVertexAttribIPointer), which
/// the GL core fetches as float32 words without a key.
pub fn decodes(f: VtxFormat) -> bool {
    match f.kind() {
        0 => false,
        VTX_FLOAT => f.size() < 4,
        VTX_INT | VTX_UINT if f.integer() => f.size() < 4,
        k => k <= VTX_UINT_2_10_10_10,
    }
}

/// Emit the decode of the raw words of `slot` in format `f`, through
/// `emit` (which returns the id of what it was given). The last operation
/// emitted is the decoded value; the caller gives it the load's id. The
/// sequence depends on `f` alone, so a dry run counts it.
fn decode(f: VtxFormat, slot: IoSlot, emit: &mut dyn FnMut(Op) -> ValueId) {
    let alu = |emit: &mut dyn FnMut(Op) -> ValueId, op: AluOp, a: Src, b: Src| emit(Op::Alu(op, [a, b, b]));
    let ci = |emit: &mut dyn FnMut(Op) -> ValueId, v: [i32; 4]| Src::id(emit(Op::ConstI32(v)));
    let cf = |emit: &mut dyn FnMut(Op) -> ValueId, v: [f32; 4]| Src::id(emit(Op::ConstF32(v.map(f32::to_bits))));
    let kind = f.kind();
    let raw = emit(Op::LoadInput { slot, comps: 4 });
    /* which dword each lane's component lies in */
    let swizzle = match kind {
        VTX_BYTE | VTX_UBYTE | VTX_INT_2_10_10_10 | VTX_UINT_2_10_10_10 => [0, 0, 0, 0],
        VTX_SHORT | VTX_USHORT | VTX_HALF => [0, 0, 1, 1],
        _ => [0, 1, 2, 3],
    };
    let w = Src { val: raw, swizzle };
    /* each lane's field: (bits, shift) */
    let field: Option<([i32; 4], [i32; 4])> = match kind {
        VTX_BYTE | VTX_UBYTE => Some(([8; 4], [0, 8, 16, 24])),
        VTX_SHORT | VTX_USHORT | VTX_HALF => Some(([16; 4], [0, 16, 0, 16])),
        VTX_INT_2_10_10_10 | VTX_UINT_2_10_10_10 => Some(([10, 10, 10, 2], [0, 10, 20, 30])),
        _ => None,
    };
    let signed = matches!(kind, VTX_BYTE | VTX_SHORT | VTX_INT | VTX_INT_2_10_10_10 | VTX_FIXED);
    /* the field's value: sign-extended (shift it to the top, then
     * arithmetically down) or masked */
    let v = match field {
        Some((bits, shift)) if signed => {
            let up = ci(emit, core::array::from_fn(|l| 32 - bits[l] - shift[l]));
            let down = ci(emit, bits.map(|b| 32 - b));
            let t = alu(emit, AluOp::Ishl, w, up);
            Src::id(alu(emit, AluOp::Ishr, Src::id(t), down))
        }
        Some((bits, shift)) => {
            let s = ci(emit, shift);
            let m = ci(emit, bits.map(|b| ((1u64 << b) - 1) as i32));
            let t = alu(emit, AluOp::Ushr, w, s);
            Src::id(alu(emit, AluOp::Iand, Src::id(t), m))
        }
        None => w,
    };
    let value = if f.integer() || kind == VTX_FLOAT {
        /* glVertexAttribIPointer keeps the integer; float32 is its words */
        v
    } else if kind == VTX_HALF {
        half_to_float(emit, v)
    } else {
        let conv = if signed { AluOp::I2f } else { AluOp::U2f };
        let x = Src::id(alu(emit, conv, v, v));
        if kind == VTX_FIXED {
            let k = cf(emit, [1.0 / 65536.0; 4]);
            Src::id(alu(emit, AluOp::Fmul, x, k))
        } else if f.normalized() {
            /* ES 3.0 2.1.6.1: c / (2^b - 1), and max(c / (2^(b-1) - 1), -1)
             * for a signed one */
            let bits: [u32; 4] = match field {
                Some((b, _)) => b.map(|b| b as u32),
                None => [32; 4],
            };
            let scale = bits.map(|b| {
                let max = if signed { (1u64 << (b - 1)) - 1 } else { (1u64 << b) - 1 };
                (1.0f64 / max as f64) as f32
            });
            let k = cf(emit, scale);
            let y = Src::id(alu(emit, AluOp::Fmul, x, k));
            if signed {
                let lo = cf(emit, [-1.0; 4]);
                Src::id(alu(emit, AluOp::Fmax, y, lo))
            } else {
                y
            }
        } else {
            x
        }
    };
    /* ES 3.0 2.8: the components the array does not supply read (0, 0, 0,
     * 1), 1 in the input's type (an integer array feeds an integer input) */
    let size = if matches!(kind, VTX_INT_2_10_10_10 | VTX_UINT_2_10_10_10) { 4 } else { f.size() };
    if size < 4 {
        let keep = Src::id(emit(Op::ConstBool(core::array::from_fn(|l| l < usize::from(size)))));
        let fill = if f.integer() { ci(emit, [0, 0, 0, 1]) } else { cf(emit, [0.0, 0.0, 0.0, 1.0]) };
        emit(Op::Alu(AluOp::Bcsel, [keep, value, fill]));
    } else if value.val == raw {
        /* nothing to decode (`decodes` says so first): never reached with
         * a keyed format, kept so the last emitted operation is the value */
        let zero = ci(emit, [0; 4]);
        emit(Op::Alu(AluOp::Iadd, [value, zero, zero]));
    }
}

/// IEEE 754 binary16 in the low 16 bits of each lane -> binary32 bits, as
/// `builtin_call::unpack2x16` decodes `unpackHalf2x16` and as the CPU's
/// `gl::draw::half_to_float` does: normal values rebiased, subnormals
/// scaled exactly, infinities and NaNs kept with their payload, the sign
/// put back last.
fn half_to_float(emit: &mut dyn FnMut(Op) -> ValueId, h: Src) -> Src {
    let ci = |emit: &mut dyn FnMut(Op) -> ValueId, v: i32| Src::id(emit(Op::ConstI32([v; 4])));
    let alu = |emit: &mut dyn FnMut(Op) -> ValueId, op: AluOp, a: Src, b: Src| Src::id(emit(Op::Alu(op, [a, b, b])));
    let m8000 = ci(emit, 0x8000);
    let k16 = ci(emit, 16);
    let k13 = ci(emit, 13);
    let k10 = ci(emit, 10);
    let s = alu(emit, AluOp::Iand, h, m8000);
    let sign = alu(emit, AluOp::Ishl, s, k16);
    let m7fff = ci(emit, 0x7fff);
    let em = alu(emit, AluOp::Iand, h, m7fff);
    let ex = alu(emit, AluOp::Ushr, em, k10);
    /* normal: ((e << 10 | m) + (112 << 10)) << 13 */
    let nb = ci(emit, 0x1c000);
    let n = alu(emit, AluOp::Iadd, em, nb);
    let normal = alu(emit, AluOp::Ishl, n, k13);
    /* infinity / NaN: exponent 31 -> 255 */
    let ib = ci(emit, 0x38000);
    let i = alu(emit, AluOp::Iadd, em, ib);
    let special = alu(emit, AluOp::Ishl, i, k13);
    /* subnormal or zero: the fraction's value, m * 2^-24 (exact) */
    let m3ff = ci(emit, 0x3ff);
    let m = alu(emit, AluOp::Iand, h, m3ff);
    let mf = alu(emit, AluOp::U2f, m, m);
    let k = Src::id(emit(Op::ConstF32([(1.0f32 / 16_777_216.0).to_bits(); 4])));
    let denorm = alu(emit, AluOp::Fmul, mf, k);
    let zero = ci(emit, 0);
    let k31 = ci(emit, 31);
    let is_zero_e = alu(emit, AluOp::Ieq, ex, zero);
    let is_top = alu(emit, AluOp::Ieq, ex, k31);
    let r = Src::id(emit(Op::Alu(AluOp::Bcsel, [is_top, special, normal])));
    let r = Src::id(emit(Op::Alu(AluOp::Bcsel, [is_zero_e, denorm, r])));
    alu(emit, AluOp::Ior, r, sign)
}

/// The instructions the decode of `f` adds before the load it replaces
/// (the decode's length less the one that takes the load's id).
fn extra(f: VtxFormat) -> u32 {
    /* distinct ids, as the real emission gives: the decode compares them */
    let mut n = 0u32;
    decode(f, IoSlot::Attrib(0), &mut |_| {
        n += 1;
        ValueId(n - 1)
    });
    n - 1
}

/// `m` with every input load of a location `key` gives a decoded format
/// ([`decodes`]) replaced by its decode (module doc). Instructions keep
/// program order in their ids; the precision, width and component tables
/// are carried in step (the rule at [`Module::prec`]): the decode is
/// full-width integer and float work (`Prec::High`), and the decoded value
/// keeps the load's entries. The tables only the Mali's shader NIR reads
/// (`origin` and those recorded with it) are dropped, which makes that
/// reader refuse the module rather than read them out of step; this pass
/// runs in the PowerVR's compile only. A key that decodes nothing the
/// module loads returns `m` as it came.
pub fn decode_inputs<'a>(a: &Arena<'a>, m: &Module<'a>, key: VtxKey) -> Result<Module<'a>, ArenaError> {
    let plan = |i: usize| -> Option<VtxFormat> {
        match m.instrs[i] {
            Op::LoadInput { slot: IoSlot::Attrib(loc), .. } => Some(key.at(loc)).filter(|f| decodes(*f)),
            _ => None,
        }
    };
    let n = m.instrs.len();
    if key.is_none() || !(0..n).any(|i| plan(i).is_some()) {
        return Ok(*m);
    }
    /* old id -> new id: the instructions inserted before it, its own
     * included */
    let mut new_id: AVec<u32> = AVec::with_capacity(a, n)?;
    let mut acc = 0u32;
    for i in 0..n {
        acc += plan(i).map_or(0, extra);
        new_id.push(a, i as u32 + acc)?;
    }
    let new_id = new_id.into_slice();
    let map = |v: ValueId| ValueId(new_id.get(v.0 as usize).copied().unwrap_or(v.0));

    let total = n + acc as usize;
    let mut instrs: AVec<Op> = AVec::with_capacity(a, total)?;
    let sized = !m.comps.is_empty();
    let mut comps: AVec<u8> = AVec::with_capacity(a, if sized { total } else { 0 })?;
    let precs = !m.prec.is_empty();
    let mut prec: AVec<Prec> = AVec::with_capacity(a, if precs { total } else { 0 })?;
    let laned = !m.lanes.is_empty() && m.lanes.len() == n;
    let mut lanes: AVec<u8> = AVec::with_capacity(a, if laned { total } else { 0 })?;
    let mut failed = None;
    for (i, op) in m.instrs.iter().enumerate() {
        let own =
            (m.comps.get(i).copied().unwrap_or(0), m.prec_of(ValueId(i as u32)), m.lanes.get(i).copied().unwrap_or(0));
        let mut push = |op: Op, (c, p, l): (u8, Prec, u8)| -> ValueId {
            let id = ValueId(instrs.len() as u32);
            let r = instrs.push(a, op).and_then(|_| {
                if sized {
                    comps.push(a, c)?;
                }
                if precs {
                    prec.push(a, p)?;
                }
                if laned {
                    lanes.push(a, l)?;
                }
                Ok(())
            });
            if let Err(e) = r {
                failed = Some(e);
            }
            id
        };
        match (plan(i), *op) {
            (Some(f), Op::LoadInput { slot, .. }) => {
                /* the decode's last operation is the decoded value: it
                 * keeps the load's entries */
                let last = extra(f);
                let mut k = 0u32;
                decode(f, slot, &mut |op| {
                    let mine = k == last;
                    k += 1;
                    push(op, if mine { own } else { (4, Prec::High, 0) })
                });
            }
            _ => {
                push(super::lodkey::map_op(*op, &map), own);
            }
        }
    }
    if let Some(e) = failed {
        return Err(e);
    }
    debug_assert_eq!(instrs.len(), total);

    let mut nodes: AVec<Node> = AVec::with_capacity(a, m.nodes.len() + acc as usize)?;
    let body = copy_block(a, m, m.body, &map, &|i| plan(i).map_or(0, extra), new_id, &mut nodes)?;
    Ok(ir::Module {
        instrs: instrs.into_slice(),
        comps: if sized { comps.into_slice() } else { m.comps },
        prec: if precs { prec.into_slice() } else { m.prec },
        lanes: if laned { lanes.into_slice() } else { &[] },
        nodes: nodes.into_slice(),
        body,
        origin: &[],
        origin_args: &[],
        splat: &[],
        mesa_prec: &[],
        ..*m
    })
}

/// One block of `m.nodes` into `out`, with the new ids and each decode's
/// nodes right before the node of the value it ends in.
fn copy_block<'a>(
    a: &Arena<'a>,
    m: &Module<'_>,
    r: Range,
    map: &dyn Fn(ValueId) -> ValueId,
    extra: &dyn Fn(usize) -> u32,
    new_id: &[u32],
    out: &mut AVec<'a, Node>,
) -> Result<Range, ArenaError> {
    let mut level: AVec<Node> = AVec::new();
    for &node in m.nodes_of(r) {
        let copied = match node {
            Node::Instr(InstrId(i)) => {
                let k = extra(i as usize);
                let id = new_id.get(i as usize).copied().unwrap_or(i);
                for j in (1..=k).rev() {
                    level.push(a, Node::Instr(InstrId(id - j)))?;
                }
                Node::Instr(InstrId(id))
            }
            Node::If { cond, then_, else_ } => {
                let then_ = copy_block(a, m, then_, map, extra, new_id, out)?;
                let else_ = copy_block(a, m, else_, map, extra, new_id, out)?;
                Node::If { cond: Src { val: map(cond.val), ..cond }, then_, else_ }
            }
            Node::Loop { body, do_while } => {
                Node::Loop { body: copy_block(a, m, body, map, extra, new_id, out)?, do_while }
            }
            other => other,
        };
        level.push(a, copied)?;
    }
    let first = out.len() as u32;
    out.extend_from_slice(a, level.as_slice())?;
    Ok(Range { first, len: level.len() as u32 })
}

/// The vertex shader `src` run in the IR evaluator with the attributes
/// named in `inputs` decoded from raw words: each (name, format, the four
/// words its registers hold). Gives what the shader stores in the varying
/// `out`. For the GL core's host tests, which hold the decode of a draw's
/// raw arrays to the CPU conversion of the same draw; the locations are the
/// shader's own, found by name, so the test needs no link's.
#[cfg(any(test, feature = "host-test"))]
pub fn eval_decoded(src: &str, inputs: &[(&str, VtxFormat, [u32; 4])], out: &str) -> [u32; 4] {
    use super::{eval, lower, sema::Stage, store};
    use std::vec::Vec;
    store::with_scratch(|a| {
        let text = a.alloc_str(src).expect("room for the source");
        let l = lower::compile_to_ir(a, Stage::Vertex, text).expect("the vertex shader lowers");
        let location =
            |name: &str| l.module.inputs.iter().find(|i| i.name == name).expect("an input of that name").location;
        let mut key = VtxKey::NONE;
        let mut io = Vec::new();
        for &(name, f, raw) in inputs {
            key.set(location(name), f);
            io.push((IoSlot::Attrib(location(name)), raw));
        }
        let m = decode_inputs(a, &l.module, key).expect("decodes");
        let run = eval::run(&m, &eval::Inputs { io: &io, uniforms: &[] }).expect("runs");
        let v = m.outputs.iter().find(|o| o.name == out).expect("an output of that name").location;
        run.stores.iter().rev().find(|(s, _)| *s == IoSlot::Varying(v)).expect("the output stored").1
    })
    .expect("scratch")
}

#[cfg(test)]
mod tests {
    use super::super::eval;
    use super::super::sema::Stage;
    use super::super::store;
    use super::*;
    use std::vec::Vec;

    /// The value the GL core's CPU conversion gives component `c` of one
    /// element `e` (little-endian bytes) of format `f`, as float bits or,
    /// for an integer array, the integer: ES 3.0 2.1.6 / 2.1.2 / 2.8,
    /// written here from the spec as `gl::draw::attrib_row` computes it
    /// (that function is the GL crate's; the GL tests hold the two to each
    /// other through the whole draw).
    fn reference(f: VtxFormat, e: &[u8], c: usize) -> u32 {
        let size = usize::from(f.size());
        let packed = matches!(f.kind(), VTX_INT_2_10_10_10 | VTX_UINT_2_10_10_10);
        if c >= size && !packed {
            return match (c, f.integer()) {
                (3, true) => 1,
                (3, false) => 1.0f32.to_bits(),
                _ => 0,
            };
        }
        let norm = f.normalized();
        let s = |v: i64, bits: u32| -> f32 {
            if !norm {
                return v as f32;
            }
            let max = (1u64 << (bits - 1)) - 1;
            if bits <= 16 {
                (v as f32 / max as f32).max(-1.0)
            } else {
                (v as f64 / max as f64).max(-1.0) as f32
            }
        };
        let u = |v: u64, bits: u32| -> f32 {
            if !norm {
                return v as f32;
            }
            let max = (1u64 << bits) - 1;
            if bits <= 16 {
                v as f32 / max as f32
            } else {
                (v as f64 / max as f64) as f32
            }
        };
        let b = |k: usize| e[k];
        let h = |k: usize| u16::from_le_bytes([e[2 * k], e[2 * k + 1]]);
        let w = |k: usize| u32::from_le_bytes([e[4 * k], e[4 * k + 1], e[4 * k + 2], e[4 * k + 3]]);
        if f.integer() {
            return match f.kind() {
                VTX_BYTE => b(c) as i8 as i32 as u32,
                VTX_UBYTE => u32::from(b(c)),
                VTX_SHORT => h(c) as i16 as i32 as u32,
                VTX_USHORT => u32::from(h(c)),
                _ => w(c),
            };
        }
        let x = match f.kind() {
            VTX_BYTE => s(i64::from(b(c) as i8), 8),
            VTX_UBYTE => u(u64::from(b(c)), 8),
            VTX_SHORT => s(i64::from(h(c) as i16), 16),
            VTX_USHORT => u(u64::from(h(c)), 16),
            VTX_INT => s(i64::from(w(c) as i32), 32),
            VTX_UINT => u(u64::from(w(c)), 32),
            VTX_FIXED => (w(c) as i32) as f32 / 65536.0,
            VTX_HALF => return half(h(c)),
            VTX_FLOAT => return w(c),
            VTX_INT_2_10_10_10 | VTX_UINT_2_10_10_10 => {
                let (bits, shift) = ([10u32, 10, 10, 2][c], [0u32, 10, 20, 30][c]);
                let raw = (w(0) >> shift) & ((1u32 << bits) - 1);
                if f.kind() == VTX_INT_2_10_10_10 {
                    s(i64::from(((raw << (32 - bits)) as i32) >> (32 - bits)), bits)
                } else {
                    u(u64::from(raw), bits)
                }
            }
            _ => unreachable!(),
        };
        x.to_bits()
    }

    fn half(h: u16) -> u32 {
        let sign = u32::from(h >> 15) << 31;
        let exp = u32::from((h >> 10) & 0x1f);
        let mant = u32::from(h & 0x3ff);
        match (exp, mant) {
            (0, m) => sign | ((m as f32) / 16_777_216.0).to_bits(),
            (0x1f, m) => sign | 0x7f80_0000 | (m << 13),
            (e, m) => sign | ((e + 112) << 23) | (m << 13),
        }
    }

    /// The raw words the fetch moves for element `e`: its bytes, then
    /// whatever lay after it (here a marker, so a lane that reads past the
    /// element shows).
    fn words(e: &[u8]) -> [u32; 4] {
        let mut b = [0xA5u8; 16];
        b[..e.len()].copy_from_slice(e);
        core::array::from_fn(|k| u32::from_le_bytes([b[4 * k], b[4 * k + 1], b[4 * k + 2], b[4 * k + 3]]))
    }

    /// The vertex shader's output `v` for raw words `raw` of the input `a`
    /// under `key` (its location 0's format), run in the IR evaluator.
    fn run(src: &str, key: VtxKey, raw: [u32; 4]) -> [u32; 4] {
        eval_decoded(src, &[("a", key.at(0), raw)], "v")
    }

    /// [`decode_inputs`] keeps the module's per-instruction tables in step.
    fn tables_in_step(src: &str, key: VtxKey) {
        store::with_scratch(|a| {
            let text = a.alloc_str(src).unwrap();
            let l = super::super::lower::compile_to_ir(a, Stage::Vertex, text).expect("lowers");
            let m = decode_inputs(a, &l.module, key).expect("decodes");
            assert_eq!(m.comps.len(), m.instrs.len());
            assert_eq!(m.prec.len(), m.instrs.len());
        })
        .unwrap();
    }

    const VS_FLOAT: &str = "attribute vec4 a; varying vec4 v; void main(){ v = a; gl_Position = vec4(0.0); }";
    const VS_INT: &str =
        "#version 300 es\nin ivec4 a; flat out ivec4 v; void main(){ v = a; gl_Position = vec4(0.0); }";

    /// Elements that reach each field's corners: zero, one, the extremes of
    /// each sign, and a mixed pattern.
    fn elements(f: VtxFormat) -> Vec<Vec<u8>> {
        let n = f.element_bytes() as usize;
        let mut out = Vec::new();
        for pat in [0x00u8, 0xff, 0x7f, 0x80, 0x01, 0x81, 0x3c, 0xfe] {
            out.push(std::vec![pat; n]);
        }
        out.push((0..n).map(|k| (k as u8).wrapping_mul(37).wrapping_add(11)).collect());
        out.push((0..n).map(|k| if k % 2 == 0 { 0x00 } else { 0x80 }).collect());
        out.push((0..n).map(|k| if k % 2 == 0 { 0xff } else { 0x7b }).collect());
        out
    }

    /// The largest distance in units of the last place the decode may be
    /// from the CPU's value: a normalized integer component is multiplied
    /// by the reciprocal here and divided there, each rounded once, which
    /// differs by one place at most (127 / 255 is one: 0x3efeff00 against
    /// 0x3efefeff). Every other value is the same bits.
    fn ulps(f: VtxFormat) -> u32 {
        let int = !matches!(f.kind(), VTX_FIXED | VTX_HALF | VTX_FLOAT);
        u32::from(f.normalized() && int)
    }

    fn close(got: u32, want: u32, ulps: u32) -> bool {
        if got == want {
            return true;
        }
        let (g, w) = (f32::from_bits(got), f32::from_bits(want));
        g.is_sign_negative() == w.is_sign_negative() && (got as i64 - want as i64).unsigned_abs() <= u64::from(ulps)
    }

    /// Every format, size, normalization and sign the GL core keys, decoded
    /// in the IR evaluator from the raw words, gives the CPU conversion's
    /// values, the missing components (0, 0, 0, 1) included.
    #[test]
    fn every_keyed_format_decodes_as_the_cpu_converts() {
        let mut checked = 0;
        for kind in VTX_BYTE..=VTX_UINT_2_10_10_10 {
            let packed = matches!(kind, VTX_INT_2_10_10_10 | VTX_UINT_2_10_10_10);
            for size in if packed { 4..=4 } else { 1..=4 } {
                for norm in [false, true] {
                    for integer in [false, true] {
                        if integer
                            && !matches!(kind, VTX_BYTE | VTX_UBYTE | VTX_SHORT | VTX_USHORT | VTX_INT | VTX_UINT)
                        {
                            continue;
                        }
                        /* glVertexAttribIPointer is ES 3.0's, and so is the
                         * integer input: an ES 2.0 build compiles no such
                         * shader */
                        if integer && (norm || cfg!(feature = "report-es2")) {
                            continue;
                        }
                        let f = VtxFormat::new(kind, size, norm, integer);
                        if !decodes(f) {
                            continue;
                        }
                        let mut key = VtxKey::NONE;
                        key.set(0, f);
                        tables_in_step(if integer { VS_INT } else { VS_FLOAT }, key);
                        for e in elements(f) {
                            let got = run(if integer { VS_INT } else { VS_FLOAT }, key, words(&e));
                            for c in 0..4 {
                                let want = reference(f, &e, c);
                                assert!(
                                    close(got[c], want, ulps(f)),
                                    "{f:?} element {e:02x?} component {c}: {:#010x} ({}) want {:#010x} ({})",
                                    got[c],
                                    f32::from_bits(got[c]),
                                    want,
                                    f32::from_bits(want)
                                );
                            }
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 400, "{checked}");
    }

    /// The half decode at its classes: zero of both signs, subnormals,
    /// normals, the largest, infinity and a NaN payload, bit for bit.
    #[test]
    fn half_floats_decode_bit_for_bit() {
        let f = VtxFormat::new(VTX_HALF, 2, false, false);
        let mut key = VtxKey::NONE;
        key.set(0, f);
        for h in [0x0000u16, 0x8000, 0x0001, 0x83ff, 0x0400, 0x3c00, 0xbc00, 0x7bff, 0x7c00, 0xfc00, 0x7e01, 0x3555] {
            let e = [h.to_le_bytes(), 0x3c00u16.to_le_bytes()].concat();
            let got = run(VS_FLOAT, key, words(&e));
            assert_eq!(got[0], half(h), "half {h:#06x}");
            assert_eq!(f32::from_bits(got[1]), 1.0);
            assert_eq!(got[2..], [0, 1.0f32.to_bits()], "the missing components");
        }
    }

    /// A Mapbox line program's attributes: a_pos_normal as two shorts, a_data
    /// as four unsigned bytes, both unnormalized, at locations 0 and 1.
    #[test]
    fn a_mapbox_line_layout_decodes_both_inputs() {
        let src = "attribute vec2 a_pos_normal; attribute vec4 a_data; varying vec4 v; varying vec4 w; \
                   void main(){ v = vec4(a_pos_normal, 0.0, 1.0); w = a_data; gl_Position = vec4(0.0); }";
        let mut key = VtxKey::NONE;
        key.set(0, VtxFormat::new(VTX_SHORT, 2, false, false));
        key.set(1, VtxFormat::new(VTX_UBYTE, 4, false, false));
        let out = store::with_scratch(|a| {
            let text = a.alloc_str(src).unwrap();
            let l = super::super::lower::compile_to_ir(a, Stage::Vertex, text).expect("lowers");
            let loc = |n: &str| l.module.inputs.iter().find(|d| d.name == n).unwrap().location;
            assert_eq!((loc("a_pos_normal"), loc("a_data")), (0, 1));
            let m = decode_inputs(a, &l.module, key).expect("decodes");
            let pos = [(-1234i16).to_le_bytes(), 4321i16.to_le_bytes()].concat();
            let io = [(IoSlot::Attrib(0), words(&pos)), (IoSlot::Attrib(1), words(&[1, 2, 254, 255]))];
            let out = eval::run(&m, &eval::Inputs { io: &io, uniforms: &[] }).expect("runs");
            let o = |n: &str| m.outputs.iter().find(|o| o.name == n).unwrap().location;
            (out.output_f32(IoSlot::Varying(o("v"))).unwrap(), out.output_f32(IoSlot::Varying(o("w"))).unwrap())
        })
        .unwrap();
        assert_eq!(out.0, [-1234.0, 4321.0, 0.0, 1.0]);
        assert_eq!(out.1, [1.0, 2.0, 254.0, 255.0]);
    }

    /// No key, a key at a location the shader does not load, or a format
    /// that needs no decode: the module comes back as it was. A keyed load
    /// inside control flow is decoded where it stands, and the tables stay
    /// in step.
    #[test]
    fn the_module_is_left_alone_without_work_and_kept_in_step_with_it() {
        store::with_scratch(|a| {
            let text = a.alloc_str(VS_FLOAT).unwrap();
            let l = super::super::lower::compile_to_ir(a, Stage::Vertex, text).expect("lowers");
            let before = l.module.instrs.as_ptr();
            let same = |k: VtxKey| decode_inputs(a, &l.module, k).unwrap().instrs.as_ptr() == before;
            assert!(same(VtxKey::NONE));
            let mut k = VtxKey::NONE;
            k.set(3, VtxFormat::new(VTX_UBYTE, 4, true, false));
            assert!(same(k), "location 3 is not loaded");
            let mut k = VtxKey::NONE;
            k.set(0, VtxFormat::new(VTX_FLOAT, 4, false, false));
            assert!(same(k), "four floats are the words");
        })
        .unwrap();
        let src = "attribute vec4 a; varying vec4 v; void main(){ vec4 acc = vec4(0.0); \
                   for (int i = 0; i < 2; i++) { if (a.x > 0.5) { acc += a; } else { acc -= a; } } \
                   v = acc; gl_Position = vec4(0.0); }";
        let f = VtxFormat::new(VTX_UBYTE, 4, true, false);
        let mut key = VtxKey::NONE;
        key.set(0, f);
        /* the decoded program against the plain one fed the CPU's floats:
         * both branches, the loop around them */
        for e in [[255u8, 51, 0, 255], [0, 51, 0, 255]] {
            let got = run(src, key, words(&e));
            let want = run(src, VtxKey::NONE, core::array::from_fn(|c| reference(f, &e, c)));
            for c in 0..4 {
                assert!(close(got[c], want[c], ulps(f)), "{e:?} lane {c}: {got:x?} want {want:x?}");
            }
        }
    }

    /// The key's words carry every location's byte and read back.
    #[test]
    fn the_key_words_round_trip() {
        let mut k = VtxKey::NONE;
        k.set(0, VtxFormat::new(VTX_SHORT, 2, false, false));
        k.set(7, VtxFormat::new(VTX_UBYTE, 4, true, false));
        k.set(15, VtxFormat::new(VTX_HALF, 3, false, false));
        let [lo, hi] = k.words();
        assert_eq!(VtxKey::from_words(lo, hi), k);
        assert_eq!(k.at(15).kind(), VTX_HALF);
        assert_eq!(k.at(15).size(), 3);
        assert_eq!(k.at(15).dwords(), 2);
        assert_eq!(k.at(16), VtxFormat::NONE);
        assert!(!k.is_none());
    }
}
