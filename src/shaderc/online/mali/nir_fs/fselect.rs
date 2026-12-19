// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump fragment shader's `?:` of two computed 32-bit arms on an fp16
//! compare's mask (plan #494, tipmeasure-c1's contract F-SELECT): dEQP's
//! `res = in0 ? in1 : in2` of `bool in0 = (v_in0.z > 0.0)` over integers
//! (`int(v_in1.x)`, `ivec4(v_in1.wzyx)`) or over a highp varying's lanes.
//!
//! Mesa keeps integers and a highp varying's lanes at 32 bits in a mediump
//! shader, so `nir_opt_peephole_select`'s `bcsel` is 32 bits wide and
//! `pan_nir_lower_bool_to_bitsize` widens the compare's 16-bit mask for it
//! once: the varying's lane narrowed alone (`FADD.f32 r0.h0, r2^,
//! 0x0.neg`), `FCMP_OR.v2f16.lt.m1`, `S16_TO_S32`, then per lane the two
//! arms and `CSEL.u32.eq`, the result narrowed where the mediump `color`
//! takes it (deqp_c1_fselect_ivec4_mp: `F32_TO_S32.rtz` twice, `CSEL.u32.eq
//! r1, r0, 0x0, r2^, r1^`, then `S32_TO_F32`, `FADD.f32 r1.h0`;
//! deqp_c1_fselect_vec4_hp: `CSEL.u32.eq r1, r0, 0x0, r6^, r5^` of the
//! loads' words). The program is a highp shader's ([`select_highp`]), as a
//! colour of integers' floats is ([`int_colour16`]).
//!
//! Two fp16 arms (a mediump or lowp float's lanes as loaded) are a 16-bit
//! select on the compare's own mask ([`select16`]): Mesa's `MUX.v2i16` per
//! lane over the lanes `nir_lower_mediump_io` converts, on a route of its
//! own ([`fselect16`], [`fselect16_order`]).
//!
//! Two boolean arms (compare masks) are a 16-bit select of masks, itself a
//! mask ([`Fs::mask16`], [`select_bool`]): Mesa's `MUX.v2i16` of the arms'
//! masks on the condition's, then the colour's `b2f` on [`bool_colour`]'s
//! route, two lanes of a `bvec` one select ([`vectorize16`]).

use super::*;

/// `v` is a lane of a varying as loaded, no operation on it.
fn raw_lane(f: &Fs<'_>, v: Val) -> bool {
    f.alu_of(v).is_none() && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
}

/// The fp16 compare `c` of a constant and a mediump varying's lane as
/// loaded (`v_in0.z > 0.0`, the walk's `flt(0.0, v)`): its operator and
/// operands.
fn lane_compare(f: &Fs<'_>, c: Val) -> Option<(Alu, [Val; 2])> {
    if !f.mask16(c) {
        return None;
    }
    let (op @ Alu::Fcmp(_), [p, q, _]) = f.alu_of(c)? else { return None };
    let lane = |v: Val| raw_lane(f, v) && !f.hp_lane(v);
    let konst = |v: Val| matches!(v, Val::Const(_));
    ((konst(p) && lane(q)) || (lane(p) && konst(q))).then_some((op, [p, q]))
}

/// `v` is a mediump varying's lane as loaded or, once the route converted
/// the lanes ([`convert_inputs16`]), its conversion (`f2f16` of one lane
/// or of two, `V2F32_TO_V2F16`).
fn loaded16(f: &Fs<'_>, v: Val) -> bool {
    let lane = |v: Val| raw_lane(f, v) && !f.hp_lane(v);
    match v {
        Val::Lane(n, c) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width, src } => c < width && lane(src[c as usize & 3]),
            _ => lane(v),
        },
        _ => false,
    }
}

