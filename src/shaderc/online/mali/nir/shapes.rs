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
//! The built-in shapes the walk recognises (mix, smoothstep, reflect,
//! cross, mod) and sums, products and matrix terms.

use super::*;

/// A front-end `ffma` is GLSL's `mod(x, y)`, of a constant `y` (gl_test
/// case 221) or of a value (gm2_fma_6's `mod(k, t)`): the front end writes
/// it `ffma(y, fneg(ffloor(fmul(x, frcp(y)))), x)`
/// (builtin_call.rs, "mod"), `srcs` `[y, fneg(..), x]`, the same `x` and
/// `y` (value and swizzle) inside as outside.
pub(in super::super) fn is_fmod(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let alu = |src: ir::Src, op: AluOp| match m.def(src.val) {
        Some(IrOp::Alu(o, s)) if *o == op => Some(*s),
        _ => None,
    };
    let Some([q, ..]) = alu(srcs[1], AluOp::Fneg).and_then(|[f, ..]| alu(f, AluOp::Ffloor)) else {
        return false;
    };
    let Some([x, r, _]) = alu(q, AluOp::Fmul) else { return false };
    let Some([y, ..]) = alu(r, AluOp::Frcp) else { return false };
    x == srcs[2] && y == srcs[0]
}

/// A front-end `ffma` is GLSL's `mix(a, b, t)`: the front end writes it
/// `ffma(t, fadd(b, fneg(a)), a)` (builtin_call.rs, "mix"), `srcs` `[t,
/// fadd(..), a]`, the same `a` (value and swizzle) inside as outside.
pub(super) fn is_mix(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let alu = |src: ir::Src, op: AluOp| match m.def(src.val) {
        Some(IrOp::Alu(o, s)) if *o == op => Some(*s),
        _ => None,
    };
    let Some([_, n, _]) = alu(srcs[1], AluOp::Fadd) else { return false };
    alu(n, AluOp::Fneg).is_some_and(|[a, ..]| a == srcs[2])
}

/// A front-end `ffma` is `smoothstep`'s `3.0 - 2.0 * t`: `ffma(-2.0, t,
/// 3.0)` of two constant splats (builtin_call.rs, "smoothstep").
pub(super) fn is_smoothstep_inner(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let splat = |s: ir::Src, c: u32| match m.def(s.val) {
        Some(IrOp::ConstF32(v)) => s.swizzle.iter().all(|&k| v[k as usize & 3] == c),
        _ => false,
    };
    splat(srcs[0], F32_MINUS_TWO) && splat(srcs[2], F32_THREE)
}

/// A front-end `ffma` is GLSL's `reflect(I, N)`: the front end writes it
/// `ffma(fmul(dot(N, I), -2.0).xxxx, N, I)` (builtin_call.rs, "reflect"),
/// `srcs` the first three, the dot product's first operand `N`. `N` and `I`
/// are no constants (gm2_fma_8's uniform and attribute; a constant's dot
/// folds, which no reference draws).
pub(super) fn is_reflect(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let Some(IrOp::Alu(AluOp::Fmul, [d, k, _])) = m.def(srcs[0].val) else { return false };
    if [srcs[1], srcs[2]].iter().any(|s| matches!(m.def(s.val), Some(IrOp::ConstF32(_)))) {
        return false;
    }
    let minus_two = matches!(m.def(k.val), Some(IrOp::ConstF32(v)) if v[k.swizzle[0] as usize & 3] == F32_MINUS_TWO);
    let dot = matches!(m.def(d.val),
        Some(IrOp::Alu(AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, [n, i, _])) if *n == srcs[1] && *i == srcs[2]);
    minus_two && dot && srcs[0].swizzle.iter().all(|&c| c == srcs[0].swizzle[0])
}

/// [`is_reflect`] of floats: the front end's one-lane dot product is the
/// product `fmul(N, I)` (builtin_call.rs `dot_of`), so its `ffma` is
/// `ffma(fmul(fmul(N, I), -2.0), N, I)`, every source one lane splat.
/// Mesa's rules make GLSL's `I - 2.0 * (dot(N, I) * N)` of floats
/// `ffma(-(N + N), I * N, I)` (deqp_fmavs_reflect_highp_float: `FADD.f32
/// r1, r0, r0`, `FMA.f32 r0, r4, r0^, 0x0.neg`, `FMA.f32 r0, r1^.neg, r0^,
/// r4^`).
pub(super) fn is_reflect1(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let Some(IrOp::Alu(AluOp::Fmul, [d, k, _])) = m.def(srcs[0].val) else { return false };
    if [srcs[1], srcs[2]].iter().any(|s| matches!(m.def(s.val), Some(IrOp::ConstF32(_)))) {
        return false;
    }
    let minus_two = matches!(m.def(k.val), Some(IrOp::ConstF32(v)) if v[k.swizzle[0] as usize & 3] == F32_MINUS_TWO);
    let dot = matches!(m.def(d.val), Some(IrOp::Alu(AluOp::Fmul, [n, i, _])) if *n == srcs[1] && *i == srcs[2]);
    let splat = |s: &ir::Src| s.swizzle.iter().all(|&c| c == s.swizzle[0]);
    minus_two && dot && srcs.iter().all(splat)
}

