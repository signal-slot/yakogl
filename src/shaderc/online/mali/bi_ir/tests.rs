// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The BIR model against Mesa's own prints of the arch-7 reference programs
//! (tools/mali/testdata/v7, written by tools/mali/bir_refs.sh: per program
//! variant the print after selection (`prera`), after register allocation
//! (`postra`) and after scheduling (`sched`), and the program's bytes).
//!
//! - Every print reads into a [`Shader`] and prints back to its bytes.
//! - Every scheduled print, as the clause packer's input, packs to the
//!   program's bytes. Three fields the print does not have are taken from the
//!   bytes through the clause unpacker (yakogl-mali-bifrost-isa
//!   `clause_unpack`, which its own tests check against Mesa's
//!   disassembler): each tuple's FAU index, each clause's flush-to-zero and
//!   the constant word after its last (lib.rs).
//!   The message type, which the print does not have either, is derived
//!   ([`Instr::message_type`]) and checked against the bytes'.

use std::path::PathBuf;
use std::string::String;
use std::vec::Vec;

use yakogl_mali_bifrost_isa::clause::{pack_program, Target};
use yakogl_mali_bifrost_isa::clause_unpack::unpack;

use crate::*;

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

fn v7_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../../tools/mali/testdata/v7")
}

/// The files of the directory with this suffix, sorted: (stem, text).
fn refs(suffix: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(v7_dir())
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            let n = p.file_name()?.to_str()?.to_string();
            let stem = n.strip_suffix(suffix)?.to_string();
            Some((stem, std::fs::read_to_string(&p).unwrap()))
        })
        .collect();
    out.sort();
    out
}

fn first_diff(a: &str, b: &str) -> String {
    for (n, (x, y)) in a.split('\n').zip(b.split('\n')).enumerate() {
        if x != y {
            return format!("line {}: mesa {x:?}, ours {y:?}", n + 1);
        }
    }
    format!("lengths {} and {}", a.len(), b.len())
}

#[test]
fn mesa_bir_prints_read_and_print_back() {
    let all = refs(".bir");
    let mut fails = Vec::new();
    let mut instrs = 0;
    for (stem, text) in &all {
        match parse::shader(text) {
            Err(e) => fails.push(format!("{stem}: line {}: {}", e.line, e.what)),
            Ok(s) => {
                instrs += s.blocks.iter().map(|b| b.instrs.len()).sum::<usize>();
                let back = print::shader(&s);
                if &back != text {
                    fails.push(format!("{stem}: {}", first_diff(text, &back)));
                }
            }
        }
    }
    assert!(fails.is_empty(), "{} of {} prints:\n{}", fails.len(), all.len(), fails.join("\n"));
    // the corpus is there: 24 pairs, three prints of two or three variants
    assert!(all.len() >= 144 && instrs > 0, "{} prints", all.len());
}

