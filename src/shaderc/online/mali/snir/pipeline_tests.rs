// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The pipeline (pipeline/) against Mesa's own NIR.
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

use super::from_ir_tests::{declaring_call, normalise};
use super::io_link::{VaryingLink, VARYING_SLOT_VAR0};
use super::link_varyings::{self, Place, Placement};
use super::pipeline::{self, Options, Variant};
use super::{parse, CfId, CfKind, CfList, PassError, Stage};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::{codegen, ir, store};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// What one stage gives.
#[derive(Debug, PartialEq)]
enum Verdict {
    Equal,
    Refused(String),
    Differ(String),
}

pub(super) fn refusal(e: PassError) -> String {
    match e {
        PassError::Refused { pass, shape } => format!("{pass}: {shape}"),
        PassError::Mali(m) => format!("{m:?}"),
    }
}

/// The link facts of a pair: the precisions of the fragment shader's
/// inputs and of the vertex shader's outputs (at the temporary places)
/// and each varying's two places. `nir_opt_varyings` takes the other
/// stage's shader itself.
pub(super) struct Link {
    fs_precision: Vec<(u8, u8)>,
    vs_precision: Vec<(u8, u8, u8)>,
    places: Vec<Place>,
}

/// Each varying's name and its two places ([`link_places`]).
type Named = Vec<(String, Place)>;

/// The program's varyings from its sources, as the link places them
/// ([`Placement::of`] of the front end's modules, [`Placement::places`]):
/// (the varying's name, its two places), in the pairs' order; and the
/// loops of each stage's module ([`loops_of`]). `Err`: the refusal of the
/// link's model.
pub(super) fn link_places(vs: &str, fs: &str) -> Result<(Named, Loops, Loops), String> {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let front = |stage, src: &str| {
            codegen::lower_source_nir(stage, src.as_bytes(), &[], s)
                .map_err(|_| "the reference: a stage the front end does not compile".to_string())
        };
        let v = front(SHC_STAGE_VERTEX, vs)?;
        let f = front(SHC_STAGE_FRAGMENT, fs)?;
        let p = Placement::of(&v.module, &f.module, s).map_err(refusal)?;
        let places = p.places(&v.module, s).map_err(refusal)?;
        let named = p
            .matches()
            .iter()
            .zip(places)
            .map(|(m, pl)| (v.module.outputs[usize::from(m.output)].name.to_string(), *pl))
            .collect();
        Ok((named, loops_of(&v.module), loops_of(&f.module)))
    })
    .expect("the scratch arena is free")
}

/// The loops of a stage as our front end lowered it: each `ir::Node::Loop`
/// of the module's body in preorder, as (its depth in loops, its
/// `do_while`). Preorder is the order glsl_to_nir visits GLSL's `ir_loop`s
/// (glsl_to_nir.cpp:788-797) and so the order of the `loop`s in Mesa's
/// print, functions inlined in both (docs/notes/mali-shader-nir.md,
/// section 4.7).
type Loops = Vec<(u32, bool)>;

fn loops_of(m: &ir::Module<'_>) -> Loops {
    fn walk(m: &ir::Module<'_>, r: ir::Range, depth: u32, out: &mut Loops) {
        for n in m.nodes_of(r) {
            match *n {
                ir::Node::Loop { body, do_while } => {
                    out.push((depth, do_while));
                    walk(m, body, depth + 1, out);
                }
                ir::Node::If { then_, else_, .. } => {
                    walk(m, then_, depth, out);
                    walk(m, else_, depth, out);
                }
                ir::Node::Instr(_) | ir::Node::Break | ir::Node::Continue | ir::Node::Return => {}
            }
        }
    }
    let mut out = Loops::new();
    walk(m, m.body, 0, &mut out);
    out
}

/// The loops of one stage's source ([`loops_of`]), for a tool that has
/// the source but not the pair's link. `None`: the front end refuses it.
fn front_loops(stage: u32, src: &str) -> Option<Loops> {
    let _k = store::test_keep();
    store::with_scratch(|s| codegen::lower_source_nir(stage, src.as_bytes(), &[], s).ok().map(|l| loops_of(&l.module)))
        .expect("the scratch arena is free")
}

/// The front end's `do_while` (`loops`, [`loops_of`]) set on the loops of
/// a shader read from Mesa's print. Mesa's print does not show the flag
/// (nir_print.c `print_loop`), so the reader leaves every loop's false;
/// the front end knows it from the source (`Stmt::DoWhile`). The loops
/// are matched one to one in preorder, and only when both lists have the
/// same depths in the same order. Otherwise, when the front end has a
/// do/while loop the flag would be a guess, and the shader is refused by
/// name; without one there is no flag to set.
pub(super) fn mark_do_while(sh: &mut super::Shader, loops: &[(u32, bool)]) -> Result<(), String> {
    fn walk(sh: &super::Shader, l: CfList, depth: u32, out: &mut Vec<(u32, CfId)>) {
        let mut c = l.first;
        while !c.is_none() {
            match sh.cf(c).kind {
                CfKind::Block(_) => {}
                CfKind::If { then_list, else_list, .. } => {
                    walk(sh, then_list, depth, out);
                    walk(sh, else_list, depth, out);
                }
                CfKind::Loop { body, cont, .. } => {
                    out.push((depth, c));
                    walk(sh, body, depth + 1, out);
                    walk(sh, cont, depth + 1, out);
                }
            }
            c = sh.cf(c).next;
        }
    }
    let mut read = Vec::new();
    walk(sh, sh.imp.body, 0, &mut read);
    let same = read.len() == loops.len() && read.iter().zip(loops).all(|(r, l)| r.0 == l.0);
    if !same {
        if loops.iter().any(|l| l.1) {
            return Err(
                "the reference: a do/while loop, and the print's loops are not the front end's (the print has no do_while)"
                    .to_string(),
            );
        }
        return Ok(());
    }
    for (&(_, c), &(_, do_while)) in read.iter().zip(loops) {
        if let Some((_, dw, _)) = sh.loop_flags_mut(c) {
            *dw = do_while;
        }
    }
    Ok(())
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
/// `VARYING_SLOT_*` value (`<n>` then the components' letters, none for a
/// mat4).
fn decl_location(line: &str) -> Option<i32> {
    let rest = line.split(" (VARYING_SLOT_VAR").nth(1)?;
    let n = rest[..rest.find(|c: char| !c.is_ascii_digit())?].parse::<i32>().ok()?;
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
            /* print_var_decl (nir_print.c:1014-1026): the components of
             * the type without its array, lettered from `a` past 4, none
             * for 16 */
            let element = glsl.split('[').next().unwrap_or(&glsl);
            let comps = if let Some(n) = element.strip_prefix("mat") {
                n.parse::<usize>().map_or(16, |n| n * n)
            } else {
                match element.strip_prefix(['i', 'u', 'b']).unwrap_or(element).strip_prefix("vec") {
                    Some(n) => n.parse::<usize>().unwrap_or(4),
                    None => 1,
                }
            };
            let n = p.temp - link_varyings::VARYING_SLOT_VAR0;
            let letters = match comps {
                16 => String::new(),
                5.. => format!(".{}", &"abcdefghijklmnop"[..comps]),
                _ => format!(".{}", &"xyzw"[..comps]),
            };
            decls.push_str(&format!(" (VARYING_SLOT_VAR{n}{letters}, 0, 0)"));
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
        /* `<n>[.<letters>]`: `xyzw`, or from `a` for a type of more than
         * 4 components, none for 16 (nir_print.c:1014-1026) */
        let Some(end) = loc.find(|c: char| !c.is_ascii_digit()) else { continue };
        let Ok(n) = loc[..end].parse::<u8>() else { continue };
        let letters = loc[end..].strip_prefix('.').map_or("", |r| r.split([',', ')']).next().unwrap_or(""));
        let first = letters.bytes().next().unwrap_or(b'x');
        let frac =
            if letters.len() > 4 { first - b'a' } else { b"xyzw".iter().position(|c| *c == first).unwrap_or(0) as u8 };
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
/// pipeline's refusal, or (inside) the test reader's; `fs_ssa` is the
/// fragment shader's `ssa` print (empty: none). `trace` sees every pass
/// that changed the vertex shader.
fn run_vertex(
    ssa: &'static str,
    fs_ssa: &'static str,
    loops: [&[(u32, bool)]; 2],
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
    if let Err(r) = mark_do_while(&mut sh, loops[0]) {
        return Ok(Err(r));
    }
    let mut fbuf = std::vec![0u8; 16 << 20];
    let farena = Arena::new(&mut fbuf);
    /* a fragment print the reader does not read is a fragment shader not
     * known */
    let mut fsh = (!fs_ssa.is_empty()).then(|| read_back(&farena, Stage::Fragment, fs_ssa).ok()).flatten();
    if let Some(f) = fsh.as_mut() {
        if let Err(r) = mark_do_while(f, loops[1]) {
            return Ok(Err(r));
        }
    }
    pipeline::vertex(&mut sh, fsh.as_mut(), variant, opts, trace)?;
    Ok(Ok(normalise(&parse::printed(&mut sh))))
}

/// One pair's vertex verdicts (position, varying) from its texts, on
/// `arch`.
fn vertex_verdicts(
    ssa: &'static str,
    fs_ssa: &'static str,
    loops: [&[(u32, bool)]; 2],
    position: &str,
    varying: &str,
    link: &Link,
    arch: u32,
) -> [Verdict; 2] {
    let opts = Options { arch, ..vertex_options(link) };
    let one = |variant, want: &str| {
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_vertex(ssa, fs_ssa, loops, variant, &opts, None)
        }));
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
    let no_idvs = Verdict::Refused(std::format!("bi_should_idvs: {}", pipeline::NO_IDVS));
    let pos = match one(Variant::Position, position) {
        /* no IDVS (gl_PointSize below arch 9): Mesa's one program is the
         * first, printed where the position one is */
        v if v == no_idvs => one(Variant::None, position),
        v => v,
    };
    let var = match (one(Variant::Varying, varying), varying.is_empty()) {
        /* Mesa made no varying program, and neither do we */
        (v, true) if v == no_idvs => Verdict::Equal,
        (_, true) => Verdict::Differ("Mesa made no varying program (no IDVS), ours does".to_string()),
        (v, false) => v,
    };
    [pos, var]
}

