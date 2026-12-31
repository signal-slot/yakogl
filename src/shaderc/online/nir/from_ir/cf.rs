// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Control flow (#11251, item E, "M4"): `if`, `?:`, the `&&` and `||`
//! that need statements, loops, `break`, `continue`, `discard`, and the
//! step of a loop (`++`, `--`), as glsl_to_nir makes them from the GLSL IR
//! Mesa's compile-time passes leave (paths under `src/compiler/glsl/` of
//! Mesa 26.2.1 unless named).
//!
//! The front end's IR has GLSL's structure: an `if` of a condition
//! computed before it ([`Node::If`]), a loop whose body starts with the
//! test of a `for` or `while` loop as `if (c) {} else break;` and ends
//! with the step of a `for` loop or the test of a `do`-`while` loop, and
//! the jumps. GLSL IR has the same: ast_to_hir makes a `for` or `while`
//! loop `loop { if (!c) break; B }` with the step in the loop's continue
//! instructions (ast_to_hir.cpp:7340-7425, `condition_to_hir`), a `do B
//! while (c)` the same with the test in the continue instructions and the
//! `do_while` flag (:7417-7421); the IR marks a step's and a test's stores
//! (`Origin::LoopStep`) and the front end copies them before each
//! `continue`, which GLSL does not ([`continue_len`]). Where the IR has an
//! expression GLSL makes statements of, the translation makes them:
//!
//! - `c ? a : b` is an `if` that assigns `a` or `b` to `conditional_tmp`
//!   (:1985-2010), each operand evaluated in its branch; `a && b` and
//!   `a || b` whose right operand needs statements are an `if` into
//!   `and_tmp` or `or_tmp` (:1664-1730) ([`select`]). The `if` comes where
//!   ast_to_hir evaluates the expression, ahead of the statement that reads
//!   it (and of a constructor's assignments, [`ahead_of_constructors`]).
//! - `i++` as a statement is `i = i + 1` with a scalar constant one
//!   (:1357-1373, :2035-2072; the post form's copy of the old value is dead
//!   code GLSL removes); `--` is a subtraction. Read as a value, `++i`
//!   stores the sum in `assignment_tmp` first and `i++` copies the old
//!   value to `_post_incdec_tmp` (statements.rs).
//!
//! What runs on it before glsl_to_nir, in `do_common_optimization`
//! (glsl_parser_extras.cpp:2597-2606), and is mirrored here ([`structure`],
//! [`lower_jumps`]):
//!
//! - `do_if_simplification` (opt_if_simplification.cpp:77-127): an `if`
//!   with two empty branches is removed with its condition (refused here:
//!   the IR computed the condition already), one of a constant condition is
//!   replaced by the branch it takes (`while (true)`'s test), and an empty
//!   `then` takes the `else` under the condition's `logic_not`
//!   ([`Cond::Not`]).
//! - `opt_flatten_nested_if_blocks` (opt_flatten_nested_if_blocks.cpp:
//!   84-103): `if (a) { if (b) B }`, with nothing else in the outer `then`
//!   and no `else` on either, is `if (a && b) B` ([`Cond::And`]). The
//!   inner condition's instructions join the outer one's.
//! - `do_tree_grafting` grafts only inside a basic block
//!   (ir_basic_block.cpp:47-90: an `if`, a loop, a jump and a call end
//!   one; opt_tree_grafting.cpp:146-151, :262-273 stop at a loop and at an
//!   `if`'s branches, and graft into an `if`'s condition only when it is
//!   the variable's read itself): [`steps`] and [`cond_marks`] give
//!   glsl_ir.rs's `grafts` and `defer_rhs` the walk with the blocks' edges.
//! - `do_lower_jumps` (lower_jumps.cpp, run with `pull_out_jumps` and with
//!   `lower_continue` because panfrost has no `cont_supported`): the code
//!   after a jump is dead and removed; an `if` whose branches both end in
//!   the same jump has it once after the `if`, and a branch's jump is moved
//!   after the `if` when the other branch cannot fall through; a
//!   `continue` clears the loop's `execute_flag`, set at the head of its
//!   body, and the code after its `if` is moved into the other branch or
//!   guarded by `if (execute_flag)` ([`lower_jumps`]).
//!
//! Then glsl_to_nir (glsl_to_nir.cpp): `nir_push_if` of the condition
//! (:801-808), `nir_push_loop` with the `do_while` flag and the continue
//! construct (:790-799), which `nir_lower_continue_constructs` (:192)
//! puts at the end of the body (nir_lower_continue_constructs.c:268-292),
//! `break` (:846-866), and `discard` as `nir_discard` (:811-823), which is
//! `demote` on panfrost (`discard_is_demote`, nir_builder.h:2367-2373).
//!
//! A `return` before the end of `main` or of the shader's own function
//! stays where it stands in the front end's nodes (lower.rs
//! `keeps_returns`, with the origin table): an `ir_return`
//! ([`L::Return`]), which GLSL's passes see. After `do_lower_jumps`
//! [`lower_returns`] lowers each body's as `nir_lower_returns` does before
//! `nir_inline_functions` (gl_nir_linker.c:142-151): the `return`
//! variable, the `break` out of each loop and the `if (return)` guards.
//! A loop whose body ends in such a return has no continue construct
//! ([`L::JumpFlag`]).
//!
//! Refused by name: a look-up's, an int's or a bool's built-in
//! call inside a condition's expression (its `_retval`
//! stays; a float one's is built, [`Tx::cond_retval`]), two built-ins'
//! calls inside a condition of more than one `if` (`&&` of a flattened
//! nest) or two whose `lowerp` temporaries lower_precision orders, a
//! `?:` of a constant condition, an increment read as a value in other
//! shapes.

use super::super::glsl_const::K;
use super::super::{CfKind, JumpKind};
use super::*;
use crate::shaderc::online::ir::LocalId;

/// The depth the shape of the control flow is followed to.
const MAX_DEPTH: u32 = 64;

/// One step of GLSL IR's walk in the order glsl_to_nir visits it, as
/// [`steps`] gives it: an IR instruction, the edge of a basic block, or an
/// assignment the IR has no instruction for: a branch's of its operand,
/// the value given, to a select's temporary ([`Tx::pick`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Step {
    Instr(u32),
    Edge,
    /// The edge of an `if` GLSL folded before it grafts, which NIR folds
    /// later: a block of ours, none of GLSL's.
    Folded,
    Pick(u32),
}

/// The statement [`Step::Pick`] of the value `x`, where a table has the id
/// of a store ([`Chain::Defer`], [`Tx::holder`]): no instruction has it.
pub(super) fn pick_id(x: u32) -> u32 {
    x | 1 << 31
}

/// The value of the [`Step::Pick`] whose [`pick_id`] is `id`, None for an
/// instruction's own id.
pub(super) fn picked(id: u32) -> Option<u32> {
    (id >> 31 != 0).then_some(id & !(1 << 31))
}

/// An `if`'s condition in GLSL IR after the passes ([`structure`]).
#[derive(Clone, Copy, Debug)]
pub(super) enum Cond<'a> {
    /// The IR's condition value.
    Ir(Src),
    /// `logic_not` of the condition (`do_if_simplification`).
    Not(&'a Cond<'a>),
    /// `logic_and` of two conditions (`opt_flatten_nested_if_blocks`).
    And(&'a Cond<'a>, &'a Cond<'a>),
    /// The innermost loop's `execute_flag` (`do_lower_jumps`' guard).
    Flag,
    /// The innermost call body's `return` variable (`nir_lower_returns`'
    /// `predicate_following`, [`lower_returns`]).
    Return,
}

/// A branch of an item: its list, behind a thin reference. A slice is two
/// words, so two of them in an item make every item, most of them an
/// [`L::Instr`], half as large again ([`arm`] makes one).
pub(super) type Arm<'a> = &'a &'a [L<'a>];

/// The control flow as GLSL IR has it before glsl_to_nir.
#[derive(Clone, Copy, Debug)]
pub(super) enum L<'a> {
    Instr(u32),
    /// The instructions of the `n` values from `first` on, two or more, in
    /// that order: what consecutive [`L::Instr`]s of a list are once the
    /// tree is finished. [`pack`] alone makes it, so the steps that make
    /// the tree see single instructions, and those that read it after
    /// [`structure`] take both through [`L::values`].
    Run {
        first: u32,
        n: u32,
    },
    If {
        cond: &'a Cond<'a>,
        then_: Arm<'a>,
        else_: Arm<'a>,
    },
    /// A loop: its body, its continue instructions (a `for` loop's step,
    /// a `do`-`while` loop's test), the `do_while` flag, and whether
    /// `do_lower_jumps` gave it an `execute_flag` ([`lower_jumps`]).
    Loop {
        body: Arm<'a>,
        cont: Arm<'a>,
        do_while: bool,
        flag: bool,
    },
    Break,
    Continue,
    /// `execute_flag = true` or `false` (lower_jumps.cpp:176-189, :597-603).
    SetFlag(bool),
    /// A `return` before the end of `main` or of the shader's own function
    /// ([`Node::Return`]), an `ir_return`; after
    /// `do_lower_jumps`, `nir_lower_returns` takes it ([`lower_returns`]).
    /// The value: the return's place ([`Origin::Return`]), by which
    /// [`group_calls`] tells the body it is in; None for a jump of a pass
    /// after that.
    Return(Option<u32>),
    /// `nir_lower_returns`' `return = true` of the innermost call body
    /// (nir_lower_returns.c:225-232, [`lower_returns`]).
    RetSet,
    /// The head of a loop whose body ends in a return:
    /// `nir_lower_continue_constructs`' jump flag, `false` at the head of
    /// the body (`nir_simplify_loop`, nir_lower_continue_constructs.c
    /// :230-237), which nir_lower_reg_intrinsics_to_ssa leaves a constant;
    /// the continue construct, which nothing reaches, goes (:278-280).
    JumpFlag,
    /// The `if` of a `?:`, `&&` or `||` ([`select`]) of the value `v`:
    /// each branch's statements, then its store of the operand into the
    /// temporary; the value is the temporary's read. The select is behind
    /// a reference: it is larger than an item.
    Select {
        v: u32,
        sel: &'a Sel,
        then_: Arm<'a>,
        else_: Arm<'a>,
    },
    /// The inlined body of a call to the shader's own function, the
    /// `body`-th of user_calls.rs `Calls::bodies`: a function of its own
    /// in GLSL IR (user_calls.rs, [`group_calls`]).
    Call {
        body: u32,
        list: &'a [L<'a>],
    },
}

impl L<'_> {
    /// The values an item of instructions stands for, in their order; none
    /// for an item of another kind.
    fn values(&self) -> core::ops::Range<u32> {
        match *self {
            L::Instr(i) => i..i + 1,
            L::Run { first, n } => first..first + n,
            _ => 0..0,
        }
    }
}

/// An operand a select stores in one branch: the IR's value, or GLSL's
/// constant `true` or `false` (`a || b`, `a && b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Src(Src),
    Bool(bool),
}

/// A select of GLSL IR ([`select`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sel {
    pub(super) cond: Src,
    pub(super) picks: [Pick; 2],
    pub(super) name: &'static str,
}

/// The value `v` is an `if` of GLSL IR into a temporary: a `?:`
/// (`conditional_tmp`, ast_to_hir.cpp:1985-2010), an `&&` or `||` whose
/// right operand needs statements (`and_tmp`, `or_tmp`, :1664-1730).
pub(super) fn select(m: &Module<'_>, v: ValueId) -> Option<Sel> {
    let Some(&Op::Alu(a, s)) = m.def(v) else { return None };
    match a {
        AluOp::Bcsel if matches!(m.origin_of(v), Some(Origin::Select { .. })) => {
            Some(Sel { cond: s[0], picks: [Pick::Src(s[1]), Pick::Src(s[2])], name: "conditional_tmp" })
        }
        AluOp::Iand if super::int_bool::statement_logic(m, v) => {
            Some(Sel { cond: s[0], picks: [Pick::Src(s[1]), Pick::Bool(false)], name: "and_tmp" })
        }
        AluOp::Ior if super::int_bool::statement_logic(m, v) => {
            Some(Sel { cond: s[0], picks: [Pick::Bool(true), Pick::Src(s[1])], name: "or_tmp" })
        }
        _ => None,
    }
}

/// Every select's value ([`select`]), ascending.
pub(super) fn selects<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [u32], PassError> {
    let mut out = AVec::new();
    for i in 0..m.instrs.len() as u32 {
        if select(m, ValueId(i)).is_some() {
            out.push(arena, i).map_err(oom)?;
        }
    }
    Ok(out.into_fit(arena))
}

pub(super) fn oom<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

fn one<'a, T: Copy>(arena: &Arena<'a>, x: T) -> Result<&'a T, PassError> {
    Ok(&arena.alloc_copy(&[x]).map_err(oom)?[0])
}

/// The branch of no item.
const EMPTY: Arm<'static> = &(&[] as &[L<'static>]);

/// `list` as a branch of an item.
fn arm<'a>(arena: &Arena<'a>, list: &'a [L<'a>]) -> Result<Arm<'a>, PassError> {
    if list.is_empty() {
        return Ok(EMPTY);
    }
    one(arena, list)
}

/// The branch a pass made `list` from `old`: `old` itself when the pass
/// changed nothing.
fn arm_of<'a>(arena: &Arena<'a>, old: Arm<'a>, list: &'a [L<'a>]) -> Result<Arm<'a>, PassError> {
    if core::ptr::eq(*old, list) {
        return Ok(old);
    }
    arm(arena, list)
}

/// The same item: the same kind with the same values, its lists and its
/// condition the same memory. A list that holds the same items is the
/// list itself ([`Rw`]).
fn same(a: &L<'_>, b: &L<'_>) -> bool {
    let list = |x: &[L<'_>], y: &[L<'_>]| core::ptr::eq(x, y);
    match (*a, *b) {
        (L::Instr(x), L::Instr(y)) => x == y,
        (L::Run { first: f0, n: n0 }, L::Run { first: f1, n: n1 }) => f0 == f1 && n0 == n1,
        (L::If { cond: c0, then_: t0, else_: e0 }, L::If { cond: c1, then_: t1, else_: e1 }) => {
            core::ptr::eq(c0, c1) && list(t0, t1) && list(e0, e1)
        }
        (
            L::Loop { body: b0, cont: c0, do_while: d0, flag: f0 },
            L::Loop { body: b1, cont: c1, do_while: d1, flag: f1 },
        ) => list(b0, b1) && list(c0, c1) && d0 == d1 && f0 == f1,
        (L::Break, L::Break) | (L::Continue, L::Continue) | (L::RetSet, L::RetSet) | (L::JumpFlag, L::JumpFlag) => true,
        (L::SetFlag(x), L::SetFlag(y)) => x == y,
        (L::Return(x), L::Return(y)) => x == y,
        (L::Select { v: v0, sel: s0, then_: t0, else_: e0 }, L::Select { v: v1, sel: s1, then_: t1, else_: e1 }) => {
            v0 == v1 && core::ptr::eq(s0, s1) && list(t0, t1) && list(e0, e1)
        }
        (L::Call { body: b0, list: l0 }, L::Call { body: b1, list: l1 }) => b0 == b1 && list(l0, l1),
        _ => false,
    }
}

/// A list a pass rewrites from the list `src`: the tree is built once
/// ([`structure`]'s `shape_list`), and each pass after it ([`group_calls`],
/// [`call_returns`], [`lower_jumps`]) allocates only the lists it
/// changes. While the items pushed are `src`'s own, in its order, nothing
/// is allocated and the result is `src` (or the part of it pushed); at the
/// first item that differs, the items so far are copied and the list goes
/// on in a list of its own. A list nothing under it changes is shared by
/// the tree before and after the pass, which is all a pass reads.
struct Rw<'a> {
    src: &'a [L<'a>],
    /// The length of the list a change allocates ([`Rw::with_len`]).
    len: usize,
    /// How many of `src`'s first items were pushed unchanged.
    n: usize,
    out: Option<AVec<'a, L<'a>>>,
}

