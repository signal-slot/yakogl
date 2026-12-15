// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_alu_width.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_shrink_vectors.c
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The fp16 sums of a mediump or lowp matrix attribute's narrowed columns
//! ([`vs_mat16_sum`]) and the shrink of the column lanes no one reads
//! ([`vs_mat16_shrink`]).
//!
//! dEQP's `shaders.matrix.post_decrement.dynamic_lowp_mat4_vertex`
//! (deqp_vs_constpair_post_dec_lowp_mat4): `lowp mat4 res = tmpValue--`
//! keeps the narrowed columns of `a_mat4` (`f2fmp` at the local's
//! assignment), and `res[0].xyz + res[1].yzw + res[2].zwx + res[3].wxy` is
//! fp16 on them. Mesa 26.2.1's NIR (drm-shim, `BIFROST_MESA_DEBUG=shaders`):
//!
//! ```text
//! 16x2   %2 = f2f16 %1.xy        16  %3 = f2f16 %1.z     (column 0: x, y, z read)
//! 16     %5 = f2f16 %4.y         16x2 %6 = f2f16 %4.zw   (column 1: y, z, w)
//! ...
//! 16    %22 = fadd %2.x, %5      16 %23 = fadd %2.y, %6.x   (`.yzw` crosses a pair)
//! 16    %24 = fadd %3, %6.y
//! 16x2  %25 = vec2 %22, %23      16x2 %26 = fadd %25, %9    (`.zw` of `.zwx` does not)
//! ```

use super::*;

/// The mediump or lowp matrix attribute's column load `n`'s lane `l`, as
/// the narrowing [`vs_fmul16_input`] made at the matrix's first operation
/// (lane `l & 1` of the aligned pair's `f2f16`, or the lone lane's own).
/// None where there is none.
fn narrowed(vs: &Nir<'_>, n: u16, l: u8) -> Option<Val> {
    let lo = l & !1;
    vs.nodes[..vs.n].iter().enumerate().find_map(|(i, y)| match *y {
        NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(a, c), Val::Lane(b, d), _], bits: 16, width: 2 }
            if a == n && b == n && c == lo && d == lo + 1 =>
        {
            Some(Val::Lane(i as u16, l & 1))
        }
        NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(a, c), Val::Undef, Val::Undef], bits: 16, width: 1 }
            if a == n && c == l =>
        {
            Some(Val::Lane(i as u16, 0))
        }
        _ => None,
    })
}

/// Node `n` is a mediump or lowp matrix attribute's column load.
fn mat16_input(vs: &Nir<'_>, m: &Module<'_>, n: u16) -> bool {
    matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { loc, .. }, bits: 32, .. } if vs_mat16_column(m, loc))
}

/// Value `v` is computed at 16 bits from such columns alone (their
/// narrowing, sums of it and constants, `vec2`s of those).
fn of_columns(vs: &Nir<'_>, m: &Module<'_>, v: Val, depth: u8) -> bool {
    let Val::Lane(n, _) = v else { return false };
    if depth > 24 {
        return false;
    }
    let nd = vs.nodes[n as usize];
    match nd.kind {
        Kind::Input { .. } => mat16_input(vs, m, n),
        Kind::Alu(Alu::F2f16) if nd.bits == 16 => matches!(nd.src[0], Val::Lane(i, _) if mat16_input(vs, m, i)),
        Kind::Alu(Alu::Fadd | Alu::Vec2) if nd.bits == 16 => {
            nd.src[..2].iter().all(|&x| matches!(x, Val::Const(_)) || of_columns(vs, m, x, depth + 1))
                && nd.src[..2].iter().any(|x| !matches!(x, Val::Const(_)))
        }
        _ => false,
    }
}

/// A sum the front end classed mediump whose lanes are constants and
/// values of [`of_columns`] (a 32-bit column lane only once narrowed),
/// neither side all constants (the column's own `++`/`--` is
/// [`vs_fmul16_input`]'s): Mesa's is fp16 ([`vs_mat16_sum`]).
pub(super) fn vs_mat16_sum_ok(vs: &Nir<'_>, m: &Module<'_>, w: &Walk<'_>, s: &[ir::Src; 3], width: usize) -> bool {
    if width == 0 || width > 4 {
        return false;
    }
    (0..2).all(|k| {
        let mut computed = false;
        for i in 0..width {
            match lane(w, s[k], i) {
                Val::Const(_) => {}
                Val::Lane(n, l) if mat16_input(vs, m, n) => {
                    if narrowed(vs, n, l).is_none() {
                        return false;
                    }
                    computed = true;
                }
                v if vs_is_f16(vs, v) && of_columns(vs, m, v, 0) => computed = true,
                _ => return false,
            }
        }
        computed
    })
}

