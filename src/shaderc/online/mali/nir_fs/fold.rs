// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Constant folding at fp16 and fp32 as Mesa's front end and NIR fold.

use super::*;

pub(super) const F32_ONE: u32 = 0x3f80_0000;
pub(super) const F32_MINUS_ONE: u32 = 0xbf80_0000;
pub(super) const F32_NEG_ZERO: u32 = 0x8000_0000;
pub(super) const F32_TWO: u32 = 0x4000_0000;
pub(super) const F32_MINUS_TWO: u32 = 0xc000_0000;
/// 2.0 in both halves of an fp16 pair.
pub(super) const F16X2_TWO: u32 = 0x4000_4000;

/// The IR operations of a highp varying's island ([`Fs::hp32`]) whose
/// fp32 words a reference draws in a mediump shader: `+`, `-`, `*`, `/`
/// (deqp_fclane_op_pair_*, deqp_arith_op_binary_div_assign_fs_highp), `abs`
/// and a negation (deqp_constop_op_abs_highp_float_fs, deqp_mixcol_hp_scale),
/// `min`, `max` and `clamp`, `floor` and `ceil` (deqp_arith_op_common_*
/// _fs_highp), a dot product and `inversesqrt` (deqp_mixprec3_hp_dot,
/// _hp_vec3_fn). The front end's `ffma` (`mod`, `smoothstep`, `reflect`,
/// `mix`), `sqrt`, `sign`, `exp2` alone and the other transcendentals are
/// other families':
/// Mesa's words differ from the highp path's there
/// (deqp_arith_op_common_mod_fs_highp's `FMA.f32 r0, r1^.neg, r2^, r0^`,
/// deqp_irindex_sqrt_op_value's three `FRSQ.f32` before the three
/// `FRCP.f32`), so they stay out of the island and are refused; but
/// `mod`'s `ffma` is taken where the walk meets it, with Mesa's negation
/// on the first factor (deqp_mixprec5_mod_vec2_float, nir.rs `is_fmod`).
/// `sin`, `cos`, `log2` and `pow` (`exp2` of `log2(a) * b`, both highp
/// lanes) are the island's fp32 kernels, narrowed where a mediump variable
/// takes them (deqp_highpfs_hp_sin_vec3, _hp_tan_vec3, _hp_log_vec3,
/// _hp_pow_vec3; deqp_arith_op_*_fs_highp and deqp_mixres_hp_* of the same).
pub(super) const fn hp32_op(a: AluOp) -> bool {
    matches!(
        a,
        AluOp::Fadd
            | AluOp::Fmul
            | AluOp::Fmin
            | AluOp::Fmax
            | AluOp::Fneg
            | AluOp::Fabs
            | AluOp::Frcp
            | AluOp::Frsq
            | AluOp::Fsqrt
            | AluOp::Ffract
            | AluOp::Ffloor
            | AluOp::Fceil
            | AluOp::Fdot2
            | AluOp::Fdot3
            | AluOp::Fdot4
            | AluOp::Fsin
            | AluOp::Fcos
            | AluOp::Flog2
            | AluOp::Fexp2
    )
}

/// The front end's `mix(a, b, t)`, `ffma(t, b + -a, a)` (builtin_call.rs),
/// the one `ffma` of the highp varying's island ([`Fs::hp32`]) besides a
/// float `reflect`'s ([`float_reflect`]): Mesa's `flrp` lowering gives the
/// same `ffma` at fp32 (deqp_mixprec6_mix_float: `FMA.f32 r0, r2^, r1^,
/// r0^` of `in2 * (in1 - in0) + in0`, the difference moved into the
/// vertex shader). One lane only: a vector `mix` reads two lanes of each
/// varying, which Mesa's link packs into fewer slots than ours
/// (deqp_mixprec6_mix_vec2, deqp_varyres_st_mix_vec2/_vec3: the vertex
/// shader's stores differ). `mod` has its own rule (`is_fmod`);
/// `smoothstep` and a vector `reflect` stay out: their words differ
/// (deqp_arith_op_common_smoothstep_fs_highp, _geometric_reflect_fs_highp).
pub(super) fn mix_ffma(m: &Module<'_>, a: AluOp, s: &[ir::Src; 3]) -> bool {
    let Some(ir::Op::Alu(AluOp::Fadd, [_, na, _])) =
        m.def(s[1].val).filter(|_| a == AluOp::Ffma && width_of(m, s[1].val) == 1)
    else {
        return false;
    };
    let Some(ir::Op::Alu(AluOp::Fneg, [x, ..])) = m.def(na.val) else { return false };
    let w = width_of(m, s[2].val).min(4);
    x.val == s[2].val
        && (0..w).all(|i| x.swizzle[na.swizzle[s[1].swizzle[i] as usize & 3] as usize & 3] == s[2].swizzle[i])
}

/// Every -0.0 the walk holds is a folded constant expression's (`float(
/// false) * -1.5`, folded by the front end or by the walk): the module
/// has no GLSL `-0.0`, the `fneg` of a 0.0 constant, which Mesa keeps a
/// negation ([`neg_literal`]).
pub(super) fn folded_neg_zero(m: &Module<'_>) -> bool {
    let zero =
        |v: ir::ValueId| matches!(m.def(v), Some(ir::Op::ConstF32(c)) if c.iter().any(|&b| b & !F32_NEG_ZERO == 0));
    !m.instrs.iter().any(|op| matches!(op, ir::Op::Alu(AluOp::Fneg, s) if zero(s[0].val)))
}

