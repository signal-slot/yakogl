// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The product's arch-7 compile ([`compile_pair`]) of the jm_ref scenes'
//! programs (tools/mali/panfrost/jm_ref/), held to what Mesa 26.2.1's
//! compiler says of the same programs on the G31: the push words, the
//! uniform block's rows and `ubo_count`, as read off the Renderer States
//! and uniform buffers of Mesa's frames. Those frames (`jm_ref/<scene>.mem`)
//! and the tests that hold the driver's to them (tools/mali/panfrost/tests/
//! jm_programs.rs, tests/gl_ref.rs) are not in this tree: they come with the
//! driver half. The sources of the programs are here.
//!
//! `cargo test -p yakogl-shaderc-mali --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --lib product_bifrost`

extern crate std;
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use super::super::fau::FauWord;
use super::product_bifrost::{compile_pair, AttributeBase, BiPush, BifrostProgram, VsVarying, VERT_ATTRIB_GENERIC0};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::mali_codegen::Sources;
use crate::shaderc::online::store;

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

fn jm_ref(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/panfrost/jm_ref").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The program without the pass counters of its loops, as Mesa has it
/// (loop_cap.rs): what is held to Mesa's bytes.
pub(super) fn compile(vs: &str, fs: &str) -> Result<BifrostProgram, String> {
    super::loop_cap::without(|| compile_product(vs, fs))
}

/// The program as the driver gets it.
fn compile_product(vs: &str, fs: &str) -> Result<BifrostProgram, String> {
    let _k = store::test_keep();
    let mut buf = vec![0u8; 64 << 20];
    let arena = Arena::new(&mut buf);
    compile_pair(Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, G31, &arena).map_err(|e| format!("{e:?}"))
}

/// A loop that no constant bounds ends after 4096 passes on arch 7 too
/// (loop_cap.rs, issue #35317): each program here gains the counter's words,
/// in the stage that holds the loop. One the program bounds by constants,
/// kept because it is too long to unroll or because it has another exit,
/// and one that is unrolled gain none.
#[test]
fn a_loop_without_a_count_gets_a_pass_counter() {
    const VS: &str = "attribute vec4 a_position; attribute vec4 a_v; varying highp vec4 v;\n\
                      void main() { gl_Position = a_position; v = a_v; }";
    let fs = |p: &str, body: &str| {
        std::format!(
            "precision {p} float; varying highp vec4 v; uniform {p} float u_n; uniform int u_i;\n\
             void main() {{ {p} float s = v.x; {body} gl_FragColor = vec4(s); }}"
        )
    };
    let vs_loop = "attribute vec4 a_position; attribute vec4 a_v; varying highp vec4 v; uniform int u_i;\n\
                   void main() { vec4 s = a_v; for (int i = 0; i < u_i; i++) s = s * a_position + a_v;\n\
                   gl_Position = a_position; v = s; }";
    let one = "precision mediump float; varying highp vec4 v; void main() { gl_FragColor = v; }";
    let sizes = |vs: &str, fs: &str| {
        let (p, q) = (compile_product(vs, fs).expect("compiles"), compile(vs, fs).expect("compiles"));
        [(p.vs.stage.code, q.vs.stage.code), (p.fs.stage.code, q.fs.stage.code)]
    };
    let capped = [
        ("highp", "for (int i = 0; i < u_i; i++) s = s * s + v.y;"),
        ("highp", "for (float f = 0.0; f < v.z; f += 1.0) s = s * s + v.y;"),
        ("mediump", "for (float f = 0.0; f < u_n; f += 1.0) s = s * s + u_n;"),
        ("highp", "while (true) { s = s * s + v.y; if (s > u_n) break; }"),
        ("highp", "do { s = s * s + v.y; } while (s < u_n);"),
        ("highp", "while (true) { s += v.y; if (s > u_n) discard; if (s < v.z) break; }"),
        ("highp", "for (int i = 0; i < u_i; i++) { for (int j = 0; j < i; j++) s = s * s + v.y; s += 1.0; }"),
        ("highp", "for (int i = 0; i < 300; i++) { s = s * s + v.y; for (int j = 0; j < u_i; j++) s += v.z; }"),
        /* no plain `if (c) break;` at the body's level: an exit of the
         * counter's own */
        ("highp", "while (true) { s += v.x; if (s > v.y) { s = s * v.w + v.z; break; } }"),
        ("highp", "while (true) { if (s > v.y) { s += v.w; if (s > v.z) break; s *= v.x; } s += 1.0; }"),
        ("mediump", "while (true) { if (s > u_n) { s += 0.5; if (s > v.z) break; } else { s *= v.x; if (s < v.w) break; } }"),
        ("highp", "while (true) { if (s > v.y) { for (int j = 0; j < u_i; j++) { s += v.w; if (s > v.z) break; } if (s > v.x) break; } s += 1.0; }"),
    ];
    for (p, body) in capped {
        let [vs, fs] = sizes(VS, &fs(p, body));
        assert_eq!(vs.0, vs.1, "{p} {body}: the vertex shader");
        assert!(fs.0.len() >= fs.1.len() && fs.0 != fs.1, "{p} {body}: no counter");
    }
    let [vs, f] = sizes(vs_loop, one);
    assert!(vs.0.len() >= vs.1.len() && vs.0 != vs.1, "a vertex shader's loop: no counter");
    assert_eq!(f.0, f.1, "its fragment shader");
    for body in [
        "for (int i = 0; i < 300; i++) s = s * s + v.y;",
        "for (float f = 0.0; f < 500.0; f += 1.0) s = s * s + v.y;",
        "for (int i = 0; i < 300; i++) for (int j = 0; j < 200; j++) s = s * s + v.y;",
        "for (int i = 0; i < 4; i++) s = s * s + v.y;",
        /* the constant bounds it whatever its other exit does */
        "for (int i = 0; i < 48; i++) { s = s * s + v.y; if (s > u_n) break; }",
        "for (int i = 0; i < 300; i++) { if (s > u_n) break; s = s * s + v.y; }",
        "for (int i = 0; i < 300; i++) { s = s * s + v.y; if (s > u_n) { s = v.z; break; } s += v.w; }",
    ] {
        let [vs, fs] = sizes(VS, &fs("highp", body));
        assert_eq!((vs.0, fs.0), (vs.1, fs.1), "{body}: a counter where the program has its own");
    }
}

/// The sysval words, component by component, slot after slot within a
/// component: the viewport's (scale and offset, x y z: Mesa's VS_PUSH of
/// the driver half's jm_programs.rs, scale x, offset x, scale y, ...) and the blend
/// constants' (a fragment shader's first slot, r g b a).
fn sysval_words(slots: u16, words: u16) -> Vec<BiPush> {
    (0..words).flat_map(|c| (0..slots).map(move |s| BiPush::Sysval { offset: 16 * s + 4 * c })).collect()
}

/// jm_ref/gl/uniform_array.{vert,frag}, whose frame the driver half's
/// tests/gl_ref.rs holds to Mesa's (jm_ref/gl/uniform_array.mem, which comes
/// with it): the vertex shader pushes the
/// viewport's words, mvp's 16 dwords and offs[0], idx and scale (front-end
/// dwords 16, 20, 22-23; Mesa pushes the run-time-indexed array's first
/// word and repeats the push of the variant's second run) and reads offs at
/// idx from its block in memory; the fragment shader pushes the blend
/// constants, tint as two fp16 words and k as one with no high half
/// (mediump); both name two uniform buffers.
#[test]
fn uniform_array_pushes_and_loads_the_block() {
    let p = compile(&jm_ref("gl/uniform_array.vert"), &jm_ref("gl/uniform_array.frag")).expect("compiles");
    let mut want = sysval_words(2, 3);
    let u = |d: u16| BiPush::Uniform(FauWord::Uniform { dword: d });
    want.extend((0..16).map(u));
    want.extend([20, 22, 23, 20, 22, 23].map(u));
    assert_eq!(p.vs.stage.push, want, "vertex push words");
    let rows: Vec<_> = p.vs.stage.ubo.iter().map(|r| (r.dword, r.word, r.comps, r.halves)).collect();
    assert_eq!(rows, [(0, 0, 16, false), (16, 16, 4, false), (20, 20, 1, false), (22, 21, 2, false)], "vertex block");
    let mut want = sysval_words(1, 4);
    want.extend(
        [
            FauWord::UniformHalves { lo: 0, hi: Some(1) },
            FauWord::UniformHalves { lo: 2, hi: Some(3) },
            FauWord::UniformHalves { lo: 4, hi: None },
        ]
        .map(BiPush::Uniform),
    );
    assert_eq!(p.fs.stage.push, want, "fragment push words");
    assert!(p.fs.stage.ubo.is_empty(), "the fragment block is pushed whole");
    assert_eq!((p.vs.stage.ubo_count, p.fs.stage.ubo_count), (2, 2));
}

/// A program without user uniforms keeps pf_tri's record: the sysvals
/// alone, two uniform buffers (the block's slot unused), no block.
#[test]
fn pf_tri_has_no_uniform_block() {
    let p = compile(&jm_ref("../tri/pf_tri.vert"), &jm_ref("../tri/pf_tri.frag")).expect("pf_tri compiles");
    assert_eq!(p.vs.stage.push, sysval_words(2, 3));
    assert_eq!(p.fs.stage.push, sysval_words(1, 4));
    assert!(p.vs.stage.ubo.is_empty() && p.fs.stage.ubo.is_empty());
    assert_eq!((p.vs.stage.ubo_count, p.fs.stage.ubo_count), (2, 2));
}

/// jm_ref's sampling programs (the driver half's jm_programs.rs `sampling_fs`, the
/// tex2d_vs record): one texture at descriptor index 0 in the stage that
/// samples, none in the other; an implicit-LOD fragment look-up needs the
/// quads' helper invocations, the vertex shader's level-0 one none.
#[test]
fn sampling_programs_read_index_0() {
    for (v, f, vs_tex, fs_tex, helper) in [
        ("../tri/pf_tri.vert", "tex2d.frag", 0, 1, true),
        ("../tri/pf_tri.vert", "texcube.frag", 0, 1, true),
        ("tex2d_vs.vert", "../tri/pf_tri.frag", 1, 0, false),
    ] {
        let p = compile(&jm_ref(v), &jm_ref(f)).unwrap_or_else(|e| panic!("{v} {f}: {e}"));
        assert_eq!(
            (p.vs.stage.textures, p.fs.stage.textures, p.fs.helper_threads),
            (vs_tex, fs_tex, helper),
            "{v} {f}"
        );
    }
}

/// Mesa 26.2.1's programs of jm_ref/gl's point scenes on the G31, as
/// tools/mali/gl_ref.py draws them with --prim points on the drm-shim
/// (BIFROST_MESA_DEBUG=shaders): each program's bytes, its clauses as
/// pandecode's trace of the draw holds them (tools/mali/bir_refs.py
/// `program_bytes`), in hex: psiz.vert (a size from an attribute),
/// pointsize16.vert (a constant size) and pointcoord.frag (gl_PointCoord).
const MESA_PSIZ_VS: [&str; 6] = [
    "4a000020021ccb8023e000c0080880102b0000304018cb80038001c088088030204000005c18cb80bf0000180611d458",
    "44000000000000700c0030e0080800c0284000304018cb80a30004c0180080112100c32028c007209065071084300432",
    "01004100864006209065070864d901246182002008000b0090650f1484400058c980410008000b009065070064d90100",
    "5e0080418a19cb80237a0200000000474a000020021ccb8023e100c0080080104e000020021ccb80232100c0a8088030",
    "2940003040400900906507c098008011204000005c18cb809b0000208e62d858440000f803000010040030e0889800c0",
    "4e000020021ccb80232200c0880880304e0086410a1ecb80237a020000008001",
];
const MESA_PSIZ16_VS: [&str; 6] = [
    "4a000020021ccb8023e000c0080880102b0000304018cb80038001c088088030204000005c18cb80bf0000180611d458",
    "44000000000000700c0030e0080800c0284000304018cb80a30004c0180080112100c30028c007209065070080300432",
    "01004120864006209065070864d901246180820008000b0090650f0480400058c982412008000b009065070064d90100",
    "5e0082418a19cb80237a0200000000474e000020021ccb80232100c008088030294000004418cb80b76507c068008011",
    "03008300021bcb8023620200000000c0710000000000001804000000000000404e000020021ccb80232200c018008010",
    "4a000020021ccb8023e100c0680880304e008200021ecb80237a020060008001",
];
const MESA_POINTCOORD_FS: [&str; 3] = [
    "4a0000004418cb8097a204c04c00426829403c1f6828a6a0926507c08c0f464b030541c00b18cb80c33f0200000000c0",
    "71000000000000c003000000000000302b00302c861ecb802380050004004002210000005838a6a092654700005ec058",
    "4400000000000000000030e060a900c0",
];

fn unhex(parts: &[&str]) -> Vec<u8> {
    let s: String = parts.concat();
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

/// `code` is Mesa's clauses `want`, then the zero bytes of the
/// instruction prefetch's padding (`bi_pack`'s tail) and nothing else.
fn is_mesa_s(code: &[u8], want: &[&str]) -> bool {
    let want = unhex(want);
    code.len() >= want.len() && code[..want.len()] == want[..] && code[want.len()..].iter().all(|&b| b == 0)
}

/// gl_PointSize below arch 9: a vertex shader writing it has no IDVS pair
/// (`bi_should_idvs`, bifrost_nir.c:1181-1184), so the link compiles the
/// one program (Variant::None), with gl_PointSize its point size record;
/// gl_PointCoord is a special varying load (LD_VAR_SPECIAL, no record).
/// The bytes are Mesa's.
#[test]
fn point_programs_are_mesa_s() {
    for (v, want_vs) in [("psiz.vert", &MESA_PSIZ_VS[..]), ("gl/pointsize16.vert", &MESA_PSIZ16_VS[..])] {
        let p = compile(&jm_ref(v), &jm_ref("gl/pointcoord.frag")).unwrap_or_else(|e| panic!("{v}: {e}"));
        assert!(!p.vs.idvs && p.vs.secondary.is_none(), "{v}: one program");
        assert!(is_mesa_s(&p.vs.stage.code, want_vs), "{v}: vertex bytes");
        assert!(p.vs.varyings.iter().any(|x| matches!(x, VsVarying::PointSize)), "{v}: the point size record");
        assert!(is_mesa_s(&p.fs.stage.code, &MESA_POINTCOORD_FS), "{v}: fragment bytes");
    }
}

/// tools/mali/testdata/v7/varying_order: fragment shaders that read their
/// varyings, arrays and a matrix, in another order than they declare them,
/// and a vertex shader that writes them so. The packed inputs are loaded in
/// the order of the declarations (from_ir/inputs.rs).
#[test]
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00
fn varyings_read_in_another_order_are_mesa_s() {
    programs_are_mesa_s("varying_order");
}

/// tools/mali/testdata/v7/ctor_varying: `vec4(k, v)` with a whole mediump varying after a highp value, in the
/// last lanes and in the middle, written there, in a local, a built-in's
/// argument and a condition: the varying is a bare dereference, as in
/// `vec4(v, k)`, and is converted once (nir/from_ir/precision.rs
/// `swizzled_rhs_read`; refused without that). `local_h` and `local_m` read
/// a highp varying that the linker puts into the mediump one's slot: Mesa
/// 26.2.1 loads it at 16 bits and we at 32 (nir/io_link.rs
/// `unlower_io_to_vars`), so their fragment programs are ours
/// (`<name>.fs.ours`).
#[test]
fn a_varying_in_the_later_lanes_of_a_constructor_is_mesa_s() {
    programs_are_mesa_s("ctor_varying");
}

/// tools/mali/testdata/v7/output_order: fragment shaders that write their
/// mediump outputs in another order than they declare them. The outputs are
/// converted in the order of the declarations (from_ir/inputs.rs).
#[test]
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00
fn outputs_written_in_another_order_are_mesa_s() {
    programs_are_mesa_s("output_order");
}

/// tools/mali/testdata/v7/highp_slot: a highp varying in one slot with a
/// mediump one, in programs Mesa loads it at 32 bits in: `highp_first` reads
/// it first, `matrix` has it as the index of a matrix product.
#[test]
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00
fn a_highp_varying_beside_a_mediump_one_is_mesa_s() {
    programs_are_mesa_s("highp_slot");
}

/// tools/mali/testdata/v7/highp_slot_ours: the programs of such a slot that
/// Mesa 26.2.1 loads at 16 bits, the highp varying with the mediump one it
/// reads first (nir/io_link.rs `unlower_io_to_vars`). `<name>.fs.code` is
/// Mesa's fragment program, `<name>.fs.ours` ours, which loads the slot at
/// 32 bits. The vertex programs are Mesa's.
#[test]
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00
fn a_highp_varying_beside_a_mediump_one_is_loaded_at_32_bits() {
    programs_are_mesa_s("highp_slot_ours");
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7/highp_slot_ours");
    for n in ["half", "index", "store", "whole"] {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{n}.{ext}"))).unwrap();
        let m = compile(&read("vert"), &read("frag")).unwrap_or_else(|e| panic!("{n}: {e}")).fs.messages;
        assert!(m.iter().any(|m| m.enabled) && m.iter().all(|m| !(m.enabled && m.fp16)), "{n}: {m:?}");
    }
}

/// tools/mali/testdata/v7/returns: a `return` before the end of `main` or of
/// the shader's own function: in a loop, in a loop of a loop, in a branch
/// that returns on some paths only or on all, beside calls and other
/// returns, in either stage, and of a function whose value the caller drops
/// (from_ir/cf.rs `lower_returns`).
#[test]
fn returns_before_the_end_are_mesa_s() {
    programs_are_mesa_s("returns");
}

/// tools/mali/testdata/v7/structure_copy: a structure made from constants
/// and copied whole: to a declaration, an assignment, a parameter, a member
/// or a function's result, in a branch, in a loop, and with a member
/// written before or after; beside structures some or all of whose members
/// are computed.
///
/// Revert check: without `constant_ctor` in `whole_store` (nir/from_ir/
/// aggregates.rs) the copy reads a `record_ctor` nothing has written.
#[test]
fn copies_of_a_constant_structure_are_mesa_s() {
    programs_are_mesa_s("structure_copy");
}

/// tools/mali/testdata/v7/matrix_member: a matrix that is a member of a
/// structure, written whole, by column, by element and at a run-time index,
/// and read each way: in a product, in a copy of the member or of the
/// structure, through a parameter or a function's result, in a structure of
/// a structure.
///
/// Revert check: with a variable of its own for the member written whole
/// (`matrix_place` in nir/from_ir/locals.rs) a column written beside it is
/// stored where nothing reads it (issue #37628).
#[test]
fn a_matrix_member_is_one_memory() {
    programs_are_mesa_s("matrix_member");
}

/// The same of an array of structures, an array of matrices and a matrix
/// that is not square (tools/mali/testdata/v7/matrix_member_es3).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_matrix_element_is_one_memory() {
    programs_are_mesa_s("matrix_member_es3");
}

/// tools/mali/testdata/v7/global_statement: a global matrix declared with
/// no initializer and set from constants by a statement, in a function (of
/// a function, called twice, in a branch, in a loop) or in `main`, with
/// other literals before or after it, in either stage; beside one declared
/// with an initializer, and in a shader one of whose functions has a
/// parameter or a result.
///
/// Revert check: without `local_init_of` in `global_constant` and
/// `local_constant` (nir/from_ir/mat_ctor.rs, locals.rs) a literal read
/// before the store in its function has no value (issue #37953); without
/// `local_init` in the module user_calls.rs makes, the same where a
/// function has a parameter or a result (issue #37974).
#[test]
fn a_global_matrix_set_by_a_statement_is_mesa_s() {
    programs_are_mesa_s("global_statement");
}

/// tools/mali/testdata/v7/global_again: a global matrix declared with
/// constants and set again, whole (from constants, a uniform, another
/// global), by a column, by an element or by a product, in `main` or in a
/// function, in a branch or a loop, read before it or not.
///
/// Revert check: with every whole store of constants to such a global taken
/// as its initializer (`initializes_global` in nir/from_ir/mat_ctor.rs) the
/// constants of a function's store have no value.
#[test]
fn a_global_matrix_declared_with_constants_and_set_again_is_mesa_s() {
    programs_are_mesa_s("global_again");
}

/// tools/mali/testdata/v7/lane_value: an assignment to some lanes of a
/// vector that is a structure's member, an array's element or both, its
/// value read: in a declaration, an argument, a condition, a chain of
/// assignments, and with `+=` and a swizzle. The lanes are written to the
/// member's own place.
///
/// Revert check: with the variable's place in `assign_tmp_lanes`
/// (nir/from_ir/statements.rs) the compiler panics on the first of them, as
/// a member has no variable of its own (issue #38021).
#[test]
fn a_lane_s_assignment_as_a_value_is_mesa_s() {
    programs_are_mesa_s("lane_value");
}

/// The same in GLSL ES 3.00 (tools/mali/testdata/v7/lane_value_es3), with
/// vectors of integers.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_lane_s_assignment_as_a_value_is_mesa_s() {
    programs_are_mesa_s("lane_value_es3");
}

