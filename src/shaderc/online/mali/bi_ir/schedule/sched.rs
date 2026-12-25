// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost/bi_schedule.c (lines 10-2201:
//    the whole scheduler but bi_lower_fau, which runs before register allocation)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_layout.c (bi_ec0_packed)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost.h (bi_constant_field)
// Upstream-Copyright: Copyright (C) 2020 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_schedule`: each block's instructions bundled into clauses, as
//! Mesa's bi_schedule.c does it.
//!
//! A block is scheduled clause by clause from its end: each clause from its
//! last tuple to its first, each tuple its ADD first, then its FMA; the
//! instruction taken is the cheapest of those whose dependents are all
//! scheduled and that the tuple can take, the later in program order on a
//! tie (`bi_choose_index`). Taking one may lower a pseudo-instruction into
//! an FMA/ADD pair (CUBEFACE, ATOM_RETURN, ATOM1_RETURN, SEG_ADD.i64, a
//! table's DTSEL_IMM), spill a fourth read of the next tuple into a move,
//! or rewrite +IADD.u32 to *IADDC.i32 and +MUX to *CSEL. A done tuple gets
//! its FAU index or its constants, zeros read through the stage or FAU
//! passthrough, and the ADD reads the FMA's result through the stage; a
//! done clause gets its constants merged into 64-bit words with Mesa's M
//! rules, each tuple its constant's FAU index, and each tuple reads its
//! predecessor's results through the temporaries.
//!
//! The instructions of a block are an arena (`Sched::arena`); the
//! worklist's are the first `count`, those the lowerings make follow.
//! Mesa's union of a tuple's constants and FAU entry is kept: the FAU entry
//! is the first constant word ([`TupleState::fau`]).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::{can_replace_with_csel, csel_from_mux, float_controls, note, reconverge_branches};
use crate::bir::{bit64, is_equiv, is_staging_src, is_word_equiv, mask64, replace_src, set_opcode, NULL as MESA_NULL};
use crate::dce::dce_post_ra;
use crate::early::build::new as build;
use crate::liveness::{postra_liveness, postra_liveness_ins as liveness_ins};
use crate::{modifier, opc, pass, Clause, Flow, Index, IndexType, Instr, MessageType, Shader, Size, Swizzle, Tuple};

/// `BIFROST_SLOT_ELDEST_DEPTH`, `BIFROST_SLOT_ELDEST_COLOUR` (bifrost.h).
const SLOT_ELDEST_DEPTH: u8 = 6;
const SLOT_ELDEST_COLOUR: u8 = 7;

/// `enum bi_ftz_state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Ftz {
    #[default]
    None,
    Disable,
    Enable,
}

/// `struct bi_reg_state`.
#[derive(Clone, Copy, Debug)]
struct RegState {
    nr_writes: u32,
    reads: [Index; 5],
    nr_reads: usize,
}

impl Default for RegState {
    fn default() -> RegState {
        // zero-initialised: each read a zeroed bi_index
        RegState { nr_writes: 0, reads: [MESA_NULL; 5], nr_reads: 0 }
    }
}

/// `struct bi_tuple_state`.
#[derive(Clone, Debug)]
struct TupleState {
    last: bool,
    add: Option<usize>,
    prev_reads: [Index; 5],
    nr_prev_reads: usize,
    /// The tuple scheduled before (executed after), by its slot.
    prev: Option<usize>,
    reg: RegState,
    constant_count: usize,
    /// `union { uint32_t constants[2]; enum bir_fau fau; }`.
    constants: [u32; 2],
    pcrel_idx: u32,
}

impl TupleState {
    fn fau(&self) -> u32 {
        self.constants[0]
    }
}

/// `struct bi_const_state`.
#[derive(Clone, Copy, Debug, Default)]
struct ConstState {
    constant_count: usize,
    pcrel: bool,
    constants: [u32; 2],
    word_idx: u32,
}

/// `struct bi_clause_state`.
#[derive(Clone, Debug, Default)]
struct ClauseState {
    message: bool,
    accesses: Vec<Index>,
    tuple_count: u32,
    consts: [ConstState; 8],
    ftz: Ftz,
}

/// A tuple of the clause being built: its instructions by arena index.
#[derive(Clone, Copy, Debug, Default)]
struct Slot {
    fma: Option<usize>,
    add: Option<usize>,
    fau_idx: u32,
}

impl Slot {
    /// `bi_foreach_instr_in_tuple`.
    fn instrs(&self) -> impl Iterator<Item = usize> {
        self.fma.into_iter().chain(self.add)
    }
}

/// The clause being built (`bi_clause`).
struct ClauseBuild {
    tuples: [Slot; 8],
    tuple_count: usize,
    dependencies: u8,
    message: Option<usize>,
    message_type: MessageType,
}

/// One block's scheduling state (`struct bi_worklist` and the arena).
struct Sched<'a> {
    arena: Vec<Instr>,
    count: usize,
    worklist: Vec<bool>,
    dep_counts: Vec<u32>,
    dependents: Vec<Vec<bool>>,
    /// `ctx->nir->info.float_controls_execution_mode` ([`Shader::float_controls`]).
    float_controls: u32,
    is_blend: bool,
    /// `ctx->ssa_alloc`: the DTSEL lowering's temporary.
    next_ssa: &'a mut u32,
}

/// bi_schedule.c `bi_is_sched_barrier`.
fn is_sched_barrier(i: &Instr) -> bool {
    matches!(i.op, opc::BARRIER | opc::DISCARD_F32)
}

/// `bi_can_iaddc`.
fn can_iaddc(i: &Instr) -> bool {
    i.op == opc::IADD_U32
        && i.mod_value(modifier::SATURATE, None) == 0
        && i.src[0].swizzle == Swizzle::H01
        && i.src[1].swizzle == Swizzle::H01
}

/// `bi_impacted_abs`.
fn impacted_abs(i: &Instr) -> bool {
    i.src[0].abs && i.src[1].abs && is_word_equiv(i.src[0], i.src[1])
}

/// `bi_can_fma`.
pub fn can_fma(i: &Instr) -> bool {
    if can_iaddc(i) || can_replace_with_csel(i) {
        return true;
    }
    if i.op == opc::FADD_V2F16 && impacted_abs(i) {
        return false;
    }
    i.info().fma
}

