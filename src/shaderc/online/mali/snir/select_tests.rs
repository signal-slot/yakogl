// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex selection from the shader NIR against Mesa's words.
//!
//! Each committed reference with a `<name>.stderr` (the shim draw's output,
//! `tools/mali/drm_shim_ref.sh run`, whose `BIFROST_MESA_DEBUG=shaders`
//! prints the NIR of each variant at selection, bifrost_compile.c:
//! 4409-4415) gives its vertex variants' NIR: the position variant's first,
//! then the varying variant's (bifrost_nir.c:1299-1305). Each is read
//! ([`super::parse`]), selected ([`super::select::vs_variant`]), finished
//! by `finish_passes_nir` and packed, and its words compared with the
//! reference's (`<name>.expect.json`), with its work registers and preload.
//! The FAU words' values are not compared (they need the program's
//! uniform values, mali/tests.rs `fau_values`).
//!
//! A reference ends `equal` or `refused` (with the refusal), never
//! `differ`: the test fails on any `differ` and prints the counts
//! (docs/notes/mali-shader-nir.md, section 7.2). It pins no count.

extern crate std;
use std::boxed::Box;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::super::tests::{region, Region};
use super::super::{fau, finish_passes_nir, no_psiz_copy, prog, Marks, MAX_CODE_WORDS};
use super::select::{ubo_layout, vs_variant, VsRecord};
use super::{parse, PassError, Stage};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::store;
use crate::shaderc::SHC_STAGE_VERTEX;

/// What one reference gives.
#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    Equal,
    Refused(String),
    Differ(String),
}

/// The vertex dumps of a shim draw's stderr: each `shader:
/// MESA_SHADER_VERTEX` print to the end of its `impl main`, in print order.
pub(super) fn vertex_dumps(stderr: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = stderr;
    while let Some(at) = rest.find("shader: MESA_SHADER_VERTEX\n") {
        let r = &rest[at..];
        let Some(end) = r.find("\n}\n") else { break };
        out.push(&r[..end + 3]);
        rest = &r[end + 3..];
    }
    out
}

fn trim(w: &[u64]) -> Vec<u64> {
    let mut v = w.to_vec();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

/// One variant selected and finished: its words (trimmed of the padding),
/// the words of its copy without the point size store (empty when it has
/// none, mod.rs `no_psiz_copy`), its work registers, preload and record.
struct Program {
    words: Vec<u64>,
    no_psiz: Vec<u64>,
    work_reg_count: u8,
    preload: u64,
    rec: VsRecord,
}

fn refusal(e: PassError) -> String {
    match e {
        PassError::Refused { pass, shape } => format!("{pass}: {shape}"),
        PassError::Mali(m) => format!("{m:?}"),
    }
}

/// Select and finish the variant `dump` shows.
fn variant(
    m: &crate::shaderc::online::ir::Module<'_>,
    dump: &'static str,
    layout: &mut fau::Layout,
    scratch: &Arena<'_>,
) -> Result<Program, String> {
    let mut sh = parse::shader(scratch, Stage::Vertex, dump);
    let ubo = ubo_layout(m, &sh).map_err(refusal)?;
    let mut p = prog(scratch).map_err(|e| format!("{e:?}"))?;
    let rec = vs_variant(&mut p, &mut sh, scratch).map_err(refusal)?;
    let out = scratch.alloc_filled(MAX_CODE_WORDS, 0u64).map_err(|e| format!("{e:?}"))?;
    let mut marks = Marks::default();
    let c = finish_passes_nir(&mut p, layout, false, &ubo, scratch, out, &mut marks).map_err(|e| format!("{e:?}"))?;
    let words = trim(&out[..c.words]);
    let n = no_psiz_copy(&mut p, &mut out[c.words..]).map_err(|e| format!("{e:?}"))?;
    let no_psiz = trim(&out[c.words..c.words + n]);
    Ok(Program { words, no_psiz, work_reg_count: c.work_reg_count, preload: c.preload, rec })
}

/// How `ours` differs from the reference's region `r`, if it does: the
/// words of the program with its point size store or of the copy without
/// it (a reference holds the one its draw ran, mali/tests.rs `vs_ran`),
/// the work registers, the preload.
fn differ(name: &str, ours: &Program, r: &Region) -> Option<String> {
    if ours.words != r.words && ours.no_psiz != r.words {
        let first = ours.words.iter().zip(&r.words).position(|(a, b)| a != b).unwrap_or(ours.words.len());
        return Some(format!(
            "{name}: words differ from word {first} ({} ours, {} reference)",
            ours.words.len(),
            r.words.len()
        ));
    }
    if ours.work_reg_count != r.work_reg_count {
        return Some(format!("{name}: work_reg_count {} ours, {} reference", ours.work_reg_count, r.work_reg_count));
    }
    if ours.preload != r.preload {
        return Some(format!("{name}: preload {:#x} ours, {:#x} reference", ours.preload, r.preload));
    }
    None
}

/// What the test's reader ([`super::parse`]) does not read, and the
/// selection would refuse anyway: a texture look-up (step S14), a loop and
/// a phi (milestone M4), an intrinsic the generated table does not hold,
/// and a uniform of a struct type (the type holds no struct).
fn unread(dump: &str) -> Option<&'static str> {
    const TYPES: [&str; 11] = ["float", "int", "uint", "bool", "vec", "ivec", "uvec", "bvec", "mat", "f16", "sampler"];
    for line in dump.lines() {
        let t = line.trim();
        if t.contains(" = (") && t.contains(")tx") || t.contains(")tex ") {
            return Some("a texture look-up");
        }
        if t.starts_with("loop {") || t.contains(" = phi ") {
            return Some("a loop or a phi");
        }
        if let Some(at) = t.find('@') {
            let name = t[at + 1..].split([' ', '(']).next().unwrap_or("");
            if !super::parse::INTRINSICS.iter().any(|o| o.name() == name) {
                return Some("an intrinsic the generated table does not hold");
            }
        }
        let Some(rest) = line.strip_prefix("decl_var uniform ") else { continue };
        let ty = rest.split(' ').nth(2).filter(|t| !matches!(*t, "highp" | "mediump" | "lowp"));
        let ty = ty.or_else(|| rest.split(' ').nth(3)).unwrap_or("");
        if !TYPES.iter().any(|t| ty.starts_with(t)) {
            return Some("a uniform of a struct type");
        }
    }
    None
}

