// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The boolean reduction, integer and mask-select arms of [`walk_instr`].

use super::*;

/// `c` is the 32-bit mask of an integer compare (the index ladder's `ilt`
/// of `nir_lower_indirect_derefs`), no folded boolean and no bool uniform.
fn index_mask(f: &Fs<'_>, c: Val) -> bool {
    !f.prec.highp && f.mask_lane(c) && matches!(f.alu_of(c), Some((Alu::Icmp(_), _)))
}

/// `v` is a lane of a mediump varying as loaded, no operation on it: the
/// element of a local the shader set to the varying (`arr[0] = coords`).
fn lane16(f: &Fs<'_>, v: Val) -> bool {
    f.alu_of(v).is_none() && !f.hp_lane(v) && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
}

/// `v` is a lane of a varying array's element as [`instr_int`]'s 32-bit
/// index ladder selects it: a lane of a mediump varying as loaded
/// ([`lane16`]), or a rung's 32-bit select of such lanes on an index
/// compare's mask, narrowed or not ([`wide32`]).
fn varying32(f: &Fs<'_>, v: Val) -> bool {
    let v = wide32(f, v);
    lane16(f, v)
        || matches!(v, Val::Lane(n, 0) if matches!(
            f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 32, width: 1, src: [c, ..] } if index_mask(f, c)
        ))
}

/// `v` without its narrowing when it is the `f2f16` of a 32-bit select
/// (a rung of [`instr_int`]'s varying ladder, read by the next rung): the
/// select itself, else `v`.
fn wide32(f: &Fs<'_>, v: Val) -> Val {
    match f.alu_of(v) {
        Some((Alu::F2f16, [s @ Val::Lane(n, 0), ..]))
            if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 32, .. }) =>
        {
            s
        }
        _ => v,
    }
}

