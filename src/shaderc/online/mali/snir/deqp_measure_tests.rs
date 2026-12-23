// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The new compile path on the dEQP-GLES2 programs, program by program
//! (issue #25298): the program side of `tools/mali/snir_deqp.py`.
//!
//! [`pipeline_tests`]'s `the_translation_on_mesa_texts` measures the new
//! path on the committed reference pairs, against Mesa's NIR at each
//! checkpoint. The dEQP programs have no Mesa NIR texts; what is measured
//! here comes from our sources alone, step by step, and only the end, the
//! words, is compared with Mesa's (an expect.json drawn on the drm-shim,
//! `tools/mali/corpus_diff.py --stage ref`):
//!
//! - the old path (the product): the program through the back end's entry
//!   points in the GL core's order (`mali::tests::linked`): compiles,
//!   or refused at a step with its return code and log;
//! - per stage, the new path: the front end; `scope::owns`, and every class
//!   of `blocker_classes` the stage is in (all of them, not only the first);
//!   the translation to the `ssa` point (`from_ir`, as
//!   `translated_at_ssa`); the pass pipeline with the other stage's
//!   translation as its partner, or none when that one does not translate
//!   (as the translation test's "the other stage ours or none"); the
//!   selection (each IDVS variant of a vertex shader); and the selection's
//!   words against Mesa's (`select_tests::vertex_verdict` and
//!   `fragment_verdict`: words, work registers and preload; the FAU words
//!   are not compared, as in the translation test).
//!
//! `SNIR_DEQP_LIST` names the programs, one per line:
//! `<name>\t<vertex source>\t<fragment source>\t<expect.json or ->`. Each
//! program prints one line, `SNIRDEQP\t<name>\t<old>\t<vs>\t<fs>`: `<old>`
//! is `compiles` or `refused|<step>|<rc>|<log>`, each stage six fields
//! ([`StageRow::fields`]). A tool for the script and for planning the
//! translation work: it pins no count and fails on nothing.
//!
//! With `SNIR_DEQP_DUMP=<dir>`, a program whose words differ from Mesa's
//! also writes `<name>.<region>.ours.words` and `.ref.words` there (one
//! hex word per line, the first differing region), for `--dump-words`.

extern crate std;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::io_link::VaryingLink;
use super::link_varyings::Place;
use super::pipeline::{self, Options, Variant};
use super::pipeline_tests::{blocker_classes, link_places, refusal, shader_precisions, translated_at_ssa};
use super::select_tests::{self, Verdict};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::mali::tests::{linked, RouteStep};
use crate::shaderc::online::{codegen, ir, store};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The attribute bindings the measure gives [`translated_at_ssa`]: none,
/// so each program's attributes stay at the front end's own locations.
/// The measure does not model the glBindAttribLocation calls of a dEQP
/// program (the references' `.bind` files are pipeline_tests.rs's).
const NO_BINDS: &[(String, u8)] = &[];

/// One stage on the new path: each step's verdict, `None` for a step not
/// reached (the step before it refused).
struct StageRow {
    /// The front end and `scope::owns`: `Err` is the refusal.
    owns: Result<(), String>,
    /// Every blocker class of the stage (`blocker_classes`), `+`-joined;
    /// empty when there is none.
    blockers: String,
    /// The translation to the `ssa` point.
    xlate: Option<Result<(), String>>,
    /// The pass pipeline (each variant of a vertex shader).
    nir: Option<Result<(), String>>,
    /// The selection: words made.
    select: Option<Result<(), String>>,
    /// The words against Mesa's: `None` when there is no expect.json.
    words: Option<Verdict>,
}

impl StageRow {
    fn refused_at_front(why: String) -> StageRow {
        StageRow { owns: Err(why), blockers: String::new(), xlate: None, nir: None, select: None, words: None }
    }

