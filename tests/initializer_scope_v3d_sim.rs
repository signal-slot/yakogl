// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An initializer that reads an outer variable of the name it declares:
//! `{ S q = q; .. }`. A name's scope begins after its initializer (GLSL ES
//! 1.00 and 3.00, 4.2.2), so the inner variable starts with the outer one's
//! value. The lowering is every back end's (src/shaderc/online/lower.rs,
//! `declare_var`); here its value is what the V3D's words compute, on the QPU
//! interpreter (`sim::run`), with the result written to `gl_FragDepth`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test initializer_scope_v3d_sim
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target};
use yakogl::shaderc::online::v3d::select::TLB_Z_PER_PIXEL;
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
use yakogl::shaderc::online::{lower, sema};

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec2 a_coord;\nout highp vec2 v;\n\
                  void main() {\n    gl_Position = a_position;\n    v = a_coord;\n}\n";

/// The varying's value on every lane.
const V: [f32; 2] = [0.5, 0.25];

/// What the fragment shader with the statements `body` writes for its depth.
fn depth(body: &str) -> f32 {
    let fs = format!(
        "#version 300 es\nprecision highp float;\nin vec2 v;\nout vec4 colour;\n\
         struct S {{ vec2 a; float b; }};\nstruct T {{ S s; float c; }};\n\
         void main() {{\n    colour = vec4(1.0);\n    float r = 0.0;\n    int n = 0;\n{body}\n    gl_FragDepth = r;\n}}\n"
    );
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let ir = |stage, src: &str| {
        let src = a.alloc_str(src).expect("arena");
        lower::compile_to_ir(&a, stage, src).unwrap_or_else(|e| panic!("line {}: {}\n{fs}", e.line, e.msg))
    };
    let (vm, fm) = (ir(sema::Stage::Vertex, VS), ir(sema::Stage::Fragment, &fs));
    let p = compile_program(&vm.module, &fm.module, Prim::Triangles, Target { vpm_size: 65536 }, &a)
        .unwrap_or_else(|e| panic!("{e:?}\n{fs}"));
    let stream: Vec<u32> = p.fs.code.uniforms.iter().map(|u| u.data).collect();
    assert!(p.fs.code.uniforms.iter().all(|u| u.contents == 0), "constants only: the shader has no uniform");
    let varyings =
        p.fs.input_slots
            .iter()
            .map(|&(_, c)| Varying { vary: [V[usize::from(c)].to_bits(); LANES], c: [0; LANES] })
            .collect();
    let one = [1.0f32.to_bits(); LANES];
    let inputs = FsInputs {
        w: one,
        w_centroid: one,
        z: [0; LANES],
        x: [0; LANES],
        y: [0; LANES],
        back_facing: [false; LANES],
        varyings,
    };
    let env = Env { threads: p.fs.threads, ..Env::default() };
    let o = sim::run(p.fs.code.words, &stream, &Inputs::Fragment(Box::new(inputs)), &env)
        .unwrap_or_else(|e| panic!("the program runs: {e}\n{fs}"));
    let z = o.tlb.iter().find(|w| w.config == Some(TLB_Z_PER_PIXEL)).expect("a depth write");
    f32::from_bits(z.value[0].unwrap_or_else(|| panic!("an undefined value\n{fs}")))
}

/// (type, the outer variable's value, one of constants, the inner one's
/// initializer, what is read of it; `@` is the inner variable's name).
const FORMS: [(&str, &str, &str, &str, &str); 8] = [
    ("S", "S(v, 2.0)", "S(vec2(0.5, 0.25), 2.0)", "q", "@.a.x * @.b + @.a.y"),
    ("S", "S(v, 2.0)", "S(vec2(0.5, 0.25), 2.0)", "S(q.a * 2.0, q.b + 1.0)", "@.a.x * @.b + @.a.y"),
    ("T", "T(S(v, 2.0), 3.0)", "T(S(vec2(0.5, 0.25), 2.0), 3.0)", "T(q.s, q.c)", "@.s.a.x * @.c + @.s.b"),
    ("float[2]", "float[2](v.x, v.y)", "float[2](0.5, 0.25)", "float[2](q[1], q[0])", "@[0] * 4.0 + @[1]"),
    ("mat2", "mat2(v, v.yx)", "mat2(0.5, 0.25, 0.25, 0.5)", "q * 2.0", "@[0].x * 4.0 + @[1].x"),
    ("mat2", "mat2(v, v.yx)", "mat2(0.5, 0.25, 0.25, 0.5)", "q", "@[0].x * 4.0 + @[1].x"),
    ("vec2", "v", "vec2(0.5, 0.25)", "q.yx * 2.0", "@.x * 4.0 + @.y"),
    ("float", "v.x", "0.5", "q * 3.0", "@ + 1.0"),
];

/// The values of [`FORMS`], by hand from v = (0.5, 0.25).
const VALUES: [f32; 8] = [1.25, 3.5, 3.5, 1.5, 4.5, 2.25, 3.0, 2.5];

/// Each form with the inner variable of the outer one's name, `q`, and of
/// another, in a block and in a `for` header.
///
/// Revert check: `bind` before `struct_fill` in `declare_var`; the
/// structures' inner `q` then reads itself.
#[test]
fn an_initializer_reads_the_outer_variable_of_its_name() {
    for ((ty, value, constant, init, read), want) in FORMS.iter().zip(VALUES) {
        for (konst, value) in [("", value), ("const ", constant)] {
            for name in ["q", "p"] {
                let (outer, inner) = (format!("{konst}{ty} q = {value};"), format!("{konst}{ty} {name} = {init};"));
                let read = read.replace('@', name);
                for body in [
                    format!("{outer}\n{{ {inner} r = {read}; }}"),
                    format!("{outer}\nfor ({inner} n < 1; n++) {{ r = {read}; }}"),
                ] {
                    assert_eq!(depth(&body), want, "{body}");
                }
            }
        }
    }
}
