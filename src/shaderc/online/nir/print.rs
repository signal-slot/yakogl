// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2019 Intel Corporation
// SPDX-FileCopyrightText: 2015 Red Hat
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_print.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_gather_types.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c (nir_intrinsic_instr_src_type,
//    nir_intrinsic_instr_dest_type, nir_tex_instr_src_type, nir_tex_instr_need_sampler,
//    nir_tex_instr_has_explicit_tg4_offsets)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_io.c (nir_get_io_offset_src_number)
// Upstream: Mesa 26.2.1 src/compiler/shader_enums.c (the location names)
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c, nir_print.c,
//    nir_control_flow.c, nir_dominance.c, nir_lower_io.c, nir_gather_types.c, nir_search.c,
//    nir_intrinsics.py)
// Upstream-Copyright: Copyright (C) 2015, 2018 Red Hat (shader_enums.c, nir_intrinsics.py,
//    nir_clone.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_print_shader`'s lines for the function body: what Mesa prints under
//! `BIFROST_MESA_DEBUG=shaders` between `impl main {` and its `}`, byte
//! for byte (tools/mali/testdata/fbload_fbload.stderr:20-57 is one).
//!
//! Every later step compares a NIR through this printer, so it follows
//! `nir_print.c` line by line: the def column padded to the widest index,
//! the no-def lines aligned with the `=`, constants written in each
//! interpretation the `nir_gather_types` pass leaves possible, swizzles only
//! where they differ from the identity, the intrinsics' indices in their
//! order. Numbers are written as glibc's `printf` writes them (`%f`, `%e`,
//! "nan", "-inf").
//!
//! A texture instruction is printed with the source types the core models
//! ([`super::TexSrcType`]). Not printed yet, refused with
//! [`PrintError::Unsupported`]: a variable Mesa's printer would not declare
//! whose name another one has, and the intrinsic
//! indices whose names need tables no ES 2 shader reaches (formats,
//! descriptor and resource types, cooperative matrices, ray queries).
//! Debug info and annotations are not modelled (Mesa prints neither
//! here).

use core::fmt::{self, Write};

use super::{
    fp, metadata, mode, AluType, BaseType, BlockId, CfId, CfKind, CfList, DefId, DerefType, InstrId, JumpKind, Kind,
    NirIndex, SampledType, SamplerType, Shader, SrcId, Stage, TexOp, TexSrcType, Type, VarId,
};

/// Why printing stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrintError {
    Fmt,
    /// A construct this printer does not write yet (see the module text).
    Unsupported(&'static str),
    OutOfScratch,
}

impl From<fmt::Error> for PrintError {
    fn from(_: fmt::Error) -> PrintError {
        PrintError::Fmt
    }
}

type R = Result<(), PrintError>;

/// `print_state`, the part the body's lines read.
struct State<'o, 't> {
    out: &'o mut dyn Write,
    max_dest_index: u32,
    padding_for_no_dest: u32,
    divergence_valid: bool,
    float_types: &'t [u64],
    int_types: &'t [u64],
    var_suffix: &'t [u32],
}

fn bit(set: &[u64], i: u32) -> bool {
    set.get(i as usize / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
}

/// `nir_print_shader` (nir_print.c:3173-3180) for the impl `main`: the
/// defs numbered again (`nir_index_ssa_defs`), then [`function_impl`]. A
/// NIR Mesa prints is numbered this way, so a test compares with Mesa's
/// text through this entry.
pub fn print_shader(sh: &mut Shader, out: &mut dyn Write) -> R {
    sh.index_ssa_defs();
    function_impl(sh, "main", out)
}

/// `print_function_impl` (nir_print.c:2625-2675) with `print_name`: from
/// the empty line before `impl <name> {` to the empty line after its `}`.
/// Takes the shader mutably because Mesa's printer indexes the blocks
/// (`nir_index_blocks`).
pub fn function_impl(sh: &mut Shader, name: &str, out: &mut dyn Write) -> R {
    sh.index_blocks();
    let sh: &Shader = sh;
    let words = (sh.imp.ssa_alloc as usize).div_ceil(64);
    let arena = sh.arena;
    let float_types = arena.alloc_filled::<u64>(words, 0).map_err(|_| PrintError::OutOfScratch)?;
    let int_types = arena.alloc_filled::<u64>(words, 0).map_err(|_| PrintError::OutOfScratch)?;
    gather_types(sh, float_types, int_types);
    let var_suffix = var_suffixes(sh)?;
    let mut st = State {
        out,
        max_dest_index: sh.imp.ssa_alloc,
        padding_for_no_dest: 0,
        divergence_valid: sh.imp.valid_metadata & metadata::DIVERGENCE != 0,
        float_types,
        int_types,
        var_suffix,
    };
    write!(st.out, "\nimpl {} {{\n", name)?;
    for v in 0..sh.num_vars() {
        if sh.var(VarId(v)).mode == mode::FUNCTION_TEMP {
            indent(&mut st, 1)?;
            print_local_var_decl(sh, &mut st, VarId(v))?;
        }
    }
    print_cf_list(sh, &mut st, sh.imp.body, 1)?;
    indent(&mut st, 1)?;
    writeln!(st.out, "block b{}:", sh.block(sh.imp.end_block).index)?;
    write!(st.out, "}}\n\n")?;
    Ok(())
}

fn indent(st: &mut State, levels: u32) -> R {
    for _ in 0..levels {
        st.out.write_str("    ")?;
    }
    Ok(())
}

fn spaces(st: &mut State, n: u32) -> R {
    for _ in 0..n {
        st.out.write_char(' ')?;
    }
    Ok(())
}

fn divergence_status(st: &State, divergent: bool) -> &'static str {
    match (st.divergence_valid, divergent) {
        (false, _) => "",
        (true, true) => "div ",
        (true, false) => "con ",
    }
}

fn count_digits(n: u32) -> u32 {
    let mut d = 1;
    let mut n = n / 10;
    while n > 0 {
        d += 1;
        n /= 10;
    }
    d
}

fn print_cf_list(sh: &Shader, st: &mut State, l: CfList, tabs: u32) -> R {
    let mut c = l.first;
    while !c.is_none() {
        print_cf_node(sh, st, c, tabs)?;
        c = sh.cf(c).next;
    }
    Ok(())
}

fn print_cf_node(sh: &Shader, st: &mut State, c: CfId, tabs: u32) -> R {
    match sh.cf(c).kind {
        CfKind::Block(b) => print_block(sh, st, b, tabs),
        CfKind::If { cond, then_list, else_list, control } => {
            indent(st, tabs)?;
            st.out.write_str("if ")?;
            print_src(sh, st, cond, AluType::INVALID)?;
            match control {
                1 => st.out.write_str("  // flatten")?,
                2 => st.out.write_str("  // don't flatten")?,
                3 => st.out.write_str("  // divergent always taken")?,
                _ => {}
            }
            st.out.write_str(" {\n")?;
            print_cf_list(sh, st, then_list, tabs + 1)?;
            indent(st, tabs)?;
            st.out.write_str("} else {\n")?;
            print_cf_list(sh, st, else_list, tabs + 1)?;
            indent(st, tabs)?;
            st.out.write_str("}\n")?;
            Ok(())
        }
        CfKind::Loop { body, cont, control, divergent_break, .. } => {
            indent(st, tabs)?;
            write!(st.out, "{}loop", divergence_status(st, divergent_break))?;
            match control {
                1 => st.out.write_str("  // unroll")?,
                2 => st.out.write_str("  // don't unroll")?,
                _ => {}
            }
            st.out.write_str(" {\n")?;
            print_cf_list(sh, st, body, tabs + 1)?;
            indent(st, tabs)?;
            if !cont.first.is_none() {
                st.out.write_str("} continue {\n")?;
                print_cf_list(sh, st, cont, tabs + 1)?;
                indent(st, tabs)?;
            }
            st.out.write_str("}\n")?;
            Ok(())
        }
    }
}

/// `block_has_instruction_with_dest`.
fn block_has_instruction_with_dest(sh: &Shader, b: BlockId) -> bool {
    sh.block_instrs(b).any(|i| match sh.instr(i).kind {
        Kind::Intrinsic { op, .. } => op.info().has_dest,
        Kind::Jump { .. } => false,
        _ => true,
    })
}

/// `calculate_padding_for_no_dest`.
fn padding_for_no_dest(st: &State) -> u32 {
    let div = if st.divergence_valid { 4 } else { 0 };
    5 + 1 + div + 1 + count_digits(st.max_dest_index) + 1 + 1 + 1
}

/// The predecessors in index order (`nir_block_get_predecessors_sorted`),
/// written as " b<i>" each.
fn print_preds(sh: &Shader, st: &mut State, b: BlockId) -> R {
    let preds = sh.block_preds(b);
    let mut last: Option<u32> = None;
    /* A selection over the indices, ascending: no scratch for a sort. */
    for _ in 0..preds.len() {
        let next = preds.iter().map(|&p| sh.block(p).index).filter(|&i| last.is_none_or(|l| i > l)).min();
        let Some(i) = next else { break };
        for _ in preds.iter().filter(|&&p| sh.block(p).index == i) {
            write!(st.out, " b{}", i)?;
        }
        last = Some(i);
    }
    Ok(())
}

fn print_succs(sh: &Shader, st: &mut State, b: BlockId) -> R {
    for s in sh.block(b).succ {
        if !s.is_none() {
            write!(st.out, " b{}", sh.block(s).index)?;
        }
    }
    Ok(())
}

/// `print_block` (nir_print.c:2487-2532).
fn print_block(sh: &Shader, st: &mut State, b: BlockId, tabs: u32) -> R {
    st.padding_for_no_dest = if block_has_instruction_with_dest(sh, b) { padding_for_no_dest(st) } else { 0 };
    let bl = *sh.block(b);
    indent(st, tabs)?;
    write!(st.out, "{}block b{}:", divergence_status(st, bl.divergent), bl.index)?;
    if sh.block_first_instr(b).is_none() {
        st.out.write_str("  // preds:")?;
        print_preds(sh, st, b)?;
        st.out.write_str(", succs:")?;
        print_succs(sh, st, b)?;
        st.out.write_str("\n")?;
        return Ok(());
    }
    let block_length = 7 + count_digits(bl.index) + 1;
    let pred_padding = st.padding_for_no_dest.saturating_sub(block_length);
    spaces(st, pred_padding)?;
    st.out.write_str("// preds:")?;
    print_preds(sh, st, b)?;
    st.out.write_str("\n")?;
    for i in sh.block_instrs(b) {
        indent(st, tabs)?;
        print_instr(sh, st, i)?;
        st.out.write_str("\n")?;
    }
    indent(st, tabs)?;
    let pad = st.padding_for_no_dest;
    spaces(st, pad)?;
    st.out.write_str("// succs:")?;
    print_succs(sh, st, b)?;
    st.out.write_str("\n")?;
    Ok(())
}

fn print_no_dest_padding(st: &mut State) -> R {
    let pad = st.padding_for_no_dest;
    spaces(st, pad)
}

/* For 1 element, the size is intentionally omitted. */
const SIZES: [&str; 17] = [
    "x??", "   ", "x2 ", "x3 ", "x4 ", "x5 ", "x??", "x??", "x8 ", "x??", "x??", "x??", "x??", "x??", "x??", "x??",
    "x16",
];

/// `print_def`.
fn print_def(sh: &Shader, st: &mut State, d: DefId) -> R {
    let def = *sh.def(d);
    let ssa_padding =
        if st.max_dest_index != 0 { count_digits(st.max_dest_index) - count_digits(def.index) } else { 0 };
    let padding = (def.bits <= 8) as u32 + 1 + ssa_padding;
    write!(st.out, "{}{}{}", divergence_status(st, def.divergent), def.bits, SIZES[def.comps as usize])?;
    spaces(st, padding)?;
    write!(st.out, "%{}", def.index)?;
    Ok(())
}

fn print_instr(sh: &Shader, st: &mut State, i: InstrId) -> R {
    match sh.instr(i).kind {
        Kind::Alu { op, fp_math_ctrl, nsw, nuw } => {
            print_def(sh, st, sh.instr(i).def)?;
            let info = op.info();
            write!(st.out, " = {}", info.name)?;
            if nsw {
                st.out.write_str(".nsw")?;
            }
            if nuw {
                st.out.write_str(".nuw")?;
            }
            st.out.write_str(" ")?;
            for n in 0..info.num_inputs as u32 {
                if n != 0 {
                    st.out.write_str(", ")?;
                }
                print_alu_src(sh, st, i, n)?;
            }
            if fp_math_ctrl != 0 {
                st.out.write_str(" // ")?;
                print_fp_math_ctrl(st, fp_math_ctrl as u32)?;
            }
            Ok(())
        }
        Kind::LoadConst { .. } => {
            print_def(sh, st, sh.instr(i).def)?;
            st.out.write_str(" = load_const ")?;
            print_const_from_load(sh, st, i, AluType::INVALID)
        }
        Kind::Undef => {
            print_def(sh, st, sh.instr(i).def)?;
            st.out.write_str(" = undefined")?;
            Ok(())
        }
        Kind::Intrinsic { .. } => print_intrinsic(sh, st, i),
        Kind::Tex(_) => print_tex(sh, st, i),
        Kind::Phi => {
            print_def(sh, st, sh.instr(i).def)?;
            st.out.write_str(" = phi ")?;
            print_phi_srcs(sh, st, i)
        }
        Kind::Jump { kind, target, else_target } => {
            print_no_dest_padding(st)?;
            let idx = |b: BlockId| if b.is_none() { -1 } else { sh.block(b).index as i64 };
            match kind {
                JumpKind::Break => st.out.write_str("break")?,
                JumpKind::Continue => st.out.write_str("continue")?,
                JumpKind::Return => st.out.write_str("return")?,
                JumpKind::Halt => st.out.write_str("halt")?,
                JumpKind::Abort => st.out.write_str("abort")?,
                JumpKind::Goto => write!(st.out, "goto b{}", idx(target))?,
                JumpKind::GotoIf => {
                    write!(st.out, "goto b{} if ", idx(target))?;
                    print_src(sh, st, sh.instr_src(i, 0), AluType::INVALID)?;
                    write!(st.out, " else b{}", idx(else_target))?;
                }
            }
            Ok(())
        }
        Kind::Deref(_) => print_deref(sh, st, i),
    }
}

/// `nir_texop`'s names as `print_tex_instr` writes them
/// (nir_print.c:1931-2039), in [`TexOp`]'s order.
const TEXOP_NAMES: [&str; 34] = [
    "tex",
    "txb",
    "txl",
    "txd",
    "txf",
    "txf_ms",
    "txf_ms_fb",
    "txf_ms_mcs_intel",
    "txs",
    "lod",
    "tg4",
    "query_levels",
    "texture_samples",
    "samples_identical",
    "tex (pre-dispatchable)",
    "lod_bias",
    "fragment_fetch_amd",
    "fragment_mask_fetch_amd",
    "descriptor_amd",
    "sampler_descriptor_amd",
    "image_min_lod_agx",
    "has_custom_border_color_agx",
    "custom_border_color_agx",
    "hdr_dim_nv",
    "tex_type_nv",
    "sample_pos_nv",
    "gradient_pan",
    "sample_weighted_qcom",
    "box_filter_qcom",
    "block_match_sad_qcom",
    "block_match_ssd_qcom",
    "resinfo_intel",
    "sparse_residency_intel",
    "sparse_residency_txf_intel",
];

/// `sampler_dim_name` (nir_print.c:1288-1299), in [`super::SamplerDim`]'s
/// order.
const SAMPLER_DIM_NAMES: [&str; 10] =
    ["1D", "2D", "3D", "Cube", "Rect", "Buf", "External", "2D-MSAA", "Subpass", "Subpass-MSAA"];

/// `default_tg4_offsets` (nir.c:953-958).
const DEFAULT_TG4_OFFSETS: [[i8; 2]; 4] = [[0, 1], [1, 1], [1, 0], [0, 0]];

/// A texture source's name as `print_tex_instr` writes it
/// (nir_print.c:2055-2154).
fn tex_src_name(t: TexSrcType) -> Result<&'static str, PrintError> {
    Ok(match t {
        TexSrcType::Backend1 => "backend1",
        TexSrcType::Backend2 => "backend2",
        TexSrcType::Coord => "coord",
        TexSrcType::Projector => "projector",
        TexSrcType::Comparator => "comparator",
        TexSrcType::Offset => "offset",
        TexSrcType::Bias => "bias",
        TexSrcType::Lod => "lod",
        TexSrcType::MinLod => "min_lod",
        TexSrcType::MsIndex => "ms_index",
        TexSrcType::Ddx => "ddx",
        TexSrcType::Ddy => "ddy",
        TexSrcType::TextureDeref => "texture_deref",
        TexSrcType::SamplerDeref => "sampler_deref",
        TexSrcType::TextureOffset => "texture_offset",
        TexSrcType::SamplerOffset => "sampler_offset",
        TexSrcType::TextureHandle => "texture_handle",
        TexSrcType::SamplerHandle => "sampler_handle",
        TexSrcType::Plane => "plane",
        TexSrcType::None => return Err(PrintError::Unsupported("a texture source without a type")),
    })
}

