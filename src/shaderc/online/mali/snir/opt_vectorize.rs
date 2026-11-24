// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Connor Abbott
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_vectorize.c (MIT;
// holders from that file's header). The upstream part stays under its
// licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_vectorize` with panfrost's `bi_vectorize_filter`: two ALU
//! operations that do the same thing to lanes of the same group of a
//! value (or to constants) become one operation over both, up to the
//! filter's width.
//!
//! Panfrost calls it in `bi_optimize_loop` (bifrost_nir.c:229) and
//! `bi_optimize_late` (:352), each right after `nir_lower_alu_width`
//! (docs/notes/mali-shader-nir.md 5.4, 5.5). With the filter's width 1 at
//! 32 bits nothing of 32 bits is a candidate (`instr_can_rewrite` wants
//! fewer components than the width); 16-bit operations pair up (the blend
//! shader, the fp16 code of M3).
//!
//! Mesa keeps the candidates in a hash set keyed by `instrs_equal`
//! (:229-265): same op and bit size, and per source the same lane group
//! of the same def, or two constants. The set holds one instruction per
//! class (`_mesa_set_add` replaces an equal key, util/set.c:527-545), so
//! the result does not depend on the hash: the port keeps a list and
//! finds the class by `instrs_equal`. The walk is Mesa's (blocks in
//! order, `nir_foreach_instr_safe`); a combined instruction goes after the
//! first one, the uses move as `rewrite_uses` (:310-375) moves them.
//!
//! Dominance is computed first (`nir_metadata_require`); an entry that
//! does not dominate is replaced (:663-672). Phis are vectorized too in
//! Mesa (a 16-bit or 8-bit phi narrower than `bi_vectorize_filter`'s
//! width, :311-323); that is not ported: a block with two phis it could
//! combine is refused by name.

use super::super::MaliError;
use super::lower_alu_width::bi_vectorize_filter;
use super::nir_builder::swizzle;
use super::{metadata, AluSrc, Builder, Cursor, DefId, InstrId, Kind, NirOp, Parent, PassError, Shader};

/// The set of candidates: one instruction per `instrs_equal` class.
struct InstrSet<'s> {
    entries: &'s mut [InstrId],
    len: usize,
}

impl InstrSet<'_> {
    /// `_mesa_set_search`: the entry of `i`'s class.
    fn search(&self, sh: &Shader, i: InstrId) -> Option<usize> {
        (0..self.len).find(|&k| instrs_equal(sh, self.entries[k], i))
    }

    /// `_mesa_set_add`: replace the entry of `i`'s class, or add one.
    fn add(&mut self, sh: &Shader, i: InstrId) -> Result<(), MaliError> {
        if let Some(k) = self.search(sh, i) {
            self.entries[k] = i;
            return Ok(());
        }
        if self.len == self.entries.len() {
            return Err(MaliError::OutOfScratch);
        }
        self.entries[self.len] = i;
        self.len += 1;
        Ok(())
    }

    /// `_mesa_set_remove` of the entry at `k`.
    fn remove(&mut self, k: usize) {
        self.entries[k] = self.entries[self.len - 1];
        self.len -= 1;
    }

    fn position(&self, i: InstrId) -> Option<usize> {
        (0..self.len).find(|&k| self.entries[k] == i)
    }
}

fn is_const(sh: &Shader, d: DefId) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. })
}

/// `instrs_equal` (:229-265) for ALU instructions, with `instr1`'s width
/// (its `pass_flags`).
fn instrs_equal(sh: &Shader, i1: InstrId, i2: InstrId) -> bool {
    let (Kind::Alu { op: op1, .. }, Kind::Alu { op: op2, .. }) = (sh.instr(i1).kind, sh.instr(i2).kind) else {
        return false;
    };
    if op1 != op2 || sh.def(sh.instr(i1).def).bits != sh.def(sh.instr(i2).def).bits {
        return false;
    }
    let mask = !(sh.instr(i1).pass_flags as u32).wrapping_sub(1);
    for n in 0..op1.info().num_inputs as u32 {
        let (s1, s2) = (sh.instr_src(i1, n), sh.instr_src(i2, n));
        if (sh.src(s1).swizzle[0] as u32 & mask) != (sh.src(s2).swizzle[0] as u32 & mask) {
            return false;
        }
        let (d1, d2) = (sh.src_def(s1), sh.src_def(s2));
        if !(d1 == d2 || (is_const(sh, d1) && is_const(sh, d2))) {
            return false;
        }
    }
    true
}

