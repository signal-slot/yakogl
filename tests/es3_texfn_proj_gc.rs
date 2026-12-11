// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the projective look-ups' compiler family (`select/tex_proj.rs`).
//!
//! dEQP-GLES3 `shaders.texture_functions.{textureproj,textureprojlod,
//! textureprojgrad}.*` (es3fShaderTextureFunctionTests.cpp) divide the
//! coordinate by its last lane before sampling. On the GC7000 all but ES
//! 1.00's own `texture2DProj` shape (a 2D sampler, an implicit level) were
//! refused at compile (RC13): the projective bias, every 3D form, every
//! vertex form (a vertex look-up is at an explicit level 0.0) and
//! `textureProjLod`. The projective family now selects them: one `rcp` of
//! the divisor lane, one `mul` of the coordinate by it, then `texld`
//! (implicit), `texldb` (bias) or `texldl` (level) of the quotient, as
//! Mesa's `nir_lower_tex` `lower_txp` does for etnaviv and as this back end
//! already did for `texture2DProj`. These tests compile the cases the host
//! not-pass table (docs/es3/host-gles3-notpass.tsv) listed and check the
//! decoded instructions.
//!
//! Still refused, by the family's own text: `textureProjGrad` and the
//! `textureProj*Offset` forms, whose divided coordinate has no way into the
//! gradient or offset family yet (the module comment of `select/tex_proj.rs`).
//!
//! Also pinned: the shape the plain path already selected
//! (`textureProj(sampler2D, vec4)` in a fragment shader) still compiles to
//! `rcp`, `mul`, `texld`.
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texfn_proj_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use std::sync::{Mutex, MutexGuard};

use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::shaderc::online::vivante::listing::body_text;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets:
/// one compile, and the reads of its result, at a time.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static COMPILING: Mutex<()> = Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// One decoded instruction as the listing prints it: the mnemonic and its
/// operands (`void` for an unused one).
#[derive(Debug)]
struct Line {
    op: String,
    operands: Vec<String>,
}