    /// The six fields: owns, blockers, translation, pipeline, selection,
    /// words; each `-` (not reached), `ok`, `refused|<text>`, and for the
    /// words `equal`, `differ|<text>`, `refused|<text>` or `nomesa`.
    fn fields(&self) -> String {
        let step = |r: &Option<Result<(), String>>| match r {
            None => "-".to_string(),
            Some(Ok(())) => "ok".to_string(),
            Some(Err(e)) => format!("refused|{}", flat(e)),
        };
        let words = match (&self.select, &self.words) {
            (Some(Ok(())), None) => "nomesa".to_string(),
            (_, None) => "-".to_string(),
            (_, Some(Verdict::Equal)) => "equal".to_string(),
            (_, Some(Verdict::Differ(d))) => format!("differ|{}", flat(d)),
            (_, Some(Verdict::Refused(r))) => format!("refused|{}", flat(r)),
        };
        let blockers = if self.blockers.is_empty() { "-".to_string() } else { self.blockers.clone() };
        [step(&Some(self.owns.clone())), blockers, step(&self.xlate), step(&self.nir), step(&self.select), words]
            .join("\t")
    }
}

/// One line of a text: no tab, no newline.
fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A program's inputs.
struct Program<'p> {
    name: Option<&'p str>,
    vs: &'p str,
    fs: &'p str,
    fp16: &'p [Vec<String>; 2],
    places: &'p Result<Vec<Place>, String>,
    json: Option<&'p str>,
    /// The reference's draw put an attribute elsewhere than the front end
    /// ([`reference_moves_attributes`]): its words are not compared.
    moved: bool,
}

/// The old path's verdict of a program: `compiles`, or the step that
/// refused it, its return code and its log.
fn old_path(vs: &str, fs: &str) -> String {
    match linked(vs, fs) {
        Ok(_) => "compiles".to_string(),
        Err(r) => {
            let step = match r.step {
                RouteStep::Vertex => "vs",
                RouteStep::Fragment => "fs",
                RouteStep::VsLinked => "vs_linked",
                RouteStep::Link => "link",
            };
            format!("refused|{step}|{}|{}", r.rc, flat(&r.log))
        }
    }
}

