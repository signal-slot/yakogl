// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! `s = S(s.b, s.a);`: a structure or an array assigned from a constructor
//! that reads it gets the values it had before the assignment (GLSL ES 1.00
//! and 3.00, section 5.8), in the code of each back end (issue #35595). The
//! front end made the constructor in the variable's own slots, so `s.b` got
//! the new `s.a`. src/shaderc/online/lower/self_read.rs tests the front end's
//! output; here it is what the GPU's code computes.
//!
//! The values are run, not compared with other code: each row is a vertex
//! shader and a fragment shader, its generated code runs on the host
//! interpreter of its back end (V3D 4.2: `v3d::sim`; V3D 7.1, the gpu-v3d71
//! build: `v3d::sim71`; PowerVR: tests/usc_exec; Vivante: tests/common) and
//! what it writes is compared with the value worked out by hand from the
//! GLSL source. The vertex shader reads the attribute `v` = (1, 2, 3, 4) and
//! writes `r` to a varying; the fragment shader reads the varying `v` =
//! (1, 2, 3, 4) / 5 and writes `r` as its RGBA8 colour. HOST-ONLY: nothing
//! is drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test glsl_struct_self_assign_values
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test glsl_struct_self_assign_values
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test glsl_struct_self_assign_values
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test glsl_struct_self_assign_values
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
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

/// A V3D program of either generation, as its interpreter takes it.
#[cfg(feature = "gpu-v3d")]
struct Program {
    vs: Code,
    fs: Code,
    /// The components of the one attribute.
    vattr_size: u8,
    /// The fragment shader's inputs: (varying slot, component).
    input_slots: Vec<(u8, u8)>,
}

/// One stage: its words, its uniform stream as (contents, data) and its
/// thread count.
#[cfg(feature = "gpu-v3d")]
struct Code {
    words: Vec<u64>,
    uniforms: Vec<(u32, u32)>,
    threads: u32,
}

/// The V3D 4.2 build runs `v3d::sim`, the gpu-v3d71 build the 7.1 words on
/// `v3d::sim71`.
#[cfg(all(feature = "gpu-v3d", not(feature = "gpu-v3d71")))]
use yakogl::shaderc::online::v3d::{chain::compile_program as compile_chain, sim::run as simulate};
#[cfg(feature = "gpu-v3d71")]
use yakogl::shaderc::online::v3d::{chain71::compile_program71 as compile_chain, sim71::run71 as simulate};

#[cfg(feature = "gpu-v3d")]
fn compile(vs: &str, fs: &str) -> Program {
    use yakogl::shaderc::online::arena::Arena;
    use yakogl::shaderc::online::sema::Stage;
    use yakogl::shaderc::online::v3d::chain::{Prim, Target};

    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let ir = |stage, src: &str| {
        let src = a.alloc_str(src).expect("arena");
        yakogl::shaderc::online::lower::compile_to_ir(&a, stage, src)
            .unwrap_or_else(|e| panic!("line {}: {}\n{src}", e.line, e.msg))
    };
    let (vm, fm) = (ir(Stage::Vertex, vs), ir(Stage::Fragment, fs));
    let p = compile_chain(&vm.module, &fm.module, Prim::Triangles, Target { vpm_size: 65536 }, &a)
        .unwrap_or_else(|e| panic!("{e:?}\n{vs}\n{fs}"));
    Program {
        vs: Code {
            words: p.vs.code.words.to_vec(),
            uniforms: p.vs.code.uniforms.iter().map(|u| (u.contents, u.data)).collect(),
            threads: p.vs.threads,
        },
        fs: Code {
            words: p.fs.code.words.to_vec(),
            uniforms: p.fs.code.uniforms.iter().map(|u| (u.contents, u.data)).collect(),
            threads: p.fs.threads,
        },
        vattr_size: p.vs.vattr_sizes[0],
        input_slots: p.fs.input_slots.to_vec(),
    }
}

