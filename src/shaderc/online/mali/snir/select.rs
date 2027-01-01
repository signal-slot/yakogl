// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020, 2025, 2026 Collabora Ltd.
// SPDX-FileCopyrightText: 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c (bi_emit_instr, the vertex
//    and fragment cases of bi_emit_intrinsic with bi_emit_load_var_buf,
//    bi_emit_load_var_special_pan and bi_emit_derivative, bi_emit_alu's moves, packs and source
//    handling, bi_emit_tex_valhall and valhall_tex_dimension)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/compiler.h (bi_src_index, bi_def_index)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir.h (struct pan_va_tex_flags)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_tex.c (va_tex_handle's packing)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c (nir_def_all_uses_ignore_sign_bit)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_instr_set.c (nir_alu_srcs_equal)
// Upstream-Copyright: Copyright (C) 2020, 2026 Collabora Ltd., Copyright (C) 2022 Alyssa Rosenzweig
//    and Copyright (C) 2025 Arm Ltd. (bifrost_compile.c)
// Upstream-Copyright: Copyright (C) 2020 Collabora Ltd. (compiler.h)
// Upstream-Copyright: Copyright (C) 2025 Collabora Ltd. (pan_nir.h)
// Upstream-Copyright: Copyright (C) 2026 Collabora Ltd. (pan_nir_lower_tex.c)
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (nir.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir_instr_set.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Instruction selection from the shader NIR: `bi_emit_instr`
//! (bifrost_compile.c:3626-3659) over a vertex variant's or a fragment
//! shader's NIR as Mesa has it at selection: its blocks (`emit_block`,
//! :3672-3695), `if`s and loops as `emit_cf_list` walks them
//! (:3771-3801, [`emit_if`], [`emit_loop`]), with `break`
//! (`bi_emit_jump`) and phis whose sources are filled once every block is
//! emitted (`bi_emit_phis_deferred`). The design is
//! docs/notes/mali-shader-nir.md, section 6.2.
//!
//! - `load_const`: `bi_emit_load_const` (:2227-2256);
//! - ALU: the vector moves and packs of `bi_emit_alu` (:2621-2858), 32-bit
//!   or 16-bit lanes, `f2f16` and the 16-bit downcasts, a 64-bit `iadd`
//!   (:3306-3317), and every other opcode through its row ([`super::rows`])
//!   and `emit::emit_nir`, its sources as `bi_alu_src_index` (:2260-2345) gives
//!   them; a 16-bit scalar is written into its low half (:2629-2631);
//! - the vertex intrinsics of `bi_emit_intrinsic` (:1579-2225):
//!   `load_input`, `load_ubo`, `load_idvs_output_buf_index_pan`,
//!   `lea_buf_pan`, `store_global` and `store_global_psiz_pan`;
//! - its fragment intrinsics ([`emit_fs_intrinsic`]): `load_ubo`,
//!   `load_barycentric_pixel`, `load_var_buf_pan` and
//!   `load_var_buf_flat_pan`, `load_var_special_pan`, `load_pixel_coord`,
//!   `load_front_face`, `demote` and `demote_if`, `ddx` and `ddy`,
//!   `load_cumulative_coverage_pan`, `load_blend_descriptor_pan`,
//!   `atest_pan` and `blend_pan`, and a cube look-up's `cubeface_pan`,
//!   `cube_ssel_pan` and `cube_tsel_pan` ([`emit_cube`]); scratch memory
//!   (`load_scratch`, `store_scratch`) is refused;
//! - a fragment shader's texture look-up as `va_lower_tex` leaves it
//!   ([`emit_tex`], `bi_emit_tex_valhall`): 2D and cube, at the computed
//!   level, a bias or a given level, a fetch, a shadow compare.
//!
//! A def's BIR value is `bi_def_index`, its NIR index (compiler.h:1421-1424;
//! Mesa numbers the defs first, bifrost_compile.c:4419-4423); temporaries
//! follow from the impl's `ssa_alloc` on, as `bi_temp`. A vector's words
//! are cached when it is split or collected (`bi_cache_collect`, :139-149)
//! and read back by `bi_extract` (:121-137).
//!
//! A `load_ubo` of the uniform block or of the sysval block is selected
//! as `bi_opt_push_ubo` (bi_opt_push_ubo.c:150-205) leaves it: the
//! `COLLECT` of its words in place of the `LD_PKA`, then the `SPLIT` of
//! `bi_load_ubo_to` (:869-884). The words are still named by block and
//! word ([`Idx::Ubo`], [`Idx::Sysval`]) until `fau::push_ubo`, in
//! `finish_passes_nir` (mod.rs) where Mesa's push runs, gives them their
//! FAU slots; the push takes each load whole ([`UboLayout::from_loads`]).
//! A load the push would not push (the FAU full) stays an `LD_PKA` of the
//! block in memory, an fp16 block's too (fau.rs `keep_loads`), whose
//! layout the record keeps (product.rs `memory_loads`, `loaded_block`).
//! A `load_ubo` of the uniform block at a run-time offset (a uniform
//! array's element at a run-time index) is `bi_load_ubo_to`'s `LD_PKA`
//! itself ([`emit_load_ubo_at`]), which the push leaves.
//!
//! The preloaded registers are read as [`Idx::Reg`] and moved at the start
//! of the program afterwards ([`select::preloads`]), in `bi_preload`'s
//! order (:36-49).
//!
//! Anything else is refused by name ([`PassError::Refused`]): a loop's
//! continue construct, a jump other than a `break`, a phi wider than 32
//! bits, an `undef`, a 1-bit constant, a 1-bit or 8-bit ALU source, an
//! opcode with no row ([`super::rows`]), an intrinsic outside the list,
//! scratch memory, and the forms of the listed ones that need a register
//! handle, a run-time offset, a component offset, a 16-bit varying, a
//! special varying other than gl_FragCoord.z, a derivative other than of
//! one 16-bit or 32-bit lane, a colour type the BIR's `BLEND` has
//! no register format for, or a texture look-up in a form [`emit_tex`]
//! names.

use super::super::bir::{
    Access, Cmpf, Dest, Idx, Ins, LodMode, Op, Prog, RegFmt, Special, Src, Swz, Sysval, TexDim, VaryingName, MAX_NODES,
    MAX_SRCS,
};
use super::super::emit;
use super::super::fau::UBO_WORDS;
use super::super::select::{self, UboLayout};
use super::super::{Defect, MaliError};
use super::io_fs::FsInfo;
use super::{
    rows, AluType, BaseType, DefId, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, PassError, SamplerDim, Shader, SrcId,
    Stage, TexOp, TexSrcType,
};
use crate::shaderc::online::arena::{AVec, Arena};
use crate::shaderc::online::ir::Module;

type R<T> = Result<T, PassError>;

const PASS: &str = "bi_emit_instr";

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// [`ubo_layout`]'s refusals.
const LAYOUT: &str = "UboLayout::from_loads";

fn refuse_layout<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: LAYOUT, shape })
}

fn full(f: super::super::bir::Full) -> PassError {
    PassError::Mali(MaliError::from(f))
}

fn defect<T>() -> R<T> {
    Err(PassError::Mali(MaliError::Defect(Defect::Vector)))
}

/// `ACCESS_ISTREAM_PAN` and `ACCESS_ESTREAM_PAN` (shader_enums.h), the
/// bits of a `store_global`'s `access` index (`va_memory_access_from_nir`,
/// bifrost_compile.c:1567-1576).
const ACCESS_ISTREAM_PAN: i32 = 1 << 21;
const ACCESS_ESTREAM_PAN: i32 = 1 << 22;

/// The sysval UBO (`PAN_UBO_SYSVALS`, the gallium driver's block 1;
/// bi_opt_push_ubo.c:72-76) and the default uniform block (block 0).
const SYSVAL_UBO: u64 = 1;
const UNIFORM_UBO: u64 = 0;

/// `VERT_ATTRIB_GENERIC0` (shader_enums.h, `gl_vert_attrib`): the first
/// generic attribute's location in an `io location`.
const VERT_ATTRIB_GENERIC0: u8 = 15;

/// The attribute records a vertex shader may read (mod.rs
/// `MAX_ATTRIBUTES`).
pub const MAX_ATTRIBUTES: usize = 16;

/// What the record of a vertex variant takes from its NIR
/// (docs/notes/mali-shader-nir.md, section 6.2 item 5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VsRecord {
    /// The attributes read: (location, record), in the order of the
    /// first `load_input` of each.
    pub attributes: [(u8, u8); MAX_ATTRIBUTES],
    pub nattr: usize,
    /// The words of the position section stored (bit k: byte 4k from the
    /// `lea_buf_pan` of the position).
    pub position: u8,
    /// The words of the generic section stored (`.estream`, bit k: byte
    /// 4k from the `lea_buf_pan` of the varyings).
    pub generic: u64,
    /// The point size is stored (`store_global_psiz_pan`).
    pub psiz: bool,
    /// The rows of emit.rs the variant selected ([`emit::bit`]).
    pub rows: u128,
    /// The texture descriptors the look-ups read, bit i = index i of the
    /// vertex stage's texture table (as [`FsRecord::textures`]).
    pub textures: u64,
    /// The sampler descriptors the look-ups read ([`FsRecord::samplers`]).
    pub samplers: u64,
    /// The textures read as a cube map ([`FsRecord::cube_textures`]).
    pub cube_textures: u64,
    /// Of those, the ones read as the 2D array of their six faces
    /// ([`FsRecord::cube_layers`]).
    pub cube_layers: u64,
}

impl VsRecord {
    pub const NONE: VsRecord = VsRecord {
        attributes: [(0, 0); MAX_ATTRIBUTES],
        nattr: 0,
        position: 0,
        generic: 0,
        psiz: false,
        rows: 0,
        textures: 0,
        samplers: 0,
        cube_textures: 0,
        cube_layers: 0,
    };
}

/// The state of one selection: the words of each value a split or a
/// collect cached (`ctx->allocated_vec`, a hash table in Mesa): an entry
/// per value up to the highest one cached, in the scratch arena, with room
/// for the NIR defs taken at the start ([`emit_body`]); no table is sized
/// by the index's range (bir.rs `MAX_NODES`).
struct Ctx<'c> {
    vec: AVec<'c, ([Src; 4], u8)>,
    scratch: &'c Arena<'c>,
    rec: VsRecord,
    fs: FsRecord,
    /// The fragment shader writes a colour target past the first
    /// (`info.outputs_written >> FRAG_RESULT_DATA1`): each `blend_pan`
    /// copies its colour first (bifrost_compile.c:1675-1684).
    copy_colour: bool,
    /// The block a `break` jumps to (`ctx->break_block`): the one after
    /// the innermost loop being emitted.
    break_block: Option<u8>,
}

/// `bi_def_index` (compiler.h:1421-1424).
fn def_index(sh: &Shader, d: DefId) -> R<u16> {
    let v = sh.def(d).index as usize;
    if v >= MAX_NODES {
        return Err(PassError::Mali(MaliError::ValueTableFull));
    }
    Ok(v as u16)
}

/// The `load_const` that defines `s`'s def, if any.
fn src_const(sh: &Shader, s: SrcId) -> Option<InstrId> {
    let i = sh.def_instr(sh.src_def(s));
    matches!(sh.instr(i).kind, Kind::LoadConst { .. }).then_some(i)
}

/// The constant value of component `c` of `s`'s def, which must be a
/// `load_const` (`nir_src_comp_as_uint`).
fn const_comp(sh: &Shader, s: SrcId, c: usize) -> R<u64> {
    match src_const(sh, s) {
        Some(i) => sh.const_values(i).get(c).copied().map_or(defect(), Ok),
        None => refuse("a run-time value where the intrinsic takes a constant"),
    }
}

/// `bi_src_index` (compiler.h:1430-1444): a constant of at most 32 bits is
/// an immediate, its components packed low first; anything else is its
/// def's value.
fn src_index(sh: &Shader, s: SrcId) -> R<Src> {
    let d = sh.def(sh.src_def(s));
    if let Some(i) = src_const(sh, s) {
        let (bits, comps) = (u32::from(d.bits), u32::from(d.comps));
        if bits * comps <= 32 {
            let mut imm = 0u32;
            for (c, &v) in sh.const_values(i).iter().enumerate().take(comps as usize) {
                imm |= (v as u32) << (c as u32 * bits);
            }
            return Ok(Src::of(Idx::Const(imm)));
        }
    }
    Ok(Src::ssa(def_index(sh, sh.src_def(s))?))
}

impl Ctx<'_> {
    /// `bi_extract` (bifrost_compile.c:121-137): word `c` of `vec`, from
    /// its cached split or collect; a value with none is a scalar, its
    /// word 0 itself.
    fn extract(&self, vec: Src, c: usize) -> R<Src> {
        if let Some(v) = vec.ssa_value() {
            if let Some(&(words, n)) = self.vec.as_slice().get(usize::from(v)) {
                if n > 0 {
                    return if c < usize::from(n) { Ok(words[c]) } else { defect() };
                }
            }
        }
        if c == 0 {
            Ok(vec)
        } else {
            defect()
        }
    }

    /// `bi_cache_collect` (:139-149).
    fn cache(&mut self, v: u16, words: &[Src]) -> R<()> {
        let oos = |_| PassError::Mali(MaliError::OutOfScratch);
        let want = usize::from(v) + 1;
        if self.vec.len() < want {
            self.vec.reserve(self.scratch, want - self.vec.len()).map_err(oos)?;
            while self.vec.len() < want {
                self.vec.push(self.scratch, ([Src::NULL; 4], 0)).map_err(oos)?;
            }
        }
        let e = self.vec.as_mut_slice().get_mut(usize::from(v)).map_or(defect(), Ok)?;
        e.0[..words.len()].copy_from_slice(words);
        e.1 = words.len() as u8;
        Ok(())
    }
}

