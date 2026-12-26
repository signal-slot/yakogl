// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! structure and array parameters of the shader's own functions
//! (src/shaderc/online/mali/snir/from_ir/local_arrays.rs): the locals of
//! several slots `scope::owns` kept out of the path after #25304. Mesa
//! keeps the parameter one variable `param`, copies the argument's
//! variable to it and back whole, and reads and writes its fields and
//! elements through a dereference chain; `nir_split_var_copies`,
//! `nir_lower_var_copies`, `nir_split_struct_vars`,
//! `nir_lower_vars_to_ssa` and copy propagation then take it apart in the
//! pass order of the path.
//!
//! Each fixture is a dEQP-GLES2 program the path refused before with
//! "a local of several slots (an array, a struct, or a matrix written by
//! column)": it is now the path's own in both stages and Mesa 26.2.1's in
//! words, FAU words and facts.
//!
//! The fixtures are `tests/fixtures/mali_snir_localarray/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_localarray/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_localarray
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

/// Fixture `name` of `tests/fixtures/mali_snir_localarray/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_localarray");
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

/// Fixture `name` is the shader NIR path's (it refuses nothing of it), and
/// through the back end's entry points the program is byte-equal to Mesa's
/// words in every region.
fn assert_taken_and_mesa(name: &str) {
    assert_is_mesa(&load(name));
}

/// [`assert_taken_and_mesa`] of a reference read already.
fn assert_is_mesa(r: &mali_ref::Reference) {
    let _one = serial();
    let name = &r.name;
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(r, &pair);
            assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// `dEQP-GLES2.functional.shaders.struct.local.parameter_out_highp_fragment`:
/// `void modify (out S s)` writes both fields of its parameter, which the
/// call copies back to the caller's structure.
#[test]
fn a_structure_out_parameter() {
    assert_taken_and_mesa("struct_out_fs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.parameter_inout_highp_vertex`:
/// `void modify (inout S s)` in a vertex shader: the caller's structure
/// copied in, each field read and written, and copied back.
#[test]
fn a_structure_inout_parameter() {
    assert_taken_and_mesa("struct_inout_vs");
}

/// `dEQP-GLES2.functional.shaders.functions.array_arguments.
/// local_in_int_fragment`: `int func (in int a[4])` writes three elements
/// of its copy of a local array, one from another element, and returns
/// one; the caller's array is as it was.
#[test]
fn an_array_in_parameter_of_a_local() {
    assert_taken_and_mesa("array_in_local_fs");
}

/// `dEQP-GLES2.functional.shaders.functions.array_arguments.
/// global_in_bool_vertex`: `bool func (in bool a[4])` called with a global
/// array for its effect alone, in a vertex shader.
#[test]
fn an_array_in_parameter_of_a_global() {
    assert_taken_and_mesa("array_in_global_vs");
}

/// `float h(mat2 m)` whose body writes a column of its copy of a uniform
/// matrix from the other column (`m[0] = m[1];`), which the classifier
/// refused as "a local of several slots": the reference is
/// tests/mali_snir_localstruct.rs's shape, under tools/mali/testdata/.
#[test]
fn a_matrix_in_parameter_written_by_column() {
    assert_is_mesa(&mali_ref::Reference::load("deqp_snir_lstruct_shape_colwrite"));
}

/// An argument that is a 16-bit local (lower_precision passes it through a
/// 32-bit `lowerp`, converted element by element) is not refused as such
/// (tests/mali_snir_func_agg.rs holds its words): this program compiles, or
/// stops later, by another name.
#[test]
fn a_16_bit_array_argument_is_not_refused_as_such() {
    let _one = serial();
    const VS: &str = "attribute highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
    const HALF_ARRAY_FS: &str = "precision mediump float;\nuniform float u;\n\
        float func (float f[2]) { return f[1]; }\n\
        void main() { float x[2]; x[0] = u; x[1] = u * 2.0; float r = func(x); gl_FragColor = vec4(r, x[0], 0.0, 1.0); }\n";
    let v = path_verdict(VS, HALF_ARRAY_FS);
    assert!(!v.contains("a structure or array parameter whose argument is a 16-bit local"), "{v}");
    assert!(v == "ok" || v.starts_with("glsl_to_nir: "), "{v}");
}
