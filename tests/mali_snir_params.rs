// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! parameters of the shader's own functions that Mesa's inlining
//! (`gl_nir_inline_functions`, `nir_inline_functions`) reads where the
//! front end has no read (src/shaderc/online/nir/from_ir/user_calls.rs):
//!
//! - an `int` parameter that indexes an array of one element at run time
//!   (`u_lights[ndx]` of `uniform Light u_lights[1]`, dEQP-GLES2
//!   light_amount.1dir and 1omni): the front end reads element 0 and makes
//!   no compare (lower.rs `select_among`), so no operation takes the read;
//!   the `load_deref` of `param` that glsl_to_nir's `deref_array` reads
//!   stays, unread. The path refused it with "a parameter's read no
//!   operation takes".
//! - a parameter that holds a sampler (a structure uniform with a
//!   `sampler2D` member, shaders.struct.uniform.sampler_in_function_arg_*):
//!   glsl_to_nir makes no `param`, the call's parameter is the uniform's
//!   deref, which inlining puts where the body reads it, before
//!   `nir_lower_samplers`. The front end binds the parameter to the
//!   uniform by name, so the body's look-up is the uniform's own. The path
//!   refused it with "a sampler parameter (glsl_to_nir derefs its uniform
//!   at the call; not built)".
//!
//! The fixtures are `tests/fixtures/mali_snir_params/<name>.{vert,frag,
//! expect.json}`, each `expect.json` drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tests/fixtures/mali_snir_params/<name> --instrument shim`
//! (gl_ref.py sets the structure uniforms' members, so the FAU words are
//! compared against those values: [`mali_ref::differences_members`]).
//! `light_amount_*` and `sampler_in_*` are dEQP programs verbatim (the case
//! is named in each `.license`); the others are pairs reduced from them.
//! The light_amount programs copy a whole structure uniform element
//! (`Light light = u_lights[ndx]`), and `sampler_in_array_function_arg_*`
//! leaves a structure's sampler unread, which the path may refuse at a
//! step of its own: for those the test checks that the parameter is no
//! longer what the path refuses and that the program compiles to Mesa's
//! words. `*_members` are the light_amount programs with each member read
//! through the index itself, taken by the path and Mesa 26.2.1's in words,
//! FAU words and facts.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_params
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

/// Fixture `name` of `tests/fixtures/mali_snir_params/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_params");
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
/// Mesa's words in every region, its structure uniforms' members at the
/// values gl_ref.py set.
fn assert_mesa(r: &mali_ref::Reference) {
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences_members(r, &pair, true);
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

/// Fixture `name` gets past the parameter (the path's verdict names none
/// of `refusals`), and is Mesa's words.
fn assert_past(name: &str, refusals: &[&str]) {
    let _one = serial();
    let r = load(name);
    let v = path_verdict(&r.vs, &r.fs);
    for x in refusals {
        assert!(!v.contains(x), "{name}: {v}");
    }
    assert_mesa(&r);
}

/// The parameter refusal of an index into an array of one.
const INDEX_REFUSAL: &[&str] = &["a parameter's read no operation takes"];

/// `f(i, n)` with `u_lights[ndx]` of an array of one in the body, called
/// in a loop: the parameter's read stays, unread.
#[test]
fn an_index_parameter_of_an_array_of_one() {
    assert_taken_and_mesa("index_param_array_of_one");
}

/// light_amount.1dir and 1omni with each member read through the index:
/// an array of one light, a nested call (`computeAttenuation`) in 1omni.
#[test]
fn light_amount_of_one_light() {
    assert_taken_and_mesa("light_1dir_members");
    assert_taken_and_mesa("light_1omni_members");
}

/// The dEQP light_amount programs of one light themselves: the index
/// parameter is no longer the path's refusal, and the program is Mesa's
/// words.
#[test]
fn the_light_amount_programs_get_past_the_index_parameter() {
    assert_past("light_amount_1dir", INDEX_REFUSAL);
    assert_past("light_amount_1omni", INDEX_REFUSAL);
}

/// A structure uniform with a sampler passed to a structure parameter, in
/// a vertex and in a fragment shader: the look-up is the uniform's.
#[test]
fn a_sampler_parameter() {
    assert_taken_and_mesa("sampler_in_function_arg_vertex");
    assert_taken_and_mesa("sampler_in_function_arg_fragment");
}

/// An array of such structures passed whole: the parameter is no longer
/// the path's refusal, and the program is Mesa's words.
#[test]
fn a_sampler_array_parameter_gets_past_the_parameter() {
    assert_past("sampler_in_array_function_arg_fragment", &["a sampler parameter"]);
}
