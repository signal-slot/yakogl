// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment walk's node table past 1536 nodes on the Mali: glmark2's
//! terrain noise pass (terrain fs `1637` of
//! `tests/fixtures/mali_glmark2_verdicts.txt`) needs 1805, one node per lane
//! of each scalarised fp16 operation of its four inlined octaves
//! (docs/notes/mali-fs-arith.md section 5.8; plan #508 terrain-1637-nodes,
//! rule 6 of the note's 5.3).
//!
//! The table holds `nir::MAX_NODES` = 2048 nodes. Its per-node tables, the
//! three bitsets the vertex walk keeps included, are in the scratch arena,
//! so the stack a compile takes did not grow with the cap
//! (`tests/mali_locals.rs`'s survey). No Mesa reference draws a program of
//! this many nodes that compiles here yet: the forms of 1637 past the table
//! are refused at their own rules (5.3 rule 4 first), and the colours of the
//! shapes below at the 255-node pair graph. The tests hold that the walk is
//! no longer what refuses them.
//!
//! Both compile paths refuse the over-long walk, each with its own message
//! (`TOO_MANY`, chosen by `cfg(mali_snir)`): the old walks say "more than
//! 2048 IR values (or 1536 instructions", the shader NIR path, whose BIR
//! instruction table grows in the scratch arena (bir.rs `Prog::new_in`),
//! says "the scratch arena ran out". The pin holds that it is refused with
//! the path's own text.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `GLMARK2_CORPUS` and `GLMARK2_SRC` set, and fails on a SKIP
//! line. The other test rows keep the skip (docs/ci.md, section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_nodes
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks --test mali_gm2_terrain_nodes
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// The capacity refusal's text. The old walks' `MaliError::TooManyValues`:
/// the IR values or the node table full.
#[cfg(not(mali_snir))]
const TOO_MANY: &str = "more than 2048 IR values (or 1536 instructions";
/// The shader NIR path's own text for the same capacity refusal: its
/// instruction table has no fixed length, the compile's scratch arena does.
#[cfg(mali_snir)]
const TOO_MANY: &str = "the scratch arena ran out";

const VS: &str = "attribute vec4 a_pos;\nattribute vec4 a_x;\nvarying mediump vec4 x;\n\
                  void main(void)\n{\n    x = a_x;\n    gl_Position = a_pos;\n}\n";

/// A mediump fragment shader of `steps` statements `v = <step(k)>;` on a
/// `vec4` started at the varying, the colour its last value: each step's
/// operations are one node per lane in the walk.
fn chain(steps: usize, step: impl Fn(String) -> String) -> String {
    let body: String =
        (0..steps).map(|i| format!("    v = {};\n", step(format!("{:.6}", 1.0 + i as f32 / 1024.0)))).collect();
    format!(
        "precision mediump float;\nvarying vec4 x;\n\
         void main(void)\n{{\n    vec4 v = x;\n{body}    gl_FragColor = v;\n}}\n"
    )
}

/// Each shape needs more than 1536 and fewer than 2048 nodes (each was
/// refused as `TooManyValues` at the cap of 1536, measured before the
/// change): the walk now holds it, and what refuses it, if anything, is a
/// later gap (the pair graph's 255 nodes, the colour's lane form), never
/// the table, a defect or a panic.
#[test]
fn chains_of_up_to_2048_nodes_fit_the_walk() {
    let _one = one_at_a_time();
    let shapes = [
        ("multiply-add", chain(160, |k| format!("v * x * {k} + x.wzyx"))),
        ("floor", chain(80, |k| format!("floor(v * {k}) - v * x"))),
        ("abs", chain(120, |k| format!("abs(v * x - {k}) * 0.5"))),
        ("mod", chain(80, |k| format!("mod(v * x + {k}, 7.0)"))),
    ];
    for (name, fs) in &shapes {
        match mali_ref::compile_pair(VS, fs) {
            Ok(_) => println!("{name}: compiles"),
            Err(e) => {
                assert!(!e.contains(TOO_MANY), "{name}: the node table still refuses it: {e}");
                assert!(mali_ref::is_gap(&e), "{name}: refused with no gap's message: {e}");
                println!("{name}: past the node table, refused at: {e}");
            }
        }
    }
}

/// `MaliError::InstrTableFull`'s text: the back end's instruction table
/// full.
#[cfg(mali_snir)]
const INSTR_TABLE: &str = "a program longer than the back end's 1536-instruction table";

/// A walk past the table's 2048 nodes is still the clean refusal. The
/// shader NIR path (`cfg(mali_snir)`, the default) has no node table: it
/// takes the shape and meets the back end's instruction table, whose
/// refusal the link reports (backend.rs `awaiting_refusal`).
#[test]
fn a_walk_past_2048_nodes_is_still_refused_as_too_many_values() {
    let _one = one_at_a_time();
    #[cfg(not(mali_snir))]
    let text = TOO_MANY;
    #[cfg(mali_snir)]
    let text = INSTR_TABLE;
    mali_ref::assert_refused(VS, &chain(200, |k| format!("floor(v * {k}) - v * x")), text);
}

/// terrain fs `1637` of the corpus walks to its end inside the table and,
/// past `max(0.6 - dot(x0, x0), 0.0)`'s pairs (rule 4 of the note's 5.3,
/// tests/mali_gm2_terrain_fsat.rs), meets the next form: the pair of
/// `coord = vec3(vUv.x, uvScale.y - vUv.y, -time)`'s first two lanes, a
/// varying's lane beside a uniform minus a varying's lane, as the operand
/// of `snoise`'s `v - i` (`nir_fs/vectorise.rs`'s varying-leaf arms), is
/// refused as `ColourForm`; `vec2 c = vec2(x.x, u.y - x.y); gl_FragColor
/// = vec4(c * c, 0.0, 1.0);` is the same refusal. A lowering that takes
/// it, or a refusal at a later gap, is printed, not a failure
/// (`mali_ref::assert_gap_or_compiles`). The
/// corpus is GPL-3.0 text, never committed (`tests/mali_glmark2_corpus.rs`
/// says how to make it); with none at `GLMARK2_CORPUS` or
/// `build/glmark2-host/shaders` the test prints a SKIP line and returns.
#[test]
fn terrain_1637_walks_past_the_fmax_pair_to_the_coord_pair() {
    let _one = one_at_a_time();
    let dir = std::env::var_os("GLMARK2_CORPUS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("build/glmark2-host/shaders"));
    let find = |prefix: &str| {
        std::fs::read_dir(&dir)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix)))
    };
    let (Some(vs), Some(fs)) = (find("terrain-8b69"), find("terrain-1637")) else {
        println!(
            "SKIP terrain_1637_walks_past_the_fmax_pair_to_the_coord_pair: no glmark2 corpus at {}",
            dir.display()
        );
        return;
    };
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).expect("a corpus file");
    mali_ref::assert_gap_or_compiles(&read(vs), &read(fs), "a gl_FragColor lane other than the varying's own lane");
}
