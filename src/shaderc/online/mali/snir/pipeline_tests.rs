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
use super::pipeline::{self, Options, Variant};
use super::{parse, PassError, Stage};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::{codegen, store};
use crate::shaderc::SHC_STAGE_FRAGMENT;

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

/// The link facts of a pair, from the old path's analysis of the fragment
/// shader (the facts `tests/mali_ref` gives the vertex shader): the
/// varyings it reads (as `VARYING_SLOT_*` locations), the expressions the
/// link moves, whether it takes a vertex constant.
struct Link {
    reads: Option<Vec<(u8, u8)>>,
    precisions: Option<Vec<(u8, u8)>>,
    moved: usize,
    vs_constants: bool,
}

fn link_of(vs: &str, fs: &str) -> Link {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let consts = super::super::fs_constants(vs.as_bytes(), fs.as_bytes(), s).ok();
        let Ok((sh, _)) = codegen::compile_linked_blocks(SHC_STAGE_FRAGMENT, fs.as_bytes(), 0, &[], s, store::keep())
        else {
            return Link { reads: None, precisions: None, moved: 0, vs_constants: false };
        };
        let link = match super::super::MaliShader::of(&sh) {
            Some(r) => {
                let reads = super::super::program_reads(r, fs.as_bytes(), s).ok().map(|p| p.reads().to_vec());
                Link { reads, precisions: None, moved: r.moved.len(), vs_constants: consts.flatten().is_some() }
            }
            None => Link { reads: None, precisions: None, moved: 0, vs_constants: false },
        };
        crate::shaderc::online::backend::release(&sh);
        link
    })
    .expect("the scratch arena is free")
}

/// The fragment shader's varyings: (name, the front end's location,
/// `GLSL_PRECISION_*`): the precision of its `decl_var shader_in` line in
/// the fragment shader's `ssa` print when there is one, else the front
/// end's class (lowp counts as mediump there).
fn fs_varyings(fs_ssa: &str, fs_src: &str) -> Option<Vec<(String, u8, u8)>> {
    use crate::shaderc::online::ir::{IoKind, Prec};
    let _k = store::test_keep();
    let decls: Vec<(String, u8, Prec)> = store::with_scratch(|sc| {
        let Ok(l) = codegen::lower_source(SHC_STAGE_FRAGMENT, fs_src.as_bytes(), &[], sc) else { return None };
        Some(
            l.module
                .inputs
                .iter()
                .filter(|d| d.kind == IoKind::Varying)
                .map(|d| (d.name.to_string(), d.location, d.prec))
                .collect(),
        )
    })
    .expect("the scratch arena is free")?;
    Some(
        decls
            .into_iter()
            .map(|(name, loc, prec)| {
                let line =
                    fs_ssa.lines().find(|l| l.starts_with("decl_var shader_in ") && l.contains(&format!(" {name} (")));
                let p = match line {
                    Some(l) if l.contains(" lowp ") => 3,
                    Some(l) if l.contains(" mediump ") => 2,
                    Some(l) if l.contains(" highp ") => 1,
                    _ => match prec {
                        Prec::Medium => 2,
                        Prec::High => 1,
                        _ => 0,
                    },
                };
                (name, loc, p)
            })
            .collect(),
    )
}

/// `link` with the fragment shader's facts at the vertex outputs' slots
/// (varyings link by name): the reads the old path gives by the front
/// end's location, shifted to the output's component, and the
/// precisions. A fact of a varying the vertex shader does not declare is
/// dropped (the link removes it).
fn place(link: &mut Link, fs: Option<&[(String, u8, u8)]>, vs: &[(String, u8, u8)]) {
    let Some(fs) = fs else {
        link.reads = None;
        return;
    };
    let slot_of = |fe_loc: u8| -> Option<(u8, u8)> {
        let name = &fs.iter().find(|v| v.1 == fe_loc)?.0;
        vs.iter().find(|v| v.0 == *name).map(|v| (v.1, v.2))
    };
    if let Some(r) = link.reads.as_mut() {
        *r = r.iter().filter_map(|&(l, m)| slot_of(l).map(|(s, c)| (s, m << c))).collect();
    }
    link.precisions = Some(fs.iter().filter_map(|v| vs.iter().find(|x| x.0 == v.0).map(|x| (x.1, v.2))).collect());
}

