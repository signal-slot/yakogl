// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2021 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/test/test-packing.cpp,
//    src/panfrost/compiler/bifrost/test/test-pack-formats.cpp (the cases of
//    mesa_unit_tests, their inputs and expected words transcribed)
// Upstream-Copyright: Copyright (C) 2020-2021 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The clause packer's gates, in three layers:
//!
//! 1. Mesa's own packing unit tests (test-packing.cpp, test-pack-formats.cpp),
//!    every case, with Mesa's expected values.
//! 2. A corpus of clauses packed here and read by Mesa 26.2.1's
//!    `disassemble_bifrost` (tools/mali/bi_disasm_ref.sh --clauses): every
//!    tuple count, constant layout and mode, message type, staging, branch
//!    forward and backward, the terminal clause. The fixture holds each
//!    program's bytes and Mesa's text; the test packs the bytes again and
//!    reads Mesa's text back against the clauses it packed
//!    (`clause_corpus_reads_back_in_mesa`).
//! 3. Programs Mesa compiled for the Mali-G31 (pan_shc, arch 7) unpacked
//!    into clauses and packed again, byte for byte
//!    (`mesa_programs_repack`; the unpacker is [`unpack`], test-only).
//!
//!     cargo test -p yakogl-mali-bifrost-isa clause

use alloc::string::String;
use alloc::vec::Vec;

use crate::clause::*;

/// test-packing.cpp:10-13.
const fn l(x: u8) -> Subword {
    Subword::Literal(x)
}
const fn u(x: u8) -> Subword {
    Subword::Upper(x)
}
const fn t(x: u8) -> Subword {
    Subword::Tuple(x)
}
const fn pt(lo: u64, hi: u64) -> PackedTuple {
    PackedTuple { lo, hi }
}

// ---- Layer 1: Mesa's unit tests ----

/// test-packing.cpp:15-19 (Packing.PackLiteral).
#[test]
fn mesa_packing_pack_literal() {
    for x in 0..=7 {
        assert_eq!(pack_literal(l(x)), Ok(x));
    }
}

/// test-packing.cpp:21-37 (Packing.PackUpper).
#[test]
fn mesa_packing_pack_upper() {
    let tuples = [
        pt(0, 0x3 << (75 - 64)),
        pt(0, 0x1 << (75 - 64)),
        pt(0, 0x7 << (75 - 64)),
        pt(0, 0x0 << (75 - 64)),
        pt(0, 0x2 << (75 - 64)),
        pt(0, 0x6 << (75 - 64)),
        pt(0, 0x5 << (75 - 64)),
        pt(0, 0x4 << (75 - 64)),
    ];
    let want = [3, 1, 7, 0, 2, 6, 5, 4];
    for (x, w) in want.iter().enumerate() {
        assert_eq!(pack_upper(u(x as u8), &tuples), Ok(*w), "U({x})");
    }
}

/// test-packing.cpp:39-50 (Packing.PackTupleBits). Mesa passes a tuple
/// count of 8 for its three tuples; only the three are read.
#[test]
fn mesa_packing_pack_tuple_bits() {
    let tuples = [pt(0x1234567801234567, 0x3A), pt(0x9876543299999999, 0x1B), pt(0xABCDEF0101234567, 0x7C)];
    assert_eq!(pack_tuple_bits(t(0), &tuples, 0, 30), Ok(0x01234567));
    assert_eq!(pack_tuple_bits(t(1), &tuples, 10, 30), Ok(0xca66666));
    assert_eq!(pack_tuple_bits(t(2), &tuples, 40, 15), Ok(0x4def));
}

/// test-packing.cpp:52-65 (Packing.PackSync).
#[test]
fn mesa_packing_pack_sync() {
    let tuples = [
        pt(0, 0x3 << (75 - 64)),
        pt(0, 0x5 << (75 - 64)),
        pt(0, 0x7 << (75 - 64)),
        pt(0, 0x0 << (75 - 64)),
        pt(0, 0x2 << (75 - 64)),
        pt(0, 0x6 << (75 - 64)),
        pt(0, 0x5 << (75 - 64)),
        pt(0, 0x4 << (75 - 64)),
    ];
    assert_eq!(pack_sync(l(3), l(1), l(7), &tuples, false), Ok(0xCF));
    assert_eq!(pack_sync(l(3), l(1), u(7), &tuples, false), Ok(0xCC));
    assert_eq!(pack_sync(l(3), u(1), u(7), &tuples, false), Ok(0xEC));
    assert_eq!(pack_sync(Subword::Z, u(1), u(7), &tuples, false), Ok(0x2C));
    assert_eq!(pack_sync(Subword::Z, u(1), u(7), &tuples, true), Ok(0x6C));
}

