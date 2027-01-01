// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2024 Imagination Technologies Ltd.
// Ported from Mesa 26.2.1 src/imagination/pco/pco_map.py (MIT).
// The upstream part stays under its licence (LICENSES/MIT.txt); our
// changes are Apache-2.0. See NOTICE.
//! Putting a group together: the header's derived fields, the padding, and the
//! length the whole thing states about itself.
//!
//! The choosers say which section and which form each part takes
//! ([`super::legalise`], [`super::instr`]). This closes the group over them:
//! everything in the header that is a FUNCTION of the parts is computed here
//! rather than supplied, because a header that disagrees with its own body is a
//! group the hardware will read past the end of.
//!
//! The counterpart of [`super::decode`], which reads these same fields out of
//! bytes, and the step before [`super::encode`], which writes an already
//! complete group and derives nothing.
//!
//! The four rules were established over the whole offline table before any
//! group was built (`roundtrip::the_group_length_and_da_rules_hold_for_every_group`),
//! which is why this file can apply them rather than guess them:
//!
//! 1. the word pad is present exactly when the body is odd;
//! 2. the total is header + instructions + sections + word pad + alignment;
//! 3. the header's `length` states that total in 2-byte words, alignment
//!    included;
//! 4. `da`, the decode assist, is the header plus the instructions from slot 2
//!    for a main-ALU group, the header plus all of them for a bitwise one, and
//!    zero for a control group with no sources, destinations or destination
//!    section at all.

use super::decode::{Group, MAX_INSTRS};

/// The only ALU type the builder emits today. Named rather than written as a
/// bare 0 because three of the rules below are functions of it.
const ALUTYPE_MAIN: u32 = 0;
use super::instr::{self, instr_region};
use super::isa::{BitSetId, Region};
use super::legalise::{choose_src_variant, fill_srcs};
use super::operands::Operand;
use super::sel::Mods;
use crate::shaderc::online::ir::AluOp;

/// Why a group cannot be closed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NoGroup {
    /// The body is longer than the header's word count can state. `length` is
    /// four bits under `WrapMod16`, so sixteen two-byte words is the most a
    /// group can be; a group needing more has to be split, and splitting is
    /// the caller's decision rather than this file's.
    TooLong { bytes: usize },
    /// The total came out odd after its own pad, which can only mean the parts
    /// do not tile. A bug here, not in the caller.
    NotWhole { bytes: usize },
}

/// The parts of a group, before the header closes over them.
pub struct Parts {
    pub alutype: u32,
    /// By slot: the index IS the slot, and the tuple does not repeat it.
    pub instrs: [Option<(u8, Region)>; MAX_INSTRS],
    pub lower: Option<Region>,
    pub upper: Option<Region>,
    pub iss: Option<Region>,
    pub dst: Option<Region>,
    /// Bytes of the i-cache alignment block that closes a shader: zero for
    /// every group but the last.
    pub align_pad: u8,
}

/// The decode-assist value a group's parts imply.
///
/// Split out because it is the one derived field whose rule is not arithmetic,
/// and because the control-group case reads as an exception until one knows it
/// is pco's `no_srcs_dests`. Note that the ISS section is deliberately not one
/// of the three that case looks at.
pub fn decode_assist(p: &Parts, hdr_bytes: usize) -> usize {
    let from = |slot_min: u8| -> usize {
        p.instrs
            .iter()
            .enumerate()
            .filter(|(slot, _)| *slot >= slot_min as usize)
            .filter_map(|(_, o)| o.as_ref())
            .map(|(_, r)| r.bytes())
            .sum()
    };
    const ALU_MAIN: u32 = 0;
    const ALU_BITWISE: u32 = 2;
    match p.alutype {
        ALU_MAIN => hdr_bytes + from(2),
        ALU_BITWISE => hdr_bytes + from(0),
        _ if p.lower.is_none() && p.upper.is_none() && p.dst.is_none() => 0,
        _ => hdr_bytes + from(0),
    }
}

/// Close a group over its parts: pad it, measure it, and fill the header
/// fields the body determines.
///
/// The header region is supplied rather than built because which header
/// variant a group takes is a choice like the others; this fills only what the
/// body decides.
pub fn close(p: &Parts, mut hdr: Region) -> Result<Group, NoGroup> {
    let hdr_bytes = hdr.bytes();
    let instrs: usize = p.instrs.iter().flatten().map(|(_, r)| r.bytes()).sum();
    let sections: usize = [&p.lower, &p.upper, &p.iss, &p.dst].into_iter().flatten().map(|r| r.bytes()).sum();
    let body = hdr_bytes + instrs + sections;
    let word_pad = u8::from(!body.is_multiple_of(2));
    let total = body + word_pad as usize + p.align_pad as usize;

    if !total.is_multiple_of(2) {
        return Err(NoGroup::NotWhole { bytes: total });
    }
    let words = total / 2;
    if words == 0 || words > 16 {
        return Err(NoGroup::TooLong { bytes: total });
    }

    /* `Region::set` refuses a value the field cannot hold, so neither of these
     * can silently truncate: `words` is bounded above by the check just made,
     * and `da` is a byte count inside a group that is itself bounded. A
     * failure would be this file's bug rather than the caller's, which is what
     * the debug assertions say. */
    let da = decode_assist(p, hdr_bytes);
    debug_assert!(hdr.set("length", words as u32).is_ok(), "length {words} does not fit the header");
    debug_assert!(hdr.set("da", da as u32).is_ok(), "da {da} does not fit the header");
    let _ = hdr.set("length", words as u32);
    let _ = hdr.set("da", da as u32);

    Ok(Group {
        hdr,
        alutype: p.alutype,
        instrs: p.instrs,
        lower: p.lower,
        upper: p.upper,
        iss: p.iss,
        dst: p.dst,
        word_pad,
        align_pad: p.align_pad,
        total,
    })
}

/// Why one selected group could not be built.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuildError {
    /// No encoded form of the operation carries what it needs.
    Form(super::instr::NoForm),
    /// No section can hold the operands.
    Fit(super::legalise::NoFit),
    /// The phases do not make a legal group.
    Phases(super::pack::NotPackable),
    /// The parts do not close.
    Group(NoGroup),
    /// Something the builder does not do yet, named rather than guessed at.
    /// An immediate is the common one: the USC encodes it inside the
    /// instruction (`bbyp0bm_imm32`), not in a source section, so it is a
    /// different path rather than a wider variant.
    Unsupported(&'static str),
    /// An operation whose shape is wired through internal registers or
    /// operation fields (tst/movc/bitwise) and is not transcribed yet. It
    /// carries the operation: one cause per operation, so the survey says
    /// which transcription would carry which programs.
    UntranscribedShape(AluOp),
}

/// The single-operation phase-0 shapes whose whole encoding is operands and
/// source modifiers: nothing in the group is wired through an internal
/// register, and the operation has no field of its own to set. Each is
/// checked against the corpus by the chain gate (`tests/usc_limits.rs`).
pub const TRANSCRIBED_SINGLE: &[&str] =
    &["fadd", "fmul", "fmad", "frcp", "frsq", "fexp", "flog", "mbyp", "fdsx", "fdsy"];

/// A 32-bit immediate moved into a register: pco's `group_map(O_MOVI32)`
/// (Mesa `src/imagination/pco/pco_map.py`, MIT, read and transcribed).
///
/// A bitwise-pipeline group: header `opcnt = p0`, `w0p`, one
/// `bbyp0bm_imm32` in phase 0 with `count_src = s2`, `count_op = byp`,
/// `shift1_op = byp` (the operation's pinned constants, which
/// [`instr_region`] sets) and the value in `imm32`; `s0` names special
/// register 0 because the operation's first source is `s0` and the value
/// never reads it; the destination is `w0`. No ISS section, which the
/// corpus's 28,325 groups of this exact shape agree with.
pub fn build_imm_move(dst: Operand, value: u32) -> Result<Group, BuildError> {
    const ALUTYPE_BITWISE: u32 = 2;
    let op = "bbyp0bm_imm32";
    let mut r = instr_region(op, super::isa::PH_0, &[Mods::default(); 3], &[]).map_err(BuildError::Form)?;
    r.set("imm32", value).map_err(|_| BuildError::Unsupported("the immediate does not fit imm32"))?;
    let slot = super::pack::slot_of(super::isa::PH_0)
        .ok_or(BuildError::Phases(super::pack::NotPackable::UnknownPhase { phase: super::isa::PH_0 }))?;
    let mut instrs: [Option<(u8, Region)>; MAX_INSTRS] = [None; MAX_INSTRS];
    instrs[slot as usize] = Some((super::isa::PH_0, r));

    const SPECIAL: u32 = 0;
    let src_ops = [Some(Operand { bank: SPECIAL, index: 0 }), None, None, None, None, None];
    let v = choose_src_variant(&src_ops, 0).map_err(BuildError::Fit)?;
    let mut lower = Region::new(BitSetId::Src, v);
    fill_srcs(&mut lower, &src_ops, 0).map_err(BuildError::Fit)?;
    let upper =
        super::pack::upper_present(true).then(narrowest_upper_src).transpose()?.map(|v| Region::new(BitSetId::Src, v));
    let iss = super::pack::iss_present(ALUTYPE_BITWISE, true).then(|| Region::new(BitSetId::Iss, 0));

    let dst_ops = [Some(dst), None];
    let dv = super::legalise::choose_dst_variant(&dst_ops).map_err(BuildError::Fit)?;
    let mut d = Region::new(BitSetId::Dst, dv);
    super::legalise::fill_dsts(&mut d, &dst_ops).map_err(BuildError::Fit)?;

    let hv = super::pack::header_variant_of(ALUTYPE_BITWISE)
        .ok_or(BuildError::Unsupported("no header variant for this ALU type"))?;
    let mut hdr = Region::new(BitSetId::IgrpHdr, hv);
    let opcnt = super::pack::opcnt_for(&[super::isa::PH_0])
        .ok_or(BuildError::Phases(super::pack::NotPackable::NotAKnownSet))?;
    hdr.set("opcnt", opcnt).map_err(|_| BuildError::Unsupported("opcnt does not fit the header"))?;
    hdr.set("w0p", 1).map_err(|_| BuildError::Unsupported("no w0p in the header"))?;

    let parts = Parts { alutype: ALUTYPE_BITWISE, instrs, lower: Some(lower), upper, iss, dst: Some(d), align_pad: 0 };
    close(&parts, hdr).map_err(BuildError::Group)
}

/// Build one resolved group: choose the forms and sections, fill them, pack by
/// phase and close.
///
/// `g` must be resolved -- every source and destination `Fixed`, which is what
/// [`super::alloc::allocate`] returns. A `Virtual` here is a caller error and
/// is refused rather than assigned a register on the spot, because guessing
/// one would produce a group that reads a register nobody wrote.
pub fn build_group(g: &super::sel::SelGroup) -> Result<Group, BuildError> {
    use super::builtins::{shape, Shape};
    use super::isa::{BitSetId, Region, PH_0};
    use super::legalise::{choose_dst_variant, choose_src_variant, fill_dsts, fill_srcs};
    use super::operands::Operand;
    use super::pack::{check, oporg_for};
    use super::sel::{Mods, SelDst, SelOp, SelSrc};

    /* An immediate is not an operand of any group this builder emits: it is
     * its own group, a bitwise-pipeline move (`bbyp0bm_imm32`) into the
     * destination. `prepare` turns every immediate a group reads into one of
     * these, or into a constant register. */
    if let (SelOp::Copy, Some(SelSrc::Imm(v))) = (g.op, g.srcs[0]) {
        return match g.dst {
            Some(SelDst::Fixed { bank, reg }) => build_imm_move(Operand { bank: bank.hw(), index: reg as u32 }, v),
            Some(SelDst::Virtual(_)) => Err(BuildError::Unsupported("an unresolved virtual destination")),
            None => Err(BuildError::Unsupported("an immediate move with no destination")),
        };
    }

    /* A resolved sample and the wait after it (`chain::expand_samples`
     * produced both). */
    match g.op {
        SelOp::Sample { proj, lod, fetch, offset, cube, layer, gather, ms, .. } => {
            let fixed = |s: Option<SelSrc>, bank: super::sel::Bank| match s {
                Some(SelSrc::Fixed { bank: b, reg, mods }) if b == bank && mods == Mods::default() => Ok(reg),
                _ => Err(BuildError::Unsupported("a sample that was not expanded")),
            };
            /* a descriptor word: a shared register, or one read through idx0
             * past sh255 (`prepare::index_high_shared`) */
            let state = |s: Option<SelSrc>| match s {
                Some(SelSrc::Fixed { bank: b @ (super::sel::Bank::Shared | super::sel::Bank::Idx0), reg, mods })
                    if mods == Mods::default() =>
                {
                    Ok(Operand { bank: b.hw(), index: u32::from(reg) })
                }
                _ => Err(BuildError::Unsupported("a sample that was not expanded")),
            };
            let image = state(g.srcs[0])?;
            let data = fixed(g.srcs[1], super::sel::Bank::Temp)?;
            let sampler = state(g.srcs[2])?;
            let Some(SelDst::Fixed { bank: super::sel::Bank::Temp, reg: dest }) = g.dst else {
                return Err(BuildError::Unsupported("a sample that was not expanded"));
            };
            /* an isampler / usampler look-up (`select::smp_type`): no fcnorm */
            let integer = g.ty != super::sel::OpType::F32;
            return super::fragment::build_smp(
                image,
                data,
                sampler,
                dest,
                super::fragment::SmpForm {
                    proj,
                    lod,
                    fetch,
                    offset: offset.is_some(),
                    cube,
                    layer,
                    gather,
                    integer,
                    ms,
                },
            );
        }
        SelOp::WaitData => return super::fragment::wait_data(),
        /* A uniform-block member read (`docs/notes/pvr-ubo-memory-load.md`
         * §2): `ld` from the temporary pair an `add64_32` wrote, into the
         * run of temporaries the allocator placed. */
        SelOp::Ld { burst } => {
            let (dst, addr) = mem_operands(g)?;
            if !(1..=super::sel::MAX_LD_BURST).contains(&burst) {
                return Err(BuildError::Unsupported("an ld burst outside 1..4 dwords"));
            }
            if addr.bank != super::sel::Bank::Temp.hw() {
                return Err(BuildError::Unsupported("an ld address that is not a temporary pair"));
            }
            return build_ld(&Ld::imm(dst, addr, burst));
        }
        SelOp::Add64 => {
            let Some(SelDst::Fixed { bank: super::sel::Bank::Temp, reg }) = g.dst else {
                return Err(BuildError::Unsupported("an add64_32 not writing a temporary pair"));
            };
            let mut ops = [Operand { bank: 0, index: 0 }; 3];
            for (o, s) in ops.iter_mut().zip(g.srcs.iter()) {
                *o = match s {
                    Some(SelSrc::Fixed { bank, reg, mods }) if *mods == Mods::default() => {
                        Operand { bank: bank.hw(), index: u32::from(*reg) }
                    }
                    _ => return Err(BuildError::Unsupported("an add64_32 operand that is not a plain register")),
                };
            }
            let dst = Operand { bank: super::sel::Bank::Temp.hw(), index: u32::from(reg) };
            return build_add64_32(dst, ops[0], ops[1], ops[2]);
        }
        /* The execution mask (`powervr::cf`), on the emc the allocator gave
         * a temporary: each reads it (special 0 for the set-up) and writes it
         * back. */
        SelOp::Machine(op) if op.is_cnd() => {
            use super::cf::{cnd, Cnd};
            use super::sel::{Bank, MachineOp};
            const SPECIAL: u32 = 0;
            const TEMP: u32 = 1;
            let Some(SelDst::Fixed { bank: Bank::Temp, reg: emc }) = g.dst else {
                return Err(BuildError::Unsupported("an execution mask not in a temporary"));
            };
            let emc = Operand { bank: TEMP, index: u32::from(emc) };
            let src = match g.srcs[0] {
                Some(SelSrc::Fixed { bank: Bank::Special, reg: 0, mods }) if mods == Mods::default() => {
                    Operand { bank: SPECIAL, index: 0 }
                }
                Some(SelSrc::Fixed { bank: Bank::Temp, reg, mods }) if mods == Mods::default() => {
                    Operand { bank: TEMP, index: u32::from(reg) }
                }
                _ => return Err(BuildError::Unsupported("an execution mask read from elsewhere")),
            };
            let special = |i: u32| Operand { bank: SPECIAL, index: i };
            return match op {
                MachineOp::CndInit => cnd(Cnd::St, 1, "always", &[src], emc),
                MachineOp::CndEnter => cnd(Cnd::St, 2, "always", &[src], emc),
                /* by 2: out of this loop's level (pco_cf.c, `break`) */
                MachineOp::CndLeave => cnd(Cnd::Sm, 0, "p0_false", &[src, special(0), special(2)], emc),
                MachineOp::CndLoopEnd => cnd(Cnd::Lt, 2, "always", &[src], emc),
                /* a branched `if` (pco_cf.c lower_if_cond_exec), each by 1 */
                MachineOp::CndIf | MachineOp::CndIfMasked => cnd(Cnd::St, 1, "p0_false", &[src], emc),
                MachineOp::CndElse => cnd(Cnd::Ef, 1, "always", &[src], emc),
                MachineOp::CndIfEnd => cnd(Cnd::End, 1, "always", &[src], emc),
                _ => Err(BuildError::Unsupported("an execution-mask operation the builder does not know")),
            };
        }
        _ => {}
    }

    /* A group made of several operations wired through the internal
     * registers is built from its template (`shapes.rs`). Its operands must
     * be plain registers: `prepare` has moved anything carrying a modifier
     * or an immediate. */
    {
        if let Some(t) = super::shapes::template_for(g.op) {
            let mut ops: [Option<Operand>; 3] = [None; 3];
            for (o, s) in ops.iter_mut().zip(g.srcs.iter()).take(g.op.arity()) {
                *o = match s {
                    Some(SelSrc::Fixed { bank, reg, mods }) if *mods == Mods::default() => {
                        Some(Operand { bank: bank.hw(), index: *reg as u32 })
                    }
                    _ => return Err(BuildError::Unsupported("a template operand that is not a plain register")),
                };
            }
            /* A template with no destination (a loop's `tstz.p0`) writes
             * only the predicate. */
            if !t.dst {
                if g.dst.is_some() {
                    return Err(BuildError::Unsupported("a destination on a template that writes none"));
                }
                return super::shapes::build_opt(t, &ops, None);
            }
            let Some(SelDst::Fixed { bank, reg }) = g.dst else {
                return Err(BuildError::Unsupported("an unresolved virtual destination"));
            };
            return super::shapes::build(t, &ops, Operand { bank: bank.hw(), index: reg as u32 });
        }
    }

    /* The operations this group's one kernel op becomes. A copy is `mbyp` in
     * phase 0; everything else comes from the shape table. */
    let steps: &[super::builtins::Step] = match g.op {
        SelOp::Copy => &[super::builtins::Step { op: "mbyp", phase: PH_0, corpus: 0 }],
        SelOp::Sample { .. } | SelOp::WaitData | SelOp::Ld { .. } | SelOp::Add64 => unreachable!("built above"),
        /* the chain resolved every one into a copy (`expand_samples`) */
        SelOp::TexWord { .. } => return Err(BuildError::Unsupported("a texture state word that was not resolved")),
        SelOp::SampleZ { .. } => return Err(BuildError::Unsupported("a cube coordinate the chain did not consume")),
        SelOp::NativeSize(_) => return Err(BuildError::Unsupported("a native-size marker the chain did not consume")),
        SelOp::SampleGrad => return Err(BuildError::Unsupported("gradients the chain did not consume")),
        SelOp::SampleAddr => return Err(BuildError::Unsupported("a layer address the chain did not consume")),
        SelOp::PlaneCoeff { .. } => return Err(BuildError::Unsupported("a plane coefficient that was not resolved")),
        /* The program builder places these: a label, and the branch to it,
         * whose offset only it knows (`Loops`). */
        SelOp::LoopBegin | SelOp::LoopEnd | SelOp::Pred(_) => {
            return Err(BuildError::Unsupported("a loop or `if` marker outside the program builder"))
        }
        SelOp::Machine(_) => unreachable!("every machine operation is a template"),
        SelOp::Alu(a) => match shape(a) {
            /* ONE operation in phase 0 whose form carries nothing but its
             * operands and their modifiers. Everything else in the shape
             * table -- `min` as mbyp/mbyp/tst/movc, a compare's `tst_op`, the
             * bitwise pipeline -- is wired through internal registers (`ft0`,
             * `ftt`, `is1..is4`) and operation fields that this builder does
             * not yet set, so it used to emit them with every one of those
             * left zero: a group that decodes and computes something else.
             * Refused until each is transcribed from its `group_map` and
             * checked against the corpus. */
            Shape::Group(steps) if steps.len() == 1 && TRANSCRIBED_SINGLE.contains(&steps[0].op) => {
                if g.ty != super::sel::OpType::F32 {
                    return Err(BuildError::Unsupported("a float operation on a non-float type"));
                }
                steps
            }
            Shape::Group(_) => return Err(BuildError::UntranscribedShape(a)),
            Shape::Modifier(_) => return Err(BuildError::Unsupported("a modifier has no group of its own")),
            Shape::Lower(_) => return Err(BuildError::Unsupported("lowering into several groups")),
            Shape::SelectionExpands(_) => return Err(BuildError::Unsupported("selection should have expanded this")),
            Shape::Refused(_) => return Err(BuildError::Unsupported("this machine cannot")),
        },
    };

    /* Operands, and the modifiers each carries. */
    let mut mods = [Mods::default(); 3];
    let mut src_ops: [Option<Operand>; 6] = [None; 6];
    for (i, s) in g.srcs.iter().enumerate().take(3) {
        match s {
            None => {}
            Some(SelSrc::Fixed { bank, reg, mods: m }) => {
                src_ops[i] = Some(Operand { bank: bank.hw(), index: *reg as u32 });
                mods[i] = *m;
            }
            Some(SelSrc::Virtual { .. }) => return Err(BuildError::Unsupported("an unresolved virtual source")),
            Some(SelSrc::Imm(_)) => return Err(BuildError::Unsupported("an immediate operand")),
        }
    }
    let dst_ops: [Option<Operand>; 2] = match g.dst {
        None => [None; 2],
        Some(SelDst::Fixed { bank, reg }) => [Some(Operand { bank: bank.hw(), index: reg as u32 }), None],
        Some(SelDst::Virtual(_)) => return Err(BuildError::Unsupported("an unresolved virtual destination")),
    };

    /* One instruction per step, in its own slot. */
    let mut instrs: [Option<(u8, Region)>; MAX_INSTRS] = [None; MAX_INSTRS];
    let mut phases: [u8; MAX_INSTRS] = [0; MAX_INSTRS];
    let mut nph = 0;
    /* An operation may pin the source section (see `instr::pinned_src_variant`).
     * Two that pin different ones cannot share a group, and that is refused
     * here rather than resolved by taking the wider: the two would disagree
     * about where the registers sit, not merely about width. */
    let mut pinned: Option<u16> = None;
    for st in steps {
        if let Some(v) = instr::pinned_src_variant(st.op) {
            if pinned.is_some_and(|p| p != v) {
                return Err(BuildError::Unsupported("two operations pinning different source sections"));
            }
            pinned = Some(v);
        }
        let slot = super::pack::slot_of(st.phase)
            .ok_or(BuildError::Phases(super::pack::NotPackable::UnknownPhase { phase: st.phase }))?;
        /* No instruction-level modifier yet: selection produces none, and a
         * saturate or pack format will arrive with the operation that needs
         * it rather than as an empty channel nobody fills. */
        let r = instr_region(st.op, st.phase, &mods, &[]).map_err(BuildError::Form)?;
        instrs[slot as usize] = Some((st.phase, r));
        phases[nph] = st.phase;
        nph += 1;
    }
    let mut set = phases[..nph].to_vec_in_place();
    check(&set).map_err(BuildError::Phases)?;

    let lower = if src_ops[0..3].iter().any(Option::is_some) {
        /* Selection produces no source mux yet; when it does, the value
         * arrives here beside the operands rather than as a field written
         * after the variant has already been chosen. */
        let v = match pinned {
            Some(v) => v,
            None => choose_src_variant(&src_ops, 0).map_err(BuildError::Fit)?,
        };
        let mut r = Region::new(BitSetId::Src, v);
        fill_srcs(&mut r, &src_ops, 0).map_err(BuildError::Fit)?;
        Some(r)
    } else {
        None
    };
    let dst = if dst_ops[0].is_some() {
        let v = choose_dst_variant(&dst_ops).map_err(BuildError::Fit)?;
        let mut r = Region::new(BitSetId::Dst, v);
        fill_dsts(&mut r, &dst_ops).map_err(BuildError::Fit)?;
        Some(r)
    } else {
        None
    };

    /* THE UPPER SECTION AND THE ISS SECTION ARE NOT OPTIONAL.
     *
     * Measured, because the first version of this omitted both and every group
     * it emitted was unparseable. Of the 439,209 phase-0-only groups in the
     * table with a source section, a destination and no alignment padding,
     * ZERO lack an upper source section
     * (`roundtrip::which_predicate_empties_the_simplest_shape`), and pco's own
     * group for this very shader carries both.
     *
     * What they hold is nothing: pco writes `sb3 = 0, s3 = 0` in the upper
     * section and zero in every `is1..is5` of the ISS section. So they are
     * present and empty -- placeholders the layout requires rather than
     * operands -- and the narrowest variant of each, left zero, is exactly
     * what to emit. */
    let has_lower = lower.is_some();
    let upper = super::pack::upper_present(has_lower)
        .then(narrowest_upper_src)
        .transpose()?
        .map(|v| Region::new(BitSetId::Src, v));
    let iss = super::pack::iss_present(ALUTYPE_MAIN, has_lower).then(|| Region::new(BitSetId::Iss, 0));

    /* The header: the class its phases imply, and the fields `close` fills. */
    let oporg = oporg_for(&set).ok_or(BuildError::Phases(super::pack::NotPackable::NotAKnownSet))?;
    let hdr_variant = super::pack::header_variant_of(ALUTYPE_MAIN)
        .ok_or(BuildError::Unsupported("no header variant for this ALU type"))?;
    let _ = oporg;
    let mut hdr = Region::new(BitSetId::IgrpHdr, hdr_variant);
    let _ = hdr.set("oporg", oporg);
    /* `w0p` and `w1p` say a destination section is present, and the corpus
     * says how (`roundtrip::what_w0p_and_w1p_track`): both clear means no
     * destination, EITHER set means one, both set means two. So they are
     * per-phase write flags rather than per-slot -- (0,1) and (1,0) both
     * occur and both mean a single write -- and the destination count is
     * their popcount.
     *
     * Leaving them zero is what made the first 37 groups undecodable: the
     * bytes of a destination section were present and the header said there
     * was none, so the decoder's accounting ran off the end. */
    if dst_ops[0].is_some() {
        let _ = hdr.set("w0p", 1);
    }
    if dst_ops[1].is_some() {
        let _ = hdr.set("w1p", 1);
    }
    set.clear();

    let parts = Parts { alutype: ALUTYPE_MAIN, instrs, lower, upper, iss, dst, align_pad: 0 };
    close(&parts, hdr).map_err(BuildError::Group)
}