/// `instr_can_rewrite` (:267-308) for ALU instructions.
fn instr_can_rewrite(sh: &Shader, i: InstrId) -> bool {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return false };
    if op == NirOp::Mov {
        return false;
    }
    let width = sh.instr(i).pass_flags as u32;
    let comps = sh.def(sh.instr(i).def).comps as usize;
    if comps as u32 >= width {
        return false;
    }
    let info = op.info();
    if info.output_size != 0 {
        return false;
    }
    let mask = !(width.wrapping_sub(1));
    for n in 0..info.num_inputs as u32 {
        if info.input_sizes[n as usize] != 0 {
            return false;
        }
        let swz = sh.src(sh.instr_src(i, n)).swizzle;
        if (1..comps).any(|j| (swz[0] as u32 & mask) != (swz[j] as u32 & mask)) {
            return false;
        }
    }
    true
}

/// `nir_swizzle` of `new_def`'s lanes `first..first + n` for the uses
/// that are not ALU sources (:377-386).
fn swizzle_lanes(b: &mut Builder, new_def: DefId, first: u8, n: u8) -> Result<DefId, MaliError> {
    let swz: [u8; 16] = core::array::from_fn(|k| first + k as u8);
    swizzle(b, new_def, &swz[..n as usize])
}

/// `rewrite_uses` (:310-375).
fn rewrite_uses(
    sh: &mut Shader,
    set: &mut InstrSet,
    def1: DefId,
    def2: DefId,
    new_def: DefId,
) -> Result<(), MaliError> {
    /* ALU uses of def1: rewritten, and rehashed when in the set. */
    let mut s = sh.first_use(def1);
    while !s.is_none() {
        let next = sh.next_use(s);
        if let Parent::Instr(user) = sh.src_parent(s) {
            if matches!(sh.instr(user).kind, Kind::Alu { .. }) {
                let entry = set.position(user);
                sh.src_rewrite(s, new_def);
                if let Some(k) = entry {
                    set.remove(k);
                    set.add(sh, user)?;
                }
            }
        }
        s = next;
    }
    /* ALU uses of def2: rewritten, their lanes moved past def1's. */
    let n1 = sh.def(def1).comps;
    let mut s = sh.first_use(def2);
    while !s.is_none() {
        let next = sh.next_use(s);
        if let Parent::Instr(user) = sh.src_parent(s) {
            if let Kind::Alu { .. } = sh.instr(user).kind {
                sh.src_rewrite(s, new_def);
                let n = sh.instr_srcs(user).position(|x| x == s).unwrap_or(0) as u32;
                let components = sh.ssa_alu_instr_src_components(user, n);
                for c in sh.src_mut(s).swizzle.iter_mut().take(components as usize) {
                    *c += n1;
                }
            }
        }
        s = next;
    }
    /* Every other use, through a mov after the new instruction. */
    let at = Cursor::AfterInstr(sh.def_instr(new_def));
    let mut b = Builder::at(sh, at);
    if !b.sh.def_is_unused(def1) {
        let d = swizzle_lanes(&mut b, new_def, 0, n1)?;
        b.sh.def_rewrite_uses(def1, d);
    }
    if !b.sh.def_is_unused(def2) {
        let n2 = b.sh.def(def2).comps;
        let d = swizzle_lanes(&mut b, new_def, n1, n2)?;
        b.sh.def_rewrite_uses(def2, d);
    }
    let (i1, i2) = (sh.def_instr(def1), sh.def_instr(def2));
    sh.instr_remove(i1);
    sh.instr_remove(i2);
    Ok(())
}

