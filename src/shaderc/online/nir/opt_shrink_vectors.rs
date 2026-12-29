// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Google LLC
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_shrink_vectors.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c (nir_scalar_chase_movs)
// Upstream-Copyright: Copyright (C) 2020 Google LLC (nir_opt_shrink_vectors.c)
// Upstream-Copyright: Copyright (C) 2014, 2016, 2018 Intel Corporation (nir_lower_flrp.c,
//    nir_lower_vars_to_ssa.c, nir_phi_builder.c, nir_deref.c, nir_opt_move.c,
//    nir_remove_dead_variables.c, nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_shrink_vectors(shader, false)`: defs lose the lanes no one
//! reads. Loads of the listed intrinsics and undefs drop trailing lanes;
//! ALU results and constants read only by ALU instructions drop any unread
//! or duplicate lane and their readers are reswizzled; a `vecN` read in
//! separate lane groups splits into smaller `vec`s.
//!
//! Panfrost calls it once, in `bi_optimize_late` (bifrost_nir.c:286,
//! docs/notes/mali-shader-nir.md 5.5), with `shrink_start` false. The walk
//! is Mesa's: blocks and instructions in reverse (`nir_foreach_instr_reverse`,
//! not `_safe`: the `vec`s a split inserts before the instruction are
//! visited next).
//!
//! Any control flow; a phi read only by ALU instructions drops its unread
//! lanes too. A sparse texture result is refused by name.

use super::super::MaliError;
use super::nir_builder::mov_alu;
use super::{
    metadata, op_is_vec, op_vec, AluSrc, Builder, Cursor, DefId, InstrId, Kind, NirIntrinsic, NirOp, Parent, PassError,
    Shader,
};

const PASS: &str = "nir_opt_shrink_vectors";

/// `is_only_used_by_alu` (:62-71).
fn is_only_used_by_alu(sh: &Shader, d: DefId) -> bool {
    sh.foreach_use(d).all(|s| match sh.src_parent(s) {
        Parent::Instr(u) => matches!(sh.instr(u).kind, Kind::Alu { .. }),
        Parent::If(_) => true,
    })
}

/// `reswizzle_alu_uses` (:49-60).
fn reswizzle_alu_uses(sh: &mut Shader, d: DefId, reswizzle: &[u8; 16]) -> Result<(), MaliError> {
    let mut s = sh.first_use(d);
    while !s.is_none() {
        let next = sh.next_use(s);
        if !sh.src_is_if(s) {
            let mut swizzle = sh.src(s).swizzle;
            for c in swizzle.iter_mut() {
                *c = reswizzle[*c as usize];
            }
            sh.set_src_swizzle(s, swizzle)?;
        }
        s = next;
    }
    Ok(())
}

/// `nir_round_up_components` (nir.h:130-133).
fn round_up_components(n: u32) -> u32 {
    if n > 5 {
        n.next_power_of_two()
    } else {
        n
    }
}

/// `round_up_components_no_vec5` (:73-77).
fn round_up_components_no_vec5(n: u32) -> u32 {
    if n > 4 {
        n.next_power_of_two()
    } else {
        n
    }
}

/// `nir_num_components_valid`.
fn num_components_valid(n: u32) -> bool {
    (1..=5).contains(&n) || n == 8 || n == 16
}

/// `shrink_dest_to_read_mask` (:79-147) with `shrink_start` false.
fn shrink_dest_to_read_mask(sh: &mut Shader, d: DefId) -> bool {
    let n = sh.def(d).comps as u32;
    if n == 1 {
        return false;
    }
    for s in sh.foreach_use(d) {
        if let Parent::Instr(u) = sh.src_parent(s) {
            if matches!(sh.instr(u).kind, Kind::Intrinsic { .. }) {
                return false;
            }
        }
    }
    let mask = sh.def_components_read(d);
    if mask == 0 || mask == (1 << n) - 1 {
        return false;
    }
    let last_bit = 32 - mask.leading_zeros();
    let rounded = round_up_components_no_vec5(last_bit);
    if n > rounded {
        sh.def_mut(d).comps = rounded as u8;
        return true;
    }
    false
}

