// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the offset look-ups' compiler family (`select/tex_offset.rs`).
//!
//! dEQP-GLES3 `shaders.texture_functions.{textureoffset,texturelodoffset,
//! texturegradoffset,texelfetchoffset}.*` (es3fShaderTextureFunctionTests.cpp)
//! add a constant texel offset to the coordinate; on the GC7000 every one was
//! refused at compile (RC13). The look-up dispatcher (`select/tex_es3.rs`)
//! hands every float, non-shadow, non-projective look-up with an offset,
//! `texelFetchOffset` included, to the offset family (the projective offset
//! forms reach it through the projective family). The family moves the
//! coordinate as Mesa 26.2.1's etnaviv does (the instructions carry no
//! offset) and ends in the ordinary instruction of the form; these tests
//! compile every non-shadow, non-projective case of those four dEQP groups,
//! from the shader text dEQP generates (`initShaderSources`), and check the
//! decoded sequence: the arithmetic that moves the coordinate, in order, and
//! the one sampling instruction it ends in.
//!
//! Also pinned: `texelFetch` without an offset still compiles to one `txf`
//! and nothing else.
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

/// The look-up function of a case (es3fShaderTextureFunctionTests.cpp).
#[derive(Clone, Copy, PartialEq)]
enum Func {
    /// `textureOffset`, optionally with a bias.
    Texture,
    /// `textureLodOffset`.
    Lod,
    /// `textureGradOffset`.
    Grad,
    /// `texelFetchOffset`.
    Fetch,
}

/// The sampler shape of a case.
#[derive(Clone, Copy, PartialEq)]
enum Dim {
    D2,
    D2Array,
    D3,
}

/// One dEQP case: `shaders.texture_functions.<group>.<name>_<stage>`.
struct Case {
    group: &'static str,
    name: &'static str,
    func: Func,
    /// `sampler2D`, `isampler2DArray`, ...
    sampler: &'static str,
    dim: Dim,
    bias: bool,
    off: [i32; 3],
    vertex: bool,
}

impl Case {
    fn label(&self) -> String {
        format!("{}.{}_{}", self.group, self.name, if self.vertex { "vertex" } else { "fragment" })
    }

    /// The stage under test and its source, as `initShaderSources` writes
    /// it (the other stage only passes the values through).
    fn source(&self) -> (u32, String) {
        let tex_comps = if self.dim == Dim::D2 { 2 } else { 3 };
        let coord_t = format!("vec{tex_comps}");
        let grad_t = if self.dim == Dim::D3 { "vec3" } else { "vec2" };
        let is_grad = self.func == Func::Grad;
        let has_lod_bias = matches!(self.func, Func::Lod | Func::Fetch) || self.bias;
        let (base, int_coord) = match self.func {
            Func::Texture => ("texture", false),
            Func::Lod => ("textureLod", false),
            Func::Grad => ("textureGrad", false),
            Func::Fetch => ("texelFetch", true),
        };
        let mut vert = format!("#version 300 es\nin highp vec4 a_position;\nin highp {coord_t} a_in0;\n");
        if is_grad {
            vert += &format!("in highp {grad_t} a_in1;\nin highp {grad_t} a_in2;\n");
        } else if has_lod_bias {
            vert += "in highp float a_in1;\n";
        }
        let mut frag = String::from("#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n");
        if self.vertex {
            vert += "out mediump vec4 v_color;\n";
            frag += "in mediump vec4 v_color;\n";
        } else {
            vert += &format!("out highp {coord_t} v_texCoord;\n");
            frag += &format!("in highp {coord_t} v_texCoord;\n");
            if is_grad {
                vert += &format!("out highp {grad_t} v_gradX;\nout highp {grad_t} v_gradY;\n");
                frag += &format!("in highp {grad_t} v_gradX;\nin highp {grad_t} v_gradY;\n");
            }
            if has_lod_bias {
                vert += "out highp float v_lodBias;\n";
                frag += "in highp float v_lodBias;\n";
            }
        }
        let (tc, gx, gy, lb) = if self.vertex {
            ("a_in0", "a_in1", "a_in2", "a_in1")
        } else {
            ("v_texCoord", "v_gradX", "v_gradY", "v_lodBias")
        };
        let mut op = format!(
            "uniform highp {} u_sampler;\nuniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n",
            self.sampler
        );
        op += "\nvoid main()\n{\n";
        if self.vertex {
            op += "\tgl_Position = a_position;\n\tv_color = ";
        } else {
            op += "\to_color = ";
        }
        op += &format!("vec4({base}Offset(u_sampler, ");
        op += &if int_coord { format!("ivec{tex_comps}({tc})") } else { tc.to_string() };
        if is_grad {
            op += &format!(", {gx}, {gy}");
        }
        match self.func {
            Func::Lod => op += &format!(", {lb}"),
            Func::Fetch => op += &format!(", int({lb})"),
            _ => {}
        }
        let n = if self.dim == Dim::D3 { 3 } else { 2 };
        let comps: Vec<String> = self.off[..n].iter().map(|o| o.to_string()).collect();
        op += &format!(", ivec{n}({})", comps.join(", "));
        if self.bias {
            op += &format!(", {lb}");
        }
        op += "))*u_scale + u_bias;\n}\n";
        if self.vertex {
            (SHC_STAGE_VERTEX, vert + &op)
        } else {
            (SHC_STAGE_FRAGMENT, frag + &op)
        }
    }
}

