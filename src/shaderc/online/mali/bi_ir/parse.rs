// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A reader of Mesa's BIR text (what [`crate::print`] writes, and Mesa's
//! `bi_print_shader`): a print of a program back into a [`Shader`].
//!
//! The text is read the way the printer writes it, field by field; where
//! the printer joins fields without a separator (an op's name and its
//! modifiers, an operand and its modifiers) every reading that uses the
//! whole text is tried, in order, and the first is taken. A block is
//! scheduled (Bifrost after `bi_schedule`: it starts with its scoreboard and
//! holds clauses) or not; in a scheduled program a block without
//! instructions is not (`bi_schedule_block` returns before it marks it,
//! bifrost/bi_schedule.c:2001-2004), so each block says which it is.
//!
//! What the text does not say (lib.rs) is filled in so: a `^` is
//! `kill_ssa` on an SSA value and `discard` elsewhere; `m<n>` is a register
//! in memory; the widths before the destinations are not read (the
//! instruction's fields decide them, and the printer writes them again),
//! except that a `TEXC`'s first destination of 4 registers gives its
//! unprinted register format `f32`;
//! a tuple's FAU index, a clause's flush-to-zero and message type and the
//! constants past its count are zero and none; a register operand's count is checked to be consecutive
//! registers and otherwise not kept (the instruction's fields decide it).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{fau, opc, pass, Block, Clause, Flow, Index, IndexType, Instr, Scoreboard, Shader, Swizzle, Tuple};
use crate::{MODIFIERS, NUM_SLOTS, OPS};

/// Why a text does not read: the line (from 1) and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub what: String,
}

type R<T> = Result<T, String>;

/// `BI_REGISTER_FORMAT_F32`, the value of `register_format`'s `f32`.
const REGFMT_F32: u8 = 1;

/// The options a modifier prints as: (text, value), the longest text
/// first, so that a shorter option that is a prefix of a longer one is
/// tried last.
fn mod_forms(modifier: u8) -> Vec<(String, u8)> {
    let m = &MODIFIERS[modifier as usize];
    let mut out = Vec::new();
    if m.is_flag() {
        out.push((format!(".{}", m.name), 1));
        out.push((String::new(), 0));
    } else {
        for (v, o) in m.opts.iter().enumerate() {
            match *o {
                "reserved" => {}
                "none" => out.push((String::new(), v as u8)),
                o => out.push((format!(".{}", o.to_lowercase()), v as u8)),
            }
        }
    }
    out.sort_by_key(|f| core::cmp::Reverse(f.0.len()));
    out
}

/// Every way to read `text` as the modifiers `mods` printed one after the
/// other: each a value per modifier. `fixed` pins a modifier's value
/// (the `table` slot, which is the `.table<n>` field).
fn read_mods(text: &str, mods: &[u8], fixed: &[Option<u8>], out: &mut Vec<Vec<u8>>, acc: &mut Vec<u8>) {
    if acc.len() == mods.len() {
        if text.is_empty() {
            out.push(acc.clone());
        }
        return;
    }
    let k = acc.len();
    for (form, v) in mod_forms(mods[k]) {
        if fixed[k].is_some_and(|f| f != v) {
            continue;
        }
        if let Some(rest) = text.strip_prefix(form.as_str()) {
            acc.push(v);
            read_mods(rest, mods, fixed, out, acc);
            acc.pop();
        }
    }
}

fn number(s: &str) -> R<u32> {
    s.parse::<u32>().map_err(|_| format!("not a number: {s:?}"))
}