/// `nir_tex_instr_src_type` (nir.c:3602-3677): how a texture source's
/// constant is read, the coordinate and the level an integer for a fetch.
pub(super) fn tex_src_type(op: TexOp, t: TexSrcType) -> AluType {
    let fetch = matches!(
        op,
        TexOp::Txf
            | TexOp::TxfMs
            | TexOp::TxfMsFb
            | TexOp::TxfMsMcsIntel
            | TexOp::SamplesIdentical
            | TexOp::FragmentFetchAmd
            | TexOp::FragmentMaskFetchAmd
            | TexOp::BlockMatchSadQcom
            | TexOp::BlockMatchSsdQcom
    );
    match t {
        TexSrcType::Coord if fetch => AluType::INT,
        TexSrcType::Coord => AluType::FLOAT,
        TexSrcType::Lod => match op {
            TexOp::Txs | TexOp::Txf | TexOp::TxfMs | TexOp::FragmentFetchAmd | TexOp::FragmentMaskFetchAmd => {
                AluType::INT
            }
            _ => AluType::FLOAT,
        },
        TexSrcType::Projector
        | TexSrcType::Comparator
        | TexSrcType::Bias
        | TexSrcType::MinLod
        | TexSrcType::Ddx
        | TexSrcType::Ddy
        | TexSrcType::Backend1
        | TexSrcType::Backend2 => AluType::FLOAT,
        TexSrcType::Offset | TexSrcType::MsIndex | TexSrcType::Plane => AluType::INT,
        TexSrcType::TextureDeref
        | TexSrcType::SamplerDeref
        | TexSrcType::TextureOffset
        | TexSrcType::SamplerOffset
        | TexSrcType::TextureHandle
        | TexSrcType::SamplerHandle => AluType::UINT,
        TexSrcType::None => AluType::INVALID,
    }
}

