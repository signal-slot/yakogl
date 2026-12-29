// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Shadow look-ups on a float depth texture compare in the shader, on the
//! GC7000.
//!
//! The texture engine compares only on a depth format (D16, D24X8), which
//! clamps the reference to [0, 1] and holds at most 24 bits of the texel.
//! ES 3.0.6 3.8.15.1 clamps neither for DEPTH_COMPONENT32F and
//! DEPTH32F_STENCIL8 ("If the texture's internal format indicates a
//! fixed-point depth texture, then Dt and Dref are clamped to the range
//! [0, 1]; otherwise no clamping is performed"), and dEQP's float shadow
//! cases have texels down to -0.5 and references at -0.1 and 1.1
//! (es3fTextureShadowTests.cpp). Mesa 26.2.1's etnaviv does the same as this
//! pass: its `Z32_FLOAT` rows are `EXT_R32F` "emulated" formats, and for a
//! sampler that views one under a compare `etna_get_fs` sets
//! `has_sample_tex_compare` and `shadow_compare_no_clamp`, so
//! `nir_lower_tex_shadow` compares a plain look-up's depth with the
//! unclamped reference (etnaviv_shader.c, etnaviv_compiler_nir.c;
//! docs/notes/gc-shadow-compare.md section 2).
//!
//! Run on the GC7000's module before selection, for the units of the
//! per-draw key's [`Planes::cmp_mask`] (the GL core keys a unit whose bound
//! texture is a float depth under GL_COMPARE_REF_TO_TEXTURE,
//! `yakogl_core::gpu::vivante::float_depth_compare`), every shadow look-up
//! on such a unit becomes
//!
//! ```text
//!   t   = tex(unit, coord, lod)       -- the same look-up, not a shadow one
//!   r   = coord.z (D2) | coord.w      -- the reference, as the IR has it
//!   r   = r * rcp(coord.w)            -- textureProj only (2D): r / q
//!   c   = r FUNC t.x                  -- Flt / Fle / Feq / Fne, GL's order
//!   val = b2f(c)                      -- the look-up's one float lane
//! ```
//!
//! with FUNC the unit's [`Planes::cmp_func`]; NEVER and ALWAYS are the
//! constant 0.0 and 1.0 and sample nothing. The plain look-up keeps the
//! coordinate, the level of detail, the gradients and the offset: its
//! selection reads the lanes its shape has (D2 x,y; Cube x,y,z; D2Array
//! x,y and the layer in z; the divisor in w for textureProj), so the
//! reference rides along unread. The texture engine filters the depth and
//! the compare is of the filtered value, as Mesa's lowering does (ES 3.0.6
//! 3.8.15.1 leaves the details of a LINEAR compare to the implementation).
//!
//! An empty mask returns the module untouched, so no shader changes by a
//! byte unless a draw keys it.

use super::super::arena::{AVec, Arena};
use super::super::ir::{self, AluOp, InstrId, Module, Node, Op, Prec, Range, ScalarType, Src, TexDim, ValueId};
use super::super::lower::Lowered;
use super::super::R;
use super::wide128::Planes;

/// What one instruction becomes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Plan {
    /// Left as it is.
    Keep,
    /// NEVER (false) or ALWAYS (true): the constant, no look-up.
    Constant(bool),
    /// The plain look-up and the compare by `func` (`compare_op & 7`, 1..=6);
    /// `proj`: the reference is divided by the coordinate's w first.
    Compare { func: u8, proj: bool },
}

impl Plan {
    /// The instructions inserted before the look-up's own id, which becomes
    /// the result: the plain look-up, the divide (two) and the compare.
    const fn extra(self) -> u32 {
        match self {
            Plan::Keep | Plan::Constant(_) => 0,
            Plan::Compare { proj, .. } => 2 + 2 * proj as u32,
        }
    }
}

