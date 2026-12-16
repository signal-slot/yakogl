// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the projective offset look-ups (`select/tex_proj.rs`
//! handing on to `select/tex_offset.rs`).
//!
//! dEQP-GLES3 `shaders.texture_functions.{textureprojoffset,
//! textureprojlodoffset,textureprojgradoffset}.*`
//! (es3fShaderTextureFunctionTests.cpp) divide the coordinate by its last
//! lane and then add a constant texel offset. On the GC7000 every one was
//! refused at compile with the projective family's hand-on refusal (rule
//! tools/cts/x2-gles3-families/gc-texfunc-proj-grad-offset.txt). The
//! projective family now divides and hands the quotient to the offset
//! family's entry for a selected coordinate (`Sel::tex_offset_at`), in Mesa's
//! pass order (`nir_lower_tex` `lower_txp` before etnaviv's offset passes).
//! These tests compile the dEQP shapes of those groups and check, on the
//! decoded listing:
//!
//! - the divide: an `rcp` of one lane of the coordinate's register and a
//!   `mul` of that register by the reciprocal, the divisor its last lane;
//! - the move: a `mad` (`offset * 1/size + coordinate`) whose addend is the
//!   quotient and whose result is what the one sampling instruction samples;
//! - the instruction of the form: `texld` (implicit), `texldb` (bias),
//!   `texldl` (level, and every vertex look-up), `texldd` (gradient);
//! - at an implicit level, the derivatives (`dsx`, `dsy`) are taken of the
//!   quotient, not of the undivided coordinate.
//!
//! Still refused by name: `textureProjGrad` without an offset, which waits
//! for the gradient family (`select/tex_grad.rs`).
//!
//! HOST-ONLY: what the compiler emits, decoded; never the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_proj_offset_gc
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

/// One decoded instruction as the listing prints it: the mnemonic (its
/// first word, without a type or condition suffix) and its operands
/// (`void` for an unused one).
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
            let word = s.split_whitespace().next().unwrap_or("").to_string();
            let operands = s[word.len()..].split(", ").map(|o| o.trim().to_string()).collect();
            let op = word.split('.').next().unwrap_or("").to_string();
            Line { op, operands }
        })
        .collect())
}

/// The register an operand names, without its swizzle, write mask or
/// absolute-value bars.
fn reg(operand: &str) -> &str {
    let o = operand.trim_matches('|');
    o.split('.').next().unwrap_or(o)
}

/// The swizzle an operand reads with, `xyzw` when it prints none.
fn swizzle(operand: &str) -> &str {
    operand.trim_matches('|').split_once('.').map_or("xyzw", |(_, s)| s)
}

/// The look-up function of a case.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Func {
    /// `textureProjOffset`, with a bias when the case says so.
    Proj,
    /// `textureProjLodOffset`.
    Lod,
    /// `textureProjGradOffset`.
    Grad,
}

/// One dEQP case: `<group>.<sampler>_<coord>[_bias]_<stage>`.
struct Case {
    func: Func,
    /// `sampler2D`, `isampler3D`, ...
    sampler: &'static str,
    three_d: bool,
    /// `vec3` or `vec4` (the 3D samplers' is always `vec4`).
    coord: &'static str,
    bias: bool,
    vertex: bool,
}

impl Case {
    fn label(&self) -> String {
        format!(
            "{:?} {} {}{} {}",
            self.func,
            self.sampler,
            self.coord,
            if self.bias { " bias" } else { "" },
            if self.vertex { "vertex" } else { "fragment" }
        )
    }

    /// The stage under test, written as es3fShaderTextureFunctionTests.cpp's
    /// `initShaderSources` does (the other stage only passes values through).
    fn source(&self) -> (u32, String) {
        let grad_t = if self.three_d { "vec3" } else { "vec2" };
        let off = if self.three_d { "ivec3(-8, 7, 3)" } else { "ivec2(-8, 7)" };
        let (tc, gx, gy, lb) = if self.vertex {
            ("a_in0", "a_in1", "a_in2", "a_in1")
        } else {
            ("v_texCoord", "v_gradX", "v_gradY", "v_lodBias")
        };
        let swz = if self.coord == "vec3" { ".xyz" } else { "" };
        let look = match self.func {
            Func::Proj if self.bias => format!("textureProjOffset(u_sampler, {tc}{swz}, {off}, {lb})"),
            Func::Proj => format!("textureProjOffset(u_sampler, {tc}{swz}, {off})"),
            Func::Lod => format!("textureProjLodOffset(u_sampler, {tc}{swz}, {lb}, {off})"),
            Func::Grad => format!("textureProjGradOffset(u_sampler, {tc}{swz}, {gx}, {gy}, {off})"),
        };
        let mut decl = format!(
            "uniform highp {} u_sampler;\nuniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n",
            self.sampler
        );
        decl += &format!("in highp vec4 {tc};\n");
        match self.func {
            Func::Grad => decl += &format!("in highp {grad_t} {gx};\nin highp {grad_t} {gy};\n"),
            Func::Lod => decl += &format!("in highp float {lb};\n"),
            Func::Proj if self.bias => decl += &format!("in highp float {lb};\n"),
            Func::Proj => {}
        }
        if self.vertex {
            (
                SHC_STAGE_VERTEX,
                format!(
                    "#version 300 es\nin highp vec4 a_position;\nout mediump vec4 v_color;\n{decl}void main()\n{{\n\t\
                     gl_Position = a_position;\n\tv_color = vec4({look})*u_scale + u_bias;\n}}\n"
                ),
            )
        } else {
            (
                SHC_STAGE_FRAGMENT,
                format!(
                    "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n{decl}void main()\n{{\n\t\
                     o_color = vec4({look})*u_scale + u_bias;\n}}\n"
                ),
            )
        }
    }

