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
//! An unsigned or integer operation at 16 bits ([`vs_alu16u`]).

use super::*;

/// [`vs_uniform16`]'s operation as Mesa's NIR holds it: the vector at 16
/// bits cut into its aligned lane pairs and an odd lane alone
/// (`nir_lower_alu_width` with `bi_vectorize_filter`), each pair's
/// operand an fp16 uniform's word read whole (`u5.w1`), one 16-bit lane in
/// both halves (`r0.h00`, the narrowed attribute of `u_in0 + a_coords`), a
/// two-lane node read whole, a constant's half, or else the `vec2` of its
/// two lanes; a lane alone reads its half (`r1.h11`, `u7.w0.h00`).
/// deqp_unitype_vsmat2_mediump: `FADD.v2f16 r1, u5.w1, r0.h00` per column,
/// `FADD.v2f16 r2, r1.h11, r0.h11` for `res[0][1] + res[1][1]`;
/// deqp_unitype_vsmat3_mediump: the front end's `fmul` of column 1 and
/// `ffma`s of columns 0 and 2, each `FMA.v2f16` of x, y then of z alone;
/// deqp_unitype_vsmat3_lowp: the `fneg` of `u_in0 - u_in1`, the `.neg` of
/// the sum's source.
pub(super) fn vs_alu16u(
    vs: &mut Nir<'_>,
    a: AluOp,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    /* K6a: a `const` matrix's column times an attribute lane */
    if is_const_vec_mat_term(m, a, s) {
        return vs_const_mat16(vs, a, m, w, s, width, out);
    }
    let u = Val::Undef;
    let n = super::super::nir_fs::ir_arity(a);
    let width = vs_width16(w, s, n, width);
    let mut x = [[u; 4]; 3];
    /* the sum of attribute lanes reads a mediump local's load as mediump
     * whatever class the front end gave the load ([`vs_attr_sum16`]) */
    let attr_sum = vs_attr_sum16(vs, m, w, a, s, width)?;
    for k in 0..n {
        let narrow = vs_class_of(vs, m, s[k].val)? == Prec::Medium || attr_sum && vs_attr_sum_narrow(vs, m, s[k])?;
        for i in 0..width {
            x[k][i] = match lane(w, s[k], i) {
                c @ Val::Const(_) => c,
                /* a mediump struct member's fp32 word: its own `f2f16`
                 * (`FADD.f32 r.h0, u.w, 0x0.neg`), paired later
                 * ([`pair_narrowings`]); an attribute's lanes the whole
                 * vector's narrowing */
                v => match vs_lane16(vs, v, narrow).ok_or(MaliError::Defect(Defect::IrIndex))? {
                    l if vs_is_f16(vs, l) => l,
                    l => vs_narrow32(vs, l, vs_local_read(m, s[k]))?,
                },
            };
        }
    }
    let op = match a {
        AluOp::Fmul => Alu::Fmul,
        AluOp::Ffma => Alu::Ffma,
        AluOp::Fneg => Alu::Fneg,
        _ => Alu::Fadd,
    };
    let one = |v: Val| match v {
        Val::Const(c) => half(c).map(Val::Const),
        v => Ok(v),
    };
    if let Some(k) = vs_identity16(op, &x, width) {
        out[..width].copy_from_slice(&x[1 - k][..width]);
        vs.note_user(Prod::Identity);
        return Ok(());
    }
    if matches!(op, Alu::Fmul | Alu::Fadd) && vs_alu16_by_source(vs, op, &[x[0], x[1]], width, out)? {
        return Ok(());
    }
    /* a struct member's narrowed word less 0.0 is the word (the identity
     * at the link, as [`vs_cmp_side`] reads it): the `abs` that reads it
     * is made here, where the narrowing stands, and the narrowing keeps
     * its place before the other members' (deqp_unitype_vsapi_struct:
     * `compare_float(u_var.m0, 0.00)`, `V2F32_TO_V2F16 r1, u5.w1, r1^` of
     * `m0` and `m1.x` in that order) */
    if let (Alu::Fadd, 1, Val::Lane(n, 0), Val::Const(F32_NEG_ZERO)) = (op, width, x[0][0], x[1][0]) {
        if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::F2f16), src: [l, ..], bits: 16, width: 1 }
            if vs_is_member32(vs, l, true))
        {
            out[0] = x[0][0];
            vs.note_user(Prod::Identity);
            return Ok(());
        }
    }
    for k in (0..width).step_by(2) {
        if k + 1 == width {
            let mut src = [u; 3];
            for (j, sj) in src.iter_mut().enumerate().take(n) {
                *sj = one(x[j][k])?;
            }
            let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width: 1 };
            let id = match vs.nodes[..vs.n].iter().position(|y| *y == nd) {
                Some(i) => i as u16,
                None => vs.push_node(nd)?,
            };
            out[k] = Val::Lane(id, 0);
            continue;
        }
        let mut src = [u; 3];
        for (j, sj) in src.iter_mut().enumerate().take(n) {
            *sj = vs_pair16(vs, x[j][k], x[j][k + 1])?;
        }
        if src[..n].iter().all(|v| matches!(v, Val::Const(_))) {
            return Err(MaliError::Defect(Defect::IrIndex));
        }
        let n = vs_node16(vs, op, src)?;
        out[k] = Val::Lane(n, 0);
        out[k + 1] = Val::Lane(n, 1);
    }
    Ok(())
}
