// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The bytes the front end's record of the values takes under the shader
//! NIR translation's walk (feature `mali-shader-nir`, issue #11251, plan
//! #630 item arena-origin).
//!
//! The front end records an origin and a splat of every value of a module
//! (`ir::Module::origin`, `ir::Module::splat`), and most say nothing. When
//! the module is the translation's own rewrite, the walk has lists of the
//! others instead (ir.rs `Sparse`, from_ir/mod.rs `listed`), and the tables
//! go back before it starts.
//!
//! [`BYTES`] bounds the origins' list and the splats' on the vertex shader
//! of dEQP-GLES2 `uniform_api.random.3` and the fragment shader of `.23`
//! (tools/mali/testdata/deqp_snir_scratch_r{3,23}.*), where no table may
//! stay. Each bound is the size measured with the change that set it plus
//! a small margin; that commit's message names the sizes before and after.
//! It is a bound on memory, not a count. The figures of `.79` and of an
//! ordinary program, and each program's run peak
//! (`product::compile_program` in a 256 MiB arena), are printed. That a
//! list answers as its table is ir.rs's own test.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_origin -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::{from_ir, product};

/// The programs, and the most the lists of the origins and of the splats
/// may take in a stage's translation, in bytes: the vertex shader's, the
/// fragment shader's; none for figures that are printed alone.
const BYTES: [(&str, [Option<[usize; 2]>; 2]); 4] = [
    ("deqp_snir_scratch_r3", [Some([20_500, 5_000]), None]),
    ("deqp_snir_scratch_r23", [None, Some([28_000, 6_500])]),
    ("deqp_snir_scratch_r79", [None, None]),
    ("deqp_glsv_phong", [None, None]),
];

/// The arena's size: larger than the product's scratch, so that a run that
/// one cannot hold is measured too.
const ARENA: usize = 256 << 20;

/// The pair compiled: each stage's `from_ir::VALUE_ORIGINS` (the vertex
/// shader's, the fragment shader's), and the run's peak or where the path
/// stops. The file has one test: the record is the last program's.
fn compiled(vs: &str, fs: &str) -> ([[usize; 7]; 2], String) {
    from_ir::VALUE_ORIGINS.iter().flatten().for_each(|x| x.store(0, Ordering::Relaxed));
    let mut buf = vec![0u8; ARENA];
    let a = Arena::new(&mut buf);
    let peak = match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a)
    {
        Ok(p) => format!("{} bytes", p.scratch_peak),
        Err(e) => format!("refused ({e:?})"),
    };
    ([0, 1].map(|s| from_ir::VALUE_ORIGINS[s].each_ref().map(|x| x.load(Ordering::Relaxed))), peak)
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_walk_holds_the_values_that_say_something() {
    let mut over = Vec::new();
    for (name, bounds) in BYTES {
        let (got, peak) = compiled(&read(name, "vert"), &read(name, "frag"));
        println!("{name}: the run's peak {peak}");
        for ((stage, got), bound) in ["vertex", "fragment"].iter().zip(got).zip(bounds) {
            let [values, origin_table, origins, origin_list, splat_table, splats, splat_list] = got;
            println!(
                "  {stage}: {values} values; origins: {origins} rows, {origin_list} bytes, {origin_table} of a table; \
                 splats: {splats} rows, {splat_list} bytes, {splat_table} of a table"
            );
            assert!(values > 0, "{name} {stage}: the translation was not recorded");
            let Some(bound) = bound else { continue };
            for (what, table, list, bound) in
                [("origins", origin_table, origin_list, bound[0]), ("splats", splat_table, splat_list, bound[1])]
            {
                if table > 0 {
                    over.push(format!("{name} {stage}: the {what}' table of {table} bytes lies under the walk"));
                }
                if list > bound {
                    over.push(format!("{name} {stage}: {list} bytes of {what}, more than the bound {bound}"));
                }
            }
        }
    }
    assert!(over.is_empty(), "the walk holds more than its bound:\n{}", over.join("\n"));
}
