// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The pipeline (pipeline.rs) against Mesa's own NIR.
//!
//! A reference is Mesa 26.2.1's print of a stage at the `ssa` point (the
//! last dump of the stage before its first `nir_opt_find_array_copies`,
//! docs/notes/mali-shader-nir.md section 7.2) and its prints at selection
//! (`BIFROST_MESA_DEBUG=shaders`, bifrost_compile.c:4409-4415), one per
//! IDVS variant, drawn on the drm-shim by `tools/mali/nir_refs.sh`. The
//! `ssa` print is read ([`super::parse`]), the pipeline runs, and the
//! result is printed and compared line for line with the print at
//! selection, after the reference script's normalisation
//! (`from_ir_tests::normalise`). Each stage ends `equal`, `refused` (with
//! the refusal) or `differ`; the test fails on any `differ` and prints the
//! counts. It pins no count.

extern crate std;
use std::boxed::Box;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::from_ir_tests::normalise;
use super::io_link::{FragmentLink, VaryingLink, VARYING_SLOT_VAR0};
use super::link_varyings::{self, Place, Placement};
use super::pipeline::{self, Options, Variant};
use super::{parse, PassError, Stage};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::{codegen, store};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// What one stage gives.
#[derive(Debug, PartialEq)]
enum Verdict {
    Equal,
    Refused(String),
    Differ(String),
}

fn refusal(e: PassError) -> String {
    match e {
        PassError::Refused { pass, shape } => format!("{pass}: {shape}"),
        PassError::Mali(m) => format!("{m:?}"),
    }
}

/// The link facts of a pair: the varyings the fragment shader reads (at
/// the final places), the precisions of its inputs (at the temporary
/// places), each varying's two places, from the old path's analysis
/// of the fragment shader (the facts `tests/mali_ref` gives the vertex
/// shader) whether the link moves expressions or takes a vertex constant,
/// and the fragment shader's references of its uniform arrays.
struct Link {
    reads: Option<Vec<(u8, u8)>>,
    precisions: Option<Vec<(u8, u8)>>,
    places: Vec<Place>,
    moved: usize,
    vs_constants: bool,
    fs_uniforms: Option<Vec<(&'static str, u32)>>,
}

/// The old path's facts of a pair: the expressions the link moves and
/// whether it takes a vertex constant.
fn moved_and_constants(vs: &str, fs: &str) -> (usize, bool) {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let consts = super::super::fs_constants(vs.as_bytes(), fs.as_bytes(), s).ok();
        let Ok((sh, _)) = codegen::compile_linked_blocks(SHC_STAGE_FRAGMENT, fs.as_bytes(), 0, &[], s, store::keep())
        else {
            return (0, false);
        };
        let facts = match super::super::MaliShader::of(&sh) {
            Some(r) => (r.moved.len(), consts.flatten().is_some()),
            None => (0, false),
        };
        crate::shaderc::online::backend::release(&sh);
        facts
    })
    .expect("the scratch arena is free")
}

/// The program's varyings from its sources, as the link places them
/// ([`Placement::of`] of the front end's modules, [`Placement::places`]):
/// (the varying's name, its two places), in the pairs' order. `Err`: the
/// refusal of the link's model.
fn link_places(vs: &str, fs: &str) -> Result<Vec<(String, Place)>, String> {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let front = |stage, src: &str| {
            codegen::lower_source_nir(stage, src.as_bytes(), &[], s)
                .map_err(|_| "the reference: a stage the front end does not compile".to_string())
        };
        let v = front(SHC_STAGE_VERTEX, vs)?;
        let f = front(SHC_STAGE_FRAGMENT, fs)?;
        let p = Placement::of(&v.module, &f.module, s).map_err(refusal)?;
        let places = p.places(&f.module, s).map_err(refusal)?;
        Ok(p.matches()
            .iter()
            .zip(places)
            .map(|(m, pl)| (v.module.outputs[usize::from(m.output)].name.to_string(), *pl))
            .collect())
    })
    .expect("the scratch arena is free")
}

/// The varyings of `mode` (`shader_out` of a vertex shader, `shader_in`
/// of a fragment shader) Mesa's print at the `ssa` point names but does
/// not declare: (name, precision word, type word).
fn undeclared(ssa: &str, mode: &str) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for l in ssa.lines() {
        let Some(at) = l.find("= deref_var &") else { continue };
        let rest = &l[at + "= deref_var &".len()..];
        let Some(sp) = rest.find(' ') else { continue };
        let name = &rest[..sp];
        let ty = rest[sp..].trim().trim_start_matches('(').trim_end_matches(')');
        let Some(ty) = ty.strip_prefix(mode).and_then(|t| t.strip_prefix(' ')) else { continue };
        if decl_line(ssa, mode, name).is_some() || out.iter().any(|m| m.0 == name) {
            continue;
        }
        let (prec, glsl) = match ty.split_once(' ') {
            Some((p, g)) if matches!(p, "highp" | "mediump" | "lowp") => (p, g),
            _ => ("", ty),
        };
        out.push((name.to_string(), prec.to_string(), glsl.to_string()));
    }
    out
}

/// The `decl_var` line of the variable `name` of `mode`.
fn decl_line<'t>(ssa: &'t str, mode: &str, name: &str) -> Option<&'t str> {
    ssa.lines().find(|l| decl_mode_is(l, mode) && l.contains(&format!(" {name} (")))
}

/// Whether `line` declares a variable of `mode`, after the qualifiers
/// `print_var_decl` writes before the mode ([`parse::decl_qualifiers`]).
fn decl_mode_is(line: &str, mode: &str) -> bool {
    line.strip_prefix("decl_var ")
        .and_then(|r| parse::decl_qualifiers(r).1.strip_prefix(mode))
        .is_some_and(|r| r.starts_with(' '))
}

