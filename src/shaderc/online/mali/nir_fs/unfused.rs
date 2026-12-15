// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The products the late fusion leaves apart from their sum ([`Fs::unfused`]):
//! a mediump product pair whose constant lanes straddle two 16-bit pairs of
//! a vector constructor's packed constant.
//!
//! GLSL packs a constructor's constant arguments into one `ir_constant` in
//! lane order (ast_function.cpp `emit_inline_vector_constructor`), so
//! `vec4(f, e, d, c)` of `const`s `f`, `d`, `c` and a computed `e` is
//! `vec4(k.x, e, k.y, k.z)`, and after `nir_opt_copy_prop` the product's
//! z,w pair reads `k.yz`, a swizzle across two 16-bit pairs.
//! `nir_lower_alu_width` cuts it into two one-lane products
//! (`alu_is_swizzled_in_bounds`), and they stay two through
//! `bi_optimize_late`'s `nir_opt_algebraic_late` loop (bifrost_nir.c:
//! 335-345), so the fusion (nir_opt_algebraic.py:3816-3820) meets
//! `fadd(vec2(fmul, fmul), c)` and does not match. Only the
//! `nir_opt_vectorize` after that loop (:352) joins the two products into
//! one `fmul` of the folded `vec2` constant, and the sum stays an `fadd`.
//! Traced on Mesa 26.2.1's drm-shim (`BIFROST_MESA_DEBUG=shaders`) for
//! dEQP-GLES2 random.conditionals.fragment.2's `vec4(f, e, d, c) * b +
//! (a)`: `fmul (-2.0, 9.0), %7` and `fadd %9, a.zw`, then `FMA.v2f16 r2,
//! u2.w0, r2^, 0x0.neg` and `FADD_IMM.v2f16 r1, r2^, #0xC6003C00`
//! (tools/mali/testdata/deqp_link_cond_frag2). The vertex walk's case is
//! nir/alu16.rs `vs_crossed_pair`.
//!
//! A pair one of NIR's rules folds on a lane (the identity, a zero, -1.0)
//! is the walk's split ([`Fs::split`], instr_arith.rs), not this.

use super::*;

/// Per lane pair of the `fmul` at `at` (sources `s`, `w` lanes): the pair's
/// two lanes of one operand are constants of a vector constructor with a
/// computed lane whose packing puts them in two 16-bit pairs, and the
/// other operand's two lanes are computed.
pub(super) fn crossed_pairs(m: &Module<'_>, vals: &[[Val; 4]], s: &[ir::Src; 3], w: usize, at: usize) -> [bool; 2] {
    let mut crossed = [false; 2];
    for (pair, x) in (0..w).step_by(2).zip(crossed.iter_mut()) {
        if pair + 1 >= w {
            continue;
        }
        for k in 0..2 {
            let (src, other) = (s[k], s[1 - k]);
            let c = |i: usize| matches!(lane(vals, src, i), Val::Const(_));
            let computed = |i: usize| !matches!(lane(vals, other, i), Val::Const(_) | Val::Undef);
            if !(c(pair) && c(pair + 1) && computed(pair) && computed(pair + 1) && (0..w).any(|i| !c(i))) {
                continue;
            }
            /* the operand the constructor's value itself, lane for lane: a
             * swizzle of it reads the packed constant otherwise */
            if !(0..w).all(|i| src.swizzle[i] as usize == i) {
                continue;
            }
            let origin = |i: usize| packed(m, src.val, i, at, 0);
            if origin(pair) != Some(true) || origin(pair + 1) != Some(true) {
                continue;
            }
            /* the pair's place in the packed constant: the constant lanes
             * before it, each told apart (`None` where the IR does not) */
            let mut before = Some(0usize);
            for i in (0..pair).filter(|&i| c(i)) {
                before = match (before, origin(i)) {
                    (Some(n), Some(t)) => Some(n + usize::from(t)),
                    _ => None,
                };
            }
            *x |= before.is_some_and(|n| n % 2 == 1);
        }
    }
    crossed
}

/// [`glsl_constant`], where an int local tells too. The IR keeps no
/// `const` qualifier (the walk's module records no [`ir::Origin`]), but a
/// mediump product reads an int's float at fp16 only when that int is a
/// `const`: GLSL folds its read into the constructor's packed constant
/// (random.conditionals.fragment.2's `vec4(f, e, d, c)` of a `const int
/// d`: `(-1.0, -2.0, 9.0)`), while an int variable makes the product fp32
/// (the same shader with a global `int dg = -2;` in `d`'s place: `FMA.f32`
/// per lane on the shim). So an int local stored once, with a constant
/// expression, is taken as a `const`.
fn packed(m: &Module<'_>, v: ir::ValueId, lane: usize, at: usize, depth: u8) -> Option<bool> {
    if depth > 8 {
        return None;
    }
    match *m.def(v)? {
        ir::Op::Alu(op, s) => {
            let mut all = Some(true);
            for x in &s[..ir_arity(op)] {
                match packed(m, x.val, x.swizzle[lane] as usize & 3, at, depth + 1) {
                    Some(true) => {}
                    Some(false) => return Some(false),
                    None => all = None,
                }
            }
            all
        }
        ir::Op::LoadLocal { local, index: None, .. } => {
            let decl = m.locals.get(local.0 as usize)?;
            let store = |k: usize| match m.instrs[k] {
                ir::Op::StoreLocal { local: l, index: None, src, write_mask }
                    if l == local && write_mask >> lane & 1 != 0 =>
                {
                    Some(src)
                }
                _ => None,
            };
            if decl.name.is_empty() {
                /* a constructor's temporary: the store of this lane */
                let src = (0..at.min(v.0 as usize)).rev().find_map(store)?;
                return packed(m, src.val, src.swizzle[lane] as usize & 3, at, depth + 1);
            }
            if decl.ty.scalar != ir::ScalarType::I32 || decl.array_len != 1 {
                return glsl_constant(m, v, lane, at, depth);
            }
            let writes = |o: &ir::Op| matches!(*o, ir::Op::StoreLocal { local: l, .. } if l == local);
            if m.instrs.iter().filter(|o| writes(o)).count() != 1 {
                return Some(false);
            }
            let src = (0..m.instrs.len()).find_map(store)?;
            packed(m, src.val, src.swizzle[lane] as usize & 3, at, depth + 1)
        }
        _ => glsl_constant(m, v, lane, at, depth),
    }
}
