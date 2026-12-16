// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the shadow look-ups with a texel offset and the
//! projective shadow look-ups (`select/tex_shadow.rs`, the section "The
//! projective and offset forms"; docs/notes/gc-shadow-compare.md 4.5).
//!
//! dEQP-GLES3 `shaders.texture_functions.*` (es3fShaderTextureFunctionTests.cpp)
//! has `textureOffset`, `textureLodOffset` and `textureGradOffset` on
//! `sampler2DShadow` (and `textureGradOffset` on `sampler2DArrayShadow`), and
//! `textureProj`, `textureProjLod`, `textureProjGrad` and their `*Offset`
//! forms on `sampler2DShadow`. The GC7000 refused every one at compile
//! (SHADOW_OFFSET_NOT_SELECTED, SHADOW_PROJ_NOT_SELECTED; the X2 rule files
//! tools/cts/x2-gles3-families/gc-texfunc-shadow-offset.txt and
//! gc-texfunc-proj-shadow.txt). This file compiles each of those forms in the
//! shape dEQP writes it and holds what the shadow family emits for it:
//!
//! - the shadow instruction its level picks (`texld`, `texldb`, `texldlpcf`,
//!   `texldgpcf`), one destination lane, SRC2 in use;
//! - a projective form divides first: an `rcp` (of q) and a `mul` of the
//!   whole coordinate, the reference included (Mesa's `project_src`);
//! - an offset form moves the coordinate with a `mad` (`off * rcp(size) +
//!   coord`), the level whose size it scales by computed as Mesa's etnaviv
//!   pass for the form does: from the coordinate's derivatives (`dsx`,
//!   `dsy`) for a fragment `textureOffset` only;
//! - the reference the instruction compares against is read from the
//!   register it samples, in the lane the moved or divided coordinate keeps
//!   it.
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU. No reference
//! (`etna_shc`) listing was taken for these forms.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_shadow_offset_proj_gc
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

/// A dEQP-shaped fragment shader (es3fShaderTextureFunctionTests.cpp):
/// `decl` the sampler's and the varyings' declarations, `look` the look-up.
fn frag(decl: &str, look: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n{decl}\nuniform highp vec4 u_scale;\n\
         uniform highp vec4 u_bias;\nvoid main()\n{{\n    o_color = vec4({look}, 0.0, 0.0, 1.0) * u_scale + u_bias;\n}}\n"
    )
}

/// The vertex form of the same case: the declarations' `in` are vertex
/// inputs, and the look-up's result is the varying.
fn vert(decl: &str, look: &str) -> String {
    format!(
        "#version 300 es\nin highp vec4 a_position;\nout mediump vec4 v_color;\n{decl}\nuniform highp vec4 u_scale;\n\
         uniform highp vec4 u_bias;\nvoid main()\n{{\n    gl_Position = a_position;\n    \
         v_color = vec4({look}, 0.0, 0.0, 1.0) * u_scale + u_bias;\n}}\n"
    )
}

const D2: &str = "uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;";
const D2_LOD: &str = "uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;\nin mediump float v_lod;";
const D2_GRAD: &str = "uniform highp sampler2DShadow u_sampler;\nin highp vec3 v_texCoord;\n\
                       in mediump vec2 v_gradX;\nin mediump vec2 v_gradY;";
const ARRAY_GRAD: &str = "uniform highp sampler2DArrayShadow u_sampler;\nin highp vec4 v_texCoord;\n\
                          in mediump vec2 v_gradX;\nin mediump vec2 v_gradY;";
const P4: &str = "uniform highp sampler2DShadow u_sampler;\nin highp vec4 v_texCoord;";
const P4_LOD: &str = "uniform highp sampler2DShadow u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lod;";
const P4_GRAD: &str = "uniform highp sampler2DShadow u_sampler;\nin highp vec4 v_texCoord;\n\
                       in mediump vec2 v_gradX;\nin mediump vec2 v_gradY;";