/// A callee's `return` is its call's wherever it stands: under a constant
/// condition, first or last in the body with no value beside it, all that is
/// left of the body, or in a callee of a callee; and a caller's `return`
/// after a call is the caller's. Each program is the one of the shader
/// written without the function, so what follows the call is still there.
#[test]
fn a_callee_s_return_ends_the_callee_only() {
    let head = "precision highp float; uniform mediump vec4 u; varying mediump vec4 v; const bool OFF = true; const int Q = 0; ";
    let vs = "attribute vec4 a; varying vec4 v; void main() { v = a; gl_Position = a; }";
    let fs = |decls: &str, body: &str| std::format!("{head}{decls} void main() {{ {body} }}");
    /* (the functions, what main does, the same without them) */
    let call = "gl_FragColor = u; f(); gl_FragColor.x = 0.25;";
    let nothing = "gl_FragColor = u; gl_FragColor.x = 0.25;";
    let write = "gl_FragColor = u; gl_FragColor = v; gl_FragColor.x = 0.25;";
    let value = "gl_FragColor = u; float a = f(v.y); gl_FragColor.x = a;";
    let lane = "gl_FragColor = u; float a = v.y; gl_FragColor.x = a;";
    let cases: &[(&str, &str, &str)] = &[
        /* first */
        ("void f() { if (true) return; gl_FragColor = v; }", call, nothing),
        ("void f() { if (OFF) return; gl_FragColor = v; }", call, nothing),
        ("void f() { if (Q == 0) return; gl_FragColor = v; }", call, nothing),
        /* last */
        ("void f() { gl_FragColor = v; if (true) return; }", call, write),
        ("void f() { gl_FragColor = v; for (;;) { return; } }", call, write),
        ("void f() { gl_FragColor = v; if (u.x > 0.5) return; }", call, write),
        ("void f() { gl_FragColor = v; if (u.x > 0.5) { if (u.y > 0.5) return; } }", call, write),
        /* all of the body */
        ("void f() { if (true) return; }", call, nothing),
        ("void f() { return; gl_FragColor = v; }", call, nothing),
        ("void f() { { return; } gl_FragColor = v; }", call, nothing),
        ("void f() { for (;;) { return; } }", call, nothing),
        ("void f() { if (u.x > 0.5) return; }", call, nothing),
        ("void f() { if (true) return; }", "gl_FragColor = u; f(); f(); gl_FragColor.x = 0.25;", nothing),
        ("void f() { if (true) return; }", "gl_FragColor = u; if (u.x > 0.5) f(); gl_FragColor.x = 0.25;", nothing),
        (
            "void f() { if (true) return; }",
            "gl_FragColor = u; for (int i = 0; i < 3; i++) f(); gl_FragColor.x = 0.25;",
            nothing,
        ),
        /* a callee of a callee: the return ends the inner one */
        ("void g() { if (true) return; } void f() { g(); gl_FragColor = v; }", call, write),
        ("void g() { if (true) return; } void f() { gl_FragColor = v; g(); }", call, write),
        ("void g() { if (true) return; } void f() { g(); }", call, nothing),
        ("void g() { for (;;) { return; } } void f() { g(); g(); gl_FragColor = v; }", call, write),
        ("void g() { if (true) return; } void f() { if (u.x > 0.5) g(); gl_FragColor = v; }", call, write),
        /* a callee that is only its return at the end of a body which drops
         * a return of its own, main's or a callee's */
        ("void f() { return; gl_FragColor = u; }", "gl_FragColor = u; f();", "gl_FragColor = u;"),
        (
            "void f() { return; gl_FragColor = u; }",
            "gl_FragColor = u; if (u.x > 0.5) { f(); return; }",
            "gl_FragColor = u;",
        ),
        (
            "void f() { return; gl_FragColor = u; } void g() { if (u.y > 0.5) return; gl_FragColor = v; f(); }",
            "gl_FragColor = u; g(); gl_FragColor.x = 0.25;",
            "gl_FragColor = u; if (u.y <= 0.5) { gl_FragColor = v; } gl_FragColor.x = 0.25;",
        ),
        /* the condition's instructions ahead of an `if` that holds the
         * return alone, last in the body */
        ("void f() { float t = u.z; if (u.y <= 0.75) { return; } }", call, nothing),
        (
            "void f() { float t = u.z; if (u.y <= 0.75) { return; } } void g() { f(); gl_FragColor = v; }",
            "gl_FragColor = u; g(); gl_FragColor.x = 0.25;",
            write,
        ),
        (
            "void f() { float t = u.z; if (u.y <= 0.75) { return; } } void g() { gl_FragColor = v; f(); }",
            "gl_FragColor = u; g(); gl_FragColor.x = 0.25;",
            write,
        ),
        (
            "void f() { float t = u.z; if (u.y <= 0.75) { return; } } void g() { f(); }",
            "gl_FragColor = u; g(); gl_FragColor.x = 0.25;",
            nothing,
        ),
        /* bodies of one extent: the caller's is all of the callee's */
        ("void f() { gl_FragColor = v; } void g() { f(); }", "gl_FragColor = u; g(); gl_FragColor.x = 0.25;", write),
        /* a function with a value */
        ("float f(float x) { if (true) { return x; } else { return 0.0; } }", value, lane),
        ("float f(float x) { if (OFF) return x; return 0.0; }", value, lane),
        ("float f(float x) { for (;;) { return x; } }", value, lane),
        ("float g(float x) { if (true) return x; return 0.0; } float f(float x) { return g(x); }", value, lane),
    ];
    let mut bad = Vec::new();
    for &(decls, body, same) in cases {
        let (got, want) = (compile(vs, &fs(decls, body)), compile(vs, &fs("", same)));
        match (got, want) {
            (Ok(g), Ok(w)) if g.fs.stage.code == w.fs.stage.code => {}
            (Ok(_), Ok(_)) => bad.push(std::format!("{decls} | {body}: not the program of `{same}`")),
            (g, w) => bad.push(std::format!("{decls} | {body}: {:?} {:?}", g.err(), w.err())),
        }
    }
    /* the other way about: the caller's return right after a call is not
     * the callee's */
    let ends = "gl_FragColor = u; if (u.x > 0.5) { f(); return; } gl_FragColor.x = 0.25;";
    let ended = "gl_FragColor = u; if (u.x > 0.5) { gl_FragColor = v; return; } gl_FragColor.x = 0.25;";
    let callers = [
        (fs("void f() { gl_FragColor = v; }", ends), fs("", ended)),
        (
            fs(
                "void g() { gl_FragColor = v; } void f() { if (u.x > 0.5) { g(); return; } gl_FragColor.y = 0.5; }",
                call,
            ),
            fs("void f() { if (u.x > 0.5) { gl_FragColor = v; return; } gl_FragColor.y = 0.5; }", call),
        ),
    ];
    for (with, without) in &callers {
        match (compile(vs, with), compile(vs, without)) {
            (Ok(g), Ok(w)) if g.fs.stage.code == w.fs.stage.code => {}
            (g, w) => bad.push(std::format!("{with}: not the program of {without}: {:?} {:?}", g.err(), w.err())),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// tools/mali/testdata/v7/es3tex: the look-ups of GLSL ES 3.00 (2D array,
/// 3D, integer and shadow samplers; the offset, gradient, projective and
/// `texelFetch` forms; `textureSize`) in both stages, of highp samplers and
/// of lower words (from_ir/tex.rs; drawn by tools/mali/texc_refs.py --dir
/// es3tex).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_look_ups_are_mesa_s() {
    programs_are_mesa_s("es3tex");
}

/// tools/mali/testdata/v7/texc: dEQP-GLES2 pairs whose look-ups
/// `bi_lower_tex` makes a TEXC with staging words (an explicit LOD in a
/// vertex shader, 2D, projective and cube; a bias), which the product's
/// scan of the look-ups refused while it read the descriptor from the
/// staging vector (the last source) instead of source 2. Each compiles,
/// its programs are Mesa's bytes and each stage's texture count is Mesa's
/// (tools/mali/texc_refs.py, which drew them on the G31 drm-shim).
#[test]
fn texc_look_ups_are_mesa_s() {
    programs_are_mesa_s("texc");
}

/// tools/mali/testdata/v7/graftplace:
/// a local read once, in a statement with an assignment to the variable its
/// value is made of (`n + (h = w)`), with one to another block, or with none;
/// and one read in a `?:`'s condition, in its operand or beside it
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn a_local_is_grafted_unless_its_statement_assigns_what_it_reads() {
    programs_are_mesa_s("graftplace");
}

/// tools/mali/testdata/v7/argcall:
/// a built-in's call or a look-up inside an argument that a built-in's body
/// reads twice (`length(max(d, 0.0))`, a rounded rectangle's distance): made
/// once, ahead of the statement
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn a_call_in_an_argument_read_twice_is_made_once() {
    programs_are_mesa_s("argcall");
}

/// tools/mali/testdata/v7/varying_arrays: varyings that are arrays of one
/// element, a scalar's, a vector's and a matrix's, and arrays of matrices:
/// each is one variable of the link, packed as an array.
#[test]
#[cfg(not(feature = "report-es2"))] // some are GLSL ES 3.00
fn varying_arrays_of_one_element_and_of_matrices_are_mesa_s() {
    programs_are_mesa_s("varying_arrays");
}

/// tools/mali/testdata/v7/body_start: a function whose first statement
/// holds a built-in with an `if`: the constants the body reads are stored
/// where the body starts, ahead of what that statement made before the `if`
///.
#[test]
fn a_body_that_starts_with_an_if_keeps_its_constants() {
    programs_are_mesa_s("body_start");
}

/// tools/mali/testdata/v7/argint:
/// an integer or bool constant several operations of a look-up's or a
/// built-in's argument read: `float(k - 4)` in an unrolled loop, `on == true`
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn integer_constants_in_an_argument_are_mesa_s() {
    programs_are_mesa_s("argint");
}

/// tools/mali/testdata/v7/boolargument:
/// a bool vector that `not`, `equal`, `notEqual`, `any(not(..))` or
/// `all(not(..))` reads in mediump code (issue #36092): made from a float
/// whose value is known (`stored`, `branch`), from `step`, a comparison, a
/// bool uniform or a `?:`, from a uniform float (`cast`), or a comparison
/// itself (`notless`)
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn a_bool_argument_of_mediump_code_is_not_converted() {
    programs_are_mesa_s("boolargument");
}

/// tools/mali/testdata/v7/mixbool:
/// GLSL ES 3.00's `mix(x, y, b)` of a bool or a bool vector, a select and
/// not an interpolation: `b` a comparison, a uniform, a constant, a local or
/// `not(..)` of a cast, `x` and `y` products, calls and constants, and one
/// `mix` inside another; `splat` and `splatarg`, a constant of equal lanes as
/// `b` or as `x` and `y`; `constant`, where all three are constants, is
/// evaluated by the front half (nir/glsl_const.rs)
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn mix_of_a_bool_is_a_select() {
    programs_are_mesa_s("mixbool");
}

/// tools/mali/testdata/v7/unwritten:
/// locals declared and never written nor read, or named after `return;`
/// only: a vector, an array and a matrix beside an initialized scalar, and
/// one in the vertex shader. The shape is FemtoVG's texture copy, whose
/// `result` only the code after its `return;` names (all 36 of FemtoVG's
/// programs link in tests/mali_arch7_link.rs).
#[test]
fn a_local_nothing_writes_is_no_unread_local() {
    programs_are_mesa_s("unwritten");
}

/// tools/mali/testdata/v7/matvec:
/// the vector of a matrix product: a swizzled variable, a constant, a
/// variable of the other precision, another product
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn vectors_of_matrix_products_are_mesa_s() {
    programs_are_mesa_s("matvec");
}

/// tools/mali/testdata/v7/branchmat:
/// A matrix product in a branch of `?:`, or right of `&&` and `||`, is
/// made in that branch alone (`arm*`): grafted, read again after, in a
/// local, in a function's body, argument or `out` parameter, of a uniform
/// array's element, in nested branches, a loop and built-ins.
/// `armelement`, `armcolumn`: an element or a matrix's column at a run-
/// time index there. `if*`: a product in an `if`'s condition, or in a
/// bool local read by one, is assigned right before the `if`, after the
/// condition's built-ins and look-ups. `armlocal_m` reads a highp varying
/// in a mediump one's slot and has our own fragment program
/// (`armlocal_m.fs.ours`, nir/io_link.rs `unlower_io_to_vars`).
/// The words of arch 10 are in tests/mali_snir/plain_programs.rs.
#[test]
fn a_matrix_product_in_a_branch_stays_in_it() {
    programs_are_mesa_s("branchmat");
}

/// tools/mali/testdata/v7/branchtex:
/// A look-up in a branch of `?:`, or right of `&&` and `||`, is made in that
/// branch alone: every look-up of GLSL ES 1.00, with a varying, an
/// expression, a local or another look-up as its coordinate, in both
/// branches, in nested ones, in a loop, swizzled, multiplied and as a
/// built-in's or a function's argument. And a look-up whose coordinate is a
/// local assigned in another block (an `if`'s, a loop's, a `?:`'s).
/// `equal*`: constant arguments whose lanes are all equal. `and*`, `or*`
/// without a look-up: the left side of `>` is read after the call or the
/// built-in of the right side. `mat*`: a matrix product beside the look-up
/// in the branch, as its coordinate, in the other branch or in the condition
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn a_look_up_in_a_branch_stays_in_it() {
    programs_are_mesa_s("branchtex");
}

/// tools/mali/testdata/v7/branchtex30:
/// The look-ups of GLSL ES 3.00 in a branch of `?:`: `texture` of each
/// sampler type, with a bias, `textureLod`, `textureGrad`, `textureOffset`,
/// `texelFetch`, `textureProj` and `textureSize`.
/// `equal*`: constant arguments whose lanes are all equal; `mix*`: a
/// `mix(x, y, b)` with a `b` of equal lanes, around the look-up or in its
/// coordinate.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_look_up_of_es_3_00_in_a_branch_stays_in_it() {
    programs_are_mesa_s("branchtex30");
}

/// tools/mali/testdata/v7/matrix_types:
/// The six non-square matrix types of GLSL ES 3.00 as uniforms, array
/// elements (`arri`), structure members (`st`), attributes and varyings
/// (`io`), constants and locals: their products with a vector from both
/// sides and with each other, operations by column, constructors, and
/// columns and elements at constant and run-time indices.
/// The words of arch 10 are in tests/mali_snir/plain_programs.rs.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn every_non_square_matrix_type_is_mesa_s() {
    programs_are_mesa_s("matrix_types");
}