impl<'a> Rw<'a> {
    /// A rewrite that makes about as many items as `src` has.
    fn new(src: &'a [L<'a>]) -> Rw<'a> {
        Rw::with_len(src, src.len())
    }

    /// A rewrite that makes about `len` items.
    fn with_len(src: &'a [L<'a>], len: usize) -> Rw<'a> {
        Rw { src, len, n: 0, out: None }
    }

    fn push(&mut self, arena: &Arena<'a>, l: L<'a>) -> Result<(), PassError> {
        let out = match self.out {
            Some(ref mut out) => out,
            None => {
                if self.src.get(self.n).is_some_and(|x| same(x, &l)) {
                    self.n += 1;
                    return Ok(());
                }
                let mut out = AVec::with_capacity(arena, self.len.max(self.n + 1)).map_err(oom)?;
                out.extend_from_slice(arena, &self.src[..self.n]).map_err(oom)?;
                self.out.insert(out)
            }
        };
        out.push(arena, l).map_err(oom)
    }

    fn finish(self, arena: &Arena<'a>) -> &'a [L<'a>] {
        match self.out {
            Some(out) => out.into_fit(arena),
            None => &self.src[..self.n],
        }
    }
}

/// What [`structure`]'s last run left allocated, in bytes, for the test
/// that bounds it (tests/mali_snir_arena_cftree.rs).
#[cfg(any(test, feature = "host-test"))]
pub static HELD: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// The control flow of `m`'s body after `do_if_simplification` and
/// `opt_flatten_nested_if_blocks` (the module doc), the `return` that
/// ends `main` left out.
///
/// The tree lives until the walk ends, and its lists are made several
/// times on the way (the nodes' items, the selects', the calls'). So it
/// is made in what is left of `arena`, from the end downwards, and only
/// the finished tree is copied to where that room starts ([`pack`]); the
/// rest of the room goes back.
pub(super) fn structure<'a>(
    m: &Module<'_>,
    k: &[K],
    uses: &[u16],
    chain: &[Chain],
    bodies: &[super::user_calls::Body],
    arena: &Arena<'a>,
) -> Result<&'a [L<'a>], PassError> {
    let room = room(arena)?;
    let (start, len) = (room.as_ptr() as usize, room.len());
    let work = Arena::new_top_down(room);
    let made = make(m, k, uses, chain, bodies, &work);
    let worked = work.peak();
    let packed = made.and_then(|tree| {
        let low = Arena::new(self::room(&work)?);
        let tree = pack(tree, &low)?;
        /* where the packed tree ends in the room: a few bytes may be left
         * out below `low` */
        Ok((tree, low.base_addr() + low.used() - start))
    });
    let kept = packed.as_ref().map_or(0, |x| x.1);
    let past = arena.at(start.wrapping_sub(arena.base_addr()).wrapping_add(kept));
    // SAFETY: `past` is the first of the room's `len - kept` bytes above
    // the packed tree (`low` hands out the room's low end upwards), which
    // refers to nothing above it: `pack` copies every list, condition and
    // select. The work above is not read again, and on a refusal nothing
    // in the room is.
    unsafe { arena.give_back_room(core::slice::from_raw_parts(past, len - kept), worked) };
    #[cfg(any(test, feature = "host-test"))]
    HELD.store(kept, core::sync::atomic::Ordering::Relaxed);
    Ok(packed?.0)
}

/// All that is left of `arena`, in whole 8 bytes, for an arena of its own:
/// [`Arena::rest`] without the fill of a host test's build, which would
/// touch the whole arena twice in every translation.
fn room<'a>(arena: &Arena<'a>) -> Result<&'a mut [u8], PassError> {
    let (ptr, len) = AVec::<u8>::with_capacity(arena, arena.left() & !7).map_err(oom)?.raw();
    let at = arena.at(ptr.wrapping_sub(arena.base_addr()));
    // SAFETY: the vector's buffer, which it alone was handed and which it
    // does not free when it goes. The arena's buffer was lent as
    // `&mut [u8]`, so each byte of it is a `u8` already.
    Ok(unsafe { core::slice::from_raw_parts_mut(at, len) })
}

/// A copy of `list` and of everything under it, each list at its own
/// length, its consecutive instructions of consecutive values one item
/// ([`L::Run`]): most items are instructions, and most of those follow the
/// value before them.
fn pack<'a>(list: &[L<'a>], arena: &Arena<'a>) -> Result<&'a [L<'a>], PassError> {
    let follows = |a: &L<'_>, b: &L<'_>| {
        let (a, b) = (a.values(), b.values());
        !a.is_empty() && !b.is_empty() && a.end == b.start
    };
    let runs = || list.chunk_by(follows);
    let out = arena.alloc_filled(runs().count(), L::Break).map_err(oom)?;
    for (l, run) in out.iter_mut().zip(runs()) {
        *l = match *run {
            [l] => l,
            _ => {
                let first = run[0].values().start;
                L::Run { first, n: run[run.len() - 1].values().end - first }
            }
        };
        match l {
            L::If { cond, then_, else_ } => {
                *cond = pack_cond(cond, arena)?;
                *then_ = arm(arena, pack(then_, arena)?)?;
                *else_ = arm(arena, pack(else_, arena)?)?;
            }
            L::Loop { body, cont, .. } => {
                *body = arm(arena, pack(body, arena)?)?;
                *cont = arm(arena, pack(cont, arena)?)?;
            }
            L::Select { sel, then_, else_, .. } => {
                *sel = one(arena, **sel)?;
                *then_ = arm(arena, pack(then_, arena)?)?;
                *else_ = arm(arena, pack(else_, arena)?)?;
            }
            L::Call { list, .. } => *list = pack(list, arena)?,
            L::Instr(_)
            | L::Run { .. }
            | L::Break
            | L::Continue
            | L::SetFlag(_)
            | L::Return(_)
            | L::RetSet
            | L::JumpFlag => {}
        }
    }
    Ok(out)
}

/// [`pack`] of a condition.
fn pack_cond<'a>(c: &Cond<'a>, arena: &Arena<'a>) -> Result<&'a Cond<'a>, PassError> {
    let c = match *c {
        Cond::Not(x) => Cond::Not(pack_cond(x, arena)?),
        Cond::And(x, y) => Cond::And(pack_cond(x, arena)?, pack_cond(y, arena)?),
        Cond::Ir(_) | Cond::Flag | Cond::Return => *c,
    };
    one(arena, c)
}

/// [`structure`]'s tree, made in `arena` with the lists it was made from.
fn make<'a>(
    m: &Module<'_>,
    k: &[K],
    uses: &[u16],
    chain: &[Chain],
    bodies: &[super::user_calls::Body],
    arena: &Arena<'a>,
) -> Result<&'a [L<'a>], PassError> {
    let nodes = m.nodes_of(m.body);
    let body = match nodes.split_last() {
        Some((Node::Return, rest)) => rest,
        _ => nodes,
    };
    let tree = shape_list(m, k, uses, chain, body, arena, None, 0)?;
    group_calls(m, tree, bodies, arena)
}

/// `nir_lower_returns` stores the body's `return` variable under `list`
/// (a nested call's body apart).
pub(super) fn sets_return(list: &[L<'_>]) -> bool {
    list.iter().any(|l| match *l {
        L::RetSet => true,
        L::If { then_, else_, .. } | L::Select { then_, else_, .. } => sets_return(then_) || sets_return(else_),
        L::Loop { body, cont, .. } => sets_return(body) || sets_return(cont),
        _ => false,
    })
}

/// A return of the body (not of a nested call's) under `list`.
fn has_return(list: &[L<'_>]) -> bool {
    list.iter().any(|l| match *l {
        L::Return(_) => true,
        L::If { then_, else_, .. } | L::Select { then_, else_, .. } => has_return(then_) || has_return(else_),
        L::Loop { body, cont, .. } => has_return(body) || has_return(cont),
        _ => false,
    })
}

/// `nir_lower_returns` (nir_lower_returns.c, Mesa 26.2.1) of `main` or of
/// a call's body after `do_lower_jumps`: `gl_nir_inline_functions` runs it on the
/// callee before inlining it (gl_nir_linker.c:142-151). The body's last
/// return goes; one before its end stores `true` in the `return`
/// variable ([`L::RetSet`], `lower_returns_in_block`, :169-237) and, in a
/// loop, breaks; after a loop that returned, `if (return) break` in a loop
/// and `if (return) {} else { what follows }` outside one
/// (`predicate_following`, :46-80, `lower_returns_in_loop`, :82-105); an
/// `if` that returned outside a loop has what follows it in the branch
/// that did not return, or under `if (return)` when it holds a nested
/// return (`lower_returns_in_if`, :107-167). Walked backwards as
/// `lower_returns_in_cf_list` (:239-280).
fn lower_returns<'a>(list: &'a [L<'a>], arena: &Arena<'a>) -> Result<&'a [L<'a>], PassError> {
    let mut pred = false;
    Ok(returns_in_list(list, false, true, &mut pred, arena, 0)?.0)
}

/// `[a] ++ b`.
fn cons<'a>(arena: &Arena<'a>, a: &[L<'a>], b: &[L<'a>]) -> Result<&'a [L<'a>], PassError> {
    let mut x = AVec::new();
    x.extend_from_slice(arena, a).map_err(oom)?;
    x.extend_from_slice(arena, b).map_err(oom)?;
    Ok(x.into_fit(arena))
}

/// [`lower_returns`] of one list: `in_loop` (`state->loop`), `top` (the
/// impl's own list, whose last block is `nir_impl_last_block`), `pred`
/// (`state->has_predicated_return`). The list and its progress.
fn returns_in_list<'a>(
    list: &'a [L<'a>],
    in_loop: bool,
    top: bool,
    pred: &mut bool,
    arena: &Arena<'a>,
    depth: u32,
) -> Result<(&'a [L<'a>], bool), PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    if !has_return(list) {
        return Ok((list, false));
    }
    let guard = |then_: &'a [L<'a>], else_: &'a [L<'a>]| -> Result<L<'a>, PassError> {
        Ok(L::If { cond: one(arena, Cond::Return)?, then_: arm(arena, then_)?, else_: arm(arena, else_)? })
    };
    let mut progress = false;
    let mut tail: &'a [L<'a>] = &[];
    for k in (0..list.len()).rev() {
        let item = list[k];
        match item {
            L::Return(_) => {
                if !tail.is_empty() {
                    return Err(shape("a return do_lower_jumps leaves before the end of its block"));
                }
                progress = true;
                /* the impl's last block: the jump goes, nothing more */
                if top {
                    continue;
                }
                tail = if in_loop {
                    arena.alloc_copy(&[L::RetSet, L::Break]).map_err(oom)?
                } else {
                    arena.alloc_copy(&[L::RetSet]).map_err(oom)?
                };
            }
            L::Loop { body, cont, do_while, flag } => {
                if has_return(cont) {
                    return Err(shape("a return in a loop's continue instructions"));
                }
                let (b, p) = returns_in_list(body, true, false, pred, arena, depth + 1)?;
                if p {
                    progress = true;
                    if in_loop {
                        let brk = arena.alloc_copy(&[L::Break]).map_err(oom)?;
                        tail = cons(arena, &[guard(brk, &[])?], tail)?;
                    } else if !tail.is_empty() {
                        tail = cons(arena, &[guard(&[], tail)?], &[])?;
                    }
                    *pred = true;
                }
                let body = arm_of(arena, body, b)?;
                tail = cons(arena, &[L::Loop { body, cont, do_while, flag }], tail)?;
            }
            L::If { cond, then_, else_ } => {
                let saved = core::mem::replace(pred, false);
                let (mut t, tp) = returns_in_list(then_, in_loop, false, pred, arena, depth + 1)?;
                let (mut e, ep) = returns_in_list(else_, in_loop, false, pred, arena, depth + 1)?;
                let p = tp || ep;
                if p && !in_loop {
                    if *pred {
                        if !tail.is_empty() {
                            tail = cons(arena, &[guard(&[], tail)?], &[])?;
                        }
                    } else {
                        if tp && ep {
                            /* both branches return: what follows goes */
                        } else if tp {
                            e = cons(arena, e, tail)?;
                        } else {
                            t = cons(arena, t, tail)?;
                        }
                        tail = &[];
                    }
                }
                *pred = p || saved;
                progress |= p;
                let (then_, else_) = (arm_of(arena, then_, t)?, arm_of(arena, else_, e)?);
                tail = cons(arena, &[L::If { cond, then_, else_ }], tail)?;
            }
            _ => tail = cons(arena, &[item], tail)?,
        }
    }
    Ok((tail, progress))
}

/// The calls' bodies of `tree` as [`L::Call`]s: the items of a list whose
/// first value is a body's, with the instruction-less items between them
/// (user_calls.rs [`super::user_calls::Body`]). Each body must come out
/// whole, once, as an item of one list. A body that keeps a return starts
/// and ends with an edge ([`Origin::BodyEdge`]), so that its items of no
/// value, its returns among them, lie between two of its values; the edges
/// go once the bodies are out.
fn group_calls<'a>(
    m: &Module<'_>,
    tree: &'a [L<'a>],
    bodies: &[super::user_calls::Body],
    arena: &Arena<'a>,
) -> Result<&'a [L<'a>], PassError> {
    if bodies.is_empty() {
        return Ok(tree);
    }
    let tree = group_list(m, tree, bodies, None, arena, 0)?;
    for (k, b) in bodies.iter().enumerate() {
        let (mut found, mut inside) = (0, 0);
        count_body(tree, k as u32, false, &mut found, &mut inside);
        let total = count_range(tree, b.body, b.tail);
        /* a body of which nothing is left (`if (false) discard;`, which
         * GLSL's do_if_simplification removes before the inlining): the
         * call inlines nothing */
        if found == 0 && total == 0 {
            continue;
        }
        if found != 1 || inside != total {
            return Err(shape("a call whose body the control flow does not keep whole"));
        }
    }
    without_edges(m, tree, false, arena)
}

/// `list` without the bodies' edges ([`Origin::BodyEdge`]). `own`: it is
/// a call's own list, which holds both edges of a body that keeps its
/// returns or, of one that keeps none, none; no other list holds one. A
/// body cut at one end would leave its `return` to the caller.
fn without_edges<'a>(
    m: &Module<'_>,
    list: &'a [L<'a>],
    own: bool,
    arena: &Arena<'a>,
) -> Result<&'a [L<'a>], PassError> {
    let go = |x: &'a [L<'a>]| without_edges(m, x, false, arena);
    let edge = |l: &L<'_>| matches!(*l, L::Instr(i) if m.origin_of(ValueId(i)) == Some(Origin::BodyEdge));
    let edges = list.iter().filter(|l| edge(l)).count();
    if edges != 0 && !(own && edges == 2) {
        return Err(shape("a call whose body the control flow does not keep whole"));
    }
    let mut out = Rw::new(list);
    for &item in list {
        let l = match item {
            _ if edge(&item) => continue,
            L::If { cond, then_, else_ } => {
                L::If { cond, then_: arm_of(arena, then_, go(then_)?)?, else_: arm_of(arena, else_, go(else_)?)? }
            }
            L::Loop { body, cont, do_while, flag } => {
                L::Loop { body: arm_of(arena, body, go(body)?)?, cont: arm_of(arena, cont, go(cont)?)?, do_while, flag }
            }
            L::Select { v, sel, then_, else_ } => {
                L::Select { v, sel, then_: arm_of(arena, then_, go(then_)?)?, else_: arm_of(arena, else_, go(else_)?)? }
            }
            L::Call { body, list } => L::Call { body, list: without_edges(m, list, true, arena)? },
            other => other,
        };
        out.push(arena, l)?;
    }
    Ok(out.finish(arena))
}