/// One case: dEQP's name, the stage, the source, the instruction the level
/// picks, whether it divides, whether it moves the coordinate, and whether
/// the offset's level comes from the coordinate's derivatives.
struct Case {
    name: &'static str,
    stage: u32,
    src: String,
    op: &'static str,
    proj: bool,
    offset: bool,
    derivatives: bool,
}

fn case(name: &'static str, stage: u32, decl: &str, look: &str, op: &'static str) -> Case {
    let src = if stage == SHC_STAGE_VERTEX { vert(decl, look) } else { frag(decl, look) };
    let proj = look.starts_with("textureProj");
    let offset = look.contains("Offset(");
    /* Only a fragment `textureOffset` / `textureProjOffset` without a bias
     * takes its level from the derivatives (Mesa's `lower_tex_offset`). */
    let derivatives = offset && op == "texld";
    Case { name, stage, src, op, proj, offset, derivatives }
}

/// Every shadow offset and projective form of dEQP's texture_functions
/// (the two X2 rule files' cases), in its stage.
fn cases() -> Vec<Case> {
    let (f, v) = (SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX);
    vec![
        /* gc-texfunc-shadow-offset */
        case(
            "textureoffset.sampler2dshadow_fragment",
            f,
            D2,
            "textureOffset(u_sampler, v_texCoord, ivec2(7, -8))",
            "texld",
        ),
        case(
            "textureoffset.sampler2dshadow_vertex",
            v,
            D2,
            "textureOffset(u_sampler, v_texCoord, ivec2(-8, 7))",
            "texldlpcf",
        ),
        case(
            "textureoffset.sampler2dshadow_bias_fragment",
            f,
            &format!("{D2}\nin mediump float v_bias;"),
            "textureOffset(u_sampler, v_texCoord, ivec2(-8, 7), v_bias)",
            "texldb",
        ),
        case(
            "texturelodoffset.sampler2dshadow_fragment",
            f,
            D2_LOD,
            "textureLodOffset(u_sampler, v_texCoord, v_lod, ivec2(-8, 7))",
            "texldlpcf",
        ),
        case(
            "texturelodoffset.sampler2dshadow_vertex",
            v,
            D2_LOD,
            "textureLodOffset(u_sampler, v_texCoord, v_lod, ivec2(-8, 7))",
            "texldlpcf",
        ),
        case(
            "texturegradoffset.sampler2dshadow_fragment",
            f,
            D2_GRAD,
            "textureGradOffset(u_sampler, v_texCoord, v_gradX, v_gradY, ivec2(-8, 7))",
            "texldgpcf",
        ),
        case(
            "texturegradoffset.sampler2dshadow_vertex",
            v,
            D2_GRAD,
            "textureGradOffset(u_sampler, v_texCoord, v_gradX, v_gradY, ivec2(7, -8))",
            "texldgpcf",
        ),
        case(
            "texturegradoffset.sampler2darrayshadow_fragment",
            f,
            ARRAY_GRAD,
            "textureGradOffset(u_sampler, v_texCoord, v_gradX, v_gradY, ivec2(-8, 7))",
            "texldgpcf",
        ),
        case(
            "texturegradoffset.sampler2darrayshadow_vertex",
            v,
            ARRAY_GRAD,
            "textureGradOffset(u_sampler, v_texCoord, v_gradX, v_gradY, ivec2(7, -8))",
            "texldgpcf",
        ),
        /* gc-texfunc-proj-shadow */
        case("textureproj.sampler2dshadow_fragment", f, P4, "textureProj(u_sampler, v_texCoord)", "texld"),
        case("textureproj.sampler2dshadow_vertex", v, P4, "textureProj(u_sampler, v_texCoord)", "texldlpcf"),
        case(
            "textureproj.sampler2dshadow_bias_fragment",
            f,
            &format!("{P4}\nin mediump float v_bias;"),
            "textureProj(u_sampler, v_texCoord, v_bias)",
            "texldb",
        ),
        case(
            "textureprojlod.sampler2dshadow_fragment",
            f,
            P4_LOD,
            "textureProjLod(u_sampler, v_texCoord, v_lod)",
            "texldlpcf",
        ),
        case(
            "textureprojlod.sampler2dshadow_vertex",
            v,
            P4_LOD,
            "textureProjLod(u_sampler, v_texCoord, v_lod)",
            "texldlpcf",
        ),
        case(
            "textureprojgrad.sampler2dshadow_fragment",
            f,
            P4_GRAD,
            "textureProjGrad(u_sampler, v_texCoord, v_gradX, v_gradY)",
            "texldgpcf",
        ),
        case(
            "textureprojgrad.sampler2dshadow_vertex",
            v,
            P4_GRAD,
            "textureProjGrad(u_sampler, v_texCoord, v_gradX, v_gradY)",
            "texldgpcf",
        ),
        case(
            "textureprojoffset.sampler2dshadow_fragment",
            f,
            P4,
            "textureProjOffset(u_sampler, v_texCoord, ivec2(7, -8))",
            "texld",
        ),
        case(
            "textureprojoffset.sampler2dshadow_vertex",
            v,
            P4,
            "textureProjOffset(u_sampler, v_texCoord, ivec2(-8, 7))",
            "texldlpcf",
        ),
        case(
            "textureprojoffset.sampler2dshadow_bias_fragment",
            f,
            &format!("{P4}\nin mediump float v_bias;"),
            "textureProjOffset(u_sampler, v_texCoord, ivec2(-8, 7), v_bias)",
            "texldb",
        ),
        case(
            "textureprojlodoffset.sampler2dshadow_fragment",
            f,
            P4_LOD,
            "textureProjLodOffset(u_sampler, v_texCoord, v_lod, ivec2(-8, 7))",
            "texldlpcf",
        ),
        case(
            "textureprojlodoffset.sampler2dshadow_vertex",
            v,
            P4_LOD,
            "textureProjLodOffset(u_sampler, v_texCoord, v_lod, ivec2(-8, 7))",
            "texldlpcf",
        ),
        case(
            "textureprojgradoffset.sampler2dshadow_fragment",
            f,
            P4_GRAD,
            "textureProjGradOffset(u_sampler, v_texCoord, v_gradX, v_gradY, ivec2(-8, 7))",
            "texldgpcf",
        ),
        case(
            "textureprojgradoffset.sampler2dshadow_vertex",
            v,
            P4_GRAD,
            "textureProjGradOffset(u_sampler, v_texCoord, v_gradX, v_gradY, ivec2(7, -8))",
            "texldgpcf",
        ),
    ]
}