/// Compile one stage through `SHC_ONLINE`, the path glCompileShader takes:
/// the decoded instructions, or the compile log.
fn compile(stage: u32, src: &str) -> Result<Vec<Line>, String> {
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
    Ok(sh
        .usc_words()
        .chunks(4)
        .map(|c| {
            let mut s = String::new();
            body_text(&mut s, &decode_instr(&c.try_into().unwrap()).expect("decodes")).expect("prints");
            let op = s.split_whitespace().next().unwrap_or("").to_string();
            let operands = s[op.len()..].split(", ").map(|o| o.trim().to_string()).collect();
            Line { op, operands }
        })
        .collect())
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

/// The register an operand names, without its swizzle or write mask.
fn reg(operand: &str) -> &str {
    operand.split('.').next().unwrap_or(operand)
}

/// The swizzle an operand reads with, `xyzw` when it prints none.
fn swizzle(operand: &str) -> &str {
    operand.split_once('.').map_or("xyzw", |(_, s)| s)
}

/// The case compiles to the projective divide and then `lookup`:
///
/// - `rcp` of ONE lane of the coordinate's register, in every lane;
/// - `mul` of that register, all its lanes, by the reciprocal;
/// - `lookup` (`texld`, `texldb`, `texldl`) of the product, with a bias or a
///   level in SRC1 exactly when `lookup` reads one, and nothing in SRC2.
///
/// The three are the program's first three instructions, in that order:
/// the look-up reads nothing computed before it.
fn divides_then(name: &str, stage: u32, src: &str, lookup: &str) {
    let code = compile(stage, src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
    let ops: Vec<&str> = code.iter().map(|l| l.op.as_str()).collect();
    let tex: Vec<&str> = ops.iter().copied().filter(|o| o.starts_with("texld") || *o == "txf").collect();
    assert_eq!(tex, [lookup], "{name}: one {lookup}, no other look-up: {code:#?}");
    assert_eq!(ops[..3], ["rcp", "mul", lookup], "{name}: the divide, then the look-up: {code:#?}");

    let (rcp, mul, look) = (&code[0].operands, &code[1].operands, &code[2].operands);
    /* rcp dst, void, void, SRC2 */
    assert_eq!(rcp[1..3], ["void", "void"], "{name}: rcp reads SRC2 only: {rcp:?}");
    let w = swizzle(&rcp[3]);
    assert!(w.len() == 4 && w.chars().all(|c| w.starts_with(c)), "{name}: the divisor is one lane: {rcp:?}");
    /* mul dst, coordinate, reciprocal, void */
    assert_eq!(reg(&mul[1]), reg(&rcp[3]), "{name}: the coordinate's own register is divided: {code:#?}");
    assert_eq!(swizzle(&mul[1]).chars().nth(3), w.chars().next(), "{name}: its last lane is the divisor: {code:#?}");
    assert_eq!(mul[2], format!("{}.xyzw", reg(&rcp[0])), "{name}: by the reciprocal, all lanes: {code:#?}");
    assert_eq!(mul[3], "void", "{name}: {mul:?}");
    /* texld* dst, texN, SRC0, SRC1, SRC2 */
    assert_eq!(look[1], "tex0.xyzw", "{name}: unit 0, identity swizzle: {look:?}");
    assert_eq!(look[2], format!("{}.xyzw", reg(&mul[0])), "{name}: the quotient is the coordinate: {code:#?}");
    assert_eq!(look[3] != "void", lookup != "texld", "{name}: SRC1 is the bias or level, and only then: {look:?}");
    assert_eq!(look[4], "void", "{name}: no SRC2 (not a shadow look-up): {look:?}");
}

/* Declarations as es3fShaderTextureFunctionTests.cpp writes them. */
const FRAG_2D: &str = "uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;";
const FRAG_2D_FIXED: &str = "uniform mediump sampler2D u_sampler;\nin highp vec4 v_texCoord;";
const FRAG_2D_BIAS: &str = "uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lodBias;";
const FRAG_2D_LOD: &str = "uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lod;";
const FRAG_3D: &str = "uniform highp sampler3D u_sampler;\nin highp vec4 v_texCoord;";
const FRAG_3D_BIAS: &str = "uniform highp sampler3D u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lodBias;";
const FRAG_3D_LOD: &str = "uniform highp sampler3D u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lod;";
const VERT_2D: &str = "uniform highp sampler2D u_sampler;\nin highp vec4 a_in0;";
const VERT_3D: &str = "uniform highp sampler3D u_sampler;\nin highp vec4 a_in0;";
const VERT_2D_LOD: &str = "uniform highp sampler2D u_sampler;\nin highp vec4 a_in0;\nin mediump float a_in1;";
const VERT_3D_LOD: &str = "uniform highp sampler3D u_sampler;\nin highp vec4 a_in0;\nin mediump float a_in1;";

/// `textureproj.*`: the projective bias in a fragment shader, 3D at an
/// implicit level, and every vertex form (an explicit level 0.0).
#[test]
fn texture_proj_selects_the_divide_then_the_look_up() {
    let cases = [
        (
            "sampler2d_vec3_bias_float_fragment",
            SHC_STAGE_FRAGMENT,
            frag(FRAG_2D_BIAS, "textureProj(u_sampler, v_texCoord.xyz, v_lodBias)"),
            "texldb",
        ),
        (
            "sampler2d_vec4_bias_float_fragment",
            SHC_STAGE_FRAGMENT,
            frag(FRAG_2D_BIAS, "textureProj(u_sampler, v_texCoord, v_lodBias)"),
            "texldb",
        ),
        ("sampler3d_float_fragment", SHC_STAGE_FRAGMENT, frag(FRAG_3D, "textureProj(u_sampler, v_texCoord)"), "texld"),
        (
            "sampler3d_bias_float_fragment",
            SHC_STAGE_FRAGMENT,
            frag(FRAG_3D_BIAS, "textureProj(u_sampler, v_texCoord, v_lodBias)"),
            "texldb",
        ),
        ("sampler2d_vec3_float_vertex", SHC_STAGE_VERTEX, vert(VERT_2D, "textureProj(u_sampler, a_in0.xyz)"), "texldl"),
        ("sampler2d_vec4_float_vertex", SHC_STAGE_VERTEX, vert(VERT_2D, "textureProj(u_sampler, a_in0)"), "texldl"),
        ("sampler3d_float_vertex", SHC_STAGE_VERTEX, vert(VERT_3D, "textureProj(u_sampler, a_in0)"), "texldl"),
    ];
    for (name, stage, src, lookup) in &cases {
        divides_then(&format!("textureproj {name}"), *stage, src, lookup);
    }
}

/// `textureprojlod.*`: 2D (vec3 and vec4) and 3D, fragment and vertex.
#[test]
fn texture_proj_lod_selects_the_divide_then_texldl() {
    let cases = [
        (
            "sampler2d_vec3_float_fragment",
            SHC_STAGE_FRAGMENT,
            frag(FRAG_2D_LOD, "textureProjLod(u_sampler, v_texCoord.xyz, v_lod)"),
        ),
        (
            "sampler2d_vec4_float_fragment",
            SHC_STAGE_FRAGMENT,
            frag(FRAG_2D_LOD, "textureProjLod(u_sampler, v_texCoord, v_lod)"),
        ),
        (
            "sampler3d_float_fragment",
            SHC_STAGE_FRAGMENT,
            frag(FRAG_3D_LOD, "textureProjLod(u_sampler, v_texCoord, v_lod)"),
        ),
        (
            "sampler2d_vec3_float_vertex",
            SHC_STAGE_VERTEX,
            vert(VERT_2D_LOD, "textureProjLod(u_sampler, a_in0.xyz, a_in1)"),
        ),
        ("sampler2d_vec4_float_vertex", SHC_STAGE_VERTEX, vert(VERT_2D_LOD, "textureProjLod(u_sampler, a_in0, a_in1)")),
        ("sampler3d_float_vertex", SHC_STAGE_VERTEX, vert(VERT_3D_LOD, "textureProjLod(u_sampler, a_in0, a_in1)")),
    ];
    for (name, stage, src) in &cases {
        divides_then(&format!("textureprojlod {name}"), *stage, src, "texldl");
    }
}

/// The vec3 form divides by z: the front end puts the divisor in lane w
/// (ir.md, "Textures"), so `rcp` reads the coordinate's z through it.
#[test]
fn the_vec3_form_divides_by_its_third_lane() {
    let src = frag(FRAG_2D_BIAS, "textureProj(u_sampler, v_texCoord.xyz, v_lodBias)");
    let code = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|log| panic!("refused: {log}"));
    assert_eq!(swizzle(&code[0].operands[3]), "zzzz", "{code:#?}");
    let src = frag(FRAG_2D_BIAS, "textureProj(u_sampler, v_texCoord, v_lodBias)");
    let code = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|log| panic!("refused: {log}"));
    assert_eq!(swizzle(&code[0].operands[3]), "wwww", "{code:#?}");
}

