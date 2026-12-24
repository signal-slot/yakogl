// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019 Connor Abbott, Lyude Paul, Ryan Houdek
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost/disassemble.c (the
//    reading of the register block, DecodeRegCtrl, get_reg0/get_reg1, and of the
//    constant quadwords, which this file follows; the quadword layouts are
//    clause.rs's format table read backwards)
// Upstream-Copyright: Copyright (C) 2019 Connor Abbott,
//    Copyright (C) 2019 Lyude Paul,
//    Copyright (C) 2019 Ryan Houdek
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Test-only: a program's bytes back into the clauses [`crate::clause`]
//! packs, so that Mesa's own programs can be packed again and compared byte
//! for byte (clause_tests.rs, layer 3).
//!
//! The bytes do not hold everything a [`Shader`] says, so the unpacker
//! chooses what the packer reads the same way:
//! - Blocks: one starts at the first clause, at each clause a branch goes
//!   to, and after each clause that branches or ends the program. A block's
//!   one successor is the next block (none after an end); a branch's target
//!   is a branch target, not a successor, which the packer reads only for
//!   the header of the block's last clause.
//! - A clause's dependencies are the wait of the clause before it (the one
//!   whose header was made from it); the first clause's are given
//!   (`first_deps`, the fragment shader's `wait_6` / `wait_7`). Its staging
//!   barrier is the one of the header before it.
//! - The staging register of an op that reads one is the header's; the
//!   destination of an op that writes one is too (but `ATEST`'s, which the
//!   register block also writes).
//! - A NOP word is an empty slot.
//! - An instruction word is the first input [`crate::encode`] packs to it:
//!   the encoding's fields, the modifiers its derived fields carry found by
//!   trying their options, then the swaps undone.
//!
//! Each refusal is a `String` naming the byte offset and the reason.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::clause::*;
use crate::{decode, encode, Instr, Reading, Unit, MAX_MODS, OPS};

/// The fields of one 128-bit quadword.
struct Quad {
    lo: u64,
    hi: u64,
}

impl Quad {
    fn sync(&self) -> u8 {
        self.lo as u8
    }
    fn s0_s3(&self) -> u64 {
        self.lo >> 8 | (self.hi & 0xf) << 56
    }
    fn s4(&self) -> u16 {
        ((self.hi >> 4) & 0x7fff) as u16
    }
    fn s5_s6(&self) -> u32 {
        ((self.hi >> 19) & 0x3fff_ffff) as u32
    }
    fn s7(&self) -> u16 {
        ((self.hi >> 49) & 0x7fff) as u16
    }
}

fn quad(code: &[u8], q: usize) -> Option<Quad> {
    let b = code.get(q * 16..q * 16 + 16)?;
    Some(Quad {
        lo: u64::from_le_bytes(b[..8].try_into().unwrap()),
        hi: u64::from_le_bytes(b[8..].try_into().unwrap()),
    })
}

/// Whether a quadword's tag byte fits a format: its literal fields equal,
/// and the Z bit is 0 unless it is the last instruction quadword.
fn tags_fit(f: &ClauseFormat, sync: u8, last: bool) -> bool {
    let fields = [(f.tag_1, sync >> 6), (f.tag_2, (sync >> 3) & 7), (f.tag_3, sync & 7)];
    fields.iter().all(|&(s, v)| match s {
        Subword::Literal(x) => x == v,
        Subword::Z => last && v <= 1,
        _ => true,
    })
}

/// Bits of a 78-bit tuple, with the bits known so far.
#[derive(Clone, Copy, Default)]
struct TupleBits {
    v: u128,
    known: u128,
}

impl TupleBits {
    fn put(&mut self, off: u32, n: u32, val: u64, at: usize) -> Result<(), String> {
        let m = ((1u128 << n) - 1) << off;
        let v = (u128::from(val) << off) & m;
        if self.known & m != 0 && self.v & m != v {
            return Err(format!("byte {at}: a tuple's bits differ between quadwords"));
        }
        self.v |= v;
        self.known |= m;
        Ok(())
    }
}

/// What one clause's quadwords hold.
struct RawClause {
    tuples: Vec<TupleBits>,
    header: u64,
    ec0: u64,
    m0: u16,
    constants: [u64; 8],
    constant_quads: usize,
    quads: usize,
}

fn read_clause(code: &[u8], q0: usize) -> Result<RawClause, String> {
    let at = q0 * 16;
    'count: for n in 1..=8 {
        let formats = FORMATS_BY_COUNT[n - 1];
        let mut tuples = vec![TupleBits::default(); n];
        let (mut header, mut header_known) = (0u64, 0u64);
        let mut ec0 = 0u64;
        let mut m0 = 0;
        let mut z = false;
        for (pos, &idx) in formats.iter().enumerate() {
            let Some(qw) = quad(code, q0 + pos) else { continue 'count };
            let f = &CLAUSE_FORMATS[idx as usize];
            let last = pos + 1 == formats.len();
            if !tags_fit(f, qw.sync(), last) {
                continue 'count;
            }
            if last {
                z = qw.sync() & 0x40 != 0;
            }
            let at = (q0 + pos) * 16;
            let sync = qw.sync();
            for (s, v) in [(f.tag_2, (sync >> 3) & 7), (f.tag_3, sync & 7), (f.tag_1, sync >> 6)] {
                if let Subword::Upper(x) = s {
                    tuples[x as usize].put(75, 3, u64::from(v), at)?;
                }
            }
            match f.s0_s3 {
                Subword::Tuple(x) => tuples[x as usize].put(0, 60, qw.s0_s3(), at)?,
                Subword::Constant => ec0 |= qw.s0_s3(),
                _ => return Err(format!("byte {at}: format {} s0_s3", f.format)),
            }
            let mut sub15 = |s: Subword, v: u16, off: u32| -> Result<(), String> {
                match s {
                    Subword::Tuple(x) => tuples[x as usize].put(off, 15, u64::from(v), at),
                    Subword::Header => {
                        header |= u64::from(v) << 30;
                        header_known |= 0x7fff << 30;
                        Ok(())
                    }
                    Subword::M => {
                        m0 = v;
                        Ok(())
                    }
                    Subword::Constant => {
                        ec0 |= if f.format == 5 || f.format == 10 { u64::from(v) } else { u64::from(v) << 45 };
                        Ok(())
                    }
                    Subword::Upper(x) if v & 0xfff == 0 => tuples[x as usize].put(75, 3, u64::from(v >> 12), at),
                    Subword::Upper23 if v & 0x1ff == 0 => {
                        tuples[2].put(75, 3, u64::from(v >> 12), at)?;
                        tuples[3].put(75, 3, u64::from((v >> 9) & 7), at)
                    }
                    Subword::Upper56 if v & 0x1ff == 0 => {
                        tuples[5].put(75, 3, u64::from(v >> 12), at)?;
                        tuples[6].put(75, 3, u64::from((v >> 9) & 7), at)
                    }
                    _ => Err(format!("byte {at}: format {} has bits where it holds none", f.format)),
                }
            };
            sub15(f.s4, qw.s4(), 60)?;
            sub15(f.s7, qw.s7(), 30)?;
            match f.s5_s6 {
                Subword::Header => {
                    header |= u64::from(qw.s5_s6());
                    header_known |= 0x3fff_ffff;
                }
                Subword::Reserved if qw.s5_s6() == 0 => {}
                Subword::Constant => ec0 |= u64::from(qw.s5_s6()) << 15,
                Subword::Tuple(x) => {
                    let off = if f.format == 2 || f.format == 7 { 0 } else { 45 };
                    tuples[x as usize].put(off, 30, u64::from(qw.s5_s6()), at)?;
                }
                _ => return Err(format!("byte {at}: format {} s5_s6", f.format)),
            }
        }
        let full = (1u128 << 78) - 1;
        if header_known != (1 << 45) - 1 || tuples.iter().any(|t| t.known != full) {
            return Err(format!("byte {at}: {n} tuples leave bits unread"));
        }
        // The constant quadwords.
        let ec0p = ec0_packed(n);
        let mut constants = [0u64; 8];
        if ec0p {
            constants[0] = ec0 << 4;
        }
        let mut w = 0;
        // Z set ends the clause after its last tuple (bi_pack.c:650).
        let mut more = !z;
        while more {
            let qi = q0 + formats.len() + w;
            let qw =
                quad(code, qi).ok_or_else(|| format!("byte {}: the clause's constants run past the end", qi * 16))?;
            let (pos, tag) = ((qw.lo & 0xf) as u8, ((qw.lo >> 4) & 0xf) as u8);
            if w >= 3 || pos != CONSTANT_POS[n - 1][w] || (tag != FMTC_CONSTANTS && tag != FMTC_FINAL) {
                return Err(format!("byte {}: not constant quadword {w} of {n} tuples", qi * 16));
            }
            let index = 2 * w + usize::from(ec0p);
            constants[index] = (qw.lo >> 8 | (qw.hi & 0xf) << 56) << 4;
            constants[index + 1] = (qw.hi >> 4) << 4;
            more = tag == FMTC_CONSTANTS;
            w += 1;
        }
        return Ok(RawClause { tuples, header, ec0, m0, constants, constant_quads: w, quads: formats.len() + w });
    }
    Err(format!("byte {at}: no tuple count reads this clause"))
}

/// A register block as Mesa's disassembler reads it: the read ports and
/// what slots 2 and 3 do.
struct ReadRegs {
    port: [Option<u8>; 3],
    reg2: u8,
    reg3: u8,
    slot23: Slot23,
    fau_idx: u8,
}

/// disassemble.c `DecodeRegCtrl`, `get_reg0`, `get_reg1`.
fn read_regs(bits: u64, first: bool, at: usize) -> Result<ReadRegs, String> {
    let f = |pos: u32, size: u32| ((bits >> pos) & ((1 << size) - 1)) as u8;
    let (fau_idx, reg3, reg2, reg0, reg1, ctrl) = (f(0, 8), f(8, 6), f(14, 6), f(20, 5), f(25, 6), f(31, 4));
    let (mut c, r0, r1);
    if ctrl == 0 {
        c = reg1 >> 2;
        r0 = (reg1 & 2 == 0).then_some(reg0 | (reg1 & 1) << 5);
        r1 = None;
    } else {
        c = ctrl;
        let flip = reg0 > reg1;
        r0 = Some(if flip { 63 - reg0 } else { reg0 });
        r1 = Some(if flip { 63 - reg1 } else { reg1 });
    }
    if first {
        c = (c & 0x7) | ((c & 0x8) << 1);
    } else if reg2 == reg3 {
        c += 16;
    }
    let slot23 = REG_CTRL_LUT[c as usize];
    if slot23 == Slot23::default() {
        return Err(format!("byte {at}: reserved register control {c}"));
    }
    let r2 = (slot23.slot2 == RegOp::Read).then_some(reg2);
    Ok(ReadRegs { port: [r0, r1, r2], reg2, reg3, slot23, fau_idx })
}

/// The options of every modifier a state's fields do not hold, tried in
/// order until the state's condition and derived fields give the word.
fn fill_mods(op: u16, state: usize, word: u32, mods: &mut [u8; MAX_MODS], srcs: &[u8]) -> bool {
    let o = &OPS[op as usize];
    let st = &o.states[state];
    let free: Vec<usize> = (0..o.mods.len()).filter(|&m| st.pos[m].is_none()).collect();
    let opts = |m: usize| -> Vec<u8> {
        (0..o.mods[m].opts.len() as u8).filter(|&v| o.mods[m].opts[v as usize] != "reserved").collect()
    };
    let choices: Vec<Vec<u8>> = free.iter().map(|&m| opts(m)).collect();
    let total: usize = choices.iter().map(Vec::len).product();
    for k in 0..total {
        let mut r = k;
        for (i, &m) in free.iter().enumerate() {
            mods[m] = choices[i][r % choices[i].len()];
            r /= choices[i].len();
        }
        let derived_ok = st.derived.iter().all(|d| {
            let v = (word >> d.pos) & ((1 << d.size) - 1);
            d.value(mods, srcs, Reading::Pack) == Some(v)
        });
        if derived_ok && st.cond.holds(mods, srcs, Reading::Pack) {
            return true;
        }
    }
    false
}

/// An input [`encode`] packs to `word` on `unit`.
pub fn unpack_word(unit: Unit, word: u32) -> Option<Instr> {
    let (op, state) = decode(unit, word)?;
    let o = &OPS[op as usize];
    let st = &o.states[state];
    let mut i = Instr::new(op);
    for (s, src) in o.srcs.iter().enumerate() {
        i.srcs[s] = ((word >> src.pos) & 7) as u8;
    }
    for (k, imm) in o.imms.iter().enumerate() {
        i.imms[k] = (word >> imm.pos) & ((1u32 << imm.size) - 1);
    }
    for (m, pos) in st.pos.iter().enumerate() {
        if let Some(p) = pos {
            i.mods[m] = ((word >> p) & ((1 << o.mods[m].size) - 1)) as u8;
        }
    }
    let srcs = i.srcs;
    if !fill_mods(op, state, word, &mut i.mods, &srcs) {
        return None;
    }
    // The word holds the sources and modifiers after the swaps: try the
    // inputs each subset of swaps (undone, last first) gives.
    let mut cands = vec![i];
    for sw in o.swaps.iter().rev() {
        let mut more = Vec::new();
        for c in &cands {
            let mut u = *c;
            u.srcs.swap(sw.a as usize, sw.b as usize);
            let (da, db) = (char::from(b'0' + sw.a), char::from(b'0' + sw.b));
            for (m, md) in o.mods.iter().enumerate() {
                if let Some(base) = md.name.strip_suffix(da) {
                    if let Some(other) = o.mods.iter().position(|x| x.name.strip_suffix(db) == Some(base)) {
                        u.mods.swap(m, other);
                    }
                }
            }
            let mut us = vec![u];
            for &(m, maps) in sw.rewrite {
                let mut next = Vec::new();
                for x in &us {
                    let v = x.mods[m as usize];
                    let froms: Vec<u8> = maps.iter().filter(|&&(_, to)| to == v).map(|&(f, _)| f).collect();
                    let mapped = maps.iter().any(|&(f, _)| f == v);
                    if !mapped {
                        next.push(*x);
                    }
                    for f in froms {
                        let mut y = *x;
                        y.mods[m as usize] = f;
                        next.push(y);
                    }
                }
                us = next;
            }
            more.extend(us);
        }
        cands.extend(more);
    }
    cands.into_iter().find(|c| encode(c).is_ok_and(|p| p.word == word))
}

/// One unpacked program: its shader, and the byte offset where its clauses
/// end (the padding starts).
pub struct Unpacked {
    pub shader: Shader,
    pub end: usize,
    /// Per clause in layout order: its block, its first quadword.
    pub clauses: Vec<(usize, usize)>,
}

struct Flat {
    clause: Clause,
    header: Header,
    quad: usize,
    branch_to_quad: Option<isize>,
    /// The clause's last instruction is `JUMP` (no fall-through).
    jump: bool,
}

/// A program's bytes (from its start to its padding) as clauses.
pub fn unpack(code: &[u8], first_deps: u8) -> Result<Unpacked, String> {
    let mut flat: Vec<Flat> = Vec::new();
    let mut q = 0;
    while code.len() >= q * 16 + 4 && code[q * 16..q * 16 + 4] != [0; 4] {
        let at = q * 16;
        let raw = read_clause(code, q)?;
        let n = raw.tuples.len();
        let (header, zero) = Header::from_bits(raw.header);
        if !zero || header.suppress_inf || header.suppress_nan || header.float_exceptions != 0 {
            return Err(format!("byte {at}: header bits the packer never writes ({:#x})", raw.header));
        }
        if header.flush_to_zero != 0 && header.flush_to_zero != 2 {
            return Err(format!("byte {at}: flush-to-zero mode {}", header.flush_to_zero));
        }
        let message_type = MessageType::from_bits(header.message_type)
            .ok_or_else(|| format!("byte {at}: message type {}", header.message_type))?;
        let mut tuples = vec![Tuple::default(); n];
        let mut regs = Vec::new();
        for (i, tb) in raw.tuples.iter().enumerate() {
            let lo = tb.v as u64;
            let rr = read_regs(lo & ((1 << 35) - 1), i == 0, at)?;
            tuples[i].fau_idx = rr.fau_idx;
            regs.push(rr);
        }
        for (i, tb) in raw.tuples.iter().enumerate() {
            let fma_w = ((tb.v >> 35) & ((1 << 23) - 1)) as u32;
            let add_w = ((tb.v >> 58) & ((1 << 20) - 1)) as u32;
            let rr = &regs[i];
            // This tuple's results are written by the next tuple's block.
            let wr = &regs[(i + 1) % n];
            for (unit, w) in [(Unit::Fma, fma_w), (Unit::Add, add_w)] {
                let ins = unpack_word(unit, w)
                    .ok_or_else(|| format!("byte {at} tuple {i}: no input packs the {unit:?} word {w:#x}"))?;
                let op = &OPS[ins.op as usize];
                if op.name == "NOP" {
                    continue;
                }
                let mut x = Instruction::new(ins.op);
                x.mods = ins.mods;
                x.imms = ins.imms;
                for s in 0..op.srcs.len() {
                    let sel = ins.srcs[s];
                    x.srcs[s] = match sel {
                        0..=2 => Src::Reg(rr.port[sel as usize].ok_or_else(|| {
                            format!("byte {at} tuple {i}: {unit:?} source {s} reads port {sel}, which is off")
                        })?),
                        _ => Src::from_selector(sel).unwrap(),
                    };
                }
                let s23 = wr.slot23;
                x.dest = match unit {
                    Unit::Fma if s23.slot2 == RegOp::Write => Some(wr.reg2),
                    Unit::Fma if s23.slot3 == RegOp::Write && s23.slot3_fma => Some(wr.reg3),
                    Unit::Add if s23.slot3 == RegOp::Write && !s23.slot3_fma => Some(wr.reg3),
                    _ => None,
                };
                if [s23.slot2, s23.slot3].iter().any(|o| matches!(o, RegOp::WriteLo | RegOp::WriteHi)) {
                    return Err(format!("byte {at} tuple {i}: a half-register write, which the packer never writes"));
                }
                if unit == Unit::Add {
                    if op.staging.read {
                        x.staging = Some(header.staging_register);
                    }
                    if op.staging.write && op.name != "ATEST" {
                        x.dest = Some(header.staging_register);
                    }
                }
                match unit {
                    Unit::Fma => tuples[i].fma = Some(x),
                    Unit::Add => tuples[i].add = Some(x),
                }
            }
        }
        let mut clause = Clause::new(tuples);
        clause.constants = raw.constants;
        let ec0p = ec0_packed(n);
        clause.constant_count = (2 * raw.constant_quads + usize::from(ec0p)) as u8;
        let _ = raw.ec0;
        // The PC-relative constant: M = 4 for EC0, or a constant pair whose
        // mode M1 = (A1 - B1) mod 16 is 4 (bi_apply_constant_modifiers).
        let mut pcrel = None;
        match raw.m0 {
            0 => {}
            4 => pcrel = Some(0),
            m => return Err(format!("byte {at}: M field {m}, which the packer never writes")),
        }
        for w in 0..raw.constant_quads {
            let index = 2 * w + usize::from(ec0p);
            let (a1, b1) = (raw.constants[index] >> 60, raw.constants[index + 1] >> 60);
            let m1 = (16 + a1 - b1) & 0xf;
            if m1 == 4 {
                if pcrel.is_some() {
                    return Err(format!("byte {at}: two PC-relative constants"));
                }
                pcrel = Some(index as u8);
            }
        }
        let mut branch_to_quad = None;
        if let Some(p) = pcrel {
            let c = clause.constants[p as usize];
            let raw28 = ((c >> 32) & 0x0fff_ffff) as u32;
            let bytes = ((raw28 << 4) as i32) >> 4;
            if bytes % 16 != 0 {
                return Err(format!("byte {at}: a branch offset of {bytes} bytes"));
            }
            clause.constants[p as usize] = c & !(0x0fff_ffffu64 << 32);
            clause.pcrel_idx = Some(p);
            branch_to_quad = Some(q as isize + (bytes / 16) as isize);
        }
        clause.scoreboard_id = header.dependency_slot;
        clause.flow_control = Flow::from_bits(header.flow_control);
        clause.next_clause_prefetch = header.next_clause_prefetch;
        clause.message_type = message_type;
        clause.td = header.terminate_discarded_threads;
        clause.ftz = header.flush_to_zero == 2;
        let last = |t: &Tuple| t.add.or(t.fma);
        let jump = last(&clause.tuples[n - 1])
            .or_else(|| (n >= 2).then(|| last(&clause.tuples[n - 2])).flatten())
            .is_some_and(|i| i.op().name == "JUMP");
        flat.push(Flat { clause, header, quad: q, branch_to_quad, jump });
        q += raw.quads;
    }
    let end = q * 16;
    // Each clause's next clauses, as the packer's header reads them: none
    // after an end; the target alone after an unconditional jump; the next
    // clause and the target after a conditional branch, the one whose
    // message the header names first (the next clause on a tie); else the
    // next clause.
    let quad_to_clause = |qq: isize| flat.iter().position(|f| f.quad as isize == qq);
    let nf = flat.len();
    let mut targets = vec![None; nf];
    let mut succs: Vec<Vec<usize>> = vec![Vec::new(); nf];
    for k in 0..nf {
        if let Some(tq) = flat[k].branch_to_quad {
            let t = quad_to_clause(tq)
                .ok_or_else(|| format!("byte {}: a branch to byte {}, not a clause", flat[k].quad * 16, tq * 16))?;
            targets[k] = Some(t);
        }
        if flat[k].header.flow_control == Flow::End as u8 {
            continue;
        }
        let next = (k + 1 < nf).then_some(k + 1);
        succs[k] = match (targets[k], next) {
            (Some(t), _) if flat[k].jump => vec![t],
            (Some(t), Some(n)) => {
                let nmsg = flat[k].header.next_message_type;
                if flat[n].header.message_type != nmsg && flat[t].header.message_type == nmsg {
                    vec![t, n]
                } else {
                    vec![n, t]
                }
            }
            (Some(t), None) => vec![t],
            (None, Some(n)) => vec![n],
            (None, None) => return Err(format!("byte {}: the last clause does not end", flat[k].quad * 16)),
        };
    }
    // The dependencies and staging barriers: per bit, the largest values the
    // headers allow (a header's wait is the union of its next clauses',
    // and slot 7 for a barrier). The first clause's waits on slots 6 and 7
    // are given.
    let mut deps = vec![0u8; nf];
    let mut sb = vec![false; nf];
    let mut reached = vec![false; nf];
    for &c in succs.iter().flatten() {
        reached[c] = true;
    }
    for c in 0..nf {
        if reached[c] {
            deps[c] = 0xff;
            sb[c] = true;
        }
    }
    if nf > 0 {
        deps[0] = (deps[0] & 0x3f) | (first_deps & 0xc0);
    }
    for k in 0..nf {
        let h = &flat[k].header;
        let barrier = if flat[k].clause.message_type == MessageType::Barrier { 0x80 } else { 0 };
        for &c in &succs[k] {
            deps[c] &= h.dependency_wait | barrier;
            sb[c] &= h.staging_barrier;
        }
    }
    // The blocks: each clause whose next clauses are not just the next one
    // ends a block; each target starts one.
    let mut starts = vec![false; nf];
    if nf > 0 {
        starts[0] = true;
    }
    for k in 0..nf {
        if let Some(t) = targets[k] {
            starts[t] = true;
        }
        if succs[k] != [k + 1] && k + 1 < nf {
            starts[k + 1] = true;
        }
    }
    let mut block_of = Vec::new();
    let mut nb = 0usize;
    for s in &starts {
        if *s {
            nb += 1;
        }
        block_of.push(nb - 1);
    }
    let mut shader = Shader { blocks: vec![Block::default(); nb] };
    let mut clauses = Vec::new();
    for (k, f) in flat.iter().enumerate() {
        let b = block_of[k];
        let mut c = f.clause.clone();
        c.branch_target = targets[k].map(|t| block_of[t]);
        c.dependencies = deps[k];
        c.staging_barrier = sb[k];
        clauses.push((b, f.quad));
        shader.blocks[b].clauses.push(c);
        if k + 1 == nf || starts[k + 1] {
            for (i, &n) in succs[k].iter().enumerate() {
                shader.blocks[b].successors[i] = Some(block_of[n]);
            }
        }
    }
    Ok(Unpacked { shader, end, clauses })
}