/// A move of `s` into a new value (`bi_mov_i32`).
fn mov(p: &mut Prog<'_>, s: Src) -> R<u16> {
    let t = p.temp().map_err(full)?;
    mov_to(p, t, s)?;
    Ok(t)
}

fn mov_to(p: &mut Prog<'_>, d: u16, s: Src) -> R<()> {
    p.push(Ins::new(Op::MovI32, &[Dest::ssa(d)], &[s])).map_err(full)?;
    Ok(())
}

/// `bi_emit_split_i32` (:156-175): `n` new values, a `MOV.i32` for one
/// word, else a `SPLIT.i32`.
fn split_i32(p: &mut Prog<'_>, vec: Src, n: usize) -> R<[Src; 4]> {
    let mut words = [Src::NULL; 4];
    let mut dests = [Dest::NULL; 4];
    let mut first = 0;
    for k in 0..n {
        let t = p.temp().map_err(full)?;
        if k == 0 {
            first = t;
        }
        words[k] = Src::ssa(t);
        dests[k] = Dest::ssa(t);
    }
    if n == 1 {
        mov_to(p, first, vec)?;
    } else {
        p.push(Ins::new(Op::Split, &dests[..n], &[vec])).map_err(full)?;
    }
    Ok(words)
}

/// `bi_emit_cached_split_i32` (:177-183).
fn cached_split_i32(p: &mut Prog<'_>, cx: &mut Ctx<'_>, v: u16, n: usize) -> R<()> {
    let words = split_i32(p, Src::ssa(v), n)?;
    cx.cache(v, &words[..n])
}

/// `bi_emit_collect_to` (:201-214): one word is a `MOV.i32` and is not
/// cached.
fn collect_to(p: &mut Prog<'_>, cx: &mut Ctx<'_>, dst: u16, words: &[Src]) -> R<()> {
    if words.len() == 1 {
        return mov_to(p, dst, words[0]);
    }
    p.push(Ins::new(Op::Collect, &[Dest::ssa(dst)], words)).map_err(full)?;
    cx.cache(dst, words)
}

/// `bi_make_vec_to` (:813-866) of 32-bit components: word `channel[i]` of
/// `src[i]` each, collected.
fn make_vec_to(p: &mut Prog<'_>, cx: &mut Ctx<'_>, dst: u16, src: &[Src], channel: &[u8]) -> R<()> {
    make_vec_bits_to(p, cx, dst, src, channel, 32)
}

/// `bi_make_vec_to` (:813-866) of `bits`-bit components: a 64-bit one's
/// two words, a 32-bit one's word, two 16-bit ones' halves made one word
/// by `MKVEC.v2i16` (an odd last one beside `bi_imm_u16(0)`), collected.
fn make_vec_bits_to(p: &mut Prog<'_>, cx: &mut Ctx<'_>, dst: u16, src: &[Src], channel: &[u8], bits: u32) -> R<()> {
    let mut words = [Src::NULL; 4];
    let n = match bits {
        64 => {
            if 2 * src.len() > words.len() {
                return refuse("a vector of more than four 32-bit words");
            }
            for (k, (&s, &c)) in src.iter().zip(channel).enumerate() {
                words[2 * k] = cx.extract(s, 2 * usize::from(c))?;
                words[2 * k + 1] = cx.extract(s, 2 * usize::from(c) + 1)?;
            }
            2 * src.len()
        }
        32 => {
            if src.len() > words.len() {
                return refuse("a vector of more than four 32-bit words");
            }
            for (k, (&s, &c)) in src.iter().zip(channel).enumerate() {
                words[k] = cx.extract(s, usize::from(c))?;
            }
            src.len()
        }
        16 => {
            if src.len() > 2 * words.len() {
                return refuse("a vector of more than four 32-bit words");
            }
            let mut halves = [Src::NULL; 8];
            for (k, (&s, &c)) in src.iter().zip(channel).enumerate() {
                halves[k] = half(cx.extract(s, usize::from(c >> 1))?, c & 1 != 0);
            }
            /* `bi_imm_u16(0)` */
            for h in halves.iter_mut().take(src.len().next_multiple_of(2)).skip(src.len()) {
                *h = half(Src::of(Idx::Const(0)), false);
            }
            for (k, w) in words.iter_mut().enumerate().take(src.len().div_ceil(2)) {
                let t = p.temp().map_err(full)?;
                p.push(Ins::new(Op::MkvecV2i16, &[Dest::ssa(t)], &halves[2 * k..2 * k + 2])).map_err(full)?;
                *w = Src::ssa(t);
            }
            src.len().div_ceil(2)
        }
        _ => return refuse("a vector of 1-bit or 8-bit components"),
    };
    collect_to(p, cx, dst, &words[..n])
}

/// `bi_half` (compiler.h): the low or the high half of a word, in both
/// halves.
fn half(s: Src, upper: bool) -> Src {
    s.swz(if upper { Swz::H11 } else { Swz::H00 })
}

/// `bi_emit_load_const` (:2227-2256): each 32-bit word a `MOV.i32` of its
/// immediate (8-bit and 16-bit components packed low first, a 64-bit one
/// two words), collected into the def.
fn emit_load_const(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId) -> R<()> {
    let d = sh.instr(i).def;
    let dst = def_index(sh, d)?;
    let (bits, comps) = (u32::from(sh.def(d).bits), usize::from(sh.def(d).comps));
    let values = sh.const_values(i);
    let mut words = [Src::NULL; 4];
    let n = match bits {
        64 if comps <= 2 => {
            for (c, &v) in values.iter().enumerate().take(comps) {
                words[2 * c] = Src::ssa(mov(p, Src::of(Idx::Const(v as u32)))?);
                words[2 * c + 1] = Src::ssa(mov(p, Src::of(Idx::Const((v >> 32) as u32)))?);
            }
            2 * comps
        }
        8 | 16 | 32 => {
            let per_word = (32 / bits) as usize;
            let n = comps.div_ceil(per_word);
            if n > words.len() {
                return refuse("a constant of more than four words");
            }
            for (w, word) in words.iter_mut().enumerate().take(n) {
                let mut acc = 0u32;
                for (k, &v) in values.iter().enumerate().skip(w * per_word).take(per_word) {
                    acc |= ((v & ((1u64 << bits) - 1)) as u32) << ((k % per_word) as u32 * bits);
                }
                *word = Src::ssa(mov(p, Src::of(Idx::Const(acc)))?);
            }
            n
        }
        1 => return refuse("a 1-bit constant"),
        _ => return refuse("a constant of more than four words"),
    };
    collect_to(p, cx, dst, &words[..n])
}

/// `bi_alu_src_index` (:2260-2345) of source `n` of `i`, which has `comps`
/// components: a 64-bit source whole (Valhall reads the register pair), a
/// 32-bit one the word its swizzle names.
fn alu_src_index(cx: &Ctx<'_>, sh: &Shader, i: InstrId, n: u32, comps: usize) -> R<Src> {
    let s = sh.instr_src(i, n);
    let bits = u32::from(sh.def(sh.src_def(s)).bits);
    if bits == 64 {
        if comps != 1 {
            return defect();
        }
        return src_index(sh, s);
    }
    if bits != 32 && bits != 16 {
        return refuse("an ALU source of 1 or 8 bits");
    }
    let swz = sh.src_swizzle(s);
    let offset = usize::from(swz[0]) * bits as usize / 32;
    if swz[..comps].iter().any(|&c| usize::from(c) * bits as usize / 32 != offset) {
        return defect();
    }
    let idx = cx.extract(src_index(sh, s)?, offset)?;
    if bits == 16 {
        /* the halves of the lanes read, `BI_SWIZZLE_H00 + c1 + (c0 << 1)` */
        let c0 = swz[0] & 1;
        let c1 = if comps > 1 { swz[1] & 1 } else { c0 };
        return Ok(idx.swz([Swz::H00, Swz::H01, Swz::H10, Swz::H11][usize::from(c1 + (c0 << 1))]));
    }
    Ok(idx)
}

/// `bi_emit_alu` (:2621-3500). A 16-bit scalar is written into its
/// value's low half (`dst.swizzle = BI_SWIZZLE_H00`, :2629-2631) by
/// whichever instruction writes the value; `bi_lower_swizzle` reads that
/// (bi_lower_swizzle.c:138-145).
fn emit_alu(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, op: NirOp) -> R<()> {
    let d = sh.instr(i).def;
    let dst = def_index(sh, d)?;
    let first = p.n;
    emit_alu_to(p, cx, sh, i, op)?;
    if sh.def(d).bits == 16 && sh.def(d).comps == 1 {
        let mut found = false;
        for ins in p.ins[first..p.n].iter_mut() {
            for k in 0..ins.nd as usize {
                if ins.dest[k].idx == Idx::Ssa(dst, 0) {
                    ins.dest[k].swz = Swz::H00;
                    found = true;
                }
            }
        }
        if !found {
            return defect();
        }
    }
    Ok(())
}

fn emit_alu_to(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, op: NirOp) -> R<()> {
    let d = sh.instr(i).def;
    let dst = def_index(sh, d)?;
    let (sz, comps) = (sh.def(d).bits, usize::from(sh.def(d).comps));
    let nsrc = op.info().num_inputs as u32;
    let src_sz = if nsrc > 0 { sh.def(sh.src_def(sh.instr_src(i, 0))).bits } else { 0 };
    let swizzle = |n: u32| sh.src_swizzle(sh.instr_src(i, n));
    match op {
        /* the moves and packs, which read their source's words themselves
         * (:2642-2700) */
        NirOp::Mov => {
            if !matches!(src_sz, 16 | 32) {
                return refuse("a mov of 1, 8 or 64 bits");
            }
            let idx = src_index(sh, sh.instr_src(i, 0))?;
            let channels = swizzle(0);
            make_vec_bits_to(p, cx, dst, &[idx; 4][..comps], &channels[..comps], u32::from(src_sz))
        }
        NirOp::Vec2 | NirOp::Vec3 | NirOp::Vec4 => {
            if !matches!(src_sz, 16 | 32) {
                return refuse("a vector of 1-bit or 8-bit components");
            }
            let mut srcs = [Src::NULL; 4];
            let mut channels = [0u8; 4];
            for n in 0..nsrc {
                srcs[n as usize] = src_index(sh, sh.instr_src(i, n))?;
                channels[n as usize] = swizzle(n)[0];
            }
            make_vec_bits_to(p, cx, dst, &srcs[..nsrc as usize], &channels[..nsrc as usize], u32::from(src_sz))
        }
        NirOp::Pack64_2x32 => {
            let idx = src_index(sh, sh.instr_src(i, 0))?;
            let channels = swizzle(0);
            make_vec_to(p, cx, dst, &[idx, idx], &channels[..2])
        }
        /* `pack_32_2x16`: the two halves made one word (:2683-2697) */
        NirOp::Pack32_2x16 => {
            let idx = src_index(sh, sh.instr_src(i, 0))?;
            let channels = swizzle(0);
            make_vec_bits_to(p, cx, dst, &[idx, idx], &channels[..2], 16)
        }
        /* `unpack_32_2x16`, `unpack_64_4x16`: the source's word (words)
         * whole (:2699-2708) */
        NirOp::Unpack32_2x16 | NirOp::Unpack64_4x16 => {
            let idx = src_index(sh, sh.instr_src(i, 0))?;
            make_vec_bits_to(p, cx, dst, &[idx], &swizzle(0)[..1], u32::from(src_sz))
        }
        /* `f2f16` (:2785-2822): `V2F32_TO_V2F16` of a pair, `FADD.f32 a,
         * -0.0` into the low half of a scalar (`bi_f32_to_f16_to`,
         * :255-272), each source word as `bi_extract` gives it */
        NirOp::F2f16 => {
            if src_sz != 32 || comps > 2 {
                return refuse("an f2f16 of other than one or two 32-bit lanes");
            }
            let idx = src_index(sh, sh.instr_src(i, 0))?;
            let mut s = [Src::NULL; 2];
            for (c, x) in s.iter_mut().enumerate().take(comps) {
                *x = cx.extract(idx, usize::from(swizzle(0)[c]))?;
            }
            let row = emit::Row { op: emit::Alu::F2f16, bits: 16, width: comps as u8 };
            let t = emit::emit_row(p, row, &s)?;
            rename(p, t, dst)?;
            cx.rec.rows |= emit::bit(row);
            Ok(())
        }
        /* the vectorised downcast of two 32-bit words (:2824-2836), and
         * a 32-bit word's low half moved whole (:3221-3236) */
        NirOp::I2i16 | NirOp::U2u16 if src_sz == 32 => {
            if comps == 2 {
                let idx = src_index(sh, sh.instr_src(i, 0))?;
                let s0 = half(cx.extract(idx, usize::from(swizzle(0)[0]))?, false);
                let s1 = half(cx.extract(idx, usize::from(swizzle(0)[1]))?, false);
                p.push(Ins::new(Op::MkvecV2i16, &[Dest::ssa(dst)], &[s0, s1])).map_err(full)?;
                return Ok(());
            }
            let s0 = alu_src_index(cx, sh, i, 0, comps)?;
            mov_to(p, dst, s0)
        }
        /* a 64-bit address: `bi_materialize_i64_for_shadd` of each source
         * (:238-254), `SHADDX.s64` by 0, the sum split and cached */
        NirOp::Iadd if sz == 64 => {
            let mut s = [Src::NULL; 2];
            for (n, x) in s.iter_mut().enumerate() {
                let v = alu_src_index(cx, sh, i, n as u32, comps)?;
                let w = split_i32(p, v, 2)?;
                let c = p.temp().map_err(full)?;
                collect_to(p, cx, c, &w[..2])?;
                *x = Src::ssa(c);
            }
            p.push(Ins::new(Op::ShaddxS64, &[Dest::ssa(dst)], &s)).map_err(full)?;
            cached_split_i32(p, cx, dst, 2)
        }
        _ => {
            let row = match op {
                NirOp::ExtractU16 => rows::row_of_extract_u16(sz, comps as u8, const_comp(sh, sh.instr_src(i, 1), 0)?)?,
                NirOp::ExtractU8 => rows::row_of_extract_u8(sz, comps as u8, const_comp(sh, sh.instr_src(i, 1), 0)?)?,
                NirOp::InsertU16 => rows::row_of_insert_u16(sz, comps as u8, const_comp(sh, sh.instr_src(i, 1), 0)?)?,
                _ => rows::row(op, sz, comps as u8, src_sz)?,
            };
            let mut s = [Src::NULL; 3];
            for (n, x) in s.iter_mut().enumerate().take(nsrc as usize) {
                *x = alu_src_index(cx, sh, i, n as u32, comps)?;
            }
            let t = emit::emit_nir(p, row, &s)?;
            rename(p, t, dst)?;
            cx.rec.rows |= emit::bit(row);
            Ok(())
        }
    }
}

