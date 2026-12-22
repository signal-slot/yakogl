// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The mediump selection ([`select`]).

use super::*;

/// The fragment program of `f` ([`walk`], [`layout`]) into `p`: the loads
/// and conversions where their first reads stand, the look-up and the
/// run-time indexed read where their IR instructions do, each two-lane
/// operation where its IR operation stands (pair 0, then pair 1), every
/// fneg and fabs as `FABSNEG`, then ATEST and BLEND. `ubo` is the fp16
/// block's layout ([`UboLayout::fs16`]).
pub fn select(p: &mut Prog<'_>, f: &mut Fs<'_>, ubo: &UboLayout, scratch: &Arena<'_>) -> Result<(), MaliError> {
    dot_forms(f)?;
    let mut pr = Pairs::new(scratch)?;
    mates(f, &mut pr.mate);
    let two_loads = vector_mates(f, &mut pr.mate, &mut pr.apart);
    let mut roots = [PairId::NONE; 2];
    let c = f.colour.ok_or(MaliError::NoColour)?;
    /* each further target's two fp16 words: constants only (fsout_106_mrt3:
     * `MOV.i32` of each word into r0-r1, then its `BLEND.v4.f16`); a
     * uniform's has no reference here */
    let mut more = [(0u8, [0u32; 2]); MAX_TARGETS - 1];
    let mut nmore = 0;
    for (rt, lanes) in targets(f) {
        let mut h = [0u32; 4];
        for (x, v) in h.iter_mut().zip(lanes) {
            let Val::Const(b) = v else { return Err(MaliError::FragOutput) };
            *x = u32::from(f16_rtne(b).ok_or(MaliError::Fp16Inexact)?);
        }
        more[nmore] = (rt, [h[0] | h[1] << 16, h[2] | h[3] << 16]);
        nmore += 1;
    }
    for (k, r) in roots.iter_mut().enumerate() {
        let (a, b) = (c[2 * k], c[2 * k + 1]);
        /* one scalar operation's value in both lanes of the word
         * (`vec4(smoothstep(..))`, gm2_fsmisc_4): the one-lane tree once,
         * the word `MKVEC.v2i16 x.h0, x.h0`, which opt.rs makes
         * `IADD.v2u16 r0, r0^.h00, 0x0`, the other word of the same value
         * its copy (`MOV.i32 r1, r0`, below) */
        /* so is one fp16 texel in both lanes (gm2_texswz_1's `vec4(t.r)`:
         * `IADD.v2u16 r0, r0^.h00, 0x0` of the look-up's word, `MOV.i32
         * r1, r0`) */
        let texel16 = f.texel(a).is_some_and(|(j, _)| f.tex_f16(j));
        /* so is one word of an fp32 uniform's vector, matrix or array
         * narrowed alone ([`Leaf::WideLane`]), as a float's is: the walk's
         * `f2fmp` of the whole load is wide, Mesa's of the one word read is
         * not (deqp_stateq_uniform_types_*'s `vec4(uniformValue.x)`,
         * `vec4(uniformValue[0][0])`: `FADD.f32 r0.h0, u2.w0, 0x0.neg`,
         * then `IADD.v2u16 r0, r0^.h00, 0x0`); a word `nir_opt_vectorize`
         * pairs with another ([`wide_mate`]) is [`vectorise`]'s */
        let wide16 = f.wide_uniform(a).is_some() && wide_mate(f, ubo, a).is_none();
        /* (a loop instruction's aligned pair in one node is its `vec2`,
         * [`loop_vec2_op`]) */
        let loop_word = loop_vec2_op(f, a);
        if a == b && (f.alu_of(a).is_some() && (!f.wide(a) || wide16) && !vec_tree(f, a) && !loop_word || texel16) {
            let x = lane_tree(f, &mut pr, a, k as u8, ubo)?;
            let p = P::Leaf(Leaf::Pack { x, y: x });
            *r = match (0..pr.n).find(|&i| pr.nodes[i] == p) {
                Some(i) => PairId::new(i),
                None => pr.push(p, (f.key(a), k as u8))?,
            };
            continue;
        }
        *r = match lane_word(f, &mut pr, a, b, k as u8, ubo)? {
            Some(x) => x,
            None => vectorise(f, &mut pr, a, b, k as u8, ubo)?,
        };
    }
    fo_fmab::lanes_apart(f, &mut pr)?;
    f.npairs = pr.n;
    /* the column sums of two varyings ([`vector_mates`]): their loads and
     * the vertex stage are not Mesa's yet, the operand text as before */
    if two_loads && pr.apart.iter().any(|&a| a) {
        return Err(MaliError::FsOperandForm);
    }
    negated_mk_sums(&mut pr, roots);
    late_rules(&mut pr, roots);
    for r in roots {
        pr.note(r, Place::Output, &mut f.prods);
    }
    /* a matrix column's pair across two slots ([`vectorise`]'s cross-slot
     * [`Leaf::Lanes`]) first in a sum, and the sum read second: drawn with
     * that pair alone (deqp_constop_matrix_preinc_mediump_mat3_fs:
     * `FADD_IMM.v2f16 r1` of `MKVEC.v2i16 r1, r1^.h1, r2.h0`, then
     * `FADD.v2f16 r0, r0^, r1^`); a vec2 of two lanes of one slot first in
     * a sum is not (deqp_arith_op_binary_add_assign_fs_mediump) */
    let cross = pr.nodes[..pr.n].iter().any(|n| matches!(*n, P::Leaf(Leaf::Lanes { k, e, .. }) if k != e));
    let admitted = if cross { ADMITTED | prod(Form::Mk, Place::AddA) | prod(Form::Op, Place::AddB) } else { ADMITTED };
    let admitted = admitted | fo_mods::source_mods(f, &mut pr, roots)?;
    let admitted = admitted | fo_basic::operand_forms(f, &mut pr, roots)?;
    /* the texture scene's `texel * Color` beside a coordinate in lanes 1
     * and 2 of Color's load, Color's three equal lanes one component and
     * its alpha the constant 1.0: the zw pair times `MKVEC.v2i16 r0,
     * r0^.h0, u2.w1.h0` (gm2_tc425_1, docs/notes/mali-texcoord-varyings.md);
     * in no other shader (deqp_arith_op_binary_mul_fs_mediump's differs) */
    let mid = f.live_look_ups().any(|(_, t)| t.load.is_some() && t.load_lane == 1);
    let admitted = if mid { admitted | prod(Form::Mk, Place::MulB) } else { admitted };
    /* two float uniforms' halves of two words as one word ([`vectorise`]),
     * read second in a product: `MKVEC.v2i16 r0, u2.w1.h0, u2.w0.h0`, then
     * `FMA.v2f16 r0, u3.w0, r0^, 0x0.neg` (deqp_unifmp_rsg_sconv12,
     * deqp_unif2_fs_other) */
    let uniform = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Uniform { .. }));
    let two = pr.nodes[..pr.n].iter().any(|n| matches!(*n, P::Leaf(Leaf::Pack { x, y }) if uniform(x) && uniform(y)));
    let admitted = if two { admitted | prod(Form::Mk, Place::MulB) } else { admitted };
    /* a matrix uniform plus or minus a lane alone, its columns summed: each
     * column word's sum with the lane (the lane negated for a difference, a
     * source modifier), then the sums of those sums, an operation second
     * (deqp_opform_matadd_uniform: `FADD.v2f16 r2, u3.w0, r0.h00`,
     * `FADD.v2f16 r3, u2.w0, r0.h00`, `FADD.v2f16 r2, r3^, r2^`;
     * deqp_opform_matsub_uniform's `r0.neg.h00`). A constant matrix's
     * sums are drawn otherwise (deqp_arith_matrix_storeout_fs_mediump) */
    let sums = |n: &P| matches!(*n, P::Op(Alu::Fadd, [_, y, _]) if pr.form(y) == Form::Op);
    let column_sums = pr.nodes[..pr.n].iter().any(sums)
        && pr.nodes[..pr.n].iter().filter(|n| sums(n)).all(|n| match *n {
            P::Op(_, [x, y, _]) => uniform_lane_sum(&pr, x, 0) && uniform_lane_sum(&pr, y, 0),
            P::Leaf(_) => false,
        });
    let admitted =
        if column_sums { admitted | prod(Form::Op, Place::AddB) | prod(Form::Splat, Place::NegSrc) } else { admitted };
    /* a loop's factored sum of two lanes, each a lane alone read in both
     * halves ([`Fs::loop_vector_sum`]; gm2_ideaslane_7: `FADD.v2f16 r0,
     * r0^.h00, r1^.h00`, read whole by the product with the constants'
     * word). An operation second in another sum of two lanes has no
     * reference */
    let op_second = |i: usize| !pr.scalar[i] && sums(&pr.nodes[i]);
    let lanes_sum = |i: usize| matches!(pr.nodes[i], P::Op(_, [x, y, _]) if pr.scalar[x.ix()] && pr.scalar[y.ix()]);
    let lane_sums = (0..pr.n).any(op_second) && (0..pr.n).filter(|&i| op_second(i)).all(lanes_sum);
    let admitted = if lane_sums { admitted | prod(Form::Op, Place::AddB) } else { admitted };
    /* `-matrix` of a varying whose columns' sum is the colour: each
     * negation a source modifier of the sum that reads it, on both
     * operands, the cross-slot column pair one `MKVEC.v2i16` under it
     * (deqp_opform_matneg_mat3: `MKVEC.v2i16 r5, r1.h1, r2.h0`,
     * `FADD.v2f16 r0, r0^.neg, r5^.neg`, `FADD.v2f16 r1, r1^.neg.h00,
     * r2^.neg.h11`, `FADD.v2f16 r0, r0^, r3^.neg`). The whole colour is
     * such sums: a negation first in any other sum has no reference */
    let negated = cross && roots.iter().all(|&r| negated_lane_sum(&pr, r, 0));
    let admitted =
        if negated { admitted | prod(Form::Neg, Place::AddA) | prod(Form::Mk, Place::NegSrc) } else { admitted };
    /* a `min` or `max` of two lanes whose first source is the `vec2` of two
     * lanes computed apart ([`vectorise`]'s `mated_apart` arm):
     * deqp_opform_clamp_vec3_float's `MKVEC.v2i16 r0, r0^.h0, r1.h0`, then
     * `FMIN.v2f16 r0, r0^, r2^.h00`. A `vec2` under another operation of
     * that place (`abs`, deqp_arith_op_common_abs_fs_mediump) is not drawn
     * so */
    let packed = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Pack { .. }));
    let other_place = |op: Alu| !matches!(op, Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg);
    let mk_first = |n: &P| matches!(*n, P::Op(op, [x, ..]) if other_place(op) && pr.form(x) == Form::Mk);
    let minmax_pack = pr.nodes[..pr.n].iter().any(mk_first)
        && pr.nodes[..pr.n]
            .iter()
            .filter(|n| mk_first(n))
            .all(|n| matches!(*n, P::Op(Alu::Fmin | Alu::Fmax, [x, ..]) if packed(x)));
    let admitted = if minmax_pack { admitted | prod(Form::Mk, Place::AbsSrc) } else { admitted };
    /* a uniform matrix's three columns summed before the product with a
     * lane ([`Fs::shared_factor`]): `fadd(c, fadd(a, b))`, the third
     * column's uniform first and the sum of the first two second
     * (matrix.mul.uniform_mediump_mat3_float_fragment: `FADD.v2f16 r1,
     * u2.w0, u2.w1`, `FADD.v2f16 r1, u4.w0, r1^`) */
    let uniform_pair_sum =
        |y: PairId| matches!(pr.nodes[y.ix()], P::Op(Alu::Fadd, [a, b, _]) if uniform(a) && uniform(b));
    let factored =
        pr.nodes[..pr.n].iter().any(|n| matches!(*n, P::Op(Alu::Fadd, [x, y, _]) if uniform(x) && uniform_pair_sum(y)));
    let admitted =
        if factored { admitted | prod(Form::Uniform, Place::AddA) | prod(Form::Op, Place::AddB) } else { admitted };
    /* the negated `vec2` of a constant and a lane ([`vectorise`]) second in
     * a sum, and a lane alone first in that sum and no other
     * (deqp_fclres_kneg_random: `FADD.v2f16 r1, u4.w1, r1^.neg`, the first
     * operand a constant pair once the link folds the varying) */
    let mk_first = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Lane { first: true, .. }));
    let neg_mk = |y: PairId| matches!(pr.nodes[y.ix()], P::Op(Alu::Fneg, [m, ..]) if mk_first(m));
    let negated_mk = (0..pr.n).any(|y| neg_mk(PairId::new(y)));
    let lane_first = |n: &P| matches!(*n, P::Op(Alu::Fadd, [x, ..]) if pr.form(x) == Form::Splat);
    let lane_minus_mk =
        pr.nodes[..pr.n].iter().filter(|n| lane_first(n)).all(|n| matches!(*n, P::Op(_, [_, y, _]) if neg_mk(y)));
    let admitted = if negated_mk { admitted | prod(Form::Mk, Place::NegSrc) } else { admitted };
    /* the mirror, a varying's lane then a constant under the negation
     * ([`vectorise`]'s lane of a vector `fneg` beside its folded constant
     * lane), second in a sum whose first operand is a varying's pair as
     * converted (deqp_fsopform_two_rnd_tex112: `MKVEC.v2i16 r3, r0.h0,
     * u2.w0.h0`, then `FADD.v2f16 r1, r1^, r3^.neg`) or that pair's sum
     * with a constant ([`negated_mk_sums`]); read anywhere else it has no
     * reference */
    let lane_mk = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Mk { first: false, .. }));
    let neg_lane_mk = |y: PairId| matches!(pr.nodes[y.ix()], P::Op(Alu::Fneg, [m, ..]) if lane_mk(m));
    let whole_pair = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Half { swz: Swz::H01, .. }));
    let constant = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Const(_)));
    let pair_plus_const =
        |x: PairId| matches!(pr.nodes[x.ix()], P::Op(Alu::Fadd, [a, c, _]) if whole_pair(a) && constant(c));
    let reads_neg = |n: &P| matches!(*n, P::Op(op, s) if s[..op.arity()].iter().any(|&y| neg_lane_mk(y)));
    let pair_minus_mk = pr.nodes[..pr.n].iter().any(reads_neg)
        && pr.nodes[..pr.n].iter().filter(|n| reads_neg(n)).all(
            |n| matches!(*n, P::Op(Alu::Fadd, [x, y, _]) if (whole_pair(x) || pair_plus_const(x)) && neg_lane_mk(y)),
        );
    let admitted = if pair_minus_mk { admitted | prod(Form::Mk, Place::NegSrc) } else { admitted };
    /* the `vec2` of two lanes [`vector_mates`] took apart, first in a sum
     * (the next sum keeps its own pair over them: deqp_irdef_mat4_preinc's
     * `MKVEC.v2i16 r0, r2^.h0, r0^.h0`, then `FADD.v2f16 r0, r0^, r5^`);
     * no other `vec2` first in a sum */
    let mk_sum = |n: &P| matches!(*n, P::Op(Alu::Fadd, [x, ..]) if pr.form(x) == Form::Mk);
    let packed_sums = pr.nodes[..pr.n].iter().any(mk_sum)
        && pr.nodes[..pr.n].iter().filter(|n| mk_sum(n)).all(|n| match *n {
            P::Op(_, [x, ..]) if pr.packed_apart[x.ix()] => true,
            /* and the `x + x` of the colour's last lane beside its
             * constant ([`op`]: `U16_TO_U32 r2, r1.h0`, `MKVEC.v2i16
             * r1, r1^.h0, u2.w0.h0`, `FADD.v2f16 r1, r1^, r2^`) */
            P::Op(_, [x, y, _]) => matches!(
                (pr.nodes[x.ix()], pr.nodes[y.ix()]),
                (P::Leaf(Leaf::Lane { x: u, .. }), P::Leaf(Leaf::Zext(w))) if u == w
            ),
            P::Leaf(_) => false,
        });
    let admitted = if packed_sums { admitted | prod(Form::Mk, Place::AddA) } else { admitted };
    let admitted = if post_step_sums(&pr, roots) { admitted | prod(Form::Mk, Place::AddA) } else { admitted };
    let admitted = if negated_mk && lane_minus_mk { admitted | prod(Form::Splat, Place::AddA) } else { admitted };
    /* the `vec2` of a uniform's half and a constant as an operand
     * ([`Pairs::half_const`]), where a reference draws it and nowhere else:
     * second in a sum, the half or the constant first (deqp_fsunires_inter_75's
     * `MKVEC.v2i16 r0, u2.w0.h0, u2.w1.h0`, then `FADD_IMM.v2f16`;
     * deqp_fsunif4_s3_expr_fs_20), first in a sum the half first
     * (deqp_unifmp_rsg_expr10, deqp_intval3_rsg_swizzle12_fs's `MKVEC.v2i16
     * r1, u2.w0.h0, r1^.h0`, `FADD_IMM.v2f16 r1, r1^, #0x44004480`), and in
     * a product the constant first (deqp_fsunires_rsg_cmp4's `FMA.v2f16 r0,
     * u2.w1, r0^, 0x0.neg` of `MKVEC.v2i16 r0, 0x0.h0, u2.w0.h0`,
     * deqp_fsunires_inter_9's `FMA.v2f16 r0, r0^, u2.w1, 0x0.neg`), the
     * other operand a constant pair. Another reader or place has no
     * reference and keeps the uniform's refusal
     * (deqp_fsunif4_s3_interaction_30's sum with a product) */
    let uni_lane = |x: PairId| pr.half_const[x.ix()];
    let mk_at = |n: &P, op: Alu, k: usize| matches!(*n, P::Op(o, s) if o == op && pr.form(s[k]) == Form::Mk && !pr.packed_apart[s[k].ix()]);
    let only_uni = |op: Alu, k: usize| {
        pr.nodes[..pr.n].iter().any(|n| mk_at(n, op, k))
            && pr.nodes[..pr.n].iter().filter(|n| mk_at(n, op, k)).all(|n| matches!(*n, P::Op(_, s) if uni_lane(s[k])))
    };
    let fr1 = pr.nodes[..pr.n]
        .iter()
        .enumerate()
        .any(|(i, n)| matches!(*n, P::Op(op, s) if s[..op.arity()].iter().any(|&x| uni_lane(x))) && !pr.scalar[i]);
    let konst = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Const(_)));
    let const_first = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Lane { first: true, .. }));
    /* a product of two `vec2`s each beside a constant, one or both of a
     * uniform's half, the second factor's made first ([`op`]):
     * deqp_fsunif7_mul_lane_sconv76's `vec2(d, 0.5) * vec2(d, 1.0)`
     * (`MKVEC.v2i16 r0, u2.w0.h0, u2.w1.h0`, `MKVEC.v2i16 r1, u2.w0.h0,
     * r1^.h0`, `FMA.v2f16 r0, r1^, r0^, 0x0.neg`), deqp_fsunif7_mul_mk_bexpr80's
     * `vec2(0.75, a) * vec2(i, -0.25)` */
    let mk_leaf = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Mk { .. } | Leaf::Lane { .. }));
    let mk_product = |op: Alu, s: [PairId; 3]| op == Alu::Fmul && mk_leaf(s[0]) && mk_leaf(s[1]);
    /* (lower-unitype-other-int) the same `vec2` of a uniform's half and a
     * constant drawn in three more places, each where a reference draws it:
     * - first in a sum whose result no operation reads, the constant first
     *   (deqp_unitype_other_sconv99's `vec4(-8, e, ..) - ..` folded:
     *   `MKVEC.v2i16 r0, u2.w1.h0, u2.w0.h0`, `FADD_IMM.v2f16 r0, r0^,
     *   #0x48404824`). A sum another operation reads is not drawn so: Mesa
     *   reassociates its constants (deqp_unitype_intuni_expr44's `(x + a) +
     *   b` is one `FADD_IMM` of `a + b`) or orders the words otherwise
     *   (deqp_fsunif7_add_const_sconv34);
     * - first in a product with a constant pair, the half first, where an
     *   `ffma` of the same two operands and a constant addend takes the
     *   product (deqp_unitype_other_expr29's `vec4(h, -10.0, ..) * vec4(..,
     *   f, ..) + d * ..`: `MKVEC.v2i16 r0, u2.w0.h0, u2.w1.h0`, `FMA.v2f16 r0,
     *   r0^, u3.w0, u3.w1`), and that `ffma`;
     * - second in a product with a varying's pair, the constant first
     *   (deqp_unitype_intuni_swizzle30's `c * vec4(b, int(b), 0, a)`:
     *   `MKVEC.v2i16 r1, 0x0.h0, u2.w0.h0`, `FMA.v2f16 r0, r0^, r1^,
     *   0x0.neg`) */
    let read = |i: usize| {
        pr.nodes[..pr.n].iter().any(|n| matches!(*n, P::Op(op, s) if s[..op.arity()].contains(&PairId::new(i))))
    };
    let fused = |a: PairId, b: PairId| {
        pr.nodes[..pr.n].iter().any(|n| matches!(*n, P::Op(Alu::Ffma, [x, y, z]) if x == a && y == b && konst(z)))
    };
    let varying_pair = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Half { swz: Swz::H01, .. }));
    let drawn = pr.nodes[..pr.n].iter().enumerate().all(|(i, n)| match *n {
        P::Op(op, s) if s[..op.arity()].iter().any(|&x| uni_lane(x)) => {
            let k = usize::from(uni_lane(s[1]));
            !pr.scalar[i]
                && (mk_product(op, s)
                    || konst(s[1 - k])
                        && match (op, k) {
                            (Alu::Fadd, 1) => true,
                            (Alu::Fadd, _) => !const_first(s[k]) || !read(i),
                            (Alu::Fmul, 0) if !const_first(s[0]) => fused(s[0], s[1]),
                            (Alu::Fmul, _) => const_first(s[k]),
                            (Alu::Ffma, 0) => !const_first(s[0]) && konst(s[2]),
                            _ => false,
                        }
                    || op == Alu::Fmul && k == 1 && varying_pair(s[0]) && const_first(s[1]))
        }
        _ => true,
    });
    /* and there a `vec2` of a lane and a constant second in a product of
     * two such `vec2`s is drawn too (deqp_fsunif7_mul_mk_bexpr80's
     * `vec2(b, -1.25) * vec2(b, -0.0)`: `MKVEC.v2i16 r1, r0.h0, u2.w1.h0`,
     * `MKVEC.v2i16 r2, r0.h0, u3.w0.h0`, `FMA.v2f16 r1, r2^, r1^`); a
     * `vec2` second in another product keeps `Mk` at `MulB` out */
    let mk_second = |n: &P| matches!(*n, P::Op(Alu::Fmul, [_, y, _]) if pr.form(y) == Form::Mk);
    let mk_products = fr1
        && drawn
        && pr.nodes[..pr.n].iter().enumerate().any(|(i, n)| match *n {
            P::Op(op, s) => !pr.scalar[i] && mk_product(op, s) && s[..2].iter().any(|&x| uni_lane(x)),
            P::Leaf(_) => false,
        })
        && pr.nodes[..pr.n].iter().enumerate().filter(|(_, n)| mk_second(n)).all(|(i, n)| match *n {
            P::Op(op, s) => !pr.scalar[i] && mk_product(op, s) && !pr.packed_apart[s[1].ix()],
            P::Leaf(_) => false,
        });
    if fr1 && !drawn {
        return Err(MaliError::FsUniform);
    }
    /* the `vec2` of a uniform's half and another lane as an operand
     * ([`Pairs::half_lane`]): first in a product with a varying's pair, the
     * half first (deqp_fsunires_rsg_expr12). Another reader, order or
     * operand has no byte-equal reference (deqp_fsunif4_s5_conv_fs_63's
     * `MKVEC.v2i16 r1, r2^.h0, u2.w0.h0` times a constant pair: Mesa
     * converts the other word's varying pair before it) and keeps the
     * uniform's refusal */
    let half_first = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Pack { x: u, .. }) if uniform(u));
    let pair_leaf = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Half { swz: Swz::H01 | Swz::H10, .. }));
    let drawn = pr.nodes[..pr.n].iter().enumerate().all(|(i, n)| match *n {
        P::Op(op, s) if s[..op.arity()].iter().any(|&x| pr.half_lane[x.ix()]) => {
            !pr.scalar[i] && op == Alu::Fmul && pr.half_lane[s[0].ix()] && half_first(s[0]) && pair_leaf(s[1])
        }
        _ => true,
    });
    if !drawn {
        return Err(MaliError::FsUniform);
    }
    let admitted = if only_uni(Alu::Fadd, 0) { admitted | prod(Form::Mk, Place::AddA) } else { admitted };
    let admitted = if only_uni(Alu::Fmul, 1) { admitted | prod(Form::Mk, Place::MulB) } else { admitted };
    let admitted = if mk_products { admitted | prod(Form::Mk, Place::MulB) } else { admitted };
    let admitted = admitted | zero_kept_products(f, &pr);
    let admitted = admitted | mod_floor::floor_products(&pr);
    let admitted = admitted | builtin_pair::sign_masks(&pr);
    let admitted = admitted | halfswap::repaired(&pr);
    /* fsopform FO1: the operand forms this graph already draws with Mesa's
     * words ([`drawn_forms`]); the graph is the shader's own, or the one the
     * link folded the vertex shader's constant lanes into ([`FsGate`]) */
    let admitted = match f.prec.gate {
        FsGate::Own => admitted,
        FsGate::Closed | FsGate::Open | FsGate::Linked => admitted | drawn_forms(&pr, roots),
    };
    /* open, the gate only answers glCompileShader; the link's first compile
     * also refuses a negative zero the fold made (mod.rs
     * `compile_fs_for_vs`) */
    let refuses = match f.prec.gate {
        FsGate::Open => false,
        FsGate::Linked => f.prods & !admitted != 0 || negative_zero(&pr),
        FsGate::Closed | FsGate::Own => f.prods & !admitted != 0,
    };
    if refuses {
        return Err(MaliError::FsOperandForm);
    }
    /* a look-up's word swapped is an output word: an operation reading it
     * (`t.yx * 2.0`, a swizzle on the operation's source) has no reference */
    let swapped = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::TexSwapped(..)));
    if pr.nodes[..pr.n].iter().any(|n| matches!(*n, P::Op(op, s) if s[..op.arity()].iter().any(|&x| swapped(x)))) {
        return Err(MaliError::TexLanes);
    }
    /* the texels read with a gap between them (`.rb`): Mesa writes the
     * ones read, packed ([`tex_mask`]), a layout the leaves here do not
     * index ([`Leaf::TexLane`] counts from the first texel); no reference
     * draws it */
    /* (an fp16 look-up whose texels read are whole aligned pairs, `.ba`,
     * each pair's word indexes its packed register, [`tex`]) */
    let pairs16 = |j: usize, t: &TexLookup| f.tex_f16(j) && !t.array && aligned_pairs(t.lanes);
    if f.live_look_ups().any(|(j, t)| t.lanes & (t.lanes + 1) != 0 && !pairs16(j, t)) {
        return Err(MaliError::TexLanes);
    }
    /* more than one look-up: each at a vec2 varying read whole or two
     * constants (texmore_2's `texture2D(u_tex0, v_uv)` and `texture2D(
     * u_tex1, v_uv)`); a computed coordinate or a cube among them has no
     * reference */
    let lone = match f.live_look_ups().count() {
        1 => f.live_look_ups().next().map(|(_, t)| *t),
        _ if f.live_look_ups().any(|(_, t)| t.coord == TexCoord::Computed) => return Err(MaliError::TexCount),
        _ => None,
    };
    /* a computed coordinate: one fp16 lane in both (case 121's `vec2(c.w *
     * 0.5)`), its nodes of one lane, converted at the look-up; or two
     * lanes paired as a cube direction's x and y are (`nir_opt_vectorize`;
     * ideas df64's `gl_FragCoord.xy / 32.0`, gm2_ideas_1: `FMA.v2f16 r0,
     * r0^, u3.w0, 0x0.neg`, then `F16_TO_F32 r1, r0.h0`, `F16_TO_F32 r0,
     * r0^.h1` and the two moves to the staging words) */
    /* a 2D look-up's coordinate of constants and raw varying lanes: fp32
     * words, staged as they are ([`coord_2d_raw`]) */
    let coord_raw = match lone {
        Some(TexLookup {
            coord: TexCoord::Computed,
            cube: None,
            proj: false,
            fetch: false,
            array: false,
            d3: false,
            shadow: false,
            node,
            ..
        }) => coord_2d_raw(f, f.nir.nodes[node as usize].src, ubo),
        _ => None,
    };
    let coord = match lone {
        Some(TexLookup { coord: TexCoord::Computed, cube: None, proj: false, node, .. }) if coord_raw.is_none() => {
            let nd = f.nir.nodes[node as usize];
            if nd.src[0] != nd.src[1] {
                let xy = vectorise(f, &mut pr, nd.src[0], nd.src[1], 0, ubo)?;
                /* gl_FragCoord's word and constants under it, or a
                 * varying's first two lanes in one multiply-add of splat
                 * constants (TEX_COORD2, [`varying_coord_tree`]). Other
                 * varying trees (gm2_constfold_5, 6: `TextureCoord +
                 * vec2(k, 0.0)`, Mesa's `FADD_IMM.v2f16`) and uniforms
                 * have no reference here */
                /* a whole vec2 varying's pair times 2.0 is the late rules'
                 * `fadd(a, a)` (deqp_texcoord_rnd_2d_splat_mul's
                 * `FADD.v2f16 r0, r0^, r0^`; [`late_rules`] goes over the
                 * colour's roots only) */
                if let P::Op(Alu::Fmul, [a, b, _]) = pr.nodes[xy.ix()] {
                    let two = |y: PairId| pr.nodes[y.ix()] == P::Leaf(Leaf::Const(F16X2_TWO));
                    let half = |y: PairId| matches!(pr.nodes[y.ix()], P::Leaf(Leaf::Half { h: 0, swz: Swz::H01, .. }));
                    if two(a) && half(b) {
                        pr.nodes[xy.ix()] = P::Op(Alu::Fadd, [b, b, PairId::NONE]);
                    } else if two(b) && half(a) {
                        pr.nodes[xy.ix()] = P::Op(Alu::Fadd, [a, a, PairId::NONE]);
                    }
                }
                /* the difference of two lane-and-constant words of one lane,
                 * its second word negated whole ([`varying_coord_diff`]) */
                let diff = varying_coord_diff(&mut pr, xy);
                /* the sums `shaders.random.texture` draws over a varying
                 * nothing else reads ([`varying_coord_sum`]); the lane and
                 * constant word first in its sum is a production no other
                 * reference draws, admitted for this coordinate alone */
                let sum = varying_coord_sum(&pr, xy);
                if !frag_coord_tree(&pr, xy)
                    && !varying_coord_tree(&pr, xy)
                    && !divided_coord_tree(&pr, xy)
                    && sum.is_none()
                    && !varying_coord_rnd(&pr, xy)
                    && !diff
                {
                    return Err(MaliError::TexCoord);
                }
                pr.note(xy, Place::Output, &mut f.prods);
                let admitted = if sum == Some(true) { ADMITTED | prod(Form::Mk, Place::AddA) } else { ADMITTED };
                let admitted = if diff {
                    admitted | prod(Form::Mk, Place::AddA) | prod(Form::Mk, Place::NegSrc)
                } else {
                    admitted
                };
                /* the `vec2` of narrowed uniform words as the factor
                 * ([`varying_coord_tree`]'s struct form, `FMA.v2f16 r0, r0^,
                 * r2^, r1^.h11`) */
                let wide_factor = matches!(pr.nodes[xy.ix()], P::Op(Alu::Ffma, [_, b, _])
                    if matches!(pr.nodes[b.ix()], P::Leaf(Leaf::Pack { .. })));
                let admitted = if wide_factor { admitted | prod(Form::Mk, Place::FmaB) } else { admitted };
                if f.prods & !admitted != 0 {
                    return Err(MaliError::FsOperandForm);
                }
                Some((xy, true))
            } else {
                Some((coord_lane(f, &mut pr, nd.src[0])?, false))
            }
        }
        _ => None,
    };
    /* a cube's direction: x and y one pair (`nir_opt_vectorize` pairs
     * lanes 0 and 1 of the vec3; case41.expect.json's `FMA.v2f16 r0, r0^,
     * u3.w0, r1^`), z a lane alone (`u2.w1.h0`), converted at the look-up;
     * or raw varying lanes and constants (varyconst_101_cubebias: `v_dir`
     * read by the cube ops alone, which are fp32, so `nir_lower_mediump_io`
     * narrows nothing: `CUBEFACE1 r2, 0x3F800000, r0, r1` of the load's
     * words and the link's constant) */
    /* a cube direction of fp16 vector arithmetic: x and y one pair, z a
     * computed lane alone or an fp32 operation of two raw lanes */
    let mut arith_dir = false;
    let cube = match lone {
        Some(TexLookup { cube: Some(_), node, .. }) => {
            let nd = f.nir.nodes[node as usize];
            let raw = |v: Val| match v {
                Val::Const(c) => Some(RawLane::F32(c)),
                _ => f.input_lane(v).filter(|&(loc, _)| loc != POINT_COORD).map(|(loc, c)| RawLane::Input(loc, c)),
            };
            /* an fp32 lane ([`cube_wide_lane`]) that the arm below does not
             * take (an int uniform's float inside it, or beside it) has no
             * reference: no other arm may read it as fp16 */
            let wide_ok = |v: Val| {
                cube_wide_lane(f, v, false)
                    || matches!(
                        cube_scalar_lane(f, v),
                        Some(ScalarLane::Const | ScalarLane::Input(..) | ScalarLane::Trunc(..))
                    )
            };
            if nd.src.iter().any(|&v| cube_wide_lane(f, v, true)) && !nd.src.iter().all(|&v| wide_ok(v)) {
                return Err(MaliError::TexCoord);
            }
            match (raw(nd.src[0]), raw(nd.src[1]), raw(nd.src[2])) {
                (Some(x), Some(y), Some(z)) => Some(CubeDir::Raw([x, y, z])),
                /* fp32 sums and products of raw lanes ([`cube_wide_lane`])
                 * beside raw lanes, constants and `float(int(v))`: rows on
                 * the loads' words (deqp_texcube_arith_allf11) */
                _ if nd.src.iter().any(|&v| cube_wide_lane(f, v, false)) && nd.src.iter().all(|&v| wide_ok(v)) => {
                    arith_dir = true;
                    Some(CubeDir::Raw(nd.src.map(|v| match (cube_scalar_lane(f, v), v) {
                        (_, Val::Const(c)) => RawLane::F32(c),
                        (Some(ScalarLane::Input(loc, c)), _) => RawLane::Input(loc, c),
                        (Some(ScalarLane::Trunc(loc, c)), _) => RawLane::Trunc(loc, c),
                        _ => RawLane::Wide(v),
                    })))
                }
                /* lanes that are each a value of its own at fp32
                 * ([`cube_scalar_lane`]): raw lanes beside an int
                 * uniform's float, `float(int(v))` of a varying's lane and
                 * a mediump uniform's lane, one node for one uniform lane
                 * read twice (deqp_tc5_rnd_3's `vec3(c, d, float(c))`: one
                 * `F16_TO_F32 r2, u2.w0.h0` read by x and z) */
                _ if nd.src.iter().filter(|&&v| cube_scalar_lane(f, v).is_none()).count() <= 1
                    && !nd.src[..2].iter().all(|&v| f.alu_of(v).is_some() && cube_scalar_lane(f, v).is_none())
                    && cube_face(f, nd.src).is_none() =>
                {
                    let mut lanes = [RawLane::F32(0); 3];
                    for i in 0..3 {
                        let v = nd.src[i];
                        lanes[i] = match (cube_scalar_lane(f, v), v) {
                            (_, Val::Const(c)) => RawLane::F32(c),
                            (Some(ScalarLane::Input(loc, c)), _) => RawLane::Input(loc, c),
                            (Some(ScalarLane::Trunc(loc, c)), _) => RawLane::Trunc(loc, c),
                            (Some(ScalarLane::Int(d)), _) => {
                                let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
                                let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
                                RawLane::Int { base, comp: (w - base) as u8 }
                            }
                            (Some(ScalarLane::Uniform(_)), _) => match (0..i).find(|&j| nd.src[j] == v) {
                                Some(j) => lanes[j],
                                None => match cube_lane(f, &mut pr, v, ubo)? {
                                    CubeLane::Node(x, swz) => RawLane::Node(x, swz),
                                    CubeLane::F32(c) => RawLane::F32(c),
                                },
                            },
                            _ => RawLane::Node(lane_tree(f, &mut pr, v, 0, ubo)?, Swz::H00),
                        };
                    }
                    Some(CubeDir::Raw(lanes))
                }
                /* a cube face ([`cube_face`]): the two sums one pair in
                 * the direction's order; both negated or neither, the
                 * pair's halves; one negated, the negation of its half
                 * alone, a node of one lane */
                _ if cube_face(f, nd.src).is_some_and(|(k, l)| k != 2 || l[0].2 != l[1].2) => {
                    let (k, l) = cube_face(f, nd.src).ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let mut lanes = [cube_lane(f, &mut pr, nd.src[k], ubo)?; 3];
                    let both = l[0].2 == l[1].2;
                    let xy = if both {
                        vectorise(f, &mut pr, nd.src[l[0].0], nd.src[l[1].0], 0, ubo)?
                    } else {
                        vectorise(f, &mut pr, l[0].1, l[1].1, 0, ubo)?
                    };
                    pr.note(xy, Place::Output, &mut f.prods);
                    if f.prods & !ADMITTED != 0 {
                        return Err(MaliError::FsOperandForm);
                    }
                    for (h, &(i, _, neg)) in l.iter().enumerate() {
                        let swz = if h == 0 { Swz::H00 } else { Swz::H11 };
                        lanes[i] = if neg && !both {
                            let place = (f.key(nd.src[i]), 0);
                            let part = pr.push(P::Leaf(Leaf::Part { x: xy, h: h as u8 }), place)?;
                            pr.scalar[part.ix()] = true;
                            let n = pr.push(P::Op(Alu::Fneg, [part, PairId::NONE, PairId::NONE]), place)?;
                            pr.scalar[n.ix()] = true;
                            CubeLane::Node(n, Swz::H00)
                        } else {
                            CubeLane::Node(xy, swz)
                        };
                    }
                    Some(CubeDir::Face(lanes))
                }
                _ => {
                    let xy = vectorise(f, &mut pr, nd.src[0], nd.src[1], 0, ubo)?;
                    /* the pair's productions are the colour's
                     * ([`ADMITTED`]): a form in a place no reference
                     * draws is refused here as it is there (`a2 * -3.0 +
                     * 0.25`: Mesa's FMA reads -3.0 as a FAU word,
                     * ours its negation, fstex_cubeno_operandform_fmanegk) */
                    pr.note(xy, Place::Output, &mut f.prods);
                    /* the difference of two vec3 varyings
                     * ([`cube_difference`], which the walk admitted): the
                     * re-paired lanes under the negation, and z a lane
                     * alone ([`lane_tree`]) */
                    let difference = cube_difference_lanes(f, nd.src);
                    /* a direction of fp16 vector arithmetic beyond those
                     * forms ([`cube_dir_measured`]'s `arith`): z an fp32
                     * operation of two raw lanes, as a bias's
                     * ([`bias_pair`]; deqp_texlook_rnd_cube117's `d + c`:
                     * `FADD.f32 r1, r5^, r2^`), or a lane alone of any
                     * tree ([`lane_tree`]; deqp_texcube_arith_111's `c - b`:
                     * `FADD.v2f16 r1, r1^.h00, u2.w1.neg.h00`) */
                    let uniform_difference = cube_uniform_difference_lanes(f, nd.src);
                    let wide_z = if difference || uniform_difference { None } else { bias_pair(f, nd.src[2]) };
                    let tree_z = !difference
                        && !uniform_difference
                        && wide_z.is_none()
                        && f.alu_of(nd.src[2]).is_some()
                        && !coord_lane_form(f, nd.src[2]);
                    arith_dir = wide_z.is_some() || tree_z;
                    /* the pair's re-paired lanes as a sum's first operand
                     * (deqp_texlook_rnd_cube117's `FADD.v2f16 r0, r1^, r0^` of
                     * `MKVEC.v2i16 r1, r3^.h0, r1^.h0`) or under a negation
                     * (deqp_texcoord_rnd_bias_const's `FADD.v2f16 r1, r1^,
                     * r3^.neg` of `MKVEC.v2i16 r3, 0x0.h0, r0.h0`) */
                    let admitted = if difference {
                        ADMITTED | prod(Form::Mk, Place::NegSrc)
                    } else if arith_dir {
                        ADMITTED | prod(Form::Mk, Place::AddA) | prod(Form::Mk, Place::NegSrc)
                    } else {
                        ADMITTED
                    };
                    if f.prods & !admitted != 0 {
                        return Err(MaliError::FsOperandForm);
                    }
                    match wide_z {
                        Some((op, l)) => Some(CubeDir::PairWide(xy, op, l)),
                        None => {
                            /* a varying less a uniform
                             * ([`cube_uniform_difference`]): z a lane alone
                             * as well */
                            let z = if difference || tree_z || uniform_difference {
                                CubeLane::Node(lane_tree(f, &mut pr, nd.src[2], 0, ubo)?, Swz::H00)
                            } else {
                                cube_lane(f, &mut pr, nd.src[2], ubo)?
                            };
                            Some(CubeDir::Pair(xy, z))
                        }
                    }
                }
            }
        }
        _ => None,
    };
    /* a bias that is an fp16 tree ([`bias_fp16`]): nodes of one lane, as
     * the colour's lane alone ([`lane_tree`]), widened at the look-up
     * (deqp_texmiscres_tk_rnd_cube_bias_const's `b + 0.75`: `FADD.v2f16 r0,
     * r0^.h00, u2.w0`, `F16_TO_F32 r0, r0^.h0`) */
    let bias16 = match lone {
        Some(t) if bias_fp16(f, t.bias) => {
            let b = lane_tree(f, &mut pr, t.bias, 0, ubo)?;
            /* `b + b`, the early rules' `b * 2.0`, is the late rules' sum
             * again (deqp_texmiscres_tk_rnd_bias_sum_dead_cubes' `FADD.v2f16
             * r2, r2^.h00, r2^.h00`) */
            late_rules(&mut pr, [b, b]);
            Some(CubeLane::Node(b, Swz::H00))
        }
        _ => None,
    };
    /* a projection's lanes (s, t, the divisor), each in its form
     * ([`proj_lanes`]) */
    let proj_l = match lone {
        Some(t) if t.proj => Some(proj_lanes(f, &mut pr, f.nir.nodes[t.node as usize].src, t.bias, ubo)?),
        _ => None,
    };
    /* the discards' compares: one 16-bit lane each, its operands leaves
     * of one lane (a uniform's half, a constant, [`cmp_leaf`]), in
     * program order */
    let mut discards = [(0u32, Cmpf::Lt, [(PairId::NONE, Swz::H00); 2]); MAX_DISCARDS];
    /* per discard, `demote`: no compare ([`Fs::discard`]'s constant) */
    let mut demote = [false; MAX_DISCARDS];
    /* per discard, its compare's first operand negated */
    let mut neg_first = [false; MAX_DISCARDS];
    /* per discard, the sources of its 32-bit integer compare */
    let mut icmp = [None::<[Src; 2]>; MAX_DISCARDS];
    let mut nd = 0;
    for id in 0..f.nir.n {
        if f.nir.nodes[id].kind != Kind::Discard {
            continue;
        }
        if f.nir.nodes[id].src[0] == Val::Const(u32::MAX) {
            let zero = cmp_leaf(f, &mut pr, Val::Const(0), ubo)?;
            *discards.get_mut(nd).ok_or(MaliError::BlockTableFull)? = (disc_key(f, id), Cmpf::Eq, [zero, zero]);
            demote[nd] = true;
            nd += 1;
            continue;
        }
        let Val::Lane(cn, _) = f.nir.nodes[id].src[0] else { return Err(MaliError::DiscardForm) };
        let cmp = f.nir.nodes[cn as usize];
        /* an integer compare of uniform words and constants
         * ([`Fs::discard`]): its sources, read as they are */
        if let (Kind::Alu(Alu::Icmp(cmpf)), 32) = (cmp.kind, cmp.bits) {
            let mut s = [Src::NULL; 2];
            for (x, &v) in s.iter_mut().zip(&cmp.src[..2]) {
                *x = match v {
                    Val::Const(k) => Src::of(Idx::Const(k)),
                    Val::Lane(n, c) if f.int_word(v) => {
                        let Kind::Uniform { dword, .. } = f.nir.nodes[n as usize].kind else {
                            return Err(MaliError::Defect(Defect::IrIndex));
                        };
                        let w = ubo.word(dword + u16::from(c)).ok_or(MaliError::FsUniform)?;
                        let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
                        Src::of(Idx::Ubo { base, comp: (w - base) as u8 })
                    }
                    _ => return Err(MaliError::DiscardForm),
                };
            }
            let zero = cmp_leaf(f, &mut pr, Val::Const(0), ubo)?;
            *discards.get_mut(nd).ok_or(MaliError::BlockTableFull)? = (disc_key(f, id), cmpf, [zero, zero]);
            *icmp.get_mut(nd).ok_or(MaliError::BlockTableFull)? = Some(s);
            nd += 1;
            continue;
        }
        let Kind::Alu(Alu::Fcmp(cmpf)) = cmp.kind else { return Err(MaliError::DiscardForm) };
        /* `0.0 < x + y` of the two lanes of one aligned pair of a load:
         * `-x < y` (nir_opt_algebraic.py's `('flt', 0.0, ('fadd', a, b))`
         * to `('flt', ('fneg', a), b)`), the pair's conversion read by its
         * halves, the `fneg` a modifier (deqp_ctrlflow_disc_basic_dynamic:
         * `V2F32_TO_V2F16 r0, r0^, r1^`, `DISCARD.f32.lt r0.neg.h0, r0.h1`) */
        if let (Cmpf::Lt, Val::Const(0), Some((Alu::Fadd, [x, y, _]))) = (cmpf, cmp.src[0], f.alu_of(cmp.src[1])) {
            let lane = |v: Val| match (f.alu_of(v), f.input_lane(v)) {
                (None, Some((loc, c))) if (loc as usize) < MAX_VARYINGS => index(f, loc, c).ok(),
                _ => None,
            };
            let (Some((k, c)), Some((j, d))) = (lane(x), lane(y)) else { return Err(MaliError::DiscardForm) };
            if j != k || c % 2 != 0 || d != c + 1 {
                return Err(MaliError::DiscardForm);
            }
            let leaf = pr.push(P::Leaf(Leaf::Half { k, h: c / 2, swz: Swz::H01 }), (f.key(cmp.src[1]), 0))?;
            *discards.get_mut(nd).ok_or(MaliError::BlockTableFull)? =
                (disc_key(f, id), cmpf, [(leaf, Swz::H00), (leaf, Swz::H11)]);
            neg_first[nd] = true;
            nd += 1;
            continue;
        }
        let a = cmp_leaf(f, &mut pr, cmp.src[0], ubo)?;
        let b = cmp_leaf(f, &mut pr, cmp.src[1], ubo)?;
        *discards.get_mut(nd).ok_or(MaliError::BlockTableFull)? = (disc_key(f, id), cmpf, [a, b]);
        nd += 1;
    }
    f.npairs = pr.n;
    let alpha = match c[3] {
        Val::Const(b) => Some(f16_rtne(b).ok_or(MaliError::Fp16Inexact)?),
        _ => None,
    };
    f.alpha = alpha;
    /* a load holds the lanes read and no other; a lane converted alone and
     * in a pair is the pair's half ([`halfswap_rest::lane_form`]) */
    let mut used = [0u8; MAX_VARYINGS];
    let mut conv_form = [[None::<bool>; 4]; MAX_VARYINGS];
    for x in &pr.nodes[..pr.n] {
        /* an `exp2`'s fp32 words: read as loaded, not converted */
        if let P::Leaf(Leaf::Raw { k, h }) = *x {
            used[k as usize] |= 3 << (2 * h);
            continue;
        }
        /* a transcendental's word, or an fp32 compare's ([`Leaf::Word`]):
         * read as loaded */
        if let P::Leaf(Leaf::RawLane { k, c } | Leaf::Word { k, c }) = *x {
            used[k as usize] |= 1 << c;
            continue;
        }
        if let P::Leaf(Leaf::RawPair { k, c, d }) = *x {
            used[k as usize] |= 1 << c | 1 << d;
            continue;
        }
        let (lanes, pair) = match *x {
            P::Leaf(Leaf::Half { k, h, .. }) => ([(k, 2 * h), (k, 2 * h + 1)], true),
            P::Leaf(Leaf::Splat { k, c } | Leaf::Mk { k, c, .. } | Leaf::MkInt { k, c, .. }) => {
                ([(k, c), (k, c)], false)
            }
            /* below: a `vec2` of two lanes takes each lane's half of the
             * conversion the other leaves fix */
            P::Leaf(Leaf::Lanes { k, c, e, d }) => {
                used[k as usize] |= 1 << c;
                used[e as usize] |= 1 << d;
                continue;
            }
            _ => continue,
        };
        for (k, c) in lanes {
            used[k as usize] |= 1 << c;
            let cf = &mut conv_form[k as usize][c as usize];
            *cf = Some(halfswap_rest::lane_form(*cf, pair));
        }
    }
    /* a `vec2` of two lanes ([`Leaf::Lanes`]) reads its lanes from their
     * pairs' conversions where another leaf converts the pair
     * (deqp_constop_matrix_preinc_mediump_mat3_fs: `MKVEC.v2i16 r1,
     * r1^.h1, r2.h0` of the `V2F32_TO_V2F16`s), each alone otherwise (78's
     * packed matrix) */
    for x in &pr.nodes[..pr.n] {
        if let P::Leaf(Leaf::Lanes { k, c, e, d }) = *x {
            for (k, c) in [(k, c), (e, d)] {
                let cf = &mut conv_form[k as usize][c as usize];
                if cf.is_none() {
                    *cf = Some(false);
                }
            }
        }
    }
    /* the load whose converted pair is a computed coordinate's that the
     * colour reads too ([`varying_coord_tree`]'s shared pair) */
    let coord_load = match coord {
        Some((xy, true)) if varying_coord_tree(&pr, xy) => match pr.nodes[xy.ix()] {
            P::Op(Alu::Ffma, [a, ..]) => match pr.nodes[a.ix()] {
                P::Leaf(Leaf::Half { k, .. }) => Some(k),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    let conv_order = conversion_order(f, &pr, roots, coord_load, &mut conv_form)?;
    /* a coordinate is read as fp32, not converted (one load may be the
     * coordinate of several look-ups: texmore_2's `@r0:r1`) */
    /* a coordinate in lanes 1 and 2 shares its load with lane 0, which
     * the colour converts (gm2_tc425_1: `FADD.f32 r0.h0, r0^, 0x0.neg` of
     * Color's one component beside the coordinate's `MOV.i32 r4, r1^`,
     * `MOV.i32 r5, r2^`): only its own lanes must stay unconverted */
    let own = |t: &TexLookup| if t.load_lane == 1 { 6u8 } else { 0xf };
    if f.live_look_ups().any(|(_, t)| t.load.is_some_and(|k| used[k as usize] & own(t) != 0)) {
        return Err(MaliError::TexCoordShared);
    }
    for (_, t) in f.live_look_ups() {
        if let Some(k) = t.load {
            if t.load_lane == 1 {
                used[k as usize] |= 6;
            } else {
                used[k as usize] = 3;
            }
        }
    }
    /* so are a cube direction's raw lanes (varyconst_101_cubebias) */
    if let Some(CubeDir::Raw(lanes)) = cube {
        /* (an fp32 lane's leaves, each word once: allf11's `b.y` beside
         * `int(c)`) */
        let mut wide = [(0u8, 0u8); 8];
        let mut nw = 0;
        for l in lanes {
            if let RawLane::Wide(v) = l {
                let from = nw;
                nw = cube_wide_reads(f, v, &mut wide, nw);
                for i in from..nw {
                    if wide[..from].contains(&wide[i]) {
                        return Err(MaliError::TexCoord);
                    }
                }
            }
        }
        for (loc, c) in wide[..nw].iter().copied() {
            let (k, lane) = index(f, loc, c)?;
            if used[k as usize] & (1 << lane) != 0 {
                return Err(MaliError::TexCoordShared);
            }
            used[k as usize] |= 1 << lane;
        }
        for l in lanes {
            let Some((loc, c)) = l.load_lane() else { continue };
            let (k, lane) = index(f, loc, c)?;
            if used[k as usize] & (1 << lane) != 0 {
                return Err(MaliError::TexCoordShared);
            }
            used[k as usize] |= 1 << lane;
        }
    }
    /* and a 2D coordinate's ([`coord_2d_raw`]) */
    for (i, l) in coord_raw.into_iter().flatten().enumerate() {
        let CoordLane::Input(loc, c) = l else { continue };
        /* one lane in both (`vec2(b)`) is one word read twice */
        if i == 1 && matches!(coord_raw, Some([CoordLane::Input(a, b), _]) if (a, b) == (loc, c)) {
            continue;
        }
        let (k, lane) = index(f, loc, c)?;
        if used[k as usize] & (1 << lane) != 0 {
            return Err(MaliError::TexCoordShared);
        }
        used[k as usize] |= 1 << lane;
    }
    /* a lane that a cube direction's fp16 pair converts and a raw read
     * takes as the load's word too: the conversion leaves the word live
     * (deqp_texcube_arith_129's `c` in x and z: `FADD.f32 r4.h0, r1, 0x0.neg`,
     * then z's `FADD.f32 r1, r4^, r1^`), for the 8.8 chain as well (deqp_tc5_rnd_126's bias `h`,
     * `FADD.f32 r4.h0, r1, 0x0.neg` then `FMA.f32.clamp_m1_1 r1, r1^, ..`) */
    let pair_reads = |k: u8, lane: u8| {
        let mut tree = [false; MAX_PAIRS];
        if let Some(CubeDir::Pair(xy, _) | CubeDir::PairWide(xy, ..)) = cube {
            mark(&pr, xy, &mut tree);
        }
        (0..pr.n).any(|i| tree[i] && leaf_lanes(&pr.nodes[i]).contains(&Some((k, lane))))
    };
    /* and a direction's fp32 z of two raw lanes ([`CubeDir::PairWide`]) */
    if let Some(CubeDir::PairWide(_, _, l)) = cube {
        for (i, (loc, c)) in l.into_iter().enumerate() {
            if i == 1 && l[0] == l[1] {
                continue;
            }
            let (k, lane) = index(f, loc, c)?;
            if used[k as usize] & (1 << lane) != 0 && !pair_reads(k, lane) {
                return Err(MaliError::TexCoordShared);
            }
            used[k as usize] |= 1 << lane;
        }
    }
    /* and a bias's lanes read from a varying ([`bias_raw_lanes`]) */
    let raw_bias = lone.map_or([None; 2], |t| bias_raw_lanes(f, t.bias));
    /* a projection's raw lanes (s, t, the divisor; [`TexLookup::proj`]) */
    let proj = proj_raw(proj_l);
    if lone.is_none() && f.live_look_ups().any(|(_, t)| t.proj) {
        return Err(MaliError::TexCount);
    }
    for (loc, c) in proj.into_iter().flatten() {
        let (k, lane) = index(f, loc, c)?;
        if used[k as usize] & (1 << lane) != 0 {
            return Err(MaliError::TexCoordShared);
        }
        used[k as usize] |= 1 << lane;
    }
    if lone.is_none() && f.live_look_ups().any(|(_, t)| t.bias != Val::Undef) {
        return Err(MaliError::TexCount);
    }
    /* a bias's one raw lane that a computed 2D coordinate's pair converts
     * too is the load's word read by both, the conversion leaving it live
     * (deqp_tex2dc_rnd_diff_bias_shared's `texture2D(a, vec2(b, d) - vec2(b,
     * c), b)`: `FADD.f32 r1.h0, r0, 0x0.neg`, then the 8.8 chain of `r0^`) */
    let coord_reads = |k: u8, lane: u8| {
        let mut tree = [false; MAX_PAIRS];
        if let Some((xy, true)) = coord {
            mark(&pr, xy, &mut tree);
        }
        (0..pr.n).any(|i| tree[i] && leaf_lanes(&pr.nodes[i]).contains(&Some((k, lane))))
    };
    /* or that a cube direction's `float(int(v))` rounds: `FROUND.f32.rtz
     * r2, r1` leaves the word live for the 8.8 chain (deqp_tc5_rnd_39's
     * `vec3(f, float(false), int(e))` with the bias `e`) */
    let trunc_reads = |k: u8, lane: u8| {
        matches!(cube, Some(CubeDir::Raw(lanes)) if lanes.iter().any(|l| match *l {
            RawLane::Trunc(loc, c) => index(f, loc, c).is_ok_and(|j| j == (k, lane)),
            _ => false,
        }))
    };
    for (loc, c) in raw_bias.into_iter().flatten() {
        let (k, lane) = index(f, loc, c)?;
        let shared = raw_bias[1].is_none() && (coord_reads(k, lane) || trunc_reads(k, lane) || pair_reads(k, lane));
        if used[k as usize] & (1 << lane) != 0 && !shared {
            return Err(MaliError::TexCoordShared);
        }
        used[k as usize] |= 1 << lane;
    }
    /* a load holds the lanes read, and beside them only lanes the link
     * keeps ([`FsVarying::whole`]: 78's v4 load, of which lanes 0 and 3
     * are read). A lane past the load is this back end's defect; a lane
     * read through a form these leaves do not name, a form no reference
     * draws */
    for (k, v) in f.varyings[..f.nvar].iter().enumerate() {
        let full = (1u8 << v.comps) - 1;
        if used[k] & !full != 0 {
            return Err(MaliError::Defect(Defect::IrIndex));
        }
        if used[k] == 0 || (used[k] != full && !v.whole) {
            return Err(MaliError::FsVaryingLoad);
        }
    }
    let mut live = [false; MAX_PAIRS];
    let cube_nodes = cube
        .map(|d| match d {
            CubeDir::Pair(xy, z) => [Some(xy), z.node(), None],
            CubeDir::PairWide(xy, ..) => [Some(xy), None, None],
            CubeDir::Raw(l) => l.map(|l| match l {
                RawLane::Node(x, _) => Some(x),
                _ => None,
            }),
            CubeDir::Face(l) => l.map(CubeLane::node),
        })
        .into_iter()
        .flatten()
        .flatten()
        .chain(bias16.and_then(CubeLane::node));
    let cmp_nodes = discards[..nd].iter().flat_map(|d| d.2.map(|x| x.0));
    for r in roots.into_iter().chain(coord.map(|c| c.0)).chain(cube_nodes).chain(cmp_nodes) {
        mark(&pr, r, &mut live);
    }
    for r in proj_nodes(proj_l).into_iter().flatten() {
        mark(&pr, r, &mut live);
    }
    /* events: (key, pair, what, its index): a load, the look-up, the
     * indexed read, an operation, in this order where their places are
     * equal */
    const LOAD: u8 = 0;
    const TEX: u8 = 1;
    const OFFSET: u8 = 2;
    const UBO: u8 = 3;
    const NODE: u8 = 4;
    const DISCARD: u8 = 5;
    const FRAG: u8 = 6;
    const FRAG_WORD: u8 = 7;
    /* a load's conversion at a later variable's first read, before
     * anything else there ([`Conversions::later`]) */
    const CONV: u8 = 8;
    /* a cube direction's int uniform lane converted ([`RawLane::Int`]) */
    const CUBE_INT: u8 = 9;
    /* in the scratch arena, as the graph's own tables are ([`Pairs::new`]) */
    let events = scratch
        .alloc_filled(
            MAX_VARYINGS + MAX_PAIRS + MAX_LOOK_UPS + 3 + 2 * MAX_UBO_READS + MAX_DISCARDS + 11,
            (0u32, 0u8, LOAD, 0u16),
        )
        .map_err(|_| MaliError::OutOfScratch)?;
    let mut ne = 0;
    for (i, l) in conv_order.later[..conv_order.n_later].iter().enumerate() {
        events[ne] = (l.0, 0, CONV, i as u16);
        ne += 1;
    }
    for (k, d) in discards[..nd].iter().enumerate() {
        events[ne] = (d.0, 0, DISCARD, k as u16);
        ne += 1;
    }
    /* a load only the colour's own conversions read stands before the
     * first of them, at the store ([`conversion_order`]; `nir_opt_move`
     * sinks it there, fsconv_slot: d.y's slot 1 first); any other where
     * its first read stands */
    /* a coordinate's load that a 2D look-up with a uniform's bias reads
     * alone: `nir_opt_move` sinks it to the look-up, after the bias's
     * widening, which `va_lower_tex`'s 8.8 chain follows (deqp_texlook
     * _mip_bias_ll: `F16_TO_F32 r0, u4.w0.h0`, the chain, then
     * `LD_VAR_BUF_IMM ... .v2`); it is made in the look-up's event */
    /* the raw lanes of a 2D look-up's computed coordinate, as loads */
    let coord_loads = coord_raw.map_or([None; 2], |l| {
        l.map(|l| match l {
            CoordLane::Input(loc, c) => index(f, loc, c).ok().map(|(k, _)| k),
            _ => None,
        })
    });
    /* a load that only a cube direction's fp32 z reads
     * ([`CubeDir::PairWide`]): sunk to the z's row, after the pair's
     * `f2f32`s (deqp_tc5_rnd_126: `F16_TO_F32 r2, r2^.h1`, then
     * `LD_VAR_BUF_IMM ... index:0x10` and `FADD.f32 r0, r0^, r4^`) */
    let pairwide_late = || {
        let Some(CubeDir::PairWide(_, _, l)) = cube else { return None };
        let alone = |k: u8| {
            conv_order.at_load[k as usize][0] == NO_LANE
                && !conv_order.at_store[..conv_order.n].iter().any(|s| s.0 == k)
                && lone.is_some_and(|t| t.load != Some(k))
        };
        let ks = l.map(|(loc, c)| index(f, loc, c).ok().map(|(k, _)| k));
        match ks {
            [Some(a), Some(b)] if alone(a) && (a == b || !alone(b)) => Some(a),
            [Some(a), Some(b)] if alone(b) && !alone(a) => Some(b),
            _ => None,
        }
    };
    /* a direction of three constants whose bias is a varying's lane, the
     * load's only reader: sunk to the bias's 8.8 chain, after the cube rows
     * (deqp_tc5_rnd_20's `textureCube(a, c, float(b))` of a constant `c`:
     * `CUBE_TSEL`, the `FMA`s and `MUX.i32.bit`, then `LD_VAR_BUF_IMM` and
     * `FMA.f32.clamp_m1_1`) */
    let words_dir = matches!(cube, Some(CubeDir::Raw(l)) if l.iter().all(|l| matches!(l, RawLane::F32(_))));
    let words_late = || {
        let t = lone?;
        let (loc, c) = bias_lane(f, t.bias)?;
        let (k, _) = index(f, loc, c).ok()?;
        (words_dir
            && t.load != Some(k)
            && conv_order.at_load[k as usize][0] == NO_LANE
            && !conv_order.at_store[..conv_order.n].iter().any(|s| s.0 == k))
        .then_some(k)
    };
    let late_load = match lone {
        Some(_) if pairwide_late().is_some() => pairwide_late(),
        Some(_) if words_late().is_some() => words_late(),
        /* a load that only the raw words of a computed 2D coordinate's
         * look-up read (the coordinate's lanes, [`coord_2d_raw`], and the
         * bias's, [`bias_raw_lanes`]): `nir_opt_move` sinks it to the
         * look-up, after the conversions that are instructions before it,
         * the coordinate pair's `f2f32`s (deqp_tex2dc_rnd_prod_bias_lane:
         * `F16_TO_F32 r1, r0.h0`, `F16_TO_F32 r0, r0^.h1`, then
         * `LD_VAR_BUF_IMM ... index:0x10` and the 8.8 chain). Two such
         * loads have no reference */
        Some(t) if t.cube.is_none() && !t.proj && (coord.is_some() || coord_raw.is_some()) => {
            let bias_loads = raw_bias.map(|l| l.and_then(|(loc, c)| index(f, loc, c).ok().map(|(k, _)| k)));
            let mut late = None;
            for k in coord_loads.into_iter().chain(bias_loads).flatten() {
                let alone = conv_order.at_load[k as usize][0] == NO_LANE
                    && !conv_order.at_store[..conv_order.n].iter().any(|s| s.0 == k);
                match late {
                    _ if !alone => {}
                    None => late = Some(k),
                    Some(j) if j == k => {}
                    Some(_) => return Err(MaliError::FsVaryingLoad),
                }
            }
            late
        }
        Some(TexLookup { coord: TexCoord::Varying(_), load: Some(k), bias, .. })
            if bias != Val::Undef
                && raw_bias == [None; 2]
                && conv_order.at_load[k as usize][0] == NO_LANE
                && !conv_order.at_store[..conv_order.n].iter().any(|s| s.0 == k) =>
        {
            Some(k)
        }
        /* a projection's divisor whose load nothing else reads, after a
         * computed bias: sunk to the reciprocal, after the bias's value
         * (deqp_texmiscres_tk_rnd_proj_bias_whole: `FADD.f32 r0, r1^, r0^`,
         * then `LD_VAR_BUF_IMM ... index:0x10` and `FRCP.f32`) */
        Some(t) if t.proj && (bias_pair(f, t.bias).is_some() || bias_fp16(f, t.bias)) => {
            let (loc, c) = proj[2].ok_or(MaliError::TexCoord)?;
            let (k, _) = index(f, loc, c)?;
            let other = raw_bias.into_iter().flatten().chain(proj.into_iter().take(2).flatten());
            let shared = other.map(|(loc, c)| index(f, loc, c)).any(|j| j.is_ok_and(|(j, _)| j == k));
            (!shared
                && conv_order.at_load[k as usize][0] == NO_LANE
                && !conv_order.at_store[..conv_order.n].iter().any(|s| s.0 == k))
            .then_some(k)
        }
        /* a load only a bias's raw pair reads ([`bias_pair`]): sunk to the
         * pair's row, after a cube direction's own rows
         * (deqp_texmiscres_fcm_rnd_cube_bias_neg: the direction's
         * `F16_TO_F32`s, then `LD_VAR_BUF_IMM` of `b` and `FMA.f32 r2, r2^,
         * r2^`) */
        Some(t) if bias_pair(f, t.bias).is_some() && !t.proj => {
            let lanes = raw_bias.into_iter().flatten().map(|(loc, c)| index(f, loc, c));
            let mut ks = lanes.map(|j| j.map(|(k, _)| k));
            let k = ks.next().ok_or(MaliError::Defect(Defect::IrIndex))??;
            let same = ks.all(|j| j.is_ok_and(|j| j == k));
            let cube_raw = matches!(cube, Some(CubeDir::Raw(lanes)) if lanes.iter().any(|l| match l.load_lane() {
                Some((loc, c)) => index(f, loc, c).is_ok_and(|(j, _)| j == k),
                None => false,
            }));
            (same
                && !cube_raw
                && t.load != Some(k)
                && conv_order.at_load[k as usize][0] == NO_LANE
                && !conv_order.at_store[..conv_order.n].iter().any(|s| s.0 == k))
            .then_some(k)
        }
        _ => None,
    };
    let raw_read = |k: usize| {
        f.live_look_ups().any(|(_, t)| t.load == Some(k as u8))
            || matches!(cube, Some(CubeDir::Raw(lanes)) if lanes.iter().any(|l| match l.load_lane() {
                Some((loc, c)) => index(f, loc, c).is_ok_and(|(j, _)| j as usize == k),
                None => false,
            }))
            || raw_bias
                .into_iter()
                .flatten()
                .chain(proj.into_iter().flatten())
                .any(|(loc, c)| index(f, loc, c).is_ok_and(|(j, _)| j as usize == k))
            || coord_loads.contains(&Some(k as u8))
            /* (an operation's fp32 word of the load, beside the colour's own
             * lane of it, [`wide_colour_lanes`]; one an int uniform's
             * product reads alone is loaded at that product, below) */
            || (0..pr.n).any(|i| {
                live[i]
                    && matches!(pr.nodes[i], P::Leaf(Leaf::Word { k: j, .. }) if j as usize == k)
                    && (0..pr.n).any(|u| {
                        live[u]
                            && matches!(pr.nodes[u], P::Op(a, s) if s[..a.arity().min(3)].contains(&PairId::new(i)))
                            && int_word_product(&pr, PairId::new(u)).is_none()
                    })
            })
    };
    for (k, v) in f.varyings[..f.nvar].iter().enumerate() {
        let at_store = conv_order.at_store[..conv_order.n].iter().any(|s| s.0 as usize == k);
        if conv_order.at_load[k][0] == NO_LANE && at_store && !raw_read(k) {
            continue;
        }
        if late_load == Some(k as u8) {
            continue;
        }
        /* a slot that holds a matrix varying's lanes stands before every
         * other load and every node, in the slots' order: GLSL's link
         * unpacks a matrix varying where `main` starts
         * (`lower_packed_varyings`, as [`select_highp`]'s loads), and its
         * `f2fmp` there keeps the load from sinking to a later reader
         * (deqp_fcr4_vec2_mat2_mul_lp's `v_coords * v_mat2`: the matrix's
         * load at index 0x0 and its two conversions, then `v_coords` at
         * 0x10, though the product reads `v_coords` first) */
        /* an unrolled loop's array element stands at its first reader
         * ([`unrolled_element`]) */
        let first_reader = || {
            let reads = |s: PairId| match pr.nodes[s.ix()] {
                P::Leaf(Leaf::Pack { x, y }) => [x, y]
                    .iter()
                    .any(|&h| leaf_lanes(&pr.nodes[h.ix()]).iter().flatten().any(|&(j, _)| j as usize == k)),
                n => leaf_lanes(&n).iter().flatten().any(|&(j, _)| j as usize == k),
            };
            (0..pr.n)
                .filter(|&i| {
                    live[i] && matches!(pr.nodes[i], P::Op(a, s) if s[..a.arity().min(3)].iter().any(|&s| reads(s)))
                })
                .map(|i| pr.place[i].0)
                .min()
        };
        events[ne] = if matrix_slot(f, v.location) {
            (0, (v.offset / 16).min(255) as u8, LOAD, k as u16)
        } else if let Some(at) = first_reader().filter(|&at| at > v.key() && unrolled_element(f, k)) {
            (at, 0, LOAD, k as u16)
        } else {
            (v.key(), 0, LOAD, k as u16)
        };
        ne += 1;
    }
    /* `pow(a, y)` of two loads' fp32 words ([`Leaf::RawLane`]), each load
     * read by it alone and converted nowhere: `nir_opt_move` walks the
     * block backwards and puts each load right before the one `fpow`, so
     * the loads stand in the reverse of their order, `y`'s first
     * (deqp_arith_op_exponential_pow_fs_mediump: index 0x10, then 0x0) */
    for i in (0..pr.n).filter(|&i| live[i]) {
        let P::Op(Alu::Fpow, [a, y, _]) = pr.nodes[i] else { continue };
        let (P::Leaf(Leaf::RawLane { k: ka, .. }), P::Leaf(Leaf::RawLane { k: ky, .. })) =
            (pr.nodes[a.ix()], pr.nodes[y.ix()])
        else {
            continue;
        };
        let alone = |k: u8| {
            let raw = (0..pr.n)
                .filter(|&j| live[j] && matches!(pr.nodes[j], P::Leaf(Leaf::RawLane { k: l, .. }) if l == k))
                .count();
            let at_store = conv_order.at_store[..conv_order.n].iter().any(|s| s.0 == k);
            raw == 1 && conv_order.at_load[k as usize][0] == NO_LANE && !at_store
        };
        if ka == ky || !alone(ka) || !alone(ky) {
            continue;
        }
        let at = |k: u8| events[..ne].iter().position(|e| e.2 == LOAD && e.3 == u16::from(k));
        if let (Some(ea), Some(ey)) = (at(ka), at(ky)) {
            if events[ea].0 < events[ey].0 {
                (events[ea].0, events[ey].0) = (events[ey].0, events[ea].0);
            }
        }
    }
    /* the narrowed position, where gl_FragCoord is read (its fp32 build,
     * the narrowings and the word: [`frag16`]; the lanes alone for a
     * derivative, [`frag16_lanes`]) */
    let frag_word = (0..pr.n).any(|i| live[i] && pr.nodes[i] == P::Leaf(Leaf::Frag));
    let frag_lane = (0..pr.n).any(|i| live[i] && matches!(pr.nodes[i], P::Leaf(Leaf::FragLane(_))));
    if let (Some([x, _]), true) = (f.frag16, frag_word || frag_lane) {
        events[ne] = (f.key(x), 0, FRAG, 0);
        ne += 1;
        if frag_word {
            events[ne] = (f.key(x), 0, FRAG_WORD, 0);
            ne += 1;
        }
    }
    let key_of = |at: u16| f.keys.get(at as usize).copied().ok_or(MaliError::Defect(Defect::IrIndex));
    /* a look-up of an unrolled pass stands among the pass's nodes, which
     * all stand where the loop's last instruction does ([`walk_loop`],
     * [`Fs::key`]): after its computed coordinate, before the discard that
     * reads its texel (deqp_irx_disc_static_loop_texture: `FMA.v2f16` of
     * `v_coords.xy*0.25+0.5`, then `TEX_SINGLE`, then `DISCARD`) */
    let unrolled = |t: &TexLookup| f.origin[t.node as usize] != t.at;
    /* a cube direction's int uniform lane: its `i2f32` stands where its IR
     * instruction does, before a varying's load a later lane reads
     * (deqp_texcoord_rnd_int_lane's `vec3(d, c, int(b))`: `S32_TO_F32 r0,
     * u2.w0`, then `LD_VAR_BUF_IMM`) */
    if let (Some(CubeDir::Raw(lanes)), Some(t)) = (cube, lone) {
        let src = f.nir.nodes[t.node as usize].src;
        for (i, l) in lanes.iter().enumerate() {
            if matches!(l, RawLane::Int { .. }) && !(0..i).any(|j| src[j] == src[i]) {
                events[ne] = (f.key(src[i]), 0, CUBE_INT, i as u16);
                ne += 1;
            }
        }
    }
    for (j, t) in f.live_look_ups() {
        let at = if unrolled(t) { f.key(Val::Lane(t.node, 0)) } else { key_of(t.at)? };
        events[ne] = (at, 0, TEX, j as u16);
        ne += 1;
    }
    /* the indexed vec4 element the colour reads (its lanes in a live pair),
     * where its IR instruction stands */
    let vec4 = f.nubo == 1 && f.ubo_comps(f.ubo_idx[0]) == 4;
    let ubo_leaf = |i: usize| matches!(pr.nodes[i], P::Leaf(Leaf::Ubo(_) | Leaf::UboLane(_)));
    /* one only the colour's words read is sunk to the store, after the
     * colour's conversions (`nir_opt_move` of `load_ubo`, bifrost_nir.c
     * :380-381; uniidx_j: `V2F32_TO_V2F16` of `v_color.rg`, then the
     * element's address and load) */
    let ubo_at_store = vec4 && (0..pr.n).filter(|&i| ubo_leaf(i)).all(|i| roots.contains(&PairId::new(i)));
    if vec4 && !ubo_at_store && (0..pr.n).any(ubo_leaf) {
        events[ne] = (key_of(f.origin[f.ubo_idx[0] as usize])?, 0, UBO, 0);
        ne += 1;
    }
    /* each float array read the colour reads: its offset where its IR
     * instruction stands, its load moved down to just before its first
     * reader (`nir_opt_move` of `load_ubo`, bifrost_nir.c; case108_uniidx:
     * the offsets of the first two reads, then both loads, then their sum) */
    for k in 0..f.nubo.min(MAX_UBO_READS) {
        let read = |i: usize| match pr.nodes[i] {
            P::Leaf(Leaf::UboHalf(r) | Leaf::UboWord(r, _)) => r == k as u8,
            _ => false,
        };
        if vec4 || !(0..pr.n).any(|i| live[i] && read(i)) {
            continue;
        }
        let at = key_of(f.origin[f.ubo_idx[k] as usize])?;
        events[ne] = (at, 0, OFFSET, k as u16);
        ne += 1;
        /* a read only the colour's word reads is loaded at the word (after
         * ATEST, [`select`]'s words) */
        let first = (0..pr.n)
            .filter(|&i| match pr.nodes[i] {
                P::Op(op, s) => live[i] && s[..op.arity()].iter().any(|&y| read(y.ix())),
                _ => false,
            })
            .map(|i| pr.place[i])
            .min();
        if let Some(first) = first {
            events[ne] = (first.0, first.1, UBO, k as u16);
            ne += 1;
        }
    }
    for i in 0..pr.n {
        if live[i] && matches!(pr.nodes[i], P::Op(..)) {
            events[ne] = (pr.place[i].0, pr.place[i].1, NODE, i as u16);
            ne += 1;
        }
    }
    let events = &mut events[..ne];
    /* an fneg the fusion made stands before its ffma: the index, last, keeps
     * the order the events were made in (no_std has no stable sort) */
    /* gl_FragCoord.z of a mediump shader after the narrowed x and y read
     * with it: `vec4(u2f32(load_pixel_coord), z, w)`, narrowed lane after
     * lane, and x and y's word after them (deqp_misc_fragcoord_xyz: x, y's
     * `FADD.f32 .h0`, then z's `LD_VAR_SPECIAL` and its own, then the
     * `MKVEC.v2i16` of x and y) */
    let frag_event = events.iter().any(|e| e.2 == FRAG);
    let rank = |e: &(u32, u8, u8, u16)| match e.2 {
        CONV => 0,
        LOAD if frag_event && f.varyings[e.3 as usize].location == FRAG_Z => 2 * (FRAG + 2),
        FRAG_WORD => 2 * (FRAG + 3),
        /* an unrolled pass's look-up after the pass's nodes (above) */
        TEX if f.look_ups.get(e.3 as usize).is_some_and(unrolled) => 2 * (NODE + 1) + 1,
        w => 2 * (w + 1),
    };
    let org = |e: &(u32, u8, u8, u16)| if e.2 == NODE { pr.org[e.3 as usize] } else { 0 };
    events.sort_unstable_by_key(|e| (e.0, org(e), e.1, rank(e), e.3));
    let mut lv = Leaves {
        conv: [[None; 4]; MAX_VARYINGS],
        conv_hi: [0; MAX_VARYINGS],
        conv_swap: conv_order.swap,
        raw: [[None; 4]; MAX_VARYINGS],
        tex: [[None; 4]; MAX_LOOK_UPS],
        ubo: *ubo,
        ubo_words: [None; 2],
        ubo_off: [None; MAX_UBO_READS],
        ubo_half: [None; MAX_UBO_READS],
        ubo_lanes: [[None; 4]; MAX_UBO_READS],
        desc: [[None; 2]; MAX_SIZE_QUERIES],
        frag: None,
        frag_lanes: [None; 2],
    };
    let val = scratch.alloc_filled(MAX_PAIRS, None::<Src>).map_err(|_| MaliError::OutOfScratch)?;
    let mut rows = 0u128;
    let mut texel = None;
    /* the rows of a cube direction's int uniform lanes ([`CUBE_INT`]) */
    let mut cube_int = [None::<Src>; 3];
    /* the lazy loads' conversions not made yet ([`Conversions::lazy`]),
     * one bit per first lane */
    let mut pending = [0u8; MAX_VARYINGS];
    for (k, m) in pending.iter_mut().enumerate().take(f.nvar) {
        if conv_order.lazy[k] {
            for &c in conv_order.at_load[k].iter().take_while(|&&c| c != NO_LANE) {
                *m |= 1 << c;
            }
        }
    }
    let mut flush = |p: &mut Prog<'_>, lv: &mut Leaves, rows: &mut u128, reads: &dyn Fn(u8, u8) -> bool| {
        for k in 0..f.nvar {
            for &c in conv_order.at_load[k].iter().take_while(|&&c| c != NO_LANE) {
                let pair = conv_form[k][c as usize] == Some(true);
                if pending[k] & 1 << c != 0 && (reads(k as u8, c) || (pair && reads(k as u8, c + 1))) {
                    pending[k] &= !(1 << c);
                    /* the pair's odd lane read first: its `f2fmp` stands
                     * first, and `nir_opt_vectorize` keeps the first one's
                     * lane low (deqp_mixcol_lz_rnd_other's `vec4(d, c, b,
                     * a)` of `b`, `d` packed as x, y: `V2F32_TO_V2F16 r0,
                     * r1^, r0^`) */
                    if pair && c & 1 == 0 && !reads(k as u8, c) && !wide_varying_lane(f, k, c + 1) {
                        lv.conv_swap[k] |= 1 << c;
                    }
                    conversion(p, f, k, c, &conv_form, lv, rows)?;
                }
            }
        }
        Ok::<(), MaliError>(())
    };
    let late_conv = roots.iter().find_map(|&r| match pr.nodes[r.ix()] {
        P::Leaf(Leaf::MkInt { k, c, add: Some(_), .. }) => Some((k, c)),
        _ => None,
    });
    /* a computed 2D coordinate's pair widened before its bias's tree: the
     * coordinate argument's `f2f32`s are instructions before the bias
     * argument's (deqp_texmiscres_tk_rnd_bias_sum_dead_cubes:
     * `FADD_IMM.v2f16`, the two `F16_TO_F32`, then the bias's `FADD.f32
     * r2.h0` and `FADD.v2f16`). A bias made in a statement of its own
     * between the coordinate's and the look-up has no reference: Mesa's
     * `f2f32`s then stand at the call, after it */
    let mut bias_tree = [false; MAX_PAIRS];
    if let Some(b) = bias16.and_then(CubeLane::node) {
        mark(&pr, b, &mut bias_tree);
    }
    let mut coord_wide = None::<[Src; 2]>;
    /* a projection's trees, and its variables' conversions in the order
     * the coordinate reads them ([`proj_reads`]), made before its first row */
    let mut proj_tree = [false; MAX_PAIRS];
    for r in proj_nodes(proj_l).into_iter().flatten() {
        mark(&pr, r, &mut proj_tree);
    }
    let mut proj_order = lone.filter(|t| t.proj).map(|t| proj_reads(f, f.nir.nodes[t.node as usize].src));
    /* so are a cube direction's fp16 lanes ([`RawLane::Node`]): their
     * `f2f32`s before the bias's tree (deqp_tc5_rnd_58's `6 + l`:
     * `F16_TO_F32 r1, r1^.h0`, then the bias's `FADD.v2f16 r0, u2.w1,
     * r0^.neg.h00`) */
    let mut cube_wide = [None::<Src>; 3];
    /* the fp32 `exp2` lanes ([`Leaf::Exp32`]): the operations where the
     * expression stands, before every event (deqp_fexp2w32_exp2_intprod:
     * the expansion, then the varying's load); each narrowing in the
     * colour's lane order, so here when no lane ahead of it is converted
     * at the store (deqp_fexp2w32_exp2_int's `LDEXP.f32`, `FADD.f32
     * r0.h0`, then the varying's load and narrowing) and after the
     * store's narrowings otherwise (deqp_fexp2w32_exp_int_lane) */
    let mut exp32 = [(0u8, Src::NULL, false); 4];
    let mut nexp32 = 0;
    let colour = f.colour.ok_or(MaliError::NoColour)?;
    for (i, v) in colour.iter().enumerate() {
        let Some((Alu::Fexp2, [x, ..])) = f.alu_of(*v) else { continue };
        let Some((d, k)) = super::instr_builtin::exp2_wide32(f, x) else { continue };
        let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
        let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
        let leaf = P::Leaf(Leaf::Exp32 { base, comp: (w - base) as u8, k });
        let Some(n) = (0..pr.n).find(|&j| pr.nodes[j] == leaf) else { continue };
        if val[n].is_some() || exp32[..nexp32].iter().any(|e| e.0 as usize == n) {
            continue;
        }
        let u = Src::of(Idx::Ubo { base, comp: (w - base) as u8 });
        let r = match k {
            /* `bi_ldexp_to` (bifrost_compile.c:2957-2960), a row NIR
             * alone makes ([`emit::NIR_ONLY`]) */
            None => Src::ssa(alu(p, Op::LdexpF32, &[Src::of(Idx::Const(F32_ONE)), u])?),
            Some((k, first)) => {
                let i = Src::ssa(row(p, &mut rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &[u])?);
                let s = if first { [Src::of(Idx::Const(k)), i] } else { [i, Src::of(Idx::Const(k))] };
                let m = Src::ssa(row(p, &mut rows, Row { op: Alu::Fmul, bits: 32, width: 1 }, &s)?);
                Src::ssa(exp2_rows(p, m, Src::of(Idx::Const(F32_ONE)))?)
            }
        };
        let early = colour[..i].iter().all(|l| matches!(l, Val::Const(_)) || l == v);
        exp32[nexp32] = (n as u8, r, early);
        nexp32 += 1;
    }
    for &(n, r, early) in &exp32[..nexp32] {
        if early {
            val[n as usize] = Some(Src::ssa(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[r])?));
        }
    }
    for &(_, _, what, x) in events.iter() {
        /* the event's index as a load's or a look-up's, and as a node's
         * (`what == NODE`) */
        let (x8, xn) = (u8::try_from(x).unwrap_or(u8::MAX), PairId::new(usize::from(x)));
        if what == NODE && proj_tree[x as usize] {
            for m in proj_order.take().iter().flatten() {
                flush(p, &mut lv, &mut rows, &|k, c| m[k as usize] >> c & 1 != 0)?;
            }
        }
        if let (NODE, Some(CubeDir::Raw(lanes))) = (what, cube) {
            if bias_tree[x as usize] && cube_wide.iter().all(Option::is_none) {
                for i in 0..3 {
                    let RawLane::Node(n, swz) = lanes[i] else { continue };
                    if bias_tree[n.ix()] || val[n.ix()].is_none() {
                        continue;
                    }
                    let same = (0..i).find(|&j| matches!(lanes[j], RawLane::Node(m, t) if (m, t) == (n, swz)));
                    cube_wide[i] = match same {
                        Some(j) => cube_wide[j],
                        None => {
                            let w = operand(&pr, n, &lv, val)?.swz(swz);
                            Some(Src::ssa(row(p, &mut rows, Row { op: Alu::F2f32, bits: 32, width: 1 }, &[w])?))
                        }
                    };
                }
            }
        }
        if let (NODE, Some((r, true)), None) = (what, coord, coord_wide) {
            if bias_tree[x as usize] && !bias_tree[r.ix()] && val[r.ix()].is_some() {
                let w = operand(&pr, r, &lv, val)?;
                let wide = Row { op: Alu::F2f32, bits: 32, width: 1 };
                let a = Src::ssa(row(p, &mut rows, wide, &[w.swz(Swz::H00)])?);
                let b = Src::ssa(row(p, &mut rows, wide, &[w.swz(Swz::H11)])?);
                coord_wide = Some([a, b]);
            }
        }
        /* a lazy conversion before the first operation that reads it, and
         * every one left before any other event that reads lanes (a
         * load, and another load's conversion at a later variable's first
         * read, read none) */
        match (what, pr.nodes[x as usize]) {
            /* (before a later variable's load, under a cube direction of
             * fp16 arithmetic ([`CubeDir::PairWide`], [`CubeDir::Pair`]
             * with a computed z): the lazy conversions of the variables
             * read before it, each `f2fmp` at its variable's first read
             * (deqp_texcoord_rnd_bias_const's `d - vec3(0, c, b)`: both
             * conversions of `d` and `c`'s load, then `b`'s load).
             * Elsewhere a slot of several scalars whose load stands before
             * the later load has its `f2fmp` right after its own load, a
             * dead first read of a variable placing it too (Mesa 26.2.1's
             * NIR of deqp_varyres_rnd_basic30, whose `o = b` is dead, and
             * of deqp_constres_nsz_basic_expression_fragment_4: `f2f16
             * %2.yx` / `f2f16 %2` of the `.v2` load at 0x10, then the
             * `.v4` load at 0x0 and its two conversions); converted at its
             * first operation instead, the pressure schedule put the `.v4`
             * load's pairs the other way round) */
            (LOAD, _) if (x as usize) < f.nvar => {
                let at = f.varyings[x as usize].key();
                /* (a pair whose odd lane's variable is read first: that
                 * lane's `f2fmp` stands first, and the conversion keeps it
                 * low, `f2f16 %2.yx`) */
                let first = |k: u8, c: u8| lane_first_read(f, k as usize, c);
                /* the first read of lane `c`'s variable, dead or live */
                let any = |k: u8, c: u8| {
                    let v = f.varyings[k as usize].location;
                    (0..MAX_VARYINGS)
                        .filter(|&l| f.lane_of[l].iter().flatten().any(|&(s, lane)| s == v && lane == c))
                        .map(|l| f.var_key[l])
                        .min()
                        .unwrap_or(u32::MAX)
                };
                let reads = |k: u8, c: u8| {
                    k != x8
                        && (if arith_dir { first(k, c) } else { any(k, c) }) <= at
                        && !(c & 1 == 0 && first(k, c | 1) < first(k, c))
                };
                flush(p, &mut lv, &mut rows, &reads)?;
            }
            (LOAD | CONV, _) => {}
            (NODE, P::Op(a, srcs)) if (x as usize) < pr.n => {
                let ar = a.arity().min(3);
                /* (a `vec2` of two lanes alone reads what its lanes do:
                 * deqp_fsunif4_s5_conv_fs_63's `MKVEC.v2i16 r2, r2^.h0,
                 * u2.w0.h0` of a varying's lane and a uniform's half) */
                let lanes = |s: PairId| match pr.nodes[s.ix()] {
                    P::Leaf(Leaf::Pack { x, y }) => {
                        let (l, m) = (leaf_lanes(&pr.nodes[x.ix()]), leaf_lanes(&pr.nodes[y.ix()]));
                        [l[0], l[1], m[0], m[1]]
                    }
                    /* (and a lane beside a constant half reads its lane's:
                     * deqp_texcoord_rnd_bias_const's `d - vec3(0, c, b)`,
                     * `MKVEC.v2i16 r3, 0x0.h0, r0.h0` of `c`) */
                    P::Leaf(Leaf::Lane { x, .. }) => {
                        let l = leaf_lanes(&pr.nodes[x.ix()]);
                        [l[0], l[1], None, None]
                    }
                    n => {
                        let l = leaf_lanes(&n);
                        [l[0], l[1], None, None]
                    }
                };
                /* a computed coordinate's root: each variable's `f2fmp`
                 * stands at its first read, the first operand's first
                 * (deqp_tc5_rnd_148's `vec2(d, c) * b`: `FADD.f32 r2.h0` of
                 * `d`, then `V2F32_TO_V2F16` of `b`) */
                if coord == Some((xn, true)) {
                    for &s in &srcs[..ar] {
                        flush(p, &mut lv, &mut rows, &|k, c| lanes(s).contains(&Some((k, c))))?;
                    }
                }
                /* a `vec2` of two lanes of one load, each of another
                 * aligned pair: the first lane's variable is read first,
                 * so its pair's `f2fmp` stands first
                 * (deqp_rest2_linkoff_basic49's `vec4(e, d, ..)` of `g`,
                 * `d`, `e`, `f` packed as x, y, z, w: `V2F32_TO_V2F16 r2,
                 * r2^, r3^` of (e, f), then `V2F32_TO_V2F16 r0, r1^, r0^`
                 * of (d, g)) */
                for &s in &srcs[..ar] {
                    if let P::Leaf(Leaf::Lanes { k, c, e, d }) = pr.nodes[s.ix()] {
                        if k == e && c / 2 != d / 2 {
                            flush(p, &mut lv, &mut rows, &|j, l| (j, l) == (k, c))?;
                        }
                    }
                }
                /* every lazy conversion of a variable read before this
                 * node, in the order of those reads: each `f2fmp` stands
                 * at its variable's first live read, before the operation
                 * (deqp_vrinflow_basic30's `d * vec4(0.25, c, b, a)`, the
                 * constructor's `a` read first: `FADD.f32 r2.h0` of `a`,
                 * `V2F32_TO_V2F16` of `d`'s pair, then the products) */
                let at = pr.place[x as usize].0;
                let mut before = [(u32::MAX, 0u16, 0u8, 0u8); 4 * MAX_VARYINGS];
                let mut nb = 0;
                /* (not in a program with an unrolled loop, whose reads
                 * stand pass after pass, [`Fs::key`]: deqp_posvaryres
                 * _var_float_sloop's `res += var[i]` converts each pair in
                 * its pass) */
                let unrolled = f.pass[..f.nir.n].iter().any(|&q| q != 0);
                for k in (0..f.nvar).filter(|&k| conv_order.lazy[k] && !unrolled) {
                    for &c in conv_order.at_load[k].iter().take_while(|&&c| c != NO_LANE) {
                        let pair = conv_form[k][c as usize] == Some(true);
                        let first = |c: u8| lane_first_read(f, k, c);
                        let key = if pair { first(c).min(first(c + 1)) } else { first(c) };
                        if key < at && nb < before.len() {
                            before[nb] = (key, nb as u16, k as u8, c);
                            nb += 1;
                        }
                    }
                }
                /* (by read, then as found: no allocation, so no stable sort) */
                before[..nb].sort_unstable_by_key(|b| (b.0, b.1));
                for &(_, _, k, c) in &before[..nb] {
                    /* (a pair by the lane read first: its odd lane's read
                     * first keeps that lane low, as [`flush`] makes it) */
                    let first = |c: u8| lane_first_read(f, k as usize, c);
                    let pair = conv_form[k as usize][c as usize] == Some(true);
                    let lane = if pair && first(c + 1) < first(c) { c + 1 } else { c };
                    flush(p, &mut lv, &mut rows, &|j, l| (j, l) == (k, lane))?;
                }
                let reads = |k: u8, c: u8| srcs[..ar].iter().any(|&s| lanes(s).contains(&Some((k, c))));
                flush(p, &mut lv, &mut rows, &reads)?;
            }
            _ => flush(p, &mut lv, &mut rows, &|_, _| true)?,
        }
        match what {
            CONV => {
                let (_, k, c) = conv_order.later[x as usize];
                conversion(p, f, k as usize, c, &conv_form, &mut lv, &mut rows)?;
            }
            LOAD => {
                load(p, f, x as usize, &mut lv)?;
                /* a load whose lanes 1 and 2 are a look-up's coordinate
                 * (gm2_tc425_1): the colour's `f2fmp` of its lane 0 stands
                 * where the colour reads it, after the look-up (`FADD.f32
                 * .wait1 r0.h0` after `TEX_SINGLE`), so its conversions
                 * follow that look-up */
                if f.live_look_ups().any(|(_, t)| t.load == Some(x8) && t.load_lane == 1) {
                    continue;
                }
                if conv_order.lazy[x as usize] {
                    continue;
                }
                for &c in conv_order.at_load[x as usize].iter().take_while(|&&c| c != NO_LANE) {
                    conversion(p, f, x as usize, c, &conv_form, &mut lv, &mut rows)?;
                }
            }
            CUBE_INT => {
                if let Some(CubeDir::Raw(lanes)) = cube {
                    if let RawLane::Int { base, comp } = lanes[x as usize] {
                        let s = [Src::of(Idx::Ubo { base, comp })];
                        let r = row(p, &mut rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &s)?;
                        cube_int[x as usize] = Some(Src::ssa(r));
                    }
                }
            }
            TEX => {
                /* the coordinate's lane converted (`F16_TO_F32 r2, r2^.h0`),
                 * the one value both staging words */
                let f2f32 = |p: &mut Prog<'_>, rows: &mut u128, s: Src| -> Result<Src, MaliError> {
                    Ok(Src::ssa(row(p, rows, Row { op: Alu::F2f32, bits: 32, width: 1 }, &[s])?))
                };
                /* an fp16 bias's lane, widened where the bias argument's
                 * `f2f32` stands: before the look-up's own rows */
                let widen = |p: &mut Prog<'_>, rows: &mut u128| -> Result<Option<Src>, MaliError> {
                    match bias16 {
                        Some(CubeLane::Node(b, swz)) => Ok(Some(f2f32(p, rows, operand(&pr, b, &lv, val)?.swz(swz))?)),
                        Some(CubeLane::F32(c)) => Ok(Some(Src::of(Idx::Const(c)))),
                        None => Ok(None),
                    }
                };
                let mut staging = [Src::NULL; 3];
                /* a computed 2D coordinate's bias word, third: the bias's
                 * own `f2f32` after the coordinate's, the load only the
                 * look-up reads ([`late_load`]), then the 8.8 chain
                 * ([`bias_word`]; deqp_texmiscres_tk_rnd_bias_sum_dead_cubes,
                 * deqp_tex2dc_rnd_prod_bias_lane) */
                let bias_2d = |p: &mut Prog<'_>,
                               lv: &mut Leaves,
                               rows: &mut u128,
                               staging: &mut [Src; 3],
                               widened: Option<Src>|
                 -> Result<usize, MaliError> {
                    /* the load stands at its first reader: the bias's
                     * chain when a lane of it is the bias, else the
                     * look-up itself, after the chain (deqp_tex2dc_uni_bias
                     * _const_lane: `F16_TO_F32 r0, u2.w0.h0`, the chain,
                     * then `LD_VAR_BUF_IMM`) */
                    let bias_reads = |k: u8| {
                        raw_bias.into_iter().flatten().any(|(loc, c)| index(f, loc, c).is_ok_and(|(j, _)| j == k))
                    };
                    if let Some(k) = late_load.filter(|&k| bias_reads(k)) {
                        load(p, f, k as usize, lv)?;
                    }
                    let n = match bias_src(p, f, x8, lv, rows, ubo, widened)? {
                        Some(b) => {
                            staging[2] = bias_word(p, rows, b)?;
                            3
                        }
                        None => 2,
                    };
                    if let Some(k) = late_load {
                        load(p, f, k as usize, lv)?;
                    }
                    Ok(n)
                };
                let n = match (coord, cube) {
                    (Some((r, false)), _) => {
                        let x = f2f32(p, &mut rows, operand(&pr, r, &lv, val)?.swz(Swz::H00))?;
                        staging[..2].copy_from_slice(&[x, x]);
                        let widened = widen(p, &mut rows)?;
                        bias_2d(p, &mut lv, &mut rows, &mut staging, widened)?
                    }
                    (Some((r, true)), _) => {
                        let [x, y] = match coord_wide {
                            Some(w) => w,
                            None => {
                                let w = operand(&pr, r, &lv, val)?;
                                let x = f2f32(p, &mut rows, w.swz(Swz::H00))?;
                                [x, f2f32(p, &mut rows, w.swz(Swz::H11))?]
                            }
                        };
                        staging[..2].copy_from_slice(&[x, y]);
                        let widened = widen(p, &mut rows)?;
                        bias_2d(p, &mut lv, &mut rows, &mut staging, widened)?
                    }
                    /* a coordinate of fp32 words ([`coord_2d_raw`]): the
                     * bias's word first, then the loads' words and the
                     * constants as they are */
                    (None, None) if coord_raw.is_some() => {
                        let mut ints = [None; 2];
                        for (i, l) in ints.iter_mut().zip(coord_raw.into_iter().flatten()) {
                            if let CoordLane::Int { base, comp } = l {
                                let s = [Src::of(Idx::Ubo { base, comp })];
                                *i = Some(Src::ssa(row(p, &mut rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &s)?));
                            }
                        }
                        let widened = widen(p, &mut rows)?;
                        let n = bias_2d(p, &mut lv, &mut rows, &mut staging, widened)?;
                        for (i, l) in coord_raw.into_iter().flatten().enumerate() {
                            staging[i] = match l {
                                CoordLane::F32(c) => Src::of(Idx::Const(c)),
                                CoordLane::Int { .. } => ints[i].ok_or(MaliError::Defect(Defect::IrIndex))?,
                                CoordLane::Input(loc, c) => {
                                    let (k, l) = index(f, loc, c)?;
                                    let w = lv.raw[k as usize][l as usize & 3];
                                    Src::ssa(w.ok_or(MaliError::Defect(Defect::IrIndex))?)
                                }
                            };
                        }
                        n
                    }
                    /* each lane to fp32 (`F16_TO_F32 r1, r0.h0`, `r0^.h1`,
                     * `u2.w1.h0`), then the descriptor; raw lanes as they
                     * are */
                    (None, Some(dir)) => {
                        let d = match dir {
                            CubeDir::Pair(xy, z) => {
                                let w = operand(&pr, xy, &lv, val)?;
                                let x = f2f32(p, &mut rows, w.swz(Swz::H00))?;
                                let y = f2f32(p, &mut rows, w.swz(Swz::H11))?;
                                let z = match z {
                                    CubeLane::F32(c) => Src::of(Idx::Const(c)),
                                    CubeLane::Node(z, swz) => f2f32(p, &mut rows, operand(&pr, z, &lv, val)?.swz(swz))?,
                                };
                                [x, y, z]
                            }
                            CubeDir::PairWide(xy, op, l) => {
                                let w = operand(&pr, xy, &lv, val)?;
                                let x = f2f32(p, &mut rows, w.swz(Swz::H00))?;
                                let y = f2f32(p, &mut rows, w.swz(Swz::H11))?;
                                let word = |(loc, c): (u8, u8)| -> Result<Src, MaliError> {
                                    let (k, l) = index(f, loc, c)?;
                                    let w = lv.raw[k as usize][l as usize & 3];
                                    Ok(Src::ssa(w.ok_or(MaliError::Defect(Defect::IrIndex))?))
                                };
                                /* z's row after a load sunk to it ([`late_load`]) */
                                let mut z = Src::NULL;
                                if late_load.is_none() {
                                    let s = [word(l[0])?, word(l[1])?];
                                    z = Src::ssa(row(p, &mut rows, Row { op, bits: 32, width: 1 }, &s)?);
                                }
                                [x, y, z]
                            }
                            CubeDir::Face(lanes) => {
                                let mut d = [Src::NULL; 3];
                                for (s, l) in d.iter_mut().zip(lanes) {
                                    *s = match l {
                                        CubeLane::F32(c) => Src::of(Idx::Const(c)),
                                        CubeLane::Node(x, swz) => {
                                            f2f32(p, &mut rows, operand(&pr, x, &lv, val)?.swz(swz))?
                                        }
                                    };
                                }
                                d
                            }
                            CubeDir::Raw(lanes) => {
                                let mut d = [Src::NULL; 3];
                                let r32 = |op: Alu| Row { op, bits: 32, width: 1 };
                                let mut truncs = [None; 4];
                                wide_truncs(p, f, &lv, &mut rows, lanes, &mut truncs)?;
                                for i in 0..3 {
                                    let word = |loc: u8, c: u8| -> Result<Src, MaliError> {
                                        let (k, l) = index(f, loc, c)?;
                                        let w = lv.raw[k as usize][l as usize & 3];
                                        Ok(Src::ssa(w.ok_or(MaliError::Defect(Defect::IrIndex))?))
                                    };
                                    /* a lane equal to an earlier one is its row */
                                    let same = (0..i).find(|&j| match (lanes[j], lanes[i]) {
                                        (RawLane::Node(a, s), RawLane::Node(b, t)) => a == b && s == t,
                                        (RawLane::Int { base: a, comp: s }, RawLane::Int { base: b, comp: t }) => {
                                            (a, s) == (b, t)
                                        }
                                        (RawLane::Trunc(a, s), RawLane::Trunc(b, t)) => (a, s) == (b, t),
                                        _ => false,
                                    });
                                    d[i] = match (same, lanes[i]) {
                                        (_, RawLane::Node(..)) if cube_wide[i].is_some() => {
                                            cube_wide[i].ok_or(MaliError::Defect(Defect::IrIndex))?
                                        }
                                        (Some(j), _) => d[j],
                                        (None, RawLane::F32(c)) => Src::of(Idx::Const(c)),
                                        (None, RawLane::Input(loc, c)) => word(loc, c)?,
                                        (None, RawLane::Int { .. }) => {
                                            cube_int[i].ok_or(MaliError::Defect(Defect::IrIndex))?
                                        }
                                        (None, RawLane::Trunc(loc, c)) => {
                                            Src::ssa(row(p, &mut rows, r32(Alu::Ftrunc), &[word(loc, c)?])?)
                                        }
                                        (None, RawLane::Node(x, swz)) => {
                                            f2f32(p, &mut rows, operand(&pr, x, &lv, val)?.swz(swz))?
                                        }
                                        (None, RawLane::Wide(v)) => wide_rows(p, f, &lv, &mut rows, &truncs, v)?,
                                    };
                                }
                                d
                            }
                        };
                        /* a bias's uniform widened before the descriptor:
                         * the bias argument's `f2f32` is an instruction
                         * before the look-up, while `va_lower_tex` builds
                         * the descriptor and the 8.8 chain at the look-up
                         * (pan_nir_lower_tex.c:805, :827, :936-937). Its
                         * fp32 word, live across the cube ops, makes the
                         * order's peak pressure 7 against the scheduler's 6,
                         * so `bi_pressure_schedule` keeps its own order,
                         * `CUBEFACE2_V9` first (fstex_cubebias_uni.expect
                         * .json; the place is read from these bytes, not
                         * from a Mesa IR dump). varyconst_101_cubebias's
                         * order is the scheduler's either way */
                        let widened = widen(p, &mut rows)?;
                        let after_rows = words_dir && late_load.is_some();
                        if let Some(k) = late_load.filter(|_| !after_rows) {
                            load(p, f, k as usize, &mut lv)?;
                        }
                        let mut d = d;
                        if let (CubeDir::PairWide(_, op, l), Src::NULL) = (dir, d[2]) {
                            let word = |(loc, c): (u8, u8)| -> Result<Src, MaliError> {
                                let (k, l) = index(f, loc, c)?;
                                let w = lv.raw[k as usize][l as usize & 3];
                                Ok(Src::ssa(w.ok_or(MaliError::Defect(Defect::IrIndex))?))
                            };
                            let s = [word(l[0])?, word(l[1])?];
                            d[2] = Src::ssa(row(p, &mut rows, Row { op, bits: 32, width: 1 }, &s)?);
                        }
                        let (bias, st) = if after_rows {
                            let st = cube_rows(p, &mut rows, d)?;
                            if let Some(k) = late_load {
                                load(p, f, k as usize, &mut lv)?;
                            }
                            (bias_src(p, f, x8, &lv, &mut rows, ubo, widened)?, st)
                        } else {
                            let bias = bias_src(p, f, x8, &lv, &mut rows, ubo, widened)?;
                            (bias, cube_rows(p, &mut rows, d)?)
                        };
                        staging[..2].copy_from_slice(&st);
                        /* the bias word after the descriptor
                         * ([`TexLookup::bias`], [`bias_word`]) */
                        if let Some(b) = bias {
                            staging[2] = bias_word(p, &mut rows, b)?;
                            3
                        } else {
                            2
                        }
                    }
                    /* a 2D look-up's bias word, the coordinate's words
                     * the look-up's own ([`tex`]) */
                    /* a projection: the bias's value (an instruction
                     * before the look-up, deqp_texmiscres_tk_rnd_proj_bias
                     * _whole's `FADD.f32 r0, r1^, r0^`), the divisor's
                     * reciprocal, s and t by it, then the bias's word
                     * ([`TexLookup::proj`]) */
                    (None, None) if proj_l.is_some() => {
                        let defect = MaliError::Defect(Defect::IrIndex);
                        let widened = widen(p, &mut rows)?;
                        let bias = bias_src(p, f, x8, &lv, &mut rows, ubo, widened)?;
                        if let Some(k) = late_load {
                            load(p, f, k as usize, &mut lv)?;
                        }
                        /* each lane's fp32 source, the fp16 ones widened
                         * in the coordinate's order, then the divide
                         * ([`proj_rows`]) */
                        let mut w = [Src::NULL; 3];
                        for (s, l) in w.iter_mut().zip(proj_l.into_iter().flatten()) {
                            *s = match l {
                                ProjLane::F32(c) => Src::of(Idx::Const(c)),
                                ProjLane::Input(loc, c) => {
                                    let (k, l) = index(f, loc, c)?;
                                    Src::ssa(lv.raw[k as usize][l as usize & 3].ok_or(defect)?)
                                }
                                ProjLane::Node(n, swz) => f2f32(p, &mut rows, operand(&pr, n, &lv, val)?.swz(swz))?,
                            };
                        }
                        let [s, t] = proj_rows(p, &mut rows, w)?;
                        (staging[0], staging[1]) = (s, t);
                        match bias {
                            Some(b) => {
                                staging[2] = bias_word(p, &mut rows, b)?;
                                3
                            }
                            None => 2,
                        }
                    }
                    (None, None) => {
                        let widened = widen(p, &mut rows)?;
                        match bias_src(p, f, x8, &lv, &mut rows, ubo, widened)? {
                            Some(b) => {
                                staging[0] = bias_word(p, &mut rows, b)?;
                                if let Some(k) = late_load {
                                    load(p, f, k as usize, &mut lv)?;
                                }
                                1
                            }
                            None => 0,
                        }
                    }
                };
                tex(p, f, x as usize, &mut lv, (n > 0).then_some(&staging[..n]))?;
                let t = f.look_ups().get(x as usize).copied().ok_or(MaliError::Defect(Defect::IrIndex))?;
                if let (Some(k), 1) = (t.load, t.load_lane) {
                    let first = f.live_look_ups().find(|(_, u)| u.load == Some(k) && u.load_lane == 1).map(|(j, _)| j);
                    if first == Some(x as usize) {
                        for &c in conv_order.at_load[k as usize].iter().take_while(|&&c| c != NO_LANE) {
                            conversion(p, f, k as usize, c, &conv_form, &mut lv, &mut rows)?;
                        }
                    }
                }
                /* a colour that is the texel whole: `bi_emit_tex_valhall`
                 * collects the split words into the look-up's value right
                 * after it (bifrost_compile.c), so its moves stand before
                 * ATEST (case41.expect.json: `MOV.i32 r0, r2^`, `MOV.i32
                 * r1, r3`, then `ATEST ... r3^.h1`). gl_FragColor's store
                 * copies the colour itself ([`Fs::fragcolor`]): the moves
                 * the words' own, after ATEST (fstex_cube_whole: `ATEST`
                 * then `BLEND` of the look-up's `@r0:r1`, the moves gone) */
                let whole = [P::Leaf(Leaf::Tex(x8, 0)), P::Leaf(Leaf::Tex(x8, 1))];
                if !f.fragcolor && roots.map(|r| pr.nodes[r.ix()]) == whole {
                    let mut w = [Src::NULL; 2];
                    for (k, x) in w.iter_mut().enumerate() {
                        *x = Src::ssa(alu(p, Op::MovI32, &[operand(&pr, roots[k], &lv, val)?])?);
                    }
                    texel = Some(alu(p, Op::Collect, &w)?);
                }
            }
            FRAG => {
                let lanes = frag16_lanes(p, &lv, &mut rows)?;
                lv.frag_lanes = lanes.map(Some);
            }
            FRAG_WORD => {
                let lanes = lv.frag_lanes.map(|l| l.ok_or(MaliError::Defect(Defect::IrIndex)));
                lv.frag = Some(frag16(p, [lanes[0]?, lanes[1]?], &mut rows)?);
            }
            UBO if vec4 => ubo_load(p, f, &mut lv, &mut rows, false)?,
            OFFSET => ubo_offset(p, f, x as usize, &mut lv, &mut rows)?,
            UBO => ubo_fetch(p, f, x as usize, &mut lv)?,
            /* `demote_if`: `DISCARD.b32` of the 16-bit mask's low half
             * (bifrost_compile.c:1979-1987), fused by opt.rs */
            /* `demote`: `DISCARD.f32 0, 0 .eq` (bifrost_compile.c:1974-1977;
             * deqp_ctrlflow_disc_basic_always) */
            DISCARD if demote[x as usize] => {
                let zero = Src::of(Idx::Const(0));
                p.push(Ins::new(Op::DiscardF32 { cmpf: Cmpf::Eq }, &[], &[zero, zero]))?;
            }
            /* an integer compare's 32-bit mask, unfused: `DISCARD.f32.ne
             * mask, 0` (opt.rs `lower_opt_instructions`) */
            DISCARD if icmp[x as usize].is_some() => {
                let (_, cmpf, _) = discards[x as usize];
                let s = icmp[x as usize].ok_or(MaliError::Defect(Defect::IrIndex))?;
                let mask = row(p, &mut rows, Row { op: Alu::Icmp(cmpf), bits: 32, width: 1 }, &s)?;
                p.push(Ins::new(Op::DiscardB32, &[], &[Src::ssa(mask)]))?;
            }
            DISCARD => {
                let (_, cmpf, ops) = discards[x as usize];
                let mut s = [Src::NULL; 2];
                for (y, (n, swz)) in s.iter_mut().zip(ops) {
                    *y = operand(&pr, n, &lv, val)?.swz(swz);
                }
                s[0].neg ^= neg_first[x as usize];
                let mask = row(p, &mut rows, Row { op: Alu::Fcmp(cmpf), bits: 16, width: 1 }, &s)?;
                p.push(Ins::new(Op::DiscardB32, &[], &[Src::ssa(mask).swz(Swz::H00)]))?;
            }
            _ => {
                /* a negation made at its reader (below) has its value */
                if val[x as usize].is_some() {
                    continue;
                }
                if let P::Op(o, s) = pr.nodes[x as usize] {
                    /* a late negation ([`late_neg`]: after every pair's
                     * product of its instruction) whose reader stands at
                     * the same statement, before it: the negation is a
                     * source modifier of that reader, so it is made here,
                     * once its own source is (`normalize(-p)` read by a
                     * `dot` grafted into the same expression, phong 8a64
                     * and gm2_l6late_1: Mesa's `fneg %41.yx` stands right
                     * before the `ffma` that reads it, `FMA.v2f16 r1,
                     * r2.neg.h11, r3.h11, r1^.neg.h00`) */
                    for &y in &s[..o.arity()] {
                        if let P::Op(Alu::Fneg, [z, ..]) = pr.nodes[y.ix()] {
                            let made = !matches!(pr.nodes[z.ix()], P::Op(..)) || val[z.ix()].is_some();
                            /* not beside a negated dot in an earlier
                             * dot's order ([`Fs::dot_read`]: the diffuse
                             * dot written before `reflect(-l, n)`, which
                             * Mesa grafts after it): refused below, as
                             * before */
                            if val[y.ix()].is_none() && made && !f.dot_read {
                                op(p, &pr, y, &lv, val, &mut rows)?;
                            }
                        }
                    }
                    /* any other operation whose source operation is not
                     * emitted yet: its place stands after the reader's. No
                     * reference draws that order here: refused, not a
                     * defect (docs/notes/mali-vec-div.md) */
                    let pending = |y: PairId| matches!(pr.nodes[y.ix()], P::Op(..)) && val[y.ix()].is_none();
                    if s[..o.arity()].iter().any(|&y| pending(y)) {
                        return Err(MaliError::FsOperandForm);
                    }
                }
                /* an int uniform's product with a load's word whose load
                 * stands nowhere else (`raw_read`, above): `nir_opt_move`
                 * sinks the load to the product, after the `i2f32` before it
                 * (deqp_defects_irindex_cmp19: `S32_TO_F32`, then
                 * `LD_VAR_BUF_IMM` and `FMA.f32`) */
                if let Some(k) = int_word_product(&pr, xn).filter(|&k| lv.raw[k as usize][0].is_none()) {
                    let i = int_word_i2f(p, &pr, xn, &mut rows)?;
                    load(p, f, k as usize, &mut lv)?;
                    int_word_finish(p, &pr, xn, i, &lv, val, &mut rows)?;
                    continue;
                }
                op(p, &pr, xn, &lv, val, &mut rows)?
            }
        }
    }
    /* the colour's own lanes, converted at its store
     * (`nir_lower_mediump_io`'s `f2fmp` before the 32-bit store,
     * nir_lower_mediump.c:102-104), after every event above, a discard
     * included (fsconv_discw), each load made before its first */
    flush(p, &mut lv, &mut rows, &|_, _| true)?;
    for &(k, c) in &conv_order.at_store[..conv_order.n] {
        /* the lane beside an int sum's float is converted after the
         * sum's ([`Leaf::MkInt`]'s `add`) */
        if late_conv == Some((k, c)) {
            continue;
        }
        conversion(p, f, k as usize, c, &conv_form, &mut lv, &mut rows)?;
    }
    if ubo_at_store && (0..pr.n).any(ubo_leaf) {
        /* the colour reads the element's second word and nothing else of it */
        let high = (0..pr.n).filter(|&i| ubo_leaf(i)).all(|i| matches!(pr.nodes[i], P::Leaf(Leaf::Ubo(1))));
        ubo_load(p, f, &mut lv, &mut rows, high)?;
    }
    /* the fp32 operations of the colour's lanes ([`Leaf::Wide32`]): the
     * operation where the expression stands, before the store's
     * narrowings; its own narrowing after them (lane order) */
    let wide32 = |pr: &Pairs, r: PairId| match pr.nodes[r.ix()] {
        P::Leaf(Leaf::Wide32 { .. }) => Some(r),
        P::Leaf(Leaf::Lane { x, .. }) if matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Wide32 { .. })) => Some(x),
        _ => None,
    };
    let mut fp32 = [None::<Src>; 2];
    for (j, r) in roots.iter().enumerate() {
        if let Some(x) = wide32(&pr, *r) {
            let P::Leaf(Leaf::Wide32 { base, comp, op, k }) = pr.nodes[x.ix()] else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let u = Src::of(Idx::Ubo { base, comp });
            let s = match op {
                Alu::Ffma => [u, Src::of(Idx::Const(k[0])), Src::of(Idx::Const(k[1]))],
                _ => [u, Src::of(Idx::Const(k[0])), Src::NULL],
            };
            let n = op.arity();
            fp32[j] = Some(Src::ssa(row(p, &mut rows, Row { op, bits: 32, width: 1 }, &s[..n])?));
        }
    }
    /* the colour's fp32 uniform words, narrowed at its store as a
     * varying's (fshighp_color: two `V2F32_TO_V2F16`, then ATEST) */
    for r in roots {
        if let P::Leaf(Leaf::Wide { base, comp }) = pr.nodes[r.ix()] {
            if val[r.ix()].is_none() {
                val[r.ix()] = Some(Src::ssa(wide(p, base, comp, &mut rows)?));
            }
        }
        if let P::Leaf(Leaf::IntWide { base, comp }) = pr.nodes[r.ix()] {
            if val[r.ix()].is_none() {
                val[r.ix()] = Some(Src::ssa(int_wide(p, base, comp, &mut rows)?));
            }
        }
    }
    for (j, r) in roots.iter().enumerate() {
        if let (Some(x), Some(v)) = (wide32(&pr, *r), fp32[j]) {
            val[x.ix()] = Some(Src::ssa(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[v])?));
        }
    }
    /* the fp32 `exp2` lanes' narrowings after the store's ([`Leaf::Exp32`]) */
    for &(n, r, early) in &exp32[..nexp32] {
        if !early {
            val[n as usize] = Some(Src::ssa(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[r])?));
        }
    }
    /* an int uniform's float beside a varying's lane ([`Leaf::MkInt`]):
     * converted and narrowed in place, after the store's conversions */
    let mut int_lane = [None::<Src>; 2];
    let mut early_word = [None::<Src>; 2];
    for (j, r) in roots.iter().enumerate() {
        /* the float of two int uniforms' sum ([`Leaf::MkInt`]'s `add`):
         * the sum, its conversion and its narrowing, then the lane's own
         * conversion, kept for here, and the word, before ATEST */
        if let P::Leaf(Leaf::MkInt { k, c, base, comp, add: Some((b2, c2)) }) = pr.nodes[(*r).ix()] {
            let s = [Src::of(Idx::Ubo { base, comp }), Src::of(Idx::Ubo { base: b2, comp: c2 })];
            let i = Src::ssa(row(p, &mut rows, Row { op: Alu::Iadd, bits: 32, width: 1 }, &s)?);
            let i = Src::ssa(row(p, &mut rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &[i])?);
            let n = Src::ssa(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[i])?).swz(Swz::H00);
            int_lane[j] = Some(n);
            if lv.conv[k as usize][c as usize & 3].is_none() {
                conversion(p, f, k as usize, c, &conv_form, &mut lv, &mut rows)?;
            }
            let s = [conv_lane(&lv, k, c)?, n];
            early_word[j] = Some(Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?));
            continue;
        }
        if let P::Leaf(Leaf::MkInt { base, comp, .. } | Leaf::IntSplat { base, comp }) = pr.nodes[(*r).ix()] {
            let s = [Src::of(Idx::Ubo { base, comp })];
            let i = Src::ssa(row(p, &mut rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &s)?);
            let n = row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[i])?;
            int_lane[j] = Some(Src::ssa(n).swz(Swz::H00));
        }
        /* the same beside an fp32 uniform's word ([`Leaf::WideInt`]): the
         * int's lane first, then the word's, the pair before ATEST */
        if let P::Leaf(Leaf::WideInt { base, comp, ibase, icomp }) = pr.nodes[(*r).ix()] {
            let s = [Src::of(Idx::Ubo { base: ibase, comp: icomp })];
            let i = Src::ssa(row(p, &mut rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &s)?);
            let n = Src::ssa(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[i])?).swz(Swz::H00);
            int_lane[j] = Some(n);
            let s = [Src::of(Idx::Ubo { base, comp })];
            let l = Src::ssa(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &s)?).swz(Swz::H00);
            val[(*r).ix()] = Some(Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &[l, n])?));
        }
    }
    /* an int uniform's float alone in a packed word ([`Leaf::IntLane`]):
     * converted and narrowed in place, after the store's conversions */
    for i in 0..pr.n {
        if let P::Leaf(Leaf::IntLane { base, comp }) = pr.nodes[i] {
            if val[i].is_none() {
                let s = [Src::of(Idx::Ubo { base, comp })];
                let n = Src::ssa(row(p, &mut rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &s)?);
                val[i] = Some(Src::ssa(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[n])?));
            }
        }
    }
    /* an fp32 uniform's word narrowed alone ([`Leaf::WideLane`]) that the
     * colour's words read and no operation made: narrowed here, before
     * ATEST, which reads it (deqp_defects_widelane_uniftype_float's
     * `vec4(u)` of a `uniform highp float u`: `FADD.f32 r0.h0, u2.w0,
     * 0x0.neg`, `ATEST .. r0.h0`, then `IADD.v2u16 r0, r0^.h00, 0x0`) */
    for r in roots {
        let lanes = match pr.nodes[r.ix()] {
            P::Leaf(Leaf::Pack { x, y }) => [Some(x), Some(y)],
            P::Leaf(Leaf::Lane { x, .. }) => [Some(x), None],
            _ => [None, None],
        };
        for n in lanes.into_iter().flatten() {
            if let P::Leaf(Leaf::WideLane { base, comp }) = pr.nodes[n.ix()] {
                if val[n.ix()].is_none() {
                    let s = [Src::of(Idx::Ubo { base, comp })];
                    val[n.ix()] = Some(Src::ssa(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &s)?));
                }
            }
        }
    }
    /* ATEST on the alpha: the constant's half, or the high half of the
     * second pair's word (a uniform word's own half when it is a splat;
     * a lane alone's own conversion, fsconv_alpha3's `ATEST .. r2.h0`) */
    let at = match (alpha, pr.nodes[roots[1].ix()]) {
        (None, P::Leaf(Leaf::Lanes { e, d, .. })) => conv_lane(&lv, e, d)?,
        (Some(h), _) => Src::of(Idx::Const(h as u32)).swz(Swz::H00),
        /* a word made after ATEST of the alpha's own conversion: a lane in
         * both halves, or a constant then the lane
         * (deqp_colourpair_rnd_fs_ck_dup's `ATEST .. r0.h0`, then
         * `MKVEC.v2i16` and `IADD.v2u16 r2, r0^.h00`) */
        (None, P::Leaf(Leaf::Splat { k, c } | Leaf::Mk { k, c, first: true, .. })) => conv_lane(&lv, k, c)?,
        (None, P::Leaf(Leaf::MkInt { .. } | Leaf::WideInt { .. } | Leaf::IntSplat { .. })) => {
            int_lane[1].ok_or(MaliError::Defect(Defect::IrIndex))?
        }
        (None, P::Leaf(Leaf::Uniform { base, comp, swz })) => {
            Src::of(Idx::Ubo { base, comp }).swz(if swz == Swz::H00 { Swz::H00 } else { Swz::H11 })
        }
        /* a constant then a uniform's component: the component's own half
         * (deqp_colourpair_rnd_fs_uniform_tz_ck's `ATEST .. u2.w0.h0`, then
         * `MKVEC.v2i16 r1, u3.w1.h0, r1^.h0`) */
        (None, P::Leaf(Leaf::Lane { x, first: true, .. })) => lane_srcs(&pr, x, 0, true, &lv, val)?[1],
        /* a packed word is made after ATEST, which reads its high lane's
         * half (fsarith_77_transc: `ATEST .. r3.h0`, then `MKVEC.v2i16`) */
        (None, P::Leaf(Leaf::Pack { y, .. })) => match pr.nodes[y.ix()] {
            /* a texel's own half of the look-up's word (gm2_texswz_1's
             * `ATEST .. r0.h0`) */
            P::Leaf(Leaf::TexLane(..)) => operand(&pr, y, &lv, val)?,
            P::Leaf(Leaf::Uniform { swz: Swz::H11, .. }) => operand(&pr, y, &lv, val)?,
            /* the high half of a pair conversion of the load (VARYING_LOAD:
             * gm2_varylink_pack_v3v4v3's `vertex_position.w` beside the
             * packed vec3s' sum, `V2F32_TO_V2F16 r3, r4^, r5^` of (z, w),
             * then `ATEST .. r3.h1` and `MKVEC.v2i16 r1, r1^.h0, r3^.h1`) */
            P::Leaf(Leaf::Half { h: 1, swz: Swz::H11, .. }) => operand(&pr, y, &lv, val)?,
            /* the high lane of an operation of two lanes, its own half
             * (deqp_highpfs_pt_add_vec4_float's alpha, the second lane of
             * `in0.wx + in1`: `ATEST .. r1^.h1`) */
            P::Leaf(Leaf::Part { h: 1, .. }) => operand(&pr, y, &lv, val)?,
            _ => operand(&pr, y, &lv, val)?.swz(Swz::H00),
        },
        /* a swapped word's high lane is the look-up word's low half */
        (None, P::Leaf(Leaf::TexSwapped(..))) => operand(&pr, roots[1], &lv, val)?.swz(Swz::H00),
        /* and so is a varying's swapped pair's: the conversion's low half
         * (deqp_fsopform_ho_attrloc_vec2's `vec4(a.xy, a.yx)`: `ATEST ..
         * r0.h0`), unless the conversion itself has the odd lane low
         * ([`Conversions::swap`]: deqp_fsopform_ho_rnd_expr89's `ATEST ..
         * r0.h1`) */
        (None, P::Leaf(Leaf::Half { k, h, swz: Swz::H10 })) if half_swz(&lv, k, h, Swz::H10) == Swz::H10 => {
            operand(&pr, roots[1], &lv, val)?.swz(Swz::H00)
        }
        (None, _) => operand(&pr, roots[1], &lv, val)?.swz(Swz::H11),
    };
    let t = alu(p, Op::Atest, &[Src::of(Idx::Reg(60)), at, Src::of(Idx::Special(Special::AtestDatum, false))])?;
    let mut words = [Src::NULL; 2];
    for k in (0..2).filter(|_| texel.is_none()) {
        /* both words one packed value (`vec4(s)` of a computed scalar,
         * gm2_fsmisc_4): the second the first's copy, `MOV.i32 r1, r0` */
        if k == 1 && roots[1] == roots[0] && matches!(pr.nodes[roots[0].ix()], P::Leaf(Leaf::Pack { .. })) {
            words[1] = Src::ssa(alu(p, Op::MovI32, &[words[0]])?);
            continue;
        }
        let w = &mut words[k];
        *w = match pr.nodes[roots[k].ix()] {
            P::Leaf(Leaf::Mk { k: v, c, half, first }) => Src::ssa(mkvec(p, &lv, v, c, half, first, &mut rows)?),
            P::Leaf(Leaf::Lanes { k: v, c, e, d }) => Src::ssa(mkvec_lanes(p, &lv, [(v, c), (e, d)], &mut rows)?),
            P::Leaf(Leaf::MkInt { add: Some(_), .. }) => early_word[k].ok_or(MaliError::Defect(Defect::IrIndex))?,
            P::Leaf(Leaf::MkInt { k: v, c, .. }) => {
                let s = [conv_lane(&lv, v, c)?, int_lane[k].ok_or(MaliError::Defect(Defect::IrIndex))?];
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?)
            }
            /* one lane in both halves: `MKVEC.v2i16 x.h0, x.h0`, which
             * opt.rs `lower_mkvec_swz` makes `IADD.v2u16 r1, r0.h00, 0x0`
             * (gm2_arithconst_3) */
            P::Leaf(Leaf::Splat { k: v, c }) => Src::ssa(mkvec_lanes(p, &lv, [(v, c), (v, c)], &mut rows)?),
            P::Leaf(Leaf::Zext(x)) => {
                /* a read the word alone reads is loaded here, after ATEST
                 * (`nir_opt_move` sinks it to the colour's store; uniarray_b:
                 * `ATEST`, then `LD_PKA.i16`, then `U16_TO_U32`) */
                if let P::Leaf(Leaf::UboHalf(r)) = pr.nodes[x.ix()] {
                    if lv.ubo_half.get(r as usize).copied().flatten().is_none() {
                        ubo_fetch(p, f, r as usize, &mut lv)?;
                    }
                }
                let s = [operand(&pr, x, &lv, val)?];
                Src::ssa(row(p, &mut rows, Row { op: Alu::U2u32, bits: 32, width: 1 }, &s)?)
            }
            P::Leaf(Leaf::Lane { x, half, first }) => {
                let s = lane_srcs(&pr, x, half, first, &lv, val)?;
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?)
            }
            P::Leaf(Leaf::Pack { x, y }) => {
                let s = [pack_lane(&pr, x, &lv, val)?, pack_lane(&pr, y, &lv, val)?];
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?)
            }
            P::Leaf(Leaf::Const(c)) => Src::of(Idx::Const(c)),
            /* a uniform's half in both lanes of the word: `MKVEC.v2i16
             * u.hN, u.hN`, which opt.rs `lower_mkvec_swz` makes
             * `IADD.v2u16 r1, u2.w0.h00, 0x0` (deqp_opform_rnd_splat18's
             * `vec4(c, c, b, 0.0)`) */
            P::Leaf(Leaf::Uniform { swz: swz @ (Swz::H00 | Swz::H11), .. }) => {
                let w = operand(&pr, roots[k], &lv, val)?.swz(swz);
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &[w, w])?)
            }
            P::Leaf(Leaf::WideInt { .. }) => val[roots[k].ix()].ok_or(MaliError::Defect(Defect::IrIndex))?,
            /* `MKVEC.v2i16 x.h0, x.h0` of the int's half, which opt.rs
             * `lower_mkvec_swz` makes `IADD.v2u16 r1, r0.h00, 0x0` */
            P::Leaf(Leaf::IntSplat { .. }) => {
                let n = int_lane[k].ok_or(MaliError::Defect(Defect::IrIndex))?;
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &[n, n])?)
            }
            /* the look-up's word swapped: `MKVEC.v2i16 w.h1, w.h0`, which
             * opt.rs `lower_mkvec_swz` makes `IADD.v2u16 r0, r0^.h10, 0x0`
             * (gm2_texswz_3) */
            P::Leaf(Leaf::TexSwapped(..)) => {
                let w = operand(&pr, roots[k], &lv, val)?;
                let s = [w.swz(Swz::H11), w.swz(Swz::H00)];
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?)
            }
            /* a varying's swapped pair (step FO5 of docs/notes/mali-fsopform
             * -lowering.md). Where the colour reads the pair in order first,
             * the conversion has the even lane low and this word is
             * `MKVEC.v2i16 w.h1, w.h0`, which opt.rs `lower_mkvec_swz`
             * makes `IADD.v2u16 r1, r0.h10, 0x0`
             * (deqp_fsopform_ho_attrloc_vec2). Where the colour reads the
             * odd lane first, Mesa's conversion has that lane low
             * ([`conversion_order`], `V2F32_TO_V2F16 r0, r1^, r0^`) and the
             * word is the conversion itself, the arm below
             * (deqp_fsopform_ho_rnd_expr89) */
            P::Leaf(Leaf::Half { k: v, h, swz: Swz::H10 }) if half_swz(&lv, v, h, Swz::H10) == Swz::H10 => {
                let w = operand(&pr, roots[k], &lv, val)?;
                let s = [w.swz(Swz::H11), w.swz(Swz::H00)];
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?)
            }
            _ => Src::ssa(alu(p, Op::MovI32, &[operand(&pr, roots[k], &lv, val)?])?),
        };
    }
    let col = match texel {
        Some(c) => c,
        None => alu(p, Op::Collect, &words)?,
    };
    blend(p, 0, col, t, 2, RegFmt::F16)?;
    for &(rt, w) in &more[..nmore] {
        let col = alu(p, Op::Collect, &[Src::of(Idx::Const(w[0])), Src::of(Idx::Const(w[1]))])?;
        blend(p, rt, col, t, 2, RegFmt::F16)?;
    }
    f.rows = rows;
    preloads(p)
}

