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
//! ALU, `load_const`, `undefined`, phi, intrinsic, texture, `deref_var`,
//! `deref_array` and `deref_struct`, an ALU instruction's `fp_math_ctrl`
//! comment too. A type is a built-in one, a structure (by its name, with
//! the fields its `deref_struct` lines name) or an array of one, sized
//! or not. A phi's sources are
//! added when the whole body is read (a loop header's come from later
//! blocks). A texture instruction's fields that `print_tex_instr` does
//! not write are read as `nir_tex_instr_create` leaves them, but
//! `coord_components`, `is_array`, `is_shadow` and `is_new_style_shadow`,
//! which follow from its sources ([`tex_fields_from_srcs`]). A variable
//! keeps its interpolation mode. An ALU opcode outside `REACHABLE` (`f2fmp` and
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
pub const INTRINSICS: [NirIntrinsic; 61] = [
    NirIntrinsic::AtestPan,
    NirIntrinsic::BlendPan,
    NirIntrinsic::BlendReturnPan,
    NirIntrinsic::CopyDeref,
    NirIntrinsic::CubeSselPan,
    NirIntrinsic::CubeTselPan,
    NirIntrinsic::CubefacePan,
    NirIntrinsic::Ddx,
    NirIntrinsic::Ddy,
    NirIntrinsic::DeclReg,
    NirIntrinsic::Demote,
    NirIntrinsic::DemoteIf,
    NirIntrinsic::LeaAttrPan,
    NirIntrinsic::LeaBufPan,
    NirIntrinsic::LoadAttributePan,
    NirIntrinsic::LoadBarycentricCentroid,
    NirIntrinsic::LoadBarycentricPixel,
    NirIntrinsic::LoadBlendDescriptorPan,
    NirIntrinsic::LoadBlendInputPan,
    NirIntrinsic::LoadCumulativeCoveragePan,
    NirIntrinsic::LoadDeref,
    NirIntrinsic::LoadFragCoord,
    NirIntrinsic::LoadFragCoordW,
    NirIntrinsic::LoadFragCoordZ,
    NirIntrinsic::LoadFrontFace,
    NirIntrinsic::LoadIdvsOutputBufIndexPan,
    NirIntrinsic::LoadInput,
    NirIntrinsic::LoadInstanceId,
    NirIntrinsic::LoadInterpolatedInput,
    NirIntrinsic::LoadNoperspectiveVaryingsPan,
    NirIntrinsic::LoadPixelCoord,
    NirIntrinsic::LoadPointCoord,
    NirIntrinsic::LoadRawVertexIdPan,
    NirIntrinsic::LoadRawVertexOffsetPan,
    NirIntrinsic::LoadReg,
    NirIntrinsic::LoadSampleId,
    NirIntrinsic::LoadScratch,
    NirIntrinsic::LoadShaderOutputPan,
    NirIntrinsic::LoadTilePan,
    NirIntrinsic::LoadUbo,
    NirIntrinsic::LoadVarBufFlatPan,
    NirIntrinsic::LoadVarBufPan,
    NirIntrinsic::LoadVarFlatPan,
    NirIntrinsic::LoadVarPan,
    NirIntrinsic::LoadVarSpecialPan,
    NirIntrinsic::LoadVertexId,
    NirIntrinsic::LoadViewportOffset,
    NirIntrinsic::LoadViewportScale,
    NirIntrinsic::StoreDeref,
    NirIntrinsic::StoreGlobal,
    NirIntrinsic::StoreGlobalCvtPan,
    NirIntrinsic::StoreGlobalPsizPan,
    NirIntrinsic::StoreOutput,
    NirIntrinsic::StoreReg,
    NirIntrinsic::StoreScratch,
    NirIntrinsic::Texc0Pan,
    NirIntrinsic::Texc1Pan,
    NirIntrinsic::Texc2Pan,
    NirIntrinsic::Texs2dPan,
    NirIntrinsic::TexsCubePan,
    NirIntrinsic::ZsEmitPan,
];

