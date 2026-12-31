// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arena a program's link holds when each stage's translation starts
//! (feature `mali-shader-nir`, issue #11251, plan #630 item arena-front).
//!
//! The link needs both stages' interfaces before it translates either. It
//! held both front-end modules for that, under both translations, though a
//! translation rewrites its module into tables of its own and reads the
//! other stage's interface alone. Now it keeps the interfaces
//! (snir/product.rs `interface`), and each stage goes through the front
//! end again right before its translation, which owns that module
//! (`at_ssa_owned`, from_ir/mod.rs `shader_of_owned`): the first rewrite
//! packs the module over the front end's.
//!
//! [`HELD`] bounds what lies under a stage's translation when it starts
//! (`product::TRANSLATION_HELD`), the copy of its own source apart: the
//! interfaces, the link's small tables and, for the fragment shader, the
//! vertex shader after its passes ahead of the link with its source's
//! copy; and a module, if the translation did not own it. On dEQP-GLES2
//! `uniform_api.random.3`, `.23` and `.79`
//! (tools/mali/testdata/deqp_snir_scratch_r{3,23,79}.*). Each bound is the
//! size measured with the change that set it plus a small margin; that
//! commit's message names the sizes before and after. It is a bound on
//! memory, not a count. What the arena holds when each walk starts, and
//! each program's run peak (`product::compile_program` in a 256 MiB
//! arena), are printed.
//!
//! That the interfaces are read whole after their modules are gone is what
//! the product's pins show: every program of them gives Mesa's words
//! through this link, with the attributes bound too
//! (tests/mali_snir_attr_alias.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_front -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::product;

/// The programs, and the most the link may hold under a stage's
/// translation when it starts, in bytes: the vertex shader's, the fragment
/// shader's.
const HELD: [(&str, [usize; 2]); 3] = [
    ("deqp_snir_scratch_r3", [8_000, 900_000]),
    ("deqp_snir_scratch_r23", [9_000, 10_500]),
    ("deqp_snir_scratch_r79", [10_000, 420_000]),
];

/// The arena's size: larger than the product's scratch, so that a run that
/// one cannot hold is measured too.
const ARENA: usize = 256 << 20;

/// The pair compiled: what the arena held when each stage's translation
/// started and when its walk did (the vertex shader's, the fragment
/// shader's), and the run's peak or where the path stops. The file has one
/// test: `product::TRANSLATION_HELD` is the last program's.
fn compiled(vs: &str, fs: &str) -> ([[usize; 2]; 2], String) {
    for stage in &product::TRANSLATION_HELD {
        stage.iter().for_each(|x| x.store(0, Ordering::Relaxed));
    }
    let mut buf = vec![0u8; ARENA];
    let a = Arena::new(&mut buf);
    let peak = match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a)
    {
        Ok(p) => format!("{} bytes", p.scratch_peak),
        Err(e) => format!("refused ({e:?})"),
    };
    let held = [0, 1].map(|s| [0, 1].map(|k| product::TRANSLATION_HELD[s][k].load(Ordering::Relaxed)));
    (held, peak)
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn a_translation_starts_on_no_more_than_its_bound() {
    let mut over = Vec::new();
    for (name, bounds) in HELD {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        let (held, peak) = compiled(&vs, &fs);
        println!(
            "{name}: held under the translation when it starts {} bytes (vertex), {} (fragment); \
             when the walk starts {} (vertex), {} (fragment); the run's peak {peak}",
            held[0][0], held[1][0], held[0][1], held[1][1]
        );
        for ((stage, held), bound) in ["vertex", "fragment"].iter().zip(held).zip(bounds) {
            assert!(held[1] > 0, "{name} {stage}: the translation was not recorded");
            assert!(held[1] >= held[0], "{name} {stage}: the walk starts on less than its translation");
            if held[0] > bound {
                over.push(format!("{name} {stage}: {} bytes held, more than the bound {bound}", held[0]));
            }
        }
    }
    assert!(over.is_empty(), "a translation starts on more than its bound:\n{}", over.join("\n"));
}