/// `bi_impacted_fadd_widens`.
fn impacted_fadd_widens(i: &Instr) -> bool {
    let (a, b) = (i.src[0].swizzle, i.src[1].swizzle);
    (a == Swizzle::H00 && b == Swizzle::H11)
        || (a == Swizzle::H11 && b == Swizzle::H11)
        || (a == Swizzle::H11 && b == Swizzle::H00)
}

/// `bi_can_add`.
pub fn can_add(i: &Instr) -> bool {
    if i.op == opc::FADD_V2F16 && i.mod_value(modifier::CLAMP, None) != 0 {
        return false;
    }
    if i.op == opc::FCMP_V2F16 && (i.src[0].abs || i.src[1].abs) {
        return false;
    }
    if i.op == opc::FADD_F32 && impacted_fadd_widens(i) {
        return false;
    }
    i.info().add
}

/// `bi_must_not_last`.
fn must_not_last(i: &Instr) -> bool {
    i.dest.len() >= 2 && i.op != opc::TEXC_DUAL
}

/// `bi_must_message`.
pub fn must_message(i: &Instr) -> bool {
    i.info().message != MessageType::None || i.op == opc::DISCARD_F32
}

/// `bi_fma_atomic`.
fn fma_atomic(op: u16) -> bool {
    matches!(
        op,
        opc::ATOM_C_I32
            | opc::ATOM_C_I64
            | opc::ATOM_C1_I32
            | opc::ATOM_C1_I64
            | opc::ATOM_C1_RETURN_I32
            | opc::ATOM_C1_RETURN_I64
            | opc::ATOM_C_RETURN_I32
            | opc::ATOM_C_RETURN_I64
            | opc::ATOM_POST_I32
            | opc::ATOM_POST_I64
            | opc::ATOM_PRE_I64
    )
}

/// `bi_reads_zero` (bi_schedule.c:657-661; `bi_lower_fau` reads it too).
pub(crate) fn reads_zero(i: &Instr) -> bool {
    !(fma_atomic(i.op) || i.op == opc::IMULD)
}

/// `bi_reads_temps`.
fn reads_temps(i: &Instr, s: usize) -> bool {
    match i.op {
        opc::CLPER_I32 | opc::CLPER_OLD_I32 | opc::ATEST => s != 0,
        opc::IMULD => false,
        _ => true,
    }
}

/// `bi_impacted_t_modifiers`.
fn impacted_t_modifiers(i: &Instr, s: usize) -> bool {
    use Swizzle::*;
    let swz = i.src[s].swizzle;
    match i.op {
        opc::F16_TO_F32
        | opc::F16_TO_S32
        | opc::F16_TO_U32
        | opc::MKVEC_V2I16
        | opc::S16_TO_F32
        | opc::S16_TO_S32
        | opc::U16_TO_F32
        | opc::U16_TO_U32 => swz != H00,
        opc::BRANCH_F32
        | opc::LOGB_F32
        | opc::ILOGB_F32
        | opc::FADD_F32
        | opc::FCMP_F32
        | opc::FREXPE_F32
        | opc::FREXPM_F32
        | opc::FROUND_F32 => swz != H01,
        opc::IADD_S32
        | opc::IADD_U32
        | opc::ISUB_S32
        | opc::ISUB_U32
        | opc::IADD_V4S8
        | opc::IADD_V4U8
        | opc::ISUB_V4S8
        | opc::ISUB_V4U8 => s == 1 && swz != H01,
        opc::S8_TO_F32 | opc::S8_TO_S32 | opc::U8_TO_F32 | opc::U8_TO_U32 => swz != B0000,
        opc::V2S8_TO_V2F16 | opc::V2S8_TO_V2S16 | opc::V2U8_TO_V2F16 | opc::V2U8_TO_V2U16 => swz != B0022,
        opc::IADD_V2S16 | opc::IADD_V2U16 | opc::ISUB_V2S16 | opc::ISUB_V2U16 => s == 1 && swz as u8 >= H11 as u8,
        _ => false,
    }
}

/// `bi_reads_t`.
fn reads_t(i: &Instr, s: usize) -> bool {
    let info = i.info();
    if info.branch {
        return s != 2;
    }
    if info.table {
        return false;
    }
    if is_staging_src(i, s) {
        return false;
    }
    if impacted_t_modifiers(i, s) {
        return false;
    }
    match i.op {
        opc::LD_CVT | opc::LD_TILE | opc::ST_CVT | opc::ST_TILE | opc::TEXC | opc::TEXC_DUAL => s != 2,
        opc::BLEND => s != 2 && s != 3,
        opc::JUMP => false,
        _ => reads_temps(i, s),
    }
}

/// `bi_nconstants`.
fn nconstants(c: &ClauseState) -> u32 {
    let n: usize = c.consts.iter().map(|k| k.constant_count).sum();
    n.div_ceil(2) as u32
}

/// `bi_space_for_more_constants`.
fn space_for_more_constants(c: &ClauseState) -> bool {
    (nconstants(c) as i64) < 13 - (c.tuple_count as i64 + 1)
}

/// `bi_update_fau`: in the non-destructive mode a test on copies.
fn update_fau(c: &ClauseState, t: &mut TupleState, ins: &Instr, fma: bool, destructive: bool) -> bool {
    let mut constants = t.constants;
    let mut count = t.constant_count;
    let mut fau = t.fau();
    for src in &ins.src {
        if src.ty == IndexType::Fau {
            let mergable = count == 0 && (fau == src.value || fau == 0);
            if destructive {
                debug_assert!(mergable);
                // tuple->fau, the first constant word
                constants[0] = src.value;
            } else if !mergable {
                return false;
            }
            fau = src.value;
        } else if src.ty == IndexType::Constant {
            // no need to reserve space for a fast zero
            if src.value == 0 && fma && reads_zero(ins) {
                if destructive {
                    note("fast #0 on the FMA");
                }
                continue;
            }
            // #0 of a branch is the PC-relative offset to its target
            let pcrel = ins.branch_target.is_some() && src.value == 0;
            let found = (0..count).any(|i| constants[i] == src.value && i as u32 != t.pcrel_idx);
            if found && !pcrel {
                continue;
            }
            let mergable = (count > 0 || fau == 0) && count < 2;
            if destructive {
                debug_assert!(mergable);
                if pcrel {
                    note("PC-relative constant");
                    t.pcrel_idx = count as u32;
                }
            } else if !mergable {
                return false;
            }
            if count < 2 {
                constants[count] = src.value;
            }
            count += 1;
        }
    }
    let room = count == 0 || space_for_more_constants(c);
    if destructive {
        debug_assert!(room);
        t.constants = constants;
        t.constant_count = count;
        return true;
    }
    room
}