/// A resolved [`super::sel::SelOp::Ld`]'s destination run and address pair,
/// each its first register: a temporary destination and a plain address.
fn mem_operands(g: &super::sel::SelGroup) -> Result<(Operand, Operand), BuildError> {
    use super::sel::{Bank, Mods, SelDst, SelSrc};
    let Some(SelDst::Fixed { bank: Bank::Temp, reg: d }) = g.dst else {
        return Err(BuildError::Unsupported("an ld not writing temporaries"));
    };
    let Some(SelSrc::Fixed { bank, reg: a, mods }) = g.srcs[0] else {
        return Err(BuildError::Unsupported("an ld whose address is not resolved"));
    };
    if mods != Mods::default() {
        return Err(BuildError::Unsupported("an ld address with a modifier"));
    }
    Ok((Operand { bank: Bank::Temp.hw(), index: u32::from(d) }, Operand { bank: bank.hw(), index: u32::from(a) }))
}

/// The narrowest upper source section, for the placeholder every group needs.
pub(super) fn narrowest_upper_src() -> Result<u16, BuildError> {
    let set = super::isa::bit_set(super::isa::BitSetId::Src);
    set.variants
        .iter()
        .enumerate()
        .filter(|(_, v)| v.upper_src == Some(true))
        .min_by_key(|(_, v)| v.bytes)
        .map(|(i, _)| i as u16)
        .ok_or(BuildError::Unsupported("no upper source variant in the tables"))
}

/// A tiny helper so the phase list can be checked without an allocator.
trait ToVecInPlace {
    fn to_vec_in_place(&self) -> heapless_set::PhaseSet;
}
impl ToVecInPlace for [u8] {
    fn to_vec_in_place(&self) -> heapless_set::PhaseSet {
        let mut s = heapless_set::PhaseSet::default();
        for &p in self {
            s.push(p);
        }
        s.sort_dedup();
        s
    }
}

/// A sorted, deduplicated phase set of at most [`MAX_INSTRS`] entries, without
/// an allocator: the builder runs in `no_std` with only the caller's arena,
/// and a group can never have more phases than it has slots.
pub mod heapless_set {
    use super::MAX_INSTRS;

    #[derive(Default)]
    pub struct PhaseSet {
        buf: [u8; MAX_INSTRS],
        len: usize,
    }
    impl PhaseSet {
        pub fn push(&mut self, p: u8) {
            if self.len < MAX_INSTRS {
                self.buf[self.len] = p;
                self.len += 1;
            }
        }
        pub fn sort_dedup(&mut self) {
            self.buf[..self.len].sort_unstable();
            let mut w = 0;
            for i in 0..self.len {
                if w == 0 || self.buf[w - 1] != self.buf[i] {
                    self.buf[w] = self.buf[i];
                    w += 1;
                }
            }
            self.len = w;
        }
        pub fn clear(&mut self) {
            self.len = 0;
        }
    }
    impl core::ops::Deref for PhaseSet {
        type Target = [u8];
        fn deref(&self) -> &[u8] {
            &self.buf[..self.len]
        }
    }
}

/// The largest run of registers one `uvsw.write` can carry, measured from the
/// header field rather than assumed: `rpt` is narrow and `Region::set` refuses
/// a value it cannot hold, so the cap is whatever that field accepts.
pub(super) fn max_repeat() -> u32 {
    let Some(hv) = super::pack::header_variant_of(ALUTYPE_MAIN) else { return 1 };
    (1..=16).rev().find(|n| Region::new(BitSetId::IgrpHdr, hv).set("rpt", *n).is_ok()).unwrap_or(1)
}

/// One backend-phase group with a single source and no destination.
///
/// Both halves of the output epilogue have this shape. `end` marks the last
/// group of the shader and `rpt` the number of consecutive registers the
/// write covers.
fn backend_group(
    op: &'static str,
    bank: u32,
    index: u32,
    rpt: u32,
    end: bool,
    align_pad: u8,
    extra: &[(&'static str, u32)],
    iss4_fte: bool,
) -> Result<Group, BuildError> {
    let src_ops = [Some(Operand { bank, index }), None, None, None, None, None];
    backend_group_srcs(op, &src_ops, rpt, end, align_pad, extra, iss4_fte)
}

/// [`backend_group`] with any sources: `emitpix` reads three.
fn backend_group_srcs(
    op: &'static str,
    src_ops: &[Option<Operand>; 6],
    rpt: u32,
    end: bool,
    align_pad: u8,
    extra: &[(&'static str, u32)],
    iss4_fte: bool,
) -> Result<Group, BuildError> {
    const PH_BACKEND: u8 = 6;
    let r = instr_region(op, PH_BACKEND, &[Mods::default(); 3], extra).map_err(BuildError::Form)?;
    let slot = super::pack::slot_of(PH_BACKEND)
        .ok_or(BuildError::Phases(super::pack::NotPackable::UnknownPhase { phase: PH_BACKEND }))?;
    let mut instrs: [Option<(u8, Region)>; MAX_INSTRS] = [None; MAX_INSTRS];
    instrs[slot as usize] = Some((PH_BACKEND, r));

    let v = match instr::pinned_src_variant(op) {
        Some(v) => v,
        None => choose_src_variant(src_ops, 0).map_err(BuildError::Fit)?,
    };
    let mut lower = Region::new(BitSetId::Src, v);
    fill_srcs(&mut lower, src_ops, 0).map_err(BuildError::Fit)?;

    let hv = super::pack::header_variant_of(ALUTYPE_MAIN).ok_or(BuildError::Unsupported("no main header variant"))?;
    let mut hdr = Region::new(BitSetId::IgrpHdr, hv);
    let oporg =
        super::pack::oporg_for(&[PH_BACKEND]).ok_or(BuildError::Phases(super::pack::NotPackable::NotAKnownSet))?;
    hdr.set("oporg", oporg).map_err(|_| BuildError::Unsupported("oporg does not fit the header"))?;
    hdr.set("rpt", rpt).map_err(|_| BuildError::Unsupported("the repeat count does not fit the header"))?;
    if end {
        hdr.set("end", 1).map_err(|_| BuildError::Unsupported("no end bit in the header"))?;
    }

    /* The upper section is present whenever the lower one is, and the ISS
     * whenever the group is main-ALU with operands. Both are empty here, and
     * both are what the corpus measurement says, not what looks tidy. */
    let upper = match super::pack::upper_present(true) {
        true => Some(Region::new(BitSetId::Src, narrowest_upper_src()?)),
        false => None,
    };
    let mut iss = super::pack::iss_present(ALUTYPE_MAIN, true).then(|| Region::new(BitSetId::Iss, 0));
    /* pco's `group_map(O_UVSW_WRITE)` sets `is[4] = fte`: the write takes
     * its data through the feed-through, and every one of the corpus's 796
     * `uvsw.write` groups carries it. Left at `ft0` the group decodes, and
     * writes whatever phase 0 left behind. */
    if iss4_fte {
        let r = iss.as_mut().ok_or(BuildError::Unsupported("no ISS section to route the write through"))?;
        r.set("is4", IS4_FTE).map_err(|_| BuildError::Unsupported("is4 does not take fte"))?;
    }

    let parts = Parts { alutype: ALUTYPE_MAIN, instrs, lower: Some(lower), upper, iss, dst: None, align_pad };
    close(&parts, hdr).map_err(BuildError::Group)
}

/// `fte` in the `is4_sel` enum (`ft0 ft1 ft2 fte`).
const IS4_FTE: u32 = 3;

/// How many dwords one `ld` reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LdBurst {
    /// 1..=16 dwords, in the instruction: pco's `ld`, form `ld_immbl`
    /// (`burstlen` is `F_UINT4_POS_WRAP`, so 16 is written as 0).
    Imm(u8),
    /// The count a register holds, read through source slot `s1`: pco's
    /// `ld.regbl`, form `ld_regbl` (`srcselbl` = s1). pco writes 0 there for
    /// 1024 (`trans_flush_tile_buffer`).
    Reg(Operand),
}

/// pco's `OM_MCU_CACHE_MODE_LD`, the `cachemode_ld` field.
/// `get_ld_cache_mode` picks `bypass` for a coherent or volatile access and
/// `normal` otherwise; pco's own programs never ask for `force_line_fill`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LdCache {
    Normal,
    Bypass,
    ForceLineFill,
}

impl LdCache {
    fn name(self) -> &'static str {
        match self {
            LdCache::Normal => "normal",
            LdCache::Bypass => "bypass",
            LdCache::ForceLineFill => "force_line_fill",
        }
    }
}

/// One USC global memory load: `burst` dwords from the 64-bit device
/// address in `addr`, `addr + 1` (low dword first) into `dst`, `dst + 1`, ...
///
/// The data arrives on data-return channel `drc`; nothing may read `dst`
/// before a `wdf` on that channel ([`super::fragment::wait_data`] for DRC 0).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ld {
    pub dst: Operand,
    /// The first register of the address pair.
    pub addr: Operand,
    pub burst: LdBurst,
    /// 0 or 1; pco uses 0 for every load.
    pub drc: u8,
    pub cache: LdCache,
    /// The header's `olchk`, `cc`, `end` and `atom` (`OM_ALU_RPT1`).
    pub olchk: bool,
    pub cc: u32,
    pub end: bool,
    pub atom: bool,
}

impl Ld {
    /// `ld` of `burst` dwords on DRC 0, cache mode normal, no header
    /// modifier: what pco's `trans_load_buffer` and `trans_load_global` emit.
    pub fn imm(dst: Operand, addr: Operand, burst: u8) -> Ld {
        Ld {
            dst,
            addr,
            burst: LdBurst::Imm(burst),
            drc: 0,
            cache: LdCache::Normal,
            olchk: false,
            cc: 0,
            end: false,
            atom: false,
        }
    }
}

/// An `ld` group: pco's `group_map(O_LD)` and `group_map(O_LD_REGBL)` (Mesa
/// `pco_map.py`, MIT, read and transcribed).
///
/// A main-ALU group with only the backend phase: header `oporg = be`, no
/// write port (`w0p = w1p = 0`), `rpt = 1`, and `olchk`, `cc`, `end`, `atom`
/// from the modifiers. The address goes in source slot `s0` (`srcseladd =
/// s0`), the register burst length in `s1` (`srcselbl = s1`), and the
/// destination -- the backend writes it itself, there is no destination
/// section -- in `s3`. Either register may be an `idx0`/`idx1` operand, as
/// pco's tile-buffer flush writes `pixout[idx0]`.
pub fn build_ld(ld: &Ld) -> Result<Group, BuildError> {
    use super::isa::PH_BACKEND;
    const SRCSEL_S0: u32 = 0;
    const SRCSEL_S1: u32 = 1;
    if ld.drc > 1 {
        return Err(BuildError::Unsupported("a data-return channel other than 0 or 1"));
    }
    let cache = enum_val("cachemode_ld", ld.cache.name())?;
    let (op, extra, burst_reg) = match ld.burst {
        LdBurst::Imm(n @ 1..=16) => (
            "ld",
            [("drc", ld.drc as u32), ("srcseladd", SRCSEL_S0), ("cachemode_ld", cache), ("burstlen", n as u32)],
            None,
        ),
        LdBurst::Imm(_) => return Err(BuildError::Unsupported("an immediate burst outside 1..16 dwords")),
        LdBurst::Reg(r) => (
            "ld.regbl",
            [("drc", ld.drc as u32), ("srcseladd", SRCSEL_S0), ("cachemode_ld", cache), ("srcselbl", SRCSEL_S1)],
            Some(r),
        ),
    };
    let r = instr_region(op, PH_BACKEND, &[Mods::default(); 3], &extra).map_err(BuildError::Form)?;
    let slot = super::pack::slot_of(PH_BACKEND)
        .ok_or(BuildError::Phases(super::pack::NotPackable::UnknownPhase { phase: PH_BACKEND }))?;
    let mut instrs: [Option<(u8, Region)>; MAX_INSTRS] = [None; MAX_INSTRS];
    instrs[slot as usize] = Some((PH_BACKEND, r));

    let lower_ops = [Some(ld.addr), burst_reg, None, None, None, None];
    let mut lower = Region::new(BitSetId::Src, choose_src_variant(&lower_ops, 0).map_err(BuildError::Fit)?);
    fill_srcs(&mut lower, &lower_ops, 0).map_err(BuildError::Fit)?;
    let upper_ops = [None, None, None, Some(ld.dst), None, None];
    let mut upper = Region::new(BitSetId::Src, choose_src_variant(&upper_ops, 0).map_err(BuildError::Fit)?);
    fill_srcs(&mut upper, &upper_ops, 0).map_err(BuildError::Fit)?;

    let hv = super::pack::header_variant_of(ALUTYPE_MAIN).ok_or(BuildError::Unsupported("no main header variant"))?;
    let mut hdr = Region::new(BitSetId::IgrpHdr, hv);
    let oporg =
        super::pack::oporg_for(&[PH_BACKEND]).ok_or(BuildError::Phases(super::pack::NotPackable::NotAKnownSet))?;
    for (f, v) in [
        ("oporg", oporg),
        ("rpt", 1),
        ("olchk", ld.olchk as u32),
        ("cc", ld.cc),
        ("end", ld.end as u32),
        ("atom", ld.atom as u32),
    ] {
        hdr.set(f, v).map_err(|_| BuildError::Unsupported("a header field that does not take its value"))?;
    }

    let iss = super::pack::iss_present(ALUTYPE_MAIN, true).then(|| Region::new(BitSetId::Iss, 0));
    let parts =
        Parts { alutype: ALUTYPE_MAIN, instrs, lower: Some(lower), upper: Some(upper), iss, dst: None, align_pad: 0 };
    close(&parts, hdr).map_err(BuildError::Group)
}

