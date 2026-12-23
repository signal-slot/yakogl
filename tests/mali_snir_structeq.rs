// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! `==` and `!=` of structure uniforms: the four dEQP-GLES2 programs
//! `shaders.struct.uniform.{equal,not_equal}_{vertex,fragment}`. Mesa's
//! GLSL-to-NIR lowering of an aggregate compare is one compare per member,
//! joined with iand (`==`) or ior (`!=`).
//!
//! The fixtures are `tests/fixtures/mali_snir_structeq/<name>.{vert,frag,
//! expect.json}`: the dEQP programs verbatim from the DEQP_ES2_PROGRAMS
//! harvest, `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! <prefix> --instrument shim`; `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_structeq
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

/// Fixture `name` of `tests/fixtures/mali_snir_structeq/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_structeq");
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
/// path). The default path is not asked here: its record, not the path's,
/// fills those words.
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
}

/// dEQP-GLES2.functional.shaders.struct.uniform.equal_vertex.
#[test]
fn equal_vertex() {
    assert_taken_and_mesa("equal_vertex");
}

/// dEQP-GLES2.functional.shaders.struct.uniform.equal_fragment.
#[test]
fn equal_fragment() {
    assert_taken_and_mesa("equal_fragment");
}

/// dEQP-GLES2.functional.shaders.struct.uniform.not_equal_vertex.
#[test]
fn not_equal_vertex() {
    assert_taken_and_mesa("not_equal_vertex");
}

/// dEQP-GLES2.functional.shaders.struct.uniform.not_equal_fragment.
#[test]
fn not_equal_fragment() {
    assert_taken_and_mesa("not_equal_fragment");
}
