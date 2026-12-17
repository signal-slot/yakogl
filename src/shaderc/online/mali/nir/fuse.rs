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
//! The late fusion ([`fuse`]) and dot product addends.

use super::*;

/// The late fusion, last instruction first (nir_search.c's worklist pops
/// the last instruction first).
pub(in super::super) fn fuse(vs: &mut Nir<'_>) {
    for k in (0..vs.len).rev() {
        let x = vs.order[k] as usize;
        /* an exact `fadd` is not fused; the viewport transform, made after
         * the shader's own nodes, is not exact ([`Nir::exact`]) */
        if vs.nodes[x].kind != Kind::Alu(Alu::Fadd) || (vs.exact[x] && x < vs.user_end) {
            continue;
        }
        /* the rules in their list order (nir_opt_algebraic.py:3816-3820),
         * each trying the fadd's sources in order: `fadd(fmul(a, b), c)`,
         * then `fadd(fneg(fmul(a, b)), c)` -> `ffma(fneg(a), b, c)`. A
         * 16-bit vector of two lanes reads its product whole
         * ([`Val::Pair`] of both halves, nir_fs.rs `revector_coords`) */
        /* the fused node takes the product's width ([`NirNode`]'s `..fm`
         * below), so the product must be as wide as the fadd: a one-lane
         * fadd of one lane of a two-lane fp16 product stays an fadd. Fused,
         * it would be a two-lane ffma whose one-lane addend the selection
         * reads whole (nir_fs.rs `select_highp`, a `Lane` of a two-lane
         * value in a two-lane node is `.h01`): lane 0 of the sum would add
         * the addend's lane 0 instead of the lane it reads (a mat3 of
         * swizzled columns read in a mediump loop,
         * `indexing.matrix_subscript.mat3_static_write_dynamic_loop_read_fragment`:
         * `FMA.v2f16 r5, r1, 0x38000000.h11, r0` for `y + z * 0.5`) */
        let x_width = (vs.nodes[x].bits, vs.nodes[x].width);
        let whole = |vs: &Nir<'_>, v: Val| match v {
            Val::Lane(f, 0) | Val::Pair(f, Swz::H01) => {
                ((vs.nodes[f as usize].bits, vs.nodes[f as usize].width) == x_width).then_some(f)
            }
            _ => None,
        };
        /* an exact product is not fused into an inexact fadd either
         * (nir_search: no exact instruction in the matched tree;
         * deqp_cfold3_inv_highp_loop2's `v_unrelated` sums) */
        let product = |vs: &Nir<'_>, v: Val| match whole(vs, v) {
            Some(f)
                if vs.nodes[f as usize].kind == Kind::Alu(Alu::Fmul)
                    && vs.live_in_order(f)
                    && !(vs.exact[f as usize] && (f as usize) < vs.user_end) =>
            {
                vs.only_used_by_fadd(f).then_some(f)
            }
            _ => None,
        };
        let mut fused = false;
        for s in 0..2 {
            let Some(f) = product(vs, vs.nodes[x].src[s]) else { continue };
            let other = vs.nodes[x].src[1 - s];
            let fm = vs.nodes[f as usize];
            vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Ffma), src: [fm.src[0], fm.src[1], other], ..fm };
            if x < vs.user_end {
                vs.note(if matches!(other, Val::Const(_)) { Prod::FusedConstAddend } else { Prod::Fused });
            }
            fused = true;
            break;
        }
        if fused {
            continue;
        }
        for s in 0..2 {
            let Some(g) = whole(vs, vs.nodes[x].src[s]) else { continue };
            let gn = vs.nodes[g as usize];
            if gn.kind != Kind::Alu(Alu::Fneg) || !vs.live_in_order(g) || !vs.only_used_by_fadd(g) {
                continue;
            }
            let Some(f) = product(vs, gn.src[0]) else { continue };
            let other = vs.nodes[x].src[1 - s];
            let fm = vs.nodes[f as usize];
            /* `fneg` of a constant folds (`nir_opt_constant_folding` in the
             * late loop): femtovg filter_image's `fpos - 3.0 * dir`, the
             * constant -3.0 an `IADD_IMM #0xC0400000` beside a uniform; a
             * 16-bit node's constant is its fp16 halves by now (nir_fs.rs
             * `vectorize16`): the sign of each (cflow_148_texbranch's `0.5 -
             * 2.0 * u.w`, `FMA.v2f16 .., 0x40000000.neg.h11, ..` once the
             * constant lowering finds -2.0 as the table's 2.0 negated) */
            if let Val::Const(c) = fm.src[0] {
                let sign = match (fm.bits, fm.width) {
                    (32, _) => 1 << 31,
                    (_, 2) => 0x8000_8000,
                    _ => 0x8000,
                };
                vs.nodes[x] =
                    NirNode { kind: Kind::Alu(Alu::Ffma), src: [Val::Const(c ^ sign), fm.src[1], other], ..fm };
                if x < vs.user_end {
                    vs.note(Prod::FusedNegated);
                }
                break;
            }
            /* the new fneg stands where the fadd does */
            let Ok(n) = vs.insert_before(
                k,
                NirNode { kind: Kind::Alu(Alu::Fneg), src: [fm.src[0], Val::Undef, Val::Undef], ..fm },
            ) else {
                break;
            };
            vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Ffma), src: [Val::Lane(n, 0), fm.src[1], other], ..fm };
            if x < vs.user_end {
                vs.note(Prod::FusedNegated);
            }
            break;
        }
    }
}

