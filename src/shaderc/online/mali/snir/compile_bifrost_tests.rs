// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 compile (compile_bifrost.rs) against Mesa's prints and bytes
//! on the Mali-G31, end to end.
//!
//! For each arch-7 reference (`tools/mali/testdata/v7`, drawn by
//! `tools/mali/nir_refs.sh --gpu g31` and `tools/mali/bir_refs.sh`): the
//! arch-7 pipeline's NIR of each variant (pipeline_tests.rs's run: the
//! pair's link, the pipeline on arch 7), then [`compile_bifrost`], whose
//! three prints are compared byte for byte with Mesa's
//! (`<pair>.<variant>.prera.bir` after the selection and the passes before
//! register allocation, `.postra.bir` after it, `.sched.bir` after the
//! scheduler) and whose bytes with Mesa's (`.code`; the packer's zero
//! padding after them, none for an empty program). The first that differs
//! names the stage that made it. A vertex shader's varying variant is
//! compiled after its position variant, with the FAU layout the position
//! one left, as Mesa compiles them.
//!
//! A variant the arch-7 NIR pipeline refuses is counted, not a failure
//! here: the pipeline's own tests (pipeline_tests.rs) hold its list.
//! Everything after it (a refusal of the selection, of register
//! allocation, any difference) is a failure.
//!
//! [`the_bifrost_compile_sweep`] does the same over another directory of
//! such files, named by `YAKOGL_BIFROST_COMPILE_SWEEP` (a sweep drawn
//! outside the tree, not committed), and prints the count of each failure
//! by stage and cause.
//!
//! The run is: features host-test,gpu-mali,shaderc-online,no-shader-table
//! (`cargo test -p yakogl-shaderc-mali --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --lib compile_bifrost`).

extern crate std;
use std::collections::BTreeMap;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use yakogl_mali_bi_ir::early::FauLayout;

use super::compile_bifrost::{compile_bifrost, CompileError, Compiled};
use super::pipeline::{self, Variant};
use super::pipeline_tests::{
    arch7_dir, arch7_names, arch7_read, declare_bound_of, leak, mark_do_while, pair_link, read_back, refusal,
    varying_link, vertex_options, PairLink, MIXED_SLOT,
};
use super::select_bifrost::{Idvs, Options};
use super::Stage;
use crate::shaderc::online::arena::Arena;

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

/// Mesa's three prints, in the order of [`compile_bifrost`]'s.
const POINTS: [&str; 3] = ["prera", "postra", "sched"];

/// The stage whose output each print is.
const STAGES: [&str; 3] = ["select+early", "late+RA", "schedule"];

/// What one variant gave: the pipeline's refusal, or the compile's prints
/// and result.
enum Got {
    Pipeline(String),
    Compile(Vec<String>, Result<Compiled, CompileError>),
}

fn compile(sh: &mut super::Shader, opts: &mut Options) -> Got {
    let mut prints = Vec::new();
    let r = compile_bifrost(sh, opts, Some(&mut prints));
    Got::Compile(prints, r)
}

/// The fragment shader's compile.
fn fragment(p: &PairLink) -> Got {
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut vbuf = std::vec![0u8; 16 << 20];
    let varena = Arena::new(&mut vbuf);
    let opts = pipeline::FragmentOptions { arch: 7, link: varying_link(&p.link), nr_cbufs_for_fragcolor: 1 };
    let run = || -> Result<_, String> {
        let mut fsh = read_back(&arena, Stage::Fragment, leak(p.fs_ssa.clone()))?;
        mark_do_while(&mut fsh, &p.fs_loops)?;
        let mut vsh = read_back(&varena, Stage::Vertex, leak(p.vs_ssa.clone()))?;
        mark_do_while(&mut vsh, &p.vs_loops)?;
        let info = pipeline::fragment(&mut fsh, Some(&mut vsh), &opts, None).map_err(refusal)?;
        Ok((fsh, info))
    };
    match run() {
        Err(r) => Got::Pipeline(r),
        Ok((mut fsh, info)) => {
            let mut sel = Options {
                gpu_id: G31,
                idvs: Idvs::None,
                outputs_written: info.outputs_written,
                fau: FauLayout::default(),
                is_blend: false,
            };
            compile(&mut fsh, &mut sel)
        }
    }
}