/// One stage of a program through the new path, step by step.
fn new_path(p: &Program, stage: u32, buf: &mut [u8]) -> StageRow {
    let k = (stage == SHC_STAGE_FRAGMENT) as usize;
    let (src, other) = if k == 0 { (p.vs, p.fs) } else { (p.fs, p.vs) };
    let fp16 = &p.fp16[k];
    /* the front end, the classifier and every class it keeps the stage out
     * for */
    let (owns, blockers) = {
        let arena = Arena::new(buf);
        match codegen::lower_source_nir(stage, src.as_bytes(), &[], &arena) {
            Err(_) => return StageRow::refused_at_front("the front end refuses the stage".into()),
            /* the classes the new path reads (from_ir::shader_of) */
            Ok(l) => (
                super::from_ir::mesa_classes(&l.module)
                    .and_then(|m| super::scope::owns(&m, &|x: &str| fp16.iter().any(|y| y == x)))
                    .map_err(refusal),
                blocker_classes(&l.module, fp16),
            ),
        }
    };
    let mut row = StageRow { owns, blockers, xlate: None, nir: None, select: None, words: None };
    if row.owns.is_err() {
        return row;
    }
    let xlate = {
        let arena = Arena::new(buf);
        translated_at_ssa(&arena, stage, src, other, fp16, NO_BINDS).map(|_| ())
    };
    row.xlate = Some(xlate);
    if row.xlate != Some(Ok(())) {
        return row;
    }
    let places = match p.places {
        Ok(pl) => pl,
        Err(e) => {
            row.nir = Some(Err(format!("the link's model: {e}")));
            return row;
        }
    };
    /* the pipeline and the selection, each vertex variant from a new
     * translation of both stages (the pipeline changes the shader), as
     * pipeline_tests.rs end_to_end runs them with the other stage ours or
     * none */
    let variants: &[Option<Variant>] =
        if k == 0 { &[Some(Variant::Position), Some(Variant::Varying)] } else { &[None] };
    let mut layout = super::super::fau::Layout::EMPTY;
    let mut vs_progs = Vec::new();
    let mut fs_prog = None;
    for variant in variants {
        let arena = Arena::new(buf);
        let mut vsh = translated_at_ssa(&arena, SHC_STAGE_VERTEX, p.vs, p.fs, &p.fp16[0], NO_BINDS);
        let mut fsh = translated_at_ssa(&arena, SHC_STAGE_FRAGMENT, p.fs, p.vs, &p.fp16[1], NO_BINDS);
        let vs_prec = vsh.as_ref().ok().map(|s| shader_precisions(s, super::mode::SHADER_OUT));
        let fs_prec: Option<Vec<(u8, u8)>> = fsh
            .as_ref()
            .ok()
            .map(|s| shader_precisions(s, super::mode::SHADER_IN).iter().map(|x| (x.0, x.2)).collect());
        let link =
            VaryingLink { fs_precision: fs_prec.as_deref(), vs_precision: vs_prec.as_deref(), places: Some(places) };
        let partner_missing = if k == 0 { fsh.is_err() } else { vsh.is_err() };
        let piped = |e| {
            let alone = if partner_missing { " (the other stage does not translate)" } else { "" };
            format!("{}{alone}", refusal(e))
        };
        let m = match super::super::lower_source(stage, src.as_bytes(), &[], &arena) {
            Ok(l) => l.module,
            Err(e) => {
                row.nir = Some(Err(format!("the old front end: {e:?}")));
                return row;
            }
        };
        if k == 0 {
            let vsh = vsh.as_mut().expect("translated above");
            let opts = Options { arch: 10, link };
            if let Err(e) = pipeline::vertex(vsh, fsh.as_mut().ok(), variant.expect("a variant"), &opts, None) {
                row.nir = Some(Err(piped(e)));
                return row;
            }
            /* the uniforms the link moved into the vertex shader, as
             * the product names them (product.rs `run`) */
            let m = match super::super::lower_source(SHC_STAGE_FRAGMENT, p.fs.as_bytes(), &[], &arena)
                .map_err(|e| format!("the old front end: {e:?}"))
                .and_then(|fl| {
                    let moved = super::select::moved_uniforms(&m, &fl.module, vsh).map_err(refusal)?;
                    super::select::with_moved(&m, &fl.module, &moved, &arena).map_err(refusal)
                }) {
                Ok(m) => m,
                Err(e) => {
                    row.nir = Some(Ok(()));
                    row.select = Some(Err(e));
                    return row;
                }
            };
            match select_tests::variant_of(&m, vsh, &mut layout, &arena) {
                Ok(prog) => vs_progs.push(prog),
                Err(e) => {
                    row.nir = Some(Ok(()));
                    row.select = Some(Err(e));
                    return row;
                }
            }
        } else {
            let fsh = fsh.as_mut().expect("translated above");
            let opts = pipeline::FragmentOptions { arch: 10, link, nr_cbufs_for_fragcolor: 1 };
            let info = match pipeline::fragment(fsh, vsh.as_mut().ok(), &opts, None) {
                Ok(info) => info,
                Err(e) => {
                    row.nir = Some(Err(piped(e)));
                    return row;
                }
            };
            match select_tests::fs_program_of(&m, fsh, &info, &arena) {
                Ok(prog) => fs_prog = Some(prog),
                Err(e) => {
                    row.nir = Some(Ok(()));
                    row.select = Some(Err(e));
                    return row;
                }
            }
        }
    }
    row.nir = Some(Ok(()));
    row.select = Some(Ok(()));
    if let (Some(dir), Some(json), Some(name)) = (std::env::var_os("SNIR_DEQP_DUMP"), p.json, p.name) {
        let d = match &fs_prog {
            Some(prog) => select_tests::fragment_differing_words(prog, json),
            None => select_tests::vertex_differing_words(&vs_progs, json),
        };
        if let (Some((label, ours, theirs)), false) = (d, p.moved) {
            let hex = |w: &[u64]| w.iter().map(|x| format!("{x:016x}\n")).collect::<String>();
            let at = |side: &str| std::path::Path::new(&dir).join(format!("{name}.{label}.{side}.words"));
            std::fs::write(at("ours"), hex(&ours)).expect("the dump directory");
            std::fs::write(at("ref"), hex(&theirs)).expect("the dump directory");
        }
    }
    row.words = p.json.map(|json| match &fs_prog {
        _ if p.moved => Verdict::Refused(MOVED.into()),
        Some(prog) => select_tests::fragment_verdict(prog, json),
        None => select_tests::vertex_verdict(&vs_progs, json),
    });
    row
}

