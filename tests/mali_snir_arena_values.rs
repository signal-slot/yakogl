// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The bytes a value of the module takes under the shader NIR translation's
//! walk (feature `mali-shader-nir`, issue #11251, plan #630 item
//! arena-values).
//!
//! The walk's tables have an entry for every value of the module, and dEQP's
//! large programs have thousands. What only a few values have (a matrix
//! product's holder, a nested graft, a saturate, a temporary) is in lists of
//! those few (from_ir/by_value.rs), and where a value is made
//! (from_ir/mod.rs `Chain`) is eight bytes.
//!
//! [`BYTES`] bounds the tables and lists together
//! (`from_ir::VALUE_TABLES`) on the vertex shader of dEQP-GLES2
//! `uniform_api.random.3` and the fragment shader of `.23`
//! (tools/mali/testdata/deqp_snir_scratch_r{3,23}.*). Each bound is the
//! size measured with the change that set it plus a small margin; that
//! commit's message names the sizes before and after. It is a bound on
//! memory, not a count. The figures of `.79` and of two ordinary programs
//! (`.24`, and a phong shader whose locals GLSL grafts), the lists' rows,
//! and each program's run peak (`product::compile_program` in a 256 MiB
//! arena) are printed.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_values -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::{from_ir, product};

/// The programs, and the most the values' tables and lists may take in a
/// stage's translation, in bytes: the vertex shader's, the fragment
/// shader's; none for a figure that is printed alone.
const BYTES: [(&str, [Option<usize>; 2]); 5] = [
    ("tools/mali/testdata/deqp_snir_scratch_r3", [Some(225_000), None]),
    ("tools/mali/testdata/deqp_snir_scratch_r23", [None, Some(275_000)]),
    ("tools/mali/testdata/deqp_snir_scratch_r79", [None, None]),
    ("tools/mali/testdata/deqp_snir_scratch_r24", [None, None]),
    ("tools/mali/testdata/deqp_glsv_phong", [None, None]),
];

/// The arena's size: larger than the product's scratch, so that a run that
/// one cannot hold is measured too.
const ARENA: usize = 256 << 20;

/// The pair compiled: each stage's `from_ir::VALUE_TABLES` (the vertex
/// shader's, the fragment shader's), and the run's peak or where the path
/// stops. The file has one test: the record is the last program's.
fn compiled(vs: &str, fs: &str) -> ([[usize; 7]; 2], String) {
    from_ir::VALUE_TABLES.iter().flatten().for_each(|x| x.store(0, Ordering::Relaxed));
    let mut buf = vec![0u8; ARENA];
    let a = Arena::new(&mut buf);
    let peak = match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a)
    {
        Ok(p) => format!("{} bytes", p.scratch_peak),
        Err(e) => format!("refused ({e:?})"),
    };
    ([0, 1].map(|s| from_ir::VALUE_TABLES[s].each_ref().map(|x| x.load(Ordering::Relaxed))), peak)
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn a_value_takes_no_more_than_its_bound() {
    let mut over = Vec::new();
    for (name, bounds) in BYTES {
        let (got, peak) = compiled(&read(name, "vert"), &read(name, "frag"));
        println!("{name}: the run's peak {peak}");
        for ((stage, got), bound) in ["vertex", "fragment"].iter().zip(got).zip(bounds) {
            let [values, each, some, sat, flat, holder, nested] = got;
            println!(
                "  {stage}: {values} values, {each} bytes of tables, {some} of lists \
                 (rows: {sat} saturates, {flat} temporaries, {holder} holders, {nested} nested)"
            );
            assert!(values > 0, "{name} {stage}: the translation was not recorded");
            if let Some(bound) = bound.filter(|&b| each + some > b) {
                over.push(format!("{name} {stage}: {} bytes, more than the bound {bound}", each + some));
            }
        }
    }
    assert!(over.is_empty(), "the values' tables take more than their bound:\n{}", over.join("\n"));
}