/// One vertex variant's compile; `fau` is the layout the variant before it
/// left, and the one this one leaves.
fn vertex_variant(p: &PairLink, variant: Variant, idvs: Idvs, fau: &mut FauLayout) -> Got {
    let opts = pipeline::Options { arch: 7, ..vertex_options(&p.link) };
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut fbuf = std::vec![0u8; 16 << 20];
    let farena = Arena::new(&mut fbuf);
    let run = || -> Result<_, String> {
        let mut sh = read_back(&arena, Stage::Vertex, leak(p.vs_ssa.clone()))?;
        mark_do_while(&mut sh, &p.vs_loops)?;
        let mut fsh = read_back(&farena, Stage::Fragment, leak(p.fs_ssa.clone()))?;
        mark_do_while(&mut fsh, &p.fs_loops)?;
        pipeline::vertex(&mut sh, Some(&mut fsh), variant, &opts, None).map_err(refusal)?;
        Ok(sh)
    };
    match run() {
        Err(r) => Got::Pipeline(r),
        Ok(mut sh) => {
            let mut sel = Options { gpu_id: G31, idvs, outputs_written: 0, fau: fau.clone(), is_blend: false };
            let got = compile(&mut sh, &mut sel);
            *fau = sel.fau;
            got
        }
    }
}

/// The first line that differs.
fn first_diff(want: &str, got: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (want.split('\n').collect(), got.split('\n').collect());
    for n in 0..a.len().max(b.len()) {
        let (w, g) = (a.get(n).copied().unwrap_or(""), b.get(n).copied().unwrap_or(""));
        if w != g {
            return format!("line {}: Mesa `{w}`, ours `{g}`", n + 1);
        }
    }
    format!("lengths {} and {}", want.len(), got.len())
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// One variant's verdict against Mesa's files: `Ok(None)` equal,
/// `Ok(Some(why))` refused by the NIR pipeline, `Err((stage, what))` the
/// first stage that differs or fails.
fn verdict(got: std::thread::Result<Got>, want: &[String; 3], code: &str) -> Result<Option<String>, (String, String)> {
    let (prints, r) = match got {
        Err(_) => return Err(("panic".to_string(), "a panic".to_string())),
        Ok(Got::Pipeline(why)) => return Ok(Some(why)),
        Ok(Got::Compile(p, r)) => (p, r),
    };
    for (k, p) in prints.iter().enumerate() {
        if *p != want[k] {
            return Err((STAGES[k].to_string(), format!("{}: {}", POINTS[k], first_diff(&want[k], p))));
        }
    }
    let compiled = match r {
        Ok(c) => c,
        Err(CompileError::Select(e)) => return Err(("select".to_string(), format!("refused: {}", refusal(e)))),
        Err(CompileError::Ra(e)) => return Err(("late+RA".to_string(), format!("refused: {e:?}"))),
        Err(CompileError::Schedule(e)) => return Err(("schedule".to_string(), format!("failed: {e}"))),
        Err(CompileError::Pack(e)) => return Err(("pack".to_string(), format!("refused: {e}"))),
    };
    let want = hex(code.trim());
    let out = &compiled.code;
    if out.len() < want.len() || out[..want.len()] != *want || out[want.len()..].iter().any(|&b| b != 0) {
        let first = (0..out.len().min(want.len())).find(|&i| out[i] != want[i]).unwrap_or(out.len().min(want.len()));
        return Err((
            "pack".to_string(),
            format!("code: differs from byte {first} ({} bytes against {})", out.len(), want.len()),
        ));
    }
    if want.is_empty() && !out.is_empty() {
        return Err(("pack".to_string(), "code: bytes for Mesa's empty program".to_string()));
    }
    Ok(None)
}

/// One pair's variants: (variant, verdict).
type Verdict = Result<Option<String>, (String, String)>;

fn pair(read: &dyn Fn(&str) -> Option<String>) -> Vec<(&'static str, Verdict)> {
    let need = |ext: &str| read(ext).ok_or_else(|| ("files".to_string(), format!("no {ext}")));
    let p = match (|| -> Result<PairLink, (String, String)> {
        let (vs, fs, vss, fss) = (need("vert")?, need("frag")?, need("vs.ssa.nir")?, need("fs.ssa.nir")?);
        pair_link(&vs, &fs, vss, &fss).map_err(|r| ("link".to_string(), r))
    })() {
        Ok(p) => p,
        // the front end refused a stage (GLSL ES 3.00 in a report-es2
        // build, pp.rs out_of_scope): a refusal, as pipeline_tests.rs
        // pair_verdicts_at counts it
        Err((stage, why)) if stage == "link" => return std::vec![("pair", Ok(Some(why)))],
        Err(e) => return std::vec![("pair", Err(e))],
    };
    let fs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fragment(&p)));
    let mut fau = FauLayout::default();
    let no_idvs = format!("bi_should_idvs: {}", pipeline::NO_IDVS);
    let pos = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        match vertex_variant(&p, Variant::Position, Idvs::Position, &mut fau) {
            // no IDVS (gl_PointSize below arch 9): the one program
            // (BI_IDVS_NONE), which Mesa's files name as the position one
            Got::Pipeline(why) if why == no_idvs => vertex_variant(&p, Variant::None, Idvs::None, &mut fau),
            got => got,
        }
    }));
    let var = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        vertex_variant(&p, Variant::Varying, Idvs::Varying, &mut fau)
    }));
    let mut out = Vec::new();
    for (variant, got) in [("fs", fs), ("vs.position", pos), ("vs.varying", var)] {
        let want = POINTS.map(|pt| read(&format!("{variant}.{pt}.bir")).unwrap_or_default());
        let code = read(&format!("{variant}.code"));
        let v = match (code, got) {
            // Mesa compiled no such variant (a vertex shader without IDVS):
            // ours must refuse it as such
            (None, Ok(Got::Pipeline(why))) if why == no_idvs => continue,
            (None, _) => Err(("pipeline".to_string(), "Mesa made no such program (no IDVS), ours does".to_string())),
            (Some(code), got) => verdict(got, &want, &code),
        };
        out.push((variant, v));
    }
    out
}