fn plan(op: &Op, p: &Planes) -> Plan {
    match *op {
        Op::Tex { shadow: true, sampler, proj, .. } => match p.compare_of(sampler) {
            None => Plan::Keep,
            Some(0) => Plan::Constant(false),
            Some(7) => Plan::Constant(true),
            Some(func) => Plan::Compare { func, proj },
        },
        _ => Plan::Keep,
    }
}

/// GL's `ref FUNC texel` (ES 3.0.6 table 3.20) for `func` (GL function less
/// GL_NEVER, 1..=6) as one float compare: the opcode and whether its
/// operands are (texel, ref) rather than (ref, texel).
const fn compare_op(func: u8) -> (AluOp, bool) {
    match func {
        1 => (AluOp::Flt, false), // LESS:     r <  t
        2 => (AluOp::Feq, false), // EQUAL:    r == t
        3 => (AluOp::Fle, false), // LEQUAL:   r <= t
        4 => (AluOp::Flt, true),  // GREATER:  t <  r
        5 => (AluOp::Fne, false), // NOTEQUAL: r != t
        _ => (AluOp::Fle, true),  // GEQUAL:   t <= r
    }
}

/// `l` with every shadow look-up on a unit of `p.cmp_mask` compared in the
/// shader (module doc). Instructions keep program order in their ids, as in
/// `lodkey::remap_mag_switch`: the new ones are numbered right before the
/// look-up's id, which the result takes over, so every reader of the
/// look-up reads the compare's 0.0 or 1.0. A module without such a look-up,
/// or a key with no compare unit, comes back as it was.
pub fn compare_in_shader<'a>(a: &Arena<'a>, l: Lowered<'a>, p: Planes) -> R<'a, Lowered<'a>> {
    let m = l.module;
    if p.cmp_mask == 0 || !m.instrs.iter().any(|op| plan(op, &p) != Plan::Keep) {
        return Ok(l);
    }
    let n = m.instrs.len();
    /* old id -> new id: the instructions inserted before it, its own
     * included */
    let mut new_id: AVec<u32> = AVec::with_capacity(a, n)?;
    let mut acc = 0u32;
    for (i, op) in m.instrs.iter().enumerate() {
        acc += plan(op, &p).extra();
        new_id.push(a, i as u32 + acc)?;
    }
    let new_id = new_id.into_slice();
    let map = |v: ValueId| ValueId(new_id.get(v.0 as usize).copied().unwrap_or(v.0));

    let total = n + acc as usize;
    let mut instrs: AVec<Op> = AVec::with_capacity(a, total)?;
    let sized = !m.comps.is_empty();
    let mut comps: AVec<u8> = AVec::with_capacity(a, if sized { total } else { 0 })?;
    /* the precision and width tables in step, as lodkey carries them: the
     * inserted values are full-width float and bool math */
    let precs = !m.prec.is_empty();
    let mut prec: AVec<Prec> = AVec::with_capacity(a, if precs { total } else { 0 })?;
    let laned = !m.lanes.is_empty() && m.lanes.len() == m.instrs.len();
    let mut lanes: AVec<u8> = AVec::with_capacity(a, if laned { total } else { 0 })?;
    for (i, op) in m.instrs.iter().enumerate() {
        let op = super::super::lodkey::map_op(*op, &map);
        let mut push = |op: Op, width: u8| -> R<'a, Src> {
            let id = ValueId(instrs.len() as u32);
            instrs.push(a, op)?;
            if sized {
                comps.push(a, width)?;
            }
            if precs {
                prec.push(a, Prec::High)?;
            }
            if laned {
                lanes.push(a, width)?;
            }
            Ok(Src::splat(id))
        };
        let result = match (plan(&m.instrs[i], &p), op) {
            (Plan::Constant(v), _) => Op::ConstF32([if v { 1.0f32 } else { 0.0 }.to_bits(); 4]),
            (Plan::Compare { func, proj }, Op::Tex { dim, proj: op_proj, sampler, coord, lod, offset, .. }) => {
                let texel = push(
                    Op::Tex { dim, shadow: false, proj: op_proj, ret: ScalarType::F32, sampler, coord, lod, offset },
                    4,
                )?;
                let lane = |k: usize| Src { val: coord.val, swizzle: [coord.swizzle[k]; 4] };
                let mut reference = lane(if dim == TexDim::D2 { 2 } else { 3 });
                if proj {
                    let q = lane(3);
                    let rcp = push(Op::Alu(AluOp::Frcp, [q, q, q]), 1)?;
                    reference = push(Op::Alu(AluOp::Fmul, [reference, rcp, reference]), 1)?;
                }
                let (alu, swapped) = compare_op(func);
                let (x, y) = if swapped { (texel, reference) } else { (reference, texel) };
                let c = push(Op::Alu(alu, [x, y, x]), 1)?;
                Op::Alu(AluOp::B2f, [c, c, c])
            }
            (_, op) => op,
        };
        instrs.push(a, result)?;
        if sized {
            comps.push(a, m.comps.get(i).copied().unwrap_or(0))?;
        }
        if precs {
            prec.push(a, m.prec_of(ValueId(i as u32)))?;
        }
        if laned {
            lanes.push(a, m.lanes.get(i).copied().unwrap_or(0))?;
        }
    }

    let mut nodes: AVec<Node> = AVec::with_capacity(a, m.nodes.len() + acc as usize)?;
    let extra = |i: u32| m.instrs.get(i as usize).map_or(0, |op| plan(op, &p).extra());
    let body = copy_block(a, &m, m.body, &map, &extra, new_id, &mut nodes)?;
    Ok(Lowered {
        module: ir::Module {
            instrs: instrs.into_slice(),
            comps: if sized { comps.into_slice() } else { m.comps },
            prec: if precs { prec.into_slice() } else { m.prec },
            lanes: if laned { lanes.into_slice() } else { &[] },
            nodes: nodes.into_slice(),
            body,
            ..m
        },
        reflection: l.reflection,
    })
}

