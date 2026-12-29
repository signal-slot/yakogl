// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_vectorize.c
// Upstream-Copyright: Copyright (C) 2015 Connor Abbott (nir_opt_vectorize.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_vectorize` with panfrost's `bi_vectorize_filter`: two ALU
//! operations that do the same thing to lanes of the same group of a
//! value (or to constants) become one operation over both, and two phis
//! of a block whose sources are such lanes become one phi, up to the
//! filter's width.
//!
//! Panfrost calls it in `bi_optimize_loop` (bifrost_nir.c:229) and
//! `bi_optimize_late` (:352), each right after `nir_lower_alu_width`
//! (docs/notes/mali-shader-nir.md 5.4, 5.5). With the filter's width 1 at
//! 32 bits nothing of 32 bits is a candidate (`instr_can_rewrite` wants
//! fewer components than the width); 16-bit operations and phis pair up
//! (the blend shader, the fp16 code of M3), 8-bit phis up to four.
//!
//! Mesa keeps the candidates in a hash set: `hash_instr` (:125-156) and
//! `instrs_equal` (:225-272). The set holds one instruction per class
//! (`_mesa_set_add` replaces an equal key, util/set.c:527-545), so the
//! result does not depend on the hash values: the port chains the
//! candidates by a hash of what Mesa's reads ([`hash_instr`]) and finds the
//! class in the chain by that data ([`hashes_equal`]) and by
//! `instrs_equal`. Both are needed: the two disagree in places (a phi's
//! constant sources hash their lane group, `phi_srcs_equal` ignores it;
//! `instrs_equal` masks the swizzles with the new instruction's width,
//! the hash with each one's own), and Mesa finds an entry only when both
//! say equal (util/set.c:338-341). The walk is Mesa's (blocks in order,
//! `nir_foreach_instr_safe`); a combined ALU instruction goes after the
//! first one, a combined phi after the first phi.
//!
//! Dominance is computed first (`nir_metadata_require`, with the block
//! indices the phi part compares); an entry that does not dominate is
//! replaced (:665-673).

use super::super::MaliError;
use super::lower_alu_width::bi_vectorize_filter;
use super::nir_builder::{def_rewrite_uses_with_alu_src, scalar_chase_movs, swizzle, vec_scalars};
use super::{metadata, AluSrc, BlockId, Builder, Cursor, DefId, InstrId, Kind, NirOp, Parent, PassError, Shader};

type R<T> = Result<T, PassError>;

/// A slot of [`InstrSet`]: a candidate and the next slot of its chain.
#[derive(Clone, Copy)]
struct Entry {
    instr: InstrId,
    next: u32,
}

/// The end of a chain.
const END: u32 = u32::MAX;

/// The set of candidates: one instruction per class, chained by
/// [`hash_instr`] at the time it was added. Whoever changes a source of a
/// candidate takes it out before and adds it again after, as Mesa does
/// (`rewrite_uses`, :344-350).
struct InstrSet<'s> {
    entries: &'s mut [Entry],
    len: usize,
    /// The first slot given back by [`InstrSet::remove`], chained.
    free: u32,
    /// The first slot of each chain; a power of two of them.
    heads: &'s mut [u32],
}

