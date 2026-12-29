// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Bifrost table's gates: the table's counts against ISA.xml, every
//! encoding of every op packed by [`encode`] and read back by Mesa 26.2.1's
//! own disassembler as the instruction it was packed from, and each refusal
//! of the encoder by name.
//!
//!     cargo test -p yakogl-mali-bifrost-isa
//!
//! The data: tools/mali/isa-ref/bifrost-cases.mesa-26.2.1.txt, one line per
//! distinct word the cases pack ("fma 335018" or "add 0c3c8", a tab, then
//! Mesa's text), made by tools/mali/bi_disasm_ref.sh from the cases' word
//! list (bi_disasm_ref.c names the fixed register block every source
//! selector and destination is printed from). When the table or the cases
//! change, `every_case_reads_back_in_mesa` writes the list to the file
//! YAKOGL_BIFROST_CASE_WORDS names (before it compares anything) and the
//! fixture is remade from it:
//!
//!     YAKOGL_BIFROST_CASE_WORDS=$PWD/words.txt cargo test -p yakogl-mali-bifrost-isa every_case
//!     tools/mali/bi_disasm_ref.sh words.txt > tools/mali/isa-ref/bifrost-cases.mesa-26.2.1.txt
//!
//! Every count is pinned, so a case set that grows or shrinks fails the pin
//! instead of quietly changing what the gate covers.

use super::*;
use std::collections::{BTreeMap, HashSet};
use std::string::String;
use std::vec::Vec;

static FIXTURE: &str = include_str!("../../../../../tools/mali/isa-ref/bifrost-cases.mesa-26.2.1.txt");
static ISA_XML: &str =
    include_str!("../../../../../third_party/mesa-26.2.1/src/panfrost/compiler/bifrost/bifrost/ISA.xml");

// The pins.

/// The instructions packed, and the distinct words they give.
const CASES: usize = 8873;
const WORDS: usize = 8053;
/// The cases Mesa's disassembler reads back to other modifiers of the same
/// op (an alias branch, equal selectors of an ordered pair).
const SAME_OP_CASES: usize = 75;
/// The cases Mesa reads as another op of the same opcode bits.
const OTHER_OP_CASES: usize = 187;
/// The words of those that no plain case gives, read back by [`twin`].
const SEARCHED_TWINS: usize = 210;
/// Of those, the words Mesa prints with `.reserved` modifiers (all of the
/// BRANCH types).
const UNREAD_CASES: usize = 188;

/// The text Mesa's disassembler prints for a source selector, in
/// bi_disasm_ref.c's register block.
fn selector_text(unit: Unit, sel: u8) -> &'static str {
    match (sel, unit) {
        (0, _) => "r1",
        (1, _) => "r2",
        (2, _) => "r3",
        (3, Unit::Fma) => "#0",
        (3, Unit::Add) => "t",
        (4, _) => "u5.w0",
        (5, _) => "u5.w1",
        (6, _) => "t0",
        (7, _) => "t1",
        _ => unreachable!(),
    }
}

/// The source a modifier belongs to (its name ends in the source's index;
/// gen_disasm.py disasm_op).
fn source_of(op: &Op, m: &Mod) -> Option<usize> {
    let d = m.name.chars().last()?.to_digit(10)? as usize;
    (d <= 3 && d < op.srcs.len()).then_some(d)
}

fn mod_text(out: &mut String, m: &Mod, v: u8) {
    if v == UNREAD {
        out.push_str(".reserved");
    } else if m.default != Some(v) {
        out.push('.');
        out.push_str(m.opts[v as usize]);
    }
}

/// A modifier value [`twin`] could not read: Mesa's table has no
/// combination for the word's derived values and prints `.reserved`.
const UNREAD: u8 = 0xff;