/// `gl_system_value` in its order (shader_enums.h:613-977), the names
/// `gl_system_value_name` gives (shader_enums.c:363-470): a system
/// value variable's location as `get_location_str` prints it.
const SYSTEM_VALUE_NAMES: [&str; 107] = [
    "SYSTEM_VALUE_SUBGROUP_SIZE",
    "SYSTEM_VALUE_SUBGROUP_INVOCATION",
    "SYSTEM_VALUE_SUBGROUP_EQ_MASK",
    "SYSTEM_VALUE_SUBGROUP_GE_MASK",
    "SYSTEM_VALUE_SUBGROUP_GT_MASK",
    "SYSTEM_VALUE_SUBGROUP_LE_MASK",
    "SYSTEM_VALUE_SUBGROUP_LT_MASK",
    "SYSTEM_VALUE_NUM_SUBGROUPS",
    "SYSTEM_VALUE_SUBGROUP_ID",
    "SYSTEM_VALUE_VERTEX_ID",
    "SYSTEM_VALUE_INSTANCE_ID",
    "SYSTEM_VALUE_INSTANCE_INDEX",
    "SYSTEM_VALUE_VERTEX_ID_ZERO_BASE",
    "SYSTEM_VALUE_BASE_VERTEX",
    "SYSTEM_VALUE_FIRST_VERTEX",
    "SYSTEM_VALUE_IS_INDEXED_DRAW",
    "SYSTEM_VALUE_BASE_INSTANCE",
    "SYSTEM_VALUE_DRAW_ID",
    "SYSTEM_VALUE_INVOCATION_ID",
    "SYSTEM_VALUE_FRAG_COORD",
    "SYSTEM_VALUE_PIXEL_COORD",
    "SYSTEM_VALUE_FRAG_COORD_XY",
    "SYSTEM_VALUE_FRAG_COORD_Z",
    "SYSTEM_VALUE_FRAG_COORD_W",
    "SYSTEM_VALUE_FRAG_COORD_W_RCP",
    "SYSTEM_VALUE_POINT_COORD",
    "SYSTEM_VALUE_LINE_COORD",
    "SYSTEM_VALUE_FRONT_FACE",
    "SYSTEM_VALUE_FRONT_FACE_FSIGN",
    "SYSTEM_VALUE_SAMPLE_ID",
    "SYSTEM_VALUE_SAMPLE_POS",
    "SYSTEM_VALUE_SAMPLE_POS_OR_CENTER",
    "SYSTEM_VALUE_SAMPLE_MASK_IN",
    "SYSTEM_VALUE_LAYER_ID",
    "SYSTEM_VALUE_HELPER_INVOCATION",
    "SYSTEM_VALUE_TESS_COORD",
    "SYSTEM_VALUE_VERTICES_IN",
    "SYSTEM_VALUE_PRIMITIVE_ID",
    "SYSTEM_VALUE_TESS_LEVEL_OUTER",
    "SYSTEM_VALUE_TESS_LEVEL_INNER",
    "SYSTEM_VALUE_TESS_LEVEL_OUTER_DEFAULT",
    "SYSTEM_VALUE_TESS_LEVEL_INNER_DEFAULT",
    "SYSTEM_VALUE_LOCAL_INVOCATION_ID",
    "SYSTEM_VALUE_LOCAL_INVOCATION_INDEX",
    "SYSTEM_VALUE_GLOBAL_INVOCATION_ID",
    "SYSTEM_VALUE_BASE_GLOBAL_INVOCATION_ID",
    "SYSTEM_VALUE_GLOBAL_INVOCATION_INDEX",
    "SYSTEM_VALUE_WORKGROUP_ID",
    "SYSTEM_VALUE_BASE_WORKGROUP_ID",
    "SYSTEM_VALUE_WORKGROUP_INDEX",
    "SYSTEM_VALUE_NUM_WORKGROUPS",
    "SYSTEM_VALUE_WORKGROUP_SIZE",
    "SYSTEM_VALUE_GLOBAL_GROUP_SIZE",
    "SYSTEM_VALUE_WORK_DIM",
    "SYSTEM_VALUE_USER_DATA_AMD",
    "SYSTEM_VALUE_DEVICE_INDEX",
    "SYSTEM_VALUE_VIEW_INDEX",
    "SYSTEM_VALUE_AMPLIFICATION_ID_KK",
    "SYSTEM_VALUE_VERTEX_CNT",
    "SYSTEM_VALUE_BARYCENTRIC_PERSP_PIXEL",
    "SYSTEM_VALUE_BARYCENTRIC_PERSP_SAMPLE",
    "SYSTEM_VALUE_BARYCENTRIC_PERSP_CENTROID",
    "SYSTEM_VALUE_BARYCENTRIC_PERSP_CENTER_RHW",
    "SYSTEM_VALUE_BARYCENTRIC_LINEAR_PIXEL",
    "SYSTEM_VALUE_BARYCENTRIC_LINEAR_CENTROID",
    "SYSTEM_VALUE_BARYCENTRIC_LINEAR_SAMPLE",
    "SYSTEM_VALUE_BARYCENTRIC_PULL_MODEL",
    "SYSTEM_VALUE_BARYCENTRIC_PERSP_COORD",
    "SYSTEM_VALUE_BARYCENTRIC_LINEAR_COORD",
    "SYSTEM_VALUE_RAY_LAUNCH_ID",
    "SYSTEM_VALUE_RAY_LAUNCH_SIZE",
    "SYSTEM_VALUE_RAY_WORLD_ORIGIN",
    "SYSTEM_VALUE_RAY_WORLD_DIRECTION",
    "SYSTEM_VALUE_RAY_OBJECT_ORIGIN",
    "SYSTEM_VALUE_RAY_OBJECT_DIRECTION",
    "SYSTEM_VALUE_RAY_T_MIN",
    "SYSTEM_VALUE_RAY_T_MAX",
    "SYSTEM_VALUE_RAY_OBJECT_TO_WORLD",
    "SYSTEM_VALUE_RAY_WORLD_TO_OBJECT",
    "SYSTEM_VALUE_RAY_HIT_KIND",
    "SYSTEM_VALUE_RAY_FLAGS",
    "SYSTEM_VALUE_RAY_GEOMETRY_INDEX",
    "SYSTEM_VALUE_RAY_INSTANCE_CUSTOM_INDEX",
    "SYSTEM_VALUE_CULL_MASK",
    "SYSTEM_VALUE_RAY_TRIANGLE_VERTEX_POSITIONS",
    "SYSTEM_VALUE_MESH_VIEW_COUNT",
    "SYSTEM_VALUE_MESH_VIEW_INDICES",
    "SYSTEM_VALUE_GS_HEADER_IR3",
    "SYSTEM_VALUE_TCS_HEADER_IR3",
    "SYSTEM_VALUE_REL_PATCH_ID_IR3",
    "SYSTEM_VALUE_FRAG_SHADING_RATE",
    "SYSTEM_VALUE_FULLY_COVERED",
    "SYSTEM_VALUE_FRAG_SIZE",
    "SYSTEM_VALUE_FRAG_INVOCATION_COUNT",
    "SYSTEM_VALUE_SHADER_INDEX",
    "SYSTEM_VALUE_COALESCED_INPUT_COUNT",
    "SYSTEM_VALUE_WARPS_PER_SM_NV",
    "SYSTEM_VALUE_SM_COUNT_NV",
    "SYSTEM_VALUE_WARP_ID_NV",
    "SYSTEM_VALUE_SM_ID_NV",
    "SYSTEM_VALUE_CORE_ID",
    "SYSTEM_VALUE_CORE_COUNT_ARM",
    "SYSTEM_VALUE_CORE_MAX_ID_ARM",
    "SYSTEM_VALUE_WARP_ID_ARM",
    "SYSTEM_VALUE_WARP_MAX_ID_ARM",
    "SYSTEM_VALUE_COLOR0_AMD",
    "SYSTEM_VALUE_COLOR1_AMD",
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

/// Why the reader stops: the form of the print it does not read, named
/// without the case's own names so that a run over many prints counts the
/// forms.
pub type Unread = String;

type Rd<T> = Result<T, Unread>;

/// The reader's refusal of `form`.
fn unread<T>(form: &str) -> Rd<T> {
    Err(String::from(form))
}

/// A core error while the reader builds what it read.
fn built(e: MaliError) -> Unread {
    format!("the core refuses an instruction it read ({e:?})")
}

/// `s` as a decimal number, or the reader's refusal of `form`.
fn num<T: core::str::FromStr>(s: &str, form: &str) -> Rd<T> {
    s.parse().or_else(|_| unread(form))
}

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
    /// Each variable by the name the print gives it, `name` or `name#n`.
    vars: Vec<(&'static str, VarId)>,
}

/// The shader `text` shows: its `decl_var` lines and its `impl main`.
/// A test input that does not read is a bad test: it panics with the form.
pub fn shader<'r, 'a>(arena: &'r Arena<'a>, stage: Stage, text: &'static str) -> Shader<'r, 'a> {
    try_shader(arena, stage, text).unwrap_or_else(|e| panic!("the reader does not read {e}"))
}

/// The shader `text` shows, or the form the reader does not read.
pub fn try_shader<'r, 'a>(arena: &'r Arena<'a>, stage: Stage, text: &'static str) -> Rd<Shader<'r, 'a>> {
    let mut sh = Shader::new(arena, stage).map_err(built)?;
    let cursor = sh.after_impl();
    let mut rd = Reader {
        sh: &mut sh,
        defs: Vec::new(),
        cursor,
        open: Vec::new(),
        phis: Vec::new(),
        comment: None,
        vars: Vec::new(),
    };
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
            rd.decl_var(rest, in_impl)?;
        } else if t.starts_with("impl ") {
            in_impl = true;
        } else if let Some(rest) = t.strip_prefix("if %") {
            /* `if %n {`, or `if %n (0x..) {` for a constant condition */
            let n = num(rest.trim_end_matches(" {").split(' ').next().unwrap_or(""), "an `if` line")?;
            let c = rd.def(n)?;
            let mut b = Builder::at(rd.sh, rd.cursor);
            let nif = b.push_if(c).map_err(built)?;
            rd.cursor = b.cursor;
            rd.open.push(nif);
        } else if t == "} else {" {
            let Some(&nif) = rd.open.last() else { return unread("an `else` outside an `if`") };
            if !matches!(rd.sh.cf(nif).kind, CfKind::If { .. }) {
                return unread("an `else` of a loop");
            }
            rd.cursor = Cursor::BeforeBlock(rd.sh.if_blocks(nif).first_else);
        } else if t == "loop {" {
            let mut b = Builder::at(rd.sh, rd.cursor);
            let lp = b.push_loop().map_err(built)?;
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
            b.jump(kind).map_err(built)?;
            rd.cursor = b.cursor;
        } else if !in_impl {
            return unread("a line outside the impl");
        } else {
            rd.instr(t)?;
        }
    }
    rd.phi_srcs()?;
    Ok(sh)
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
fn paren(s: &str) -> Rd<(&str, &str)> {
    if !s.starts_with('(') {
        return unread("a missing `(`");
    }
    let mut depth = 0;
    for (k, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Ok((&s[1..k], &s[k + 1..]));
                }
            }
            _ => {}
        }
    }
    unread("an unbalanced `(`")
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

