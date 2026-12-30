// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the scratch arena holds when the shader NIR translation of a stage
//! ends, with each call's variables taken to SSA as the call is built
//! (feature `mali-shader-nir`, issue #11251, plan #630 item arena-ssa).
//!
//! The translation inlines every call, and each inlined call's parameter
//! copies, locals and temporaries were derefs, loads and stores in the
//! shader's tables until `nir_lower_vars_to_ssa` ran on the whole shader:
//! on dEQP-GLES2 `uniform_api.random.3`, `.23` and `.79`
//! (tools/mali/testdata/deqp_snir_scratch_r{3,23,79}.*) most of what the
//! translation's deepest point held. The walk now lowers the variables of a
//! call `main` makes when the call is built (from_ir/user_calls.rs
//! `Tx::close_piece`, lower_vars_to_ssa.rs `lower_closed`), and what is
//! made next takes the entries of their loads and stores.
//!
//! A call `main` makes is one piece from its parameters' stores to the
//! store of its `<name>_retval` (plan #630 item arena-outer): its
//! parameters and its `return_tmp` go with it, and `<name>_retval`, which
//! the call's reader reads later, waits for the whole pass. [`CALLS`] are
//! calls of each kind, looked at where the translation ends and compiled
//! both ways.
//!
//! [`PEAK`] bounds the arena's peak when a stage's translation ends
//! (`product::TRANSLATION_PEAK`: of the run so far, so the vertex shader's
//! is its own and the fragment shader's the larger of the two) on the three
//! programs. Each bound is the size measured with the change that set it
//! plus a small margin; that commit's message names the sizes before and
//! after. It is a bound on memory, not a count. The peaks when the
//! translation is packed and at the `ssa` point, each program's run peak
//! (`product::compile_program` in a 256 MiB arena) and whether the program
//! compiles in the product's scratch are printed.
//!
//! The words do not change: every program here, and two ordinary ones, is
//! compiled once more with every variable left to the whole pass (the way
//! a translation takes when it names a variable again that a piece lowered,
//! `from_ir::REOPEN_ALL`), and the two compiles' words are equal.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_ssa -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::{from_ir, product};

/// The programs, and the most the arena may have held when a stage's
/// translation ends, in bytes: the vertex shader's, the fragment shader's;
/// none for a figure that is printed alone.
const PEAK: [(&str, [Option<usize>; 2]); 5] = [
    ("tools/mali/testdata/deqp_snir_scratch_r3", [Some(6_220_000), None]),
    ("tools/mali/testdata/deqp_snir_scratch_r23", [None, Some(6_730_000)]),
    ("tools/mali/testdata/deqp_snir_scratch_r79", [Some(3_720_000), Some(4_130_000)]),
    ("tools/mali/testdata/deqp_snir_scratch_r24", [None, None]),
    ("tools/mali/testdata/deqp_glsv_phong", [None, None]),
];

/// The arena's size: larger than the product's scratch, so that a run that
/// one cannot hold is measured too.
const ARENA: usize = 256 << 20;

/// The product's scratch (`store::SCRATCH_BYTES` of the Mali boards).
const SCRATCH: usize = 4 << 20;

/// A program compiled in an arena of `bytes`: its words (the vertex
/// shader's, the fragment shader's) and its run's peak, or where the path
/// stops.
fn compiled(vs: &str, fs: &str, bytes: usize) -> Result<([Vec<u64>; 2], usize), String> {
    let mut buf = vec![0u8; bytes];
    let a = Arena::new(&mut buf);
    product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a)
        .map(|p| ([p.vs.code.to_vec(), p.fs.code.to_vec()], p.scratch_peak))
        .map_err(|e| format!("{e:?}"))
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// One test at a time: each reads the product's counters or switches
/// `from_ir::REOPEN_ALL`, which are the process's.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The vertex shader of the made-up cases below.
const VS: &str = "attribute vec4 a_pos; varying mediump vec4 v; void main() { v = a_pos; gl_Position = a_pos; }";

