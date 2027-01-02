// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! What an operand of a matrix operation does is done once, and the operands
//! are evaluated from left to right, in the code of each back end. A product
//! of two matrices is a sum for each column of the result, and the front end
//! lowered the left operand for each: `m = f() * q;` with
//! `mat2 f() { g++; .. }` left `g` at 2.
//!
//! The values are run as in tests/glsl_matrix_value_forms.rs: each row is a
//! vertex shader and a fragment shader, its generated code runs on the host
//! interpreter of its back end and what it writes is compared with the value
//! worked out by hand from the GLSL source. The vertex shader reads the
//! attribute `v` = (1, 2, 3, 4) and writes `r` to a varying; the fragment
//! shader reads the varying `v` = (1, 2, 3, 4) / 5 and writes `r` as its
//! RGBA8 colour, so a row computes with the numbers 0 to 5 and writes them
//! times `v.x`. HOST-ONLY: nothing is drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test glsl_matrix_operand_once
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test glsl_matrix_operand_once
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test glsl_matrix_operand_once
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test glsl_matrix_operand_once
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

/// The attribute `v`.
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
    /* one shader at a time: the compiler's output is thrown away after `read` */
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
    let r = read(&sh);
    /* nothing of `sh` is used from here on */
    yakogl::shaderc::online::backend::forget_compiled();
    r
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
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
const ES3: &str = "#version 300 es\nin vec4 v;\nout vec4 r;\n";

/// Of every row: `f`, `twice`, `zero`, `zerov`, `column`, `one` and
/// `nested` write the global `g`, where the order of two of them shows too;
/// `zero` and `zerov` clear the global matrix `w`. `plain` writes nothing.
/// `f()` is (4, 3), (2, 1) and `a` (1, 2), (3, 4); `m * q` swaps the columns
/// of `m` and `q * m` its rows; `i` is 0, `j` 1 and `t` true at run time.
const DECLS: &str = "struct S { float n; mat2 m; };\nint g = 0;\nmat2 w;\n\
                     mat2 f() { g++; return mat2(4.0, 3.0, 2.0, 1.0); }\n\
                     mat2 twice() { g *= 2; return mat2(0.0, 1.0, 1.0, 0.0); }\n\
                     mat2 zero() { g++; w = mat2(0.0); return mat2(0.0, 1.0, 1.0, 0.0); }\n\
                     vec2 zerov() { g++; w = mat2(0.0); return vec2(0.0, 1.0); }\n\
                     vec2 column() { g++; return vec2(1.0, 2.0); }\n\
                     int one() { g++; return 1; }\n\
                     mat2 nested() { mat2 x = f(); return x; }\n\
                     mat2 plain() { mat2 x = mat2(4.0, 3.0, 2.0, 1.0); x[0].x += 1.0; return x; }\n\
                     mat2 step(inout int n) { n++; return mat2(4.0, 3.0, 2.0, 1.0); }";
const SETUP: &str = "bool t = v.y > v.x; int i = int(v.x > v.y); int j = int(t); \
                     mat2 a = mat2(1.0, 2.0, 3.0, 4.0) * float(j); mat2 q = mat2(0.0, 1.0, 1.0, 0.0); mat2 m = q; w = a;";

/// Rows of (statements, the four numbers read after them, their values)
/// after `head`, [`DECLS`], `decls`, [`SETUP`] and `setup`.
fn rows(head: &str, decls: &str, setup: &str, cases: &[(&str, &str, [f32; 4])]) {
    let decls = format!("{DECLS}\n{decls}");
    let bodies: Vec<String> =
        cases.iter().map(|(stmts, read, _)| format!("{SETUP} {setup} {stmts} r = vec4({read}) * v.x;")).collect();
    let cases: Vec<_> = bodies.iter().zip(cases).map(|(body, c)| (&*decls, &**body, c.2)).collect();
    check(head, &cases);
}

/// Three of the matrix's numbers and the count.
const G: &str = "m[0], m[1].x, g";
const I: &str = "m[0], m[1].x, i";

#[test]
fn the_left_operand_of_a_product() {
    rows(
        ES2,
        "",
        "",
        &[
            ("m = f() * q;", G, [2.0, 1.0, 4.0, 1.0]),
            ("m = nested() * q;", G, [2.0, 1.0, 4.0, 1.0]),
            ("m = step(i) * q;", I, [2.0, 1.0, 4.0, 1.0]),
            ("m = mat2(float(i++), 2.0, 3.0, 4.0) * q;", "m[0], m[1].y, i", [3.0, 4.0, 2.0, 1.0]),
            ("m = (t ? f() : a) * q;", G, [2.0, 1.0, 4.0, 1.0]),
            ("m = (!t ? f() : a) * q;", G, [3.0, 4.0, 1.0, 0.0]),
            ("m = (f() + q) * q;", G, [3.0, 1.0, 4.0, 1.0]),
            ("m = (-f()) * (-q);", G, [2.0, 1.0, 4.0, 1.0]),
            ("m = (a * float(one())) * q;", G, [3.0, 4.0, 1.0, 1.0]),
            ("m = matrixCompMult(f(), q) * q;", G, [2.0, 0.0, 0.0, 1.0]),
            ("m = plain() * q;", G, [2.0, 1.0, 5.0, 0.0]),
        ],
    );
}

