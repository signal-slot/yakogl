// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020, 2026 Collabora Ltd.
// SPDX-FileCopyrightText: 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c (bi_preload,
//    bi_coverage, bi_vertex_id, bi_instance_id, bi_emit_jump, bi_extract, bi_cache_collect,
//    bi_emit_split_i32, bi_emit_cached_split_i32, bi_emit_cached_split, bi_split_def,
//    bi_emit_collect_to, bi_collect_v2i32_to, bi_collect_v3i32_to, bi_f32_to_f16_to,
//    bi_varying_src0_for_barycentric, bi_interp_for_intrinsic, bi_reg_fmt_for_nir,
//    bi_is_intr_immediate, bi_is_imm_desc_handle, bi_copy_component, bi_emit_load_attr,
//    bi_emit_lea_attr, bi_emit_load_var, bi_make_vec_to, bi_load_ubo_to,
//    bi_emit_load_blend_input, bi_emit_load_ubo, bi_emit_store_cvt,
//    bi_emit_load_var_special_pan, bi_addr_split, bi_emit_load, bi_emit_store, bi_clper,
//    bi_emit_derivative, bi_emit_intrinsic, bi_emit_load_const, bi_fexp_32,
//    bi_flog2_32, bi_fpow_32, bi_lower_fsincos_32,
//    bi_alu_src_index, bi_swiz_b01, bi_nir_round, bi_translate_cmpf, bi_emit_alu,
//    bi_emit_phi, bi_emit_phi_deferred, bi_emit_phis_deferred, bi_emit_instr, emit_block,
//    emit_if, emit_loop, emit_cf_list and the selection part of bi_compile_variant_nir)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/compiler.h (bi_src_index,
//    bi_def_index, bi_dontcare, bi_preload_reg, bi_block_add_successor)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir.h (struct pan_bi_tex_flags)
// Upstream-Copyright: Copyright (C) 2020, 2026 Collabora Ltd., Copyright (C) 2022 Alyssa
//    Rosenzweig and Copyright (C) 2025 Arm Ltd. (bifrost_compile.c)
// Upstream-Copyright: Copyright (C) 2020 Collabora Ltd. (compiler.h)
// Upstream-Copyright: Copyright (C) 2025 Collabora Ltd. (pan_nir.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Bifrost's instruction selection (arch 7, the Mali-G31): the shader NIR
//! as the arch-7 pipeline leaves it to Mesa's BIR before its first pass
//! (yakogl-mali-bi-ir), as `bi_compile_variant_nir` makes it
//! (bifrost_compile.c:4417-4436): the blocks and defs numbered,
//! `emit_cf_list` of the body (`emit_block`, `emit_if`, `emit_loop`,
//! :3672-3801), `bi_emit_phis_deferred` and the blocks numbered in layout
//! order. The passes after it are yakogl-mali-bi-ir's `early` module
//! (`early::optimize`).
//!
//! The selection writes into a [`Ctx`] of those passes: its program, its
//! next free SSA value (`ctx->ssa_alloc`, the NIR's defs first, then each
//! `bi_temp`) and the facts the passes read (the UBOs the driver lets the
//! compiler push, the FAU layout a vertex shader's position variant left).
//!
//! Instructions are appended to the block being emitted, as a builder at
//! `bi_after_block` appends; a preloaded register's move goes to the start
//! of the first block, each one ahead of the ones before (`bi_preload`,
//! :35-49). Where Mesa passes two calls that allocate values or preload
//! registers as arguments of one call (`bi_collect_v3i32_to` of the two
//! position pointer registers, :577-580), the reference build (GCC) runs
//! them right to left, which the prints show (the high pointer word is
//! the lower value); the selection here does the same and says so where
//! it does.
//!
//! A NIR block's BIR block is its `nir_index_blocks` index: Mesa lays the
//! blocks out in the order `emit_block` meets them, which is program order,
//! and each block `emit_if` and `emit_loop` make ahead (`after_block`,
//! `continue_block`, `break_block`) is taken by the NIR block that comes
//! next, so the two numberings agree.
//!
//! Refused by name ([`PassError::Refused`]): what Mesa selects only on
//! Valhall (`nir_instr_type_tex`, the `_buf` varyings, `lea_buf_pan`), the
//! ALU opcodes whose selection is a lowering of several instructions here
//! not transcribed (a 64-bit `iadd`), the
//! intrinsics not in [`emit_intrinsic`]'s list, a continue construct, an
//! undef and a 1-bit value.

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec::Vec;

use yakogl_mali_bi_ir as bi;

use bi::early::build::new;
use bi::early::{byte, half, imm_u16, imm_u8, opt, set_md, Ctx, FauLayout, NULL};
use bi::{fau, modifier, pass, Index, IndexType, Instr, Swizzle};

use super::{
    alu_type, BlockId, CfId, CfKind, CfList, DefId, InstrId, JumpKind, Kind, NirIndex, NirIntrinsic, NirOp, PassError,
    Shader, SrcId, Stage,
};

type R<T> = Result<T, PassError>;

const PASS: &str = "bi_emit_instr (Bifrost)";

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// `enum bi_idvs_mode`: which variant of a vertex shader is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idvs {
    None,
    Position,
    Varying,
}

/// What the selection takes besides the NIR.
#[derive(Clone, Debug)]
pub struct Options {
    /// `inputs->gpu_id` (the Mali-G31: 0x7093_0000).
    pub gpu_id: u32,
    pub idvs: Idvs,
    /// A fragment shader's `info.outputs_written` (`blend_pan` copies its
    /// colour when a target past the first is written, :1686-1691).
    pub outputs_written: u64,
    /// `info.fau` as the variant compiled before left it: a vertex
    /// shader's varying variant pushes after its position variant
    /// (`bi_compile_variant_nir` shares `pinfo->fau`, :4351-4352).
    pub fau: FauLayout,
    /// `inputs->is_blend`: a blend shader (pan_blend_cso.c:93-104), whose
    /// only pushable UBO is the sysval block (`fau.pushable_ubos =
    /// BITFIELD_BIT(PAN_UBO_SYSVALS)`).
    pub is_blend: bool,
}

/// `BI_PRELOAD_*` registers below arch 9 (`bi_preload_reg`,
/// compiler.h:1157-1230).
mod preload {
    pub const POS_RESULT_PTR_LO: u32 = 58;
    pub const POS_RESULT_PTR_HI: u32 = 59;
    pub const VERTEX_ID: u32 = 61;
    pub const INSTANCE_ID: u32 = 62;
    pub const CUMULATIVE_COVERAGE: u32 = 60;
    pub const CENTROID_ID: u32 = 61;
    pub const PRIMITIVE_FLAGS: u32 = 58;
    pub const POSITION_XY: u32 = 59;
    /// `BI_PRELOAD_BLEND_SRC0_C0` (`_C1`.. `_C3` follow), `_SRC1_C0`.
    pub const BLEND_SRC0: u32 = 0;
    pub const BLEND_SRC1: u32 = 4;
    pub const BLEND_LINK: u32 = 48;
}

/// `FRAG_RESULT_DEPTH`, `FRAG_RESULT_STENCIL`, `FRAG_RESULT_DATA0`
/// (shader_enums.h).
const FRAG_RESULT_DEPTH: u32 = 0;
const FRAG_RESULT_STENCIL: u32 = 1;
const FRAG_RESULT_DATA0: u8 = 4;

/// The opcode of Mesa's mnemonic.
fn op(name: &str) -> u16 {
    bi::opcode(name).unwrap_or_else(|| panic!("no BIR opcode {name}"))
}

/// Set immediate `name` of `i`.
fn set_imm(i: &mut Instr, name: &str, v: u32) {
    let k = i.info().imm_slot(name).unwrap_or_else(|| panic!("{} has no immediate {name}", i.info().name));
    i.imms[k] = v;
}

/// `nir_alu_type` of an index's value (`nir_intrinsic_dest_type` and
/// `src_type`).
fn alu_ty(v: i32) -> u8 {
    v as u8
}

/// `bi_reg_fmt_for_nir` (:375-394): `None` for a type Mesa refuses.
fn reg_fmt_for_nir(t: u8) -> Option<&'static str> {
    Some(match t {
        x if x == alu_type::FLOAT | 16 => "f16",
        x if x == alu_type::FLOAT | 32 => "f32",
        x if x == alu_type::INT | 16 => "s16",
        x if x == alu_type::UINT | 16 => "u16",
        x if x == alu_type::INT | 32 => "s32",
        x if x == alu_type::UINT | 32 => "u32",
        _ => return None,
    })
}

struct B<'s, 'r, 'a> {
    sh: &'s Shader<'r, 'a>,
    ctx: Ctx,
    /// The block being emitted (`ctx->current_block`).
    cur: usize,
    /// `ctx->allocated_vec`: the words a split or a collect cached, by
    /// SSA value.
    vec: BTreeMap<u32, Vec<Index>>,
    /// `ctx->preloaded`.
    preloaded: [Option<Index>; 64],
    idvs: Idvs,
    outputs_written: u64,
    /// `bi_block::unconditional_jumps`.
    unconditional: Vec<bool>,
    break_block: Option<u32>,
    continue_block: Option<u32>,
}

