// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A reader of `nir_print_shader`'s text, for tests: it builds the shader a
//! Mesa dump shows, so a pass's test is the dump before the pass, the pass,
//! and [`super::print`] against the dump after it.
//!
//! It reads what the printer writes for the vertex and fragment IO
//! passes, after the header of a whole shader's print (skipped): the
//! `decl_var` lines of the variables, the impl's body with
//! `if`s, loops, `break` and `continue`, and instructions of the kinds
//! ALU, `load_const`, `undefined`, phi, intrinsic, texture and `deref_var`,
//! an ALU instruction's `fp_math_ctrl` comment too. A phi's sources are
//! added when the whole body is read (a loop header's come from later
//! blocks). A texture instruction's fields that `print_tex_instr` does
//! not write are read as `nir_tex_instr_create` leaves them, but
//! `coord_components`, `is_array`, `is_shadow` and `is_new_style_shadow`,
//! which follow from its sources ([`tex_fields_from_srcs`]). A variable's
//! interpolation mode is read and dropped
//! ([`Var`] has none). An ALU opcode outside `REACHABLE` (`f2fmp` and
//! `f2f32` until milestone M3, the note's section 4.6; the `_pan` compares
//! of the NIR at selection), which the builder refuses, is made as a `mov`
//! of the printed size and then given its opcode: the IO passes only carry
//! such values along, and the selector reads the opcode as it is. Sources
//! are read by their `%n`; a def gets its `%n` from the text and the
//! core's own index when it is inserted, so a test prints
//! through [`super::print::print_shader`], which numbers the defs as Mesa's
//! `nir_print_shader` does.
//! Anything else panics (a test input that does not parse is a bad test).

extern crate std;
use std::string::String;
use std::vec::Vec;

use super::print::{ACCESS_NAMES, FRAG_RESULT_NAMES, INTERP_MODE_NAMES, VARYING_SLOT_NAMES, VERT_ATTRIB_NAMES};
use super::*;
use crate::shaderc::online::arena::Arena;

/// Every intrinsic of the generated table, to find one by Mesa's name.
pub(super) const INTRINSICS: [NirIntrinsic; 39] = [
    NirIntrinsic::AtestPan,
    NirIntrinsic::BlendPan,
    NirIntrinsic::BlendReturnPan,
    NirIntrinsic::CubeSselPan,
    NirIntrinsic::CubeTselPan,
    NirIntrinsic::CubefacePan,
    NirIntrinsic::Ddx,
    NirIntrinsic::Ddy,
    NirIntrinsic::Demote,
    NirIntrinsic::DemoteIf,
    NirIntrinsic::LeaBufPan,
    NirIntrinsic::LoadAttributePan,
    NirIntrinsic::LoadBarycentricPixel,
    NirIntrinsic::LoadBlendDescriptorPan,
    NirIntrinsic::LoadBlendInputPan,
    NirIntrinsic::LoadCumulativeCoveragePan,
    NirIntrinsic::LoadDeref,
    NirIntrinsic::LoadFrontFace,
    NirIntrinsic::LoadIdvsOutputBufIndexPan,
    NirIntrinsic::LoadInput,
    NirIntrinsic::LoadInterpolatedInput,
    NirIntrinsic::LoadNoperspectiveVaryingsPan,
    NirIntrinsic::LoadPixelCoord,
    NirIntrinsic::LoadSampleId,
    NirIntrinsic::LoadScratch,
    NirIntrinsic::LoadShaderOutputPan,
    NirIntrinsic::LoadTilePan,
    NirIntrinsic::LoadUbo,
    NirIntrinsic::LoadVarBufFlatPan,
    NirIntrinsic::LoadVarBufPan,
    NirIntrinsic::LoadVarPan,
    NirIntrinsic::LoadVarSpecialPan,
    NirIntrinsic::LoadViewportOffset,
    NirIntrinsic::LoadViewportScale,
    NirIntrinsic::StoreDeref,
    NirIntrinsic::StoreGlobal,
    NirIntrinsic::StoreGlobalPsizPan,
    NirIntrinsic::StoreOutput,
    NirIntrinsic::StoreScratch,
];

/// The texture ops a print names, as `print_tex_instr` writes them.
const TEXOPS: [(&str, TexOp); 9] = [
    ("tex", TexOp::Tex),
    ("txb", TexOp::Txb),
    ("txl", TexOp::Txl),
    ("txd", TexOp::Txd),
    ("txf", TexOp::Txf),
    ("txf_ms", TexOp::TxfMs),
    ("txs", TexOp::Txs),
    ("lod", TexOp::Lod),
    ("tg4", TexOp::Tg4),
];

/// `sampler_dim_name` (nir_print.c:1288-1299).
const DIMS: [(&str, SamplerDim); 10] = [
    ("1D", SamplerDim::D1),
    ("2D", SamplerDim::D2),
    ("3D", SamplerDim::D3),
    ("Cube", SamplerDim::Cube),
    ("Rect", SamplerDim::Rect),
    ("Buf", SamplerDim::Buf),
    ("External", SamplerDim::External),
    ("2D-MSAA", SamplerDim::Ms),
    ("Subpass", SamplerDim::Subpass),
    ("Subpass-MSAA", SamplerDim::SubpassMs),
];

/// The texture source types a print names (nir_print.c:2055-2154).
const TEX_SRCS: [(&str, TexSrcType); 19] = [
    ("coord", TexSrcType::Coord),
    ("projector", TexSrcType::Projector),
    ("comparator", TexSrcType::Comparator),
    ("offset", TexSrcType::Offset),
    ("bias", TexSrcType::Bias),
    ("lod", TexSrcType::Lod),
    ("min_lod", TexSrcType::MinLod),
    ("ms_index", TexSrcType::MsIndex),
    ("ddx", TexSrcType::Ddx),
    ("ddy", TexSrcType::Ddy),
    ("texture_deref", TexSrcType::TextureDeref),
    ("sampler_deref", TexSrcType::SamplerDeref),
    ("texture_offset", TexSrcType::TextureOffset),
    ("sampler_offset", TexSrcType::SamplerOffset),
    ("texture_handle", TexSrcType::TextureHandle),
    ("sampler_handle", TexSrcType::SamplerHandle),
    ("plane", TexSrcType::Plane),
    ("backend1", TexSrcType::Backend1),
    ("backend2", TexSrcType::Backend2),
];

