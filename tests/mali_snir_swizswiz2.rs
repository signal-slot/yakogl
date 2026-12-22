// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! a grafted local read through a swizzle of a swizzle, the shape left
//! after tests/mali_snir_swizswiz.rs. GLSL's opt_tree_grafting moves the
//! right-hand side of a local assigned and read once into its read
//! (opt_tree_grafting.cpp:117-141), so `ivec4 h = (j * j + i).qtsp; f =
//! h.zywx.q != g;` reads the tree through three `ir_swizzle`s: the store's
//! own (`.qtsp`), the inner one of the read (`.zywx`) and the reader's
//! (`.q`). glsl_to_nir makes each a `mov` (glsl_to_nir.cpp:2623-2628,
//! `nir_swizzle`). The translation refused the read with "a grafted local
//! read through a swizzle of a swizzle (not built)" (from_ir/alu.rs, the
//! `Chain::GraftRead` arm); now the grafted tree is made as before
//! (`grafted_rhs`, the store's `mov`), then the inner swizzle's `mov` of
//! it (`Tx::inner_swizzle`), which the reader's own swizzle reads.
//!
//! `vertex4` is the one dEQP-GLES2 program tools/mali/snir_deqp.py found
//! refused at a swizzle of a swizzle on the shader NIR path
//! (`random.all_features.vertex.4`), verbatim from the DEQP_ES2_PROGRAMS
//! harvest (tools/cts/deps.toml; the case is named in its `.license`).
//! The other three pairs are written for this test: the same read live
//! (its value reaches the varying), a grafted operation of a uniform read
//! in one lane, and a grafted sum read in four lanes through two four-lane
//! swizzles. Each `expect.json` is drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tests/fixtures/mali_snir_swizswiz2/<name> --instrument
//! shim`; `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_swizswiz2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Fixture `name` of `tests/fixtures/mali_snir_swizswiz2/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_swizswiz2");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// Fixture `name` is the shader NIR path's (it refuses nothing of it), and
/// through the back end's entry points it is Mesa's words in every region.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(&r, &pair);
            assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// `dEQP-GLES2.functional.shaders.random.all_features.vertex.4`: `ivec4 h
/// = (j * j + i).qtsp;` of two `const ivec4`s, read once as `h.zywx.q`.
#[test]
fn a_grafted_local_through_two_swizzles() {
    assert_taken_and_mesa("vertex4");
}

/// The same read whose value reaches the varying (`v_color = vec4(f)`).
#[test]
fn a_grafted_local_through_two_swizzles_read_live() {
    assert_taken_and_mesa("graft_const_live");
}

/// `vec4 h = (u * 2.0).wzyx;` of a uniform, read once as `h.zywx.y`: the
/// grafted product, the store's `mov`, the inner `mov`, the reader's lane.
#[test]
fn a_grafted_operation_through_two_swizzles_in_one_lane() {
    assert_taken_and_mesa("graft_uniform_scalar");
}

/// `vec4 h = (u + p).yxwz;` read once as `h.zywx.wzyx` in a product: two
/// four-lane swizzles of the grafted sum.
#[test]
fn a_grafted_operation_through_two_swizzles_in_four_lanes() {
    assert_taken_and_mesa("graft_sum_vector");
}