/// `nir_tex_instr_need_sampler` (nir.c:3441-3461).
fn tex_need_sampler(op: TexOp) -> bool {
    !matches!(
        op,
        TexOp::Txf
            | TexOp::TxfMs
            | TexOp::Txs
            | TexOp::QueryLevels
            | TexOp::TextureSamples
            | TexOp::SamplesIdentical
            | TexOp::DescriptorAmd
            | TexOp::ImageMinLodAgx
            | TexOp::FragmentMaskFetchAmd
            | TexOp::FragmentFetchAmd
            | TexOp::ResinfoIntel
            | TexOp::SparseResidencyTxfIntel
    )
}

/// `print_tex_instr` (nir_print.c:1922-2186): the def, `(<dest type>)`
/// and the op's name, each source with its constant and its type's name,
/// then the fields that are set and the sampler dimension.
fn print_tex(sh: &Shader, st: &mut State, i: InstrId) -> R {
    let Kind::Tex(n) = sh.instr(i).kind else { return Err(PrintError::Fmt) };
    let tex = *sh.tex(n);
    print_def(sh, st, sh.instr(i).def)?;
    st.out.write_str(" = (")?;
    print_alu_type(st, tex.dest_type)?;
    write!(st.out, "){} ", TEXOP_NAMES[tex.op as usize])?;
    let (mut has_texture_deref, mut has_sampler_deref) = (false, false);
    for (k, s) in sh.instr_srcs(i).enumerate() {
        if k > 0 {
            st.out.write_str(", ")?;
        }
        let t = sh.src(s).tex_src_type;
        print_src(sh, st, s, tex_src_type(tex.op, t))?;
        write!(st.out, " ({})", tex_src_name(t)?)?;
        has_texture_deref |= t == TexSrcType::TextureDeref;
        has_sampler_deref |= t == TexSrcType::SamplerDeref;
    }
    if tex.is_gather_implicit_lod {
        st.out.write_str(", implicit lod")?;
    }
    if tex.op == TexOp::Tg4 {
        write!(st.out, ", {} (gather_component)", tex.component)?;
    }
    if tex.op == TexOp::Tg4 && tex.tg4_offsets != DEFAULT_TG4_OFFSETS {
        let o = tex.tg4_offsets;
        write!(st.out, ", {{ ({}, {})", o[0][0], o[0][1])?;
        for x in &o[1..] {
            write!(st.out, ", ({}, {})", x[0], x[1])?;
        }
        st.out.write_str(" } (offsets)")?;
    }
    if tex.op != TexOp::TxfMsFb && !has_texture_deref {
        write!(st.out, ", {} (texture)", tex.texture_index)?;
    }
    if tex_need_sampler(tex.op) && !has_sampler_deref {
        write!(st.out, ", {} (sampler)", tex.sampler_index)?;
    }
    if tex.texture_non_uniform {
        st.out.write_str(", texture non-uniform")?;
    }
    if tex.sampler_non_uniform {
        st.out.write_str(", sampler non-uniform")?;
    }
    if tex.is_sparse {
        st.out.write_str(", sparse")?;
    }
    if tex.skip_helpers {
        st.out.write_str(", skip_helpers")?;
    }
    if tex.backend_flags != 0 {
        write!(st.out, ", backend_flags=0x{:X}", tex.backend_flags)?;
    }
    write!(st.out, ", {}", SAMPLER_DIM_NAMES[tex.dim as usize])?;
    Ok(())
}

/// `print_phi_instr`: the sources in predecessor-index order.
fn print_phi_srcs(sh: &Shader, st: &mut State, i: InstrId) -> R {
    let block = sh.instr(i).block;
    let preds = sh.block_preds(block);
    let mut last: Option<u32> = None;
    let mut first = true;
    for _ in 0..preds.len() {
        let next = preds.iter().map(|&p| sh.block(p).index).filter(|&x| last.is_none_or(|l| x > l)).min();
        let Some(x) = next else { break };
        for &p in preds.iter().filter(|&&p| sh.block(p).index == x) {
            let Some(s) = sh.instr_srcs(i).find(|&s| sh.src(s).pred == p) else {
                return Err(PrintError::Unsupported("a phi without a source for a predecessor"));
            };
            if !first {
                st.out.write_str(", ")?;
            }
            first = false;
            write!(st.out, "b{}: ", x)?;
            print_src(sh, st, s, AluType::INVALID)?;
        }
        last = Some(x);
    }
    Ok(())
}

/// `print_fp_math_ctrl`.
fn print_fp_math_ctrl(st: &mut State, c: u32) -> R {
    let exact = fp::EXACT as u32;
    if c & exact != 0 {
        if c & exact == exact {
            st.out.write_str("exact")?;
        } else if c & fp::NO_CONTRACT as u32 != 0 {
            st.out.write_str("no-contract")?;
        } else if c & fp::NO_REASSOC as u32 != 0 {
            st.out.write_str("no-reassoc")?;
        } else if c & fp::NO_TRANSFORM as u32 != 0 {
            st.out.write_str("no-transform")?;
        }
        if c & !exact != 0 {
            st.out.write_str(", ")?;
        }
    }
    if c & fp::PRESERVE_SZ_INF_NAN as u32 != 0 {
        st.out.write_str("preserve:")?;
        let mut first = true;
        for (b, name) in [(fp::PRESERVE_SIGNED_ZERO, "sz"), (fp::PRESERVE_INF, "inf"), (fp::PRESERVE_NAN, "nan")] {
            if c & b as u32 != 0 {
                if !first {
                    st.out.write_str(",")?;
                }
                first = false;
                st.out.write_str(name)?;
            }
        }
    }
    Ok(())
}

/// `print_alu_src`: the source, then the swizzle when a used channel is
/// not the identity or fewer channels are used than the def has.
fn print_alu_src(sh: &Shader, st: &mut State, i: InstrId, n: u32) -> R {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return Ok(()) };
    let info = op.info();
    let s = sh.instr_src(i, n);
    print_src(sh, st, s, AluType(info.input_types[n as usize]))?;
    /* nir_ssa_alu_instr_src_components */
    let used = if info.input_sizes[n as usize] > 0 {
        info.input_sizes[n as usize] as usize
    } else {
        sh.def(sh.instr(i).def).comps as usize
    };
    let swz = sh.src(s).swizzle;
    let mut print_swizzle = false;
    let mut used_channels = 0;
    for (c, &w) in swz.iter().enumerate().take(used) {
        used_channels += 1;
        if w as usize != c {
            print_swizzle = true;
            break;
        }
    }
    let live = sh.def(sh.src_def(s)).comps as usize;
    if print_swizzle || used_channels != live {
        let mask = comp_mask_string(live);
        st.out.write_str(".")?;
        for &w in swz.iter().take(used) {
            st.out.write_char(mask[w as usize] as char)?;
        }
    }
    Ok(())
}

fn comp_mask_string(n: usize) -> &'static [u8] {
    if n > 4 {
        b"abcdefghijklmnop"
    } else {
        b"xyzw"
    }
}

/// `print_src`: `%<index>`, then a constant's value in one
/// interpretation.
fn print_src(sh: &Shader, st: &mut State, s: SrcId, src_type: AluType) -> R {
    let d = sh.src_def(s);
    write!(st.out, "%{}", sh.def(d).index)?;
    let di = sh.def_instr(d);
    if let Kind::LoadConst { .. } = sh.instr(di).kind {
        st.out.write_str(" ")?;
        let mut ty = src_type.base();
        if ty == AluType::INVALID {
            let index = sh.def(d).index;
            if bit(st.float_types, index) && !bit(st.int_types, index) {
                ty = AluType::FLOAT;
            }
        }
        if ty == AluType::INVALID {
            ty = AluType::UINT;
        }
        print_const_from_load(sh, st, di, ty)?;
    }
    Ok(())
}