/// [`vs_mat16_sum_ok`]'s sum as Mesa's NIR holds it: each column lane the
/// narrowed one, the vector cut by `nir_lower_alu_width` with
/// `bi_vectorize_filter` into its aligned lane pairs, a pair whose source
/// swizzle crosses two of its value's pairs cut into its lanes
/// (`alu_is_swizzled_in_bounds`, nir_lower_alu_width.c), an odd lane
/// alone: a pair is one two-lane `fadd` of its two sides (the `vec2` of
/// two lanes, a constant's half), a lane a one-lane `fadd` (`FADD.v2f16
/// r5, r6.h00, r5^.h00`). CSE'd.
pub(super) fn vs_mat16_sum(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let mut x = [[u; 4]; 2];
    for (k, xk) in x.iter_mut().enumerate() {
        for (i, xi) in xk.iter_mut().enumerate().take(width) {
            *xi = match lane(w, s[k], i) {
                c @ Val::Const(_) => c,
                Val::Lane(n, l) if matches!(vs.nodes[n as usize].kind, Kind::Input { .. }) => {
                    narrowed(vs, n, l).ok_or(MaliError::Defect(Defect::IrIndex))?
                }
                v => v,
            };
        }
    }
    /* a constant is its fp16 half, as [`vs_vec16`] makes it */
    let h = |v: Val| match v {
        Val::Const(c) => half(c).map(Val::Const),
        v => Ok(v),
    };
    let one = |vs: &mut Nir<'_>, a: Val, b: Val| vs_node16w(vs, Alu::Fadd, [h(a)?, h(b)?, u], 1);
    for k in (0..width).step_by(2) {
        let in_bounds = k + 1 < width && (0..2).all(|j| s[j].swizzle[k] & !1 == s[j].swizzle[k + 1] & !1);
        if !in_bounds {
            for i in k..(k + 2).min(width) {
                out[i] = Val::Lane(one(vs, x[0][i], x[1][i])?, 0);
            }
            continue;
        }
        let mut side = [u; 2];
        for (j, sd) in side.iter_mut().enumerate() {
            *sd = match (x[j][k], x[j][k + 1]) {
                (Val::Const(a), Val::Const(b)) if a == b => Val::Const(half(a)?),
                (Val::Const(a), Val::Const(b)) if half(b)? != 0 => Val::Const(half(a)? | (half(b)? << 16)),
                (Val::Const(_), Val::Const(_)) => return Err(MaliError::Fp16Inexact),
                (p, q) => vs_vec16(vs, p, q)?,
            };
        }
        let n = vs_node16(vs, Alu::Fadd, [side[0], side[1], u])?;
        out[k] = Val::Lane(n, 0);
        out[k + 1] = Val::Lane(n, 1);
    }
    Ok(())
}

/// `nir_opt_shrink_vectors` on a mediump or lowp matrix attribute's
/// narrowed column pairs and their sums with a constant (the matrix's own
/// `++`/`--`, [`vs_fmul16_input`]): a pair one lane of which nothing reads
/// is the operation of the other lane alone, in its place
/// (deqp_vs_constpair_post_dec_lowp_mat4: `f2f16 %4.y` of column 1, whose x
/// no one reads, before `f2f16 %4.zw`; `fadd %5, -1.0` of it). Users first,
/// so that a shrunk sum leaves its narrowing's other lane unread.
pub(super) fn vs_mat16_shrink(vs: &mut Nir<'_>, m: &Module<'_>) {
    let u = Val::Undef;
    for k in (0..vs.len).rev() {
        let id = vs.order[k];
        let nd = vs.nodes[id as usize];
        if nd.bits != 16 || nd.width != 2 {
            continue;
        }
        let narrowing = matches!(nd, NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(a, _), Val::Lane(b, _), _], .. }
            if a == b && mat16_input(vs, m, a));
        let sum = matches!(nd, NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(x, 0), Val::Const(_), _], .. }
            if matches!(vs.nodes[x as usize], NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(a, _), ..], .. }
                if mat16_input(vs, m, a)));
        if !narrowing && !sum {
            continue;
        }
        let mut read = 0u8;
        for (un, si) in vs.uses(id) {
            let user = vs.nodes[un as usize];
            read |= match user.src[si] {
                Val::Lane(_, c) if user.kind == Kind::Alu(Alu::Vec2) || user.width == 1 => 1 << c,
                _ => 3,
            };
        }
        let h = match read {
            1 => 0u8,
            2 => 1,
            _ => continue,
        };
        vs.nodes[id as usize] = match nd.src {
            [a @ Val::Lane(..), b, _] if narrowing => {
                NirNode { src: [if h == 0 { a } else { b }, u, u], width: 1, ..nd }
            }
            [Val::Lane(x, _), Val::Const(c), _] => {
                let c = if c > 0xffff { (c >> (16 * u32::from(h))) & 0xffff } else { c };
                NirNode { src: [Val::Lane(x, h), Val::Const(c), u], width: 1, ..nd }
            }
            _ => continue,
        };
        if h == 1 {
            for j in 0..vs.len {
                let un = vs.order[j] as usize;
                for v in vs.nodes[un].src.iter_mut() {
                    if *v == Val::Lane(id, 1) {
                        *v = Val::Lane(id, 0);
                    }
                }
            }
        }
    }
}
