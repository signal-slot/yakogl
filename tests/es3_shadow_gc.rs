// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the shadow look-ups' compiler family (`select/tex_shadow.rs`).
//!
//! dEQP-GLES3 `functional.texture.shadow.*` (es3fTextureShadowTests.cpp) samples a
//! `sampler2DShadow`, `samplerCubeShadow` or `sampler2DArrayShadow` with
//! `texture()`, and `shaders.texture_functions.*` adds the shadow forms of
//! `textureLod`, `textureProj*`, `textureGrad` and `*Offset`. On the GC7000
//! every one is refused at compile ("Failed to compile shader program", 432
//! cases of texture.shadow on the host, RC5). The look-up dispatcher
//! (`select/tex_es3.rs`) hands every `shadow: true` look-up, in any form, to
//! the shadow family first; this file pins that family's forms. Today they
//! are refused by the family's name; the item that selects them (texld with
//! the reference in SRC2, texldlpcf, texldgpcf; docs/notes/gc-shadow-compare.md)
//! turns these into "compiles, and emits <opcode> with these operands".
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_shadow_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use std::sync::{Mutex, MutexGuard};

use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets:
/// one compile, and the reads of its result, at a time.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static COMPILING: Mutex<()> = Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// Compile one stage through `SHC_ONLINE`, the path glCompileShader takes:
/// the decoded instructions' names, or the compile log.
fn compile(stage: u32, src: &str) -> Result<Vec<&'static str>, String> {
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
    Ok(words.chunks(4).map(|c| decode_instr(&c.try_into().unwrap()).expect("decodes").op().name).collect())
}

/// A dEQP-shaped fragment shader: `decl` the sampler's and the varyings'
/// declarations, `look` the look-up, whose result is scaled and biased as
/// es3fShaderTextureFunctionTests.cpp's fragment cases do.
fn frag(decl: &str, look: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n{decl}\nuniform highp vec4 u_scale;\n\
         uniform highp vec4 u_bias;\nvoid main()\n{{\n    o_color = vec4({look}) * u_scale + u_bias;\n}}\n"
    )
}

/// The vertex form of the same case: the look-up's result is the varying
/// the fragment shader writes out.
fn vert(decl: &str, look: &str) -> String {
    format!(
        "#version 300 es\nin highp vec4 a_position;\nout mediump vec4 v_color;\n{decl}\nuniform highp vec4 u_scale;\n\
         uniform highp vec4 u_bias;\nvoid main()\n{{\n    gl_Position = a_position;\n    \
         v_color = vec4({look}) * u_scale + u_bias;\n}}\n"
    )
}

/// Every case compiles to the refusal named `text`, in the log by name.
fn refused(cases: &[(&str, u32, String)], text: &str) {
    for (name, stage, src) in cases {
        match compile(*stage, src) {
            Ok(code) => panic!("{name}: compiled ({code:?}); expected the refusal {text:?}"),
            Err(log) => assert!(log.contains(text), "{name}: refused, but not by this family: {log}\n{src}"),
        }
    }
}

/// The family's refusal, as `select/tex_shadow.rs` words it.
const SHADOW_NOT_SELECTED: &str = "a GC7000 shadow look-up is not selected yet";

/// The shadow family's forms, fragment and vertex, as dEQP writes them.
#[test]
fn every_shadow_form_is_refused_by_the_shadow_family() {
    let cases = [
        ("texture.shadow 2d", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;", "texture(u_sampler, v_texCoord), 0.0, 0.0, 1.0")),
        ("texture.shadow cube", SHC_STAGE_FRAGMENT, frag("uniform highp samplerCubeShadow u_sampler;\nin highp vec4 v_texCoord;", "texture(u_sampler, v_texCoord), 0.0, 0.0, 1.0")),
        ("texture.shadow 2d_array", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DArrayShadow u_sampler;\nin highp vec4 v_texCoord;", "texture(u_sampler, v_texCoord), 0.0, 0.0, 1.0")),
        ("texture sampler2dshadow_bias", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;\nin mediump float v_lodBias;", "texture(u_sampler, v_texCoord, v_lodBias), 0.0, 0.0, 1.0")),
        ("textureproj sampler2dshadow", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DShadow u_sampler;\nin highp vec4 v_texCoord;", "textureProj(u_sampler, v_texCoord), 0.0, 0.0, 1.0")),
        ("texturelod sampler2dshadow", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;\nin mediump float v_lod;", "textureLod(u_sampler, v_texCoord, v_lod), 0.0, 0.0, 1.0")),
        ("textureoffset sampler2dshadow", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;", "textureOffset(u_sampler, v_texCoord, ivec2(-8, 7)), 0.0, 0.0, 1.0")),
        ("texturegrad sampler2dshadow", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;\nin mediump vec3 v_gradX;\nin mediump vec3 v_gradY;", "textureGrad(u_sampler, v_texCoord, v_gradX.xy, v_gradY.xy), 0.0, 0.0, 1.0")),
        ("textureprojlodoffset sampler2dshadow", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DShadow u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lod;", "textureProjLodOffset(u_sampler, v_texCoord, v_lod, ivec2(7, -8)), 0.0, 0.0, 1.0")),
        ("texture sampler2dshadow vertex", SHC_STAGE_VERTEX, vert("uniform highp sampler2DShadow u_sampler;\nin highp vec3 a_in0;", "texture(u_sampler, a_in0), 0.0, 0.0, 1.0")),
        ("texturelod sampler2dshadow vertex", SHC_STAGE_VERTEX, vert("uniform highp sampler2DShadow u_sampler;\nin highp vec3 a_in0;\nin mediump float a_in1;", "textureLod(u_sampler, a_in0, a_in1), 0.0, 0.0, 1.0")),
    ];
    refused(&cases, SHADOW_NOT_SELECTED);
}
