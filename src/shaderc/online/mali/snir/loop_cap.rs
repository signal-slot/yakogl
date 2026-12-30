// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The pass counter of every loop the shader NIR path keeps: a DELIBERATE
//! deviation from Mesa 26.2.1, which has none
//! (docs/notes/mali-loop-board-failures.md).
//!
//! Mesa keeps a loop it cannot unroll with the GLSL test as its only exit.
//! Every back end of this project ends such a loop after
//! [`LOOP_CAP`](old_select::LOOP_CAP) passes (the PowerVR's and the V3D's
//! `UNIFORM_LOOP_CAP`, the GC7000's `loop_convert`, the old Mali walks'
//! `walk_kept_loop`), so that a bound read at run time cannot keep a job
//! running past the GPU's timeout (gl_test case 104), and gl_test reads the
//! capped count (case 98). This pass gives the shader NIR path the same
//! counter. It is no pass of Mesa's: it runs in the product alone
//! (product.rs), on the NIR at selection, after the last pass of the
//! pipeline, so the pipeline and the selection stay Mesa's and the measures
//! that compare them with Mesa's NIR and words do not see it.
//!
//! Per loop, the form of the old walks' counter, which counts down so that
//! the limit is one immediate before the loop and the compare reads zero:
//!
//! ```text
//! before the loop   %limit = load_const
//! header            %count = phi %limit (from before), %next (back edge)
//! at the test       %next = iadd %count, -1
//!                   %stop = ilt %next, 0
//!                   if (ior %test, %stop) break
//! ```
//!
//! The counter's words are the old walks' (the `CapEdit` lists of the
//! crate's tests hold for both paths): the limit a counted loop's count of
//! head entries, the step and its compare placed as the old walks place
//! them ([`cap_loop`]), the `ior` 32-bit, a 16-bit test read as its low
//! half (`LSHIFT_OR.i32 .., rt^.h0, 0x0.b00, rs^`). Where the old walks'
//! words differ from Mesa's past the counter, the rest stays Mesa's here
//! (tests.rs notes those programs).
//!
//! The test is the loop's first `if (c) break;` at the body's level with
//! nothing but constants and the `break` on its then side: every pass that reaches the
//! end of the body went through it. Where Mesa merged several exits into
//! that one terminator, the counter joins the first exit's mask. A loop without one, or whose header is entered
//! from more than the block before the loop and the body's end, is refused
//! by name, never left without a counter.
//!
//! The limit is the loop's own count of head entries when the test is `i OP
//! constant` on a counter stepped by a constant from a constant
//! ([`counted`]), so the counter never ends a loop the program bounds
//! itself (a constant `for` Mesa keeps because it is too long to unroll);
//! [`LOOP_CAP`](old_select::LOOP_CAP) for every other loop.
//!
//! The arch-7 path (product_bifrost.rs, [`cap_uncounted_loops`]) has no old
//! walk whose words it must repeat. It gives a counter only to a loop
//! no exit of which leaves by a count ([`bounded`]), so a loop the program
//! bounds by constants stays Mesa's, with other exits or without; it narrows the compare to a
//! 16-bit test's size; and as no other path takes what it refuses, a loop
//! without an exit to join gets one of its own ([`own_exit`]).

use super::super::select as old_select;
use super::opcodes::NirOp;
use super::{BlockId, Builder, CfId, CfKind, CfList, Cursor, DefId, InstrId, JumpKind, Kind, PassError, Shader, Stage};
use crate::shaderc::online::arena::AVec;
use crate::shaderc::online::loop_count::EXACT_PASSES_MAX;
use crate::shaderc::online::mali::MaliError;

const PASS: &str = "loop_cap";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// The loops one shader may keep with a counter (the old walks' table,
/// `nir::MAX_LOOPS`).
pub const MAX_LOOPS: usize = 16;

/// The exits one terminator may merge ([`cap_loop`]).
const MAX_MERGED: usize = 8;

