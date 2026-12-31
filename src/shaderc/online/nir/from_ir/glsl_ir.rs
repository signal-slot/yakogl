// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What GLSL IR does before glsl_to_nir and the IR does not keep, marked
//! on the IR values before the walk: the operators the front end lowered
//! ([`operators`]), the source's locals ([`named_locals`]), tree grafting
//! ([`grafts`]), constructors ([`ctors`]), right-hand sides made at their
//! store ([`defer_rhs`]) and saturates ([`saturates`]).

/* the scope this code had in the one file: the parent's imports and items */
use super::super::glsl_const::Locals;
use super::cf::{self, Step};
use super::*;

/// The operations the origin table says the front end lowered: the `fneg`
/// of a subtraction and the `frcp` of a division, each read by that
/// operation alone, are absorbed (their user reads their operand,
/// [`through`]).
pub(super) fn operators(m: &Module<'_>, uses: &[u16], absorbed: &mut [bool]) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        /* a value GLSL drops (statements.rs `dropped`) is made by nobody */
        if uses.get(i) == Some(&0) {
            continue;
        }
        let inner = match (m.origin_of(ValueId(i as u32)), *op) {
            (Some(Origin::Sub), Op::Alu(AluOp::Fadd, s)) => (s[1], AluOp::Fneg),
            /* an int `a - b` (int_bool.rs: `isub`) */
            (Some(Origin::Sub), Op::Alu(AluOp::Iadd, s)) => (s[1], AluOp::Ineg),
            (Some(Origin::Div { literal: None }), Op::Alu(AluOp::Fmul, s)) => (s[1], AluOp::Frcp),
            /* `x--`: the negated one (statements.rs) */
            (Some(Origin::IncDec), Op::Alu(AluOp::Fadd, s))
                if matches!(m.def(s[1].val), Some(Op::Alu(AluOp::Fneg, _))) =>
            {
                (s[1], AluOp::Fneg)
            }
            (Some(Origin::IncDec), Op::Alu(AluOp::Iadd, s))
                if matches!(m.def(s[1].val), Some(Op::Alu(AluOp::Ineg, _))) =>
            {
                (s[1], AluOp::Ineg)
            }
            /* a subtraction of constants the front end folded, as GLSL's
             * constant folding does (`int(-3.0 * 1.0) - i.g` of a const
             * `i`): a constant, nothing absorbed */
            (Some(Origin::Sub | Origin::Div { literal: None }), Op::ConstF32(_) | Op::ConstI32(_)) => continue,
            (Some(Origin::Sub | Origin::Div { literal: None }), _) => {
                return Err(shape("a subtraction or division of another form than the front end's"))
            }
            _ => continue,
        };
        let (s, want) = inner;
        let k = s.val.0 as usize;
        /* `--m` of a whole matrix: GLSL's one `m - 1.0`, whose columns
         * the front end makes as adds of one negated one (locals.rs
         * `MatStep`, `column_op`) */
        let shared = want == AluOp::Fneg && uses.get(k).is_some_and(|&n| n > 1 && n == step_readers(m, s.val));
        if !matches!(m.def(s.val), Some(&Op::Alu(a, _)) if a == want) || (uses.get(k) != Some(&1) && !shared) {
            return Err(shape("a subtraction or division whose negation or reciprocal is shared"));
        }
        absorbed[k] = true;
    }
    Ok(())
}

/// How many of the IR's operations are [`Origin::IncDec`] adds of the
/// negation `neg` as their second operand: the columns of one `--m`
/// ([`operators`]).
pub(super) fn step_readers(m: &Module<'_>, neg: ValueId) -> u16 {
    let mut n = 0u16;
    for (i, op) in m.instrs.iter().enumerate() {
        if let &Op::Alu(AluOp::Fadd, s) = op {
            if s[1].val == neg && s[0].val != neg && m.origin_of(ValueId(i as u32)) == Some(Origin::IncDec) {
                n = n.saturating_add(1);
            }
        }
    }
    n
}

/// The source `s`, which reads an absorbed `fneg` or `frcp` ([`operators`]),
/// as a read of that operation's own operand.
pub(super) fn through(m: &Module<'_>, s: Src) -> Src {
    let Some(&Op::Alu(_, [x, ..])) = m.def(s.val) else { return s };
    Src { val: x.val, swizzle: s.swizzle.map(|c| x.swizzle[c as usize & 3]) }
}

/// What GLSL does to a variable of the source that the IR does not keep,
/// refused by name:
///
/// - A declaration's initializer that is a constant expression becomes the
///   variable's constant initializer (ast_to_hir.cpp:4904), stored at the
///   top of main by nir_lower_variable_initializers, beside the
///   assignment ([`Tx::initializers`]); `x = 1.0;` is the assignment
///   alone. The origin table tells the initializer (`Origin::Init`, a
///   global's `Origin::GlobalInit`, statements.rs); a store of a constant
///   it does not call one (an assignment) is refused. A global's
///   initializer is a global instruction, which GLSL's dead code removal
///   does not reach: a global so stored counts as read.
/// - A local that is never read loses its assignments and its declaration
///   (`do_dead_code_unlinked`, opt_dead_code.cpp:167, through
///   `do_dead_code` :46); the IR keeps the stores.
pub(super) fn named_locals(
    m: &Module<'_>,
    chain: &[Chain],
    roles: &[super::user_calls::Role],
) -> Result<(), PassError> {
    for (l, d) in m.locals.iter().enumerate() {
        /* a matrix's column: the matrix is one variable (locals.rs); an
         * array's slot, of one variable too (aggregates.rs `holders`); a
         * call's variable is no source's (user_calls.rs) */
        if d.name.is_empty()
            || super::locals::matrix_local(m, l).is_some()
            || super::aggregates::local_slot(m, l).is_some()
            || roles.get(l).is_some_and(|r| r.of_call())
        {
            continue;
        }
        /* a local nothing reads, which GLSL removes (statements.rs) */
        let removed = m.instrs.iter().enumerate().any(|(i, op)| {
            matches!(*op, Op::StoreLocal { local, .. } if local.0 as usize == l)
                && matches!(chain.get(i), Some(Chain::Dead | Chain::InitTmp))
        });
        if removed {
            continue;
        }
        let mut read = false;
        let mut stored = false;
        for (i, op) in m.instrs.iter().enumerate() {
            stored |= matches!(*op, Op::StoreLocal { local, .. } if local.0 as usize == l);
            match *op {
                Op::LoadLocal { local, .. } if local.0 as usize == l => read = true,
                /* a global's initializer is a global instruction, which
                 * GLSL's dead code removal does not reach (statements.rs) */
                Op::StoreLocal { local, .. }
                    if local.0 as usize == l
                        && matches!(m.origin_of(ValueId(i as u32)), Some(Origin::GlobalInit { .. })) =>
                {
                    read = true
                }
                _ => {}
            }
        }
        /* a declaration nothing in the program names (`vec4 r;` used after a
         * `return;` only, which the front end drops): GLSL removes it too */
        if !read && stored {
            return Err(shape("a local never read (GLSL's dead code removes its assignments)"));
        }
    }
    Ok(())
}

/// The place of each instruction in the walk `steps`, its first; `u32::MAX`
/// one not in it.
fn places<'a>(m: &Module<'_>, steps: &[Step], arena: &Arena<'a>) -> Result<&'a [u32], PassError> {
    let to = arena.alloc_filled(m.instrs.len(), u32::MAX).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    for (p, step) in steps.iter().enumerate() {
        if let Step::Instr(i) = *step {
            if let Some(t) = to.get_mut(i as usize).filter(|t| **t == u32::MAX) {
                *t = p as u32;
            }
        }
    }
    Ok(to)
}

