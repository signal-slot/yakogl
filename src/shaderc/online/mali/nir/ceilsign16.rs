// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ceil at 16 bits ([`vs_ceil16`]).

use super::*;

/// Where a lane of the operand stands once it is narrowed: the 16-bit
/// node it is a lane of (`key`: an attribute load and its pair's low lane,
/// or the fp16 node itself), its lane there and the node's width.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Slot {
    key: (bool, u16, u8),
    lane: u8,
    width: u8,
}

/// The operand's lanes as the 16-bit operations read them: each a lone
/// lane (None) or, with its partner, the lanes of one two-lane value
/// (`Some((other, swapped))`: `swapped` when this result lane and the
/// other read the value's lanes 1 and 0).
type Units = [Option<(usize, bool)>; 4];

/// The lane shapes that have a Mesa reference
/// (deqp_c1_vceil_{lowp,mediump}_{float,vec2,vec3,vec4}: dEQP's
/// `in0 = a_in0.z`, `.wy`, `.zxy`, `.yzwx`): one lane; two lanes narrowed
/// alone; a lane alone then a two-lane value's lanes 0 and 1; a value's
/// lanes 1 and 0 at the ends around another's 0 and 1. None for any
/// other, which keeps its walk.
fn units(sl: &[Slot]) -> Option<Units> {
    let lone = |i: usize| sl[i].width == 1 && (0..sl.len()).all(|j| j == i || sl[j].key != sl[i].key);
    let pair = |i: usize, j: usize| sl[i].key == sl[j].key && sl[i].width == 2 && sl[i].lane == 0 && sl[j].lane == 1;
    match sl.len() {
        1 if lone(0) => Some([None; 4]),
        2 if lone(0) && lone(1) => Some([None; 4]),
        3 if lone(0) && pair(1, 2) => Some([None, Some((2, false)), Some((1, false)), None]),
        4 if pair(3, 0) && pair(1, 2) && sl[0].key != sl[1].key => {
            Some([Some((3, true)), Some((2, false)), Some((1, false)), Some((0, true))])
        }
        _ => None,
    }
}

