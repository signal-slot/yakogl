// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A matrix as the value of an assignment (`a = b = c`, `m = (a *= b)`) and of
//! a sequence (`(i++, m)`, also in an arm of `?:`), and an element of a local
//! matrix array at an index that is not constant as a destination
//! (`ms[i] += n`, `ms[i++]++`), in the code of each back end. Every side
//! effect is made once, and in the chosen arm of `?:` only (GLSL ES 1.00 and
//! 3.00, section 5.9); the index on the left comes before the right side
//! (section 5.8). The front end refused these forms ("this matrix expression
//! is not lowered yet", "a matrix element chosen at run time is not lowered
//! yet").
//!
//! The values are run as in tests/glsl_matrix_select_effects.rs: each row is
//! a vertex shader and a fragment shader, its generated code runs on the host
//! interpreter of its back end and what it writes is compared with the value
//! worked out by hand from the GLSL source. The vertex shader reads the
//! attribute `v` = (1, 2, 3, 4) and writes `r` to a varying; the fragment
//! shader reads the varying `v` = (1, 2, 3, 4) / 5 and writes `r` as its
//! RGBA8 colour, so a row computes with the numbers 0 to 5 and writes them
//! times `v.x`. HOST-ONLY: nothing is drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test glsl_matrix_value_forms
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test glsl_matrix_value_forms
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test glsl_matrix_value_forms
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test glsl_matrix_value_forms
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

/// Of every row: `f` counts its calls in `g`; `a` is (1, 2), (3, 4) and `b`
/// (4, 3), (2, 1), both found at run time; `m * q` swaps the columns of `m`
/// and `q * m` its rows; `i` is 0, `j` 1 and `t` true at run time.
const DECLS: &str = "struct S { float n; mat2 m; };\nint g = 0;\n\
                     mat2 f() { g++; return mat2(4.0, 3.0, 2.0, 1.0); }\nint one() { g++; return 1; }";
const SETUP: &str = "bool t = v.y > v.x; int i = int(v.x > v.y); int j = int(t); \
                     mat2 a = mat2(1.0, 2.0, 3.0, 4.0) * float(j); mat2 b = mat2(4.0, 3.0, 2.0, 1.0) * float(j); \
                     mat2 q = mat2(0.0, 1.0, 1.0, 0.0); mat2 m = q;";

/// Rows of (statements, the four numbers read after them, their values)
/// after `head`, [`DECLS`], [`SETUP`] and `setup`.
fn rows(head: &str, setup: &str, cases: &[(&str, &str, [f32; 4])]) {
    let bodies: Vec<String> =
        cases.iter().map(|(stmts, read, _)| format!("{SETUP} {setup} {stmts} r = vec4({read}) * v.x;")).collect();
    let cases: Vec<_> = bodies.iter().zip(cases).map(|(body, c)| (DECLS, &**body, c.2)).collect();
    check(head, &cases);
}

/// The value of an assignment is what it stored, and the variable has it too.
#[test]
fn an_assignment_is_a_matrix_value() {
    rows(
        ES2,
        "S s; s.m = a;",
        &[
            ("m = a = b;", "m[0], a[1]", [4.0, 3.0, 2.0, 1.0]),
            ("mat2 c = m = a = b;", "c[0].x, m[0].y, a[1]", [4.0, 3.0, 2.0, 1.0]),
            ("m = (a += q);", "m[0], a[1]", [1.0, 3.0, 4.0, 4.0]),
            ("m = (b -= q);", "m[0], b[1]", [4.0, 2.0, 1.0, 1.0]),
            ("m = (a *= q);", "m[0], a[1]", [3.0, 4.0, 1.0, 2.0]),
            ("m = a = f();", "m[0], a[1].x, g", [4.0, 3.0, 2.0, 1.0]),
            ("s.m = a = b;", "s.m[0], a[1]", [4.0, 3.0, 2.0, 1.0]),
            ("m = s.m = b;", "m[0], s.m[1]", [4.0, 3.0, 2.0, 1.0]),
            ("m = (s.m += q);", "m[0], s.m[1]", [1.0, 3.0, 4.0, 4.0]),
            /* a later assignment does not change the value read */
            ("m = (a = b) - (a = q);", "m[0], a[0]", [4.0, 2.0, 0.0, 1.0]),
            ("m = a + (a = q);", "m[0], a[1]", [1.0, 3.0, 1.0, 0.0]),
            ("vec2 c = (a = b)[0];", "c, a[1]", [4.0, 3.0, 2.0, 1.0]),
            ("vec2 c = (a = b)[j];", "c, a[0]", [2.0, 1.0, 4.0, 3.0]),
            ("bool e = (a = b) == b;", "e, a[0], a[1].x", [1.0, 4.0, 3.0, 2.0]),
        ],
    );
}

