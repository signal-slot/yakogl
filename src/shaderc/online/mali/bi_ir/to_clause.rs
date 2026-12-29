// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_packer.c.py (pack_modifier,
//    map_modifier, SRC_SWIZZLE_BUCKETS, DST_SWIZZLE_BUCKETS, pick_from_bucket: an IR
//    instruction's modifiers as the encoding's)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost/bi_pack.c (bi_get_src_new,
//    bi_pack_tuple: which IR source is which encoded source, the staging register;
//    bi_lower_texc_dual)
// Upstream-Copyright: Copyright (C) 2020 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! A scheduled Bifrost program as the clause packer's input
//! (yakogl-mali-bifrost-isa `clause::Shader`): what Mesa's `bi_pack.c` and
//! its generated `bi_packer.c` read of the BIR, so that packing the result
//! writes Mesa's bytes.
//!
//! Each instruction becomes the table's op of its name on its slot's unit,
//! each of the op's modifiers taken from the BIR as `bi_packer.c.py`'s
//! `pack_modifier` takes it: the source swizzles (lane, lanes, replicate,
//! swz, widen, swap) from the source's `bi_index` swizzle through the
//! swizzle buckets, `lane_dest` from the destination's, abs and sign from
//! the source's abs, neg and not from its neg, any other from the
//! instruction's modifier of the same name, mapped by option name
//! (`map_modifier`, which keeps the value where the option lists agree).
//! Names decide only while this crate is compiled: the tables of what goes
//! where are constants ([`TABLES`]), as they are in Mesa's generated packer.
//! An ADD op that reads staging registers has its staging register as
//! source 0, the encoded sources after it (bi_pack.c `bi_pack_tuple`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use yakogl_mali_bifrost_isa::clause::{self, Instruction, Src};
use yakogl_mali_bifrost_isa::{Mod, Unit, OPS as ISA_OPS};

use crate::{Index, IndexType, Instr, Shader, MODIFIERS, NUM_OPCODES, OPS};

/// bi_packer.c.py `SRC_SWIZZLE_BUCKETS`, by `enum bi_swizzle` value.
const SRC_SWIZZLE_BUCKETS: [&[&str]; 22] = [
    &["h00", "h0", "b0101"],
    &["h01", "none", "b0123"],
    &["h10", "b2301"],
    &["h11", "h1", "b2323"],
    &["b0000", "b00", "b0"],
    &["b1111", "b11", "b1"],
    &["b2222", "b22", "b2"],
    &["b3333", "b33", "b3"],
    &["b0011", "b01"],
    &["b2233", "b23"],
    &["b1032"],
    &["b3210"],
    &["b0022", "b02"],
    &["b1100", "b10"],
    &["b2200", "b20"],
    &["b3300", "b30"],
    &["b2211", "b21"],
    &["b3311", "b31"],
    &["b1122", "b12"],
    &["b3322", "b32"],
    &["b0033", "b03"],
    &["b1133", "b13"],
];

/// bi_packer.c.py `DST_SWIZZLE_BUCKETS`.
const DST_SWIZZLE_BUCKETS: [&[&str]; 8] = [&["h0"], &["none", "w0"], &[], &["h1"], &["b0"], &["b1"], &["b2"], &["b3"]];

const SWIZZLE_MODS: [&str; 6] = ["lane", "lanes", "replicate", "swz", "widen", "swap"];

/// The most values of a modifier's IR enum.
const MOST_VALUES: usize = 32;
/// In a map: the value has no encoding.
const NO: u8 = u8::MAX;
/// The modifiers of all the packer's ops.
const MODS: usize = {
    let (mut n, mut o) = (0, 0);
    while o < ISA_OPS.len() {
        n += ISA_OPS[o].mods.len();
        o += 1;
    }
    n
};
/// Room for the maps that differ (the build of [`TABLES`] says when it is
/// too small).
const MAPS: usize = 64;

/// Where a modifier's IR value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Take {
    /// The swizzle of this source, of the destination.
    Swizzle(u8),
    DestSwizzle,
    /// This source's abs, its neg.
    Abs(u8),
    Neg(u8),
    /// The instruction's modifier, of a source or its own.
    Mod(u8, Option<u8>),
    /// The IR has no modifier of the name.
    Unknown,
}