    /// The one sampling instruction the form ends in.
    fn lookup(&self) -> &'static str {
        match self.func {
            Func::Grad => "texldd",
            Func::Lod => "texldl",
            Func::Proj if self.vertex => "texldl",
            Func::Proj if self.bias => "texldb",
            Func::Proj => "texld",
        }
    }
}

/// The samplers dEQP uses in the three groups, and whether each is 3D.
const SAMPLERS: [(&str, bool); 6] = [
    ("sampler2D", false),
    ("isampler2D", false),
    ("usampler2D", false),
    ("sampler3D", true),
    ("isampler3D", true),
    ("usampler3D", true),
];

/// The non-shadow cases of the three groups, every sampler type dEQP uses.
fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    for func in [Func::Proj, Func::Lod, Func::Grad] {
        for (sampler, three_d) in SAMPLERS {
            let coords: &[&'static str] = if three_d { &["vec4"] } else { &["vec3", "vec4"] };
            for &coord in coords {
                for vertex in [false, true] {
                    let biases: &[bool] = if func == Func::Proj && !vertex { &[false, true] } else { &[false] };
                    for &bias in biases {
                        out.push(Case { func, sampler, three_d, coord, bias, vertex });
                    }
                }
            }
        }
    }
    out
}

/// Check one compiled case: the divide, the move of the quotient, and the
/// one sampling instruction reading the moved coordinate.
fn check(c: &Case) {
    let label = c.label();
    let (stage, src) = c.source();
    let code = compile(stage, &src).unwrap_or_else(|log| panic!("{label}: refused: {log}\n{src}"));
    let sampling = |l: &Line| l.op.starts_with("texld") || l.op == "txf";

    let looks: Vec<usize> = (0..code.len()).filter(|&i| sampling(&code[i])).collect();
    assert_eq!(looks.len(), 1, "{label}: one sampling instruction: {code:#?}");
    let t = looks[0];
    assert_eq!(code[t].op, c.lookup(), "{label}: the form's instruction: {code:#?}");

    /* The divide: `mul dst, coordinate, reciprocal` right after the `rcp`
     * of the coordinate's divisor lane. */
    let m = (1..t)
        .find(|&i| {
            code[i].op == "mul"
                && code[i - 1].op == "rcp"
                && reg(&code[i].operands[1]) == reg(&code[i - 1].operands[3])
                && reg(&code[i].operands[2]) == reg(&code[i - 1].operands[0])
        })
        .unwrap_or_else(|| panic!("{label}: no divide (rcp, then mul by it) before the look-up: {code:#?}"));
    let (rcp, mul) = (&code[m - 1].operands, &code[m].operands);
    let w = swizzle(&rcp[3]);
    assert!(w.len() == 4 && w.chars().all(|l| w.starts_with(l)), "{label}: the divisor is one lane: {rcp:?}");
    assert_eq!(swizzle(&mul[1]).chars().nth(3), w.chars().next(), "{label}: its last lane is the divisor: {code:#?}");
    let quotient = reg(&mul[0]).to_string();

    /* The move: the last `mad` before the look-up adds the scaled offset to
     * the quotient, and its result is what is sampled. */
    let mv = (m + 1..t)
        .rev()
        .find(|&i| code[i].op == "mad")
        .unwrap_or_else(|| panic!("{label}: no move of the quotient: {code:#?}"));
    assert_eq!(reg(&code[mv].operands[3]), quotient, "{label}: the offset is added to the quotient: {code:#?}");
    assert_eq!(
        reg(&code[t].operands[2]),
        reg(&code[mv].operands[0]),
        "{label}: the moved coordinate is sampled: {code:#?}"
    );
    assert!(
        (mv + 1..t).all(|i| reg(&code[i].operands[0]) != reg(&code[mv].operands[0]) || code[i].op == "add"),
        "{label}: nothing but the gradient's adds writes the moved register before the look-up: {code:#?}"
    );
    assert_eq!(code[t].operands[1], "tex0.xyzw", "{label}: unit 0, identity swizzle: {code:#?}");

    match c.lookup() {
        "texld" => {
            /* The level the hardware would pick, from the quotient's
             * derivatives (etnaviv `lower_tex_offset` after `lower_txp`). */
            for d in ["dsx", "dsy"] {
                let i = (m + 1..t)
                    .find(|&i| code[i].op == d)
                    .unwrap_or_else(|| panic!("{label}: no {d} of the quotient: {code:#?}"));
                assert_eq!(reg(&code[i].operands[1]), quotient, "{label}: {d} of the quotient: {code:#?}");
            }
            assert_eq!(code[t].operands[3], "void", "{label}: no SRC1: {code:#?}");
        }
        "texldd" => {
            /* `legalize_txd_derivatives`: the moved coordinate plus each
             * gradient, in SRC1 and SRC2. */
            assert!(code[t].operands[3] != "void" && code[t].operands[4] != "void", "{label}: {code:#?}");
        }
        _ => {
            assert!(code[t].operands[3] != "void", "{label}: the bias or level in SRC1: {code:#?}");
            assert_eq!(code[t].operands[4], "void", "{label}: no SRC2 (not a shadow look-up): {code:#?}");
        }
    }
}

