// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018-2022 Alyssa Rosenzweig, Collabora Ltd.
// SPDX-FileCopyrightText: 2026 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_mod_props.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_dce.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_cse.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_lower_swizzle.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_copy_prop.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_constant_fold.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_lower_mkvec_swz.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/compiler.h
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/valhall/va_optimize.c
// Upstream-Copyright: Copyright (C) 2018-2022 Alyssa Rosenzweig, Collabora Ltd., Copyright (C) 2026
//    Collabora Ltd. (bi_lower_mkvec_swz.c)
// Upstream-Copyright: Copyright (C) 2014 Valve Corporation (bi_opt_cse.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The BIR passes Mesa runs between selection and the Valhall lowering
//! (bifrost_compile.c `bi_compile_variant_nir`), in its order:
//!
//! * [`mod_prop_forward`]: an fneg or fabs is selected as the pseudo-op
//!   `FABSNEG` (`bi_emit_alu`, `bi_fabsneg_to`), folded into each user that
//!   takes the modifier;
//! * [`mod_prop_backward`]: an `FCLAMP` (an `fsat`) folds into its
//!   single-use producer's `.clamp`, and a compare whose one use is the
//!   `MUX` of a `b2f` takes the `.f1` result type;
//! * [`dce`] then removes the ones every user took;
//! * [`lower_opt_instructions`]: an `FABSNEG` left is `FADD x.mods, -0.0`,
//!   an `FCLAMP` left `FADD x, -0.0 .clamp`;
//! * [`lower_mkvec_swz`]: `MKVEC.v2i16 x, #0` is `U16_TO_U32 x`;
//! * [`lower_isel`] (`va_lower_isel`): an unswizzled `MUX` is a `CSEL`;
//! * [`fuse_add_imm`] (`va_optimize`): an FADD with a constant and a plain
//!   other source is `FADD_IMM`;
//! * [`fuse_cmp`] (`va_optimize_forward`): the OR of two compares is one
//!   compare with the other as its third source;
//! * [`cse`] and [`dce`] again after the constant lowering (fau.rs).
//!
//! The shader NIR path (docs/notes/mali-shader-nir.md, section 6.2) runs
//! four passes before these that the walks' selectors make unneeded
//! (`bifrost_compile.c:4443-4471`, the module `early`): `lower_swizzle`,
//! `copy_prop`, `constant_fold` (with `copy_prop` to a fixed point), and
//! [`cse`] with [`dce`] after the modifier propagation.
//!
//! Which source takes which modifier is the Bifrost opcode table's
//! (`bi_get_opcode_props`, generated from bifrost/ISA.xml, which Valhall
//! reads too), with `bi_takes_fabs`' and `bi_takes_fneg`'s exceptions.

use super::bir::{self, clamp, Idx, Ins, Op, Prog, ResultType, Src, Swz};
use super::MaliError;

/// `bi_get_opcode_props(op)->size` (bifrost_isa.py `typesize`: the last
/// two characters of the name, 32 when they are no number).
const fn size(op: Op) -> u8 {
    match op {
        Op::FaddV2f16
        | Op::FmaV2f16
        | Op::FmaxV2f16
        | Op::FminV2f16
        | Op::FabsnegV2f16
        | Op::FclampV2f16
        | Op::V2f32ToV2f16
        | Op::MkvecV2i16
        | Op::IaddV2u16
        | Op::LshiftAndV2i16
        | Op::LshiftOrV2i16
        | Op::LshiftXorV2i16
        | Op::MuxV2i16
        | Op::CselV2u16 { .. }
        | Op::V2u8ToV2u16
        | Op::FroundV2f16 { .. }
        | Op::FcmpOrV2f16 { .. }
        | Op::IcmpOrV2u16 { .. } => 16,
        Op::ShaddxS64 => 64,
        /* the shader NIR path's swizzles (`SWZ.v2i16`, `SWZ.v4i8`,
         * `MKVEC.v4i8`) */
        Op::SwzV2i16 => 16,
        Op::SwzV4i8 | Op::MkvecV4i8 | Op::LshiftOrV4i8 => 8,
        _ => 32,
    }
}

/// The `abs<s>` and `neg<s>` modifiers of the op's Bifrost entry
/// (bifrost/ISA.xml; the pseudo-ops' in IR_pseudo.xml:116-135), one bit
/// per source.
const fn mods(op: Op) -> (u8, u8) {
    match op {
        Op::FaddF32
        | Op::FaddV2f16
        | Op::FmaxF32
        | Op::FminF32
        | Op::FmaxV2f16
        | Op::FminV2f16
        | Op::V2f32ToV2f16
        | Op::FcmpOrF32 { .. }
        | Op::FcmpOrV2f16 { .. } => (0b11, 0b11),
        Op::FmaF32 => (0b111, 0b111),
        Op::FmaV2f16 => (0, 0b111),
        /* "`.abs` and `.neg` modifiers allowed on Valhall DISCARD"
         * (bi_opt_mod_props.c:122-127): the fused compare's modifiers
         * travel with its sources */
        Op::DiscardF32 { .. } => (0b11, 0b11),
        /* the cube transform's coordinates (valhall/ISA.xml:3158-3216:
         * `absneg` on each coordinate, none on the face index) */
        Op::Cubeface1 | Op::Cubeface2 => (0b111, 0b111),
        Op::CubeSsel | Op::CubeTsel => (0b11, 0b11),
        /* `bi_fexp_32`'s and `bi_lower_fsincos_32`'s scale (`abs0`, `neg0`
         * to `neg2`, bifrost/ISA.xml:1102-1191) and `bi_flog2_32`'s add
         * (`abs0`, `abs1`, `neg0`, `neg1`, :751-758): a highp `exp2(-x)`
         * reads the operand's negation in the scale (fsarith_fmods'
         * `FMA_RSCALE.f32 r7, r1.neg, ..`), a `log2(abs(x))` its absolute
         * value in the add (`FADD_LSCALE.f32 r6, 0x3F800000.neg, r3.abs`).
         * `FLOGD`, `FEXP`, `FREXPE` (`bi_takes_fneg`'s exception,
         * bi_opt_mod_props.c:50-63) and the tables take none */
        Op::FmaRscaleF32 => (0b1, 0b111),
        Op::FaddLscaleF32 => (0b11, 0b11),
        Op::FrcpF32
        | Op::FrsqF32
        | Op::FrcpF16
        | Op::FrsqF16
        | Op::FroundF32 { .. }
        | Op::FroundV2f16 { .. }
        | Op::FabsnegF32
        | Op::FabsnegV2f16 => (0b1, 0b1),
        /* `F32_TO_S32` (with either round mode) takes none: its Bifrost
         * entry has only `round` (bifrost/ISA.xml:3926-3947), and the
         * Valhall `CONVERT` group that gives its source `absneg`
         * (valhall/ISA.xml:1885-1902) is `unused`, which
         * `parse_instructions` (bifrost_isa.py) skips for bi_opcodes.c */
        _ => (0, 0),
    }
}

/// `bi_opcode_props[op].clamp` (the ops here whose entry has a clamp
/// modifier): what `bi_takes_clamp` reads for them. `V2F32_TO_V2F16`'s
/// entry has one (bi_opcodes.c: a blend shader's `fsat(f2f16(c))`).
const fn takes_clamp(op: Op) -> bool {
    matches!(
        op,
        Op::FaddF32
            | Op::FmaF32
            | Op::FminF32
            | Op::FmaxF32
            | Op::FaddV2f16
            | Op::FmaV2f16
            | Op::FmaxV2f16
            | Op::FminV2f16
            | Op::V2f32ToV2f16
    )
}

/// `bi_takes_fabs` (bi_opt_mod_props.c:22-46) on Valhall
/// (`bi_would_impact_abs` is false past arch 8; no op here clamps).
const fn takes_fabs(op: Op, s: usize) -> bool {
    match op {
        /* TODO in Mesa: "Needs both match or lower" */
        Op::V2f32ToV2f16 => false,
        _ => mods(op).0 & (1 << s) != 0,
    }
}

/// `bi_takes_fneg` (bi_opt_mod_props.c:48-63) for the ops here.
const fn takes_fneg(op: Op, s: usize) -> bool {
    mods(op).1 & (1 << s) != 0
}

/// `bi_is_fabsneg`: the pseudo-op of the user's size.
const fn is_fabsneg(op: Op, size: u8) -> bool {
    matches!((op, size), (Op::FabsnegF32, 32) | (Op::FabsnegV2f16, 16))
}

/// The half each lane of a 16-bit swizzle reads: (low lane, high lane),
/// `true` for the high half (`bi_half`: H00 | x << 1 | y).
const fn halves(s: Swz) -> (bool, bool) {
    match s {
        Swz::H00 => (false, false),
        Swz::H10 => (true, false),
        Swz::H11 => (true, true),
        /* a byte lane exists only after the constants' lowering, past
         * every composition: read as the identity (the other byte
         * swizzles only on the shader NIR path, which composes through
         * `swz_bytes`) */
        _ => (false, true),
    }
}

const fn swz_of(lo: bool, hi: bool) -> Swz {
    match (lo, hi) {
        (false, false) => Swz::H00,
        (false, true) => Swz::H01,
        (true, false) => Swz::H10,
        (true, true) => Swz::H11,
    }
}

/// `bi_compose_float_index`: `old` reads `repl`'s value through its own
/// modifiers and swizzle.
fn compose(old: Src, repl: Src) -> Src {
    let (al, ar) = halves(old.swz);
    let (bl, br) = halves(repl.swz);
    Src {
        /* abs(-x) is abs(x); otherwise the negations cancel */
        neg: old.neg ^ (repl.neg && !old.abs),
        abs: repl.abs | old.abs,
        swz: swz_of(if al { br } else { bl }, if ar { br } else { bl }),
        ..repl
    }
}

/// `bi_opt_mod_prop_forward` (bi_opt_mod_props.c:180-225): in program
/// order, a `DISCARD.b32` whose mask an `FCMP.f32` or `FCMP.v2f16` defines becomes
/// `DISCARD.f32` of the compare's two sources and condition
/// (`bi_fuse_discard_fcmp`, :111-134, "the only optimization DISCARD is
/// involved in", :190-198; the compare stays for `dce` to take when nothing
/// else reads it), and otherwise a source an `FABSNEG` of the user's size
/// defines reads the `FABSNEG`'s own source, with its modifiers composed,
/// when the user takes them. Before that, a conversion to fp32 of a small
/// integer widened to 32 bits is one conversion of the small integer
/// ([`small_int_to_f32`]); a pattern whose instruction the BIR has not is
/// refused ([`MaliError::BirLacksOp`]).
pub fn mod_prop_forward(p: &mut Prog<'_>) -> Result<(), MaliError> {
    for k in 0..p.n {
        let user = p.ins[k];
        if user.op == Op::DiscardB32 {
            let Idx::Ssa(v, 0) = user.src[0].idx else { continue };
            let def = p.as_slice()[..k].iter().rev().find(|i| i.dests().iter().any(|d| d.idx == Idx::Ssa(v, 0)));
            /* every condition here is below `GTLT` (:118-119) */
            if let Some(&Ins { op: op @ (Op::FcmpOrF32 { cmpf, .. } | Op::FcmpOrV2f16 { cmpf, .. }), src, .. }) = def {
                let mut fused = Ins { op: Op::DiscardF32 { cmpf }, ..user };
                fused.src[..2].copy_from_slice(&src[..2]);
                /* a 16-bit compare's lane: the mask's swizzle composed into
                 * each source's (`bi_compose_swizzle_16`, :136-139) */
                if matches!(op, Op::FcmpOrV2f16 { .. }) {
                    let r = user.src[0].swz;
                    for x in &mut fused.src[..2] {
                        x.swz = compose(Src { swz: r, ..Src::NULL }, *x).swz;
                    }
                }
                fused.ns = 2;
                p.ins[k] = fused;
            }
            continue;
        }
        for s in 0..user.ns as usize {
            let Idx::Ssa(v, 0) = user.src[s].idx else { continue };
            /* the definition: SSA, so the one earlier instruction writing v */
            let def = p.as_slice()[..k].iter().rev().find(|i| i.dests().iter().any(|d| d.idx == Idx::Ssa(v, 0)));
            let Some(&m) = def else { continue };
            if let Some(op) = small_int_to_f32(m.op, p.ins[k].op)? {
                p.ins[k].op = op;
                p.ins[k].src[0] = m.src[0];
            }
            if !is_fabsneg(m.op, size(user.op)) {
                continue;
            }
            let repl = m.src[0];
            if repl.abs && !takes_fabs(user.op, s) {
                continue;
            }
            if repl.neg && !takes_fneg(user.op, s) {
                continue;
            }
            p.ins[k].src[s] = compose(user.src[s], repl);
        }
    }
    Ok(())
}

/// `bi_fuse_small_int_to_f32` (bi_opt_mod_props.c:143-181, arch 10's
/// `small_replacement`): `U32_TO_F32` or `S32_TO_F32` of a `U16_TO_U32` or
/// a `U8_TO_U32` is `U16_TO_F32` or `U8_TO_F32` of the half or the byte
/// the inner conversion reads (an fp32 holds every 16-bit integer
/// exactly, so the rounding does not matter; the user's source is the
/// widened word whole). The signed patterns (`S8_TO_S32`, `S16_TO_S32`
/// inside) need conversions the BIR has not: refused (the BIR has no
/// `S8_TO_S32` either, so that one cannot arise). Mesa fuses whatever
/// else reads the inner value.
fn small_int_to_f32(inner: Op, outer: Op) -> Result<Option<Op>, MaliError> {
    if !matches!(outer, Op::U32ToF32 | Op::S32ToF32) {
        return Ok(None);
    }
    match inner {
        Op::U16ToU32 => Ok(Some(Op::U16ToF32)),
        Op::U8ToU32 => Ok(Some(Op::U8ToF32)),
        Op::S16ToS32 if outer == Op::S32ToF32 => Err(MaliError::BirLacksOp),
        _ => Ok(None),
    }
}

/// The one instruction reading SSA value `v` (written at position `k`),
/// or None when none or more than one does (`bi_record_use`'s
/// `multiple`). A loop header's phi reads a value written after it.
fn single_use(p: &Prog<'_>, k: usize, v: u16) -> Option<usize> {
    let mut found = None;
    for (j, i) in p.as_slice().iter().enumerate().filter(|&(j, _)| j != k) {
        if i.srcs().iter().any(|s| s.ssa_value() == Some(v)) {
            if found.is_some() {
                return None;
            }
            found = Some(j);
        }
    }
    found
}

/// A constant source of the value `v` (`bi_is_value_equiv` of a constant:
/// the value, whatever the swizzle).
fn is_const(s: &Src, v: u32) -> bool {
    s.idx == Idx::Const(v)
}

