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
use super::super::{fau, finish_passes_nir, no_psiz_copy, prog, remove_psiz_write, Marks, MAX_CODE_WORDS};
use super::io_fs::FsInfo;
#[cfg(not(feature = "report-es2"))]
use super::select::FsLoad;
use super::select::{fs_variant, ubo_layout, vs_variant, FsRecord, VsRecord};
use super::{parse, PassError, Stage};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::store;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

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
pub(super) struct Program {
    words: Vec<u64>,
    no_psiz: Vec<u64>,
    work_reg_count: u8,
    preload: u64,
    #[cfg_attr(feature = "report-es2", allow(dead_code))] // read by GLSL ES 3.00 tests only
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
    let mut sh = parse::try_shader(scratch, Stage::Vertex, dump).map_err(|f| format!("the test reader: {f}"))?;
    variant_of(m, &mut sh, layout, scratch)
}

/// Select and finish the vertex variant `sh` (read from a print, or made
/// by the pipeline from the translation, pipeline_tests.rs
/// `the_translation_on_mesa_texts`).
pub(super) fn variant_of(
    m: &crate::shaderc::online::ir::Module<'_>,
    sh: &mut super::Shader,
    layout: &mut fau::Layout,
    scratch: &Arena<'_>,
) -> Result<Program, String> {
    let ubo = ubo_layout(m, sh).map_err(refusal)?;
    let mut p = prog(scratch).map_err(|e| format!("{e:?}"))?;
    let rec = vs_variant(&mut p, sh, scratch).map_err(refusal)?;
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
/// selection would refuse anyway: an intrinsic the generated table does
/// not hold, and a uniform of a struct type (the type holds no struct).
fn unread(dump: &str) -> Option<&'static str> {
    const TYPES: [&str; 13] = [
        "float", "int", "uint", "bool", "vec", "ivec", "uvec", "bvec", "mat", "f16", "sampler", "isampler", "usampler",
    ];
    for line in dump.lines() {
        let t = line.trim();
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
        vertex_verdict(&progs, json)
    })
    .expect("the scratch arena is free")
}

/// The verdict of a pair's vertex variants (position first, then the
/// varying one when there is one) against its expect.json.
pub(super) fn vertex_verdict(progs: &[Program], json: &str) -> Verdict {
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
}

/// The words of the first region of a vertex pair that differs from the
/// reference's (as [`vertex_verdict`] compares them): its label, our words
/// and the reference's. For `snir_deqp.py --dump-words`.
pub(super) fn vertex_differing_words(progs: &[Program], json: &str) -> Option<(&'static str, Vec<u64>, Vec<u64>)> {
    let rp = region(json, "vs.position")?;
    if differ("vs.position", &progs[0], &rp).is_some() {
        return Some(("vs.position", progs[0].words.clone(), rp.words));
    }
    let p = progs.get(1).filter(|p| !p.words.is_empty())?;
    let rv = region(json, "vs.varying")?;
    differ("vs.varying", p, &rv).map(|_| ("vs.varying", p.words.clone(), rv.words))
}

/// The same for a fragment program: label, ours, the reference's.
pub(super) fn fragment_differing_words(ours: &FsProgram, json: &str) -> Option<(&'static str, Vec<u64>, Vec<u64>)> {
    let r = region(json, "fs.fragment")?;
    (ours.words != r.words).then(|| ("fs.fragment", ours.words.clone(), r.words))
}

/// The record of fbload_fbload's position variant: attribute 0 from
/// record 0, the four position words, no point size, no varying.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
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
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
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

/// The references whose vertex variants have loops, `if`s and phis select
/// as Mesa (the words, work registers and preload of `vs.position` and
/// `vs.varying`): one counted loop with its `break` under an `if` in the
/// varying variant (deqp_loops_vs_for_uni) or in the position variant
/// (gm2_cf_loop_uni_vs), a loop in both variants
/// (deqp_loops2_vs_idx_vec_w_dynsub), three `if`s and two `break`s in one
/// loop (deqp_loops2_vs_fn_mixed), four nested loops with 13 phis
/// (intloop_loop_nested_vs) and 16-bit phis
/// (deqp_loops2_vs_do_uni_basic_mediump_float).
#[test]
fn vertex_control_flow_selects_as_mesa() {
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    for name in [
        "deqp_loops_vs_for_uni",
        "gm2_cf_loop_uni_vs",
        "deqp_loops2_vs_idx_vec_w_dynsub",
        "deqp_loops2_vs_fn_mixed",
        "intloop_loop_nested_vs",
        "deqp_loops2_vs_do_uni_basic_mediump_float",
    ] {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the reference");
        assert_eq!(reference(&read("vert"), &read("stderr"), &read("expect.json")), Verdict::Equal, "{name}");
    }
}

/// The exploration over every committed pair: `SNIR_VS_TEXTS=<dir>` names
/// the select prints of tools/mali/nir_refs.sh
/// (`<dir>/<pair>/vs.position.select.raw` and `vs.varying.select.raw`);
/// prints the counts, each refusal's reason with its count, and every
/// difference; `SNIR_VS_EQUAL=<file>` takes the list of equal pairs. Not a
/// gate: the prints are not in the tree, so without the variable it does
/// nothing (the gate's row takes no ignored test).
#[test]
fn explore_the_vertex_shaders_of_all_pairs() {
    let Some(texts) = std::env::var_os("SNIR_VS_TEXTS") else { return };
    let texts = std::path::PathBuf::from(texts);
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&texts)
        .expect("the texts")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| texts.join(n).join("vs.position.select.raw").is_file())
        .collect();
    names.sort();
    let (mut equal, mut refused, mut differ) = (Vec::new(), Vec::new(), Vec::new());
    for name in &names {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).unwrap_or_default();
        /* the position variant's print first, then the varying one's, as
         * a draw's stderr has them */
        let mut raw = String::new();
        for v in ["vs.position", "vs.varying"] {
            raw.push_str(
                &std::fs::read_to_string(texts.join(name).join(format!("{v}.select.raw"))).unwrap_or_default(),
            );
            raw.push('\n');
        }
        let v = std::panic::catch_unwind(|| reference(&read("vert"), &raw, &read("expect.json")))
            .unwrap_or_else(|_| Verdict::Differ("a pass panicked".into()));
        match v {
            Verdict::Equal => equal.push(name.clone()),
            Verdict::Refused(why) => refused.push((why, name.clone())),
            Verdict::Differ(why) => differ.push(format!("{name}: {why}")),
        }
    }
    std::println!("{} pairs: {} equal, {} refused, {} differ", names.len(), equal.len(), refused.len(), differ.len());
    refused.sort();
    let mut k = 0;
    while k < refused.len() {
        let n = refused[k..].iter().take_while(|r| r.0 == refused[k].0).count();
        std::println!("refused {n:5} {} (e.g. {})", refused[k].0, refused[k].1);
        k += n;
    }
    for d in &differ {
        std::println!("differ {d}");
    }
    if let Some(out) = std::env::var_os("SNIR_VS_EQUAL") {
        std::fs::write(out, equal.join("\n")).unwrap();
    }
}

