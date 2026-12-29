// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
//! The GLES3 conversions fragment cases that failed on the reTerminal read
//! each fragment `ldvary`'s C term from r5 and write RES = true on every
//! dEQP value row (item host-conv, plan #589). HOST-ONLY until a board run
//! confirms it.
//!
//! Board evidence: the reTerminal (CM4, V3D 4.2) at 84bc7a3e, slice
//! tools/cts/log/2026-12-12-reterminal-gles3-84bc7a3e-rows32-47/, failed
//! three cases with "Image comparison failed":
//!
//! - dEQP-GLES3.functional.shaders.conversions.matrix_to_matrix.mat2_to_mat4_fragment
//! - dEQP-GLES3.functional.shaders.conversions.vector_combine.bool_ivec2_to_ivec3_fragment
//! - dEQP-GLES3.functional.shaders.conversions.vector_combine.bool_ivec2_to_uvec3_fragment
//!
//! Cause: the same r5 clash as the GLES2 cases of the same names
//! (tests/es2_v3d_conv_cterm.rs). On V3D 4.2 an `ldvary` leaves the
//! varying's C term in r5 and a plain `ldunif` writes r5 too; the order made
//! before allocation (order.rs `reorder_before`) could put a uniform load
//! between an `ldvary` and the FADD that reads its C term, and alloc.rs gave
//! that load r5. 1f389f2a8 (2026-12-14, after 84bc7a3e) keeps a uniform load
//! out of r5 while an `ldvary`'s C term is unread. With alloc.rs's rule taken
//! out, the hazard scan below names an `ldvary` word in each of the three
//! programs and the value rows write RES = false; with it, both pass.
//!
//! The shaders below are the ones dEQP generates for those cases
//! (glsShaderLibraryCase.cpp `genVertexShader` / `specializeFragmentShader`
//! from data/gles3/shaders/conversions.test, VK-GL-CTS
//! 93bca01861b0e3ef3c387027a9791e6d065f900c, Copyright 2014 The Android Open
//! Source Project, Apache License 2.0), with dEQP's input and output values.
//! Each test here:
//!
//! - scans the compiled fragment code: from an `ldvary` until a word reads
//!   r5 (its C term), no word may carry a plain `ldunif` or another
//!   `ldvary`, the two signals that write r5;
//! - runs every value row on the QPU interpreter (`sim::run`) with dEQP's
//!   `ref_out0` and checks that the shader's `RES` is true (white).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_v3d_conv_cterm
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d"))]

use std::sync::Mutex;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::reflect::Reflection;
use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target, V3dProgram, VARYING_SLOT_VAR0};
use yakogl::shaderc::online::v3d::isa::{add_op_args, mul_op_args, num_src, Instr, Mux};
use yakogl::shaderc::online::v3d::listing::write_instr;
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
use yakogl::shaderc::online::{lower, sema};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

const TARGET: Target = Target { vpm_size: 65536 };

const MAT2_TO_MAT4_VS: &str = "#version 300 es\n\
precision highp float;\nprecision highp int;\n\n\
in highp vec4 dEQP_Position;\nin mat2 a_in0;\nout mat2 in0;\n\n\
void main()\n{\n    gl_Position = dEQP_Position;\n    in0 = a_in0;\n}\n";

const MAT2_TO_MAT4_FS: &str = "#version 300 es\nprecision mediump float;\nprecision mediump int;\n\n\
bool isOk (mat4 a, mat4 b, float eps) { vec4 diff = max(max(abs(a[0]-b[0]), abs(a[1]-b[1])), \
max(abs(a[2]-b[2]), abs(a[3]-b[3]))); return all(lessThanEqual(diff, vec4(eps))); }\n\
layout(location = 0) out mediump vec4 dEQP_FragColor;\n\
in mat2 in0;\nuniform mat4 ref_out0;\nmat4 out0;\n\n\n\
void main()\n{\n\t\n\tout0 = mat4(in0);\n\tbool RES = isOk(out0, ref_out0, 0.05);\n\
dEQP_FragColor = vec4(RES, RES, RES, 1.0);\n\n}\n";

