// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! `z.m[i++][0] = f();`: an assignment to one lane of a column of a matrix
//! member, or of an element of a vector array member, evaluates the index and
//! the right side once, the index first (GLSL ES 1.00 and 3.00, section 5.8),
//! in the code of each back end. The front end evaluated both, found that the
//! destination is no whole slot, and evaluated both again: the lane went to
//! another column and `f` ran twice.
//!
//! The values are run as in tests/glsl_struct_self_assign_values.rs: each row
//! is a vertex shader and a fragment shader, its generated code runs on the
//! host interpreter of its back end and what it writes is compared with the
//! value worked out from the GLSL source. The vertex shader reads the
//! attribute `v` = (1, 2, 3, 4) and writes `r` to a varying; the fragment
//! shader reads the varying `v` = (1, 2, 3, 4) / 5 and writes `r` as its
//! RGBA8 colour, so a row computes with small numbers and writes them times
//! `v.x`. Every row with a side effect reads its counter back. HOST-ONLY:
//! nothing is drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test glsl_matrix_lane_store_once
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test glsl_matrix_lane_store_once
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test glsl_matrix_lane_store_once
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test glsl_matrix_lane_store_once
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

/// Of every row: a structure `z` and an array `s` of it, whose columns and
/// elements all start as (1, 2), a counter `i` = 0 and an index `j` = 1 found
/// at run time. `f` returns 1 and `h` returns 4; both count their calls in
/// `g`.
const DECLS: &str = "struct Z { float n; mat2 m; vec2 w[2]; ivec2 c[2]; };\n\
                     int g = 0;\nint f() { g++; return int(v.y > v.x); }\nfloat h() { g++; return 4.0; }";
const SETUP: &str = "Z z; Z s[2]; z.n = 0.0; z.m = mat2(1.0, 2.0, 1.0, 2.0); \
                     for (int k = 0; k < 2; k++) { z.w[k] = vec2(1.0, 2.0); z.c[k] = ivec2(1, 2); } \
                     s[0] = z; s[1] = z; int i = int(v.x > v.y); int j = int(v.y > v.x);";

/// Rows of (statements, the four numbers read after them, their values).
fn rows(cases: &[(&str, &str, [f32; 4])]) {
    let bodies: Vec<String> =
        cases.iter().map(|(stmts, read, _)| format!("{SETUP} {stmts} r = vec4({read}) * v.x;")).collect();
    let cases: Vec<_> = bodies.iter().zip(cases).map(|(body, c)| (DECLS, &**body, c.2)).collect();
    check(ES2, &cases);
}

/// The first lane of both columns and the two counters.
const X: &str = "z.m[0].x, z.m[1].x, float(i), float(g)";
/// The second lane of both columns and the two counters.
const Y: &str = "z.m[0].y, z.m[1].y, float(i), float(g)";

#[test]
fn a_lane_at_a_constant_index() {
    rows(&[
        ("z.m[i++][0] = 3.0;", X, [3.0, 1.0, 1.0, 0.0]),
        ("z.m[i++][1] = 3.0;", Y, [3.0, 2.0, 1.0, 0.0]),
        ("z.m[++i][0] = 3.0;", X, [1.0, 3.0, 1.0, 0.0]),
        ("z.m[f()][0] = 3.0;", X, [1.0, 3.0, 0.0, 1.0]),
    ]);
}

#[test]
fn a_right_side_with_a_side_effect() {
    rows(&[
        ("z.m[i][0] = h();", X, [4.0, 1.0, 0.0, 1.0]),
        ("z.m[j][1] = h();", Y, [2.0, 4.0, 0.0, 1.0]),
        ("z.m[i++][0] = h();", X, [4.0, 1.0, 1.0, 1.0]),
        ("z.m[f()][0] = h();", X, [1.0, 4.0, 0.0, 2.0]),
        ("z.m[j][0] = float(++i);", X, [1.0, 1.0, 1.0, 0.0]),
        ("z.m[j][0] = float(i++) + 3.0;", X, [1.0, 3.0, 1.0, 0.0]),
    ]);
}

/// The index before the right side, where one writes what the other reads.
#[test]
fn the_index_is_evaluated_first() {
    rows(&[
        ("z.m[i++][0] = float(i) + 2.0;", X, [3.0, 1.0, 1.0, 0.0]),
        ("z.m[i][0] = float(++i) + 2.0;", X, [3.0, 1.0, 1.0, 0.0]),
    ]);
}