/// `print_const_from_load` (nir_print.c:275-392).
fn print_const_from_load(sh: &Shader, st: &mut State, i: InstrId, ty: AluType) -> R {
    let def = *sh.def(sh.instr(i).def);
    let bits = def.bits;
    let values = sh.const_values(i);
    let ty = ty.base();
    if bits == 1 || ty == AluType::BOOL {
        st.out.write_str("(")?;
        for (k, &v) in values.iter().enumerate() {
            if k != 0 {
                st.out.write_str(", ")?;
            }
            st.out.write_str(if v & 0xff != 0 { "true" } else { "false" })?;
        }
        st.out.write_str(")")?;
        return Ok(());
    }
    st.out.write_str("(")?;
    if ty != AluType::INVALID {
        for (k, &v) in values.iter().enumerate() {
            if k != 0 {
                st.out.write_str(", ")?;
            }
            if ty == AluType::FLOAT {
                print_float(st.out, v, bits)?;
            } else {
                write!(st.out, "0x{:x}", v)?;
            }
        }
    } else {
        let mut needs_float = bits > 8;
        let mut needs_signed = false;
        let mut needs_decimal = false;
        for &v in values {
            needs_signed |= sext(v, bits) < 0;
            needs_decimal |= v >= 10;
        }
        let index = def.index;
        let (inferred_int, inferred_float) = (bit(st.int_types, index), bit(st.float_types, index));
        if inferred_int && !inferred_float {
            needs_float = false;
        } else if inferred_float && !inferred_int {
            needs_signed = false;
            needs_decimal = false;
        }
        let sep = |st: &mut State| -> R {
            st.out.write_str(if values.len() > 1 { ") = (" } else { " = " })?;
            Ok(())
        };
        for (k, &v) in values.iter().enumerate() {
            if k != 0 {
                st.out.write_str(", ")?;
            }
            /* print_hex_padded_const_value */
            write!(st.out, "0x{:01$x}", v, bits as usize / 4)?;
        }
        if needs_float {
            sep(st)?;
            for (k, &v) in values.iter().enumerate() {
                if k != 0 {
                    st.out.write_str(", ")?;
                }
                print_float(st.out, v, bits)?;
            }
        }
        if needs_signed {
            sep(st)?;
            for (k, &v) in values.iter().enumerate() {
                if k != 0 {
                    st.out.write_str(", ")?;
                }
                write!(st.out, "{:+}", sext(v, bits))?;
            }
        }
        if needs_decimal {
            sep(st)?;
            for (k, &v) in values.iter().enumerate() {
                if k != 0 {
                    st.out.write_str(", ")?;
                }
                write!(st.out, "{}", v)?;
            }
        }
    }
    st.out.write_str(")")?;
    Ok(())
}

/// A constant's low `bits` read as a signed integer.
fn sext(v: u64, bits: u8) -> i64 {
    if bits >= 64 {
        v as i64
    } else {
        let sh = 64 - bits as u32;
        ((v << sh) as i64) >> sh
    }
}

/// `print_float_const_value`: `nir_const_value_as_float`, then `%e` from
/// 1e6 up and `%f` below.
fn print_float(out: &mut dyn Write, v: u64, bits: u8) -> R {
    let d = match bits {
        16 => half_to_f64(v as u16),
        32 => f32::from_bits(v as u32) as f64,
        64 => f64::from_bits(v),
        _ => return Err(PrintError::Unsupported("a float constant of 8 bits")),
    };
    if d.abs() >= 1000000.0 {
        printf_e(out, d)
    } else {
        printf_f(out, d)
    }
}

/// `_mesa_half_to_float`, exact.
fn half_to_f64(h: u16) -> f64 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = (h >> 10) & 0x1f;
    let m = (h & 0x3ff) as f64;
    let mag = match e {
        0 => m * (1.0 / 16777216.0),
        31 if m == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        /* 2^(e - 15), a normal f64 built from its exponent field */
        _ => (1.0 + m / 1024.0) * f64::from_bits(((i64::from(e) - 15 + 1023) as u64) << 52),
    };
    sign * mag
}

/// glibc's `%f` for a value below 1e6 in magnitude. Rust's `{:.6}` rounds
/// the exact binary value to six decimals, ties to even, as glibc does
/// (both checked on 0.0078125 and 0.0234375); only NaN is spelled
/// differently.
fn printf_f(out: &mut dyn Write, d: f64) -> R {
    if d.is_nan() {
        out.write_str(if d.is_sign_negative() { "-nan" } else { "nan" })?;
    } else {
        write!(out, "{:.6}", d)?;
    }
    Ok(())
}

/// glibc's `%e` for a value of 1e6 or more in magnitude: Rust's `{:.6e}`
/// rounds as `%e` does but writes the exponent bare ("1.000000e7"), so the
/// exponent is written again with its sign and at least two digits.
fn printf_e(out: &mut dyn Write, d: f64) -> R {
    if d.is_infinite() {
        out.write_str(if d < 0.0 { "-inf" } else { "inf" })?;
        return Ok(());
    }
    let mut buf = Buf { b: [0; 32], n: 0 };
    write!(buf, "{:.6e}", d)?;
    let text = core::str::from_utf8(&buf.b[..buf.n]).map_err(|_| PrintError::Fmt)?;
    let (mantissa, exp) = text.split_once('e').ok_or(PrintError::Fmt)?;
    let exp: i32 = exp.parse().map_err(|_| PrintError::Fmt)?;
    write!(out, "{}e{}{:02}", mantissa, if exp < 0 { '-' } else { '+' }, exp.unsigned_abs())?;
    Ok(())
}

/// A fixed buffer to write a number into.
struct Buf {
    b: [u8; 32],
    n: usize,
}

impl Write for Buf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.n + s.len();
        if end > self.b.len() {
            return Err(fmt::Error);
        }
        self.b[self.n..end].copy_from_slice(s.as_bytes());
        self.n = end;
        Ok(())
    }
}

// ---- intrinsics ----

/// `nir_get_io_offset_src_number` (nir_lower_io.c:1001), by name.
pub fn io_offset_src_number(name: &str) -> Option<u32> {
    match name {
        "load_input"
        | "load_per_primitive_input"
        | "load_output"
        | "load_pixel_local"
        | "load_shared"
        | "load_shared_nv"
        | "load_shared_lock_nv"
        | "load_task_payload"
        | "load_uniform"
        | "load_constant"
        | "load_push_constant"
        | "load_kernel_input"
        | "load_global"
        | "load_global_intel"
        | "load_global_2x32"
        | "load_global_constant"
        | "load_global_etna"
        | "load_global_nv"
        | "load_global_transpose_amd"
        | "load_scratch"
        | "load_scratch_nv"
        | "load_scratch_intel"
        | "load_fs_input_interp_deltas"
        | "shared_atomic"
        | "shared_atomic_nv"
        | "shared_atomic_swap"
        | "shared_atomic_swap_nv"
        | "task_payload_atomic"
        | "task_payload_atomic_swap"
        | "global_atomic"
        | "global_atomic_2x32"
        | "global_atomic_nv"
        | "global_atomic_swap"
        | "global_atomic_swap_2x32"
        | "global_atomic_swap_nv"
        | "load_coefficients_agx"
        | "load_shared_block_intel"
        | "load_global_block_intel"
        | "load_shared_uniform_block_intel"
        | "load_global_constant_uniform_block_intel"
        | "load_urb_lsc_intel"
        | "load_shared2_amd"
        | "load_const_ir3"
        | "load_shared_ir3"
        | "load_push_data_intel"
        | "vild_nv"
        | "load_shader_indirect_data_intel"
        | "cmat_load_shared_nv" => Some(0),
        "load_ubo"
        | "load_ubo_vec4"
        | "load_ssbo"
        | "load_input_vertex"
        | "load_per_vertex_input"
        | "load_per_vertex_output"
        | "load_per_view_output"
        | "load_per_primitive_output"
        | "load_interpolated_input"
        | "load_global_amd"
        | "load_global_tr_amd"
        | "load_global_bounded"
        | "load_global_constant_offset"
        | "load_global_constant_bounded"
        | "load_global_offset"
        | "store_output"
        | "store_pixel_local"
        | "store_shared"
        | "store_shared_nv"
        | "store_shared_unlock_nv"
        | "store_task_payload"
        | "store_global"
        | "store_global_intel"
        | "store_global_2x32"
        | "store_global_etna"
        | "store_global_nv"
        | "store_urb_lsc_intel"
        | "store_scratch"
        | "store_scratch_nv"
        | "store_scratch_intel"
        | "ssbo_atomic"
        | "ssbo_atomic_swap"
        | "ldc_nv"
        | "ldcx_nv"
        | "load_ssbo_block_intel"
        | "store_global_block_intel"
        | "store_shared_block_intel"
        | "load_ubo_uniform_block_intel"
        | "load_ssbo_uniform_block_intel"
        | "load_urb_vec4_intel"
        | "load_buffer_amd"
        | "store_shared2_amd"
        | "store_shared_ir3"
        | "load_ssbo_intel" => Some(1),
        "store_ssbo"
        | "store_per_vertex_output"
        | "store_per_view_output"
        | "store_per_primitive_output"
        | "store_global_offset"
        | "load_attribute_pan"
        | "store_ssbo_block_intel"
        | "store_urb_vec4_intel"
        | "store_buffer_amd"
        | "store_ssbo_intel"
        | "store_global_amd"
        | "global_atomic_amd"
        | "load_ssbo_ir3" => Some(2),
        "store_ssbo_ir3" | "global_atomic_swap_amd" => Some(3),
        _ => image_offset_src_number(name),
    }
}