/// The `VARYING_SLOT_VAR<n>` location of a `decl_var` line, as a
/// `VARYING_SLOT_*` value.
fn decl_location(line: &str) -> Option<i32> {
    let n = line.split(" (VARYING_SLOT_VAR").nth(1)?.split('.').next()?.parse::<i32>().ok()?;
    Some(link_varyings::VARYING_SLOT_VAR0 + n)
}

/// The print `ssa` at the `ssa` point with its varyings of `mode` at their
/// temporary places. The last print before that point can be older than
/// the link when no pass printed in between: its varyings are at
/// location -1, which `nir_print` does not declare (nir_print.c:
/// 3135-3155), and the link's `assign_initial_varying_locations` has
/// given each pair its temporary place since. Such a varying gets a
/// `decl_var` line at its pair's place ([`link_places`]), or at none
/// (-1) when it is not paired; a declared one must be at its pair's
/// place, else the reference is refused.
fn at_temporary_places(ssa: &str, mode: &str, places: &[(String, Place)]) -> Result<String, String> {
    for (name, p) in places {
        if let Some(l) = decl_line(ssa, mode, name) {
            if decl_location(l) != Some(p.temp) {
                return Err("the reference: a varying at another place than the link's temporary one".to_string());
            }
        }
    }
    let mut decls = String::new();
    for (name, prec, glsl) in undeclared(ssa, mode) {
        let prec = if prec.is_empty() { String::new() } else { format!("{prec} ") };
        decls.push_str(&format!("decl_var {mode} INTERP_MODE_NONE none {prec}{glsl} {name}"));
        if let Some((_, p)) = places.iter().find(|x| x.0 == name) {
            let comps = match glsl.strip_prefix(['i', 'u', 'b']).unwrap_or(&glsl).strip_prefix("vec") {
                Some(n) => n.parse::<usize>().unwrap_or(4),
                None => 1,
            };
            let n = p.temp - link_varyings::VARYING_SLOT_VAR0;
            decls.push_str(&format!(" (VARYING_SLOT_VAR{n}.{}, 0, 0)", &"xyzw"[..comps.min(4)]));
        }
        decls.push('\n');
    }
    let Some(at) = ssa.find("decl_function ") else { return Ok(ssa.to_string()) };
    Ok(format!("{}{}{}", &ssa[..at], decls, &ssa[at..]))
}

/// The precision of each varying of `mode` the print declares:
/// (`VARYING_SLOT_*`, first component, `GLSL_PRECISION_*`).
fn io_precisions(ssa: &str, mode: &str) -> Vec<(u8, u8, u8)> {
    let mut out = Vec::new();
    for l in ssa.lines().filter(|l| decl_mode_is(l, mode)) {
        let Some((_, loc)) = l.rsplit_once(" (VARYING_SLOT_VAR") else { continue };
        let mut it = loc.splitn(2, '.');
        let Some(n) = it.next().and_then(|n| n.parse::<u8>().ok()) else { continue };
        let frac = it.next().and_then(|r| r.bytes().next()).map_or(0, |c| match c {
            b'y' => 1,
            b'z' => 2,
            b'w' => 3,
            _ => 0,
        });
        let p = if l.contains(" lowp ") {
            3
        } else if l.contains(" mediump ") {
            2
        } else if l.contains(" highp ") {
            1
        } else {
            0
        };
        out.push((VARYING_SLOT_VAR0 + n, frac, p));
    }
    out
}

/// The pipeline's NIR of `variant`, printed and normalised, or the
/// pipeline's refusal, or (inside) the test reader's. `trace` sees every
/// pass that changed the shader.
fn run_vertex(
    ssa: &'static str,
    variant: Variant,
    opts: &Options,
    trace: pipeline::Trace,
) -> Result<Result<String, String>, PassError> {
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = match read_back(&arena, Stage::Vertex, ssa) {
        Ok(sh) => sh,
        Err(r) => return Ok(Err(r)),
    };
    pipeline::vertex(&mut sh, variant, opts, trace)?;
    Ok(Ok(normalise(&parse::printed(&mut sh))))
}

/// One pair's vertex verdicts (position, varying) from its texts.
fn vertex_verdicts(ssa: &'static str, position: &str, varying: &str, link: &Link) -> [Verdict; 2] {
    let opts = vertex_options(link);
    let one = |variant, want: &str| {
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_vertex(ssa, variant, &opts, None)));
        match got {
            /* the reader refuses by text; a panic is a pass's defect */
            Err(_) => Verdict::Differ("a pass panicked".to_string()),
            Ok(Err(e)) => Verdict::Refused(refusal(e)),
            Ok(Ok(Err(r))) => Verdict::Refused(r),
            Ok(Ok(Ok(got))) => {
                let want = normalise(&parse::impl_of(want));
                if got == want {
                    Verdict::Equal
                } else {
                    let at = got.lines().zip(want.lines()).position(|(g, w)| g != w).unwrap_or(0);
                    Verdict::Differ(format!(
                        "line {at}: ours `{}`, Mesa `{}`",
                        got.lines().nth(at).unwrap_or(""),
                        want.lines().nth(at).unwrap_or("")
                    ))
                }
            }
        }
    };
    [one(Variant::Position, position), one(Variant::Varying, varying)]
}

