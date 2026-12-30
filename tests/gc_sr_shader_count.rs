// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 shadow's and refract's eight application shaders, and the
//! one-statement shaders that isolate the causes of their length, through the
//! GC7000 online compiler: the instruction and temporary counts held under a
//! ceiling (`docs/notes/gc-shadow-refract-shaders.md`). Mesa etnaviv's
//! `etna_shc` counts for the GC7000UL are the comments; they are the target,
//! not a bound. The ceilings hold what the note's "The patch" (a copy fold and
//! a scalar lane merge, `src/shaderc/online/vivante/peephole.rs`), rank 3 of
//! `docs/notes/gc-compiler-ranks-3-5.md` (a `mul` read once by an `add` is a
//! `mad`, `select.rs` `fuse_mul_add`), rank 2's rest of
//! `docs/notes/gc-terrain-shaders-rest.md` and `x - a*b` as one `mad` through
//! the negating copy between (`fuse_mul_add`) bought: a change that makes a
//! shader longer fails, one that makes it shorter passes and may lower the
//! ceiling. No total is kept: the run prints it.
//!
//! The four fragment programs are also held against W6's fallback rule,
//! `yakogl::vivante::tiled_rt::long_program` at `LONG_PROGRAM_INSTRS` (64):
//! the verdicts below come from the entries of `GLMARK2` (always) and from
//! the compiled `usc_dw` (with the corpus). None of the four is long.
//!
//! The glmark2 texts are GPL-3.0 and never committed: they are read from the
//! host harness's corpus (`GLMARK2_CORPUS`, by default
//! `build/glmark2-host/shaders`, which `tools/hostharness/glmark2/run.sh
//! "$GLMARK2_SRC"` writes), found by the text's hash whatever scene first
//! compiled it. The test that reads it is
//! `#[ignore]`d; run with `--include-ignored` it fails where the corpus or one
//! of its files is missing. The micro-shaders are this repository's own and
//! always run.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_sr_shader_count -- --include-ignored --nocapture
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
use core::ffi::c_char;
use std::path::Path;
use std::sync::Mutex;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use yakogl::vivante::tiled_rt::{long_program, LONG_PROGRAM_INSTRS};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// Instructions and temporaries of one compile.
fn count(stage: u32, src: &str) -> (u32, u32) {
    let (usc_dw, t) = compile(stage, src);
    (usc_dw / 4, t)
}

/// The shader code's dwords (`usc_dw`, four an instruction) and temporaries of one compile.
fn compile(stage: u32, src: &str) -> (u32, u32) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    (sh.usc_dw, sh.temps.into())
}

/// (text hash, stage, ceilings of ours: instructions and temps, etna_shc's in the comment)
const GLMARK2: [(&str, &str, u32, u32); 8] = [
    ("37f46ae8961221f2", "vert", 4, 3),   // depth vertex; etna 4, 3
    ("928e172a68b7f175", "frag", 2, 3),   // depth fragment; etna 2, 2
    ("b9d18073e5979540", "vert", 9, 4),   // ground vertex; etna 7, 4
    ("cf4bf899d84af04d", "frag", 12, 5),  // ground fragment; etna 11, 4
    ("6964fcf6aaac9739", "vert", 17, 5),  // horse vertex; etna 14, 4
    ("474800a67afed087", "frag", 1, 2),   // horse fragment; etna 1, 2
    ("7215f4f5052a383c", "vert", 19, 5),  // refract vertex; etna 19, 5
    ("3fae89c9ab969ea3", "frag", 51, 10), // refract fragment; etna 48, 6
];

/// (fragment text hash, the program, `long_program`'s verdict at
/// `LONG_PROGRAM_INSTRS`): the four fragment programs of `GLMARK2` and W6's
/// fallback rule over them.
const FRAGMENT_LONG: [(&str, &str, bool); 4] = [
    ("3fae89c9ab969ea3", "refract", false),
    ("cf4bf899d84af04d", "ground", false),
    ("928e172a68b7f175", "depth", false),
    ("474800a67afed087", "horse", false),
];

/// `FRAGMENT_LONG` agrees with `long_program` at `LONG_PROGRAM_INSTRS` on the
/// instructions `GLMARK2` gives each; needs no corpus.
fn pinned_fragments_against_long_program(wrong: &mut Vec<String>) {
    assert_eq!(LONG_PROGRAM_INSTRS, 64, "the threshold this file's verdicts were written for");
    for (hash, name, long) in FRAGMENT_LONG {
        let instrs = GLMARK2.iter().find(|p| p.0 == hash && p.1 == "frag").map(|p| p.2).expect("a GLMARK2 entry");
        let got = long_program(instrs * 4, LONG_PROGRAM_INSTRS);
        println!("gc7000 {name} fragment: {instrs} instructions, long_program at {LONG_PROGRAM_INSTRS}: {got}");
        if got != long {
            wrong.push(format!("{name} fragment: long_program({instrs} instructions) is {got}, pinned {long}"));
        }
    }
}