impl InstrSet<'_> {
    fn head(&self, sh: &Shader, i: InstrId) -> usize {
        hash_instr(sh, i) as usize & (self.heads.len() - 1)
    }

    /// The slots of the chain of `i`'s hash.
    fn chain(&self, sh: &Shader, i: InstrId) -> impl Iterator<Item = usize> + '_ {
        let at = |k: u32| (k != END).then_some(k as usize);
        core::iter::successors(at(self.heads[self.head(sh, i)]), move |&k| at(self.entries[k].next))
    }

    /// `_mesa_set_search` (util/set.c:323-357): the entry whose hash is
    /// `i`'s and that `instrs_equal(i, entry)` says is equal.
    fn search(&self, sh: &Shader, i: InstrId) -> Option<usize> {
        self.chain(sh, i).find(|&k| {
            let e = self.entries[k].instr;
            hashes_equal(sh, i, e) && instrs_equal(sh, i, e)
        })
    }

    /// `_mesa_set_add` (util/set.c:527-545): replace the entry of `i`'s
    /// class, or add one.
    fn add(&mut self, sh: &Shader, i: InstrId) -> Result<(), MaliError> {
        if let Some(k) = self.search(sh, i) {
            self.entries[k].instr = i;
            return Ok(());
        }
        let k = if self.free != END {
            let k = self.free;
            self.free = self.entries[k as usize].next;
            k
        } else {
            if self.len == self.entries.len() {
                return Err(MaliError::OutOfScratch);
            }
            self.len += 1;
            self.len as u32 - 1
        };
        let h = self.head(sh, i);
        self.entries[k as usize] = Entry { instr: i, next: self.heads[h] };
        self.heads[h] = k;
        Ok(())
    }

    /// `_mesa_set_remove` of the candidate `i` from the chain of `key`'s
    /// hash: `i` itself, with the sources it was added with, or what a
    /// search found it by. False when it is not there.
    fn remove(&mut self, sh: &Shader, key: InstrId, i: InstrId) -> bool {
        let h = self.head(sh, key);
        let mut before = None;
        let mut k = self.heads[h];
        while k != END {
            let Entry { instr, next } = self.entries[k as usize];
            if instr == i {
                match before {
                    Some(b) => self.entries[b as usize].next = next,
                    None => self.heads[h] = next,
                }
                self.entries[k as usize].next = self.free;
                self.free = k;
                return true;
            }
            before = Some(k);
            k = next;
        }
        false
    }
}

fn is_const(sh: &Shader, d: DefId) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. })
}

fn block_index(sh: &Shader, b: BlockId) -> u32 {
    sh.block(b).index
}

/// What `hash_alu_src` (:54-67) and `hash_src` (:46-52) hash of an ALU
/// source: the lane group of its first lane, and its def (none for a
/// constant).
fn alu_src_hash_key(sh: &Shader, i: InstrId, n: u32) -> (u32, Option<DefId>) {
    let max_vec = sh.instr(i).pass_flags as u32;
    let s = sh.instr_src(i, n);
    let d = sh.src_def(s);
    (sh.src(s).swizzle[0] as u32 & !max_vec.wrapping_sub(1), if is_const(sh, d) { None } else { Some(d) })
}

/// What `hash_phi_src` (:99-123) hashes of the source of `phi` from
/// `pred`, after the predecessor: the lane group of its chased first
/// lane, and a constant as such, an earlier block's def as itself, a
/// later block's (a loop back edge) as its instruction type and ALU op.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PhiSrcHash {
    Const,
    Def(DefId),
    Instr(core::mem::Discriminant<Kind>, Option<NirOp>),
}

fn phi_src_hash_key(sh: &Shader, phi: InstrId, s: super::SrcId) -> (u32, PhiSrcHash) {
    let max_vec = sh.instr(phi).pass_flags as u32;
    let pred = sh.src(s).pred;
    let chased = scalar_chase_movs(sh, sh.src_def(s), 0);
    let swizzle = chased.1 as u32 & !max_vec.wrapping_sub(1);
    let what = if is_const(sh, chased.0) {
        PhiSrcHash::Const
    } else if block_index(sh, pred) < block_index(sh, sh.instr(phi).block) {
        PhiSrcHash::Def(chased.0)
    } else {
        let kind = sh.instr(sh.def_instr(chased.0)).kind;
        let op = if let Kind::Alu { op, .. } = kind { Some(op) } else { None };
        PhiSrcHash::Instr(core::mem::discriminant(&kind), op)
    };
    (swizzle, what)
}

