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
//! ffract at 16 bits ([`vs_ffract16`]).

use super::*;

/// A mediump `fract` whose operand [`vs_abs16`] takes, as Mesa's NIR holds
/// it (deqp_posvary_fract_{mediump,lowp}_{vec2,vec3}: `res = fract(in0)` of
/// a `mediump vec2 in0 = a_in0.wy` or `vec3 in0 = a_in0.zxy`):
/// `lower_ffract`'s `fadd(a, fneg(ffloor(a)))`
/// on the vector at 16 bits, `a` the attribute's narrowed lanes
/// ([`vs_narrow_input`]). `nir_lower_alu_width` cuts each operation into its
/// aligned lane pairs, a pair whose two lanes are not one two-lane value's
/// (`alu_is_swizzled_in_bounds`) into its lanes, the cut pair's results a
/// `vec2`; `nir_opt_vectorize` then joins two `ffloor`s of one two-lane
/// value's lanes 0 and 1 (`FROUND.v2f16.rtn r3, r0` of `vec3`'s x and y).
/// The `fadd` of a cut pair reads the `ffloor` pair's `vec2` lane by lane
/// (`FADD.v2f16 r1, r1^.h00, r2.neg.h00`, `r0^.h00, r2^.neg.h11`).
pub(super) fn vs_ffract16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let narrow = medium_src(vs, m, s[0])?;
    let wd = vs_width16(w, s, 1, width);
    let mut x = [u; 4];
    for (i, xi) in x.iter_mut().enumerate().take(wd) {
        *xi = match vs_lane16(vs, lane(w, s[0], i), narrow).ok_or(MaliError::Defect(Defect::IrIndex))? {
            /* a struct member's word: its own narrowing */
            Val::Lane(n, c)
                if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }) && !vs_is_f16(vs, Val::Lane(n, c)) =>
            {
                vs_narrow_uniform(vs, n, c)?
            }
            l => l,
        };
    }
    /* the attribute's lanes narrowed in lane order: an aligned pair both
     * lanes of which are read is one `V2F32_TO_V2F16`
     * ([`vs_narrow_input`]); a pair one lane of which is read is shrunk to
     * that lane (`nir_opt_shrink_vectors`, `FADD.f32 r0.h0, r1^, 0x0.neg`
     * of `a_in0.wy`'s y) */
    let mut read = [0u8; MAX_NODES];
    let mut inputs = [0u16; 4];
    let mut ni = 0;
    for &v in &x[..wd] {
        match v {
            Val::Lane(n, c) if !vs_is_f16(vs, v) => {
                if read[n as usize] == 0 {
                    inputs[ni] = n;
                    ni += 1;
                }
                read[n as usize] |= 1 << c;
            }
            v if vs_is_f16(vs, v) => {}
            _ => return Err(MaliError::Defect(Defect::IrIndex)),
        }
    }
    let mut narrowed = [[u; 4]; 4];
    for (k, &n) in inputs[..ni].iter().enumerate() {
        let mask = read[n as usize];
        for lo in (0..4u8).step_by(2) {
            let pair = mask >> lo & 3;
            if pair == 3 {
                narrowed[k][lo as usize] = vs_narrow_input(vs, n, lo)?;
                narrowed[k][lo as usize + 1] = vs_narrow_input(vs, n, lo + 1)?;
                continue;
            }
            for c in lo..lo + 2 {
                if pair >> (c - lo) & 1 != 0 {
                    let id = vs_node16w(vs, Alu::F2f16, [Val::Lane(n, c), u, u], 1)?;
                    narrowed[k][c as usize] = Val::Lane(id, 0);
                }
            }
        }
    }
    for xi in x[..wd].iter_mut() {
        if let Val::Lane(n, c) = *xi {
            if !vs_is_f16(vs, *xi) {
                let k = inputs[..ni].iter().position(|&i| i == n).ok_or(MaliError::Defect(Defect::IrIndex))?;
                *xi = narrowed[k][c as usize];
            }
        }
    }
    /* a pair of lanes is one two-lane value's lanes 0 and 1 */
    let whole = |vs: &Nir<'_>, p: Val, q: Val| matches!((p, q), (Val::Lane(a, 0), Val::Lane(b, 1)) if a == b && vs.nodes[a as usize].width == 2);
    /* the `ffloor`s: a whole pair one node, a cut pair's lanes alone; a
     * lane alone whose neighbour in its two-lane source is floored alone
     * too is joined with it (`nir_opt_vectorize`) */
    let mut fl = [u; 4];
    let mut cut = [false; 2];
    for k in (0..wd).step_by(2) {
        if k + 1 < wd && whole(vs, x[k], x[k + 1]) {
            let n = vs_node16w(vs, Alu::Ffloor, [x[k], u, u], 2)?;
            fl[k] = Val::Lane(n, 0);
            fl[k + 1] = Val::Lane(n, 1);
        } else {
            cut[k / 2] = k + 1 < wd;
            for i in k..(k + 2).min(wd) {
                fl[i] = u;
            }
        }
    }
    for i in 0..wd {
        if fl[i] != u {
            continue;
        }
        /* the lane's partner: lane 1 of the same two-lane value at another
         * lane of the vector, also cut */
        let partner = (0..wd).find(|&j| {
            j != i
                && fl[j] == u
                && matches!((x[i], x[j]), (Val::Lane(a, 0), Val::Lane(b, 1)) if a == b && vs.nodes[a as usize].width == 2)
        });
        match partner {
            Some(j) => {
                let n = vs_node16w(vs, Alu::Ffloor, [x[i], u, u], 2)?;
                fl[i] = Val::Lane(n, 0);
                fl[j] = Val::Lane(n, 1);
            }
            None => {
                let n = vs_node16w(vs, Alu::Ffloor, [x[i], u, u], 1)?;
                fl[i] = Val::Lane(n, 0);
            }
        }
    }
    /* the `fadd`s, pair by pair as the `ffloor`s were cut */
    for k in (0..wd).step_by(2) {
        if k + 1 < wd && !cut[k / 2] {
            let Val::Lane(f, _) = fl[k] else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let ng = vs_node16w(vs, Alu::Fneg, [Val::Lane(f, 0), u, u], 2)?;
            let n = vs_node16w(vs, Alu::Fadd, [x[k], Val::Lane(ng, 0), u], 2)?;
            out[k] = Val::Lane(n, 0);
            out[k + 1] = Val::Lane(n, 1);
        } else if k + 1 < wd {
            let v = vs_vec16(vs, fl[k], fl[k + 1])?;
            let Val::Lane(vn, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let ng = vs_node16w(vs, Alu::Fneg, [Val::Lane(vn, 0), u, u], 2)?;
            for i in 0..2 {
                let n = vs_node16w(vs, Alu::Fadd, [x[k + i], Val::Lane(ng, i as u8), u], 1)?;
                out[k + i] = Val::Lane(n, 0);
            }
        } else {
            let ng = vs_node16w(vs, Alu::Fneg, [fl[k], u, u], 1)?;
            let n = vs_node16w(vs, Alu::Fadd, [x[k], Val::Lane(ng, 0), u], 1)?;
            out[k] = Val::Lane(n, 0);
        }
    }
    Ok(())
}
