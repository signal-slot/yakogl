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
//! An operation at 16 bits ([`vs_alu16`]).

use super::*;

/// `fmul` or `fadd` of a mediump local's lanes in the vertex stage, as
/// Mesa's NIR holds it: lower_precision computes the vector at 16 bits
/// (its constants fp16), `nir_lower_alu_width` with `bi_vectorize_filter`
/// cuts it into the operations of its aligned lane pairs (width two at 16
/// bits), and a pair whose four operands are constants folds, each step
/// rounded to fp16 (deqp_intval_opvs_add_int_highp: `vec4(float(res), 0.0,
/// 0.0, 1.0) * 0.1 + 0.5`, the pair x, y `U16_TO_U32 r0, r0^.h0` then
/// `FMA.v2f16 r0, r0^, 0x2E660000.h11, 0x38000000.h11` once [`fuse`] joins
/// the two, the pair z, w the constants 0.5 and 0x38cd). The constant side
/// is one fp16 in both halves; two different constants against a pair have
/// no reference. The late `fadd(fmul(a, b), c)` fusion is [`fuse`]'s; a
/// product's pair that `nir_lower_alu_width` cuts and nothing joins again
/// before it ([`vs_crossed_pair`]) is two one-lane products, which it
/// does not fuse. `at` is the instruction's IR index.
#[allow(clippy::too_many_arguments)]
pub(super) fn vs_alu16(
    vs: &mut Nir<'_>,
    a: AluOp,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    at: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let mut x = [[u; 4]; 2];
    for k in 0..2 {
        for i in 0..width {
            x[k][i] = lane(w, s[k], i);
        }
        /* a vec3's or vec4's kernels: narrowed in pairs first */
        let mut paired = [false; 4];
        if (0..width).all(|i| matches!(x[k][i], Val::Const(_)) || vs_stored_sum(vs, m, s[k], x[k][i]).unwrap_or(false))
        {
            vs_narrow_kernels(vs, &mut x[k], width, &mut paired)?;
        }
        for i in (0..width).filter(|&i| !paired[i]) {
            /* a mediump matrix attribute's column: the load's narrowing */
            if vs_mat_column16(vs, m, w, s, k, width)? {
                if let Val::Lane(n, c) = x[k][i] {
                    vs_narrow_matrix(vs, m, n)?;
                    x[k][i] = vs_narrow_input(vs, n, c)?;
                }
                continue;
            }
            /* the `f2f16` right after the sum ([`vs_narrow_stored`]); of
             * a built-in's result (`max`, `ceil`, a kernel: arith step 2)
             * the vector's conversion after every lane's operation, where
             * the assignment stands (`color.xy = res` of `max(in0, in1)`:
             * both `FMAX.f32`, then both `FADD.f32 r.h0`) */
            if vs_stored_sum(vs, m, s[k], x[k][i])? {
                /* `sign`'s `b2f(0 < x) - b2f(x < 0)` is a built-in's too */
                let sign = matches!(vs_alu_of(vs, x[k][i]), Some((Alu::Fadd, [p, ..])) if vs.is_alu(p, Alu::B2f));
                /* a sum its own assignment stores (`color.z = a + b`):
                 * the `f2f16` right after it (fmafuse_vs_q); one lane of
                 * a vector's assignment (`color.yz = res`): the vector's
                 * `f2f16` after every lane's sum, as a built-in's result
                 * (vsdiff_rest_scaled: both `FMA.f32`, then both `FADD.f32
                 * r.h0`) */
                let sum = vs.is_alu(x[k][i], Alu::Fadd) && !sign && !vs_lane_store_is_vector(m, s[k], i, at);
                x[k][i] = if sum { vs_narrow_stored(vs, x[k][i])? } else { vs_narrow_assigned(vs, x[k][i])? };
            }
        }
    }
    let konst = |v: Val| matches!(v, Val::Const(_));
    /* the constant side second (both commute) */
    if x[0][..width].iter().all(|&v| konst(v)) && !x[1][..width].iter().all(|&v| konst(v)) {
        x.swap(0, 1);
    }
    let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
    /* a constant times a 16-bit product with a constant: Mesa folds the two
     * constants, the folded one first (nir_opt_algebraic.py:2406, an
     * inexact rule; deqp_vscprod_idx_tmp_vec4_staticloop's `FMA.v2f16 r2,
     * 0x34000000.h11, r0, r2^`), which is not lowered here: refused by
     * name. An invariant output's exact products are kept as written
     * (deqp_vscprod_inv_loop0_mediump: `value *= 1.9`, one `FMA.v2f16 r2,
     * r2^, u3.w0, 0x0.neg` per pass) */
    if op == Alu::Fmul && !vs.exact_build {
        let cprod = |v: Val| {
            matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize],
                NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, src: [Val::Const(_), ..] | [_, Val::Const(_), _], .. }))
        };
        /* the whole vector's lanes: one with a lane that is no such
         * product is a vector built of them, which no rule sees through
         * (deqp_vscprod_degrees_mediump_vec3's `color.xyz = res`) */
        if (0..2).any(|k| (0..width).all(|i| konst(x[k][i]) && cprod(x[1 - k][i]))) {
            return Err(MaliError::ArithConstant);
        }
    }
    if let Some(k) = vs_identity16(op, &x, width) {
        out[..width].copy_from_slice(&x[1 - k][..width]);
        vs.note_user(Prod::Identity);
        return Ok(());
    }
    let neglit = op == Alu::Fmul && neg_literal_operand(m, s);
    if !neglit && vs_alu16_by_source(vs, op, &x, width, out)? {
        return Ok(());
    }
    for k in (0..width).step_by(2) {
        let (p, q) = (x[0][k], x[0][k + 1]);
        let (c, d) = (x[1][k], x[1][k + 1]);
        let crossed = op == Alu::Fmul && vs_crossed_pair(m, s, &x, k, at);
        match (p, q, c, d) {
            (Val::Const(p), Val::Const(q), Val::Const(c), Val::Const(d)) => {
                out[k] = Val::Const(fold16(a, p, c)?);
                out[k + 1] = Val::Const(fold16(a, q, d)?);
                vs.note_user(Prod::Folded);
            }
            /* `fmul(a, 1.0)` is `a` (nir_opt_algebraic.py), on the pair
             * `nir_lower_alu_width` cut (gm2_texvert_4: `t * vec4(0.5, 1.0,
             * 1.0, 1.0)` leaves z and w the texels themselves) */
            (Val::Lane(..), Val::Lane(..), Val::Const(a), Val::Const(b))
                if a == F32_ONE && b == F32_ONE && op == Alu::Fmul =>
            {
                out[k] = p;
                out[k + 1] = q;
                vs.note_user(Prod::Identity);
            }
            /* a pair `nir_lower_alu_width` cuts into its lanes and
             * nothing joins again before the late fusion
             * ([`vs_crossed_pair`]): a one-lane product a lane, in the
             * source's operand order, which the sum reading the pair
             * reads as a `vec2` and so stays an `fadd` (fmafuse_vs_q's
             * `FMA.v2f16 r0, 0x40000000.neg.h11, r0^.h00, 0x0.neg`, `FMA.v2f16
             * r1, u5.w1, r1^.h00, 0x0.neg`, `MKVEC.v2i16 r0, r0^.h0,
             * r1^.h0`, then `FADD_IMM.v2f16 r0, r0^, #0x38003800`) */
            _ if crossed && !neglit => {
                for i in [k, k + 1] {
                    let mut src = [x[0][i], x[1][i], u];
                    for v in &mut src[..2] {
                        if let Val::Const(c) = *v {
                            *v = Val::Const(half(c)?);
                        }
                    }
                    out[i] = Val::Lane(vs_node16w(vs, op, src, 1)?, 0);
                }
            }
            /* a negated literal read by more than one product (`-2.0 *
             * a` of a matrix: one `fneg(2.0)` for every column), which
             * glsl.rs leaves to the walk ([`neg_literal_operand`]):
             * `fmul(fneg(a), b)` is `fneg(fmul(a, b))`
             * (nir_opt_algebraic.py:2387), the late `fmul(b, 2.0)` an
             * `fadd(b, b)` (deqp_constprod_litfirst_mat_vs: `FADD.v2f16
             * r0, r0^, r0^`, `FADD.v2f16 r0, r0^.neg, 0x0.neg` per column).
             * Another literal or form has no reference: refused by name */
            (Val::Lane(..), Val::Lane(..), Val::Const(a), Val::Const(b))
                if neglit && !crossed && a == b && a == F32_TWO | F32_NEG_ZERO =>
            {
                let v = vs_vec16(vs, p, q)?;
                let n = vs_node16(vs, Alu::Fadd, [v, v, u])?;
                let r = vs_node16(vs, Alu::Fneg, [Val::Lane(n, 0), u, u])?;
                out[k] = Val::Lane(r, 0);
                out[k + 1] = Val::Lane(r, 1);
            }
            _ if neglit => return Err(MaliError::ArithConstant),
            _ => {
                let v = vs_vec16(vs, p, q)?;
                let kk = match (c, d) {
                    (Val::Const(a), Val::Const(b)) if a == b => Val::Const(half(a)?),
                    /* two constants: one word, the halves in lane order
                     * (gm2_texvert_4's `FMA.v2f16 r0, r0^, u6.w0, 0x0.neg`,
                     * u6.w0 = 0x3C003800 for (0.5, 1.0)); a high half of 0
                     * would read as one half in both, which has no
                     * reference */
                    (Val::Const(a), Val::Const(b)) if half(b)? != 0 => Val::Const(half(a)? | (half(b)? << 16)),
                    /* a sum of two constructors' pairs, each a computed lane
                     * and a constant (`vec4(.., x, 1.0) + vec4(.., y, 0.0)`):
                     * `nir_op_vec2` of the lane and the constant on both
                     * sides, the constant's half read from the FAU, no lane
                     * folded (deqp_vs_constpair_preinc_mediump_mat2: `U16_TO_U32
                     * r1, r2.h0` for `vec2(x, 0.0)`, `MKVEC.v2i16 r2, r2^.h0,
                     * u5.w1.h0` for `vec2(y, 1.0)`, then `FADD.v2f16 r1, r2^,
                     * r1^`) */
                    (Val::Lane(..), Val::Const(_))
                        if op == Alu::Fadd && matches!((p, q), (Val::Lane(..), Val::Const(_))) =>
                    {
                        vs_vec16(vs, c, d)?
                    }
                    (Val::Const(_), _) | (_, Val::Const(_)) => return Err(MaliError::Fp16Inexact),
                    _ => vs_vec16(vs, c, d)?,
                };
                let n = vs_node16(vs, op, [v, kk, u])?;
                out[k] = Val::Lane(n, 0);
                out[k + 1] = Val::Lane(n, 1);
            }
        }
    }
    Ok(())
}

