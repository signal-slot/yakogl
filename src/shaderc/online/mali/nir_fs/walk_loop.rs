// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The walk of a loop: unrolled, kept or rotated.

use super::*;

/// Whether IR local `l` is one element of a local array the front end
/// split into one local per element (locals of one name and type).
pub(super) fn array_element_locals<'a>(m: &'a Module<'_>) -> impl Fn(ir::LocalId) -> bool + 'a {
    move |l| {
        m.locals.get(l.0 as usize).is_some_and(|d| {
            !d.name.is_empty() && m.locals.iter().filter(|e| e.name == d.name && e.ty == d.ty).count() > 1
        })
    }
}

/// Run `nodes` stores local `l` from a value that reads an element of a
/// split local array (`arrays`, [`array_element_locals`]).
pub(super) fn stores_from_array(
    m: &Module<'_>,
    nodes: &[Node],
    l: usize,
    arrays: &impl Fn(ir::LocalId) -> bool,
) -> bool {
    nodes.iter().any(|n| match *n {
        Node::Instr(id) => matches!(m.instr(id), Some(&ir::Op::StoreLocal { local, src, .. })
            if local.0 as usize == l && reads_array(m, src.val, arrays, 0)),
        Node::If { then_, else_, .. } => {
            stores_from_array(m, m.nodes_of(then_), l, arrays) || stores_from_array(m, m.nodes_of(else_), l, arrays)
        }
        _ => false,
    })
}

/// Value `v` reads an element of a split local array, itself or through
/// its operands.
pub(super) fn reads_array(m: &Module<'_>, v: ir::ValueId, arrays: &impl Fn(ir::LocalId) -> bool, depth: u32) -> bool {
    if depth > 64 {
        return true;
    }
    match m.def(v) {
        Some(&ir::Op::LoadLocal { local, .. }) => arrays(local),
        /* a uniform array's element ([`uniform_read_by_counter`]): the pass
         * past its end reads past the array, Mesa's undefined read */
        Some(ir::Op::LoadUniformIdx { .. }) => true,
        Some(&ir::Op::Alu(op, s)) => {
            s[..op.arity()].iter().any(|x| x.val != v && reads_array(m, x.val, arrays, depth + 1))
        }
        _ => false,
    }
}

/// Run `nodes` holds a texture look-up, itself or in a nested region: the
/// `if` around it keeps its blocks ([`walk_if`]).
pub(super) fn holds_look_up(m: &Module<'_>, nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match *n {
        Node::Instr(id) => matches!(m.instr(id), Some(ir::Op::Tex { .. })),
        Node::If { then_, else_, .. } => holds_look_up(m, m.nodes_of(then_)) || holds_look_up(m, m.nodes_of(else_)),
        Node::Loop { body, .. } => holds_look_up(m, m.nodes_of(body)),
        Node::Break | Node::Continue | Node::Return => false,
    })
}

/// Run `nodes` ends in a `break`, only instructions after it (the front
/// end's `for` step, dead behind the jump).
pub(super) fn ends_in_break(nodes: &[Node]) -> bool {
    nodes.iter().rev().find(|n| !matches!(n, Node::Instr(_))) == Some(&Node::Break)
}

/// Run `nodes` holds a jump or a loop, itself or in a nested `if`.
pub(super) fn jumps_in(m: &Module<'_>, nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match *n {
        Node::Instr(_) => false,
        Node::If { then_, else_, .. } => jumps_in(m, m.nodes_of(then_)) || jumps_in(m, m.nodes_of(else_)),
        Node::Loop { .. } | Node::Break | Node::Continue | Node::Return => true,
    })
}

/// Run `nodes` holds a `continue` of its own loop (one in a nested loop is
/// that loop's).
pub(super) fn holds_continue(m: &Module<'_>, nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match *n {
        Node::Continue => true,
        Node::If { then_, else_, .. } => holds_continue(m, m.nodes_of(then_)) || holds_continue(m, m.nodes_of(else_)),
        _ => false,
    })
}

/// The bound `C` of a loop whose body `nodes` begins with its test on a
/// float counter, `if (i < C) {} else break;` (`Lower::break_unless`), and
/// whose next control-flow node is the guard `if (i >= x) break;` at IR
/// value `at`, nothing but instructions between them. NIR inverts the
/// test (`opt_if_simplification`, nir_opt_if.c:741-782; `inot(flt(i, C))`
/// is `fge(i, C)`), `opt_loop_merge_terminators` makes the two one
/// terminator of `ior(fge(i, x), fge(i, C))` (nir_opt_loop.c:554-602,
/// 648-712: the second `if`'s condition first) and nir_opt_algebraic.py:
/// 1152 makes that `fge(i, fmin(x, C))`, the one condition each unrolled
/// pass tests (`complex_unroll_single_terminator`,
/// nir_opt_loop_unroll.c:466-527, its last clone's `if` the test past the
/// bound, whose sides the lcssa copies make equal). Measured:
/// cflow_71_deadloop's `%6 = fmin %4, %5 (8.000000)` and the compares of
/// the passes with it (docs/notes/mali-control-flow.md).
pub(super) fn merged_bound(m: &Module<'_>, nodes: &[Node], at: ir::ValueId) -> Option<u32> {
    let mut ctl = nodes.iter().filter(|n| !matches!(n, Node::Instr(_)));
    let (Some(&Node::If { cond: test, then_, else_ }), Some(&Node::If { cond: guard, then_: brk, else_: none })) =
        (ctl.next(), ctl.next())
    else {
        return None;
    };
    if then_.len != 0 || m.nodes_of(else_) != [Node::Break] || m.nodes_of(brk) != [Node::Break] || none.len != 0 {
        return None;
    }
    if guard.val != at {
        return None;
    }
    let counter = |s: ir::Src| match m.def(s.val) {
        Some(&ir::Op::LoadLocal { local, index: None, .. }) => Some(local),
        _ => None,
    };
    let (Some(&ir::Op::Alu(AluOp::Flt, [i, k, _])), Some(&ir::Op::Alu(AluOp::Fle, [_, j, _]))) =
        (m.def(test.val), m.def(guard.val))
    else {
        return None;
    };
    let Some(ir::Op::ConstF32(bits)) = m.def(k.val) else { return None };
    (counter(i).is_some() && counter(i) == counter(j)).then_some(bits[k.swizzle[0] as usize & 3])
}

/// A loop (`Node::Loop`; a mediump shader's too, whose passes must fold to
/// constants and selects: case 72's `for (int i = 0; i < 3; ..) r +=
/// 0.25`, the constant 0.75), unrolled as `nir_opt_loop_unroll`
/// unrolls one whose trip count a constant bound decides (`simple_unroll`,
/// nir_opt_loop_unroll.c:105, within [`MAX_UNROLL_ITERATIONS`] and
/// [`LOOP_UNROLL_LIMIT`]): the body walked pass after pass, its counter's
/// arithmetic folded as it goes ([`Fs::lane32`]) so its test is an `if` on
/// a constant whose side runs in place ([`walk_nodes`]), until a `break` is
/// taken. The nodes of every pass stand where the body's last instruction
/// does: one straight run in NIR's order, as the unrolled copies are. A
/// `break` behind a run-time condition is the loop's second terminator,
/// which `complex_unroll` takes with the counter's test as the limiting one
/// ([`walk_guard`]: gl_test's databreak, case 87). Guarded passes too large for
/// the peephole stay branches (femtovg's `filter_image`: `if (i >= sampleCount)
/// break;`, 24 guarded copies with two look-ups each). A loop that runs past
/// the bound or has two run-time `break`s has no reference ([`MaliError::LoopForm`]).
pub(super) fn walk_loop(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    body: ir::Range,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
) -> Result<(), MaliError> {
    let nodes = m.nodes_of(body);
    let last = nodes.iter().rev().find_map(|n| match *n {
        Node::Instr(id) => Some(id.0 as usize),
        _ => None,
    });
    let Some(last) = last else { return Err(MaliError::LoopForm) };
    let first = f.nir.n;
    f.loops += 1;
    let outer = f.guard;
    f.guard = u32::MAX;
    let r = walk_passes(f, m, Unroll { nodes, last, pass: 0, merged: false }, vals, locals, prec);
    f.guard = outer;
    f.loops -= 1;
    r?;
    if unroll_cost(f, first) > LOOP_UNROLL_LIMIT * MAX_UNROLL_ITERATIONS {
        return Err(MaliError::LoopForm);
    }
    /* a loop of one pass in a shader with a highp local's island
     * ([`Fs::hp_local`]; terrain fs 4d26's light loop, gm2_terrtex_5): its
     * nodes keep their instructions' places, as straight-line code's.
     * Mesa's order of the pass is GLSL's, the temporaries read once
     * grafted into the statements that read them ([`order_keys`]), which
     * a loop-free copy of the shader has too; several passes in that
     * order have no reference */
    let one_pass = (first..f.nir.n).all(|id| f.pass[id] <= 1);
    if f.hp_locals() && f.loops == 0 && one_pass {
        return Ok(());
    }
    for id in first..f.nir.n {
        f.origin[id] = last as u16;
    }
    Ok(())
}