#[test]
fn a_component_name_and_a_swizzle() {
    rows(&[
        ("z.m[i++].x = 3.0;", X, [3.0, 1.0, 1.0, 0.0]),
        ("z.m[f()].y = h();", Y, [2.0, 4.0, 0.0, 2.0]),
        ("z.m[i++].yx = vec2(3.0, 4.0);", X, [4.0, 1.0, 1.0, 0.0]),
        ("z.m[i++].yx = vec2(3.0, 4.0);", Y, [3.0, 2.0, 1.0, 0.0]),
        ("z.m[i].yx = vec2(h(), 3.0);", Y, [4.0, 2.0, 0.0, 1.0]),
    ]);
}

/// A lane chosen at run time too.
#[test]
fn a_lane_at_a_run_time_index() {
    rows(&[
        ("z.m[i++][j] = 3.0;", Y, [3.0, 2.0, 1.0, 0.0]),
        ("z.m[j][i++] = h();", X, [1.0, 4.0, 1.0, 1.0]),
        ("z.m[1][i++] = h();", X, [1.0, 4.0, 1.0, 1.0]),
    ]);
}

/// The matrix below an index of a structure array, constant and not.
#[test]
fn a_structure_in_an_array() {
    const S1: &str = "s[1].m[0].x, s[1].m[1].x, s[0].m[0].x, float(i)";
    const G1: &str = "s[1].m[0].x, s[1].m[1].x, s[0].m[1].x, float(g)";
    rows(&[
        ("s[j].m[i++][0] = 3.0;", S1, [3.0, 1.0, 1.0, 1.0]),
        ("s[1].m[i++][0] = 3.0;", S1, [3.0, 1.0, 1.0, 1.0]),
        ("s[i++].m[j][0] = 3.0;", "s[0].m[1].x, s[0].m[0].x, s[1].m[1].x, float(i)", [3.0, 1.0, 1.0, 1.0]),
        ("s[i++].m[1][0] = 3.0;", "s[0].m[1].x, s[0].m[0].x, s[1].m[1].x, float(i)", [3.0, 1.0, 1.0, 1.0]),
        ("s[1].m[j][0] = h();", G1, [1.0, 4.0, 1.0, 1.0]),
        ("s[j].m[j][0] = h();", G1, [1.0, 4.0, 1.0, 1.0]),
    ]);
}

/// The same fall-through without a matrix: one lane of an element of a vector
/// array member, and of an integer vector.
#[test]
fn a_lane_of_an_element_of_an_array_member() {
    const W: &str = "z.w[0].x, z.w[1].x, float(i), float(g)";
    const C: &str = "z.c[0].y, z.c[1].y, i, g";
    rows(&[
        ("z.w[i++][0] = 3.0;", W, [3.0, 1.0, 1.0, 0.0]),
        ("z.w[f()][0] = h();", W, [1.0, 4.0, 0.0, 2.0]),
        ("z.w[i++].x = h();", W, [4.0, 1.0, 1.0, 1.0]),
        ("s[1].w[i++][0] = h();", "s[1].w[0].x, s[1].w[1].x, float(i), float(g)", [4.0, 1.0, 1.0, 1.0]),
        ("z.c[i++][1] = 3;", C, [3.0, 2.0, 1.0, 0.0]),
        ("z.c[j][1] = f() + 2;", C, [2.0, 3.0, 0.0, 1.0]),
    ]);
}

/// The value of the assignment, its sides evaluated once.
#[test]
fn the_value_of_the_assignment() {
    rows(&[
        ("float t = (z.m[i++][0] = h());", "t, z.m[0].x, float(i), float(g)", [4.0, 4.0, 1.0, 1.0]),
        ("float t = (z.m[j][0] = h());", "t, z.m[1].x, z.m[0].x, float(g)", [4.0, 4.0, 1.0, 1.0]),
    ]);
}

/// The controls: the whole column, and a compound form, have always evaluated
/// their sides once.
#[test]
fn a_whole_column_and_a_compound_form() {
    rows(&[("z.m[i++] = vec2(h(), 3.0);", X, [4.0, 1.0, 1.0, 1.0]), ("z.m[i++][0] += h();", X, [5.0, 1.0, 1.0, 1.0])]);
}