/// `nir_scalar_chase_movs` (nir.c:3152-3167) from lane `comp` of `d`.
pub(super) fn scalar_resolved(sh: &Shader, mut d: DefId, mut comp: u8) -> (DefId, u8) {
    loop {
        let i = sh.def_instr(d);
        let Kind::Alu { op, .. } = sh.instr(i).kind else { break };
        if op == NirOp::Mov {
            let s = sh.instr_src(i, 0);
            comp = sh.src(s).swizzle[comp as usize];
            d = sh.src_def(s);
        } else if op_is_vec(op) {
            let s = sh.instr_src(i, comp as u32);
            comp = sh.src(s).swizzle[0];
            d = sh.src_def(s);
        } else {
            break;
        }
    }
    (d, comp)
}

/// `create_smaller_vec` (:181-232).
fn create_smaller_vec(b: &mut Builder, vec: InstrId, mask: u32) -> Result<bool, MaliError> {
    /* Leave these for copy propagation. */
    if mask & mask.wrapping_sub(1) == 0 {
        return Ok(false);
    }
    let def = b.sh.instr(vec).def;
    let mut reswizzle = [0u8; 16];
    let mut srcs = [(DefId::NONE, 0u8); 16];
    let mut num_components = 0usize;
    for i in 0..b.sh.def(def).comps as usize {
        if (mask >> i) & 1 == 0 {
            continue;
        }
        let scalar = scalar_resolved(b.sh, def, i as u8);
        match srcs[..num_components].iter().position(|&s| s == scalar) {
            Some(j) => reswizzle[i] = j as u8,
            None => {
                srcs[num_components] = scalar;
                reswizzle[i] = num_components as u8;
                num_components += 1;
            }
        }
    }
    if !num_components_valid(num_components as u32) {
        return Ok(false);
    }
    if num_components == b.sh.def(def).comps as usize {
        return Ok(false);
    }
    /* nir_vec_scalars (nir_builder.c:403-425) */
    let mut alu_srcs = [AluSrc::from(DefId::NONE); 16];
    for (k, &(d, c)) in srcs[..num_components].iter().enumerate() {
        alu_srcs[k] = AluSrc::swz(d, &[c]);
    }
    let bits = b.sh.def(srcs[0].0).bits;
    let op = op_vec(num_components as u32).ok_or(MaliError::Defect(super::super::Defect::IrIndex))?;
    let i = b.sh.alu_create(op, &alu_srcs[..num_components], num_components as u8, bits)?;
    b.insert(i)?;
    let new_vec = b.sh.instr(i).def;
    let mut s = b.sh.first_use(def);
    while !s.is_none() {
        let next = b.sh.next_use(s);
        if !b.sh.src_is_if(s) && b.sh.src_components_read(s) & mask != 0 {
            b.sh.src_rewrite(s, new_vec);
        }
        s = next;
    }
    reswizzle_alu_uses(b.sh, new_vec, &reswizzle)?;
    Ok(true)
}

/// `opt_shrink_or_split_vector` (:234-276).
fn opt_shrink_or_split_vector(b: &mut Builder, vec: InstrId) -> Result<bool, MaliError> {
    let def = b.sh.instr(vec).def;
    let mut use_masks = [0u32; 16];
    let mut count = 0;
    for s in b.sh.foreach_use_including_if(def) {
        let Parent::Instr(u) = b.sh.src_parent(s) else { return Ok(false) };
        if !matches!(b.sh.instr(u).kind, Kind::Alu { .. }) {
            return Ok(false);
        }
        let read = b.sh.src_components_read(s);
        match (0..count).find(|&i| use_masks[i] & read != 0) {
            Some(i) => {
                use_masks[i] |= read;
                /* Merge overlapping use_masks. */
                let mut k = i + 1;
                for j in i + 1..count {
                    if use_masks[i] & use_masks[j] != 0 {
                        use_masks[i] |= use_masks[j];
                    } else {
                        use_masks[k] = use_masks[j];
                        k += 1;
                    }
                }
                count = k;
            }
            None => {
                use_masks[count] = read;
                count += 1;
            }
        }
    }
    let mut progress = false;
    for &m in &use_masks[..count] {
        progress |= create_smaller_vec(b, vec, m)?;
    }
    Ok(progress)
}