/// `pco_add64_32(.s = true)`: the 64-bit address `{lo, hi} + off` into the
/// pair `dst`, `dst + 1` (low dword first), as pco's tile-buffer store
/// computes a pixel's address in its tile buffer (`trans_store_output_fs`,
/// pco_trans_nir.c:675-683): `lo` the buffer's low dword, `hi` its high one
/// (pco moves it to a temporary first), `off` the `tiled_st_comp` special
/// register. One phase-0 `add64_32` writing both ports, `olchk` set, `is0 =
/// s0` and `is5 = fte`, as pco's group is (`tests/es3_pvr_mrt4.rs` holds it
/// to pco's bytes).
pub fn build_add64_32(dst: Operand, lo: Operand, hi: Operand, off: Operand) -> Result<Group, BuildError> {
    use super::isa::PH_0;
    let r =
        instr_region("add64_32", PH_0, &[Mods::default(); 3], &[("s", 1), ("s2neg", 0)]).map_err(BuildError::Form)?;
    let slot =
        super::pack::slot_of(PH_0).ok_or(BuildError::Phases(super::pack::NotPackable::UnknownPhase { phase: PH_0 }))?;
    let mut instrs: [Option<(u8, Region)>; MAX_INSTRS] = [None; MAX_INSTRS];
    instrs[slot as usize] = Some((PH_0, r));
    let ops = [Some(lo), Some(hi), Some(off), None, None, None];
    let mux = enum_val("is0_sel", "s0")?;
    let mut lower = Region::new(BitSetId::Src, choose_src_variant(&ops, mux).map_err(BuildError::Fit)?);
    fill_srcs(&mut lower, &ops, mux).map_err(BuildError::Fit)?;
    let upper = Some(Region::new(BitSetId::Src, narrowest_upper_src()?));
    let mut iss = Region::new(BitSetId::Iss, 0);
    iss.set("is5", enum_val("is5_sel", "fte")?).map_err(|_| BuildError::Unsupported("is5 does not take fte"))?;
    let dst_ops = [Some(dst), Some(Operand { bank: dst.bank, index: dst.index + 1 })];
    let dv = super::legalise::choose_dst_variant(&dst_ops).map_err(BuildError::Fit)?;
    let mut d = Region::new(BitSetId::Dst, dv);
    super::legalise::fill_dsts(&mut d, &dst_ops).map_err(BuildError::Fit)?;
    let hv = super::pack::header_variant_of(ALUTYPE_MAIN).ok_or(BuildError::Unsupported("no main header variant"))?;
    let mut hdr = Region::new(BitSetId::IgrpHdr, hv);
    let oporg = super::pack::oporg_for(&[PH_0]).ok_or(BuildError::Phases(super::pack::NotPackable::NotAKnownSet))?;
    for (f, v) in [("oporg", oporg), ("w0p", 1), ("w1p", 1), ("olchk", 1), ("rpt", 1)] {
        hdr.set(f, v).map_err(|_| BuildError::Unsupported("a header field that does not take its value"))?;
    }
    let parts =
        Parts { alutype: ALUTYPE_MAIN, instrs, lower: Some(lower), upper, iss: Some(iss), dst: Some(d), align_pad: 0 };
    close(&parts, hdr).map_err(BuildError::Group)
}

/// `pco_st_tiled`: one 32-bit dword `data` stored to the tile-buffer address
/// in the pair `addr`, `addr + 1` under the sample mask `mask`, on DRC 0,
/// cache mode write-through (`trans_store_output_fs`, pco_trans_nir.c:
/// 708-715). Form `st_immbl_tiled`, burst 1; the data in source slot s0, the
/// address in s3 and the mask in s4 (`srcseldata`, `srcseladd`, `srcmask`);
/// header `oporg = be`, no write port, `olchk`. Nothing may overwrite
/// `data`, `addr` or `mask` before a `wdf` on DRC 0
/// ([`super::fragment::wait_data`]), which pco places after each store.
pub fn build_st_tiled(data: Operand, addr: Operand, mask: Operand) -> Result<Group, BuildError> {
    use super::isa::PH_BACKEND;
    const S0: u32 = 0;
    const S3: u32 = 3;
    const S4: u32 = 4;
    let extra = [
        ("drc", 0),
        ("srcseladd", S3),
        ("burstlen", 1),
        ("cachemode_st", enum_val("cachemode_st", "write_through")?),
        ("srcseldata", S0),
        ("dsize", enum_val("dsize", "32bit")?),
        ("srcmask", S4),
    ];
    let r = instr_region("st.tiled", PH_BACKEND, &[Mods::default(); 3], &extra).map_err(BuildError::Form)?;
    let slot = super::pack::slot_of(PH_BACKEND)
        .ok_or(BuildError::Phases(super::pack::NotPackable::UnknownPhase { phase: PH_BACKEND }))?;
    let mut instrs: [Option<(u8, Region)>; MAX_INSTRS] = [None; MAX_INSTRS];
    instrs[slot as usize] = Some((PH_BACKEND, r));
    let lower_ops = [Some(data), None, None, None, None, None];
    let mut lower = Region::new(BitSetId::Src, choose_src_variant(&lower_ops, 0).map_err(BuildError::Fit)?);
    fill_srcs(&mut lower, &lower_ops, 0).map_err(BuildError::Fit)?;
    let upper_ops = [None, None, None, Some(addr), Some(mask), None];
    let mut upper = Region::new(BitSetId::Src, choose_src_variant(&upper_ops, 0).map_err(BuildError::Fit)?);
    fill_srcs(&mut upper, &upper_ops, 0).map_err(BuildError::Fit)?;
    let hv = super::pack::header_variant_of(ALUTYPE_MAIN).ok_or(BuildError::Unsupported("no main header variant"))?;
    let mut hdr = Region::new(BitSetId::IgrpHdr, hv);
    let oporg =
        super::pack::oporg_for(&[PH_BACKEND]).ok_or(BuildError::Phases(super::pack::NotPackable::NotAKnownSet))?;
    for (f, v) in [("oporg", oporg), ("rpt", 1), ("olchk", 1)] {
        hdr.set(f, v).map_err(|_| BuildError::Unsupported("a header field that does not take its value"))?;
    }
    let iss = super::pack::iss_present(ALUTYPE_MAIN, true).then(|| Region::new(BitSetId::Iss, 0));
    let parts =
        Parts { alutype: ALUTYPE_MAIN, instrs, lower: Some(lower), upper: Some(upper), iss, dst: None, align_pad: 0 };
    close(&parts, hdr).map_err(BuildError::Group)
}

/// `savmsk` in mode `icm`: the input coverage mask, the multisampled half
/// of a tile-buffer store's mask (pco_trans_nir.c:695-699), shaped as
/// [`super::shapes::SAVMSK`].
pub const SAVMSK_ICM: super::shapes::Template = super::shapes::Template {
    name: "savmsk.icm",
    bitwise: false,
    dst: true,
    dst_w1: false,
    header: &[],
    steps: &[super::shapes::Step { op: "savmsk", phase: super::isa::PH_BACKEND, fields: &[("msk_mode", "icm")] }],
    slots: [Some(super::shapes::Arg::Special(0)), None, None, None, None, None],
    mux: None,
    iss: &[],
};

/// `pco_csel(.tst_op_main = GZERO, .tst_type_main = U32)`: `dest = c > 0 ?
/// x : y`, the tile-buffer store's choice of the single-sampled mask `x`
/// over the multisampled one `y` (pco_trans_nir.c:701-707): `ft0 = x` (s0),
/// `ft1 = y` (s3), `c` on the feed-through (s1), `movc` taking ft0 when the
/// test holds and ft1 (`is4`) when not. Operands (`c`, `x`, `y`).
pub const CSEL_GZ: super::shapes::Template = {
    use super::isa::{PH_0, PH_1, PH_2_MOV, PH_2_TST};
    use super::shapes::{Arg, Step, Template};
    Template {
        name: "csel.gz",
        bitwise: false,
        dst: true,
        dst_w1: false,
        header: &[],
        steps: &[
            Step { op: "mbyp", phase: PH_0, fields: &[] },
            Step { op: "mbyp", phase: PH_1, fields: &[] },
            Step {
                op: "tst",
                phase: PH_2_TST,
                fields: &[("tst_op", "gz"), ("pwen", "0"), ("type", "u32"), ("p2end", "1"), ("elem", "0")],
            },
            Step {
                op: "movc",
                phase: PH_2_MOV,
                fields: &[("movw0", "ft0"), ("movw1", "ft0"), ("maskw0", "eall"), ("p2end", "0")],
            },
        ],
        slots: [Some(Arg::Op(1)), Some(Arg::Op(0)), None, Some(Arg::Op(2)), None, None],
        mux: Some("s1"),
        iss: &[("is1", "fte"), ("is4", "ft1")],
    }
};

/// The special register holding a pixel's offset of output dword `c` in a
/// tile buffer, `PCO_SR_TILED_ST_COMP0 + c` (58..61, then 123..126 for 4..7;
/// docs/online-shaderc/isa.md).
pub const fn tiled_st_comp(c: u16) -> u16 {
    if c < 4 {
        58 + c
    } else {
        123 + c - 4
    }
}

/// The groups that store `n` output dwords to a tile buffer, in pco's order
/// (`trans_store_output_fs`): the sample mask first -- `savmsk.vm`,
/// `savmsk.icm`, `fs_is_single_sampled` (`pck.cov` of 1.0, a shift right by
/// one, `tstz`) and the `csel` between the two -- then per dword the
/// buffer's high address dword moved to a temporary, the `add64_32` of the
/// pixel's offset, the `st.tiled` and its `wdf`. pco recomputes the mask
/// for every dword; it is computed once here, into `scratch + 2`, and every
/// store takes the high dword in `scratch` and the address pair in
/// `scratch + 3`, `+ 4`, once the `wdf` after the store before has drained
/// it. The dword itself is moved to `scratch + 5`, the register after the
/// address pair: pco's store builds the vector `{lo, hi, data}` and names
/// its third component as the data (pco_trans_nir.c:664-692), and the
/// BXS-4-64 takes the stored dword from there whatever `srcseldata` names
/// (an AM62P probe at d3c73651 read back an unwritten `scratch + 5` in every
/// spilled attachment until the dword was put there). Six temporaries from
/// `scratch`.
struct TileStores {
    /// (shared register of the buffer's address pair, dword index in the
    /// target, the temporary holding the dword), in emit order.
    dwords: [(u16, u16, u16); 16],
    n: usize,
    scratch: u16,
}

impl TileStores {
    /// Groups of the mask, then five per dword.
    const MASK_GROUPS: usize = 6;
    const DWORD_GROUPS: usize = 5;
    /// Temporaries from `scratch`: the masks, the high dword, and the
    /// address pair with the dword after it.
    const TEMPS: u16 = 6;

    fn groups(&self) -> usize {
        if self.n == 0 {
            0
        } else {
            Self::MASK_GROUPS + Self::DWORD_GROUPS * self.n
        }
    }

    fn group(&self, k: usize) -> Result<Group, BuildError> {
        use super::shapes::{build_opt, PCK_COV, SAVMSK, TSTZ, USHR};
        const SPECIAL: u32 = 0;
        const TEMP: u32 = 1;
        const SHARED: u32 = 4;
        /* pco_fone and pco_one: special 64 (1.0) and special 1 (1) */
        const FONE: u32 = 64;
        const ONE: u32 = 1;
        let t = |r: u16| Operand { bank: TEMP, index: u32::from(r) };
        let s = self.scratch;
        let (vm, icm, mask) = (t(s), t(s + 1), t(s + 2));
        if k < Self::MASK_GROUPS {
            return match k {
                0 => build_opt(&SAVMSK, &[None; 3], Some(vm)),
                1 => build_opt(&SAVMSK_ICM, &[None; 3], Some(icm)),
                2 => build_opt(&PCK_COV, &[Some(Operand { bank: SPECIAL, index: FONE }), None, None], Some(mask)),
                3 => build_opt(&USHR, &[Some(mask), Some(Operand { bank: SPECIAL, index: ONE }), None], Some(mask)),
                4 => build_opt(&TSTZ, &[Some(mask), None, None], Some(mask)),
                _ => build_opt(&CSEL_GZ, &[Some(mask), Some(vm), Some(icm)], Some(mask)),
            };
        }
        let k = k - Self::MASK_GROUPS;
        let (sh, c, data) = self.dwords[k / Self::DWORD_GROUPS];
        let (hi, addr, value) = (t(s), t(s + 3), s + 5);
        let sh = |i: u16| Operand { bank: SHARED, index: u32::from(sh + i) };
        let copy = |bank, reg, dst| {
            use super::sel::{OpType, SelDst, SelGroup, SelOp, SelSrc};
            build_group(&SelGroup {
                op: SelOp::Copy,
                ty: OpType::F32,
                dst: Some(SelDst::Fixed { bank: super::sel::Bank::Temp, reg: dst }),
                srcs: [Some(SelSrc::Fixed { bank, reg, mods: Mods::default() }), None, None],
            })
        };
        match k % Self::DWORD_GROUPS {
            0 => copy(super::sel::Bank::Shared, sh(1).index as u16, s),
            1 => build_add64_32(addr, sh(0), hi, Operand { bank: SPECIAL, index: u32::from(tiled_st_comp(c)) }),
            /* pco's `vec {lo, hi, data}`: the dword after the address pair */
            2 => copy(super::sel::Bank::Temp, data, value),
            3 => build_st_tiled(t(value), addr, mask),
            _ => super::fragment::wait_data(),
        }
    }
}

/// One output dword the epilogue writes: where it comes from and where it
/// goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OutWrite {
    pub bank: super::sel::Bank,
    pub reg: u16,
    /// The dword of the vertex output this lands in: `uvsw.write`'s
    /// `imm_addr`.
    pub addr: u8,
}

/// The files `uvsw.write` is seen reading in the corpus: temp 683, vtxin 106,
/// special 7 of 796. A write from any other file (a uniform) takes a move
/// first, which `prepare` inserts.
pub const UVSW_WRITE_BANKS: &[super::sel::Bank] =
    &[super::sel::Bank::Temp, super::sel::Bank::VtxIn, super::sel::Bank::Special];