/// Lane `v` is the vertex walk's [`is_reflect1`] form, `ffma(-(N + N), I *
/// N, I)`.
pub(super) fn vs_is_reflect1(vs: &Nir<'_>, v: Val) -> bool {
    let Some((Alu::Ffma, [neg, p, i])) = vs_alu_of(vs, v) else { return false };
    let Some((Alu::Fneg, [n2, ..])) = vs_alu_of(vs, neg) else { return false };
    let Some((Alu::Fadd, [n, n_, _])) = vs_alu_of(vs, n2) else { return false };
    n == n_ && matches!(vs_alu_of(vs, p), Some((Alu::Fmul, [a, b, _])) if (a, b) == (i, n) || (a, b) == (n, i))
}

/// `x * y` is `smoothstep`'s last product as the front end writes it
/// (builtin_call.rs): `x` the product `t * t` and `y` `ffma(-2.0, t, 3.0)`
/// of the same `t` ([`is_smoothstep_inner`]). Some(`t`).
pub(super) fn vs_smoothstep_tail(vs: &Nir<'_>, x: Val, y: Val) -> Option<Val> {
    let (Alu::Fmul, [t, t2, _]) = vs_alu_of(vs, x)? else { return None };
    let (Alu::Ffma, [Val::Const(F32_MINUS_TWO), t3, Val::Const(F32_THREE)]) = vs_alu_of(vs, y)? else { return None };
    (t == t2 && t == t3).then_some(t)
}

/// A front-end `ffma` is GLSL's `cross(a, b)`: the front end writes it
/// `ffma(a.yzx, b.zxy, fneg(fmul(a.zxy, b.yzx)))` (builtin_call.rs,
/// "cross"), `srcs` the first three, the same `a` and `b` inside.
pub(super) fn is_cross(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let alu = |src: ir::Src, op: AluOp| match m.def(src.val) {
        Some(IrOp::Alu(o, s)) if *o == op => Some(*s),
        _ => None,
    };
    let Some([p, q, _]) = alu(srcs[2], AluOp::Fneg).and_then(|[f, ..]| alu(f, AluOp::Fmul)) else {
        return false;
    };
    let sw = |s: ir::Src, k: [u8; 3]| s.swizzle[..3] == k;
    p.val == srcs[0].val
        && q.val == srcs[1].val
        && sw(srcs[0], [1, 2, 0])
        && sw(srcs[1], [2, 0, 1])
        && sw(p, [2, 0, 1])
        && sw(q, [1, 2, 0])
}

/// GLSL's `mod(x, y)` as Mesa lowers `fmod` (`lower_fmod`,
/// nir_opt_algebraic.py:2492): `fsub(x, fmul(y, ffloor(fdiv(x, y))))`, the
/// `fsub` an `fadd` of the `fneg` (`lower_fsub`). `neg_floor` is the walked
/// `fneg(ffloor(..))` of [`is_fmod`]'s shape, its `ffloor` the one
/// kept; the late fusion makes the sum `ffma(-y, floor, x)` ([`fuse`]).
/// Measured: case 221's `mod(id, 2.0) - 0.5` is `FMA.f32 r0,
/// 0x40000000.neg, r1, r0^` over `FADD_IMM.f32 r0, r0^, #0xBF000000`
/// (vsfma_221_instmix.expect.json, with [`vs_fadd`]'s reassociation); a
/// `y` of two uniforms' `mod(k, t)` is `FRCP.f32 r0, u6.w0`, `FMA.f32 r0,
/// u5.w1, r0^, 0x0.neg`, `FROUND.f32.rtn` and `FMA.f32 r0, u6.w0.neg, r0^,
/// r1^` (gm2_fma_6's varying program).
pub(super) fn vs_fmod(vs: &mut Nir<'_>, x: Val, y: Val, neg_floor: Val) -> Result<Val, MaliError> {
    let floor = match vs_alu_of(vs, neg_floor) {
        Some((Alu::Fneg, [f, ..])) => f,
        /* `mod` of constants (kfold K4a): the GLSL front end folds `x - y *
         * floor(x / y)` unfused at fp32, which is `x + y * -floor` as
         * [`Nir::alu`] folds each step (deqp_kfold_k4_mod_vec4_vs: `mod(87.65,
         * 3.7)` is the mediump varying's `0x411A`) */
        _ if [x, y, neg_floor].iter().all(|v| matches!(v, Val::Const(_))) => {
            let p = vs.alu(Alu::Fmul, y, neg_floor, Val::Undef)?;
            return vs.alu(Alu::Fadd, x, p, Val::Undef);
        }
        _ => return Err(MaliError::FusedMultiplyAdd),
    };
    let p = vs.alu(Alu::Fmul, y, floor, Val::Undef)?;
    let n = vs.alu(Alu::Fneg, p, Val::Undef, Val::Undef)?;
    vs.alu(Alu::Fadd, x, n, Val::Undef)
}

