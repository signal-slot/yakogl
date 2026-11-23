// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020, 2026 Collabora Ltd.
// SPDX-FileCopyrightText: 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Derived from Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c
// and compiler.h (MIT; holders from those files' headers). The upstream
// part stays under its licence (LICENSES/MIT.txt); our changes are
// Apache-2.0. See NOTICE.
//! Instruction selection from the shader NIR: `bi_emit_instr`
//! (bifrost_compile.c:3626-3659) over a vertex shader's NIR as Mesa has it
//! at selection, one block (`emit_block`, :3672-3695). The design is
//! docs/notes/mali-shader-nir.md, section 6.2.
//!
//! - `load_const`: `bi_emit_load_const` (:2227-2256);
//! - ALU: the vector moves and packs of `bi_emit_alu` (:2621-2858), a
//!   64-bit `iadd` (:3306-3317), and every other opcode through its row
//!   ([`super::rows`]) and `emit::emit`, its sources as `bi_alu_src_index`
//!   (:2260-2345) gives them;
//! - the vertex intrinsics of `bi_emit_intrinsic` (:1579-2225):
//!   `load_input`, `load_ubo`, `load_idvs_output_buf_index_pan`,
//!   `lea_buf_pan`, `store_global` and `store_global_psiz_pan`.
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
//! A load the push would not push (the FAU full) is refused there
//! ([`MaliError::UboFallback`]), never loaded.
//!
//! The preloaded registers are read as [`Idx::Reg`] and moved at the start
//! of the program afterwards ([`select::preloads`]), in `bi_preload`'s
//! order (:36-49).
//!
//! Anything else is refused by name ([`PassError::Refused`]): more than one
//! block, a texture, a phi or a jump, an `undef`, a 1-bit constant, a 1-bit
//! or 8-bit ALU source, an opcode with no row (every 16-bit one,
//! [`super::rows`]; milestones M2 and M3), an intrinsic outside the list,
//! and the forms of the listed ones that need a register handle, a
//! run-time offset or a component offset.

use super::super::bir::{Access, Dest, Idx, Ins, Op, Prog, Src, Swz, Sysval, MAX_NODES};
use super::super::emit;
use super::super::select::{self, UboLayout};
use super::super::{Defect, MaliError};
use super::{rows, BaseType, DefId, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, PassError, Shader, SrcId, Stage};
use crate::shaderc::online::arena::Arena;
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
}

impl VsRecord {
    pub const NONE: VsRecord =
        VsRecord { attributes: [(0, 0); MAX_ATTRIBUTES], nattr: 0, position: 0, generic: 0, psiz: false, rows: 0 };
}

