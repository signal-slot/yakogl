// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A loop's trip counts.

use super::*;

/// The trip count `nir_loop_analyze` guesses for a loop whose body is
/// `nodes`, when its head test `if (i < x) {} else break;` has no constant
/// bound: the length of a local array the counter `i` subscripts in the
/// body (`guess_loop_limit`, `find_array_access_via_induction`,
/// nir_loop_analyze.c:400-427, 1228, 1342-1350). `nir_opt_loop_unroll`
/// then unrolls that many passes, drops the accesses past the array
/// (`partial_unroll`, nir_opt_loop_unroll.c:755-800) and the loop left
/// after them, which does nothing, is deleted (measured:
/// deqp_loops_fs_idx_dyn and vs_idx_dyn have no loop and no read of
/// `ui_four`; docs/notes/mali-deqp-loops.md section 7). A vector's
/// subscript is no array: Mesa keeps that loop (fs_vec_dyn).
pub(in super::super) fn guessed_trips(m: &Module<'_>, nodes: &[Node]) -> Option<u32> {
    array_trips(m, nodes, false)
}

/// The trip count `nir_loop_analyze` guesses for a loop whose body `nodes`
/// reads a local array by its counter under a run-time bound (the array's
/// length, as [`guessed_trips`]; `find_array_access_via_induction` takes a
/// read as a write). `nir_opt_loop_unroll` then unrolls that many passes,
/// each behind its test on the bound, and one more past the array, whose
/// read is undefined (`partial_unroll`, the leftover loop's first pass:
/// deqp_loops2_fs_idx_tmp_float_dldl's read loop, five `ICMP_OR.s32.lt`
/// of `0..=4` with `ui_four` and their `MUX.v2i16` ladder, the fifth's
/// side the fp16 NaN). [`walk_guard`] walks them ([`Fs::past_end`]).
pub(in super::super) fn read_trips(m: &Module<'_>, nodes: &[Node]) -> Option<u32> {
    array_trips(m, nodes, true)
}

/// The head test `if (i < x) {} else break;` of loop body `nodes` has a
/// constant bound `x`: the walk folds it in every pass ([`walk_loop`]).
pub(super) fn constant_bound(m: &Module<'_>, nodes: &[Node]) -> bool {
    let Some(&Node::If { cond, .. }) = nodes.iter().find(|n| !matches!(n, Node::Instr(_))) else { return false };
    matches!(m.def(cond.val), Some(&ir::Op::Alu(AluOp::Ilt, [_, b, _]))
        if matches!(m.def(b.val), Some(ir::Op::ConstI32(_))))
}

/// [`guessed_trips`] (`read` false: a body that writes the array alone) or
/// [`read_trips`] (`read` true: a body that reads it).
pub(super) fn array_trips(m: &Module<'_>, nodes: &[Node], read: bool) -> Option<u32> {
    let Some(&Node::If { cond, then_, else_ }) = nodes.iter().find(|n| !matches!(n, Node::Instr(_))) else {
        return None;
    };
    if then_.len != 0 || m.nodes_of(else_) != [Node::Break] {
        return None;
    }
    let Some(&ir::Op::Alu(AluOp::Ilt, [a, _, _])) = m.def(cond.val) else { return None };
    let Some(&ir::Op::LoadLocal { local: ctr, index: None, .. }) = m.def(a.val) else { return None };
    let counter =
        |s: ir::Src| matches!(m.def(s.val), Some(&ir::Op::LoadLocal { local, index: None, .. }) if local == ctr);
    if read {
        if let Some(len) = uniform_read_by_counter(m, nodes, &counter) {
            return Some(len).filter(|&l| l as usize <= MAX_UNROLL_ITERATIONS);
        }
    }
    let konst = |s: ir::Src| matches!(m.def(s.val), Some(ir::Op::ConstI32(_)));
    /* the front end splits a local array into one local per element, of
     * the array's name, and reads or writes element `i` through a ladder of
     * compares of `i` with constants (`lower.rs`): an array access by the
     * counter is a store to or load of such a local where the body compares
     * the counter with a constant */
    let ladder = nodes.iter().any(|n| {
        matches!(*n, Node::Instr(id) if matches!(m.instr(id),
            Some(&ir::Op::Alu(AluOp::Ilt | AluOp::Ieq, [x, k, _])) if counter(x) && konst(k)))
    });
    if !ladder {
        return None;
    }
    let ctr_name = m.locals.get(ctr.0 as usize).map_or("", |d| d.name);
    let is_select = |v: ir::ValueId| matches!(m.def(v), Some(ir::Op::Alu(AluOp::Bcsel, _)));
    /* a load a select of the ladder takes */
    let selected = |v: ir::ValueId| {
        nodes.iter().any(|n| {
            matches!(*n, Node::Instr(id) if matches!(m.instr(id),
                Some(ir::Op::Alu(AluOp::Bcsel, s)) if s[1].val == v || s[2].val == v))
        })
    };
    /* a loop that reads elements keeps the guards on its bound (an element
     * past it is not summed: deqp_loops2_fs_idx_tmp_float_dldl's read loop,
     * `ICMP_OR.s32.lt` of each index with `ui_four` and its `MUX.v2i16`),
     * which this rule does not make: such a loop is not unrolled here */
    if array_read_by_counter(m, nodes) != read {
        return None;
    }
    /* a body that reads one array and writes another by the counter:
     * Mesa unrolls no pass past their end (deqp_loops2_fs_struct_local's
     * three guards, `CSEL.u32.eq` of its int lanes), a form not lowered */
    let ladder_store = || {
        nodes.iter().any(|n| {
            matches!(*n, Node::Instr(id) if matches!(m.instr(id),
                Some(&ir::Op::StoreLocal { index: None, src, .. }) if is_select(src.val)))
        })
    };
    if read && ladder_store() {
        return None;
    }
    let mut len = None::<u32>;
    for n in nodes {
        let Node::Instr(id) = *n else { continue };
        /* an element stored through the ladder's select, or loaded into one
         * (not a local of the counter's name: two loops' `int i` are two
         * locals of one name, no array; deqp_loops_fs_vec_dyn) */
        let local = match m.instr(id) {
            Some(&ir::Op::StoreLocal { local, index: None, src, .. }) if is_select(src.val) => local,
            Some(&ir::Op::LoadLocal { local, index: None, .. }) if selected(ir::ValueId(id.0)) => local,
            _ => continue,
        };
        let Some(d) = m.locals.get(local.0 as usize) else { continue };
        if d.name.is_empty() || d.name == ctr_name {
            continue;
        }
        let elements = m.locals.iter().filter(|e| e.name == d.name && e.ty == d.ty).count() as u32;
        if elements > 1 {
            len = Some(len.map_or(elements, |l| l.min(elements)));
        }
    }
    len.filter(|&l| l as usize <= MAX_UNROLL_ITERATIONS)
}

