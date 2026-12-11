// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the shadow look-ups' compiler family (`select/tex_shadow.rs`).
//!
//! dEQP-GLES3 `functional.texture.shadow.*` (es3fTextureShadowTests.cpp) samples a
//! `sampler2DShadow`, `samplerCubeShadow` or `sampler2DArrayShadow` with
//! `texture()`, and `shaders.texture_functions.*` adds the shadow forms of
//! `textureLod`, `textureProj*`, `textureGrad` and `*Offset`. On the GC7000
//! every one was refused at compile ("Failed to compile shader program", 432
//! cases of texture.shadow on the host, RC5). The look-up dispatcher
//! (`select/tex_es3.rs`) hands every `shadow: true` look-up, in any form, to
//! the shadow family first. This file pins what that family emits
//! (docs/notes/gc-shadow-compare.md 4.2): `texld` with the reference in SRC2,
//! `texldb` with a bias in SRC1 beside it, `texldlpcf` with a level in SRC1
//! beside it, and `texldgpcf` with the displaced coordinates in SRC1 and SRC2
//! and the reference in SRC0's w; one destination lane, `TEX_SWIZ` the
//! identity. The projective and offset forms stay refused, each by name.
//!
//! The reference compiler's words below (`etna_shc`, Mesa 26.2.1 etnaviv for
//! the GC7000UL) are transcribed from the listing plan #432's item
//! shadow-compiler took (its note section 4.4); `$ETNA_SHC` was not on the
//! node that wrote this file, so they were not taken again here
//! ("transcribed, not measured"). `texldgpcf` has no reference listing.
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
use yakogl::shaderc::online::vivante::build::RGROUP_TEMP;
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

/// es3fTextureShadowTests.cpp's fragment shader (glsTextureTestUtil's
/// program for a shadow sampler): the look-up's one lane is the red.
fn shadow_frag(sampler: &str, coord: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\nin highp {coord} v_texCoord;\n\
         uniform highp {sampler} u_sampler;\nuniform highp vec4 u_bias;\nuniform highp vec4 u_scale;\n\
         void main()\n{{\n    dEQP_FragColor = vec4(texture(u_sampler, v_texCoord), 0.0, 0.0, 1.0);\n}}\n"
    )
}

const D2: &str = "uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;";
const CUBE: &str = "uniform highp samplerCubeShadow u_sampler;\nin highp vec4 v_texCoord;";
const ARRAY: &str = "uniform highp sampler2DArrayShadow u_sampler;\nin highp vec4 v_texCoord;";

/// The texture instruction of a compiled program: exactly one.
fn the_look_up<'a>(name: &str, code: &'a [Instr]) -> &'a Instr {
    let tex: Vec<&Instr> = code.iter().filter(|i| i.get("TEX_ID").is_some()).collect();
    assert_eq!(tex.len(), 1, "{name}: one texture instruction in {:?}", names(code));
    tex[0]
}

fn names(code: &[Instr]) -> Vec<&'static str> {
    code.iter().map(|i| i.op().name).collect()
}

/// What every shadow look-up has: one destination lane (x), `TEX_SWIZ` the
/// identity, SRC0 a temporary, SRC2 in use.
fn one_lane_with_src2(name: &str, i: &Instr) {
    let dst = i.dst().expect("a destination");
    assert_eq!(dst.write_mask, 0x1, "{name}: one lane, x");
    assert_eq!(i.get("TEX_SWIZ"), Some(0xe4), "{name}: TEX_SWIZ the identity");
    assert!(i.src(0).is_some(), "{name}: SRC0, the coordinate");
    assert!(i.src(2).is_some(), "{name}: SRC2 in use");
}

/// The reference is SRC2, broadcast from the lane of SRC0's register that
/// holds it (`ref_lane` of the coordinate as GLSL wrote it).
fn src2_is_the_reference(name: &str, i: &Instr, ref_lane: usize) {
    let (c, r) = (i.src(0).unwrap(), i.src(2).unwrap());
    assert_eq!((r.group, r.reg), (c.group, c.reg), "{name}: SRC2 reads the coordinate's register");
    assert_eq!(r.swizzle, [c.swizzle[ref_lane]; 4], "{name}: SRC2 is the reference lane, broadcast");
}