/// The late reassociation of a sum into a negated fused dot product
/// (nir_opt_algebraic.py:4004-4005, "Things that look like DPH"; the
/// fragment stage only: Mesa's condition leaves out the vertex stage), after
/// [`fuse`], on fp32 lanes: `fadd(fneg(ffma(a, b, ffma(c, d, fmul(e, f)))),
/// g)` is `ffma(fneg(a), b, ffma(fneg(c), d, ffma(fneg(e), f, g)))`, a
/// commutative match on the fadd; the outer `ffma` and the `fmul` used once,
/// `g` not a constant, `e` and `f` neither a constant nor an `fsign`. The
/// terrain noise's `m - vec4(dot(x0, x0), ..)` (gm2_locals_noise,
/// docs/notes/mali-local-arrays.md section 7). The three rules before it in
/// Mesa's list (the sums without the fneg, :3998-4003) match no reference,
/// glmark2 or corpus shader and are not taken; none of them matches an fneg,
/// so this one's matches are Mesa's whatever the order.
pub(in super::super) fn dot_addend(vs: &mut Nir<'_>) -> Result<(), MaliError> {
    let mut k = 0;
    while k < vs.len {
        let x = vs.order[k] as usize;
        let nd = vs.nodes[x];
        let matched = match nd {
            NirNode { kind: Kind::Alu(Alu::Fadd), bits: 32, width: 1, src } => (0..2).find_map(|s| {
                let g = src[1 - s];
                let chain = vs.negated_dot(src[s])?;
                (!matches!(g, Val::Const(_))).then_some((chain, g))
            }),
            _ => None,
        };
        let Some((chain, g)) = matched else {
            k += 1;
            continue;
        };
        /* the new chain, innermost first, before the fadd; each first factor
         * negated (a constant's sign flipped, as [`fuse`] does) */
        let mut acc = g;
        let mut at = k;
        for (j, &f) in chain.iter().rev().enumerate() {
            let fd = vs.nodes[f as usize];
            let a = match fd.src[0] {
                Val::Const(c) => Val::Const(c ^ F32_NEG_ZERO),
                a => {
                    let neg =
                        NirNode { kind: Kind::Alu(Alu::Fneg), src: [a, Val::Undef, Val::Undef], bits: 32, width: 1 };
                    let n = vs.insert_before(at, neg)?;
                    at += 1;
                    Val::Lane(n, 0)
                }
            };
            let node = NirNode { kind: Kind::Alu(Alu::Ffma), src: [a, fd.src[1], acc], bits: 32, width: 1 };
            if j + 1 == chain.len() {
                vs.nodes[x] = node;
            } else {
                acc = Val::Lane(vs.insert_before(at, node)?, 0);
                at += 1;
            }
        }
        if x < vs.user_end {
            vs.note(Prod::FusedNegated);
        }
        k = at + 1;
    }
    Ok(())
}

impl Nir<'_> {
    /// The `ffma`, `ffma` and `fmul` of [`dot_addend`]'s `fneg(ffma(a, b,
    /// ffma(c, d, fmul(e, f))))`, outermost first, when `p` is one.
    pub(super) fn negated_dot(&self, p: Val) -> Option<[u16; 3]> {
        let fp32 = |v: Val, op: Alu| match v {
            Val::Lane(n, 0) => match self.nodes[n as usize] {
                NirNode { kind, bits: 32, width: 1, .. } if kind == Kind::Alu(op) && self.live_in_order(n) => Some(n),
                _ => None,
            },
            _ => None,
        };
        let once = |n: u16| self.uses(n).count() == 1;
        let neg = fp32(p, Alu::Fneg)?;
        let outer = fp32(self.nodes[neg as usize].src[0], Alu::Ffma).filter(|&n| once(n))?;
        let inner = fp32(self.nodes[outer as usize].src[2], Alu::Ffma)?;
        let mul = fp32(self.nodes[inner as usize].src[2], Alu::Fmul).filter(|&n| once(n))?;
        /* `is_not_const_and_not_fsign`: no `fsign` reaches this graph (the
         * GLSL front end's `sign` is a select) */
        if self.nodes[mul as usize].src[..2].iter().any(|s| matches!(s, Val::Const(_))) {
            return None;
        }
        Some([outer, inner, mul])
    }

    /// `is_only_used_by_fadd` (nir_search_helpers.h:594-613): every use an
    /// fadd, or an fneg whose own uses are.
    pub(in super::super) fn only_used_by_fadd(&self, id: u16) -> bool {
        self.uses(id).all(|(u, _)| match self.nodes[u as usize].kind {
            Kind::Alu(Alu::Fadd) => true,
            Kind::Alu(Alu::Fneg) => self.only_used_by_fadd(u),
            _ => false,
        })
    }

    /// A node inserted into the order before position `k`; its id.
    pub(in super::super) fn insert_before(&mut self, k: usize, nd: NirNode) -> Result<u16, MaliError> {
        if self.n >= MAX_NODES {
            return Err({ std::eprintln!("CFTRACE TooManyValues {}:{}", file!(), line!()); MaliError::TooManyValues });
        }
        let id = self.n as u16;
        self.nodes[self.n] = nd;
        self.block[self.n] = self.block[self.order[k] as usize];
        self.n += 1;
        self.order.copy_within(k..self.len, k + 1);
        self.order[k] = id;
        self.len += 1;
        Ok(id)
    }

    pub(super) fn live_in_order(&self, id: u16) -> bool {
        self.order[..self.len].contains(&id)
    }
}