/// emit.rs gives a row's value a new number; Mesa writes the row into the
/// def's (`bi_def_index`). Renames `t`, which only the row's own
/// instructions name, to `dst`.
fn rename(p: &mut Prog<'_>, t: u16, dst: u16) -> R<()> {
    let mut found = false;
    for ins in p.ins[..p.n].iter_mut() {
        for d in ins.dest[..ins.nd as usize].iter_mut() {
            if d.idx == Idx::Ssa(t, 0) {
                d.idx = Idx::Ssa(dst, 0);
                found = true;
            }
        }
        for s in ins.src[..ins.ns as usize].iter_mut() {
            if s.idx == Idx::Ssa(t, 0) {
                s.idx = Idx::Ssa(dst, 0);
            }
        }
    }
    if found {
        Ok(())
    } else {
        defect()
    }
}

/// The `res_handle` of a resource intrinsic and its split
/// (`pan_res_handle_get_table`, `_get_index`, pan_compiler.h:605-622).
fn res_handle(h: u64) -> (u32, u32) {
    ((h as u32) >> 24, (h as u32) & 0xff_ffff)
}

/// `va_is_valid_const_table` (valhall.h:145-149).
fn valid_const_table(t: u32) -> bool {
    t <= 11 || (60..=63).contains(&t)
}

/// `bi_emit_load_ubo` (:983-995) at a run-time offset: `bi_load_ubo_to`
/// (:869-884), on Valhall `LD_PKA` of `num_components * bit_size` bits
/// (`LD_PKA.i16` and `.i48` for an odd count of 16-bit components) at the
/// byte offset of source 1 in the block source 0 names, then the split of
/// its words. `bi_opt_push_ubo` leaves it (its offset is no constant), so
/// the program reads the block from memory.
fn emit_load_ubo_at(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId) -> R<()> {
    let d = sh.instr(i).def;
    let bits = u32::from(sh.def(d).comps) * u32::from(sh.def(d).bits);
    if bits == 0 || bits > 128 {
        return refuse("a load_ubo at a run-time offset of more than 128 bits");
    }
    let words = bits.div_ceil(32) as u8;
    let ld = Op::LdPka { words, half: bits % 32 != 0 };
    let block = src_index(sh, sh.instr_src(i, 0))?;
    let offset = src_index(sh, sh.instr_src(i, 1))?;
    let dst = def_index(sh, d)?;
    p.push(Ins::new(ld, &[Dest::ssa(dst)], &[offset, block])).map_err(full)?;
    cached_split_i32(p, cx, dst, usize::from(words))
}

/// `bi_emit_intrinsic` (:1579-2225): `load_ubo`, then the vertex
/// intrinsics or the fragment ones ([`emit_fs_intrinsic`]).
fn emit_intrinsic(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, op: NirIntrinsic, ncomp: u8) -> R<()> {
    let index = |x: NirIndex| sh.index(i, x).map_or(defect(), Ok);
    if sh.stage == Stage::Fragment && op != NirIntrinsic::LoadUbo {
        return emit_fs_intrinsic(p, cx, sh, i, op, ncomp);
    }
    match op {
        /* `bi_emit_load_attr` (:488-557), immediate form: the handle is
         * the base plus the constant offset (`bi_is_imm_desc_handle`,
         * :425-448); then `bi_copy_component` (:467-486) splits it */
        NirIntrinsic::LoadInput => {
            let d = sh.instr(i).def;
            if sh.def(d).bits != 32 || index(NirIndex::DestType)? != i32::from(super::alu_type::FLOAT | 32) {
                return refuse("a load_input other than float32");
            }
            if index(NirIndex::Component)? != 0 {
                return refuse("a load_input with a component offset");
            }
            let handle = index(NirIndex::Base)? as u64 + const_comp(sh, sh.instr_src(i, 0), 0)?;
            let (table, record) = res_handle(handle);
            /* LD_ATTR_IMM reads attribute table 1 (bir.rs `Op::LdAttrImm`) */
            if table != 1 || record >= 16 {
                return refuse("a load_input of a handle LD_ATTR_IMM does not take");
            }
            let dst = def_index(sh, d)?;
            let ld = Op::LdAttrImm { index: record as u8, vecsize: ncomp };
            p.push(Ins::new(ld, &[Dest::ssa(dst)], &[Src::of(Idx::Reg(60)), Src::of(Idx::Reg(61))])).map_err(full)?;
            cached_split_i32(p, cx, dst, usize::from(ncomp))?;
            /* the GL location: `VERT_ATTRIB_GENERIC0 + n` (shader_enums.h) */
            let loc = sh.io_semantics(i).map_or(defect(), Ok)?.location;
            let Some(loc) = loc.checked_sub(VERT_ATTRIB_GENERIC0) else {
                return refuse("a load_input of a fixed-function attribute");
            };
            let rec = &mut cx.rec;
            if !rec.attributes[..rec.nattr].iter().any(|a| a.0 == loc) {
                *rec.attributes.get_mut(rec.nattr).map_or(defect(), Ok)? = (loc, record as u8);
                rec.nattr += 1;
            }
            Ok(())
        }
        /* `bi_emit_load_ubo` (:983-995) as `bi_opt_push_ubo` leaves it
         * (bi_opt_push_ubo.c:184-202): the COLLECT of the words, then the
         * split of `bi_load_ubo_to` (:869-884) */
        NirIntrinsic::LoadUbo => {
            let d = sh.instr(i).def;
            let bits = sh.def(d).bits;
            /* a 64-bit load is two vec4 fp16 uniforms joined
             * (`nir_opt_load_store_vectorize` after
             * `nir_lower_mem_access_bit_sizes`, bifrost_nir.c:310 and
             * :1017, keeps at most four components: texture.format.a8_*'s
             * `u_colorScale` and `u_colorBias`, `64x2 load_ubo` read by
             * `unpack_64_4x16`): its words as any load's */
            if bits != 32 && bits != 16 && bits != 64 {
                return refuse("a load_ubo of 1 or 8 bits");
            }
            let block = const_comp(sh, sh.instr_src(i, 0), 0)?;
            let offset = match src_const(sh, sh.instr_src(i, 1)) {
                Some(_) => const_comp(sh, sh.instr_src(i, 1), 0)?,
                /* a uniform array's element at a run-time index
                 * (from_ir/uniform_index.rs): the load itself */
                None if block == UNIFORM_UBO => return emit_load_ubo_at(p, cx, sh, i),
                None => return refuse("a load_ubo at a run-time offset"),
            };
            if offset % 4 != 0 {
                return refuse("a load_ubo at an offset not of a word");
            }
            /* `bi_load_ubo_to` of `num_components * bit_size` bits, split
             * into its words (:869-884): two fp16 components a word */
            let n = (usize::from(sh.def(d).comps) * usize::from(bits)).div_ceil(32);
            /* `mem_vectorize_cb` joins no load past 128 bits
             * (bifrost_nir.c:190-198) */
            if n > 4 {
                return refuse("a load_ubo of more than 128 bits");
            }
            let mut words = [Src::NULL; 4];
            for (c, w) in words.iter_mut().enumerate().take(n) {
                *w = match (block, offset) {
                    (UNIFORM_UBO, _) => Src::of(Idx::Ubo { base: (offset / 4) as u16, comp: c as u8 }),
                    (SYSVAL_UBO, 0) => Src::of(Idx::Sysval(Sysval::ViewportScale, c as u8)),
                    (SYSVAL_UBO, 16) => Src::of(Idx::Sysval(Sysval::ViewportOffset, c as u8)),
                    _ => return refuse("a load_ubo of a block or sysval other than the uniforms and the viewport"),
                };
            }
            let dst = def_index(sh, d)?;
            p.push(Ins::new(Op::Collect, &[Dest::ssa(dst)], &words[..n])).map_err(full)?;
            cached_split_i32(p, cx, dst, n)
        }
        NirIntrinsic::LoadIdvsOutputBufIndexPan => {
            let dst = def_index(sh, sh.instr(i).def)?;
            mov_to(p, dst, Src::of(Idx::Reg(59)))
        }
        /* `bi_emit_lea_buf` (:615-643), immediate form */
        NirIntrinsic::LeaBufPan => {
            let (table, index) = res_handle(const_comp(sh, sh.instr_src(i, 0), 0)?);
            if !valid_const_table(table) || index >= 256 {
                return refuse("a lea_buf_pan of a handle LEA_BUF_IMM does not take");
            }
            let dst = def_index(sh, sh.instr(i).def)?;
            let at = src_index(sh, sh.instr_src(i, 1))?;
            let lea = Op::LeaBufImm { table: table as u8, index: index as u8 };
            p.push(Ins::new(lea, &[Dest::ssa(dst)], &[at])).map_err(full)?;
            cached_split_i32(p, cx, dst, 2)
        }
        /* `bi_emit_store` (:1099-1118) with `bi_addr_split` (:1036-1049) */
        NirIntrinsic::StoreGlobal | NirIntrinsic::StoreGlobalPsizPan => {
            if index(NirIndex::WriteMask)? != (1 << ncomp) - 1 {
                return refuse("a store_global with a partial write mask");
            }
            let data = sh.instr_src(i, 0);
            let op = match u32::from(ncomp) * u32::from(sh.def(sh.src_def(data)).bits) {
                32 => Op::StoreI32 { access: access(index(NirIndex::Access)?)? },
                16 => Op::StoreI16 { access: access(index(NirIndex::Access)?)? },
                _ => return refuse("a store_global of other than one 16-bit or 32-bit word"),
            };
            let addr_src = sh.instr_src(i, 1);
            if sh.def(sh.src_def(addr_src)).bits != 64 {
                return refuse("a store_global to a 32-bit address");
            }
            let addr = src_index(sh, addr_src)?;
            let v = addr.ssa_value().map_or(defect(), Ok)?;
            if cx.vec.as_slice().get(usize::from(v)).is_none_or(|e| e.1 == 0) {
                cached_split_i32(p, cx, v, 2)?;
            }
            let (lo, hi) = (cx.extract(addr, 0)?, cx.extract(addr, 1)?);
            let data = src_index(sh, data)?;
            p.push(Ins::new(op, &[], &[data, lo, hi])).map_err(full)?;
            note_store(cx, sh, i, op, addr_src);
            Ok(())
        }
        NirIntrinsic::LoadScratch | NirIntrinsic::StoreScratch => emit_scratch(p, cx, sh, i, op),
        /* a vertex cube look-up's coordinate: `bi_emit_intrinsic` emits
         * them in every stage (:2109-2137) */
        NirIntrinsic::CubefacePan | NirIntrinsic::CubeSselPan | NirIntrinsic::CubeTselPan => {
            emit_cube(p, cx, sh, i, op)
        }
        _ => refuse("an intrinsic other than the vertex ones of step 1"),
    }
}

/// `bi_emit_load` and `bi_emit_store` of the thread-local segment
/// (`BI_SEG_TL`, `VA_MEMORY_ACCESS_FORCE`, :1743-1750, :1081-1118), with
/// `bi_addr_split` (:1031-1049: a 32-bit offset, the high word zero) and
/// `bi_handle_segment` (:1051-1078): a constant offset that fits 16 bits
/// is the instruction's byte offset from `thread_local_pointer`, any other
/// one is added to the pointer's low word (`IADD.u32`); the high word is
/// the pointer's. A load's value is split into its words
/// (`bi_emit_cached_split`).
fn emit_scratch(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, op: NirIntrinsic) -> R<()> {
    let store = op == NirIntrinsic::StoreScratch;
    let addr_src = sh.instr_src(i, if store { 1 } else { 0 });
    if sh.def(sh.src_def(addr_src)).bits != 32 {
        return refuse("a scratch access at a 64-bit address");
    }
    let bits = if store {
        let data = sh.def(sh.src_def(sh.instr_src(i, 0)));
        if sh.index(i, NirIndex::WriteMask) != Some((1 << data.comps) - 1) {
            /* nir_lower_wrmasks makes the mask whole (:1101-1103) */
            return refuse("a store_scratch with a partial write mask");
        }
        u32::from(data.comps) * u32::from(data.bits)
    } else {
        let d = sh.def(sh.instr(i).def);
        u32::from(d.comps) * u32::from(d.bits)
    };
    if !matches!(bits, 16 | 32 | 48 | 64 | 96 | 128) {
        return refuse("a scratch access of other than 16, 32, 48, 64, 96 or 128 bits");
    }
    let tls = |hi| Src::of(Idx::Special(Special::ThreadLocalPointer, hi));
    let mut offset = 0i16;
    let lo = match src_index(sh, addr_src)?.idx {
        Idx::Const(c) if c as i32 == i32::from(c as i16) => {
            offset = c as i16;
            tls(false)
        }
        _ => {
            let a = src_index(sh, addr_src)?;
            let t = p.temp().map_err(full)?;
            p.push(Ins::new(Op::IaddU32, &[Dest::ssa(t)], &[tls(false), a])).map_err(full)?;
            Src::ssa(t)
        }
    };
    let bits = bits as u8;
    if store {
        let data = src_index(sh, sh.instr_src(i, 0))?;
        p.push(Ins::new(Op::StoreTls { bits, offset }, &[], &[data, lo, tls(true)])).map_err(full)?;
    } else {
        let dst = def_index(sh, sh.instr(i).def)?;
        p.push(Ins::new(Op::LoadTls { bits, offset }, &[Dest::ssa(dst)], &[lo, tls(true)])).map_err(full)?;
        cached_split_i32(p, cx, dst, usize::from(bits).div_ceil(32))?;
    }
    Ok(())
}

