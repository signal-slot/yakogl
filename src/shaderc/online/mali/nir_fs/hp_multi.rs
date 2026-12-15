// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Several look-ups at a highp varying's fp32 coordinates in a mediump
//! shader, beside a colour of fp16 arithmetic (bump fs 77c5,
//! docs/notes/mali-tex-multi.md section 6).

use super::*;

/// One fp32 lane of a highp computed coordinate ([`hp_multi`]): the
/// varying's (location, component) and the constant added to it, None
/// for the loaded word itself (`+ 0.0` folded: NIR's 32-bit vectors are
/// scalars by then, `bi_vectorize_filter`, and the scalar `fadd(a, 0.0)`
/// folds, nir_opt_algebraic.py).
pub(super) fn hp_coord_lane(f: &Fs<'_>, v: Val) -> Option<(u8, u8, Option<u32>)> {
    if f.hp_lane(v) {
        let (loc, c) = f.input_lane(v)?;
        return Some((loc, c, None));
    }
    let Val::Lane(n, _) = v else { return None };
    let nd = f.nir.nodes[n as usize];
    if nd.kind != Kind::Alu(Alu::Fadd) || nd.bits != 32 || nd.width != 1 {
        return None;
    }
    let (x, k) = match (nd.src[0], nd.src[1]) {
        (x, Val::Const(k)) if f.hp_lane(x) => (x, k),
        (Val::Const(k), x) if f.hp_lane(x) => (x, k),
        _ => return None,
    };
    let (loc, c) = f.input_lane(x)?;
    Some((loc, c, (k != 0 && k != F32_NEG_ZERO).then_some(k)))
}

/// The mediump shader `f` is bump fs 77c5's form (docs/notes/mali-tex-multi
/// .md section 6.3): several plain 2D look-ups, every computed coordinate
/// a highp varying's fp32 lanes, each the loaded word or its sum with a
/// constant (section 5, gm2_hpmulti_1, _2), in straight-line code. Its
/// look-ups need nothing [`multi16`] adds for fp16 coordinates; its
/// colour is the lone-look-up route's fp16 arithmetic ([`select`]), each
/// look-up's `FADD_IMM.f32` lanes made at the look-up.
pub fn hp_multi(f: &Fs<'_>) -> bool {
    let plain = |t: &TexLookup| {
        t.cube.is_none() && !t.array && !t.d3 && !t.fetch && !t.shadow && !t.zero && !t.proj && t.bias == Val::Undef
    };
    let hp = |t: &TexLookup| {
        let nd = f.nir.nodes[t.node as usize];
        nd.src[..2].iter().all(|&v| hp_coord_lane(f, v).is_some())
    };
    /* a colour that reads another varying beside the texels (77c5's
     * normal, tangent and bitangent); one of texels and constants alone
     * keeps [`multi16`]'s route, where gm2_hpmulti_2's two differences are
     * each one lane (`FADD.v2f16 r3, r3^.h00, r2.neg.h00`), which the
     * pairs here would make one operation of two look-ups' texels */
    let other = f.nir.order[..f.nir.len].iter().any(|&n| {
        let nd = f.nir.nodes[n as usize];
        matches!(nd.kind, Kind::Alu(_)) && nd.src[..nd.arity()].iter().any(|&s| f.varying_lane(s) && !f.hp_lane(s))
    });
    /* one texture: several have no reference here (section 6.4) */
    let first = f.live_look_ups().next().map(|(_, t)| t.sampler);
    !f.prec.highp
        && other
        && f.live_look_ups().all(|(_, t)| Some(t.sampler) == first)
        && f.live_look_ups().count() > 1
        && f.live_look_ups().any(|(_, t)| t.coord == TexCoord::Computed)
        && f.live_look_ups().all(|(_, t)| plain(t) && (t.coord != TexCoord::Computed || hp(t)))
        && f.nir.nifs == 0
        && f.nir.nloops == 0
        && f.discards == 0
}

/// The staging words of [`hp_multi`]'s computed look-up `t`: each lane the
/// load's word, or `FADD_IMM.f32` of it and its constant (gm2_hpmulti_1:
/// `FADD_IMM.f32 r0, r0, #0x3E800000`, then `TEX_SINGLE ... @r0:r1`).
pub(super) fn hp_staging(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    t: &TexLookup,
    lv: &Leaves,
    rows: &mut u128,
) -> Result<[Src; 2], MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    let nd = f.nir.nodes[t.node as usize];
    let mut s = [Src::NULL; 2];
    for (x, &v) in s.iter_mut().zip(&nd.src[..2]) {
        let (loc, c, k) = hp_coord_lane(f, v).ok_or(defect)?;
        let (j, l) = index(f, loc, c)?;
        let w = Src::ssa(lv.raw[j as usize][l as usize & 3].ok_or(defect)?);
        *x = match k {
            None => w,
            Some(k) => {
                let r = Row { op: Alu::Fadd, bits: 32, width: 1 };
                Src::ssa(row(p, rows, r, &[w, Src::of(Idx::Const(k))])?)
            }
        };
    }
    Ok(s)
}