/// tools/mali/testdata/v7/matrix_function:
/// `transpose` (`tr*`), `outerProduct` (`outer`, `op*`), `determinant`
/// (`det*`) and `inverse` (`inv*`) of GLSL ES 3.00. The second part of a
/// name is the argument (a uniform, a local, a member, an array's element,
/// a sum, a constructor, a constant, another call), the third the use: a
/// product from either side, a column, an element, a sum, an assignment
/// again, in an `if` or a loop. `tr_uni_if_mat2x3_fm` reads a highp varying
/// in a mediump one's slot and has our own fragment program (`.fs.ours`,
/// nir/io_link.rs `unlower_io_to_vars`).
/// The words of arch 10 are in tests/mali_snir/plain_programs.rs.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn transpose_outer_product_determinant_and_inverse_are_mesa_s() {
    programs_are_mesa_s("matrix_function");
}

/// tools/mali/testdata/v7/matlane:
/// a matrix constructor of swizzled, negated and constant arguments
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn swizzles_and_constants_in_a_matrix_constructor_are_mesa_s() {
    programs_are_mesa_s("matlane");
}

/// tools/mali/testdata/v7/es3_matrix_param:
/// An `in` matrix parameter of a GLSL ES 3.00 function: a uniform of each
/// matrix type passed in, one that is `const`, one the body writes
/// (`wrmat`), and a local passed in (`locmat`).
/// The words of arch 10 are in tests/mali_snir/plain_programs.rs.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_matrix_parameter_is_mesa_s() {
    programs_are_mesa_s("es3_matrix_param");
}