/// The least value under an item; None for an item of no value.
fn first_value(l: &L<'_>) -> Option<u32> {
    let min = |x: &[L<'_>]| x.iter().filter_map(first_value).min();
    match *l {
        L::Instr(_) | L::Run { .. } => l.values().next(),
        L::Return(v) => v,
        L::If { then_, else_, .. } | L::Select { then_, else_, .. } => {
            [min(then_), min(else_)].into_iter().flatten().min()
        }
        L::Loop { body, cont, .. } => [min(body), min(cont)].into_iter().flatten().min(),
        L::Call { list, .. } => min(list),
        L::Break | L::Continue | L::SetFlag(_) | L::RetSet | L::JumpFlag => None,
    }
}

/// The greatest value under an item; None for an item of no value.
fn last_value(l: &L<'_>) -> Option<u32> {
    let max = |x: &[L<'_>]| x.iter().filter_map(last_value).max();
    match *l {
        L::Instr(_) | L::Run { .. } => l.values().last(),
        L::Return(v) => v,
        L::If { then_, else_, .. } | L::Select { then_, else_, .. } => {
            [max(then_), max(else_)].into_iter().flatten().max()
        }
        L::Loop { body, cont, .. } => [max(body), max(cont)].into_iter().flatten().max(),
        L::Call { list, .. } => max(list),
        L::Break | L::Continue | L::SetFlag(_) | L::RetSet | L::JumpFlag => None,
    }
}

/// Whether the item `l`, an `if` or loop that holds values of the body
/// `b`, is the caller's: user_calls.rs `callers` of the control flow.
fn callers(m: &Module<'_>, bodies: &[super::user_calls::Body], k: u32, l: &L<'_>) -> bool {
    let Some(b) = bodies.get(k as usize) else { return false };
    /* a body that starts with a nested call shares its start, and the
     * edge there is the nested body's, which is numbered after it */
    let inner = bodies.iter().skip(k as usize + 1).any(|x| x.body == b.body && x.body < x.tail);
    if b.body < b.tail && m.origin_of(ValueId(b.body)) == Some(Origin::BodyEdge) && !inner {
        !matches!(*l, L::Call { .. }) && count_range(core::slice::from_ref(l), b.body, b.body + 1) != 0
    } else {
        jumps_out(m, bodies, l, false)
    }
}

/// Whether a list under `l` has a jump out of `l` that no nested call's
/// body holds (between that body's two edges): a `return`, or a `break` or
/// `continue` outside the loops under `l` (`in_loop`).
fn jumps_out(m: &Module<'_>, bodies: &[super::user_calls::Body], l: &L<'_>, in_loop: bool) -> bool {
    let list = |x: &[L<'_>], in_loop: bool| {
        let mut depth = 0u32;
        x.iter().any(|l| match *l {
            L::Instr(i) if m.origin_of(ValueId(i)) == Some(Origin::BodyEdge) => {
                if bodies.iter().any(|b| b.body == i && b.body < b.tail) {
                    depth += 1;
                } else {
                    depth = depth.saturating_sub(1);
                }
                false
            }
            L::Return(_) => depth == 0,
            L::Break | L::Continue => depth == 0 && !in_loop,
            _ => depth == 0 && jumps_out(m, bodies, l, in_loop),
        })
    };
    match *l {
        L::If { then_, else_, .. } | L::Select { then_, else_, .. } => list(then_, in_loop) || list(else_, in_loop),
        L::Loop { body, cont, .. } => list(body, true) || list(cont, true),
        _ => false,
    }
}

/// [`group_calls`] of a list inside the body `within`, by its index (all:
/// None).
fn group_list<'a>(
    m: &Module<'_>,
    list: &'a [L<'a>],
    bodies: &[super::user_calls::Body],
    within: Option<usize>,
    arena: &Arena<'a>,
    depth: u32,
) -> Result<&'a [L<'a>], PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    /* the outermost body under `within` that holds the value. The records
     * are in the order the calls start in, so of two of one extent (a
     * callee that is all of its caller's body) the later is the inner */
    let outer = within.map(|k| (k, bodies[k].body, bodies[k].tail));
    let body_of = |v: u32| {
        bodies
            .iter()
            .enumerate()
            .filter(|&(k, b)| {
                outer.is_none_or(|(o, body, tail)| {
                    body <= b.body && b.tail <= tail && ((b.body, b.tail) != (body, tail) || k > o)
                })
            })
            .filter(|(_, b)| (b.body..b.tail).contains(&v))
            .min_by_key(|(_, b)| b.body)
            .map(|(k, b)| (k as u32, *b))
    };
    /* the body whose call starts at item `i`, and its last item */
    let call_at = |i: usize| {
        /* an `if` or loop that holds values past the body is the
         * caller's, the call inside one of its branches (the right
         * operand of an `||` or `&&`, ast_to_hir.cpp:1664-1730): its
         * branches are grouped below */
        let past = |k: u32, b: super::user_calls::Body| {
            !matches!(list[i], L::Instr(_))
                && (last_value(&list[i]).is_some_and(|v| v >= b.tail) || callers(m, bodies, k, &list[i]))
        };
        let (k, b) = first_value(&list[i]).and_then(body_of).filter(|&(k, b)| !past(k, b))?;
        /* to the last item of the body; the items of no value between */
        let mut j = i;
        for (x, l) in list.iter().enumerate().skip(i + 1) {
            match first_value(l) {
                Some(v) if (b.body..b.tail).contains(&v) => j = x,
                Some(_) => break,
                None => {}
            }
        }
        Some((k, b, j))
    };
    /* the list's length after the grouping, for the one list it needs if
     * it changes */
    let mut len = 0;
    let mut i = 0;
    while i < list.len() {
        i = call_at(i).map_or(i, |(_, _, j)| j) + 1;
        len += 1;
    }
    let mut out = Rw::with_len(list, len);
    let mut i = 0;
    while i < list.len() {
        if let Some((k, _, j)) = call_at(i) {
            let inner = group_list(m, &list[i..=j], bodies, Some(k as usize), arena, depth + 1)?;
            out.push(arena, L::Call { body: k, list: inner })?;
            i = j + 1;
            continue;
        }
        let l = match list[i] {
            L::If { cond, then_, else_ } => L::If {
                cond,
                then_: arm_of(arena, then_, group_list(m, then_, bodies, within, arena, depth + 1)?)?,
                else_: arm_of(arena, else_, group_list(m, else_, bodies, within, arena, depth + 1)?)?,
            },
            L::Loop { body, cont, do_while, flag } => L::Loop {
                body: arm_of(arena, body, group_list(m, body, bodies, within, arena, depth + 1)?)?,
                cont: arm_of(arena, cont, group_list(m, cont, bodies, within, arena, depth + 1)?)?,
                do_while,
                flag,
            },
            L::Select { v, sel, then_, else_ } => L::Select {
                v,
                sel,
                then_: arm_of(arena, then_, group_list(m, then_, bodies, within, arena, depth + 1)?)?,
                else_: arm_of(arena, else_, group_list(m, else_, bodies, within, arena, depth + 1)?)?,
            },
            other => other,
        };
        out.push(arena, l)?;
        i += 1;
    }
    Ok(out.finish(arena))
}

/// How many [`L::Call`]s of the body `k` are under `list` (`found`), and
/// the instructions under them (`inside`).
fn count_body(list: &[L<'_>], k: u32, under: bool, found: &mut u32, inside: &mut u32) {
    for l in list {
        match *l {
            L::Instr(_) | L::Run { .. } if under => *inside += l.values().len() as u32,
            L::Instr(_) | L::Run { .. } => {}
            L::If { then_, else_, .. } | L::Select { then_, else_, .. } => {
                count_body(then_, k, under, found, inside);
                count_body(else_, k, under, found, inside);
            }
            L::Loop { body, cont, .. } => {
                count_body(body, k, under, found, inside);
                count_body(cont, k, under, found, inside);
            }
            L::Call { body, list } => {
                *found += u32::from(body == k);
                count_body(list, k, under || body == k, found, inside);
            }
            L::Break | L::Continue | L::SetFlag(_) | L::Return(_) | L::RetSet | L::JumpFlag => {}
        }
    }
}

/// How many instructions of the values `lo..hi` are under `list`.
fn count_range(list: &[L<'_>], lo: u32, hi: u32) -> u32 {
    list.iter()
        .map(|l| match *l {
            L::Instr(_) | L::Run { .. } => l.values().filter(|i| (lo..hi).contains(i)).count() as u32,
            L::If { then_, else_, .. } | L::Select { then_, else_, .. } => {
                count_range(then_, lo, hi) + count_range(else_, lo, hi)
            }
            L::Loop { body, cont, .. } => count_range(body, lo, hi) + count_range(cont, lo, hi),
            L::Call { list, .. } => count_range(list, lo, hi),
            L::Break | L::Continue | L::SetFlag(_) | L::Return(_) | L::RetSet | L::JumpFlag => 0,
        })
        .sum()
}

/// The nodes at the end of `nodes` that are a loop's continue
/// instructions in GLSL IR, which the front end puts at the end of the
/// body and copies before each `continue` (lower.rs `lower_continue`): a
/// `for` loop's step, its stores marked `Origin::LoopStep` and the values
/// they store; a `do`-`while` loop's test, the `if` the front end's
/// `break_unless` makes and the values and stores of its condition (a
/// step's, marked so too, or a constructor's). `do_while` is the loop's
/// flag.
fn continue_len(m: &Module<'_>, nodes: &[Node], do_while: bool) -> usize {
    /* a body's edge is no value of the step's: the call before the
     * `continue` ends there */
    let value = |i: u32| {
        !matches!(m.def(ValueId(i)), Some(Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Discard) | None)
            && m.origin_of(ValueId(i)) != Some(Origin::BodyEdge)
    };
    let temp_store = |i: u32| {
        matches!(m.def(ValueId(i)), Some(&Op::StoreLocal { local, .. })
            if m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()))
    };
    let mut k = 0;
    if do_while {
        if !matches!(nodes.last(), Some(Node::If { .. })) {
            return 0;
        }
        k = 1;
        while k < nodes.len()
            && matches!(nodes[nodes.len() - 1 - k], Node::Instr(i)
                if value(i.0) || temp_store(i.0) || m.origin_of(ValueId(i.0)) == Some(Origin::LoopStep))
        {
            k += 1;
        }
        return k;
    }
    let mut step = false;
    while k < nodes.len() {
        let Node::Instr(i) = nodes[nodes.len() - 1 - k] else { break };
        if m.origin_of(ValueId(i.0)) == Some(Origin::LoopStep) {
            step = true;
        } else if !value(i.0) {
            break;
        }
        k += 1;
    }
    if step {
        k
    } else {
        0
    }
}

/// The IR's instruction `i` is a value GLSL has no instruction for: one
/// statements.rs `dropped` drops ([`Chain::Dead`]), or a constant nothing
/// reads. A store dropped is not one: GLSL's dead code removes it after
/// do_if_simplification looked at the branch (glsl_parser_extras.cpp
/// :2597-2600), so a branch of a constructor's dead stores is not empty
/// there (`if (c) ivec3(e, d, true).s + 1; else S` keeps its empty then).
fn dropped_value(m: &Module<'_>, uses: &[u16], chain: &[Chain], i: u32) -> bool {
    /* a body's edge stays until [`group_calls`] has read it */
    if m.origin_of(ValueId(i)) == Some(Origin::BodyEdge) {
        return false;
    }
    let store = matches!(m.def(ValueId(i)), Some(Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Discard));
    (chain.get(i as usize) == Some(&Chain::Dead) && !store)
        || (super::int_bool::is_konst(m, ValueId(i)) && uses.get(i as usize) == Some(&0))
}

/// `lp`: the innermost loop's `do_while` flag, None outside a loop.
#[allow(clippy::too_many_arguments)]
fn shape_list<'a>(
    m: &Module<'_>,
    konsts: &[K],
    uses: &[u16],
    chain: &[Chain],
    nodes: &[Node],
    arena: &Arena<'a>,
    lp: Option<bool>,
    depth: u32,
) -> Result<&'a [L<'a>], PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    /* the list is made once: at about one item per node, given back
     * whole when the selects make it again */
    let mut out = AVec::with_capacity(arena, nodes.len()).map_err(oom)?;
    /* where each node's items start in `out`, for a continue's */
    let continues = nodes.iter().any(|n| matches!(n, Node::Continue));
    let starts = arena.alloc_filled(if continues { nodes.len() + 1 } else { 0 }, 0usize).map_err(oom)?;
    for (k, node) in nodes.iter().enumerate() {
        if let Some(s) = starts.get_mut(k) {
            *s = out.len();
        }
        match *node {
            /* a value nothing reads makes no GLSL instruction
             * (statements.rs `dropped`): a branch of such alone is empty */
            Node::Instr(id) if dropped_value(m, uses, chain, id.0) => {}
            Node::Instr(id) => out.push(arena, L::Instr(id.0)).map_err(oom)?,
            Node::If { cond, then_, else_ } => {
                let t = shape_list(m, konsts, uses, chain, m.nodes_of(then_), arena, lp, depth + 1)?;
                let e = shape_list(m, konsts, uses, chain, m.nodes_of(else_), arena, lp, depth + 1)?;
                /* a constant condition: the branch it takes, in place of
                 * the if (opt_if_simplification.cpp:96-113); its values
                 * are dropped ([`folded_cond`], statements.rs) */
                let konst = match super::int_bool::konst(m, cond.val) {
                    Some((_, _, b)) => Some(b[usize::from(cond.swizzle[0] & 3)] != 0),
                    None => folded_cond(konsts, cond)?,
                };
                if let Some(c) = konst {
                    let taken = if c { t } else { e };
                    out.extend_from_slice(arena, taken).map_err(oom)?;
                    continue;
                }
                /* do_if_simplification (opt_if_simplification.cpp:79-127) */
                /* do_if_simplification removes it with its condition,
                 * whose values are dropped (statements.rs) */
                if removed_if(m, konsts, then_, else_, 0)? {
                    continue;
                }
                let (cond, t, e) = match (t.is_empty(), e.is_empty()) {
                    (true, true) => {
                        return Err(shape(
                            "an if with two empty branches (GLSL's do_if_simplification removes it with its \
                             condition)",
                        ))
                    }
                    (true, false) => (Cond::Not(one(arena, Cond::Ir(cond))?), e, t),
                    _ => (Cond::Ir(cond), t, e),
                };
                /* opt_flatten_nested_if_blocks (:84-103): the outer then
                 * holds the inner if alone (its condition's values, no
                 * statement), neither has an else */
                let mut cond = cond;
                let mut t = t;
                if e.is_empty() {
                    if let Some((&L::If { cond: inner, then_, else_: &&[] }, before)) = t.split_last() {
                        if before.iter().all(|l| matches!(*l, L::Instr(i) if !statement(m, i))) {
                            for l in before {
                                out.push(arena, *l).map_err(oom)?;
                            }
                            cond = Cond::And(one(arena, cond)?, inner);
                            t = then_;
                        }
                    }
                }
                let (then_, else_) = (arm(arena, t)?, arm(arena, e)?);
                out.push(arena, L::If { cond: one(arena, cond)?, then_, else_ }).map_err(oom)?;
            }
            /* the body and the continue instructions apart, as GLSL IR has
             * them (ast_to_hir.cpp:7402-7421) */
            Node::Loop { body, do_while } => {
                let nodes = m.nodes_of(body);
                let (b, c) = nodes.split_at(nodes.len() - continue_len(m, nodes, do_while));
                let body = shape_list(m, konsts, uses, chain, b, arena, Some(do_while), depth + 1)?;
                let cont = shape_list(m, konsts, uses, chain, c, arena, Some(do_while), depth + 1)?;
                let (body, cont) = (arm(arena, body)?, arm(arena, cont)?);
                out.push(arena, L::Loop { body, cont, do_while, flag: false }).map_err(oom)?;
            }
            Node::Break => out.push(arena, L::Break).map_err(oom)?,
            /* the front end's copy of the continue instructions before it
             * is not GLSL's: the jump goes to them */
            Node::Continue => {
                let Some(do_while) = lp else { return Err(shape("a continue outside a loop")) };
                let copy = continue_len(m, &nodes[..k], do_while);
                out.truncate(starts[k - copy]);
                out.push(arena, L::Continue).map_err(oom)?;
            }
            /* where it stands in the source (lower.rs `keeps_returns`) */
            Node::Return => {
                let place = match k.checked_sub(1).map(|k| nodes[k]) {
                    Some(Node::Instr(i)) if m.origin_of(ValueId(i.0)) == Some(Origin::Return) => Some(i.0),
                    _ => None,
                };
                out.push(arena, L::Return(place)).map_err(oom)?;
            }
        }
    }
    // SAFETY: nothing refers to `starts` any more.
    unsafe { arena.give_back(starts) };
    match selects_of(m, uses, out.as_slice(), arena, depth)? {
        Some(list) => {
            /* the list the selects were made from is not read again */
            out.release(arena);
            Ok(list)
        }
        None => Ok(out.into_fit(arena)),
    }
}