/// One PackFormats case: `bi_pack_format` per (index, z) with the tuples,
/// header and EC0, against Mesa's expected 64-bit words.
fn pack_formats(tuples: &[PackedTuple], header: u64, ec0: u64, calls: &[(usize, bool)], expected: &[u64]) {
    let mut out = Vec::new();
    for &(index, z) in calls {
        pack_format(&mut out, index, tuples, header, ec0, 0, z).unwrap();
    }
    assert_eq!(out.len(), expected.len() * 8);
    let got: Vec<u64> = out.chunks(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect();
    assert_eq!(got, expected);
}

/// test-pack-formats.cpp:31-49 (PackFormats.1, "Test case from the blob").
#[test]
fn mesa_pack_formats_1() {
    pack_formats(
        &[pt(0x2380cb1c02200000, 0x10e0)],
        0x021000011800,
        0,
        &[(1, true)],
        &[0x80cb1c022000004a, 0x10800008c000e023],
    );
}

/// test-pack-formats.cpp:51-70 (PackFormats.2).
#[test]
fn mesa_pack_formats_2() {
    pack_formats(
        &[pt(0x9380cb6044000044, 0xf65), pt(0xaf8721a05c000081, 0x1831)],
        0x52800011800,
        0,
        &[(0, false), (2, false)],
        &[0x80cb604400004429, 0x29400008c0076593, 0x8721a05c00008103, 0x60000000000031af],
    );
}

/// test-pack-formats.cpp:72-91 (PackFormats.3).
#[test]
fn mesa_pack_formats_3() {
    pack_formats(
        &[pt(0x93805b8040000000, 0xf65), pt(0x93886db05c000000, 0xf65), pt(0xb380cb180c000080, 0x18b1)],
        0x3100000000,
        0,
        &[(0, true), (3, true), (4, true)],
        &[
            0x805b804000000029,
            0x0188000000076593,
            0x886db05c00000021,
            0x58c0600004076593,
            0x0000000000000044,
            0x60002c6ce0300000,
        ],
    );
}

/// test-pack-formats.cpp:93-115 (PackFormats.4).
#[test]
fn mesa_pack_formats_4() {
    pack_formats(
        &[
            pt(0xad8c87004000005f, 0x2f18),
            pt(0xad8c87385c00004f, 0x2f18),
            pt(0xad8c87385c00006e, 0x2f18),
            pt(0xb380cb182c000080, 0x18b1),
        ],
        0x3100000000,
        0x10000001ff000000 >> 4,
        &[(0, false), (3, false), (6, false)],
        &[
            0x8c87004000005f2d,
            0x01880000000718ad,
            0x8c87385c00004f25,
            0x39c2e000037718ad,
            0x80cb182c00008005,
            0xac01c62b6320b1b3,
        ],
    );
}

/// test-pack-formats.cpp:117-140 (PackFormats.5).
#[test]
fn mesa_pack_formats_5() {
    pack_formats(
        &[
            pt(0x9380688040000000, 0xf65),
            pt(0xd4057300c000040, 0xf26),
            pt(0x1f80cb1858000000, 0x19ab),
            pt(0x937401f85c000000, 0xf65),
            pt(0xb380cb180c000080, 0x18a1),
        ],
        0x3100000000,
        0x183f800000 >> 4,
        &[(0, true), (3, true), (7, true), (8, true)],
        &[
            0x8068804000000029,
            0x0188000000076593,
            0x4057300c00004021,
            0x58c2c0000007260d,
            0x7401f85c0000008b,
            0x00006ac7e0376593,
            0x80cb180c00008053,
            0x000000183f80a1b3,
        ],
    );
}

/// test-pack-formats.cpp:142-167 (PackFormats.6).
#[test]
fn mesa_pack_formats_6() {
    pack_formats(
        &[
            pt(0xad8c870068000048, 0x2f18),
            pt(0xad8c87385c000050, 0x2f18),
            pt(0xad8c87385c00006a, 0x2f18),
            pt(0xad8c87385c000074, 0x2f18),
            pt(0xad8c87385c000020, 0x2f18),
            pt(0xad8c87385c000030, 0x2f18),
        ],
        0x60000011800,
        0x345678912345670 >> 4,
        &[(0, false), (3, false), (5, false), (9, false), (10, false)],
        &[
            0x8c8700680000482d,
            0x30000008c00718ad,
            0x8c87385c00005025,
            0x39c2e000035718ad,
            0x8c87385c00007401,
            0xb401c62b632718ad,
            0x8c87385c00002065,
            0x39c2e000018718ad,
            0x3456789123456706,
            0xa001c62b63200000,
        ],
    );
}

/// test-pack-formats.cpp:169-193 (PackFormats.7).
#[test]
fn mesa_pack_formats_7() {
    pack_formats(
        &[
            pt(0x9020074040000083, 0xf65),
            pt(0x90000d4058100080, 0xf65),
            pt(0x90000a3058700082, 0xf65),
            pt(0x9020074008114581, 0xf65),
            pt(0x90000d0058000080, 0xf65),
            pt(0x9000083058700082, 0xf65),
            pt(0x2380cb199ac38400, 0x327a),
        ],
        0x3000100000,
        0,
        &[(0, true), (3, true), (5, true), (9, true), (11, true)],
        &[
            0x2007404000008329,
            0x0180008000076590,
            0x000d405810008021,
            0x5182c38004176590,
            0x2007400811458101,
            0x2401d96400076590,
            0x000d005800008061,
            0x4182c38004176590,
            0x80cb199ac3840047,
            0x3801d96400027a23,
        ],
    );
}

/// test-pack-formats.cpp:195-222 (PackFormats.8).
#[test]
fn mesa_pack_formats_8() {
    pack_formats(
        &[
            pt(0x442087037a2f8643, 0x3021),
            pt(0x84008d0586100043, 0x200),
            pt(0x7c008d0028014543, 0x0),
            pt(0x1c00070058200081, 0x1980),
            pt(0x1600dd878320400, 0x200),
            pt(0x49709c1b08308900, 0x200),
            pt(0x6c2007807881ca00, 0x40),
            pt(0x8d70fc0d94900083, 0x800),
        ],
        0x61001311800,
        0x32e635d0 >> 4,
        &[(0, true), (3, true), (5, true), (9, true), (12, true), (13, true)],
        &[
            0x2087037a2f86432e,
            0x30800988c0002144,
            0x008d058610004320,
            0x6801400a2a1a0084,
            0x0007005820008101,
            0x0c00001f0021801c,
            0x600dd87832040060,
            0xe0d8418448020001,
            0x2007807881ca00c0,
            0xc6ba80125c20406c,
            0x70fc0d9490008359,
            0x0000000032e0008d,
        ],
    );
}

// ---- Layer 3: Mesa's programs packed again ----

/// The committed programs: tools/mali/bifrost_programs.py's lines
/// (tools/gate/rows/mali-bifrost-programs-ref.sh compiles them again with
/// pan_shc). YAKOGL_BIFROST_PROGRAMS names another file of such lines (a
/// whole corpus) to repack instead.
const PROGRAMS: &str = include_str!("../../../../../tools/mali/isa-ref/bifrost-programs.mesa-26.2.1.txt");

/// One program line's fields.
struct ProgramLine<'a> {
    name: String,
    /// A blend shader (`Target::is_blend`).
    blend_shader: bool,
    waits: (bool, bool),
    blend: Vec<usize>,
    bytes: Vec<u8>,
    _line: &'a str,
}

fn hex_bytes(h: &str) -> Vec<u8> {
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
}

fn program_lines(text: &str) -> Vec<ProgramLine<'_>> {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f.len(), 6, "a program line: {l}");
            let w = f[3].as_bytes();
            ProgramLine {
                name: alloc::format!("{} {} {}", f[0], f[1], f[2]),
                blend_shader: f[1] == "blend",
                waits: (w[0] == b'1', w[1] == b'1'),
                blend: if f[4] == "-" { Vec::new() } else { f[4].split(',').map(|x| x.parse().unwrap()).collect() },
                bytes: hex_bytes(f[5]),
                _line: l,
            }
        })
        .collect()
}

/// Unpack one program and pack it again; `Err` names the first differing
/// clause.
fn repack(p: &ProgramLine) -> Result<(), String> {
    let first_deps = u8::from(p.waits.0) << 6 | u8::from(p.waits.1) << 7;
    let un = crate::clause_unpack::unpack(&p.bytes, first_deps)?;
    if p.bytes[un.end..].iter().any(|&b| b != 0) {
        return Err(alloc::format!("bytes after the padding starts at {}", un.end));
    }
    let target = Target::for_gpu_id(0x7093_0000, p.blend_shader);
    let mut out = Vec::new();
    let prog = pack_program(&un.shader, &target, &mut out).map_err(|e| alloc::format!("{e:?}"))?;
    if out != p.bytes {
        let first =
            (0..out.len().min(p.bytes.len())).find(|&i| out[i] != p.bytes[i]).unwrap_or(out.len().min(p.bytes.len()));
        let clause = un.clauses.iter().rposition(|&(_, q)| q * 16 <= first).unwrap_or(0);
        if std::env::var("YAKOGL_BIFROST_DEBUG").is_ok() {
            let q = first / 16 * 16;
            std::eprintln!("mesa {:02x?}\nours {:02x?}", &p.bytes[q..q + 16], &out[q..q + 16]);
            std::eprintln!(
                "{:#?}",
                un.shader
                    .blocks
                    .iter()
                    .map(|b| (
                        b.successors,
                        b.clauses
                            .iter()
                            .map(|c| (
                                c.dependencies,
                                c.flow_control,
                                c.message_type,
                                c.branch_target,
                                c.staging_barrier
                            ))
                            .collect::<Vec<_>>()
                    ))
                    .collect::<Vec<_>>()
            );
        }
        return Err(alloc::format!(
            "differs from byte {first} (clause {clause} at byte {}; {} bytes against {})",
            un.clauses.get(clause).map_or(0, |c| c.1 * 16),
            out.len(),
            p.bytes.len()
        ));
    }
    if (prog.wait_6, prog.wait_7) != p.waits {
        return Err("wait_6/wait_7 differ".into());
    }
    let mut ret = [0usize; 8];
    for &(t, off) in &prog.packed.blend_returns {
        ret[t as usize] = off;
    }
    if !p.blend.is_empty() && ret[..p.blend.len()] != p.blend[..] {
        return Err(alloc::format!("blend return offsets {:?} against {:?}", &ret[..p.blend.len()], p.blend));
    }
    Ok(())
}