/// `bi_preload_reg` of a fragment shader (compiler.h:1202-1208): the
/// primitive flags (front facing in bit 0) and the pixel's integer
/// position, two 16-bit halves.
const PRELOAD_PRIMITIVE_FLAGS: u8 = 58;
const PRELOAD_POSITION_XY: u8 = 59;
/// `BI_PRELOAD_CENTROID_ID` (compiler.h:1218-1220): the source of a
/// varying load at the pixel's centre on v9+ (`bi_varying_src0_for_barycentric`,
/// bifrost_compile.c:351-353).
const PRELOAD_CENTROID_ID: u8 = 61;

/// `bi_emit_intrinsic` (:1579-2225), the fragment intrinsics of step 1's
/// class: the varyings (`load_var_buf_pan` at a constant offset, with
/// its `load_barycentric_pixel`), the coverage, `ATEST` and the `BLEND`
/// of each colour target. `load_ubo` is [`emit_intrinsic`]'s.
fn emit_fs_intrinsic(
    p: &mut Prog<'_>,
    cx: &mut Ctx<'_>,
    sh: &Shader,
    i: InstrId,
    op: NirIntrinsic,
    ncomp: u8,
) -> R<()> {
    let index = |x: NirIndex| sh.index(i, x).map_or(defect(), Ok);
    match op {
        /* "handled later via load_fs_input" (:1587-1592): the varying load
         * reads it ([`emit_load_var_buf`], [`emit_load_var_special`]),
         * whatever its interpolation mode (`bi_interp_for_intrinsic` and
         * `bi_varying_src0_for_barycentric` look at the intrinsic only,
         * :277-374; pan_nir_lower_noperspective_fs has done the rest) */
        NirIntrinsic::LoadBarycentricPixel => Ok(()),
        NirIntrinsic::LoadVarBufPan | NirIntrinsic::LoadVarBufFlatPan => emit_load_var_buf(p, cx, sh, i, op, ncomp),
        NirIntrinsic::LoadVarSpecialPan => emit_load_var_special(p, cx, sh, i, ncomp),
        /* "Vectorized load of the preloaded i16vec2" (:1945-1948): r59 */
        NirIntrinsic::LoadPixelCoord => {
            let dst = def_index(sh, sh.instr(i).def)?;
            mov_to(p, dst, Src::of(Idx::Reg(PRELOAD_POSITION_XY)))
        }
        /* `bi_icmp_i32_to(b, dst, primitive_flags, bi_zero(), BI_CMPF_EQ,
         * BI_RESULT_TYPE_M1)` (:2017-2029), the flags word whole on arch
         * 10: the row of `ieq_pan` (`ICMP_OR.u32.eq.m1 r58, 0, 0` after
         * va_lower_isel) */
        NirIntrinsic::LoadFrontFace => {
            let dst = def_index(sh, sh.instr(i).def)?;
            let row = emit::Row { op: emit::Alu::Icmp(Cmpf::Eq), bits: 32, width: 1 };
            let t = emit::emit_row(p, row, &[Src::of(Idx::Reg(PRELOAD_PRIMITIVE_FLAGS)), Src::of(Idx::Const(0))])?;
            rename(p, t, dst)?;
            cx.rec.rows |= emit::bit(row);
            Ok(())
        }
        /* `bi_discard_b32(b, src0)`, a 16-bit condition's low half
         * (:1979-1988) */
        NirIntrinsic::DemoteIf => {
            let c = sh.instr_src(i, 0);
            let cond = match sh.def(sh.src_def(c)).bits {
                32 => src_index(sh, c)?,
                16 => half(src_index(sh, c)?, false),
                _ => return refuse("a demote_if of a 1-bit or 8-bit condition"),
            };
            p.push(Ins::new(Op::DiscardB32, &[], &[cond])).map_err(full)?;
            Ok(())
        }
        /* `bi_discard_f32(b, bi_zero(), bi_zero(), BI_CMPF_EQ)` (:1990-1992) */
        NirIntrinsic::Demote => {
            let zero = Src::of(Idx::Const(0));
            p.push(Ins::new(Op::DiscardF32 { cmpf: Cmpf::Eq }, &[], &[zero, zero])).map_err(full)?;
            Ok(())
        }
        NirIntrinsic::Ddx | NirIntrinsic::Ddy => emit_derivative(p, sh, i, op),
        NirIntrinsic::CubefacePan | NirIntrinsic::CubeSselPan | NirIntrinsic::CubeTselPan => {
            emit_cube(p, cx, sh, i, op)
        }
        NirIntrinsic::LoadScratch | NirIntrinsic::StoreScratch => emit_scratch(p, cx, sh, i, op),
        /* `bi_mov_i32_to(b, dst, bi_preload(b, BI_PRELOAD_CUMULATIVE_COVERAGE))`
         * (:1622-1624): r60 */
        NirIntrinsic::LoadCumulativeCoveragePan => {
            let dst = def_index(sh, sh.instr(i).def)?;
            mov_to(p, dst, Src::of(Idx::Reg(60)))
        }
        /* the two words of `blend_descriptor_<rt>` collected (:1626-1631) */
        NirIntrinsic::LoadBlendDescriptorPan => {
            let rt = u8::try_from(index(NirIndex::Base)?).ok().filter(|&rt| rt < 8);
            let Some(rt) = rt else { return defect() };
            let dst = def_index(sh, sh.instr(i).def)?;
            let words = [
                Src::of(Idx::Special(Special::BlendDescriptor(rt), false)),
                Src::of(Idx::Special(Special::BlendDescriptor(rt), true)),
            ];
            collect_to(p, cx, dst, &words)
        }
        /* `bi_atest_to(b, dst, coverage, alpha, atest_datum)` (:1633-1645),
         * a 16-bit alpha's low half */
        NirIntrinsic::AtestPan => {
            let dst = def_index(sh, sh.instr(i).def)?;
            let coverage = src_index(sh, sh.instr_src(i, 0))?;
            let a = sh.instr_src(i, 1);
            let alpha = match sh.def(sh.src_def(a)).bits {
                16 => half(src_index(sh, a)?, false),
                32 => src_index(sh, a)?,
                _ => return defect(),
            };
            let datum = Src::of(Idx::Special(Special::AtestDatum, false));
            p.push(Ins::new(Op::Atest, &[Dest::ssa(dst)], &[coverage, alpha, datum])).map_err(full)?;
            Ok(())
        }
        NirIntrinsic::BlendPan => emit_blend(p, cx, sh, i),
        _ => refuse("an intrinsic other than the fragment ones of step 1"),
    }
}

/// `bi_emit_load_var_buf` (:719-811), the immediate form:
/// `LD_VAR_BUF_IMM` at the constant byte offset into 32-bit registers
/// (register format F32), `.store`, then split (`bi_split_def`,
/// :195-199). A smooth load (`load_var_buf_pan`) reads an fp32 varying
/// (`.src_f32`) at the centre through the preloaded r61; a flat one
/// (`load_var_buf_flat_pan`) reads a 32-bit varying as it is stored
/// (`.src_flat32`, whatever its base type: "the conversion is a no-op"),
/// its first source `bi_zero()`, and sets `uses_flat_shading`.
fn emit_load_var_buf(
    p: &mut Prog<'_>,
    cx: &mut Ctx<'_>,
    sh: &Shader,
    i: InstrId,
    op: NirIntrinsic,
    ncomp: u8,
) -> R<()> {
    let d = sh.instr(i).def;
    let flat = op == NirIntrinsic::LoadVarBufFlatPan;
    let src_type = sh.index(i, NirIndex::SrcType).map_or(defect(), Ok)?;
    let ty = super::AluType(src_type as u8);
    let src0 = if flat {
        /* `assert(base_type == nir_type_float || src_sz == sz)` (:758) */
        if sh.def(d).bits != 32 || ty.size() != 32 {
            return refuse("a load_var_buf_flat_pan other than of 32 bits into 32 bits");
        }
        Src::of(Idx::Const(0))
    } else {
        if sh.def(d).bits != 32 || ty != super::AluType::FLOAT32 {
            return refuse("a load_var_buf_pan other than of fp32 into fp32");
        }
        let bary = sh.def_instr(sh.src_def(sh.instr_src(i, 1)));
        if !matches!(sh.instr(bary).kind, Kind::Intrinsic { op: NirIntrinsic::LoadBarycentricPixel, .. }) {
            return refuse("a load_var_buf_pan of a barycentric other than load_barycentric_pixel");
        }
        Src::of(Idx::Reg(PRELOAD_CENTROID_ID))
    };
    let Some(_) = src_const(sh, sh.instr_src(i, 0)) else {
        return refuse("a load_var_buf_pan at a run-time offset");
    };
    let offset = const_comp(sh, sh.instr_src(i, 0), 0)?;
    /* the BIR's `LD_VAR_BUF_IMM` takes a byte offset below 256 */
    let Ok(offset) = u8::try_from(offset) else {
        return refuse("a load_var_buf_pan at an offset past 255");
    };
    let sem = sh.io_semantics(i).map_or(defect(), Ok)?;
    let Some(slot) = sem.location.checked_sub(super::io_vs::slot::VAR0) else {
        return refuse("a load_var_buf_pan of a slot before VARYING_SLOT_VAR0");
    };
    let dst = def_index(sh, d)?;
    let ld = Op::LdVarBufImmF32 { index: offset, vecsize: ncomp, flat };
    p.push(Ins::new(ld, &[Dest::ssa(dst)], &[src0])).map_err(full)?;
    cached_split_i32(p, cx, dst, usize::from(ncomp))?;
    let rec = &mut cx.fs;
    let load = FsLoad {
        slot,
        offset: u16::from(offset),
        comps: ncomp,
        read: sh.def_components_read(d) as u8,
        flat,
        src_type: ty.0,
    };
    *rec.loads.get_mut(rec.nload).map_or(refuse("more than 16 varying loads"), Ok)? = load;
    rec.nload += 1;
    rec.uses_flat_shading |= flat;
    Ok(())
}

/// `BI_VARYING_NAME_FRAG_Z`, `_FRAG_W` and `_POINT` (`enum
/// bi_varying_name`, the generated bi_opcodes.h), gl_FragCoord.z and .w
/// and gl_PointCoord (pan_nir_lower_var_special.c:17-26).
const VARYING_NAME_FRAG_Z: i32 = super::lower_frag_coord::BI_VARYING_NAME_FRAG_Z;
const VARYING_NAME_FRAG_W: i32 = super::lower_frag_coord::BI_VARYING_NAME_FRAG_W;
const VARYING_NAME_POINT: i32 = super::lower_frag_coord::BI_VARYING_NAME_POINT;

/// `bi_emit_load_var_special_pan` (:1419-1441): `LD_VAR_SPECIAL` of the
/// varying `flags` names, at the centre through r61 (its barycentric a
/// `load_barycentric_pixel`), register format F32, `.clobber`, then
/// `bi_emit_cached_split_i32`.
fn emit_load_var_special(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, ncomp: u8) -> R<()> {
    let d = sh.instr(i).def;
    let bary = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
    if !matches!(sh.instr(bary).kind, Kind::Intrinsic { op: NirIntrinsic::LoadBarycentricPixel, .. }) {
        return refuse("a load_var_special_pan of a barycentric other than load_barycentric_pixel");
    }
    let name = match sh.index(i, NirIndex::Flags) {
        Some(VARYING_NAME_FRAG_Z) => VaryingName::FragZ,
        Some(VARYING_NAME_FRAG_W) => VaryingName::FragW,
        Some(VARYING_NAME_POINT) => VaryingName::Point,
        Some(_) => return refuse("a load_var_special_pan of a varying other than frag_z, frag_w or point"),
        None => return defect(),
    };
    if sh.def(d).bits != 32 {
        return defect();
    }
    let dst = def_index(sh, d)?;
    let ld = Op::LdVarSpecialF32 { name, vecsize: ncomp };
    p.push(Ins::new(ld, &[Dest::ssa(dst)], &[Src::of(Idx::Reg(PRELOAD_CENTROID_ID))])).map_err(full)?;
    cached_split_i32(p, cx, dst, usize::from(ncomp))
}