/// The run of one stage.
#[cfg(feature = "gpu-v3d")]
fn execute(
    code: &Code,
    inputs: yakogl::shaderc::online::v3d::sim::Inputs,
    src: &str,
) -> yakogl::shaderc::online::v3d::sim::Outcome {
    use yakogl::shaderc::online::v3d::sim::Env;
    /* a constant is its data; the viewport's scales and offsets (2..=5) reach
     * the screen coordinates only, which are not read here */
    let stream: Vec<u32> = (code.uniforms.iter())
        .map(|&(contents, data)| match contents {
            0 => data,
            2..=5 => 1.0f32.to_bits(),
            c => panic!("uniform contents {c}: the shader has no uniform\n{src}"),
        })
        .collect();
    let env = Env { threads: code.threads, ..Env::default() };
    simulate(&code.words, &stream, &inputs, &env).unwrap_or_else(|e| panic!("the program runs: {e}\n{src}"))
}

/// The varying `r` of the vertex shader `vs`, run as V3D words on the QPU
/// interpreter.
#[cfg(feature = "gpu-v3d")]
fn run(vs: &str) -> [f32; 4] {
    use yakogl::shaderc::online::v3d::sim::{Inputs, VsInputs, LANES};

    let fs = if vs.starts_with("#version 300 es") {
        "#version 300 es\nprecision highp float;\nin vec4 r;\nout vec4 o;\nvoid main() { o = r; }\n"
    } else {
        "precision highp float;\nvarying vec4 r;\nvoid main() { gl_FragColor = r; }\n"
    };
    let p = compile(vs, fs);
    /* `v` is the one attribute: one VPM row a component */
    let vpm = V.iter().take(usize::from(p.vattr_size)).map(|x| [x.to_bits(); LANES]).collect();
    let o = execute(&p.vs, Inputs::Vertex(VsInputs { vpm }), vs);
    /* the varying is the last four rows */
    let rows = &o.vpm_out[o.vpm_out.len() - 4..];
    core::array::from_fn(|c| f32::from_bits(rows[c].unwrap_or_else(|| panic!("r[{c}] is not written\n{vs}"))[0]))
}

/// The RGBA8 pixel of the fragment shader `fs`, run as V3D words with the
/// varying `v` = [`FV`].
#[cfg(feature = "gpu-v3d")]
fn run_fragment(fs: &str) -> [u8; 4] {
    use yakogl::shaderc::online::v3d::sim::{half_to_f32, FsInputs, Inputs, Varying, LANES};

    let vs = if fs.starts_with("#version 300 es") {
        "#version 300 es\nin vec4 a;\nout vec4 v;\nvoid main() { gl_Position = a; v = a; }\n"
    } else {
        "attribute vec4 a;\nvarying vec4 v;\nvoid main() { gl_Position = a; v = a; }\n"
    };
    let p = compile(vs, fs);
    /* W is 1 and C is 0, so a smooth varying is the value itself; slot 32 is
     * the first user varying */
    let varyings = (p.input_slots.iter())
        .map(|&(slot, c)| {
            assert_eq!(slot, 32, "`v` is the one varying\n{fs}");
            Varying { vary: [FV[usize::from(c)].to_bits(); LANES], c: [0; LANES] }
        })
        .collect();
    let inputs = FsInputs {
        w: [1.0f32.to_bits(); LANES],
        w_centroid: [1.0f32.to_bits(); LANES],
        z: [0; LANES],
        x: [0; LANES],
        y: [0; LANES],
        back_facing: [false; LANES],
        varyings,
    };
    let o = execute(&p.fs, Inputs::Fragment(Box::new(inputs)), fs);
    /* two words of two halves, R and B in the low ones */
    let words: Vec<u32> = o.tlb.iter().map(|w| w.value[0].expect("a defined colour word")).collect();
    assert_eq!(words.len(), 2, "one RGBA pixel of halves: {:x?}\n{fs}", o.tlb);
    core::array::from_fn(|c| byte(half_to_f32((words[c / 2] >> (16 * (c % 2))) as u16)))
}

