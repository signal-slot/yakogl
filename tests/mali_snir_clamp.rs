// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path on `clamp` with constant bounds: GLSL's
//! opt_algebraic makes a highp one with a bound of 0.0 or 1.0 a saturate of
//! a min or a max (opt_algebraic.cpp:319-353), any other is a min of a max
//! (issue #34284).
//!
//! The references are `tools/mali/testdata/snir_clamp/<name>_{h,m}.{vert,
//! frag,expect.json}`: Mesa 26.2.1's words, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <out> --instrument shim`; `h` is
//! the program at highp, `m` at mediump.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_clamp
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
        let r = mali_ref::Reference::load(&format!("snir_clamp/{name}_{p}"));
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
    wide: "Bounds of 1.0 and 64.0.",
    below: "0.0 and a bound below 1.0.",
    above: "A bound above 0.0, and 1.0.",
    neg: "-1.0 and 1.0.",
    inner: "Both between 0.0 and 1.0.",
    big: "0.0 and a bound above 1.0.",
    low: "0.0 and a uniform.",
    high: "A uniform and 1.0.",
    lanes: "A bound of its own for each component.",
    expr: "The clamp of a product, in a product.",
    scal: "A scalar's clamp, made a vector.",
    one: "One component between -1.0 and 1.0.",
    onelow: "One component, a bound above 0.0, and 1.0.",
    point: "gl_PointSize in a vertex shader.",
}