struct Reader<'s, 'r, 'a> {
    sh: &'s mut Shader<'r, 'a>,
    /// The def of each `%n` of the text.
    defs: Vec<DefId>,
    cursor: Cursor,
    /// The open `if`s and loops, innermost last.
    open: Vec<CfId>,
    /// Each phi and its sources as printed, (`b<k>`, `%n`): a source may
    /// be defined after the phi (a loop header's), so they are added
    /// when the whole impl is read.
    phis: Vec<(InstrId, Vec<(u32, usize)>)>,
    /// The `// ...` comment of the line being read.
    comment: Option<&'static str>,
}

/// The shader `text` shows: its `decl_var` lines and its `impl main`.
pub fn shader<'r, 'a>(arena: &'r Arena<'a>, stage: Stage, text: &'static str) -> Shader<'r, 'a> {
    let mut sh = Shader::new(arena, stage).unwrap();
    let cursor = sh.after_impl();
    let mut rd = Reader { sh: &mut sh, defs: Vec::new(), cursor, open: Vec::new(), phis: Vec::new(), comment: None };
    let mut in_impl = false;
    /* `nir_print_shader`'s header (`shader: MESA_SHADER_VERTEX`, the
     * `shader_info` lines, nir_print.c:2625-2690) runs to the first
     * variable or function */
    let mut in_header = true;
    for line in text.lines() {
        let t = line.trim();
        if in_header {
            in_header = !(t.starts_with("decl_var ") || t.starts_with("decl_function") || t.starts_with("impl "));
            if in_header {
                continue;
            }
        }
        if t.is_empty() || t.starts_with("block ") || t.starts_with("// succs") || t.starts_with("decl_function") {
            continue;
        }
        if let Some(rest) = t.strip_prefix("decl_var ") {
            rd.decl_var(rest, in_impl);
        } else if t.starts_with("impl ") {
            in_impl = true;
        } else if let Some(rest) = t.strip_prefix("if %") {
            /* `if %n {`, or `if %n (0x..) {` for a constant condition */
            let n: usize = rest.trim_end_matches(" {").split(' ').next().unwrap().parse().unwrap();
            let mut b = Builder::at(rd.sh, rd.cursor);
            let nif = b.push_if(rd.defs[n]).unwrap();
            rd.cursor = b.cursor;
            rd.open.push(nif);
        } else if t == "} else {" {
            let nif = *rd.open.last().unwrap();
            assert!(matches!(rd.sh.cf(nif).kind, CfKind::If { .. }), "else of a loop");
            rd.cursor = Cursor::BeforeBlock(rd.sh.if_blocks(nif).first_else);
        } else if t == "loop {" {
            let mut b = Builder::at(rd.sh, rd.cursor);
            let lp = b.push_loop().unwrap();
            rd.cursor = b.cursor;
            rd.open.push(lp);
        } else if t == "}" {
            match rd.open.pop() {
                Some(c) => rd.cursor = rd.sh.after_cf_node(c),
                None => in_impl = false,
            }
        } else if t == "break" || t == "continue" {
            let kind = if t == "break" { JumpKind::Break } else { JumpKind::Continue };
            let mut b = Builder::at(rd.sh, rd.cursor);
            b.jump(kind).unwrap();
            rd.cursor = b.cursor;
        } else {
            assert!(in_impl, "not in the impl: {}", t);
            rd.instr(t);
        }
    }
    rd.phi_srcs();
    sh
}

/// The printed impl of `sh`, numbered as `nir_print_shader` numbers it.
pub fn printed(sh: &mut Shader) -> String {
    let mut out = String::new();
    super::print::print_shader(sh, &mut out).unwrap();
    out
}

/// The `impl main { ... }` part of a dump, as the printer writes it.
pub fn impl_of(dump: &str) -> String {
    let at = dump.find("impl main {").unwrap();
    let mut s = String::from("\n");
    s.push_str(&dump[at..]);
    s.push('\n');
    s
}

/// A pass's test on Mesa's text: the shader `before` shows reads back as
/// printed, `pass` runs, and the impl is `after`'s byte for byte (with
/// progress), or `before`'s unchanged (no progress) when `after` is `None`.
pub fn check(
    stage: Stage,
    before: &'static str,
    after: Option<&'static str>,
    pass: &mut dyn FnMut(&mut Shader) -> Result<bool, PassError>,
) {
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, stage, before);
    assert_eq!(printed(&mut sh), impl_of(before), "the case does not read back");
    let progress = pass(&mut sh).unwrap();
    assert_eq!(progress, after.is_some(), "progress");
    let got = printed(&mut sh);
    let want = impl_of(after.unwrap_or(before));
    for (k, (g, w)) in got.lines().zip(want.lines()).enumerate() {
        assert_eq!(g, w, "line {}:\n{}", k, got);
    }
    assert_eq!(got, want);
}

/// What `pass` gives on the shader `text` shows.
pub fn run(
    stage: Stage,
    text: &'static str,
    pass: &mut dyn FnMut(&mut Shader) -> Result<bool, PassError>,
) -> Result<bool, PassError> {
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, stage, text);
    pass(&mut sh)
}

/// `s` without the `// ...` comment at its end.
fn strip_comment(s: &str) -> &str {
    match s.find("  //") {
        Some(k) => s[..k].trim_end(),
        None => s.trim_end(),
    }
}

/// The text up to the `)` that closes the `(` at `s[0]`, and the rest.
fn paren(s: &str) -> (&str, &str) {
    assert!(s.starts_with('('), "no ( at {}", s);
    let mut depth = 0;
    for (k, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return (&s[1..k], &s[k + 1..]);
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced: {}", s)
}

/// `s` split at the `, ` that are outside parentheses.
fn split_top(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0, 0);
    let b = s.as_bytes();
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 && b.get(k + 1) == Some(&b' ') => {
                out.push(&s[start..k]);
                start = k + 2;
                k += 1;
            }
            _ => {}
        }
        k += 1;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn swizzle_of(s: &str) -> [u8; 16] {
    let mut swz = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    for (k, c) in s.chars().enumerate() {
        swz[k] = "xyzw".find(c).unwrap() as u8;
    }
    swz
}

/// An ALU instruction's `fp_math_ctrl` as `print_fp_math_ctrl` writes it
/// (nir_print.c:485-530): `exact` or one of its parts, then
/// `preserve:` and the kept classes. A part of `exact` is printed by its
/// first name only, so `no-contract` reads as that bit alone.
fn fp_math_ctrl(s: &str) -> u8 {
    let mut c = 0;
    for part in s.split(", ") {
        c |= match part {
            "exact" => fp::EXACT,
            "no-contract" => fp::NO_CONTRACT,
            "no-reassoc" => fp::NO_REASSOC,
            "no-transform" => fp::NO_TRANSFORM,
            _ => {
                let kept = part.strip_prefix("preserve:").unwrap_or_else(|| panic!("fp_math_ctrl {}", part));
                kept.split(',')
                    .map(|k| match k {
                        "sz" => fp::PRESERVE_SIGNED_ZERO,
                        "inf" => fp::PRESERVE_INF,
                        "nan" => fp::PRESERVE_NAN,
                        _ => panic!("preserve {}", k),
                    })
                    .fold(0, |a, b| a | b)
            }
        };
    }
    c
}