/// The cost of the passes walked from node `first` on, as loop analysis
/// counts its body's (`instr_cost`, nir_loop_analyze.c:79-130) times the
/// trip count (nir_opt_loop_unroll.c:924-925): every node one, but a phi
/// (no ALU, intrinsic or look-up), a constant the passes folded (no node
/// here) and an `fmul` only `fadd`s read (`is_only_used_by_fadd`: fused
/// later). Femtovg's filter_image makes 1030 nodes in its 24 passes, more
/// than 26 * 32; this count is within it, and Mesa unrolls the loop
/// (fvg_filter_image.expect.json).
pub(super) fn unroll_cost(f: &Fs<'_>, first: usize) -> usize {
    let nodes = &f.nir.nodes[first..f.nir.n];
    let only_fadd = |id: usize| {
        nodes.iter().all(|u| {
            let reads = u.src.iter().any(|s| matches!(*s, Val::Lane(n, _) if n as usize == id));
            !reads || u.kind == Kind::Alu(Alu::Fadd)
        })
    };
    (first..f.nir.n)
        .filter(|&id| match f.nir.nodes[id].kind {
            Kind::Phi => false,
            Kind::Alu(Alu::Fmul) => !only_fadd(id),
            _ => true,
        })
        .count()
}

/// Whether Mesa keeps loop `body`: its test (`Lower::break_unless`, the
/// body's first control-flow node) is on a value the walk cannot fold at
/// the first pass (a varying, a uniform), so loop analysis finds no
/// limiting terminator (`nir_loop_analyze.c`) and `nir_opt_loop_unroll`
/// leaves it (nir_opt_loop_unroll.c:1112-1114). A loop whose test the
/// walk folds is unrolled ([`walk_loop`]), as is one with no test at its
/// head (a `do .. while`, whose terminator is the walk's to find).
pub(super) fn kept_loop(f: &Fs<'_>, m: &Module<'_>, body: ir::Range, locals: &[[Val; 4]; MAX_LOCALS]) -> bool {
    let nodes = m.nodes_of(body);
    /* a run-time bound on a counter that subscripts a local array: Mesa
     * unrolls it by the array's length ([`guessed_trips`]) */
    if guessed_trips(m, nodes).is_some() {
        return false;
    }
    /* a mediump shader's loop reading a local array by its counter under
     * a run-time bound: unrolled by the array's length, each pass behind
     * its test on the bound ([`read_trips`]) */
    if !f.prec.highp && read_trips(m, nodes).is_some() {
        return false;
    }
    /* a body that ends in a `break` and has no `continue` runs once:
     * `wrapper_unroll` (nir_opt_loop_unroll.c) drops the loop, its head
     * test an `if` around the one pass (deqp_loops_fs_uncond_break), as
     * does one that always returns ([`loop_return::always_returns`]) */
    if (ends_in_break(nodes) || super::loop_return::always_returns(m, nodes).is_some()) && !holds_continue(m, nodes) {
        return false;
    }
    let Some(head) = nodes.iter().find(|n| !matches!(n, Node::Instr(_))) else { return false };
    /* a mediump `do .. while` whose body opens with an inner loop, one or
     * several at the body's level with instructions alone around them, the
     * tail test `if (c) {} else break;` on a run-time value: kept, the
     * inner loops nested in it (deqp_cflow2_dw_tricky1: two kept
     * do-whiles, the outer tail test `BRANCHZ +1` then `BRANCHZ -16`;
     * deqp_loops2_fs_do_uni_nested_sequence: two inner do-whiles in
     * sequence, three kept loops; [`walk_kept_loop`]'s `nested`) */
    if let (false, Node::Loop { .. }, Some(&Node::If { cond: tc, then_: tt, else_: te })) =
        (f.prec.highp, *head, nodes.iter().rev().find(|n| !matches!(n, Node::Instr(_))))
    {
        if tt.len == 0 && m.nodes_of(te) == [Node::Break] {
            let k = nodes.len() - 1 - nodes.iter().rev().position(|n| !matches!(n, Node::Instr(_))).unwrap_or(0);
            let plain = nodes[..k].iter().all(|n| matches!(n, Node::Instr(_) | Node::Loop { .. }));
            return plain && !ir_folds(m, tc.val, locals, 0);
        }
    }
    let Node::If { cond, then_, else_ } = *head else { return false };
    /* a mediump `do .. while` whose body opens with a plain `if`: its
     * test `if (c) {} else break;` is the body's last control node and its
     * one terminator, at the bottom (deqp_loops_fs_dowhile_if's `do if (i <
     * 2) ..; while (++i < ui_three);`, kept; the `if` a `bcsel`) */
    let tail = nodes.iter().rev().find(|n| !matches!(n, Node::Instr(_)));
    if let (false, Some(&Node::If { cond: tc, then_: tt, else_: te })) = (f.prec.highp, tail) {
        let plain = |n: &Node| match *n {
            Node::Instr(_) => true,
            Node::If { then_, else_, .. } => !jumps_in(m, m.nodes_of(then_)) && !jumps_in(m, m.nodes_of(else_)),
            _ => false,
        };
        let opens_plain = !(then_.len == 0 && m.nodes_of(else_) == [Node::Break]) && plain(head);
        if opens_plain && tt.len == 0 && m.nodes_of(te) == [Node::Break] {
            let k = nodes.len() - 1 - nodes.iter().rev().position(|n| !matches!(n, Node::Instr(_))).unwrap_or(0);
            return nodes[..k].iter().all(plain) && !ir_folds(m, tc.val, locals, 0);
        }
        /* or `do { if (c1) continue; ..; } while (c2);`: the tail test the
         * one terminator loop analysis counts by, the rest of the body under
         * `!c1` ([`continue_before_tail`]; `c1` may fold on the first pass,
         * `i == 0` of mixed_break_continue, and Mesa keeps the loop still) */
        if continue_before_tail(m, nodes).is_some() {
            return !ir_folds(m, tc.val, locals, 0);
        }
        /* or `do { ..; if (c1) break; ..; } while (c2);`: the two exits one
         * terminator ([`break_before_tail`]) */
        if let Some((kb, _)) = break_before_tail(m, body) {
            let Node::If { cond: c1, .. } = nodes[kb] else { return false };
            return !ir_folds(m, tc.val, locals, 0) && !ir_folds(m, c1.val, locals, 0);
        }
    }
    /* or `for (;;) { ..; if (c) break; .. }`, that `if` its one control
     * node: its one terminator, which no constant decides
     * (deqp_loops_fs_inf_break: kept, the test on `i == ui_one`) */
    let lone = m.nodes_of(then_) == [Node::Break]
        && else_.len == 0
        && nodes.iter().filter(|n| !matches!(n, Node::Instr(_))).count() == 1;
    if !lone && (then_.len != 0 || m.nodes_of(else_) != [Node::Break]) {
        return false;
    }
    let _ = f;
    !ir_folds(m, cond.val, locals, 0)
}

/// A counted loop Mesa keeps, its head test the place this returns: one
/// whose test folds at the first pass ([`kept_loop`] unrolls those) but
/// whose trip count is past [`MAX_UNROLL_ITERATIONS`], so
/// `nir_opt_loop_unroll` leaves it (nir_opt_loop_unroll.c:1112-1150).
/// Mesa's words have its test at the bottom, on the stepped counter, a
/// do-while (deqp_loops_fs_101's `for (i = 0; i < 101; i++)`: `IADD_IMM`,
/// `ICMP_OR.s32.ge` with the bound 101 pushed, `BRANCHZ`, then the body's
/// `MKVEC`s on the back edge; deqp_loops3_fs_for_highp_40's 40 passes, its
/// `FMA`s before the test). Taken for a body of instructions and plain
/// `if`s after the test, and instructions alone before it.
pub(super) fn rotated_loop(
    f: &Fs<'_>,
    m: &Module<'_>,
    body: ir::Range,
    locals: &[[Val; 4]; MAX_LOCALS],
) -> Option<usize> {
    counted_past_limit(f, m, body, locals).and_then(|(k, peeled)| peeled.then_some(k))
}

/// A counted loop past [`MAX_UNROLL_ITERATIONS`] that Mesa does not peel
/// (`while (i++ < 101) res = res.yzwx;`): kept as written, its test at the
/// top as its uniform twin's (deqp_loops2_fs_wh_uni_unconditional_continue),
/// the cap's start the only other word.
pub(super) fn top_tested_loop(f: &Fs<'_>, m: &Module<'_>, body: ir::Range, locals: &[[Val; 4]; MAX_LOCALS]) -> bool {
    counted_past_limit(f, m, body, locals).is_some_and(|(_, peeled)| !peeled)
}

/// The test's place in a counted loop past [`MAX_UNROLL_ITERATIONS`] and
/// whether Mesa peels it into a do-while ([`rotated_loop`]).
fn counted_past_limit(
    f: &Fs<'_>,
    m: &Module<'_>,
    body: ir::Range,
    locals: &[[Val; 4]; MAX_LOCALS],
) -> Option<(usize, bool)> {
    let nodes = m.nodes_of(body);
    let k = nodes.iter().position(|n| !matches!(n, Node::Instr(_)))?;
    let Node::If { cond, then_, else_ } = nodes[k] else { return None };
    if then_.len != 0 || m.nodes_of(else_) != [Node::Break] || !ir_folds(m, cond.val, locals, 0) {
        return None;
    }
    let plain = |n: &Node| match *n {
        Node::Instr(_) => true,
        Node::If { then_, else_, .. } => !jumps_in(m, m.nodes_of(then_)) && !jumps_in(m, m.nodes_of(else_)),
        _ => false,
    };
    if !nodes[k + 1..].iter().all(plain) || f.kept.is_some() || f.loops > 0 {
        return None;
    }
    let init = |l: ir::LocalId, _float: bool| match locals.get(l.0 as usize).map(|v| v[0]) {
        Some(Val::Const(bits)) => Some(bits),
        _ => None,
    };
    let entries = crate::shaderc::online::loop_count::constant_loop_entries(m, body, &init)?;
    /* the passes are the entries but the last, whose test fails */
    if entries as usize - 1 <= MAX_UNROLL_ITERATIONS {
        return None;
    }
    /* Mesa peels the first test only where [`peels_initial_break`] says
     * so; a loop it leaves with its test at the top, or one whose steps
     * before the test store a local, is not this route's. A do-while's
     * test is the body's last node: no step follows it, `peels_initial_break`
     * has nothing to peel and says `Some(false)`, yet the rotation is the
     * identity (b7b649fcd refused those; the vertex walk guards the same case) */
    if k + 1 == nodes.len() {
        return Some((k, true));
    }
    peels_initial_break(m, &nodes[..k], &nodes[k + 1..]).map(|p| (k, p))
}

