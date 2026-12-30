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
    ("tools/mali/testdata/deqp_snir_scratch_r3", [Some(6_500_000), None]),
    ("tools/mali/testdata/deqp_snir_scratch_r23", [None, Some(6_730_000)]),
    ("tools/mali/testdata/deqp_snir_scratch_r79", [Some(3_620_000), Some(4_130_000)]),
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

#[test]
fn a_translation_ends_on_no_more_than_its_bound() {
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