/// A vertex `fadd` of the lanes `x` and `y` of the front end's sources
/// `srcs`: `fadd(fadd(a, b), #c)`, the inner sum used once and of no
/// constant, is `fadd(fadd(a, c), b)`, a product kept for `b`
/// (nir_opt_algebraic.py:2399-2400, "Prefer moving out a multiplication",
/// as nir_fs.rs's `lane32`). Measured: case 221's `mod(id, 2.0) - 0.5`,
/// `FADD_IMM.f32 r0, r0^, #0xBF000000` (`id - 0.5`) before the fused
/// product (vsfma_221_instmix.expect.json).
pub(super) fn vs_fadd(vs: &mut Nir<'_>, m: &Module<'_>, srcs: &[ir::Src; 3], x: Val, y: Val) -> Result<Val, MaliError> {
    /* both rules are `~fadd`: an invariant output's sum stays as written
     * (deqp_foldvs_exact_addup) */
    if vs.exact_build {
        return vs.alu(Alu::Fadd, x, y, Val::Undef);
    }
    let once = |k: usize| super::super::nir_fs::ir_uses(m, srcs[k].val) == 1;
    let inner = match (x, y) {
        (o, Val::Const(_)) if once(0) => Some((o, y)),
        (Val::Const(_), o) if once(1) => Some((o, x)),
        _ => None,
    };
    let sum = inner.and_then(|(o, c)| match vs_alu_of(vs, o) {
        Some((Alu::Fadd, [p, q, _])) if !matches!(p, Val::Const(_)) && !matches!(q, Val::Const(_)) => Some((p, q, c)),
        _ => None,
    });
    if let Some((p, q, c)) = sum {
        let (a, b) = if !vs_is_fmul(vs, q) && vs_is_fmul(vs, p) { (q, p) } else { (p, q) };
        let s = vs.alu(Alu::Fadd, a, c, Val::Undef)?;
        return vs.alu(Alu::Fadd, s, b, Val::Undef);
    }
    /* "Try to reassociate fadd to make more adds have a fmul source"
     * (nir_opt_algebraic.py:4358-4359): `fadd(fadd(a, b), c)`, the inner
     * sum of two products read once and `c` no product, is `fadd(a,
     * fadd(b, c))`, which the late fusion makes `ffma(a, ffma(b, c))`. The
     * inner sum is a two-column matrix product's lane, `ffma(c0, x,
     * fmul(c1, y))` ([`vs_two_terms`]); deqp_fmares_k6_dyn_highp_mat2_mat2's
     * `res[0][1] + res[1][1]`: `FMA.f32 r3, r5^, u5.w1, r3^` over the second
     * lane's sum, then `FMA.f32 r1, r1^, u6.w0, r3^` */
    for (k, sum, c) in [(0, x, y), (1, y, x)] {
        let Some([c0, t0, c1, t1]) = vs_two_terms(vs, sum) else { continue };
        if !once(k) || matches!(c, Val::Const(_) | Val::Undef) || vs_is_fmul(vs, c) {
            continue;
        }
        if [c0, t0, c1, t1].iter().any(|v| !matches!(v, Val::Lane(..))) {
            continue;
        }
        let inner = vs.alu(Alu::Ffma, c0, t0, c)?;
        return vs.alu(Alu::Ffma, c1, t1, inner);
    }
    vs.alu(Alu::Fadd, x, y, Val::Undef)
}

/// Each source of an IR operation of `width` lanes that NIR's rules on one
/// value cannot match while the operation is a vector: a source with a
/// constant lane that is not the same constant in every lane read
/// (nir_search.c `match_value` needs a `load_const` and compares each
/// lane, the sign of a zero too). `d * vec4(0.0, -0.0, 0.0, 0.0)` is
/// neither `fmul(a, 0.0)` nor `fmul(a, -0.0)` until the back end
/// scalarises it.
pub(super) fn split_const(w: &Walk<'_>, s: &[ir::Src; 3], width: usize) -> [bool; 2] {
    [0, 1].map(|k| {
        let first = lane(w, s[k], 0);
        let lanes = || (0..width).map(|i| lane(w, s[k], i));
        lanes().any(|v| matches!(v, Val::Const(_))) && !lanes().all(|v| v == first && matches!(v, Val::Const(_)))
    })
}

/// One lane of an IR `fmul`. A zero of a `split` source ([`split_const`])
/// folds the lane only in the back end (`bi_optimize_loop`'s
/// `nir_lower_alu_width`, then `nir_opt_algebraic`'s `fmul(a, 0.0)` and
/// `fmul(a, -0.0)`), after Mesa numbers the attribute locations: the walk
/// folds it as the back end does, and notes it ([`build`]); the numbering
/// walk keeps the other factor read, in a node nothing folds.
pub(super) fn vs_fmul(vs: &mut Nir<'_>, split: [bool; 2], a: Val, b: Val) -> Result<Val, MaliError> {
    let ab = [a, b];
    /* `fmul(nsz,nnan)`: not on an invariant output's product
     * (deqp_foldvs_exact_mulzero_s) */
    let late = (0..2).find(|&k| !vs.exact_build && split[k] && is_zero(ab[k]) && !matches!(ab[1 - k], Val::Const(_)));
    if let Some(k) = late {
        if vs.numbering_walk {
            return Ok(Val::Lane(vs.push(Kind::Alu(Alu::Mov), [ab[1 - k], Val::Undef, Val::Undef])?, 0));
        }
        vs.late_fold = true;
    }
    let r = vs.alu(Alu::Fmul, a, b, Val::Undef)?;
    /* the back end's `fmul(a, 0.0)` and `fmul(a, -0.0)` on a lane of a
     * `load_const`: +0.0 either way (nir_opt_algebraic.py:277-278), not
     * the zero's sign the whole-vector rule keeps ([`Nir::alu`]) */
    Ok(if late.is_some() && matches!(r, Val::Const(_)) { Val::Const(F32_ZERO) } else { r })
}

