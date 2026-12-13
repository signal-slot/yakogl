// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Every shader in `tools/shaders/` through the online compiler of this
//! build's GPU: each compiles, or is refused by design (desktop GLSL in every
//! build; GLSL ES 3.00 in a build that reports ES 2.0).
//!
//! `tools/shaders/` is the corpus the offline tables were built from: gl_test,
//! the Slint and FemtoVG samples and our own test sources. The online compiler is the
//! product path, so a source here that it refuses is a shader an application
//! hands us and gets back as a compile error. Run it per GPU with the output
//! visible:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test online_corpus -- --nocapture
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test online_corpus -- --nocapture
//! ```
#![cfg(all(feature = "shaderc-online", any(feature = "gpu-powervr", feature = "gpu-vivante")))]
use core::ffi::c_char;
use std::path::{Path, PathBuf};
use yakogl::shaderc::online::pp;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("tools/shaders is readable") {
        let p = e.expect("a directory entry").path();
        if p.is_dir() {
            sources(&p, out);
        } else if matches!(p.extension().and_then(|x| x.to_str()), Some("vert" | "frag")) {
            out.push(p);
        }
    }
}

fn compile(stage: u32, src: &str) -> Result<(), String> {
    yakogl::shaderc::online::backend::forget_compiled();
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let text = format!("{src}\0");
    let compile = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, text.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(())
    } else {
        Err(log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect())
    }
}

/// This build's GPU, as the summary line names it.
const GPU: &str = if cfg!(feature = "gpu-powervr") { "powervr" } else { "gc7000" };

/// The refusal a source gets by design, from its `#version` line: desktop
/// GLSL (a version without `es` that is not 100) in every build, GLSL ES
/// 3.00 in a build that reports ES 2.0; `None` for a source that compiles.
fn refused_by_design(src: &str) -> Option<&'static str> {
    let v = src.lines().map(str::trim).find(|l| l.starts_with("#version"))?;
    let words: Vec<&str> = v.split_whitespace().skip(1).collect();
    match words.as_slice() {
        ["100"] => None,
        ["300", "es"] if cfg!(feature = "report-es2") => Some(pp::ES300_IN_ES2),
        [_, "es"] => None,
        _ => Some(pp::DESKTOP_GLSL),
    }
}

#[test]
fn every_corpus_source_compiles_online_or_is_refused_by_design() {
    /* One source from outside the corpus instead, named by
     * `ONLINE_CORPUS_FILE` (a shader a board refused, say): compiled alone
     * and the result printed. Here rather than a second #[test], because
     * this binary resets the compiler's keep arena (`tools/source_rules.py`). */
    if let Some(p) = std::env::var_os("ONLINE_CORPUS_FILE") {
        let p = PathBuf::from(p);
        let stage = if p.extension().is_some_and(|x| x == "vert") { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
        let text = std::fs::read_to_string(&p).expect("ONLINE_CORPUS_FILE is readable");
        match compile(stage, &text) {
            Ok(()) => println!("{}: compiled", p.display()),
            Err(msg) => println!("{}: refused: {msg}", p.display()),
        }
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/shaders");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    let mut bad = Vec::new();
    let mut n_refused = 0usize;
    for p in &files {
        let rel = p.strip_prefix(&root).expect("under the root").to_string_lossy().into_owned();
        let stage = if rel.ends_with(".vert") { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
        let text = std::fs::read_to_string(p).expect("a UTF-8 source");
        let got = compile(stage, &text);
        if let Err(msg) = &got {
            /* one line per source: the log's lines joined */
            println!("{rel}: {}", msg.trim_end().replace('\n', " / "));
            n_refused += 1;
        }
        match (refused_by_design(&text), got) {
            (None, Ok(())) => {}
            (Some(class), Err(msg)) if msg.contains(class) => {}
            (None, Err(msg)) => bad.push(format!("{rel}: refused: {}", msg.trim_end())),
            (Some(class), Ok(())) => bad.push(format!("{rel}: compiled; want the refusal `{class}`")),
            (Some(class), Err(msg)) => bad.push(format!("{rel}: refused, but not as `{class}`: {}", msg.trim_end())),
        }
    }
    println!("{GPU}: {} sources, {} compiled, {n_refused} refused", files.len(), files.len() - n_refused);
    /* The population first: an empty walk would make "nothing refused" true. */
    assert!(
        files.len() >= 325,
        "tools/shaders holds at least 325 .vert/.frag sources (a floor: the tree grows); got {}",
        files.len()
    );
    assert!(bad.is_empty(), "the online compiler's verdicts against the design:\n{}", bad.join("\n"));
}