/// The base of an operand (`bi_print_index` up to its `^`): the index, the
/// count of registers it names (0 for any other kind), and the rest.
fn read_base(s: &str) -> R<(Index, u32, &str)> {
    if let Some(rest) = s.strip_prefix('_') {
        return Ok((Index::NULL, 0, rest));
    }
    if let Some(rest) = s.strip_prefix("#0x") {
        let n = rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len());
        let v = u32::from_str_radix(&rest[..n], 16).map_err(|_| format!("bad constant {s:?}"))?;
        return Ok((Index::imm(v), 0, &rest[n..]));
    }
    if let Some(rest) = s.strip_prefix('%') {
        let (memory, rest) = match rest.strip_prefix('m') {
            Some(r) => (true, r),
            None => (false, rest),
        };
        let n = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let mut i = Index::ssa(number(&rest[..n])?);
        i.memory = memory;
        return Ok((i, 0, &rest[n..]));
    }
    // a register (or registers), r<n>[:r<n+1>...], or m<n> in memory
    for (prefix, memory) in [("r", false), ("m", true)] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                let mut rest = rest;
                let mut regs = Vec::new();
                loop {
                    let n = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
                    regs.push(number(&rest[..n])?);
                    rest = &rest[n..];
                    match rest.strip_prefix(':').and_then(|r| r.strip_prefix(prefix)) {
                        Some(r) if r.starts_with(|c: char| c.is_ascii_digit()) => rest = r,
                        _ => break,
                    }
                }
                if regs.windows(2).any(|w| w[1] != w[0] + 1) {
                    return Err(format!("registers that do not follow each other: {s:?}"));
                }
                let mut i = Index::reg(regs[0]);
                i.memory = memory;
                return Ok((i, regs.len() as u32, rest));
            }
        }
    }
    if let Some(rest) = s.strip_prefix('u') {
        if rest.starts_with(|c: char| c.is_ascii_digit()) {
            let n = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            let v = number(&rest[..n])?;
            return Ok((Index::fau(v | fau::UNIFORM, false), 0, &rest[n..]));
        }
    }
    // the names, the longest first (t0 before t, blend_descriptor_1 is not
    // a prefix of another)
    let mut names: Vec<(&str, IndexType, u32)> = Vec::new();
    for (v, n) in pass::NAMES.iter().enumerate() {
        names.push((n, IndexType::Pass, v as u32));
    }
    for (v, n) in fau::NAMES.iter().enumerate() {
        names.push((n, IndexType::Fau, v as u32));
    }
    names.sort_by_key(|n| core::cmp::Reverse(n.0.len()));
    for (n, ty, v) in names {
        if let Some(rest) = s.strip_prefix(n) {
            let i = if ty == IndexType::Pass { Index::passthrough(v) } else { Index::fau(v, false) };
            return Ok((Index { offset: 0, ..i }, 0, rest));
        }
    }
    Err(format!("not an operand: {s:?}"))
}