/// One reference: its vertex shader's GLSL (for the module the uniform
/// block's words map to), its shim stderr and its expect.json.
pub(super) fn reference(vert: &str, stderr: &str, json: &str) -> Verdict {
    let dumps = vertex_dumps(stderr);
    if dumps.is_empty() || dumps.len() > 2 {
        return Verdict::Refused(format!("{} vertex prints", dumps.len()));
    }
    if let Some(why) = dumps.iter().find_map(|d| unread(d)) {
        return Verdict::Refused(format!("the test's reader: {why}"));
    }
    let _k = store::test_keep();
    store::with_scratch(|scratch| {
        let l = match super::super::lower_source(SHC_STAGE_VERTEX, vert.as_bytes(), &[], scratch) {
            Ok(l) => l,
            Err(e) => return Verdict::Refused(format!("the front end: {e:?}")),
        };
        let mut layout = fau::Layout::EMPTY;
        let mut progs = Vec::new();
        for d in &dumps {
            let d: &'static str = Box::leak(d.to_string().into_boxed_str());
            match variant(&l.module, d, &mut layout, scratch) {
                Ok(p) => progs.push(p),
                Err(e) => return Verdict::Refused(e),
            }
        }
        let Some(rp) = region(json, "vs.position") else { return Verdict::Refused("no vs.position".into()) };
        if let Some(e) = differ("vs.position", &progs[0], &rp) {
            return Verdict::Differ(e);
        }
        match (progs.get(1).filter(|p| !p.words.is_empty()), region(json, "vs.varying")) {
            (None, None) => {}
            (Some(p), Some(rv)) => {
                if let Some(e) = differ("vs.varying", p, &rv) {
                    return Verdict::Differ(e);
                }
            }
            (p, _) => {
                return Verdict::Differ(format!("a varying program ours: {}, reference: {}", p.is_some(), !p.is_some()))
            }
        }
        Verdict::Equal
    })
    .expect("the scratch arena is free")
}