/// The length of a uniform array the body `nodes` of a loop reads one
/// component of at its counter (`counter`), `res += u_arr[i]` of
/// `shaders.indexing.uniform_array.float_dynamic_loop_read_*`:
/// `find_array_access_via_induction` takes the uniform's deref as it takes
/// a local array's (nir_loop_analyze.c:400-427), so Mesa unrolls it by the
/// array's length, each pass behind its test on the bound, and one more
/// past the end (deqp_loops2_fs_idx_uni_float). A vector element is taken
/// too: its passes' guards flatten by Mesa's count of vector operations
/// ([`Fs::uni_vec16`]; deqp_res_runtime_index_vec2_dyn_fs,
/// docs/notes/mali-deqp-uniarray.md section 17).
pub(super) fn uniform_read_by_counter(
    m: &Module<'_>,
    nodes: &[Node],
    counter: &impl Fn(ir::Src) -> bool,
) -> Option<u32> {
    nodes.iter().find_map(|n| match *n {
        Node::Instr(id) => match m.instr(id) {
            Some(&ir::Op::LoadUniformIdx { len, index, .. }) if len > 0 && counter(index) => Some(u32::from(len)),
            _ => None,
        },
        _ => None,
    })
}

/// [`read_trips`] of a loop body `nodes` that reads a uniform array by its
/// counter ([`uniform_read_by_counter`]), not a local one: the vertex
/// walk's guarded unroll (nir.rs [`super::super::nir::VsLadder`]).
pub(in super::super) fn uniform_read_trips(m: &Module<'_>, nodes: &[Node]) -> Option<u32> {
    let Some(&Node::If { cond, then_, else_ }) = nodes.iter().find(|n| !matches!(n, Node::Instr(_))) else {
        return None;
    };
    if then_.len != 0 || m.nodes_of(else_) != [Node::Break] {
        return None;
    }
    let Some(&ir::Op::Alu(AluOp::Ilt, [a, b, _])) = m.def(cond.val) else { return None };
    let Some(&ir::Op::LoadLocal { local: ctr, index: None, .. }) = m.def(a.val) else { return None };
    if matches!(m.def(b.val), Some(ir::Op::ConstI32(_))) {
        return None;
    }
    let counter =
        |s: ir::Src| matches!(m.def(s.val), Some(&ir::Op::LoadLocal { local, index: None, .. }) if local == ctr);
    uniform_read_by_counter(m, nodes, &counter).filter(|&l| l as usize <= MAX_UNROLL_ITERATIONS)
}

/// The body `nodes` of a loop reads an element of a local array (the
/// front end's one local per element, [`guessed_trips`]) through the
/// ladder of a select on its counter's compares with constants.
pub(super) fn array_read_by_counter(m: &Module<'_>, nodes: &[Node]) -> bool {
    let instrs = || {
        nodes.iter().filter_map(|n| match *n {
            Node::Instr(id) => Some(id),
            _ => None,
        })
    };
    /* a select taking element `v` of local `l` whose result is not stored
     * back to `l` (a write's ladder keeps the old element:
     * `arr_k = bcsel(i == k, x, arr_k)`) */
    let read = |v: ir::ValueId, l: ir::LocalId| {
        instrs().any(|id| {
            matches!(m.instr(id), Some(ir::Op::Alu(AluOp::Bcsel, s)) if s[1].val == v || s[2].val == v)
                && !instrs().any(|st| {
                    matches!(m.instr(st), Some(&ir::Op::StoreLocal { local, src, .. })
                        if local == l && src.val == ir::ValueId(id.0))
                })
        })
    };
    instrs().any(|id| {
        let Some(&ir::Op::LoadLocal { local, index: None, .. }) = m.instr(id) else { return false };
        let Some(d) = m.locals.get(local.0 as usize) else { return false };
        !d.name.is_empty()
            && m.locals.iter().filter(|e| e.name == d.name && e.ty == d.ty).count() > 1
            && read(ir::ValueId(id.0), local)
    })
}

/// The IR instruction of the last store to local `l` among `nodes`
/// themselves.
pub(super) fn last_store(m: &Module<'_>, nodes: &[Node], l: usize) -> Option<usize> {
    nodes.iter().rev().find_map(|n| match *n {
        Node::Instr(id) => match m.instr(id) {
            Some(&ir::Op::StoreLocal { local, .. }) if local.0 as usize == l => Some(id.0 as usize),
            _ => None,
        },
        _ => None,
    })
}
