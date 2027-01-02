// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! whole-aggregate selections and copies between locals
//! (src/shaderc/online/nir/from_ir/aggregate_select.rs).
//!
//! Measured with `tools/mali/snir_deqp.py --no-mesa` on the 10599
//! programs of the DEQP_ES2_PROGRAMS harvest: no dEQP-GLES2 program has a
//! `?:` whose operands are structures, arrays or matrices (every `?:` of
//! the harvest selects a scalar or a vector), so nothing of that kind is
//! refused. The whole-aggregate copy between locals the path refused is
//! one shape, "a structure assigned whole once and copied whole once
//! (GLSL grafts it: not built)": `S s = S(..); t = s;` (and a structure
//! argument of a function, which GLSL's inlining copies whole to the
//! parameter), in `functions.datatypes.float_struct_vertex` and
//! `_fragment`. GLSL's tree grafting (opt_tree_grafting.cpp:348-367)
//! moves the right-hand side of `s`, the constructor's `record_ctor`, to
//! its one other dereference: `s` is gone and `t = record_ctor` is copied
//! at `t = s`'s place, split field by field by `nir_split_var_copies`.
//!
//! The fixtures are `tests/fixtures/mali_snir_aggsel/<name>.{vert,frag,
//! expect.json}`, each `expect.json` drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tests/fixtures/mali_snir_aggsel/<name> --instrument
//! shim` (Mesa 26.2.1's G610 drm-shim); `tests/mali_ref` does the
//! compare. `float_struct_*` are the dEQP programs verbatim (the case is
//! named in each `.license`); `shape_copy_*` are the shape alone, a copy
//! after the declaration in a vertex shader and a declaration's
//! initialiser in a fragment shader.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_aggsel
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
use crate::mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

/// Fixture `name` of `tests/fixtures/mali_snir_aggsel/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_aggsel");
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

/// The shader NIR path's own program of `vs` and `fs`, or its refusal.
fn path_program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let p = match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// Fixture `name` is taken by the shader NIR path with Mesa's words (every
/// region but the FAU words, which the product's record fills after the
/// path), and through the back end's entry points it is Mesa's words in
/// every region.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    match path_program(&r.vs, &r.fs) {
        Ok(pair) => {
            let d: Vec<String> =
                mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
            assert!(d.is_empty(), "{name}: the path differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the shader NIR path refuses: {e}"),
    }
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(&r, &pair);
            assert!(d.is_empty(), "{name}: the product differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the product refuses the pair: {e}"),
    }
}

/// tools/mali/testdata/g310/structure_copy: `S q = S(1.0, 2.0); S k = q;`,
/// where GLSL grafts the constant (there is no `record_ctor`), and the
/// copy in other places; product_bifrost_tests.rs holds the same programs to
/// Mesa's words for the G31.
#[test]
fn copies_of_a_constant_structure() {
    crate::compare_order::programs_are_mesa_s("structure_copy");
}

/// tools/mali/testdata/g310/matrix_member: a matrix that is a member of a
/// structure, written whole, by column or at a run-time index and read each
/// way, is a part of the structure's one variable (issue #37628);
/// product_bifrost_tests.rs holds the same programs to Mesa's words for the
/// G31.
#[test]
fn a_matrix_member_is_one_memory() {
    crate::compare_order::programs_are_mesa_s("matrix_member");
}

/// The same of arrays and of a matrix that is not square, GLSL ES 3.00's.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_matrix_element_is_one_memory() {
    crate::compare_order::programs_are_mesa_s("matrix_member_es3");
}

/// tools/mali/testdata/v7/lane_value: an assignment to some lanes of a
/// vector that is a structure's member, an array's element or both, its
/// value read: in a declaration, an argument, a condition, a chain of
/// assignments, and with `+=` and a swizzle. The lanes are written to the
/// member's own place.
///
/// Revert check: with the variable's place in `assign_tmp_lanes`
/// (nir/from_ir/statements.rs) the compiler panics on the first of them, as
/// a member has no variable of its own (issue #38021).
#[test]
fn a_lane_s_assignment_as_a_value_is_mesa_s() {
    crate::compare_order::programs_are_mesa_s("lane_value");
}

/// The same in GLSL ES 3.00 (tools/mali/testdata/v7/lane_value_es3), with
/// vectors of integers.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_lane_s_assignment_as_a_value_is_mesa_s() {
    crate::compare_order::programs_are_mesa_s("lane_value_es3");
}

/// `functions.datatypes.float_struct_vertex`: `Pos p = Pos(in0.x, ..)`
/// passed to `func(Pos p)`, whose inlined parameter is `p`'s one copy.
#[test]
fn float_struct_vertex() {
    assert_taken_and_mesa("float_struct_vertex");
}

/// `functions.datatypes.float_struct_fragment`, the same in a fragment
/// shader (mediump).
#[test]
fn float_struct_fragment() {
    assert_taken_and_mesa("float_struct_fragment");
}

/// `S s = S(..); S t; t = s;` in a vertex shader.
#[test]
fn a_copy_after_the_declaration() {
    assert_taken_and_mesa("shape_copy_vs");
}

/// `S s = S(..); S t = s;` in a fragment shader (mediump).
#[test]
fn a_copy_in_a_declaration() {
    assert_taken_and_mesa("shape_copy_fs");
}