/// One row of a dEQP case table: `(name, sampler, dim, bias, offset,
/// stages)`, stages as dEQP's flags (`v`, `f` or `vf` for BOTH).
type Row = (&'static str, &'static str, Dim, bool, [i32; 3], &'static str);

/// The non-shadow cases of `group`, one or two per table row.
fn cases(group: &'static str, func: Func, rows: &[Row]) -> Vec<Case> {
    let mut out = Vec::new();
    for &(name, sampler, dim, bias, off, stages) in rows {
        for vertex in [true, false] {
            if stages.contains(if vertex { 'v' } else { 'f' }) {
                out.push(Case { group, name, func, sampler, dim, bias, off, vertex });
            }
        }
    }
    out
}

/// `shaders.texture_functions.textureoffset`, its non-shadow rows.
fn texture_offset_cases() -> Vec<Case> {
    use Dim::*;
    let (a, b, c3, d3) = ([-8, 7, 0], [7, -8, 0], [-8, 7, 3], [7, 3, -8]);
    cases(
        "textureoffset",
        Func::Texture,
        &[
            ("sampler2d_fixed", "sampler2D", D2, false, a, "v"),
            ("sampler2d_fixed", "sampler2D", D2, false, b, "f"),
            ("sampler2d_float", "sampler2D", D2, false, a, "v"),
            ("sampler2d_float", "sampler2D", D2, false, b, "f"),
            ("isampler2d", "isampler2D", D2, false, a, "v"),
            ("isampler2d", "isampler2D", D2, false, b, "f"),
            ("usampler2d", "usampler2D", D2, false, a, "v"),
            ("usampler2d", "usampler2D", D2, false, b, "f"),
            ("sampler2d_bias_fixed", "sampler2D", D2, true, a, "f"),
            ("sampler2d_bias_float", "sampler2D", D2, true, b, "f"),
            ("isampler2d_bias", "isampler2D", D2, true, a, "f"),
            ("usampler2d_bias", "usampler2D", D2, true, b, "f"),
            ("sampler2darray_fixed", "sampler2DArray", D2Array, false, a, "v"),
            ("sampler2darray_fixed", "sampler2DArray", D2Array, false, b, "f"),
            ("sampler2darray_float", "sampler2DArray", D2Array, false, a, "v"),
            ("sampler2darray_float", "sampler2DArray", D2Array, false, b, "f"),
            ("isampler2darray", "isampler2DArray", D2Array, false, a, "v"),
            ("isampler2darray", "isampler2DArray", D2Array, false, b, "f"),
            ("usampler2darray", "usampler2DArray", D2Array, false, a, "v"),
            ("usampler2darray", "usampler2DArray", D2Array, false, b, "f"),
            ("sampler2darray_bias_fixed", "sampler2DArray", D2Array, true, a, "f"),
            ("sampler2darray_bias_float", "sampler2DArray", D2Array, true, b, "f"),
            ("isampler2darray_bias", "isampler2DArray", D2Array, true, a, "f"),
            ("usampler2darray_bias", "usampler2DArray", D2Array, true, b, "f"),
            ("sampler3d_fixed", "sampler3D", D3, false, c3, "v"),
            ("sampler3d_fixed", "sampler3D", D3, false, d3, "f"),
            ("sampler3d_float", "sampler3D", D3, false, [3, -8, 7], "v"),
            ("sampler3d_float", "sampler3D", D3, false, c3, "f"),
            ("isampler3d", "isampler3D", D3, false, d3, "v"),
            ("isampler3d", "isampler3D", D3, false, [3, -8, 7], "f"),
            ("usampler3d", "usampler3D", D3, false, c3, "v"),
            ("usampler3d", "usampler3D", D3, false, d3, "f"),
            ("sampler3d_bias_fixed", "sampler3D", D3, true, c3, "f"),
            ("sampler3d_bias_float", "sampler3D", D3, true, d3, "f"),
            ("isampler3d_bias", "isampler3D", D3, true, [3, -8, 7], "f"),
            ("usampler3d_bias", "usampler3D", D3, true, c3, "f"),
        ],
    )
}

/// `texturelodoffset`, `texturegradoffset` and `texelfetchoffset`, their
/// non-shadow rows.
fn lod_grad_fetch_cases() -> Vec<Case> {
    use Dim::*;
    let (a, b, c3, d3, e3) = ([-8, 7, 0], [7, -8, 0], [-8, 7, 3], [7, 3, -8], [3, -8, 7]);
    let mut v = cases(
        "texturelodoffset",
        Func::Lod,
        &[
            ("sampler2d_fixed", "sampler2D", D2, false, a, "vf"),
            ("sampler2d_float", "sampler2D", D2, false, b, "vf"),
            ("isampler2d", "isampler2D", D2, false, a, "vf"),
            ("usampler2d", "usampler2D", D2, false, b, "vf"),
            ("sampler2darray_fixed", "sampler2DArray", D2Array, false, a, "vf"),
            ("sampler2darray_float", "sampler2DArray", D2Array, false, b, "vf"),
            ("isampler2darray", "isampler2DArray", D2Array, false, a, "vf"),
            ("usampler2darray", "usampler2DArray", D2Array, false, b, "vf"),
            ("sampler3d_fixed", "sampler3D", D3, false, c3, "vf"),
            ("sampler3d_float", "sampler3D", D3, false, d3, "vf"),
            ("isampler3d", "isampler3D", D3, false, e3, "vf"),
            ("usampler3d", "usampler3D", D3, false, c3, "vf"),
        ],
    );
    v.extend(cases(
        "texturegradoffset",
        Func::Grad,
        &[
            ("sampler2d_fixed", "sampler2D", D2, false, a, "vf"),
            ("sampler2d_float", "sampler2D", D2, false, b, "vf"),
            ("isampler2d", "isampler2D", D2, false, a, "vf"),
            ("usampler2d", "usampler2D", D2, false, b, "vf"),
            ("sampler2darray_fixed", "sampler2DArray", D2Array, false, a, "vf"),
            ("sampler2darray_float", "sampler2DArray", D2Array, false, b, "vf"),
            ("isampler2darray", "isampler2DArray", D2Array, false, a, "vf"),
            ("usampler2darray", "usampler2DArray", D2Array, false, b, "vf"),
            ("sampler3d_fixed", "sampler3D", D3, false, c3, "vf"),
            ("sampler3d_float", "sampler3D", D3, false, d3, "v"),
            ("sampler3d_float", "sampler3D", D3, false, e3, "f"),
            ("isampler3d", "isampler3D", D3, false, c3, "vf"),
            ("usampler3d", "usampler3D", D3, false, d3, "v"),
            ("usampler3d", "usampler3D", D3, false, e3, "f"),
        ],
    ));
    v.extend(cases(
        "texelfetchoffset",
        Func::Fetch,
        &[
            ("sampler2d_fixed", "sampler2D", D2, false, a, "vf"),
            ("sampler2d_float", "sampler2D", D2, false, b, "vf"),
            ("isampler2d", "isampler2D", D2, false, a, "vf"),
            ("usampler2d", "usampler2D", D2, false, b, "vf"),
            ("sampler2darray_fixed", "sampler2DArray", D2Array, false, a, "vf"),
            ("sampler2darray_float", "sampler2DArray", D2Array, false, b, "vf"),
            ("isampler2darray", "isampler2DArray", D2Array, false, a, "vf"),
            ("usampler2darray", "usampler2DArray", D2Array, false, b, "vf"),
            ("sampler3d_fixed", "sampler3D", D3, false, c3, "vf"),
            ("sampler3d_float", "sampler3D", D3, false, d3, "vf"),
            ("isampler3d", "isampler3D", D3, false, e3, "vf"),
            ("usampler3d", "usampler3D", D3, false, c3, "vf"),
        ],
    ));
    v
}

/// `code` without its copies (`mov`, which the allocator places as it
/// needs), up to and including its sampling instruction, which must be the
/// only one; what follows it is the case's `* u_scale + u_bias` (and an
/// integer sampler's conversion), not the look-up's.
fn look_up_part<'a>(label: &str, code: &[&'a str]) -> Vec<&'a str> {
    let code: Vec<&str> = code.iter().copied().filter(|c| *c != "mov").collect();
    let sampling = |c: &&str| c.starts_with("tex") || *c == "txf";
    assert_eq!(
        code.iter().filter(|c| sampling(c)).count(),
        1,
        "{label}: one sampling instruction expected in {code:?}"
    );
    let end = code.iter().position(sampling).unwrap();
    code[..=end].to_vec()
}