/// One operand of the IR product `s` is a negated float literal
/// (`fneg(#c)`), which glsl.rs `Tree::neg_products` leaves to the walk
/// where the literal is read by more than one product, a literal other
/// than 1.0 in a lane the product reads (`* -1.0` is an fneg, which the
/// walks make as before).
pub(super) fn neg_literal_operand(m: &Module<'_>, s: &[ir::Src; 3]) -> bool {
    s[..2].iter().any(|x| match m.def(x.val) {
        Some(IrOp::Alu(AluOp::Fneg, [c, ..])) => match m.def(c.val) {
            Some(IrOp::ConstF32(v)) => x.swizzle.iter().any(|&l| v[c.swizzle[l as usize & 3] as usize & 3] != F32_ONE),
            _ => false,
        },
        _ => false,
    })
}

/// The aligned lane pair `k` of a mediump vertex product ([`vs_alu16`])
/// is cut into its lanes and stays cut through the late fusion
/// (nir_opt_algebraic.py:3816-3820), as conditionals.fragment.2's is in
/// the fragment walk (nir_fs.rs `Fs::unfused`). GLSL packs a vector
/// constructor's constant arguments into one `ir_constant` in lane order
/// (ast_function.cpp `emit_inline_vector_constructor`), so `vec4(z, c0,
/// c1, c2)` of `const` floats is `vec4(z, k.x, k.y, k.z)`; after
/// `nir_opt_copy_prop` the z,w pair reads `k.yz`, a swizzle across two
/// 16-bit pairs, and `nir_lower_alu_width` cuts the product into two
/// one-lane products (`alu_is_swizzled_in_bounds`, nir_lower_alu_width.c:
/// 72-86), each folded with its constant. `nir_opt_vectorize` joins two
/// such lanes only when the other operand's lanes are one value's (a
/// texture result, measured on the shim but not pinned, as that shader
/// differs from Mesa elsewhere: `vec4(c0, t.x, c1, c2) * t + 0.5` keeps
/// `FMA.v2f16 r0, u6.w1, r1^, 0x38000000.h11`, `(-2.0, 9.0)` one word,
/// and the walk's fusion stands for it); two values'
/// lanes, as two narrowed sums are, stay apart, and the sum that reads
/// them is `fadd(vec2(fmul, fmul), c)`, which the fusion does not match.
/// Traced pass by pass on Mesa 26.2.1's drm-shim (`NIR_DEBUG=print_vs`):
/// `fmul %8 (-2.0), %5` and `fmul %9 (9.0), %6` up to the end
/// (fmafuse_vs_q, _r, _s). True when one side's two lanes are constants
/// of such a constructor that its packing puts in two 16-bit pairs and the
/// other side's two lanes are lanes of two values.
pub(super) fn vs_crossed_pair(m: &Module<'_>, s: &[ir::Src; 3], x: &[[Val; 4]; 2], k: usize, at: usize) -> bool {
    (0..2).any(|j| {
        if !(matches!(x[j][k], Val::Const(_)) && matches!(x[j][k + 1], Val::Const(_))) {
            return false;
        }
        if !matches!((x[1 - j][k], x[1 - j][k + 1]), (Val::Lane(a, _), Val::Lane(b, _)) if a != b) {
            return false;
        }
        let src = s[j];
        /* a constructor: the front end's unnamed temporary */
        let Some(&IrOp::LoadLocal { local, index: None, .. }) = m.def(src.val) else { return false };
        if !m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()) {
            return false;
        }
        let comps = (m.comps_of(src.val) as usize).min(4);
        let mut konst = [None; 4];
        for (l, kc) in konst.iter_mut().enumerate().take(comps) {
            *kc = vs_glsl_constant(m, src.val, l, at, 0);
        }
        /* with no computed lane the constant is the constructor itself,
         * its pairs in bounds */
        if !konst[..comps].contains(&Some(false)) {
            return false;
        }
        let (a, b) = (src.swizzle[k] as usize & 3, src.swizzle[k + 1] as usize & 3);
        if a >= comps || b >= comps || konst[a] != Some(true) || konst[b] != Some(true) {
            return false;
        }
        /* each lane's place in the packed constant: the constant lanes
         * before it */
        let place = |l: usize| konst[..l].iter().try_fold(0usize, |n, c| c.map(|t| n + usize::from(t)));
        matches!((place(a), place(b)), (Some(pa), Some(pb)) if pa / 2 != pb / 2)
    })
}