/// `opt_shrink_vectors_alu` (:278-360).
fn opt_shrink_vectors_alu(b: &mut Builder, i: InstrId) -> Result<bool, MaliError> {
    let Kind::Alu { op, .. } = b.sh.instr(i).kind else { return Ok(false) };
    let def = b.sh.instr(i).def;
    let n = b.sh.def(def).comps as usize;
    if n == 1 {
        return Ok(false);
    }
    if op_is_vec(op) {
        return opt_shrink_or_split_vector(b, i);
    }
    let info = op.info();
    if info.output_size != 0 {
        return Ok(false);
    }
    if !is_only_used_by_alu(b.sh, def) {
        return Ok(false);
    }
    let mask = b.sh.def_components_read(def);
    if mask == 0 {
        return Ok(false);
    }
    let num_inputs = info.num_inputs as u32;
    let mut reswizzle = [0u8; 16];
    let mut num_components = 0;
    let mut progress = false;
    for i_lane in 0..n {
        if (mask >> i_lane) & 1 == 0 {
            continue;
        }
        let mut j = 0;
        while j < num_components {
            let duplicate = (0..num_inputs).all(|k| {
                let swz = b.sh.src(b.sh.instr_src(i, k)).swizzle;
                info.input_sizes[k as usize] == 0 && swz[i_lane] == swz[j]
            });
            if duplicate {
                reswizzle[i_lane] = j as u8;
                progress = true;
                break;
            }
            j += 1;
        }
        if j == num_components {
            for k in 0..num_inputs {
                let s = b.sh.instr_src(i, k);
                let mut swizzle = b.sh.src(s).swizzle;
                swizzle[num_components] = swizzle[i_lane];
                b.sh.set_src_swizzle(s, swizzle)?;
            }
            if i_lane != num_components {
                progress = true;
            }
            reswizzle[i_lane] = num_components as u8;
            num_components += 1;
        }
    }
    if progress {
        reswizzle_alu_uses(b.sh, def, &reswizzle)?;
    }
    let rounded = round_up_components(num_components as u32);
    if (rounded as usize) < n {
        progress = true;
    }
    b.sh.def_mut(def).comps = rounded as u8;
    Ok(progress)
}

/// `opt_shrink_vectors_load_const` (:420-466).
fn opt_shrink_vectors_load_const(sh: &mut Shader, i: InstrId) -> Result<bool, MaliError> {
    let def = sh.instr(i).def;
    let n = sh.def(def).comps as usize;
    if n == 1 || !is_only_used_by_alu(sh, def) {
        return Ok(false);
    }
    let mask = sh.def_components_read(def);
    if mask == 0 {
        return Ok(false);
    }
    let mut reswizzle = [0u8; 16];
    let mut num_components = 0;
    let mut progress = false;
    for lane in 0..n {
        if (mask >> lane) & 1 == 0 {
            continue;
        }
        let values = sh.const_values(i);
        match (0..num_components).find(|&j| values[lane] == values[j]) {
            Some(j) => {
                reswizzle[lane] = j as u8;
                progress = true;
            }
            None => {
                let v = values[lane];
                sh.const_values_mut(i)[num_components] = v;
                if lane != num_components {
                    progress = true;
                }
                reswizzle[lane] = num_components as u8;
                num_components += 1;
            }
        }
    }
    if progress {
        reswizzle_alu_uses(sh, def, &reswizzle)?;
    }
    let rounded = round_up_components(num_components as u32);
    if (rounded as usize) < n {
        progress = true;
    }
    sh.def_mut(def).comps = rounded as u8;
    Ok(progress)
}