/// The fragment shader's reads ([`pipeline::fragment_reads`] on its `ssa`
/// print, at the final places, where the vertex outputs are too) and
/// whether the link may move one of its instructions into the vertex
/// shader; `None` when the print does not read back or the pipeline
/// refuses it (a panic is a defect: the test fails).
fn fs_reads(fs_ssa: &str, places: &[Place]) -> Option<(Vec<(u8, u8)>, bool)> {
    if fs_ssa.is_empty() {
        return None;
    }
    let text = leak(fs_ssa.to_string());
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::try_shader(&arena, Stage::Fragment, text).ok()?;
    let r = pipeline::fragment_reads(&mut sh, Some(places)).ok()?;
    Some((r.reads[..r.n].to_vec(), r.may_move))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The counts of a run over pairs, printed; the test fails on a differ.
fn report(results: &[(String, [Verdict; 2])]) {
    let (mut equal, mut differ) = (0, 0);
    let mut refused: Vec<(String, u32)> = Vec::new();
    for (name, vs) in results {
        for (k, v) in vs.iter().enumerate() {
            match v {
                Verdict::Equal => equal += 1,
                Verdict::Refused(r) => match refused.iter_mut().find(|x| x.0 == *r) {
                    Some(x) => x.1 += 1,
                    None => refused.push((r.clone(), 1)),
                },
                Verdict::Differ(d) => {
                    differ += 1;
                    std::eprintln!("DIFFER {name} {}: {d}", if k == 0 { "vs.position" } else { "vs.varying" });
                }
            }
        }
    }
    refused.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    std::eprintln!(
        "vertex variants: {equal} equal, {differ} differ, {} refused",
        refused.iter().map(|r| r.1).sum::<u32>()
    );
    for (r, n) in &refused {
        std::eprintln!("  {n:5} {r}");
    }
    assert_eq!(differ, 0, "a vertex variant differs from Mesa's");
}

/// A pair's prints at the `ssa` point, with its varyings at their
/// temporary places, and its link facts.
struct PairLink {
    vs_ssa: String,
    fs_ssa: String,
    link: Link,
}

/// The one place the tests take the varying link from: every test,
/// vertex or fragment, gets its prints and link facts here.
///
/// The link of a pair from its sources and Mesa's `ssa` prints: the
/// varyings' places as the link makes them ([`link_places`]), the prints
/// with the varyings at their temporary places ([`at_temporary_places`]),
/// the fragment shader's reads ([`fs_reads`]) and its precisions, the
/// old path's facts of the link's code motion and constants
/// ([`moved_and_constants`]), and the fragment shader's references of its
/// uniform arrays ([`fs_uniforms`]). `Err`: the refusal of both stages.
fn pair_link(vs: &str, fs: &str, vs_ssa: String, fs_ssa: &str) -> Result<PairLink, String> {
    /* An attribute the print reads but does not declare is at location
     * -1 there: the link's assign_attribute_or_color_locations
     * (gl_nir_link_varyings.c:1073) places it
     * after that print, by the program's bindings, which the tests do not
     * model. */
    if !undeclared(&vs_ssa, "shader_in").is_empty() {
        return Err(
            "the reference: a vertex input the print has not placed (the link's attribute locations)".to_string()
        );
    }
    let named = link_places(vs, fs)?;
    let vs_ssa = at_temporary_places(&vs_ssa, "shader_out", &named)?;
    let fs_ssa = if fs_ssa.is_empty() { String::new() } else { at_temporary_places(fs_ssa, "shader_in", &named)? };
    let places: Vec<Place> = named.iter().map(|n| n.1).collect();
    let (moved, vs_constants) = moved_and_constants(vs, fs);
    let precisions = Some(io_precisions(&fs_ssa, "shader_in").iter().map(|p| (p.0, p.2)).collect());
    let mut link = Link { reads: None, precisions, places, moved, vs_constants, fs_uniforms: None };
    if let Some((reads, may_move)) = fs_reads(&fs_ssa, &link.places) {
        link.reads = Some(reads);
        if may_move {
            link.moved = link.moved.max(1);
        }
        link.fs_uniforms = fs_uniforms(&vs_ssa, &fs_ssa, &link);
    }
    Ok(PairLink { vs_ssa, fs_ssa, link })
}

/// The fragment shader's references of its uniform arrays at the link
/// ([`pipeline::fragment_uniforms`], after the vertex shader's
/// [`pipeline::vertex_link`] it needs), for the vertex shader's
/// `update_array_sizes`; `None` when a stage does not read back or is
/// refused before (a panic is a defect: the test fails).
fn fs_uniforms(vs_ssa: &str, fs_ssa: &str, link: &Link) -> Option<Vec<(&'static str, u32)>> {
    let (vs_text, fs_text) = (leak(vs_ssa.to_string()), leak(fs_ssa.to_string()));
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut vsh = parse::try_shader(&arena, Stage::Vertex, vs_text).ok()?;
    let vl = pipeline::vertex_link(&mut vsh, &vertex_options(link)).ok()?;
    let precisions = io_precisions(vs_ssa, "shader_out");
    let opts = fragment_options(link, &vl, &precisions);
    let mut fsh = parse::try_shader(&arena, Stage::Fragment, fs_text).ok()?;
    let u = pipeline::fragment_uniforms(&mut fsh, &opts).ok()?;
    Some(u.as_slice().iter().map(|a| (leak(a.0.to_string()), a.1)).collect())
}

/// One pair's vertex verdicts from its sources and Mesa's texts: the
/// prints at the `ssa` point ([`pair_link`]) and the two prints at
/// selection.
fn pair_verdicts(vs: &str, fs: &str, vs_ssa: String, fs_ssa: &str, position: &str, varying: &str) -> [Verdict; 2] {
    match pair_link(vs, fs, vs_ssa, fs_ssa) {
        Ok(p) => vertex_verdicts(leak(p.vs_ssa), position, varying, &p.link),
        Err(r) => [Verdict::Refused(r.clone()), Verdict::Refused(r)],
    }
}

/// The vertex shader's options from a pair's link facts.
fn vertex_options<'o>(link: &'o Link) -> Options<'o> {
    Options {
        arch: 10,
        link: VaryingLink {
            reads: link.reads.as_deref(),
            fs_precision: link.precisions.as_deref(),
            places: Some(&link.places),
            moved: link.moved,
            vs_constants: link.vs_constants,
            uniforms: link.fs_uniforms.as_deref(),
        },
    }
}

