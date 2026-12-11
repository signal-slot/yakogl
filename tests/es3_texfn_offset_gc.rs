// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the offset look-ups' compiler family (`select/tex_offset.rs`).
//!
//! dEQP-GLES3 `shaders.texture_functions.{textureoffset,texturelodoffset,
//! texturegradoffset,texelfetchoffset}.*` (es3fShaderTextureFunctionTests.cpp)
//! add a constant texel offset to the coordinate; on the GC7000 every one is
//! refused at compile (RC13). The look-up dispatcher (`select/tex_es3.rs`)
//! hands every float, non-shadow, non-projective look-up with an offset,
//! `texelFetchOffset` included, to the offset family (the projective offset
//! forms reach it through the projective family). Today it refuses by the
//! family's name; the item that selects it turns these into "compiles, and
//! emits <opcode> with these operands".
//!
//! Also pinned: `texelFetch` without an offset still compiles to `txf`.
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texfn_offset_gc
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

/// The family's refusal, as `select/tex_offset.rs` words it.
const OFFSET_NOT_SELECTED: &str = "a GC7000 offset look-up (textureOffset, texelFetchOffset) is not selected yet";

/// The offset forms, fragment and vertex, as dEQP writes them.
#[test]
fn every_offset_form_is_refused_by_the_offset_family() {
    let cases = [
        ("textureoffset sampler2d_float_fragment", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;", "textureOffset(u_sampler, v_texCoord.xy, ivec2(-8, 7))")),
        ("textureoffset sampler2d_bias_float", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lodBias;", "textureOffset(u_sampler, v_texCoord.xy, ivec2(7, -8), v_lodBias)")),
        ("textureoffset sampler3d_float_fragment", SHC_STAGE_FRAGMENT, frag("uniform highp sampler3D u_sampler;\nin highp vec4 v_texCoord;", "textureOffset(u_sampler, v_texCoord.xyz, ivec3(-8, 7, 3))")),
        ("texturelodoffset sampler2darray_float_fragment", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2DArray u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lod;", "textureLodOffset(u_sampler, v_texCoord.xyz, v_lod, ivec2(-8, 7))")),
        ("texturegradoffset sampler2d_float_fragment", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;\nin mediump vec3 v_gradX;\nin mediump vec3 v_gradY;", "textureGradOffset(u_sampler, v_texCoord.xy, v_gradX.xy, v_gradY.xy, ivec2(-8, 7))")),
        ("texelfetchoffset sampler2d_float_fragment", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;\nflat in mediump int v_lod;", "texelFetchOffset(u_sampler, ivec2(v_texCoord.xy), v_lod, ivec2(-8, 7))")),
        ("texelfetchoffset sampler3d_float_fragment", SHC_STAGE_FRAGMENT, frag("uniform highp sampler3D u_sampler;\nin highp vec4 v_texCoord;", "texelFetchOffset(u_sampler, ivec3(v_texCoord.xyz), 0, ivec3(7, -8, 3))")),
        ("texturelodoffset sampler2d_float_vertex", SHC_STAGE_VERTEX, vert("uniform highp sampler2D u_sampler;\nin highp vec4 a_in0;\nin mediump float a_in1;", "textureLodOffset(u_sampler, a_in0.xy, a_in1, ivec2(7, -8))")),
    ];
    refused(&cases, OFFSET_NOT_SELECTED);
}

/// The shape the plain path already selects is not the family"s: it still
/// compiles, to `txf`.
#[test]
fn the_shape_selected_today_still_compiles() {
    let src = frag(
        "uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;",
        "texelFetch(u_sampler, ivec2(v_texCoord.xy), 0)",
    );
    let code = compile(SHC_STAGE_FRAGMENT, &src)
        .unwrap_or_else(|log| panic!("texelfetch sampler2d_float_fragment: refused: {log}"));
    assert!(code.contains(&"txf"), "texelfetch sampler2d_float_fragment: no txf in {code:?}");
}
