// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_stateq_uniform_types_*`
//! reference (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert>
//! <frag> <prefix> --instrument shim`) against the Mali online compiler:
//! the programs of `dEQP-GLES2.functional.state_query.shader.
//! program_active_uniform_types`, which failed on the OK3572-C at 02d37ba7
//! with "got invalid value" (slice
//! `tools/cts/log/2026-12-14-ok3572-gles2-S1a-02d37ba7/`, row T6S1R10).
//!
//! The case links one fragment shader per GLES2 uniform type,
//! `uniform highp <type> uniformValue; gl_FragColor = vec4(<one lane>);`
//! (`ProgramUniformCase`, es2fShaderStateQueryTests.cpp at VK-GL-CTS
//! 93bca01). Seven were refused as `MaliError::FsUniform`: a highp float
//! array's element (`uniformValue[1]`, refused in `UboLayout::fs16`) and
//! one word of a highp vector or matrix (`uniformValue.x`,
//! `uniformValue[0][0]`: the walk's `f2fmp` of the whole load is a wide
//! value, so the colour's splat went to `vectorise`, which refused a word
//! paired with itself). Mesa narrows the one word read, as for a highp
//! `float`: `FADD.f32 r0.h0, u2.w0, 0x0.neg`, then `IADD.v2u16 r0,
//! r0^.h00, 0x0` and `MOV.i32 r1, r0`, the FAU holding that word alone.
//! The `float`, `int`, `ivecN`, `bool` and `bvecN` iterations compiled
//! before; the `sampler2D` and `samplerCube` ones refuse as `TexHighp`
//! (a highp sampler), which is item fix-texhighp's, not this test's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_stateq_uniform_types
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references, each byte-equal.
const MATCHED: &[&str] = &["float_arr", "vec2", "vec3", "vec4", "mat2", "mat3", "mat4"];

#[test]
fn every_reference_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_stateq_uniform_types_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = MATCHED.iter().map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_stateq_uniform_types_* reference has a test");
}

/// `uniform highp float uniformValue[2]`, `vec4(uniformValue[1])`.
#[test]
fn float_arr() {
    mali_ref::assert_matches("deqp_stateq_uniform_types_float_arr");
}

/// `uniform highp vec2 uniformValue`, `vec4(uniformValue.x)`.
#[test]
fn vec2() {
    mali_ref::assert_matches("deqp_stateq_uniform_types_vec2");
}

/// `uniform highp vec3 uniformValue`, `vec4(uniformValue.x)`.
#[test]
fn vec3() {
    mali_ref::assert_matches("deqp_stateq_uniform_types_vec3");
}

/// `uniform highp vec4 uniformValue`, `vec4(uniformValue.x)`.
#[test]
fn vec4() {
    mali_ref::assert_matches("deqp_stateq_uniform_types_vec4");
}

/// `uniform highp mat2 uniformValue`, `vec4(float(uniformValue[0][0]))`.
#[test]
fn mat2() {
    mali_ref::assert_matches("deqp_stateq_uniform_types_mat2");
}

/// `uniform highp mat3 uniformValue`, `vec4(float(uniformValue[0][0]))`.
#[test]
fn mat3() {
    mali_ref::assert_matches("deqp_stateq_uniform_types_mat3");
}

/// `uniform highp mat4 uniformValue`, `vec4(float(uniformValue[0][0]))`.
#[test]
fn mat4() {
    mali_ref::assert_matches("deqp_stateq_uniform_types_mat4");
}
