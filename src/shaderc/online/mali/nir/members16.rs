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
//! Uniform and struct-member lanes at 16 bits ([`vs_uniform16`]).

use super::*;

/// Lane `c` of the 32-bit uniform load `n` (a struct member's fp32 word,
/// [`vs_is_member32`]) narrowed for a 16-bit reader: the word's own
/// one-lane `f2f16` (`f2fmp` where lower_precision reads the member at its
/// mediump precision, `FADD.f32 r.h0, u.w, 0x0.neg`), CSE'd; two of one
/// joined load's aligned word pair are joined later ([`pair_narrowings`]:
/// deqp_unitype_vsapi_struct's `(m0, m1.x)`, `(m1.y, m1.z)`).
pub(super) fn vs_narrow_uniform(vs: &mut Nir<'_>, n: u16, c: u8) -> Result<Val, MaliError> {
    let u = Val::Undef;
    Ok(Val::Lane(vs_node16w(vs, Alu::F2f16, [Val::Lane(n, c), u, u], 1)?, 0))
}

/// Lane `c` of a struct member's fp32 words `n` read at 16 bits as Mesa's
/// NIR holds it: lower_precision's `f2fmp` of the whole member vector,
/// cut into one-word narrowings ([`vs_narrow_uniform`]) that
/// [`pair_narrowings`] joins by the block's words, and the member's 16-bit
/// vector rebuilt from them (`vec4`, its aligned lane pairs `MKVEC.v2i16`:
/// deqp_unitype_vsapi_struct's `m1`, narrowed as `(m0, x)`, `(y, z)`, `w`,
/// rebuilt `MKVEC.v2i16 r0, r1.h1, r0^.h0` of `x, y`). A pair the joins
/// leave whole is no `MKVEC` ([`pair_narrowings`] reads it through).
pub(super) fn vs_member_lane16(vs: &mut Nir<'_>, n: u16, c: u8) -> Result<Val, MaliError> {
    let Kind::Uniform { comps, .. } = vs.nodes[n as usize].kind else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let lo = c & !1;
    if lo + 1 >= comps {
        return vs_narrow_uniform(vs, n, c);
    }
    let a = vs_narrow_uniform(vs, n, lo)?;
    let b = vs_narrow_uniform(vs, n, lo + 1)?;
    let id = vs_node16(vs, Alu::Vec2, [a, b, Val::Undef])?;
    Ok(Val::Lane(id, c - lo))
}

/// [`vs_lane16`]'s 32-bit lane `l` narrowed: an attribute's through the
/// whole vector's narrowing ([`vs_narrow_input`]); a uniform word alone
/// ([`vs_narrow_uniform`]), or with `local` (read through a mediump local
/// that holds the member) as a lane of the member's rebuilt 16-bit vector
/// ([`vs_member_lane16`]).
pub(super) fn vs_narrow32(vs: &mut Nir<'_>, l: Val, local: bool) -> Result<Val, MaliError> {
    let Val::Lane(n, c) = l else { return Err(MaliError::Defect(Defect::IrIndex)) };
    match vs.nodes[n as usize].kind {
        Kind::Uniform { .. } if local => vs_member_lane16(vs, n, c),
        Kind::Uniform { .. } => vs_narrow_uniform(vs, n, c),
        _ => vs_narrow_input(vs, n, c),
    }
}

/// Source `s` is a load of a local: lower_precision narrows a member
/// copied whole into a mediump variable (an inlined function's parameter,
/// deqp_unitype_vsapi_struct's `compare_vec4(u_var.m1, ..)`) at the copy,
/// the whole vector, where a swizzled read of the member itself
/// (deqp_unif2_arr_struct_array's `s[0].b[1].b[0].x`) narrows the lanes it
/// reads.
pub(super) fn vs_local_read(m: &Module<'_>, s: ir::Src) -> bool {
    matches!(m.def(s.val), Some(IrOp::LoadLocal { .. }))
}

