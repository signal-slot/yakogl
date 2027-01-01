// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! `s = S(s.b, s.a);`: a structure or an array assigned from a constructor
//! that reads it gets the values it had before the assignment (GLSL ES 1.00
//! and 3.00, section 5.8), in the code of each back end (issue #35595). The
//! front end made the constructor in the variable's own slots, so `s.b` got
//! the new `s.a`. src/shaderc/online/lower/self_read.rs tests the front end's
//! output; here it is what the GPU's code computes.
//!
//! The values are run, not compared with other code: each program is a vertex
//! shader, its generated code runs on the host interpreter of its back end
//! (V3D 4.2: `v3d::sim`; PowerVR: tests/usc_exec; Vivante: tests/common) and
//! the varying it writes is compared with the value worked out by hand from
//! the GLSL source, with the attribute `v` = (1, 2, 3, 4). HOST-ONLY: nothing
//! is drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test glsl_struct_self_assign_values
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test glsl_struct_self_assign_values
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test glsl_struct_self_assign_values
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    any(feature = "gpu-v3d", feature = "gpu-powervr", feature = "gpu-vivante")
))]

#[cfg(feature = "gpu-vivante")]
mod common;
#[cfg(feature = "gpu-powervr")]
mod usc_exec;

/// The attribute `v`. Every lane differs, so a value read from the wrong
/// member shows.
const V: [f32; 4] = [1.0, 2.0, 3.0, 4.0];

/// The varying `r` of the vertex shader `vs`, run as V3D 4.2 words on the QPU
/// interpreter.
#[cfg(feature = "gpu-v3d")]
fn run(vs: &str) -> [f32; 4] {
    use yakogl::shaderc::online::arena::Arena;
    use yakogl::shaderc::online::sema::Stage;
    use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target};
    use yakogl::shaderc::online::v3d::sim::{self, Env, Inputs, VsInputs, LANES};

    let fs = if vs.starts_with("#version 300 es") {
        "#version 300 es\nprecision highp float;\nin vec4 r;\nout vec4 o;\nvoid main() { o = r; }\n"
    } else {
        "precision highp float;\nvarying vec4 r;\nvoid main() { gl_FragColor = r; }\n"
    };
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let ir = |stage, src: &str| {
        let src = a.alloc_str(src).expect("arena");
        yakogl::shaderc::online::lower::compile_to_ir(&a, stage, src)
            .unwrap_or_else(|e| panic!("line {}: {}\n{src}", e.line, e.msg))
    };
    let (vm, fm) = (ir(Stage::Vertex, vs), ir(Stage::Fragment, fs));
    let p = compile_program(&vm.module, &fm.module, Prim::Triangles, Target { vpm_size: 65536 }, &a)
        .unwrap_or_else(|e| panic!("{e:?}\n{vs}"));
    /* a constant is its data; the viewport's scales and offsets (2..=5) reach
     * the screen coordinates only, which are not read here */
    let stream: Vec<u32> = (p.vs.code.uniforms.iter())
        .map(|u| match u.contents {
            0 => u.data,
            2..=5 => 1.0f32.to_bits(),
            c => panic!("uniform contents {c}: the shader has no uniform\n{vs}"),
        })
        .collect();
    /* `v` is the one attribute: one VPM row a component */
    let vpm = V.iter().take(usize::from(p.vs.vattr_sizes[0])).map(|x| [x.to_bits(); LANES]).collect();
    let env = Env { threads: p.vs.threads, ..Env::default() };
    let o = sim::run(p.vs.code.words, &stream, &Inputs::Vertex(VsInputs { vpm }), &env)
        .unwrap_or_else(|e| panic!("the program runs: {e}\n{vs}"));
    /* the varying is the last four rows */
    let rows = &o.vpm_out[o.vpm_out.len() - 4..];
    core::array::from_fn(|c| f32::from_bits(rows[c].unwrap_or_else(|| panic!("r[{c}] is not written\n{vs}"))[0]))
}