/// tools/mali/testdata/v7/es3_run_param:
/// Structure and array parameters of a GLSL ES 3.00 function: a light or a
/// material passed in, an element of a uniform array of lights in a loop,
/// at a constant or a run-time index (`loop`, `loopn`, `ustructdy`), an
/// `inout` accumulator (`acc*`, `hist`), `out` ones, and local arrays read
/// at a constant or a run-time index.
/// The words of arch 10 are in tests/mali_snir/plain_programs.rs.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_structure_and_array_parameters_are_mesa_s() {
    programs_are_mesa_s("es3_run_param");
}

/// tools/mali/testdata/v7/argtemp:
/// An `in` argument of several slots whose value GLSL holds in a temporary
/// (a function's result, `a = b`, a constructor) while a later argument
/// writes the variable it was made from: an array (`arr`, `two`, `nest`,
/// `loop`), a structure (`str`, `asg`, `ctor`, `ctorret`) and a matrix
/// (`mat`), in ES 3.00 and ES 1.00 (`es1_*`). `late_*` pass the variable
/// itself, read before the later argument too: their words are Mesa's for
/// `T t = G; f(t, h());`, as for `f(G, h())` it reads the written value.
/// The words of arch 10 are in tests/mali_snir/plain_programs.rs.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_argument_is_read_before_a_later_one_writes_it() {
    programs_are_mesa_s("argtemp");
}

/// tools/mali/testdata/v7/arg_early: an argument that reads a variable which
/// a later argument writes, `f(a, g())` with a `g` that writes `a`: directly,
/// in a function `g` calls, through an `inout` parameter, or in an
/// assignment; and of an index. It is the value from before the write (GLSL
/// ES 1.00, section 6.1.1). Mesa reads the variable after it, so the words
/// are the ones it has for `T t = a; f(t, g());`.
///
/// Revert check: without `argument_is_early` (lower/index_order.rs) the
/// structures, arrays, matrices and the indexed element have the written
/// value. A float or a vector by name had the right one.
/// `a_var_h_m` and `m2_var_h_m` are refused on arch 7 when the temporary
/// (`variable_of`) takes the precision around the call instead of the
/// argument's.
#[test]
fn an_argument_a_later_one_writes_is_read_first() {
    programs_are_mesa_s("arg_early");
}

/// The same in GLSL ES 3.00 (tools/mali/testdata/v7/es3_arg_early).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_argument_a_later_one_writes_is_read_first() {
    programs_are_mesa_s("es3_arg_early");
}

/// tools/mali/testdata/v7/index_early: `a[i] = f()` with an `f` that writes
/// `i`, through a function it calls, an `inout` parameter or an assignment.
/// The element is the one of the index from before the write: the expression
/// on the left of an assignment is evaluated first (GLSL ES 1.00 and 3.00,
/// section 5.8). Mesa reads the index after it, so the words are the ones it
/// has for `int t = i; a[t] = f();`. `i_nowr_h` writes no index and keeps
/// its words.
///
/// Revert check: without the variable in `keep_indices`
/// (lower/index_order.rs) every other program writes the wrong element.
#[test]
fn an_index_the_right_side_writes_is_read_first() {
    programs_are_mesa_s("index_early");
}

/// The same in GLSL ES 3.00 (tools/mali/testdata/v7/es3_index_early).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_index_the_right_side_writes_is_read_first() {
    programs_are_mesa_s("es3_index_early");
}

/// tools/mali/testdata/v7/array_of_one: a uniform array of one element
/// (`plain`), one that is a structure's member (`member`) and an array of
/// one structure (`selem`), read at a constant index (`c`), at a loop's
/// (`l`, `l2`) and at a run-time one (`r`), in the fragment shader (`f`) and
/// the vertex shader (`v`): an array like any other. glmark2's terrain
/// declares its lights so (issue #38381).
#[test]
fn a_uniform_array_of_one_element_is_an_array() {
    programs_are_mesa_s("array_of_one");
}

/// The same in GLSL ES 3.00 (tools/mali/testdata/v7/es3_array_of_one).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_uniform_array_of_one_element_is_an_array() {
    programs_are_mesa_s("es3_array_of_one");
}

/// tools/mali/testdata/v7/element_for_matrix: an element of a uniform array of
/// matrices (`1`: of one element, `2`: of two) where a matrix variable can
/// stand: `v * u[0]`, `u[0] * v`, both, a compound assignment, a copy to a
/// local, a product of two matrices, an operation with a scalar, a
/// constructor and `matrixCompMult` (issue #38381).
#[test]
fn an_element_of_a_matrix_array_stands_where_a_matrix_does() {
    programs_are_mesa_s("element_for_matrix");
}

/// tools/mali/testdata/v7/es3_member_for_matrix: `matN(s.m[1])` and
/// `matN(s[1].m[1])`, an element of a matrix array that is a structure's
/// member, made a matrix of its own or another size: no variable of its own,
/// so it is no matrix's place (issue #38381).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_element_of_a_member_s_matrix_array_is_converted() {
    programs_are_mesa_s("es3_member_for_matrix");
}

/// tools/mali/testdata/v7/matarg:
/// a matrix constructor of computed arguments, and a function that returns
/// one
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn computed_arguments_of_a_matrix_constructor_are_mesa_s() {
    programs_are_mesa_s("matarg");
}

/// tools/mali/testdata/v7/matgraft:
/// a local GLSL grafts into a matrix product's vector or a matrix
/// constructor's argument (normal mapping's `normalize(tbn * n)`)
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn grafts_into_matrix_products_are_mesa_s() {
    programs_are_mesa_s("matgraft");
}

/// tools/mali/testdata/v7/graftkill:
/// a local that goes into a matrix product's vector or a constructor's
/// argument, beside a part of the same statement that writes what its value
/// is made of, writes something else or ends the block
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn a_graft_into_a_matrix_waits_for_its_statement() {
    programs_are_mesa_s("graftkill");
}

/// tools/mali/testdata/v7/matconst:
/// a matrix local assigned a constructor of constants, highp and mediump
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn a_matrix_local_of_constants_is_mesa_s() {
    programs_are_mesa_s("matconst");
}

/// tools/mali/testdata/v7/matzero:
/// a matrix constructor with a constant among its arguments: the matrix is
/// highp whatever the others are
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn constants_among_a_matrix_constructor_s_arguments_are_mesa_s() {
    programs_are_mesa_s("matzero");
}

/// tools/mali/testdata/v7/scalarop:
/// a vector and a scalar that is another operation, `c * (1.0 + k)`, then a
/// constant: reassociate_constant's walk ends at the scalar
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn a_scalar_of_another_operation_ends_the_walk_of_constants() {
    programs_are_mesa_s("scalarop");
}

/// tools/mali/testdata/v7/constmat:
/// a constant expression with a matrix constructor in it, in a `const`, a
/// global, a local's initializer or an expression, and a constant matrix
/// times a varying
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn constant_matrix_expressions_are_mesa_s() {
    programs_are_mesa_s("constmat");
}

/// tools/mali/testdata/v7/matoperand:
/// a matrix a constructor makes of computed values, or a function returns,
/// times a vector in the same expression
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn constructed_and_returned_matrices_in_a_product_are_mesa_s() {
    programs_are_mesa_s("matoperand");
}