/// `texture()` on the three shadow samplers of texture.shadow: `texld`, the
/// coordinate in SRC0 and its reference lane (z for 2D, w for cube and 2D
/// array) in SRC2, no SRC1.
#[test]
fn texture_shadow_2d_cube_2d_array_select_texld_with_the_reference_in_src2() {
    for (name, sampler, coord, ref_lane) in [
        ("texture.shadow 2d", "sampler2DShadow", "vec3", 2),
        ("texture.shadow cube", "samplerCubeShadow", "vec4", 3),
        ("texture.shadow 2d_array", "sampler2DArrayShadow", "vec4", 3),
    ] {
        let src = shadow_frag(sampler, coord);
        let code = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
        let i = the_look_up(name, &code);
        assert_eq!(i.op().name, "texld", "{name}");
        one_lane_with_src2(name, i);
        assert!(i.src(1).is_none(), "{name}: no SRC1");
        src2_is_the_reference(name, i, ref_lane);
    }
}

/// `textureLod` on `sampler2DShadow` (the only shadow `textureLod` of ES
/// 3.00), and `texture` of each shadow sampler in a vertex shader (level 0):
/// `texldlpcf`, the level in SRC1, the reference in SRC2.
#[test]
fn an_explicit_level_selects_texldlpcf() {
    let cases = [
        (
            "texturelod sampler2dshadow fragment",
            SHC_STAGE_FRAGMENT,
            frag(&format!("{D2}\nin mediump float v_lod;"), "textureLod(u_sampler, v_texCoord, v_lod), 0.0, 0.0, 1.0"),
            2,
        ),
        (
            "texturelod sampler2dshadow vertex",
            SHC_STAGE_VERTEX,
            vert(
                "uniform highp sampler2DShadow u_sampler;\nin highp vec3 a_in0;\nin mediump float a_in1;",
                "textureLod(u_sampler, a_in0, a_in1), 0.0, 0.0, 1.0",
            ),
            2,
        ),
        (
            "texture sampler2dshadow vertex",
            SHC_STAGE_VERTEX,
            vert(
                "uniform highp sampler2DShadow u_sampler;\nin highp vec3 a_in0;",
                "texture(u_sampler, a_in0), 0.0, 0.0, 1.0",
            ),
            2,
        ),
        (
            "texture samplercubeshadow vertex",
            SHC_STAGE_VERTEX,
            vert(
                "uniform highp samplerCubeShadow u_sampler;\nin highp vec4 a_in0;",
                "texture(u_sampler, a_in0), 0.0, 0.0, 1.0",
            ),
            3,
        ),
        (
            "texture sampler2darrayshadow vertex",
            SHC_STAGE_VERTEX,
            vert(
                "uniform highp sampler2DArrayShadow u_sampler;\nin highp vec4 a_in0;",
                "texture(u_sampler, a_in0), 0.0, 0.0, 1.0",
            ),
            3,
        ),
    ];
    for (name, stage, src, ref_lane) in &cases {
        let code = compile(*stage, src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
        let i = the_look_up(name, &code);
        assert_eq!(i.op().name, "texldlpcf", "{name}");
        one_lane_with_src2(name, i);
        assert!(i.src(1).is_some(), "{name}: the level in SRC1");
        src2_is_the_reference(name, i, *ref_lane);
    }
}

/// `texture(s, P, bias)` on `sampler2DShadow` and `samplerCubeShadow`:
/// `texldb`, the bias in SRC1, the reference in SRC2 (Mesa's `txb`, and the
/// reference listing below).
#[test]
fn a_bias_selects_texldb_with_the_reference_in_src2() {
    for (name, decl, ref_lane) in [("texture sampler2dshadow_bias", D2, 2), ("texture samplercubeshadow_bias", CUBE, 3)]
    {
        let src = frag(
            &format!("{decl}\nin mediump float v_lodBias;"),
            "texture(u_sampler, v_texCoord, v_lodBias), 0.0, 0.0, 1.0",
        );
        let code = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
        let i = the_look_up(name, &code);
        assert_eq!(i.op().name, "texldb", "{name}");
        one_lane_with_src2(name, i);
        assert!(i.src(1).is_some(), "{name}: the bias in SRC1");
        src2_is_the_reference(name, i, ref_lane);
    }
}

/// `textureGrad` on the three shadow samplers: `texldgpcf`, the reference in
/// SRC0's w, and SRC1 and SRC2 the coordinate displaced by each derivative
/// (Mesa's `legalize_txd_derivatives` and `legalize_txd_comparator`): two
/// `add`s make them, each into a temporary of its own.
#[test]
fn a_gradient_selects_texldgpcf_with_the_reference_in_w() {
    for (name, decl, grad, ref_lane) in [
        ("texturegrad sampler2dshadow", D2, "vec2", 2),
        ("texturegrad samplercubeshadow", CUBE, "vec3", 3),
        ("texturegrad sampler2darrayshadow", ARRAY, "vec2", 3),
    ] {
        let src = frag(
            &format!("{decl}\nin mediump {grad} v_gradX;\nin mediump {grad} v_gradY;"),
            "textureGrad(u_sampler, v_texCoord, v_gradX, v_gradY), 0.0, 0.0, 1.0",
        );
        let code = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
        let i = the_look_up(name, &code);
        assert_eq!(i.op().name, "texldgpcf", "{name}");
        one_lane_with_src2(name, i);
        let (c, dx, dy) = (i.src(0).unwrap(), i.src(1).expect("SRC1"), i.src(2).unwrap());
        assert_eq!(c.group, RGROUP_TEMP, "{name}: the coordinate in a temporary");
        /* The reference in w: the lane GLSL put it in, read once more for a
         * 2D coordinate (xyzz). */
        assert_eq!(c.swizzle[3], c.swizzle[ref_lane], "{name}: SRC0's w is the reference");
        for (slot, d) in [("SRC1", dx), ("SRC2", dy)] {
            assert_eq!(d.group, RGROUP_TEMP, "{name}: {slot} a temporary");
            assert_ne!(d.reg, c.reg, "{name}: {slot} is not the coordinate");
            assert!(
                code.iter().any(|a| a.op().name == "add" && a.dst().is_some_and(|t| u16::from(t.reg) == d.reg)),
                "{name}: an `add` makes {slot}: {:?}",
                names(&code)
            );
        }
        assert_ne!(dx.reg, dy.reg, "{name}: two displaced coordinates");
    }
}

/// The reference compiler's words for the note's probe shaders (transcribed
/// from plan #432's listing, not measured here), and what this compiler
/// emits for the same look-up: the same opcode, the same slots in use, SRC2's
/// first lane the reference, `TEX_SWIZ` the identity. (The reference writes
/// all four lanes and reads its reference from the uniform; here one lane is
/// written and SRC2 reads the coordinate's temporary.)
#[test]
fn the_reference_compiler_s_words_have_the_same_opcode_and_slots() {
    let probes: [(&str, [u32; 4], &str, String, usize); 4] = [
        (
            "texture 2d",
            [0x07811018, 0x39001f20, 0x00000000, 0x20000008],
            "texld",
            "o = texture(s, vec3(uv, u_ref));".into(),
            2,
        ),
        (
            "textureLod 2d",
            [0x0781102f, 0x39001f20, 0x00010040, 0x2000000f],
            "texldlpcf",
            "o = textureLod(s, vec3(uv, u_ref), 0.0);".into(),
            2,
        ),
        (
            "texture cube",
            [0x07811018, 0x39001f20, 0x00000000, 0x20004008],
            "texld",
            "o = texture(c, vec4(uv, 0.3, u_ref));".into(),
            3,
        ),
        (
            "texture 2d bias",
            [0x07811019, 0x39001f20, 0x03f80040, 0x2000000f],
            "texldb",
            "o = texture(s, vec3(uv, u_ref), 1.0);".into(),
            2,
        ),
    ];
    for (name, words, op, body, ref_lane) in probes {
        let r = decode_instr(&words).expect("the reference's words decode");
        assert_eq!(r.op().name, op, "{name}: the reference's opcode");
        assert_eq!(r.get("TEX_SWIZ"), Some(0xe4), "{name}: the reference's TEX_SWIZ");
        let src = format!(
            "#version 300 es\nprecision highp float;\nuniform highp sampler2DShadow s;\n\
             uniform highp samplerCubeShadow c;\nin vec2 uv;\nuniform float u_ref;\nout float o;\n\
             void main()\n{{\n    {body}\n}}\n"
        );
        let code = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
        let i = the_look_up(name, &code);
        assert_eq!(i.op().name, op, "{name}: our opcode");
        assert_eq!(i.get("TEX_SWIZ"), r.get("TEX_SWIZ"), "{name}: TEX_SWIZ");
        for n in 0..3 {
            assert_eq!(i.src(n).is_some(), r.src(n).is_some(), "{name}: SRC{n} in use");
        }
        let (c, s2) = (i.src(0).unwrap(), i.src(2).unwrap());
        assert_eq!(s2.swizzle[0], c.swizzle[ref_lane], "{name}: SRC2's first lane is the reference");
    }
}

/// Every case compiles to the refusal named `text`, in the log by name.
fn refused(cases: &[(&str, u32, String)], text: &str) {
    for (name, stage, src) in cases {
        match compile(*stage, src) {
            Ok(code) => panic!("{name}: compiled ({:?}); expected the refusal {text:?}", names(&code)),
            Err(log) => assert!(log.contains(text), "{name}: refused, but not by this family: {log}\n{src}"),
        }
    }
}

/// The family's refusals, as `select/tex_shadow.rs` words them.
const SHADOW_PROJ_NOT_SELECTED: &str = "a GC7000 projective shadow look-up is not selected yet";
const SHADOW_OFFSET_NOT_SELECTED: &str = "a GC7000 shadow look-up with an offset is not selected yet";

/// The projective forms reach the shadow family before the divide the
/// projective family does, so they stay refused by name; a projective form
/// with an offset too is refused as projective (checked first).
#[test]
fn a_projective_shadow_look_up_is_refused_by_name() {
    let p4 = "uniform highp sampler2DShadow u_sampler;\nin highp vec4 v_texCoord;";
    let cases = [
        (
            "textureproj sampler2dshadow",
            SHC_STAGE_FRAGMENT,
            frag(p4, "textureProj(u_sampler, v_texCoord), 0.0, 0.0, 1.0"),
        ),
        (
            "textureprojlod sampler2dshadow",
            SHC_STAGE_FRAGMENT,
            frag(
                &format!("{p4}\nin mediump float v_lod;"),
                "textureProjLod(u_sampler, v_texCoord, v_lod), 0.0, 0.0, 1.0",
            ),
        ),
        (
            "textureprojlodoffset sampler2dshadow",
            SHC_STAGE_FRAGMENT,
            frag(
                &format!("{p4}\nin mediump float v_lod;"),
                "textureProjLodOffset(u_sampler, v_texCoord, v_lod, ivec2(7, -8)), 0.0, 0.0, 1.0",
            ),
        ),
    ];
    refused(&cases, SHADOW_PROJ_NOT_SELECTED);
}

/// The offset forms, every one dEQP's texture_functions has for a shadow
/// sampler, are refused by name.
#[test]
fn a_shadow_look_up_with_an_offset_is_refused_by_name() {
    let cases = [
        (
            "textureoffset sampler2dshadow",
            SHC_STAGE_FRAGMENT,
            frag(D2, "textureOffset(u_sampler, v_texCoord, ivec2(-8, 7)), 0.0, 0.0, 1.0"),
        ),
        (
            "texturelodoffset sampler2dshadow",
            SHC_STAGE_FRAGMENT,
            frag(
                &format!("{D2}\nin mediump float v_lod;"),
                "textureLodOffset(u_sampler, v_texCoord, v_lod, ivec2(-8, 7)), 0.0, 0.0, 1.0",
            ),
        ),
        (
            "texturegradoffset sampler2dshadow",
            SHC_STAGE_FRAGMENT,
            frag(
                &format!("{D2}\nin mediump vec2 v_gradX;\nin mediump vec2 v_gradY;"),
                "textureGradOffset(u_sampler, v_texCoord, v_gradX, v_gradY, ivec2(-8, 7)), 0.0, 0.0, 1.0",
            ),
        ),
    ];
    refused(&cases, SHADOW_OFFSET_NOT_SELECTED);
}