/// The `IMG_CASE` rows of `nir_get_io_offset_src_number`: the image,
/// image_deref, bindless_image and image_heap forms of eight operations.
fn image_offset_src_number(name: &str) -> Option<u32> {
    let op = ["image_deref_", "bindless_image_", "image_heap_", "image_"].iter().find_map(|p| name.strip_prefix(p))?;
    match op {
        "load"
        | "store"
        | "sparse_load"
        | "atomic"
        | "atomic_swap"
        | "texel_address"
        | "samples_identical"
        | "fragment_mask_load_amd" => Some(1),
        _ => None,
    }
}

/// The deref an intrinsic's source `n` reads, as its type.
fn deref_type_of(sh: &Shader, i: InstrId, n: u32) -> Option<Type> {
    let d = sh.src_def(sh.instr_src(i, n));
    match sh.instr(sh.def_instr(d)).kind {
        Kind::Deref(dr) => Some(dr.ty),
        _ => None,
    }
}

/// `nir_intrinsic_instr_src_type` (nir.c:3348-3386).
fn intrinsic_src_type(sh: &Shader, i: InstrId, n: u32) -> AluType {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return AluType::INVALID };
    let name = op.info().name;
    match name {
        "store_deref" if n == 1 => {
            return deref_type_of(sh, i, 0).map_or(AluType::INVALID, |t| t.alu_type());
        }
        "store_output" if n == 0 => {
            return AluType(sh.index(i, NirIndex::SrcType).unwrap_or(0) as u8);
        }
        _ => {}
    }
    if io_offset_src_number(name) == Some(n) {
        return AluType::INT;
    }
    AluType::INVALID
}

/// `nir_intrinsic_instr_dest_type` (nir.c:3388-3408).
fn intrinsic_dest_type(sh: &Shader, i: InstrId) -> AluType {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return AluType::INVALID };
    match op.info().name {
        "load_deref" => deref_type_of(sh, i, 0).map_or(AluType::INVALID, |t| t.alu_type()),
        "load_input" | "load_per_primitive_input" | "load_uniform" => {
            AluType(sh.index(i, NirIndex::DestType).unwrap_or(0) as u8)
        }
        _ => AluType::INVALID,
    }
}

/// `print_alu_type`.
fn print_alu_type(st: &mut State, t: AluType) -> R {
    let name = match t.base() {
        AluType::INT => "int",
        AluType::UINT => "uint",
        AluType::BOOL => "bool",
        AluType::FLOAT => "float",
        _ => "invalid",
    };
    if t.size() != 0 {
        write!(st.out, "{}{}", name, t.size())?;
    } else {
        st.out.write_str(name)?;
    }
    Ok(())
}

/// The `print_access` names by bit: ACCESS_COHERENT is bit 0 ...
/// ACCESS_ESTREAM_PAN bit 22 (shader_enums.h:1091-1292).
pub(super) const ACCESS_NAMES: [&str; 23] = [
    "coherent",
    "restrict",
    "volatile",
    "writeonly",
    "readonly",
    "non-uniform",
    "reorderable",
    "non-temporal",
    "include-helpers",
    "is-swizzled-amd",
    "uses-format-amd",
    "fmask-lowered-amd",
    "speculatable",
    "cp-ge-coherent-amd",
    "in-bounds",
    "keep-scalar",
    "smem-amd",
    "skip-helpers",
    "atomic",
    "fused-eu-disable-intel",
    "sparse",
    "istream-pan",
    "estream-pan",
];

/// `print_access`.
fn print_access(st: &mut State, access: u32, sep: &str) -> R {
    if access == 0 {
        st.out.write_str("none")?;
        return Ok(());
    }
    /* nir_print.c lists readonly (bit 4) before writeonly (bit 3). */
    const ORDER: [u32; 23] = [0, 1, 2, 4, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22];
    let mut first = true;
    for b in ORDER {
        if access & (1 << b) != 0 {
            write!(st.out, "{}{}", if first { "" } else { sep }, ACCESS_NAMES[b as usize])?;
            first = false;
        }
    }
    Ok(())
}

/// `get_variable_mode_str` of one mode bit, `want_local_global_mode` set.
fn mode_str(bit: u32) -> &'static str {
    match bit {
        0 => "system",
        1 => "uniform",
        2 => "shader_in",
        3 => "shader_out",
        4 => "image",
        5 => "shader_call_data",
        6 => "ray_hit_attrib",
        7 => "ubo",
        8 => "push_const",
        9 => "ssbo",
        10 => "constant",
        11 => "task_payload",
        12 => "node_payload",
        13 => "node_payload_in",
        14 => "pixel_local_in",
        15 => "pixel_local_out",
        16 => "pixel_local",
        20 => "resource_heap",
        21 => "sampler_heap",
        22 => "shader_temp",
        23 => "function_temp",
        24 => "shared",
        25 => "global",
        _ => "",
    }
}

pub(super) const VERT_ATTRIB_NAMES: [&str; 32] = [
    "VERT_ATTRIB_POS",
    "VERT_ATTRIB_NORMAL",
    "VERT_ATTRIB_COLOR0",
    "VERT_ATTRIB_COLOR1",
    "VERT_ATTRIB_FOG",
    "VERT_ATTRIB_COLOR_INDEX",
    "VERT_ATTRIB_TEX0",
    "VERT_ATTRIB_TEX1",
    "VERT_ATTRIB_TEX2",
    "VERT_ATTRIB_TEX3",
    "VERT_ATTRIB_TEX4",
    "VERT_ATTRIB_TEX5",
    "VERT_ATTRIB_TEX6",
    "VERT_ATTRIB_TEX7",
    "VERT_ATTRIB_POINT_SIZE",
    "VERT_ATTRIB_GENERIC0",
    "VERT_ATTRIB_GENERIC1",
    "VERT_ATTRIB_GENERIC2",
    "VERT_ATTRIB_GENERIC3",
    "VERT_ATTRIB_GENERIC4",
    "VERT_ATTRIB_GENERIC5",
    "VERT_ATTRIB_GENERIC6",
    "VERT_ATTRIB_GENERIC7",
    "VERT_ATTRIB_GENERIC8",
    "VERT_ATTRIB_GENERIC9",
    "VERT_ATTRIB_GENERIC10",
    "VERT_ATTRIB_GENERIC11",
    "VERT_ATTRIB_GENERIC12",
    "VERT_ATTRIB_GENERIC13",
    "VERT_ATTRIB_GENERIC14",
    "VERT_ATTRIB_GENERIC15",
    "VERT_ATTRIB_EDGEFLAG",
];

pub(super) const VARYING_SLOT_NAMES: [&str; 32] = [
    "VARYING_SLOT_POS",
    "VARYING_SLOT_COL0",
    "VARYING_SLOT_COL1",
    "VARYING_SLOT_FOGC",
    "VARYING_SLOT_TEX0",
    "VARYING_SLOT_TEX1",
    "VARYING_SLOT_TEX2",
    "VARYING_SLOT_TEX3",
    "VARYING_SLOT_TEX4",
    "VARYING_SLOT_TEX5",
    "VARYING_SLOT_TEX6",
    "VARYING_SLOT_TEX7",
    "VARYING_SLOT_PSIZ",
    "VARYING_SLOT_BFC0",
    "VARYING_SLOT_BFC1",
    "VARYING_SLOT_EDGE",
    "VARYING_SLOT_CLIP_VERTEX",
    "VARYING_SLOT_CLIP_DIST0",
    "VARYING_SLOT_CLIP_DIST1",
    "VARYING_SLOT_CULL_DIST0",
    "VARYING_SLOT_CULL_DIST1",
    "VARYING_SLOT_PRIMITIVE_ID",
    "VARYING_SLOT_LAYER",
    "VARYING_SLOT_VIEWPORT",
    "VARYING_SLOT_FACE",
    "VARYING_SLOT_PNTC",
    "VARYING_SLOT_TESS_LEVEL_OUTER",
    "VARYING_SLOT_TESS_LEVEL_INNER",
    "VARYING_SLOT_BOUNDING_BOX0",
    "VARYING_SLOT_BOUNDING_BOX1",
    "VARYING_SLOT_VIEW_INDEX",
    "VARYING_SLOT_VIEWPORT_MASK",
];

/// `glsl_interp_mode_name` (shader_enums.c) by `glsl_interp_mode`.
pub(super) const INTERP_MODE_NAMES: [&str; 5] =
    ["INTERP_MODE_NONE", "INTERP_MODE_SMOOTH", "INTERP_MODE_FLAT", "INTERP_MODE_NOPERSPECTIVE", "INTERP_MODE_EXPLICIT"];

pub(super) const FRAG_RESULT_NAMES: [&str; 13] = [
    "FRAG_RESULT_DEPTH",
    "FRAG_RESULT_STENCIL",
    "FRAG_RESULT_COLOR",
    "FRAG_RESULT_SAMPLE_MASK",
    "FRAG_RESULT_DATA0",
    "FRAG_RESULT_DATA1",
    "FRAG_RESULT_DATA2",
    "FRAG_RESULT_DATA3",
    "FRAG_RESULT_DATA4",
    "FRAG_RESULT_DATA5",
    "FRAG_RESULT_DATA6",
    "FRAG_RESULT_DATA7",
    "FRAG_RESULT_DUAL_SRC_BLEND",
];