/// GLSL's `do_tree_grafting` (opt_tree_grafting.cpp), which runs before
/// glsl_to_nir: a local (not a global, :394, [`Module::global_locals`])
/// written whole once and read once (:389-395) has
/// its right-hand side moved to the read (:117-141) unless an assignment
/// between them writes a variable that right-hand side reads (:154-186).
/// Mark the store, the read and the values of the right-hand side, each of
/// which must have no other reader (a GLSL right-hand side is a tree).
///
/// GLSL grafts after it inlined the built-ins (lower_builtins.cpp, then
/// do_common_optimization): a read inside a built-in's argument counts
/// once for each copy the body makes ([`reads_of`]), and a call's
/// expansion and arguments are made inside the call, not marked.
///
/// `steps` is the walk with the basic blocks' edges (cf.rs `cf::steps`):
/// the store and the read must be in one block, the read possibly the
/// condition of the `if` that ends it, read whole (`conds`, cf.rs
/// `cond_marks`).
///
/// A local GLSL grafted already may be read in a later local's
/// right-hand side (`float x = a * 0.2; vec4 g = x * b; p = g;`): the
/// later graft moves that read with its tree, so the earlier right-hand
/// side is made where the later local is read (`nested`, [`Tx::nested`]),
/// and an assignment between the later store and its read must not write
/// a variable either right-hand side reads.
#[allow(clippy::too_many_arguments)]
pub(super) fn grafts<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    nested: &mut ByValue<'a, u32>,
    calls: &[Call],
    steps: &[Step],
    conds: &[u8],
    selects: &[u32],
    roles: &[super::user_calls::Role],
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    let nodes = steps;
    let places = places(m, steps, arena)?;
    let at = |id: usize| places.get(id).filter(|p| **p != u32::MAX).map(|p| *p as usize);
    let locals = Locals::of(m, arena)?;
    let arguments = super::mat_ctor::arguments(m, uses, arena)?;
    /* in the order of the locals' first stores: a local read in a later
     * local's right-hand side is stored before that local, so its graft
     * is marked first and the later one nests it (`nested`), whatever
     * the locals' numbers (an inlined call's `retval` is numbered after
     * the local its call initialises: `float g = func(f);`) */
    let first_stores = m.instrs.iter().enumerate().filter_map(|(i, op)| match *op {
        Op::StoreLocal { local, .. } if locals.stores(local.0).next() == Some(i) => Some(local.0 as usize),
        _ => None,
    });
    for (l, d) in
        first_stores.filter(|&l| l >= usize::from(m.global_locals)).filter_map(|l| Some((l, m.locals.get(l)?)))
    {
        /* a matrix's column is no variable of its own (locals.rs refuses
         * a matrix GLSL grafts); nor is an array's slot, written in part
         * (`whole_variable_written`, opt_tree_grafting.cpp:348-350); a
         * call's variable is NIR's, or GLSL's `_retval` that no assignment
         * writes, and an `out` argument is written by the call
         * (user_calls.rs) */
        /* an output the front end shadows (locals.rs `shadowed_output`)
         * is GLSL's output variable, which it never grafts
         * (opt_tree_grafting.cpp `tree_grafting_basic_block` skips
         * ir_var_shader_out) */
        if super::locals::matrix_local(m, l).is_some()
            || super::locals::shadowed_output(m, l).is_some()
            || super::aggregates::local_slot(m, l).is_some()
            || roles.get(l).is_some_and(|r| *r != super::user_calls::Role::None)
        {
            continue;
        }
        /* the computed scalar of a matrix operation, GLSL's
         * `mat_op_to_vec`, which is made after the grafts */
        if d.name == crate::shaderc::online::ir::MATRIX_SCALAR {
            continue;
        }
        /* an output the source reads back is the output variable itself
         * in GLSL (locals.rs `shadowed_output`), which the graft skips
         * (opt_tree_grafting.cpp:367-372, ir_var_shader_out): the local's
         * one read is the copy at the end of `main`, not made */
        if super::locals::shadowed_output(m, l).is_some() {
            continue;
        }
        let mut store = None;
        let mut stores = 0;
        let mut read = None;
        let mut reads = 0;
        for i in locals.stores(l as u32) {
            stores += 1;
            if matches!(m.instrs[i], Op::StoreLocal { write_mask, .. }
                if write_mask & ((1 << d.ty.comps) - 1) == (1 << d.ty.comps) - 1)
            {
                store = Some(i);
            }
        }
        /* a read GLSL drops (statements.rs) is none */
        for i in locals.loads(l as u32).filter(|&i| chain[i] != Chain::Dead) {
            reads += reads_of(m, chain, calls, i);
            read = Some(i);
        }
        let (Some(s), Some(r), 1, 1) = (store, read, stores, reads) else { continue };
        /* a matrix constructor's temporary of the front end: GLSL has
         * its own temporaries there (mat_ctor.rs) */
        if chain[s] == Chain::Dead {
            continue;
        }
        /* the front end's own copy of a swizzled gradient, no variable of
         * GLSL's (tex.rs `look_ups`) */
        if chain[s] == Chain::Step {
            continue;
        }
        /* a function's `return t`: a bare return value is no place the
         * graft visits (opt_tree_grafting.cpp has no ir_return), the
         * call's `return_tmp` store reads `t` (user_calls.rs) */
        let returned = m.instrs.iter().any(|op| {
            matches!(*op, Op::StoreLocal { local, src, .. }
                if src.val.0 as usize == r && roles.get(local.0 as usize) == Some(&super::user_calls::Role::Return))
        });
        if returned {
            continue;
        }
        /* a read inside an if's condition, not the condition itself
         * (cf.rs `cond_marks`) */
        if conds.get(r) == Some(&cf::IN_COND) {
            continue;
        }
        /* an array's index is no graft site (opt_tree_grafting.cpp
         * :178-300; aggregates.rs) */
        if matches!(chain[r], Chain::Index(_)) {
            continue;
        }
        /* a look-up's argument (the whole of it or inside it), read once:
         * GLSL grafts the right-hand side into the `ir_texture`'s operand
         * (opt_tree_grafting.cpp `visit_enter(ir_texture *)`), which the
         * look-up makes again where it reads it ([`Tx::remake`]); the read
         * stays the argument's ([`Chain::Arg`]). A body's parameter is
         * the next case */
        let mut proj_coord = false;
        let in_look_up = match chain[r] {
            /* a projective form's coordinate is read twice, for the
             * coordinate and the projector, and a shadow look-up's for
             * its comparator (tex.rs) */
            Chain::Arg { call, k } if !calls.iter().any(|c| c.r == call) => {
                let proj = match m.origin_of(ValueId(call)) {
                    Some(Origin::Builtin { id, .. }) => {
                        super::builtin_call::builtin_name(id).unwrap_or("Proj").contains("Proj")
                    }
                    _ => true,
                };
                let tex = matches!(m.instrs.get(call as usize), Some(Op::Tex { .. } | Op::TexSize { .. }));
                let proj = proj || matches!(m.instrs.get(call as usize), Some(Op::Tex { shadow: true, .. }));
                proj_coord = tex && proj && k == 0;
                tex && !(proj && k == 0)
            }
            _ => false,
        };
        /* a read inside a projective or shadow look-up's coordinate: GLSL's inlining
         * puts the argument's expression at each of the body's two reads of
         * `P` (the coordinate `P.xy` and the projector `P.z`,
         * builtin_functions.cpp `_texture` with TEX_PROJECT;
         * opt_function_inlining.cpp:124-125), so the local is read twice
         * and not grafted (opt_tree_grafting.cpp:389-395); it stays a
         * variable */
        if proj_coord {
            continue;
        }
        /* a read inside a built-in body's argument: GLSL's inlining puts
         * the argument itself where the body reads the parameter
         * (`should_replace_variable` is true for a built-in,
         * opt_function_inlining.cpp:124-125), so the read is in the body,
         * and the graft moves the right-hand side there; its place is the
         * innermost call's ([`inner_call`]), and the IR makes the argument
         * again where that is made ([`Tx::remake`]) */
        let in_body = match chain[r] {
            Chain::Arg { call, .. } => calls.iter().any(|c| c.r == call),
            _ => false,
        };
        /* a read the body makes inside its `if` only (faceforward's): GLSL
         * does not graft into an `if`'s condition's operands, nor into its
         * branches ([`builtins::in_if`]); the body reads the variable */
        if in_body && in_if(m, chain, calls, r) {
            continue;
        }
        let in_arg = in_look_up || in_body;
        let arg_refusal = || shape("a local read once, inside a built-in's argument (GLSL grafts it into the body)");
        if matches!(chain[r], Chain::Arg { .. }) && !in_arg {
            return Err(arg_refusal());
        }
        let place = if in_body { inner_call(m, chain, r) } else { r };
        /* not placed in the walk: a look-up's argument is refused; a
         * body's parameter not grafted is read by the body as the
         * variable */
        let (Some(ps), Some(pr)) = (at(s), at(place)) else {
            if in_look_up {
                return Err(arg_refusal());
            }
            continue;
        };
        if pr < ps {
            if in_look_up {
                return Err(arg_refusal());
            }
            continue;
        }
        /* GLSL reads the local inside the tree of its statement, which it
         * evaluates after the statements of every call and assignment in
         * that statement (`vec4(m * n, (g = w).x)`; ast_to_hir emits them
         * first); the IR reads it as the parts come. Its place is the
         * statement's. The front end's own temporary, a computed argument's
         * too, is no variable of GLSL's */
        let own = d.name.is_empty()
            || [crate::shaderc::online::ir::MATRIX_ARG, crate::shaderc::online::ir::MATRIX_SCALAR].contains(&d.name);
        let pr = if in_arg || own { pr } else { at(statement_of(m, chain, selects, r)).map_or(pr, |p| p.max(pr)) };
        let Op::StoreLocal { src, .. } = m.instrs[s] else { continue };
        /* a right-hand side that is a matrix product read by the store
         * alone (`highp vec3 res = a_mat3 * a_coords;` read once): GLSL
         * grafts the product to the read, then flattens it ahead of the
         * statement the read is in ([`whole_product`], [`defer_rhs`]) */
        let whole = whole_product(uses, chain, src.val);
        /* the right-hand side: the stored value and what it is made of,
         * down to the reads; the locals it reads */
        let mut tree = [ValueId(0); 64];
        let mut n = 1;
        tree[0] = src.val;
        let mut k = 0;
        /* what the reads at run-time indices in the tree read */
        let mut indexed = [ValueId(0); 64];
        let mut ni = 0;
        while k < n {
            let v = tree[k];
            k += 1;
            /* a select's operands are in its branches (cf.rs) */
            if selects.contains(&v.0) {
                continue;
            }
            /* a built-in's argument that is a matrix product: a leaf
             * ([`held_product`]) */
            if held_product(m, uses, chain, calls, v) || (whole && v == src.val) {
                continue;
            }
            /* a read at run-time indices, made whole where it is read
             * (aggregates.rs): its compares and selects are none of the
             * tree's; its elements and indices are what it reads */
            if let Some(x) = super::aggregates::index_read_values(m, chain, v, &mut indexed[ni..]) {
                ni += x;
                continue;
            }
            /* a vector's lane at a run-time index: its chain is one read,
             * which makes the index's read itself (lanes.rs) */
            let fits = match super::lanes::lane_operands(m, v) {
                Some((vec, index)) if n < tree.len() && ni < indexed.len() => {
                    tree[n] = vec;
                    n += 1;
                    indexed[ni] = index;
                    ni += 1;
                    true
                }
                Some(_) => false,
                None => match own_index(m, uses, chain, v) {
                    Some(x) if n < tree.len() => {
                        tree[n] = x;
                        n += 1;
                        true
                    }
                    Some(_) => false,
                    None => push_operands(m, v, &mut tree, &mut n),
                },
            };
            if !fits {
                return Err(shape("a grafted right-hand side of more than 64 values"));
            }
        }
        /* another basic block (opt_tree_grafting.cpp:384-398) */
        if nodes[ps + 1..pr].contains(&Step::Edge) {
            continue;
        }
        /* an `if` or a `?:` of constants, whose branch the IR has still
         * when the products are flattened: a product of the right-hand side,
         * or one that reads the local, stays outside */
        if nodes[ps + 1..pr].contains(&Step::Folded)
            && (read_by_product(m, uses, chain, r) || tree[..n].iter().any(|&v| holds_product(m, &locals, chain, v)))
        {
            continue;
        }
        /* a built-in whose value the right-hand side reads in a later block
         * (`refract(i, n, e) * k`): the call is no part of the tree, which
         * reads its `<name>_retval` ([`Chain::Kept`]) */
        let mut stays = [GONE; 8];
        let mut ns = 0;
        for j in 0..n {
            let v = tree[j];
            if v == GONE || !is_built_in(m, v) || matches!(chain[v.0 as usize], Chain::Step | Chain::Arg { .. }) {
                continue;
            }
            if at(v.0 as usize).and_then(|p| nodes.get(p + 1..ps)).is_some_and(|b| b.contains(&Step::Edge)) {
                keep_place(m, v, &mut tree[..n], &mut []);
                *stays.get_mut(ns).ok_or(shape("a grafted right-hand side of more than 8 built-ins that stay"))? = v;
                ns += 1;
            }
        }
        let mut left = 0;
        for j in 0..n {
            if tree[j] != GONE {
                tree[left] = tree[j];
                left += 1;
            }
        }
        n = left;
        /* a read of `x++`'s copy reads the copy, which nothing writes again
         * (statements.rs) */
        let killed = nodes[ps + 1..pr].iter().any(|node| {
            let Step::Instr(id) = *node else { return false };
            let Some(&Op::StoreLocal { local, .. }) = m.instr(IrInstr(id)) else { return false };
            tree[..n].iter().any(|&v| {
                reads_local(m, chain, nested, selects, v, local, 0)
                    || super::vec_mat::reads_local(m, &locals, v, local)
                    || ((held_product(m, uses, chain, calls, v) || (whole && v == src.val))
                        && product_reads_local(m, chain, &locals, v, local))
            }) || indexed[..ni].iter().any(|&v| reads_local(m, chain, nested, selects, v, local, 0))
        });
        if killed {
            if in_look_up {
                return Err(arg_refusal());
            }
            continue;
        }
        /* the vector of a matrix product, read again for each term
         * (mat_vec_chains), of a right-hand side that is a variable's
         * read, whole or its lanes 0 up (not a wider swizzle of it, `v.xyx`
         * of a `vec2`, whose lanes are the local's own): GLSL grafts the dereference, which get_element reads
         * again (lower_mat_op_to_vec.cpp:104-122); the product reads that
         * variable (locals.rs `grafted_vector`) */
        let vector = (0..chain.len()).find(|&k| {
            matches!(chain[k], Chain::Root(_))
                && matches!(m.def(ValueId(k as u32)), Some(&Op::Alu(_, [_, v, _])) if v.val.0 as usize == r)
        });
        if vector.is_some()
            && chain[r] == Chain::Inner
            && n == 1
            && super::matrix::is_stored_lanes_read(m, uses, chain, &m.instrs[s])
        {
            chain[src.val.0 as usize] = Chain::Inner;
            chain[s] = Chain::GraftStore;
            continue;
        }
        for &v in &tree[..n] {
            let i = v.0 as usize;
            if super::int_bool::is_konst(m, v)
                || matches!(chain[i], Chain::Step | Chain::Arg { .. } | Chain::PostCopy)
                || held_product(m, uses, chain, calls, v)
                || (whole && v == src.val)
            {
                continue;
            }
            /* an earlier grafted local's read: its right-hand side moves
             * with this one (the walk makes it at this read, alu.rs), a
             * built-in's argument's too, which the body's read makes
             * again ([`Tx::remake`]; glmark2 cel's `maxNdotL = max(NdotL,
             * 0.0)` read in `mix(.., maxNdotL)`) */
            if uses[i] == 1 && matches!(chain[i], Chain::GraftRead(_)) && nested.get(i).is_none() {
                if nest_depth(nested, i, 0) >= MAX_NEST {
                    return Err(shape("a grafted local nested in more than 16 grafted right-hand sides (not built)"));
                }
                nested.set(arena, i, r as u32).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
                continue;
            }
            if uses[i] != 1 || chain[i] != Chain::No {
                return Err(shape("a grafted right-hand side with a shared value or a matrix product"));
            }
            chain[i] = Chain::Graft(r as u32);
        }
        for v in &stays[..ns] {
            chain[v.0 as usize] = Chain::Kept { store: r as u32 };
        }
        /* the argument's read stays the call's: [`Tx::remake`] makes it
         * as the graft's read where the look-up or the body reads it */
        if in_arg {
            chain[s] = Chain::GraftStore;
            continue;
        }
        /* read by a 32-bit operation of an assignment GLSL's dead code
         * removes: its `lowerp` statement stays and takes the graft
         * (dEQP-GLES2 random.all_features.fragment.22's
         * `ivec3(-9, af, y).yxz * ab * aj - ...;`) */
        if chain[r] == Chain::DeadLowerp {
            chain[s] = Chain::GraftStore;
            chain[r] = Chain::DeadLowerpGraft(s as u32);
            continue;
        }
        /* the vector of a matrix product, whose `mat_op_to_vec` assignment
         * the right-hand side goes to (lower_mat_op_to_vec.cpp:329-354),
         * or a matrix constructor's argument, whose `mat_ctor_vec`'s it
         * goes to (mat_ctor.rs): made there, not at the read */
        let key = match vector {
            Some(root) => Some(root as u32),
            None => arguments[r].then_some(r as u32),
        };
        if let (Chain::Inner, Some(key)) = (chain[r], key) {
            chain[s] = Chain::GraftStore;
            chain[r] = Chain::DeferGraft { graft: Id24::new(s as u32), store: key };
            continue;
        }
        if chain[r] != Chain::No {
            return Err(shape("a grafted local read by a matrix product"));
        }
        chain[s] = Chain::GraftStore;
        chain[r] = Chain::GraftRead(s as u32);
    }
    locals.release(arena);
    // SAFETY: `places` was made here and nothing returned refers to it.
    unsafe { arena.give_back(places) };
    Ok(())
}

