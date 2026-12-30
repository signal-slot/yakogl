// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arena the shader NIR translation's control-flow tree takes
//! (feature `mali-shader-nir`, issue #11251, plan #630 item arena-cftree).
//!
//! from_ir/cf.rs `structure` makes the tree of a shader's `if`s, loops,
//! selects and inlined calls, which stays allocated through the whole
//! walk. It is made in the arena's free end and only the finished tree is
//! kept, its consecutive instructions one item. [`BOUNDS`] bounds what the
//! step leaves allocated (`from_ir::CONTROL_FLOW_HELD`) on the vertex
//! shader of dEQP-GLES2 `uniform_api.random.3` and the fragment shader of
//! `.23` (tools/mali/testdata/deqp_snir_scratch_r3.*, `_r23.*`), which have
//! hundreds of inlined calls and selects. A bound is the size measured with
//! the change that set it plus a small margin; that commit's message names
//! the sizes before and after. It is a bound on memory, not a count. The
//! figures of the other stages and of `.79`, and each program's run peak
//! (`product::compile_program` in a 256 MiB arena), are printed.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_cftree -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use core::sync::atomic::Ordering;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ast::Precision;
use yakogl::shaderc::online::mali::snir::{from_ir, product};
use yakogl::shaderc::online::{codegen, reflect, sema};
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The most the tree may hold, in bytes: the program, the stage by its
/// place in [`held`]'s result, the bound.
const BOUNDS: [(&str, usize, usize); 2] = [("deqp_snir_scratch_r3", 0, 104_000), ("deqp_snir_scratch_r23", 1, 130_000)];

/// The arena's size: larger than the product's scratch, so that a run that
/// one cannot hold is measured too.
const ARENA: usize = 256 << 20;

/// The mediump and lowp uniforms of a stage (snir/product.rs `Fp16`).
fn fp16_names(stage: sema::Stage, src: &str) -> Vec<String> {
    let mut buf = vec![0u8; 16 << 20];
    let a = Arena::new(&mut buf);
    let src = a.alloc_str(src).unwrap();
    let d = reflect::interface(&a, stage, src).unwrap_or_else(|_| panic!("the interface of a stage"));
    d.uniforms
        .iter()
        .filter(|u| matches!(u.precision, Precision::Medium | Precision::Low))
        .map(|u| u.name.to_string())
        .collect()
}

/// What the tree of each stage of the pair holds: the vertex shader's, the
/// fragment shader's. One test reads the counter, so nothing else
/// translates meanwhile.
fn held(vs: &str, fs: &str) -> [usize; 2] {
    let mut buf = vec![0u8; ARENA];
    let a = Arena::new(&mut buf);
    let vm = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], &a).expect("the vertex stage").module;
    let fm = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], &a).expect("the fragment stage").module;
    let (vn, fnames) = (fp16_names(sema::Stage::Vertex, vs), fp16_names(sema::Stage::Fragment, fs));
    [(&vm, &fm, vn), (&fm, &vm, fnames)].map(|(m, partner, names)| {
        let mark = a.used();
        from_ir::shader_of(m, Some(partner), &|n| names.iter().any(|x| x == n), &a)
            .unwrap_or_else(|e| panic!("translation: {e:?}"));
        // SAFETY: the shader was dropped unread; the modules lie below `mark`.
        unsafe { a.reset_to(mark) };
        from_ir::CONTROL_FLOW_HELD.load(Ordering::Relaxed)
    })
}

/// The run peak of the pair, or where the path stops and the arena's peak
/// there.
fn run_peak(vs: &str, fs: &str) -> String {
    let mut buf = vec![0u8; ARENA];
    let a = Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => format!("{} bytes", p.scratch_peak),
        Err(e) => format!("refused ({e:?})"),
    }
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_control_flow_tree_holds_no_more_than_its_bound() {
    for name in ["deqp_snir_scratch_r3", "deqp_snir_scratch_r23", "deqp_snir_scratch_r79"] {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        let sizes = held(&vs, &fs);
        let [v, f] = sizes;
        println!("{name}: the tree holds {v} bytes (vertex), {f} (fragment); the run's peak {}", run_peak(&vs, &fs));
        for (_, stage, bound) in BOUNDS.into_iter().filter(|b| b.0 == name) {
            let held = sizes[stage];
            assert!(held > 0, "{name} stage {stage}: the tree's size was not recorded");
            assert!(
                held <= bound,
                "{name} stage {stage}: the control-flow tree holds {held} bytes, more than the bound {bound}"
            );
        }
    }
}