const HEAD: &str = "precision mediump float;\nvarying vec4 a;\nvarying vec4 b;\n";

/// The note's micro-shaders (fragment stage unless named), the instruction
/// ceilings ours.
fn micro() -> Vec<(&'static str, u32, String, u32)> {
    let fs = |body: &str| format!("{HEAD}void main() {{ {body} }}\n");
    vec![
        // m1: etna 2 (one rcp, one mul)
        ("m1", SHC_STAGE_FRAGMENT, fs("gl_FragColor = a / a.w;"), 2),
        // m1b: etna 3
        ("m1b", SHC_STAGE_FRAGMENT, fs("gl_FragColor = vec4(a.xyz / a.w, 1.0);"), 3),
        // m13: etna 3 (mad)
        ("m13", SHC_STAGE_FRAGMENT, fs("vec3 t = a.xyz * b.x + b.xyz; gl_FragColor = vec4(t * 0.5 + 0.5, 1.0);"), 3),
        // m9: etna 7; rank 4 folds `L.xyz / L.w` to a constant
        (
            "m9",
            SHC_STAGE_FRAGMENT,
            fs("const vec4 L = vec4(1.0, 2.0, 3.0, 2.0); gl_FragColor = vec4(normalize(a.xyz / a.w - L.xyz / L.w), 1.0);"),
            6,
        ),
        // m5: etna 10; rank 4 folds `1.0 - eta * eta`
        ("m5", SHC_STAGE_FRAGMENT, fs("gl_FragColor = vec4(refract(a.xyz, b.xyz, 1.2), 1.0);"), 12),
        // m8: etna 4
        ("m8", SHC_STAGE_FRAGMENT, fs("float k = dot(a.xyz, b.xyz); gl_FragColor = vec4(vec3(sqrt(1.0 - k * k)), 1.0);"), 4),
        // m4 (vertex): etna 4; rank 4c reads the `1.0` lane as the constant
        (
            "m4",
            SHC_STAGE_VERTEX,
            "attribute vec3 position;\nuniform mat4 M;\nvoid main() { gl_Position = M * vec4(position, 1.0); }\n".into(),
            4,
        ),
        // the difference of two varyings: one add with a negated source, no
        // `mov t, -b` (the patch)
        ("neg", SHC_STAGE_FRAGMENT, fs("gl_FragColor = a - b;"), 1),
    ]
}

#[test]
fn shadow_and_refract_shaders_count() {
    let mut wrong = Vec::new();
    pinned_fragments_against_long_program(&mut wrong);
    for (name, stage, src, want) in micro() {
        let (n, t) = count(stage, &src);
        println!("gc7000 micro {name}: {n} instructions, {t} temps (ceiling {want})");
        if n > want {
            wrong.push(format!("{name}: {n} instructions, ceiling {want}"));
        }
    }

    assert!(wrong.is_empty(), "a shader grew past its ceiling, or a long-program verdict moved:\n{}", wrong.join("\n"));
}

#[test]
#[ignore = "needs the glmark2 corpus: tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", then --include-ignored"]
fn glmark2_shadow_and_refract_shaders_count() {
    let mut wrong = Vec::new();
    let dir = match std::env::var_os("GLMARK2_CORPUS") {
        Some(d) => std::path::PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("build/glmark2-host/shaders"),
    };
    let files: Vec<String> = std::fs::read_dir(&dir)
        .map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    assert!(
        !files.is_empty(),
        "no glmark2 corpus at {}: run tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", or name the corpus with GLMARK2_CORPUS",
        dir.display()
    );
    let mut total = 0;
    for (hash, ext, want_n, want_t) in GLMARK2 {
        let suffix = format!("-{hash}.{ext}.glsl");
        let f =
            files.iter().find(|f| f.ends_with(&suffix)).unwrap_or_else(|| panic!("{} has no *{suffix}", dir.display()));
        let src = std::fs::read_to_string(dir.join(f)).expect("a shader file");
        let stage = if ext == "vert" { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
        let (usc_dw, t) = compile(stage, &src);
        let n = usc_dw / 4;
        println!("gc7000 {f}: {n} instructions, {t} temps (ceilings {want_n}, {want_t})");
        if n > want_n || t > want_t {
            wrong.push(format!("{f}: {n} instructions {t} temps, ceilings {want_n} {want_t}"));
        }
        if let Some((_, name, long)) = FRAGMENT_LONG.iter().find(|l| l.0 == hash) {
            let got = long_program(usc_dw, LONG_PROGRAM_INSTRS);
            println!("gc7000 {name} fragment: usc_dw {usc_dw}, long_program at {LONG_PROGRAM_INSTRS}: {got}");
            if got != *long {
                wrong.push(format!("{f}: long_program(usc_dw {usc_dw}) is {got}, pinned {long}"));
            }
        }
        total += n;
    }
    println!("gc7000 shadow and refract: {total} instructions in the eight (etna_shc 105)");
    assert!(wrong.is_empty(), "a shader grew past its ceiling, or a long-program verdict moved:\n{}", wrong.join("\n"));
}