/// The fragment shader's options from a pair's link facts and the vertex
/// shader's ([`pipeline::vertex_link`], its output `precisions`).
fn fragment_options<'o>(
    link: &'o Link,
    vl: &'o pipeline::VertexLink<'o>,
    precisions: &'o [(u8, u8, u8)],
) -> pipeline::FragmentOptions<'o> {
    pipeline::FragmentOptions {
        arch: 10,
        link: FragmentLink {
            writes: Some(&vl.writes[..vl.n]),
            vs_precision: Some(precisions),
            places: Some(&link.places),
            moved: link.moved,
            vs_constants: link.vs_constants,
            uniforms: Some(vl.uniforms.as_slice()),
        },
        varying_layout: Some(&vl.layout),
        nr_cbufs_for_fragcolor: 1,
    }
}

/// The fragment pipeline's NIR of a pair (its link from [`pair_link`]),
/// printed and normalised, with the `outputs_written` it gives, or the
/// refusal: the vertex shader's link and layout first
/// ([`pipeline::vertex_link`]), then the fragment shader.
fn run_fragment(p: &PairLink, trace: pipeline::Trace) -> Result<(String, u64), String> {
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let fs_text = leak(p.fs_ssa.clone());
    if p.link.reads.is_none() {
        /* the fragment shader's own refusal before the vertex shader's
         * "reads not known", which follows from it */
        let mut fsh = read_back(&arena, Stage::Fragment, fs_text)?;
        if let Err(e) = pipeline::fragment_reads(&mut fsh, Some(&p.link.places)) {
            return Err(format!("the fragment shader at the link: {}", refusal(e)));
        }
    }
    let vs_text = leak(p.vs_ssa.clone());
    let mut vsh = read_back(&arena, Stage::Vertex, vs_text)?;
    let vl = pipeline::vertex_link(&mut vsh, &vertex_options(&p.link))
        .map_err(|e| format!("the vertex shader: {}", refusal(e)))?;
    let precisions = io_precisions(&p.vs_ssa, "shader_out");
    let opts = fragment_options(&p.link, &vl, &precisions);
    let mut fsh = read_back(&arena, Stage::Fragment, fs_text)?;
    let info = pipeline::fragment(&mut fsh, &opts, trace).map_err(refusal)?;
    Ok((normalise(&parse::printed(&mut fsh)), info.outputs_written))
}

/// A print read by the test reader ([`parse::try_shader`]), or its
/// refusal naming the stage and the form it does not read.
fn read_back<'r, 'a>(arena: &'r Arena<'a>, stage: Stage, text: &'static str) -> Result<super::Shader<'r, 'a>, String> {
    parse::try_shader(arena, stage, text).map_err(|form| {
        format!("the test reader: a {} print: {form}", if stage == Stage::Vertex { "vertex" } else { "fragment" })
    })
}

/// `outputs_written` of a print's header, as `print_bitset` writes it
/// (`4`, `4-11`, `4,6`).
fn header_outputs_written(raw: &str) -> Option<u64> {
    let line = raw.lines().take_while(|l| !l.starts_with("decl_")).find_map(|l| l.strip_prefix("outputs_written: "))?;
    let mut bits = 0u64;
    for part in line.trim().split(',') {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let (a, b): (u32, u32) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        for k in a..=b {
            bits |= 1 << k;
        }
    }
    Some(bits)
}

/// One pair's fragment verdict: the pipeline's NIR against Mesa's print
/// at selection (`want`, normalised) and, when the raw print is given,
/// the `outputs_written` of its header.
fn fragment_verdict(vs: &str, fs: &str, vs_ssa: String, fs_ssa: &str, want: &str, raw: Option<&str>) -> Verdict {
    let p = match pair_link(vs, fs, vs_ssa, fs_ssa) {
        Ok(p) => p,
        Err(r) => return Verdict::Refused(r),
    };
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_fragment(&p, None)));
    match got {
        Err(_) => Verdict::Differ("a pass panicked".to_string()),
        Ok(Err(e)) => Verdict::Refused(e),
        Ok(Ok((got, written))) => {
            let want = normalise(&parse::impl_of(want));
            if got != want {
                let at = got.lines().zip(want.lines()).position(|(g, w)| g != w).unwrap_or(0);
                return Verdict::Differ(format!(
                    "line {at}: ours `{}`, Mesa `{}`",
                    got.lines().nth(at).unwrap_or(""),
                    want.lines().nth(at).unwrap_or("")
                ));
            }
            match raw.and_then(header_outputs_written) {
                Some(w) if w != written => Verdict::Differ(format!("outputs_written {written:#x} ours, {w:#x} Mesa")),
                _ => Verdict::Equal,
            }
        }
    }
}

/// The counts of a run of fragment verdicts, printed; the test fails on a
/// differ.
fn report_fragment(results: &[(String, Verdict)]) {
    let (mut equal, mut differ) = (0, 0);
    let mut refused: Vec<(String, u32)> = Vec::new();
    for (name, v) in results {
        match v {
            Verdict::Equal => equal += 1,
            Verdict::Refused(r) => match refused.iter_mut().find(|x| x.0 == *r) {
                Some(x) => x.1 += 1,
                None => refused.push((r.clone(), 1)),
            },
            Verdict::Differ(d) => {
                differ += 1;
                std::eprintln!("DIFFER {name} fs: {d}");
            }
        }
    }
    refused.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    std::eprintln!(
        "fragment shaders: {equal} equal, {differ} differ, {} refused",
        refused.iter().map(|r| r.1).sum::<u32>()
    );
    for (r, n) in &refused {
        std::eprintln!("  {n:5} {r}");
    }
    assert_eq!(differ, 0, "a fragment shader differs from Mesa's");
}