/// What Mesa's disassembler prints for the instruction a word holds
/// (gen_disasm.py disasm_op): the mnemonic, the modifiers that are not per
/// source, the destination, each source with its modifiers, the
/// immediates, the staging register.
fn mesa_text(op: &Op, p: &Packed, imms: &[u32]) -> String {
    let mut s = String::new();
    s.push(op.unit.tag());
    s.push_str(op.name);
    for (i, m) in op.mods.iter().enumerate() {
        if source_of(op, m).is_none() {
            mod_text(&mut s, m, p.mods[i]);
        }
    }
    s.push_str(match op.unit {
        Unit::Fma => " t0",
        Unit::Add => " t1",
    });
    for (i, src) in op.srcs.iter().enumerate() {
        s.push_str(", ");
        s.push_str(selector_text(op.unit, p.srcs[i]));
        if src.mask & (1 << p.srcs[i]) == 0 {
            s.push_str("(INVALID)");
        }
        for (j, m) in op.mods.iter().enumerate() {
            if source_of(op, m) == Some(i) {
                mod_text(&mut s, m, p.mods[j]);
            }
        }
    }
    for (i, imm) in op.imms.iter().enumerate() {
        s.push_str(&std::format!(", {}:{}", imm.name, imms[i]));
    }
    if op.staging.read || op.staging.write {
        s.push_str(", @r10");
    }
    s
}

/// Whether Mesa's disassembler reads the word back to the same modifiers:
/// the encoding's condition and every derived value come out the same
/// under its reading (no alias branch taken, no equal-selector order).
fn plain(op: &Op, i: &Instr, p: &Packed) -> bool {
    let st = &op.states[p.state];
    p.decoded == (i.op, p.state)
        && (op.states.len() == 1 || st.cond.holds(&p.mods, &p.srcs, Reading::Disasm))
        && st
            .derived
            .iter()
            .all(|d| d.value(&p.mods, &p.srcs, Reading::Pack) == d.value(&p.mods, &p.srcs, Reading::Disasm))
}

fn word_line(op: &Op, word: u32) -> String {
    match op.unit {
        Unit::Fma => std::format!("fma {word:06x}"),
        Unit::Add => std::format!("add {word:05x}"),
    }
}

/// The options of a modifier that are not `reserved`.
fn options(m: &Mod) -> Vec<u8> {
    (0..m.opts.len() as u8).filter(|&v| m.opts[v as usize] != "reserved").collect()
}

/// Selector pairs for sources 0 and 1 in each order the conditions test:
/// 0 below 1, equal, 0 above 1 (where the sources allow them).
fn order_pairs(op: &Op) -> Vec<(u8, u8)> {
    let allowed = |s: &Src| (0..8u8).filter(|&v| s.mask & (1 << v) != 0).collect::<Vec<_>>();
    let (a, b) = (allowed(&op.srcs[0]), allowed(&op.srcs[1]));
    let mut out = Vec::new();
    for pick in [|x: u8, y: u8| x < y, |x: u8, y: u8| x == y, |x: u8, y: u8| x > y] {
        if let Some(p) = a.iter().flat_map(|&x| b.iter().map(move |&y| (x, y))).find(|&(x, y)| pick(x, y)) {
            out.push(p);
        }
    }
    out
}

/// The cases: per op, every combination of the modifiers its encodings'
/// conditions and swaps read (with each order of sources 0 and 1 where one
/// is read), then from the first case of each encoding each option of every
/// modifier, each allowed selector of every source and each immediate at
/// 1, its top bit, all ones and an alternating pattern. Only the
/// instructions [`encode`] accepts are cases.
fn cases() -> Vec<(Instr, Packed)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |out: &mut Vec<(Instr, Packed)>, i: Instr| {
        if seen.insert(i) {
            if let Ok(p) = encode(&i) {
                out.push((i, p));
            }
        }
    };
    for (o, op) in OPS.iter().enumerate() {
        let o = o as u16;
        let mut keys = std::vec![false; op.mods.len()];
        let mut order = false;
        for st in op.states {
            st.cond.mods_read(&mut keys);
            order |= st.cond.reads_order();
            for d in st.derived {
                for c in d.opts {
                    c.mods_read(&mut keys);
                    order |= c.reads_order();
                }
            }
        }
        for sw in op.swaps {
            sw.cond.mods_read(&mut keys);
            order |= sw.cond.reads_order();
        }
        let mut base = Instr::new(o);
        for (s, src) in op.srcs.iter().enumerate() {
            base.srcs[s] = src.mask.trailing_zeros() as u8;
        }
        let pairs =
            if order { order_pairs(op) } else { std::vec![(base.srcs[0], base.srcs.get(1).copied().unwrap_or(0))] };
        let key_list: Vec<usize> = (0..op.mods.len()).filter(|&m| keys[m]).collect();
        let first = out.len();
        let mut combo = std::vec![0usize; key_list.len()];
        let opts: Vec<Vec<u8>> = key_list.iter().map(|&m| options(&op.mods[m])).collect();
        'product: loop {
            for &(a, b) in &pairs {
                let mut i = base;
                for (k, &m) in key_list.iter().enumerate() {
                    i.mods[m] = opts[k][combo[k]];
                }
                if order {
                    i.srcs[0] = a;
                    i.srcs[1] = b;
                }
                push(&mut out, i);
            }
            for k in 0..combo.len() {
                combo[k] += 1;
                if combo[k] < opts[k].len() {
                    continue 'product;
                }
                combo[k] = 0;
            }
            break;
        }
        // The first case of each encoding, then the sweeps from it.
        let firsts: Vec<Instr> = (0..op.states.len())
            .filter_map(|s| out[first..].iter().find(|(_, p)| p.state == s).map(|(i, _)| *i))
            .collect();
        for f in firsts {
            for (m, md) in op.mods.iter().enumerate() {
                for v in options(md) {
                    let mut i = f;
                    i.mods[m] = v;
                    push(&mut out, i);
                }
            }
            for (s, src) in op.srcs.iter().enumerate() {
                for v in (0..8u8).filter(|&v| src.mask & (1 << v) != 0) {
                    let mut i = f;
                    i.srcs[s] = v;
                    push(&mut out, i);
                }
            }
            for (k, imm) in op.imms.iter().enumerate() {
                let all = ((1u64 << imm.size) - 1) as u32;
                for v in [1, 1 << (imm.size - 1), all, all & 0x5555_5555] {
                    let mut i = f;
                    i.imms[k] = v;
                    push(&mut out, i);
                }
            }
        }
    }
    out
}

