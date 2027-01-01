// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Branches on a constant condition folded, and the code that only they
//! kept alive removed (issue #29232).
//!
//! The front end inlines every call and keeps the tree of the source
//! ([`ir::Node`]), so a function such as Mapbox's
//! `readFloat(base, (mask & (1u << 4u)) != 0u, header[1][3], fallback)`,
//! with `if (!isDataDriven) return fallback;` first, becomes a slot, an
//! `If` on `!((mask & 16) != 0)` and, before it, the reads of its
//! arguments. With the mask a literal the condition is a constant, yet
//! every back end kept the branch, the other arm and the uniform-block
//! reads made for it. Mesa removes them: constant folding and copy
//! propagation (`nir_opt_constant_folding`, `nir_copy_prop`), then dead
//! control flow and dead code (`nir_opt_dead_cf`, `nir_opt_dce`).
//!
//! This pass does the same on the IR, for every back end that compiles
//! from the module as the front end gives it (PowerVR, Vivante, V3D). The
//! Mali back end is left out: it rebuilds Mesa's own GLSL IR and NIR from
//! the module and runs Mesa's passes on it (`mali/cfdead.rs`), so its
//! input stays the front end's.
//!
//! Two steps:
//!
//! 1. One walk of the tree in program order. It knows the constant lanes
//!    of the scalar slots (a `StoreLocal` of a constant), and
//!    - reads a slot whose lanes are known as that constant;
//!    - folds an integer or bool operation whose operands are all
//!      constant ([`eval_int`]);
//!    - takes a `Bcsel` whose condition is one constant as the side it
//!      selects;
//!    - replaces an `If` on a constant condition by the arm it takes.
//!
//!    Float arithmetic is not folded here: each back end folds its float
//!    constants with its own exact rules (`fold.rs`). Integer and bool
//!    results have one answer on every GPU.
//! 2. Dead code removal: the live values are marked until nothing more
//!    is marked, then the tree is built once. What goes: an instruction
//!    whose value nothing live reads, a store to a slot that nothing live
//!    loads, and an `If` whose arms keep nothing (its condition is then
//!    not read either). This step runs on every module, folded or not.
//!
//!    Step 1 does not build a tree: it records, per input node, the arm a
//!    constant `If` takes and where a block stops running. Step 2 reads
//!    the input tree with those records.
//!
//! Instruction ids do not move: a folded instruction becomes the constant
//! of the same kind in its own place, and an instruction no node reaches
//! any more becomes a constant 0, so a pass that scans
//! [`Module::instrs`] (a back end's uniform rows, its samplers) does not
//! see what was removed. The per-value tables keep their entries, as
//! `lower::zero_varyings` keeps them for its constants.

use super::arena::{AVec, Arena, ArenaError};
use super::ir::{self, AluOp, InstrId, LocalId, Module, Node, Op, Range, Src, TexLod, ValueId, ValueKind};
use crate::shaderc::UniKey;

type Res<T> = Result<T, ArenaError>;

/// The front end's output with constant branches folded and dead code
/// removed ([`fold_module`]); the words of the compile's uniform key
/// (`shaderc::compile_uni_key`, a draw-time variant's) read as their
/// values.
///
/// A compile for a draw in which no `discard` can be reached
/// (`shaderc::LodKey::no_kill`, `kill_guard`) loses its discards first:
/// what only they kept alive goes with the rest of the dead code.
pub fn fold<'a>(a: &Arena<'a>, l: super::lower::Lowered<'a>) -> super::R<'a, super::lower::Lowered<'a>> {
    let bare;
    let m = if crate::shaderc::compile_lod_key().no_kill() {
        bare = super::kill_guard::without_discards(a, &l.module)?;
        &bare
    } else {
        &l.module
    };
    let module = fold_module_with(a, m, &crate::shaderc::compile_uni_key())?;
    Ok(super::lower::Lowered { module, ..l })
}

/// `m` with constant branches folded and dead code removed (the module
/// documentation says what goes). The result borrows `a` and `m`'s tables.
///
/// The pass runs on the front end's tables, before `lower::relocate` gives
/// them back, so its scratch adds to theirs. It keeps two things in `a`:
/// the new instruction list and the new tree, no larger than `m`'s. Its
/// working tables (each value's kind, the live marks, step 1's decisions)
/// are given back before it returns, and step 2 builds the tree once, not
/// once per round. When nothing changes, `m` comes back as it is and the
/// bump pointer is where it was.
pub fn fold_module<'a>(a: &Arena<'a>, m: &Module<'a>) -> Res<Module<'a>> {
    fold_module_with(a, m, &UniKey::NONE)
}

/// [`fold_module`], each word of the uniform array that `key` keys read as
/// its value: a `LoadUniform` all of whose lanes are keyed becomes the
/// constant, and a lane read from one only some of whose lanes are keyed is
/// that lane's value (Mapbox reads its mask as lane 0 of a `uvec4` row).
pub fn fold_module_with<'a>(a: &Arena<'a>, m: &Module<'a>, key: &UniKey) -> Res<Module<'a>> {
    let start = a.used();
    let instrs = a.alloc_copy(m.instrs)?;
    /* everything from here on is working tables, but the tree */
    let work = a.used();
    let n = instrs.len();
    let kinds = a.alloc_filled(n, ValueKind::Void)?;
    for i in 0..n {
        let k = m.value_kind(ValueId(i as u32), &kinds[..i]);
        kinds[i] = k;
    }
    let mut f = Fold {
        a,
        m,
        instrs,
        kinds,
        aliased: a.alloc_filled(n, false)?,
        alias: AVec::new(),
        key: *key,
        partly: AVec::new(),
        state: a.alloc_filled(m.nodes.len(), 0u8)?,
        changed: false,
    };
    let mut env = AVec::new();
    f.block(m.body, &mut env)?;
    env.release(a);
    /* Step 2: mark until nothing more is marked, then build the tree once
     * from the input tree and step 1's decisions. */
    let live = a.alloc_filled(n, false)?;
    let loaded = a.alloc_filled(m.locals.len(), false)?;
    while f.mark(m.body, live, loaded).0 {}
    /* each output node is one input node, so the input's count is room */
    let out = a.alloc_filled(m.nodes.len(), Node::Break)?;
    let reached = a.alloc_filled(n, false)?;
    let mut cursor = 0;
    let body = f.emit(m.body, live, out, &mut cursor, reached);
    if !f.changed && cursor == m.nodes.len() && reached.iter().all(|&r| r) {
        /* nothing folded, no node went, every instruction is reached: the
         * output would be `m` */
        // SAFETY: nothing allocated since `start` is read again: the result
        // is `m`, and `f` and the tables are dropped here.
        unsafe { a.reset_to(start) };
        return Ok(Module { ..*m });
    }
    /* an instruction no node reaches any more becomes a constant 0 */
    let Fold { instrs, .. } = f;
    for (op, r) in instrs.iter_mut().zip(reached.iter()) {
        if !*r {
            *op = Op::ConstI32([0; 4]);
        }
    }
    let out: &'a [Node] = out;
    // SAFETY: of what was allocated since `work` only the tree is read
    // again, through the slice `keep_only` returns; the working tables
    // (`kinds`, `aliased`, the alias list, the partly keyed loads, `state`,
    // `live`, `loaded`, `reached`) are not used after this.
    let nodes = unsafe { a.keep_only(work, &out[..cursor]) };
    Ok(Module { instrs, nodes, body, ..*m })
}

