// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas fs 1aca (the lit lamp, scene 20) compiles and links with
//! its vertex shader 51b2 on the Mali (plan #508 ideas-1aca-finish;
//! docs/notes/mali-fragcolor-lane.md section 7).
//!
//! Its causes were lowered one by one: the colour lane of the early-return
//! chain (lane-ideas-land), the aligned-pair test on a loop constant
//! (ideas-1aca-mates), the specular `pow` pair (ideas-1aca-specular) and a
//! pair graph wider than 255 nodes (pair-graph-u16). Nothing refuses it
//! after them: this test keeps it so.
//!
//! - gm2_ideas_3 (1aca's body as a reference text) and gm2_ideaslane_5 (the
//!   same without the struct array) go through glCompileShader and
//!   glLinkProgram's steps ([`mali_ref::compile_pair`]). They are not
//!   byte-equal to Mesa yet: the words after the colour's specular sums are
//!   in another order (the note's section 7); the difference is printed,
//!   not pinned.
//! - The glmark2 corpus' own 51b2 and 1aca texts, when the corpus is there
//!   (`GLMARK2_CORPUS`, or `build/glmark2-host/shaders` made by
//!   `tools/hostharness/glmark2/run.sh "$GLMARK2_SRC"`; GPL-3.0 text, never
//!   committed). The test that reads them is
//!   `#[ignore]`d and fails when run without them.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_finish -- --include-ignored --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// 1aca's reference texts compile and link; their words are printed
/// against Mesa's.
#[test]
fn ideas_1aca_references_compile_and_link() {
    for name in ["gm2_ideas_3", "gm2_ideaslane_5"] {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        match mali_ref::differences_but_cap(&r, &pair).first() {
            None => println!("{name}: byte-equal to Mesa"),
            Some(d) => println!("{name}: links, not byte-equal to Mesa: {d}"),
        }
    }
}

/// The corpus file of `stage` (`vert` or `frag`) whose hash starts `hash`.
fn corpus_file(dir: &std::path::Path, index: &str, stage: &str, hash: &str) -> String {
    let prefix = format!("ideas-{hash}");
    let of: Vec<&str> = index
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once(": ").map(|(f, _)| f))
        .filter(|f| f.starts_with(&prefix) && f.contains(&format!(".{stage}.")))
        .collect();
    assert_eq!(of.len(), 1, "one {stage} file {prefix}* in index.txt: {of:?}");
    std::fs::read_to_string(dir.join(of[0])).expect("a corpus shader file")
}

/// glmark2's own program 51b2+1aca compiles and links.
#[test]
#[ignore = "needs the glmark2 corpus: tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", then --include-ignored"]
fn ideas_1aca_links_with_its_vertex_shader() {
    let dir = match std::env::var_os("GLMARK2_CORPUS") {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("build/glmark2-host/shaders"),
    };
    let index = std::fs::read_to_string(dir.join("index.txt")).unwrap_or_else(|e| {
        panic!(
            "no glmark2 corpus at {} (index.txt: {e}): run tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", \
             or name the corpus with GLMARK2_CORPUS",
            dir.display()
        )
    });
    let vs = corpus_file(&dir, &index, "vert", "51b2");
    let fs = corpus_file(&dir, &index, "frag", "1aca");
    if let Err(e) = mali_ref::compile_pair(&vs, &fs) {
        panic!("ideas 51b2+1aca: refused: {e}");
    }
}