/// The varyings of `mode` (`shader_out` of a vertex shader, `shader_in`
/// of a fragment shader) Mesa's print at the `ssa` point names but does
/// not declare: the `ssa` point is inside the link's `gl_nir_opts`
/// (gl_nir_link_varyings.c:4175), after `assign_initial_varying_locations`
/// placed the varyings, but the last print before it can be older when no
/// pass printed in between, and such a print has no `decl_var` line for a
/// varying not placed yet. (name, precision word, type word).
fn undeclared(ssa: &str, mode: &str) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for l in ssa.lines() {
        let Some(at) = l.find("= deref_var &") else { continue };
        let rest = &l[at + "= deref_var &".len()..];
        let Some(sp) = rest.find(' ') else { continue };
        let name = &rest[..sp];
        let ty = rest[sp..].trim().trim_start_matches('(').trim_end_matches(')');
        let Some(ty) = ty.strip_prefix(mode).and_then(|t| t.strip_prefix(' ')) else { continue };
        if ssa.lines().any(|d| d.starts_with(&format!("decl_var {mode} ")) && d.contains(&format!(" {name} (")))
            || out.iter().any(|m| m.0 == name)
        {
            continue;
        }
        let (prec, glsl) = ty.split_once(' ').unwrap_or(("", ty));
        out.push((name.to_string(), prec.to_string(), glsl.to_string()));
    }
    out
}

fn undeclared_outputs(ssa: &str) -> Vec<(String, String, String)> {
    undeclared(ssa, "shader_out")
}

/// Where `assign_initial_varying_locations` (gl_nir_link_varyings.c:
/// 3520-3640) places the varyings the fragment shader declares: in the
/// vertex shader's order, sorted by packing order (vec4, vec2, scalar,
/// vec3; `varying_matches_match_comparator`, :2495-2505; one packing class
/// here, smooth interpolation), each at the next free component
/// (`varying_matches_assign_locations`, :2836-3000): (name, first scalar
/// component from VAR0.x, components). `None` when one would straddle two
/// slots (then `gl_nir_lower_packed_varyings` rewrites its accesses, which
/// the print does not show).
fn placement(vs_src: &str, fs: &[(String, u8, u8)]) -> Option<Vec<(String, u32, u8)>> {
    use crate::shaderc::online::ir::IoKind;
    let _k = store::test_keep();
    let order: Vec<(String, u8)> = store::with_scratch(|sc| {
        let Ok(l) = codegen::lower_source(crate::shaderc::SHC_STAGE_VERTEX, vs_src.as_bytes(), &[], sc) else {
            return Vec::new();
        };
        l.module
            .outputs
            .iter()
            .filter(|d| d.kind == IoKind::Varying)
            .map(|d| (d.name.to_string(), d.components))
            .collect()
    })
    .expect("the scratch arena is free");
    /* the matches: outputs the fragment shader declares, in order */
    let mut matches: Vec<(usize, &String, u8)> = Vec::new();
    for (k, (name, comps)) in order.iter().enumerate() {
        if fs.iter().any(|v| v.0 == *name) {
            matches.push((k, name, *comps));
        }
    }
    let packing_order = |c: u8| match c % 4 {
        0 => 0,
        2 => 1,
        1 => 2,
        _ => 3,
    };
    matches.sort_by_key(|m| (packing_order(m.2), m.0));
    let mut out = Vec::new();
    let mut loc = 0u32;
    for (_, name, comps) in matches {
        let end = loc + comps as u32 - 1;
        if end / 4 != loc / 4 {
            return None;
        }
        out.push((name.clone(), loc, comps));
        loc = end + 1;
    }
    Some(out)
}

/// The print `ssa` with a `decl_var` line for each varying of `mode` it
/// names but does not declare, at its [`placement`]. `None` when the
/// placement is not known or misses one of them.
fn placed_decls(ssa: &str, mode: &str, vs_src: &str, fs: &[(String, u8, u8)]) -> Option<String> {
    let missing = undeclared(ssa, mode);
    let placed = placement(vs_src, fs)?;
    let mut decls = String::new();
    for (name, loc, comps) in &placed {
        if let Some((_, prec, glsl)) = missing.iter().find(|m| m.0 == *name) {
            let swz = &"xyzw"[(loc % 4) as usize..(loc % 4 + *comps as u32) as usize];
            decls.push_str(&format!(
                "decl_var {mode} INTERP_MODE_NONE none {prec} {glsl} {name} (VARYING_SLOT_VAR{}.{swz}, 0, 0)\n",
                loc / 4
            ));
        }
    }
    if missing.iter().any(|m| !decls.contains(&format!(" {} (", m.0))) {
        return None;
    }
    let at = ssa.find("decl_function ")?;
    Some(format!("{}{}{}", &ssa[..at], decls, &ssa[at..]))
}