/// The output writes a vertex shader's outputs ask for, with their addresses.
///
/// `gl_Position` is dwords 0..3 and the varyings follow in the order the
/// module declares them, at the offsets [`vertex_output_offsets`] gives --
/// the same function the record's `vtxout_off` comes from, so the two cannot
/// disagree. A component is written from the register `assignment` gave its
/// value, or from the fixed register selection named.
///
/// `gl_PointSize` follows the varyings. Refuses a fragment output.
pub fn vertex_output_writes(
    outputs: &[(crate::shaderc::online::ir::IoSlot, [Option<super::sel::SelSrc>; 4])],
    assignment: &[u16],
    io_out: &[crate::shaderc::online::ir::IoDecl<'_>],
    out: &mut [OutWrite],
) -> Result<usize, BuildError> {
    use super::sel::{Bank, SelSrc};
    use crate::shaderc::online::ir::{IoKind, IoSlot};
    let mut widths = [0u8; 16];
    let mut interps = [0u8; 16];
    let mut locs = [0u8; 16];
    let mut nv = 0usize;
    for io in io_out.iter().filter(|io| io.kind == IoKind::Varying) {
        if nv >= widths.len() {
            return Err(BuildError::Unsupported("more varyings than the record holds"));
        }
        widths[nv] = io.components;
        interps[nv] = io.interp;
        locs[nv] = io.location;
        nv += 1;
    }
    let mut offs = [0u8; 16];
    let psize_at = vertex_output_offsets(&widths[..nv], &interps[..nv], &mut offs)?;

    let mut n = 0usize;
    for (slot, comps) in outputs {
        let base = match slot {
            IoSlot::Position => 0u8,
            IoSlot::Varying(loc) => {
                let i = locs[..nv]
                    .iter()
                    .position(|l| l == loc)
                    .ok_or(BuildError::Unsupported("an output varying the module does not declare"))?;
                offs[i]
            }
            IoSlot::FragColor(_) | IoSlot::FragDepth => {
                return Err(BuildError::Unsupported("a fragment output: the pixel output write is not built yet"))
            }
            /* After the varyings: pco's record for a shader writing it puts
             * `vs_psize_off` at 4 + the varyings' dwords (measured with
             * pco_shc: 6 behind one vec2), the dword the record states. */
            IoSlot::PointSize => psize_at,
            _ => return Err(BuildError::Unsupported("an output slot a vertex shader does not write")),
        };
        for (lane, c) in comps.iter().enumerate() {
            let Some(c) = c else { continue };
            let (bank, reg) = match *c {
                SelSrc::Virtual { v, mods } if mods == Mods::default() => {
                    let r = *assignment
                        .get(v.0 as usize)
                        .ok_or(BuildError::Unsupported("an output value the allocator did not place"))?;
                    if r == super::alloc::UNASSIGNED {
                        return Err(BuildError::Unsupported("an output value the allocator did not place"));
                    }
                    (Bank::Temp, r)
                }
                SelSrc::Fixed { bank, reg, mods } if mods == Mods::default() && UVSW_WRITE_BANKS.contains(&bank) => {
                    (bank, reg)
                }
                _ => return Err(BuildError::Unsupported(OUTPUT_NEEDS_A_MOVE)),
            };
            if n >= out.len() {
                return Err(BuildError::Unsupported("more output components than the caller made room for"));
            }
            out[n] = OutWrite { bank, reg, addr: base + lane as u8 };
            n += 1;
        }
    }
    Ok(n)
}

/// An output component the write cannot take as it stands: a modifier, an
/// immediate, or a file `uvsw.write` is never seen reading. `prepare` moves
/// these into a temporary first, so reaching this is a caller that skipped it.
pub const OUTPUT_NEEDS_A_MOVE: &str = "an output component that needs a move first (prepare was not run)";

/// The output-write epilogue: what a vertex shader does after its arithmetic.
///
/// Each write names its source register and the output dword it lands in.
/// `uvsw.write` carries the dword in `imm_addr`, and a group with repeat
/// count `n` writes `n` consecutive registers to `n` consecutive dwords, so
/// a run consecutive in both becomes one group (temp and vtxin sources
/// only; a special-register source is always a repeat-1 group) exactly as the reference
/// compiler emits it (`es100/texfill.vert` ends `uvsw.write` rpt 2
/// from Temp0 at `imm_addr` 4, `uvsw.write` rpt 4 from Temp2 at 0,
/// `uvsw.emit.endtask` with `end`).
///
/// This file used to read the opposite: that the write carried no
/// destination and an implicit pointer advanced by the repeat count. It
/// never set `imm_addr`, so every component went to dword 0, and it wrote in
/// selection's output order, which puts a varying before `gl_Position`.
/// pvrgpu-platform's corpus measurement (no shader's `(imm_addr, rpt)` spans
/// ever overlap; `roundtrip::uvsw_writes_immediate_address_never_overlaps`)
/// and pco's `encode_map(O_UVSW_WRITE)` (`imm_addr` from the operation's
/// second source) say it is an address.
///
/// Returns how many groups were written into `out`; `out` takes `Option`
/// slots so the caller need not invent a placeholder group to fill it with.
pub fn build_output_writes(writes: &[OutWrite], out: &mut [Option<Group>]) -> Result<usize, BuildError> {
    let cap = max_repeat();
    let mut n = 0usize;
    let mut i = 0usize;
    while i < writes.len() {
        let w = writes[i];
        /* A run is consecutive in BOTH the register and the address: the
         * repeat advances the two together. */
        let mut run = 1u32;
        while (i + run as usize) < writes.len() && run < cap {
            let x = writes[i + run as usize];
            /* A repeat over a special register or a constant is not honoured
             * by the hardware (pvr-centroid-scalar.md): such a write stays a
             * group of its own. */
            if w.bank == super::sel::Bank::Special
                || x.bank != w.bank
                || x.reg as u32 != w.reg as u32 + run
                || x.addr as u32 != w.addr as u32 + run
            {
                break;
            }
            run += 1;
        }
        if n >= out.len() {
            return Err(BuildError::Unsupported("more output-write groups than the caller made room for"));
        }
        /* `dsel = w0` is the encoding's zero and pco's constant. */
        out[n] = Some(backend_group(
            "uvsw.write",
            w.bank.hw(),
            w.reg as u32,
            run,
            false,
            0,
            &[("imm_addr", w.addr as u32)],
            true,
        )?);
        n += 1;
        i += run as usize;
    }
    if n >= out.len() {
        return Err(BuildError::Unsupported("no room for the end-of-task group"));
    }
    /* The task must end even when the shader wrote nothing. */
    out[n] = Some(end_task_group(0)?);
    Ok(n + 1)
}

/// The group that ends the task, optionally carrying the shader's closing
/// alignment block.
///
/// `align_pad` is the block's size in bytes. It is a trailer inside this
/// group -- the marker `0xf0 | words` followed by `0xff` filler -- and the
/// group's own length covers it, which is why it is chosen here rather than
/// appended afterwards.
pub fn end_task_group(align_pad: u8) -> Result<Group, BuildError> {
    /* Special register 0, the source the reference compiler gives it. */
    const BANK_SPECIAL: u32 = 0;
    backend_group("uvsw.emit.endtask", BANK_SPECIAL, 0, 1, true, align_pad, &[], false)
}

/// The boundary a shader's closing alignment block leaves it on.
///
/// Measured over the offline table: all 1,518 alignment blocks in it leave
/// the shader at a multiple of 8 bytes (763 of them also at a multiple of 16,
/// which is why 16 would have fitted the data and been wrong). 1,493 have
/// further bytes after them, so a blob holds several programs and the block
/// is what separates them.
pub const SHADER_ALIGN: usize = 8;

/// Add `pad` bytes of alignment block to a closed group, keeping its header
/// length true. The block is a trailer inside the group (`0xf0 | words`, then
/// `0xff` filler), counted by `length` and by nothing else -- not by `da`.
pub fn pad_group(g: &mut Group, pad: usize) -> Result<(), BuildError> {
    if pad == 0 {
        return Ok(());
    }
    let total = g.total + pad;
    if !total.is_multiple_of(2) || total / 2 > 16 {
        return Err(BuildError::Group(NoGroup::TooLong { bytes: total }));
    }
    let ap = g.align_pad as usize + pad;
    g.align_pad = u8::try_from(ap).map_err(|_| BuildError::Group(NoGroup::TooLong { bytes: total }))?;
    g.total = total;
    g.hdr.set("length", (total / 2) as u32).map_err(|_| BuildError::Group(NoGroup::TooLong { bytes: total }))?;
    Ok(())
}

/// `if`s nested deeper than this are refused by the assembler.
const MAX_ARMS: usize = 16;

/// One arithmetic group as [`Arithmetic`] places it in `arm` (the innermost
/// open arm and whether its `if` is branched): a predicated arm's groups
/// take its condition, and a read of the pixel waits for the output lock.
fn build_in_arm(g: &super::sel::SelGroup, arm: Option<(super::sel::PredArm, bool)>) -> Result<Group, BuildError> {
    use super::sel::PredArm;
    let mut built = build_group(g)?;
    /* a read of the pixel (an integer target's masked channels,
     * `chain::pack_int_output`) waits for the output lock, as every pixel
     * output reference of pco's does (`ref_needs_olchk`) */
    if reads_pixout(g) {
        built.hdr.set("olchk", 1).map_err(|_| BuildError::Unsupported("no olchk in the header"))?;
    }
    if let Some((arm, false)) = arm {
        /* the then arm runs where the condition held: p0, set by the tstz
         * where it is zero, is clear there */
        let cc = match arm {
            PredArm::Then => "if(!p0)",
            _ => "if(p0)",
        };
        let v = super::shapes::value(super::isa::BitSetId::IgrpHdr, "cc", cc)?;
        built
            .hdr
            .set("cc", v)
            .map_err(|_| BuildError::Unsupported("a group whose header takes no execution condition"))?;
    }
    Ok(built)
}

/// Does the arm that starts at group `from` hold a group, up to the next
/// marker of its own `if`? Markers build nothing; every other group of an
/// arm builds one (a loop edge, the one that builds none, is refused in an
/// arm), so this is "the arm builds bytes".
fn arm_has_groups(groups: &[super::sel::SelGroup], from: usize) -> bool {
    use super::sel::{PredArm, SelOp};
    let mut depth = 0usize;
    for g in groups.iter().skip(from) {
        match g.op {
            SelOp::Pred(PredArm::Then) => depth += 1,
            SelOp::Pred(PredArm::End) if depth > 0 => depth -= 1,
            SelOp::Pred(_) if depth == 0 => return false,
            SelOp::Pred(_) => {}
            _ => return true,
        }
    }
    false
}

/// The bytes of the arm that starts at group `from` as [`Arithmetic`]
/// places it, up to the next marker of its own `if`: each group as
/// [`build_in_arm`] builds it, the `cndef` built with an else marker, and a
/// branch past each nested branched arm that holds a group. One pass, with
/// no recursion: an earlier form assembled the arm again, and each level of
/// nesting stacked another assembler (459,704 bytes of stack for 30 nested
/// `if`s, stack_survey.rs). A group's length does not depend on where it is
/// placed (no loop edge in an arm), nor a branch's on its offset (a fixed
/// field, checked by [`Arithmetic::skip_arm`]).
fn arm_bytes(groups: &[super::sel::SelGroup], from: usize) -> Result<usize, BuildError> {
    use super::sel::{MachineOp, PredArm, SelOp};
    let br_len = super::cf::branch_none_active(0x40)?.total;
    /* the `if`s opened inside the arm, innermost last; the arm itself is
     * branched (only a branched arm is measured) */
    let mut arms = [(PredArm::Then, true); MAX_ARMS];
    let mut depth = 0usize;
    let mut after_cnd_if = false;
    let mut bytes = 0usize;
    let mut k = from;
    while let Some(g) = groups.get(k) {
        k += 1;
        let cnd_if = matches!(g.op, SelOp::Machine(MachineOp::CndIf | MachineOp::CndIfMasked));
        match g.op {
            SelOp::Pred(PredArm::Else | PredArm::End) if depth == 0 => break,
            SelOp::Pred(PredArm::Then) => {
                let slot = arms.get_mut(depth).ok_or(BuildError::Unsupported("`if`s nested too deeply"))?;
                *slot = (PredArm::Then, after_cnd_if);
                depth += 1;
                if after_cnd_if && arm_has_groups(groups, k) {
                    bytes += br_len;
                }
            }
            SelOp::Pred(PredArm::Else) => {
                let branched = arms[depth - 1].1;
                arms[depth - 1] = (PredArm::Else, branched);
                if branched {
                    if groups.get(k).map(|x| x.op) == Some(SelOp::Machine(MachineOp::CndElse)) {
                        bytes += build_group(&groups[k])?.total;
                        k += 1;
                    }
                    if arm_has_groups(groups, k) {
                        bytes += br_len;
                    }
                }
            }
            SelOp::Pred(PredArm::End) => depth -= 1,
            _ => {
                let arm = depth.checked_sub(1).map(|d| arms[d]).unwrap_or((PredArm::Then, true));
                bytes += build_in_arm(g, Some(arm))?.total;
            }
        }
        after_cnd_if = cnd_if;
    }
    Ok(bytes)
}

/// The arithmetic of a program, group by group, with its loops placed: a
/// [`SelOp::LoopBegin`](super::sel::SelOp::LoopBegin) is the address of the
/// group after it and emits nothing; a
/// [`SelOp::LoopEnd`](super::sel::SelOp::LoopEnd) is `br if(p0)` back to it.
///
/// The one place a branch is made, and it holds the rule that makes a plain
/// branch sound here: the back edge must directly follow its loop's own
/// `LoopTest`, the only group that sets p0 for it (`select::verify_loops`
/// checks that the test reads the loop's counter). Anything else is refused.
/// The other branches are forward, past an arm of a branched `if` that no
/// instance runs (`bpred = allp`, [`super::cf::branch_none_active`]), where
/// the mask decides and every instance agrees by construction.
struct Arithmetic<'s> {
    groups: &'s [super::sel::SelGroup],
    next: usize,
    /// Where each open loop's body starts, in bytes from the program's start.
    open: [usize; 4],
    depth: usize,
    /// The group just built was a `LoopTest`.
    after_test: bool,
    /// The group just built entered a branched `if` (`CndIf`).
    after_cnd_if: bool,
    /// The open `if` arms ([`SelOp::Pred`](super::sel::SelOp::Pred)),
    /// innermost last: each arm, and whether its `if` is branched. A
    /// predicated arm's groups take its `cc` until the next marker; a
    /// branched arm's take none. Only branched arms hold `if`s.
    arms: [(super::sel::PredArm, bool); MAX_ARMS],
    arm_depth: usize,
    /// A group built ahead of its turn: the branch past the else arm, after
    /// the `cndef` that switched the mask to it.
    pending: Option<Group>,
}

impl<'s> Arithmetic<'s> {
    fn new(groups: &'s [super::sel::SelGroup]) -> Self {
        Arithmetic {
            groups,
            next: 0,
            open: [0; 4],
            depth: 0,
            after_test: false,
            after_cnd_if: false,
            arms: [(super::sel::PredArm::Then, false); MAX_ARMS],
            arm_depth: 0,
            pending: None,
        }
    }

    /// The innermost open arm.
    fn arm(&self) -> Option<(super::sel::PredArm, bool)> {
        self.arm_depth.checked_sub(1).map(|d| self.arms[d])
    }

    /// Every open arm is branched: no group depends on p0 to know which arm
    /// it is in, so an `if` nested in them may set p0 and the mask.
    fn all_arms_branched(&self) -> bool {
        self.arms[..self.arm_depth].iter().all(|(_, b)| *b)
    }

    /// The branch past the arm that starts at group `from`, when it has
    /// groups: `br` taken when no instance is active
    /// ([`super::cf::branch_none_active`]), landing on the group after the
    /// arm's last. The arm runs to the next marker of its own `if` (an `if`
    /// nested in it is part of it); its bytes are measured by assembling it
    /// here, nested branches included (each group is built again in its
    /// turn; no build depends on where the branch lands).
    fn skip_arm(&self, from: usize) -> Result<Option<Group>, BuildError> {
        if !arm_has_groups(self.groups, from) {
            return Ok(None);
        }
        let bytes = arm_bytes(self.groups, from)?;
        /* The branch's own length does not depend on the offset's value
         * (a fixed field): built once to measure, then with the offset. */
        let probe = super::cf::branch_none_active(bytes as i64)?;
        let br = super::cf::branch_none_active((bytes + probe.total) as i64)?;
        if br.total != probe.total {
            return Err(BuildError::Unsupported("a branch whose length depends on its offset"));
        }
        Ok(Some(br))
    }

    /// The next group, to be placed at byte `at`; `None` after the last.
    fn group(&mut self, at: usize) -> Result<Option<Group>, BuildError> {
        use super::sel::{MachineOp, PredArm, SelOp};
        if let Some(br) = self.pending.take() {
            return Ok(Some(br));
        }
        while let Some(g) = self.groups.get(self.next) {
            self.next += 1;
            match g.op {
                /* An `if` with arithmetic arms: the then arm, the else arm
                 * after it, then the end; never nested, never across a loop
                 * edge, and no group in an arm touches p0 or the mask
                 * (selection's `predicable` holds that; this refuses what
                 * slips past). Predicated (pco_cf.c lower_if_pred_exec): the
                 * then arm right after the condition's tstz.p0. Branched
                 * (lower_if_cond_exec): right after the `cndst` that keeps
                 * its instances, a `br` past each arm with groups, the else
                 * arm's after the `cndef` right after its marker, and the
                 * `cndend` right after the end. */
                SelOp::Pred(m) => {
                    let branched = match (m, self.arm()) {
                        (PredArm::Then, _) if self.after_test && self.all_arms_branched() => false,
                        (PredArm::Then, _) if self.after_cnd_if && self.all_arms_branched() => true,
                        (PredArm::Else, Some((PredArm::Then, b))) => b,
                        (PredArm::End, Some((PredArm::Then | PredArm::Else, b))) => b,
                        _ => return Err(BuildError::Unsupported("an `if` arm marker out of order")),
                    };
                    match m {
                        PredArm::Then => {
                            let slot = self
                                .arms
                                .get_mut(self.arm_depth)
                                .ok_or(BuildError::Unsupported("`if`s nested too deeply"))?;
                            *slot = (m, branched);
                            self.arm_depth += 1;
                        }
                        PredArm::Else => self.arms[self.arm_depth - 1] = (m, branched),
                        PredArm::End => self.arm_depth -= 1,
                    }
                    self.after_test = false;
                    self.after_cnd_if = false;
                    if !branched {
                        continue;
                    }
                    let next = self.groups.get(self.next).map(|x| x.op);
                    match m {
                        PredArm::Then => {
                            if let Some(br) = self.skip_arm(self.next)? {
                                return Ok(Some(br));
                            }
                        }
                        /* the mask switched to the else arm, then the branch
                         * past it; an `if` with an empty arm has no `cndef` */
                        PredArm::Else => {
                            let from = self.next + usize::from(next == Some(SelOp::Machine(MachineOp::CndElse)));
                            let br = self.skip_arm(from)?;
                            if from > self.next {
                                let ef = build_group(&self.groups[self.next])?;
                                self.next += 1;
                                self.pending = br;
                                return Ok(Some(ef));
                            }
                            if let Some(br) = br {
                                return Ok(Some(br));
                            }
                        }
                        PredArm::End => {
                            if next != Some(SelOp::Machine(MachineOp::CndIfEnd)) {
                                return Err(BuildError::Unsupported("a branched `if` that does not leave its mask"));
                            }
                        }
                    }
                }
                SelOp::LoopBegin | SelOp::LoopEnd if self.arm_depth > 0 => {
                    return Err(BuildError::Unsupported("a loop edge inside an `if` arm"));
                }
                SelOp::Machine(
                    MachineOp::LoopTest
                    | MachineOp::Fsinc(_)
                    | MachineOp::PselTrig
                    | MachineOp::AlphaTst
                    | MachineOp::PselOne,
                ) if self.arm_depth > 0 && !self.all_arms_branched() => {
                    return Err(BuildError::Unsupported("a p0 user inside a predicated `if` arm"));
                }
                SelOp::Machine(
                    MachineOp::CndIf | MachineOp::CndIfMasked | MachineOp::CndElse | MachineOp::CndIfEnd,
                ) if self.arm_depth > 0 && !self.all_arms_branched() => {
                    return Err(BuildError::Unsupported("an execution-mask operation inside a predicated `if` arm"));
                }
                SelOp::Machine(m)
                    if m.is_cnd()
                        && self.arm_depth > 0
                        && !matches!(
                            m,
                            MachineOp::CndIf | MachineOp::CndIfMasked | MachineOp::CndElse | MachineOp::CndIfEnd
                        ) =>
                {
                    return Err(BuildError::Unsupported("a loop's execution-mask operation inside an `if` arm"));
                }
                SelOp::LoopBegin => {
                    let slot =
                        self.open.get_mut(self.depth).ok_or(BuildError::Unsupported("loops nested too deeply"))?;
                    *slot = at;
                    self.depth += 1;
                    self.after_test = false;
                }
                SelOp::LoopEnd => {
                    if !self.after_test {
                        return Err(BuildError::Unsupported("a back edge that does not follow its loop's test"));
                    }
                    self.depth =
                        self.depth.checked_sub(1).ok_or(BuildError::Unsupported("a back edge with no loop"))?;
                    self.after_test = false;
                    return super::fragment::branch_back(self.open[self.depth] as i64 - at as i64).map(Some);
                }
                /* At any depth: a `cndef` is built with its else marker (the
                 * marker's arm above), so one met here is out of shape, and
                 * a `cndend` comes right after its end marker. */
                SelOp::Machine(MachineOp::CndElse) => {
                    return Err(BuildError::Unsupported("a `cndef` that does not follow an else marker"));
                }
                SelOp::Machine(MachineOp::CndIfEnd)
                    if self.next < 2 || self.groups[self.next - 2].op != SelOp::Pred(PredArm::End) =>
                {
                    return Err(BuildError::Unsupported("a `cndend` that does not follow an end marker"));
                }
                SelOp::Machine(MachineOp::CndIf | MachineOp::CndIfMasked)
                    if self.groups.get(self.next).map(|x| x.op) != Some(SelOp::Pred(PredArm::Then)) =>
                {
                    return Err(BuildError::Unsupported("a branched `if`'s mask with no arm after it"));
                }
                _ => {
                    /* The p0 the back edge reads: the loop's test, or under
                     * the execution mask the loop's end (`cndlt`). */
                    self.after_test = matches!(g.op, SelOp::Machine(MachineOp::LoopTest | MachineOp::CndLoopEnd));
                    self.after_cnd_if = matches!(g.op, SelOp::Machine(MachineOp::CndIf | MachineOp::CndIfMasked));
                    return build_in_arm(g, self.arm()).map(Some);
                }
            }
        }
        if self.depth != 0 {
            return Err(BuildError::Unsupported("a loop with no back edge"));
        }
        if self.arm_depth != 0 {
            return Err(BuildError::Unsupported("a predicated `if` arm with no end"));
        }
        Ok(None)
    }
}