/// tools/mali/testdata/v7/productread: a matrix product inside a built-in's argument that the body reads twice or
/// in an `if`, written there or through a local (`t = m * v; length(max(t, 0.0))`,
/// `dot(faceforward(m * v, e, i), e)`): each copy reads the product where the
/// copy is, also in the statement of a call made ahead
/// (on arch 10, tests/mali_snir/plain_programs.rs).
///
/// A constant or a uniform times such a local, in a second local (`t = m * v;
/// q = 0.3 * t; distance(h, q)`): the constant is ahead of the product's read.
#[test]
fn a_product_an_argument_copies_is_read_where_the_copy_is() {
    programs_are_mesa_s("productread");
}

/// tools/mali/testdata/v7/helperproduct: a function whose parameter is the vector of a matrix product (`vec2 rot(vec2 p, float
/// a) { return mat2(cos(a), sin(a), -sin(a), cos(a)) * p; }`), the matrix written there,
/// a constant, a uniform, a parameter or another function's; called once and twice, in
/// its own argument and in a loop; a product of a literal equal to a constant argument,
/// which reads the literal or the parameter and never one for the other (`eqlit*`)
/// (on arch 10, tests/mali_snir/plain_programs.rs).
#[test]
fn a_matrix_product_of_a_parameter_is_mesa_s() {
    programs_are_mesa_s("helperproduct");
}

/// tools/mali/testdata/v7/constargument: a constant argument swizzled from past x beside an equal
/// literal of the body or of the caller (`f(vec4(a, b, c, d).zyx) + vec4(a, b, c, d)`,
/// `n * vec3(a, b, c)` in the body of `f(vec3(a, b, c).yz)`): the parameter's read has the
/// argument's lanes and the literal its own, in a sum, a product, a dot product, `smoothstep`, `m * v` and
/// `v * m`, of an integer, of a function that returns the constant, one that passes it on and
/// one called twice. Then every kind of reader of a constant argument: a `?:` (`select*`), a
/// comparison, `any`, one lane into several (`lane*`, `scalar*`), a constructor, `mix`, a further
/// call; a function that returns a literal, equal to its argument or not (`return*`); and a
/// constant parameter as a divisor (`divide*`, `param*`) (on arch
/// 10, tests/mali_snir/plain_programs.rs).
///
/// Revert check: give the argument or the result the literal's value again (lower.rs
/// `own_constant`).
#[test]
fn a_literal_equal_to_an_argument_is_mesa_s() {
    programs_are_mesa_s("constargument");
}

/// tools/mali/testdata/v7/pairs: programs the arch-7 path does something
/// for past the compile, each Mesa's bytes from its sources
/// (tools/mali/texc_refs.py --dir pairs): gl_FragCoord's z and w
/// (LD_VAR_SPECIAL), fragment uniforms the link moves into the vertex
/// shader, and gl_FragData at a run-time index (from_ir/vars.rs `frag_data_index`),
/// whose program blends Mesa's 8 draw buffers.
#[test]
fn pairs_are_mesa_s() {
    programs_are_mesa_s("pairs");
}

/// tools/mali/testdata/v7/compare_order: comparisons in an `if`'s condition
/// whose operands are 32-bit reads of 16-bit variables (`int(n) > int(m)`):
/// the operands' temporaries are assigned in GLSL's operand order, each
/// before it is read (from_ir/int_bool.rs `reorder`).
#[test]
fn compared_operands_keep_their_temporaries() {
    programs_are_mesa_s("compare_order");
}

/// A call inside the coordinate of a projective look-up, which reads its
/// coordinate twice: the call is a statement before the look-up, made once.
///
/// Revert check: leave out `retvals_of` in `look_up` (nir/from_ir/tex.rs).
#[test]
fn a_call_in_a_projective_coordinate_is_made_once() {
    programs_are_mesa_s("proj_call");
}

/// A call inside the coordinate of a shadow look-up, which reads it for the
/// place and for the comparator: a statement before the look-up, made once
/// (GLSL ES 3.00; drawn by tools/mali/texc_refs.py --dir shadow_call).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_call_in_a_shadow_coordinate_is_made_once() {
    programs_are_mesa_s("shadow_call");
}

/// tools/mali/testdata/v7/look_up_index: a look-up that is a statement of its
/// own, the right side of a comparison, reads `u[i]` in its coordinate: the
/// index is made with the look-up, not where the IR has it, which is later
/// (issue #36030; from_ir/tex.rs `mark`).
#[test]
fn an_index_in_a_coordinate_is_made_with_the_look_up() {
    programs_are_mesa_s("look_up_index");
}

/// The same with the look-ups of GLSL ES 3.00
/// (tools/mali/testdata/v7/look_up_index_es3, and look_up_index_g31 for
/// those the G310's path refuses: a shadow look-up, a texel offset).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_index_in_a_coordinate_of_es3_is_made_with_the_look_up() {
    programs_are_mesa_s("look_up_index_es3");
    programs_are_mesa_s("look_up_index_g31");
}

/// tools/mali/testdata/v7/index_lowerp: a 16-bit `u[i]` compared with a
/// 32-bit value: the index is in the `lowerp` statement with the element
/// (issue #36030; from_ir/precision.rs `lowerp_read`).
#[test]
fn an_index_goes_with_the_element_into_its_temporary() {
    programs_are_mesa_s("index_lowerp");
}

/// tools/mali/testdata/v7/graft_index: `t = u[i] - v; .. reflect(t, w)`: a
/// local's right-hand side made ahead of its reader (a `lowerp`, the first
/// statement of a built-in's body, a `<name>_retval`) takes the index with
/// the element (from_ir/glsl_ir.rs `own_index`).
#[test]
fn an_index_goes_with_the_right_hand_side_it_is_in() {
    programs_are_mesa_s("graft_index");
}

/// tools/mali/testdata/v7/graft_crossed: a grafted local that holds a matrix
/// product (`m * v`, `m * (u[i] + v)`, `v * m`), or a look-up with one in its
/// coordinate, in a built-in, in an `if`'s condition too, alone and beside a
/// call whose body has an `if`; and `v * m` in a constructor with a statement
/// between, or with a store to `v` between, which keeps it where it is.
///
/// Revert checks:
/// - `own` of `defer_rhs` (nir/from_ir/glsl_ir.rs) without `LoadUniformIdx`:
///   `element_call_h` is refused.
/// - `graft_held_products` (glsl_ir.rs) without `look_up_products`:
///   the `look_up_times_` pairs are refused; `grafted_place` without its
///   look-up's arm: `look_up_condition_m` is; without both `look_up_step_m`.
/// - `arguments_of_a_later_block` (nir/from_ir/call.rs) that finds nothing:
///   `look_up_call_h` has other words than Mesa's.
/// - `Tx::instr` (nir/from_ir/alu.rs) without `ahead`: `opcode_call_h` is
///   refused.
/// - `Tx::instr` that places that statement after the previous one, as
///   `retval_statement` does, and not where the built-in stands: the
///   `index_choice_` pairs are refused.
/// - without `vec_mat::grafted` (nir/from_ir/vec_mat.rs)
///   `vec_times_mat_call_h` is refused, and without `vec_mat::reads_local`
///   `vec_times_mat_stored_h` has other words than Mesa's.
#[test]
fn a_grafted_local_with_a_product_goes_to_its_built_in_whole() {
    programs_are_mesa_s("graft_crossed");
}

/// tools/mali/testdata/v7/cond_index: `if (u[n].x > dot(vec2(a, b), v.xy))`:
/// a condition's element at a run-time index is made at the `if`, after the
/// statements of the other side (nir/from_ir/cf.rs `defer_conds`).
/// `index_look_up`: a look-up's statement goes ahead of the condition with
/// its index (`with_operands`; without it the pairs are refused).
#[test]
fn a_condition_s_element_is_made_at_the_if() {
    programs_are_mesa_s("cond_index");
}

/// tools/mali/testdata/v7/branch_order:
/// `if (q && h.x > dot(vec2(a, b), v.xy))`, and `||`, `?:`: the right side
/// is made in the order of the source in its branch: the constructor, the
/// built-in or the call, then what the branch's assignment reads
/// (nir/from_ir/cf.rs `Step::Pick`). Without the step in glsl_ir.rs
/// `defer_rhs` the first pair is refused.
#[test]
fn a_branch_s_value_is_made_in_the_order_of_the_source() {
    programs_are_mesa_s("branch_order");
}

/// tools/mali/testdata/v7/graft_kept: `r = dot(v.x, u[n].x) * (q ? a : b)`:
/// a built-in or a look-up that stays ahead of the `?:` keeps its element's
/// index (from_ir/glsl_ir.rs `keep_place`).
#[test]
fn an_index_stays_with_a_built_in_ahead_of_a_choice() {
    programs_are_mesa_s("graft_kept");
}

/// tools/mali/testdata/v7/constant_choice: `(0.5 > 0.25 ? t : v) * k` with
/// `t` a matrix product, the local a product reads, and a local without one:
/// the first two are not grafted into the branch (from_ir/glsl_ir.rs
/// `holds_product`, `read_by_product`).
#[test]
fn a_product_s_local_stays_outside_a_constant_choice() {
    programs_are_mesa_s("constant_choice");
}

/// A matrix product in a look-up's coordinate, alone, scaled, and inside a
/// built-in's argument there (drawn by tools/mali/texc_refs.py --dir
/// look_up_product).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_matrix_product_in_a_coordinate_is_mesa_s() {
    programs_are_mesa_s("look_up_product");
}

/// tools/mali/testdata/v7/look_up_retval: a projective look-up reads its
/// coordinate twice, so a built-in in it is a statement of its own, and the
/// matrix product that one reads goes ahead of it (from_ir/glsl_ir.rs
/// `look_up_reader`).
#[test]
fn a_product_in_a_built_in_of_a_coordinate_read_twice_is_mesa_s() {
    programs_are_mesa_s("look_up_retval");
}

/// The same with the look-ups of GLSL ES 3.00
/// (tools/mali/testdata/v7/look_up_retval_es3, and look_up_retval_g31 for
/// those the G310's path refuses: a shadow look-up, a texel offset, gradients,
/// a 3D texture).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_product_in_a_built_in_of_a_coordinate_of_es3_is_mesa_s() {
    programs_are_mesa_s("look_up_retval_es3");
    programs_are_mesa_s("look_up_retval_g31");
}

/// tools/mali/testdata/v7/column: a matrix uniform's column at a run-time
/// index, and its component at one; `mvp` is jm_ref/uniforms.{vert,frag},
/// which reads `mvp[int(col.w)]`.
#[test]
fn matrix_columns_at_a_run_time_index_are_mesa_s() {
    programs_are_mesa_s("column");
}

/// tools/mali/testdata/v7/scope: a structure whose initializer reads an
/// outer one of its name, whole or by members (`{ S q = q; }`): the name's
/// scope begins after the initializer (lower.rs `declare_var`).
#[test]
fn an_initializer_reads_the_outer_structure_of_its_name() {
    programs_are_mesa_s("scope");
}