/// A mediump or lowp `ceil` whose operand [`vs_abs16`] takes (dEQP's
/// `shaders.operator.common_functions.ceil.{lowp,mediump}_*_vertex`),
/// built at 16 bits as Mesa's NIR holds it; false, and nothing built, for
/// one that is not, one a local's assignment does not read alone, or one
/// whose lanes have no reference ([`units`]).
///
/// The attribute's lanes are narrowed in lane order as [`vs_ffract16`]'s
/// (an aligned pair read whole one `V2F32_TO_V2F16`, a lane alone an
/// `FADD.f32 r.h0`). `nir_lower_alu_width` cuts the operation into its
/// lanes and `nir_opt_vectorize` joins the two of one two-lane value,
/// under a swizzle where the result reads them the other way round
/// (`FROUND.v2f16.rtp r0, r0^.h10` of `ceil(a_in0.yzwx)`'s lanes 0 and 3).
/// Each unit is one `FROUND.v2f16.rtp`, the joined pairs first.
pub(super) fn vs_ceil16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    id: u32,
    out: &mut [Val; 4],
) -> Result<bool, MaliError> {
    let u = Val::Undef;
    if vs_class_of(vs, m, ValueId(id))? != Prec::Medium || !vs_abs16(vs, m, w, s, width)? {
        return Ok(false);
    }
    /* the value a local's assignment alone reads (`res = ceil(in0)`), as
     * every reference has it; any other reader keeps its walk */
    let mut readers = 0;
    let mut stored = true;
    for op in m.instrs.iter() {
        let store = matches!(op, IrOp::StoreLocal { .. });
        op.for_each_src(|x| {
            if x.val == ValueId(id) {
                readers += 1;
                stored &= store;
            }
        });
    }
    if readers == 0 || !stored {
        return Ok(false);
    }
    let narrow = medium_src(vs, m, s[0])?;
    /* a float's operation is its lane in every lane of the walk */
    let splat = width > 1 && (1..width).all(|i| lane(w, s[0], i) == lane(w, s[0], 0));
    let wd = if splat { 1 } else { vs_width16(w, s, 1, width) };
    let mut x = [u; 4];
    let mut read = [0u8; MAX_NODES];
    for (i, xi) in x.iter_mut().enumerate().take(wd) {
        *xi = vs_lane16(vs, lane(w, s[0], i), narrow).ok_or(MaliError::Defect(Defect::IrIndex))?;
        match *xi {
            v if vs_is_f16(vs, v) => {}
            Val::Lane(n, c) if matches!(vs.nodes[n as usize].kind, Kind::Input { .. }) => read[n as usize] |= 1 << c,
            _ => return Ok(false),
        }
    }
    let mut sl = [Slot { key: (false, 0, 0), lane: 0, width: 0 }; 4];
    for i in 0..wd {
        let Val::Lane(n, c) = x[i] else { return Ok(false) };
        sl[i] = if vs_is_f16(vs, x[i]) {
            Slot { key: (false, n, 0), lane: c, width: vs.nodes[n as usize].width }
        } else if read[n as usize] >> (c & !1) & 3 == 3 {
            Slot { key: (true, n, c & !1), lane: c & 1, width: 2 }
        } else {
            Slot { key: (true, n, c), lane: 0, width: 1 }
        };
    }
    let Some(un) = units(&sl[..wd]) else { return Ok(false) };
    /* the narrowings, the attribute's lanes in lane order */
    let mut inputs = [0u16; 4];
    let mut ni = 0;
    for &v in &x[..wd] {
        if let Val::Lane(n, _) = v {
            if !vs_is_f16(vs, v) && !inputs[..ni].contains(&n) {
                inputs[ni] = n;
                ni += 1;
            }
        }
    }
    let mut narrowed = [[u; 4]; 4];
    for (k, &n) in inputs[..ni].iter().enumerate() {
        for lo in (0..4u8).step_by(2) {
            let pair = read[n as usize] >> lo & 3;
            if pair == 3 {
                narrowed[k][lo as usize] = vs_narrow_input(vs, n, lo)?;
                narrowed[k][lo as usize + 1] = vs_narrow_input(vs, n, lo + 1)?;
                continue;
            }
            for c in lo..lo + 2 {
                if pair >> (c - lo) & 1 != 0 {
                    /* a float's lane is narrowed alone, its load cut at it */
                    let cut = if wd == 1 { SCALAR_F2F16 } else { u };
                    narrowed[k][c as usize] = Val::Lane(vs_node16w(vs, Alu::F2f16, [Val::Lane(n, c), u, cut], 1)?, 0);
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
    /* the units in lane order, a joined pair at its first lane; the joined
     * pairs first, then the lone lanes */
    let first = |i: usize| un[i].is_none_or(|(j, _)| i < j);
    for two in [true, false] {
        for i in (0..wd).filter(|&i| first(i) && un[i].is_some() == two) {
            match un[i] {
                Some((j, swapped)) => {
                    /* the two-lane value itself, or its `vec2` the other way
                     * round (read as the value under `.h10`) */
                    let v = if swapped { Val::Lane(vs_node16w(vs, Alu::Vec2, [x[i], x[j], u], 2)?, 0) } else { x[i] };
                    let n = vs_node16w(vs, Alu::Fceil, [v, u, u], 2)?;
                    out[i] = Val::Lane(n, 0);
                    out[j] = Val::Lane(n, 1);
                }
                None => out[i] = Val::Lane(vs_node16w(vs, Alu::Fceil, [x[i], u, u], 1)?, 0),
            }
        }
    }
    if splat {
        *out = [out[0]; 4];
    }
    Ok(true)
}