/// A word of a stage's uniform array that decides a branch, and what
/// reading it as a constant saves ([`branch_words`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct BranchWord {
    /// The dword offset in the stage's flat uniform array.
    pub dword: u16,
    /// The most instructions [`fold_module_with`] removed with this word
    /// read as one of the probe values (0, 1, all ones), against the module
    /// folded with no key.
    pub saved: u16,
}

/// The least saving a word must give to be reported ([`branch_words`]).
#[derive(Clone, Copy, Debug)]
pub enum MinSaved {
    /// So many instructions.
    Instrs(u16),
    /// So many eighths of what the module folded without a key runs.
    Eighths(u8),
}

/// Candidate words [`branch_words`] probes at most: the first ones the
/// module reads.
const MAX_PROBED_WORDS: usize = 64;

/// The values each candidate word is probed with: no bit, the low bit, every
/// bit. A mask's branches take the cheap side at 0, a bool's at either.
const PROBES: [u32; 3] = [0, 1, u32::MAX];

/// The words of `m`'s uniform array that decide a branch: an integer word
/// (an int, uint or bool row, a block member's included) read with a fixed
/// offset, which, read as one of [`PROBES`], leaves fewer `If`s and selects
/// than the module folded without it, and removes at least `min_saved`
/// of its instructions. At most `out.len()` of them, the largest saving first;
/// how many were written. A condition that needs two words at once is not
/// found (each word is probed alone).
///
/// Each probe is one [`fold_module_with`] run, given back to the arena
/// before the next. Only the words a condition can depend on are probed
/// ([`deciding_words`]): Mapbox's line shader reads 22 integer words, 6 of
/// them reach a condition.
pub fn branch_words(a: &Arena<'_>, m: &Module<'_>, min_saved: MinSaved, out: &mut [BranchWord]) -> Res<usize> {
    let mark = a.used();
    let mut cand = [0u16; MAX_PROBED_WORDS];
    let mut n_cand = 0;
    for (i, op) in m.instrs.iter().enumerate() {
        let Op::LoadUniform { dword_off, comps } = *op else { continue };
        /* the row's kind, from its declaration (no earlier value needed) */
        if m.value_kind(ValueId(i as u32), &[]) != ValueKind::Int {
            continue;
        }
        for lane in 0..u16::from(comps.clamp(1, 4)) {
            let d = dword_off.wrapping_add(lane);
            if n_cand < MAX_PROBED_WORDS && !cand[..n_cand].contains(&d) {
                cand[n_cand] = d;
                n_cand += 1;
            }
        }
    }
    /* only the words a condition can depend on are probed */
    let decide = deciding_words(a, m, &cand[..n_cand])?;
    // SAFETY: nothing allocated after `mark` is read again: only the bit
    // set is kept.
    unsafe { a.reset_to(mark) };
    if decide == 0 {
        return Ok(0);
    }
    let base = fold_module(a, m)?;
    let (base_cost, base_branches) = measure(&base);
    // SAFETY: as above: `base` is not used past this point, its two counts
    // are copied out.
    unsafe { a.reset_to(mark) };
    let min_saved = match min_saved {
        MinSaved::Instrs(n) => usize::from(n),
        MinSaved::Eighths(e) => base_cost * usize::from(e) / 8,
    };
    let mut found = 0usize;
    for (c, &d) in cand[..n_cand].iter().enumerate() {
        if decide & (1u64 << c) == 0 {
            continue;
        }
        let mut best: Option<u16> = None;
        for probe in PROBES {
            let key = UniKey { n: 1, dword: [d, 0, 0, 0], value: [probe, 0, 0, 0] };
            let f = fold_module_with(a, m, &key)?;
            let (cost, branches) = measure(&f);
            // SAFETY: as above: only the two counts are kept.
            unsafe { a.reset_to(mark) };
            if branches < base_branches {
                let saved = base_cost.saturating_sub(cost).min(usize::from(u16::MAX)) as u16;
                best = Some(best.map_or(saved, |b| b.max(saved)));
            }
        }
        let Some(saved) = best.filter(|&s| usize::from(s) >= min_saved) else { continue };
        let w = BranchWord { dword: d, saved };
        /* kept in descending order of saving, the smallest dropped */
        let at = out[..found].iter().position(|o| o.saved < saved).unwrap_or(found);
        if at < out.len() {
            let end = (found + 1).min(out.len());
            out.copy_within(at..end - 1, at + 1);
            out[at] = w;
            found = end;
        }
    }
    Ok(found)
}

/// Of the candidate words `cand` (at most 64), those an `If` condition or
/// a select's condition may depend on, as a bit set (bit c = `cand[c]`):
/// what each value is computed from, followed through every operation and
/// every slot (a slot is what any of its stores stored, wherever they
/// are), to a fixed point. It over-approximates; the probes decide.
fn deciding_words(a: &Arena<'_>, m: &Module<'_>, cand: &[u16]) -> Res<u64> {
    let from = a.alloc_filled(m.instrs.len(), 0u64)?;
    let slot = a.alloc_filled(m.locals.len(), 0u64)?;
    let word_bits = |off: u16, comps: u8| -> u64 {
        (0..u16::from(comps.clamp(1, 4))).fold(0u64, |acc, lane| {
            match cand.iter().position(|&d| d == off.wrapping_add(lane)) {
                Some(c) => acc | 1u64 << c,
                None => acc,
            }
        })
    };
    loop {
        let mut grew = false;
        for (i, op) in m.instrs.iter().enumerate() {
            let src = |s: Src| from.get(s.val.0 as usize).copied().unwrap_or(0);
            let bits = match *op {
                Op::LoadUniform { dword_off, comps } => word_bits(dword_off, comps),
                Op::LoadLocal { local, index: None, .. } => slot.get(local.0 as usize).copied().unwrap_or(0),
                Op::StoreLocal { src: s, index: None, .. } => src(s),
                /* only what step 1 folds carries a word on: an integer or
                 * bool operation, a select. A float operation, a read at
                 * an index (a block element, a texel) or an array slot
                 * stays unknown whatever the word is */
                Op::Alu(o, s) if o == AluOp::Bcsel || eval_int(o, [0; 4], [1; 4], [1; 4]).is_some() => {
                    s[..o.arity()].iter().fold(0, |acc, &x| acc | src(x))
                }
                _ => 0,
            };
            if let Op::StoreLocal { local, .. } = *op {
                if let Some(l) = slot.get_mut(local.0 as usize) {
                    grew |= *l | bits != *l;
                    *l |= bits;
                }
            }
            grew |= from[i] | bits != from[i];
            from[i] |= bits;
        }
        if !grew {
            break;
        }
    }
    fn conds(m: &Module<'_>, r: Range, from: &[u64], acc: &mut u64) {
        for n in &m.nodes[r.first as usize..(r.first + r.len) as usize] {
            match *n {
                Node::Instr(id) => {
                    if let Op::Alu(AluOp::Bcsel, s) = m.instrs[id.0 as usize] {
                        *acc |= from[s[0].val.0 as usize];
                    }
                }
                Node::If { cond, then_, else_ } => {
                    *acc |= from[cond.val.0 as usize];
                    conds(m, then_, from, acc);
                    conds(m, else_, from, acc);
                }
                Node::Loop { body, .. } => conds(m, body, from, acc),
                Node::Break | Node::Continue | Node::Return => {}
            }
        }
    }
    let mut acc = 0u64;
    conds(m, m.body, from, &mut acc);
    Ok(acc)
}