/// The selects of `list` ([`select`]) as GLSL IR has them: an `if` at the
/// select's place, each operand's values and statements (a constructor's
/// stores, a built-in's expansion) in its branch, the select's value then
/// the temporary's read. A select inside another's operand is in that
/// one's branch.
fn selects_of<'a>(
    m: &Module<'_>,
    uses: &[u16],
    list: &[L<'a>],
    arena: &Arena<'a>,
    depth: u32,
) -> Result<Option<&'a [L<'a>]>, PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    if !list.iter().any(|l| matches!(*l, L::Instr(i) if select(m, ValueId(i)).is_some())) {
        return Ok(None);
    }
    /* the branch each instruction of the list is claimed by: (the item of
     * the select, the branch, how often the branch reads the value), the
     * outer selects first */
    let claim = arena.alloc_filled(list.len(), (u32::MAX, 0u8, 0u16)).map_err(oom)?;
    let at = |i: u32| list.iter().position(|l| matches!(*l, L::Instr(x) if x == i));
    for k in (0..list.len()).rev() {
        let L::Instr(v) = list[k] else { continue };
        let Some(sel) = select(m, ValueId(v)) else { continue };
        if claim[k].0 != u32::MAX {
            continue;
        }
        if uses.get(v as usize) != Some(&1) {
            return Err(shape("a ?:, && or || whose value is read more than once"));
        }
        if super::int_bool::is_konst(m, sel.cond.val) {
            return Err(shape("a ?: of a constant condition (ast_to_hir picks the operand; not built)"));
        }
        for (b, p) in sel.picks.iter().enumerate() {
            let Pick::Src(x) = *p else { continue };
            let mut stack = [ValueId(0); 64];
            let mut n = 1;
            stack[0] = x.val;
            while n > 0 {
                n -= 1;
                let y = stack[n];
                if super::int_bool::is_konst(m, y) {
                    continue;
                }
                let Some(j) = at(y.0) else {
                    return Err(shape("a ?:, && or || operand made outside its statement"));
                };
                /* each read of the value comes by here once */
                if (claim[j].0, claim[j].1) == (k as u32, b as u8) {
                    claim[j].2 = claim[j].2.saturating_add(1);
                    continue;
                }
                if claim[j].0 != u32::MAX {
                    return Err(shape("a ?:, && or || operand shared with another reader"));
                }
                claim[j] = (k as u32, b as u8, 1);
                let mut push = |z: ValueId| {
                    if n == stack.len() {
                        return Err(shape("a ?:, && or || operand of more than 64 values"));
                    }
                    stack[n] = z;
                    n += 1;
                    Ok(())
                };
                match m.def(y) {
                    Some(&Op::Alu(a, srcs)) => {
                        for z in &srcs[..a.arity()] {
                            push(z.val)?;
                        }
                    }
                    /* a constructor's temporary: its stores are the
                     * operand's statements */
                    Some(&Op::LoadLocal { local, index: None, .. })
                        if m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()) =>
                    {
                        for (i, op) in m.instrs.iter().enumerate() {
                            if let Op::StoreLocal { local: l, src, .. } = *op {
                                if l == local {
                                    push(ValueId(i as u32))?;
                                    push(src.val)?;
                                }
                            }
                        }
                    }
                    Some(Op::StoreLocal { .. }) => {}
                    Some(Op::LoadLocal { .. } | Op::LoadInput { .. } | Op::LoadUniform { .. }) => {}
                    /* a uniform array's element at a run-time index */
                    Some(&Op::LoadUniformIdx { index, .. }) => push(index.val)?,
                    /* a look-up is a call: its `texture_retval` is the
                     * branch's (ast_function.cpp `generate_call`), and
                     * grafted into the assignment there (tex.rs) */
                    Some(op @ (Op::Tex { .. } | Op::TexSize { .. })) => {
                        let (srcs, n) = op.tex_srcs();
                        for z in srcs[..n].iter().flatten() {
                            push(z.val)?;
                        }
                    }
                    _ => return Err(shape("a ?:, && or || operand of a shape not built")),
                }
            }
        }
    }
    /* what a branch makes is read there alone. A matrix product reads its
     * vector once for each column, all in the branch; a built-in's
     * expansion reads its values as it needs (call.rs builds Mesa's body
     * from the arguments) */
    for (l, c) in list.iter().zip(claim.iter()) {
        let L::Instr(y) = *l else { continue };
        /* a built-in's whole expansion is one reader in `uses` */
        if c.0 != u32::MAX
            && uses.get(y as usize).is_none_or(|&n| n != 1 && n != c.2)
            && !matches!(m.origin_of(ValueId(y)), Some(Origin::Step | Origin::Builtin { .. }))
            && !matches!(m.def(ValueId(y)), Some(Op::StoreLocal { .. }))
        {
            return Err(shape("a ?:, && or || operand shared with another reader"));
        }
    }
    let branch = |k: usize, b: u8| -> Result<&'a [L<'a>], PassError> {
        let n = claim.iter().filter(|c| (c.0, c.1) == (k as u32, b)).count();
        let mut out = AVec::with_capacity(arena, n).map_err(oom)?;
        for (j, l) in list.iter().enumerate() {
            if (claim[j].0, claim[j].1) == (k as u32, b) {
                out.push(arena, *l).map_err(oom)?;
            }
        }
        Ok(match selects_of(m, uses, out.as_slice(), arena, depth + 1)? {
            Some(x) => {
                out.release(arena);
                x
            }
            None => out.into_slice(),
        })
    };
    /* the list once: its items no select claims, and the selects */
    let n: usize = (0..list.len())
        .filter(|&k| claim[k].0 == u32::MAX)
        .map(|k| if matches!(list[k], L::Instr(v) if select(m, ValueId(v)).is_some()) { 2 } else { 1 })
        .sum();
    let mut out = AVec::with_capacity(arena, n).map_err(oom)?;
    for (k, l) in list.iter().enumerate() {
        if claim[k].0 != u32::MAX {
            continue;
        }
        if let L::Instr(v) = *l {
            if let Some(sel) = select(m, ValueId(v)) {
                let (then_, else_) = (arm(arena, branch(k, 0)?)?, arm(arena, branch(k, 1)?)?);
                out.push(arena, L::Select { v, sel: one(arena, sel)?, then_, else_ }).map_err(oom)?;
            }
        }
        out.push(arena, *l).map_err(oom)?;
    }
    let out = out.into_fit(arena);
    // SAFETY: nothing refers to `claim` any more.
    unsafe { arena.give_back(claim) };
    ahead_of_constructors(m, uses, out, arena).map(Some)
}

/// The constructor's temporary the select `v` is an argument of: the
/// unnamed local its value is stored to, as it is or through an expression
/// only that store reads (`vec4(x, (c ? a : b) + y, ...)`; another select's
/// condition is such an expression).
fn constructor_of(m: &Module<'_>, uses: &[u16], v: u32) -> Option<LocalId> {
    let mut v = v as usize;
    /* a value's reader comes after it */
    while uses.get(v) == Some(&1) {
        let reads = |op: &Op| {
            let mut found = false;
            op.for_each_src(|s| found |= s.val.0 as usize == v);
            found
        };
        let at = v + 1 + m.instrs.get(v + 1..)?.iter().position(reads)?;
        match m.instrs[at] {
            Op::StoreLocal { local, src, .. } if src.val.0 as usize == v => {
                return m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()).then_some(local);
            }
            Op::Alu(..) | Op::Tex { .. } | Op::TexSize { .. } => v = at,
            _ => return None,
        }
    }
    None
}

/// Calls `f` with every value under the items of `list`, a select's own
/// value (it reads the condition and the operands) with them.
fn values_under(list: &[L<'_>], f: &mut dyn FnMut(u32)) {
    for l in list {
        l.values().for_each(&mut *f);
        match *l {
            L::Select { v, then_, else_, .. } => {
                f(v);
                values_under(then_, f);
                values_under(else_, f);
            }
            L::If { then_, else_, .. } => {
                values_under(then_, f);
                values_under(else_, f);
            }
            L::Loop { body, cont, .. } => {
                values_under(body, f);
                values_under(cont, f);
            }
            L::Call { list, .. } => values_under(list, f),
            _ => {}
        }
    }
}

/// A select in an argument of a constructor ([`constructor_of`]):
/// ast_function evaluates every argument, the select's `if` with it, before
/// the constructor's assignments to its temporary (ast_function.cpp
/// :1528-1597 `emit_inline_vector_constructor` after `process_parameters`);
/// the IR stores each argument as it goes. So what the arguments up to the
/// select make goes ahead of the constructor's first store, in the
/// source's order: their statements (an assignment, another select, an
/// inner constructor's stores), the select, and the values these read. The
/// constructor's stores and the values only they read come after it.
///
/// No select or assignment overtakes another one of the same constructor,
/// so one that reads what an argument before it assigns (`vec4(x, y = z,
/// (y > 0.0 ? a : b) + c, ...)`) reads the new value. The list holds
/// single instructions: [`pack`] makes its [`L::Run`]s later.
fn ahead_of_constructors<'a>(
    m: &Module<'_>,
    uses: &[u16],
    list: &'a [L<'a>],
    arena: &Arena<'a>,
) -> Result<&'a [L<'a>], PassError> {
    let mut list = list;
    for p in 0..list.len() {
        let L::Select { v, .. } = list[p] else { continue };
        let Some(temp) = constructor_of(m, uses, v) else { continue };
        let stores = |l: &L<'_>| match *l {
            L::Instr(i) => matches!(m.def(ValueId(i)), Some(&Op::StoreLocal { local, .. }) if local == temp),
            _ => false,
        };
        let Some(q) = list[..p].iter().position(stores) else { continue };
        let mut out = AVec::with_capacity(arena, list.len()).map_err(oom)?;
        /* the values and the locals' stores that go ahead read or make */
        let read = arena.alloc_filled(m.instrs.len(), false).map_err(oom)?;
        let stored = arena.alloc_filled(m.locals.len(), false).map_err(oom)?;
        let ahead = arena.alloc_filled(p - q, false).map_err(oom)?;
        /* backwards: a value's readers come after it */
        for k in (q..=p).rev() {
            let l = &list[k];
            let goes = match *l {
                _ if stores(l) => false,
                L::Instr(i) => match m.def(ValueId(i)) {
                    Some(Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Discard) | None => true,
                    /* a read of what a statement after it assigns */
                    Some(&Op::LoadLocal { local, .. }) if stored[local.0 as usize] => true,
                    _ => read[i as usize],
                },
                _ => true,
            };
            if !goes {
                continue;
            }
            if k < p {
                ahead[k - q] = true;
            }
            values_under(core::slice::from_ref(l), &mut |i| {
                let Some(op) = m.def(ValueId(i)) else { return };
                op.for_each_src(|s| read[s.val.0 as usize] |= !super::int_bool::is_konst(m, s.val));
                if let Op::StoreLocal { local, .. } = *op {
                    stored[local.0 as usize] = true;
                }
            });
        }
        out.extend_from_slice(arena, &list[..q]).map_err(oom)?;
        for goes in [true, false] {
            for (l, _) in list[q..p].iter().zip(&*ahead).filter(|(_, a)| **a == goes) {
                out.push(arena, *l).map_err(oom)?;
            }
            if goes {
                out.push(arena, list[p]).map_err(oom)?;
            }
        }
        out.extend_from_slice(arena, &list[p + 1..]).map_err(oom)?;
        // SAFETY: nothing refers to the three any more; the last made goes
        // first.
        unsafe {
            arena.give_back(ahead);
            arena.give_back(stored);
            arena.give_back(read);
        }
        list = out.into_fit(arena);
    }
    Ok(list)
}

/// The IR instruction `i` is a statement of GLSL IR, or makes one before
/// `opt_flatten_nested_if_blocks` runs: an assignment, a `discard`, a `?:`
/// (an `if`, ast_to_hir.cpp:1985-2010), a built-in's call (inlined as
/// statements by `lower_builtins`, glsl_parser_extras.cpp:2493).
fn statement(m: &Module<'_>, i: u32) -> bool {
    let v = ValueId(i);
    matches!(
        m.def(v),
        Some(Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Discard | Op::Alu(AluOp::Bcsel, _)) | None
    ) || matches!(m.origin_of(v), Some(Origin::Builtin { .. } | Origin::Step))
        || select(m, v).is_some()
}

/// The walk of `tree` in glsl_to_nir's order with the edges of GLSL's
/// basic blocks (ir_basic_block.cpp:47-90): before and after each branch
/// of an `if` and the body of a loop, after a jump and after a `discard`
/// (an `ir_jump`, ir.h:162-167), and after a built-in whose body has an
/// `if` ([`ends_a_block`]). An `if`'s condition is in the block before it.
pub(super) fn steps<'a>(m: &Module<'_>, tree: &[L<'_>], arena: &Arena<'a>) -> Result<&'a [Step], PassError> {
    let mut out = AVec::new();
    steps_of(m, tree, &mut out, arena)?;
    Ok(out.into_fit(arena))
}

/// The built-in call `v` is inlined to an `if` that returns in each branch
/// (builtin_functions.cpp `_refract`, `_faceforward`): what follows it is
/// in another block, and so is the read of its `<name>_retval`.
pub(super) fn ends_a_block(m: &Module<'_>, v: ValueId) -> bool {
    let Some(Origin::Builtin { id, .. }) = m.origin_of(v) else { return false };
    matches!(super::builtin_call::builtin_name(id), Some("refract" | "faceforward"))
}

fn pick_step<'a>(p: Pick, out: &mut AVec<'a, Step>, arena: &Arena<'a>) -> Result<(), PassError> {
    match p {
        Pick::Src(s) => out.push(arena, Step::Pick(s.val.0)).map_err(oom),
        Pick::Bool(_) => Ok(()),
    }
}