/// `gl_varying_slot_name_for_stage` (shader_enums.c:186-330) for a vertex
/// or fragment shader.
fn varying_slot_name(st: &mut State, loc: u32, stage: Stage) -> R {
    /* VARYING_SLOT_PRIMITIVE_SHADING_RATE = FACE; GS_HEADER_IR3 =
     * BOUNDING_BOX0 in a vertex shader. */
    if stage != Stage::Fragment && loc == 24 {
        st.out.write_str("VARYING_SLOT_PRIMITIVE_SHADING_RATE")?;
    } else if stage == Stage::Vertex && loc == 28 {
        st.out.write_str("VARYING_SLOT_GS_HEADER_IR3")?;
    } else if loc < 32 {
        st.out.write_str(VARYING_SLOT_NAMES[loc as usize])?;
    } else if loc < 64 {
        write!(st.out, "VARYING_SLOT_VAR{}", loc - 32)?;
    } else if loc < 96 {
        write!(st.out, "VARYING_SLOT_PATCH{}", loc - 64)?;
    } else if loc < 112 {
        write!(st.out, "VARYING_SLOT_VAR{}_16BIT", loc - 96)?;
    } else {
        st.out.write_str("UNKNOWN")?;
    }
    Ok(())
}

/// The variable mode `print_intrinsic_instr` names an IO location by.
fn io_mode(name: &str) -> u32 {
    match name {
        "load_input"
        | "load_per_primitive_input"
        | "load_interpolated_input"
        | "load_per_vertex_input"
        | "load_input_vertex"
        | "load_coefficients_agx"
        | "load_attribute_pan"
        | "load_fs_coeffs_pco" => mode::SHADER_IN,
        "load_output"
        | "load_per_vertex_output"
        | "load_per_primitive_output"
        | "store_output"
        | "store_per_primitive_output"
        | "store_per_vertex_output"
        | "store_per_view_output"
        | "blend_pan"
        | "blend2_pan"
        | "load_blend_input_pan"
        | "load_clear_value_pan"
        | "load_tile_pan"
        | "load_tile_res_pan"
        | "store_tile_pan" => mode::SHADER_OUT,
        "load_pixel_local" | "store_pixel_local" => 1 << 16,
        _ => 0,
    }
}

/// `get_location_str` for a vertex or fragment shader.
fn print_location(st: &mut State, loc: u32, stage: Stage, m: u32) -> R {
    match (stage, m) {
        (Stage::Vertex, mode::SHADER_IN) => {
            st.out.write_str(VERT_ATTRIB_NAMES.get(loc as usize).copied().unwrap_or("UNKNOWN"))?;
        }
        (Stage::Vertex, mode::SHADER_OUT) | (Stage::Fragment, mode::SHADER_IN) => varying_slot_name(st, loc, stage)?,
        (Stage::Fragment, mode::SHADER_OUT) => {
            st.out.write_str(FRAG_RESULT_NAMES.get(loc as usize).copied().unwrap_or("UNKNOWN"))?;
        }
        _ => {
            /* snprintf(buf, 4, "%u") keeps three digits. */
            let mut v = loc;
            while v >= 1000 {
                v /= 10;
            }
            write!(st.out, "{}", v)?;
        }
    }
    Ok(())
}

/// `print_intrinsic_instr` (nir_print.c:1310-1920).
fn print_intrinsic(sh: &Shader, st: &mut State, i: InstrId) -> R {
    let Kind::Intrinsic { op, num_components, .. } = sh.instr(i).kind else { return Ok(()) };
    let const_index = sh.const_indices(i);
    let info = op.info();
    if info.has_dest {
        print_def(sh, st, sh.instr(i).def)?;
        st.out.write_str(" = ")?;
    } else {
        print_no_dest_padding(st)?;
    }
    write!(st.out, "@{}", info.name)?;
    let num_srcs = info.src_components.len() as u32;
    for n in 0..num_srcs {
        st.out.write_str(if n == 0 { " (" } else { ", " })?;
        print_src(sh, st, sh.instr_src(i, n), intrinsic_src_type(sh, i, n))?;
    }
    if num_srcs != 0 {
        st.out.write_str(")")?;
    }
    for (k, &(idx, slot)) in info.indices.iter().enumerate() {
        let off = slot as usize;
        let v = const_index[off];
        if idx == NirIndex::PreambleClass && v == 0 {
            continue;
        }
        st.out.write_str(if k == 0 { " (" } else { ", " })?;
        match idx {
            NirIndex::WriteMask => {
                st.out.write_str("wrmask=")?;
                let mask = comp_mask_string(num_components as usize);
                for c in 0..num_components as usize {
                    if (v >> c) & 1 != 0 {
                        st.out.write_char(mask[c] as char)?;
                    }
                }
            }
            NirIndex::ImageArray => {
                write!(st.out, "image_array={}", if v != 0 { "true" } else { "false" })?;
            }
            NirIndex::SrcType => {
                st.out.write_str("src_type=")?;
                print_alu_type(st, AluType(v as u8))?;
            }
            NirIndex::DestType => {
                st.out.write_str("dest_type=")?;
                print_alu_type(st, AluType(v as u8))?;
            }
            NirIndex::SwizzleMask => {
                if info.name == "quad_swizzle_amd" || info.name == "masked_swizzle_amd" {
                    return Err(PrintError::Unsupported("an AMD swizzle mask"));
                }
                write!(st.out, "swizzle_mask={}", v)?;
            }
            NirIndex::MemorySemantics => {
                st.out.write_str("mem_semantics=")?;
                st.out.write_str(match v & 3 {
                    0 => "NONE",
                    1 => "ACQ",
                    2 => "REL",
                    _ => "ACQ|REL",
                })?;
                for (b, s) in [(4, "|AVAILABLE"), (8, "|VISIBLE"), (16, "|ARRIVE"), (32, "|WAIT")] {
                    if v & b != 0 {
                        st.out.write_str(s)?;
                    }
                }
            }
            NirIndex::MemoryModes => {
                st.out.write_str("mem_modes=")?;
                let mut modes = v as u32;
                if modes == 0 {
                    st.out.write_char('0')?;
                }
                while modes != 0 {
                    let m = modes.trailing_zeros();
                    modes &= modes - 1;
                    write!(st.out, "{}{}", mode_str(m), if modes != 0 { "|" } else { "" })?;
                }
            }
            NirIndex::ExecutionScope | NirIndex::MemoryScope => {
                const SCOPES: [&str; 7] =
                    ["NONE", "INVOCATION", "SUBGROUP", "SHADER_CALL", "WORKGROUP", "QUEUE_FAMILY", "DEVICE"];
                write!(st.out, "{}={}", idx.info().name, SCOPES.get(v as usize).copied().unwrap_or("UNKNOWN"))?;
            }
            NirIndex::IoSemantics => {
                let io = super::IoSemantics::unpack([v, const_index[off + 1]]);
                st.out.write_str("io location=")?;
                print_location(st, io.location as u32, sh.stage, io_mode(info.name))?;
                write!(st.out, " slots={}", io.num_slots)?;
                for (on, s) in [
                    (io.interp_explicit_strict, " explicit_strict"),
                    (io.dual_source_blend_index, " dualsrc"),
                    (io.fb_fetch_output, " fbfetch"),
                    (io.fb_fetch_output_coherent, " coherent"),
                    (io.per_view, " perview"),
                    (io.medium_precision, " mediump"),
                    (io.high_16bits, " high_16bits"),
                    (io.high_dvec2, " high_dvec2"),
                    (io.no_varying, " no_varying"),
                    (io.no_sysval_output, " no_sysval_output"),
                    (io.no_validate, " no_validate"),
                    (io.no_signed_zero, " no_signed_zero"),
                ] {
                    if on {
                        st.out.write_str(s)?;
                    }
                }
            }
            NirIndex::IoXfb => {
                st.out.write_str("xfb(")?;
                let mut first = true;
                for c in 0..4u32 {
                    let w = const_index[off + c as usize / 2] as u32 >> (16 * (c % 2));
                    let (n, buffer, offset) = (w & 0xf, (w >> 4) & 0xf, (w >> 8) & 0xff);
                    if n == 0 {
                        continue;
                    }
                    if !first {
                        st.out.write_str(", ")?;
                    }
                    first = false;
                    if n > 1 {
                        write!(st.out, "components={}..{}", c, c + n - 1)?;
                    } else {
                        write!(st.out, "component={}", c)?;
                    }
                    write!(st.out, " buffer={} offset={}", buffer, offset * 4)?;
                }
                st.out.write_str(")")?;
            }
            NirIndex::RoundingMode => {
                st.out.write_str("rounding_mode=")?;
                st.out.write_str(match v {
                    0 => "undef",
                    1 => "rtne",
                    2 => "ru",
                    3 => "rd",
                    4 => "rtz",
                    _ => "unknown",
                })?;
            }
            NirIndex::Access => {
                st.out.write_str("access=")?;
                print_access(st, v as u32, "|")?;
            }
            NirIndex::MatrixLayout => {
                st.out.write_str("matrix_layout=")?;
                /* GLSL_MATRIX_LAYOUT_COLUMN_MAJOR = 1, ROW_MAJOR = 2. */
                st.out.write_str(match v {
                    2 => "row_major",
                    1 => "col_major",
                    _ => "unknown",
                })?;
            }
            NirIndex::InterpMode => {
                write!(st.out, "interp_mode={}", INTERP_MODE_NAMES.get(v as usize).copied().unwrap_or("UNKNOWN"))?;
            }
            NirIndex::PreambleClass => {
                st.out.write_str(match v {
                    1 => "class=image",
                    2 => "class=sampler",
                    _ => return Err(PrintError::Unsupported("a preamble class")),
                })?;
            }
            NirIndex::FpMathCtrl => {
                if v != 0 {
                    print_fp_math_ctrl(st, v as u32)?;
                } else {
                    st.out.write_str("fp-fast-math")?;
                }
            }
            NirIndex::ReductionOp
            | NirIndex::AtomicOp
            | NirIndex::ImageDim
            | NirIndex::Format
            | NirIndex::DescType
            | NirIndex::ResourceType
            | NirIndex::RayQueryValue
            | NirIndex::ResourceAccessIntel
            | NirIndex::CmatDesc
            | NirIndex::DstCmatDesc
            | NirIndex::SrcCmatDesc
            | NirIndex::CmatSignedMask
            | NirIndex::AluOp => return Err(PrintError::Unsupported(idx.info().name)),
            _ => write!(st.out, "{}={}", idx.info().name, v)?,
        }
    }
    if !info.indices.is_empty() {
        st.out.write_str(")")?;
    }
    print_intrinsic_var_comment(sh, st, i)
}