/// The defs of the counters [`lower_loop_cap`] made: each loop's phi, its
/// step and its compare with 0, which the back end's schedulers look past
/// (bir.rs `Prog::cap`, `Prog::cap_words`).
#[derive(Clone, Copy)]
pub struct Caps {
    pub defs: [DefId; 3 * MAX_LOOPS],
    pub n: usize,
}

impl Caps {
    pub const NONE: Caps = Caps { defs: [DefId::NONE; 3 * MAX_LOOPS], n: 0 };

    pub fn defs(&self) -> &[DefId] {
        &self.defs[..self.n]
    }
}

/// The loops of `l` and of the nodes in it, outer ones first, in program
/// order.
fn loops_of<'a>(sh: &Shader<'_, 'a>, l: CfList, out: &mut AVec<'a, CfId>) -> R<()> {
    let mut c = l.first;
    while !c.is_none() {
        match sh.cf(c).kind {
            CfKind::Block(_) => {}
            CfKind::If { then_list, else_list, .. } => {
                loops_of(sh, then_list, out)?;
                loops_of(sh, else_list, out)?;
            }
            CfKind::Loop { body, cont, .. } => {
                out.push(sh.arena, c).map_err(|_| MaliError::OutOfScratch)?;
                loops_of(sh, body, out)?;
                loops_of(sh, cont, out)?;
            }
        }
        c = sh.cf(c).next;
    }
    Ok(())
}

/// List `l` is one block.
fn one_block(sh: &Shader, l: CfList) -> Option<BlockId> {
    match sh.cf(l.first).kind {
        CfKind::Block(b) if l.first == l.last => Some(b),
        _ => None,
    }
}

/// `nif` is `if (c) break;`: its then side one block holding the `break`
/// alone, or after the constants a phi past the loop takes from this exit
/// (`if (c) { hit = 1; break; }`), which the counter's exit takes too. Its
/// else side is empty or the rest of the body, which
/// `opt_if_loop_terminator` (nir_opt_if.c) moves there.
fn is_break_if(sh: &Shader, nif: CfId) -> bool {
    let CfKind::If { then_list, .. } = sh.cf(nif).kind else { return false };
    let Some(t) = one_block(sh, then_list) else { return false };
    let last = sh.block_last_instr(t);
    !last.is_none()
        && matches!(sh.instr(last).kind, Kind::Jump { kind: JumpKind::Break, .. })
        && sh.block_instrs(t).all(|i| i == last || matches!(sh.instr(i).kind, Kind::LoadConst { .. }))
}

/// The 32-bit constant `d` is, if it is one.
fn const32(sh: &Shader, d: DefId) -> Option<u32> {
    let i = sh.def_instr(d);
    let def = sh.def(d);
    (matches!(sh.instr(i).kind, Kind::LoadConst { .. }) && def.bits == 32 && def.comps == 1)
        .then(|| sh.const_values(i)[0] as u32)
}

/// The two sources' defs of the binary ALU instruction `i`, read whole.
fn binary(sh: &Shader, i: InstrId) -> Option<(NirOp, DefId, DefId)> {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return None };
    if sh.instr_num_srcs(i) != 2 {
        return None;
    }
    let (a, b) = (sh.instr_src(i, 0), sh.instr_src(i, 1));
    if sh.src_channel(a, 0) != 0 || sh.src_channel(b, 0) != 0 {
        return None;
    }
    Some((op, sh.src_def(a), sh.src_def(b)))
}

