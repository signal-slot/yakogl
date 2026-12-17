// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): `textureGrad` compiles on every sampler type
//! (`select/tex_grad.rs`, family gc-texfunc-grad in
//! tools/cts/x2-gles3-families/).
//!
//! The X2 slices fail every dEQP-GLES3
//! `shaders.texture_functions.texturegrad.*` case at compile: the selector
//! refused the gradient look-up by name. It now selects it as Mesa's etnaviv
//! does on a HALTI core, two `add`s and one `texldd` (SRC1 = coord + dPdx,
//! SRC2 = coord + dPdy). tests/es3_texfn_grad_gc.rs pins the operand layout
//! of that `texldd`; this file is the coverage side:
//!
//! - every non-shadow texturegrad case dEQP writes (`sampler`, `isampler`,
//!   `usampler`; 2D, 3D, cube, 2D array; fixed and float precision;
//!   fragment and vertex) compiles to exactly one `texldd`, each of its
//!   SRC1 and SRC2 an `add` written before it;
//! - the operand forms dEQP does not write but GLSL allows: a constant
//!   coordinate and constant gradients, gradients from uniforms, negated and
//!   absolute gradients, `dFdx` / `dFdy` gradients, two gradient look-ups on
//!   two samplers in one shader. None of their instructions reads two
//!   different constant registers, which the GC7000 cannot encode.
//!
//! Shadow gradients (`texldgpcf`) are tex_shadow.rs's (tests/es3_shadow_gc.rs).
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texgrad_gc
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

/// Compile one stage through `SHC_ONLINE`, the path glCompileShader takes:
/// the decoded listing, one line per instruction, or the compile log.
fn compile(stage: u32, src: &str) -> Result<Vec<String>, String> {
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
    Ok(words
        .chunks(4)
        .map(|c| {
            let mut s = String::new();
            body_text(&mut s, &decode_instr(&c.try_into().unwrap()).expect("decodes")).expect("text");
            s
        })
        .collect())
}