/// `bi_emit_derivative` (:1506-1550) of `ddx` (axis 1) or `ddy` (axis 2),
/// the fine form ("plain ddx/ddy", :2140-2152) of one 16-bit or 32-bit
/// lane: `CLPER.i32.xor` of the neighbour, `FADD` of it and the negated
/// lane, then the sign fix, `LSHIFT_XOR` by the lane id's axis bit, unless
/// every use ignores the sign (`nir_def_all_uses_ignore_sign_bit`). That
/// the shader then needs its helper invocations is the shader info's
/// ([`FsInfo`]), not the selection's.
fn emit_derivative(p: &mut Prog<'_>, sh: &Shader, i: InstrId, op: NirIntrinsic) -> R<()> {
    let d = sh.instr(i).def;
    let sz = sh.def(d).bits;
    if !matches!(sz, 16 | 32) || sh.def(d).comps != 1 {
        return refuse("a derivative of other than one 16-bit or 32-bit lane");
    }
    let (fadd, lshift_xor) =
        if sz == 16 { (Op::FaddV2f16, Op::LshiftXorV2i16) } else { (Op::FaddF32, Op::LshiftXorI32) };
    let axis: u8 = if op == NirIntrinsic::Ddx { 1 } else { 2 };
    let imm = |v: u8| Src::of(Idx::Const(u32::from(v)));
    let dst = def_index(sh, d)?;
    let left = src_index(sh, sh.instr_src(i, 0))?;
    let right = p.temp().map_err(full)?;
    p.push(Ins::new(Op::Clper, &[Dest::ssa(right)], &[left, imm(axis)])).map_err(full)?;
    let difference = [Src::ssa(right), Src { neg: !left.neg, ..left }];
    if all_uses_ignore_sign_bit(sh, d) {
        p.push(Ins::new(fadd, &[Dest::ssa(dst)], &difference)).map_err(full)?;
        return Ok(());
    }
    let res = p.temp().map_err(full)?;
    p.push(Ins::new(fadd, &[Dest::ssa(res)], &difference)).map_err(full)?;
    let mut lane = Src::of(Idx::Special(Special::LaneId, false));
    if axis == 2 {
        let t = p.temp().map_err(full)?;
        let mask = Src::of(Idx::Const(2));
        p.push(Ins::new(Op::LshiftAndI32, &[Dest::ssa(t)], &[lane, mask, imm(0)])).map_err(full)?;
        lane = Src::ssa(t);
    }
    if sz == 16 {
        lane = half(lane, false);
    }
    /* sz - ffs(axis) */
    let shift = imm(sz - axis);
    p.push(Ins::new(lshift_xor, &[Dest::ssa(dst)], &[lane, Src::ssa(res), shift])).map_err(full)?;
    Ok(())
}

/// `nir_def_all_uses_ignore_sign_bit` (nir.c:1893-1918): every use is an
/// `fabs`, or a multiplication's (`fmul`, `nir_alu_instr_is_mul_add`)
/// factor where both factors are the same (`a * a`).
pub(super) fn all_uses_ignore_sign_bit(sh: &Shader, d: DefId) -> bool {
    for u in sh.foreach_use_including_if(d) {
        let super::Parent::Instr(user) = sh.src_parent(u) else { return false };
        let Kind::Alu { op, .. } = sh.instr(user).kind else { return false };
        match op {
            NirOp::Fabs => continue,
            NirOp::Fmul | NirOp::Ffma | NirOp::FfmaWeak | NirOp::Fmad => {
                let factor = (0..2).any(|n| sh.instr_src(user, n) == u);
                if factor && alu_srcs_equal(sh, user, 0, 1) {
                    continue;
                }
            }
            _ => {}
        }
        return false;
    }
    true
}

/// `nir_alu_srcs_equal` (nir_instr_set.c) of two sources of one ALU
/// instruction: the same def, the same swizzle over the components read.
fn alu_srcs_equal(sh: &Shader, alu: InstrId, a: u32, b: u32) -> bool {
    let (sa, sb) = (sh.instr_src(alu, a), sh.instr_src(alu, b));
    let n = sh.ssa_alu_instr_src_components(alu, a) as usize;
    sh.src_def(sa) == sh.src_def(sb) && sh.src_swizzle(sa)[..n] == sh.src_swizzle(sb)[..n]
}

/// `blend_pan` (:1658-1709): `BLEND` of the colour, the coverage `ATEST`
/// wrote and the target's descriptor words, the register format the
/// colour's type's (`bi_reg_fmt_for_nir`, :384-401), two staging
/// registers for 16 bits a component and four for 32. With a colour target
/// past the first written, the colour is copied first ("BLEND inputs are
/// precoloured to R0-R3").
fn emit_blend(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId) -> R<()> {
    let coverage = src_index(sh, sh.instr_src(i, 0))?;
    let desc = src_index(sh, sh.instr_src(i, 1))?;
    let rgba_src = sh.instr_src(i, 2);
    let mut rgba = src_index(sh, rgba_src)?;
    let ty = sh.index(i, NirIndex::SrcType).map_or(defect(), Ok)?;
    let (fmt, size) = match ty {
        t if t == i32::from(super::alu_type::FLOAT | 16) => (RegFmt::F16, 16),
        t if t == i32::from(super::alu_type::FLOAT | 32) => (RegFmt::F32, 32),
        t if t == i32::from(super::alu_type::UINT | 32) => (RegFmt::U32, 32),
        _ => return refuse("a blend_pan of a colour other than fp16, fp32 or uint32"),
    };
    if sh.def(sh.src_def(rgba_src)).comps != 4 || u32::from(sh.def(sh.src_def(rgba_src)).bits) != size {
        return refuse("a blend_pan of other than four components of its type's size");
    }
    let sem = sh.io_semantics(i).map_or(defect(), Ok)?;
    let rt = sem.location.wrapping_sub(super::io_fs::FRAG_RESULT_DATA0);
    if rt >= 8 {
        return defect();
    }
    if cx.copy_colour {
        let t = p.temp().map_err(full)?;
        make_vec_bits_to(p, cx, t, &[rgba; 4], &[0, 1, 2, 3], size)?;
        rgba = Src::ssa(t);
    }
    let (lo, hi) = (cx.extract(desc, 0)?, cx.extract(desc, 1)?);
    let sr_count = if size <= 16 { 2 } else { 4 };
    let t = p.temp().map_err(full)?;
    let blend = Op::Blend { sr_count, fmt };
    p.push(Ins::new(blend, &[Dest::ssa(t)], &[rgba, coverage, lo, hi, Src::NULL])).map_err(full)?;
    let rec = &mut cx.fs;
    rec.colour_outputs |= 1 << rt;
    if rt == 0 {
        rec.colour_f16 = size == 16;
    }
    Ok(())
}

/// A cube look-up's coordinate intrinsics (bifrost_compile.c:2109-2137),
/// each source as `bi_src_index` gives it: `cubeface_pan`'s
/// `CUBEFACE1` (the largest coordinate) and `CUBEFACE2_V9` (the face) on
/// arch 9 and later, collected (`bi_collect_v2i32_to`); `cube_ssel_pan`'s
/// `CUBE_SSEL` and `cube_tsel_pan`'s `CUBE_TSEL`. Their rows are emit.rs's.
fn emit_cube(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, op: NirIntrinsic) -> R<()> {
    let dst = def_index(sh, sh.instr(i).def)?;
    let mut s = [Src::NULL; 3];
    for (n, x) in s.iter_mut().enumerate() {
        *x = src_index(sh, sh.instr_src(i, n as u32))?;
    }
    let mut one = |p: &mut Prog<'_>, alu| -> R<u16> {
        let row = emit::Row { op: alu, bits: 32, width: 1 };
        cx.rec.rows |= emit::bit(row);
        Ok(emit::emit_row(p, row, &s)?)
    };
    match op {
        NirIntrinsic::CubefacePan => {
            let max_xyz = one(p, emit::Alu::Cubeface1)?;
            let inf_face = one(p, emit::Alu::Cubeface2)?;
            collect_to(p, cx, dst, &[Src::ssa(max_xyz), Src::ssa(inf_face)])
        }
        NirIntrinsic::CubeSselPan => {
            let t = one(p, emit::Alu::CubeSsel)?;
            rename(p, t, dst)
        }
        NirIntrinsic::CubeTselPan => {
            let t = one(p, emit::Alu::CubeTsel)?;
            rename(p, t, dst)
        }
        _ => defect(),
    }
}

/// `struct pan_va_tex_flags` (pan_nir.h:236-248), the look-up's
/// `backend_flags` as `va_lower_tex` sets them. Its `skip` bit is not read
/// at selection (`bi_tex_single_to` takes none; the BIR's helper analysis
/// sets the instruction's).
mod tex_flags {
    pub const WIDE_INDICES: u32 = 1 << 1;
    pub const ARRAY_ENABLE: u32 = 1 << 2;
    pub const TEXEL_OFFSET: u32 = 1 << 3;
    pub const COMPARE_ENABLE: u32 = 1 << 4;
    pub const LOD_MODE_SHIFT: u32 = 5;
    pub const LOD_MODE_MASK: u32 = 7;
}

/// `enum bi_va_lod_mode` (bifrost/ISA.xml:8542-8548 `va_lod_mode`).
const VA_LOD_MODE_ZERO_LOD: u32 = 0;
const VA_LOD_MODE_COMPUTED_LOD: u32 = 1;
const VA_LOD_MODE_EXPLICIT: u32 = 2;
const VA_LOD_MODE_COMPUTED_BIAS: u32 = 3;

/// `PAN_TABLE_SAMPLER` and `PAN_TABLE_TEXTURE`, the descriptor tables of a
/// look-up's handle (`va_tex_handle`, pan_nir_lower_tex.c:723-745).
const PAN_TABLE_SAMPLER: u32 = 3;
const PAN_TABLE_TEXTURE: u32 = 4;

/// The texture and sampler of a narrow handle word (`va_tex_handle`:
/// `tex_table << 27 | tex_index << 16 | samp_table << 11 | samp_index`),
/// each a descriptor index of the stage's table; None for a handle of
/// other tables.
fn tex_handle_indices(h: u32) -> Option<(u32, u32)> {
    let (tex_table, tex_index) = (h >> 27, (h >> 16) & 0x7ff);
    let (samp_table, samp_index) = ((h >> 11) & 0x1f, h & 0x7ff);
    (tex_table == PAN_TABLE_TEXTURE && samp_table == PAN_TABLE_SAMPLER).then_some((tex_index, samp_index))
}

/// `bi_emit_tex_valhall` (bifrost_compile.c:3488-3574) of a look-up as
/// `va_lower_tex` leaves it (pan_nir_lower_tex.c:801-952): the handle's
/// two words, the staging words of `backend1` and `backend2` collected,
/// `TEX_SINGLE` (`tex`, `txb`, `txl`, `txd`) or `TEX_FETCH` (`txf`,
/// `txf_ms`; [`LodMode::Fetch`]) at the flags' level mode and the
/// dimension `valhall_tex_dimension` gives (:3461-3486), the texels read
/// (`nir_def_components_read`) split into their words and made the def's
/// vector by `bi_make_vec_to`. The register format is the dest type's
/// (`bi_reg_fmt_for_nir`): 16 bits wide for `float16`, 32 for `float32`,
/// `int32` and `uint32` (va_pack.c:1046-1047 packs only the width).
///
/// The BIR's `TEX_SINGLE` has no gradient, gather or offset form and
/// takes the handle's narrow word only: a look-up in another form is
/// refused by name, as a 2D array or 3D one (no reference yet) is. A
/// vertex shader's look-up is selected as a fragment shader's
/// (`bi_emit_tex_valhall` does not read the stage): `va_lower_tex` gives
/// it the zero level (the stage has no derivatives), and the BIR's helper
/// analysis, which sets `skip`, runs on fragment shaders only
/// (tools/mali/testdata/deqp_fscubeharn_*_both, `.zero`, no `.skip`).
fn emit_tex(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, n: u32) -> R<()> {
    let tex = *sh.tex(n);
    let (mut tex_h, mut sr0, mut sr1) = (None, None, None);
    for s in sh.instr_srcs(i) {
        let d = sh.src_def(s);
        match sh.src_tex_type(s) {
            TexSrcType::TextureHandle => tex_h = Some(d),
            TexSrcType::Backend1 => sr0 = Some(d),
            TexSrcType::Backend2 => sr1 = Some(d),
            _ => {
                return refuse(
                    "a texture source other than the handle and the staging words (va_lower_tex leaves none)",
                )
            }
        }
    }
    let (Some(tex_h), Some(sr0)) = (tex_h, sr0) else {
        return refuse("a texture look-up without its handle or its staging words");
    };
    let flags = tex.backend_flags;
    let lod_mode = flags >> tex_flags::LOD_MODE_SHIFT & tex_flags::LOD_MODE_MASK;
    if flags & tex_flags::WIDE_INDICES != 0 {
        return refuse("a texture look-up with wide indices (a handle at run time)");
    }
    if flags & tex_flags::TEXEL_OFFSET != 0 {
        return refuse("a texture look-up with a texel offset");
    }
    /* the op and the level mode (:3526-3540) */
    let fetch = match tex.op {
        TexOp::Tex | TexOp::Txb | TexOp::Txl | TexOp::Txd => false,
        TexOp::Txf | TexOp::TxfMs => true,
        TexOp::Tg4 => return refuse("a texture gather (tg4: TEX_GATHER)"),
        _ => return refuse("a texture op other than tex, txb, txl, txd, txf and txf_ms"),
    };
    let lod = match (fetch, lod_mode) {
        (true, _) => LodMode::Fetch,
        (false, VA_LOD_MODE_ZERO_LOD) => LodMode::Zero,
        (false, VA_LOD_MODE_COMPUTED_LOD) => LodMode::Computed,
        (false, VA_LOD_MODE_EXPLICIT) => LodMode::Explicit,
        (false, VA_LOD_MODE_COMPUTED_BIAS) => LodMode::ComputedBias,
        (false, _) => return refuse("a texture look-up at a gradient descriptor's level (grdesc)"),
    };
    let shadow = flags & tex_flags::COMPARE_ENABLE != 0;
    if shadow && fetch {
        return defect();
    }
    /* `valhall_tex_dimension` (:3461-3486); the BIR has 2D arrays and 3D
     * textures, but no reference the selection reads has one (texmore_48
     * and texmore_206_* stop at their load_ssbo), so they are refused */
    let array = flags & tex_flags::ARRAY_ENABLE != 0;
    let dim = match (tex.dim, array) {
        (SamplerDim::D2, false) => TexDim::D2,
        (SamplerDim::Cube, false) => TexDim::Cube,
        /* not Mesa's: a cube read as the 2D array of its six faces, its
         * layer staged after S and T (pan_lower_tex.rs `cube_as_layers`) */
        (SamplerDim::Cube, true) if !tex.is_array => TexDim::D2Array,
        (SamplerDim::D2, true) | (SamplerDim::D3, false) => {
            return refuse("a 2D array or 3D look-up (no reference checks it yet)")
        }
        _ => return refuse("a texture look-up of a dimension other than 2D, 2D array, 3D and cube"),
    };
    let (f16, bits) = match tex.dest_type {
        AluType::FLOAT16 => (true, 16u32),
        AluType::FLOAT32 | AluType::INT32 | AluType::UINT32 => (false, 32),
        _ => return refuse("a texture look-up into other than float16, float32, int32 or uint32"),
    };
    let d = sh.instr(i).def;
    if u32::from(sh.def(d).bits) != bits {
        return defect();
    }
    /* the handle: a constant pair, its narrow word 0 */
    let h = src_handle(sh, tex_h)?;
    let Some((texture, sampler)) = tex_handle_indices(h.0) else {
        return refuse("a texture handle of other than the texture and sampler tables");
    };
    if h.1 != 0 {
        return refuse("a texture handle with a narrow level or offset");
    }
    if texture >= 64 || sampler >= 64 {
        return refuse("a texture or sampler descriptor index past 63");
    }
    let mask = sh.def_components_read(d) as u8;
    if mask == 0 {
        return refuse("a texture look-up whose texels are not read");
    }
    let handle = Src::ssa(def_index(sh, tex_h)?);
    let (src0, src1) = (cx.extract(handle, 0)?, cx.extract(handle, 1)?);
    /* the staging words (:3510-3519) */
    let mut sr_comps = [Src::NULL; 8];
    let mut sr_count = 0;
    for v in [Some(sr0), sr1].into_iter().flatten() {
        if sh.def(v).bits != 32 {
            return refuse("texture staging words of other than 32 bits");
        }
        let idx = Src::ssa(def_index(sh, v)?);
        for c in 0..usize::from(sh.def(v).comps) {
            *sr_comps.get_mut(sr_count).map_or(defect(), Ok)? = cx.extract(idx, c)?;
            sr_count += 1;
        }
    }
    if sr_count > 4 {
        return refuse("more than four texture staging words");
    }
    let sr = p.temp().map_err(full)?;
    collect_to(p, cx, sr, &sr_comps[..sr_count])?;
    let dest = p.temp().map_err(full)?;
    let op = Op::TexSingle { sr_count: sr_count as u8, mask, f16, skip: false, lod, dim, shadow };
    p.push(Ins::new(op, &[Dest::ssa(dest)], &[Src::ssa(sr), src0, src1])).map_err(full)?;
    /* `bi_emit_cached_split` of the texels read, then the def's vector
     * from them (:3561-3573) */
    let words = (mask.count_ones() * bits).div_ceil(32);
    cached_split_i32(p, cx, dest, words as usize)?;
    let comps = usize::from(sh.def(d).comps);
    let mut channel = [0u8; 4];
    for (c, ch) in channel.iter_mut().enumerate().take(comps) {
        if mask & (1 << c) != 0 {
            *ch = (mask & ((1 << c) - 1)).count_ones() as u8;
        }
    }
    make_vec_bits_to(p, cx, def_index(sh, d)?, &[Src::ssa(dest); 4][..comps], &channel[..comps], bits)?;
    let rec = &mut cx.fs;
    rec.textures |= 1 << texture;
    if tex.dim == SamplerDim::Cube {
        rec.cube_textures |= 1 << texture;
    }
    if dim == TexDim::D2Array {
        rec.cube_layers |= 1 << texture;
    }
    if !fetch {
        rec.samplers |= 1 << sampler;
    }
    Ok(())
}