/// The swizzles by their text, the longest first.
fn swizzle_forms() -> Vec<(&'static str, Swizzle)> {
    let mut v: Vec<(&'static str, Swizzle)> = Swizzle::ALL.iter().map(|s| (s.as_str(), *s)).collect();
    v.sort_by_key(|f| core::cmp::Reverse(f.0.len()));
    v
}

/// Every reading of an operand's text with its source modifiers `mods`:
/// (index, register count, modifier values).
fn read_operand(s: &str, mods: &[u8]) -> R<Vec<(Index, u32, Vec<u8>)>> {
    let (mut idx, nregs, mut rest) = read_base(s)?;
    if let Some(r) = rest.strip_prefix('^') {
        if idx.is_ssa() {
            idx.kill_ssa = true;
        } else {
            idx.discard = true;
        }
        rest = r;
    }
    if let Some(r) = rest.strip_prefix('[') {
        let end = r.find(']').ok_or_else(|| format!("no ] in {s:?}"))?;
        let o = number(&r[..end])?;
        if !(1..8).contains(&o) {
            return Err(format!("offset {o} in {s:?}"));
        }
        idx.offset = o as u8;
        rest = &r[end + 1..];
    }
    if let Some(r) = rest.strip_prefix(".abs") {
        idx.abs = true;
        rest = r;
    }
    if let Some(r) = rest.strip_prefix(".neg") {
        idx.neg = true;
        rest = r;
    }
    let mut out = Vec::new();
    for (form, swz) in swizzle_forms() {
        if let Some(r) = rest.strip_prefix(form) {
            let mut found = Vec::new();
            read_mods(r, mods, &alloc::vec![None; mods.len()], &mut found, &mut Vec::new());
            for vals in found {
                out.push((Index { swizzle: swz, ..idx }, nregs, vals));
            }
        }
    }
    if out.is_empty() {
        return Err(format!("no reading of the operand {s:?}"));
    }
    Ok(out)
}

/// One instruction line (as [`crate::print::write_instr`] writes it,
/// without its newline).
pub fn instr(line: &str) -> R<Instr> {
    // the destination widths, then the padding to 8 columns (or one space)
    let body = line.trim_start_matches(|c: char| c.is_ascii_digit() || c == 'x' || c == ',');
    let widths = &line[..line.len() - body.len()];
    let body = body.trim_start_matches(' ');
    let (dests, rest) = match body.find(" = ") {
        Some(p) => (Some(&body[..p]), &body[p + 3..]),
        None => (None, body),
    };
    let mut dest = Vec::new();
    // the first destination's register count, as its width (an SSA value)
    // or its register range shows it
    let mut dest0_regs = None;
    if let Some(d) = dests {
        for item in d.split(", ") {
            let r = read_operand(item, &[])?;
            if dest.is_empty() {
                dest0_regs = match r[0].0.ty {
                    IndexType::Register => Some(r[0].1),
                    IndexType::Normal => match widths.split(',').next() {
                        Some("32") => Some(1),
                        Some(w) => w.strip_prefix("32x").and_then(|n| n.parse().ok()),
                        None => None,
                    },
                    _ => None,
                };
            }
            dest.push(r[0].0);
        }
    }
    // the branch target is last
    let (rest, target) = match rest.rfind(" -> block") {
        Some(p) if rest[p + 9..].chars().all(|c| c.is_ascii_digit()) && p + 9 < rest.len() => {
            (&rest[..p], Some(number(&rest[p + 9..])?))
        }
        _ => (rest, None),
    };
    let sp = rest.find(' ').ok_or_else(|| format!("no space after the op: {rest:?}"))?;
    let (head, tail) = (&rest[..sp], &rest[sp + 1..]);
    let mut errors = Vec::new();
    // every op whose name starts the head, the longest first
    let mut cands: Vec<u16> = (0..OPS.len() as u16)
        .filter(|&o| {
            let n = OPS[o as usize].name;
            head.starts_with(n) && (head.len() == n.len() || head[n.len()..].starts_with('.'))
        })
        .collect();
    cands.sort_by(|a, b| OPS[*b as usize].name.len().cmp(&OPS[*a as usize].name.len()));
    for op in cands {
        match instr_as(op, &head[OPS[op as usize].name.len()..], tail, &dest, target) {
            Ok(mut i) => {
                // TEXC's register format is not printed; without sr_count_2
                // it decides the first destination's count (lib.rs)
                if (op == opc::TEXC || op == opc::TEXC_DUAL) && i.imm("sr_count_2") == 0 && dest0_regs == Some(4) {
                    i.register_format = REGFMT_F32;
                }
                // BLEND's render target is not printed; it is its
                // descriptor's: blend_target is the blend_pan's io location
                // - DATA0 (bifrost_compile.c:1694-1701), its descriptor
                // load_blend_descriptor_pan of base = the same target
                // (pan_nir_lower_fs_outputs.c:187-198), the FAU entry
                // BIR_FAU_BLEND_0 + base (bifrost_compile.c:1626-1631)
                if op == opc::BLEND {
                    if let Some(d) = i.src.get(2).filter(|d| d.ty == IndexType::Fau) {
                        if (fau::BLEND_0..fau::BLEND_0 + 8).contains(&d.value) {
                            i.blend_target = d.value - fau::BLEND_0;
                        }
                    }
                }
                return Ok(i);
            }
            Err(e) => errors.push(format!("{}: {e}", OPS[op as usize].name)),
        }
    }
    Err(if errors.is_empty() { format!("no op {head:?}") } else { errors.join("; ") })
}

fn instr_as(op: u16, suffix: &str, tail: &str, dest: &[Index], target: Option<u32>) -> R<Instr> {
    let info = &OPS[op as usize];
    let mut ins = Instr::new(op);
    ins.dest = dest.to_vec();
    ins.branch_target = target;
    let mut suffix = suffix;
    let mut tail = tail;
    // .table<n>, .flow<n>
    for (name, field) in [(".table", 0), (".flow", 1)] {
        if let Some(r) = suffix.strip_prefix(name) {
            let n = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
            if n > 0 {
                let v = number(&r[..n])?;
                if field == 0 {
                    ins.table = v;
                } else {
                    ins.flow = v as u8;
                }
                suffix = &r[n..];
            }
        }
    }
    // COLLECT and PHI print their sources before the modifiers (they have
    // none), then the space of the sources the switch prints (none)
    if op == opc::COLLECT_I32 || op == opc::PHI {
        if !suffix.is_empty() {
            return Err(format!("modifiers {suffix:?}"));
        }
        let t = tail.strip_suffix(' ').ok_or("no space after the sources")?;
        for item in t.split(", ") {
            let r = read_operand(item, &[])?;
            ins.src.push(r[0].0);
        }
        return Ok(ins);
    }
    let roots: Vec<usize> = (0..info.mods.len()).filter(|&k| info.mods[k].src.is_none()).collect();
    let mods: Vec<u8> = roots.iter().map(|&k| info.mods[k].modifier).collect();
    let fixed: Vec<Option<u8>> = roots.iter().map(|&k| info.mods[k].table.then_some(ins.table as u8)).collect();
    let mut found = Vec::new();
    read_mods(suffix, &mods, &fixed, &mut found, &mut Vec::new());
    let vals = found.into_iter().next().ok_or_else(|| format!("modifiers {suffix:?}"))?;
    for (j, &k) in roots.iter().enumerate() {
        if !info.mods[k].table {
            ins.mods[k] = vals[j];
        }
    }
    // the immediates, from the end
    for (k, name) in info.imms.iter().enumerate().rev() {
        let key = format!(", {name}:");
        let p = tail.rfind(key.as_str()).ok_or_else(|| format!("no immediate {name}"))?;
        ins.imms[k] = number(&tail[p + key.len()..])?;
        tail = &tail[..p];
    }
    let items: Vec<&str> = if info.srcs == 0 {
        if !tail.is_empty() {
            return Err(format!("sources {tail:?} of an op without"));
        }
        Vec::new()
    } else {
        tail.split(", ").collect()
    };
    if items.len() != info.srcs as usize {
        return Err(format!("{} sources, {} expected", items.len(), info.srcs));
    }
    for (s, item) in items.iter().enumerate() {
        let slots: Vec<usize> = (0..info.mods.len()).filter(|&k| info.mods[k].src == Some(s as u8)).collect();
        let mods: Vec<u8> = slots.iter().map(|&k| info.mods[k].modifier).collect();
        let r = read_operand(item, &mods)?;
        let (idx, _, vals) = &r[0];
        ins.src.push(*idx);
        for (j, &k) in slots.iter().enumerate() {
            ins.mods[k] = vals[j];
        }
    }
    // Mesa prints src_count sources whatever nr_srcs is; trailing null
    // sources are what the builder leaves of an op with fewer
    Ok(ins)
}

/// A line cursor.
struct Lines<'a> {
    lines: Vec<&'a str>,
    at: usize,
}