/// One block of `m.nodes` into `out`, with the new ids and each compared
/// look-up's inserted instructions right before its (result) node.
fn copy_block<'a>(
    a: &Arena<'a>,
    m: &Module<'_>,
    r: Range,
    map: &dyn Fn(ValueId) -> ValueId,
    extra: &dyn Fn(u32) -> u32,
    new_id: &[u32],
    out: &mut AVec<'a, Node>,
) -> R<'a, Range> {
    let mut level: AVec<Node> = AVec::new();
    for &node in m.nodes_of(r) {
        let copied = match node {
            Node::Instr(InstrId(i)) => {
                let id = new_id.get(i as usize).copied().unwrap_or(i);
                for j in (1..=extra(i)).rev() {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// GL's meaning of each keyed function over a few (ref, texel) pairs,
    /// with references and texels outside [0, 1] (nothing is clamped).
    #[test]
    fn each_function_is_gls_ref_func_texel() {
        let pairs = [(0.25f32, 0.5f32), (0.5, 0.5), (0.75, 0.5), (-0.1, 0.0), (1.1, 1.0), (-0.5, -0.5)];
        for func in 1..=6u8 {
            let (alu, swapped) = compare_op(func);
            for (r, t) in pairs {
                let (x, y) = if swapped { (t, r) } else { (r, t) };
                let got = match alu {
                    AluOp::Flt => x < y,
                    AluOp::Fle => x <= y,
                    AluOp::Feq => x == y,
                    AluOp::Fne => x != y,
                    _ => unreachable!(),
                };
                let want = match func {
                    1 => r < t,
                    2 => r == t,
                    3 => r <= t,
                    4 => r > t,
                    5 => r != t,
                    _ => r >= t,
                };
                assert_eq!(got, want, "func {func}, ref {r}, texel {t}");
            }
        }
    }
}