/// What a program exercises, for the committed subset: per clause its
/// tuple count, constant count, PC-relative index, message, flow, header
/// bits, branch direction; per tuple its register block's shape (which
/// ports read, what slots 2 and 3 do, the FAU index's kind); per
/// instruction its op and encoding, staging and destination kinds.
fn features(p: &ProgramLine) -> std::collections::BTreeSet<String> {
    use alloc::format;
    let mut f = std::collections::BTreeSet::new();
    let first_deps = u8::from(p.waits.0) << 6 | u8::from(p.waits.1) << 7;
    let Ok(un) = crate::clause_unpack::unpack(&p.bytes, first_deps) else { return f };
    f.insert(format!("blocks {}", un.shader.blocks.len().min(8)));
    f.insert(format!("waits {:?}", p.waits));
    for (bi, b) in un.shader.blocks.iter().enumerate() {
        f.insert(format!("succ {} {}", b.successors[0].is_some(), b.successors[1].is_some()));
        for c in &b.clauses {
            let n = c.tuples.len();
            f.insert(format!("tuples {n} constants {} pcrel {:?}", c.constant_count, c.pcrel_idx));
            f.insert(format!("message {:?} flow {:?}", c.message_type, c.flow_control));
            f.insert(format!(
                "header ncph {} sb {} td {} ftz {} slot {} deps {:#x}",
                c.next_clause_prefetch, c.staging_barrier, c.td, c.ftz, c.scoreboard_id, c.dependencies
            ));
            if let Some(t) = c.branch_target {
                f.insert(format!("branch {}", if t > bi { "forward" } else { "backward" }));
            }
            for i in 0..n {
                let prev = &c.tuples[if i == 0 { n } else { i } - 1];
                let at = Loc::default();
                if let Ok(r) = assign_slots(&c.tuples[i], prev, i == 0, at) {
                    let fau = match r.fau_idx {
                        0 => "zero",
                        1..=0x1f => "special",
                        0x20..=0x7f => "constant",
                        _ => "uniform",
                    };
                    f.insert(format!("regs first {} {:?} {:?} {fau}", i == 0, r.enabled, r.slot23));
                }
                for ins in c.tuples[i].fma.iter().chain(c.tuples[i].add.iter()) {
                    let pk = crate::encode(&crate::Instr {
                        op: ins.op,
                        mods: ins.mods,
                        srcs: [0; crate::MAX_SRCS],
                        imms: ins.imms,
                    });
                    let st = pk.map(|p| p.state).unwrap_or(99);
                    f.insert(format!(
                        "op {} {st} staging {} dest {}",
                        ins.op,
                        ins.staging.is_some(),
                        ins.dest.is_some()
                    ));
                }
            }
        }
    }
    f
}

/// The greedy cover of the features of `lines` (largest gain first, ties
/// by order), as the indices of the lines it keeps.
fn cover(lines: &[ProgramLine]) -> Vec<usize> {
    let feats: Vec<_> = lines.iter().map(features).collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut keep = Vec::new();
    loop {
        let best = (0..lines.len())
            .map(|i| (feats[i].difference(&seen).count(), core::cmp::Reverse(i)))
            .max()
            .filter(|&(g, _)| g > 0);
        let Some((_, core::cmp::Reverse(i))) = best else { break };
        seen.extend(feats[i].iter().cloned());
        keep.push(i);
    }
    keep.sort();
    keep
}

/// Mesa's programs, unpacked and packed again byte for byte: the
/// committed subset, or the file YAKOGL_BIFROST_PROGRAMS names. With
/// YAKOGL_BIFROST_PROGRAMS_PICK set, the lines of a subset that covers
/// every feature of the programs read ([`features`]) are written to the
/// file it names (how the committed subset is made from a whole corpus).
#[test]
fn mesa_programs_repack() {
    let owned;
    let text = match std::env::var("YAKOGL_BIFROST_PROGRAMS") {
        Ok(p) => {
            owned = std::fs::read_to_string(p).unwrap();
            owned.as_str()
        }
        Err(_) => PROGRAMS,
    };
    let lines = program_lines(text);
    let mut failed = Vec::new();
    for p in &lines {
        if let Err(e) = repack(p) {
            failed.push(alloc::format!("{}: {e}", p.name));
        }
    }
    for f in failed.iter().take(40) {
        std::eprintln!("{f}");
    }
    assert!(failed.is_empty(), "{} of {} programs do not repack", failed.len(), lines.len());
    assert!(!lines.is_empty());
    if let Ok(out) = std::env::var("YAKOGL_BIFROST_PROGRAMS_PICK") {
        let keep = cover(&lines);
        let text: String = keep.iter().map(|&i| alloc::format!("{}\n", lines[i]._line)).collect();
        std::fs::write(out, text).unwrap();
    }
}

// ---- Layer 2: a corpus read by Mesa's disassembler ----

/// The fixture: tools/mali/bi_disasm_ref.sh --clauses on the corpus.
const CLAUSES: &str = include_str!("../../../../../tools/mali/isa-ref/bifrost-clauses.mesa-26.2.1.txt");

fn op_of(name: &str, unit: crate::Unit) -> u16 {
    crate::OPS
        .iter()
        .position(|o| o.name == name && o.unit == unit)
        .unwrap_or_else(|| panic!("no op {name} on {unit:?}")) as u16
}

fn fma(name: &str, srcs: &[Src]) -> Instruction {
    ins(name, crate::Unit::Fma, srcs)
}

fn add(name: &str, srcs: &[Src]) -> Instruction {
    ins(name, crate::Unit::Add, srcs)
}

/// The op with these sources and the first modifier options (each
/// modifier's default first, then its others in order) that encode with
/// the sources' selectors (taken as ports 0, 1, 2 for registers here).
fn ins(name: &str, unit: crate::Unit, srcs: &[Src]) -> Instruction {
    let mut i = Instruction::new(op_of(name, unit));
    assert_eq!(srcs.len(), i.op().srcs.len(), "{name}: sources");
    i.srcs[..srcs.len()].copy_from_slice(srcs);
    let op = i.op();
    let mut probe = crate::Instr::new(i.op);
    let mut port = 0;
    for (k, s) in srcs.iter().enumerate() {
        probe.srcs[k] = s.selector().unwrap_or_else(|| {
            port += 1;
            port - 1
        });
    }
    let default = probe.mods;
    let opts: Vec<Vec<u8>> = op
        .mods
        .iter()
        .enumerate()
        .map(|(k, m)| {
            let mut o: Vec<u8> = (0..m.opts.len() as u8).filter(|&v| m.opts[v as usize] != "reserved").collect();
            o.sort_by_key(|&v| v != default[k]);
            o
        })
        .collect();
    let total: usize = opts.iter().map(Vec::len).product();
    for k in 0..total.min(1 << 20) {
        let mut r = k;
        for (m, o) in opts.iter().enumerate() {
            probe.mods[m] = o[r % o.len()];
            r /= o.len();
        }
        if crate::encode(&probe).is_ok() {
            i.mods = probe.mods;
            return i;
        }
    }
    panic!("{name}: no modifier options encode")
}

