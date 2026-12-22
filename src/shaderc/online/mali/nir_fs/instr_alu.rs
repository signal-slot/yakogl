// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ALU arms of [`walk_instr`] taken first: shapes that cut across
//! operations.

use super::*;

/// Lane `v` is the fp16 product of an fp16 uniform's lane and a constant
/// that [`instr_alu_forms`] builds beside the fp32 lanes of one vector
/// product (deqp_lanefp16_cond_frag1's `0.25 * o`, `FMA.v2f16 r1,
/// u2.w0.h00, 0x34000000.h11, r1^.neg`).
pub(super) fn uniform_const16(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let u16 = |x: Val| matches!(x, Val::Lane(u, _) if matches!(f.nir.nodes[u as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }));
    match f.nir.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 1, src: [x, y, _] } => {
            (u16(x) && matches!(y, Val::Const(_))) || (u16(y) && matches!(x, Val::Const(_)))
        }
        _ => false,
    }
}

/// The fp32 widenings (`f2f32`) of an fp16 uniform's lanes that are the
/// first operand of an fp32 sum or product whose second operand is the
/// float of an integer (`vec4_v + vec4(ivec4_f)`), placed before that
/// conversion: glsl_to_nir emits the first operand's `f162f` (from
/// lower_precision) before the second operand's `i2f32`, and the vector
/// stays one block of four of each after `nir_lower_alu_width`
/// (deqp_sweep226_negapi_uni: the four `F16_TO_F32` of `u2`, then the four
/// `S32_TO_F32` of `u3` / `u4`, then the four `FADD.f32`). `None` per lane
/// where the shape is other: the arm widens it in place, as before (the
/// integer first, deqp_mixprec2_struct_nested). Only a conversion that is
/// the operation's own operand moves, not one a local held before.
fn widen_first(f: &mut Fs<'_>, s: &[ir::Src; 3], vals: &[[Val; 4]], w: usize) -> Result<[Option<Val>; 4], MaliError> {
    let mut out = [None; 4];
    let u16 = |f: &Fs<'_>, v: Val| matches!(v, Val::Lane(n, _) if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }));
    let conv = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, _) => {
            matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::I2f | Alu::U2f), bits: 32, .. })
                && u32::from(f.origin[n as usize]) == s[1].val.0
        }
        _ => false,
    };
    let lanes = (0..w).map(|i| (lane(vals, s[0], i), lane(vals, s[1], i)));
    if w == 0 || f.prec.highp || !lanes.clone().all(|(x, y)| u16(f, x) && conv(f, y)) {
        return Ok(out);
    }
    let pos = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, _) => f.nir.order[..f.nir.len].iter().position(|&x| x == n),
        _ => None,
    };
    let Some(mut k) = lanes.clone().map(|(_, y)| pos(f, y)).min().flatten() else { return Ok(out) };
    let u = Val::Undef;
    for (i, (x, _)) in lanes.enumerate() {
        let nd = NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, u, u], bits: 32, width: 1 };
        let id = f.nir.insert_before(k, nd)?;
        /* the conversion's place in the program order: the key of the
         * selection's events ([`select_highp`]), before it by position */
        f.origin[id as usize] = s[1].val.0 as u16;
        out[i] = Some(Val::Lane(id, 0));
        k += 1;
    }
    Ok(out)
}

/// The fp16 uniform lane `v` is the `f2i32` of (`int(o)` of a mediump
/// `uniform float o`), when it is one.
pub(super) fn uniform_f2i32(f: &Fs<'_>, v: Val) -> Option<Val> {
    let (Alu::F2i32, [o @ Val::Lane(u, _), ..]) = f.alu_of(v)? else { return None };
    matches!(f.nir.nodes[u as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })
        .then_some(o)
        .filter(|_| !f.prec.highp)
}

/// `degrees`: Mesa's factor is the literal 57.29578 (builtin_functions.cpp
/// `_degrees`, 0x42652EE1; the reference's FAU word), the front end's
/// `180.0 / PI` in fp32 one ulp below it. The fp16 walk rounds both to the
/// same half, so only an fp32 product takes the word, and only a call's
/// product as the front end marks it (ir.rs `Module::degrees`): a source's
/// own `x * 57.295776` is 0x42652EE0 in Mesa too, as written
/// (fold-fs-degrees, foldfs_deg_*). The constant's lanes take Mesa's word
/// for instruction `id` alone: what they held is returned, for
/// [`degrees_restore`] once the product is built, since a source's product
/// reads the same shared constant.
fn degrees_word(
    m: &Module<'_>,
    id: ir::InstrId,
    a: AluOp,
    s: &[ir::Src; 3],
    vals: &mut [[Val; 4]],
) -> [Option<(usize, [Val; 4])>; 2] {
    const DEGREES: u32 = (180.0 / core::f32::consts::PI).to_bits();
    let mut kept = [None; 2];
    if a == AluOp::Fmul && m.is_degrees(ir::ValueId(id.0)) {
        for (x, k) in s[..2].iter().zip(&mut kept) {
            if matches!(m.def(x.val), Some(ir::Op::ConstF32(c)) if c.iter().all(|&b| b == DEGREES)) {
                if let Some(v) = vals.get_mut(x.val.0 as usize) {
                    *k = Some((x.val.0 as usize, *v));
                    *v = [Val::Const(DEGREES + 1); 4];
                }
            }
        }
    }
    kept
}