/// `bi_opt_mod_prop_backward` (bi_opt_mod_props.c:407-477) for the
/// pseudo-ops here, in reverse program order over each instruction with
/// one destination and a single use:
///
/// * `bi_optimizer_clamp` (:259-270): an `FCLAMP` of the instruction's
///   size whose producer takes a clamp composes its clamp into the
///   producer (`|=`: the clamps are bit fields) and takes its destination;
/// * `bi_optimizer_result_type` (:324-369): a `MUX.i32` between 0 and 1.0
///   on the instruction's result (`bi_is_fixed_mux`: a `b2f`'s `bcsel`)
///   folds into an `FCMP.f32`'s `.f1` result type; a `MUX.v2i16` between 0
///   and the fp16 1.0 on an `FCMP.v2f16`'s mask the same, the mask's
///   swizzle composed into the compare's sources (:350-368;
///   deqp_intval_opfs_not's `float(!(x > 0.0))`: `FCMP_OR.v2f16.ge.f1 r0,
///   0x0, r0^.h00, 0x0`).
///
/// The use is removed in both cases.
pub fn mod_prop_backward(p: &mut Prog<'_>) {
    let mut k = p.n;
    while k > 0 {
        k -= 1;
        let i = p.ins[k];
        if i.nd != 1 {
            continue;
        }
        let Idx::Ssa(v, 0) = i.dest[0].idx else { continue };
        let Some(u) = single_use(p, k, v) else { continue };
        let use_ = p.ins[u];
        let sz = size(i.op);
        /* `bi_is_fclamp(use, size)`: the FCLAMP of the producer's size */
        let fclamp = (use_.op == Op::FclampF32 && sz == 32) || (use_.op == Op::FclampV2f16 && sz == 16);
        let fused = if fclamp && takes_clamp(i.op) {
            p.ins[k].clamp |= use_.clamp;
            true
        } else if use_.op == Op::MuxI32
            && sz == 32
            && is_const(&use_.src[0], 0)
            && is_const(&use_.src[1], 0x3f80_0000)
            && matches!(i.op, Op::FcmpOrF32 { .. })
        {
            /* a mask read through a swizzle composes into the sources of
             * a 16-bit compare only, and there is none here: left as is */
            if use_.src[2].swz != Swz::H01 {
                continue;
            }
            if let Op::FcmpOrF32 { cmpf, .. } = p.ins[k].op {
                p.ins[k].op = Op::FcmpOrF32 { cmpf, result: ResultType::F1 };
            }
            true
        } else if use_.op == Op::MuxV2i16
            && sz == 16
            && is_const(&use_.src[0], 0)
            && is_const(&use_.src[1], 0x3c00)
            && matches!(i.op, Op::FcmpOrV2f16 { .. })
        {
            /* the mask's swizzle (`.h00` of a one-lane compare's result)
             * composes into the compare's two sources (:350-368) */
            let swz = use_.src[2].swz;
            if swz != Swz::H01 {
                for s in 0..2 {
                    let old = Src { swz, ..Src::of(Idx::Const(0)) };
                    p.ins[k].src[s] = compose(old, p.ins[k].src[s]);
                }
            }
            if let Op::FcmpOrV2f16 { cmpf, .. } = p.ins[k].op {
                p.ins[k].op = Op::FcmpOrV2f16 { cmpf, result: ResultType::F1 };
            }
            true
        } else if use_.op == Op::MuxI32
            && sz == 32
            && is_const(&use_.src[0], 0)
            && is_const(&use_.src[1], 1)
            && use_.src[2].swz == Swz::H01
            && matches!(i.op, Op::FcmpOrF32 { .. } | Op::IcmpOrS32 { .. } | Op::IcmpOrU32 { .. })
        {
            /* a `b2i32`'s `bcsel` folds into the compare's `.i1` result
             * type (`bi_takes_int_result_type`; intbig_case79.expect.json's
             * `ICMP_OR.u32.ge.i1` of `nir_lower_idiv`'s second correction) */
            p.ins[k].op = match p.ins[k].op {
                Op::FcmpOrF32 { cmpf, .. } => Op::FcmpOrF32 { cmpf, result: ResultType::I1 },
                Op::IcmpOrS32 { cmpf, .. } => Op::IcmpOrS32 { cmpf, result: ResultType::I1 },
                Op::IcmpOrU32 { cmpf, .. } => Op::IcmpOrU32 { cmpf, result: ResultType::I1 },
                op => op,
            };
            true
        } else {
            false
        };
        if fused {
            p.ins[k].dest[0] = use_.dest[0];
            p.remove(u);
        }
    }
}

/// `bi_lower_opt_instructions` (bi_opt_mod_props.c:481-540) for the
/// pseudo-ops here: `FABSNEG` is `FADD x, -0.0` (`bi_negzero()`: the zero
/// with `.neg`), `FCLAMP` the same FADD with its clamp kept (:493-501), a
/// `DISCARD.b32` left unfused is `DISCARD.f32 mask, 0 .ne` (:503-516; the
/// zero read as a half when the mask is).
pub fn lower_opt_instructions(p: &mut Prog<'_>) {
    for i in p.ins[..p.n].iter_mut() {
        if i.op == Op::DiscardB32 {
            let zero = match i.src[0].swz {
                Swz::H01 => Src::of(Idx::Const(0)),
                _ => Src::of(Idx::Const(0)).swz(Swz::H00),
            };
            let op = Op::DiscardF32 { cmpf: bir::Cmpf::Ne };
            *i = Ins { op, flow: i.flow, block: i.block, ..Ins::new(op, &[], &[i.src[0], zero]) };
            continue;
        }
        let op = match i.op {
            Op::FabsnegF32 | Op::FclampF32 => Op::FaddF32,
            Op::FabsnegV2f16 | Op::FclampV2f16 => Op::FaddV2f16,
            _ => continue,
        };
        let neg_zero = Src { neg: true, ..Src::of(Idx::Const(0)) };
        *i = Ins { op, clamp: i.clamp, flow: i.flow, block: i.block, ..Ins::new(op, i.dests(), &[i.src[0], neg_zero]) };
    }
}

/// `bi_lower_mkvec_swz` (bi_lower_mkvec_swz.c:242-260) for the form here:
/// `MKVEC.v2i16 x, #0` is `U16_TO_U32 x` (the zero half is the
/// extension); a `MKVEC` of two halves of one word is that word swizzled,
/// `IADD.v2u16 x.hNN, 0` (`build_swz_v2i16_to` on Valhall, :92-102; the
/// two halves in order a `MOV.i32`). varyconst_185_kindcost_fmul.expect.json:
/// `IADD.v2u16 r1, r0.h00, 0x0` for the word `(x, x)`.
///
/// The byte vectors and swizzles only the shader NIR path makes
/// (`MKVEC.v4i8` from `bi_opt_copy_prop`, `SWZ.v4i8` and `SWZ.v2i16` from
/// `bi_lower_swizzle`) are lowered by [`early::lower_byte_vector`]; an
/// instruction inserted for one is not visited again (Mesa inserts before
/// the instruction it removes, `bi_foreach_instr_global_safe`).
pub fn lower_mkvec_swz(p: &mut Prog<'_>) -> Result<(), MaliError> {
    let mut k = 0;
    while k < p.n {
        if matches!(p.ins[k].op, Op::MkvecV4i8 | Op::SwzV4i8 | Op::SwzV2i16) {
            #[cfg(any(test, feature = "host-test", feature = "mali-shader-nir"))]
            {
                k = early::lower_byte_vector(p, k)?;
                continue;
            }
            #[cfg(not(any(test, feature = "host-test", feature = "mali-shader-nir")))]
            return Err(MaliError::Defect(super::Defect::PseudoOp));
        }
        let i = &mut p.ins[k];
        k += 1;
        if i.op != Op::MkvecV2i16 {
            continue;
        }
        if i.src[0].idx == i.src[1].idx && !matches!(i.src[0].idx, Idx::Const(_)) {
            let swz = match (i.src[0].swz, i.src[1].swz) {
                (Swz::H00, Swz::H00) => Swz::H00,
                (Swz::H11, Swz::H11) => Swz::H11,
                (Swz::H00, Swz::H11) => Swz::H01,
                (Swz::H11, Swz::H00) => Swz::H10,
                _ => return Err(MaliError::Defect(super::Defect::Operand)),
            };
            let x = i.src[0].swz(swz);
            *i = if swz == Swz::H01 {
                Ins { flow: i.flow, block: i.block, ..Ins::new(Op::MovI32, i.dests(), &[x]) }
            } else {
                Ins { flow: i.flow, block: i.block, ..Ins::new(Op::IaddV2u16, i.dests(), &[x, Src::of(Idx::Const(0))]) }
            };
            continue;
        }
        if is_const(&i.src[1], 0) {
            *i = Ins { flow: i.flow, block: i.block, ..Ins::new(Op::U16ToU32, i.dests(), &[i.src[0]]) };
        }
    }
    Ok(())
}

/// `va_lower_isel` (va_lower_isel.c:112-116) for the ops here: a `MUX`
/// whose three sources are unswizzled is a `CSEL` (`bi_csel_from_mux`:
/// `CSEL.u32.eq mask, 0, a, b`, the signed form since `.int_zero` compares
/// with zero). The 16-bit form is `CSEL.v2u16.eq` of the same sources
/// (`bi_csel_for_mux(must_sign, b32 = false, BI_MUX_INT_ZERO)`,
/// bir.c:260-292): the walks select no such MUX, the shader NIR path does,
/// a 16-bit `bcsel_pan` of a pair whose condition is a whole word
/// (deqp_birlk_* of tests/mali_birlacks.rs: `CSEL.v2u16.eq r2, r3, 0x0,
/// r2^, r1`).
pub fn lower_isel(p: &mut Prog<'_>) -> Result<(), MaliError> {
    for i in p.ins[..p.n].iter_mut() {
        let op = match i.op {
            Op::MuxI32 => Op::CselU32 { cmpf: bir::Cmpf::Eq },
            Op::MuxV2i16 => Op::CselV2u16 { cmpf: bir::Cmpf::Eq },
            _ => continue,
        };
        if i.srcs().iter().any(|s| s.swz != Swz::H01) {
            continue;
        }
        let srcs = [i.src[2], Src::of(Idx::Const(0)), i.src[0], i.src[1]];
        *i = Ins { flow: i.flow, block: i.block, ..Ins::new(op, i.dests(), &srcs) };
    }
    Ok(())
}

/// `va_fuse_add_imm` (va_optimize.c:67-110) for the FADDs: the first
/// constant source becomes the immediate (swizzled, its `.neg` flipping
/// the sign bits) when the other source has the H01 swizzle and no
/// modifier (`va_is_add_imm`, which also wants no clamp and no rounding on
/// the instruction), and the op does not convert through its destination's
/// swizzle (`va_op_dest_modifier_does_convert`: FADD.f32). An `IADD.s32`
/// with a constant is `IADD_IMM.i32` (`va_op_add_imm`; case108_uniidx's
/// `IADD_IMM.i32 r1, r1^, #0x10`, the array's byte offset).
///
/// A `MOV.i32` of a constant is `IADD_IMM.i32 0x0, #constant`
/// (`va_lower_mov_imm`, va_optimize.c:53-63: the value as it is, its
/// swizzle not applied).
pub fn fuse_add_imm(p: &mut Prog<'_>) {
    for i in p.ins[..p.n].iter_mut() {
        if i.op == Op::MovI32 {
            if let Idx::Const(c) = i.src[0].idx {
                let zero = Src::of(Idx::Const(0));
                *i = Ins {
                    flow: i.flow,
                    slot: i.slot,
                    block: i.block,
                    ..Ins::new(Op::IaddImmI32(c), i.dests(), &[zero])
                };
            }
            continue;
        }
        if i.op == Op::IaddS32 {
            let Some(s) = (0..2).find(|&s| matches!(i.src[s].idx, Idx::Const(_))) else { continue };
            let other = i.src[1 - s];
            if other.swz != Swz::H01 || other.abs || other.neg || i.src[s].neg {
                continue;
            }
            let Idx::Const(c) = i.src[s].idx else { continue };
            let imm = apply_swizzle(c, i.src[s].swz);
            *i = Ins {
                flow: i.flow,
                slot: i.slot,
                block: i.block,
                ..Ins::new(Op::IaddImmI32(imm), i.dests(), &[other])
            };
            continue;
        }
        if !matches!(i.op, Op::FaddF32 | Op::FaddV2f16) || i.clamp != clamp::NONE {
            continue;
        }
        if i.op == Op::FaddF32 && i.dest[0].swz != Swz::H01 {
            continue;
        }
        let Some(s) = (0..2).find(|&s| matches!(i.src[s].idx, Idx::Const(_))) else { continue };
        let other = i.src[1 - s];
        if other.swz != Swz::H01 || other.abs || other.neg {
            continue;
        }
        let Idx::Const(c) = i.src[s].idx else { continue };
        let mut imm = apply_swizzle(c, i.src[s].swz);
        if i.src[s].neg {
            imm ^= if i.op == Op::FaddF32 { 1 << 31 } else { 1 << 31 | 1 << 15 };
        }
        let op = if i.op == Op::FaddF32 { Op::FaddImmF32(imm) } else { Op::FaddImmV2f16(imm) };
        *i = Ins { flow: i.flow, slot: i.slot, block: i.block, ..Ins::new(op, i.dests(), &[other]) };
    }
}

/// The compare family of a 32-bit compare and its result type
/// (`va_cmp_opcode_to_cmp_type`, va_optimize.c:191-215): 0 float, 1
/// signed, 2 unsigned. The `_AND` forms have a family (they match the
/// other side) but are not fused again (`va_cmp_can_fuse`: OR forms only).
fn cmp_family(op: Op) -> Option<(u8, ResultType)> {
    match op {
        Op::FcmpOrF32 { result, .. } | Op::FcmpAndF32 { result, .. } => Some((0, result)),
        Op::IcmpOrS32 { result, .. } | Op::IcmpAndS32 { result, .. } => Some((1, result)),
        Op::IcmpOrU32 { result, .. } | Op::IcmpAndU32 { result, .. } => Some((2, result)),
        _ => None,
    }
}

/// `va_fuse_cmp` (va_optimize.c:217-291, run to a fixed point by
/// `va_optimize_forward`, :349-385) for the 32-bit forms: `LSHIFT_OR.i32 x,
/// y, 0` of two compares of one family and result type is the compare `x`
/// (when it is an OR form with this use alone and a zero third source) with
/// `y` as its third source, at the LSHIFT_OR's place; else `y` with `x`.
/// builtin_43.expect.json's `i == 0 || i == 3`: `ICMP_OR.u32.eq.m1 r2, r0,
/// 0x0, r1`. `LSHIFT_AND.i32 x, y, 0` the same for `x` alone (the swapped
/// try is the OR's, :265-271), the compare in its `_AND` form
/// (deqp_intval_reslib_mixed_fs: `ICMP_AND.u32.eq.m1 r1, r2^, u3.w0, r1^` of
/// `all(ivec3 == ivec3)`'s inner `iand`; its outer `iand` reads that `_AND`
/// first and stays `LSHIFT_AND.i32`); the float `_AND` alike
/// (deqp_intval_reslib_int_vs: `FCMP_AND.f32.ge.m1 r0, r0^, r1^, r2^`).
pub fn fuse_cmp(p: &mut Prog<'_>) {
    let def = |p: &Prog<'_>, s: &Src| -> Option<usize> {
        let v = s.ssa_value()?;
        p.ins[..p.n].iter().position(|i| i.dests().iter().any(|d| d.idx == Idx::Ssa(v, 0)))
    };
    let uses = |p: &Prog<'_>, j: usize| -> usize {
        let Idx::Ssa(v, _) = p.ins[j].dest[0].idx else { return usize::MAX };
        p.ins[..p.n].iter().map(|i| i.srcs().iter().filter(|s| s.ssa_value() == Some(v)).count()).sum()
    };
    let mut progress = true;
    while progress {
        progress = false;
        for k in 0..p.n {
            let i = p.ins[k];
            let and = i.op == Op::LshiftAndI32;
            if (i.op != Op::LshiftOrI32 && !and) || i.ns != 3 || !is_const(&i.src[2], 0) {
                continue;
            }
            if i.src[..2].iter().any(|s| s.ssa_value().is_none() || s.swz != Swz::H01) {
                continue;
            }
            let (Some(a), Some(b)) = (def(p, &i.src[0]), def(p, &i.src[1])) else { continue };
            if a == b {
                continue;
            }
            let (Some(fa), Some(fb)) = (cmp_family(p.ins[a].op), cmp_family(p.ins[b].op)) else { continue };
            if fa != fb {
                continue;
            }
            /* `va_cmp_can_fuse`: an OR form with this use alone and a zero
             * third source */
            let or_form = |op: Op| matches!(op, Op::FcmpOrF32 { .. } | Op::IcmpOrS32 { .. } | Op::IcmpOrU32 { .. });
            let fusable =
                |p: &Prog<'_>, j: usize| or_form(p.ins[j].op) && uses(p, j) == 1 && is_const(&p.ins[j].src[2], 0);
            let (old, other) = if fusable(p, a) {
                (a, i.src[1])
            } else if !and && fusable(p, b) {
                (b, i.src[0])
            } else {
                continue;
            };
            let o = p.ins[old];
            /* `va_remap_logical_to_logical_cmp`: the LSHIFT's logic on the
             * compare (deqp_intval_reslib_int_vs: `FCMP_AND.f32.ge.m1 r0,
             * r0^, r1^, r2^`, the `iand`'s first compare with the second's
             * mask) */
            let op = match (and, o.op) {
                (false, op) => op,
                (true, Op::FcmpOrF32 { cmpf, result }) => Op::FcmpAndF32 { cmpf, result },
                (true, Op::IcmpOrS32 { cmpf, result }) => Op::IcmpAndS32 { cmpf, result },
                (true, Op::IcmpOrU32 { cmpf, result }) => Op::IcmpAndU32 { cmpf, result },
                (true, _) => continue,
            };
            let srcs = [o.src[0], o.src[1], Src { swz: Swz::H01, ..other }];
            p.ins[k] = Ins { flow: i.flow, slot: i.slot, ..Ins::new(op, i.dests(), &srcs) };
            p.ins[k].block = i.block;
            p.remove(old);
            progress = true;
            break;
        }
    }
}

