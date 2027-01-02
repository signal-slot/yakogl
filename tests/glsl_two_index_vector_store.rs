// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! `s[i].w[j] = v.xy;`: a vector stored through two indices that are not
//! constant, into a member of an element of a structure array (GLSL ES 1.00
//! and 3.00, section 5), in the code of each back end (issue #38043). The
//! front end joined the two index conditions into one lane and selected every
//! lane of the slot with it: V3D and PowerVR refused the program for the lanes
//! nothing had written. A swizzle or one lane of such a vector (`.yx = ..`,
//! `.x = ..`, `[k] = ..`) as the destination was refused by every back end.
//!
//! The values are run as in tests/glsl_struct_self_assign_values.rs: each row
//! is a vertex shader and a fragment shader, its generated code runs on the
//! host interpreter of its back end and what it writes is compared with the
//! value worked out from the GLSL source. The vertex shader reads the
//! attribute `v` = (1, 2, 3, 4) and writes `r` to a varying; the fragment
//! shader reads the varying `v` = (1, 2, 3, 4) / 5 and writes `r` as its
//! RGBA8 colour. The two-index rows read every component of every element
//! back, so a store that reaches another element shows. HOST-ONLY: nothing is
//! drawn on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test glsl_two_index_vector_store
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test glsl_two_index_vector_store
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test glsl_two_index_vector_store
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test glsl_two_index_vector_store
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

/// Each value of `i` and `j`, and the statements that find it at run time.
const PAIRS: [(usize, usize, &str); 4] = [
    (0, 0, "int i = int(v.x > v.y); int j = int(v.x > v.y);"),
    (0, 1, "int i = int(v.x > v.y); int j = int(v.y > v.x);"),
    (1, 0, "int i = int(v.y > v.x); int j = int(v.x > v.y);"),
    (1, 1, "int i = int(v.y > v.x); int j = int(v.y > v.x);"),
];

/// `struct S { member; } s[2];`, whose `path` names two things of `width`
/// components. Every one of the four starts as the first `width` components of
/// `v`; `op` then stores `value` (GLSL, and its components) through `i` and
/// `j`, for each pair of them, and all of `s` is read back, four components a
/// shader pair.
fn stored(member: &str, path: &str, width: usize, op: &str, value: (&str, &[f32])) {
    let into: Vec<usize> = (0..width).collect();
    stored_at(member, path, width, ("", "", &into), op, value);
}

/// [`stored`] to some lanes of what is named: `suffix` follows the second
/// index, `set` defines what it uses, and component `c` of `value` goes to
/// lane `into[c]`. The other lanes keep their values.
fn stored_at(
    member: &str,
    path: &str,
    width: usize,
    (suffix, set, into): (&str, &str, &[usize]),
    op: &str,
    value: (&str, &[f32]),
) {
    let (text, value) = value;
    assert_eq!(value.len(), into.len());
    let ty = ["float", "vec2", "vec3", "vec4"][width - 1];
    let first = &"xyzw"[..width];
    let decls = format!("struct S {{ {member}; }};");
    let mut rows: Vec<(String, [f32; 4])> = Vec::new();
    for (i, j, indices) in PAIRS {
        let mut body = format!("S s[2]; {ty} first = v.{first}; ");
        let mut names = Vec::new();
        let mut want = Vec::new();
        for a in 0..2 {
            for b in 0..2 {
                body += &format!("s[{a}].{path}[{b}] = first; ");
                for (c, &kept) in V.iter().enumerate().take(width) {
                    let lane = if width == 1 { String::new() } else { format!(".{}", &"xyzw"[c..=c]) };
                    names.push(format!("s[{a}].{path}[{b}]{lane}"));
                    let from = into.iter().position(|&lane| lane == c).filter(|_| a == i && b == j);
                    want.push(match (op, from) {
                        (_, None) => kept,
                        ("=", Some(k)) => value[k],
                        ("+=", Some(k)) => kept + value[k],
                        _ => panic!("no such operator: {op}"),
                    });
                }
            }
        }
        body += &format!("{indices} {set} s[i].{path}[j]{suffix} {op} {text};");
        for (names, want) in names.chunks(4).zip(want.chunks(4)) {
            let read = names.join(", ");
            rows.push((format!("{body} r = vec4({read});"), core::array::from_fn(|c| want[c])));
        }
    }
    let cases: Vec<(&str, &str, [f32; 4])> = rows.iter().map(|(body, want)| (&*decls, &**body, *want)).collect();
    check(ES2, &cases);
}

#[test]
fn a_vec2_of_an_array_member() {
    stored("vec2 w[2]", "w", 2, "=", ("v.zw", &[3.0, 4.0]));
}

#[test]
fn a_vec3_of_an_array_member() {
    stored("vec3 w[2]", "w", 3, "=", ("v.yzw", &[2.0, 3.0, 4.0]));
}

#[test]
fn a_vec4_of_an_array_member() {
    stored("vec4 w[2]", "w", 4, "=", ("v.wzyx", &[4.0, 3.0, 2.0, 1.0]));
}

#[test]
fn a_mat2_column() {
    stored("mat2 m", "m", 2, "=", ("v.zw", &[3.0, 4.0]));
}

#[test]
fn a_mat3_column() {
    stored("mat3 m[1]", "m[0]", 3, "=", ("v.yzw", &[2.0, 3.0, 4.0]));
}