/// The `  // <name>` after an IO or uniform intrinsic (nir_print.c:
/// 1871-1918): the name `nir_lower_io` gave it, else the first variable of
/// its mode that it reads or writes.
fn print_intrinsic_var_comment(sh: &Shader, st: &mut State, i: InstrId) -> R {
    let Kind::Intrinsic { op, name: named, .. } = sh.instr(i).kind else { return Ok(()) };
    let name = op.info().name;
    let var_mode = match name {
        "load_uniform" => mode::UNIFORM,
        "load_input" | "load_per_primitive_input" | "load_interpolated_input" | "load_per_vertex_input" => {
            mode::SHADER_IN
        }
        "load_output" | "store_output" | "store_per_vertex_output" | "store_per_view_output" => mode::SHADER_OUT,
        _ => return Ok(()),
    };
    if !named.is_none() {
        write!(st.out, "  // {}", sh.var(named).name)?;
        return Ok(());
    }
    for v in 0..sh.num_vars() {
        let var = sh.var(super::VarId(v));
        if var.mode != var_mode || var.name.is_empty() {
            continue;
        }
        let matched = if name == "load_uniform" {
            Some(var.driver_location as i32) == sh.index(i, NirIndex::Base)
        } else {
            let io = sh.io_semantics(i).unwrap_or_default();
            let comp = sh.index(i, NirIndex::Component).unwrap_or(0) as u32;
            var.location == io.location as i32
                && comp >= var.location_frac as u32
                && comp < var.location_frac as u32 + var.ty.components()
        };
        if matched {
            write!(st.out, "  // {}", var.name)?;
            break;
        }
    }
    Ok(())
}

// ---- derefs ----

/// `glsl_get_type_name` of the types [`Type`] holds: the element's name,
/// then `[n]` of an array, `[]` of an unsized one (`make_array_type`,
/// glsl_types.c:531-535).
fn print_type_name(sh: &Shader, st: &mut State, t: Type) -> R {
    print_element_type_name(sh, st, t)?;
    if t.unsized_array {
        st.out.write_str("[]")?;
    } else if t.array != 0 {
        write!(st.out, "[{}]", t.array)?;
    }
    Ok(())
}

/// `glsl_get_type_name` of `glsl_without_array`.
fn print_element_type_name(sh: &Shader, st: &mut State, t: Type) -> R {
    let (scalar, prefix) = match t.base {
        BaseType::Float => ("float", ""),
        BaseType::Float16 => ("float16_t", "f16"),
        BaseType::Int16 => ("int16_t", "i16"),
        BaseType::Uint16 => ("uint16_t", "u16"),
        BaseType::Int => ("int", "i"),
        BaseType::Uint => ("uint", "u"),
        BaseType::Bool => ("bool", "b"),
        BaseType::Struct(s) => return st.out.write_str(sh.struct_name(s)).map_err(Into::into),
        BaseType::Sampler(s) => {
            let dim = SamplerType::dim_name(s.dim).ok_or(PrintError::Unsupported("a sampler dimension"))?;
            let prefix = match s.sampled {
                SampledType::Float => "",
                SampledType::Int => "i",
                SampledType::Uint => "u",
            };
            write!(st.out, "{}sampler{}", prefix, dim)?;
            if s.array {
                st.out.write_str("Array")?;
            }
            if s.shadow {
                st.out.write_str("Shadow")?;
            }
            return Ok(());
        }
    };
    if t.cols > 1 {
        let p = if t.base == BaseType::Float16 { "f16" } else { "" };
        if t.cols == t.vec {
            write!(st.out, "{}mat{}", p, t.cols)?;
        } else {
            write!(st.out, "{}mat{}x{}", p, t.cols, t.vec)?;
        }
    } else if t.vec == 1 {
        st.out.write_str(scalar)?;
    } else {
        write!(st.out, "{}vec{}", prefix, t.vec)?;
    }
    Ok(())
}

/// `print_deref_instr` (nir_print.c:1149-1213) for variable, array,
/// array wildcard and structure member derefs (the forms ES 2 takes).
fn print_deref(sh: &Shader, st: &mut State, i: InstrId) -> R {
    let Kind::Deref(dr) = sh.instr(i).kind else { return Ok(()) };
    print_def(sh, st, sh.instr(i).def)?;
    match dr.deref_type {
        DerefType::Var => st.out.write_str(" = deref_var &")?,
        DerefType::Array | DerefType::ArrayWildcard => st.out.write_str(" = deref_array &")?,
        DerefType::Struct(_) => st.out.write_str(" = deref_struct &")?,
        _ => return Err(PrintError::Unsupported("a deref other than of a variable, an array element or a member")),
    }
    print_deref_link(sh, st, i, false)?;
    st.out.write_str(" (")?;
    let mut modes = dr.modes;
    while modes != 0 {
        let m = modes.trailing_zeros();
        modes &= modes - 1;
        write!(st.out, "{}{}", mode_str(m), if modes != 0 { "|" } else { "" })?;
    }
    let var = sh.var(dr.var);
    st.out.write_str(["", " highp", " mediump", " lowp"][var.precision as usize & 3])?;
    st.out.write_str(" ")?;
    print_type_name(sh, st, dr.ty)?;
    st.out.write_str(")")?;
    if dr.deref_type != DerefType::Var {
        st.out.write_str("  // &")?;
        print_deref_link(sh, st, i, true)?;
    }
    Ok(())
}

/// `print_deref_link` (nir_print.c:1067-1147) for variable, array, array
/// wildcard and structure member derefs.
fn print_deref_link(sh: &Shader, st: &mut State, i: InstrId, whole_chain: bool) -> R {
    let Kind::Deref(dr) = sh.instr(i).kind else { return Ok(()) };
    if dr.deref_type == DerefType::Var {
        return print_var_name(sh, st, dr.var);
    }
    let parent = sh.instr_src(i, 0);
    /* A deref's parent is a deref, never a cast here: the parent is a
     * pointer only when the chain is not printed whole. A member is
     * written `->` of a pointer, `.` else, with no `(*...)`. */
    let is_parent_pointer = !whole_chain;
    let need_deref = is_parent_pointer && !matches!(dr.deref_type, DerefType::Struct(_));
    if need_deref {
        st.out.write_str("(*")?;
    }
    if whole_chain {
        print_deref_link(sh, st, sh.def_instr(sh.src_def(parent)), true)?;
    } else {
        print_src(sh, st, parent, AluType::INVALID)?;
    }
    if need_deref {
        st.out.write_str(")")?;
    }
    if dr.deref_type == DerefType::ArrayWildcard {
        return st.out.write_str("[*]").map_err(Into::into);
    }
    if let DerefType::Struct(index) = dr.deref_type {
        let pdr = sh.instr(sh.def_instr(sh.src_def(parent))).kind;
        let Kind::Deref(super::Deref { ty: Type { base: BaseType::Struct(s), .. }, .. }) = pdr else {
            return Err(PrintError::Unsupported("a member deref of other than a structure"));
        };
        let (name, _) = sh.struct_field(s, index).ok_or(PrintError::Unsupported("a member the structure has not"))?;
        write!(st.out, "{}{}", if is_parent_pointer { "->" } else { "." }, name)?;
        return Ok(());
    }
    let index = sh.instr_src(i, 1);
    let idx_def = sh.src_def(index);
    if let Kind::LoadConst { .. } = sh.instr(sh.def_instr(idx_def)).kind {
        let v = sh.const_values(sh.def_instr(idx_def))[0];
        write!(st.out, "[{}]", sext(v, sh.def(idx_def).bits))?;
    } else {
        st.out.write_str("[")?;
        print_src(sh, st, index, AluType::INVALID)?;
        st.out.write_str("]")?;
    }
    Ok(())
}

// ---- variable declarations and names ----