/// What [`run`] gives: the variants equal, the pipeline's refusals by
/// reason and the failures as (stage, variant, what).
type RunResult = (usize, BTreeMap<String, usize>, Vec<(String, String, String)>);

/// The verdicts of every pair of `names`, `read(name, ext)` reading their
/// files, on `threads` threads: (equal, refused by the pipeline with the
/// count of each reason, failures as (stage, variant, what)).
fn run(names: &[String], read: &(dyn Fn(&str, &str) -> Option<String> + Sync), threads: usize) -> RunResult {
    let next = core::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let k = next.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                let Some(n) = names.get(k) else { break };
                let v = pair(&|ext| read(n, ext));
                results.lock().unwrap().push((n.clone(), v));
            });
        }
    });
    let (mut equal, mut refused, mut fails) = (0, BTreeMap::new(), Vec::new());
    let mut all = results.into_inner().unwrap();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    for (n, vs) in all {
        for (variant, v) in vs {
            match v {
                Ok(None) => equal += 1,
                Ok(Some(why)) => {
                    if std::env::var_os("YAKOGL_BIFROST_COMPILE_SWEEP_LIST").is_some() {
                        std::println!("REFUSED {n}.{variant}: {why}");
                    }
                    *refused.entry(why).or_insert(0) += 1
                }
                Err((stage, what)) => fails.push((stage, format!("{n}.{variant}"), what)),
            }
        }
    }
    (equal, refused, fails)
}

