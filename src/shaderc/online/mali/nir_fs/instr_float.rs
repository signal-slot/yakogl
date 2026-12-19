// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The float compare, negation, rounding, derivative, ffma, frcp and
//! min/max arms of [`walk_instr`].

use super::*;

/// The arms of [`walk_instr`] for float compares, fneg, fabs, rounding,
/// derivatives, ffma, frcp, fmax and fmin, in their order: `None` when none
/// takes the instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_float(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    op: &ir::Op,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    top: bool,
    lp: Option<Unroll<'_>>,
) -> Result<Option<[Val; 4]>, MaliError> {
    let at = id.0 as usize;
    let mut out = [Val::Undef; 4];
    match *op {
        ir::Op::Alu(a @ (AluOp::Flt | AluOp::Fle | AluOp::Feq), s) => {
            let w = width_of(m, ir::ValueId(id.0));
            let wide = !prec.highp && int_float_varying(f, vals, s, w);
            for (i, o) in out.iter_mut().enumerate().take(w) {
                /* a compare of a highp varying's lanes ([`Fs::hp_lane`]),
                 * every other operand a constant: lower_precision leaves
                 * it at fp32 (its operands are highp), `FCMP_OR.f32`
                 * (deqp_mixprec3_hp_bvec4's `lessThan` of two highp
                 * vec4, deqp_mixprec4_*, deqp_mixcol_hp_bool). A compare
                 * of arithmetic on them (refract's `k < 0.0`,
                 * tests/mali_fs_refract.rs) has no reference at fp32 */
                let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
                let island = |v: Val| matches!(v, Val::Const(_)) || f.hp_lane(v);
                if !prec.highp && (f.hp_lane(x) || f.hp_lane(y)) && island(x) && island(y) {
                    let u = Val::Undef;
                    *o = match a {
                        AluOp::Flt => f.op32(Alu::Fcmp(Cmpf::Lt), [x, y, u], at)?,
                        AluOp::Fle => f.op32(Alu::Fcmp(Cmpf::Ge), [y, x, u], at)?,
                        _ => f.op32(Alu::Fcmp(Cmpf::Eq), [x, y, u], at)?,
                    };
                    continue;
                }
                let (x, y) = (f.fp16_operand(x), f.fp16_operand(y));
                /* a compare of two undefined lanes (a varying the vertex
                 * shader never writes, [`super::super::link::FsConsts::undef`]):
                 * constant folding takes an undef source as 0
                 * (nir_opt_constant_folding.c `try_fold_alu`), so `e == e`
                 * is true (dEQP random.conditionals.combined.28's `if
                 * (bool(e == e))`, deqp_ctrlflow_fs_cond28_link) */
                if (x, y) == (Val::Undef, Val::Undef) && !prec.consts.is_empty() {
                    *o = nir::fold_int(a, Val::Const(0), Val::Const(0)).ok_or(MaliError::ConstantFold)?;
                    continue;
                }
                if x == Val::Undef || y == Val::Undef {
                    if i > 0 {
                        break;
                    }
                    return Err(MaliError::ColourForm);
                }
                /* an unrolled float counter's test (`for (float i = 0.0; i
                 * < 8.0; ..)`, cflow_71_deadloop) folds as an int's
                 * ([`nir::fold_int`]) */
                if matches!((x, y), (Val::Const(_), Val::Const(_))) {
                    *o = nir::fold_int(a, x, y).ok_or(MaliError::ConstantFold)?;
                    continue;
                }
                /* a -0.0 operand is the compare's new 0.0
                 * (nir_opt_algebraic.py:771-776, the sides already where
                 * glsl.rs `neg_zero_compares` puts them; negzero_const's
                 * `DISCARD.f32.eq r0^.h0, 0x0`) */
                let pz = |v: Val| if v == Val::Const(F32_NEG_ZERO) { Val::Const(0) } else { v };
                let (x, y) = (pz(x), pz(y));
                if wide {
                    *o = int_float_varying_lane(f, a, x, y, at)?;
                    continue;
                }
                /* an integer's float on either side (fp32: lower_precision
                 * lowers no conversion from an integer) makes the compare
                 * fp32, an fp16 operand widened (`f2f32`): dEQP's
                 * `isOk(float a, int b)`, `float(b) <= atemp` of the
                 * mediump `atemp = a + 0.5` (deqp_intval_reslib_int_vs:
                 * `F16_TO_F32 r0, r0^.h0`, `FCMP_OR.f32.ge.m1`). Another
                 * operand (a constant not read through a local, which an
                 * algebraic rule may fold into the integer's compare; a
                 * varying's lane) has no reference */
                if f.int_float(x) || f.int_float(y) {
                    let local = |k: usize| matches!(m.def(s[k].val), Some(ir::Op::LoadLocal { index: None, .. }));
                    let varying =
                        |k: usize| matches!(m.def(s[k].val), Some(ir::Op::LoadInput { slot: IoSlot::Varying(_), .. }));
                    let mut xy = [x, y];
                    for (k, v) in xy.iter_mut().enumerate() {
                        *v = match *v {
                            v if f.int_float(v) => v,
                            v if f.is_f16(v) && local(k) => f.widen_local(v)?,
                            /* a constant the link made of a vertex
                             * shader's constant varying, `atemp = a +
                             * 0.5` folded: the fp32 word in the FAU
                             * (deqp_intval3_reslib_const_int_vs:
                             * `FCMP_OR.f32.ge.m1 r1, r1^, u2.w1, 0x0`) */
                            v @ Val::Const(_) if local(k) => v,
                            /* a computed fp16 operand read straight from
                             * its operation, not through a local: the
                             * same `f2f32` right after the operation, the
                             * edge of lower_precision's lowered tree
                             * (conditionals.fragment.24's `float(l) <= j
                             * + 0.001`, deqp_cmpwiden_sel: `FADD.v2f16
                             * r0, r0^.h00, u2.w1`, `F16_TO_F32 r0,
                             * r0^.h0`, then `S32_TO_F32 r1, u2.w0` and
                             * `FCMP_OR.f32.ge.m1`). A varying's lane
                             * narrowed alone (`f2f16`) stays refused */
                            v if f.is_f16(v) && !matches!(f.alu_of(v), Some((Alu::F2f16, _))) => f.widen_local(v)?,
                            /* a varying's lane read as it is loaded, and a
                             * varying's lane the link made a constant: the
                             * compare of the fp32 load (lower_precision
                             * lowers no compare one of whose operands is
                             * an integer's float, so no `f2fmp` stands
                             * between): deqp_c1_fcmpdead_rawcmp's `c ==
                             * float(a)`, `FCMP_OR.f32.eq`; the link's
                             * constant is the fp32 word in the FAU
                             * (deqp_c1_fcmpdead_linkcmp) */
                            v if f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS) => v,
                            v @ Val::Const(_) if varying(k) => v,
                            _ => return Err(MaliError::IntValue),
                        };
                    }
                    let [x, y] = xy;
                    let u = Val::Undef;
                    *o = match a {
                        AluOp::Flt => f.op32(Alu::Fcmp(Cmpf::Lt), [x, y, u], at)?,
                        AluOp::Fle => f.op32(Alu::Fcmp(Cmpf::Ge), [y, x, u], at)?,
                        _ => f.op32(Alu::Fcmp(Cmpf::Eq), [x, y, u], at)?,
                    };
                    continue;
                }
                *o = match a {
                    AluOp::Flt => f.node(Alu::Fcmp(Cmpf::Lt), [x, y, Val::Undef], at)?,
                    AluOp::Fle => f.node(Alu::Fcmp(Cmpf::Ge), [y, x, Val::Undef], at)?,
                    _ => f.node(Alu::Fcmp(Cmpf::Eq), [x, y, Val::Undef], at)?,
                };
            }
        }
        ir::Op::Alu(a @ (AluOp::Fneg | AluOp::Fabs), s) => {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let x = f.fp16_operand(lane(vals, s[0], i));
                *o = if a == AluOp::Fneg { f.neg(x, at)? } else { f.abs(x, at)? };
            }
        }
        /* `ceil` of a computed lane: `fceil` (cflow_71_deadloop's `%4 =
         * fceil %3.x`, `FROUND.v2f16.rtp r1, r0.h00`); `floor` and `ceil`
         * of a varying's lane: the lane narrowed, then `FROUND.v2f16.rtn`
         * / `.rtp` (deqp_arith_op_common_{floor,ceil}_fs_mediump:
         * `FADD.f32.discard r0.h0, r2^, 0x0.neg`, `FROUND.v2f16.rtn r0,
         * r0^.h00`); of a constant the front end folds, of anything else
         * (a uniform's lane; `floor` of a computed lane, `fract`'s arm
         * aside) no reference. A highp operation on a varying's lane is
         * Mesa's fp32 one (op_common_floor_fs_highp's `FROUND.f32.rtn`,
         * then the narrowing): no form here yet */
        ir::Op::Alu(a @ (AluOp::Fceil | AluOp::Ffloor), s) => {
            let op = if a == AluOp::Fceil { Alu::Fceil } else { Alu::Ffloor };
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let x = f.fp16_operand(lane(vals, s[0], i));
                /* `floor` of a quotient, `mod`'s `x - y * floor(x / y)`
                 * (arith step 1a; deqp_arith_op_common_mod_fs_mediump:
                 * `FRCP.f16`, `FMA.v2f16`, `FROUND.v2f16.rtn`, then
                 * `FMA.v2f16 r0, r1^.neg.h00, r2^.h00, r0^.h00`) */
                let quotient = matches!(f.alu_of(x), Some((Alu::Fmul, [p, q, _]))
                    if [p, q].iter().any(|&v| matches!(f.alu_of(v), Some((Alu::Frcp, _)))));
                let computed = f.alu_of(x).is_some() && (a == AluOp::Fceil || quotient);
                /* the class is read where it decides: for a varying's
                 * lane that is no computed operand (a class the front
                 * end does not know is refused there, nir.rs `class_of`) */
                let varying = !computed
                    && f.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
                    && super::super::nir::class_of(m, ir::ValueId(id.0))? != ir::Prec::High;
                /* `floor` of a product by a constant, a sum or a fused
                 * product ([`mod_floor::floor_operand`], terrain fs 1637) */
                let computed = computed || a == AluOp::Ffloor && mod_floor::floor_operand(f, x);
                if !computed && !varying {
                    return Err(MaliError::Arithmetic);
                }
                *o = f.node(op, [x, Val::Undef, Val::Undef], at)?;
            }
        }
        /* `dFdx` / `dFdy` of a varying's lane or of the narrowed
         * gl_FragCoord's x or y (case 138 deriv, fsarith_138_deriv.
         * expect.json; docs/notes/mali-derivatives.md 1): one 16-bit
         * node a lane. `dFdy`'s operand is scaled by the y-flip `T.x`
         * first (`nir_lower_wpos_ytransform`'s `lower_fddy` multiplies
         * the source, `fmul(a, f2f16(T.x))`, the state uniform's lane
         * narrowed once for every `dFdy`: `FADD.f32 r2.h0, u2.w0,
         * 0x0.neg`, then `FMA.v2f16 r1, r1^.h00, r2.h00, 0x0.neg`). The
         * front end gives a scalar call a 4-wide node whose lanes all
         * read the operand ([`Fs::node`] makes them one); a vector
         * derivative (lanes that differ: Mesa's `CLPER` of the pair
         * word) and a constant operand (no fold) have no reference. A
         * highp varying's lane makes the shader mixed
         * ([`Fs::fp16_operand`]); the highp gl_FragCoord's island of an
         * ES 3.00 shader ([`Fs::fc32`]) meets the island's arm first
         * ([`Fs::alu32`]); the operand's form is the pair graph's
         * ([`deriv_operand`]) */
        ir::Op::Alu(a @ (AluOp::Fddx | AluOp::Fddy), s) => {
            let w = width_of(m, ir::ValueId(id.0));
            let first = lane(vals, s[0], 0);
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let mut x = f.fp16_operand(lane(vals, s[0], i));
                match x {
                    Val::Undef => return Err(MaliError::ColourForm),
                    Val::Const(_) => return Err(MaliError::Arithmetic),
                    _ if x != first => return Err(MaliError::Arithmetic),
                    _ => {}
                }
                let u = Val::Undef;
                if a == AluOp::Fddy {
                    let before = f.nir.n;
                    let t = f.nir.load(Kind::Uniform { dword: FB_WPOS_Y_TRANSFORM, comps: 2 })?;
                    if f.nir.n > before {
                        f.origin[t as usize] = at as u16;
                    }
                    let t16 = f.node(Alu::F2f16, [Val::Lane(t, 0), u, u], at)?;
                    x = f.op(AluOp::Fmul, x, t16, at, Rule::None, None)?;
                }
                *o = f.node(if a == AluOp::Fddx { Alu::Fddx } else { Alu::Fddy }, [x, u, u], at)?;
            }
        }
        /* the front end's `mix(a, b, t)` is `ffma(t, fadd(b, fneg(a)),
         * a)`, the `ffma` nir_lower_flrp makes too: case 197's vtl_fs,
         * `FADD.v2f16 r2, r2^, r0.neg` then `FMA.v2f16 r0, u2.w0.h00,
         * r2^, r0^` (tools/mali/testdata/vtl_fs.expect.json) */
        ir::Op::Alu(AluOp::Ffma, s) => {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let x = [0, 1, 2].map(|k| f.fp16_operand(lane(vals, s[k], i)));
                if x.contains(&Val::Undef) {
                    /* a vec3's undefined fourth lane ([`Fs::op`]'s arm) */
                    if i > 0 {
                        break;
                    }
                    return Err(MaliError::ColourForm);
                }
                /* a product of two constant matrices (the front end's
                 * `fmul(m1, v.y)`, `ffma(m0, v.x, ..)`, `ffma(m2, v.z,
                 * ..)` of constant columns and scales): Mesa's NIR has
                 * the 16-bit `fmul`s and `fadd`s of lower_mat_op_to_vec,
                 * and `nir_opt_constant_folding` folds each one, its
                 * result rounded to fp16, long before the late fusion
                 * ([`fold_const16`], as the sum and product of constants
                 * above; deqp_fclres_mat3_mul_const_mp's `in0 * in1` and
                 * the column sum, the FAU words 0x3bad3d71 and
                 * 0x3c003a67, where the fp32 product rounded once would
                 * be 0x3bae and 0x3a66) */
                if let [Val::Const(p), Val::Const(q), Val::Const(r)] = x {
                    let pq = fold_const16(AluOp::Fmul, p, q)?;
                    *o = Val::Const(fold_const16(AluOp::Fadd, pq, r)?);
                    continue;
                }
                if x[1] == Val::Const(F32_ONE) {
                    if let Some(r) = f.reassoc_last(x[0], x[2], at)? {
                        *o = r;
                        continue;
                    }
                }
                /* the front end's `mod(x, y)` is `ffma(y, fneg(floor(x
                 * / y)), x)`; NIR's `fsub(x, fmul(y, floor))` negates
                 * the product's first operand, `y` (`fneg(fmul(a, b))`
                 * is `fmul(fneg(a), b)`, nir_opt_algebraic.py):
                 * deqp_arith_op_common_mod_fs_mediump's `FMA.v2f16 r0,
                 * r1^.neg.h00, r2^.h00, r0^.h00` */
                if let Some((Alu::Fneg, [fl, ..])) = f.alu_of(x[1]) {
                    if matches!(f.alu_of(fl), Some((Alu::Ffloor, _))) && !matches!(x[0], Val::Const(_)) {
                        let ny = f.neg(x[0], at)?;
                        *o = f.node(Alu::Ffma, [ny, fl, x[2]], at)?;
                        continue;
                    }
                }
                /* `mod` by a constant: the same negation folded into the
                 * constant, `ffma(-K, floor, x)` (gm2_terrarith_2's `ffma
                 * -37.0.xx, %12, %7`: `FMA.v2f16 r0, u3.w0, r2^, r0^`, `-K`
                 * the pushed pair 0xd0a0d0a0; docs/notes/mali-fs-arith.md
                 * 5.3 rule 2) */
                if let (Val::Const(k), Some((Alu::Fneg, [fl, ..]))) = (x[0], f.alu_of(x[1])) {
                    if mod_floor::quotient_floor(f, fl, x[2]) {
                        *o = f.node(Alu::Ffma, [Val::Const(k ^ 0x8000_0000), fl, x[2]], at)?;
                        continue;
                    }
                }
                /* `refract`'s `ffma(fneg(t), N, eta * I)` (builtin_call.rs)
                 * is Mesa's `eta * I - t * N` (builtin_functions.cpp
                 * `_refract`), `fadd(fmul(eta, I), fneg(fmul(t, N)))`, whose
                 * late fusion takes the first product (nir_opt_algebraic.py
                 * :3817): gm2_nbshrf_6's `FMA.v2f16 r2, r4.h00, r2^, 0x0.neg`
                 * of `t * N`, then `FMA.v2f16 r0, u2.w1, r0^, r2^.neg`. The
                 * product is its own vector operation before the sum in
                 * Mesa's program (both products, then both sums): it
                 * stands where `fneg(t)` does */
                if refract_ffma(m, &s) {
                    if let (Some((Alu::Fneg, [t, ..])), Some((Alu::Fmul, _))) = (f.alu_of(x[0]), f.alu_of(x[2])) {
                        let before = s[0].val.0 as usize;
                        let p = f.node(Alu::Fmul, [t, x[1], Val::Undef], before)?;
                        let np = f.neg(p, before)?;
                        *o = f.node(Alu::Fadd, [x[2], np, Val::Undef], at)?;
                        continue;
                    }
                    /* of a negated `I` (`refract(normalize(-v), ..)`, the
                     * walk's `fneg(fmul(eta, i))`): Mesa's product is
                     * `fmul(fneg(i), eta)`, the negation a source modifier
                     * (gm2_refrtex_2's `FMA.v2f16 r1, r3^.neg, u2.w1,
                     * r1^.neg`) */
                    if let (Some((Alu::Fneg, [t, ..])), Some((Alu::Fneg, [prod, ..]))) =
                        (f.alu_of(x[0]), f.alu_of(x[2]))
                    {
                        if let Some((Alu::Fmul, [Val::Const(eta), i, _])) = f.alu_of(prod) {
                            let before = s[0].val.0 as usize;
                            let p = f.node(Alu::Fmul, [t, x[1], Val::Undef], before)?;
                            let np = f.neg(p, before)?;
                            let ni = f.neg(i, at)?;
                            let q = f.node(Alu::Fmul, [ni, Val::Const(eta), Val::Undef], at)?;
                            *o = f.node(Alu::Fadd, [q, np, Val::Undef], at)?;
                            continue;
                        }
                    }
                }
                *o = f.node(Alu::Ffma, x, at)?;
            }
        }
        /* `1.0 / c` of a constant: NIR's 16-bit fold of `frcp` on the
         * constant rounded to fp16, the result rounded to nearest even
         * ([`fold_rcp16`]; gm2_fsmisc_4's `smoothstep(0.25, 0.75, x)`,
         * whose `(x - e0) / (e1 - e0)` is `(x - 0.25) * 2.0` in Mesa's
         * program, and gm2_nbshrf_7's `1.0 / 1.2`, the FAU word
         * 0x3aaa3aaa) */
        ir::Op::Alu(AluOp::Frcp, s) => {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                /* `a / sqrt(b)`: `lower_fsqrt`'s `frcp(frsq(b))` under
                 * the quotient's `frcp` is `frsq(b)` (nir_opt_algebraic.py
                 * `frcp(frcp(a))`; gm2_nonfin_4's `length(LightPos) /
                 * length(v)`, `FRSQ.f16 r0, r0^.h00` then `FMA.v2f16 r0,
                 * u2.w1, r0^.h00, 0x0.neg`) */
                if let Some((Alu::Frcp, [r, ..])) = f.alu_of(lane(vals, s[0], i)) {
                    if matches!(f.alu_of(r), Some((Alu::Frsq, _))) {
                        *o = r;
                        continue;
                    }
                }
                let Val::Const(c) = lane(vals, s[0], i) else {
                    /* `1.0 / x` of a mediump lane: one 16-bit `frcp`
                     * (arith step 1a; deqp_arith_op_binary_div_fs_mediump:
                     * `FRCP.f16 r1, r1^.h00` of the narrowed varying,
                     * then the quotient's `FMA.v2f16 r0, r0^.h00,
                     * r1^.h00, 0x0.neg`) */
                    let x = f.fp16_operand(lane(vals, s[0], i));
                    if x == Val::Undef {
                        return Err(MaliError::ColourForm);
                    }
                    /* of a varying's or a uniform's lane (matrix_div_fs_
                     * mediump: `FRCP.f16.discard r0, u2.w0.h00`). Of a
                     * computed lane there is `smoothstep`'s `1.0 / (e1 -
                     * e0)`, whose operands Mesa loads in another order
                     * (`x - e0` first, op_common_smoothstep_fs_mediump):
                     * not lowered */
                    /* and `tan`'s `1.0 / cos(x)` of a varying's lane
                     * (deqp_arith_op_angle_tan_fs_mediump: `FRCP.f16 r0,
                     * r0^.h00` of the narrowed cosine) */
                    let tan = matches!(f.alu_of(x), Some((Alu::Fcos, _))) && raw_transc(f, x);
                    /* and of a product of two mediump lanes (arithres
                     * AR3; deqp_arithres_fsrcp_prod's `1.0 / (in0.x *
                     * in0.y)`: `FMA.v2f16 r0, r0^.h00, r0^.h11, 0x0.neg`,
                     * then `FRCP.f16 r0, r0^.h00`) */
                    let product = f.is_f16(x)
                        && matches!(f.alu_of(x), Some((Alu::Fmul, [p, q, _]))
                            if !matches!(p, Val::Const(_)) && !matches!(q, Val::Const(_)));
                    if f.input_lane(x).is_none()
                        && f.uniform_dword(x).is_none()
                        && !smoothstep_den(m, s[0].val)
                        && !tan
                        && !product
                    {
                        return Err(MaliError::Arithmetic);
                    }
                    *o = f.node(Alu::Frcp, [x, Val::Undef, Val::Undef], at)?;
                    continue;
                };
                /* a built-in's constant argument: folded in `float`,
                 * rounded once (gm2_refrtex_3's `refract(.., 1.0 / k)`) */
                if super::coord_chain::call_arg_rcp(m, ir::ValueId(id.0)) {
                    *o = Val::Const(round16((1.0 / f32::from_bits(c)).to_bits())?);
                    continue;
                }
                *o = Val::Const(fold_rcp16(c)?);
            }
        }
        /* `max` and `min` of a mediump lane and a constant (`clamp(x, lo,
         * hi)` is the front end's `fmin(fmax(x, lo), hi)`; gm2_fsmisc_3:
         * `FMAX.v2f16 r0, r0^, 0x34000000.h11`, then `FMIN.v2f16 r0,
         * r0^, u2.w0`): one 16-bit node a lane. `fmin(fmax(a, 0.0),
         * 1.0)` is `fsat(a)` (nir_opt_algebraic.py:1088), folded into its
         * producer (gm2_fsmisc_4's `FADD.v2f16.clamp_0_1`). Two computed
         * operands, or two constants (no fold here), have no reference */
        ir::Op::Alu(a @ (AluOp::Fmax | AluOp::Fmin), s) => {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let (x, y) = (f.fp16_operand(lane(vals, s[0], i)), f.fp16_operand(lane(vals, s[1], i)));
                if x == Val::Undef || y == Val::Undef {
                    return Err(MaliError::ColourForm);
                }
                /* both commute: the constant second (`max(0.0, dot(..))`,
                 * gm2_fsarith_3) */
                let (x, y) = if matches!(x, Val::Const(_)) { (y, x) } else { (x, y) };
                let u = Val::Undef;
                /* of two computed lanes (gm2_fsmisc_6's `min(x * w, min(y
                 * * w, z * w))`: `FMIN.v2f16 r1, r0.h11, r1^.h00`), or of
                 * varyings' lanes, each narrowed (deqp_arith_op_common
                 * _clamp_fs_mediump's `clamp(in0, in1, in2)`: `FADD.f32
                 * r1.h0, r2^, 0x0.neg` a lane, `FMAX.v2f16 r0, r0^.h00,
                 * r1^.h00`, then `FMIN.v2f16`); a highp one is Mesa's fp32
                 * operation (op_common_clamp_fs_highp's `FMAX.f32`), no
                 * form here yet */
                let varying = |f: &Fs<'_>, v: Val| {
                    !f.is_f16(v) && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
                };
                let (vx, vy) = (varying(f, x), varying(f, y));
                let pair = (f.is_f16(x) || vx) && (f.is_f16(y) || vy);
                /* the class is read where it decides: for a pair with a
                 * varying's lane (a class the front end does not know
                 * is refused there, nir.rs `class_of`; the `max` under a
                 * `pow` of gm2_fsarith_1 has none and reads no varying) */
                if pair && (!(vx || vy) || super::super::nir::class_of(m, ir::ValueId(id.0))? != ir::Prec::High) {
                    *o = f.node(if a == AluOp::Fmax { Alu::Fmax } else { Alu::Fmin }, [x, y, u], at)?;
                    continue;
                }
                let Val::Const(k) = y else { return Err(MaliError::Arithmetic) };
                if matches!(x, Val::Const(_)) {
                    return Err(MaliError::Arithmetic);
                }
                *o = match (a, f.alu_of(x)) {
                    /* `fmax(a, 0.0)` is `fclamp_pos(a)` (bifrost_nir_algebraic.py:34),
                     * folded into its producer (gm2_fsarith_1's `max(dot(N, L),
                     * 0.0)`, `FMA.v2f16.clamp_0_inf`) */
                    /* of a value at most 1.0 Mesa's range analysis makes
                     * it `fsat(a)` (nir_opt_algebraic.py's `fmax(a, 0.0)`
                     * under `fp_is_le_1`), fused into the `fadd`
                     * (gm2_terrarith_6's `max(0.5 - dot(v, v), 0.0)`:
                     * `FADD.v2f16.clamp_0_1`; docs/notes/mali-fs-arith.md
                     * 5.3 rule 4) */
                    (AluOp::Fmax, _) if k == 0 && at_most_one(f, x) => {
                        f.node(Alu::Fclamp(clamp::ZERO_ONE), [x, u, u], at)?
                    }
                    (AluOp::Fmax, _) if k == 0 => f.node(Alu::Fclamp(clamp::ZERO_INF), [x, u, u], at)?,
                    (AluOp::Fmin, Some((Alu::Fclamp(clamp::ZERO_INF), [b, ..]))) if k == F32_ONE => {
                        f.node(Alu::Fclamp(clamp::ZERO_ONE), [b, u, u], at)?
                    }
                    (AluOp::Fmax, _) => f.node(Alu::Fmax, [x, y, u], at)?,
                    _ => f.node(Alu::Fmin, [x, y, u], at)?,
                };
            }
        }
        /* `any` and `all` of a bvec: `nir_lower_alu_width`'s reduction
         * from the last lane (`ior(ior(ior(w, z), y), x)`), of bool
         * uniforms' words as 32-bit `ior` / `iand` and of mediump
         * compares' masks as 16-bit ones (intbool_76_boolany:
         * `LSHIFT_OR.i32 r2, u2.w1, r1.b00, u2.w0` of `u_bv.z` and
         * `.y`, `LSHIFT_OR.v2i16 r3, r2.h11, 0x0.b00, r2` of `gt.w` and
         * `.z`). The front end repeats the last lane read into the
         * spare ones (builtin_call.rs) */
        _ => return Ok(None),
    }
    Ok(Some(out))
}