/// 4.0, the factor of `fmul(a, 2.0) + fmul(a, 2.0)` ([`Fs::scalar_sums`]).
const F32_FOUR: u32 = 0x4080_0000;

/// The fp32 sums `a` of a shader with a matrix local (a local a column,
/// one name: the measured shapes are a constant matrix plus or minus a
/// scalar, `matrix.{add,sub}.const_highp_mat{3,4}_float_fragment`), as
/// Mesa's rules leave them once `nir_lower_alu_width` made them scalar
/// ([`Fs::scalar_sums`]). Any other shader keeps the words it had.
pub(super) fn matrix_sums(m: &Module<'_>, a: AluOp) -> bool {
    a == AluOp::Fadd
        && m.locals
            .iter()
            .enumerate()
            .any(|(l, d)| !d.name.is_empty() && m.locals.iter().enumerate().any(|(k, e)| k != l && e.name == d.name))
}

impl Fs<'_> {
    /// The lanes `out` of an fp32 sum of [`matrix_sums`], rebuilt as
    /// Mesa's scalar rules leave them. The vector rule kept a sum with
    /// 0.0 where the constant vector is not all zero (`in0 + v_coords` of
    /// a constant matrix with a 0.0 element, [`Nir::nonuniform_const`]);
    /// the lane alone is the other operand (`~fadd(a, 0.0)`). Then
    /// `fadd(a, fadd(a, b))` is `fadd(b, fmul(a, 2.0))`
    /// (nir_opt_algebraic.py:275), which the late fusion makes `ffma(a,
    /// 2.0, b)`: deqp_arith_matrix_storeout_fs_highp's
    /// `FMA.f32 r2, r0, 0x40000000, 0x3F800000`, the sub's `r0.neg`
    /// (deqp_cfold3_mat_sub_const_mat3). Where `b` is itself `a + a`, the
    /// distributive law (:246) makes `fmul(a, 4.0)`
    /// (deqp_fclane_mat4_swz_sum's `FMA.f32 r1, r1^, 0x44000000.h1,
    /// 0x0.neg` of four equal lanes). A sum `a + a` (the graph keeps it a
    /// sum; NIR's :274 makes it `fmul(a, 2.0)` before the outer sum is
    /// visited) is not matched as the inner sum. The use count of the inner sum (`is_used_once`) is not
    /// checked: the measured shapes read each such sum once after CSE.
    pub(super) fn scalar_sums(&mut self, out: &mut [Val; 4], at: usize) -> Result<(), MaliError> {
        let u = Val::Undef;
        let zero = |f: &Self, v: Val| f.is_const(v, &[0, F32_NEG_ZERO]);
        for o in out.iter_mut() {
            let Some((Alu::Fadd, [x, y, _])) = self.alu_of(*o) else { continue };
            if zero(self, x) && !zero(self, y) {
                *o = y;
                continue;
            }
            if zero(self, y) && !zero(self, x) {
                *o = x;
                continue;
            }
            /* the `b` of `x + s` when `s` is `x + b` or `b + x`, `b` not `x` */
            let other = |f: &Self, x: Val, s: Val| match f.alu_of(s) {
                Some((Alu::Fadd, [p, q, _])) if p != q && p == x => Some(q),
                Some((Alu::Fadd, [p, q, _])) if p != q && q == x => Some(p),
                _ => None,
            };
            let Some((a, b)) = other(self, x, y).map(|b| (x, b)).or_else(|| other(self, y, x).map(|b| (y, b))) else {
                continue;
            };
            let two = Val::Const(F32_TWO);
            let twice = |f: &Self| match f.alu_of(b) {
                Some((Alu::Fadd, [p, q, _])) => p == a && q == a,
                Some((Alu::Fmul, [p, q, _])) => (p, q) == (a, two) || (p, q) == (two, a),
                _ => false,
            };
            match *o {
                /* `fmul(a, 4.0)` in the sum's own place (nir_search
                 * replaces the instruction where it stands): before the
                 * other lanes' sums, which were built after it */
                Val::Lane(n, 0) if twice(self) => {
                    let nd = &mut self.nir.nodes[n as usize];
                    nd.kind = Kind::Alu(Alu::Fmul);
                    nd.src = [a, Val::Const(F32_FOUR), u];
                }
                _ => {
                    let t = self.op32(Alu::Fmul, [a, two, u], at)?;
                    *o = self.op32(Alu::Fadd, [b, t, u], at)?;
                }
            }
        }
        Ok(())
    }
}

