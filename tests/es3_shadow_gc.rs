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
//! The module `through_the_gl_core` at the end (plan #432, item
//! shadow-compiler, which took that listing) adds what the cases above do not
//! hold: the programs dEQP builds for texture.shadow (glsTextureTestUtil.cpp,
//! PROGRAM_2D_SHADOW / CUBE_SHADOW / 2D_ARRAY_SHADOW) compiled and linked
//! through the GL core on the Vivante back end, a refused form's name in the
//! shader log there, the fields of the reference's words (destination mask,
//! SRC2's register and first lane), a shadow sampler beside a plain one (a
//! unit each, the plain look-up's words unchanged) and the 128-bit variant's
//! refusal of a shadow look-up.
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

/// Plan #432's cases of the same family (docs/notes/gc-shadow-compare.md 4.4
/// and cases 7-10 of its section 5): the fields of each look-up read from the
/// compiled words, and dEQP's texture.shadow programs through the GL core on
/// the Vivante back end. Its own `compile` leaves the lock to the test, which
/// holds it over the reads of the result too.
mod through_the_gl_core {
    use super::{one_at_a_time, SHADOW_PROJ_NOT_SELECTED};
    use core::ffi::{c_char, c_void, CStr};
    use std::collections::BTreeMap;
    use std::ffi::CString;
    use std::sync::Mutex;
    use yakogl::gl::consts::*;
    use yakogl::gl::program::*;
    use yakogl::gl::shader::*;
    use yakogl::gl::state::*;
    use yakogl::gl::types::*;
    use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
    use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
    use yakogl::shaderc::online::vivante::decode::decode_instr;
    use yakogl::shaderc::online::vivante::isa::Instr;
    use yakogl::shaderc::{
        release_shader, wide128_sensitivity, wide128_variant, LodKey, ShcShader, Wide128Planes, SHC_STAGE_FRAGMENT,
        SHC_STAGE_VERTEX,
    };

    /* ---- the compiler, as the GL core calls it ------------------------------ */

    fn text(log: &[c_char]) -> String {
        log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
    }