/// The state of one selection: the words of each value a split or a
/// collect cached (`ctx->allocated_vec`).
struct Ctx<'c> {
    vec: &'c mut [([Src; 4], u8)],
    rec: VsRecord,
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
            if let Some(&(words, n)) = self.vec.get(usize::from(v)) {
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
        let e = self.vec.get_mut(usize::from(v)).map_or(defect(), Ok)?;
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
    let mut words = [Src::NULL; 4];
    if src.len() > words.len() {
        return refuse("a vector of more than four 32-bit words");
    }
    for (k, (&s, &c)) in src.iter().zip(channel).enumerate() {
        words[k] = cx.extract(s, usize::from(c))?;
    }
    collect_to(p, cx, dst, &words[..src.len()])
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
    let swz = sh.src(s).swizzle;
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

/// `bi_emit_alu` (:2621-3500).
fn emit_alu(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, op: NirOp) -> R<()> {
    let d = sh.instr(i).def;
    let dst = def_index(sh, d)?;
    let (sz, comps) = (sh.def(d).bits, usize::from(sh.def(d).comps));
    let nsrc = op.info().num_inputs as u32;
    let src_sz = if nsrc > 0 { sh.def(sh.src_def(sh.instr_src(i, 0))).bits } else { 0 };
    let swizzle = |n: u32| sh.src(sh.instr_src(i, n)).swizzle;
    match op {
        /* the moves and packs, which read their source's words themselves
         * (:2642-2700) */
        NirOp::Mov => {
            if src_sz != 32 {
                return refuse("a mov of 1, 8, 16 or 64 bits");
            }
            let idx = src_index(sh, sh.instr_src(i, 0))?;
            let channels = swizzle(0);
            make_vec_to(p, cx, dst, &[idx; 4][..comps], &channels[..comps])
        }
        NirOp::Vec2 | NirOp::Vec3 | NirOp::Vec4 => {
            if src_sz != 32 {
                return refuse("a vector of 1, 8 or 16-bit components");
            }
            let mut srcs = [Src::NULL; 4];
            let mut channels = [0u8; 4];
            for n in 0..nsrc {
                srcs[n as usize] = src_index(sh, sh.instr_src(i, n))?;
                channels[n as usize] = swizzle(n)[0];
            }
            make_vec_to(p, cx, dst, &srcs[..nsrc as usize], &channels[..nsrc as usize])
        }
        NirOp::Pack64_2x32 => {
            let idx = src_index(sh, sh.instr_src(i, 0))?;
            let channels = swizzle(0);
            make_vec_to(p, cx, dst, &[idx, idx], &channels[..2])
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
                _ => rows::row(op, sz, comps as u8, src_sz)?,
            };
            let mut s = [Src::NULL; 3];
            for (n, x) in s.iter_mut().enumerate().take(nsrc as usize) {
                *x = alu_src_index(cx, sh, i, n as u32, comps)?;
            }
            let t = emit::emit(p, row, &s)?;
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

/// `bi_emit_intrinsic` (:1579-2225), the vertex intrinsics.
fn emit_intrinsic(p: &mut Prog<'_>, cx: &mut Ctx<'_>, sh: &Shader, i: InstrId, op: NirIntrinsic, ncomp: u8) -> R<()> {
    let index = |x: NirIndex| sh.index(i, x).map_or(defect(), Ok);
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
            if sh.def(d).bits != 32 {
                return refuse("a load_ubo of 1, 8, 16 or 64 bits");
            }
            let block = const_comp(sh, sh.instr_src(i, 0), 0)?;
            let offset = match src_const(sh, sh.instr_src(i, 1)) {
                Some(_) => const_comp(sh, sh.instr_src(i, 1), 0)?,
                None => return refuse("a load_ubo at a run-time offset"),
            };
            if offset % 4 != 0 {
                return refuse("a load_ubo at an offset not of a word");
            }
            let n = usize::from(sh.def(d).comps);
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
            if cx.vec.get(usize::from(v)).is_none_or(|e| e.1 == 0) {
                cached_split_i32(p, cx, v, 2)?;
            }
            let (lo, hi) = (cx.extract(addr, 0)?, cx.extract(addr, 1)?);
            let data = src_index(sh, data)?;
            p.push(Ins::new(op, &[], &[data, lo, hi])).map_err(full)?;
            note_store(cx, sh, i, op, addr_src);
            Ok(())
        }
        _ => refuse("an intrinsic other than the vertex ones of step 1"),
    }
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

/// Select one vertex variant (bifrost_compile.c:4409-4423, then
/// `emit_block`): `sh` is the variant's NIR at selection, one block. The
/// BIR goes into `p`, which must be empty; the record's facts are
/// returned. The variant's uniform block is [`ubo_layout`]'s, which
/// `finish_passes_nir` (mod.rs) takes with `p`. Mesa compiles the two IDVS
/// variants from one NIR, cloned with `load_shader_output_pan` inlined
/// (bifrost_compile.c:4374-4400); that clone is the pipeline's (step S7):
/// here each variant's NIR is given as Mesa prints it.
pub fn vs_variant(p: &mut Prog<'_>, sh: &mut Shader, scratch: &Arena<'_>) -> R<VsRecord> {
    if sh.stage != Stage::Vertex {
        return refuse("a stage other than the vertex shader");
    }
    let b = sh.one_block("emit_block")?;
    /* bifrost_compile.c:4419-4423: the defs numbered, the temporaries
     * after them */
    sh.index_ssa_defs();
    p.ssa_alloc = u16::try_from(sh.imp.ssa_alloc).map_err(|_| PassError::Mali(MaliError::ValueTableFull))?;
    let vec = scratch.alloc_filled(MAX_NODES, ([Src::NULL; 4], 0u8)).map_err(|_| MaliError::OutOfScratch)?;
    let mut cx = Ctx { vec, rec: VsRecord::NONE };
    let mut at = sh.block_first_instr(b);
    while !at.is_none() {
        let i = at;
        at = sh.instr_next(i);
        match sh.instr(i).kind {
            Kind::LoadConst { .. } => emit_load_const(p, &mut cx, sh, i)?,
            Kind::Alu { op, .. } => emit_alu(p, &mut cx, sh, i, op)?,
            Kind::Intrinsic { op, num_components, .. } => emit_intrinsic(p, &mut cx, sh, i, op, num_components)?,
            Kind::Undef => return refuse("an undef (nir_lower_undef_to_zero leaves none)"),
            Kind::Tex(_) => return refuse("a texture look-up"),
            Kind::Phi => return refuse("a phi"),
            Kind::Jump { .. } => return refuse("a jump"),
            Kind::Deref(_) => return refuse("a deref"),
        }
    }
    select::preloads(p)?;
    Ok(cx.rec)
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
    let mut nu = 0;
    for k in 0..sh.num_vars() {
        let v = sh.var(super::VarId(k));
        if v.mode != super::mode::UNIFORM || v.ty.base == BaseType::Sampler {
            continue;
        }
        let halves = v.ty.base == BaseType::Float16;
        *uniforms.get_mut(nu).map_or(refuse_layout("more than 128 uniforms"), Ok)? =
            (v.name, v.driver_location as u16, halves);
        nu += 1;
    }
    uniforms[..nu].sort_unstable_by_key(|u| u.1);
    /* the link moves a fragment shader's uniform-only expression into the
     * vertex shader (nir_opt_varyings), whose block then holds a uniform
     * its source does not declare (gm2_texcoord_2's `t`); the class keeps
     * the link facts trivial (docs/notes/mali-shader-nir.md, section 1) */
    if uniforms[..nu].iter().any(|u| !m.uniforms.iter().any(|d| d.name == u.0)) {
        return refuse_layout("a uniform the shader does not declare (moved by the link)");
    }
    let mut loads = [(0u16, 0u16); MAX];
    let mut nl = 0;
    let b = sh.one_block(LAYOUT)?;
    for i in sh.block_instrs(b) {
        let Kind::Intrinsic { op: NirIntrinsic::LoadUbo, .. } = sh.instr(i).kind else { continue };
        if const_comp(sh, sh.instr_src(i, 0), 0)? != UNIFORM_UBO {
            continue;
        }
        let Some(_) = src_const(sh, sh.instr_src(i, 1)) else {
            return refuse_layout("a load_ubo at a run-time offset");
        };
        let first = (const_comp(sh, sh.instr_src(i, 1), 0)? / 4) as u16;
        /* the load's words: two fp16 components a word */
        let def = sh.def(sh.instr(i).def);
        let words = (u16::from(def.comps) * u16::from(def.bits)).div_ceil(32);
        match loads[..nl].iter_mut().find(|l| l.0 == first) {
            Some(l) => l.1 = l.1.max(words),
            None => {
                *loads.get_mut(nl).map_or(refuse_layout("more than 128 loads of the uniform block"), Ok)? =
                    (first, words);
                nl += 1;
            }
        }
    }
    loads[..nl].sort_unstable();
    if loads[..nl].windows(2).any(|w| w[0].0 + w[0].1 > w[1].0) {
        return refuse_layout("two load_ubo of the uniform block that share words");
    }
    Ok(UboLayout::from_loads(m, &uniforms[..nu], &loads[..nl])?)
}