/// One lane of `c ? y : z` on such a compare ([`lane_compare`]) with both
/// arms 32 bits wide: two integers converted from varying lanes as loaded
/// (`f2i32`), or two lanes of highp varyings as loaded. None for any other
/// select (the caller's refusal stands).
///
/// The mask is made again for the select, over the lane narrowed alone
/// (`f2fmp`, lower_precision's conversion at the compare; the walk's
/// compare reads the lane as the pair graph converts it, and is left
/// dead), then widened once for every lane (`nir_opt_cse`).
pub(super) fn select(f: &mut Fs<'_>, c: Val, y: Val, z: Val, at: usize) -> Result<Option<Val>, MaliError> {
    let u = Val::Undef;
    let Some((op, mut s)) = lane_compare(f, c) else { return Ok(None) };
    let int = |f: &Fs<'_>, v: Val| matches!(f.alu_of(v), Some((Alu::F2i, [l, ..])) if raw_lane(f, l));
    let hp = |f: &Fs<'_>, v: Val| f.alu_of(v).is_none() && f.hp_lane(v);
    let ints = int(f, y) && int(f, z);
    let hps = hp(f, y) && hp(f, z);
    /* two fp16 arms: the walk's 16-bit select on the compare's own mask
     * ([`select16`]) */
    if loaded16(f, y) && loaded16(f, z) {
        return Ok(Some(f.node(Alu::Bcsel, [c, y, z], at)?));
    }
    /* two boolean arms: a 16-bit select of masks, itself a mask */
    if f.mask16(y) && f.mask16(z) {
        return Ok(Some(f.node(Alu::Bcsel, [c, y, z], at)?));
    }
    if !ints && !hps {
        return Ok(None);
    }
    for x in s.iter_mut() {
        if !matches!(*x, Val::Const(_)) {
            *x = f.node(Alu::F2f16, [*x, u, u], at)?;
        }
    }
    let mask = f.node(op, [s[0], s[1], u], at)?;
    let wide = f.int32(Alu::I2i32, [mask, u, u], at)?;
    let r = f.int32(Alu::Bcsel, [wide, y, z], at)?;
    /* the widened mask is marked as this select's ([`fselect_ints`]); a
     * select of a highp varying's lanes is a value of the varying's fp32
     * island ([`Fs::hp32`]), narrowed where a mediump variable takes it */
    for (v, marked) in [(wide, true), (r, hps)] {
        if let (Val::Lane(n, _), true) = (v, marked) {
            f.int_hi[n as usize / 64] |= 1 << (n % 64);
        }
    }
    Ok(Some(r))
}

/// The shader `f` reads a [`select`]: a live 32-bit `bcsel` on a widened
/// mask [`select`] marked.
fn reads_select(f: &Fs<'_>) -> bool {
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    let marked = |v: Val| match (v, f.alu_of(v)) {
        (Val::Lane(n, _), Some((Alu::I2i32, _))) => f.int_hi[n as usize / 64] >> (n % 64) & 1 != 0,
        _ => false,
    };
    (0..f.nir.n).any(|k| {
        live(k)
            && matches!(f.nir.nodes[k], NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 32, width: 1, src }
                if marked(src[0]))
    })
}

/// The mediump shader `f` reads a [`select`] and has no look-up, branch,
/// loop or discard: its program is a highp shader's ([`select_highp`]),
/// ordered as a colour of integers' floats ([`int_colour16`]: the compares
/// moved to their first user, the `vec2`s of narrowed halves right before
/// the `FMA.v2f16` that reads them).
pub fn fselect_ints(f: &Fs<'_>) -> bool {
    !f.prec.highp && f.nlook == 0 && f.discards == 0 && f.nir.nifs == 0 && f.nir.nloops == 0 && reads_select(f)
}

/// `v` is a 16-bit select [`select`] made: `c ? y : z` of two mediump
/// varying lanes ([`loaded16`]) on an fp16 compare of one such lane and a
/// constant. Mesa's mediump `bcsel` reads the lanes `nir_lower_mediump_io`
/// converts, a `MUX.v2i16 else, then, mask.h00` per lane on the compare's
/// 16-bit mask (deqp_c1_fselect_vec4_mp: `MUX.v2i16 r5, r2.h00, r1.h11,
/// r4.h00`); the lanes do not pair (each select's arms are halves of
/// different words), the colour's arithmetic on them does.
pub(super) fn select16(f: &Fs<'_>, v: Val) -> bool {
    let compare = |c: Val| {
        f.mask16(c)
            && matches!(f.alu_of(c), Some((Alu::Fcmp(_), [p, q, _]))
                if matches!((p, q), (Val::Const(_), x) | (x, Val::Const(_)) if loaded16(f, x)))
    };
    matches!(v, Val::Lane(n, 0) if matches!(f.nir.nodes[n as usize],
        NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, width: 1, src: [c, y, z] }
            if compare(c) && loaded16(f, y) && loaded16(f, z)))
}