fn swizzle_of(s: &str) -> Rd<[u8; 16]> {
    let mut swz = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    for (k, c) in s.chars().enumerate() {
        match "xyzw".find(c) {
            Some(x) if k < 16 => swz[k] = x as u8,
            _ => return unread("a swizzle of other than `xyzw`"),
        }
    }
    Ok(swz)
}

/// An ALU instruction's `fp_math_ctrl` as `print_fp_math_ctrl` writes it
/// (nir_print.c:485-530): `exact` or one of its parts, then
/// `preserve:` and the kept classes. A part of `exact` is printed by its
/// first name only, so `no-contract` reads as that bit alone.
fn fp_math_ctrl(s: &str) -> Rd<u8> {
    let mut c = 0;
    for part in s.split(", ") {
        c |= match part {
            "exact" => fp::EXACT,
            "no-contract" => fp::NO_CONTRACT,
            "no-reassoc" => fp::NO_REASSOC,
            "no-transform" => fp::NO_TRANSFORM,
            _ => {
                let Some(kept) = part.strip_prefix("preserve:") else { return unread("an `fp_math_ctrl` part") };
                let mut m = 0;
                for k in kept.split(',') {
                    m |= match k {
                        "sz" => fp::PRESERVE_SIGNED_ZERO,
                        "inf" => fp::PRESERVE_INF,
                        "nan" => fp::PRESERVE_NAN,
                        _ => return unread("an `fp_math_ctrl` kept class"),
                    };
                }
                m
            }
        };
    }
    Ok(c)
}

/// `float32`, `int32`, ... as `print_alu_type` writes them.
fn alu_type(s: &str) -> Rd<AluType> {
    let digits = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let base = match &s[..digits] {
        "int" => AluType::INT,
        "uint" => AluType::UINT,
        "bool" => AluType::BOOL,
        "float" => AluType::FLOAT,
        _ => AluType::INVALID,
    };
    let size: u8 = if digits < s.len() { num(&s[digits..], "an ALU type's size")? } else { 0 };
    Ok(AluType(base.0 | size))
}

/// The beginnings of the GLSL built-in type names (builtin_types.py)
/// the reader does not read: a name that starts otherwise is a
/// structure's. (A structure named like one, `imageInfo`, is refused
/// under that name's text; it is refused either way.)
const BUILTIN_TYPE_PREFIXES: [&str; 37] = [
    "sampler",
    "isampler",
    "usampler",
    "image",
    "iimage",
    "uimage",
    "texture",
    "itexture",
    "utexture",
    "subpass",
    "isubpass",
    "usubpass",
    "vbuffer",
    "vimage",
    "vtexture",
    "double",
    "dvec",
    "dmat",
    "int64",
    "uint64",
    "int16",
    "uint16",
    "int8",
    "uint8",
    "i64",
    "u64",
    "i16",
    "u16",
    "i8",
    "u8",
    "bfloat16",
    "bf16",
    "e4m3fn",
    "e5m2",
    "atomic_uint",
    "void",
    "error",
];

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

/// The type a built-in type's name names (builtin_types.py), without an
/// array; `None` for a name that is no built-in type's the reader reads.
fn builtin_type(s: &str) -> Rd<Option<Type>> {
    let scalar = |base| Some(Type::vec(base, 1));
    Ok(match s {
        "float" => scalar(BaseType::Float),
        "float16_t" => scalar(BaseType::Float16),
        "int16_t" => scalar(BaseType::Int16),
        "uint16_t" => scalar(BaseType::Uint16),
        "int" => scalar(BaseType::Int),
        "uint" => scalar(BaseType::Uint),
        "bool" => scalar(BaseType::Bool),
        _ if sampler_type(s).is_some() => scalar(BaseType::Sampler(sampler_type(s).unwrap())),
        _ => {
            /* `<prefix><n>`, `<prefix><n>x<m>` of a matrix: one digit,
             * as builtin_types.py names them */
            let tail_is_size = |r: &str| r.bytes().next().is_some_and(|c| c.is_ascii_digit());
            let vector = [
                ("f16vec", BaseType::Float16),
                ("i16vec", BaseType::Int16),
                ("u16vec", BaseType::Uint16),
                ("ivec", BaseType::Int),
                ("uvec", BaseType::Uint),
                ("bvec", BaseType::Bool),
                ("vec", BaseType::Float),
            ];
            if let Some((r, base)) = vector.iter().find_map(|&(p, b)| s.strip_prefix(p).map(|r| (r, b))) {
                if !tail_is_size(r) {
                    return Ok(None);
                }
                return Ok(Some(Type::vec(base, num(r, "a vector type")?)));
            }
            let matrix = [("f16mat", BaseType::Float16), ("mat", BaseType::Float)];
            if let Some((r, base)) = matrix.iter().find_map(|&(p, b)| s.strip_prefix(p).map(|r| (r, b))) {
                if !tail_is_size(r) {
                    return Ok(None);
                }
                let n: u8 = num(r, "a matrix type of other than n by n")?;
                return Ok(Some(Type { base, vec: n, cols: n, unsized_array: false, array: 0 }));
            }
            if BUILTIN_TYPE_PREFIXES.iter().any(|p| s.starts_with(p)) {
                return Err(format!("the GLSL type `{s}`"));
            }
            None
        }
    })
}

impl<'s, 'r, 'a> Reader<'s, 'r, 'a> {
    /// A GLSL type name as `glsl_get_type_name` writes it: a built-in
    /// type's, or a structure's, and `[n]` of an array of one, `[]` of an
    /// unsized array (`make_array_type`, glsl_types.c:511-540). A name
    /// that is no built-in type's is a structure's (`glsl_struct_type`;
    /// GLSL gives a structure no built-in type's name): the shader's
    /// structure of that name, made at the first mention. Its fields are
    /// what the `deref_struct` lines name ([`super::StructEntry`]).
    fn glsl_type(&mut self, s: &'static str) -> Rd<Type> {
        /* a printed `type#n` is Mesa's rename of a shared type name (the
         * uniform block's interface, `vec4[2]#0 uniform_0`, get_name,
         * nir_print.c:556-588) */
        let (s, renamed) = match s.split_once('#') {
            Some((s, _)) => (s, true),
            None => (s, false),
        };
        let (elem, array, unsized_array) = match s.find('[') {
            Some(k) if s[k + 1..].contains('[') => return unread("an array of arrays"),
            Some(k) if &s[k..] == "[]" => (&s[..k], 0, true),
            Some(k) => (&s[..k], num(&s[k + 1..s.len() - 1], "an array type of other than a constant length")?, false),
            None => (s, 0, false),
        };
        let t = match builtin_type(elem)? {
            Some(t) => t,
            None => {
                /* two structure types of one name print the second
                 * `name#n`; the reader keys them by their name */
                if renamed {
                    return unread("a structure type the print renames (`#n`)");
                }
                let id = match self.sh.struct_by_name(elem) {
                    Some(id) => id,
                    None => self.sh.struct_create(elem).map_err(built)?,
                };
                Type::structure(id)
            }
        };
        Ok(Type { unsized_array, array, ..t })
    }
}