/// The arms of [`walk_instr`] for boolean reductions, integer operations
/// and selects of masks, in their order: `None` when none takes the
/// instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_int(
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
        ir::Op::Alu(a @ (AluOp::Bany | AluOp::Ball), s) => {
            let n = (1..=4).find(|&n| s[0].swizzle[n - 1..].iter().all(|&c| c == s[0].swizzle[3])).unwrap_or(4);
            let op = if a == AluOp::Bany { Alu::Ior } else { Alu::Iand };
            let mut acc = lane(vals, s[0], n - 1);
            let mut accs = [Val::Undef; 3];
            for i in (0..n - 1).rev() {
                let before = f.nir.n;
                acc = f.mask_op(op, acc, lane(vals, s[0], i), at)?;
                accs[n - 2 - i] = if f.nir.n > before { acc } else { Val::Undef };
            }
            if acc == Val::Undef {
                return Err(MaliError::ColourForm);
            }
            /* `all(a == b)` / `any(a != b)` is one GLSL IR operation
             * (`ir_binop_all_equal`, `ball_iequal`), which
             * `nir_lower_alu_width`'s `lower_reduction` (nir_lower_alu_width.c:
             * 96-126) scalarises from the last lane, each lane's compare
             * right before the merge that reads it: `ieq.z`, `ieq.y`,
             * `iand`, `ieq.x`, `iand` (deqp_intval_reslib_bvec_fs,
             * opfs_equal_bvec2; measured on Mesa 26.2.1's per-pass NIR).
             * The compares the front end made in lane order take that
             * order here. A compare of floats (`all(lessThanEqual(..))`)
             * is its own vector operation, in lane order (reslib_float_fs) */
            let equality = matches!(m.def(s[0].val), Some(ir::Op::Alu(AluOp::Ieq | AluOp::Ine, _)));
            if equality && n > 1 && accs[..n - 1].iter().all(|v| *v != Val::Undef) {
                let lanes: [Val; 4] = [0, 1, 2, 3].map(|i| lane(vals, s[0], i));
                reduction_order(f, &lanes[..n], &accs[..n - 1])?;
            }
            out[0] = acc;
        }
        /* the integer and boolean operations of a mediump shader, as
         * 32-bit values ([`Fs::int_lane`]): folded where the constants
         * decide them (the index of a uniform array element: `int(t.w
         * * 0.0)` is the constant 0 and `fidx + 0` is `fidx`, case 122's
         * program has neither an F32_TO_S32 nor an IADD, uniidx_i), else
         * the compares and conversions the references draw */
        ir::Op::Alu(a, s) if int_op(a) => {
            let w = width_of(m, ir::ValueId(id.0));
            let k = ir_arity(a);
            for i in 0..w.min(4) {
                let x = [lane(vals, s[0], i), lane(vals, s[1], i), lane(vals, s[2], i)];
                if x[..k].contains(&Val::Undef) {
                    if i > 0 {
                        break;
                    }
                    return Err(MaliError::ColourForm);
                }
                out[i] = f.int_lane(m, a, &s, x, at)?;
            }
        }
        /* a mediump select of constants on gl_FrontFacing's 32-bit mask
         * (facing.frag): `bcsel(a, b, b)` is `b`, `bcsel(a, 1.0, 0.0)`
         * `b2f(a)` (nir_opt_algebraic.py), the rest a select of the two
         * constants, which the colour's conversion folds into a 16-bit
         * select as a highp shader's ([`mask_colour`]; builtin_49's
         * `MUX.v2i16 r1, 0x3C000000.h11, 0x0, r0.h00`) */
        /* a condition the walk folded picks its side; `bcsel(inot(a),
         * b, c)` is `bcsel(a, c, b)` (nir_opt_algebraic.py; case 112's
         * `!b && .. ? green : red`, two `MUX.v2i16` on the bool
         * uniform's word, intbig_case112.expect.json) */
        ir::Op::Alu(AluOp::Bcsel, s) if f.bool32(lane(vals, s[0], 0)) || f.mask16(lane(vals, s[0], 0)) => {
            let w = width_of(m, ir::ValueId(id.0));
            let mut narrow = [false; 4];
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let (mut c, mut y, mut z) = (lane(vals, s[0], i), lane(vals, s[1], i), lane(vals, s[2], i));
                if let Some((Alu::Inot, [a, ..])) = f.alu_of(c) {
                    (c, y, z) = (a, z, y);
                }
                *o = match (c, y, z) {
                    (Val::Const(k), ..) => {
                        if k != 0 {
                            y
                        } else {
                            z
                        }
                    }
                    _ if y == z => y,
                    (_, Val::Const(F32_ONE), Val::Const(0)) => f.op32(Alu::B2f, [c, Val::Undef, Val::Undef], at)?,
                    (_, Val::Const(_), Val::Const(_)) => f.op32(Alu::Bcsel, [c, y, z], at)?,
                    /* the lanes of such a select (below) past its scalar
                     * word's (the constant arm's four of a `ConstI32`):
                     * no value */
                    (_, Val::Undef, _) | (_, _, Val::Undef)
                        if i > 0
                            && s[1..].iter().any(|o| usize::from(m.comps_of(o.val)) <= i)
                            && s[1..].iter().any(|o| f.int_word(lane(vals, *o, 0))) =>
                    {
                        Val::Undef
                    }
                    /* an int's select of a 32-bit uniform word and a
                     * constant on a bool uniform (deqp_loops_fs_select's
                     * `ub_true ? ui_three : 0` bound): a 32-bit node,
                     * `CSEL.u32` on the bool's word */
                    (_, Val::Lane(..), Val::Const(_)) | (_, Val::Const(_), Val::Lane(..))
                        if f.bool32(c) && [y, z].iter().any(|&v| f.int_word(v)) =>
                    {
                        f.int32(Alu::Bcsel, [c, y, z], at)?
                    }
                    /* a constant and an fp16 lane on a mediump compare's
                     * mask: a 16-bit `bcsel_pan` (`refract`'s `k < 0.0 ?
                     * 0.0 : ..`, gm2_nbshrf_6; [`bcsel_const_ops`] moves
                     * the colour's operations on it into its sides) */
                    /* `refract`'s by a ratio below one: never taken
                     * (gm2_refrtex_3, [`super::coord_chain::refract_never_total`]) */
                    (_, Val::Const(0), _) if f.is_f16(z) && super::coord_chain::refract_never_total(f, c) => z,
                    (_, Val::Const(_), _) | (_, _, Val::Const(_)) if f.mask16(c) && (f.is_f16(y) || f.is_f16(z)) => {
                        f.node(Alu::Bcsel, [c, y, z], at)?
                    }
                    /* a store at the counter's index into a mediump
                     * vector a kept loop carries (`tmp[i] = coords.x`,
                     * deqp_loops_undef_*): an fp16 select on the 32-bit
                     * mask of the index's compare (`MUX.v2i16` on the
                     * masks' `MKVEC.v2i16`) */
                    (_, y, z) if f.kept.is_some() && f.mask_lane(c) && f.is_f16(y) && f.is_f16(z) => {
                        f.node(Alu::Bcsel, [c, y, z], at)?
                    }
                    /* a read at a run-time index of a mediump varying
                     * array (`res += var[ui_one]`): the ladder
                     * `nir_lower_indirect_derefs` builds on the index's
                     * 32-bit compares selects the fp32 lanes of the
                     * varying's loads as loaded, each rung a `CSEL.u32` of
                     * one lane, the next rung's sides the 32-bit selects
                     * of the last (deqp_idx_varying_vec2_s_d:
                     * `ICMP_OR.s32.lt.m1 r1, u2.w0, 0x1000000.b3, r0`,
                     * `CSEL.u32.eq r6, r1, 0x0, r4, r2`). lower_precision's
                     * `f2fmp` stands on the element read, so each lane of
                     * the read is narrowed alone after the last rung's
                     * selects of all its lanes (`FADD.f32 r6.h0, r6^,
                     * 0x0.neg` below the loop) and two such lanes pair
                     * through `MKVEC.v2i16` where an fp16 operation reads
                     * them (vector16.rs `int_pair16`). Not a lane narrowed
                     * first: Mesa never selects fp16 halves of the
                     * varying here. The program is [`read16`]'s, as the
                     * fp16 ladder's below; in a kept loop Mesa unrolls
                     * the read by the array's bound instead (not lowered) */
                    (_, y, z) if index_mask(f, c) && f.kept.is_none() && varying32(f, y) && varying32(f, z) => {
                        f.read16 = true;
                        narrow[i] = true;
                        f.int32(Alu::Bcsel, [c, wide32(f, y), wide32(f, z)], at)?
                    }
                    /* a read at a run-time index of a mediump local array,
                     * matrix or vector (`res += arr[ui_one]`): the ladder
                     * of selects `nir_lower_indirect_derefs` builds on the
                     * index's 32-bit compares (`idx < 1`, `idx < 3`, `idx <
                     * 2`), each an fp16 select whose side is an fp16 lane
                     * or a mediump varying's lane as loaded
                     * (deqp_idx_read16_tmp_vec4: `ICMP_OR.s32.lt.m1 r9,
                     * u2.w0, 0x1000000.b3, r8`, `MUX.v2i16 r10, r2, r0,
                     * r9.h00`). Outside a kept loop the program is the one
                     * of a loop unrolled by the array it reads
                     * ([`read16`]): its selects pair on the one mask. In a
                     * kept loop the index is the counter and the select
                     * stands in the body (deqp_idx_read16_vec2_dynloop).
                     * Two lanes as loaded are an element of a varying
                     * array on either side, which Mesa selects at 32 bits
                     * (`CSEL.u32` of the fp32 lanes, then a narrowing):
                     * not this select, refused below */
                    (_, y, z)
                        if index_mask(f, c)
                            && [y, z].iter().all(|&v| f.is_f16(v) || lane16(f, v))
                            && (f.is_f16(y) || f.is_f16(z)) =>
                    {
                        f.read16 |= f.kept.is_none();
                        f.node(Alu::Bcsel, [c, y, z], at)?
                    }
                    _ => match super::ffwd_pow::ffwd_select(f, c, y, z, at)? {
                        Some(v) => v,
                        None => super::fselect::select(f, c, y, z, at)?.ok_or(MaliError::Arithmetic)?,
                    },
                };
            }
            /* the narrowing of each lane of a varying array's element,
             * after the selects of every lane; a rung the next rung reads
             * takes its select back ([`wide32`]), the narrowing left
             * unread */
            for (o, _) in out.iter_mut().zip(narrow).filter(|(_, n)| *n) {
                *o = f.node16(Alu::F2f16, [*o, Val::Undef, Val::Undef], 1, at)?;
            }
        }
        /* `sin`, `cos`, `log2` of an fp16 uniform's component: evaluated
         * at fp32 and narrowed (`bi_lower_bit_size`), one 16-bit node a
         * lane, so a reader stays fp16 (case 77's `log2(u_a.z) * 0.25`,
         * `FMA.v2f16` after the narrowing, fsarith_77_transc.expect.json).
         * Another operand (a constant the front end left, gltest's
         * f1_fs `log2(16.0)` in a global's initialiser) has no
         * reference. `exp2` is the next arm */
        _ => return Ok(None),
    }
    Ok(Some(out))
}