/// The vertex shader dEQP pairs with both vector_combine cases (a bool and
/// an ivec2 input, fed as floats).
const BOOL_IVEC2_VS: &str = "#version 300 es\n\
precision highp float;\nprecision highp int;\n\n\
in highp vec4 dEQP_Position;\nin float a_in0;\nout float v_in0;\n\
in vec2 a_in1;\nout vec2 v_in1;\n\n\
void main()\n{\n    gl_Position = dEQP_Position;\n    v_in0 = a_in0;\n    v_in1 = a_in1;\n}\n";

const BOOL_IVEC2_TO_IVEC3_FS: &str = "#version 300 es\nprecision mediump float;\nprecision mediump int;\n\n\
bool isOk (ivec3 a, ivec3 b) { return (a == b); }\n\
layout(location = 0) out mediump vec4 dEQP_FragColor;\n\
in float v_in0;\nin vec2 v_in1;\nuniform ivec3 ref_out0;\nivec3 out0;\n\n\n\
void main()\n{\n\tbool in0 = bool(v_in0);\nivec2 in1 = ivec2(v_in1 * 1.0025);\n\n\
\tout0 = ivec3(in0, in1);\n\tbool RES = isOk(out0, ref_out0);\n\
dEQP_FragColor = vec4(RES, RES, RES, 1.0);\n\n}\n";

const BOOL_IVEC2_TO_UVEC3_FS: &str = "#version 300 es\nprecision mediump float;\nprecision mediump int;\n\n\
bool isOk (uvec3 a, uvec3 b) { return (a == b); }\n\
layout(location = 0) out mediump vec4 dEQP_FragColor;\n\
in float v_in0;\nin vec2 v_in1;\nuniform uvec3 ref_out0;\nuvec3 out0;\n\n\n\
void main()\n{\n\tbool in0 = bool(v_in0);\nivec2 in1 = ivec2(v_in1 * 1.0025);\n\n\
\tout0 = uvec3(in0, in1);\n\tbool RES = isOk(out0, ref_out0);\n\
dEQP_FragColor = vec4(RES, RES, RES, 1.0);\n\n}\n";

fn listing(p: &V3dProgram<'_>) -> Vec<String> {
    p.fs.code
        .instrs
        .iter()
        .map(|i| {
            let mut s = String::new();
            write_instr(&mut s, i).unwrap();
            s
        })
        .collect()
}

/// `f` on the compiled program of `vs` + `fs`, with the fragment stage's
/// reflection.
fn with_program<R>(vs: &str, fs: &str, f: impl FnOnce(&V3dProgram<'_>, &Reflection<'_>) -> R) -> R {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let vs = a.alloc_str(vs).expect("arena");
    let fs_ = a.alloc_str(fs).expect("arena");
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, vs).unwrap_or_else(|e| panic!("the VS lowers: {}", e.msg));
    let f_ =
        lower::compile_to_ir(&a, sema::Stage::Fragment, fs_).unwrap_or_else(|e| panic!("the FS lowers: {}", e.msg));
    let p = compile_program(&v.module, &f_.module, Prim::Triangles, TARGET, &a)
        .unwrap_or_else(|e| panic!("the program compiles: {e:?}"));
    f(&p, &f_.reflection)
}