/// The store of the statement the value `r` is read in, up its readers: a
/// matrix constructor's for its temporary, and the last lane's of a vector
/// constructor, whose lanes are assigned after all its arguments
/// ([`later_lanes`]). The last value itself when no store reads it (a
/// condition), or when a `?:` does: that is an `if` (cf.rs), which reads its
/// condition ahead of its branches, and each operand in its branch.
fn statement_of(m: &Module<'_>, chain: &[Chain], selects: &[u32], r: usize) -> usize {
    let mut x = r;
    for _ in 0..m.instrs.len() {
        if let Chain::Arg { call, .. } = chain[x] {
            x = call as usize;
            continue;
        }
        let reader = (x + 1..m.instrs.len()).rfind(|&y| {
            let mut reads = false;
            m.instrs[y].for_each_src(|v| reads |= v.val.0 as usize == x);
            reads
        });
        let Some(y) = reader else { return x };
        if selects.contains(&(y as u32)) {
            return x;
        }
        let local = match m.instrs[y] {
            Op::StoreLocal { local, .. } => local,
            Op::StoreOutput { .. } => return y,
            _ => {
                x = y;
                continue;
            }
        };
        let l = local.0 as usize;
        let name = m.locals.get(l).map_or("", |d| d.name);
        let argument = name == crate::shaderc::online::ir::MATRIX_ARG;
        if !(name.is_empty() || argument) || stored_in_two_lists(m, l) {
            return y;
        }
        let load = |i: &usize| matches!(m.instrs[*i], Op::LoadLocal { local: x, .. } if x == local);
        let Some(i) = (y..m.instrs.len()).find(load) else { return y };
        if argument || chain[y] == Chain::Dead || chain[i] == Chain::Inner {
            x = i;
            continue;
        }
        return (y..i).rfind(|&k| matches!(m.instrs[k], Op::StoreLocal { local: x, .. } if x == local)).unwrap_or(y);
    }
    x
}

/// How deep [`grafts`] nests grafted right-hand sides in one another: a
/// read nested deeper is refused. The walk makes a nested right-hand side
/// by recursion (alu.rs) and [`reads_local`] follows the nesting, both on
/// the stack; a chain of copies (`a1 = a0; a2 = a1; ...`) would otherwise
/// nest as deep as the shader is long.
const MAX_NEST: u32 = 16;

/// The levels of grafted right-hand sides at the grafted local's read `i`:
/// its own and, below it, the deepest of the reads nested in it
/// ([`Tx::nested`]), counted to [`MAX_NEST`] at most.
fn nest_depth(nested: &ByValue<'_, u32>, i: usize, depth: u32) -> u32 {
    if depth >= MAX_NEST {
        return MAX_NEST;
    }
    let below =
        nested.rows().iter().filter(|r| r.1 == i as u32).map(|r| nest_depth(nested, r.0 as usize, depth + 1)).max();
    below.unwrap_or(depth + 1)
}

/// The value `v` of a grafted right-hand side is a matrix product
/// ([`Chain::Root`]) that is an argument of a built-in whose body is built
/// (glmark2 build's `vec3 N = normalize(vec3(NormalMatrix * vec4(normal,
/// 1.0)))` read once in `dot(N, L)`).
/// GLSL grafts before it flattens the products (do_tree_grafting in
/// do_common_optimization, then do_mat_op_to_vec, glsl_parser_extras.cpp
/// :2291, :2318): the graft moves the product's read with the right-hand
/// side, and the product is flattened ahead of the statement the read
/// ends in ([`defer_rhs`] gives it that holder). The product is a leaf of
/// the right-hand side; what its vector reads is [`product_reads_local`].
fn arg_product(m: &Module<'_>, chain: &[Chain], calls: &[Call], v: ValueId) -> bool {
    matches!(chain.get(v.0 as usize), Some(Chain::Root(_)))
        && calls.iter().any(|c| m.origin_args_of(c.args).iter().any(|a| a.val == v))
}

/// The value `v` of a grafted right-hand side is a matrix product that is
/// a leaf of it: [`arg_product`], or read once by an operation of it
/// (`vec2 pt = (m * vec3(p, 1.0)).xy / extent;`), flattened as that one.
fn held_product(m: &Module<'_>, uses: &[u16], chain: &[Chain], calls: &[Call], v: ValueId) -> bool {
    whole_product(uses, chain, v) || arg_product(m, chain, calls, v)
}

/// The reads of grafted locals inside the arguments of the look-up or
/// call `v`, and of the calls in them, added to `reads`: they stay the
/// argument's ([`Chain::Arg`]) and are made where it is made again
/// ([`Tx::remake`]).
fn arg_graft_reads(
    m: &Module<'_>,
    chain: &[Chain],
    v: ValueId,
    reads: &mut [ValueId; 64],
    n: &mut usize,
) -> Result<(), PassError> {
    for r in (0..v.0).rev() {
        /* up the calls the value is an argument of */
        let mut at = r;
        while let Some(&Chain::Arg { call, .. }) = chain.get(at as usize) {
            if call == v.0 {
                break;
            }
            at = call;
        }
        if !matches!(chain.get(at as usize), Some(Chain::Arg { .. })) || arg_graft_store(m, chain, ValueId(r)).is_none()
        {
            continue;
        }
        if !reads[..*n].contains(&ValueId(r)) {
            *reads.get_mut(*n).ok_or(shape("a right-hand side of more than 64 grafted locals"))? = ValueId(r);
            *n += 1;
        }
    }
    Ok(())
}

/// The store grafted at the argument's read `v` ([`grafts`]).
fn arg_graft_store(m: &Module<'_>, chain: &[Chain], v: ValueId) -> Option<u32> {
    let Some(&Op::LoadLocal { local, index: None, .. }) = m.def(v) else { return None };
    if !matches!(chain.get(v.0 as usize), Some(Chain::Arg { .. })) {
        return None;
    }
    (0..chain.len())
        .find(|&s| {
            chain[s] == Chain::GraftStore && matches!(m.instrs[s], Op::StoreLocal { local: l, .. } if l == local)
        })
        .map(|s| s as u32)
}

/// The arguments of the look-up `v` as GLSL has them.
fn look_up_args<'m>(m: &Module<'m>, v: ValueId) -> &'m [Src] {
    match m.origin_of(v) {
        Some(Origin::Builtin { args, .. }) => m.origin_args_of(args),
        _ => &[],
    }
}

/// The value `v` stored by a grafted store is a matrix product
/// ([`Chain::Root`]) the store alone reads: `res = m * v;` then `res` read
/// once. do_tree_grafting (do_common_optimization) moves the product to
/// the read before do_mat_op_to_vec flattens it (glsl_parser_extras.cpp
/// :2291, :2318), so it is flattened ahead of the statement the read ends
/// in ([`graft_held_products`] gives it that holder), and the product is
/// the whole right-hand side, a leaf of it.
fn whole_product(uses: &[u16], chain: &[Chain], v: ValueId) -> bool {
    uses.get(v.0 as usize) == Some(&1) && matches!(chain.get(v.0 as usize), Some(Chain::Root(_)))
}

/// The matrix product `v` ([`held_product`]) reads
/// the local `local` in its vector (a constructor's temporary,
/// `vec4(normal, 1.0)`) or in its columns (a matrix local): an assignment
/// to it between the grafted store and its read keeps GLSL from grafting.
/// Read as true past 64 values.
fn product_reads_local(
    m: &Module<'_>,
    chain: &[Chain],
    locals: &Locals<'_>,
    v: ValueId,
    local: crate::shaderc::online::ir::LocalId,
) -> bool {
    if !matches!(m.def(v), Some(&Op::Alu(..))) {
        return true;
    }
    let mut stack = [ValueId(0); 64];
    stack[0] = v;
    let mut sp = 1;
    while sp > 0 {
        sp -= 1;
        match m.def(stack[sp]) {
            Some(&Op::LoadLocal { local: x, .. }) if x == local => return true,
            /* a grafted local's read: its right-hand side's */
            Some(&Op::LoadLocal { local: x, .. }) => {
                let rhs = locals.stores(x.0).find_map(|k| match m.instrs[k] {
                    Op::StoreLocal { src, .. } if chain[k] == Chain::GraftStore => Some(src.val),
                    _ => None,
                });
                if let Some(v) = rhs {
                    if sp == stack.len() {
                        return true;
                    }
                    stack[sp] = v;
                    sp += 1;
                }
            }
            Some(&Op::Alu(a, s)) => {
                for x in &s[..a.arity()] {
                    if sp == stack.len() {
                        return true;
                    }
                    stack[sp] = x.val;
                    sp += 1;
                }
            }
            _ => {}
        }
    }
    false
}