/// A case's decoded sequence up to its sampling instruction, `mov`s left
/// out. One `rcp` per coordinate lane: the reciprocal is a scalar
/// instruction on this core.
fn expected(c: &Case) -> Vec<&'static str> {
    let rcp: &[&str] = if c.dim == Dim::D2 { &["rcp", "rcp"] } else { &["rcp", "rcp", "rcp"] };
    /* The offset scaled by a level's size (etnaviv `calculate_coord`): the
     * level as an integer, the base size shifted by it, at least 1 (`select`),
     * as a float, its reciprocal, then `offset * 1/size + coord`. */
    let at_level = |w: &mut Vec<&'static str>| {
        w.extend(["f2i", "rshift", "select", "i2f"]);
        w.extend(rcp);
        w.push("mad");
    };
    /* `floor`, then the clamp to the sampler's level range: max and min,
     * one `select` each. */
    let clamp = ["floor", "select", "select"];
    let mut w: Vec<&'static str> = Vec::new();
    match c.func {
        /* The coordinate and the level made integers by the shader
         * (`ivecN(..)`, `int(..)`), the integer add of the offset, and the
         * level made a float again for the `txf` (`legalize_txf_lod`), each
         * definition placed just before its reader (`alloc.rs`
         * `sink_definitions`). */
        Func::Fetch => w.extend(["f2i", "f2i", "add", "i2f", "txf"]),
        /* The base size (nir_lower_tex.c `lower_offset`): a bias, and a
         * vertex `textureOffset` (level 0). */
        Func::Texture if c.bias || c.vertex => {
            w.push("i2f");
            w.extend(rcp);
            w.push("mad");
            w.push(if c.bias { "texldb" } else { "texldl" });
        }
        /* etnaviv `lower_tex_offset`: the size-scaled derivatives' squared
         * lengths, the larger one's log2 (`log` writes two lanes, `mul`
         * makes the product), into the 4.4 fixed point (`mad`), masked and
         * sign-extended (`and`, `or`, `and`, `select`), back to a float and
         * rounded (`i2f`, `mad`), clamped, then the level's size. */
        Func::Texture => {
            let dp = if c.dim == Dim::D2 { "dp2" } else { "dp3" };
            w.extend(["dsy", "i2f", "mul", "dsx", "mul", dp, dp, "select", "log", "mul", "mad"]);
            w.extend(["and", "or", "and", "select", "i2f", "mad"]);
            w.extend(clamp);
            at_level(&mut w);
            w.push("texld");
        }
        /* etnaviv `lower_txl_offset`: `lod + 0.5`, rounded and clamped. */
        Func::Lod => {
            w.push("add");
            w.extend(clamp);
            at_level(&mut w);
            w.push("texldl");
        }
        /* etnaviv `lower_txd_offset`: the size-scaled gradients, the larger
         * magnitude per lane and across the lanes (`select`s), its log2 plus
         * 0.5 (the `log` product's `mul` fused with the add: `mad`), clamped,
         * then the level's size; `texldd` reads the moved coordinate plus
         * each gradient (`legalize_txd_derivatives`). */
        Func::Grad => {
            w.extend(["i2f", "mul", "mul", "select", "select"]);
            if c.dim == Dim::D3 {
                w.push("select");
            }
            w.extend(["log", "mad"]);
            w.extend(clamp);
            at_level(&mut w);
            w.extend(["add", "add", "texldd"]);
        }
    }
    w
}