/// The fixture: (word line, Mesa's text), in file order.
fn fixture() -> Vec<(&'static str, &'static str)> {
    FIXTURE
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split_once('\t').unwrap_or_else(|| panic!("not a fixture line: {l:?}")))
        .collect()
}

/// The distinct words of the cases, in case order.
fn case_words(cases: &[(Instr, Packed)]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (i, p) in cases {
        let l = word_line(i.op(), p.word);
        if seen.insert(l.clone()) {
            out.push(l);
        }
    }
    out
}

#[test]
fn table_counts_match_the_xml() {
    // Every <ins> of ISA.xml, and those Mesa's disassembler leaves out (the
    // IR-only pseudo instructions).
    let ins: Vec<&str> = ISA_XML.lines().filter(|l| l.starts_with("  <ins ")).collect();
    let pseudo = ins.iter().filter(|l| l.contains("pseudo=\"true\"")).count();
    assert_eq!(ins.len(), table::XML_INS);
    assert_eq!((ins.len(), pseudo), (365, 61));
    assert_eq!(OPS.len(), ins.len() - pseudo);
    let fma = OPS.iter().filter(|o| o.unit == Unit::Fma).count();
    assert_eq!((fma, OPS.len() - fma), (table::OPS_FMA, table::OPS_ADD));
    assert_eq!((table::OPS_FMA, table::OPS_ADD), (98, 206));
    assert_eq!(OPS.iter().map(|o| o.states.len()).sum::<usize>(), table::STATES);
    assert_eq!(table::STATES, 388);
    assert_eq!(OPS.iter().filter(|o| o.unused).count(), 11);
    // Each op's line is its <ins>.
    let lines: Vec<&str> = ISA_XML.lines().collect();
    for op in &OPS {
        let l = lines[op.line as usize - 1];
        assert!(l.starts_with(&std::format!("  <ins name=\"{}\"", op.name)), "{}: line {}", op.name, op.line);
    }
    // The pairs on the other unit point back.
    for (i, op) in OPS.iter().enumerate() {
        if let Some(j) = op.other_unit {
            let o = &OPS[j as usize];
            assert_eq!((o.name, o.other_unit), (op.name, Some(i as u16)));
            assert_ne!(o.unit, op.unit);
        }
    }
}