/// `float32`, `int32`, ... as `print_alu_type` writes them.
fn alu_type(s: &str) -> AluType {
    let digits = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let base = match &s[..digits] {
        "int" => AluType::INT,
        "uint" => AluType::UINT,
        "bool" => AluType::BOOL,
        "float" => AluType::FLOAT,
        _ => AluType::INVALID,
    };
    let size: u8 = if digits < s.len() { s[digits..].parse().unwrap() } else { 0 };
    AluType(base.0 | size)
}

/// The fields of a texture instruction `print_tex_instr` does not write,
/// as `glsl_to_nir` sets them (glsl_to_nir.cpp:2717-2743), from what the
/// print shows: `coord_components` is the coordinate's components;
/// `is_array` holds when they are more than the dimension has (a size
/// query: when its `comps` are; nir_tex_instr_dest_size, nir.c); a
/// comparator source means a shadow sampler, and a shadow look-up of one
/// component is a new-style one. A size query of a shadow sampler has no
/// comparator, so it reads as not shadow (no pass reads `is_shadow` of a
/// query).
fn tex_fields_from_srcs(tex: &mut Tex, srcs: &[(TexSrcType, DefId)], comps: u8, def_comps: impl Fn(DefId) -> u8) {
    let dim_comps = match tex.dim {
        SamplerDim::D1 | SamplerDim::Buf => 1,
        SamplerDim::D3 | SamplerDim::Cube => 3,
        _ => 2,
    };
    let coord = srcs.iter().find(|s| s.0 == TexSrcType::Coord).map(|s| def_comps(s.1));
    tex.coord_components = coord.unwrap_or(0);
    tex.is_array = match coord {
        Some(n) => n > dim_comps,
        None if tex.op == TexOp::Txs => comps > if tex.dim == SamplerDim::Cube { 2 } else { dim_comps },
        None => false,
    };
    tex.is_shadow = srcs.iter().any(|s| s.0 == TexSrcType::Comparator);
    tex.is_new_style_shadow = tex.is_shadow && comps == 1;
}