/// The variables in the order `nir_print_shader` declares them
/// (nir_print.c:3134-3155, then `print_function_impl` :2653-2656): the
/// shader's by mode bit, inputs and outputs by location and then
/// `location_frac` (the last variable of a slot wins, as `vars[]` is
/// overwritten), the others in list order; then the function temporaries.
/// `f` returns true to stop; the result is whether it did.
fn for_each_declared_var(sh: &Shader, f: &mut dyn FnMut(VarId) -> bool) -> bool {
    let n = sh.num_vars();
    for bit in 0..32u32 {
        let m = 1u32 << bit;
        if m == mode::FUNCTION_TEMP {
            continue;
        }
        if m == mode::SHADER_IN || m == mode::SHADER_OUT {
            for loc in 0..128 {
                for frac in 0..4u8 {
                    let last = (0..n).rev().map(VarId).find(|&v| {
                        let var = sh.var(v);
                        var.mode == m && var.location == loc && var.location_frac == frac
                    });
                    if let Some(v) = last {
                        if f(v) {
                            return true;
                        }
                    }
                }
            }
        } else {
            for v in (0..n).map(VarId) {
                if sh.var(v).mode == m && f(v) {
                    return true;
                }
            }
        }
    }
    for v in (0..n).map(VarId) {
        if sh.var(v).mode == mode::FUNCTION_TEMP && f(v) {
            return true;
        }
    }
    false
}

/// `get_var_name` (nir_print.c:552-595) as the declarations leave it: in
/// declaration order, a name already taken (or an empty one) becomes
/// `<name>#<n>` with `n` counting such renames from 0. Mesa's set of taken
/// names also holds the type names printed before; a GLSL ES variable
/// cannot be named like a type (they are keywords) and the passes name
/// theirs otherwise, so the types are not tracked. Each variable's suffix
/// is [`NO_SUFFIX`], the rename's number, or [`NOT_DECLARED`].
fn var_suffixes<'t>(sh: &Shader<'_, 't>) -> Result<&'t [u32], PrintError> {
    let n = sh.num_vars() as usize;
    let suffix = sh.arena.alloc_filled::<u32>(n, NOT_DECLARED).map_err(|_| PrintError::OutOfScratch)?;
    let named = sh.arena.alloc_filled::<VarId>(n, VarId::NONE).map_err(|_| PrintError::OutOfScratch)?;
    let mut count = 0usize;
    let mut index = 0u32;
    for_each_declared_var(sh, &mut |v| {
        let name = sh.var(v).name;
        if name.is_empty() || named[..count].iter().any(|&e| sh.var(e).name == name) {
            suffix[v.0 as usize] = index;
            index += 1;
        } else {
            suffix[v.0 as usize] = NO_SUFFIX;
            named[count] = v;
            count += 1;
        }
        false
    });
    Ok(suffix)
}

/// [`var_suffixes`]: printed without a suffix.
const NO_SUFFIX: u32 = u32::MAX;
/// [`var_suffixes`]: not declared.
const NOT_DECLARED: u32 = u32::MAX - 1;

fn print_var_name(sh: &Shader, st: &mut State, target: VarId) -> R {
    let name = sh.var(target).name;
    match st.var_suffix[target.0 as usize] {
        NOT_DECLARED => {
            /* Not declared (an output without a location): Mesa names it
             * at its first deref. Its own name when no declared variable
             * has it. */
            let taken =
                (0..sh.num_vars()).any(|w| st.var_suffix[w as usize] == NO_SUFFIX && sh.var(VarId(w)).name == name);
            if name.is_empty() || taken {
                return Err(PrintError::Unsupported("an undeclared variable whose name is taken"));
            }
            st.out.write_str(name)?;
        }
        NO_SUFFIX => st.out.write_str(name)?,
        n => write!(st.out, "{}#{}", name, n)?,
    }
    Ok(())
}

/// `print_var_decl` (nir_print.c:956-1063) of a function temporary: no
/// mode name, no location; the interpolation and access of a variable a
/// pass makes are NONE and none.
fn print_local_var_decl(sh: &Shader, st: &mut State, v: VarId) -> R {
    let var = sh.var(v);
    st.out.write_str("decl_var  INTERP_MODE_NONE none ")?;
    st.out.write_str(["", "highp ", "mediump ", "lowp "][var.precision as usize & 3])?;
    print_type_name(sh, st, var.ty)?;
    st.out.write_str(" ")?;
    print_var_name(sh, st, v)?;
    st.out.write_str("\n")?;
    Ok(())
}

// ---- nir_gather_types ----

fn set(bits: &mut [u64], i: u32, progress: &mut bool) {
    let (w, b) = (i as usize / 64, i % 64);
    if bits[w] >> b & 1 == 0 {
        bits[w] |= 1 << b;
        *progress = true;
    }
}

/// `set_type`.
fn set_type(idx: u32, t: AluType, ft: &mut [u64], it: &mut [u64], progress: &mut bool) {
    match t.base() {
        AluType::BOOL | AluType::INT | AluType::UINT => set(it, idx, progress),
        AluType::FLOAT => set(ft, idx, progress),
        _ => {}
    }
}

/// `copy_type`: the def's type flows to the source; the source's flows to
/// the def unless the source is a constant or an undef (a sink).
fn copy_type(src: u32, dst: u32, src_is_sink: bool, types: &mut [u64], progress: &mut bool) {
    if bit(types, dst) {
        if !bit(types, src) {
            set(types, src, progress);
        }
    } else if bit(types, src) && !src_is_sink {
        set(types, dst, progress);
    }
}

fn copy_types(sh: &Shader, s: SrcId, d: DefId, ft: &mut [u64], it: &mut [u64], progress: &mut bool) {
    let sd = sh.src_def(s);
    let sink = matches!(sh.instr(sh.def_instr(sd)).kind, Kind::LoadConst { .. } | Kind::Undef);
    let (si, di) = (sh.def(sd).index, sh.def(d).index);
    copy_type(si, di, sink, ft, progress);
    copy_type(si, di, sink, it, progress);
}

fn gather_cf_list(sh: &Shader, l: CfList, ft: &mut [u64], it: &mut [u64], progress: &mut bool) {
    let mut c = l.first;
    while !c.is_none() {
        match sh.cf(c).kind {
            CfKind::Block(b) => gather_block(sh, b, ft, it, progress),
            CfKind::If { then_list, else_list, .. } => {
                gather_cf_list(sh, then_list, ft, it, progress);
                gather_cf_list(sh, else_list, ft, it, progress);
            }
            CfKind::Loop { body, cont, .. } => {
                gather_cf_list(sh, body, ft, it, progress);
                gather_cf_list(sh, cont, ft, it, progress);
            }
        }
        c = sh.cf(c).next;
    }
}

fn gather_block(sh: &Shader, b: BlockId, ft: &mut [u64], it: &mut [u64], progress: &mut bool) {
    for i in sh.block_instrs(b) {
        let ins = sh.instr(i);
        match ins.kind {
            Kind::Alu { op, .. } => {
                let info = op.info();
                match info.name {
                    "mov" | "vec2" | "vec3" | "vec4" | "vec5" | "vec8" | "vec16" => {
                        for s in sh.instr_srcs(i) {
                            copy_types(sh, s, ins.def, ft, it, progress);
                        }
                    }
                    "bcsel" | "b32csel" => {
                        let s0 = sh.def(sh.src_def(sh.instr_src(i, 0))).index;
                        set_type(s0, AluType::BOOL, ft, it, progress);
                        copy_types(sh, sh.instr_src(i, 1), ins.def, ft, it, progress);
                        copy_types(sh, sh.instr_src(i, 2), ins.def, ft, it, progress);
                    }
                    _ => {
                        for (n, s) in sh.instr_srcs(i).enumerate() {
                            let si = sh.def(sh.src_def(s)).index;
                            set_type(si, AluType(info.input_types[n]), ft, it, progress);
                        }
                        set_type(sh.def(ins.def).index, AluType(info.output_type), ft, it, progress);
                    }
                }
            }
            Kind::Intrinsic { op, .. } => {
                let dt = intrinsic_dest_type(sh, i);
                if dt != AluType::INVALID {
                    set_type(sh.def(ins.def).index, dt, ft, it, progress);
                }
                for n in 0..op.info().src_components.len() as u32 {
                    let t = intrinsic_src_type(sh, i, n);
                    if t != AluType::INVALID {
                        let si = sh.def(sh.src_def(sh.instr_src(i, n))).index;
                        set_type(si, t, ft, it, progress);
                    }
                }
            }
            Kind::Phi => {
                for s in sh.instr_srcs(i) {
                    copy_types(sh, s, ins.def, ft, it, progress);
                }
            }
            Kind::Tex(n) => {
                let tex = sh.tex(n);
                for s in sh.instr_srcs(i) {
                    let si = sh.def(sh.src_def(s)).index;
                    set_type(si, tex_src_type(tex.op, sh.src(s).tex_src_type), ft, it, progress);
                }
                set_type(sh.def(ins.def).index, tex.dest_type, ft, it, progress);
            }
            _ => {}
        }
    }
}

/// `nir_gather_types` (nir_gather_types.c:84-180), to a fixed point.
fn gather_types(sh: &Shader, ft: &mut [u64], it: &mut [u64]) {
    loop {
        let mut progress = false;
        gather_cf_list(sh, sh.imp.body, ft, it, &mut progress);
        if !progress {
            break;
        }
    }
}
