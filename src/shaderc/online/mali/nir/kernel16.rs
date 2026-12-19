// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump operation around a built-in's fp32 kernel in the vertex walk
//! (plan #494 item fix-vs-kernel16; V12 and V13 of
//! docs/notes/mali-arithres-lowering.md). GLSL's lower_precision computes
//! a mediump expression at 16 bits, but `sin`, `cos`, `log2` and `exp2`
//! stay fp32 kernels in bifrost, so Mesa's NIR has a conversion on each
//! side of the kernel and fp16 arithmetic around it:
//!
//! * `tan(x)` is `sin(x) * (1.0 / cos(x))`: each kernel's result narrowed
//!   where it is made, `FRCP.f16` of the cosine's half and one one-lane
//!   `FMA.v2f16` (tools/mali/testdata/deqp_vskern16_tan);
//! * `log(x)` is `log2(x) * ln 2`: the narrowed kernel times the
//!   constant's half (deqp_vskern16_log);
//! * `exp(x)` is `exp2(x * log2 e)`: the attribute's lane narrowed alone,
//!   the fp16 product, its `F16_TO_F32`, then the fp32 kernel
//!   (deqp_vskern16_exp).
//!
//! Only the forms with a Mesa reference are built; any other keeps the
//! walk's refusal.

use super::*;

/// `v` is a one-lane fp32 kernel's result.
fn kernel32(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, 0) if vs.nodes[n as usize].bits == 32)
        && matches!(vs_alu_of(vs, v), Some((Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2, _)))
}

/// `v` is a one-lane fp16 value this file made of a kernel: its narrowing
/// or the reciprocal of one.
fn kernel16(vs: &Nir<'_>, v: Val) -> bool {
    let Val::Lane(n, 0) = v else { return false };
    let nd = vs.nodes[n as usize];
    nd.bits == 16
        && nd.width == 1
        && match nd.kind {
            Kind::Alu(Alu::F2f16) => kernel32(vs, nd.src[0]),
            Kind::Alu(Alu::Frcp) => kernel16(vs, nd.src[0]),
            _ => false,
        }
}

/// The half of a kernel's fp32 result: lower_precision's `f2fmp` right
/// after the kernel ([`vs_narrow_stored`]). A value already fp16 is itself.
fn narrowed(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    if kernel16(vs, v) {
        Ok(v)
    } else {
        vs_narrow_stored(vs, v)
    }
}

/// The mediump product `id` is `exp`'s `x * log2 e`: a float of one
/// attribute's lane and a constant, which an `exp2` alone reads. The walk
/// makes it at 32 bits, and [`vs_kernel16`] of the `exp2` makes it again at
/// 16 bits, the lane narrowed alone.
pub(super) fn vs_exp_product(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    id: ValueId,
    s: &[ir::Src; 3],
    width: usize,
) -> bool {
    let float = s[..2].iter().all(|&sk| (1..width).all(|i| lane(w, sk, i) == lane(w, sk, 0)));
    let input = |v: Val| {
        matches!(v, Val::Lane(n, _)
            if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }))
    };
    let (p, q) = (lane(w, s[0], 0), lane(w, s[1], 0));
    let operands = input(p) && matches!(q, Val::Const(_)) || matches!(p, Val::Const(_)) && input(q);
    let mut readers = m.instrs.iter().filter(|op| matches!(op, IrOp::Alu(_, e) if e.iter().any(|r| r.val == id)));
    float
        && operands
        && matches!(readers.next(), Some(IrOp::Alu(AluOp::Fexp2, e)) if e[0].val == id)
        && readers.next().is_none()
}