impl B<'_, '_, '_> {
    fn temp(&mut self) -> Index {
        self.ctx.temp()
    }

    fn push(&mut self, i: Instr) {
        self.ctx.shader.blocks[self.cur].instrs.push(i);
    }

    /// `bi_<op>_to(b, dest, srcs...)`.
    fn emit(&mut self, op: u16, dest: &[Index], src: &[Index]) {
        self.push(new(op, dest, src));
    }

    /// `bi_<op>(b, srcs...)`: a new value.
    fn emit_t(&mut self, op: u16, src: &[Index]) -> Index {
        let t = self.temp();
        self.emit(op, &[t], src);
        t
    }

    /// `bi_preload` (:35-49): a move of register `reg` at the start of the
    /// program, once.
    fn preload(&mut self, reg: u32) -> Index {
        if let Some(i) = self.preloaded[reg as usize] {
            return i;
        }
        let t = self.temp();
        self.ctx.shader.blocks[0].instrs.insert(0, new(op("MOV.i32"), &[t], &[Index::reg(reg)]));
        self.preloaded[reg as usize] = Some(t);
        t
    }

    /// `bi_dontcare` (compiler.h:1962-1969) below arch 9.
    fn dontcare(&self) -> Index {
        Index::passthrough(pass::FAU_HI)
    }

    /// `bi_extract` (:120-137).
    fn extract(&self, vec: Index, channel: usize) -> R<Index> {
        if vec.ty == IndexType::Normal {
            if let Some(w) = self.vec.get(&vec.value) {
                return w.get(channel).copied().map_or(refuse("a word past a cached vector's"), Ok);
            }
        }
        if channel == 0 {
            Ok(vec)
        } else {
            refuse("a word of a vector with no cached split or collect")
        }
    }

    /// `bi_cache_collect` (:139-148).
    fn cache_collect(&mut self, dst: Index, words: &[Index]) {
        if dst.ty == IndexType::Normal {
            self.vec.insert(dst.value, words.to_vec());
        }
    }

    /// `bi_emit_split_i32` (:156-174).
    fn split_i32(&mut self, vec: Index, n: usize) -> Vec<Index> {
        let dests: Vec<Index> = (0..n).map(|_| self.temp()).collect();
        if n == 1 {
            self.emit(op("MOV.i32"), &dests, &[vec]);
        } else {
            self.emit(op("SPLIT.i32"), &dests, &[vec]);
        }
        dests
    }

    /// `bi_emit_cached_split_i32` (:176-182).
    fn cached_split_i32(&mut self, vec: Index, n: usize) {
        let d = self.split_i32(vec, n);
        self.cache_collect(vec, &d);
    }

    /// `bi_emit_cached_split` (:188-192).
    fn cached_split(&mut self, vec: Index, bits: u32) {
        self.cached_split_i32(vec, bits.div_ceil(32) as usize);
    }

    /// `bi_split_def` (:194-199).
    fn split_def(&mut self, d: DefId) {
        let def = self.sh.def(d);
        let bits = u32::from(def.bits) * u32::from(def.comps);
        self.cached_split(def_index(self.sh, d), bits);
    }

    /// `bi_emit_collect_to` (:201-215).
    fn collect_to(&mut self, dst: Index, chan: &[Index]) {
        if chan.len() == 1 {
            self.emit(op("MOV.i32"), &[dst], chan);
            return;
        }
        self.emit(op("COLLECT.i32"), &[dst], chan);
        self.cache_collect(dst, chan);
    }

    /// `bi_make_vec_to` (:813-867).
    fn make_vec_to(&mut self, dst: Index, src: &[Index], channel: &[u32], bitsize: u32) -> R<()> {
        let count = src.len();
        let mut srcs = Vec::new();
        match bitsize {
            64 => {
                for i in 0..count {
                    srcs.push(self.extract(src[i], channel[i] as usize * 2)?);
                    srcs.push(self.extract(src[i], channel[i] as usize * 2 + 1)?);
                }
            }
            32 => {
                for i in 0..count {
                    srcs.push(self.extract(src[i], channel[i] as usize)?);
                }
            }
            16 => {
                let mut h = Vec::new();
                for i in 0..count {
                    h.push(half(self.extract(src[i], (channel[i] >> 1) as usize)?, channel[i] & 1 != 0));
                }
                while h.len() % 2 != 0 {
                    h.push(imm_u16(0));
                }
                for k in (0..count).step_by(2) {
                    let t = self.emit_t(op("MKVEC.v2i16"), &[h[k], h[k + 1]]);
                    srcs.push(t);
                }
            }
            8 => {
                let mut b8 = Vec::new();
                for i in 0..count {
                    b8.push(byte(self.extract(src[i], (channel[i] >> 2) as usize)?, (channel[i] & 3) as usize));
                }
                while b8.len() % 4 != 0 {
                    b8.push(imm_u8(0));
                }
                for k in (0..count).step_by(4) {
                    let t = self.emit_t(op("MKVEC.v4i8"), &[b8[k], b8[k + 1], b8[k + 2], b8[k + 3]]);
                    srcs.push(t);
                }
            }
            _ => return refuse("a vector of 1-bit components"),
        }
        self.collect_to(dst, &srcs);
        Ok(())
    }

    fn add_successor(&mut self, block: usize, succ: u32) {
        add_successor(&mut self.ctx.shader.blocks, &self.unconditional, block, succ);
    }
}

/// `bi_block_add_successor` (compiler.h): no edge out of a block that
/// ends in an unconditional jump, none twice, the first free slot.
fn add_successor(blocks: &mut [bi::Block], unconditional: &[bool], block: usize, succ: u32) {
    if unconditional[block] {
        return;
    }
    for k in 0..2 {
        match blocks[block].successors[k] {
            Some(s) if s == succ => return,
            Some(_) => continue,
            None => {
                blocks[block].successors[k] = Some(succ);
                blocks[succ as usize].predecessors.push(block as u32);
                return;
            }
        }
    }
    panic!("bi_block_add_successor: too many successors");
}

/// `bi_def_index` (compiler.h:1421-1424).
fn def_index(sh: &Shader, d: DefId) -> Index {
    Index::ssa(sh.def(d).index)
}

/// The `load_const` that defines `s`'s def, if any (`nir_src_is_const`).
fn src_const(sh: &Shader, s: SrcId) -> Option<InstrId> {
    let i = sh.def_instr(sh.src_def(s));
    matches!(sh.instr(i).kind, Kind::LoadConst { .. }).then_some(i)
}

/// `nir_src_comp_as_uint`.
fn comp_as_uint(sh: &Shader, s: SrcId, c: usize) -> Option<u64> {
    let bits = u32::from(sh.def(sh.src_def(s)).bits);
    let v = *sh.const_values(src_const(sh, s)?).get(c)?;
    Some(if bits >= 64 { v } else { v & ((1u64 << bits) - 1) })
}

/// `bi_src_index` (compiler.h:1430-1445).
fn src_index(sh: &Shader, s: SrcId) -> Index {
    let d = sh.def(sh.src_def(s));
    if src_const(sh, s).is_some() {
        let (bits, comps) = (u32::from(d.bits), u32::from(d.comps));
        if bits * comps <= 32 {
            let mut imm = 0u32;
            for c in 0..comps {
                imm |= (comp_as_uint(sh, s, c as usize).unwrap_or(0) as u32) << (c * bits);
            }
            return Index::imm(imm);
        }
    }
    def_index(sh, sh.src_def(s))
}

/// `nir_src_is_zero`.
fn src_is_zero(sh: &Shader, s: SrcId) -> bool {
    let comps = usize::from(sh.def(sh.src_def(s)).comps);
    src_const(sh, s).is_some() && (0..comps).all(|c| comp_as_uint(sh, s, c) == Some(0))
}

/// Typed opcode names (the generated builder's dispatch on the bit size,
/// bi_builder.h.py).
fn fsized(base: &str, sz: u8) -> R<u16> {
    match sz {
        32 => Ok(op(&format!("{base}.f32"))),
        16 => Ok(op(&format!("{base}.v2f16"))),
        _ => refuse("a float ALU op of 8 or 64 bits"),
    }
}

fn isized(base: &str, sz: u8) -> R<u16> {
    match sz {
        32 => Ok(op(&format!("{base}.i32"))),
        16 => Ok(op(&format!("{base}.v2i16"))),
        8 => Ok(op(&format!("{base}.v4i8"))),
        _ => refuse("an integer ALU op of 64 bits"),
    }
}

/// The signed or unsigned form (`IADD`, `ISUB`, `HADD`, `IABS`, `CLZ`).
fn signed_sized(base: &str, signed: bool, sz: u8) -> R<u16> {
    let s = if signed { 's' } else { 'u' };
    match sz {
        32 => Ok(op(&format!("{base}.{s}32"))),
        16 => Ok(op(&format!("{base}.v2{s}16"))),
        8 => Ok(op(&format!("{base}.v4{s}8"))),
        _ => refuse("an integer ALU op of 64 bits"),
    }
}

/// `bi_icmp_to` and `bi_csel_to`'s dispatch (bi_builder.h): an
/// equality compares bits, an order compares signed, unsigned or float
/// values.
fn cmp_sized(base: &str, ty: u8, sz: u8, cmpf: &str) -> R<u16> {
    let eq = matches!(cmpf, "eq" | "ne");
    let t = if ty == alu_type::FLOAT {
        'f'
    } else if eq {
        'i'
    } else if ty == alu_type::INT {
        's'
    } else {
        'u'
    };
    match sz {
        32 => Ok(op(&format!("{base}.{t}32"))),
        16 => Ok(op(&format!("{base}.v2{t}16"))),
        8 if t != 'f' => Ok(op(&format!("{base}.v4{t}8"))),
        _ => refuse("a compare of 8 or 64 bits"),
    }
}

fn md(i: Instr, mods: &[(u8, &str)]) -> Instr {
    bi::early::build::with(i, mods)
}

/// The selection of a vertex variant or a fragment shader.
pub fn select(sh: &mut Shader, opts: &Options) -> R<Ctx> {
    sh.index_blocks();
    sh.index_ssa_defs();
    let nblocks = sh.block(sh.imp.end_block).index as usize;
    let stage = match sh.stage {
        Stage::Vertex => bi::Stage::Vertex,
        Stage::Fragment => bi::Stage::Fragment,
    };
    let mut blocks = Vec::with_capacity(nblocks);
    for k in 0..nblocks {
        blocks.push(bi::Block { index: k as u32, ..bi::Block::default() });
    }
    /* the shader NIR holds no float controls: a GL shader's
     * float_controls_execution_mode is FLOAT_CONTROLS_DEFAULT_FLOAT_CONTROL_MODE
     * (0), which asks no flush-to-zero mode of a clause */
    let shader = bi::Shader {
        blocks,
        gpu_id: opts.gpu_id,
        stage,
        is_blend: opts.is_blend,
        ssa_alloc: sh.imp.ssa_alloc,
        float_controls: 0,
    };
    let ctx = Ctx {
        shader,
        /* gallium: the default UBO and, with sysvals, the sysval UBO
         * (pan_shader.c:200-205); a load of block 1 is there only with
         * sysvals, and a fragment shader has them (bi_pick_blend_constants
         * asserts it); a blend shader's only the sysval UBO
         * (pan_blend_cso.c:100) */
        pushable_ubos: if opts.is_blend { 0b10 } else { 0b11 },
        fau: opts.fau.clone(),
        ubo_mask: !0,
        ..Ctx::default()
    };
    let sh: &Shader = sh;
    let mut b = B {
        sh,
        ctx,
        cur: 0,
        vec: BTreeMap::new(),
        preloaded: [None; 64],
        idvs: opts.idvs,
        outputs_written: opts.outputs_written,
        unconditional: alloc::vec![false; nblocks],
        break_block: None,
        continue_block: None,
    };
    emit_cf_list(&mut b, sh.imp.body)?;
    emit_phis_deferred(&mut b)?;
    /* `ctx->nir->info.num_ubos` sizes bi_opt_push_ubo's table of blocks
     * (num_ubos + 1, bi_opt_push_ubo.c:54); any count above the highest
     * block read gives the same push, the table's other entries empty */
    let mut highest = 1;
    for blk in &b.ctx.shader.blocks {
        for i in &blk.instrs {
            if i.info().message == bi::MessageType::Load && i.src.len() > 1 && i.src[1].ty == IndexType::Constant {
                highest = highest.max(i.src[1].value & 0xFF_FFFF);
            }
        }
    }
    b.ctx.num_ubos = highest + 1;
    Ok(b.ctx)
}

fn bir_block(sh: &Shader, blk: BlockId) -> u32 {
    sh.block(blk).index
}

/// `emit_cf_list` (:3771-3801).
fn emit_cf_list(b: &mut B, l: CfList) -> R<()> {
    let sh = b.sh;
    let mut c = l.first;
    while !c.is_none() {
        match sh.cf(c).kind {
            CfKind::Block(blk) => emit_block(b, blk)?,
            CfKind::If { .. } => emit_if(b, c)?,
            CfKind::Loop { .. } => emit_loop(b, c)?,
        }
        c = sh.cf(c).next;
    }
    Ok(())
}