fn steps_of<'a>(m: &Module<'_>, list: &[L<'_>], out: &mut AVec<'a, Step>, arena: &Arena<'a>) -> Result<(), PassError> {
    for l in list {
        match *l {
            L::Instr(_) | L::Run { .. } => {
                for i in l.values() {
                    out.push(arena, Step::Instr(i)).map_err(oom)?;
                    if matches!(m.def(ValueId(i)), Some(Op::Discard)) || ends_a_block(m, ValueId(i)) {
                        out.push(arena, Step::Edge).map_err(oom)?;
                    }
                }
            }
            /* an `if` of constants, or a `?:`: GLSL has taken the branch
             * before it grafts (ast_to_hir.cpp:1974-1979,
             * opt_if_simplification.cpp:83-103), and no block of it ends;
             * ours is an `if` until nir_opt_dead_cf */
            L::If { cond: &Cond::Ir(cond), then_, else_ } | L::Select { sel: &Sel { cond, .. }, then_, else_, .. }
                if super::int_bool::constant_tree(m, cond.val, 0) =>
            {
                out.push(arena, Step::Folded).map_err(oom)?;
                steps_of(m, then_, out, arena)?;
                steps_of(m, else_, out, arena)?;
                out.push(arena, Step::Folded).map_err(oom)?;
            }
            L::If { then_, else_, .. } => {
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(m, then_, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(m, else_, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
            }
            /* the body and the continue instructions are blocks of their
             * own (ir_basic_block.cpp:72-77) */
            L::Loop { body, cont, .. } => {
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(m, body, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(m, cont, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
            }
            /* a jump ends a basic block (ir_basic_block.cpp:47-90) */
            L::Break | L::Continue | L::Return(_) => out.push(arena, Step::Edge).map_err(oom)?,
            /* made by lower_jumps and nir_lower_returns, after the
             * grafting */
            L::SetFlag(_) | L::RetSet | L::JumpFlag => {}
            L::Select { sel, then_, else_, .. } => {
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(m, then_, out, arena)?;
                pick_step(sel.picks[0], out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(m, else_, out, arena)?;
                pick_step(sel.picks[1], out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
            }
            /* a call ends its block (ir_basic_block.cpp:79-82), and the
             * callee's body is a function of its own */
            L::Call { list, .. } => {
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(m, list, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
            }
        }
    }
    Ok(())
}

/// Where each IR value stands in the conditions of the `if`s of `tree`:
/// [`IN_COND`] for a value of a condition's expression, [`COND`] for a
/// condition that is one value read whole (`if (b)`). GLSL grafts into an
/// `if`'s condition only when the condition is the variable's read itself
/// (opt_tree_grafting.cpp:262-273, `do_graft` of the condition, then no
/// visit of its operands), so a local read inside a condition keeps its
/// variable, and so does a built-in's call, whose `<name>_retval` its
/// inlining made ([`RETVAL`], [`calls_in_conds`]); the call's own operands
/// are its statement's, not the condition's.
pub(super) fn cond_marks<'a>(m: &Module<'_>, tree: &[L<'_>], arena: &Arena<'a>) -> Result<&'a [u8], PassError> {
    let marks = arena.alloc_filled(m.instrs.len(), 0u8).map_err(oom)?;
    mark_list(m, tree, marks, 0)?;
    Ok(marks)
}

/// [`cond_marks`]: a value of a condition's expression.
pub(super) const IN_COND: u8 = 1;
/// [`cond_marks`]: a condition read whole.
pub(super) const COND: u8 = 2;
/// [`cond_marks`]: a built-in's call inside a condition's expression, kept
/// in its `<name>_retval` ([`calls_in_conds`]).
pub(super) const RETVAL: u8 = 3;

fn mark_list(m: &Module<'_>, list: &[L<'_>], marks: &mut [u8], depth: u32) -> Result<(), PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    for l in list {
        match *l {
            L::Instr(_) | L::Run { .. } | L::Break | L::Continue => {}
            L::SetFlag(_) | L::Return(_) | L::RetSet | L::JumpFlag => {}
            L::If { cond, then_, else_ } => {
                mark_condition(m, cond, marks)?;
                mark_list(m, then_, marks, depth + 1)?;
                mark_list(m, else_, marks, depth + 1)?;
            }
            L::Loop { body, cont, .. } => {
                mark_list(m, body, marks, depth + 1)?;
                mark_list(m, cont, marks, depth + 1)?;
            }
            L::Call { list, .. } => mark_list(m, list, marks, depth + 1)?,
            L::Select { sel, then_, else_, .. } => {
                mark_condition(m, &Cond::Ir(sel.cond), marks)?;
                mark_list(m, then_, marks, depth + 1)?;
                mark_list(m, else_, marks, depth + 1)?;
            }
        }
    }
    Ok(())
}

/// The marks of one condition `c`. Each built-in's call in it is its
/// `<name>_retval` statement ([`RETVAL`]): GLSL makes the calls as
/// statements of their own in the order of the expression
/// (ast_function.cpp `generate_call`, inlined where it is made), and the
/// translation makes them in that order as it walks the condition,
/// operands first ([`Tx::cond_retval`]). Two or more are taken in one
/// `if`'s own condition only ([`one_retval`]).
fn mark_condition(m: &Module<'_>, c: &Cond<'_>, marks: &mut [u8]) -> Result<(), PassError> {
    let mut calls = 0;
    match *c {
        Cond::Ir(s) if s.swizzle[0] == 0 && width(m, s.val) == 1 => {
            if let Some(x) = marks.get_mut(s.val.0 as usize) {
                *x = COND;
            }
            /* a built-in's call that is the whole condition (`all(equal(a,
             * b))`) is grafted into it (opt_tree_grafting.cpp visits an
             * `if`'s condition itself), and what the call's assignment
             * read was grafted into that: no statement of an operand's
             * call stays */
            if !matches!(m.origin_of(s.val), Some(Origin::Builtin { .. })) {
                mark_operands(m, s.val, marks, 0, &mut calls);
            }
        }
        _ => mark_cond(m, c, marks, &mut calls),
    }
    one_retval(m, c, marks, calls)
}

/// Of two or more built-ins' calls inside one condition, the shapes whose
/// statements' order is not built: a condition of more than one `if`
/// (`&&` of opt_flatten_nested_if_blocks, whose inner `if` keeps its
/// statements in the outer one's branch), and two mediump calls a highp
/// operation of the condition reads: lower_precision puts a `lowerp` temporary of each
/// ahead of the `if` (lower_precision.cpp:1257-1290), into which the
/// graft moves the call's statement, after every other one
/// ([`lowerp_call`]); the order of two of them is not built. A `!` of
/// one `if`'s condition (do_if_simplification's `logic_not` of an `if`
/// with an empty then-branch, opt_if_simplification.cpp:77-127) keeps the
/// statements ahead of the `if` in the expression's order, as the
/// condition itself does (`deqp_glcfif_not_*`).
fn one_retval(m: &Module<'_>, c: &Cond<'_>, marks: &[u8], calls: u32) -> Result<(), PassError> {
    if calls <= 1 {
        return Ok(());
    }
    if !matches!(c, Cond::Ir(_) | Cond::Not(&Cond::Ir(_))) {
        return Err(shape(
            "two built-ins' calls inside a condition of more than one if (the order of their _retval statements is \
             not built)",
        ));
    }
    let lowerp =
        (0..marks.len()).filter(|&i| marks[i] == RETVAL && in_cond_of(m, c, i) && lowerp_call(m, ValueId(i as u32)));
    if lowerp.count() > 1 {
        return Err(shape(
            "two mediump built-ins' calls a highp operation of one if's condition reads (the order of their lowerp \
             temporaries is not built)",
        ));
    }
    Ok(())
}

/// The value `i` is inside the expression of the condition `c` (its
/// readers, up to a root of `c`).
fn in_cond_of(m: &Module<'_>, c: &Cond<'_>, i: usize) -> bool {
    let mut roots = [0u32; 8];
    let mut n = 0;
    cond_roots(c, &mut roots, &mut n);
    let mut x = i;
    for _ in 0..64 {
        if roots[..n].contains(&(x as u32)) {
            return true;
        }
        let Some(y) = (x + 1..m.instrs.len()).find(|&y| {
            let mut reads = false;
            m.instrs[y].for_each_src(|s| reads |= s.val.0 as usize == x);
            reads
        }) else {
            return false;
        };
        x = y;
    }
    false
}

/// The built-in's call `v` inside a condition is a mediump one that a
/// highp operation of the condition reads: lower_precision lowers the call
/// and converts its value into a `lowerp` temporary ahead of the `if`
/// (lower_precision.cpp:1257-1290), and the graft moves the call's
/// `_retval` statement into that assignment, after the calls' other
/// statements ([`Tx::cond_retval`]).
fn lowerp_call(m: &Module<'_>, v: ValueId) -> bool {
    if m.prec_of(v) != Prec::Medium {
        return false;
    }
    let x = v.0 as usize;
    let reader = (x + 1..m.instrs.len()).find(|&y| {
        let mut reads = false;
        m.instrs[y].for_each_src(|s| reads |= s.val.0 as usize == x);
        reads
    });
    reader.is_some_and(|y| matches!(m.instrs[y], Op::Alu(..)) && m.prec_of(ValueId(y as u32)) == Prec::High)
}

fn mark_cond(m: &Module<'_>, c: &Cond<'_>, marks: &mut [u8], calls: &mut u32) {
    match *c {
        Cond::Ir(s) => mark_in_cond(m, s.val, marks, 0, calls),
        Cond::Not(x) => mark_cond(m, x, marks, calls),
        Cond::And(x, y) => {
            mark_cond(m, x, marks, calls);
            mark_cond(m, y, marks, calls);
        }
        Cond::Flag | Cond::Return => {}
    }
}

/// The operands of `v` (an operation's, down to the reads) are values of a
/// condition's expression.
fn mark_operands(m: &Module<'_>, v: ValueId, marks: &mut [u8], depth: u32, calls: &mut u32) {
    let Some(&Op::Alu(a, s)) = m.def(v) else { return };
    if depth > 64 {
        return;
    }
    for x in &s[..a.arity()] {
        mark_in_cond(m, x.val, marks, depth + 1, calls);
    }
}

/// `v` is a value of a condition's expression: [`IN_COND`] and its
/// operands too, or, for a built-in's call, [`RETVAL`] and its operands
/// left as a statement's ([`calls_in_conds`]); `calls` counts the calls.
fn mark_in_cond(m: &Module<'_>, v: ValueId, marks: &mut [u8], depth: u32, calls: &mut u32) {
    let retval = matches!(m.origin_of(v), Some(Origin::Builtin { .. }));
    if let Some(k) = marks.get_mut(v.0 as usize) {
        *k = if retval { RETVAL } else { IN_COND };
    }
    if retval {
        *calls += 1;
    } else {
        mark_operands(m, v, marks, depth, calls);
    }
}

/// The built-in calls inside a condition's expression: GLSL's inlining
/// (lower_builtins.cpp, opt_function_inlining.cpp) leaves `<name>_retval =
/// <body>` before the `if`, a statement of its own, and tree grafting does
/// not move it into the condition's expression ([`cond_marks`]): the
/// condition reads the variable ([`Tx::cond_retval`]). Its body is the
/// statement's tree: a built-in inside it is grafted there as in any
/// assignment, so only the outermost one is [`RETVAL`]: an operation's value
/// of any type (`!any(lessThan(a, b))`), a look-up's (`if (texture2D(s,
/// c).x < 0.7) discard;`) or a texture size's (`if (textureSize(s, l) ==
/// size)`, dEQP-GLES3 `texture_functions.texturesize`). The pairs of calls
/// [`one_retval`] names are refused.
pub(super) fn calls_in_conds(m: &Module<'_>, marks: &[u8]) -> Result<(), PassError> {
    for (i, &k) in marks.iter().enumerate() {
        let v = ValueId(i as u32);
        if k == RETVAL && !matches!(m.def(v), Some(Op::Alu(..) | Op::Tex { .. } | Op::TexSize { .. })) {
            return Err(shape("a built-in's call inside an if's condition that is no operation of the IR"));
        }
    }
    Ok(())
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The built-in's value `made` of `v`, assigned to its `<name>_retval`
    /// where it is made, when a call or a `?:` follows it in the expression
    /// ([`Chain::Kept`]); [`Tx::read_temporary`] reads it.
    pub(super) fn kept_retval(&mut self, v: ValueId, made: DefId) -> Result<DefId, PassError> {
        let i = v.0 as usize;
        if !matches!(self.chain[i], Chain::Kept { .. }) {
            return Ok(made);
        }
        let Some(Origin::Builtin { id, .. }) = self.m.origin_of(v) else {
            return Err(shape("a look-up ahead of a call that is no built-in"));
        };
        let (var, _, _) = self.retval_store(v, id, made)?;
        self.end_statement()?;
        self.set_flat(i, var)?;
        Ok(made)
    }

    /// The `<name>_retval` of the call `v` of the built-in `id`, assigned
    /// `made`: the variable, its lanes and their width.
    fn retval_store(
        &mut self,
        v: ValueId,
        id: crate::shaderc::online::ir::BuiltinId,
        made: DefId,
    ) -> Result<(VarId, u8, u8), PassError> {
        let d = self.b.sh.def(made);
        let (comps, bits) = (d.comps, d.bits);
        let name = super::builtin_call::builtin_name(id).ok_or(shape("a built-in of no name"))?;
        let mut full = [0u8; 40];
        let tail = b"_retval";
        if name.len() + tail.len() > full.len() {
            return Err(shape("a built-in of a long name"));
        }
        full[..name.len()].copy_from_slice(name.as_bytes());
        full[name.len()..name.len() + tail.len()].copy_from_slice(tail);
        let text = core::str::from_utf8(&full[..name.len() + tail.len()]).map_err(|_| shape("a built-in's name"))?;
        let name = self.arena.alloc_str(text).map_err(oom)?;
        let (base, precision) =
            if bits == 16 { (BaseType::Float16, 2) } else { (super::int_bool::base_of(self.m, v), super::vars::HIGHP) };
        let var = self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type::vec(base, comps),
            precision,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name,
        })?;
        /* the assignment's left-hand side first (glsl_to_nir.cpp
         * `visit(ir_assignment *)`), before the call's own tree */
        let first = self.first[v.0 as usize];
        let deref = if first.is_none() {
            self.b.deref_var(var)?
        } else {
            let (d, at) = self.at(Cursor::BeforeInstr(first), |t| Ok(t.b.deref_var(var)?))?;
            self.first[v.0 as usize] = at;
            d
        };
        self.store_deref(deref, made, comps, (1 << comps) - 1)?;
        Ok((var, comps, bits))
    }

    /// The built-in's value `made` of `v` read inside a condition's
    /// expression ([`calls_in_conds`]): stored in its `<name>_retval`
    /// (ast_function.cpp's temporary of the call, lower_precision's 16-bit
    /// `mediump` one for a lowered call, glsl_to_nir's highp otherwise) and
    /// read back, the condition's operand that read.
    pub(super) fn cond_retval(&mut self, v: ValueId, made: DefId) -> Result<DefId, PassError> {
        /* one that stays ahead of a `?:` is [`Tx::kept_retval`]'s */
        if self.conds.get(v.0 as usize) != Some(&RETVAL) || matches!(self.chain[v.0 as usize], Chain::Kept { .. }) {
            return Ok(made);
        }
        let Some(Origin::Builtin { id, .. }) = self.m.origin_of(v) else { return Ok(made) };
        if self.uses.get(v.0 as usize) != Some(&1) {
            return Err(shape("a built-in's call inside an if's condition read more than once (not built)"));
        }
        let (var, comps, bits) = self.retval_store(v, id, made)?;
        /* the statement comes before the `if`: ahead of the condition's
         * operands made before it (`u < length(c)` reads `u` after it) */
        let Cursor::AfterInstr(store) = self.b.cursor else { return Err(shape("nothing built")) };
        let span = self.first[v.0 as usize];
        /* a call lower_precision's `lowerp` holds is that statement, the
         * last ahead of the `if` ([`lowerp_call`]) */
        let after = if bits == 16 && lowerp_call(self.m, v) { None } else { self.cond_stmts_after(v) };
        let start = match (self.cond_start(v), after) {
            (Some(a), Some(b)) => Some(if self.follows(a, b) { b } else { a }),
            (a, b) => a.or(b),
        };
        let start = start.filter(|&at| !span.is_none() && self.follows(span, at));
        if let Some((at, span)) = start.map(|at| (at, self.with_operands(span, at, store))).filter(|(at, s)| at != s) {
            let back = self.b.sh.instr_prev(span);
            let mut x = span;
            let mut to = Cursor::BeforeInstr(at);
            loop {
                let next = self.b.sh.instr_next(x);
                self.b.sh.instr_move(to, x)?;
                to = Cursor::AfterInstr(x);
                if x == store {
                    break;
                }
                x = next;
            }
            /* the builder goes on where the statement was made */
            self.b.cursor = Cursor::AfterInstr(back);
        }
        /* the condition reads the variable: an operand made after this
         * one goes before its read, not before the statement. A mediump
         * call a highp operation reads is lower_precision's `lowerp`
         * statement, the last ahead of the `if` ([`lowerp_call`]): the
         * statement of a call made after it goes before it */
        let deref = self.b.deref_var(var)?;
        if !(bits == 16 && lowerp_call(self.m, v)) {
            self.first[v.0 as usize] = self.b.sh.def_instr(deref);
        }
        self.load_deref(deref, comps)
    }

    /// The first instruction of the statements the IR made for the
    /// condition whose expression holds the call `v` ([`RETVAL`]) after
    /// the call: a constructor's `vec_ctor` of a later operand
    /// (`log(x) * y >= exp(vec3(a, b, c)).y`). GLSL makes the call's
    /// statement and those in the order of the expression (ast_function.cpp
    /// `generate_call`, `emit_inline_vector_constructor`), so the call's
    /// goes ahead of them, whichever operand the translation walks first;
    /// the IR's value ids are that order. None when there is none. Not for
    /// a call lower_precision's `lowerp` holds, made after them all.
    fn cond_stmts_after(&self, v: ValueId) -> Option<InstrId> {
        let m = self.m;
        /* the condition's root, up the readers inside it */
        let mut x = v.0 as usize;
        for _ in 0..64 {
            let Some(y) = (x + 1..m.instrs.len()).find(|&y| {
                let mut reads = false;
                m.instrs[y].for_each_src(|s| reads |= s.val.0 as usize == x);
                reads
            }) else {
                break;
            };
            if !matches!(self.conds.get(y), Some(&IN_COND | &COND)) {
                break;
            }
            x = y;
        }
        let top = x as u32;
        self.stmts
            .as_slice()
            .iter()
            .filter(|e| e.0 > v.0 && e.0 < top && e.1 == self.block)
            .map(|e| e.2)
            .reduce(|a, b| if self.follows(a, b) { b } else { a })
    }

    /// The first instruction of a built-in's statement and its operands. The
    /// statement is `span` to `store`; an operand made before `span` but
    /// after `at` belongs to it as well, such as the index in
    /// `texture2D(s, u[int(texture2D(t, v).x)])`.
    fn with_operands(&self, span: InstrId, at: InstrId, store: InstrId) -> InstrId {
        let sh = &self.b.sh;
        let (mut first, mut x) = (span, span);
        while x != at {
            x = sh.instr_prev(x);
            let mut y = first;
            loop {
                if sh.instr_srcs(y).any(|s| sh.def_instr(sh.src_def(s)) == x) {
                    first = x;
                    break;
                }
                if y == store {
                    break;
                }
                y = sh.instr_next(y);
            }
        }
        first
    }

    /// The first instruction of the operands made so far of the condition
    /// whose expression holds `v` ([`RETVAL`]), up its readers: the place
    /// of the `<name>_retval` statement. None when it is the first.
    fn cond_start(&self, v: ValueId) -> Option<InstrId> {
        let m = self.m;
        let mut x = v.0 as usize;
        let mut best: Option<InstrId> = None;
        for _ in 0..64 {
            let y = (x + 1..m.instrs.len()).find(|&y| {
                let mut reads = false;
                m.instrs[y].for_each_src(|s| reads |= s.val.0 as usize == x);
                reads
            })?;
            if !matches!(self.conds.get(y), Some(&IN_COND | &COND)) {
                return best;
            }
            let Op::Alu(a, srcs) = m.instrs[y] else { return best };
            for s in &srcs[..a.arity()] {
                let k = s.val.0 as usize;
                if k == x || self.vals.get(k).is_none_or(|w| w.def.is_none()) {
                    continue;
                }
                /* read later, where the `if` is */
                if matches!(self.chain[k], Chain::Kept { .. }) {
                    continue;
                }
                let f = self.first.get(k).copied().unwrap_or(InstrId::NONE);
                if f.is_none() {
                    continue;
                }
                if best.is_none_or(|b| self.follows(b, f)) {
                    best = Some(f);
                }
            }
            if self.conds.get(y) == Some(&COND) {
                return best;
            }
            x = y;
        }
        best
    }
}

/// The IR values a condition reads (its `Cond::Ir` leaves), at most 8.
fn cond_roots(c: &Cond<'_>, out: &mut [u32; 8], n: &mut usize) {
    match *c {
        Cond::Ir(s) => {
            if *n < out.len() {
                out[*n] = s.val.0;
                *n += 1;
            }
        }
        Cond::Not(x) => cond_roots(x, out, n),
        Cond::And(x, y) => {
            cond_roots(x, out, n);
            cond_roots(y, out, n);
        }
        Cond::Flag | Cond::Return => {}
    }
}

/// glsl_to_nir evaluates an `if`'s condition at the `if`; the IR can have
/// made a value of it ahead of a statement GLSL makes first (`while (i++ <
/// n)`: the old value of `i` is read before the step's store, GLSL reads
/// its copy after it; a `?:` in the condition). As glsl_ir.rs's
/// `defer_rhs` does for an assignment: when a value of the condition's
/// tree (each read by it alone) is made before the last statement or
/// block edge ahead of the condition, the whole tree is made at the `if`
/// ([`Chain::Defer`] of the condition's first value), an element of a
/// uniform array and its index with it: left behind, the element is taken
/// for the condition's first operand and the statement of a built-in goes
/// ahead of it ([`Tx::cond_retval`]), past the constructor that built-in
/// reads. A built-in or a look-up with a statement after it is itself one,
/// made in its place, and the condition reads its result.
///
/// A matrix product in the condition is flattened into its own assignment
/// right before the `if` (`ir_rvalue_visitor` handles the operands of an
/// `ir_if`'s condition with the `ir_if` as the statement, `base_ir`,
/// ir_expression_flattening.cpp:62-79): the condition's last value is its
/// `holder` ([`cond_holder`]), and the tree is made at the `if` after it.
pub(super) fn defer_conds<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    holder: &mut ByValue<'a, (u32, u32)>,
    steps: &[Step],
    tree: &[L<'_>],
    selects: &[u32],
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    defer_conds_of(m, uses, chain, holder, steps, tree, selects, arena, 0)
}

/// The value that stands for the condition of the values `roots` as the
/// holder of its matrix products: the last one, which comes after every
/// value of the condition.
fn cond_holder(roots: &[u32]) -> Option<ValueId> {
    roots.iter().max().map(|&r| ValueId(r))
}

#[allow(clippy::too_many_arguments)]
fn defer_conds_of<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    holder: &mut ByValue<'a, (u32, u32)>,
    steps: &[Step],
    list: &[L<'_>],
    selects: &[u32],
    arena: &Arena<'a>,
    depth: u32,
) -> Result<(), PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    for l in list {
        let (cond, lists): (Cond<'_>, [&[L<'_>]; 2]) = match *l {
            L::If { cond, then_, else_ } => (*cond, [then_, else_]),
            L::Select { sel, then_, else_, .. } => (Cond::Ir(sel.cond), [then_, else_]),
            L::Loop { body, cont, .. } => (Cond::Flag, [body, cont]),
            L::Call { list, .. } => {
                defer_conds_of(m, uses, chain, holder, steps, list, selects, arena, depth + 1)?;
                continue;
            }
            L::Instr(_) | L::Run { .. } | L::Break | L::Continue => continue,
            L::SetFlag(_) | L::Return(_) | L::RetSet | L::JumpFlag => continue,
        };
        for x in lists {
            defer_conds_of(m, uses, chain, holder, steps, x, selects, arena, depth + 1)?;
        }
        defer_cond(m, uses, chain, holder, steps, &cond, selects, arena)?;
    }
    Ok(())
}