/// A sampler type's name (`[iu]sampler<dim>[Array][Shadow]`).
fn sampler_type(s: &str) -> Option<SamplerType> {
    let (sampled, rest) = match s.as_bytes().first()? {
        b'i' => (SampledType::Int, &s[1..]),
        b'u' => (SampledType::Uint, &s[1..]),
        _ => (SampledType::Float, s),
    };
    let rest = rest.strip_prefix("sampler")?;
    let (rest, shadow) = match rest.strip_suffix("Shadow") {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let (rest, array) = match rest.strip_suffix("Array") {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let dim = DIMS.iter().map(|d| d.1).find(|&d| SamplerType::dim_name(d) == Some(rest))?;
    Some(SamplerType { dim, array, shadow, sampled })
}

/// A GLSL type name as `glsl_get_type_name` writes it.
fn glsl_type(s: &str) -> Type {
    /* a printed `type#n` is Mesa's rename of a shared type name (the
     * uniform block's interface, `vec4[2]#0 uniform_0`) */
    let s = s.split('#').next().unwrap();
    let (s, array) = match s.find('[') {
        Some(k) => (&s[..k], s[k + 1..s.len() - 1].parse().unwrap()),
        None => (s, 0),
    };
    let scalar = |base| Type { base, vec: 1, cols: 1, array };
    let t = match s {
        "float" => scalar(BaseType::Float),
        "float16_t" => scalar(BaseType::Float16),
        "int" => scalar(BaseType::Int),
        "uint" => scalar(BaseType::Uint),
        "bool" => scalar(BaseType::Bool),
        _ if sampler_type(s).is_some() => scalar(BaseType::Sampler(sampler_type(s).unwrap())),
        _ => {
            let (base, rest) = if let Some(r) = s.strip_prefix("f16vec") {
                (BaseType::Float16, r)
            } else if let Some(r) = s.strip_prefix("ivec") {
                (BaseType::Int, r)
            } else if let Some(r) = s.strip_prefix("uvec") {
                (BaseType::Uint, r)
            } else if let Some(r) = s.strip_prefix("bvec") {
                (BaseType::Bool, r)
            } else if let Some(r) = s.strip_prefix("vec") {
                (BaseType::Float, r)
            } else if let Some(r) = s.strip_prefix("f16mat") {
                let n: u8 = r.parse().unwrap();
                return Type { base: BaseType::Float16, vec: n, cols: n, array };
            } else if let Some(r) = s.strip_prefix("mat") {
                let n: u8 = r.parse().unwrap();
                return Type { base: BaseType::Float, vec: n, cols: n, array };
            } else {
                panic!("type {}", s)
            };
            Type { base, vec: rest.parse().unwrap(), cols: 1, array }
        }
    };
    t
}

/// A location as `get_location_str` writes it for a vertex or fragment
/// shader.
fn location(s: &str) -> i32 {
    if let Some(k) = VERT_ATTRIB_NAMES.iter().position(|&n| n == s) {
        return k as i32;
    }
    if let Some(k) = FRAG_RESULT_NAMES.iter().position(|&n| n == s) {
        return k as i32;
    }
    if let Some(k) = VARYING_SLOT_NAMES.iter().position(|&n| n == s) {
        return k as i32;
    }
    if let Some(r) = s.strip_prefix("VARYING_SLOT_VAR") {
        return 32 + r.parse::<i32>().unwrap();
    }
    /* `~0`: no location (-1) */
    if s == "~0" {
        return -1;
    }
    s.parse().unwrap()
}

impl<'s, 'r, 'a> Reader<'s, 'r, 'a> {
    /// `<mode> <interpolation> none [precision] <type> <name> [(<loc>[.xyzw], <driver location>, <binding>)]`;
    /// a temporary has an empty mode: a shader temporary before the impl,
    /// a function temporary in it.
    fn decl_var(&mut self, rest: &'static str, in_impl: bool) {
        let (mode_name, rest) = match rest.strip_prefix(' ') {
            Some(r) => ("", r),
            None => rest.split_once(' ').unwrap(),
        };
        let m = match mode_name {
            "" if in_impl => mode::FUNCTION_TEMP,
            "" => mode::SHADER_TEMP,
            "shader_in" => mode::SHADER_IN,
            "shader_out" => mode::SHADER_OUT,
            "uniform" => mode::UNIFORM,
            "ubo" => mode::MEM_UBO,
            "system" => mode::SYSTEM_VALUE,
            _ => panic!("mode {}", mode_name),
        };
        let (interp, rest) = rest.split_once(' ').unwrap();
        assert!(INTERP_MODE_NAMES.contains(&interp), "interpolation {}", interp);
        let rest = rest.strip_prefix("none ").unwrap();
        let mut words = rest.split(' ');
        let mut w = words.next().unwrap();
        let precision = match w {
            "highp" => 1,
            "mediump" => 2,
            "lowp" => 3,
            _ => 0,
        };
        if precision != 0 {
            w = words.next().unwrap();
        }
        let ty = glsl_type(w);
        let name = words.next().unwrap();
        /* A printed `name#n` is Mesa's rename of a shared name. */
        let name = name.split('#').next().unwrap();
        let (mut loc, mut frac, mut driver_location) = (-1, 0, 0);
        let tail: Vec<&str> = words.collect();
        if !tail.is_empty() {
            let t = tail.join(" ");
            let (inner, _) = paren(t.trim());
            let parts = split_top(inner);
            let (l, comps) = parts[0].split_once('.').unwrap_or((parts[0], ""));
            loc = location(l);
            frac = comps.chars().next().map_or(0, |c| "xyzw".find(c).unwrap() as u8);
            driver_location = parts[1].parse().unwrap();
        }
        self.sh
            .var_create(Var { mode: m, ty, precision, location: loc, location_frac: frac, driver_location, name })
            .unwrap();
    }

    fn var_by_name(&self, name: &str) -> VarId {
        let base = name.split('#').next().unwrap();
        let suffix: Option<u32> = name.split_once('#').map(|(_, n)| n.parse().unwrap());
        /* `name#n` is the (n+1)-th rename; with one shared name it is the
         * (n+2)-th variable of that name. */
        let mut seen = 0;
        let want = suffix.map_or(0, |n| n + 1);
        for v in 0..self.sh.num_vars() {
            if self.sh.var(VarId(v)).name == base {
                if seen == want {
                    return VarId(v);
                }
                seen += 1;
            }
        }
        panic!("no variable {}", name)
    }

    /// The sources of an ALU or intrinsic: `%n[.swz] [(annotation)]`, ...
    fn srcs(&self, s: &str) -> Vec<AluSrc> {
        split_top(s)
            .into_iter()
            .map(|p| {
                let p = p.trim();
                let p = p.strip_prefix('%').unwrap_or_else(|| panic!("source {}", p));
                /* `%n`, then a constant's ` (values)`, then `.swz` */
                let end = p.find(|c: char| !c.is_ascii_digit()).unwrap_or(p.len());
                let n: usize = p[..end].parse().unwrap();
                let mut rest = &p[end..];
                if let Some(r) = rest.strip_prefix(' ') {
                    rest = paren(r).1;
                }
                let swz = rest.strip_prefix('.').unwrap_or("");
                AluSrc { def: self.defs[n], swizzle: swizzle_of(swz) }
            })
            .collect()
    }

    fn set_def(&mut self, n: usize, d: DefId) {
        if self.defs.len() <= n {
            self.defs.resize(n + 1, DefId::NONE);
        }
        self.defs[n] = d;
    }

    fn insert(&mut self, i: InstrId) {
        let mut b = Builder::at(self.sh, self.cursor);
        b.insert(i).unwrap();
        self.cursor = b.cursor;
    }

    /// The phis' sources, once every block and def is read: `b<k>` is the
    /// block `nir_index_blocks` numbers `k`, as the printer numbers it.
    fn phi_srcs(&mut self) {
        self.sh.index_blocks();
        let mut blocks = Vec::new();
        let mut b = self.sh.start_block();
        while !b.is_none() {
            blocks.push(b);
            b = self.sh.block_cf_tree_next(b);
        }
        for (phi, srcs) in core::mem::take(&mut self.phis) {
            for (k, n) in srcs {
                let pred = *blocks.iter().find(|&&b| self.sh.block(b).index == k).unwrap();
                self.sh.phi_add_src(phi, pred, self.defs[n]).unwrap();
            }
        }
    }

    /// `phi b<k>: %n[ (value)], ...`, the def's `%n`, components and bits.
    fn phi(&mut self, srcs: &str, n: usize, comps: u8, bits: u8) {
        let i = self.sh.phi_create(comps, bits).unwrap();
        let srcs = split_top(srcs)
            .into_iter()
            .map(|p| {
                let (b, d) = p.split_once(": %").unwrap();
                let k: u32 = b.strip_prefix('b').unwrap().parse().unwrap();
                let d = d.split(' ').next().unwrap();
                (k, d.parse().unwrap())
            })
            .collect();
        self.phis.push((i, srcs));
        self.insert(i);
        let d = self.sh.instr(i).def;
        self.set_def(n, d);
    }

    fn instr(&mut self, t: &'static str) {
        self.comment = t.find("  // ").map(|k| t[k + 5..].trim_end());
        let t = strip_comment(t);
        if let Some(rest) = t.strip_prefix('@') {
            self.intrinsic(rest, None);
            return;
        }
        /* `<bits>[x<n>] %<n> = <rest>` */
        let (size, rest) = t.split_once(' ').unwrap();
        let (bits, comps) = match size.split_once('x') {
            Some((b, c)) => (b.parse::<u8>().unwrap(), c.parse::<u8>().unwrap()),
            None => (size.parse::<u8>().unwrap(), 1),
        };
        let rest = rest.trim_start();
        let (name, rest) = rest.split_once(" = ").unwrap();
        let n: usize = name.strip_prefix('%').unwrap().parse().unwrap();
        if let Some(r) = rest.strip_prefix("phi ") {
            self.phi(r, n, comps, bits);
            return;
        }
        let i = if let Some(r) = rest.strip_prefix("load_const ") {
            let (inner, _) = paren(r);
            let values: Vec<u64> = split_top(inner)
                .into_iter()
                .map(|v| match v {
                    "true" => 1,
                    "false" => 0,
                    _ => {
                        let h = v.split(' ').next().unwrap().strip_prefix("0x").unwrap();
                        u64::from_str_radix(h, 16).unwrap()
                    }
                })
                .collect();
            assert_eq!(values.len(), comps as usize);
            self.sh.load_const_create(bits, &values).unwrap()
        } else if rest == "undefined" {
            self.sh.undef_create(comps, bits).unwrap()
        } else if let Some(r) = rest.strip_prefix('@') {
            self.intrinsic(r, Some((n, comps, bits)));
            return;
        } else if let Some(r) = rest.strip_prefix('(') {
            self.tex(r, comps, bits)
        } else if let Some(r) = rest.strip_prefix("deref_array &(*%") {
            /* `&(*%p)[c]`: a constant index is printed by value; the case's
             * first 32-bit load_const of that value is taken as the index.
             * `&(*%p)[%i]`: the index is the def `%i`. */
            let (p, r) = r.split_once(")[").unwrap();
            let parent = self.defs[p.parse::<usize>().unwrap()];
            let idx = r.split(']').next().unwrap();
            let index = if let Some(i) = idx.strip_prefix('%') {
                self.defs[i.parse::<usize>().unwrap()]
            } else {
                let c: u64 = idx.parse().unwrap();
                *self
                    .defs
                    .iter()
                    .find(|&&d| {
                        !d.is_none() && {
                            let i = self.sh.def_instr(d);
                            matches!(self.sh.instr(i).kind, Kind::LoadConst { .. })
                                && self.sh.def(d).bits == 32
                                && self.sh.const_values(i) == [c]
                        }
                    })
                    .unwrap()
            };
            self.sh.deref_array_create(parent, index).unwrap()
        } else if let Some(r) = rest.strip_prefix("deref_var &") {
            let name = r.split(' ').next().unwrap();
            let v = self.var_by_name(name);
            self.sh.deref_var_create(v).unwrap()
        } else {
            /* `<op>[.nsw][.nuw] <srcs>[ // <fp_math_ctrl>]` */
            let (rest, ctrl) = match rest.split_once(" // ") {
                Some((r, c)) => (r, fp_math_ctrl(c)),
                None => (rest, 0),
            };
            let (op_name, srcs) = rest.split_once(' ').unwrap();
            let mut parts = op_name.split('.');
            let name = parts.next().unwrap();
            let op = NirOp::from_name(name).unwrap_or_else(|| panic!("opcode {}", name));
            let (mut nsw, mut nuw) = (false, false);
            for f in parts {
                match f {
                    "nsw" => nsw = true,
                    "nuw" => nuw = true,
                    _ => panic!("flag {}", f),
                }
            }
            let srcs = self.srcs(srcs);
            let i = if op.is_reachable() {
                self.sh.alu_create(op, &srcs, comps, bits).unwrap()
            } else {
                let i = self.sh.alu_create(NirOp::Mov, &srcs, comps, bits).unwrap();
                if let Kind::Alu { op: ref mut o, .. } = self.sh.instr_mut(i).kind {
                    *o = op;
                }
                i
            };
            if let Kind::Alu { nsw: ref mut s, nuw: ref mut u, fp_math_ctrl: ref mut f, .. } = self.sh.instr_mut(i).kind
            {
                *s = nsw;
                *u = nuw;
                *f = ctrl;
            }
            i
        };
        self.insert(i);
        let d = self.sh.instr(i).def;
        self.set_def(n, d);
    }

    /// `name [(srcs)] [(indices)]`, with the def's `%n`, components and
    /// bits when it has one.
    fn intrinsic(&mut self, t: &'static str, def: Option<(usize, u8, u8)>) {
        let (name, mut rest) = t.split_once(' ').unwrap_or((t, ""));
        let op = INTRINSICS.into_iter().find(|o| o.name() == name).unwrap_or_else(|| panic!("intrinsic {}", name));
        let info = op.info();
        let mut srcs = Vec::new();
        if !info.src_components.is_empty() {
            let (inner, r) = paren(rest.trim_start());
            srcs = self.srcs(inner).into_iter().map(|s| s.def).collect();
            rest = r;
        }
        /* num_components: the def's for a load of variable size, else the
         * variable-size source's (nir_intrinsic_instr::num_components). */
        let num_components = if info.has_dest && info.dest_components == 0 {
            def.unwrap().1
        } else if let Some(k) = info.src_components.iter().position(|&c| c == 0) {
            self.sh.def(srcs[k]).comps
        } else {
            0
        };
        let dest = def.map(|(_, c, b)| (c, b));
        let i = self.sh.intrinsic_create(op, num_components, &srcs, dest).unwrap();
        if !info.indices.is_empty() {
            let (inner, _) = paren(rest.trim_start());
            let mut items = split_top(inner);
            /* an `fp_math_ctrl` index prints its parts with `, ` between
             * them (nir_print.c:1852-1859); it is the last index of the
             * intrinsics that have it (`ddx`, `ddy`) */
            if info.indices.last().map(|x| x.0) == Some(NirIndex::FpMathCtrl) && items.len() > info.indices.len() {
                let at = items[info.indices.len() - 1].as_ptr() as usize - inner.as_ptr() as usize;
                items.truncate(info.indices.len() - 1);
                items.push(&inner[at..]);
            }
            assert_eq!(items.len(), info.indices.len(), "{}: {}", name, inner);
            for (&(idx, _), item) in info.indices.iter().zip(items) {
                self.index(i, op, idx, item);
            }
        }
        self.name(i, name);
        self.insert(i);
        if let Some((n, _, _)) = def {
            let d = self.sh.instr(i).def;
            self.set_def(n, d);
        }
    }

    /// An IO intrinsic's `// name` is its `nir_intrinsic_instr::name`: the
    /// variable of that name, or a variable no longer declared (mode 0, as
    /// `nir_remove_dead_variables` leaves one) that only carries it.
    fn name(&mut self, i: InstrId, op_name: &str) {
        let io = matches!(
            op_name,
            "load_uniform"
                | "load_input"
                | "load_per_primitive_input"
                | "load_interpolated_input"
                | "load_per_vertex_input"
                | "load_output"
                | "store_output"
                | "store_per_vertex_output"
                | "store_per_view_output"
        );
        let Some(c) = self.comment.filter(|_| io) else { return };
        let v = match (0..self.sh.num_vars()).map(VarId).find(|&v| self.sh.var(v).name == c) {
            Some(v) => v,
            None => {
                let ty = Type::vec(BaseType::Float, 1);
                let var =
                    Var { mode: 0, ty, precision: 0, location: -1, location_frac: 0, driver_location: 0, name: c };
                self.sh.var_create(var).unwrap()
            }
        };
        self.sh.set_intrinsic_name(i, v);
    }

    /// `(<dest type>)<op> <src> (<type>), ..., [<field>, ...] <dim>` as
    /// `print_tex_instr` writes it (nir_print.c:1922-2186), after the `(`.
    fn tex(&mut self, t: &str, comps: u8, bits: u8) -> InstrId {
        let (ty, rest) = t.split_once(')').unwrap();
        let (op_name, rest) = rest.split_once(' ').unwrap();
        let op = TEXOPS.iter().find(|o| o.0 == op_name).unwrap_or_else(|| panic!("texture op {}", op_name)).1;
        let mut tex = Tex {
            op,
            dim: SamplerDim::D1,
            dest_type: alu_type(ty),
            coord_components: 0,
            is_array: false,
            is_shadow: false,
            is_new_style_shadow: false,
            is_sparse: false,
            component: 0,
            array_is_lowered_cube: false,
            is_gather_implicit_lod: false,
            skip_helpers: false,
            /* `default_tg4_offsets` (nir.c:953-958) */
            tg4_offsets: [[0, 1], [1, 1], [1, 0], [0, 0]],
            texture_non_uniform: false,
            sampler_non_uniform: false,
            embedded_sampler: false,
            offset_non_uniform: false,
            can_speculate: false,
            texture_index: 0,
            sampler_index: 0,
            backend_flags: 0,
        };
        let mut srcs = Vec::new();
        let items = split_top(rest);
        let (dim, fields) = items.split_last().unwrap();
        tex.dim = DIMS.iter().find(|d| d.0 == *dim).unwrap_or_else(|| panic!("sampler dim {}", dim)).1;
        for item in fields {
            if item.starts_with('%') {
                /* `%n [(constant)] (<source type>)` */
                let at = item.rfind(" (").unwrap();
                let name = item[at + 2..].strip_suffix(')').unwrap();
                let src_type = TEX_SRCS.iter().find(|x| x.0 == name).unwrap_or_else(|| panic!("source {}", name)).1;
                srcs.push((src_type, self.srcs(&item[..at])[0].def));
            } else if let Some(v) = item.strip_suffix(" (texture)") {
                tex.texture_index = v.parse().unwrap();
            } else if let Some(v) = item.strip_suffix(" (sampler)") {
                tex.sampler_index = v.parse().unwrap();
            } else if let Some(v) = item.strip_suffix(" (gather_component)") {
                tex.component = v.parse().unwrap();
            } else if let Some(v) = item.strip_prefix("backend_flags=0x") {
                tex.backend_flags = u32::from_str_radix(v, 16).unwrap();
            } else {
                match *item {
                    "implicit lod" => tex.is_gather_implicit_lod = true,
                    "texture non-uniform" => tex.texture_non_uniform = true,
                    "sampler non-uniform" => tex.sampler_non_uniform = true,
                    "sparse" => tex.is_sparse = true,
                    "skip_helpers" => tex.skip_helpers = true,
                    _ => panic!("texture field {}", item),
                }
            }
        }
        tex_fields_from_srcs(&mut tex, &srcs, comps, |d| self.sh.def(d).comps);
        self.sh.tex_create(tex, &srcs, comps, bits).unwrap()
    }

    fn index(&mut self, i: InstrId, op: NirIntrinsic, idx: NirIndex, item: &str) {
        if idx == NirIndex::IoSemantics {
            let r = item.strip_prefix("io location=").unwrap();
            let mut words = r.split(' ');
            let loc = location(words.next().unwrap());
            let mut io = IoSemantics { location: loc as u8, ..IoSemantics::default() };
            for w in words {
                if let Some(n) = w.strip_prefix("slots=") {
                    io.num_slots = n.parse().unwrap();
                } else {
                    match w {
                        "mediump" => io.medium_precision = true,
                        "no_signed_zero" => io.no_signed_zero = true,
                        "no_varying" => io.no_varying = true,
                        "no_sysval_output" => io.no_sysval_output = true,
                        _ => panic!("io flag {}", w),
                    }
                }
            }
            self.sh.set_io_semantics(i, io);
            return;
        }
        if idx == NirIndex::IoXfb {
            assert_eq!(item, "xfb()");
            return;
        }
        if idx == NirIndex::FpMathCtrl {
            let v = if item == "fp-fast-math" { 0 } else { fp_math_ctrl(item) };
            self.sh.set_index(i, idx, i32::from(v));
            return;
        }
        let (key, value) = item.split_once('=').unwrap();
        let v: i32 = match idx {
            NirIndex::WriteMask => {
                assert_eq!(key, "wrmask");
                value.chars().map(|c| 1 << "xyzw".find(c).unwrap()).sum()
            }
            NirIndex::SrcType | NirIndex::DestType => alu_type(value).0 as i32,
            NirIndex::InterpMode => INTERP_MODE_NAMES.iter().position(|&n| n == value).unwrap() as i32,
            NirIndex::Access => {
                if value == "none" {
                    0
                } else {
                    value.split('|').map(|a| 1 << ACCESS_NAMES.iter().position(|&n| n == a).unwrap()).sum()
                }
            }
            _ => {
                assert_eq!(key, idx.info().name, "{}", op.name());
                value.parse().unwrap()
            }
        };
        self.sh.set_index(i, idx, v);
    }
}

/// Sampler types keep their dimension, array, shadow and result type:
/// their derefs print back as Mesa printed them (deref names from
/// cube_fau_es3highp and texmore_2; the others are made up).
#[test]
fn sampler_derefs_read_back() {
    const TEXT: &str = "decl_var uniform INTERP_MODE_NONE none highp samplerCube s (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D[2] u_tex0 (1, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp isampler2DArray ia (2, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp sampler2DShadow sh (3, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &s (uniform highp samplerCube)
    32    %1 = deref_var &u_tex0 (uniform lowp sampler2D[2])
    32    %2 = deref_var &ia (uniform highp isampler2DArray)
    32    %3 = deref_var &sh (uniform highp sampler2DShadow)
               // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Fragment, TEXT);
    let BaseType::Sampler(ia) = sh.var(VarId(2)).ty.base else { panic!("a sampler") };
    assert_eq!(ia, SamplerType { dim: SamplerDim::D2, array: true, shadow: false, sampled: SampledType::Int });
    assert_eq!(printed(&mut sh), impl_of(TEXT));
}

/// A whole shader's print, as the shim's `BIFROST_MESA_DEBUG=shaders`
/// gives it at selection: the header is skipped, a sampler and the
/// uniform block's renamed type (`vec4[2]#0`) are read, and an ALU line's
/// `fp_math_ctrl` and an opcode outside `REACHABLE` (`flt_pan`) print back
/// as they were. The lines are cut from tools/mali/testdata/
/// alu_fsat.stderr (vs.varying), deqp_constop_nz_shared_vs (vs.position,
/// `flt_pan`), uniload_vs_array_z (the block) and gm2_texvert_2 (the
/// sampler), and padded as Mesa pads a print of five defs.
#[test]
fn a_print_at_selection_reads_back() {
    const TEXT: &str = "shader: MESA_SHADER_VERTEX
name: GLSL1
num_ubos: 2
decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_s0 (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp vec4[2] u (0, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[2]#0 uniform_0 (0, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000 = 0.000000)
    32x3  %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=12)
    32    %2 = fclamp_pos %1.y // preserve:inf,nan
    32    %3 = ffma %2, %0 (0.000000), %2 // exact, preserve:inf,nan
    32    %4 = flt_pan %3, %0 (0.000000) // preserve:inf
               // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Vertex, TEXT);
    assert_eq!(sh.num_vars(), 3);
    assert_eq!(
        sh.var(VarId(0)).ty.base,
        BaseType::Sampler(SamplerType {
            dim: SamplerDim::D2,
            array: false,
            shadow: false,
            sampled: SampledType::Float
        })
    );
    assert_eq!(sh.var(VarId(2)).ty.array, 2);
    assert_eq!(printed(&mut sh), impl_of(TEXT));
}

/// [`INTRINSICS`] is the generated table, in its order: an intrinsic
/// gen_nir_tables.py adds is read once it is added here.
#[test]
fn the_reader_knows_every_intrinsic_of_the_table() {
    assert_eq!(INTRINSICS.len(), super::intrinsics::NIR_INTRINSIC_INFOS.len());
    for (k, op) in INTRINSICS.iter().enumerate() {
        assert_eq!(*op as usize, k, "{}", op.name());
    }
}

/// The fragment intrinsics of step S11d read back as Mesa prints them:
/// `load_var_buf_flat_pan` (intbool_89_flatlast), `load_pixel_coord` and
/// `load_var_special_pan`'s `flags` (deqp_misc_fragcoord_xyz), `ddx` and
/// `ddy` with their `fp_math_ctrl` (alu_deriv's `fp-fast-math`; a kept
/// class as print_fp_math_ctrl writes it), `load_front_face`
/// (builtin_49), `demote_if` and `demote`, and `load_scratch` /
/// `store_scratch` (deqp_arith_indexing_dynamic_select_fs_none), cut
/// and renumbered.
#[test]
fn the_fragment_intrinsics_read_back() {
    const TEXT: &str = "shader: MESA_SHADER_FRAGMENT
name: GLSL1
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32x4   %1 = @load_var_buf_flat_pan (%0 (0x0)) (src_type=uint32, io location=32 slots=1)
    16x2   %2 = @load_pixel_coord
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_NOPERSPECTIVE)
    32     %4 = @load_var_special_pan (%3) (flags=3)
    16     %5 = f2f16 %4
    16     %6 = @ddx (%5) (fp-fast-math)
    16     %7 = @ddy (%6) (preserve:sz,inf,nan)
    32     %8 = @load_front_face
    32     %9 = flt_pan %4, %0 (0.000000) // preserve:inf
                @demote_if (%9)
                @demote
                @store_scratch (%4, %0 (0x0)) (align_mul=256, align_offset=0, wrmask=x)
    16    %10 = @load_scratch (%0 (0x0)) (access=none, align_mul=2, align_offset=0)
                // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Fragment, TEXT);
    assert_eq!(printed(&mut sh), impl_of(TEXT));
}

/// Texture instructions read back as `print_tex_instr` writes them, each a
/// whole fragment print at selection (tools/mali/nir_refs.sh's
/// `fs.select.raw` of the pair named): case114_f (a cube look-up at an
/// explicit level, `txl` with `backend_flags=0x40`, and its
/// `cubeface_pan`, `cube_ssel_pan` and `cube_tsel_pan`),
/// deqp_arith_random_frcp_fs_mediump (a biased `txb` into fp16, flags
/// 0x60), fbload_fbload (a `txf`, which prints no sampler and no flags)
/// and deqp_unitype_fsivec4 (a constant coordinate, printed as floats).
#[test]
fn the_texture_instructions_read_back() {
    /* case114_f */
    const T0: &str = "shader: MESA_SHADER_FRAGMENT
name: GLSL1
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32     %3 = mov %2.y
    32     %4 = load_const (0x3f800000 = 1.000000 = 1065353216)
    32     %5 = mov %2.x
    32x2   %6 = @cubeface_pan (%4 (0x3f800000), %5, %3)
    32     %7 = mov %6.y
    32     %8 = @cube_ssel_pan (%3, %4 (0x3f800000), %7)
    32     %9 = @cube_tsel_pan (%5, %3, %7)
    32    %10 = frcp %6.x
    32    %11 = load_const (0x3f000000 = 0.500000)
    32    %12 = fmul %11 (0.500000), %10
    32    %13 = ffma %8, %12, %11 (0.500000)
    32    %14 = fsat %13
    32    %15 = ffma %9, %12, %11 (0.500000)
    32    %16 = fsat %15
    32    %17 = load_const (0x1fffffff = 536870911)
    32    %18 = bitfield_select %17 (0x1fffffff), %14, %6.y
    32    %19 = load_const (0x3d800000 = 0.062500)
    32    %20 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %21 = fmul %20, %19 (0.062500)
    32    %22 = fsat_signed %21
    32    %23 = load_const (0x45800000 = 4096.000000)
    32    %24 = fmul %22, %23 (4096.000000)
    16    %25 = f2i16 %24
    32    %26 = u2u32 %25
    32x3  %27 = vec3 %18, %16, %26
    32x2  %28 = load_const (0x20001800, 0x00000000) = (536877056, 0)
    32x4  %29 = (float32)txl %28 (0x20001800, 0x0) (texture_handle), %27 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x40, Cube
    32    %30 = @load_cumulative_coverage_pan
    32    %31 = mov %29.w
    32    %32 = @atest_pan (%30, %31)
    64    %33 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%32, %33, %29) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float32)
                // succs: b1
    block b1:
}
";
    /* deqp_arith_random_frcp_fs_mediump */
    const T1: &str = "shader: MESA_SHADER_FRAGMENT