/// Lane `l` of the mediump operation `a` (IR value `id`, sources `s`, of
/// `lanes` lanes) when it is one of this file's forms: its fp16 result, or
/// for `exp2` the fp32 kernel of the widened fp16 product. None for any
/// other operation, which the walk goes on with.
///
/// Scalars only (every lane of a source the same value, as the front end
/// spreads a `float`): Mesa narrows a vector's kernels in pairs and joins
/// the fp16 products (`V2F32_TO_V2F16`, `MKVEC.v2i16`, a two-lane
/// `FMA.v2f16`; deqp_vskern16_{tan,log,exp}_vec2), which is not built
/// here.
#[allow(clippy::too_many_arguments)]
pub(super) fn vs_kernel16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    id: u32,
    s: &[ir::Src; 3],
    l: usize,
    lanes: usize,
) -> Result<Option<Val>, MaliError> {
    let u = Val::Undef;
    /* the lanes as the walk holds them, a 16-bit one not widened */
    let x = [lane(w, s[0], l), lane(w, s[1], l), lane(w, s[2], l)];
    let arity = super::super::nir_fs::ir_arity(a);
    if (0..arity).any(|k| (0..lanes).any(|i| lane(w, s[k], i) != lane(w, s[k], 0))) {
        return Ok(None);
    }
    match a {
        /* `1.0 / cos(x)`: `FRCP.f16 r0, r0^.h00` of the narrowed cosine */
        AluOp::Frcp if kernel32(vs, x[0]) && matches!(vs_alu_of(vs, x[0]), Some((Alu::Fsin | Alu::Fcos, _))) => {
            let h = narrowed(vs, x[0])?;
            Ok(Some(Val::Lane(vs_node16w(vs, Alu::Frcp, [h, u, u], 1)?, 0)))
        }
        AluOp::Fmul => {
            /* `pow`'s `log2(a) * b` under its `exp2` is the one `fpow` */
            if m.instrs.iter().any(|op| matches!(op, IrOp::Alu(AluOp::Fexp2, e) if e[0].val == ValueId(id))) {
                return Ok(None);
            }
            let Some(k) = (0..2).find(|&k| kernel32(vs, x[k])) else { return Ok(None) };
            let other = match x[1 - k] {
                /* the constant's half, the second source */
                Val::Const(c) => Val::Const(half(c)?),
                /* `sin(x) * (1.0 / cos(x))` */
                v if kernel16(vs, v) && vs.is_alu(v, Alu::Frcp) => v,
                _ => return Ok(None),
            };
            let h = narrowed(vs, x[k])?;
            /* the source's operand order, a constant second */
            let src = if k == 0 || matches!(other, Val::Const(_)) { [h, other, u] } else { [other, h, u] };
            Ok(Some(Val::Lane(vs_node16w(vs, Alu::Fmul, src, 1)?, 0)))
        }
        /* `exp2(x * log2 e)` of a mediump attribute's lane: the walk made
         * the product at 32 bits; Mesa's is fp16, of the lane narrowed
         * alone, and the kernel reads its `f2f32` */
        AluOp::Fexp2 => {
            let Some((Alu::Fmul, [p, q, _])) = vs_alu_of(vs, x[0]) else { return Ok(None) };
            let Val::Lane(prod, 0) = x[0] else { return Ok(None) };
            let (l, c) = match (p, q) {
                (l @ Val::Lane(..), Val::Const(c)) | (Val::Const(c), l @ Val::Lane(..)) => (l, c),
                _ => return Ok(None),
            };
            let input = matches!(l, Val::Lane(n, _)
                if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }));
            /* the product is the kernel's alone, and mediump itself */
            if vs.nodes[prod as usize].bits != 32
                || !input
                || vs.uses(prod).next().is_some()
                || m.instrs
                    .iter()
                    .filter(|op| matches!(op, IrOp::Alu(_, e) if e.iter().any(|r| r.val == s[0].val)))
                    .count()
                    != 1
                || vs_class_of(vs, m, s[0].val)? != Prec::Medium
            {
                return Ok(None);
            }
            let c = Val::Const(half(c)?);
            let h = Val::Lane(vs_node16w(vs, Alu::F2f16, [l, u, SCALAR_F2F16], 1)?, 0);
            let p16 = Val::Lane(vs_node16w(vs, Alu::Fmul, [h, c, u], 1)?, 0);
            let wide = vs.alu(Alu::F2f32, p16, u, u)?;
            Ok(Some(vs.alu(Alu::Fexp2, wide, u, u)?))
        }
        _ => Ok(None),
    }
}