fn testdata_pair(name: &str) -> BifrostProgram {
    let read = |ext: &str| testdata_v7_text(&format!("pairs/{name}.{ext}"));
    compile(&read("vert"), &read("frag")).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The fragment uniforms the link moved into the vertex shader, by where
/// each block has them: past the vertex shader's own block at a multiple
/// of four dwords (moved_beside_uniforms: u_mvp and u_bias are its dwords
/// 0-16; u_scale is the fragment block's second row, u_add an array of
/// three after it); a uniform that stays is not named, and a program none
/// moved in has an empty table.
#[test]
fn moved_uniforms_name_both_blocks() {
    let at = |n: &str| -> Vec<(u16, u16, u16)> {
        testdata_pair(n).vs.moved.iter().map(|r| (r.vs_dword, r.fs_dword, r.dwords)).collect()
    };
    assert_eq!(at("const_float_input_fragment"), [(0, 0, 1)]);
    assert_eq!(at("ce_array_fragment"), [(0, 0, 1)]);
    assert_eq!(at("moved_beside_uniforms"), [(28, 8, 3)]);
    assert_eq!(at("fragcoord_xyz"), []);
}

/// tools/mali/testdata/v7/matout: a matrix varying the vertex shader writes
/// by column, by lane, on some paths and with a column read back (GLSL ES
/// 1.00; a normal map's tangent space): one variable, whose columns are its
/// elements (from_ir/aggregates.rs `output_column`).
#[test]
fn a_matrix_varying_written_by_column_is_mesa_s() {
    programs_are_mesa_s("matout");
}

/// tools/mali/testdata/v7/consts: dEQP-GLES2 pairs whose constant
/// expressions GLSL folds or reorders before NIR (drawn by
/// tools/mali/texc_refs.py --dir consts): a `const` matrix whose
/// initializer is an expression, and `reassociate_constant` in a sum of
/// ints with a grafted local.
#[test]
fn constant_expressions_are_mesa_s() {
    programs_are_mesa_s("consts");
}

/// tools/mali/testdata/v7/es3int: the integer operations of GLSL ES 3.00
/// (`%`, shifts, the bitwise operators, unsigned division and compares;
/// `min`, `max`, `clamp`, `abs` and `sign` of ints and uints; the
/// conversions of uints), in both stages, over variables and constants
/// (from_ir/int_bool.rs; drawn by tools/mali/texc_refs.py --dir es3int).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_integer_operations_are_mesa_s() {
    programs_are_mesa_s("es3int");
}

/// tools/mali/testdata/v7/es3uint: uint locals, uint uniforms and int and
/// uint vertex inputs of GLSL ES 3.00 (drawn by tools/mali/texc_refs.py
/// --dir es3uint); the type of each attribute record, which the draw's
/// attribute descriptors take their format from
/// (tools/mali/panfrost/jm_ref/gl's int_attribs).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_uints_and_integer_inputs_are_mesa_s() {
    programs_are_mesa_s("es3uint");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7/es3uint");
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    let p = compile(&read("inputs.vert"), &read("inputs.frag")).unwrap_or_else(|e| panic!("{e}"));
    let types: Vec<AttributeBase> = p.vs.attributes.iter().map(|a| a.1).collect();
    use AttributeBase::{Float, Int, Uint};
    assert_eq!(types, [Float, Int, Uint, Int, Uint]);
}

/// tools/mali/testdata/v7/es3out: fragment outputs of GLSL ES 3.00 other
/// than a vec4, floats of fewer components, ints and uints, at location 0
/// (drawn by tools/mali/texc_refs.py --dir es3out), and the type each
/// blends as (`bifrost.blend[0].type`; a mediump or lowp one is 16-bit).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_fragment_outputs_are_mesa_s() {
    programs_are_mesa_s("es3out");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7/es3out");
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    use super::alu_type::{FLOAT, INT, UINT};
    for (n, want) in [
        ("float1", FLOAT | 32),
        ("float2", FLOAT | 16),
        ("int2", INT | 16),
        ("int4", INT | 32),
        ("uint1", UINT | 16),
        ("uint3", UINT | 32),
    ] {
        let p =
            compile(&read(&format!("{n}.vert")), &read(&format!("{n}.frag"))).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert_eq!(p.fs.blend_types, [want, 0, 0, 0, 0, 0, 0, 0], "{n}");
    }
}

/// tools/mali/testdata/v7/es3flat: flat varyings of GLSL ES 3.00, floats,
/// ints and uints, alone and packed beside smooth ones (drawn by
/// tools/mali/texc_refs.py --dir es3flat).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_flat_varyings_are_mesa_s() {
    programs_are_mesa_s("es3flat");
}

/// tools/mali/testdata/v7/es3centroid: centroid varyings, alone and beside
/// smooth and flat ones, declared so in one stage only, and what the link
/// moves or merges of them (drawn by tools/mali/texc_refs.py --dir
/// es3centroid). The sample position they read is the preloaded r61, which
/// the renderer state has to ask for.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_centroid_varyings_are_mesa_s() {
    programs_are_mesa_s("es3centroid");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7/es3centroid");
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    for (n, want) in [("mediump", true), ("fragment_only", true), ("vertex_only", false)] {
        let p =
            compile(&read(&format!("{n}.vert")), &read(&format!("{n}.frag"))).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert_eq!(p.fs.stage.preload >> 61 & 1 == 1, want, "{n}");
    }
}

/// tools/mali/testdata/v7/es3fragcoord: GLSL ES 3.00's gl_FragCoord,
/// highp (1.00 declares it mediump), whole, by component, and beside
/// 16-bit values (drawn by tools/mali/texc_refs.py --dir es3fragcoord).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_highp_frag_coord_is_mesa_s() {
    programs_are_mesa_s("es3fragcoord");
}

/// tools/mali/testdata/v7/es3deriv: dFdx, dFdy and fwidth (drawn by
/// tools/mali/texc_refs.py --dir es3deriv).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_derivatives_are_mesa_s() {
    programs_are_mesa_s("es3deriv");
}

/// tools/mali/testdata/v7/es3depth: gl_FragDepth, with and without a
/// colour (drawn by tools/mali/texc_refs.py --dir es3depth), whose
/// programs say they write the depth.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_frag_depth_is_mesa_s() {
    programs_are_mesa_s("es3depth");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7/es3depth");
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    for n in ["only", "cond"] {
        let p =
            compile(&read(&format!("{n}.vert")), &read(&format!("{n}.frag"))).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert!(p.fs.writes_depth, "{n}");
    }
}

/// tools/mali/testdata/v7/lanes16: a 16-bit variable read alone into some
/// lanes of a 32-bit one, which GLSL converts above the swizzles of the
/// assignment's left-hand side (drawn by tools/mali/texc_refs.py --dir
/// lanes16).
#[test]
fn a_16bit_variable_into_lanes_is_mesa_s() {
    programs_are_mesa_s("lanes16");
}

/// tools/mali/testdata/v7/es3mrt: fragment shaders of GLSL ES 3.00 with
/// outputs past location 0, each a BLEND of its render target (drawn by
/// tools/mali/texc_refs.py --dir es3mrt), and the type each blends as.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_several_outputs_are_mesa_s() {
    programs_are_mesa_s("es3mrt");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7/es3mrt");
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    use super::alu_type::FLOAT;
    let (half, full) = (FLOAT | 16, FLOAT | 32);
    for (n, want) in
        [("two", [half, half, 0, 0]), ("four", [half, full, half, full]), ("last_first", [half, 0, 0, half])]
    {
        let p =
            compile(&read(&format!("{n}.vert")), &read(&format!("{n}.frag"))).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert_eq!(p.fs.blend_types[..4], want, "{n}");
    }
}

/// tools/mali/testdata/v7/es3outarr: arrays of fragment outputs of GLSL ES
/// 3.00 of every type, written whole and by element, in part, read back,
/// on some paths, at a run-time index, and beside another output (drawn by
/// tools/mali/texc_refs.py --dir es3outarr).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_output_arrays_are_mesa_s() {
    programs_are_mesa_s("es3outarr");
}

/// A tree of int `min` GLSL's `do_rebalance_tree` turns round is refused by
/// name, and the constants C leaves undefined.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_integer_shapes_not_modelled_are_refused_by_name() {
    let vs = "#version 300 es\nin vec4 a; out vec4 v; void main() { gl_Position = a; v = a; }";
    for (e, want) in [
        ("min(min(min(i, u), i), u)", "a tree of three or more mins or maxes of one kind"),
        ("clamp(i, 5, 2)", "a max's constant at or above a min's it reaches"),
        ("i + int(1u << 33)", "a constant shift by 32 bits or more"),
    ] {
        let fs = format!(
            "#version 300 es\nprecision highp float; precision highp int; in vec4 v; uniform int u; \
             layout(location = 0) out vec4 o; void main() {{ int i = int(v.x); o = vec4({e}); }}"
        );
        let got = compile(vs, &fs).map(|_| ());
        assert!(matches!(&got, Err(g) if g.contains(want)), "{e}: {got:?}");
    }
}

/// tools/mali/testdata/v7/samplers: samplers as parameters and in arrays
/// of structures (dEQP-GLES2's `shaders.struct.uniform.sampler_in_*` and
/// `uniform_api.random.3`, `.23`, `.79`, and small shapes: a structure
/// array of samplers read in part, by both stages, nested arrays, values
/// the stage does not read), whose descriptor indices are in the look-ups'
/// words (tools/mali/texc_refs.py --dir), and sampler types whose default
/// precision a statement sets (`defprec_*`). The three large programs hold
/// more than 256 memory accesses in a block and more than 128 loads of the
/// uniform block.
#[test]
fn samplers_in_parameters_and_nested_arrays_are_mesa_s() {
    programs_are_mesa_s("samplers");
}

/// A mediump product of a vector with an element of a uniform matrix array
/// (a bone's matrix) or with a uniform structure's matrix, and products of
/// two precisions one in the other (issue #36712).
#[test]
fn products_of_a_matrix_element_are_mesa_s() {
    programs_are_mesa_s("element_product");
}

/// A local vector, read once, that is the left operand of a `v * m`, whose
/// right-hand side GLSL moves into the product: of a matrix variable, an
/// array's element and a structure's member.
#[test]
fn row_products_of_a_local_are_mesa_s() {
    programs_are_mesa_s("row_local");
}