/// `op` is float arithmetic whose fp32 result lower_precision narrows where
/// a mediump variable takes it ([`Fs::fc32_float`], [`Fs::hp32_float`]):
/// not a compare's mask, a select or a conversion.
pub(super) const fn float32_op(op: Alu) -> bool {
    matches!(
        op,
        Alu::Fadd
            | Alu::Fmul
            | Alu::Ffma
            | Alu::Ffloor
            | Alu::Fceil
            | Alu::Ftrunc
            | Alu::Fneg
            | Alu::Fabs
            | Alu::Frcp
            | Alu::Frsq
            | Alu::Fmin
            | Alu::Fmax
            | Alu::Fclamp(_)
            | Alu::Fsin
            | Alu::Fcos
            | Alu::Flog2
            | Alu::Fpow
    )
}

/// `nir_opt_constant_folding` of a 16-bit `fmul` or `fadd` of two constants
/// (fp32 bits): each operand rounded to fp16 first (lower_precision's
/// constants, `_mesa_float_to_half`), the operation in `float` on the
/// halves (exact for a product or sum of two halves) and the result
/// rounded to nearest even (nir_constant_expressions.py:551-556), returned
/// as the fp32 bits of the half. A subnormal, an overflow or a zero from a
/// non-zero result has no reference: refused.
pub(super) fn fold_const16(a: AluOp, p: u32, q: u32) -> Result<u32, MaliError> {
    let h = |b: u32| f16_rtne(b).map(|h| f32::from_bits(super::super::select::f16_bits(h)));
    let (Some(p), Some(q)) = (h(p), h(q)) else { return Err(MaliError::ConstantFold) };
    let r = if a == AluOp::Fadd { p + q } else { p * q }.to_bits();
    let r = f16_rtne(r).ok_or(MaliError::ConstantFold)?;
    Ok(super::super::select::f16_bits(r))
}

/// [`fold_const16`] of the lanes of one 16-bit ALU instruction of Mesa's
/// NIR: a lane alone, or the pair that `nir_lower_alu_width` leaves
/// (`bi_vectorize_filter`), `p[i]` and `q[i]` lane `i`'s operands (fp32
/// bits, at most four lanes). `nir_opt_algebraic` runs before
/// `nir_opt_constant_folding` in the optimisation loop, and its
/// `fmul(nsz,nnan) a, 0.0 -> 0.0` and `a, -0.0 -> 0.0`
/// (nir_opt_algebraic.py:277-278) match an operand that is +0.0 in every
/// lane of the instruction, or -0.0 in every lane (a rule's constant
/// matches a source whose every lane equals it, the sign of a zero
/// checked, nir_search.c; [`zero_lanes`]): the product is then +0.0 in
/// every lane. A zero product of a pair whose zero operand is not one zero
/// in both lanes (`(0.0, -0.0)`, fold-audit-fs item 2) is the fold's IEEE
/// product, the sign kept (`0.0 * -1.0` is -0.0). So a lane alone that multiplies by a zero
/// is +0.0 (deqp_kfold_c_cmp29_fs's lane z, `0.0 * e` with the constant
/// global `e = -1.0`; deqp_mixcol_f2i_dead's `n * float(m)`, `0.0 * -2.0`:
/// Mesa's FAU half 0x0000 where the IEEE product is 0x8000). A product of
/// two constant expressions of the GLSL source never reaches NIR: the front
/// end folds it at fp32 in IEEE arithmetic (`constant_expression_value`),
/// the sign of a zero product kept (`front_end`, [`front_end_constant`];
/// deqp_cfdead_vs_unread_nested's `vec4(1, -0.5, 1, 0.5).argb * vec4(1, 0,
/// false, 0)`, lane z the FAU half 0x8000).
pub(super) fn fold_group16(
    a: AluOp,
    p: &[u32],
    q: &[u32],
    front_end: bool,
    link_src: [bool; 2],
) -> Result<[u32; 4], MaliError> {
    let mut r = [0; 4];
    /* `fmul(a, -1.0)` is an `fneg` before the link (nir_opt_algebraic,
     * all lanes -1.0), so a link constant `a` is negated, its zero too:
     * -0.0, not the zero product's +0.0 (conditionals.combined.10). The
     * other operand is a link constant, not a constant expression of the
     * GLSL source (`src_fe`): `0.0 * e` with the constant global `e = -1.0`
     * is the zero product (deqp_kfold_c_cmp29_fs) */
    if a == AluOp::Fmul && !front_end {
        let neg_one = |s: &[u32]| s.iter().all(|&b| b == F32_MINUS_ONE);
        let other = if neg_one(p) && link_src[1] {
            Some(q)
        } else if neg_one(q) && link_src[0] {
            Some(p)
        } else {
            None
        };
        if let Some(o) = other {
            for (r, &b) in r.iter_mut().zip(o) {
                *r = b ^ F32_NEG_ZERO;
            }
            return Ok(r);
        }
    }
    if a == AluOp::Fmul && !front_end && (zero_lanes(p) || zero_lanes(q)) {
        return Ok(r);
    }
    for (o, (&p, &q)) in r.iter_mut().zip(p.iter().zip(q)) {
        *o = fold_const16(a, p, q)?;
    }
    Ok(r)
}

/// The lanes `s` (fp32 bits) are one zero of one sign, +0.0 in every lane
/// or -0.0 in every lane: the constant source NIR's `fmul(a, 0.0)` or
/// `fmul(a, -0.0)` matches on a 16-bit instruction (nir_search.c checks
/// the sign of a zero on every lane), where `(0.0, -0.0)` matches neither.
pub(super) fn zero_lanes(s: &[u32]) -> bool {
    [0, F32_NEG_ZERO].iter().any(|&z| s.iter().all(|&b| b == z))
}

