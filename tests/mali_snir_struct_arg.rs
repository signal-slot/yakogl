// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path on a structure passed to a function whose
//! argument is a uniform: `f(l)`, `f(l[i])`, a member of a uniform
//! structure. glsl_to_nir copies the argument to the parameter
//! (`nir_copy_deref`), and the parameter's reads become the uniform's
//! (issue #34284).
//!
//! The references are `tools/mali/testdata/snir_arg/<name>_{h,m}.{vert,frag,
//! expect.json}`: Mesa 26.2.1's words, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <out> --instrument shim`; `h` is
//! the program at highp, `m` at mediump.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_struct_arg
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
        let r = mali_ref::Reference::load(&format!("snir_arg/{name}_{p}"));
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
    one: "A whole uniform structure.",
    elem: "Two elements of an array, at constant indices.",
    counter: "An element at the counter of an unrolled loop.",
    uidx: "An element at a uniform index.",
    expr: "An element at a computed index.",
    loopparm: "An element at an index that is a parameter itself.",
    nest: "The parameter passed on to another function.",
    writ: "A parameter the function writes: the uniform keeps its value.",
    two: "Two structures of different types in one call.",
    memb: "A member that is a structure.",
    cond: "A call on each side of an `if`.",
}

/// The shapes the shader NIR path leaves to the old one, with the path's
/// refusal: an index the call's next argument writes, a structure with an
/// array member, an element at the parameter of a function that returns the
/// call's value (`return f(l[k], n)`). The old path gives Mesa's words at
/// highp.
#[test]
fn what_the_path_refuses() {
    for (name, why) in [
        ("inc", "a parameter's argument at an index a later argument writes"),
        ("arr", "a copy of a whole structure that is no local's"),
        ("parm", "a copy of a whole structure that is no local's, or whose reads are read again"),
    ] {
        let r = mali_ref::Reference::load(&format!("snir_arg/{name}_h"));
        let got = path_verdict(&r.vs, &r.fs);
        assert!(got.contains(why), "{}: {got}", r.name);
        let m = mali_ref::measure(&r.vs, &r.fs, Some(&r.json), mali_ref::Rule::Either);
        assert_eq!(m.verdict, "EQUAL", "{}: {}", r.name, m.detail);
    }
}
