// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (`cfg(mali_snir)`, issue #11251) on a `?:`
//! nested in a constructor's argument: `intuni_uops`, whose blue channel is
//! `(u.x < u.y ? 0.25 : 0.0) + (u.x <= u.y ? 0.5 : 0.0)` in a `vec4(...)`.
//! Mesa evaluates every argument, each `?:`'s `if` with it, before the
//! constructor's assignments (ast_function.cpp:1528-1597), so both
//! comparisons run before the red channel is converted
//! (src/shaderc/online/nir/from_ir/cf.rs `ahead_of_constructors`).
//!
//! The reference is `tools/mali/testdata/intuni_uops.expect.json` (Mesa
//! 26.2.1), compared whole by `tests/mali_ref` under the rule `either` of
//! tools/mali/route.sh. A report-es2 build leaves the file out: the pair is
//! GLSL ES 3.00, which the ES 2.0 profile refuses at its `#version`.
//!
//! The arguments keep the source's order: a `?:` that reads what an
//! argument before it assigns goes after the assignment, and a later `?:`
//! does not overtake it. Such a constructor compiles to the words of the
//! program that has each argument in a local of its own.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_snir_ctor_select
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir, not(feature = "report-es2")))]
mod mali_ref;

#[test]
fn intuni_uops_is_mesa_s_words() {
    let r = mali_ref::Reference::load("intuni_uops");
    let m = mali_ref::measure(&r.vs, &r.fs, Some(&r.json), mali_ref::Rule::Either);
    assert_eq!(m.verdict, "EQUAL", "intuni_uops: {}", m.detail);
}

/// The digest of the fragment shader whose `main` is `body`, `y` a local.
fn digest(body: &str) -> String {
    let vs = "#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform float x, z, u, w;\nout vec4 o;\nvoid main() {{ float y = u; {body} }}\n"
    );
    mali_ref::compile_pair(vs, &fs).unwrap_or_else(|e| panic!("{body}: {e}")).digest()
}

#[test]
fn a_select_does_not_overtake_one_that_reads_an_assignment() {
    for (assign, op) in [("y = z", "+"), ("y += z", "*")] {
        let (s, t) = ("(y > 0.0 ? x : w)", "(u > 0.5 ? z : w)");
        let nested = digest(&format!("o = vec4(x, w, {assign}, {s} {op} {t});"));
        let set = format!("float b = ({assign});");
        let (s, t) = (format!("float s = {s};"), format!("float t = {t};"));
        let end = format!("o = vec4(x, w, b, s {op} t);");
        assert_eq!(nested, digest(&format!("{set} {s} {t} {end}")), "{assign}: the source's order");
        assert_ne!(nested, digest(&format!("{t} {set} {s} {end}")), "{assign}: the order shows in the words");
    }
}
