// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! structure constants, a whole structure's copy from a structure uniform
//! and an assignment of some lanes used as a value
//! (src/shaderc/online/nir/from_ir/aggregates.rs, aggregate_uniform.rs and
//! statements.rs), the three groups snir-remeasure5 found refused:
//!
//! - `const S s = S(vec4(1.5), 123);` (constant_expressions.complex_types
//!   `struct_*`, `nested_struct_*`): GLSL folds a `const` structure's
//!   initializer to its constant value, which ast_to_hir reads where it
//!   folds (glsl_const.rs, through `Origin::Whole`'s `konst`); a structure
//!   so read nowhere else is removed by GLSL's dead code, and one read
//!   elsewhere (`v.s.v.x`), or a structure of constants that is not
//!   `const` (`shape_ctor_const_vs`), is assigned its constant leaf by
//!   leaf, as `nir_lower_var_copies` and `nir_lower_vars_to_ssa` leave
//!   glsl_to_nir's copy of the constant's `const_temp`.
//! - `Light light = u_lights[ndx];` (light_amount `2dir`, `2omni`): one
//!   copy of the uniform array's element at its run-time index, split and
//!   lowered field by field, the index evaluated once.
//! - `(i.x += i.y) < i.z` (loops `do_while_*_iterations.vector_counter_*`,
//!   and `(t.yz += v.xw).y` in `shape_lanes_value_fs`): ast_to_hir's
//!   `assignment_tmp` of the written lanes, stored back through
//!   `ir_assignment::set_lhs`'s swizzles, and read as the value.
//!
//! Each program is the path's own (`product::compile_program` refuses
//! nothing of it) and Mesa 26.2.1's in words, FAU words and facts: without
//! a kept loop's pass counter (`mali_ref::route_without_loop_cap`)
//! byte-equal to the reference, and the product's program equal to it but
//! for that counter (`mali_ref::differences_members_but_cap`; the counter
//! is the back end's one deliberate deviation, docs/notes/mali-loop-board-
//! failures.md). The structure uniform's members are set in every draw
//! (`members_set`).
//!
//! The fixtures are `tests/fixtures/mali_snir_aggconst/<name>.{vert,frag,
//! expect.json}`: the dEQP pairs verbatim from the DEQP_ES2_PROGRAMS
//! harvest (tools/cts/deps.toml; the case is named in each `.license`),
//! `shape_*` written for this test, each `expect.json` drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_aggconst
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

/// Fixture `name` of `tests/fixtures/mali_snir_aggconst/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_aggconst");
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

/// Fixture `name` is the shader NIR path's, Mesa's words without the loop
/// cap, and the product's program Mesa's but for the cap's counter.
fn assert_taken_and_mesa(name: &str) {
    let r = load(name);
    {
        let _one = serial();
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    }
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences_members(&r, &plain, true);
    assert!(d.is_empty(), "{name}: without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members_but_cap(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference but for the loop cap:\n{}", d.join("\n"));
}

/// One test per fixture, named as it.
macro_rules! fixture {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$doc])*
            #[test]
            fn $name() {
                assert_taken_and_mesa(stringify!($name));
            }
        )*
    };
}

fixture! {
    struct_vertex,
    struct_fragment,
    nested_struct_vertex,
    nested_struct_fragment,
    light_2dir,
    light_2omni,
    do_while_constant_iterations_vector_counter_vertex,
    do_while_constant_iterations_vector_counter_fragment,
    do_while_uniform_iterations_vector_counter_vertex,
    do_while_uniform_iterations_vector_counter_fragment,
    do_while_dynamic_iterations_vector_counter_vertex,
    do_while_dynamic_iterations_vector_counter_fragment,
    shape_ctor_const_vs,
    shape_lanes_value_fs,
}