#[test]
fn both_operands_of_a_product_from_left_to_right() {
    rows(
        ES2,
        "",
        "",
        &[
            ("m = q * f();", G, [3.0, 4.0, 1.0, 1.0]),
            ("m = f() * twice();", G, [2.0, 1.0, 4.0, 2.0]),
            ("m = twice() * f();", G, [3.0, 4.0, 1.0, 1.0]),
            /* the right one writes what the left one reads */
            ("m = w * zero();", G, [3.0, 4.0, 1.0, 1.0]),
            ("m = zero() * w;", G, [0.0, 0.0, 0.0, 1.0]),
            ("m = mat2(float(i), 2.0, 3.0, 4.0) * mat2(0.0, float(++i), 1.0, 0.0);", I, [3.0, 4.0, 0.0, 1.0]),
        ],
    );
}

#[test]
fn a_compound_product() {
    rows(
        ES2,
        "",
        "S x; x.m = a; S xs[2]; xs[0].m = a; xs[1].m = q;",
        &[
            ("m *= f();", G, [3.0, 4.0, 1.0, 1.0]),
            ("g = 1; m = a; m *= twice();", G, [3.0, 4.0, 1.0, 2.0]),
            ("w *= zero();", "w[0], w[1].x, g", [3.0, 4.0, 1.0, 1.0]),
            ("m = a; m *= mat2(0.0, float(++i), 1.0, 0.0);", I, [3.0, 4.0, 1.0, 1.0]),
            ("m *= f() * q;", G, [1.0, 2.0, 3.0, 1.0]),
            ("m = xs[i++].m;", I, [1.0, 2.0, 3.0, 1.0]),
            ("m = xs[i++].m * q;", I, [3.0, 4.0, 1.0, 1.0]),
            ("x.m *= zero();", "x.m[0], x.m[1].x, g", [3.0, 4.0, 1.0, 1.0]),
        ],
    );
}

#[test]
fn products_of_three_matrices() {
    rows(
        ES2,
        "",
        "",
        &[
            ("m = f() * q * q;", G, [4.0, 3.0, 2.0, 1.0]),
            ("m = q * f() * q;", G, [1.0, 2.0, 3.0, 1.0]),
            ("m = q * (f() * q);", G, [1.0, 2.0, 3.0, 1.0]),
            ("m = q * q * f();", G, [4.0, 3.0, 2.0, 1.0]),
            ("m = f() * twice() * q;", G, [4.0, 3.0, 2.0, 2.0]),
            ("m = f() * (q * twice());", G, [4.0, 3.0, 2.0, 2.0]),
            ("m = w * q * zero();", G, [1.0, 2.0, 3.0, 1.0]),
            ("vec2 c = f() * q * vec2(1.0, 0.0);", "c, g, i", [2.0, 1.0, 1.0, 0.0]),
            ("vec2 c = f() * twice() * vec2(1.0, 0.0);", "c, g, i", [2.0, 1.0, 2.0, 0.0]),
        ],
    );
}

#[test]
fn a_product_with_a_vector() {
    rows(
        ES2,
        "",
        "",
        &[
            ("vec2 c = f() * vec2(0.0, 1.0);", "c, g, i", [2.0, 1.0, 1.0, 0.0]),
            ("vec2 c = vec2(0.0, 1.0) * f();", "c, g, i", [3.0, 1.0, 1.0, 0.0]),
            ("vec2 c = a * vec2(0.0, float(one()));", "c, g, i", [3.0, 4.0, 1.0, 0.0]),
            ("vec2 c = w * zerov();", "c, g, i", [3.0, 4.0, 1.0, 0.0]),
            ("vec2 c = zerov() * w;", "c, g, i", [0.0, 0.0, 1.0, 0.0]),
            ("vec2 c = (w * q) * zerov();", "c, g, i", [1.0, 2.0, 1.0, 0.0]),
            ("vec2 c = mat2(float(i++), 2.0, 3.0, 4.0) * vec2(float(i), 0.0);", "c, i, g", [0.0, 2.0, 1.0, 0.0]),
        ],
    );
}