/// The integer and unsigned samplers' `textureProj` cases the table listed:
/// the GC7000 gives their look-up the float result type before selection
/// (`vivante/int_tex.rs`), so they take the same divide and look-up.
#[test]
fn integer_samplers_project_the_same_way() {
    let cases = [
        ("isampler2d_vec3_bias_fragment", SHC_STAGE_FRAGMENT, "isampler2D", "v_texCoord.xyz, v_lodBias", "texldb"),
        ("usampler2d_vec4_bias_fragment", SHC_STAGE_FRAGMENT, "usampler2D", "v_texCoord, v_lodBias", "texldb"),
        ("isampler3d_fragment", SHC_STAGE_FRAGMENT, "isampler3D", "v_texCoord", "texld"),
        ("usampler3d_bias_fragment", SHC_STAGE_FRAGMENT, "usampler3D", "v_texCoord, v_lodBias", "texldb"),
        ("isampler2d_vec4_vertex", SHC_STAGE_VERTEX, "isampler2D", "a_in0", "texldl"),
        ("usampler3d_vertex", SHC_STAGE_VERTEX, "usampler3D", "a_in0", "texldl"),
    ];
    for (name, stage, sampler, args, lookup) in cases {
        let src = if stage == SHC_STAGE_FRAGMENT {
            let decl =
                format!("uniform highp {sampler} u_sampler;\nin highp vec4 v_texCoord;\nin mediump float v_lodBias;");
            frag(&decl, &format!("textureProj(u_sampler, {args})"))
        } else {
            vert(
                &format!("uniform highp {sampler} u_sampler;\nin highp vec4 a_in0;"),
                &format!("textureProj(u_sampler, {args})"),
            )
        };
        divides_then(&format!("textureproj {name}"), stage, &src, lookup);
    }
}