/// The BIR block of the NIR block after the `if` or loop `c`.
fn block_after(sh: &Shader, c: CfId) -> R<u32> {
    match sh.cf(sh.cf(c).next).kind {
        CfKind::Block(blk) => Ok(bir_block(sh, blk)),
        _ => refuse("a control-flow node not followed by a block"),
    }
}

/// `emit_block` (:3671-3694).
fn emit_block(b: &mut B, blk: BlockId) -> R<()> {
    b.cur = bir_block(b.sh, blk) as usize;
    let sh = b.sh;
    let mut at = sh.block_first_instr(blk);
    while !at.is_none() {
        let i = at;
        at = sh.instr_next(i);
        emit_instr(b, i)?;
    }
    Ok(())
}

/// `emit_if` (:3696-3735).
fn emit_if(b: &mut B, c: CfId) -> R<()> {
    let sh = b.sh;
    let CfKind::If { cond, then_list, else_list, .. } = sh.cf(c).kind else { unreachable!() };
    let before = b.cur;
    let ib = sh.if_blocks(c);
    let (then_block, else_block) = (bir_block(sh, ib.first_then), bir_block(sh, ib.first_else));
    let mut br = md(
        new(op("BRANCHZ.i16"), &[], &[half(src_index(sh, cond), false), bi::early::zero()]),
        &[(modifier::CMPF, "eq")],
    );
    br.branch_target = Some(else_block);
    b.push(br);
    emit_cf_list(b, then_list)?;
    let end_then = b.cur;
    emit_cf_list(b, else_list)?;
    let end_else = b.cur;
    let after = block_after(sh, c)?;
    let mut exit = new(op("JUMP"), &[], &[bi::early::zero()]);
    exit.branch_target = Some(after);
    b.ctx.shader.blocks[end_then].instrs.push(exit);
    b.add_successor(end_then, after);
    b.add_successor(end_else, after);
    b.add_successor(before, else_block);
    b.add_successor(before, then_block);
    Ok(())
}

/// `emit_loop` (:3737-3769).
fn emit_loop(b: &mut B, c: CfId) -> R<()> {
    let sh = b.sh;
    let CfKind::Loop { body, cont, .. } = sh.cf(c).kind else { unreachable!() };
    if !cont.first.is_none() {
        return refuse("a loop with a continue construct");
    }
    let start = b.cur;
    let saved = (b.break_block, b.continue_block);
    let header = bir_block(sh, sh.cf_tree_first(c));
    b.continue_block = Some(header);
    b.break_block = Some(block_after(sh, c)?);
    b.ctx.shader.blocks[header as usize].loop_header = true;
    emit_cf_list(b, body)?;
    let mut j = new(op("JUMP"), &[], &[bi::early::zero()]);
    j.branch_target = Some(header);
    b.push(j);
    b.add_successor(start, header);
    let cur = b.cur;
    b.add_successor(cur, header);
    (b.break_block, b.continue_block) = saved;
    Ok(())
}

/// `bi_emit_jump` (:84-102).
fn emit_jump(b: &mut B, kind: JumpKind) -> R<()> {
    let target = match kind {
        JumpKind::Break => b.break_block,
        JumpKind::Continue => b.continue_block,
        _ => return refuse("a jump other than a break or a continue"),
    };
    let Some(target) = target else { return refuse("a break or continue outside a loop") };
    let mut j = new(op("JUMP"), &[], &[bi::early::zero()]);
    j.branch_target = Some(target);
    b.push(j);
    let cur = b.cur;
    b.add_successor(cur, target);
    b.unconditional[cur] = true;
    Ok(())
}

/// `bi_emit_instr` (:3625-3657).
fn emit_instr(b: &mut B, i: InstrId) -> R<()> {
    match b.sh.instr(i).kind {
        Kind::LoadConst { .. } => emit_load_const(b, i),
        Kind::Intrinsic { op, num_components, .. } => emit_intrinsic(b, i, op, num_components),
        Kind::Alu { op, .. } => emit_alu(b, i, op),
        Kind::Tex(_) => refuse("a texture instruction (Valhall's bi_emit_tex_valhall)"),
        Kind::Jump { kind, .. } => emit_jump(b, kind),
        Kind::Phi => emit_phi(b, i),
        Kind::Undef => refuse("an undef"),
        Kind::Deref(_) => refuse("a deref"),
    }
}

/// `bi_emit_phi` (:3576-3584): the sources wait for
/// [`emit_phis_deferred`].
fn emit_phi(b: &mut B, i: InstrId) -> R<()> {
    let n = b.sh.instr_num_srcs(i) as usize;
    let dst = def_index(b.sh, b.sh.instr(i).def);
    b.emit(op("PHI"), &[dst], &alloc::vec![NULL; n]);
    Ok(())
}

/// `bi_emit_phis_deferred` (:3595-3623).
fn emit_phis_deferred(b: &mut B) -> R<()> {
    let sh = b.sh;
    let mut blk = sh.start_block();
    while !blk.is_none() {
        let block = bir_block(sh, blk) as usize;
        for i in sh.block_instrs(blk) {
            if !matches!(sh.instr(i).kind, Kind::Phi) {
                continue;
            }
            let d = sh.def(sh.instr(i).def);
            if u32::from(d.bits) * u32::from(d.comps) > 32 {
                return refuse("a phi wider than 32 bits");
            }
            let dst = def_index(sh, sh.instr(i).def);
            let k = b.ctx.shader.blocks[block]
                .instrs
                .iter()
                .position(|x| x.op == op("PHI") && x.dest[0] == dst)
                .expect("the phi emitted");
            for s in sh.instr_srcs(i) {
                let pred = bir_block(sh, sh.src_pred(s));
                let at = bi::early::predecessor_index(&b.ctx.shader, block, pred as usize);
                b.ctx.shader.blocks[block].instrs[k].src[at] = src_index(sh, s);
            }
        }
        blk = sh.block_cf_tree_next(blk);
    }
    Ok(())
}

/// `bi_emit_load_const` (:2226-2258).
fn emit_load_const(b: &mut B, i: InstrId) -> R<()> {
    let sh = b.sh;
    let d = sh.instr(i).def;
    let (sz, comps) = (u32::from(sh.def(d).bits), sh.def(d).comps as usize);
    let values: Vec<u64> = sh.const_values(i).to_vec();
    let mut temp = Vec::new();
    match sz {
        64 => {
            for &v in values.iter().take(comps) {
                temp.push(b.emit_t(op("MOV.i32"), &[Index::imm(v as u32)]));
                temp.push(b.emit_t(op("MOV.i32"), &[Index::imm((v >> 32) as u32)]));
            }
        }
        8 | 16 | 32 => {
            let per_word = (32 / sz) as usize;
            for w in 0..comps.div_ceil(per_word) {
                let mut acc = 0u32;
                for k in 0..per_word {
                    let c = w * per_word + k;
                    if c >= comps {
                        break;
                    }
                    acc |= ((values[c] & ((1u64 << sz) - 1)) as u32) << (k as u32 * sz);
                }
                temp.push(b.emit_t(op("MOV.i32"), &[Index::imm(acc)]));
            }
        }
        _ => return refuse("a 1-bit constant"),
    }
    b.collect_to(def_index(sh, d), &temp);
    Ok(())
}

/// `struct pan_bi_tex_flags` (pan_nir.h:215-221).
struct TexFlags {
    skip: bool,
    explicit_lod: bool,
    sampler_idx: u32,
    texture_idx: u32,
}

fn tex_flags(v: u32) -> TexFlags {
    TexFlags { skip: v & 1 != 0, explicit_lod: v & 2 != 0, sampler_idx: (v >> 16) & 0xFF, texture_idx: v >> 24 }
}

/// `bi_interp_for_intrinsic` (:357-372) of the barycentric intrinsics
/// [`varying_src0`] takes.
fn interp_for_intrinsic(op: NirIntrinsic) -> &'static str {
    match op {
        NirIntrinsic::LoadBarycentricCentroid => "centroid",
        _ => "center",
    }
}

/// `bi_varying_src0_for_barycentric` (:276-355) of the barycentric
/// intrinsics the arch-7 pipeline leaves: at the centroid, the preloaded
/// centroid and sample id (r61).
fn varying_src0(b: &mut B, bary: NirIntrinsic) -> R<Index> {
    match bary {
        NirIntrinsic::LoadBarycentricPixel => Ok(b.dontcare()),
        NirIntrinsic::LoadBarycentricCentroid => Ok(b.preload(preload::CENTROID_ID)),
        _ => refuse("a barycentric other than load_barycentric_pixel or _centroid"),
    }
}

/// The intrinsic that defines source `n` of `i` (`nir_src_as_intrinsic`).
fn src_intrinsic(sh: &Shader, i: InstrId, n: u32) -> Option<NirIntrinsic> {
    match sh.instr(sh.def_instr(sh.src_def(sh.instr_src(i, n)))).kind {
        Kind::Intrinsic { op, .. } => Some(op),
        _ => None,
    }
}