/// A counter of the loop whose header is `header`: `phi(init from before,
/// step(phi) from the body's end)` with `init` and the step's other
/// operand constants. Gives `(init, step, float)`.
fn stepped(sh: &Shader, phi: DefId, header: BlockId, pre: BlockId) -> Option<(u32, u32, bool)> {
    let i = sh.def_instr(phi);
    if !matches!(sh.instr(i).kind, Kind::Phi) || sh.instr(i).block != header || sh.def(phi).bits != 32 {
        return None;
    }
    let (mut init, mut latch) = (None, None);
    for s in sh.instr_srcs(i) {
        if sh.src_pred(s) == pre {
            init = const32(sh, sh.src_def(s));
        } else {
            latch = Some(sh.src_def(s));
        }
    }
    let (op, a, b) = binary(sh, sh.def_instr(latch?))?;
    let float = match op {
        NirOp::Iadd => false,
        NirOp::Fadd => true,
        _ => return None,
    };
    let step = if a == phi {
        const32(sh, b)?
    } else if b == phi {
        const32(sh, a)?
    } else {
        return None;
    };
    Some((init?, step, float))
}

/// How many times the loop's head is entered, the time it leaves included,
/// when the program fixes that: the times its test `cond` (true: leave) is
/// evaluated, and one more when the test reads the step (Mesa made a
/// do-while of a `for`, its first test known true and gone), which is the
/// old walks' count of the GLSL head test (`loop_cap_limit`,
/// `loop_count::constant_loop_entries`: `#0x66` for 101 passes). `cond` compares a
/// counter of the loop ([`stepped`]), or its step, with a constant. The
/// count is simulated, in i32 with every step checked for overflow or in
/// f32 on whole numbers of at most 2^24, as the shared rule of the other
/// back ends counts a constant `for`
/// (`loop_count::constant_loop_entries`); a loop still going after
/// [`EXACT_PASSES_MAX`] passes is not counted.
fn counted(sh: &Shader, cond: DefId, header: BlockId, pre: BlockId) -> Option<u32> {
    let (op, a, b) = binary(sh, sh.def_instr(cond))?;
    /* the counter's side and the constant's */
    let (var, bound, swapped) = match (const32(sh, a), const32(sh, b)) {
        (None, Some(k)) => (a, k, false),
        (Some(k), None) => (b, k, true),
        _ => return None,
    };
    /* the phi itself, or its step (a test after the step) */
    let (phi, after_step) = match stepped(sh, var, header, pre) {
        Some(_) => (var, false),
        None => {
            let (_, x, y) = binary(sh, sh.def_instr(var))?;
            let phi = if const32(sh, y).is_some() { x } else { y };
            (phi, true)
        }
    };
    let (init, step, float) = stepped(sh, phi, header, pre)?;
    if after_step {
        /* the test reads this loop's step, not another sum of the phi */
        let i = sh.def_instr(phi);
        let latch = sh.instr_srcs(i).find(|&s| sh.src_pred(s) != pre).map(|s| sh.src_def(s))?;
        if latch != var {
            return None;
        }
    }
    let mut passes = 0u32;
    if float {
        let (mut x, k, c) = (f32::from_bits(init), f32::from_bits(bound), f32::from_bits(step));
        if !whole(x) || !whole(k) || !whole(c) || c == 0.0 {
            return None;
        }
        loop {
            passes += 1;
            if passes > EXACT_PASSES_MAX + 1 {
                return None;
            }
            let v = if after_step { x + c } else { x };
            if !whole(v) {
                return None;
            }
            let (l, r) = if swapped { (k, v) } else { (v, k) };
            let leave = match op {
                NirOp::FltPan => l < r,
                NirOp::FgePan => l >= r,
                _ => return None,
            };
            if leave {
                return Some(passes + u32::from(after_step));
            }
            x += c;
        }
    }
    let (mut x, k, c) = (init as i32, bound as i32, step as i32);
    if c == 0 {
        return None;
    }
    loop {
        passes += 1;
        if passes > EXACT_PASSES_MAX + 1 {
            return None;
        }
        let v = if after_step { x.checked_add(c)? } else { x };
        let (l, r) = if swapped { (k, v) } else { (v, k) };
        let leave = match op {
            NirOp::IltPan => l < r,
            NirOp::IgePan => l >= r,
            NirOp::IeqPan => l == r,
            NirOp::InePan => l != r,
            _ => return None,
        };
        if leave {
            return Some(passes + u32::from(after_step));
        }
        x = x.checked_add(c)?;
    }
}

