// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): `textureSize(s, lod)` at a level that is not a literal 0.
//!
//! dEQP-GLES3 `functional.shaders.texture_functions.texturesize.*`
//! (es3fShaderTextureFunctionTests.cpp, `TextureSizeCase`) reads the size of
//! one level through a `uniform highp int u_lod`, in a vertex and a fragment
//! shader, for `sampler2D`, `samplerCube`, `sampler2DArray` and `sampler3D`
//! (and their integer and shadow forms). The Vivante selector refused every
//! level but a literal 0 ("textureSize at a level other than a literal 0 is
//! not selected yet"), so every case failed to compile (rule
//! tools/cts/x2-gles3-families/gc-texfunc-texturesize-level.txt).
//!
//! `Sel::tex_size_at_level` now selects it as Mesa's nir_lower_tex
//! `lower_txs_lod` lowers it: the base size from the driver register
//! (`SHC_VIV_CONST_TEXTURE_WIDTH` / `_HEIGHT` / `_DEPTH`), shifted right by
//! the level and kept at least 1, a 2D array's layer count unshifted. The
//! shift amounts are `lod & [~0, ~0, m, 0]` (m = ~0 for a volume, 0 for an
//! array), so the sequence is `and`, `rshift`, and `imax`'s lowering. This
//! file pins that every shape compiles and that sequence's words.
//!
//! HOST-ONLY: what the compiler emits, decoded; the values are not run here
//! (no Vivante ISA interpreter on the host). The base size the sequence
//! starts from is the register `textureSize(s, 0)` has read since before
//! this change.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texturesize_level_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use std::sync::{Mutex, MutexGuard};

use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets:
/// one compile, and the reads of its result, at a time.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static COMPILING: Mutex<()> = Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// Compile one stage through `SHC_ONLINE`, the path glCompileShader takes:
/// the decoded instructions, or the compile log.
fn compile(stage: u32, src: &str) -> Result<Vec<Instr>, String> {
    let _serial = one_at_a_time();
    forget_compiled();
    let text = std::ffi::CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as core::ffi::c_char; 512];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect());
    }
    // SAFETY: the record's code, `usc_dw` dwords, alive until the next compile.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    Ok(words.chunks(4).map(|c| decode_instr(&c.try_into().unwrap()).expect("decodes")).collect())
}

fn names(code: &[Instr]) -> Vec<&'static str> {
    code.iter().map(|i| i.op().name).collect()
}

/// The four samplers of the texturesize group, the vector the size is, and
/// the zero lanes that fill it out to a vec4.
const SHAPES: [(&str, &str, &str, &str); 4] = [
    ("2d", "sampler2D", "ivec2", "0, 1"),
    ("cube", "samplerCube", "ivec2", "0, 1"),
    ("2d_array", "sampler2DArray", "ivec3", "1"),
    ("3d", "sampler3D", "ivec3", "1"),
];

/// dEQP's fragment case: the level a uniform, the size written as a colour.
fn frag(sampler: &str, ty: &str, pad: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\nuniform highp {sampler} u_sampler;\n\
         uniform highp int u_lod;\nvoid main()\n{{\n    {ty} s = textureSize(u_sampler, u_lod);\n    \
         o_color = vec4(vec4(s, {pad}) / 255.0);\n}}\n"
    )
}

/// The vertex form: the size is the varying.
fn vert(sampler: &str, ty: &str, pad: &str) -> String {
    format!(
        "#version 300 es\nin highp vec4 a_position;\nout mediump vec4 v_color;\nuniform highp {sampler} u_sampler;\n\
         uniform highp int u_lod;\nvoid main()\n{{\n    gl_Position = a_position;\n    \
         {ty} s = textureSize(u_sampler, u_lod);\n    v_color = vec4(vec4(s, {pad}) / 255.0);\n}}\n"
    )
}

/// What a non-literal level adds: the shift amounts masked (`and`), the
/// shift (`rshift`), and the clamp to 1 (`imax`, a compare and a select).
fn has_the_level_sequence(name: &str, code: &[Instr]) {
    let n = names(code);
    for op in ["and", "rshift", "select"] {
        assert!(n.contains(&op), "{name}: `{op}` in {n:?}");
    }
    let shift = n.iter().position(|o| *o == "rshift").unwrap();
    let and = n.iter().position(|o| *o == "and").unwrap();
    assert!(and < shift, "{name}: the amounts are masked before the shift: {n:?}");
    assert!(n[shift..].contains(&"select"), "{name}: the clamp follows the shift: {n:?}");
}

#[test]
fn a_uniform_level_compiles_in_both_stages_for_every_sampler() {
    for (name, sampler, ty, pad) in SHAPES {
        for (stage_name, stage, src) in [
            ("fragment", SHC_STAGE_FRAGMENT, frag(sampler, ty, pad)),
            ("vertex", SHC_STAGE_VERTEX, vert(sampler, ty, pad)),
        ] {
            let what = format!("texturesize {name} {stage_name}");
            let code = compile(stage, &src).unwrap_or_else(|log| panic!("{what}: refused: {log}\n{src}"));
            has_the_level_sequence(&what, &code);
            assert!(
                code.iter().all(|i| i.get("TEX_ID").is_none()),
                "{what}: the size is arithmetic, not a look-up: {:?}",
                names(&code)
            );
        }
    }
}

/// The integer and shadow samplers of the group read the same register.
#[test]
fn integer_and_shadow_samplers_compile_too() {
    for (sampler, ty, pad) in [
        ("isampler2D", "ivec2", "0, 1"),
        ("usampler3D", "ivec3", "1"),
        ("isampler2DArray", "ivec3", "1"),
        ("usamplerCube", "ivec2", "0, 1"),
        ("sampler2DShadow", "ivec2", "0, 1"),
        ("samplerCubeShadow", "ivec2", "0, 1"),
        ("sampler2DArrayShadow", "ivec3", "1"),
    ] {
        let src = frag(sampler, ty, pad);
        let code = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|log| panic!("{sampler}: refused: {log}\n{src}"));
        has_the_level_sequence(sampler, &code);
    }
}

/// A literal 0 keeps its one `mov` of the driver register: nothing of the
/// level sequence.
#[test]
fn a_literal_zero_level_is_unchanged() {
    let src = "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\nuniform highp sampler2D u_sampler;\n\
               void main()\n{\n    o_color = vec4(vec2(textureSize(u_sampler, 0)) / 255.0, 0.0, 1.0);\n}\n";
    let code = compile(SHC_STAGE_FRAGMENT, src).unwrap_or_else(|log| panic!("refused: {log}"));
    let n = names(&code);
    assert!(!n.contains(&"rshift"), "level 0 is the base size: {n:?}");
}