/// What a folded module still runs: the instructions its nodes reach that
/// are not constants, and its `If`s and selects.
fn measure(m: &Module<'_>) -> (usize, usize) {
    fn walk(m: &Module<'_>, r: Range, acc: &mut (usize, usize)) {
        for n in &m.nodes[r.first as usize..(r.first + r.len) as usize] {
            match *n {
                Node::Instr(id) => match m.instrs[id.0 as usize] {
                    Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) => {}
                    Op::Alu(AluOp::Bcsel, _) => {
                        acc.0 += 1;
                        acc.1 += 1;
                    }
                    _ => acc.0 += 1,
                },
                Node::If { then_, else_, .. } => {
                    acc.1 += 1;
                    walk(m, then_, acc);
                    walk(m, else_, acc);
                }
                Node::Loop { body, .. } => walk(m, body, acc),
                Node::Break | Node::Continue | Node::Return => {}
            }
        }
    }
    let mut acc = (0, 0);
    walk(m, m.body, &mut acc);
    acc
}

/// Known constant lanes of one scalar slot.
#[derive(Clone, Copy)]
struct Known {
    local: LocalId,
    lanes: [u32; 4],
    /// Which lanes are known (bit k = lane k).
    mask: u8,
}

/// Step 1's decisions on an input node ([`Fold::state`]).
const TAKE_THEN: u8 = 1;
const TAKE_ELSE: u8 = 2;
/// Nothing after this node in its block runs: it is an `If` whose arms
/// that run all jump.
const STOP: u8 = 4;

struct Fold<'s, 'a> {
    a: &'s Arena<'a>,
    m: &'s Module<'a>,
    /// The instructions, rewritten in place. A value is constant when its
    /// instruction is a constant (a bool is all ones or zero, as `eval.rs`
    /// has it): a folded one is rewritten to its constant.
    instrs: &'a mut [Op],
    /// Each value's kind, as the front end built it.
    kinds: &'a [ValueKind],
    /// The values read as another one through a swizzle (a folded
    /// `Bcsel`), each with its entry in `alias`. They are few, so a list.
    aliased: &'a mut [bool],
    alias: AVec<'a, (ValueId, Src)>,
    /// The uniform words read as constants ([`fold_module_with`]).
    key: UniKey,
    /// The `LoadUniform`s only some of whose lanes `key` keys: the load
    /// stays for its other lanes, and a reader of keyed lanes only reads
    /// the values (lanes, and which are keyed: bit k = lane k). Few, so a
    /// list.
    partly: AVec<'a, (ValueId, [u32; 4], u8)>,
    /// Per input node: `TAKE_THEN` or `TAKE_ELSE` for an `If` on a
    /// constant, which stands for the arm it takes; `STOP`.
    state: &'a mut [u8],
    /// Step 1 folded something.
    changed: bool,
}

const fn bool_bits(b: bool) -> u32 {
    if b {
        u32::MAX
    } else {
        0
    }
}

/// An integer or bool operation on constant lanes, as `eval.rs` defines
/// it, or `None` where this pass does not fold it: a float result, an
/// operation GLSL leaves undefined on these operands (a shift by 32 or
/// more), a division (left to the back end with its own rule for 0).
pub(crate) fn eval_int(op: AluOp, a: [u32; 4], b: [u32; 4], c: [u32; 4]) -> Option<[u32; 4]> {
    use AluOp::*;
    let i = |x: u32| x as i32;
    let lanes = |g: &dyn Fn(u32, u32, u32) -> u32| -> [u32; 4] { core::array::from_fn(|k| g(a[k], b[k], c[k])) };
    let shift_ok = || b.iter().all(|&y| y < 32);
    Some(match op {
        Iadd => lanes(&|x, y, _| i(x).wrapping_add(i(y)) as u32),
        Imul => lanes(&|x, y, _| i(x).wrapping_mul(i(y)) as u32),
        Ineg => lanes(&|x, _, _| i(x).wrapping_neg() as u32),
        Ishl if shift_ok() => lanes(&|x, y, _| x << y),
        Ishr if shift_ok() => lanes(&|x, y, _| (i(x) >> y) as u32),
        Ushr if shift_ok() => lanes(&|x, y, _| x >> y),
        Iand => lanes(&|x, y, _| x & y),
        Ior => lanes(&|x, y, _| x | y),
        Ixor => lanes(&|x, y, _| x ^ y),
        Inot => lanes(&|x, _, _| !x),
        Imin => lanes(&|x, y, _| i(x).min(i(y)) as u32),
        Imax => lanes(&|x, y, _| i(x).max(i(y)) as u32),
        Umin => lanes(&|x, y, _| x.min(y)),
        Umax => lanes(&|x, y, _| x.max(y)),
        Ilt => lanes(&|x, y, _| bool_bits(i(x) < i(y))),
        Ile => lanes(&|x, y, _| bool_bits(i(x) <= i(y))),
        Ieq => lanes(&|x, y, _| bool_bits(x == y)),
        Ine => lanes(&|x, y, _| bool_bits(x != y)),
        Ult => lanes(&|x, y, _| bool_bits(x < y)),
        Ule => lanes(&|x, y, _| bool_bits(x <= y)),
        Bnot => lanes(&|x, _, _| bool_bits(x == 0)),
        I2b => lanes(&|x, _, _| bool_bits(x != 0)),
        B2i => lanes(&|x, _, _| u32::from(x != 0)),
        /* all four lanes by contract (eval.rs); the result is lane 0 */
        Bany => [bool_bits(a.iter().any(|&x| x != 0)); 4],
        Ball => [bool_bits(a.iter().all(|&x| x != 0)); 4],
        Bcsel => lanes(&|x, y, z| if x != 0 { y } else { z }),
        _ => return None,
    })
}

/// The constant instruction of `kind` with these lanes; `None` for no
/// value.
fn const_op(kind: ValueKind, v: [u32; 4]) -> Option<Op> {
    match kind {
        ValueKind::Float => Some(Op::ConstF32(v)),
        ValueKind::Int => Some(Op::ConstI32(v.map(|x| x as i32))),
        ValueKind::Bool => Some(Op::ConstBool(v.map(|x| x != 0))),
        ValueKind::Void => None,
    }
}