pub(super) fn leak(s: String) -> &'static str {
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

/// The vertex print `vs_ssa` with a `decl_var` line for each input it
/// reads but does not declare, at the location the pair's `.bind` file
/// (`bind`, its `NAME LOC` lines) gives it. Two attributes bound to one
/// location are two variables there in Mesa's shader, but the print
/// declares one variable for each location and component
/// (nir_print.c:3140-3150), the later one of the list; the line is the
/// one `print_var_decl` writes for the other (nir_print.c:957-1050: its
/// precision, type, name, then the location with the components of its
/// type, `xyzw` up to four, `abcdefghijklmnop` past them, :444-447),
/// placed before the declarations of later locations and before the one
/// at its own, so the list keeps the print's order of locations. An input
/// the file does not name is left undeclared, and [`pair_link`] refuses
/// it.
pub(super) fn declare_bound(vs_ssa: String, bind: &str) -> String {
    let at = |name: &str| {
        bind.lines()
            .map(|l| l.split('#').next().unwrap_or("").split_whitespace().collect::<Vec<_>>())
            .find(|w| w.len() == 2 && w[0] == name)
            .and_then(|w| w[1].parse::<u32>().ok())
    };
    let generic = |l: &str| {
        let r = &l[l.find("(VERT_ATTRIB_GENERIC")? + "(VERT_ATTRIB_GENERIC".len()..];
        r[..r.find(|c: char| !c.is_ascii_digit())?].parse::<u32>().ok()
    };
    let mut lines: Vec<String> = vs_ssa.lines().map(String::from).collect();
    for (name, prec, glsl) in undeclared(&vs_ssa, "shader_in") {
        let Some(loc) = at(&name) else { continue };
        let comps = match glsl.as_str() {
            "float" => 1,
            "vec2" => 2,
            "vec3" => 3,
            "vec4" => 4,
            "mat2" => 4,
            "mat3" => 9,
            "mat4" => 16,
            _ => continue,
        };
        let swz = if comps >= 16 {
            String::new()
        } else if comps > 4 {
            format!(".{}", &"abcdefghijklmnop"[..comps])
        } else {
            format!(".{}", &"xyzw"[..comps])
        };
        let prec = if prec.is_empty() { String::new() } else { format!("{prec} ") };
        let line = format!(
            "decl_var shader_in INTERP_MODE_NONE none {prec}{glsl} {name} (VERT_ATTRIB_GENERIC{loc}{swz}, 0, 0)"
        );
        let inputs: Vec<usize> = (0..lines.len()).filter(|&i| decl_mode_is(&lines[i], "shader_in")).collect();
        let Some(&last) = inputs.last() else { continue };
        let pos = inputs.iter().copied().find(|&i| generic(&lines[i]).is_some_and(|g| g >= loc)).unwrap_or(last + 1);
        lines.insert(pos, line);
    }
    let mut out = lines.join("\n");
    if vs_ssa.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// [`declare_bound`] with `tools/mali/testdata/<name>.bind`, when the pair
/// has one.
pub(super) fn declare_bound_of(name: &str, vs_ssa: String) -> String {
    match std::fs::read_to_string(format!("{}/tools/mali/testdata/{name}.bind", repo_root!())) {
        Ok(bind) => declare_bound(vs_ssa, &bind),
        Err(_) => vs_ssa,
    }
}

/// A pair's prints at the `ssa` point, with its varyings at their
/// temporary places, and its link facts.
pub(super) struct PairLink {
    pub(super) vs_ssa: String,
    pub(super) fs_ssa: String,
    pub(super) link: Link,
    pub(super) vs_loops: Loops,
    pub(super) fs_loops: Loops,
}

/// The one place the tests take the varying link from: every test,
/// vertex or fragment, gets its prints and link facts here.
///
/// The link of a pair from its sources and Mesa's `ssa` prints: the
/// varyings' places as the link makes them ([`link_places`]), the prints
/// with the varyings at their temporary places ([`at_temporary_places`])
/// and the precisions each stage's print declares. `Err`: the refusal of
/// both stages.
pub(super) fn pair_link(vs: &str, fs: &str, vs_ssa: String, fs_ssa: &str) -> Result<PairLink, String> {
    /* An attribute the print reads but does not declare: the link has
     * placed it before the print (gl_assign_attribute_or_color_locations,
     * gl_nir_linker.c:4108, before gl_nir_link_varyings' gl_nir_opts,
     * gl_nir_link_varyings.c:4175), but at the location of another one
     * (aliased glBindAttribLocation calls, the `.bind` files), and the
     * print declares one variable for each location and component
     * (nir_print.c:3140-3150), so the text cannot be read back as the
     * shader Mesa has. */
    if !undeclared(&vs_ssa, "shader_in").is_empty() {
        return Err("the reference: a vertex input the print does not declare (two aliased attributes, one \
                    declared; nir_print.c:3140-3150)"
            .to_string());
    }
    let (named, vs_loops, fs_loops) = link_places(vs, fs)?;
    let vs_ssa = at_temporary_places(&vs_ssa, "shader_out", &named)?;
    let fs_ssa = if fs_ssa.is_empty() { String::new() } else { at_temporary_places(fs_ssa, "shader_in", &named)? };
    let places: Vec<Place> = named.iter().map(|n| n.1).collect();
    let fs_precision = io_precisions(&fs_ssa, "shader_in").iter().map(|p| (p.0, p.2)).collect();
    let vs_precision = io_precisions(&vs_ssa, "shader_out");
    Ok(PairLink { vs_ssa, fs_ssa, link: Link { fs_precision, vs_precision, places }, vs_loops, fs_loops })
}

/// One pair's vertex verdicts from its sources and Mesa's texts: the
/// prints at the `ssa` point ([`pair_link`]) and the two prints at
/// selection.
fn pair_verdicts(vs: &str, fs: &str, vs_ssa: String, fs_ssa: &str, position: &str, varying: &str) -> [Verdict; 2] {
    pair_verdicts_at(10, vs, fs, vs_ssa, fs_ssa, position, varying)
}

/// [`pair_verdicts`] on `arch`.
fn pair_verdicts_at(
    arch: u32,
    vs: &str,
    fs: &str,
    vs_ssa: String,
    fs_ssa: &str,
    position: &str,
    varying: &str,
) -> [Verdict; 2] {
    match pair_link(vs, fs, vs_ssa, fs_ssa) {
        Ok(PairLink { vs_ssa, fs_ssa, link, vs_loops, fs_loops }) => {
            vertex_verdicts(leak(vs_ssa), leak(fs_ssa), [&vs_loops, &fs_loops], position, varying, &link, arch)
        }
        Err(r) => [Verdict::Refused(r.clone()), Verdict::Refused(r)],
    }
}

/// The options of both stages' pipelines from a pair's link facts.
pub(super) fn vertex_options<'o>(link: &'o Link) -> Options<'o> {
    Options { arch: 10, link: varying_link(link) }
}

pub(super) fn varying_link(link: &Link) -> VaryingLink<'_> {
    VaryingLink {
        fs_precision: Some(&link.fs_precision),
        vs_precision: Some(&link.vs_precision),
        places: Some(&link.places),
    }
}

/// The fragment pipeline's NIR of a pair (its link from [`pair_link`]),
/// printed and normalised, with the `outputs_written` it gives, or the
/// refusal. Each stage's link up to `nir_opt_varyings` is run alone first,
/// so that a refusal there names its stage; then the pipeline runs on
/// both.
fn run_fragment(p: &PairLink, trace: pipeline::Trace) -> Result<(String, u64), String> {
    run_fragment_at(p, trace, 10)
}

/// [`run_fragment`] on `arch`.
fn run_fragment_at(p: &PairLink, trace: pipeline::Trace, arch: u32) -> Result<(String, u64), String> {
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut vbuf = std::vec![0u8; 16 << 20];
    let varena = Arena::new(&mut vbuf);
    let fs_text = leak(p.fs_ssa.clone());
    let vs_text = leak(p.vs_ssa.clone());
    let link = varying_link(&p.link);
    {
        let mut fsh = read_back(&arena, Stage::Fragment, fs_text)?;
        mark_do_while(&mut fsh, &p.fs_loops)?;
        if let Err(e) = pipeline::fragment_at_link(&mut fsh, &link) {
            return Err(format!("the fragment shader at the link: {}", refusal(e)));
        }
        let mut vsh = read_back(&varena, Stage::Vertex, vs_text)?;
        mark_do_while(&mut vsh, &p.vs_loops)?;
        if let Err(e) = pipeline::vertex_at_link(&mut vsh, &link) {
            return Err(format!("the vertex shader: {}", refusal(e)));
        }
    }
    let opts = pipeline::FragmentOptions { arch, link, nr_cbufs_for_fragcolor: 1 };
    let mut fsh = read_back(&arena, Stage::Fragment, fs_text)?;
    mark_do_while(&mut fsh, &p.fs_loops)?;
    let mut vsh = read_back(&varena, Stage::Vertex, vs_text)?;
    mark_do_while(&mut vsh, &p.vs_loops)?;
    let info = pipeline::fragment(&mut fsh, Some(&mut vsh), &opts, trace).map_err(refusal)?;
    Ok((normalise(&parse::printed(&mut fsh)), info.outputs_written))
}