fn to(mut i: Instruction, d: u8) -> Instruction {
    i.dest = Some(d);
    i
}

fn sr(mut i: Instruction, r: u8) -> Instruction {
    i.staging = Some(r);
    i
}

fn tp(f: Option<Instruction>, a: Option<Instruction>) -> Tuple {
    Tuple { fau_idx: 0, fma: f, add: a }
}

fn fau(mut t: Tuple, idx: u8) -> Tuple {
    t.fau_idx = idx;
    t
}

/// A clause that goes on to the next (no reconvergence, prefetch).
fn flowing(tuples: Vec<Tuple>) -> Clause {
    let mut c = Clause::new(tuples);
    c.flow_control = Flow::Nbtb;
    c.next_clause_prefetch = true;
    c
}

/// One block of these clauses, one program.
fn one_block(clauses: Vec<Clause>) -> Shader {
    Shader { blocks: alloc::vec![Block { clauses, successors: [None, None] }] }
}

use Src::{FauHi, FauLo, PassAdd, Reg, Stage};

/// `n` tuples of arithmetic: each FMA adds two registers (r0-r7, then
/// r40-r47 past four tuples: the 63-x port trick), each ADD adds the FMA's
/// result to the previous ADD's; every result but the last tuple's ADD
/// lands in a register, so the blocks write slot 2 (FMA) and 3 (ADD).
fn arithmetic(n: usize) -> Vec<Tuple> {
    (0..n)
        .map(|i| {
            let i8 = i as u8;
            let base = if i < 4 { 0 } else { 40 };
            let f = to(fma("FADD.f32", &[Reg(base + i8), Reg(base + i8 + 1)]), 10 + i8);
            let a = add("FADD.f32", &[Stage, PassAdd]);
            let a = if i + 1 < n { to(a, 20 + i8) } else { a };
            tp(Some(f), Some(a))
        })
        .collect()
}

/// `n` tuples reading 64-bit constant `w` (`count` of them, distinct values)
/// through the FAU, low and high halves.
fn with_constants(n: usize, count: usize, constants: [u64; 8]) -> Clause {
    let mut tuples = Vec::new();
    for i in 0..n {
        let w = i % count.max(1);
        let f = to(fma("FADD.f32", &[FauLo, FauHi]), 30 + i as u8);
        let t = tp(Some(f), None);
        tuples.push(if count > 0 { fau(t, constant_field(w).unwrap()) } else { t });
    }
    let mut c = Clause::new(tuples);
    c.constants = constants;
    c.constant_count = count as u8;
    c
}

/// Distinct constants with clear low nibbles (the FAU index carries them)
/// and top nibbles zero (no constant mode).
fn plain_constants() -> [u64; 8] {
    let mut c = [0u64; 8];
    for (i, x) in c.iter_mut().enumerate() {
        *x = (0x0123_4567_89ab_cde0u64.rotate_left(8 * i as u32 + 4) & 0x0fff_ffff_ffff_fff0) | (i as u64 + 1) << 8;
    }
    c
}

/// The corpus of layer 2: name, program, whether a blend shader.
fn clause_corpus() -> Vec<(String, Shader, bool)> {
    use alloc::format;
    use alloc::vec;
    let mut v: Vec<(String, Shader, bool)> = Vec::new();
    // Every tuple count: its formats, the Z bit ending the clause.
    for n in 1..=8 {
        v.push((format!("tuples_{n}"), one_block(vec![Clause::new(arithmetic(n))]), false));
    }
    // Every constant layout: per tuple count each count of constants
    // its format table has room for (EC0 alone where it rides free).
    let quads = [1, 1, 1, 2, 2, 3, 3, 2];
    for n in 1..=8usize {
        let ec0 = usize::from(ec0_packed(n));
        let max = ec0 + 2 * quads[n - 1];
        for count in 1..=max.min(n * 2) {
            v.push((
                format!("constants_t{n}_c{count}"),
                one_block(vec![with_constants(n, count, plain_constants())]),
                false,
            ));
        }
    }
    // The constant modes of a constant quadword: M1 = (A1 - B1) mod 16 from
    // the top nibbles of its two constants, and M2 from bits 28-31 when M1
    // is 7 (disassemble.c decode_M). Values whose PC-relative readings are
    // whole quadwords (dump_pc_imm's assertion).
    for (m1, m2) in
        [(0u64, 0u64), (1, 0), (2, 0), (4, 0), (5, 0), (6, 0), (7, 0), (7, 1), (7, 2), (7, 3), (8, 0), (12, 0)]
    {
        let b1 = 3u64;
        let a1 = (b1 + m1) & 0xf;
        let b2 = 1u64;
        let a2 = (b2 + m2) & 0xf;
        let mut k = [0u64; 8];
        k[0] = a1 << 60 | 0x0000_0200_0000_0100 | a2 << 28;
        k[1] = b1 << 60 | 0x0000_0300_0000_0400 | b2 << 28;
        v.push((format!("mode_m1_{m1}_m2_{m2}"), one_block(vec![with_constants(4, 2, k)]), false));
    }
    // The M field of EC0 (tuple counts 3 and 6): PC-relative (4) on a branch.
    // Messages: each header type, the next clause's in the header before.
    let msgs = [
        (MessageType::Varying, add("LD_VAR_IMM", &[Reg(0)])),
        (MessageType::Attribute, add("LD_ATTR_IMM", &[Reg(0), Reg(1)])),
        (MessageType::Tex, add("TEXS_2D.f32", &[Reg(0), Reg(1)])),
        (MessageType::Vartex, add("VAR_TEX.f32", &[])),
        (MessageType::Load, add("LOAD.i32", &[Reg(0), Reg(1)])),
        (MessageType::Store, sr(add("STORE.i32", &[Reg(0), Reg(1)]), 8)),
        (MessageType::Atomic, add("MOV.i32", &[Reg(0)])),
        (MessageType::Barrier, add("BARRIER", &[])),
        (MessageType::Tile, add("LD_TILE", &[Reg(0), Reg(1), FauLo])),
        (MessageType::ZStencil, add("ZS_EMIT", &[Reg(0), Reg(1), Reg(2)])),
        (MessageType::Atest, to(add("ATEST", &[Reg(0), FauLo]), 60)),
        (MessageType::Job, add("KABOOM", &[Reg(0)])),
        (MessageType::Bit64, add("MOV.i32", &[Reg(0)])),
        (MessageType::Blend, sr(to(add("BLEND", &[Reg(0), FauLo, FauHi]), 48), 0)),
    ];
    for (m, a) in msgs {
        let a = if a.op().staging.write && a.dest.is_none() { to(a, 12) } else { a };
        let mut c0 = flowing(vec![tp(Some(fma("MOV.i32", &[Reg(5)])), None)]);
        c0.scoreboard_id = 0;
        let mut c1 = flowing(vec![fau(tp(None, Some(a)), 0x80 | 3)]);
        c1.message_type = m;
        c1.scoreboard_id = 2;
        c1.dependencies = 1 << 1;
        let c2 = Clause::new(vec![tp(Some(fma("MOV.i32", &[Reg(12)])), None)]);
        v.push((format!("message_{m:?}"), one_block(vec![c0, c1, c2]), m == MessageType::Blend && false));
    }
    // A blend return in a fragment shader: BLEND then another clause.
    {
        let mut c0 = flowing(vec![fau(tp(None, Some(sr(to(add("BLEND", &[Reg(0), FauLo, FauHi]), 48), 0))), 8)]);
        c0.message_type = MessageType::Blend;
        c0.dependencies = 0xc0;
        let c1 = Clause::new(vec![tp(None, Some(add("MOV.i32", &[Reg(48)])))]);
        let mut b = one_block(vec![c0, c1]);
        b.blocks[0].clauses[0].tuples[0].add.as_mut().unwrap().blend_target = 2;
        v.push(("blend_return".into(), b, false));
        let mut c = one_block(vec![b_clause_blend_shader()]);
        c.blocks[0].clauses[0].message_type = MessageType::Blend;
        v.push(("blend_shader".into(), c, true));
    }
    // Staging: read (STORE), written (LOAD), read and written in one clause
    // after another, ATEST's double write.
    {
        let mut c0 =
            flowing(vec![tp(Some(fma("MOV.i32", &[Reg(3)])), Some(to(add("LOAD.i32", &[Reg(1), Reg(2)]), 16)))]);
        c0.message_type = MessageType::Load;
        let mut c1 = flowing(vec![tp(None, Some(sr(add("STORE.i32", &[Reg(1), Reg(2)]), 16)))]);
        c1.message_type = MessageType::Store;
        c1.staging_barrier = true;
        c1.dependencies = 1;
        c1.scoreboard_id = 1;
        let mut c2 = Clause::new(vec![tp(None, Some(to(add("ATEST", &[Reg(60), FauLo]), 60)))]);
        c2.tuples[0].fau_idx = 5;
        c2.message_type = MessageType::Atest;
        c2.dependencies = 2 | 0x40;
        v.push(("staging".into(), one_block(vec![c0, c1, c2]), false));
    }
    // Header bits: td, flush to zero, every scoreboard slot, waits.
    for slot in 0..8u8 {
        let mut c0 = flowing(arithmetic(2));
        c0.td = slot % 2 == 0;
        c0.ftz = slot % 3 == 0;
        c0.scoreboard_id = slot;
        let mut c1 = Clause::new(arithmetic(1));
        c1.dependencies = 1 << slot | 1;
        c1.staging_barrier = slot == 7;
        v.push((format!("header_{slot}"), one_block(vec![c0, c1]), false));
    }
    v.push(("branches".into(), branches(), false));
    for n in [2usize, 3, 4, 5, 6, 7, 8] {
        v.push((format!("branch_t{n}"), branch_at(n), false));
    }
    v
}