/// The selection's verdict on the hand-cut vertex NIR `text`.
fn select_text(text: &'static str) -> Result<VsRecord, PassError> {
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, text);
    let mut p = prog(&arena).unwrap();
    vs_variant(&mut p, &mut sh, &arena)
}

/// An opcode with no row is refused by its name: `bitfield_reverse` at 32
/// bits (`bi_bitrev_i32_to`, bifrost_compile.c:3414-3416, an op the BIR
/// has not).
#[test]
fn an_opcode_with_no_row_is_refused_by_name() {
    let r = select_text(
        "impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000001)
    32    %1 = bitfield_reverse %0 (0x1)
               // succs: b1
    block b1:
}
",
    );
    assert_eq!(r, Err(PassError::Refused { pass: "bi_emit_alu", shape: "bitfield_reverse" }));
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

/// An IDVS vertex shader's output stores under `load_shader_output_pan &
/// 1` (io_vs_tests.rs, pan_nir_lower_vs_outputs) are refused by the
/// intrinsic: Mesa inlines it into each variant's clone and folds the `if`
/// away before selection (`nir_inline_sysval` and `nir_opt_dead_cf`,
/// bifrost_compile.c:4374-4400), which is the pipeline's (step S7).
#[test]
fn the_idvs_output_test_is_refused_by_its_intrinsic() {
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
    assert_eq!(
        r,
        Err(PassError::Refused { pass: "bi_emit_instr", shape: "an intrinsic other than the vertex ones of step 1" })
    );
}

/// The no_psiz copy's NOP stays in the point size store's block
/// (`bi_before_instr(write)`, bifrost_compile.c:4740-4747) when the store
/// ends a block: a branch to the next block then lands after it, as in
/// Mesa's program.
#[test]
fn the_no_psiz_nop_stays_in_the_store_s_block() {
    use super::super::bir::{flow, Access, Ins, Op};
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut p = prog(&arena).unwrap();
    let b1 = p.new_block().unwrap();
    let mut store = Ins::new(Op::StoreI16 { access: Access::Istream }, &[], &[]);
    store.flow = flow::WAIT0;
    p.push(store).unwrap();
    p.cur = b1;
    p.push(Ins::nop(flow::NONE)).unwrap();
    assert_eq!(remove_psiz_write(&mut p), Ok(true));
    assert_eq!((p.as_slice()[0].op, p.as_slice()[0].flow, p.as_slice()[0].block), (Op::Nop, flow::WAIT0, 0));
    assert_eq!(p.block_start(b1), 1);
}

/* ---- the fragment stage (S11c) ------------------------------------- */

/// The fragment dump of a shim draw's stderr: the `shader:
/// MESA_SHADER_FRAGMENT` print to the end of its `impl main`. A draw
/// compiles one fragment shader; a second print is not expected.
pub(super) fn fragment_dump(stderr: &str) -> Option<&str> {
    let at = stderr.find("shader: MESA_SHADER_FRAGMENT\n")?;
    let r = &stderr[at..];
    let end = r.find("\n}\n")?;
    Some(&r[..end + 3])
}

/// The shader info a print's header shows (`print_shader_info`,
/// nir_print.c): `outputs_written` as `print_bitset` writes it (`4`,
/// `4-11`, `4,6`), and the `info.fs` facts a line names when true.
fn fs_info(dump: &str) -> FsInfo {
    let header = || dump.lines().take_while(|l| !l.starts_with("decl_"));
    let mut info = FsInfo::default();
    if let Some(line) = header().find_map(|l| l.strip_prefix("outputs_written: ")) {
        for part in line.trim().split(',') {
            let (a, b) = part.split_once('-').unwrap_or((part, part));
            let (a, b): (u32, u32) = (a.trim().parse().unwrap(), b.trim().parse().unwrap());
            for k in a..=b {
                info.outputs_written |= 1 << k;
            }
        }
    }
    info.uses_discard = header().any(|l| l == "uses_discard: true");
    info.needs_coarse_quad_helper_invocations = header().any(|l| l == "needs_coarse_quad_helper_invocations: true");
    info
}

/// The fragment program selected and finished: its words, work registers,
/// preload and record.
pub(super) struct FsProgram {
    words: Vec<u64>,
    work_reg_count: u8,
    preload: u64,
    pub(super) rec: FsRecord,
}

/// Select and finish the fragment shader `dump` shows.
pub(super) fn fs_program(
    m: &crate::shaderc::online::ir::Module<'_>,
    dump: &'static str,
    scratch: &Arena<'_>,
) -> Result<FsProgram, String> {
    let mut sh = parse::try_shader(scratch, Stage::Fragment, dump).map_err(|f| format!("the test reader: {f}"))?;
    fs_program_of(m, &mut sh, &fs_info(dump), scratch)
}