/// `x` is a whole number of at most 2^24 in size, where f32 sums are
/// exact (an `i32` holds it; no C library call, the crate is `no_std`).
fn whole(x: f32) -> bool {
    f32::from_bits(x.to_bits() & 0x7fff_ffff) <= 16_777_216.0 && (x as i32 as f32) == x
}

/// The two conditions `d` is true for when either is: an `ior`, which the
/// arch-7 lowering writes `bcsel a, a, b`.
fn either_of(sh: &Shader, d: DefId) -> Option<(DefId, DefId)> {
    let i = sh.def_instr(d);
    if let Some((op, a, b)) = binary(sh, i) {
        return (op == NirOp::Ior).then_some((a, b));
    }
    if !matches!(sh.instr(i).kind, Kind::Alu { op: NirOp::BcselPan, .. }) {
        return None;
    }
    let [c, a, b] = [0, 1, 2].map(|k| sh.instr_src(i, k));
    let whole = [c, a, b].iter().all(|&s| sh.src(s).swizzle[0] == 0);
    (whole && sh.src_def(c) == sh.src_def(a)).then(|| (sh.src_def(a), sh.src_def(b)))
}

/// `cond` leaves the loop by a count ([`counted`]): itself, or one of the
/// conditions an exit merges ([`either_of`]).
fn leaves_by_count(sh: &Shader, cond: DefId, header: BlockId, pre: BlockId) -> bool {
    let mut left = [cond; MAX_MERGED + 1];
    let mut n = 1;
    while n > 0 {
        n -= 1;
        let c = left[n];
        if counted(sh, c, header, pre).is_some() {
            return true;
        }
        if let Some((a, b)) = either_of(sh, c) {
            if n + 2 > left.len() {
                return false;
            }
            (left[n], left[n + 1]) = (a, b);
            n += 2;
        }
    }
    false
}

/// Some exit that every pass of the loop reaches leaves by a count, so the
/// loop ends without a counter whatever its other exits do. Every pass
/// reaches the nodes of the body's own level `l`, and past an
/// `if (c) break;` what stands on its else side.
fn bounded(sh: &Shader, l: CfList, header: BlockId, pre: BlockId) -> bool {
    let mut c = l.first;
    while !c.is_none() {
        if is_break_if(sh, c) {
            if let CfKind::If { cond, else_list, .. } = sh.cf(c).kind {
                if leaves_by_count(sh, sh.src_def(cond), header, pre) || bounded(sh, else_list, header, pre) {
                    return true;
                }
            }
        }
        c = sh.cf(c).next;
    }
    false
}

/// Whose words the counter gives (the module's head).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// The old Valhall walks'.
    Walks,
    /// Arch 7's: valid NIR, and nothing for a [`bounded`] loop.
    Bifrost,
}

