// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The bytes the shader NIR translation's list of `const_temp` records
//! takes (feature `mali-shader-nir`, issue #11251, plan #630 item
//! arena-consts).
//!
//! glsl_to_nir reads each constant through a `const_temp` of its own, whose
//! initializer goes to the top of the function that reads it. The walk
//! keeps a record of each until that function ends, and drops a finished
//! call's (from_ir/user_calls.rs `Tx::drop_consts`): the list holds the
//! records of the calls that are open and of `main`, not of every call the
//! program makes.
//!
//! [`BYTES`] bounds the list's buffer (`Shader::const_records`) on
//! dEQP-GLES2 `uniform_api.random.3` and `.23`
//! (tools/mali/testdata/deqp_snir_scratch_r{3,23}.*). Each bound is the
//! size measured with the change that set it plus a small margin; that
//! commit's message names the sizes before and after. It is a bound on
//! memory, not a count. The figures of `.79`, the records left at each
//! walk's end, and each program's peaks in a 256 MiB arena (when each
//! stage's translation ends, and the run's) are printed.
//!
//! The words do not change: each of these programs, and each of [`NESTED`]
//! (constants on both sides of calls, in calls inside calls, in branches
//! and loops, and in globals' initializers), is compiled once more without
//! pieces (`from_ir::REOPEN_ALL`), and the two compiles' words are equal.
//! A record dropped too early is a constant without its initializer, in
//! both compiles alike: so where the translation of [`NESTED`] ends, every
//! `const_temp` is looked at, and the first thing that names it has to be
//! its initializer's store.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_consts -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::{from_ir, product, Shader};

/// The programs, and the most the list's buffer may take in a stage's
/// translation, in bytes: the vertex shader's, the fragment shader's; none
/// for a figure that is printed alone.
const BYTES: [(&str, [Option<usize>; 2]); 3] = [
    ("tools/mali/testdata/deqp_snir_scratch_r3", [Some(25_000), None]),
    ("tools/mali/testdata/deqp_snir_scratch_r23", [None, Some(12_500)]),
    ("tools/mali/testdata/deqp_snir_scratch_r79", [None, None]),
];

/// The arena's size: larger than the product's scratch, so that a run that
/// one cannot hold is measured too.
const ARENA: usize = 256 << 20;

/// The vertex shader of [`NESTED`].
const VS: &str = "attribute vec4 a_pos; varying mediump vec4 v; void main() { v = a_pos; gl_Position = a_pos; }";

/// Fragment shaders whose constants are read before, in, between and after
/// calls. The cases are made up.
const NESTED: [(&str, &str); 4] = [
    (
        "constants around calls inside calls",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { return a * 3.0 + 0.125; }
         float g(float a) { float t = a + 5.0; t = f(t * 7.0) - 11.0; return f(t) * 13.0; }
         void main() { float s = u * 17.0; s += g(s + 19.0) * 23.0; s -= f(v.x * 29.0);
             gl_FragColor = vec4(s, 31.0, s * 37.0, 1.0); }",
    ),
    (
        "calls in branches and a loop, and a return before the end",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { if (a > 0.5) return a * 3.0; return 5.0 - a; }
         float g(float a) { float t = 7.0; for (int i = 0; i < 3; i++) { t = f(t * a) + 11.0; } return t - 13.0; }
         void main() { float s = 17.0; if (v.x > 0.25) { s = g(u) * 19.0; } else { s = f(v.y + 23.0); }
             gl_FragColor = vec4(s * 29.0, f(s), 0.0, 1.0); }",
    ),
    (
        "globals' initializers, read by main and by calls",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float k = 3.0; vec3 w = vec3(5.0, 7.0, 11.0); mat2 m = mat2(13.0, 17.0, 19.0, 23.0);
         float f(float a) { k += 29.0; return a * k + w.y; }
         void main() { w.x = f(u + 31.0); vec2 p = m * v.xy; k = f(p.x) * 37.0;
             gl_FragColor = vec4(k, w.x, p.y, 41.0); }",
    ),
    (
        "a matrix and constant arguments",
        "precision highp float; varying mediump vec4 v; uniform float u;
         vec2 f(mat2 a, float b) { a[1] = vec2(3.0, b); return a * vec2(5.0, u); }
         float g(float a, float b) { mat2 t = mat2(a, 7.0, b, 11.0); return f(t, 13.0).x + 17.0; }
         void main() { gl_FragColor = vec4(g(19.0, v.x), g(v.y, 23.0) * 29.0, f(mat2(31.0), u)); }",
    ),
];

