// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! matrix parameters of the shader's own functions whose argument is an
//! element of a uniform matrix array, `compare_mat4(u_var[1], ...)` of
//! the dEQP-GLES2 uniform_api cases
//! (src/shaderc/online/nir/from_ir/matrix_params.rs). The path refused
//! them with "a matrix argument that is a structure's member, an array's
//! element or an expression". glsl_to_nir makes the parameter one
//! variable `param` and `nir_copy_deref(param, u_var[1])`, which
//! `nir_lower_var_copies` makes a load and a store per column; a mediump
//! array (stored at 16 bits) passed to the 32-bit parameter goes first
//! through lower_precision's `lowerp`, assigned `f162f(u_var[1])` column
//! by column.
//!
//! The fixtures are `tests/fixtures/mali_snir_matparam/<name>.{vert,frag,
//! expect.json}`, each `expect.json` drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tests/fixtures/mali_snir_matparam/<name> --instrument
//! shim`; `tests/mali_ref` does the compare. `basic_array_mat4_*` are
//! dEQP programs verbatim (the case is named in each `.license`): their
//! comparison `abs(a - b) < 0.05 ? 1.0 : 0.0` is a built-in's call in an
//! if's condition, which the path does not take yet, so the test checks
//! that the matrix argument is no longer what it refuses and that the
//! program still compiles to Mesa's words. `element_*` are pairs of the
//! same form without that comparison: the path's own in both stages, and
//! Mesa 26.2.1's in words, FAU words and facts.
//!
//! `local_array_element_*` pass an element `a[k]` of a local array of
//! highp matrices (snir-matparam-member): glsl_to_nir copies it to `param`
//! through the array's deref chain, `nir_copy_deref(param, a[k])` after
//! `param`'s `deref_var`, which the path builds from the slot's chain
//! (`Element::Local` in matrix_params.rs). The same copy takes a local
//! structure's matrix member once the front end lowers one (it refuses
//! "a struct member that is a matrix" today). A structure uniform's
//! member is its chain's copy (`Element::Member`, tests/mali_snir_structuni.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_matparam
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
use crate::mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

/// Fixture `name` of `tests/fixtures/mali_snir_matparam/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_matparam");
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

/// Through the back end's entry points the program is byte-equal to
/// Mesa's words in every region.
fn assert_mesa(r: &mali_ref::Reference) {
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(r, &pair);
            assert!(d.is_empty(), "{}: differs from its reference:\n{}", r.name, d.join("\n"));
        }
        Err(e) => panic!("{}: the pair is refused: {e}", r.name),
    }
}

/// Fixture `name` is the shader NIR path's (it refuses nothing of it), and
/// Mesa's words.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    assert_mesa(&r);
}

/// A mediump `mat4` array's element passed to a mediump `mat4` parameter
/// in a vertex shader, as `basic_array.mat4_vertex` does: the element is
/// 16-bit, the parameter 32-bit, so `lowerp` (from a `flattening_tmp` of
/// `f162f` of each column of `u_var[1]`) is copied to `param`.
#[test]
fn a_mediump_element_in_a_vertex_shader() {
    assert_taken_and_mesa("element_mat4_vs");
}

/// The same in a fragment shader, as `basic_array.mat4_fragment` does,
/// the parameter read by column.
#[test]
fn a_mediump_element_in_a_fragment_shader() {
    assert_taken_and_mesa("element_mat4_fs");
}

/// The dEQP programs themselves: the matrix argument is no longer the
/// path's refusal (their comparison is what stops it now), and the
/// program is Mesa's words.
#[test]
fn the_deqp_programs_get_past_the_matrix_argument() {
    let _one = serial();
    for name in ["basic_array_mat4_vertex", "basic_array_mat4_fragment"] {
        let r = load(name);
        let v = path_verdict(&r.vs, &r.fs);
        assert!(!v.contains("a matrix argument"), "{name}: {v}");
        assert_mesa(&r);
    }
}

/// A highp array's element passed to a mediump parameter: GLSL keeps a
/// function's parameter at 32 bits, so the element is copied directly
/// here too.
#[test]
fn a_highp_element_to_a_mediump_parameter() {
    assert_taken_and_mesa("element_highp_to_mediump_vs");
}

/// An element of a local array of highp `mat2`s passed to a `mat2`
/// parameter, beside a column read of another element.
#[test]
fn a_local_array_element() {
    assert_taken_and_mesa("local_array_element_mat2");
}

/// Two elements of a local array of highp `mat3`s, each passed to a
/// `mat3` parameter, the array filled from a uniform array's elements.
#[test]
fn local_array_elements_of_mat3() {
    assert_taken_and_mesa("local_array_element_mat3");
}

/// A structure uniform's member passed to a matrix parameter is taken
/// now (from_ir/struct_uniforms.rs; tests/mali_snir_structuni.rs compares
/// a program of it with Mesa's words): the path does not stop at it.
#[test]
fn a_structure_uniform_s_member_is_taken() {
    let _one = serial();
    const FS: &str = "varying mediump float v;\nvoid main() { gl_FragColor = vec4(v, v, v, 1.0); }\n";
    const STRUCT_VS: &str = "attribute highp vec4 a_position;\nvarying mediump float v;\n\
        struct S { mediump mat2 m; };\nuniform S u;\n\
        mediump float pick (mediump mat2 a) { return a[1].x - a[0].y; }\n\
        void main() { gl_Position = a_position; v = a_position.x * pick(u.m); }\n";
    let v = path_verdict(STRUCT_VS, FS);
    assert!(!v.contains("structure uniform"), "{v}");
}

/// tools/mali/testdata/g310/matrix_element_copy: an element of a matrix
/// uniform array or a structure uniform's member, assigned to a matrix
/// variable or passed to a function.
#[test]
fn an_element_copied_to_a_matrix() {
    crate::compare_order::programs_are_mesa_s("matrix_element_copy");
}
