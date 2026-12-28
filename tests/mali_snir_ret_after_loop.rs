// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the two dEQP-GLES2 `shaders.functions.control_flow.
//! return_after_loop_sequence` programs (vertex and fragment): `func` runs
//! two loops in a row, the second starting from the first one's counter,
//! and returns after them. Each program is Mesa's words but for the kept
//! loop's pass counter.
//!
//! Mesa unrolls the first loop and keeps the second (its start, the first
//! loop's final counter, is known only after the unroll). The product keeps
//! a hidden pass counter on every kept loop, the back end's one deliberate
//! deviation from Mesa (docs/notes/mali-loop-board-failures.md, "The fix: a
//! pass counter on every kept loop"). That counter is what makes the
//! product's words differ here: its start is the last word before the loop,
//! so it carries the `.reconverge` that Mesa puts on the counter's
//! `IADD_IMM`, and its compare with 0 feeds the exit test's `ICMP_OR` as
//! the third source, which shifts the loop's registers and branch offsets.
//! Without the counter ([`mali_ref::route_without_loop_cap`]) the program
//! is Mesa's in every region. Each test pins both: the program without the
//! counter is byte-equal to the reference, and the product's is longer by
//! the counter's words only (3 or 4 for the one kept loop, as
//! [`mali_ref::assert_capped`] counts them).
//!
//! The fixtures are `tests/fixtures/mali_snir_ret_after_loop/<name>.{vert,
//! frag,expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case and the program are named in each
//! `.license`), the `expect.json` drawn with `tools/mali/deqp_ref.sh <vert>
//! <frag> tests/fixtures/mali_snir_ret_after_loop/<name> --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_ret_after_loop
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_ret_after_loop/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_ret_after_loop");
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

/// The words of both stages that are not padding.
fn words(p: &mali_ref::Pair) -> usize {
    p.vs.code.iter().chain(&p.fs.code).filter(|&&w| w != 0).count()
}

/// The shader NIR path takes the program; without the pass counter it is
/// Mesa's words in every region, and the product's program differs from
/// Mesa's by the one kept loop's counter only.
fn pinned(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path has the loop cap's switch")
        .program
        .unwrap_or_else(|e| panic!("the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences(&r, &plain);
    assert!(d.is_empty(), "without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    assert!(!mali_ref::differences(&r, &pair).is_empty(), "byte-equal to its reference: no loop cap in it");
    let more = words(&pair) - words(&plain);
    assert!((3..=4).contains(&more), "{more} words more than without the loop cap, one kept loop");
}

#[test]
fn control_flow_return_after_loop_sequence_fragment() {
    pinned("control_flow_return_after_loop_sequence_fragment");
}

#[test]
fn control_flow_return_after_loop_sequence_vertex() {
    pinned("control_flow_return_after_loop_sequence_vertex");
}