/// Every arch-7 reference's variants compile to Mesa's three prints and
/// Mesa's bytes, or are refused by the arch-7 NIR pipeline; but the fragment
/// shader of [`MIXED_SLOT`], which is not Mesa's.
#[test]
fn the_bifrost_compile_on_the_arch_7_references() {
    let names = arch7_names(".fs.nir");
    let dir = arch7_dir();
    let read = |n: &str, ext: &str| match ext {
        "vert" | "frag" => Some(arch7_read(n, ext)),
        /* aliased attributes: declared from the .bind file */
        "vs.ssa.nir" => std::fs::read_to_string(format!("{dir}/{n}.{ext}")).ok().map(|t| declare_bound_of(n, t)),
        _ => std::fs::read_to_string(format!("{dir}/{n}.{ext}")).ok(),
    };
    let (equal, refused, mut fails) = run(&names, &read, 4);
    let mixed = format!("{MIXED_SLOT}.fs");
    assert!(fails.iter().any(|f| f.1 == mixed), "{mixed} is Mesa's");
    fails.retain(|f| f.1 != mixed);
    let refused: usize = refused.values().sum();
    std::eprintln!("{equal} equal, {refused} refused by the arch-7 NIR pipeline, {} not", fails.len());
    let list: Vec<String> = fails.iter().map(|(s, v, w)| format!("{v}: {s}: {w}")).collect();
    assert!(fails.is_empty(), "{} variants differ from Mesa's:\n{}", fails.len(), list.join("\n"));
    // a report-es2 build refuses the GLSL ES 3.00 pairs, so it has fewer
    #[cfg(not(feature = "report-es2"))]
    assert!(equal >= 130, "{equal} variants equal");
}

/// The same over `YAKOGL_BIFROST_COMPILE_SWEEP=<dir>` (the files of
/// tools/mali/testdata/v7's form for any number of pairs, the sources from
/// tools/mali/testdata): counts, then each failure cause by stage with its
/// count and first variant; `YAKOGL_BIFROST_COMPILE_SWEEP_LIST=1` lists
/// every failure. Fails on any failure.
#[test]
fn the_bifrost_compile_sweep() {
    let Ok(dir) = std::env::var("YAKOGL_BIFROST_COMPILE_SWEEP") else {
        std::eprintln!("YAKOGL_BIFROST_COMPILE_SWEEP not set: no sweep");
        return;
    };
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the sweep directory")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".fs.prera.bir").map(String::from))
        .collect();
    names.sort();
    let read = |n: &str, ext: &str| match ext {
        "vert" | "frag" => Some(arch7_read(n, ext)),
        /* aliased attributes: declared from the .bind file */
        "vs.ssa.nir" => std::fs::read_to_string(format!("{dir}/{n}.{ext}")).ok().map(|t| declare_bound_of(n, t)),
        _ => std::fs::read_to_string(format!("{dir}/{n}.{ext}")).ok(),
    };
    let threads = std::env::var("YAKOGL_BIFROST_COMPILE_SWEEP_THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(4);
    let (equal, refused, fails) = run(&names, &read, threads);
    // the count of each cause: its stage and text without the numbers
    let mut kinds: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    for (stage, v, what) in &fails {
        let key: String = what.chars().filter(|c| !c.is_ascii_digit()).take(140).collect();
        kinds.entry((stage.clone(), key)).or_insert((0, v.clone())).0 += 1;
    }
    let mut by_count: Vec<_> = kinds.into_iter().collect();
    by_count.sort_by_key(|k| core::cmp::Reverse(k.1 .0));
    for ((stage, k), (count, first)) in &by_count {
        std::println!("{count:6}  {stage}  {k}  (first: {first})");
    }
    if std::env::var_os("YAKOGL_BIFROST_COMPILE_SWEEP_LIST").is_some() {
        for (stage, v, what) in &fails {
            std::println!("FAIL {v}: {stage}: {what}");
        }
    }
    for (why, count) in &refused {
        std::println!("{count:6}  refused by the NIR pipeline: {why}");
    }
    std::println!(
        "{} pairs: {equal} variants equal, {} refused by the arch-7 NIR pipeline, {} not",
        names.len(),
        refused.values().sum::<usize>(),
        fails.len()
    );
    assert!(fails.is_empty(), "{} variants differ from Mesa's", fails.len());
}