/// The lane `v` is a 32-bit uniform word read by a mediump operand
/// (`narrow`): a struct member's, which Mesa's block keeps fp32 while
/// lower_precision gives the read the member's own precision
/// (lower_precision.cpp:362-370), so a mediump expression narrows the word
/// where it reads it (`f2fmp`; deqp_unif2_arr_struct_array: `FADD.f32 r0.h0,
/// u7.w1, 0x0.neg`, two words of one load `V2F32_TO_V2F16`). A plain
/// mediump float uniform is fp16 in the block ([`fp16_uniform`]), so a
/// 32-bit float word under a mediump operand is a member's. A member the
/// struct declares mediump is narrowed whatever class the front end gave
/// the read (`compare_float(u_var[0].m0, -4.60)`: the argument is the
/// member's load itself, classed High, and Mesa's `f2fmp` stands where the
/// mediump parameter takes it; deqp_intvalvs_fv_sia6: `V2F32_TO_V2F16 r0,
/// u5.w1, r0^` of `m0` and `m1.x`).
pub(in super::super) fn vs_is_member32(vs: &Nir<'_>, v: Val, narrow: bool) -> bool {
    matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. })
        && (narrow || vs.member_f16[n as usize / 64] & (1 << (n % 64)) != 0))
}

/// The lane is an fp16 uniform's ([`Kind::Uniform`] at 16 bits, or an
/// fp16 array element read at a run-time index, [`uniform_idx16`], or a
/// mediump matrix member's narrowed words, [`vs_is_member16`]), read
/// through its `f2f32` or not.
pub(super) fn vs_is_uniform16(vs: &Nir<'_>, v: Val) -> bool {
    matches!(vs_lane16(vs, v, false), Some(Val::Lane(n, _))
        if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. } | Kind::UniformIdx { .. }, bits: 16, .. })
            || vs_is_member16(vs, n))
}

/// Node `n` is the `f2f16` of a struct's mediump matrix member's fp32
/// words (the walk's `LoadUniform` arm, [`member16`]): one or two lanes of
/// a 32-bit uniform load.
pub(super) fn vs_is_member16(vs: &Nir<'_>, n: u16) -> bool {
    let nd = vs.nodes[n as usize];
    nd.kind == Kind::Alu(Alu::F2f16)
        && nd.bits == 16
        && matches!(nd.src[0], Val::Lane(x, _)
            if matches!(vs.nodes[x as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }))
}

/// IR value `v` (a highp matrix array's column) reaches mediump operations
/// only, through locals that copy it whole (the parameters dEQP's
/// `compare_mat4` and `compare_vec4` inline to): every reader is a store
/// of it whole into a local that nothing else writes, every load of that
/// local is such a value in turn, and every operation at the end of
/// those copies is classed mediump. Mesa narrows the column where it is
/// passed to the mediump parameter (lower_precision's `f2fmp`), a pair of
/// words at a time.
pub(super) fn vs_copied_to_medium(vs: &Nir<'_>, m: &Module<'_>, v: ValueId) -> Result<bool, MaliError> {
    fn walk(vs: &Nir<'_>, m: &Module<'_>, v: ValueId, depth: u8) -> Result<bool, MaliError> {
        if depth > 4 {
            return Ok(false);
        }
        let mut readers = 0;
        for (j, op) in m.instrs.iter().enumerate() {
            let mut hit = false;
            op.for_each_src(|x| hit |= x.val == v);
            if !hit {
                continue;
            }
            readers += 1;
            let local = match *op {
                IrOp::StoreLocal { local, index: None, write_mask: 15, .. } if depth < 4 => local,
                IrOp::Alu(..) if depth > 0 && vs_class_of(vs, m, ValueId(j as u32))? == Prec::Medium => continue,
                _ => return Ok(false),
            };
            let mut loads = 0;
            for (i, o) in m.instrs.iter().enumerate() {
                match *o {
                    IrOp::LoadLocal { local: l, index: None, .. } if l == local => {
                        loads += 1;
                        if !walk(vs, m, ValueId(i as u32), depth + 1)? {
                            return Ok(false);
                        }
                    }
                    IrOp::LoadLocal { local: l, .. } | IrOp::StoreLocal { local: l, .. } if l == local && i != j => {
                        return Ok(false)
                    }
                    _ => {}
                }
            }
            if loads == 0 {
                return Ok(false);
            }
        }
        Ok(readers > 0)
    }
    walk(vs, m, v, 0)
}