/// One listing line: the mnemonic and its operands, in display order.
fn parse(line: &str) -> (String, Vec<String>) {
    let line = line.trim();
    let (op, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    (op.to_string(), rest.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
}

/// An operand's register, without modifiers or swizzle: `-t1.zwww` is `t1`.
fn reg(operand: &str) -> &str {
    let r = operand.trim_start_matches(['-', '|']).trim_end_matches('|');
    r.split_once('.').map_or(r, |(r, _)| r)
}

/// Check every `texldd` of `code` and return how many there are: each reads
/// SRC1 and SRC2 from registers an `add` wrote before it. Every instruction
/// reads at most one constant register (`u…`).
fn texldds(name: &str, code: &[String]) -> usize {
    let lines: Vec<(String, Vec<String>)> = code.iter().map(|l| parse(l)).collect();
    for (op, a) in &lines {
        let mut consts: Vec<&str> = a.iter().skip(1).map(|o| reg(o)).filter(|r| r.starts_with('u')).collect();
        consts.dedup();
        assert!(consts.len() <= 1, "{name}: {op} reads two constant registers {consts:?}\n{code:#?}");
    }
    let mut n = 0;
    for (at, (op, a)) in lines.iter().enumerate() {
        if !op.starts_with("texldd") {
            continue;
        }
        n += 1;
        assert_eq!(a.len(), 5, "{name}: texldd dst, tex, src0, src1, src2: {:?}", code[at]);
        for src in &a[3..5] {
            let r = reg(src);
            let (w, _) = lines[..at]
                .iter()
                .rev()
                .find(|(_, d)| d.first().map(|d| reg(d)) == Some(r))
                .unwrap_or_else(|| panic!("{name}: nothing before the texldd writes {r}\n{code:#?}"));
            assert!(w.starts_with("add"), "{name}: the texldd's {r} is an add (coord + d), not {w}\n{code:#?}");
        }
    }
    assert!(!lines.iter().any(|(op, _)| op.starts_with("texldgpcf")), "{name}: no shadow look-up\n{code:#?}");
    n
}

/// A dEQP-shaped fragment shader (es3fShaderTextureFunctionTests.cpp).
fn frag(decl: &str, look: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n{decl}\nuniform highp vec4 u_scale;\n\
         uniform highp vec4 u_bias;\nvoid main()\n{{\n    o_color = vec4({look}) * u_scale + u_bias;\n}}\n"
    )
}

/// The vertex form of the same case.
fn vert(decl: &str, look: &str) -> String {
    format!(
        "#version 300 es\nin highp vec4 a_position;\nout mediump vec4 v_color;\n{decl}\nuniform highp vec4 u_scale;\n\
         uniform highp vec4 u_bias;\nvoid main()\n{{\n    gl_Position = a_position;\n    \
         v_color = vec4({look}) * u_scale + u_bias;\n}}\n"
    )
}

/// The sampler shapes: GLSL suffix, dEQP name, the coordinate's lanes and
/// the gradients' swizzle (`""`: the whole vec3).
const SHAPES: [(&str, &str, &str, &str); 4] = [
    ("2D", "2d", "xy", ".xy"),
    ("3D", "3d", "xyz", ""),
    ("Cube", "cube", "xyz", ""),
    ("2DArray", "2darray", "xyz", ".xy"),
];

/// Every non-shadow dEQP-GLES3 texturegrad case: name, stage and source.
fn deqp_cases() -> Vec<(String, u32, String)> {
    let mut v = Vec::new();
    for (glsl, deqp, c, g) in SHAPES {
        /* The float sampler has a fixed (mediump) and a float (highp) case,
         * the integer ones one each. */
        let kinds = [("", "_fixed", "mediump"), ("", "_float", "highp"), ("i", "", "highp"), ("u", "", "highp")];
        for (prefix, suffix, prec) in kinds {
            let frag_decl = format!(
                "uniform {prec} {prefix}sampler{glsl} u_sampler;\nin {prec} vec4 v_texCoord;\n\
                 in {prec} vec3 v_gradX;\nin {prec} vec3 v_gradY;"
            );
            let vert_decl = format!(
                "uniform {prec} {prefix}sampler{glsl} u_sampler;\nin {prec} vec4 a_in0;\n\
                 in {prec} vec3 a_in1;\nin {prec} vec3 a_in2;"
            );
            let base = format!("texturegrad.{prefix}sampler{deqp}{suffix}");
            v.push((
                format!("{base}_fragment"),
                SHC_STAGE_FRAGMENT,
                frag(&frag_decl, &format!("textureGrad(u_sampler, v_texCoord.{c}, v_gradX{g}, v_gradY{g})")),
            ));
            v.push((
                format!("{base}_vertex"),
                SHC_STAGE_VERTEX,
                vert(&vert_decl, &format!("textureGrad(u_sampler, a_in0.{c}, a_in1{g}, a_in2{g})")),
            ));
        }
    }
    v
}

/// Every non-shadow texturegrad case compiles to one `texldd`.
#[test]
fn every_deqp_texturegrad_case_is_one_texldd() {
    let cases = deqp_cases();
    assert_eq!(cases.len(), SHAPES.len() * 4 * 2);
    for (name, stage, src) in &cases {
        let code = compile(*stage, src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
        assert_eq!(texldds(name, &code), 1, "{name}\n{code:#?}");
    }
}

/// GLSL's other operand forms, in both stages where the stage allows them:
/// each compiles to as many `texldd` as it has look-ups, and no instruction
/// reads two constant registers.
#[test]
fn every_operand_form_compiles() {
    let decl = "precision highp float;\nuniform highp sampler2D s;\nuniform highp isampler3D t;\n\
                uniform highp usamplerCube q;\nuniform highp sampler2DArray a;\n\
                uniform highp vec4 u_c;\nuniform highp vec4 u_dx;\nuniform highp vec4 u_dy;";
    let both = [
        ("constants", "textureGrad(s, vec2(0.5, 0.25), vec2(0.1, 0.2), vec2(0.3, 0.4))", 1),
        ("uniforms", "textureGrad(s, u_c.xy, u_dx.xy, u_dy.xy)", 1),
        ("uniform 3D, integer", "vec4(textureGrad(t, u_c.xyz, u_dx.xyz, u_dy.xyz))", 1),
        ("constant cube, unsigned", "vec4(textureGrad(q, vec3(1.0, 0.5, -0.5), vec3(0.01), vec3(0.02)))", 1),
        ("uniform array layer", "textureGrad(a, vec3(u_c.xy, 2.0), u_dx.xy, u_dy.xy)", 1),
        ("two samplers", "textureGrad(s, u_c.xy, u_dx.xy, u_dy.xy) + textureGrad(a, u_c.xyz, u_dy.xy, u_dx.xy)", 2),
    ];
    for (what, look, n) in both {
        let fs = frag(&format!("{decl}\nin highp vec4 v;"), look);
        let code = compile(SHC_STAGE_FRAGMENT, &fs).unwrap_or_else(|log| panic!("{what} fragment: {log}\n{fs}"));
        assert_eq!(texldds(what, &code), n, "{what} fragment\n{code:#?}");
        let vs = vert(&format!("{decl}\nin highp vec4 v;"), look);
        let code = compile(SHC_STAGE_VERTEX, &vs).unwrap_or_else(|log| panic!("{what} vertex: {log}\n{vs}"));
        assert_eq!(texldds(what, &code), n, "{what} vertex\n{code:#?}");
    }
    let fragment_only = [
        ("negated and absolute", "textureGrad(s, v.xy, -v.zw, abs(v.wz))", 1),
        ("dFdx and dFdy", "textureGrad(s, v.xy, dFdx(v.xy), dFdy(v.xy))", 1),
        ("varying and uniform", "textureGrad(s, v.xy, dFdx(v.xy), u_dy.xy) + textureGrad(a, v.xyz, u_dx.xy, v.zw)", 2),
    ];
    for (what, look, n) in fragment_only {
        let fs = frag(&format!("{decl}\nin highp vec4 v;"), look);
        let code = compile(SHC_STAGE_FRAGMENT, &fs).unwrap_or_else(|log| panic!("{what}: {log}\n{fs}"));
        assert_eq!(texldds(what, &code), n, "{what}\n{code:#?}");
    }
}
