// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the Mali back end holds of the scratch arena when its register
//! allocator starts (feature `mali-shader-nir`, issue #11251, plan #630
//! item arena-backend).
//!
//! Each program of dEQP-GLES2 `uniform_api.random.3`, `.23` and `.79`
//! (their sources under tools/mali/testdata/deqp_snir_scratch_r<n>
//! .{vert,frag}) is compiled in a 256 MiB arena, so that a program the
//! product's scratch cannot hold is measured too. The allocator's own
//! tables are the back end's largest, and they come on top of what is held
//! there (mod.rs `allocator_start`): the program's instruction table, and
//! nothing else, since each pass gives its tables back when it ends (mod.rs
//! `giving_back`) and the table is cut to the program and some room when the
//! back end takes it (snir/product.rs `keep_prog`) and again after the early
//! passes (mod.rs `finish_passes_nir`).
//!
//! [`BACK_END`] bounds that on random.3's varying program and random.23's
//! fragment program. The bounds are what was measured with the change that
//! set them plus a small margin; that commit's message names the bytes
//! before and after. They are bounds on memory, not counts.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_backend -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::allocator_start::{self, Start};
use yakogl::shaderc::online::mali::snir::product;

/// The most the back end may hold when the register allocator starts, in
/// bytes: (source pair, program, bound).
const BACK_END: [(&str, &str, usize); 2] =
    [("deqp_snir_scratch_r3", "varying", 285_000), ("deqp_snir_scratch_r23", "fragment", 265_000)];

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The pair's three programs, in the order the product compiles them, and
/// the runs' peak.
fn starts(name: &str) -> ([(&'static str, Start); 3], usize) {
    let (vs, fs) = (read(name, "vert"), read(name, "frag"));
    let mut buf = vec![0u8; 256 << 20];
    let a = Arena::new(&mut buf);
    allocator_start::take();
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let peak = product::compile_program(src, &a).unwrap_or_else(|e| panic!("{name}: {e:?}")).scratch_peak;
    let s = allocator_start::take();
    let [frag, pos, var] = s[..] else { panic!("{name}: {} programs, not three", s.len()) };
    ([("fragment", frag), ("position", pos), ("varying", var)], peak)
}

#[test]
fn the_back_end_holds_only_the_program_when_the_allocator_starts() {
    let mut over = Vec::new();
    for name in ["deqp_snir_scratch_r3", "deqp_snir_scratch_r23", "deqp_snir_scratch_r79"] {
        let (programs, peak) = starts(name);
        println!("{name}: the runs' peak {peak} bytes");
        for (program, s) in programs {
            println!(
                "{name} {program}: {} instructions, the arena held {} bytes, the back end {}",
                s.instrs, s.used, s.back_end
            );
            for (_, _, bound) in BACK_END.iter().filter(|b| (b.0, b.1) == (name, program)) {
                if s.back_end > *bound {
                    over.push(format!("{name} {program}: the back end held {} bytes, more than {bound}", s.back_end));
                }
            }
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}