/// `bi_tuple_is_new_src`.
fn tuple_is_new_src(ins: &Instr, reg: &RegState, s: usize) -> bool {
    let src = &ins.src[s];
    if !(src.ty == IndexType::Normal || src.ty == IndexType::Register) {
        return false;
    }
    if is_staging_src(ins, s) {
        return false;
    }
    if reg.reads[..reg.nr_reads].iter().any(|r| is_word_equiv(*src, *r)) {
        return false;
    }
    if ins.src[..s].iter().any(|r| is_word_equiv(*src, *r)) {
        return false;
    }
    true
}

/// `bi_count_succ_reads`.
fn count_succ_reads(t0: &Index, t1: &Index, succ: &[Index]) -> u32 {
    let mut reads = 0;
    for i in 0..succ.len() {
        if (0..i).any(|j| is_word_equiv(succ[i], succ[j])) {
            continue;
        }
        if is_word_equiv(succ[i], *t0) || is_word_equiv(succ[i], *t1) {
            continue;
        }
        reads += 1;
    }
    reads
}

/// `bi_has_staging_passthrough_hazard`.
fn has_staging_passthrough_hazard(fma: &Index, add: &Instr) -> bool {
    for (s, src) in add.src.iter().enumerate() {
        if src.ty != IndexType::Register {
            continue;
        }
        let count = add.count_read(s);
        let read = (0..count).any(|d| is_equiv(*fma, Index::reg(src.value + d)));
        if read && !reads_t(add, s) {
            return true;
        }
    }
    false
}

/// `bi_write_count` (Mesa tests the first destination for each).
fn write_count(ins: &Instr, live_after_temp: u64) -> u32 {
    if ins.op == opc::ATEST || ins.op == opc::BLEND {
        return 1;
    }
    let mut count = 0;
    for d in 0..ins.dest.len() {
        if d == 0 && ins.info().sr_write {
            continue;
        }
        if live_after_temp & bit64(ins.dest[0].value) != 0 {
            count += 1;
        }
    }
    count
}

/// `bi_message_type_for_instr`.
fn message_type(i: &Instr) -> MessageType {
    i.message_type()
}

/// bi_layout.c `bi_ec0_packed`.
fn ec0_packed(tuple_count: usize) -> bool {
    matches!(tuple_count, 3 | 5 | 6 | 8)
}

/// bifrost.h `bi_constant_field`.
fn constant_field(idx: u32) -> u32 {
    const VALUES: [u32; 6] = [4, 5, 6, 7, 2, 3];
    VALUES[idx as usize] << 4
}

/// `bi_rewrite_zero`.
fn rewrite_zero(ins: &mut Instr, fma: bool) {
    let zero = Index::passthrough(if fma { pass::STAGE } else { pass::FAU_LO });
    for s in 0..ins.src.len() {
        let src = ins.src[s];
        if src.ty == IndexType::Constant && src.value == 0 {
            replace_src(ins, s, zero);
        }
    }
}

/// `bi_use_passthrough`.
fn use_passthrough(ins: Option<&mut Instr>, old: Index, new: u32, except_sr: bool) {
    let Some(ins) = ins else { return };
    for i in 0..ins.src.len() {
        if (i == 0 || i == 4) && except_sr {
            continue;
        }
        if (new == pass::PASS_FMA || new == pass::PASS_ADD) && !reads_temps(ins, i) {
            continue;
        }
        if is_word_equiv(ins.src[i], old) {
            ins.src[i].ty = IndexType::Pass;
            ins.src[i].value = new;
            ins.src[i].offset = 0;
        }
    }
}

/// `bi_merge_u32`.
fn merge_u32(c0: u32, c1: u32, pcrel: bool) -> u64 {
    let hi = if pcrel { 0 } else { c0.max(c1) };
    let lo = if c0 == hi { c1 } else { c0 };
    lo as u64 | (hi as u64) << 32
}

/// `bi_merge_pairs`.
fn merge_pairs(consts: &mut [ConstState; 8], merged: &mut [u64; 8], pcrel_pair: &mut u32) -> usize {
    let mut merge_count = 0;
    for c in consts.iter_mut() {
        if c.constant_count != 2 {
            continue;
        }
        let val = merge_u32(c.constants[0], c.constants[1], c.pcrel);
        let mut idx = None;
        for (s, m) in merged.iter().enumerate().take(merge_count) {
            if *m == val && *pcrel_pair != s as u32 {
                note("constant pair shared");
                idx = Some(s);
                break;
            }
        }
        let idx = idx.unwrap_or_else(|| {
            let i = merge_count;
            merge_count += 1;
            merged[i] = val;
            if c.pcrel {
                *pcrel_pair = i as u32;
            }
            i
        });
        c.word_idx = idx as u32;
    }
    merge_count
}

