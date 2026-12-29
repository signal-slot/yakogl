// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GLSL ES 1.00 programs whose functions take a structure value
//! (`f(L(a, b))`) or a structure with a matrix member, through each back
//! end's compile and link: the front end refused both for every GPU (issue
//! #34284). What they compute is held where the front end's output is run
//! (src/shaderc/online/lower.rs, `struct_matrix_member_tests`); here, that
//! the code generators take it. The Mali's still refuses some of them by
//! name ([`MALI_REFUSES`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test glsl_struct_value_params
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test glsl_struct_value_params
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test glsl_struct_value_params
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test glsl_struct_value_params
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test glsl_struct_value_params
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "host-test", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const LOG: usize = 1024;

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|&&c| c != 0).map(|&c| c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let z = format!("{src}\0");
    let mut log = [0 as c_char; LOG];
    let mut out = ShcShader::ZERO;
    let f = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of
    // the size announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut out, log.as_mut_ptr(), LOG) };
    if rc == 0 {
        Ok(out)
    } else {
        Err(format!("compile ({rc}): {}", text(&log)))
    }
}

/// glCompileShader of both stages and glLinkProgram, as the GL core calls
/// the back end.
fn program(vs_src: &str, fs_src: &str) -> Result<(), String> {
    let mut vs = compile(SHC_STAGE_VERTEX, vs_src).map_err(|e| format!("vertex {e}"))?;
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src).map_err(|e| format!("fragment {e}"))?;
    let mut log = [0 as c_char; LOG];
    if let Some(relink) = SHC_ONLINE.compile_vs_linked {
        let z = format!("{vs_src}\0");
        let mut out = ShcShader::ZERO;
        // SAFETY: as in `compile`, with a valid fragment shader.
        let rc = unsafe { relink(z.as_ptr().cast(), core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), LOG) };
        match rc {
            0 => vs = out,
            1 => {}
            _ => return Err(format!("vertex for the link ({rc}): {}", text(&log))),
        }
    }
    if let Some(link) = SHC_ONLINE.link {
        // SAFETY: two distinct valid shaders and a log of the size announced.
        let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), LOG) };
        if rc != 0 {
            return Err(format!("link ({rc}): {}", text(&log)));
        }
    }
    Ok(())
}

const VS: &str = "attribute vec4 p;\nvarying vec4 v;\nvoid main() { v = p; gl_Position = p; }\n";

/// (name, the fragment shader after its precision statement)
const FRAGMENT: [(&str, &str); 6] = [
    (
        "a constructor as the argument",
        "varying vec4 v;\nstruct L { vec3 p; vec3 c; float k; };\n\
         vec3 f(L a, vec3 n) { return a.c * max(dot(a.p, n), 0.0) + a.k; }\n\
         void main() { gl_FragColor = vec4(f(L(v.xyz, vec3(1.0, 0.5, 0.25), v.w), v.yzx), 1.0); }",
    ),
    (
        "another function's result as the argument",
        "varying vec4 v;\nstruct L { vec3 p; float k; };\n\
         L g(float x) { return L(v.xyz * x, x); }\nvec3 f(L a) { return a.p * a.k; }\n\
         void main() { gl_FragColor = vec4(f(g(v.w)), 1.0); }",
    ),
    (
        "a uniform structure with a matrix",
        "varying vec4 v;\nstruct T { mat3 r; vec3 o; };\nuniform T t;\n\
         vec3 f(T a, vec3 x) { return a.r * x + a.o; }\n\
         void main() { gl_FragColor = vec4(f(t, v.xyz), 1.0); }",
    ),
    (
        "elements of an array of them",
        "varying vec4 v;\nstruct T { mat3 r; vec3 o; };\nuniform T t[2];\n\
         vec3 f(T a, vec3 x) { return a.r * x + a.o; }\n\
         void main() {\n    vec3 s = v.xyz;\n    for (int i = 0; i < 2; i++) s = f(t[i], s);\n\
         \x20   gl_FragColor = vec4(s, 1.0);\n}",
    ),
    (
        "a local structure whose matrix is written",
        "varying vec4 v;\nstruct T { mat2 r; vec2 o; };\n\
         T turn(float a) { T t; t.r = mat2(cos(a), sin(a), -sin(a), cos(a)); t.r[1].x *= 2.0; t.o = v.zw; return t; }\n\
         void main() { T t = turn(v.x); t.r *= t.r; gl_FragColor = vec4(t.r * v.xy + t.o, t.r[0]); }",
    ),
    (
        "a matrix member as an out argument",
        "varying vec4 v;\nstruct T { float a; mat2 r; };\nvoid o(out mat2 m) { m = mat2(v.x, v.y, v.z, v.w); }\n\
         void main() { T t; t.a = v.x; o(t.r); gl_FragColor = vec4(t.r * v.xy, t.a, 1.0); }",
    ),
];

const VERTEX: &str = "a matrix member in the vertex shader";

/// The programs the Mali's code generator may refuse, each with a message
/// of its own (-95): the front end takes them. One that compiles now needs
/// no row here any more.
const MALI_REFUSES: [(&str, &str); 4] = [
    ("mediump", "a uniform structure with a matrix"),
    ("highp", "a local structure whose matrix is written"),
    ("mediump", "a local structure whose matrix is written"),
    ("highp", VERTEX),
];

/// Whether the refusal `e` is one [`MALI_REFUSES`] has.
fn known(precision: &str, name: &str, e: &str) -> bool {
    let listed = cfg!(feature = "gpu-mali") && MALI_REFUSES.contains(&(precision, name));
    if listed && e.contains("(-95)") && e.contains("the code generator refused") {
        println!("{precision}, {name}: {e}");
        return true;
    }
    false
}

#[test]
fn the_fragment_programs_compile_and_link() {
    let mut refused = String::new();
    for precision in ["highp", "mediump"] {
        for (name, body) in FRAGMENT {
            if let Err(e) = program(VS, &format!("precision {precision} float;\n{body}\n")) {
                if !known(precision, name, &e) {
                    refused += &format!("{precision}, {name}: {e}\n");
                }
            }
        }
    }
    assert!(refused.is_empty(), "\n{refused}");
}

/// A bone or an instance as a structure, in the vertex shader.
#[test]
fn a_vertex_program_compiles_and_links() {
    let vs =
        "attribute vec4 p;\nattribute float i;\nvarying vec4 v;\nstruct B { mat4 m; float w; };\nuniform B b[2];\n\
              vec4 skin(B a, vec4 x) { return a.m * x * a.w; }\n\
              void main() { v = p; gl_Position = skin(b[0], p) + skin(B(mat4(i), 0.5), p); }\n";
    let fs = "precision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }\n";
    if let Err(e) = program(vs, fs) {
        assert!(known("highp", VERTEX, &e), "{e}");
    }
}
