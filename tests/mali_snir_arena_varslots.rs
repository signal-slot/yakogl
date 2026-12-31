// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A variable a piece of the shader NIR translation lowered gives its place
//! in the shader's variable table to a variable made later (feature
//! `mali-shader-nir`, issue #11251, plan #630 item arena-var-slots).
//!
//! The translation inlines every call, and the walk lowers the variables of
//! a call `main` makes when the call is built (from_ir/user_calls.rs
//! `Tx::close_piece`, lower_vars_to_ssa.rs `lower_closed`). A variable so
//! lowered, of which the piece took every `deref_var` out, was named by
//! nothing, and kept its place in the table until the translation ended:
//! on dEQP-GLES2 `uniform_api.random.23`
//! (tools/mali/testdata/deqp_snir_scratch_r23.*) nine in ten of the walk's
//! variables. Its place now goes on a list (`give_slots`) from which the
//! next function temporary takes the lowest (`Shader::var_create`); the
//! places left without a variable go when the translation ends, and the
//! variables are in the order they were made in, as before
//! (`Shader::vars_to_creation_order`).
//!
//! - [`SLOTS`] bounds the places the variable table has when a stage's
//!   walk ends (`from_ir::VAR_SLOTS`), on the stage of
//!   `uniform_api.random.3` and of `.23` that makes thousands of
//!   variables. Each bound is what was measured with the change that set
//!   it plus a margin; it bounds what the table takes of the arena.
//! - The words do not change: each program is compiled once more with
//!   every variable left to the whole pass (`from_ir::REOPEN_ALL`), where
//!   no place is given away, and the two compiles' words are equal. So
//!   are those of made-up programs whose calls' places are taken again.
//! - A local the walk names after its variable gave its place away asks
//!   for the translation again without pieces, as a `deref_var` of a
//!   lowered variable does. The module's record of who names a local keeps
//!   every local named later out of its piece, so no program is known to
//!   do it: `from_ir::OWN_ALL` makes the walk take the record's locals as
//!   the call's own, and [`NAMED_LATER`] then names one after its call.
//!
//! Each program's run peak (`product::compile_program` in a 256 MiB arena)
//! and whether it compiles in the product's scratch are printed.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_varslots -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::{from_ir, product};

