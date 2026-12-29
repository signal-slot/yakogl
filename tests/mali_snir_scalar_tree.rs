// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path on a chain of products or sums that has a
//! vector and several scalars (`v * a * b * c`): GLSL's `do_rebalance_tree`
//! pairs them (`(v * a) * (b * c)`), and its `update_types` makes the pair
//! of scalars a scalar (opt_rebalance_tree.cpp:283-299; issue #34284).
//!
//! The references are `tools/mali/testdata/snir_bal/<name>_{h,m}.{vert,
//! frag,expect.json}`: Mesa 26.2.1's words, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <out> --instrument shim`; `h` is
//! the program at highp, `m` at mediump.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_scalar_tree
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(
    feature = "host-test",
    feature = "gpu-mali",
    feature = "shaderc-online",
    feature = "no-shader-table",
    feature = "mali-shader-nir"
))]

#[allow(dead_code)] /* each test target uses part of the module */ mod mali_ref;

/// The shader NIR path's own verdict on the program, without the old path
/// behind it: `ok` or its refusal.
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

/// `name` at both precisions: the shader NIR path takes the program, and
/// it is Mesa's words but for the kept loops' pass counter.
fn pinned(name: &str) {
    for p in ["h", "m"] {
        let r = mali_ref::Reference::load(&format!("snir_bal/{name}_{p}"));
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{}: the shader NIR path", r.name);
        let m = mali_ref::measure(&r.vs, &r.fs, Some(&r.json), mali_ref::Rule::Either);
        assert_eq!(m.verdict, "EQUAL", "{}: {}", r.name, m.detail);
    }
}

macro_rules! pins {
    ($($name:ident: $what:literal),* $(,)?) => {
        $(#[doc = $what]
        #[test]
        fn $name() {
            pinned(stringify!($name));
        })*
    };
}

pins! {
    two: "Two scalars after a vector: too short a chain to change.",
    three: "Three scalars after a vector.",
    same: "One scalar twice, after a constant.",
    lanes: "Two lanes of a vector uniform.",
    sum: "A sum.",
    front: "The scalars before the vector.",
    klast: "A scalar constant at the end.",
    kmid: "A scalar constant between them.",
    kvec: "A vector constant at the end.",
    ctor: "A scalar made a vector by its constructor.",
    swz: "A scalar made a vector by a swizzle.",
    five: "Vectors at both ends.",
    fall: "`o + d * t + 0.5 * g * t * t` in a vertex shader.",
}