/// Select and finish the fragment shader `sh` with the shader info `info`
/// (read from a print's header, or given by the pipeline).
pub(super) fn fs_program_of(
    m: &crate::shaderc::online::ir::Module<'_>,
    sh: &mut super::Shader,
    info: &FsInfo,
    scratch: &Arena<'_>,
) -> Result<FsProgram, String> {
    let ubo = ubo_layout(m, sh).map_err(refusal)?;
    let mut p = prog(scratch).map_err(|e| format!("{e:?}"))?;
    let rec = fs_variant(&mut p, sh, info, scratch).map_err(refusal)?;
    let out = scratch.alloc_filled(MAX_CODE_WORDS, 0u64).map_err(|e| format!("{e:?}"))?;
    let mut marks = Marks::default();
    let mut layout = fau::Layout::EMPTY;
    let c =
        finish_passes_nir(&mut p, &mut layout, true, &ubo, scratch, out, &mut marks).map_err(|e| format!("{e:?}"))?;
    Ok(FsProgram { words: trim(&out[..c.words]), work_reg_count: c.work_reg_count, preload: c.preload, rec })
}

/// One reference's fragment shader: its GLSL (for the module the uniform
/// block's words map to), its shim stderr (or the select print of
/// tools/mali/nir_refs.sh) and its expect.json (region `fs.fragment`).
pub(super) fn fs_reference(frag: &str, stderr: &str, json: &str) -> Verdict {
    let Some(dump) = fragment_dump(stderr) else { return Verdict::Refused("no fragment print".into()) };
    if let Some(why) = unread(dump) {
        return Verdict::Refused(format!("the test's reader: {why}"));
    }
    let _k = store::test_keep();
    store::with_scratch(|scratch| {
        let l = match super::super::lower_source(SHC_STAGE_FRAGMENT, frag.as_bytes(), &[], scratch) {
            Ok(l) => l,
            Err(e) => return Verdict::Refused(format!("the front end: {e:?}")),
        };
        let d: &'static str = Box::leak(dump.to_string().into_boxed_str());
        let ours = match fs_program(&l.module, d, scratch) {
            Ok(p) => p,
            Err(e) => return Verdict::Refused(e),
        };
        fragment_verdict(&ours, json)
    })
    .expect("the scratch arena is free")
}

/// The verdict of a fragment program against its expect.json.
pub(super) fn fragment_verdict(ours: &FsProgram, json: &str) -> Verdict {
    let Some(r) = region(json, "fs.fragment") else { return Verdict::Refused("no fs.fragment".into()) };
    if ours.words != r.words {
        let first = ours.words.iter().zip(&r.words).position(|(a, b)| a != b).unwrap_or(ours.words.len());
        return Verdict::Differ(format!(
            "words differ from word {first} ({} ours, {} reference)",
            ours.words.len(),
            r.words.len()
        ));
    }
    if ours.work_reg_count != r.work_reg_count {
        return Verdict::Differ(format!("work_reg_count {} ours, {} reference", ours.work_reg_count, r.work_reg_count));
    }
    if ours.preload != r.preload {
        return Verdict::Differ(format!("preload {:#x} ours, {:#x} reference", ours.preload, r.preload));
    }
    Verdict::Equal
}

/// Every committed reference with a shim stderr: its fragment shader
/// through the selection, `equal` or `refused`, never `differ`.
#[test]
fn the_fragment_shaders_of_the_shim_dumps_select_as_mesa() {
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".stderr").map(String::from))
        .filter(|n| dir.join(format!("{n}.expect.json")).is_file() && dir.join(format!("{n}.frag")).is_file())
        .collect();
    names.sort();
    let (mut equal, mut refused, mut differ) = (0, Vec::new(), Vec::new());
    for name in &names {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the reference");
        match fs_reference(&read("frag"), &read("stderr"), &read("expect.json")) {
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

/// The references whose fragment shader is `if`s and phis at the joins
/// select as Mesa (the words, work registers and preload of `fs.fragment`):
/// fvgtest_cover (one `if`, one phi), intbig_case195, deqp_idxloc_fs_uni_vec3
/// (an `if` ladder, six phis) and mixed_ifelse_loop (17 blocks, 20 phis).
#[test]
fn ifs_and_phis_select_as_mesa() {
    for name in ["fvgtest_cover", "intbig_case195", "deqp_idxloc_fs_uni_vec3", "mixed_ifelse_loop"] {
        assert_eq!(shim_reference(name), Verdict::Equal, "{name}");
    }
}

/// The references whose fragment shader has loops select as Mesa: a
/// counted loop with its `break` under an `if` (deqp_loops_fs_for_uni,
/// whose counter `bi_iterator_schedule` moves to the back edge;
/// deqp_loops_fs_cond_continue), a `break` and a lowered `continue`
/// (deqp_ctrlflow_fs_loop_break_continue), a `demote` in the loop
/// (deqp_loops2_fs_disc_dyn) and nested loops whose header phis read a
/// value `bi_opt_cse` leaves them (intloop_loop_nested).
#[test]
fn loops_select_as_mesa() {
    for name in [
        "deqp_loops_fs_for_uni",
        "deqp_loops_fs_cond_continue",
        "deqp_ctrlflow_fs_loop_break_continue",
        "deqp_loops2_fs_disc_dyn",
        "intloop_loop_nested",
    ] {
        assert_eq!(shim_reference(name), Verdict::Equal, "{name}");
    }
}

/// [`fs_reference`] of the committed reference `name`.
fn shim_reference(name: &str) -> Verdict {
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the reference");
    fs_reference(&read("frag"), &read("stderr"), &read("expect.json"))
}

/// The exploration over every committed pair: `SNIR_FS_TEXTS=<dir>` names
/// the select prints of tools/mali/nir_refs.sh (`<dir>/<pair>/fs.select.raw`);
/// prints the counts, each refusal's reason with its count, and every
/// difference. Not a gate: the prints are not in the tree, so without the
/// variable it does nothing (the gate's row takes no ignored test).
#[test]
fn explore_the_fragment_shaders_of_all_pairs() {
    let Some(texts) = std::env::var_os("SNIR_FS_TEXTS") else { return };
    let texts = std::path::PathBuf::from(texts);
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&texts)
        .expect("the texts")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| texts.join(n).join("fs.select.raw").is_file())
        .collect();
    names.sort();
    let (mut equal, mut refused, mut differ) = (Vec::new(), Vec::new(), Vec::new());
    for name in &names {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).unwrap_or_default();
        let raw = std::fs::read_to_string(texts.join(name).join("fs.select.raw")).unwrap();
        let v = std::panic::catch_unwind(|| fs_reference(&read("frag"), &raw, &read("expect.json")))
            .unwrap_or_else(|_| Verdict::Differ("a pass panicked".into()));
        match v {
            Verdict::Equal => equal.push(name.clone()),
            Verdict::Refused(why) => refused.push((why, name.clone())),
            Verdict::Differ(why) => differ.push(format!("{name}: {why}")),
        }
    }
    std::println!("{} pairs: {} equal, {} refused, {} differ", names.len(), equal.len(), refused.len(), differ.len());
    refused.sort();
    let mut k = 0;
    while k < refused.len() {
        let n = refused[k..].iter().take_while(|r| r.0 == refused[k].0).count();
        std::println!("refused {n:5} {} (e.g. {})", refused[k].0, refused[k].1);
        k += n;
    }
    for d in &differ {
        std::println!("differ {d}");
    }
    if let Some(out) = std::env::var_os("SNIR_FS_EQUAL") {
        std::fs::write(out, equal.join("\n")).unwrap();
    }
}

