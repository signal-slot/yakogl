// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): projective look-ups with a bias or an explicit level
//! (`select/tex_proj.rs`), in the shapes dEQP's random shaders write. The code
//! generator refused these at compile; this file pins the fix.
//!
//! dEQP-GLES3 `shaders.random.{texture,all_features}.*` are written by
//! dEQP's random shader generator (framework/randomshaders,
//! rsgExpression.cpp `TexLookup::tokenize`). For GLSL ES 3.00 it writes a 2D
//! projective look-up as `textureProj(s, <vec3>, <bias>)` in a fragment
//! shader and `textureProjLod(s, <vec3>, <lod>)` in a vertex shader, the
//! coordinate and the bias or level being random expressions: constants,
//! uniforms, arithmetic on them. The board runs at 9bc82915 and 8cdc90c5
//! refused those at compile, because the GC7000 took a projective look-up
//! only in ES 1.00's `texture2DProj` shape (an implicit level). The
//! projective family now divides the coordinate by its last lane (`rcp`,
//! `mul`) and samples the quotient with `texldb` (bias) or `texldl` (level),
//! the bias or level in SRC1, as Mesa's `nir_lower_tex` `lower_txp` and
//! `etna_emit_tex` do for etnaviv.
//!
//! tests/es3_texfn_proj_gc.rs pins the `shaders.texture_functions` shapes
//! (varying coordinates, the three instructions first in the program). This
//! file pins the random generator's shapes, where the coordinate or the bias
//! is a constant or a computed value, and also the sampler3D and vec4 forms
//! of both functions in both stages: whatever comes before the look-up, the
//! program holds exactly one look-up, the expected one, reading the quotient
//! of a divide by one lane, with the bias or level in SRC1.
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_tex_proj_lod_gc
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

/// A fragment shader in the random generator's frame: `decl` the extra
/// declarations, `look` the look-up written to the output.
fn frag(decl: &str, look: &str) -> String {
    format!(
        "#version 300 es\nprecision mediump float;\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\n\
         {decl}\nvoid main()\n{{\n    dEQP_FragColor = {look};\n}}\n"
    )
}