/// Lane `lane` of `src`, a named local's load read by instruction `at`, was
/// written by an assignment of two or more lanes (`color.yz = res`): GLSL's
/// lower_precision makes one `f2fmp` of the whole stored vector, which
/// `nir_lower_alu_width` cuts after the operations of all its lanes (Mesa
/// 26.2.1's vertex NIR of vsdiff_rest_scaled: `ffma %2.w`, `ffma %2.y`,
/// then `f2f16 %6`, `f2f16 %7`). False for a one-lane assignment
/// (`color.z = a + b`, fmafuse_vs_q) and where the IR does not tell.
pub(super) fn vs_lane_store_is_vector(m: &Module<'_>, src: ir::Src, lane: usize, at: usize) -> bool {
    let Some(&IrOp::LoadLocal { local, index: None, .. }) = m.def(src.val) else { return false };
    if !m.locals.get(local.0 as usize).is_some_and(|d| !d.name.is_empty()) {
        return false;
    }
    let comp = src.swizzle[lane] as usize & 3;
    for o in m.instrs[..at.min(src.val.0 as usize)].iter().rev() {
        if let IrOp::StoreLocal { local: l, index: None, write_mask, .. } = *o {
            if l == local && write_mask >> comp & 1 != 0 {
                return write_mask.count_ones() > 1;
            }
        }
    }
    false
}