/// `bi_merge_singles`.
fn merge_singles(
    consts: &mut [ConstState; 8],
    pairs: &mut [u64; 8],
    mut pair_count: usize,
    pcrel_pair: &mut u32,
) -> usize {
    let mut pending = false;
    let mut pending_pcrel = false;
    let mut pending_single = 0u32;
    for c in consts.iter_mut() {
        if c.constant_count != 1 {
            continue;
        }
        let val = c.constants[0];
        let mut idx = None;
        for (i, p) in pairs.iter().enumerate().take(pair_count) {
            let lo = (p & 0xffff_ffff) as u32 == val;
            let hi = (p >> 32) as u32 == val;
            let m = (lo || hi) && *pcrel_pair != i as u32;
            if m && !c.pcrel {
                note("single constant in a pair");
                idx = Some(i);
                break;
            }
        }
        let idx = match idx {
            Some(i) => i,
            None => {
                let i = pair_count;
                if pending && pending_single != val {
                    note("two single constants paired");
                    let pcrel = pending_pcrel || c.pcrel;
                    if pcrel {
                        *pcrel_pair = i as u32;
                    }
                    pairs[pair_count] = merge_u32(pending_single, val, pcrel);
                    pair_count += 1;
                    pending = false;
                    pending_pcrel = false;
                } else {
                    pending = true;
                    pending_pcrel = c.pcrel;
                    pending_single = val;
                }
                i
            }
        };
        c.word_idx = idx as u32;
    }
    if pending {
        note("single constant alone");
        if pending_pcrel {
            *pcrel_pair = pair_count as u32;
        }
        pairs[pair_count] = (pending_single as u64) << 32;
        pair_count += 1;
    }
    pair_count
}

/// `bi_swap_constants`.
fn swap_constants(consts: &mut [ConstState; 8], pairs: &mut [u64; 8], i: usize) {
    pairs.swap(i, i + 1);
    for c in consts.iter_mut() {
        if c.word_idx == i as u32 {
            c.word_idx = i as u32 + 1;
        } else if c.word_idx == i as u32 + 1 {
            c.word_idx = i as u32;
        }
    }
}

/// `bi_apply_constant_modifiers`.
fn apply_constant_modifiers(
    consts: &mut [ConstState; 8],
    pairs: &mut [u64; 8],
    pcrel_idx: &mut u32,
    tuple_count: usize,
    mut constant_count: usize,
) -> usize {
    let start = if ec0_packed(tuple_count) { 1 } else { 0 };
    if *pcrel_idx == 0 && (tuple_count == 5 || tuple_count == 8) {
        constant_count = constant_count.max(2);
        *pcrel_idx = 1;
        note("PC-relative constant out of EC0 (5 or 8 tuples)");
        swap_constants(consts, pairs, 0);
    }
    let mut i = start;
    while i < constant_count {
        let mut swap;
        let last = i + 1 == constant_count;
        let a1 = (pairs[i] >> 60) as u32;
        let b1 = (pairs[i + 1] >> 60) as u32;
        if *pcrel_idx == i as u32 || *pcrel_idx == i as u32 + 1 {
            swap = *pcrel_idx == i as u32 + 1;
            let b = if swap { a1 } else { b1 };
            let a = (b + 4) & 0xf;
            pairs[*pcrel_idx as usize] |= (a as u64) << 60;
            *pcrel_idx = i as u32;
        } else {
            let m1 = (16 + a1 - b1) & 0xf;
            swap = m1 != 0 && m1 < 8;
            if last && swap {
                note("constant M1 forced to 0 by the word after");
                pairs[i + 1] |= pairs[i] & (0xf << 60);
                swap = false;
            }
        }
        if swap {
            note("constant pair swapped for M1");
            swap_constants(consts, pairs, i);
        }
        i += 2;
    }
    constant_count
}

/// `bi_instr_ftz`.
fn instr_ftz(float_controls: u32, i: &Instr) -> Ftz {
    if (i.op == opc::F16_TO_F32 || i.op == opc::V2F32_TO_V2F16) && i.mod_value(modifier::FTZ, None) != 0 {
        return Ftz::Enable;
    }
    let info = i.info();
    if !info.is_float {
        return Ftz::None;
    }
    let (ftz, preserve) = match info.size {
        Size::S16 => (float_controls::DENORM_FLUSH_TO_ZERO_FP16, float_controls::DENORM_PRESERVE_FP16),
        Size::S32 => (float_controls::DENORM_FLUSH_TO_ZERO_FP32, float_controls::DENORM_PRESERVE_FP32),
        _ => return Ftz::None,
    };
    if float_controls & ftz != 0 {
        Ftz::Enable
    } else if float_controls & preserve != 0 {
        Ftz::Disable
    } else {
        Ftz::None
    }
}

/// `bi_rewrite_fau_to_pass`.
fn rewrite_fau_to_pass(ins: &mut Instr) {
    for s in 0..ins.src.len() {
        if ins.src[s].ty != IndexType::Fau {
            continue;
        }
        let p = Index::passthrough(if ins.src[s].offset != 0 { pass::FAU_HI } else { pass::FAU_LO });
        replace_src(ins, s, p);
    }
}

/// `bi_rewrite_constants_to_pass`.
fn rewrite_constants_to_pass(ins: &mut Instr, constant: u64, pcrel: bool) {
    for s in 0..ins.src.len() {
        if ins.src[s].ty != IndexType::Constant {
            continue;
        }
        let cons = ins.src[s].value;
        let mut hi = cons as u64 == constant >> 32;
        if cons == 0 && ins.branch_target.is_some() {
            hi = true;
        } else if pcrel {
            hi = false;
        }
        replace_src(ins, s, Index::passthrough(if hi { pass::FAU_HI } else { pass::FAU_LO }));
    }
}

/// `bi_get_const_state`.
fn get_const_state(t: &TupleState, arena: &[Instr]) -> ConstState {
    let mut c = ConstState {
        constant_count: t.constant_count,
        constants: t.constants,
        pcrel: t.add.is_some_and(|a| arena[a].branch_target.is_some()),
        word_idx: 0,
    };
    if c.pcrel && c.constants[0] != 0 {
        c.constants[1] = c.constants[0];
        c.constants[0] = 0;
    }
    c
}