/// FNV-1a of the data [`hashes_equal`] compares: equal for two instructions
/// it says are equal. A phi's sources are added up, so that their order
/// does not count.
fn hash_instr(sh: &Shader, i: InstrId) -> u32 {
    let add = |h: u32, v: u32| (h ^ v).wrapping_mul(0x0100_0193);
    let ins = sh.instr(i);
    let h = match ins.kind {
        Kind::Alu { op, .. } => {
            let h = add(add(0x811c_9dc5, op as u32), sh.def(ins.def).bits as u32);
            (0..op.info().num_inputs as u32).fold(h, |h, n| {
                let (group, def) = alu_src_hash_key(sh, i, n);
                add(add(h, group), def.map_or(END, |d| d.0))
            })
        }
        Kind::Phi => {
            let h = add(add(0x811c_9dc5, ins.block.0), sh.def(ins.def).bits as u32);
            sh.instr_srcs(i).fold(h, |h, s| {
                let (group, what) = phi_src_hash_key(sh, i, s);
                let what = match what {
                    PhiSrcHash::Const => END,
                    PhiSrcHash::Def(d) => d.0,
                    /* a back edge: its instruction and op are left to the comparison */
                    PhiSrcHash::Instr(..) => END - 1,
                };
                h.wrapping_add(add(add(sh.src(s).pred.0, group), what))
            })
        }
        _ => 0,
    };
    h ^ h >> 15
}

/// `hash_instr(i1) == hash_instr(i2)` (:125-156), up to collisions of
/// the hash function: the same data hashed, each instruction with its
/// own width. A phi's hash is the product of its sources' (:137-139),
/// which does not depend on their order: every phi of a block has one
/// source per predecessor, so the sources are compared by predecessor.
fn hashes_equal(sh: &Shader, i1: InstrId, i2: InstrId) -> bool {
    match (sh.instr(i1).kind, sh.instr(i2).kind) {
        (Kind::Phi, Kind::Phi) => {
            if sh.instr(i1).block != sh.instr(i2).block
                || sh.def(sh.instr(i1).def).bits != sh.def(sh.instr(i2).def).bits
                || sh.instr_srcs(i1).count() != sh.instr_srcs(i2).count()
            {
                return false;
            }
            sh.instr_srcs(i1).all(|s1| match sh.phi_get_src_from_block(i2, sh.src(s1).pred) {
                Some(s2) => phi_src_hash_key(sh, i1, s1) == phi_src_hash_key(sh, i2, s2),
                None => false,
            })
        }
        (Kind::Alu { op: op1, .. }, Kind::Alu { op: op2, .. }) => {
            op1 == op2
                && sh.def(sh.instr(i1).def).bits == sh.def(sh.instr(i2).def).bits
                && (0..op1.info().num_inputs as u32).all(|n| alu_src_hash_key(sh, i1, n) == alu_src_hash_key(sh, i2, n))
        }
        _ => false,
    }
}

/// `phi_srcs_equal` (:177-223) of `s1` and `s2`, sources of phis of
/// `block` from the same predecessor.
fn phi_srcs_equal(sh: &Shader, block: BlockId, s1: super::SrcId, s2: super::SrcId, max_vec: u32) -> bool {
    if sh.src(s1).pred != sh.src(s2).pred {
        return false;
    }
    /* Phi sources have no swizzle: they are swizzled with movs. */
    let chased1 = scalar_chase_movs(sh, sh.src_def(s1), 0);
    let chased2 = scalar_chase_movs(sh, sh.src_def(s2), 0);
    if is_const(sh, chased1.0) && is_const(sh, chased2.0) {
        return true;
    }
    let mask = !max_vec.wrapping_sub(1);
    if (chased1.1 as u32 & mask) != (chased2.1 as u32 & mask) {
        return false;
    }
    /* A def already walked: the same def, as for ALU sources. */
    if block_index(sh, sh.src(s1).pred) < block_index(sh, block) {
        return chased1.0 == chased2.0;
    }
    /* A loop back edge, not walked yet: Mesa's guess that the two may be
     * vectorized later, the same instruction type and ALU op. */
    let (k1, k2) = (sh.instr(sh.def_instr(chased1.0)).kind, sh.instr(sh.def_instr(chased2.0)).kind);
    if core::mem::discriminant(&k1) != core::mem::discriminant(&k2) {
        return false;
    }
    match (k1, k2) {
        (Kind::Alu { op: op1, .. }, Kind::Alu { op: op2, .. }) => op1 == op2,
        _ => true,
    }
}