/// A blend shader's last clause: BLEND's work, then the return (a JUMP to
/// a register).
fn b_clause_blend_shader() -> Clause {
    let mut c =
        Clause::new(vec![tp(Some(fma("FADD.f32", &[Reg(0), Reg(4)])), None), tp(None, Some(add("JUMP", &[Reg(48)])))]);
    c.flow_control = Flow::Nbtb;
    c
}

/// A conditional branch on r1 to block `target` from a clause of `n`
/// tuples: the offset is the PC-relative constant's high half, read
/// through the FAU (constant 0, or 1 where EC0 has no M field: 5 and 8
/// tuples; bi_apply_constant_modifiers), with M1 = 4 (A1 = B1 + 4) or, for
/// EC0 of 3 and 6 tuples, M = 4.
fn branch_clause(n: usize, conditional: bool) -> Clause {
    let mut tuples = arithmetic(n - 1);
    if let Some(last) = tuples.last_mut() {
        last.add.as_mut().unwrap().dest = Some(25);
    }
    let br = if conditional { add("BRANCHZ.i32", &[Reg(1), FauHi]) } else { add("JUMP", &[FauHi]) };
    let ec0 = ec0_packed(n);
    let idx = if ec0 && (n == 5 || n == 8) { 1 } else { 0 };
    tuples.push(fau(tp(None, Some(br)), constant_field(idx).unwrap()));
    let mut c = Clause::new(tuples);
    c.flow_control = Flow::NbtbPc;
    c.next_clause_prefetch = conditional;
    c.pcrel_idx = Some(idx as u8);
    if ec0 && idx == 0 {
        c.constant_count = 1;
    } else {
        // The pair holding the PC-relative constant: A1 = B1 + 4.
        c.constants[idx] = 4 << 60;
        c.constants[idx + 1] = 0;
        c.constant_count = (idx + 2) as u8;
    }
    c
}

/// Blocks: 0 branches forward to 2 (or falls into 1), 1 ends the program
/// early, 2 jumps back to 1 when its condition holds, then 3 jumps back to
/// 0's successor 1 unconditionally and 4 ends.
fn branches() -> Shader {
    let b = |clauses: Vec<Clause>, s0: Option<usize>, s1: Option<usize>| Block { clauses, successors: [s0, s1] };
    let mut c0 = branch_clause(2, true);
    c0.branch_target = Some(2);
    let mut end1 = Clause::new(arithmetic(1));
    end1.dependencies = 1;
    let mut c2a = flowing(arithmetic(3));
    c2a.dependencies = 2;
    let mut c2 = branch_clause(4, true);
    c2.branch_target = Some(1);
    let mut c3 = branch_clause(3, false);
    c3.branch_target = Some(1);
    let c4 = Clause::new(arithmetic(1));
    Shader {
        blocks: alloc::vec![
            b(alloc::vec![c0], Some(1), Some(2)),
            b(alloc::vec![end1], None, None),
            b(alloc::vec![c2a, c2], Some(3), Some(1)),
            b(alloc::vec![c3], Some(1), None),
            b(alloc::vec![c4], None, None),
        ],
    }
}

/// A forward and a backward branch from a clause of `n` tuples.
fn branch_at(n: usize) -> Shader {
    let mut c0 = branch_clause(n, true);
    c0.branch_target = Some(2);
    let c1 = flowing(arithmetic(2));
    let mut c2 = branch_clause(n, true);
    c2.branch_target = Some(1);
    let c3 = Clause::new(arithmetic(1));
    Shader {
        blocks: alloc::vec![
            Block { clauses: alloc::vec![c0], successors: [Some(1), Some(2)] },
            Block { clauses: alloc::vec![c1], successors: [Some(2), None] },
            Block { clauses: alloc::vec![c2], successors: [Some(3), Some(1)] },
            Block { clauses: alloc::vec![c3], successors: [None, None] },
        ],
    }
}