/// `bi_emit_intrinsic` (:1578-2224).
fn emit_intrinsic(b: &mut B, i: InstrId, intr: NirIntrinsic, ncomp: u8) -> R<()> {
    let sh = b.sh;
    let index = |x: NirIndex| sh.index(i, x).unwrap_or(0);
    let dst_def = sh.instr(i).def;
    let srci = |n: u32| src_index(sh, sh.instr_src(i, n));
    match intr {
        /* handled later via load_fs_input */
        NirIntrinsic::LoadBarycentricPixel | NirIntrinsic::LoadBarycentricCentroid => Ok(()),
        NirIntrinsic::LoadInput => {
            if sh.stage != Stage::Vertex {
                return refuse("a load_input outside a vertex shader");
            }
            emit_load_attr(b, i, ncomp)
        }
        NirIntrinsic::LoadVarPan | NirIntrinsic::LoadVarFlatPan => emit_load_var(b, i, intr, ncomp),
        NirIntrinsic::LoadCumulativeCoveragePan => {
            let p = b.preload(preload::CUMULATIVE_COVERAGE);
            b.emit(op("MOV.i32"), &[def_index(sh, dst_def)], &[p]);
            Ok(())
        }
        NirIntrinsic::LoadBlendInputPan => {
            /* bi_emit_load_blend_input (:924-946): the preloaded colour,
             * r0-r3 (r4-r7 for the dual source), two words of fp16 */
            let Some(io) = sh.io_semantics(i) else { return refuse("a load_blend_input_pan without io semantics") };
            let size = alu_ty(index(NirIndex::DestType)) & alu_type::SIZE_MASK;
            if size != 16 && size != 32 {
                return refuse("a load_blend_input_pan other than 16 or 32 bits");
            }
            let base = if io.dual_source_blend_index { preload::BLEND_SRC1 } else { preload::BLEND_SRC0 };
            let srcs: Vec<Index> = (0..4).map(|c| b.preload(base + c)).collect();
            let n = if size == 32 { 4 } else { 2 };
            b.collect_to(def_index(sh, dst_def), &srcs[..n]);
            Ok(())
        }
        NirIntrinsic::BlendReturnPan => {
            /* :1711-1721: below arch 9, a jump to the link register */
            let link = b.preload(preload::BLEND_LINK);
            b.emit(op("JUMP"), &[], &[link]);
            Ok(())
        }
        NirIntrinsic::LoadTilePan => {
            /* bi_emit_ld_tile (:1444-1466) */
            let Some(io) = sh.io_semantics(i) else { return refuse("a load_tile_pan without io semantics") };
            let Some(regfmt) = reg_fmt_for_nir(alu_ty(index(NirIndex::DestType))) else {
                return refuse("a load_tile_pan of a type with no register format");
            };
            if u32::from(io.location) == FRAG_RESULT_DEPTH || u32::from(io.location) == FRAG_RESULT_STENCIL {
                return refuse("a load_tile_pan of depth or stencil");
            }
            let d = sh.def(dst_def);
            let dest = def_index(sh, dst_def);
            let mut ins =
                md(new(op("LD_TILE"), &[dest], &[srci(0), srci(1), srci(2)]), &[(modifier::REGISTER_FORMAT, regfmt)]);
            set_md(&mut ins, modifier::VECSIZE, ncomp - 1);
            b.push(ins);
            b.cached_split(dest, u32::from(d.bits) * u32::from(ncomp));
            Ok(())
        }
        NirIntrinsic::LoadBlendDescriptorPan => {
            let rt = index(NirIndex::Base) as u32;
            b.collect_to(
                def_index(sh, dst_def),
                &[Index::fau(fau::BLEND_0 + rt, false), Index::fau(fau::BLEND_0 + rt, true)],
            );
            Ok(())
        }
        NirIntrinsic::AtestPan => {
            let alpha_bits = sh.def(sh.src_def(sh.instr_src(i, 1))).bits;
            let coverage = srci(0);
            let mut alpha = srci(1);
            if alpha_bits == 16 {
                alpha = half(alpha, false);
            }
            b.emit(op("ATEST"), &[def_index(sh, dst_def)], &[coverage, alpha, Index::fau(fau::ATEST_PARAM, false)]);
            Ok(())
        }
        NirIntrinsic::ZsEmitPan => {
            /* :1647-1656: the planes the flags name (bit FRAG_RESULT_DEPTH,
             * bit FRAG_RESULT_STENCIL), a don't-care for the other */
            let coverage = srci(0);
            let flags = index(NirIndex::Flags) as u32;
            let has_z = flags & (1 << FRAG_RESULT_DEPTH) != 0;
            let has_s = flags & (1 << FRAG_RESULT_STENCIL) != 0;
            let z = if has_z { srci(1) } else { b.dontcare() };
            let s = if has_s { srci(2) } else { b.dontcare() };
            /* bi_zs_emit_to(b, dst, z, s, coverage, has_s, has_z) */
            let mut ins = new(op("ZS_EMIT"), &[def_index(sh, dst_def)], &[z, s, coverage]);
            set_md(&mut ins, modifier::STENCIL, has_s as u8);
            set_md(&mut ins, modifier::Z, has_z as u8);
            b.push(ins);
            Ok(())
        }
        NirIntrinsic::BlendPan => {
            let coverage = srci(0);
            let desc = srci(1);
            let mut rgba = srci(2);
            let t = alu_ty(index(NirIndex::SrcType));
            let size = u32::from(t & alu_type::SIZE_MASK);
            let sr_count = if size <= 16 { 2 } else { 4 };
            /* nir_type_invalid's size is 0 */
            let sr_count_2 = 2;
            let Some(regfmt) = reg_fmt_for_nir(t) else {
                return refuse("a blend_pan of a type with no register format");
            };
            if b.outputs_written >> (FRAG_RESULT_DATA0 + 1) != 0 {
                let srcs = [rgba; 4];
                rgba = b.temp();
                b.make_vec_to(rgba, &srcs, &[0, 1, 2, 3], size)?;
            }
            let Some(io) = sh.io_semantics(i) else { return refuse("a blend_pan without io semantics") };
            let rt = u32::from(io.location - FRAG_RESULT_DATA0);
            let dest = b.temp();
            let d0 = b.extract(desc, 0)?;
            let d1 = b.extract(desc, 1)?;
            let mut ins =
                md(new(op("BLEND"), &[dest], &[rgba, coverage, d0, d1, NULL]), &[(modifier::REGISTER_FORMAT, regfmt)]);
            set_imm(&mut ins, "sr_count", sr_count);
            set_imm(&mut ins, "sr_count_2", sr_count_2);
            ins.blend_target = rt;
            b.push(ins);
            /* info.bifrost->blend[rt].type (:1703) */
            b.ctx.blend_types[rt as usize] = t;
            Ok(())
        }
        NirIntrinsic::LoadUbo => {
            /* bi_emit_load_ubo (:982-995), bi_load_ubo_to (:869-884) */
            let off = sh.instr_src(i, 1);
            let offset = match src_const(sh, off) {
                Some(_) => Index::imm(comp_as_uint(sh, off, 0).unwrap_or(0) as u32),
                None => src_index(sh, off),
            };
            let d = sh.def(dst_def);
            let bits = u32::from(ncomp) * u32::from(d.bits);
            let dest = def_index(sh, dst_def);
            let ins = md(new(op(&format!("LOAD.i{bits}")), &[dest], &[offset, srci(0)]), &[(modifier::SEG, "ubo")]);
            b.push(ins);
            b.cached_split(dest, bits);
            Ok(())
        }
        NirIntrinsic::LoadScratch => {
            /* :1744-1746, bi_emit_load (:1083-1098) with BI_SEG_TL; below
             * arch 9 bi_handle_segment leaves the address alone */
            let (lo, hi) = addr_split(sh, sh.instr_src(i, 0))?;
            let d = sh.def(dst_def);
            let bits = u32::from(ncomp) * u32::from(d.bits);
            let dest = def_index(sh, dst_def);
            b.push(md(new(op(&format!("LOAD.i{bits}")), &[dest], &[lo, hi]), &[(modifier::SEG, "tl")]));
            b.cached_split(dest, bits);
            Ok(())
        }
        NirIntrinsic::StoreScratch => {
            /* :1748-1750, bi_emit_store (:1100-1119) with BI_SEG_TL */
            let value = sh.instr_src(i, 0);
            let vd = sh.def(sh.src_def(value));
            if index(NirIndex::WriteMask) as u32 != (1u32 << vd.comps) - 1 {
                return refuse("a store_scratch whose write mask is not every component (nir_lower_wrmasks)");
            }
            let (lo, hi) = addr_split(sh, sh.instr_src(i, 1))?;
            let bits = u32::from(vd.comps) * u32::from(vd.bits);
            b.push(md(
                new(op(&format!("STORE.i{bits}")), &[], &[src_index(sh, value), lo, hi]),
                &[(modifier::SEG, "tl")],
            ));
            Ok(())
        }
        NirIntrinsic::Texs2dPan => {
            let f = tex_flags(index(NirIndex::Flags) as u32);
            let sz = sh.def(dst_def).bits;
            let o = if sz == 16 { "TEXS_2D.f16" } else { "TEXS_2D.f32" };
            let mut ins = new(op(o), &[def_index(sh, dst_def)], &[srci(0), srci(1)]);
            set_md(&mut ins, modifier::LOD_MODE, f.explicit_lod as u8);
            set_imm(&mut ins, "sampler_index", f.sampler_idx);
            set_imm(&mut ins, "texture_index", f.texture_idx);
            set_md(&mut ins, modifier::SKIP, f.skip as u8);
            b.push(ins);
            b.split_def(dst_def);
            Ok(())
        }
        NirIntrinsic::TexsCubePan => {
            let f = tex_flags(index(NirIndex::Flags) as u32);
            let sz = sh.def(dst_def).bits;
            let o = if sz == 16 { "TEXS_CUBE.f16" } else { "TEXS_CUBE.f32" };
            let mut ins = new(op(o), &[def_index(sh, dst_def)], &[srci(0), srci(1), srci(2)]);
            set_imm(&mut ins, "sampler_index", f.sampler_idx);
            set_imm(&mut ins, "texture_index", f.texture_idx);
            set_md(&mut ins, modifier::SKIP, f.skip as u8);
            b.push(ins);
            b.split_def(dst_def);
            Ok(())
        }
        NirIntrinsic::Texc0Pan | NirIntrinsic::Texc1Pan | NirIntrinsic::Texc2Pan => {
            let cx = srci(0);
            let cy = srci(1);
            let desc = srci(2);
            let f = tex_flags(index(NirIndex::Flags) as u32);
            let mut sr_comps = Vec::new();
            if intr != NirIntrinsic::Texc0Pan {
                let sr0 = srci(3);
                for c in 0..sh.def(sh.src_def(sh.instr_src(i, 3))).comps {
                    sr_comps.push(b.extract(sr0, c as usize)?);
                }
            }
            if intr == NirIntrinsic::Texc2Pan {
                let sr1 = srci(4);
                for c in 0..sh.def(sh.src_def(sh.instr_src(i, 4))).comps {
                    sr_comps.push(b.extract(sr1, c as usize)?);
                }
            }
            let mut sr = NULL;
            if !sr_comps.is_empty() {
                sr = b.temp();
                b.collect_to(sr, &sr_comps);
            }
            let Some(regfmt) = reg_fmt_for_nir(alu_ty(index(NirIndex::DestType))) else {
                return refuse("a texc of a type with no register format");
            };
            let mut ins = new(op("TEXC"), &[def_index(sh, dst_def)], &[sr, cx, cy, desc]);
            set_md(&mut ins, modifier::LOD_MODE, f.explicit_lod as u8);
            set_imm(&mut ins, "sr_count", sr_comps.len() as u32);
            set_imm(&mut ins, "sr_count_2", 0);
            set_md(&mut ins, modifier::REGISTER_FORMAT, opt(modifier::REGISTER_FORMAT, regfmt));
            set_md(&mut ins, modifier::SKIP, f.skip as u8);
            b.push(ins);
            b.split_def(dst_def);
            Ok(())
        }
        NirIntrinsic::StoreGlobalCvtPan => {
            /* bi_emit_store_cvt (:1334-1357) */
            let value = srci(0);
            let addr = srci(1);
            let icd = srci(2);
            let t = alu_ty(index(NirIndex::SrcType));
            let regfmt = if t == 32 {
                "auto"
            } else {
                match reg_fmt_for_nir(t) {
                    Some(r) => r,
                    None => return refuse("a store_global_cvt_pan of a type with no register format"),
                }
            };
            let a0 = b.extract(addr, 0)?;
            let a1 = b.extract(addr, 1)?;
            let mut ins = md(new(op("ST_CVT"), &[], &[value, a0, a1, icd]), &[(modifier::REGISTER_FORMAT, regfmt)]);
            set_md(&mut ins, modifier::VECSIZE, ncomp - 1);
            b.push(ins);
            Ok(())
        }
        NirIntrinsic::LeaAttrPan => emit_lea_attr(b, i),
        NirIntrinsic::DemoteIf => {
            let mut src0 = srci(0);
            if sh.def(sh.src_def(sh.instr_src(i, 0))).bits == 16 {
                src0 = half(src0, false);
            }
            b.emit(op("DISCARD.b32"), &[], &[src0]);
            Ok(())
        }
        NirIntrinsic::Demote => {
            let ins =
                md(new(op("DISCARD.f32"), &[], &[bi::early::zero(), bi::early::zero()]), &[(modifier::CMPF, "eq")]);
            b.push(ins);
            Ok(())
        }
        NirIntrinsic::LoadRawVertexIdPan => {
            let p = b.preload(preload::VERTEX_ID);
            b.emit(op("MOV.i32"), &[def_index(sh, dst_def)], &[p]);
            Ok(())
        }
        NirIntrinsic::LoadInstanceId => {
            let p = b.preload(preload::INSTANCE_ID);
            b.emit(op("MOV.i32"), &[def_index(sh, dst_def)], &[p]);
            Ok(())
        }
        NirIntrinsic::CubefacePan => {
            let x = srci(0);
            let y = srci(1);
            let z = srci(2);
            let max_xyz = b.temp();
            let inf_face = b.temp();
            b.emit(op("CUBEFACE"), &[max_xyz, inf_face], &[x, y, z]);
            b.collect_to(def_index(sh, dst_def), &[max_xyz, inf_face]);
            Ok(())
        }
        NirIntrinsic::CubeSselPan | NirIntrinsic::CubeTselPan => {
            let o = if intr == NirIntrinsic::CubeSselPan { "CUBE_SSEL" } else { "CUBE_TSEL" };
            b.emit(op(o), &[def_index(sh, dst_def)], &[srci(0), srci(1), srci(2)]);
            Ok(())
        }
        NirIntrinsic::LoadPixelCoord => {
            /* :1945-1948: the preloaded i16vec2 */
            let p = b.preload(preload::POSITION_XY);
            b.emit(op("MOV.i32"), &[def_index(sh, dst_def)], &[p]);
            Ok(())
        }
        NirIntrinsic::LoadFrontFace => {
            /* :2017-2028 below arch 11: (primitive_flags & 1) == 0 is front
             * facing */
            let p = b.preload(preload::PRIMITIVE_FLAGS);
            let ins = md(
                new(op("ICMP.i32"), &[def_index(sh, dst_def)], &[p, bi::early::zero()]),
                &[(modifier::CMPF, "eq"), (modifier::RESULT_TYPE, "m1")],
            );
            b.push(ins);
            Ok(())
        }
        NirIntrinsic::LoadVarSpecialPan => {
            /* bi_emit_load_var_special_pan (:1419-1441) */
            let dst = def_index(sh, dst_def);
            let Some(bary) = src_intrinsic(sh, i, 0) else {
                return refuse("a load_var_special_pan without its barycentric");
            };
            let sample = interp_for_intrinsic(bary);
            let src0 = varying_src0(b, bary)?;
            if sh.def(dst_def).bits != 32 {
                return refuse("a load_var_special_pan other than 32-bit");
            }
            let mut ins = md(
                new(op("LD_VAR_SPECIAL"), &[dst], &[src0]),
                &[(modifier::REGISTER_FORMAT, "f32"), (modifier::SAMPLE, sample), (modifier::UPDATE, "clobber")],
            );
            set_md(&mut ins, modifier::VARYING_NAME, index(NirIndex::Flags) as u8);
            set_md(&mut ins, modifier::VECSIZE, ncomp - 1);
            b.push(ins);
            b.cached_split_i32(dst, usize::from(ncomp));
            Ok(())
        }
        /* :2140-2152: ddx and ddy are the fine forms */
        NirIntrinsic::Ddx => emit_derivative(b, i, 1),
        NirIntrinsic::Ddy => emit_derivative(b, i, 2),
        _ => refuse("an intrinsic outside the Bifrost selection's list"),
    }
}