/// A product reads the columns of an operand more than once; what the operand
/// does is done once, the left operand's first.
#[test]
fn an_operand_of_a_product_is_evaluated_once() {
    rows(
        ES2,
        "",
        &[
            ("m = (a = b) * q;", "m", [2.0, 1.0, 4.0, 3.0]),
            ("m = (a += q) * q;", "m[0], a[0]", [4.0, 4.0, 1.0, 3.0]),
            ("m = q * (q = a);", "m", [2.0, 1.0, 4.0, 3.0]),
            ("m = a++ * q;", "m[0], a[0]", [3.0, 4.0, 2.0, 3.0]),
            ("m = (i++, b) * q;", "m[0], i, m[1].x", [2.0, 1.0, 1.0, 4.0]),
            ("m *= (m = a);", "m", [2.0, 1.0, 4.0, 3.0]),
            ("vec2 c = (a += q) * vec2(1.0, 0.0);", "c, a[1]", [1.0, 3.0, 4.0, 4.0]),
            ("vec2 c = q * (q = a)[0];", "c, q[0]", [2.0, 1.0, 1.0, 2.0]),
            ("vec2 c = ((q = b) * m) * vec2(1.0, 0.0);", "c, q[0]", [2.0, 1.0, 4.0, 3.0]),
            ("vec2 c = vec2(1.0, 0.0) * (a += q);", "c, a[0]", [1.0, 4.0, 1.0, 3.0]),
            ("vec2 c = (i++, b) * vec2(1.0, 0.0);", "c, i, g", [4.0, 3.0, 1.0, 0.0]),
        ],
    );
}

/// `(x, m)`: `x` is evaluated first and once, and the value is `m`.
#[test]
fn a_sequence_is_a_matrix_value() {
    rows(
        ES2,
        "",
        &[
            ("m = (i++, b);", "m[0], m[1].x, i", [4.0, 3.0, 2.0, 1.0]),
            ("m = (a = b, a * q);", "m[0], a[0]", [2.0, 1.0, 4.0, 3.0]),
            ("m = (f(), a);", "m[0], g, m[1].x", [1.0, 2.0, 1.0, 3.0]),
            ("m = (a, v.x, b);", "m", [4.0, 3.0, 2.0, 1.0]),
            ("m = (i++, a) + q;", "m[0], m[1].x, i", [1.0, 3.0, 4.0, 1.0]),
            ("vec2 c = (i = 1, b)[i];", "c, i, g", [2.0, 1.0, 1.0, 0.0]),
            ("i++, m = a;", "m[0], m[1].x, i", [1.0, 2.0, 3.0, 1.0]),
        ],
    );
}