/// A directory of pairs outside the tree (`YAKOGL_V7_SWEEP`) with Mesa's
/// programs in the form of `tools/mali/testdata/v7/<dir>` (dEQP's own
/// shaders, say, drawn with tools/mali/texc_refs.py): one line per pair to
/// `<dir>/sweep.tsv` (`same`, `refused` and why, `differs` and which
/// program), and no pair that compiles may differ from Mesa. Without the
/// variable it compares nothing and says so (`--nocapture` shows it).
///
/// `YAKOGL_V7_SWEEP=<absolute dir> cargo test -p yakogl-shaderc-mali
/// --no-default-features --features
/// host-test,gpu-mali,shaderc-online,no-shader-table --lib
/// a_directory_of_pairs_is_mesa_s -- --nocapture`
#[test]
fn a_directory_of_pairs_is_mesa_s() {
    let Ok(dir) = std::env::var("YAKOGL_V7_SWEEP") else {
        std::println!("YAKOGL_V7_SWEEP is not set: nothing was compared");
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let read = |n: &str, ext: &str| std::fs::read_to_string(dir.join(format!("{n}.{ext}")));
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".fs.code").map(String::from))
        .collect();
    names.sort();
    let line = |n: &String| match compile(&read(n, "vert").unwrap(), &read(n, "frag").unwrap()) {
        Err(e) => format!("{n}\trefused\t{e}\n"),
        Ok(p) => {
            let code = |v: &str| read(n, &format!("{v}.code")).unwrap_or_default();
            let vs = &p.vs.stage.code;
            let off = p.vs.secondary.map_or(vs.len(), |(off, _, _)| off as usize);
            let bad: Vec<&str> =
                [(&p.fs.stage.code[..], "fs"), (&vs[..off], "vs.position"), (&vs[off..], "vs.varying")]
                    .into_iter()
                    .filter(|(c, v)| !is_mesa_s(c, &[code(v).trim()]))
                    .map(|(_, v)| v)
                    .collect();
            format!("{n}\t{}\t{}\n", if bad.is_empty() { "same" } else { "differs" }, bad.join(" "))
        }
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let lines = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            let worker = || {
                while let Some(n) = names.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let l = line(n);
                    lines.lock().unwrap().push(l);
                }
            };
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, worker).unwrap();
        }
    });
    let mut lines = lines.into_inner().unwrap();
    lines.sort();
    let out = lines.concat();
    let differ = lines.iter().filter(|l| l.contains("\tdiffers\t")).count();
    std::fs::write(dir.join("sweep.tsv"), out).unwrap();
    assert_eq!(differ, 0, "{}/sweep.tsv", dir.display());
}

/// Every pair of `tools/mali/testdata/v7/<dir>` compiles to Mesa's bytes
/// and texture counts; a pair with an `<name>.fs.ours` has a highp and a
/// mediump varying in one slot, and its fragment program is that one and
/// not Mesa's (nir/io_link.rs `unlower_io_to_vars`, issue #36833).
///
/// `<name>.fs.nested` is `<name>.frag` with a call inside the expression
/// whose operand it writes (`f(a, g())` for `T t = a; f(t, g());`) and
/// compiles to the same bytes. Mesa's own for it differ: it reads the
/// operand after the call. texc_refs.py draws the `.frag` alone.
fn programs_are_mesa_s(dir: &str) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7").join(dir);
    let read = |n: &str, ext: &str| std::fs::read_to_string(dir.join(format!("{n}.{ext}")));
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".vert").map(String::from))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let mut bad = String::new();
    let sources = names.iter().flat_map(|n| [(n, "frag"), (n, "fs.nested")]);
    for (n, source) in sources {
        let fs = match read(n, source) {
            Ok(fs) => fs,
            Err(_) if source == "fs.nested" => continue,
            Err(e) => panic!("{n}.{source}: {e}"),
        };
        let p = match compile(&read(n, "vert").unwrap(), &fs) {
            Ok(p) => p,
            Err(e) => {
                bad += &format!("{n}.{source}: {e}\n");
                continue;
            }
        };
        let mut same = |ours: &[u8], mesa: &str, what: &str| {
            if !is_mesa_s(ours, &[mesa]) {
                bad += &format!("{n}.{source}: {what} bytes\n");
            }
        };
        let code = |v: &str| read(n, &format!("{v}.code")).unwrap_or_else(|e| panic!("{n}.{v}.code: {e}"));
        match read(n, "fs.ours") {
            Ok(ours) => {
                assert!(!is_mesa_s(&p.fs.stage.code, &[code("fs").trim()]), "{n}: the fragment bytes are Mesa's");
                same(&p.fs.stage.code, ours.trim(), "our fragment");
            }
            Err(_) => same(&p.fs.stage.code, code("fs").trim(), "fragment"),
        }
        let pos = code("vs.position");
        let pos = pos.trim();
        let vs = &p.vs.stage.code;
        match (p.vs.secondary, read(n, "vs.varying.code")) {
            (Some((off, _, _)), Ok(var)) => {
                let off = off as usize;
                same(&vs[..off], pos, "position");
                same(&vs[off..], var.trim(), "varying");
            }
            /* no varying program: of a vertex shader that writes
             * gl_PointSize, the one program without IDVS */
            (None, var) if var.as_deref().map_or(true, |v| v.trim().is_empty()) => same(vs, pos, "position"),
            (s, v) => panic!("{n}: varying program {s:?} against Mesa's {v:?}"),
        }
        let count = |t: u64| u64::BITS - t.leading_zeros();
        let want = read(n, "textures").unwrap();
        let got = std::format!("vs {}\nfs {}\n", count(p.vs.stage.textures), count(p.fs.stage.textures));
        if got != want {
            bad += &format!("{n}.{source}: texture counts {got:?} against {want:?}\n");
        }
    }
    assert!(bad.is_empty(), "{bad}");
}

/// tools/mali/testdata/v7/const_int: an integer constant as an argument of
/// `min`, `max` and `clamp`, a scalar and a vector (from_ir/call.rs
/// `CallSite::param`).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_integer_constant_argument_is_read_as_it_is() {
    programs_are_mesa_s("const_int");
}

/// tools/mali/testdata/v7/branch_call: `refract` and `faceforward`, whose
/// bodies are an `if`: GLSL grafts no local past one, and moves the read of
/// its value, not the call (from_ir/cf.rs `ends_a_block`).
#[test]
fn a_built_in_with_an_if_ends_its_block() {
    programs_are_mesa_s("branch_call");
}

/// tools/mali/testdata/v7/graft_place: a local or a built-in's value read
/// in an expression with a later call or `?:`, which GLSL does not graft
/// past it, and a scalar `step`, which it grafts (from_ir/glsl_ir.rs
/// `grafts`, `defer_rhs`). `local_*` and `if_*`: a built-in that stays at
/// its place reads a matrix product, in place or behind one or two locals
/// (`kept_products`, `operands_of`).
#[test]
fn locals_and_built_ins_stay_ahead_of_a_later_call() {
    programs_are_mesa_s("graft_place");
}

/// tools/mali/testdata/v7/converted_matrix: a mediump
/// matrix times a highp expression: the matrix is converted into its
/// `flattening_tmp` ahead of the vector's `mat_op_to_vec`
/// (from_ir/matrix.rs `Tx::mat_vec`).
#[test]
fn a_converted_matrix_goes_ahead_of_the_vector() {
    programs_are_mesa_s("converted_matrix");
}

/// tools/mali/testdata/v7/block_end: what stands on
/// which side of the block that refract or faceforward ends. `lane_*`: the
/// lanes of the constructor it is in come after it, its own arguments and the
/// built-ins before it stay ahead. `vector_*`: a built-in that is a product's
/// vector, or in one, stays ahead. `constant_choice*`: a `?:` of a constant
/// condition ends no block (from_ir/cf.rs `steps`, glsl_ir.rs `defer_rhs`).
/// `product_*`: a matrix product that an argument of the built-in reads goes
/// ahead of that argument's statement, wherever the built-in itself is made.
/// `look_up_*`: the same of a look-up at the built-in's value.
#[test]
fn what_a_built_in_with_an_if_leaves_on_each_side() {
    programs_are_mesa_s("block_end");
}

/// tools/mali/testdata/v7/argument_product: a matrix product read by the
/// statement of a built-in's argument, or by the conversion of one, is
/// flattened ahead of that statement (from_ir/glsl_ir.rs
/// `argument_statement`), in a constructor, a condition, another product's
/// vector, a look-up.
/// `first_*`: ahead of the first statement of distance's, smoothstep's or a
/// vector step's body, which stays where the call is (from_ir/call.rs
/// `first_statement`); `first_lanes_*`: ahead of the lanes of the
/// constructor the call is in; `first_beside_retval`: after the statement of
/// an argument that an earlier call reads twice.
/// `built_in_*`: the product is an argument itself, or in an operation made
/// with one, of a built-in whose last operation does not read it: clamp is a
/// `min` of a `max`, pow an `exp2` of a product (from_ir/glsl_ir.rs
/// `call_products`).
#[test]
fn a_product_in_an_argument_goes_ahead_of_that_argument() {
    programs_are_mesa_s("argument_product");
}

/// tools/mali/testdata/v7/half_argument: a mediump variable, or
/// a mediump call's value, passed to a built-in that computes at 32 bits and
/// reads it more than once or inside its `if`: converted once, ahead of the
/// call (from_ir/lowerp_args.rs).
#[test]
fn a_half_argument_is_converted_once() {
    programs_are_mesa_s("half_argument");
}

/// tools/mali/testdata/v7/matrix_element: an element of a uniform array of
/// matrices in a matrix expression (`v.x * b[0] + v.y * b[i]`, a skinned
/// vertex), assigned or multiplied by a vector in place
/// (from_ir/matrix.rs).
#[test]
fn matrix_elements_in_expressions_are_mesa_s() {
    programs_are_mesa_s("matrix_element");
}

/// tools/mali/testdata/v7/uniform_overlap: two loads of the uniform block
/// that share words, in two branches, in a loop and after it, in a vertex
/// shader, with 16-bit uniforms, one load within another, and with more
/// uniforms than the FAU holds. Each load is pushed whole, a shared word with
/// each (fau.rs `push_ubo`).
#[test]
fn loads_that_share_uniform_words_are_mesa_s() {
    programs_are_mesa_s("uniform_overlap");
}

/// tools/mali/testdata/v7/returned_sum: a sum assigned to a variable, in a
/// shader that calls functions of its own before and after it. Which values
/// are a function's `return`s is a list by value number (`Module::returns`),
/// which the expansion of the calls renumbers (from_ir/user_calls.rs); with
/// the old numbers the sum is taken for one and added in another order.
#[test]
fn a_sum_beside_a_call_is_added_in_mesa_s_order() {
    programs_are_mesa_s("returned_sum");
}

/// tools/mali/testdata/v7/narrowed_sum: a highp sum assigned to a mediump
/// variable. It is the operand of the conversion to 16 bits, not the
/// assignment's whole right-hand side, so GLSL rebalances it (glsl.rs
/// `Tree::whole_rhs`).
#[test]
fn a_highp_sum_in_a_mediump_variable_is_added_in_mesa_s_order() {
    programs_are_mesa_s("narrowed_sum");
}

/// tools/mali/testdata/v7/min_max: mins, maxes and clamps in each other with
/// constants and uniforms. `limits_*`: a value between two constants keeps
/// both; `dropped_*`: an operand that changes nothing is dropped; `saturate_*`:
/// what is left is a saturate, alone or with one limit; `uniform_*`,
/// `local_*`: a limit that is no constant, a local between the two; `float_*`:
/// a vector operation left with a float; `ahead_*`: an operation left with one
/// operand, whose value a later call or `?:` leaves in its own statement
/// (from_ir/minmax.rs).
#[test]
fn nested_mins_and_maxes_are_pruned_as_mesa_prunes_them() {
    programs_are_mesa_s("min_max");
}

