// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on a matrix product
//! whose matrix is a constructor written in it (`mat3(u[0].xyz, u[1].xyz,
//! u[2].xyz) * v`, src/shaderc/online/nir/from_ir/mat_ctor.rs
//! `product_ctors`), on a product inside a local that is read once, in an
//! operation or in a look-up's coordinate (glsl_ir.rs `held_product`), on a
//! call of a one-opcode built-in that another built-in's body reads twice
//! (call.rs `retval_args`), and on a declaration nothing names. The shapes are
//! those of a 2D renderer's transforms, scissor and rounded rectangle
//! (FemtoVG's fragment shader, with which Slint draws).
//!
//! Each `tests/fixtures/mali_snir_ctor_product/<name>.expect.json` is Mesa
//! 26.2.1's, drawn with `tools/mali/deqp_ref.sh <vert> <frag> <out>
//! --instrument shim`. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_ctor_product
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

/// Fixture `name` of `tests/fixtures/mali_snir_ctor_product/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_ctor_product");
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
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(&r, &pair);
            assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// The product read in place, its vector a constructor too: GLSL makes the
/// matrix's columns first.
#[test]
fn ctor_plain() {
    assert_taken_and_mesa("ctor_plain");
}

/// The product in a local's right-hand side, read once.
#[test]
fn ctor_grafted() {
    assert_taken_and_mesa("ctor_grafted");
}

/// The product's local passed to a function, in an `if` that returns.
#[test]
fn ctor_argument() {
    assert_taken_and_mesa("ctor_argument");
}

/// After a return before the function's end.
#[test]
fn ctor_before_end() {
    assert_taken_and_mesa("ctor_before_end");
}

/// In a look-up's coordinate, divided.
#[test]
fn ctor_look_up() {
    assert_taken_and_mesa("ctor_look_up");
}

/// A uniform matrix's product inside `abs`, in a local read once.
#[test]
fn uniform_grafted() {
    assert_taken_and_mesa("uniform_grafted");
}

/// A uniform matrix's product that is the coordinate's local.
#[test]
fn uniform_look_up() {
    assert_taken_and_mesa("uniform_look_up");
}

/// The same, divided, the texel changed after.
#[test]
fn uniform_look_up_divided() {
    assert_taken_and_mesa("uniform_look_up_divided");
}

/// `max(a, b) + length(max(p, 0.0))`: the inner `max` is a statement ahead of
/// the expression, so ahead of the other `max` too.
#[test]
fn sibling_call() {
    assert_taken_and_mesa("sibling_call");
}

/// The signed distance of a box: the other operand nested.
#[test]
fn sibling_call_nested() {
    assert_taken_and_mesa("sibling_call_nested");
}

/// A local only code after `return;` names.
#[test]
fn unnamed_declaration() {
    assert_taken_and_mesa("unnamed_declaration");
}

/// What is not built is refused by name: a constructor of a computed column,
/// and a product written in the look-up itself.
#[test]
fn the_other_forms_are_refused() {
    let _one = serial();
    const VS: &str = "attribute highp vec4 a_position;\nvarying highp vec2 p;\nvoid main() { p = a_position.xy; gl_Position = a_position; }\n";
    let fs = |body: &str| {
        format!(
            "precision highp float;\nuniform vec4 u[3];\nuniform mat3 m;\nuniform sampler2D t;\nvarying vec2 p;\n\
             void main() {{ {body} }}\n"
        )
    };
    let v = path_verdict(VS, &fs("gl_FragColor = vec4(mat3(u[0].xyz * 2.0, u[1].xyz, u[2].xyz) * vec3(p, 1.0), 1.0);"));
    assert_ne!(v, "ok");
    let v = path_verdict(VS, &fs("gl_FragColor = texture2D(t, (m * vec3(p, 1.0)).xy);"));
    assert!(v.contains("a matrix product inside a look-up's argument"), "{v}");
}