/// `bi_emit_load_attr` (:488-558) of a `load_input`.
fn emit_load_attr(b: &mut B, i: InstrId, ncomp: u8) -> R<()> {
    let sh = b.sh;
    let vertex_id = b.preload(preload::VERTEX_ID);
    let instance_id = b.preload(preload::INSTANCE_ID);
    let t = alu_ty(sh.index(i, NirIndex::DestType).unwrap_or(0));
    let regfmt = match t {
        x if x == alu_type::UINT | 32 || x == alu_type::INT | 32 => "auto",
        x if x == alu_type::FLOAT | 32 => "f32",
        x if x == alu_type::UINT | 16 => "u16",
        x if x == alu_type::INT | 16 => "s16",
        x if x == alu_type::FLOAT | 16 => "f16",
        _ => return refuse("a load_input of an unsupported attribute type"),
    };
    let component = sh.index(i, NirIndex::Component).unwrap_or(0) as u32;
    let base = sh.index(i, NirIndex::Base).unwrap_or(0) as u32;
    let vecsize = u32::from(ncomp) + component - 1;
    let offset = sh.instr_src(i, 0);
    let dst_def = sh.instr(i).def;
    let dest = if component == 0 { def_index(sh, dst_def) } else { b.temp() };
    /* bi_is_imm_desc_handle (:424-448) below arch 9 */
    let imm = src_const(sh, offset).map(|_| base + comp_as_uint(sh, offset, 0).unwrap_or(0) as u32);
    match imm {
        Some(imm_index) if imm_index < 16 => {
            let mut ins =
                md(new(op("LD_ATTR_IMM"), &[dest], &[vertex_id, instance_id]), &[(modifier::REGISTER_FORMAT, regfmt)]);
            set_md(&mut ins, modifier::VECSIZE, vecsize as u8);
            set_imm(&mut ins, "attribute_index", imm_index & 0xFF_FFFF);
            b.push(ins);
        }
        Some(imm_index) => {
            let mut ins = md(
                new(op("LD_ATTR"), &[dest], &[vertex_id, instance_id, Index::imm(imm_index)]),
                &[(modifier::REGISTER_FORMAT, regfmt)],
            );
            set_md(&mut ins, modifier::VECSIZE, vecsize as u8);
            b.push(ins);
        }
        None => return refuse("a load_input at a run-time offset"),
    }
    /* bi_copy_component (:467-486) */
    let bitsize = u32::from(sh.def(dst_def).bits);
    let total = u32::from(ncomp) + component;
    b.cached_split(dest, total * bitsize);
    if component != 0 {
        let srcs = [dest; 3];
        let channels = [component, component + 1, component + 2];
        b.make_vec_to(def_index(sh, dst_def), &srcs[..ncomp as usize], &channels[..ncomp as usize], bitsize)?;
    }
    Ok(())
}

/// `bi_emit_lea_attr` (:560-615).
fn emit_lea_attr(b: &mut B, i: InstrId) -> R<()> {
    let sh = b.sh;
    let src_fmt = alu_ty(sh.index(i, NirIndex::SrcType).unwrap_or(0));
    let desc_set = sh.index(i, NirIndex::DescSet).unwrap_or(0) as u32;
    let dst_def = sh.instr(i).def;
    let s0 = sh.instr_src(i, 0);
    if b.idvs == Idvs::Position && desc_set == 0 && src_is_zero(sh, s0) {
        /* Bifrost position shaders have a fast path */
        let regfmt = u32::from(opt(modifier::REGISTER_FORMAT, "f32"));
        let snap4 = 0x5E;
        let format = (snap4 << 12) | (regfmt << 24);
        /* the arguments of bi_collect_v3i32_to, right to left */
        let hi = b.preload(preload::POS_RESULT_PTR_HI);
        let lo = b.preload(preload::POS_RESULT_PTR_LO);
        b.collect_to(def_index(sh, dst_def), &[lo, hi, Index::imm(format)]);
        return Ok(());
    }
    let vertex_id = src_index(sh, sh.instr_src(i, 1));
    let instance_id = src_index(sh, sh.instr_src(i, 2));
    let regfmt = if src_fmt == 32 {
        "auto"
    } else {
        match reg_fmt_for_nir(src_fmt) {
            Some(r) => r,
            None => return refuse("a lea_attr_pan of a type with no register format"),
        }
    };
    let imm_res = src_const(sh, s0).map(|_| comp_as_uint(sh, s0, 0).unwrap_or(0) as u32);
    let address = def_index(sh, dst_def);
    match imm_res {
        Some(r) if r & 0xFF_FFFF < 0x10 => {
            let mut ins = md(
                new(op("LEA_ATTR_IMM"), &[address], &[vertex_id, instance_id]),
                &[(modifier::REGISTER_FORMAT, regfmt)],
            );
            set_imm(&mut ins, "attribute_index", r & 0xFF_FFFF);
            ins.table = desc_set;
            b.push(ins);
        }
        _ => {
            let res = src_index(sh, s0);
            let mut ins = md(
                new(op("LEA_ATTR"), &[address], &[vertex_id, instance_id, res]),
                &[(modifier::REGISTER_FORMAT, regfmt)],
            );
            ins.table = desc_set;
            b.push(ins);
        }
    }
    b.split_def(dst_def);
    Ok(())
}

/// `bi_emit_load_var` (:645-716).
fn emit_load_var(b: &mut B, i: InstrId, intr: NirIntrinsic, ncomp: u8) -> R<()> {
    let sh = b.sh;
    let flat = intr == NirIntrinsic::LoadVarFlatPan;
    let dest_type = alu_ty(sh.index(i, NirIndex::DestType).unwrap_or(0));
    let sz = dest_type & alu_type::SIZE_MASK;
    let mut sample = "center";
    let mut src0 = NULL;
    let regfmt;
    if flat {
        regfmt = match reg_fmt_for_nir(dest_type) {
            Some(r) => r,
            None => return refuse("a flat varying of a type with no register format"),
        };
    } else {
        let Some(bary) = src_intrinsic(sh, i, 1) else { return refuse("a load_var_pan without its barycentric") };
        sample = interp_for_intrinsic(bary);
        src0 = varying_src0(b, bary)?;
        regfmt = if sz == 16 { "f16" } else { "f32" };
    }
    let vecsize = ncomp - 1;
    let dst_def = sh.instr(i).def;
    let dest = def_index(sh, dst_def);
    let s0 = sh.instr_src(i, 0);
    let imm_res = src_const(sh, s0).map(|_| comp_as_uint(sh, s0, 0).unwrap_or(0) as u32);
    match imm_res {
        Some(r) if r < 20 => {
            let mut ins = if flat {
                md(
                    new(op("LD_VAR_FLAT_IMM"), &[dest], &[]),
                    &[(modifier::FUNCTION, "none"), (modifier::REGISTER_FORMAT, regfmt)],
                )
            } else {
                md(
                    new(op("LD_VAR_IMM"), &[dest], &[src0]),
                    &[(modifier::REGISTER_FORMAT, regfmt), (modifier::SAMPLE, sample), (modifier::UPDATE, "store")],
                )
            };
            set_md(&mut ins, modifier::VECSIZE, vecsize);
            set_imm(&mut ins, "index", r & 0xFF_FFFF);
            b.push(ins);
        }
        _ => {
            let res = src_index(sh, s0);
            let mut ins = if flat {
                md(
                    new(op("LD_VAR_FLAT"), &[dest], &[res]),
                    &[(modifier::FUNCTION, "none"), (modifier::REGISTER_FORMAT, regfmt)],
                )
            } else {
                md(
                    new(op("LD_VAR"), &[dest], &[src0, res]),
                    &[(modifier::REGISTER_FORMAT, regfmt), (modifier::SAMPLE, sample), (modifier::UPDATE, "store")],
                )
            };
            set_md(&mut ins, modifier::VECSIZE, vecsize);
            b.push(ins);
        }
    }
    b.split_def(dst_def);
    Ok(())
}