/// IR value `v` is a constant expression of the GLSL source, which Mesa's
/// front end folds before NIR ([`fold_group16`]): a literal, an operation
/// on such values, or a constructor's temporary (an unnamed local) whose
/// every store before instruction `at` is one. A named variable (a global
/// with an initialiser, a uniform, a varying) is not, whatever value the
/// walk later knows for it.
pub(super) fn front_end_constant(m: &Module<'_>, v: ir::ValueId, at: usize, depth: u8) -> bool {
    if depth > 8 {
        return false;
    }
    match m.def(v) {
        Some(ir::Op::ConstF32(_) | ir::Op::ConstI32(_) | ir::Op::ConstBool(_)) => true,
        Some(&ir::Op::Alu(op, s)) => s[..ir_arity(op)].iter().all(|x| front_end_constant(m, x.val, at, depth + 1)),
        Some(&ir::Op::LoadLocal { local, index: None, .. })
            if m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()) =>
        {
            let mut stores = m.instrs[..at.min(v.0 as usize)].iter().filter_map(|o| match *o {
                ir::Op::StoreLocal { local: l, index: None, src, .. } if l == local => Some(src.val),
                ir::Op::StoreLocal { local: l, .. } if l == local => Some(ir::ValueId(u32::MAX)),
                _ => None,
            });
            let mut any = false;
            stores.all(|x| {
                any = true;
                x.0 != u32::MAX && front_end_constant(m, x, at, depth + 1)
            }) && any
        }
        _ => false,
    }
}

/// `nir_opt_constant_folding` of a 16-bit `frcp` of a constant (fp32 bits;
/// CONST_RCP16, docs/notes/mali-const-rcp16.md): the GLSL front end folds
/// no quotient (`1.0 / c` is `frcp(c)` in NIR, nir_opt_algebraic.py
/// `fdiv(1.0, a)`), lower_precision rounds `c` to fp16
/// (`_mesa_float_to_half`), the fold is `1.0f / c` in `float` on the half
/// and the result is rounded to nearest even (nir_constant_expressions.py
/// :551-556). gm2_nbshrf_7's `1.0 / 1.2`: 1.2 is 0x3ccd (1.2001953), its
/// reciprocal 0.8331976 is 0x3aaa, where the fp32 quotient rounded once
/// would be 0x3aab. Returned as the fp32 bits of the half. The reciprocal
/// of a zero half is the infinity of its sign, as IEEE half division and
/// Mesa's fold give it (`atan`'s range reduction `1.0 / x` of a constant
/// 0.0, constop `random_mixed`: `shaders.random.trigonometric.fragment.3`;
/// Mesa keeps the half infinity 0x7c00 as a FAU word), returned as the fp32
/// infinity, which every consumer that needs a normal half refuses. An
/// operand or a result that is not a normal half otherwise (an overflow, a
/// subnormal) has no reference: refused.
pub(super) fn fold_rcp16(c: u32) -> Result<u32, MaliError> {
    let h = f16_rtne(c).ok_or(MaliError::ConstantFold)?;
    if h & 0x7fff == 0 {
        return Ok(u32::from(h & 0x8000) << 16 | 0x7f80_0000);
    }
    round16((1.0 / f32::from_bits(super::super::select::f16_bits(h))).to_bits())
}

/// `nir_opt_constant_folding` of a 16-bit `frsq` of a constant (fp32 bits),
/// as [`fold_rcp16`] for `frcp`: lower_precision rounds the constant to
/// fp16 (`_mesa_float_to_half`), the fold is `1.0f / sqrtf(c)` in `float`
/// on the half (nir_opcodes.py `frsq`) and the result is rounded to nearest
/// even. `inversesqrt(vec2(1.2, u_v.w))`'s first lane: 1.2 is 0x3ccd
/// (1.2001953), its `frsq` 0x3b4d, where the fp32 1.2 would give 0x3b4e
/// (fold-audit-fs item 4; tools/mali/testdata/foldfs_rsq_const). The `frsq`
/// of a zero half is the infinity of its sign, kept as the fp32 infinity as
/// the fp32 fold gave it before; any other operand that is not a normal
/// half has no reference: refused.
pub(super) fn fold_rsq16(c: u32) -> Result<u32, MaliError> {
    let h = f16_rtne(c).ok_or(MaliError::ConstantFold)?;
    let r = crate::shaderc::online::fold::fold_float(AluOp::Frsq, super::super::select::f16_bits(h), 0, 0)
        .ok_or(MaliError::Arithmetic)?;
    if h & 0x7fff == 0 {
        return Ok(r);
    }
    round16(r)
}

