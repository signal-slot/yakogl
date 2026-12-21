// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! One instruction of the walk ([`walk_instr`]): the dispatch to its
//! families of arms, and the arms of the constants, inputs, locals, outputs
//! and discards.

use super::*;

/// One instruction of a run of [`walk_nodes`]: its lanes, or `None` when
/// the walk leaves it out (a value nothing reads). Out of line, so that the
/// frame of [`walk_nodes`], which the walk nests once per `if` side, kept
/// loop and guarded pass, holds the control flow alone, not the locals of
/// the instruction forms (the stack a compile takes, tests/mali_locals.rs).
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn walk_instr(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    top: bool,
    lp: Option<Unroll<'_>>,
) -> Result<Option<[Val; 4]>, MaliError> {
    let op = m.instr(id).ok_or(MaliError::Defect(Defect::IrIndex))?;
    /* a value no output, discard or condition reads: `nir_opt_dce`
     * removed it before Mesa asks any width or form question */
    if f.ir_live.get(id.0 as usize) == Some(&false) {
        return Ok(None);
    }
    /* a uniform array read at an index the walk folded to a constant
     * (an unrolled loop's counter): Mesa's unrolling makes the deref's
     * index a constant before `nir_lower_uniforms_to_ubo`, so the read
     * is the constant-index one (deqp_uniarray_loop_*_fs, byte-equal
     * to their `*_const_fs`); the index clamped as the IR reads it */
    let folded;
    let op = match *op {
        ir::Op::LoadUniformIdx { base_dw, stride_dw, len, index, comps } if len > 0 => match lane(vals, index, 0) {
            Val::Const(k) => {
                let k = (k as i32).clamp(0, i32::from(len) - 1) as u16;
                folded = ir::Op::LoadUniform { dword_off: base_dw + k * stride_dw, comps };
                &folded
            }
            _ => op,
        },
        _ => op,
    };
    /* a mediump shader's `asin` and `acos`, built whole at fp32 where
     * their expansion ends ([`asincos::asincos`]) */
    if let Some(out) = asincos::asincos(f, m, id, vals, prec)? {
        return Ok(out);
    }
    /* a highp float loop counter's test and step ([`counter32::counter32`]) */
    if let Some(out) = counter32::counter32(f, m, id, op, vals, prec)? {
        return Ok(out);
    }
    /* the families of arms in order: the first that takes the instruction */
    if let Some(out) = instr_io(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    if let Some(out) = instr_alu_forms(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    if let Some(out) = instr_arith(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    if let Some(out) = instr_float(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    if let Some(out) = instr_int(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    if let Some(out) = instr_builtin(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    if let Some(out) = instr_uniform(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    if let Some(out) = instr_tex(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    if let Some(out) = instr_discard(f, m, id, op, vals, locals, prec, top, lp)? {
        return Ok(Some(out));
    }
    Err(MaliError::Defect(Defect::IrIndex))
}

/// Lane `i` of source `s` as the walk holds it.
pub(super) fn lane(vals: &[[Val; 4]], s: ir::Src, i: usize) -> Val {
    vals.get(s.val.0 as usize).map_or(Val::Undef, |v| v[s.swizzle[i] as usize & 3])
}

/// The arms of [`walk_instr`] for constants, inputs, locals and outputs, in
/// their order: `None` when none takes the instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_io(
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
        ir::Op::ConstF32(bits) => out = bits.map(Val::Const),
        /* a 32-bit integer constant is its bits (NIR's `load_const`
         * has no type; femtovg's `texType == 1`), a boolean NIR's
         * 32-bit 0 / ~0 (`pan_nir_lower_bool_to_bitsize`): values the
         * walk folds ([`nir::fold_int`]; case 72's `ivec2(1, 2)` and
         * `bvec2(1, 0)`, case 112's side-effect flags) */
        ir::Op::ConstI32(bits) => out = bits.map(|b| Val::Const(b as u32)),
        ir::Op::ConstBool(bits) => out = bits.map(|b| Val::Const(if b { u32::MAX } else { 0 })),
        ir::Op::LoadInput { slot: IoSlot::Varying(v), comps } => {
            /* a mediump varying of a highp shader is an fp16 load
             * (nir_lower_mediump_io, bifrost_nir.c:914-916) */
            f.mixed |= prec.highp && prec.other >> (v & 31) & 1 != 0;
            /* a lane the vertex shader stores as a constant is that
             * constant ([`super::super::link::FsConsts`]): the load is of
             * the other lanes alone, when one is left */
            let konst = |c: usize| prec.consts.get(v, c as u8);
            /* a lane the vertex shader never writes is an undef
             * ([`super::super::link::FsConsts::undef`]): no load of it */
            let undef = |c: usize| prec.consts.undef(v, c as u8);
            let n =
                if (0..comps as usize).all(|c| konst(c).is_some() || undef(c)) { None } else { Some(f.input(v, at)?) };
            for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                *o = match (konst(c), n) {
                    _ if undef(c) => Val::Undef,
                    (Some(bits), _) => {
                        f.link_one |= bits == F32_ONE;
                        Val::Const(bits)
                    }
                    (None, Some(n)) => Val::Lane(n, c as u8),
                    (None, None) => return Err(MaliError::Defect(Defect::IrIndex)),
                };
            }
        }
        ir::Op::LoadInput { slot: IoSlot::PointCoord, comps } => {
            let n = f.input(POINT_COORD, at)?;
            for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* gl_FragCoord is highp in ES 3.00 and mediump in ES 1.00: a
         * mediump ES 1.00 shader's read is narrowed to fp16
         * ([`Fs::frag_coord16`]); a mediump ES 3.00 shader's is the
         * fp32 lanes, an island of fp32 in the fp16 shader ([`Fs::fc32`];
         * case 218 shadowcmp, fsarith_218_shadowcmp.expect.json,
         * docs/notes/mali-fragcoord-fp16-ops.md), its z and w
         * [`Kind::FragCoordZw`]'s */
        /* a highp shader's z is the special varying's fp32 lane
         * ([`FRAG_Z`], loaded only when read, [`layout`]): Mesa reads it
         * at fp32 where a highp operation does, as the position's x and
         * y (`load_var_special_pan` is 32-bit, bifrost_compile.c:1428) */
        ir::Op::LoadInput { slot: IoSlot::FragCoord, .. } if prec.highp => {
            out = f.frag_coord(at)?;
            out[2] = Val::Lane(f.input(FRAG_Z, at)?, 0);
        }
        /* an ES 1.00 read a highp local takes whole ([`highp_copy`]):
         * lower_precision narrows no bare dereference
         * (lower_precision.cpp:835-843), so the local holds the fp32
         * lanes and every operation on them is fp32 until a mediump
         * variable takes the result (gm2_cf_ifelse_fs.expect.json:
         * `FMA.f32` x2, `FROUND.f32.rtn`, `FADD.f32`, then `FADD.f32
         * r0.h0, r0^, 0x0.neg`) */
        ir::Op::LoadInput { slot: IoSlot::FragCoord, .. } if !prec.frag_coord_highp && highp_copy(m, id.0)? => {
            f.fc_copy = true;
            out = f.frag_coord(at)?;
        }
        ir::Op::LoadInput { slot: IoSlot::FragCoord, .. } if !prec.frag_coord_highp => out = f.frag_coord16(at)?,
        ir::Op::LoadInput { slot: IoSlot::FragCoord, .. } => out = f.frag_coord(at)?,
        /* `load_front_face`: `ICMP_OR.u32.eq.m1` of the primitive
         * flags and 0, the word whole on arch 10 (bifrost_compile.c:
         * 2017-2029; builtin_49.expect.json's `ICMP_OR.u32.eq.m1 r0,
         * r58^, 0x0, 0x0`), a 32-bit mask in either precision */
        ir::Op::LoadInput { slot: IoSlot::FrontFacing, .. } => {
            let before = f.nir.n;
            let n = f.nir.load(Kind::Preload { reg: super::super::ra::PRIMITIVE_FLAGS })?;
            if f.nir.n > before {
                f.origin[n as usize] = at as u16;
            }
            let u = Val::Undef;
            out[0] = f.op32(Alu::Icmp(Cmpf::Eq), [Val::Lane(n, 0), Val::Const(0), u], at)?;
        }
        ir::Op::LoadInput { .. } => return Err(MaliError::SpecialInput),
        ir::Op::LoadLocal { local, index: None, comps } => {
            f.rank_local(local.0 as usize)?;
            let s = locals.get(local.0 as usize).ok_or(MaliError::Defect(Defect::IrIndex))?;
            out[..comps as usize].copy_from_slice(&s[..comps as usize]);
        }
        ir::Op::StoreLocal { local, index: None, src, write_mask } => {
            f.rank_local(local.0 as usize)?;
            let mut lanes = [Val::Undef; 4];
            for (i, t) in lanes.iter_mut().enumerate() {
                *t = lane(vals, src, i);
            }
            /* an fp16 value stored to a highp local is converted at the
             * assignment ([`Fs::widen`]; prec_82's `vec2 p =
             * floor(gl_FragCoord.xy)`, `F16_TO_F32` of each half). A
             * local of a highp shader is highp: one declared at the
             * other width is refused ([`FsPrecision::mixed`]) */
            if prec.highp {
                for (i, t) in lanes.iter_mut().enumerate() {
                    if write_mask & (1 << i) != 0 {
                        *t = f.widen(*t, at)?;
                    }
                }
            }
            /* the other way in a mediump shader: an fp32 value of the
             * highp gl_FragCoord's island ([`Fs::fc32_float`]) stored to a
             * declared mediump variable is narrowed at the assignment
             * (lower_precision retypes the variable, lower_precision.cpp:
             * 1023-1060, and converts at the edge of the tree it cannot
             * lower). A constructor's temporary (the front end's unnamed
             * local) takes its arguments' precision (GLSL ES 3.00 4.5.2)
             * and keeps the fp32 lanes until they are copied to the
             * variable: case 218's `vec2 b = vec2(floor(..), floor(..))`
             * is `FADD.f32 rN.h0, rN^, 0x0.neg` twice after both floors
             * (fsarith_218_shadowcmp.expect.json). A boolean's float
             * (`b2f`, a select of constants) has no precision and is
             * read where it is */
            /* So is an integer's float ([`Fs::fp32_lane`]: `float(res)`
             * stays fp32, lower_precision lowers no conversion from an
             * int) stored to a declared mediump variable (dEQP's
             * `color.x = float(res)`, deqp_intval_opfs_add_int_mediump:
             * `S32_TO_F32 r0, r0^` then `FADD.f32 r0.h0, r0^, 0x0.neg`;
             * [`Fs::narrowed`], [`int_colour16`]) */
            let temporary = m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty());
            /* an integer's float of an fp16 value's integer that a
             * constructor's temporary takes: no `f2fmp` meets the `i2f32`
             * in GLSL IR (the narrowing is at the copy to the variable), so
             * NIR sees `i2f32(f2i32(f2f32(a)))` and folds it to `ftrunc`
             * (`~i2f32(f2i32(a@32))`, nir_opt_algebraic.py:1250) before
             * `f2i32(f2f32(a))` becomes `f2i32(a)`: dEQP's `vec4(in0, in1,
             * in2)` of `int in0 = int(v_in0 * 1.0025)` is `F16_TO_F32`,
             * `FROUND.f32.rtz`, then `FADD.f32 .h0` at the variable
             * (deqp_fcfp16_vcomb_int_ivec2_int_vec4; a `float(in0)` straight
             * to the variable is `i2fmp`, `F16_TO_S32` then `S32_TO_F32`,
             * deqp_fcfp16_int_to_float) */
            if !prec.highp && temporary {
                for (i, t) in lanes.iter_mut().enumerate() {
                    if write_mask & (1 << i) == 0 {
                        continue;
                    }
                    if let Some((Alu::I2f, [p, ..])) = f.alu_of(*t) {
                        if let Some((Alu::F2i32, [a, ..])) = f.alu_of(p) {
                            *t = f.op32(Alu::Ftrunc, [a, Val::Undef, Val::Undef], at)?;
                        }
                    }
                }
            }
            /* a mediump varying's lane stored as loaded to a local named
             * highp (a highp parameter of a call the front end inlined):
             * Mesa's local holds the fp32 word ([`Fs::hp_root`]). Only a
             * local the shader names highp: a looser rule moves
             * deqp_arith_other_bcsel_fs_mediump */
            let named = m.locals.get(local.0 as usize).is_some_and(|d| {
                let h = super::super::name_hash(d.name);
                h != 0 && prec.highp_locals.contains(&h)
            });
            if !prec.highp && !temporary && named && super::super::nir::local_class_of(m, local)? == ir::Prec::High {
                for (i, t) in lanes.iter().enumerate() {
                    if write_mask & (1 << i) == 0 {
                        continue;
                    }
                    if let Some((loc, c)) = f.input_lane(*t).filter(|&(loc, _)| loc < 32) {
                        f.hp_root |= 1u128 << (4 * u32::from(loc) + u32::from(c & 3));
                    }
                }
                /* an fp16 sum stored to it is widened at the assignment,
                 * lane by lane (lower_precision's `f162f`; terrain fs
                 * 4d26's `lVector`, gm2_terrtex_5: `F16_TO_F32 r7, r7^.h0`,
                 * `F16_TO_F32 r11, r9.h1`, `F16_TO_F32 r9, r9^.h0`), and
                 * what reads the local is its island ([`Fs::hp_local`]) */
                for (i, t) in lanes.iter_mut().enumerate() {
                    if write_mask & (1 << i) == 0 || !f.is_f16(*t) || !matches!(f.alu_of(*t), Some((Alu::Fadd, _))) {
                        continue;
                    }
                    *t = f.widen_store(*t, at)?;
                    if let Val::Lane(n, _) = *t {
                        let k = usize::from(f.n_hp_local);
                        *f.hp_local.get_mut(k).ok_or(MaliError::MixedPrecision)? = n;
                        f.n_hp_local += 1;
                    }
                }
            }
            /* a local declared highp keeps the fp32 lanes (glmark2's
             * `highp vec2 FragCoord`, [`highp_copy`]) */
            if !prec.highp && !temporary && super::super::nir::local_class_of(m, local)? != ir::Prec::High {
                for (i, t) in lanes.iter_mut().enumerate() {
                    /* and arithmetic of a highp varying's island
                     * ([`Fs::hp32_float`]; dEQP's `color.yz = res` of a
                     * highp `res`, deqp_fclane_op_pair_yz) */
                    if write_mask & (1 << i) != 0
                        && (f.fc32_float(*t) || f.int_float(*t) || f.hp32(*t, 0) || f.int_sum(*t))
                    {
                        *t = f.narrow_stored(*t, at)?;
                    }
                }
            }
            /* a texel stored to a (highp) local: the look-up returns
             * fp32 ([`Fs::look_up`]) */
            if prec.highp {
                for v in lanes {
                    if let Some((j, _)) = f.texel(v) {
                        f.tex32(f.look_ups[j].node)?;
                    }
                }
            }
            let s = locals.get_mut(local.0 as usize).ok_or(MaliError::Defect(Defect::IrIndex))?;
            for (i, t) in lanes.iter().enumerate() {
                if write_mask & (1 << i) != 0 {
                    s[i] = *t;
                }
            }
        }
        ir::Op::StoreOutput { slot, src } => {
            let mut lanes = [Val::Undef; 4];
            for (i, t) in lanes.iter_mut().enumerate() {
                *t = lane(vals, src, i);
            }
            /* a product of mixed masks whose masks are no measured
             * arrangement keeps the colour's refusal ([`Fs::mix_measured`]) */
            if lanes.iter().any(|&v| f.mix_measured(v) == Some(false)) {
                return Err(MaliError::ColourForm);
            }
            /* an integer output of fewer than four lanes: Mesa pads the
             * store to a vec4 of undefined lanes (pan_nir_lower_fs_outputs.c:
             * 58-80, `nir_shift_channels`) and stores them as 0 (es3prec_int
             * _highp_mul.expect.json's `MOV.i32 r1, 0x0` .. `r3`, es3prec
             * _uint_mediump_mul's `U16_TO_U32 r0, r0^.h0`, `MOV.i32 r1,
             * 0x0`) */
            if prec.colour_int.is_some() {
                /* the front end's scalar or narrow source splats its lanes
                 * (`Src::splat`): the declaration's components say which
                 * are the type's */
                let n = m.outputs.iter().find(|o| o.slot() == slot).map_or(4, |o| o.components as usize);
                for (i, t) in lanes.iter_mut().enumerate() {
                    if i >= n || *t == Val::Undef {
                        *t = Val::Const(0);
                    }
                }
            }
            /* an fp16 value stored to a highp output is converted at the
             * assignment, lane by lane (lower_precision's `f162f`;
             * mixed_44_hdrsample's four `F16_TO_F32 rN, rK.h0/.h1`), the
             * blend the fp32 one */
            if prec.highp && prec.colour_f32 {
                for t in lanes.iter_mut() {
                    *t = f.widen_store(*t, at)?;
                }
            } else if prec.highp {
                /* stored to a mediump colour as they are: no reference
                 * but one texel's product by a constant, an operation
                 * of one lane ([`Fs::alu16`], gm2_texswz_2) */
                f.mixed |=
                    lanes.iter().any(|&t| f.texel16_product(t, 0) && !f.lone_texel_product(t) && !f.texel_pair_sum(t));
            }
            /* a value of an integer's highp tree ([`Fs::int_island`])
             * stored to the mediump colour itself: lower_precision converts
             * it at the assignment, each lane narrowed (`FADD.f32 rN.h0,
             * rN^, 0x0.neg`, deqp_dg_global_cond2) */
            if !prec.highp {
                for t in lanes.iter_mut() {
                    if f.int_island(*t, 0) {
                        *t = f.narrow_stored(*t, at)?;
                    }
                }
            }
            /* a value of a highp varying's island ([`Fs::hp32`]) stored
             * to the mediump colour itself, no mediump variable between
             * (`gl_FragColor = a + b` of highp varyings): the store's
             * narrowing of such a lane has no reference */
            if !prec.highp && lanes.iter().all(|&t| f.transc32_lane(t)) {
                for t in lanes.iter_mut() {
                    *t = f.narrow_stored(*t, at)?;
                }
            }
            if !prec.highp && lanes.iter().any(|&t| f.hp32_float(t)) {
                f.mixed = true;
            }
            match slot {
                IoSlot::FragColor(0) => {
                    if f.colour_rank == u32::MAX {
                        f.colour_rank = f.next_rank;
                        f.next_rank += 1;
                    }
                    f.colour = Some(lanes)
                }
                IoSlot::FragColor(n) if (n as usize) < MAX_TARGETS => f.targets[n as usize - 1] = Some(lanes),
                _ => return Err(MaliError::FragOutput),
            }
        }
        ir::Op::LoadLocal { .. } | ir::Op::StoreLocal { .. } => return Err(MaliError::IndexedLocal),
        /* `(x + d) - d` is `x`: `~fadd(fadd(a, b), fneg(b))` of
         * nir_opt_algebraic.py, an inexact rule GLSL's values take (no
         * `precise`), at the link (gl_nir_opts) before any lowering;
         * the `d` no other operation reads is then left unread, a
         * varying the link drops (deqp_unitype_vsstruct_add's
         * `out0 + dummy - dummy`: the fragment shader's `val.b +
         * val.a` alone, and no varying program) */
        _ => return Ok(None),
    }
    Ok(Some(out))
}

/// The arms of [`walk_instr`] for discards, in their order: `None` when
/// none takes the instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_discard(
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
        ir::Op::Discard if top && lp.is_none() && f.kept.is_none() => {
            f.discard(Val::Const(u32::MAX), id.0 as usize)?;
        }
        ir::Op::Discard => return Err(MaliError::DiscardForm),
        _ => return Ok(None),
    }
    Ok(Some(out))
}