/// The programs, and the most places the variable table of each stage (the
/// vertex shader's, the fragment shader's) may have when its walk ends;
/// none for a figure that is printed alone.
const SLOTS: [(&str, [Option<usize>; 2]); 3] = [
    ("tools/mali/testdata/deqp_snir_scratch_r3", [Some(1_200), None]),
    ("tools/mali/testdata/deqp_snir_scratch_r23", [None, Some(1_150)]),
    ("tools/mali/testdata/deqp_snir_scratch_r79", [None, None]),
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

/// [`compiled`] with every variable left to the whole pass.
fn compiled_whole(vs: &str, fs: &str) -> Result<([Vec<u64>; 2], usize), String> {
    from_ir::REOPEN_ALL.store(true, Ordering::Relaxed);
    let whole = compiled(vs, fs, ARENA);
    from_ir::REOPEN_ALL.store(false, Ordering::Relaxed);
    whole
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The last walk of each stage (the vertex shader's, the fragment
/// shader's): the places its variable table had at the end, and the
/// variables it made.
fn slots() -> [[usize; 2]; 2] {
    [0, 1].map(|s| [0, 1].map(|k| from_ir::VAR_SLOTS[s][k].load(Ordering::Relaxed)))
}

/// One test at a time: each reads or switches what is the process's
/// (`from_ir::VAR_SLOTS`, `REOPENS`, `REOPEN_ALL`, `OWN_ALL`).
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The vertex shader of the made-up cases below.
const VS: &str = "attribute vec4 a_pos; varying mediump vec4 v; void main() { v = a_pos; gl_Position = a_pos; }";

/// Calls whose variables' places serve the variables made after them: a
/// later call's, `main`'s own, a loop's, a `?:`'s. The cases are made up.
const REUSED: [(&str, &str); 6] = [
    (
        "two calls, and main's locals after each",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { float t = 3.0; t += a; return t * 0.5; }
         void main() { float s = f(u); float r = f(v.x); float q = s * r; gl_FragColor = vec4(s, r, q, 1.0); }",
    ),
    (
        "a call in a loop's condition",
        "precision highp float; varying mediump vec4 v; uniform float u;
         bool h(float a) { float t = a * 2.0; return t > 0.5; }
         void main() { float s = 0.0; for (int i = 0; h(s) && i < 4; i++) { s += u; } gl_FragColor = vec4(s); }",
    ),
    (
        "a call in a loop's step, with a continue",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { float t = a * 2.0; return t + 0.5; }
         void main() {
             float s = 0.0;
             for (int i = 0; i < 4; s = f(s)) { i++; if (v.x > 0.5) continue; s += u; }
             gl_FragColor = vec4(s);
         }",
    ),
    (
        "calls on both sides of a select",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { float t = a * 2.0; return t + 0.5; }
         void main() { float s = v.x > 0.5 ? f(u) : f(v.y); gl_FragColor = vec4(s); }",
    ),
    (
        "a local array in a call made twice",
        "precision highp float; varying mediump vec4 v; uniform float u;
         float f(float a) { float t[2]; t[0] = a; t[1] = a * 2.0; return t[0] + t[1]; }
         void main() { gl_FragColor = vec4(f(u) + f(v.x)); }",
    ),
    (
        "calls in calls, and mediump values",
        "precision mediump float; varying mediump vec4 v; uniform float u;
         vec2 f(vec2 a, float k) { vec2 t = a * k; return t.yx; }
         float g(float a, float b) { vec2 t = f(vec2(a, b), a); vec2 w = f(t, b); return t.x * w.y; }
         void main() { float s = g(u, v.y); float r = g(s, v.x); gl_FragColor = vec4(f(v.zw, s), r, 1.0); }",
    ),
];

/// A global the call stores and `main` reads after it: the module says
/// `main` names it, and it waits for the whole pass. Taken as the call's
/// own (`from_ir::OWN_ALL`), it is lowered with the call's piece, gives
/// its place away, and is then named by `main`'s read.
const NAMED_LATER: &str = "precision highp float; varying mediump vec4 v; uniform float u;
     float g; float f(float a) { g = a; return a * 0.5; }
     void main() { f(u); float s = g; float t = s * v.x; gl_FragColor = vec4(s, g, t, 1.0); }";

/// The walk of `uniform_api.random.3` and `.23` ends on a variable table of
/// no more places than its bound, far fewer than the variables it made,
/// and the words are those of a compile that gives no place away.
#[test]
fn the_variable_table_has_no_more_places_than_its_bound() {
    let _one = alone();
    let mut over = Vec::new();
    for (name, bounds) in SLOTS {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        for stage in &from_ir::VAR_SLOTS {
            stage.iter().for_each(|x| x.store(0, Ordering::Relaxed));
        }
        let reopens = from_ir::REOPENS.load(Ordering::Relaxed);
        let (words, run) = compiled(&vs, &fs, ARENA).unwrap_or_else(|e| panic!("{name}: refused ({e})"));
        let pieces = slots();
        assert!(from_ir::REOPENS.load(Ordering::Relaxed) == reopens, "{name}: translated again without pieces");
        let (whole_words, whole_run) =
            compiled_whole(&vs, &fs).unwrap_or_else(|e| panic!("{name}, no pieces: refused ({e})"));
        let whole = slots();
        assert!(words == whole_words, "{name}: the words differ from those of the whole pass alone");
        let fits = match compiled(&vs, &fs, SCRATCH) {
            Ok((w, peak)) => {
                assert!(w == words, "{name}: other words in the product's scratch");
                format!("compiles, peak {peak} bytes")
            }
            Err(e) => format!("refused ({e})"),
        };
        println!("{name}: the run's peak {run} bytes (without pieces {whole_run}); in {SCRATCH} bytes: {fits}");
        for (((stage, [places, made]), [whole_places, whole_made]), bound) in
            ["vertex", "fragment"].iter().zip(pieces).zip(whole).zip(bounds)
        {
            println!("  {stage}: the walk made {made} variables in {places} places");
            assert!(made > 0, "{name} {stage}: the walk was not recorded");
            assert!(whole_places == whole_made, "{name} {stage}: a walk without pieces gives no place away");
            assert!(made == whole_made, "{name} {stage}: the walk made other variables than the one without pieces");
            if let Some(bound) = bound.filter(|&b| places > b) {
                over.push(format!("{name} {stage}: {places} places, more than the bound {bound}"));
            }
        }
    }
    assert!(over.is_empty(), "a variable table has more places than its bound:\n{}", over.join("\n"));
}

/// Variables made in the places of lowered ones compile to the words of a
/// walk that gives no place away, and each of the cases does take places
/// again.
#[test]
fn a_place_taken_again_changes_no_word() {
    let _one = alone();
    for (what, fs) in REUSED {
        let (words, _) = compiled(VS, fs, ARENA).unwrap_or_else(|e| panic!("{what}: refused ({e})"));
        let [_, [places, made]] = slots();
        assert!(places < made, "{what}: no place was taken again ({made} variables in {places} places)");
        let (whole_words, _) = compiled_whole(VS, fs).unwrap_or_else(|e| panic!("{what}, no pieces: refused ({e})"));
        assert!(words == whole_words, "{what}: the words differ from those of the whole pass alone");
    }
}

/// A local named after its variable gave its place away: the translation
/// is made again without pieces, and the program's words are those of the
/// whole pass alone. With the module's record in force the local is not
/// the piece's, and nothing is translated twice.
#[test]
fn a_local_named_after_its_place_went_is_translated_again() {
    let _one = alone();
    let reopens = || from_ir::REOPENS.load(Ordering::Relaxed);
    let before = reopens();
    let (words, _) = compiled(VS, NAMED_LATER, ARENA).unwrap_or_else(|e| panic!("refused ({e})"));
    assert!(reopens() == before, "the module's record keeps the global out of the call's piece");
    let (whole_words, _) = compiled_whole(VS, NAMED_LATER).unwrap_or_else(|e| panic!("no pieces: refused ({e})"));
    assert!(words == whole_words, "the words differ from those of the whole pass alone");

    from_ir::OWN_ALL.store(true, Ordering::Relaxed);
    let before = reopens();
    let own = compiled(VS, NAMED_LATER, ARENA);
    let again = reopens() - before;
    /* in the product's scratch too: the translation made again finds the
     * arena as the first one found it */
    let small = compiled(VS, NAMED_LATER, SCRATCH);
    from_ir::OWN_ALL.store(false, Ordering::Relaxed);
    let (own_words, _) = own.unwrap_or_else(|e| panic!("the global as the call's own: refused ({e})"));
    assert!(again > 0, "the global's place went with the call's piece, and main's read asks for the translation again");
    assert!(own_words == whole_words, "the translation made again gives other words");
    let (small_words, _) = small.unwrap_or_else(|e| panic!("in the product's scratch: refused ({e})"));
    assert!(small_words == whole_words, "other words in the product's scratch");
}