/// The value `v` of a grafted right-hand side reads the local `local`:
/// it is a read of it, or a read of a grafted local whose right-hand side
/// (its values marked [`Chain::Graft`] of that read, and the reads nested
/// in it) does. A local grafted into a built-in's argument keeps its read
/// the argument's ([`Chain::Arg`]) and marks none of the values the body
/// makes again ([`Tx::remake`]), nor does a nested graft mark a read of
/// one: its stored right-hand side is followed instead ([`rhs_reads_local`];
/// `float g = 2.0 - tan(c); float f = atan(atan(g)); float b =
/// asin(sin(f)); c = ...; ... b ...` reads `c` in `b`, which GLSL then does
/// not graft past `c`'s assignment).
#[allow(clippy::too_many_arguments)]
fn reads_local(
    m: &Module<'_>,
    chain: &[Chain],
    nested: &ByValue<'_, u32>,
    selects: &[u32],
    v: ValueId,
    local: crate::shaderc::online::ir::LocalId,
    depth: u32,
) -> bool {
    let i = v.0 as usize;
    if chain[i] == Chain::PostCopy {
        return false;
    }
    let read = match m.def(v) {
        Some(&Op::LoadLocal { local: x, .. }) if x == local => return true,
        Some(&Op::LoadLocal { local: x, .. }) => Some(x),
        _ => None,
    };
    /* the store of a grafted local read here: its graft read's, or the
     * whole store an argument's graft marked (the local has one store) */
    let store = match (chain[i], read) {
        (Chain::GraftRead(s), _) => Some(s as usize),
        (Chain::Arg { .. }, Some(x)) => m.instrs.iter().enumerate().position(|(k, op)| {
            matches!(*op, Op::StoreLocal { local: y, .. } if y == x) && chain[k] == Chain::GraftStore
        }),
        _ => None,
    };
    let Some(store) = store else { return false };
    /* deeper than [`grafts`] nests: read as killed, never as free */
    if depth > MAX_NEST {
        return true;
    }
    if let Some(&Op::StoreLocal { src, .. }) = m.instrs.get(store) {
        if rhs_reads_local(m, chain, nested, selects, src.val, local, depth) {
            return true;
        }
    }
    let inside = |k: u32| reads_local(m, chain, nested, selects, ValueId(k), local, depth + 1);
    (0..chain.len()).any(|k| chain[k] == Chain::Graft(v.0) && inside(k as u32))
        || nested.rows().iter().any(|r| r.1 == v.0 && inside(r.0))
}

/// The right-hand side stored as `root` (its operations down to the reads,
/// as [`grafts`] gathers a tree: a select's operands are in its branches)
/// reads the local `local` ([`reads_local`] of each value). A tree larger
/// than [`grafts`] takes is read as killed, never as free.
#[allow(clippy::too_many_arguments)]
fn rhs_reads_local(
    m: &Module<'_>,
    chain: &[Chain],
    nested: &ByValue<'_, u32>,
    selects: &[u32],
    root: ValueId,
    local: crate::shaderc::online::ir::LocalId,
    depth: u32,
) -> bool {
    let mut tree = [ValueId(0); 64];
    let mut n = 1;
    tree[0] = root;
    let mut k = 0;
    while k < n {
        let v = tree[k];
        k += 1;
        if reads_local(m, chain, nested, selects, v, local, depth + 1) {
            return true;
        }
        if selects.contains(&v.0) {
            continue;
        }
        if !push_operands(m, v, &mut tree, &mut n) {
            return true;
        }
    }
    false
}

/// The value `v` is a matrix product, or the temporary of a `v * m` that
/// each column's dot product is stored to (lower.rs `vec_times_mat`).
fn holds_product(m: &Module<'_>, locals: &Locals<'_>, chain: &[Chain], v: ValueId) -> bool {
    let dot = |s: usize| match m.instrs[s] {
        Op::StoreLocal { src, .. } => {
            matches!(m.def(src.val), Some(Op::Alu(AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, _)))
                && matches!(m.origin_of(src.val), None | Some(Origin::Plain))
        }
        _ => false,
    };
    match m.def(v) {
        Some(Op::LoadLocal { local, index: None, .. }) if m.locals[local.0 as usize].name.is_empty() => {
            locals.stores(local.0).any(dot)
        }
        _ => matches!(chain[v.0 as usize], Chain::Root(_)),
    }
}

/// The read `r` of a local is a matrix product's vector: the one of a
/// `m * v`, or the one each column's dot product of a `v * m` reads.
fn read_by_product(m: &Module<'_>, uses: &[u16], chain: &[Chain], r: usize) -> bool {
    uses[r] > 1
        || (r + 1..chain.len()).any(|k| {
            matches!(chain[k], Chain::Root(_))
                && matches!(m.def(ValueId(k as u32)), Some(&Op::Alu(_, [_, v, _])) if v.val.0 as usize == r)
        })
}

/// The index of the read `v` of a uniform array's element (`u[i]`), when it
/// is this read's alone and no statement is in it: it is evaluated with the
/// element, wherever that is made.
pub(super) fn own_index(m: &Module<'_>, uses: &[u16], chain: &[Chain], v: ValueId) -> Option<ValueId> {
    let Some(&Op::LoadUniformIdx { index, .. }) = m.def(v) else { return None };
    let x = index.val;
    let i = x.0 as usize;
    let own = !super::int_bool::is_konst(m, x)
        && uses.get(i) == Some(&1)
        && matches!(chain.get(i), Some(Chain::No | Chain::GraftRead(_)))
        && !holds_a_statement(m, x, 0);
    own.then_some(x)
}

/// The index `v` holds a look-up or a `?:`, a statement of its own that is
/// made where the IR has it, and so is the index.
fn holds_a_statement(m: &Module<'_>, v: ValueId, depth: u8) -> bool {
    match m.def(v) {
        Some(Op::Tex { .. } | Op::TexSize { .. }) => true,
        Some(&Op::LoadUniformIdx { index, .. }) => depth > 64 || holds_a_statement(m, index.val, depth + 1),
        Some(&Op::Alu(a, s)) => {
            depth > 64
                || cf::select(m, v).is_some()
                || s[..a.arity()].iter().any(|x| holds_a_statement(m, x.val, depth + 1))
        }
        _ => false,
    }
}

/// Adds to the `n` values of `tree` the operands of the operation or the
/// look-up `v` that are no constants and not in it yet; false when they do
/// not fit.
fn push_operands(m: &Module<'_>, v: ValueId, tree: &mut [ValueId; 64], n: &mut usize) -> bool {
    let Some(op @ (Op::Alu(..) | Op::Tex { .. } | Op::TexSize { .. })) = m.def(v) else { return true };
    let mut fits = true;
    op.for_each_src(|x| {
        if super::int_bool::is_konst(m, x.val) || tree[..*n].contains(&x.val) {
            return;
        }
        match tree.get_mut(*n) {
            Some(t) => {
                *t = x.val;
                *n += 1;
            }
            None => fits = false,
        }
    });
    fits
}

/// How many times GLSL reads the value `i`: once, or, inside a built-in's
/// argument, once for each copy of it the body makes (builtins.rs
/// [`builtins::reads`]), of each copy of that call. A call that is a
/// statement of its own ([`builtins::holds_calls`]) is made once.
fn reads_of(m: &Module<'_>, chain: &[Chain], calls: &[Call], i: usize) -> u32 {
    let mut n = 1u32;
    let mut v = i;
    while let Chain::Arg { call, k } = chain[v] {
        let Some(c) = calls.iter().find(|c| c.r == call) else { break };
        /* one read, by its `lowerp` */
        if super::lowerp_args::takes_lowerp(m, c, usize::from(k)) {
            break;
        }
        n *= u32::from(builtins::reads(c.body, usize::from(k)));
        v = call as usize;
        if own_statement(chain, calls, v) {
            break;
        }
    }
    n
}

/// The read at `i`, inside a built-in body's argument, is a parameter's
/// read that a body of its chain of calls makes inside its `if` only
/// ([`builtins::in_if`]).
fn in_if(m: &Module<'_>, chain: &[Chain], calls: &[Call], i: usize) -> bool {
    let mut v = i;
    while let Chain::Arg { call, k } = chain[v] {
        let Some(c) = calls.iter().find(|c| c.r == call) else { break };
        if super::lowerp_args::takes_lowerp(m, c, usize::from(k)) {
            return false;
        }
        if builtins::in_if(c.body, usize::from(k)) {
            return true;
        }
        v = call as usize;
        if own_statement(chain, calls, v) {
            break;
        }
    }
    false
}

/// The call at `v` is a statement of its own ahead of the call whose
/// argument it is in ([`builtins::holds_calls`]).
fn own_statement(chain: &[Chain], calls: &[Call], v: usize) -> bool {
    let Chain::Arg { call, k } = chain[v] else { return false };
    calls.iter().any(|c| c.r == call && builtins::holds_calls(c.body, usize::from(k)))
}

/// The constructors with a constant argument and another one: the stores
/// to a compiler temporary (a local with no name; lower.rs builds a
/// constructor as one masked store per argument and a read) before its
/// first read. ast_function hirs every argument before it assigns the
/// lanes (`process_parameters`, then emit_inline_vector_constructor,
/// ast_function.cpp:1534-1626), so the constant lanes are assigned after
/// the statements of the arguments the IR evaluates ahead of the first
/// other lane (a constructor among them): at the first store of a lane
/// that is no constant ([`Chain::CtorFirst`]).
pub(super) fn ctors(m: &Module<'_>, chain: &mut [Chain], calls: &[Call]) {
    for (l, d) in m.locals.iter().enumerate() {
        if !d.name.is_empty() || stored_in_two_lists(m, l) {
            continue;
        }
        later_lanes(m, chain, calls, l);
        let (mut first, mut consts, mut others) = (None, 0, 0);
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::LoadLocal { local, .. } if local.0 as usize == l => break,
                Op::StoreLocal { local, src, index: None, .. } if local.0 as usize == l => {
                    if super::int_bool::is_konst(m, src.val) {
                        consts += 1;
                    } else {
                        first.get_or_insert(i);
                        others += 1;
                    }
                }
                _ => {}
            }
        }
        let Some(first) = first else { continue };
        let later = matches!(chain[first], Chain::CtorLater { .. });
        if consts == 0 || others == 0 || (chain[first] != Chain::No && !later) {
            continue;
        }
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::LoadLocal { local, .. } if local.0 as usize == l => break,
                Op::StoreLocal { local, src, index: None, .. }
                    if local.0 as usize == l && super::int_bool::is_konst(m, src.val) =>
                {
                    chain[i] = Chain::CtorConst;
                }
                _ => {}
            }
        }
        chain[first] = match chain[first] {
            Chain::CtorLater { last, .. } => Chain::CtorLater { last, first: true },
            _ => Chain::CtorFirst(l as u32),
        };
    }
}