/// "Propagate constants up multiplication chains" (nir_opt_algebraic.py:2393):
/// `fmul(fmul(a, b), #c)`, the inner product read once and of no constant,
/// is `fmul(fmul(a, c), b)`, the commutative operands tried in nir_search's
/// order (the outer `fmul` as written first, then the inner). Measured:
/// gm2_vsarith_4's `0.1 * (g * g)` (glmark2 function's `fract(3d) *
/// fract(3d)`, one `fract` after CSE) is `FMA.f32 r5, r4, 0x3DCCCCCD,
/// 0x0.neg` then `FMA.f32 r4, r5^, r4^, 0x0.neg`. None: not that shape.
pub(super) fn vs_fmul_const_up(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    srcs: &[ir::Src; 3],
    x: Val,
    y: Val,
) -> Result<Option<Val>, MaliError> {
    for (k, inner, c) in [(0, x, y), (1, y, x)] {
        let Val::Const(_) = c else { continue };
        let Val::Lane(id, 0) = inner else { continue };
        let Some((Alu::Fmul, [a, b, _])) = vs_alu_of(vs, inner) else { continue };
        if matches!(a, Val::Const(_)) || matches!(b, Val::Const(_)) {
            continue;
        }
        if vs.uses(id).count() != 0 || !(ir_once(m, srcs[k].val) || ir_last_load(m, srcs[k])) {
            continue;
        }
        /* `~fmul`: not in an invariant output's tree, the product kept as
         * written (deqp_foldvs_exact_mulup). A mediump one is Mesa's fp16
         * product, which this fp32 arm does not make: refused by name, as
         * the rewrite's own exact product was (deqp_vscprod_inv_cse2_mediump) */
        if vs.exact_build {
            if vs_class_of(vs, m, srcs[k].val)? == Prec::Medium {
                return Err(MaliError::ArithConstant);
            }
            return Ok(None);
        }
        let ac = vs.alu(Alu::Fmul, a, c, Val::Undef)?;
        return vs.alu(Alu::Fmul, ac, b, Val::Undef).map(Some);
    }
    Ok(None)
}

/// `is_fmul` (nir_search_helpers.h:402-416): a product, or the `fneg` of
/// one.
pub(super) fn vs_is_fmul(vs: &Nir<'_>, v: Val) -> bool {
    match vs_alu_of(vs, v) {
        Some((Alu::Fmul, _)) => true,
        Some((Alu::Fneg, [inner, ..])) => vs_is_fmul(vs, inner),
        _ => false,
    }
}

/// A front-end `ffma` is a matrix product's term (`mat_times_column` under
/// `gpu-mali`): the column a uniform load of a mat4, the scale a splat lane.
pub(in super::super) fn is_mat_term(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let (col, comps) = match m.def(srcs[0].val) {
        Some(IrOp::LoadUniform { dword_off, comps }) => (*dword_off, u16::from(*comps)),
        _ => return false,
    };
    /* a mat2's or mat3's column too (vsmat3_highp's `u_in1 * vec3`: the
     * `FMA.f32` chain of each lane, the column's words in the FAU) */
    let is_mat = uniform_of(m, col)
        .is_ok_and(|(u, _)| matrix_cols(u.gl_type).is_some_and(|(_, rows, _)| rows == comps) && u.array_len <= 1);
    let splat = srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = matches!(m.def(srcs[2].val), Some(IrOp::Alu(AluOp::Fmul | AluOp::Ffma, _)));
    is_mat && splat && acc
}

/// The IR value `id` is a term of a matrix product the front end made
/// (`mat_times_column`): an `ffma` [`is_mat_term`] or
/// [`is_const_mat_term`], or the head `fmul` such a term adds to. The IR
/// spells the head as any product (`[col, scale, scale]`); its reader, the
/// next term, tells it apart from a source's own product.
pub(super) fn is_mat_product_term(m: &Module<'_>, id: ValueId) -> bool {
    let term = |s: &[ir::Src; 3]| is_mat_term(m, s) || is_const_mat_term(m, s);
    match m.def(id) {
        Some(IrOp::Alu(AluOp::Ffma, s)) => term(s),
        Some(IrOp::Alu(AluOp::Fmul, _)) => {
            m.instrs.iter().any(|op| matches!(op, IrOp::Alu(AluOp::Ffma, s) if s[2].val == id && term(s)))
        }
        _ => false,
    }
}