impl Sched<'_> {
    /// `bi_create_dependency_graph` (`inorder` false: no debug flags).
    fn create_dependency_graph(&mut self) {
        let n = self.count;
        let mut last_read: Vec<Vec<usize>> = vec![Vec::new(); 64];
        let mut last_write: Vec<Vec<usize>> = vec![Vec::new(); 64];
        let deps = &mut self.dependents;
        let counts = &mut self.dep_counts;
        let mut push = |parent: usize, child: usize, deps: &mut Vec<Vec<bool>>| {
            if !deps[parent][child] {
                deps[parent][child] = true;
                counts[child] += 1;
            }
        };
        let mut prev_msg: Option<usize> = None;
        for i in (0..n).rev() {
            let ins = &self.arena[i];
            if ins.op == opc::TEXC_DUAL {
                note("TEXC_DUAL");
            }
            if ins.op == opc::TEXC && ins.count_write(0) == 4 {
                note("TEXC writing four registers");
            }
            if ins.op == opc::DISCARD_F32 {
                note("DISCARD.f32");
            }
            for (s, src) in ins.src.iter().enumerate() {
                if src.ty != IndexType::Register {
                    continue;
                }
                for c in 0..ins.count_read(s) {
                    for &p in &last_write[((src.value + c) & 63) as usize] {
                        push(p, i, deps);
                    }
                }
            }
            if message_type(ins) != MessageType::None {
                if let Some(p) = prev_msg {
                    push(p, i, deps);
                }
                prev_msg = Some(i);
            }
            if is_sched_barrier(ins) {
                for j in 0..n {
                    if i != j {
                        push(i.max(j), i.min(j), deps);
                    }
                }
            }
            for d in 0..ins.dest.len() {
                let dest = ins.dest[d].value;
                for c in 0..ins.count_write(d) {
                    let r = ((dest + c) & 63) as usize;
                    for &p in &last_read[r] {
                        push(p, i, deps);
                    }
                    for &p in &last_write[r] {
                        push(p, i, deps);
                    }
                    last_write[r].push(i);
                }
            }
            if ins.op == opc::BLEND && !self.is_blend {
                for r in 0..16 {
                    for &p in &last_read[r] {
                        push(p, i, deps);
                    }
                    for &p in &last_write[r] {
                        push(p, i, deps);
                    }
                    last_write[r].push(i);
                }
            }
            for (s, src) in ins.src.iter().enumerate() {
                if src.ty != IndexType::Register {
                    continue;
                }
                for c in 0..ins.count_read(s) {
                    last_read[((src.value + c) & 63) as usize].push(i);
                }
            }
        }
        let last = &self.arena[n - 1];
        if last.branch_target.is_some() || last.op == opc::JUMP {
            for i in (0..n - 1).rev() {
                push(n - 1, i, deps);
            }
        }
    }

    /// `bi_update_worklist`.
    fn update_worklist(&mut self, idx: usize) {
        for i in 0..self.count {
            if self.dependents[idx][i] {
                self.dep_counts[i] -= 1;
                if self.dep_counts[i] == 0 {
                    self.worklist[i] = true;
                }
            }
        }
    }

    fn push(&mut self, i: Instr) -> usize {
        self.arena.push(i);
        self.arena.len() - 1
    }

    /// `bi_numerically_incompatible`.
    fn numerically_incompatible(&self, c: &ClauseState, i: &Instr) -> bool {
        let f = instr_ftz(self.float_controls, i);
        c.ftz != Ftz::None && f != Ftz::None && c.ftz != f
    }

    /// `bi_has_cross_passthrough_hazard`.
    fn has_cross_passthrough_hazard(&self, succ: &Slot, ins: &Instr) -> bool {
        if ins.dest.is_empty() {
            return false;
        }
        for p in succ.instrs() {
            let pins = &self.arena[p];
            for (s, src) in pins.src.iter().enumerate() {
                if is_word_equiv(ins.dest[0], *src) && !reads_temps(pins, s) {
                    return true;
                }
            }
        }
        false
    }

    /// `bi_instr_schedulable`.
    fn instr_schedulable(
        &self,
        ins: &Instr,
        c: &ClauseState,
        t: &mut TupleState,
        tuples: &[Slot; 8],
        live_after_temp: u64,
        fma: bool,
    ) -> bool {
        if (fma && !can_fma(ins)) || (!fma && !can_add(ins)) {
            return false;
        }
        if must_message(ins) && c.message {
            return false;
        }
        let info = ins.info();
        if info.last && !t.last {
            return false;
        }
        if must_not_last(ins) && t.last {
            return false;
        }
        if self.numerically_incompatible(c, ins) {
            note("flush-to-zero mode conflict");
            return false;
        }
        let hits =
            |reg: u32, nr: u32| c.accesses.iter().any(|idx| (0..nr).any(|d| is_equiv(Index::reg(reg + d), *idx)));
        if info.sr_write {
            for d in 0..ins.dest.len() {
                let nr = ins.count_write(d);
                if hits(ins.dest[d].value, nr) {
                    return false;
                }
            }
        }
        if info.sr_read && !ins.src[0].is_null() {
            let nr = ins.count_read(0);
            if hits(ins.src[0].value, nr) {
                return false;
            }
        }
        if !update_fau(c, t, ins, fma, false) {
            return false;
        }
        if let Some(a) = t.add {
            if !ins.dest.is_empty() && has_staging_passthrough_hazard(&ins.dest[0], &self.arena[a]) {
                note("staging passthrough hazard");
                return false;
            }
        }
        if let Some(p) = t.prev {
            if self.has_cross_passthrough_hazard(&tuples[p], ins) {
                note("cross-tuple passthrough hazard");
                return false;
            }
        }
        let total_writes = t.reg.nr_writes + write_count(ins, live_after_temp);
        if t.last && total_writes > 1 {
            return false;
        }
        let unique_new = (0..ins.src.len()).filter(|&s| tuple_is_new_src(ins, &t.reg, s)).count();
        let total_srcs = t.reg.nr_reads + unique_new;
        let can_spill_to_moves =
            t.add.is_none() && (nconstants(c) as i64) < 13 - (c.tuple_count as i64 + 2) && c.tuple_count < 7;
        if total_srcs > if can_spill_to_moves { 4 } else { 3 } {
            return false;
        }
        if total_srcs == 4 {
            note("a fourth read allowed (to be spilled)");
        }
        let mut succ_reads = 0;
        if !ins.dest.is_empty() {
            let t1 = match t.add {
                Some(a) if !self.arena[a].dest.is_empty() => self.arena[a].dest[0],
                _ => MESA_NULL,
            };
            succ_reads = count_succ_reads(&ins.dest[0], &t1, &t.prev_reads[..t.nr_prev_reads]);
        }
        // the successor must satisfy R + W <= 4
        total_writes as i32 <= 4 - succ_reads as i32
    }

    /// `bi_instr_cost`.
    fn instr_cost(ins: &Instr) -> i32 {
        let mut cost = 0;
        if can_fma(ins) && can_add(ins) {
            cost += 1;
        }
        if must_message(ins) {
            cost -= 1;
        }
        if ins.info().last {
            cost -= 2;
        }
        cost
    }

    /// `bi_choose_index`.
    fn choose_index(
        &self,
        c: &ClauseState,
        t: &mut TupleState,
        tuples: &[Slot; 8],
        live_after_temp: u64,
        fma: bool,
    ) -> Option<usize> {
        let mut best = None;
        let mut best_cost = i32::MAX;
        for i in 0..self.count {
            if !self.worklist[i] {
                continue;
            }
            let ins = &self.arena[i];
            if !self.instr_schedulable(ins, c, t, tuples, live_after_temp, fma) {
                continue;
            }
            let cost = Self::instr_cost(ins);
            if cost <= best_cost {
                best = Some(i);
                best_cost = cost;
            }
        }
        best
    }

    /// `bi_pop_instr`.
    fn pop_instr(&self, c: &mut ClauseState, t: &mut TupleState, ins: &Instr, live_after_temp: u64, fma: bool) {
        update_fau(c, t, ins, fma, true);
        c.accesses.extend_from_slice(&ins.src);
        c.accesses.extend_from_slice(&ins.dest);
        t.reg.nr_writes += write_count(ins, live_after_temp);
        for s in 0..ins.src.len() {
            if tuple_is_new_src(ins, &t.reg, s) {
                let n = t.reg.nr_reads;
                t.reg.reads[n] = ins.src[s];
                t.reg.nr_reads += 1;
            }
        }
        let f = instr_ftz(self.float_controls, ins);
        if f != Ftz::None {
            c.ftz = f;
        }
    }

    /// `bi_lower_cubeface`.
    fn lower_cubeface(&mut self, t: &mut TupleState) -> usize {
        note("lower CUBEFACE");
        let a = t.add.unwrap();
        let p = self.arena[a].clone();
        let cube1 = build(opc::CUBEFACE1, &[p.dest[0]], &[p.src[0], p.src[1], p.src[2]]);
        let id = self.push(cube1);
        let pi = &mut self.arena[a];
        set_opcode(pi, opc::CUBEFACE2);
        pi.dest[0] = pi.dest[1];
        pi.dest.truncate(1);
        pi.src[0] = p.dest[0];
        pi.src.truncate(1);
        id
    }

    /// `bi_lower_atom_c`, `bi_lower_atom_c1`, `bi_lower_atom_c_64`,
    /// `bi_lower_atom_c1_64`.
    fn lower_atom(&mut self, t: &mut TupleState, one: bool, wide: bool) -> usize {
        note("lower ATOM_RETURN");
        let a = t.add.unwrap();
        let p = self.arena[a].clone();
        let (ret, plain) = match (one, wide) {
            (false, false) => (opc::ATOM_C_RETURN_I32, opc::ATOM_C_I32),
            (true, false) => (opc::ATOM_C1_RETURN_I32, opc::ATOM_C1_I32),
            (false, true) => (opc::ATOM_C_RETURN_I64, opc::ATOM_C_I64),
            (true, true) => (opc::ATOM_C1_RETURN_I64, opc::ATOM_C1_I64),
        };
        let srcs: Vec<Index> = if one { vec![p.src[0], p.src[1]] } else { vec![p.src[1], p.src[2], p.src[0]] };
        let mut atom_c = build(ret, &[], &srcs);
        atom_c.set_mod(modifier::ATOM_OPC, None, p.mod_value(modifier::ATOM_OPC, None));
        if p.dest[0].is_null() {
            set_opcode(&mut atom_c, plain);
        }
        let id = self.push(atom_c);
        // bi_dontcare before arch 9: the FAU high word
        let cx_srcs = if one {
            [MESA_NULL, p.src[0], p.src[1], Index::passthrough(pass::FAU_HI)]
        } else {
            [p.src[0], p.src[1], p.src[2], p.src[0]]
        };
        let mut cx = build(opc::ATOM_CX, &[p.dest[0]], &cx_srcs);
        if let Some(k) = cx.info().imm_slot("sr_count") {
            cx.imms[k] = p.imm("sr_count");
        }
        let cx = self.push(cx);
        t.add = Some(cx);
        id
    }

    /// `bi_lower_seg_add`.
    fn lower_seg_add(&mut self, t: &mut TupleState) -> usize {
        note("lower SEG_ADD.i64");
        let a = t.add.unwrap();
        let p = self.arena[a].clone();
        let mut fma = build(opc::SEG_ADD, &[p.dest[0]], &[p.src[0]]);
        fma.set_mod(modifier::PRESERVE_NULL, None, p.mod_value(modifier::PRESERVE_NULL, None));
        fma.set_mod(modifier::SEG, None, p.mod_value(modifier::SEG, None));
        let id = self.push(fma);
        let pi = &mut self.arena[a];
        set_opcode(pi, opc::SEG_ADD);
        pi.src[0] = pi.src[1];
        pi.src.truncate(1);
        pi.dest[0].value += 1;
        id
    }

    /// `bi_lower_dtsel`.
    fn lower_dtsel(&mut self, t: &mut TupleState) -> usize {
        note("lower DTSEL_IMM");
        let a = t.add.unwrap();
        let tmp = Index::ssa(*self.next_ssa);
        *self.next_ssa += 1;
        let mut dtsel = build(opc::DTSEL_IMM, &[tmp], &[self.arena[a].src[0]]);
        dtsel.table = self.arena[a].table;
        let id = self.push(dtsel);
        self.arena[a].src[0] = tmp;
        id
    }

    /// `bi_take_instr`.
    #[allow(clippy::too_many_arguments)]
    fn take_instr(
        &mut self,
        c: &mut ClauseState,
        t: &mut TupleState,
        tuples: &[Slot; 8],
        live_after_temp: u64,
        fma: bool,
    ) -> Option<usize> {
        if let Some(a) = t.add {
            match self.arena[a].op {
                opc::CUBEFACE => return Some(self.lower_cubeface(t)),
                opc::ATOM_RETURN_I32 => return Some(self.lower_atom(t, false, false)),
                opc::ATOM1_RETURN_I32 => return Some(self.lower_atom(t, true, false)),
                opc::ATOM_RETURN_I64 => return Some(self.lower_atom(t, false, true)),
                opc::ATOM1_RETURN_I64 => return Some(self.lower_atom(t, true, true)),
                opc::SEG_ADD_I64 => return Some(self.lower_seg_add(t)),
                _ if self.arena[a].table != 0 => return Some(self.lower_dtsel(t)),
                _ => {}
            }
        }
        if !fma && t.nr_prev_reads > 3 {
            debug_assert_eq!(t.nr_prev_reads, 4);
            note("spill a fourth read to a move");
            let src = t.prev_reads[0];
            let mov = build(opc::MOV_I32, &[src], &[src]);
            self.pop_instr(c, t, &mov, live_after_temp, fma);
            return Some(self.push(mov));
        }
        let idx = self.choose_index(c, t, tuples, live_after_temp, fma)?;
        self.worklist[idx] = false;
        self.update_worklist(idx);
        let ins = self.arena[idx].clone();
        self.pop_instr(c, t, &ins, live_after_temp, fma);
        if ins.op == opc::IADD_U32 && fma {
            note("+IADD.u32 as *IADDC.i32");
            let iaddc = build(opc::IADDC_I32, &[ins.dest[0]], &[ins.src[0], ins.src[1], Index::imm(0)]);
            return Some(self.push(iaddc));
        } else if fma && can_replace_with_csel(&ins) {
            note("+MUX as *CSEL");
            let csel = csel_from_mux(&ins, false);
            return Some(self.push(csel));
        }
        Some(idx)
    }

    /// `bi_schedule_clause`.
    fn schedule_clause(&mut self, live: &mut u64) -> Option<Clause> {
        let mut cs = ClauseState::default();
        let mut cl = ClauseBuild {
            tuples: [Slot::default(); 8],
            tuple_count: 0,
            dependencies: 0,
            message: None,
            message_type: MessageType::None,
        };
        let mut tuple: Option<usize> = None;
        const MAX: usize = 8;
        let reg_state = RegState::default();
        let mut prev_reads = [MESA_NULL; 5];
        let mut nr_prev_reads = 0;
        let mut live_after_temp = *live;
        let mut live_next_tuple = live_after_temp;
        loop {
            let mut ts = TupleState {
                last: cl.tuple_count == 0,
                add: None,
                prev_reads,
                nr_prev_reads,
                prev: tuple,
                reg: reg_state,
                constant_count: 0,
                constants: [0; 2],
                pcrel_idx: !0,
            };
            let idx = MAX - cl.tuple_count - 1;
            tuple = Some(idx);
            if let Some(m) = cl.message {
                let m = &self.arena[m];
                if m.info().sr_read && !m.src[0].is_null() {
                    live_after_temp |= mask64(m.count_read(0), m.src[0].value);
                }
            }
            let tuples = cl.tuples;
            ts.add = self.take_instr(&mut cs, &mut ts, &tuples, live_after_temp, false);
            let f = self.take_instr(&mut cs, &mut ts, &tuples, live_after_temp, true);
            cl.tuples[idx].fma = f;
            cl.tuples[idx].add = ts.add;
            if let Some(a) = ts.add {
                *live = liveness_ins(*live, &self.arena[a]);
            }
            if let Some(f) = f {
                *live = liveness_ins(*live, &self.arena[f]);
            }
            live_after_temp = live_next_tuple;
            live_next_tuple = *live;
            if let Some(a) = ts.add {
                if must_message(&self.arena[a]) {
                    debug_assert!(!cs.message);
                    cs.message = true;
                    cl.message_type = message_type(&self.arena[a]);
                    cl.message = Some(a);
                    if !self.is_blend {
                        match self.arena[a].op {
                            opc::ATEST => {
                                note("ATEST waits for depth");
                                cl.dependencies |= 1 << SLOT_ELDEST_DEPTH
                            }
                            opc::LD_TILE => {
                                note("LD_TILE waits");
                                if cl.message_type == MessageType::ZStencil {
                                    cl.dependencies |= 1 << SLOT_ELDEST_DEPTH;
                                } else {
                                    cl.dependencies |= 1 << SLOT_ELDEST_COLOUR;
                                }
                            }
                            opc::ST_TILE => {
                                note("ST_TILE waits");
                                cl.dependencies |= 1 << SLOT_ELDEST_COLOUR
                            }
                            opc::BLEND => {
                                cl.dependencies |= 1 << SLOT_ELDEST_DEPTH;
                                cl.dependencies |= 1 << SLOT_ELDEST_COLOUR;
                            }
                            _ => {}
                        }
                    }
                }
            }
            cs.consts[idx] = get_const_state(&ts, &self.arena);
            if let Some(f) = f {
                if reads_zero(&self.arena[f]) {
                    rewrite_zero(&mut self.arena[f], true);
                }
            }
            if ts.constant_count == 0 {
                cl.tuples[idx].fau_idx = ts.fau();
                for i in cl.tuples[idx].instrs() {
                    rewrite_fau_to_pass(&mut self.arena[i]);
                }
            }
            if let (Some(f), Some(a)) = (f, ts.add) {
                if !self.arena[f].dest.is_empty() {
                    let d = self.arena[f].dest[0];
                    use_passthrough(Some(&mut self.arena[a]), d, pass::STAGE, false);
                }
            }
            let some = (0..self.count).find(|&i| self.worklist[i]);
            let not_last = some.is_some_and(|i| must_not_last(&self.arena[i]));
            let insert_empty = ts.last && not_last;
            if insert_empty && f.is_none() && ts.add.is_none() {
                note("empty last tuple");
            }
            if !(f.is_some() || ts.add.is_some() || insert_empty) {
                break;
            }
            cl.tuple_count += 1;
            if !space_for_more_constants(&cs) {
                note("clause ends for its constants");
                break;
            }
            prev_reads = ts.reg.reads;
            nr_prev_reads = ts.reg.nr_reads;
            cs.tuple_count += 1;
            if cl.tuple_count >= 8 {
                note("8-tuple clause");
                break;
            }
        }
        if cl.tuple_count == 0 {
            return None;
        }
        let tc = cl.tuple_count;
        for i in MAX - tc..MAX {
            let st = &mut cs.consts[i];
            if st.constant_count == 0 || st.constants[0] != 0 || st.constants[1] != 0 || st.pcrel {
                continue;
            }
            for k in cl.tuples[i].instrs() {
                rewrite_zero(&mut self.arena[k], false);
            }
            note("tuple reading only #0 through the FAU");
            st.constant_count = 0;
        }
        let mut pairs = [0u64; 8];
        let mut pcrel_idx = !0u32;
        let n = merge_pairs(&mut cs.consts, &mut pairs, &mut pcrel_idx);
        let words = merge_singles(&mut cs.consts, &mut pairs, n, &mut pcrel_idx);
        let words = apply_constant_modifiers(&mut cs.consts, &mut pairs, &mut pcrel_idx, tc, words);
        for i in MAX - tc..MAX {
            if cs.consts[i].constant_count == 0 {
                continue;
            }
            let w = cs.consts[i].word_idx;
            let pair = pairs[w as usize];
            cl.tuples[i].fau_idx = constant_field(w) | (pair & 0xf) as u32;
            for k in cl.tuples[i].instrs() {
                rewrite_constants_to_pass(&mut self.arena[k], pair, w == pcrel_idx);
            }
        }
        let last = cl.tuples[MAX - 1].add;
        let next_clause_prefetch = last.is_none_or(|l| self.arena[l].op != opc::JUMP);
        let ftz = cs.ftz == Ftz::Enable;
        if ftz {
            note("flush-to-zero clause");
        }
        if !next_clause_prefetch {
            note("no prefetch after JUMP");
        }
        // move to the front, then the passthroughs between tuples, forwards
        let slots: Vec<Slot> = cl.tuples[MAX - tc..].to_vec();
        for t in 1..tc {
            let (prec, succ) = (slots[t - 1], slots[t]);
            let sr_read = succ.add.is_some_and(|a| self.arena[a].info().sr_read);
            for (p, sel) in [(prec.add, pass::PASS_ADD), (prec.fma, pass::PASS_FMA)] {
                let Some(p) = p else { continue };
                if self.arena[p].dest.is_empty() {
                    continue;
                }
                let d = self.arena[p].dest[0];
                if let Some(x) = succ.fma {
                    use_passthrough(Some(&mut self.arena[x]), d, sel, false);
                }
                if let Some(x) = succ.add {
                    use_passthrough(Some(&mut self.arena[x]), d, sel, sr_read);
                }
            }
        }
        let mut out = Clause::new();
        out.tuples = slots
            .iter()
            .map(|s| Tuple {
                fau_idx: s.fau_idx as u8,
                fma: s.fma.map(|i| self.arena[i].clone()),
                add: s.add.map(|i| self.arena[i].clone()),
            })
            .collect();
        out.flow_control = Flow::Nbtb;
        out.dependencies = cl.dependencies;
        out.message_type = cl.message_type;
        out.constant_count = words as u8;
        out.constants = pairs;
        out.pcrel_idx = (pcrel_idx != !0).then_some(pcrel_idx);
        out.next_clause_prefetch = next_clause_prefetch;
        out.ftz = ftz;
        Some(out)
    }
}