impl<'a> Lines<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.lines.get(self.at).copied()
    }
    fn next(&mut self) -> Option<&'a str> {
        let l = self.peek();
        self.at += 1;
        l
    }
    fn expect(&mut self, want: &str) -> R<()> {
        match self.next() {
            Some(l) if l == want => Ok(()),
            l => Err(format!("{l:?} where {want:?} was expected")),
        }
    }
}

fn scoreboard(ls: &mut Lines) -> R<Scoreboard> {
    let mut s = Scoreboard::default();
    while let Some(l) = ls.peek() {
        let Some(r) = l.strip_prefix("slot ") else { break };
        let sp = r.find(' ').ok_or("bad scoreboard line")?;
        let slot = number(&r[..sp])? as usize;
        if slot >= NUM_SLOTS {
            return Err(format!("slot {slot}"));
        }
        let r = &r[sp + 1..];
        let (write, regs) = if let Some(x) = r.strip_prefix("reads:") {
            (false, x)
        } else if let Some(x) = r.strip_prefix("writes:") {
            (true, x)
        } else {
            return Err(format!("bad scoreboard line {l:?}"));
        };
        let mut mask = 0u64;
        for t in regs.split(' ').filter(|t| !t.is_empty()) {
            let n = number(t.strip_prefix('r').ok_or("not a register")?)?;
            if n >= 64 {
                return Err(format!("r{n}"));
            }
            mask |= 1 << n;
        }
        if write {
            s.write[slot] = mask;
        } else {
            s.read[slot] = mask;
        }
        ls.next();
    }
    Ok(s)
}