/// The value of a condition's tree read once, whose place is the reader's.
fn own_in_cond(m: &Module<'_>, uses: &[u16], chain: &[Chain], v: ValueId) -> bool {
    uses.get(v.0 as usize) == Some(&1)
        && chain.get(v.0 as usize) == Some(&Chain::No)
        && matches!(
            m.def(v),
            Some(
                Op::Alu(..)
                    | Op::Tex { .. }
                    | Op::TexSize { .. }
                    | Op::LoadUniform { .. }
                    | Op::LoadUniformIdx { .. }
                    | Op::LoadInput { .. }
                    | Op::LoadLocal { index: None, .. }
            )
        )
}

/// [`defer_conds`] of one condition.
#[allow(clippy::too_many_arguments)]
fn defer_cond<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    holder: &mut ByValue<'a, (u32, u32)>,
    steps: &[Step],
    cond: &Cond<'_>,
    selects: &[u32],
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    let mut roots = [u32::MAX; 8];
    let mut n = 0;
    cond_roots(cond, &mut roots, &mut n);
    let roots = &roots[..n];
    let pos = |v: u32| steps.iter().position(|s| *s == Step::Instr(v));
    let Some(holds) = cond_holder(roots) else { return Ok(()) };
    let at = roots.iter().filter_map(|&r| pos(r)).max();
    /* the last statement or edge before the condition */
    let store =
        |x: u32| matches!(m.def(ValueId(x)), Some(Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Discard));
    let prev = at.and_then(|at| {
        (0..at).rev().find(|&p| match steps[p] {
            Step::Edge | Step::Folded | Step::Pick(_) => true,
            Step::Instr(x) => store(x),
        })
    });
    /* a built-in or a look-up is a statement of its own, ahead of the
     * statements after it (a constructor's lanes, a `?:`, a call): it
     * stays, and the condition reads its `<name>_retval`. The one a
     * `lowerp` holds is made after them all ([`lowerp_call`]) */
    let kept = |v: ValueId| {
        let after = |p: usize| {
            steps[p..at.unwrap_or(p)].iter().any(|s| match *s {
                Step::Edge | Step::Pick(_) => true,
                Step::Folded => false,
                Step::Instr(x) => store(x),
            })
        };
        matches!(m.origin_of(v), Some(Origin::Builtin { .. })) && !lowerp_call(m, v) && pos(v.0).is_some_and(after)
    };
    /* the assignment of a product in the condition is such a statement: it
     * goes after those of all the built-ins and look-ups, a `lowerp`'s too
     * (lower_precision runs before the flattening). A call that is the
     * whole condition is grafted into it ([`cond_marks`]) */
    let call = |v: ValueId| super::glsl_ir::is_built_in(m, v) && !roots.contains(&v.0);
    let mut tree = [ValueId(0); 64];
    let mut k = cond_tree(m, uses, chain, roots, &|v| selects.contains(&v.0) || kept(v), &mut tree)?;
    let mut reads = Order { rows: [0; 16], n: 0 };
    let mut products = false;
    for &v in &tree[..k] {
        if let Some(op) = m.def(v) {
            op.for_each_src(|x| products |= is_product(uses, chain, x.val));
        }
    }
    let whole = roots.iter().any(|&r| is_product_read(m, uses, chain, ValueId(r)));
    if products || whole {
        k = cond_tree(m, uses, chain, roots, &|v| selects.contains(&v.0) || call(v), &mut tree)?;
        let mut order = Order { rows: [0; 16], n: 0 };
        for &r in roots {
            if is_product_read(m, uses, chain, ValueId(r)) {
                reads.push(r)?;
            } else {
                cond_products(m, uses, chain, ValueId(r), &tree[..k], &call, &mut order, 0)?;
            }
        }
        for (place, &x) in order.rows[..order.n].iter().enumerate() {
            super::glsl_ir::hold(holder, x as usize, (holds.0, place as u32), arena)?;
        }
        for &r in &reads.rows[..reads.n] {
            super::glsl_ir::graft_held_products(m, uses, chain, holder, holds.0, &[ValueId(r)], arena)?;
            if let Chain::GraftRead(graft) = chain[r as usize] {
                chain[r as usize] = Chain::DeferGraft { graft: Id24::new(graft), store: holds.0 };
            }
        }
    } else if !tree[..k].iter().any(|v| pos(v.0).zip(prev).is_some_and(|(p, prev)| p < prev)) {
        return Ok(());
    }
    for &v in &tree[..k] {
        let stays = if products || whole { call(v) } else { kept(v) };
        chain[v.0 as usize] = if stays { Chain::Kept { store: roots[0] } } else { Chain::Defer(roots[0]) };
    }
    Ok(())
}

/// The values of the condition of the values `roots`, each read by it alone
/// ([`own_in_cond`]), into `tree`; what a value `stop` names is made of is
/// not the condition's. Their count.
fn cond_tree(
    m: &Module<'_>,
    uses: &[u16],
    chain: &[Chain],
    roots: &[u32],
    stop: &dyn Fn(ValueId) -> bool,
    tree: &mut [ValueId; 64],
) -> Result<usize, PassError> {
    let mut k = 0;
    for &r in roots {
        if own_in_cond(m, uses, chain, ValueId(r)) {
            tree[k] = ValueId(r);
            k += 1;
        }
    }
    let mut j = 0;
    while j < k {
        let v = tree[j];
        j += 1;
        if stop(v) {
            continue;
        }
        /* an operation's operands, and the index of `u[i]` */
        let Some(op) = m.def(v) else { continue };
        let mut full = false;
        op.for_each_src(|x| {
            if own_in_cond(m, uses, chain, x.val) && !tree[..k].contains(&x.val) {
                if k == tree.len() {
                    full = true;
                    return;
                }
                tree[k] = x.val;
                k += 1;
            }
        });
        if full {
            return Err(shape("a condition of more than 64 values"));
        }
    }
    Ok(k)
}

/// The value `v` is a matrix product read once ([`Chain::Root`]).
fn is_product(uses: &[u16], chain: &[Chain], v: ValueId) -> bool {
    uses.get(v.0 as usize) == Some(&1) && matches!(chain.get(v.0 as usize), Some(Chain::Root(_)))
}

/// The value `v` reads a local whose right-hand side GLSL grafts into the
/// condition, and that one holds a matrix product (`bool b = (m * v).x >
/// 0.5; if (b)`).
fn is_product_read(m: &Module<'_>, uses: &[u16], chain: &[Chain], v: ValueId) -> bool {
    matches!(chain.get(v.0 as usize), Some(Chain::GraftRead(_)))
        && (0..chain.len()).any(|k| {
            let mut found = false;
            if chain[k] == Chain::Graft(v.0) {
                m.instrs[k].for_each_src(|x| found |= is_product(uses, chain, x.val));
            }
            found
        })
}