/// The committed references with Mesa's texts
/// (`tools/mali/testdata/<pair>.{vs.ssa,fs.ssa,vs.position,vs.varying}.nir`:
/// the prints at the `ssa` point as Mesa wrote them, the prints at
/// selection normalised as `tools/mali/nir_refs.sh` does). Each vertex
/// variant is equal to Mesa's or refused; the counts are printed.
#[test]
fn the_pipeline_on_the_committed_references() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the reference directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".vs.ssa.nir").map(String::from))
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no reference with Mesa's texts");
    let mut results = Vec::new();
    for n in &names {
        let read = |ext: &str| std::fs::read_to_string(format!("{dir}/{n}.{ext}")).expect("the reference's file");
        let v = pair_verdicts(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("vs.position.nir"),
            &read("vs.varying.nir"),
        );
        std::eprintln!("{n}: {:?} {:?}", v[0], v[1]);
        results.push((n.clone(), v));
    }
    report(&results);
}

/// `update_array_sizes` over both stages (gl_nir_link_uniforms.c:197-268)
/// on the committed pairs drawn for it, each `vec4 u_arr[N]` followed by
/// `vec4 u_after`: unishrink_vs (the vertex shader reads `u_arr[2]` of 6:
/// 3 elements), unishrink_fs (the fragment shader `u_arr[3]` of 6: 4),
/// unishrink_shared (the vertex shader `u_arr[1]`, the fragment shader
/// `u_arr[4]` of 8: 5 in both) and unishrink_keep (`u_arr[5]` and
/// `u_arr[1]` of 6: kept). Both vertex variants and the fragment shader
/// are Mesa's, `u_after` at the array's new end (its dword and the load
/// ranges).
#[test]
fn uniform_arrays_take_the_programs_last_element() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    for n in ["unishrink_vs", "unishrink_fs", "unishrink_shared", "unishrink_keep"] {
        let read = |ext: &str| std::fs::read_to_string(format!("{dir}/{n}.{ext}")).expect("the reference's file");
        let v = pair_verdicts(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("vs.position.nir"),
            &read("vs.varying.nir"),
        );
        assert_eq!(v, [Verdict::Equal, Verdict::Equal], "{n}");
        let f = fragment_verdict(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("fs.nir"),
            None,
        );
        assert_eq!(f, Verdict::Equal, "{n}");
    }
}

/// A mediump float uniform is float16 on panfrost (`lower_precision`
/// with `fp16_const_buffers`, lower_precision.cpp:1022-1035; pan_screen.c:
/// 588), so `nir_lower_io` and `nir_lower_uniforms_to_ubo` make a 16-bit
/// `load_ubo`: alu_transc (the fragment shader's `mediump vec4 u_a`, a
/// `16x4` load of range 8) and vsfp16_19_vec4 (the vertex shader's
/// `mediump vec4 offs`). Both vertex variants and the fragment shader are
/// Mesa's.
#[test]
fn mediump_uniforms_load_16_bits() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    for n in ["alu_transc", "vsfp16_19_vec4"] {
        let read = |ext: &str| std::fs::read_to_string(format!("{dir}/{n}.{ext}")).expect("the reference's file");
        let v = pair_verdicts(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("vs.position.nir"),
            &read("vs.varying.nir"),
        );
        assert_eq!(v, [Verdict::Equal, Verdict::Equal], "{n}");
        let f = fragment_verdict(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("fs.nir"),
            None,
        );
        assert_eq!(f, Verdict::Equal, "{n}");
    }
}

/// `nir_opt_load_store_vectorize` combines two 16-bit uniform loads at 16
/// bits (`try_vectorize` takes the low load's bit size first,
/// nir_opt_load_store_vectorize.c:1548-1549): deqp_uniarray_vec3_const_fs
/// (the fragment shader reads `mediump vec3 u_arr[4]`) and
/// deqp_unitype_vsmat3_mediump (the vertex shader reads a `mediump mat3`).
/// Both vertex variants and the fragment shader are Mesa's.
#[test]
fn mediump_uniform_loads_combine_at_16_bits() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    for n in ["deqp_uniarray_vec3_const_fs", "deqp_unitype_vsmat3_mediump"] {
        let read = |ext: &str| std::fs::read_to_string(format!("{dir}/{n}.{ext}")).expect("the reference's file");
        let v = pair_verdicts(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("vs.position.nir"),
            &read("vs.varying.nir"),
        );
        assert_eq!(v, [Verdict::Equal, Verdict::Equal], "{n}");
        let f = fragment_verdict(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("fs.nir"),
            None,
        );
        assert_eq!(f, Verdict::Equal, "{n}");
    }
}

/// A boolean uniform is a 32-bit load and a `b2b1` (`lower_load`,
/// nir_lower_io.c:543-549): alu_boolany's `bool u_b` and `bvec3 u_bv` are
/// `load_ubo`s of 32 bits, their `b2b1` a `mov` after
/// `pan_nir_lower_bool_to_bitsize`, so the selection reads the words as
/// booleans. The fragment shader and both vertex variants are Mesa's.
#[test]
fn boolean_uniforms_load_32_bits_and_a_b2b1() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let n = "alu_boolany";
    let read = |ext: &str| std::fs::read_to_string(format!("{dir}/{n}.{ext}")).expect("the reference's file");
    let v = pair_verdicts(
        &read("vert"),
        &read("frag"),
        read("vs.ssa.nir"),
        &read("fs.ssa.nir"),
        &read("vs.position.nir"),
        &read("vs.varying.nir"),
    );
    assert_eq!(v, [Verdict::Equal, Verdict::Equal]);
    let f =
        fragment_verdict(&read("vert"), &read("frag"), read("vs.ssa.nir"), &read("fs.ssa.nir"), &read("fs.nir"), None);
    assert_eq!(f, Verdict::Equal);
}