/// The two words of a look-up's handle, which must be a `load_const` of
/// two 32-bit components (`va_tex_handle`'s narrow handle).
fn src_handle(sh: &Shader, d: DefId) -> R<(u32, u32)> {
    let i = sh.def_instr(d);
    if !matches!(sh.instr(i).kind, Kind::LoadConst { .. }) || sh.def(d).bits != 32 || sh.def(d).comps != 2 {
        return refuse("a texture handle at run time");
    }
    let v = sh.const_values(i);
    Ok((v[0] as u32, v[1] as u32))
}

/// `va_memory_access_from_nir` (:1567-1576): the stream of a store; a
/// store with neither is not a vertex output.
fn access(a: i32) -> R<Access> {
    if a & ACCESS_ISTREAM_PAN != 0 {
        Ok(Access::Istream)
    } else if a & ACCESS_ESTREAM_PAN != 0 {
        Ok(Access::Estream)
    } else {
        refuse("a store_global that is not a vertex output (no stream)")
    }
}

/// The byte a store's address is past its `lea_buf_pan`:
/// `pack_64_2x32(lea)` is 0, `iadd(c, pack_64_2x32(lea))` is `c`
/// (pan_nir_lower_vs_outputs.c:57-103). None for another form.
fn store_offset(sh: &Shader, addr: SrcId) -> Option<u64> {
    let i = sh.def_instr(sh.src_def(addr));
    match sh.instr(i).kind {
        Kind::Alu { op: NirOp::Pack64_2x32, .. } => Some(0),
        Kind::Alu { op: NirOp::Iadd, .. } => {
            let c = sh.instr_src(i, 0);
            let base = sh.def_instr(sh.src_def(sh.instr_src(i, 1)));
            let packed = matches!(sh.instr(base).kind, Kind::Alu { op: NirOp::Pack64_2x32, .. });
            src_const(sh, c).filter(|_| packed).and_then(|k| sh.const_values(k).first().copied())
        }
        _ => None,
    }
}

/// The record's note of an output store.
fn note_store(cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, op: Op, addr: SrcId) {
    if matches!(sh.instr(i).kind, Kind::Intrinsic { op: NirIntrinsic::StoreGlobalPsizPan, .. }) {
        cx.rec.psiz = true;
        return;
    }
    let Some(word) = store_offset(sh, addr).map(|b| b / 4) else { return };
    match op {
        Op::StoreI32 { access: Access::Istream } if word < 8 => cx.rec.position |= 1 << word,
        Op::StoreI32 { access: Access::Estream } if word < 64 => cx.rec.generic |= 1 << word,
        _ => {}
    }
}

/// The selection is Valhall's: a shader the pipeline lowered for an arch
/// below 9 (Bifrost's NIR, [`Shader::lowered_for`]) has no back end here.
fn valhall_nir(sh: &Shader) -> R<()> {
    match sh.lowered_for {
        Some(arch) if arch < 9 => refuse("a shader lowered for Bifrost (arch below 9): no Bifrost back end"),
        _ => Ok(()),
    }
}

/// Select one vertex variant (bifrost_compile.c:4409-4429, [`emit_body`]):
/// `sh` is the variant's NIR at selection. The BIR goes into `p`, which
/// must be empty; the record's facts are returned. The variant's uniform
/// block is [`ubo_layout`]'s, which `finish_passes_nir` (mod.rs) takes
/// with `p`. Mesa compiles the two IDVS variants from one NIR, cloned with
/// `load_shader_output_pan` inlined (bifrost_compile.c:4374-4400); that
/// clone is the pipeline's (step S7): here each variant's NIR is given as
/// Mesa prints it. Mesa selects a vertex variant's control flow as a
/// fragment shader's: nothing between the print and the passes after
/// selection reads the stage, and the passes that do
/// (`bi_analyze_helper_requirements` and the Valhall flow passes) take
/// `finish_passes_nir`'s `fragment`.
pub fn vs_variant(p: &mut Prog<'_>, sh: &mut Shader, scratch: &Arena<'_>) -> R<VsRecord> {
    if sh.stage != Stage::Vertex {
        return refuse("a stage other than the vertex shader");
    }
    valhall_nir(sh)?;
    let mut cx = Ctx {
        vec: AVec::new(),
        scratch,
        rec: VsRecord::NONE,
        fs: FsRecord::NONE,
        copy_colour: false,
        break_block: None,
    };
    emit_body(p, &mut cx, sh)?;
    numbered_attributes(&mut cx.rec, sh)?;
    /* the look-ups' descriptors, which `emit_tex` notes in either stage */
    let FsRecord { textures, samplers, cube_textures, cube_layers, .. } = cx.fs;
    Ok(VsRecord { textures, samplers, cube_textures, cube_layers, ..cx.rec })
}

/// The records of the attributes the link numbered whose load is gone by
/// selection: a location Mesa numbers takes its vertex element and its
/// Attribute descriptor even when a later fold removes its only load
/// (docs/notes/mali-builtin-inputs.md, "Attribute records";
/// tools/mali/testdata/vsattr_latefold's `d`, the second of three
/// descriptors in Mesa's draw). st/mesa makes vertex element `i` from the
/// `i`-th location in `inputs_read` (st_atom_array.cpp), which is the
/// numbering `nir_unlower_io_to_vars` leaves as each input variable's
/// `driver_location`; those variables stay in the shader to selection, one
/// per location. A location a load already listed keeps its entry.
fn numbered_attributes(rec: &mut VsRecord, sh: &Shader) -> R<()> {
    for k in 0..sh.num_vars() {
        let v = sh.var(super::VarId(k));
        if v.mode != super::mode::SHADER_IN {
            continue;
        }
        let Some(loc) = u8::try_from(v.location).ok().and_then(|l| l.checked_sub(VERT_ATTRIB_GENERIC0)) else {
            return refuse("an input variable of a fixed-function attribute");
        };
        let Ok(record) = u8::try_from(v.driver_location) else {
            return refuse("an input variable past the attribute records");
        };
        if usize::from(record) >= MAX_ATTRIBUTES {
            return refuse("an input variable past the attribute records");
        }
        if !rec.attributes[..rec.nattr].iter().any(|a| a.0 == loc) {
            *rec.attributes.get_mut(rec.nattr).map_or(refuse("more attribute records than kept"), Ok)? = (loc, record);
            rec.nattr += 1;
        }
    }
    Ok(())
}

/// The record of a fragment shader, from its NIR at selection
/// (docs/notes/mali-shader-nir.md, section 6.2 item 5): what the old
/// path's `MaliShader` takes for a fragment stage (`varyings`,
/// `colour_outputs`, `colour_f16`, `rows`), as the NIR has it. The NIR
/// names a varying by its slot after the link's compaction
/// (`nir_opt_varyings`), not by its GL location: which location a slot
/// holds is the link's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FsRecord {
    /// The varying loads, in program order.
    pub loads: [FsLoad; MAX_FS_LOADS],
    pub nload: usize,
    /// The colour targets written, bit i = target i (`blend_pan`'s
    /// `FRAG_RESULT_DATA0 + i`; `MaliShader::colour_outputs`).
    pub colour_outputs: u32,
    /// Target 0 is written as fp16 (`blend[0].type`; `MaliShader::colour_f16`).
    pub colour_f16: bool,
    /// The rows of emit.rs the shader selected ([`emit::bit`]).
    pub rows: u128,
    /// The program may discard: `info.fs.can_discard`, the shader info's
    /// `uses_discard` (pan_compiler.c:255; `MaliShader::can_discard`).
    pub can_discard: bool,
    /// The quads need their helper invocations: `contains_barrier`, which
    /// takes the shader info's `needs_coarse_quad_helper_invocations`
    /// (pan_compiler.c:276; the descriptor's "Requires helper threads",
    /// `MaliShader::helper_threads`).
    pub helper_threads: bool,
    /// A varying is loaded flat (`info.bifrost->uses_flat_shading`,
    /// bifrost_compile.c:745-747; the driver then allows no rotating
    /// primitives, pan_cmdstream.h:311-317).
    pub uses_flat_shading: bool,
    /// The texture descriptors the look-ups read, bit i = index i of the
    /// stage's texture table (each look-up's handle, `va_tex_handle`,
    /// pan_nir_lower_tex.c:723-745). The index is Mesa's sampler index,
    /// which numbers the samplers the linked program reads; which sampler
    /// uniform (and so which unit) it is, is the link's, as a varying's
    /// slot is ([`FsLoad::slot`]).
    pub textures: u64,
    /// The sampler descriptors the look-ups read, bit i = index i of the
    /// stage's sampler table (a fetch, `txf`, reads none:
    /// `nir_tex_instr_need_sampler`).
    pub samplers: u64,
    /// The textures read as a cube map (`TEX_SINGLE ... .cube`), bit i =
    /// texture descriptor i: the draw must bind a cube map there
    /// (`MaliShader::cube_samplers`).
    pub cube_textures: u64,
    /// The cube maps of [`FsRecord::cube_textures`] read as the 2D array of
    /// their six faces (`TEX_SINGLE ... .2d.array_enable`, a vertex
    /// shader's in a build that reports ES 2.0, pan_lower_tex.rs
    /// `cube_as_layers`): the draw binds that view of the cube
    /// (`MaliShader::cube_layers`).
    pub cube_layers: u64,
}

/// The varying loads a fragment shader's record holds.
pub const MAX_FS_LOADS: usize = 16;

/// One `load_var_buf_pan` or `load_var_buf_flat_pan`: its slot (`io
/// location` past `VARYING_SLOT_VAR0`), its byte offset in the varying
/// buffer, the 32-bit components it loads and those the program reads
/// (bit k: component k), whether it is flat, and its `src_type` (the
/// `nir_alu_type` the varying layout's format gives the slot,
/// `pan_varying_collect_formats` before pan_nir_lower_fs_inputs: `float32`
/// for a smooth load, the varying's own type for a flat one).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FsLoad {
    pub slot: u8,
    pub offset: u16,
    pub comps: u8,
    pub read: u8,
    pub flat: bool,
    pub src_type: u8,
}

impl FsLoad {
    pub const NONE: FsLoad = FsLoad { slot: 0, offset: 0, comps: 0, read: 0, flat: false, src_type: 0 };
}