/// Lane `lane` of IR value `v`, read before instruction `at`, is a constant
/// expression of GLSL (a literal, a `const` variable, an operation on
/// those), which a vector constructor packs with its other constant
/// arguments ([`vs_crossed_pair`]): `Some(true)`; `Some(false)` for any
/// other value, `None` where the IR does not tell. The vertex walk's
/// reading of nir_fs.rs `glsl_constant`: the IR keeps no `const`
/// qualifier, and the front end stores a `const` that folds at full width
/// ([`Prec::High`], precision.rs). In a mediump product, the only caller's
/// case, a highp float variable read is such a `const`: any other highp
/// operand would make the product highp. A mediump float variable is no
/// constant expression.
pub(super) fn vs_glsl_constant(m: &Module<'_>, v: ValueId, lane: usize, at: usize, depth: u8) -> Option<bool> {
    if depth > 8 {
        return None;
    }
    match *m.def(v)? {
        IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_) => Some(true),
        IrOp::Alu(op, s) => {
            let mut all = Some(true);
            for x in &s[..super::super::nir_fs::ir_arity(op)] {
                match vs_glsl_constant(m, x.val, x.swizzle[lane] as usize & 3, at, depth + 1) {
                    Some(true) => {}
                    Some(false) => return Some(false),
                    None => all = None,
                }
            }
            all
        }
        IrOp::LoadLocal { local, index: None, .. } => {
            let decl = m.locals.get(local.0 as usize)?;
            if decl.name.is_empty() {
                /* a constructor's temporary: the store of this lane */
                for o in m.instrs[..at.min(v.0 as usize)].iter().rev() {
                    if let IrOp::StoreLocal { local: l, index: None, src, write_mask } = *o {
                        if l == local && write_mask >> lane & 1 != 0 {
                            return vs_glsl_constant(m, src.val, src.swizzle[lane] as usize & 3, at, depth + 1);
                        }
                    }
                }
                return None;
            }
            match (decl.ty.scalar, m.local_prec_of(local)) {
                (ir::ScalarType::F32, Prec::Medium) => Some(false),
                (ir::ScalarType::F32, Prec::High) => Some(true),
                _ => None,
            }
        }
        IrOp::LoadLocal { .. } => None,
        _ => Some(false),
    }
}