/// `v` is a 16-bit select of two masks ([`Fs::mask16`]) on such a compare
/// as [`select16`]'s: dEQP's `res = in0 ? in1 : in2` of `bool`s and
/// `bvec`s, a `MUX.v2i16 else, then, mask.h00` of the arms' compare masks
/// (deqp_arith_op_selection_select_fs_none: `MUX.v2i16 r0, r1^.h00,
/// r0^.h00, r2^.h00`), the colour's `b2f` of it the `MUX.v2i16 0x0,
/// 0x3C000000.h11, m` of [`bool_colour`]'s route.
pub(super) fn select_bool(f: &Fs<'_>, v: Val) -> bool {
    let compare = |c: Val| {
        f.mask16(c)
            && matches!(f.alu_of(c), Some((Alu::Fcmp(_), [p, q, _]))
                if matches!((p, q), (Val::Const(_), x) | (x, Val::Const(_)) if loaded16(f, x)))
    };
    /* an arm's mask, or its lane once the pairing made two compares one
     * (`FCMP_OR.v2f16`, [`vectorize16`]) */
    let mask = |v: Val| {
        f.mask16(v)
            || matches!(v, Val::Lane(n, c) if matches!(f.nir.nodes[n as usize],
                NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, width: 2, .. }) && c < 2)
    };
    matches!(v, Val::Lane(n, 0) if matches!(f.nir.nodes[n as usize],
        NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, width: 1, src: [c, y, z] }
            if compare(c) && mask(y) && mask(z)))
}

/// The mediump shader `f` reads a [`select_bool`]: on [`bool_colour`]'s
/// route the two runs of `nir_opt_move` move the `vec2`s of its arms'
/// masks as copies ([`nir::move_compares`]). Asked before the pairing
/// ([`vectorize16`]), which makes two lanes' selects one.
pub fn fselect_bools(f: &Fs<'_>) -> bool {
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    !f.prec.highp && (0..f.nir.n).any(|k| live(k) && select_bool(f, Val::Lane(k as u16, 0)))
}

/// A live [`select16`].
fn reads_select16(f: &Fs<'_>) -> bool {
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    (0..f.nir.n).any(|k| live(k) && select16(f, Val::Lane(k as u16, 0)))
}

/// The mediump shader `f` reads a [`select16`] and has no look-up, branch,
/// loop or discard: the route of converted varying lanes (mod.rs), a
/// highp shader's program ([`select_highp`]) over the lanes
/// `nir_lower_mediump_io` converts, the colour's arithmetic two-lane fp16
/// operations on `vec2`s of the selects and constants ([`Fs::narrowed`],
/// [`Fs::alu16`]), each `vec2` right before the `FMA.v2f16` that reads it
/// (deqp_c1_fselect_vec2_mp: `MKVEC.v2i16 r1, 0x0.h0, r2^.h0`, its
/// `FMA.v2f16`, then the second pair's), the loads in the order of
/// [`fselect16_order`]. A [`select16`] beside a look-up, branch, loop or
/// discard stays refused ([`fselect_alone`]).
pub fn fselect16(f: &Fs<'_>) -> bool {
    !f.prec.highp && f.nlook == 0 && f.discards == 0 && f.nir.nifs == 0 && f.nir.nloops == 0 && reads_select16(f)
}