/// `nir_opt_constant_folding` of a 16-bit `fdot2/3/4` of constant lanes
/// (`n` lanes of fp32 bits): each operand rounded to fp16 (lower_precision's constants),
/// the products and sums in `float` on the halves in `binop_reduce`'s order
/// (nir_opcodes.py:687-698: `(w + z) + (y + x)` of the products for
/// `fdot4`, `(z + y) + x` for `fdot3`, `y + x` for `fdot2`) and the result
/// rounded once to nearest even, returned as the fp32 bits of the half
/// ([`round16`]). An operand that is not a half, or a result out of fp16's
/// normal range, has no reference: refused.
pub(super) fn fold_fdot16(n: usize, p: [u32; 4], q: [u32; 4]) -> Result<u32, MaliError> {
    let h =
        |b: u32| f16_rtne(b).map(|h| f32::from_bits(super::super::select::f16_bits(h))).ok_or(MaliError::ConstantFold);
    let mut m = [0.0f32; 4];
    for (i, o) in m.iter_mut().enumerate().take(n) {
        *o = h(p[i])? * h(q[i])?;
    }
    let r = match n {
        2 => m[1] + m[0],
        3 => (m[2] + m[1]) + m[0],
        _ => (m[3] + m[2]) + (m[1] + m[0]),
    };
    if !r.is_finite() {
        return Err(MaliError::ConstantFold);
    }
    round16(r.to_bits())
}

/// Lane `i` of IR source `s` as Mesa's GLSL front end folds a built-in call
/// on constant expressions, at fp32 before lower_precision narrows it
/// (ast_function.cpp:657-664, `constant_expression_value`;
/// docs/notes/mali-nonfinite-const.md): `dot` as `result += a[c] * b[c]`
/// from lane 0 (ir_constant_expression.cpp `dot_f`), `inversesqrt` as
/// `1.0F / sqrtf(x)` and `sqrt` correctly rounded
/// (ir_expression_operation.py:453, :455), and the products, sums and
/// negations of the expansion (`normalize`'s `v * rsq(dot(v, v))`,
/// `length`'s `sqrt(dot(v, v))`, `distance`'s `length(a - b)`). The value
/// and whether its tree holds such a built-in; None: a leaf is not a
/// constant of the IR (a local, a uniform), the tree is deeper than 8, or
/// a value is not zero or a normal float.
pub(super) fn const_tree32(m: &Module<'_>, s: ir::Src, i: usize, depth: u8) -> Option<(f32, bool)> {
    if depth > 8 {
        return None;
    }
    let c = s.swizzle[i] as usize & 3;
    let r = match *m.def(s.val)? {
        ir::Op::ConstF32(bits) => (f32::from_bits(bits[c]), false),
        ir::Op::Alu(a @ (AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4), x) => {
            let n = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                _ => 4,
            };
            let mut sum = 0.0f32;
            for k in 0..n {
                sum += const_tree32(m, x[0], k, depth + 1)?.0 * const_tree32(m, x[1], k, depth + 1)?.0;
            }
            (sum, true)
        }
        ir::Op::Alu(AluOp::Frsq, x) => {
            let (v, _) = const_tree32(m, x[0], c, depth + 1)?;
            (f32::from_bits(crate::shaderc::online::fold::fold_float(AluOp::Frsq, v.to_bits(), 0, 0)?), true)
        }
        ir::Op::Alu(AluOp::Fsqrt, x) => {
            let (v, _) = const_tree32(m, x[0], c, depth + 1)?;
            if v < 0.0 {
                return None;
            }
            /* fmath's correctly rounded root: the crate is no_std (no
             * f32::sqrt in the C API's and the images' builds) */
            (crate::shaderc::online::fmath::sqrt(v), true)
        }
        /* `sin`, `cos`, `log2`, `exp2` as the front end's libm calls
         * ([`mesa_fold::fold_glsl`]): deqp_fstransc_sqrt_computed's `const
         * float b = log2(2.0) - log(2.0)`, rounded once to 0x386f's root */
        ir::Op::Alu(a @ (AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 | AluOp::Fexp2), x) => {
            let (v, _) = const_tree32(m, x[0], c, depth + 1)?;
            let l = match a {
                AluOp::Fsin => mesa_fold::Libm::Sin,
                AluOp::Fcos => mesa_fold::Libm::Cos,
                AluOp::Flog2 => mesa_fold::Libm::Log2,
                _ => mesa_fold::Libm::Exp2,
            };
            (mesa_fold::fold_glsl(l, v, 0.0), true)
        }
        ir::Op::Alu(a @ (AluOp::Fmul | AluOp::Fadd), x) => {
            let (p, bp) = const_tree32(m, x[0], c, depth + 1)?;
            let (q, bq) = const_tree32(m, x[1], c, depth + 1)?;
            (if a == AluOp::Fmul { p * q } else { p + q }, bp || bq)
        }
        ir::Op::Alu(AluOp::Fneg, x) => {
            let (v, b) = const_tree32(m, x[0], c, depth + 1)?;
            (-v, b)
        }
        /* a global `const` (glmark2's `const vec4 LightSourcePosition`):
         * the front end's local, stored once, by a constant */
        ir::Op::LoadLocal { local, index: None, .. } => {
            let mut stores = m.instrs.iter().filter_map(|op| match *op {
                ir::Op::StoreLocal { local: l, index, src, write_mask } if l == local => Some((index, src, write_mask)),
                _ => None,
            });
            let (None, src, mask) = stores.next()? else { return None };
            if stores.next().is_some() || mask >> c & 1 == 0 {
                return None;
            }
            const_tree32(m, src, c, depth + 1)?
        }
        _ => return None,
    };
    nir::plain(r.0.to_bits()).then_some(r)
}