fn names(code: &[Instr]) -> Vec<&'static str> {
    code.iter().map(|i| i.op().name).collect()
}

/// The texture instruction of a compiled program, and where it is: exactly
/// one.
fn the_look_up<'a>(name: &str, code: &'a [Instr]) -> (usize, &'a Instr) {
    let tex: Vec<(usize, &Instr)> = code.iter().enumerate().filter(|(_, i)| i.get("TEX_ID").is_some()).collect();
    assert_eq!(tex.len(), 1, "{name}: one texture instruction in {:?}", names(code));
    tex[0]
}

/// The last instruction before `at` that writes temporary `reg`.
fn writer_of(code: &[Instr], at: usize, reg: u16) -> Option<&Instr> {
    code[..at].iter().rev().find(|i| i.get("TEX_ID").is_none() && i.dst().is_some_and(|d| u16::from(d.reg) == reg))
}

#[test]
fn every_shadow_offset_and_projective_form_compiles_in_its_stage() {
    let mut refused = Vec::new();
    for c in cases() {
        if let Err(log) = compile(c.stage, &c.src) {
            refused.push(format!("{}: {log}", c.name));
        }
    }
    assert!(refused.is_empty(), "refused:\n{}", refused.join("\n"));
}

/// The level picks the shadow instruction as for the plain look-up
/// (`tests/es3_shadow_gc.rs`); one lane, `TEX_SWIZ` the identity, SRC2 used.
#[test]
fn each_form_selects_the_shadow_instruction_its_level_picks() {
    for c in cases() {
        let code = compile(c.stage, &c.src).unwrap_or_else(|log| panic!("{}: refused: {log}\n{}", c.name, c.src));
        let (_, i) = the_look_up(c.name, &code);
        assert_eq!(i.op().name, c.op, "{}: {:?}", c.name, names(&code));
        assert_eq!(i.dst().expect("a destination").write_mask, 0x1, "{}: one lane, x", c.name);
        assert_eq!(i.get("TEX_SWIZ"), Some(0xe4), "{}: TEX_SWIZ the identity", c.name);
        assert!(i.src(0).is_some(), "{}: SRC0, the coordinate", c.name);
        assert!(i.src(2).is_some(), "{}: SRC2 in use", c.name);
    }
}