/// `bi_apply_swizzle` for the 16-bit swizzles: the halves the lanes read.
fn apply_swizzle(c: u32, s: Swz) -> u32 {
    let (lo, hi) = halves(s);
    let half = |h: bool| if h { c >> 16 } else { c & 0xffff };
    half(lo) | half(hi) << 16
}

/// `bi_opt_cse` (bi_opt_cse.c) after the constant lowering
/// (bifrost_compile.c:4525-4529): an instruction equal to an earlier one
/// of its block (op, sources with their modifiers, destination sizes;
/// the set is cleared per block, :152, "intra-block only") is removed and
/// its values read from the earlier one's. A staging source keeps its
/// value (`bi_is_staging_src`, :153-154): a later equal `COLLECT` a message
/// reads stays (unitype_166c's sixteen look-ups at `vec2(0.5)`, each moving
/// the coordinate into its own staging registers, `MOV.i32 r2, u6.w0`,
/// `MOV.i32 r3, u6.w0`).
pub fn cse(p: &mut Prog<'_>) {
    let mut k = 0;
    while k < p.n {
        let a = p.ins[k];
        let earlier = if can_cse(&a) {
            (0..k).find(|&j| {
                let b = &p.ins[j];
                b.op == a.op
                    && b.block == a.block
                    && b.nd == a.nd
                    && b.clamp == a.clamp
                    && b.srcs() == a.srcs()
                    && b.dests().iter().zip(a.dests()).all(|(x, y)| x.swz == y.swz)
            })
        } else {
            None
        };
        let Some(j) = earlier else {
            k += 1;
            continue;
        };
        let keep = p.ins[j];
        let mut kept = false;
        for d in 0..a.nd as usize {
            let (Idx::Ssa(from, 0), Idx::Ssa(to, 0)) = (a.dest[d].idx, keep.dest[d].idx) else { continue };
            /* the readers after the writer, as Mesa's walk in layout order
             * meets them (:148-158); a loop header's phi stands before the
             * writer and keeps reading it, so the writer stays (bi_opt_dce
             * keeps what a header's phi reads) */
            for i in (0..p.n).filter(|&i| i != k) {
                for s in 0..p.ins[i].ns as usize {
                    if let Idx::Ssa(v, off) = p.ins[i].src[s].idx {
                        if v == from && (i < k || p.ins[i].is_staging_src(s)) {
                            kept = true;
                        } else if v == from {
                            p.ins[i].src[s].idx = Idx::Ssa(to, off);
                        }
                    }
                }
            }
        }
        if kept {
            k += 1;
            continue;
        }
        p.remove(k);
    }
}

/// `instr_can_cse` (bi_opt_cse.c:126-147) for the ops here: no `DISCARD`
/// (:117-124), no message other than a `lea_buf`, no branch.
fn can_cse(i: &Ins) -> bool {
    let p = bir::props(i.op);
    !matches!(i.op, Op::Nop | Op::Phi | Op::DiscardF32 { .. } | Op::DiscardB32)
        && !p.branch
        && (p.msg == bir::Msg::None || matches!(i.op, Op::LeaBufImm { .. }))
}

/// `is_simple_block` (bi_opt_control_flow.c:14-25): one predecessor, one
/// successor, and no instruction or a lone branch.
fn is_simple(p: &Prog<'_>, b: u8) -> bool {
    let blk = &p.blocks[b as usize];
    if blk.nsucc() != 1 || blk.npred != 1 {
        return false;
    }
    let (start, end) = (p.block_start(b), p.block_end(b));
    end == start || (end == start + 1 && bir::props(p.ins[start].op).branch)
}

/// `remove_simple_block` (:38-65): the predecessor's edge into `b` now
/// enters `b`'s successor (one edge where both did), `b` replaces itself
/// by its predecessor in the successor's predecessors (dropped where the
/// predecessor was one already), and `b` leaves the layout with its lone
/// branch, if any.
fn remove_simple(p: &mut Prog<'_>, b: u8) {
    let blk = p.blocks[b as usize];
    let (pred, succ) = (blk.pred[0], blk.succ[0].unwrap_or(b));
    let pb = &mut p.blocks[pred as usize];
    let idx = if pb.succ[0] == Some(b) { 0 } else { 1 };
    pb.succ[idx] = Some(succ);
    if pb.succ[idx ^ 1] == Some(succ) {
        pb.succ[1] = None;
    }
    let sb = &mut p.blocks[succ as usize];
    let old = *sb;
    sb.npred = 0;
    for &x in old.preds() {
        let x = if x == b { pred } else { x };
        if x == pred && sb.preds().contains(&pred) {
            continue;
        }
        sb.pred[sb.npred as usize] = x;
        sb.npred += 1;
    }
    let start = p.block_start(b);
    if p.block_end(b) > start {
        p.remove(start);
    }
    p.blocks[b as usize] = bir::Block { dead: true, ..bir::Block::NONE };
}

/// `try_remove_simple_block` (:97-146) for `block` between `prev` and
/// `next` in the layout: a simple block whose predecessor branches into it
/// (the branch retargeted to its successor), or whose predecessor is `prev`
/// and branches to `next` (the branch inverted and retargeted), or that
/// lies between its predecessor `prev` and successor `next` with no
/// branch, goes. A successor already seen would make the jump backward:
/// left alone (:114-120).
fn try_remove_simple(p: &mut Prog<'_>, prev: Option<u8>, block: Option<u8>, next: u8, seen: &mut u128) -> bool {
    let Some(b) = block else { return false };
    *seen |= 1 << b;
    if !is_simple(p, b) {
        return false;
    }
    let blk = p.blocks[b as usize];
    let (pred, succ) = (blk.pred[0], blk.succ[0].unwrap_or(b));
    let last = p.last_of(pred).filter(|&k| bir::props(p.ins[k].op).branch);
    let succ_seen = *seen & (1 << succ) != 0;
    match last.map(|k| p.ins[k].op) {
        Some(Op::Branchz { target, eq }) if !succ_seen && (target == b || (prev == Some(pred) && target == next)) => {
            let k = last.unwrap_or(0);
            /* `inverse_cmpf`: `.eq` becomes `.ne` (always possible here) */
            let eq = if target == b { eq } else { !eq };
            p.ins[k].op = Op::Branchz { target: succ, eq };
            remove_simple(p, b);
            true
        }
        Some(_) => false,
        None if prev == Some(pred) && succ == next => {
            remove_simple(p, b);
            true
        }
        None => false,
    }
}

/// `bi_is_terminal_block` (compiler.h:1719-1725): no block, or an empty
/// one whose successors are terminal. `depth` bounds the walk (a cycle of
/// empty blocks is no program).
fn is_terminal(p: &Prog<'_>, b: Option<u8>, depth: usize) -> bool {
    let Some(b) = b else { return true };
    if depth > bir::MAX_BLOCKS || p.block_end(b) > p.block_start(b) {
        return false;
    }
    let blk = p.blocks[b as usize];
    blk.succ.iter().all(|&s| is_terminal(p, s, depth + 1))
}

/// `bi_lower_branch` (bifrost_compile.c:4217-4242) of each block, for
/// Valhall (`cull_terminal` false): a branch after the block's first one
/// goes (a `break`'s jump, then the jump `emit_if` puts at the end of the
/// then side, :3724-3727); a branch to a terminal block marks it
/// `needs_nop`.
pub fn lower_branch(p: &mut Prog<'_>) {
    for b in 0..p.nblocks {
        let mut branched = false;
        let mut k = p.block_start(b);
        while k < p.block_end(b) {
            let Op::Branchz { target, .. } = p.ins[k].op else {
                k += 1;
                continue;
            };
            if branched {
                p.remove(k);
                continue;
            }
            branched = true;
            if is_terminal(p, Some(target), 0) {
                p.blocks[target as usize].needs_nop = true;
            }
            k += 1;
        }
    }
}

/// `bi_opt_control_flow` (bi_opt_control_flow.c:148-191), after register
/// allocation: the simple blocks go until none is left
/// (`try_remove_simple_blocks`: each block tried when its successor in the
/// layout is seen, so the last is never tried, :149-166), then a branch
/// to the block laid out next goes (`remove_branch_to_next_block`,
/// :168-183). An `if` with an empty else side keeps its `BRANCHZ`, now
/// to the join, and its then side's jump to the join, which falls through,
/// is removed.
pub fn control_flow(p: &mut Prog<'_>) {
    loop {
        let mut changed = false;
        let mut seen = 0u128;
        let (mut prev, mut block) = (None, None);
        for next in p.live_blocks().collect::<arrayvec_blocks::Blocks>() {
            let removed = try_remove_simple(p, prev, block, next, &mut seen);
            changed |= removed;
            if !removed {
                prev = block;
            }
            block = Some(next);
        }
        if !changed {
            break;
        }
    }
    let mut block: Option<u8> = None;
    for next in p.live_blocks().collect::<arrayvec_blocks::Blocks>() {
        if let Some(b) = block {
            let blk = p.blocks[b as usize];
            if let Some(k) = p.last_of(b) {
                if blk.nsucc() == 1 && matches!(p.ins[k].op, Op::Branchz { target, .. } if target == next) {
                    p.remove(k);
                }
            }
        }
        block = Some(next);
    }
}

/// The block indices of a program, collected without the heap.
mod arrayvec_blocks {
    use super::bir::MAX_BLOCKS;

    pub struct Blocks {
        v: [u8; MAX_BLOCKS],
        n: usize,
    }

    impl FromIterator<u8> for Blocks {
        fn from_iter<I: IntoIterator<Item = u8>>(it: I) -> Blocks {
            let mut b = Blocks { v: [0; MAX_BLOCKS], n: 0 };
            for x in it {
                if b.n < MAX_BLOCKS {
                    b.v[b.n] = x;
                    b.n += 1;
                }
            }
            b
        }
    }

    impl IntoIterator for Blocks {
        type Item = u8;
        type IntoIter = core::iter::Take<core::array::IntoIter<u8, MAX_BLOCKS>>;
        fn into_iter(self) -> Self::IntoIter {
            self.v.into_iter().take(self.n)
        }
    }
}

/// `bi_opt_dce` (bi_opt_dce.c): an instruction without side effects whose
/// values nothing reads is removed. A reader may stand before the writer:
/// a loop header's phi of the body's value. A loop header's phis stay
/// (:19-38, "no loop header phis are dead").
pub fn dce(p: &mut Prog<'_>) {
    let mut k = p.n;
    while k > 0 {
        k -= 1;
        let i = p.ins[k];
        if i.side_effects() || i.nd == 0 || (i.op == Op::Phi && p.blocks[i.block as usize].loop_header) {
            continue;
        }
        let read = i.dests().iter().any(|d| match d.idx {
            Idx::Ssa(v, _) => p
                .as_slice()
                .iter()
                .enumerate()
                .any(|(j, u)| j != k && u.srcs().iter().any(|s| s.ssa_value() == Some(v))),
            _ => true,
        });
        if !read {
            p.remove(k);
        }
    }
}

#[cfg(any(test, feature = "host-test", feature = "mali-shader-nir"))]
pub use early::{constant_fold, copy_prop, fold_constant, lower_swizzle};

/// The BIR passes Mesa runs right after selection, before the modifier
/// propagation (bifrost_compile.c:4443-4455), and which the walks' selectors
/// make unneeded (they emit BIR already in that form: constants as
/// sources, no vector of a vector). The shader NIR path's selector
/// (`snir/select.rs`) transcribes `bi_emit_instr`, so it needs them; the
/// old path never runs them (mod.rs `finish_passes`).
///
/// Ports of Mesa 26.2.1 for Valhall (`ctx->arch` 10), over the ops of
/// [`bir::Op`]: `bi_lower_swizzle` (bi_lower_swizzle.c), `bi_opt_copy_prop`
/// (bi_opt_copy_prop.c: the word and the byte propagation) and
/// `bi_opt_constant_fold` (bi_opt_constant_fold.c), with the swizzle helpers
/// of compiler.h they read.
#[cfg(any(test, feature = "host-test", feature = "mali-shader-nir"))]
mod early {
    use super::super::MaliError;
    use super::bir::{self, Dest, Idx, Ins, Msg, Op, Prog, Src, Swz};
    use super::size;
    use crate::shaderc::online::arena::Arena;

    /* ---- bi_lower_mkvec_swz (bi_lower_mkvec_swz.c), the byte forms ---- */

    /// `bi_is_zero` (compiler.h:533-537): the constant 0, whatever its
    /// swizzle.
    fn is_zero(s: &Src) -> bool {
        s.idx == Idx::Const(0)
    }

    /// `bi_imm_u16(v)`: the constant's low half.
    fn imm_u16(v: u32) -> Src {
        Src::of(Idx::Const(v)).swz(Swz::H00)
    }

    /// `bi_i8_pair_as_i16` (bi_lower_mkvec_swz.c:11-34): two bytes as one
    /// 16-bit lane, when they are one constant's or the two bytes of one
    /// half in order.
    fn i8_pair_as_i16(lo: Src, hi: Src) -> Option<Src> {
        if let (Idx::Const(a), Idx::Const(b)) = (lo.idx, hi.idx) {
            let lo_val = apply_swz(a, lo.swz) & 0xff;
            let hi_val = apply_swz(b, hi.swz) & 0xff;
            return Some(imm_u16(lo_val | hi_val << 8));
        }
        if lo.idx != hi.idx {
            return None;
        }
        let (l, h) = (lane_of(lo.swz)?, lane_of(hi.swz)?);
        (l & 1 == 0 && h == l + 1).then(|| lo.swz(if l == 0 { Swz::H00 } else { Swz::H11 }))
    }

    /// `build_swz_v2i16_to` (:92-102) on Valhall: a `MOV.i32` of the word
    /// read in order, else `IADD.v2u16 x.swz, 0`.
    fn swz_v2i16(dst: Dest, x: Src) -> Ins {
        if x.swz == Swz::H01 {
            Ins::new(Op::MovI32, &[dst], &[x])
        } else {
            Ins::new(Op::IaddV2u16, &[dst], &[x, Src::of(Idx::Const(0))])
        }
    }

    /// `build_mkvec_v4i8_to` (:104-207) on Valhall (arch 10): the
    /// instructions that make the four bytes `src` (each a byte lane) into
    /// `dst`, in program order (the last form takes a temporary of `p`).
    /// Two bytes of one word with a zero byte above each are
    /// `V2U8_TO_V2U16` of the word's half swizzle (:131-148); a swizzle of
    /// one word's bytes that is no 16-bit one is `LSHIFT_OR.v4i8 x.swz, 0,
    /// 0` when the op's 8-bit widen takes it ([`lshift_or_v4i8_takes`],
    /// :160-166), and the later forms otherwise.
    fn mkvec_v4i8(p: &mut Prog<'_>, dst: Dest, src: [Src; 4]) -> Result<([Ins; 2], usize), MaliError> {
        let nop = Ins::NOP;
        let mut bytes = [0u8; 4];
        for (b, s) in bytes.iter_mut().zip(&src) {
            *b = lane_of(s.swz).ok_or(MaliError::Defect(super::super::Defect::Operand))?;
        }
        let consts = src.map(|s| match s.idx {
            Idx::Const(c) => Some(c),
            _ => None,
        });
        if consts.iter().all(Option::is_some) {
            let mut v32 = 0u32;
            for (k, (c, s)) in consts.iter().zip(&src).enumerate() {
                v32 |= (apply_swz(c.unwrap_or(0), s.swz) & 0xff) << (8 * k);
            }
            return Ok(([Ins::new(Op::MovI32, &[dst], &[Src::of(Idx::Const(v32))]), nop], 1));
        }
        /* U8_TO_U32 (:127-129), V2U8_TO_V2U16 (:131-148) */
        let zero = |k: usize| is_zero(&src[k]);
        if zero(1) && zero(2) && zero(3) {
            return Ok(([Ins::new(Op::U8ToU32, &[dst], &[src[0]]), nop], 1));
        }
        if src[0].idx == src[2].idx && zero(1) && zero(3) {
            /* the half swizzle `bMN` is `enum bi_swizzle`'s `BMMNN`, which
             * has every pair (compiler.h:85-100; Mesa asserts it) */
            let swz = swz_from_bytes([bytes[0], bytes[0], bytes[2], bytes[2]])
                .ok_or(MaliError::Defect(super::super::Defect::Operand))?;
            return Ok(([Ins::new(Op::V2u8ToV2u16, &[dst], &[src[0].swz(swz)]), nop], 1));
        }
        if src.iter().all(|s| s.idx == src[0].idx) {
            if let Some(swz) = swz_from_bytes(bytes) {
                if matches!(swz, Swz::H00 | Swz::H01 | Swz::H10 | Swz::H11) {
                    return Ok(([swz_v2i16(dst, src[0].swz(swz)), nop], 1));
                }
                /* `bi_imm_u8(0)` twice: the shift and the or-value, each
                 * the table's zero after the constants' lowering (fau.rs) */
                if lshift_or_v4i8_takes(swz) {
                    let zero_src = Src::of(Idx::Const(0));
                    return Ok(([Ins::new(Op::LshiftOrV4i8, &[dst], &[src[0].swz(swz), zero_src, zero_src]), nop], 1));
                }
            }
        }
        if let (Some(lo), Some(hi)) = (i8_pair_as_i16(src[0], src[1]), i8_pair_as_i16(src[2], src[3])) {
            if is_zero(&hi) {
                return Ok(([Ins::new(Op::U16ToU32, &[dst], &[lo]), nop], 1));
            }
            return Ok(([Ins::new(Op::MkvecV2i16, &[dst], &[lo, hi]), nop], 1));
        }
        let zero_src = Src::of(Idx::Const(0));
        if zero(2) && zero(3) {
            return Ok(([Ins::new(Op::MkvecV2i8, &[dst], &[src[0], src[1], zero_src]), nop], 1));
        }
        if src[2].idx == src[3].idx && bytes[2] == 0 && bytes[3] == 1 {
            /* "src2 is implicitly read as .b01 by MKVEC.v2i8" */
            let hi = src[2].swz(Swz::H01);
            return Ok(([Ins::new(Op::MkvecV2i8, &[dst], &[src[0], src[1], hi]), nop], 1));
        }
        let t = p.temp()?;
        let acc = Ins::new(Op::MkvecV2i8, &[Dest::ssa(t)], &[src[2], src[3], zero_src]);
        Ok(([acc, Ins::new(Op::MkvecV2i8, &[dst], &[src[0], src[1], Src::ssa(t)])], 2))
    }