/// The counter of a loop none of whose exits is a plain `if (c) break;` at
/// the body's level (`while (true) { .. if (c) { s = ..; break; } }`): its
/// step and an exit of its own at the end of the body, which every pass
/// that goes on reaches. The loop's values are closed first, so that every
/// def read after the loop is read through a phi there; from the counter's
/// exit each of those is 0.
fn own_exit(sh: &mut Shader, lp: CfId, pre: BlockId, header: BlockId) -> R<[DefId; 3]> {
    sh.convert_loop_to_lcssa(lp)?;
    let limit = Builder::at(sh, Cursor::AfterBlock(pre)).imm(32, u64::from(old_select::LOOP_CAP))?;
    let phi = sh.phi_create(1, 32)?;
    sh.instr_insert(Cursor::BeforeBlock(header), phi)?;
    let count = sh.instr(phi).def;
    let end = sh.cf_tree_last(lp);
    let mut b = Builder::at(sh, Cursor::AfterBlock(end));
    let minus_one = b.imm(32, 0xffff_ffff)?;
    let next = b.alu(NirOp::Iadd, &[count.into(), minus_one.into()])?;
    let zero = b.imm(32, 0)?;
    let stop = b.alu(NirOp::IltPan, &[next.into(), zero.into()])?;
    if b.sh.def(stop).bits != 32 {
        b.sh.def_mut(stop).bits = 32;
    }
    b.push_if(stop)?;
    /* the values the phis after the loop take from here */
    let after = b.sh.cf_tree_first(b.sh.cf(lp).next);
    let mut zeros = AVec::new();
    let mut i = b.sh.block_first_instr(after);
    while !i.is_none() && matches!(b.sh.instr(i).kind, Kind::Phi) {
        let (comps, bits) = {
            let d = b.sh.def(b.sh.instr(i).def);
            (d.comps, d.bits)
        };
        let z = b.load_const(bits, &[0; 16][..usize::from(comps)])?;
        zeros.push(b.sh.arena, (i, z)).map_err(|_| MaliError::OutOfScratch)?;
        i = b.sh.instr_next(i);
    }
    b.jump(JumpKind::Break)?;
    let left = match b.cursor {
        Cursor::AfterInstr(j) => b.sh.instr(j).block,
        _ => return refuse("a jump the builder does not stand after"),
    };
    for k in 0..zeros.len() {
        let (i, z) = zeros[k];
        sh.phi_add_src(i, left, z)?;
    }
    let last = sh.cf_tree_last(lp);
    sh.phi_add_src(phi, pre, limit)?;
    sh.phi_add_src(phi, last, next)?;
    Ok([count, next, stop])
}

