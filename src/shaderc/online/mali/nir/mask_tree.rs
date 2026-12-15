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
//! Mask joins and trees.

use super::*;

/// `iand(outer, inner)` of two conditions as nir_opt_algebraic.py leaves
/// it: two 16-bit `flt`s of one constant are `flt(fmax(a, b), c)` (:1159),
/// two zero tests `ieq(umax(a, b), 0)` (:1381), two negations the `inot`
/// of their `ior` (De Morgan), anything else the `iand` of the two 32-bit
/// booleans. Mesa makes the `iand` where the outer factor's product
/// stood: `floor` is the node that stood last before it (the nodes made
/// here go after it and after the last value they read), or None for the
/// end of the order.
pub(super) fn vs_mask_join(vs: &mut Nir<'_>, outer: Mask, inner: Mask, floor: Option<u16>) -> Result<Mask, MaliError> {
    let u = Val::Undef;
    let (outer, inner) = match (outer, inner) {
        (Mask::Cmp16(x, true, c), Mask::Cmp16(y, true, d)) if c == d => {
            let (x, y) = vs_vectorize16(vs, x, y)?;
            (Mask::Cmp16(x, true, c), Mask::Cmp16(y, true, d))
        }
        k => k,
    };
    let len0 = vs.len;
    let joined = match (outer, inner) {
        (Mask::Cmp16(x, xl, c), Mask::Cmp16(y, yl, d)) if c == d => {
            let x = if xl { vs.alu_sized(Alu::Fabs, 16, x, u, u)? } else { x };
            let y = if yl { vs.alu_sized(Alu::Fabs, 16, y, u, u)? } else { y };
            Mask::Cmp16(vs.alu_sized(Alu::Fmax, 16, x, y, u)?, false, c)
        }
        (Mask::Zero(x), Mask::Zero(y)) => Mask::Zero(vs.alu(Alu::Umax, x, y, u)?),
        (Mask::Neg(a), Mask::Neg(b)) => Mask::Neg(vs.alu(Alu::Ior, a, b, u)?),
        _ => {
            let a = vs_mask32(vs, outer)?;
            let b = vs_mask32(vs, inner)?;
            Mask::Pos(vs.alu(Alu::Iand, a, b, u)?)
        }
    };
    vs_place_after(vs, len0, floor);
    Ok(joined)
}

/// The nodes made since the order held `len0` go after `floor` (and after
/// the last value they read), or stay at the end for None: Mesa makes a
/// join where the product it replaces stood ([`vs_mask_join`]).
pub(super) fn vs_place_after(vs: &mut Nir<'_>, len0: usize, floor: Option<u16>) {
    let new = vs.len - len0;
    let Some(floor) = floor else { return };
    if new != 0 {
        let fresh = |vs: &Nir<'_>, id: u16| vs.order[len0..vs.len].contains(&id);
        let mut last = vs.order[..len0].iter().position(|&x| x == floor);
        for k in len0..vs.len {
            for v in vs.nodes[vs.order[k] as usize].src {
                if let Val::Lane(id, _) | Val::Pair(id, _) = v {
                    if !fresh(vs, id) {
                        let at = vs.order[..len0].iter().position(|&x| x == id);
                        last = last.max(at);
                    }
                }
            }
        }
        if let Some(at) = last.filter(|&at| at + 1 < len0) {
            vs.order[at + 1..vs.len].rotate_right(new);
        }
    }
}

/// The float of a condition (what the product's next reader takes): the
/// forms [`vs_mask_of`] reads back.
pub(super) fn vs_mask_value(vs: &mut Nir<'_>, k: Mask) -> Result<Val, MaliError> {
    let u = Val::Undef;
    match k {
        Mask::Neg(a) => vs.alu(Alu::Bcsel, a, Val::Const(F32_ZERO), Val::Const(F32_ONE)),
        _ => {
            let c = vs_mask32(vs, k)?;
            vs.alu(Alu::B2f, c, u, u)
        }
    }
}