/// The record of three fragment shaders the selection makes Mesa's words
/// of: gm2_fsarith_1's varying load (slot 0, three components from byte 0,
/// all read) and its fp16 colour to target 0; fsarith_layersunused's fp32
/// colour; deqp_audit_o_fragdata_valid_dynamic_index's eight targets.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_record_of_a_fragment_shader_is_its_nir() {
    const F32: u8 = super::AluType::FLOAT32.0;
    let read = |name: &str| {
        let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
        let r = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the reference");
        (r("frag"), r("stderr"))
    };
    let record = |name: &str| {
        let (frag, stderr) = read(name);
        let dump: &'static str =
            Box::leak(fragment_dump(&stderr).expect("a fragment print").to_string().into_boxed_str());
        let _k = store::test_keep();
        store::with_scratch(|scratch| {
            let l = super::super::lower_source(SHC_STAGE_FRAGMENT, frag.as_bytes(), &[], scratch).unwrap();
            fs_program(&l.module, dump, scratch).unwrap().rec
        })
        .unwrap()
    };
    let r = record("gm2_fsarith_1");
    assert_eq!(
        &r.loads[..r.nload],
        &[FsLoad { slot: 0, offset: 0, comps: 3, read: 0b111, flat: false, src_type: F32 }]
    );
    assert_eq!((r.colour_outputs, r.colour_f16), (1, true));
    assert_ne!(r.rows, 0);
    let r = record("fsarith_layersunused");
    assert_eq!((r.colour_outputs, r.colour_f16), (1, false));
    let r = record("deqp_audit_o_fragdata_valid_dynamic_index");
    assert_eq!(
        &r.loads[..r.nload],
        &[FsLoad { slot: 0, offset: 0, comps: 4, read: 0b1111, flat: false, src_type: F32 }]
    );
    assert_eq!((r.colour_outputs, r.colour_f16), (0xff, true));
}

/// The references of the fragment intrinsics of step S11d, each a shim
/// draw (tools/mali/drm_shim_ref.sh run --uniform-values, as S11c's) whose
/// words equal its expect.json in every region, and the facts its record
/// must have, as the draw's pandecode trace showed them (the trace is not
/// committed; intbool_89_flatlast.trace is): `can_discard` is the draw's
/// "Shader Modifies Coverage", `helper_threads` the fragment shader's
/// "Requires helper threads", `uses_flat_shading` the draw's "Allow
/// rotating primitives" false (pan_cmdstream.h:311-317). Each selects to
/// Mesa's words.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_fragment_intrinsics_select_as_mesa() {
    /* (name, what it covers, can_discard, helper_threads, uses_flat_shading) */
    const REFS: [(&str, &str, bool, bool, bool); 13] = [
        ("intbool_89_flatlast", "a flat vec4 (load_var_buf_flat_pan)", false, false, true),
        ("fsload_qual1", "a flat vec2 at byte 8 beside a smooth vec2", false, false, true),
        ("deqp_misc_fragcoord_xyz", "load_pixel_coord x, y; frag_z; a noperspective barycentric", false, false, false),
        ("alu_deriv", "ddx and ddy of 16-bit lanes; load_pixel_coord", false, true, false),
        ("builtin_49", "load_front_face", false, false, false),
        ("discard16_two_lanes", "demote_if of a 32-bit condition, last", true, false, false),
        ("s6_discloop", "two demote_if of 32-bit conditions, code between", true, false, false),
        ("fsload_discard", "demote_if of a 16-bit condition, last", true, false, false),
        ("negzero_discard_uniform", "demote_if of a 16-bit condition, code after", true, false, false),
        ("deqp_ctrlflow_disc_basic_always", "demote", true, false, false),
        ("route_if_condition", "uses_discard with its demote folded away", true, false, false),
        ("cmp_fne", "fneu_pan of 32 bits", false, false, false),
        ("deqp_misc_cmp_ine0_hp", "ine_pan of 32 bits", false, false, false),
    ];
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    for (name, what, can_discard, helper_threads, flat) in REFS {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the reference");
        let (frag, stderr) = (read("frag"), read("stderr"));
        assert_eq!(fs_reference(&frag, &stderr, &read("expect.json")), Verdict::Equal, "{name}: {what}");
        let dump: &'static str =
            Box::leak(fragment_dump(&stderr).expect("a fragment print").to_string().into_boxed_str());
        let _k = store::test_keep();
        let rec = store::with_scratch(|scratch| {
            let l = super::super::lower_source(SHC_STAGE_FRAGMENT, frag.as_bytes(), &[], scratch).unwrap();
            fs_program(&l.module, dump, scratch).unwrap().rec
        })
        .unwrap();
        assert_eq!(
            (rec.can_discard, rec.helper_threads, rec.uses_flat_shading),
            (can_discard, helper_threads, flat),
            "{name}"
        );
    }
}