/// `op` with every source passed through `f`. Exhaustive, as
/// [`Op::for_each_src`] is. A gradient (`TexLod::Grad`) names whole
/// values: `f` changes it only when the answer reads the value straight.
pub(super) fn map_srcs(op: Op, f: impl Fn(Src) -> Src) -> Op {
    let whole = |v: ValueId| {
        let s = f(Src::id(v));
        if s.swizzle == ir::SWIZZLE_IDENTITY {
            s.val
        } else {
            v
        }
    };
    match op {
        Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) => op,
        Op::Alu(o, s) => {
            let n = o.arity();
            Op::Alu(o, core::array::from_fn(|k| if k < n { f(s[k]) } else { s[k] }))
        }
        Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::Discard => op,
        Op::LoadUniformIdx { base_dw, stride_dw, len, index, comps } => {
            Op::LoadUniformIdx { base_dw, stride_dw, len, index: f(index), comps }
        }
        Op::StoreOutput { slot, src } => Op::StoreOutput { slot, src: f(src) },
        Op::LoadLocal { local, index, comps } => Op::LoadLocal { local, index: index.map(&f), comps },
        Op::StoreLocal { local, index, src, write_mask } => {
            Op::StoreLocal { local, index: index.map(&f), src: f(src), write_mask }
        }
        Op::Tex { dim, shadow, proj, ret, sampler, coord, lod, offset } => {
            let lod = match lod {
                TexLod::Implicit => TexLod::Implicit,
                TexLod::Bias(x) => TexLod::Bias(f(x)),
                TexLod::Lod(x) => TexLod::Lod(f(x)),
                TexLod::Fetch(x) => TexLod::Fetch(f(x)),
                TexLod::Grad { ddx, ddy } => TexLod::Grad { ddx: whole(ddx), ddy: whole(ddy) },
            };
            Op::Tex { dim, shadow, proj, ret, sampler, coord: f(coord), lod, offset }
        }
        Op::TexSize { sampler, dim, lod } => Op::TexSize { sampler, dim, lod: f(lod) },
    }
}

/// Does `op` matter when nothing reads its value?
fn has_effect(op: &Op) -> bool {
    matches!(op, Op::StoreOutput { .. } | Op::Discard | Op::StoreLocal { .. })
}