/// The condition of a product of compare results that separate statements
/// build, `leaf` its factors' conditions in statement order, as Mesa's
/// passes leave it. Each `fmul(v, b2f(c))` is `bcsel(c, v, 0.0)`
/// (nir_opt_algebraic.py), so the product is a nest of selects, the last
/// statement's outermost, and `bcsel(a, bcsel(b, x, 0.0), 0.0)` is
/// `bcsel(iand(a, b), x, 0.0)`. nir_opt_algebraic visits the last
/// instruction first (nir_search.c `nir_algebraic_impl`) and does not
/// visit a select it has just made again, so one run joins the selects in
/// pairs from the outermost, and the next run the pairs. In the first run
/// the second factor's select joins the first's at once (nothing stands
/// between them), and the third then joins that pair when the factors are
/// an odd number; every later select waits for the `fcanonicalize` under
/// it to go. Measured on Mesa 26.2.1's drm-shim with `NIR_DEBUG=print`
/// (deqp_vsuarr_init_multi, nine factors: `iand(iand(iand(c9, c8),
/// iand(c7, c6)), iand(iand(c5, c4), iand(c3, iand(c2, c1))))`).
///
/// `natural`: the first two factors are both a `b2f` when the product is
/// first visited (an expression `a * b * ..`, whose first `fmul(b2f(a),
/// b2f(b))` is `b2f(iand(a, b))` in the factors' order, where a statement
/// chain's first value stands under the `fcanonicalize` that `1.0 * a`
/// left and joins as a select, the later factor first):
/// deqp_vsuarr_init_mat4's `compare_vec4`, `fmax(fmax(w, z), fmax(x, y))`,
/// and `compare_mat4`, `fmax(fmax(c3, c2), fmax(c0, c1))`.
pub(super) fn vs_mask_tree(
    vs: &mut Nir<'_>,
    leaf: &[Mask],
    natural: bool,
    anchor: Option<&[u16]>,
) -> Result<Mask, MaliError> {
    let n = leaf.len();
    if n == 0 || n > MAX_MASK_CHAIN || anchor.is_some_and(|a| a.len() != n) {
        return Err(MaliError::Defect(Defect::IrIndex));
    }
    if n == 1 {
        return Ok(leaf[0]);
    }
    /* where the product of factor `h` (the highest of a join) stood */
    let at = |h: usize| anchor.map(|a| a[h]);
    /* the groups, innermost first, each with its highest factor */
    let mut g = [(leaf[0], 0usize); MAX_MASK_CHAIN];
    let mut ng = 0;
    let first =
        if natural { vs_mask_join(vs, leaf[0], leaf[1], at(1))? } else { vs_mask_join(vs, leaf[1], leaf[0], at(1))? };
    let mut k = if n % 2 == 1 {
        g[0] = (vs_mask_join(vs, leaf[2], first, at(2))?, 2);
        3
    } else {
        g[0] = (first, 1);
        2
    };
    ng += 1;
    while k + 1 < n {
        g[ng] = (vs_mask_join(vs, leaf[k + 1], leaf[k], at(k + 1))?, k + 1);
        ng += 1;
        k += 2;
    }
    while ng > 1 {
        /* pairs from the outermost; an odd one out is the innermost */
        let mut h = [(leaf[0], 0usize); MAX_MASK_CHAIN];
        let odd = ng % 2;
        if odd == 1 {
            h[0] = g[0];
        }
        let np = ng / 2;
        for j in 0..np {
            let (o, i) = (g[ng - 1 - 2 * j], g[ng - 2 - 2 * j]);
            h[odd + np - 1 - j] = (vs_mask_join(vs, o.0, i.0, at(o.1))?, o.1);
        }
        g = h;
        ng = odd + np;
    }
    Ok(g[0].0)
}
