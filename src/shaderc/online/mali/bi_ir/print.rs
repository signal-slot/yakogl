// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019 Connor Abbott, Lyude Paul, Ryan Houdek
// SPDX-FileCopyrightText: 2019-2020 Collabora, Ltd.
// SPDX-FileCopyrightText: 2026 Arm Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_print.c (print_tuple,
//    print_clause, print_scoreboard, print_block, bi_print_shader)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_print_common.c
//    (bi_flow_control_name)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_printer.c.py (bi_print_index,
//    bi_print_instr_impl and the modifier names it generates)
// Upstream-Copyright: Copyright (C) 2019 Connor Abbott,
//    Copyright (C) 2019 Lyude Paul,
//    Copyright (C) 2019 Ryan Houdek,
//    Copyright (C) 2019-2020 Collabora, Ltd.,
//    Copyright (C) 2026 Arm Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Mesa's text of a BIR program (`bi_print_shader`), byte for byte. Mesa
//! writes no debug information comment here: the reference prints have
//! none (BIFROST_MESA_DEBUG without `debuginfo`).
//!
//! Where Mesa reaches `UNREACHABLE` (a reserved modifier value, an unknown
//! FAU entry) the printer writes `?`, which no print of Mesa's has.

use alloc::string::String;
use core::fmt::Write;

use crate::{fau, pass, Block, Clause, Flow, Index, IndexType, Instr, Scoreboard, Shader, MODIFIERS, NUM_SLOTS};

/// bi_print_common.c `bi_flow_control_name`.
pub const fn flow_name(f: Flow) -> &'static str {
    match f {
        Flow::End => "eos",
        Flow::NbtbPc => "nbb br_pc",
        Flow::NbtbUnconditional => "nbb r_uncond",
        Flow::Nbtb => "nbb",
        Flow::BtbUnconditional => "bb r_uncond",
        Flow::BtbNone => "bb",
        Flow::WeUnconditional => "we r_uncond",
        Flow::We => "we",
    }
}

/// The printed name of a modifier's value (bi_printer.c.py
/// `bi_<mod>_as_str`): empty for `none`, `.option` otherwise; `None` for a
/// reserved or out-of-range value.
pub fn mod_str(modifier: u8, value: u8) -> Option<String> {
    let m = &MODIFIERS[modifier as usize];
    let o = *m.opts.get(value as usize)?;
    match o {
        "reserved" => None,
        "none" => Some(String::new()),
        o => {
            let mut s = String::from(".");
            s.push_str(&o.to_lowercase());
            Some(s)
        }
    }
}

/// One modifier as `print_modifiers` / `print_source_modifiers` write it:
/// a flag modifier prints `.name` when set (`name` is the modifier's, or for
/// `bytes2` `bytes`), any other its value's name.
fn write_mod(out: &mut String, modifier: u8, value: u8) {
    let m = &MODIFIERS[modifier as usize];
    if m.is_flag() {
        if value != 0 {
            out.push('.');
            out.push_str(m.name);
        }
    } else {
        out.push_str(&mod_str(modifier, value).unwrap_or_else(|| "?".into()));
    }
}

/// bi_printer.c.py `bi_print_index`.
pub fn write_index(out: &mut String, index: &Index, nr_regs: u32) {
    match index.ty {
        IndexType::Null => out.push('_'),
        IndexType::Constant => {
            let _ = write!(out, "#0x{:x}", index.value);
        }
        IndexType::Fau if index.memory => {
            let _ = write!(out, "m{}", index.value);
        }
        IndexType::Fau if index.value >= fau::UNIFORM => {
            let _ = write!(out, "u{}", index.value & !fau::UNIFORM);
        }
        IndexType::Fau => out.push_str(fau::NAMES.get(index.value as usize).copied().unwrap_or("?")),
        IndexType::Pass => out.push_str(pass::NAMES.get(index.value as usize).copied().unwrap_or("?")),
        IndexType::Register => {
            for i in 0..nr_regs {
                if i > 0 {
                    out.push(':');
                }
                let _ = write!(out, "{}{}", if index.memory { "m" } else { "r" }, index.value + i);
            }
        }
        IndexType::Normal => {
            let _ = write!(out, "%{}{}", if index.memory { "m" } else { "" }, index.value);
        }
    }
    if index.discard || index.kill_ssa {
        out.push('^');
    }
    if index.offset != 0 {
        let _ = write!(out, "[{}]", index.offset);
    }
    if index.abs {
        out.push_str(".abs");
    }
    if index.neg {
        out.push_str(".neg");
    }
    out.push_str(index.swizzle.as_str());
}

