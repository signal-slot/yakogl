// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path on a clamp after a min or a max, as in
//! `max(min(a, b), 0.0)`. bi_opcodes.c gives FMAX.v2f16 and FMIN.v2f16 no
//! clamp, so at mediump the clamp is an instruction of its own; at highp it
//! folds into the min or max (issue #34284).
//!
//! The references are `tools/mali/testdata/snir_clampfold/<name>_{h,m}.{vert,
//! frag,expect.json}`: Mesa 26.2.1's words, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <out> --instrument shim`; `h` is
//! the program at highp, `m` at mediump.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_clamp_fold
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
        let r = mali_ref::Reference::load(&format!("snir_clampfold/{name}_{p}"));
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
    minmax: "The max of a min and 0.0.",
    maxmax: "The max of a max and 0.0.",
    local: "A local's max, clamped to 0.0 and 1.0.",
    three: "The same of three components.",
    lane: "One component.",
    dot: "One component, a min of a dot product.",
}