#[test]
fn mesa_scheduled_prints_pack_to_mesa_bytes() {
    let codes: std::collections::BTreeMap<String, String> = refs(".code").into_iter().collect();
    let scheds = refs(".sched.bir");
    let mut fails = Vec::new();
    let mut packed = 0;
    for (stem, text) in &scheds {
        let code = hex(codes.get(stem).unwrap_or_else(|| panic!("{stem}: no .code")).trim());
        if code.is_empty() {
            // an empty program (an IDVS varying variant without varyings)
            continue;
        }
        match pack_one(stem, text, &code) {
            Ok(()) => packed += 1,
            Err(e) => fails.push(format!("{stem}: {e}")),
        }
    }
    assert!(fails.is_empty(), "{} of {} programs:\n{}", fails.len(), scheds.len(), fails.join("\n"));
    assert!(packed >= 48, "{packed} programs packed");
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn pack_one(stem: &str, text: &str, code: &[u8]) -> Result<(), String> {
    let mut s = parse::shader(text).map_err(|e| format!("line {}: {}", e.line, e.what))?;
    s.gpu_id = G31;
    s.stage = if stem.ends_with(".fs") { Stage::Fragment } else { Stage::Vertex };
    // the fields the print leaves out, from the bytes
    let un = unpack(code, 0)?;
    let theirs: Vec<&yakogl_mali_bifrost_isa::clause::Clause> =
        un.shader.blocks.iter().flat_map(|b| b.clauses.iter()).collect();
    let ours: Vec<&mut Clause> = s.blocks.iter_mut().flat_map(|b| b.clauses.iter_mut()).collect();
    if ours.len() != theirs.len() {
        return Err(format!("{} clauses printed, {} in the bytes", ours.len(), theirs.len()));
    }
    for (k, (c, t)) in ours.into_iter().zip(theirs).enumerate() {
        if c.tuples.len() != t.tuples.len() {
            return Err(format!("clause {k}: {} tuples printed, {} in the bytes", c.tuples.len(), t.tuples.len()));
        }
        for (a, b) in c.tuples.iter_mut().zip(&t.tuples) {
            a.fau_idx = b.fau_idx;
            // a BLEND's render target, which the scheduled print does not
            // give (its descriptor is `fau.x`): the tuple's FAU index is
            // the descriptor's entry BIR_FAU_BLEND_0 + target
            // (bi_schedule.c:849-854, bifrost_compile.c:1626-1631,
            // 1694-1701)
            if let Some(add) = a.add.as_mut().filter(|i| i.op == opc::BLEND) {
                if (fau::BLEND_0..fau::BLEND_0 + 8).contains(&u32::from(b.fau_idx)) {
                    add.blend_target = u32::from(b.fau_idx) - fau::BLEND_0;
                }
            }
        }
        c.ftz = t.ftz;
        // The bytes hold the printed constants (the PC-relative one fixed up
        // to its branch's distance; the low four bits of each are in the FAU
        // index of the tuple that reads it), and the unpacker reads as many as their
        // quadwords have room for: the word after an odd count, or the
        // embedded constant 0 a clause without constants leaves zero.
        let n = c.constant_count as usize;
        let same = (0..n).all(|i| c.pcrel_idx == Some(i as u32) || c.constants[i] >> 4 == t.constants[i] >> 4);
        if (t.constant_count as usize) < n || !same {
            return Err(format!(
                "clause {k}: constants {:x?} printed, {:x?} in the bytes",
                &c.constants[..n],
                &t.constants[..t.constant_count as usize]
            ));
        }
        c.constants[n..].copy_from_slice(&t.constants[n..]);
        let derived = c
            .tuples
            .iter()
            .flat_map(|t| [&t.fma, &t.add])
            .flatten()
            .map(Instr::message_type)
            .find(|m| *m != MessageType::None)
            .unwrap_or(MessageType::None);
        if derived != t.message_type {
            return Err(format!("clause {k}: message {derived:?}, the bytes' {:?}", t.message_type));
        }
    }
    let input = to_clause::shader(&s)?;
    let mut out = Vec::new();
    pack_program(&input, &Target::for_gpu_id(G31, false), &mut out).map_err(|e| format!("{e:?}"))?;
    if out.len() < code.len() || out[..code.len()] != *code || out[code.len()..].iter().any(|&b| b != 0) {
        let first = (0..out.len().min(code.len())).find(|&i| out[i] != code[i]).unwrap_or(out.len().min(code.len()));
        let q = first / 16 * 16;
        return Err(format!(
            "differs from byte {first} ({} bytes against {}): quadword {:02x?} against {:02x?}",
            out.len(),
            code.len(),
            &out[q..(q + 16).min(out.len())],
            &code[q..(q + 16).min(code.len())]
        ));
    }
    Ok(())
}

/// TEXC's register format is not printed: a 32-bit result shows only as
/// four destination registers (`32x4`, `r0:r1:r2:r3`), and reads back so, with
/// the count of registers it writes and its print kept.
#[test]
fn texc_register_format_from_the_destination_count() {
    for (line, regs) in [
        ("32x4    %27 = TEXC.lod_mode %25^, %17^, %15^, #0xf0407800, sr_count:1, sr_count_2:0", 4),
        ("32x2    %27 = TEXC.lod_mode %25^, %17^, %15^, #0xf0407800, sr_count:1, sr_count_2:0", 2),
        ("        r0:r1:r2:r3 = TEXC.skip r2, r1, r0, #0xf0507800, sr_count:1, sr_count_2:0", 4),
        ("        r2:r3 = TEXC.skip r2, r1, r0, #0xf0507800, sr_count:1, sr_count_2:0", 2),
    ] {
        let ins = parse::instr(line).unwrap();
        assert_eq!(ins.count_write(0), regs, "{line}");
        let mut out = String::new();
        print::write_instr(&mut out, &ins);
        assert_eq!(out.trim_end_matches('\n'), line);
    }
}
