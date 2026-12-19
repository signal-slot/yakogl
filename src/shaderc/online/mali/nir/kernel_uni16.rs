// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A built-in's fp32 kernel of an fp16 uniform in the vertex walk (plan #494
//! item fix-vs-widekernel). `sin`, `cos`, `log2` and `exp2` stay fp32
//! kernels in bifrost, so where the front end keeps the class of a
//! transcendental of a mediump uniform (lower.rs `full_width_args`), Mesa
//! loads each lane of the uniform's FAU word as it is, widens it (`f2f32`,
//! `F16_TO_F32 u5.w1.h0`) and runs the kernel on it lane by lane, in lane
//! order, with nothing narrowed between the kernel and its fp32 reader:
//!
//! * `asin(sin(d))` of a mediump `vec4` uniform `d`
//!   (random.trigonometric.vertex.23, tools/mali/testdata/deqp_vswidek_tv23:
//!   `F16_TO_F32`, then `FSIN_TABLE`/`FCOS_TABLE` per lane);
//! * `asin(exp2(y).zwyx)` of a mediump `vec4` uniform `y`
//!   (random.all_features.vertex.87, deqp_vswidek_av87: `F16_TO_F32`, then
//!   `FMA_RSCALE`/`FEXP` per lane).
//!
//! The walk's widening of a 16-bit operand ([`vs_widen`]) already gives
//! these nodes, so the kernel needs no form of its own: this test only lets
//! the walk's vertex kernel checks (a kernel of more lanes than one
//! attribute's load, a kernel of a computed operand) take this operand.
//!
//! av87's `asin` is not built here: `exp2`'s result is never negative, so
//! Mesa's range analysis folds `build_asin`'s `|x|` and `sign(x)` of it
//! (nir_opt_algebraic.py `('fabs', 'a(is_not_negative)')` and the `fsign`
//! of a `ge_zero` value; the reference's `FMA.f32 r2, r1, u7.w0, u7.w1`
//! with no `.abs`, one `FCMP_OR.f32.lt.m1 r3, 0x0, r1` and a `CSEL` for
//! the sign's product), a form of the vertex `asin` lowering this walk does
//! not build. That `asin` is refused by its owner's name,
//! [`MaliError::FusedMultiplyAdd`] (the vertex `asin`/`acos` lowering).

use super::*;

/// The operand lanes `x` (the walk's, a 16-bit one widened) of the kernel
/// `a` (IR value `id`) over `lanes` lanes are each the `f2f32` of an fp16
/// uniform's lane ([`Kind::Uniform`] at 16 bits) that Mesa loads and widens
/// for the fp32 kernel: true. False for any other operation or operand,
/// and for an operand with no lane. An `exp2` whose result an `asin` reads
/// is refused as the `asin`'s ([`MaliError::FusedMultiplyAdd`], above).
pub(super) fn vs_kernel_uniform16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    id: u32,
    a: AluOp,
    x: &[Val; 4],
    lanes: usize,
) -> Result<bool, MaliError> {
    if !matches!(a, AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 | AluOp::Fexp2) {
        return Ok(false);
    }
    let widened = |v: Val| match vs_alu_of(vs, v) {
        Some((Alu::F2f32, [Val::Lane(n, _), ..])) => {
            matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })
        }
        _ => false,
    };
    let mut live = x.iter().take(lanes).filter(|&&v| v != Val::Undef).peekable();
    if !(live.peek().is_some() && live.all(|&v| widened(v))) {
        return Ok(false);
    }
    /* the `fsign` of this `exp2` that `asin`'s sign product reads
     * ([`is_asin_sign`]) */
    let sign_of_kernel =
        |r: ir::Src| matches!(m.def(r.val), Some(IrOp::Alu(AluOp::Fsign, e)) if e[0].val == ValueId(id));
    let asin =
        m.instrs.iter().any(|op| matches!(op, IrOp::Alu(AluOp::Fmul, e) if is_asin_sign(m, e) && sign_of_kernel(e[1])));
    if a == AluOp::Fexp2 && asin {
        return Err(MaliError::FusedMultiplyAdd);
    }
    Ok(true)
}