name: GLSL1
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x2   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16     %3 = f2f16 %2.x
    32     %4 = load_const (0xc1400000 = -12.000000)
    32     %5 = fmul %4 (-12.000000), %2.x
    32     %6 = fneg %2.y
    16     %7 = load_const (0x3c00 = 1.000000)
    16     %8 = fadd %7 (1.000000), %3
    32     %9 = f2f32 %8
    32    %10 = frcp %6
    32    %11 = fmul %5, %10
    32    %12 = load_const (0x3d800000 = 0.062500)
    32    %13 = fmul %9, %12 (0.062500)
    32    %14 = fsat_signed %13
    32    %15 = load_const (0x45800000 = 4096.000000)
    32    %16 = fmul %14, %15 (4096.000000)
    16    %17 = f2i16 %16
    16    %18 = load_const (0x0000)
    16x2  %19 = vec2 %17, %18 (0x0)
    32    %20 = pack_32_2x16 %19
    32x3  %21 = vec3 %11, %1 (0x0), %20
    32x2  %22 = load_const (0x20001800, 0x00000000) = (536877056, 0)
    16x4  %23 = (float16)txb %22 (0x20001800, 0x0) (texture_handle), %21 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x60, 2D
    32    %24 = @load_cumulative_coverage_pan
    16    %25 = mov %23.w
    32    %26 = @atest_pan (%24, %25)
    64    %27 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%26, %27, %23) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    /* fbload_fbload */
    const T2: &str = "shader: MESA_SHADER_FRAGMENT