/// Calls `main` makes, of every kind of variable a call has of its own
/// (user_calls.rs: a `param` for each parameter, `return_tmp`,
/// `<name>_retval`). The cases are made up.
const CALLS: [(&str, &str); 12] = [
    (
        "a value read once",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a, vec3 b) { return a * b.x + b.z; }
         void main() { gl_FragColor = vec4(f(u, v.xyz)); }",
    ),
    (
        "a mediump value",
        "precision mediump float; varying mediump vec4 v; uniform float u;
         vec2 f(vec2 a, float k) { vec2 t = a * k; return t.yx; }
         void main() { gl_FragColor = vec4(f(v.xy, u), f(v.zw, 2.0)); }",
    ),
    (
        "two reads of two calls in one expression",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { return a * a; }
         void main() { float s = f(u) + f(v.x); gl_FragColor = vec4(s, f(s), s, 1.0); }",
    ),
    (
        "a call as a call's argument",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { return a + 1.0; }
         float g(float a, float b) { return a * b; }
         void main() { gl_FragColor = vec4(g(f(u), f(f(v.y)))); }",
    ),
    (
        "a call in a call's body",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { return a + 1.0; }
         float g(float a, float b) { float t = f(a); return t * f(b); }
         void main() { gl_FragColor = vec4(g(u, v.y)); }",
    ),
    (
        "a return before the end",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { if (a > 0.5) return a; return 1.0 - a; }
         void main() { gl_FragColor = vec4(f(u), f(v.x), 0.0, 1.0); }",
    ),
    (
        "out and inout parameters",
        "precision highp float; varying mediump vec4 v; uniform float u;
         void f(in float a, out float b, inout float c) { b = a * 2.0; c += a; }
         void main() { float x; float y = v.x; f(u, x, y); gl_FragColor = vec4(x, y, 0.0, 1.0); }",
    ),
    (
        "a value and an out parameter",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a, out vec2 b) { b = vec2(a, 1.0 - a); return a * 3.0; }
         void main() { vec2 p; float r = f(u, p); gl_FragColor = vec4(p, r, v.x); }",
    ),
    (
        "a parameter the body assigns",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { a = a * 2.0; a += 1.0; return a; }
         void main() { gl_FragColor = vec4(f(u) * f(v.x)); }",
    ),
    (
        "calls in a loop and in a branch",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a, float b) { return a * b + 0.25; }
         void main() {
             float s = 0.0;
             for (int i = 0; i < 3; i++) { s += f(s, u); }
             if (v.x > 0.5) { s = f(s, v.y); } else { s = f(v.z, s); }
             gl_FragColor = vec4(s);
         }",
    ),
    (
        "a call as a condition, and one whose value nothing reads",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float g; float f(float a) { g = a; return a * 0.5; }
         bool h(float a) { return a > 0.5; }
         void main() { f(u); float s = g; if (h(v.x)) { s += f(v.y); } gl_FragColor = vec4(s, g, 0.0, 1.0); }",
    ),
    (
        "no parameter and no value",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float g; void f() { g = u * v.x; }
         void main() { f(); gl_FragColor = vec4(g); }",
    ),
];

/// The fragment shader `fs` at the translation's end, printed.
fn translated(fs: &str) -> String {
    use yakogl::shaderc::online::codegen;
    use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
    let mut buf = vec![0u8; 16 << 20];
    let a = Arena::new(&mut buf);
    let vm = codegen::lower_source_nir(SHC_STAGE_VERTEX, VS.as_bytes(), &[], &a).expect("the vertex stage").module;
    let fm = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], &a).expect("the fragment stage").module;
    let mut sh = from_ir::shader_of(&fm, Some(&vm), &|_| false, &a).unwrap_or_else(|e| panic!("translation: {e:?}"));
    yakogl::shaderc::online::mali::snir::parse::printed(&mut sh)
}