/// Lane `i` of IR source `s` in a mediump shader as Mesa folds a tree of
/// highp constants: every value of the tree is [`ir::Prec::High`], so
/// lower_precision narrows none of it and GLSL's constant propagation and
/// folding compute it at fp32 (`a / b` as `op[0] / op[1]`,
/// ir_constant_expression.cpp `ir_binop_div`; the IR's `fmul(a, frcp(b))`
/// is that quotient), rounded once to fp16 where a mediump value takes it
/// (deqp_vsconst_fsdiv_highp_mat2's `const highp mat2 in0 / in1`, lane 2
/// `0.7/0.7 + 0.4/-0.8` = 0x3800 where the mediump fold gives 0x37fe). The
/// leaves are constants and loads of highp locals whose lane one store
/// writes, before the load. The value and whether the tree holds an
/// operation (not a bare constant or load); None: a value is not highp,
/// not such a leaf or not zero or a normal float, or the tree is deeper
/// than 8.
pub(super) fn highp_tree32(m: &Module<'_>, s: ir::Src, i: usize, depth: u8) -> Option<(f32, bool)> {
    if depth > 8 || m.prec_of(s.val) != ir::Prec::High {
        return None;
    }
    let c = s.swizzle[i] as usize & 3;
    let r = match *m.def(s.val)? {
        ir::Op::ConstF32(bits) => (f32::from_bits(bits[c]), false),
        ir::Op::Alu(AluOp::Frcp, x) => (1.0 / highp_tree32(m, x[0], c, depth + 1)?.0, true),
        ir::Op::Alu(AluOp::Fmul, x) => {
            let (p, _) = highp_tree32(m, x[0], c, depth + 1)?;
            match *m.def(x[1].val)? {
                /* the quotient, one rounding */
                ir::Op::Alu(AluOp::Frcp, d) if m.prec_of(x[1].val) == ir::Prec::High => {
                    let (q, _) = highp_tree32(m, d[0], x[1].swizzle[c] as usize & 3, depth + 2)?;
                    (p / q, true)
                }
                _ => (p * highp_tree32(m, x[1], c, depth + 1)?.0, true),
            }
        }
        ir::Op::Alu(AluOp::Fadd, x) => {
            (highp_tree32(m, x[0], c, depth + 1)?.0 + highp_tree32(m, x[1], c, depth + 1)?.0, true)
        }
        ir::Op::Alu(AluOp::Fneg, x) => (-highp_tree32(m, x[0], c, depth + 1)?.0, true),
        /* a column of a constant matrix product, `result += a * b`: the
         * front end's multiply-add, rounded twice as GLSL folds it */
        ir::Op::Alu(AluOp::Ffma, x) => {
            let p = highp_tree32(m, x[0], c, depth + 1)?.0 * highp_tree32(m, x[1], c, depth + 1)?.0;
            (p + highp_tree32(m, x[2], c, depth + 1)?.0, true)
        }
        /* the dot of a constant matrix product: `result += a[k] * b[k]`
         * from lane 0 at fp32 (dot_f, as [`const_tree32`]) */
        ir::Op::Alu(a @ (AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4), x) => {
            let n = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                _ => 4,
            };
            let mut sum = 0.0f32;
            for k in 0..n {
                sum += highp_tree32(m, x[0], k, depth + 1)?.0 * highp_tree32(m, x[1], k, depth + 1)?.0;
            }
            (sum, true)
        }
        ir::Op::LoadLocal { local, index: None, .. } => {
            if m.local_prec_of(local) != ir::Prec::High
                || m.instrs
                    .iter()
                    .any(|op| matches!(*op, ir::Op::StoreLocal { local: l, index: Some(_), .. } if l == local))
            {
                return None;
            }
            let mut lane = m.instrs.iter().enumerate().filter_map(|(at, op)| match *op {
                ir::Op::StoreLocal { local: l, src, write_mask, .. } if l == local && write_mask >> c & 1 != 0 => {
                    Some((at, src))
                }
                _ => None,
            });
            let (at, src) = lane.next()?;
            if lane.next().is_some() || at >= s.val.0 as usize {
                return None;
            }
            highp_tree32(m, src, c, depth + 1)?
        }
        _ => return None,
    };
    nir::plain(r.0.to_bits()).then_some(r)
}

/// The lanes a value of [`highp_tree32`]'s tree really has: the module's
/// width table over-estimates an operation of a vec3's column (4), so an
/// operation is as wide as its widest source that is not a splat of one
/// lane, a load as many as it reads.
pub(super) fn tree_width(m: &Module<'_>, id: ir::ValueId, depth: u8) -> usize {
    let w = width_of(m, id);
    if depth > 8 || m.lanes_of(id).is_some() {
        return w;
    }
    match m.def(id) {
        Some(ir::Op::LoadLocal { comps, .. }) => usize::from(*comps).min(w),
        Some(ir::Op::Alu(_, x)) => x
            .iter()
            .map(|s| if s.swizzle.iter().all(|&l| l == s.swizzle[0]) { 1 } else { tree_width(m, s.val, depth + 1) })
            .max()
            .unwrap_or(w)
            .min(w),
        _ => w,
    }
}