/// Compile every case of `all` and compare its look-up part.
fn check(all: &[Case]) {
    assert!(!all.is_empty());
    for c in all {
        let (stage, src) = c.source();
        let label = c.label();
        let code = compile(stage, &src).unwrap_or_else(|log| panic!("{label}: refused: {log}\n{src}"));
        assert_eq!(look_up_part(&label, &code), expected(c), "{label}:\n{src}");
    }
}

/// Every non-shadow, non-projective `textureOffset` case compiles, the
/// coordinate moved before one sampling instruction.
#[test]
fn texture_offset_cases_compile() {
    check(&texture_offset_cases());
}

/// Every non-shadow `textureLodOffset`, `textureGradOffset` and
/// `texelFetchOffset` case compiles, the coordinate moved before one
/// sampling instruction.
#[test]
fn lod_grad_and_fetch_offset_cases_compile() {
    check(&lod_grad_fetch_cases());
}

/// `texelFetchOffset` is an integer add on the coordinate and the `txf`:
/// nothing else in a fragment shader that fetches at a literal level 0
/// besides the scale and bias of the result.
#[test]
fn texel_fetch_offset_is_one_add_and_the_fetch() {
    let src = "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\nflat in highp ivec2 v_p;\n\
               uniform highp sampler2D u_sampler;\nvoid main()\n{\n\to_color = texelFetchOffset(u_sampler, v_p, 0, ivec2(-8, 7));\n}\n";
    let code = compile(SHC_STAGE_FRAGMENT, src).unwrap_or_else(|log| panic!("refused: {log}"));
    assert_eq!(code.iter().filter(|c| **c != "mov").copied().collect::<Vec<_>>(), ["add", "txf"], "{code:?}");
}