name: GLSL1
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    16x2   %0 = @load_pixel_coord
    32     %1 = u2f32 %0.y
    32     %2 = load_const (0x3f000000 = 0.500000)
    32     %3 = fadd %1, %2 (0.500000)
    32     %4 = load_const (0x00000010 = 16)
    32     %5 = load_const (0x00000000)
    32x2   %6 = @load_ubo (%5 (0x0), %4 (0x10)) (access=none, align_mul=1073741824, align_offset=16, range_base=16, range=16)
    32     %7 = ffma %3, %6.x, %6.y
    32     %8 = u2u32 %0.x
    32x2   %9 = @load_ubo (%5 (0x0), %5 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    32    %10 = ffma %7, %9.x, %9.y
    32    %11 = f2i32 %10
    32x2  %12 = vec2 %8, %11
    32x2  %13 = load_const (0x20001800, 0x00000000) = (536877056, 0)
    32x4  %14 = (float32)txf %13 (0x20001800, 0x0) (texture_handle), %12 (backend1), 67108864 (texture), 2D
    32    %15 = @load_cumulative_coverage_pan
    32    %16 = mov %14.w
    32    %17 = @atest_pan (%15, %16)
    64    %18 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%17, %18, %14) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float32)
                // succs: b1
    block b1:
}
";
    /* deqp_unitype_fsivec4 */
    const T3: &str = "shader: MESA_SHADER_FRAGMENT