/// disassemble.c `dump_header`.
fn header_text(h: &Header) -> String {
    use core::fmt::Write;
    let flow = ["eos", "nbb br_pc", "nbb r_uncond", "nbb", "bb r_uncond", "bb", "we r_uncond", "we"];
    let msg = |m: u8| match m {
        0 => "",
        1 => "vary",
        2 => "attr",
        3 => "tex",
        4 => "vartex",
        5 => "load",
        6 => "store",
        7 => "atomic",
        8 => "barrier",
        9 => "blend",
        10 => "tile",
        12 => "z_stencil",
        13 => "atest",
        14 => "job",
        15 => "64",
        _ => "XXX reserved",
    };
    let mut s = String::new();
    write!(s, "ds({}) ", h.dependency_slot).unwrap();
    if h.staging_barrier {
        s.push_str("osrb ");
    }
    write!(s, "{} ", flow[h.flow_control as usize]).unwrap();
    if h.flush_to_zero == 2 {
        s.push_str("ftz_hsa ");
    }
    if h.message_type != 0 {
        write!(s, "{} ", msg(h.message_type)).unwrap();
    }
    if h.terminate_discarded_threads {
        s.push_str("td ");
    }
    if h.next_clause_prefetch {
        s.push_str("ncph ");
    }
    if h.next_message_type != 0 {
        write!(s, "next_{} ", msg(h.next_message_type)).unwrap();
    }
    if h.dependency_wait != 0 {
        let slots: Vec<String> =
            (0..8).filter(|i| h.dependency_wait & (1 << i) != 0).map(|i| alloc::format!("{i}")).collect();
        write!(s, "dwb({}) ", slots.join(", ")).unwrap();
    }
    s
}

/// disassemble.c `dump_regs` of a block as the packer assigned it.
fn regs_text(r: &Registers) -> String {
    use core::fmt::Write;
    let mut s = String::from("    # ");
    if r.enabled[0] {
        write!(s, "slot 0: r{} ", r.slot[0]).unwrap();
    }
    if r.enabled[1] {
        write!(s, "slot 1: r{} ", r.slot[1]).unwrap();
    }
    let unit = if r.slot23.slot3_fma { "FMA" } else { "ADD" };
    match r.slot23.slot2 {
        RegOp::Write => write!(s, "slot 2: r{} (write FMA) ", r.slot[2]).unwrap(),
        RegOp::Read => write!(s, "slot 2: r{} (read) ", r.slot[2]).unwrap(),
        _ => {}
    }
    if r.slot23.slot3 == RegOp::Write {
        write!(s, "slot 3: r{} (write {unit}) ", r.slot[3]).unwrap();
    }
    if r.fau_idx != 0 {
        write!(s, "fau {:X} ", r.fau_idx).unwrap();
    }
    s
}

/// What the packer should have written of each clause of a program, in
/// layout order, derived from the program here (not from the packer's
/// bytes): quadword offset, header, per tuple the register block and its
/// text, the instruction mnemonics and destinations, the branch's target
/// offset, the constants Mesa's disassembler decodes.
struct Expect {
    offset: usize,
    header: Header,
    tuples: Vec<(Registers, String, String, String)>,
    branch_to: Option<usize>,
    constants: Vec<u64>,
}

fn expectations(sh: &Shader, target: &Target) -> Vec<Expect> {
    let quads = |c: &Clause| clause_quadwords(c.tuples.len(), usize::from(c.constant_count));
    let mut starts = Vec::new();
    let mut q = 0;
    for b in &sh.blocks {
        starts.push(q);
        for c in &b.clauses {
            q += quads(c);
        }
    }
    let first_of = |b: Option<usize>| b.and_then(|b| sh.blocks[b..].iter().find_map(|x| x.clauses.first()));
    let mut out = Vec::new();
    let mut q = 0;
    for (bi, b) in sh.blocks.iter().enumerate() {
        for (ci, c) in b.clauses.iter().enumerate() {
            let last = ci + 1 == b.clauses.len();
            let (n1, n2) = if last {
                (first_of(b.successors[0]), first_of(b.successors[1]))
            } else {
                (Some(&b.clauses[ci + 1]), None)
            };
            let staging = c
                .tuples
                .iter()
                .filter_map(|t| t.add.as_ref())
                .filter_map(|a| {
                    if a.op().staging.read {
                        a.staging
                    } else if a.op().staging.write {
                        a.dest
                    } else {
                        None
                    }
                })
                .next_back()
                .unwrap_or(0);
            let header = Header {
                flush_to_zero: if c.ftz { 2 } else { 0 },
                flow_control: if n1.is_none() && n2.is_none() { 0 } else { c.flow_control as u8 },
                terminate_discarded_threads: c.td,
                next_clause_prefetch: c.next_clause_prefetch && n1.is_some(),
                staging_barrier: n1.is_some_and(|x| x.staging_barrier) || n2.is_some_and(|x| x.staging_barrier),
                staging_register: staging,
                dependency_wait: n1.map_or(0, |x| x.dependencies)
                    | n2.map_or(0, |x| x.dependencies)
                    | if c.message_type == MessageType::Barrier { 0x80 } else { 0 },
                dependency_slot: c.scoreboard_id,
                message_type: c.message_type as u8,
                next_message_type: n1.map_or(0, |x| x.message_type as u8),
                ..Header::default()
            };
            let n = c.tuples.len();
            let mut tuples = Vec::new();
            for i in 0..n {
                let prev = &c.tuples[if i == 0 { n } else { i } - 1];
                let r = assign_slots(&c.tuples[i], prev, i == 0, Loc::default()).unwrap();
                let next = &c.tuples[(i + 1) % n];
                let _ = next;
                let t = &c.tuples[i];
                let fma_text = match &t.fma {
                    None => "*NOP t0".into(),
                    Some(f) => {
                        alloc::format!("*{} {}", f.op().name, f.dest.map_or("t0".into(), |d| alloc::format!("r{d}:t0")))
                    }
                };
                let add_text = match &t.add {
                    None => "+NOP t1".into(),
                    Some(a) => {
                        let slot_dest = a.dest.filter(|_| !a.op().staging.write || a.op().name == "ATEST");
                        alloc::format!(
                            "+{} {}",
                            a.op().name,
                            slot_dest.map_or("t1".into(), |d| alloc::format!("r{d}:t1"))
                        )
                    }
                };
                tuples.push((r, regs_text(&r), fma_text, add_text));
            }
            let mut constants = c.constants;
            let branch_to = if last { c.branch_target.map(|t| starts[t]) } else { None };
            if let Some(t) = branch_to {
                let bytes = (t as i64 - q as i64) * 16;
                constants[c.pcrel_idx.unwrap() as usize] |= u64::from(bytes as u32 & 0x0fff_ffff) << 32;
            }
            let ec0 = ec0_packed(n);
            let cc = usize::from(c.constant_count).max(usize::from(ec0));
            let cq = (cc - usize::from(ec0)).div_ceil(2);
            let shown = usize::from(ec0) + 2 * cq;
            let _ = (bi, target);
            out.push(Expect {
                offset: q,
                header,
                tuples,
                branch_to,
                constants: constants[..shown].iter().map(|k| k & !0xf).collect(),
            });
            q += quads(c);
        }
    }
    out
}