/// bi_print_common.c `bi_flow_control_name`, read back.
fn flow(s: &str) -> Option<(Flow, &str)> {
    // the longest names first: "nbb r_uncond" before "nbb"
    let mut all = [
        Flow::End,
        Flow::NbtbPc,
        Flow::NbtbUnconditional,
        Flow::Nbtb,
        Flow::BtbUnconditional,
        Flow::BtbNone,
        Flow::WeUnconditional,
        Flow::We,
    ];
    all.sort_by_key(|f| core::cmp::Reverse(crate::print::flow_name(*f).len()));
    for f in all {
        let n = crate::print::flow_name(f);
        if let Some(r) = s.strip_prefix(n) {
            if r.is_empty() || r.starts_with(' ') {
                return Some((f, r));
            }
        }
    }
    None
}

fn clause(ls: &mut Lines) -> R<Clause> {
    let h = ls.next().ok_or("end of text in a block")?;
    let r = h.strip_prefix("id(").ok_or_else(|| format!("not a clause: {h:?}"))?;
    let e = r.find(')').ok_or("bad id")?;
    let mut c = Clause::new();
    c.scoreboard_id = number(&r[..e])?;
    let mut r = &r[e + 1..];
    if let Some(x) = r.strip_prefix(" wait(") {
        let e = x.find(')').ok_or("bad wait")?;
        for t in x[..e].split(' ').filter(|t| !t.is_empty()) {
            let n = number(t)?;
            if n >= 8 {
                return Err(format!("wait({n})"));
            }
            c.dependencies |= 1 << n;
        }
        r = &x[e + 1..];
    }
    let r = r.strip_prefix(' ').ok_or("no flow")?;
    let (f, mut r) = flow(r).ok_or_else(|| format!("no flow in {h:?}"))?;
    c.flow_control = f;
    c.next_clause_prefetch = true;
    if let Some(x) = r.strip_prefix(" no_prefetch") {
        c.next_clause_prefetch = false;
        r = x;
    }
    if let Some(x) = r.strip_prefix(" osrb") {
        c.staging_barrier = true;
        r = x;
    }
    if let Some(x) = r.strip_prefix(" td") {
        c.td = true;
        r = x;
    }
    if let Some(x) = r.strip_prefix(" pcrel(") {
        let e = x.find(')').ok_or("bad pcrel")?;
        c.pcrel_idx = Some(number(&x[..e])?);
        r = &x[e + 1..];
    }
    if !r.is_empty() {
        return Err(format!("clause header {h:?}: {r:?} left"));
    }
    loop {
        match ls.peek() {
            Some(l) if l.starts_with("\t* ") => {
                ls.next();
                let fma = slot(&l[3..])?;
                let a = ls.next().ok_or("a tuple without its ADD")?;
                let a = a.strip_prefix("\t+ ").ok_or_else(|| format!("not an ADD line: {a:?}"))?;
                let add = slot(a)?;
                c.tuples.push(Tuple { fau_idx: 0, fma, add });
            }
            Some("") => {
                ls.next();
                return Ok(c);
            }
            Some(l) => {
                // the constants: "%llx " each, then "*" for a branch's
                let (body, star) = match l.strip_suffix('*') {
                    Some(b) => (b, true),
                    None => (l, false),
                };
                if !body.ends_with(' ') {
                    return Err(format!("not a constant line: {l:?}"));
                }
                for t in body.split(' ').filter(|t| !t.is_empty()) {
                    let k = c.constant_count as usize;
                    if k == c.constants.len() {
                        return Err("more than 8 constants".into());
                    }
                    c.constants[k] = u64::from_str_radix(t, 16).map_err(|_| format!("bad constant {t:?}"))?;
                    c.constant_count += 1;
                }
                c.branch_constant = star;
                ls.next();
                ls.expect("")?;
                return Ok(c);
            }
            None => return Err("end of text in a clause".into()),
        }
    }
}

fn slot(text: &str) -> R<Option<Instr>> {
    if text == "NOP" {
        Ok(None)
    } else {
        instr(text).map(Some)
    }
}