name: GLSL1
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x00000000) = (0.000000, 0.000000)
    32x2   %1 = load_const (0x20001800, 0x00000000) = (536877056, 0)
    16x4   %2 = (float16)tex %1 (0x20001800, 0x0) (texture_handle), %0 (0.000000, 0.000000) (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x20, 2D
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_ubo (%3 (0x0), %3 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=16)
    32     %5 = i2f32 %4.x
    32     %6 = i2f32 %4.y
    32x2   %7 = vec2 %5, %6
    16x2   %8 = f2f16 %7
    32     %9 = @load_cumulative_coverage_pan
    16    %10 = mov %2.w
    32    %11 = @atest_pan (%9, %10)
    64    %12 = @load_blend_descriptor_pan (base=0)
    16x4  %13 = vec4 %8.x, %8.y, %2.z, %2.w
                @blend_pan (%11, %12, %13) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    for text in [T0, T1, T2, T3] {
        let mut buf = std::vec![0u8; 1 << 18];
        let arena = Arena::new(&mut buf);
        let mut sh = shader(&arena, Stage::Fragment, text);
        assert_eq!(printed(&mut sh), impl_of(text));
    }
}

/// A phi after an `if` and a loop with a `break` and phis in its header
/// read back as Mesa prints them. The `if` is fvgtest_cover's fragment
/// shader at selection, cut to one value on each side and their join
/// (renumbered, still more than ten defs, so padded as Mesa padded it;
/// `%1` keeps a use as an offset, so Mesa prints it as an integer in the
/// intrinsics' sources);
/// the loop is deqp_loops_fs_cond_continue's whole impl: three header
/// phis whose sources from b4 are defined after them.
#[test]
fn ifs_loops_and_phis_read_back() {
    const IF_PHI: &str = "shader: MESA_SHADER_FRAGMENT
name: GLSL1
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32     %3 = load_const (0x000000cc = 204)
    32     %4 = @load_ubo (%1 (0x0), %3 (0xcc)) (access=none, align_mul=1073741824, align_offset=204, range_base=0, range=208)
    32     %5 = flt_pan %1 (0.000000), %4 // preserve:inf
                // succs: b1 b2
    if %5 {
        block b1:   // preds: b0
        32     %6 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=208)
        32     %7 = fneg %4
        32     %8 = fadd %6, %7
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32     %9 = fabs %2.w // preserve:inf
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %10 = phi b1: %8, b2: %9
    16    %11 = f2f16 %10
                // succs: b4
    block b4:
}
";
    const LOOP: &str = "shader: MESA_SHADER_FRAGMENT