/// Mesa's text of one program against what it should read.
fn check_text(name: &str, text: &[&str], exp: &[Expect]) -> Result<(), String> {
    use alloc::format;
    let mut lines = text.iter().map(|l| l.strip_prefix('\t').unwrap_or(l)).peekable();
    for e in exp {
        let want = format!("clause_{}:", e.offset);
        let l = lines.next().ok_or("text ends early")?;
        if l != want {
            return Err(format!("{name}: {l:?} where {want:?}"));
        }
        let mut body = Vec::new();
        for l in lines.by_ref() {
            if l.is_empty() {
                break;
            }
            body.push(l);
        }
        let hdr = body.iter().find_map(|l| l.strip_prefix("# header: ")).ok_or("no header line")?;
        let want_bits = format!("{:012x}", e.header.bits());
        if hdr != want_bits {
            return Err(format!("{name} clause_{}: header {hdr} where {want_bits}", e.offset));
        }
        let ht = header_text(&e.header);
        if !body.contains(&ht.as_str()) {
            return Err(format!("{name} clause_{}: no header text {ht:?}", e.offset));
        }
        let regs: Vec<&&str> =
            body.iter().filter(|l| l.starts_with("    # ") && !l.starts_with("    # regs: ")).collect();
        let fmas: Vec<&&str> = body.iter().filter(|l| l.starts_with("    *")).collect();
        let adds: Vec<&&str> = body.iter().filter(|l| l.starts_with("    +")).collect();
        if regs.len() != e.tuples.len() || fmas.len() != e.tuples.len() || adds.len() != e.tuples.len() {
            return Err(format!("{name} clause_{}: {} tuples read", e.offset, fmas.len()));
        }
        for (i, (_, rt, ft, at)) in e.tuples.iter().enumerate() {
            let pre = |l: &str, w: &str| {
                let (mn, rest) = l.trim_start().split_once(' ').unwrap_or((l.trim_start(), ""));
                let (wmn, wdest) = w.split_once(' ').unwrap();
                let base = mn.split('.').next().unwrap();
                let wbase = wmn.split('.').next().unwrap();
                base == wbase && rest.split([',', ' ']).next() == Some(wdest)
            };
            if *regs[i] != rt.as_str() {
                return Err(format!("{name} clause_{} tuple {i}: {:?} where {rt:?}", e.offset, regs[i]));
            }
            if !pre(fmas[i], ft) || !pre(adds[i], at) {
                return Err(format!(
                    "{name} clause_{} tuple {i}: {:?} {:?} where {ft:?} {at:?}",
                    e.offset, fmas[i], adds[i]
                ));
            }
        }
        if let Some(t) = e.branch_to {
            let want = format!("clause_{t}");
            if !adds.iter().chain(fmas.iter()).any(|l| l.split([' ', ',']).any(|w| w == want)) {
                return Err(format!("{name} clause_{}: no branch to {want}", e.offset));
            }
        }
        let consts: Vec<u64> = body
            .iter()
            .filter_map(|l| l.strip_prefix("# const"))
            .map(|l| u64::from_str_radix(l.split_once(": ").unwrap().1, 16).unwrap())
            .collect();
        let want: Vec<u64> = e.constants.iter().flat_map(|k| [k & 0xffff_ffff, k >> 32]).collect();
        if consts != want {
            return Err(format!("{name} clause_{}: constants {consts:x?} where {want:x?}", e.offset));
        }
    }
    if let Some(l) = lines.next() {
        return Err(format!("{name}: more text: {l:?}"));
    }
    Ok(())
}

#[test]
fn clause_corpus_reads_back_in_mesa() {
    use alloc::collections::BTreeMap;
    let corpus = clause_corpus();
    let mut packed = Vec::new();
    for (name, sh, blend) in &corpus {
        let target = Target::for_gpu_id(0x7093_0000, *blend);
        let mut out = Vec::new();
        pack_program(sh, &target, &mut out).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let hex: String = out.iter().map(|b| alloc::format!("{b:02x}")).collect();
        packed.push((name.clone(), hex, expectations(sh, &target)));
    }
    if let Ok(path) = std::env::var("YAKOGL_BIFROST_CLAUSE_PROGRAMS") {
        let text: String = packed.iter().map(|(n, h, _)| alloc::format!("code {n} {h}\n")).collect();
        std::fs::write(path, text).unwrap();
    }
    let mut fixture: BTreeMap<&str, (&str, Vec<&str>)> = BTreeMap::new();
    let mut cur = None;
    for l in CLAUSES.lines() {
        if let Some(rest) = l.strip_prefix("code ") {
            let (n, h) = rest.split_once(' ').unwrap();
            fixture.insert(n, (h, Vec::new()));
            cur = Some(n);
        } else if l.starts_with('\t') {
            fixture.get_mut(cur.unwrap()).unwrap().1.push(l);
        }
    }
    let mut failed = Vec::new();
    for (name, hex, exp) in &packed {
        let Some((h, text)) = fixture.get(name.as_str()) else {
            failed.push(alloc::format!("{name}: not in the fixture"));
            continue;
        };
        if h != hex {
            failed.push(alloc::format!("{name}: the fixture's bytes are not these"));
            continue;
        }
        if let Err(e) = check_text(name, text, exp) {
            failed.push(e);
        }
    }
    for f in &failed {
        std::eprintln!("{f}");
    }
    assert!(failed.is_empty(), "{} of {} programs", failed.len(), packed.len());
    assert_eq!(fixture.len(), packed.len(), "the fixture has programs the corpus does not");
}

// ---- The refusals, each by name ----

fn pack1(sh: &Shader) -> Result<Program, PackError> {
    pack_program(sh, &Target::for_gpu_id(0x7093_0000, false), &mut Vec::new())
}

fn one(tuples: Vec<Tuple>) -> Shader {
    one_block(alloc::vec![Clause::new(tuples)])
}

