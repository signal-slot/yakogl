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
//! An ADD op that reads staging registers has its staging register as
//! source 0, the encoded sources after it (bi_pack.c `bi_pack_tuple`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use yakogl_mali_bifrost_isa::clause::{self, Instruction, Src};
use yakogl_mali_bifrost_isa::{Unit, OPS as ISA_OPS};

use crate::{Index, IndexType, Instr, Shader, MODIFIERS};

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

/// `pick_from_bucket` for each bucket: the domain of a swizzle modifier.
fn swizzle_domain(buckets: &[&[&str]], opts: &[&'static str]) -> Vec<Option<&'static str>> {
    buckets.iter().map(|b| opts.iter().copied().find(|o| b.contains(o))).collect()
}

/// bi_packer.c.py `map_modifier`: the encoding's option for the IR value
/// `v` of a modifier whose IR options are `domain` and encoded options
/// `target`.
fn map_modifier(v: usize, domain: &[Option<&str>], target: &[&str]) -> Option<u8> {
    let none = |x: &str| x != "reserved";
    let t: Vec<Option<&str>> = target.iter().map(|x| Some(*x).filter(|x| none(x))).collect();
    let d: Vec<Option<&str>> = domain.iter().map(|x| x.filter(|x| none(x))).collect();
    let last = t.iter().rposition(|x| x.is_some())?;
    let trimmed = &t[..=last];
    if d.len() >= trimmed.len() && trimmed == &d[..trimmed.len()] {
        // the identity, on the left subset
        return Some(v as u8);
    }
    let name = d.get(v).copied().flatten()?;
    target.iter().position(|x| *x == name).map(|i| i as u8)
}

fn modifier_id(name: &str) -> Option<u8> {
    MODIFIERS.iter().position(|m| m.name == name).map(|i| i as u8)
}

/// The packer's op of a BIR instruction on a unit (`bi_pack_fma`,
/// `bi_pack_add`: the generated packer has the ops ISA.xml does not mark
/// unused).
fn isa_op(ins: &Instr, unit: Unit) -> Result<u16, String> {
    let name = ins.info().name;
    ISA_OPS
        .iter()
        .position(|o| o.name == name && o.unit == unit && !o.unused)
        .map(|i| i as u16)
        .ok_or_else(|| format!("Cannot pack instruction as {unit:?}: {name}"))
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
    for (k, m) in isa.mods.iter().enumerate() {
        let (raw, arg) = match m.name.as_bytes().last() {
            Some(c @ b'0'..=b'3') => (&m.name[..m.name.len() - 1], Some(c - b'0')),
            _ => (m.name, None),
        };
        let a = arg.unwrap_or(0) as usize;
        let value = if SWIZZLE_MODS.contains(&raw) {
            let d = swizzle_domain(&SRC_SWIZZLE_BUCKETS, m.opts);
            map_modifier(src(a).swizzle as usize, &d, m.opts)
        } else if raw == "lane_dest" {
            let d = swizzle_domain(&DST_SWIZZLE_BUCKETS, m.opts);
            map_modifier(ins.dest.first().unwrap_or(&none).swizzle as usize, &d, m.opts)
        } else {
            let base = if m.name == "bytes2" { "bytes" } else { raw };
            let id = modifier_id(base).ok_or_else(|| format!("{}: no IR modifier {base}", isa.name))?;
            let domain: Vec<Option<&str>> = MODIFIERS[id as usize].opts.iter().map(|o| Some(*o)).collect();
            let v = match raw {
                "abs" | "sign" => src(a).abs as u8,
                "neg" | "not" => src(a).neg as u8,
                _ if m.name == "bytes2" => ins.mod_value(id, Some(2)),
                _ => ins.mod_value(id, arg),
            };
            map_modifier(v as usize, &domain, m.opts)
        };
        out.mods[k] = value.ok_or_else(|| format!("{}: {} has no encoding of the IR's value", isa.name, m.name))?;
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
