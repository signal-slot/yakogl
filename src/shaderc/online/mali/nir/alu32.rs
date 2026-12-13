// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The vertex walk's ALU operations at 32 bits: those no 16-bit form takes
//! ([`forms`](super::forms)). [`vs_alu32`] reads the operands and makes
//! what is made of a whole vector; each lane is made by the file of its
//! kind of operation.

mod arith;
mod dot;
mod fma;
mod int;
mod math;
mod select;

use super::*;

/// Lane `l` of an ALU operation and what its file reads of it.
#[derive(Clone, Copy)]
struct Lane32<'a> {
    id: ValueId,
    a: AluOp,
    s: [ir::Src; 3],
    width: usize,
    /// The lanes made one at a time (0 where a 16-bit compare made all).
    lanes: usize,
    medium: bool,
    /// [`split_const`] of a product.
    split: [bool; 2],
    l: usize,
    /// The operands' lanes, widened.
    xs: &'a [[Val; 4]; 3],
}

/// Lanes an operation makes for every lane at once, at the first one walked.
struct Held([Val; 4], [Val; 4]);

/// The ALU operation `at` into `out`.
pub(super) fn vs_alu32(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    mask_chains: &mut [MaskChain; MAX_MASK_CHAINS],
    at: &AluSite,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let AluSite { id, a, s, width, .. } = *at;
    /* a mediump operation of a lowp or mediump sampler's texels
     * other than the fp16 arms' is fp16 in Mesa too, a form
     * this fp32 walk does not build (mali-vs-lookups.md §7) */
    let medium = vs_class_of(vs, m, ValueId(id.0))? == Prec::Medium;
    if medium
        && (0..super::super::nir_fs::ir_arity(a)).any(|k| {
            (0..width.max(1)).any(|i| {
                matches!(lane(w, s[k], i), Val::Lane(n, _)
                                if matches!(vs.nodes[n as usize].kind, Kind::VsTex { medium: true, .. }))
            })
        })
    {
        return Err(MaliError::TexVertex);
    }
    /* lanes an arm makes for every lane at once, at lane 0 */
    let mut held = Held([Val::Undef; 4], [Val::Undef; 4]);
    let split = if a == AluOp::Fmul { split_const(w, &s, width) } else { [false; 2] };
    /* the operands' lanes, a 16-bit one widened ([`vs_widen`]) */
    let mut xs = [[Val::Undef; 4]; 3];
    for (k, xk) in xs.iter_mut().enumerate().take(super::super::nir_fs::ir_arity(a)) {
        for (i, x) in xk.iter_mut().enumerate().take(width.max(1)) {
            /* but the fp16 sum an `int()` reads ([`vs_f2i_sum16`]) */
            let v = lane(w, s[k], i);
            let sum16 = a == AluOp::F2i
                && matches!(v, Val::Lane(n, 0) if vs.nodes[n as usize]
                                == NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 1, ..vs.nodes[n as usize] }
                                && matches!(vs.nodes[n as usize].src[1], Val::Const(_)));
            /* and a `b2f`'s 16-bit mask, widened in its lane's
             * turn below: each lane's `S16_TO_S32` stands before
             * its own `CSEL` (deqp_audit_v1_swz_mediump_bvec2_grg_vs) */
            let mask16 = a == AluOp::B2f && vs_is_mask16(vs, v);
            *x = if sum16 || mask16 { v } else { vs_widen(vs, v)? };
        }
    }
    /* an invariant output's sum or product of a 16-bit value
     * and another run-time one that no fp16 arm took: the highp
     * `gl_Position += vec4(value.xyz / 1.0 + a_input.xyz * 0.1,
     * 1.0)` in a loop (deqp_vscprod_inv_loop3_lowp, Mesa's 82
     * words against 99 here), the mediump `a_input + 0.05 *
     * vec4(fract(value.xyz / 1.0e2), 1.0)`
     * (deqp_loops2_vs_inv_mediump_2, Mesa's all at 16 bits).
     * Mesa's words are not this fp32 walk's, so they keep the
     * refusal they had */
    if matches!(a, AluOp::Fadd | AluOp::Fmul) && vs.exact_build {
        let half16 = |v: Val| matches!(v, Val::Lane(n, _) if vs.nodes[n as usize].bits == 16);
        let konst = |v: Val| matches!(v, Val::Const(_));
        if (0..2).any(|k| (0..width.max(1)).any(|i| half16(lane(w, s[k], i)) && !konst(lane(w, s[1 - k], i)))) {
            return Err(MaliError::ArithConstant);
        }
    }
    /* a constant times a 16-bit product with a constant
     * ([`vs_fmul16_input`]'s) that the pair arm did not take (a
     * vec3's, whose third lane is alone): Mesa's is fp16 too,
     * folded (nir_opt_algebraic.py:2406) or, exact, kept; this
     * fp32 walk has neither form: refused by name */
    if a == AluOp::Fmul && medium {
        let cprod = |v: Val| {
            matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize],
                            NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, src: [_, Val::Const(_), _], .. }))
        };
        let konst = |v: Val| matches!(v, Val::Const(_));
        if (0..2).any(|k| (0..width.max(1)).any(|i| konst(lane(w, s[k], i)) && cprod(lane(w, s[1 - k], i)))) {
            return Err(MaliError::ArithConstant);
        }
    }
    /* `degrees`: Mesa's factor is the literal 57.29578
     * (builtin_functions.cpp `_degrees`, 0x42652EE1), the front
     * end's `180.0 / PI` in fp32 one ulp below it; this fp32
     * product takes Mesa's word, as the fragment walk's
     * (deqp_constprod_constchain_degrees_vs's FAU word). Only
     * a call's product, as the front end marks it (ir.rs
     * `Module::degrees`): a source's own `x * (180.0 /
     * 3.14159265)` is 0x42652EE0 in Mesa too, as written
     * (fold-audit-vs V8, deqp_foldvs_deg_*). At 16 bits both
     * round to the same half */
    if a == AluOp::Fmul && m.is_degrees(ValueId(id.0)) {
        const DEGREES: u32 = (180.0 / core::f32::consts::PI).to_bits();
        for (k, xk) in xs.iter_mut().enumerate().take(2) {
            if matches!(m.def(s[k].val), Some(IrOp::ConstF32(c)) if c.iter().all(|&b| b == DEGREES)) {
                *xk = [Val::Const(DEGREES + 1); 4];
            }
        }
    }
    /* a mediump compare against a constant: at 16 bits, every
     * lane at once ([`vs_cmp16`]) */
    let lanes = match vs_cmp16_ok(vs, m, w, a, &s, width)? {
        Some((k, wd)) => {
            vs_cmp16(vs, w, a, &s, k, wd, out)?;
            0
        }
        None => width,
    };
    /* a mediump kernel of a vec3 or vec4 runs lane by lane in
     * Mesa's narrowing groups ([`vs_kernel_groups`]) */
    let ord = if medium { vs_kernel_groups(vs, a, &xs[0], lanes) } else { [0, 1, 2, 3] };
    for &l in ord.iter().take(lanes) {
        let o = &mut out[l];
        let x = |k: usize| xs[k][l];
        /* a lane past an operand's: the front end gives a
         * built-in or a `++` of a narrower local the width of
         * its result (`abs` of a `vec2` local, four lanes), and
         * Mesa's operation has the operand's width, so nothing
         * is computed for the lane (deqp_varylink_op_abs_vec2:
         * the `abs` of two lanes only). A reduction reads its
         * operands whole at lane 0 */
        let reduces = matches!(a, AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 | AluOp::Bany | AluOp::Ball);
        /* a select with one undef arm is its other arm
         * (nir_opt_undef.c `opt_undef_csel`): the `bcsel(i ==
         * k, x, old)` the front end makes of a store at a
         * run-time index (`tmp[ui_zero] = x`) into a local not
         * yet written (deqp_posvaryres_struct_local_loop) */
        if a == AluOp::Bcsel && x(0) != Val::Undef && (x(1) == Val::Undef) != (x(2) == Val::Undef) {
            *o = if x(1) == Val::Undef { x(2) } else { x(1) };
            continue;
        }
        /* atan's sign: the front end's `fabs(t) * fsign(x)`
         * (builtin_call.rs `atan`) is Mesa's `nir_copysign(t,
         * x)`, `ior(iand(t, 0x7fffffff), iand(x, 0x80000000))`
         * with the sign's mask built first (nir_builtin_builder.h;
         * deqp_fmaloc_fma_atan: `LSHIFT_AND.i32 r1, r2^, 0x0.b00,
         * u9.w0`, `LSHIFT_AND.i32 r0, r0^, 0x0.b00, 0x7FFFFFFF`,
         * `LSHIFT_OR.i32`), on the vector before it is
         * scalarised: every lane's sign mask, every lane's
         * magnitude, then each lane's `ior` (made at lane 0,
         * `held`). The `fsign` only it reads is not built
         * ([`atan_vs::is_atan_fsign`]). An `atan` of constants
         * is the op-by-op fold below, and a mediump one is
         * fp16 in Mesa (K11 of
         * docs/notes/mali-fmares2-lowering.md), no form here */
        if a == AluOp::Fsign && atan_vs::is_atan_fsign(m, id.0 as usize) && !matches!(x(0), Val::Const(_)) {
            if medium {
                return Err(MaliError::Arithmetic);
            }
            *o = Val::Undef;
            continue;
        }
        if let Some((t, sx)) = atan_vs::atan_sign(m, a, &s).filter(|_| !medium) {
            let u = Val::Undef;
            let tv =
                |i: usize| lane(w, ir::Src { val: t.val, swizzle: [t.swizzle[s[0].swizzle[i] as usize & 3]; 4] }, 0);
            let xv =
                |i: usize| lane(w, ir::Src { val: sx.val, swizzle: [sx.swizzle[s[1].swizzle[i] as usize & 3]; 4] }, 0);
            if l == 0 {
                let live = |i: usize| !matches!(tv(i), Val::Const(_) | Val::Undef) && xv(i) != Val::Undef;
                for (i, h) in held.0.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                    let xi = vs_widen(vs, xv(i))?;
                    *h = vs.alu(Alu::Iand, xi, Val::Const(0x8000_0000), u)?;
                }
                for (i, h) in held.1.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                    *h = vs.alu(Alu::Iand, tv(i), Val::Const(0x7fff_ffff), u)?;
                }
            }
            /* a lane of constants among the others (`atan(vec4(c,
             * c, 0, 0))`, random.trigonometric.vertex.17) is
             * NIR's constant fold of the same `ior`/`iand` */
            if let (Val::Const(ct), Val::Const(cx)) = (tv(l), xv(l)) {
                *o = Val::Const((ct & 0x7fff_ffff) | (cx & 0x8000_0000));
                continue;
            }
            if matches!(tv(l), Val::Const(_)) {
                return Err(MaliError::Arithmetic);
            }
            *o = if held.0[l] == Val::Undef { u } else { vs.alu(Alu::Ior, held.1[l], held.0[l], u)? };
            continue;
        }
        if !reduces && (0..super::super::nir_fs::ir_arity(a)).any(|k| x(k) == Val::Undef) {
            *o = Val::Undef;
            continue;
        }
        /* a mediump operation on a built-in kernel's result
         * (`tan`'s `sin(x) * (1.0 / cos(x))`, `log`'s `log2(x) *
         * ln 2`), or a kernel of a computed mediump operand
         * (`exp`'s `exp2(x * log2 e)`): Mesa's are fp16 around
         * the fp32 kernel (deqp_arith_op_angle_tan_vs_mediump:
         * `FRCP.f16`, `FMA.v2f16`), arith step 6, no form in
         * this fp32 walk. `pow`'s `exp2(log2(a) * b)` is the
         * one `fpow` at either precision
         * (deqp_arith_op_exponential_pow_vs_mediump) */
        if medium {
            /* the forms built fp16 around the kernel ([`vs_kernel16`]) */
            if let Some(v) = vs_kernel16(vs, m, w, a, id.0, &s, l, lanes)? {
                *o = v;
                continue;
            }
            let kernel = |v: Val| {
                matches!(vs_alu_of(vs, v), Some((Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2 | Alu::Fpow, _)))
            };
            let arity = super::super::nir_fs::ir_arity(a);
            let pow_inner = a == AluOp::Fmul
                && m.instrs.iter().any(|op| matches!(op, IrOp::Alu(AluOp::Fexp2, e) if e[0].val == ValueId(id.0)));
            if (0..arity).any(|k| kernel(x(k))) && !pow_inner {
                return Err(MaliError::Arithmetic);
            }
            let pow = matches!(vs_alu_of(vs, x(0)), Some((Alu::Fmul, [p, q, _]))
                            if vs.is_alu(p, Alu::Flog2) || vs.is_alu(q, Alu::Flog2));
            /* a mediump kernel of a vec3 or a vec4 (`sin`,
             * `cos` of three lanes or four, `exp2`, `log2` of
             * four): compared with Mesa's words for the lanes
             * of one attribute's load, which run in its
             * narrowing groups ([`vs_kernel_groups`],
             * deqp_arithres_vswide_*). Any other operand of
             * that many lanes has no reference: refused, not
             * guessed */
            /* (a scalar's operand is one lane in every lane) */
            let n = (0..lanes).filter(|&i| xs[0][i] != Val::Undef && !xs[0][..i].contains(&xs[0][i])).count();
            let wide = match a {
                AluOp::Fsin | AluOp::Fcos => n > 2,
                AluOp::Fexp2 | AluOp::Flog2 => n > 3 && !pow,
                _ => false,
            };
            let load = |v: Val| match v {
                Val::Lane(n, _)
                    if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) =>
                {
                    Some(n)
                }
                _ => None,
            };
            /* or each lane an fp16 uniform's, widened for the
             * fp32 kernel ([`vs_kernel_uniform16`]) */
            let uni16 = vs_kernel_uniform16(vs, m, id.0, a, &xs[0], lanes)?;
            if wide
                && !uni16
                && !(0..lanes)
                    .filter(|&i| xs[0][i] != Val::Undef)
                    .all(|i| load(xs[0][i]).is_some() && load(xs[0][i]) == load(xs[0][0]))
            {
                return Err(MaliError::Arithmetic);
            }
            if matches!(a, AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 | AluOp::Fexp2)
                && vs_alu_of(vs, x(0)).is_some()
                && !uni16
                && !(a == AluOp::Fexp2 && pow)
            {
                return Err(MaliError::Arithmetic);
            }
        }
        /* a mediump sum or product of two constants: fp16 at
         * each step, every constant rounded to half and every
         * result too (lower_precision, then
         * `nir_opt_constant_folding` at 16 bits; [`fold16`]).
         * deqp_constop_mat3sub_vs's `in0 - in1` and the sum of
         * its columns: x is -2^-11 (`0x9000`) where fp32 gives
         * -2.98e-8, which no fp16 holds. A result fp16 holds
         * only as a subnormal keeps the fp32 fold */
        if let (AluOp::Fadd | AluOp::Fmul, Val::Const(p), Val::Const(q)) = (a, x(0), x(1)) {
            if medium {
                if let Ok(c) = fold16(a, p, q) {
                    *o = Val::Const(c);
                    continue;
                }
            }
        }
        /* a statement of a product of compare results */
        if a == AluOp::Fmul && l == 0 && width <= 1 {
            if let Some(v) = vs_chain_step(vs, m, mask_chains, id.0, &s, x(0), x(1))? {
                *o = v;
                continue;
            }
        }
        let q = Lane32 { id, a, s, width, lanes, medium, split, l, xs: &xs };
        let made = match a {
            AluOp::Fadd | AluOp::Fneg | AluOp::Frcp | AluOp::Fmul => arith::vs_arith32(vs, m, w, &q)?,
            AluOp::Ffma => fma::vs_fma32(vs, m, w, &q, &mut held)?,
            AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 | AluOp::Bany | AluOp::Ball => dot::vs_dot32(vs, m, w, &q)?,
            AluOp::Bcsel => select::vs_select32(vs, m, w, &q)?,
            AluOp::Fmax
            | AluOp::Fmin
            | AluOp::Fsin
            | AluOp::Fcos
            | AluOp::Flog2
            | AluOp::Fexp2
            | AluOp::Fceil
            | AluOp::Fsign
            | AluOp::Fabs
            | AluOp::Ffloor
            | AluOp::Ffract
            | AluOp::Frsq
            | AluOp::Fsqrt => math::vs_math32(vs, m, w, &q, &mut held)?,
            _ => int::vs_int32(vs, m, w, &q)?,
        };
        *o = match made {
            Some(v) => v,
            None => fold32(vs, m, w, &q)?,
        };
    }
    /* a mediump product built at 32 bits ([`Nir::medium32`]) */
    if medium && a == AluOp::Fmul {
        for o in out.iter().take(lanes) {
            if let Val::Lane(n, _) = *o {
                if vs.nodes[n as usize].kind == Kind::Alu(Alu::Fmul) && vs.nodes[n as usize].bits == 32 {
                    vs.medium32[n as usize / 64] |= 1 << (n % 64);
                }
            }
        }
    }
    /* a dot product (and a reduction) is one value, whatever
     * width the IR gives it */
    if matches!(a, AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 | AluOp::Bany | AluOp::Ball) {
        *out = [out[0]; 4];
    }
    Ok(())
}