impl<'a> Fold<'_, 'a> {
    /// `s` read through what its value aliases.
    fn resolve(&self, s: Src) -> Src {
        if !self.aliased[s.val.0 as usize] {
            return s;
        }
        match self.alias.as_slice().iter().find(|(v, _)| *v == s.val) {
            Some(&(_, t)) => Src { val: t.val, swizzle: s.swizzle.map(|k| t.swizzle[usize::from(k & 3)]) },
            None => s,
        }
    }

    /// The four lanes `s` reads, when its value is constant, or each lane
    /// it reads is a keyed lane of a load ([`Fold::partly`]).
    fn lanes(&self, s: Src) -> Option<[u32; 4]> {
        let v = match self.instrs[s.val.0 as usize] {
            Op::ConstF32(v) => v,
            Op::ConstI32(v) => v.map(|x| x as u32),
            Op::ConstBool(v) => v.map(bool_bits),
            Op::LoadUniform { .. } => {
                let &(_, v, known) = self.partly.as_slice().iter().find(|(id, ..)| *id == s.val)?;
                if s.swizzle.iter().any(|&k| known & (1 << (k & 3)) == 0) {
                    return None;
                }
                v
            }
            _ => return None,
        };
        Some(s.swizzle.map(|k| v[usize::from(k & 3)]))
    }

    /// A scalar slot this pass tracks: not an array.
    fn tracked(&self, l: LocalId) -> bool {
        self.m.locals.get(l.0 as usize).is_some_and(|d| d.array_len <= 1)
    }

    fn forget(env: &mut AVec<'a, Known>, l: LocalId, mask: u8) {
        let s = env.as_mut_slice();
        if let Some(k) = s.iter().position(|x| x.local == l) {
            s[k].mask &= !mask;
            if s[k].mask == 0 {
                let last = s.len() - 1;
                s.swap(k, last);
                env.pop();
            }
        }
    }

    fn learn(&self, env: &mut AVec<'a, Known>, l: LocalId, mask: u8, v: [u32; 4]) -> Res<()> {
        let k = match env.as_slice().iter().position(|x| x.local == l) {
            Some(k) => k,
            None => {
                env.push(self.a, Known { local: l, lanes: [0; 4], mask: 0 })?;
                env.len() - 1
            }
        };
        let e = &mut env.as_mut_slice()[k];
        for (lane, x) in v.iter().enumerate() {
            if mask & (1 << lane) != 0 {
                e.lanes[lane] = *x;
            }
        }
        e.mask |= mask;
        Ok(())
    }

    /// Step 1 for one instruction, in program order.
    fn instr(&mut self, id: InstrId, env: &mut AVec<'a, Known>) -> Res<()> {
        let i = id.0 as usize;
        let op = map_srcs(self.instrs[i], |s| self.resolve(s));
        self.instrs[i] = op;
        let kind = self.kinds[i];
        match op {
            Op::LoadUniform { dword_off, comps } if !self.key.is_none() => {
                let comps = comps.clamp(1, 4);
                let mut v = [0u32; 4];
                let mut known = 0u8;
                for (lane, x) in v.iter_mut().enumerate().take(usize::from(comps)) {
                    if let Some(k) = self.key.value_of(dword_off.wrapping_add(lane as u16)) {
                        *x = k;
                        known |= 1 << lane;
                    }
                }
                let all = ((1u16 << comps) - 1) as u8;
                if known == all {
                    /* the lanes past `comps` repeat the last, as the front
                     * end's constants do (a scalar is a splat) */
                    let last = usize::from(comps) - 1;
                    let v = core::array::from_fn(|lane| v[lane.min(last)]);
                    if let Some(c) = const_op(kind, v) {
                        self.instrs[i] = c;
                        self.changed = true;
                    }
                } else if known != 0 {
                    /* the load stays for its other lanes */
                    self.partly.push(self.a, (ValueId(id.0), v, known))?;
                }
            }
            Op::Alu(o, s) => {
                let n = o.arity();
                let src = |k: usize| if k < n { self.lanes(s[k]) } else { Some([0; 4]) };
                if let (Some(x), Some(y), Some(z)) = (src(0), src(1), src(2)) {
                    if let Some(c) = eval_int(o, x, y, z).and_then(|v| const_op(kind, v)) {
                        self.instrs[i] = c;
                        self.changed = true;
                    }
                } else if o == AluOp::Bcsel {
                    /* one condition for every lane: the value is that side */
                    if let Some(c) = self.lanes(s[0]) {
                        let side = if c.iter().all(|&x| x != 0) {
                            Some(s[1])
                        } else if c.iter().all(|&x| x == 0) {
                            Some(s[2])
                        } else {
                            None
                        };
                        if let Some(t) = side {
                            self.alias.push(self.a, (ValueId(id.0), t))?;
                            self.aliased[i] = true;
                            self.changed = true;
                        }
                    }
                }
            }
            Op::LoadLocal { local, index: None, comps } if self.tracked(local) => {
                let want = ((1u16 << comps.min(4)) - 1) as u8;
                if let Some(k) = env.as_slice().iter().find(|x| x.local == local && x.mask & want == want) {
                    /* A reader may read every lane (an identity swizzle on a
                     * scalar). The lanes past `comps` repeat the last one, as
                     * the front end's own constants do: a scalar is a splat.
                     * Zeros there made a back end's float fold refuse it
                     * (`1.0 / N` kept an `rcp` of [7, 0, 0, 0]) and kept
                     * scalar literals from packing four to a register. */
                    let last = usize::from(comps.clamp(1, 4)) - 1;
                    let v = core::array::from_fn(|lane| k.lanes[lane.min(last)]);
                    if let Some(c) = const_op(kind, v) {
                        self.instrs[i] = c;
                        self.changed = true;
                    }
                }
            }
            Op::StoreLocal { local, index: None, src, write_mask } if self.tracked(local) => match self.lanes(src) {
                Some(v) => self.learn(env, local, write_mask & 15, v)?,
                None => Self::forget(env, local, 15 & write_mask),
            },
            Op::StoreLocal { local, .. } => Self::forget(env, local, 15),
            _ => {}
        }
        Ok(())
    }

    /// The slots `r` stores to, anywhere inside it, forgotten.
    fn forget_stored(&self, r: Range, env: &mut AVec<'a, Known>) {
        for k in r.first..r.first + r.len {
            match self.m.nodes[k as usize] {
                Node::Instr(id) => {
                    if let Op::StoreLocal { local, .. } = self.m.instrs[id.0 as usize] {
                        Self::forget(env, local, 15);
                    }
                }
                Node::If { then_, else_, .. } => {
                    self.forget_stored(then_, env);
                    self.forget_stored(else_, env);
                }
                Node::Loop { body, .. } => self.forget_stored(body, env),
                Node::Break | Node::Continue | Node::Return => {}
            }
        }
    }

    fn copy_env(&self, env: &AVec<'a, Known>) -> Res<AVec<'a, Known>> {
        let mut c = AVec::with_capacity(self.a, env.len())?;
        c.extend_from_slice(self.a, env.as_slice())?;
        Ok(c)
    }

    /// `env` keeps what it and `other` agree on.
    fn meet(env: &mut AVec<'a, Known>, other: &AVec<'a, Known>) {
        let mut k = 0;
        while k < env.len() {
            let e = env.as_slice()[k];
            let mut mask = 0;
            if let Some(o) = other.as_slice().iter().find(|o| o.local == e.local) {
                for lane in 0..4 {
                    let bit = 1 << lane;
                    if e.mask & o.mask & bit != 0 && e.lanes[lane] == o.lanes[lane] {
                        mask |= bit;
                    }
                }
            }
            if mask == 0 {
                Self::forget(env, e.local, 15);
            } else {
                env.as_mut_slice()[k].mask = mask;
                k += 1;
            }
        }
    }

    fn set_env(&self, env: &mut AVec<'a, Known>, from: &AVec<'a, Known>) -> Res<()> {
        while env.pop().is_some() {}
        env.extend_from_slice(self.a, from.as_slice())
    }

    /// Step 1 over the input block `r`, recording in `state` what it
    /// decides. False when the block ends in a jump (`break`, `continue`,
    /// `return`, or an `If` whose arms that run all jump): nothing after
    /// it in the block runs.
    fn block(&mut self, r: Range, env: &mut AVec<'a, Known>) -> Res<bool> {
        for k in r.first..r.first + r.len {
            let ku = k as usize;
            match self.m.nodes[ku] {
                Node::Instr(id) => self.instr(id, env)?,
                Node::If { cond, then_, else_ } => {
                    if let Some(c) = self.lanes(self.resolve(cond)) {
                        /* the arm taken, in this block's place */
                        let take_then = c[0] != 0;
                        self.state[ku] = if take_then { TAKE_THEN } else { TAKE_ELSE };
                        self.changed = true;
                        if !self.block(if take_then { then_ } else { else_ }, env)? {
                            self.state[ku] |= STOP;
                            return Ok(false);
                        }
                        continue;
                    }
                    let mut entry = self.copy_env(env)?;
                    let t_ends = self.block(then_, env)?;
                    /* `entry` becomes the then arm's, `env` the entry's */
                    core::mem::swap(env, &mut entry);
                    let e_ends = self.block(else_, env)?;
                    match (t_ends, e_ends) {
                        (true, true) => Self::meet(env, &entry),
                        (true, false) => self.set_env(env, &entry)?,
                        _ => {}
                    }
                    entry.release(self.a);
                    if !t_ends && !e_ends {
                        self.state[ku] |= STOP;
                        return Ok(false);
                    }
                }
                Node::Loop { body, .. } => {
                    /* what the body stores is not known at its top, nor
                     * after the loop */
                    self.forget_stored(body, env);
                    let entry = self.copy_env(env)?;
                    self.block(body, env)?;
                    self.set_env(env, &entry)?;
                    entry.release(self.a);
                }
                Node::Break | Node::Continue | Node::Return => return Ok(false),
            }
        }
        Ok(true)
    }

    /// The input nodes of `r` that run: up to the first that ends the
    /// block, as step 1 saw it.
    fn runs(&self, r: Range) -> core::ops::Range<usize> {
        let (first, end) = (r.first as usize, (r.first + r.len) as usize);
        for k in first..end {
            let jump = matches!(self.m.nodes[k], Node::Break | Node::Continue | Node::Return);
            if jump || self.state[k] & STOP != 0 {
                return first..k + 1;
            }
        }
        first..end
    }

    /// The arm an `If` on a constant stands for.
    fn taken(&self, k: usize, then_: Range, else_: Range) -> Option<Range> {
        match self.state[k] & (TAKE_THEN | TAKE_ELSE) {
            TAKE_THEN => Some(then_),
            TAKE_ELSE => Some(else_),
            _ => None,
        }
    }

    /// Mark what the live code under `r` reads. Returns whether anything
    /// new was marked, and whether `r` keeps a node: a live instruction, a
    /// loop, a jump, or an `If` that keeps one. An `If` that keeps none
    /// goes, so its condition is read only when it keeps one; [`Fold::count`]
    /// is the same rule.
    fn mark(&self, r: Range, live: &mut [bool], loaded: &mut [bool]) -> (bool, bool) {
        let (mut grew, mut kept) = (false, false);
        /* backwards: a reader comes after what it reads */
        for k in self.runs(r).rev() {
            match self.m.nodes[k] {
                Node::Instr(id) => {
                    let i = id.0 as usize;
                    let op = self.instrs[i];
                    let stored = match op {
                        Op::StoreLocal { local, .. } => loaded.get(local.0 as usize).copied().unwrap_or(true),
                        _ => true,
                    };
                    if !live[i] && has_effect(&op) && stored {
                        live[i] = true;
                        grew = true;
                    }
                    if live[i] {
                        kept = true;
                        if let Op::LoadLocal { local, .. } = op {
                            if let Some(l) = loaded.get_mut(local.0 as usize) {
                                grew |= !*l;
                                *l = true;
                            }
                        }
                        op.for_each_src(|s| {
                            let v = &mut live[s.val.0 as usize];
                            grew |= !*v;
                            *v = true;
                        });
                    }
                }
                Node::If { cond, then_, else_ } => {
                    let (g, c) = match self.taken(k, then_, else_) {
                        Some(arm) => self.mark(arm, live, loaded),
                        None => {
                            let (g1, c1) = self.mark(then_, live, loaded);
                            let (g2, c2) = self.mark(else_, live, loaded);
                            let mut g = g1 | g2;
                            if c1 || c2 {
                                let v = &mut live[self.resolve(cond).val.0 as usize];
                                g |= !*v;
                                *v = true;
                            }
                            (g, c1 || c2)
                        }
                    };
                    grew |= g;
                    kept |= c;
                }
                Node::Loop { body, .. } => {
                    grew |= self.mark(body, live, loaded).0;
                    kept = true;
                }
                Node::Break | Node::Continue | Node::Return => kept = true,
            }
        }
        (grew, kept)
    }

    /// How many nodes the output block for `r` has.
    fn count(&self, r: Range, live: &[bool]) -> usize {
        let mut c = 0;
        for k in self.runs(r) {
            c += match self.m.nodes[k] {
                Node::Instr(id) => usize::from(live[id.0 as usize]),
                Node::If { then_, else_, .. } => match self.taken(k, then_, else_) {
                    Some(arm) => self.count(arm, live),
                    None => usize::from(self.count(then_, live) + self.count(else_, live) > 0),
                },
                _ => 1,
            };
        }
        c
    }

    /// The output block for `r` at `out[*cursor..]`, its inner blocks after
    /// it. Each output node is one input node: a live instruction, an `If`
    /// that keeps a node, a loop or a jump.
    fn emit(&self, r: Range, live: &[bool], out: &mut [Node], cursor: &mut usize, reached: &mut [bool]) -> Range {
        let len = self.count(r, live);
        let first = *cursor;
        *cursor += len;
        let mut at = first;
        self.fill(r, live, out, cursor, &mut at, reached);
        debug_assert_eq!(at, first + len);
        Range { first: first as u32, len: len as u32 }
    }

    /// The output nodes of `r` at `out[*at..]`; a constant `If` adds its
    /// arm's in its place.
    fn fill(
        &self,
        r: Range,
        live: &[bool],
        out: &mut [Node],
        cursor: &mut usize,
        at: &mut usize,
        reached: &mut [bool],
    ) {
        for k in self.runs(r) {
            let node = match self.m.nodes[k] {
                Node::Instr(id) if !live[id.0 as usize] => continue,
                n @ Node::Instr(id) => {
                    reached[id.0 as usize] = true;
                    n
                }
                Node::If { cond, then_, else_ } => match self.taken(k, then_, else_) {
                    Some(arm) => {
                        self.fill(arm, live, out, cursor, at, reached);
                        continue;
                    }
                    None if self.count(then_, live) + self.count(else_, live) == 0 => continue,
                    None => {
                        let then_ = self.emit(then_, live, out, cursor, reached);
                        let else_ = self.emit(else_, live, out, cursor, reached);
                        Node::If { cond: self.resolve(cond), then_, else_ }
                    }
                },
                Node::Loop { body, do_while } => {
                    Node::Loop { body: self.emit(body, live, out, cursor, reached), do_while }
                }
                j => j,
            };
            out[*at] = node;
            *at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::eval::{self, Inputs};
    use super::super::lower::compile_to_ir;
    use super::super::sema::Stage;
    use super::*;
    use ir::IoSlot;

    /// The instructions the nodes of `r` reach, in order.
    fn reached(m: &Module<'_>, r: Range, acc: &mut std::vec::Vec<Op>) {
        for n in &m.nodes[r.first as usize..(r.first + r.len) as usize] {
            match *n {
                Node::Instr(id) => acc.push(m.instrs[id.0 as usize]),
                Node::If { then_, else_, .. } => {
                    reached(m, then_, acc);
                    reached(m, else_, acc);
                }
                Node::Loop { body, .. } => reached(m, body, acc),
                _ => {}
            }
        }
    }

    fn ifs(m: &Module<'_>, r: Range) -> usize {
        m.nodes[r.first as usize..(r.first + r.len) as usize]
            .iter()
            .map(|n| match *n {
                Node::If { then_, else_, .. } => 1 + ifs(m, then_) + ifs(m, else_),
                Node::Loop { body, .. } => ifs(m, body),
                _ => 0,
            })
            .sum()
    }

    /// A vertex shader through the front end, then this pass: what the
    /// folded module reaches, its `If`s, and gl_Position from both modules
    /// for each uniform block in `inputs` (the original's, the folded one's).
    struct Folded {
        ops: std::vec::Vec<Op>,
        ifs: usize,
        ifs_before: usize,
        positions: std::vec::Vec<([u32; 4], [u32; 4])>,
    }

    fn fold_vs(src: &str, inputs: &[&[u32]]) -> Folded {
        let mut buf = std::vec![0u8; 4 << 20];
        let a = Arena::new(&mut buf);
        let l = compile_to_ir(&a, Stage::Vertex, src).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.msg));
        let f = fold_module(&a, &l.module).expect("scratch");
        let mut ops = std::vec::Vec::new();
        reached(&f, f.body, &mut ops);
        let pos = |m: &Module<'_>, u: &[u32]| {
            let o = eval::run(m, &Inputs { io: &[], uniforms: u }).expect("runs");
            o.output(IoSlot::Position).expect("stored")
        };
        let positions = inputs.iter().map(|u| (pos(&l.module, u), pos(&f, u))).collect();
        Folded { ops, ifs: ifs(&f, f.body), ifs_before: ifs(&l.module, l.module.body), positions }
    }

    fn loads(ops: &[Op]) -> usize {
        ops.iter().filter(|o| matches!(o, Op::LoadUniform { .. } | Op::LoadUniformIdx { .. })).count()
    }

    fn same(f: &Folded) {
        for (k, (want, got)) in f.positions.iter().enumerate() {
            assert_eq!(got, want, "input set {k}: the folded module computes something else");
        }
    }

    const F1: u32 = 0x3f80_0000;
    const F2: u32 = 0x4000_0000;
    const F3: u32 = 0x4040_0000;

    /// Mapbox's shape: a bit of a literal mask, passed to a function whose
    /// first statement returns the fallback when the bit is clear, with a
    /// uniform-block read passed in for the other arm. The `If`, the bit
    /// test and the block read all go. Revert check: without the `If` fold
    /// (`block` taking both arms) the `If` and both loads stay.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn a_branch_on_a_literal_mask_bit_and_its_block_read_go() {
        let src = "#version 300 es