/// The vertex form: the look-up's result is the varying.
fn vert(decl: &str, look: &str) -> String {
    format!(
        "#version 300 es\nin highp vec4 dEQP_Position;\nout mediump vec4 v_color;\n{decl}\nvoid main()\n{{\n    \
         gl_Position = dEQP_Position;\n    v_color = {look};\n}}\n"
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

/// The case compiles, holds exactly one look-up and it is `lookup`; the
/// look-up samples unit 0 with the product of a `mul` whose SRC1 is the
/// whole result of an `rcp` of one lane; SRC1 of the look-up holds the bias
/// or level exactly when `lookup` reads one; no SRC2.
fn divides_then(name: &str, stage: u32, src: &str, lookup: &str) -> Vec<Line> {
    let code = compile(stage, src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
    let tex: Vec<usize> = (0..code.len()).filter(|&i| code[i].op.starts_with("texld") || code[i].op == "txf").collect();
    assert_eq!(tex.len(), 1, "{name}: one look-up: {code:#?}");
    let t = tex[0];
    assert_eq!(code[t].op, lookup, "{name}: the look-up is {lookup}: {code:#?}");
    let look = &code[t].operands;
    assert_eq!(look[1], "tex0.xyzw", "{name}: unit 0, identity swizzle: {look:?}");
    assert_eq!(look[3] != "void", lookup != "texld", "{name}: SRC1 is the bias or level, and only then: {look:?}");
    assert_eq!(look[4], "void", "{name}: no SRC2 (not a shadow look-up): {look:?}");

    /* The coordinate is the latest `mul` before the look-up that writes the
     * look-up's SRC0 register, and that `mul` divides by an `rcp` of one lane. */
    let q = reg(&look[2]).to_string();
    let m = (0..t)
        .rev()
        .find(|&i| reg(&code[i].operands[0]) == q)
        .unwrap_or_else(|| panic!("{name}: the coordinate {q} is written before the look-up: {code:#?}"));
    assert_eq!(code[m].op, "mul", "{name}: the coordinate is the divide's product: {code:#?}");
    let r = reg(&code[m].operands[2]).to_string();
    assert_eq!(swizzle(&code[m].operands[2]), "xyzw", "{name}: by the whole reciprocal: {code:#?}");
    let rcp = (0..m)
        .rev()
        .find(|&i| reg(&code[i].operands[0]) == r)
        .unwrap_or_else(|| panic!("{name}: the reciprocal {r} is written before the divide: {code:#?}"));
    assert_eq!(code[rcp].op, "rcp", "{name}: the divisor's reciprocal: {code:#?}");
    let w = swizzle(&code[rcp].operands[3]);
    assert!(w.len() == 4 && w.chars().all(|c| w.starts_with(c)), "{name}: the divisor is one lane: {code:#?}");
    code
}

/// The random generator's fragment shape: `textureProj(sampler2D, vec3, bias)`
/// with a constant, a uniform or a computed coordinate and bias.
#[test]
fn random_fragment_texture_proj_with_a_bias_selects_texldb() {
    let cases = [
        (
            "constant coordinate and bias",
            "uniform mediump sampler2D s0;",
            "textureProj(s0, vec3(0.5, -1.25, 2.0), 0.75)",
        ),
        (
            "uniform coordinate, constant bias",
            "uniform mediump sampler2D s0;\nuniform mediump vec3 u_c;",
            "textureProj(s0, u_c, -0.5)",
        ),
        (
            "computed coordinate and bias",
            "uniform mediump sampler2D s0;\nuniform mediump vec3 u_c;\nuniform mediump float u_b;",
            "textureProj(s0, u_c * vec3(1.5, 0.5, 2.0) + vec3(0.25), u_b + 0.125)",
        ),
        (
            "varying coordinate, computed bias",
            "uniform mediump sampler2D s0;\nin mediump vec3 v_c;\nuniform mediump float u_b;",
            "textureProj(s0, v_c, u_b * 2.0)",
        ),
        (
            "vec4 coordinate",
            "uniform mediump sampler2D s0;\nuniform mediump vec4 u_c;\nuniform mediump float u_b;",
            "textureProj(s0, u_c, u_b)",
        ),
    ];
    for (name, decl, look) in cases {
        divides_then(&format!("fragment textureProj bias, {name}"), SHC_STAGE_FRAGMENT, &frag(decl, look), "texldb");
    }
}

/// The random generator's vertex shape: `textureProjLod(sampler2D, vec3, lod)`;
/// and the vertex `textureProj`, which is at an explicit level 0.0.
#[test]
fn random_vertex_texture_proj_lod_selects_texldl() {
    let cases = [
        (
            "constant coordinate and level",
            "uniform mediump sampler2D s0;",
            "textureProjLod(s0, vec3(0.5, 1.5, -2.0), 1.0)",
        ),
        (
            "uniform coordinate, computed level",
            "uniform mediump sampler2D s0;\nuniform mediump vec3 u_c;\nuniform mediump float u_l;",
            "textureProjLod(s0, u_c, u_l * 0.5 + 0.25)",
        ),
        (
            "computed coordinate, constant level",
            "uniform mediump sampler2D s0;\nin mediump vec3 a_c;",
            "textureProjLod(s0, a_c * 2.0 - vec3(0.5), 0.0)",
        ),
        (
            "vec4 coordinate",
            "uniform mediump sampler2D s0;\nin mediump vec4 a_c;\nin mediump float a_l;",
            "textureProjLod(s0, a_c, a_l)",
        ),
        ("textureProj, constant coordinate", "uniform mediump sampler2D s0;", "textureProj(s0, vec3(0.5, 1.5, 4.0))"),
        ("textureProj, vec4 coordinate", "uniform mediump sampler2D s0;\nin mediump vec4 a_c;", "textureProj(s0, a_c)"),
    ];
    for (name, decl, look) in cases {
        divides_then(&format!("vertex {name}"), SHC_STAGE_VERTEX, &vert(decl, look), "texldl");
    }
}

/// `textureProjLod` in a fragment shader, sampler2D (vec3, vec4) and
/// sampler3D; and the sampler3D bias form.
#[test]
fn fragment_texture_proj_lod_and_3d_forms_select() {
    let lod = [
        (
            "sampler2D vec3",
            "uniform mediump sampler2D s0;\nin mediump vec4 v_c;\nin mediump float v_l;",
            "textureProjLod(s0, v_c.xyz, v_l)",
        ),
        (
            "sampler2D vec4",
            "uniform mediump sampler2D s0;\nin mediump vec4 v_c;\nin mediump float v_l;",
            "textureProjLod(s0, v_c, v_l)",
        ),
        (
            "sampler3D",
            "uniform mediump sampler3D s0;\nin mediump vec4 v_c;\nin mediump float v_l;",
            "textureProjLod(s0, v_c, v_l)",
        ),
        ("sampler3D, constant", "uniform mediump sampler3D s0;", "textureProjLod(s0, vec4(0.5, 0.25, 0.75, 2.0), 1.5)"),
    ];
    for (name, decl, look) in lod {
        divides_then(&format!("fragment textureProjLod {name}"), SHC_STAGE_FRAGMENT, &frag(decl, look), "texldl");
    }
    let bias = [
        (
            "sampler3D",
            "uniform mediump sampler3D s0;\nin mediump vec4 v_c;\nin mediump float v_b;",
            "textureProj(s0, v_c, v_b)",
        ),
        ("sampler3D, constant", "uniform mediump sampler3D s0;", "textureProj(s0, vec4(0.5, 0.25, 0.75, -2.0), -1.0)"),
    ];
    for (name, decl, look) in bias {
        divides_then(&format!("fragment textureProj bias {name}"), SHC_STAGE_FRAGMENT, &frag(decl, look), "texldb");
    }
}

/// `textureProjLod` on sampler3D in a vertex shader.
#[test]
fn vertex_texture_proj_lod_on_3d_selects_texldl() {
    let decl = "uniform mediump sampler3D s0;\nin mediump vec4 a_c;\nin mediump float a_l;";
    divides_then(
        "vertex textureProjLod sampler3D",
        SHC_STAGE_VERTEX,
        &vert(decl, "textureProjLod(s0, a_c, a_l)"),
        "texldl",
    );
    divides_then("vertex textureProj sampler3D", SHC_STAGE_VERTEX, &vert(decl, "textureProj(s0, a_c)"), "texldl");
}

/// The divisor is the coordinate's last lane: z of a vec3, w of a vec4 (the
/// front end puts the divisor in lane w, so a vec3's z is read through it).
#[test]
fn the_divisor_is_the_last_lane() {
    for (look, lane) in [("textureProj(s0, v_c.xyz, v_b)", 'z'), ("textureProj(s0, v_c, v_b)", 'w')] {
        let src = frag("uniform mediump sampler2D s0;\nin mediump vec4 v_c;\nin mediump float v_b;", look);
        let code = divides_then(look, SHC_STAGE_FRAGMENT, &src, "texldb");
        let rcp = code.iter().find(|l| l.op == "rcp").expect("an rcp");
        assert_eq!(swizzle(&rcp.operands[3]), lane.to_string().repeat(4), "{look}: {code:#?}");
    }
}

/// Both stages of a random-shaped program compile, so the program links
/// rather than being refused: the vertex `textureProjLod` and the fragment
/// `textureProj` with a bias, sharing one sampler name as the generator
/// writes them.
#[test]
fn a_random_shaped_program_compiles_in_both_stages() {
    let v = vert(
        "uniform mediump sampler2D s0;\nuniform mediump vec3 u_c;",
        "textureProjLod(s0, u_c + vec3(0.0, 0.0, 1.0), 0.5) * 0.5",
    );
    let f = frag(
        "uniform mediump sampler2D s0;\nin mediump vec4 v_color;",
        "textureProj(s0, v_color.xyz + vec3(0.0, 0.0, 0.5), v_color.w) + v_color",
    );
    divides_then("vertex", SHC_STAGE_VERTEX, &v, "texldl");
    divides_then("fragment", SHC_STAGE_FRAGMENT, &f, "texldb");
}