/// Encode a program's groups with pco's closing rule, from
/// `calc_align_padding` in Mesa `src/imagination/pco/pco_group_instrs.c`
/// (MIT, read and transcribed), `ROGUE_ICACHE_ALIGN = 8`: the LAST group's
/// length is padded to a multiple of 8, and its START is brought to a
/// multiple of 8 by padding the group before it.
///
/// This file used to do only the first half, padding inside the last group
/// so that the shader ENDED aligned; pco's `gl_Position = a_pos` puts six
/// bytes in the `uvsw.write` and none in the end of task, and ours put six
/// in the end of task, starting it at byte 10.
///
/// `next` yields the groups in order; the last one is held back until the
/// padding before it is known. Returns the bytes written.
fn encode_closed(
    mut next: impl FnMut() -> Result<Option<Group>, BuildError>,
    buf: &mut [u8],
) -> Result<usize, BuildError> {
    let enc = |g: &Group, buf: &mut [u8], at: usize| {
        super::encode::encode_group(g, buf, at)
            .map_err(|_| BuildError::Unsupported("the shader does not fit the buffer"))
    };
    let mut off = 0usize;
    /* The group before the one currently held, and where it starts. */
    let mut prev: Option<(usize, Group)> = None;
    let mut held: Option<Group> = None;
    while let Some(g) = next()? {
        if let Some(h) = held.take() {
            if let Some((at, p)) = prev.take() {
                off = at + enc(&p, buf, at)?;
            }
            prev = Some((off, h));
            off += h.total;
        }
        held = Some(g);
    }
    let mut last = held.ok_or(BuildError::Unsupported("a shader with no groups"))?;
    /* The start of the last group: pad the one before it. */
    if let Some((at, mut p)) = prev.take() {
        let start = at + p.total;
        let lead = (SHADER_ALIGN - start % SHADER_ALIGN) % SHADER_ALIGN;
        pad_group(&mut p, lead)?;
        off = at + enc(&p, buf, at)?;
    }
    /* Its length. */
    let tail = (SHADER_ALIGN - last.total % SHADER_ALIGN) % SHADER_ALIGN;
    pad_group(&mut last, tail)?;
    off += enc(&last, buf, off)?;
    debug_assert_eq!(off % SHADER_ALIGN, 0);
    Ok(off)
}

/// A whole vertex shader: the arithmetic, the output writes and the end of
/// task, closed by `encode_closed`'s alignment rule.
///
/// Returns the bytes written into `buf`.
///
/// `writes` are the output components and their addresses, from
/// [`vertex_output_writes`]; see [`build_output_writes`].
pub fn build_shader(
    arithmetic: &[super::sel::SelGroup],
    writes: &[OutWrite],
    buf: &mut [u8],
) -> Result<usize, BuildError> {
    let mut epi: [Option<Group>; 32] = [None; 32];
    let n = build_output_writes(writes, &mut epi)?;
    let mut arith = Arithmetic::new(arithmetic);
    let mut at = 0usize;
    let mut j = 0usize;
    encode_closed(
        || {
            if let Some(g) = arith.group(at)? {
                at += g.total;
                return Ok(Some(g));
            }
            if j < n {
                j += 1;
                return Ok(epi[j - 1]);
            }
            Ok(None)
        },
        buf,
    )
}

/// The value `name` has in the generated enum `enum_name`. Looked up rather
/// than written as a number so a reader can check it against the table.
fn enum_val(enum_name: &str, name: &str) -> Result<u32, BuildError> {
    super::isa_tables::ENUMS
        .iter()
        .find(|e| e.name == enum_name)
        .and_then(|e| e.elems.iter().find(|(_, n)| *n == name))
        .map(|(v, _)| *v)
        .ok_or(BuildError::Unsupported("an enum value the ISA tables do not have"))
}

/// The pixel output register the first colour lands in: special register 32,
/// `PCO_SR_PIXOUT0` (Mesa `pco_map.h.py`, `pco_map_reg_index`, a PIXOUT class
/// register maps to `val + PCO_SR_PIXOUT0` in the special bank). Every
/// fragment blob of the offline table ends by writing it.
pub const PIXOUT0: u16 = 32;

/// Four float colour components in `first..first+3` packed to one RGBA8
/// dword in `dst`: pco's `group_map(O_PCK)` (Mesa `pco_map.py`, MIT, read and
/// transcribed) with `pck_format = u8888`, `scale` set (0..1 to 0..255) and a
/// repeat of 4 walking the source.
///
/// The operation is phase 2's `pck`, which reads its operand through the ISS:
/// `is0 = s2` puts the lower section's third slot on the internal bus, `is3 =
/// fte` hands it to the packer, and `is4 = ft2` routes the packer's result to
/// the write port. `s0` and `s1` name special register 0 as placeholders, as
/// pco's do: the operation's only source is `s2`.
pub fn build_pck_u8888(first: u16, dst: u16) -> Result<Group, BuildError> {
    build_pck("u8888", 1, 4, first, dst)
}

/// [`build_pck_u8888`]'s group in any format: `rpt` components from `first`
/// packed into `dst` -- `f16f16` repeat 2 for two halves of an RGBA16F
/// target's dword, repeat 1 for an R16F one (pco's float-class variants).
pub fn build_pck(format: &str, scale: u32, rpt: u32, first: u16, dst: u16) -> Result<Group, BuildError> {
    use super::isa::PH_2_PCK;
    let extra = [("pck_format", enum_val("pck_format", format)?), ("scale", scale), ("rtz", 0), ("prog", 0)];
    let r = instr_region("pck", PH_2_PCK, &[Mods::default(); 3], &extra).map_err(BuildError::Form)?;
    let slot = super::pack::slot_of(PH_2_PCK)
        .ok_or(BuildError::Phases(super::pack::NotPackable::UnknownPhase { phase: PH_2_PCK }))?;
    let mut instrs: [Option<(u8, Region)>; MAX_INSTRS] = [None; MAX_INSTRS];
    instrs[slot as usize] = Some((PH_2_PCK, r));

    const SPECIAL: u32 = 0;
    const TEMP: u32 = 1;
    let ops = [
        Some(Operand { bank: SPECIAL, index: 0 }),
        Some(Operand { bank: SPECIAL, index: 0 }),
        Some(Operand { bank: TEMP, index: first as u32 }),
        None,
        None,
        None,
    ];
    let mux = enum_val("is0_sel", "s2")?;
    let v = choose_src_variant(&ops, mux).map_err(BuildError::Fit)?;
    let mut lower = Region::new(BitSetId::Src, v);
    fill_srcs(&mut lower, &ops, mux).map_err(BuildError::Fit)?;
    let upper = Some(Region::new(BitSetId::Src, narrowest_upper_src()?));
    let mut iss = Region::new(BitSetId::Iss, 0);
    iss.set("is3", enum_val("is3_sel", "fte")?).map_err(|_| BuildError::Unsupported("is3 does not take fte"))?;
    iss.set("is4", enum_val("is4_sel", "ft2")?).map_err(|_| BuildError::Unsupported("is4 does not take ft2"))?;

    let dst_ops = [Some(Operand { bank: TEMP, index: dst as u32 }), None];
    let dv = super::legalise::choose_dst_variant(&dst_ops).map_err(BuildError::Fit)?;
    let mut d = Region::new(BitSetId::Dst, dv);
    super::legalise::fill_dsts(&mut d, &dst_ops).map_err(BuildError::Fit)?;

    let hv = super::pack::header_variant_of(ALUTYPE_MAIN).ok_or(BuildError::Unsupported("no main header variant"))?;
    let mut hdr = Region::new(BitSetId::IgrpHdr, hv);
    let oporg =
        super::pack::oporg_for(&[PH_2_PCK]).ok_or(BuildError::Phases(super::pack::NotPackable::NotAKnownSet))?;
    hdr.set("oporg", oporg).map_err(|_| BuildError::Unsupported("oporg does not fit the header"))?;
    hdr.set("w0p", 1).map_err(|_| BuildError::Unsupported("no w0p in the header"))?;
    hdr.set("rpt", rpt).map_err(|_| BuildError::Unsupported("the repeat count does not fit the header"))?;

    let parts =
        Parts { alutype: ALUTYPE_MAIN, instrs, lower: Some(lower), upper, iss: Some(iss), dst: Some(d), align_pad: 0 };
    close(&parts, hdr).map_err(BuildError::Group)
}

/// The inverse of [`build_pck_u8888`]: the RGBA8 dword in `src` unpacked to
/// four floats in `dst..dst+3`, 0..255 to 0..1 -- pco's `unpck` of format
/// u8888 with `scale_rtz` and a repeat of 4, as its blend variants unpack
/// the colour already in the pixel.
pub fn build_unpck_u8888(src: u16, dst: u16) -> Result<Group, BuildError> {
    build_unpck("u8888", 1, 4, src, dst)
}

/// [`build_unpck_u8888`]'s group in any format: `f16f16` with no scale,
/// repeat 2 (or 1 for R16F), as pco's float-class blend variants unpack the
/// pixel.
pub fn build_unpck(format: &str, scale_rtz: u32, rpt: u32, src: u16, dst: u16) -> Result<Group, BuildError> {
    use super::isa::PH_0;
    let extra = [
        ("elem", enum_val("upck_elem", "e0")?),
        ("scale_rtz", scale_rtz),
        ("pck_format", enum_val("pck_format", format)?),
    ];
    let r = instr_region("unpck", PH_0, &[Mods::default(); 3], &extra).map_err(BuildError::Form)?;
    let slot =
        super::pack::slot_of(PH_0).ok_or(BuildError::Phases(super::pack::NotPackable::UnknownPhase { phase: PH_0 }))?;
    let mut instrs: [Option<(u8, Region)>; MAX_INSTRS] = [None; MAX_INSTRS];
    instrs[slot as usize] = Some((PH_0, r));
    const TEMP: u32 = 1;
    let ops = [Some(Operand { bank: TEMP, index: src as u32 }), None, None, None, None, None];
    let v = choose_src_variant(&ops, 0).map_err(BuildError::Fit)?;
    let mut lower = Region::new(BitSetId::Src, v);
    fill_srcs(&mut lower, &ops, 0).map_err(BuildError::Fit)?;
    let upper = Some(Region::new(BitSetId::Src, narrowest_upper_src()?));
    let iss = Some(Region::new(BitSetId::Iss, 0));
    let dst_ops = [Some(Operand { bank: TEMP, index: dst as u32 }), None];
    let dv = super::legalise::choose_dst_variant(&dst_ops).map_err(BuildError::Fit)?;
    let mut d = Region::new(BitSetId::Dst, dv);
    super::legalise::fill_dsts(&mut d, &dst_ops).map_err(BuildError::Fit)?;
    let hv = super::pack::header_variant_of(ALUTYPE_MAIN).ok_or(BuildError::Unsupported("no main header variant"))?;
    let mut hdr = Region::new(BitSetId::IgrpHdr, hv);
    let oporg = super::pack::oporg_for(&[PH_0]).ok_or(BuildError::Phases(super::pack::NotPackable::NotAKnownSet))?;
    hdr.set("oporg", oporg).map_err(|_| BuildError::Unsupported("oporg does not fit the header"))?;
    hdr.set("w0p", 1).map_err(|_| BuildError::Unsupported("no w0p in the header"))?;
    hdr.set("rpt", rpt).map_err(|_| BuildError::Unsupported("the repeat count does not fit the header"))?;
    let parts = Parts { alutype: ALUTYPE_MAIN, instrs, lower: Some(lower), upper, iss, dst: Some(d), align_pad: 0 };
    close(&parts, hdr).map_err(BuildError::Group)
}

/// Does group `g` read a pixel output register (special `PIXOUT0..+4`)?
fn reads_pixout(g: &super::sel::SelGroup) -> bool {
    use super::sel::{Bank, SelSrc};
    g.srcs
        .iter()
        .flatten()
        .any(|s| matches!(s, SelSrc::Fixed { bank: Bank::Special, reg, .. } if (PIXOUT0..PIXOUT0 + 4).contains(reg)))
}

/// The colour already in the pixel, read into temporary `dst`: a move from
/// the pixel output register with the output-lock check (`olchk`), as pco's
/// blend variants read it (`ref_needs_olchk`).
pub fn build_pixout_read(dst: u16) -> Result<Group, BuildError> {
    build_pixout_read_from(0, dst)
}

/// [`build_pixout_read`] of pixel output register `index` (an RGBA16F
/// target spans two).
pub fn build_pixout_read_from(index: u16, dst: u16) -> Result<Group, BuildError> {
    use super::sel::{Bank, OpType, SelDst, SelGroup, SelOp, SelSrc};
    let mut g = build_group(&SelGroup {
        op: SelOp::Copy,
        ty: OpType::F32,
        dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: dst }),
        srcs: [Some(SelSrc::Fixed { bank: Bank::Special, reg: PIXOUT0 + index, mods: Mods::default() }), None, None],
    })?;
    g.hdr.set("olchk", 1).map_err(|_| BuildError::Unsupported("no olchk in the header"))?;
    Ok(g)
}

/// The fragment shader's last group: the packed colour moved to the pixel
/// output, with `olchk` (the output-lock check pco sets on a pixel output
/// write, `pco_legalize.c` `ref_needs_olchk`) and `end`.
pub fn build_pixout_write(src: u16) -> Result<Group, BuildError> {
    build_pixout_write_to(0, src, true)
}

/// [`build_pixout_write`] to pixel output register `index`, ending the
/// program or not: an RGBA16F target's first dword goes to pixout0 without
/// `end`, its second to pixout1 with it (pco's f16x4 variants).
pub fn build_pixout_write_to(index: u16, src: u16, end: bool) -> Result<Group, BuildError> {
    use super::sel::{Bank, OpType, SelDst, SelGroup, SelOp, SelSrc};
    let mut g = build_group(&SelGroup {
        op: SelOp::Copy,
        ty: OpType::F32,
        dst: Some(SelDst::Fixed { bank: Bank::Special, reg: PIXOUT0 + index }),
        srcs: [Some(SelSrc::Fixed { bank: Bank::Temp, reg: src, mods: Mods::default() }), None, None],
    })?;
    g.hdr.set("olchk", 1).map_err(|_| BuildError::Unsupported("no olchk in the header"))?;
    if end {
        g.hdr.set("end", 1).map_err(|_| BuildError::Unsupported("no end bit in the header"))?;
    }
    Ok(g)
}

/// A set of temporaries. A number past the file (the DOUTU field's 252) is
/// in every set: nothing is ever written there on the set's word.
#[derive(Clone, Copy, Default)]
pub(super) struct TempSet([u64; 4]);

impl TempSet {
    pub(super) fn insert(&mut self, r: u16) {
        if let Some(w) = self.0.get_mut(usize::from(r / 64)) {
            *w |= 1 << (r % 64);
        }
    }
    fn has(&self, r: u16) -> bool {
        self.0.get(usize::from(r / 64)).is_none_or(|w| w & (1 << (r % 64)) != 0)
    }
}

/// One colour as the tail packs it, for [`place_colours`].
#[derive(Clone, Copy)]
pub(super) struct TailColour {
    pub(super) colour: [(super::sel::Bank, u16); 4],
    /// The components packed, from the first: 4, 1 for a one-channel target
    /// that is not blended, 0 for an output that is not packed at all.
    pub(super) lanes: usize,
    /// The tail writes the colour's registers (a blend's result).
    pub(super) blended: bool,
}

/// Where a colour is packed from: `first` and the registers after it, and
/// how many of its components have to be moved there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ColourPlace {
    pub(super) first: u16,
    pub(super) moves: usize,
}

/// The registers each colour of `outs` is packed from, where at least one of
/// its components already is: the run that leaves the fewest moves. `None`
/// for a colour with no such run, which is moved whole above `free`.
///
/// A component is moved into a register of the run only when the tail reads
/// nothing there: not a component of any colour, not a register of `kept`
/// (the kill flag, a written depth, alpha-to-one's flag, an integer output's
/// dwords), and below `free + room`. By the tail every other temporary the
/// allocator placed is dead. All moves come before the blends and the packs,
/// so a run that is written -- by a move, or by its blend -- is no other
/// colour's. Two colours that only read a run share it.
pub(super) fn place_colours(
    outs: &[TailColour],
    kept: &TempSet,
    free: u16,
    room: u16,
) -> [Option<ColourPlace>; MAX_RGBA8_OUTPUTS] {
    use super::sel::Bank;
    let mut live = *kept;
    for (bank, r) in outs.iter().flat_map(|o| &o.colour[..o.lanes]) {
        if *bank == Bank::Temp {
            live.insert(*r);
        }
    }
    let (mut runs, mut written) = (TempSet::default(), TempSet::default());
    let mut places = [None; MAX_RGBA8_OUTPUTS];
    for (o, place) in outs.iter().zip(places.iter_mut()) {
        let lanes = &o.colour[..o.lanes];
        let at = |first: u16, k: usize| lanes[k] == (Bank::Temp, first + k as u16);
        let fits = |first: u16| {
            (0..lanes.len()).all(|k| {
                let r = first + k as u16;
                !written.has(r)
                    && (at(first, k) || (r < free.saturating_add(room) && !live.has(r) && !runs.has(r)))
                    && (!o.blended || (!kept.has(r) && !runs.has(r)))
            })
        };
        let mut best: Option<ColourPlace> = None;
        for (k, (bank, r)) in lanes.iter().enumerate() {
            let Some(first) = r.checked_sub(k as u16).filter(|f| *bank == Bank::Temp && fits(*f)) else { continue };
            let moves = (0..lanes.len()).filter(|&k| !at(first, k)).count();
            if best.is_none_or(|b| moves < b.moves) {
                best = Some(ColourPlace { first, moves });
            }
        }
        if let Some(b) = best {
            for k in 0..lanes.len() {
                let r = b.first + k as u16;
                runs.insert(r);
                if o.blended || !at(b.first, k) {
                    written.insert(r);
                }
            }
        }
        *place = best;
    }
    places
}

/// The room past the allocator's temporaries that one colour's moves take:
/// [`build_fragment_shader_blended`]'s run may end in it.
pub(super) const COLOUR_ROOM: u16 = 4;

/// The most temporaries [`build_fragment_shader_blended`] takes past the
/// allocator's: the moved colour, an RGBA16F's two packed dwords and the
/// blend's scratch.
pub(super) const ONE_COLOUR_TAIL: u16 = COLOUR_ROOM + 2 + super::blend::Regs::SCRATCH;

/// The same for several colours ([`build_fragment_shader_outputs`],
/// [`build_fragment_shader_targets`]).
pub(super) const COLOURS_TAIL: u16 =
    MAX_RGBA8_OUTPUTS as u16 * (COLOUR_ROOM + 2) + super::blend::Regs::SCRATCH + TileStores::TEMPS;

/// A whole fragment shader writing one RGBA8 colour: the arithmetic, a move
/// of each colour component that is not yet where the pack reads it
/// ([`place_colours`]; the allocator aims for four consecutive registers,
/// `alloc::allocate`), the pack into a temporary above everything the
/// allocator placed, and the pixel output write. A colour with no component
/// in place is moved into four consecutive temporaries from `free` up.
/// Returns the bytes written and the temporaries the program declares.
pub fn build_fragment_shader(
    iterated: &[super::fragment::Iterated],
    arithmetic: &[super::sel::SelGroup],
    colour: [(super::sel::Bank, u16); 4],
    discard: Option<u16>,
    free: u16,
    buf: &mut [u8],
) -> Result<(usize, u16), BuildError> {
    build_fragment_shader_blended(iterated, arithmetic, colour, discard, free, None, None, buf)
}

