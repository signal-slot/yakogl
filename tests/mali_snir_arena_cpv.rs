// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scratch `nir_opt_copy_prop_vars` adds on top of the shader it runs
//! on (feature `mali-shader-nir`, issue #11251, plan #630 item arena-cpv).
//!
//! Each stage of dEQP-GLES2 `uniform_api.random.3`, `.23` and `.79` (their
//! sources under tools/mali/testdata/deqp_snir_scratch_r<n>.{vert,frag})
//! is brought to the pass's first call, in the link's first `gl_nir_opts`
//! (pipeline/link.rs `link_opts_ahead` for the product's vertex shader,
//! fs.rs `fs_link_head` for its fragment shader): the `ssa` point by the
//! steps of snir/product.rs `at_ssa_owned`, then
//! `nir_opt_find_array_copies`, the shader swept and packed after each step
//! as the pipeline does. The translation here is `from_ir::shader_of`, not
//! the product's `shader_of_owned`: both front-end modules stay under the
//! shader, and neither stage has the other's shader beside it. The arena's
//! peak is started again there
//! (`Arena::restart_peak`); what the pass adds is the peak after it less
//! what the arena held before it. The arena is 256 MiB, so that a run the
//! product's scratch cannot hold is measured too. The runs' peak of each
//! program (`Program::scratch_peak`) is printed beside it.
//!
//! [`ADDED`] bounds that on random.23's fragment shader, whose hundreds of
//! inlined compare functions are as many `if`s: the pass once cloned every
//! known entry for each branch, and the clones set the run's peak. It now
//! holds one array of entries and the changes to undo of the open branches.
//! The bound is the peak measured with the change that set it plus a small
//! margin; that commit's message names the peaks before and after. It is a
//! bound on memory, not a count.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_cpv -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ast::Precision;
use yakogl::shaderc::online::mali::snir::{
    from_ir, lower_vars_to_ssa, mode, opt_copy_prop_vars, opt_find_array_copies, product, remove_dead_variables,
};
use yakogl::shaderc::online::{codegen, reflect, sema};
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The most `nir_opt_copy_prop_vars` may add, in bytes, on random.23's
/// fragment shader.
const ADDED: usize = 20_000;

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

/// One stage's measure: the bytes the arena held before the pass and the
/// bytes the pass added on top.
struct Measure {
    held: usize,
    added: usize,
}

/// Stage `stage` of the pair (`vs`, `fs`) at the pass's first call.
fn measure(stage: u32, vs: &str, fs: &str) -> Measure {
    let mut buf = vec![0u8; 256 << 20];
    let a = Arena::new(&mut buf);
    let vm = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], &a).expect("the vertex stage").module;
    let fm = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], &a).expect("the fragment stage").module;
    let (m, partner, names) = if stage == SHC_STAGE_VERTEX {
        (&vm, &fm, fp16_names(sema::Stage::Vertex, vs))
    } else {
        (&fm, &vm, fp16_names(sema::Stage::Fragment, fs))
    };
    let fp16 = |n: &str| names.iter().any(|x| x == n);
    let mark = a.used();
    let mut sh = from_ir::shader_of(m, Some(partner), &fp16, &a).unwrap_or_else(|e| panic!("translation: {e:?}"));
    // SAFETY: shader_of returns the shader alone: nothing else it allocated
    // from `mark` on is read again.
    unsafe { sh.compact(mark) }.expect("the shader packs");
    let mark = sh.compact_mark();
    lower_vars_to_ssa::lower_vars_to_ssa(&mut sh).unwrap_or_else(|e| panic!("nir_lower_vars_to_ssa: {e:?}"));
    remove_dead_variables::remove_dead_variables(&mut sh, mode::FUNCTION_TEMP | mode::SHADER_TEMP)
        .unwrap_or_else(|e| panic!("nir_remove_dead_variables: {e:?}"));
    sh.sweep_dead();
    // SAFETY: the two passes return no data of their own.
    unsafe { sh.compact(mark) }.expect("the shader packs");
    let mark = sh.compact_mark();
    opt_find_array_copies::opt_find_array_copies(&mut sh)
        .unwrap_or_else(|e| panic!("nir_opt_find_array_copies: {e:?}"));
    sh.sweep();
    // SAFETY: as above.
    unsafe { sh.compact(mark) }.expect("the shader packs");
    a.restart_peak();
    let held = a.peak();
    opt_copy_prop_vars::opt_copy_prop_vars(&mut sh).unwrap_or_else(|e| panic!("nir_opt_copy_prop_vars: {e:?}"));
    Measure { held, added: a.peak() - held }
}

/// The peak of the program's runs, in bytes, in a 256 MiB arena.
fn run_peak(vs: &str, fs: &str) -> usize {
    let mut buf = vec![0u8; 256 << 20];
    let a = Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    product::compile_program(src, &a).unwrap_or_else(|e| panic!("the program: {e:?}")).scratch_peak
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn copy_prop_vars_adds_no_more_than_its_bound() {
    let mut r23_fs = None;
    for name in ["deqp_snir_scratch_r3", "deqp_snir_scratch_r23", "deqp_snir_scratch_r79"] {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        println!("{name}: the runs' peak {} bytes", run_peak(&vs, &fs));
        for (stage, label) in [(SHC_STAGE_VERTEX, "vertex"), (SHC_STAGE_FRAGMENT, "fragment")] {
            let m = measure(stage, &vs, &fs);
            println!("{name} {label}: the shader held {} bytes, nir_opt_copy_prop_vars added {}", m.held, m.added);
            if name == "deqp_snir_scratch_r23" && stage == SHC_STAGE_FRAGMENT {
                r23_fs = Some(m.added);
            }
        }
    }
    let added = r23_fs.expect("random.23's fragment shader was measured");
    assert!(added <= ADDED, "random.23 fragment: nir_opt_copy_prop_vars added {added} bytes, more than {ADDED}");
}
