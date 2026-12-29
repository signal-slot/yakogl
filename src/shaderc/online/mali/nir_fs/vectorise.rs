// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Two lanes as one two-lane node ([`vectorise`]).

use super::*;

/// `nir_opt_vectorize` of lanes `a` and `b` (one pair's low and high
/// lane): the two trees match operation for operation, their leaves pair
/// up as [`Leaf`] names them; the late fusion where an fadd stands.
pub(super) fn vectorise(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<PairId, MaliError> {
    /* a mediump tree's constant is rounded to fp16 ([`f16_rtne`]) */
    let f16 = |bits: u32| f16_rtne(bits).ok_or(MaliError::Fp16Inexact);
    /* a pair [`vector_mates`] made stands where its first lane's component
     * does ([`lane_tree`]) */
    let pair = match (a, b) {
        (Val::Lane(m, 0), Val::Lane(n, 0)) if pr.apart[m as usize] && pr.mate[m as usize] == Some((m, n)) => {
            vector_lanes(f, a).and_then(|(l, w)| l[..w].iter().position(|&x| x == a)).map_or(pair, |i| (i / 2) as u8)
        }
        _ => pair,
    };
    let place = (f.key(a), pair);
    if let Some(v) = builtin_pair::word(f, pr, a, b, pair, ubo)? {
        return Ok(v);
    }
    if let Some(v) = exp2_pair::word(f, pr, a, b, pair, ubo)? {
        return Ok(v);
    }
    /* a matrix colour pair Mesa draws of computed halves: a vector times
     * a matrix varying, a matrix product's column sums, a constant
     * matrix's column sums (plan #494 fix-s3b-cf6m, [`cf6m_pairs`]) */
    if let Some(v) = cf6m_pairs::columns(f, pr, a, b, pair, ubo)? {
        return Ok(v);
    }
    /* a varying's lane, then an fp32 `exp2` lane ([`Leaf::Exp32`]), as a
     * colour word: each narrowed alone, the word packed after ATEST
     * (deqp_fexp2w32_exp_int_lane: `FADD.f32 r1.h0` of the lane, `FADD.f32
     * r0.h0` of the `exp`, then `MKVEC.v2i16 r1, r1^.h0, r0^.h0`) */
    let exp32 = |v: Val| matches!(f.alu_of(v), Some((Alu::Fexp2, [x, ..])) if super::instr_builtin::exp2_wide32(f, x).is_some());
    let lane = |v: Val| f.alu_of(v).is_none() && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
    if lane(a) && exp32(b) && f.colour.is_some_and(|c| (a, b) == (c[2], c[3])) {
        let x = lane_tree(f, pr, a, pair, ubo)?;
        let y = lane_tree(f, pr, b, pair, ubo)?;
        return pr.push(P::Leaf(Leaf::Pack { x, y }), place);
    }
    /* a built-in on a varying's fp32 word ([`raw_transc`]) is drawn as a
     * lane alone beside a constant (the operator suites' `color.x = res`,
     * the constant under `color * 0.5 + 0.5` a tree of constants): beside
     * another lane (`vec4(sin(v.x), cos(v.y), ..)`), or second in its
     * word, no reference */
    /* nor are two kernels of different operations or instructions; two
     * lanes of one vector kernel are [`vector_mates`]'s
     * (deqp_arithres_fsvec_*), and an operation on them is its own pair
     * over them (`log`'s `* ln 2`) */
    let kernels = matches!((a, b), (Val::Lane(m, 0), Val::Lane(n, 0))
        if raw_transc(f, a) && raw_transc(f, b) && f.same_op(a, b) && f.origin[m as usize] == f.origin[n as usize]
            && pr.apart[m as usize] && pr.apart[n as usize]);
    let over =
        !raw_transc(f, a) && !raw_transc(f, b) && f.same_op(a, b) && has_raw_transc(f, a, 0) && has_raw_transc(f, b, 0);
    if !kernels
        && !over
        && ((has_raw_transc(f, a, 0) && !const_tree(f, b, 0)) || (has_raw_transc(f, b, 0) && !const_tree(f, a, 0)))
    {
        return Err(MaliError::Arithmetic);
    }
    let p = match (f.alu_of(a), f.alu_of(b)) {
        /* two lanes of one row of a product of mediump uniform matrices,
         * each a lane of its own column's vector operation
         * ([`column_first`]): Mesa vectorises the columns, not the rows, so
         * each column is one operation of two lanes and the word packs
         * the two columns' halves (deqp_fsunif_mat2_mul_mat2's `FMA.v2f16
         * r0, u3.w0, r0^.h11, 0x0.neg` and `FMA.v2f16 r0, u2.w0,
         * u2.w1.h00, r0^` per column, then `MKVEC.v2i16 r0, r0^.h0,
         * r1^.h0`) */
        _ if column_first(f, ubo, a, b) => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* a float array's indexed read, or a sum of them, and 0.0:
         * nir_opt_vectorize pairs nothing with the constant, so the sum
         * stays one lane (`FADD.v2f16 a.h00, b.h00`) and the word is
         * `vec2(x, 0.0)` (case108_uniidx, uniarray_b) */
        (Some((Alu::Fadd, _)) | None, _) if b == Val::Const(0) && sum_of_reads(f, a) => {
            P::Leaf(Leaf::Zext(scalar(f, pr, a, pair)?))
        }
        /* the same of a vec3 array's z and another constant: the constant's
         * half packed (deqp_uniarray_dyn_vec3_fs: `FADD.v2f16 r2, r5^.h00,
         * r3^.h00` per read, then `MKVEC.v2i16 r1, r1^.h0, u4.w0.h0`) */
        (Some((Alu::Fadd, _)) | None, _) if matches!(b, Val::Const(_)) && f.ubo_word_tree(a) => {
            let Val::Const(c) = b else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let x = scalar(f, pr, a, pair)?;
            P::Leaf(Leaf::Lane { x, half: f16(c)?, first: false })
        }
        /* a vec2, vec3 or vec4 array element's word read at a run-time
         * index more than once ([`Leaf::UboWord`]) */
        _ if f.ubo_word(a, Some(b)).is_some() => {
            let (k, h) = f.ubo_word(a, Some(b)).ok_or(MaliError::Defect(Defect::IrIndex))?;
            P::Leaf(Leaf::UboWord(k, h))
        }
        /* a lane computed by `sin`, `cos` or `log2` (or read by a product
         * of one) and another computed lane: each lane alone, the word
         * packed (fsarith_77_transc: `(sin, cos)` and `(log2 * 0.25, exp2)`
         * as `MKVEC.v2i16 r0, r0^.h0, r1^.h0` after ATEST). The same of a
         * derivative: Mesa pairs `dFdx` with `dFdy` no more than two
         * distinct definitions (`alu_srcs_equal`), fsarith_138_deriv's two
         * scalar `FMA.v2f16` then `MKVEC.v2i16 r0, r0^.h0, r2^.h0` */
        /* `exp2` of a varying's two lanes: at fp32 on the load's words of
         * one aligned pair, in order, the two results narrowed together
         * (gm2_fsmisc_5: `V2F32_TO_V2F16 r0, r0^, r1^` of x and y's `FEXP`);
         * another pairing of the lanes has no reference */
        /* two words of an fp32 uniform in a mediump shader, each lane's
         * `f2fmp` paired into one (fshighp_color: `V2F32_TO_V2F16 r0,
         * u2.w0, u2.w1`); a lane alone or another pairing has no reference */
        _ if f.wide_uniform(a).is_some() || f.wide_uniform(b).is_some() => {
            match (f.wide_uniform(a), f.wide_uniform(b)) {
                /* two lanes that are no pair of `nir_opt_vectorize`'s
                 * ([`wide_mate`]): each its pair's half or its own
                 * narrowing, the word their `vec2`, one lane in both halves
                 * its half alone (deqp_newtext_texlanes_struct_sampler_nested's
                 * `s.b.b` straddling words 1 and 2 beside `s.a`:
                 * `V2F32_TO_V2F16 r1, u2.w1, u2.w0`, `FADD.f32 r2.h0, u3.w0,
                 * 0x0.neg`, `MKVEC.v2i16 r2, r1.h0, r2^.h0`, the `+ s.a`
                 * read as `r1^.h11`) */
                (Some(_), Some(_))
                    if wide_mate(f, ubo, a) != Some((b, true))
                        && (wide_mate(f, ubo, a).is_some() || wide_mate(f, ubo, b).is_some()) =>
                {
                    let x = wide_lane(f, pr, a, place, ubo)?;
                    if a == b {
                        return Ok(x);
                    }
                    let y = wide_lane(f, pr, b, place, ubo)?;
                    P::Leaf(Leaf::Pack { x, y })
                }
                (Some(d), Some(e)) => {
                    let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
                    if ubo.word(e) != Some(w + 1) || ubo.half(d).is_some() {
                        return Err(MaliError::FsUniform);
                    }
                    let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
                    P::Leaf(Leaf::Wide { base, comp: (w - base) as u8 })
                }
                /* an fp32 word, then an int uniform's float, as the
                 * colour's second word ([`Leaf::WideInt`]) */
                (Some(d), None)
                    if f.int_uniform_float(b).is_some() && f.colour.is_some_and(|c| (a, b) == (c[2], c[3])) =>
                {
                    let e = f.int_uniform_float(b).ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let w = ubo.word(d).filter(|_| ubo.half(d).is_none()).ok_or(MaliError::FsUniform)?;
                    let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
                    let v = ubo.word(e).ok_or(MaliError::FsUniform)?;
                    let (ibase, _) = ubo.load_of(v).ok_or(MaliError::FsUniform)?;
                    P::Leaf(Leaf::WideInt { base, comp: (w - base) as u8, ibase, icomp: (v - ibase) as u8 })
                }
                _ => return Err(MaliError::FsUniform),
            }
        }
        /* a varying's lane, then an int uniform's float, as the colour's
         * second word ([`Leaf::MkInt`]); another place has no reference */
        _ if f.int_uniform_float(b).is_some()
            && f.alu_of(a).is_none()
            && f.input_lane(a).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
            && f.colour.is_some_and(|c| (a, b) == (c[2], c[3])) =>
        {
            let (Some((v, i)), Some(d)) = (f.input_lane(a), f.int_uniform_float(b)) else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let (k, c) = index(f, v, i)?;
            let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
            let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
            P::Leaf(Leaf::MkInt { k, c, base, comp: (w - base) as u8, add: None })
        }
        /* the same of the float of two int uniforms' sum, the varying's
         * third lane after its first pair as the colour's first word
         * ([`Leaf::MkInt`]'s `add`; deqp_fclres_struct_local_int). Another
         * integer expression, or another place, has no reference */
        _ if f.int_sum_float(b).is_some()
            && f.alu_of(a).is_none()
            && f.input_lane(a).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
            && f.colour.is_some_and(|c| {
                (a, b) == (c[2], c[3])
                    && f.alu_of(c[0]).is_none()
                    && f.alu_of(c[1]).is_none()
                    && f.input_lane(a).and_then(|(v, i)| index(f, v, i).ok()).is_some_and(|(k, l)| {
                        l == 2
                            && [c[0], c[1]].iter().enumerate().all(|(n, &x)| {
                                f.input_lane(x).and_then(|(p, j)| index(f, p, j).ok()) == Some((k, n as u8))
                            })
                    })
            }) =>
        {
            let (Some((v, i)), Some((d, e))) = (f.input_lane(a), f.int_sum_float(b)) else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let (k, c) = index(f, v, i)?;
            let word = |d: u16| {
                let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
                let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
                Ok::<_, MaliError>((base, (w - base) as u8))
            };
            let ((base, comp), add) = (word(d)?, word(e)?);
            P::Leaf(Leaf::MkInt { k, c, base, comp, add: Some(add) })
        }
        /* two lanes of an int uniform's float, in order ([`Leaf::IntWide`]) */
        _ if f.int_uniform_float(a).is_some() && f.int_uniform_float(b).is_some() => {
            let (Some(d), Some(e)) = (f.int_uniform_float(a), f.int_uniform_float(b)) else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
            /* one int uniform's float in both lanes of a colour word
             * ([`Leaf::IntSplat`]) */
            if d == e && f.colour.is_some_and(|c| (a, b) == (c[2], c[3])) {
                let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
                return pr.push(P::Leaf(Leaf::IntSplat { base, comp: (w - base) as u8 }), place);
            }
            if ubo.word(e) != Some(w + 1) {
                return Err(MaliError::FsUniform);
            }
            let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
            P::Leaf(Leaf::IntWide { base, comp: (w - base) as u8 })
        }
        (Some((Alu::Fexp2, [x, ..])), Some((Alu::Fexp2, [y, ..])))
            if f.input_lane(x).is_some() || f.input_lane(y).is_some() =>
        {
            let (Some((v, i)), Some((w, j))) = (f.input_lane(x), f.input_lane(y)) else {
                return Err(MaliError::FsOperandForm);
            };
            let ((k, i), (e, j)) = (index(f, v, i)?, index(f, w, j)?);
            if k != e || i % 2 != 0 || j != i + 1 {
                return Err(MaliError::FsOperandForm);
            }
            let raw = pr.push(P::Leaf(Leaf::Raw { k, h: i / 2 }), place)?;
            P::Op(Alu::Fexp2, [raw, PairId::NONE, PairId::NONE])
        }
        /* the two lanes of a pair the walk made one at a time
         * ([`Fs::split`]): two computed lanes, each its own tree (a lane of
         * a vector operation the half of its pair's, [`lane_tree`]), the
         * word packed (deqp_colourpair_rnd_fs_ck_madd's `FMA.v2f16 r2,
         * u2.w1, r2^, 0x0.neg` of the product, `FADD.v2f16 r1, u3.w1,
         * r2.h11` of the w lane's sum, then `MKVEC.v2i16 r1, r2^.h0,
         * r1^.h0`) */
        _ if a != b && f.alu_of(a).is_some() && f.alu_of(b).is_some() && f.is_split(a) && f.is_split(b) => {
            pr.hint = None;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* two lanes that two scalar operations compute (two IR
         * instructions, neither a lane of a vector operation):
         * `nir_opt_vectorize` pairs two instructions of one operation whose
         * sources are the same values, lanes of one aligned pair or
         * constants ([`mates`]) and no others, so each lane is its own tree
         * and the word their `vec2` (deqp_fclane_tex_coord_ramp's `vec4(f0,
         * f1, 1.0 - f0, 1.0 - f1)` of `f0 = (x + y) * 0.5` and `f1 = 0.5 +
         * (x - y) * 0.5`: one `FMA.v2f16` a lane on `r0.h00`, then
         * `MKVEC.v2i16 r2, r1.h0, r2^.h0`) */
        /* two `b2f`s of fp32 compares of varyings' lanes ([`varying_cmp_b2f`]):
         * each compare and its `MUX.v2i16` alone, the word packed
         * (deqp_intval3_opfs_step_vec3_highp's `color.xy`: `MKVEC.v2i16 r0,
         * r0^.h0, r1^.h0`) */
        _ if a != b && varying_cmp_b2f(f, a) && varying_cmp_b2f(f, b) => {
            pr.hint = None;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* two lanes of one vector `sin`, `cos` or `log2` of fp16 uniforms'
         * halves: `bi_lower_bit_size` evaluates each at fp32 and
         * `bi_vectorize_filter` keeps `f2f16` two lanes wide on v10
         * (bifrost_nir.c:35-49, 152-160), so both halves widened, both
         * expansions, then one `V2F32_TO_V2F16` (fsarith_77_vtransc's `sin(
         * u_v.xyz)`: `F16_TO_F32 r0, u2.w0.h0`, `F16_TO_F32 r1, u2.w0.h1`,
         * .., `V2F32_TO_V2F16 r0, r0^, r1^`; [`Pairs::transc_pair`]) */
        (Some((op @ (Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2), [x, ..])), Some((o2, [y, ..])))
            if o2 == op
                && (op != Alu::Fexp2 && f.uniform_dword(x).is_some() && f.uniform_dword(y).is_some()
                    || transc_operands16(f, x, y))
                && matches!((a, b), (Val::Lane(m, 0), Val::Lane(n, 0))
                    if m != n && f.origin[m as usize] == f.origin[n as usize]) =>
        {
            pr.hint = None;
            let lx = lane_tree(f, pr, x, pair, ubo)?;
            let ly = lane_tree(f, pr, y, pair, ubo)?;
            let v = pr.push(P::Op(op, [lx, ly, PairId::NONE]), place)?;
            pr.transc_pair[v.ix()] = true;
            return Ok(v);
        }
        /* `sin`, `cos` or `log2` of an fp16 uniform's half beside
         * `inversesqrt`: each narrowed alone (`FRSQ.f16` is one lane,
         * bifrost_nir.c:144-151), the word packed (fsarith_77_vtransc's
         * `vec4(s, r.y)` second word: `FADD.f32 r1.h0, r1^, 0x0.neg`,
         * `FRSQ.f16 r2, u2.w1.h11`, then `MKVEC.v2i16 r1, r1^.h0, r2^.h0`).
         * The other order, or another operation beside the narrowing, has
         * no reference */
        (Some((Alu::Fsin | Alu::Fcos | Alu::Flog2, [x, ..])), Some((Alu::Frsq, _)))
            if a != b && f.uniform_dword(x).is_some() =>
        {
            pr.hint = None;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* two lanes of a vector operation that [`vector_mates`] paired
         * otherwise: each its own, the word their `vec2`
         * (deqp_fclres_swz_inc_vec4_mp's `MKVEC.v2i16 r2, r0.h0, r1.h0`) */
        /* the two lanes of a vector kernel that [`vector_mates`] paired:
         * both expansions on the load's fp32 words, narrowed together
         * ([`Leaf::RawPair`]) */
        (Some((op @ (Alu::Fsin | Alu::Fcos | Alu::Flog2), [x, ..])), Some((_, [y, ..])))
            if kernels
                && matches!((a, b), (Val::Lane(m, 0), Val::Lane(n, 0)) if pr.mate[m as usize] == Some((m, n))) =>
        {
            let (Some((v, i)), Some((w, j))) = (f.input_lane(x), f.input_lane(y)) else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let ((k, c), (e, d)) = (index(f, v, i)?, index(f, w, j)?);
            if k != e {
                return Err(MaliError::Arithmetic);
            }
            let raw = pr.push(P::Leaf(Leaf::RawPair { k, c, d }), place)?;
            P::Op(op, [raw, PairId::NONE, PairId::NONE])
        }
        _ if vector_mated_apart(f, pr, a, b)
            || (matches!(f.alu_of(a), Some((Alu::Fadd | Alu::Fmul | Alu::Ffma, _))) && mated_apart(pr, a, b)) =>
        {
            pr.hint = None;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            let v = pr.push(P::Leaf(Leaf::Pack { x, y }), place)?;
            pr.packed_apart[v.ix()] = true;
            return Ok(v);
        }
        /* the colour's first word, a lane of each of two columns of a
         * mediump `mat2` varying's operation ([`column_lanes`]): each
         * column's operation stands on its own conversion pair and the word
         * is the `vec2` of the two results' halves
         * (deqp_fcr4_mat2_float_add_mp's `FADD.v2f16 r0, r0^, r2.h00` and
         * `FADD.v2f16 r1, r1^, r2^.h00`, then `MKVEC.v2i16 r0, r0^.h0,
         * r1^.h0`). A column's negation is its own operation of two lanes,
         * which the word reads, though the sum of the other lanes folds the
         * negations into its sources (deqp_fcr4_mat2_neg_mp: `FADD.v2f16 r2,
         * r0.neg, 0x0.neg`, `FADD.v2f16 r3, r1.neg, 0x0.neg`, `FADD.v2f16 r0,
         * r0^.neg.h11, r1^.neg.h11`, then `MKVEC.v2i16 r1, r2^.h0, r3^.h0`) */
        _ if column_lanes(f, a, b) => {
            pr.hint = None;
            let lane = |pr: &mut Pairs, v: Val| -> Result<PairId, MaliError> {
                let (Val::Lane(n, _), Some((Alu::Fneg, _))) = (v, f.alu_of(v)) else {
                    return lane_tree(f, pr, v, pair, ubo);
                };
                let o = f.origin[n as usize] as usize;
                let lanes = f.ir_vals.get(o).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let i = lanes[..2].iter().position(|&x| x == v).ok_or(MaliError::ColourForm)?;
                let x = pair_node(f, pr, lanes[0], lanes[1], 0, ubo)?;
                if !matches!(pr.nodes[x.ix()], P::Op(Alu::Fneg, _)) {
                    return Err(MaliError::ColourForm);
                }
                lone_node(pr, P::Leaf(Leaf::Part { x, h: i as u8 }), (f.key(v), pair))
            };
            let x = lane(pr, a)?;
            let y = lane(pr, b)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* two lanes of a function's early-return chain ([`chain_lane`]) an
         * unrolled loop's pass made, as an operation's operand: each its
         * own select, the pair their `vec2` (gm2_ideaslane_7's
         * `normalize`: `MKVEC.v2i16 %54^.h00, %55^.h00`, then `FMA.v2f16
         * %170^, %60.h00, 0x0.neg`). Outside a loop the pair keeps its
         * refusal (gm2_ideaslane_3, ideas fs c565's family), and so does
         * the pair as a word of the colour (gm2_ideaslane_2) */
        _ if a != b
            && f.in_loop(a)
            && f.in_loop(b)
            && chain_lane(f, a).is_some()
            && chain_lane(f, b).is_some()
            && !f.colour.is_some_and(|c| (a, b) == (c[0], c[1]) || (a, b) == (c[2], c[3])) =>
        {
            pr.hint = None;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        _ if scalar_pair(f, pr, a, b) => {
            pr.hint = None;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* two sums of squares (`dot(v, v)`) two scalar IR instructions
         * made, under the `fsat` of `K - dot(v, v)` (docs/notes/
         * mali-fs-arith.md 5.3 rule 4): `nir_opt_vectorize` pairs their
         * products ([`mates`]) and not the `ffma`s, whose addends differ,
         * so each lane is its own chain and the pair their `vec2`
         * (gm2_terrarith_6: `FMA.v2f16 r3, r0.h00, r0.h00, r2.h00` and
         * `FMA.v2f16 r5, r0.h11, r0.h11, r4.h00`, then `MKVEC.v2i16 r3,
         * r3^.h0, r5^.h0`) */
        _ if square_sums(f, pr, a, b) => {
            pr.hint = None;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* a constant, then an `if`'s select of two constants on a computed
         * fp16 compare, as a word of the colour (the colour written in both
         * arms, whose equal lanes the output's per-lane stores fold): the
         * select a lane alone, its constants the splat words the `MUX`
         * reads, the constant first (gm2_fcsel_1: `MUX.v2i16 r0, u2.w0,
         * u2.w1, r0^.h00` of 0x34CD34CD and 0x38CD38CD, then `MKVEC.v2i16
         * r0, 0x0.h0, r0^.h0`) */
        (None, Some((Alu::Bcsel, [m, Val::Const(_), Val::Const(_)])))
            if matches!(a, Val::Const(_))
                && const_select(f, b)
                && f.alu_of(m).is_some_and(|(_, s)| s.iter().take(2).any(|&v| f.alu_of(v).is_some()))
                && f.colour.is_some_and(|c| (a, b) == (c[0], c[1]) || (a, b) == (c[2], c[3])) =>
        {
            let Val::Const(c) = a else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let half = f16(c)?;
            let x = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Lane { x, half, first: true })
        }
        /* a constant, then a computed lane of such a pair, as a word of
         * the colour: the lane alone and the constant first,
         * `MKVEC.v2i16 <constant>.h0, x.h0` (deqp_colourpair_rnd_fs_zk_tree's
         * `vec2(0 * a.z, -1 * a.w)`: `FADD.v2f16 r1, r2^.neg.h00, 0x0.neg`,
         * then `MKVEC.v2i16 r1, 0x0.h0, r1^.h0`) */
        (None, Some(_))
            if matches!(a, Val::Const(_))
                && ((varying_cmp_b2f(f, b) && !fp16_cmp_pairs(f, b))
                    || (f.is_split(b)
                        && f.colour.is_some_and(|c| (a, b) == (c[0], c[1]) || (a, b) == (c[2], c[3])))) =>
        {
            let Val::Const(c) = a else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let half = f16(c)?;
            let x = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Lane { x, half, first: true })
        }
        /* two lanes of one vector instruction of an unrolled loop's pass
         * ([`loop_pair`]) that `nir_opt_vectorize` leaves one lane each
         * ([`loop_pair_apart`]): each its own tree, the pair their `vec2`
         * (gm2_ideasspec_1's lamp 1 z and w: `FMA.v2f16 r2, r0.h00,
         * 0x38000000.h11, r4.h00` and `FMA.v2f16 r0, r0^.h00,
         * 0x3C000000.h11, r4^.h00`, then `MKVEC.v2i16 r2, r2^.h0, r0^.h0`
         * as the colour's word; gm2_ideasspec_2's the next lamp's sum
         * fused onto it, `FMA.v2f16 r0, r0^.h00, u7.w0, r2^`). Built under
         * [`pair_node`], whose guard keeps each lane from asking for the
         * pair again */
        _ if loop_pair(f, a, b).is_some_and(|(u, v)| loop_pair_apart(f, u, v)) => {
            if !pr.open[..pr.nopen].contains(&(a, b)) {
                return pair_node(f, pr, a, b, pair, ubo);
            }
            pr.hint = None;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* (two other lanes of such an instruction are one operation of
         * two lanes, below, as Mesa's vector instruction is) */
        _ if a != b
            && f.alu_of(a).is_some()
            && f.alu_of(b).is_some()
            && !f.same_op(a, b)
            && loop_pair(f, a, b).is_none()
            && (has_lane_op(f, a, 0) || has_lane_op(f, b, 0)) =>
        {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* a scalar of [`vec_tree`]'s forms in both lanes (`normalize`'s
         * `frsq` splat over the pair, fsvec_normalize_mediump's `FMA.v2f16
         * r0, r0^, r2.h00, 0x0.neg`; `reflect`'s `-2.0 * d`,
         * fsvec_reflect_mediump's `FMA.v2f16 r0, r2.neg.h00, u2.w0, r0^`):
         * the one-lane tree itself, read through its low half by the pair's
         * operation ([`op`]) */
        /* the same of a scalar operation's value (`0.8 * d` under
         * gm2_fsarith_1's `vec3(0.1) + vec3(0.8 * d)`); a vector operation's
         * lanes CSE'd into one are paired as an operation of two lanes, by
         * the arms below ([`Fs::wide`]) */
        /* the same of a vector's divisor lane (`sc / sc.w`: `fdiv` of a
         * vector by a scalar is `fmul(v, frcp(s).xxxx)`, the `frcp` one lane
         * of the wide instruction, [`splat_rcp`]; gm2_nbshrf_3's `FRCP.f16
         * r1, r1^.h00`, then `FMA.v2f16 r0, r0^, r1^.h00, 0x0.neg`) */
        _ if a == b
            && f.alu_of(a).is_some()
            && (vec_tree(f, a) || !f.wide(a) || splat_rcp(f, a))
            && !loop_vec2_op(f, a) =>
        {
            return lane_tree(f, pr, a, pair, ubo);
        }
        /* one lane in both of a vector operation on an fp16 look-up's
         * texels: the operation stays one of two lanes (its last lane of an
         * odd width one of its own), the lane read through its half (bump
         * 487d's `NormalMatrix * vec4(t.xyz * 2.0 - 1.0, 1.0)`,
         * gm2_texswz_7: `FMA.v2f16 r0, r0^, 0x40000000.h11, ..` of x and
         * y, `FMA.v2f16 r1, r1^.h00, ..` of z, then each column's
         * `FMA.v2f16 r2, u2.w0, r0.h11, u2.w1`) */
        _ if a == b && f.pair_lane(a, None).is_some() && texel_op(f, a) => {
            pr.splat = true;
            return lane_tree(f, pr, a, pair, ubo);
        }
        /* a lane of the colour a second `if` sets from arithmetic on a
         * local's select of constants ([`Fs::vsel`]), beside a constant:
         * the arithmetic folded into each side of the local's select
         * (`fadd(bcsel(a, #b, #c), #d)` is `bcsel(a, fadd(b, d), fadd(c,
         * d))`, the late rules on the lane `nir_opt_shrink_vectors` left
         * alone), `nir_opt_vectorize` pairs that select with the local's
         * own, and the second select reads its two halves (gm2_fcsel_3's
         * z: `MUX.v2i16 r0, u3.w0, u3.w0, r0^.h00` of 0x399A0000, then
         * `MUX.v2i16 r0, r0^.h00, r0^.h11, r1^.h00` and `MKVEC.v2i16 r2,
         * r0^.h0, u4.w1.h0`) */
        (Some((Alu::Bcsel, [m, t, e])), None)
            if matches!(b, Val::Const(_))
                && f.is_vsel(e)
                && const_select(f, e)
                && plain_cmp(f, m)
                && f.alu_of(t).is_some()
                && sides_folded(f, t, e).is_some() =>
        {
            let (Val::Const(c), Some((Alu::Bcsel, [m1, Val::Const(et), Val::Const(ee)]))) = (b, f.alu_of(e)) else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let (tt, te) = sides_folded(f, t, e).ok_or(MaliError::Defect(Defect::IrIndex))?;
            /* the pair stands where the local's select does, the second
             * compare where its select does (`nir_move_comparisons`) */
            let at = (f.key(e), pair);
            let mask1 = mask_node(f, pr, m1, at, ubo)?;
            let word = |lo: u32, hi: u16| -> Result<u32, MaliError> { Ok(u32::from(f16(lo)?) | u32::from(hi) << 16) };
            let kt = pr.push(P::Leaf(Leaf::Const(word(et, tt)?)), at)?;
            let ke = pr.push(P::Leaf(Leaf::Const(word(ee, te)?)), at)?;
            let both = pr.push(P::Op(Alu::Bcsel, [mask1, kt, ke]), at)?;
            let lo = lone_node(pr, P::Leaf(Leaf::Part { x: both, h: 0 }), place)?;
            let hi = lone_node(pr, P::Leaf(Leaf::Part { x: both, h: 1 }), place)?;
            let mask2 = mask_node(f, pr, m, place, ubo)?;
            let x = lone_node(pr, P::Op(Alu::Bcsel, [mask2, hi, lo]), place)?;
            let half = f16(c)?;
            if half == 0 {
                P::Leaf(Leaf::Zext(x))
            } else {
                P::Leaf(Leaf::Lane { x, half, first: false })
            }
        }
        /* one lane of a vector negation, then a constant that is the next
         * lane of the same negation, folded (the walk's `v - w` is `fadd(v,
         * fneg(w))`, a constant lane of `w` negated in place): NIR's
         * `fneg(vec2(x, c))`, the `vec2` made first and the negation a
         * source modifier of its reader, the mirror of the constant-first
         * arm below (deqp_fsopform_two_rnd_tex112's `l - vec4(k, 2.0, c, j)
         * + i`: `MKVEC.v2i16 r3, r0.h0, u2.w0.h0` of `(k, 2.0)`, then
         * `FADD.v2f16 r1, r1^, r3^.neg`), of a varying's lane as loaded. A
         * constant outside the negation (gm2_cprod_1's `vec4(normalize(-p),
         * 1.0)`) and a negation with one lane that is no constant (`lone_neg`)
         * are the arm after this one's */
        (Some((Alu::Fneg, [x, ..])), None) if negated_lane_const(f, a, b) && lane(x) => {
            let Val::Const(c) = b else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let v = vectorise(f, pr, x, Val::Const(c ^ 0x8000_0000), pair, ubo)?;
            return pr.push(P::Op(Alu::Fneg, [v, PairId::NONE, PairId::NONE]), place);
        }
        /* a computed lane then a constant (dEQP's operator colour, `vec4(res,
         * 0.0, 0.0, 1.0) * scale + bias`: the pair a vec2 of the lane and the
         * constant). `vec2(fneg@16(x), b)` is `fmul(vec2(x, b), vec2(-1.0,
         * 1.0))` (nir_opt_algebraic.py:3871, a late rule;
         * deqp_constop_op_minus: `U16_TO_U32 r0, r0^.h0` of the converted
         * lane, then `FMA.v2f16 r0, r0^, u2.w0, 0x0.neg` by 0x3C00BC00);
         * another lane alone and the constant's half packed, `U16_TO_U32`
         * of 0.0 (deqp_constop_op_abs: `FADD.v2f16 r0, r0^.abs.h00, 0x0.neg`
         * then `U16_TO_U32 r0, r0^.h0`) */
        /* also a select of a lane's own fp16 compare ([`lane_tree`]'s
         * `Bcsel` arm; gm2_fcoord16_5's `vec4(d, d, d, 1.0)` of `d = d > 0.5
         * ? d - 0.5 : d + 0.25`: `MUX.v2i16 r0, r1^.h11, r1^.h00, r0^.h00`,
         * then `MKVEC.v2i16 r2, r0^.h0, u4.w0.h0`) */
        (Some((op, _)), None)
            if matches!(b, Val::Const(_))
                && (op != Alu::Bcsel
                    || lone_select(f, a)
                    || computed_select(f, a)
                    || super::ffwd_pow::ffwd_lane(f, a)
                    || (f.is_vsel(a) && vsel_select(f, a))
                    || vsel_operand(f, a))
                && (!is_transc(op) || raw_transc(f, a))
                && !is_deriv(op) =>
        {
            let Val::Const(c) = b else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let half = f16(c)?;
            /* the late rule is on a `vec2` the lowering of a scalar
             * `fneg` made; one lane of a vector `fneg` (`normalize(-p)`'s
             * `fneg(fmul(p, r))` by :2387, its z lane beside the colour's
             * 1.0) is negated alone and packed (gm2_cprod_1: `FADD.v2f16
             * r1, r1^.neg.h00, 0x0.neg`, then `MKVEC.v2i16 r1, r1^.h0,
             * u2.w0.h0`) */
            let lone_neg = |v: Val| matches!(v, Val::Lane(n, _) if !f.is_vector_node(n));
            match f.alu_of(a) {
                Some((Alu::Fneg, [x, ..])) if lone_neg(a) => {
                    let v = match (f.alu_of(x), f.input_lane(x)) {
                        (None, Some((loc, i))) if half == 0 => {
                            let (k, i) = index(f, loc, i)?;
                            let s = lone_node(pr, P::Leaf(Leaf::Splat { k, c: i }), place)?;
                            pr.push(P::Leaf(Leaf::Zext(s)), place)?
                        }
                        /* (a uniform's half negated beside a constant
                         * is a vector negation in the one reference that
                         * has it, deqp_texmiscres_fcm_rnd_cmp_ops's
                         * `FADD.v2f16 r0, u3.w0, r0^.neg` of `MKVEC.v2i16
                         * r0, u2.w0.h0, u2.w1.h0`: not this rule's) */
                        _ if f.uniform_dword(x).is_some() => return Err(MaliError::FsUniform),
                        _ => vectorise(f, pr, x, b, pair, ubo)?,
                    };
                    let k = pr.push(P::Leaf(Leaf::Const(0x3c00_bc00)), place)?;
                    P::Op(Alu::Fmul, [v, k, PairId::NONE])
                }
                _ => {
                    let x = lane_tree(f, pr, a, pair, ubo)?;
                    if half == 0 {
                        P::Leaf(Leaf::Zext(x))
                    } else {
                        P::Leaf(Leaf::Lane { x, half, first: false })
                    }
                }
            }
        }
        /* a computed lane then a varying's lane (gm2_fsmisc_2's `vec4(d,
         * x.yzw)`): the lane alone and the varying's half of its pair
         * converted at the load ([`pair_read`]), packed, `MKVEC.v2i16 r0,
         * r1^.h0, r0^.h1`; alone, its own conversion's low half */
        _ if mixed_word(f, a, b).is_some() => {
            let (_, (loc, c)) = mixed_word(f, a, b).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let (k, c) = index(f, loc, c)?;
            let leaf = if pair_read(f, k, c) {
                Leaf::Half { k, h: c / 2, swz: if c % 2 == 0 { Swz::H00 } else { Swz::H11 } }
            } else {
                Leaf::Splat { k, c }
            };
            let y = lone_node(pr, P::Leaf(leaf), place)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* a computed lane then an fp16 texel alone (terrain d697's `vec4(v,
         * v, v, t.w)`, gm2_texswz_6): the lane alone and the texel's half of
         * the look-up's word, packed, `MKVEC.v2i16 r2, r2^.h0, r1^.h1` */
        _ if f.alu_of(a).is_some() && f.texel(b).is_some_and(|(j, _)| f.tex_f16(j)) => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* `sqrt` and `inversesqrt` of two lanes: `FRSQ.f16` and `FRCP.f16`
         * are of one lane (`bi_emit_alu` of a 16-bit op with no `.v2f16`
         * form), so each lane alone and the word packed (gm2_fsmisc_1:
         * `FRSQ.f16 r2, r0.h00`, `FRSQ.f16 r0, r0^.h11`, .., then
         * `MKVEC.v2i16 r0, r2^.h0, r0^.h0`) */
        (Some((Alu::Frsq | Alu::Frcp, _)), Some((Alu::Frsq | Alu::Frcp, _))) if a != b => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* two lanes of an inlined call's flattened returns ([`ret_chain`]):
         * each its own select, the word their `vec2` (gm2_ideasop_4: the
         * three `MUX.v2i16`, then `MKVEC.v2i16 r0, r0^.h0, r3^.h0` where
         * `normalize`'s product reads x and y) */
        (Some((Alu::Bcsel, _)), Some((Alu::Bcsel, _)))
            if a != b && ret_chain(f, a).is_some() && ret_chain(f, b).is_some() =>
        {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* two lanes of a local vector's select of constants ([`Fs::vsel`]):
         * one `bcsel_pan` of two lanes on the compare's mask, its sides the
         * constants' words (gm2_fcsel_2: `MUX.v2i16 r1, u2.w0, u2.w1, r0.h00`
         * of 0x34CD0000 and 0x38CD0000) */
        (Some((Alu::Bcsel, sa)), Some((Alu::Bcsel, sb)))
            if sa[0] == sb[0] && f.is_vsel(a) && f.is_vsel(b) && vsel_select(f, a) && vsel_select(f, b) =>
        {
            let mask = mask_node(f, pr, sa[0], place, ubo)?;
            let t = vectorise(f, pr, sa[1], sb[1], pair, ubo)?;
            let e = vectorise(f, pr, sa[2], sb[2], pair, ubo)?;
            P::Op(Alu::Bcsel, [mask, t, e])
        }
        /* a second `if` on a computed fp16 compare that sets the local
         * again from arithmetic on it: one `bcsel_pan` of two lanes, the
         * then side the arithmetic's pair (an operand of it the local's
         * select, [`Fs::vsel`]), the else side the local's select
         * (gm2_fcsel_3: `FMA.v2f16 r3, u3.w1, r2, r3^` of `0.3 * c + 0.7 *
         * k`, then `MUX.v2i16 r2, r2^, r3^, r0.h00`) */
        (Some((Alu::Bcsel, sa)), Some((Alu::Bcsel, sb)))
            if sa[0] == sb[0]
                && f.is_vsel(sa[2])
                && f.is_vsel(sb[2])
                && plain_cmp(f, sa[0])
                && f.alu_of(sa[0]).is_some_and(|(_, s)| s.iter().take(2).any(|&v| f.alu_of(v).is_some())) =>
        {
            let mask = mask_node(f, pr, sa[0], place, ubo)?;
            let t = vectorise(f, pr, sa[1], sb[1], pair, ubo)?;
            let e = vectorise(f, pr, sa[2], sb[2], pair, ubo)?;
            P::Op(Alu::Bcsel, [mask, t, e])
        }
        /* a flattened `if`'s selects ([`walk_if16`]) of one compare: of a
         * uniform's aligned pairs, one `bcsel_pan` of two lanes
         * (cflow_68_armselect: `MUX.v2i16 r1, u2.w0, u2.w1, r0.h00`, the
         * else side first); of constants, each lane alone and the word
         * packed (cflow_74_ifoutput: `MUX.v2i16 r1, 0x0, 0x3C000000.h11,
         * r0.h00`, then `MKVEC.v2i16`). Another operand has no reference */
        (Some((Alu::Bcsel, sa)), Some((Alu::Bcsel, sb))) if sa[0] == sb[0] => {
            let k = |v: Val| matches!(v, Val::Const(_));
            if [sa[1], sa[2], sb[1], sb[2]].iter().all(|&v| k(v)) {
                /* constants under a varying's compare: Mesa's one
                 * `MUX.v2i16 r1, u2.w0, u2.w1, r2^.h00` of two pushed pairs
                 * (vbranch_7), not lowered */
                if varying_cmp(f, sa[0]) {
                    return Err(MaliError::FsOperandForm);
                }
                let x = select_lane(f, pr, a, pair, ubo)?;
                let y = select_lane(f, pr, b, pair, ubo)?;
                P::Leaf(Leaf::Pack { x, y })
            } else if computed_select(f, a) && computed_select(f, b) {
                /* a lane's own compare read by both selects of the pair
                 * (`refract`'s `k < 0.0`, [`bcsel_const_ops`]): the compare
                 * of one lane, its mask read through its low half by one
                 * `bcsel_pan` of the pair's sides (gm2_nbshrf_6:
                 * `FCMP_OR.v2f16.lt.m1 r2, r5^.h00, 0x0, 0x0`, then
                 * `MUX.v2i16 r0, r0^, 0x38000000.h11, r2.h00`) */
                let Some((c, s)) = f.alu_of(sa[0]) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                let x = lane_tree(f, pr, s[0], pair, ubo)?;
                let y = lane_tree(f, pr, s[1], pair, ubo)?;
                let mask = lone_node(pr, P::Op(c, [x, y, PairId::NONE]), place)?;
                let t = vectorise(f, pr, sa[1], sb[1], pair, ubo)?;
                let e = vectorise(f, pr, sa[2], sb[2], pair, ubo)?;
                P::Op(Alu::Bcsel, [mask, t, e])
            } else {
                /* a compare of a varying's lane stands before its first
                 * select (`nir_opt_move`'s `nir_move_comparisons`,
                 * bifrost_nir.c:375-381), after the sides' nodes
                 * (vbranch_1: `FMA.v2f16 r1, r0, 0x38000000.h11,
                 * 0x0.neg`, then `FCMP_OR.v2f16.lt.m1 r2, ..`) */
                let at = varying_cmp(f, sa[0]).then_some(place);
                let c = cmp_node(f, pr, sa[0], ubo, at)?;
                let t = vectorise(f, pr, sa[1], sb[1], pair, ubo)?;
                let e = vectorise(f, pr, sa[2], sb[2], pair, ubo)?;
                /* an `&&` Mesa keeps and each of its compares, a
                 * varying's among them, select as a varying's compare does
                 * ([`and_varying_cmp`]) */
                if [t, e].iter().any(|&x| pr.form(x) != Form::Uniform)
                    && !varying_cmp(f, sa[0])
                    && !and_varying_cmp(f, sa[0])
                {
                    return Err(MaliError::FsOperandForm);
                }
                P::Op(Alu::Bcsel, [c, t, e])
            }
        }
        /* selects on each lane's own compare (gm2_fsmisc_8's `step(0.5, x)
         * * y`): the two compares one of two lanes, its mask read whole by
         * the select, `FCMP_OR.v2f16.ge.m1 r0, r0^, 0x38000000.h11, 0x0`
         * then `MUX.v2i16 r0, 0x0, r2^, r0^`; the compares' operands and the
         * sides are pairs ([`vectorise`] of each) */
        (Some((Alu::Bcsel, sa)), Some((Alu::Bcsel, sb))) => {
            let (Some((c @ Alu::Fcmp(_), ca)), Some((d, cb))) = (f.alu_of(sa[0]), f.alu_of(sb[0])) else {
                return Err(MaliError::FsOperandForm);
            };
            if c != d {
                return Err(MaliError::FsOperandForm);
            }
            let x = vectorise(f, pr, ca[0], cb[0], pair, ubo)?;
            let y = vectorise(f, pr, ca[1], cb[1], pair, ubo)?;
            let mask = pr.push(P::Op(c, [x, y, PairId::NONE]), place)?;
            let t = vectorise(f, pr, sa[1], sb[1], pair, ubo)?;
            let e = vectorise(f, pr, sa[2], sb[2], pair, ubo)?;
            P::Op(Alu::Bcsel, [mask, t, e])
        }
        /* a product and an fneg: `nir_opt_vectorize` pairs only one
         * operation, so each lane is its own and the word is packed
         * (deqp_misc_constmat_mat2_mediump's `(v * 0.6, -v)`: `FMA.v2f16
         * r1, u2.w0, r0.h00, 0x0.neg`, `FADD.v2f16 r2, r0.neg.h00, 0x0.neg`,
         * then `MKVEC.v2i16 r1, r1^.h0, r2^.h0`) */
        (Some((Alu::Fmul, _)), Some((Alu::Fneg, _))) | (Some((Alu::Fneg, _)), Some((Alu::Fmul, _))) => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* `x + x` (the walk's `x * 2.0`) beside a sum of two constants the
         * walk kept (a lane of a pair that is not all constant): NIR's
         * `fadd(vec2(x, c), vec2(x, d))`, each side a lane and a constant
         * half (deqp_constop_matrix_preinc_mediump_mat3_fs's `vec4(s, 1.0)
         * + vec4(s, 0.0)`: `U16_TO_U32 r2, r1.h0`, `MKVEC.v2i16 r1, r1^.h0,
         * u2.w0.h0`, `FADD.v2f16 r1, r1^, r2^`) */
        (
            Some((Alu::Fmul, [x, Val::Const(0x4000_0000), _])),
            Some((Alu::Fadd, [c @ Val::Const(_), d @ Val::Const(_), _])),
        ) if f.alu_of(x).is_some() => {
            let l = vectorise(f, pr, x, c, pair, ubo)?;
            let r = vectorise(f, pr, x, d, pair, ubo)?;
            P::Op(Alu::Fadd, [l, r, PairId::NONE])
        }
        /* a sum whose two lanes read varying lanes of different
         * conversions (`in0.zxy + in1.yzx`: x reads `f2f16(v.z)`, y the
         * pair `f2f16(v.xy)`): nir_opt_vectorize pairs no two sources of
         * distinct definitions, so each sum is one lane and the word is
         * their `vec2` (deqp_constop_op_add_assign_effect_mediump_vec3_fs:
         * `FADD.v2f16 r1, r1^.h00, r2.h11` per lane, then `MKVEC.v2i16`) */
        (Some((Alu::Fadd, _)), Some((Alu::Fadd, _))) if split_sum(f, a, b)? => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        (Some((Alu::Fadd, sa)), Some((Alu::Fadd, sb))) => {
            let x = vectorise(f, pr, sa[0], sb[0], pair, ubo)?;
            let y = vectorise(f, pr, sa[1], sb[1], pair, ubo)?;
            /* the late fusion: an fadd of a product is an ffma, the fadd's
             * first source matched first; then an fadd of a negated product
             * is the ffma of the negated first factor */
            let neg_mul = |n: PairId| match pr.nodes[n.ix()] {
                P::Op(Alu::Fneg, [m, ..]) => match pr.nodes[m.ix()] {
                    P::Op(Alu::Fmul, [m0, m1, _]) => Some((m0, m1)),
                    _ => None,
                },
                _ => None,
            };
            /* a scalar's product fused into the pair's sum is the vector
             * `ffma` NIR fuses (`fadd(c, fmul(a, b).xx)`): its constant a
             * pair of the constant (gm2_fsarith_1's `vec3(0.1) + vec3(0.8
             * * d)`, `FMA.v2f16 r1, u8.w0, r1^.h00, 0x2E660000.h11`) */
            let wide = |pr: &mut Pairs, m: PairId, n: PairId| -> Result<PairId, MaliError> {
                match pr.nodes[m.ix()] {
                    P::Leaf(Leaf::Const(c)) if pr.scalar[m.ix()] && pr.scalar[n.ix()] => {
                        pr.push(P::Leaf(Leaf::Const(c & 0xffff | c << 16)), place)
                    }
                    _ => Ok(m),
                }
            };
            /* (a product pair kept apart until after the fusion,
             * [`Fs::unfused`], stays a product: `fadd`) */
            /* (a product the lanes of one loop instruction read is read
             * once, [`loop_used_once`]) */
            let one = |v: Val| f.used_once(v) || loop_used_once(f, v);
            let once = |k: usize| one(sa[k]) && one(sb[k]) && !f.is_unfused(sa[k]) && !f.is_unfused(sb[k]);
            match (pr.nodes[x.ix()], pr.nodes[y.ix()]) {
                (P::Op(Alu::Fmul, [m0, m1, _]), _) if once(0) => {
                    P::Op(Alu::Ffma, [wide(pr, m0, x)?, wide(pr, m1, x)?, y])
                }
                (_, P::Op(Alu::Fmul, [m0, m1, _])) if once(1) => {
                    P::Op(Alu::Ffma, [wide(pr, m0, y)?, wide(pr, m1, y)?, x])
                }
                _ => match (neg_mul(x), neg_mul(y)) {
                    (Some((m0, m1)), _) => {
                        P::Op(Alu::Ffma, [pr.push(P::Op(Alu::Fneg, [m0, PairId::NONE, PairId::NONE]), place)?, m1, y])
                    }
                    (_, Some((m0, m1))) => {
                        P::Op(Alu::Ffma, [pr.push(P::Op(Alu::Fneg, [m0, PairId::NONE, PairId::NONE]), place)?, m1, x])
                    }
                    _ => P::Op(Alu::Fadd, [x, y, PairId::NONE]),
                },
            }
        }
        /* the same of two products (deqp_fclres_k0_mul_vec2_lp's `in0 *=
         * in1` of `v_in0.wy` and `v_in1.yx`: `FMA.v2f16 r1, r1^.h00, r2.h11,
         * 0x0.neg` per lane) */
        (Some((Alu::Fmul, _)), Some((Alu::Fmul, _))) if split_product(f, a, b)? => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* two products of a matrix's halves in two words (its two columns'
         * loads, [`matrix_halves`]) by one value or another computed lane:
         * nir_opt_vectorize shares no source of the two loads, so each
         * product is a lane alone and the word their `vec2`
         * (deqp_fsunif5_mat2_div_float's `u_in0 / u_in1`: `FMA.v2f16 r2,
         * u2.w1.h00, r1.h00, 0x0.neg` and `FMA.v2f16 r1, u2.w0.h00,
         * r1^.h00, 0x0.neg`, then `MKVEC.v2i16 r1, r1^.h0, r2^.h0`;
         * deqp_fsunires_mat2_div_mat2). Beside a varying's lane
         * (deqp_fsunires_mat4_compmult_dyn) Mesa draws other words, so the
         * uniform's refusal stays, unless both products read the same
         * varying lane, that varying not a matrix varying's column: a
         * vector times a matrix is one scalar dot product per lane in Mesa,
         * `FMA.v2f16` of single halves, the columns' lanes then one `MKVEC`
         * (deqp_misc_res3_mul_lowp_vec4_mat4's `v * m`). Two `ffma`s of the
         * same are the same lanes alone */
        (Some((op @ (Alu::Fmul | Alu::Ffma), sa)), Some((o2, sb)))
            if o2 == op
                && (0..2).any(|k| {
                    matrix_halves(f, ubo, sa[k], sb[k])
                        && (sa[1 - k] == sb[1 - k]
                            && f.input_lane(sa[1 - k])
                                .is_some_and(|(l, _)| f.mat_col.checked_shr(u32::from(l)).is_none_or(|m| m & 3 == 0))
                            || op == Alu::Fmul
                                && f.input_lane(sa[1 - k]).is_none()
                                && f.input_lane(sb[1 - k]).is_none())
                }) =>
        {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        (Some((Alu::Fmul, sa)), Some((Alu::Fmul, sb))) => {
            /* one sum of a loop's pass in both lanes beside a factor that
             * differs by lane: a sum of two lanes ([`Fs::loop_vector_sum`]) */
            let side = |pr: &mut Pairs, k: usize| -> Result<PairId, MaliError> {
                let sum = if sa[k] == sb[k] && sa[1 - k] != sb[1 - k] { f.loop_vector_sum(sa[k]) } else { None };
                let Some([p, q]) = sum else { return vectorise(f, pr, sa[k], sb[k], pair, ubo) };
                let x = vectorise(f, pr, p, p, pair, ubo)?;
                let y = vectorise(f, pr, q, q, pair, ubo)?;
                let node = P::Op(Alu::Fadd, [x, y, PairId::NONE]);
                match (0..pr.n).find(|&i| !pr.scalar[i] && pr.nodes[i] == node) {
                    Some(i) => Ok(PairId::new(i)),
                    None => pr.push(node, (f.key(sa[k]), pair)),
                }
            };
            let x = side(pr, 0)?;
            let y = side(pr, 1)?;
            divided_pair(f, pr, sa, sb, x, y)?;
            P::Op(Alu::Fmul, [x, y, PairId::NONE])
        }
        /* a `min` or `max` whose two lanes read varying lanes of different
         * conversions: each one lane, the word their `vec2`
         * ([`split_minmax`]) */
        (Some((Alu::Fmax | Alu::Fmin, _)), Some(_)) if split_minmax(f, a, b)? => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        /* `max` / `min` of a pair and a constant pair (gm2_fsmisc_3); the
         * bound is the walk's constant ([`walk_nodes`]) */
        /* two `min`s or `max`es of which one is paired with a third
         * ([`mates`]): each its own lane, the paired one a half of its
         * pair's operation, and the word their `vec2`
         * (deqp_opform_clamp_vec3_float's `max` of x beside y, which z
         * pairs: `FMAX.v2f16 r1, r1^, r0.h00` of y and z, `FMAX.v2f16 r0,
         * r2^.h00, r0^.h00` of x, then `MKVEC.v2i16 r0, r0^.h0, r1.h0`) */
        (Some((Alu::Fmax | Alu::Fmin, _)), Some(_)) if mated_apart(pr, a, b) => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let y = lane_tree(f, pr, b, pair, ubo)?;
            P::Leaf(Leaf::Pack { x, y })
        }
        (Some((op @ (Alu::Fmax | Alu::Fmin), sa)), Some((o2, sb))) if o2 == op => {
            let x = vectorise(f, pr, sa[0], sb[0], pair, ubo)?;
            let y = vectorise(f, pr, sa[1], sb[1], pair, ubo)?;
            /* the bound a constant pair, or one varying lane in both
             * halves (the same reference's scalar bounds, `r0.h00`) */
            if !matches!(pr.form(y), Form::Const | Form::Splat) {
                return Err(MaliError::FsOperandForm);
            }
            P::Op(op, [x, y, PairId::NONE])
        }
        (Some((op @ Alu::Fclamp(clamp::ZERO_ONE), sa)), Some((o2, sb))) if o2 == op => {
            P::Op(op, [vectorise(f, pr, sa[0], sb[0], pair, ubo)?, PairId::NONE, PairId::NONE])
        }
        /* two lanes of `floor`: NIR's `ffloor` of the pair of their
         * operands, one `FROUND.v2f16.rtn` (gm2_terrarith_1's `16x2 %10 =
         * ffloor %8`, gm2_terrarith_2, _8; docs/notes/mali-fs-arith.md 5.3
         * rule 1). Of two varying lanes (gm2_terrarith_5) Mesa's words
         * around it are others: left refused */
        (Some((Alu::Ffloor, sa)), Some((Alu::Ffloor, sb)))
            if mod_floor::floor_operand(f, sa[0]) && mod_floor::floor_operand(f, sb[0]) =>
        {
            let x = vectorise(f, pr, sa[0], sb[0], pair, ubo)?;
            /* read again, it is the one operation it is in NIR
             * ([`mod_floor::made`]) */
            if let Some(v) = mod_floor::made(pr, x, place) {
                return Ok(v);
            }
            P::Op(Alu::Ffloor, [x, PairId::NONE, PairId::NONE])
        }
        /* the front end's `ffma` (`mix`): its three sources in order */
        (Some((Alu::Ffma, sa)), Some((Alu::Ffma, sb))) => {
            let x = vectorise(f, pr, sa[0], sb[0], pair, ubo)?;
            let y = vectorise(f, pr, sa[1], sb[1], pair, ubo)?;
            divided_pair(f, pr, sa, sb, x, y)?;
            let z = vectorise(f, pr, sa[2], sb[2], pair, ubo)?;
            P::Op(Alu::Ffma, [x, y, z])
        }
        /* the `fneg` of `fmul(fneg(a), b)`'s rule (:2387) stands after
         * every lane's product of the instruction ([`late_neg`]) */
        (Some((Alu::Fneg, sa)), Some((Alu::Fneg, sb))) if late_neg(f, a) && late_neg(f, b) => {
            let x = vectorise(f, pr, sa[0], sb[0], pair, ubo)?;
            return pr.push(P::Op(Alu::Fneg, [x, PairId::NONE, PairId::NONE]), (place.0, place.1 + 2));
        }
        (Some((op @ (Alu::Fneg | Alu::Fabs), sa)), Some((o2, sb))) if o2 == op => {
            P::Op(op, [vectorise(f, pr, sa[0], sb[0], pair, ubo)?, PairId::NONE, PairId::NONE])
        }
        /* the narrowed position: x and y in order (prec_84's `vec4(x / 64.0,
         * y / 64.0, ..)`); any other pairing of its lanes has no reference */
        _ if f.frag16_lane(a).is_some() || f.frag16_lane(b).is_some() => match (f.frag16_lane(a), f.frag16_lane(b)) {
            (Some(0), Some(1)) => P::Leaf(Leaf::Frag),
            _ => return Err(MaliError::FragCoordMediump),
        },
        /* a look-up's result in its own pairs, in order, or swapped (an
         * output word only, [`select`]) */
        _ if f.texel(a).is_some() || f.texel(b).is_some() => match (f.texel(a), f.texel(b)) {
            (Some((t, i)), Some((u, j))) if t == u && i % 2 == 0 && j == i + 1 => P::Leaf(Leaf::Tex(t as u8, i / 2)),
            (Some((t, i)), Some((u, j))) if t == u && j % 2 == 0 && i == j + 1 && f.tex_f16(t) => {
                P::Leaf(Leaf::TexSwapped(t as u8, j / 2))
            }
            /* two texels of one fp16 look-up from its two words, one a
             * first half and one a second: each a lane alone, the word
             * their `vec2` (deqp_newtext_texlanes_tex44's `texture2D(a,
             * b).qspt`: `MKVEC.v2i16 r2, r1.h1, r0.h0` and `MKVEC.v2i16 r1,
             * r1^.h0, r0^.h1`; texlanes_tex55's `.sqtp`). Two first or two
             * second halves (`.xzyw`), one texel twice and a texel beside
             * a lane that is none have no reference */
            (Some((t, i)), Some((u, j))) if t == u && f.tex_f16(t) && i / 2 != j / 2 && i % 2 != j % 2 => {
                let x = lane_tree(f, pr, a, pair, ubo)?;
                let y = lane_tree(f, pr, b, pair, ubo)?;
                P::Leaf(Leaf::Pack { x, y })
            }
            (Some((t, _)), None) if f.tex_f16(t) && f.int_uniform_float(b).is_some() => {
                let x = lane_tree(f, pr, a, pair, ubo)?;
                let y = lane_tree(f, pr, b, pair, ubo)?;
                P::Leaf(Leaf::Pack { x, y })
            }
            _ => return Err(MaliError::TexLanes),
        },
        /* the indexed element's words in their own pairs, in order (a lane
         * alone or swapped has no reference) */
        _ if f.ubo_lane(a).is_some() || f.ubo_lane(b).is_some() => match (f.ubo_lane(a), f.ubo_lane(b)) {
            (Some(i), Some(j)) if i % 2 == 0 && j == i + 1 => P::Leaf(Leaf::Ubo(i / 2)),
            _ => return Err(MaliError::FsUniform),
        },
        _ => match (f.input_lane(a), f.input_lane(b), a, b) {
            /* a pair one lane of which the colour never reads (no slot,
             * [`placed`]; deqp_irindex_mat4_pair_unread's column 2 read at
             * `z, w, x`): the live lane converted alone in both halves */
            (Some((v, i)), Some((w, j)), ..) if placed(f, v, i) != placed(f, w, j) => {
                let (loc, c) = if placed(f, v, i) { (v, i) } else { (w, j) };
                let (k, c) = index(f, loc, c)?;
                P::Leaf(Leaf::Splat { k, c })
            }
            (Some((v, i)), Some((w, j)), ..) if index(f, v, i)?.0 == index(f, w, j)?.0 => {
                let ((k, i), (_, j)) = (index(f, v, i)?, index(f, w, j)?);
                let comps = f.varyings[k as usize].comps;
                if i % 2 == 0 && j == i + 1 {
                    P::Leaf(Leaf::Half { k, h: i / 2, swz: Swz::H01 })
                } else if j % 2 == 0 && i == j + 1 {
                    P::Leaf(Leaf::Half { k, h: j / 2, swz: Swz::H10 })
                } else if i == j && comps > 1 && pair_read(f, k, i) {
                    /* one lane in both of a pair the trees convert whole:
                     * its half (gm2_fsarith_1's `n.y` of `nm * vec4(n,
                     * 1.0)`, `FMA.v2f16 r2, u2.w0, r0.h11, u2.w1`) */
                    P::Leaf(Leaf::Half { k, h: i / 2, swz: if i % 2 == 0 { Swz::H00 } else { Swz::H11 } })
                } else if i == j {
                    /* converted alone (`n.z`: `FADD.f32 r1.h0, r2^, 0x0.neg`,
                     * then `.. u7.w0, r1.h00, r2^`) */
                    P::Leaf(Leaf::Splat { k, c: i })
                } else if i / 2 != j / 2 && f.varyings[k as usize].whole {
                    /* two lanes of a load the link keeps whole (78's packed
                     * matrix); a swizzle of a compacted load has no
                     * reference */
                    P::Leaf(Leaf::Lanes { k, c: i, e: k, d: j })
                } else if i % 2 == 1
                    && j == i + 1
                    && v == w
                    && !f.prec.highp
                    && f.var_comps.get(v as usize).is_some_and(|&n| n >= 3)
                    && f.prec.other >> (f.mat_base(v) & 31) & 1 == 0
                    && packed_whole(f, v)
                {
                    /* a mediump vec3's two lanes the link packed from an
                     * odd lane of one load: the high half of one pair
                     * conversion and the low half of the next
                     * (gm2_vload_6's v_v.xy in slot 2's lanes 1 and 2:
                     * `MKVEC.v2i16 r3, r3^.h1, r2.h0`;
                     * docs/notes/mali-varying-load.md) */
                    P::Leaf(Leaf::Lanes { k, c: i, e: k, d: j })
                } else if i / 2 != j / 2
                    && v == w
                    && f.colour.is_some_and(|c| {
                        (a, b) == (c[2], c[3])
                            && f.input_lane(c[0]).and_then(|(v0, i0)| index(f, v0, i0).ok()) == Some((k, j))
                    })
                    && f.lane_of.get(v as usize).is_some_and(|l| l[0].is_some() && l[0] == l[3])
                {
                    /* the varying's own lanes as the colour, its w the lane
                     * the link merged with x (the vertex shader stores one
                     * value in both, `nir_opt_varyings`' deduplication): z
                     * converted alone, and x the low half of the pair (x, y)
                     * the colour's first word converts
                     * (deqp_fclane_varying_merged: `V2F32_TO_V2F16 r0, r0^,
                     * r1^`, `FADD.f32 r1.h0, r2^, 0x0.neg`, then `MKVEC.v2i16
                     * r1, r1^.h0, r0.h0`). Another swizzle of a compacted
                     * load has no reference */
                    let x = lone_node(pr, P::Leaf(Leaf::Splat { k, c: i }), place)?;
                    let half = Leaf::Half { k, h: j / 2, swz: if j % 2 == 0 { Swz::H00 } else { Swz::H11 } };
                    let y = lone_node(pr, P::Leaf(half), place)?;
                    P::Leaf(Leaf::Pack { x, y })
                } else if f.colour.is_some_and(|c| (a, b) == (c[0], c[1])) && column_firsts(f) == Some((k, i, j)) {
                    /* the first lanes of a `mat2` varying's two columns
                     * beside the sum of their second lanes
                     * ([`column_firsts`]): the word is the `vec2` of the
                     * high halves of the columns' two conversions, which
                     * stand odd lane low ([`conversion_order`];
                     * deqp_fclane3_mat_unary_addition_dynamic_lowp_mat2:
                     * `MKVEC.v2i16 r0, r0^.h1, r1^.h1`) */
                    P::Leaf(Leaf::Lanes { k, c: i, e: k, d: j })
                } else if i / 2 != j / 2 && v != w && f.zero_kept.iter().any(|&m| m != 0) {
                    /* two varyings' lanes in two words of one compacted
                     * load, beside a lane the walk folded from a product by
                     * ±0.0 whose varying the load keeps ([`Fs::zero_kept`]):
                     * the `vec2` of the halves of the two words' conversions
                     * (random.basic_expression.fragment.49's `vec2(e, d)`
                     * of the load of `g, d, e, f`: Mesa's `MKVEC.v2i16 r1,
                     * r2.h0, r0.h0`, link_varyread_bx49) */
                    P::Leaf(Leaf::Lanes { k, c: i, e: k, d: j })
                } else if halfswap::colour_lanes(f, a, b, (k, i, j)) {
                    P::Leaf(Leaf::Lanes { k, c: i, e: k, d: j })
                } else {
                    return Err(MaliError::ColourForm);
                }
            }
            /* an aligned pair of one varying's components, in order, that
             * the link's packing put in two slots (a mat3's column 1 at
             * slot 0's w and slot 1's x): nir_opt_vectorize paired them on
             * the varying's one `f2f16` before the compaction, so the
             * operand is their `vec2` across the two conversions
             * (deqp_constop_matrix_preinc_mediump_mat3_fs: `MKVEC.v2i16
             * r1, r1^.h1, r2.h0`, then `FADD_IMM.v2f16 r1, r1^,
             * #0x3C003C00`) */
            (Some((v, i)), Some((w, j)), ..)
                if v == w
                    && i % 2 == 0
                    && j == i + 1
                    && !f.prec.highp
                    && (v as usize) < MAX_VARYINGS
                    && f.prec.other >> (f.mat_base(v) & 31) & 1 == 0 =>
            {
                let ((k, i), (e, j)) = (index(f, v, i)?, index(f, w, j)?);
                P::Leaf(Leaf::Lanes { k, c: i, e, d: j })
            }
            /* the same of two loads the link keeps whole: 78's fragment
             * shader alone, where `v_after.z` is read too and the packed
             * matrix's lanes fall in two slots (its shader object's
             * record; the program's is compiled with the vertex shader's
             * constant lane, one load) */
            (Some((v, i)), Some((w, j)), ..)
                if f.varyings[index(f, v, i)?.0 as usize].whole && f.varyings[index(f, w, j)?.0 as usize].whole =>
            {
                let ((k, i), (e, j)) = (index(f, v, i)?, index(f, w, j)?);
                P::Leaf(Leaf::Lanes { k, c: i, e, d: j })
            }
            /* the varying's own lanes as the colour, the second word a lane
             * of the first word's pair again and the constant alpha (the
             * vertex shader stores one value in two lanes, which the link
             * merges, and a constant the link propagates): the lane is
             * the half of the pair's conversion, not converted alone
             * again (deqp_fclres_link_conv_random's `v_color = vec4(b, a,
             * float(a), 1.0)`: `V2F32_TO_V2F16 r0, r0^, r1^`, ATEST, then
             * `MKVEC.v2i16 r1, r0.h1, u2.w0.h0`). Another reader of the
             * lane keeps the refusal of [`select`]'s conversion forms */
            (Some((v, i)), None, _, Val::Const(c))
                if !f.prec.highp
                    && (v as usize) < MAX_VARYINGS
                    && f.alu_of(a).is_none()
                    && index(f, v, i)?.1 < 2
                    && f.colour.is_some_and(|w| {
                        (a, b) == (w[2], w[3])
                            && f.alu_of(w[0]).is_none()
                            && f.alu_of(w[1]).is_none()
                            && [w[0], w[1]].iter().enumerate().all(|(l, &x)| {
                                f.input_lane(x).and_then(|(p, j)| index(f, p, j).ok())
                                    == index(f, v, i).ok().map(|(k, _)| (k, l as u8))
                            })
                    }) =>
            {
                let half = f16(c)?;
                let (k, c) = index(f, v, i)?;
                let x = lone_node(
                    pr,
                    P::Leaf(Leaf::Half { k, h: 0, swz: if c == 0 { Swz::H00 } else { Swz::H11 } }),
                    place,
                )?;
                P::Leaf(Leaf::Lane { x, half, first: false })
            }
            (Some((v, i)), None, _, Val::Const(c)) => {
                let half = f16(c)?;
                /* `MKVEC.v2i16 x, #0` is `U16_TO_U32 x` (bi_lower_mkvec_swz.c:256-257,
                 * opt.rs `lower_mkvec_swz`), drawn as a word of the colour
                 * (deqp_colourpair_default_attrib's `U16_TO_U32 r0, r0.h0`),
                 * and as an operation's operand, the word the operation
                 * reads (deqp_mixcol_lz_scale's `color * 0.5 + 0.5`) */
                let (k, c) = index(f, v, i)?;
                P::Leaf(Leaf::Mk { k, c, half, first: false })
            }
            (None, None, Val::Const(x), Val::Const(y)) => P::Leaf(Leaf::Const(const_word(x, y)?)),
            /* a word of the fp16 uniform block (Mesa's fp16 block, two
             * components a word, sel_u_color): a uniform's own aligned pair
             * of components, or one component in both lanes (a float
             * uniform's `.h00`, vtl_fs's `u_pick`); any other read of it has
             * no reference */
            _ => match (f.uniform_dword(a), f.uniform_dword(b), a, b) {
                (Some(d), Some(e), ..) => {
                    let (w, half, base) = ubo.half(d).ok_or(MaliError::FsUniform)?;
                    let swz = if d == e {
                        if half == 0 {
                            Swz::H00
                        } else {
                            Swz::H11
                        }
                    } else if half == 0 && ubo.half(e) == Some((w, 1, base)) {
                        Swz::H01
                    } else {
                        /* two components in halves of two different words
                         * (two mediump float uniforms, each its own word):
                         * one `MKVEC.v2i16` of the two FAU halves
                         * (deqp_unif2_fs_other's `MKVEC.v2i16 r1, u2.w0.h0,
                         * u2.w1.h0` of `vec2(d, e)`) */
                        let (v, hv, bv) = ubo.half(e).ok_or(MaliError::FsUniform)?;
                        /* each a one-component load (a float, or a float
                         * array's element); a matrix's or a vector's lanes
                         * across two words have no reference */
                        if v == w || ubo.row_comps(d) != Some(1) || ubo.row_comps(e) != Some(1) {
                            return Err(MaliError::FsUniform);
                        }
                        let leaf = |w: u16, h: u8, base: u16| Leaf::Uniform {
                            base,
                            comp: (w - base) as u8,
                            swz: if h == 0 { Swz::H00 } else { Swz::H11 },
                        };
                        let x = lone_node(pr, P::Leaf(leaf(w, half, base)), place)?;
                        let y = lone_node(pr, P::Leaf(leaf(v, hv, bv)), place)?;
                        return pr.push(P::Leaf(Leaf::Pack { x, y }), place);
                    };
                    P::Leaf(Leaf::Uniform { base, comp: (w - base) as u8, swz })
                }
                /* a constant, then a uniform's component, as a word of the
                 * colour: `MKVEC.v2i16 <constant>.h0, u.h0`
                 * (deqp_colourpair_rnd_fs_uniform_tz_ck's `vec2(1.0, a)`:
                 * `MOV.i32 r1, u2.w0`, `MKVEC.v2i16 r1, u3.w1.h0, r1^.h0`),
                 * the colour's first word as its second
                 * (deqp_fsunif4_s9_conv_fs_94's `vec4(bool(c), a, b, a)`:
                 * `MKVEC.v2i16 r0, 0x0.h0, u2.w0.h0`, then `MKVEC.v2i16 r1,
                 * u2.w1.h0, u2.w0.h0`) */
                (None, Some(_), Val::Const(c), _) if colour_word(f, a, b) => {
                    let half = f16(c)?;
                    let x = lane_tree(f, pr, b, pair, ubo)?;
                    P::Leaf(Leaf::Lane { x, half, first: true })
                }
                /* one half of the block beside a varying's or a computed
                 * lane, as a word of the colour: the half read in place,
                 * `MKVEC.v2i16 <lane>.h0, uN.wM.hX` in either order, and
                 * ATEST reads the uniform's half there too
                 * (deqp_unifmp_interaction_16's `MKVEC.v2i16 r0, u2.w0.h0,
                 * r1^.h0` and `MKVEC.v2i16 r2, r0^.h0, u2.w0.h0`,
                 * deqp_misc2_invariant_cse's `MKVEC.v2i16 r2, r0^.h0,
                 * u2.w1.h1`); beside a constant, or as an operation's
                 * operand, no reference draws it as this */
                (Some(_), None, _, o) | (None, Some(_), o, _)
                    if !matches!(o, Val::Const(_))
                        && f.colour.is_some_and(|w| (a, b) == (w[0], w[1]) || (a, b) == (w[2], w[3])) =>
                {
                    let x = lane_tree(f, pr, a, pair, ubo)?;
                    let y = lane_tree(f, pr, b, pair, ubo)?;
                    P::Leaf(Leaf::Pack { x, y })
                }
                /* one half of the block beside a constant, as an operation's
                 * operand: the half read in place and the constant's half,
                 * in the operand's lane order, `MKVEC.v2i16 uN.wM.h0,
                 * <constant>.h0` (deqp_fsunires_inter_75's `MKVEC.v2i16 r0,
                 * u2.w0.h0, u2.w1.h0` of `vec2(r, 3.0)`, the constant a
                 * pushed word; deqp_fsunires_rsg_tex65's `MOV.i32 r0,
                 * u3.w0`, `MKVEC.v2i16 r0, u2.w0.h0, r0^.h0`, the constant's
                 * word in another slot than the half) or `MKVEC.v2i16
                 * <constant>.h0, uN.wM.h0` (deqp_fsunires_inter_9's
                 * `MKVEC.v2i16 r0, 0x0.h0, u2.w0.h0`, a zero inline) */
                (None, Some(_), Val::Const(c), _) if !colour_word(f, a, b) => {
                    let half = f16(c)?;
                    let x = lane_tree(f, pr, b, pair, ubo)?;
                    let v = pr.push(P::Leaf(Leaf::Lane { x, half, first: true }), place)?;
                    pr.half_const[v.ix()] = true;
                    return Ok(v);
                }
                (Some(_), None, _, Val::Const(c)) if !colour_word(f, a, b) => {
                    let half = f16(c)?;
                    let x = lane_tree(f, pr, a, pair, ubo)?;
                    let leaf = if half == 0 { Leaf::Zext(x) } else { Leaf::Lane { x, half, first: false } };
                    let v = pr.push(P::Leaf(leaf), place)?;
                    pr.half_const[v.ix()] = true;
                    return Ok(v);
                }
                /* a uniform's component, then 0.0, as the colour's first
                 * word: `MKVEC.v2i16 u.h0, #0`, which bi_lower_mkvec_swz
                 * makes `U16_TO_U32` of the half read in place
                 * (deqp_fsunires_inter_64's `vec4(c, float(false), b,
                 * int(a))`: `U16_TO_U32 r0, u2.w0.h0`). Another constant
                 * after the half, or the colour's second word (whose high
                 * half ATEST reads), has no reference */
                (Some(_), None, _, Val::Const(c))
                    if f.colour.is_some_and(|w| (a, b) == (w[0], w[1])) && f16(c)? == 0 =>
                {
                    P::Leaf(Leaf::Zext(lane_tree(f, pr, a, pair, ubo)?))
                }
                /* a uniform's component, then another constant, as the
                 * colour's first word: `MKVEC.v2i16 u.h0, <constant>.h0`,
                 * the constant a pushed word (deqp_unitype4_fs_other's
                 * `vec4(float(a), c - float(b), a, 0.5 * float(a))`, `c -
                 * b` the 1.0 the link folds: `MKVEC.v2i16 r1, u2.w0.h0,
                 * u2.w1.h0`). The colour's second word has no reference */
                (Some(_), None, _, Val::Const(c)) if f.colour.is_some_and(|w| (a, b) == (w[0], w[1])) => {
                    let half = f16(c)?;
                    let x = lane_tree(f, pr, a, pair, ubo)?;
                    P::Leaf(Leaf::Lane { x, half, first: false })
                }
                /* one half of the block beside a varying's or a computed
                 * lane, as an operation's operand: the same `vec2`, the
                 * half read in place (deqp_fsunires_rsg_expr12's `vec4(float(e),
                 * c, ..) * vec4(c, b, ..)`: `MKVEC.v2i16 r1, u2.w0.h0,
                 * r0.h0`, then `FMA.v2f16 r0, r1^, r0^, 0x0.neg`), marked
                 * for [`select`], which takes it only where a reference
                 * draws it ([`Pairs::half_lane`]). A lane no tree makes
                 * keeps the uniform's refusal */
                (Some(_), None, _, o) | (None, Some(_), o, _)
                    if !matches!(o, Val::Const(_)) && !colour_word(f, a, b) =>
                {
                    let form = |e: MaliError| if e == MaliError::ColourForm { MaliError::FsUniform } else { e };
                    let x = lane_tree(f, pr, a, pair, ubo).map_err(form)?;
                    let y = lane_tree(f, pr, b, pair, ubo).map_err(form)?;
                    let v = pr.push(P::Leaf(Leaf::Pack { x, y }), place)?;
                    pr.half_lane[v.ix()] = true;
                    return Ok(v);
                }
                (Some(_), ..) | (_, Some(_), ..) => return Err(MaliError::FsUniform),
                /* a constant, then a load's lane: the constant is the low
                 * half (deqp_colourpair_ck_lane_highpcolour), as a word of
                 * the colour and as an operation's operand
                 * (deqp_colourpair_rnd_fs_ck_product's `MKVEC.v2i16 r3,
                 * u2.w0.h0, r0.h0` read by the `FMA.v2f16`) */
                (None, None, Val::Const(c), _) if f.input_lane(b).is_some() => {
                    let half = f16(c)?;
                    let Some((v, i)) = f.input_lane(b) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    let (k, c) = index(f, v, i)?;
                    P::Leaf(Leaf::Mk { k, c, half, first: true })
                }
                /* a constant, then one lane of a vector negation (the walk's
                 * `K - v` is `fadd(K, fneg(v))`, a constant lane of `v`
                 * folded): NIR's `fneg(vec2(c, x))`, the `vec2` made first
                 * and the negation a source modifier of its reader
                 * (deqp_fclres_kneg_random's `vec4(e, h, g, g) - vec4(1.5, f,
                 * e, d)`: `MKVEC.v2i16 r0, u3.w0.h0, r0^.h0`, then `FADD.v2f16
                 * r0, u4.w0, r0^.neg`) */
                (None, None, Val::Const(c), Val::Lane(n, _))
                    if f.is_vector_node(n) && matches!(f.alu_of(b), Some((Alu::Fneg, _))) =>
                {
                    let Some((_, [x, ..])) = f.alu_of(b) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    let half = f16(c ^ 0x8000_0000)?;
                    let x = lane_tree(f, pr, x, pair, ubo)?;
                    /* the negation stands where the lane's does */
                    let at = (f.key(b), pair);
                    let v = pr.push(P::Leaf(Leaf::Lane { x, half, first: true }), at)?;
                    return pr.push(P::Op(Alu::Fneg, [v, PairId::NONE, PairId::NONE]), at);
                }
                /* `exp2` beside a constant (F-KBUILTIN): of a varying's lane,
                 * the expansion on the load's fp32 word narrowed alone
                 * ([`exp2_lane`]), else `exp`'s tree; then the word with the
                 * constant's half, where a reference draws it: a constant
                 * first in a colour word, `MKVEC.v2i16 0x0.h0, x.h0`
                 * (deqp_c1_fkbuiltin_exp2_mediump_vec2's first word), the
                 * lane first in the colour's second word, `MKVEC.v2i16 x.h0,
                 * u.h0` (its second, `1.0` a pushed word), or the lane beside
                 * 0.0, `U16_TO_U32 x.h0` (deqp_fclane3_rnd_exp2_mediump_float's
                 * colour, deqp_c1_fkbuiltin_exp_mediump_float's operand). The
                 * lane before another constant in the first word
                 * (tests/mali_fs_arith.rs) has no reference */
                (None, None, Val::Const(c), _) | (None, None, _, Val::Const(c))
                    if (exp2_of_lane(f, b) && colour_word(f, a, b))
                        || (exp2_of_lane(f, a) || exp_of_lane(f, a)) && f16(c)? == 0
                        || exp2_of_lane(f, a) && f.colour.is_some_and(|w| (a, b) == (w[2], w[3])) =>
                {
                    let half = f16(c)?;
                    let first = matches!(a, Val::Const(_));
                    let v = if first { b } else { a };
                    let x = if exp2_of_lane(f, v) {
                        exp2_lane(f, pr, v, (f.key(v), pair))?
                    } else {
                        lane_tree(f, pr, v, pair, ubo)?
                    };
                    match (first, half) {
                        (false, 0) => P::Leaf(Leaf::Zext(x)),
                        _ => P::Leaf(Leaf::Lane { x, half, first }),
                    }
                }
                /* a lane of `clamp(vec2, float, float)` beside a constant
                 * ([`clamp_paired`]): Mesa's one `FMIN.v2f16` of the clamp's
                 * two lanes, the word its half and the constant's
                 * (deqp_highpfs_pt_clamp_vec2_float_float: `FMIN.v2f16 r0,
                 * r0^, r1^.h00`, then `MKVEC.v2i16 r1, r0.h1, u2.w0.h0` and
                 * `MKVEC.v2i16 r0, 0x0.h0, r0^.h0`) */
                (None, None, Val::Const(c), _) | (None, None, _, Val::Const(c))
                    if clamp_paired(f, a) == Some(true) || clamp_paired(f, b) == Some(true) =>
                {
                    let half = f16(c)?;
                    let first = matches!(a, Val::Const(_));
                    let v = if first { b } else { a };
                    let Val::Lane(n, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    let lanes =
                        f.ir_vals.get(f.origin[n as usize] as usize).ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let i = lanes.iter().position(|&x| x == v).ok_or(MaliError::ColourForm)?;
                    /* the other lane's word ([`lane_word`]'s lane beside a
                     * constant) reads the other half: the two are mates */
                    let (Val::Lane(lo, 0), Val::Lane(hi, 0)) = (lanes[i & !1], lanes[i | 1]) else {
                        return Err(MaliError::ColourForm);
                    };
                    pr.mate[lo as usize] = Some((lo, hi));
                    pr.mate[hi as usize] = Some((lo, hi));
                    let x = lane_tree(f, pr, v, pair, ubo)?;
                    match (first, half) {
                        (false, 0) => P::Leaf(Leaf::Zext(x)),
                        _ => P::Leaf(Leaf::Lane { x, half, first }),
                    }
                }
                /* a constant, then a computed lane, as an operation's operand:
                 * the lane alone and the constant first, `MKVEC.v2i16
                 * <constant>.h0, x.h0` (dEQP's operator colour `color.yz =
                 * res` under `color * scale + bias`: deqp_fclres_k0_sub_vec2_mp's
                 * `FADD.v2f16 r1, r1^.h00, r2.neg.h11`, `MKVEC.v2i16 r1,
                 * 0x0.h0, r1^.h0`, then `FMA.v2f16 r1, r1^, 0x34000000.h11,
                 * 0x38000000.h11`) */
                (None, None, Val::Const(c), _) if const_then_lane(f, b) => {
                    let half = f16(c)?;
                    let x = lane_tree(f, pr, b, pair, ubo)?;
                    P::Leaf(Leaf::Lane { x, half, first: true })
                }
                _ => return Err(MaliError::ColourForm),
            },
        },
    };
    let v = pr.push(p, place)?;
    pr.org[v.ix()] = column_origin(f, a);
    Ok(v)
}

/// `x` and `y` are the two lanes of one pair of a computed fp16 sum or
/// product, the operands of a vector `sin` or `cos`: widened, expanded and
/// narrowed as two uniform halves are ([`Pairs::transc_pair`];
/// deqp_fstransc_sin_computed's `sin(a * b)`: `FMA.v2f16 r0, r0^, u2.w0,
/// 0x0.neg`, `F16_TO_F32 r2, r0.h0`, `F16_TO_F32 r0, r0^.h1`, both
/// expansions, then `V2F32_TO_V2F16 r0, r2^, r0^`; `exp2(b + a)`'s
/// `FMA_RSCALE.f32` a lane, deqp_fstransc_exp2_computed). The sum's or
/// product's operands are leaves (a varying's or a uniform's lanes): a
/// lane of another operation (a phi, a transcendental's result) or of a
/// deeper tree (`exp(c - vec4(-4.0, b, a, -4.0))`'s difference, whose
/// constant pair Mesa draws in another form) has no reference.
fn transc_operands16(f: &Fs<'_>, x: Val, y: Val) -> bool {
    let sum = |v: Val| {
        f.is_f16(v)
            && matches!(f.alu_of(v), Some((Alu::Fadd | Alu::Fmul, [p, q, _]))
                if f.alu_of(p).is_none() && f.alu_of(q).is_none())
    };
    matches!((x, y), (Val::Lane(m, 0), Val::Lane(n, 0)) if m != n && f.origin[m as usize] == f.origin[n as usize])
        && sum(x)
        && sum(y)
}

/// Lane `v` is `exp` of a varying's lane, `exp2(x * log2(e))`
/// (deqp_c1_fkbuiltin_exp_mediump_float); not `pow`'s `exp2(log2(x) *
/// y)` (fsvec_pow_mediump).
fn exp_of_lane(f: &Fs<'_>, v: Val) -> bool {
    let Some((Alu::Fexp2, [p, ..])) = f.alu_of(v) else { return false };
    let lane = |x: Val| f.alu_of(x).is_none() && f.varying_lane(x);
    matches!(f.alu_of(p), Some((Alu::Fmul, [x, y, _]))
        if lane(x) && matches!(y, Val::Const(_)) || lane(y) && matches!(x, Val::Const(_)))
}

/// Lane `v` is `exp2` of a varying's lane (F-KBUILTIN's lone `exp2`).
fn exp2_of_lane(f: &Fs<'_>, v: Val) -> bool {
    let varying = |x: Val| f.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
    matches!(f.alu_of(v), Some((Alu::Fexp2, [x, ..])) if varying(x))
}

/// [`exp2_of_lane`]'s lane alone: `bi_fexp_32` of the load's fp32 word
/// ([`Leaf::RawLane`]), the narrowing its reader's.
fn exp2_lane(f: &Fs<'_>, pr: &mut Pairs, v: Val, place: (u32, u8)) -> Result<PairId, MaliError> {
    let Some((Alu::Fexp2, [x, ..])) = f.alu_of(v) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let (loc, i) = f.input_lane(x).ok_or(MaliError::Defect(Defect::IrIndex))?;
    let (k, c) = index(f, loc, i)?;
    let raw = lone_node(pr, P::Leaf(Leaf::RawLane { k, c }), place)?;
    lone_node(pr, P::Op(Alu::Fexp2, [raw, PairId::NONE, PairId::NONE]), place)
}

/// Lanes `a` and `b` are two `dot(v, v)` chains of two scalar IR
/// instructions ([`super::instr_float::non_negative`]), neither a lane of
/// a vector operation (a `dot` of three or four lanes is one instruction's
/// chain, [`dot_chain`]) nor paired by [`mates`].
fn square_sums(f: &Fs<'_>, pr: &Pairs, a: Val, b: Val) -> bool {
    let lone = |v: Val| {
        matches!(v, Val::Lane(n, 0) if f.nir.nodes[n as usize].bits == 16
            && (!f.is_vector_node(n) || dot_chain(f, n))
            && pr.mate.get(n as usize).copied().flatten().is_none())
    };
    matches!((a, b), (Val::Lane(m, 0), Val::Lane(n, 0)) if f.origin[m as usize] != f.origin[n as usize])
        && matches!(f.alu_of(a), Some((Alu::Ffma, _)))
        && matches!(f.alu_of(b), Some((Alu::Ffma, _)))
        && lone(a)
        && lone(b)
        && super::instr_float::non_negative(f, a, 4)
        && super::instr_float::non_negative(f, b, 4)
}

/// `a` and `b` are lanes `2i` and `2i + 1` of one vector `fneg`
/// instruction, `a` its node, one of two or more
/// ([`Fs::is_vector_node`]), and `b` a constant the walk folded the
/// negation into: Mesa's `nir_lower_alu_width` leaves that pair one
/// `fneg` of a `vec2` ([`vectorise`]). Taken only where the negation's
/// one reader is a sum whose first operand is a varying's lane as loaded
/// (deqp_fsopform_two_rnd_tex112's `l - vec4(k, 2.0, c, j)`), the one
/// reader the gate admits the negated `vec2` under (selection.rs
/// `pair_minus_mk`). Subtracted from a constant
/// (deqp_fsopform_reg_rnd_exp60's `b - vec4(e, 8.0, d, 6.5)`) or from a
/// computed value (deqp_fsopform_reg_rnd_sconv24's `x * f - vec4(e, 5.5,
/// d, 2.0)`) Mesa keeps the `vec2` too, but the gate admits it in no such
/// sum: each lane is negated alone (the arm after [`vectorise`]'s), the
/// words before e23d15bcc, other than Mesa's and no refusal (the shader NIR
/// path draws Mesa's).
fn negated_lane_const(f: &Fs<'_>, a: Val, b: Val) -> bool {
    let (Val::Lane(n, _), Val::Const(_)) = (a, b) else { return false };
    if !f.is_vector_node(n) {
        return false;
    }
    let mut readers = f.nir.nodes[..f.nir.n].iter().filter(|nd| nd.src.contains(&a));
    let sum_of_varying =
        |nd: &NirNode| matches!(nd.kind, Kind::Alu(Alu::Fadd)) && nd.src[1] == a && f.input_lane(nd.src[0]).is_some();
    if !(readers.next().is_some_and(sum_of_varying) && readers.next().is_none()) {
        return false;
    }
    let o = f.origin[n as usize] as usize;
    let (Some(lanes), Some(&w)) = (f.ir_vals.get(o), f.ir_comps.get(o)) else { return false };
    let w = usize::from(w).min(4);
    (0..w / 2).any(|i| (lanes[2 * i], lanes[2 * i + 1]) == (a, b))
}