/// A front-end `ffma` is a term of a `const` matrix's product with a
/// vector (K6a of docs/notes/mali-fmares-lowering.md): the column a load of
/// a local (the walk holds its constant lanes), the scale a splat lane of an
/// attribute's load, the addend the product's earlier terms. A scale that
/// is a local's lane (a `const` matrix times a matrix built of attribute
/// lanes, mali_draw_oom's `matrix_mixed_const_attribute_vertex`) has no
/// reference and stays refused.
pub(super) fn is_const_mat_term(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let col = matches!(m.def(srcs[0].val), Some(IrOp::LoadLocal { .. }))
        && matches!(m.def(srcs[1].val), Some(IrOp::LoadInput { .. }));
    let splat = srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = matches!(m.def(srcs[2].val), Some(IrOp::Alu(AluOp::Fmul | AluOp::Ffma, _)));
    col && splat && acc
}

/// A front-end `fmul` / `ffma` is a term of a mediump or lowp `const`
/// matrix's product with an attribute vector (K6a at 16 bits, section 5a
/// of docs/notes/mali-fmares-lowering.md): an `ffma` [`is_const_mat_term`],
/// or the head `fmul` of the column and the splat lane such a term adds
/// to. Mesa computes it on the attribute narrowed whole, each column's
/// pair an fp16 FAU word (deqp_fmares_k6_const_mediump_mat2_vec2:
/// `V2F32_TO_V2F16 r0, r0^, r1^`, `FMA.v2f16 r1, u5.w1, r0.h11, 0x0.neg`
/// of column 1, `FMA.v2f16 r0, u6.w0, r0^.h00, r1^` of column 0).
pub(super) fn is_const_vec_mat_term(m: &Module<'_>, a: AluOp, srcs: &[ir::Src; 3]) -> bool {
    match a {
        AluOp::Ffma => is_const_mat_term(m, srcs),
        /* the head: its reader is a term ([`is_mat_product_term`]) */
        AluOp::Fmul => m.instrs.iter().enumerate().any(|(i, op)| {
            matches!(op, IrOp::Alu(AluOp::Fmul, s) if s == srcs)
                && m.instrs.iter().any(|t| {
                    matches!(t, IrOp::Alu(AluOp::Ffma, ts)
                    if ts[2].val == ValueId(i as u32) && is_const_mat_term(m, ts))
                })
        }),
        _ => false,
    }
}

/// A front-end `ffma` is a term of an attribute matrix's product with a
/// uniform matrix (K6c of docs/notes/mali-fmares-lowering.md): the column
/// an attribute load (or a local's, `res = a_mat; res *= u`), the scale a
/// splat lane of a uniform, the addend the product's earlier terms. With an
/// attribute's lane for the scale (K6b) the term stays refused: its
/// references were drawn with the vector on a location of the matrix.
pub(super) fn is_attr_mat_term(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let col = matches!(m.def(srcs[0].val), Some(IrOp::LoadInput { .. } | IrOp::LoadLocal { .. }))
        && matches!(m.def(srcs[1].val), Some(IrOp::LoadUniform { .. }));
    let splat = srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = matches!(m.def(srcs[2].val), Some(IrOp::Alu(AluOp::Fmul | AluOp::Ffma, _)));
    col && splat && acc
}

/// A front-end `fmul` / `ffma` is a term of an attribute matrix's product
/// with an attribute vector (`a_mat3 * a_coords`): the column a load of a
/// matrix attribute's location, the scale a splat lane of another
/// attribute's load, an `ffma`'s addend the product's earlier terms. Of
/// mediump operands Mesa computes it at 16 bits, each attribute narrowed
/// whole where the product reads it (deqp_fmavs_mat_dyn_lowp_mat3_vec3:
/// `V2F32_TO_V2F16` and `FADD.f32 r.h0` per column, the front end's `fmul`
/// of column 1, then `FMA.v2f16 r0, r0^, r6.h00, r2^` of column 0 and of
/// column 2, x and y paired, z alone), [`vs_uniform16`]'s form.
pub(super) fn is_attr_vec_mat_term(m: &Module<'_>, a: AluOp, srcs: &[ir::Src; 3]) -> bool {
    let column = matches!(m.def(srcs[0].val), Some(IrOp::LoadInput { slot: IoSlot::Attrib(l), .. })
        if m.inputs.iter().any(|d| d.kind == IoKind::Attribute
            && matrix_cols(d.gl_type).is_some_and(|(cols, ..)| (u16::from(d.location)..u16::from(d.location) + cols).contains(&u16::from(*l)))));
    let scale = matches!(m.def(srcs[1].val), Some(IrOp::LoadInput { slot: IoSlot::Attrib(_), .. }))
        && srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = match a {
        AluOp::Fmul => true,
        AluOp::Ffma => matches!(m.def(srcs[2].val), Some(IrOp::Alu(AluOp::Fmul | AluOp::Ffma, _))),
        _ => false,
    };
    column && scale && acc
}