/// `opt_shrink_vectors_intrinsic` (:362-401) for the intrinsics of the
/// table that its list names.
fn opt_shrink_vectors_intrinsic(sh: &mut Shader, i: InstrId) -> bool {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return false };
    match op {
        NirIntrinsic::LoadUbo
        | NirIntrinsic::LoadInput
        | NirIntrinsic::LoadInterpolatedInput
        | NirIntrinsic::LoadScratch
        | NirIntrinsic::LoadAttributePan => {
            let def = sh.instr(i).def;
            if !shrink_dest_to_read_mask(sh, def) {
                return false;
            }
            let n = sh.def(def).comps;
            if let Kind::Intrinsic { ref mut num_components, .. } = sh.instr_mut(i).kind {
                *num_components = n;
            }
            true
        }
        _ => false,
    }
}

/// `opt_shrink_vectors_phi` (:492-582): a phi read only by ALU
/// instructions drops the lanes they do not read (a read by an ALU
/// instruction whose only reader is the phi itself, through trivial
/// swizzles, does not count: a loop's update). Each source becomes a
/// `mov` of the kept lanes after its definition.
fn opt_shrink_vectors_phi(sh: &mut Shader, i: InstrId) -> Result<bool, MaliError> {
    let def = sh.instr(i).def;
    let n = sh.def(def).comps;
    if n == 1 {
        return Ok(false);
    }
    /* Ignore large vectors for now. */
    if n > 4 {
        return Ok(false);
    }
    let mut mask = 0u32;
    for s in sh.foreach_use(def) {
        let Parent::Instr(alu) = sh.src_parent(s) else { continue };
        let Kind::Alu { op, .. } = sh.instr(alu).kind else { return Ok(false) };
        let src_idx = sh.instr_srcs(alu).position(|x| x == s).unwrap_or(0) as u32;
        let src_read_mask = sh.alu_instr_src_read_mask(alu, src_idx);
        let alu_def = sh.instr(alu).def;
        /* Channels read only by the phi itself are not marked. */
        if sh.foreach_use(alu_def).any(|u| sh.src_parent(u) != Parent::Instr(i)) {
            mask |= src_read_mask;
        }
        /* Even so, the swizzles must be trivial. */
        let swz = sh.src(s).swizzle;
        if op_is_vec(op) {
            if src_idx != swz[0] as u32 {
                mask |= src_read_mask;
            }
        } else {
            /* nir_alu_has_trivial_src (nir.c:661-668) */
            let comps = sh.ssa_alu_instr_src_components(alu, src_idx);
            let trivial = sh.def(def).comps as u32 == comps && (0..comps as usize).all(|c| swz[c] as usize == c);
            if !trivial {
                mask |= src_read_mask;
            }
        }
    }
    /* If nothing was read, DCE. If everything was read, early out. */
    if mask == 0 || mask == (1 << n) - 1 {
        return Ok(false);
    }
    let mut num_components = 0u8;
    let mut reswizzle = [0u8; 16];
    let mut src_reswizzle = [0u8; 16];
    for c in 0..n {
        if (mask >> c) & 1 == 0 {
            continue;
        }
        src_reswizzle[num_components as usize] = c;
        reswizzle[c as usize] = num_components;
        num_components += 1;
    }
    sh.def_mut(def).comps = num_components;
    /* No swizzle on a phi source: a mov after its definition. */
    let mut s = sh.instr_srcs(i).next();
    while let Some(src) = s {
        s = sh.instr_srcs_after(src);
        let sd = sh.src_def(src);
        let at = sh.after_instr_and_phis(sh.def_instr(sd));
        let mut b = Builder::at(sh, at);
        let mut alu_src = AluSrc { def: sd, swizzle: [0; 16] };
        alu_src.swizzle[..num_components as usize].copy_from_slice(&src_reswizzle[..num_components as usize]);
        let mov = mov_alu(&mut b, alu_src, num_components)?;
        sh.src_rewrite(src, mov);
    }
    reswizzle_alu_uses(sh, def, &reswizzle)?;
    Ok(true)
}

