// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `uniform_api.random.3`, `.23` and `.79` (samplers in nested
//! arrays of structures) in the product's scratch (`store::SCRATCH_BYTES`),
//! plan #543 item snir-arena-pin2.
//!
//! None of the three is pinned yet: each runs out of the scratch. In a
//! larger arena the path gives Mesa's words for them
//! (tests/mali_snir/struct_uniform.rs, tests/mali_snir_ubo_loads.rs). What
//! holds the runs' peaks: for `.3` and `.79` the translation of the vertex
//! shader (`from_ir::shader_of_keyed` and the pack after it,
//! snir/product.rs `at_ssa_keyed`), for `.23` `nir_opt_copy_prop_vars` on
//! the fragment shader in the passes ahead of the link
//! (snir/product.rs `ahead_of_link`).
//!
//! What this test holds, before and after those are removed: the scratch is
//! the one stop a program may meet, and a program the path compiles in it
//! is Mesa's through the back end's entry points (glCompileShader,
//! glLinkProgram). The sources and references are
//! `tools/mali/testdata/deqp_snir_suni_rnd<n>.{vert,frag,expect.json}`
//! (the same texts as `deqp_snir_scratch_r<n>`, drawn with the structure
//! uniforms' members set).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_aoa_arena -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliError;
use yakogl::shaderc::online::store;

/// The programs' references (`uniform_api.random.<n>`).
const PROGRAMS: &[&str] = &["deqp_snir_suni_rnd3", "deqp_snir_suni_rnd23", "deqp_snir_suni_rnd79"];

/// `product::compile_program` in the product's scratch: the runs' peak in
/// bytes, None when the scratch ran out, or any other refusal.
fn in_the_product_s_scratch(vs: &str, fs: &str) -> Result<Option<usize>, String> {
    let _keep = store::begin_keep().expect("no compile holds the keep arena");
    store::with_scratch(|a| {
        let mark = a.used();
        let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
        let v = match product::compile_program(src, a) {
            Ok(p) => Ok(Some(p.scratch_peak)),
            Err(PassError::Mali(MaliError::OutOfScratch)) => Ok(None),
            Err(PassError::Refused { pass, shape }) => Err(format!("{pass}: {shape}")),
            Err(PassError::Mali(e)) => Err(e.message().to_string()),
        };
        // SAFETY: nothing made after `mark` is read again: the verdict is
        // a number or a String, and the program is dropped unread.
        unsafe { a.reset_to(mark) };
        v
    })
    .expect("no compile holds the scratch")
}

#[test]
fn a_program_that_fits_the_product_s_scratch_is_mesa_s_words() {
    let _one = store::test_lock();
    let mut broken = Vec::new();
    for name in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match in_the_product_s_scratch(&r.vs, &r.fs) {
            Ok(None) => println!("{name}: out of the product's scratch of {} bytes", store::SCRATCH_BYTES),
            Ok(Some(peak)) => {
                println!("{name}: the runs' peak {peak} bytes of {} bytes", store::SCRATCH_BYTES);
                match mali_ref::compile_pair(&r.vs, &r.fs) {
                    Ok(pair) => {
                        let d = mali_ref::differences_members(&r, &pair, true);
                        if !d.is_empty() {
                            broken.push(format!("{name}: differs from its reference:\n  {}", d.join("\n  ")));
                        }
                    }
                    Err(e) => broken.push(format!("{name}: the pair is refused: {e}")),
                }
            }
            Err(e) => broken.push(format!("{name}: the path stops elsewhere than the scratch: {e}")),
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