/// A list of at most 16 values.
struct Order {
    rows: [u32; 16],
    n: usize,
}

impl Order {
    fn push(&mut self, v: u32) -> Result<(), PassError> {
        *self.rows.get_mut(self.n).ok_or(shape("more than 16 matrix products in one statement"))? = v;
        self.n += 1;
        Ok(())
    }
}

/// The matrix products under the value `v` of a condition's `tree`, in the
/// order the flattening visitor meets them (ir_rvalue_visitor.cpp): an
/// operation's operands when it leaves the operation, but one read
/// through a swizzle (`(m * v).x`) when it leaves that swizzle, a node of
/// its own.
#[allow(clippy::too_many_arguments)]
fn cond_products(
    m: &Module<'_>,
    uses: &[u16],
    chain: &[Chain],
    v: ValueId,
    tree: &[ValueId],
    call: &dyn Fn(ValueId) -> bool,
    order: &mut Order,
    depth: u32,
) -> Result<(), PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("a condition nested deeper than 64"));
    }
    let Some(&Op::Alu(a, srcs)) = m.def(v) else { return Ok(()) };
    if !tree.contains(&v) || call(v) {
        return Ok(());
    }
    let srcs = &srcs[..a.arity()];
    let swizzled = |x: &Src| {
        let n = usize::from(width(m, x.val));
        usize::from(width(m, v)) < n || x.swizzle[..n].iter().enumerate().any(|(c, &s)| usize::from(s) != c)
    };
    for x in srcs {
        if !is_product(uses, chain, x.val) {
            cond_products(m, uses, chain, x.val, tree, call, order, depth + 1)?;
        } else if swizzled(x) {
            order.push(x.val.0)?;
        }
    }
    for x in srcs {
        if is_product(uses, chain, x.val) && !swizzled(x) {
            order.push(x.val.0)?;
        }
    }
    Ok(())
}

/// lower_jumps.cpp's `jump_strength` (:64-133), in its order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
enum Strength {
    #[default]
    None,
    /// No path falls out but through clearing the execute flag.
    ClearsFlag,
    Continue,
    Break,
    /// `strength_return`: control leaves the function.
    Return,
}

/// lower_jumps.cpp's `block_record` (:135-158).
#[derive(Clone, Copy, Default, Debug)]
struct Rec {
    min: Strength,
    may_clear: bool,
}

/// `do_lower_jumps` (the module doc) of the body: the lists with what it
/// removes, moves, lowers and guards.
pub(super) fn lower_jumps<'a>(tree: &'a [L<'a>], arena: &Arena<'a>) -> Result<&'a [L<'a>], PassError> {
    let mut flag = false;
    let body = lower_list(tree, arena, &mut flag, 0)?.0;
    /* a void function's return at its end goes (`visit(ir_function_
     * signature)`, :795-805): a constant `if` that returns, taken */
    let body = match body.split_last() {
        Some((L::Return(_), rest)) => rest,
        _ => body,
    };
    /* nir_lower_returns of main, as of a callee */
    if has_return(body) {
        lower_returns(body, arena)
    } else {
        Ok(body)
    }
}

/// The jump that ends `list`, a `break` or `continue` (`get_jump_strength`,
/// :287-297).
fn tail_jump(list: &[L<'_>]) -> Option<Strength> {
    match list.last() {
        Some(L::Break) => Some(Strength::Break),
        Some(L::Continue) => Some(Strength::Continue),
        _ => None,
    }
}

/// `visit_block` (:340-358) of `list`; `flag`: the innermost loop's
/// execute flag is used (`get_execute_flag`, :176-189).
fn lower_list<'a>(
    list: &'a [L<'a>],
    arena: &Arena<'a>,
    flag: &mut bool,
    depth: u32,
) -> Result<(&'a [L<'a>], Rec), PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    let mut out = Rw::new(list);
    let mut rec = Rec::default();
    let mut rest: &'a [L<'a>] = list;
    while let Some((&l, tail)) = rest.split_first() {
        rest = tail;
        match l {
            L::Instr(_) | L::Run { .. } | L::Select { .. } | L::SetFlag(_) | L::RetSet | L::JumpFlag => {
                out.push(arena, l)?
            }
            /* the callee: do_lower_jumps of a function of its own
             * (`visit(ir_function_signature)`, :779-814), outside any
             * loop */
            L::Call { body, list } => {
                let mut own = false;
                let (b, _) = lower_list(list, arena, &mut own, depth + 1)?;
                if own {
                    return Err(shape("a call's body with an execute flag outside its loops"));
                }
                /* nir_lower_returns of the callee before its inlining */
                let b = if has_return(b) { lower_returns(b, arena)? } else { b };
                out.push(arena, L::Call { body, list: b })?;
            }
            /* visit(ir_return) (:281-298): what follows is dead; no
             * lowering of a return here (`get_jump_strength`, :287-297,
             * has none), nir_lower_returns takes it */
            L::Return(_) => {
                out.push(arena, l)?;
                rec.min = Strength::Return;
                break;
            }
            /* visit(ir_loop_jump) (:260-279): what follows is dead */
            L::Break | L::Continue => {
                out.push(arena, l)?;
                rec.min = if matches!(l, L::Break) { Strength::Break } else { Strength::Continue };
                break;
            }
            /* visit(ir_loop) (:742-776), a fresh execute flag; its
             * continue instructions hold no jump */
            L::Loop { body, cont, do_while, .. } => {
                let mut own = false;
                let (mut b, _) = lower_list(body, arena, &mut own, depth + 1)?;
                if matches!(b.last(), Some(L::Continue)) {
                    b = &b[..b.len() - 1];
                }
                if own {
                    /* `execute_flag = true` at the head of the body */
                    let mut x = AVec::new();
                    x.push(arena, L::SetFlag(true)).map_err(oom)?;
                    x.extend_from_slice(arena, b).map_err(oom)?;
                    b = x.into_fit(arena);
                }
                /* a body that ends in a callee's return (glsl_to_nir's
                 * nir_jump_return): nir_lower_continue_constructs' jump
                 * flag at its head, ahead of the execute flag's store, and
                 * no continue construct ([`L::JumpFlag`]) */
                let (b, c) = if matches!(b.last(), Some(L::Return(_))) {
                    (cons(arena, &[L::JumpFlag], b)?, &[][..])
                } else {
                    (b, *cont)
                };
                let (body, cont) = (arm_of(arena, body, b)?, arm_of(arena, cont, c)?);
                out.push(arena, L::Loop { body, cont, do_while, flag: own })?;
            }
            L::If { cond, then_, else_ } => {
                let (t0, r0) = lower_list(then_, arena, flag, depth + 1)?;
                let (e0, r1) = lower_list(else_, arena, flag, depth + 1)?;
                let (mut t, mut e) = (t0, e0);
                let mut b = [r0, r1];
                let mut after: Option<L<'a>> = None;
                /* the code after the if, once it is moved or guarded */
                let mut next: &'a [L<'a>] = rest;
                loop {
                    /* retry (:402) */
                    let mut j = [tail_jump(t), tail_jump(e)];
                    loop {
                        let s = [j[0].map_or(Strength::None, |_| b[0].min), j[1].map_or(Strength::None, |_| b[1].min)];
                        /* both branches end in the same jump: one after the
                         * if (:433-460) */
                        if s[0] == s[1] && matches!(s[0], Strength::Continue | Strength::Break) {
                            t = &t[..t.len() - 1];
                            e = &e[..e.len() - 1];
                            after = Some(if s[0] == Strength::Break { L::Break } else { L::Continue });
                            j = [None, None];
                            b[0].min = Strength::None;
                            b[1].min = Strength::None;
                            break;
                        }
                        /* lower a continue: the execute flag cleared
                         * (:462-512) */
                        let low = [j[0] == Some(Strength::Continue), j[1] == Some(Strength::Continue)];
                        let k = match low {
                            [true, true] => usize::from(s[1] > s[0]),
                            [true, false] => 0,
                            [false, true] => 1,
                            [false, false] => break,
                        };
                        let branch = if k == 0 { &mut t } else { &mut e };
                        let mut x = AVec::new();
                        x.extend_from_slice(arena, &branch[..branch.len() - 1]).map_err(oom)?;
                        x.push(arena, L::SetFlag(false)).map_err(oom)?;
                        *branch = x.into_fit(arena);
                        j[k] = None;
                        b[k].min = Strength::ClearsFlag;
                        b[k].may_clear = true;
                        *flag = true;
                    }
                    /* move a jump out (:515-540): the other branch does not
                     * fall out */
                    if after.is_none() {
                        if j[0].is_some() && b[1].min >= Strength::Continue {
                            after = t.last().copied();
                            t = &t[..t.len() - 1];
                            b[0].min = Strength::None;
                        } else if j[1].is_some() && b[0].min >= Strength::Continue {
                            after = e.last().copied();
                            e = &e[..e.len() - 1];
                            b[1].min = Strength::None;
                        }
                        if let Some(a) = after {
                            let mut x = AVec::new();
                            x.push(arena, a).map_err(oom)?;
                            x.extend_from_slice(arena, next).map_err(oom)?;
                            next = x.into_fit(arena);
                            after = None;
                        }
                    } else if let Some(a) = after.take() {
                        let mut x = AVec::new();
                        x.push(arena, a).map_err(oom)?;
                        x.extend_from_slice(arena, next).map_err(oom)?;
                        next = x.into_fit(arena);
                    }
                    rec.min = b[0].min.min(b[1].min);
                    rec.may_clear = rec.may_clear || b[0].may_clear || b[1].may_clear;
                    if rec.min != Strength::None {
                        /* nothing after the if runs (:550-553) */
                        next = &[];
                        break;
                    }
                    if !rec.may_clear || next.is_empty() {
                        break;
                    }
                    /* the code after the if runs only while the flag is
                     * set: into the branch that never clears it
                     * (:562-595), else under `if (execute_flag)`
                     * (:596-637) */
                    let into = if b[0].min != Strength::None && !b[1].may_clear {
                        Some(1)
                    } else if b[1].min != Strength::None && !b[0].may_clear {
                        Some(0)
                    } else {
                        None
                    };
                    match into {
                        Some(k) => {
                            let (moved, r) = lower_list(next, arena, flag, depth + 1)?;
                            let branch = if k == 0 { &mut t } else { &mut e };
                            let mut x = AVec::new();
                            x.extend_from_slice(arena, branch).map_err(oom)?;
                            x.extend_from_slice(arena, moved).map_err(oom)?;
                            *branch = x.into_fit(arena);
                            b[k] = r;
                            next = &[];
                            continue;
                        }
                        None => {
                            /* the guards already there are unwrapped
                             * (:604-622) */
                            let mut x = AVec::new();
                            for n in next {
                                match *n {
                                    L::If { cond: &Cond::Flag, then_, else_: &&[] } => {
                                        x.extend_from_slice(arena, then_).map_err(oom)?
                                    }
                                    _ => x.push(arena, *n).map_err(oom)?,
                                }
                            }
                            let guard = L::If {
                                cond: one(arena, Cond::Flag)?,
                                then_: arm(arena, x.into_fit(arena))?,
                                else_: EMPTY,
                            };
                            next = arena.alloc_copy(&[guard]).map_err(oom)?;
                            break;
                        }
                    }
                }
                let (then_, else_) = (arm_of(arena, then_, t)?, arm_of(arena, else_, e)?);
                out.push(arena, L::If { cond, then_, else_ })?;
                rest = next;
                if rec.min != Strength::None {
                    break;
                }
            }
        }
    }
    Ok((out.finish(arena), rec))
}

/// The `if` conditions are read by the `if` too (`count_uses` counts the
/// instructions' sources).
pub(super) fn count_cond_uses(m: &Module<'_>, k: &[K], uses: &mut [u16]) -> Result<(), PassError> {
    for node in m.nodes {
        if let Node::If { cond, then_, else_ } = *node {
            /* an `if` GLSL removes ([`folded_cond`], [`removed_if`])
             * reads nothing */
            if folded_cond(k, cond)?.is_some() || removed_if(m, k, then_, else_, 0)? {
                continue;
            }
            if let Some(u) = uses.get_mut(cond.val.0 as usize) {
                *u = u.saturating_add(1);
            }
        }
    }
    Ok(())
}

/// The nodes make no GLSL instruction: values alone, which ast_to_hir
/// makes no instruction of (an expression statement), and `if`s that
/// do_if_simplification removes ([`removed_if`]). A store, even one dead
/// code removes later, is an instruction (do_if_simplification runs
/// first, glsl_parser_extras.cpp:2597-2600).
pub(super) fn empty_branch(m: &Module<'_>, k: &[K], nodes: &[Node], depth: u32) -> Result<bool, PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    for node in nodes {
        let empty = match *node {
            Node::Instr(id) => {
                !matches!(m.def(ValueId(id.0)), Some(Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Discard))
            }
            Node::If { cond, then_, else_ } => match folded_cond(k, cond)? {
                Some(true) => empty_branch(m, k, m.nodes_of(then_), depth + 1)?,
                Some(false) => empty_branch(m, k, m.nodes_of(else_), depth + 1)?,
                None => removed_if(m, k, then_, else_, depth + 1)?,
            },
            _ => false,
        };
        if !empty {
            return Ok(false);
        }
    }
    Ok(true)
}

/// An `if` (not of a constant condition) whose two branches are empty
/// ([`empty_branch`]): do_if_simplification removes it with its
/// condition (opt_if_simplification.cpp:75-80).
pub(super) fn removed_if(
    m: &Module<'_>,
    k: &[K],
    then_: crate::shaderc::online::ir::Range,
    else_: crate::shaderc::online::ir::Range,
    depth: u32,
) -> Result<bool, PassError> {
    Ok(empty_branch(m, k, m.nodes_of(then_), depth)? && empty_branch(m, k, m.nodes_of(else_), depth)?)
}

/// The branch an `if` of condition `cond` takes when its condition is a
/// constant expression: `do_if_simplification` replaces such an `if` by
/// that branch, its condition evaluated with `constant_expression_value`
/// (opt_if_simplification.cpp:87-101), which folds a tree of constants and
/// `const` variables' reads the IR keeps as operations ([`K`]). None for
/// another condition.
pub(super) fn folded_cond(k: &[K], cond: Src) -> Result<Option<bool>, PassError> {
    match k.get(cond.val.0 as usize).copied().unwrap_or(K::No) {
        K::No => Ok(None),
        K::Yes(b) => Ok(Some(b[usize::from(cond.swizzle[0] & 3)] != 0)),
        K::Refused(what) => Err(shape(what)),
    }
}

/// The increments and decrements (`Origin::IncDec`): each must be a
/// statement, its sum stored back to the local it read; the negation of
/// the one of a decrement is the subtraction's, not made.
pub(super) fn steps_by_one(m: &Module<'_>, uses: &[u16], absorbed: &mut [bool]) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        let v = ValueId(i as u32);
        /* a value GLSL drops (statements.rs `dropped`) */
        if uses.get(i) == Some(&0) {
            continue;
        }
        if m.origin_of(v) != Some(Origin::IncDec) {
            continue;
        }
        let as_value =
            shape("an increment or decrement read as a value (GLSL's _post_incdec_tmp or assignment_tmp; not built)");
        let Op::Alu(AluOp::Fadd | AluOp::Iadd, s) = *op else { return Err(as_value) };
        let stored = m.instrs.iter().find_map(|o| match *o {
            Op::StoreLocal { local, index: None, src, .. } if src.val == v => Some(local),
            _ => None,
        });
        let read = match m.def(s[0].val) {
            Some(&Op::LoadLocal { local, index: None, .. }) => Some(local),
            _ => None,
        };
        if uses.get(i) != Some(&1) || stored.is_none() || stored != read || uses.get(s[0].val.0 as usize) != Some(&1) {
            return Err(as_value);
        }
        if let Some(&Op::Alu(AluOp::Fneg | AluOp::Ineg, _)) = m.def(s[1].val) {
            /* `--m` of a whole matrix negates its one once for all
             * columns (glsl_ir.rs `operators`) */
            let n = uses.get(s[1].val.0 as usize).copied();
            if n != Some(1) && n != Some(super::glsl_ir::step_readers(m, s[1].val)) {
                return Err(shape("a decrement whose negated one is shared"));
            }
            absorbed[s[1].val.0 as usize] = true;
        }
    }
    Ok(())
}