/// A projective form divides by q (an `rcp`); an offset form moves the
/// coordinate it samples with a `mad`, and a projective form without an
/// offset samples the `mul`'s quotient. A form that is neither has no
/// such instruction feeding the look-up.
#[test]
fn the_sampled_coordinate_is_divided_and_moved_before_the_look_up() {
    for c in cases() {
        let code = compile(c.stage, &c.src).unwrap();
        let (at, i) = the_look_up(c.name, &code);
        let has = |n: &str| code[..at].iter().any(|i| i.op().name == n);
        assert_eq!(has("rcp"), c.proj || c.offset, "{}: an rcp (of q, or of the size) {:?}", c.name, names(&code));
        let s0 = i.src(0).unwrap();
        assert_eq!(s0.group, RGROUP_TEMP, "{}: SRC0 a temporary", c.name);
        let w = writer_of(&code, at, s0.reg).map(|w| w.op().name);
        let want = if c.offset {
            Some("mad")
        } else if c.proj {
            Some("mul")
        } else {
            None
        };
        if let Some(want) = want {
            assert_eq!(w, Some(want), "{}: SRC0 written by {want}: {:?}", c.name, names(&code));
        }
    }
}

/// The offset's level: from the coordinate's derivatives only for a
/// fragment `textureOffset` without a bias (Mesa's `lower_tex_offset`); a
/// bias and a vertex `textureOffset` scale by the base size and an explicit
/// level or a gradient by its own, neither of which takes a derivative.
#[test]
fn only_the_implicit_fragment_offset_takes_the_coordinate_s_derivatives() {
    for c in cases() {
        let code = compile(c.stage, &c.src).unwrap();
        let (at, _) = the_look_up(c.name, &code);
        let d = code[..at].iter().any(|i| matches!(i.op().name, "dsx" | "dsy"));
        assert_eq!(d, c.derivatives, "{}: dsx/dsy {:?}", c.name, names(&code));
    }
}

/// The reference is the lane of the sampled register the divide and the
/// move keep it in (w), broadcast in SRC2, for every form that is not a
/// gradient (whose SRC2 is the coordinate displaced along y; the reference
/// is then SRC0's w, which the instruction reads itself).
#[test]
fn src2_is_the_divided_reference_in_the_sampled_register() {
    for c in cases().into_iter().filter(|c| c.op != "texldgpcf") {
        let code = compile(c.stage, &c.src).unwrap();
        let (_, i) = the_look_up(c.name, &code);
        let (s0, s2) = (i.src(0).unwrap(), i.src(2).unwrap());
        assert_eq!((s2.group, s2.reg), (s0.group, s0.reg), "{}: SRC2 reads the sampled register", c.name);
        assert_eq!(s2.swizzle, [s0.swizzle[3]; 4], "{}: SRC2 is SRC0's w, broadcast", c.name);
    }
}