/// IR value `id` of a mediump shader as [`highp_tree32`] folds it, each
/// lane rounded once to fp16 ([`round16`]): Some when every lane folds,
/// an operation is in the tree and every lane rounds to a normal half or
/// zero.
pub(super) fn highp_const16(m: &Module<'_>, id: u32) -> Option<[Val; 4]> {
    let w = tree_width(m, ir::ValueId(id), 0);
    let s = ir::Src::id(ir::ValueId(id));
    let mut out = [Val::Undef; 4];
    let mut any = false;
    for (i, o) in out.iter_mut().enumerate().take(w) {
        let (v, b) = highp_tree32(m, s, i, 0)?;
        any |= b;
        *o = Val::Const(round16(v.to_bits()).ok()?);
    }
    any.then_some(out)
}

/// Every float operation of the mediump shader that is highp is a tree of
/// highp constants [`highp_tree32`] folds: the shape a `const highp`
/// global makes (deqp_vsconst_fsdiv_highp_mat2's `in0 / in1`), whose fp32
/// values meet the mediump ones only as folded constants.
pub(in super::super) fn highp_consts_fold(m: &Module<'_>) -> bool {
    m.instrs.iter().enumerate().all(|(id, op)| {
        let v = ir::ValueId(id as u32);
        !matches!(op, ir::Op::Alu(..))
            || m.prec_of(v) != ir::Prec::High
            || (0..tree_width(m, v, 0)).all(|i| highp_tree32(m, ir::Src::id(v), i, 0).is_some())
    })
}

/// `a` of two constant lanes at fp32, the result rounded once to fp16
/// ([`round16`]): a lone product or sum the GLSL front end folds. An
/// operand or result that is not zero or a normal float is refused.
pub(super) fn fold_const32(a: AluOp, x: Val, y: Val) -> Result<u32, MaliError> {
    let (Val::Const(p), Val::Const(q)) = (x, y) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    if !nir::plain(p) || !nir::plain(q) {
        return Err(MaliError::ConstantFold);
    }
    let (p, q) = (f32::from_bits(p), f32::from_bits(q));
    let r = if a == AluOp::Fadd { p + q } else { p * q }.to_bits();
    if !nir::plain(r) {
        return Err(MaliError::ConstantFold);
    }
    round16(r)
}

/// IR value `id` of a mediump shader as [`const_tree32`] folds it, each
/// lane rounded once ([`round16`]): Some when every lane folds, a built-in
/// is in the tree and every rounded lane is a normal half; None leaves the
/// operation to the walk's other arms. Two lanes of one half that are not
/// one pair's (fsvec_nconst_mediump's `normalize(vec3(1.0, 2.0, 2.0)) *
/// v.x`, y and z both 0x3955) are refused as the walk refused the built-in
/// on a constant before (`inversesqrt` of a constant, [`MaliError::Arithmetic`]):
/// the pair graph takes z's product as the x lane's half (so it does with
/// the constant written out, a defect of its own). Lanes whose pairs are
/// the same two halves are no such pair ([`same_pair`]).
pub(super) fn builtin16(m: &Module<'_>, id: u32) -> Option<Result<[Val; 4], MaliError>> {
    let w = width_of(m, ir::ValueId(id));
    let s = ir::Src::id(ir::ValueId(id));
    let mut out = [Val::Undef; 4];
    let mut any = false;
    for (i, o) in out.iter_mut().enumerate().take(w) {
        let (v, b) = const_tree32(m, s, i, 0)?;
        any |= b;
        *o = Val::Const(round16(v.to_bits()).ok()?);
    }
    if !any {
        return None;
    }
    if (0..w).any(|i| (i + 1..w).any(|j| j / 2 != i / 2 && out[i] == out[j] && !same_pair(&out, i, j))) {
        return Some(Err(MaliError::Arithmetic));
    }
    Some(Ok(out))
}

/// Lanes `i` and `j` of `out` stand in pairs of the same two halves: one
/// half over every pair of four lanes. A scalar built-in of a constant
/// reads so once the GLSL passes rewrote the stage (glsl.rs keeps no exact
/// widths for a fragment shader, so [`width_of`] is the blanket four):
/// deqp_b16pairs_rsq's `inversesqrt(4.0) * b` beside `2.0 * (e * 3.0)`,
/// all_features.fragment.13's `inversesqrt(float(1.0))`. Its readers take
/// one lane, and two `vec2` operations of a true splat are one after
/// Mesa's `nir_opt_cse`, as the pair graph's node for both.
fn same_pair(out: &[Val; 4], i: usize, j: usize) -> bool {
    let (p, q) = (i / 2 * 2, j / 2 * 2);
    out[p] == out[q] && out[p + 1] == out[q + 1]
}

/// An fp32 constant rounded once to fp16 (lower_precision's constant,
/// `_mesa_float_to_half`), returned as the fp32 bits of the half. A value
/// out of fp16's normal range has no reference: refused.
pub(super) fn round16(bits: u32) -> Result<u32, MaliError> {
    let h = f16_rtne(bits).ok_or(MaliError::ConstantFold)?;
    if h & 0x7fff == 0 && bits & 0x7fff_ffff != 0 {
        return Err(MaliError::ConstantFold);
    }
    Ok(super::super::select::f16_bits(h))
}

