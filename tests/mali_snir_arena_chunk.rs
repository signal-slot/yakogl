// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the scratch arena holds when the shader NIR translation of a stage
//! ends, with the shader's tables grown in chunks that do not move (feature
//! `mali-shader-nir`, issue #11251, plan #630 items arena-chunk-defs,
//! arena-chunk-srcs, arena-chunk-vars and arena-chunk-rest).
//!
//! `Shader::defs`, `Shader::srcs` and `Shader::vars`, then the blocks, the
//! control-flow nodes, the load_consts' values and the intrinsics' index
//! slots, were vectors that doubled and moved. On dEQP-GLES2
//! `uniform_api.random.3` and `.23`
//! (tools/mali/testdata/deqp_snir_scratch_r{3,23}.*) they grow until late
//! in the translation, and each buffer they left lay in the arena's free
//! blocks when the translation ended. They are `ChunkVec`s now
//! (src/shaderc/online/arena/chunked.rs): what one grows by is one more
//! chunk, and no entry moves. The blocks' predecessors alone are a vector
//! that doubles still.
//!
//! [`PEAK`] bounds the arena's peak when a stage's translation ends
//! (`product::TRANSLATION_PEAK`: of the run so far, so the vertex shader's
//! is its own and the fragment shader's the larger of the two): on the
//! three large programs and two of middle size, where the chunks lower it,
//! and on two ordinary programs, which must not take more for them. Each
//! bound is the size measured with the change that set it plus a small
//! margin; that commit's message names the sizes before and after. It is a
//! bound on memory, not a count. Each program's run peak
//! (`product::compile_program` in a 256 MiB arena), whether it compiles in
//! the product's scratch, and the best time of a few compiles are printed.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_chunk -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::product;

/// The programs, and the most the arena may have held when a stage's
/// translation ends, in bytes: the vertex shader's, the fragment shader's;
/// none for a figure that is printed alone (the small stage of a program
/// whose other stage is the large one).
const PEAK: [(&str, [Option<usize>; 2]); 7] = [
    ("tools/mali/testdata/deqp_snir_scratch_r3", [Some(3_672_000), None]),
    ("tools/mali/testdata/deqp_snir_scratch_r23", [None, Some(4_468_000)]),
    ("tools/mali/testdata/deqp_snir_scratch_r79", [Some(2_866_000), Some(3_223_000)]),
    ("tools/mali/testdata/deqp_snir_scratch_r24", [Some(667_500), Some(800_000)]),
    ("tools/mali/testdata/deqp_snir_scratch_r25", [Some(575_000), Some(698_000)]),
    ("tools/mali/testdata/deqp_glsv_phong", [Some(85_700), Some(97_900)]),
    ("tools/mali/testdata/deqp_glsv_jellyfish", [Some(146_500), Some(147_000)]),
];

/// The arena's size: larger than the product's scratch, so that a run that
/// one cannot hold is measured too.
const ARENA: usize = 256 << 20;

/// The product's scratch (`store::SCRATCH_BYTES` of the Mali boards).
const SCRATCH: usize = 4 << 20;

/// How many compiles the printed time is the best of.
const TIMED: usize = 5;

/// A program compiled in an arena over `buf`: its words (the vertex
/// shader's, the fragment shader's) and its run's peak, or where the path
/// stops.
fn compiled(vs: &str, fs: &str, buf: &mut [u8]) -> Result<([Vec<u64>; 2], usize), String> {
    let a = Arena::new(buf);
    product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a)
        .map(|p| ([p.vs.code.to_vec(), p.fs.code.to_vec()], p.scratch_peak))
        .map_err(|e| format!("{e:?}"))
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn a_translation_ends_on_no_more_than_its_bound() {
    let mut over = Vec::new();
    let mut buf = vec![0u8; ARENA];
    for (name, bounds) in PEAK {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        for stage in &product::TRANSLATION_PEAK {
            stage.iter().for_each(|x| x.store(0, Ordering::Relaxed));
        }
        let (words, run) = compiled(&vs, &fs, &mut buf).unwrap_or_else(|e| panic!("{name}: refused ({e})"));
        let peaks = [0, 1].map(|s| product::TRANSLATION_PEAK[s][0].load(Ordering::Relaxed));
        let fits = match compiled(&vs, &fs, &mut buf[..SCRATCH]) {
            Ok((w, peak)) => {
                assert!(w == words, "{name}: other words in the product's scratch");
                format!("compiles, peak {peak} bytes")
            }
            Err(e) => format!("refused ({e})"),
        };
        /* the cost of the tables' two-step index, where every pass reads
         * them: printed for the one who changes the chunks, never judged */
        let mut best = std::time::Duration::MAX;
        for _ in 0..TIMED {
            let t = std::time::Instant::now();
            let again = compiled(&vs, &fs, &mut buf);
            best = best.min(t.elapsed());
            assert!(again.is_ok_and(|(w, _)| w == words), "{name}: other words when compiled again");
        }
        println!("{name}: the run's peak {run} bytes; in {SCRATCH} bytes: {fits}; best of {TIMED} compiles {best:?}");
        for ((stage, translated), bound) in ["vertex", "fragment"].iter().zip(peaks).zip(bounds) {
            println!("  {stage}: the arena's peak {translated} bytes at the translation's end");
            assert!(translated > 0, "{name} {stage}: the translation was not recorded");
            if let Some(bound) = bound.filter(|&b| translated > b) {
                over.push(format!("{name} {stage}: {translated} bytes, more than the bound {bound}"));
            }
        }
    }
    assert!(over.is_empty(), "a translation ends on more than its bound:\n{}", over.join("\n"));
}