/// The productions of a lane's product by +0.0 kept beside a computed lane
/// ([`Fs::op`]'s constant-product rule): the `vec2` of the lane and the
/// constant 0.0 second in the pair's product, `U16_TO_U32 r0, r0^.h0`
/// then `FMA.v2f16 r0, r1^, r0^, 0x0.neg` (deqp_defects_lanecycle_reduced),
/// a constant pair times the `vec2` of a lane and a constant half beside
/// it (deqp_ba65_regress_scf96's `MKVEC.v2i16 r1, u2.w0.h0, r0.h0`, then
/// `FMA.v2f16 r1, u2.w1, r1^, 0x0.neg`), and the `x + x` of a lane alone
/// that `2.0 * x` is there (`FADD.v2f16 r1, r0.h00, r0.h00`). A product
/// by -0.0 has the constant first in its `vec2` (`MKVEC.v2i16 r2,
/// u2.w1.h0, r2^.h1`), and beside it a constant pair times the `vec2` of
/// two lanes is drawn too (deqp_rest2_linkoff_basic49's `FMA.v2f16 r1,
/// u2.w0, r1^, 0x0.neg` of `MKVEC.v2i16 r1, r2.h0, r0.h0`). Only where
/// such a kept product is in the colour ([`Fs::zero_kept`]) and every
/// `vec2` second in a product and every lane first in a sum is of those
/// forms: another has no reference (`f + v` stays refused).
fn zero_kept_products(f: &Fs<'_>, pr: &Pairs) -> u128 {
    if f.zero_kept.iter().all(|&m| m == 0) {
        return 0;
    }
    let ops = || {
        pr.nodes[..pr.n].iter().filter_map(|n| match *n {
            P::Op(op, s) => Some((op, s)),
            P::Leaf(_) => None,
        })
    };
    let neg_zero_mk = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Mk { half: 0x8000, first: true, .. }));
    let zero_mk =
        |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Mk { half: 0, first: false, .. })) || neg_zero_mk(x);
    if !ops().any(|(op, s)| op == Alu::Fmul && zero_mk(s[1])) {
        return 0;
    }
    let konst = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Const(_)));
    let lanes = ops().any(|(op, s)| op == Alu::Fmul && neg_zero_mk(s[1]));
    let mk_leaf = |x: PairId| match pr.nodes[x.ix()] {
        P::Leaf(Leaf::Mk { .. }) => true,
        P::Leaf(Leaf::Lanes { .. }) => lanes,
        _ => false,
    };
    let products = ops()
        .filter(|&(op, s)| op == Alu::Fmul && pr.form(s[1]) == Form::Mk)
        .all(|(_, s)| zero_mk(s[1]) || konst(s[0]) && mk_leaf(s[1]));
    let doubled = ops().filter(|&(op, s)| op == Alu::Fadd && pr.form(s[0]) == Form::Splat).all(|(_, s)| s[0] == s[1]);
    if products && doubled {
        prod(Form::Mk, Place::MulB) | prod(Form::Splat, Place::AddA)
    } else {
        0
    }
}