/// Whether Mesa's `opt_loop_peel_initial_break` (nir_opt_loop.c:413-490)
/// makes a do-while of a counted loop past [`MAX_UNROLL_ITERATIONS`], whose
/// first test folds: `pre` the loop's instructions before its head test,
/// `post` its nodes after it. `should_peel_initial_break` (:353-379) peels
/// when a header phi's value from the latch is a constant, or when the
/// block after the test holds work (`nir_block_contains_work`, nir.c:
/// 4013-4027: an instruction other than a `vec` or a `mov`, or more
/// control flow after that block). Here a local's load or store is a
/// `vec` or a `mov` (`nir_lower_vars_to_ssa`) and a constant only feeds
/// them; any other instruction is work.
///
/// Some(true): Mesa peels, and the walks' rotation is its do-while: the
/// body after the test first, then `pre` and the test on the stepped
/// counter (`for (i = 0; i < 101; i++)`, `pre` only the compare).
/// Some(false): Mesa keeps the test at the top of the loop
/// (`while (i++ < 101) res = res.yzwx;`: the body moves lanes only, so
/// `ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0` before the body and the exit
/// takes the header's values). None: Mesa peels, but `pre` stores a local;
/// it runs `pre` once before the loop (`do_work_1`), which the rotation
/// does not (it drops `pre`'s first pass, the body would run once more):
/// no reference.
pub(in super::super) fn peels_initial_break(m: &Module<'_>, pre: &[Node], post: &[Node]) -> Option<bool> {
    let op = |n: &Node| match *n {
        Node::Instr(id) => m.instr(id),
        _ => None,
    };
    let is_const =
        |v: ir::ValueId| matches!(m.def(v), Some(ir::Op::ConstF32(_) | ir::Op::ConstI32(_) | ir::Op::ConstBool(_)));
    let mut const_latch = false;
    let mut work = false;
    for n in pre.iter().chain(post) {
        if let Some(&ir::Op::StoreLocal { src, .. }) = op(n) {
            const_latch |= is_const(src.val);
        }
    }
    for n in post {
        work |= !matches!(
            op(n),
            Some(
                ir::Op::LoadLocal { index: None, .. }
                    | ir::Op::StoreLocal { index: None, .. }
                    | ir::Op::ConstF32(_)
                    | ir::Op::ConstI32(_)
                    | ir::Op::ConstBool(_)
            )
        );
    }
    if !const_latch && !work {
        return Some(false);
    }
    /* `pre` computes the test and nothing else: dropping its first pass
     * changes no value */
    let pure = pre.iter().all(|n| {
        matches!(
            op(n),
            Some(
                ir::Op::Alu(..)
                    | ir::Op::LoadLocal { .. }
                    | ir::Op::ConstF32(_)
                    | ir::Op::ConstI32(_)
                    | ir::Op::ConstBool(_)
            )
        )
    });
    pure.then_some(true)
}

/// IR value `v` folds to a constant from the constants and the locals'
/// constant lanes alone.
pub(in super::super) fn ir_folds(m: &Module<'_>, v: ir::ValueId, locals: &[[Val; 4]; MAX_LOCALS], depth: u32) -> bool {
    if depth > 32 {
        return false;
    }
    match m.def(v) {
        Some(ir::Op::ConstF32(_) | ir::Op::ConstI32(_) | ir::Op::ConstBool(_)) => true,
        Some(&ir::Op::LoadLocal { local, index: None, comps }) => {
            locals.get(local.0 as usize).is_some_and(|l| l[..comps as usize].iter().all(|x| matches!(x, Val::Const(_))))
        }
        Some(&ir::Op::Alu(a, s)) => s[..ir_arity(a)].iter().all(|x| ir_folds(m, x.val, locals, depth + 1)),
        _ => false,
    }
}

/// Lane `c` of local `l` is stored by an instruction of run `nodes` itself
/// before anything in the run reads the local: each pass sets it before
/// use, so no value of it is carried around a loop whose body is `nodes`.
pub(in super::super) fn declared_in(m: &Module<'_>, nodes: &[Node], l: usize, c: usize) -> bool {
    for n in nodes {
        match *n {
            Node::Instr(id) => match m.instr(id) {
                Some(&ir::Op::StoreLocal { local, index: None, write_mask, .. }) if local.0 as usize == l => {
                    if write_mask & (1 << c) != 0 {
                        return true;
                    }
                }
                Some(ir::Op::StoreLocal { local, .. } | ir::Op::LoadLocal { local, .. }) if local.0 as usize == l => {
                    return false
                }
                _ => {}
            },
            Node::If { then_, else_, .. } => {
                if refers_to(m, then_, l) || refers_to(m, else_, l) {
                    return false;
                }
            }
            Node::Loop { body, .. } => {
                if refers_to(m, body, l) {
                    return false;
                }
            }
            Node::Break | Node::Continue | Node::Return => return false,
        }
    }
    false
}

/// Region `r` loads or stores local `l`.
pub(super) fn refers_to(m: &Module<'_>, r: ir::Range, l: usize) -> bool {
    m.nodes_of(r).iter().any(|n| match *n {
        Node::Instr(id) => matches!(
            m.instr(id),
            Some(ir::Op::StoreLocal { local, .. } | ir::Op::LoadLocal { local, .. }) if local.0 as usize == l
        ),
        Node::If { then_, else_, .. } => refers_to(m, then_, l) || refers_to(m, else_, l),
        Node::Loop { body, .. } => refers_to(m, body, l),
        _ => false,
    })
}

/// Runs `a` and `b` are the same instructions (the front end's copies of
/// one `for` step): local loads and stores, constants and ALU operations,
/// equal but for the values each defines, which they read in the same
/// places.
pub(super) fn same_instrs(m: &Module<'_>, a: &[Node], b: &[Node]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let ids = |r: &[Node], k: usize| match r[k] {
        Node::Instr(id) => Some(id),
        _ => None,
    };
    /* a source: the same value outside the runs, or the values the two
     * runs define at one place */
    let same_src = |x: ir::Src, y: ir::Src| {
        let pos = |r: &[Node], v: ir::ValueId| (0..r.len()).find(|&k| ids(r, k).is_some_and(|id| id.0 == v.0));
        x.swizzle == y.swizzle
            && match (pos(a, x.val), pos(b, y.val)) {
                (Some(p), Some(q)) => p == q,
                (None, None) => x.val == y.val,
                _ => false,
            }
    };
    (0..a.len()).all(|k| {
        let (Some(x), Some(y)) = (ids(a, k), ids(b, k)) else { return false };
        match (m.instr(x), m.instr(y)) {
            (
                Some(&ir::Op::LoadLocal { local: p, index: None, comps: c }),
                Some(&ir::Op::LoadLocal { local: q, index: None, comps: d }),
            ) => p == q && c == d,
            (
                Some(&ir::Op::StoreLocal { local: p, index: None, src: s, write_mask: w }),
                Some(&ir::Op::StoreLocal { local: q, index: None, src: t, write_mask: v }),
            ) => p == q && w == v && same_src(s, t),
            (Some(ir::Op::ConstI32(p)), Some(ir::Op::ConstI32(q))) => p == q,
            (Some(ir::Op::ConstF32(p)), Some(ir::Op::ConstF32(q))) => p == q,
            /* a do-while tail's bound (`++i < ui_three`, [`same_tail`]) */
            (Some(ir::Op::LoadUniform { .. }), Some(ir::Op::LoadUniform { .. })) => m.instr(x) == m.instr(y),
            (Some(&ir::Op::Alu(p, s)), Some(&ir::Op::Alu(q, t))) => {
                p == q && (0..ir_arity(p)).all(|i| same_src(s[i], t[i]))
            }
            _ => false,
        }
    })
}

/// Runs `a` and `b` are the same do-while tail: instructions of the same
/// operations ([`same_instrs`]), then the front end's test `if (c) {} else
/// break;` (`Lower::break_unless`) on the value each run defines at one
/// place. The front end copies a do-while's tail before each `continue`
/// (6.3, `continue_in_a_do_while_runs_the_test`), as Mesa's ast_to_hir
/// does (`condition_to_hir` before the jump).
pub(super) fn same_tail(m: &Module<'_>, a: &[Node], b: &[Node]) -> bool {
    let (
        Some((&Node::If { cond: ca, then_: ta, else_: ea }, ia)),
        Some((&Node::If { cond: cb, then_: tb, else_: eb }, ib)),
    ) = (a.split_last(), b.split_last())
    else {
        return false;
    };
    let test = |t: ir::Range, e: ir::Range| t.len == 0 && m.nodes_of(e) == [Node::Break];
    let pos = |r: &[Node], v: ir::ValueId| r.iter().position(|n| matches!(*n, Node::Instr(id) if id.0 == v.0));
    test(ta, ea)
        && test(tb, eb)
        && same_instrs(m, ia, ib)
        && ca.swizzle == cb.swizzle
        && pos(ia, ca.val).is_some()
        && pos(ia, ca.val) == pos(ib, cb.val)
}