/// [`build_fragment_shader`] for a blend variant: the blend lowered between
/// the colour and its pack (`blend::step`), reading the constants from the
/// shared register given when a factor needs them.
pub fn build_fragment_shader_blended(
    iterated: &[super::fragment::Iterated],
    arithmetic: &[super::sel::SelGroup],
    colour: [(super::sel::Bank, u16); 4],
    discard: Option<u16>,
    free: u16,
    blend: Option<(super::blend::Blend, Option<u16>, Option<u16>)>,
    /* The clamped depth a `gl_FragDepth` leaves in a temporary, fed back
     * before the pixel write (`depthf`); None is the plain tail. */
    depth: Option<u16>,
    buf: &mut [u8],
) -> Result<(usize, u16), BuildError> {
    use super::sel::{Bank, OpType, SelDst, SelGroup, SelOp, SelSrc};
    /* What the tail reads after the colour is moved and blended. */
    let mut kept = TempSet::default();
    for r in [discard, depth, blend.and_then(|(_, _, a2one)| a2one)].into_iter().flatten() {
        kept.insert(r);
    }
    let out = TailColour { colour, lanes: 4, blended: blend.is_some() };
    let place = place_colours(&[out], &kept, free, COLOUR_ROOM)[0];
    /* The render target's class: an RGBA16F target packs two dwords (the
     * second one temporary past the first), R16F one, R32F none. An sRGB
     * target packs as RGBA16F (its linear halves, clamped by the blend
     * tail; the PBE encodes them). */
    use crate::shaderc::{SHC_RT_F16, SHC_RT_F16X4, SHC_RT_F32, SHC_RT_RGBA8, SHC_RT_SRGB};
    let class = match blend.map_or(SHC_RT_RGBA8, |(b, _, _)| b.class) {
        SHC_RT_SRGB => SHC_RT_F16X4,
        c => c,
    };
    let wide = u16::from(class == SHC_RT_F16X4);
    /* Every component in place (a varying passed straight through): the
     * pack reads them where they are, as pco's does. With a move left the
     * tail declares the room of four moves whatever run it found: the chain
     * builds a shader at the top of the file again with a lower `free`
     * (chain.rs, the relocated tail), where the run may be another one, and
     * gives it the temporaries this build declared. */
    let (first, packed, temps) = match place {
        Some(ColourPlace { first, moves: 0 }) => (first, free, free.checked_add(1 + wide)),
        _ => (place.map_or(free, |p| p.first), free + COLOUR_ROOM, free.checked_add(COLOUR_ROOM + 1 + wide)),
    };
    let temps = temps.ok_or(BuildError::Unsupported("no temporaries left for the colour"))?;
    /* The blend works in temporaries above everything else. */
    let regs =
        blend.map(|(_, consts, a2one)| super::blend::Regs { colour: first, scratch: temps, consts, a2one, out: 0 });
    let temps = match regs {
        Some(_) => temps
            .checked_add(super::blend::Regs::SCRATCH)
            .ok_or(BuildError::Unsupported("no temporaries left for the blend"))?,
        None => temps,
    };
    let mut bstep = 0usize;
    let mut pro = Prologue::new(iterated, arithmetic);
    let mut k = 0usize;
    let mut tail = 0u8;
    let n = encode_closed(
        || {
            if let Some(g) = pro.group()? {
                return Ok(Some(g));
            }
            while k < 4 {
                let ((bank, reg), dst) = (colour[k], first + k as u16);
                k += 1;
                if (bank, reg) == (Bank::Temp, dst) {
                    continue;
                }
                return build_group(&SelGroup {
                    op: SelOp::Copy,
                    ty: OpType::F32,
                    dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: dst }),
                    srcs: [Some(SelSrc::Fixed { bank, reg, mods: Mods::default() }), None, None],
                })
                .map(Some);
            }
            if let (Some((b, _, _)), Some(r)) = (blend, regs) {
                if let Some(g) = super::blend::step(&b, &r, bstep)? {
                    bstep += 1;
                    return Ok(Some(g));
                }
            }
            tail += 1;
            /* The pack in the target's format; in a shader that discards,
             * the kill flag tested into p0, the pass feedback under p0 and
             * the wait for it, as pco orders them; then the pixel write(s),
             * the last one ending the program. */
            const TEMP: u32 = 1;
            let packs: u8 = match class {
                SHC_RT_F16X4 => 2,
                SHC_RT_F32 => 0,
                _ => 1,
            };
            let kills: u8 = if discard.is_some() { 3 + u8::from(depth.is_some()) } else { 0 };
            let t = tail;
            if t <= packs {
                return match (class, t) {
                    (SHC_RT_F16X4, 1) => build_pck("f16f16", 0, 2, first, packed),
                    (SHC_RT_F16X4, _) => build_pck("f16f16", 0, 2, first + 2, packed + 1),
                    (SHC_RT_F16, _) => build_pck("f16f16", 0, 1, first, packed),
                    _ => build_pck_u8888(first, packed),
                }
                .map(Some);
            }
            if t <= packs + kills {
                let flag = discard.ok_or(BuildError::Unsupported("a kill test with no flag"))?;
                /* With a depth too: tstz, alphaf, depthf (both under p0),
                 * then the one wdf. */
                return match t - packs {
                    1 => super::shapes::build_opt(
                        &super::shapes::KILL_TEST,
                        &[Some(Operand { bank: TEMP, index: flag as u32 }), None, None],
                        None,
                    ),
                    2 => super::shapes::build_opt(&super::shapes::ALPHA_FEEDBACK, &[None; 3], None),
                    3 if depth.is_some() => super::shapes::build_opt(
                        &super::shapes::DEPTH_FEEDBACK,
                        &[Some(Operand { bank: TEMP, index: depth.unwrap_or(0) as u32 }), None, None],
                        None,
                    ),
                    _ => super::fragment::wait_data(),
                }
                .map(Some);
            }
            /* A written gl_FragDepth: a fresh p0 test (`tstz` of zero, as
             * pco tests its discard flag right before the feedback), the
             * clamped depth (a temporary the arithmetic left it in) handed
             * to the ISP by `depthf` under that p0, then the wait for it,
             * before the pixel write -- as pco orders the feedback ahead of
             * the first colour store, and the kill path above ends its
             * feedback with the same `wdf`. */
            let depth_steps: u8 = if depth.is_some() && discard.is_none() { 3 } else { 0 };
            let t = t - packs - kills;
            if t <= depth_steps {
                let src = depth.ok_or(BuildError::Unsupported("a depth feedback with no depth"))?;
                return match t {
                    1 => super::shapes::build_opt(&super::shapes::DEPTH_P0_TEST, &[None; 3], None),
                    2 => super::shapes::build_opt(
                        &super::shapes::DEPTH_FEEDBACK,
                        &[Some(Operand { bank: TEMP, index: src as u32 }), None, None],
                        None,
                    ),
                    _ => super::fragment::wait_data(),
                }
                .map(Some);
            }
            match (class, t - depth_steps) {
                (SHC_RT_F16X4, 1) => build_pixout_write_to(0, packed, false).map(Some),
                (SHC_RT_F16X4, 2) => build_pixout_write_to(1, packed + 1, true).map(Some),
                (SHC_RT_F32, 1) => build_pixout_write_to(0, first, true).map(Some),
                (_, 1) => build_pixout_write(packed).map(Some),
                _ => Ok(None),
            }
        },
        buf,
    )?;
    Ok((n, temps))
}

/// A fragment shader's groups before its colour: the iterated varyings
/// first, then the flat ones' moves, as pco orders them, then the
/// arithmetic.
struct Prologue<'s> {
    iterated: &'s [super::fragment::Iterated],
    n_smooth: usize,
    it: usize,
    /// The next flat varying (among the flat ones) and its component.
    flat: (usize, u8),
    arith: Arithmetic<'s>,
    /// Bytes placed so far, for the loops' back edges.
    at: usize,
}

impl<'s> Prologue<'s> {
    fn new(iterated: &'s [super::fragment::Iterated], arithmetic: &'s [super::sel::SelGroup]) -> Self {
        use super::fragment::IterMode;
        let n_smooth = iterated.iter().filter(|v| v.mode != IterMode::Flat).count();
        Prologue { iterated, n_smooth, it: 0, flat: (0, 0), arith: Arithmetic::new(arithmetic), at: 0 }
    }

    /// The flat varying the next move is for, past any with no components.
    fn next_flat(&mut self) -> Option<super::fragment::Iterated> {
        use super::fragment::IterMode;
        loop {
            let v = self.iterated.iter().filter(|v| v.mode == IterMode::Flat).nth(self.flat.0).copied()?;
            if self.flat.1 < v.count {
                return Some(v);
            }
            self.flat = (self.flat.0 + 1, 0);
        }
    }

    /// The next group; `None` once the arithmetic is done.
    fn group(&mut self) -> Result<Option<Group>, BuildError> {
        use super::fragment::{iterate_group, IterMode, GROUPS_PER_VARYING};
        let g = if self.it < self.n_smooth * GROUPS_PER_VARYING {
            self.it += 1;
            let v = self
                .iterated
                .iter()
                .filter(|v| v.mode != IterMode::Flat)
                .nth((self.it - 1) / GROUPS_PER_VARYING)
                .copied()
                .ok_or(BuildError::Unsupported("a varying miscounted"))?;
            iterate_group(v, (self.it - 1) % GROUPS_PER_VARYING)?
        } else if let Some(v) = self.next_flat() {
            let c = self.flat.1;
            self.flat = if c + 1 < v.count { (self.flat.0, c + 1) } else { (self.flat.0 + 1, 0) };
            super::fragment::flat_group(v, c)?
        } else {
            match self.arith.group(self.at)? {
                Some(g) => g,
                None => return Ok(None),
            }
        };
        self.at += g.total;
        Ok(Some(g))
    }
}

/// The most colour outputs [`build_fragment_shader_outputs`] writes: one
/// RGBA8 output per pixel output register, and a pixel has four.
pub const MAX_RGBA8_OUTPUTS: usize = 4;

/// A fragment shader writing several RGBA8 colours, none blended: output
/// (`index`, colour) is packed and written to pixel output register
/// `index`, which is where the end-of-tile program emits attachment
/// `index` from when every attachment is 8 bits per channel
/// (src/pvr/backend.rs: one register per 8-bit attachment, in order).
/// Each colour is packed from the run [`place_colours`] finds it, its other
/// components moved there, or moved whole into four consecutive temporaries
/// above everything the allocator placed; the kill test and the
/// feedback of a shader that discards come after the packs, and the last
/// write ends the program. Returns the bytes written and the temporaries.
pub fn build_fragment_shader_outputs(
    iterated: &[super::fragment::Iterated],
    arithmetic: &[super::sel::SelGroup],
    outputs: &[(u16, [(super::sel::Bank, u16); 4])],
    discard: Option<u16>,
    /* The clamped depth of a `gl_FragDepth`, fed back after the kill test
     * (under it when the shader discards) and before the pixel writes. */
    depth: Option<u16>,
    free: u16,
    buf: &mut [u8],
) -> Result<(usize, u16), BuildError> {
    use super::sel::{Bank, OpType, SelDst, SelGroup, SelOp, SelSrc};
    if outputs.is_empty() || outputs.len() > MAX_RGBA8_OUTPUTS {
        return Err(BuildError::Unsupported("a colour output count outside 1..=4"));
    }
    if outputs.iter().any(|(i, _)| usize::from(*i) >= MAX_RGBA8_OUTPUTS) {
        return Err(BuildError::Unsupported("a colour output past the pixel's four output registers"));
    }
    let n = outputs.len() as u16;
    let mut kept = TempSet::default();
    for r in [discard, depth].into_iter().flatten() {
        kept.insert(r);
    }
    let mut outs = [TailColour { colour: [(Bank::Temp, 0); 4], lanes: 0, blended: false }; MAX_RGBA8_OUTPUTS];
    for (o, (_, colour)) in outs.iter_mut().zip(outputs) {
        *o = TailColour { colour: *colour, lanes: 4, blended: false };
    }
    let places = place_colours(&outs[..outputs.len()], &kept, free, 0);
    /* per output, where it is packed from and into */
    let mut at = [(0u16, 0u16); MAX_RGBA8_OUTPUTS];
    let mut temps = free;
    for (at, place) in at.iter_mut().zip(&places[..outputs.len()]) {
        let own = if place.is_some() { 0 } else { 4 };
        *at = (place.map_or(temps, |p| p.first), temps + own);
        temps = temps.checked_add(own + 1).ok_or(BuildError::Unsupported("no temporaries left for the colours"))?;
    }
    let mut pro = Prologue::new(iterated, arithmetic);
    /* moves: output j component c at step 4j + c; then packs, kills, writes */
    let mut step = 0u16;
    let kills: u16 = if discard.is_some() { 3 } else { 0 };
    /* without a discard: tstz of zero into p0, depthf under it, wdf */
    let dsteps: u16 = if depth.is_some() && discard.is_none() { 3 } else { 0 };
    let kills = kills + u16::from(discard.is_some() && depth.is_some());
    let len = encode_closed(
        || {
            if let Some(g) = pro.group()? {
                return Ok(Some(g));
            }
            let mut s = step;
            /* past the components that are in place */
            while s < 4 * n
                && outputs[usize::from(s / 4)].1[usize::from(s % 4)] == (Bank::Temp, at[usize::from(s / 4)].0 + s % 4)
            {
                s += 1;
            }
            step = s + 1;
            if s < 4 * n {
                let (j, c) = (s / 4, s % 4);
                let (bank, reg) = outputs[j as usize].1[c as usize];
                return build_group(&SelGroup {
                    op: SelOp::Copy,
                    ty: OpType::F32,
                    dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: at[usize::from(j)].0 + c }),
                    srcs: [Some(SelSrc::Fixed { bank, reg, mods: Mods::default() }), None, None],
                })
                .map(Some);
            }
            let s = s - 4 * n;
            if s < n {
                let (first, packed) = at[usize::from(s)];
                return build_pck_u8888(first, packed).map(Some);
            }
            let s = s - n;
            if s < kills {
                const TEMP: u32 = 1;
                let flag = discard.ok_or(BuildError::Unsupported("a kill test with no flag"))?;
                /* with a depth: tstz, alphaf, depthf (under p0), wdf */
                let s = if depth.is_some() && s >= 2 {
                    if s == 2 {
                        3
                    } else {
                        2
                    }
                } else {
                    s
                };
                return match s {
                    0 => super::shapes::build_opt(
                        &super::shapes::KILL_TEST,
                        &[Some(Operand { bank: TEMP, index: flag as u32 }), None, None],
                        None,
                    ),
                    1 => super::shapes::build_opt(&super::shapes::ALPHA_FEEDBACK, &[None; 3], None),
                    3 => super::shapes::build_opt(
                        &super::shapes::DEPTH_FEEDBACK,
                        &[Some(Operand { bank: TEMP, index: depth.unwrap_or(0) as u32 }), None, None],
                        None,
                    ),
                    _ => super::fragment::wait_data(),
                }
                .map(Some);
            }
            let s = s - kills;
            if s < dsteps {
                let src = depth.ok_or(BuildError::Unsupported("a depth feedback with no depth"))?;
                return match s {
                    0 => super::shapes::build_opt(&super::shapes::DEPTH_P0_TEST, &[None; 3], None),
                    1 => super::shapes::build_opt(
                        &super::shapes::DEPTH_FEEDBACK,
                        &[Some(Operand { bank: 1, index: src as u32 }), None, None],
                        None,
                    ),
                    _ => super::fragment::wait_data(),
                }
                .map(Some);
            }
            let s = s - dsteps;
            if s < n {
                return build_pixout_write_to(outputs[s as usize].0, at[usize::from(s)].1, s + 1 == n).map(Some);
            }
            Ok(None)
        },
        buf,
    )?;
    Ok((len, temps))
}

/// A fragment shader writing one integer render target's packed dwords
/// (`chain::pack_int_output`; Mesa pco_nir_pvfio.c pack_to_format): dword
/// `k` is written to pixel output register `k` as it is, with no pack
/// instruction -- the bits are already the target's, and the PBE's integer
/// pack mode reads them from there (src/pvr/backend.rs `pbe_emit_words`).
/// A dword not already in a temporary is moved into one above everything
/// the allocator placed first; the kill test and the feedback of a shader
/// that discards come before the writes, and the last write ends the
/// program. Returns the bytes written and the temporaries.
pub fn build_fragment_shader_packed(
    iterated: &[super::fragment::Iterated],
    arithmetic: &[super::sel::SelGroup],
    dwords: &[(super::sel::Bank, u16)],
    discard: Option<u16>,
    free: u16,
    buf: &mut [u8],
) -> Result<(usize, u16), BuildError> {
    use super::sel::{Bank, OpType, SelDst, SelGroup, SelOp, SelSrc};
    if dwords.is_empty() || dwords.len() > MAX_RGBA8_OUTPUTS {
        return Err(BuildError::Unsupported("an integer output of other than 1..=4 dwords"));
    }
    let n = dwords.len() as u16;
    let temps = free.checked_add(n).ok_or(BuildError::Unsupported("no temporaries left for the colour"))?;
    /* where dword k is written from: its own temporary, or free + k */
    let src = |k: u16| match dwords[k as usize] {
        (Bank::Temp, r) => r,
        _ => free + k,
    };
    let mut pro = Prologue::new(iterated, arithmetic);
    let kills: u16 = if discard.is_some() { 3 } else { 0 };
    let mut step = 0u16;
    let len = encode_closed(
        || {
            if let Some(g) = pro.group()? {
                return Ok(Some(g));
            }
            loop {
                let s = step;
                step += 1;
                if s < n {
                    let (bank, reg) = dwords[s as usize];
                    if bank == Bank::Temp {
                        continue;
                    }
                    return build_group(&SelGroup {
                        op: SelOp::Copy,
                        ty: OpType::U32,
                        dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: free + s }),
                        srcs: [Some(SelSrc::Fixed { bank, reg, mods: Mods::default() }), None, None],
                    })
                    .map(Some);
                }
                let s = s - n;
                if s < kills {
                    const TEMP: u32 = 1;
                    let flag = discard.ok_or(BuildError::Unsupported("a kill test with no flag"))?;
                    return match s {
                        0 => super::shapes::build_opt(
                            &super::shapes::KILL_TEST,
                            &[Some(Operand { bank: TEMP, index: flag as u32 }), None, None],
                            None,
                        ),
                        1 => super::shapes::build_opt(&super::shapes::ALPHA_FEEDBACK, &[None; 3], None),
                        _ => super::fragment::wait_data(),
                    }
                    .map(Some);
                }
                let s = s - kills;
                if s < n {
                    return build_pixout_write_to(s, src(s), s + 1 == n).map(Some);
                }
                return Ok(None);
            }
        },
        buf,
    )?;
    Ok((len, temps))
}

/// One colour attachment's output in [`build_fragment_shader_targets`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetOut {
    /// A float colour packed for the target class `class` (`SHC_RT_RGBA8`,
    /// `_F16X4`, `_F16` or `_F32`) the way [`build_fragment_shader_blended`]
    /// packs it with no blend: RGBA8 saturated unorm bytes in one dword,
    /// RGBA16F four halves in two, R16F one half, R32F the red float as it is.
    Colour { class: u32, colour: [(super::sel::Bank, u16); 4] },
    /// An integer target's `n` packed dwords (`chain::pack_int_output`),
    /// written as they are.
    Packed { dwords: [(super::sel::Bank, u16); 4], n: u8 },
    /// A float colour blended (and masked) for its own target before the
    /// pack, as [`build_fragment_shader_blended`] blends one target: the
    /// blend tail of `blend` (`blend::step`; its class is the target's)
    /// reading the pixel from the target's own output registers, the
    /// constants from shared register `consts` when a factor reads them, and
    /// alpha-to-one's flag `a2one` applied last (output 0 only). The target
    /// must be in the output registers (a [`TargetPlace::Register`]).
    Blended {
        blend: super::blend::Blend,
        colour: [(super::sel::Bank, u16); 4],
        consts: Option<u16>,
        a2one: Option<u16>,
    },
}

