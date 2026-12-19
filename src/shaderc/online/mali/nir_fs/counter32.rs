// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A highp float loop counter in a mediump fragment shader's kept loop
//! ([`counter32`]): dEQP-GLES2's `loops.*_{uniform,dynamic}_iterations.
//! basic_highp_float_fragment`, `for (highp float ndx = 0.05; ndx < uf_one;
//! ndx += uf_third)` beside a mediump `res`. lower_precision lowers no
//! operation that reads a highp value (lower_precision.cpp:304-305), so
//! Mesa keeps the counter as one fp32 phi (`IADD_IMM.i32 rN, 0x0,
//! #0x3D4CCCCD`, [`walk_kept_loop`] marking it a root of the highp island,
//! [`Fs::hp32`]) beside the 16-bit pair phis of `res`, and builds its test
//! and step at fp32 on the highp uniforms' own words: `FCMP_OR.f32.ge.m1 r1,
//! r2, u2.w1` and `FADD.f32 r2, r2^, u2.w0`
//! (deqp_loops2_fs_for_uni_basic_highp_float), or with a highp copy of a
//! varying, `FMA.f32 r1, u2.w1, r2, 0x0.neg` for the bound and `FMA.f32 r3,
//! u2.w0, r2, r3^` for the step (deqp_hpcounter_fs_for_dyn_basic_highp_float).

use super::*;

/// `v` is the counter's phi ([`walk_kept_loop`]: a 32-bit phi of one lane
/// the island's roots hold) or fp32 arithmetic that reads it.
fn counter_lane(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let nd = f.nir.nodes[n as usize];
    match nd.kind {
        Kind::Phi => nd.bits == 32 && nd.width == 1 && f.int_hi[n as usize / 64] >> (n % 64) & 1 != 0,
        Kind::Alu(op) => {
            nd.bits == 32
                && depth < 8
                && float32_op(op)
                && nd.src[..op.arity()].iter().any(|&s| counter_lane(f, s, depth + 1))
        }
        _ => false,
    }
}

/// The arm of [`walk_instr`] for a highp counter's operations in a kept
/// loop of a mediump shader: an `fadd`, `fmul`, `ffma` or float compare
/// whose operands are the counter's island, the highp island ([`Fs::hp32`]:
/// `highp float one = v_one`), constants or fp32 uniforms
/// ([`Fs::narrowed_uniform`], read as their 32-bit words), with the counter
/// or such a uniform among them. Built at fp32 ([`Fs::op32`]); `None` for
/// any other instruction. Out of line, as [`walk_instr`]'s arms: its
/// locals stay out of the walk's frames (tests/mali_locals.rs).
#[inline(never)]
pub(super) fn counter32(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    op: &ir::Op,
    vals: &[[Val; 4]],
    prec: FsPrecision,
) -> Result<Option<Option<[Val; 4]>>, MaliError> {
    let ir::Op::Alu(a @ (AluOp::Fadd | AluOp::Fmul | AluOp::Ffma | AluOp::Flt | AluOp::Fle | AluOp::Feq), s) = *op
    else {
        return Ok(None);
    };
    if prec.highp || f.kept.is_none() || f.int_hi.iter().all(|&w| w == 0) || width_of(m, ir::ValueId(id.0)) != 1 {
        return Ok(None);
    }
    /* only in a shader that carries such a counter: the other roots of the
     * island ([`int_high`], [`super::fselect`]) keep their own arms */
    let phi = |n: usize| matches!(f.nir.nodes[n], NirNode { kind: Kind::Phi, bits: 32, width: 1, .. });
    if !(0..f.nir.n).any(|n| phi(n) && f.int_hi[n / 64] >> (n % 64) & 1 != 0) {
        return Ok(None);
    }
    let arity = ir_arity(a);
    let mut x = [Val::Undef; 3];
    let (mut counter, mut uniform) = (false, false);
    for (k, o) in x.iter_mut().enumerate().take(arity) {
        let v = lane(vals, s[k], 0);
        *o = match v {
            Val::Const(_) => v,
            _ if counter_lane(f, v, 0) => {
                counter = true;
                v
            }
            _ if f.hp32(v, 0) => v,
            _ => match f.narrowed_uniform(v) {
                Some(w) => {
                    uniform = true;
                    w
                }
                None => return Ok(None),
            },
        };
    }
    /* the counter's own operations, or the highp island's on a highp
     * uniform (the dynamic forms' bound `uf_one * one`) */
    if !counter && !(uniform && x[..arity].iter().any(|&v| f.hp32(v, 0))) {
        return Ok(None);
    }
    let at = id.0 as usize;
    let u = Val::Undef;
    let r = match a {
        AluOp::Fadd => f.op32(Alu::Fadd, [x[0], x[1], u], at)?,
        AluOp::Fmul => f.op32(Alu::Fmul, [x[0], x[1], u], at)?,
        AluOp::Ffma => f.op32(Alu::Ffma, x, at)?,
        AluOp::Flt => f.op32(Alu::Fcmp(Cmpf::Lt), [x[0], x[1], u], at)?,
        AluOp::Fle => f.op32(Alu::Fcmp(Cmpf::Ge), [x[1], x[0], u], at)?,
        _ => f.op32(Alu::Fcmp(Cmpf::Eq), [x[0], x[1], u], at)?,
    };
    Ok(Some(Some([r, u, u, u])))
}