/// A swizzle as the destination: all of a vec2, crossed.
#[test]
fn a_swizzle_of_a_vec2() {
    stored_at("vec2 w[2]", "w", 2, (".yx", "", &[1, 0]), "=", ("v.zw", &[3.0, 4.0]));
}

/// Two lanes of a vec4, out of order; the other two keep their values.
#[test]
fn a_swizzle_of_a_vec4() {
    stored_at("vec4 w[2]", "w", 4, (".zx", "", &[2, 0]), "=", ("v.wz", &[4.0, 3.0]));
}

#[test]
fn one_lane_of_a_vec2_by_name() {
    stored_at("vec2 w[2]", "w", 2, (".x", "", &[0]), "=", ("v.w", &[4.0]));
}

#[test]
fn one_lane_of_a_vec3_by_name() {
    stored_at("vec3 w[2]", "w", 3, (".y", "", &[1]), "=", ("v.w", &[4.0]));
}

#[test]
fn one_lane_at_a_constant_index() {
    stored_at("vec4 w[2]", "w", 4, ("[2]", "", &[2]), "=", ("v.x", &[1.0]));
}

/// The lane chosen at run time too: three indices, `k` = 0 and 2.
#[test]
fn one_lane_at_a_run_time_index() {
    for (k, set) in [(0, "int k = int(v.x > v.y);"), (2, "int k = 2 * int(v.y > v.x);")] {
        stored_at("vec3 w[2]", "w", 3, ("[k]", set, &[k]), "=", ("v.w", &[4.0]));
    }
}

#[test]
fn a_swizzle_of_a_matrix_column() {
    stored_at("mat3 m[1]", "m[0]", 3, (".zx", "", &[2, 0]), "=", ("v.wz", &[4.0, 3.0]));
}

/// The assignment's value is the lanes stored, its indices evaluated once.
#[test]
fn the_value_of_a_lane_assignment() {
    const D: &str = "struct S { vec2 w[2]; };";
    const B: &str = "S s[2]; for (int a = 0; a < 2; a++) { s[a].w[0] = v.xy; s[a].w[1] = v.xy; } \
                     int i = 0; int j = int(v.x > v.y);";
    let rows = [
        ("vec2 t = (s[i++].w[j].yx = v.zw); r = vec4(t, s[0].w[0]);", [3.0, 4.0, 4.0, 3.0]),
        ("float t = (s[i++].w[j][j] = v.w); r = vec4(t, float(i) * v.x, s[0].w[0]);", [4.0, 1.0, 4.0, 2.0]),
    ];
    let bodies = rows.map(|(r, want)| (format!("{B} {r}"), want));
    check(ES2, &bodies.each_ref().map(|(body, want)| (D, &**body, *want)));
}

/// One index not constant, above the vector: an element of the structure
/// array, whose member is a vector or an element of a vector array.
#[test]
fn a_swizzle_through_one_index_above_the_vector() {
    const D: &str = "struct S { vec2 u; vec2 w[2]; };";
    const B: &str = "S s[2]; for (int a = 0; a < 2; a++) { s[a].u = v.xy; s[a].w[0] = v.xy; s[a].w[1] = v.xy; } \
                     int i = int(v.y > v.x); s[i].u.yx = v.zw; s[i].w[1].x = v.w;";
    let rows = [
        ("r = vec4(s[1].u, s[0].u);", [4.0, 3.0, 1.0, 2.0]),
        ("r = vec4(s[1].w[1], s[0].w[1]);", [4.0, 2.0, 1.0, 2.0]),
        ("r = vec4(s[1].w[0], s[0].w[0]);", [1.0, 2.0, 1.0, 2.0]),
    ];
    let bodies = rows.map(|(r, want)| (format!("{B} {r}"), want));
    check(ES2, &bodies.each_ref().map(|(body, want)| (D, &**body, *want)));
}

/// `+=`: 1 + 4 and 2 + 2 stay RGBA8 bytes in the fragment shader.
#[test]
fn a_compound_assignment_to_an_array_member() {
    stored("vec2 w[2]", "w", 2, "+=", ("v.wy", &[4.0, 2.0]));
}

#[test]
fn a_compound_assignment_to_a_matrix_column() {
    stored("mat2 m", "m", 2, "+=", ("v.wy", &[4.0, 2.0]));
}

/// The control: a scalar element, which the joined condition's one lane has
/// always served.
#[test]
fn a_scalar_of_an_array_member() {
    stored("float a[2]", "a", 1, "=", ("v.w", &[4.0]));
}

/// Three indices that are not constant, `i` = 1, `j` = 0 and `k` = 1: the
/// condition is joined twice.
#[test]
fn a_vec2_through_three_indices() {
    const D: &str = "struct T { vec2 w[2]; }; struct S { T t[2]; };";
    const B: &str = "S s[2]; for (int a = 0; a < 2; a++) { for (int b = 0; b < 2; b++) { \
                     s[a].t[b].w[0] = v.xy; s[a].t[b].w[1] = v.xy; } } \
                     int i = int(v.y > v.x); int j = int(v.x > v.y); int k = i; s[i].t[j].w[k] = v.zw;";
    let rows = [
        ("r = vec4(s[1].t[0].w[1], s[1].t[0].w[0]);", [3.0, 4.0, 1.0, 2.0]),
        ("r = vec4(s[1].t[1].w[1], s[0].t[0].w[1]);", [1.0, 2.0, 1.0, 2.0]),
    ];
    let bodies = rows.map(|(r, want)| (format!("{B} {r}"), want));
    check(ES2, &bodies.each_ref().map(|(body, want)| (D, &**body, *want)));
}