/// In an arm of `?:` both are made when the arm is chosen, and only then.
#[test]
fn only_the_chosen_arm_is_evaluated() {
    rows(
        ES2,
        "",
        &[
            ("m = t ? a : (g = 4, b);", "m[0], m[1].x, g", [1.0, 2.0, 3.0, 0.0]),
            ("m = !t ? a : (g = 4, b);", "m[0], m[1].x, g", [4.0, 3.0, 2.0, 4.0]),
            ("m = t ? (i++, a) : (i--, b);", "m[0], m[1].x, i", [1.0, 2.0, 3.0, 1.0]),
            ("m = t ? (a = b) : q;", "m[0], a[1]", [4.0, 3.0, 2.0, 1.0]),
            ("m = !t ? (a = b) : q;", "m[0], a[1]", [0.0, 1.0, 3.0, 4.0]),
            ("m = !t ? (a += q) : (b -= q);", "m[0], a[0]", [4.0, 2.0, 1.0, 2.0]),
            ("m = (t ? a : (g = 4, b)) * q;", "m[0], m[1].x, g", [3.0, 4.0, 1.0, 0.0]),
            ("m = (!t ? a : (g++, b)) * q;", "m[0], m[1].x, g", [2.0, 1.0, 4.0, 1.0]),
        ],
    );
}

/// A matrix member of an element of a structure array.
#[test]
fn a_matrix_member_below_a_run_time_index() {
    const M: &str = "s[0].m[0], s[1].m[0]";
    rows(
        ES2,
        "S s[2]; s[0].m = a; s[1].m = b;",
        &[
            ("s[i + 1].m += q;", M, [1.0, 2.0, 4.0, 4.0]),
            ("s[i + 1].m *= q;", M, [1.0, 2.0, 2.0, 1.0]),
            ("s[i].m++;", M, [2.0, 3.0, 4.0, 3.0]),
            ("m = s[i++].m++;", "m[0], s[0].m[0].x, i", [1.0, 2.0, 2.0, 1.0]),
            ("m = s[i++].m = b;", "m[0], s[0].m[1].x, i", [4.0, 3.0, 2.0, 1.0]),
            ("m = (s[i++].m += q);", "m[0], s[0].m[1].x, i", [1.0, 3.0, 4.0, 1.0]),
        ],
    );
}

/// GLSL ES 3.00: an element of an array of matrices. The other element keeps
/// its value.
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn an_element_of_a_matrix_array_is_assigned_and_stepped() {
    const E: &str = "ms[0][0], ms[1][0]";
    rows(
        ES3,
        "mat2 ms[2] = mat2[2](a, b);",
        &[
            ("ms[0] *= 2.0;", E, [2.0, 4.0, 4.0, 3.0]),
            ("ms[1]--;", E, [1.0, 2.0, 3.0, 2.0]),
            ("ms[j] = q;", E, [1.0, 2.0, 0.0, 1.0]),
            ("ms[j] += q;", E, [1.0, 2.0, 4.0, 4.0]),
            ("ms[j] *= q;", E, [1.0, 2.0, 2.0, 1.0]),
            ("ms[i] *= 2.0;", E, [2.0, 4.0, 4.0, 3.0]),
            ("ms[i + 1] -= q;", E, [1.0, 2.0, 4.0, 2.0]),
            ("--ms[j];", E, [1.0, 2.0, 3.0, 2.0]),
            ("for (int k = 0; k < 2; k++) { ms[k] *= q; }", E, [3.0, 4.0, 2.0, 1.0]),
            /* the index is evaluated once */
            ("ms[i++] += q;", "ms[0][0], ms[1][0].x, i", [1.0, 3.0, 4.0, 1.0]),
            ("ms[i++]++;", "ms[0][0], ms[1][0].x, i", [2.0, 3.0, 4.0, 1.0]),
            ("int k = 0; ms[k++] += q;", "ms[0][0], ms[1][0].x, k", [1.0, 3.0, 4.0, 1.0]),
            ("ms[one()] *= q;", "ms[0][0].x, ms[1][0], g", [1.0, 2.0, 1.0, 1.0]),
            /* and before the right side */
            ("ms[i] = (i = 1, q);", E, [0.0, 1.0, 4.0, 3.0]),
            ("ms[i] += (i = 1, q);", E, [1.0, 3.0, 4.0, 3.0]),
            /* as values */
            ("m = ms[i++]++;", "m[0], ms[0][0].x, i", [1.0, 2.0, 2.0, 1.0]),
            ("m = ++ms[i++];", "m[0], ms[0][1].x, i", [2.0, 3.0, 4.0, 1.0]),
            ("m = ms[i++] = b;", "m[0], ms[0][1].x, i", [4.0, 3.0, 2.0, 1.0]),
            ("m = (ms[i++] += q);", "m[0], ms[0][1].x, i", [1.0, 3.0, 4.0, 1.0]),
            ("m = (ms[1] *= q);", "m[0], ms[1][1]", [2.0, 1.0, 4.0, 3.0]),
            ("ms[0] = ms[j] = q;", E, [0.0, 1.0, 0.0, 1.0]),
            ("m = ms[j]++ * q;", "m[0], ms[1][0]", [2.0, 1.0, 5.0, 4.0]),
            ("m = !t ? ms[i++]++ : a;", "m[0], ms[0][0].x, i", [1.0, 2.0, 1.0, 0.0]),
        ],
    );
}