layout(std140) uniform H { uvec4 header[2]; } h;
uniform vec4 fb;
float rf(bool d, uint off, float f) { if (!d) return f; return float(off) * 2.0; }
void main() { uint m = 0u; gl_Position = vec4(rf((m & (1u << 3u)) != 0u, h.header[0][3], fb.x)); }";
        let f = fold_vs(src, &[&[0, 0, 0, 7, 0, 0, 0, 0, F3, 0, 0, 0]]);
        same(&f);
        assert_eq!(f.ifs_before, 1);
        assert_eq!(f.ifs, 0, "the If on the constant bit is gone");
        assert_eq!(loads(&f.ops), 1, "only fb is read, not the header: {:?}", f.ops);
        assert!(!f.ops.iter().any(|o| matches!(o, Op::Alu(AluOp::Iand | AluOp::Ine | AluOp::Bnot, _))));
        /* the bit set: the other arm, and the header read stays */
        let f = fold_vs(&src.replace("uint m = 0u", "uint m = 8u"), &[&[0, 0, 0, 7, 0, 0, 0, 0, F3, 0, 0, 0]]);
        same(&f);
        assert_eq!(f.ifs, 0);
        assert_eq!(loads(&f.ops), 1, "only the header is read, not fb: {:?}", f.ops);
    }

    /// Integer and bool operations on constants fold; one on a uniform
    /// does not, and its branch stays.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn integer_and_bool_operations_on_constants_fold_and_a_uniform_one_does_not() {
        let src = "#version 300 es