#[test]
fn every_case_reads_back_in_mesa() {
    let cases = cases();
    let fx = fixture();
    let words = case_words(&cases);
    // The word list bi_disasm_ref.sh takes (see the module's comment).
    if let Some(path) = std::env::var_os("YAKOGL_BIFROST_CASE_WORDS") {
        let mut list = words.join("\n");
        list.push('\n');
        std::fs::write(&path, list).unwrap_or_else(|e| panic!("{}: {e}", path.to_string_lossy()));
    }
    let fx_words: Vec<&str> = fx.iter().map(|&(w, _)| w).collect();
    assert_eq!(words, fx_words, "the case words are not the fixture's: remake it (see the module's comment)");
    let text: BTreeMap<&str, &str> = fx.iter().copied().collect();

    // Every encoding of every op is reached.
    let mut reached = HashSet::new();
    for (i, p) in &cases {
        reached.insert((i.op, p.state));
    }
    for (o, op) in OPS.iter().enumerate() {
        for s in 0..op.states.len() {
            assert!(reached.contains(&(o as u16, s)), "{}{} encoding {s}: no case", op.unit.tag(), op.name);
        }
    }

    // The plain cases (Mesa's disassembler reads the word back to the op,
    // encoding and modifiers it was packed from) print as packed.
    let mut plain_text: BTreeMap<String, String> = BTreeMap::new();
    let mut bad = Vec::new();
    for (i, p) in &cases {
        let op = i.op();
        if !plain(op, i, p) {
            continue;
        }
        let l = word_line(op, p.word);
        let want = mesa_text(op, p, &i.imms);
        if let Some(prev) = plain_text.insert(l.clone(), want.clone()) {
            assert_eq!(prev, want, "{l}: two plain cases print differently");
        }
        if text[l.as_str()] != want {
            bad.push(std::format!("{l}: Mesa {:?}, packed {want:?}", text[l.as_str()]));
        }
    }
    // The other cases: an alias branch or equal selectors of an ordered
    // pair (the disassembler reads the word back to other modifiers of the
    // same op), or another op's reading of the same opcode bits. Each word
    // must be a plain case's: one of the cases, or else one found from the
    // word (twin), whose text is Mesa's.
    let (mut same_op, mut other_op, mut searched, mut unread) = (0, 0, 0, 0);
    for (i, p) in &cases {
        let op = i.op();
        if plain(op, i, p) {
            continue;
        }
        if p.decoded == (i.op, p.state) {
            same_op += 1;
        } else {
            other_op += 1;
        }
        let l = word_line(op, p.word);
        if plain_text.contains_key(&l) {
            continue;
        }
        searched += 1;
        match twin(p) {
            Some((t, tp)) => {
                if tp.mods.contains(&UNREAD) {
                    // Mesa's disassembler cannot read the word back: it took
                    // the first op of a shared opcode (BRANCH.f16 for every
                    // BRANCH type), or the selectors of an ordered pair are
                    // equal (it reads them as `lt`). Nothing else may be
                    // unread.
                    unread += 1;
                    let ordered = op.states[p.state].derived.iter().any(|d| d.opts.iter().any(Cond::reads_order));
                    if p.decoded.0 == i.op && !(ordered && p.srcs[0] == p.srcs[1]) {
                        bad.push(std::format!("{l}: {}{}: unread by Mesa", op.unit.tag(), op.name));
                    }
                }
                let want = mesa_text(t.op(), &tp, &t.imms);
                if text[l.as_str()] != want {
                    bad.push(std::format!("{l}: Mesa {:?}, twin packed {want:?}", text[l.as_str()]));
                }
            }
            None => {
                bad.push(std::format!("{l}: {}{}: Mesa's reading is more than one instruction", op.unit.tag(), op.name))
            }
        }
    }
    assert!(bad.is_empty(), "{} differences:\n{}", bad.len(), bad.join("\n"));
    assert_eq!(
        (cases.len(), words.len(), same_op, other_op, searched, unread),
        (CASES, WORDS, SAME_OP_CASES, OTHER_OP_CASES, SEARCHED_TWINS, UNREAD_CASES)
    );
}