/// One instruction's line (bi_printer.c.py `bi_print_instr_impl`), with its
/// newline.
pub fn write_instr(out: &mut String, ins: &Instr) {
    let info = ins.info();
    // the widths of the SSA destinations, SPLIT's once
    let mut widths = String::new();
    for (d, idx) in ins.dest.iter().enumerate() {
        if !idx.is_ssa() || (ins.op == crate::opc::SPLIT_I32 && d > 0) {
            continue;
        }
        if !widths.is_empty() {
            widths.push(',');
        }
        let n = ins.count_write(d);
        if n > 1 {
            let _ = write!(widths, "32x{n}");
        } else if n == 1 {
            widths.push_str("32");
        }
    }
    out.push_str(&widths);
    if widths.len() >= 8 {
        out.push(' ');
    } else {
        for _ in widths.len()..8 {
            out.push(' ');
        }
    }
    for (d, idx) in ins.dest.iter().enumerate() {
        if d > 0 {
            out.push_str(", ");
        }
        write_index(out, idx, ins.count_write(d));
    }
    if !ins.dest.is_empty() {
        out.push_str(" = ");
    }
    out.push_str(info.name);
    if ins.table != 0 {
        let _ = write!(out, ".table{}", ins.table);
    }
    if ins.flow != 0 {
        let _ = write!(out, ".flow{}", ins.flow);
    }
    if ins.op == crate::opc::COLLECT_I32 || ins.op == crate::opc::PHI {
        for (s, idx) in ins.src.iter().enumerate() {
            out.push_str(if s > 0 { ", " } else { " " });
            write_index(out, idx, ins.count_read(s));
        }
    }
    for m in info.mods.iter().filter(|m| m.src.is_none()) {
        write_mod(out, m.modifier, ins.mod_value(m.modifier, None));
    }
    out.push(' ');
    for s in 0..info.srcs as usize {
        if s > 0 {
            out.push_str(", ");
        }
        write_index(out, ins.src.get(s).unwrap_or(&Index::NULL), ins.count_read(s));
        for m in info.mods.iter().filter(|m| m.src == Some(s as u8)) {
            write_mod(out, m.modifier, ins.mod_value(m.modifier, m.src));
        }
    }
    for (k, name) in info.imms.iter().enumerate() {
        let _ = write!(out, ", {}:{}", name, ins.imms[k]);
    }
    if let Some(t) = ins.branch_target {
        let _ = write!(out, " -> block{t}");
    }
    out.push('\n');
}

/// bi_print.c `print_tuple` / `print_clause`.
pub fn write_clause(out: &mut String, c: &Clause) {
    let _ = write!(out, "id({})", c.scoreboard_id);
    if c.dependencies != 0 {
        out.push_str(" wait(");
        for i in 0..8 {
            if c.dependencies & (1 << i) != 0 {
                let _ = write!(out, "{i} ");
            }
        }
        out.push(')');
    }
    let _ = write!(out, " {}", flow_name(c.flow_control));
    if !c.next_clause_prefetch {
        out.push_str(" no_prefetch");
    }
    if c.staging_barrier {
        out.push_str(" osrb");
    }
    if c.td {
        out.push_str(" td");
    }
    if let Some(p) = c.pcrel_idx {
        let _ = write!(out, " pcrel({p})");
    }
    out.push('\n');
    for t in &c.tuples {
        for (i, ins) in [&t.fma, &t.add].into_iter().enumerate() {
            out.push_str(if i == 0 { "\t* " } else { "\t+ " });
            match ins {
                Some(ins) => write_instr(out, ins),
                None => out.push_str("NOP\n"),
            }
        }
    }
    if c.constant_count != 0 {
        for k in &c.constants[..c.constant_count as usize] {
            let _ = write!(out, "{k:x} ");
        }
        if c.branch_constant {
            out.push('*');
        }
        out.push('\n');
    }
    out.push('\n');
}

/// bi_print.c `print_scoreboard`.
pub fn write_scoreboard(out: &mut String, s: &Scoreboard) {
    for i in 0..NUM_SLOTS {
        for (name, mask) in [("reads", s.read[i]), ("writes", s.write[i])] {
            if mask == 0 {
                continue;
            }
            let _ = write!(out, "slot {i} {name}:");
            for r in 0..64 {
                if mask & (1 << r) != 0 {
                    let _ = write!(out, " r{r}");
                }
            }
            out.push('\n');
        }
    }
}

/// bi_print.c `print_block`.
pub fn write_block(out: &mut String, b: &Block) {
    if b.scheduled {
        write_scoreboard(out, &b.scoreboard_in);
        out.push('\n');
    }
    let _ = writeln!(out, "block{} {{", b.index);
    if b.scheduled {
        for c in &b.clauses {
            write_clause(out, c);
        }
    } else {
        for i in &b.instrs {
            write_instr(out, i);
        }
    }
    out.push('}');
    if let Some(s0) = b.successors[0] {
        out.push_str(" -> ");
        let _ = write!(out, "block{s0} ");
        if let Some(s1) = b.successors[1] {
            let _ = write!(out, "block{s1} ");
        }
    }
    if !b.predecessors.is_empty() {
        out.push_str(" from");
        for p in &b.predecessors {
            let _ = write!(out, " block{p}");
        }
    }
    if b.scheduled {
        out.push('\n');
        write_scoreboard(out, &b.scoreboard_out);
    }
    out.push_str("\n\n");
}

/// bi_print.c `bi_print_shader`.
pub fn shader(s: &Shader) -> String {
    let mut out = String::new();
    for b in &s.blocks {
        write_block(&mut out, b);
    }
    out
}

/// One instruction's line as `bi_print_instr` writes it.
pub fn instr(i: &Instr) -> String {
    let mut out = String::new();
    write_instr(&mut out, i);
    out
}