/// 16-bit uniform loads that `nir_opt_load_store_vectorize` joins at a
/// wider bit size are taken apart by `nir_extract_bits` with the unpack
/// operations (nir_builder.h:1572-1578, :1496-1500): alu_armselect's two
/// mediump `vec4`s become one `64x2` load and two `unpack_64_4x16`
/// (fragment shader), vsfp16_19_mixed's mediump `vec4 offs` a `32x4` load
/// of it and the next uniform with `unpack_32_2x16` (vertex shader). Both
/// vertex variants and the fragment shader of both pairs are Mesa's.
#[test]
fn joined_16_bit_uniforms_are_unpacked() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    for n in ["alu_armselect", "vsfp16_19_mixed"] {
        let read = |ext: &str| std::fs::read_to_string(format!("{dir}/{n}.{ext}")).expect("the reference's file");
        let v = pair_verdicts(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("vs.position.nir"),
            &read("vs.varying.nir"),
        );
        assert_eq!(v, [Verdict::Equal, Verdict::Equal], "{n}");
        let f = fragment_verdict(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("fs.nir"),
            None,
        );
        assert_eq!(f, Verdict::Equal, "{n}");
    }
}

/// All pairs of a directory of Mesa's texts (`nir_refs.sh --texts`:
/// `<dir>/<pair>/{vs.ssa.raw, fs.ssa.raw, vs.position.select.nir,
/// vs.varying.select.nir}`), when `SNIR_PIPELINE_TEXTS` names it: the
/// exploration over all 1,575 pairs.
#[test]
fn the_pipeline_on_mesa_texts() {
    let Ok(dir) = std::env::var("SNIR_PIPELINE_TEXTS") else { return };
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let filter = std::env::var("SNIR_PIPELINE_PAIRS").ok();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the texts directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| filter.as_ref().is_none_or(|f| f.split(',').any(|x| n.starts_with(x))))
        .collect();
    names.sort();
    let mut results = Vec::new();
    for n in &names {
        let read = |f: &str| std::fs::read_to_string(format!("{dir}/{n}/{f}")).unwrap_or_default();
        let vs = std::fs::read_to_string(format!("{src}/{n}.vert")).unwrap_or_default();
        let fs = std::fs::read_to_string(format!("{src}/{n}.frag")).unwrap_or_default();
        let v = pair_verdicts(
            &vs,
            &fs,
            read("vs.ssa.raw"),
            &read("fs.ssa.raw"),
            &read("vs.position.select.nir"),
            &read("vs.varying.select.nir"),
        );
        if std::env::var("SNIR_PIPELINE_VERBOSE").is_ok() {
            std::eprintln!("PAIR {n} {:?} {:?}", v[0], v[1]);
        }
        results.push((n.clone(), v));
    }
    report(&results);
}

/// The dumps of a `NIR_DEBUG=print_vs` stream: (pass name, the print after
/// it), for each pass that printed one, in order.
fn stream_dumps(text: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k < lines.len() {
        let l = lines[k].strip_suffix(" (finished)").unwrap_or(lines[k]);
        let is_name = !l.is_empty()
            && l.bytes().next().is_some_and(|c| c.is_ascii_lowercase())
            && l.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_');
        if is_name && lines.get(k + 1).is_some_and(|n| n.starts_with("shader:")) {
            let mut j = k + 1;
            while j < lines.len() && lines[j] != "}" {
                j += 1;
            }
            out.push((l.to_string(), lines[k + 1..=j.min(lines.len() - 1)].join("\n") + "\n"));
            k = j + 1;
            continue;
        }
        if is_name {
            out.push((l.to_string(), String::new()));
        }
        k += 1;
    }
    out
}

/// A pair's stream followed pass by pass (`SNIR_PIPELINE_STREAM` names a
/// `NIR_DEBUG=print_vs` stream of the pair `SNIR_PIPELINE_PAIR`): the
/// first pass whose print differs is reported. A tool for the porting
/// work, not a check.
#[test]
fn the_pipeline_follows_a_stream() {
    let (Ok(path), Ok(pair)) = (std::env::var("SNIR_PIPELINE_STREAM"), std::env::var("SNIR_PIPELINE_PAIR")) else {
        return;
    };
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let text = std::fs::read_to_string(&path).expect("the stream");
    let dumps = stream_dumps(&text);
    /* the ssa point: the last print before the first find_array_copies */
    let first = dumps.iter().position(|d| d.0 == "nir_opt_find_array_copies").expect("the ssa point");
    let ssa = dumps[..first].iter().rev().find(|d| !d.1.is_empty()).expect("a print before it").1.clone();
    let mesa: Vec<(String, String)> = dumps[first..].iter().filter(|d| !d.1.is_empty()).cloned().collect();
    let vs = std::fs::read_to_string(format!("{src}/{pair}.vert")).unwrap();
    let fs = std::fs::read_to_string(format!("{src}/{pair}.frag")).unwrap();
    let fs_ssa =
        std::env::var("SNIR_PIPELINE_FS_SSA").ok().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let p = match pair_link(&vs, &fs, ssa, &fs_ssa) {
        Ok(p) => p,
        Err(r) => {
            std::eprintln!("refused: {r}");
            return;
        }
    };
    let (ssa, link) = (p.vs_ssa, p.link);
    std::eprintln!("link: reads {:?} moved {} constants {}", link.reads, link.moved, link.vs_constants);
    let opts = vertex_options(&link);
    let ssa = leak(ssa);
    let mut at = 0usize;
    let mut failed = false;
    let mut trace = |names: &[&'static str], sh: &mut super::Shader| {
        if failed {
            return;
        }
        let ours = normalise(&parse::printed(sh));
        let last = *names.last().unwrap();
        while at < mesa.len() && names[..names.len() - 1].contains(&mesa[at].0.as_str()) {
            at += 1;
        }
        let Some((name, dump)) = mesa.get(at) else {
            std::eprintln!("ours {last}: Mesa's stream has ended");
            failed = true;
            return;
        };
        let theirs = normalise(&parse::impl_of(dump));
        if name != last || ours != theirs {
            std::eprintln!("FIRST DIFFERENCE at Mesa print {at} ({name}), ours after {names:?}");
            for (k, (o, t)) in ours.lines().zip(theirs.lines()).enumerate() {
                let mark = if o == t { " " } else { "*" };
                std::eprintln!("{mark}{k:3} ours  {o}\n{mark}{k:3} mesa  {t}");
            }
            std::eprintln!("ours {} lines, Mesa {} lines", ours.lines().count(), theirs.lines().count());
            failed = true;
            return;
        }
        std::eprintln!("ok {at} {last}");
        at += 1;
    };
    let r = run_vertex(ssa, Variant::Position, &opts, Some(&mut trace));
    std::eprintln!("position: {:?}", r.as_ref().map(|r| r.as_ref().map(|_| "done")).map_err(|e| refusal(*e)));
}