/// The varying loads of the flat references: each flat load's slot, byte
/// offset and components, and its `src_type` (`uint32`: the vertex
/// shader's flat output, pan_varying_collect_formats).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_record_of_a_flat_varying_is_its_load() {
    const F32: u8 = super::AluType::FLOAT32.0;
    const U32: u8 = super::AluType::UINT32.0;
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    let record = |name: &str| {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the reference");
        let (frag, stderr) = (read("frag"), read("stderr"));
        let dump: &'static str =
            Box::leak(fragment_dump(&stderr).expect("a fragment print").to_string().into_boxed_str());
        let _k = store::test_keep();
        store::with_scratch(|scratch| {
            let l = super::super::lower_source(SHC_STAGE_FRAGMENT, frag.as_bytes(), &[], scratch).unwrap();
            fs_program(&l.module, dump, scratch).unwrap().rec
        })
        .unwrap()
    };
    let flat = |comps, read| FsLoad { slot: 0, offset: 0, comps, read, flat: true, src_type: U32 };
    let r = record("intbool_89_flatlast");
    assert_eq!(&r.loads[..r.nload], &[flat(4, 0b1111)]);
    let r = record("deqp_audit_m1_matrix_mul_uniform_highp_mat2_vs");
    assert_eq!(&r.loads[..r.nload], &[flat(3, 0b111)]);
    let r = record("deqp_intval_uniapi_bool_vs");
    assert_eq!(&r.loads[..r.nload], &[flat(1, 0b1)]);
    /* the smooth `p` at byte 0 of slot 0, the flat `q` at byte 8 of slot 1 */
    let r = record("fsload_qual1");
    let smooth = FsLoad { slot: 0, offset: 0, comps: 2, read: 0b01, flat: false, src_type: F32 };
    let q = FsLoad { slot: 1, offset: 8, comps: 2, read: 0b10, flat: true, src_type: U32 };
    assert_eq!(&r.loads[..r.nload], &[smooth, q]);
}

/// The shader info of a shader that writes colour target 0 alone.
fn target0() -> FsInfo {
    FsInfo { outputs_written: 1 << super::io_fs::FRAG_RESULT_DATA0, ..FsInfo::default() }
}

/// The fragment selection's verdict on the hand-cut NIR `text`, with
/// `outputs_written` the colour target 0 alone.
fn fs_text(text: &'static str) -> Result<FsRecord, PassError> {
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Fragment, text);
    let mut p = prog(&arena).unwrap();
    fs_variant(&mut p, &mut sh, &target0(), &arena)
}

/// A refusal of the selection's.
fn refused(shape: &'static str) -> Result<FsRecord, PassError> {
    Err(PassError::Refused { pass: "bi_emit_instr", shape })
}

/// A shader around `body`: the instructions of block b0 (the `%n` from 0).
fn fs_shader(body: &str) -> &'static str {
    Box::leak(
        format!("impl main {{\n    block b0:  // preds:\n{body}               // succs: b1\n    block b1:\n}}\n")
            .into_boxed_str(),
    )
}

/// Each of the fragment selection's refusals, on the few instructions that
/// make it (cut from the shapes of the exploration over the committed
/// pairs).
#[test]
fn each_fragment_refusal_is_by_name() {
    /* the stage */
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, fs_shader("    32     %0 = load_const (0x00000000)\n"));
    let mut p = prog(&arena).unwrap();
    assert_eq!(
        fs_variant(&mut p, &mut sh, &FsInfo::default(), &arena),
        refused("a stage other than the fragment shader")
    );
    let bary = "    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)\n";
    let zero = "    32     %1 = load_const (0x00000000)\n";
    let cases: [(String, &'static str); 9] = [
        /* the varying loads */
        (
            format!("{bary}{zero}    16x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float16, io location=32 slots=1)\n"),
            "a load_var_buf_pan other than of fp32 into fp32",
        ),
        (
            format!("{zero}    32x2   %0 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)\n    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)\n"),
            "a load_var_buf_pan of a barycentric other than load_barycentric_pixel",
        ),
        (
            format!("{bary}{zero}    32     %2 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)\n    32x4   %3 = @load_var_buf_pan (%2, %0) (src_type=float32, io location=32 slots=1)\n"),
            "a load_var_buf_pan at a run-time offset",
        ),
        (
            format!("{bary}    32     %1 = load_const (0x00000100)\n    32x4   %2 = @load_var_buf_pan (%1 (0x100), %0) (src_type=float32, io location=48 slots=1)\n"),
            "a load_var_buf_pan at an offset past 255",
        ),
        (
            format!("{bary}{zero}    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=VARYING_SLOT_COL0 slots=1)\n"),
            "a load_var_buf_pan of a slot before VARYING_SLOT_VAR0",
        ),
        /* the colour */
        (
            format!("{zero}    32     %2 = @load_cumulative_coverage_pan\n    64     %3 = @load_blend_descriptor_pan (base=0)\n    32x4   %4 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000)\n                @blend_pan (%2, %3, %4) (io location=FRAG_RESULT_DATA0 slots=1, src_type=int32)\n"),
            "a blend_pan of a colour other than fp16, fp32 or uint32",
        ),
        (
            format!("{zero}    32     %2 = @load_cumulative_coverage_pan\n    64     %3 = @load_blend_descriptor_pan (base=0)\n    32x4   %4 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000)\n                @blend_pan (%2, %3, %4) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)\n"),
            "a blend_pan of other than four components of its type's size",
        ),
        /* an intrinsic outside the list (a vertex one) */
        ("    32     %0 = @load_idvs_output_buf_index_pan\n".into(), "an intrinsic other than the fragment ones of step 1"),
        /* an 8-bit uniform load (a 64-bit one, alu_armselect's `64x2
         * load_ubo`, is taken: tests/mali_snir_ubo.rs) */
        (
            format!("{zero}    8x4    %2 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)\n"),
            "a load_ubo of 1 or 8 bits",
        ),
    ];
    for (body, shape) in cases {
        assert_eq!(fs_text(fs_shader(&body)), refused(shape), "{body}");
    }
    /* more varying loads than the record holds */
    let mut body = String::from(bary);
    body.push_str(zero);
    for n in 0..17 {
        body.push_str(&format!(
            "    32     %{} = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)\n",
            n + 2
        ));
    }
    assert_eq!(fs_text(fs_shader(&body)), refused("more than 16 varying loads"));
}

