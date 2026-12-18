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
//! Not lowered here, refused as before: two fp16 arms (a mediump or lowp
//! float's `MUX.v2i16` on the mask's half) and two boolean arms (`MUX.v2i16`
//! of masks, then the colour's `b2f`).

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

/// A [`select`] beside a look-up, a branch, a loop or a discard has no
/// reference on any route: refused as the walk's `Bcsel` arm refused it
/// ([`MaliError::Arithmetic`]).
pub fn fselect_alone(f: &Fs<'_>) -> Result<(), MaliError> {
    if reads_select(f) && !fselect_ints(f) {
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