/// The outermost call's own variables go to SSA with its piece: where the
/// translation ends, no `param` and no `return_tmp` of a call `main`
/// makes is named any more (their loads are `mov`s), while the call's
/// `<name>_retval`, which its reader reads after the call, still is.
#[test]
fn a_call_s_parameters_and_return_tmp_go_with_its_piece() {
    let _one = alone();
    for (what, fs) in [CALLS[0], CALLS[2], CALLS[3], CALLS[4]] {
        let text = translated(fs);
        for gone in ["deref_var &param ", "deref_var &return_tmp "] {
            assert!(!text.contains(gone), "{what}: {gone}is still named:\n{text}");
        }
        assert!(text.contains("deref_var &retval"), "{what}: <name>_retval waits for the whole pass:\n{text}");
        /* every variable left to the whole pass: they are all there */
        from_ir::REOPEN_ALL.store(true, Ordering::Relaxed);
        let whole = translated(fs);
        from_ir::REOPEN_ALL.store(false, Ordering::Relaxed);
        for left in ["deref_var &param ", "deref_var &return_tmp "] {
            assert!(whole.contains(left), "{what}: {left}is the call's:\n{whole}");
        }
    }
}

/// A call's variables lowered with its piece and by the whole pass alone
/// give the same words, whatever the call has: `return_tmp` is read by
/// the store of `<name>_retval` before it goes (a piece that lowered it
/// at the body's end, while that read was to come, made other shaders),
/// and a variable that waits (`<name>_retval`, a `return_tmp` two returns
/// store, an argument of `out`) is the whole pass's.
#[test]
fn calls_compile_to_the_words_of_the_whole_pass_alone() {
    let _one = alone();
    for (what, fs) in CALLS {
        let (words, _) = compiled(VS, fs, ARENA).unwrap_or_else(|e| panic!("{what}: refused ({e})"));
        from_ir::REOPEN_ALL.store(true, Ordering::Relaxed);
        let whole = compiled(VS, fs, ARENA);
        from_ir::REOPEN_ALL.store(false, Ordering::Relaxed);
        let (whole_words, _) = whole.unwrap_or_else(|e| panic!("{what}, no pieces: refused ({e})"));
        assert!(words == whole_words, "{what}: the words differ from those of the whole pass alone");
    }
}

#[test]
fn a_translation_ends_on_no_more_than_its_bound() {
    let _one = alone();
    let mut over = Vec::new();
    for (name, bounds) in PEAK {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        for stage in &product::TRANSLATION_PEAK {
            stage.iter().for_each(|x| x.store(0, Ordering::Relaxed));
        }
        let (words, run) = compiled(&vs, &fs, ARENA).unwrap_or_else(|e| panic!("{name}: refused ({e})"));
        let peaks = [0, 1].map(|s| [0, 1, 2].map(|k| product::TRANSLATION_PEAK[s][k].load(Ordering::Relaxed)));
        /* every variable left to the whole pass: the same words */
        from_ir::REOPEN_ALL.store(true, Ordering::Relaxed);
        let whole = compiled(&vs, &fs, ARENA);
        from_ir::REOPEN_ALL.store(false, Ordering::Relaxed);
        let (whole_words, _) = whole.unwrap_or_else(|e| panic!("{name}, no pieces: refused ({e})"));
        assert!(words == whole_words, "{name}: the words differ from those of the whole pass alone");
        let fits = match compiled(&vs, &fs, SCRATCH) {
            Ok((w, peak)) => {
                assert!(w == words, "{name}: other words in the product's scratch");
                format!("compiles, peak {peak} bytes")
            }
            Err(e) => format!("refused ({e})"),
        };
        println!("{name}: the run's peak {run} bytes; in {SCRATCH} bytes: {fits}");
        for ((stage, got), bound) in ["vertex", "fragment"].iter().zip(peaks).zip(bounds) {
            let [translated, packed, ssa] = got;
            println!("  {stage}: the arena's peak {translated} bytes at the translation's end, {packed} packed, {ssa} at the ssa point");
            assert!(translated > 0, "{name} {stage}: the translation was not recorded");
            if let Some(bound) = bound.filter(|&b| translated > b) {
                over.push(format!("{name} {stage}: {translated} bytes, more than the bound {bound}"));
            }
        }
    }
    assert!(over.is_empty(), "a translation ends on more than its bound:\n{}", over.join("\n"));
}