/// Where [`build_fragment_shader_targets`] puts one attachment's dwords: the
/// placement `src/core/gpu/pvr/mrt_layout.rs` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetPlace {
    /// Pixel output registers `first..`.
    Register(u16),
    /// A tile buffer, from its dword 0, at the address the driver puts in
    /// shared registers `sh`, `sh + 1` (the record's `tile_buffer_sh` plus
    /// two per buffer before it).
    TileBuffer { sh: u16 },
}

/// A fragment shader writing several colour attachments of different
/// classes: output (`place`, out) is packed for its own target
/// and written where the end-of-tile program emits that attachment from
/// (`src/core/gpu/pvr/mrt_layout.rs`): pixel output registers `first..`, or a tile
/// buffer the end-of-tile program loads back (`TileStores`). Each output
/// works in its own six temporaries above `free`: the colour moved into
/// the first four (only red for R16F and R32F) and packed into the fifth and
/// sixth; an integer target's dwords not already in a temporary moved into
/// the first ones. A colour [`place_colours`] finds a run for is packed from
/// there, its other components moved into it, and takes the last two only. The packs come after every move, then the kill test and
/// the feedback of a shader that discards (and a written depth's `depthf`,
/// as [`build_fragment_shader_outputs`] orders it), then the register writes
/// in order, the last one ending the program -- or, when a target is
/// spilled, the tile-buffer stores after them and a `nop` ending it, as pco
/// orders them. Returns the bytes written and the temporaries.
///
/// A [`TargetOut::Blended`] output (a multi key's slot,
/// docs/notes/pvr-blend-multi.md section 4) moves all four components and
/// runs its blend tail (`blend::step`, reading its pixel from its own
/// registers) after every move and before the packs, slot after slot in
/// output order, each in the same eighteen scratch temporaries above the
/// outputs' (the tail is serial); the constants and alpha-to-one are the
/// output's own. An empty list is a program that writes no colour (every
/// target's channels disabled): the kill test and feedback, if any, and an
/// ending `nop`.
pub fn build_fragment_shader_targets(
    iterated: &[super::fragment::Iterated],
    arithmetic: &[super::sel::SelGroup],
    outs: &[(TargetPlace, TargetOut)],
    discard: Option<u16>,
    /* The clamped depth of a `gl_FragDepth`, fed back after the kill test
     * (under it when the shader discards) and before the pixel writes. */
    depth: Option<u16>,
    free: u16,
    buf: &mut [u8],
) -> Result<(usize, u16), BuildError> {
    use super::sel::{Bank, OpType, SelDst, SelGroup, SelOp, SelSrc};
    use crate::shaderc::{SHC_RT_F16, SHC_RT_F16X4, SHC_RT_F32, SHC_RT_RGBA8};
    /* `Blend(j)`: output j's blend tail, every group `blend::step` builds */
    #[derive(Clone, Copy)]
    enum Step {
        Move { ty: OpType, src: (Bank, u16), dst: u16 },
        Pck { format: &'static str, scale: u32, rpt: u32, first: u16, dst: u16 },
        Kill(u8),
        Depth(u8),
        Write { index: u16, src: u16 },
        Tile(usize),
        End,
        Blend(usize),
    }
    if outs.len() > MAX_RGBA8_OUTPUTS {
        return Err(BuildError::Unsupported("a target list of more than 4 outputs"));
    }
    let mut kept = TempSet::default();
    for r in [discard, depth].into_iter().flatten() {
        kept.insert(r);
    }
    let mut colours = [TailColour { colour: [(Bank::Temp, 0); 4], lanes: 0, blended: false }; MAX_RGBA8_OUTPUTS];
    for (c, (_, out)) in colours.iter_mut().zip(outs) {
        match *out {
            TargetOut::Colour { class, colour } => {
                let lanes = if matches!(class, SHC_RT_F16 | SHC_RT_F32) { 1 } else { 4 };
                *c = TailColour { colour, lanes, blended: false };
            }
            /* a blend reads the source's alpha whatever the target has */
            TargetOut::Blended { colour, a2one, .. } => {
                *c = TailColour { colour, lanes: 4, blended: true };
                if let Some(r) = a2one {
                    kept.insert(r);
                }
            }
            /* written from where it is, after the blends */
            TargetOut::Packed { dwords, n } => {
                for (_, r) in dwords.iter().take(usize::from(n)).filter(|(b, _)| *b == Bank::Temp) {
                    kept.insert(*r);
                }
            }
        }
    }
    let places = place_colours(&colours[..outs.len()], &kept, free, 0);
    /* per output, where it is packed from and into */
    let mut regs = [(0u16, 0u16); MAX_RGBA8_OUTPUTS];
    let mut temps = free;
    for (at, place) in regs.iter_mut().zip(&places[..outs.len()]) {
        let own = if place.is_some() { 0 } else { 4 };
        *at = (place.map_or(temps, |p| p.first), temps + own);
        temps = temps.checked_add(own + 2).ok_or(BuildError::Unsupported("no temporaries left for the colours"))?;
    }
    /* the blend tails' scratch, shared: above the outputs' temporaries */
    let blended = outs.iter().any(|(_, o)| matches!(o, TargetOut::Blended { .. }));
    let scratch = temps;
    let temps = if blended {
        temps
            .checked_add(super::blend::Regs::SCRATCH)
            .ok_or(BuildError::Unsupported("no temporaries left for the blend"))?
    } else {
        temps
    };
    let mut tiles = TileStores { dwords: [(0, 0, 0); 16], n: 0, scratch: temps };
    /* at most 4 x (4 moves, 1 blend tail, 2 packs, 4 writes), the 4 kill
     * and depth steps, the tile-buffer stores of up to twelve dwords and the
     * end */
    let mut steps = [Step::Kill(0); 48 + TileStores::MASK_GROUPS + 12 * TileStores::DWORD_GROUPS + 1];
    let mut n = 0usize;
    let mut push = |s: Step| {
        steps[n] = s;
        n += 1;
    };
    let mut writes = [(0u16, 0u16); MAX_RGBA8_OUTPUTS];
    let mut nw = 0usize;
    for (j, &(place, out)) in outs.iter().enumerate() {
        let (b, packed) = regs[j];
        /* where each written dword is packed (an integer one: moved) */
        let (srcs, ns): ([u16; 4], usize) = match out {
            TargetOut::Colour { class, colour }
            | TargetOut::Blended { blend: super::blend::Blend { class, .. }, colour, .. } => {
                if !matches!(class, SHC_RT_RGBA8 | SHC_RT_F16X4 | SHC_RT_F16 | SHC_RT_F32) {
                    return Err(BuildError::Unsupported("a target class other than RGBA8, F16X4, F16 or F32"));
                }
                if colours[j].blended && !matches!(place, TargetPlace::Register(_)) {
                    return Err(BuildError::Unsupported("a blended or masked target spilled to a tile buffer"));
                }
                for (k, &src) in colour[..colours[j].lanes].iter().enumerate() {
                    let dst = b + k as u16;
                    if src != (Bank::Temp, dst) {
                        push(Step::Move { ty: OpType::F32, src, dst });
                    }
                }
                match class {
                    SHC_RT_F16X4 => ([packed, packed + 1, 0, 0], 2),
                    SHC_RT_F32 => ([b, 0, 0, 0], 1),
                    _ => ([packed, 0, 0, 0], 1),
                }
            }
            TargetOut::Packed { dwords, n } => {
                if !(1..=4).contains(&n) {
                    return Err(BuildError::Unsupported("an integer output of other than 1..=4 dwords"));
                }
                for (k, &(bank, r)) in dwords[..usize::from(n)].iter().enumerate() {
                    if bank != Bank::Temp {
                        push(Step::Move { ty: OpType::U32, src: (bank, r), dst: b + k as u16 });
                    }
                }
                ([b, b + 1, b + 2, b + 3], usize::from(n))
            }
        };
        for (k, &s) in srcs[..ns].iter().enumerate() {
            let src = match out {
                TargetOut::Packed { dwords, .. } if dwords[k].0 == Bank::Temp => dwords[k].1,
                _ => s,
            };
            match place {
                TargetPlace::Register(first) => {
                    let index = first + k as u16;
                    if nw == writes.len() || usize::from(index) >= MAX_RGBA8_OUTPUTS {
                        return Err(BuildError::Unsupported("a colour output past the pixel's four output registers"));
                    }
                    writes[nw] = (index, src);
                    nw += 1;
                }
                TargetPlace::TileBuffer { sh } => {
                    if tiles.n == tiles.dwords.len() {
                        return Err(BuildError::Unsupported("more tile-buffer dwords than three targets hold"));
                    }
                    tiles.dwords[tiles.n] = (sh, k as u16, src);
                    tiles.n += 1;
                }
            }
        }
    }
    let temps = match tiles.n {
        0 => temps,
        _ => temps
            .checked_add(TileStores::TEMPS)
            .ok_or(BuildError::Unsupported("no temporaries left for the tile-buffer stores"))?,
    };
    for (j, &(_, out)) in outs.iter().enumerate() {
        if matches!(out, TargetOut::Blended { .. }) {
            push(Step::Blend(j));
        }
    }
    for (j, &(_, out)) in outs.iter().enumerate() {
        let (b, packed) = regs[j];
        let class = match out {
            TargetOut::Colour { class, .. } => class,
            TargetOut::Blended { blend, .. } => blend.class,
            TargetOut::Packed { .. } => continue,
        };
        match class {
            SHC_RT_RGBA8 => push(Step::Pck { format: "u8888", scale: 1, rpt: 4, first: b, dst: packed }),
            SHC_RT_F16X4 => {
                push(Step::Pck { format: "f16f16", scale: 0, rpt: 2, first: b, dst: packed });
                push(Step::Pck { format: "f16f16", scale: 0, rpt: 2, first: b + 2, dst: packed + 1 });
            }
            SHC_RT_F16 => push(Step::Pck { format: "f16f16", scale: 0, rpt: 1, first: b, dst: packed }),
            _ => {}
        }
    }
    if discard.is_some() {
        /* with a depth: tstz, alphaf, depthf (under p0), wdf */
        let kills: &[u8] = if depth.is_some() { &[0, 1, 3, 2] } else { &[0, 1, 2] };
        for &k in kills {
            push(Step::Kill(k));
        }
    } else if depth.is_some() {
        /* tstz of zero into p0, depthf under it, wdf */
        push(Step::Depth(0));
        push(Step::Depth(1));
        push(Step::Depth(2));
    }
    for &(index, src) in &writes[..nw] {
        push(Step::Write { index, src });
    }
    for k in 0..tiles.groups() {
        push(Step::Tile(k));
    }
    if tiles.n != 0 || nw == 0 {
        push(Step::End);
    }
    let last = n - 1;
    let mut pro = Prologue::new(iterated, arithmetic);
    let mut at = 0usize;
    let mut bstep = 0usize;
    let len = encode_closed(
        || {
            if let Some(g) = pro.group()? {
                return Ok(Some(g));
            }
            /* a blend tail: its groups one at a time, then the next step */
            while let Some(&Step::Blend(j)) = steps[..n].get(at) {
                let (TargetPlace::Register(out), TargetOut::Blended { blend, consts, a2one, .. }) = outs[j] else {
                    return Err(BuildError::Unsupported("a blend tail for an output that is not blended"));
                };
                let regs = super::blend::Regs { colour: regs[j].0, scratch, consts, a2one, out };
                if let Some(g) = super::blend::step(&blend, &regs, bstep)? {
                    bstep += 1;
                    return Ok(Some(g));
                }
                bstep = 0;
                at += 1;
            }
            if at == n {
                return Ok(None);
            }
            let k = at;
            at += 1;
            match steps[k] {
                Step::Move { ty, src: (bank, reg), dst } => build_group(&SelGroup {
                    op: SelOp::Copy,
                    ty,
                    dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: dst }),
                    srcs: [Some(SelSrc::Fixed { bank, reg, mods: Mods::default() }), None, None],
                }),
                Step::Pck { format, scale, rpt, first, dst } => build_pck(format, scale, rpt, first, dst),
                Step::Kill(s) => {
                    const TEMP: u32 = 1;
                    let flag = discard.ok_or(BuildError::Unsupported("a kill test with no flag"))?;
                    match s {
                        0 => super::shapes::build_opt(
                            &super::shapes::KILL_TEST,
                            &[Some(Operand { bank: TEMP, index: flag as u32 }), None, None],
                            None,
                        ),
                        1 => super::shapes::build_opt(&super::shapes::ALPHA_FEEDBACK, &[None; 3], None),
                        3 => super::shapes::build_opt(
                            &super::shapes::DEPTH_FEEDBACK,
                            &[Some(Operand { bank: TEMP, index: depth.unwrap_or(0) as u32 }), None, None],
                            None,
                        ),
                        _ => super::fragment::wait_data(),
                    }
                }
                Step::Depth(s) => {
                    let src = depth.ok_or(BuildError::Unsupported("a depth feedback with no depth"))?;
                    match s {
                        0 => super::shapes::build_opt(&super::shapes::DEPTH_P0_TEST, &[None; 3], None),
                        1 => super::shapes::build_opt(
                            &super::shapes::DEPTH_FEEDBACK,
                            &[Some(Operand { bank: 1, index: src as u32 }), None, None],
                            None,
                        ),
                        _ => super::fragment::wait_data(),
                    }
                }
                Step::Write { index, src } => build_pixout_write_to(index, src, k == last),
                Step::Tile(t) => tiles.group(t),
                Step::End => super::fragment::end_nop(),
                Step::Blend(_) => Err(BuildError::Unsupported("a blend tail out of order")),
            }
            .map(Some)
        },
        buf,
    )?;
    Ok((len, temps))
}

/// The background object's clear program for `dwords` output dwords: shared
/// register k moved to pixel output register k, the last move ending the
/// program. Mesa's pvr_uscgen_clear_attach with `.dword_count = dwords,
/// .offset = 0` compiles to this (the tests below hold it to Mesa's captures,
/// tests/reference/pvr_internal.rs); the driver's three programs are this
/// builder's output, which yakogl-precompile --internal writes into
/// src/pvr/internal.rs.
pub fn build_clear_attach(dwords: u16, buf: &mut [u8]) -> Result<usize, BuildError> {
    use super::sel::{Bank, OpType, SelDst, SelGroup, SelOp, SelSrc};
    if !(1..=4).contains(&dwords) {
        return Err(BuildError::Unsupported("a clear of other than 1..=4 output dwords"));
    }
    let mut k = 0u16;
    encode_closed(
        || {
            if k == dwords {
                return Ok(None);
            }
            k += 1;
            let mut g = build_group(&SelGroup {
                op: SelOp::Copy,
                ty: OpType::F32,
                dst: Some(SelDst::Fixed { bank: Bank::Special, reg: PIXOUT0 + k - 1 }),
                srcs: [Some(SelSrc::Fixed { bank: Bank::Shared, reg: k - 1, mods: Mods::default() }), None, None],
            })?;
            g.hdr.set("olchk", 1).map_err(|_| BuildError::Unsupported("no olchk in the header"))?;
            if k == dwords {
                g.hdr.set("end", 1).map_err(|_| BuildError::Unsupported("no end bit in the header"))?;
            }
            Ok(Some(g))
        },
        buf,
    )
}

/// The shared register of the tile-buffer address pair [`build_clear_tile`]
/// stores through: after the four colour dwords the largest clear takes.
pub const CLEAR_TILE_SH: u16 = 4;

/// The temporaries [`build_clear_tile`]'s program takes (the record's
/// `temps`): one target's six and the tile-buffer stores' six.
pub const CLEAR_TILE_TEMPS: u16 = 12;

/// The clear of a colour attachment that is spilled to a tile buffer, for
/// `dwords` packed colour dwords: shared registers 0..dwords (the packed
/// clear colour the driver DMAs, as for [`build_clear_attach`]) stored to
/// the tile buffer whose address pair is in shared registers
/// [`CLEAR_TILE_SH`], `+ 1`, dword k to the pixel's dword k
/// ([`build_fragment_shader_targets`]'s tile-buffer stores), then a `nop`
/// ending the program. It writes no pixel output register. Returns the bytes
/// written; the program takes [`CLEAR_TILE_TEMPS`] temporaries.
pub fn build_clear_tile(dwords: u16, buf: &mut [u8]) -> Result<usize, BuildError> {
    use super::sel::Bank;
    if !(1..=4).contains(&dwords) {
        return Err(BuildError::Unsupported("a tile-buffer clear of other than 1..=4 dwords"));
    }
    let mut src = [(Bank::Shared, 0u16); 4];
    for (k, s) in src.iter_mut().enumerate() {
        *s = (Bank::Shared, k as u16);
    }
    let outs = [(TargetPlace::TileBuffer { sh: CLEAR_TILE_SH }, TargetOut::Packed { dwords: src, n: dwords as u8 })];
    let (len, temps) = build_fragment_shader_targets(&[], &[], &outs, None, None, 0, buf)?;
    if temps != CLEAR_TILE_TEMPS {
        return Err(BuildError::Unsupported("a tile-buffer clear whose temporaries moved"));
    }
    Ok(len)
}

/// The vertex program of the VDM sync (pco's `vs_nop_common`): the end of
/// task alone, closed to the shader alignment. Returns the bytes written.
pub fn build_vs_nop(buf: &mut [u8]) -> Result<usize, BuildError> {
    let mut done = false;
    encode_closed(
        || {
            if done {
                return Ok(None);
            }
            done = true;
            end_task_group(0).map(Some)
        },
        buf,
    )
}

/// The self-test's passthrough vertex shader (pco's `vs_passthrough_common`):
/// `a_pos.xyz` from the vertex inputs to output dwords 0..2, `1.0` (special
/// register 64) to dword 3 in the fused write-and-end-of-task. Returns the
/// bytes written.
pub fn build_vs_passthrough(buf: &mut [u8]) -> Result<usize, BuildError> {
    use super::sel::Bank;
    const SPECIAL_ONE: u32 = 64;
    let mut k = 0u8;
    encode_closed(
        || {
            k += 1;
            match k {
                1 => backend_group("uvsw.write", Bank::VtxIn.hw(), 0, 3, false, 0, &[("imm_addr", 0)], true).map(Some),
                2 => backend_group(
                    "uvsw.write.emit.endtask",
                    Bank::Special.hw(),
                    SPECIAL_ONE,
                    1,
                    true,
                    0,
                    &[("imm_addr", 3)],
                    true,
                )
                .map(Some),
                _ => Ok(None),
            }
        },
        buf,
    )
}

/// `wop`: wait for the previous pixel emit's output to be taken.
fn wait_emit() -> Result<Group, BuildError> {
    super::fragment::control("wop", &[], "e1_zx", "wop")
}

/// One `emitpix`, reading its PBE state words from shared registers `reg`
/// and `reg + 1` (and the special register 0 between them).
fn emit_pixel(reg: u32, last: bool) -> Result<Group, BuildError> {
    use super::sel::Bank;
    let src = |bank: Bank, index: u32| Some(Operand { bank: bank.hw(), index });
    let srcs = [src(Bank::Shared, reg), src(Bank::Special, 0), src(Bank::Shared, reg + 1), None, None, None];
    backend_group_srcs("emitpix", &srcs, 1, last, 0, &[("freep", last as u32)], false)
}

