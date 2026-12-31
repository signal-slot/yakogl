// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scratch the Mali's register allocation adds (feature
//! `mali-shader-nir`, issue #11251, plan #630 item arena-ra-sparse).
//!
//! `mali/ra.rs` holds the interference of a program's values as the pairs
//! that interfere, not as Mesa's `n * n` table of 16-bit cells, which took
//! more than the product's whole scratch on dEQP-GLES2
//! `uniform_api.random.3`. This test compiles `.3`, `.23` and `.79` (their
//! sources under tools/mali/testdata/deqp_snir_scratch_r<n>.{vert,frag})
//! in a 256 MiB arena, so that a program the product's scratch cannot hold
//! is measured too, and reads two counters of the allocator: the most one
//! variant's interference took (`ra::INTERFERENCE_HELD`) and the most one
//! allocation added to the arena, all its tables together
//! (`ra::ALLOCATOR_ADDED`).
//!
//! [`INTERFERENCE`] and [`ADDED`] bound them on `.3` and `.23`, the two
//! programs with the most values. Each is the larger of the two sizes
//! measured with the change that set it plus a small margin; that commit's
//! message names the sizes before and after. They are bounds on memory,
//! not counts. The figures of `.79` and each run's peak are printed.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_ra -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::ra;
use yakogl::shaderc::online::mali::snir::product;

/// The most one variant's interference may take, in bytes.
/// `report-es2` has its own bound: such a build reads the cube look-ups of
/// `.3`'s vertex shader as six array layers (docs/notes/mali-cube-noseam.md),
/// another program with more pairs that interfere (136,972 bytes for 125,964);
/// `.23` looks up no cube and takes the same bytes in both builds.
const INTERFERENCE: usize = if cfg!(feature = "report-es2") { 146_000 } else { 135_000 };

/// The most one allocation may add to the arena, in bytes.
const ADDED: usize = 325_000;

fn read(name: &str, ext: &str) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The one test of this file: the counters are the process's, so nothing
/// else allocates registers meanwhile.
#[test]
fn the_register_allocation_adds_no_more_than_its_bounds() {
    let mut buf = vec![0u8; 256 << 20];
    for (name, bounded) in
        [("deqp_snir_scratch_r3", true), ("deqp_snir_scratch_r23", true), ("deqp_snir_scratch_r79", false)]
    {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        ra::INTERFERENCE_HELD.store(0, Ordering::Relaxed);
        ra::ALLOCATOR_ADDED.store(0, Ordering::Relaxed);
        let a = Arena::new(&mut buf);
        let peak = product::compile_program(product::Sources { vs: &vs, fs: &fs, map: None }, &a)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
            .scratch_peak;
        let held = ra::INTERFERENCE_HELD.load(Ordering::Relaxed);
        let added = ra::ALLOCATOR_ADDED.load(Ordering::Relaxed);
        println!("{name}: interference {held} bytes, the allocator added {added}; the runs' peak {peak}");
        assert!(held > 0 && added >= held, "{name}: the sizes were not recorded ({held}, {added})");
        if bounded {
            assert!(held <= INTERFERENCE, "{name}: the interference takes {held} bytes, more than {INTERFERENCE}");
            assert!(added <= ADDED, "{name}: the allocator adds {added} bytes, more than {ADDED}");
        }
    }
}
