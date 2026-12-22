// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fourth refusal of glmark2's terrain noise pass (terrain fs `1637` of
//! `tests/fixtures/mali_glmark2_verdicts.txt`) on the shader NIR path
//! (feature `mali-shader-nir`, issue #11251): `nir_lower_const_arrays_to_uniforms`'s
//! guard refused every shader with "more than 256 variables"
//! (docs/notes/mali-fs-arith.md 5.8a, plan #508 snir-vars-table).
//!
//! The 256 was the size of a table on the stack, one entry per variable,
//! that the guard's walk keeps (Mesa's `var_infos`). Mesa sizes that table
//! from the shader (`ralloc_array(NULL, struct var_info, num_locals)`,
//! nir_lower_const_arrays_to_uniforms.c:254) and has no count. The guard
//! now does the same in the scratch arena, so a shader whose inlined calls
//! leave hundreds of temporaries is walked like any other.
//!
//! The fragment shader below is our own: three calls of a helper with
//! locals in each of eight inlined calls of another, so the inlined
//! parameters, locals and return values are well over 256 variables when
//! the guard runs. Every local is read more than once (a local read once
//! that holds a call's result meets an unrelated `glsl_to_nir` refusal
//! first, "a grafted local read by a matrix product").
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_vars
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::product::{compile_program, Sources};

const VS: &str = "attribute vec4 a_position;
varying vec2 v_uv;

void main()
{
    v_uv = a_position.xy * 0.5 + 0.5;
    gl_Position = a_position;
}
";

/// Eight octaves of a three-step wave: each `wave` call inlines two
/// parameters, five locals and a return value, each `layer` call three
/// `wave`s and its own two parameters, two locals and return value.
const FS: &str = "precision mediump float;
uniform float u_time;
varying vec2 v_uv;

vec3 wave(vec3 p, float k)
{
    vec3 a = p * k;
    vec3 c = fract(a);
    vec3 d = c * c - c;
    float e = dot(d, d) + dot(c, c);
    vec3 h = d * e + c * e;
    return h + h * a;
}

float layer(vec3 p, float k)
{
    vec3 q = wave(p, k);
    vec3 r = wave(q + p, k * 2.0);
    vec3 s = wave(r - q, k * 3.0);
    float t = dot(s, r) + dot(s, q);
    return t * t + abs(t);
}

void main()
{
    vec3 p = vec3(v_uv, u_time);
    float n = 0.0;
    n += layer(p, 1.0);
    n += 0.5 * layer(p, 2.0);
    n += 0.25 * layer(p, 4.0);
    n += 0.125 * layer(p, 8.0);
    n += 0.0625 * layer(p, 16.0);
    n += 0.03125 * layer(p, 32.0);
    n += 0.015625 * layer(p, 64.0);
    n += 0.0078125 * layer(p, 128.0);
    gl_FragColor = vec4(n, n, n, 1.0);
}
";

/// The program compiles and links on the shader NIR path: the guard walks
/// every one of its variables instead of refusing their number.
#[test]
fn inlined_octaves_past_256_variables_compile_on_the_shader_nir_path() {
    /* the path's runs want more stack than a test thread has */
    let got = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(|| {
            let mut buf = vec![0u8; 256 << 20];
            let scratch = Arena::new(&mut buf[..]);
            match compile_program(Sources { vs: VS.as_bytes(), fs: FS.as_bytes(), map: None }, &scratch) {
                Ok(_) => Ok(()),
                Err(e) => Err(format!("{e:?}")),
            }
        })
        .expect("a thread")
        .join()
        .expect("no panic");
    assert_eq!(got, Ok(()), "the inlined octaves on the shader NIR path");
}
