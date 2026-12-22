// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fmul and fadd arms of [`walk_instr`].

use super::*;

/// The arms of [`walk_instr`] for fmul and fadd, in their order: `None`
/// when none takes the instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_arith(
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
        ir::Op::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s) => {
            /* the lanes the operands have: the front end's 4-wide
             * operation on a vec3 (`normalize(light)` of a `vec3`
             * uniform, gm2_fsarith_1) leaves the fourth undefined */
            let w = width_of(m, ir::ValueId(id.0));
            let defined =
                (0..w).take_while(|&i| lane(vals, s[0], i) != Val::Undef && lane(vals, s[1], i) != Val::Undef);
            let w = match defined.count() {
                0 => w,
                n => n,
            };
            /* the rules run on 16-bit lane pairs: a rule holds for a
             * pair when both its lanes' constants make it */
            let ident: &[u32] = if a == AluOp::Fmul { &[F32_ONE] } else { &[0, F32_NEG_ZERO] };
            if let Some(out) = super::int_high::int_high(f, m, a, &s, vals, at, w, prec)? {
                return Ok(Some(out));
            }
            /* an identity constant on every lane of the operation:
             * nir_opt_algebraic folds it at the link already (`fmul(a,
             * 1.0)`, `fadd(a, 0.0)`, nir_opt_algebraic.py:292, :236-237,
             * in gl_nir_opts, gl_nir_linker.c:102; a constant source
             * matches when every lane it reads is the constant, the
             * sign of zero checked per lane, nir_search.c:260-286 and
             * :282-285, so `+ vec2(0.0, -0.0)` is no identity there):
             * f07's `a.x * 1.0` is the colour's own lane, converted at
             * the store */
            let whole = (0..2).any(|k| ident.iter().any(|&b| (0..w).all(|i| f.is_const(lane(vals, s[k], i), &[b]))));
            /* zeros of both signs on every lane (`+ vec2(0.0, -0.0)`):
             * no fold at the link by the source, and no measured shape
             * tells the tree's conversions from the colour's (n20's
             * order is both): refused */
            let mixed = (0..2).any(|k| (0..w).all(|i| f.is_const(lane(vals, s[k], i), ident)));
            if a == AluOp::Fadd && mixed && !whole {
                return Err(MaliError::FsVaryingLoad);
            }
            /* a pair of constant lanes of a vector constructor with a
             * computed lane, whose constants straddle a pair of the
             * constructor's one constant, is split into its lanes, each
             * lane's own rule holding. The mechanism is read from Mesa's
             * source, not traced pass by pass: GLSL packs a
             * constructor's constants into one `ir_constant` in lane
             * order (ast_function.cpp `emit_inline_vector_constructor`),
             * so `vec4(0.5, c, 0.0, -1.0)` is `vec4(k.x, c, k.y, k.z)`;
             * `nir_opt_copy_prop` makes the pair's source `k.yz`, a
             * swizzle across two 16-bit pairs, and `nir_lower_alu_width`
             * splits the operation into lanes
             * (`alu_is_swizzled_in_bounds`). Measured:
             * deqp_colourpair_rnd_fs_zk_tree's `0 * a.z` is 0.0
             * and `-1.0 * a.w` an fneg (`FADD.v2f16 r1, r2^.neg.h00`,
             * then `MKVEC.v2i16 r1, 0x0.h0, r1^.h0`), _ck_madd's `0.0 +
             * b.z * -1.0` the product's lane (`MKVEC.v2i16 r1, r2^.h0,
             * r1^.h0`). An operand of constants only is one `ir_constant`
             * whose pairs are in bounds (_ck_madd's `vec4(a, 1, -1, -2)`
             * keeps `FMA.v2f16 .., 0x3C003400`) */
            /* Two lanes no rule folds are the same operation again, and
             * `nir_opt_vectorize` makes them one of two lanes as it
             * does any pair (deqp_newtext_link_bexpr85's `c + vec4(e,
             * 1.5, f, -5.5)` of a constant `f`: `FADD_IMM.v2f16 r1,
             * r2^, #0xC5804200` on `c.zw`, no sum a lane) */
            let folds = |i: usize| {
                (0..2).any(|k| {
                    let v = lane(vals, s[k], i);
                    f.is_const(v, ident) || (a == AluOp::Fmul && f.is_const(v, &[0, F32_NEG_ZERO, F32_MINUS_ONE]))
                })
            };
            let straddles = |pair: usize| {
                (0..2).any(|k| {
                    let c = |i: usize| matches!(lane(vals, s[k], i), Val::Const(_));
                    pair + 1 < w
                        && c(pair)
                        && c(pair + 1)
                        && (0..w).any(|i| !c(i))
                        && (0..pair).filter(|&i| c(i)).count() % 2 == 1
                        && (folds(pair) || folds(pair + 1))
                })
            };
            /* The same split where a lane of the pair is an operation
             * on two constants: once the pair is two lanes that lane is
             * folded (`nir_opt_constant_folding`) and the other is an
             * operation of one lane, which `nir_opt_vectorize` pairs
             * with nothing. Traced pass by pass on the shim
             * (deqp_fsunires_rsg_tex65's `vec4(a, q, 7, 8.0) + vec4(-2.5,
             * -1.0, -6.75, j)` of a `const int q`: `fadd %0.yz, %7.zw` of
             * the constructor's `(2.0, 7.0, 8.0)` after
             * `nir_opt_copy_prop`, two lanes after `nir_lower_alu_width`,
             * then `FADD.v2f16 r1, 0x48000000.h11, u2.w1.h00` and
             * `MKVEC.v2i16 r1, u3.w1.h0, r1^.h0` of the folded 0.25).
             * What GLSL packs is the constructor's constant
             * expressions, a `const` variable among them; a variable
             * that is not `const` is a value of its own, constant only
             * after NIR's folds, and a pair with one is in bounds
             * (deqp_kfold_c_expr58_fs's `vec4(o, n, m, l)` of a
             * `float m`: `fmul %6 (0.875, -0.875), %9` stays two lanes).
             * The IR tells the two apart for a float ([`glsl_constant`])
             * and not for an int: there the pair keeps the form it had,
             * and one that reads a uniform's half, which no reference
             * drew before this split was known, stays refused */
            let folded =
                |i: usize| matches!((lane(vals, s[0], i), lane(vals, s[1], i)), (Val::Const(_), Val::Const(_)));
            let mut uncertain = [false; 2];
            let mut cut = [false; 2];
            /* a uniform's half beside a constant in the pair */
            let half_k = |pair: usize| {
                (0..2).any(|k| {
                    let (x, y) = (lane(vals, s[k], pair), lane(vals, s[k], pair + 1));
                    (f.uniform_dword(x).is_some() && matches!(y, Val::Const(_)))
                        || (f.uniform_dword(y).is_some() && matches!(x, Val::Const(_)))
                })
            };
            for ((pair, cut), uncertain) in (0..w).step_by(2).zip(cut.iter_mut()).zip(uncertain.iter_mut()) {
                /* (a pair one of NIR's rules folds on both lanes is
                 * the same value split or not: deqp_kfold_c_cmp29_fs's
                 * `vec4(-1, g, 0, -0.25) * vec4(f, c, e, d)` of two
                 * `false`s) */
                if pair + 1 >= w
                    || straddles(pair)
                    || !(folded(pair) ^ folded(pair + 1))
                    || (folds(pair) && folds(pair + 1))
                {
                    continue;
                }
                for src in &s[..2] {
                    let c = |i: usize| matches!(lane(vals, *src, i), Val::Const(_));
                    if !(c(pair) && c(pair + 1) && (0..w).any(|i| !c(i))) {
                        continue;
                    }
                    /* the operand the constructor's value itself, lane
                     * for lane: a swizzle of it reads the packed
                     * constant otherwise */
                    let whole = (0..w).all(|i| src.swizzle[i] as usize == i);
                    let origin = |i: usize| glsl_constant(m, src.val, i, id.0 as usize, 0).filter(|_| whole);
                    let mut packed = Some(0usize);
                    for i in 0..pair + 2 {
                        packed = match (packed, c(i).then(|| origin(i))) {
                            (Some(n), Some(Some(k))) => Some(n + usize::from(k && i < pair)),
                            (Some(n), None) => Some(n),
                            _ => None,
                        };
                    }
                    let both = (origin(pair), origin(pair + 1));
                    match (packed, both) {
                        (_, (Some(false), _) | (_, Some(false))) => {}
                        (Some(n), (Some(true), Some(true))) => *cut |= n % 2 == 1,
                        _ => *uncertain = half_k(pair),
                    }
                }
            }
            if uncertain.iter().zip(&cut).any(|(&u, &c)| u && !c) {
                return Err(MaliError::FsUniform);
            }
            /* the first and the later column sums of a mat4 over a float
             * on x and y, two lanes no `vec2` makes one (cf9b_divcols.rs) */
            let mut first_sum = false;
            if a == AluOp::Fadd && w >= 2 {
                let op = |k: usize| [0, 1].map(|i| lane(vals, s[k], i));
                first_sum = cf9b_divcols::split_first(f, op(0), op(1));
                cut[0] |= first_sum || cf9b_divcols::split_pair(f, op(0), op(1));
            }
            let straddles = |pair: usize| straddles(pair) || cut[pair / 2];
            /* a product pair cut across a constructor's packed constant
             * that no rule folds: no fusion into its sum (unfused.rs) */
            let crossed = if a == AluOp::Fmul { crossed_pairs(m, vals, &s, w, at) } else { [false; 2] };
            let mut groups = [(0usize, 0usize, false); 4];
            let mut ng = 0;
            for pair in (0..w).step_by(2) {
                if straddles(pair) {
                    groups[ng] = (pair, pair + 1, true);
                    groups[ng + 1] = (pair + 1, pair + 2, true);
                    ng += 2;
                } else {
                    groups[ng] = (pair, w.min(pair + 2), false);
                    ng += 1;
                }
            }
            for &(g0, g1, split) in &groups[..ng] {
                let lanes = g0..g1;
                let all = |k: usize, bits: &[u32]| lanes.clone().all(|i| f.is_const(lane(vals, s[k], i), bits));
                /* a rule's constant is one constant on every lane of the
                 * pair, the sign of a zero checked (nir_search.c): `+
                 * vec2(0.0, -0.0)` is no identity of `fadd` and `*
                 * vec2(0.0, -0.0)` no zero of `fmul`, Mesa keeps the
                 * operation (fold-audit-fs items 2 and 3: foldfs_zero_mul's
                 * and _add's `FMA.v2f16` by the FAU word 0x80000000,
                 * [`zero_lanes`]) */
                let one = |k: usize, bits: &[u32]| bits.iter().any(|&b| all(k, &[b]));
                let rule = if one(1, ident) {
                    Rule::IdentitySecond
                } else if one(0, ident) {
                    Rule::IdentityFirst
                } else if a == AluOp::Fmul && (one(1, &[0, F32_NEG_ZERO]) || one(0, &[0, F32_NEG_ZERO])) {
                    Rule::Zero
                } else if a == AluOp::Fmul && (all(1, &[F32_MINUS_ONE]) || all(0, &[F32_MINUS_ONE])) {
                    Rule::Negate
                } else {
                    Rule::None
                };
                /* a pair whose every lane is an operation on two
                 * constants: `nir_opt_constant_folding` of the 16-bit
                 * vec2 that `nir_lower_alu_width` left (bi_vectorize_filter),
                 * each lane `f16_rtne(op(half(a), half(b)))` as the
                 * all-constant arm above. A pair with a computed lane
                 * keeps its constant lane an ALU lane
                 * (deqp_constop_op_degrees: lanes z, w the FAU word
                 * 0x38523800, lanes x, y an `FMA.v2f16`) */
                if lanes
                    .clone()
                    .all(|i| matches!((lane(vals, s[0], i), lane(vals, s[1], i)), (Val::Const(_), Val::Const(_))))
                {
                    let (mut p, mut q) = ([0; 4], [0; 4]);
                    for i in lanes.clone() {
                        let (Val::Const(x), Val::Const(y)) = (lane(vals, s[0], i), lane(vals, s[1], i)) else {
                            return Err(MaliError::Defect(Defect::IrIndex));
                        };
                        (p[i - g0], q[i - g0]) = (x, y);
                    }
                    /* the group is one instruction: [`fold_group16`]'s
                     * zero product (deqp_kfold_c_cmp29_fs's lane z) */
                    let fe = s[..2].iter().all(|x| front_end_constant(m, x.val, id.0 as usize, 0));
                    let link = [0, 1]
                        .map(|k| matches!(m.def(s[k].val), Some(ir::Op::LoadInput { slot: IoSlot::Varying(_), .. })));
                    let r = fold_group16(a, &p[..g1 - g0], &q[..g1 - g0], fe, link)?;
                    for i in lanes.clone() {
                        out[i] = Val::Const(r[i - g0]);
                    }
                    continue;
                }
                let negs = |f: &Fs<'_>, k: usize| {
                    lanes.clone().all(|i| matches!(f.alu_of(lane(vals, s[k], i)), Some((Alu::Fneg, _))))
                };
                let vec_neg = lanes.len() == 1
                    || negs(f, 0)
                    || negs(f, 1)
                    || !lanes
                        .clone()
                        .any(|i| matches!((lane(vals, s[0], i), lane(vals, s[1], i)), (Val::Const(_), Val::Const(_))));
                /* one lane of two fp32 uniform words narrowed alone:
                 * `nir_opt_vectorize` makes their two `f2f16` one of two
                 * lanes, in the order the operation reads them
                 * (deqp_unitype_vsstruct_add's `val.b + val.a`:
                 * `V2F32_TO_V2F16 r0, u2.w1, u2.w0`, then `FADD.v2f16
                 * r0, r0^.h00, r0^.h11`) */
                if w == 1 && a == AluOp::Fadd {
                    let (p, q) = (lane(vals, s[0], 0), lane(vals, s[1], 0));
                    if let (Some(up), Some(uq)) = (f.narrowed_uniform(p), f.narrowed_uniform(q)) {
                        if up != uq {
                            let n = f.node16(Alu::F2f16, [up, uq, Val::Undef], 2, at)?;
                            let Val::Lane(n, _) = n else { return Err(MaliError::Defect(Defect::IrIndex)) };
                            out[0] = f.op(a, Val::Lane(n, 0), Val::Lane(n, 1), at, rule, Some(vec_neg))?;
                            continue;
                        }
                    }
                }
                /* `fmul(#a, fmul(b, #c))` is `fmul(fmul(a, c), b)`
                 * (nir_opt_algebraic.py:2406), on the pair once both
                 * lanes of each constant source are constants (the vec4
                 * operation's own sources are not, so the rule waits
                 * for `nir_lower_alu_width`): the constants folded at
                 * fp16, first (deqp_intval3_rsg_swizzle12_fs's `vec4(o,
                 * n, m, l) * vec4(0.75, k, j, -1.0) * vec4(-2.0, -0.75,
                 * i, 0.25)`: `ffma (-6.5, 1.5), %7, (5.0, 1.5)` of `%7 =
                 * vec2 0.75, k`, traced on the shim) */
                if a == AluOp::Fmul && rule == Rule::None && lanes.len() == 2 && !split {
                    let (i0, i1) = (lanes.start, lanes.start + 1);
                    /* a lane of a 16-bit product: its node and sources */
                    let inner = |f: &Fs<'_>, v: Val| match (v, f.alu_of(v)) {
                        (Val::Lane(n, _), Some((Alu::Fmul, [p, q, _]))) if f.nir.nodes[n as usize].bits == 16 => {
                            Some((f.origin[n as usize], [p, q]))
                        }
                        _ => None,
                    };
                    let mut done = false;
                    'sides: for k in 0..2 {
                        let (Val::Const(a0), Val::Const(a1)) = (lane(vals, s[k], i0), lane(vals, s[k], i1)) else {
                            continue;
                        };
                        let (v0, v1) = (lane(vals, s[1 - k], i0), lane(vals, s[1 - k], i1));
                        let (Some((o0, p0)), Some((o1, p1))) = (inner(f, v0), inner(f, v1)) else { continue };
                        if o0 != o1 {
                            continue;
                        }
                        /* the operand is the inner product's own value
                         * (a swizzle of it, or a constructor of its lanes
                         * alone, which copy propagation makes one), not a
                         * constructor of its lanes beside others:
                         * nir_opt_algebraic.py matches the vector
                         * operation's source, and Mesa keeps both
                         * products under `color.xyz = res` with the
                         * constant `w` (regress-fsunif-deg:
                         * deqp_regdeg_degrees_mediump_vec3_fs, `FMA.v2f16`
                         * by the degrees word, `MKVEC.v2i16`, then `FMA.v2f16`
                         * by the scale) */
                        let of_inner =
                            |f: &Fs<'_>, i: usize| inner(f, lane(vals, s[1 - k], i)).is_some_and(|(o, _)| o == o0);
                        if u32::from(o0) != s[1 - k].val.0 && !(0..w).all(|i| of_inner(f, i)) {
                            continue;
                        }
                        /* the inner product's constant source, both lanes */
                        for j in 0..2 {
                            let (Val::Const(c0), Val::Const(c1)) = (p0[j], p1[j]) else { continue };
                            let (b0, b1) = (p0[1 - j], p1[1 - j]);
                            if matches!((b0, b1), (Val::Const(_), Val::Const(_))) {
                                continue;
                            }
                            /* `log`'s product by ln 2 is of the fp32
                             * expansion, narrowed after it
                             * (deqp_highpfs_hp_log_vec3: `FMA.f32 r2,
                             * r2^, 0x3F317218, 0x0.neg`): no 16-bit
                             * product for the rule to meet */
                            if [b0, b1].iter().any(|&b| f.alu_of(b).is_some_and(|(o, _)| is_transc(o))) {
                                continue;
                            }
                            let k0 = Val::Const(fold_const16(AluOp::Fmul, a0, c0)?);
                            let k1 = Val::Const(fold_const16(AluOp::Fmul, a1, c1)?);
                            out[i0] = f.op(a, k0, b0, at, rule, Some(vec_neg))?;
                            out[i1] = f.op(a, k1, b1, at, rule, Some(vec_neg))?;
                            done = true;
                            break 'sides;
                        }
                    }
                    if done {
                        continue;
                    }
                }
                /* a mat4's second column sum over a float on x and y, which
                 * Mesa vectorises before it can factor it (cf9b_divcols.rs) */
                if a == AluOp::Fadd && rule == Rule::None && lanes.len() == 2 && !split {
                    let (i0, i1) = (lanes.start, lanes.start + 1);
                    let op = |k: usize| [i0, i1].map(|i| lane(vals, s[k], i));
                    if cf9b_divcols::unfactored_pair(f, op(0), op(1)) {
                        let x = op(0).map(|v| f.fp16_operand(v));
                        let y = op(1).map(|v| f.fp16_operand(v));
                        out[i0] = f.node(Alu::Fadd, [x[0], y[0], Val::Undef], at)?;
                        out[i1] = f.node(Alu::Fadd, [x[1], y[1], Val::Undef], at)?;
                        continue;
                    }
                }
                for i in lanes.clone() {
                    let (mut x, mut y) = (
                        f.kernel_operand(m, id.0, lane(vals, s[0], i))?,
                        f.kernel_operand(m, id.0, lane(vals, s[1], i))?,
                    );
                    let mut rule = rule;
                    /* `fadd(fmul(a, 0.0), fmul(a, #c))` where the pair walk
                     * folded the zero product to 0.0 (or a sum of zero
                     * products, [`zero_product`]): at the link the vector
                     * sum is factored first (nir_opt_algebraic.py:246 on
                     * the vec4 operations, before the mediump split), so
                     * the lane is `fmul(a, 0.0 + c)`, `a` first
                     * (deqp_misc_constmat_mat4_mediump's `y` and `z`,
                     * `FMA.v2f16 r1, r0.h00, u2.w0, 0x0.neg`, `FMA.v2f16
                     * r0, r0^.h00, u2.w1, 0x0.neg`) */
                    if a == AluOp::Fadd {
                        for k in 0..2 {
                            let other = [x, y][1 - k];
                            /* `fadd(fmul(a, 1.0), fmul(a, #c))` likewise,
                             * where the walk folded the product by 1.0
                             * to `a` ([`unit_product`]): `fmul(a, 1.0 +
                             * c)` (deqp_opform_matmul_const's `in0 *
                             * v_coords` of a constant matrix, columns
                             * summed: `FMA.v2f16 r1, r0.h00, u2.w0,
                             * 0x0.neg` with the FAU word 0x399A3CCD,
                             * 1.2 and 0.7) */
                            if let Some(p) = unit_product(f, m, vals, s[k], i, 0) {
                                if f.prod_of(other) == Some(p) {
                                    let z = f.node(Alu::Fmul, [p, Val::Const(F32_ONE), Val::Undef], at)?;
                                    if k == 0 {
                                        x = z;
                                    } else {
                                        y = z;
                                    }
                                    rule = Rule::None;
                                }
                                continue;
                            }
                            if !matches!([x, y][k], Val::Const(_)) {
                                continue;
                            }
                            let Some(p) = zero_product(f, m, vals, s[k], i, 0) else { continue };
                            if f.prod_of(other) == Some(p) {
                                let z = f.node(Alu::Fmul, [p, Val::Const(0), Val::Undef], at)?;
                                if k == 0 {
                                    x = z;
                                } else {
                                    y = z;
                                }
                                rule = Rule::None;
                            }
                        }
                    }
                    /* `eta * eta * b` of a built-in's expansion (the front
                     * end folds `eta * eta` first, builtin_call.rs
                     * `refract`) is Mesa's `eta * (eta * b)`, which GLSL's
                     * `reassociate_constant` makes `b * (eta * eta)`, the
                     * value first (opt_algebraic.cpp:175-202): gm2_nbshrf_6's
                     * `FMA.v2f16 r5, r5^.neg.h00, u2.w0, 0x3C000000.h11` of
                     * `1.0 - 2.25 * (1.0 - d * d)` */
                    if a == AluOp::Fmul
                        && matches!(x, Val::Const(_))
                        && !matches!(y, Val::Const(_))
                        && const_square_step(m, s[0])
                    {
                        (x, y) = (y, x);
                    }
                    let made = f.nir.n;
                    out[i] = f.op(a, x, y, at, rule, Some(vec_neg))?;
                    /* each lane of such a first sum factored alone, its
                     * product right after its own sum (cf9b_divcols.rs) */
                    if split && first_sum && g0 < 2 {
                        cf9b_divcols::product_after_sum(f, out[i], made);
                    }
                    if !split && rule == Rule::None && crossed[g0 / 2] && f.nunfused < f.unfused.len() {
                        f.unfused[f.nunfused] = out[i];
                        f.nunfused += 1;
                    }
                    if split && f.nsplit < f.split.len() {
                        f.split[f.nsplit] = out[i];
                        f.nsplit += 1;
                    }
                    /* an identity on some lanes of the operation only:
                     * at the link the operation is still an fp16 one
                     * whose operand the tree's `f2fmp` converts
                     * ([`Fs::folded`]) */
                    if matches!(rule, Rule::IdentitySecond | Rule::IdentityFirst) && !whole {
                        f.fold(out[i]);
                    }
                }
            }
        }
        /* a mediump compare: one 16-bit lane each (`flt`, `fge` with
         * GLSL's `<=` swapped, `feq`; the mask a discard tests,
         * [`Fs::discard`]) */
        _ => return Ok(None),
    }
    Ok(Some(out))
}