/// A print read by the test reader ([`parse::try_shader`]), or its
/// refusal naming the stage and the form it does not read.
pub(super) fn read_back<'r, 'a>(
    arena: &'r Arena<'a>,
    stage: Stage,
    text: &'static str,
) -> Result<super::Shader<'r, 'a>, String> {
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
    fragment_verdict_at(10, vs, fs, vs_ssa, fs_ssa, want, raw)
}

/// [`fragment_verdict`] on `arch`.
fn fragment_verdict_at(
    arch: u32,
    vs: &str,
    fs: &str,
    vs_ssa: String,
    fs_ssa: &str,
    want: &str,
    raw: Option<&str>,
) -> Verdict {
    let p = match pair_link(vs, fs, vs_ssa, fs_ssa) {
        Ok(p) => p,
        Err(r) => return Verdict::Refused(r),
    };
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_fragment_at(&p, None, arch)));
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
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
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
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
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
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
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
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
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
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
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
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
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
    let src = concat!(repo_root!(), "/tools/mali/testdata");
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
    let src = concat!(repo_root!(), "/tools/mali/testdata");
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
    let PairLink { vs_ssa: ssa, fs_ssa, link, vs_loops, fs_loops } = p;
    let opts = vertex_options(&link);
    let (ssa, fs_ssa) = (leak(ssa), leak(fs_ssa));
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
    let r = run_vertex(ssa, fs_ssa, [&vs_loops, &fs_loops], Variant::Position, &opts, Some(&mut trace));
    std::eprintln!("position: {:?}", r.as_ref().map(|r| r.as_ref().map(|_| "done")).map_err(|e| refusal(*e)));
}