/// The refusals of the fragment intrinsics of step S11d, each on the few
/// instructions that make it: a flat load of 16 bits (no committed print
/// has one), a special varying other than gl_FragCoord.z and .w and
/// gl_PointCoord (flags 1, no `bi_varying_name`) or at a
/// barycentric other than `load_barycentric_pixel`, a `demote_if` of an
/// 8-bit condition, a derivative of 32 bits (fsarith_derivs_es300) or of
/// a pair, a derivative whose one use is an `fabs` (Mesa leaves out the
/// sign fix: no reference), and scratch memory
/// (deqp_arith_indexing_dynamic_select_fs_none's `store_scratch`).
#[test]
fn each_fragment_intrinsic_refusal_is_by_name() {
    let bary = "    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)\n";
    let zero = "    32     %1 = load_const (0x00000000)\n";
    let half = "    16     %1 = load_const (0x3c00)\n";
    let cases: [(String, &'static str); 8] = [
        (
            format!("{zero}    16x2   %2 = @load_var_buf_flat_pan (%1 (0x0)) (src_type=float16, io location=32 slots=1)\n"),
            "a load_var_buf_flat_pan other than of 32 bits into 32 bits",
        ),
        (
            format!("{bary}    32     %1 = @load_var_special_pan (%0) (flags=1)\n"),
            "a load_var_special_pan of a varying other than frag_z, frag_w or point",
        ),
        (
            "    32x2   %0 = load_const (0x00000000, 0x00000000)\n    32     %1 = @load_var_special_pan (%0) (flags=3)\n".into(),
            "a load_var_special_pan of a barycentric other than load_barycentric_pixel",
        ),
        ("    8      %0 = load_const (0x01)\n                @demote_if (%0 (0x1))\n".into(), "a demote_if of a 1-bit or 8-bit condition"),
        (
            format!("{bary}{zero}    32x2   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)\n    32     %3 = @ddx (%2.x) (fp-fast-math)\n"),
            "a derivative of other than one 16-bit lane",
        ),
        (
            format!("{half}    16x2   %2 = vec2 %1 (0x3c00), %1 (0x3c00)\n    16x2   %3 = @ddy (%2) (fp-fast-math)\n    16x2   %4 = fadd %3, %3\n"),
            "a derivative of other than one 16-bit lane",
        ),
        (
            format!("{half}    16     %2 = @ddx (%1 (0x3c00)) (fp-fast-math)\n    16     %3 = fabs %2\n"),
            "a derivative whose every use ignores its sign (Mesa leaves out the sign fix)",
        ),
        (
            "    32     %0 = load_const (0x00000000)\n    8      %1 = load_const (0x01)\n                @store_scratch (%1 (0x1), %0 (0x0)) (align_mul=4, align_offset=0, wrmask=x)\n".into(),
            "a scratch access of other than 16, 32, 48, 64, 96 or 128 bits",
        ),
    ];
    for (body, shape) in cases {
        assert_eq!(fs_text(fs_shader(&body)), refused(shape), "{body}");
    }
}

/// `nir_def_all_uses_ignore_sign_bit` (nir.c:1893-1918) on the uses of a
/// derivative: an `fabs`, `a * a` and `ffma(a, a, c)` ignore the sign, `a *
/// b`, `ffma(c, d, a)` and any other use do not; a def with no use ignores
/// it.
#[test]
fn a_derivative_s_uses_ignore_its_sign_as_mesa_says() {
    let ignores = |uses: &str| {
        let text = fs_shader(&format!(
            "    16     %0 = load_const (0x3c00)\n    16     %1 = @ddx (%0 (0x3c00)) (fp-fast-math)\n{uses}"
        ));
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let sh = parse::shader(&arena, Stage::Fragment, text);
        let ddx = sh.block_instrs(sh.one_block("test").unwrap()).nth(1).unwrap();
        super::select::all_uses_ignore_sign_bit(&sh, sh.instr(ddx).def)
    };
    assert!(ignores(""));
    assert!(ignores("    16     %2 = fabs %1\n"));
    assert!(ignores("    16     %2 = fmul %1, %1\n    16     %3 = fabs %1\n"));
    assert!(ignores("    16     %2 = ffma %1, %1, %0 (0x3c00)\n"));
    assert!(!ignores("    16     %2 = fmul %1, %0 (0x3c00)\n"));
    assert!(!ignores("    16     %2 = ffma %0 (0x3c00), %0 (0x3c00), %1\n"));
    assert!(!ignores("    16     %2 = fabs %1\n    16     %3 = fneg %1\n"));
}

/// `load_barycentric_pixel` is no instruction of its own (bifrost_compile.c:
/// 1587-1592): a noperspective one, which deqp_misc_fragcoord_xyz's
/// `load_var_special_pan` reads, selects as a smooth one.
#[test]
fn a_barycentric_of_any_mode_selects() {
    let body = "    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_NOPERSPECTIVE)\n    32     %1 = @load_var_special_pan (%0) (flags=3)\n";
    assert!(fs_text(fs_shader(body)).is_ok());
}

/// The ALU refusals of the 16-bit forms: an `f2f16` of four lanes, a
/// vector or a move of 8-bit lanes, and an opcode with no 16-bit row (the
/// `ixor` of two 16-bit lanes, which no reference draws).
#[test]
fn each_16_bit_alu_refusal_is_by_name() {
    let alu = |shape| Err(PassError::Refused { pass: "bi_emit_alu", shape });
    let zero = "    32x4   %0 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000)\n";
    assert_eq!(
        fs_text(fs_shader(&format!("{zero}    16x4   %1 = f2f16 %0\n"))),
        refused("an f2f16 of other than one or two 32-bit lanes")
    );
    let byte = "    8      %0 = load_const (0x00)\n";
    assert_eq!(
        fs_text(fs_shader(&format!("{byte}    8x2    %1 = vec2 %0 (0x0), %0 (0x0)\n"))),
        refused("a vector of 1-bit or 8-bit components")
    );
    assert_eq!(
        fs_text(fs_shader(&format!("{byte}    8      %1 = mov %0 (0x0)\n"))),
        refused("a mov of 1, 8 or 64 bits")
    );
    let pair = "    16x2   %0 = load_const (0x0001, 0x0001)\n";
    assert_eq!(fs_text(fs_shader(&format!("{pair}    16x2   %1 = ixor %0, %0\n"))), alu("ixor"));
}

/// A 16-bit select of a pair whose condition is a whole word is
/// `CSEL.v2u16.eq mask, 0, a, b` after the passes (`va_lower_isel`'s
/// `bi_csel_from_mux`, opt.rs `lower_isel`; it was refused as
/// `MaliError::BirLacksOp` while the BIR had no such op):
/// deqp_intval3_idx_tmp_vec3_dynwrite_fs's `bcsel_pan` of a `vec2` of the
/// `i2i16` of two equal `iand`s, which `bi_opt_cse` makes one only after
/// copy propagation has left their `MKVEC.v2i16` a word; here of two
/// varying lanes' compares. The words of whole programs with it are
/// compared with Mesa's in tests/mali_birlacks.rs.
#[test]
fn a_16_bit_select_on_a_whole_word_is_csel_v2u16() {
    let text = fs_shader(
        "    32x2   %20 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_var_buf_pan (%0 (0x0), %20) (src_type=float32, io location=32 slots=1)
    32     %2 = flt_pan %1.x, %1.y
    32     %21 = flt_pan %1.y, %1.x
    32     %22 = iand %2, %21
    32     %23 = iand %2, %21
    16     %3 = i2i16 %22
    16     %4 = i2i16 %23
    16x2   %5 = vec2 %3, %4
    16x2   %6 = load_const (0x3c00, 0x3800)
    16x2   %7 = load_const (0x3400, 0x3000)
    16x2   %8 = bcsel_pan %5, %6 (0x3c00, 0x3800), %7 (0x3400, 0x3000)
    32     %9 = @load_cumulative_coverage_pan
    16     %10 = load_const (0x3c00)
    32     %11 = @atest_pan (%9, %10 (0x3c00))
    64     %12 = @load_blend_descriptor_pan (base=0)
    16x4   %13 = vec4 %8.x, %8.y, %10 (0x3c00), %10 (0x3c00)
                @blend_pan (%11, %12, %13) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
",
    );
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Fragment, text);
    let mut p = prog(&arena).unwrap();
    fs_variant(&mut p, &mut sh, &target0(), &arena).unwrap();
    let ubo = super::super::select::UboLayout::NONE;
    let out = arena.alloc_filled(MAX_CODE_WORDS, 0u64).unwrap();
    let mut layout = fau::Layout::EMPTY;
    let c = finish_passes_nir(&mut p, &mut layout, true, &ubo, &arena, out, &mut Marks::default()).unwrap();
    let texts: Vec<String> = out[..c.words]
        .iter()
        .map(|&w| {
            let mut s = String::new();
            super::super::isa::describe_word(w, &mut s).expect("a Valhall word");
            s
        })
        .collect();
    let csel: Vec<&String> = texts.iter().filter(|t| t.starts_with("CSEL.")).collect();
    assert_eq!(csel.len(), 1, "{texts:#?}");
    /* the mask, the table's zero, then the two fp16 pairs, every source
     * read whole (the pairs are FAU constants of one row; an instruction
     * reads one FAU word of it, so the other is moved first) */
    assert_eq!(csel[0], "CSEL.v2u16.eq.wait0126 r0, r0^, 0x0, u2.w0, r1^", "{texts:#?}");
    assert!(!texts.iter().any(|t| t.starts_with("MUX.")), "{texts:#?}");
}