/// The varying loads of a [`fselect16`] shader as Mesa orders them, once
/// its lanes are converted ([`convert_inputs16`]): the mediump varyings'
/// loads are 16-bit (`nir_lower_mediump_io`), the compare's lane among
/// them, so the compare's load is no instruction of its own statement
/// (`bool in0 = (v_in0.z > 0.0)`) but follows the compare, which
/// `nir_opt_move` (`nir_move_comparisons`) puts right before its first
/// select; `nir_move_load_input` then puts the load right before the
/// compare. The arms' loads keep their statements' places. So the
/// compare's operand, the lane's conversion, stands where the first select
/// reading the compare does, and [`move_loads`] moves its load there
/// (deqp_c1_fselect_vec2_mp: the loads of `v_in1` (index 0x10) and `v_in2`
/// (0x20), then `v_in0` (0x0), its `FADD.f32 r3.h0`, the `FCMP_OR.v2f16`).
pub fn fselect16_order(f: &mut Fs<'_>) {
    let key = |f: &Fs<'_>, n: usize| f.keys[f.origin[n] as usize];
    let sel = |f: &Fs<'_>, k: usize| select16(f, Val::Lane(k as u16, 0)) || select_bool(f, Val::Lane(k as u16, 0));
    for k in 0..f.nir.n {
        if !sel(f, k) {
            continue;
        }
        let Val::Lane(c, _) = f.nir.nodes[k].src[0] else { continue };
        /* the first select reading the compare */
        let first = (0..f.nir.n)
            .filter(|&j| sel(f, j) && f.nir.nodes[j].src[0] == Val::Lane(c, 0))
            .min_by_key(|&j| key(f, j))
            .unwrap_or(k);
        /* a `?:` of booleans: the compare too stands right before that
         * select, after the arms' compares, as the front end leaves it
         * (Mesa 26.2.1's NIR of deqp_arith_op_selection_select_fs_none
         * before the link's `nir_opt_move`: the `flt` of `v_in1.x`, of
         * `v_in2.y`, then of `v_in0.z`, then the `bcsel`); the two runs of
         * the pass ([`nir::move_compares`], [`nir::move_compares_late`])
         * then leave the else arm's compares, the condition's, the then
         * arm's (`FCMP_OR.v2f16` of `in2`, `in0`, `in1`) */
        if select_bool(f, Val::Lane(k as u16, 0)) {
            let len = f.nir.len;
            let at = |f: &Fs<'_>, n: usize| f.nir.order[..len].iter().position(|&o| o as usize == n);
            if let (Some(pc), Some(ps)) = (at(f, c as usize), at(f, first)) {
                if pc + 1 < ps {
                    f.nir.order.copy_within(pc + 1..ps, pc);
                    f.nir.order[ps - 1] = c;
                }
            }
        }
        let src = f.nir.nodes[c as usize].src;
        for v in src[..2].iter() {
            if let (Val::Lane(n, _), Some((Alu::F2f16, _))) = (*v, f.alu_of(*v)) {
                if key(f, n as usize) < key(f, first) {
                    f.origin[n as usize] = f.origin[first];
                }
            }
        }
    }
}

/// A [`select`] beside a look-up, a branch, a loop or a discard has no
/// reference on any route: refused as the walk's `Bcsel` arm refused it
/// ([`MaliError::Arithmetic`]).
pub fn fselect_alone(f: &Fs<'_>) -> Result<(), MaliError> {
    if (reads_select(f) && !fselect_ints(f)) || (reads_select16(f) && !fselect16(f)) {
        return Err(MaliError::Arithmetic);
    }
    Ok(())
}

/// The store of `?:` `s` to `local` under `write_mask` is the statement
/// `res = in0 ? in1 : in2` of dEQP's selection operator: the whole local
/// written, the condition a `bool` local read whole and each side a local
/// read whole. It is not a constructor's component assignment
/// ([`order_keys`]'s `conditional_tmp` rule, which a `write_mask` short of
/// four lanes otherwise takes it for): its select stands where the
/// statement does, after the loads of its sides (deqp_c1_fselect_ivec2_mp:
/// the three `LD_VAR_BUF_IMM`, then the compare and the selects). A select
/// the front end makes of other values (a dynamic index's ladder) keeps
/// the rule.
pub(super) fn whole_store(m: &Module<'_>, s: &[ir::Src; 3], local: ir::LocalId, write_mask: u8) -> bool {
    let read = |v: ir::ValueId| match m.def(v) {
        Some(&ir::Op::LoadLocal { local, index: None, .. }) => m.locals.get(local.0 as usize).map(|d| d.ty),
        _ => None,
    };
    let full = m.locals.get(local.0 as usize).map(|d| (1u8 << d.ty.comps.min(4)) - 1);
    full == Some(write_mask)
        && read(s[0].val) == Some(ir::Type::new(ir::ScalarType::Bool, 1))
        && read(s[1].val).is_some()
        && read(s[2].val).is_some()
}