/// The `ldvary` words (index into the fragment code) whose C term is not
/// read exactly once from r5. r5 is followed word by word: an `ldvary` in
/// word k puts its C term there for reads from word k + 2 on, a plain
/// `ldunif` in word j its value from word j + 1 on (sched.rs, the rules
/// from qpu_validate.c), and a word reading r5 reads what is there.
/// Each `ldvary`'s C term is read once (the FADD of a smooth varying, the
/// MOV of a flat one), so an `ldvary` whose C term is replaced unread, or
/// read twice (a uniform read that came too early), is listed.
fn c_term_misreads(p: &V3dProgram<'_>) -> Vec<usize> {
    let instrs = p.fs.code.instrs;
    /* (word the value is readable from, the ldvary's word or None) */
    let mut writes: Vec<(usize, Option<usize>)> = Vec::new();
    let mut reads = Vec::new();
    for (w, i) in instrs.iter().enumerate() {
        let Instr::Alu(alu) = i else { continue };
        let add = &alu.add;
        let mul = &alu.mul;
        let add_n = num_src(add_op_args(add.op));
        let mul_n = num_src(mul_op_args(mul.op));
        if [(add_n >= 1, add.a.mux), (add_n >= 2, add.b.mux), (mul_n >= 1, mul.a.mux), (mul_n >= 2, mul.b.mux)]
            .iter()
            .any(|&(used, m)| used && m == Mux::R5)
        {
            reads.push(w);
        }
        if alu.sig.ldvary {
            writes.push((w + 2, Some(w)));
        } else if alu.sig.ldunif {
            writes.push((w + 1, None));
        }
    }
    /* issue order within one landing word: the later signal wins */
    writes.sort_by_key(|&(at, _)| at);
    let mut bad = Vec::new();
    let mut reads_of = std::collections::BTreeMap::new();
    let mut held: Option<usize> = None;
    let mut next = 0;
    for w in 0..=instrs.len() {
        while next < writes.len() && writes[next].0 <= w {
            if let Some(k) = held {
                if !reads_of.contains_key(&k) {
                    bad.push(k);
                }
            }
            held = writes[next].1;
            next += 1;
        }
        if reads.contains(&w) {
            if let Some(k) = held {
                *reads_of.entry(k).or_insert(0) += 1;
            }
        }
    }
    if let Some(k) = held {
        if !reads_of.contains_key(&k) {
            bad.push(k);
        }
    }
    bad.extend(reads_of.iter().filter(|&(_, &n)| n != 1).map(|(&k, _)| k));
    bad.sort_unstable();
    bad.dedup();
    bad
}