/// GLSL ES 3.00: matrices that are not square. `c` is (1, 2, 3), (4, 5, 0) and
/// `d` (5, 4, 3), (2, 1, 0); `e` is (1, 2), (3, 4), (5, 0), and `e * p` its
/// columns from the second on.
#[cfg(not(feature = "report-es2"))] // a report-es2 build refuses GLSL ES 3.00
#[test]
fn matrices_that_are_not_square() {
    rows(
        ES3,
        "mat2x3 c = mat2x3(1.0, 2.0, 3.0, 4.0, 5.0, 0.0) * float(j); mat2x3 d = mat2x3(5.0, 4.0, 3.0, 2.0, 1.0, 0.0); \
         mat3x2 e = mat3x2(1.0, 2.0, 3.0, 4.0, 5.0, 0.0) * float(j); \
         mat3 p = mat3(0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0); mat2x3 x[2] = mat2x3[2](c, d); \
         mat3x2 y[2] = mat3x2[2](e, e); mat2x3 n; mat3x2 w;",
        &[
            ("n = c = d;", "n[0].xz, c[1].xy", [5.0, 3.0, 2.0, 1.0]),
            ("n = (c *= q);", "n[0].xy, c[1].zx", [4.0, 5.0, 3.0, 1.0]),
            ("n = (c = d) * q;", "n[0].xy, n[1].zx", [2.0, 1.0, 3.0, 5.0]),
            ("w = (e *= p);", "w[0], e[1]", [3.0, 4.0, 5.0, 0.0]),
            ("w = transpose(c = d);", "w[0], w[2].x, c[0].y", [5.0, 2.0, 3.0, 4.0]),
            ("vec2 k = (i++, e) * vec3(0.0, 1.0, 0.0);", "k, i, g", [3.0, 4.0, 1.0, 0.0]),
            ("n = t ? c : (g = 4, d);", "n[0].xz, n[1].y, g", [1.0, 3.0, 5.0, 0.0]),
            ("n = !t ? c : (g = 4, d);", "n[0].xz, n[1].y, g", [5.0, 3.0, 1.0, 4.0]),
            ("x[i] = d;", "x[0][0], x[1][1].x", [5.0, 4.0, 3.0, 2.0]),
            ("--x[j];", "x[1][0], x[0][0].x", [4.0, 3.0, 2.0, 1.0]),
            ("n = (x[i++] *= q);", "n[0].xy, x[0][1].z, i", [4.0, 5.0, 3.0, 1.0]),
            ("y[j] *= p;", "y[1][0], y[0][0]", [3.0, 4.0, 1.0, 2.0]),
            ("w = y[i++]--;", "w[1], y[0][1].y, i", [3.0, 4.0, 3.0, 1.0]),
        ],
    );
}