/// `opt_shrink_vectors_instr` (:584-614).
fn opt_shrink_vectors_instr(sh: &mut Shader, i: InstrId) -> Result<bool, PassError> {
    match sh.instr(i).kind {
        Kind::Alu { .. } => {
            let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
            Ok(opt_shrink_vectors_alu(&mut b, i)?)
        }
        Kind::Tex(n) => {
            if sh.tex(n).is_sparse {
                return Err(PassError::Refused { pass: PASS, shape: "a sparse texture result" });
            }
            Ok(false)
        }
        Kind::Intrinsic { .. } => Ok(opt_shrink_vectors_intrinsic(sh, i)),
        Kind::LoadConst { .. } => Ok(opt_shrink_vectors_load_const(sh, i)?),
        Kind::Undef => {
            let d = sh.instr(i).def;
            Ok(shrink_dest_to_read_mask(sh, d))
        }
        Kind::Phi => Ok(opt_shrink_vectors_phi(sh, i)?),
        _ => Ok(false),
    }
}

/// `nir_opt_shrink_vectors(shader, false)` (:616-634): true when a def
/// lost a lane or a vec split.
pub fn opt_shrink_vectors(sh: &mut Shader) -> Result<bool, PassError> {
    /* The blocks, for nir_foreach_block_reverse; the refusal before any
     * change. */
    let mut n = 0;
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            if let Kind::Tex(t) = sh.instr(i).kind {
                if sh.tex(t).is_sparse {
                    return Err(PassError::Refused { pass: PASS, shape: "a sparse texture result" });
                }
            }
        }
        n += 1;
        block = sh.block_cf_tree_next(block);
    }
    let blocks = sh.arena.alloc_filled(n, super::BlockId::NONE).map_err(|_| MaliError::OutOfScratch)?;
    let mut block = sh.start_block();
    for b in blocks.iter_mut() {
        *b = block;
        block = sh.block_cf_tree_next(block);
    }
    let mut progress = false;
    for &block in blocks.iter().rev() {
        let mut i = sh.block_last_instr(block);
        while !i.is_none() {
            progress |= opt_shrink_vectors_instr(sh, i)?;
            /* After the instruction: the vecs a split put before it come next. */
            i = sh.instr_prev(i);
        }
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    extern crate std;
    use std::string::String;
    use std::vec;

    use super::super::parse::printed;
    use super::super::{
        AluSrc, AluType, Builder, DefId, IoSemantics, Ix, NirIndex, NirIntrinsic, NirOp, Shader, Stage,
    };
    use super::opt_shrink_vectors;
    use crate::shaderc::online::arena::Arena;

    /// `precision mediump float; gl_FragColor = v * w + u;` (v, w vec4
    /// varyings, u a vec4 uniform) as Mesa 26.2.1 has it before the
    /// `nir_opt_shrink_vectors` of `bi_optimize_late` (the dump drawn
    /// with `NIR_DEBUG=print_fs` on the drm-shim), with one change: Mesa's
    /// `f2fmp` is outside `REACHABLE` here (mediump is M3), so the eight
    /// conversions are `f2f16`, an op of the same shape the pass does not
    /// read; the expected texts below differ from Mesa's dumps by that
    /// name only.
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
        let w4 = b.alu(NirOp::Vec4, &[w[0].into(), w[1].into(), w[2].into(), w[3].into()]).unwrap();
        let v4 = b.alu(NirOp::Vec4, &[v[0].into(), v[1].into(), v[2].into(), v[3].into()]).unwrap();
        let m01 = b.alu_comps(NirOp::Fmul, 2, &[AluSrc::swz(v4, &[0, 1]), AluSrc::swz(w4, &[0, 1])]).unwrap();
        let m23 = b.alu_comps(NirOp::Fmul, 2, &[AluSrc::swz(v4, &[2, 3]), AluSrc::swz(w4, &[2, 3])]).unwrap();
        let ubo = [
            Ix::Set(NirIndex::Access, 0),
            Ix::Set(NirIndex::AlignMul, 1073741824),
            Ix::Set(NirIndex::AlignOffset, 0),
            Ix::Set(NirIndex::RangeBase, 0),
            Ix::Set(NirIndex::Range, 8),
        ];
        let u = b.intrinsic(NirIntrinsic::LoadUbo, 4, 16, &[zero, zero], &ubo).unwrap();
        let a01 = b.alu_comps(NirOp::Fadd, 2, &[m01.into(), AluSrc::swz(u, &[0, 1])]).unwrap();
        let a23 = b.alu_comps(NirOp::Fadd, 2, &[m23.into(), AluSrc::swz(u, &[2, 3])]).unwrap();
        let alpha = b.alu_comps(NirOp::Mov, 1, &[AluSrc::swz(a23, &[1])]).unwrap();
        let cov = b.intrinsic(NirIntrinsic::LoadCumulativeCoveragePan, 0, 32, &[], &[]).unwrap();
        let at = b.intrinsic(NirIntrinsic::AtestPan, 0, 32, &[cov, alpha], &[]).unwrap();
        let colour = b
            .alu(
                NirOp::Vec4,
                &[AluSrc::swz(a01, &[0]), AluSrc::swz(a01, &[1]), AluSrc::swz(a23, &[0]), AluSrc::swz(a23, &[1])],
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

    /// Each vec4 read as .xy by one `fmul` and .zw by the other splits
    /// into two vec2s before it; the vec4s stay, unread. Mesa's dumps
    /// before and after the pass (with `f2f16` for `f2fmp`).
    #[test]
    fn a_vec4_read_in_halves_splits_as_in_mesa() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        mediump_fs(&mut sh);
        let head = "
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
";
        let before = String::from(head)
            + "    16x4  %13 = vec4 %9, %10, %11, %12
    16x4  %14 = vec4 %3, %4, %5, %6
    16x2  %15 = fmul %14.xy, %13.xy
    16x2  %16 = fmul %14.zw, %13.zw
    16x4  %17 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16x2  %18 = fadd %15, %17.xy
    16x2  %19 = fadd %16, %17.zw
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
        assert_eq!(printed(&mut sh), before);
        assert_eq!(opt_shrink_vectors(&mut sh), Ok(true));
        let after = String::from(head)
            + "    16x2  %13 = vec2 %9, %10
    16x2  %14 = vec2 %11, %12
    16x4  %15 = vec4 %9, %10, %11, %12
    16x2  %16 = vec2 %3, %4
    16x2  %17 = vec2 %5, %6
    16x4  %18 = vec4 %3, %4, %5, %6
    16x2  %19 = fmul %16, %13
    16x2  %20 = fmul %17, %14
    16x4  %21 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16x2  %22 = fadd %19, %21.xy
    16x2  %23 = fadd %20, %21.zw
    16    %24 = mov %23.y
    32    %25 = @load_cumulative_coverage_pan
    32    %26 = @atest_pan (%25, %24)
    16x4  %27 = vec4 %22.x, %22.y, %23.x, %23.y
    64    %28 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%26, %28, %27) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), after);
    }

    /// `gl_Position = vec4(a_pos.xy, u_w, 1.0);` before `bi_optimize_late`'s
    /// `nir_opt_shrink_vectors` (Mesa 26.2.1, `NIR_DEBUG=print_vs` on the
    /// drm-shim), cut to the start block's lines before the IDVS `if`:
    /// the vec4 input load of which .xy is read becomes a vec2 load, as
    /// in Mesa's dump after the pass.
    #[test]
    fn an_input_load_drops_its_unread_lanes_as_in_mesa() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let f32 = AluType::FLOAT32.0 as i32;
        let z = b.imm(32, 0).unwrap();
        let io = IoSemantics { location: 15, num_slots: 1, ..Default::default() };
        let input = [
            Ix::Set(NirIndex::Base, 16777216),
            Ix::Set(NirIndex::Range, 1),
            Ix::Set(NirIndex::Component, 0),
            Ix::Set(NirIndex::DestType, f32),
            Ix::Io(io),
        ];
        let a = b.intrinsic(NirIntrinsic::LoadInput, 4, 32, &[z], &input).unwrap();
        let ubo = |off: i32| {
            [
                Ix::Set(NirIndex::Access, 0),
                Ix::Set(NirIndex::AlignMul, 1073741824),
                Ix::Set(NirIndex::AlignOffset, off),
                Ix::Set(NirIndex::RangeBase, 0),
                Ix::Set(NirIndex::Range, 4),
            ]
        };
        let u_w = b.intrinsic(NirIntrinsic::LoadUbo, 1, 32, &[z, z], &ubo(0)).unwrap();
        let one = b.imm(32, 1).unwrap();
        let scale = b.intrinsic(NirIntrinsic::LoadUbo, 3, 32, &[one, z], &ubo(0)).unwrap();
        let k16 = b.imm(32, 16).unwrap();
        let offset = b.intrinsic(NirIntrinsic::LoadUbo, 3, 32, &[one, k16], &ubo(16)).unwrap();
        b.imm_f32(1.0).unwrap();
        let x = |d: DefId, c: u8| AluSrc::swz(d, &[c]);
        let m0 = b.alu_comps(NirOp::Fmul, 1, &[x(a, 0), x(scale, 0)]).unwrap();
        let m1 = b.alu_comps(NirOp::Fmul, 1, &[x(a, 1), x(scale, 1)]).unwrap();
        let m2 = b.alu_comps(NirOp::Fmul, 1, &[u_w.into(), x(scale, 2)]).unwrap();
        for (k, m) in [m0, m1, m2].into_iter().enumerate() {
            b.alu_comps(NirOp::Fadd, 1, &[m.into(), x(offset, k as u8)]).unwrap();
        }
        let line = |lanes: &str| {
            std::format!(
                "    32{lanes}   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)\n"
            )
        };
        assert!(printed(&mut sh).contains(&line("x4")));
        assert_eq!(opt_shrink_vectors(&mut sh), Ok(true));
        let got = printed(&mut sh);
        assert!(got.contains(&line("x2")), "{got}");
        assert!(got.contains("    32x3   %4 = @load_ubo (%3 (0x1), %0 (0x0))"), "{got}");
        /* Nothing more to drop. */
        assert_eq!(opt_shrink_vectors(&mut sh), Ok(false));
    }

    /// The blocks are walked last to first, the IDVS `if`s' included.
    /// fsarith_218_shadowcmp (vertex), the nir_opt_shrink_vectors of
    /// bi_optimize_late (bifrost_nir.c:286).
    #[test]
    fn the_idvs_ifs_are_walked_backwards() {
        check(
            Stage::Vertex,
            THE_IDVS_IFS_ARE_WALKED_BACKWARDS_BEFORE,
            Some(THE_IDVS_IFS_ARE_WALKED_BACKWARDS_AFTER),
            &mut opt_shrink_vectors,
        );
    }

    const THE_IDVS_IFS_ARE_WALKED_BACKWARDS_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %2 = load_const (0x00000001)
    32x3   %3 = @load_ubo (%2 (0x1), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32     %4 = load_const (0x00000010 = 16)
    32x3   %5 = @load_ubo (%2 (0x1), %4 (0x10)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32     %6 = load_const (0x3f800000 = 1.000000 = 1065353216)
    32     %7 = fmul %1.x, %3.x
    32     %8 = fmul %1.y, %3.y
    32     %9 = fadd %7, %5.x
    32    %10 = fadd %8, %5.y
    32    %11 = mov %5.z
    32    %12 = @load_shader_output_pan
    32    %13 = iand %12, %2 (0x1)
    1     %14 = ine %13, %0 (0x0)
                // succs: b1 b2
    if %14 {
        block b1:   // preds: b0
        32    %15 = @load_idvs_output_buf_index_pan
        32    %16 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %17 = @lea_buf_pan (%16 (0x3d000000), %15)
        64    %18 = pack_64_2x32 %17
                    @store_global (%9, %18) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %19 = load_const (0x0000000000000004)
        64    %20 = iadd %19 (0x4), %18
                    @store_global (%10, %20) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %21 = load_const (0x0000000000000008)
        64    %22 = iadd %21 (0x8), %18
                    @store_global (%11, %22) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %23 = load_const (0x000000000000000c = 12)
        64    %24 = iadd %23 (0xc), %18
                    @store_global (%6 (0x3f800000), %24) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    const THE_IDVS_IFS_ARE_WALKED_BACKWARDS_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %2 = load_const (0x00000001)
    32x2   %3 = @load_ubo (%2 (0x1), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32     %4 = load_const (0x00000010 = 16)
    32x3   %5 = @load_ubo (%2 (0x1), %4 (0x10)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32     %6 = load_const (0x3f800000 = 1.000000 = 1065353216)
    32     %7 = fmul %1.x, %3.x
    32     %8 = fmul %1.y, %3.y
    32     %9 = fadd %7, %5.x
    32    %10 = fadd %8, %5.y
    32    %11 = mov %5.z
    32    %12 = @load_shader_output_pan
    32    %13 = iand %12, %2 (0x1)
    1     %14 = ine %13, %0 (0x0)
                // succs: b1 b2
    if %14 {
        block b1:   // preds: b0
        32    %15 = @load_idvs_output_buf_index_pan
        32    %16 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %17 = @lea_buf_pan (%16 (0x3d000000), %15)
        64    %18 = pack_64_2x32 %17
                    @store_global (%9, %18) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %19 = load_const (0x0000000000000004)
        64    %20 = iadd %19 (0x4), %18
                    @store_global (%10, %20) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %21 = load_const (0x0000000000000008)
        64    %22 = iadd %21 (0x8), %18
                    @store_global (%11, %22) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %23 = load_const (0x000000000000000c = 12)
        64    %24 = iadd %23 (0xc), %18
                    @store_global (%6 (0x3f800000), %24) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
    /// A vec4 phi of an `if` read only in lanes y and w by an `fadd`
    /// becomes a vec2 phi (`opt_shrink_vectors_phi`, :492-582): each
    /// source is a `mov` of lanes y and w after its constant, and the
    /// `fadd` reads lanes x and y. The constants, read only by the movs
    /// now, then shrink too. Traced by hand through Mesa 26.2.1's source.
    #[test]
    fn a_phi_drops_its_unread_lanes() {
        check(Stage::Fragment, PHI_BEFORE, Some(PHI_AFTER), &mut opt_shrink_vectors);
    }

    const PHI_BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    1     %1 = ieq %0 (0x0), %0 (0x0)
               // succs: b1 b2
    if %1 {
        block b1:  // preds: b0
        32x4  %2 = load_const (0x3f800000, 0x40000000, 0x40400000, 0x40800000) = (1.000000, 2.000000, 3.000000, 4.000000)
                   // succs: b3
    } else {
        block b2:  // preds: b0
        32x4  %3 = load_const (0x40a00000, 0x40c00000, 0x40e00000, 0x41000000) = (5.000000, 6.000000, 7.000000, 8.000000)
                   // succs: b3
    }
    block b3:  // preds: b1 b2
    32x4  %4 = phi b1: %2 (1.000000, 2.000000, 3.000000, 4.000000), b2: %3 (5.000000, 6.000000, 7.000000, 8.000000)
    32    %5 = fadd %4.y, %4.w
               // succs: b4
    block b4:
}
";

    const PHI_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    1     %1 = ieq %0 (0x0), %0 (0x0)
               // succs: b1 b2
    if %1 {
        block b1:  // preds: b0
        32x2  %2 = load_const (0x40000000, 0x40800000) = (2.000000, 4.000000)
        32x2  %3 = mov %2 (0x40000000, 0x40800000)
                   // succs: b3
    } else {
        block b2:  // preds: b0
        32x2  %4 = load_const (0x40c00000, 0x41000000) = (6.000000, 8.000000)
        32x2  %5 = mov %4 (0x40c00000, 0x41000000)
                   // succs: b3
    }
    block b3:  // preds: b1 b2
    32x2  %6 = phi b1: %3, b2: %5
    32    %7 = fadd %6.x, %6.y
               // succs: b4
    block b4:
}
";
}