/// The committed references' fragment shaders
/// (`tools/mali/testdata/<pair>.fs.nir`: Mesa's print at selection,
/// normalised as `tools/mali/nir_refs.sh` does, beside the `ssa` prints
/// the vertex test reads): each is equal to Mesa's or refused; the counts
/// are printed.
#[test]
fn the_fragment_pipeline_on_the_committed_references() {
    let dir = concat!(repo_root!(), "/tools/mali/testdata");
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

/// The directory of the arch-7 texts: `tools/mali/testdata/v7`, or
/// `SNIR_V7_TEXTS` (a directory `nir_refs.sh --gpu g31 --sha-dir` wrote,
/// for a sweep over more pairs than are committed; a tool for the porting
/// work, the committed run reads the tree's).
pub(super) fn arch7_dir() -> String {
    std::env::var("SNIR_V7_TEXTS").unwrap_or(concat!(repo_root!(), "/tools/mali/testdata/v7").to_string())
}

/// The names of the arch-7 references with the file `<name><ext>`.
pub(super) fn arch7_names(ext: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(arch7_dir())
        .expect("the arch-7 reference directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(ext).map(String::from))
        .filter(|n| !n.contains('.'))
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no arch-7 reference");
    names
}

/// A file of an arch-7 reference: the sources from `tools/mali/testdata`,
/// Mesa's texts from [`arch7_dir`], the vertex `ssa` print with the
/// aliased attributes of the pair's `.bind` file ([`declare_bound_of`]).
pub(super) fn arch7_read(name: &str, ext: &str) -> String {
    let path = match ext {
        "vert" | "frag" => format!("{}/tools/mali/testdata/{name}.{ext}", repo_root!()),
        _ => format!("{}/{name}.{ext}", arch7_dir()),
    };
    let text = std::fs::read_to_string(path).expect("the reference's file");
    /* aliased attributes: the .bind file declares what the print does not */
    if ext == "vs.ssa.nir" {
        declare_bound_of(name, text)
    } else {
        text
    }
}

/// The arch-7 references (`tools/mali/testdata/v7/<pair>.{vs.ssa,fs.ssa,
/// vs.position,vs.varying}.nir`, drawn by `tools/mali/nir_refs.sh --gpu
/// g31`): Mesa's prints on the Mali-G31 (Bifrost), each pair's sources the
/// arch-10 reference's in `tools/mali/testdata`. Each vertex variant of
/// the pipeline on arch 7 is equal to Mesa's or refused; the counts are
/// printed.
#[test]
fn the_pipeline_on_the_arch_7_references() {
    let mut results = Vec::new();
    for n in &arch7_names(".vs.ssa.nir") {
        let read = |ext: &str| arch7_read(n, ext);
        let v = pair_verdicts_at(
            7,
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("vs.position.nir"),
            /* none: Mesa made no varying program (no IDVS) */
            &std::fs::read_to_string(format!("{}/{n}.vs.varying.nir", arch7_dir())).unwrap_or_default(),
        );
        std::eprintln!("{n}: {:?} {:?}", v[0], v[1]);
        results.push((n.clone(), v));
    }
    report(&results);
}

/// The arch-7 reference whose fragment shader reads a highp and a mediump
/// varying of one slot: we load both at 32 bits, Mesa 26.2.1 at 16
/// (nir/io_link.rs `unlower_io_to_vars`, issue #36833). Our words are held
/// by `highp_slot_ours` (product_bifrost_tests.rs).
pub(super) const MIXED_SLOT: &str = "fsload_hp_var2";

/// The fragment shaders of the arch-7 references (as
/// [`the_pipeline_on_the_arch_7_references`], `<pair>.fs.nir`); the one of
/// [`MIXED_SLOT`] is not Mesa's.
#[test]
fn the_fragment_pipeline_on_the_arch_7_references() {
    let mut results = Vec::new();
    for n in &arch7_names(".fs.nir") {
        let read = |ext: &str| arch7_read(n, ext);
        let v = fragment_verdict_at(
            7,
            &read("vert"),
            &read("frag"),
            read("vs.ssa.nir"),
            &read("fs.ssa.nir"),
            &read("fs.nir"),
            None,
        );
        std::eprintln!("{n}: {v:?}");
        if n == MIXED_SLOT {
            assert!(matches!(v, Verdict::Differ(_)), "{n}: {v:?}");
            continue;
        }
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
    let src = concat!(repo_root!(), "/tools/mali/testdata");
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
    let src = concat!(repo_root!(), "/tools/mali/testdata");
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

/// The passes of the link's first `gl_nir_opts` (gl_nir_linker.c:46-130).
const GL_NIR_OPTS: &[&str] = &[
    "nir_lower_vars_to_ssa",
    "nir_remove_dead_variables",
    "nir_opt_find_array_copies",
    "nir_opt_copy_prop_vars",
    "nir_opt_dead_write_vars",
    "nir_lower_alu",
    "nir_lower_pack",
    "nir_opt_copy_prop",
    "nir_opt_remove_phis",
    "nir_opt_dce",
    "nir_opt_loop",
    "nir_opt_if",
    "nir_opt_dead_cf",
    "nir_opt_cse",
    "nir_opt_peephole_select",
    "nir_opt_phi_precision",
    "nir_opt_algebraic",
    "nir_opt_constant_folding",
    "nir_opt_undef",
    "nir_opt_loop_unroll",
    "nir_lower_flrp",
    "nir_lower_var_copies",
];

/// The link's first `gl_nir_opts` ([`pipeline::link_opts`]) on the `ssa`
/// print of each stream named in `SNIR_LINK_PAIRS` (pair and stage `fs` or
/// `vs` per line, the streams `<pair>.<stage>.stdout` in
/// `SNIR_LINK_STREAMS`), followed print by print against Mesa's up to the
/// first pass outside that loop. A tool for the loop passes (step S7x):
/// it prints one `LINK` line per stream and fails on a difference.
#[test]
fn the_link_loop_follows_the_streams() {
    let (Ok(list), Ok(dir)) = (std::env::var("SNIR_LINK_PAIRS"), std::env::var("SNIR_LINK_STREAMS")) else {
        return;
    };
    let list = std::fs::read_to_string(list).expect("the pair list");
    let mut counts = [0u32; 4];
    let mut differ = Vec::new();
    for line in list.lines() {
        let mut it = line.split_whitespace();
        let (Some(pair), Some(kind)) = (it.next(), it.next()) else { continue };
        let Ok(text) = std::fs::read_to_string(format!("{dir}/{pair}.{kind}.stdout")) else { continue };
        let stage = if kind == "vs" { Stage::Vertex } else { Stage::Fragment };
        /* the loops' do_while, from the pair's source ([`mark_do_while`]) */
        let (shc, ext) = if kind == "vs" { (SHC_STAGE_VERTEX, "vert") } else { (SHC_STAGE_FRAGMENT, "frag") };
        let src = std::fs::read_to_string(format!("{}/tools/mali/testdata/{pair}.{ext}", repo_root!()));
        let loops = src.ok().and_then(|src| front_loops(shc, &src));
        let dumps = stream_dumps(&text);
        let Some(first) = dumps.iter().position(|d| d.0 == "nir_opt_find_array_copies") else { continue };
        let Some(ssa) = dumps[..first].iter().rev().find(|d| !d.1.is_empty()).map(|d| d.1.clone()) else { continue };
        let end = dumps[first..].iter().position(|d| !d.1.is_empty() && !GL_NIR_OPTS.contains(&d.0.as_str()));
        let mesa: Vec<(String, String)> = dumps[first..first + end.unwrap_or(dumps.len() - first)]
            .iter()
            .filter(|d| !d.1.is_empty())
            .cloned()
            .collect();
        let verdict = std::panic::catch_unwind(|| {
            let mut buf = std::vec![0u8; 16 << 20];
            let arena = Arena::new(&mut buf);
            let mut sh = match read_back(&arena, stage, leak(ssa.clone())) {
                Ok(sh) => sh,
                Err(e) => return (1, e),
            };
            let Some(loops) = loops.as_ref() else {
                return (1, "the test: no source the front end compiles, for the loops' do_while".to_string());
            };
            if let Err(e) = mark_do_while(&mut sh, loops) {
                return (1, e);
            }
            let mut at = 0usize;
            let mut bad: Option<String> = None;
            let mut trace = |names: &[&'static str], sh: &mut super::Shader| {
                if bad.is_some() {
                    return;
                }
                let ours = normalise(&parse::printed(sh));
                let last = *names.last().unwrap();
                while at < mesa.len() && names[..names.len() - 1].contains(&mesa[at].0.as_str()) {
                    at += 1;
                }
                match mesa.get(at) {
                    None => bad = Some(format!("ours {last} after Mesa's last print")),
                    Some((name, dump)) => {
                        let theirs = normalise(&parse::impl_of(dump));
                        if name != last || ours != theirs {
                            bad = Some(format!("print {at} (Mesa {name}, ours {last})"));
                            if std::env::var("SNIR_LINK_VERBOSE").is_ok() {
                                for (k, (o, t)) in ours.lines().zip(theirs.lines()).enumerate() {
                                    let mark = if o == t { " " } else { "*" };
                                    std::eprintln!("{mark}{k:3} ours  {o}\n{mark}{k:3} mesa  {t}");
                                }
                            }
                        }
                    }
                }
                at += 1;
            };
            let r = pipeline::link_opts(&mut sh, Some(&mut trace));
            if let Some(b) = bad {
                return (2, b);
            }
            match r {
                Err(e) => (1, refusal(e)),
                Ok(()) if at != mesa.len() => (2, format!("{at} prints of Mesa's {}", mesa.len())),
                Ok(()) => (0, String::new()),
            }
        })
        .unwrap_or((3, String::from("a panic (the printer or a pass)")));
        counts[verdict.0] += 1;
        std::eprintln!("LINK {pair} {kind} {} {}", ["EQUAL", "REFUSED", "DIFFER", "PANIC"][verdict.0], verdict.1);
        if verdict.0 == 2 {
            differ.push(format!("{pair} {kind}"));
        }
    }
    std::eprintln!(
        "link loop: {} equal, {} differ, {} refused, {} panicked",
        counts[0],
        counts[2],
        counts[1],
        counts[3]
    );
    assert!(differ.is_empty(), "differ: {differ:?}");
}

/// A do/while loop whose body starts with a `break` under an `if`, as a
/// `for` loop's head test looks (intloop_contloops' last loop, cut to
/// itself). Mesa's print gives no sign of the do/while form.
const DO_WHILE_FRAG: &str = "precision mediump float;
varying vec4 v_color;
void main()
{
	float r = 0.0;
	int n = int(v_color.w * 4.0 + 3.5);
	int m = 0;
	do {
		if (m == 4)
			break;
		r += 0.0625;
	} while (++m < n);
	gl_FragColor = vec4(r);
}
";

/// [`DO_WHILE_FRAG`] in Mesa 26.2.1 right before the link's first
/// `nir_opt_loop` (the print after `nir_opt_dce`, `NIR_DEBUG=print_fs`,
/// drm_shim_ref.sh run with intloop_contloops.vert). Mesa prints nothing
/// after that `nir_opt_loop`: it made no progress, because the loop is a
/// do/while (nir_opt_loop.c:366-368).
const DO_WHILE_BEFORE_OPT_LOOP: &str = r"decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_color (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    16     %1 = load_const (0x4400 = 4.000000)
    16     %2 = load_const (0x4300 = 3.500000)
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000004)
    16     %5 = load_const (0x2c00 = 0.062500)
    32     %6 = load_const (0x00000001)
    16     %7 = f2fmp %0 (0.000000)
    32     %8 = deref_var &v_color (shader_in mediump vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    16x4  %10 = f2fmp %9
    16    %11 = fmul %10.w, %1 (4.000000)
    16    %12 = fadd %11, %2 (3.500000)
    32    %13 = f2f32 %12
    32    %14 = f2i32 %13
                // succs: b1
    loop {
        block b1:   // preds: b0 b7
        16    %15 = phi b0: %7, b7: %18
        32    %16 = phi b0: %3 (0x0), b7: %19
        1     %17 = ieq %16, %4 (0x4)
                    // succs: b2 b3
        if %17 {
            block b2:// preds: b1
            break
            // succs: b8
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        16    %18 = fadd %15, %5 (0.062500)
        32    %19 = iadd %16, %6 (0x1)
        1     %20 = ilt %19, %14
        1     %21 = inot %20
                    // succs: b5 b6
        if %21 {
            block b5:// preds: b4
            break
            // succs: b8
        } else {
            block b6:  // preds: b4, succs: b7
        }
        block b7:  // preds: b6, succs: b1
    }
    block b8:   // preds: b2 b5
    16    %22 = phi b2: %15, b5: %18
    32    %23 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %24 = f2f32 %22.xxxx
                @store_deref (%23, %24) (wrmask=xyzw, access=none)
                // succs: b9
    block b9:
}
";

/// The front end marks a `do`/`while` loop and no other: a `for`, a
/// `while` and a `do`/`while` inside the `for`, in preorder with their
/// depths ([`loops_of`]).
#[test]
fn the_front_end_marks_do_while_loops() {
    let src = "precision mediump float;
varying vec4 v_color;
void main()
{
	vec4 r = v_color;
	int n = int(v_color.w * 4.0);
	for (int i = 0; i < 8; i++) {
		if (i >= n)
			break;
		int j = 0;
		do {
			r = r.yzwx;
		} while (++j < n);
	}
	int k = 0;
	while (k < n) {
		k++;
		r.x += 0.125;
	}
	gl_FragColor = r;
}
";
    assert_eq!(front_loops(SHC_STAGE_FRAGMENT, src), Some(std::vec![(0, false), (1, true), (0, false)]));
    assert_eq!(front_loops(SHC_STAGE_FRAGMENT, DO_WHILE_FRAG), Some(std::vec![(0, true)]));
}

/// Mesa's `nir_opt_loop` leaves a do/while loop's initial break where it
/// is (nir_opt_loop.c:366-368) and ours does too once the front end's
/// flag is on the loop read from Mesa's print; without the flag ours
/// peels it, which is what intloop_contloops differed by.
#[test]
fn a_do_while_loop_keeps_its_initial_break() {
    let loops = front_loops(SHC_STAGE_FRAGMENT, DO_WHILE_FRAG).expect("the front end takes it");
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Fragment, DO_WHILE_BEFORE_OPT_LOOP);
    mark_do_while(&mut sh, &loops).expect("the loops match");
    assert_eq!(super::opt_loop::opt_loop(&mut sh), Ok(false), "Mesa's nir_opt_loop makes no progress");
    assert_eq!(parse::printed(&mut sh), parse::impl_of(DO_WHILE_BEFORE_OPT_LOOP));

    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut unmarked = parse::shader(&arena, Stage::Fragment, DO_WHILE_BEFORE_OPT_LOOP);
    assert_eq!(super::opt_loop::opt_loop(&mut unmarked), Ok(true), "without the flag the break is peeled");
}

/// Loops that do not match the print's one to one: refused when the front
/// end has a do/while loop among them, else left as read.
#[test]
fn the_flag_is_not_guessed() {
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Fragment, DO_WHILE_BEFORE_OPT_LOOP);
    assert!(mark_do_while(&mut sh, &[(0, true), (0, false)]).is_err());
    assert!(mark_do_while(&mut sh, &[(0, false), (1, false)]).is_ok());
    assert!(mark_do_while(&mut sh, &[(1, true)]).is_err());
    assert!(mark_do_while(&mut sh, &[]).is_ok());
}

// ---- the translation over all pairs (docs/notes/mali-shader-nir.md 7.2) ----

/// One stage of a pair through the translation, as the product would take
/// it: our front end's module (`codegen::lower_source_nir`), translated
/// ([`from_ir::shader_of`], with the pair's other stage for the varyings'
/// places),
/// then the first round of `gl_nir_opts` up to the `ssa` point
/// (gl_nir_linker.c:55-66: `nir_lower_vars_to_ssa`, then
/// `nir_remove_dead_variables` of the function and shader temporaries, as
/// [`pipeline`]'s `gl_nir_opts` runs them). `Err`: the front end's or the
/// translation's refusal, named.
pub(super) fn translated_at_ssa<'a>(
    arena: &'a Arena<'a>,
    stage: u32,
    src: &str,
    other: &str,
    fp16: &[String],
    binds: &[(String, u8)],
) -> Result<super::Shader<'a, 'a>, String> {
    let front = |stage, src: &str| {
        let l = codegen::lower_source_nir(stage, src.as_bytes(), &[], arena).ok()?;
        Some(if stage == SHC_STAGE_VERTEX { at_bindings(arena, l, binds) } else { Ok(l.module) })
    };
    let me = front(stage, src).ok_or_else(|| "the front end refuses the stage".to_string())??;
    let other_stage = if stage == SHC_STAGE_VERTEX { SHC_STAGE_FRAGMENT } else { SHC_STAGE_VERTEX };
    let p = front(other_stage, other).and_then(Result::ok);
    let fp16 = |n: &str| fp16.iter().any(|x| x == n);
    let mut sh = super::from_ir::shader_of(&me, p.as_ref(), &fp16, arena).map_err(refusal)?;
    super::lower_vars_to_ssa::lower_vars_to_ssa(&mut sh).map_err(refusal)?;
    super::remove_dead_variables::remove_dead_variables(&mut sh, super::mode::FUNCTION_TEMP | super::mode::SHADER_TEMP)
        .map_err(refusal)?;
    Ok(sh)
}

/// The glBindAttribLocation calls of a reference's draw: its `.bind` file
/// (`NAME LOC` lines, `#` comments; tools/mali/nir_refs.py `bindings`,
/// passed to gl_ref.py as `--attrib-bindings`), none without one. Without
/// calls gl_ref.py binds the locations the product gives the program
/// (declaration order, a matrix one location per column), which are the
/// front end's own.
fn bindings_of(name: &str) -> Vec<(String, u8)> {
    let path = format!("{}/tools/mali/testdata/{name}.bind", repo_root!());
    let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
    text.lines()
        .filter_map(|l| {
            let mut w = l.split('#').next().unwrap_or("").split_whitespace();
            let n = w.next()?;
            let loc = w.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("{path}: {l}"));
            Some((n.to_string(), loc))
        })
        .collect()
}