/// A location as `get_location_str` writes it for a vertex or fragment
/// shader (nir_print.c:837-885): the name tables do not share a name, so
/// the name gives the table.
fn location(s: &str) -> Rd<i32> {
    if let Some(k) = VERT_ATTRIB_NAMES.iter().position(|&n| n == s) {
        return Ok(k as i32);
    }
    if let Some(k) = FRAG_RESULT_NAMES.iter().position(|&n| n == s) {
        return Ok(k as i32);
    }
    if let Some(k) = VARYING_SLOT_NAMES.iter().position(|&n| n == s) {
        return Ok(k as i32);
    }
    if let Some(k) = SYSTEM_VALUE_NAMES.iter().position(|&n| n == s) {
        return Ok(k as i32);
    }
    if let Some(r) = s.strip_prefix("VARYING_SLOT_VAR") {
        return Ok(32 + num::<i32>(r, "a location")?);
    }
    /* `~0`: no location (-1) */
    if s == "~0" {
        return Ok(-1);
    }
    num(s, "a location name")
}

/// The qualifier words `print_var_decl` writes before a variable's mode
/// (nir_print.c:962-976), in its order.
const VAR_QUALIFIERS: [&str; 10] = [
    "bindless",
    "centroid",
    "sample",
    "patch",
    "invariant",
    "per_view",
    "per_primitive",
    "per_vertex",
    "ray_query",
    "fb_fetch_output",
];

/// A `decl_var` line's text after `decl_var `, split into its qualifier
/// words (each followed by a space) and the rest from the mode on.
pub fn decl_qualifiers(rest: &str) -> (&str, &str) {
    let mut at = 0;
    for q in VAR_QUALIFIERS {
        if rest[at..].starts_with(q) && rest[at + q.len()..].starts_with(' ') {
            at += q.len() + 1;
        }
    }
    (&rest[..at], &rest[at..])
}

impl<'s, 'r, 'a> Reader<'s, 'r, 'a> {
    /// The def the text calls `%n`, read before.
    fn def(&self, n: usize) -> Rd<DefId> {
        match self.defs.get(n) {
            Some(&d) if !d.is_none() => Ok(d),
            _ => unread("a source defined after its use"),
        }
    }

    /// `<mode> <interpolation> none [precision] <type> <name> [(<loc>[.xyzw], <driver location>, <binding>)]`,
    /// a system value's `(<loc>)`;
    /// a temporary has an empty mode: a shader temporary before the impl,
    /// a function temporary in it.
    fn decl_var(&mut self, rest: &'static str, in_impl: bool) -> Rd<()> {
        let (qualifiers, rest) = decl_qualifiers(rest);
        let mut centroid = false;
        for q in qualifiers.split_whitespace() {
            /* `invariant` is read and dropped ([`Var`] has none): no pass
             * of the pipeline reads `data.invariant` (nir_propagate_invariant
             * is not run; nir_unlower_io_to_vars.c:450 only carries it to the
             * variables it makes). The others would change what a pass
             * does, so they stop the reader. */
            match q {
                "centroid" => centroid = true,
                "invariant" => {}
                _ => return Err(format!("the variable qualifier `{q}`")),
            }
        }
        let (mode_name, rest) = match rest.strip_prefix(' ') {
            Some(r) => ("", r),
            None => rest.split_once(' ').ok_or_else(|| String::from("a variable declaration"))?,
        };
        let m = match mode_name {
            "" if in_impl => mode::FUNCTION_TEMP,
            "" => mode::SHADER_TEMP,
            "shader_in" => mode::SHADER_IN,
            "shader_out" => mode::SHADER_OUT,
            "uniform" => mode::UNIFORM,
            "ubo" => mode::MEM_UBO,
            "system" => mode::SYSTEM_VALUE,
            _ => return Err(format!("a variable declaration starting `{mode_name}`")),
        };
        let Some((interp, rest)) = rest.split_once(' ') else { return unread("a variable declaration") };
        let Some(interpolation) = INTERP_MODE_NAMES.iter().position(|n| *n == interp) else {
            return unread("a variable's interpolation mode");
        };
        let interpolation = interpolation as u8;
        let Some(rest) = rest.strip_prefix("none ") else { return unread("a variable's access qualifiers") };
        let mut words = rest.split(' ');
        let mut w = words.next().unwrap_or("");
        let precision = match w {
            "highp" => 1,
            "mediump" => 2,
            "lowp" => 3,
            _ => 0,
        };
        if precision != 0 {
            w = words.next().unwrap_or("");
        }
        let ty = self.glsl_type(w)?;
        /* a block's variable has its interface's type (GLSL_TYPE_INTERFACE),
         * which the core does not hold */
        if m == mode::MEM_UBO && ty.holds_struct() {
            return unread("a block's interface type");
        }
        let Some(name) = words.next() else { return unread("a variable declaration without a name") };
        /* A printed `name#n` is Mesa's rename of a shared name: the
         * variable keeps `name`, the print's uses name it `name#n`. */
        let printed_name = name;
        let name = name.split('#').next().unwrap_or(name);
        let (mut loc, mut frac, mut driver_location) = (-1, 0, 0);
        let tail: Vec<&str> = words.collect();
        if !tail.is_empty() {
            let t = tail.join(" ");
            let (inner, _) = paren(t.trim())?;
            let parts = split_top(inner);
            let (l, comps) = parts[0].split_once('.').unwrap_or((parts[0], ""));
            loc = location(l)?;
            /* An IO variable's components (nir_print.c:1012-1027): those of
             * its type without the array, from its `location_frac`, named
             * by `comp_mask_string` (:444-447), `abcd...` above four. */
            if !comps.is_empty() {
                let n = usize::from(ty.vec) * usize::from(ty.cols);
                let mask = if n > 4 { "abcdefghijklmnop" } else { "xyzw" };
                let at = comps.chars().next().and_then(|c| mask.find(c));
                match at {
                    Some(f) if mask.get(f..f + n) == Some(comps) => frac = f as u8,
                    _ => return unread("a variable's components other than its type's"),
                }
            }
            /* a system value prints its location alone (nir_print.c:1029-1030) */
            if m != mode::SYSTEM_VALUE {
                let Some(dl) = parts.get(1) else { return unread("a variable without a driver location") };
                driver_location = num(dl, "a variable's driver location")?;
            }
        }
        let v = self
            .sh
            .var_create(Var {
                mode: m,
                ty,
                precision,
                location: loc,
                location_frac: frac,
                interpolation,
                centroid,
                driver_location,
                name,
            })
            .map_err(built)?;
        self.vars.push((printed_name, v));
        Ok(())
    }

    /// `deref_struct &%p->field (<modes>[ <precision>] <type>)` after its
    /// `&%` (print_deref_instr, nir_print.c:1149-1213; the link
    /// print_deref_link writes, :1117-1124). The field is the parent
    /// structure's of that name; one the print names first is added to
    /// the structure with the printed type, at the next index.
    fn deref_struct(&mut self, r: &'static str) -> Rd<InstrId> {
        let Some((p, r)) = r.split_once("->") else { return unread("a `deref_struct` line") };
        let parent = self.def(num(p, "a `deref_struct` parent")?)?;
        let Some((field, r)) = r.split_once(' ') else { return unread("a `deref_struct` line") };
        let (inner, _) = paren(r)?;
        let ty = self.glsl_type(inner.rsplit(' ').next().unwrap_or(""))?;
        let pi = self.sh.def_instr(parent);
        let s = match self.sh.instr(pi).kind {
            Kind::Deref(d) if d.ty.is_struct() => match d.ty.base {
                BaseType::Struct(s) => s,
                _ => unreachable!("is_struct holds of a structure"),
            },
            _ => return unread("a `deref_struct` of other than a structure"),
        };
        let index = match self.sh.struct_field_index(s, field) {
            Some(k) if self.sh.struct_field(s, k).map(|f| f.1) == Some(ty) => k,
            Some(_) => return unread("a structure field the print gives two types"),
            None => self.sh.struct_field_add(s, field, ty).map_err(built)?,
        };
        self.sh.deref_struct_create(parent, index).map_err(built)
    }

