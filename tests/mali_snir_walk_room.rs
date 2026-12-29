// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The room the shader NIR path's runs take of the product's scratch
//! (feature `mali-shader-nir`, issue #11251, plan #494 item snir-cf-once).
//!
//! The translation from the front end's IR (src/shaderc/online/nir/
//! from_ir/) builds the control-flow tree once: cf.rs's passes on it
//! (`structure`'s call grouping and returns, `lower_jumps`) and
//! reassoc.rs's `across_grafts` rewrite in place what they change instead
//! of copying the tree or the instruction table. Before, every program
//! with many inlined calls paid the copies, held to the end of the run.
//!
//! [`PEAKS`] bounds [`product::Program::scratch_peak`] (the most the three
//! runs held at once) of two dEQP-GLES2 uniform_api.random programs that
//! the path compiles, by their sources under tools/mali/testdata. Each
//! bound is the peak measured with this change plus a small margin; the
//! commit that set it names the peak before and after. A change that makes
//! a run hold more meets the bound here first, not as OutOfScratch on a
//! board. It is a bound on memory, not a count.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_walk_room
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

use yakogl::shaderc::online::mali::snir::product;
use yakogl::shaderc::online::store;

/// Each program's sources (`<name>.vert`, `<name>.frag` under
/// tools/mali/testdata) and the most its runs may hold, in bytes.
const PEAKS: &[(&str, usize)] = &[("deqp_snir_scratch_r24", 2_290_000), ("deqp_snir_scratch_r25", 1_995_000)];

#[test]
fn the_runs_hold_no_more_than_their_bound() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let read = |name: &str, ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    let mut broken = Vec::new();
    for &(name, bound) in PEAKS {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        let _keep = store::begin_keep().expect("no compile holds the keep arena");
        let peak = store::with_scratch(|a| {
            let mark = a.used();
            let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
            let r = product::compile_program(src, a).map(|p| p.scratch_peak);
            let r = r.map_err(|e| format!("{e:?}"));
            // SAFETY: nothing made after `mark` is read again: the peak is
            // a number, the program is dropped unread.
            unsafe { a.reset_to(mark) };
            r
        })
        .expect("no compile holds the scratch");
        match peak {
            Ok(p) => {
                println!("{name}: scratch peak {p} bytes (bound {bound})");
                if p > bound {
                    broken.push(format!("{name}: the runs held {p} bytes, more than the bound {bound}"));
                }
            }
            Err(e) => broken.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
