// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The highp helper's result read by a mediump operation in glmark2's
//! terrain noise pass (terrain fs `1637` of
//! `tests/fixtures/mali_glmark2_verdicts.txt`) on the Mali, against the
//! Mesa 26.2.1 drm-shim reference `tools/mali/testdata/gm2_terrarith_9`
//! (docs/notes/mali-fs-arith.md section 5.7; plan #508 terrain-1637-highp).
//!
//! `wrap(wrap(c) + x.x)` of a helper whose parameter is highp: Mesa
//! narrows the inner call's result where it returns, a lane at a time,
//! the high lane of each pair first (`FADD.f32 r3.h0`, `FADD.f32 r2.h0`),
//! pairs the two (`MKVEC.v2i16 r2, r2^.h0, r3^.h0`), adds the varying's
//! lane at fp16 (`FADD.v2f16 r2, r2^, r0.h00`) and widens the sum lane by
//! lane for the outer call (`F16_TO_F32 r1, r2.h1`).
//!
//! terrain fs `1637` itself then meets its next refusal, the fragment
//! walk's node table (`TooManyValues`, rule 6 of the note's 5.3), pinned
//! here when the glmark2 corpus is at hand (it is GPL-3.0 text, never
//! committed: `tests/mali_glmark2_corpus.rs` says how to make it).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_highp
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// The nested helper on a computed mediump value: byte-equal in every
/// region, the narrowings of the inner result, their pairs, the fp16 sum
/// and the outer call's widenings included.
#[test]
fn the_helpers_result_narrowed_at_the_return_matches_its_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrarith_9");
}

/// The helper whose result only the colour reads stays as
/// tests/mali_gm2_terrain_arith.rs pins it: narrowed at the colour, no
/// fp16 operation between.
#[test]
fn the_helper_read_by_the_colour_alone_still_matches_its_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrarith_3");
}

/// A mediump operation on the helper's result that no reference draws
/// (a product by a constant, a sum of two calls) is refused as a gap or
/// compiles: never a back-end defect, never a panic.
#[test]
fn other_readers_of_the_result_are_a_gap_or_compile() {
    let _one = one_at_a_time();
    let vs = "attribute vec4 a_pos;\nattribute vec4 a_x;\nvarying mediump vec4 x;\n\
              void main(void)\n{\n    x = a_x;\n    gl_Position = a_pos;\n}\n";
    let fs = |body: &str| {
        format!(
            "precision mediump float;\nvarying vec4 x;\n\
             vec4 wrap(highp vec4 s)\n{{\n    return mod((s * 13.0 + 1.0) * s, 97.0);\n}}\n\
             void main(void)\n{{\n    gl_FragColor = {body};\n}}\n"
        )
    };
    mali_ref::assert_gap_or_compiles(vs, &fs("wrap(x) * 0.5"), "mixes highp and mediump");
    mali_ref::assert_gap_or_compiles(vs, &fs("wrap(x) + wrap(x.yxwz)"), "mixes highp and mediump");
}

/// terrain fs `1637` of the corpus is past the mixed-precision refusal:
/// its next is the fragment walk's node table (`MAX_NODES`,
/// docs/notes/mali-fs-arith.md 5.1 row 3 and 5.3 rule 6). With no corpus
/// at `GLMARK2_CORPUS` or `build/glmark2-host/shaders` the test prints a
/// SKIP line and returns.
#[test]
fn terrain_1637_meets_the_node_table_next() {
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
        println!("SKIP terrain_1637_meets_the_node_table_next: no glmark2 corpus at {}", dir.display());
        return;
    };
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).expect("a corpus file");
    mali_ref::assert_refused(&read(vs), &read(fs), "more than 2048 IR values (or 1536 instructions");
}