/// The instruction Mesa's disassembler reads a word as (gen_disasm.py
/// build_lut, run backwards): the op and encoding [`decode`] gives; the
/// sources, immediates and the modifiers that have a field read from the
/// word; the other modifiers the one combination of their options (the
/// `reserved` ones too, as Mesa enumerates them) whose encoding condition
/// holds and whose derived values are the word's, under the disassembler's
/// reading, or [`UNREAD`] for each of them when none fits (Mesa's table
/// holds `reserved` there). `None` when more than one fits.
fn twin(p: &Packed) -> Option<(Instr, Packed)> {
    let (o, s) = p.decoded;
    let op = &OPS[o as usize];
    let st = &op.states[s];
    let field = |pos: u8, size: u8| (p.word >> pos) & ((1 << size) - 1);
    let mut base = Instr::new(o);
    for (k, src) in op.srcs.iter().enumerate() {
        base.srcs[k] = field(src.pos, 3) as u8;
    }
    for (k, imm) in op.imms.iter().enumerate() {
        base.imms[k] = field(imm.pos, imm.size);
    }
    let mut free = Vec::new();
    for (m, pos) in st.pos.iter().enumerate() {
        match pos {
            Some(pos) => base.mods[m] = field(*pos, op.mods[m].size) as u8,
            None => free.push(m),
        }
    }
    let mut found = None;
    let mut n = 0;
    let mut combo = std::vec![0u8; free.len()];
    loop {
        let mut i = base;
        for (k, &m) in free.iter().enumerate() {
            i.mods[m] = combo[k];
        }
        let fits = (op.states.len() == 1 || st.cond.holds(&i.mods, &i.srcs, Reading::Disasm))
            && st.derived.iter().all(|d| d.value(&i.mods, &i.srcs, Reading::Disasm) == Some(field(d.pos, d.size)));
        if fits {
            n += 1;
            found = Some(i);
        }
        let mut k = 0;
        while k < combo.len() {
            combo[k] += 1;
            if usize::from(combo[k]) < op.mods[free[k]].opts.len() {
                break;
            }
            combo[k] = 0;
            k += 1;
        }
        if k == combo.len() {
            break;
        }
    }
    let i = match n {
        1 => found?,
        0 => {
            let mut i = base;
            for &m in &free {
                i.mods[m] = UNREAD;
            }
            i
        }
        _ => return None,
    };
    Some((i, Packed { word: p.word, state: s, mods: i.mods, srcs: i.srcs, decoded: p.decoded }))
}

fn op_index(unit: Unit, name: &str) -> u16 {
    OPS.iter().position(|o| o.unit == unit && o.name == name).unwrap() as u16
}

#[test]
fn encode_refuses_by_name() {
    // ARSHIFT.v2i16: lanes2 has seven options and one reserved.
    let o = op_index(Unit::Fma, "ARSHIFT.v2i16");
    let mut i = Instr::new(o);
    i.srcs = [0, 3, 0, 0];
    assert!(encode(&i).is_ok());
    let mut r = i;
    r.mods[0] = 7;
    assert_eq!(encode(&r), Err(EncodeError::ModValue { m: 0, value: 7 }));
    // Its source 1 allows selector 3 only.
    let mut r = i;
    r.srcs[1] = 0;
    assert_eq!(encode(&r), Err(EncodeError::Selector { src: 1, value: 0 }));
    let mut r = i;
    r.srcs[3] = 1;
    assert_eq!(encode(&r), Err(EncodeError::UnusedSlot));
    let mut r = i;
    r.op = OPS.len() as u16;
    assert_eq!(encode(&r), Err(EncodeError::Op(OPS.len() as u16)));
    // An immediate past its field.
    let (o, op) = OPS.iter().enumerate().find(|(_, op)| !op.imms.is_empty()).unwrap();
    let mut i = Instr::new(o as u16);
    for (s, src) in op.srcs.iter().enumerate() {
        i.srcs[s] = src.mask.trailing_zeros() as u8;
    }
    let first = cases().into_iter().find(|(c, _)| c.op == o as u16).unwrap().0;
    let mut r = first;
    r.imms[0] = 1 << op.imms[0].size;
    assert_eq!(encode(&r), Err(EncodeError::Immediate { imm: 0, value: 1 << op.imms[0].size }));
}

/// [`decode`] looks among the encodings the word's top bits allow only: it
/// finds what the whole order gives, for every ADD word, and for the FMA
/// words that are an encoding's opcode with random other bits or random.
#[test]
fn decode_finds_the_first_of_the_whole_order() {
    for word in 0..1u32 << Unit::Add.bits() {
        assert_eq!(decode(Unit::Add, word), first_match(&table::DECODE_ADD, word), "+{word:05x}");
    }
    let mut x = 0x9e37_79b9u32;
    let mut random = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x & ((1 << Unit::Fma.bits()) - 1)
    };
    for _ in 0..2000 {
        for &(o, s) in &table::DECODE_FMA {
            let st = &OPS[o as usize].states[s as usize];
            for word in [random(), random() & !st.mask | st.exact] {
                assert_eq!(decode(Unit::Fma, word), first_match(&table::DECODE_FMA, word), "*{word:06x}");
            }
        }
    }
    for unit in [Unit::Fma, Unit::Add] {
        assert_eq!(decode(unit, 1 << unit.bits()), None, "a word wider than the unit's");
    }
}