/// The constant lanes [`degrees_word`] changed, as they were.
fn degrees_restore(vals: &mut [[Val; 4]], kept: [Option<(usize, [Val; 4])>; 2]) {
    for (k, v) in kept.into_iter().flatten() {
        if let Some(x) = vals.get_mut(k) {
            *x = v;
        }
    }
}

/// The arms of [`walk_instr`] for arithmetic shapes taken before the per-
/// operation arms (highp, mixed precision, cancelled sums, products and
/// their forms), in their order: `None` when none takes the instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_alu_forms(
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
    /* a mediump operation on the helper's result: the result narrowed
     * at the return, then the operation is the mediump walk's
     * ([`mod_floor::reads_result`], [`Fs::narrow_result`]) */
    if let ir::Op::Alu(a, s) = *op {
        if mod_floor::reads_result(f, m, id, a, &s, vals)? {
            f.narrow_result(a, &s, vals, at)?;
        }
    }
    match *op {
        /* a highp helper's operation in a mediump shader, fp32
         * ([`mod_floor::highp_helper`], terrain fs 1637's `mod` helper) */
        ir::Op::Alu(a, s) if mod_floor::highp_helper(f, m, id, a, &s, vals)? => {
            out = f.helper32(m, a, &s, vals, at, width_of(m, ir::ValueId(id.0)))?;
        }
        ir::Op::Alu(AluOp::Fadd, s)
            if (0..width_of(m, ir::ValueId(id.0)))
                .all(|i| f.add_sub_cancel(lane(vals, s[0], i), lane(vals, s[1], i)).is_some()) =>
        {
            for (i, o) in out.iter_mut().enumerate().take(width_of(m, ir::ValueId(id.0))) {
                let x = f.add_sub_cancel(lane(vals, s[0], i), lane(vals, s[1], i));
                *o = x.ok_or(MaliError::Defect(Defect::IrIndex))?;
            }
        }
        /* an operation on highp constants in a mediump shader (a
         * quotient, a sum, a product): GLSL folds the tree at fp32,
         * and the mediump value that takes it rounds once to fp16
         * ([`highp_const16`]; deqp_vsconst_fsdiv_highp_mat2/_mat3, the FAU words
         * `4100bccd 3c003800` and `b639bcab 3c003db7`;
         * deqp_mixprec2_hp_mat2_add's `in0 + in1`). Only in a shader
         * that declares a global `const highp`: a mediump shader's
         * constant initializers are highp in the IR too, and the
         * front end's expansion of a built-in on them (`atan`) is
         * not what GLSL folds (libm, step B of
         * docs/notes/mali-deqp-cfold2.md) */
        ir::Op::Alu(
            AluOp::Frcp
            | AluOp::Fmul
            | AluOp::Fadd
            | AluOp::Fneg
            | AluOp::Ffma
            | AluOp::Fdot2
            | AluOp::Fdot3
            | AluOp::Fdot4,
            _,
        ) if !prec.highp && prec.highp_consts && highp_const16(m, id.0).is_some() => {
            out = highp_const16(m, id.0).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
        /* a built-in call on constants in a mediump shader (`normalize`,
         * `length`, `dot`, `distance` of a `const` or a literal):
         * Mesa's GLSL front end folds the call at fp32 before
         * lower_precision, which rounds the result once to fp16
         * ([`const_tree32`]; gm2_nonfin_2's `normalize(vec3(0.5, 0.5,
         * 1.0)) * 0.5`, the FAU word 0x32883288, and gm2_nonfin_4's
         * `length(LightPos)`, 0x45d5). Every lane of the operation is
         * such a fold; an operation of constants with no built-in in
         * its tree is the 16-bit fold below ([`fold_const16`]) */
        ir::Op::Alu(
            AluOp::Fdot2
            | AluOp::Fdot3
            | AluOp::Fdot4
            | AluOp::Frsq
            | AluOp::Fsqrt
            | AluOp::Fmul
            | AluOp::Fadd
            | AluOp::Fneg,
            _,
        ) if !prec.highp && builtin16(m, id.0).is_some() => {
            out = builtin16(m, id.0).ok_or(MaliError::Defect(Defect::IrIndex))??;
        }
        /* fp32: one scalar node a lane, as the vertex stage builds it */
        ir::Op::Alu(a, s) if prec.highp => {
            /* an operation on the mediump built-in itself is mediump
             * (lower_precision.cpp:295-312: its precision is its
             * operands'), so Mesa computes it in fp16 when every other
             * operand is a constant or such an fp16 result
             * ([`Fs::alu16`]); with a highp operand it is fp32, the
             * read taken at fp32 as a highp copy's (a highp local or
             * parameter) is, and an fp16 operand widened ([`Fs::widen`]) */
            let arity = ir_arity(a);
            let mut fc = [false; 3];
            for (k, x) in fc.iter_mut().enumerate().take(arity) {
                *x = !prec.frag_coord_highp
                    && matches!(m.def(s[k].val), Some(ir::Op::LoadInput { slot: IoSlot::FragCoord, .. }));
            }
            let w = width_of(m, ir::ValueId(id.0));
            let mut src = [[Val::Undef; 4]; 3];
            for (k, l) in src.iter_mut().enumerate().take(arity) {
                for (i, v) in l.iter_mut().enumerate().take(w) {
                    *v = lane(vals, s[k], i);
                }
            }
            /* the lanes an operand has (a compare's and a conversion's
             * width is its sources', [`Fs::alu32_lanes`]) */
            let n = (0..w).take_while(|&i| src[0][i] != Val::Undef).count();
            /* a lowp or mediump sampler's texel is fp16 (lower_precision's
             * `visit_enter(ir_texture)`: the look-up takes its sampler's
             * precision; hdrsample's `texture(hdr, ..) * 0.25`) */
            /* and a sum of two such look-ups' texels (gm2_texcoord_4's
             * `texture2D(s0, v.xy) + texture2D(s1, v.zw)`: `FADD.v2f16`
             * of the two results' words); a texel plus a constant or a
             * highp value has no reference */
            let texels = (0..arity).all(|k| (0..n).all(|i| f.texel16(src[k][i])));
            let texel = |f: &Fs<'_>, v: Val| (a == AluOp::Fmul || (a == AluOp::Fadd && texels)) && f.texel16(v);
            let low = |f: &Fs<'_>, k: usize| fc[k] || (0..n).any(|i| f.is_f16(src[k][i]) || texel(f, src[k][i]));
            let konst = |k: usize| (0..n).all(|i| matches!(src[k][i], Val::Const(_)));
            if (0..arity).any(|k| low(f, k)) && (0..arity).all(|k| low(f, k) || konst(k)) {
                /* a form [`Fs::alu16`] does not take on no gl_FragCoord
                 * read: fp16 arithmetic of a mixed shader */
                let frag = fc.iter().any(|&b| b);
                out = f.alu16(a, src, fc, n, at).map_err(|e| match e {
                    MaliError::FragCoordMediump if !frag => MaliError::MixedPrecision,
                    e => e,
                })?;
            } else {
                out = f.alu32(m, a, &s, vals, at)?;
                /* a sum with 0.0 the vector rule left (one lane of a
                 * constant vector that is not all zero: `in0 + v_coords`
                 * of a constant matrix with a 0.0 element): Mesa's rules
                 * meet it again once the operation is scalar, fold the
                 * lane and reassociate the sums that read it (`fadd(a,
                 * fadd(a, b))`, nir_opt_algebraic.py:275, then :246;
                 * [`Fs::scalar_sums`]) */
                if matrix_sums(m, a) {
                    f.scalar_sums(&mut out, at)?;
                }
            }
        }
        /* a select of two fp16 values on the island's mask (case 218's
         * `right > 0.5 ? l : n`, whose compare NIR folds into `step`'s
         * own ([`Fs::lane32`]), the texels its sides): the mask's low
         * half (`i2i16`, `pan_nir_lower_bool_to_bitsize`) tests a
         * 16-bit `bcsel_pan`, `MUX.v2i16 r0, r1^.h00, r0^.h00, r2^.h00`
         * (fsarith_218_shadowcmp.expect.json) */
        ir::Op::Alu(AluOp::Bcsel, s)
            if !prec.highp
                && f.fc32(lane(vals, s[0], 0))
                && [1, 2].iter().all(|&k| {
                    let v = lane(vals, s[k], 0);
                    f.is_f16(v) || f.texel16(v)
                }) =>
        {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let (c, y, z) = (lane(vals, s[0], i), lane(vals, s[1], i), lane(vals, s[2], i));
                if c == Val::Undef || y == Val::Undef || z == Val::Undef {
                    if i > 0 {
                        break;
                    }
                    return Err(MaliError::ColourForm);
                }
                *o = f.node(Alu::Bcsel, [c, y, z], at)?;
            }
        }
        /* a mediump ES 3.00 shader's operation on the highp gl_FragCoord
         * or on a value computed from it ([`Fs::fc32`]): lower_precision
         * leaves the whole tree at fp32, so it is a highp shader's
         * operation ([`Fs::alu32`]: NIR's rules on fp32 values), its fp16
         * operands widened ([`Fs::op32`]) */
        ir::Op::Alu(a, s) if !prec.highp && (0..ir_arity(a)).any(|k| (0..4).any(|i| f.fc32(lane(vals, s[k], i)))) => {
            out = f.alu32(m, a, &s, vals, at)?;
        }
        /* a mediump shader's float arithmetic on a highp varying's lanes
         * or on values computed from them ([`Fs::hp32`]), every other
         * operand a constant: the same, a highp shader's operation
         * (deqp_fclane_op_pair_yz's `degrees(v_in0.wy)`: `FMA.f32 r0,
         * r3^, u2.w0, 0x0.neg` a lane). An fp16 operand beside them has
         * no reference: left to the arms below, which refuse it */
        ir::Op::Alu(a, s)
            if !prec.highp
                && (hp32_op(a)
                    || (a == AluOp::Ffma && super::super::nir::is_fmod(m, &s))
                    || mix_ffma(m, a, &s)
                    || smoothstep_inner(m, a, &s)
                    || float_reflect(m, a, &s, vals).is_some())
                /* `exp2` only as `pow`'s ([`Fs::hp_pow32_of`]): alone
                 * it has no reference (deqp_highpfs_hp_exp2_float keeps
                 * its refusal) */
                && (a != AluOp::Fexp2 || (0..4).any(|i| f.hp_pow32_of(lane(vals, s[0], i)).is_some()))
                && ((0..ir_arity(a)).any(|k| (0..4).any(|i| f.hp32(lane(vals, s[k], i), 0)))
                    || reflect_inner(m, a, id.0 as usize, vals))
                && (0..ir_arity(a)).all(|k| {
                    (0..4).all(|i| {
                        let v = lane(vals, s[k], i);
                        /* a highp local's island reads fp16 values beside
                         * it, widened where it does ([`Fs::hp_local`],
                         * [`Fs::op32`]) */
                        v == Val::Undef || matches!(v, Val::Const(_)) || f.hp32(v, 0) || (f.hp_locals() && f.is_f16(v))
                    })
                }) =>
        {
            /* the divisor of a highp quotient by an fp16 uniform's lane is
             * that lane widened: the front end's `x * (1.0 / u)` is Mesa's
             * `fdiv` of the island, `FRCP.f32` of `F16_TO_F32 r5,
             * u14.w1.h0` (gm2_terrtex_5's `length(l) / u_lrange[k]`) */
            /* a mediump local read beside the island: its lanes widened in
             * lane order, in a statement of their own ([`Fs::hp_reads`];
             * gm2_terrtex_5: `eye`'s three `F16_TO_F32` where `h`'s
             * statement stood, `n`'s before `dot(n, l)`) */
            if f.hp_locals() {
                for x in s.iter().take(ir_arity(a)) {
                    let Some(ir::Op::LoadLocal { index: None, .. }) = m.def(x.val) else { continue };
                    let ld = x.val.0 as usize;
                    let lanes = vals.get(ld).copied().unwrap_or([Val::Undef; 4]);
                    if !lanes.iter().any(|&v| f.is_f16(v)) {
                        continue;
                    }
                    for v in lanes {
                        if f.is_f16(v) {
                            f.widen(v, ld)?;
                        }
                    }
                    let nr = usize::from(f.n_hp_reads);
                    if !f.hp_reads[..nr].iter().any(|r| r.0 as usize == ld) {
                        *f.hp_reads.get_mut(nr).ok_or(MaliError::MixedPrecision)? = (ld as u16, at as u16);
                        f.n_hp_reads += 1;
                    }
                }
            }
            if a == AluOp::Fmul && f.hp_locals() {
                for k in 0..2 {
                    for i in 0..4 {
                        let v = lane(vals, s[k], i);
                        let Some((Alu::Frcp, [x, ..])) = f.alu_of(v) else { continue };
                        if !f.is_f16(v) {
                            continue;
                        }
                        let x32 = f.widen_any(x, at)?;
                        let r = f.op32(Alu::Frcp, [x32, Val::Undef, Val::Undef], at)?;
                        if let Some(l) = vals.get_mut(s[k].val.0 as usize) {
                            l[s[k].swizzle[i] as usize & 3] = r;
                        }
                    }
                }
            }
            /* `degrees`: Mesa's word for a call's product ([`degrees_word`]) */
            let kept = degrees_word(m, id, a, &s, vals);
            if a == AluOp::Fsqrt {
                /* `lower_fsqrt` on the vector before the lanes are
                 * split: every lane's `frsq`, then every lane's `frcp`
                 * (deqp_mixprec2_hp_sqrt_vec3: three `FRSQ.f32`, then
                 * three `FRCP.f32`) */
                let w = width_of(m, ir::ValueId(id.0));
                let u = Val::Undef;
                for (i, o) in out.iter_mut().enumerate().take(w) {
                    *o = f.op32(Alu::Frsq, [lane(vals, s[0], i), u, u], at)?;
                }
                for o in out.iter_mut().take(w) {
                    *o = f.op32(Alu::Frcp, [*o, u, u], at)?;
                }
            } else if a == AluOp::Ffract
                && width_of(m, ir::ValueId(id.0)) > 1
                && (0..width_of(m, ir::ValueId(id.0)).min(4)).all(|i| {
                    let x = lane(vals, s[0], i);
                    x != Val::Undef && !matches!(x, Val::Const(_))
                })
            {
                /* `lower_ffract` on the vector before the lanes are split:
                 * every lane's `ffloor`, then every lane's `fneg`, then
                 * every lane's `fadd`, in lane order (NIR's `%3 = ffloor
                 * %2.z, %4 = ffloor %2.x, %5 = ffloor %2.y`, then the three
                 * `fadd`s; deqp_mixres_hp_fract_vec3). The pressure
                 * schedule then folds the phases back into one lane after
                 * another and orders the narrowings, as Mesa's does */
                let w = width_of(m, ir::ValueId(id.0)).min(4);
                let u = Val::Undef;
                let mut fl = [u; 4];
                for (i, o) in fl.iter_mut().enumerate().take(w) {
                    *o = f.op32(Alu::Ffloor, [lane(vals, s[0], i), u, u], at)?;
                }
                for o in fl.iter_mut().take(w) {
                    *o = f.op32(Alu::Fneg, [*o, u, u], at)?;
                }
                for (i, o) in out.iter_mut().enumerate().take(w) {
                    *o = f.op32(Alu::Fadd, [lane(vals, s[0], i), fl[i], u], at)?;
                }
            } else if a == AluOp::Ffma && super::super::nir::is_fmod(m, &s) {
                /* GLSL's `mod(x, y)`, the front end's `ffma(y,
                 * fneg(ffloor(x * frcp(y))), x)` (nir.rs `is_fmod`): Mesa's
                 * `x - y * floor(x / y)` with the negation taken onto the
                 * first factor (nir_opt_algebraic's `fneg(fmul(a, b))`),
                 * `FMA.f32 r1, r0.neg, r4^, r1^`
                 * (deqp_mixprec5_mod_vec2_float), as the vertex shader's
                 * `vs_fmod` */
                let w = width_of(m, ir::ValueId(id.0));
                let u = Val::Undef;
                for (i, o) in out.iter_mut().enumerate().take(w.min(4)) {
                    let (y, nf, x) = (lane(vals, s[0], i), lane(vals, s[1], i), lane(vals, s[2], i));
                    if y == u || x == u {
                        break;
                    }
                    let Some((Alu::Fneg, [fl, ..])) = f.alu_of(nf) else {
                        return Err(MaliError::Defect(Defect::IrIndex));
                    };
                    let ny = f.op32(Alu::Fneg, [y, u, u], at)?;
                    *o = f.op32(Alu::Ffma, [ny, fl, x], at)?;
                }
            } else {
                out = f.alu32(m, a, &s, vals, at)?;
            }
            degrees_restore(vals, kept);
            if matrix_sums(m, a) {
                f.scalar_sums(&mut out, at)?;
            }
        }
        /* fp16 arithmetic on the island's narrowed values ([`Fs::narrowed`];
         * case 218's `(b + 0.5) / 4.0` and `(b + 1.0) / 4.0`): the two
         * halves one vector (`vec2`, `MKVEC.v2i16 r0, r0^.h0, r1^.h0`), the
         * operation one of two lanes as a highp shader's fp16 island
         * ([`Fs::alu16`]: `FADD_IMM.v2f16 r1, r0, #0x38003800`, `FMA.v2f16
         * r1, r1^, 0x34000000.h11, 0x0.neg`) */
        /* and on fp16 results of one lane of those (glmark2's `d =
         * fract(3.0 * d)` steps after the narrowed head, [`Fs::island16`]) */
        /* (a highp local's island narrowed where a mediump variable takes
         * it is an fp16 lane like any other, [`Fs::hp_local`]: the arms
         * below) */
        ir::Op::Alu(a, s)
            if !prec.highp
                && !f.hp_locals()
                && (0..ir_arity(a)).any(|k| {
                    (0..4).any(|i| {
                        let v = lane(vals, s[k], i);
                        /* (not a highp helper's result narrowed at the
                         * return: the walk's own fp16 arms take its
                         * readers, [`mod_floor::narrowed_result`]) */
                        (f.narrowed(v) && !mod_floor::narrowed_result(f, v)) || f.island16(v, 0)
                    })
                })
                && (0..ir_arity(a)).all(|k| {
                    (0..4).all(|i| {
                        let v = lane(vals, s[k], i);
                        v == Val::Undef || matches!(v, Val::Const(_)) || f.narrowed(v) || f.is_f16(v)
                    })
                }) =>
        {
            let w = width_of(m, ir::ValueId(id.0));
            let mut src = [[Val::Undef; 4]; 3];
            for (k, l) in src.iter_mut().enumerate().take(ir_arity(a)) {
                for (i, v) in l.iter_mut().enumerate().take(w) {
                    *v = lane(vals, s[k], i);
                }
            }
            out = f.alu16(a, src, [false; 3], w, at)?;
        }
        /* a product of compare-function results of a mediump shader
         * (dEQP uniform_api's `compare_vecN`, `compare_float(..) *
         * compare_float(..)` of `abs(a - b) < 0.05 ? 1.0 : 0.0`): the
         * mediump return temporary narrows each select (`f2fmp(b2f32(a))`
         * is `b2f16(a)`, nir_opt_algebraic.py:1980), `fmul(b2f(a),
         * b2f(b))` is `b2f(iand(a, b))` (:1679) and `iand(flt(a, c),
         * flt(b, c))` is `flt(fmax(a, b), c)` (:1159): one 16-bit compare
         * of an `FMAX` tree (deqp_mixprec_cmpv4). The product with another
         * mediump value is `fmul(b2f16(a), b)` ([`Fs::op`]); with an fp32
         * value it is the next arm's */
        ir::Op::Alu(AluOp::Fmul, s)
            if (0..m.comps_of(ir::ValueId(id.0)) as usize).all(|i| {
                let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
                let fp32 = |v: Val| f.fp32_lane(v) || (f.select32(v) && f.cmp_select(v).is_none());
                let both = f.cmp_select(x).is_some() && f.cmp_select(y).is_some();
                (f.cmp_select32(x) || f.cmp_select32(y) || both) && !fp32(x) && !fp32(y)
            }) =>
        {
            let w = m.comps_of(ir::ValueId(id.0)) as usize;
            let u = Val::Undef;
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
                /* (masks of both widths: [`Fs::mix_product`]) */
                if let Some(r) = f.mix_product(x, y, at)? {
                    *o = r;
                    continue;
                }
                *o = match (f.cmp_select(x), f.cmp_select(y)) {
                    (Some(_), Some(_)) => match f.chain_product(x, y, at)? {
                        Some(r) => r,
                        None => {
                            let r = f.cmp_product(x, y, at)?;
                            f.mix_extend(r, x, y, at);
                            r
                        }
                    },
                    (Some(a), None) | (None, Some(a)) => {
                        let other = if f.cmp_select(x).is_some() { y } else { x };
                        let b = f.node(Alu::B2f, [a, u, u], at)?;
                        match other {
                            /* the varying the link folded to 1.0: the
                             * start of a select chain ([`Fs::chain_product`]) */
                            Val::Const(F32_ONE) if f.link_one && f.chain_leaf(a).is_some() => {
                                f.chain_start(b, a);
                                b
                            }
                            Val::Const(F32_ONE) => {
                                f.mix_start(b, a, at);
                                b
                            }
                            _ => {
                                let other = f.fp16_operand(other);
                                f.op(AluOp::Fmul, other, b, at, Rule::None, None)?
                            }
                        }
                    }
                    (None, None) => return Err(MaliError::Defect(Defect::IrIndex)),
                };
            }
        }
        /* a highp product or sum on a float uniform Mesa keeps fp32
         * (`FsPrecision::fp32_uniforms`, gl_DepthRange) in a mediump
         * shader: lower_precision leaves the operation at 32 bits (its
         * operand is highp), the narrowing at the store
         * (deqp_unitype_depthrange_fs: `diff * 0.5 + 0.5`, `FMA.f32
         * r0, u3.w0, 0x38000000.h1, 0x38000000.h1`, then `FADD.f32
         * r0.h0`) */
        ir::Op::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s)
            if !prec.highp
                && super::super::nir::class_of(m, ir::ValueId(id.0))? == ir::Prec::High
                && (0..width_of(m, ir::ValueId(id.0))).all(|i| {
                    let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
                    let wide = |v: Val| f.narrowed_uniform(v).is_some() || f.fp32_lane(v);
                    (wide(x) && matches!(y, Val::Const(_))) || (wide(y) && matches!(x, Val::Const(_)))
                }) =>
        {
            let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
            /* `degrees` of the uniform: Mesa's word ([`degrees_word`],
             * foldfs_deg_unif) */
            let kept = degrees_word(m, id, a, &s, vals);
            for (i, o) in out.iter_mut().enumerate().take(width_of(m, ir::ValueId(id.0))) {
                let un = |v: Val| f.narrowed_uniform(v).unwrap_or(v);
                let (x, y) = (un(lane(vals, s[0], i)), un(lane(vals, s[1], i)));
                *o = f.op32(op, [x, y, Val::Undef], at)?;
            }
            degrees_restore(vals, kept);
        }
        /* a product or sum on an fp32 value of a mediump shader (an
         * integer's conversion, case 79's `float(q.x) / 4.0`): lower_
         * precision leaves it at 32 bits, an operation the vertex stage
         * builds (intbig_case79.stderr: `fmul %124, 0.25` at 32 bits,
         * narrowed at the store) */
        ir::Op::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s)
            if (0..width_of(m, ir::ValueId(id.0))).any(|i| {
                let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
                f.fp32_lane(x) || f.fp32_lane(y) || (f.select32(x) && f.select32(y))
            }) =>
        {
            let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
            let w = width_of(m, ir::ValueId(id.0));
            /* an fp16 operand is widened (lower_precision's `f162f` at
             * the edge of the lowered tree: case 42's `uv.x *
             * float(sz.x)`, `F16_TO_F32` then `FMA.f32`) */
            /* a mediump varying's lane is read as loaded, at fp32 (the
             * varying's `f2fmp` is undone where an fp32 operation reads
             * it, `f2f32(f2fmp(a))` is `a`, nir_opt_algebraic.py:1991:
             * deqp_mixcol_int_uniform's `vec4(e, d, c, b) * a` of an
             * `int e`, `S32_TO_F32 r1, u2.w0` then `FMA.f32 r0, r1^,
             * r0^, 0x0.neg` on the load's own word, and its constant
             * lane's `FMA.f32 r1, 0x34000000.h1, r2^, 0x0.neg`) */
            /* a highp varying's lane is the load's fp32 word as well:
             * it has no `f2fmp` (deqp_mixprec2_seq_side's `int(in0 +
             * in2)` of `in0 = float(in1)` and `in2 = v_in2.y`:
             * `S32_TO_F32 r0, r0^` then `FADD.f32 r0, r0^, r1^`) */
            let raw = |f: &Fs<'_>, v: Val| {
                f.alu_of(v).is_none() && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
            };
            let mut lone16 = [None::<(Val, u32)>; 4];
            let early = widen_first(f, &s, vals, w)?;
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
                let u16 = |f: &Fs<'_>, v: Val| matches!(v, Val::Lane(n, _) if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }));
                /* an fp16 uniform's lane beside an integer's float or
                 * a sum of one ([`Fs::int_sum32`]) */
                let intish = |f: &Fs<'_>, v: Val| {
                    let mut int = false;
                    f.int_sum32(v, 0, &mut int) && int
                };
                let ok = |v: Val, o: Val| {
                    f.fp32_lane(v)
                        || f.select32(v)
                        || f.is_f16(v)
                        || matches!(v, Val::Const(_))
                        || raw(f, v)
                        || (u16(f, v) && intish(f, o))
                        || (op == Alu::Fmul && u16(f, v) && matches!(o, Val::Const(_)))
                        || (f.texel(v).is_some() && intish(f, o))
                };
                if !ok(x, y) || !ok(y, x) {
                    return Err(MaliError::MixedPrecision);
                }
                /* a texel beside an integer's float or a sum of one:
                 * lower_precision lowers no operation that reads an
                 * integer's conversion, so the texture's mediump result
                 * is read at fp32 and the look-up stays fp32
                 * (deqp_sweep226_negapi_uni's `... + vec4(uvec4_f) +
                 * texture(sampler_f, ..)`: `TEX_SINGLE .. .32.2d`, then
                 * `FADD.f32 r0, r0^, r4^`) */
                for (v, o) in [(x, y), (y, x)] {
                    if let (Some((j, _)), true) = (f.texel(v), intish(f, o)) {
                        f.tex32(f.look_ups[j].node)?;
                    }
                }
                /* a product by a constant -0.0 (a folded constant
                 * expression's, not GLSL's `-0.0`, which is `fneg(0.0)`)
                 * is 0.0: `fmul(a, 0.0)`'s constant matches a zero of
                 * either sign and the replacement is the rule's own 0.0
                 * (nir_search compares the values; the same reference's
                 * `d * a.y` of `d = float(false) * -1.5`, the word's
                 * second half 0.0: `U16_TO_U32 r0, r0^.h0`) */
                let pz = |v: Val| {
                    if op == Alu::Fmul && v == Val::Const(F32_NEG_ZERO) && folded_neg_zero(m) {
                        Val::Const(0)
                    } else {
                        v
                    }
                };
                /* a constant's product by a constant zero is the same
                 * rule's 0.0, +0.0 whatever the signs: the operation
                 * has a lane that is no constant, so GLSL folds none
                 * of it, and `fmul(a, 0.0)` runs on the scalarised
                 * lane before `nir_opt_constant_folding` would make
                 * the product's -0.0 (deqp_mixprec2_rnd_sconv36's
                 * `-0.75 * float(0)` beside `float(d) * a`: the inline
                 * zero of `MKVEC.v2i16 r1, 0x0.h0, r0^.h0`, no FAU half
                 * of 0x8000) */
                /* the product of two 32-bit booleans' floats is the
                 * float of their `iand` (nir_opt_algebraic.py:1679, as
                 * [`Fs::cmp_product`] at 16 bits), in source order:
                 * dEQP's `result *= compare(..)` over int and bool
                 * uniforms (deqp_fsunif_arr_ivec4: the `LSHIFT_AND.i32`
                 * chain, one `MUX.v2i16`) */
                /* (masks of both widths: [`Fs::mix_product`]) */
                if op == Alu::Fmul && !matches!(x, Val::Const(_)) && !matches!(y, Val::Const(_)) {
                    if let Some(r) = f.mix_product(x, y, at)? {
                        *o = r;
                        continue;
                    }
                }
                if let (Alu::Fmul, Some(_), Some(_)) = (op, f.bool_float(x), f.bool_float(y)) {
                    *o = f.bool_product(x, y, at)?;
                    continue;
                }
                /* an fp16 uniform's lane, or its negation (the walk's
                 * `a - u` is `fadd(a, fneg(u))`), is widened first and
                 * the negation taken at fp32, a source modifier of the
                 * sum (deqp_mixprec2_struct_nested's `F16_TO_F32 r3,
                 * u2.w1.h0`, then `FADD.f32 r1, r1^, r3^.neg`) */
                let neg_u16 = |f: &Fs<'_>, v: Val| match f.alu_of(v) {
                    Some((Alu::Fneg, [u, ..])) if f.is_f16(v) && u16(f, u) => Some(u),
                    _ => None,
                };
                let wide = |f: &mut Fs<'_>, v: Val| -> Result<Val, MaliError> {
                    if u16(f, v) {
                        f.widen_any(v, at)
                    } else if let Some(u) = neg_u16(f, v) {
                        let w = f.widen_any(u, at)?;
                        f.op32(Alu::Fneg, [w, Val::Undef, Val::Undef], at)
                    } else {
                        Ok(v)
                    }
                };
                /* an fp16 uniform's lane by a constant, beside the
                 * fp32 lanes of the same vector product, stays at fp16:
                 * lower_precision lowers the scalarised lane whose
                 * operands are both mediump (deqp_lanefp16_cond_frag1's
                 * `vec4(..) * vec4(-1, o, int(o), p)`: `FMA.v2f16 r1,
                 * u2.w0.h00, 0x34000000.h11, r1^.neg` for `0.25 * o`,
                 * `FMA.f32` for the int's float). It is built after the
                 * fp32 lanes, as Mesa's program has it; its constant is
                 * lower_precision's 16-bit one ([`Fs::alu16`]) */
                if op == Alu::Fmul {
                    let (u, c) = if matches!(x, Val::Const(_)) { (y, x) } else { (x, y) };
                    if let (true, Val::Const(c)) = (u16(f, u), c) {
                        lone16[i] = Some((u, u32::from(f16_rtne(c).ok_or(MaliError::Fp16Inexact)?)));
                        continue;
                    }
                }
                let (x, y) = match early[i] {
                    Some(e) => (e, y),
                    None if intish(f, x) || intish(f, y) => (wide(f, x)?, wide(f, y)?),
                    None => (x, y),
                };
                *o = match (pz(x), pz(y)) {
                    (Val::Const(p), Val::Const(q)) if op == Alu::Fmul && (p == 0 || q == 0) => Val::Const(0),
                    (p, q) => f.op32(op, [p, q, Val::Undef], at)?,
                };
            }
            for (o, l) in out.iter_mut().zip(lone16) {
                if let Some((u, c)) = l {
                    *o = f.node(Alu::Fmul, [u, Val::Const(c), Val::Undef], at)?;
                }
            }
        }
        /* a sum or product of constants (an unrolled loop's `r +=
         * 0.25`, case 72): `nir_opt_constant_folding` at fp16, each
         * operand rounded to fp16 first (lower_precision's constants)
         * and the result rounded (gm2_fsmisc_6's `mix(FILL, LINE, I)`,
         * `1.0 - 0.8` the `0x3268` of `u3.w0`: 0.8 is `0x3A66` first) */
        ir::Op::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s)
            if (0..width_of(m, ir::ValueId(id.0)))
                .all(|i| matches!((lane(vals, s[0], i), lane(vals, s[1], i)), (Val::Const(_), Val::Const(_)))) =>
        {
            let w = width_of(m, ir::ValueId(id.0));
            let (mut p, mut q) = ([0; 4], [0; 4]);
            for i in 0..w {
                let (Val::Const(x), Val::Const(y)) = (lane(vals, s[0], i), lane(vals, s[1], i)) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                (p[i], q[i]) = (x, y);
            }
            /* one instruction per pair (`nir_lower_alu_width`), a lane
             * alone a scalar one ([`fold_group16`]'s zero product) */
            let fe = s[..2].iter().all(|x| front_end_constant(m, x.val, id.0 as usize, 0));
            let link =
                [0, 1].map(|k| matches!(m.def(s[k].val), Some(ir::Op::LoadInput { slot: IoSlot::Varying(_), .. })));
            for g in (0..w).step_by(2) {
                let e = w.min(g + 2);
                let r = fold_group16(a, &p[g..e], &q[g..e], fe, link)?;
                for i in g..e {
                    out[i] = Val::Const(r[i - g]);
                }
            }
        }
        /* a one-lane product of a negated literal the GLSL passes left
         * (glsl.rs `neg_products`: the literal first, `-2.0 * d`):
         * `fneg(fmul(2.0, d))`, the constant first, as that pass rewrites
         * a placed one (gm2_fsmisc_6: `FADD.v2f16 r1, r0.h00, r0.h00`,
         * the late `fadd(d, d)`, then the product and `FADD.v2f16 r0,
         * r0^.neg.h00, 0x0.neg`) */
        ir::Op::Alu(AluOp::Fmul, s) if width_of(m, ir::ValueId(id.0)) == 1 && neg_literal(m, &s).is_some() => {
            let k = neg_literal(m, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let (c, v) = (lane(vals, s[k], 0), f.fp16_operand(lane(vals, s[1 - k], 0)));
            let (Val::Const(c), Val::Lane(..)) = (c, v) else { return Err(MaliError::ArithConstant) };
            /* `-0.0 * b`: `fneg(fmul(0.0, b))`, whose product is 0.0
             * (`fmul(a, 0.0)`, nir_opt_algebraic.py:277) before the link,
             * so `b` is read nowhere and the constant is `fneg(0.0)`
             * (deqp_varyload_rnd57: `vec4(a, a, -0.0 * b, a)`, the FAU
             * word `80008000`, `b` no varying) */
            out[0] = if c == F32_NEG_ZERO {
                Val::Const(F32_NEG_ZERO)
            } else {
                let p = f.node(Alu::Fmul, [Val::Const(c ^ F32_NEG_ZERO), v, Val::Undef], at)?;
                f.neg(p, at)?
            };
        }
        /* `smoothstep`'s last product: the front end's `(t * t) * (3.0 -
         * 2.0 * t)` is Mesa's `t * (t * (3.0 - 2.0 * t))`
         * (builtin_functions.cpp `_smoothstep`; gm2_fsmisc_4: `FMA.v2f16
         * r1, r0.h00, r1^.h00, 0x0.neg`, then `FMA.v2f16 r0, r0^.h00,
         * r1^.h00, 0x0.neg`) */
        ir::Op::Alu(AluOp::Fmul, s)
            if (0..width_of(m, ir::ValueId(id.0)))
                .all(|i| f.smoothstep_tail(lane(vals, s[0], i), lane(vals, s[1], i)).is_some()) =>
        {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
                let t = f.smoothstep_tail(x, y).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let ti = f.node(Alu::Fmul, [t, y, Val::Undef], at)?;
                *o = f.node(Alu::Fmul, [t, ti, Val::Undef], at)?;
            }
        }
        _ => return Ok(None),
    }
    Ok(Some(out))
}
