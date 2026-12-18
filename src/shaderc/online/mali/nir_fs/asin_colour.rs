// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The colour of a mediump fragment shader's `asin` and `acos` (plan #494,
//! contracts F-ASINPAIR and F-ASIN of contracts-c1-rest;
//! `tests/mali_c1_fasincolour.rs`).
//!
//! [`asincos`] builds Mesa's `build_asin` whole at fp32 and narrows each
//! result lane (`f2f16`) where the mediump `color` takes it. Mesa's program
//! for that colour is a highp shader's: the fp32 rows, each lane narrowed
//! alone (`FADD.f32 rN.h0, rM^, 0x0.neg`), then the words `MKVEC.v2i16` of
//! two narrowed lanes or of a lane and a constant, `U16_TO_U32` of a lane
//! beside 0.0 (deqp_c1_fasincolour_*, deqp_asincos_*, deqp_fsarx_g_acos_vec2,
//! deqp_arith_op_angle_*_fs_mediump: no `V2F32_TO_V2F16` in any of them).
//! That is [`select_highp`]'s colour of narrowed lanes, the route of
//! [`int_colour16`]; the pair graph ([`select`]) has no fp32 rows to build
//! the expansion and refused its words (`vectorise`'s and `lane_tree`'s last
//! arms, ColourForm).
//!
//! These places read the expansion apart from other shapes:
//!
//! - [`asin_colour16`]: the colour is such lanes and constants, so the
//!   shader takes [`int_colour16`]'s route.
//! - [`expansion_end`]: the front end's last `bcsel` of `asin` is not
//!   GLSL's `?:` temporary (`order`'s `ternaries`), which ast_to_hir emits
//!   before the statement: the expansion stands where `res = asin(in0)`
//!   does, after the varying's load (deqp_arith_op_angle_asin_fs_mediump's
//!   `LD_VAR_BUF_IMM.f32` first).
//! - [`kept_lanes`]: the link keeps the lanes the expansion reads of a
//!   mediump varying (`highp float in0 = v_in0.z`, Mesa's `LD_VAR_BUF_IMM.f32
//!   @r0` of one lane), every lane when the argument is a swizzle of two or
//!   more (`v_in0.wy`, `.zxy`, `.yzwx`: `.v4` loads), as [`kept_whole`]'s
//!   vector conversion through a swizzle does.
//! - [`hp_root`]: `asin`'s last select over a highp varying is the
//!   varying's fp32 island ([`Fs::hp32`]), as `acos`'s last `ffma` is, so a
//!   highp local holding its narrowed value is the island's (the walk's
//!   `highp_locals_copy`, which item fix-c1-fmixprec lets through for such
//!   a local; until it lands, `asin` of a highp argument stays refused
//!   there as MixedPrecision).

use super::*;

/// `v` is the last node of one lane of [`asincos`]'s expansion: `asin`'s
/// `bcsel(|x| < 0.21502245, series, poly)` or `acos`'s `ffma(-sign(x),
/// poly, pi/2)`.
fn root(f: &Fs<'_>, v: Val) -> bool {
    match f.alu_of(v) {
        Some((Alu::Bcsel, [c, ..])) => matches!(f.alu_of(c),
            Some((Alu::Fcmp(Cmpf::Lt), [a, Val::Const(CUT), _])) if matches!(f.alu_of(a), Some((Alu::Fabs, _)))),
        Some((Alu::Ffma, [n, _, Val::Const(HALF_PI)])) => {
            let Some((Alu::Fneg, [s, ..])) = f.alu_of(n) else { return false };
            matches!(f.alu_of(s), Some((Alu::Fadd, [p, q, _]))
                if matches!(f.alu_of(p), Some((Alu::B2f, _))) && matches!(f.alu_of(q), Some((Alu::Fneg, _))))
        }
        _ => false,
    }
}

/// `v` is `asin`'s last select ([`root`]) over the highp varying's island
/// ([`Fs::hp32`]): its value is the island's, fp32 until a mediump
/// variable takes it, as `acos`'s last `ffma` is (`highp float res =
/// asin(in0)` of a highp `in0`, deqp_arith_op_angle_asin_fs_highp: the
/// expansion at fp32, then `FADD.f32 r0.h0, r0^, 0x0.neg` where `color`
/// takes it).
pub(in super::super) fn hp_root(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    match f.alu_of(v) {
        Some((Alu::Bcsel, [_, a, b])) if !f.prec.highp && depth < 24 && root(f, v) => {
            f.hp32(a, depth + 1) || f.hp32(b, depth + 1)
        }
        _ => false,
    }
}

/// `v` is a narrowed lane of the expansion: its `f2f16` alone.
fn narrowed_root(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src }
        if root(f, src[0]))
}

/// The mediump shader `f`'s colour is lanes of [`asincos`]'s expansions,
/// each narrowed alone, and constants, and its live nodes are those
/// expansions on varyings' fp32 words: [`int_colour16`]'s route
/// ([`select_highp`]), Mesa's program for it.
pub(in super::super) fn asin_colour16(f: &Fs<'_>) -> bool {
    if f.prec.highp || f.nlook != 0 || f.discards != 0 || f.nir.nifs != 0 || f.nir.nloops != 0 {
        return false;
    }
    let Some(c) = f.colour else { return false };
    if !c.iter().all(|&v| matches!(v, Val::Const(_)) || narrowed_root(f, v)) || !c.iter().any(|&v| narrowed_root(f, v))
    {
        return false;
    }
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    (0..f.nir.n).filter(|&k| live(k)).all(|k| match f.nir.nodes[k] {
        NirNode { kind: Kind::Preload { .. } | Kind::Uniform { .. }, .. } => true,
        NirNode { kind: Kind::Input { loc, .. }, bits: 32, .. } => (loc as usize) < MAX_VARYINGS,
        NirNode { kind: Kind::Alu(op), bits: 32, width: 1, .. } => matches!(
            op,
            Alu::Fabs
                | Alu::Ffma
                | Alu::Fneg
                | Alu::Fadd
                | Alu::Fmul
                | Alu::Frsq
                | Alu::Frcp
                | Alu::Fcmp(Cmpf::Lt)
                | Alu::B2f
                | Alu::Bcsel
        ),
        NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src } => root(f, src[0]),
        _ => false,
    })
}

/// IR instruction `i` is the last of an `asin` or `acos` expansion
/// ([`asincos`]'s), not a `?:` of the program.
pub(in super::super) fn expansion_end(m: &Module<'_>, i: usize) -> bool {
    expansion(m, ir::ValueId(i as u32)).is_some()
}

/// The lanes the link keeps of varying input node `node` when its only
/// readers are [`asincos`]'s expansions: `Some(true)` (every lane) when
/// they read two or more of its lanes, `Some(false)` (the lanes read) for
/// one; `None` when another node reads it, or none does.
pub(in super::super) fn kept_lanes(f: &Fs<'_>, m: &Module<'_>, node: u16) -> Option<bool> {
    let mut lanes = 0u8;
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        let arity = match nd.kind {
            Kind::Alu(op) => op.arity(),
            Kind::Phi => 2,
            Kind::Tex => 3,
            _ => continue,
        };
        let mut reads = 0u8;
        for s in &nd.src[..arity] {
            if let Val::Lane(n, c) = *s {
                if n == node {
                    reads |= 1 << (c & 3);
                }
            }
        }
        if reads == 0 {
            continue;
        }
        let at = f.origin[id as usize] as usize;
        if nd.bits != 32 || !expansion_end(m, at) {
            return None;
        }
        lanes |= reads;
    }
    (lanes != 0).then_some(lanes.count_ones() > 1)
}