/// Why the words of a program whose reference moved its attributes are not
/// compared.
const MOVED: &str = "the reference: attribute locations other than the front end's (gl_ref.py binds a matrix \
                     attribute to one location)";

/// Whether the reference's draw puts an attribute at a location other
/// than the front end's. gl_ref.py (the draw of corpus_diff.py's
/// references) binds the attributes in declaration order, one location
/// each, a matrix too (its other columns stay disabled, without
/// `--mat-columns` or `--attrib-bindings`); the front end gives a matrix
/// one location per column, in declaration order. The attribute after a
/// matrix then aliases the matrix's second column in Mesa's program, which
/// reads one location less. The translation test does not compare such a
/// reference either (pipeline_tests.rs `attributes_at_front_end_locations`).
fn reference_moves_attributes(vs: &str, buf: &mut [u8]) -> bool {
    let arena = Arena::new(buf);
    let Ok(l) = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], &arena) else { return false };
    /* each attribute's first location: a matrix's columns are inputs of
     * their own */
    let mut first: Vec<(u8, &str)> = Vec::new();
    for d in l.module.inputs.iter().filter(|d| d.kind == ir::IoKind::Attribute) {
        match first.iter_mut().find(|f| f.1 == d.name) {
            Some(f) => f.0 = f.0.min(d.location),
            None => first.push((d.location, d.name)),
        }
    }
    first.sort_unstable();
    first.iter().enumerate().any(|(k, f)| usize::from(f.0) != k)
}

/// A panic's first line.
fn panic_text(e: &(dyn core::any::Any + Send)) -> String {
    let m = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
    flat(m.as_deref().unwrap_or("a panic").lines().next().unwrap_or("a panic"))
}

/// The programs `SNIR_DEQP_LIST` names, one line each (the module's
/// comment). Without the variable the test returns at once.
#[test]
fn the_new_path_on_the_deqp_programs() {
    let Ok(list) = std::env::var("SNIR_DEQP_LIST") else { return };
    let list = std::fs::read_to_string(&list).unwrap_or_else(|e| panic!("{list}: {e}"));
    let mut buf = std::vec![0u8; 32 << 20];
    for line in list.lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let [name, vert, frag, json] = f[..] else { panic!("a list line of four fields: {line}") };
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"));
        let (vs, fs) = (read(vert), read(frag));
        let json = (json != "-").then(|| read(json));
        let old = std::panic::catch_unwind(|| old_path(&vs, &fs))
            .unwrap_or_else(|e| format!("panic|-|-|{}", panic_text(e.as_ref())));
        let inputs = std::panic::catch_unwind(|| {
            let fp16 = [
                super::from_ir_tests::fp16_names(SHC_STAGE_VERTEX, &vs),
                super::from_ir_tests::fp16_names(SHC_STAGE_FRAGMENT, &fs),
            ];
            let places = link_places(&vs, &fs).map(|(named, _, _)| named.iter().map(|x| x.1).collect());
            (fp16, places)
        });
        /* the arena of the translation's names (link_places takes its own) */
        let _k = store::test_keep();
        let moved = json.is_some()
            && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reference_moves_attributes(&vs, &mut buf)))
                .unwrap_or(false);
        let mut stages = Vec::new();
        for stage in [SHC_STAGE_VERTEX, SHC_STAGE_FRAGMENT] {
            let row = match &inputs {
                Err(e) => StageRow::refused_at_front(format!("a panic: {}", panic_text(e.as_ref()))),
                Ok((fp16, places)) => {
                    let p = Program { name: Some(&name), vs: &vs, fs: &fs, fp16, places, json: json.as_deref(), moved };
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| new_path(&p, stage, &mut buf)))
                        .unwrap_or_else(|e| StageRow::refused_at_front(format!("a panic: {}", panic_text(e.as_ref()))))
                }
            };
            stages.push(row.fields());
        }
        std::println!("SNIRDEQP\t{name}\t{old}\t{}\t{}", stages[0], stages[1]);
    }
}