/// A float compare of `w` lanes of a mediump shader in which some lane sets
/// an integer's float against a varying's lane (`c == float(a)` of a
/// `uniform mediump int a`, dEQP-GLES2 fragment_ops.interaction.basic_shader.91's
/// `vec4(c, o, c, n) == vec4(m, l, a, k)`).
///
/// lower_precision lowers a whole GLSL expression or none of it, and an
/// integer's conversion is not lowered (lower_precision.cpp), so such a
/// compare stays fp32 in every lane: each varying's lane read at fp32 (its
/// `f2fmp` gone at the link), a constant its fp32 word
/// (`tools/mali/testdata/deqp_intvalue2_*`, tests/mali_intvalue2.rs).
pub(super) fn int_float_varying(f: &Fs<'_>, vals: &[[Val; 4]], s: [ir::Src; 3], w: usize) -> bool {
    (0..w.min(4)).any(|i| {
        let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
        (f.int_float(x) && f.varying_lane(y)) || (f.int_float(y) && f.varying_lane(x))
    })
}

/// One lane of an [`int_float_varying`] compare: `FCMP_OR.f32` of the
/// lane's fp32 operands (deqp_intvalue2_ivb5's `c == float(a)`:
/// `S32_TO_F32 r0, u2.w0`, `FCMP_OR.f32.eq.m1 r0, r1^, r0^, 0x0`), the
/// `iand` of a `ball` fusing two into `FCMP_AND.f32` (deqp_intvalue2_ivb7's
/// `vec2(c, b) == vec2(float(a), 0.5)`). A lane of other operands (an fp16
/// value, a constant against the integer's float, which an algebraic rule
/// may fold into an integer compare) has no reference: refused.
pub(super) fn int_float_varying_lane(f: &mut Fs<'_>, a: AluOp, x: Val, y: Val, at: usize) -> Result<Val, MaliError> {
    let int = f.int_float(x) || f.int_float(y);
    let ok = |v: Val| f.varying_lane(v) || f.int_float(v) || (!int && matches!(v, Val::Const(_)));
    if !ok(x) || !ok(y) {
        return Err(MaliError::IntValue);
    }
    let u = Val::Undef;
    match a {
        AluOp::Flt => f.op32(Alu::Fcmp(Cmpf::Lt), [x, y, u], at),
        AluOp::Fle => f.op32(Alu::Fcmp(Cmpf::Ge), [y, x, u], at),
        _ => f.op32(Alu::Fcmp(Cmpf::Eq), [x, y, u], at),
    }
}