/// tools/mali/testdata/v7/saturate_ours: a value between 0.0 or 1.0 and a
/// vector constant with a lane out of [0, 1], which Mesa 26.2.1 makes a
/// saturate that changes the lane's value (from_ir/minmax.rs). `<name>.fs.code`
/// is Mesa's fragment program, `<name>.fs.ours` ours, which keeps the min and
/// the max. The vertex programs are Mesa's.
#[test]
fn a_limit_a_saturate_does_not_reach_keeps_its_min_and_max() {
    for n in ["negative_lane", "large_lane", "constant_first", "through_a_local"] {
        let read = |ext: &str| testdata_v7_text(&format!("saturate_ours/{n}.{ext}"));
        let p = compile(&read("vert"), &read("frag")).unwrap_or_else(|e| panic!("{n}: {e}"));
        let fs = &p.fs.stage.code;
        assert!(!is_mesa_s(fs, &[read("fs.code").trim()]), "{n}: Mesa's saturate");
        let hex: String = fs.iter().map(|b| format!("{b:02x}")).collect();
        assert!(is_mesa_s(fs, &[read("fs.ours").trim()]), "{n}: our fragment bytes: {hex}");
        let (off, _, _) = p.vs.secondary.unwrap();
        let (position, varying) = p.vs.stage.code.split_at(off as usize);
        assert!(is_mesa_s(position, &[read("vs.position.code").trim()]), "{n}: position bytes");
        assert!(is_mesa_s(varying, &[read("vs.varying.code").trim()]), "{n}: varying bytes");
    }
}

/// The dEQP-GLES2 programs of a user function whose value is a structure,
/// that returns before its end or on some paths only, or whose parameter
/// indexes a uniform array of one structure (from_ir/user_calls.rs,
/// aggregate_uniform.rs): each program is Mesa's bytes on the G31
/// (tools/mali/testdata/v7/<name>.*.code, tools/mali/bir_refs.py).
#[test]
fn user_functions_are_mesa_s() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".vert").map(String::from))
        .filter(|n| n.starts_with("deqp_snrf_"))
        .collect();
    assert!(!names.is_empty());
    names.extend(
        [
            "deqp_fclres_struct_local_int",
            "deqp_snfr_missing_returns_fs",
            "deqp_snfr_missing_returns_vs",
            "deqp_snsy_light1omni",
            "deqp_unitype_vsmat3_light",
        ]
        .map(String::from),
    );
    names.sort();
    let source = |n: &str, ext: &str| std::fs::read_to_string(dir.join(format!("{n}.{ext}"))).unwrap();
    let mut bad = Vec::new();
    for n in &names {
        let p = match compile(&source(n, "vert"), &source(n, "frag")) {
            Ok(p) => p,
            Err(e) => {
                bad.push(format!("{n}: {e}"));
                continue;
            }
        };
        let vs = &p.vs.stage.code;
        let (off, _, _) = p.vs.secondary.unwrap_or_else(|| panic!("{n}: no varying program"));
        for (code, variant) in
            [(&p.fs.stage.code[..], "fs"), (&vs[..off as usize], "vs.position"), (&vs[off as usize..], "vs.varying")]
        {
            if !is_bytes(code, &testdata_v7(&format!("{n}.{variant}.code"))) {
                bad.push(format!("{n}: {variant} bytes"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The ES 2.0 magnification switch (3.7.8, c = 0.5 with mag LINEAR and min
/// NEAREST_MIPMAP_*) of dEQP-GLES2's vertex look-ups, 2D and cube: under
/// the sampler-state key of their binding the program is, byte for byte,
/// Mesa's for the same source with the remap written in it (`0.5 >= u_lod
/// ? -1.0 : u_lod`, testdata/v7/texc `*_lod_switch`); under no key, or
/// another binding's, Mesa's for the source as it is. The rest of the
/// record does not move.
#[test]
fn a_keyed_vertex_look_up_switches_to_magnification_at_one_half() {
    use crate::shaderc::{set_compile_lod_key, LodKey};
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7/texc");
    let read = |f: String| std::fs::read_to_string(dir.join(&f)).unwrap_or_else(|e| panic!("{f}: {e}"));
    let _serial = store::test_lock();
    for n in ["vertex_2d_lod", "vertex_cube_lod"] {
        let (v, f) = (read(format!("{n}.vert")), read(format!("{n}.frag")));
        let compiled = |mag_switch: u32| {
            let old = set_compile_lod_key(LodKey { mag_switch, ..LodKey::NONE });
            let p = compile(&v, &f);
            set_compile_lod_key(old);
            p.unwrap_or_else(|e| panic!("{n}, key {mag_switch}: {e}"))
        };
        let plain = compiled(0);
        for (key, mesa) in [(0, n.into()), (1 << 3, n.into()), (1, format!("{n}_switch"))] {
            let p = compiled(key);
            let code = |v: &str| read(format!("{mesa}.{v}.code"));
            let off = p.vs.secondary.expect("a varying program").0 as usize;
            let (pos, var) = p.vs.stage.code.split_at(off);
            assert!(is_mesa_s(pos, &[code("vs.position").trim()]), "{n}, key {key}: position bytes");
            assert!(is_mesa_s(var, &[code("vs.varying").trim()]), "{n}, key {key}: varying bytes");
            assert!(is_mesa_s(&p.fs.stage.code, &[code("fs").trim()]), "{n}, key {key}: fragment bytes");
            assert_eq!((p.vs.stage.textures, &p.vs.stage.samplers), (1, &plain.vs.stage.samplers), "{n}, key {key}");
            assert_eq!((&p.vs.varyings, &p.vs.attributes), (&plain.vs.varyings, &plain.vs.attributes), "{n}: {key}");
        }
    }
}

/// jm_ref/gl/attr_latefold.vert: `d`'s only use is a product by a vector
/// of zeros of both signs, which the link keeps and the back end folds
/// after the link numbered the locations; `d` keeps record 1 (with no
/// load) and `b` is record 2, as Mesa's G31 frame of the scene has three
/// Attribute descriptors (jm_ref/gl/attr_latefold.mem, tests/gl_ref.rs).
#[test]
fn a_location_whose_last_load_the_back_end_folds_keeps_its_record() {
    let p = compile(&jm_ref("gl/attr_latefold.vert"), &jm_ref("gl/attr_latefold.frag")).expect("compiles");
    assert_eq!(p.vs.attributes, [15, 16, 17].map(|s| (s, AttributeBase::Float)), "p, d, b at records 0, 1, 2");
}

/// The scratch running out is the refusal of the run it ran out in, not
/// a Valhall error: a scratch of 64 KiB holds no run of
/// jm_ref/gl/uniform_array's program.
#[test]
fn the_scratch_running_out_names_the_arch_7_run() {
    let _k = store::test_keep();
    let mut buf = vec![0u8; 64 << 10];
    let arena = Arena::new(&mut buf);
    let (vs, fs) = (jm_ref("gl/uniform_array.vert"), jm_ref("gl/uniform_array.frag"));
    let e = compile_pair(Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, G31, &arena)
        .map_err(|e| format!("{e:?}"))
        .expect_err("refused");
    assert!(e.contains(super::product_bifrost::RAN_OUT_LINK), "{e}");
}

/// The link's map of dEQP-GLES2 attribute_location.bind_aliasing.max_*'s
/// 32 float attributes (declared a_0, a_16, a_1, a_17, ...), as the GL
/// core makes it from the vertex record's declared list (gl/program.rs
/// `attrib_layout`): a_i and a_{i+16} bound to location 15 - i
/// (glsAttributeLocationTests.cpp's BindMaxAliasingAttributeTest), each
/// entry naming its declaration; `inactive` attributes take no location.
fn bind_aliasing_map(inactive: impl Fn(usize) -> bool) -> crate::shaderc::ShcAttribMap {
    use crate::shaderc::{ShcAttribMap, SHC_ATTRIB_NO_LOCATION};
    let mut map = ShcAttribMap::ZERO;
    for d in 0..32usize {
        let i = if d % 2 == 0 { d / 2 } else { d / 2 + 16 };
        let e = &mut map.b[d];
        for (k, b) in format!("a_{i}").bytes().enumerate() {
            e.name[k] = b as core::ffi::c_char;
        }
        e.decl = d as u8;
        e.columns = 1;
        e.gl_type = 0x1406; /* GL_FLOAT */
        e.active = u8::from(!inactive(i));
        e.location = if inactive(i) { SHC_ATTRIB_NO_LOCATION } else { (15 - i % 16) as u8 };
    }
    map.count = 32;
    map
}

fn compile_mapped(vs: &str, fs: &str, map: &crate::shaderc::ShcAttribMap) -> Result<BifrostProgram, String> {
    let _k = store::test_keep();
    let mut buf = vec![0u8; 64 << 20];
    let arena = Arena::new(&mut buf);
    compile_pair(Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: Some(map) }, G31, &arena)
        .map_err(|e| format!("{e:?}"))
}

fn testdata_v7_text(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/testdata/v7").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn testdata_v7(name: &str) -> Vec<u8> {
    unhex(&[testdata_v7_text(name).trim()])
}

/// `code` is `want`, then the packer's zero padding and nothing else.
fn is_bytes(code: &[u8], want: &[u8]) -> bool {
    code.len() >= want.len() && code[..want.len()] == *want && code[want.len()..].iter().all(|&b| b == 0)
}

/// max_cond_float through the product's compile with the link's map (all
/// 32 attributes active, two a location): Mesa's G31 program for the same
/// source and bindings, byte for byte (tools/mali/testdata/v7/
/// deqp_defects_encode_max_cond_float.*, Mesa 26.2.1 on the G31 drm-shim
/// with the bindings of tools/mali/testdata/
/// deqp_defects_encode_max_cond_float.bind), so each LD_ATTR reads the record
/// of its location as Mesa's does; 16 records, one a location, in
/// location order.
#[test]
fn bind_aliasing_max_cond_is_mesa_s_program() {
    let map = bind_aliasing_map(|_| false);
    let p = compile_mapped(&jm_ref("gl/alias_max_cond.vert"), &jm_ref("gl/alias.frag"), &map).expect("compiles");
    let at: Vec<u8> = p.vs.attributes.iter().map(|(s, _)| s - VERT_ATTRIB_GENERIC0).collect();
    assert_eq!(at, (0..16).collect::<Vec<u8>>(), "one record a location, in location order");
    let (offset, _, _) = p.vs.secondary.expect("an IDVS varying program");
    let code = &p.vs.stage.code;
    let offset = offset as usize;
    assert!(
        is_bytes(&code[..offset], &testdata_v7("deqp_defects_encode_max_cond_float.vs.position.code")),
        "position program"
    );
    assert!(
        is_bytes(&code[offset..], &testdata_v7("deqp_defects_encode_max_cond_float.vs.varying.code")),
        "varying program"
    );
    assert!(is_bytes(&p.fs.stage.code, &testdata_v7("deqp_defects_encode_max_cond_float.fs.code")), "fragment");
}

/// max_inactive_float: a_16..a_31 read only under `if (0 != 0)`, so not
/// active and placed nowhere by the link; their loads are in sides no
/// path runs, which is no refusal (`product::front`). The program
/// reads the 16 active ones at their bound locations, one record each.
#[test]
fn bind_aliasing_max_inactive_compiles_at_the_bound_locations() {
    let map = bind_aliasing_map(|i| i >= 16);
    let p = compile_mapped(&jm_ref("gl/alias_max_inactive.vert"), &jm_ref("gl/alias.frag"), &map).expect("compiles");
    let at: Vec<u8> = p.vs.attributes.iter().map(|(s, _)| s - VERT_ATTRIB_GENERIC0).collect();
    assert_eq!(at, (0..16).collect::<Vec<u8>>(), "one record a location, in location order");
}