/// A mediump `do .. while` body `instrs; if (c) { tail; continue; } rest;
/// tail` (dEQP's `do { if (i == ui_two) continue; res = res.yzwx; } while
/// (++i < ui_three);`, `double_continue` with a second `continue` that ends
/// the body, which [`live_body`] drops): `tail` the step and the test
/// `if (c2) {} else break;` the front end copies before the `continue`
/// ([`same_tail`]), `rest` instructions and jump-free `if`s. The index of
/// the `continue`'s `if`. Mesa's NIR has the tail once and `rest` under
/// `!c`, flattened into selects on `c` (deqp_loops2_fs_do_uni_conditional_continue:
/// `ICMP_OR.u32.eq`, four `MUX.v2i16`, the step and the test, one
/// `BRANCHZ`; [`walk_nodes`]' kept `continue`).
pub(super) fn continue_before_tail(m: &Module<'_>, nodes: &[Node]) -> Option<usize> {
    let nodes = live_body(nodes);
    let k = nodes.iter().position(|n| !matches!(n, Node::Instr(_)))?;
    let Node::If { then_, else_, .. } = nodes[k] else { return None };
    let t = m.nodes_of(then_);
    if (else_.len != 0 && else_break(m, m.nodes_of(else_)).is_none()) || t.last() != Some(&Node::Continue) {
        return None;
    }
    let s = &t[..t.len() - 1];
    let rest = &nodes[k + 1..];
    if rest.len() < s.len() || !same_tail(m, s, &rest[rest.len() - s.len()..]) {
        return None;
    }
    let plain = |n: &Node| match *n {
        Node::Instr(_) => true,
        Node::If { then_, else_, .. } => !jumps_in(m, m.nodes_of(then_)) && !jumps_in(m, m.nodes_of(else_)),
        _ => false,
    };
    rest[..rest.len() - s.len()].iter().all(plain).then_some(k)
}

/// The else side `e` of a do-while's `if (c0) { tail; continue; } else if
/// (c3) break;` ([`continue_before_tail`]): instructions that store
/// nothing, then `if (c3) break;`; that `if`'s condition. Mesa keeps the
/// `break` as the loop's second exit, a branch before the step on
/// `iand(c3, !c0)`, the rest of the body's selects on `!c0`
/// (deqp_loops2_fs_do_dyn_mixed_break_continue: `ICMP_OR.u32.ne`,
/// `ICMP_AND.u32.eq`, `BRANCHZ` over the exit's copies; the `for` form
/// merges the `break` into its head test instead, deqp_loops_fs_mixed).
pub(super) fn else_break(m: &Module<'_>, e: &[Node]) -> Option<ir::Src> {
    let (&Node::If { cond, then_, else_ }, instrs) = e.split_last()? else { return None };
    let pure = |n: &Node| {
        matches!(*n, Node::Instr(id) if !matches!(m.instr(id),
            Some(ir::Op::StoreLocal { .. } | ir::Op::StoreOutput { .. } | ir::Op::Discard)))
    };
    (else_.len == 0 && m.nodes_of(then_) == [Node::Break] && instrs.iter().all(pure)).then_some(cond)
}

/// The locals' lanes loop `body` stores (`nir_lower_vars_to_ssa` places a
/// phi for each at the loop's header), each local's in a mask.
pub(super) fn stored_lanes(m: &Module<'_>, body: ir::Range, masks: &mut [u8; MAX_LOCALS]) -> Result<bool, MaliError> {
    let mut colour = false;
    for n in m.nodes_of(body) {
        match *n {
            Node::Instr(id) => match m.instr(id) {
                Some(&ir::Op::StoreLocal { local, index: None, write_mask, .. }) => {
                    *masks.get_mut(local.0 as usize).ok_or(MaliError::Defect(Defect::IrIndex))? |= write_mask;
                }
                Some(ir::Op::StoreLocal { .. }) => return Err(MaliError::IndexedLocal),
                Some(ir::Op::StoreOutput { .. }) => colour = true,
                _ => {}
            },
            Node::If { then_, else_, .. } => {
                colour |= stored_lanes(m, then_, masks)?;
                colour |= stored_lanes(m, else_, masks)?;
            }
            Node::Loop { body, .. } => colour |= stored_lanes(m, body, masks)?,
            Node::Break | Node::Continue | Node::Return => {}
        }
    }
    Ok(colour)
}

/// A `do .. while` body `instrs; if (c1) break; instrs; if (c2) {} else
/// break;` (the front end's tail test, `Lower::break_unless`), nothing else
/// in it: the indices of the two `if`s. Mesa's `opt_loop_merge_terminators`
/// (nir_opt_loop.c:554-602, 648-712) makes them one terminator
/// `ior(inot(c2), c1)` at the tail, the instructions between them run
/// before either exit (deqp_cflow2_ubreak_dw: `ICMP_OR.u32.eq`, the step's
/// `IADD_IMM`, `ICMP_OR.s32.ge`, `LSHIFT_OR.i32`, one `BRANCHZ`). Taken
/// only where no local those instructions store is read outside the loop,
/// so that the exit sees no value the merge changed.
pub(super) fn break_before_tail(m: &Module<'_>, body: ir::Range) -> Option<(usize, usize)> {
    let nodes = m.nodes_of(body);
    let mut ifs = nodes.iter().enumerate().filter(|(_, n)| !matches!(n, Node::Instr(_)));
    let (kb, &Node::If { then_: bt, else_: be, .. }) = ifs.next()? else { return None };
    let (kt, &Node::If { then_: tt, else_: te, .. }) = ifs.next()? else { return None };
    if ifs.next().is_some()
        || m.nodes_of(bt) != [Node::Break]
        || be.len != 0
        || tt.len != 0
        || m.nodes_of(te) != [Node::Break]
    {
        return None;
    }
    let loads = |l: ir::LocalId, nodes: &[Node]| {
        nodes
            .iter()
            .filter(|n| matches!(**n, Node::Instr(id) if matches!(m.instr(id), Some(&ir::Op::LoadLocal { local, .. }) if local == l)))
            .count()
    };
    for n in &nodes[kb + 1..kt] {
        let Node::Instr(id) = *n else { return None };
        match m.instr(id) {
            Some(&ir::Op::StoreLocal { local, .. }) => {
                let all = m
                    .instrs
                    .iter()
                    .filter(|op| matches!(**op, ir::Op::LoadLocal { local: x, .. } if x == local))
                    .count();
                if all != loads(local, nodes) {
                    return None;
                }
            }
            Some(ir::Op::StoreOutput { .. } | ir::Op::Discard) => return None,
            _ => {}
        }
    }
    Some((kb, kt))
}

/// The outer body `nodes` of two nested mediump kept loops stores a float
/// local itself, outside its inner loop: Mesa's words then differ in the
/// copies around the inner loop (deqp_loops2_fs_*_nested_tricky_dataflow_*:
/// `U16_TO_U32` of the pair, `coords = res` carried by the outer loop), no
/// lowering here.
pub(super) fn stores_float(m: &Module<'_>, nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match *n {
        Node::Instr(id) => matches!(m.instr(id), Some(&ir::Op::StoreLocal { local, .. })
            if m.locals.get(local.0 as usize).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32)),
        Node::If { then_, else_, .. } => stores_float(m, m.nodes_of(then_)) || stores_float(m, m.nodes_of(else_)),
        _ => false,
    })
}

/// Every float local the inner body `nodes` of two nested mediump kept
/// loops stores is a `vec4` stored whole: its lanes two pair phis
/// ([`Fs::pair16`]), the one form the references draw nested
/// (deqp_cflow2_kept_for_nested's `res`). Lone fp16 phis of scalars
/// (deqp_idxloc_fs_struct_uni_nested_array's `r`, `g`, `b`, `a`) Mesa pairs
/// across locals, no lowering here.
pub(super) fn floats_whole(m: &Module<'_>, nodes: &[Node]) -> bool {
    nodes.iter().all(|n| match *n {
        Node::Instr(id) => match m.instr(id) {
            Some(&ir::Op::StoreLocal { local, write_mask, index, .. }) => {
                m.locals.get(local.0 as usize).is_none_or(|d| d.ty.scalar != ir::ScalarType::F32)
                    || (index.is_none() && m.locals[local.0 as usize].ty.comps == 4 && write_mask == 0xf)
            }
            _ => true,
        },
        Node::If { then_, else_, .. } => floats_whole(m, m.nodes_of(then_)) && floats_whole(m, m.nodes_of(else_)),
        _ => true,
    })
}

/// Every float local the instructions `nodes` after the inner loop of two
/// nested mediump kept loops store is a `vec4` stored whole from a whole
/// local as it is (`coords = res`): the value the outer loop carries is
/// the inner loop's (deqp_loops2_fs_*_nested_tricky_dataflow_2). Another
/// value stored there has no reference.
fn float_copies(m: &Module<'_>, nodes: &[Node]) -> bool {
    nodes.iter().all(|n| match *n {
        Node::Instr(id) => match m.instr(id) {
            Some(&ir::Op::StoreLocal { local, write_mask, index, src }) => {
                m.locals.get(local.0 as usize).is_none_or(|d| d.ty.scalar != ir::ScalarType::F32)
                    || (index.is_none()
                        && m.locals[local.0 as usize].ty.comps == 4
                        && write_mask == 0xf
                        && src.swizzle == [0, 1, 2, 3]
                        && matches!(m.instrs.get(src.val.0 as usize), Some(ir::Op::LoadLocal { index: None, .. })))
            }
            _ => true,
        },
        _ => false,
    })
}