/// fsopform2 (deqp_fsopform2_mk_adda): the colour of a `mat4` post-step,
/// `vec4(Σres, 1.0) + vec4(Σtmp, 0.0)` of `res = tmp--`, where `res` and
/// `tmp` differ (`packed_sums` in [`select`] takes the pre-step, whose two
/// sums are one). Every `vec2` first in a sum is one of two lanes
/// [`vector_mates`] took apart (`MKVEC.v2i16 r5, r5^.h0, r6^.h0`, then
/// `FADD.v2f16` of it), the colour's first word the sum of two such
/// `vec2`s, save the second word: the last lane of `Σres` beside the
/// constant plus the last lane of `Σtmp` zero-extended (`U16_TO_U32`,
/// `MKVEC.v2i16` of the lane and the constant, `FADD.v2f16`), two one-lane
/// sums. Another `vec2` first in a sum has no reference and keeps the
/// refusal.
fn post_step_sums(pr: &Pairs, roots: [PairId; 2]) -> bool {
    let node = |x: PairId| pr.nodes[x.ix()];
    let apart = |x: PairId| pr.packed_apart[x.ix()];
    let lone = |x: PairId| pr.scalar[x.ix()] && matches!(node(x), P::Op(Alu::Fadd, _));
    let mk_sum = |n: &P| matches!(*n, P::Op(Alu::Fadd, [x, ..]) if pr.form(x) == Form::Mk);
    let first = matches!(node(roots[0]), P::Op(Alu::Fadd, [x, y, _]) if apart(x) && apart(y));
    let second = matches!(node(roots[1]), P::Op(Alu::Fadd, [x, y, _])
        if matches!((node(x), node(y)),
            (P::Leaf(Leaf::Lane { x: u, first: false, .. }), P::Leaf(Leaf::Zext(w))) if lone(u) && lone(w) && u != w));
    roots[0] != roots[1]
        && first
        && second
        && (0..pr.n).filter(|&i| mk_sum(&pr.nodes[i])).all(|i| match pr.nodes[i] {
            P::Op(_, [x, ..]) => apart(x) || i == roots[1].ix(),
            P::Leaf(_) => false,
        })
}