/// gl_FragCoord's state uniform `gl_FbWposYTransform` takes four fp32
/// words of the uniform block at its `driver_location`, pushed as the
/// draw's transform (`FauWord::FbWposYTransform`), as the old path's
/// `UboLayout::fs32` places it; an fp16 one is refused.
#[test]
fn the_frag_coord_state_uniform_is_in_the_block() {
    use super::super::fau::FauWord;
    use super::super::select::UboLayout;
    use super::super::MaliError;
    let frag = "precision mediump float;\nuniform vec4 u;\nvoid main() { gl_FragColor = u * gl_FragCoord.y; }\n";
    let _k = store::test_keep();
    store::with_scratch(|scratch| {
        let l = super::super::lower_source(SHC_STAGE_FRAGMENT, frag.as_bytes(), &[], scratch).unwrap();
        let wpos = super::super::select::FB_WPOS_Y_TRANSFORM_NAME;
        let ubo =
            UboLayout::from_loads(&l.module, &[("u", 0, true), (wpos, 4, false)], &mut [(0, 2), (4, 2)].into_iter())
                .unwrap();
        assert_eq!(ubo.fau(4), Some(FauWord::FbWposYTransform(0)));
        assert_eq!(ubo.fau(5), Some(FauWord::FbWposYTransform(1)));
        assert_eq!(
            UboLayout::from_loads(&l.module, &[(wpos, 0, true)], &mut [(0, 1)].into_iter()).err(),
            Some(MaliError::UniformType)
        );
    })
    .unwrap();
}

/* ---- the texture look-ups (S14) ------------------------------------ */