/// `instr_try_combine_alu` (:551-617).
fn instr_try_combine_alu(
    sh: &mut Shader,
    set: &mut InstrSet,
    alu1: InstrId,
    alu2: InstrId,
) -> Result<Option<InstrId>, MaliError> {
    let (def1, def2) = (sh.instr(alu1).def, sh.instr(alu2).def);
    let (c1, c2) = (sh.def(def1).comps, sh.def(def2).comps);
    let total = c1 + c2;
    let width = sh.instr(alu1).pass_flags;
    if total > width {
        return Ok(None);
    }
    let bits = sh.def(def1).bits;
    let (Kind::Alu { op, fp_math_ctrl: f1, nsw: s1, nuw: u1 }, Kind::Alu { fp_math_ctrl: f2, nsw: s2, nuw: u2, .. }) =
        (sh.instr(alu1).kind, sh.instr(alu2).kind)
    else {
        return Ok(None);
    };
    let mut b = Builder::at(sh, Cursor::AfterInstr(alu1));
    let num_inputs = op.info().num_inputs as usize;
    let mut srcs = [AluSrc::from(DefId::NONE); 4];
    for (n, src) in srcs.iter_mut().enumerate().take(num_inputs) {
        let (a, z) = (b.sh.instr_src(alu1, n as u32), b.sh.instr_src(alu2, n as u32));
        let (da, dz) = (b.sh.src_def(a), b.sh.src_def(z));
        let (sa, sz) = (b.sh.src(a).swizzle, b.sh.src(z).swizzle);
        if da != dz {
            /* Two constants: one constant of the lanes read (:577-591). */
            let mut value = [0u64; 16];
            for (j, v) in value.iter_mut().enumerate().take(total as usize) {
                *v = if j < c1 as usize {
                    b.sh.const_values(b.sh.def_instr(da))[sa[j] as usize]
                } else {
                    b.sh.const_values(b.sh.def_instr(dz))[sz[j - c1 as usize] as usize]
                };
            }
            let k_bits = b.sh.def(da).bits;
            let k = b.load_const(k_bits, &value[..total as usize])?;
            *src = AluSrc::from(k);
            continue;
        }
        let mut swz: [u8; 16] = core::array::from_fn(|k| k as u8);
        swz[..c1 as usize].copy_from_slice(&sa[..c1 as usize]);
        swz[c1 as usize..total as usize].copy_from_slice(&sz[..c2 as usize]);
        *src = AluSrc { def: da, swizzle: swz };
    }
    let new = b.sh.alu_create(op, &srcs[..num_inputs], total, bits)?;
    if let Kind::Alu { ref mut fp_math_ctrl, ref mut nsw, ref mut nuw, .. } = b.sh.instr_mut(new).kind {
        /* The union of the restrictions; no wrap only if both. */
        *fp_math_ctrl = f1 | f2;
        *nsw = s1 && s2;
        *nuw = u1 && u2;
    }
    b.sh.instr_mut(new).pass_flags = width;
    b.insert(new)?;
    let new_def = sh.instr(new).def;
    rewrite_uses(sh, set, def1, def2, new_def)?;
    Ok(Some(new))
}

/// `vec_instr_set_add_or_rewrite` (:647-683): true when `i` was combined.
fn vec_instr_set_add_or_rewrite(sh: &mut Shader, set: &mut InstrSet, i: InstrId) -> Result<bool, MaliError> {
    /* The width, for the swizzle groups. */
    let width = bi_vectorize_filter(sh, i);
    sh.instr_mut(i).pass_flags = width;
    if !instr_can_rewrite(sh, i) {
        return Ok(false);
    }
    if let Some(k) = set.search(sh, i) {
        let old = set.entries[k];
        /* An entry that does not dominate is replaced (:663-672). */
        if !sh.block_dominates(sh.instr(old).block, sh.instr(i).block) {
            set.entries[k] = i;
            return Ok(false);
        }
        set.remove(k);
        if let Some(new) = instr_try_combine_alu(sh, set, old, i)? {
            if instr_can_rewrite(sh, new) {
                set.add(sh, new)?;
            }
            return Ok(true);
        }
    }
    set.add(sh, i)?;
    Ok(false)
}