impl FsRecord {
    pub const NONE: FsRecord = FsRecord {
        loads: [FsLoad::NONE; MAX_FS_LOADS],
        nload: 0,
        colour_outputs: 0,
        colour_f16: false,
        rows: 0,
        can_discard: false,
        helper_threads: false,
        uses_flat_shading: false,
        textures: 0,
        samplers: 0,
        cube_textures: 0,
        cube_layers: 0,
    };
}

/// Select a fragment shader (bifrost_compile.c:4409-4429: `emit_cf_list`
/// of the body, then `bi_emit_phis_deferred`): `sh` is its NIR at
/// selection, and `info` its
/// shader info: `outputs_written` (bit `FRAG_RESULT_DATAi` for each target
/// the shader writes; `nir_lower_fragcolor` sets all eight for
/// gl_FragColor), and the two facts the record takes as they are
/// (`uses_discard`, `needs_coarse_quad_helper_invocations`). The BIR goes
/// into `p`, which must be empty; the record is returned. The uniform
/// block is [`ubo_layout`]'s, which `finish_passes_nir` takes with `p`
/// (`fragment` true).
pub fn fs_variant(p: &mut Prog<'_>, sh: &mut Shader, info: &FsInfo, scratch: &Arena<'_>) -> R<FsRecord> {
    if sh.stage != Stage::Fragment {
        return refuse("a stage other than the fragment shader");
    }
    valhall_nir(sh)?;
    let copy_colour = info.outputs_written >> (super::io_fs::FRAG_RESULT_DATA0 + 1) != 0;
    let mut cx =
        Ctx { vec: AVec::new(), scratch, rec: VsRecord::NONE, fs: FsRecord::NONE, copy_colour, break_block: None };
    emit_body(p, &mut cx, sh)?;
    cx.fs.rows = cx.rec.rows;
    cx.fs.can_discard = info.uses_discard;
    cx.fs.helper_threads = info.needs_coarse_quad_helper_invocations;
    Ok(cx.fs)
}

/// The body of `bi_compile_variant_nir`'s function loop
/// (bifrost_compile.c:4418-4429), which is the same for every stage: the
/// blocks and the defs numbered, one BIR block per NIR block but the end
/// block, `emit_cf_list` of the body and `bi_emit_phis_deferred`; then the
/// preloaded registers moved at the start ([`select::preloads`]).
fn emit_body(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &mut Shader) -> R<()> {
    sh.index_blocks();
    sh.index_ssa_defs();
    p.ssa_alloc = u16::try_from(sh.imp.ssa_alloc).map_err(|_| PassError::Mali(MaliError::ValueTableFull))?;
    /* the defs' entries of the collect cache, at once */
    let defs = usize::from(p.ssa_alloc);
    cx.vec.reserve(cx.scratch, defs).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    for _ in 1..sh.block(sh.imp.end_block).index {
        p.new_block().map_err(full)?;
    }
    emit_cf_list(p, cx, sh, sh.imp.body)?;
    emit_phis_deferred(p, sh)?;
    select::preloads(p)?;
    Ok(())
}

/// The BIR block of NIR block `b`: its `nir_index_blocks` index. Mesa
/// lays the blocks out in the order `emit_block` meets them
/// (bifrost_compile.c:3679-3680), which is the NIR's program order, and
/// every block `emit_if` and `emit_loop` create ahead (`after_block`,
/// `continue_block`, `break_block`) is taken by the NIR block that comes
/// next, so the two numberings agree.
fn bir_block(sh: &Shader, b: super::BlockId) -> u8 {
    sh.block(b).index as u8
}

/// `emit_cf_list` (bifrost_compile.c:3771-3801): each node of `l` in
/// order.
fn emit_cf_list(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, l: super::CfList) -> R<()> {
    let mut c = l.first;
    while !c.is_none() {
        match sh.cf(c).kind {
            super::CfKind::Block(b) => emit_block(p, cx, sh, b)?,
            super::CfKind::If { .. } => emit_if(p, cx, sh, c)?,
            super::CfKind::Loop { .. } => emit_loop(p, cx, sh, c)?,
        }
        c = sh.cf(c).next;
    }
    Ok(())
}

/// The BIR block of the NIR block after the `if` or loop `c`.
fn block_after(sh: &Shader, c: super::CfId) -> R<u8> {
    match sh.cf(sh.cf(c).next).kind {
        super::CfKind::Block(b) => Ok(bir_block(sh, b)),
        _ => defect(),
    }
}

/// `emit_if` (bifrost_compile.c:3696-3735): `BRANCHZ.i16.eq` of the
/// condition's low half to the else side's first block, both sides, a
/// jump from the then side's last block to the block after, and the edges
/// in Mesa's order: the then side's end and the else side's end into the
/// block after, the block before into the else side (the branch) and into
/// the then side (the fall-through).
fn emit_if(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, c: super::CfId) -> R<()> {
    let super::CfKind::If { cond, then_list, else_list, .. } = sh.cf(c).kind else { return defect() };
    let before = p.cur;
    let ib = sh.if_blocks(c);
    let (then_block, else_block) = (bir_block(sh, ib.first_then), bir_block(sh, ib.first_else));
    let cond = half(src_index(sh, cond)?, false);
    p.push(Ins::new(Op::Branchz { target: else_block, eq: true }, &[], &[cond])).map_err(full)?;
    emit_cf_list(p, cx, sh, then_list)?;
    let end_then = p.cur;
    emit_cf_list(p, cx, sh, else_list)?;
    let end_else = p.cur;
    let after = block_after(sh, c)?;
    p.insert_end(end_then, jump(after)).map_err(full)?;
    p.add_successor(end_then, after).map_err(full)?;
    p.add_successor(end_else, after).map_err(full)?;
    p.add_successor(before, else_block).map_err(full)?;
    p.add_successor(before, then_block).map_err(full)?;
    Ok(())
}

/// `bi_jump` to block `target`: `JUMP`, which `va_lower_isel` makes
/// `BRANCHZ.i16.eq #0` (the BIR has that form from the start, bir.rs
/// [`Op::Branchz`]).
fn jump(target: u8) -> Ins {
    Ins::new(Op::Branchz { target, eq: true }, &[], &[Src::of(Idx::Const(0))])
}

/// `emit_loop` (bifrost_compile.c:3737-3769) of a loop without a continue
/// construct: its body, with a `break` jumping to the block after the
/// loop; then a jump from the body's last block back to its first (the
/// header, `loop_header`), and the edges into the header from the block
/// before and from the body's last block.
fn emit_loop(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, c: super::CfId) -> R<()> {
    let super::CfKind::Loop { body, cont, .. } = sh.cf(c).kind else { return defect() };
    if !cont.first.is_none() {
        return refuse("a loop with a continue construct");
    }
    let start = p.cur;
    let header = bir_block(sh, sh.cf_tree_first(c));
    let saved = cx.break_block.replace(block_after(sh, c)?);
    p.blocks[header as usize].loop_header = true;
    emit_cf_list(p, cx, sh, body)?;
    p.push(jump(header)).map_err(full)?;
    p.add_successor(start, header).map_err(full)?;
    p.add_successor(p.cur, header).map_err(full)?;
    cx.break_block = saved;
    Ok(())
}

/// `bi_emit_jump` (bifrost_compile.c:84-102): a `break` jumps to the block
/// after its loop, which becomes the block's successor; the block's later
/// edges are culled (`unconditional_jumps`). A `continue` would jump to
/// the loop's continue construct, which `emit_loop` does not take; another
/// jump is Mesa's `UNREACHABLE`.
fn emit_jump(p: &mut Prog<'_>, cx: &mut Ctx<'_>, kind: super::JumpKind) -> R<()> {
    let target = match (kind, cx.break_block) {
        (super::JumpKind::Break, Some(b)) => b,
        (super::JumpKind::Continue, _) => return refuse("a continue"),
        _ => return refuse("a jump other than a break in a loop"),
    };
    p.push(jump(target)).map_err(full)?;
    p.add_successor(p.cur, target).map_err(full)?;
    p.blocks[p.cur as usize].unconditional_jumps = true;
    Ok(())
}

/// `bi_emit_phi` (bifrost_compile.c:3576-3584): a `PHI` of one source per
/// NIR source, filled once every block is emitted
/// ([`emit_phis_deferred`]). A phi wider than 32 bits is refused (Mesa
/// asserts that `lower_phis_to_scalar` left none, :3602).
fn emit_phi(p: &mut Prog<'_>, sh: &Shader, i: InstrId) -> R<()> {
    let d = sh.def(sh.instr(i).def);
    if u32::from(d.bits) * u32::from(d.comps) > 32 {
        return refuse("a phi wider than 32 bits");
    }
    let n = sh.instr_num_srcs(i) as usize;
    if n > MAX_SRCS {
        return refuse("a phi of more than five sources");
    }
    let dest = def_index(sh, sh.instr(i).def)?;
    p.push(Ins::new(Op::Phi, &[Dest::ssa(dest)], &[Src::NULL; MAX_SRCS][..n])).map_err(full)?;
    Ok(())
}