/// `bi_alu_src_index` (:2260-2354) of source `n` of `i`.
fn alu_src_index(b: &mut B, i: InstrId, n: u32, comps: usize) -> R<Index> {
    let sh = b.sh;
    let s = sh.instr_src(i, n);
    let bitsize = u32::from(sh.def(sh.src_def(s)).bits);
    let swz = sh.src_swizzle(s);
    if !matches!(bitsize, 8 | 16 | 32 | 64) {
        return refuse("a 1-bit ALU source");
    }
    let mut offset = 0;
    for k in 0..comps {
        let new_offset = u32::from(swz[k]) * bitsize / 32;
        if k > 0 && offset != new_offset {
            return refuse("an ALU source whose lanes span two words");
        }
        offset = new_offset;
    }
    let mut idx = b.extract(src_index(sh, s), offset as usize)?;
    if bitsize == 16 {
        let c0 = swz[0] & 1;
        let c1 = if comps > 1 { swz[1] & 1 } else { c0 };
        idx.swizzle = bi::early::swizzle_of(Swizzle::H00 as u8 + c1 + (c0 << 1));
    } else if bitsize == 8 && comps == 1 {
        idx.swizzle = bi::early::swizzle_of(Swizzle::B0000 as u8 + (swz[0] & 3));
    } else if bitsize == 8 {
        let mut swizzle = None;
        if comps == 3 {
            let mut c = [swz[0] & 3, swz[1] & 3, swz[2] & 3, 0];
            for k in 0..4 {
                c[3] = k;
                if let Some(sw) = bi::early::from_byte_channels(c) {
                    swizzle = Some(sw);
                    break;
                }
            }
        } else {
            let c = [0, 1, 2, 3].map(|k| swz[k % comps] & 3);
            swizzle = bi::early::from_byte_channels(c);
        }
        if let Some(sw) = swizzle {
            idx.swizzle = sw;
            return Ok(idx);
        }
        let mut v4 = [imm_u8(0); 4];
        for k in 0..comps {
            v4[k] = idx;
            v4[k].swizzle = bi::early::swizzle_of(Swizzle::B0000 as u8 + swz[k]);
        }
        let mut temp = b.emit_t(op("MKVEC.v4i8"), &v4);
        temp.swizzle = [Swizzle::B0000, Swizzle::B0011, Swizzle::H01, Swizzle::H01][comps - 1];
        return Ok(temp);
    }
    Ok(idx)
}

/// `bi_swiz_b01` (:2356-2365).
fn swiz_b01(idx: Index) -> R<Index> {
    let mut idx = idx;
    idx.swizzle = bi::early::try_compose(Swizzle::B0011, idx.swizzle).map_or(refuse("bi_swiz_b01 of a swizzle"), Ok)?;
    Ok(idx)
}

/// `bi_translate_cmpf` (:2582-2607).
fn translate_cmpf(o: NirOp) -> &'static str {
    match o {
        NirOp::IeqPan | NirOp::FeqPan => "eq",
        NirOp::InePan | NirOp::FneuPan => "ne",
        NirOp::IltPan | NirOp::UltPan | NirOp::FltPan => "lt",
        _ => "ge",
    }
}