/// One modifier of an op: its IR value's place, and its map in
/// [`Tables::maps`] to the encoding's.
#[derive(Clone, Copy)]
struct ModPlan {
    take: Take,
    map: u8,
}

/// What `bi_packer.c.py` works out by name when Mesa is built, made when
/// this crate is.
struct Tables {
    /// The packer's op of each BIR op on FMA, on ADD (`bi_pack_fma`,
    /// `bi_pack_add`: the generated packer has the ops ISA.xml does not mark
    /// unused), or `u16::MAX`.
    ops: [[u16; 2]; NUM_OPCODES],
    /// The first of each packer op's modifiers in `mods`.
    first: [u16; ISA_OPS.len()],
    mods: [ModPlan; MODS],
    /// The encoding's value of each IR value, or [`NO`].
    maps: [[u8; MOST_VALUES]; MAPS],
}

static TABLES: Tables = tables();

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The first of `list` that is `x`.
const fn find(list: &[&str], x: &str) -> Option<usize> {
    let mut i = 0;
    while i < list.len() {
        if same(list[i], x) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// bi_packer.c.py `pick_from_bucket`: the option of `opts` a swizzle's
/// bucket has.
const fn pick<'o>(bucket: &[&str], opts: &'o [&'o str]) -> Option<&'o str> {
    let mut i = 0;
    while i < opts.len() {
        if find(bucket, opts[i]).is_some() {
            return Some(opts[i]);
        }
        i += 1;
    }
    None
}

/// The options of a modifier's IR enum.
#[derive(Clone, Copy)]
enum Domain {
    /// The swizzles' (`buckets`).
    Buckets(&'static [&'static [&'static str]]),
    Options(&'static [&'static str]),
}

impl Domain {
    const fn len(self) -> usize {
        match self {
            Domain::Buckets(b) => b.len(),
            Domain::Options(o) => o.len(),
        }
    }

    /// The option of the value `v`, none for a reserved one.
    const fn name(self, v: usize, target: &'static [&'static str]) -> Option<&'static str> {
        let name = match self {
            Domain::Buckets(b) => pick(b[v], target),
            Domain::Options(o) => Some(o[v]),
        };
        match name {
            Some(n) if same(n, "reserved") => None,
            n => n,
        }
    }
}

/// bi_packer.c.py `map_modifier`: the encoding's option, among `target`,
/// for each IR value of a modifier whose IR options are `domain`.
const fn map_modifier(domain: Domain, target: &'static [&'static str]) -> [u8; MOST_VALUES] {
    assert!(domain.len() <= MOST_VALUES);
    let mut map = [NO; MOST_VALUES];
    let mut len = target.len();
    while len > 0 && same(target[len - 1], "reserved") {
        len -= 1;
    }
    if len == 0 {
        return map;
    }
    let mut identity = domain.len() >= len;
    let mut v = 0;
    while identity && v < len {
        identity = match domain.name(v, target) {
            Some(n) => same(n, target[v]),
            None => same(target[v], "reserved"),
        };
        v += 1;
    }
    let mut v = 0;
    while v < MOST_VALUES {
        if identity {
            // on the left subset
            map[v] = v as u8;
        } else if v < domain.len() {
            if let Some(n) = domain.name(v, target) {
                if let Some(i) = find(target, n) {
                    map[v] = i as u8;
                }
            }
        }
        v += 1;
    }
    map
}

/// The place of the modifier `m` in the IR, and its map (bi_packer.c.py
/// `pack_modifier`).
const fn plan(m: &'static Mod) -> (Take, [u8; MOST_VALUES]) {
    let name = m.name.as_bytes();
    let (raw, arg) = match name[name.len() - 1] {
        c @ b'0'..=b'3' => (name.split_at(name.len() - 1).0, Some(c - b'0')),
        _ => (name, None),
    };
    let Ok(raw) = core::str::from_utf8(raw) else { panic!("a modifier's name") };
    let source = match arg {
        Some(a) => a,
        None => 0,
    };
    if find(&SWIZZLE_MODS, raw).is_some() {
        return (Take::Swizzle(source), map_modifier(Domain::Buckets(&SRC_SWIZZLE_BUCKETS), m.opts));
    }
    if same(raw, "lane_dest") {
        return (Take::DestSwizzle, map_modifier(Domain::Buckets(&DST_SWIZZLE_BUCKETS), m.opts));
    }
    // `bytes2` is source 2's `bytes`
    let mut id = 0;
    while id < MODIFIERS.len() && !same(MODIFIERS[id].name, raw) {
        id += 1;
    }
    if id == MODIFIERS.len() {
        return (Take::Unknown, [NO; MOST_VALUES]);
    }
    let take = if same(raw, "abs") || same(raw, "sign") {
        Take::Abs(source)
    } else if same(raw, "neg") || same(raw, "not") {
        Take::Neg(source)
    } else {
        Take::Mod(id as u8, arg)
    };
    (take, map_modifier(Domain::Options(MODIFIERS[id].opts), m.opts))
}

const fn tables() -> Tables {
    let mut t = Tables {
        ops: [[u16::MAX; 2]; NUM_OPCODES],
        first: [0; ISA_OPS.len()],
        mods: [ModPlan { take: Take::Unknown, map: 0 }; MODS],
        maps: [[NO; MOST_VALUES]; MAPS],
    };
    let mut b = 0;
    while b < NUM_OPCODES {
        // from the end: the first of a name stays
        let mut o = ISA_OPS.len();
        while o > 0 {
            o -= 1;
            let isa = &ISA_OPS[o];
            if !isa.unused && same(isa.name, OPS[b].name) {
                t.ops[b][isa.unit as usize] = o as u16;
            }
        }
        b += 1;
    }
    let (mut o, mut at, mut maps) = (0, 0, 0);
    while o < ISA_OPS.len() {
        t.first[o] = at as u16;
        let mut k = 0;
        while k < ISA_OPS[o].mods.len() {
            let (take, map) = plan(&ISA_OPS[o].mods[k]);
            let mut m = 0;
            while m < maps && !same_map(&t.maps[m], &map) {
                m += 1;
            }
            if m == maps {
                t.maps[m] = map;
                maps += 1;
            }
            t.mods[at] = ModPlan { take, map: m as u8 };
            at += 1;
            k += 1;
        }
        o += 1;
    }
    t
}

const fn same_map(a: &[u8; MOST_VALUES], b: &[u8; MOST_VALUES]) -> bool {
    let mut i = 0;
    while i < MOST_VALUES {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The packer's op of a BIR instruction on a unit.
fn isa_op(ins: &Instr, unit: Unit) -> Result<u16, String> {
    match TABLES.ops[ins.op as usize][unit as usize] {
        u16::MAX => Err(format!("Cannot pack instruction as {unit:?}: {}", ins.info().name)),
        op => Ok(op),
    }
}

fn src_of(idx: &Index) -> Result<Src, String> {
    // bi_pack.c bi_get_src_new: a register through a port, a passthrough
    // as its selector, anything else as the stage selector
    Ok(match idx.ty {
        IndexType::Register => Src::Reg(u8::try_from(idx.value).map_err(|_| "register past r255")?),
        IndexType::Pass => match idx.value {
            0..=2 => return Err(format!("passthrough of port {}", idx.value)),
            v => Src::from_selector(v as u8).ok_or("bad passthrough")?,
        },
        _ => Src::Stage,
    })
}

/// One instruction as the packer's.
pub fn instruction(ins: &Instr, unit: Unit) -> Result<Instruction, String> {
    // bi_pack.c bi_lower_texc_dual: in hardware, TEXC with one destination
    let lowered;
    let ins = if ins.op == crate::opc::TEXC_DUAL {
        let mut i = ins.clone();
        crate::bir::set_opcode(&mut i, crate::opc::TEXC);
        i.dest.truncate(1);
        lowered = i;
        &lowered
    } else {
        ins
    };
    let op = isa_op(ins, unit)?;
    let isa = &ISA_OPS[op as usize];
    let mut out = Instruction::new(op);
    let none = Index::NULL;
    let src = |s: usize| ins.src.get(s).unwrap_or(&none);
    let plans = &TABLES.mods[usize::from(TABLES.first[op as usize])..];
    for (k, (m, plan)) in isa.mods.iter().zip(plans).enumerate() {
        let v = match plan.take {
            Take::Swizzle(s) => src(s as usize).swizzle as u8,
            Take::DestSwizzle => ins.dest.first().unwrap_or(&none).swizzle as u8,
            Take::Abs(s) => src(s as usize).abs as u8,
            Take::Neg(s) => src(s as usize).neg as u8,
            Take::Mod(id, of) => ins.mod_value(id, of),
            Take::Unknown => return Err(format!("{}: no IR modifier {}", isa.name, m.name)),
        };
        out.mods[k] = match TABLES.maps[plan.map as usize].get(v as usize) {
            Some(&x) if x != NO => x,
            _ => return Err(format!("{}: {} has no encoding of the IR's value", isa.name, m.name)),
        };
    }
    for (k, imm) in isa.imms.iter().enumerate() {
        out.imms[k] = ins.imm(imm.name);
    }
    let sr_read = unit == Unit::Add && ins.info().sr_read;
    let off = sr_read as usize;
    for (s, o) in out.srcs.iter_mut().enumerate().take(isa.srcs.len()) {
        *o = src_of(src(s + off))?;
    }
    if sr_read {
        let s0 = src(0);
        out.staging = match s0.ty {
            IndexType::Null => None,
            IndexType::Register => Some(s0.value as u8),
            _ => return Err(format!("{}: staging source that is not a register", isa.name)),
        };
    }
    out.dest = match ins.dest.first() {
        Some(d) if d.ty == IndexType::Register => Some(d.value as u8),
        _ => None,
    };
    out.blend_target = ins.blend_target as u8;
    Ok(out)
}

/// A scheduled program as the packer's. A tuple's FAU index, a clause's
/// flush-to-zero and its constants past the count are the program's
/// ([`crate::Tuple::fau_idx`], [`crate::Clause::ftz`],
/// [`crate::Clause::constants`]); the message type is the one of the clause's
/// message instruction ([`Instr::message_type`]).
pub fn shader(s: &Shader) -> Result<clause::Shader, String> {
    let pos = |index: u32| s.block_position(index).ok_or_else(|| format!("no block{index}"));
    let mut out = clause::Shader::default();
    for b in &s.blocks {
        // an empty block is never marked scheduled (bi_schedule.c:2001-2004)
        if !b.scheduled && !b.instrs.is_empty() {
            return Err(format!("block{} is not scheduled", b.index));
        }
        let mut blk = clause::Block::default();
        for (k, succ) in b.successors.iter().enumerate() {
            if let Some(t) = succ {
                blk.successors[k] = Some(pos(*t)?);
            }
        }
        for c in &b.clauses {
            let mut tuples = Vec::new();
            let mut message = crate::MessageType::None;
            let mut target = None;
            for t in &c.tuples {
                let mut tp = clause::Tuple { fau_idx: t.fau_idx, ..Default::default() };
                for (ins, unit) in [(&t.fma, Unit::Fma), (&t.add, Unit::Add)] {
                    let Some(ins) = ins else { continue };
                    let x = instruction(ins, unit)?;
                    if ins.message_type() != crate::MessageType::None {
                        message = ins.message_type();
                    }
                    if let Some(bt) = ins.branch_target {
                        target = Some(pos(bt)?);
                    }
                    if unit == Unit::Fma {
                        tp.fma = Some(x);
                    } else {
                        tp.add = Some(x);
                    }
                }
                tuples.push(tp);
            }
            let mut cl = clause::Clause::new(tuples);
            cl.constants = c.constants;
            cl.constant_count = c.constant_count;
            cl.pcrel_idx = c.pcrel_idx.map(|p| p as u8);
            cl.branch_target = target;
            cl.scoreboard_id = c.scoreboard_id as u8;
            cl.dependencies = c.dependencies;
            cl.flow_control = c.flow_control;
            cl.next_clause_prefetch = c.next_clause_prefetch;
            cl.staging_barrier = c.staging_barrier;
            cl.message_type = message;
            cl.td = c.td;
            cl.ftz = c.ftz;
            blk.clauses.push(cl);
        }
        out.blocks.push(blk);
    }
    Ok(out)
}

/// What `bi_pack_clauses` (bifrost_compile.c:4244-4265) gives of a
/// scheduled program: its bytes, padded for the prefetcher unless empty, and
/// whether the first clause waits on slot 6 or 7 (`wait_6`, `wait_7` of the
/// shader info).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packed {
    pub code: Vec<u8>,
    pub wait_6: bool,
    pub wait_7: bool,
    /// Per `BLEND` a fragment shader's clause ends with and another clause
    /// follows: its render target and the byte offset of that next clause,
    /// where a blend shader returns (`bi_collect_blend_ret_addr`,
    /// `info.bifrost->blend[rt].return_offset`).
    pub blend_returns: Vec<(u8, usize)>,
}

/// [`shader`] packed by the clause packer for the program's GPU.
pub fn pack(s: &Shader) -> Result<Packed, String> {
    let input = shader(s)?;
    let mut code = Vec::new();
    let target = clause::Target::for_gpu_id(s.gpu_id, s.is_blend);
    let p = clause::pack_program(&input, &target, &mut code).map_err(|e| format!("{e:?}"))?;
    Ok(Packed { code, wait_6: p.wait_6, wait_7: p.wait_7, blend_returns: p.packed.blend_returns })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// bi_packer.c.py `pick_from_bucket` for each bucket.
    fn swizzle_domain(buckets: &[&[&str]], opts: &[&'static str]) -> Vec<Option<&'static str>> {
        buckets.iter().map(|b| opts.iter().copied().find(|o| b.contains(o))).collect()
    }

    /// bi_packer.c.py `map_modifier`, value by value.
    fn by_name(v: usize, domain: &[Option<&str>], target: &[&str]) -> Option<u8> {
        let real = |x: &&str| *x != "reserved";
        let t: Vec<Option<&str>> = target.iter().map(|x| Some(*x).filter(real)).collect();
        let d: Vec<Option<&str>> = domain.iter().map(|x| x.filter(real)).collect();
        let last = t.iter().rposition(|x| x.is_some())?;
        if d.get(..=last) == Some(&t[..=last]) {
            return Some(v as u8);
        }
        let name = d.get(v).copied().flatten()?;
        target.iter().position(|x| *x == name).map(|i| i as u8)
    }

    /// The tables of names answer as the names do: every BIR op on both
    /// units, and every modifier of every packer op at every value its IR
    /// enum has.
    #[test]
    fn the_tables_are_the_names() {
        for (b, op) in OPS.iter().enumerate() {
            for unit in [Unit::Fma, Unit::Add] {
                let named = ISA_OPS.iter().position(|o| o.name == op.name && o.unit == unit && !o.unused);
                assert_eq!(TABLES.ops[b][unit as usize], named.map_or(u16::MAX, |i| i as u16), "{unit:?} {}", op.name);
            }
        }
        let mut at = 0;
        for (o, isa) in ISA_OPS.iter().enumerate() {
            assert_eq!(usize::from(TABLES.first[o]), at, "{}", isa.name);
            for m in isa.mods {
                let ModPlan { take, map } = TABLES.mods[at];
                at += 1;
                let raw = m.name.trim_end_matches(['0', '1', '2', '3']);
                let arg = m.name.strip_prefix(raw).and_then(|d| d.parse::<u8>().ok());
                let of_ir = MODIFIERS.iter().position(|x| x.name == raw);
                let (want, domain) = match raw {
                    _ if SWIZZLE_MODS.contains(&raw) => {
                        (Take::Swizzle(arg.unwrap_or(0)), swizzle_domain(&SRC_SWIZZLE_BUCKETS, m.opts))
                    }
                    "lane_dest" => (Take::DestSwizzle, swizzle_domain(&DST_SWIZZLE_BUCKETS, m.opts)),
                    _ => {
                        let id = of_ir.unwrap_or_else(|| panic!("{}: no IR modifier {raw}", isa.name));
                        let take = match raw {
                            "abs" | "sign" => Take::Abs(arg.unwrap_or(0)),
                            "neg" | "not" => Take::Neg(arg.unwrap_or(0)),
                            _ => Take::Mod(id as u8, arg),
                        };
                        (take, MODIFIERS[id].opts.iter().map(|x| Some(*x)).collect())
                    }
                };
                assert_eq!(take, want, "{}: {}", isa.name, m.name);
                for (v, &option) in TABLES.maps[map as usize][..domain.len()].iter().enumerate() {
                    let got = Some(option).filter(|x| *x != NO);
                    assert_eq!(got, by_name(v, &domain, m.opts), "{}: {} at {v}", isa.name, m.name);
                }
            }
        }
        assert_eq!(at, MODS);
    }
}