    /// `bi_op_supports_swizzle(BI_OPCODE_LSHIFT_OR_V4I8, 0, swz, 10)`
    /// (bi_lower_swizzle.c:18-105, `va_op_swizzles`): the swizzles of an
    /// 8-bit `widen` source (valhall.c LSHIFT_OR.v4i8, source 0) that are
    /// no 16-bit one, which the caller has taken.
    const fn lshift_or_v4i8_takes(s: Swz) -> bool {
        matches!(s, Swz::B0 | Swz::B1 | Swz::B2 | Swz::B3 | Swz::B0011 | Swz::B2233 | Swz::B1032 | Swz::B3210)
    }

    /// `lower` (bi_lower_mkvec_swz.c:220-240) of the `MKVEC.v4i8`,
    /// `SWZ.v4i8` or `SWZ.v2i16` at `k`: its instructions in its place.
    /// The index past them.
    pub(super) fn lower_byte_vector(p: &mut Prog<'_>, k: usize) -> Result<usize, MaliError> {
        let i = p.ins[k];
        let dst = i.dest[0];
        let (new, n) = match i.op {
            Op::MkvecV4i8 => mkvec_v4i8(p, dst, [i.src[0], i.src[1], i.src[2], i.src[3]])?,
            /* `lower_swz_v4i8` (:209-222): each byte of the swizzle */
            Op::SwzV4i8 => {
                let b = swz_bytes(i.src[0].swz);
                mkvec_v4i8(p, dst, b.map(|x| i.src[0].swz(lane(x))))?
            }
            _ => ([swz_v2i16(dst, i.src[0]), Ins::NOP], 1),
        };
        /* into `i`'s own block (`bi_before_instr(I)`,
         * bi_lower_mkvec_swz.c:293): after the removal
         * position `k` may be the next block's start */
        p.remove(k);
        for (j, x) in new[..n].iter().enumerate() {
            p.insert_in(k + j, Ins { flow: i.flow, ..*x }, i.block)?;
        }
        Ok(k + n)
    }

    /* ---- the swizzles of `enum bi_swizzle` (compiler.h:31-302) ---- */

    /// Every swizzle, in the order of compiler.h's `B()` lists.
    const ALL_SWZ: [Swz; 22] = [
        Swz::H00,
        Swz::H01,
        Swz::H10,
        Swz::H11,
        Swz::B0,
        Swz::B1,
        Swz::B2,
        Swz::B3,
        Swz::B0011,
        Swz::B2233,
        Swz::B1032,
        Swz::B3210,
        Swz::B0022,
        Swz::B1100,
        Swz::B2200,
        Swz::B3300,
        Swz::B2211,
        Swz::B3311,
        Swz::B1122,
        Swz::B3322,
        Swz::B0033,
        Swz::B1133,
    ];

    /// `bi_swizzle_to_byte_channels` (compiler.h:106-145): the byte of the
    /// source each byte of the result reads.
    pub(super) const fn swz_bytes(s: Swz) -> [u8; 4] {
        match s {
            Swz::H00 => [0, 1, 0, 1],
            Swz::H01 => [0, 1, 2, 3],
            Swz::H10 => [2, 3, 0, 1],
            Swz::H11 => [2, 3, 2, 3],
            Swz::B0 => [0, 0, 0, 0],
            Swz::B1 => [1, 1, 1, 1],
            Swz::B2 => [2, 2, 2, 2],
            Swz::B3 => [3, 3, 3, 3],
            Swz::B0011 => [0, 0, 1, 1],
            Swz::B2233 => [2, 2, 3, 3],
            Swz::B1032 => [1, 0, 3, 2],
            Swz::B3210 => [3, 2, 1, 0],
            Swz::B0022 => [0, 0, 2, 2],
            Swz::B1100 => [1, 1, 0, 0],
            Swz::B2200 => [2, 2, 0, 0],
            Swz::B3300 => [3, 3, 0, 0],
            Swz::B2211 => [2, 2, 1, 1],
            Swz::B3311 => [3, 3, 1, 1],
            Swz::B1122 => [1, 1, 2, 2],
            Swz::B3322 => [3, 3, 2, 2],
            Swz::B0033 => [0, 0, 3, 3],
            Swz::B1133 => [1, 1, 3, 3],
        }
    }

    /// `bi_swizzle_from_byte_channels` (compiler.h:147-188): the swizzle
    /// that reads these bytes, if `enum bi_swizzle` has one.
    pub(super) fn swz_from_bytes(b: [u8; 4]) -> Option<Swz> {
        ALL_SWZ.iter().copied().find(|&s| swz_bytes(s) == b)
    }

    /// `bi_try_compose_swizzles(&ab, a, b)` (compiler.h:189-203): `a` read
    /// on top of `b`.
    fn compose_swz(a: Swz, b: Swz) -> Option<Swz> {
        let (a, b) = (swz_bytes(a), swz_bytes(b));
        swz_from_bytes([b[a[0] as usize], b[a[1] as usize], b[a[2] as usize], b[a[3] as usize]])
    }

    /// `bi_apply_swizzle` (compiler.h:214-253).
    pub(super) fn apply_swz(value: u32, s: Swz) -> u32 {
        let v = value.to_le_bytes();
        let b = swz_bytes(s);
        u32::from_le_bytes([v[b[0] as usize], v[b[1] as usize], v[b[2] as usize], v[b[3] as usize]])
    }

    /// `BI_SWIZZLE_B0 + n`: byte lane `n`.
    const fn lane(n: u8) -> Swz {
        match n {
            0 => Swz::B0,
            1 => Swz::B1,
            2 => Swz::B2,
            _ => Swz::B3,
        }
    }

    /// `swizzle - BI_SWIZZLE_B0` of a byte lane (`bi_swizzle_replicates_8`
    /// holds, as bi_opt_copy_prop.c:223 asserts); None for any other.
    const fn lane_of(s: Swz) -> Option<u8> {
        match s {
            Swz::B0 => Some(0),
            Swz::B1 => Some(1),
            Swz::B2 => Some(2),
            Swz::B3 => Some(3),
            _ => None,
        }
    }

    /// `bi_swizzle_replicates_16` (compiler.h:269-282).
    const fn replicates_16(s: Swz) -> bool {
        matches!(s, Swz::H00 | Swz::H11 | Swz::B0 | Swz::B1 | Swz::B2 | Swz::B3)
    }

    /// `bi_byte(idx, lane)` (compiler.h:426-435): the byte `lane` of what
    /// `idx` reads (`select_byte`, bi_opt_copy_prop.c:101-108).
    fn select_byte(i: Src, n: usize) -> Src {
        Src { swz: lane(swz_bytes(i.swz)[n]), ..i }
    }

    /// `bi_replace_index(old, repl)` (compiler.h:467-475): `repl`'s value
    /// with `old`'s modifiers and swizzle.
    fn replace_index(old: Src, repl: Src) -> Src {
        Src { idx: repl.idx, ..Src { discard: false, ..old } }
    }

    /// `bi_is_value_equiv` (compiler.h:562-574).
    fn value_equiv(a: &Src, b: &Src) -> bool {
        match (a.idx, b.idx) {
            (Idx::Const(x), Idx::Const(y)) => {
                apply_swz(x, a.swz) == apply_swz(y, b.swz) && a.abs == b.abs && a.neg == b.neg
            }
            _ => a.idx == b.idx && a.abs == b.abs && a.neg == b.neg && a.swz == b.swz,
        }
    }

    /// The SSA value an index names, at any word offset (`bi_is_ssa`, then
    /// `.value`).
    const fn ssa(i: Idx) -> Option<u16> {
        match i {
            Idx::Ssa(v, _) => Some(v),
            _ => None,
        }
    }

    const fn bits(s: &[Swz]) -> u32 {
        let mut m = 0;
        let mut k = 0;
        while k < s.len() {
            m |= 1 << s[k] as u32;
            k += 1;
        }
        m
    }

    const HALVES: u32 = bits(&[Swz::H00, Swz::H10, Swz::H01, Swz::H11]);
    const WORD_HALVES: u32 = bits(&[Swz::H01, Swz::H00, Swz::H11]);
    const LANES_8: u32 = bits(&[Swz::B0, Swz::B1, Swz::B2, Swz::B3]);

    /// `valhall_opcodes[op].exact` is not zero: the op has a Valhall entry
    /// at the time of these passes. A pseudo-op, an op `bi_lower_mkvec_swz`
    /// lowers, and the Bifrost compares `bi_emit_alu` selects (`FCMP.f32`,
    /// `FCMP.v2f16`, `ICMP.s32`, `ICMP.u32`, `ICMP.v2u16`, which
    /// `va_lower_isel` makes the `_OR` forms [`bir::Op`] names them by) have
    /// none.
    const fn exact(op: Op) -> bool {
        !matches!(
            op,
            Op::Nop
                | Op::Phi
                | Op::Collect
                | Op::Split
                | Op::FabsnegF32
                | Op::FabsnegV2f16
                | Op::FclampF32
                | Op::FclampV2f16
                | Op::DiscardB32
                | Op::SwzV2i16
                | Op::SwzV4i8
                | Op::MkvecV4i8
                | Op::FcmpOrF32 { .. }
                | Op::FcmpOrV2f16 { .. }
                | Op::IcmpOrS32 { .. }
                | Op::IcmpOrU32 { .. }
                | Op::IcmpOrV2u16 { .. }
        )
    }

    /// `bi_op_swizzles[op][s]` (the generated bi_swizzles.c, Mesa 26.2.1's
    /// build) for the ops without a Valhall entry ([`exact`]). A source
    /// Mesa's op does not have (the zero third source of a compare here)
    /// reads whole.
    const fn bifrost_swizzles(op: Op, s: usize) -> u32 {
        match (op, s) {
            (Op::Nop | Op::Phi | Op::Collect, _) => 0,
            (Op::FabsnegF32 | Op::DiscardB32, 0) | (Op::FcmpOrF32 { .. }, 0..=1) => WORD_HALVES,
            (Op::FabsnegV2f16, 0) | (Op::FcmpOrV2f16 { .. } | Op::IcmpOrV2u16 { .. }, 0..=1) => HALVES,
            (Op::SwzV2i16, 0) => bits(&[Swz::H00, Swz::H10, Swz::H11]),
            (Op::SwzV4i8, 0) => {
                bits(&[Swz::B1, Swz::B1032, Swz::B2, Swz::B3210, Swz::B0, Swz::B3, Swz::B0011, Swz::B2233])
            }
            (Op::MkvecV4i8, 0..=2) => bits(&[Swz::B2, Swz::B0]),
            (Op::MkvecV4i8, 3) => bits(&[Swz::B2, Swz::H01]),
            /* SPLIT_I32, FCLAMP_*, ICMP_S32, ICMP_U32 and the rest */
            _ => bits(&[Swz::H01]),
        }
    }

    /// `va_op_swizzles(op, s)` (bi_lower_swizzle.c:18-96): the swizzles the
    /// source takes, from its `va_src_info` ([`bir::src_info`]).
    const fn va_op_swizzles(op: Op, s: usize) -> u32 {
        if !exact(op) {
            return bifrost_swizzles(op, s);
        }
        let info = bir::src_info(op, s);
        let mut m = 0;
        if info.swizzle {
            m |= match info.bits {
                16 => HALVES,
                32 => WORD_HALVES,
                _ => 0,
            };
        }
        if info.lane {
            m |= match info.bits {
                8 => LANES_8,
                16 => bits(&[Swz::H00, Swz::H11]),
                _ => 0,
            };
        }
        if info.lanes {
            m |= LANES_8;
        }
        if info.halfswizzle {
            /* B00 B10 B20 B30, B01 B11 B21 B31, B02 B12 B22 B32, B03 B13 B23 B33 */
            m |= bits(&[
                Swz::B0,
                Swz::B1100,
                Swz::B2200,
                Swz::B3300,
                Swz::B0011,
                Swz::B1,
                Swz::B2211,
                Swz::B3311,
                Swz::B0022,
                Swz::B1122,
                Swz::B2,
                Swz::B3322,
                Swz::B0033,
                Swz::B1133,
                Swz::B2233,
                Swz::B3,
            ]);
        }
        if info.widen {
            m |= match info.bits {
                8 => bits(&[
                    Swz::H01,
                    Swz::B3210,
                    Swz::H00,
                    Swz::H11,
                    Swz::B0,
                    Swz::B1,
                    Swz::B2,
                    Swz::B3,
                    Swz::H10,
                    Swz::B1032,
                    Swz::B0011,
                    Swz::B2233,
                ]),
                /* H00 H10 H01 H11, B00 B11 B22 B33, B01 B20 B02 B31 B13 B23 */
                16 => {
                    HALVES | LANES_8 | bits(&[Swz::B0011, Swz::B2200, Swz::B0022, Swz::B3311, Swz::B1133, Swz::B2233])
                }
                32 => WORD_HALVES | LANES_8,
                _ => 0,
            };
        }
        if info.combine {
            m |= WORD_HALVES;
        }
        if m == 0 {
            m = bits(&[Swz::H01]);
        }
        m
    }

    /// `bi_op_supports_swizzle` (bi_lower_swizzle.c:98-105) at arch 10.
    pub(super) const fn supports(op: Op, s: usize, swz: Swz) -> bool {
        va_op_swizzles(op, s) & (1 << swz as u32) != 0
    }

    /* ---- bi_lower_swizzle (bi_lower_swizzle.c) ---- */

    /// `ins->dest[0]` of an instruction: with no destination, the builder's
    /// `dest` array is its `src` array (bi_builder.h: `I->src = I->dest +
    /// nr_dests`), so the first source.
    fn dest0_swz(i: &Ins) -> Swz {
        if i.nd > 0 {
            i.dest[0].swz
        } else {
            i.src[0].swz
        }
    }

    /// `va_op_dest_modifier_does_convert` (valhall.h:165-177).
    const fn dest_does_convert(op: Op) -> bool {
        matches!(op, Op::FaddF32 | Op::FaddLscaleF32 | Op::FabsnegF32 | Op::FmaF32)
    }