/// `} -> blockA blockB  from blockC blockD`.
fn block_end(l: &str, b: &mut Block) -> R<()> {
    let mut r = l.strip_prefix('}').ok_or_else(|| format!("not a block end: {l:?}"))?;
    if let Some(x) = r.strip_prefix(" -> ") {
        let mut x = x;
        let mut k = 0;
        while let Some(y) = x.strip_prefix("block") {
            let e = y.find(' ').ok_or("bad successor")?;
            if k == 2 {
                return Err("three successors".into());
            }
            b.successors[k] = Some(number(&y[..e])?);
            k += 1;
            x = &y[e + 1..];
        }
        r = x;
    }
    if let Some(x) = r.strip_prefix(" from") {
        for t in x.split(' ').filter(|t| !t.is_empty()) {
            b.predecessors.push(number(t.strip_prefix("block").ok_or("bad predecessor")?)?);
        }
        r = "";
    }
    if !r.is_empty() {
        return Err(format!("block end {l:?}: {r:?} left"));
    }
    Ok(())
}

fn block(ls: &mut Lines) -> R<Block> {
    // a scheduled block starts with its scoreboard and a blank line, any
    // other with its name
    let scheduled = !ls.peek().is_some_and(|l| l.starts_with("block"));
    let mut b = Block { scheduled, ..Block::default() };
    if scheduled {
        b.scoreboard_in = scoreboard(ls)?;
        ls.expect("")?;
    }
    let h = ls.next().ok_or("end of text")?;
    let n = h.strip_prefix("block").and_then(|x| x.strip_suffix(" {")).ok_or_else(|| format!("not a block: {h:?}"))?;
    b.index = number(n)?;
    loop {
        let l = ls.peek().ok_or("end of text in a block")?;
        if l.starts_with('}') {
            ls.next();
            block_end(l, &mut b)?;
            break;
        }
        if scheduled {
            b.clauses.push(clause(ls)?);
        } else {
            ls.next();
            b.instrs.push(instr(l)?);
        }
    }
    if scheduled {
        b.scoreboard_out = scoreboard(ls)?;
        ls.expect("")?;
    }
    ls.expect("")?;
    Ok(b)
}

/// A whole print (`bi_print_shader`'s text) as a program; the shader-level
/// fields ([`Shader::gpu_id`], ...) are the caller's.
///
/// What the selection knows and the print does not hold is guessed:
/// - [`Shader::ssa_alloc`]: one past the largest SSA value of the program.
///   Mesa's may be larger (values a pass removed); new values are numbered
///   from it, and register allocation renumbers them all by first
///   appearance (`bi_squeeze_index`) before it allocates. What reads its
///   size is the dependency set of `bi_analyze_helper_requirements`, whose
///   reach a branch's constant operand can exceed.
/// - [`Block::loop_header`] (set on a loop's continue block,
///   bifrost_compile.c:3751): a block with a predecessor at or after it in
///   layout order, which is that block in Mesa's structured emission.
/// - [`Instr::scheduling_barrier`]: no NOP of a print is taken as one.
pub fn shader(text: &str) -> Result<Shader, ParseError> {
    let body = text.strip_suffix('\n').unwrap_or(text);
    let mut ls = Lines { lines: body.split('\n').collect(), at: 0 };
    let mut s = Shader::default();
    while ls.at < ls.lines.len() {
        let start = ls.at;
        match block(&mut ls) {
            Ok(b) => s.blocks.push(b),
            Err(what) => return Err(ParseError { line: ls.at.max(start + 1), what }),
        }
    }
    for b in &s.blocks {
        for i in b
            .instrs
            .iter()
            .chain(b.clauses.iter().flat_map(|c| c.tuples.iter()).flat_map(|t| [&t.fma, &t.add]).flatten())
        {
            for x in i.dest.iter().chain(i.src.iter()) {
                if x.is_ssa() {
                    s.ssa_alloc = s.ssa_alloc.max(x.value + 1);
                }
            }
        }
    }
    for p in 0..s.blocks.len() {
        let header = s.blocks[p].predecessors.iter().filter_map(|&i| s.block_position(i)).any(|q| q >= p);
        s.blocks[p].loop_header = header;
    }
    Ok(s)
}
