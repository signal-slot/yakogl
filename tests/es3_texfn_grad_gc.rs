// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the gradient look-ups' compiler family (`select/tex_grad.rs`).
//!
//! dEQP-GLES3 `shaders.texture_functions.texturegrad.*`
//! (es3fShaderTextureFunctionTests.cpp) samples with explicit derivatives,
//! fragment and vertex, on 2D, cube, 2D array and 3D samplers; on the GC7000
//! every one was refused at compile (RC13). The look-up dispatcher
//! (`select/tex_es3.rs`) hands a float, non-shadow, non-projective look-up
//! with no offset and `TexLod::Grad` to the gradient family. The family lowers
//! the 2D and 2D array forms to an explicit level (tests/es3_texgrad_gc.rs
//! holds what they emit); this file pins the cube and 3D forms, which it
//! selects as Mesa's etnaviv does for `nir_texop_txd` on a HALTI core: two `add`s and
//! one `texldd`, the coordinate in SRC0 and the coordinate at the
//! neighbouring pixels, `coord + dPdx` and `coord + dPdy`, in SRC1 and SRC2
//! (`legalize_txd_derivatives`; the module comment of `select/tex_grad.rs`).
//!
//! What is pinned, on the decoded listing:
//!
//! - every cube and 3D texturegrad form (fixed and float precision,
//!   fragment and vertex) is one `texldd` whose SRC0 is the coordinate and
//!   whose SRC1 and SRC2 are each an `add` of the coordinate and one
//!   derivative, at the shapes' derivative width (3 lanes, the fourth
//!   repeating the third);
//! - `dPdx` is SRC1's sum and `dPdy` SRC2's, told apart by making one of
//!   them a literal (read from the constant file) and the other a varying;
//! - an integer-result gradient (`isampler*`, `usampler*`) is the same
//!   `texldd`, since `vivante/int_tex.rs` gives it the float type before
//!   selection.
//!
//! Not pinned here: the shadow gradients (`texldgpcf`, `select/tex_shadow.rs`
//! and tests/es3_shadow_gc.rs), and the projective and offset gradient forms
//! (their families hand on to this one once they transform the coordinate).
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU. Transcribed
//! from Mesa 26.2.1's etnaviv, not measured against a reference listing.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texfn_grad_gc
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

/// An operand as register and swizzle: `t1.xyyy` is (`t1`, `xyyy`), a bare
/// `t2` reads (and a bare destination writes) every lane.
fn reg(operand: &str) -> (&str, &str) {
    operand.split_once('.').unwrap_or((operand, "xyzw"))
}

/// What a `texldd`'s SRC1 or SRC2 was summed from: the register and swizzle
/// of the coordinate operand and of the derivative operand.
#[derive(Debug)]
struct Sum {
    coord: (String, String),
    deriv: (String, String),
}

/// The checked shape of one gradient look-up: the `texldd`'s sampler and
/// coordinate, and the two sums in SRC1 and SRC2.
#[derive(Debug)]
struct Grad {
    tex: String,
    coord: (String, String),
    dx: Sum,
    dy: Sum,
}

