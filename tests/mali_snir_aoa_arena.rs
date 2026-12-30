// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `uniform_api.random.3`, `.23` and `.79` (samplers in nested
//! arrays of structures) in the product's scratch (`store::SCRATCH_BYTES`),
//! plan #543 item snir-arena-pin2.
//!
//! `.79` must fit: the translation takes each call's variables to SSA as it
//! builds the call (plan #630 item arena-ssa), and its run fits with little
//! to spare. `.3` and `.23` do not fit yet and are not pinned: each runs
//! out of the scratch. In a larger arena the path gives Mesa's words for
//! them (tests/mali_snir/struct_uniform.rs, tests/mali_snir_ubo_loads.rs).
//! What holds their runs' peaks is the translation, of the vertex shader
//! for `.3` and of the fragment shader for `.23`
//! (tests/mali_snir_arena_ssa.rs).
//!
//! What this test holds: the scratch is the one stop a program not yet
//! pinned may meet, a pinned one fits, and a program the path compiles in
//! the scratch is Mesa's through the back end's entry points
//! (glCompileShader, glLinkProgram). The sources and references are
//! `tools/mali/testdata/deqp_snir_suni_rnd<n>.{vert,frag,expect.json}`
//! (the same texts as `deqp_snir_scratch_r<n>`, drawn with the structure
//! uniforms' members set).
//!
//! The board image's configuration adds the feature `report-es2`, run by
//! hand: there the vertex stage of a shader that reads a cube is not
//! compared (tests/mali_snir/es2.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_aoa_arena -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;
/* `routed` is for the modules of tests/mali_snir/ */
#[allow(dead_code)]
#[path = "mali_snir/es2.rs"]
mod es2;

use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliError;
use yakogl::shaderc::online::store;

/// The programs' references (`uniform_api.random.<n>`), and whether each
/// must fit the product's scratch.
const PROGRAMS: &[(&str, bool)] =
    &[("deqp_snir_suni_rnd3", false), ("deqp_snir_suni_rnd23", false), ("deqp_snir_suni_rnd79", true)];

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
fn a_program_that_fits_the_product_s_scratch_is_mesa_s_words_and_79_fits() {
    let _one = store::test_lock();
    let mut broken = Vec::new();
    for &(name, must_fit) in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match in_the_product_s_scratch(&r.vs, &r.fs) {
            Ok(None) => {
                println!("{name}: out of the product's scratch of {} bytes", store::SCRATCH_BYTES);
                if must_fit {
                    broken.push(format!("{name}: out of the product's scratch, which it must fit"));
                }
            }
            Ok(Some(peak)) => {
                println!("{name}: the runs' peak {peak} bytes of {} bytes", store::SCRATCH_BYTES);
                match mali_ref::compile_pair(&r.vs, &r.fs) {
                    Ok(pair) => {
                        let d = es2::compared(&r, mali_ref::differences_members(&r, &pair, true));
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