/// `bi_emit_alu` (:2620-3459).
fn emit_alu(b: &mut B, i: InstrId, nop: NirOp) -> R<()> {
    let sh = b.sh;
    let d = sh.instr(i).def;
    let mut dst = def_index(sh, d);
    let srcs = nop.info().num_inputs as u32;
    let sz = sh.def(d).bits;
    let comps = sh.def(d).comps as usize;
    let src_sz = if srcs > 0 { sh.def(sh.src_def(sh.instr_src(i, 0))).bits } else { 0 };
    let swizzle = |n: u32| sh.src_swizzle(sh.instr_src(i, n));

    /* Indicate scalarness */
    if sz == 16 && comps == 1 {
        dst.swizzle = Swizzle::H00;
    }
    if sz == 1 {
        return refuse("a 1-bit ALU result");
    }

    match nop {
        NirOp::Mov => {
            let idx = src_index(sh, sh.instr_src(i, 0));
            let ch: Vec<u32> = (0..comps).map(|k| u32::from(swizzle(0)[k])).collect();
            return b.make_vec_to(dst, &alloc::vec![idx; comps], &ch, u32::from(src_sz));
        }
        NirOp::Vec2
        | NirOp::Vec3
        | NirOp::Vec4
        | NirOp::Vec8
        | NirOp::Vec16
        | NirOp::Pack32_2x16Split
        | NirOp::Pack32_4x8Split
        | NirOp::Pack64_2x32Split => {
            let mut us = Vec::new();
            let mut ch = Vec::new();
            for n in 0..srcs {
                us.push(src_index(sh, sh.instr_src(i, n)));
                ch.push(u32::from(swizzle(n)[0]));
            }
            return b.make_vec_to(dst, &us, &ch, u32::from(src_sz));
        }
        NirOp::Pack32_2x16 | NirOp::Pack32_4x8 | NirOp::Pack64_2x32 | NirOp::Pack64_4x16 => {
            let idx = src_index(sh, sh.instr_src(i, 0));
            let src_comps = nop.info().input_sizes[0] as usize;
            let ch: Vec<u32> = (0..src_comps).map(|k| u32::from(swizzle(0)[k])).collect();
            return b.make_vec_to(dst, &alloc::vec![idx; src_comps], &ch, u32::from(src_sz));
        }
        NirOp::Unpack32_2x16 | NirOp::Unpack32_4x8 | NirOp::Unpack64_2x32 | NirOp::Unpack64_4x16 => {
            let idx = src_index(sh, sh.instr_src(i, 0));
            let chan = u32::from(swizzle(0)[0]);
            return b.make_vec_to(dst, &[idx], &[chan], u32::from(src_sz));
        }
        NirOp::Unpack32_2x16SplitX | NirOp::Unpack32_2x16SplitY => {
            let idx = src_index(sh, sh.instr_src(i, 0));
            let offset = if nop == NirOp::Unpack32_2x16SplitX { 0 } else { 1 };
            let ch: Vec<u32> = (0..comps).map(|k| u32::from(swizzle(0)[k]) * 2 + offset).collect();
            return b.make_vec_to(dst, &alloc::vec![idx; comps], &ch, 16);
        }
        NirOp::Unpack64_2x32SplitX | NirOp::Unpack64_2x32SplitY => {
            let idx = src_index(sh, sh.instr_src(i, 0));
            let offset = if nop == NirOp::Unpack64_2x32SplitX { 0 } else { 1 };
            let w = b.extract(idx, usize::from(swizzle(0)[0]) * 2 + offset)?;
            b.emit(op("MOV.i32"), &[dst], &[w]);
            return Ok(());
        }
        NirOp::F2f16 | NirOp::F2f16Rtz | NirOp::F2f16Rtne => {
            if src_sz != 32 {
                return refuse("an f2f16 of a source other than 32-bit");
            }
            let idx = src_index(sh, sh.instr_src(i, 0));
            let s0 = b.extract(idx, usize::from(swizzle(0)[0]))?;
            let s1 = if comps == 2 { b.extract(idx, usize::from(swizzle(0)[1]))? } else { s0 };
            /* bi_f32_to_f16_to (:256-274) below arch 9: V2F32_TO_V2F16 of the
             * value twice */
            let mut ins = new(op("V2F32_TO_V2F16"), &[dst], &[s0, s1]);
            if nop == NirOp::F2f16Rtz {
                set_md(&mut ins, modifier::ROUND, opt(modifier::ROUND, "rtz"));
            } else if nop == NirOp::F2f16Rtne {
                set_md(&mut ins, modifier::ROUND, opt(modifier::ROUND, "none"));
            }
            b.push(ins);
            return Ok(());
        }
        NirOp::U2u16 | NirOp::I2i16 if src_sz == 32 && comps == 2 => {
            let idx = src_index(sh, sh.instr_src(i, 0));
            let s0 = b.extract(idx, usize::from(swizzle(0)[0]))?;
            let s1 = b.extract(idx, usize::from(swizzle(0)[1]))?;
            b.emit(op("MKVEC.v2i16"), &[dst], &[half(s0, false), half(s1, false)]);
            return Ok(());
        }
        NirOp::I2f32 | NirOp::U2f32 if src_sz == 32 && comps == 2 => {
            let idx = src_index(sh, sh.instr_src(i, 0));
            let s0 = b.extract(idx, usize::from(swizzle(0)[0]))?;
            let s1 = b.extract(idx, usize::from(swizzle(0)[1]))?;
            let o = op(if nop == NirOp::I2f32 { "S32_TO_F32" } else { "U32_TO_F32" });
            let d0 = b.emit_t(o, &[s0]);
            let d1 = b.emit_t(o, &[s1]);
            b.collect_to(dst, &[d0, d1]);
            return Ok(());
        }
        NirOp::I2i8 | NirOp::U2u8 => {
            let idx = src_index(sh, sh.instr_src(i, 0));
            let factor = u32::from(src_sz) / 8;
            let ch: Vec<u32> = (0..comps).map(|k| u32::from(swizzle(0)[k]) * factor).collect();
            return b.make_vec_to(dst, &alloc::vec![idx; comps], &ch, 8);
        }
        NirOp::PackUvec2ToUint => {
            /* :2733-2741 */
            let src = src_index(sh, sh.instr_src(i, 0));
            let x = b.extract(src, usize::from(swizzle(0)[0]))?;
            let y = b.extract(src, usize::from(swizzle(0)[1]))?;
            b.emit(op("MKVEC.v2i16"), &[dst], &[half(x, false), half(y, false)]);
            return Ok(());
        }
        NirOp::PackUvec4ToUint => {
            /* :2743-2757 */
            let src = src_index(sh, sh.instr_src(i, 0));
            let mut v = [NULL; 4];
            for (k, w) in v.iter_mut().enumerate() {
                *w = b.extract(src, usize::from(swizzle(0)[k]))?;
            }
            return b.make_vec_to(dst, &v, &[0; 4], 8);
        }
        _ => {}
    }

    let s0 = if srcs > 0 { alu_src_index(b, i, 0, comps)? } else { NULL };
    let s1 = if srcs > 1 { alu_src_index(b, i, 1, comps)? } else { NULL };
    let s2 = if srcs > 2 { alu_src_index(b, i, 2, comps)? } else { NULL };
    let zero = bi::early::zero();

    let ins = match nop {
        NirOp::Ffma => new(fsized("FMA", sz)?, &[dst], &[s0, s1, s2]),
        NirOp::Fmul => new(fsized("FMA", sz)?, &[dst], &[s0, s1, bi::early::negzero()]),
        NirOp::Fadd => new(fsized("FADD", sz)?, &[dst], &[s0, s1]),
        NirOp::Fsat => md(new(fsized("FCLAMP", sz)?, &[dst], &[s0]), &[(modifier::CLAMP, "clamp_0_1")]),
        NirOp::FsatSigned => md(new(fsized("FCLAMP", sz)?, &[dst], &[s0]), &[(modifier::CLAMP, "clamp_m1_1")]),
        NirOp::FclampPos => md(new(fsized("FCLAMP", sz)?, &[dst], &[s0]), &[(modifier::CLAMP, "clamp_0_inf")]),
        NirOp::Fneg => new(fsized("FABSNEG", sz)?, &[dst], &[bi::early::neg(s0)]),
        NirOp::Fabs => new(fsized("FABSNEG", sz)?, &[dst], &[bi::early::abs(s0)]),
        /* :2907-2943: the G31 has no BIFROST_NO_FP32_TRANSCENDENTALS
         * (bi_quirks.h:36-38), so fexp2, flog2 and fpow take the FEXP and
         * FLOGD forms */
        NirOp::Fsin | NirOp::Fcos => return lower_fsincos_32(b, dst, s0, nop == NirOp::Fcos),
        NirOp::Fexp2 | NirOp::Flog2 | NirOp::Fpow if sz != 32 => {
            return refuse("an fexp2, flog2 or fpow other than 32-bit (lowered in Mesa)")
        }
        NirOp::Fexp2 => return fexp_32(b, dst, s0, imm_f32(1.0)),
        NirOp::Flog2 => return flog2_32(b, dst, s0),
        NirOp::Fpow => return fpow_32(b, dst, s0, s1),
        NirOp::FrexpExp => new(fsized("FREXPE", sz)?, &[dst], &[s0]),
        NirOp::FrexpSig => new(fsized("FREXPM", sz)?, &[dst], &[s0]),
        NirOp::Ldexp | NirOp::Ldexp16Pan => new(fsized("LDEXP", sz)?, &[dst], &[s0, s1]),
        NirOp::BcselPan => md(new(isized("MUX", sz)?, &[dst], &[s2, s1, s0]), &[(modifier::MUX, "int_zero")]),
        NirOp::ExtractU8 | NirOp::ExtractI8 if sz == 32 => {
            /* :2972-2982 */
            if comps != 1 {
                return refuse("an extract_*8 of more than one component (scalarised in Mesa)");
            }
            let k = alu_src_as_uint(sh, i, 1, 0)? as usize;
            let o = if nop == NirOp::ExtractI8 { "S8_TO_S32" } else { "U8_TO_U32" };
            new(op(o), &[dst], &[byte(s0, k)])
        }
        NirOp::ExtractU8 | NirOp::ExtractI8 if sz == 16 => {
            /* :2983-3008 */
            if comps > 2 {
                return refuse("an extract_*8 of 16 bits with more than two components");
            }
            let x = alu_src_as_uint(sh, i, 1, 0)? as u8;
            let y = if comps == 1 { x } else { alu_src_as_uint(sh, i, 1, 1)? as u8 };
            if x >= 2 || y >= 2 {
                return refuse("an extract_*8 of 16 bits past the half");
            }
            let Some(sw) = bi::early::from_byte_channels([x, x, 2 + y, 2 + y]) else {
                return refuse("an extract_*8 swizzle that is not a byte swizzle");
            };
            let Some(sw) = bi::early::try_compose(sw, s0.swizzle) else {
                return refuse("an extract_*8 swizzle that does not compose");
            };
            let mut src = s0;
            src.swizzle = sw;
            let o = if nop == NirOp::ExtractI8 { "V2S8_TO_V2S16" } else { "V2U8_TO_V2U16" };
            new(op(o), &[dst], &[src])
        }
        NirOp::ExtractU8 | NirOp::ExtractI8 => return refuse("an extract_*8 of 8 or 64 bits (lowered in Mesa)"),
        NirOp::ExtractU16 | NirOp::ExtractI16 => {
            /* :3013-3025 */
            if comps != 1 || src_sz != 32 {
                return refuse("an extract_*16 not of one 32-bit component (lowered in Mesa)");
            }
            let h = alu_src_as_uint(sh, i, 1, 0)?;
            if h > 1 {
                return refuse("an extract_*16 past the second half");
            }
            let o = if nop == NirOp::ExtractI16 { "S16_TO_S32" } else { "U16_TO_U32" };
            new(op(o), &[dst], &[half(s0, h == 1)])
        }
        NirOp::InsertU16 => {
            /* :3027-3036 */
            if comps != 1 {
                return refuse("an insert_u16 of more than one component (scalarised in Mesa)");
            }
            match alu_src_as_uint(sh, i, 1, 0)? {
                0 => new(op("U16_TO_U32"), &[dst], &[half(s0, false)]),
                1 => new(op("MKVEC.v2i16"), &[dst], &[imm_u16(0), half(s0, false)]),
                _ => return refuse("an insert_u16 past the second half"),
            }
        }
        NirOp::PackHalf2x16Split => new(op("V2F32_TO_V2F16"), &[dst], &[s0, s1]),
        NirOp::Ishl => new(isized("LSHIFT_OR", sz)?, &[dst], &[s0, zero, byte(s1, 0)]),
        NirOp::Ushr => new(isized("RSHIFT_OR", sz)?, &[dst], &[s0, zero, byte(s1, 0)]),
        NirOp::Ishr => new(isized("ARSHIFT", sz)?, &[dst], &[s0, NULL, byte(s1, 0)]),
        NirOp::Imin | NirOp::Umin | NirOp::Imax | NirOp::Umax => {
            let ty = nop.info().input_types[0] & alu_type::BASE_TYPE_MASK;
            let cmpf = if matches!(nop, NirOp::Imin | NirOp::Umin) { "lt" } else { "gt" };
            md(new(cmp_sized("CSEL", ty, sz, cmpf)?, &[dst], &[s0, s1, s0, s1]), &[(modifier::CMPF, cmpf)])
        }
        NirOp::F2f32 => new(op("F16_TO_F32"), &[dst], &[s0]),
        NirOp::Fquantize2f16 => {
            /* :3077-3097 below arch 9: V2F32_TO_V2F16 into the low half of
             * a new value (bi_f32_to_f16_to, :256-274), then F16_TO_F32,
             * both with the flush-to-zero flag the clause header takes */
            let t = half(b.temp(), false);
            let mut f16 = new(op("V2F32_TO_V2F16"), &[t], &[s0, s0]);
            set_md(&mut f16, modifier::FTZ, 1);
            b.push(f16);
            let mut f32 = new(op("F16_TO_F32"), &[dst], &[t]);
            set_md(&mut f32, modifier::FTZ, 1);
            f32
        }
        NirOp::F2i32 | NirOp::F2i32Rtne => {
            let o = match src_sz {
                32 => "F32_TO_S32",
                16 => "F16_TO_S32",
                _ => return refuse("an f2i32 of 8 or 64 bits"),
            };
            let mut ins = new(op(o), &[dst], &[s0]);
            if nop == NirOp::F2i32Rtne {
                set_md(&mut ins, modifier::ROUND, 0);
            }
            ins
        }
        NirOp::F2u16 => new(op(if src_sz == 32 { "F32_TO_U32" } else { "V2F16_TO_V2U16" }), &[dst], &[s0]),
        NirOp::F2i16 => new(op(if src_sz == 32 { "F32_TO_S32" } else { "V2F16_TO_V2S16" }), &[dst], &[s0]),
        NirOp::F2u32 | NirOp::F2u32Rtne => {
            let o = match src_sz {
                32 => "F32_TO_U32",
                16 => "F16_TO_U32",
                _ => return refuse("an f2u32 of 8 or 64 bits"),
            };
            let mut ins = new(op(o), &[dst], &[s0]);
            if nop == NirOp::F2u32Rtne {
                set_md(&mut ins, modifier::ROUND, 0);
            }
            ins
        }
        NirOp::U2f16 => match src_sz {
            16 => new(op("V2U16_TO_V2F16"), &[dst], &[s0]),
            8 => new(op("V2U8_TO_V2F16"), &[dst], &[swiz_b01(s0)?]),
            _ => return refuse("a u2f16 of 32 bits"),
        },
        NirOp::U2f32 => new(
            op(match src_sz {
                32 => "U32_TO_F32",
                16 => "U16_TO_F32",
                _ => "U8_TO_F32",
            }),
            &[dst],
            &[s0],
        ),
        NirOp::I2f16 => match src_sz {
            16 => new(op("V2S16_TO_V2F16"), &[dst], &[s0]),
            8 => new(op("V2S8_TO_V2F16"), &[dst], &[swiz_b01(s0)?]),
            _ => return refuse("an i2f16 of 32 bits"),
        },
        NirOp::I2f32 => new(
            op(match src_sz {
                32 => "S32_TO_F32",
                16 => "S16_TO_F32",
                _ => "S8_TO_F32",
            }),
            &[dst],
            &[s0],
        ),
        NirOp::I2i32 => new(
            op(match src_sz {
                32 => "MOV.i32",
                16 => "S16_TO_S32",
                _ => "S8_TO_S32",
            }),
            &[dst],
            &[s0],
        ),
        NirOp::U2u32 => new(
            op(match src_sz {
                32 => "MOV.i32",
                16 => "U16_TO_U32",
                _ => "U8_TO_U32",
            }),
            &[dst],
            &[s0],
        ),
        NirOp::I2i16 => match src_sz {
            8 => new(op("V2S8_TO_V2S16"), &[dst], &[swiz_b01(s0)?]),
            _ => new(op("MOV.i32"), &[dst], &[s0]),
        },
        NirOp::U2u16 => match src_sz {
            8 => new(op("V2U8_TO_V2U16"), &[dst], &[swiz_b01(s0)?]),
            _ => new(op("MOV.i32"), &[dst], &[s0]),
        },
        NirOp::B2i8 | NirOp::B2i16 | NirOp::B2i32 => {
            /* bi_imm_uintN(1, sz) */
            let one = match sz {
                8 => imm_u8(1),
                16 => imm_u16(1),
                _ => Index::imm(1),
            };
            md(new(isized("MUX", sz)?, &[dst], &[imm_u8(0), one, s0]), &[(modifier::MUX, "int_zero")])
        }
        NirOp::IeqPan | NirOp::InePan | NirOp::IltPan | NirOp::IgePan | NirOp::UltPan | NirOp::UgePan => {
            let ty = if matches!(nop, NirOp::UltPan | NirOp::UgePan) { alu_type::UINT } else { alu_type::INT };
            let cmpf = translate_cmpf(nop);
            md(
                new(cmp_sized("ICMP", ty, sz, cmpf)?, &[dst], &[s0, s1]),
                &[(modifier::CMPF, cmpf), (modifier::RESULT_TYPE, "m1")],
            )
        }
        NirOp::FeqPan | NirOp::FneuPan | NirOp::FltPan | NirOp::FgePan => {
            let cmpf = translate_cmpf(nop);
            md(new(fsized("FCMP", sz)?, &[dst], &[s0, s1]), &[(modifier::CMPF, cmpf), (modifier::RESULT_TYPE, "m1")])
        }
        NirOp::FroundEven | NirOp::Fceil | NirOp::Ffloor | NirOp::Ftrunc => {
            let round = match nop {
                NirOp::FroundEven => "none",
                NirOp::Ftrunc => "rtz",
                NirOp::Fceil => "rtp",
                _ => "rtn",
            };
            md(new(fsized("FROUND", sz)?, &[dst], &[s0]), &[(modifier::ROUND, round)])
        }
        NirOp::Fmin => new(fsized("FMIN", sz)?, &[dst], &[s0, s1]),
        NirOp::Fmax => new(fsized("FMAX", sz)?, &[dst], &[s0, s1]),
        NirOp::Iadd if sz == 64 => return refuse("a 64-bit iadd"),
        NirOp::Iadd => new(signed_sized("IADD", true, sz)?, &[dst], &[s0, s1]),
        NirOp::IaddSat => sat(new(signed_sized("IADD", true, sz)?, &[dst], &[s0, s1])),
        NirOp::UaddSat => sat(new(signed_sized("IADD", false, sz)?, &[dst], &[s0, s1])),
        NirOp::Ihadd | NirOp::Irhadd | NirOp::Uhadd | NirOp::Urhadd => {
            let signed = matches!(nop, NirOp::Ihadd | NirOp::Irhadd);
            let round = if matches!(nop, NirOp::Ihadd | NirOp::Uhadd) { "rtn" } else { "rtp" };
            md(new(signed_sized("HADD", signed, sz)?, &[dst], &[s0, s1]), &[(modifier::ROUND, round)])
        }
        NirOp::Ineg => new(signed_sized("ISUB", true, sz)?, &[dst], &[zero, s0]),
        NirOp::Isub => new(signed_sized("ISUB", true, sz)?, &[dst], &[s0, s1]),
        NirOp::IsubSat => sat(new(signed_sized("ISUB", true, sz)?, &[dst], &[s0, s1])),
        NirOp::UsubSat => sat(new(signed_sized("ISUB", false, sz)?, &[dst], &[s0, s1])),
        NirOp::Imul => new(isized("IMUL", sz)?, &[dst], &[s0, s1]),
        NirOp::Iabs => new(signed_sized("IABS", true, sz)?, &[dst], &[s0]),
        NirOp::Iand => new(isized("LSHIFT_AND", sz)?, &[dst], &[s0, s1, imm_u8(0)]),
        NirOp::Ior => new(isized("LSHIFT_OR", sz)?, &[dst], &[s0, s1, imm_u8(0)]),
        NirOp::Ixor => new(isized("LSHIFT_XOR", sz)?, &[dst], &[s0, s1, imm_u8(0)]),
        /* bi_not is bi_neg (compiler.h:492) */
        NirOp::Inot => new(isized("LSHIFT_OR", sz)?, &[dst], &[zero, bi::early::neg(s0), imm_u8(0)]),
        NirOp::Frsq => new(op(if sz == 32 { "FRSQ.f32" } else { "FRSQ.f16" }), &[dst], &[s0]),
        NirOp::Frcp => new(op(if sz == 32 { "FRCP.f32" } else { "FRCP.f16" }), &[dst], &[s0]),
        NirOp::Uclz => new(signed_sized("CLZ", false, sz)?, &[dst], &[s0]),
        NirOp::BitCount => new(op("POPCOUNT.i32"), &[dst], &[s0]),
        NirOp::BitfieldReverse => new(op("BITREV.i32"), &[dst], &[s0]),
        NirOp::BitfieldSelect => {
            let o = if sz == 8 { op("MUX.i32") } else { isized("MUX", sz)? };
            md(new(o, &[dst], &[s1, s2, s0]), &[(modifier::MUX, "bit")])
        }
        NirOp::UfindMsb => {
            /* :3429-3439 */
            let mut clz = b.emit_t(signed_sized("CLZ", false, src_sz)?, &[s0]);
            if sz == 8 {
                clz = byte(clz, 0);
            } else if sz == 16 {
                clz = half(clz, false);
            }
            new(op("ISUB.u32"), &[dst], &[Index::imm(u32::from(src_sz) - 1), clz])
        }
        _ => return refuse("an ALU opcode outside bi_emit_alu's Bifrost cases"),
    };
    b.push(ins);
    Ok(())
}