/// The counter of loop `lp`: its three defs, or `None` for a loop that
/// `form` leaves as it is.
fn cap_loop(sh: &mut Shader, lp: CfId, form: Form) -> R<Option<[DefId; 3]>> {
    let CfKind::Loop { body, cont, .. } = sh.cf(lp).kind else { return refuse("a node that is no loop") };
    if !cont.first.is_none() {
        return refuse("a loop with a continue construct");
    }
    let header = sh.cf_tree_first(lp);
    let last = sh.cf_tree_last(lp);
    let pre = sh.cf_tree_last(sh.cf(lp).prev);
    let preds = sh.block_preds(header);
    if form == Form::Bifrost && preds == [pre] {
        /* no back edge: the body runs once (a `switch` whose every way ends
         * in its `break`) */
        return Ok(None);
    }
    if preds.len() != 2 || !preds.contains(&pre) || !preds.contains(&last) || pre == last {
        return refuse("a loop entered from more than the block before it and its body's end");
    }
    if form == Form::Bifrost && bounded(sh, body, header, pre) {
        return Ok(None);
    }
    /* the test: the first `if (c) break;` at the body's level */
    let mut nif = body.first;
    while !nif.is_none() && !is_break_if(sh, nif) {
        nif = sh.cf(nif).next;
    }
    if nif.is_none() && form == Form::Bifrost {
        return own_exit(sh, lp, pre, header).map(Some);
    }
    if nif.is_none() {
        return refuse("a loop without an `if (c) break;` at its body's level");
    }
    let CfKind::If { cond, else_list, .. } = sh.cf(nif).kind else { return refuse("a node that is no if") };
    let test = sh.src_def(cond);
    let bits = sh.def(test).bits;
    /* an 8-bit test takes the compare narrowed; a 16-bit one is OR-ed at
     * 32 bits, read as its low half (the old walks' `op32(Ior, ..)`:
     * `LSHIFT_OR.i32 .., rt^.h0, 0x0.b00, rs^`, select.rs
     * `alu_src_index`). That `ior` of a 16-bit and a 32-bit source is no
     * valid NIR; this pass runs after the last one, and only the selection
     * reads it. On arch 7, whose LSHIFT_OR.i32 reads no half of its first
     * source, the compare is narrowed for a 16-bit test too */
    let half = form == Form::Walks && bits == 16;
    let narrow = match bits {
        16 if !half => Some(NirOp::I2i16),
        32 | 16 => None,
        8 => Some(NirOp::I2i8),
        _ => return refuse("a loop test of another size than 8, 16 or 32 bits"),
    };
    let wide = |sh: &mut Shader, d: DefId| {
        if half {
            sh.def_mut(d).bits = 32;
        }
    };
    /* the first test's mask: Mesa makes one terminator of a loop's exits,
     * `ior(c2, c1)` with the later condition first
     * (`opt_loop_merge_terminators`, nir_opt_loop.c:554-712); the counter
     * joins the first one's, as the old walks' (`vs_kj_exit`) */
    let mut later = [(DefId::NONE, InstrId::NONE); MAX_MERGED];
    let mut merged = 0;
    let mut first = test;
    while let (Form::Walks, Some((NirOp::Ior, a, b))) = (form, binary(sh, sh.def_instr(first))) {
        if sh.def(a).bits != bits || sh.def(b).bits != bits || sh.def(first).comps != 1 {
            break;
        }
        let Some(slot) = later.get_mut(merged) else {
            return refuse("a loop test of more merged exits than the counter's walk holds");
        };
        *slot = (a, sh.def_instr(first));
        merged += 1;
        first = b;
    }
    let limit = counted(sh, first, header, pre).unwrap_or(old_select::LOOP_CAP);
    /* the limit, before the loop */
    let limit = Builder::at(sh, Cursor::AfterBlock(pre)).imm(32, u64::from(limit))?;
    /* the phi, after the header's others */
    let mut at = Cursor::BeforeBlock(header);
    for i in sh.block_instrs(header) {
        if !matches!(sh.instr(i).kind, Kind::Phi) {
            break;
        }
        at = Cursor::AfterInstr(i);
    }
    let phi = sh.phi_create(1, 32)?;
    sh.instr_insert(at, phi)?;
    let count = sh.instr(phi).def;
    /* the step and its compare where the old walks give them. A
     * terminator Mesa merged at the body's end (a do-while's `if (c1)
     * break;` and its tail test, nir_fs/walk_nodes.rs `tail_after_break`):
     * before the terminator's `ior`s, after every exit's compare. Else in
     * a vertex shader before the test's compare (nir/, the counter at the
     * head), in a fragment shader after it, before its first reader
     * (sched.rs `schedule_capped`). At the end of the block before the
     * `if` when the test is a phi or stands in another block */
    let before = sh.cf_tree_last(sh.cf(nif).prev);
    let first_instr = sh.def_instr(first);
    let in_place = sh.instr(first_instr).block == before && !matches!(sh.instr(first_instr).kind, Kind::Phi);
    let empty = |sh: &Shader, l: CfList| one_block(sh, l).is_some_and(|b| sh.block_first_instr(b).is_none());
    /* the terminator ends the pass: nothing after it but the copies into
     * the header's vector phis (no step, no store) */
    let copies = |sh: &Shader, b: BlockId| {
        sh.block_instrs(b).all(|i| {
            matches!(sh.instr(i).kind, Kind::Alu { op: NirOp::Vec2 | NirOp::Vec3 | NirOp::Vec4 | NirOp::Mov, .. })
        })
    };
    let tail = sh.cf(nif).next == body.last && empty(sh, else_list) && copies(sh, sh.cf_tree_first(body.last));
    let at = match (in_place, merged != 0 && tail, sh.stage) {
        (false, ..) => Cursor::AfterBlock(before),
        (true, true, _) => Cursor::BeforeInstr(later[merged - 1].1),
        (true, false, Stage::Vertex) => Cursor::BeforeInstr(first_instr),
        (true, false, _) => Cursor::AfterInstr(first_instr),
    };
    let mut b = Builder::at(sh, at);
    let minus_one = b.imm(32, 0xffff_ffff)?;
    let next = b.alu(NirOp::Iadd, &[count.into(), minus_one.into()])?;
    let zero = b.imm(32, 0)?;
    let stop = b.alu(NirOp::IltPan, &[next.into(), zero.into()])?;
    if b.sh.def(stop).bits != 32 {
        b.sh.def_mut(stop).bits = 32;
    }
    let stop_n = match narrow {
        Some(op) => b.alu(op, &[stop.into()])?,
        None => stop,
    };
    /* the `ior` right after the test's compare (in a vertex shader the
     * step and its compare stand before it) */
    let head_first = matches!(at, Cursor::BeforeInstr(i) if i == first_instr);
    if head_first {
        b.cursor = Cursor::AfterInstr(first_instr);
    }
    let mut either = b.alu(NirOp::Ior, &[first.into(), stop_n.into()])?;
    wide(b.sh, either);
    /* the terminator's own `ior`s again on the new mask, each in the old
     * one's place when the first test stands in this block (they read it,
     * so they stand after it here), else after the counter's words */
    for &(c, old) in later[..merged].iter().rev() {
        if in_place {
            b.cursor = Cursor::BeforeInstr(old);
        }
        either = b.alu(NirOp::Ior, &[c.into(), either.into()])?;
        wide(b.sh, either);
    }
    sh.src_rewrite(cond, either);
    for &(_, old) in &later[..merged] {
        if !sh.def_is_unused(sh.instr(old).def) {
            break;
        }
        sh.instr_remove(old);
    }
    sh.phi_add_src(phi, pre, limit)?;
    sh.phi_add_src(phi, last, next)?;
    Ok(Some([count, next, stop]))
}

