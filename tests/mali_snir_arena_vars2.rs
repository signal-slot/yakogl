// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scratch `nir_lower_vars_to_ssa` adds on top of a translated shader
//! (feature `mali-shader-nir`, issue #11251, plan #543 item
//! snir-arena-vars2).
//!
//! Each stage of dEQP-GLES2 `uniform_api.random.3`, `.23` and `.79` (their
//! sources under tools/mali/testdata/deqp_snir_scratch_r<n>.{vert,frag})
//! is brought to where snir/product.rs `at_ssa_owned` calls the pass: the
//! front end, the translation, and the shader packed above where the
//! translation started (`Shader::compact`). The product translates with
//! `from_ir::shader_of_owned`, which takes the program's places, owns the
//! stage's module and packs over it; the test takes `from_ir::shader_of`
//! with the other stage as its partner, so both front-end modules stay
//! under the shader and count in what the arena held. The arena's peak is
//! started again there
//! (`Arena::restart_peak`); what the pass adds is the peak after it less
//! what the arena held before it. The arena is 256 MiB, so that a run the
//! product's scratch cannot hold is measured too.
//!
//! [`ADDED`] bounds that on random.3's vertex shader, the largest call:
//! the pass's own tables (nodes, values, the phi builder's blocks and
//! entries) and the instructions the rename adds. The bound is the peak
//! measured with the change that set it plus a small margin; that
//! commit's message names the peaks before and after. It is a bound on
//! memory, not a count.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_vars2 -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ast::Precision;
use yakogl::shaderc::online::mali::snir::{from_ir, lower_vars_to_ssa};
use yakogl::shaderc::online::{codegen, reflect, sema};
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The most `nir_lower_vars_to_ssa` may add, in bytes, on random.3's
/// vertex shader.
const ADDED: usize = 760_000;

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

/// Stage `stage` of the pair (`vs`, `fs`) at `at_ssa_owned`'s call of the pass.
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
    a.restart_peak();
    let held = a.peak();
    lower_vars_to_ssa::lower_vars_to_ssa(&mut sh).unwrap_or_else(|e| panic!("nir_lower_vars_to_ssa: {e:?}"));
    Measure { held, added: a.peak() - held }
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn lower_vars_to_ssa_adds_no_more_than_its_bound() {
    let mut r3_vs = None;
    for name in ["deqp_snir_scratch_r3", "deqp_snir_scratch_r23", "deqp_snir_scratch_r79"] {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        for (stage, label) in [(SHC_STAGE_VERTEX, "vertex"), (SHC_STAGE_FRAGMENT, "fragment")] {
            let m = measure(stage, &vs, &fs);
            println!("{name} {label}: the shader held {} bytes, nir_lower_vars_to_ssa added {}", m.held, m.added);
            if name == "deqp_snir_scratch_r3" && stage == SHC_STAGE_VERTEX {
                r3_vs = Some(m.added);
            }
        }
    }
    let added = r3_vs.expect("random.3's vertex shader was measured");
    assert!(added <= ADDED, "random.3 vertex: nir_lower_vars_to_ssa added {added} bytes, more than the bound {ADDED}");
}