    /// The shader object's compile of `src`, or the refusal's log.
    fn try_compile(stage: u32, src: &str) -> Result<ShcShader, String> {
        let src = CString::new(src).unwrap();
        let mut sh = ShcShader::ZERO;
        let mut log = [0 as c_char; 512];
        let compile = SHC_ONLINE.compile.expect("the online back end compiles");
        // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
        let rc = unsafe { compile(stage, src.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
        if rc == 0 {
            Ok(sh)
        } else {
            Err(text(&log))
        }
    }

    fn compile(stage: u32, src: &str) -> ShcShader {
        try_compile(stage, src).unwrap_or_else(|log| panic!("does not compile: {log}\n{src}"))
    }

    fn decoded(words: &[u32]) -> Vec<Instr> {
        words.chunks(4).map(|c| decode_instr(&c.try_into().unwrap()).expect("decodes")).collect()
    }

    /// The look-ups of `words`, in program order.
    fn lookups(words: &[u32]) -> Vec<Instr> {
        decoded(words).into_iter().filter(|i| i.op().name.starts_with("tex") || i.op().name == "txf").collect()
    }

    /// The fields of one look-up this test reads. The positions are the ISA
    /// table's (`isa_tables.rs`, from Mesa's etnaviv.xml): `DST` is the
    /// addressing mode (3 bits), the register (7) and the write mask (4);
    /// an `#instruction-src` is the swizzle (8 bits, two per lane), negate and
    /// absolute.
    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    struct Lookup {
        name: &'static str,
        unit: u32,
        /// The destination's write mask, bit 0 = x.
        dst_mask: u32,
        /// `TEX_SWIZ`, the sampled lane each destination lane takes.
        tex_swiz: [u32; 4],
        /// (register group, register, swizzle) of SRC0, the coordinate.
        src0: (u32, u32, [u32; 4]),
        /// The same of SRC1 when the instruction reads one.
        src1: Option<(u32, u32, [u32; 4])>,
        /// The same of SRC2 when the instruction reads one, with its negate and
        /// absolute bits.
        src2: Option<(u32, u32, [u32; 4], u32)>,
    }

    fn lanes(sw: u32) -> [u32; 4] {
        [sw & 3, (sw >> 2) & 3, (sw >> 4) & 3, (sw >> 6) & 3]
    }

    /// Register group 7 is an immediate: its "swizzle" bits are the value's.
    const RGROUP_TEMP: u32 = 0;
    const RGROUP_UNIFORM: u32 = 2;
    const RGROUP_IMMED: u32 = 7;

    fn lookup(i: &Instr) -> Lookup {
        let f = |n: &str| i.get(n).unwrap_or_else(|| panic!("{} has no {n}", i.op().name));
        /* `texldlpcf` and `texldl` pin their USE bits in the opcode's own bits
         * (no field); `texld` has SRC2_USE as a field and no SRC1 at all */
        let src1 = match i.op().name {
            "texld" => None,
            _ => Some((f("SRC1_RGROUP"), f("SRC1_REG"), lanes(f("SRC1") & 0xff))),
        };
        let src2_used = match i.op().name {
            "texldlpcf" => true,
            "texldl" => false,
            _ => i.get("SRC2_USE") == Some(1),
        };
        Lookup {
            name: i.op().name,
            unit: f("TEX_ID"),
            dst_mask: (f("DST") >> 10) & 0xf,
            tex_swiz: lanes(f("TEX_SWIZ")),
            src0: (f("SRC0_RGROUP"), f("SRC0_REG"), lanes(f("SRC0") & 0xff)),
            src1,
            src2: src2_used.then(|| (f("SRC2_RGROUP"), f("SRC2_REG"), lanes(f("SRC2") & 0xff), f("SRC2") >> 8)),
        }
    }

    /// The one look-up of a compiled stage.
    fn the_lookup(sh: &ShcShader) -> Lookup {
        let l = lookups(sh.usc_words());
        assert_eq!(l.len(), 1, "one look-up: {:?}", l.iter().map(|i| i.op().name).collect::<Vec<_>>());
        lookup(&l[0])
    }

    fn fs(decl: &str, body: &str) -> String {
        format!(
            "#version 300 es\nprecision highp float;\nin vec3 uv;\nuniform highp float u_ref;\nuniform highp float u_lod;\n\
             {decl}\nout highp vec4 o;\nvoid main() {{ {body} }}\n"
        )
    }

    /// What every selected shadow look-up has, whatever the registers: SRC2 in
    /// use and reading ONE lane without a modifier (the reference, broadcast,
    /// so it is SRC2's first lane, where the reference compiler puts it), one
    /// destination lane, and that lane taking x of what the texture engine
    /// returns.
    fn is_a_shadow_lookup(l: &Lookup, what: &str) {
        let (group, _, sw, modifiers) = l.src2.unwrap_or_else(|| panic!("{what}: the reference is in SRC2: {l:?}"));
        assert_ne!(group, RGROUP_IMMED, "{what}: a register here (the test's reference is a uniform)");
        assert!(sw.iter().all(|c| *c == sw[0]), "{what}: SRC2 reads one lane, broadcast: {l:?}");
        assert_eq!(modifiers, 0, "{what}: no negate, no absolute on the reference");
        assert_eq!(l.dst_mask.count_ones(), 1, "{what}: one lane written: {l:?}");
        let lane = l.dst_mask.trailing_zeros() as usize;
        assert_eq!(l.tex_swiz[lane], 0, "{what}: the written lane takes x: {l:?}");
    }

    /// (sampler, the look-up's coordinate, the reference's lane, what SRC0 must
    /// still carry beside it)
    const KINDS: [(&str, &str, usize, usize); 3] = [
        ("sampler2DShadow", "vec3(uv.xy, u_ref)", 2, 2),
        ("samplerCubeShadow", "vec4(uv, u_ref)", 3, 3),
        ("sampler2DArrayShadow", "vec4(uv, u_ref)", 3, 3),
    ];

    /// Case 7: `texture()` on each shadow sampler is one `texld` on the
    /// sampler's unit with the reference lane of the coordinate in SRC2; the
    /// coordinate stays whole in SRC0 (a cube's three lanes, an array's layer).
    #[test]
    fn texture_is_one_texld_with_the_reference_lane_in_src2() {
        let _g = one_at_a_time();
        forget_compiled();
        for (sampler, coord, ref_lane, coord_lanes) in KINDS {
            let sh = compile(
                SHC_STAGE_FRAGMENT,
                &fs(&format!("uniform highp {sampler} s;"), &format!("o = vec4(texture(s, {coord}));")),
            );
            let l = the_lookup(&sh);
            assert_eq!(l.name, "texld", "{sampler}");
            assert_eq!(l.unit, 0, "{sampler}: TEX_ID is the sampler's unit");
            assert_eq!(l.src1, None, "{sampler}: texld has no SRC1");
            is_a_shadow_lookup(&l, sampler);
            /* the coordinate was built in one register: SRC0 reads its lanes in
             * order and SRC2 the lane after them, of the same register */
            let (g0, r0, sw0) = l.src0;
            let (g2, r2, sw2, _) = l.src2.unwrap();
            assert_eq!((g2, r2), (g0, r0), "{sampler}: the reference is a lane of the coordinate's register: {l:?}");
            assert_eq!(sw2, [sw0[ref_lane]; 4], "{sampler}: lane {ref_lane} of the coordinate: {l:?}");
            for c in 0..coord_lanes {
                assert_ne!(sw0[c], sw0[ref_lane], "{sampler}: coordinate lane {c} is not the reference's: {l:?}");
            }
            release_shader(&sh);
        }
    }

    /// Case 7, the explicit level: `textureLod` is one `texldlpcf`, the level in
    /// SRC1 and the reference in SRC2. ES 3.00 has `textureLod` for
    /// `sampler2DShadow` only. A vertex stage's `texture()` is the same
    /// instruction at level 0 (no derivatives there: ES 3.00 section 8.8).
    #[test]
    fn texture_lod_is_one_texldlpcf_with_the_level_in_src1() {
        let _g = one_at_a_time();
        forget_compiled();
        let sh = compile(
            SHC_STAGE_FRAGMENT,
            &fs("uniform highp sampler2DShadow s;", "o = vec4(textureLod(s, vec3(uv.xy, u_ref), u_lod));"),
        );
        let l = the_lookup(&sh);
        assert_eq!(l.name, "texldlpcf");
        assert_eq!(l.unit, 0);
        is_a_shadow_lookup(&l, "textureLod");
        /* a look-up's operands are temporaries on this compiler
         * (`legalise_operands`): the level is copied into a register of its
         * own, which is not the coordinate's */
        let ((g0, r0, sw0), (g2, r2, sw2, _)) = (l.src0, l.src2.unwrap());
        let (g1, r1, _) = l.src1.expect("the level");
        assert_eq!(g1, RGROUP_TEMP, "the level is in a temporary: {l:?}");
        assert_ne!(r1, r0, "and not in the coordinate's: {l:?}");
        assert_eq!((g2, r2, sw2), (g0, r0, [sw0[2]; 4]), "the reference is lane 2 of the coordinate: {l:?}");
        release_shader(&sh);

        let vs = "#version 300 es\nin highp vec4 a;\nuniform highp float u_ref;\nuniform highp sampler2DShadow s;\n\
                  out highp float v;\nvoid main() { v = texture(s, vec3(a.xy, u_ref)); gl_Position = a; }\n";
        let sh = compile(SHC_STAGE_VERTEX, vs);
        let l = the_lookup(&sh);
        assert_eq!(l.name, "texldlpcf", "a vertex stage's texture() is the base level");
        is_a_shadow_lookup(&l, "vertex texture()");
        release_shader(&sh);
    }

    /// The reference compiler's words for the note's probe shaders (4.4: Mesa
    /// 26.2.1's etnaviv for the GC7000UL, through tools/vivante/etna_shc.c):
    /// `out float o = texture(s, vec3(uv, u_ref))` and
    /// `textureLod(s, vec3(uv, u_ref), 0.0)` on a `sampler2DShadow`, and the
    /// look-up (the third instruction) of `texture(s, vec4(uv, 0.3, u_ref))` on a
    /// `samplerCubeShadow`, where `u_ref` shares its constant register with 0.3
    /// and is its y. Decoded with the same table: the reference is the FIRST lane
    /// of SRC2 (`u0.xxxx`, `u0.yxxx`), the level of `texldlpcf` is in SRC1,
    /// `TEX_SWIZ` is the identity. The reference writes all four lanes of the
    /// register whose x it reads; this compiler writes the lane that is read.
    const REF_TEXLD: [u32; 4] = [0x07811018, 0x39001f20, 0x00000000, 0x20000008];
    const REF_TEXLDLPCF: [u32; 4] = [0x0781102f, 0x39001f20, 0x00010040, 0x2000000f];
    const REF_CUBE_TEXLD: [u32; 4] = [0x07811018, 0x39001f20, 0x00000000, 0x20004008];

    #[test]
    fn the_reference_compilers_words_decode_to_the_same_fields() {
        let _g = one_at_a_time();
        forget_compiled();
        for (what, words, name, ref_lane) in [
            ("2D", REF_TEXLD, "texld", 0),
            ("2D, level", REF_TEXLDLPCF, "texldlpcf", 0),
            ("cube", REF_CUBE_TEXLD, "texld", 1),
        ] {
            let r = lookup(&decode_instr(&words).expect("decodes"));
            assert_eq!(r.name, name, "{what}");
            assert_eq!(r.unit, 0, "{what}");
            assert_eq!(r.tex_swiz, [0, 1, 2, 3], "{what}: TEX_SWIZ is the identity");
            assert_eq!(r.dst_mask, 0xf, "{what}: the reference writes the whole register");
            assert_eq!(r.src0.2, [0, 1, 2, 3], "{what}: the coordinate whole");
            let (group, reg, sw, modifiers) = r.src2.unwrap_or_else(|| panic!("{what}: SRC2 in use"));
            assert_eq!((group, reg, modifiers), (RGROUP_UNIFORM, 0, 0), "{what}: u_ref's register, unmodified");
            assert_eq!(sw[0], ref_lane, "{what}: the reference is SRC2's first lane: {sw:?}");
        }
        assert_eq!(
            lookup(&decode_instr(&REF_TEXLDLPCF).unwrap()).src1.map(|s| s.0),
            Some(RGROUP_IMMED),
            "the level 0.0"
        );

        /* ours, for the same source as the first: the same opcode, unit, SRC2
         * shape and the x lane; the lanes nothing reads are not written */
        let src = "#version 300 es\nprecision highp float;\nin vec2 uv;\nuniform highp float u_ref;\n\
                   uniform highp sampler2DShadow s;\nout highp float o;\nvoid main() { o = texture(s, vec3(uv, u_ref)); }\n";
        let sh = compile(SHC_STAGE_FRAGMENT, src);
        let (ours, r) = (the_lookup(&sh), lookup(&decode_instr(&REF_TEXLD).unwrap()));
        assert_eq!((ours.name, ours.unit), (r.name, r.unit));
        is_a_shadow_lookup(&ours, "ours");
        assert_eq!(ours.dst_mask & r.dst_mask, ours.dst_mask, "a lane the reference writes too");
        release_shader(&sh);
    }

    /// Cases 8 and 10: a shadow look-up does not make its binding 128-bit
    /// sensitive (a shadow sampler reads a depth texture), so no draw keys it;
    /// a key on it all the same is refused by name, not split.
    #[test]
    fn a_shadow_lookup_is_not_wide128_sensitive_and_is_not_split() {
        let _g = one_at_a_time();
        forget_compiled();
        let alone = compile(
            SHC_STAGE_FRAGMENT,
            &fs("uniform highp sampler2DShadow d;", "o = vec4(texture(d, vec3(uv.xy, u_ref)));"),
        );
        assert_eq!(wide128_sensitivity(&alone), 0, "a shadow sampler is not reported");

        let mut out = ShcShader::ZERO;
        let mut log = [0 as c_char; 512];
        let rc = wide128_variant(&alone, Wide128Planes::NONE.with(0, 7), LodKey::NONE, &mut out, &mut log);
        assert!(rc < 0, "{rc}");
        let log = text(&log);
        assert!(log.contains("a shadow look-up on a 128-bit sampler is not split into its two planes"), "{log}");
        release_shader(&alone);
    }

    /// Case 9: a shadow and a plain sampler get a unit each, and the plain
    /// look-up is what it was: no SRC2.
    #[test]
    fn a_shadow_and_a_plain_sampler_bind_each_to_its_own_unit() {
        let _g = one_at_a_time();
        forget_compiled();
        let mixed = compile(
            SHC_STAGE_FRAGMENT,
            &fs(
                "uniform highp sampler2DShadow d;\nuniform highp sampler2D c;",
                "o = texture(c, uv.xy) * texture(d, vec3(uv.xy, u_ref));",
            ),
        );
        let l: Vec<Lookup> = lookups(mixed.usc_words()).iter().map(lookup).collect();
        assert_eq!(l.len(), 2, "{l:?}");
        let shadow = l.iter().find(|l| l.src2.is_some()).expect("the shadow look-up");
        let plain = l.iter().find(|l| l.src2.is_none()).expect("the plain look-up");
        assert_eq!((shadow.name, plain.name), ("texld", "texld"));
        assert_ne!(shadow.unit, plain.unit, "a unit each");
        is_a_shadow_lookup(shadow, "mixed");
        let sense = wide128_sensitivity(&mixed);
        assert_eq!(sense, 1 << plain.unit, "the 2D sampler only, not the shadow one: {sense:#b}");
        release_shader(&mixed);
    }

    /// Case 9: a plain look-up alone compiles to the words it had before the
    /// shadow arm (a `texld` with SRC2 unused, the bytes pinned).
    #[test]
    fn a_plain_lookup_keeps_its_words() {
        let _g = one_at_a_time();
        forget_compiled();
        let src = "#version 300 es\nprecision highp float;\nin vec2 uv;\nuniform highp sampler2D s;\n\
                   out highp vec4 o;\nvoid main() { o = texture(s, uv); }\n";
        let sh = compile(SHC_STAGE_FRAGMENT, src);
        let l = the_lookup(&sh);
        assert_eq!((l.name, l.src2, l.dst_mask, l.tex_swiz), ("texld", None, 0xf, [0, 1, 2, 3]));
        assert_eq!(sh.usc_words(), PLAIN_WORDS, "{:08x?}", sh.usc_words());
        release_shader(&sh);
    }

    /// `o = texture(s, uv)` as main compiled it before the shadow arm.
    const PLAIN_WORDS: [u32; 4] = [0x07811018, 0x39001f20, 0x00000000, 0x00000000];

    /* ---- through the GL core, on the Vivante back end ----------------------- */

    struct Alloc {
        mem: Box<[u64]>,
    }

    #[derive(Default)]
    struct Platform {
        allocs: BTreeMap<u64, Alloc>,
        bump: BTreeMap<u64, u64>,
        fence: i64,
        faults: Vec<String>,
    }

    static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

    fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
        let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(Platform::default))
    }

    unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        if size == 0 || size > 1 << 30 {
            return -12;
        }
        with_platform(|p| {
            let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
            let at = p.bump.entry(heap_base).or_insert(0);
            let gpu = heap_base + 0x1000 + *at;
            *at += (size as u64).div_ceil(4096) * 4096;
            let cpu = mem.as_mut_ptr() as *mut c_void;
            // SAFETY: the caller passes a writable descriptor.
            unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
            p.allocs.insert(gpu, Alloc { mem });
            0
        })
    }

    unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
        // SAFETY: the caller passes a live descriptor.
        let m = unsafe { *mem };
        with_platform(|p| {
            if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
                p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
            }
        });
        // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
        unsafe { *mem = OsalGpuMem::ZERO };
        0
    }

    unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

    unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
        with_platform(|p| {
            p.fence += 1;
            p.fence
        })
    }

    unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
        0
    }

    unsafe extern "C" fn p_completed() -> i64 {
        with_platform(|p| p.fence)
    }

    unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
        use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
        if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
            return 0;
        }
        -22
    }

    /// The stand-in OSAL of tests/es3_tex_units_gc.rs, without the stream
    /// capture: nothing is drawn here.
    static OSAL: OsalOps = OsalOps {
        init: None,
        shutdown: None,
        gpu_alloc: Some(p_gpu_alloc),
        gpu_free: Some(p_gpu_free),
        mmu_map: None,
        map_phys: None,
        gpu_write: None,
        gpu_read: None,
        cache_flush: Some(p_cache),
        cache_invd: Some(p_cache),
        submit: Some(p_submit),
        wait: Some(p_wait),
        completed: Some(p_completed),
        reg_read: None,
        reg_write: None,
        query: Some(p_query),
        log: None,
        wait_vblank: None,
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    };

    /// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
    /// 64x64 context.
    fn on_gc7000(case: impl FnOnce()) {
        let _g = one_at_a_time();
        // SAFETY: the guard serialises the tests; the tables are statics.
        let ctx = unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
            let c = yakogl::gl::context::gl_context_create(64, 64);
            assert!(!c.is_null(), "context pool exhausted");
            c
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
        // SAFETY: the context made above.
        unsafe {
            yakogl::gl::context::gl_context_destroy(ctx);
            yakogl::vivante::backend::gc_shutdown();
        }
        let faults = with_platform(|p| {
            /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
            for (_, a) in core::mem::take(&mut p.allocs) {
                core::mem::forget(a.mem);
            }
            core::mem::take(&mut p.faults)
        });
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
        assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    }

    /// Compile both stages and link them through the GL API. `Err` is the
    /// compile or link log.
    fn links(vs: &str, fs: &str) -> Result<(), String> {
        let (vs, fs) = (CString::new(vs).unwrap(), CString::new(fs).unwrap());
        // SAFETY: plain GL calls; NUL-terminated sources, log buffers of the size announced.
        unsafe {
            let mk = |ty: GLenum, t: &CString| {
                let s = glCreateShader(ty);
                let p: [*const c_char; 1] = [t.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                let mut ok: GLint = 0;
                glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
                let mut buf = [0 as c_char; 1024];
                let mut len: GLsizei = 0;
                glGetShaderInfoLog(s, buf.len() as GLsizei, &mut len, buf.as_mut_ptr());
                (s, ok == 1, CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
            };
            let (v, vok, vlog) = mk(GL_VERTEX_SHADER, &vs);
            let (f, fok, flog) = mk(GL_FRAGMENT_SHADER, &fs);
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            let mut buf = [0 as c_char; 1024];
            let mut len: GLsizei = 0;
            glGetProgramInfoLog(p, buf.len() as GLsizei, &mut len, buf.as_mut_ptr());
            let plog = CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
            let sampler = glGetUniformLocation(p, c"u_sampler".as_ptr());
            glDeleteShader(v);
            glDeleteShader(f);
            glDeleteProgram(p);
            while glGetError() != GL_NO_ERROR {}
            if !vok {
                return Err(format!("vertex compile: {vlog}"));
            }
            if !fok {
                return Err(format!("fragment compile: {flog}"));
            }
            if ok != 1 {
                return Err(format!("link: {plog}"));
            }
            assert!(sampler >= 0, "u_sampler is an active uniform of the linked program");
            Ok(())
        }
    }

    /// The program dEQP-GLES3 functional.texture.shadow draws with
    /// (glsTextureTestUtil.cpp, `ProgramLibrary::getProgram`: the template's
    /// `${TEXCOORD_TYPE}`, `${SAMPLER_TYPE}` and `${LOOKUP}` for
    /// PROGRAM_2D_SHADOW, PROGRAM_CUBE_SHADOW and PROGRAM_2D_ARRAY_SHADOW).
    fn deqp(precision: &str, coord_type: &str, sampler: &str, lookup: &str) -> (String, String) {
        let vs = format!(
            "#version 300 es\nin highp vec4 a_position;\nin {precision} {coord_type} a_texCoord;\n\
             out {precision} {coord_type} v_texCoord;\n\nvoid main (void)\n{{\n\tgl_Position = a_position;\n\
             \tv_texCoord = a_texCoord;\n}}\n"
        );
        let fs = format!(
            "#version 300 es\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\n\
             in {precision} {coord_type} v_texCoord;\nuniform {precision} float u_bias;\n\
             uniform {precision} float u_ref;\nuniform {precision} vec4 u_colorScale;\n\
             uniform {precision} vec4 u_colorBias;\nuniform {precision} {sampler} u_sampler;\n\n\
             void main (void)\n{{\n\tdEQP_FragColor = vec4({lookup}, 0.0, 0.0, 1.0) * u_colorScale + u_colorBias;\n}}\n"
        );
        (vs, fs)
    }

    /// (name, coordinate type, sampler, look-up): the three programs of the
    /// group, and the explicit-level form of the first.
    const DEQP: [(&str, &str, &str, &str); 4] = [
        ("2d", "vec2", "sampler2DShadow", "texture(u_sampler, vec3(v_texCoord, u_ref))"),
        ("cube", "vec3", "samplerCubeShadow", "texture(u_sampler, vec4(v_texCoord, u_ref))"),
        ("2d_array", "vec3", "sampler2DArrayShadow", "texture(u_sampler, vec4(v_texCoord, u_ref))"),
        ("2d, textureLod", "vec2", "sampler2DShadow", "textureLod(u_sampler, vec3(v_texCoord, u_ref), u_bias)"),
    ];

    /// The group's programs compile and link through the GL core on the Vivante
    /// back end, at the precisions dEQP uses.
    #[test]
    fn the_deqp_shadow_programs_compile_and_link_through_the_gl_core() {
        on_gc7000(|| {
            for precision in ["lowp", "mediump", "highp"] {
                for (name, coord_type, sampler, lookup) in DEQP {
                    let (vs, fs) = deqp(precision, coord_type, sampler, lookup);
                    if let Err(log) = links(&vs, &fs) {
                        panic!("{name} ({precision}) does not link: {log}");
                    }
                }
            }
        });
    }

    /// The same programs' fragment stages, decoded: one look-up each, the
    /// reference in SRC2.
    #[test]
    fn the_deqp_shadow_fragment_shaders_select_the_shadow_instruction() {
        let _g = one_at_a_time();
        forget_compiled();
        for (name, coord_type, sampler, lookup) in DEQP {
            let (_, fs) = deqp("mediump", coord_type, sampler, lookup);
            let sh = compile(SHC_STAGE_FRAGMENT, &fs);
            let l = the_lookup(&sh);
            assert_eq!(l.name, if lookup.starts_with("textureLod") { "texldlpcf" } else { "texld" }, "{name}");
            is_a_shadow_lookup(&l, name);
            release_shader(&sh);
        }
    }

    /// Through the GL core as well, a form that stays refused does not link and
    /// the shader's log names it.
    #[test]
    fn a_refused_form_fails_the_compile_through_the_gl_core_with_its_name() {
        on_gc7000(|| {
            let (vs, fs) = deqp("mediump", "vec4", "sampler2DShadow", "textureProj(u_sampler, v_texCoord)");
            let log = links(&vs, &fs).expect_err("a projective shadow look-up is not selected");
            assert!(log.contains(SHADOW_PROJ_NOT_SELECTED), "{log}");
        });
    }
}