/// `textureprojoffset.*`: implicit level, bias and vertex (level 0), 2D vec3
/// and vec4 and 3D, float and integer samplers.
#[test]
fn texture_proj_offset_divides_then_moves_the_quotient() {
    let all: Vec<Case> = cases().into_iter().filter(|c| c.func == Func::Proj).collect();
    assert!(!all.is_empty());
    all.iter().for_each(check);
}

/// `textureprojlodoffset.*`: the level form, fragment and vertex.
#[test]
fn texture_proj_lod_offset_divides_then_moves_the_quotient() {
    let all: Vec<Case> = cases().into_iter().filter(|c| c.func == Func::Lod).collect();
    assert!(!all.is_empty());
    all.iter().for_each(check);
}

/// `textureprojgradoffset.*`: the gradient form ends in the offset family's
/// `texldd`, the gradients as written (they are the divided coordinate's).
#[test]
fn texture_proj_grad_offset_divides_then_moves_the_quotient() {
    let all: Vec<Case> = cases().into_iter().filter(|c| c.func == Func::Grad).collect();
    assert!(!all.is_empty());
    all.iter().for_each(check);
}

/// The vec3 form divides by z: the front end puts the divisor in lane w
/// (ir.md, "Textures"), so `rcp` reads the coordinate's z through it.
#[test]
fn the_vec3_form_divides_by_its_third_lane() {
    for (coord, lane) in [("vec3", "zzzz"), ("vec4", "wwww")] {
        let c = Case { func: Func::Proj, sampler: "sampler2D", three_d: false, coord, bias: true, vertex: false };
        let (stage, src) = c.source();
        let code = compile(stage, &src).unwrap_or_else(|log| panic!("{}: refused: {log}", c.label()));
        let rcp = code.iter().find(|l| l.op == "rcp").expect("an rcp");
        assert_eq!(swizzle(&rcp.operands[3]), lane, "{}: {code:#?}", c.label());
    }
}

/// The projective family's refusal of the one form it cannot hand on yet,
/// as `select/tex_proj.rs` words it.
const PROJ_HAND_ON_NOT_SELECTED: &str =
    "a GC7000 projective look-up with a gradient (textureProjGrad) is not selected yet";

/// `textureProjGrad` without an offset is still refused by name: the
/// gradient family does not take a divided coordinate yet.
#[test]
fn texture_proj_grad_without_an_offset_is_still_refused_by_name() {
    let src = "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\nuniform highp sampler2D u_sampler;\n\
               in highp vec4 v_texCoord;\nin highp vec2 v_gradX;\nin highp vec2 v_gradY;\nvoid main()\n{\n\t\
               o_color = textureProjGrad(u_sampler, v_texCoord, v_gradX, v_gradY);\n}\n";
    match compile(SHC_STAGE_FRAGMENT, src) {
        Ok(code) => panic!("compiled ({code:#?}); expected the refusal {PROJ_HAND_ON_NOT_SELECTED:?}"),
        Err(log) => assert!(log.contains(PROJ_HAND_ON_NOT_SELECTED), "refused, but not by this family: {log}"),
    }
}