/// The constant `v` is a vector of the source: a reader reads a lane past
/// its first, and it is no literal (a literal is one value, never
/// negative: `-k` is a negation). A constructor of constants is a vector
/// `ir_constant`, which glsl_to_nir reads whole, swizzled to the lane
/// (`vec2(-0.0).x`), where the front end's IR reads the lane alone. The
/// front end makes one constant of equal values, so a constant of one
/// value that is not negative can be a literal too (`vec4(0.0)` and `x !=
/// 0.0`): not known, left as the IR has it.
pub(super) fn vector_constant(m: &Module<'_>, v: ValueId) -> bool {
    match super::int_bool::konst(m, v) {
        Some((BaseType::Float, _, b)) if b.iter().all(|&x| x == b[0]) && b[0] >> 31 & 1 == 0 => return false,
        Some((BaseType::Int | BaseType::Bool, _, b)) if b.iter().all(|&x| x == b[0]) => return false,
        _ => {}
    }
    let far = |s: Src, mask: u8| s.val == v && (0..4).any(|c| mask >> c & 1 != 0 && s.swizzle[c] > 0);
    m.instrs.iter().enumerate().any(|(i, op)| match *op {
        Op::Alu(a, srcs) => {
            let w = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                AluOp::Fdot4 => 4,
                _ => width(m, ValueId(i as u32)).clamp(1, 4),
            };
            srcs[..a.arity()].iter().any(|&s| far(s, (1u8 << w) - 1))
        }
        Op::StoreLocal { src, write_mask, .. } => far(src, write_mask),
        Op::StoreOutput { slot, src } => {
            let w = m.outputs.iter().find(|d| d.slot() == slot).map_or(4, |d| d.components.clamp(1, 4));
            far(src, (1u8 << w) - 1)
        }
        _ => false,
    })
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// glsl_to_nir's walk of the control flow ([`structure`], [`lower_jumps`]).
    pub(super) fn walk(&mut self, list: &[L<'a>]) -> Result<(), PassError> {
        /* a loop's `execute_flag = true` heads its body, ahead of the
         * declarations (lower_jumps.cpp:182-185 pushes it to the head after
         * ast_to_hir declared them there) */
        let list = match list.split_first() {
            Some((&L::SetFlag(true), rest)) => {
                self.set_flag(true)?;
                rest
            }
            _ => list,
        };
        /* the list's declarations, at its head (ast_to_hir.cpp:6090-6096) */
        for i in list.iter().flat_map(L::values) {
            let (Some(Origin::Init { .. }), Some(&Op::StoreLocal { local, .. })) =
                (self.m.origin_of(ValueId(i)), self.m.def(ValueId(i)))
            else {
                /* a matrix local's (mat_ctor.rs) */
                if let Some(x) = super::mat_ctor::declaration(self.m, i as usize) {
                    if self.inits.iter().any(|e| e.0 as usize == x.base) {
                        self.decls
                            .push(self.arena, (x.base as u32, self.block, self.last_store, self.region))
                            .map_err(oom)?;
                    }
                }
                continue;
            };
            if self.inits.iter().any(|x| x.0 == local.0) {
                self.decls.push(self.arena, (local.0, self.block, self.last_store, self.region)).map_err(oom)?;
            }
        }
        for l in list {
            match *l {
                L::Instr(_) | L::Run { .. } => {
                    for i in l.values() {
                        /* an assignment starts after the one before it
                         * ([`Tx::statement_start`]) */
                        self.piece_before(i);
                        let (before, block) = (self.last_store, self.block);
                        self.instr(ValueId(i))?;
                        if self.last_store != before && self.block == block {
                            let at = self.made_since(before);
                            self.stmts.push(self.arena, (i, block, at)).map_err(oom)?;
                        }
                        self.piece_after(i)?;
                    }
                }
                /* visit(ir_if) (glsl_to_nir.cpp:801-808) */
                L::If { cond, then_, else_ } => {
                    self.conds_deferred(cond)?;
                    let c = self.cond(cond)?;
                    let nif = self.b.push_if(c)?;
                    self.enter();
                    self.walk(then_)?;
                    self.b.push_else(nif);
                    self.enter();
                    self.walk(else_)?;
                    self.b.pop_if(nif);
                    self.enter();
                }
                /* visit(ir_loop) (:790-799): the continue instructions
                 * follow the body, where nir_lower_continue_constructs puts
                 * them (nir_lower_continue_constructs.c:280-290) */
                L::Loop { body, cont, do_while, flag } => {
                    let lp = self.b.push_loop()?;
                    if let CfKind::Loop { do_while: d, .. } = &mut self.b.sh.cf_mut(lp).kind {
                        *d = do_while;
                    }
                    self.enter();
                    if flag {
                        /* an `ir_var_temporary` bool, no precision */
                        let var = self.temp("execute_flag", 1, 0)?;
                        self.b.sh.var_mut(var).ty.base = BaseType::Bool;
                        self.flags.push(self.arena, var).map_err(oom)?;
                    }
                    let body = match body.split_first() {
                        Some((L::JumpFlag, rest)) => {
                            self.b.load_const(1, &[0])?;
                            rest
                        }
                        _ => *body,
                    };
                    self.walk(body)?;
                    /* a body that ends in a jump: the continue construct
                     * nir_lower_continue_constructs deletes (loop_jumps.rs) */
                    self.continue_construct(lp)?;
                    self.walk(cont)?;
                    if flag {
                        self.flags.pop();
                    }
                    self.b.pop_loop(lp);
                    self.enter();
                }
                /* visit(ir_loop_jump) (:846-866) */
                L::Break => self.b.jump(JumpKind::Break)?,
                L::Continue => return Err(shape("a continue do_lower_jumps leaves (not built)")),
                L::SetFlag(b) => self.set_flag(b)?,
                L::RetSet => self.return_flag(true)?,
                L::JumpFlag => return Err(shape("a jump flag away from its loop's head")),
                L::Return(_) => return Err(shape("a return nir_lower_returns leaves (not built)")),
                L::Select { v, sel, then_, else_ } => self.select_if(v, *sel, then_, else_)?,
                L::Call { body, list } => self.call_body(body, list)?,
            }
        }
        Ok(())
    }

    /// `execute_flag = b` (lower_jumps.cpp:176-189, :597-603): GLSL's
    /// constant, a `const_temp`.
    fn set_flag(&mut self, b: bool) -> Result<(), PassError> {
        let Some(&var) = self.flags.as_slice().last() else { return Err(shape("an execute flag outside a loop")) };
        let deref = self.lhs(var)?;
        let k = self.const_temp(BaseType::Bool, &[u64::from(b)])?;
        let d = self.b.deref_var(k)?;
        let value = self.load_deref(d, 1)?;
        self.store_deref(deref, value, 1, 1)?;
        self.end_statement()
    }

    /// The values of an `if`'s condition made at the `if` ([`defer_conds`]).
    fn conds_deferred(&mut self, cond: &Cond<'a>) -> Result<(), PassError> {
        let mut roots = [u32::MAX; 8];
        let mut n = 0;
        cond_roots(cond, &mut roots, &mut n);
        let at = cond_holder(&roots[..n]);
        if let Some(at) = at {
            self.held_products(at)?;
        }
        for k in 0..self.chain.len() {
            match self.chain[k] {
                Chain::Root(_) if at.is_some_and(|at| self.holder.get(k).is_some_and(|h| h.0 == at.0)) => {
                    self.read_temporary(k, self.flat(k))?;
                }
                Chain::DeferGraft { graft, store } if at.is_some_and(|at| at.0 == store) => {
                    self.chain[k] = Chain::GraftRead(graft.get());
                    self.instr(ValueId(k as u32))?;
                }
                Chain::Defer(x) if roots[..n].contains(&x) => {
                    self.chain[k] = Chain::No;
                    self.instr(ValueId(k as u32))?;
                }
                Chain::Kept { store } if roots[..n].contains(&store) => {
                    self.chain[k] = Chain::No;
                    self.read_temporary(k, self.flat(k))?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// A select's `if` ([`select`]): the temporary (an
    /// `ir_var_temporary`, no precision), the condition, then each branch's
    /// statements and the store of its operand.
    fn select_if(&mut self, v: u32, sel: Sel, then_: &[L<'a>], else_: &[L<'a>]) -> Result<(), PassError> {
        let m = self.m;
        if !matches!(self.chain[v as usize], Chain::No | Chain::Defer(_) | Chain::Graft(_)) {
            return Err(shape(
                "a ?:, && or || inside a built-in's argument, a matrix product or a constructor's constant (not built)",
            ));
        }
        /* `&&` and `||` are one bool; a `?:` has its operands' type,
         * recorded in the origin table (lower.rs) */
        let comps = match sel.picks {
            [Pick::Src(_), Pick::Src(_)] => match m.origin_of(ValueId(v)) {
                Some(Origin::Select { lanes }) => lanes,
                _ => return Err(shape("a ?: of no recorded width")),
            },
            _ => 1,
        };
        let comps = comps.clamp(1, 4);
        /* lower_precision's find_lowerable_rvalues (lower_precision.cpp
         * :585-605) gives a temporary the precision of what is assigned to
         * it: highp for an operand that is not a constant, mediump for a
         * lowerable one when nothing was assigned yet. A lone read of a
         * mediump variable (a uniform too) is lowerable (:345-355), as
         * for statements.rs `assignment_tmp` */
        let mut precision = 0;
        for p in sel.picks {
            let Pick::Src(x) = p else { continue };
            if super::int_bool::is_konst(m, x.val) {
                continue;
            }
            precision = match self.lowerable_rvalue(x.val) || super::statements::mediump_var(m, x.val) {
                true if precision == 0 => 2,
                true => precision,
                false => 1,
            };
        }
        let var = self.temp(sel.name, comps, precision)?;
        let base = super::int_bool::base_of(m, ValueId(v));
        /* a mediump float temporary is stored at 16 bits
         * (lower_variables_visitor::visit(ir_variable),
         * lower_precision.cpp:1018-1060) */
        self.b.sh.var_mut(var).ty.base =
            if base == BaseType::Float && precision == 2 { BaseType::Float16 } else { base };
        self.selected.push(self.arena, (v, var)).map_err(oom)?;
        self.conds_deferred(&Cond::Ir(sel.cond))?;
        let c = self.cond(&Cond::Ir(sel.cond))?;
        let nif = self.b.push_if(c)?;
        self.enter();
        self.walk(then_)?;
        self.pick(var, comps, sel.picks[0])?;
        self.b.push_else(nif);
        self.enter();
        self.walk(else_)?;
        self.pick(var, comps, sel.picks[1])?;
        self.b.pop_if(nif);
        self.enter();
        Ok(())
    }

    /// A select's assignment of one operand to its temporary.
    fn pick(&mut self, var: VarId, comps: u8, p: Pick) -> Result<(), PassError> {
        match p {
            Pick::Src(s) => {
                let key = ValueId(pick_id(s.val.0));
                self.held_products(key)?;
                self.deferred(key)?;
                self.store(var, comps, s, (1 << comps) - 1, false)
            }
            /* `ir_constant(true)` or `(false)` */
            Pick::Bool(b) => {
                let deref = self.lhs(var)?;
                let k = self.const_temp(BaseType::Bool, &[u64::from(b)])?;
                let d = self.b.deref_var(k)?;
                let value = self.load_deref(d, 1)?;
                self.store_deref(deref, value, 1, 1)?;
                self.end_statement()
            }
        }
    }

    /// The value of a select: its temporary's read. None for another
    /// value.
    pub(super) fn select_read(&mut self, v: ValueId) -> Result<Option<DefId>, PassError> {
        let Some(&(_, var)) = self.selected.as_slice().iter().find(|x| x.0 == v.0) else {
            return Ok(None);
        };
        let comps = self.b.sh.var(var).ty.vec;
        let mark = self.mark(self.b.cursor);
        let d = self.b.deref_var(var)?;
        let out = self.load_deref(d, comps)?;
        self.first[v.0 as usize] = self.made_since(mark);
        Ok(Some(out))
    }

    /// A new block starts at the builder's place (the start of a branch, a
    /// loop's body, or what follows either): the next assignment starts
    /// there.
    pub(super) fn enter(&mut self) {
        if let Cursor::BeforeBlock(b) | Cursor::AfterBlock(b) = self.b.cursor {
            self.block = b;
        }
        self.last_store = InstrId::NONE;
    }

    /// The condition's def, evaluated where glsl_to_nir evaluates it, right
    /// before `nir_push_if`: its operations after the IR's own values.
    fn cond(&mut self, c: &Cond<'a>) -> Result<DefId, PassError> {
        match *c {
            Cond::Ir(s) => {
                let a = self.src(s, 1)?;
                if a.swizzle[0] == 0 && self.b.sh.def(a.def).comps == 1 {
                    Ok(a.def)
                } else {
                    self.swizzle(a, 1)
                }
            }
            /* `logic_not` right after its operand's tree, as glsl_to_nir
             * visits it: ahead of an `&&`'s other operand, whose values
             * the IR made already (`if (a) {} else if (b)`, flattened to
             * `!a && b`) */
            Cond::Not(x) => {
                let d = self.cond(x)?;
                let at = Cursor::AfterInstr(self.b.sh.def_instr(d));
                Ok(self.at(at, |t| t.logic(NirOp::Inot, &[AluSrc::from(d)]))?.0)
            }
            Cond::And(x, y) => {
                let a = self.cond(x)?;
                let b = self.cond(y)?;
                self.logic(NirOp::Iand, &[AluSrc::from(a), AluSrc::from(b)])
            }
            Cond::Flag => {
                let Some(&var) = self.flags.as_slice().last() else {
                    return Err(shape("an execute flag outside a loop"));
                };
                let d = self.b.deref_var(var)?;
                self.load_deref(d, 1)
            }
            /* `nir_load_var(b, state->return_flag)` (nir_lower_returns.c:57) */
            Cond::Return => {
                let Some(&var) = self.ret_flags.as_slice().last() else {
                    return Err(shape("a return flag outside a call's body"));
                };
                let d = self.b.deref_var(var)?;
                self.load_deref(d, 1)
            }
        }
    }

    fn logic(&mut self, op: NirOp, srcs: &[AluSrc]) -> Result<DefId, PassError> {
        self.b.fp_math_ctrl = 0;
        let out = self.b.alu_comps(op, 1, srcs);
        self.b.fp_math_ctrl = fp::FAST_MATH;
        Ok(out?)
    }

    /// `discard`: `nir_discard` (glsl_to_nir.cpp:811-823), `demote` on
    /// panfrost (nir_builder.h:2367-2373), a statement of its own.
    pub(super) fn discard(&mut self) -> Result<(), PassError> {
        let at = self.statement_start();
        let ((), d) = self.at(at, |t| {
            t.b.intrinsic(NirIntrinsic::Demote, 0, 0, &[], &[])?;
            Ok(())
        })?;
        self.last_store = d;
        Ok(())
    }
}