/// `bi_emit_phis_deferred` (bifrost_compile.c:3595-3623): each phi's
/// source from NIR block `pred` goes to the place of `pred`'s BIR block
/// among the phi's block's predecessors (`bi_predecessor_index`).
fn emit_phis_deferred(p: &mut Prog<'_>, sh: &Shader) -> R<()> {
    let mut b = sh.start_block();
    while !b.is_none() {
        let block = bir_block(sh, b);
        for i in sh.block_instrs(b) {
            if !matches!(sh.instr(i).kind, Kind::Phi) {
                continue;
            }
            let dest = Idx::Ssa(def_index(sh, sh.instr(i).def)?, 0);
            let Some(k) = (p.block_start(block)..p.block_end(block))
                .find(|&k| p.ins[k].op == Op::Phi && p.ins[k].dest[0].idx == dest)
            else {
                return defect();
            };
            for s in sh.instr_srcs(i) {
                let pred = bir_block(sh, sh.src_pred(s));
                match p.blocks[block as usize].pred_index(pred) {
                    Some(at) if at < p.ins[k].ns as usize => p.ins[k].src[at] = src_index(sh, s)?,
                    _ => return defect(),
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// `emit_block` (bifrost_compile.c:3672-3695) of block `b`: it becomes
/// the block being emitted, then `bi_emit_instr` (:3626-3659) of each
/// instruction.
fn emit_block(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, b: super::BlockId) -> R<()> {
    p.cur = bir_block(sh, b);
    let mut at = sh.block_first_instr(b);
    while !at.is_none() {
        let i = at;
        at = sh.instr_next(i);
        match sh.instr(i).kind {
            Kind::LoadConst { .. } => emit_load_const(p, cx, sh, i)?,
            Kind::Alu { op, .. } => emit_alu(p, cx, sh, i, op)?,
            Kind::Intrinsic { op, num_components, .. } => emit_intrinsic(p, cx, sh, i, op, num_components)?,
            Kind::Undef => return refuse("an undef (nir_lower_undef_to_zero leaves none)"),
            Kind::Tex(n) => emit_tex(p, cx, sh, i, n)?,
            Kind::Phi => emit_phi(p, sh, i)?,
            Kind::Jump { kind, .. } => emit_jump(p, cx, kind)?,
            Kind::Deref(_) => return refuse("a deref"),
        }
    }
    Ok(())
}

/// (components, rows, columns) of a structure uniform's leaf row: a
/// float, int or bool scalar, vector or matrix.
fn struct_leaf_type(gl_type: u16) -> R<(u8, u8, u8)> {
    Ok(match gl_type {
        0x1406 | 0x1404 | 0x8B56 => (1, 1, 1),
        0x8B50 | 0x8B53 | 0x8B57 => (2, 2, 1),
        0x8B51 | 0x8B54 | 0x8B58 => (3, 3, 1),
        0x8B52 | 0x8B55 | 0x8B59 => (4, 4, 1),
        0x8B5A => (4, 2, 2),
        0x8B5B => (9, 3, 3),
        0x8B5C => (16, 4, 4),
        /* matCxR: C columns of R rows */
        0x8B65 => (6, 3, 2),
        0x8B66 => (8, 4, 2),
        0x8B67 => (6, 2, 3),
        0x8B68 => (12, 4, 3),
        0x8B69 => (8, 2, 4),
        0x8B6A => (12, 3, 4),
        _ => return refuse_layout("a structure uniform's member of a type other than float, int or bool"),
    })
}

/// The uniforms the link moved into a vertex shader, as rows of the
/// fragment shader's module ([`moved_uniforms`]): bit k, row k.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Moved {
    rows: [u64; MAX_ROWS / 64],
}

impl Moved {
    pub const NONE: Moved = Moved { rows: [0; MAX_ROWS / 64] };

    /// Whether the link moved any uniform.
    pub fn any(&self) -> bool {
        self.rows.iter().any(|&w| w != 0)
    }

    /// The uniforms either set names (the vertex shader's two variants).
    pub fn union(&self, other: &Moved) -> Moved {
        let mut out = *self;
        for (o, w) in out.rows.iter_mut().zip(other.rows) {
            *o |= w;
        }
        out
    }

    fn has(&self, k: usize) -> bool {
        self.rows.get(k / 64).is_some_and(|w| w & (1 << (k % 64)) != 0)
    }
}

/// Uniform row `d` is the variable `name`'s: the variable itself, or a
/// leaf of a structure variable (`name.m`, `name[1].m`).
fn row_of(d: &crate::shaderc::online::ir::UniformDecl<'_>, name: &str) -> bool {
    d.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK && names(d, name)
}

/// [`row_of`], a sampler's row too: an array of structures of samplers
/// only is a variable no row of the block is of.
fn names(d: &crate::shaderc::online::ir::UniformDecl<'_>, name: &str) -> bool {
    d.name == name || d.name.strip_prefix(name).is_some_and(|r| r.starts_with(['.', '[']))
}

/// The uniforms of vertex shader `sh` its module `vs` does not declare,
/// as rows of the fragment shader's module `fs`. `nir_opt_varyings` moves
/// a fragment shader's expression of varyings and uniforms into the
/// vertex shader and clones the uniforms it reads there
/// (nir_opt_varyings.c:2748-2761 `clone_ssa_impl`,
/// `nir_clone_uniform_variable`; shaders.constants.float_input_fragment's
/// `in0 - ref_out0`, Mesa's `FADD.f32 r0, r0^, u5.w1.neg` in the varying
/// program). The front end's module of the vertex source has no row for
/// it, which [`with_moved`] adds.
pub fn moved_uniforms(vs: &Module<'_>, fs: &Module<'_>, sh: &Shader) -> R<Moved> {
    let mut out = Moved::NONE;
    for k in 0..sh.num_vars() {
        let v = sh.var(super::VarId(k));
        if v.mode != super::mode::UNIFORM || matches!(v.ty.base, BaseType::Sampler(_)) {
            continue;
        }
        if v.name == select::FB_WPOS_Y_TRANSFORM_NAME || vs.uniforms.iter().any(|d| names(d, v.name)) {
            continue;
        }
        let mut found = false;
        for (r, _) in fs.uniforms.iter().enumerate().filter(|(_, d)| row_of(d, v.name)) {
            *out.rows.get_mut(r / 64).map_or(refuse_layout("a moved uniform past the 256th row"), Ok)? |= 1 << (r % 64);
            found = true;
        }
        if !found {
            return refuse_layout("a uniform neither stage's source declares");
        }
    }
    Ok(out)
}

/// The front-end dword in the vertex shader's block of row `k` of the
/// fragment shader's module, a row the vertex module `vs` does not
/// declare: after the vertex shader's own block, the rows the vertex
/// shader does not declare in the fragment module's order, each at a
/// four-dword boundary. The place depends on neither the vertex variant
/// nor the set the link moved, so both variants and the record agree on
/// it (the rows not moved are left as gaps no row names). None: row `k`
/// is the vertex shader's own.
pub fn moved_dword(vs: &Module<'_>, fs: &Module<'_>, k: usize) -> Option<u16> {
    let block = |d: &&crate::shaderc::online::ir::UniformDecl<'_>| d.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK;
    let end = vs.uniforms.iter().filter(block).map(|d| u32::from(d.dword_off) + u32::from(d.dwords)).max();
    let mut at = end.unwrap_or(0).next_multiple_of(4);
    for (r, d) in fs.uniforms.iter().enumerate().filter(|(_, d)| block(d)) {
        if vs.uniforms.iter().any(|v| v.name == d.name) {
            continue;
        }
        if r == k {
            return u16::try_from(at).ok();
        }
        at = (at + u32::from(d.dwords)).next_multiple_of(4);
    }
    None
}

/// Vertex module `vs` with the rows of fragment module `fs` the link moved
/// (`moved`, [`moved_uniforms`]) at their [`moved_dword`]s: the table
/// [`ubo_layout`] lays the vertex block from, and the one the vertex
/// record gives the GL core (snir/product.rs `with_moved_rows`), which
/// writes a uniform named in both stages' tables into both blocks
/// (gl/program.rs, the file's head).
pub fn with_moved<'a>(vs: &Module<'a>, fs: &Module<'a>, moved: &Moved, a: &Arena<'a>) -> R<Module<'a>> {
    if !moved.any() {
        return Ok(*vs);
    }
    let n = vs.uniforms.len() + (0..fs.uniforms.len()).filter(|&k| moved.has(k)).count();
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let rows = a.alloc_filled(n, NO_ROW).map_err(oom)?;
    rows[..vs.uniforms.len()].copy_from_slice(vs.uniforms);
    let added = fs.uniforms.iter().enumerate().filter(|(k, _)| moved.has(*k));
    for (o, (k, d)) in rows[vs.uniforms.len()..].iter_mut().zip(added) {
        let at = moved_dword(vs, fs, k).map_or(refuse_layout("a moved uniform past the block's dwords"), Ok)?;
        if usize::from(at) + usize::from(d.dwords) > crate::gl::context::MAX_UNIFORM_DWORDS {
            return refuse_layout("a moved uniform past the dwords a stage's block holds");
        }
        *o = crate::shaderc::online::ir::UniformDecl { dword_off: at, ..*d };
    }
    Ok(Module { uniforms: rows, ..*vs })
}

/// A run of the fragment shader's block in the vertex shader's: the dwords
/// of a uniform the link moved ([`moved_uniforms`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MovedRow {
    /// The first dword in the vertex shader's block ([`moved_dword`]).
    pub vs_dword: u16,
    /// The first dword in the fragment shader's own block.
    pub fs_dword: u16,
    pub dwords: u16,
}

/// The rows [`with_moved`] adds for `moved`, each with the place of the
/// same uniform in the fragment shader's block.
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub fn moved_rows<'m>(
    vs: &'m Module<'_>,
    fs: &'m Module<'_>,
    moved: &'m Moved,
) -> impl Iterator<Item = R<MovedRow>> + 'm {
    fs.uniforms.iter().enumerate().filter(|(k, _)| moved.has(*k)).map(|(k, d)| {
        let vs_dword = moved_dword(vs, fs, k).map_or(refuse_layout("a moved uniform past the block's dwords"), Ok)?;
        Ok(MovedRow { vs_dword, fs_dword: d.dword_off, dwords: d.dwords })
    })
}

/// The module's uniform rows [`ubo_layout`] may hold: every row of a
/// stage's module, struct members and samplers included, when one array
/// is cut ([`trimmed_arrays`]).
const MAX_ROWS: usize = 256;

/// No uniform row, the filler of [`trimmed_arrays`]'s table.
const NO_ROW: crate::shaderc::online::ir::UniformDecl<'static> = crate::shaderc::online::ir::UniformDecl {
    name: "",
    dword_off: crate::shaderc::SHC_UNIFORM_NO_BLOCK,
    dwords: 0,
    gl_type: 0,
    array_len: 0,
    binding: 0,
    inner: 0,
    statically_used: false,
};

/// The module's rows with each plain array uniform cut to the elements the
/// shader NIR's variable keeps (`elems`: (name, elements)), into `rows`:
/// Some(the row count), or None when no array is cut. The link sizes a
/// uniform array to its highest element any stage reads, plus one
/// (`update_array_sizes`, gl_nir_link_uniforms.c:196-262; the
/// translation's variable has that type), and lays the block with the
/// cut type: uniform_api.random.34's `int u_var2[4]`, read at `[2]`, takes
/// three words, and `u_var3` follows at the third. The front end's
/// reflection keeps the declared length (glGetActiveUniform's size is the
/// GL core's), so only the layout's table is cut: the elements past the
/// cut have no word in Mesa's block, and the draw uploads none of them.
fn trimmed_arrays<'m>(
    m: &Module<'m>,
    elems: &[(&str, u32)],
    rows: &mut [crate::shaderc::online::ir::UniformDecl<'m>; MAX_ROWS],
) -> R<Option<usize>> {
    use crate::shaderc::online::mali::nir;
    let cut = |d: &crate::shaderc::online::ir::UniformDecl<'_>| {
        elems
            .iter()
            .find(|e| e.0 == d.name)
            .filter(|e| d.array_len > 1 && e.1 >= 1 && e.1 < u32::from(d.array_len))
            .map(|e| e.1 as u16)
    };
    if !m.uniforms.iter().any(|d| cut(d).is_some()) {
        return Ok(None);
    }
    if m.uniforms.len() > MAX_ROWS {
        return refuse_layout("more than 256 uniform rows beside an array the link cuts");
    }
    for (o, d) in rows.iter_mut().zip(m.uniforms) {
        *o = *d;
        let Some(n) = cut(d) else { continue };
        /* the front end's dwords of the first `n` elements: an element at
         * its stride, the last one cut after its components (nir.rs
         * `array_element`, `matrix_array`) */
        o.dwords = if let Some((stride, comps)) = nir::array_element(d) {
            (n - 1) * stride + comps
        } else if let Some((cols, rows, stride, elem)) = nir::matrix_array(d) {
            (n - 1) * elem + (cols - 1) * stride + rows
        } else {
            return refuse_layout("an array the link cuts of a type other than a scalar, vector or matrix");
        };
        o.array_len = n;
    }
    Ok(Some(m.uniforms.len()))
}

/// The uniform block layout of one variant ([`UboLayout::from_loads`]):
/// the shader's uniform variables by `driver_location`, and the variant's
/// loads of the block in word order. Two loads that share words are
/// refused unless one starts with the other: `bi_analyze_ranges` pushes
/// the longer of two loads of one word (bi_opt_push_ubo.c:78-82) but
/// pushes two overlapping loads' shared words twice, which the push here
/// does not model.
pub fn ubo_layout(m: &Module<'_>, sh: &Shader) -> R<UboLayout> {
    const MAX: usize = 128;
    let mut uniforms = [("", 0u16, false); MAX];
    /* each plain variable's elements as the shader NIR declares it */
    let mut elems = [("", 0u32); MAX];
    let mut nu = 0;
    for k in 0..sh.num_vars() {
        let v = sh.var(super::VarId(k));
        if v.mode != super::mode::UNIFORM || matches!(v.ty.base, BaseType::Sampler(_)) {
            continue;
        }
        /* a structure uniform's variable (from_ir/struct_uniforms.rs):
         * its leaf rows, in the module's order, each at its packed words
         * after the ones before it (`glsl_count_dword_slots`); an array
         * of structures `update_array_sizes` shortened keeps the rows of
         * the elements left */
        if v.ty.holds_struct() {
            let size = super::io_offset::size_of(sh, "ubo_layout", v.ty, super::io_link::type_size_dwords)?;
            let end = u32::from(v.driver_location as u16) + size;
            let mut word = v.driver_location as u16;
            for d in m.uniforms.iter().filter(|d| d.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK) {
                if !d.name.strip_prefix(v.name).is_some_and(|r| r.starts_with(['.', '['])) {
                    continue;
                }
                if u32::from(word) >= end {
                    break;
                }
                *uniforms.get_mut(nu).map_or(refuse_layout("more than 128 uniforms"), Ok)? = (d.name, word, false);
                nu += 1;
                let (_, rows, cols) = struct_leaf_type(d.gl_type)?;
                word += u16::from(rows) * u16::from(cols) * d.array_len.max(1);
            }
            continue;
        }
        let halves = v.ty.base == BaseType::Float16;
        *uniforms.get_mut(nu).map_or(refuse_layout("more than 128 uniforms"), Ok)? =
            (v.name, v.driver_location as u16, halves);
        *elems.get_mut(nu).map_or(defect(), Ok)? = (v.name, v.ty.array);
        nu += 1;
    }
    uniforms[..nu].sort_unstable_by_key(|u| u.1);
    let mut rows = [NO_ROW; MAX_ROWS];
    let trimmed;
    let m = match trimmed_arrays(m, &elems[..nu], &mut rows)? {
        Some(n) => {
            trimmed = Module { uniforms: &rows[..n], ..*m };
            &trimmed
        }
        None => m,
    };
    /* the link moves a fragment shader's expression of uniforms into the
     * vertex shader (nir_opt_varyings), whose block then holds a uniform
     * its source does not declare (gm2_texcoord_2's `t`): the caller gives
     * the module with those rows ([`with_moved`]), and a uniform no row
     * names is refused here by name. gl_FragCoord's state uniform is the
     * block's own ([`UboLayout::from_loads`]) */
    let declared = |name: &str| name == select::FB_WPOS_Y_TRANSFORM_NAME || m.uniforms.iter().any(|d| d.name == name);
    if uniforms[..nu].iter().any(|u| !declared(u.0)) {
        return refuse_layout("a uniform no row of the module names (the link's moved rows not added)");
    }
    /* the words of the load starting at each word of the block (0: none):
     * any number of loads, as Mesa's push counts none (`bi_analyze_ranges`
     * keeps a range per word, bi_opt_push_ubo.c:37-41, :78-82); the push
     * takes the first ones while the FAU has room and leaves the rest
     * `LD_PKA`s ([`UboLayout::from_loads`]) */
    let mut loads = [0u8; UBO_WORDS];
    /* every block, in program order (Mesa's push walks the BIR blocks,
     * bi_opt_push_ubo.c:85-98) */
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            let Kind::Intrinsic { op: NirIntrinsic::LoadUbo, .. } = sh.instr(i).kind else { continue };
            if const_comp(sh, sh.instr_src(i, 0), 0)? != UNIFORM_UBO {
                continue;
            }
            /* a load at a run-time offset is not pushed: it reads the
             * block in memory (`bi_is_pushable_ubo`, bi_opt_push_ubo.c
             * :27-32, wants a constant offset) */
            let Some(_) = src_const(sh, sh.instr_src(i, 1)) else { continue };
            let first = (const_comp(sh, sh.instr_src(i, 1), 0)? / 4) as u16;
            /* the load's words: two fp16 components a word */
            let def = sh.def(sh.instr(i).def);
            let words = (u16::from(def.comps) * u16::from(def.bits)).div_ceil(32);
            /* a word past the ones fau.rs `push_ubo` reads is
             * `UboRowsFull` there */
            let l = loads.get_mut(usize::from(first)).ok_or(PassError::Mali(MaliError::UboRowsFull))?;
            *l = (*l).max(u8::try_from(words).map_err(|_| PassError::Mali(MaliError::Defect(Defect::IrIndex)))?);
        }
        b = sh.block_cf_tree_next(b);
    }
    /* in word order */
    let mut in_order = loads.iter().enumerate().filter(|l| *l.1 != 0).map(|(w, &n)| (w as u16, u16::from(n)));
    if in_order.clone().zip(in_order.clone().skip(1)).any(|(a, b)| a.0 + a.1 > b.0) {
        return refuse_layout("two load_ubo of the uniform block that share words");
    }
    Ok(UboLayout::from_loads(m, &uniforms[..nu], &mut in_order)?)
}