    /// The variable the print names `name`. `get_name` (nir_print.c:
    /// 556-588) gives a variable whose name another took first `name#n`,
    /// with `n` from one counter of the whole print that type names share,
    /// so the printed name is the key, not a count of the variables.
    fn var_by_name(&self, name: &str) -> Rd<VarId> {
        match self.vars.iter().find(|v| v.0 == name) {
            Some(&(_, v)) => Ok(v),
            None => unread("a variable the print does not declare"),
        }
    }

    /// The sources of an ALU or intrinsic: `%n[.swz] [(annotation)]`, ...
    fn srcs(&self, s: &str) -> Rd<Vec<AluSrc>> {
        split_top(s)
            .into_iter()
            .map(|p| {
                let p = p.trim();
                let Some(p) = p.strip_prefix('%') else { return unread("a source other than a def") };
                /* `%n`, then a constant's ` (values)`, then `.swz` */
                let end = p.find(|c: char| !c.is_ascii_digit()).unwrap_or(p.len());
                let n: usize = num(&p[..end], "a source other than a def")?;
                let mut rest = &p[end..];
                if let Some(r) = rest.strip_prefix(' ') {
                    rest = paren(r)?.1;
                }
                let swz = rest.strip_prefix('.').unwrap_or("");
                Ok(AluSrc { def: self.def(n)?, swizzle: swizzle_of(swz)? })
            })
            .collect()
    }

    fn set_def(&mut self, n: usize, d: DefId) {
        if self.defs.len() <= n {
            self.defs.resize(n + 1, DefId::NONE);
        }
        self.defs[n] = d;
    }

    fn insert(&mut self, i: InstrId) -> Rd<()> {
        let mut b = Builder::at(self.sh, self.cursor);
        b.insert(i).map_err(built)?;
        self.cursor = b.cursor;
        Ok(())
    }

    /// The phis' sources, once every block and def is read: `b<k>` is the
    /// block `nir_index_blocks` numbers `k`, as the printer numbers it.
    fn phi_srcs(&mut self) -> Rd<()> {
        self.sh.index_blocks();
        let mut blocks = Vec::new();
        let mut b = self.sh.start_block();
        while !b.is_none() {
            blocks.push(b);
            b = self.sh.block_cf_tree_next(b);
        }
        for (phi, srcs) in core::mem::take(&mut self.phis) {
            for (k, n) in srcs {
                let Some(&pred) = blocks.iter().find(|&&b| self.sh.block(b).index == k) else {
                    return unread("a phi source from a block the print does not have");
                };
                let d = self.def(n)?;
                self.sh.phi_add_src(phi, pred, d).map_err(built)?;
            }
        }
        Ok(())
    }

    /// `phi b<k>: %n[ (value)], ...`, the def's `%n`, components and bits.
    fn phi(&mut self, srcs: &str, n: usize, comps: u8, bits: u8) -> Rd<()> {
        let i = self.sh.phi_create(comps, bits).map_err(built)?;
        let mut list = Vec::new();
        for p in split_top(srcs) {
            let Some((b, d)) = p.split_once(": %") else { return unread("a phi source") };
            let k: u32 = num(b.strip_prefix('b').unwrap_or(""), "a phi source")?;
            let d = d.split(' ').next().unwrap_or("");
            list.push((k, num(d, "a phi source")?));
        }
        self.phis.push((i, list));
        self.insert(i)?;
        let d = self.sh.instr(i).def;
        self.set_def(n, d);
        Ok(())
    }