#[test]
fn clause_refusals() {
    use alloc::vec;
    let at0 = Loc { block: 0, clause: 0, tuple: None };
    let t0 = Loc { tuple: Some(0), ..at0 };
    let mov = |r: u8| tp(Some(fma("MOV.i32", &[Reg(r)])), None);
    // No tuple, nine tuples.
    assert_eq!(pack1(&one(vec![])), Err(PackError::TupleCount { at: at0 }));
    assert_eq!(pack1(&one(vec![mov(0); 9])), Err(PackError::TupleCount { at: at0 }));
    // A register past r63, as a source and as a destination.
    assert_eq!(pack1(&one(vec![mov(64)])), Err(PackError::Register { at: t0, reg: 64 }));
    assert_eq!(
        pack1(&one(vec![tp(Some(to(fma("MOV.i32", &[Reg(0)]), 70)), None)])),
        Err(PackError::Register { at: t0, reg: 70 })
    );
    // Four registers read in one tuple.
    let four = tp(Some(fma("FMA.f32", &[Reg(0), Reg(1), Reg(2)])), Some(add("MOV.i32", &[Reg(3)])));
    assert_eq!(pack1(&one(vec![four])), Err(PackError::NoPort { at: t0, reg: 3 }));
    // Three reads, and the previous tuple writes both slots 2 and 3.
    let w2 = tp(Some(to(fma("MOV.i32", &[Reg(0)]), 5)), Some(to(add("MOV.i32", &[Reg(1)]), 6)));
    let r3 = tp(Some(fma("FMA.f32", &[Reg(0), Reg(1), Reg(2)])), None);
    assert_eq!(
        pack1(&one(vec![mov(9), w2, r3])),
        Err(PackError::ReadAndWriteSlot2 { at: Loc { tuple: Some(2), ..at0 } })
    );
    // The last tuple writes both: the first tuple's mode has bit 3.
    assert_eq!(pack1(&one(vec![mov(9), w2])), Err(PackError::FirstTupleMode { at: t0 }));
    // Slot 2 reads the register slot 3 writes (not the first tuple).
    let wr5 = tp(None, Some(to(add("MOV.i32", &[Reg(1)]), 5)));
    let r5 = tp(Some(fma("FMA.f32", &[Reg(0), Reg(1), Reg(5)])), None);
    assert_eq!(
        pack1(&one(vec![mov(9), wr5, r5])),
        Err(PackError::Slots23 { at: Loc { tuple: Some(2), ..at0 }, equal: false })
    );
    // A staging register read and written that is not the destination;
    // the same register packs.
    let mut texc = sr(to(add("TEXC", &[Reg(0), Reg(1), FauLo]), 8), 4);
    assert_eq!(pack1(&one(vec![tp(None, Some(texc))])), Err(PackError::StagingNotDest { at: t0 }));
    texc.dest = Some(4);
    assert!(pack1(&one(vec![tp(None, Some(texc))])).is_ok());
    // CLPER by the GPU's quirk.
    let clper_old = tp(None, Some(add("CLPER_OLD.i32", &[Reg(0), Reg(1)])));
    let clper = tp(None, Some(add("CLPER.i32", &[Reg(0), Reg(1)])));
    assert_eq!(pack1(&one(vec![clper])), Err(PackError::Clper { at: t0 }));
    let g52 = Target::for_gpu_id(0x7212_0000, false);
    assert!(!g52.limited_clper);
    assert_eq!(pack_program(&one(vec![clper_old]), &g52, &mut Vec::new()), Err(PackError::Clper { at: t0 }));
    assert!(pack1(&one(vec![clper_old])).is_ok());
    // Constants past the layout: two quadwords for one or two tuples.
    let mut c = with_constants(2, 3, plain_constants());
    assert_eq!(pack1(&one_block(vec![c.clone()])), Err(PackError::Constants { at: at0 }));
    c.constant_count = 9;
    assert_eq!(pack1(&one_block(vec![c])), Err(PackError::Constants { at: at0 }));
    // A scoreboard slot past 7.
    let mut c = Clause::new(vec![mov(0)]);
    c.scoreboard_id = 8;
    assert_eq!(pack1(&one_block(vec![c])), Err(PackError::HeaderField { at: at0 }));
    // A branch with no PC-relative constant, a PC-relative index past 7.
    let mut br = branch_clause(2, false);
    br.branch_target = Some(0);
    br.pcrel_idx = None;
    assert_eq!(pack1(&one_block(vec![br.clone()])), Err(PackError::PcrelIdx { at: at0 }));
    br.pcrel_idx = Some(8);
    assert_eq!(pack1(&one_block(vec![br.clone()])), Err(PackError::PcrelIdx { at: at0 }));
    // A branch or successor to no block.
    br.pcrel_idx = Some(0);
    br.branch_target = Some(3);
    assert_eq!(pack1(&one_block(vec![br.clone()])), Err(PackError::NoBlock { at: at0, block: 3 }));
    let mut sh = one(vec![mov(0)]);
    sh.blocks[0].successors[1] = Some(1);
    assert_eq!(pack1(&sh), Err(PackError::NoBlock { at: at0, block: 1 }));
    // A branch on a clause that is not its block's last.
    br.branch_target = Some(0);
    let sh = one_block(vec![br.clone(), Clause::new(vec![mov(0)])]);
    assert_eq!(pack1(&sh), Err(PackError::BranchNotLast { at: at0 }));
    // A branch to its own block after a block with clauses; the same
    // branch in the first block packs (Mesa's offset is right there).
    let sh = Shader {
        blocks: vec![
            Block { clauses: vec![Clause::new(vec![mov(0)])], successors: [Some(1), None] },
            Block {
                clauses: vec![{
                    let mut b = br.clone();
                    b.branch_target = Some(1);
                    b
                }],
                successors: [Some(1), None],
            },
        ],
    };
    assert_eq!(pack1(&sh), Err(PackError::SelfBranch { at: Loc { block: 1, clause: 0, tuple: None } }));
    assert!(pack1(&one_block(vec![br.clone()])).is_ok());
    // The last clause of a block with its last two tuples empty.
    let sh = one(vec![mov(0), tp(None, None), tp(None, None)]);
    assert_eq!(pack1(&sh), Err(PackError::NoLastInstruction { at: at0 }));
    assert!(pack1(&one(vec![mov(0), tp(None, None)])).is_ok());
    // Two blend returns for one render target, one for target 8.
    let blend = |t: u8| {
        let mut b = sr(to(add("BLEND", &[Reg(0), FauLo, FauHi]), 48), 0);
        b.blend_target = t;
        let mut c = Clause::new(vec![tp(None, Some(b))]);
        c.message_type = MessageType::Blend;
        c
    };
    let tail = || Clause::new(vec![mov(0)]);
    let sh = one_block(vec![blend(1), blend(1), tail()]);
    assert_eq!(pack1(&sh), Err(PackError::BlendReturn { at: Loc { clause: 1, ..at0 }, target: 1 }));
    let sh = one_block(vec![blend(8), tail()]);
    assert_eq!(pack1(&sh), Err(PackError::BlendReturn { at: at0, target: 8 }));
    let p = pack1(&one_block(vec![blend(1), tail()])).unwrap();
    assert_eq!(p.packed.blend_returns, vec![(1, 16)]);
    // An op on the other unit's slot; an encoder refusal.
    let f = fma("MOV.i32", &[Reg(0)]);
    assert_eq!(pack1(&one(vec![tp(None, Some(f))])), Err(PackError::Unit { at: t0, op: f.op }));
    let r = pack1(&one(vec![tp(Some(add("MOV.i32", &[Reg(0)])), None)]));
    assert!(matches!(r, Err(PackError::Unit { .. })), "{r:?}");
    let mut fa = fma("FADD.f32", &[Reg(0), Reg(1)]);
    fa.mods[0] = 0xff;
    let r = pack1(&one(vec![tp(Some(fa), None)]));
    assert!(matches!(r, Err(PackError::Encode { unit: crate::Unit::Fma, .. })), "{r:?}");
    // The quadword pieces' domains.
    assert_eq!(pack_literal(Subword::Upper(0)), Err(PackError::Subword));
    assert_eq!(pack_upper(Subword::Upper(1), &[PackedTuple::default()]), Err(PackError::Subword));
    assert_eq!(pack_tuple_bits(Subword::Tuple(0), &[PackedTuple::default()], 60, 18), Err(PackError::Subword));
    assert_eq!(pack_format(&mut Vec::new(), 14, &[], 0, 0, 0, true), Err(PackError::Subword));
    // An empty program packs to nothing, without padding.
    let mut out = Vec::new();
    let p = pack_program(&Shader::default(), &Target::for_gpu_id(0x7093_0000, false), &mut out).unwrap();
    assert!(out.is_empty() && p.packed.final_clause == 0);
}