/// A vertex module at the attribute locations of the program's
/// glBindAttribLocation calls, as the product links it: the bindings alias
/// (every `.bind` file binds two names to one location), so
/// src/gl/program.rs `link_attrib_layout` has the back end compile the
/// shader again with the link's map (`mali::compile_vs_mapped_blocks`,
/// which moves the module with `powervr::abi::with_attrib_map`). The map is
/// the one `attrib_layout` builds when every declared attribute is bound,
/// as each `.bind` file binds them (tests/mali_deqp_nir/mali_deqp_misc3.rs `attrib_map`).
/// No bindings: the module as it is. `Err`: an attribute the bindings do
/// not name, which `attrib_layout` would place by its free-run rule, or one
/// no load reads, which it leaves without a location (ES 2.0 2.10.4: not
/// active); neither is modelled here.
fn at_bindings<'a>(
    arena: &'a Arena<'a>,
    l: crate::shaderc::online::lower::Lowered<'a>,
    binds: &[(String, u8)],
) -> Result<ir::Module<'a>, String> {
    use crate::shaderc::online::powervr::abi::{attribs_read, matrix_columns, with_attrib_map};
    use crate::shaderc::{ShcAttribBinding, ShcAttribMap, SHC_ATTRIB_NO_DECL};
    if binds.is_empty() {
        return Ok(l.module);
    }
    let attribs = l.reflection.attribs;
    let read = attribs_read(&l.module).map_err(|e| format!("the bindings: {e:?}"))?;
    let mut map = ShcAttribMap::ZERO;
    if attribs.len() > map.b.len() {
        return Err("the reference: more attributes than an attribute map holds".to_string());
    }
    for (d, r) in map.b.iter_mut().zip(attribs) {
        let Some(&(_, location)) = binds.iter().rfind(|b| b.0 == r.name) else {
            return Err(format!("the reference: a .bind file that does not bind attribute {}", r.name));
        };
        let columns = matrix_columns(r.gl_type).unwrap_or(1);
        if !(0..columns).any(|c| read & 1u32.checked_shl(u32::from(r.location) + u32::from(c)).unwrap_or(0) != 0) {
            return Err(format!("the reference: a bound attribute no load reads ({})", r.name));
        }
        let mut name = [0 as core::ffi::c_char; 32];
        for (c, b) in name.iter_mut().zip(r.name.bytes()) {
            *c = b as core::ffi::c_char;
        }
        *d = ShcAttribBinding { name, location, columns, gl_type: r.gl_type, active: 1, decl: SHC_ATTRIB_NO_DECL };
    }
    map.count = attribs.len() as u8;
    let module = arena.alloc_copy(core::slice::from_ref(&l.module)).map_err(|_| "out of scratch".to_string())?;
    with_attrib_map(arena, &module[0], attribs, &map).map(|(m, _)| *m).map_err(|e| format!("the bindings: {e:?}"))
}

/// The varying precisions a translated shader declares, as [`io_precisions`]
/// reads them from a print: the vertex shader's outputs (location, first
/// component, precision) and the fragment shader's inputs (location,
/// precision), at the temporary places.
pub(super) fn shader_precisions(sh: &super::Shader, m: u32) -> Vec<(u8, u8, u8)> {
    (0..sh.num_vars())
        .map(|v| sh.var(super::VarId(v)))
        .filter(|v| v.mode == m && v.location >= i32::from(VARYING_SLOT_VAR0))
        .map(|v| (v.location as u8, v.location_frac, v.precision))
        .collect()
}

/// How a print differs from Mesa's, for the histogram: the instruction of
/// the first line that differs on each side (the word after `= `, or the
/// line's first word), and the whole lines for the example.
fn first_difference(got: &str, want: &str) -> (String, String) {
    let at = got.lines().zip(want.lines()).position(|(g, w)| g != w);
    let at = at.unwrap_or(got.lines().count().min(want.lines().count()));
    let (g, w) = (got.lines().nth(at).unwrap_or("(end)"), want.lines().nth(at).unwrap_or("(end)"));
    let op = |l: &str| {
        let r = l.split_once("= ").map_or(l, |x| x.1);
        r.split_whitespace().next().unwrap_or("(empty)").to_string()
    };
    (format!("ours `{}`, Mesa `{}`", op(g), op(w)), format!("line {at}: ours `{g}`, Mesa `{w}`"))
}

/// How the translation's variables differ from those Mesa's `ssa` print
/// declares (the normalisation drops the `decl_var` lines, and the passes
/// read them). `Err`: how they differ. `Ok(true)`: the same, except that
/// Mesa still declares uniforms the translation does not make (a sampler,
/// a struct, a uniform not of a float type, from_ir/uniforms.rs; the link
/// removes those the shader does not read before it gives the uniforms
/// their places).
///
/// - The IO variables as `nir_print_shader` writes them
///   (link_varyings_tests.rs `io_decls`), against the print's own lines.
///   A varying the print reads but does not declare is at location -1
///   there (the print is older than the link's temporary places,
///   [`at_temporary_places`]); its line is not compared. A print that
///   still has glsl_to_nir's function of the global instructions
///   (`gl_mesa_tmp_<blake3>`, glsl_to_nir.cpp:218-226) is from inside
///   `gl_nir_inline_functions`, before `nir_remove_non_entrypoints`
///   (gl_nir_linker.c:157): no pass printed after it up to the `ssa`
///   point. Its impl is the `ssa` point's, but its IO variables are those
///   before the link removed the ones no instruction uses
///   (`remove_dead_varyings_pre_linking`, :4104, :1183-1191, no
///   `NIR_PASS`): the built-ins glsl declares for a shader with no
///   `#version` too: the ES 2 defaults leave `compat_shader` set
///   (glsl_parser_extras.cpp:96, :101-104; glsl_parser.yy:321-322, only
///   a `#version` directive resets it, glsl_parser_extras.cpp:509-513),
///   so builtin_variables.cpp declares the compatibility ones (:549,
///   :1176-1182, :1630-1640). Of such a print only the IO variables the
///   impl uses are compared.
/// - The uniforms the shader reads: their names and precisions in the
///   order of the shader's variable list, which the print keeps
///   (nir_print.c:3134-3153) and the link's uniform places follow.
fn declarations_differ(sh: &mut super::Shader, raw: &str) -> Result<bool, (String, String)> {
    let squash = |l: &str| l.split_whitespace().collect::<Vec<_>>().join(" ");
    let modes = ["shader_in", "shader_out"];
    let unplaced: Vec<String> = modes.iter().flat_map(|m| undeclared(raw, m)).map(|u| u.0).collect();
    let ours_io: Vec<String> = super::link_varyings_tests::io_decls(sh)
        .lines()
        .filter(|l| !unplaced.iter().any(|u| l.contains(&format!(" {u} ("))))
        .map(squash)
        .collect();
    let before_link = raw.lines().any(|l| l.starts_with("decl_function gl_mesa_tmp_"));
    let used = |l: &str| {
        let name = l[..l.rfind(" (").unwrap_or(l.len())].split_whitespace().last().unwrap_or("");
        raw.contains(&format!("= deref_var &{name} ("))
    };
    let mesa_io: Vec<String> = raw
        .lines()
        .filter(|l| modes.iter().any(|m| decl_mode_is(l, m)))
        .filter(|l| !before_link || used(l))
        .map(squash)
        .collect();
    if ours_io != mesa_io {
        let at = ours_io.iter().zip(&mesa_io).position(|(a, b)| a != b).unwrap_or(ours_io.len().min(mesa_io.len()));
        return Err((
            "an IO variable's declaration".to_string(),
            format!(
                "ours `{}`, Mesa `{}`",
                ours_io.get(at).map_or("(none)", |s| s),
                mesa_io.get(at).map_or("(none)", |s| s)
            ),
        ));
    }
    /* the uniforms each impl reads, by `deref_var &<name> (uniform` */
    let read = |text: &str| -> Vec<String> {
        text.lines()
            .filter_map(|l| {
                let r = &l[l.find("= deref_var &")? + "= deref_var &".len()..];
                let (name, ty) = r.split_once(' ')?;
                ty.starts_with("(uniform").then(|| name.to_string())
            })
            .collect()
    };
    let ours_text = parse::printed(sh);
    let (ours_read, mesa_read) = (read(&ours_text), read(&parse::impl_of(raw)));
    let prec = |p: u8| ["", "highp ", "mediump ", "lowp "][usize::from(p)];
    let ours_all: Vec<(String, String)> = (0..sh.num_vars())
        .map(|v| sh.var(super::VarId(v)))
        .filter(|v| v.mode == super::mode::UNIFORM)
        .map(|v| (v.name.to_string(), format!("{}{}", prec(v.precision), v.name)))
        .collect();
    let mesa_all: Vec<(String, String)> = raw
        .lines()
        .filter(|l| decl_mode_is(l, "uniform"))
        .filter_map(|l| {
            let head = &l[..l.rfind(" (")?];
            let words: Vec<&str> = head.split_whitespace().collect();
            let name = words.last()?.to_string();
            let p = words.iter().find(|w| matches!(**w, "highp" | "mediump" | "lowp"));
            let shown = p.map_or(name.clone(), |p| format!("{p} {name}"));
            Some((name, shown))
        })
        .collect();
    let used = |all: &[(String, String)], read: &[String]| -> Vec<String> {
        all.iter().filter(|u| read.contains(&u.0)).map(|u| u.1.clone()).collect()
    };
    let (ours, mesa) = (used(&ours_all, &ours_read), used(&mesa_all, &mesa_read));
    if ours != mesa {
        let key = if ours.len() == mesa.len() && ours.iter().all(|u| mesa.contains(u)) {
            "the order of the uniforms read"
        } else {
            "the uniforms read, or their precisions"
        };
        return Err((key.to_string(), format!("ours {ours:?}, Mesa {mesa:?}")));
    }
    Ok(mesa_all.iter().any(|m| !ours_all.iter().any(|o| o.0 == m.0)))
}