impl Fs<'_> {
    /// The `vec2` of a carried pair whose second lane is dead
    /// ([`walk_kept_loop`]'s `dead_high`): the pair `x`, `y` as the live
    /// code has it ([`Fs::pair16`], one conversion of an input's two lanes
    /// shared with the body's `res = coords`), its first half beside a zero
    /// (`U16_TO_U32 r2, r1.h0`).
    fn live_half16(&mut self, x: Val, y: Val, at: usize) -> Result<Val, MaliError> {
        let Val::Lane(p, _) = self.pair16(x, y, at)? else { return Err(MaliError::LoopMediump) };
        self.pair16(Val::Lane(p, 0), Val::Const(0), at)
    }

    /// Lane `v`, a half of a 16-bit pair, copied out in block `block` as
    /// the low half of a word of its own (`vec2(v, 0)`, `U16_TO_U32`);
    /// another value as it is.
    fn half_copy(&mut self, v: Val, block: u8, at: usize) -> Result<Val, MaliError> {
        let Val::Lane(n, _) = v else { return Ok(v) };
        let nd = self.nir.nodes[n as usize];
        if nd.bits != 16 || nd.width != 2 {
            return Ok(v);
        }
        let cur = self.nir.cur;
        self.nir.cur = block;
        let w = self.pair16(v, Val::Const(0), at);
        self.nir.cur = cur;
        w
    }
}

/// The entry of [`walk_kept_loop`]'s phi table for one 16-bit phi of the
/// two lanes `c0`, `c1` of a local, in the phi's order.
fn pair_of(c0: usize, c1: usize) -> u8 {
    c0 as u8 | (c1 as u8) << 2 | PAIR
}

/// The two lanes of a [`pair_of`] entry.
fn pair_lanes(c: u8) -> (usize, usize) {
    (usize::from(c & 3), usize::from(c >> 2 & 3))
}

/// Kept loop `body` stands in no other loop: what runs after it is the
/// instructions after its own (an unrolled loop around it would run the
/// earlier ones again).
fn top_level_loop(m: &Module<'_>, body: ir::Range) -> bool {
    let Some(k) = m.nodes.iter().position(|n| matches!(*n, Node::Loop { body: b, .. } if b == body)) else {
        return false;
    };
    let k = k as u32;
    !m.nodes
        .iter()
        .any(|n| matches!(*n, Node::Loop { body: b, .. } if b != body && (b.first..b.first + b.len).contains(&k)))
}

/// The last IR instruction of run `nodes`, the runs it holds included
/// (a `while` body's inner loop comes after its own instructions).
fn last_instr(m: &Module<'_>, nodes: &[Node]) -> Option<usize> {
    nodes
        .iter()
        .filter_map(|n| match *n {
            Node::Instr(id) => Some(id.0 as usize),
            Node::If { then_, else_, .. } => last_instr(m, m.nodes_of(then_)).max(last_instr(m, m.nodes_of(else_))),
            Node::Loop { body, .. } => last_instr(m, m.nodes_of(body)),
            _ => None,
        })
        .max()
}

/// The lanes of local `l` an instruction after loop `body` reads, over
/// every read of the whole local (an indexed one, or a reader other than
/// a store or a lane-wise operation, reads all four).
fn lanes_read_after(m: &Module<'_>, l: usize, body: ir::Range) -> u8 {
    let Some(last) = last_instr(m, m.nodes_of(body)) else { return 0xf };
    let mut seen = 0u8;
    for (i, op) in m.instrs.iter().enumerate().skip(last + 1) {
        let ir::Op::LoadLocal { local, index, .. } = *op else { continue };
        if local.0 as usize != l {
            continue;
        }
        if index.is_some() {
            return 0xf;
        }
        let v = ir::ValueId(i as u32);
        for (j, op) in m.instrs.iter().enumerate() {
            let w = match *op {
                ir::Op::StoreLocal { write_mask, .. } => write_mask,
                /* a reduction (`dot`, `any`, `all`) reads more lanes than
                 * it makes: all four */
                ir::Op::Alu(a, _) if a.result_comps(4) == 4 => ((1u16 << m.comps_of(ir::ValueId(j as u32))) - 1) as u8,
                _ => 0xf,
            };
            op.for_each_src(|s| {
                if s.val == v {
                    for c in 0..4 {
                        if w >> c & 1 != 0 {
                            seen |= 1 << (s.swizzle[c] & 3);
                        }
                    }
                }
            });
        }
    }
    seen
}

/// A loop stands in a side of one of the `if`s of run `nodes`.
pub(super) fn loops_under_ifs(m: &Module<'_>, nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match *n {
        Node::If { then_, else_, .. } => holds_loop(m, m.nodes_of(then_)) || holds_loop(m, m.nodes_of(else_)),
        _ => false,
    })
}

/// Run `nodes` holds a loop, itself or in a side of an `if`.
pub(super) fn holds_loop(m: &Module<'_>, nodes: &[Node]) -> bool {
    nodes.iter().any(|n| matches!(n, Node::Loop { .. })) || loops_under_ifs(m, nodes)
}

/// In a kept loop's body `nodes` (one [`break_before_tail`] takes), whose
/// node `k` is the `if (c1) break;`: the index of the tail test.
pub(super) fn tail_after_break(m: &Module<'_>, nodes: &[Node], k: usize) -> Option<usize> {
    let j = k + 1 + nodes[k + 1..].iter().position(|n| !matches!(n, Node::Instr(_)))?;
    let Node::If { then_, else_, .. } = nodes[j] else { return None };
    let rest_plain = nodes[j + 1..].iter().all(|n| matches!(n, Node::Instr(_)));
    (then_.len == 0 && m.nodes_of(else_) == [Node::Break] && rest_plain).then_some(j)
}

/// A kept loop's body up to a `continue` of the body itself, not one behind
/// an `if`: what follows it never runs. The front end ends a `do .. while`
/// body's `continue` with a copy of the test (`Lower::lower_continue`) and
/// still puts the test after the body, so `do { ..; continue; } while (c);`
/// is the body, the test, `continue`, then the dead test. Mesa's NIR has
/// the test once, the `continue` gone (deqp_cflow2_dw_uncont: one kept
/// do-while, the words of fs_dowhile_uni;
/// docs/notes/mali-cflow2-lowering.md, step A).
pub(super) fn live_body(nodes: &[Node]) -> &[Node] {
    match nodes.iter().position(|n| *n == Node::Continue) {
        Some(p) => &nodes[..p],
        None => nodes,
    }
}

/// The passes kept loop `body` may run before its hidden counter ends it,
/// the rule of the other back ends (select.rs `loop_convert`): a constant
/// `for`'s own count of head entries (`loop_count::constant_loop_entries`,
/// the index's value before the loop read from `locals`), so the counter
/// never ends it, or [`LOOP_CAP`] (4096) for a loop that cannot be counted.
///
/// The counter is a DELIBERATE deviation from Mesa 26.2.1, which keeps such
/// a loop with the GLSL test as its only exit: a bound read at run time can
/// keep a pass running past the GPU's job timeout (case 104's band 7, a
/// 1e9 bound per fragment), and gl_test wants the capped 4096 passes (case
/// 98's `count = 4097`). The counter counts the head entries down, so the
/// limit is the pre-header's immediate and the compare is with the inline
/// zero (no constant in the loop, no FAU word): the pre-header's `IADD_IMM
/// rc, 0x0, #limit` (the phi's first source), the header's `IADD_IMM rc,
/// rc^, #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0`, OR-ed into the
/// head test's mask before its `BRANCHZ` (an integer test takes it as its
/// third source, `va_fuse_cmp`; a float test keeps a `LSHIFT_OR`). Entry
/// `k` leaves when `limit - k < 0`, so the body runs at most `limit` times
/// (docs/notes/mali-loop-board-failures.md).
pub(super) fn loop_cap_limit(m: &Module<'_>, body: ir::Range, locals: &[[Val; 4]; MAX_LOCALS]) -> u32 {
    let init = |l: ir::LocalId, _float: bool| match locals.get(l.0 as usize).map(|v| v[0]) {
        Some(Val::Const(bits)) => Some(bits),
        _ => None,
    };
    crate::shaderc::online::loop_count::constant_loop_entries(m, body, &init).unwrap_or(LOOP_CAP)
}