/// Lane `i` of IR source `s` as Mesa's GLSL front end folds it when it is
/// a whole constant expression ([`const_tree32`], fp32 before
/// lower_precision); None when it is not one.
fn front_end_lane(m: &Module<'_>, s: ir::Src, i: usize) -> Option<f32> {
    const_tree32(m, s, i, 0).map(|(v, _)| v)
}

/// A constant lane `x` (fp32 bits) of a mediump fragment `exp2` or `sqrt`
/// (`f`; lane `i` of IR source `s`) as Mesa folds it, returned as the fp32
/// bits of the half: of a whole GLSL constant expression, the front end's
/// libm call at fp32 ([`mesa_fold::fold_glsl`], `ir_expression_operation.py`)
/// rounded once by lower_precision ([`round16`]); of a constant lane of a
/// value that is not one (a vector of constants and varyings, a constant
/// the walk made), NIR's 16-bit fold, the operand rounded to fp16 first
/// ([`mesa_fold::fold_nir_f16`]). Mesa keeps the result as a FAU half, no
/// instruction. A result that is no normal half or zero (a NaN, an
/// infinity) has no reference: refused.
pub(super) fn fold_libm16(m: &Module<'_>, f: mesa_fold::Libm, s: ir::Src, i: usize, x: u32) -> Result<u32, MaliError> {
    if let Some(v) = front_end_lane(m, s, i) {
        let r = mesa_fold::fold_glsl(f, v, 0.0).to_bits();
        if !nir::plain(r) {
            return Err(MaliError::ConstantFold);
        }
        return round16(r);
    }
    let h = f16_rtne(x).ok_or(MaliError::ConstantFold)?;
    let r = mesa_fold::fold_nir_f16(f, h, 0);
    /* a NaN, an infinity or a subnormal half */
    if r & 0x7c00 == 0x7c00 || (r & 0x7c00 == 0 && r & 0x3ff != 0) {
        return Err(MaliError::ConstantFold);
    }
    Ok(super::super::select::f16_bits(r))
}

/// A constant lane `x` (fp32 bits) of a fragment `sign` (lane `i` of IR
/// source `s`), as both of Mesa's folders give it: 1.0, -1.0, or +0.0 of
/// either zero (`ir_expression_operation.py` `sign`, nir_opcodes.py
/// `fsign`), exact at either width. The sign is that of the front end's
/// fp32 value for a whole constant expression, else that of the lane
/// rounded to fp16 (a value that rounds to zero is zero). A NaN or an
/// infinity has no reference: refused.
pub(super) fn fold_sign(m: &Module<'_>, s: ir::Src, i: usize, x: u32) -> Result<u32, MaliError> {
    let v = match front_end_lane(m, s, i) {
        Some(v) => v,
        None => f32::from_bits(super::super::select::f16_bits(f16_rtne(x).ok_or(MaliError::ConstantFold)?)),
    };
    Ok(if v > 0.0 {
        F32_ONE
    } else if v < 0.0 {
        F32_MINUS_ONE
    } else {
        0
    })
}

/// Two constant lanes `x` and `y` (fp32 bits) of a fragment float `!=`
/// (lane `i` of IR sources `s` and `t`), as Mesa folds it: of two whole
/// GLSL constant expressions, the front end's fp32 compare; else NIR's
/// 16-bit `fneu` on both operands rounded to fp16. The boolean mask
/// (`~0` or `0`) as the walk's other folded compares ([`nir::fold_int`]).
/// An operand that is no normal half or zero has no reference: refused.
pub(super) fn fold_fne(m: &Module<'_>, s: ir::Src, t: ir::Src, i: usize, x: u32, y: u32) -> Result<Val, MaliError> {
    let ne = match (front_end_lane(m, s, i), front_end_lane(m, t, i)) {
        (Some(p), Some(q)) => p != q,
        _ => {
            let h = |b: u32| f16_rtne(b).ok_or(MaliError::ConstantFold);
            let (p, q) = (h(x)?, h(y)?);
            f32::from_bits(super::super::select::f16_bits(p)) != f32::from_bits(super::super::select::f16_bits(q))
        }
    };
    Ok(Val::Const(if ne { u32::MAX } else { 0 }))
}

/// A highp `sign` (in a mediump shader) of `w` lanes that are all
/// constants: each [`fold_sign`]'s, exact at fp32 and fp16 alike. None when
/// a lane is not a constant ([`sign32`]'s compare pair).
pub(super) fn sign_consts(
    m: &Module<'_>,
    s: ir::Src,
    vals: &[[Val; 4]],
    w: usize,
) -> Option<Result<[Val; 4], MaliError>> {
    let mut out = [Val::Undef; 4];
    for (i, o) in out.iter_mut().enumerate().take(w) {
        let Val::Const(c) = lane(vals, s, i) else { return None };
        *o = match fold_sign(m, s, i, c) {
            Ok(r) => Val::Const(r),
            Err(e) => return Some(Err(e)),
        };
    }
    Some(Ok(out))
}
