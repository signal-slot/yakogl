// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which uniforms make a highp fragment shader "mixed" (docs/notes/mali-indexed-locals.md
//! section 4 item 2): only the float ones. Mesa's `LowerPrecisionFloat16Uniforms`
//! turns a float uniform not declared highp into an fp16 one; an int, uint or bool
//! uniform stays one 32-bit word at any precision (case 80's `ICMP_OR.s32 .., u4.w1`).

use super::tests::compile_alone;
use super::MaliError;
use crate::shaderc::online::codegen::{self, CompileError};
use crate::shaderc::SHC_STAGE_FRAGMENT;

/// The Mali gap a fragment shader meets first, None if it compiles.
fn verdict(src: &str) -> Option<MaliError> {
    match compile_alone(SHC_STAGE_FRAGMENT, src) {
        Ok(_) => None,
        Err(CompileError::BackEnd(codegen::BackEndError::Mali(e))) => Some(e),
        Err(e) => panic!("{src}: not a Mali gap: {e:?}"),
    }
}

/// A default-precision (mediump) int uniform compared in a highp shader.
const INT_COMPARE: &str = "precision highp float; uniform vec4 u_a; uniform int u_n; \
     void main(){ vec4 c = u_a; if (u_n > 2) c = u_a * u_a; gl_FragColor = c; }";

#[test]
fn a_default_precision_int_uniform_does_not_make_a_highp_shader_mixed() {
    assert_ne!(verdict(INT_COMPARE), Some(MaliError::MixedPrecision));
}

#[test]
fn a_bool_uniform_does_not_either() {
    let b = "precision highp float; uniform vec4 u_a; uniform bool u_b; \
             void main(){ vec4 c = u_a; if (u_b) c = u_a * u_a; gl_FragColor = c; }";
    assert_ne!(verdict(b), Some(MaliError::MixedPrecision));
}

#[test]
fn a_mediump_float_uniform_in_a_highp_shader_still_does() {
    let f = "precision highp float; uniform mediump vec4 u_a; uniform vec4 u_b; \
             void main(){ gl_FragColor = u_a * u_b; }";
    assert_eq!(verdict(f), Some(MaliError::MixedPrecision));
    /* beside an int uniform, the float one decides */
    let g = "precision highp float; uniform mediump vec4 u_a; uniform int u_n; \
             void main(){ vec4 c = u_a; if (u_n > 2) c = u_a * u_a; gl_FragColor = c; }";
    assert_eq!(verdict(g), Some(MaliError::MixedPrecision));
}

/// Case 80 meets no refusal at its int uniform: it compiles (byte-equal,
/// tests.rs `the_indexed_local_population_is_byte_equal_to_mesa_26_2_1`).
#[test]
fn case_80_compiles_past_the_int_uniform() {
    let src = include_str!("../../../../tools/mali/testdata/other_80_matdyn.frag");
    assert_eq!(verdict(src), None);
}

/// gl_test 226/227 negapi_uniformui(v)'s fragment shader
/// (driver/tools/pvrlab/gl_test_es3_negapi.inc `negapi_uni_fs_src`): a
/// mediump shader whose `ivec4` and `uvec4` uniforms are 32-bit words
/// (`S32_TO_F32`, `U32_TO_F32`), so the sums over their floats, the
/// widened fp16 `vec4_v` and the texel are fp32 (the look-up
/// `TEX_SINGLE .. .32.2d`), the colour narrowed at its store.
const NEGAPI_UNI_FS: &str = concat!(
    "#version 300 es\n",
    "precision mediump float;\n",
    "precision mediump int;\n",
    "precision mediump sampler2D;\n",
    "uniform vec4 vec4_v;\n",
    "uniform ivec4 ivec4_f;\n",
    "uniform uvec4 uvec4_f;\n",
    "uniform sampler2D sampler_f;\n",
    "out vec4 o_color;\n",
    "void main() {\n",
    "    o_color = vec4_v + vec4(ivec4_f) + vec4(uvec4_f) + texture(sampler_f, vec2(0.5));\n",
    "}\n",
);