/// Find the one `texldd` and the `add`s that wrote its SRC1 and SRC2, and
/// check what every gradient look-up must hold: SRC1 and SRC2 read whole,
/// each the destination of an `add` of the coordinate's register and one
/// other operand, both at `width` lanes with the rest repeating the last.
fn grad(name: &str, code: &[String], width: usize) -> Grad {
    let lines: Vec<(String, Vec<String>)> = code.iter().map(|l| parse(l)).collect();
    let at: Vec<usize> =
        lines.iter().enumerate().filter(|(_, (op, _))| op.starts_with("texldd")).map(|(i, _)| i).collect();
    assert_eq!(at.len(), 1, "{name}: one texldd\n{code:#?}");
    let at = at[0];
    let ops = &lines[at].1;
    assert_eq!(ops.len(), 5, "{name}: texldd dst, tex, src0, src1, src2: {:?}", code[at]);
    let (c_reg, c_swz) = reg(&ops[2]);
    let sum_of = |src: &str| -> Sum {
        let (r, s) = reg(src);
        assert_eq!(s, "xyzw", "{name}: a texldd gradient operand is read whole: {src}");
        let (op, a) = lines[..at]
            .iter()
            .rev()
            .find(|(_, a)| a.first().map(|d| reg(d).0) == Some(r))
            .unwrap_or_else(|| panic!("{name}: nothing before the texldd writes {r}\n{code:#?}"));
        assert!(op.starts_with("add"), "{name}: {r} is an add, not {op}\n{code:#?}");
        assert_eq!(reg(&a[0]).1, "xyzw", "{name}: the sum writes every lane: {a:?}");
        assert_eq!(a[2], "void", "{name}: add reads SRC0 and SRC2: {a:?}");
        /* One operand is the coordinate's register, the other the derivative. */
        let (x, y) = (reg(&a[1]), reg(&a[3]));
        let (coord, deriv) = if x.0 == c_reg { (x, y) } else { (y, x) };
        assert_eq!(coord.0, c_reg, "{name}: {r} = coord + d reads the coordinate's register {c_reg}: {a:?}");
        let pad = |s: &str| {
            let b = s.as_bytes();
            assert!(
                b[width..].iter().all(|l| *l == b[width - 1]),
                "{name}: {s} repeats lane {} past {width}",
                width - 1
            );
        };
        pad(coord.1);
        pad(deriv.1);
        assert_eq!(&coord.1[..width], &c_swz[..width], "{name}: the sum reads the coordinate's first {width} lanes");
        Sum { coord: (coord.0.into(), coord.1.into()), deriv: (deriv.0.into(), deriv.1.into()) }
    };
    let dx = sum_of(&ops[3]);
    let dy = sum_of(&ops[4]);
    assert_ne!(reg(&ops[3]).0, reg(&ops[4]).0, "{name}: SRC1 and SRC2 are two sums");
    Grad { tex: ops[1].clone(), coord: (c_reg.into(), c_swz.into()), dx, dy }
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

/// The two sampler shapes that take `texldd`: GLSL suffix, dEQP case name,
/// the coordinate's lanes, the derivatives' swizzle (`""`: the whole vec3)
/// and width. 2D and 2D array are an explicit level (tests/es3_texgrad_gc.rs).
const SHAPES: [(&str, &str, &str, &str, usize); 2] = [("Cube", "cube", "xyz", "", 3), ("3D", "3d", "xyz", "", 3)];

/// One texturegrad case, fragment or vertex: its name, stage and source.
fn case(prefix: &str, prec: &str, shape: (&str, &str, &str, &str, usize), vertex: bool) -> (String, u32, String) {
    let (glsl, deqp, c, g, _) = shape;
    if vertex {
        let decl = format!(
            "uniform {prec} {prefix}sampler{glsl} u_sampler;\nin {prec} vec4 a_in0;\nin {prec} vec3 a_in1;\nin {prec} vec3 a_in2;"
        );
        let look = format!("textureGrad(u_sampler, a_in0.{c}, a_in1{g}, a_in2{g})");
        (format!("{prefix}sampler{deqp} {prec} vertex"), SHC_STAGE_VERTEX, vert(&decl, &look))
    } else {
        let decl = format!(
            "uniform {prec} {prefix}sampler{glsl} u_sampler;\nin {prec} vec4 v_texCoord;\nin {prec} vec3 v_gradX;\nin {prec} vec3 v_gradY;"
        );
        let look = format!("textureGrad(u_sampler, v_texCoord.{c}, v_gradX{g}, v_gradY{g})");
        (format!("{prefix}sampler{deqp} {prec} fragment"), SHC_STAGE_FRAGMENT, frag(&decl, &look))
    }
}

/// Every case of `prefix` (`""`, `"i"`, `"u"`) and its shape's width.
fn cases(prefix: &str, precs: &[&str]) -> Vec<(String, u32, String, usize)> {
    let mut v = Vec::new();
    for shape in SHAPES {
        for prec in precs {
            for vertex in [false, true] {
                let (name, stage, src) = case(prefix, prec, shape, vertex);
                v.push((name, stage, src, shape.4));
            }
        }
    }
    v
}

/// Compile, and check the texldd of every case.
fn every_case_is_one_texldd(cases: &[(String, u32, String, usize)]) {
    for (name, stage, src, width) in cases {
        let code = compile(*stage, src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
        let g = grad(name, &code, *width);
        assert_eq!(g.tex, "tex0.xyzw", "{name}: the one sampler, unswizzled\n{code:#?}");
        assert_ne!(g.dx.deriv.0, g.dy.deriv.0, "{name}: dPdx and dPdy are two varyings\n{code:#?}");
        for d in [&g.dx, &g.dy] {
            assert_ne!(d.deriv.0, g.coord.0, "{name}: a derivative is not the coordinate\n{code:#?}");
        }
    }
}

/// textureGrad's float forms, fixed (mediump) and float (highp) precision,
/// cube and 3D, fragment and vertex, as dEQP's texturegrad group
/// writes them.
#[test]
fn every_float_gradient_form_is_one_texldd_of_the_neighbour_coordinates() {
    every_case_is_one_texldd(&cases("", &["mediump", "highp"]));
}

/// An integer-result gradient is the gradient family's as well: the GC7000's
/// module gives every non-shadow integer look-up the float result type
/// before selection (`vivante/int_tex.rs`), so it reaches the dispatcher as
/// the float form of the same shape and is the same texldd.
#[test]
fn an_integer_result_gradient_is_the_same_texldd() {
    let mut all = cases("i", &["highp"]);
    all.extend(cases("u", &["highp"]));
    every_case_is_one_texldd(&all);
}

/// dPdx is summed into SRC1 and dPdy into SRC2, never the other way: one of
/// the two is a literal (from the constant file, a `u` register) and the
/// other a varying (a `t` register), on each shape's width.
#[test]
fn dpdx_is_src1_and_dpdy_is_src2() {
    for (glsl, deqp, c, _, width) in SHAPES {
        let lit = if width == 2 { "vec2(0.25, 0.125)" } else { "vec3(0.25, 0.125, 0.0625)" };
        let var = if width == 2 { "v_grad.xy" } else { "v_grad" };
        let decl = format!("uniform highp sampler{glsl} u_sampler;\nin highp vec4 v_texCoord;\nin highp vec3 v_grad;");
        for (dx_literal, dx, dy) in [(true, lit, var), (false, var, lit)] {
            let name = format!("sampler{deqp}, dPdx {}", if dx_literal { "literal" } else { "varying" });
            let src = frag(&decl, &format!("textureGrad(u_sampler, v_texCoord.{c}, {dx}, {dy})"));
            let code = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
            let g = grad(&name, &code, width);
            let group = |s: &Sum| s.deriv.0.chars().next().unwrap();
            let (want_dx, want_dy) = if dx_literal { ('u', 't') } else { ('t', 'u') };
            assert_eq!(group(&g.dx), want_dx, "{name}: SRC1 sums dPdx\n{code:#?}");
            assert_eq!(group(&g.dy), want_dy, "{name}: SRC2 sums dPdy\n{code:#?}");
        }
    }
}

/// The coordinate is handed to SRC0 unchanged, a volume's or a cube's
/// third lane included; only the sums stop at the
/// derivative's width.
#[test]
fn the_coordinate_is_src0_unpacked() {
    for (glsl, deqp, c, g, width) in SHAPES {
        let (name, stage, src) = case("", "highp", (glsl, deqp, c, g, width), false);
        let code = compile(stage, &src).unwrap_or_else(|log| panic!("{name}: refused: {log}\n{src}"));
        let gr = grad(&name, &code, width);
        assert_eq!(&gr.coord.1[..c.len()], c, "{name}: SRC0 reads the coordinate's {c}\n{code:#?}");
        assert_eq!(gr.dx.coord, gr.dy.coord, "{name}: both sums read the same coordinate lanes");
    }
}