name: GLSL1
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16x2   %3 = f2f16 %2.xy
    16x2   %4 = f2f16 %2.zw
    32     %5 = load_const (0x00000001)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        16x2   %6 = phi b0: %3, b4: %24
        16x2   %7 = phi b0: %4, b4: %23
        32     %8 = phi b0: %1 (0x0), b4: %22
        32     %9 = load_const (0x00000004)
        32    %10 = @load_ubo (%1 (0x0), %9 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=4)
        32    %11 = ige_pan %8, %10
                    // succs: b2 b3
        if %11 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %12 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
        32    %13 = ieq_pan %8, %12
        16    %14 = i2i16 %13
        16    %15 = bcsel_pan %14, %6.x, %6.y
        16    %16 = i2i16 %13
        16    %17 = bcsel_pan %16, %6.y, %7.x
        16    %18 = i2i16 %13
        16    %19 = bcsel_pan %18, %7.x, %7.y
        16    %20 = i2i16 %13
        16    %21 = bcsel_pan %20, %7.y, %6.x
        32    %22 = iadd %8, %5 (0x1)
        16x2  %23 = vec2 %19, %21
        16x2  %24 = vec2 %15, %17
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %25 = @load_cumulative_coverage_pan
    16    %26 = load_const (0x3c00 = 1.000000 = 15360)
    32    %27 = @atest_pan (%25, %26 (0x3c00))
    64    %28 = @load_blend_descriptor_pan (base=0)
    16x4  %29 = vec4 %6.x, %6.y, %7.x, %26 (0x3c00)
                @blend_pan (%27, %28, %29) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b6
    block b6:
}
";
    for text in [IF_PHI, LOOP] {
        let mut buf = std::vec![0u8; 1 << 17];
        let arena = Arena::new(&mut buf);
        let mut sh = shader(&arena, Stage::Fragment, text);
        assert_eq!(printed(&mut sh), impl_of(text));
    }
}