/// A loop Mesa keeps ([`kept_loop`]) as `emit_loop` emits it
/// (bifrost_compile.c:3738-3770; [`nir::LoopRegion`]): a header block
/// holding one phi per local lane the body stores, in the order of the
/// locals' first stores (measured: intloop_loop_exit's `s` then `i`,
/// builtin_98's `n`, `last`, `i`, builtin_45's `c` then `i`;
/// docs/notes/mali-loop-break.md, Part 2), each taking the value before
/// the loop and the one at the end of the body; the body walked once from
/// the header, its `break`s jumps to the exit block ([`walk_if`]), where
/// the locals are those of the `break` (one) or their phis (two), its
/// `continue`s branches over the rest of the body to the latch
/// ([`walk_nodes`]). A kept loop may nest in another (intloop_divnest).
///
/// `rotated`: the place of the head test of a loop [`rotated_loop`] keeps.
/// The body after it is walked first, then the instructions before it and
/// the test itself, on the stepped counter: the do-while Mesa makes of it.
pub(super) fn walk_kept_loop(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    body: ir::Range,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    rotated: Option<usize>,
) -> Result<(), MaliError> {
    /* a mediump shader's kept loop: Mesa carries its fp16 lanes across the
     * back edge as 16-bit vectors, and the mediump selection has no blocks
     * (intloop_loop_nested; docs/notes/mali-loop-break.md, Part 2) */
    let nodes = live_body(m.nodes_of(body));
    /* kept loops of a mediump shader, their pairs carried as two `vec2`
     * phis ([`Fs::pair16`]): one, or several in sequence (the later one
     * entering on the earlier one's phis; deqp_loops2_fs_{for_uni,for_dyn,
     * wh_uni}_sequence), or one or several in sequence nested in another,
     * none holding a loop (deqp_cflow2_kept_for_nested, _kept_while_nested,
     * deqp_loops2_fs_*_nested_sequence: the outer header's phis around the
     * inner loops, each inner counter's start in the outer body, the
     * `MOV.i32` copies of the pair in and out; docs/notes/mali-cflow2-lowering.md,
     * step H; docs/notes/mali-loops2-lowering.md, LP3). Do-whiles in
     * sequence are the same composition, the later loop's header taking
     * the earlier one's pair through the same two `MOV.i32`
     * (deqp_loops2_fs_do_{uni,dyn}_sequence, _nested_sequence,
     * deqp_cflow2_kept_dw_seq: the outer latch's copies `MOV.i32 r0, r1^`
     * and `MOV.i32 r1, r4^` before its back edge). Loops nested
     * deeper (step S6 of docs/notes/mali-deqp-loops.md section 9.5) and an outer
     * body storing a float beside its inner loop (the `tricky_dataflow`
     * forms, [`stores_float`]) are not lowered, but for whole `vec4`s
     * stored before the only inner loop (`res = coords`:
     * deqp_loops2_fs_*_nested_tricky_dataflow_1, the outer phis' copies
     * the live halves, `dead_high` below) and for whole `vec4` copies of a
     * local after it too (`coords = res`:
     * deqp_loops2_fs_*_nested_tricky_dataflow_2, [`float_copies`]), nor one
     * reading a local
     * array by its counter (Mesa unrolls it by the array's length with
     * guards on the bound, [`guessed_trips`];
     * deqp_loops2_fs_idx_tmp_float_dldl) */
    let loops_in = |nodes: &[Node]| nodes.iter().filter(|n| matches!(n, Node::Loop { .. })).count();
    let nested = match f.kept {
        /* the outer loop, or a loop after a finished one: its inner loops,
         * at the body's level, hold none */
        None => {
            let inner = || {
                nodes.iter().filter_map(|n| match *n {
                    Node::Loop { body, .. } => Some(body),
                    _ => None,
                })
            };
            let seq = inner().count() > 1;
            /* a float stored before the inner loop only where the body
             * opens with it (a do-while's, dw_tricky1's `res = coords`), or
             * whole `vec4`s before the only inner loop and none after it
             * (a `for`'s or `while`'s `res = coords` after its test:
             * deqp_loops2_fs_for_uni_nested_tricky_dataflow_1) */
            let stores = || {
                let k = nodes.iter().position(|n| !matches!(n, Node::Instr(_))).unwrap_or(0);
                let opens = matches!(nodes[k], Node::Loop { .. });
                let at = nodes.iter().position(|n| matches!(n, Node::Loop { .. })).unwrap_or(0);
                if !seq && !opens && floats_whole(m, &nodes[..at]) && !stores_float(m, &nodes[at..]) {
                    return false;
                }
                /* or whole `vec4`s copied from a local after the inner
                 * loop too (`coords = res`, the value the outer loop
                 * carries: deqp_loops2_fs_wh_dyn_nested_tricky_dataflow_2) */
                if !seq && !opens && floats_whole(m, &nodes[..at]) && float_copies(m, &nodes[at + 1..]) {
                    return false;
                }
                stores_float(m, if opens { &nodes[k..] } else { nodes })
            };
            loops_under_ifs(m, nodes)
                || (inner().next().is_some() && stores())
                || inner().any(|b| holds_loop(m, m.nodes_of(b)) || !floats_whole(m, m.nodes_of(b)))
        }
        /* an inner loop: at the outer body's level, and holding none */
        Some(_) => f.loops > 0 || loops_in(nodes) > 0,
    };
    if !prec.highp && (nested || array_read_by_counter(m, nodes)) {
        return Err(MaliError::LoopMediump);
    }
    let last = nodes.iter().rev().find_map(|n| match *n {
        Node::Instr(id) => Some(id.0 as usize),
        _ => None,
    });
    let Some(last) = last else { return Err(MaliError::LoopForm) };
    if f.nir.nloops == nir::MAX_LOOPS {
        return Err(MaliError::BlockTableFull);
    }
    let mut masks = [0u8; MAX_LOCALS];
    /* the colour written in the loop: no reference */
    if stored_lanes(m, body, &mut masks)? {
        return Err(MaliError::LoopForm);
    }
    /* a return's slot and flag: no phi ([`loop_return::drop_return_lanes`]) */
    super::loop_return::drop_return_lanes(m, nodes, &mut masks);
    /* a lane the body stores that holds no value before the loop and is
     * read before its store in a pass (`tmp[i] = ..` of an uninitialised
     * `tmp`, its other lanes read after the loop): Mesa's phi takes the
     * undef, which `nir_lower_undef_to_zero` (bifrost_compile.c) makes 0
     * (deqp_loops_undef_*: `IADD_IMM.i32 r1, 0x0, #0x0` before the loop) */
    let mut undef_lanes = [0u8; MAX_LOCALS];
    for (l, &mask) in masks.iter().enumerate() {
        for c in 0..4 {
            if mask & (1 << c) != 0 && locals[l][c] == Val::Undef && !declared_in(m, nodes, l, c) {
                locals[l][c] = Val::Const(0);
                undef_lanes[l] |= 1 << c;
            }
        }
    }
    let limit = loop_cap_limit(m, body, locals);
    let lp = f.nir.nloops as u8;
    f.nir.nloops += 1;
    let pre = f.nir.cur;
    let header = f.nir.new_block(pre)?;
    f.nir.cur = header;
    /* the header's phis: the locals in the reverse of the order
     * `nir_lower_vars_to_ssa` registers them ([`nir::registration_order`]:
     * the constant-initialised ones first, so they come last), each one's
     * lanes in order */
    /* compact entries: this frame nests in the walk ([`Fs::pool`]) */
    let mut order = [(u32::MAX, 0u16); MAX_LOCALS];
    let mut nl = 0;
    for (l, &mask) in masks.iter().enumerate() {
        if mask != 0 {
            order[nl] = (u32::MAX - u32::from(f.reg[l]), l as u16);
            nl += 1;
        }
    }
    order[..nl].sort_unstable();
    let mut phis = [(0u16, 0u16, 0u8); MAX_LOCALS * 4];
    let mut nphi = 0;
    /* a pair's second lane the header's value never reaches a reader of:
     * the body stores it before any read of the local, and nothing after
     * a loop no other loop holds reads it. `nir_opt_shrink_vectors` makes
     * the phi's `vec2` sources `vec2(x, undef)`, the undef zero
     * (`nir_lower_undef_to_zero`), so the copies into the header are
     * `U16_TO_U32` of the live half (`bi_lower_mkvec_swz`), not a whole
     * `MOV.i32` (deqp_loops2_fs_{for_uni,for_dyn,wh_uni}_nested_tricky_dataflow_1:
     * `res = coords` before the inner loop, `res.rgb` after the outer one,
     * `U16_TO_U32 r2, r1.h0` before it, `U16_TO_U32 r2, r2^.h0` after the
     * inner loop) */
    let top = top_level_loop(m, body);
    let dead_high =
        |l: usize, c: usize| top && declared_in(m, nodes, l, c + 1) && lanes_read_after(m, l, body) & (2 << c) == 0;
    let mut dead = [0u8; MAX_LOCALS];
    /* a pair another carried local enters the loop with too (`res = coords`
     * before a loop storing both): when the body leaves the two equal as
     * well (`coords = res`), their phis are one (`nir_opt_cse`, below)
     * before `nir_opt_shrink_vectors` looks, and the one phi is read whole
     * through the other local (deqp_loops2_fs_wh_dyn_nested_tricky_dataflow_2:
     * `res.rgb` after the loop, `coords.wxyz` in it), so no lane of it is
     * dead. Phis that then stay two have no reference (`whole`, checked
     * once the latch is known) */
    let mut twins = [0u8; MAX_LOCALS];
    let floats = |x: usize| m.locals.get(x).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32);
    for &(_, l) in order[..nl].iter().filter(|_| !prec.highp) {
        let l = usize::from(l);
        for c in [0, 2] {
            let carried = |x: usize| floats(x) && masks[x] & (3 << c) == 3 << c && locals[x][c] != Val::Undef;
            let same = |x: usize| x != l && carried(x) && locals[x][c..c + 2] == locals[l][c..c + 2];
            if carried(l) && order[..nl].iter().any(|o| same(usize::from(o.1))) {
                twins[l] |= 1 << c;
            }
        }
    }
    let mut whole = [0u8; MAX_LOCALS];
    for &(_, l) in &order[..nl] {
        let l = usize::from(l);
        let undef = undef_lanes[l];
        let entry = locals[l];
        let mut taken = 0u8;
        /* a mediump shader's float local is fp16 (lower_precision), its
         * int or bool 32-bit; a highp shader's lanes are their nodes' */
        let float = m.locals.get(l).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32);
        for c in 0..4 {
            if masks[l] & (1 << c) == 0 {
                continue;
            }
            let v = locals[l][c];
            /* a local the body declares (divnest's inner `j`, stored before
             * any read in each pass): no value reaches the header, so no
             * phi (`nir_lower_vars_to_ssa` places none where the variable
             * is not live) */
            if v == Val::Undef {
                if !declared_in(m, nodes, l, c) {
                    return Err(MaliError::LoopForm);
                }
                continue;
            }
            /* a scalar local the mediump shader declares highp
             * (`highp float ndx = 0.05`), entering with a constant or a
             * highp island value: lower_precision leaves it fp32, one
             * 32-bit phi, a root of the island ([`Fs::hp32`]) that
             * [`counter32::counter32`] builds the test and step on
             * (deqp_loops2_fs_for_uni_basic_highp_float's `IADD_IMM.i32
             * r2, 0x0, #0x3D4CCCCD`) */
            let hp_counter = !prec.highp
                && float
                && (matches!(v, Val::Const(_)) || f.hp32(v, 0))
                && m.locals.get(l).is_some_and(|d| {
                    let h = super::super::name_hash(d.name);
                    d.ty.comps == 1 && h != 0 && prec.highp_locals.contains(&h)
                })
                && super::super::nir::local_class_of(m, ir::LocalId(l as u32))? == ir::Prec::High;
            let bits = match v {
                _ if hp_counter => 32,
                _ if !prec.highp && float => 16,
                Val::Lane(n, _) => f.nir.nodes[n as usize].bits,
                _ => 32,
            };
            /* a mediump vector's aligned pair of lanes the body stores is
             * one 16-bit phi of two (`nir_lower_phis_to_scalar` with
             * `bi_vectorize_filter`: deqp_loops_fs_for_uni's `res`, two
             * `vec2` phis); its second lane is taken with the first */
            if taken & (1 << c) != 0 {
                continue;
            }
            let aligned = c % 2 == 0 && masks[l] & (2 << c) != 0 && entry[c + 1] != Val::Undef;
            /* or the lanes pair as the values they enter with do: the
             * scalar phis `nir_lower_phis_to_scalar` leaves are joined by
             * `nir_opt_vectorize` where their sources before the loop are
             * the two lanes of one 16-bit value, in that value's order,
             * which is then the phi's source as it is. An inner loop
             * entered on a swizzle of the outer loop's pairs
             * (`res = coords.wxyz`: `res.wx` is `coords.zw`, `res.yz` is
             * `coords.xy`) so takes them with no `MKVEC` before it, the
             * pair of the earlier lane first (the joined phi stands where
             * the earlier scalar one did;
             * deqp_loops2_fs_wh_dyn_nested_tricky_dataflow_2) */
            let mate = match v {
                Val::Lane(n, k)
                    if k < 2 && f.nir.nodes[n as usize].bits == 16 && f.nir.nodes[n as usize].width == 2 =>
                {
                    (0..4).find(|&d| d != c && masks[l] & (1 << d) != 0 && entry[d] == Val::Lane(n, 1 - k))
                }
                _ => None,
            };
            let lanes = match (v, mate) {
                _ if bits != 16 => None,
                (Val::Lane(_, 0), Some(d)) => Some((c, d)),
                (_, Some(d)) => Some((d, c)),
                _ if aligned => Some((c, c + 1)),
                _ => None,
            };
            if let Some((c0, c1)) = lanes {
                if taken & (1 << c0 | 1 << c1) != 0 {
                    return Err(MaliError::LoopMediump);
                }
                taken |= 1 << c0 | 1 << c1;
                f.nir.cur = pre;
                if (c0, c1) == (c, c + 1) && dead_high(l, c) {
                    if twins[l] & (1 << c) != 0 {
                        whole[l] |= 1 << c;
                    } else {
                        dead[l] |= 2 << c;
                    }
                }
                /* a pair of undefined lanes (zero, above): the 32-bit
                 * zero word (`IADD_IMM.i32 r1, 0x0, #0x0`) */
                let w = match (entry[c0], entry[c1]) {
                    (Val::Const(0), Val::Const(0)) if undef & (1 << c0 | 1 << c1) == 1 << c0 | 1 << c1 => {
                        Ok(Val::Const(0))
                    }
                    (x, y) if dead[l] & (1 << c1) != 0 => f.live_half16(x, y, last),
                    (x, y) => f.pair16(x, y, last),
                };
                f.nir.cur = header;
                let w = w?;
                let id =
                    f.nir.push_node(NirNode { kind: Kind::Phi, src: [w, Val::Undef, Val::Undef], bits, width: 2 })?;
                f.origin[id as usize] = last as u16;
                locals[l][c0] = Val::Lane(id, 0);
                locals[l][c1] = Val::Lane(id, 1);
                phis[nphi] = (id, l as u16, pair_of(c0, c1));
                nphi += 1;
                continue;
            }
            /* a lone fp16 lane carried: one 16-bit phi of one lane, a
             * constant before the loop its fp16 bits (deqp_loops_fs_float_uni's
             * `mediump float ndx = 0.05`, `IADD_IMM.i32.reconverge r2, 0x0,
             * #0x2A66`), a computed fp16 lane itself (glmark2 loop's fragment
             * shader 3678: the `f2f16` of the highp head, `FADD.f32 r0.h0,
             * r0^, 0x0.neg`, the phi's register; gm2_mploop_1,
             * gm2_intloop_uniform_fs; docs/notes/mali-loop-fp16.md). A 32-bit
             * lane (a varying's third lane, `mediump vec3 coords =
             * vec3(v_coords)` carried by `coords = coords.yzx * 0.5`) is
             * narrowed before the loop: the variable's value is the `f2fmp`
             * of its initialiser (lower_precision), an `f2f16` in the
             * pre-header that the phi takes, so the phi has one width
             * (deqp_lone16phi_rot: `FADD.f32 r1.h0, r2^, 0x0.neg` beside the
             * pair's `V2F32_TO_V2F16`; deqp_lone16phi_half, the lane alone) */
            let v = match v {
                Val::Const(k) if bits == 16 => Val::Const(u32::from(mesa_fold::f32_to_f16(f32::from_bits(k)))),
                Val::Lane(n, _) if bits == 16 && f.nir.nodes[n as usize].bits == 16 => v,
                Val::Lane(..) if bits == 16 => {
                    f.nir.cur = pre;
                    let w = f.node16(Alu::F2f16, [v, Val::Undef, Val::Undef], 1, last);
                    f.nir.cur = header;
                    w?
                }
                _ if bits == 16 => return Err(MaliError::LoopMediump),
                _ => v,
            };
            let id = f.nir.push_node(NirNode { kind: Kind::Phi, src: [v, Val::Undef, Val::Undef], bits, width: 1 })?;
            f.origin[id as usize] = last as u16;
            if hp_counter {
                f.int_hi[id as usize / 64] |= 1 << (id % 64);
            }
            locals[l][c] = Val::Lane(id, 0);
            phis[nphi] = (id, l as u16, c as u8);
            nphi += 1;
        }
    }
    /* the pass counter's phi, after the locals' (a DELIBERATE deviation from
     * Mesa, which has none: [`loop_cap_limit`]) */
    let nd = NirNode { kind: Kind::Phi, src: [Val::Const(limit), Val::Undef, Val::Undef], bits: 32, width: 1 };
    let cap_phi = f.nir.push_node(nd)?;
    f.origin[cap_phi as usize] = last as u16;
    let cap = LoopCap { phi: cap_phi, next: Val::Undef };
    let (outer_kept, outer_body, outer_loops, outer_guard, outer_cap) = (f.kept, f.kept_body, f.loops, f.guard, f.cap);
    let first_break = f.nbreaks;
    (f.kept, f.kept_body, f.loops, f.guard, f.cap) =
        (Some(lp), (nodes.as_ptr() as usize, nodes.len()), 0, u32::MAX, Some(cap));
    let flow = match rotated {
        None => walk_nodes(f, m, nodes, vals, locals, prec, false, last, None),
        Some(k) => walk_nodes(f, m, &nodes[k + 1..], vals, locals, prec, false, last, None).and_then(|flow| {
            if flow != Flow::Next {
                return Err(MaliError::LoopForm);
            }
            let head = &nodes[..=k];
            f.kept_body = (head.as_ptr() as usize, head.len());
            walk_nodes(f, m, head, vals, locals, prec, false, last, None)
        }),
    };
    let cap = f.cap;
    (f.kept, f.kept_body, f.loops, f.guard, f.cap) = (outer_kept, outer_body, outer_loops, outer_guard, outer_cap);
    /* a body that always breaks runs once: no reference */
    if flow? == Flow::Break {
        return Err(MaliError::LoopForm);
    }
    /* the head test took the counter ([`walk_nodes`]) */
    let Some(LoopCap { next: next @ Val::Lane(..), .. }) = cap else { return Err(MaliError::LoopForm) };
    f.nir.nodes[cap_phi as usize].src[1] = next;
    let latch = f.nir.cur;
    /* the pairs' `vec2`s stand where the body last stores their local
     * (`res = res.yzwx`, before the step), the later pair's first
     * (deqp_loops_fs_for_uni: `MKVEC.v2i16 r1, r3.h1, r0.h0` of `res.zw`
     * before `res.xy`'s) */
    /* A local's regrouped pairs ([`pair_of`]) in the reverse of the order
     * `nir_opt_vectorize` joined them, the pair of the last lane first
     * (deqp_loops2_fs_wh_dyn_nested_tricky_dataflow_2's inner loop: `res.wx`'s
     * `MKVEC.v2i16 r2, r5.h1, r1.h0` before `res.yz`'s), which is the
     * reverse of the header's order for aligned pairs */
    let latch_at = |f: &Fs<'_>, l: usize, v0: Val, v1: Val| {
        /* or after the later of its sources (a `continue`'s
         * selects, which stand at the step) */
        let mut at = last_store(m, nodes, l).unwrap_or(last);
        for v in [v0, v1] {
            if let Val::Lane(n, _) = v {
                let o = usize::from(f.origin[n as usize]);
                if f.nir.nodes[n as usize].kind != Kind::Phi && o > at {
                    at = o;
                }
            }
        }
        at
    };
    let mut k = nphi;
    while k > 0 {
        /* the run of one local's phis ends at `k` */
        let l = phis[k - 1].1;
        let first = phis[..k].iter().rposition(|p| p.1 != l).map_or(0, |j| j + 1);
        for top in (0..4u8).rev() {
            let Some(&(id, _, c)) = phis[first..k]
                .iter()
                .find(|p| p.2 & PAIR != 0 && pair_lanes(p.2).0.max(pair_lanes(p.2).1) == usize::from(top))
            else {
                continue;
            };
            let l = usize::from(l);
            let (c0, c1) = pair_lanes(c);
            let (v0, v1) = (locals[l][c0], locals[l][c1]);
            if (v0, v1) == (Val::Lane(id, 0), Val::Lane(id, 1)) {
                return Err(MaliError::LoopForm);
            }
            let half = dead[l] & (1 << c1) != 0;
            /* the `vec2` another local's pair made of the same lanes is
             * this one's too (`nir_opt_cse`: `res` and `coords` after
             * `coords = res`), where the later of the two stores it */
            let made = phis[k..nphi].iter().find(|p| {
                let (x, y) = if p.2 & PAIR != 0 { pair_lanes(p.2) } else { (0, 0) };
                let o = usize::from(p.1);
                p.2 & PAIR != 0 && (locals[o][x], locals[o][y]) == (v0, v1) && (dead[o] & (1 << y) != 0) == half
            });
            let w = match made {
                Some(&(other, ..)) => {
                    let w = f.nir.nodes[other as usize].src[1];
                    if let Val::Lane(n, _) = w {
                        let at = latch_at(f, l, v0, v1) as u16;
                        if f.nir.nodes[n as usize].kind != Kind::Phi && f.origin[n as usize] < at {
                            f.origin[n as usize] = at;
                        }
                    }
                    w
                }
                None => {
                    let at = latch_at(f, l, v0, v1);
                    if half {
                        f.live_half16(v0, v1, at)?
                    } else {
                        f.pair16(v0, v1, at)?
                    }
                }
            };
            f.nir.nodes[id as usize].src[1] = w;
        }
        k = first;
    }
    for &(id, l, c) in &phis[..nphi] {
        if c & PAIR != 0 {
            continue;
        }
        let v = locals[usize::from(l)][usize::from(c)];
        /* a lane the body leaves as it found it (`nir_opt_remove_phis`) */
        if v == Val::Lane(id, 0) {
            return Err(MaliError::LoopForm);
        }
        f.nir.nodes[id as usize].src[1] = v;
    }
    /* header phis of equal sources are one (`nir_opt_cse` of phis, the
     * first kept): divnest's `outer` and `i`, both `phi(0, i + 1)` once the
     * step's `i + 1` is the one of `outer = i + 1` */
    for j in 1..nphi {
        let (pj, ..) = phis[j];
        let src = |id: u16| {
            let s = f.nir.nodes[id as usize].src;
            (s[0], s[1])
        };
        let width = |id: u16| (f.nir.nodes[id as usize].bits, f.nir.nodes[id as usize].width);
        let Some(&(pi, ..)) = phis[..j].iter().find(|p| src(p.0) == src(pj) && width(p.0) == width(pj)) else {
            continue;
        };
        /* each lane of a pair (`res` and `coords` of
         * deqp_loops2_fs_wh_dyn_nested_tricky_dataflow_2's outer loop, one
         * value before it and one after its body) */
        for lane in 0..f.nir.nodes[pj as usize].width {
            let (from, to) = (Val::Lane(pj, lane), Val::Lane(pi, lane));
            for nd in f.nir.nodes[..f.nir.n].iter_mut() {
                for s in nd.src.iter_mut().filter(|s| **s == from) {
                    *s = to;
                }
            }
            for v in locals.iter_mut().flatten().filter(|v| **v == from) {
                *v = to;
            }
            for k in first_break..f.nbreaks {
                let slot = usize::from(f.breaks[k].slot);
                for v in f.table_mut(slot).iter_mut().flatten().filter(|v| **v == from) {
                    *v = to;
                }
            }
        }
    }
    /* a pair kept whole for its twin ([`twins`]) that is not one phi with
     * it after all: Mesa shrinks it, no lowering here */
    for &(pj, l, c) in &phis[..nphi] {
        let src = |id: u16| {
            let s = f.nir.nodes[id as usize].src;
            (s[0], s[1])
        };
        if c & PAIR != 0
            && whole[usize::from(l)] & (1 << pair_lanes(c).0) != 0
            && !phis[..nphi].iter().any(|p| p.0 != pj && src(p.0) == src(pj))
        {
            return Err(MaliError::LoopMediump);
        }
    }
    /* the exit is entered by the `break`s alone: two, or one (no `break`
     * is a loop that never ends; more have no reference) */
    let mut edges = [BreakEdge::NONE; 2];
    let mut dom: Option<u8> = None;
    let mut nedges = 0;
    for b in f.breaks[first_break..f.nbreaks].iter().filter(|b| b.lp == lp) {
        if nedges == edges.len() {
            return Err(MaliError::LoopForm);
        }
        dom = Some(dom.map_or(b.block, |d| f.nir.lca(d, b.block)));
        edges[nedges] = *b;
        nedges += 1;
    }
    let Some(dom) = dom else { return Err(MaliError::LoopForm) };
    f.nbreaks = first_break;
    let exit = f.nir.new_block(dom)?;
    f.nir.cur = exit;
    let (e0, e1) = (usize::from(edges[0].slot), usize::from(edges[1].slot));
    f.load_locals(e0, locals);
    f.colour = edges[0].colour;
    if nedges == 2 {
        /* the exit's phis, a lane the edges leave different, in the order
         * an `if`'s join has them ([`walk_if`]), each taking the edges'
         * values in the order their jumps were added (divnest's outer exit:
         * `n` and `outer`, whose copies stand before each edge's `JUMP`) */
        if edges[1].colour != f.colour {
            return Err(MaliError::LoopForm);
        }
        /* a mediump lane read after the loop that is half of an fp16 pair
         * on an edge (the header's `res.y` at a do-while's second exit,
         * [`else_break`]): the 16-bit scalar phi takes a copy of that half
         * made on the edge (`U16_TO_U32 r0, r1.h1`, `bi_lower_mkvec_swz`),
         * not the pair's register whole. The copies in the order Mesa's
         * parallel copy sequentialises them: a low half, which takes its
         * pair's register, after the pending high half of that pair
         * (deqp_loops2_fs_do_dyn_mixed_break_continue: `res.y`, `res.z`,
         * then `res.x` on the `break`'s edge, before its jump to the exit) */
        if !prec.highp {
            for (e, block) in [(e0, edges[0].block), (e1, edges[1].block)] {
                let mut done = [0u8; MAX_LOCALS];
                for low_late in [false, true] {
                    for l in 0..f.nl {
                        let read = lanes_read_after(m, l, body);
                        for c in 0..4 {
                            let v = f.table(e)[l][c];
                            let same = f.table(e0)[l][c] == f.table(e1)[l][c];
                            if read & (1 << c) == 0 || done[l] & (1 << c) != 0 || same {
                                continue;
                            }
                            let Val::Lane(n, k) = v else { continue };
                            if f.nir.nodes[n as usize].bits != 16 || f.nir.nodes[n as usize].width != 2 {
                                continue;
                            }
                            /* the pair's high half still to copy */
                            let waits = k == 0
                                && (0..f.nl).any(|x| {
                                    let rx = lanes_read_after(m, x, body);
                                    (0..4).any(|d| {
                                        rx & (1 << d) != 0
                                            && done[x] & (1 << d) == 0
                                            && f.table(e)[x][d] == Val::Lane(n, 1)
                                            && f.table(e0)[x][d] != f.table(e1)[x][d]
                                    })
                                });
                            if waits && !low_late {
                                continue;
                            }
                            let w = f.half_copy(v, block, last)?;
                            f.table_mut(e)[l][c] = w;
                            done[l] |= 1 << c;
                        }
                    }
                }
            }
        }
        /* the lanes the edges leave different, by (rank, local) from the
         * smallest up: a scan, not a table on this frame */
        let mut prev = None;
        loop {
            let next = (0..f.nl)
                .filter(|&l| f.table(e0)[l] != f.table(e1)[l])
                .map(|l| (f.rank[l], l))
                .filter(|k| prev.is_none_or(|p| *k > p))
                .min();
            let Some(key) = next else { break };
            prev = Some(key);
            let l = key.1;
            for c in 0..4 {
                let (a, b) = (f.table(e0)[l][c], f.table(e1)[l][c]);
                locals[l][c] = f.phi(a, b, last)?;
            }
        }
    }
    let seq = f.nir.nseq;
    f.nir.nseq += 1;
    f.nir.loops[lp as usize] = nir::LoopRegion { pre, header, latch, exit, seq };
    Ok(())
}