/// `bi_clper` (:1484-1504) with the G31's `BIFROST_LIMITED_CLPER`
/// (bi_quirks.h:36-38): `CLPER_OLD.i32`, the lane XOR done by hand.
fn clper_xor(b: &mut B, s0: Index, s1: Index) -> Index {
    let lane_id = Index::fau(fau::LANE_ID, false);
    let s1 = b.emit_t(op("LSHIFT_XOR.i32"), &[lane_id, s1, imm_u8(0)]);
    b.emit_t(op("CLPER_OLD.i32"), &[s0, s1])
}

/// `bi_emit_derivative` (:1506-1550) of a fine derivative (`ddx`, `ddy`)
/// along `axis` (1 for x, 2 for y).
fn emit_derivative(b: &mut B, i: InstrId, axis: u8) -> R<()> {
    let sh = b.sh;
    let d = sh.instr(i).def;
    let dst = def_index(sh, d);
    let s0 = src_index(sh, sh.instr_src(i, 0));
    let sz = sh.def(d).bits;
    let left = s0;
    let right = clper_xor(b, s0, imm_u8(axis));
    if !super::select::all_uses_ignore_sign_bit(sh, d) {
        /* sign_bit = XOR(sign_bit, axis_bit(lane_id)) */
        let res = b.emit_t(fsized("FADD", sz)?, &[right, bi::early::neg(left)]);
        let mut lane = Index::fau(fau::LANE_ID, false);
        /* sz - ffs(axis) */
        let lane_shift = imm_u8(sz - (axis.trailing_zeros() as u8 + 1));
        if axis == 2 {
            lane = b.emit_t(op("LSHIFT_AND.i32"), &[lane, Index::imm(2), imm_u8(0)]);
        }
        if sz == 16 {
            lane = half(lane, false);
        }
        b.emit(isized("LSHIFT_XOR", sz)?, &[dst], &[lane, res, lane_shift]);
    } else {
        b.emit(fsized("FADD", sz)?, &[dst], &[right, bi::early::neg(left)]);
    }
    Ok(())
}

/// `bi_addr_split` (:1027-1049) of a 32-bit address: the address and
/// zero. A 64-bit one (`nir_lower_vars_to_scratch`'s) is refused.
fn addr_split(sh: &Shader, s: SrcId) -> R<(Index, Index)> {
    if sh.def(sh.src_def(s)).bits != 32 {
        return refuse("a 64-bit memory address");
    }
    Ok((src_index(sh, s), bi::early::zero()))
}

/// `bi_imm_f32`.
fn imm_f32(f: f32) -> Index {
    Index::imm(f.to_bits())
}

/// `nir_alu_src_comp_as_uint` of source `n`, component `c`.
fn alu_src_as_uint(sh: &Shader, i: InstrId, n: u32, c: usize) -> R<u64> {
    let s = sh.instr_src(i, n);
    let chan = usize::from(sh.src_channel(s, c));
    comp_as_uint(sh, s, chan).map_or(refuse("a constant ALU source that is not constant"), Ok)
}

/// `bi_fma_rscale_f32` with `special` none (a new value).
fn fma_rscale_f32(b: &mut B, s: [Index; 4]) -> Index {
    b.emit_t(op("FMA_RSCALE.f32"), &s)
}

/// `bi_fexp_32` (:2449-2462).
fn fexp_32(b: &mut B, dst: Index, s0: Index, log2_base: Index) -> R<()> {
    /* Scale by base, Multiply by 2*24 and convert to integer to get a 8:24
     * fixed-point input */
    let scale = fma_rscale_f32(b, [s0, log2_base, bi::early::negzero(), Index::imm(24)]);
    let fixed = b.temp();
    let mut f2i = new(op("F32_TO_S32"), &[fixed], &[scale]);
    set_md(&mut f2i, modifier::ROUND, opt(modifier::ROUND, "none"));
    b.push(f2i);
    /* Compute the result for the fixed-point input, but pass along the
     * floating-point scale for correct NaN propagation */
    b.emit(op("FEXP.f32"), &[dst], &[fixed, scale]);
    Ok(())
}

/// `bi_flog2_32` (:2498-2505).
fn flog2_32(b: &mut B, dst: Index, s0: Index) -> R<()> {
    let frexp = b.temp();
    let mut e = new(op("FREXPE.f32"), &[frexp], &[s0]);
    set_md(&mut e, modifier::LOG, 1);
    b.push(e);
    let frexpi = b.emit_t(op("S32_TO_F32"), &[frexp]);
    let add = b.emit_t(op("FADD_LSCALE.f32"), &[imm_f32(-1.0), s0]);
    let flogd = b.emit_t(op("FLOGD.f32"), &[s0]);
    b.emit(op("FMA.f32"), &[dst], &[flogd, add, frexpi]);
    Ok(())
}

/// `bi_fpow_32` (:2522-2534): a constant base's `log2f` is the host
/// libm's (Mesa calls it), whose bits `fold_libm::log2f` gives.
fn fpow_32(b: &mut B, dst: Index, base: Index, exp: Index) -> R<()> {
    let log2_base = if base.ty == IndexType::Constant {
        imm_f32(super::fold_libm::log2f(f32::from_bits(base.value)))
    } else {
        let t = b.temp();
        flog2_32(b, t, base)?;
        t
    };
    fexp_32(b, dst, exp, log2_base)
}

/// `bi_lower_fsincos_32` (:2551-2586): the FSIN and FCOS tables and a
/// Taylor step. 3.14159 is Mesa's literal, not `PI`: the constants'
/// bits must be Mesa's.
#[allow(clippy::approx_constant)]
fn lower_fsincos_32(b: &mut B, dst: Index, s0: Index, cos: bool) -> R<()> {
    /* TWO_OVER_PI, MPI_OVER_TWO (-3.14159f / 2.0 is a double halved, exact,
     * then the float argument of bi_imm_f32), SINCOS_BIAS */
    let two_over_pi = imm_f32(2.0f32 / 3.14159f32);
    let mpi_over_two = imm_f32(-3.14159f32 / 2.0);
    let bias = Index::imm(0x4940_0000);
    /* bottom 6-bits of result times pi/32 approximately s0 mod 2pi */
    let x_u6 = b.emit_t(op("FMA.f32"), &[s0, two_over_pi, bias]);
    /* Approximate domain error (small) */
    let d = b.emit_t(op("FADD.f32"), &[x_u6, bi::early::neg(bias)]);
    let e = b.emit_t(op("FMA.f32"), &[d, mpi_over_two, s0]);
    /* Lookup sin(x), cos(x) */
    let sinx = b.emit_t(op("FSIN_TABLE.u6"), &[x_u6]);
    let cosx = b.emit_t(op("FCOS_TABLE.u6"), &[x_u6]);
    /* e^2 / 2 */
    let e2_over_2 = fma_rscale_f32(b, [e, e, bi::early::negzero(), Index::imm(u32::MAX)]);
    /* (-e^2)/2 f''(x) */
    let quadratic =
        b.emit_t(op("FMA.f32"), &[bi::early::neg(e2_over_2), if cos { cosx } else { sinx }, bi::early::negzero()]);
    /* e f'(x) - (e^2/2) f''(x) */
    let t = b.temp();
    let i = md(
        new(op("FMA.f32"), &[t], &[e, if cos { bi::early::neg(sinx) } else { cosx }, quadratic]),
        &[(modifier::CLAMP, "clamp_m1_1")],
    );
    b.push(i);
    /* f(x) + e f'(x) - (e^2/2) f''(x) */
    b.emit(op("FADD.f32"), &[dst], &[t, if cos { cosx } else { sinx }]);
    Ok(())
}

/// The `saturate` flag set.
fn sat(mut i: Instr) -> Instr {
    set_md(&mut i, modifier::SATURATE, 1);
    i
}