/// `instrs_equal` (:225-272): `i1` is the key looked for, `i2` the
/// entry (util/set.c:339); the widths are `i1`'s.
fn instrs_equal(sh: &Shader, i1: InstrId, i2: InstrId) -> bool {
    let max_vec = sh.instr(i1).pass_flags as u32;
    match (sh.instr(i1).kind, sh.instr(i2).kind) {
        (Kind::Phi, Kind::Phi) => {
            let block = sh.instr(i1).block;
            if block != sh.instr(i2).block || sh.def(sh.instr(i1).def).bits != sh.def(sh.instr(i2).def).bits {
                return false;
            }
            sh.instr_srcs(i1).all(|s1| match sh.phi_get_src_from_block(i2, sh.src(s1).pred) {
                Some(s2) => phi_srcs_equal(sh, block, s1, s2, max_vec),
                /* Mesa asserts the predecessor is one of the phi's. */
                None => false,
            })
        }
        (Kind::Alu { op: op1, .. }, Kind::Alu { op: op2, .. }) => {
            if op1 != op2 || sh.def(sh.instr(i1).def).bits != sh.def(sh.instr(i2).def).bits {
                return false;
            }
            let mask = !max_vec.wrapping_sub(1);
            (0..op1.info().num_inputs as u32).all(|n| {
                /* alu_srcs_equal (:166-175) and srcs_equal (:158-164) */
                let (s1, s2) = (sh.instr_src(i1, n), sh.instr_src(i2, n));
                if (sh.src(s1).swizzle[0] as u32 & mask) != (sh.src(s2).swizzle[0] as u32 & mask) {
                    return false;
                }
                let (d1, d2) = (sh.src_def(s1), sh.src_def(s2));
                d1 == d2 || (is_const(sh, d1) && is_const(sh, d2))
            })
        }
        _ => false,
    }
}