/// Mesa 26.2.1's fragment program of that shader (its vertex shader
/// `#version 300 es / in vec4 a_pos; / void main() { gl_Position = a_pos; }`),
/// drawn on the drm-shim (tools/mali/drm_shim_ref.sh run, G610), its
/// trace's words (tools/mali/pan_ref_diff.py extract --draw): work
/// registers 32, preload 0x3000000000000000.
#[cfg(not(feature = "report-es2"))]
const NEGAPI_UNI_REF: [u64; 39] = [
    0x0090c000000b0084, // F16_TO_F32 r0, u2.w0.h0
    0x0090c100100b0084, // F16_TO_F32 r1, u2.w0.h1
    0x0090c200000b0085, // F16_TO_F32 r2, u2.w1.h0
    0x0090c300100b0085, // F16_TO_F32 r3, u2.w1.h1
    0x0090c40000090086, // S32_TO_F32 r4, u3.w0
    0x0090c50000090087, // S32_TO_F32 r5, u3.w1
    0x0090c60000090088, // S32_TO_F32 r6, u4.w0
    0x0090c70000090089, // S32_TO_F32 r7, u4.w1
    0x00a4c00000004440, // FADD.f32 r0, r0^, r4^
    0x00a4c10000004541, // FADD.f32 r1, r1^, r5^
    0x00a4c20000004642, // FADD.f32 r2, r2^, r6^
    0x00a4c30000004743, // FADD.f32 r3, r3^, r7^
    0x0090c4000019008a, // U32_TO_F32 r4, u5.w0
    0x0090c5000019008b, // U32_TO_F32 r5, u5.w1
    0x0090c6000019008c, // U32_TO_F32 r6, u6.w0
    0x0090c7000019008d, // U32_TO_F32 r7, u6.w1
    0x00a4c00000004440, // FADD.f32 r0, r0^, r4^
    0x00a4c10000004541, // FADD.f32 r1, r1^, r5^
    0x00a4c20000004642, // FADD.f32 r2, r2^, r6^
    0x00a4c30000004743, // FADD.f32 r3, r3^, r7^
    0x0091c4000000008e, // MOV.i32 r4, u7.w0
    0x0091c5000000008e, // MOV.i32 r5, u7.w0
    0x0091c6000000008f, // MOV.i32 r6, u7.w1
    0x0091c700000000c0, // MOV.i32 r7, 0x0
    0x092844b413c42046, // TEX_SINGLE.slot0.skip.reserved.32.2d.computed.wait0 @r4:r5:r6:r7, @r4:r5, [r6^:r7^]
    0x68a4c00000004440, // FADD.f32.discard r0, r0^, r4^
    0x00a4c10000004541, // FADD.f32 r1, r1^, r5^
    0x00a4c20000004642, // FADD.f32 r2, r2^, r6^
    0x00a4c30000004743, // FADD.f32 r3, r3^, r7^
    0x00a440100000c040, // FADD.f32 r0.h0, r0^, 0x0.neg
    0x00a441100000c041, // FADD.f32 r1.h0, r1^, 0x0.neg
    0x00a442100000c042, // FADD.f32 r2.h0, r2^, 0x0.neg
    0x40a443100000c043, // FADD.f32.wait0126 r3.h0, r3^, 0x0.neg
    0x087dbc0204ea037c, // ATEST.wait0 @r60, r60^, r3.h0, atest_datum.w0
    0x00a1c00000054140, // MKVEC.v2i16 r0, r0^.h0, r1^.h0
    0x48a1c10000054342, // MKVEC.v2i16.wait r1, r2^.h0, r3^.h0
    0x787f4004733c00f0, // BLEND.slot1.v4.f16.end @r0:r1, blend_descriptor_0.w0, r60, target:0x0
    0x0110f000000000c0, // IADD_IMM.i32 r48, 0x0, #0x0
    0x002fc1100000f1c0, // BRANCHZI.eq.absolute 0x0, blend_descriptor_0.w1
];

/// The compiled fragment words without the zero padding.
#[cfg(not(feature = "report-es2"))]
fn fs_words(src: &str) -> Vec<u64> {
    let mut w = compile_alone(SHC_STAGE_FRAGMENT, src).expect("the fragment shader compiles").code;
    while w.last() == Some(&0) {
        w.pop();
    }
    w
}

#[cfg(not(feature = "report-es2"))]
fn text(w: u64) -> String {
    let mut s = String::new();
    super::isa::describe_word(w, &mut s).expect("a Valhall word");
    s
}

/// gl_test 226/227's fragment shader compiles, byte-equal to Mesa's.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn negapi_uniformui_s_fragment_shader_is_byte_equal_to_mesa_26_2_1() {
    assert_eq!(verdict(NEGAPI_UNI_FS), None);
    let ours = fs_words(NEGAPI_UNI_FS);
    let diff: Vec<String> = (0..ours.len().max(NEGAPI_UNI_REF.len()))
        .filter(|&i| ours.get(i) != NEGAPI_UNI_REF.get(i))
        .map(|i| {
            let side = |w: Option<&u64>| w.map_or("(none)".into(), |&w| format!("{w:016x} {}", text(w)));
            format!("[{i:2}] ours {}\n     ref  {}", side(ours.get(i)), side(NEGAPI_UNI_REF.get(i)))
        })
        .collect();
    assert!(diff.is_empty(), "{} words ours, {} reference:\n{}", ours.len(), NEGAPI_UNI_REF.len(), diff.join("\n"));
}

/// The test's source is gl_test's own.
#[test]
fn negapi_uniformui_s_source_is_gl_test_s() {
    let inc = include_str!("../../../../driver/tools/pvrlab/gl_test_es3_negapi.inc");
    let body =
        inc.split("negapi_uni_fs_src[] =").nth(1).and_then(|t| t.split("\";").next()).expect("negapi_uni_fs_src");
    let lines: String =
        body.lines().filter_map(|l| l.trim().strip_prefix('"').map(|l| l.trim_end_matches('"'))).collect();
    assert_eq!(lines.replace("\\n", "\n"), NEGAPI_UNI_FS);
}