/// The attributes of an [`is_attr_vec_mat_term`] product read at 16 bits as
/// Mesa's NIR holds them: the matrix's columns loaded and narrowed whole in
/// location order, then the vector, before the first term's product
/// (deqp_fmavs_mat_dyn_lowp_mat3_vec3: `LD_ATTR_IMM.v3` of index 1, 2, 3, 4,
/// each followed by its `V2F32_TO_V2F16` and `FADD.f32 r.h0`, then the
/// `FMA.v2f16`s). The loads and narrowings are CSE'd ([`Nir::load`],
/// [`vs_narrow_input`]), so a later term finds them.
pub(super) fn vs_mat16_inputs(vs: &mut Nir<'_>, m: &Module<'_>, srcs: &[ir::Src; 3]) -> Result<(), MaliError> {
    let (
        Some(IrOp::LoadInput { slot: IoSlot::Attrib(l), comps }),
        Some(IrOp::LoadInput { slot: IoSlot::Attrib(vl), comps: vc }),
    ) = (m.def(srcs[0].val), m.def(srcs[1].val))
    else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let (l, comps, vl, vc) = (*l, *comps, *vl, *vc);
    let Some((first, cols)) = m.inputs.iter().find_map(|d| {
        let (cols, ..) = matrix_cols(d.gl_type)?;
        (d.kind == IoKind::Attribute && (u16::from(d.location)..u16::from(d.location) + cols).contains(&u16::from(l)))
            .then_some((d.location, cols as u8))
    }) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    for k in 0..cols {
        let n = vs.load(Kind::Input { loc: first + k, comps })?;
        vs_narrow_input(vs, n, 0)?;
    }
    let n = vs.load(Kind::Input { loc: vl, comps: vc })?;
    vs_narrow_input(vs, n, 0)?;
    Ok(())
}

/// A matrix product's sum before its last term is one term over a
/// product, `ffma(c0, x, fmul(c1, y))` (`M * vec4(p.xy, 0.0, 1.0)`, the
/// `z` term gone), each read once (`is_used_once`: the sum has no user
/// yet, the product only the sum). Mesa moves the column 3 of a `w` of
/// 1.0 into it (S2 of docs/notes/mali-vs-constant-products.md:
/// `fadd(fadd(fmul, fmul), c3)` is `fadd(fmul(c1, y), fadd(fmul(c0, x),
/// c3))`, nir_opt_algebraic.py:4358-4360, then `ffma(c0, x, c3)` for every
/// lane before `ffma(c1, y, ..)`, gm2_arithconst_1.expect.json). Some:
/// the two terms `[c0, x, c1, y]`.
pub(super) fn vs_two_terms(vs: &Nir<'_>, acc: Val) -> Option<[Val; 4]> {
    let users = |v: Val| match v {
        Val::Lane(n, 0) => vs.uses(n).count(),
        _ => usize::MAX,
    };
    let (Alu::Ffma, [c0, x, f]) = vs_alu_of(vs, acc)? else { return None };
    let (Alu::Fmul, [c1, y, _]) = vs_alu_of(vs, f)? else { return None };
    (users(acc) == 0 && users(f) == 1).then_some([c0, x, c1, y])
}

/// How a matrix product's term (`ffma(col, scale, acc)`, [`is_mat_term`])
/// whose earlier terms folded away is built in Mesa's order.
/// lower_mat_op_to_vec sums `c0 * x + c1 * y + c2 * z + c3 * w` from column
/// 0, `nir_opt_algebraic` folds an (inexact) zero term (`fmul(a, 0.0)`, then
/// `fadd(a, 0.0)`, nir_opt_algebraic.py:277 and :236) before the late fusion
/// makes the first of two bare products the `ffma` and the second its
/// addend. The front end
/// built the terms already fused, the head `fmul` column 1's
/// ([`ir::MatOrder::MesaGlsl`]); when that head or column 0's term is zero,
/// the sum's first two products are others: `u_mat * vec4(p.x, 0.0, p.zw)`
/// is `ffma(c3, w, ffma(c0, x, fmul(c2, z)))` (foldvs_invzero, Mesa's
/// `FMA.f32 r1, u5.w0, r2, 0x0.neg` first), not the front end's `ffma(c2,
/// z, ffma(c0, x, 0.0))`. The terms are inexact even in an invariant tree
/// ([`is_mat_product_term`]), so the fold needs no `exact_build` guard.
pub(super) enum MatRefold {
    /// Every earlier term folded to zero: the term is the bare product.
    Bare,
    /// One earlier term is left, the bare product `[col, scale]`, which no
    /// other node reads: it is the `ffma` and this term's product its addend.
    Swap([Val; 2]),
}

/// The [`MatRefold`] of term `[col, scale, acc]` of matrix column `column`;
/// None where the front end's term is Mesa's (a zero scale folds the term
/// to `acc`, [`Nir::alu`]'s `ffma(0.0, a, b)`).
pub(super) fn vs_mat_refold(vs: &Nir<'_>, column: Option<u16>, t: [Val; 3]) -> Option<MatRefold> {
    let [col, scale, acc] = t;
    if col == Val::Undef || matches!(col, Val::Const(_)) || is_zero(scale) {
        return None;
    }
    if is_zero(acc) {
        return Some(MatRefold::Bare);
    }
    /* column 0's term fuses the head itself; past it, an addend that is a
     * bare product is the one term left of the earlier ones */
    if column? < 2 {
        return None;
    }
    let (Alu::Fmul, [p, q, _]) = vs_alu_of(vs, acc)? else { return None };
    let Val::Lane(n, 0) = acc else { return None };
    (vs.uses(n).count() == 0).then_some(MatRefold::Swap([p, q]))
}

