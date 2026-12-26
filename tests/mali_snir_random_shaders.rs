// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the dEQP-GLES2 programs of `shaders.random.all_features.*`,
//! `shaders.random.texture.*` and `shaders.functions.misc.*` that the
//! slice `tools/cts/log/2026-12-24-t6-gles2-f8e9ebbd-snir` records as
//! refused. Seven of them already compiled on the path to Mesa's words;
//! two stopped in the translation (from_ir):
//!
//! - `random.all_features.fragment.22` has a dead expression statement
//!   `ivec3(-9, af, y).yxz * ab * aj - ...;` that reads the mediump local
//!   `float af = -4.25 * -0.5 * -0.5;`, once. GLSL's `lower_precision`
//!   puts `lowerp = f2f32(af)` before the statement (the int conversion
//!   reads the 16-bit variable at 32 bits); `do_dead_code_unlinked` drops
//!   the statement but keeps `lowerp`'s assignment (it counted the
//!   references first), and `do_tree_grafting`, the next pass, moves
//!   `af`'s right-hand side into it (glsl_parser_extras.cpp:2601-2602).
//!   The translation refused the graft ("a grafted local read by a matrix
//!   product"); now the read is `Chain::DeadLowerpGraft` and makes that
//!   `lowerp` statement with the grafted right-hand side
//!   (precision.rs `Tx::dead_lowerp_graft`).
//! - `functions.misc.argument_eval_order_2_fragment` calls
//!   `func(float(g = in0), modG(2), --g > 0, g)`. The front end reads the
//!   value of `g = in0` as a load of `g` right after the store; GLSL reads
//!   its own `assignment_tmp` (ast_to_hir.cpp `do_assignment`), which no
//!   later store writes. `defer_rhs` took the later `--g` store as one
//!   between the read and the argument's store and refused ("a right-hand
//!   side the IR computes ahead of a store to a local it reads"); an
//!   assignment's value is no longer such a read.
//!
//! The fixtures are `tests/fixtures/mali_snir_random_shaders/<name>.{vert,
//! frag,expect.json}`: each dEQP pair verbatim from the DEQP_ES2_PROGRAMS
//! harvest (tools/cts/deps.toml; the case is named in its `.license`), and
//! the two shapes cut out of them (`dead_lowerp_graft`,
//! `assign_value_args`), the `expect.json` drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_random_shaders
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_random_shaders/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_random_shaders");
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

/// The shader NIR path takes the program `name`, and through the back
/// end's entry points it is Mesa's words in every region.
fn mesa_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name} differs from its reference:\n{}", d.join("\n"));
}

/// `random.all_features.fragment.22`: the dead statement's `lowerp` takes
/// the grafted local's right-hand side.
#[test]
fn fragment_22_grafts_into_a_dead_statement_s_lowerp() {
    mesa_words("all_features_fragment_22");
}

/// The shape of fragment.22 alone: `float af = d * 2.0; ivec3(af, 1, 1);`.
#[test]
fn a_grafted_local_read_only_by_a_dead_statement_s_lowerp() {
    mesa_words("dead_lowerp_graft");
}

/// `functions.misc.argument_eval_order_2_fragment`: an argument that is an
/// assignment's value, then an argument that stores the same variable.
#[test]
fn argument_eval_order_2_reads_the_assignment_s_temporary() {
    mesa_words("argument_eval_order_2_fragment");
}

/// The shape of argument_eval_order_2 alone: `func(g = int(v_in0), --g)`.
#[test]
fn an_assignment_s_value_then_a_store_to_its_variable_in_the_arguments() {
    mesa_words("assign_value_args");
}

/// The other seven programs of the families the slice records as refused,
/// which the shader NIR path already compiled to Mesa's words.
#[test]
fn the_other_random_programs_give_mesa_s_words() {
    for name in [
        "all_features_fragment_17",
        "all_features_fragment_34",
        "all_features_fragment_45",
        "all_features_fragment_59",
        "all_features_fragment_76",
        "texture_fragment_41",
        "texture_fragment_62",
    ] {
        mesa_words(name);
    }
}