/// [`vs_alu16`] of a vec3 or vec4 whose lanes are the halves of carried
/// 16-bit values (a kept loop's pairs and a vec3's lone half,
/// [`vs_kept_begin`]) under a swizzle that crosses them, against one
/// constant: `nir_lower_alu_width` cuts an aligned pair whose two lanes are
/// not one two-lane value's into its lanes (`alu_is_swizzled_in_bounds`),
/// and `nir_opt_vectorize` joins two lanes of one value, the joined
/// operation where the earlier one stood, a lane alone its own 16-bit
/// operation (deqp_vsloop4_idx_vec4_dl_static's `coords.yzwx * 0.5`: Mesa's
/// NIR `fmul %9.yx`, then `fmul %10` of z, w; _vec3_dl_direct's
/// `coords.yzx`: `fmul %10.yx`, then z alone `fmul %11`). False for any other
/// operation, which [`vs_alu16`] builds by aligned pairs.
pub(super) fn vs_alu16_by_source(
    vs: &mut Nir<'_>,
    op: Alu,
    x: &[[Val; 4]; 2],
    width: usize,
    out: &mut [Val; 4],
) -> Result<bool, MaliError> {
    let u = Val::Undef;
    if width < 3 {
        return Ok(false);
    }
    let Val::Const(c) = x[1][0] else { return Ok(false) };
    if (0..width).any(|i| x[1][i] != Val::Const(c)) {
        return Ok(false);
    }
    let mut node = [0u16; 4];
    for i in 0..width {
        match x[0][i] {
            Val::Lane(n, _) if vs_is_f16(vs, x[0][i]) && matches!(vs.nodes[n as usize].kind, Kind::Phi) => node[i] = n,
            _ => return Ok(false),
        }
    }
    /* only a swizzle that crosses: an aligned pair of two values' lanes */
    let crossed = (0..width / 2).any(|k| node[2 * k] != node[2 * k + 1] || x[0][2 * k] != Val::Lane(node[2 * k], 0));
    if !crossed {
        return Ok(false);
    }
    let kk = Val::Const(half(c)?);
    let mut done = [false; 4];
    for i in 0..width {
        if done[i] {
            continue;
        }
        /* the later lane of the same value joins lane `i`, the joined
         * operation where the earlier one stood (Mesa's NIR of
         * deqp_vsloop4_idx_vec4_dl_static: `fmul %9.yx` before `fmul %10`) */
        match (i + 1..width).find(|&j| node[j] == node[i]) {
            Some(j) => {
                let v = vs_vec16(vs, x[0][i], x[0][j])?;
                let n = vs_node16(vs, op, [v, kk, u])?;
                out[i] = Val::Lane(n, 0);
                out[j] = Val::Lane(n, 1);
                done[j] = true;
            }
            None => {
                let n = vs_node16w(vs, op, [x[0][i], kk, u], 1)?;
                out[i] = Val::Lane(n, 0);
            }
        }
        done[i] = true;
    }
    Ok(done[..width].iter().all(|&d| d))
}