/// A dot product of `n` lanes of two constants, as Mesa's GLSL front end
/// folds the built-in call on constant expressions (ast_function.cpp:657-664,
/// `dot_f`, ir_constant_expression.cpp:45-54): `result += a[c] * b[c]` from
/// lane 0, each product and sum rounded on its own. NIR's `fdot3` folds the
/// same sum in the same order (nir_constant_expressions). `normalize` of a
/// constant (`normalize(LightDir.xyz)` of glmark2's `const vec4`,
/// gm2_arithconst_3/4) is this dot, then [`Nir::alu`]'s `frsq` and products
/// on constants. None: a lane is not a constant; a lane or the result that
/// is not a zero or a normal float is refused as the other folds are.
pub(super) fn const_dot(
    n: usize,
    a: impl Fn(usize) -> Val,
    b: impl Fn(usize) -> Val,
) -> Result<Option<Val>, MaliError> {
    let mut sum = 0.0f32;
    for c in 0..n {
        let (Val::Const(x), Val::Const(y)) = (a(c), b(c)) else { return Ok(None) };
        if !plain(x) || !plain(y) {
            return Err(MaliError::ConstantFold);
        }
        sum += f32::from_bits(x) * f32::from_bits(y);
    }
    if !plain(sum.to_bits()) {
        return Err(MaliError::ConstantFold);
    }
    Ok(Some(Val::Const(sum.to_bits())))
}

/// IR value `v` is read once in the stage: by one instruction, or, a load
/// of a local, the only load of it (copy propagation hands Mesa's
/// `is_used_once` the value the local holds).
pub(super) fn ir_once(m: &Module<'_>, v: ir::ValueId) -> bool {
    match m.def(v) {
        Some(IrOp::LoadLocal { local, .. }) => {
            let local = *local;
            super::super::nir_fs::ir_uses(m, v) == 1
                && m.instrs.iter().filter(|op| matches!(op, IrOp::LoadLocal { local: l, .. } if *l == local)).count()
                    == 1
        }
        _ => super::super::nir_fs::ir_uses(m, v) == 1,
    }
}

/// IR source `s` is a top-level load of a local read once, and no later
/// node reads the value it loads: the next top-level node that touches the
/// local is a store over every lane `s` reads (or there is none), with no
/// `if` or loop between (copy propagation hands Mesa's `is_used_once` the
/// value stored, which an earlier load of the local does not read:
/// gm2_vsarith_4's `d = process(d)` then `0.1 * d`). The walk's own count
/// of the value's earlier users is the caller's.
pub(super) fn ir_last_load(m: &Module<'_>, s: ir::Src) -> bool {
    let Some(IrOp::LoadLocal { local, index: None, comps }) = m.def(s.val) else { return false };
    if super::super::nir_fs::ir_uses(m, s.val) != 1 {
        return false;
    }
    let read = s.swizzle[..usize::from((*comps).clamp(1, 4))].iter().fold(0u8, |a, &c| a | 1 << (c & 3));
    let top = m.nodes_of(m.body);
    let Some(at) = top.iter().position(|n| matches!(n, IrNode::Instr(id) if id.0 == s.val.0)) else { return false };
    for n in &top[at + 1..] {
        match *n {
            IrNode::Instr(id) => match m.instr(id) {
                Some(IrOp::LoadLocal { local: l, .. }) if l == local => return false,
                Some(IrOp::StoreLocal { local: l, index, write_mask, .. }) if l == local => {
                    return index.is_none() && write_mask & read == read
                }
                _ => {}
            },
            IrNode::Return => return true,
            _ => return false,
        }
    }
    true
}