/// One value row: the varyings by (name, location offset, component), and
/// `ref_out0`'s dwords.
struct Row {
    inputs: Vec<(&'static str, u8, u8, f32)>,
    ref_out0: Vec<u32>,
}

/// The first colour word dEQP's `dEQP_FragColor = vec4(RES, RES, RES, 1.0)`
/// writes per lane, as f16 pairs (r | g << 16), when `RES` is true.
const WHITE_RG: u32 = 0x3c00_3c00;

/// Each lane's first colour word, or why the interpreter stopped.
type Colours = Result<[Option<u32>; LANES], String>;

/// Runs `row` through the fragment program and returns each lane's first
/// colour word, or the interpreter's refusal.
fn run_row(p: &V3dProgram<'_>, refl: &Reflection<'_>, row: &Row) -> Colours {
    let ops = listing(p);
    let mut block = vec![0u32; usize::from(refl.uniform_dwords)];
    let r = refl.uniforms.iter().find(|r| r.name == "ref_out0").expect("ref_out0");
    assert_eq!(usize::from(r.dwords), row.ref_out0.len(), "ref_out0's dwords");
    block[usize::from(r.dword_off)..][..row.ref_out0.len()].copy_from_slice(&row.ref_out0);
    let stream: Vec<u32> =
        p.fs.code
            .uniforms
            .iter()
            .map(|u| match u.contents {
                0 => u.data,
                1 => block[u.data as usize],
                c => panic!("uniform contents {c} not modelled by this test\n{ops:#?}"),
            })
            .collect();
    let zero = [0u32; LANES];
    let one = [1.0f32.to_bits(); LANES];
    let varyings =
        p.fs.input_slots
            .iter()
            .map(|&(slot, comp)| {
                let loc = slot - VARYING_SLOT_VAR0;
                /* the varying whose locations start last at or before `loc` */
                let v = refl
                    .varyings
                    .iter()
                    .filter(|v| v.location <= loc)
                    .max_by_key(|v| v.location)
                    .unwrap_or_else(|| panic!("a varying at location {loc}: {:?}", refl.varyings));
                let x = row
                    .inputs
                    .iter()
                    .find(|&&(n, off, c, _)| n == v.name && v.location + off == loc && c == comp)
                    .unwrap_or_else(|| panic!("a value for {} location {loc} component {comp}", v.name))
                    .3;
                /* smooth: vary * W + C with W = 1 and C = 0 */
                Varying { vary: [x.to_bits(); LANES], c: zero }
            })
            .collect();
    let inputs = FsInputs { w: one, w_centroid: one, z: zero, x: zero, y: zero, back_facing: [false; LANES], varyings };
    let env = Env { threads: p.fs.threads, ..Env::default() };
    let o = sim::run(p.fs.code.words, &stream, &Inputs::Fragment(Box::new(inputs)), &env).map_err(|e| e.to_string())?;
    Ok(o.tlb.first().expect("a colour write").value)
}

fn check(vs: &str, fs: &str, rows: &[Row]) {
    with_program(vs, fs, |p, refl| {
        let ops = listing(p);
        let bad = c_term_misreads(p);
        assert!(bad.is_empty(), "ldvary words whose C term is not read once from r5: {bad:?}\n{ops:#?}");
        let failed: Vec<(usize, Colours)> = rows
            .iter()
            .enumerate()
            .map(|(k, row)| (k + 1, run_row(p, refl, row)))
            .filter(|(_, got)| !got.as_ref().is_ok_and(|w| w.iter().all(|&x| x == Some(WHITE_RG))))
            .collect();
        assert!(
            failed.is_empty(),
            "rows (number, lane colour words or the run's refusal) not writing RES = true: {failed:x?}\n{ops:#?}"
        );
    })
}

fn f(x: f32) -> u32 {
    x.to_bits()
}

#[test]
fn mat2_to_mat4_fragment_reads_each_c_term_and_passes_every_row() {
    /* conversions.test matrix_to_matrix.mat2_to_mat4: in0 column-major */
    let in0: [[f32; 4]; 6] = [
        [1.0, 0.0, 0.0, 1.0],
        [6.5, -0.75, 12.5, 9.975],
        [6.5, -0.75, 12.5, 9.975],
        [8.0, -24.0, 16.0, -16.0],
        [0.125, 0.03125, 0.0625, 0.015625],
        [-18.725, -0.0125, -0.5, 19.975],
    ];
    let rows: Vec<Row> = in0
        .iter()
        .map(|m| {
            let mut out = [0.0f32; 16];
            out[0] = m[0];
            out[1] = m[1];
            out[4] = m[2];
            out[5] = m[3];
            out[10] = 1.0;
            out[15] = 1.0;
            Row {
                inputs: vec![("in0", 0, 0, m[0]), ("in0", 0, 1, m[1]), ("in0", 1, 0, m[2]), ("in0", 1, 1, m[3])],
                ref_out0: out.iter().map(|&x| f(x)).collect(),
            }
        })
        .collect();
    check(MAT2_TO_MAT4_VS, MAT2_TO_MAT4_FS, &rows);
}

/// The value rows of a vector_combine case with inputs `bool in0` and
/// `ivec2 in1`: dEQP feeds a bool as 0.0 / 1.0 and an ivec2 as floats, and
/// `ref_out0` is (int(in0), in1) as dwords for ivec3 and uvec3 alike.
fn bool_ivec2_rows(in0: &[bool], in1: &[[i32; 2]]) -> Vec<Row> {
    in0.iter()
        .zip(in1.iter())
        .map(|(&b, v)| Row {
            inputs: vec![
                ("v_in0", 0, 0, if b { 1.0 } else { 0.0 }),
                ("v_in1", 0, 0, v[0] as f32),
                ("v_in1", 0, 1, v[1] as f32),
            ],
            ref_out0: vec![u32::from(b), v[0] as u32, v[1] as u32],
        })
        .collect()
}

#[test]
fn bool_ivec2_to_ivec3_fragment_reads_each_c_term_and_passes_every_row() {
    /* conversions.test (gles3) vector_combine.bool_ivec2_to_ivec3 */
    let rows = bool_ivec2_rows(&[true, true, false, false, true], &[[0, -2], [0, 0], [0, 0], [1, 1], [-32, 64]]);
    check(BOOL_IVEC2_VS, BOOL_IVEC2_TO_IVEC3_FS, &rows);
}

#[test]
fn bool_ivec2_to_uvec3_fragment_reads_each_c_term_and_passes_every_row() {
    /* conversions.test (gles3) vector_combine.bool_ivec2_to_uvec3 */
    let rows = bool_ivec2_rows(&[true, false, true, true, false], &[[0, 0], [0, 2], [1, 1], [0, 0], [32, 64]]);
    check(BOOL_IVEC2_VS, BOOL_IVEC2_TO_UVEC3_FS, &rows);
}
