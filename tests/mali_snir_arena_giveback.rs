// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arena the shader NIR translation holds when its walk starts
//! (feature `mali-shader-nir`, issue #11251, plan #630 item
//! arena-giveback).
//!
//! The walk is the translation's deepest point: the shader's tables grow
//! on top of all that is still allocated then. The analyses ahead of it
//! give their work tables back when they return, and from_ir/mod.rs
//! `translate` gives back the rewritten module's nodes and the constant
//! values once nothing reads them. [`HELD`] bounds what is left
//! (`from_ir::WALK_HELD`, less what lay in the arena before the
//! translation) on the vertex shader of dEQP-GLES2 `uniform_api.random.3`
//! and the fragment shader of `.23`
//! (tools/mali/testdata/deqp_snir_scratch_r{3,23}.*). Each bound is the
//! size measured with the change that set it plus a small margin; that
//! commit's message names the sizes before and after. It is a bound on
//! memory, not a count. The figures of `.79`, and each program's run peak
//! (`product::compile_program` in a 256 MiB arena), are printed.
//!
//! The nodes stay where the walk reads them (from_ir/mod.rs
//! `walk_reads_nodes`): for a write at a run-time index and for a copy of a
//! structure GLSL grafts. The second test translates one of each in a
//! module the translation rewrote.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_giveback -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use std::sync::Mutex;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ast::Precision;
use yakogl::shaderc::online::mali::snir::{from_ir, product};
use yakogl::shaderc::online::nir::VarId;
use yakogl::shaderc::online::{codegen, reflect, sema};
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The programs, and the most the translation of a stage may hold when its
/// walk starts, in bytes: the vertex shader's, the fragment shader's; none
/// for a figure that is printed alone.
const HELD: [(&str, [Option<usize>; 2]); 3] = [
    ("deqp_snir_scratch_r3", [Some(1_240_000), None]),
    ("deqp_snir_scratch_r23", [None, Some(1_530_000)]),
    ("deqp_snir_scratch_r79", [None, None]),
];

/// The arena's size: larger than the product's scratch, so that a run that
/// one cannot hold is measured too.
const ARENA: usize = 256 << 20;

/// Held by each test: `from_ir::WALK_HELD` is the last translation's.
static ONE: Mutex<()> = Mutex::new(());

/// The mediump and lowp uniforms of a stage (snir/product.rs `Fp16`).
fn fp16_names(stage: sema::Stage, src: &str) -> Vec<String> {
    let mut buf = vec![0u8; 16 << 20];
    let a = Arena::new(&mut buf);
    let src = a.alloc_str(src).unwrap();
    let d = reflect::interface(&a, stage, src).unwrap_or_else(|_| panic!("the interface of a stage"));
    d.uniforms
        .iter()
        .filter(|u| matches!(u.precision, Precision::Medium | Precision::Low))
        .map(|u| u.name.to_string())
        .collect()
}

/// What each stage of the pair holds when its walk starts: the vertex
/// shader's, the fragment shader's. [`ONE`] is held, so nothing else
/// translates meanwhile.
fn held(vs: &str, fs: &str) -> [usize; 2] {
    let mut buf = vec![0u8; ARENA];
    let a = Arena::new(&mut buf);
    let vm = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], &a).expect("the vertex stage").module;
    let fm = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], &a).expect("the fragment stage").module;
    let (vn, fnames) = (fp16_names(sema::Stage::Vertex, vs), fp16_names(sema::Stage::Fragment, fs));
    [(&vm, &fm, vn), (&fm, &vm, fnames)].map(|(m, partner, names)| {
        /* the front end's free blocks are forgotten, so that `mark` is what
         * lies below the translation */
        a.forget_free();
        let mark = a.used();
        from_ir::shader_of(m, Some(partner), &|n| names.iter().any(|x| x == n), &a)
            .unwrap_or_else(|e| panic!("translation: {e:?}"));
        // SAFETY: the shader was dropped unread; the modules lie below `mark`.
        unsafe { a.reset_to(mark) };
        from_ir::WALK_HELD.load(Ordering::Relaxed) - mark
    })
}

/// The names of the variables of the translated vertex shader `vs`, linked
/// with a fragment shader that reads nothing of it.
fn vertex_vars(vs: &str) -> Vec<String> {
    let mut buf = vec![0u8; 16 << 20];
    let a = Arena::new(&mut buf);
    let fs = "void main() { gl_FragColor = vec4(1.0); }";
    let vm = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], &a).expect("the vertex stage").module;
    let fm = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], &a).expect("the fragment stage").module;
    let sh = from_ir::shader_of(&vm, Some(&fm), &|_| false, &a).unwrap_or_else(|e| panic!("translation: {e:?}\n{vs}"));
    (0..sh.num_vars()).map(|k| sh.var(VarId(k)).name.to_string()).collect()
}

/// The run peak of the pair, or where the path stops.
fn run_peak(vs: &str, fs: &str) -> String {
    let mut buf = vec![0u8; ARENA];
    let a = Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => format!("{} bytes", p.scratch_peak),
        Err(e) => format!("refused ({e:?})"),
    }
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_walk_starts_on_no_more_than_its_bound() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut over = Vec::new();
    for (name, bounds) in HELD {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        let got = held(&vs, &fs);
        println!(
            "{name}: held when the walk starts {} bytes (vertex), {} (fragment); the run's peak {}",
            got[0],
            got[1],
            run_peak(&vs, &fs)
        );
        for (stage, (held, bound)) in ["vertex", "fragment"].iter().zip(got.into_iter().zip(bounds)) {
            assert!(held > 0, "{name} {stage}: the size was not recorded");
            if bound.is_some_and(|b| held > b) {
                over.push(format!("{name} {stage}: {held} bytes held, more than the bound {}", bound.unwrap_or(0)));
            }
        }
    }
    assert!(over.is_empty(), "the walk starts on more than its bound:\n{}", over.join("\n"));
}

/// Each program calls a function, so its module is the translation's own
/// rewrite, whose nodes it may give back.
#[test]
fn the_nodes_stay_where_the_walk_reads_them() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let head = "attribute vec4 p; uniform vec4 u; uniform int i; struct S { float x; vec4 y; };
        vec4 f(vec4 x) { return x * u; }\n";
    /* aggregates.rs `write` finds the elements' stores in the nodes: the
     * translation refuses the write without them ([`vertex_vars`]) */
    vertex_vars(&format!(
        "{head}void main() {{ vec4 a[3]; a[0] = p; a[1] = u; a[2] = p; a[i] = f(p); gl_Position = a[0] + a[1] + a[2]; }}"
    ));
    /* aggregate_select.rs `graft_of` looks between the constructor and the
     * copy: GLSL grafts `s` away, and without the nodes it would stay */
    let names = vertex_vars(&format!(
        "{head}void main() {{ vec4 v = f(p); S s = S(u.x, v); S t; t = s; t.x += 1.0; gl_Position = t.y * t.x; }}"
    ));
    assert!(names.iter().any(|n| n == "t"), "the copy's variable: {names:?}");
    assert!(!names.iter().any(|n| n == "s"), "the grafted structure has a variable: {names:?}");
}