/// The front end's run-time lane read of an fp16 vector (`lower.rs`
/// `vector_lane_select`: `bcsel(i == 0, v.x, bcsel(i == 1, v.y, ..))`,
/// whose outermost select this is: `c` the compare with 0, `t` lane 0, `e`
/// the rest of the chain) as Mesa's `nir_vector_extract` builds it,
/// `_nir_select_from_array_helper`'s bisection of the index with `ilt`
/// (nir_builder.c), the upper half first: deqp_vsloop4_idx_vec3_dl_dynsub's
/// `tmp[ui_zero]`, `ICMP_OR.s32.lt.m1 r1, u5.w1, 0x3020100.b2, r0` and
/// `MUX.v2i16 r1, r3.h00, r2.h11, r1^.h00`, then the compare with 1 and
/// `MUX.v2i16 r1, r1^.h00, r2.h00, r4^.h00`. None for any other select.
pub(super) fn vs_bisect16(vs: &mut Nir<'_>, c: Val, t: Val, e: Val) -> Result<Option<Val>, MaliError> {
    let eq = |vs: &Nir<'_>, c: Val| match c {
        Val::Lane(n, 0) => match vs.nodes[n as usize] {
            NirNode {
                kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)),
                src: [i, Val::Const(k), Val::Undef],
                bits: 32,
                width: 1,
            } => Some((i, k)),
            _ => None,
        },
        _ => None,
    };
    let Some((i, 0)) = eq(vs, c) else { return Ok(None) };
    if matches!(i, Val::Const(_)) {
        return Ok(None);
    }
    let mut lanes = [Val::Undef; 4];
    lanes[0] = t;
    let mut n = 1;
    let mut rest = e;
    loop {
        let next = match rest {
            Val::Lane(m, 0) => match vs.nodes[m as usize] {
                NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, t, e], bits: 16, width: 1 } => match eq(vs, c) {
                    Some((j, k)) if j == i && k as usize == n => Some((t, e)),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        match next {
            Some((t, e)) if n < 3 => {
                lanes[n] = t;
                n += 1;
                rest = e;
            }
            _ => break,
        }
    }
    lanes[n] = rest;
    n += 1;
    /* lanes 0 .. n - 1 of one vector: its pairs' halves in order (a kept
     * loop's carried pairs and a vec3's lone half), so no other select
     * (a lane write's `bcsel(i == 0, x, v.x)`) is taken */
    let of_vector = (0..n).all(|j| match lanes[j] {
        Val::Lane(m, c) => {
            let first = if j < 2 { lanes[0] } else { lanes[2] };
            vs_is_f16(vs, lanes[j])
                && usize::from(c) == j % 2
                && matches!(first, Val::Lane(f, 0) if f == m)
                && (j % 2 == 0 || vs.nodes[m as usize].width == 2)
        }
        _ => false,
    });
    if n < 2 || !of_vector || (n > 2 && lanes[2] == lanes[0]) {
        return Ok(None);
    }
    fn half(vs: &mut Nir<'_>, i: Val, lanes: &[Val], start: usize, end: usize) -> Result<Val, MaliError> {
        if end - start == 1 {
            return Ok(lanes[start]);
        }
        let mid = start + (end - start) / 2;
        let hi = half(vs, i, lanes, mid, end)?;
        let lo = half(vs, i, lanes, start, mid)?;
        let c = vs.alu(Alu::Icmp(Cmpf::Lt), i, Val::Const(mid as u32), Val::Undef)?;
        let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, lo, hi], bits: 16, width: 1 };
        Ok(Val::Lane(vs.push_node(nd)?, 0))
    }
    Ok(Some(half(vs, i, &lanes, 0, n)?))
}