/// The other operations that read a matrix by its columns.
#[test]
fn operations_by_column() {
    rows(
        ES2,
        "mat3 f3() { g++; return mat3(4.0, 3.0, 0.0, 2.0, 1.0, 0.0, 5.0, 5.0, 5.0); }",
        "",
        &[
            ("m = f() + q;", G, [4.0, 4.0, 3.0, 1.0]),
            ("m = q + f();", G, [4.0, 4.0, 3.0, 1.0]),
            ("m = w + zero();", G, [1.0, 3.0, 4.0, 1.0]),
            ("m = f() - q;", G, [4.0, 2.0, 1.0, 1.0]),
            ("m = f() / float(one());", G, [4.0, 3.0, 2.0, 2.0]),
            ("m = float(one()) * f();", G, [4.0, 3.0, 2.0, 2.0]),
            ("m += f();", G, [4.0, 4.0, 3.0, 1.0]),
            ("m = -f(); m = -m;", G, [4.0, 3.0, 2.0, 1.0]),
            ("m = matrixCompMult(f(), q);", G, [0.0, 3.0, 2.0, 1.0]),
            ("bool e = f() == a;", "e, g, i, j", [0.0, 1.0, 0.0, 1.0]),
            ("bool e = f() == f();", "e, g, i, j", [1.0, 2.0, 0.0, 1.0]),
            ("bool e = f() != a;", "e, g, i, j", [1.0, 1.0, 0.0, 1.0]),
            ("m = mat2(f());", G, [4.0, 3.0, 2.0, 1.0]),
            ("mat3 n = mat3(f());", "n[0].xy, n[2].z, g", [4.0, 3.0, 1.0, 1.0]),
            ("m = mat2(f3());", G, [4.0, 3.0, 2.0, 1.0]),
            ("m = mat2(column(), column());", G, [1.0, 2.0, 1.0, 2.0]),
            ("vec2 c = f()[1];", "c, g, i", [2.0, 1.0, 1.0, 0.0]),
            ("vec2 c = f()[j];", "c, g, i", [2.0, 1.0, 1.0, 0.0]),
            ("vec2 c = f()[one()];", "c, g, i", [2.0, 1.0, 2.0, 0.0]),
            ("vec2 c = step(i)[i];", "c, i, g", [2.0, 1.0, 1.0, 0.0]),
            ("float c = f()[1][0];", "c, g, i, j", [2.0, 1.0, 0.0, 1.0]),
        ],
    );
}

/// GLSL ES 3.00: the matrix functions and arrays of matrices.
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn the_functions_and_arrays_of_es3() {
    rows(
        ES3,
        "mat2[2] both() { g++; return mat2[2](mat2(1.0), mat2(4.0, 3.0, 2.0, 1.0)); }\n\
         mat3 turn() { g++; return mat3(0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0); }",
        "mat2 ms[2] = mat2[2](a, q);",
        &[
            ("m = transpose(f());", G, [4.0, 2.0, 3.0, 1.0]),
            ("m = transpose(f()) * q;", G, [3.0, 1.0, 4.0, 1.0]),
            ("g = 1; m = inverse(twice());", G, [0.0, 1.0, 1.0, 2.0]),
            ("g = 1; m = inverse(twice()) * a;", G, [2.0, 1.0, 4.0, 2.0]),
            ("mat3 n = inverse(turn());", "n[0].yz, n[1].x, g", [0.0, 1.0, 1.0, 1.0]),
            ("float d = -determinant(f());", "d, g, i, j", [2.0, 1.0, 0.0, 1.0]),
            ("float d = determinant(turn());", "d, g, i, j", [1.0, 1.0, 0.0, 1.0]),
            ("m = outerProduct(column(), vec2(1.0, 2.0));", G, [1.0, 2.0, 2.0, 1.0]),
            ("m = outerProduct(vec2(1.0, 2.0), column());", G, [1.0, 2.0, 2.0, 1.0]),
            ("m = outerProduct(column(), vec2(1.0, 2.0)) * q;", G, [2.0, 4.0, 1.0, 1.0]),
            ("m = outerProduct(w[0], zerov());", G, [0.0, 0.0, 1.0, 1.0]),
            ("m = ms[i++];", I, [1.0, 2.0, 3.0, 1.0]),
            ("m = ms[i++] * q;", I, [3.0, 4.0, 1.0, 1.0]),
            ("m = ms[i++] * ms[i];", I, [3.0, 4.0, 1.0, 1.0]),
            ("m = ms[i++] * ms[i++] * q;", I, [1.0, 2.0, 3.0, 2.0]),
            ("m = both()[1] * q;", G, [2.0, 1.0, 4.0, 1.0]),
            ("m = both()[j] * q;", G, [2.0, 1.0, 4.0, 1.0]),
            ("float k; m = mat2(modf(v.x / v.x * 2.0, k), 1.0, k, 1.0) * q;", "m[0], m[1].y, k", [2.0, 1.0, 1.0, 2.0]),
        ],
    );
}