/// The temporary `l` is stored in more than one statement list: the front
/// end's slot of a `?:` or a short circuit with a side effect (lower.rs
/// `Expr::Select`, `short_circuit`), each operand stored in its branch,
/// as ast_to_hir's `conditional_tmp`, `or_tmp` and `and_tmp`
/// (ast_to_hir.cpp:1664-1730, :1985-2010). A constructor's temporary is
/// stored in the one list of its statement.
fn stored_in_two_lists(m: &Module<'_>, l: usize) -> bool {
    fn walk(m: &Module<'_>, nodes: &[Node], l: usize, depth: u32, next: &mut u32, seen: &mut Option<u32>) -> bool {
        let me = *next;
        *next += 1;
        for n in nodes {
            let two = match *n {
                Node::Instr(i) => {
                    let store = matches!(m.instr(i), Some(&Op::StoreLocal { local, .. }) if local.0 as usize == l);
                    store && *seen.get_or_insert(me) != me
                }
                Node::If { then_, else_, .. } => {
                    depth >= 64
                        || walk(m, m.nodes_of(then_), l, depth + 1, next, seen)
                        || walk(m, m.nodes_of(else_), l, depth + 1, next, seen)
                }
                Node::Loop { body, .. } => depth >= 64 || walk(m, m.nodes_of(body), l, depth + 1, next, seen),
                Node::Break | Node::Continue | Node::Return => false,
            };
            if two {
                return true;
            }
        }
        false
    }
    walk(m, m.nodes_of(m.body), l, 0, &mut 0, &mut None)
}

/// The call `c` leaves a statement at its place wherever its value is made:
/// its body's first ([`Call::has_first`]), a `lowerp`, or the
/// `<name>_retval` of a call in an argument that the body reads twice.
fn owns_a_statement(m: &Module<'_>, chain: &[Chain], calls: &[Call], c: &Call) -> bool {
    c.has_first()
        || (0..m.origin_args_of(c.args).len()).any(|k| super::lowerp_args::takes_lowerp(m, c, k))
        || calls.iter().any(|x| {
            matches!(chain[x.r as usize], Chain::Arg { call, k } if call == c.r && builtins::holds_calls(c.body, usize::from(k)))
        })
}

/// The lane stores of the constructor temporary `l` that GLSL makes after
/// the statements of the constructor's later arguments: ast_function hirs
/// every argument first (a constructor among them assigns its own
/// temporary, a `?:` its `conditional_tmp`, `refract` has its `if`) and
/// assigns the lanes after (ast_function.cpp:1534-1626); the front end
/// stores each lane once its argument is made. When another variable's store
/// or a built-in's `if` or a statement of a call's own stands between the temporary's first and last lane
/// that is no constant, each such lane
/// before the last is [`Chain::CtorLater`]. Out of line: [`ctors`] marks `CtorFirst` after
/// it, which this keeps.
fn later_lanes(m: &Module<'_>, chain: &mut [Chain], calls: &[Call], l: usize) {
    let mut last = None;
    for (i, op) in m.instrs.iter().enumerate() {
        match *op {
            Op::LoadLocal { local, .. } if local.0 as usize == l => break,
            Op::StoreLocal { local, src, index: None, .. }
                if local.0 as usize == l && !super::int_bool::is_konst(m, src.val) =>
            {
                last = Some(i)
            }
            _ => {}
        }
    }
    let Some(last) = last else { return };
    let lane = |i: usize| {
        matches!(m.instrs[i], Op::StoreLocal { local, src, index: None, .. }
            if local.0 as usize == l && !super::int_bool::is_konst(m, src.val))
    };
    let Some(first) = (0..last).find(|&i| lane(i)) else { return };
    let other = m.instrs[first + 1..last].iter().any(|op| match *op {
        Op::StoreLocal { local: x, .. } => x.0 as usize != l,
        Op::StoreOutput { .. } => true,
        _ => false,
    }) || (first + 1..last).any(|i| cf::ends_a_block(m, ValueId(i as u32)))
        || calls.iter().any(|c| (first + 1..last).contains(&(c.r as usize)) && owns_a_statement(m, chain, calls, c));
    if !other {
        return;
    }
    /* every lane in order at the last one (GLSL assigns them in order
     * after all the arguments) */
    for i in first..last {
        if lane(i) && chain[i] == Chain::No {
            chain[i] = Chain::CtorLater { last: last as u32, first: false };
        }
    }
}

/// The product `root`'s holder and its place in it ([`Tx::holder`]).
fn hold<'a>(
    holder: &mut ByValue<'a, (u32, u32)>,
    root: usize,
    by: (u32, u32),
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    holder.set(arena, root, by).map_err(|_| PassError::Mali(MaliError::OutOfScratch))
}