/// The record of fbload_fbload's position variant: attribute 0 from
/// record 0, the four position words, no point size, no varying.
#[test]
fn the_record_of_fbload_is_its_nir() {
    let dumps = vertex_dumps(include_str!("../../../../../tools/mali/testdata/fbload_fbload.stderr"));
    let vert = include_str!("../../../../../tools/mali/testdata/fbload_fbload.vert");
    let _k = store::test_keep();
    store::with_scratch(|scratch| {
        let l = super::super::lower_source(SHC_STAGE_VERTEX, vert.as_bytes(), &[], scratch).unwrap();
        let mut layout = fau::Layout::EMPTY;
        let d: &'static str = Box::leak(dumps[0].to_string().into_boxed_str());
        let p = variant(&l.module, d, &mut layout, scratch).unwrap();
        assert_eq!(&p.rec.attributes[..p.rec.nattr], &[(0, 0)]);
        assert_eq!((p.rec.position, p.rec.generic, p.rec.psiz), (0xf, 0, false));
        assert_ne!(p.rec.rows, 0);
    })
    .unwrap();
}

/// Every committed reference with a shim stderr: its vertex variants
/// through the selection, `equal` or `refused`, never `differ`.
#[test]
fn the_vertex_variants_of_the_shim_dumps_select_as_mesa() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".stderr").map(String::from))
        .filter(|n| dir.join(format!("{n}.expect.json")).is_file() && dir.join(format!("{n}.vert")).is_file())
        .collect();
    names.sort();
    let (mut equal, mut refused, mut differ) = (0, Vec::new(), Vec::new());
    for name in &names {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the reference");
        match reference(&read("vert"), &read("stderr"), &read("expect.json")) {
            Verdict::Equal => equal += 1,
            Verdict::Refused(why) => refused.push(format!("{name}: {why}")),
            Verdict::Differ(why) => differ.push(format!("{name}: {why}")),
        }
    }
    std::println!("{} references: {equal} equal, {} refused, {} differ", names.len(), refused.len(), differ.len());
    for r in &refused {
        std::println!("refused {r}");
    }
    assert!(differ.is_empty(), "the selection differs from Mesa:\n{}", differ.join("\n"));
}

/// The selection's verdict on the hand-cut vertex NIR `text`.
fn select_text(text: &'static str) -> Result<VsRecord, PassError> {
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, text);
    let mut p = prog(&arena).unwrap();
    vs_variant(&mut p, &mut sh, &arena)
}

/// An opcode with no row is refused by its name: `fsin` at 32 bits
/// (`bi_lower_fsincos_32`, bifrost_compile.c:2907-2909, a sequence emit.rs
/// has no row for; deqp_arith_op_angle_sin_vs_highp's varying variant).
#[test]
fn an_opcode_with_no_row_is_refused_by_name() {
    let r = select_text(
        "impl main {
    block b0:  // preds:
    32    %0 = load_const (0x3f800000 = 1.000000)
    32    %1 = fsin %0 (1.000000)
               // succs: b1
    block b1:
}
",
    );
    assert_eq!(r, Err(PassError::Refused { pass: "bi_emit_alu", shape: "fsin" }));
}

/// An intrinsic outside the vertex list is refused: `load_viewport_scale`,
/// which `panfrost_nir_lower_sysvals` turns into a `load_ubo` before
/// selection.
#[test]
fn an_intrinsic_outside_the_list_is_refused() {
    let r = select_text(
        "impl main {
    block b0:  // preds:
    32x3  %0 = @load_viewport_scale
               // succs: b1
    block b1:
}
",
    );
    assert_eq!(
        r,
        Err(PassError::Refused { pass: "bi_emit_instr", shape: "an intrinsic other than the vertex ones of step 1" })
    );
}

/// More than one block is refused before anything is selected: an IDVS
/// vertex shader's output stores under `load_shader_output_pan & 1`
/// (io_vs_tests.rs, pan_nir_lower_vs_outputs), which only the variant's
/// clone with the intrinsic inlined removes (step S7).
#[test]
fn more_than_one_block_is_refused() {
    let r = select_text(
        "impl main {
    block b0:  // preds:
    32    %0 = @load_shader_output_pan
    32    %1 = load_const (0x00000001)
    32    %2 = iand %0, %1 (0x1)
    32    %3 = load_const (0x00000000)
    1     %4 = ine %2, %3 (0x0)
               // succs: b1 b2
    if %4 {
        block b1:  // preds: b0
        32    %5 = @load_idvs_output_buf_index_pan
                   // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
               // succs: b4
    block b4:
}
",
    );
    assert_eq!(r, Err(PassError::Refused { pass: "emit_block", shape: "control flow (more than one block)" }));
}