/// The committed references' fragment shaders
/// (`tools/mali/testdata/<pair>.fs.nir`: Mesa's print at selection,
/// normalised as `tools/mali/nir_refs.sh` does, beside the `ssa` prints
/// the vertex test reads): each is equal to Mesa's or refused; the counts
/// are printed.
#[test]
fn the_fragment_pipeline_on_the_committed_references() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the reference directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".fs.nir").map(String::from))
        .filter(|n| !n.ends_with(".fs.ssa"))
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no reference with Mesa's fragment text");
    let mut results = Vec::new();
    for n in &names {
        let read = |ext: &str| std::fs::read_to_string(format!("{dir}/{n}.{ext}")).expect("the reference's file");
        let v = fragment_verdict(
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("fs.nir"),
            None,
        );
        std::eprintln!("{n}: {v:?}");
        results.push((n.clone(), v));
    }
    report_fragment(&results);
}

/// The fragment shaders of all pairs of a directory of Mesa's texts
/// (`nir_refs.sh --texts`: `<dir>/<pair>/{vs.ssa.raw, fs.ssa.raw,
/// fs.select.nir, fs.select.raw}`), when `SNIR_PIPELINE_TEXTS` names it:
/// the exploration over all 1,575 pairs. The raw print's header gives
/// `outputs_written` to compare too.
#[test]
fn the_fragment_pipeline_on_mesa_texts() {
    let Ok(dir) = std::env::var("SNIR_PIPELINE_TEXTS") else { return };
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let filter = std::env::var("SNIR_PIPELINE_PAIRS").ok();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the texts directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| filter.as_ref().is_none_or(|f| f.split(',').any(|x| n.starts_with(x))))
        .collect();
    names.sort();
    let mut results = Vec::new();
    for n in &names {
        let read = |f: &str| std::fs::read_to_string(format!("{dir}/{n}/{f}")).unwrap_or_default();
        let vs = std::fs::read_to_string(format!("{src}/{n}.vert")).unwrap_or_default();
        let fs = std::fs::read_to_string(format!("{src}/{n}.frag")).unwrap_or_default();
        let raw = read("fs.select.raw");
        let v = if raw.is_empty() {
            Verdict::Refused("the reference: no fragment print at selection".to_string())
        } else {
            fragment_verdict(&vs, &fs, read("vs.ssa.raw"), &read("fs.ssa.raw"), &read("fs.select.nir"), Some(&raw))
        };
        if std::env::var("SNIR_PIPELINE_VERBOSE").is_ok() {
            std::eprintln!("PAIR {n} {v:?}");
        }
        results.push((n.clone(), v));
    }
    report_fragment(&results);
}