/// No offset form refuses by the family's name any longer.
#[test]
fn no_offset_form_is_refused_by_the_offset_family() {
    for c in texture_offset_cases().iter().chain(lod_grad_fetch_cases().iter()) {
        let (stage, src) = c.source();
        if let Err(log) = compile(stage, &src) {
            assert!(!log.contains(OFFSET_NOT_SELECTED), "{}: {log}", c.label());
        }
    }
}

/// The family's refusal, as `select/tex_offset.rs` words it: kept for a
/// shape no family takes.
const OFFSET_NOT_SELECTED: &str = "a GC7000 offset look-up (textureOffset, texelFetchOffset) is not selected yet";

/// The shape the plain path already selects is not the family's: it still
/// compiles, to `txf`.
#[test]
fn the_shape_selected_today_still_compiles() {
    let src = "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\nuniform highp sampler2D u_sampler;\n\
               in highp vec4 v_texCoord;\nvoid main()\n{\n\to_color = texelFetch(u_sampler, ivec2(v_texCoord.xy), 0);\n}\n";
    let code = compile(SHC_STAGE_FRAGMENT, src)
        .unwrap_or_else(|log| panic!("texelfetch sampler2d_float_fragment: refused: {log}"));
    assert!(code.contains(&"txf"), "texelfetch sampler2d_float_fragment: no txf in {code:?}");
}