/// `phi_src_is_compatible` (:69-97): every component of the source is a
/// constant, or every one comes from one def within one lane group.
fn phi_src_is_compatible(sh: &Shader, def: DefId, max_vec: u32) -> bool {
    let first = scalar_chase_movs(sh, def, 0);
    let first_is_const = is_const(sh, first.0);
    let mask = !max_vec.wrapping_sub(1);
    for c in 1..sh.def(def).comps {
        let chased = scalar_chase_movs(sh, def, c);
        let chased_is_const = is_const(sh, chased.0);
        if first_is_const || chased_is_const {
            if first_is_const != chased_is_const {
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

/// `instr_can_rewrite` (:274-330).
fn instr_can_rewrite(sh: &Shader, i: InstrId) -> bool {
    let width = sh.instr(i).pass_flags as u32;
    /* The def's components, of the two kinds that have one here. */
    let comps = || sh.def(sh.instr(i).def).comps as usize;
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => {
            let comps = comps();
            if op == NirOp::Mov {
                return false;
            }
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
        Kind::Phi => {
            if comps() as u32 >= width {
                return false;
            }
            sh.instr_srcs(i).all(|s| phi_src_is_compatible(sh, sh.src_def(s), width))
        }
        _ => false,
    }
}

/// `nir_swizzle` of `new_def`'s lanes `first..first + n` for the uses
/// that are not ALU sources (:372-387).
fn swizzle_lanes(b: &mut Builder, new_def: DefId, first: u8, n: u8) -> Result<DefId, MaliError> {
    let swz: [u8; 16] = core::array::from_fn(|k| first + k as u8);
    swizzle(b, new_def, &swz[..n as usize])
}

/// `rewrite_uses` (:332-391).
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
                let candidate = set.remove(sh, user, user);
                sh.src_rewrite(s, new_def);
                if candidate {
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
                let mut swizzle = sh.src(s).swizzle;
                for c in swizzle.iter_mut().take(components as usize) {
                    *c += n1;
                }
                sh.set_src_swizzle(s, swizzle)?;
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

/// `get_first_non_const_phi_pred` (:393-414): of the predecessors that
/// are not loop back edges and whose source is not a constant, the first
/// in source order of the lowest index; `NONE` when there is none.
fn get_first_non_const_phi_pred(sh: &Shader, phi: InstrId) -> BlockId {
    let index = block_index(sh, sh.instr(phi).block);
    let mut result = BlockId::NONE;
    for s in sh.instr_srcs(phi) {
        let pred = sh.src(s).pred;
        /* A loop back edge source might not be a vector. */
        if index < block_index(sh, pred) {
            continue;
        }
        if !result.is_none() && block_index(sh, pred) > block_index(sh, result) {
            continue;
        }
        if is_const(sh, scalar_chase_movs(sh, sh.src_def(s), 0).0) {
            continue;
        }
        result = pred;
    }
    result
}

/// The refusal for an `assert` of `instr_try_combine_phi` that does not
/// hold (`instrs_equal` and `instr_can_rewrite` make them hold).
const PHI_ASSERT: PassError = PassError::Refused {
    pass: "nir_opt_vectorize",
    shape: "a phi pair that breaks an assert of instr_try_combine_phi",
};

/// `instr_try_combine_phi` (:430-546).
fn instr_try_combine_phi(sh: &mut Shader, phi1: InstrId, phi2: InstrId) -> R<Option<InstrId>> {
    let (def1, def2) = (sh.instr(phi1).def, sh.instr(phi2).def);
    let (c1, c2) = (sh.def(def1).comps, sh.def(def2).comps);
    let total = c1 + c2;
    let width = sh.instr(phi1).pass_flags;
    if total > width {
        return Ok(None);
    }
    let block = sh.instr(phi1).block;
    let bits = sh.def(def1).bits;
    let new_phi = sh.phi_create(total, bits)?;
    let mut b = Builder::at(sh, Cursor::AfterInstr(phi1));
    b.insert(new_phi)?;
    b.sh.instr_mut(new_phi).pass_flags = width;
    let new_def = b.sh.instr(new_phi).def;

    let mut dest_swizzle: [u8; 16] = core::array::from_fn(|k| k as u8);
    /* Avoid reverse swizzles at the new phi's sources: the lanes in the
     * order of the components they read at one predecessor
     * (`util_qsort_r` with `compare_scalar`, :416-428, a total order). */
    let swizzle_pred = get_first_non_const_phi_pred(b.sh, phi1);
    if !swizzle_pred.is_none() {
        let s1 = b.sh.phi_get_src_from_block(phi1, swizzle_pred).ok_or(PHI_ASSERT)?;
        let s2 = b.sh.phi_get_src_from_block(phi2, swizzle_pred).ok_or(PHI_ASSERT)?;
        let mut comp = [0u8; 16];
        for i in 0..c1 {
            comp[i as usize] = scalar_chase_movs(b.sh, b.sh.src_def(s1), i).1;
        }
        for i in 0..c2 {
            comp[(c1 + i) as usize] = scalar_chase_movs(b.sh, b.sh.src_def(s2), i).1;
        }
        dest_swizzle[..total as usize].sort_unstable_by_key(|&k| (comp[k as usize], k));
    }

    let mut s = b.sh.instr_srcs(phi1).next();
    while let Some(src1) = s {
        s = b.sh.instr_srcs_after(src1);
        let pred = b.sh.src(src1).pred;
        let src2 = b.sh.phi_get_src_from_block(phi2, pred).ok_or(PHI_ASSERT)?;
        let (d1, d2) = (b.sh.src_def(src1), b.sh.src_def(src2));
        let mut new_srcs = [(DefId::NONE, 0u8); 16];
        for (i, n) in new_srcs.iter_mut().enumerate().take(total as usize) {
            let comp = dest_swizzle[i];
            *n = if comp < c1 { scalar_chase_movs(b.sh, d1, comp) } else { scalar_chase_movs(b.sh, d2, comp - c1) };
        }
        let new_srcs = &new_srcs[..total as usize];
        let new_src = if is_const(b.sh, new_srcs[0].0) {
            let mut value = [0u64; 16];
            for (v, &(d, c)) in value.iter_mut().zip(new_srcs) {
                if !is_const(b.sh, d) {
                    return Err(PHI_ASSERT);
                }
                *v = b.sh.const_values(b.sh.def_instr(d))[c as usize];
            }
            b.cursor = b.sh.after_block_before_jump(pred);
            let bit_size = b.sh.def(d1).bits;
            b.load_const(bit_size, &value[..total as usize])?
        } else if block_index(b.sh, pred) < block_index(b.sh, block) {
            let def = new_srcs[0].0;
            let mut src_swizzle = [0u8; 16];
            for (z, &(d, c)) in src_swizzle.iter_mut().zip(new_srcs) {
                if d != def {
                    return Err(PHI_ASSERT);
                }
                *z = c;
            }
            b.cursor = b.sh.after_instr_and_phis(b.sh.def_instr(def));
            swizzle(&mut b, def, &src_swizzle[..total as usize])?
        } else {
            /* A loop back edge, not vectorized yet: a vec that copy
             * propagation cleans up if it is vectorized later. */
            b.cursor = b.sh.after_block_before_jump(pred);
            vec_scalars(&mut b, new_srcs)?
        };
        b.sh.phi_add_src(new_phi, pred, new_src)?;
    }

    b.cursor = b.sh.after_phis(block);
    let mut replace_phi1 = AluSrc { def: new_def, swizzle: [0; 16] };
    let mut replace_phi2 = AluSrc { def: new_def, swizzle: [0; 16] };
    for (i, &comp) in dest_swizzle.iter().enumerate().take(total as usize) {
        if comp < c1 {
            replace_phi1.swizzle[comp as usize] = i as u8;
        } else {
            replace_phi2.swizzle[(comp - c1) as usize] = i as u8;
        }
    }
    def_rewrite_uses_with_alu_src(&mut b, def1, replace_phi1)?;
    def_rewrite_uses_with_alu_src(&mut b, def2, replace_phi2)?;
    sh.instr_remove(phi1);
    sh.instr_remove(phi2);
    Ok(Some(new_phi))
}

/// `instr_try_combine_alu` (:548-612).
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
            /* Two constants: one constant of the lanes read (:577-595). */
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

/// `vec_instr_set_add_or_rewrite` (:650-686): true when `i` was combined.
fn vec_instr_set_add_or_rewrite(sh: &mut Shader, set: &mut InstrSet, i: InstrId) -> R<bool> {
    /* The width, for the swizzle groups. */
    let width = bi_vectorize_filter(sh, i);
    sh.instr_mut(i).pass_flags = width;
    if !instr_can_rewrite(sh, i) {
        return Ok(false);
    }
    if let Some(k) = set.search(sh, i) {
        let old = set.entries[k].instr;
        /* An entry that does not dominate is replaced (:665-673). */
        if !sh.block_dominates(sh.instr(old).block, sh.instr(i).block) {
            set.entries[k].instr = i;
            return Ok(false);
        }
        set.remove(sh, i, old);
        /* instr_try_combine (:614-636) */
        let new = match sh.instr(old).kind {
            Kind::Phi => instr_try_combine_phi(sh, old, i)?,
            _ => instr_try_combine_alu(sh, set, old, i)?,
        };
        if let Some(new) = new {
            if instr_can_rewrite(sh, new) {
                set.add(sh, new)?;
            }
            return Ok(true);
        }
    }
    set.add(sh, i)?;
    Ok(false)
}

/// An instruction that can come into the set: [`instr_can_rewrite`] wants
/// fewer components than the filter's width, which is 1 at 32 bits and
/// above, and both depend on the operation and its bit sizes alone.
fn may_be_candidate(sh: &Shader, i: InstrId) -> bool {
    matches!(sh.instr(i).kind, Kind::Alu { .. } | Kind::Phi)
        && sh.def(sh.instr(i).def).bits < 32
        && bi_vectorize_filter(sh, i) > 1
}

/// `nir_opt_vectorize(shader, bi_vectorize_filter, &gpu_id)` for v10
/// (`nir_opt_vectorize_impl`, :688-710): true when two instructions were
/// combined.
pub fn opt_vectorize(sh: &mut Shader) -> R<bool> {
    sh.calc_dominance();
    let mut n = 0;
    let mut block = sh.start_block();
    while !block.is_none() {
        n += sh.block_instrs(block).filter(|&i| may_be_candidate(sh, i)).count();
        block = sh.block_cf_tree_next(block);
    }
    /* At most one entry per instruction the filter gives a width above 1:
     * a combined one takes the place of two. */
    let arena = sh.arena;
    let oos = |_| MaliError::OutOfScratch;
    let entries = arena.alloc_filled(n, Entry { instr: InstrId::NONE, next: END }).map_err(oos)?;
    let heads = arena.alloc_filled((n / 2).next_power_of_two(), END).map_err(oos)?;
    let mut set = InstrSet { entries, len: 0, free: END, heads };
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

    /// Two 16-bit phis of an `if`'s merge, of lanes z and w of one value
    /// on one side and of constants on the other, become one 16x2 phi
    /// (`instr_try_combine_phi`, :430-546): its source from the then side
    /// a swizzle made after the value (`nir_after_instr_and_phis`), from
    /// the else side one constant at the end of that side; the `fadd`
    /// reads the new phi's lanes. The result is traced by hand through
    /// Mesa 26.2.1's source.
    #[test]
    fn two_phis_of_an_if_become_one() {
        super::super::parse::check(super::super::Stage::Fragment, IF_BEFORE, Some(IF_AFTER), &mut opt_vectorize);
    }

    /// The same, with the else side's constants read from lanes x and z
    /// of one constant: `phi_srcs_equal` calls them equal (:190-191), but
    /// `hash_phi_src` hashes their lane groups 0 and 2 (:105-107), so
    /// Mesa's set does not find the first phi and nothing is combined.
    #[test]
    fn constants_of_two_lane_groups_hash_apart() {
        super::super::parse::check(super::super::Stage::Fragment, GROUPS_BEFORE, None, &mut opt_vectorize);
    }

    /// Two 16-bit loop header phis, of lanes x and y before the loop and
    /// of two `fadd`s on the back edge, become one phi (`phi_srcs_equal`'s
    /// guess for a back edge, :203-222): the back-edge source a `vec2` of
    /// the two at the end of the loop body (:512-518). Then the two
    /// `fadd`s, reading lanes x and y of the new phi, become one, and the
    /// `vec2` reads its lanes (`rewrite_uses`). Traced by hand through
    /// Mesa 26.2.1's source.
    #[test]
    fn two_loop_phis_become_one_with_a_vec_on_the_back_edge() {
        super::super::parse::check(super::super::Stage::Fragment, LOOP_BEFORE, Some(LOOP_AFTER), &mut opt_vectorize);
    }

    const IF_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform mediump f16vec4)
    16x4   %1 = @load_deref (%0) (access=none)
    16     %2 = load_const (0x0000 = 0.000000)
    1      %3 = feq %1.x, %2 (0.000000)
                // succs: b1 b2
    if %3 {
        block b1:   // preds: b0
        16     %4 = mov %1.z
        16     %5 = mov %1.w
                    // succs: b3
    } else {
        block b2:   // preds: b0
        16     %6 = load_const (0x3c00 = 1.000000)
        16     %7 = load_const (0x4000 = 2.000000)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    16     %8 = phi b1: %4, b2: %6 (1.000000)
    16     %9 = phi b1: %5, b2: %7 (2.000000)
    16    %10 = fadd %8, %9
                // succs: b4
    block b4:
}
";

    const IF_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform mediump f16vec4)
    16x4   %1 = @load_deref (%0) (access=none)
    16x2   %2 = mov %1.zw
    16     %3 = load_const (0x0000 = 0.000000)
    1      %4 = feq %1.x, %3 (0.000000)
                // succs: b1 b2
    if %4 {
        block b1:   // preds: b0
        16     %5 = mov %1.z
        16     %6 = mov %1.w
                    // succs: b3
    } else {
        block b2:   // preds: b0
        16     %7 = load_const (0x3c00 = 1.000000 = 15360)
        16     %8 = load_const (0x4000 = 2.000000 = 16384)
        16x2   %9 = load_const (0x3c00, 0x4000) = (1.000000, 2.000000)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    16x2  %10 = phi b1: %2, b2: %9 (1.000000, 2.000000)
    16    %11 = fadd %10.x, %10.y
                // succs: b4
    block b4:
}
";

    const GROUPS_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform mediump f16vec4)
    16x4   %1 = @load_deref (%0) (access=none)
    16     %2 = load_const (0x0000 = 0.000000)
    1      %3 = feq %1.x, %2 (0.000000)
                // succs: b1 b2
    if %3 {
        block b1:   // preds: b0
        16     %4 = mov %1.z
        16     %5 = mov %1.w
                    // succs: b3
    } else {
        block b2:   // preds: b0
        16x4   %6 = load_const (0x3c00, 0x4000, 0x4200, 0x4400) = (1.000000, 2.000000, 3.000000, 4.000000)
        16     %7 = mov %6 (0x3c00, 0x4000, 0x4200, 0x4400).x
        16     %8 = mov %6 (0x3c00, 0x4000, 0x4200, 0x4400).z
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    16     %9 = phi b1: %4, b2: %7
    16    %10 = phi b1: %5, b2: %8
    16    %11 = fadd %9, %10
                // succs: b4
    block b4:
}
";

    const LOOP_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform mediump f16vec4)
    16x4   %1 = @load_deref (%0) (access=none)
    16     %2 = load_const (0x3c00 = 1.000000)
    16     %3 = mov %1.x
    16     %4 = mov %1.y
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        16     %5 = phi b0: %3, b4: %8
        16     %6 = phi b0: %4, b4: %9
        1      %7 = flt %5, %2 (1.000000)
                    // succs: b2 b3
        if %7 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        16     %8 = fadd %5, %2 (1.000000)
        16     %9 = fadd %6, %2 (1.000000)
                    // succs: b1
    }
    block b5:   // preds: b2
    16    %10 = fadd %5, %6
                // succs: b6
    block b6:
}
";

    const LOOP_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform mediump f16vec4)
    16x4   %1 = @load_deref (%0) (access=none)
    16x2   %2 = mov %1.xy
    16     %3 = load_const (0x3c00 = 1.000000)
    16     %4 = mov %1.x
    16     %5 = mov %1.y
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        16x2   %6 = phi b0: %2, b4: %9
        1      %7 = flt %6.x, %3 (1.000000)
                    // succs: b2 b3
        if %7 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        16x2   %8 = fadd %6, %3 (1.000000).xx
        16x2   %9 = vec2 %8.x, %8.y
                    // succs: b1
    }
    block b5:   // preds: b2
    16    %10 = fadd %6.x, %6.y
                // succs: b6
    block b6:
}
";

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