    /// One bit per SSA value (`BITSET_WORD *`), [`Prog::value_count`]'s
    /// bits in the scratch arena.
    struct Bits<'s>(&'s mut [u64]);

    impl Bits<'_> {
        fn set(&mut self, v: u16) {
            if let Some(w) = self.0.get_mut(v as usize / 64) {
                *w |= 1 << (v % 64);
            }
        }
        fn test(&self, v: u16) -> bool {
            self.0.get(v as usize / 64).is_some_and(|w| w & 1 << (v % 64) != 0)
        }
    }

    /// `bi_instr_replicates` (bi_lower_swizzle.c:161-221): the 16-bit
    /// result's two halves are equal.
    fn replicates(i: &Ins, rep: &Bits<'_>) -> bool {
        match i.op {
            Op::MkvecV2i16 | Op::V2f32ToV2f16 => return value_equiv(&i.src[0], &i.src[1]),
            Op::FrcpF16 | Op::FrsqF16 => return false,
            _ => {}
        }
        if bir::props(i.op).msg != Msg::None || size(i.op) != 16 {
            return false;
        }
        i.srcs().iter().all(|s| match s.idx {
            Idx::Null => true,
            _ if replicates_16(s.swz) => true,
            Idx::Ssa(v, _) if rep.test(v) => true,
            Idx::Const(c) => c & 0xffff == c >> 16,
            _ => false,
        })
    }

    /// `bi_lower_swizzle` (bi_lower_swizzle.c:223-271): a source swizzle
    /// the op does not take ([`supports`]) is applied to a constant
    /// (:132-137), dropped when the op writes a 16-bit scalar of a
    /// replicated half (:142-146), or moved into a `SWZ.v4i8` before the
    /// instruction (:148-158); an `FCLAMP.v2f16`'s swizzle moves into a
    /// `SWZ.v2i16` after it (:112-122). Then a `SWZ.v2i16` of a replicated
    /// 16-bit value is a `MOV.i32` (:251-255) and every destination swizzle
    /// but a converting op's is the identity (:257-267).
    pub fn lower_swizzle(p: &mut Prog<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
        let mut k = 0;
        while k < p.n {
            /* `bi_foreach_instr_global_safe`: the walk goes on at the
             * instruction that followed this one */
            let mut next = k + 1;
            let op = p.ins[k].op;
            /* bi_lower_mkvec_swz takes care of these (:227-232) */
            if matches!(op, Op::MkvecV2i16 | Op::SwzV2i16 | Op::SwzV4i8 | Op::MkvecV4i8) {
                k = next;
                continue;
            }
            for s in 0..p.ins[k].ns as usize {
                let src = p.ins[k].src[s];
                if src.idx == Idx::Null || src.swz == Swz::H01 {
                    continue;
                }
                if op == Op::FclampV2f16 {
                    let tmp = p.temp()?;
                    let dest = p.ins[k].dest[0];
                    let swizzled = replace_index(src, Src::ssa(tmp));
                    p.ins[k].src[0].swz = Swz::H01;
                    p.ins[k].dest[0] = Dest::ssa(tmp);
                    p.insert_after(k, Ins::new(Op::SwzV2i16, &[dest], &[swizzled]))?;
                    next += 1;
                } else if supports(op, s, src.swz) {
                    /* the op takes it (:124-125) */
                } else if let Idx::Const(c) = src.idx {
                    p.ins[k].src[s] = Src { idx: Idx::Const(apply_swz(c, src.swz)), swz: Swz::H01, ..src };
                } else if dest0_swz(&p.ins[k]) == Swz::H00 && src.swz == Swz::H00 {
                    p.ins[k].src[s].swz = Swz::H01;
                } else {
                    let tmp = p.temp()?;
                    let stripped = Src { abs: false, neg: false, discard: false, ..src };
                    p.insert(k, Ins::new(Op::SwzV4i8, &[Dest::ssa(tmp)], &[stripped]))?;
                    k += 1;
                    next += 1;
                    p.ins[k].src[s] = Src { swz: Swz::H01, ..replace_index(src, Src::ssa(tmp)) };
                }
            }
            k = next;
        }
        let words = p.value_count().div_ceil(64);
        let mut rep = Bits(scratch.alloc_filled(words, 0u64).map_err(|_| MaliError::OutOfScratch)?);
        for i in p.ins[..p.n].iter_mut() {
            if i.nd > 0 && replicates(i, &rep) {
                if let Some(v) = ssa(i.dest[0].idx) {
                    rep.set(v);
                }
            }
            if i.op == Op::SwzV2i16 && ssa(i.src[0].idx).is_some_and(|v| rep.test(v)) {
                i.op = Op::MovI32;
                i.src[0].swz = Swz::H01;
            }
            if dest_does_convert(i.op) {
                continue;
            }
            if i.nd > 0 {
                i.dest[0].swz = Swz::H01;
            }
        }
        Ok(())
    }

    /* ---- bi_opt_copy_prop (bi_opt_copy_prop.c) ---- */

    /// `bi_reads_fau` (bi_opt_copy_prop.c:13-22). `arriving`: the source
    /// `bi_opt_word_prop` is at, on its first run after `bi_opt_push_ubo`.
    /// Mesa's pushed word reaches its users as an SSA value (the push makes
    /// a `COLLECT` of FAU words of the `LOAD`, which the walk's `SPLIT` of
    /// it turns into moves) that this very walk replaces source by source,
    /// so at source `s` only the earlier ones read it as FAU yet (and never
    /// a staging source, which keeps its value). Here `fau::push_ubo` has
    /// already written the word into every source.
    fn reads_fau(i: &Ins, arriving: Option<usize>) -> bool {
        i.srcs().iter().enumerate().any(|(t, x)| match x.idx {
            Idx::Lut(_) | Idx::Special(..) => true,
            Idx::Uniform(_) => arriving.is_none_or(|s| t < s && !i.is_staging_src(t)),
            _ => false,
        })
    }

    fn oos<T>(_: T) -> MaliError {
        MaliError::OutOfScratch
    }

    /// `bi_opt_word_prop` (bi_opt_copy_prop.c:24-99).
    fn word_prop(p: &mut Prog<'_>, scratch: &Arena<'_>, after_push: bool) -> Result<(), MaliError> {
        /* a SPLIT of a COLLECT is moves of its sources (:27-56); a
         * COLLECT of one source and a SPLIT of one destination are moves */
        /* one entry a value (`calloc(..., ctx->ssa_alloc)`): this pass makes none */
        let collects = scratch.alloc_filled(p.ssa_alloc as usize, false).map_err(oos)?;
        let mut k = 0;
        while k < p.n {
            let i = p.ins[k];
            match i.op {
                Op::Collect => {
                    if i.ns == 1 {
                        p.ins[k].op = Op::MovI32;
                    }
                    if let Some(c) = ssa(i.dest[0].idx).and_then(|v| collects.get_mut(v as usize)) {
                        *c = true;
                    }
                }
                Op::Split => {
                    if i.nd == 1 {
                        p.ins[k].op = Op::MovI32;
                    }
                    let Some(v) = ssa(i.src[0].idx).filter(|&v| collects.get(v as usize) == Some(&true)) else {
                        k += 1;
                        continue;
                    };
                    let c = p.ins[..k]
                        .iter()
                        .rev()
                        .find(|c| ssa(c.dest[0].idx) == Some(v))
                        .copied()
                        .ok_or(MaliError::Defect(super::super::Defect::Vector))?;
                    for d in 0..i.nd as usize {
                        if d >= c.ns as usize {
                            return Err(MaliError::Defect(super::super::Defect::Vector));
                        }
                        p.insert(k, Ins::new(Op::MovI32, &[i.dest[d]], &[c.src[d]]))?;
                        k += 1;
                    }
                    p.remove(k);
                    continue;
                }
                _ => {}
            }
            k += 1;
        }
        /* each move's value replaces its uses, a chain in one step (:60-96) */
        let replacement = scratch.alloc_filled(p.ssa_alloc as usize, Src::NULL).map_err(oos)?;
        for k in 0..p.n {
            let i = p.ins[k];
            if i.op == Op::MovI32 && !matches!(i.src[0].idx, Idx::Reg(_)) {
                let mut r = i.src[0];
                if let Some(c) = ssa(r.idx).and_then(|v| replacement.get(v as usize)) {
                    if c.idx != Idx::Null {
                        r = *c;
                    }
                }
                if let Some(d) = ssa(i.dest[0].idx).and_then(|v| replacement.get_mut(v as usize)) {
                    *d = r;
                }
            }
            for s in 0..i.ns as usize {
                let u = p.ins[k].src[s];
                let Some(v) = ssa(u.idx) else { continue };
                if p.ins[k].is_staging_src(s) {
                    continue;
                }
                let r = replacement.get(v as usize).copied().unwrap_or(Src::NULL);
                if matches!(r.idx, Idx::Const(_)) && reads_fau(&p.ins[k], after_push.then_some(s)) {
                    continue;
                }
                if r.idx != Idx::Null {
                    p.ins[k].src[s] = replace_index(u, r);
                }
            }
        }
        Ok(())
    }

    /// `struct byte_prop_entry` (bi_opt_copy_prop.c:110-113): what a move,
    /// a swizzle or a vector construction defines, as one word (`word`,
    /// null when none) and as four bytes.
    #[derive(Clone, Copy)]
    struct Entry {
        present: bool,
        /// The word offset of the destination (`byte_prop_ht_key`).
        off: u8,
        word: Src,
        bytes: [Src; 4],
    }

    impl Entry {
        const NONE: Entry = Entry { present: false, off: 0, word: Src::NULL, bytes: [Src::NULL; 4] };
    }

    /// `get_byte_prop_entry` (:138-150).
    fn entry(ht: &[Entry], i: Idx) -> Option<&Entry> {
        let Idx::Ssa(v, off) = i else { return None };
        ht.get(v as usize).filter(|e| e.present && e.off == off)
    }

    /// `entry_bytes_as_word` (:152-190): the bytes `swz` reads as one
    /// swizzled word, or [`Src::NULL`]. A byte that is not a lane (a
    /// register byte left out) makes none (Mesa asserts it away).
    fn bytes_as_word(e: &Entry, swz: Swz) -> Src {
        let b = swz_bytes(swz);
        let word = e.bytes[b[0] as usize];
        if let Idx::Const(_) = word.idx {
            let mut value = 0u32;
            for (i, &n) in b.iter().enumerate() {
                let x = e.bytes[n as usize];
                let Idx::Const(c) = x.idx else { return Src::NULL };
                value |= (apply_swz(c, x.swz) & 0xff) << (i * 8);
            }
            return Src::of(Idx::Const(value));
        }
        let mut ch = [0u8; 4];
        for (i, &n) in b.iter().enumerate() {
            let x = e.bytes[n as usize];
            /* `bi_is_word_equiv` (compiler.h:553-557) */
            if x.idx != word.idx || x.idx == Idx::Null {
                return Src::NULL;
            }
            let Some(l) = lane_of(x.swz) else { return Src::NULL };
            ch[i] = l;
        }
        match swz_from_bytes(ch) {
            Some(s) => Src { swz: s, ..word },
            None => Src::NULL,
        }
    }

    /// `entry_as_word` (:192-214): the bytes first, then the entry's word
    /// with `swz` composed on top.
    fn as_word(e: &Entry, swz: Swz) -> Src {
        let w = bytes_as_word(e, swz);
        if w.idx != Idx::Null || e.word.idx == Idx::Null {
            return w;
        }
        match compose_swz(swz, e.word.swz) {
            Some(s) => Src { swz: s, ..e.word },
            None => Src::NULL,
        }
    }

    /// `chase_bytes` (:216-239): each byte back through the entries to the
    /// byte that made it, then the word they form.
    fn chase_bytes(e: &mut Entry, ht: &[Entry]) -> bool {
        let mut progress = false;
        for i in 0..4 {
            while let Some(n) = lane_of(e.bytes[i].swz) {
                let Some(src) = entry(ht, e.bytes[i].idx) else { break };
                let b = src.bytes[n as usize];
                if b.idx == Idx::Null {
                    break;
                }
                progress = true;
                e.bytes[i] = b;
            }
        }
        e.word = bytes_as_word(e, Swz::H01);
        progress
    }

    /// `chase_word` (:241-286): the word back through the entries' words,
    /// the swizzles composed, as long as they form a swizzle.
    fn chase_word(e: &mut Entry, ht: &[Entry]) -> bool {
        let mut src = e.word;
        let mut sb = swz_bytes(src.swz);
        let mut progress = false;
        loop {
            let Some(se) = entry(ht, src.idx) else { return progress };
            if se.word.idx == Idx::Null {
                return progress;
            }
            if let Idx::Const(c) = se.word.idx {
                /* the word is H01 (:260) */
                let c = apply_swz(c, se.word.swz);
                let mut value = 0u32;
                for (i, &n) in sb.iter().enumerate() {
                    value |= ((c >> (n * 8)) & 0xff) << (i * 8);
                }
                e.word = Src::of(Idx::Const(value));
                return true;
            }
            let eb = swz_bytes(se.word.swz);
            for n in sb.iter_mut() {
                *n = eb[*n as usize];
            }
            if let Some(s) = swz_from_bytes(sb) {
                progress = true;
                e.word = Src { swz: s, ..se.word };
            }
            src = se.word;
        }
    }

    /// `bi_count_read_registers(I, s) == 1` (bir.c:67-84), with BLEND's
    /// dual-source colour (`sr_count_2`, never one register).
    fn reads_one(i: &Ins, s: usize) -> bool {
        !(matches!(i.op, Op::Blend { .. }) && s == 4) && i.count_read(s) == 1
    }

    /// `byte_chase_instr_srcs` (:288-321): a source an entry defines reads
    /// the word it is, swizzled, where the op takes that swizzle.
    fn chase_srcs(i: &mut Ins, ht: &[Entry]) {
        for s in 0..i.ns as usize {
            if !reads_one(i, s) {
                continue;
            }
            let Some(e) = entry(ht, i.src[s].idx) else { continue };
            let repl = as_word(e, i.src[s].swz);
            if repl.idx == Idx::Null || !supports(i.op, s, repl.swz) {
                continue;
            }
            if i.is_staging_src(s) && !matches!(repl.idx, Idx::Ssa(..)) {
                continue;
            }
            if matches!(repl.idx, Idx::Const(_)) && reads_fau(i, None) {
                continue;
            }
            i.src[s] = replace_index(Src { swz: repl.swz, ..i.src[s] }, repl);
        }
    }

    /// `byte_chase_add_swz_instr` (:323-361) for a `MOV.i32` or a `SWZ`:
    /// its entry, and its source rewritten to the word chased, the op the
    /// swizzle's (`MOV` for none, `SWZ.v2i16` for halves, else `SWZ.v4i8`).
    fn add_swz(i: &mut Ins, ht: &mut [Entry]) {
        if matches!(i.src[0].idx, Idx::Reg(_)) {
            return;
        }
        let Idx::Ssa(v, off) = i.dest[0].idx else { return };
        let mut e =
            Entry { present: true, off, word: Src::NULL, bytes: [0, 1, 2, 3].map(|n| select_byte(i.src[0], n)) };
        let mut progress = chase_bytes(&mut e, ht);
        if e.word.idx == Idx::Null {
            e.word = i.src[0];
            progress = chase_word(&mut e, ht);
        }
        if let Some(slot) = ht.get_mut(v as usize) {
            *slot = e;
        }
        if !progress || e.word.idx == Idx::Null {
            return;
        }
        i.src[0] = e.word;
        i.op = match e.word.swz {
            Swz::H01 => Op::MovI32,
            Swz::H00 | Swz::H10 | Swz::H11 => Op::SwzV2i16,
            _ => Op::SwzV4i8,
        };
    }

    /// `bi_imm_u8(0)` (compiler.h:494-498).
    const ZERO_BYTE: Src = Src { swz: Swz::B0, ..Src::of(Idx::Const(0)) };

    /// `byte_chase_add_vec_instr` (:363-431) for the vector constructions
    /// here: its entry, and, when a byte chased back, a `MKVEC.v4i8` of the
    /// bytes in its place.
    fn add_vec(p: &mut Prog<'_>, k: usize, ht: &mut [Entry]) -> Result<(), MaliError> {
        let i = p.ins[k];
        let s = i.src;
        let bytes = match i.op {
            Op::MkvecV2i16 => [select_byte(s[0], 0), select_byte(s[0], 1), select_byte(s[1], 0), select_byte(s[1], 1)],
            Op::MkvecV2i8 => [s[0], s[1], select_byte(s[2], 0), select_byte(s[2], 1)],
            Op::MkvecV4i8 => [s[0], s[1], s[2], s[3]],
            Op::U16ToU32 => [select_byte(s[0], 0), select_byte(s[0], 1), ZERO_BYTE, ZERO_BYTE],
            _ => return Err(MaliError::Defect(super::super::Defect::Vector)),
        };
        let Idx::Ssa(v, off) = i.dest[0].idx else { return Ok(()) };
        let mut e = Entry { present: true, off, word: Src::NULL, bytes: [Src::NULL; 4] };
        for (b, x) in e.bytes.iter_mut().zip(bytes) {
            if !matches!(x.idx, Idx::Reg(_)) {
                *b = x;
            }
        }
        let progress = chase_bytes(&mut e, ht);
        if let Some(slot) = ht.get_mut(v as usize) {
            *slot = e;
        }
        if progress {
            p.insert(k, Ins::new(Op::MkvecV4i8, &[i.dest[0]], &e.bytes))?;
            p.remove(k + 1);
        }
        Ok(())
    }

    /// `bi_opt_byte_prop` (:433-485).
    fn byte_prop(p: &mut Prog<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
        let ht = scratch.alloc_filled(p.ssa_alloc as usize, Entry::NONE).map_err(oos)?;
        for k in 0..p.n {
            match p.ins[k].op {
                Op::MkvecV2i16 | Op::MkvecV2i8 | Op::MkvecV4i8 | Op::U16ToU32 => add_vec(p, k, ht)?,
                Op::MovI32 | Op::SwzV2i16 | Op::SwzV4i8 => add_swz(&mut p.ins[k], ht),
                _ => chase_srcs(&mut p.ins[k], ht),
            }
        }
        Ok(())
    }

    /// `bi_opt_copy_prop` (bi_opt_copy_prop.c:487-492): the word
    /// propagation (a move's value replaces its uses, a `SPLIT` of a
    /// `COLLECT` its moves), then the byte propagation (a byte or a
    /// swizzled word chased back through moves, swizzles and vector
    /// constructions). `after_push`: the first run after
    /// `bi_opt_push_ubo` (see [`reads_fau`]).
    pub fn copy_prop(p: &mut Prog<'_>, scratch: &Arena<'_>, after_push: bool) -> Result<(), MaliError> {
        word_prop(p, scratch, after_push)?;
        byte_prop(p, scratch)
    }

    /* ---- bi_opt_constant_fold (bi_opt_constant_fold.c) ---- */

    /// `bi_fold_constant` (bi_opt_constant_fold.c:22-74): the value of an
    /// instruction whose sources are all constants, for the ops it folds
    /// (the swizzles and vector constructions, `LSHIFT_OR.i32` without a
    /// `not`, `F32_TO_U32`), or None.
    pub fn fold_constant(i: &Ins) -> Option<u32> {
        let mut v = [0u32; 4];
        for (s, x) in i.srcs().iter().enumerate() {
            let Idx::Const(c) = x.idx else { return None };
            if let Some(slot) = v.get_mut(s) {
                *slot = apply_swz(c, x.swz);
            }
        }
        let [a, b, c, d] = v;
        match i.op {
            Op::SwzV2i16 => Some(a),
            Op::MkvecV2i16 => Some(b << 16 | (a & 0xffff)),
            Op::MkvecV4i8 => Some(d << 24 | (c & 0xff) << 16 | (b & 0xff) << 8 | (a & 0xff)),
            Op::MkvecV2i8 => Some(c << 16 | (b & 0xff) << 8 | (a & 0xff)),
            /* `not_result` is not modelled: never set here */
            Op::LshiftOrI32 if !i.src[0].neg && !i.src[1].neg => Some(a << (c & 0x1f) | b),
            Op::F32ToU32 => Some(f32_to_u32(f32::from_bits(a))),
            _ => None,
        }
    }

    /// `(f >= 0.0) ? (uint32_t)f : 0` (:63-64) as Mesa's x86-64 build runs
    /// it: the C conversion of a float of 2^32 or more is undefined, and
    /// gcc truncates through a 64-bit `cvttss2si`, whose result for 2^63
    /// and above is 0x8000_0000_0000_0000.
    fn f32_to_u32(f: f32) -> u32 {
        const TWO_63: f32 = 9_223_372_036_854_775_808.0;
        if f.is_nan() || f < 0.0 || f >= TWO_63 {
            0
        } else {
            f as u64 as u32
        }
    }

    /// `bi_opt_constant_fold` (:76-96): each instruction [`fold_constant`]
    /// folds is a `MOV.i32` of its value after it, the instruction removed.
    /// Whether any was.
    pub fn constant_fold(p: &mut Prog<'_>) -> Result<bool, MaliError> {
        let mut progress = false;
        let mut k = 0;
        while k < p.n {
            let Some(v) = fold_constant(&p.ins[k]) else {
                k += 1;
                continue;
            };
            if p.ins[k].nd != 1 {
                return Err(MaliError::Defect(super::super::Defect::Operand));
            }
            let dest = p.ins[k].dest[0];
            p.insert_after(k, Ins::new(Op::MovI32, &[dest], &[Src::of(Idx::Const(v))]))?;
            p.remove(k);
            /* the move is not folded again: the walk goes on after it */
            k += 1;
            progress = true;
        }
        Ok(progress)
    }

    #[cfg(test)]
    mod tests {
        use super::super::{cse, dce};
        use super::*;
        use crate::shaderc::online::arena::Arena;

        fn k(c: u32) -> Src {
            Src::of(Idx::Const(c))
        }

        fn v(n: u16) -> Src {
            Src::ssa(n)
        }

        fn reg(r: u8) -> Src {
            Src::of(Idx::Reg(r))
        }

        const R0: Dest = Dest { idx: Idx::Reg(0), swz: Swz::H01 };

        fn i(op: Op, d: &[u16], s: &[Src]) -> Ins {
            let d: Vec<Dest> = d.iter().map(|&x| Dest::ssa(x)).collect();
            Ins::new(op, &d, s)
        }

        /// `bi_imm_u16` (compiler.h:500-504).
        fn u16(c: u32) -> Src {
            k(c).swz(Swz::H00)
        }

        /// `bi_byte(idx, n)` of a whole word (compiler.h:426-435).
        fn byte(x: Src, n: usize) -> Src {
            select_byte(x, n)
        }

        /// Run `pass` on the instructions `prog` (values below `values`
        /// defined or read), one block; the instructions after it.
        fn run(prog: &[Ins], values: u16, pass: impl FnOnce(&mut Prog<'_>, &Arena<'_>)) -> Vec<Ins> {
            let mut buf = vec![Ins::NOP; 64];
            let mut mem = vec![0u8; 1 << 20];
            let a = Arena::new(&mut mem);
            let mut p = Prog::new(&mut buf);
            p.ssa_alloc = values;
            for x in prog {
                p.push(*x).expect("room");
            }
            pass(&mut p, &a);
            p.as_slice().to_vec()
        }

        fn lower(prog: &[Ins], values: u16) -> Vec<Ins> {
            run(prog, values, |p, a| lower_swizzle(p, a).expect("lowers"))
        }

        fn prop(prog: &[Ins], values: u16, after_push: bool) -> Vec<Ins> {
            run(prog, values, |p, a| copy_prop(p, a, after_push).expect("propagates"))
        }

        /* ---- bi_opt_mod_prop_forward ---- */

        /// An fneg folds into `FMA_RSCALE.f32`'s operand and an fabs into
        /// `FADD_LSCALE.f32`'s (their Bifrost entries' `neg0`, `abs1`); not
        /// into `FLOGD.f32` or `FREXPE.f32`, whose entries take none.
        #[test]
        fn a_modifier_folds_into_the_transcendental_scales() {
            let neg = |x: Src| Src { neg: true, ..x };
            let abs = |x: Src| Src { abs: true, ..x };
            let prog = [
                i(Op::FabsnegF32, &[1], &[neg(reg(0))]),
                i(Op::FmaRscaleF32, &[2], &[v(1), k(0x3f80_0000), neg(k(0)), k(24)]),
                i(Op::FabsnegF32, &[3], &[abs(reg(1))]),
                i(Op::FaddLscaleF32, &[4], &[neg(k(0x3f80_0000)), v(3)]),
                i(Op::FlogdF32, &[5], &[v(3)]),
                i(Op::FrexpeF32 { log: true }, &[6], &[v(1)]),
            ];
            let out = run(&prog, 7, |p, _| super::super::mod_prop_forward(p).unwrap());
            assert_eq!(out[1].src[0], neg(reg(0)));
            assert_eq!(out[3].src[1], abs(reg(1)));
            assert_eq!((out[4].src[0], out[5].src[0]), (v(3), v(1)));
        }

        /// An fneg or fabs stays out of `F32_TO_S32`: its opcode props have
        /// no `abs0` or `neg0` (bi_opt_mod_props.c:38-63 read them), so the
        /// `FABSNEG.f32` stays its source.
        #[test]
        fn a_modifier_stays_out_of_f32_to_s32() {
            let neg = |x: Src| Src { neg: true, ..x };
            let abs = |x: Src| Src { abs: true, ..x };
            let prog = [
                i(Op::FabsnegF32, &[1], &[neg(reg(0))]),
                i(Op::F32ToS32, &[2], &[v(1)]),
                i(Op::FabsnegF32, &[3], &[abs(reg(1))]),
                i(Op::F32ToS32Rte, &[4], &[v(3)]),
            ];
            let out = run(&prog, 5, |p, _| super::super::mod_prop_forward(p).unwrap());
            assert_eq!((out[1].src[0], out[3].src[0]), (v(1), v(3)));
        }

        /// `U32_TO_F32` and `S32_TO_F32` of a `U16_TO_U32` are `U16_TO_F32`
        /// of its half (`bi_fuse_small_int_to_f32`); `S32_TO_F32` of an
        /// `S16_TO_S32` would be `S16_TO_F32`, which the BIR has not.
        #[test]
        fn a_small_integer_s_conversion_to_fp32_is_one() {
            let half = reg(0).swz(Swz::H11);
            let prog = [i(Op::U16ToU32, &[1], &[half]), i(Op::U32ToF32, &[2], &[v(1)]), i(Op::S32ToF32, &[3], &[v(1)])];
            let out = run(&prog, 4, |p, _| super::super::mod_prop_forward(p).unwrap());
            assert_eq!(&out[1..], [i(Op::U16ToF32, &[2], &[half]), i(Op::U16ToF32, &[3], &[half])]);
            let prog = [i(Op::S16ToS32, &[1], &[half]), i(Op::S32ToF32, &[2], &[v(1)])];
            let mut r = Ok(());
            run(&prog, 3, |p, _| r = super::super::mod_prop_forward(p));
            assert_eq!(r, Err(MaliError::BirLacksOp));
        }

        /* ---- bi_lower_mkvec_swz's byte forms, va_lower_mov_imm ---- */

        fn lower_mkvec(prog: &[Ins], values: u16) -> Result<Vec<Ins>, MaliError> {
            let mut r = Ok(());
            let out = run(prog, values, |p, _| r = super::super::lower_mkvec_swz(p));
            r.map(|()| out)
        }

        /// Two halves' bytes in order are a `MKVEC.v2i16` of the halves
        /// (`bi_i8_pair_as_i16`; the copy of a two-word fp16 colour that
        /// `bi_opt_copy_prop` makes a `MKVEC.v4i8`, algfold_192_predlive).
        #[test]
        fn a_byte_vector_of_two_halves_is_a_mkvec_of_them() {
            let prog =
                [i(Op::MkvecV4i8, &[3], &[v(1).swz(Swz::B0), v(1).swz(Swz::B1), v(2).swz(Swz::B0), v(2).swz(Swz::B1)])];
            let out = lower_mkvec(&prog, 4).unwrap();
            assert_eq!(out, [i(Op::MkvecV2i16, &[3], &[v(1).swz(Swz::H00), v(2).swz(Swz::H00)])]);
        }

        /// Four constant bytes are one `MOV.i32`; a word's bytes in a
        /// 16-bit order are its `SWZ.v2i16` (`IADD.v2u16 x.h10, 0`).
        #[test]
        fn constant_and_half_swizzled_byte_vectors_are_one_move() {
            let prog = [i(
                Op::MkvecV4i8,
                &[3],
                &[k(1).swz(Swz::B0), k(2).swz(Swz::B0), k(0x300).swz(Swz::B1), k(4).swz(Swz::B0)],
            )];
            assert_eq!(lower_mkvec(&prog, 4).unwrap(), [i(Op::MovI32, &[3], &[k(0x0403_0201)])]);
            let prog = [i(Op::SwzV2i16, &[3], &[v(1).swz(Swz::H10)])];
            assert_eq!(lower_mkvec(&prog, 4).unwrap(), [i(Op::IaddV2u16, &[3], &[v(1).swz(Swz::H10), k(0)])]);
        }

        /// A byte with three zero bytes above it is `U8_TO_U32` of the byte;
        /// a byte and a byte of the same word in bytes 0 and 2, zeros
        /// between, is `V2U8_TO_V2U16` of the word's half swizzle (`b13`,
        /// which `enum bi_swizzle` names `B1133`), never another form.
        #[test]
        fn a_byte_vector_of_two_zero_extended_bytes_is_v2u8_to_v2u16() {
            let prog =
                [i(Op::MkvecV4i8, &[3], &[v(1).swz(Swz::B1), k(0).swz(Swz::B0), k(0).swz(Swz::B0), k(0).swz(Swz::B0)])];
            assert_eq!(lower_mkvec(&prog, 4).unwrap(), [i(Op::U8ToU32, &[3], &[v(1).swz(Swz::B1)])]);
            let prog =
                [i(Op::MkvecV4i8, &[3], &[v(1).swz(Swz::B1), k(0).swz(Swz::B0), v(1).swz(Swz::B3), k(0).swz(Swz::B0)])];
            assert_eq!(lower_mkvec(&prog, 4).unwrap(), [i(Op::V2u8ToV2u16, &[3], &[v(1).swz(Swz::B1133)])]);
            /* the same byte twice is the half swizzle `b22` */
            let prog =
                [i(Op::MkvecV4i8, &[3], &[v(1).swz(Swz::B2), k(0).swz(Swz::B0), v(1).swz(Swz::B2), k(0).swz(Swz::B0)])];
            assert_eq!(lower_mkvec(&prog, 4).unwrap(), [i(Op::V2u8ToV2u16, &[3], &[v(1).swz(Swz::B2)])]);
        }

        /// A swizzle of one word's bytes that is no 16-bit one is
        /// `LSHIFT_OR.v4i8 x.swz, 0, 0` when the op's 8-bit widen takes the
        /// swizzle (bi_lower_mkvec_swz.c:160-166): the replications and
        /// `b0011`, `b2233`, `b1032`, `b3210`. Another (`b0022`, a half
        /// swizzle only) is two `MKVEC.v2i8`, the last form.
        #[test]
        fn a_byte_swizzle_of_one_word_is_lshift_or_v4i8() {
            for swz in [Swz::B2233, Swz::B0011, Swz::B1032, Swz::B3210, Swz::B1, Swz::B3] {
                let prog = [i(Op::SwzV4i8, &[3], &[v(1).swz(swz)])];
                assert_eq!(lower_mkvec(&prog, 4).unwrap(), [i(Op::LshiftOrV4i8, &[3], &[v(1).swz(swz), k(0), k(0)])]);
            }
            let b = |n| v(1).swz(n);
            let prog = [i(Op::MkvecV4i8, &[3], &[b(Swz::B1), b(Swz::B0), b(Swz::B3), b(Swz::B2)])];
            assert_eq!(
                lower_mkvec(&prog, 4).unwrap(),
                [i(Op::LshiftOrV4i8, &[3], &[v(1).swz(Swz::B1032), k(0), k(0)])]
            );
            let prog = [i(Op::SwzV4i8, &[3], &[v(1).swz(Swz::B0022)])];
            let out = lower_mkvec(&prog, 4).unwrap();
            assert_eq!(
                out,
                [
                    i(Op::MkvecV2i8, &[4], &[b(Swz::B2), b(Swz::B2), k(0)]),
                    i(Op::MkvecV2i8, &[3], &[b(Swz::B0), b(Swz::B0), v(4)]),
                ]
            );
        }

        /// `va_lower_isel`: a `MUX` of unswizzled sources is the `CSEL` of
        /// its size, `.eq mask, 0, a, b`; a swizzled one stays a `MUX`.
        #[test]
        fn an_unswizzled_mux_is_the_csel_of_its_size() {
            let eq = bir::Cmpf::Eq;
            let prog = [i(Op::MuxI32, &[4], &[v(1), v(2), v(3)]), i(Op::MuxV2i16, &[5], &[v(1), v(2), v(3)])];
            let out = run(&prog, 6, |p, _| super::super::lower_isel(p).unwrap());
            assert_eq!(
                out,
                [
                    i(Op::CselU32 { cmpf: eq }, &[4], &[v(3), k(0), v(1), v(2)]),
                    i(Op::CselV2u16 { cmpf: eq }, &[5], &[v(3), k(0), v(1), v(2)]),
                ]
            );
            let prog = [i(Op::MuxV2i16, &[5], &[v(1), v(2), v(3).swz(Swz::H00)])];
            assert_eq!(run(&prog, 6, |p, _| super::super::lower_isel(p).unwrap()), prog);
        }

        /// The lowered form stays in the block of the instruction it
        /// replaces (`bi_before_instr(I)`, bi_lower_mkvec_swz.c:290-298),
        /// also when that instruction ends its block and the next block
        /// follows it: the else side's `MKVEC.v4i8` of a texture result
        /// (negcmp_branch) became a `U16_TO_U32` of the block after the
        /// `if`, ahead of the phi that reads it from the else side, and the
        /// register allocation found that value with no register
        /// (`Defect::Unallocated`, issue #11855).
        #[test]
        fn a_byte_vector_ending_a_block_is_lowered_in_its_block() {
            let mut buf = vec![Ins::NOP; 8];
            let mut p = Prog::new(&mut buf);
            p.ssa_alloc = 4;
            p.push(i(
                Op::MkvecV4i8,
                &[2],
                &[v(1).swz(Swz::B0), v(1).swz(Swz::B1), k(0).swz(Swz::B0), k(0).swz(Swz::B1)],
            ))
            .expect("room");
            p.cur = p.new_block().expect("room");
            p.push(i(Op::MovI32, &[3], &[v(2)])).expect("room");
            super::super::lower_mkvec_swz(&mut p).expect("lowers");
            assert_eq!(p.as_slice()[0].op, Op::U16ToU32);
            assert_eq!((p.block_start(0), p.block_end(0)), (0, 1));
            assert_eq!((p.block_start(1), p.block_end(1)), (1, 2));
        }

        /// `va_lower_mov_imm`: a `MOV.i32` of a constant is `IADD_IMM.i32
        /// 0x0, #c` (deqp_colourpair_rnd_fs_ck_madd's fp16 constant pairs,
        /// `IADD_IMM.i32 r1, 0x0, #0x3C003400`).
        #[test]
        fn a_move_of_a_constant_is_an_add_immediate() {
            let prog = [i(Op::MovI32, &[1], &[k(0x3c00_3400)])];
            let out = run(&prog, 2, |p, _| super::super::fuse_add_imm(p));
            assert_eq!(out, [i(Op::IaddImmI32(0x3c00_3400), &[1], &[k(0)])]);
        }

        /* ---- compiler.h's swizzle helpers ---- */

        #[test]
        fn every_swizzle_round_trips_through_its_bytes() {
            for s in ALL_SWZ {
                assert_eq!(swz_from_bytes(swz_bytes(s)), Some(s));
            }
            /* no `enum bi_swizzle` reads bytes 0, 1, 1, 0 */
            assert_eq!(swz_from_bytes([0, 1, 1, 0]), None);
            assert_eq!(apply_swz(0xCAFE_BABE, Swz::H10), 0xBABE_CAFE);
            assert_eq!(apply_swz(0xCAFE_BABE, Swz::B3210), 0xBEBA_FECA);
            /* a half of a half: H10 on top of H10 reads the word itself */
            assert_eq!(compose_swz(Swz::H10, Swz::H10), Some(Swz::H01));
            assert_eq!(compose_swz(Swz::H00, Swz::H11), Some(Swz::H11));
        }

        /* ---- bi_fold_constant: Mesa's test-constant-fold.cpp, one for one ---- */

        fn fold(op: Op, srcs: &[Src]) -> Option<u32> {
            fold_constant(&Ins::new(op, &[R0], srcs))
        }

        #[test]
        fn constant_fold_swizzles() {
            let c = k(0xCAFE_BABE);
            assert_eq!(fold(Op::SwzV2i16, &[c]), Some(0xCAFE_BABE));
            assert_eq!(fold(Op::SwzV2i16, &[c.swz(Swz::H00)]), Some(0xBABE_BABE));
            assert_eq!(fold(Op::SwzV2i16, &[c.swz(Swz::H10)]), Some(0xBABE_CAFE));
            assert_eq!(fold(Op::SwzV2i16, &[c.swz(Swz::H11)]), Some(0xCAFE_CAFE));
        }

        #[test]
        fn constant_fold_vector_constructions_2i16() {
            let c = k(0xCAFE_BABE);
            assert_eq!(fold(Op::MkvecV2i16, &[u16(0xCAFE), u16(0xBABE)]), Some(0xBABE_CAFE));
            assert_eq!(fold(Op::MkvecV2i16, &[c.swz(Swz::H11), u16(0xBABE)]), Some(0xBABE_CAFE));
            assert_eq!(fold(Op::MkvecV2i16, &[c.swz(Swz::H11), c.swz(Swz::H00)]), Some(0xBABE_CAFE));
        }

        #[test]
        fn constant_fold_vector_constructions_4i8() {
            let c32 = k(0xCAFE_BABE);
            let (a, c) = (byte(c32, 0), byte(c32, 2));
            assert_eq!(fold(Op::MkvecV4i8, &[a, a, a, a]), Some(0xBEBE_BEBE));
            assert_eq!(fold(Op::MkvecV4i8, &[a, c, a, c]), Some(0xFEBE_FEBE));
            assert_eq!(fold(Op::MkvecV4i8, &[c, a, c, a]), Some(0xBEFE_BEFE));
            assert_eq!(fold(Op::MkvecV4i8, &[c, c, c, c]), Some(0xFEFE_FEFE));
        }

        #[test]
        fn constant_fold_vector_constructions_2i8() {
            let c32 = k(0xCAFE_BABE);
            let rem = k(0xABCD_1234);
            let (a, b, c, d) = (byte(c32, 0), byte(c32, 1), byte(c32, 2), byte(c32, 3));
            assert_eq!(fold(Op::MkvecV2i8, &[a, b, rem]), Some(0x1234_BABE));
            assert_eq!(fold(Op::MkvecV2i8, &[a, d, rem]), Some(0x1234_CABE));
            assert_eq!(fold(Op::MkvecV2i8, &[c, d, rem]), Some(0x1234_CAFE));
            assert_eq!(fold(Op::MkvecV2i8, &[d, d, rem]), Some(0x1234_CACA));
        }

        /// LimitedShiftsForTexturing; its fourth case (`not_result`) has no
        /// field here, [`bir::Ins`] never inverts a result.
        #[test]
        fn constant_fold_limited_shifts_for_texturing() {
            let shift = byte(k(4), 0);
            assert_eq!(fold(Op::LshiftOrI32, &[k(0xCAFE), k(0xA0000), shift]), Some((0xCAFE << 4) | 0xA0000));
            let not = |x: Src| Src { neg: true, ..x };
            assert_eq!(fold(Op::LshiftOrI32, &[k(0xCAFE), not(k(0xA0000)), shift]), None);
            assert_eq!(fold(Op::LshiftOrI32, &[not(k(0xCAFE)), k(0xA0000), shift]), None);
        }

        #[test]
        fn constant_fold_non_constant_sources_cannot_be_folded() {
            assert_eq!(fold(Op::SwzV2i16, &[v(0)]), None);
            assert_eq!(fold(Op::MkvecV2i16, &[v(0), v(1)]), None);
            assert_eq!(fold(Op::MkvecV2i16, &[v(0), k(0xDEAD_BEEF)]), None);
            assert_eq!(fold(Op::MkvecV2i16, &[k(0xDEAD_BEEF), v(0)]), None);
        }

        /// OtherOperationsShouldNotFold: the zero of the immediate table
        /// (`BIR_FAU_IMMEDIATE | 0`) is FAU, not a constant.
        #[test]
        fn constant_fold_other_operations_should_not_fold() {
            let zero = Src::of(Idx::Lut(0));
            assert_eq!(fold(Op::FmaF32, &[zero, zero, zero]), None);
            assert_eq!(fold(Op::FaddF32, &[zero, zero]), None);
        }

        /// `F32_TO_U32` without a rounding mode (bi_opt_constant_fold.c:59-66):
        /// truncated, a negative or NaN is 0.
        #[test]
        fn constant_fold_f32_to_u32_truncates_and_clamps_below_zero() {
            assert_eq!(fold(Op::F32ToU32, &[k(3.75f32.to_bits())]), Some(3));
            assert_eq!(fold(Op::F32ToU32, &[k((-1.0f32).to_bits())]), Some(0));
            assert_eq!(fold(Op::F32ToU32, &[k(f32::NAN.to_bits())]), Some(0));
            assert_eq!(fold(Op::F32ToU32, &[k(4.0e9f32.to_bits())]), Some(4_000_000_000));
        }

        /// `bi_opt_constant_fold` (:76-96): the folded instruction is a move
        /// of its value in its place; nothing else changes, and a second run
        /// makes no progress.
        #[test]
        fn constant_fold_replaces_the_instruction_by_a_move() {
            let prog = [i(Op::MkvecV2i16, &[1], &[u16(0x3c00), u16(0x4000)]), i(Op::FaddV2f16, &[2], &[v(1), v(0)])];
            let mut progress = (false, false);
            let out = run(&prog, 3, |p, _| {
                progress.0 = constant_fold(p).expect("folds");
                progress.1 = constant_fold(p).expect("folds");
            });
            assert_eq!(out, [i(Op::MovI32, &[1], &[k(0x4000_3c00)]), prog[1]]);
            assert_eq!(progress, (true, false));
        }

        /* ---- bi_lower_swizzle: Mesa's test-lower-swizzle.cpp ---- */

        /// Fma16: a 16-bit FADD or FMA takes any half swizzle (Valhall's
        /// `swizzle` source, bi_lower_swizzle.c:28-32).
        #[test]
        fn lower_swizzle_fma16() {
            let (x, y, z) = (reg(1), reg(2), reg(3));
            let fadd = Ins::new(Op::FaddV2f16, &[R0], &[x.swz(Swz::H00), y]);
            assert_eq!(lower(&[fadd], 0), [fadd]);
            let fma = Ins::new(Op::FmaV2f16, &[R0], &[x.swz(Swz::H00), y, z]);
            assert_eq!(lower(&[fma], 0), [fma]);
        }

        /// FClampSwap (:112-122): the swizzle moves to a `SWZ.v2i16` after
        /// the clamp, which writes a temporary.
        #[test]
        fn lower_swizzle_fclamp_swap() {
            let x = reg(1);
            let out = lower(&[Ins::new(Op::FclampV2f16, &[R0], &[x.swz(Swz::H10)])], 0);
            assert_eq!(out, [i(Op::FclampV2f16, &[0], &[x]), Ins::new(Op::SwzV2i16, &[R0], &[v(0).swz(Swz::H10)])]);
        }

        /* Csel16, ClzHadd8, FirstShift8 and ShiftWithNot use ops this back end
         * does not select (CSEL.v2f16, CLZ.v4u8, HADD.v4u8, the v4i8 shifts),
         * and Mesa runs them with the Bifrost tables (arch 0); not ported. */

        /// A constant takes the swizzle itself (:132-137): MUX.i32 has no
        /// swizzle on Valhall.
        #[test]
        fn lower_swizzle_applies_the_swizzle_to_a_constant() {
            let out = lower(&[i(Op::MuxI32, &[3], &[k(0x1234_5678).swz(Swz::H11), v(1), v(2)])], 4);
            assert_eq!(out, [i(Op::MuxI32, &[3], &[k(0x1234_1234), v(1), v(2)])]);
        }

        /// A 16-bit scalar of a replicated half drops the swizzle (:142-146);
        /// the destination swizzle is then the identity (:266-267).
        #[test]
        fn lower_swizzle_drops_a_half_a_scalar_result_ignores() {
            let mut mux = i(Op::MuxI32, &[3], &[v(0).swz(Swz::H00), v(1), v(2)]);
            mux.dest[0].swz = Swz::H00;
            assert_eq!(lower(&[mux], 4), [i(Op::MuxI32, &[3], &[v(0), v(1), v(2)])]);
        }

        /// Otherwise a `SWZ.v4i8` before the instruction (:148-158), its
        /// source stripped of the modifiers the instruction keeps. FABSNEG.f32
        /// (no Valhall entry: the Bifrost table, H0, H1 and H01) has no H10;
        /// a converting op keeps its destination swizzle (:259-260).
        #[test]
        fn lower_swizzle_moves_a_swizzle_the_op_lacks_into_a_swz() {
            let neg = Src { neg: true, ..v(1).swz(Swz::H10) };
            let out = lower(&[i(Op::FabsnegF32, &[2], &[neg])], 3);
            let swz = i(Op::SwzV4i8, &[3], &[v(1).swz(Swz::H10)]);
            assert_eq!(out, [swz, i(Op::FabsnegF32, &[2], &[Src { neg: true, ..v(3) }])]);
            /* ICMP.s32 (the Bifrost compare `bi_emit_alu` selects) reads
             * whole words, FCMP.f32 takes a half */
            let icmp = Op::IcmpOrS32 { cmpf: bir::Cmpf::Eq, result: bir::ResultType::M1 };
            let out = lower(&[i(icmp, &[2], &[v(1).swz(Swz::H00), v(0), k(0)])], 3);
            assert_eq!(out[0].op, Op::SwzV4i8);
            let fcmp = Op::FcmpOrF32 { cmpf: bir::Cmpf::Eq, result: bir::ResultType::M1 };
            let x = i(fcmp, &[2], &[v(1).swz(Swz::H00), v(0), k(0)]);
            assert_eq!(lower(&[x], 3), [x]);
        }

        /// An instruction without a destination: Mesa's `ins->dest[0]` is its
        /// first source (the builder's `dest` array is the `src` array), so
        /// a staging source's H00 counts as a 16-bit scalar and is dropped,
        /// where its H11 is moved into a `SWZ.v4i8`.
        #[test]
        fn lower_swizzle_reads_the_first_source_as_a_missing_destination() {
            let store = |s: Swz| {
                let st = Op::StoreI32 { access: bir::Access::Istream };
                Ins::new(st, &[], &[v(1).swz(s), v(2), k(0)])
            };
            assert_eq!(lower(&[store(Swz::H00)], 3), [store(Swz::H01)]);
            let out = lower(&[store(Swz::H11)], 3);
            assert_eq!(out[0], i(Op::SwzV4i8, &[3], &[v(1).swz(Swz::H11)]));
            assert_eq!(out[1].src[0], v(3));
        }

        /// `bi_lower_mkvec_swz` handles any swizzle of a MKVEC (:227-232).
        #[test]
        fn lower_swizzle_leaves_a_mkvec() {
            let x = i(Op::MkvecV2i16, &[3], &[v(1).swz(Swz::H10), v(2).swz(Swz::H00)]);
            assert_eq!(lower(&[x], 4), [x]);
        }

        /// The clamp of a replicated value replicates, so its `SWZ.v2i16` is
        /// a move (:161-221, :251-255).
        #[test]
        fn lower_swizzle_turns_a_swizzle_of_a_replicated_value_into_a_move() {
            let add = i(Op::FaddV2f16, &[3], &[v(1).swz(Swz::H00), v(2).swz(Swz::H11)]);
            let out = lower(&[add, i(Op::FclampV2f16, &[4], &[v(3).swz(Swz::H10)])], 5);
            assert_eq!(out, [add, i(Op::FclampV2f16, &[5], &[v(3)]), i(Op::MovI32, &[4], &[v(5)])]);
        }

        /// The destination swizzles end as the identity, a converting op's
        /// apart (:257-267: FADD.f32 converts through its destination).
        #[test]
        fn lower_swizzle_resets_destination_swizzles() {
            let mut add = i(Op::FaddF32, &[2], &[v(0), v(1)]);
            add.dest[0].swz = Swz::H00;
            let mut max = i(Op::FmaxF32, &[3], &[v(0), v(1)]);
            max.dest[0].swz = Swz::H00;
            assert_eq!(lower(&[add, max], 4), [add, i(Op::FmaxF32, &[3], &[v(0), v(1)])]);
        }

        /* ---- bi_opt_copy_prop ---- */

        /// A move's value replaces its uses, a chain of moves in one step
        /// (bi_opt_copy_prop.c:62-95).
        #[test]
        fn copy_prop_replaces_chained_moves() {
            let prog =
                [i(Op::MovI32, &[1], &[k(5)]), i(Op::MovI32, &[2], &[v(1)]), i(Op::IaddS32, &[3], &[v(2), v(9)])];
            let out = prop(&prog, 10, false);
            assert_eq!(out, [prog[0], i(Op::MovI32, &[2], &[k(5)]), i(Op::IaddS32, &[3], &[k(5), v(9)])]);
        }

        /// `bi_replace_src` keeps the use's modifiers and swizzle
        /// (compiler.h:467-475, 843-847).
        #[test]
        fn copy_prop_keeps_the_use_s_modifiers() {
            let neg = Src { neg: true, ..v(1) };
            let prog = [i(Op::MovI32, &[1], &[k(0x3f80_0000)]), i(Op::FaddF32, &[2], &[neg, v(9)])];
            let out = prop(&prog, 10, false);
            assert_eq!(out[1].src[0], Src { neg: true, ..k(0x3f80_0000) });
        }

        /// No constant into an instruction that reads FAU (:90-91); on the
        /// first run after the push, a pushed word read by a later source
        /// is not FAU yet (it arrives in the same walk), one read by an
        /// earlier source is.
        #[test]
        fn copy_prop_keeps_a_constant_out_of_an_instruction_that_reads_fau() {
            let u0 = Src::of(Idx::Uniform(0));
            let mov = i(Op::MovI32, &[1], &[k(1)]);
            let late = i(Op::FaddF32, &[2], &[v(1), u0]);
            let early = i(Op::FaddF32, &[3], &[u0, v(1)]);
            assert_eq!(prop(&[mov, late, early], 10, false), [mov, late, early]);
            let out = prop(&[mov, late, early], 10, true);
            assert_eq!(out, [mov, i(Op::FaddF32, &[2], &[k(1), u0]), early]);
            /* the immediate table is FAU from the start */
            let lut = i(Op::FaddF32, &[2], &[v(1), Src::of(Idx::Lut(0))]);
            assert_eq!(prop(&[mov, lut], 10, true), [mov, lut]);
        }

        /// A staging source keeps its value (:85-86), and takes no constant
        /// in the byte propagation (:307-308).
        #[test]
        fn copy_prop_leaves_a_staging_source() {
            let st = Op::StoreI32 { access: bir::Access::Istream };
            let prog = [i(Op::MovI32, &[1], &[k(7)]), Ins::new(st, &[], &[v(1), v(2), k(0)])];
            assert_eq!(prop(&prog, 10, false), prog);
        }

        /// A SPLIT of a COLLECT is moves of its sources, which then
        /// propagate; a COLLECT of one source is a move (:27-56).
        #[test]
        fn copy_prop_splits_a_collect_into_moves() {
            let prog = [
                i(Op::Collect, &[3], &[v(1), v(2)]),
                i(Op::Split, &[4, 5], &[v(3)]),
                i(Op::FaddF32, &[6], &[v(4), v(5)]),
                i(Op::Collect, &[7], &[v(1)]),
                i(Op::FaddF32, &[8], &[v(7), v(6)]),
            ];
            let out = prop(&prog, 10, false);
            assert_eq!(
                out,
                [
                    prog[0],
                    i(Op::MovI32, &[4], &[v(1)]),
                    i(Op::MovI32, &[5], &[v(2)]),
                    i(Op::FaddF32, &[6], &[v(1), v(2)]),
                    i(Op::MovI32, &[7], &[v(1)]),
                    i(Op::FaddF32, &[8], &[v(1), v(6)]),
                ]
            );
        }

        /// Two swizzles that undo each other are a move of the word
        /// (:323-361: the bytes chased back form H01).
        #[test]
        fn copy_prop_collapses_a_chain_of_swizzles() {
            let prog = [i(Op::SwzV2i16, &[2], &[v(1).swz(Swz::H10)]), i(Op::SwzV2i16, &[3], &[v(2).swz(Swz::H10)])];
            assert_eq!(prop(&prog, 4, false), [prog[0], i(Op::MovI32, &[3], &[v(1)])]);
        }

        /// A vector construction whose bytes chase back through a swizzle
        /// is a `MKVEC.v4i8` of the original bytes (:363-431).
        #[test]
        fn copy_prop_rewrites_a_vector_of_a_swizzle_as_bytes() {
            let prog = [
                i(Op::SwzV2i16, &[2], &[v(1).swz(Swz::H10)]),
                i(Op::MkvecV2i16, &[3], &[v(2).swz(Swz::H00), v(9).swz(Swz::H00)]),
            ];
            let bytes = [v(1).swz(Swz::B2), v(1).swz(Swz::B3), v(9).swz(Swz::B0), v(9).swz(Swz::B1)];
            assert_eq!(prop(&prog, 10, false), [prog[0], i(Op::MkvecV4i8, &[3], &bytes)]);
        }

        /// A source reads the word a vector construction is, swizzled, when
        /// the op takes the swizzle (:288-321): FADD.v2f16 takes H00, MUX.i32
        /// none.
        #[test]
        fn copy_prop_reads_a_replicated_vector_as_a_swizzled_word() {
            let mkvec = i(Op::MkvecV2i16, &[3], &[v(1).swz(Swz::H00), v(1).swz(Swz::H00)]);
            let add = i(Op::FaddV2f16, &[4], &[v(3), v(9)]);
            let mux = i(Op::MuxI32, &[5], &[v(3), v(9), v(8)]);
            let out = prop(&[mkvec, add, mux], 10, false);
            assert_eq!(out, [mkvec, i(Op::FaddV2f16, &[4], &[v(1).swz(Swz::H00), v(9)]), mux]);
        }

        /// Constant folding and copy propagation to a fixed point
        /// (bifrost_compile.c:4452-4455): the vector of two moved halves
        /// folds to one constant that its user reads.
        #[test]
        fn constant_fold_and_copy_prop_reach_a_fixed_point() {
            let prog = [
                i(Op::MovI32, &[1], &[k(0x3c00)]),
                i(Op::MovI32, &[2], &[k(0x4000)]),
                i(Op::MkvecV2i16, &[3], &[v(1).swz(Swz::H00), v(2).swz(Swz::H00)]),
                i(Op::FaddV2f16, &[4], &[v(3), v(9)]),
                i(Op::StoreI32 { access: bir::Access::Estream }, &[], &[v(4), v(8), k(0)]),
            ];
            let out = run(&prog, 10, |p, a| {
                copy_prop(p, a, true).expect("propagates");
                while constant_fold(p).expect("folds") {
                    copy_prop(p, a, false).expect("propagates");
                }
                dce(p);
            });
            assert_eq!(out, [i(Op::FaddV2f16, &[4], &[k(0x4000_3c00), v(9)]), prog[4]]);
        }

        /* ---- the first bi_opt_cse (bifrost_compile.c:4469-4471) ---- */

        /// Two moves of one constant in a block are one (bi_opt_cse.c:
        /// 145-173), the second removed by the DCE after it; in another
        /// block they stay (:146, "intra-block only").
        #[test]
        fn cse_merges_equal_instructions_of_a_block() {
            let prog = [
                i(Op::MovI32, &[1], &[k(7)]),
                i(Op::MovI32, &[2], &[k(7)]),
                i(Op::IaddS32, &[3], &[v(1), v(2)]),
                i(Op::StoreI32 { access: bir::Access::Istream }, &[], &[v(3), v(9), k(0)]),
            ];
            let out = run(&prog, 10, |p, _| {
                dce(p);
                cse(p);
                dce(p);
            });
            assert_eq!(out, [prog[0], i(Op::IaddS32, &[3], &[v(1), v(1)]), prog[3]]);
            let out = run(&prog, 10, |p, _| {
                p.ins[1].block = 1;
                p.ins[2].block = 1;
                p.ins[3].block = 1;
                p.nblocks = 2;
                cse(p);
            });
            assert_eq!(out[2].src[..2], [v(1), v(2)]);
        }

        /// A loop header's phi that reads a value an equal instruction of
        /// the body already made keeps reading it: Mesa's walk rewrites the
        /// readers it meets after the writer (bi_opt_cse.c:148-158), and
        /// the header's phi stands before. The later reader takes the first
        /// value; the second instruction stays for the phi
        /// (intloop_loop_nested's last loop, `%68` and `%69`).
        #[test]
        fn cse_leaves_a_loop_header_phi_its_value() {
            let prog = [
                i(Op::Phi, &[5], &[v(1), v(4)]),
                i(Op::IaddS32, &[3], &[v(1), v(2)]),
                i(Op::IaddS32, &[4], &[v(1), v(2)]),
                i(Op::IaddS32, &[6], &[v(4), v(4)]),
            ];
            let out = run(&prog, 10, |p, _| {
                p.ins[0].block = 1;
                for k in 1..4 {
                    p.ins[k].block = 2;
                }
                p.nblocks = 3;
                p.blocks[1].loop_header = true;
                cse(p);
            });
            assert_eq!(out.len(), 4);
            assert_eq!((out[0].srcs(), out[2].dests()), (prog[0].srcs(), prog[2].dests()));
            assert_eq!(out[3].srcs(), [v(3), v(3)]);
        }

        /// A loop header's phi stays though nothing reads it
        /// (bi_opt_dce.c:19-38); another block's goes.
        #[test]
        fn dce_keeps_a_loop_header_phi() {
            let prog = [i(Op::Phi, &[5], &[v(1), v(2)])];
            let out = run(&prog, 10, |p, _| {
                p.blocks[0].loop_header = true;
                dce(p);
            });
            assert_eq!(out, prog);
            assert_eq!(run(&prog, 10, |p, _| dce(p)), []);
        }

        /// `bi_lower_branch`: a block's second branch goes (a `break`'s
        /// jump, then the one `emit_if` adds to the then side), and the
        /// branch kept, to an empty block with no successor, marks that
        /// block `needs_nop` (bifrost_compile.c:4217-4242).
        #[test]
        fn lower_branch_keeps_the_first_branch_of_a_block() {
            let jump = |t| i(Op::Branchz { target: t, eq: true }, &[], &[k(0)]);
            let prog = [jump(2), jump(1)];
            let mut needs_nop = false;
            let out = run(&prog, 1, |p, _| {
                p.nblocks = 3;
                super::super::lower_branch(p);
                needs_nop = p.blocks[2].needs_nop;
            });
            assert_eq!(out, [jump(2)]);
            assert!(needs_nop);
        }

        /// The forms of the walks' BIR that the early passes rewrite and
        /// Mesa's own selection never makes, so Mesa's passes never see
        /// them (docs/notes/mali-shader-nir.md, section 6.1). Each early
        /// pass does to them what Mesa's pass would:
        ///
        /// 0. A source reads one half of a `MKVEC.v2i16` alone (`H00` or
        ///    `H11`): the byte propagation reads that half where it was
        ///    made (bi_opt_copy_prop.c:288-321). Mesa's NIR has no such read:
        ///    `nir_opt_copy_prop` gives a one-lane read of a `vecN` the
        ///    lane's own def (nir_opt_copy_propagate.c:92-127).
        /// 1. A `MKVEC.v2i16` of two constants: folded to a constant move
        ///    (bi_opt_constant_fold.c:42-43) that the copy propagation
        ///    takes into its readers. Mesa's NIR folds a `vec2` of
        ///    constants to a `load_const` (`nir_opt_constant_folding`),
        ///    selected as a move of the immediate (bifrost_compile.c:2227).
        /// 2. A `SPLIT` of one destination: a move (bi_opt_copy_prop.c:40-42)
        ///    that the copy propagation removes. Mesa selects a move for it
        ///    (`bi_emit_split_i32`, bifrost_compile.c:166-167).
        fn walk_forms(ins: &[Ins]) -> [bool; 3] {
            let mut f = [false; 3];
            for (k, i) in ins.iter().enumerate() {
                if i.op == Op::Split && i.nd == 1 {
                    f[2] = true;
                }
                if i.op != Op::MkvecV2i16 {
                    continue;
                }
                if i.srcs().iter().all(|x| matches!(x.idx, Idx::Const(_))) {
                    f[1] = true;
                }
                let made = i.dest[0].idx;
                if ins[k + 1..]
                    .iter()
                    .flat_map(|r| r.srcs())
                    .any(|x| x.idx == made && matches!(x.swz, Swz::H00 | Swz::H11))
                {
                    f[0] = true;
                }
            }
            f
        }

        /// The walks' BIR of every committed vertex shader (both IDVS
        /// programs), finished through `finish_passes` and through
        /// `early_passes_nir` + `finish_tail`, gives the same words: the
        /// walks' selectors emit BIR the early passes leave as it is (the
        /// note's section 6.1), and the shared tail takes what the passes
        /// leave. A shader the walk refuses is counted apart. So is a
        /// shader whose walk BIR holds one of the forms of [`walk_forms`]:
        /// the early passes rewrite it as Mesa's would, the product path
        /// keeps it, and the words may differ (a half of a `MKVEC.v2i16`
        /// and a `MKVEC.v2i16` of constants always change them; a
        /// one-destination `SPLIT` changes `bi_pressure_schedule`'s
        /// order in deqp_t4gap_highpfs_l3_...). Those are compared and
        /// printed, not asserted. Any other difference is a form the early
        /// passes change: read it against Mesa before changing either side.
        #[test]
        fn the_walks_vertex_programs_finish_alike_through_the_early_passes() {
            use crate::shaderc::online::mali as m;
            use crate::shaderc::online::{codegen, store};
            let dir = concat!(repo_root!(), "/tools/mali/testdata");
            let mut names: Vec<_> = std::fs::read_dir(dir)
                .expect("the testdata")
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.ends_with(".vert"))
                .collect();
            names.sort();
            let (mut equal, mut differ, mut refused) = (0, Vec::new(), 0);
            /* the shaders holding a form of `walk_forms`: per form, and of
             * them all, how many finish alike and which differ */
            let (mut forms, mut held_equal, mut held_differ) = ([0; 3], 0, Vec::new());
            for name in &names {
                let src = std::fs::read_to_string(format!("{dir}/{name}")).expect("the source");
                let _k = store::test_keep();
                /* one arena a program, as one compile uses one; the forms
                 * its walk BIR holds */
                let finish = |variant: u8, nir: bool| {
                    store::with_scratch(|s| {
                        let l = codegen::lower_source(crate::shaderc::SHC_STAGE_VERTEX, src.as_bytes(), &[], s).ok()?;
                        let mut vs = m::nir::build(&l.module, s, None, &[], &|_| false).ok()?;
                        let ubo = m::select::UboLayout::vs(&l.module, &vs).ok()?;
                        let mut p = m::prog(s).ok()?;
                        if variant == 0 || vs.nvar > 0 {
                            m::select::vs_variant(&mut p, &mut vs, variant, &ubo, s).ok()?;
                        }
                        let held = walk_forms(p.as_slice());
                        let mut layout = m::fau::Layout::EMPTY;
                        let mut marks = m::Marks([0; m::Table::ALL.len()]);
                        let out = s.alloc_filled(m::MAX_CODE_WORDS, 0u64).ok()?;
                        /* the shader NIR path's early passes, then the
                         * tail both paths share (mod.rs `finish_tail`):
                         * only the early passes compared */
                        let c = if nir {
                            m::early_passes_nir(&mut p, &mut layout, false, &ubo, s)
                                .and_then(|_| m::finish_tail(&mut p, &mut layout, false, s, out, &mut marks))
                        } else {
                            m::finish_passes(&mut p, &mut layout, false, &ubo, s, out, &mut marks)
                        };
                        Some((c.map(|c| (out[..c.words].to_vec(), c.work_reg_count, layout.count)), held))
                    })
                    .expect("the scratch arena is free")
                };
                let r = [finish(0, false), finish(0, true), finish(1, false), finish(1, true)];
                let held = r.iter().flatten().fold([false; 3], |f, (_, h)| [f[0] | h[0], f[1] | h[1], f[2] | h[2]]);
                let alike = match &r {
                    [Some((Ok(a), _)), Some((Ok(b), _)), Some((Ok(c), _)), Some((Ok(d), _))] => a == b && c == d,
                    [Some((Ok(_), _)), _, Some((Ok(_), _)), _] => false,
                    _ => {
                        refused += 1;
                        continue;
                    }
                };
                if held.contains(&true) {
                    for (n, h) in forms.iter_mut().zip(held) {
                        *n += usize::from(h);
                    }
                    if alike {
                        held_equal += 1;
                    } else {
                        held_differ.push(name.as_str());
                    }
                } else if alike {
                    equal += 1;
                } else {
                    let [_, n0, _, n1] = &r;
                    let words = |x: &Option<(Result<_, _>, _)>| x.as_ref().map(|(c, _)| c.clone());
                    differ.push(format!("{name}: {:?} {:?}", words(n0), words(n1)));
                }
            }
            eprintln!(
                "{} vertex shaders: {equal} equal, {} differ, {refused} refused by the walk, {} holding a form \
                 the early passes rewrite ({} a half of a MKVEC.v2i16, {} a MKVEC.v2i16 of constants, \
                 {} a one-destination SPLIT): {held_equal} equal, {} differ {held_differ:?}",
                names.len(),
                differ.len(),
                held_equal + held_differ.len(),
                forms[0],
                forms[1],
                forms[2],
                held_differ.len()
            );
            assert!(equal > 1000, "the walk took {equal} shaders");
            assert!(differ.is_empty(), "the early passes change these programs: {differ:#?}");
        }
    }
}