/// Lane `q.l` of an operation of constants that no file above folds.
fn fold32(vs: &mut Nir<'_>, m: &Module<'_>, w: &Walk<'_>, q: &Lane32<'_>) -> Result<Val, MaliError> {
    let Lane32 { id, a, s, l, xs, .. } = *q;
    let x = |k: usize| xs[k][l];
    Ok(match a {
        /* `log2`, `exp2`, `pow`, `exp` and `log` of constants:
         * the GLSL front end folds the call with the C
         * library at fp32 ([`super::super::nir_fs::libm_call`]), as
         * in the fragment walk; `fold::fold_float`'s op-by-op
         * fold has no exact form for them
         * (deqp_arith_constexpr_flog2_vs_highp,
         * deqp_arith_constexpr_fexp2_vs_highp). A result that
         * is not zero or a normal float has no reference */
        _ if (0..super::super::nir_fs::ir_arity(a)).all(|i| matches!(x(i), Val::Const(_)))
            && super::super::nir_fs::libm_call(m, a, &s, w.vals, l).is_some() =>
        {
            let (f, p, q) = super::super::nir_fs::libm_call(m, a, &s, w.vals, l).ok_or(MaliError::ConstantFold)?;
            let r = crate::shaderc::online::mesa_fold::fold_glsl(f, p, q).to_bits();
            /* a lane past the call's exact width
             * ([`ir::Module::lanes_of`]): the front end
             * records a built-in of a constant `vec2` or
             * `vec3` four lanes wide (`comps`) and the
             * constant's padding lanes are 0, so `log2` or
             * `log` of them is -inf. Mesa's call has the
             * argument's width and computes nothing for the
             * lane (deqp_vsconst3_random_vertex56's `log(vec2(63,
             * 355))`) */
            if !plain(r) && m.lanes_of(ValueId(id.0)).is_some_and(|n| l >= usize::from(n)) {
                Val::Undef
            } else if !plain(r) {
                return Err(MaliError::ConstantFold);
            } else {
                vs.note_user(Prod::Folded);
                Val::Const(r)
            }
        }
        /* another operation of constant lanes: the folds
         * `fold::fold_float` makes exactly (`sign`, an
         * `exp2` of an integer, ...), which are the bits
         * any libm gives; the others keep the refusal */
        _ if (0..super::super::nir_fs::ir_arity(a)).all(|i| matches!(x(i), Val::Const(_))) => {
            let c = |i: usize| match x(i) {
                Val::Const(c) => c,
                _ => 0,
            };
            let r = fold::fold_float(a, c(0), c(1), c(2)).ok_or(MaliError::Arithmetic)?;
            vs.note_user(Prod::Folded);
            Val::Const(r)
        }
        _ => return Err(MaliError::Arithmetic),
    })
}