/// A colour in [0, 1] as the byte an RGBA8 target stores.
#[cfg(any(feature = "gpu-v3d", feature = "gpu-vivante"))]
fn byte(x: f32) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// What `read` makes of the record the online back end compiles `vs` to.
#[cfg(any(feature = "gpu-powervr", feature = "gpu-vivante"))]
fn with_record<R>(stage: u32, source: &str, read: impl FnOnce(&yakogl::shaderc::ShcShader) -> R) -> R {
    use yakogl::shaderc::{online::SHC_ONLINE, ShcShader};
    /* the compiler keeps its output until the next compile */
    static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    let src = std::ffi::CString::new(source).expect("no NUL in the source");
    let mut sh = ShcShader::ZERO;
    let mut log = [0; 1024];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { compile(stage as _, src.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}\n{source}", text(&log));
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
    with_record(yakogl::shaderc::SHC_STAGE_VERTEX, vs, |sh| {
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

/// The RGBA8 pixel of the fragment shader `fs`, run as USC bytes with the
/// varying `v` = [`FV`].
#[cfg(feature = "gpu-powervr")]
fn run_fragment(fs: &str) -> [u8; 4] {
    with_record(yakogl::shaderc::SHC_STAGE_FRAGMENT, fs, |sh| {
        let image: Vec<u8> = sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        let varyings = &sh.varyings[..usize::from(sh.num_varyings)];
        assert!(varyings.len() == 1 && text(&varyings[0].name) == "v", "`v` is the one varying\n{fs}");
        /* `v`'s coefficients follow the four of W */
        for (c, x) in FV.iter().enumerate() {
            inp.coeff[4 + 4 * c..8 + 4 * c].fill(x.to_bits());
        }
        let out = usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("the program runs: {e}\n{fs}"));
        /* pixel output 0 is the RGBA8 pixel, R in the low byte */
        out.get(&0).unwrap_or_else(|| panic!("no pixel is written\n{fs}")).to_le_bytes()
    })
}

/// The varying `r` of the vertex shader `vs`, run as encoded GC7000
/// instructions on the interpreter of `tests/common`.
#[cfg(feature = "gpu-vivante")]
fn run(vs: &str) -> [f32; 4] {
    with_record(yakogl::shaderc::SHC_STAGE_VERTEX, vs, |sh| {
        let o = sh.viv.outputs();
        let r = o.iter().position(|o| text(&o.name) == "r").expect("the varying r");
        execute(sh, V, o[r].reg, yakogl::shaderc::viv_lane(o, r), vs)
    })
}

/// The RGBA8 pixel of the fragment shader `fs`, run as encoded GC7000
/// instructions with the varying `v` = [`FV`].
#[cfg(feature = "gpu-vivante")]
fn run_fragment(fs: &str) -> [u8; 4] {
    with_record(yakogl::shaderc::SHC_STAGE_FRAGMENT, fs, |sh| execute(sh, FV, sh.viv.ps_color_out_reg, 0, fs).map(byte))
}

/// The four lanes from `lane` of register `out` after the program of `sh` has
/// run with its one input `v` = `value`.
#[cfg(feature = "gpu-vivante")]
fn execute(sh: &yakogl::shaderc::ShcShader, value: [f32; 4], out: u8, lane: u8, src: &str) -> [f32; 4] {
    use yakogl::shaderc::online::vivante::decode::decode_instr;
    use yakogl::shaderc::{viv_lane, SHC_VIV_CONST_LITERAL, SHC_VIV_CONST_UNUSED};
    let words = sh.usc_words().as_chunks::<4>().0;
    let code: Vec<_> = words.iter().map(|w| decode_instr(w).expect("decodes")).collect();
    let consts = sh.viv.const_contents();
    let mut file = vec![[0u32; 4]; consts.len().div_ceil(4).max(1)];
    for (k, (c, d)) in consts.iter().zip(sh.viv.const_data()).enumerate() {
        file[k / 4][k % 4] = match *c {
            SHC_VIV_CONST_UNUSED => 0,
            SHC_VIV_CONST_LITERAL => *d,
            c => panic!("constant kind {c}: the shader has no uniform\n{src}"),
        };
    }
    /* a temporary nothing has written reads as 1e30 */
    let mut regs = vec![[1.0e30f32.to_bits(); 4]; 64];
    let ins = sh.viv.inputs();
    let v = ins.iter().position(|i| text(&i.name) == "v").expect("the input v");
    let at = usize::from(viv_lane(ins, v));
    for (c, x) in value.iter().enumerate() {
        regs[usize::from(ins[v].reg)][at + c] = x.to_bits();
    }
    let regs = match common::run_mem(&code, &regs, &file, &[]) {
        common::Run::Done { regs, .. } => regs,
        common::Run::Unsupported(why) => panic!("the interpreter cannot run it: {why}\n{src}"),
    };
    core::array::from_fn(|c| f32::from_bits(regs[usize::from(out)][usize::from(lane) + c]))
}

/// The fragment shaders' varying `v`: [`V`] / 5, so that every value a row
/// names is an RGBA8 byte exactly (the value times 51).
const FV: [f32; 4] = [0.2, 0.4, 0.6, 0.8];

/// Each of `cases` (declarations, the statements of `main`, the value of `r`)
/// as a vertex shader after `head`, and as a fragment shader that reads `v`
/// as a varying and writes `r` as its colour; every wrong one is named.
fn check(head: &str, cases: &[(&str, &str, [f32; 4])]) {
    let (fhead, colour) = if head.starts_with("#version 300 es") {
        ("#version 300 es\nprecision highp float;\nin vec4 v;\nout vec4 o;\n", "o")
    } else {
        ("precision highp float;\nvarying vec4 v;\n", "gl_FragColor")
    };
    let mut wrong = String::new();
    for (decls, body, want) in cases {
        let got = run(&format!("{head}{decls}\nvoid main() {{\n    gl_Position = v;\n    {body}\n}}\n"));
        if got != *want {
            wrong += &format!("{decls} {body}\n    vertex: r is {got:?}, not {want:?}\n");
        }
        let got =
            run_fragment(&format!("{fhead}{decls}\nvoid main() {{\n    vec4 r;\n    {body}\n    {colour} = r;\n}}\n"));
        let bytes = want.map(|x| (x * 51.0) as u8);
        if got != bytes {
            wrong += &format!("{decls} {body}\n    fragment: the pixel is {got:?}, not {bytes:?}\n");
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

/// A structure passed `inout` to a function that assigns it from its own
/// members.
#[test]
fn an_inout_structure_is_assigned_from_its_own_members() {
    check(
        ES2,
        &[
            (
                "struct S { float a; float b; };\nvoid f(inout S s) { s = S(s.b, s.a); }",
                "S s = S(v.x, v.y); f(s); r = vec4(s.a, s.b, v.z, v.w);",
                [2.0, 1.0, 3.0, 4.0],
            ),
            (
                "struct S { vec2 a; vec2 b; };\nvoid f(inout S s) { s = S(s.b.yx, s.a); }",
                "S s = S(v.xy, v.zw); f(s); r = vec4(s.a, s.b);",
                [4.0, 3.0, 1.0, 2.0],
            ),
        ],
    );
}

/// A matrix built from its own columns, and a vector assigned its own
/// swizzle.
#[test]
fn a_matrix_and_a_vector_are_assigned_from_themselves() {
    check(
        ES2,
        &[
            ("", "mat2 m = mat2(v.xy, v.zw); m = mat2(m[1], m[0]); r = vec4(m[0], m[1]);", [3.0, 4.0, 1.0, 2.0]),
            ("", "vec4 q = v; q.xy = q.yx; r = q;", [2.0, 1.0, 3.0, 4.0]),
        ],
    );
}

/// An array element, named by an index that is not constant, assigned from a
/// constructor that reads it. `v.y > v.x`, so `i` is 1.
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn an_indexed_element_is_assigned_from_itself() {
    check(
        "#version 300 es\nin vec4 v;\nout vec4 r;\n",
        &[(
            "",
            "vec2 x[2] = vec2[2](v.xy, v.zw); int i = int(v.y > v.x); x[i] = vec2(x[i].y, x[i].x); \
                 r = vec4(x[0], x[1]);",
            [1.0, 2.0, 4.0, 3.0],
        )],
    );
}

/// The array of structures the next tests assign to; `i` is 1, and not
/// constant.
#[cfg(not(feature = "report-es2"))]
const X: &str = "S x[2] = S[2](S(v.x, v.y), S(v.z, v.w)); int i = int(v.y > v.x);";

/// An element of an array of structures, named by an index that is not
/// constant, assigned whole: from a constructor that reads it, a variable,
/// an element, a function's result and a choice.
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn an_indexed_structure_is_assigned_whole() {
    const D: &str = "struct S { float a; float b; };\nS f(S s) { return S(s.b, s.a); }";
    const R: &str = "r = vec4(x[0].a, x[0].b, x[1].a, x[1].b);";
    let rows = [
        ("x[i] = S(x[i].b, x[i].a);", [1.0, 2.0, 4.0, 3.0]),
        ("x[1 - i] = S(x[i].b, x[1 - i].a);", [4.0, 1.0, 3.0, 4.0]),
        ("x[i] = S(v.x, v.y);", [1.0, 2.0, 1.0, 2.0]),
        ("x[i] = x[0];", [1.0, 2.0, 1.0, 2.0]),
        ("x[0] = x[i];", [3.0, 4.0, 3.0, 4.0]),
        ("x[1 - i] = x[i];", [3.0, 4.0, 3.0, 4.0]),
        ("S t = S(v.w, v.y); x[i] = t;", [1.0, 2.0, 4.0, 2.0]),
        ("S t = x[i]; x[i] = x[1 - i]; x[1 - i] = t;", [3.0, 4.0, 1.0, 2.0]),
        ("x[i] = f(x[i]);", [1.0, 2.0, 4.0, 3.0]),
        ("x[i] = v.x < v.y ? S(x[i].b, x[0].a) : x[0];", [1.0, 2.0, 4.0, 1.0]),
        ("x[i] = (x[i].a = v.x, S(x[i].b, x[i].a));", [1.0, 2.0, 4.0, 1.0]),
    ];
    let bodies = rows.map(|(body, want)| (format!("{X} {body} {R}"), want));
    check("#version 300 es\nin vec4 v;\nout vec4 r;\n", &bodies.each_ref().map(|(body, want)| (D, &**body, *want)));
}

/// The index is evaluated once, and before the right side (GLSL ES 3.00,
/// section 5.8).
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn the_index_of_an_assigned_structure_is_evaluated_once() {
    const D: &str = "struct S { float a; float b; };";
    let rows = [
        ("x[i--] = S(v.w, v.z); r = vec4(x[0].a, x[1].a, x[1].b, float(i));", [1.0, 4.0, 3.0, 0.0]),
        ("x[i] = S(v.w, float(i = 0)); r = vec4(x[0].a, x[0].b, x[1].a, x[1].b);", [1.0, 2.0, 4.0, 0.0]),
        ("S t = x[i--]; r = vec4(t.a, t.b, x[0].a, float(i));", [3.0, 4.0, 1.0, 0.0]),
    ];
    let bodies = rows.map(|(body, want)| (format!("{X} {body}"), want));
    check("#version 300 es\nin vec4 v;\nout vec4 r;\n", &bodies.each_ref().map(|(body, want)| (D, &**body, *want)));
}

/// Structures with structure, array, matrix, integer and boolean members,
/// and an element below two indices that are not constant.
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn an_indexed_structure_of_other_members_is_assigned_whole() {
    const T: &str = "struct T { float x; float y; };";
    let rows = [
        (
            "struct S { T t; float c[2]; };",
            "S x[2]; x[0].t = T(v.x, v.y); x[0].c[0] = v.z; x[0].c[1] = v.w; x[1].t = T(v.w, v.w); x[1].c = x[0].c; \
             x[i] = x[0]; r = vec4(x[1].t.x, x[1].t.y, x[1].c[0], x[1].c[1]);",
            [1.0, 2.0, 3.0, 4.0],
        ),
        (
            "struct S { T t; float c; };",
            "S x[2] = S[2](S(T(v.x, v.y), v.z), S(T(v.y, v.z), v.w)); x[i] = S(T(x[i].c, x[i].t.x), x[i].t.y); \
             r = vec4(x[1].t.x, x[1].t.y, x[1].c, x[0].t.x);",
            [4.0, 2.0, 3.0, 1.0],
        ),
        (
            "struct S { T t; float c; };",
            "S x[2] = S[2](S(T(v.x, v.y), v.z), S(T(v.y, v.z), v.w)); x[i].t = T(x[i].t.y, x[i].t.x); \
             r = vec4(x[1].t.x, x[1].t.y, x[1].c, x[0].t.x);",
            [3.0, 2.0, 4.0, 1.0],
        ),
        (
            "struct S { mat2 m; };",
            "S x[2] = S[2](S(mat2(v)), S(mat2(v.wzyx))); x[i] = S(mat2(x[i].m[1], x[0].m[1])); \
             r = vec4(x[1].m[0], x[1].m[1]);",
            [2.0, 1.0, 3.0, 4.0],
        ),
        (
            "struct S { int n; vec2 p; bool q; };",
            "S x[2] = S[2](S(5, v.xy, true), S(2, v.zw, false)); x[i] = S(x[i].n + 1, x[i].p.yx, x[0].q); \
             r = vec4(x[1].n == 3 ? v.z : v.y, x[1].p, x[1].q ? v.x : v.y);",
            [3.0, 4.0, 3.0, 1.0],
        ),
        (
            "struct S { T t[2]; };",
            "S x[2]; x[0].t[0] = T(v.x, v.x); x[0].t[1] = T(v.y, v.y); x[1].t[0] = T(v.z, v.z); x[1].t[1] = T(v.z, v.w); \
             x[i].t[1 - i] = T(x[i].t[i].y, x[i].t[1 - i].x); \
             r = vec4(x[1].t[0].x, x[1].t[0].y, x[0].t[1].x, x[0].t[0].x);",
            [4.0, 3.0, 2.0, 1.0],
        ),
    ];
    let rows = rows.map(|(s, body, want)| (format!("{T} {s}"), format!("int i = int(v.y > v.x); {body}"), want));
    check("#version 300 es\nin vec4 v;\nout vec4 r;\n", &rows.each_ref().map(|(d, body, want)| (&**d, &**body, *want)));
}

/// GLSL ES 1.00: the index is a loop's.
#[test]
fn a_structure_indexed_by_a_loop_is_assigned_whole() {
    check(
        ES2,
        &[(
            "struct S { float a; float b; };",
            "S x[2]; S t = S(v.x, v.y); for (int k = 0; k < 2; k++) { x[k] = t; t = S(v.z, x[k].b + v.y); } \
             r = vec4(x[0].a, x[0].b, x[1].a, x[1].b);",
            [1.0, 2.0, 3.0, 4.0],
        )],
    );
}

/// The index on the left is evaluated before the right side (GLSL ES 1.00 and
/// 3.00, section 5.8), which here changes `i` from 1 to 0 or sees the step of
/// it: element, column, lane or element of an array member 1 is written.
#[test]
fn the_index_of_the_target_is_evaluated_before_the_value() {
    const F: &str = "float f(inout int k) { k = 0; return v.y; }";
    const G: &str = "int g;\nfloat f() { g = 0; return v.y; }";
    const S: &str = "struct S { float c; float a[2]; };";
    const X: &str = "float x[2]; x[0] = v.x; x[1] = v.z;";
    const Q: &str = "vec4 q = v;";
    const M: &str = "mat2 m = mat2(v.x, v.y, v.z, v.w);";
    const A: &str = "vec2 a[2]; a[0] = v.xy; a[1] = v.zw;";
    const RX: &str = "r = vec4(x[0], x[1], v.x, v.w);";
    const RM: &str = "r = vec4(m[0], m[1]);";
    const RA: &str = "r = vec4(a[0], a[1]);";
    let rows = [
        ("", X, "x[i] = (i = 0, v.y);", RX, [1.0, 2.0, 1.0, 4.0]),
        (F, X, "x[i] = f(i);", RX, [1.0, 2.0, 1.0, 4.0]),
        (G, X, "g = i; x[g] = f();", RX, [1.0, 2.0, 1.0, 4.0]),
        ("", X, "x[i] += (i = 0, v.x);", RX, [1.0, 4.0, 1.0, 4.0]),
        ("", X, "x[i--] = i == 0 ? v.y : v.w;", RX, [1.0, 2.0, 1.0, 4.0]),
        ("", X, "x[i--] += i == 0 ? v.x : v.y;", RX, [1.0, 4.0, 1.0, 4.0]),
        ("", X, "float n = (x[i] = (i = 0, v.y));", "r = vec4(n, x[0], x[1], v.w);", [2.0, 1.0, 2.0, 4.0]),
        ("", X, "float n = (x[i--] = v.y);", "r = vec4(n, x[0], x[1], float(i));", [2.0, 1.0, 2.0, 0.0]),
        /* the index of the index: k[1] is 1, k[0] is 0 */
        ("", X, "int k[2]; k[0] = 0; k[1] = i; x[k[i]] = (i = 0, v.y);", RX, [1.0, 2.0, 1.0, 4.0]),
        ("", X, "int k[2]; k[0] = 0; k[1] = i; x[k[i]] = (k[1] = 0, v.y);", RX, [1.0, 2.0, 1.0, 4.0]),
        ("", Q, "q[i] = (i = 0, v.w);", "r = q;", [1.0, 4.0, 3.0, 4.0]),
        (F, Q, "q[i + 2] = f(i);", "r = q;", [1.0, 2.0, 3.0, 2.0]),
        ("", Q, "q[i] += (i = 0, v.x);", "r = q;", [1.0, 3.0, 3.0, 4.0]),
        ("", M, "m[i] = (i = 0, v.yx);", RM, [1.0, 2.0, 2.0, 1.0]),
        ("", M, "m[i][1] = (i = 0, v.x);", RM, [1.0, 2.0, 3.0, 1.0]),
        ("", M, "m[1][i] = (i = 0, v.x);", RM, [1.0, 2.0, 3.0, 1.0]),
        ("", M, "int j = i; m[i][j] = (i = 0, j = 0, v.x);", RM, [1.0, 2.0, 3.0, 1.0]),
        ("", A, "a[i].yx = (i = 0, v.xy);", RA, [1.0, 2.0, 2.0, 1.0]),
        (
            S,
            "S s; s.c = v.w; s.a[0] = v.x; s.a[1] = v.z;",
            "s.a[i] = (i = 0, v.y);",
            "r = vec4(s.a[0], s.a[1], s.c, v.x);",
            [1.0, 2.0, 4.0, 1.0],
        ),
    ];
    let bodies = rows.map(|(d, x, stmt, r, want)| (d, format!("{x} int i = int(v.y > v.x); {stmt} {r}"), want));
    check(ES2, &bodies.each_ref().map(|(d, body, want)| (*d, &**body, *want)));
}