    fn instr(&mut self, t: &'static str) -> Rd<()> {
        self.comment = t.find("  // ").map(|k| t[k + 5..].trim_end());
        let t = strip_comment(t);
        if let Some(rest) = t.strip_prefix('@') {
            return self.intrinsic(rest, None);
        }
        /* `<bits>[x<n>] %<n> = <rest>` */
        let Some((size, rest)) = t.split_once(' ') else { return unread("an instruction line") };
        let (bits, comps) = match size.split_once('x') {
            Some((b, c)) => (num::<u8>(b, "a def's size")?, num::<u8>(c, "a def's size")?),
            None => (num::<u8>(size, "a def's size")?, 1),
        };
        let rest = rest.trim_start();
        let Some((name, rest)) = rest.split_once(" = ") else { return unread("an instruction line") };
        let n: usize = num(name.strip_prefix('%').unwrap_or(""), "a def's name")?;
        if let Some(r) = rest.strip_prefix("phi ") {
            return self.phi(r, n, comps, bits);
        }
        let i = if let Some(r) = rest.strip_prefix("load_const ") {
            let (inner, _) = paren(r)?;
            let mut values = Vec::new();
            for v in split_top(inner) {
                values.push(match v {
                    "true" => 1,
                    "false" => 0,
                    _ => {
                        let h = v.split(' ').next().unwrap_or("").strip_prefix("0x").unwrap_or("");
                        u64::from_str_radix(h, 16).or_else(|_| unread("a constant's value"))?
                    }
                });
            }
            if values.len() != comps as usize {
                return unread("a constant of other than its def's components");
            }
            self.sh.load_const_create(bits, &values).map_err(built)?
        } else if rest == "undefined" {
            self.sh.undef_create(comps, bits).map_err(built)?
        } else if let Some(r) = rest.strip_prefix('@') {
            return self.intrinsic(r, Some((n, comps, bits)));
        } else if let Some(r) = rest.strip_prefix('(') {
            self.tex(r, comps, bits)?
        } else if let Some(r) = rest.strip_prefix("deref_array &(*%") {
            /* `&(*%p)[c]`: a constant index is printed by value; the case's
             * first 32-bit load_const of that value is taken as the index.
             * `&(*%p)[%i]`: the index is the def `%i`. */
            let Some((p, r)) = r.split_once(")[") else { return unread("a `deref_array` line") };
            let parent = self.def(num(p, "a `deref_array` parent")?)?;
            let idx = r.split(']').next().unwrap_or("");
            /* `&(*%p)[*]`: an array wildcard */
            let index = if idx == "*" {
                DefId::NONE
            } else if let Some(i) = idx.strip_prefix('%') {
                self.def(num(i, "a `deref_array` index")?)?
            } else {
                let c: u64 = num(idx, "a `deref_array` index")?;
                let found = self.defs.iter().find(|&&d| {
                    !d.is_none() && {
                        let i = self.sh.def_instr(d);
                        matches!(self.sh.instr(i).kind, Kind::LoadConst { .. })
                            && self.sh.def(d).bits == 32
                            && self.sh.const_values(i) == [c]
                    }
                });
                match found {
                    Some(&d) => d,
                    None => return unread("a `deref_array` constant index without a constant of that value"),
                }
            };
            if index.is_none() {
                self.sh.deref_array_wildcard_create(parent).map_err(built)?
            } else {
                self.sh.deref_array_create(parent, index).map_err(built)?
            }
        } else if let Some(r) = rest.strip_prefix("deref_var &") {
            let name = r.split(' ').next().unwrap_or("");
            let v = self.var_by_name(name)?;
            self.sh.deref_var_create(v).map_err(built)?
        } else if let Some(r) = rest.strip_prefix("deref_struct &%") {
            self.deref_struct(r)?
        } else if rest.starts_with("deref_") {
            let kind = rest.split(' ').next().unwrap_or(rest);
            return Err(format!("a `{kind}` instruction"));
        } else {
            /* `<op>[.nsw][.nuw] <srcs>[ // <fp_math_ctrl>]` */
            let (rest, ctrl) = match rest.split_once(" // ") {
                Some((r, c)) => (r, fp_math_ctrl(c)?),
                None => (rest, 0),
            };
            let Some((op_name, srcs)) = rest.split_once(' ') else { return unread("an ALU line") };
            let mut parts = op_name.split('.');
            let name = parts.next().unwrap_or("");
            let Some(op) = NirOp::from_name(name) else { return Err(format!("the opcode `{name}`")) };
            let (mut nsw, mut nuw) = (false, false);
            for f in parts {
                match f {
                    "nsw" => nsw = true,
                    "nuw" => nuw = true,
                    _ => return unread("an ALU flag other than `nsw` and `nuw`"),
                }
            }
            let srcs = self.srcs(srcs)?;
            let i = if op.is_reachable() {
                self.sh.alu_create(op, &srcs, comps, bits).map_err(built)?
            } else {
                let i = self.sh.alu_create(NirOp::Mov, &srcs, comps, bits).map_err(built)?;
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
        self.insert(i)?;
        let d = self.sh.instr(i).def;
        self.set_def(n, d);
        Ok(())
    }

    /// `name [(srcs)] [(indices)]`, with the def's `%n`, components and
    /// bits when it has one.
    fn intrinsic(&mut self, t: &'static str, def: Option<(usize, u8, u8)>) -> Rd<()> {
        let (name, mut rest) = t.split_once(' ').unwrap_or((t, ""));
        let Some(op) = INTRINSICS.into_iter().find(|o| o.name() == name) else {
            return Err(format!("the intrinsic `{name}`"));
        };
        let info = op.info();
        let mut srcs = Vec::new();
        if !info.src_components.is_empty() {
            let (inner, r) = paren(rest.trim_start())?;
            srcs = self.srcs(inner)?.into_iter().map(|s| s.def).collect();
            rest = r;
        }
        if srcs.len() != info.src_components.len() {
            return Err(format!("the intrinsic `{name}` with other than its sources"));
        }
        /* num_components: the def's for a load of variable size, else the
         * variable-size source's (nir_intrinsic_instr::num_components). */
        let num_components = if info.has_dest && info.dest_components == 0 {
            match def {
                Some(d) => d.1,
                None => return Err(format!("the intrinsic `{name}` without its def")),
            }
        } else if let Some(k) = info.src_components.iter().position(|&c| c == 0) {
            self.sh.def(srcs[k]).comps
        } else {
            0
        };
        let dest = def.map(|(_, c, b)| (c, b));
        let i = self.sh.intrinsic_create(op, num_components, &srcs, dest).map_err(built)?;
        if !info.indices.is_empty() {
            let (inner, _) = paren(rest.trim_start())?;
            let mut items = split_top(inner);
            /* an `fp_math_ctrl` index prints its parts with `, ` between
             * them (nir_print.c:1852-1859); it is the last index of the
             * intrinsics that have it (`ddx`, `ddy`) */
            if info.indices.last().map(|x| x.0) == Some(NirIndex::FpMathCtrl) && items.len() > info.indices.len() {
                let at = items[info.indices.len() - 1].as_ptr() as usize - inner.as_ptr() as usize;
                items.truncate(info.indices.len() - 1);
                items.push(&inner[at..]);
            }
            if items.len() != info.indices.len() {
                return Err(format!("the intrinsic `{name}` with other than its indices"));
            }
            for (&(idx, _), item) in info.indices.iter().zip(items) {
                self.index(i, op, idx, item)?;
            }
        }
        self.name(i, name)?;
        self.insert(i)?;
        if let Some((n, _, _)) = def {
            let d = self.sh.instr(i).def;
            self.set_def(n, d);
        }
        Ok(())
    }

    /// An IO intrinsic's `// name` is its `nir_intrinsic_instr::name`: the
    /// variable of that name, or a variable no longer declared (mode 0, as
    /// `nir_remove_dead_variables` leaves one) that only carries it.
    fn name(&mut self, i: InstrId, op_name: &str) -> Rd<()> {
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
        let Some(c) = self.comment.filter(|_| io) else { return Ok(()) };
        let v = match (0..self.sh.num_vars()).map(VarId).find(|&v| self.sh.var(v).name == c) {
            Some(v) => v,
            None => {
                let ty = Type::vec(BaseType::Float, 1);
                let var = Var {
                    mode: 0,
                    ty,
                    precision: 0,
                    location: -1,
                    location_frac: 0,
                    interpolation: 0,
                    centroid: false,
                    driver_location: 0,
                    name: c,
                };
                self.sh.var_create(var).map_err(built)?
            }
        };
        self.sh.set_intrinsic_name(i, v);
        Ok(())
    }

    /// `(<dest type>)<op> <src> (<type>), ..., [<field>, ...] <dim>` as
    /// `print_tex_instr` writes it (nir_print.c:1922-2186), after the `(`.
    fn tex(&mut self, t: &str, comps: u8, bits: u8) -> Rd<InstrId> {
        let Some((ty, rest)) = t.split_once(')') else { return unread("a texture line") };
        let Some((op_name, rest)) = rest.split_once(' ') else { return unread("a texture line") };
        let Some(&(_, op)) = TEXOPS.iter().find(|o| o.0 == op_name) else {
            return Err(format!("the texture op `{op_name}`"));
        };
        let mut tex = Tex {
            op,
            dim: SamplerDim::D1,
            dest_type: alu_type(ty)?,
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
        let Some((dim, fields)) = items.split_last() else { return unread("a texture line") };
        let Some(&(_, d)) = DIMS.iter().find(|d| d.0 == *dim) else { return unread("a texture's sampler dim") };
        tex.dim = d;
        for item in fields {
            if item.starts_with('%') {
                /* `%n [(constant)] (<source type>)` */
                let Some(at) = item.rfind(" (") else { return unread("a texture source") };
                let name = item[at + 2..].strip_suffix(')').unwrap_or("");
                let Some(&(_, src_type)) = TEX_SRCS.iter().find(|x| x.0 == name) else {
                    return Err(format!("the texture source `{name}`"));
                };
                srcs.push((src_type, self.srcs(&item[..at])?[0].def));
            } else if let Some(v) = item.strip_suffix(" (texture)") {
                tex.texture_index = num(v, "a texture index")?;
            } else if let Some(v) = item.strip_suffix(" (sampler)") {
                tex.sampler_index = num(v, "a sampler index")?;
            } else if let Some(v) = item.strip_suffix(" (gather_component)") {
                tex.component = num(v, "a gather component")?;
            } else if let Some(v) = item.strip_prefix("backend_flags=0x") {
                tex.backend_flags = u32::from_str_radix(v, 16).or_else(|_| unread("a texture's backend flags"))?;
            } else {
                match *item {
                    "implicit lod" => tex.is_gather_implicit_lod = true,
                    "texture non-uniform" => tex.texture_non_uniform = true,
                    "sampler non-uniform" => tex.sampler_non_uniform = true,
                    "sparse" => tex.is_sparse = true,
                    "skip_helpers" => tex.skip_helpers = true,
                    _ => return unread("a texture field"),
                }
            }
        }
        tex_fields_from_srcs(&mut tex, &srcs, comps, |d| self.sh.def(d).comps);
        self.sh.tex_create(tex, &srcs, comps, bits).map_err(built)
    }

    fn index(&mut self, i: InstrId, op: NirIntrinsic, idx: NirIndex, item: &str) -> Rd<()> {
        if idx == NirIndex::IoSemantics {
            let Some(r) = item.strip_prefix("io location=") else { return unread("an intrinsic's `io` index") };
            let mut words = r.split(' ');
            let loc = location(words.next().unwrap_or(""))?;
            let mut io = IoSemantics { location: loc as u8, ..IoSemantics::default() };
            for w in words {
                if let Some(n) = w.strip_prefix("slots=") {
                    io.num_slots = num(n, "an intrinsic's `io` slots")?;
                } else {
                    match w {
                        "mediump" => io.medium_precision = true,
                        "no_signed_zero" => io.no_signed_zero = true,
                        "no_varying" => io.no_varying = true,
                        "no_sysval_output" => io.no_sysval_output = true,
                        _ => return Err(format!("the `io` flag `{w}`")),
                    }
                }
            }
            self.sh.set_io_semantics(i, io);
            return Ok(());
        }
        if idx == NirIndex::IoXfb {
            if item != "xfb()" {
                return unread("an intrinsic's `xfb` index");
            }
            return Ok(());
        }
        if idx == NirIndex::FpMathCtrl {
            let v = if item == "fp-fast-math" { 0 } else { fp_math_ctrl(item)? };
            self.sh.set_index(i, idx, i32::from(v));
            return Ok(());
        }
        let Some((key, value)) = item.split_once('=') else { return unread("an intrinsic's index") };
        let v: i32 = match idx {
            NirIndex::WriteMask => {
                if key != "wrmask" {
                    return unread("an intrinsic's write mask");
                }
                let mut m = 0;
                for c in value.chars() {
                    let Some(x) = "xyzw".find(c) else { return unread("a write mask of other than `xyzw`") };
                    m |= 1 << x;
                }
                m
            }
            NirIndex::SrcType | NirIndex::DestType => alu_type(value)?.0 as i32,
            NirIndex::InterpMode => match INTERP_MODE_NAMES.iter().position(|&n| n == value) {
                Some(k) => k as i32,
                None => return unread("an intrinsic's interpolation mode"),
            },
            NirIndex::Access => {
                if value == "none" {
                    0
                } else {
                    let mut m = 0;
                    for a in value.split('|') {
                        let Some(k) = ACCESS_NAMES.iter().position(|&n| n == a) else {
                            return unread("an access qualifier");
                        };
                        m |= 1 << k;
                    }
                    m
                }
            }
            _ => {
                if key != idx.info().name {
                    return Err(format!("the intrinsic `{}` with other than its indices", op.name()));
                }
                num(value, "an intrinsic's index value")?
            }
        };
        self.sh.set_index(i, idx, v);
        Ok(())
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

/// An array copy as nir_opt_find_array_copies makes it: the wildcard
/// derefs and the `copy_deref` read back as printed
/// (deqp_misc_constmat_mat2_highp, fragment, after the first
/// nir_opt_find_array_copies, cut to the copy).
#[test]
fn an_array_copy_reads_back() {
    const TEXT: &str =
        "decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    block b0:  // preds:
    32    %0 = deref_var &res (function_temp highp mat2)
    32    %1 = deref_var &flattening_tmp (function_temp mat2)
    32    %2 = deref_array &(*%1)[*] (function_temp vec2)  // &flattening_tmp[*]
    32    %3 = deref_array &(*%0)[*] (function_temp highp vec2)  // &res[*]
               @copy_deref (%3, %2) (dst_access=0, src_access=0)
               // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Fragment, TEXT);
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

/// A system value variable reads as `print_var_decl` writes it, its
/// location alone, by `gl_system_value_name` (deqp_misc_fragcoord_xyz's
/// `gl_FragCoord`, builtin_49's `gl_FrontFacing`, cut and padded as Mesa pads a
/// print of two defs).
#[test]
fn a_system_value_variable_reads() {
    const TEXT: &str = "shader: MESA_SHADER_FRAGMENT
name: GLSL1
decl_var system INTERP_MODE_NONE none mediump vec4 gl_FragCoord (SYSTEM_VALUE_FRAG_COORD)
decl_var system INTERP_MODE_FLAT none bool gl_FrontFacing (SYSTEM_VALUE_FRONT_FACE)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragCoord (system mediump vec4)
    32x4  %1 = @load_deref (%0) (access=none)
               // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Fragment, TEXT);
    for (v, loc) in [(0, 19), (1, 27)] {
        assert_eq!(sh.var(VarId(v)).mode, mode::SYSTEM_VALUE);
        assert_eq!(sh.var(VarId(v)).location, loc);
    }
    assert_eq!(printed(&mut sh), impl_of(TEXT));
}

/// A renamed variable is found by its printed name: `get_name` numbers
/// the renames with one counter of the print, so `param#2` is the second
/// `param`, not the third (deqp_arith_other_fmax_vs_mediump's locals,
/// cut to five and padded as Mesa pads a print of four defs).
#[test]
fn a_renamed_variable_reads_by_its_printed_name() {
    const TEXT: &str = "shader: MESA_SHADER_VERTEX
name: GLSL1
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none float[4] lowerp
    decl_var  INTERP_MODE_NONE none mediump float[4] param
    decl_var  INTERP_MODE_NONE none float[4] lowerp#0
    decl_var  INTERP_MODE_NONE none float[4] lowerp#1
    decl_var  INTERP_MODE_NONE none mediump float[4] param#2
    block b0:  // preds:
    32    %0 = deref_var &param#2 (function_temp mediump float[4])
    32    %1 = deref_var &lowerp#1 (function_temp float[4])
    32    %2 = deref_var &param (function_temp mediump float[4])
    32    %3 = deref_var &lowerp#0 (function_temp float[4])
               // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Vertex, TEXT);
    let vars: Vec<_> = sh
        .block_instrs(sh.start_block())
        .filter_map(|i| match sh.instr(i).kind {
            Kind::Deref(d) => Some(d.var.0),
            _ => None,
        })
        .collect();
    assert_eq!(vars, [4, 3, 1, 2]);
    assert_eq!(printed(&mut sh), impl_of(TEXT));
}

/// An `invariant` variable reads (the qualifier is dropped: no pass of the
/// pipeline reads it); another qualifier stops the reader by its name
/// (deqp_loops2_vs_inv_highp_1's `a_input` and `gl_Position`, cut).
#[test]
fn an_invariant_variable_reads() {
    const TEXT: &str = "shader: MESA_SHADER_VERTEX
name: GLSL1
decl_var invariant shader_in INTERP_MODE_NONE none highp vec4 a_input (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var invariant shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32    %0 = deref_var &a_input (shader_in highp vec4)
               // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Vertex, TEXT);
    assert_eq!(sh.var(VarId(0)).mode, mode::SHADER_IN);
    assert_eq!(sh.var(VarId(1)).location, 0);
    assert_eq!(printed(&mut sh), impl_of(TEXT));
    let centroid: &'static str =
        std::boxed::Box::leak(TEXT.replacen("invariant shader_in", "centroid shader_in", 1).into_boxed_str());
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let sh = shader(&arena, Stage::Vertex, centroid);
    assert_eq!((sh.var(VarId(0)).centroid, sh.var(VarId(1)).centroid), (true, false));
    let sample: &'static str =
        std::boxed::Box::leak(TEXT.replacen("invariant shader_in", "sample shader_in", 1).into_boxed_str());
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    assert_eq!(try_shader(&arena, Stage::Vertex, sample).err().as_deref(), Some("the variable qualifier `sample`"));
}

/// A matrix input reads with its components as `print_var_decl` names
/// more than four (`.abcdefghi` of a mat3, comp_mask_string), and a mat4
/// input without them (sixteen are not printed): chain_matattr3's `a_xf`
/// and deqp_fmaloc_fma_attrmat_unimat's `a_mat4` (moved to the fifth
/// attribute), and a vec2 output from its third component, as
/// print_var_decl writes a `location_frac` of 2.
#[test]
fn matrix_inputs_read_with_their_components() {
    const TEXT: &str = "shader: MESA_SHADER_VERTEX
name: GLSL1
decl_var shader_in INTERP_MODE_NONE none highp mat3 a_xf (VERT_ATTRIB_GENERIC1.abcdefghi, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp mat4 a_mat4 (VERT_ATTRIB_GENERIC4, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 v (VARYING_SLOT_VAR0.zw, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
               // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let sh = shader(&arena, Stage::Vertex, TEXT);
    assert_eq!((sh.var(VarId(0)).location, sh.var(VarId(0)).location_frac), (16, 0));
    assert_eq!((sh.var(VarId(1)).location, sh.var(VarId(1)).location_frac), (19, 0));
    assert_eq!((sh.var(VarId(2)).location, sh.var(VarId(2)).location_frac), (32, 2));
    let bad: &'static str = std::boxed::Box::leak(TEXT.replacen("abcdefghi", "xyz", 1).into_boxed_str());
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    assert_eq!(
        try_shader(&arena, Stage::Vertex, bad).err().as_deref(),
        Some("a variable's components other than its type's")
    );
}

/// Structures and unsized arrays read back as Mesa printed them: a
/// structure in a structure, an array of structures and a member of its
/// element, a field of an array type, a local array of structures, and
/// an unsized array's declaration. The lines are cut from the `ssa`
/// prints of deqp_fcf2c_nested_float_vec4_fs (`u_var`, with a constant
/// index for the run-time one), deqp_t3gap_vsunif_nested_struct_array_dynidx
/// (`s`) and deqp_colourpair_rnd_vs_vecop_fs_uniform (`gl_TexCoord`).
/// Each field takes the next index of its structure where the print
/// first names it.
#[test]
fn structures_and_unsized_arrays_read_back() {
    const TEXT: &str = "decl_var uniform INTERP_MODE_NONE none structType u_var (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_coords (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4[] gl_TexCoord (VARYING_SLOT_TEX0.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none S[2] s
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    32     %1 = deref_var &u_var (uniform structType)
    32     %2 = deref_struct &%1->m1 (uniform subStructType)  // &u_var.m1
    32     %3 = deref_struct &%2->ms2 (uniform subSubStructType[2])  // &u_var.m1.ms2
    32     %4 = deref_array &(*%3)[1] (uniform subSubStructType)  // &u_var.m1.ms2[1]
    32     %5 = deref_struct &%4->mss0 (uniform float)  // &u_var.m1.ms2[1].mss0
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &s (function_temp S[2])
    32     %8 = deref_array &(*%7)[1] (function_temp S)  // &s[1]
    32     %9 = deref_struct &%8->b (function_temp T[3])  // &s[1].b
    32    %10 = deref_array &(*%9)[1] (function_temp T)  // &s[1].b[1]
    32    %11 = deref_struct &%10->a (function_temp float)  // &s[1].b[1].a
                @store_deref (%11, %6) (wrmask=x, access=none)
    32    %12 = deref_struct &%8->a (function_temp float)  // &s[1].a
                @store_deref (%12, %6) (wrmask=x, access=none)
                // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Vertex, TEXT);
    let st = |name| sh.struct_by_name(name).unwrap_or_else(|| panic!("a structure `{name}`"));
    assert_eq!(sh.var(VarId(0)).ty, Type::structure(st("structType")));
    let gl_tex_coord = sh.var(VarId(2)).ty;
    assert!(gl_tex_coord.is_unsized_array() && gl_tex_coord.without_array() == Type::vec(BaseType::Float, 4));
    let s = sh.var(VarId(3)).ty;
    assert_eq!((s.without_array(), s.array), (Type::structure(st("S")), 2));
    /* `S` is named `b` first, then `a`; `T` only `a` */
    assert_eq!(sh.struct_field(st("S"), 0).map(|f| f.0), Some("b"));
    assert_eq!(sh.struct_field(st("S"), 1), Some(("a", Type::vec(BaseType::Float, 1))));
    assert_eq!(sh.struct_field(st("T"), 1), None);
    let ms2 = sh.struct_field(st("subStructType"), 0).unwrap().1;
    assert_eq!((ms2.without_array(), ms2.array), (Type::structure(st("subSubStructType")), 2));
    assert_eq!(printed(&mut sh), impl_of(TEXT));
}

/// What the reader does not read stops it by its name: a built-in type
/// the core does not hold, a block's interface type, a structure field
/// the print gives two types, a member of other than a structure.
#[test]
fn types_the_reader_does_not_read_are_named() {
    let read = |decl: &str, body: &str| {
        let text: &'static str = std::boxed::Box::leak(
            std::format!(
                "shader: MESA_SHADER_FRAGMENT\n{decl}\ndecl_function main () (entrypoint)\n\nimpl main {{\n    block b0:  // preds:\n{body}               // succs: b1\n    block b1:\n}}\n"
            )
            .into_boxed_str(),
        );
        let mut buf = std::vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        try_shader(&arena, Stage::Fragment, text).err()
    };
    let u = "decl_var uniform INTERP_MODE_NONE none structType u_var (~0, 0, 0)";
    for (decl, body, want) in [
        ("decl_var uniform INTERP_MODE_NONE none dvec4 u (~0, 0, 0)", "", "the GLSL type `dvec4`"),
        ("decl_var ubo INTERP_MODE_NONE none Block b (0, 0, 0)", "", "a block's interface type"),
        (
            u,
            "    32    %0 = deref_var &u_var (uniform structType)
    32    %1 = deref_struct &%0->m0 (uniform float)  // &u_var.m0
    32    %2 = deref_struct &%0->m0 (uniform vec4)  // &u_var.m0
",
            "a structure field the print gives two types",
        ),
        (
            "decl_var uniform INTERP_MODE_NONE none structType[2] u_var (~0, 0, 0)",
            "    32    %0 = deref_var &u_var (uniform structType[2])
    32    %1 = deref_struct &%0->m0 (uniform float)  // &u_var.m0
",
            "a `deref_struct` of other than a structure",
        ),
    ] {
        assert_eq!(read(decl, body).as_deref(), Some(want), "{decl}");
    }
    assert_eq!(read(u, ""), None);
}

/// The IO declarations of matrix varyings as Mesa prints them (`decl_var`
/// lines of the vertex shaders inside the link's first round:
/// deqp_fclane_mat_cols_sum's mat3, deqp_irindex_mat4_pair_unread's mat4;
/// and a scalar at its final place, the `c` of link_varyings_tests'
/// first pair): a mat3's nine components are lettered from `a`, a mat4's
/// sixteen not at all; the first letter is the first component
/// (`location_frac`).
#[test]
fn matrix_varyings_read_back() {
    const TEXT: &str = "shader: MESA_SHADER_VERTEX
decl_var shader_out INTERP_MODE_NONE none highp mat3 v_mat3 (VARYING_SLOT_VAR0.abcdefghi, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump mat4 v_mat4 (VARYING_SLOT_VAR0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp float c (VARYING_SLOT_VAR0.z, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
               // succs: b1
    block b1:
}
";
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let sh = shader(&arena, Stage::Vertex, TEXT);
    let place = |v: u32| {
        let var = sh.var(VarId(v));
        (var.ty.vec, var.ty.cols, var.location, var.location_frac)
    };
    assert_eq!(place(0), (3, 3, 32, 0));
    assert_eq!(place(1), (4, 4, 32, 0));
    assert_eq!(place(2), (1, 1, 32, 2));
}