/// GLSL ES 3.00: matrices that are not square. `tall()` is (1, 2, 3),
/// (4, 5, 0) and `wide()` (1, 2), (3, 4), (5, 0); `x * p` has the columns of
/// `x` from the second on.
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn matrices_that_are_not_square() {
    rows(
        ES3,
        "mat2x3 tall() { g++; return mat2x3(1.0, 2.0, 3.0, 4.0, 5.0, 0.0); }\n\
         mat3x2 wide() { g++; return mat3x2(1.0, 2.0, 3.0, 4.0, 5.0, 0.0); }\n\
         mat3x2 pick() { g *= 2; return mat3x2(0.0, 1.0, 1.0, 0.0, 0.0, 0.0); }\n\
         mat4x2 four() { g *= 2; return mat4x2(0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0); }",
        "mat3 p = mat3(0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0); mat2x3 n; mat3x2 k;",
        &[
            ("n = tall() * q;", "n[0].xy, n[1].z, g", [4.0, 5.0, 3.0, 1.0]),
            ("k = wide() * p;", "k[0], k[2].x, g", [3.0, 4.0, 1.0, 1.0]),
            ("k = q * wide();", "k[0], k[2].y, g", [2.0, 1.0, 5.0, 1.0]),
            /* two columns in, three and four out */
            ("mat3 x = tall() * pick();", "x[0].xy, x[1].z, g", [4.0, 5.0, 3.0, 2.0]),
            ("mat4x3 x = tall() * four();", "x[0].xy, x[3].x, g", [4.0, 5.0, 4.0, 2.0]),
            ("n *= twice();", "g, g, g, g", [0.0, 0.0, 0.0, 0.0]),
            (
                "k = wide(); k *= mat3(0.0, float(++i), 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0);",
                "k[0], k[2].x, i",
                [3.0, 4.0, 1.0, 1.0],
            ),
            ("n = tall() * q * q;", "n[0].xy, n[1].x, g", [1.0, 2.0, 4.0, 1.0]),
            ("vec3 c = tall() * vec2(0.0, 1.0);", "c, g", [4.0, 5.0, 0.0, 1.0]),
            ("vec2 c = vec3(0.0, 1.0, 0.0) * tall();", "c, g, i", [2.0, 5.0, 1.0, 0.0]),
            ("k = transpose(tall());", "k[0], k[2].x, g", [1.0, 4.0, 3.0, 1.0]),
            ("n = outerProduct(vec3(1.0, 2.0, 0.0), column());", "n[0].xy, n[1].y, g", [1.0, 2.0, 4.0, 1.0]),
            ("m = mat2(tall());", G, [1.0, 2.0, 4.0, 1.0]),
            ("bool e = tall() == n;", "g, g, g, g", [1.0, 1.0, 1.0, 1.0]),
        ],
    );
}

/// A uniform matrix at an index that steps: each column is read through the
/// index, which is evaluated once. Counted in the front end's instructions,
/// as the interpreters above have no uniforms: the stores to `i` after its
/// initializer.
#[test]
fn the_index_of_a_uniform_matrix() {
    use yakogl::shaderc::online::{arena::Arena, ir::Op, lower::compile_to_ir, sema::Stage};
    let mut wrong = String::new();
    for (statement, steps) in [
        ("m = us[i++];", 1),
        ("m = us[i++] * q;", 1),
        ("m = us[i++] * us[i++];", 2),
        ("m = x[i++].m;", 1),
        ("m = x[i++].m * q;", 1),
        ("m = x[i++].k[1];", 1),
        ("m = x[i++].k[i++];", 2),
        ("m = x[i].k[i++] + us[i];", 1),
        ("m[0] = us[i++] * v.xy;", 1),
        ("m[0] = us[i++][1];", 1),
        ("m[0] = x[i++].m[1];", 1),
    ] {
        let src = format!(
            "struct S {{ mat2 m; mat2 k[2]; }};\nuniform mat2 us[2];\nuniform S x[2];\nattribute vec4 v;\n\
             void main() {{\n int i = 0; mat2 q = mat2(v); mat2 m = q;\n {statement}\n \
             gl_Position = vec4(m[0], m[1]) * float(i);\n}}\n"
        );
        let mut mem = vec![0u8; 1 << 20];
        let a = Arena::new(&mut mem);
        let l = compile_to_ir(&a, Stage::Vertex, &src).unwrap_or_else(|e| panic!("line {}: {}\n{src}", e.line, e.msg));
        let m = &l.module;
        let stored = |op: &&Op| matches!(**op, Op::StoreLocal { local, .. } if m.locals[local.0 as usize].name == "i");
        let got = m.instrs.iter().filter(stored).count() - 1;
        if got != steps {
            wrong += &format!("{statement} steps `i` {got} times, not {steps}\n");
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}