/// The classes of work that keep a stage out of step 1's class
/// (scope.rs), named by the note's milestones: every condition of
/// `scope::owns` the stage breaks, not only the first, grouped. The
/// conditions are `scope::owns`'s, read again here (test side) so that a
/// stage counts under each class it waits for.
const BLOCKER_CLASSES: [&str; 11] = [
    "M3 precision",
    "M4 control flow",
    "ES 3.00 integers",
    "indirect access",
    "a local of several slots",
    "S14 texture",
    "derivatives",
    "system values",
    "invariance",
    "function calls",
    "no precision tables",
];

pub(super) fn blocker_classes(m: &ir::Module<'_>, fp16: &[String]) -> String {
    use ir::{AluOp::*, IoSlot, Node, Op, Prec, ScalarType, ValueId, ValueKind};
    /* the classes the new path reads (from_ir/precision.rs) */
    let mesa = super::from_ir::mesa_classes(m);
    let m = mesa.as_ref().unwrap_or(m);
    let mut on = [false; BLOCKER_CLASSES.len()];
    let nodes = m.nodes_of(m.body);
    for (k, n) in nodes.iter().enumerate() {
        match n {
            Node::Instr(_) => {}
            Node::Return if k + 1 == nodes.len() => {}
            _ => on[1] = true,
        }
    }
    if !m.has_prec() {
        on[10] = true;
    }
    for (i, op) in m.instrs.iter().enumerate() {
        match *op {
            Op::LoadUniform { dword_off, .. } => {
                let at = |u: &&ir::UniformDecl<'_>| {
                    (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1)))
                        .contains(&u32::from(dword_off))
                };
                match m.uniforms.iter().find(at) {
                    Some(u) if ValueKind::of_block_gl_type(u.gl_type) == ValueKind::Float => {}
                    Some(u) if matches!(u.gl_type, 0x1404 | 0x8B53..=0x8B59) => {}
                    _ => on[2] = true,
                }
            }
            Op::LoadUniformIdx { .. }
            | Op::LoadLocal { index: Some(_), .. }
            | Op::StoreLocal { index: Some(_), .. } => on[3] = true,
            Op::LoadInput { slot, .. } => match slot {
                IoSlot::Attrib(_) | IoSlot::Varying(_)
                    if ValueKind::of_input(slot, m.inputs.iter().find(|d| d.slot() == slot)) != ValueKind::Float =>
                {
                    on[2] = true
                }
                IoSlot::Attrib(_) | IoSlot::Varying(_) => {}
                /* from_ir/sysvals.rs */
                IoSlot::FragCoord | IoSlot::FrontFacing | IoSlot::PointCoord if m.stage == SHC_STAGE_FRAGMENT => {}
                _ => on[7] = true,
            },
            Op::Tex { .. } | Op::TexSize { .. } if super::scope::look_up_shape(op).is_some() => on[5] = true,
            Op::Discard => on[1] = true,
            Op::Alu(a, _) => match a {
                Fadd | Fmul | Ffma | Fmin | Fmax | Fneg | Fabs | Fsign | Frcp | Frsq | Fsqrt | Fexp2 | Flog2 | Fsin
                | Fcos | Ffloor | Fceil | Ftrunc | Ffract | Fdot2 | Fdot3 | Fdot4 => {}
                Fddx | Fddy => on[6] = true,
                Flt | Fle | Feq | Fne | Iadd | Imul | Idiv | Ineg | Ilt | Ile | Ieq | Ine | B2f | B2i | F2i | I2f
                | F2b | I2b | Bnot | Bany | Ball | Bcsel | Iand | Ior | Ixor => {}
                _ => on[2] = true,
            },
            _ => {}
        }
        /* a store makes no value; an int or a bool has no 16-bit form,
         * but a bool made of floats has its tree's class (scope.rs) */
        let of_floats = matches!(op, Op::Alu(F2b | Flt | Fle | Feq | Fne, _));
        let value = !matches!(op, Op::StoreOutput { .. } | Op::StoreLocal { .. })
            && (of_floats || !super::from_ir::int_or_bool(m, ValueId(i as u32)));
        /* a mediump value is in the class (from_ir/precision.rs); one of
         * no known class is not */
        if value && m.has_prec() && matches!(m.prec_of(ValueId(i as u32)), Prec::Unknown | Prec::None) {
            on[0] = true;
        }
    }
    for (l, d) in m.locals.iter().enumerate() {
        if d.ty.scalar == ScalarType::U32 {
            on[2] = true;
        }
        if d.array_len > 1 {
            on[3] = true;
        }
        /* a mediump local is in the class, a mediump matrix local not */
        let lp = m.local_prec.get(l);
        if d.ty.scalar == ScalarType::F32
            && (!matches!(lp, Some(Prec::High | Prec::Medium))
                || (lp == Some(&Prec::Medium) && super::from_ir::is_matrix_local(m, l)))
        {
            on[0] = true;
        }
        let several = m
            .locals
            .iter()
            .enumerate()
            .any(|(k, e)| k != l && core::ptr::eq(e.name, d.name) && declaring_call(m, k) == declaring_call(m, l));
        if !d.name.is_empty()
            && several
            && !super::from_ir::is_matrix_local(m, l)
            && !super::from_ir::is_param_slot(m, l)
        {
            on[4] = true;
        }
    }
    /* a mediump or lowp IO variable, uniform, call or compare is in the
     * class; a uniform whose word and fp16 name disagree is not (scope.rs) */
    if m.uniforms.iter().enumerate().any(|(u, d)| {
        ValueKind::of_block_gl_type(d.gl_type) == ValueKind::Float
            && !d.name.contains('.')
            && matches!(m.uniform_word_of(u), Some(ir::GlslPrecision::Medium | ir::GlslPrecision::Low))
                != fp16.iter().any(|f| f == d.name)
    }) {
        on[0] = true;
    }
    if m.uses_discard {
        on[1] = true;
    }
    if m.inlined_calls && m.user_calls.is_empty() {
        on[9] = true;
    }
    /* the translation takes an invariant output but beside a call
     * (from_ir/invariant.rs) */
    if super::from_ir::has_invariant_output(m) && (m.inlined_calls || !m.user_calls.is_empty()) {
        on[8] = true;
    }
    BLOCKER_CLASSES.iter().zip(on).filter(|x| x.1).map(|x| *x.0).collect::<Vec<_>>().join(" + ")
}

/// The three checkpoints of one stage.
struct Checkpoints {
    /// The translation at the `ssa` point against Mesa's `ssa` print.
    ssa: Verdict,
    /// Then the pipeline and Mesa's print at selection (both IDVS
    /// variants of a vertex shader); `None`: not run (ssa not equal).
    nir: Option<Verdict>,
    /// Then the selection's words against the pair's expect.json; `None`:
    /// not run (NIR not equal).
    words: Option<Verdict>,
    /// A vertex shader linked with Mesa's fragment print: its fragment
    /// shader does not translate.
    mesa_partner: bool,
}

/// A pair's inputs for [`stage_checkpoints`].
struct PairInputs<'p> {
    vs: &'p str,
    fs: &'p str,
    json: &'p str,
    fp16: [Vec<String>; 2],
    places: Result<Vec<Place>, String>,
    /// The draw's glBindAttribLocation calls ([`bindings_of`]).
    binds: Vec<(String, u8)>,
    /// Mesa's `ssa` prints of both stages at the temporary places
    /// ([`pair_link`]), for a vertex shader whose fragment shader does not
    /// translate.
    mesa: Result<PairLink, String>,
}