/// Lane `v` is at most 1.0 by the case of Mesa's range analysis
/// (nir_range_analysis.c) rule 4 of docs/notes/mali-fs-arith.md 5.3 takes:
/// `K - s` with `K` a constant in [0, 1] and `s` [`non_negative`].
fn at_most_one(f: &Fs<'_>, v: Val) -> bool {
    let unit = |c: Val| matches!(c, Val::Const(k) if (0.0..=1.0).contains(&f32::from_bits(k)));
    let minus = |n: Val| matches!(f.alu_of(n), Some((Alu::Fneg, [s, ..])) if non_negative(f, s, 4));
    matches!(f.alu_of(v), Some((Alu::Fadd, [p, q, _])) if unit(p) && minus(q) || unit(q) && minus(p))
}

/// Lane `v` is a sum of squares, `dot(v, v)` (`a * a`, `ffma(a, a, s)`
/// or `s + t` of such), so not negative; `depth` bounds the walk down a
/// sum's chain past a `dot`'s four lanes.
pub(super) fn non_negative(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    match f.alu_of(v) {
        Some((Alu::Fmul, [a, b, _])) => a == b,
        Some((Alu::Ffma, [a, b, c])) => a == b && depth > 0 && non_negative(f, c, depth - 1),
        Some((Alu::Fadd, [a, b, _])) => depth > 0 && non_negative(f, a, depth - 1) && non_negative(f, b, depth - 1),
        _ => false,
    }
}