/// A pair's fragment stream followed pass by pass
/// (`SNIR_PIPELINE_FS_STREAM` names a `NIR_DEBUG=print_fs` stream of the
/// pair `SNIR_PIPELINE_PAIR`, `SNIR_PIPELINE_TEXTS` the texts with its
/// vertex `ssa` print): the first pass whose print differs is reported. A
/// tool for the porting work, not a check.
#[test]
fn the_fragment_pipeline_follows_a_stream() {
    let (Ok(path), Ok(pair), Ok(dir)) = (
        std::env::var("SNIR_PIPELINE_FS_STREAM"),
        std::env::var("SNIR_PIPELINE_PAIR"),
        std::env::var("SNIR_PIPELINE_TEXTS"),
    ) else {
        return;
    };
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let text = std::fs::read_to_string(&path).expect("the stream");
    let dumps = stream_dumps(&text);
    let first = dumps.iter().position(|d| d.0 == "nir_opt_find_array_copies").expect("the ssa point");
    let fs_ssa = dumps[..first].iter().rev().find(|d| !d.1.is_empty()).expect("a print before it").1.clone();
    let mesa: Vec<(String, String)> = dumps[first..].iter().filter(|d| !d.1.is_empty()).cloned().collect();
    let vs = std::fs::read_to_string(format!("{src}/{pair}.vert")).unwrap();
    let fs = std::fs::read_to_string(format!("{src}/{pair}.frag")).unwrap();
    let vs_ssa = std::fs::read_to_string(format!("{dir}/{pair}/vs.ssa.raw")).unwrap();
    let p = match pair_link(&vs, &fs, vs_ssa, &fs_ssa) {
        Ok(p) => p,
        Err(r) => {
            std::eprintln!("refused: {r}");
            return;
        }
    };
    std::eprintln!("link: reads {:?} moved {} constants {}", p.link.reads, p.link.moved, p.link.vs_constants);
    let mut at = 0usize;
    let mut failed = false;
    let mut trace = |names: &[&'static str], sh: &mut super::Shader| {
        if failed {
            return;
        }
        let ours = normalise(&parse::printed(sh));
        let last = *names.last().unwrap();
        while at < mesa.len() && names[..names.len() - 1].contains(&mesa[at].0.as_str()) {
            at += 1;
        }
        let Some((name, dump)) = mesa.get(at) else {
            std::eprintln!("ours {last}: Mesa's stream has ended");
            failed = true;
            return;
        };
        let theirs = normalise(&parse::impl_of(dump));
        if name != last || ours != theirs {
            std::eprintln!("FIRST DIFFERENCE at Mesa print {at} ({name}), ours after {names:?}");
            for (k, (o, t)) in ours.lines().zip(theirs.lines()).enumerate() {
                let mark = if o == t { " " } else { "*" };
                std::eprintln!("{mark}{k:3} ours  {o}\n{mark}{k:3} mesa  {t}");
            }
            std::eprintln!("ours {} lines, Mesa {} lines", ours.lines().count(), theirs.lines().count());
            failed = true;
            return;
        }
        std::eprintln!("ok {at} {last}");
        at += 1;
    };
    let r = run_fragment(&p, Some(&mut trace));
    std::eprintln!("fragment: {:?}", r.as_ref().map(|_| "done"));
}

/// The blend shader of a key through [`pipeline::blend`], each print
/// compared with Mesa's stream of the same key, pass by pass: `stream`
/// is `pan_shc --blend` with `NIR_DEBUG=print_fs,print_internal`
/// (tools/mali/README-pan_shc.md "Blend shaders"; without
/// `print_no_inline_consts`, as this printer writes the constant
/// sources). The first difference, or the end of either stream, is the
/// error.
fn blend_follows(key: &str, stream: &str) -> Result<usize, String> {
    let dumps = stream_dumps(stream);
    let mesa: Vec<(String, String)> = dumps.into_iter().filter(|d| !d.1.is_empty()).collect();
    let key = crate::shaderc::online::mali::tests::blend_key(key);
    let mut at = 0usize;
    let mut first: Option<String> = None;
    let mut trace = |names: &[&'static str], sh: &mut super::Shader| {
        if first.is_some() {
            return;
        }
        let last = *names.last().unwrap();
        let Some((name, dump)) = mesa.get(at) else {
            first = Some(format!("ours after {last}: Mesa's stream has ended"));
            return;
        };
        let ours = normalise(&parse::printed(sh));
        let theirs = normalise(&parse::impl_of(dump));
        if name != last || ours != theirs {
            let mut text = format!("Mesa print {at} ({name}), ours after {names:?}\n");
            for (k, (o, t)) in ours.lines().zip(theirs.lines()).enumerate() {
                let mark = if o == t { " " } else { "*" };
                text.push_str(&format!("{mark}{k:3} ours  {o}\n{mark}{k:3} mesa  {t}\n"));
            }
            first = Some(text);
            return;
        }
        at += 1;
    };
    let r = store::with_scratch(|sc| {
        let mut sh = super::Shader::new(sc, Stage::Fragment).map_err(|e| format!("{e:?}"))?;
        crate::shaderc::online::mali::blend_nir::build_snir(&mut sh, key).map_err(refusal)?;
        pipeline::blend(&mut sh, Some(&mut trace)).map_err(refusal)
    })
    .expect("the scratch arena is free");
    r?;
    if let Some(f) = first {
        return Err(f);
    }
    if at != mesa.len() {
        return Err(format!("ours ended at Mesa print {at} of {}", mesa.len()));
    }
    Ok(at)
}

/// The blend shader's NIR follows Mesa's after every pass that changes it,
/// for the keys of tools/mali/testdata/blend_stream_*.txt (`pan_shc
/// --blend` streams, their first line the key): a constant colour against
/// its inverse, reverse subtract with SRC_ALPHA_SATURATE and a colour mask
/// (blend_nir.rs's unit case), min at 4x with an fp32 colour.
#[test]
fn the_blend_pipeline_follows_mesa_s_stream() {
    for (name, text) in [
        ("blend_stream_c_ic", include_str!("../../../../../tools/mali/testdata/blend_stream_c_ic.txt")),
        ("blend_stream_rsub_mask", include_str!("../../../../../tools/mali/testdata/blend_stream_rsub_mask.txt")),
        ("blend_stream_min_4x_f32", include_str!("../../../../../tools/mali/testdata/blend_stream_min_4x_f32.txt")),
    ] {
        let (key, stream) = text.split_once('\n').expect("the key line");
        match blend_follows(key, stream) {
            Ok(n) => std::eprintln!("{name}: {n} prints equal"),
            Err(e) => panic!("{name} ({key}): {e}"),
        }
    }
}

/// [`blend_follows`] on a stream `SNIR_BLEND_STREAM` names, of the key
/// `SNIR_BLEND_KEY`: a tool for the porting work, not a check.
#[test]
fn the_blend_pipeline_follows_a_stream() {
    let (Ok(path), Ok(key)) = (std::env::var("SNIR_BLEND_STREAM"), std::env::var("SNIR_BLEND_KEY")) else {
        return;
    };
    let text = std::fs::read_to_string(path).expect("the stream");
    match blend_follows(&key, &text) {
        Ok(n) => std::eprintln!("{key}: {n} prints equal"),
        Err(e) => panic!("{key}: {e}"),
    }
}