#[cfg(all(feature = "host-test", not(target_os = "none")))]
std::thread_local! {
    /// [`without`] is running on this thread.
    static LEFT_OUT: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

/// Host tests only: run `f` with the counters left out of what this thread
/// compiles. The product always makes them; a host measure compiles a
/// program a second time this way to compare the rest of its words with
/// Mesa's, which has no counter (tests/mali_ref `differences_but_cap`).
/// A compile made inside `f` must not stay in a cache the product reads.
#[cfg(all(feature = "host-test", not(target_os = "none")))]
pub fn without<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            LEFT_OUT.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(LEFT_OUT.with(|c| c.replace(true)));
    f()
}

fn left_out() -> bool {
    #[cfg(all(feature = "host-test", not(target_os = "none")))]
    {
        LEFT_OUT.with(|c| c.get())
    }
    #[cfg(not(all(feature = "host-test", not(target_os = "none"))))]
    {
        false
    }
}

/// Give every loop of `sh` its pass counter. `sh` is the NIR at selection.
pub fn lower_loop_cap(sh: &mut Shader) -> R<Caps> {
    cap_loops(sh, Form::Walks)
}

/// Give every loop of the arch-7 shader `sh` that has no count of its own a
/// pass counter. `sh` is the NIR at selection.
pub fn cap_uncounted_loops(sh: &mut Shader) -> R<()> {
    cap_loops(sh, Form::Bifrost).map(|_| ())
}

fn cap_loops(sh: &mut Shader, form: Form) -> R<Caps> {
    if left_out() {
        return Ok(Caps::NONE);
    }
    let mut loops = AVec::new();
    loops_of(sh, sh.imp.body, &mut loops)?;
    if form == Form::Walks && loops.len() > MAX_LOOPS {
        return refuse("more kept loops than the counters' table holds");
    }
    let mut caps = Caps::NONE;
    let mut own = false;
    for k in 0..loops.len() {
        let Some(defs) = cap_loop(sh, loops[k], form)? else { continue };
        if form == Form::Bifrost {
            /* no scheduler of arch 7 asks for them */
            own = true;
            continue;
        }
        caps.defs[caps.n..caps.n + 3].copy_from_slice(&defs);
        caps.n += 3;
    }
    if own {
        sh.metadata_preserve(super::metadata::NONE);
        sh.validate(PASS);
    } else if caps.n != 0 {
        sh.metadata_preserve(super::metadata::CONTROL_FLOW);
    }
    Ok(caps)
}