/// A mediump `fadd` whose operand lanes are a mediump attribute's 32-bit
/// lanes, 16-bit lanes and constants, one at least an attribute's: Mesa's
/// is fp16 (lower_precision narrows the attribute where the sum reads it,
/// the whole vector's `f2fmp`, `V2F32_TO_V2F16` of `xy` then of `zw`), and
/// a sum of one lane is an operation of its 16-bit halves, `FADD.v2f16 r0,
/// r0^.h00, r0^.h11` (deqp_vs_sum16_lanes: `in0.x + in0.y + in0.z +
/// in0.w`, then `F16_TO_F32` at the varying store). [`vs_uniform16`] takes
/// it to [`vs_alu16u`], which narrows the attribute ([`vs_narrow32`]).
pub(super) fn vs_attr_sum16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<bool, MaliError> {
    /* an invariant output's exact sums keep the refusal the fp32 walk
     * gives them (deqp_loops2_vs_inv_mediump_2: Mesa's `x / 1.0` is gone,
     * this walk's exact build keeps it as a product) */
    if a != AluOp::Fadd || width == 0 || vs.exact_build {
        return Ok(false);
    }
    /* a sum with a constant vector (`color += a_0` of a `vec4(0.0)`, the
     * identity Mesa keeps at 32 bits: deqp_arith_other_storeoutput_fs_none)
     * is no sum of lanes */
    if s[..2].iter().any(|sk| (0..width).all(|i| matches!(lane(w, *sk, i), Val::Const(_)))) {
        return Ok(false);
    }
    let mut attr = false;
    for sk in &s[..2] {
        let narrow = vs_attr_sum_narrow(vs, m, *sk)?;
        for i in 0..width {
            match lane(w, *sk, i) {
                Val::Const(_) => {}
                v if vs_is_f16(vs, v) => {}
                Val::Lane(n, _)
                    if narrow && matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) =>
                {
                    attr = true
                }
                _ => return Ok(false),
            }
        }
    }
    Ok(attr)
}

/// Source `s` of a mediump sum is read at 16 bits ([`vs_attr_sum16`]): a
/// mediump value, or a load of a local of any class. lower_precision lowers
/// no function parameter, and the front end classes the storage of one
/// whose argument is forwarded whole (`sum(e)` of
/// deqp_arith_other_x_vs_mediump's `func(.., vec4 e)`) highp; Mesa's mediump
/// sum reads it through an `f2fmp`, the attribute's narrowing.
pub(super) fn vs_attr_sum_narrow(vs: &Nir<'_>, m: &Module<'_>, s: ir::Src) -> Result<bool, MaliError> {
    Ok(medium_src(vs, m, s)? || matches!(m.def(s.val), Some(IrOp::LoadLocal { .. })))
}