uniform int u;
uniform vec4 a; uniform vec4 b;
void main() {
    int k = 5;
    int j = (k * 3 + 1) ^ 2;           /* 18 */
    bool t = j > 17 && !(j == 3) && (uint(j) >> 1u) == 9u && min(j, 4) == 4;
    vec4 p = a;
    if (t) p = b;
    if (u > 2) p += a;
    gl_Position = p;
}";
        let f = fold_vs(
            src,
            &[&[0, 0, 0, 0, F1, F1, F1, F1, F2, F2, F2, F2], &[3, 0, 0, 0, F1, F1, F1, F1, F2, F2, F2, F2]],
        );
        same(&f);
        assert_eq!(f.ifs_before, 2);
        assert_eq!(f.ifs, 1, "the If on u stays, the one on t goes");
        assert!(f.ops.iter().any(|o| matches!(o, Op::Alu(AluOp::Ilt, _))), "u > 2 stays: {:?}", f.ops);
        assert!(!f.ops.iter().any(|o| matches!(o, Op::Alu(AluOp::Imul | AluOp::Ixor | AluOp::Ushr | AluOp::Imin, _))));
    }

    /// `c ? x : y` with a constant `c` is the side it selects: the other
    /// side's read goes. A uniform condition keeps both.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn a_select_on_a_constant_is_the_side_it_selects() {
        let src = "#version 300 es
uniform vec4 a; uniform vec4 b;
void main() { bool c = false; gl_Position = c ? a : b; }";
        let f = fold_vs(src, &[&[F1, F1, F1, F1, F2, F3, F2, F3]]);
        same(&f);
        assert!(!f.ops.iter().any(|o| matches!(o, Op::Alu(AluOp::Bcsel, _))));
        assert_eq!(f.ops.iter().filter(|o| matches!(o, Op::LoadUniform { dword_off: 0, .. })).count(), 0);
        assert_eq!(loads(&f.ops), 1);
    }

    /// A slot stored in a loop is not known at the loop's top or after
    /// it, so a branch on it stays. Revert check: without
    /// `forget_stored` the `If` after the loop folds as if k were 0, and
    /// the outputs differ.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn a_slot_a_loop_stores_is_not_constant_in_or_after_the_loop() {
        let src = "#version 300 es
uniform int n;
uniform vec4 a; uniform vec4 b;
void main() {
    int k = 0;
    for (int i = 0; i < n; i++) { if (k == 0) { k = 1; } }
    gl_Position = k == 0 ? a : b;
}";
        let f = fold_vs(
            src,
            &[&[0, 0, 0, 0, F1, F1, F1, F1, F2, F2, F2, F2], &[4, 0, 0, 0, F1, F1, F1, F1, F2, F2, F2, F2]],
        );
        same(&f);
        assert_ne!(f.positions[0].0, f.positions[1].0, "the two runs differ, so the test can see a wrong fold");
        assert_eq!(f.ifs, f.ifs_before, "nothing folds: the loop's test, the If on k inside it");
    }

    /// After an `If` one of whose arms jumps, the slots are the other
    /// arm's; after one with no jump, what both arms agree on.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn after_a_branch_the_slots_are_what_the_arms_that_reach_it_agree_on() {
        let src = "#version 300 es
uniform int n;
uniform vec4 a; uniform vec4 b;
void main() {
    int k = 0;
    int same = 0;
    for (int i = 0; i < 4; i++) {
        if (i == n) { k = 2; same = 3; } else { k = 1; same = 3; }
        if (same == 3) { gl_Position = a; } else { gl_Position = b; }
        if (k == 1) break;
    }
}";
        let f = fold_vs(
            src,
            &[&[0, 0, 0, 0, F1, F1, F1, F1, F2, F2, F2, F2], &[9, 0, 0, 0, F1, F1, F1, F1, F2, F2, F2, F2]],
        );
        same(&f);
        /* `same == 3` folds; the loop's test, `i == n` and `k == 1` do not */
        assert_eq!(f.ifs, f.ifs_before - 1);
    }

    /// The same in GLSL ES 1.00, which a build that reports ES 2.0 takes
    /// (the tests above are ES 3.00): a function whose first statement
    /// returns the fallback under a constant condition.
    #[test]
    fn an_es100_branch_on_a_constant_and_its_uniform_read_go() {
        let src = "uniform vec4 fb; uniform vec4 hdr;
float rf(bool d, float off, float f) { if (!d) return f; return off * 2.0; }
void main() { int m = 0; gl_Position = vec4(rf(m == 1 || m > 4, hdr.w, fb.x)); }";
        let f = fold_vs(src, &[&[F3, 0, 0, 0, F1, 0, 0, F2]]);
        same(&f);
        assert!(f.ifs_before >= 1);
        assert_eq!(f.ifs, 0);
        assert_eq!(loads(&f.ops), 1, "only fb is read: {:?}", f.ops);
    }

    /// An operation GLSL leaves undefined on its operands, and every float
    /// operation, is not decided here.
    #[test]
    fn undefined_and_float_operations_are_not_folded() {
        assert_eq!(eval_int(AluOp::Ishl, [1; 4], [32, 0, 0, 0], [0; 4]), None);
        assert_eq!(eval_int(AluOp::Ushr, [8; 4], [u32::MAX; 4], [0; 4]), None);
        assert_eq!(eval_int(AluOp::Idiv, [8; 4], [2; 4], [0; 4]), None);
        assert_eq!(eval_int(AluOp::Fadd, [0; 4], [0; 4], [0; 4]), None);
        assert_eq!(eval_int(AluOp::I2f, [1; 4], [0; 4], [0; 4]), None);
        assert_eq!(eval_int(AluOp::Ishr, [(-8i32) as u32; 4], [1; 4], [0; 4]), Some([(-4i32) as u32; 4]));
        assert_eq!(eval_int(AluOp::Bany, [0, 0, 0, u32::MAX], [0; 4], [0; 4]), Some([u32::MAX; 4]));
        assert_eq!(eval_int(AluOp::Ult, [u32::MAX; 4], [1; 4], [0; 4]), Some([0; 4]), "unsigned");
        assert_eq!(eval_int(AluOp::Ilt, [u32::MAX; 4], [1; 4], [0; 4]), Some([u32::MAX; 4]), "signed");
    }

    /// An instruction no node reaches any more is a constant in the
    /// instruction list too: a pass that scans the list (a back end's
    /// uniform rows) does not see the removed block read. Revert check:
    /// without the loop that rewrites what `emit` did not reach, the load
    /// stays in the list.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn a_removed_instruction_leaves_no_load_in_the_list() {
        let src = "#version 300 es