/// Uniform `u`, read by instruction `id` of the vertex walk, is a struct's
/// mediump or lowp `mat2`, `mat3` or `mat4` member, one an array or not:
/// Mesa's block holds it as fp32 words (lower_precision.cpp:1029-1031 asks
/// for a float base type, so a struct keeps its members fp32), and the
/// mediump operations that read it narrow it (`f2fmp`, `V2F32_TO_V2F16` of
/// each aligned pair of a column: deqp_vsuniarr_struct_mat,
/// deqp_vsuarr_init_struct_mat). `fp16` answers for a member by its
/// declaration (mod.rs `compile_stage`).
pub(super) fn member16(u: &ir::UniformDecl<'_>, fp16: &dyn Fn(&str) -> bool) -> bool {
    u.name.contains('.') && !u.name.starts_with("gl_") && matrix_cols(u.gl_type).is_some() && fp16(u.name)
}

/// The lanes of an `fmul` / `fadd` / `ffma` that are computed: those up to
/// the first one an operand leaves undefined (a mat3 or mat2 column in the
/// front end's four-lane matrix product, deqp_unitype_vsmat3_mediump).
pub(super) fn vs_width16(w: &Walk<'_>, s: &[ir::Src; 3], n: usize, width: usize) -> usize {
    (0..width).take_while(|&i| (0..n).all(|k| lane(w, s[k], i) != Val::Undef)).count()
}

/// A `fmul` / `fadd` / `ffma` / `fneg` the front end classed mediump whose
/// operands are an fp16 uniform's lanes, mediump attributes' lanes, 16-bit
/// lanes and constants, one at least an fp16 uniform's, or 16-bit lanes and
/// constants alone at a width [`vs_pairs16`] does not take (an odd one):
/// Mesa computes it at 16 bits (lower_precision with `fp16_const_buffers`
/// keeps the uniform fp16 and narrows the attribute where the expression
/// reads it), [`vs_alu16u`].
pub(super) fn vs_uniform16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<bool, MaliError> {
    let n = super::super::nir_fs::ir_arity(a);
    let wd = vs_width16(w, s, n, width);
    /* a sum of mediump attribute lanes ([`vs_attr_sum16`]) */
    if vs_attr_sum16(vs, m, w, a, s, wd)? {
        return Ok(true);
    }
    let (mut uni, mut half, mut any) = (false, true, false);
    for k in 0..n {
        let narrow = vs_class_of(vs, m, s[k].val)? == Prec::Medium;
        for i in 0..wd {
            let v = lane(w, s[k], i);
            match v {
                Val::Const(_) => {}
                /* a mediump struct member's fp32 word, narrowed where read */
                v if vs_is_member32(vs, v, narrow) => {
                    uni = true;
                    half = false;
                    any = true;
                }
                v if vs_lane16(vs, v, narrow).is_some() => {
                    /* an fp16 vertex look-up's texel under the `f2f32` the
                     * walk reads it through is fp16 like a uniform's lane
                     * (deqp_texmisc_tv_2d_compare's `texel.y - 0.12`) */
                    let tex = matches!(vs_lane16(vs, v, false), Some(Val::Lane(t, _)) if vs_is_tex16(vs, t));
                    uni |= vs_is_uniform16(vs, v) || tex;
                    half &= vs_is_f16(vs, v);
                    any = true;
                }
                _ => return Ok(false),
            }
        }
        /* a pair of an fp16 uniform's lanes is its first word or one of
         * its first two lanes twice ([`vs_pair16`]); a later word (a vec4's
         * or a mat4 column's z and w) has no form here and keeps the fp32
         * walk (deqp_misc_spill_*'s `u_in0 * u_in1` of two mat4) */
        for c in (0..wd.saturating_sub(1)).step_by(2) {
            let (p, q) = (lane(w, s[k], c), lane(w, s[k], c + 1));
            if !vs_is_uniform16(vs, p) && !vs_is_uniform16(vs, q) {
                continue;
            }
            let drawn = matches!((vs_lane16(vs, p, false), vs_lane16(vs, q, false)),
                (Some(Val::Lane(a, i)), Some(Val::Lane(b, j))) if a == b && i % 2 == 0 && (j == i + 1 || i == j)
                    || a == b && i == j);
            if !drawn {
                return Ok(false);
            }
        }
    }
    /* an attribute matrix's product with an attribute vector: the
     * attributes narrowed where the product reads them */
    let attr_mat = any && (is_attr_vec_mat_term(m, a, s) || is_const_vec_mat_term(m, a, s));
    Ok(wd > 0 && (uni || (half && any) || attr_mat))
}