/// The matrix products held in the right-hand sides of the grafted
/// locals read in the tree of the store `store` (`reads`, and the grafted
/// reads nested in their right-hand sides), each a built-in's argument
/// [`grafts`] left in place ([`arg_product`]): GLSL flattens them after it
/// grafted, ahead of this statement. Their holder is `store`, in the
/// order of (their reader, their operand); the count of them.
fn graft_held_products<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &[Chain],
    holder: &mut ByValue<'a, (u32, u32)>,
    store: u32,
    reads: &[ValueId],
    arena: &Arena<'a>,
) -> Result<u32, PassError> {
    let mut seen = [ValueId(0); 64];
    let n0 = reads.len().min(seen.len());
    seen[..n0].copy_from_slice(&reads[..n0]);
    let mut n = n0;
    let mut roots = 0;
    let mut j = 0;
    while j < n {
        let g = seen[j].0;
        j += 1;
        /* the product that is the grafted store's whole right-hand side
         * ([`whole_product`]): in the tree where the read is */
        let st = match chain.get(g as usize) {
            Some(&Chain::GraftRead(st)) => Some(st),
            Some(&Chain::DeferGraft { graft, .. }) => Some(graft.get()),
            _ => arg_graft_store(m, chain, ValueId(g)),
        };
        if let Some(st) = st {
            if let Some(&Op::StoreLocal { src, .. }) = m.instr(IrInstr(st)) {
                let i = src.val.0 as usize;
                if whole_product(uses, chain, src.val) && holder.get(i).is_none() {
                    hold(holder, i, (store, g << 2), arena)?;
                    roots += 1;
                }
            }
        }
        for k in 0..chain.len() {
            if chain[k] != Chain::Graft(g) {
                continue;
            }
            let v = ValueId(k as u32);
            arg_graft_reads(m, chain, v, &mut seen, &mut n)?;
            roots += look_up_products(m, chain, holder, store, v, &|_, x| whole_product(uses, chain, x), arena)?;
            let Some(&Op::Alu(a, srcs)) = m.def(ValueId(k as u32)) else { continue };
            for (o, x) in srcs[..a.arity()].iter().enumerate() {
                let i = x.val.0 as usize;
                match chain[i] {
                    Chain::Root(_) if uses[i] == 1 && holder.get(i).is_none() => {
                        hold(holder, i, (store, (k as u32) << 2 | o as u32), arena)?;
                        roots += 1;
                    }
                    Chain::GraftRead(_) if !seen[..n].contains(&x.val) => {
                        if n == seen.len() {
                            return Err(shape("a right-hand side of more than 64 grafted locals"));
                        }
                        seen[n] = x.val;
                        n += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(roots)
}

/// The place ([`graft_held_products`]) of the matrix product `r` of a
/// grafted right-hand side: its reader and the operand, or the grafted
/// local's read when the product is the whole of it.
fn grafted_place(m: &Module<'_>, uses: &[u16], chain: &[Chain], r: usize) -> Option<u32> {
    let whole = whole_product(uses, chain, ValueId(r as u32));
    (r + 1..chain.len()).find_map(|k| match (chain[k], m.instrs[k]) {
        (Chain::Graft(_), Op::Alu(a, srcs)) => {
            let o = srcs[..a.arity()].iter().position(|x| x.val.0 as usize == r)?;
            Some((k as u32) << 2 | o as u32)
        }
        (Chain::Graft(_), Op::Tex { .. } | Op::TexSize { .. }) => {
            in_look_up(m, chain, ValueId(k as u32), ValueId(r as u32)).then_some((k as u32) << 2)
        }
        (Chain::Arg { .. }, Op::LoadLocal { .. }) if whole => {
            let s = arg_graft_store(m, chain, ValueId(k as u32))?;
            matches!(m.instrs[s as usize], Op::StoreLocal { src, .. } if src.val.0 as usize == r)
                .then_some((k as u32) << 2)
        }
        _ => None,
    })
}

/// The read of the `mat_op_to_vec` temporary the store `s` assigns: the
/// computed scalar of a matrix operation (lower.rs `matrix_scalar`), which
/// the operation's columns read (lower_mat_op_to_vec.cpp:329-354 assigns
/// the operands' temporaries in operand order).
fn matrix_scalar(m: &Module<'_>, chain: &[Chain], s: u32) -> Option<u32> {
    let Some(&Op::StoreLocal { local, .. }) = m.instr(IrInstr(s)) else { return None };
    if m.locals.get(local.0 as usize)?.name != crate::shaderc::online::ir::MATRIX_SCALAR {
        return None;
    }
    let reads =
        |i: &usize| chain[*i] == Chain::Inner && matches!(m.instrs[*i], Op::LoadLocal { local: l, .. } if l == local);
    (s as usize + 1..m.instrs.len()).find(reads).map(|i| i as u32)
}

/// The innermost built-in whose argument the value `r` is in: GLSL's graft
/// moves a right-hand side into its statement (`<name>_retval`), and that
/// one's in turn into the next, when no block ends between the two.
fn inner_call(m: &Module<'_>, chain: &[Chain], r: usize) -> usize {
    let mut x = r;
    while let Chain::Arg { call, .. } = chain[x] {
        /* the readers up to the call, the values of its expansion apart */
        let reader = (x + 1..call as usize).find(|&y| {
            let mut reads = false;
            m.instrs[y].for_each_src(|v| reads |= v.val.0 as usize == x);
            reads && chain[y] != Chain::Step
        });
        match reader {
            Some(y) if is_built_in(m, ValueId(y as u32)) => return y,
            Some(y) => x = y,
            None => return call as usize,
        }
    }
    x
}

/// The value `v` is a call to a built-in or a look-up: a statement of its
/// own in ast_to_hir (`<name>_retval`), whatever it is inlined to.
pub(super) fn is_built_in(m: &Module<'_>, v: ValueId) -> bool {
    matches!(m.def(v), Some(Op::Tex { .. } | Op::TexSize { .. }))
        || matches!(m.origin_of(v), Some(Origin::Builtin { .. }))
}

/// An entry [`keep_place`] took out of a list.
const GONE: ValueId = ValueId(u32::MAX);

/// Take `v` and what it is made of out of the values `tree` and the
/// grafted reads `reads` a store makes at its place: they stay at theirs.
fn keep_place(m: &Module<'_>, v: ValueId, tree: &mut [ValueId], reads: &mut [ValueId]) {
    for x in reads.iter_mut().filter(|x| **x == v) {
        *x = GONE;
    }
    let Some(x) = tree.iter_mut().find(|x| **x == v) else { return };
    /* each value leaves the list once, so this ends */
    *x = GONE;
    /* the index of `u[i]`, when it is in the list ([`own_index`]) */
    if let Some(op @ (Op::Alu(..) | Op::Tex { .. } | Op::TexSize { .. } | Op::LoadUniformIdx { .. })) = m.def(v) {
        op.for_each_src(|s| keep_place(m, s.val, tree, reads));
    }
}

/// The matrix products the store `at.0` holds in what stays at the call
/// `at.1` ([`keep_place`]; `value` and `read` say what does): the call's
/// `<name>_retval` is an assignment of its own, ahead of which they are
/// flattened ([`Tx::held_products`]). A call that holds one makes what it is
/// made of after them, as a store does ([`Tx::deferred`]).
fn kept_products(
    m: &Module<'_>,
    chain: &mut [Chain],
    holder: &mut ByValue<'_, (u32, u32)>,
    at: (u32, u32),
    value: &dyn Fn(ValueId) -> bool,
    read: &dyn Fn(ValueId) -> bool,
) {
    let (store, call) = at;
    /* the operation of a grafted right-hand side that reads the grafted
     * local's value `r` in turn (`t1 = k * t0`, `t0` a product) */
    let reader = |chain: &[Chain], r: u32| {
        (r as usize + 1..chain.len()).find(|&k| {
            matches!(chain[k], Chain::Graft(_))
                && matches!(m.instrs.get(k), Some(&Op::Alu(a, srcs)) if srcs[..a.arity()].iter().any(|x| x.val.0 == r))
        })
    };
    let mut held = false;
    for h in holder.values_mut().filter(|h| h.0 == store) {
        /* the operation that reads the product, the grafted read whose
         * right-hand side it is or is in ([`graft_held_products`]), or the
         * call whose argument that is */
        let mut by = h.1 >> 2;
        /* each step goes on to a later value, but for the read a grafted
         * value stands for */
        for _ in 0..chain.len() {
            if value(ValueId(by)) || read(ValueId(by)) {
                break;
            }
            by = match chain.get(by as usize) {
                Some(&(Chain::Graft(g) | Chain::Arg { call: g, .. })) if g != call => g,
                Some(&Chain::GraftRead(_)) => match reader(chain, by) {
                    Some(k) => k as u32,
                    None => break,
                },
                _ => break,
            };
        }
        if by == call
            || matches!(chain.get(by as usize), Some(&Chain::Arg { call: c, .. }) if c == call)
            || value(ValueId(by))
            || read(ValueId(by))
        {
            h.0 = call;
            held = true;
        }
    }
    if !held {
        return;
    }
    for (k, c) in chain.iter_mut().enumerate().filter(|(k, _)| *k != call as usize) {
        match *c {
            Chain::No if value(ValueId(k as u32)) => *c = Chain::Defer(call),
            Chain::GraftRead(graft) if read(ValueId(k as u32)) => {
                *c = Chain::DeferGraft { graft: Id24::new(graft), store: call }
            }
            _ => {}
        }
    }
}

/// The value `x` is read by the arguments of the look-up `v`: one of them, or
/// an operand of an operation made with them.
fn in_look_up(m: &Module<'_>, chain: &[Chain], v: ValueId, x: ValueId) -> bool {
    matches!(m.def(v), Some(Op::Tex { .. } | Op::TexSize { .. }))
        && (look_up_args(m, v).iter().any(|a| a.val == x)
            || m.instrs[..v.0 as usize].iter().enumerate().any(|(i, op)| {
                matches!(chain[i], Chain::Arg { call, .. } if call == v.0)
                    && matches!(op, Op::Alu(a, srcs) if srcs[..a.arity()].iter().any(|s| s.val == x))
            }))
}

/// The matrix products inside the arguments of the look-up `v`, flattened
/// ahead of the statement `key` when the visitor leaves the look-up: `key` is
/// their holder. The count of them; none when `v` is no look-up.
fn look_up_products<'a>(
    m: &Module<'_>,
    chain: &[Chain],
    holder: &mut ByValue<'a, (u32, u32)>,
    key: u32,
    v: ValueId,
    root: &dyn Fn(&[Chain], ValueId) -> bool,
    arena: &Arena<'a>,
) -> Result<u32, PassError> {
    if !matches!(m.def(v), Some(Op::Tex { .. } | Op::TexSize { .. })) {
        return Ok(0);
    }
    let mut roots = 0;
    for r in 0..v.0 {
        let x = ValueId(r);
        if holder.get(r as usize).is_some() || !root(chain, x) {
            continue;
        }
        if in_look_up(m, chain, v, x) {
            hold(holder, r as usize, (key, v.0 << 2), arena)?;
            roots += 1;
        }
    }
    Ok(roots)
}

/// The operands of the value `v` in a statement's tree: an operation's, and
/// the index of a uniform array's element (`u[i]`), which is evaluated with
/// it.
fn tree_operands<'m>(m: &'m Module<'_>, v: ValueId) -> &'m [Src] {
    match m.def(v) {
        Some(Op::Alu(a, srcs)) => &srcs[..a.arity()],
        Some(Op::LoadUniformIdx { index, .. }) => core::slice::from_ref(index),
        _ => &[],
    }
}

/// What the values `tree` of the statement `key` are made of, each read by
/// it alone, added to them; the reads of grafted locals among them added to
/// `reads`; the matrix products among them get `key` as their holder. The
/// count of those.
#[allow(clippy::too_many_arguments)]
fn operands_of<'a>(
    m: &Module<'_>,
    holder: &mut ByValue<'a, (u32, u32)>,
    selects: &[u32],
    key: u32,
    (tree, n): (&mut [ValueId; 64], &mut usize),
    (reads, nr): (&mut [ValueId; 64], &mut usize),
    chain: &[Chain],
    own: &dyn Fn(&[Chain], ValueId) -> bool,
    root: &dyn Fn(&[Chain], ValueId) -> bool,
    arena: &Arena<'a>,
) -> Result<u32, PassError> {
    let mut roots = 0;
    let mut k = 0;
    while k < *n {
        /* a select's operands are in its branches (cf.rs) */
        if selects.contains(&tree[k].0) {
            k += 1;
            continue;
        }
        arg_graft_reads(m, chain, tree[k], reads, nr)?;
        for (o, x) in tree_operands(m, tree[k]).iter().enumerate() {
            if matches!(chain[x.val.0 as usize], Chain::GraftRead(_)) && !reads[..*nr].contains(&x.val) {
                if *nr == reads.len() {
                    return Err(shape("a right-hand side of more than 64 grafted locals"));
                }
                reads[*nr] = x.val;
                *nr += 1;
            }
            if root(chain, x.val) && holder.get(x.val.0 as usize).is_none() {
                hold(holder, x.val.0 as usize, (key, tree[k].0 << 2 | o as u32), arena)?;
                roots += 1;
            } else if own(chain, x.val) && !tree[..*n].contains(&x.val) {
                if *n == tree.len() {
                    return Err(shape("a right-hand side of more than 64 values"));
                }
                tree[*n] = x.val;
                *n += 1;
            }
        }
        roots += look_up_products(m, chain, holder, key, tree[k], root, arena)?;
        k += 1;
    }
    Ok(roots)
}

/// The products the built-in `call` that stays at its place reads
/// ([`Chain::Kept`]): an assignment of its own holds them, and makes what it
/// is made of after them.
#[allow(clippy::too_many_arguments)]
fn held_by_call<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    holder: &mut ByValue<'a, (u32, u32)>,
    selects: &[u32],
    call: u32,
    own: &dyn Fn(&[Chain], ValueId) -> bool,
    root: &dyn Fn(&[Chain], ValueId) -> bool,
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    let (mut tree, mut n) = ([ValueId(call); 64], 1);
    let (mut reads, mut nr) = ([ValueId(0); 64], 0);
    let mut roots =
        operands_of(m, holder, selects, call, (&mut tree, &mut n), (&mut reads, &mut nr), chain, own, root, arena)?;
    roots += graft_held_products(m, uses, chain, holder, call, &reads[..nr], arena)?;
    if roots == 0 {
        return Ok(());
    }
    for v in &tree[1..n] {
        chain[v.0 as usize] = Chain::Defer(call);
    }
    for r in &reads[..nr] {
        if let Chain::GraftRead(graft) = chain[r.0 as usize] {
            chain[r.0 as usize] = Chain::DeferGraft { graft: Id24::new(graft), store: call };
        }
    }
    Ok(())
}

/// The innermost statement ahead of a built-in's own that the value `v` is
/// read in, `v` being in one of the built-in's arguments: a call in the
/// argument that is assigned to its `<name>_retval` ([`Tx::retval_args`]),
/// or the argument that a `lowerp` takes ([`Tx::lowerp_args`]), or the first
/// statement of the built-in's own body ([`Tx::first_statement`]). The value
/// that statement assigns; none when `v` is read in the tree of a store or
/// of a built-in that stays at its place.
fn argument_statement(
    m: &Module<'_>,
    chain: &[Chain],
    (calls, looks, ahead): (&[Call], &[super::tex::LookUp], &[u32]),
    v: u32,
) -> Option<u32> {
    let mut x = v;
    /* each step goes on to a later value, but for the read a grafted value
     * stands for */
    for _ in 0..chain.len() {
        x = match *chain.get(x as usize)? {
            /* made at its own place ([`arguments_of_a_later_block`]) */
            Chain::Arg { .. } if ahead.contains(&x) => return Some(x),
            Chain::Arg { call, k } => {
                let c = calls.iter().find(|c| c.r == call);
                let lowerp = c.is_some_and(|c| super::lowerp_args::takes_lowerp(m, c, usize::from(k)));
                /* one that is made again at each read is no statement
                 * ([`Tx::calls_of`]) */
                let made_once = calls.iter().any(|c| c.r == x)
                    || matches!(m.def(ValueId(x)), Some(Op::Tex { .. } | Op::TexSize { .. }));
                if made_once && is_built_in(m, ValueId(x)) {
                    let each = match c {
                        Some(c) => !lowerp && builtins::holds_calls(c.body, usize::from(k)),
                        None => k == 0 && looks.iter().any(|l| l.r == call && l.reads_twice()),
                    };
                    if each || (x..call).any(|y| cf::ends_a_block(m, ValueId(y))) {
                        return Some(x);
                    }
                }
                if lowerp {
                    return Some(m.origin_args_of(c?.args).get(usize::from(k))?.val.0);
                }
                /* the call's own first statement ([`Tx::first_statement`]) */
                if c.is_some_and(|c| c.has_first()) {
                    return Some(call);
                }
                call
            }
            Chain::Graft(read) => read,
            Chain::GraftRead(_) | Chain::DeferGraft { .. } => (x + 1..chain.len() as u32).find(|&k| {
                matches!(chain[k as usize], Chain::Graft(_))
                    && matches!(m.instrs.get(k as usize), Some(&Op::Alu(a, srcs)) if srcs[..a.arity()].iter().any(|s| s.val.0 == x))
            })?,
            _ => return None,
        };
    }
    None
}

/// The value of an argument of the look-up `v` that reads the product `r`:
/// the look-up is the place of every product in its arguments
/// ([`operands_of`]). None when `v` is no look-up, or reads `r` itself.
fn look_up_reader(m: &Module<'_>, chain: &[Chain], v: u32, r: usize) -> Option<u32> {
    if !matches!(m.def(ValueId(v)), Some(Op::Tex { .. } | Op::TexSize { .. })) {
        return None;
    }
    (r as u32 + 1..v).find(|&i| {
        matches!(chain.get(i as usize), Some(&Chain::Arg { call, .. }) if call == v)
            && matches!(m.def(ValueId(i)), Some(&Op::Alu(a, srcs)) if srcs[..a.arity()].iter().any(|x| x.val.0 as usize == r))
    })
}

/// GLSL IR evaluates an assignment's right-hand side, a tree, inside the
/// assignment; the front end computes a constructor's arguments first and
/// stores them after (lower.rs `constructor`), so an argument can
/// come ahead of an earlier argument's store. The right-hand side of a
/// store (its value and what that is made of, each read by it alone) that
/// starts ahead of the previous store is made at its store, in its order,
/// the grafted locals' reads in it with it ([`Chain::DeferGraft`]): GLSL
/// grafts a local's right-hand side into the argument, which is evaluated
/// at its store (`float s = a.x + a.y; float r = a.z * a.w; vec4(s, r,
/// ..)` computes `a.z * a.w` after the store of `s`). A local read in the
/// moved tree that a store in between writes is refused.
///
/// A matrix product in a right-hand side is flattened into its own
/// assignment right before the statement (`do_expression_flattening`,
/// lower_mat_op_to_vec.cpp:96, ir_expression_flattening.cpp:62-79), so
/// after the assignments the IR puts between the product and its store (a
/// constructor's): the store is its holder, and a store that holds one has
/// its whole right-hand side made at it. The flattening visitor handles an
/// expression's operands when it leaves the expression, in operand order
/// (ir_rvalue_visitor.cpp `visit_leave`), so the products of one statement
/// are flattened in the order of (their parent's place in the tree, their
/// operand), the parent being the operation that reads the product or the
/// assignment. A product's vector that is not a variable's read is made in
/// the product's own `mat_op_to_vec` assignment ([`Chain::DeferVec`]).
///
/// `steps` is the walk in glsl_to_nir's order (cf.rs `cf::steps`); an
/// edge of a basic block counts as a statement: a value of a store's tree
/// made before an `if` or a loop the store follows is made at the store.
pub(super) fn defer_rhs<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    holder: &mut ByValue<'a, (u32, u32)>,
    steps: &[Step],
    selects: &[u32],
    (calls, looks, ahead): (&[Call], &[super::tex::LookUp], &[u32]),
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    let nodes = steps;
    let places = places(m, steps, arena)?;
    let at = |id: u32| match cf::picked(id) {
        Some(x) => nodes.iter().position(|s| *s == Step::Pick(x)).unwrap_or(usize::MAX),
        None => places.get(id as usize).filter(|p| **p != u32::MAX).map_or(usize::MAX, |p| *p as usize),
    };
    let own = |chain: &[Chain], v: ValueId| {
        uses.get(v.0 as usize) == Some(&1)
            && chain[v.0 as usize] == Chain::No
            && matches!(
                m.def(v),
                Some(
                    Op::Alu(..)
                        | Op::LoadUniform { .. }
                        | Op::LoadUniformIdx { .. }
                        | Op::LoadInput { .. }
                        | Op::LoadLocal { index: None, .. }
                        | Op::Tex { .. }
                        | Op::TexSize { .. }
                )
            )
    };
    let root = |chain: &[Chain], v: ValueId| {
        uses.get(v.0 as usize) == Some(&1) && matches!(chain[v.0 as usize], Chain::Root(_))
    };
    /* the products in the right-hand sides grafted into a product's vector
     * or a constructor's argument ([`grafts`]): flattened ahead of the
     * assignment that takes the right-hand side */
    for r in 0..chain.len() {
        if let Chain::DeferGraft { store, .. } = chain[r] {
            graft_held_products(m, uses, chain, holder, store, &[ValueId(r as u32)], arena)?;
        }
    }
    /* a built-in a grafted right-hand side left at its place ([`grafts`]):
     * an assignment of its own, which holds the products it reads */
    for c in 0..chain.len() {
        if !matches!(chain[c], Chain::Kept { .. }) {
            continue;
        }
        held_by_call(m, uses, chain, holder, selects, c as u32, &own, &root, arena)?;
    }
    let mut prev = None;
    for (p, node) in nodes.iter().enumerate() {
        /* the statement, and the value it assigns */
        let (id, src) = match *node {
            Step::Edge | Step::Folded => {
                prev = Some(p);
                continue;
            }
            Step::Instr(id) => match m.instrs.get(id as usize) {
                Some(&Op::StoreLocal { src, index: None, .. }) | Some(&Op::StoreOutput { src, .. })
                    if !matches!(chain[id as usize], Chain::GraftStore | Chain::CtorConst) =>
                {
                    (IrInstr(id), src.val)
                }
                _ => continue,
            },
            Step::Pick(x) => (IrInstr(cf::pick_id(x)), ValueId(x)),
        };
        let mut tree = [ValueId(0); 64];
        let mut n = 0;
        let mut roots = 0;
        /* the grafted locals' reads in it ([`Chain::GraftRead`]), which
         * stand for their right-hand sides */
        let mut reads = [ValueId(0); 64];
        let mut nr = 0;
        let graft_read = |chain: &[Chain], v: ValueId| matches!(chain[v.0 as usize], Chain::GraftRead(_));
        if graft_read(chain, src) {
            reads[0] = src;
            nr = 1;
        }
        if own(chain, src) {
            tree[0] = src;
            n = 1;
        } else if root(chain, src) {
            hold(holder, src.0 as usize, (id.0, id.0 << 2), arena)?;
            roots += 1;
        }
        roots += operands_of(
            m,
            holder,
            selects,
            id.0,
            (&mut tree, &mut n),
            (&mut reads, &mut nr),
            chain,
            &own,
            &root,
            arena,
        )?;
        roots += graft_held_products(m, uses, chain, holder, id.0, &reads[..nr], arena)?;
        let ahead = prev.is_some_and(|prev| tree[..n].iter().chain(&reads[..nr]).any(|v| at(v.0) < prev));
        /* a constructor's lane made with its last store ([`ctors`]): its
         * right-hand side goes with it, past the statements in between */
        let (later, upto) = match chain.get(id.0 as usize) {
            Some(&(Chain::CtorLater { last, .. } | Chain::CtorTail(last))) => (true, at(last)),
            /* the last lane, which the earlier ones are made ahead of */
            _ => (
                matrix_scalar(m, chain, id.0).is_some()
                    || chain
                        .iter()
                        .any(|c| matches!(*c, Chain::CtorLater { last, .. } | Chain::CtorTail(last) if last == id.0)),
                p,
            ),
        };
        if ahead || later || roots > 0 {
            /* a local the moved tree reads (a grafted right-hand side's
             * included) that a store between the read and this store
             * writes: GLSL reads it after that store, where the IR has
             * the older value, and does not graft a right-hand side
             * across it (`float x = t.x; vec4(x, (t = u).y, ..)`) */
            let stored_between = |v: ValueId| {
                let Some(&Op::LoadLocal { local, .. }) = m.def(v) else { return false };
                /* an assignment's value (`f(g = x, --g)`): GLSL reads its
                 * own `assignment_tmp` (ast_to_hir.cpp `do_assignment`),
                 * which no later store writes ([`statements::assign_values`]) */
                if m.origin_of(v) == Some(Origin::AssignValue) {
                    return false;
                }
                let between = nodes.get(at(v.0).saturating_add(1)..upto).unwrap_or(&[]);
                between.iter().any(|node| match *node {
                    Step::Instr(x) => {
                        matches!(m.instr(IrInstr(x)), Some(&Op::StoreLocal { local: l, .. }) if l == local)
                    }
                    Step::Edge | Step::Folded | Step::Pick(_) => false,
                })
            };
            let graft_stored = reads[..nr]
                .iter()
                .any(|&r| (0..chain.len()).any(|k| chain[k] == Chain::Graft(r.0) && stored_between(ValueId(k as u32))));
            /* a built-in ahead of a call or a `?:` of the same expression
             * (`pow(x, y) * f(z)`): its `<name>_retval` is assigned in the
             * block the call ends, so it is not grafted into this tree,
             * which reads the variable ([`Chain::Kept`]) */
            let mut stays = [GONE; 64];
            for j in 0..n {
                let v = tree[j];
                let between = nodes.get(at(v.0).saturating_add(1)..upto).unwrap_or(&[]);
                if is_built_in(m, v) && between.contains(&Step::Edge) {
                    let (whole, whole_reads) = (tree, reads);
                    keep_place(m, v, &mut tree[..n], &mut reads[..nr]);
                    stays[j] = v;
                    kept_products(
                        m,
                        chain,
                        holder,
                        (id.0, v.0),
                        &|x| (0..n).any(|k| whole[k] == x && tree[k] == GONE),
                        &|x| (0..nr).any(|k| whole_reads[k] == x && reads[k] == GONE),
                    );
                }
            }
            /* a look-up is a built-in call: ast_to_hir makes it a
             * statement of its own, and after the inlining its
             * `texture_retval` is grafted into this tree
             * (opt_tree_grafting.cpp) unless a store between writes a
             * local its arguments read; then it stays at its place, as
             * the IR has it */
            let tex_stored = |v: ValueId| {
                let between = nodes.get(at(v.0).saturating_add(1)..upto).unwrap_or(&[]);
                (0..m.instrs.len()).any(|i| {
                    let Op::LoadLocal { local, .. } = m.instrs[i] else { return false };
                    let mut x = i;
                    let inside = loop {
                        match chain[x] {
                            Chain::Arg { call, .. } if call == v.0 => break true,
                            Chain::Arg { call, .. } => x = call as usize,
                            _ => break false,
                        }
                    };
                    inside
                        && between.iter().any(|node| {
                            matches!(*node, Step::Instr(y)
                                if matches!(m.instr(IrInstr(y)), Some(&Op::StoreLocal { local: l, .. }) if l == local))
                        })
                })
            };
            for (list, len) in [(&mut tree, &mut n), (&mut reads, &mut nr)] {
                let mut kept = 0;
                for j in 0..*len {
                    if list[j] != GONE {
                        list[kept] = list[j];
                        kept += 1;
                    }
                }
                *len = kept;
            }
            let mut j = 0;
            while j < n {
                if matches!(m.def(tree[j]), Some(Op::Tex { .. } | Op::TexSize { .. })) && tex_stored(tree[j]) {
                    n -= 1;
                    tree[j] = tree[n];
                } else {
                    j += 1;
                }
            }
            if graft_stored || tree[..n].iter().any(|&v| stored_between(v)) {
                return Err(shape(
                    "a right-hand side the IR computes ahead of a store to a local it reads (GLSL reads the \
                     local after that store and grafts nothing across it)",
                ));
            }
            for v in &tree[..n] {
                chain[v.0 as usize] = Chain::Defer(id.0);
            }
            for v in stays.iter().filter(|v| **v != GONE) {
                chain[v.0 as usize] = Chain::Kept { store: id.0 };
            }
            for r in &reads[..nr] {
                let Chain::GraftRead(graft) = chain[r.0 as usize] else { continue };
                chain[r.0 as usize] = Chain::DeferGraft { graft: Id24::new(graft), store: id.0 };
            }
        }
        prev = Some(p);
    }
    /* the scalar of a matrix operation is assigned after the temporaries of
     * the operands before it: by the operation (locals.rs `flatten`) */
    for s in 0..chain.len() {
        if let Some(read) = matrix_scalar(m, chain, s as u32) {
            chain[s] = Chain::Defer(read);
        }
    }
    /* each product's vector, when it is not read again per term: its
     * values, and the products and the grafted locals' reads in it. A
     * built-in ahead of a block's end stays at its place, as in a store's
     * tree. A product's holder is a later value: from the last one */
    for r in (0..chain.len()).rev() {
        if !matches!(chain[r], Chain::Root(_)) {
            continue;
        }
        let Some(&Op::Alu(_, [_, v, _])) = m.def(ValueId(r as u32)) else { continue };
        /* read by the product's terms alone (mat_vec_chains) */
        if chain[v.val.0 as usize] != Chain::No || !matches!(m.def(v.val), Some(Op::Alu(..))) {
            continue;
        }
        let statement = {
            let of = |r: usize| holder.get(r).map(|h| h.0);
            let mut h = of(r);
            while let Some(p) = h.filter(|&p| matches!(chain.get(p as usize), Some(Chain::Root(_)))) {
                h = of(p as usize);
            }
            h.map_or(0, at)
        };
        let stays = |v: ValueId| {
            is_built_in(m, v)
                && nodes.get(at(v.0).saturating_add(1)..statement).is_some_and(|b| b.contains(&Step::Edge))
        };
        if stays(v.val) {
            chain[v.val.0 as usize] = Chain::Kept { store: r as u32 };
            held_by_call(m, uses, chain, holder, selects, v.val.0, &own, &root, arena)?;
            continue;
        }
        let mut tree = [ValueId(0); 64];
        tree[0] = v.val;
        let mut n = 1;
        let mut k = 0;
        while k < n {
            /* the grafted locals' reads in a call's arguments */
            let mut reads = [ValueId(0); 64];
            let mut nr = 0;
            arg_graft_reads(m, chain, tree[k], &mut reads, &mut nr)?;
            graft_held_products(m, uses, chain, holder, r as u32, &reads[..nr], arena)?;
            for (o, x) in tree_operands(m, tree[k]).iter().enumerate() {
                let i = x.val.0 as usize;
                if root(chain, x.val) && holder.get(i).is_none() {
                    hold(holder, i, (r as u32, tree[k].0 << 2 | o as u32), arena)?;
                } else if let Chain::GraftRead(graft) = chain[i] {
                    chain[i] = Chain::DeferGraft { graft: Id24::new(graft), store: r as u32 };
                    graft_held_products(m, uses, chain, holder, r as u32, &[x.val], arena)?;
                } else if own(chain, x.val) && stays(x.val) {
                    chain[i] = Chain::Kept { store: r as u32 };
                    held_by_call(m, uses, chain, holder, selects, x.val.0, &own, &root, arena)?;
                } else if own(chain, x.val) && !tree[..n].contains(&x.val) {
                    if n == tree.len() {
                        return Err(shape("a right-hand side of more than 64 values"));
                    }
                    tree[n] = x.val;
                    n += 1;
                }
            }
            k += 1;
        }
        for v in &tree[..n] {
            chain[v.0 as usize] = Chain::DeferVec(r as u32);
        }
    }
    /* a product read in a statement of its own that an argument is made in
     * is flattened ahead of that one ([`argument_statement`]) */
    for r in 0..chain.len() {
        if !matches!(chain[r], Chain::Root(_)) {
            continue;
        }
        /* one in no assignment's tree (a condition's) may have such a
         * statement too */
        let Some(place) = holder.get(r).map(|h| h.1).or_else(|| grafted_place(m, uses, chain, r)) else { continue };
        let reader = look_up_reader(m, chain, place >> 2, r).unwrap_or(place >> 2);
        if let Some(x) = argument_statement(m, chain, (calls, looks, ahead), reader) {
            hold(holder, r, (x, place), arena)?;
        }
    }
    for r in 0..chain.len() {
        if !matches!(chain[r], Chain::Root(_)) {
            continue;
        }
        /* the vector of another product: built by it ([`Tx::mat_vec`]) */
        let inner = (0..chain.len()).any(|k| {
            matches!(chain[k], Chain::Root(_))
                && matches!(m.def(ValueId(k as u32)), Some(&Op::Alu(_, [_, v, _])) if v.val.0 as usize == r)
        });
        if holder.get(r).is_none() && !inner {
            return Err(shape("a matrix product outside an assignment's tree (a shared or grafted value)"));
        }
    }
    // SAFETY: `places` was made here and nothing returned refers to it.
    unsafe { arena.give_back(places) };
    Ok(())
}

/// [`saturates`]'s refusal of the four rules not built.
const SAT_OF_MIN_OR_MAX: &str =
    "a min of a max with constants that GLSL's opt_algebraic makes sat(min(x, b)) or sat(max(x, b)) (not built yet)";
/// [`saturates`]'s refusal of constants no rule takes.
const NO_SAT_RULE: &str =
    "a min of a max with constants no saturate rule takes (GLSL's do_minmax_prune may drop an operand; not modelled)";

/// GLSL's opt_algebraic makes a min of a max with constants a saturate
/// (opt_algebraic.cpp:286-356, in `do_common_optimization`,
/// glsl_parser_extras.cpp:2602-2605): for `min(max(x, y), c)` or
/// `max(min(x, y), c)`, either operand order, `c` a constant (`op_const`,
/// :259-261) and `y` a literal (`as_constant`, :303-316), the first of its
/// rules that holds, `x` and `y` taken in the inner operation's operand
/// order. Ported: `min(max(x, 0.0), 1.0)` and `max(min(x, 1.0), 0.0)` are
/// `sat(x)` (:319-329; `is_zero` and `is_one` of every lane, ir.cpp
/// :1545-1621), [`Sat`]; the other four rules (`sat(min(x, b))`,
/// `sat(max(x, b))`, :331-353) and the constants no rule takes are refused,
/// and so are the shapes where the IR does not say what GLSL sees:
///
/// - an assignment to an invariant variable is skipped (:79-90), and
///   `propagate_invariance` (glsl_parser_extras.cpp:2597, :2612) makes the
///   variables an invariant one reads invariant: a stage with an invariant
///   output is outside the class ([`scope::owns`]);
/// - `do_minmax_prune` runs first (:2603) and drops an operand of a tree
///   of mins and maxes whose constant ranges say it is redundant
///   (opt_minmax.cpp:356-487). For `min(max(x, 0.0), 1.0)` alone the
///   ranges `[0, inf)` and `[1, 1]` overlap and nothing is dropped; an `x`
///   that is a min or max itself, or a min or max reading the result,
///   joins the tree and is refused;
/// - the inner operation read through a swizzle (no `ir_expression` then,
///   :261, :295-298), by another reader, or through a grafted local
///   (grafted before the rule runs, :2602).
pub(super) fn saturates<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &[Chain],
    calls: &[Call],
    sat: &mut ByValue<'a, Sat>,
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    let literal = |x: Src| matches!(m.def(x.val), Some(Op::ConstF32(_)));
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        let Op::Alu(a @ (AluOp::Fmin | AluOp::Fmax), s) = m.instrs[i] else { continue };
        /* a built-in's expansion, or a call whose body is built
         * (builtins.rs: clamp's saturate is its own) */
        if chain[i] == Chain::Step || calls.iter().any(|c| c.r == v.0 && c.body != builtins::Body::Opcode) {
            continue;
        }
        /* a lowered min or max reads its constants through `f2fmp`
         * (from_ir/precision.rs `param_src`), no constant to GLSL's
         * opt_algebraic (Mesa's print of a mediump `min(max(v, 0.0),
         * 1.0)`: `fmax` and `fmin`) */
        if m.prec_of(v) == crate::shaderc::online::ir::Prec::Medium {
            continue;
        }
        let w = usize::from(width(m, v).clamp(1, 4));
        /* whether every lane literal `x` gives over the operation's lanes
         * holds `f`; false for no literal */
        let every = |x: Src, f: &dyn Fn(f32) -> bool| match m.def(x.val) {
            Some(&Op::ConstF32(b)) => x.swizzle[..w].iter().all(|&c| f(f32::from_bits(b[c as usize & 3]))),
            _ => false,
        };
        let cond = if a == AluOp::Fmin { AluOp::Fmax } else { AluOp::Fmin };
        for op in 0..2 {
            let (inner, c) = (s[op], s[1 - op]);
            if !literal(c) {
                continue;
            }
            /* a local GLSL grafts first (`float t = max(x, 0.0); min(t,
             * 1.0)`): its right-hand side is made at the read */
            if let Chain::GraftRead(st) = chain[inner.val.0 as usize] {
                if let Some(&Op::StoreLocal { src, .. }) = m.instr(IrInstr(st)) {
                    if matches!(m.def(src.val), Some(&Op::Alu(o, t)) if o == cond && (literal(t[0]) || literal(t[1]))) {
                        return Err(shape(
                            "a min of a max with constants through a grafted local (GLSL's opt_algebraic may make it \
                             a saturate)",
                        ));
                    }
                }
            }
            let Some(&Op::Alu(o, t)) = m.def(inner.val) else { continue };
            if o != cond || !(literal(t[0]) || literal(t[1])) {
                continue;
            }
            /* the first rule that holds (:316-353), x = t[k], y = t[1 - k]:
             * Some(x) for sat(x), None for a sat(min) or sat(max) */
            let mut rule = None;
            for k in 0..2 {
                let (x, y) = (t[k], t[1 - k]);
                if !literal(y) {
                    continue;
                }
                let (zero, one) = (|l: f32| l == 0.0, |l: f32| l == 1.0);
                let (sat_x, sat_op) = if a == AluOp::Fmin {
                    (
                        every(y, &zero) && every(c, &one),
                        (every(y, &zero) && every(c, &|l| l < 1.0)) || (every(y, &|l| l > 0.0) && every(c, &one)),
                    )
                } else {
                    (
                        every(y, &one) && every(c, &zero),
                        (every(y, &|l| l < 1.0) && every(c, &zero)) || (every(y, &one) && every(c, &|l| l > 0.0)),
                    )
                };
                if sat_x || sat_op {
                    rule = Some(sat_x.then_some(x));
                    break;
                }
            }
            let x = match rule {
                Some(Some(x)) => x,
                Some(None) => return Err(shape(SAT_OF_MIN_OR_MAX)),
                None => return Err(shape(NO_SAT_RULE)),
            };
            let j = inner.val.0 as usize;
            let identity = inner.swizzle[..w].iter().enumerate().all(|(l, &c)| usize::from(c) == l);
            if !identity || usize::from(width(m, inner.val).clamp(1, 4)) != w || uses[j] != 1 || chain[j] != chain[i] {
                return Err(shape("a min of a max with constants whose inner value is swizzled or shared"));
            }
            let read_by_minmax = m.instrs.iter().any(|op| {
                let mut r = false;
                if matches!(op, Op::Alu(AluOp::Fmin | AluOp::Fmax, _)) {
                    op.for_each_src(|y| r |= y.val == v);
                }
                r
            });
            if read_by_minmax || matches!(m.def(x.val), Some(Op::Alu(AluOp::Fmin | AluOp::Fmax, _))) {
                return Err(shape(
                    "a saturate in a longer tree of mins and maxes (GLSL's do_minmax_prune runs first; not modelled)",
                ));
            }
            let oom = |_| PassError::Mali(MaliError::OutOfScratch);
            sat.set(arena, j, Sat::Inner).map_err(oom)?;
            sat.set(arena, i, Sat::Root(x)).map_err(oom)?;
            break;
        }
    }
    Ok(())
}