layout(std140) uniform H { uvec4 header[2]; } h;
void main() { gl_Position = false ? vec4(h.header[1]) : vec4(1.0); }";
        let mut buf = std::vec![0u8; 1 << 20];
        let a = Arena::new(&mut buf);
        let l = compile_to_ir(&a, Stage::Vertex, src).unwrap_or_else(|e| panic!("{}", e.msg));
        assert!(l.module.instrs.iter().any(|o| matches!(o, Op::LoadUniform { .. })));
        let f = fold_module(&a, &l.module).expect("scratch");
        assert_eq!(f.instrs.len(), l.module.instrs.len(), "ids do not move");
        assert!(!f.instrs.iter().any(|o| matches!(o, Op::LoadUniform { .. })), "{:?}", f.instrs);
    }

    /// Mapbox's mask read from a block as lane 0 of a `uvec4` row, keyed
    /// to a value (a draw-time variant, issue #29236): the branches fold as
    /// for a literal mask, the row's other lanes (the offsets) are still
    /// read where the branch taken needs them, and the module computes what
    /// the original computes with that mask in the block. Revert check:
    /// without the partly keyed loads (`Fold::partly`) the load stays whole-unknown and
    /// nothing folds.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn a_keyed_lane_of_a_block_row_folds_the_branches_on_it() {
        let src = "#version 300 es
layout(std140) uniform H { uvec4 header[2]; } h;
uniform vec4 fb;
float rf(bool d, uint off, float f) { if (!d) return f; return float(off) * 2.0; }
void main() {
    uint m = h.header[0][0];
    gl_Position = vec4(rf((m & 1u) != 0u, h.header[0][3], fb.x), rf((m & 2u) != 0u, h.header[1][0], fb.y), 0.0, 1.0);
}";
        let mut buf = std::vec![0u8; 4 << 20];
        let a = Arena::new(&mut buf);
        let l = compile_to_ir(&a, Stage::Vertex, src).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.msg));
        let pos = |m: &Module<'_>, u: &[u32]| {
            let o = eval::run(m, &Inputs { io: &[], uniforms: u }).expect("runs");
            o.output(IoSlot::Position).expect("stored")
        };
        for mask in [0u32, 1, 2, 3] {
            let key = UniKey { n: 1, dword: [0, 0, 0, 0], value: [mask, 0, 0, 0] };
            let f = fold_module_with(&a, &l.module, &key).expect("scratch");
            assert_eq!(ifs(&f, f.body), 0, "mask {mask}: every If on a bit folds");
            let mut ops = std::vec::Vec::new();
            reached(&f, f.body, &mut ops);
            /* a header row for each set bit (the row of lane 0 stays
             * only for its offset lane), fb for each clear one */
            let rows = |lo: u16, hi: u16| {
                ops.iter()
                    .filter(|o| matches!(o, Op::LoadUniform { dword_off, .. } if (lo..hi).contains(dword_off)))
                    .count()
            };
            assert_eq!(rows(0, 8), mask.count_ones() as usize, "mask {mask}: {ops:?}");
            assert_eq!(rows(8, 12), 2 - mask.count_ones() as usize, "mask {mask}: {ops:?}");
            let u = [mask, 0, 0, 5, 7, 0, 0, 0, F1, F2, 0, 0];
            assert_eq!(pos(&f, &u), pos(&l.module, &u), "mask {mask}: the keyed module computes the same");
        }
    }

    /// The words a branch decides on are found, the largest saving first;
    /// a word read only as an offset (a block element's index) or only in
    /// float arithmetic is not one, nor is a word whose branch saves less
    /// than asked. Revert check: following a value through `LoadUniformIdx`
    /// in `deciding_words` keeps the answer (the probes decide) but probes
    /// every header word.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn the_words_a_branch_decides_on_are_found() {
        let src = "#version 300 es
layout(std140) uniform H { uvec4 header[2]; } h;
layout(std140) uniform P { vec4 props[8]; } p;
uniform bool u_small;
uniform vec4 fb;
float rf(bool d, uint off, float f) { if (!d) return f; vec4 v = p.props[off]; return v.x * v.y + v.z / v.w; }
void main() {
    uint m = h.header[0][0];
    vec4 r = vec4(rf((m & 1u) != 0u, h.header[0][3], fb.x), rf((m & 2u) != 0u, h.header[1][0], fb.y),
                  rf((m & 4u) != 0u, h.header[1][1], fb.z), float(h.header[1][2]));
    if (u_small) r.w += 1.0;
    gl_Position = r;
}";
        let mut buf = std::vec![0u8; 4 << 20];
        let a = Arena::new(&mut buf);
        let l = compile_to_ir(&a, Stage::Vertex, src).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.msg));
        let mut out = [BranchWord::default(); 4];
        let n = branch_words(&a, &l.module, MinSaved::Instrs(1), &mut out).expect("scratch");
        let small = l.module.uniforms.iter().find(|u| u.name == "u_small").expect("u_small").dword_off;
        assert_eq!(n, 2, "{:?}", &out[..n]);
        assert_eq!(out[0].dword, 0, "the mask first: {:?}", &out[..n]);
        assert_eq!(out[1].dword, small);
        assert!(out[0].saved > out[1].saved);
        /* a saving of an eighth: the mask clears it, the bool does not */
        let n = branch_words(&a, &l.module, MinSaved::Eighths(1), &mut out).expect("scratch");
        assert_eq!(n, 1);
        assert_eq!(out[0].dword, 0);
        /* no integer word, no probe */
        let l =
            compile_to_ir(&a, Stage::Vertex, "uniform vec4 fb; void main() { gl_Position = fb.x > 0.0 ? fb : -fb; }")
                .unwrap_or_else(|e| panic!("{}", e.msg));
        assert_eq!(branch_words(&a, &l.module, MinSaved::Instrs(0), &mut out).expect("scratch"), 0);
    }
}