/// `phi_src_is_compatible` (:69-96): every component of the source is a
/// constant, or every one comes from one def within one lane group.
fn phi_src_is_compatible(sh: &Shader, def: DefId, max_vec: u32) -> bool {
    let chase = |c: u8| super::opt_shrink_vectors::scalar_resolved(sh, def, c);
    let is_const = |d: DefId| matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. });
    let first = chase(0);
    let mask = !(max_vec - 1);
    for c in 1..sh.def(def).comps {
        let chased = chase(c);
        if is_const(first.0) || is_const(chased.0) {
            if is_const(first.0) != is_const(chased.0) {
                return false;
            }
            continue;
        }
        if chased.0 != first.0 || (chased.1 as u32 & mask) != (first.1 as u32 & mask) {
            return false;
        }
    }
    true
}

/// The phi case of `instr_can_rewrite` (:311-323) with
/// `bi_vectorize_filter`'s width of a phi (bifrost_nir.c:111-118): two
/// such phis in a block may be combined, which is not ported.
fn refuse_phi_pairs(sh: &Shader) -> Result<(), PassError> {
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut n = 0;
        for i in sh.block_instrs(b) {
            if !matches!(sh.instr(i).kind, Kind::Phi) {
                break;
            }
            let d = sh.def(sh.instr(i).def);
            let width: u32 = match d.bits {
                8 => 4,
                16 => 2,
                _ => 1,
            };
            if (d.comps as u32) < width && sh.instr_srcs(i).all(|s| phi_src_is_compatible(sh, sh.src_def(s), width)) {
                n += 1;
            }
        }
        if n >= 2 {
            return Err(PassError::Refused { pass: "nir_opt_vectorize", shape: "two phis it could combine" });
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// `nir_opt_vectorize(shader, bi_vectorize_filter, &gpu_id)` for v10: true
/// when two operations were combined.
pub fn opt_vectorize(sh: &mut Shader) -> Result<bool, PassError> {
    refuse_phi_pairs(sh)?;
    sh.calc_dominance();
    let mut n = 0;
    let mut block = sh.start_block();
    while !block.is_none() {
        n += sh.block_instrs(block).count();
        block = sh.block_cf_tree_next(block);
    }
    /* At most one entry per instruction: a combined one takes the place
     * of two. */
    let entries = sh.arena.alloc_filled(n.max(1), InstrId::NONE).map_err(|_| MaliError::OutOfScratch)?;
    let mut set = InstrSet { entries, len: 0 };
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            progress |= vec_instr_set_add_or_rewrite(sh, &mut set, i)?;
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::super::parse::printed;
    use super::super::{
        AluSrc, AluType, Builder, DefId, IoSemantics, Ix, NirIndex, NirIntrinsic, NirOp, Shader, Stage,
    };
    use super::opt_vectorize;
    use crate::shaderc::online::arena::Arena;

    /// `precision mediump float; gl_FragColor = v * w + u;` (v, w vec4
    /// varyings, u a vec4 uniform) as Mesa 26.2.1 has it before the
    /// `nir_opt_vectorize` of `bi_optimize_late` (the dump drawn with
    /// `NIR_DEBUG=print_fs` on the drm-shim): the varyings converted to
    /// fp16 lane by lane.
    fn mediump_fs(sh: &mut Shader) {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let f32 = AluType::FLOAT32.0 as i32;
        let bary =
            b.intrinsic(NirIntrinsic::LoadBarycentricPixel, 0, 32, &[], &[Ix::Set(NirIndex::InterpMode, 1)]).unwrap();
        let varying = |b: &mut Builder, off: u64, loc: u8| {
            let o = b.imm(32, off).unwrap();
            let io = IoSemantics { location: loc, num_slots: 1, ..Default::default() };
            let v = b
                .intrinsic(
                    NirIntrinsic::LoadVarBufPan,
                    4,
                    32,
                    &[o, bary],
                    &[Ix::Set(NirIndex::SrcType, f32), Ix::Io(io)],
                )
                .unwrap();
            let mut l = [DefId::NONE; 4];
            for (k, d) in l.iter_mut().enumerate() {
                *d = b.alu_comps(NirOp::F2f16, 1, &[AluSrc::swz(v, &[k as u8])]).unwrap();
            }
            (o, l)
        };
        let (zero, v) = varying(&mut b, 0, 32);
        let (_, w) = varying(&mut b, 16, 33);
        let w01 = b.alu(NirOp::Vec2, &[w[0].into(), w[1].into()]).unwrap();
        let w23 = b.alu(NirOp::Vec2, &[w[2].into(), w[3].into()]).unwrap();
        let v01 = b.alu(NirOp::Vec2, &[v[0].into(), v[1].into()]).unwrap();
        let v23 = b.alu(NirOp::Vec2, &[v[2].into(), v[3].into()]).unwrap();
        let ubo = [
            Ix::Set(NirIndex::Access, 0),
            Ix::Set(NirIndex::AlignMul, 1073741824),
            Ix::Set(NirIndex::AlignOffset, 0),
            Ix::Set(NirIndex::RangeBase, 0),
            Ix::Set(NirIndex::Range, 8),
        ];
        let u = b.intrinsic(NirIntrinsic::LoadUbo, 4, 16, &[zero, zero], &ubo).unwrap();
        let f01 = b.alu_comps(NirOp::Ffma, 2, &[v01.into(), w01.into(), AluSrc::swz(u, &[0, 1])]).unwrap();
        let f23 = b.alu_comps(NirOp::Ffma, 2, &[v23.into(), w23.into(), AluSrc::swz(u, &[2, 3])]).unwrap();
        let alpha = b.alu_comps(NirOp::Mov, 1, &[AluSrc::swz(f23, &[1])]).unwrap();
        let cov = b.intrinsic(NirIntrinsic::LoadCumulativeCoveragePan, 0, 32, &[], &[]).unwrap();
        let at = b.intrinsic(NirIntrinsic::AtestPan, 0, 32, &[cov, alpha], &[]).unwrap();
        let colour = b
            .alu(
                NirOp::Vec4,
                &[AluSrc::swz(f01, &[0]), AluSrc::swz(f01, &[1]), AluSrc::swz(f23, &[0]), AluSrc::swz(f23, &[1])],
            )
            .unwrap();
        let desc =
            b.intrinsic(NirIntrinsic::LoadBlendDescriptorPan, 0, 64, &[], &[Ix::Set(NirIndex::Base, 0)]).unwrap();
        /* FRAG_RESULT_DATA0 (shader_enums.h:1028). */
        let io = IoSemantics { location: 4, num_slots: 1, ..Default::default() };
        let f16 = AluType::FLOAT16.0 as i32;
        b.intrinsic(NirIntrinsic::BlendPan, 0, 0, &[at, desc, colour], &[Ix::Io(io), Ix::Set(NirIndex::SrcType, f16)])
            .unwrap();
    }

    /// The fp16 conversions of lanes x, y and z, w pair up, each pair
    /// where its first one was; the vec2s read the pairs. Mesa's dumps
    /// before and after the pass.
    #[test]
    fn fp16_conversions_pair_up_as_in_mesa() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        mediump_fs(&mut sh);
        let before = printed(&mut sh);
        let want_before = "
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16     %3 = f2f16 %2.x
    16     %4 = f2f16 %2.y
    16     %5 = f2f16 %2.z
    16     %6 = f2f16 %2.w
    32     %7 = load_const (0x00000010 = 0.000000 = 16)
    32x4   %8 = @load_var_buf_pan (%7 (0x10), %0) (src_type=float32, io location=33 slots=1)
    16     %9 = f2f16 %8.x
    16    %10 = f2f16 %8.y
    16    %11 = f2f16 %8.z
    16    %12 = f2f16 %8.w
    16x2  %13 = vec2 %9, %10
    16x2  %14 = vec2 %11, %12
    16x2  %15 = vec2 %3, %4
    16x2  %16 = vec2 %5, %6
    16x4  %17 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16x2  %18 = ffma %15, %13, %17.xy
    16x2  %19 = ffma %16, %14, %17.zw
    16    %20 = mov %19.y
    32    %21 = @load_cumulative_coverage_pan
    32    %22 = @atest_pan (%21, %20)
    16x4  %23 = vec4 %18.x, %18.y, %19.x, %19.y
    64    %24 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%22, %24, %23) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}

";
        assert_eq!(before, want_before);
        assert_eq!(opt_vectorize(&mut sh), Ok(true));
        let want = "
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16x2   %3 = f2f16 %2.xy
    16x2   %4 = f2f16 %2.zw
    32     %5 = load_const (0x00000010 = 0.000000 = 16)
    32x4   %6 = @load_var_buf_pan (%5 (0x10), %0) (src_type=float32, io location=33 slots=1)
    16x2   %7 = f2f16 %6.xy
    16x2   %8 = f2f16 %6.zw
    16x2   %9 = vec2 %7.x, %7.y
    16x2  %10 = vec2 %8.x, %8.y
    16x2  %11 = vec2 %3.x, %3.y
    16x2  %12 = vec2 %4.x, %4.y
    16x4  %13 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16x2  %14 = ffma %11, %9, %13.xy
    16x2  %15 = ffma %12, %10, %13.zw
    16    %16 = mov %15.y
    32    %17 = @load_cumulative_coverage_pan
    32    %18 = @atest_pan (%17, %16)
    16x4  %19 = vec4 %14.x, %14.y, %15.x, %15.y
    64    %20 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%18, %20, %19) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
        /* Nothing of 16 bits is narrower than its width now. */
        assert_eq!(opt_vectorize(&mut sh), Ok(false));
    }

    /// 32-bit operations have width 1 (`bi_vectorize_filter`): no
    /// candidate, no progress.
    #[test]
    fn thirty_two_bit_lanes_stay() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let x = b.undef(2, 32).unwrap();
        b.alu_comps(NirOp::Fneg, 1, &[AluSrc::swz(x, &[0])]).unwrap();
        b.alu_comps(NirOp::Fneg, 1, &[AluSrc::swz(x, &[1])]).unwrap();
        let before = printed(&mut sh);
        assert_eq!(opt_vectorize(&mut sh), Ok(false));
        assert_eq!(printed(&mut sh), before);
    }

    /// No 32-bit operation is a candidate (`bi_vectorize_filter` width 1):
    /// a shader with the IDVS `if` is walked and left as it is. The
    /// shader is opt_cse's IDVS case after the pass.
    #[test]
    fn the_idvs_if_is_walked_and_left() {
        super::super::parse::check(super::super::Stage::Vertex, IDVS_IF, None, &mut opt_vectorize);
    }

    const IDVS_IF: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 dEQP_Position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // dEQP_Position
    32     %2 = @load_shader_output_pan
    32     %3 = load_const (0x00000001)
    32     %4 = iand %2, %3 (0x1)
    1      %5 = ine %4, %0 (0x0)
                // succs: b1 b2
    if %5 {
        block b1:   // preds: b0
        32     %6 = @load_idvs_output_buf_index_pan
        32     %7 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %8 = @lea_buf_pan (%7 (0x3d000000), %6)
        64     %9 = pack_64_2x32 %8
        64    %10 = load_const (0x0000000000000000)
        64    %11 = iadd %9, %10 (0x0)
                    @store_global (%1, %11) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
}