/// The end-of-tile program of `emits` surfaces (pco's `pvr_usc_eot` with the
/// transfer context's props): emit `i` reads its PBE state from shared
/// registers `2i`, `2i + 1`, a `wop` between emits, the last `emitpix.freep`
/// ending the program. Returns the bytes written.
pub fn build_eot(emits: u32, buf: &mut [u8]) -> Result<usize, BuildError> {
    if !(1..=8).contains(&emits) {
        return Err(BuildError::Unsupported("an end-of-tile program of other than 1..=8 emits"));
    }
    let (mut i, mut wait) = (0u32, false);
    encode_closed(
        || {
            if wait {
                wait = false;
                return wait_emit().map(Some);
            }
            if i == emits {
                return Ok(None);
            }
            let g = emit_pixel(2 * i, i + 1 == emits)?;
            i += 1;
            wait = i < emits;
            Ok(Some(g))
        },
        buf,
    )
}

/// Does this group end the program? A main or bitwise group says so in
/// `end`; a control `nop` in `miscctl` (pco's `group_map(O_NOP)`:
/// `miscctl = OM_END`).
pub fn ends_program(g: &Group) -> bool {
    if g.hdr.get("end").unwrap_or(0) != 0 {
        return true;
    }
    let nop = super::isa_tables::ENUMS
        .iter()
        .find(|e| e.name == "ctrlop")
        .and_then(|e| e.elems.iter().find(|(_, n)| *n == "nop"))
        .map(|(v, _)| *v);
    nop.is_some() && g.hdr.get("ctrlop") == nop && g.hdr.get("miscctl") == Some(1)
}

/// A fragment shader that writes nothing: pco's one control `nop` ending
/// the program, closed as every program is. Returns the bytes written.
pub fn build_empty_fragment_shader(buf: &mut [u8]) -> Result<usize, BuildError> {
    let mut done = false;
    encode_closed(
        || {
            if done {
                return Ok(None);
            }
            done = true;
            super::fragment::end_nop().map(Some)
        },
        buf,
    )
}

/// Walk a built shader back and say what it contains.
///
/// A shader is a composition of parts that were each validated separately,
/// and a composition of validated parts is not validated until the whole
/// round-trips: the lengths that chain the groups together are exactly what
/// per-group checks cannot see.
///
/// Returns (groups, bytes consumed, whether the last group carries `end`).
/// `None` if any group fails to decode, which for our own output is a defect
/// in this file rather than in the caller.
pub fn walk_shader(buf: &[u8]) -> Option<(usize, usize, bool)> {
    let mut off = 0usize;
    let mut n = 0usize;
    let mut ended = false;
    while off < buf.len() {
        let g = super::decode::decode_group(buf, off).ok()?;
        if g.total == 0 {
            return None;
        }
        ended = ends_program(&g);
        off += g.total;
        n += 1;
    }
    Some((n, off, ended))
}

/// `gl_Position` occupies the first four dwords of the vertex output.
pub const VTXOUT_POSITION_DWORDS: u8 = 4;

/// Where each varying sits in the vertex output, and how large that output is.
///
/// `components[i]` is varying `i`'s width; `offs[i]` receives its dword
/// offset. Returns `vs_output_size`, the total the record reports and the
/// link rule checks.
///
/// Measured over the offline table: of 214 vertex blobs, the 203 that have
/// varyings ALL place `gl_Position` at dwords 0..3 and then pack the varyings
/// in offset order with no holes -- 24 distinct shapes, 0 exceptions.
///
/// # Why this is the same function the epilogue uses
///
/// `uvsw.write` carries no destination: the output pointer starts at zero and
/// advances by each group's repeat count, so the ORDER the epilogue writes in
/// IS this layout. If the two were computed separately they could disagree,
/// and the disagreement would be invisible -- every group would encode, the
/// program would link, and the fragment shader would read the wrong dwords.
/// That is the same shape as the slot that `decode_assist` read from a second
/// copy, so it gets the same treatment: one place computes it, and the caller
/// concatenates its registers in this order.
pub fn vertex_output_offsets(components: &[u8], interps: &[u8], offs: &mut [u8]) -> Result<u8, BuildError> {
    use crate::shaderc::online::ir::{INTERP_FLAT, INTERP_NOPERSPECTIVE};
    if offs.len() < components.len() || interps.len() < components.len() {
        return Err(BuildError::Unsupported("more varyings than the caller made room for"));
    }
    /* pco's order (pco_shc.c alloc_vs_varyings, as Mesa's
     * pvr_postprocess_shader_data): the smooth varyings, then the flat, then
     * the noperspective, each in declaration order. Centroid is a
     * qualifier, not a mode: smooth. */
    let group = |i: u8| match i {
        INTERP_FLAT => 1,
        INTERP_NOPERSPECTIVE => 2,
        _ => 0,
    };
    let mut at = VTXOUT_POSITION_DWORDS;
    for g in 0..3 {
        for (i, &c) in components.iter().enumerate() {
            if group(interps[i]) != g {
                continue;
            }
            if c == 0 || c > 4 {
                return Err(BuildError::Unsupported("a varying that is not one to four components"));
            }
            offs[i] = at;
            at = at
                .checked_add(c)
                .ok_or(BuildError::Unsupported("the vertex output is larger than a byte of dwords"))?;
        }
    }
    Ok(at)
}

#[cfg(all(test, feature = "gpu-powervr"))]
mod clear_attach_tests {
    use super::*;

    fn words(n: u16) -> Vec<u32> {
        let mut buf = [0u8; 256];
        let len = build_clear_attach(n, &mut buf).expect("built");
        buf[..len].chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    /// The driver's three programs (src/pvr/internal.rs, which
    /// yakogl-precompile --internal writes from this builder) are this
    /// builder's words: a builder change that moves them moves the committed
    /// file with it (tools/check.sh regenerates it).
    #[test]
    fn the_clear_attach_programs_are_the_drivers() {
        use crate::pvr::internal::*;
        assert_eq!(words(1), PVR_INTERNAL_CLEAR_ATTACH1, "one dword");
        assert_eq!(words(2), PVR_INTERNAL_CLEAR_ATTACH2, "two dwords");
        assert_eq!(words(3), PVR_INTERNAL_CLEAR_ATTACH3, "three dwords");
        let mut buf = [0u8; 256];
        assert!(build_clear_attach(0, &mut buf).is_err() && build_clear_attach(5, &mut buf).is_err());
    }

    fn made(f: impl Fn(&mut [u8]) -> Result<usize, BuildError>) -> Vec<u32> {
        let mut buf = [0u8; 256];
        let len = f(&mut buf).expect("built");
        buf[..len].chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    /// The driver's own programs that are not shaders of anyone's: the
    /// VDM-sync vertex program, the self-test's passthrough vertex shader and
    /// the end-of-tile programs of one to three surfaces, as our builders
    /// make them, against the words Mesa 26.2.1's pco makes for the same jobs
    /// (tools/pco_shc/usc_blobs.txt: `vs_nop`, `vs_passthrough`, `eot1..3`).
    #[test]
    fn the_drivers_sync_passthrough_and_end_of_tile_programs_are_mesas() {
        assert_eq!(made(build_vs_nop), [0x0580a044, 0xff000000], "VDM sync");
        assert_eq!(
            made(build_vs_passthrough),
            [0x0804a058, 0x00048000, 0xfff33000, 0xffffffff, 0x0e80a058, 0x00018003, 0xfff33000, 0xffffffff],
            "passthrough vertex shader"
        );
        let eot1 = [0xc280a048, 0x01804080, 0xff000088, 0xfffffff2];
        let eot2 = [0xc000a046, 0x01804080, 0xff000088, 0xff688002, 0xc280a048, 0x03804082, 0xff000088, 0xfffffff2];
        let eot3 = [
            0xc000a046, 0x01804080, 0xff000088, 0xff688002, 0xc000a046, 0x03804082, 0xff000088, 0xff688002, 0xc280a048,
            0x05804084, 0xff000088, 0xfffffff2,
        ];
        assert_eq!(made(|b| build_eot(1, b)), eot1, "one surface");
        assert_eq!(made(|b| build_eot(2, b)), eot2, "two surfaces");
        assert_eq!(made(|b| build_eot(3, b)), eot3, "three surfaces");
        /* and the committed table the C driver's headers are rendered from */
        use crate::pvr::internal::*;
        assert_eq!(made(build_vs_nop), PVR_INTERNAL_VDM_SYNC);
        assert_eq!(made(build_vs_passthrough), PVR_INTERNAL_VS_PASSTHROUGH);
        assert_eq!(made(|b| build_eot(1, b)), PVR_INTERNAL_EOT1);
        assert_eq!(made(|b| build_eot(2, b)), PVR_INTERNAL_EOT2);
        assert_eq!(made(|b| build_eot(3, b)), PVR_INTERNAL_EOT3);
        let mut buf = [0u8; 256];
        assert!(build_eot(0, &mut buf).is_err() && build_eot(9, &mut buf).is_err());
    }

    /// And Mesa's: one and two dwords byte-identical to the programs
    /// captured from pvr_uscgen_clear_attach, three to what it makes for
    /// three dwords (usc_blobs.txt `clear3`).
    #[test]
    #[cfg(mesa_reference)]
    fn the_clear_attach_programs_are_mesas() {
        use crate::pvr::mesa_internal::*;
        assert_eq!(words(1), PVR_USC_CLEAR_FS_WORDS, "one dword: the captured program");
        assert_eq!(words(2), PVR_USC_CLEAR_FS2_WORDS, "two dwords: the captured program");
        assert_eq!(words(3), PVR_USC_CLEAR_FS3_WORDS, "three dwords: Mesa's for three");
    }
}

#[cfg(test)]
mod loop_tests {
    use super::*;
    use crate::shaderc::online::powervr::sel::{Bank, MachineOp, OpType, SelDst, SelGroup, SelOp, SelSrc};

    fn temp(r: u16) -> SelSrc {
        SelSrc::Fixed { bank: Bank::Temp, reg: r, mods: Mods::default() }
    }
    fn mov(d: u16, s: u16) -> SelGroup {
        SelGroup {
            op: SelOp::Copy,
            ty: OpType::F32,
            dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: d }),
            srcs: [Some(temp(s)), None, None],
        }
    }
    fn marker(op: SelOp) -> SelGroup {
        SelGroup { op, ty: OpType::U32, dst: None, srcs: [None; 3] }
    }
    fn test() -> SelGroup {
        SelGroup {
            op: SelOp::Machine(MachineOp::LoopTest),
            ty: OpType::U32,
            dst: None,
            srcs: [Some(temp(3)), None, None],
        }
    }

    /// Every group the arithmetic yields, placed one after another.
    fn place(groups: &[SelGroup]) -> Result<std::vec::Vec<(usize, Group)>, BuildError> {
        let mut a = Arithmetic::new(groups);
        let (mut at, mut out) = (0usize, std::vec::Vec::new());
        while let Some(g) = a.group(at)? {
            out.push((at, g));
            at += g.total;
        }
        Ok(out)
    }

    /// The back edge lands on the loop's first group, backward, under
    /// `if(p0)`; a `LoopBegin` takes no bytes.
    #[test]
    fn a_back_edge_branches_to_the_first_group_of_its_body() {
        let g = [mov(0, 1), marker(SelOp::LoopBegin), mov(1, 2), mov(2, 1), test(), marker(SelOp::LoopEnd), mov(4, 0)];
        let placed = place(&g).expect("builds");
        assert_eq!(placed.len(), 6, "five groups and the branch");
        let (br_at, br) = placed[4];
        let (_, _, r) = br.instrs().next().unwrap();
        let off = r.get("offset").unwrap() as i32 as i64;
        assert_eq!(br_at as i64 + off, placed[1].0 as i64, "to the body's first group");
        let cc = super::super::isa_tables::ENUMS.iter().find(|e| e.name == "cc").unwrap();
        assert_eq!(cc.name_of(br.hdr.get("cc").unwrap()), Some("if(p0)"));
    }

    /// A back edge anywhere but directly after its loop's test is refused,
    /// as are unpaired markers: the branch must read the counter's p0.
    #[test]
    fn a_back_edge_not_after_its_test_is_refused() {
        let no_test = [marker(SelOp::LoopBegin), mov(1, 2), marker(SelOp::LoopEnd)];
        assert!(place(&no_test).is_err());
        let late = [marker(SelOp::LoopBegin), test(), mov(1, 2), marker(SelOp::LoopEnd)];
        assert!(place(&late).is_err(), "a group between the test and the branch");
        let open = [marker(SelOp::LoopBegin), mov(1, 2)];
        assert!(place(&open).is_err(), "a loop with no back edge");
        let stray = [mov(1, 2), test(), marker(SelOp::LoopEnd)];
        assert!(place(&stray).is_err(), "a back edge with no loop");
        assert!(super::super::fragment::branch_back(0).is_err() && super::super::fragment::branch_back(8).is_err());
    }

    /// A predicated `if`: the then arm's groups carry if(!p0), the else
    /// arm's if(p0), everything else e1_zx; the markers take no bytes.
    #[test]
    fn an_if_arm_s_groups_carry_its_execution_condition() {
        use super::super::sel::PredArm::{Else, End, Then};
        let g = [
            mov(0, 1),
            test(),
            marker(SelOp::Pred(Then)),
            mov(1, 2),
            mov(2, 1),
            marker(SelOp::Pred(Else)),
            mov(4, 0),
            marker(SelOp::Pred(End)),
            mov(5, 4),
        ];
        let placed = place(&g).expect("builds");
        let e = super::super::isa_tables::ENUMS.iter().find(|e| e.name == "cc").unwrap();
        let cc: std::vec::Vec<_> = placed.iter().map(|(_, g)| e.name_of(g.hdr.get("cc").unwrap()).unwrap()).collect();
        assert_eq!(cc, ["e1_zx", "e1_zx", "if(!p0)", "if(!p0)", "if(p0)", "e1_zx"]);
    }

    /// The arm markers out of order are refused, as is anything in an arm
    /// that would read or write p0: the arms' condition.
    #[test]
    fn if_arm_markers_out_of_order_are_refused() {
        use super::super::sel::PredArm::{Else, End, Then};
        let m = |a| marker(SelOp::Pred(a));
        assert!(place(&[mov(0, 1), m(Then), mov(1, 2), m(Else), m(End)]).is_err(), "a then arm not after its test");
        assert!(place(&[test(), m(Then), mov(1, 2)]).is_err(), "an arm with no end");
        assert!(place(&[test(), m(Else), m(End)]).is_err(), "an else with no then");
        assert!(place(&[test(), m(Then), test(), m(Else), m(End)]).is_err(), "a p0 write in an arm");
        assert!(place(&[test(), m(Then), marker(SelOp::LoopBegin), m(Else), m(End)]).is_err(), "a loop edge in an arm");
        assert!(place(&[test(), m(Then), m(Else), m(End)]).is_ok(), "empty arms are fine");
    }

    fn mask(op: MachineOp) -> SelGroup {
        SelGroup {
            op: SelOp::Machine(op),
            ty: OpType::U32,
            dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: 9 }),
            srcs: [Some(temp(9)), None, None],
        }
    }

    /// The name of `g`'s execution condition, operation and (a branch's)
    /// landing byte, placed at `at`.
    fn read(at: usize, g: &Group) -> (&'static str, &'static str, Option<usize>) {
        let e = super::super::isa_tables::ENUMS.iter().find(|e| e.name == "cc").unwrap();
        let (_, ph, r) = g.instrs().next().unwrap();
        let op = super::super::isa::ops_for(r, ph).next().unwrap().name;
        let to = (op == "br").then(|| at + r.get("offset").unwrap() as usize);
        (e.name_of(g.hdr.get("cc").unwrap()).unwrap(), op, to)
    }

    /// A branched `if` (pco_cf.c lower_if_cond_exec): after the `cndst`, a
    /// `br` past the then arm landing on the `cndef`; after the `cndef`, a
    /// `br` past the else arm landing on the `cndend`; the arms' groups
    /// carry no condition, the mask's run in every instance.
    #[test]
    fn a_branched_if_puts_a_branch_past_each_arm() {
        use super::super::sel::PredArm::{Else, End, Then};
        let g = [
            test(),
            mask(MachineOp::CndIf),
            marker(SelOp::Pred(Then)),
            mov(1, 2),
            mov(2, 1),
            marker(SelOp::Pred(Else)),
            mask(MachineOp::CndElse),
            mov(4, 0),
            marker(SelOp::Pred(End)),
            mask(MachineOp::CndIfEnd),
            mov(5, 4),
        ];
        let placed = place(&g).expect("builds");
        let parts: std::vec::Vec<_> = placed.iter().map(|(at, g)| read(*at, g)).collect();
        let at = |i: usize| Some(placed[i].0);
        assert_eq!(parts.len(), 10, "eight groups and two branches");
        assert_eq!(
            parts[1..],
            [
                ("(ignorepe)", "cndst", None),
                ("e1_zx", "br", at(5)),
                ("e1_zx", "mbyp", None),
                ("e1_zx", "mbyp", None),
                ("(ignorepe)", "cndef", None),
                ("e1_zx", "br", at(8)),
                ("e1_zx", "mbyp", None),
                ("(ignorepe)", "cndend", None),
                ("e1_zx", "mbyp", None),
            ]
        );
    }

    /// An arm with no groups gets no branch: an `if` with no else arm has
    /// no `cndef` (selection leaves it out) and one branch, and one whose
    /// then arm is empty branches only past its else arm.
    #[test]
    fn a_branched_if_skips_only_the_arms_it_has() {
        use super::super::sel::PredArm::{Else, End, Then};
        let m = |a| marker(SelOp::Pred(a));
        let no_else = [test(), mask(MachineOp::CndIf), m(Then), mov(1, 2), m(Else), m(End), mask(MachineOp::CndIfEnd)];
        let placed = place(&no_else).expect("builds");
        let ops: std::vec::Vec<_> = placed.iter().map(|(at, g)| read(*at, g)).map(|x| (x.1, x.2)).collect();
        assert_eq!(ops[1..], [("cndst", None), ("br", Some(placed[4].0)), ("mbyp", None), ("cndend", None)]);
        let no_then = [
            test(),
            mask(MachineOp::CndIf),
            m(Then),
            m(Else),
            mask(MachineOp::CndElse),
            mov(1, 2),
            m(End),
            mask(MachineOp::CndIfEnd),
        ];
        let placed = place(&no_then).expect("builds");
        let ops: std::vec::Vec<_> = placed.iter().map(|(at, g)| read(*at, g)).map(|x| (x.1, x.2)).collect();
        assert_eq!(
            ops[1..],
            [("cndst", None), ("cndef", None), ("br", Some(placed[5].0)), ("mbyp", None), ("cndend", None)]
        );
    }

    /// The branched form's order is held: the `cndst` right before the then
    /// marker, the `cndend` right after the end, no mask group inside an
    /// arm.
    #[test]
    fn a_branched_if_out_of_shape_is_refused() {
        use super::super::sel::PredArm::{Else, End, Then};
        let m = |a| marker(SelOp::Pred(a));
        let (st, ef, end) = (mask(MachineOp::CndIf), mask(MachineOp::CndElse), mask(MachineOp::CndIfEnd));
        assert!(place(&[test(), st, mov(1, 2), m(Then), m(Else), m(End), end]).is_err(), "a group after the cndst");
        assert!(place(&[test(), st, m(Then), mov(1, 2), m(Else), m(End), mov(2, 1), end]).is_err(), "no cndend");
        assert!(place(&[test(), st, m(Then), ef, m(Else), m(End), end]).is_err(), "a cndef in the then arm");
        assert!(place(&[test(), st, m(Then), m(Else), ef, ef, mov(1, 2), m(End), end]).is_err(), "two cndef");
        assert!(place(&[test(), st, m(Then), mov(1, 2), m(Else), m(End), end]).is_ok(), "the shape");
    }
}