/// The NIR at selection of a stage, from the translation of both stages
/// (`stage`'s at the `ssa` point must be Mesa's; the other one is the
/// pipeline's partner when it translates, else none, as a product
/// without it would have), and its words.
fn end_to_end(
    p: &PairInputs,
    stage: u32,
    variant: Option<Variant>,
    want: &str,
    raw: &str,
    buf: &mut [u8],
    layout: &mut super::super::fau::Layout,
    use_mesa: bool,
    missing: &mut bool,
) -> Result<Result<Option<super::select_tests::Program>, Option<super::select_tests::FsProgram>>, Verdict> {
    let arena = Arena::new(buf);
    let (vi, fi) = (0, 1);
    let mut vsh = translated_at_ssa(&arena, SHC_STAGE_VERTEX, p.vs, p.fs, &p.fp16[vi], &p.binds);
    let mut fsh = translated_at_ssa(&arena, SHC_STAGE_FRAGMENT, p.fs, p.vs, &p.fp16[fi], &p.binds);
    let vs_prec = vsh.as_ref().ok().map(|s| shader_precisions(s, super::mode::SHADER_OUT));
    let fs_prec: Option<Vec<(u8, u8)>> =
        fsh.as_ref().ok().map(|s| shader_precisions(s, super::mode::SHADER_IN).iter().map(|x| (x.0, x.2)).collect());
    let places = p.places.as_ref().map_err(|r| Verdict::Refused(r.clone()))?;
    let link = VaryingLink { fs_precision: fs_prec.as_deref(), vs_precision: vs_prec.as_deref(), places: Some(places) };
    let compare = |sh: &mut super::Shader| {
        let got = normalise(&parse::printed(sh));
        let want = normalise(&parse::impl_of(want));
        if got == want {
            Ok(())
        } else {
            Err(Verdict::Differ(first_difference(&got, &want).1))
        }
    };
    let src = if stage == SHC_STAGE_VERTEX { p.vs } else { p.fs };
    if stage == SHC_STAGE_VERTEX {
        let Ok(vsh) = vsh.as_mut() else { return Err(Verdict::Refused("the stage does not translate".into())) };
        /* the fragment shader the link reads: ours, else Mesa's print */
        let mut mesa_fs = None;
        let mut link = link;
        if fsh.is_err() {
            *missing = true;
        }
        if fsh.is_err() && use_mesa {
            let m = p.mesa.as_ref().map_err(|r| Verdict::Refused(r.clone()))?;
            let f = read_back(&arena, Stage::Fragment, leak(m.fs_ssa.clone())).map_err(Verdict::Refused)?;
            mesa_fs = Some(f);
            link.fs_precision = Some(&m.link.fs_precision);
        }
        let fs = match mesa_fs.as_mut() {
            Some(f) => {
                mark_do_while(f, &p.mesa.as_ref().expect("read above").fs_loops).map_err(Verdict::Refused)?;
                Some(f)
            }
            None => fsh.as_mut().ok(),
        };
        let opts = Options { arch: 10, link };
        pipeline::vertex(vsh, fs, variant.expect("a variant"), &opts, None)
            .map_err(|e| Verdict::Refused(refusal(e)))?;
        compare(vsh)?;
        let l = super::super::lower_source(stage, src.as_bytes(), &[], &arena)
            .map_err(|e| Verdict::Refused(format!("{e:?}")))?;
        let m = at_bindings(&arena, l, &p.binds).map_err(Verdict::Refused)?;
        let prog = super::select_tests::variant_of(&m, vsh, layout, &arena).map_err(Verdict::Refused)?;
        Ok(Ok(Some(prog)))
    } else {
        let Ok(fsh) = fsh.as_mut() else { return Err(Verdict::Refused("the stage does not translate".into())) };
        /* the vertex shader the link reads: ours, else Mesa's print */
        let mut mesa_vs = None;
        let mut link = link;
        if vsh.is_err() {
            *missing = true;
        }
        if vsh.is_err() && use_mesa {
            let m = p.mesa.as_ref().map_err(|r| Verdict::Refused(r.clone()))?;
            let mut v = read_back(&arena, Stage::Vertex, leak(m.vs_ssa.clone())).map_err(Verdict::Refused)?;
            mark_do_while(&mut v, &m.vs_loops).map_err(Verdict::Refused)?;
            mesa_vs = Some(v);
            link.vs_precision = Some(&m.link.vs_precision);
        }
        let vs = match mesa_vs.as_mut() {
            Some(v) => Some(v),
            None => vsh.as_mut().ok(),
        };
        let opts = pipeline::FragmentOptions { arch: 10, link, nr_cbufs_for_fragcolor: 1 };
        let info = pipeline::fragment(fsh, vs, &opts, None).map_err(|e| Verdict::Refused(refusal(e)))?;
        compare(fsh)?;
        if let Some(w) = header_outputs_written(raw) {
            if w != info.outputs_written {
                return Err(Verdict::Differ(format!("outputs_written {:#x} ours, {w:#x} Mesa", info.outputs_written)));
            }
        }
        let m = super::super::lower_source(stage, src.as_bytes(), &[], &arena)
            .map_err(|e| Verdict::Refused(format!("{e:?}")))?
            .module;
        let prog = super::select_tests::fs_program_of(&m, fsh, &info, &arena).map_err(Verdict::Refused)?;
        Ok(Err(Some(prog)))
    }
}

/// The selection's verdict from [`select_tests::Verdict`].
fn from_select(v: super::select_tests::Verdict) -> Verdict {
    match v {
        super::select_tests::Verdict::Equal => Verdict::Equal,
        super::select_tests::Verdict::Refused(r) => Verdict::Refused(r),
        super::select_tests::Verdict::Differ(d) => Verdict::Differ(d),
    }
}

/// One stage of one pair through the three checkpoints.
fn stage_checkpoints(
    p: &PairInputs,
    stage: u32,
    texts: &dyn Fn(&str) -> String,
    buf: &mut [u8],
    dead_uniforms: &mut bool,
) -> Checkpoints {
    let (src, other, ssa_file) =
        if stage == SHC_STAGE_VERTEX { (p.vs, p.fs, "vs.ssa.raw") } else { (p.fs, p.vs, "fs.ssa.raw") };
    let fp16 = &p.fp16[(stage == SHC_STAGE_FRAGMENT) as usize];
    let ssa_raw = texts(ssa_file);
    let ssa = if ssa_raw.is_empty() {
        Verdict::Refused("the reference: no ssa print".into())
    } else {
        let arena = Arena::new(buf);
        match translated_at_ssa(&arena, stage, src, other, fp16, &p.binds) {
            Err(r) => Verdict::Refused(r),
            Ok(mut sh) => {
                let got = normalise(&parse::printed(&mut sh));
                let want = normalise(&parse::impl_of(&ssa_raw));
                if got != want {
                    let (key, example) = first_difference(&got, &want);
                    Verdict::Differ(format!("{key}\u{0}{example}"))
                } else {
                    match declarations_differ(&mut sh, &ssa_raw) {
                        Err((key, example)) => Verdict::Differ(format!("{key}\u{0}{example}")),
                        Ok(dead) => {
                            *dead_uniforms = dead;
                            Verdict::Equal
                        }
                    }
                }
            }
        }
    };
    if ssa != Verdict::Equal {
        return Checkpoints { ssa, nir: None, words: None, mesa_partner: false };
    }
    /* the other stage as ours (or none, when it does not translate);
     * refused so, and its translation missing, again with Mesa's print of
     * it */
    let mut missing = false;
    let (mut nir, mut words) = at_selection(p, stage, texts, buf, false, &mut missing);
    let mesa_partner = missing && matches!(nir, Verdict::Refused(_));
    if mesa_partner {
        (nir, words) = at_selection(p, stage, texts, buf, true, &mut missing);
    }
    Checkpoints { ssa, nir: Some(nir), words, mesa_partner }
}

/// A stage equal at the `ssa` point through the pipeline ([`end_to_end`]):
/// its verdict at selection, and the words' when that is equal.
fn at_selection(
    p: &PairInputs,
    stage: u32,
    texts: &dyn Fn(&str) -> String,
    buf: &mut [u8],
    use_mesa: bool,
    missing: &mut bool,
) -> (Verdict, Option<Verdict>) {
    let mut layout = super::super::fau::Layout::EMPTY;
    if stage == SHC_STAGE_VERTEX {
        let mut progs = Vec::new();
        for (variant, file) in [(Variant::Position, "vs.position.select"), (Variant::Varying, "vs.varying.select")] {
            let want = texts(&format!("{file}.nir"));
            match end_to_end(p, stage, Some(variant), &want, "", buf, &mut layout, use_mesa, missing) {
                Ok(Ok(Some(prog))) => progs.push(prog),
                Ok(_) => unreachable!("a vertex run gives a vertex program"),
                Err(v) => return (v, None),
            }
        }
        (Verdict::Equal, Some(from_select(super::select_tests::vertex_verdict(&progs, p.json))))
    } else {
        let raw = texts("fs.select.raw");
        match end_to_end(p, stage, None, &texts("fs.select.nir"), &raw, buf, &mut layout, use_mesa, missing) {
            Ok(Err(Some(prog))) => {
                (Verdict::Equal, Some(from_select(super::select_tests::fragment_verdict(&prog, p.json))))
            }
            Ok(_) => unreachable!("a fragment run gives a fragment program"),
            Err(v) => (v, None),
        }
    }
}

/// Counts of verdicts with a histogram of the refusals and of the
/// differences, by reason, each with its count and one example pair.
#[derive(Default)]
struct Tally {
    equal: u32,
    differ: Vec<(String, u32, String)>,
    refused: Vec<(String, u32, String)>,
}

impl Tally {
    fn add(&mut self, pair: &str, v: &Verdict) {
        let bump = |list: &mut Vec<(String, u32, String)>, key: &str, example: String| match list
            .iter_mut()
            .find(|x| x.0 == key)
        {
            Some(x) => x.1 += 1,
            None => list.push((key.to_string(), 1, example)),
        };
        match v {
            Verdict::Equal => self.equal += 1,
            Verdict::Refused(r) => bump(&mut self.refused, r, pair.to_string()),
            /* a difference at the ssa point carries its key and its line */
            Verdict::Differ(d) => {
                let (key, line) = d.split_once('\u{0}').unwrap_or((d, ""));
                let key = if line.is_empty() { "differs" } else { key };
                bump(&mut self.differ, key, format!("{pair}: {}", if line.is_empty() { d } else { line }))
            }
        }
    }

    fn print(&mut self, what: &str) {
        let n = |l: &[(String, u32, String)]| l.iter().map(|x| x.1).sum::<u32>();
        std::println!("{what}: {} equal, {} differ, {} refused", self.equal, n(&self.differ), n(&self.refused));
        for (name, list) in [("differ", &mut self.differ), ("refused", &mut self.refused)] {
            list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            for (key, k, example) in list.iter() {
                std::println!("  {name} {k:5}  {key}  (e.g. {example})");
            }
        }
    }
}