/// What `read` makes of the record the online back end compiles `vs` to.
#[cfg(any(feature = "gpu-powervr", feature = "gpu-vivante"))]
fn with_record<R>(vs: &str, read: impl FnOnce(&yakogl::shaderc::ShcShader) -> R) -> R {
    use yakogl::shaderc::{online::SHC_ONLINE, ShcShader, SHC_STAGE_VERTEX};
    let src = std::ffi::CString::new(vs).expect("no NUL in the source");
    let mut sh = ShcShader::ZERO;
    let mut log = [0; 1024];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { compile(SHC_STAGE_VERTEX, src.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}\n{vs}", text(&log));
    read(&sh)
}

#[cfg(any(feature = "gpu-powervr", feature = "gpu-vivante"))]
fn text(s: &[core::ffi::c_char]) -> String {
    s.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// The varying `r` of the vertex shader `vs`, run as USC bytes on the
/// PowerVR byte model.
#[cfg(feature = "gpu-powervr")]
fn run(vs: &str) -> [f32; 4] {
    with_record(vs, |sh| {
        let image: Vec<u8> = sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        let attribs = &sh.attribs[..usize::from(sh.num_attribs)];
        let v = attribs.iter().find(|a| text(&a.name) == "v").expect("the attribute v");
        for (c, x) in V.iter().enumerate() {
            inp.vtxin[usize::from(v.vi_reg) + c] = x.to_bits();
        }
        let out = usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("the program runs: {e}\n{vs}"));
        let varyings = &sh.varyings[..usize::from(sh.num_varyings)];
        let r = varyings.iter().find(|o| text(&o.name) == "r").expect("the varying r");
        core::array::from_fn(|c| {
            let word = out.get(&(u32::from(r.vtxout_off) + c as u32));
            f32::from_bits(*word.unwrap_or_else(|| panic!("r[{c}] is not written\n{vs}")))
        })
    })
}

/// The varying `r` of the vertex shader `vs`, run as encoded GC7000
/// instructions on the interpreter of `tests/common`.
#[cfg(feature = "gpu-vivante")]
fn run(vs: &str) -> [f32; 4] {
    use yakogl::shaderc::online::vivante::decode::decode_instr;
    use yakogl::shaderc::{viv_lane, SHC_VIV_CONST_LITERAL, SHC_VIV_CONST_UNUSED};
    with_record(vs, |sh| {
        let words = sh.usc_words().as_chunks::<4>().0;
        let code: Vec<_> = words.iter().map(|w| decode_instr(w).expect("decodes")).collect();
        let consts = sh.viv.const_contents();
        let mut file = vec![[0u32; 4]; consts.len().div_ceil(4).max(1)];
        for (k, (c, d)) in consts.iter().zip(sh.viv.const_data()).enumerate() {
            file[k / 4][k % 4] = match *c {
                SHC_VIV_CONST_UNUSED => 0,
                SHC_VIV_CONST_LITERAL => *d,
                c => panic!("constant kind {c}: the shader has no uniform\n{vs}"),
            };
        }
        /* a temporary nothing has written reads as 1e30 */
        let mut regs = vec![[1.0e30f32.to_bits(); 4]; 64];
        let (ins, outs) = (sh.viv.inputs(), sh.viv.outputs());
        let v = ins.iter().position(|i| text(&i.name) == "v").expect("the attribute v");
        let lane = usize::from(viv_lane(ins, v));
        for (c, x) in V.iter().enumerate() {
            regs[usize::from(ins[v].reg)][lane + c] = x.to_bits();
        }
        let regs = match common::run_mem(&code, &regs, &file, &[]) {
            common::Run::Done { regs, .. } => regs,
            common::Run::Unsupported(why) => panic!("the interpreter cannot run it: {why}\n{vs}"),
        };
        let r = outs.iter().position(|o| text(&o.name) == "r").expect("the varying r");
        let lane = usize::from(viv_lane(outs, r));
        core::array::from_fn(|c| f32::from_bits(regs[usize::from(outs[r].reg)][lane + c]))
    })
}

/// Each of `cases` (declarations, the statements of `main`, the value of `r`)
/// as a vertex shader after `head`; every wrong one is named.
fn check(head: &str, cases: &[(&str, &str, [f32; 4])]) {
    let mut wrong = String::new();
    for (decls, body, want) in cases {
        let got = run(&format!("{head}{decls}\nvoid main() {{\n    gl_Position = v;\n    {body}\n}}\n"));
        if got != *want {
            wrong += &format!("{decls} {body}\n    r is {got:?}, not {want:?}\n");
        }
    }
    assert!(wrong.is_empty(), "wrong values:\n{wrong}");
}

const ES2: &str = "attribute vec4 v;\nvarying vec4 r;\n";

/// Two scalar members swapped.
#[test]
fn two_members_are_swapped() {
    check(
        ES2,
        &[(
            "struct S { float a; float b; };",
            "S s = S(v.x, v.y); s = S(s.b, s.a); r = vec4(s.a, s.b, v.z, v.w);",
            [2.0, 1.0, 3.0, 4.0],
        )],
    );
}

/// Arguments that are swizzles of vector members.
#[test]
fn an_argument_is_a_swizzle_of_a_member() {
    check(
        ES2,
        &[
            (
                "struct S { vec2 a; vec2 b; };",
                "S s = S(v.xy, v.zw); s = S(s.b.yx, s.a.yx); r = vec4(s.a, s.b);",
                [4.0, 3.0, 2.0, 1.0],
            ),
            (
                "struct S { vec3 a; float b; };",
                "S s = S(v.xyz, v.w); s = S(vec3(s.b, s.a.zx), s.a.y); r = vec4(s.a, s.b);",
                [4.0, 3.0, 1.0, 2.0],
            ),
        ],
    );
}

/// A structure in a structure: the whole assigned, and the inner one only.
#[test]
fn a_nested_structure_is_assigned_from_its_own_members() {
    const D: &str = "struct T { float x; float y; }; struct S { T t; float c; };";
    check(
        ES2,
        &[
            (
                D,
                "S s = S(T(v.x, v.y), v.z); s = S(T(s.c, s.t.x), s.t.y); r = vec4(s.t.x, s.t.y, s.c, v.w);",
                [3.0, 1.0, 2.0, 4.0],
            ),
            (
                D,
                "S s = S(T(v.x, v.y), v.z); s.t = T(s.t.y, s.t.x); r = vec4(s.t.x, s.t.y, s.c, v.w);",
                [2.0, 1.0, 3.0, 4.0],
            ),
        ],
    );
}

/// GLSL ES 3.00's array constructors, of floats and of structures.
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn an_array_is_assigned_from_its_own_elements() {
    check(
        "#version 300 es\nin vec4 v;\nout vec4 r;\n",
        &[
            (
                "",
                "float x[3] = float[3](v.x, v.y, v.z); x = float[3](x[2], x[0], x[1]); r = vec4(x[0], x[1], x[2], v.w);",
                [3.0, 1.0, 2.0, 4.0],
            ),
            (
                "struct S { float a; float b; };",
                "S x[2] = S[2](S(v.x, v.y), S(v.z, v.w)); x = S[2](x[1], x[0]); \
                 r = vec4(x[0].a, x[0].b, x[1].a, x[1].b);",
                [3.0, 4.0, 1.0, 2.0],
            ),
        ],
    );
}