/// The projective family's refusal of the forms it cannot hand on yet, as
/// `select/tex_proj.rs` words it.
const PROJ_HAND_ON_NOT_SELECTED: &str =
    "a GC7000 projective look-up with a gradient or an offset (textureProjGrad, textureProj*Offset) is not selected yet";

/// `textureProjGrad` and the `textureProj*Offset` forms: refused by the
/// projective family by name, never handed on undivided.
#[test]
fn projective_gradient_and_offset_forms_are_refused_by_name() {
    let cases = [
        ("textureprojgrad sampler2d_vec3_float_fragment", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;\nin mediump vec3 v_gradX;\nin mediump vec3 v_gradY;", "textureProjGrad(u_sampler, v_texCoord.xyz, v_gradX.xy, v_gradY.xy)")),
        ("textureprojgrad sampler3d_float_vertex", SHC_STAGE_VERTEX, vert("uniform highp sampler3D u_sampler;\nin highp vec4 a_in0;\nin mediump vec3 a_in1;\nin mediump vec3 a_in2;", "textureProjGrad(u_sampler, a_in0, a_in1, a_in2)")),
        ("textureprojoffset sampler2d_vec4_float_fragment", SHC_STAGE_FRAGMENT, frag(FRAG_2D, "textureProjOffset(u_sampler, v_texCoord, ivec2(-8, 7))")),
        ("textureprojoffset sampler3d_float_vertex", SHC_STAGE_VERTEX, vert(VERT_3D, "textureProjOffset(u_sampler, a_in0, ivec3(-8, 7, 3))")),
        ("textureprojlodoffset sampler2d_vec4_float_fragment", SHC_STAGE_FRAGMENT, frag(FRAG_2D_LOD, "textureProjLodOffset(u_sampler, v_texCoord, v_lod, ivec2(3, -2))")),
        ("textureprojgradoffset sampler2d_vec4_float_fragment", SHC_STAGE_FRAGMENT, frag("uniform highp sampler2D u_sampler;\nin highp vec4 v_texCoord;\nin mediump vec3 v_gradX;\nin mediump vec3 v_gradY;", "textureProjGradOffset(u_sampler, v_texCoord, v_gradX.xy, v_gradY.xy, ivec2(-8, 7))")),
    ];
    for (name, stage, src) in &cases {
        match compile(*stage, src) {
            Ok(code) => panic!("{name}: compiled ({code:#?}); expected the refusal {PROJ_HAND_ON_NOT_SELECTED:?}"),
            Err(log) => {
                assert!(
                    log.contains(PROJ_HAND_ON_NOT_SELECTED),
                    "{name}: refused, but not by this family: {log}\n{src}"
                )
            }
        }
    }
}

/// The shape the plain path already selected is not the family's: it still
/// compiles, through `builtins::texture`, to the same three instructions.
#[test]
fn the_shape_selected_before_still_compiles_the_same() {
    for (name, decl) in [("sampler2d_vec4_float_fragment", FRAG_2D), ("sampler2d_vec4_fixed_fragment", FRAG_2D_FIXED)] {
        divides_then(
            &format!("textureproj {name}"),
            SHC_STAGE_FRAGMENT,
            &frag(decl, "textureProj(u_sampler, v_texCoord)"),
            "texld",
        );
    }
}