/// `bi_add_nop_for_atest`: before arch 7 a NOP clause waits for the
/// tilebuffer dependencies of the first clause.
fn add_nop_for_atest(s: &mut Shader) {
    if s.arch() >= 7 {
        return;
    }
    let Some(b) = s.blocks.iter().position(|b| !b.clauses.is_empty()) else { return };
    let deps = s.blocks[b].clauses[0].dependencies;
    if deps & ((1 << SLOT_ELDEST_DEPTH) | (1 << SLOT_ELDEST_COLOUR)) == 0 {
        return;
    }
    note("NOP clause for ATEST");
    let mut c = Clause::new();
    c.flow_control = Flow::Nbtb;
    c.next_clause_prefetch = true;
    c.tuples = vec![Tuple { fau_idx: 0, fma: Some(Instr::new(opc::NOP)), add: None }];
    s.blocks[b].clauses.insert(0, c);
}

/// `bi_schedule`: every block, then `bi_opt_dce_post_ra` and
/// `bi_add_nop_for_atest`.
pub fn schedule(s: &mut Shader) -> Result<(), String> {
    if s.blocks.len() > 1 {
        note("several blocks");
    }
    let (_, live_out) = postra_liveness(s);
    let is_blend = s.is_blend;
    // `bi_temp` for the DTSEL lowering
    let mut next_ssa = s.ssa_alloc;
    for (b, &block_live_out) in live_out.iter().enumerate().take(s.blocks.len()) {
        let instrs = core::mem::take(&mut s.blocks[b].instrs);
        if instrs.is_empty() {
            continue;
        }
        let n = instrs.len();
        let mut st = Sched {
            arena: instrs,
            count: n,
            worklist: vec![false; n],
            dep_counts: vec![0; n],
            dependents: vec![vec![false; n]; n],
            float_controls: s.float_controls,
            is_blend,
            next_ssa: &mut next_ssa,
        };
        st.create_dependency_graph();
        for i in 0..n {
            st.worklist[i] = st.dep_counts[i] == 0;
        }
        let mut live = block_live_out;
        let mut clauses = Vec::new();
        while let Some(c) = st.schedule_clause(&mut live) {
            clauses.push(c);
        }
        // list_add: each clause goes in front of the ones after it
        clauses.reverse();
        if let Some(i) = st.worklist.iter().position(|w| *w) {
            return Err(format!(
                "block{}: {} failed to schedule",
                s.blocks[b].index,
                crate::print::instr(&st.arena[i]).trim()
            ));
        }
        let blk = &mut s.blocks[b];
        blk.clauses = clauses;
        blk.scheduled = true;
        if reconverge_branches(s, &s.blocks[b]) {
            if let Some(c) = s.blocks[b].clauses.last_mut() {
                note("reconverging last clause");
                c.flow_control = Flow::NbtbUnconditional;
            }
        }
    }
    s.ssa_alloc = next_ssa;
    dce_post_ra(s);
    add_nop_for_atest(s);
    Ok(())
}