/// One test at a time: each reads the counters or switches
/// `from_ir::REOPEN_ALL`, which are the process's.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `f` with every translation made without pieces.
fn without_pieces<T>(f: impl FnOnce() -> T) -> T {
    from_ir::REOPEN_ALL.store(true, Ordering::Relaxed);
    let r = f();
    from_ir::REOPEN_ALL.store(false, Ordering::Relaxed);
    r
}

/// A program compiled: its words (the vertex shader's, the fragment
/// shader's) and its run's peak.
fn compiled(what: &str, vs: &str, fs: &str) -> ([Vec<u64>; 2], usize) {
    let mut buf = vec![0u8; ARENA];
    let a = Arena::new(&mut buf);
    let sources = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = product::compile_program(sources, &a).unwrap_or_else(|e| panic!("{what}: refused ({e:?})"));
    ([p.vs.code.to_vec(), p.fs.code.to_vec()], p.scratch_peak)
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_list_takes_no_more_than_its_bound() {
    let _one = alone();
    let mut over = Vec::new();
    for (name, bounds) in BYTES {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        Shader::const_records().iter().flatten().for_each(|x| x.store(0, Ordering::Relaxed));
        product::TRANSLATION_PEAK.iter().flatten().for_each(|x| x.store(0, Ordering::Relaxed));
        let (words, run) = compiled(name, &vs, &fs);
        let got = [0, 1].map(|s| [0, 1].map(|k| Shader::const_records()[s][k].load(Ordering::Relaxed)));
        let ends = [0, 1].map(|s| product::TRANSLATION_PEAK[s][0].load(Ordering::Relaxed));
        println!("{name}: the run's peak {run} bytes");
        for (((stage, [bytes, left]), end), bound) in ["vertex", "fragment"].iter().zip(got).zip(ends).zip(bounds) {
            println!(
                "  {stage}: {bytes} bytes of records, {left} left at the walk's end; \
                 the arena's peak {end} bytes at the translation's end"
            );
            assert!(bytes > 0, "{name} {stage}: the translation was not recorded");
            if let Some(bound) = bound.filter(|&b| bytes > b) {
                over.push(format!("{name} {stage}: {bytes} bytes, more than the bound {bound}"));
            }
        }
        let (whole, _) = without_pieces(|| compiled(name, &vs, &fs));
        assert!(words == whole, "{name}: the words differ from those of a compile without pieces");
    }
    assert!(over.is_empty(), "the list of constants takes more than its bound:\n{}", over.join("\n"));
}

/// The def a printed line makes (`%4` of `32  %4 = ...`).
fn def_of(line: &str) -> Option<&str> {
    line.split_once(" = ")?.0.split_whitespace().last()
}

/// Whether the printed shader `text` stores through the deref `d`, or, of
/// a matrix, through the deref of a column of it.
fn stored(text: &str, d: &str) -> bool {
    let whole = |d: &str| text.contains(&format!("@store_deref ({d},"));
    let of = format!("(*{d})");
    whole(d) || text.lines().filter(|l| l.contains(&of)).filter_map(def_of).any(whole)
}

#[test]
fn a_finished_call_s_constants_leave_no_read_without_its_store() {
    use yakogl::shaderc::online::codegen;
    use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
    let _one = alone();
    for (what, fs) in NESTED {
        let (words, _) = compiled(what, VS, fs);
        let (whole, _) = without_pieces(|| compiled(what, VS, fs));
        assert!(words == whole, "{what}: the words differ from those of a compile without pieces");
        let mut buf = vec![0u8; 16 << 20];
        let a = Arena::new(&mut buf);
        let vm = codegen::lower_source_nir(SHC_STAGE_VERTEX, VS.as_bytes(), &[], &a).expect("the vertex stage").module;
        let fm =
            codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], &a).expect("the fragment stage").module;
        let mut sh = without_pieces(|| from_ir::shader_of(&fm, Some(&vm), &|_| false, &a))
            .unwrap_or_else(|e| panic!("{what}: translation: {e:?}"));
        let text = yakogl::shaderc::online::mali::snir::parse::printed(&mut sh);
        let temps: Vec<&str> = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("decl_var ")?.split_whitespace().last())
            .filter(|n| n.split('#').next() == Some("const_temp"))
            .collect();
        assert!(!temps.is_empty(), "{what}: no constant:\n{text}");
        for name in temps {
            /* its first deref is its initializer's */
            let named = format!("deref_var &{name} ");
            let first = text.lines().find(|l| l.contains(&named)).and_then(def_of);
            let first = first.unwrap_or_else(|| panic!("{what}: {name} is never named:\n{text}"));
            assert!(stored(&text, first), "{what}: {name} has no initializer:\n{text}");
        }
    }
}