/// Every reference of a directory of Mesa's texts (`nir_refs.sh --texts`,
/// when `SNIR_XLATE_TEXTS` names it) is drawn at the attribute locations
/// the product links its program at: each attribute Mesa's vertex `ssa`
/// print declares at `VERT_ATTRIB_GENERIC<n>` is at our front end's
/// location for it, the draw's glBindAttribLocation calls applied
/// ([`at_bindings`]). gl_ref.py binds those locations itself (#25295: a
/// draw that gave a matrix one location aliased the next attribute with
/// the matrix's second column, a program the product never links for
/// those calls). Fails with the list of the pairs that are not.
#[test]
fn the_references_have_the_products_attribute_locations() {
    let Ok(dir) = std::env::var("SNIR_XLATE_TEXTS") else { return };
    let src = concat!(repo_root!(), "/tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the texts directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    let mut buf = std::vec![0u8; 32 << 20];
    let mut other = Vec::new();
    let mut checked = 0u32;
    for n in &names {
        let Ok(vs) = std::fs::read_to_string(format!("{src}/{n}.vert")) else { continue };
        let raw = std::fs::read_to_string(format!("{dir}/{n}/vs.ssa.raw")).unwrap_or_default();
        let arena = Arena::new(&mut buf);
        let _k = store::test_keep();
        let Ok(l) = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], &arena) else { continue };
        let m = match at_bindings(&arena, l, &bindings_of(n)) {
            Ok(m) => m,
            Err(e) => {
                other.push(format!("{n}: {e}"));
                continue;
            }
        };
        for d in m.inputs.iter().filter(|d| d.kind == ir::IoKind::Attribute) {
            let Some(line) = decl_line(&raw, "shader_in", d.name) else { continue };
            let Some(at) = line.split(" (VERT_ATTRIB_GENERIC").nth(1) else { continue };
            let mesa = at[..at.find(|c: char| !c.is_ascii_digit()).unwrap_or(at.len())].parse::<u8>().ok();
            /* a matrix's columns are declarations of their own, the first
             * at the matrix's location */
            let ours = m.inputs.iter().filter(|e| e.name == d.name).map(|e| e.location).min();
            checked += 1;
            if mesa != ours {
                other.push(format!("{n}: {} at {mesa:?} in Mesa's print, {ours:?} ours", d.name));
            }
        }
    }
    std::println!("attribute locations: {checked} checked, {} other", other.len());
    assert!(other.is_empty(), "references drawn at other attribute locations:\n{}", other.join("\n"));
}

/// The translation over all pairs of a directory of Mesa's texts
/// (`nir_refs.sh --texts`, as [`the_pipeline_on_mesa_texts`]), when
/// `SNIR_XLATE_TEXTS` names it: for each stage, the note's early number
/// (section 7.2: the translation at the `ssa` point equal to Mesa's `ssa`
/// print, else differ or refused by name), then for the stages equal
/// there the pipeline's NIR at selection from the translation of both
/// stages against Mesa's, then the selection's words against the pair's
/// expect.json. Prints the counts with each reason's count and one
/// example; `SNIR_XLATE_VERBOSE` prints each stage's verdicts. A tool for
/// planning the translation work: it pins no count and fails on nothing.
#[test]
fn the_translation_on_mesa_texts() {
    let Ok(dir) = std::env::var("SNIR_XLATE_TEXTS") else { return };
    let src = concat!(repo_root!(), "/tools/mali/testdata");
    let filter = std::env::var("SNIR_PIPELINE_PAIRS").ok();
    let verbose = std::env::var("SNIR_XLATE_VERBOSE").is_ok();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the texts directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| filter.as_ref().is_none_or(|f| f.split(',').any(|x| n.starts_with(x))))
        .collect();
    names.sort();
    let mut buf = std::vec![0u8; 32 << 20];
    /* per stage: ssa, NIR at selection, words; the vertex shader's
     * last two again for the runs with Mesa's fragment print */
    let mut tallies: [[Tally; 5]; 2] = Default::default();
    let mut dead_uniforms = [0u32; 2];
    let mut blockers: [Vec<(String, u32, String)>; 2] = Default::default();
    for n in &names {
        let read = |ext: &str| std::fs::read_to_string(format!("{src}/{n}.{ext}")).unwrap_or_default();
        let (vs, fs, json) = (read("vert"), read("frag"), read("expect.json"));
        let p = PairInputs {
            vs: &vs,
            fs: &fs,
            json: &json,
            fp16: [
                super::from_ir_tests::fp16_names(SHC_STAGE_VERTEX, &vs),
                super::from_ir_tests::fp16_names(SHC_STAGE_FRAGMENT, &fs),
            ],
            places: link_places(&vs, &fs).map(|(named, _, _)| named.iter().map(|x| x.1).collect()),
            binds: bindings_of(n),
            mesa: pair_link(
                &vs,
                &fs,
                std::fs::read_to_string(format!("{dir}/{n}/vs.ssa.raw")).unwrap_or_default(),
                &std::fs::read_to_string(format!("{dir}/{n}/fs.ssa.raw")).unwrap_or_default(),
            ),
        };
        let texts = |f: &str| std::fs::read_to_string(format!("{dir}/{n}/{f}")).unwrap_or_default();
        let _k = store::test_keep();
        for (k, stage) in [SHC_STAGE_VERTEX, SHC_STAGE_FRAGMENT].into_iter().enumerate() {
            let set = {
                let arena = Arena::new(&mut buf);
                let src = if k == 0 { &vs } else { &fs };
                match codegen::lower_source_nir(stage, src.as_bytes(), &[], &arena) {
                    Ok(l) => blocker_classes(&l.module, &p.fp16[k]),
                    Err(_) => "the front end refuses".to_string(),
                }
            };
            if verbose {
                std::println!("BLOCKERS {n} {} {set}", ["vs", "fs"][k]);
            }
            if !set.is_empty() {
                match blockers[k].iter_mut().find(|b| b.0 == set) {
                    Some(b) => b.1 += 1,
                    None => blockers[k].push((set, 1, n.clone())),
                }
            }
            let mut dead = false;
            let c = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                stage_checkpoints(&p, stage, &texts, &mut buf, &mut dead)
            }))
            .unwrap_or_else(|_| Checkpoints {
                ssa: Verdict::Differ("a panic in the translation or a pass".into()),
                nir: None,
                words: None,
                mesa_partner: false,
            });
            if verbose {
                let partner = if c.mesa_partner { " (Mesa's other stage)" } else { "" };
                std::println!("XLATE {n} {}{partner} {:?} | {:?} | {:?}", ["vs", "fs"][k], c.ssa, c.nir, c.words);
            }
            tallies[k][0].add(n, &c.ssa);
            dead_uniforms[k] += (c.ssa == Verdict::Equal && dead) as u32;
            let at = if c.mesa_partner { 3 } else { 1 };
            if let Some(v) = &c.nir {
                tallies[k][at].add(n, v);
            }
            if let Some(v) = &c.words {
                tallies[k][at + 1].add(n, v);
            }
        }
    }
    std::println!("pairs: {}", names.len());
    for (k, stage) in ["vertex", "fragment"].into_iter().enumerate() {
        tallies[k][0].print(&format!("{stage} translation at the ssa point"));
        std::println!(
            "  ({} of the equal ones: Mesa also declares uniforms the translation does not make)",
            dead_uniforms[k]
        );
        tallies[k][1].print(&format!("{stage} NIR at selection, of those equal at ssa, the other stage ours or none"));
        tallies[k][2].print(&format!("{stage} words, of those equal at selection"));
    }
    tallies[0][3].print("vertex NIR at selection with Mesa's fragment print (refused without, and the fragment shader does not translate)");
    tallies[0][4].print("vertex words, of those");
    tallies[1][3].print("fragment NIR at selection with Mesa's vertex print (refused without, and the vertex shader does not translate)");
    tallies[1][4].print("fragment words, of those");
    /* what keeps the stages out of the class, all conditions at once */
    for (k, stage) in ["vertex", "fragment"].into_iter().enumerate() {
        blockers[k].sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        std::println!("{stage} stages out of the class, by the set of classes that keep them out:");
        for (set, n, example) in &blockers[k] {
            std::println!("  {n:5}  {set}  (e.g. {example})");
        }
        let mut alone: Vec<(&str, u32, u32)> = BLOCKER_CLASSES.iter().map(|c| (*c, 0, 0)).collect();
        for (set, n, _) in &blockers[k] {
            let parts: Vec<&str> = set.split(" + ").collect();
            for a in alone.iter_mut() {
                if parts.contains(&a.0) {
                    a.2 += n;
                    if parts.len() == 1 {
                        a.1 += n;
                    }
                }
            }
        }
        std::println!("{stage}: per class, stages it alone keeps out / stages it is among the reasons for:");
        for (c, a, any) in alone.iter().filter(|a| a.2 > 0) {
            std::println!("  {a:5} / {any:5}  {c}");
        }
    }
}

/// [`declare_bound`] declares an aliased attribute the print leaves out at
/// its `.bind` location, before the declaration at that location, with
/// the components of its type; one the file does not name stays out.
#[test]
fn an_aliased_attribute_is_declared_from_the_bind_file() {
    let ssa = "decl_var shader_in INTERP_MODE_NONE none mediump vec4 a_1 (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)\n\
               decl_var shader_in INTERP_MODE_NONE none mediump float a_9 (VERT_ATTRIB_GENERIC4.x, 0, 0)\n\
               \x20   32    %1 = deref_var &a_0 (shader_in mediump mat3)\n\
               \x20   32    %2 = deref_var &a_1 (shader_in mediump vec4)\n\
               \x20   32    %3 = deref_var &a_7 (shader_in highp vec2)\n";
    let got = declare_bound(ssa.to_string(), "# comment\na_0 1\na_1 1\n");
    let want = "decl_var shader_in INTERP_MODE_NONE none mediump mat3 a_0 (VERT_ATTRIB_GENERIC1.abcdefghi, 0, 0)\n\
                decl_var shader_in INTERP_MODE_NONE none mediump vec4 a_1 (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)\n";
    assert!(got.starts_with(want), "{got}");
    assert_eq!(undeclared(&got, "shader_in").iter().map(|u| u.0.as_str()).collect::<Vec<_>>(), ["a_7"]);
}