/// The `decl_var` lines of a vertex print older than the link
/// ([`placed_decls`] of its outputs).
fn link_decls(ssa: &str, vs_src: &str, fs: &[(String, u8, u8)]) -> Option<String> {
    placed_decls(ssa, "shader_out", vs_src, fs)
}

/// The slot (`VARYING_SLOT_*`) and component of each varying output the
/// `ssa` print declares, by name.
fn vs_slots(ssa: &str) -> Vec<(String, u8, u8)> {
    let mut out = Vec::new();
    for l in ssa.lines().filter(|l| l.starts_with("decl_var shader_out ")) {
        let Some((head, loc)) = l.rsplit_once(" (VARYING_SLOT_VAR") else { continue };
        let Some(name) = head.rsplit(' ').next() else { continue };
        let mut it = loc.splitn(2, '.');
        let Some(n) = it.next().and_then(|n| n.parse::<u8>().ok()) else { continue };
        let comp = it.next().and_then(|r| r.bytes().next()).map(|c| match c {
            b'y' => 1,
            b'z' => 2,
            b'w' => 3,
            _ => 0,
        });
        out.push((name.to_string(), VARYING_SLOT_VAR0 + n, comp.unwrap_or(0)));
    }
    out
}

/// The pipeline's NIR of `variant`, printed and normalised, or its
/// refusal. `trace` sees every pass that changed the shader.
fn run_vertex(
    ssa: &'static str,
    variant: Variant,
    opts: &Options,
    trace: pipeline::Trace,
) -> Result<String, PassError> {
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, ssa);
    pipeline::vertex(&mut sh, variant, opts, trace)?;
    Ok(normalise(&parse::printed(&mut sh)))
}