/// `fadd(fadd(a, b), #c)`, the inner sum used once and of no constant, is
/// `fadd(fadd(a, c), b)` (nir_opt_algebraic.py:2400), which Mesa applies
/// to the vector before `nir_lower_alu_width`. The walk applies it lane by
/// lane, and not where the lane beside `b`'s is a constant the walk
/// folded: `b` the negated `vec2` of a varying's lane and a constant
/// ([`vectorise`]'s lane of a vector `fneg` beside its folded constant
/// lane) and `a` a varying's pair as converted. The constant is added
/// first, the negation a source modifier of the second sum
/// (deqp_fsopform_two_rnd_tex112's `l - vec4(k, 2.0, c, j) + i`:
/// `FADD_IMM.v2f16 r1, r1^, #0xB4004600`, then `FADD.v2f16 r1, r1^,
/// r3^.neg`).
fn negated_mk_sums(pr: &mut Pairs, roots: [PairId; 2]) {
    let reads = |pr: &Pairs, j: usize, x: PairId| match pr.nodes[j] {
        P::Op(op, s) => s[..op.arity()].contains(&x),
        P::Leaf(Leaf::Zext(y) | Leaf::Lane { x: y, .. } | Leaf::Part { x: y, .. }) => y == x,
        P::Leaf(Leaf::Pack { x: y, y: z }) => y == x || z == x,
        P::Leaf(_) => false,
    };
    for j in 0..pr.n {
        let P::Op(Alu::Fadd, [s, c, _]) = pr.nodes[j] else { continue };
        let P::Op(Alu::Fadd, [a, b, _]) = pr.nodes[s.ix()] else { continue };
        let P::Op(Alu::Fneg, [m, ..]) = pr.nodes[b.ix()] else { continue };
        if pr.scalar[j]
            || pr.scalar[s.ix()]
            || roots.contains(&s)
            || !matches!(pr.nodes[c.ix()], P::Leaf(Leaf::Const(_)))
            || !matches!(pr.nodes[a.ix()], P::Leaf(Leaf::Half { swz: Swz::H01, .. }))
            || !matches!(pr.nodes[m.ix()], P::Leaf(Leaf::Mk { first: false, .. }))
            || (0..pr.n).any(|i| i != j && reads(pr, i, s))
        {
            continue;
        }
        pr.nodes[s.ix()] = P::Op(Alu::Fadd, [a, c, PairId::NONE]);
        pr.nodes[j] = P::Op(Alu::Fadd, [s, b, PairId::NONE]);
    }
}