/// A dot product of a vector `v * r` (`r` one value for every lane, as
/// `normalize`'s reciprocal square root) and a constant vector `L`
/// (gm2_arithconst_3/4: `dot(normalize(..), normalize(LightDir.xyz))` of
/// a `const` light): Mesa scalarises the dot into `fadd(fadd(fmul(N.z,
/// L.z), fmul(N.y, L.y)), fmul(N.x, L.x))` (nir_lower_alu_width.c
/// `lower_reduction`, the reverse order of an imprecise dot; the zero lanes
/// of `L` gone first, nir_opt_algebraic.py:559-581), turns each
/// `fmul(fmul(v, r), #L)` of a product read once into `fmul(fmul(v, L), r)`
/// (:2394) and takes `r` out of the sums (:246, `fmul(r, fadd(..))`), which
/// the late fusion makes `FMA v.z, L.z, -0.0`, `FMA v.y, L.y, ..`, `FMA
/// v.x, L.x, ..` and one product by `r` (gm2_arithconst_3.expect.json's
/// varying program). None: not that shape.
pub(super) fn vs_dot_factored(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    n: usize,
) -> Result<Option<Val>, MaliError> {
    for k in 0..2 {
        let (pv, cv) = (|i| lane(w, s[k], i), |i| lane(w, s[1 - k], i));
        let mut lanes = [0usize; 4];
        let mut nl = 0;
        for i in 0..n {
            match cv(i) {
                Val::Const(c) if !plain(c) => return Ok(None),
                Val::Const(c) if c & !F32_NEG_ZERO == 0 => {}
                Val::Const(_) => {
                    lanes[nl] = i;
                    nl += 1;
                }
                _ => return Ok(None),
            }
        }
        if nl == 0 || !ir_once(m, s[k].val) {
            continue;
        }
        let mut terms = [(Val::Undef, Val::Undef); 4];
        let mut r = Val::Undef;
        for (t, &i) in terms.iter_mut().zip(&lanes[..nl]) {
            let p = pv(i);
            let Val::Lane(id, 0) = p else { return Ok(None) };
            let Some((Alu::Fmul, [x, y, _])) = vs_alu_of(vs, p) else { return Ok(None) };
            if vs.uses(id).count() != 0 || matches!(x, Val::Const(_)) || matches!(y, Val::Const(_)) {
                return Ok(None);
            }
            if r != Val::Undef && r != y {
                return Ok(None);
            }
            r = y;
            *t = (x, cv(i));
        }
        let (x, c) = terms[nl - 1];
        let mut acc = vs.alu(Alu::Fmul, x, c, Val::Undef)?;
        if nl == 1 {
            return vs.alu(Alu::Fmul, acc, r, Val::Undef).map(Some);
        }
        for &(x, c) in terms[..nl - 1].iter().rev() {
            acc = vs.alu(Alu::Ffma, x, c, acc)?;
        }
        return vs.alu(Alu::Fmul, r, acc, Val::Undef).map(Some);
    }
    Ok(None)
}

/// The column of the mat4 a matrix product's term ([`is_mat_term`]) reads,
/// 0 to 3.
pub(super) fn mat_column(m: &Module<'_>, srcs: &[ir::Src; 3]) -> Option<u16> {
    match m.def(srcs[0].val) {
        Some(IrOp::LoadUniform { dword_off, .. }) => uniform_of(m, *dword_off)
            .ok()
            .and_then(|(u, _)| Some((*dword_off - u.dword_off) / matrix_cols(u.gl_type)?.2)),
        _ => None,
    }
}

/// The ALU node a vertex value is, with its sources.
pub(super) fn vs_alu_of(vs: &Nir<'_>, v: Val) -> Option<(Alu, [Val; 3])> {
    match v {
        Val::Lane(n, 0) => match vs.nodes.get(n as usize) {
            Some(NirNode { kind: Kind::Alu(op), src, width: 1, .. }) => Some((*op, *src)),
            _ => None,
        },
        _ => None,
    }
}

/// `gl_type` is a `bool` or `bvecN` uniform's: a 32-bit word of 0 / ~0 in
/// Mesa's block (`UniformBooleanTrue`), with no precision.
pub(in super::super) fn bool_type(gl_type: u32) -> bool {
    matches!(gl_type, GL_BOOL | GL_BOOL_VEC2 | GL_BOOL_VEC3 | GL_BOOL_VEC4)
}

/// The value is a lane of a uniform load as loaded (a FAU word): a `bool`
/// uniform's 0 / ~0 (`UniformBooleanTrue`, st_extensions.c:1356), which
/// `i2b` leaves as it is.
///
/// Only a `bool` / `bvecN` uniform's word ([`bool_type`]): an int uniform's
/// word is a number, whose `i2b` is `ine(w, 0)` and which `ieq(w, true)`
/// must not take for a boolean (nir_fs.rs `bool_dword`'s rule).
pub(super) fn vs_is_uniform_word(vs: &Nir<'_>, m: &Module<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    match vs.nodes.get(n as usize) {
        Some(NirNode { kind: Kind::Uniform { dword, .. }, .. }) => {
            uniform_of(m, *dword).is_ok_and(|(u, _)| bool_type(u.gl_type as u32))
        }
        _ => false,
    }
}

/// The value is a boolean: a compare's mask, a logic operation or `inot`
/// of booleans, `i2b`'s word of a bool uniform (what [`vs_is_uniform_word`]
/// leaves as it is), or a constant 0 / ~0.
pub(super) fn vs_is_bool(vs: &Nir<'_>, m: &Module<'_>, v: Val) -> bool {
    if vs_is_mask16(vs, v) {
        return true;
    }
    match vs_alu_of(vs, v) {
        Some((Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::Inot, _)) => true,
        Some((Alu::Iand | Alu::Ior | Alu::Ixor, [a, b, _])) => vs_is_bool(vs, m, a) && vs_is_bool(vs, m, b),
        Some((Alu::Bcsel, [_, a, b])) => vs_is_bool(vs, m, a) && vs_is_bool(vs, m, b),
        _ => matches!(v, Val::Const(0 | u32::MAX)) || vs_is_uniform_word(vs, m, v),
    }
}