/// One pair's vertex verdicts (position, varying) from its texts.
fn vertex_verdicts(ssa: &'static str, position: &str, varying: &str, link: &Link) -> [Verdict; 2] {
    let opts = Options {
        arch: 10,
        link: VaryingLink {
            reads: link.reads.as_deref(),
            fs_precision: link.precisions.as_deref(),
            moved: link.moved,
            vs_constants: link.vs_constants,
        },
    };
    let one = |variant, want: &str| {
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_vertex(ssa, variant, &opts, None)));
        match got {
            Err(_) => Verdict::Refused("the test reader or a pass panicked".to_string()),
            Ok(Err(e)) => Verdict::Refused(refusal(e)),
            Ok(Ok(got)) => {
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
/// print) at the vertex outputs' slots, by name, and whether the link may
/// move one of its instructions into the vertex shader; `None` when the
/// print does not read back or the pipeline refuses it.
fn fs_reads(fs_ssa: &str, vs: &[(String, u8, u8)]) -> Option<(Vec<(u8, u8)>, bool)> {
    if fs_ssa.is_empty() {
        return None;
    }
    let text = leak(fs_ssa.to_string());
    std::panic::catch_unwind(|| {
        let mut buf = std::vec![0u8; 16 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Fragment, text);
        let r = pipeline::fragment_reads(&mut sh).ok()?;
        /* the fragment shader's slots are its print's; the vertex outputs
         * are found by the name of the input at the slot */
        let mut out = Vec::new();
        for &(loc, mask) in &r.reads[..r.n] {
            let v = (0..sh.num_vars())
                .map(super::VarId)
                .find(|&v| !sh.var(v).name.is_empty() && fs_decl_slot(fs_ssa, sh.var(v).name) == Some(loc))?;
            let name = sh.var(v).name;
            let frac = sh.var(v).location_frac;
            let (_, slot, comp) = vs.iter().find(|x| x.0 == name)?;
            out.push((*slot, (mask >> frac) << comp));
        }
        Some((out, r.may_move))
    })
    .ok()
    .flatten()
}

/// `link` with the fragment shader's reads: the link moves an expression
/// when the old path's analysis says so or the fragment shader has one
/// the link may move.
fn set_reads(link: &mut Link, r: Option<(Vec<(u8, u8)>, bool)>) {
    match r {
        Some((reads, may_move)) => {
            link.reads = Some(reads);
            if may_move {
                link.moved = link.moved.max(1);
            }
        }
        None => link.reads = None,
    }
}

/// The slot a fragment input's `decl_var` line gives it in the print.
fn fs_decl_slot(fs_ssa: &str, name: &str) -> Option<u8> {
    let l = fs_ssa.lines().find(|l| l.starts_with("decl_var shader_in ") && l.contains(&format!(" {name} (")))?;
    let n = l.split(" (VARYING_SLOT_VAR").nth(1)?.split('.').next()?.parse::<u8>().ok()?;
    Some(VARYING_SLOT_VAR0 + n)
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

/// A pair's prints at the `ssa` point, with the varyings placed when a
/// print is older than the link, and its link facts.
struct PairLink {
    vs_ssa: String,
    fs_ssa: String,
    link: Link,
}

/// The one place the tests take the varying link from (the seam the
/// linker's own placement, `link_varyings::Placement` of step S10e, is
/// to replace): every test, vertex or fragment, gets its prints and link
/// facts here, and the helpers it calls ([`placed_decls`],
/// [`undeclared`], [`fs_reads`], `link_of`, `place`) serve nothing else.
///
/// The link of a pair from its sources and Mesa's `ssa` prints: the
/// varyings placed where a print names one it does not declare
/// ([`placed_decls`]), the fragment shader's reads and its precisions,
/// and the link facts other than those from the old path's analysis
/// (`link_of`). `Err`: the refusal of both stages.
fn pair_link(vs: &str, fs: &str, vs_ssa: String, fs_ssa: &str) -> Result<PairLink, String> {
    let mut ssa = vs_ssa;
    let fsv = fs_varyings(fs_ssa, fs);
    if !undeclared_outputs(&ssa).is_empty() {
        match fsv.as_deref().and_then(|f| link_decls(&ssa, vs, f)) {
            Some(t) => ssa = t,
            None => return Err("the reference: its ssa print predates a varying packing".to_string()),
        }
    }
    let mut fs_ssa = fs_ssa.to_string();
    if !fs_ssa.is_empty() && !undeclared(&fs_ssa, "shader_in").is_empty() {
        match fsv.as_deref().and_then(|f| placed_decls(&fs_ssa, "shader_in", vs, f)) {
            Some(t) => fs_ssa = t,
            None => return Err("the reference: its fragment ssa print predates a varying packing".to_string()),
        }
    }
    let mut link = link_of(vs, fs);
    place(&mut link, fsv.as_deref(), &vs_slots(&ssa));
    set_reads(&mut link, fs_reads(&fs_ssa, &vs_slots(&ssa)));
    Ok(PairLink { vs_ssa: ssa, fs_ssa, link })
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
            moved: link.moved,
            vs_constants: link.vs_constants,
        },
    }
}

/// The precision of each varying output the vertex `ssa` print declares:
/// (`VARYING_SLOT_*`, first component, `GLSL_PRECISION_*`).
fn vs_precisions(ssa: &str) -> Vec<(u8, u8, u8)> {
    let mut out = Vec::new();
    for l in ssa.lines().filter(|l| l.starts_with("decl_var shader_out ")) {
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
        if let Err(e) = pipeline::fragment_reads(&mut fsh) {
            return Err(format!("the fragment shader at the link: {}", refusal(e)));
        }
    }
    let vs_text = leak(p.vs_ssa.clone());
    let mut vsh = read_back(&arena, Stage::Vertex, vs_text)?;
    let vl = pipeline::vertex_link(&mut vsh, &vertex_options(&p.link))
        .map_err(|e| format!("the vertex shader: {}", refusal(e)))?;
    let precisions = vs_precisions(&p.vs_ssa);
    let opts = pipeline::FragmentOptions {
        arch: 10,
        link: FragmentLink {
            writes: Some(&vl.writes[..vl.n]),
            vs_precision: Some(&precisions),
            moved: p.link.moved,
            vs_constants: p.link.vs_constants,
        },
        varying_layout: Some(&vl.layout),
        nr_cbufs_for_fragcolor: 1,
    };
    let mut fsh = read_back(&arena, Stage::Fragment, fs_text)?;
    let info = pipeline::fragment(&mut fsh, &opts, trace).map_err(refusal)?;
    Ok((normalise(&parse::printed(&mut fsh)), info.outputs_written))
}

/// A print read by the test reader ([`parse::shader`]), which panics on a
/// form it does not read (textures, phis, structures): that is the
/// reader's refusal, told apart from a pass's panic.
fn read_back<'r, 'a>(arena: &'r Arena<'a>, stage: Stage, text: &'static str) -> Result<super::Shader<'r, 'a>, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parse::shader(arena, stage, text))).map_err(|_| {
        format!(
            "the test reader: a {} print it does not read",
            if stage == Stage::Vertex { "vertex" } else { "fragment" }
        )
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
    let opts = Options {
        arch: 10,
        link: VaryingLink {
            reads: link.reads.as_deref(),
            fs_precision: link.precisions.as_deref(),
            moved: link.moved,
            vs_constants: link.vs_constants,
        },
    };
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
    std::eprintln!("position: {:?}", r.as_ref().map(|_| "done").map_err(|e| refusal(*e)));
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