/// The look-up references of step S14, each a shim draw
/// (tools/mali/drm_shim_ref.sh run --uniform-values, as S11d's) whose words
/// equal its expect.json in every region and whose fragment print equals
/// the select print of tools/mali/nir_refs.sh: (name, what it covers, the
/// texture descriptors, the sampler descriptors and the cube maps its
/// record names).
#[cfg(not(feature = "report-es2"))]
const TEX_REFS: [(&str, &str, u64, u64, u64); 11] = [
    ("texmore_2", "two 2D look-ups (texture and sampler 0 and 1) into fp16", 0b11, 0b11, 0),
    ("fbload_mipgen", "a 2D look-up into fp32 at a computed coordinate", 1, 1, 0),
    ("deqp_fmaloc_tk_rnd_bias", "a 2D look-up with a bias (txb)", 1, 1, 0),
    ("fstex_cubedir_rawhalf", "a cube look-up: cubeface_pan, cube_ssel_pan, cube_tsel_pan", 1, 1, 1),
    ("fstex_cubebias_uni", "a cube look-up with a bias", 1, 1, 1),
    ("case114_f", "a cube look-up at a given level (txl, explicit)", 1, 1, 1),
    ("cube_fau_es3lod", "a cube look-up at level 0 (txl, zero_lod)", 1, 1, 1),
    ("deqp_fmaloc_tk_proj_vec4", "a projected 2D look-up (the division before the look-up)", 1, 1, 0),
    ("fbload_fbload", "a fetch (txf) into fp32, no sampler", 1, 0, 0),
    ("fbload_fbload_int", "a fetch (txf) into int32", 1, 0, 0),
    ("fsarith_218_shadowcmp", "two 2D shadow compares into fp16", 0b11, 0b11, 0),
];

/// Each of [`TEX_REFS`] selects to Mesa's words, and its record names the
/// descriptors it reads.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_texture_look_ups_select_as_mesa() {
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    for (name, what, textures, samplers, cube) in TEX_REFS {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the reference");
        let (frag, stderr) = (read("frag"), read("stderr"));
        assert_eq!(fs_reference(&frag, &stderr, &read("expect.json")), Verdict::Equal, "{name}: {what}");
        let dump: &'static str =
            Box::leak(fragment_dump(&stderr).expect("a fragment print").to_string().into_boxed_str());
        let _k = store::test_keep();
        let rec = store::with_scratch(|scratch| {
            let l = super::super::lower_source(SHC_STAGE_FRAGMENT, frag.as_bytes(), &[], scratch).unwrap();
            fs_program(&l.module, dump, scratch).unwrap().rec
        })
        .unwrap();
        assert_eq!((rec.textures, rec.samplers, rec.cube_textures), (textures, samplers, cube), "{name}");
    }
}

/// A look-up as `va_lower_tex` leaves it: the handle `%1` of texture and
/// sampler 0, the staging words `%0`, the texel `.x` read.
fn tex_body(op: &str, flags: &str, dim: &str) -> String {
    format!(
        "    32x2   %0 = load_const (0x3f000000, 0x3f000000) = (0.500000, 0.500000)\n    32x2   %1 = load_const (0x20001800, 0x00000000) = (536877056, 0)\n    16x4   %2 = (float16){op} %1 (0x20001800, 0x0) (texture_handle), %0 (0.500000, 0.500000) (backend1), 67108864 (texture), 50331648 (sampler){flags}, {dim}\n    16     %3 = mov %2.x\n"
    )
}

/// Each refusal of the texture selection, on one look-up made from the
/// lines of a select print (deqp_unitype_fsivec4's) with the field the
/// refusal names changed.
#[test]
fn each_texture_refusal_is_by_name() {
    let computed = ", backend_flags=0x20";
    let cases: [(String, &'static str); 12] = [
        (tex_body("tex", ", backend_flags=0x22", "2D"), "a texture look-up with wide indices (a handle at run time)"),
        (tex_body("tex", ", backend_flags=0x28", "2D"), "a texture look-up with a texel offset"),
        (tex_body("tex", ", backend_flags=0x80", "2D"), "a texture look-up at a gradient descriptor's level (grdesc)"),
        (
            tex_body("tg4", computed, "2D").replace("(sampler)", "(sampler), 0 (gather_component)"),
            "a texture gather (tg4: TEX_GATHER)",
        ),
        (tex_body("tex", ", backend_flags=0x24", "2D"), "a 2D array or 3D look-up (no reference checks it yet)"),
        (tex_body("tex", computed, "3D"), "a 2D array or 3D look-up (no reference checks it yet)"),
        (tex_body("tex", computed, "1D"), "a texture look-up of a dimension other than 2D, 2D array, 3D and cube"),
        (
            tex_body("tex", computed, "2D").replace("0x20001800, 0x00000000", "0x20001800, 0x00001000"),
            "a texture handle with a narrow level or offset",
        ),
        (
            tex_body("tex", computed, "2D").replace("0x20001800, 0x00000000", "0x18001800, 0x00000000"),
            "a texture handle of other than the texture and sampler tables",
        ),
        (
            tex_body("tex", computed, "2D").replace("(backend1)", "(coord)"),
            "a texture source other than the handle and the staging words (va_lower_tex leaves none)",
        ),
        (
            tex_body("tex", computed, "2D").replace("%1 (0x20001800, 0x0) (texture_handle), ", ""),
            "a texture look-up without its handle or its staging words",
        ),
        (
            tex_body("tex", computed, "2D").replace("0x20001800, 0x00000000", "0x20401800, 0x00000000"),
            "a texture or sampler descriptor index past 63",
        ),
    ];
    for (body, shape) in cases {
        assert_eq!(fs_text(fs_shader(&body)), refused(shape), "{body}");
    }
    /* the texels not read and a destination type the BIR has no
     * register format for; a vertex shader's look-up is selected, its
     * descriptors noted in the variant's record */
    let unread = tex_body("tex", computed, "2D").replace("    16     %3 = mov %2.x\n", "");
    assert_eq!(fs_text(fs_shader(&unread)), refused("a texture look-up whose texels are not read"));
    let int16 = tex_body("tex", computed, "2D").replace("(float16)tex", "(int16)tex");
    assert_eq!(
        fs_text(fs_shader(&int16)),
        refused("a texture look-up into other than float16, float32, int32 or uint32")
    );
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, fs_shader(&tex_body("txl", "", "2D")));
    let mut p = prog(&arena).unwrap();
    let rec = vs_variant(&mut p, &mut sh, &arena).expect("a vertex look-up is selected");
    assert_eq!((rec.textures, rec.samplers, rec.cube_textures), (1, 1, 0));
}
