// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2010-2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/opt_rebalance_tree.cpp (tree_to_vine, vine_to_tree,
//    is_reduction)
// Upstream: Mesa 26.2.1 src/compiler/glsl/opt_algebraic.cpp (reassociate_constant)
// Upstream-Copyright: Copyright (C) 2010-2014 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The two passes of Mesa's GLSL compiler that change the shape of an
//! expression tree before NIR sees it, on the front end's IR: what
//! `do_common_optimization` (glsl_parser_extras.cpp:2597-2612, run once at
//! compile time, :2291) does to the trees the Mali back end takes, in its
//! order.
//!
//! 1. `do_rebalance_tree` (opt_rebalance_tree.cpp): a tree of three or more
//!    additions (or multiplications) of one type with no matrix, no array
//!    or record dereference and at most one constant is turned into a vine
//!    and back (`tree_to_vine`, `vine_to_tree`: the DSW algorithm,
//!    transcribed in [`dsw`]). The visitor is an rvalue enter visitor whose
//!    `visit_enter(ir_assignment)` does not handle the right-hand side
//!    itself (:151-163): a whole assignment's right-hand side is no
//!    candidate, its operands are, and so is every other rvalue, a
//!    constructor's lane among them (`vec_ctor.x = swizzle(arg)`,
//!    ast_function.cpp:1619-1632). A user function's `return` value is
//!    one too: Mesa runs the pass on the function before it is inlined,
//!    where the value is an `ir_return`'s, though the IR stores it whole
//!    in the caller ([`Tree::returned`]).
//! 2. `do_algebraic` (opt_algebraic.cpp), of which only
//!    `reassociate_constant` (:175-216, :276-284) changes these trees: for
//!    `op(const, tree)` of one operation it walks the tree, operand 0
//!    first, to the first sub-expression with one constant operand and
//!    swaps the outer constant with that sub-expression's other operand
//!    (`reassociate_operands`, :148-166), so that the two constants meet.
//!    NIR folds them (`nir_opt_constant_folding`); this pass folds them in
//!    place, the value fp32 as NIR computes it.
//!
//! Both run after `lower_precision` (glsl_parser_extras.cpp:2491), on a
//! tree that holds its conversions (`f2fmp`, `f2f32`): a conversion is an
//! expression of another operation, so a tree with one inside is no
//! reduction, and the constant's walk stops at one. The IR keeps no
//! conversion; the front end's classes (ir.rs `Module::prec`,
//! `Module::local_prec`) say where Mesa has one ([`Tree::read_at`]), and
//! every rewrite here carries both tables, each new or moved instruction
//! with its tree's class.
//!
//! Ahead of them, a pass of Mali's NIR on the front end's run-time index
//! ladders ([`ilt_trees`]): the `ieq` ladders of an element, column or lane
//! read or written at a run-time index become Mesa's `ilt` binary search,
//! the shape nir_lower_indirect_derefs_to_if_else_trees and
//! `nir_vector_extract` give them (docs/notes/mali-indexed-locals.md).
//! The ladders are lower.rs's, which the four back ends share; only this
//! one rewrites them. After them, three of NIR's rules on a negated
//! constant, which both stages' builders would see too late (they fold
//! `fneg(literal)` first): a product with one (`Tree::neg_products`), a
//! compare of a negated value with a constant (`Tree::neg_compares`) and
//! a compare with `-0.0` (`Tree::neg_zero_compares`).
//!
//! The IR keeps what these passes need: a local, a uniform and an input
//! are loads at each read (GLSL's variable dereferences), a value with one
//! use by an ALU operation is an operand expression, and a value stored
//! whole is an assignment's right-hand side. What it does not keep is
//! refused by name rather than guessed. `do_tree_grafting` runs just
//! before them (glsl_parser_extras.cpp:2602-2605): a local of `main`
//! assigned once and read once in one block is its right-hand side at the
//! read ([`Tree::graft`]), an expression of the reader's tree; a tree
//! whose reduction holds such an expression is [`MaliError::Rebalance`]
//! (the rebuild moves no graft). A value with more than one use is a
//! function parameter's argument, a variable leaf ([`PARAMETER`]); a
//! constant moved across a change of width is
//! [`MaliError::ArithConstant`]. A tree of no known class is
//! refused the same way (`Rebalance` for a chain of three or more,
//! `ArithConstant` for a constant's walk).

use super::mali_codegen::{Defect, MaliError};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::ir::{
    AluOp, IoKind, IoSlot, LocalId, Module, Node as IrNode, Op as IrOp, Origin, Prec, Range, ScalarType, Splat, Src,
    ValueId, ValueKind, VarDecl, SWIZZLE_IDENTITY,
};
use crate::shaderc::online::mesa_fold;
use core::cell::Cell;

/// A value's uses, by kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Use {
    None,
    /// One use, as an operand of this ALU instruction.
    Alu(u32),
    /// One use, as the value this `StoreLocal` or `StoreOutput` writes.
    Store(u32),
    /// One use by anything else (a look-up, an index, an `if`).
    Other,
    Many,
}

/// The IR of one stage and its use tables, rebuilt after each change.
struct Tree<'m, 'a, 'f> {
    m: &'m Module<'m>,
    instrs: &'a mut [IrOp],
    comps: &'a mut [u8],
    uses: &'a mut [Use],
    /// Per local: stores, whole stores, loads.
    locals: &'a mut [(u16, u16, u16)],
    /// Per local: its last store and its last load, `u32::MAX` none: of a
    /// local stored once and read once ([`Tree::graftable`]) the two.
    sites: &'a mut [(u32, u32)],
    /// The position of each value's instruction in `m.nodes`.
    pos: &'a mut [u32],
    changed: bool,
    /// The stage is a fragment shader whose float default is highp
    /// (mod.rs `FsPrecision::highp`).
    highp_fragment: bool,
    /// What [`Tree::fold`] makes of each value, its lanes unswizzled, once
    /// [`Tree::fill_folds`] has run (empty for a stage with no compare).
    folds: &'a [Cell<Option<[Lane; 4]>>],
    /// Per value, then per local: it reads an input, a uniform or a texel
    /// somewhere under it ([`Tree::fill_varies`]; empty for a stage with no
    /// compare).
    varying: &'a mut [bool],
    /// The class of each value (ir.rs `Module::prec`), carried through
    /// every rewrite; empty when the stage has no tables.
    prec: &'a mut [Prec],
    /// A uniform of this name is stored at 16 bits (nir.rs
    /// `fp16_uniform`'s test: mediump or lowp).
    fp16: &'f dyn Fn(&str) -> bool,
    /// The local is glsl_to_nir's `param` or `return_tmp` of an expanded
    /// call (the shader NIR's entry, [`passes_nir`]): a store to it is the
    /// call's argument or the callee's `return` value, an rvalue of the
    /// `ir_call` or of the `ir_return` in GLSL.
    call_var: &'f dyn Fn(LocalId) -> bool,
    /// [`Tree::reassociate_constant`] folds the two constants it brings
    /// together; false for the shader NIR's entry ([`passes_nir`]), whose
    /// constant folding is NIR's own, at Mesa's time.
    fold: bool,
    /// The module's [`Module::returns`] name its values: it has its
    /// precision tables and [`ilt_trees`] did not renumber it.
    returns: bool,
    /// Per local: `propagate_invariance` makes it invariant
    /// ([`invariant_locals`]), so both passes skip its assignments.
    invariant_local: &'a [bool],
    /// The splat table ([`Module::splat`]) carried through the rewrites
    /// of the shader NIR's entry ([`passes_nir`]): a vector operation
    /// [`Tree::reassociate_constant`] makes a scalar is read as a scalar
    /// operand (`Splat::Scalar`). Empty for [`passes`] and for a stage
    /// without the table.
    splat: &'a mut [Splat],
}

/// Per local of `m`: GLSL's `propagate_invariance`
/// (propagate_invariance.cpp, the first pass of the compile's
/// optimizations, glsl_parser_extras.cpp:2597, before `do_rebalance_tree`
/// and `do_algebraic`) makes it invariant. Every variable an assignment to
/// an invariant variable reads becomes invariant, to a fixed point,
/// starting from the invariant outputs ([`mesa_invariant`]). A read is any
/// load under the store's value or index; an `if` condition is in no
/// assignment and makes nothing invariant.
fn invariant_locals<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], MaliError> {
    let oom = |_| MaliError::OutOfScratch;
    let local = scratch.alloc_filled(m.locals.len(), false).map_err(oom)?;
    let marked = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    for (x, op) in marked.iter_mut().zip(m.instrs) {
        *x = matches!(*op, IrOp::StoreOutput { slot, .. }
            if m.outputs.iter().any(|d| d.slot() == slot && mesa_invariant(d)));
    }
    loop {
        let mut grew = false;
        for i in (0..m.instrs.len()).rev() {
            let op = &m.instrs[i];
            if let IrOp::StoreLocal { local: l, .. } = *op {
                if !marked[i] && local.get(l.0 as usize) == Some(&true) {
                    marked[i] = true;
                    grew = true;
                }
            }
            if !marked[i] {
                continue;
            }
            if let IrOp::LoadLocal { local: l, .. } = *op {
                if let Some(x) = local.get_mut(l.0 as usize).filter(|x| !**x) {
                    *x = true;
                    grew = true;
                }
            }
            op.for_each_src(|s| {
                if let Some(x) = marked.get_mut(s.val.0 as usize).filter(|x| !**x) {
                    *x = true;
                    grew = true;
                }
            });
        }
        if !grew {
            return Ok(local);
        }
    }
}

/// The storage of a function's `in` parameter, which is what a value of
/// several uses was in GLSL (the front end forwards the argument to each
/// read of the parameter): `lower_precision` lowers no parameter
/// (lower_precision.cpp:1022-1034 takes temporaries, locals and uniforms),
/// so one is 32 bits whatever its declared precision.
const PARAMETER: Prec = Prec::High;

/// A child of an expression record in [`dsw`]: an expression or a leaf.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Child {
    E(usize),
    L(Src),
}

/// What GLSL's `is_reduction` (opt_rebalance_tree.cpp:201-257) finds for a
/// tree: a reduction of `n` expressions, none, or a tree whose GLSL form
/// the IR does not tell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reduction {
    Yes(usize),
    Not,
    Unknown,
}

/// The most expressions of one tree the passes rebuild.
const MAX_TREE: usize = 64;

/// The most steps of one [`Tree::const_expr`] walk (a value of several
/// uses is walked at each use).
const MAX_CONST_WALK: usize = 4096;

/// A stage's instructions, and the rest of its [`Shape`], rewritten.
pub type Rewritten<'s> = (&'s [IrOp], Shape<'s>);

/// What [`passes`] rewrites besides the instructions: their widths, the
/// precision tables, and the node list when [`ilt_trees`] renumbered the
/// stage.
#[derive(Clone, Copy, Debug)]
pub struct Shape<'s> {
    pub comps: &'s [u8],
    /// The exact widths ([`Module::lanes_of`]) of the instructions the
    /// passes left as they were (renumbered by [`ilt_trees`] or not), 0
    /// for one they rewrote or added; empty when the front end gave none.
    /// A fragment shader's walk reads them everywhere (nir_fs/layout.rs
    /// `width_of`, [`Module::comps_of`] where 0): a scalar built-in of a
    /// stage the passes rewrote is one lane, as in one they did not.
    pub lanes: &'s [u8],
    pub nodes: Option<(&'s [IrNode], Range)>,
    pub prec: &'s [Prec],
    pub local_prec: &'s [Prec],
    /// The splat table as the passes left it ([`Tree::splat`]); empty:
    /// the module's own.
    pub splat: &'s [Splat],
    /// The module keeps its origin table (ir.rs `Module::origin`, with
    /// `origin_args` and `splat`): the shader NIR's entry
    /// ([`passes_nir`]), whose rewrites take only `Plain` additions and
    /// products ([`Tree::tree_op`]) and give them back as `Plain` ones,
    /// and move an operand with its value, so a value's `Splat` stays its
    /// own. [`passes`] gives the tables up.
    pub keeps_origin: bool,
}

impl<'s> Shape<'s> {
    /// `m` with the rewritten `instrs` and this shape.
    pub fn module<'x>(self, instrs: &'x [IrOp], m: &Module<'x>) -> Module<'x>
    where
        's: 'x,
    {
        let (nodes, body) = self.nodes.unwrap_or((m.nodes, m.body));
        /* The passes carry the precision tables entry for entry (ir.rs
         * `Module::prec`): each rewrite stays inside one tree, and a new
         * or moved instruction takes its tree's class. They add no local.
         * The exact widths (`lanes`) are carried for the instructions
         * the passes did not rewrite ([`Shape::lanes`]); a reader that
         * needs one elsewhere refuses. */
        Module {
            instrs,
            comps: self.comps,
            nodes,
            body,
            lanes: self.lanes,
            prec: self.prec,
            local_prec: self.local_prec,
            origin: if self.keeps_origin { m.origin } else { &[] },
            origin_args: if self.keeps_origin { m.origin_args } else { &[] },
            splat: match (self.keeps_origin, self.splat.is_empty()) {
                (false, _) => &[],
                (true, true) => m.splat,
                (true, false) => self.splat,
            },
            ..*m
        }
    }
}

/// Run the passes on `m`: the run-time index trees ([`ilt_trees`]), then
/// GLSL's two. `fp16`: a uniform of this name is stored at 16 bits.
/// `None`: they change nothing (and refuse nothing); otherwise the stage's
/// instructions and their shape after them.
pub fn passes<'s>(
    m: &Module<'_>,
    highp_fragment: bool,
    fp16: &dyn Fn(&str) -> bool,
    scratch: &Arena<'s>,
) -> Result<Option<Rewritten<'s>>, MaliError> {
    run(m, highp_fragment, fp16, &|_| false, scratch, true)
}

/// The entry of the shader NIR (docs/notes/mali-shader-nir.md, section
/// 4.5): GLSL's two passes alone, as `do_common_optimization` runs them,
/// and `reassociate_constant` without its fold. The NIR rules [`passes`]
/// runs ahead of their time ([`ilt_trees`], `negneg`, the three rules on
/// a negated constant, the compares of a sum) are left to the shader NIR's
/// own `nir_opt_algebraic` and `nir_opt_constant_folding`. `call_var`:
/// the local is glsl_to_nir's `param` or `return_tmp` of a call the module
/// has expanded (snir/from_ir/user_calls.rs), whose store is the call's
/// argument or the callee's `return` value.
#[cfg(any(test, feature = "host-test", mali_snir))]
pub fn passes_nir<'s>(
    m: &Module<'_>,
    highp_fragment: bool,
    fp16: &dyn Fn(&str) -> bool,
    call_var: &dyn Fn(LocalId) -> bool,
    scratch: &Arena<'s>,
) -> Result<Option<Rewritten<'s>>, MaliError> {
    run(m, highp_fragment, fp16, call_var, scratch, false)
}

/// [`passes`] (`walks`) or [`passes_nir`].
fn run<'s>(
    m: &Module<'_>,
    highp_fragment: bool,
    fp16: &dyn Fn(&str) -> bool,
    call_var: &dyn Fn(LocalId) -> bool,
    scratch: &Arena<'s>,
    walks: bool,
) -> Result<Option<Rewritten<'s>>, MaliError> {
    let oom = |_| MaliError::OutOfScratch;
    let local_prec = scratch.alloc_copy(if m.has_prec() { m.local_prec } else { &[] }).map_err(oom)?;
    let trees = if walks { ilt_trees(m, scratch)? } else { None };
    let shaped;
    let m = match trees {
        Some(t) => {
            shaped = Module {
                instrs: t.instrs,
                comps: t.comps,
                nodes: t.nodes,
                body: t.body,
                lanes: t.lanes,
                prec: t.prec,
                local_prec,
                origin: &[],
                origin_args: &[],
                splat: &[],
                ..*m
            };
            &shaped
        }
        None => m,
    };
    let n = m.instrs.len();
    let instrs = scratch.alloc_copy(m.instrs).map_err(oom)?;
    let comps = scratch.alloc_filled(n, 4u8).map_err(oom)?;
    for (i, c) in comps.iter_mut().enumerate() {
        *c = m.comps_of(ValueId(i as u32));
    }
    let uses = scratch.alloc_filled(n, Use::None).map_err(oom)?;
    let locals = scratch.alloc_filled(m.locals.len(), (0u16, 0u16, 0u16)).map_err(oom)?;
    let sites = scratch.alloc_filled(m.locals.len(), (u32::MAX, u32::MAX)).map_err(oom)?;
    let pos = scratch.alloc_filled(n, u32::MAX).map_err(oom)?;
    /* the folds of the -0.0 compare rules ([`Tree::neg_zero_compares`]),
     * for a stage with a compare */
    let compares =
        walks && instrs.iter().any(|op| matches!(op, IrOp::Alu(AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne, _)));
    let folds = scratch.alloc_filled(if compares { n } else { 0 }, None).map_err(oom)?;
    let folds = Cell::from_mut(folds).as_slice_of_cells();
    let varying = scratch.alloc_filled(if compares { n + m.locals.len() } else { 0 }, false).map_err(oom)?;
    let prec = scratch.alloc_filled(if m.has_prec() { n } else { 0 }, Prec::Unknown).map_err(oom)?;
    for (i, p) in prec.iter_mut().enumerate() {
        *p = m.prec_of(ValueId(i as u32));
    }
    let splat = scratch.alloc_copy(if !walks && m.splat.len() == n { m.splat } else { &[] }).map_err(oom)?;
    let mut t = Tree {
        m,
        instrs,
        comps,
        uses,
        locals,
        sites,
        pos,
        changed: false,
        highp_fragment,
        folds,
        varying,
        prec,
        fp16,
        call_var,
        fold: walks,
        returns: trees.is_none() && m.has_prec(),
        invariant_local: invariant_locals(m, scratch)?,
        splat,
    };
    /* GLSL evaluates a built-in call of constants at ast_to_hir, before
     * every pass ([`Tree::const_builtins`]); a fragment shader's walk */
    if walks && m.stage == crate::shaderc::SHC_STAGE_FRAGMENT {
        t.const_builtins();
    }
    t.count();
    /* the walk's addressing of a struct array's member; the shader NIR
     * keeps GLSL's dereference (snir/from_ir/aggregate_uniform.rs) */
    if walks && t.struct_array_reads() {
        t.count();
    }
    t.rebalance()?;
    t.reassociate()?;
    if walks {
        t.negneg();
        t.neg_products()?;
        t.neg_compares()?;
        t.zero_product_compares();
        t.neg_zero_compares()?;
        t.sum_compares();
    }
    if !t.changed && trees.is_none() {
        return Ok(None);
    }
    let Tree { instrs, comps, prec, splat, .. } = t;
    let local_prec = if prec.is_empty() { &[] } else { &*local_prec };
    /* every instruction the passes left alone (same op, same sources, same
     * width) keeps its exact width, as the stage without the passes has
     * it: the vertex walk's constant folds ask it of a built-in's result
     * (nir.rs, the libm fold of a lane past a `log` of a constant `vec2`),
     * the fragment walk of every value (nir_fs/layout.rs `width_of`: a
     * scalar `inversesqrt` of a constant is one lane, not the blanket
     * four). After [`ilt_trees`], `m` is its renumbered stage and its
     * table is carried there by the same rule. */
    let keep = m.lanes.len() == n;
    let lanes = scratch.alloc_filled(if keep { n } else { 0 }, 0u8).map_err(oom)?;
    for (i, l) in lanes.iter_mut().enumerate() {
        let same_width = comps[i] == m.comps_of(ValueId(i as u32));
        if instrs[i] == m.instrs[i] && same_width {
            *l = m.lanes[i];
        } else if !walks {
            /* the shader NIR's entry: a rebalanced tree is of one type
             * and a swapped constant moves within one width, except the
             * operation of two scalar constants `update_type` makes a
             * float ([`Tree::reassociate_constant`]), one lane */
            *l = if same_width { m.lanes[i] } else { comps[i] };
        }
    }
    let nodes = trees.map(|t| (t.nodes, t.body));
    let splat = &*splat;
    let shape = Shape { comps: &*comps, lanes: &*lanes, nodes, prec: &*prec, local_prec, splat, keeps_origin: !walks };
    Ok(Some((&*instrs, shape)))
}

/// Locals `a` and `b` (`a < b`) are slots of one variable: the front end
/// gives a matrix's columns, an array's elements and a struct's leaves one
/// local each, consecutive, every one under the declaration's own name
/// (lower.rs `alloc_var`). The same name slice, not equal text: a second
/// declaration of the name (a shadow in a nested scope) is another slice of
/// the source.
fn same_run(locals: &[VarDecl<'_>], a: usize, b: usize) -> bool {
    let Some(d) = locals.get(a) else { return false };
    !d.name.is_empty() && a < b && locals.get(a..=b).is_some_and(|r| r.iter().all(|o| core::ptr::eq(o.name, d.name)))
}

/// The most elements of one run-time index tree: Mesa lowers an array of
/// up to 8 so (bifrost_nir.c:978-994), a longer one goes to scratch.
const MAX_LADDER: usize = 8;
/// The most ladders of one stage [`ilt_trees`] rewrites; the rest stay.
const MAX_LADDERS: usize = 32;
/// The instructions one ladder may add: a constant per compare, and per
/// slot of a write two per level of the tree.
const LADDER_GROWTH: usize = 64;
/// No ladder, no value.
const NONE: u32 = u32::MAX;

/// A stage after [`ilt_trees`]: renumbered, in a node list of its own,
/// its precision table carried (empty when the stage had none).
#[derive(Clone, Copy)]
struct Trees<'s> {
    instrs: &'s [IrOp],
    comps: &'s [u8],
    /// The exact widths of the instructions the ladders left as they were,
    /// by their new numbers (0 for one rewritten or added); empty when the
    /// stage had none ([`Shape::lanes`]).
    lanes: &'s [u8],
    nodes: &'s [IrNode],
    body: Range,
    prec: &'s [Prec],
}

/// One `ieq` ladder of the front end (lower.rs) over the `n` elements of a
/// run-time index.
#[derive(Clone, Copy)]
struct Ladder {
    /// Its nodes, `m.nodes[span.0..=span.1]`, in one block: its own
    /// instructions and constants, nothing else.
    span: (u32, u32),
    /// A write (`store_among`, `store_lref` of whole slots): slot `k` of a
    /// local's run takes `v` where the index is `k`, `xs[k]` its old value.
    /// Otherwise a read (`select_among`, `vector_lane_select`): `xs[k]`
    /// where the index is `k`, `xs[n - 1]` past the compares.
    write: bool,
    n: usize,
    /// The index, its one lane splat.
    i: Src,
    /// The selects' width.
    w: u8,
    xs: [Src; MAX_LADDER],
    v: Src,
    /// The `ieq` of element `k` and its select (a read's `sels[0]` its
    /// root, the outermost), a write's load of the old value and store.
    conds: [ValueId; MAX_LADDER],
    sels: [ValueId; MAX_LADDER],
    loads: [ValueId; MAX_LADDER],
    stores: [ValueId; MAX_LADDER],
    /// Its new nodes: `seq[seq.0..seq.0 + seq.1]` of [`ilt_trees`].
    seq: (u32, u32),
}

impl Ladder {
    const EMPTY: Ladder = Ladder {
        span: (0, 0),
        write: false,
        n: 0,
        i: Src { val: ValueId(0), swizzle: SWIZZLE_IDENTITY },
        w: 1,
        xs: [Src { val: ValueId(0), swizzle: SWIZZLE_IDENTITY }; MAX_LADDER],
        v: Src { val: ValueId(0), swizzle: SWIZZLE_IDENTITY },
        conds: [ValueId(0); MAX_LADDER],
        sels: [ValueId(0); MAX_LADDER],
        loads: [ValueId(0); MAX_LADDER],
        stores: [ValueId(0); MAX_LADDER],
        seq: (0, 0),
    };

    /// The `ieq`s the ladder has: one per slot of a write, one per element
    /// but the last of a read.
    fn ncond(&self) -> usize {
        if self.write {
            self.n
        } else {
            self.n - 1
        }
    }

    /// A read of a vector's lanes (`vector_lane_select`): every element a
    /// lane of one value, not a slot of a run of locals.
    fn lanes(&self) -> bool {
        !self.write
            && self.n > 1
            && self.xs[1..self.n].iter().all(|x| x.val == self.xs[0].val && x.swizzle[0] != self.xs[0].swizzle[0])
    }
}

/// The nodes of block `r`.
fn block(nodes: &[IrNode], r: Range) -> &[IrNode] {
    nodes.get(r.first as usize..(r.first as usize).saturating_add(r.len as usize)).unwrap_or(&[])
}

/// Node places `a` and `b` lie in one block, `r` or one nested in it.
fn same_block(nodes: &[IrNode], r: Range, a: usize, b: usize, depth: usize) -> bool {
    let span = r.first as usize..(r.first as usize).saturating_add(r.len as usize);
    if span.contains(&a) {
        return span.contains(&b);
    }
    depth <= MAX_TREE
        && block(nodes, r).iter().any(|nd| match *nd {
            IrNode::If { then_, else_, .. } => {
                same_block(nodes, then_, a, b, depth + 1) || same_block(nodes, else_, a, b, depth + 1)
            }
            IrNode::Loop { body, .. } => same_block(nodes, body, a, b, depth + 1),
            _ => false,
        })
}

/// Each value of block `r` and its nested blocks once, in ascending order
/// as the stage runs (the front end's numbering, which [`ilt_trees`]
/// keeps).
fn ascending(nodes: &[IrNode], r: Range, last: &mut Option<u32>, count: &mut usize, depth: usize) -> bool {
    if depth > MAX_TREE {
        return false;
    }
    for nd in block(nodes, r) {
        let ok = match *nd {
            IrNode::Instr(id) => {
                let ok = last.is_none_or(|l| id.0 > l);
                *last = Some(id.0);
                *count += 1;
                ok
            }
            IrNode::If { then_, else_, .. } => {
                ascending(nodes, then_, last, count, depth + 1) && ascending(nodes, else_, last, count, depth + 1)
            }
            IrNode::Loop { body, .. } => ascending(nodes, body, last, count, depth + 1),
            _ => true,
        };
        if !ok {
            return false;
        }
    }
    true
}

/// `c`, the condition of a select of `w` lanes, is the front end's `ieq(i,
/// k)` of a run-time `i` and a constant `k`, one compare for every lane of
/// the select: `i` (its lane splat), `k`, the compare. A lane of the
/// condition that reads no lane of `i` is no compare (`vector_lane_select`
/// compares the lanes of a one-lane index past its first, which nothing
/// defines).
fn ieq_of(m: &Module<'_>, c: Src, w: u8) -> Option<(Src, i32, ValueId)> {
    let IrOp::Alu(AluOp::Ieq, [a, b, _]) = *m.instrs.get(c.val.0 as usize)? else { return None };
    let IrOp::ConstI32(k) = *m.instrs.get(b.val.0 as usize)? else { return None };
    if matches!(m.instrs.get(a.val.0 as usize), Some(IrOp::ConstI32(_))) {
        return None;
    }
    let lane = |j: usize| {
        let s = c.swizzle[j] as usize & 3;
        let i = a.swizzle[s] as usize & 3;
        (s < m.comps_of(c.val) as usize && i < m.comps_of(a.val) as usize).then(|| (i, k[b.swizzle[s] as usize & 3]))
    };
    let (i, k) = lane(0)?;
    if (1..w.clamp(1, 4) as usize).any(|j| lane(j).is_some_and(|x| x != (i, k))) {
        return None;
    }
    Some((Src { val: a.val, swizzle: [i as u8; 4] }, k, c.val))
}

/// The read ladder at its root `root` (`select_among`,
/// `vector_lane_select`): `bcsel(ieq(i, 0), x0, bcsel(ieq(i, 1), x1, ..
/// x_{n-1}))`, one `i`, the constants ascending from 0, each link read
/// once and whole. Built from the last element back after every element:
/// each compare's id is below the one before, every element's below them
/// all, and `i` is one value -- a `?:` chain of the source evaluates its
/// compares, each with its own load of `i`, before its arms.
fn read_ladder(m: &Module<'_>, uses: &[u16], root: ValueId) -> Option<Ladder> {
    let w = m.comps_of(root);
    let mut l = Ladder { w, ..Ladder::EMPTY };
    let mut cur = Src::id(root);
    let mut k = 0usize;
    loop {
        let level = match m.instrs.get(cur.val.0 as usize) {
            Some(&IrOp::Alu(AluOp::Bcsel, [c, x, e])) => ieq_of(m, c, w).map(|(i, kk, cv)| (i, kk, cv, x, e)),
            _ => None,
        };
        let Some((i, kk, cv, x, e)) = level else { break };
        let whole = (0..w as usize).all(|j| cur.swizzle[j] as usize == j);
        let link = k == 0 || (uses[cur.val.0 as usize] == 1 && m.comps_of(cur.val) == w && whole);
        let same = k == 0 || (i.val == l.i.val && i.swizzle[0] == l.i.swizzle[0]);
        if kk != k as i32 || !link || !same || uses[cv.0 as usize] != 1 {
            break;
        }
        if k + 1 == MAX_LADDER {
            return None;
        }
        l.i = i;
        l.conds[k] = cv;
        l.sels[k] = cur.val;
        l.xs[k] = x;
        cur = e;
        k += 1;
    }
    if k == 0 {
        return None;
    }
    /* one compare between two constants is a `?:` of the source
     * (`a == 0 ? 1.0 : 0.0`), not an array's read: Mesa keeps its `ieq`
     * (deqp_fsunif_struct_int_ivec4: `ICMP_OR.u32.eq.m1 r4, u2.w0, 0x0`) */
    let constant = |x: Src| matches!(m.instrs.get(x.val.0 as usize), Some(IrOp::ConstF32(_) | IrOp::ConstI32(_)));
    if k == 1 && constant(l.xs[0]) && constant(cur) {
        return None;
    }
    l.n = k + 1;
    l.xs[k] = cur;
    let low = l.conds[..k].iter().map(|c| c.0).min()?;
    let before = l.xs[..l.n].iter().all(|x| x.val.0 < low) && l.i.val.0 < low;
    let descending = l.conds[..k].windows(2).all(|p| p[0].0 > p[1].0);
    /* slot 0 of a write ([`write_ladder`]): its old value stored back */
    let slot = match m.instrs.get(l.xs[k].val.0 as usize) {
        Some(&IrOp::LoadLocal { local, index: None, .. }) => m.instrs.iter().any(
            |o| matches!(*o, IrOp::StoreLocal { local: to, index: None, src, .. } if to == local && src.val == root),
        ),
        _ => false,
    };
    (before && descending && !slot).then_some(l)
}

/// A write's slot at store `id`: `store(L, bcsel(ieq(i, k), v, load(L)))`
/// -- its local, `k`, `i`, `v`, the old value, and the compare, select
/// and load.
#[allow(clippy::type_complexity)]
fn write_slot(m: &Module<'_>, id: ValueId) -> Option<(u32, i32, Src, Src, Src, ValueId, ValueId, ValueId)> {
    let IrOp::StoreLocal { local, index: None, src, .. } = *m.instrs.get(id.0 as usize)? else { return None };
    let IrOp::Alu(AluOp::Bcsel, [c, v, old]) = *m.instrs.get(src.val.0 as usize)? else { return None };
    let IrOp::LoadLocal { local: from, index: None, .. } = *m.instrs.get(old.val.0 as usize)? else { return None };
    if from != local {
        return None;
    }
    let (i, k, cv) = ieq_of(m, c, m.comps_of(src.val))?;
    Some((local.0, k, i, v, old, cv, src.val, old.val))
}

/// The write ladder whose first store is node `j` of `nodes` (a block):
/// every slot of one local's run (lower.rs `alloc_var`, [`same_run`]) in
/// order, each `bcsel(ieq(i, k), v, old)` with one `i` and one `v` (the
/// front end evaluates both once; a source's statements would load each
/// anew).
fn write_ladder(m: &Module<'_>, uses: &[u16], nodes: &[IrNode], j: usize) -> Option<Ladder> {
    let IrNode::Instr(first) = *nodes.get(j)? else { return None };
    let first = id_of(first);
    let (l0, k0, i, v, old, cv, sel, load) = write_slot(m, first)?;
    let l0u = l0 as usize;
    if k0 != 0 || (l0u > 0 && same_run(m.locals, l0u - 1, l0u)) {
        return None;
    }
    let w = m.comps_of(sel);
    let mut l = Ladder { write: true, i, v, w, ..Ladder::EMPTY };
    let put = |l: &mut Ladder, k: usize, old: Src, cv: ValueId, sel: ValueId, load: ValueId, store: ValueId| {
        l.xs[k] = old;
        l.conds[k] = cv;
        l.sels[k] = sel;
        l.loads[k] = load;
        l.stores[k] = store;
    };
    put(&mut l, 0, old, cv, sel, load, first);
    let mut n = 1usize;
    for nd in &nodes[j + 1..] {
        let IrNode::Instr(id) = *nd else { break };
        let id = id_of(id);
        if !matches!(m.instrs.get(id.0 as usize), Some(IrOp::StoreLocal { .. })) {
            continue;
        }
        let Some((lk, k, ik, vk, old, cv, sel, load)) = write_slot(m, id) else { break };
        let next = k == n as i32 && lk as usize == l0u + n && same_run(m.locals, l0u, l0u + n);
        if !next || ik.val != i.val || ik.swizzle[0] != i.swizzle[0] || vk != v || m.comps_of(sel) != w {
            break;
        }
        if n == MAX_LADDER {
            return None;
        }
        put(&mut l, n, old, cv, sel, load, id);
        n += 1;
    }
    if n < 2 || same_run(m.locals, l0u, l0u + n) {
        return None;
    }
    l.n = n;
    let once = (0..n).all(|k| [l.conds[k], l.sels[k], l.loads[k]].iter().all(|x| uses[x.0 as usize] == 1));
    let low = (0..n).flat_map(|k| [l.conds[k], l.loads[k]]).map(|x| x.0).min()?;
    (once && i.val.0 < low && v.val.0 < low).then_some(l)
}

/// `l`'s nodes: from its first instruction to its last (the root of a
/// read, the last store of a write), all in block `r` of `m`, nothing
/// between them but its own and constants.
fn span_of(m: &Module<'_>, pos: &[u32], r: Range, l: &Ladder) -> Option<(u32, u32)> {
    let k = l.ncond();
    let mut ids = [ValueId(0); 4 * MAX_LADDER];
    let mut nids = 0usize;
    let groups: [&[ValueId]; 4] = if l.write {
        [&l.conds[..k], &l.sels[..l.n], &l.loads[..l.n], &l.stores[..l.n]]
    } else {
        [&l.conds[..k], &l.sels[..k], &[], &[]]
    };
    for g in groups {
        for &id in g {
            ids[nids] = id;
            nids += 1;
        }
    }
    let ids = &ids[..nids];
    let at = |id: ValueId| pos.get(id.0 as usize).copied().unwrap_or(NONE);
    let lo = ids.iter().map(|&id| at(id)).min()?;
    let hi = ids.iter().map(|&id| at(id)).max()?;
    if hi == NONE || lo < r.first || hi >= r.first + r.len {
        return None;
    }
    let own = m.nodes.get(lo as usize..=hi as usize)?.iter().all(|nd| match *nd {
        IrNode::Instr(id) => ids.contains(&id_of(id)) || matches!(m.instrs.get(id.0 as usize), Some(IrOp::ConstI32(_))),
        _ => false,
    });
    own.then_some((lo, hi))
}

fn id_of(id: crate::shaderc::online::ir::InstrId) -> ValueId {
    ValueId(id.0)
}

/// What [`ilt_trees`] finds: the ladders and the node each one owns.
struct Found<'f> {
    ladders: &'f mut [Ladder],
    n: usize,
    owner: &'f mut [u32],
}

/// The ladders of block `r` and its nested blocks.
fn find(m: &Module<'_>, uses: &[u16], pos: &[u32], r: Range, f: &mut Found<'_>, depth: usize) {
    if depth > MAX_TREE {
        return;
    }
    let nodes = block(m.nodes, r);
    for (j, nd) in nodes.iter().enumerate() {
        let l = match *nd {
            IrNode::Instr(id) => match m.instrs.get(id.0 as usize) {
                Some(IrOp::Alu(AluOp::Bcsel, _)) => read_ladder(m, uses, id_of(id)),
                Some(IrOp::StoreLocal { .. }) => write_ladder(m, uses, nodes, j),
                _ => None,
            },
            IrNode::If { then_, else_, .. } => {
                find(m, uses, pos, then_, f, depth + 1);
                find(m, uses, pos, else_, f, depth + 1);
                None
            }
            IrNode::Loop { body, .. } => {
                find(m, uses, pos, body, f, depth + 1);
                None
            }
            _ => None,
        };
        let Some(mut l) = l else { continue };
        let Some(span) = span_of(m, pos, r, &l) else { continue };
        let owned = &mut f.owner[span.0 as usize..=span.1 as usize];
        if f.n == f.ladders.len() || owned.iter().any(|&o| o != NONE) {
            continue;
        }
        owned.fill(f.n as u32);
        l.span = span;
        f.ladders[f.n] = l;
        f.n += 1;
    }
}

/// The instructions [`ilt_trees`] writes, and the new nodes of each
/// ladder.
struct Build<'b> {
    instrs: &'b mut [IrOp],
    comps: &'b mut [u8],
    /// The class of each instruction (empty: the stage has no tables). An
    /// instruction rewritten in place keeps its own: an `ilt` takes an
    /// `ieq`'s (High, a 32-bit bool of an int compare), a select a
    /// select's.
    prec: &'b mut [Prec],
    next: usize,
    seq: &'b mut [u32],
    ns: usize,
}

impl Build<'_> {
    fn push(&mut self, id: ValueId) -> Result<(), MaliError> {
        *self.seq.get_mut(self.ns).ok_or(MaliError::Defect(Defect::IrIndex))? = id.0;
        self.ns += 1;
        Ok(())
    }

    fn set(&mut self, id: ValueId, op: IrOp, w: u8) -> Result<(), MaliError> {
        *self.instrs.get_mut(id.0 as usize).ok_or(MaliError::Defect(Defect::IrIndex))? = op;
        self.comps[id.0 as usize] = w;
        self.push(id)
    }

    /// A new instruction, as a node of the ladder, of class `p`.
    fn add(&mut self, op: IrOp, w: u8, p: Prec) -> Result<ValueId, MaliError> {
        let id = ValueId(self.next as u32);
        self.next += 1;
        if let Some(q) = self.prec.get_mut(id.0 as usize) {
            *q = p;
        }
        self.set(id, op, w)?;
        Ok(id)
    }

    /// `ilt(i, mid)` of a new constant `mid` (`nir_ilt_imm`), into `c`.
    fn ilt(&mut self, i: Src, mid: usize, c: ValueId) -> Result<(), MaliError> {
        let k = Src::id(self.add(IrOp::ConstI32([mid as i32; 4]), 4, Prec::None)?);
        self.set(c, IrOp::Alu(AluOp::Ilt, [i, k, k]), 1)
    }

    /// `_nir_select_from_array_helper(xs, i, start, end)`
    /// (nir_builder.h:947-958) as the deref tree's `if` nest leaves it
    /// (nir_lower_indirect_derefs_to_if_else_trees.c:47-63): the compare,
    /// the lower half, the upper half, then the select. The compares take
    /// the ladder's `ieq`s, the selects its selects, the root its root.
    /// A vector's lane (`nir_vector_extract`) is the helper itself, a call
    /// `nir_bcsel(b, nir_ilt_imm(b, idx, mid), helper(start, mid),
    /// helper(mid, end))` whose arguments the compiler Mesa was built with
    /// evaluates last to first: the upper half, the lower half, then the
    /// compare (measured: indexlocal_lanes.stderr, `v[j]`'s `ilt(j, 3)`
    /// and its select, `ilt(j, 1)` and its, then `ilt(j, 2)`).
    fn read_tree(&mut self, l: &Ladder, start: usize, end: usize, used: &mut (usize, usize)) -> Result<Src, MaliError> {
        if end - start == 1 {
            return Ok(l.xs[start]);
        }
        let mid = start + (end - start) / 2;
        let c = l.conds[used.0];
        used.0 += 1;
        let (lo, hi) = if l.lanes() {
            let hi = self.read_tree(l, mid, end, used)?;
            let lo = self.read_tree(l, start, mid, used)?;
            self.ilt(l.i, mid, c)?;
            (lo, hi)
        } else {
            self.ilt(l.i, mid, c)?;
            let lo = self.read_tree(l, start, mid, used)?;
            (lo, self.read_tree(l, mid, end, used)?)
        };
        let s = if start == 0 && end == l.n {
            l.sels[0]
        } else {
            used.1 += 1;
            l.sels[used.1]
        };
        self.set(s, IrOp::Alu(AluOp::Bcsel, [Src { val: c, swizzle: [0; 4] }, lo, hi]), l.w)?;
        Ok(Src::id(s))
    }

    /// The compares of a write's tree, in the order of the deref tree's
    /// `if`s: each internal node's `(start, end, compare)`.
    fn write_cmps(
        &mut self,
        l: &Ladder,
        start: usize,
        end: usize,
        cmps: &mut [(usize, usize, ValueId); MAX_LADDER],
        nc: &mut usize,
    ) -> Result<(), MaliError> {
        if end - start == 1 {
            return Ok(());
        }
        let mid = start + (end - start) / 2;
        let c = l.conds[*nc];
        self.ilt(l.i, mid, c)?;
        cmps[*nc] = (start, end, c);
        *nc += 1;
        self.write_cmps(l, start, mid, cmps, nc)?;
        self.write_cmps(l, mid, end, cmps, nc)
    }

    /// Slot `k`'s condition: the `if` nest's phis
    /// (nir_lower_indirect_derefs_to_if_else_trees.c:54-63, a store in the
    /// leaf only) as `bcsel`s, from the leaf up, each level folded by
    /// nir_opt_algebraic.py:2486-2489 into one select. `true` when the
    /// select takes the stored value where the condition holds, `false`
    /// when it keeps the old one there.
    fn slot_cond(
        &mut self,
        l: &Ladder,
        k: usize,
        cmps: &[(usize, usize, ValueId); MAX_LADDER],
    ) -> Result<(Src, bool), MaliError> {
        let mut path = [(ValueId(0), false); MAX_LADDER];
        let mut np = 0usize;
        let (mut start, mut end) = (0usize, l.n);
        while end - start > 1 {
            let mid = start + (end - start) / 2;
            let c = cmps.iter().find(|x| x.0 == start && x.1 == end).ok_or(MaliError::Defect(Defect::IrIndex))?.2;
            path[np] = (c, k < mid);
            np += 1;
            if k < mid {
                end = mid;
            } else {
                start = mid;
            }
        }
        let splat = |v: ValueId| Src { val: v, swizzle: [0; 4] };
        let mut at: Option<(Src, bool)> = None;
        for &(c, left) in path[..np].iter().rev() {
            let c = splat(c);
            /* bools of int compares: High (lower.rs `instr_prec`) */
            let and = |b: &mut Self, x: Src, y: Src| b.add(IrOp::Alu(AluOp::Iand, [x, y, y]), 1, Prec::High).map(splat);
            let not = |b: &mut Self, x: Src| b.add(IrOp::Alu(AluOp::Inot, [x, x, x]), 1, Prec::High).map(splat);
            at = Some(match (left, at) {
                (true, None) => (c, true),
                (false, None) => (c, false),
                /* bcsel(a, bcsel(b, c, d), d) -> bcsel(a & b, c, d) (:2486) */
                (true, Some((b, true))) => (and(self, c, b)?, true),
                /* bcsel(a, bcsel(b, d, c), d) -> bcsel(a & ~b, c, d) (:2487) */
                (true, Some((b, false))) => {
                    let nb = not(self, b)?;
                    (and(self, c, nb)?, true)
                }
                /* bcsel(a, b, bcsel(c, b, d)) -> bcsel(a | c, b, d) (:2488) */
                (false, Some((b, false))) => {
                    (self.add(IrOp::Alu(AluOp::Ior, [c, b, b]), 1, Prec::High).map(splat)?, false)
                }
                /* bcsel(a, b, bcsel(c, d, b)) -> bcsel(c & ~a, d, b) (:2489) */
                (false, Some((b, true))) => {
                    let na = not(self, c)?;
                    (and(self, b, na)?, true)
                }
            });
        }
        at.ok_or(MaliError::Defect(Defect::IrIndex))
    }
}

/// Mesa's binary search for an element at a run-time index, in place of the
/// front end's `ieq` ladders (docs/notes/mali-indexed-locals.md, sections 1
/// and 3): bifrost_nir.c:978-994 lowers a local read or written at a
/// run-time index by nir_lower_indirect_derefs_to_if_else_trees (`ilt(i,
/// mid)`, `mid = start + (end - start) / 2`, a leaf per element), and a
/// vector's component read so is `nir_vector_extract`'s
/// `_nir_select_from_array_helper`, the same search as `bcsel`s. The
/// front end (lower.rs, shared by the four back ends, whose references are
/// made from the ladder) builds `bcsel(ieq(i, k), ..)` instead:
///
/// * a read, `bcsel(ieq(i, 0), x0, bcsel(ieq(i, 1), x1, .. x_{n-1}))`,
///   becomes the tree `bcsel(ilt(i, mid), lower, upper)`;
/// * a write, `bcsel(ieq(i, k), v, old_k)` into each slot `k`, takes the
///   condition of the tree's path to leaf `k` after nir_opt_algebraic.py's
///   select rules (:2486-2489): for three slots `ilt(i, 1)`,
///   `iand(ilt(i, 2), inot(ilt(i, 1)))` and, the old value first,
///   `ior(ilt(i, 1), ilt(i, 2))`.
///
/// An index out of range now reads or writes element 0 below and the last
/// above, as Mesa's tree does (undefined in GLSL ES; the reference is the
/// oracle). A component written at a run-time index stays an `ieq` lane
/// mask (section 3.3: no reference has one). The fragment stage only: the
/// vertex walk takes no `ilt` (nir.rs, `IntValue`). The stage is
/// renumbered in the order it runs, as the front end numbers it, with the
/// new nodes where the ladder was. `None`: no ladder.
fn ilt_trees<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<Option<Trees<'s>>, MaliError> {
    if m.stage != crate::shaderc::SHC_STAGE_FRAGMENT || m.body.len == 0 {
        return Ok(None);
    }
    let n = m.instrs.len();
    let oom = |_| MaliError::OutOfScratch;
    let uses = scratch.alloc_filled(n, 0u16).map_err(oom)?;
    {
        let mut note = |v: ValueId| {
            if let Some(u) = uses.get_mut(v.0 as usize) {
                *u = u.saturating_add(1);
            }
        };
        for op in m.instrs {
            op.for_each_src(|s| note(s.val));
        }
        for nd in m.nodes {
            if let IrNode::If { cond, .. } = *nd {
                note(cond.val);
            }
        }
    }
    let pos = scratch.alloc_filled(n, NONE).map_err(oom)?;
    for (k, nd) in m.nodes.iter().enumerate() {
        if let IrNode::Instr(id) = *nd {
            if let Some(p) = pos.get_mut(id.0 as usize) {
                *p = k as u32;
            }
        }
    }
    let (mut last, mut count) = (None, 0usize);
    if !ascending(m.nodes, m.body, &mut last, &mut count, 0) || count != n {
        return Ok(None);
    }
    let ladders = scratch.alloc_filled(MAX_LADDERS, Ladder::EMPTY).map_err(oom)?;
    let owner = scratch.alloc_filled(m.nodes.len(), NONE).map_err(oom)?;
    let mut f = Found { ladders, n: 0, owner };
    find(m, uses, pos, m.body, &mut f, 0);
    let Found { ladders, n: nl, owner } = f;
    if nl == 0 {
        return Ok(None);
    }
    let ladders = &mut ladders[..nl];

    /* the new nodes of each ladder */
    let cap = n + nl * LADDER_GROWTH;
    let instrs = scratch.alloc_filled(cap, IrOp::ConstI32([0; 4])).map_err(oom)?;
    instrs[..n].copy_from_slice(m.instrs);
    let comps = scratch.alloc_filled(cap, 4u8).map_err(oom)?;
    for (i, c) in comps[..n].iter_mut().enumerate() {
        *c = m.comps_of(ValueId(i as u32));
    }
    let prec = scratch.alloc_filled(if m.has_prec() { cap } else { 0 }, Prec::None).map_err(oom)?;
    for (i, p) in prec.iter_mut().take(n).enumerate() {
        *p = m.prec_of(ValueId(i as u32));
    }
    let nseq: usize = ladders.iter().map(|l| (l.span.1 - l.span.0 + 1) as usize + LADDER_GROWTH * 2).sum();
    let seq = scratch.alloc_filled(nseq, 0u32).map_err(oom)?;
    let mut b = Build { instrs, comps, prec, next: n, seq, ns: 0 };
    for l in ladders.iter_mut() {
        let first = b.ns;
        let k = l.ncond();
        /* the span's constants first, but those only the ladder's
         * compares read (nir_opt_dce) */
        for p in l.span.0..=l.span.1 {
            let IrNode::Instr(id) = m.nodes[p as usize] else { continue };
            if !matches!(m.instrs[id.0 as usize], IrOp::ConstI32(_)) {
                continue;
            }
            let by_ladder = l.conds[..k]
                .iter()
                .filter(|c| matches!(m.instrs[c.0 as usize], IrOp::Alu(_, [_, s, _]) if s.val.0 == id.0))
                .count();
            if uses[id.0 as usize] as usize != by_ladder {
                b.push(id_of(id))?;
            }
        }
        if l.write {
            let mut cmps = [(0usize, 0usize, ValueId(0)); MAX_LADDER];
            let mut nc = 0usize;
            b.write_cmps(l, 0, l.n, &mut cmps, &mut nc)?;
            for s in 0..l.n {
                b.push(l.loads[s])?;
                let (c, stored) = b.slot_cond(l, s, &cmps)?;
                let arms = if stored { [l.v, l.xs[s]] } else { [l.xs[s], l.v] };
                b.set(l.sels[s], IrOp::Alu(AluOp::Bcsel, [c, arms[0], arms[1]]), l.w)?;
                b.push(l.stores[s])?;
            }
        } else {
            b.read_tree(l, 0, l.n, &mut (0, 0))?;
        }
        l.seq = (first as u32, (b.ns - first) as u32);
    }
    let Build { instrs, comps, prec, next: ext, seq, .. } = b;

    /* renumbered in the order the stage runs */
    let map = scratch.alloc_filled(ext, NONE).map_err(oom)?;
    let r = Renumber { nodes: m.nodes, owner, ladders, seq };
    let mut total = 0u32;
    r.number(m.body, map, &mut total, 0);
    let out = scratch.alloc_filled(m.nodes.len() + nseq, IrNode::Break).map_err(oom)?;
    let mut nout = 0usize;
    let Some(body) = r.layout(m.body, map, out, &mut nout, 0) else { return Ok(None) };
    let fin = scratch.alloc_filled(total as usize, IrOp::ConstI32([0; 4])).map_err(oom)?;
    let fcomps = scratch.alloc_filled(total as usize, 4u8).map_err(oom)?;
    let fprec = scratch.alloc_filled(if prec.is_empty() { 0 } else { total as usize }, Prec::None).map_err(oom)?;
    let laned = m.lanes.len() == n;
    let flanes = scratch.alloc_filled(if laned { total as usize } else { 0 }, 0u8).map_err(oom)?;
    for (old, &new) in map.iter().enumerate() {
        if new == NONE {
            continue;
        }
        let mut op = instrs[old];
        /* a width the ladder left alone: the old instruction as it was */
        if let Some(l) = flanes.get_mut(new as usize) {
            if old < n && op == m.instrs[old] && comps[old] == m.comps_of(ValueId(old as u32)) {
                *l = m.lanes[old];
            }
        }
        let lost = core::cell::Cell::new(false);
        let to = |s: &mut Src| match map.get(s.val.0 as usize) {
            Some(&v) if v != NONE => s.val = ValueId(v),
            _ => lost.set(true),
        };
        match &mut op {
            IrOp::Alu(a, s) => {
                let k = a.arity();
                for j in 0..3 {
                    if j < k {
                        to(&mut s[j]);
                    } else {
                        s[j] = s[k - 1];
                    }
                }
            }
            o => remap_srcs(o, &to),
        }
        if lost.get() {
            return Ok(None);
        }
        fin[new as usize] = op;
        fcomps[new as usize] = comps[old];
        if let (Some(p), Some(&q)) = (fprec.get_mut(new as usize), prec.get(old)) {
            *p = q;
        }
    }
    Ok(Some(Trees { instrs: fin, comps: fcomps, lanes: flanes, nodes: &out[..nout], body, prec: fprec }))
}

/// The stage's nodes with each ladder's span replaced by its new nodes.
struct Renumber<'r> {
    nodes: &'r [IrNode],
    owner: &'r [u32],
    ladders: &'r [Ladder],
    seq: &'r [u32],
}

impl Renumber<'_> {
    /// The ladder whose span node `p` is, and whether `p` is its first.
    fn at(&self, p: usize) -> Option<(&[u32], bool)> {
        let o = *self.owner.get(p)?;
        let l = self.ladders.get(o as usize)?;
        let s = self.seq.get(l.seq.0 as usize..(l.seq.0 + l.seq.1) as usize)?;
        Some((s, p == l.span.0 as usize))
    }

    /// Each value's new id, in the order the stage runs.
    fn number(&self, r: Range, map: &mut [u32], next: &mut u32, depth: usize) {
        if depth > MAX_TREE {
            return;
        }
        for (j, nd) in block(self.nodes, r).iter().enumerate() {
            if let Some((s, first)) = self.at(r.first as usize + j) {
                if first {
                    for &id in s {
                        map[id as usize] = *next;
                        *next += 1;
                    }
                }
                continue;
            }
            match *nd {
                IrNode::Instr(id) => {
                    map[id.0 as usize] = *next;
                    *next += 1;
                }
                IrNode::If { then_, else_, .. } => {
                    self.number(then_, map, next, depth + 1);
                    self.number(else_, map, next, depth + 1);
                }
                IrNode::Loop { body, .. } => self.number(body, map, next, depth + 1),
                _ => {}
            }
        }
    }

    /// Block `r` written at `out[*n..]`, then its nested blocks after it.
    fn layout(&self, r: Range, map: &[u32], out: &mut [IrNode], n: &mut usize, depth: usize) -> Option<Range> {
        if depth > MAX_TREE {
            return None;
        }
        let first = *n;
        let mut put = |nd: IrNode, n: &mut usize| -> Option<()> {
            *out.get_mut(*n)? = nd;
            *n += 1;
            Some(())
        };
        let id = |v: u32| map.get(v as usize).copied().filter(|&x| x != NONE);
        for (j, nd) in block(self.nodes, r).iter().enumerate() {
            if let Some((s, first)) = self.at(r.first as usize + j) {
                if first {
                    for &v in s {
                        put(IrNode::Instr(crate::shaderc::online::ir::InstrId(id(v)?)), n)?;
                    }
                }
                continue;
            }
            let nd = match *nd {
                IrNode::Instr(v) => IrNode::Instr(crate::shaderc::online::ir::InstrId(id(v.0)?)),
                IrNode::If { cond, then_, else_ } => {
                    IrNode::If { cond: Src { val: ValueId(id(cond.val.0)?), swizzle: cond.swizzle }, then_, else_ }
                }
                o => o,
            };
            put(nd, n)?;
        }
        let r2 = Range { first: first as u32, len: (*n - first) as u32 };
        for q in first..*n {
            let nd = match out[q] {
                IrNode::If { cond, then_, else_ } => {
                    let then_ = self.layout(then_, map, out, n, depth + 1)?;
                    let else_ = self.layout(else_, map, out, n, depth + 1)?;
                    IrNode::If { cond, then_, else_ }
                }
                IrNode::Loop { body, do_while } => {
                    IrNode::Loop { body: self.layout(body, map, out, n, depth + 1)?, do_while }
                }
                o => o,
            };
            out[q] = nd;
        }
        Some(r2)
    }
}

fn is_const(op: &IrOp) -> bool {
    matches!(op, IrOp::ConstF32(_))
}

/// `x` is a literal operand of a tree of operation `op`: an integer one
/// for an integer sum or product ([`Tree::reassoc_op`]), else [`is_const`].
fn literal_of(op: AluOp, x: &IrOp) -> bool {
    match op {
        AluOp::Iadd | AluOp::Imul => matches!(x, IrOp::ConstI32(_)),
        _ => is_const(x),
    }
}

/// `gl_type` names a float matrix.
fn is_matrix(gl_type: u16) -> bool {
    use crate::gl::consts as gl;
    let t = gl_type as u32;
    (gl::GL_FLOAT_MAT2..=gl::GL_FLOAT_MAT4).contains(&t) || (gl::GL_FLOAT_MAT2x3..=gl::GL_FLOAT_MAT4x3).contains(&t)
}

/// The columns of a matrix type (1 for any other).
pub fn columns(gl_type: u16) -> u8 {
    use crate::gl::consts as gl;
    match gl_type as u32 {
        gl::GL_FLOAT_MAT2 | gl::GL_FLOAT_MAT2x3 | gl::GL_FLOAT_MAT2x4 => 2,
        gl::GL_FLOAT_MAT3 | gl::GL_FLOAT_MAT3x2 | gl::GL_FLOAT_MAT3x4 => 3,
        gl::GL_FLOAT_MAT4 | gl::GL_FLOAT_MAT4x2 | gl::GL_FLOAT_MAT4x3 => 4,
        _ => 1,
    }
}

/// Whether Mesa 26.2.1 holds the output `d` invariant: the shader names
/// it, or it is a declared variable under `#pragma STDGL invariant(all)`.
/// Mesa gives the pragma to a variable where it applies the declaration's
/// qualifiers (ast_to_hir.cpp:4415-4418, `apply_type_qualifier_to_variable`),
/// and a built-in is made without one (builtin_variables.cpp reads no
/// `all_invariant`): under the pragma alone `gl_Position`, `gl_PointSize`,
/// `gl_FragColor` and `gl_FragData` stay as they are. A built-in is known
/// by its name, whose `gl_` no declared variable may have (section 3.7).
pub fn mesa_invariant(d: &crate::shaderc::online::ir::IoDecl<'_>) -> bool {
    use crate::shaderc::online::ir::Invariance;
    match d.invariant {
        Invariance::No => false,
        Invariance::Declared => true,
        Invariance::Pragma => !d.name.starts_with("gl_"),
    }
}

impl Tree<'_, '_, '_> {
    /// Rebuild the use tables from the instructions.
    fn count(&mut self) {
        self.uses.fill(Use::None);
        self.locals.fill((0, 0, 0));
        self.sites.fill((u32::MAX, u32::MAX));
        let n = self.instrs.len();
        let uses = &mut *self.uses;
        let mut note = |v: ValueId, by: Use| {
            if let Some(u) = uses.get_mut(v.0 as usize) {
                *u = if *u == Use::None { by } else { Use::Many };
            }
        };
        for i in 0..n {
            let op = self.instrs[i];
            match op {
                IrOp::Alu(a, s) => s[..a.arity()].iter().for_each(|s| note(s.val, Use::Alu(i as u32))),
                IrOp::StoreLocal { index: None, src, .. } | IrOp::StoreOutput { src, .. } => {
                    note(src.val, Use::Store(i as u32))
                }
                _ => op.for_each_src(|s| note(s.val, Use::Other)),
            }
            match op {
                IrOp::StoreLocal { local, index, write_mask, .. } => {
                    if let Some(l) = self.locals.get_mut(local.0 as usize) {
                        let decl = self.m.locals[local.0 as usize];
                        let whole = index.is_none()
                            && decl.array_len <= 1
                            && write_mask & 0xf == (1u8 << decl.ty.comps.min(4)) - 1;
                        l.0 = l.0.saturating_add(1);
                        l.1 = l.1.saturating_add(whole as u16);
                    }
                    if let Some(s) = self.sites.get_mut(local.0 as usize) {
                        s.0 = i as u32;
                    }
                }
                IrOp::LoadLocal { local, .. } => {
                    if let Some(l) = self.locals.get_mut(local.0 as usize) {
                        l.2 = l.2.saturating_add(1);
                    }
                    if let Some(s) = self.sites.get_mut(local.0 as usize) {
                        s.1 = i as u32;
                    }
                }
                _ => {}
            }
        }
        self.pos.fill(u32::MAX);
        for (k, nd) in self.m.nodes.iter().enumerate() {
            match *nd {
                IrNode::Instr(id) => {
                    if let Some(p) = self.pos.get_mut(id.0 as usize) {
                        *p = k as u32;
                    }
                }
                IrNode::If { cond, .. } => note(cond.val, Use::Other),
                _ => {}
            }
        }
    }

    /// A vertex shader's member of a uniform struct array at a run-time
    /// index (`s[ui_two].a` of `uniform S s[3]`): the front end's select
    /// tree over every element's member (lower.rs `uniform_leaf`,
    /// `select_among`: `Bcsel(Ieq(i, 0), s[0].a, Bcsel(Ieq(i, 1), s[1].a,
    /// s[2].a))`) becomes the one `LoadUniformIdx` it stands for, the
    /// elements `stride_dw` front-end dwords apart. Mesa never selects: GLSL
    /// IR keeps the deref, `nir_lower_uniforms_to_ubo` makes it a
    /// `load_ubo` at `base + index * stride` and the read is `LD_PKA.i32`
    /// at that byte offset (deqp_vsunif_struct_dynidx). The tree's own
    /// loads and compares are left without a use. A fragment shader keeps
    /// its tree (no reference). `true`: a tree was rewritten.
    fn struct_array_reads(&mut self) -> bool {
        if self.m.stage != crate::shaderc::SHC_STAGE_VERTEX {
            return false;
        }
        let ident = |s: Src, comps: u8| s.swizzle[..usize::from(comps)] == SWIZZLE_IDENTITY[..usize::from(comps)];
        let mut any = false;
        for root in 0..self.instrs.len() {
            let mut cur = ValueId(root as u32);
            let mut index: Option<Src> = None;
            let mut loads = [0u16; 16];
            let mut n = 0usize;
            let mut comps = 0u8;
            let ok = loop {
                let Some(op) = self.op(cur) else { break false };
                match op {
                    IrOp::Alu(AluOp::Bcsel, [c, x, rest]) => {
                        /* `Ieq(i, k)` for the element this arm takes, the
                         * elements in order from 0 */
                        let Some(IrOp::Alu(AluOp::Ieq, [i, kc, _])) = self.op(c.val) else { break false };
                        let Some(IrOp::ConstI32(k)) = self.op(kc.val) else { break false };
                        if k[usize::from(kc.swizzle[0] & 3)] != n as i32 || index.is_some_and(|j| j != i) {
                            break false;
                        }
                        index = Some(i);
                        let Some(IrOp::LoadUniform { dword_off, comps: w }) = self.op(x.val) else { break false };
                        if n >= loads.len() || (n > 0 && w != comps) || !ident(x, w) || !ident(rest, w) {
                            break false;
                        }
                        (loads[n], comps) = (dword_off, w);
                        n += 1;
                        cur = rest.val;
                    }
                    IrOp::LoadUniform { dword_off, comps: w } if n > 0 && w == comps && n < loads.len() => {
                        loads[n] = dword_off;
                        n += 1;
                        break true;
                    }
                    _ => break false,
                }
            };
            let Some(index) = index else { continue };
            if !ok || n < 2 || loads[1] <= loads[0] {
                continue;
            }
            /* indexed by an int uniform itself, the one index the walk
             * addresses (nir.rs `uniform_idx_at`); a computed index
             * (`s[ui_two - 1]`) keeps its tree (no reference: Mesa's
             * `nir_opt_algebraic` shapes the offset arithmetic,
             * deqp_vsunif3_struct_arr_dynidx) */
            let int_uniform = match self.op(index.val) {
                Some(IrOp::LoadUniform { dword_off, .. }) => self.m.uniforms.iter().any(|u| {
                    u.dword_off == dword_off && u32::from(u.gl_type) == crate::gl::consts::GL_INT && u.array_len <= 1
                }),
                _ => false,
            };
            if !int_uniform {
                continue;
            }
            let stride = loads[1] - loads[0];
            if (0..n).any(|k| loads[k] != loads[0] + k as u16 * stride) {
                continue;
            }
            /* each element's member a row of its own named `v[k].member`:
             * a struct array's, not a plain array's element */
            let row = |d: u16| self.m.uniforms.iter().find(|u| u.dword_off == d && u.array_len <= 1);
            let element = |k: usize| {
                row(loads[k]).is_some_and(|u| {
                    u.name.split_once('.').is_some_and(|(b, _)| {
                        b.strip_suffix(']').and_then(|b| b.rsplit_once('[')).and_then(|(_, j)| j.parse::<usize>().ok())
                            == Some(k)
                    })
                })
            };
            if !(0..n).all(element) {
                continue;
            }
            self.instrs[root] =
                IrOp::LoadUniformIdx { base_dw: loads[0], stride_dw: stride, len: n as u16, index, comps };
            self.changed = true;
            any = true;
        }
        any
    }

    fn op(&self, v: ValueId) -> Option<IrOp> {
        self.instrs.get(v.0 as usize).copied()
    }

    fn width(&self, v: ValueId) -> u8 {
        self.comps.get(v.0 as usize).copied().unwrap_or(4)
    }

    fn uses(&self, v: ValueId) -> Use {
        self.uses.get(v.0 as usize).copied().unwrap_or(Use::None)
    }

    /// The class of value `v` (ir.rs `Prec`): `Unknown` where the stage
    /// has no precision tables.
    fn class(&self, v: ValueId) -> Prec {
        self.prec.get(v.0 as usize).copied().unwrap_or(Prec::Unknown)
    }

    /// `v` is an expression in GLSL's tree: an ALU value whose one use is
    /// an ALU operation's operand.
    fn inline(&self, v: ValueId) -> bool {
        matches!(self.op(v), Some(IrOp::Alu(..))) && matches!(self.uses(v), Use::Alu(_))
    }

    /// The operation of a tree node: `fadd` or `fmul`, not a subtraction
    /// (`a - b` is the front end's `fadd(a, fneg(b))`, GLSL's
    /// `ir_binop_sub`, no reduction). For the shader NIR's entry the
    /// origin table says it (ir.rs `Origin`): only a `Plain` one is GLSL's
    /// addition or product, not a subtraction, a division (`fmul(a,
    /// frcp(b))`), a matrix product's term or a built-in's result; and
    /// `a + (-b)` is an addition. The walks' entry keeps its reading.
    fn tree_op(&self, v: ValueId) -> Option<AluOp> {
        if !self.fold {
            if let Some(o) = self.m.origin_of(v) {
                return match self.op(v)? {
                    IrOp::Alu(a @ (AluOp::Fadd | AluOp::Fmul), _) if o == Origin::Plain => Some(a),
                    _ => None,
                };
            }
        }
        match self.op(v)? {
            IrOp::Alu(AluOp::Fadd, s)
                if s[..2].iter().any(|s| matches!(self.op(s.val), Some(IrOp::Alu(AluOp::Fneg, _)))) =>
            {
                None
            }
            IrOp::Alu(a @ (AluOp::Fadd | AluOp::Fmul), _) => Some(a),
            _ => None,
        }
    }

    /// The operation of `v` where it is one of an integer reduction's: a
    /// sum or a product (GLSL's `ir_binop_add` or `ir_binop_mul` of ints)
    /// or, of ints and no bools, `&`, `|` or `^` (ES 3.00;
    /// `ir_binop_bit_and`, `bit_or`, `bit_xor`).
    fn int_op(&self, v: ValueId) -> Option<AluOp> {
        match self.op(v) {
            Some(IrOp::Alu(a @ (AluOp::Iadd | AluOp::Imul), _)) => Some(a),
            Some(IrOp::Alu(a @ (AluOp::Iand | AluOp::Ior | AluOp::Ixor), _)) if !self.is_bool(v) => Some(a),
            _ => None,
        }
    }

    /// The value `v` is a bool.
    fn is_bool(&self, mut v: ValueId) -> bool {
        for _ in 0..=self.instrs.len() {
            v = match self.op(v) {
                Some(IrOp::ConstBool(_)) => return true,
                Some(IrOp::Alu(AluOp::Iand | AluOp::Ior | AluOp::Ixor, s)) => s[0].val,
                Some(IrOp::Alu(AluOp::Bcsel, s)) => s[1].val,
                Some(IrOp::Alu(a, _)) => return a.result_kind([ValueKind::Int; 3]) == ValueKind::Bool,
                Some(IrOp::LoadLocal { local, .. }) => {
                    return self.m.locals.get(local.0 as usize).is_some_and(|d| d.ty.scalar == ScalarType::Bool)
                }
                Some(IrOp::LoadInput { slot, .. }) => return slot == IoSlot::FrontFacing,
                _ => return false,
            };
        }
        false
    }

    /// The value `v` is a `Plain` operation of an integer reduction
    /// ([`Tree::int_op`], [`Tree::int_reduction`]).
    fn int_tree_op(&self, v: ValueId) -> bool {
        self.m.origin_of(v) == Some(Origin::Plain) && self.int_op(v).is_some()
    }

    /// The operation of a node `reassociate_constant` walks: [`Tree::tree_op`]'s,
    /// and for the shader NIR's entry also a `Plain` integer sum or product
    /// (opt_algebraic.cpp:175-216, :266-283 take any type; the walks'
    /// entry keeps floats only). Panfrost has no `int16` (pan_screen.c), so
    /// `lower_precision` puts no conversion inside an integer tree.
    fn reassoc_op(&self, v: ValueId) -> Option<AluOp> {
        if !self.fold && self.m.origin_of(v) == Some(Origin::Plain) {
            if let Some(IrOp::Alu(a @ (AluOp::Iadd | AluOp::Imul), _)) = self.op(v) {
                return Some(a);
            }
        }
        self.tree_op(v)
    }

    /// The operand `s` of `parent` is read whole, lane for lane: no
    /// swizzle and no change of width between them.
    fn direct(&self, parent: ValueId, s: Src) -> bool {
        let w = self.width(parent);
        self.width(s.val) == w && (0..w as usize).all(|i| s.swizzle[i] as usize == i)
    }

    /// The nodes of the chain at `v` as the refusal before this pass
    /// counted them: the tree's single-use links of one operation and
    /// width, at most [`MAX_TREE`] deep.
    fn chain(&self, v: ValueId, depth: usize) -> usize {
        if depth > MAX_TREE {
            return 0;
        }
        let Some(op) = self.tree_op(v) else { return 0 };
        let Some(IrOp::Alu(_, s)) = self.op(v) else { return 0 };
        1 + s[..2]
            .iter()
            .filter(|c| self.inline(c.val) && self.tree_op(c.val) == Some(op) && self.width(c.val) == self.width(v))
            .map(|c| self.chain(c.val, depth + 1))
            .sum::<usize>()
    }

    /// The local `l` may be grafted into its one read
    /// (opt_tree_grafting.cpp:389-401: assigned once, whole, and read once).
    fn graftable(&self, l: usize) -> bool {
        /* a global is no candidate (`is_global`, :393-395) */
        l >= usize::from(self.m.global_locals) && matches!(self.locals.get(l), Some(&(1, 1, 1)))
    }

    /// The block (node range) holding node position `p`: `main`'s body or
    /// a branch or loop body of a node.
    fn block_of(&self, p: u32) -> Option<Range> {
        let inside = |r: Range| p >= r.first && p - r.first < r.len;
        if inside(self.m.body) {
            return Some(self.m.body);
        }
        self.m.nodes.iter().find_map(|nd| match *nd {
            IrNode::If { then_, else_, .. } => [then_, else_].into_iter().find(|&r| inside(r)),
            IrNode::Loop { body, .. } => inside(body).then_some(body),
            _ => None,
        })
    }

    /// GLSL's `do_tree_grafting` (opt_tree_grafting.cpp, run just before
    /// `do_rebalance_tree`, glsl_parser_extras.cpp:2602-2605) at the read
    /// `load`: the right-hand side of the one store of a [`graftable`]
    /// local, its swizzle composed with the read's, and the store, when the
    /// graft moves it to the read. The visitor walks from the store
    /// forward through its basic block (:331-354, the read after it in one
    /// block, no `if` or loop between: :193-200, :271-275), grafts into an
    /// operand or an assignment's right-hand side (:117-141, :176-186,
    /// :257-265), and stops at an assignment of a variable the right-hand
    /// side reads (:154-169).
    ///
    /// [`graftable`]: Tree::graftable
    fn graft(&self, load: Src) -> Option<(Src, u32)> {
        let Some(IrOp::LoadLocal { local, index: None, .. }) = self.op(load.val) else { return None };
        let l = local.0 as usize;
        if !self.graftable(l) || self.run_slot(l) || self.m.locals.get(l).is_none_or(|d| d.array_len > 1) {
            return None;
        }
        if !matches!(self.uses(load.val), Use::Alu(_) | Use::Store(_)) {
            return None;
        }
        /* its one store */
        let store = self.sites.get(l)?.0 as usize;
        let IrOp::StoreLocal { local: x, index: None, src, .. } = *self.instrs.get(store)? else { return None };
        if x != local {
            return None;
        }
        let (ps, pr) = (*self.pos.get(store)?, *self.pos.get(load.val.0 as usize)?);
        if ps == u32::MAX || pr == u32::MAX || ps >= pr {
            return None;
        }
        let b = self.block_of(ps)?;
        if pr - b.first >= b.len {
            return None;
        }
        /* the locals the right-hand side reads */
        let mut tree = [ValueId(0); MAX_TREE];
        let mut n = 1usize;
        tree[0] = src.val;
        let mut k = 0usize;
        let mut reads = [u32::MAX; MAX_TREE];
        let mut nr = 0usize;
        while k < n {
            let v = tree[k];
            k += 1;
            match self.op(v)? {
                IrOp::Alu(a, s) => {
                    for x in &s[..a.arity()] {
                        if !tree[..n].contains(&x.val) {
                            if n == MAX_TREE {
                                return None;
                            }
                            tree[n] = x.val;
                            n += 1;
                        }
                    }
                }
                IrOp::LoadLocal { local: x, index, .. } => {
                    if index.is_some() || nr == MAX_TREE {
                        return None;
                    }
                    reads[nr] = x.0;
                    nr += 1;
                }
                IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_) | IrOp::LoadUniform { .. } => {}
                IrOp::LoadInput { .. } => {}
                _ => return None,
            }
        }
        for nd in &self.m.nodes[ps as usize + 1..pr as usize] {
            let IrNode::Instr(id) = *nd else { return None };
            if let Some(IrOp::StoreLocal { local: x, .. }) = self.op(ValueId(id.0)) {
                if reads[..nr].contains(&x.0) {
                    return None;
                }
            }
        }
        let swizzle = core::array::from_fn(|i| src.swizzle[load.swizzle[i] as usize & 3]);
        Some((Src { val: src.val, swizzle }, store as u32))
    }

    /// The read `s` is grafted ([`Tree::graft`]) and what it becomes is an
    /// expression: that expression (a `const` local's is its constant,
    /// ast_to_hir.cpp:4841-4873, no expression).
    fn graft_expr(&self, s: Src) -> Option<Src> {
        let (g, store) = self.graft(s)?;
        let konst = matches!(self.m.origin_of(ValueId(store)), Some(Origin::Init { konst: true }));
        (!konst && matches!(self.op(g.val), Some(IrOp::Alu(..)))).then_some(g)
    }

    /// The value the store `u` writes is grafted into its local's read
    /// ([`Tree::graft`]): that read, else `None`.
    fn grafted_to(&self, u: u32) -> Option<ValueId> {
        let Some(IrOp::StoreLocal { local, index: None, .. }) = self.op(ValueId(u)) else { return None };
        if !self.graftable(local.0 as usize) {
            return None;
        }
        /* its one read, after the store */
        let load = ValueId(self.sites.get(local.0 as usize)?.1);
        if load.0 <= u || !matches!(self.op(load), Some(IrOp::LoadLocal { local: x, .. }) if x == local) {
            return None;
        }
        self.graft(Src::id(load)).is_some_and(|(_, s)| s == u).then_some(load)
    }

    /// The local `l` is one slot of a variable of several ([`same_run`]
    /// with a neighbour): a matrix's column, an array's element or a
    /// struct's leaf.
    fn run_slot(&self, l: usize) -> bool {
        same_run(self.m.locals, l, l + 1) || l.checked_sub(1).is_some_and(|k| same_run(self.m.locals, k, l))
    }

    /// A variable stored at `storage` (16 bits `Medium`, 32 bits `High`)
    /// read by a tree of `class`. Mesa's `lower_precision` runs first
    /// (glsl_parser_extras.cpp:2491, before :2597-2610), and it converts a
    /// read whose storage is not its tree's width: an `f2fmp` of a 32-bit
    /// variable in a Medium tree (lower_precision.cpp:723-735; an input is
    /// never 16-bit storage, :1022-1060), an `f2f32` of a 16-bit one in a
    /// High tree (:1226-1260). The conversion is an expression of another
    /// operation, which ends the reduction (`Err(Not)`). A width or class
    /// not known: `Err(Unknown)`.
    fn read_at(storage: Prec, class: Prec) -> Result<bool, Reduction> {
        match (storage, class) {
            (Prec::High, Prec::High) | (Prec::Medium, Prec::Medium) => Ok(false),
            (Prec::High | Prec::Medium, Prec::High | Prec::Medium) => Err(Reduction::Not),
            _ => Err(Reduction::Unknown),
        }
    }

    /// GLSL's view of a leaf of a tree of `class`: a constant
    /// (`Some(true)`), a variable dereference (`Some(false)`), or a
    /// dereference that ends the reduction (`None` in `Err(Not)`: an array
    /// or record dereference, or a read Mesa converts, [`Tree::read_at`]),
    /// or a value whose GLSL form is not known (`Err(Unknown)`).
    fn leaf(&self, mut s: Src, class: Prec) -> Result<bool, Reduction> {
        let m = self.m;
        /* a loop over the grafts, not a call for each: a chain of copies
         * is as long as the shader makes it */
        loop {
            return match self.op(s.val).ok_or(Reduction::Unknown)? {
                IrOp::ConstF32(_) => Ok(true),
                IrOp::LoadUniform { dword_off, .. } => {
                    let u = m
                        .uniforms
                        .iter()
                        .find(|u| {
                            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                                && dword_off >= u.dword_off
                                && dword_off < u.dword_off + u.dwords.max(1)
                        })
                        .ok_or(Reduction::Unknown)?;
                    /* an array element, a matrix column or a struct member is
                     * an `ir_dereference_array`/`_record` (:219-226) */
                    if u.array_len > 1 || u.inner > 1 || is_matrix(u.gl_type) || u.name.contains(['.', '[']) {
                        return Err(Reduction::Not);
                    }
                    /* a mediump or lowp float uniform is fp16 storage
                     * (`fp16_const_buffers`, lower_precision.cpp:1026-1031) */
                    Self::read_at(if (self.fp16)(u.name) { Prec::Medium } else { Prec::High }, class)
                }
                IrOp::LoadInput { slot: IoSlot::Attrib(loc) | IoSlot::Varying(loc), .. } => {
                    let col = |d: &&crate::shaderc::online::ir::IoDecl<'_>| {
                        let n = if d.name.contains('[') { 1 } else { columns(d.gl_type) };
                        matches!(d.kind, IoKind::Attribute | IoKind::Varying)
                            && loc >= d.location
                            && loc < d.location.saturating_add(n)
                            && is_matrix(d.gl_type)
                    };
                    if m.inputs.iter().any(|d| col(&d)) {
                        return Err(Reduction::Not);
                    }
                    Self::read_at(Prec::High, class)
                }
                IrOp::LoadInput { .. } => Self::read_at(Prec::High, class),
                IrOp::LoadLocal { index: Some(_), .. } | IrOp::LoadUniformIdx { .. } => Err(Reduction::Not),
                /* a parameter copied whole from a variable, read more than
                 * once: a dereference of the parameter */
                IrOp::LoadLocal { index: None, .. } if self.uses(s.val) == Use::Many => Self::read_at(PARAMETER, class),
                IrOp::LoadLocal { local, index: None, .. } => {
                    let l = local.0 as usize;
                    /* a matrix local's column, an array element or a struct
                     * member is an `ir_dereference_array`/`_record` (:219-226),
                     * as a matrix attribute's column is (case 80's
                     * `s[1][1] + d[1][0] + ..`) */
                    if m.locals.get(l).is_some_and(|d| d.array_len > 1) || self.run_slot(l) {
                        return Err(Reduction::Not);
                    }
                    /* a graft keeps the read's conversion (on the grafted
                     * value), so a converted read ends it either way */
                    Self::read_at(m.local_prec_of(local), class)?;
                    match self.graft(s) {
                        /* not grafted: a dereference of the local */
                        None => Ok(false),
                        Some((g, store)) => {
                            /* a `const` local's right-hand side is its folded
                             * constant (ast_to_hir.cpp:4841-4873) */
                            if let Some(Origin::Init { konst: true }) = m.origin_of(ValueId(store)) {
                                return Ok(true);
                            }
                            match self.op(g.val) {
                                /* an expression is the caller's ([`Tree::reduction`]) */
                                Some(IrOp::Alu(..)) | None => Err(Reduction::Unknown),
                                Some(_) => {
                                    s = g;
                                    continue;
                                }
                            }
                        }
                    }
                }
                _ => Err(Reduction::Unknown),
            };
        }
    }

    /// `is_reduction` (opt_rebalance_tree.cpp:201-257) over the tree at
    /// `root`, an `fadd` or `fmul`, on the tree `lower_precision` left: an
    /// expression of another class than the root's is a conversion in
    /// Mesa's tree (an `f2f32` of a Medium root under a High tree, :819-856
    /// of lower_precision.cpp), which ends it, and so does a converted
    /// leaf ([`Tree::read_at`]).
    fn reduction(&self, root: ValueId) -> Reduction {
        let Some(op) = self.tree_op(root) else { return Reduction::Not };
        let w = self.width(root);
        let class = self.class(root);
        let known = |p: Prec| matches!(p, Prec::High | Prec::Medium);
        let mut n = 0usize;
        let mut konst = false;
        let mut unknown = !known(class);
        let mut stack = [ValueId(0); MAX_TREE];
        let mut sp = 0usize;
        stack[sp] = root;
        sp += 1;
        while sp > 0 {
            sp -= 1;
            let v = stack[sp];
            /* an expression of another operation or type ends it */
            if self.tree_op(v) != Some(op) || self.width(v) != w {
                return Reduction::Not;
            }
            if self.class(v) != class {
                if known(self.class(v)) && known(class) {
                    return Reduction::Not;
                }
                unknown = true;
            }
            n += 1;
            let Some(IrOp::Alu(_, s)) = self.op(v) else { return Reduction::Unknown };
            for c in &s[..2] {
                /* a grafted read is the right-hand side it was assigned,
                 * an expression of the tree (its read's conversion
                 * first, [`Tree::leaf`]) */
                if let (Some(g), Some(IrOp::LoadLocal { local, .. })) = (self.graft_expr(*c), self.op(c.val)) {
                    match Self::read_at(self.m.local_prec_of(local), class) {
                        Ok(_) => {}
                        Err(Reduction::Not) => return Reduction::Not,
                        Err(_) => unknown = true,
                    }
                    if !matches!(self.uses(g.val), Use::Store(_)) {
                        unknown = true;
                    } else if self.direct(v, g) {
                        if sp == MAX_TREE {
                            return Reduction::Unknown;
                        }
                        stack[sp] = g.val;
                        sp += 1;
                    } else if self.width(g.val) != self.width(v) {
                        return Reduction::Not;
                    } else {
                        unknown = true;
                    }
                    continue;
                }
                if matches!(self.op(c.val), Some(IrOp::Alu(..))) {
                    if !self.inline(c.val) {
                        /* a value of several uses: a dereference of the
                         * parameter it was the argument of, a variable
                         * leaf (a swizzle of one is no expression) */
                        match Self::read_at(PARAMETER, class) {
                            Ok(_) => {}
                            Err(Reduction::Not) => return Reduction::Not,
                            Err(_) => unknown = true,
                        }
                    } else if self.direct(v, *c) {
                        if sp == MAX_TREE {
                            return Reduction::Unknown;
                        }
                        stack[sp] = c.val;
                        sp += 1;
                    } else if self.width(c.val) != self.width(v) {
                        return Reduction::Not;
                    } else {
                        /* a swizzle of an expression */
                        unknown = true;
                    }
                    continue;
                }
                match self.leaf(*c, class) {
                    Ok(true) if konst => return Reduction::Not,
                    Ok(true) => konst = true,
                    Ok(false) => {}
                    Err(Reduction::Not) => return Reduction::Not,
                    Err(_) => unknown = true,
                }
            }
        }
        if unknown {
            Reduction::Unknown
        } else {
            Reduction::Yes(n)
        }
    }

    /// The statement of the tree at `v` assigns an `invariant` output, or
    /// a local `propagate_invariance` made invariant ([`invariant_locals`]):
    /// both passes skip it (opt_rebalance_tree.cpp:151-163,
    /// opt_algebraic.cpp's `visit_enter(ir_assignment)`).
    fn invariant(&self, mut v: ValueId) -> bool {
        for _ in 0..self.instrs.len() {
            match self.uses(v) {
                Use::Alu(u) => v = ValueId(u),
                Use::Store(u) => match self.grafted_to(u) {
                    /* a grafted value is in its read's statement */
                    Some(load) => v = load,
                    None => {
                        return match self.op(ValueId(u)) {
                            Some(IrOp::StoreOutput { slot, .. }) => {
                                self.m.outputs.iter().any(|d| d.slot() == slot && mesa_invariant(d))
                            }
                            Some(IrOp::StoreLocal { local, .. }) => {
                                self.invariant_local.get(local.0 as usize) == Some(&true)
                            }
                            _ => false,
                        };
                    }
                },
                _ => return false,
            }
        }
        false
    }

    /// The tree at the root `v` (an ALU value that is no operand
    /// expression) is a whole assignment's right-hand side, which the
    /// rebalance visitor does not handle (:151-163): one use, a store of
    /// every lane of the variable, lane for lane.
    fn whole_rhs(&self, v: ValueId) -> bool {
        let Use::Store(u) = self.uses(v) else { return false };
        let w = self.width(v);
        let identity = |s: Src| (0..w as usize).all(|i| s.swizzle[i] as usize == i);
        match self.op(ValueId(u)) {
            Some(IrOp::StoreLocal { local, index: None, src, write_mask }) => {
                let Some(d) = self.m.locals.get(local.0 as usize) else { return false };
                /* a 32-bit value assigned to a 16-bit variable is the
                 * operand of its `f2fmp` (lower_precision.cpp:1160-1191) */
                let narrowed = self.m.local_prec_of(local) == Prec::Medium && self.m.prec_of(v) == Prec::High;
                d.array_len <= 1
                    && d.ty.comps == w
                    && write_mask & 0xf == (1u8 << w.min(4)) - 1
                    && identity(src)
                    && !narrowed
            }
            Some(IrOp::StoreOutput { slot, src }) => {
                self.m.outputs.iter().any(|d| d.slot() == slot && d.components == w) && identity(src)
            }
            _ => false,
        }
    }

    /// The store `u` is to an expanded call's `param` or `return_tmp`
    /// ([`Tree::call_var`]).
    fn call_rvalue(&self, u: u32) -> bool {
        matches!(self.op(ValueId(u)), Some(IrOp::StoreLocal { local, .. }) if (self.call_var)(local))
    }

    /// The value `v` is a `return`'s of an inlined function
    /// ([`Module::returns`]): Mesa's passes see it in the function, an
    /// `ir_return`'s rvalue, which the rebalance visitor handles
    /// (`ir_rvalue_enter_visitor::visit_enter(ir_return)`), not the
    /// right-hand side of the caller's assignment the IR stores it with.
    fn returned(&self, v: ValueId) -> bool {
        self.returns && self.m.returns.contains(&v)
    }

    /// Where the value `v` is in GLSL's tree after the grafts
    /// ([`Tree::graft`]): the read it is grafted into, in turn; else `v`.
    fn graft_site(&self, mut v: ValueId) -> ValueId {
        for _ in 0..MAX_TREE {
            let Use::Store(u) = self.uses(v) else { break };
            let Some(load) = self.grafted_to(u) else { break };
            v = load;
        }
        v
    }

    /// The operations of an integer reduction at `v` (`iadd` or `imul` of
    /// GLSL's `ir_binop_add` or `ir_binop_mul`, opt_rebalance_tree.cpp
    /// :166-183): `v` and its single-use operands of the same operation
    /// and width, as [`Tree::chain`] counts a float one.
    fn int_chain(&self, v: ValueId, op: AluOp, depth: usize) -> usize {
        let Some(IrOp::Alu(a, s)) = self.op(v) else { return 0 };
        if a != op || self.m.origin_of(v) != Some(Origin::Plain) || depth > MAX_TREE {
            return 0;
        }
        1 + s[..2]
            .iter()
            .filter(|c| self.inline(c.val) && self.width(c.val) == self.width(v))
            .map(|c| self.int_chain(c.val, op, depth + 1))
            .sum::<usize>()
    }

    /// `is_reduction` (opt_rebalance_tree.cpp:201-257) over the integer
    /// tree at `root`, an `iadd` or `imul` of [`Tree::int_chain`], on the
    /// tree `do_tree_grafting` leaves (its grafted reads are their
    /// right-hand sides, [`Tree::graft`]). GLSL's `opt_algebraic` runs
    /// after the rebalance (glsl_parser_extras.cpp:2604-2605), and its
    /// integer trees hold their constant expressions unfolded (an
    /// `ivec4(..) * ivec4(..)` of constants is an expression, a constructor
    /// of constants is one constant), so the verdict is the IR's tree's:
    /// an expression of another operation or width ends the reduction
    /// (`ird->operation`, `ird->type`), as a second constant does
    /// (`contains_constant`) and an array or record dereference (a local
    /// or uniform array's element, a matrix column, a struct member). A
    /// value of several uses is a variable leaf, as [`Tree::reduction`]
    /// takes it. Panfrost has no `int16` (pan_screen.c), so
    /// `lower_precision` puts no conversion inside an integer tree. What
    /// the IR does not tell (an operand of another origin, a swizzle of an
    /// expression of the tree's width) is `Unknown`.
    fn int_reduction(&self, root: ValueId) -> Reduction {
        let Some(op) = self.int_op(root) else { return Reduction::Not };
        let w = self.width(root);
        let mut n = 0usize;
        let mut konst = false;
        let mut unknown = false;
        let mut stack = [ValueId(0); MAX_TREE];
        let mut sp = 1usize;
        stack[0] = root;
        while sp > 0 {
            sp -= 1;
            let v = stack[sp];
            let Some(IrOp::Alu(a, s)) = self.op(v) else { return Reduction::Unknown };
            if a != op || self.width(v) != w {
                return Reduction::Not;
            }
            if self.m.origin_of(v) != Some(Origin::Plain) {
                unknown = true;
            }
            n += 1;
            for c in &s[..2] {
                /* a grafted read is its right-hand side; a `const`
                 * local's is its folded constant (ast_to_hir.cpp:4841-4873) */
                let (c, grafted) = match self.graft(*c) {
                    Some((_, store))
                        if matches!(self.m.origin_of(ValueId(store)), Some(Origin::Init { konst: true })) =>
                    {
                        if konst {
                            return Reduction::Not;
                        }
                        konst = true;
                        continue;
                    }
                    Some((g, _)) => (g, true),
                    None => (*c, false),
                };
                match self.op(c.val) {
                    Some(IrOp::Alu(b, _)) if grafted || self.inline(c.val) => {
                        if b != op || self.width(c.val) != w {
                            return Reduction::Not;
                        }
                        if !self.direct(v, c) {
                            unknown = true;
                        } else if sp == MAX_TREE {
                            return Reduction::Unknown;
                        } else {
                            stack[sp] = c.val;
                            sp += 1;
                        }
                    }
                    /* a value of several uses: a variable leaf */
                    Some(IrOp::Alu(..)) => {}
                    Some(IrOp::ConstI32(_) | IrOp::ConstF32(_)) => {
                        if konst {
                            return Reduction::Not;
                        }
                        konst = true;
                    }
                    Some(IrOp::LoadLocal { index: Some(_), .. } | IrOp::LoadUniformIdx { .. }) => {
                        return Reduction::Not
                    }
                    Some(IrOp::LoadLocal { local, index: None, .. }) => {
                        let l = local.0 as usize;
                        if self.m.locals.get(l).is_some_and(|d| d.array_len > 1) || self.run_slot(l) {
                            return Reduction::Not;
                        }
                    }
                    Some(IrOp::LoadUniform { dword_off, .. }) => {
                        let Some(u) = self.m.uniforms.iter().find(|u| {
                            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                                && dword_off >= u.dword_off
                                && dword_off < u.dword_off + u.dwords.max(1)
                        }) else {
                            return Reduction::Unknown;
                        };
                        if u.array_len > 1 || u.inner > 1 || is_matrix(u.gl_type) || u.name.contains(['.', '[']) {
                            return Reduction::Not;
                        }
                    }
                    Some(IrOp::LoadInput { .. }) => {}
                    _ => unknown = true,
                }
            }
        }
        if unknown {
            Reduction::Unknown
        } else {
            Reduction::Yes(n)
        }
    }

    /// The tree `v` is in has a root nothing reads: an expression GLSL
    /// makes no instruction of (an expression statement), which no pass
    /// sees (from_ir/statements.rs `dropped`).
    fn unread_tree(&self, v: ValueId) -> bool {
        let mut x = v;
        for _ in 0..self.instrs.len() {
            match self.uses(x) {
                Use::Alu(p) => x = ValueId(p),
                Use::None => return true,
                _ => return false,
            }
        }
        false
    }

    /// `do_rebalance_tree` over the stage.
    fn rebalance(&mut self) -> Result<(), MaliError> {
        let n = self.instrs.len();
        /* the shader NIR's entry: GLSL rebalances an integer reduction as
         * a float one (opt_rebalance_tree.cpp:166-183), which
         * [`Tree::visit`] does ([`Tree::int_reduction`]); a chain of three
         * or more operations of one whose `is_reduction` the IR does not
         * tell is refused */
        if !self.fold {
            for i in 0..n {
                let v = ValueId(i as u32);
                if let Some(op) = self.int_op(v) {
                    if self.int_chain(v, op, 0) >= 3
                        && !self.unread_tree(v)
                        && self.int_reduction(v) == Reduction::Unknown
                    {
                        return Err(MaliError::Rebalance);
                    }
                }
            }
        }
        for i in 0..n {
            let v = ValueId(i as u32);
            if !matches!(self.op(v), Some(IrOp::Alu(..))) || self.inline(v) || self.invariant(v) {
                continue;
            }
            let handled = match self.uses(v) {
                Use::None => continue,
                /* a value of several uses is a call's argument, an
                 * rvalue the visitor handles (`visit_enter(ir_call)` of
                 * ir_rvalue_enter_visitor), and a leaf of its readers'
                 * trees ([`Tree::reduction`]) */
                Use::Many => true,
                /* a return's value, or a value grafted into one */
                _ if self.returned(v) || self.returned(self.graft_site(v)) => true,
                /* an expanded call's argument stored in its `param`, or
                 * the callee's return value in its `return_tmp`: an
                 * rvalue of the `ir_call` (as a value of several uses
                 * above) or of the `ir_return` in GLSL */
                Use::Store(u) if self.call_rvalue(u) => true,
                _ => !self.whole_rhs(self.graft_site(v)),
            };
            self.visit(v, handled, 0)?;
        }
        Ok(())
    }

    /// The rvalue enter visitor at `v`: `handle_rvalue` (:299-327) when
    /// `handled`, then each operand expression of the (rebuilt) tree.
    fn visit(&mut self, v: ValueId, handled: bool, depth: usize) -> Result<(), MaliError> {
        if depth > MAX_TREE {
            return Err(MaliError::Rebalance);
        }
        if handled && self.tree_op(v).is_some() {
            match self.reduction(v) {
                Reduction::Yes(k) if k > 2 => self.dsw(v)?,
                Reduction::Unknown if self.chain(v, 0) >= 3 => return Err(MaliError::Rebalance),
                _ => {}
            }
        } else if handled && !self.fold && self.int_tree_op(v) {
            /* an integer reduction: `is_reduction` takes any type
             * (opt_rebalance_tree.cpp:201-257); an unknown one is refused
             * in [`Tree::rebalance`] */
            if let Reduction::Yes(k) = self.int_reduction(v) {
                if k > 2 {
                    self.dsw(v)?;
                }
            }
        }
        let Some(IrOp::Alu(a, s)) = self.op(v) else { return Ok(()) };
        for c in s.iter().take(a.arity()) {
            if self.inline(c.val) {
                self.visit(c.val, true, depth + 1)?;
            }
        }
        Ok(())
    }

    /// `handle_expression` (:259-281) on the reduction at `root`: the tree
    /// under a pseudo root `0.0 + tree` to a vine and back, then the
    /// result written over the tree's instructions in its post-order (the
    /// order glsl_to_nir emits it), each leaf load where it is first read,
    /// after the statements of the span that are not the tree's.
    fn dsw(&mut self, root: ValueId) -> Result<(), MaliError> {
        let mut rec = [(0u32, [Child::L(Src::id(ValueId(0))); 2]); MAX_TREE + 1];
        let mut nrec = 1usize;
        /* build: record 0 the pseudo root */
        let mut work = [(0usize, ValueId(0)); MAX_TREE];
        let mut nw = 0usize;
        rec[1].0 = root.0;
        nrec += 1;
        work[nw] = (1, root);
        nw += 1;
        rec[0].1 = [Child::L(Src::id(ValueId(u32::MAX))), Child::E(1)];
        while nw > 0 {
            nw -= 1;
            let (k, v) = work[nw];
            let Some(IrOp::Alu(_, s)) = self.op(v) else { return Err(MaliError::Defect(Defect::IrIndex)) };
            for j in 0..2 {
                rec[k].1[j] = if self.inline(s[j].val) && matches!(self.op(s[j].val), Some(IrOp::Alu(..))) {
                    if nrec > MAX_TREE || nw == MAX_TREE {
                        return Err(MaliError::Rebalance);
                    }
                    rec[nrec].0 = s[j].val.0;
                    work[nw] = (nrec, s[j].val);
                    nw += 1;
                    nrec += 1;
                    Child::E(nrec - 1)
                } else if self.graft_expr(s[j]).is_some() {
                    /* a grafted right-hand side inside the tree: its
                     * instructions are before its store, away from the
                     * tree's, and the store goes with the graft (not
                     * rebuilt here) */
                    return Err(MaliError::Rebalance);
                } else {
                    Child::L(s[j])
                };
            }
        }
        let size = tree_to_vine(&mut rec);
        vine_to_tree(&mut rec, size);
        let Child::E(top) = rec[0].1[1] else { return Err(MaliError::Defect(Defect::IrIndex)) };
        /* the post-order of the new tree, leaves included */
        let mut seq = [Child::L(Src::id(ValueId(0))); 2 * MAX_TREE + 2];
        let mut nseq = 0usize;
        post_order(&rec, top, &mut seq, &mut nseq)?;
        /* the span the tree's instructions take in the node list, in
         * ascending value order: an expression or a leaf load of the tree,
         * or a statement GLSL emits before it (below) */
        let first = rec[1..nrec].iter().map(|r| r.0).min().ok_or(MaliError::Defect(Defect::IrIndex))?;
        if rec[1..nrec].iter().any(|r| r.0 > root.0) {
            return Err(MaliError::Rebalance);
        }
        let (p0, p1) = (self.pos[first as usize], self.pos[root.0 as usize]);
        if p0 == u32::MAX || p1 == u32::MAX || p0 > p1 {
            return Err(MaliError::Rebalance);
        }
        let span = &self.m.nodes[p0 as usize..=p1 as usize];
        let mut ids = [0u32; 2 * MAX_TREE + 2];
        let mut nids = 0usize;
        for nd in span {
            let IrNode::Instr(id) = *nd else { return Err(MaliError::Rebalance) };
            if nids == ids.len() || (nids > 0 && ids[nids - 1] >= id.0) {
                return Err(MaliError::Rebalance);
            }
            ids[nids] = id.0;
            nids += 1;
        }
        /* the sequence restricted to the span: each id once */
        let mut order = [0u32; 2 * MAX_TREE + 2];
        let mut nord = 0usize;
        for c in &seq[..nseq] {
            let id = match *c {
                Child::E(k) => rec[k].0,
                Child::L(s) => s.val.0,
            };
            if !ids[..nids].contains(&id) || order[..nord].contains(&id) {
                continue;
            }
            if let Child::L(s) = *c {
                if !matches!(
                    self.op(s.val),
                    Some(
                        IrOp::ConstF32(_)
                            | IrOp::ConstI32(_)
                            | IrOp::LoadUniform { .. }
                            | IrOp::LoadInput { .. }
                            | IrOp::LoadLocal { index: None, .. }
                    )
                ) {
                    return Err(MaliError::Rebalance);
                }
            }
            order[nord] = id;
            nord += 1;
        }
        /* the span's other instructions, a constructor's lane stores
         * (`vec_ctor.x = ..`, ast_function.cpp:1619-1632) and what they
         * store: statements GLSL emits before the tree's own (the shader
         * NIR's entry keeps its origin table in place: not moved there) */
        let ntree = nord;
        let mut other = [0u32; 2 * MAX_TREE + 2];
        let mut nother = 0usize;
        for &id in &ids[..nids] {
            if !order[..ntree].contains(&id) {
                other[nother] = id;
                nother += 1;
            }
        }
        if nother > 0 {
            if !self.fold {
                return Err(MaliError::Rebalance);
            }
            /* a leaf read of a local stays after every store of it, and
             * no moved instruction reads one of the tree's */
            let after = |t: u32, l| {
                other[..nother]
                    .iter()
                    .any(|&o| o > t && matches!(self.instrs[o as usize], IrOp::StoreLocal { local, .. } if local == l))
            };
            let late_read = order[..ntree]
                .iter()
                .any(|&t| matches!(self.instrs[t as usize], IrOp::LoadLocal { local, .. } if after(t, local)));
            let reads_tree = other[..nother].iter().any(|&o| {
                let mut r = false;
                self.instrs[o as usize].for_each_src(|s| r |= order[..ntree].contains(&s.val.0));
                r
            });
            if late_read || reads_tree {
                return Err(MaliError::Rebalance);
            }
            order.copy_within(0..ntree, nother);
            order[..nother].copy_from_slice(&other[..nother]);
            nord += nother;
        }
        /* an `if` reads no value of the span (the node list stays) */
        if self.m.nodes.iter().any(|nd| matches!(nd, IrNode::If { cond, .. } if ids[..nids].contains(&cond.val.0))) {
            return Err(MaliError::Rebalance);
        }
        /* old id order[j] becomes ids[j] */
        let map = |v: u32| -> u32 { order[..nord].iter().position(|&o| o == v).map_or(v, |j| ids[j]) };
        let old: [IrOp; 2 * MAX_TREE + 2] =
            core::array::from_fn(|j| if j < nord { self.instrs[order[j] as usize] } else { IrOp::ConstF32([0; 4]) });
        let oldc: [u8; 2 * MAX_TREE + 2] =
            core::array::from_fn(|j| if j < nord { self.comps[order[j] as usize] } else { 0 });
        let oldp: [Prec; 2 * MAX_TREE + 2] =
            core::array::from_fn(|j| if j < nord { self.class(ValueId(order[j])) } else { Prec::None });
        /* a reduction's expressions are all of its root's class
         * ([`Tree::reduction`]), and a leaf keeps its own */
        let root_class = self.class(root);
        let w = self.width(root);
        let olds: [Splat; 2 * MAX_TREE + 2] = core::array::from_fn(|j| {
            self.splat.get(order[j] as usize).copied().filter(|_| j < nord).unwrap_or(Splat::None)
        });
        /* `update_types` (:283-299), operands first: an operation is as
         * wide as the wider of its operands, so two scalars paired in a
         * vector's tree (`v * a * b * c` is `(v * a) * (b * c)`) are a
         * scalar, which its reader reads in each lane. A scalar leaf is one
         * the splat table says is read so; without the table (`passes`)
         * and for a constant, which it does not record, the root's width */
        let mut scalar = [false; MAX_TREE + 1];
        let table = !self.splat.is_empty() && w > 1;
        let one = |c: Child, scalar: &[bool; MAX_TREE + 1]| match c {
            Child::E(e) => scalar[e],
            Child::L(s) => self.splat.get(s.val.0 as usize) == Some(&Splat::Scalar),
        };
        for c in seq[..nseq].iter().filter(|_| table) {
            if let Child::E(k) = *c {
                scalar[k] = one(rec[k].1[0], &scalar) && one(rec[k].1[1], &scalar);
            }
        }
        for j in 0..nord {
            let to = ids[j] as usize;
            let k = rec[1..nrec].iter().position(|r| r.0 == order[j]).map(|k| k + 1);
            self.instrs[to] = match k {
                Some(k) => {
                    let IrOp::Alu(a, _) = old[j] else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    let src = |c: Child| match c {
                        Child::E(e) if scalar[e] => Src { val: ValueId(map(rec[e].0)), swizzle: [0; 4] },
                        Child::E(e) => Src::id(ValueId(map(rec[e].0))),
                        Child::L(s) => Src { val: ValueId(map(s.val.0)), swizzle: s.swizzle },
                    };
                    let (x, y) = (src(rec[k].1[0]), src(rec[k].1[1]));
                    IrOp::Alu(a, [x, y, y])
                }
                None => {
                    let mut o = old[j];
                    remap_srcs(&mut o, &|s: &mut Src| s.val = ValueId(map(s.val.0)));
                    o
                }
            };
            self.comps[to] = match k {
                Some(k) if scalar[k] => 1,
                Some(_) => w,
                None => oldc[j],
            };
            /* the root keeps its place and its reader */
            if let Some(sp) = self.splat.get_mut(to).filter(|_| ids[j] != root.0) {
                *sp = match k {
                    Some(k) if scalar[k] => Splat::Scalar,
                    Some(_) => Splat::None,
                    None => olds[j],
                };
            }
            if let Some(p) = self.prec.get_mut(to) {
                *p = if k.is_some() { root_class } else { oldp[j] };
            }
        }
        /* every other read of a moved leaf; the tree's value stays at the
         * root's id, the last of the span */
        let remap = |s: &mut Src| {
            if s.val != root {
                s.val = ValueId(map(s.val.0));
            }
        };
        for i in 0..self.instrs.len() {
            if !ids[..nids].contains(&(i as u32)) {
                remap_srcs(&mut self.instrs[i], &remap);
            }
        }
        self.changed = true;
        self.count();
        Ok(())
    }

    /// `do_algebraic`'s `reassociate_constant` over the stage, bottom-up
    /// (an rvalue visitor: each expression after its operands).
    fn reassociate(&mut self) -> Result<(), MaliError> {
        for i in 0..self.instrs.len() {
            let v = ValueId(i as u32);
            let Some(op) = self.reassoc_op(v) else { continue };
            let Some(IrOp::Alu(_, s)) = self.op(v) else { continue };
            if self.invariant(v) {
                continue;
            }
            let c = [0, 1].map(|k| self.op(s[k].val).as_ref().is_some_and(|x| literal_of(op, x)));
            let at = match c {
                [true, false] => 0,
                [false, true] => 1,
                _ => continue,
            };
            let other = s[1 - at];
            /* `op_expr`: an operand expression (one use, no swizzle) */
            if !self.inline(other.val) {
                continue;
            }
            /* a shape the rule cannot take on a constant expression: the
             * GLSL front end folds that whole before `do_algebraic` runs
             * ([`Tree::const_expr`]), so no rule applies; it is left to the
             * builders. A refusal changes nothing, so the tree is as it was */
            match self.reassociate_constant(v, at, op, other, false, 0) {
                Err(MaliError::ArithConstant) if self.const_expr(other) => continue,
                r => r?,
            };
        }
        Ok(())
    }

    /// `reassociate_constant(ir1, const_index, constant, ir2)`
    /// (:175-216): `ir1`'s constant operand `at` down the tree at `ir2`
    /// (reached from `ir1` through operands of `op`; `mixed`: a change of
    /// width on the way).
    fn reassociate_constant(
        &mut self,
        ir1: ValueId,
        at: usize,
        op: AluOp,
        ir2s: Src,
        mixed: bool,
        depth: usize,
    ) -> Result<bool, MaliError> {
        let ir2 = ir2s.val;
        if depth > MAX_TREE || !self.inline(ir2) || self.reassoc_op(ir2) != Some(op) {
            return Ok(false);
        }
        /* `lower_precision` ran first: where `ir2` is of another class
         * than `ir1`, Mesa's tree holds a conversion between them, an
         * expression of another operation, and the walk stops there
         * (:179-180); a class not known: refused. An integer tree has no
         * class and no conversion in it ([`Tree::reassoc_op`]) */
        match (self.class(ir1), self.class(ir2)) {
            _ if matches!(op, AluOp::Iadd | AluOp::Imul) => {}
            (Prec::High, Prec::High) | (Prec::Medium, Prec::Medium) => {}
            (Prec::High | Prec::Medium, Prec::High | Prec::Medium) => return Ok(false),
            _ => return Err(MaliError::ArithConstant),
        }
        let Some(IrOp::Alu(_, s2)) = self.op(ir2) else { return Ok(false) };
        /* a swizzle is no `as_expression()`; a scalar operand of a vector
         * operation is */
        let parent = match self.uses(ir2) {
            Use::Alu(p) => ValueId(p),
            _ => return Ok(false),
        };
        let mut mixed = mixed;
        if !self.direct(parent, ir2s) {
            if self.width(ir2) == self.width(parent) {
                return Ok(false);
            }
            mixed = true;
        }
        let c2 = [0, 1].map(|k| self.op(s2[k].val).as_ref().is_some_and(|x| literal_of(op, x)));
        let swap = match c2 {
            [true, true] => return Ok(false),
            [true, false] => Some(1),
            [false, true] => Some(0),
            _ => None,
        };
        if let Some(k2) = swap {
            if mixed {
                /* a constant expression whole (`exp(asin(0.0) * 1.25)`,
                 * `exp(-0.5 * e)` of a `const float e`, the `* log2(e)` of
                 * `exp` read in a vector): the GLSL front end folds it
                 * before `do_algebraic` sees it, and so does the walk
                 * (deqp_cfrand_r3_*) */
                if self.const_tree(Src::id(ir1)) {
                    return Ok(false);
                }
                return Err(MaliError::ArithConstant);
            }
            /* reassociate_operands(ir1, const_index, ir2, k2) */
            let Some(IrOp::Alu(a1, mut s1)) = self.op(ir1) else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let mut s2 = s2;
            core::mem::swap(&mut s1[at], &mut s2[k2]);
            if !self.fold {
                /* `update_type(ir2)` (opt_algebraic.cpp:140-147): the two
                 * constants' operation takes a vector operand's type, a
                 * scalar's when both are scalars (each read in one lane);
                 * a vector `ir2` made a scalar is not built (its width and
                 * its reader's broadcast) */
                let w2 = self.width(ir2);
                let scalar = |s: Src| (0..w2 as usize).all(|i| s.swizzle[i] == s.swizzle[0]);
                if w2 > 1 && scalar(s2[0]) && scalar(s2[1]) {
                    /* `ir2` becomes a float of two scalar constants: its
                     * one lane, which its reader reads in each of its
                     * lanes (glsl_to_nir's vector-scalar operation) */
                    if self.uses(ir2) != Use::Alu(parent.0) || parent == ir1 {
                        return Err(MaliError::ArithConstant);
                    }
                    let Some(sp) = self.splat.get_mut(ir2.0 as usize) else {
                        return Err(MaliError::ArithConstant);
                    };
                    *sp = Splat::Scalar;
                    s2 = s2.map(|x| Src { swizzle: [x.swizzle[0]; 4], ..x });
                    self.comps[ir2.0 as usize] = 1;
                    let Some(IrOp::Alu(ap, mut sp)) = self.op(parent) else {
                        return Err(MaliError::Defect(Defect::IrIndex));
                    };
                    for x in sp.iter_mut() {
                        if x.val == ir2 {
                            x.swizzle = [0; 4];
                        }
                    }
                    self.instrs[parent.0 as usize] = IrOp::Alu(ap, sp);
                }
            }
            s1[2] = s1[1];
            self.instrs[ir1.0 as usize] = IrOp::Alu(a1, s1);
            if !self.fold {
                /* the swap alone (opt_algebraic.cpp:148-166): `ir2` is now
                 * the operation of the two constants, for NIR to fold */
                let Some(IrOp::Alu(a2, _)) = self.op(ir2) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                s2[2] = s2[1];
                self.instrs[ir2.0 as usize] = IrOp::Alu(a2, s2);
                self.changed = true;
                self.count();
                return Ok(true);
            }
            /* the two constants meet: nir_opt_constant_folding */
            let lane = |s: Src, i: usize| match self.op(s.val) {
                Some(IrOp::ConstF32(b)) => f32::from_bits(b[s.swizzle[i] as usize & 3]),
                _ => 0.0,
            };
            let folded: [u32; 4] = core::array::from_fn(|i| {
                let (x, y) = (lane(s2[0], i), lane(s2[1], i));
                match op {
                    AluOp::Fmul => (x * y).to_bits(),
                    _ => (x + y).to_bits(),
                }
            });
            self.instrs[ir2.0 as usize] = IrOp::ConstF32(folded);
            self.comps[ir2.0 as usize] = 4;
            /* the folded constant is read whole, lane for lane */
            if let Some(IrOp::Alu(ap, mut sp)) = self.op(parent) {
                for x in sp.iter_mut() {
                    if x.val == ir2 {
                        x.swizzle = SWIZZLE_IDENTITY;
                    }
                }
                self.instrs[parent.0 as usize] = IrOp::Alu(ap, sp);
            }
            self.changed = true;
            self.count();
            return Ok(true);
        }
        for k in 0..2 {
            if self.reassociate_constant(ir1, at, op, s2[k], mixed, depth + 1)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Tree<'_, '_, '_> {
    /// NIR's `fneg(fneg(a))` -> `fcanonicalize(a)` -> `a`
    /// (nir_opt_algebraic.py:230, :161-167), after the GLSL passes, which
    /// see the negations: each read of the outer negation reads `a`
    /// through both swizzles, and the pair is left without a use for the
    /// builders' dead-code elimination (algfold_negneg.expect.json: the
    /// colour's lanes are the uniforms themselves, `V2F32_TO_V2F16 r0,
    /// u2.w0, u2.w1`).
    fn negneg(&mut self) {
        let n = self.instrs.len();
        let through = |instrs: &[IrOp], s: Src| -> Option<Src> {
            let IrOp::Alu(AluOp::Fneg, [a, ..]) = *instrs.get(s.val.0 as usize)? else { return None };
            let IrOp::Alu(AluOp::Fneg, [b, ..]) = *instrs.get(a.val.0 as usize)? else { return None };
            let swizzle = core::array::from_fn(|i| b.swizzle[a.swizzle[s.swizzle[i] as usize & 3] as usize & 3]);
            Some(Src { val: b.val, swizzle })
        };
        let mut any = false;
        for i in 0..n {
            let mut op = self.instrs[i];
            let mut hit = false;
            remap_srcs_mut(&mut op, &mut |s: &mut Src| {
                if let Some(t) = through(self.instrs, *s) {
                    *s = t;
                    hit = true;
                }
            });
            if hit {
                self.instrs[i] = op;
                any = true;
            }
        }
        if any {
            self.changed = true;
            self.count();
        }
    }
}

impl Tree<'_, '_, '_> {
    /// `fmul(fneg(a), b)` is `fneg(fmul(a, b))` (nir_opt_algebraic.py:2387,
    /// a commutative match: `a` the fneg's source, first, on whichever
    /// side the fneg stood) for a negated literal: glsl_to_nir gives
    /// `x * -3.0` as `fmul(x, fneg(3.0))`, and the GL linker's loop runs
    /// `nir_opt_algebraic` before `nir_opt_constant_folding`
    /// (gl_nir_linker.c:102-103), so the rule takes the product before the
    /// constant is folded. Measured: `vec4(a2 * -3.0, 0.0, 1.0)` is
    /// `FMA.v2f16 r0, u2.w0, r0^` (3.0 first) then `FADD.v2f16 r0,
    /// r0^.neg, 0x0.neg` (tools/mali/testdata/negmul_*). The builders fold
    /// `fneg(3.0)` into `-3.0` before they see the product, so it is
    /// rewritten here, in place: the fneg (read by the product alone)
    /// becomes the product of the literal and the other operand, and the
    /// product its negation. That needs the other operand made before the
    /// fneg; for a literal first (`-3.0 * x`) the operand's instructions
    /// move over the fneg's place first ([`Tree::hoist_operand`]), and one
    /// that cannot move is refused ([`MaliError::ArithConstant`]); a 1.0
    /// needs neither, both forms make it `fneg(x)` (:292, :296). A product
    /// read by `fmin` or `fmax` may be
    /// GLSL's `clamp` that NIR sees as `fsat` (the rule's
    /// `is_used_by_non_fsat`): refused the same way. A product of a product
    /// (`x * u * -3.0`) takes a reassociation next (`fmul(fmul(a, b), #c)`,
    /// measured: Mesa computes `x * 3.0` first, then `* u`, negmul_three),
    /// made by [`Tree::neg_chain`].
    fn neg_products(&mut self) -> Result<(), MaliError> {
        let n = self.instrs.len();
        let mut any = false;
        for p in 0..n {
            let IrOp::Alu(AluOp::Fmul, s) = self.instrs[p] else { continue };
            let lit = |t: &Self, q: usize, k: usize| -> Option<(usize, Src)> {
                let IrOp::Alu(AluOp::Fmul, s) = *t.instrs.get(q)? else { return None };
                let id = s[k].val.0 as usize;
                let IrOp::Alu(AluOp::Fneg, [c, ..]) = *t.instrs.get(id)? else { return None };
                matches!(t.instrs.get(c.val.0 as usize)?, IrOp::ConstF32(_)).then_some((id, c))
            };
            let (k, (nid, c)) = match (lit(self, p, 0), lit(self, p, 1)) {
                /* a product of two negated literals is a constant
                 * expression: the GLSL front end folds it whole before NIR
                 * (kfold K2; deqp_kfold_k2_neglit_expr_vs's `-8.0 * -1.5`) */
                (Some(_), Some(_)) => match self.const_product(Src::id(ValueId(p as u32)), 0) {
                    Some(v) => {
                        self.instrs[p] = IrOp::ConstF32(v);
                        any = true;
                        continue;
                    }
                    None => return Err(MaliError::ArithConstant),
                },
                (Some(x), None) => (0, x),
                (None, Some(x)) => (1, x),
                (None, None) => continue,
            };
            let w = usize::from(self.comps[p]).clamp(1, 4);
            let swizzle: [u8; 4] = core::array::from_fn(|i| c.swizzle[s[k].swizzle[i] as usize & 3]);
            let IrOp::ConstF32(v) = self.instrs[c.val.0 as usize] else { continue };
            let read = &swizzle[..w];
            let one = read.iter().all(|&l| v[l as usize & 3] == 0x3f80_0000);
            /* a vector whose lanes differ and one of which is 0.0 or 1.0
             * (`x * -vec2(1.0, 2.0)`, `x * -vec2(0.0, 2.0)`) in a highp
             * fragment shader: Mesa folds those lanes away (`FADD.f32 r1,
             * r1^, r1^` for the 2.0 lane alone, a pushed constant for the
             * 0.0 lane), ours keeps the product (negmul_highp_lanes*). The
             * same vectors are byte-equal in a mediump fragment shader and
             * in the vertex stage (negmul_mediump_lanes*, negmul_vs_lanes) */
            let splat = read.iter().all(|&l| v[l as usize & 3] == v[read[0] as usize & 3]);
            let folded_lane = read.iter().any(|&l| matches!(v[l as usize & 3] & !F32_NEG_ZERO, 0 | 0x3f80_0000));
            if self.highp_fragment && !splat && folded_lane {
                return Err(MaliError::ArithConstant);
            }
            let other = s[1 - k];
            /* `is_used_by_non_fsat` (nir_search_helpers.h:477-492): read by
             * `fsat` alone. The rule still fires in that pass, as the
             * replaced `fmin` leaves its `fmax` in the program until DCE
             * (nir_search.c:744-750), but :1105 turns `fsat(fneg(fmul(a,
             * b)))` back into `fsat(fmul(fneg(a), b))`, the product as
             * written (measured: negsat_clamp, negsat_clamp_one). Another
             * product with a negated literal may be the same value in
             * Mesa (CSE: two `a2 * -2.0` are one), read by more than the
             * `fsat`: not taken then (negsat_twice) */
            let twin = self.instrs.iter().enumerate().any(|(q, op)| {
                q != p
                    && matches!(*op, IrOp::Alu(AluOp::Fmul, _))
                    && (lit(self, q, 0).is_some() || lit(self, q, 1).is_some())
            });
            /* only where it is measured: a highp fragment shader's product of
             * one or two lanes (a vertex position's clamp and a vec3's
             * differ for other, older reasons; refused as before) */
            let measured = self.highp_fragment && self.comps[p] <= 2;
            if measured && !twin && self.readers(p).count() > 0 && self.readers(p).all(|(j, _)| self.fsat_of(j, p)) {
                continue;
            }
            /* a clamp's `fmin`/`fmax` reading the product, itself or
             * through a local it is stored to (`vec2 t = a2 * -2.0;
             * clamp(t, 0.0, 1.0)`: Mesa folds the clamp into the `FMA`) */
            let clamp_op = |op: &IrOp| matches!(op, IrOp::Alu(AluOp::Fmin | AluOp::Fmax, _));
            let direct = self.readers(p).any(|(_, op)| clamp_op(op));
            let via_local = self.readers(p).any(|(_, op)| match *op {
                IrOp::StoreLocal { local, .. } => self.instrs.iter().enumerate().any(|(l, o)| {
                    matches!(*o, IrOp::LoadLocal { local: at, .. } if at == local)
                        && self.readers(l).any(|(_, r)| clamp_op(r))
                }),
                _ => false,
            });
            let clamped = direct || (via_local && !one);
            let placed = self.uses[nid] == Use::Alu(p as u32) && (other.val.0 as usize) < nid;
            let chain = matches!(self.instrs.get(other.val.0 as usize), Some(IrOp::Alu(AluOp::Fmul, _)));
            if one && !clamped {
                continue;
            }
            /* a literal first in a mediump fragment shader (`-2.0 * d * d`,
             * gm2_fsmisc_6): left as it is, to the walk, whose product of a
             * negative constant is `fneg(fmul(c, x))` (nir_fs.rs `Fs::op`;
             * `FADD.v2f16 r1, r0.h00, r0.h00`, `FMA.v2f16 r0, r1^.h00,
             * r0^.h00, 0x0.neg`, `FADD.v2f16 r0, r0^.neg.h00, 0x0.neg`) */
            let mediump_fragment = self.m.stage == crate::shaderc::SHC_STAGE_FRAGMENT && !self.highp_fragment;
            if mediump_fragment && w == 1 && !placed && !clamped && !chain {
                continue;
            }
            /* a negated literal times a product of literals (`16.0 * 0.25
             * * -0.25`, deqp_kfold_k2_chain_cond_vs): a constant expression
             * likewise */
            if chain && !clamped {
                if let Some(v) = self.const_product(Src::id(ValueId(p as u32)), 0) {
                    self.instrs[p] = IrOp::ConstF32(v);
                    any = true;
                    continue;
                }
                /* a negated literal times a product of a constant
                 * expression that is not of literals alone (`-16.0 * 1.0 *
                 * sqrt(1.0) * -1.25`, `-3.75 * tan(vec2(..) * vec2(..)).t`,
                 * a global's initializer): the GLSL front end folds it whole
                 * before NIR (ast_to_hir.cpp:4793-4873), no rule of NIR
                 * sees the product. Folded here when every lane folds
                 * ([`Tree::fold_glsl_const`], Mesa's bits), else left to the walk
                 * (deqp_cfrand_r4_*) */
                if self.const_tree(other) {
                    any |= self.fold_glsl_const(p, w);
                    continue;
                }
            }
            /* where the rule cannot be taken (each refusal below changes
             * nothing): a negated literal times a constant expression of
             * other operations (`-0.375` read by `asin`'s expansion, `-3.75
             * * tan(vec2(..))`) is folded whole by the GLSL front end
             * ([`Tree::const_expr`]), so no rule applies; the literal takes
             * its negation ([`Tree::neg_literal_folded`]) and the product
             * is left to the builders. Where the rule can be taken it is,
             * as before */
            if clamped {
                if self.neg_literal_folded(p, nid, c, other) {
                    any = true;
                    continue;
                }
                return Err(MaliError::ArithConstant);
            }
            if chain {
                match self.neg_chain(p, nid, c, swizzle, other) {
                    Ok(()) => any = true,
                    Err(MaliError::ArithConstant) if self.neg_literal_folded(p, nid, c, other) => any = true,
                    Err(e) => return Err(e),
                }
                continue;
            }
            /* a literal first (`-3.0 * x`): the operand's instructions move
             * up one place, over the fneg's, and the place they leave
             * before the product takes it ([`Tree::hoist_operand`]) */
            let (nid, other) = match placed {
                true => (nid, other),
                false => match self.hoist_operand(nid, other, p) {
                    Some(x) => x,
                    /* a literal read by more than one product (`-2.0 *
                     * a` of a matrix: one `fneg(2.0)` for every column)
                     * has no place for a product per reader: left to the
                     * walks, the negated literal first, as the rule writes
                     * `fneg(fmul(a, b))` with `a` the literal. The vertex
                     * walk takes a mediump column pair ([`super::nir`]'s
                     * `vs_alu16`; deqp_constprod_litfirst_mat_vs), the
                     * mediump fragment walk a column of two or four lanes
                     * (`Fs::op`; deqp_constprod_litfirst_mat_fs,
                     * deqp_arithconst2_negmat4_fs). A mat3's column in a
                     * fragment shader loses its odd lanes' products there
                     * (deqp_arithconst2_negmat3_fs): refused */
                    None if self.shared_neg_literal(nid)
                        && (self.m.stage == crate::shaderc::SHC_STAGE_VERTEX
                            || (mediump_fragment && (w == 2 || w == 4))) =>
                    {
                        if k == 1 {
                            self.instrs[p] = IrOp::Alu(AluOp::Fmul, [s[1], s[0], s[0]]);
                        }
                        any = true;
                        continue;
                    }
                    None if self.neg_literal_folded(p, nid, c, other) => {
                        any = true;
                        continue;
                    }
                    /* a negated literal times a constant expression that
                     * is not a product of literals, the fneg read by more
                     * than the product (`asin(-0.875)`, whose
                     * small-argument arm the front end gives as `-0.875 *
                     * fma(0.765625, 1/6, 1.0)`, the fneg read by the other
                     * arm's `fabs` and `fsign` too): the GLSL front end
                     * folds the whole built-in call before NIR, and so
                     * does the walk; no rule of NIR sees the product
                     * (deqp_cfrand_r2_*) */
                    None if self.const_tree(other) => {
                        any |= self.fold_glsl_const(p, w);
                        continue;
                    }
                    None => return Err(MaliError::ArithConstant),
                },
            };
            self.instrs[nid] = IrOp::Alu(AluOp::Fmul, [Src { val: c.val, swizzle }, other, other]);
            self.comps[nid] = self.comps[p];
            /* the product moves to the fneg's place: its class with it */
            if let Some(&q) = self.prec.get(p) {
                self.prec[nid] = q;
            }
            self.instrs[p] = IrOp::Alu(AluOp::Fneg, [Src::id(ValueId(nid as u32)); 3]);
            any = true;
        }
        if any {
            self.changed = true;
            self.count();
        }
        Ok(())
    }

    /// No input, uniform, texel or local is under `s`: every leaf of its
    /// tree is a literal (at most [`MAX_TREE`] instructions looked at, a
    /// larger tree is not one).
    fn const_tree(&self, s: Src) -> bool {
        let mut stack = [ValueId(0); MAX_TREE];
        let (mut top, mut seen) = (1, 0);
        stack[0] = s.val;
        while top > 0 {
            top -= 1;
            seen += 1;
            if seen > MAX_TREE {
                return false;
            }
            match self.instrs.get(stack[top].0 as usize) {
                Some(IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_)) => {}
                /* a variable whose one store is a constant expression (a
                 * `const` variable, or one GLSL's `do_constant_variable`
                 * finds assigned a single constant): GLSL reads its folded
                 * constant (ast_to_hir.cpp:4841-4873, ir_constant_variable.cpp) */
                Some(&IrOp::LoadLocal { local, index: None, comps }) => {
                    let Some(v) = self.const_store(local, stack[top], comps) else { return false };
                    if top == MAX_TREE {
                        return false;
                    }
                    stack[top] = v.val;
                    top += 1;
                }
                Some(IrOp::Alu(_, srcs)) => {
                    /* each operand once (a unary or binary operation
                     * repeats its last one) */
                    for (k, x) in srcs.iter().enumerate() {
                        if srcs[..k].iter().any(|y| y.val == x.val) {
                            continue;
                        }
                        if top == MAX_TREE {
                            return false;
                        }
                        stack[top] = x.val;
                        top += 1;
                    }
                }
                _ => return false,
            }
        }
        true
    }

    /// The source of the one store of `local` (lane `l` of the local is
    /// lane `l` of it), read whole by `load` (`comps` lanes): the store
    /// writes no element, all the lanes the read reads, and stands in
    /// `main`'s body before the read; nothing else writes the local.
    fn const_store(&self, local: LocalId, load: ValueId, comps: u8) -> Option<Src> {
        if self.m.locals.get(local.0 as usize).is_none_or(|d| d.array_len > 1) {
            return None;
        }
        let mut stores = self
            .instrs
            .iter()
            .enumerate()
            .filter(|(_, op)| matches!(**op, IrOp::StoreLocal { local: x, .. } if x == local));
        let (store, &IrOp::StoreLocal { index: None, src, write_mask, .. }) = stores.next()? else { return None };
        let read = (1u8 << comps.min(4)) - 1;
        let (ps, pr) = (*self.pos.get(store)?, *self.pos.get(load.0 as usize)?);
        /* in `main`'s body, outside any `if` or loop */
        let body = self.m.body;
        let top = self.block_of(ps).is_some_and(|b| b.first == body.first && b.len == body.len);
        (stores.next().is_none() && write_mask & read == read && top && pr != u32::MAX && ps < pr).then_some(src)
    }

    /// Value `p`, of `w` lanes, a constant expression, becomes its folded
    /// literal when every lane folds ([`Tree::glsl_lane`]); false, and `p`
    /// left as it is, otherwise.
    fn fold_glsl_const(&mut self, p: usize, w: usize) -> bool {
        let l: [Option<u32>; 4] = core::array::from_fn(|i| self.glsl_lane(Src::id(ValueId(p as u32)), i, 0));
        if !l[..w].iter().all(Option::is_some) {
            return false;
        }
        self.instrs[p] = IrOp::ConstF32(core::array::from_fn(|i| l[i.min(w - 1)].unwrap_or(0)));
        true
    }

    /// Lane `i` of `s`, a constant expression ([`Tree::const_tree`]), as
    /// the GLSL front end folds it before NIR (`ir_constant_expression.cpp`,
    /// binary32): each operation as [`Tree::exact_lane`] computes it, the
    /// built-ins with Mesa's bits ([`mesa_fold::fold_glsl`]), and a product
    /// by a reciprocal, `fmul(a, frcp(b))`, as GLSL's `ir_binop_div`, one
    /// rounding (`a / b`, and `tan` is `sin / cos`, builtin_functions.cpp
    /// `_tan`). A local's lane is its one store's ([`Tree::const_store`]).
    /// `None`: no constant, not finite, or not folded here.
    fn glsl_lane(&self, s: Src, i: usize, depth: usize) -> Option<u32> {
        if depth > MAX_TREE {
            return None;
        }
        let l = s.swizzle[i & 3] as usize & 3;
        let lane = |x: Src| self.glsl_lane(x, l, depth + 1);
        let finite = |x: u32| f32::from_bits(x).is_finite().then_some(x);
        match *self.instrs.get(s.val.0 as usize)? {
            IrOp::ConstF32(v) => Some(v[l]),
            IrOp::ConstI32(v) => Some(v[l] as u32),
            IrOp::ConstBool(v) => Some(u32::from(v[l])),
            IrOp::LoadLocal { local, index: None, comps } => lane(self.const_store(local, s.val, comps)?),
            IrOp::Alu(AluOp::Fneg, [a, ..]) => Some(lane(a)? ^ F32_NEG_ZERO),
            IrOp::Alu(AluOp::Fmul, [a, b, _]) => {
                let rcp = |x: Src| match self.instrs.get(x.val.0 as usize) {
                    Some(&IrOp::Alu(AluOp::Frcp, [d, ..])) => Some(Src {
                        val: d.val,
                        swizzle: core::array::from_fn(|k| d.swizzle[x.swizzle[k] as usize & 3]),
                    }),
                    _ => None,
                };
                let (x, y) = match (rcp(a), rcp(b)) {
                    (None, Some(d)) => (lane(a)?, self.glsl_lane(d, l, depth + 1)?),
                    (Some(d), None) => (lane(b)?, self.glsl_lane(d, l, depth + 1)?),
                    _ => return finite((f32::from_bits(lane(a)?) * f32::from_bits(lane(b)?)).to_bits()),
                };
                finite((f32::from_bits(x) / f32::from_bits(y)).to_bits())
            }
            IrOp::Alu(op, srcs) => {
                let n = op.arity();
                let mut k = [Lane::Bot; 3];
                for (d, x) in k.iter_mut().zip(&srcs[..n]) {
                    *d = Lane::K(lane(*x)?);
                }
                match self.exact_lane(op, &k[..n])? {
                    Lane::K(x) => Some(x),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// `nid`, a negated literal, is read by two or more products and by
    /// nothing else.
    fn shared_neg_literal(&self, nid: usize) -> bool {
        self.uses[nid] == Use::Many
            && self.readers(nid).count() > 1
            && self.readers(nid).all(|(_, op)| matches!(*op, IrOp::Alu(AluOp::Fmul, _)))
    }

    /// A negated literal times a product, `fmul(fmul(a, b), fneg(#c))` in
    /// either order (`x * u * -2.0`, `-2.0 * (x * u)`, `log(x) * -2.0`):
    /// the rule of [`Tree::neg_products`] makes it `fneg(fmul(c, fmul(a,
    /// b)))`, and the new product takes the next rule of the same pass
    /// (nir_algebraic.c adds the instructions it builds to its worklist):
    ///
    /// - neither `a` nor `b` a constant and the inner product read once:
    ///   "Propagate constants up multiplication chains"
    ///   (nir_opt_algebraic.py:2394), `fneg(fmul(fmul(a, c), b))`, `a` the
    ///   inner product's first operand (nir_search tries the operands as
    ///   written first). Measured: `(e * j) * -2.0` and `-2.0 * (e * j)` in a
    ///   mediump fragment shader are both `FADD.v2f16 r1, r0.h00, r0.h00`
    ///   (`e * 2.0`), `FMA.v2f16 r0, r1^.h00, r0^.h11, 0x0.neg`, `FADD.v2f16
    ///   r0, r0^.neg.h00, 0x0.neg` (deqp_negproducts_chain_*);
    /// - one of them a constant `#k` (GLSL's `log(x)` is `flog2(x) *
    ///   ln 2`): "Reassociate constants in add/mul chains" (:2406), `fneg(
    ///   fmul(fmul(c, k), b))`, the constants folded in binary32 by
    ///   `nir_opt_constant_folding` before the precision lowering
    ///   (deqp_negproducts_log_*).
    ///
    /// The inner product's first lanes are the outer one's (read without a
    /// swizzle, read by it alone). Its instructions are rewritten in the places the
    /// shape already holds: the inner product's, the fneg's and the outer
    /// product's (a literal first moves the operand's instructions up over
    /// the fneg's place, [`Tree::hoist_operand`]; a literal second made
    /// after the inner product moves the literal into the inner product's
    /// place). Anything else is refused ([`MaliError::ArithConstant`]).
    fn neg_chain(&mut self, p: usize, nid: usize, c: Src, swizzle: [u8; 4], other: Src) -> Result<(), MaliError> {
        let refuse = Err(MaliError::ArithConstant);
        let w = usize::from(self.comps[p]).clamp(1, 4);
        let inner = other.val.0 as usize;
        let cid = c.val.0 as usize;
        let (IrOp::Alu(AluOp::Fmul, [a, b, _]), IrOp::ConstF32(v)) = (self.instrs[inner], self.instrs[cid]) else {
            return refuse;
        };
        let once = |t: &Self, id: usize| t.uses[id] == Use::Alu(p as u32);
        if !once(self, inner)
            || !once(self, nid)
            || usize::from(self.comps[inner]) < w
            || other.swizzle[..w] != SWIZZLE_IDENTITY[..w]
        {
            return refuse;
        }
        let konst = |t: &Self, s: Src| match t.instrs.get(s.val.0 as usize) {
            Some(IrOp::ConstF32(k)) => Some(*k),
            _ => None,
        };
        let class = self.prec.get(p).copied();
        let set = |t: &mut Self, at: usize, op: IrOp| {
            t.instrs[at] = op;
            t.comps[at] = t.comps[p];
            if let Some(q) = class {
                t.prec[at] = q;
            }
        };
        let id = |at: usize| Src::id(ValueId(at as u32));
        let r = match (konst(self, a), konst(self, b)) {
            (None, None) => {
                /* the places of `fmul(a, c)` and of its product with `b` */
                let (q, r, a, b, lit) = if nid > inner {
                    if cid < inner {
                        (inner, nid, a, b, c.val)
                    } else if self.uses[cid] == Use::Alu(nid as u32) {
                        /* the literal, read by the fneg alone, moves to the
                         * inner product's place, the product to its own */
                        self.instrs[inner] = self.instrs[cid];
                        self.comps[inner] = self.comps[cid];
                        if let (Some(&k), Some(_)) = (self.prec.get(cid), class) {
                            self.prec[inner] = k;
                        }
                        (cid, nid, a, b, ValueId(inner as u32))
                    } else {
                        return refuse;
                    }
                } else {
                    let (x, moved) = self.hoist_operand(nid, other, p).ok_or(MaliError::ArithConstant)?;
                    let at = moved.val.0 as usize;
                    let IrOp::Alu(AluOp::Fmul, [a, b, _]) = self.instrs[at] else { return refuse };
                    (at, x, a, b, c.val)
                };
                let lit = Src { val: lit, swizzle };
                set(self, q, IrOp::Alu(AluOp::Fmul, [a, lit, lit]));
                set(self, r, IrOp::Alu(AluOp::Fmul, [id(q), b, b]));
                r
            }
            (Some(k), None) | (None, Some(k)) => {
                let (ks, b) = if konst(self, a).is_some() { (a, b) } else { (b, a) };
                let folded: [u32; 4] = core::array::from_fn(|i| {
                    let x = f32::from_bits(v[swizzle[i] as usize & 3]);
                    let y = f32::from_bits(k[ks.swizzle[i] as usize & 3]);
                    (x * y).to_bits()
                });
                /* the folded constant before the product of it and `b` */
                let (kat, r) = if nid > inner { (inner, nid) } else { (nid, inner) };
                set(self, kat, IrOp::ConstF32(folded));
                set(self, r, IrOp::Alu(AluOp::Fmul, [id(kat), b, b]));
                r
            }
            (Some(_), Some(_)) => return refuse,
        };
        self.instrs[p] = IrOp::Alu(AluOp::Fneg, [id(r); 3]);
        Ok(())
    }

    /// The lanes of `s` when it is a product of float literals, each
    /// literal as written or negated: what the GLSL front end's constant
    /// folder makes of such an expression before NIR
    /// (`ir_constant_expression.cpp`: binary32 `a * b`, left to right,
    /// unfused). `None` when anything else is under it.
    fn const_product(&self, s: Src, depth: usize) -> Option<[u32; 4]> {
        if depth > 16 {
            return None;
        }
        let v = match *self.instrs.get(s.val.0 as usize)? {
            IrOp::ConstF32(v) => v,
            IrOp::Alu(AluOp::Fneg, [x, ..]) => self.const_product(x, depth + 1)?.map(|b| b ^ 0x8000_0000),
            IrOp::Alu(AluOp::Fmul, [x, y, _]) => {
                let (x, y) = (self.const_product(x, depth + 1)?, self.const_product(y, depth + 1)?);
                core::array::from_fn(|i| (f32::from_bits(x[i]) * f32::from_bits(y[i])).to_bits())
            }
            _ => return None,
        };
        Some(core::array::from_fn(|i| v[s.swizzle[i] as usize & 3]))
    }

    /// The fneg `nid` of the literal `c` becomes the negated literal when
    /// every reader of it is an operation whose result is a constant
    /// expression ([`Tree::const_expr`]; the product `p`, whose other
    /// operand is `other`, among them; `asin(-0.375)`'s expansion reads the
    /// literal at several places): the GLSL front end gives `-0.375` as one
    /// constant (ir_constant_expression.cpp folds the negation), and each
    /// such reader is folded whole before the rules see it. Exact: a
    /// negation only flips the sign bit, and a product's rounding is
    /// symmetric in sign. False, and nothing changed, otherwise.
    fn neg_literal_folded(&mut self, p: usize, nid: usize, c: Src, other: Src) -> bool {
        if !self.const_expr(other) {
            return false;
        }
        let folded = |t: &Self, j: usize, op: &IrOp| {
            j == p || (matches!(op, IrOp::Alu(..)) && t.const_expr(Src::id(ValueId(j as u32))))
        };
        if !self.readers(nid).all(|(j, op)| folded(self, j, op)) {
            return false;
        }
        let Some(&IrOp::ConstF32(v)) = self.instrs.get(c.val.0 as usize) else { return false };
        self.instrs[nid] = IrOp::ConstF32(core::array::from_fn(|i| v[c.swizzle[i] as usize & 3] ^ 0x8000_0000));
        true
    }

    /// Value `s` is a constant expression: only literals under it, through
    /// operations and the reads of a constant global (no input, uniform or
    /// texel). The GLSL front end folds
    /// such an expression whole before `do_algebraic` and NIR see it
    /// (`ir_constant_expression.cpp`; a built-in call of constant
    /// arguments, `asin(-0.375)`, `exp(acos(1.0))`, `-3.75 * tan(...)`,
    /// by its body: ast_function.cpp `generate_call`, GLSL ES 1.00
    /// included), so no algebraic rule of these passes applies to one. A
    /// rule that cannot take such an expression leaves it to the builders
    /// instead of refusing it; one that can still takes it, as the walks
    /// expect (`-2.0 * cos(float(false))`, deqp_c1_vredchain_rnd_*_52, is
    /// built as `fneg(fmul(2.0, ..))`). Measured:
    /// `shaders.random.all_features.*` (deqp_negchain2_*). A walk of more
    /// than [`MAX_CONST_WALK`] steps answers no (refused, as before).
    fn const_expr(&self, s: Src) -> bool {
        let mut budget = MAX_CONST_WALK;
        self.const_walk(s, 0, &mut budget)
    }

    /// [`Tree::const_expr`], `budget` the steps left.
    fn const_walk(&self, s: Src, depth: usize, budget: &mut usize) -> bool {
        if depth > MAX_TREE || *budget == 0 {
            return false;
        }
        *budget -= 1;
        match self.instrs.get(s.val.0 as usize) {
            Some(IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_)) => true,
            Some(&IrOp::Alu(o, srcs)) => srcs[..o.arity()].iter().all(|&x| self.const_walk(x, depth + 1, budget)),
            /* a `const` global the front end kept as a variable (its
             * initializer not folded there, `const float e = sqrt(..).p`),
             * or the temporary of a constructor in one (`vec3(3.5, g, b)`,
             * stored lane by lane): GLSL reads its `constant_value`
             * (ir_constant_expression.cpp
             * `ir_dereference_variable::constant_expression_value`).
             * Taken for a global every store of which is a constant
             * expression at no index, made before any read of it */
            Some(&IrOp::LoadLocal { local, index: None, .. }) => {
                if local.0 as usize >= usize::from(self.m.global_locals) {
                    return false;
                }
                let (mut stored, mut read) = (false, false);
                for op in self.instrs.iter() {
                    match *op {
                        IrOp::StoreLocal { local: at, index, src, .. } if at == local => {
                            if read || index.is_some() || !self.const_walk(src, depth + 1, budget) {
                                return false;
                            }
                            stored = true;
                        }
                        IrOp::LoadLocal { local: at, .. } if at == local => read = true,
                        _ => {}
                    }
                }
                stored
            }
            _ => false,
        }
    }

    /// GLSL's evaluation of a call to `asin`, `acos`, `atan` (one
    /// argument), `tan`, `sin` or `cos` whose argument is a constant
    /// expression (ast_function.cpp:656-665, GLSL ES 1.00 included; the
    /// argument evaluated first, :60-64): the call is the constant
    /// `ir_function_signature::constant_expression_value` makes of it, each
    /// lane the C expression of ir_expression_operation.py on `float`
    /// (`asinf`, `acosf`, `atan`, `sinf`, `cosf`, :568-572; `tan`'s body
    /// `sin(x) / cos(x)`, builtin_functions.cpp:6512-6519, one division),
    /// and no instruction of its body is generated. The front end expands
    /// each call (builtin_call.rs `asin`, `atan`, `tan`), and the fragment
    /// walk folded that expansion op by op, a polynomial's value and not
    /// Mesa's, or refused it (`sin(vec2(3.0)).y`, `tan(1.0)`: arithmetic
    /// other than +, -, *; deqp_gcfold_*). The walks' stage has no origin
    /// table (lower.rs keeps it for the shader NIR), so the call is found
    /// from its expansion's result ([`Tree::expansion`], [`Tree::lone`]);
    /// that value becomes the constant, and the rest of the expansion, read
    /// by nothing now, is the walk's dead code. The argument is evaluated
    /// as GLSL does ([`Tree::glsl_lanes`]); an argument it cannot evaluate,
    /// a lane that is NaN (its bits are the host's) or a function this
    /// build does not compute ([`const_libm`]) leaves the expansion as it
    /// was. The source's own `sin(k) / cos(k)` is the IR's `tan(k)`: it is
    /// folded with one division, which is GLSL's value where GLSL evaluates
    /// it (an argument, an initializer; nested_builtin_funcs_fragment) and
    /// may be one fp16 step from NIR's elsewhere in a mediump shader.
    ///
    /// `exp`, `log`, `exp2`, `log2`, `sqrt` and `inversesqrt` are one
    /// operation or two in the IR, which the walks already fold to Mesa's
    /// bits (nir_fs/fold.rs, nir.rs); a pattern of them would also take
    /// steps of other expansions (`pow`'s `log2`, `log`'s) and products the
    /// source wrote (`exp2(x * 1.442695)`). A fragment shader's walk only
    /// ([`passes`]): in a vertex shader the fold lets
    /// deqp_vsfold_all_features_vertex_76 compile past its guard to the
    /// vertex walk's own `log` lane, which is not Mesa's (route.sh compare
    /// rule 2), so it waits for that. The shader NIR evaluates where GLSL
    /// does itself (nir/glsl_const.rs).
    fn const_builtins(&mut self) {
        let mut folded = false;
        /* in program order, so that a call in an argument is its constant
         * first (`tan(sin(0.0))`), as GLSL evaluates it */
        for v in 0..self.instrs.len() {
            let Some((name, x)) = self.expansion(v).or_else(|| self.lone(v)) else { continue };
            let Some(f) = const_libm(name, 1) else { continue };
            let mut budget = MAX_CONST_WALK;
            let Some(a) = self.glsl_lanes(x, 0, &mut budget) else { continue };
            let w = usize::from(self.m.lanes_of(ValueId(v as u32)).unwrap_or(self.comps[v]).clamp(1, 4));
            let mut r = [0u32; 4];
            let mut ok = true;
            for (c, out) in r.iter_mut().enumerate().take(w) {
                match f(f32::from_bits(a[c])) {
                    Some(y) if !y.is_nan() => *out = y.to_bits(),
                    _ => ok = false,
                }
            }
            if ok {
                self.instrs[v] = IrOp::ConstF32(r);
                folded = true;
            }
        }
        if folded {
            self.changed = true;
        }
    }

    /// The `sin` or `cos` call value `v` is, and its argument: its one
    /// operation (builtin_call.rs makes `Fsin` and `Fcos` for these and for
    /// `tan` alone), unless it is a step of a `tan` expansion, which is
    /// folded whole ([`Tree::expansion`]).
    fn lone(&self, v: usize) -> Option<(&'static str, Src)> {
        let (name, x) = match self.instrs[v] {
            IrOp::Alu(AluOp::Fsin, [x, ..]) => ("sin", x),
            IrOp::Alu(AluOp::Fcos, [x, ..]) => ("cos", x),
            _ => return None,
        };
        /* `sin(x) * rcp(cos(x))`: the product reads the `sin`, the `rcp`
         * the `cos` */
        let tan = |r: usize| matches!(self.expansion(r), Some(("tan", _)));
        let step = self.readers(v).any(|(r, op)| match op {
            IrOp::Alu(AluOp::Fmul, _) => tan(r),
            IrOp::Alu(AluOp::Frcp, _) => self.readers(r).any(|(p, _)| tan(p)),
            _ => false,
        });
        (!step).then_some((name, x))
    }

    /// The built-in whose front-end expansion (builtin_call.rs) value `v`
    /// is the result of, and its argument: `asin` (the piecewise
    /// `build_asin`), `acos` (`pi/2 - ` its polynomial), `atan` (one
    /// argument: the reduction, the polynomial, the sign) or `tan`
    /// (`sin(x) * rcp(cos(x))`), each step and constant as the expansion
    /// makes it.
    fn expansion(&self, v: usize) -> Option<(&'static str, Src)> {
        let at = |s: Src| -> Option<(AluOp, [Src; 3])> {
            if s.swizzle != SWIZZLE_IDENTITY {
                return None;
            }
            match *self.instrs.get(s.val.0 as usize)? {
                IrOp::Alu(o, srcs) => Some((o, srcs)),
                _ => None,
            }
        };
        let k = |s: Src, f: f32| matches!(self.instrs.get(s.val.0 as usize), Some(&IrOp::ConstF32(b)) if s.swizzle.iter().all(|&l| b[usize::from(l & 3)] == f.to_bits()));
        let same = |a: Src, b: Src| a.val == b.val && a.swizzle == b.swizzle;
        /* `|x|` read straight through: its argument */
        let abs_of = |s: Src| match at(s)? {
            (AluOp::Fabs, [x, ..]) => Some(x),
            _ => None,
        };
        /* `build_asin`'s `result0`: `(pi/2 - sqrt(1 - |x|) * tail) * sign(x)` */
        let result0 = |s: Src| -> Option<Src> {
            let (AluOp::Fmul, [body, sign, _]) = at(s)? else { return None };
            let (AluOp::Fsign, [x, ..]) = at(sign)? else { return None };
            let (AluOp::Fadd, [hp, nprod, _]) = at(body)? else { return None };
            let (AluOp::Fneg, [prod, ..]) = at(nprod)? else { return None };
            let (AluOp::Fmul, [root, tail, _]) = at(prod)? else { return None };
            let (AluOp::Fsqrt, [om, ..]) = at(root)? else { return None };
            let (AluOp::Fadd, [one, nax, _]) = at(om)? else { return None };
            let (AluOp::Fneg, [ax, ..]) = at(nax)? else { return None };
            let (AluOp::Ffma, [a3, i3, c3]) = at(tail)? else { return None };
            let (AluOp::Ffma, [a2, i2, c2]) = at(i3)? else { return None };
            let (AluOp::Ffma, [a1, c0, c1]) = at(i2)? else { return None };
            let consts = k(hp, core::f32::consts::FRAC_PI_2)
                && k(one, 1.0)
                && k(c0, ASIN_COEFFS[0])
                && k(c1, ASIN_COEFFS[1])
                && k(c2, ASIN_COEFFS[2])
                && k(c3, ASIN_COEFFS[3]);
            let ok = consts && [a1, a2, a3].iter().all(|&a| same(a, ax)) && same(abs_of(ax)?, x);
            ok.then_some(x)
        };
        let s = Src::id(ValueId(v as u32));
        match at(s)? {
            /* asin: `|x| < 0.21502245 ? x * (x * x * (1/6) + 1) : result0` */
            (AluOp::Bcsel, [small, r1, r0]) => {
                let x = result0(r0)?;
                let (AluOp::Flt, [ax, cut, _]) = at(small)? else { return None };
                let (AluOp::Fmul, [x1, t, _]) = at(r1)? else { return None };
                let (AluOp::Ffma, [x2, sixth, one]) = at(t)? else { return None };
                let (AluOp::Fmul, [xa, xb, _]) = at(x2)? else { return None };
                let ok = k(cut, 0.215_022_45)
                    && k(sixth, 1.0 / 6.0)
                    && k(one, 1.0)
                    && [x1, xa, xb].iter().all(|&a| same(a, x))
                    && same(abs_of(ax)?, x);
                ok.then_some(("asin", x))
            }
            /* acos: `pi/2 - result0` */
            (AluOp::Fadd, [hp, na, _]) if k(hp, core::f32::consts::FRAC_PI_2) => {
                let (AluOp::Fneg, [r0, ..]) = at(na)? else { return None };
                Some(("acos", result0(r0)?))
            }
            /* atan: `|fma(|u|, poly(u * u), |x| <= 1 ? 0 : -pi/2)| * sign(x)`,
             * `u = |x| <= 1 ? x : 1 / x` */
            (AluOp::Fmul, [at_, sign, _]) if matches!(at(sign), Some((AluOp::Fsign, _))) => {
                let (AluOp::Fsign, [x, ..]) = at(sign)? else { return None };
                let (AluOp::Fabs, [t, ..]) = at(at_)? else { return None };
                let (AluOp::Ffma, [au, mut res, bias]) = at(t)? else { return None };
                let (AluOp::Bcsel, [le1, zero, nhp]) = at(bias)? else { return None };
                let (AluOp::Fle, [ax, one, _]) = at(le1)? else { return None };
                let u = abs_of(au)?;
                let (AluOp::Bcsel, [le1u, xu, rcp]) = at(u)? else { return None };
                let (AluOp::Frcp, [xr, ..]) = at(rcp)? else { return None };
                let mut ok = k(zero, 0.0)
                    && k(nhp, -core::f32::consts::FRAC_PI_2)
                    && k(one, 1.0)
                    && same(le1u, le1)
                    && same(xu, x)
                    && same(xr, x)
                    && same(abs_of(ax)?, x);
                /* the polynomial, from its last `ffma` back to its first
                 * coefficient */
                for c in ATAN_COEFFS[1..].iter().rev() {
                    let (AluOp::Ffma, [r, x2, kc]) = at(res)? else { return None };
                    let (AluOp::Fmul, [ua, ub, _]) = at(x2)? else { return None };
                    ok &= k(kc, *c) && same(ua, u) && same(ub, u);
                    res = r;
                }
                ok &= k(res, ATAN_COEFFS[0]);
                ok.then_some(("atan", x))
            }
            /* tan: `sin(x) * rcp(cos(x))` */
            (AluOp::Fmul, [sn, rcp, _]) => {
                let (AluOp::Fsin, [x, ..]) = at(sn)? else { return None };
                let (AluOp::Frcp, [cs, ..]) = at(rcp)? else { return None };
                let (AluOp::Fcos, [xc, ..]) = at(cs)? else { return None };
                same(x, xc).then_some(("tan", x))
            }
            _ => None,
        }
    }

    /// The lanes of `s` (its swizzle applied) as GLSL evaluates a constant
    /// expression (ir_constant_expression.cpp, ir_expression_operation.py
    /// on `float` and `int`), where the walks' stage tells it: a literal, a
    /// call [`Tree::const_builtins`] has folded, a sum (`a - b`, the
    /// front end's `a + -b`, is the same float), a negation, the
    /// conversions `float(int)` and `float(bool)`, the int sum, product and
    /// negation, a product with a power of two or zero (the front end folds
    /// a literal divisor's reciprocal, which the stage does not tell from a
    /// factor: for these both are the same float), and the read of a
    /// constructor's temporary each lane of which one store writes, before
    /// any read. `None` for anything else: a quotient, a named variable
    /// (the stage does not say which is `const`, the only one GLSL reads as
    /// a constant, ir_constant_expression.cpp:920-944), a select.
    fn glsl_lanes(&self, s: Src, depth: usize, budget: &mut usize) -> Option<[u32; 4]> {
        let v = self.glsl_value(s.val, depth, budget)?;
        Some(s.swizzle.map(|l| v[usize::from(l & 3)]))
    }

    /// [`Tree::glsl_lanes`] of the value `id`, unswizzled.
    fn glsl_value(&self, id: ValueId, depth: usize, budget: &mut usize) -> Option<[u32; 4]> {
        if depth > MAX_TREE || *budget == 0 {
            return None;
        }
        *budget -= 1;
        let i = id.0 as usize;
        match *self.instrs.get(i)? {
            IrOp::ConstF32(b) => Some(b),
            IrOp::ConstI32(b) => Some(b.map(|x| x as u32)),
            IrOp::ConstBool(b) => Some(b.map(u32::from)),
            IrOp::Alu(op, srcs) => {
                let mut x = [[0u32; 4]; 2];
                for (k, xk) in x.iter_mut().enumerate().take(op.arity().min(2)) {
                    *xk = self.glsl_lanes(srcs[k], depth + 1, budget)?;
                }
                let (a, b) = (x[0].map(f32::from_bits), x[1].map(f32::from_bits));
                let (ia, ib) = (x[0].map(|l| l as i32), x[1].map(|l| l as i32));
                let lanes = |g: &dyn Fn(usize) -> u32| -> [u32; 4] { core::array::from_fn(g) };
                /* a factor whose every lane is 0 or a power of two: its
                 * reciprocal is exact, so `a * k` and `a / (1 / k)` agree */
                let exact = |s: Src| {
                    matches!(self.instrs.get(s.val.0 as usize), Some(IrOp::ConstF32(_)))
                        && self
                            .glsl_lanes(s, depth + 1, &mut 1)
                            .is_some_and(|l| l.iter().all(|&b| b & 0x7f_ffff == 0 && (b & 0x7f80_0000 != 0x7f80_0000)))
                };
                Some(match op {
                    AluOp::Fadd => lanes(&|c| (a[c] + b[c]).to_bits()),
                    AluOp::Fmul if exact(srcs[0]) || exact(srcs[1]) => lanes(&|c| (a[c] * b[c]).to_bits()),
                    AluOp::Fneg => lanes(&|c| (-a[c]).to_bits()),
                    AluOp::I2f => lanes(&|c| (ia[c] as f32).to_bits()),
                    AluOp::B2f => lanes(&|c| if x[0][c] != 0 { 1f32.to_bits() } else { 0 }),
                    AluOp::Iadd => lanes(&|c| ia[c].wrapping_add(ib[c]) as u32),
                    AluOp::Imul => lanes(&|c| ia[c].wrapping_mul(ib[c]) as u32),
                    AluOp::Ineg => lanes(&|c| ia[c].wrapping_neg() as u32),
                    _ => return None,
                })
            }
            IrOp::LoadLocal { local, index: None, .. } => {
                if !self.m.locals.get(local.0 as usize)?.name.is_empty() {
                    return None;
                }
                let mut lanes = [None::<u32>; 4];
                let mut read = false;
                for op in self.instrs.iter() {
                    match *op {
                        IrOp::LoadLocal { local: at, .. } if at == local => read = true,
                        IrOp::StoreLocal { local: at, index, src, write_mask } if at == local => {
                            if read || index.is_some() {
                                return None;
                            }
                            let b = self.glsl_lanes(src, depth + 1, budget)?;
                            for (c, lane) in lanes.iter_mut().enumerate() {
                                if write_mask >> c & 1 != 0 {
                                    /* a lane written twice (the two
                                     * branches of a `?:`'s temporary) is
                                     * no constant here */
                                    if lane.is_some() {
                                        return None;
                                    }
                                    *lane = Some(b[c]);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let comps = usize::from(self.comps[i].clamp(1, 4));
                if lanes[..comps].iter().any(Option::is_none) {
                    return None;
                }
                Some(lanes.map(|x| x.unwrap_or(0)))
            }
            _ => None,
        }
    }

    /// Make a place for `fmul(c, x)` between `x` and its product `p` when
    /// the fneg of the literal, `nid`, comes before `x` (`-3.0 * x`: the
    /// front end gives the literal's fneg first, then the operand's
    /// instructions, then the product). NIR's `fmul(fneg(a), b)` rule
    /// (nir_opt_algebraic.py:2387) puts its new `fmul(a, b)` just before
    /// the product it replaces (nir_search.c:700-750) whatever the order of
    /// the operands, so `-3.0 * x` is the `fneg(fmul(3.0, x))` of `x *
    /// -3.0`. Here the program order is `m.nodes`'s, and the values
    /// `nid + 1 ..= x` each move down one id, each in its node's place:
    /// the instruction at `nid`'s node is then the operand's first one, and
    /// the one at `x`'s node is free for the product. Taken only when the
    /// fneg is read by `p` alone and the moved values are one run of
    /// consecutive nodes of one block, none an `if`'s condition (the nodes
    /// do not change). Returns the product's place and the operand there.
    fn hoist_operand(&mut self, nid: usize, other: Src, p: usize) -> Option<(usize, Src)> {
        let x = other.val.0 as usize;
        if self.uses[nid] != Use::Alu(p as u32) || x <= nid || x >= p {
            return None;
        }
        let first = *self.pos.get(nid)? as usize;
        if (nid..=x).any(|k| self.pos.get(k).is_none_or(|&q| q as usize != first + (k - nid))) {
            return None;
        }
        if !same_block(self.m.nodes, self.m.body, first, first + (x - nid), 0) {
            return None;
        }
        let moved = |v: ValueId| (nid..=x).contains(&(v.0 as usize));
        if self.m.nodes.iter().any(|nd| matches!(*nd, IrNode::If { cond, .. } if moved(cond.val))) {
            return None;
        }
        self.instrs[nid..=x].rotate_left(1);
        self.comps[nid..=x].rotate_left(1);
        if self.prec.len() == self.instrs.len() {
            self.prec[nid..=x].rotate_left(1);
        }
        let down = |s: &mut Src| {
            if (nid + 1..=x).contains(&(s.val.0 as usize)) {
                s.val = ValueId(s.val.0 - 1);
            }
        };
        for op in self.instrs.iter_mut() {
            remap_srcs(op, &down);
        }
        self.count();
        Some((x, Src { val: ValueId(x as u32 - 1), swizzle: other.swizzle }))
    }

    /// The instructions that read value `id`, with their places.
    fn readers(&self, id: usize) -> impl Iterator<Item = (usize, &IrOp)> + '_ {
        self.instrs.iter().enumerate().filter(move |(_, op)| {
            let mut r = false;
            op.for_each_src(|x| r |= x.val.0 as usize == id);
            r
        })
    }

    /// Instruction `j`, a reader of `x`, is half of a `fsat` of it and
    /// nothing else reads it: `fmax(x, 0.0)` read only by `fmin(.., 1.0)`,
    /// either operand order (nir_opt_algebraic.py:1088, GLSL's `clamp(x,
    /// 0.0, 1.0)`). The other order, `fmax(fmin(x, 1.0), 0.0)` (:1091), is
    /// not taken: left alone it does not give Mesa's words (measured,
    /// negsat_minmax), so it stays refused.
    fn fsat_of(&self, j: usize, x: usize) -> bool {
        let splat = |t: &Self, s: Src, k: u32| matches!(t.instrs.get(s.val.0 as usize), Some(IrOp::ConstF32(v)) if s.swizzle.iter().all(|&l| v[l as usize & 3] == k));
        let pair = |t: &Self, id: usize, op: AluOp, k: u32, of: usize| match t.instrs.get(id) {
            Some(&IrOp::Alu(o, [a, b, _])) if o == op => {
                (a.val.0 as usize == of && splat(t, b, k)) || (b.val.0 as usize == of && splat(t, a, k))
            }
            _ => false,
        };
        let only_reader = |t: &Self, id: usize| match t.uses.get(id) {
            Some(Use::Alu(r)) => Some(*r as usize),
            _ => None,
        };
        let (zero, one) = (0, 0x3f80_0000);
        if pair(self, j, AluOp::Fmax, zero, x) {
            return only_reader(self, j).is_some_and(|r| pair(self, r, AluOp::Fmin, one, j));
        }
        false
    }

    /// The rules of nir_opt_algebraic.py on a compare of a negated value
    /// with a constant (:765-770): `flt(fneg(a), #b)` is `flt(fneg(b), a)`,
    /// `flt(#b, fneg(a))` is `flt(a, fneg(b))`, the same for `fge`;
    /// `feq` either way round is `feq(a, fneg(b))` and `fneu`
    /// `fneu(fneg(b), a)` (both commutative). On the IR (`Fle(x, y)` is
    /// `fge(y, x)`) a `<` or `<=` swaps its operands. The constant is
    /// a literal (`#b`, its `fneg` read through when it is one), negated in
    /// place, so a literal must be read by this compare alone; otherwise
    /// refused
    /// ([`MaliError::ArithConstant`]). Measured: `if (-u.x > 0.5)` around
    /// a kept branch, a highp `if (-v.x < 0.5) discard;`, a vertex select
    /// (tools/mali/testdata/negcmp_*).
    fn neg_compares(&mut self) -> Result<(), MaliError> {
        let n = self.instrs.len();
        let mut any = false;
        for i in 0..n {
            let IrOp::Alu(op @ (AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne), s) = self.instrs[i] else {
                continue;
            };
            let neg_of = |t: &Self, x: Src| match t.instrs.get(x.val.0 as usize) {
                Some(&IrOp::Alu(AluOp::Fneg, [a, ..]))
                    if !matches!(t.instrs.get(a.val.0 as usize), Some(IrOp::ConstF32(_))) =>
                {
                    Some(Src { val: a.val, swizzle: core::array::from_fn(|l| a.swizzle[x.swizzle[l] as usize & 3]) })
                }
                _ => None,
            };
            /* the constant `b`, a literal or a negated literal: its value
             * instruction and whether it is negated already */
            let const_of = |t: &Self, x: Src| match t.instrs.get(x.val.0 as usize) {
                Some(IrOp::ConstF32(_)) => Some((x.val.0 as usize, false)),
                Some(&IrOp::Alu(AluOp::Fneg, [c, ..]))
                    if matches!(t.instrs.get(c.val.0 as usize), Some(IrOp::ConstF32(_))) =>
                {
                    Some((c.val.0 as usize, true))
                }
                _ => None,
            };
            let (k, a, (cid, negated)) = match (neg_of(self, s[0]), neg_of(self, s[1])) {
                (Some(a), None) => match const_of(self, s[1]) {
                    Some(c) => (1, a, c),
                    None => continue,
                },
                (None, Some(a)) => match const_of(self, s[0]) {
                    Some(c) => (0, a, c),
                    None => continue,
                },
                _ => continue,
            };
            /* the constant's own source: the literal itself, or the fneg's */
            let b = if negated {
                let IrOp::Alu(AluOp::Fneg, [c, ..]) = self.instrs[s[k].val.0 as usize] else { continue };
                Src { val: c.val, swizzle: core::array::from_fn(|l| c.swizzle[s[k].swizzle[l] as usize & 3]) }
            } else {
                s[k]
            };
            /* a literal is negated in place: this compare must be its only reader */
            let alone = negated || self.uses[cid] == Use::Alu(i as u32);
            if !alone {
                return Err(MaliError::ArithConstant);
            }
            /* `fneg(b)`: a literal flips its sign, a negated literal is its
             * literal */
            if !negated {
                let IrOp::ConstF32(v) = self.instrs[cid] else { continue };
                self.instrs[cid] = IrOp::ConstF32(v.map(|x| x ^ 0x8000_0000));
            }
            let srcs = match op {
                AluOp::Feq => [a, b],
                AluOp::Fne => [b, a],
                /* `<` and `<=` turn round */
                _ if k == 1 => [b, a],
                _ => [a, b],
            };
            self.instrs[i] = IrOp::Alu(op, [srcs[0], srcs[1], srcs[1]]);
            any = true;
        }
        if any {
            self.changed = true;
            self.count();
        }
        Ok(())
    }

    /// `fmul(nsz,nnan)(a, 0.0)` is `0.0` (nir_opt_algebraic.py:277) on a
    /// product a compare reads: glsl_to_nir builds the arithmetic nsz and
    /// nnan unless it stores to an invariant output (glsl_to_nir.cpp:1899),
    /// so a product of a `+0.0` constant in every lane and a factor that
    /// never folds (an input, a uniform, an operation on them) is the
    /// literal `+0.0` before the compare's rules run, whatever the other
    /// factor's sign. The fold of [`Tree::neg_zero_compares`] took it for a
    /// zero of either sign and refused the compare
    /// (`random.conditionals.combined.48`: `float(h) < float(false) * g`,
    /// `g` a mediump uniform; Mesa folds the compare to `false` and drops
    /// the `if`). The value is the constant for every reader, as in Mesa.
    /// A `-0.0` factor is left alone: GLSL's `-0.0` is `fneg(0.0)`, and
    /// `fmul(a, fneg(b))` is `fneg(fmul(a, b))` first, `-0.0`.
    fn zero_product_compares(&mut self) {
        if self.folds.is_empty() {
            return;
        }
        self.fill_folds();
        let mut any = false;
        for i in 0..self.instrs.len() {
            let IrOp::Alu(AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne, s) = self.instrs[i] else { continue };
            for x in &s[..2] {
                let p = x.val.0 as usize;
                let Some(&IrOp::Alu(AluOp::Fmul, [a, b, _])) = self.instrs.get(p) else { continue };
                let w = usize::from(self.comps[p]).clamp(1, 4);
                let (fa, fb) = (self.folded(a), self.folded(b));
                let zero = |f: &[Lane; 4]| f[..w].iter().all(|l| *l == Lane::K(0));
                let never = |f: &[Lane; 4]| f[..w].iter().all(|l| !l.maybe_const());
                if ((zero(&fa) && never(&fb)) || (zero(&fb) && never(&fa))) && !self.invariant(x.val) {
                    self.instrs[p] = IrOp::ConstF32([0; 4]);
                    any = true;
                }
            }
        }
        if any {
            self.changed = true;
            self.count();
        }
    }

    /// The rules of nir_opt_algebraic.py on a compare with `-0.0`
    /// (:771-776): `flt` and `fge` take `0.0` on either side, `feq(-0.0,
    /// a)` is `feq(a, 0.0)` and `fneu(a, -0.0)` is `fneu(0.0, a)`, each
    /// matched both ways round (`feq` and `fneu` are commutative). They
    /// fire in the first `nir_opt_algebraic` after the constant is folded
    /// (`fneg(0.0)` is a GLSL `-0.0`), before any back end rule sees the
    /// compare, so here on the IR, which the vertex and the fragment
    /// builders both read. Measured: `if (v.x < -0.0) discard;` is
    /// `DISCARD.f32.lt r0, 0x0`, `-0.0 == v.x` is `DISCARD.f32.eq r0^.h0,
    /// 0x0` (tools/mali/testdata/negzero_*). The IR's `Fle(a, b)` is NIR's
    /// `fge(b, a)`, so it takes the `fge` rule.
    fn neg_zero_compares(&mut self) -> Result<(), MaliError> {
        let n = self.instrs.len();
        let mut any = false;
        let mut folded = false;
        self.fill_varies();
        /* each compare decides on the constants as written; a constant
         * whose -0.0 lanes the compares turn into 0.0 is rewritten after
         * all of them (a `feq(-0.0, a)` after another compare of the same
         * constant still sees -0.0 and turns round) */
        for i in 0..n {
            let IrOp::Alu(op @ (AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne), mut s) = self.instrs[i] else {
                continue;
            };
            let w = usize::from(self.comps[i]).clamp(1, 4);
            /* a compare of two constant expressions (no input, uniform or
             * texel under either side) folds to a constant boolean: no
             * operand is encoded, and -0.0 and 0.0 compare the same */
            if !self.varies(s[0]) && !self.varies(s[1]) {
                continue;
            }
            /* a compare in a tree nothing reads (an expression statement,
             * `asin(exp(v_color).r) < h;` of all_features.vertex.40): Mesa
             * drops it, no rule meets it */
            if self.unread_tree(ValueId(i as u32)) {
                continue;
            }
            if !folded {
                self.fill_folds();
                folded = true;
            }
            let orig = s;
            let mut zero = [false; 2];
            for k in 0..2 {
                if let Some(z) = self.plus_zero(s[k], w)? {
                    s[k] = z;
                    zero[k] = true;
                }
            }
            if zero == [false; 2] {
                continue;
            }
            /* measured: the other side is no constant (an input, a
             * uniform, an operation on them). One that may fold (a select
             * with a 0.0 arm, `c ? a2.x : 0.0`) takes further rules of
             * Mesa's (an `FCMP_AND` of the select's compare), none
             * transcribed: refused */
            for k in 0..2 {
                let other = self.folded(orig[1 - k]);
                if zero[k] && other[..w].iter().any(|l| l.maybe_const()) {
                    return Err(MaliError::NegZeroShared);
                }
            }
            let swap = match op {
                AluOp::Feq => zero == [true, false],
                AluOp::Fne => zero == [false, true],
                _ => false,
            };
            if swap {
                s.swap(0, 1);
            }
            self.instrs[i] = IrOp::Alu(op, s);
            any = true;
            /* the compare reads other operands now: fold again */
            folded = false;
        }
        for c in 0..n {
            let IrOp::ConstF32(v) = self.instrs[c] else { continue };
            if v.contains(&F32_NEG_ZERO) && self.zero_for_compares(c) == Some(true) {
                self.instrs[c] = IrOp::ConstF32(v.map(|x| if x == F32_NEG_ZERO { 0 } else { x }));
            }
        }
        if any {
            self.changed = true;
            self.count();
        }
        Ok(())
    }

    /// The rules of nir_opt_algebraic.py on a compare of a sum with a
    /// constant against a constant (:866-871): `flt(fadd(a, #b), #c)` is
    /// `flt(a, c - b)`, the same for `fge`, `feq` and `fneu`, and
    /// `flt(#c, fadd(a, #b))` is `flt(c - b, a)`, the same for `fge`; the
    /// sum read by the compare alone (`is_used_once`), both constants
    /// finite, `c - b` folded in fp32 (`fadd(c, fneg(b))`). Each lane on its
    /// own, as NIR's are once scalar: a lane whose operand is no such sum
    /// stays. The sum is the compare's operand, or what a local the
    /// compare alone loads holds in that lane (a local's one store there,
    /// which copy propagation hands to the rule): the store then writes
    /// `a`. The sum is no one's after that, and its instruction becomes
    /// the compare's constant, `c - b` in the lanes of a sum and `c` in the
    /// others (`c` itself stays for its other readers: the `0.0` of
    /// `step(h, 0.0)` is also the select's). Measured
    /// (tools/mali/testdata/gm2_negzero_deep_*): `step(h, 0.0)` of `h = x *
    /// 2.5 + -0.5` is `FCMP_OR.f32.ge.m1 r0, 0x38000000.h1, r0^` of the
    /// product, `if (h < 0.0) discard;` of `x * 0.75 + 0.125` is
    /// `DISCARD.f32.lt r0^, r1^` against `-0.125`, `step(vec4(.., h + 1.0,
    /// h - 1.0), vec4(0.0))` compares `h` with `-1.0` and `1.0`. The fp32
    /// compares only: a mediump fragment shader's sum and constants are
    /// fp16 when the rule folds them, which no reference draws.
    fn sum_compares(&mut self) {
        if self.m.stage == crate::shaderc::SHC_STAGE_FRAGMENT && !self.highp_fragment {
            return;
        }
        for i in 0..self.instrs.len() {
            let IrOp::Alu(op @ (AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne), s) = self.instrs[i] else {
                continue;
            };
            let w = usize::from(self.comps[i]).clamp(1, 4);
            if (0..2).any(|k| self.sum_compare(i, op, s, k, w)) {
                self.changed = true;
                self.count();
            }
        }
    }

    /// The `a` and the constant `b` of a sum `fadd(p, q)` (either way
    /// round, `b` a literal or a negated literal): `b`'s bits per lane of
    /// the sum.
    fn sum_parts(&self, p: Src, q: Src) -> Option<(Src, [u32; 4])> {
        let konst = |x: Src| -> Option<[u32; 4]> {
            match self.instrs.get(x.val.0 as usize) {
                Some(&IrOp::ConstF32(v)) => Some(core::array::from_fn(|t| v[x.swizzle[t] as usize & 3])),
                Some(&IrOp::Alu(AluOp::Fneg, [c, ..])) => match self.instrs.get(c.val.0 as usize) {
                    Some(&IrOp::ConstF32(v)) => Some(core::array::from_fn(|t| {
                        v[c.swizzle[x.swizzle[t] as usize & 3] as usize & 3] ^ F32_NEG_ZERO
                    })),
                    _ => None,
                },
                _ => None,
            }
        };
        match (konst(p), konst(q)) {
            (None, Some(b)) => Some((p, b)),
            (Some(b), None) => Some((q, b)),
            _ => None,
        }
    }

    /// The one store that writes lane `l` of `local`, a local loaded once,
    /// its value read by that store alone: the store, what it writes and
    /// the lane of the local. Through whole copies of another local loaded
    /// once (`vec4 hh = vec4(h, .., h + 1.0, ..)` stores the constructor's
    /// local whole), as copy propagation reads them, to the store of a
    /// value that is no load.
    fn lane_store(&self, mut local: crate::shaderc::online::ir::LocalId, mut l: usize) -> Option<(usize, Src, usize)> {
        for _ in 0..4 {
            if self.locals.get(local.0 as usize).map(|x| x.2) != Some(1) {
                return None;
            }
            let mut writers = self.instrs.iter().enumerate().filter_map(|(si, st)| match *st {
                IrOp::StoreLocal { local: to, index, src, write_mask } if to == local && write_mask & (1 << l) != 0 => {
                    Some((si, index, src))
                }
                _ => None,
            });
            let (Some((si, None, src)), None) = (writers.next(), writers.next()) else { return None };
            let vi = src.val.0 as usize;
            if self.uses.get(vi) != Some(&Use::Store(si as u32)) {
                return None;
            }
            match self.instrs[vi] {
                IrOp::LoadLocal { local: from, index: None, .. } => {
                    local = from;
                    l = src.swizzle[l] as usize & 3;
                }
                _ => return Some((si, src, l)),
            }
        }
        None
    }

    /// [`Tree::sum_compares`] on compare `i` (`op` of `s`, `w` lanes) with
    /// its constant on side `k`: whether it was rewritten.
    fn sum_compare(&mut self, i: usize, op: AluOp, s: [Src; 3], k: usize, w: usize) -> bool {
        let (cs, xs) = (s[k], s[1 - k]);
        let (ci, xi) = (cs.val.0 as usize, xs.val.0 as usize);
        let Some(&IrOp::ConstF32(cv)) = self.instrs.get(ci) else { return false };
        if self.uses.get(xi) != Some(&Use::Alu(i as u32)) {
            return false;
        }
        /* per compare lane, the `b` its sum takes off the constant */
        let mut b = [None::<u32>; 4];
        /* the compare's new operand, or the stores that write `a` now;
         * and a sum no one reads then, whose slot takes `c - b` */
        let mut operand = None;
        let mut stores = [(usize::MAX, xs); 4];
        let mut nstores = 0;
        let mut slot = usize::MAX;
        match self.instrs[xi] {
            IrOp::Alu(AluOp::Fadd, [p, q, _]) => {
                let Some((a, bv)) = self.sum_parts(p, q) else { return false };
                for (j, l) in b.iter_mut().enumerate().take(w) {
                    *l = Some(bv[xs.swizzle[j] as usize & 3]);
                }
                operand =
                    Some(Src { val: a.val, swizzle: core::array::from_fn(|j| a.swizzle[xs.swizzle[j] as usize & 3]) });
                slot = xi;
            }
            IrOp::LoadLocal { local, index: None, .. } => {
                for (j, lb) in b.iter_mut().enumerate().take(w) {
                    let Some((si, src, l)) = self.lane_store(local, xs.swizzle[j] as usize & 3) else { continue };
                    let vi = src.val.0 as usize;
                    let IrOp::Alu(AluOp::Fadd, [p, q, _]) = self.instrs[vi] else { continue };
                    let Some((a, bv)) = self.sum_parts(p, q) else { continue };
                    *lb = Some(bv[src.swizzle[l] as usize & 3]);
                    if !stores[..nstores].iter().any(|&(x, _)| x == si) {
                        let to = Src {
                            val: a.val,
                            swizzle: core::array::from_fn(|m| a.swizzle[src.swizzle[m] as usize & 3]),
                        };
                        stores[nstores] = (si, to);
                        nstores += 1;
                    }
                    slot = slot.min(vi);
                }
            }
            _ => return false,
        }
        if slot == usize::MAX {
            return false;
        }
        /* `c - b` per lane of the compare, both finite; a lane of no sum
         * reads `c` as it was */
        let finite = |x: u32| f32::from_bits(x).is_finite();
        let mut nc = [0u32; 4];
        for (j, x) in nc.iter_mut().enumerate().take(w) {
            let c = cv[cs.swizzle[j] as usize & 3];
            *x = match b[j] {
                Some(bj) if bj & !F32_NEG_ZERO != 0 && finite(bj) && finite(c) => {
                    (f32::from_bits(c) + -f32::from_bits(bj)).to_bits()
                }
                Some(_) => return false,
                None => c,
            };
        }
        /* the sum's instruction is no one's now: it is the constant, as
         * wide as the compare (`c` may be read by others: it stays) */
        self.instrs[slot] = IrOp::ConstF32(nc);
        self.comps[slot] = w as u8;
        for &(si, to) in &stores[..nstores] {
            if let IrOp::StoreLocal { src, .. } = &mut self.instrs[si] {
                *src = to;
            }
        }
        let x = operand.unwrap_or(xs);
        let c = Src { val: ValueId(slot as u32), swizzle: SWIZZLE_IDENTITY };
        /* `feq` and `fneu` come out `a` first (both commutative) */
        let srcs = match op {
            AluOp::Feq | AluOp::Fne => [x, c],
            _ if k == 0 => [c, x],
            _ => [x, c],
        };
        self.instrs[i] = IrOp::Alu(op, [srcs[0], srcs[1], srcs[1]]);
        true
    }

    /// `s`'s `w` lanes read as `+0.0` where they are `-0.0`, for a compare:
    /// an `fneg` of a constant zero read through (the GLSL `-0.0`), or a
    /// constant whose lanes are `-0.0`, which [`Tree::neg_zero_compares`]
    /// makes `+0.0` once every compare has decided. `None`: a lane read is
    /// not `-0.0`. Refused ([`MaliError::NegZeroShared`]): a `-0.0`
    /// constant that another value reads too, or that a compare reads with
    /// other lanes (its words would change under it), and a `-0.0` the
    /// compare reads through a local (`const float z = -0.0;`, `vec2 z =
    /// vec2(-0.0);`), which Mesa's copy propagation hands to the rule and
    /// for which the IR has no `+0.0` at the compare.
    fn plus_zero(&self, s: Src, w: usize) -> Result<Option<Src>, MaliError> {
        let lanes = |v: &[u32; 4], sw: &[u8; 4], k: u32| sw[..w].iter().all(|&c| v[c as usize & 3] == k);
        match self.instrs.get(s.val.0 as usize) {
            /* `fneg` of a value that is +0.0 in the lanes read: a zero
             * literal, or a local, a product of literals or a vector that
             * folds to it (`float z = 0.0; a < -z`); the compare reads that
             * value itself, which is +0.0. A value that may fold to a zero
             * the rule cannot name (`-abs(0.0)`, a local stored twice) is
             * refused */
            Some(&IrOp::Alu(AluOp::Fneg, [c, ..])) => {
                let swizzle = core::array::from_fn(|i| c.swizzle[s.swizzle[i] as usize & 3]);
                let inner = Src { val: c.val, swizzle };
                let v = self.folded(inner);
                if v[..w].iter().all(|l| *l == Lane::K(0)) {
                    return Ok(Some(inner));
                }
                if v[..w].iter().any(|l| l.may_be_zero()) {
                    return Err(MaliError::NegZeroShared);
                }
                Ok(None)
            }
            Some(&IrOp::ConstF32(v)) if lanes(&v, &s.swizzle, F32_NEG_ZERO) => {
                match self.zero_for_compares(s.val.0 as usize) {
                    Some(true) => Ok(Some(s)),
                    _ => Err(MaliError::NegZeroShared),
                }
            }
            /* any other value that folds to -0.0 (`const float z = -0.0;`,
             * `vec2 z = vec2(-0.0);` also stored to the colour, `-1.0 *
             * 0.0`) and that one compare reads: copy propagation and
             * constant folding hand the rule a `load_const -0.0`
             * (deqp_constop_nz_local_cmp_vs/fs, nz_prod_vs, negzero_const,
             * negzero_local, negzero_local_store, negzero_folded: `.. 0x0`),
             * which the builders read as +0.0 at the compare. One that may
             * fold to -0.0 only (a local stored twice) is refused, no
             * constant reaching the builders, and so is a local two compares
             * read (`const vec2 z = vec2(-0.0)` in two selects,
             * negzero_const_vector: the compares stand otherwise than
             * Mesa's) */
            _ => {
                let v = self.folded(s);
                let local = |x: ValueId| match self.instrs.get(x.0 as usize) {
                    Some(&IrOp::LoadLocal { local, .. }) => Some(local),
                    _ => None,
                };
                let reads = |x: ValueId| x == s.val || (local(s.val).is_some() && local(x) == local(s.val));
                let compares = self
                    .instrs
                    .iter()
                    .filter(|op| {
                        matches!(op, IrOp::Alu(AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne, c)
                            if c[..2].iter().any(|x| reads(x.val)))
                    })
                    .count();
                if compares <= 1 && v[..w].iter().all(|l| *l == Lane::K(F32_NEG_ZERO)) {
                    return Ok(Some(s));
                }
                if (0..w).any(|l| v[l].may_be_neg0() && !self.sum_off_zero(s, l)) {
                    return Err(MaliError::NegZeroShared);
                }
                Ok(None)
            }
        }
    }

    /// What each lane of load `load` (a whole local, in `main`'s own block
    /// or under its `if`s) holds as copy propagation sees it: the value the
    /// last store before it writes to the lane, or `None` where no store
    /// has (an unwritten lane). The stores before a load under an `if` are
    /// those of its own block and then those before that `if`, block by
    /// block up to `main`'s: the other side of the `if` and what follows
    /// it do not reach the load (`random.all_features.fragment.85`:
    /// `atan(tan(gl_FragColor))` under two `if`s reads the one store
    /// before them, not the constant lanes the outer `else` stores later).
    /// `None` for the whole load: it is under a loop, or an `if` or a loop
    /// between the store and the load may write the lane, or a store at a
    /// run-time index does. A local stored twice (`g = -12.0 * 0.75 + g;`,
    /// `j = vec4(..) * j;`: the mainplain shape of deqp_negzero_*) is then
    /// the store the load reads, not the union of both.
    fn reaching_stores(&self, load: usize) -> Option<[Option<Src>; 4]> {
        let Some(&IrOp::LoadLocal { local, index: None, .. }) = self.instrs.get(load) else { return None };
        let p = *self.pos.get(load)?;
        let mut out = [None; 4];
        let mut open = 0xfu8;
        match self.stores_before(self.m.body, p, local, &mut out, &mut open, 0) {
            Some(true) => Some(out),
            _ => None,
        }
    }

    /// [`Tree::reaching_stores`] in block `r`: node `p` is in it or under
    /// one of its `if`s (`Some(true)`, `out` filled from the stores before
    /// it, the lanes still unwritten left in `open`), or not (`Some(false)`).
    /// `None`: the lanes cannot be told (a loop around `p`, a block before
    /// it that may write an open lane, a store at a run-time index, a nest
    /// too deep).
    fn stores_before(
        &self,
        r: Range,
        p: u32,
        local: crate::shaderc::online::ir::LocalId,
        out: &mut [Option<Src>; 4],
        open: &mut u8,
        depth: usize,
    ) -> Option<bool> {
        if depth > 16 {
            return None;
        }
        /* the node of this block that is `p` or holds it */
        let mut at = None;
        for k in r.first..r.first + r.len {
            let inside = match *self.m.nodes.get(k as usize)? {
                _ if k == p => true,
                IrNode::If { then_, else_, .. } => {
                    self.stores_before(then_, p, local, out, open, depth + 1)?
                        || self.stores_before(else_, p, local, out, open, depth + 1)?
                }
                IrNode::Loop { body, .. } => {
                    if self.stores_before(body, p, local, &mut [None; 4], &mut 0xf, depth + 1)? {
                        return None;
                    }
                    false
                }
                _ => false,
            };
            if inside {
                at = Some(k);
                break;
            }
        }
        let Some(at) = at else { return Some(false) };
        for k in (r.first..at).rev() {
            if *open == 0 {
                break;
            }
            match *self.m.nodes.get(k as usize)? {
                IrNode::Instr(id) => match self.instrs.get(id.0 as usize) {
                    Some(&IrOp::StoreLocal { local: to, index, src, write_mask }) if to == local => {
                        if index.is_some() {
                            return None;
                        }
                        for (l, o) in out.iter_mut().enumerate() {
                            if *open & write_mask & (1 << l) != 0 {
                                *o = Some(src);
                            }
                        }
                        *open &= !write_mask;
                    }
                    _ => {}
                },
                IrNode::If { then_, else_, .. } => {
                    if self.block_writes(then_, local, 0) & *open != 0
                        || self.block_writes(else_, local, 0) & *open != 0
                    {
                        return None;
                    }
                }
                IrNode::Loop { body, .. } => {
                    if self.block_writes(body, local, 0) & *open != 0 {
                        return None;
                    }
                }
                IrNode::Break | IrNode::Continue | IrNode::Return => {}
            }
        }
        Some(true)
    }

    /// The lanes of `local` some store in block `r` (nested blocks too)
    /// writes; all of them for a store at a run-time index or a nest too
    /// deep.
    fn block_writes(&self, r: Range, local: crate::shaderc::online::ir::LocalId, depth: usize) -> u8 {
        if depth > 16 {
            return 0xf;
        }
        let mut lanes = 0u8;
        for k in r.first..r.first + r.len {
            lanes |= match self.m.nodes.get(k as usize) {
                Some(&IrNode::Instr(id)) => match self.instrs.get(id.0 as usize) {
                    Some(&IrOp::StoreLocal { local: to, index, write_mask, .. }) if to == local => {
                        if index.is_some() {
                            0xf
                        } else {
                            write_mask
                        }
                    }
                    _ => 0,
                },
                Some(&IrNode::If { then_, else_, .. }) => {
                    self.block_writes(then_, local, depth + 1) | self.block_writes(else_, local, depth + 1)
                }
                Some(&IrNode::Loop { body, .. }) => self.block_writes(body, local, depth + 1),
                Some(_) => 0,
                None => 0xf,
            };
        }
        lanes & 0xf
    }

    /// Lane `l` of `s` is a sum with a constant that is neither zero nor
    /// infinite: never `-0.0`, whatever the other operand folds to. An IEEE
    /// sum is `-0.0` only of two `-0.0`s; a cancelling one (`x + -x`) is
    /// `+0.0` when rounded to nearest, as NIR folds it. The compare of
    /// `float ak = float(vec4(.., asin(float(-1)), ..).t)` with `ak + 0.001`
    /// (deqp_negzero_constglobal_fs: the built-in on a constant is not
    /// folded here, and may be negative).
    fn sum_off_zero(&self, s: Src, l: usize) -> bool {
        let Some(&IrOp::Alu(AluOp::Fadd, [p, q, _])) = self.instrs.get(s.val.0 as usize) else { return false };
        let lane = s.swizzle[l] as usize & 3;
        [p, q].iter().any(|x| match self.folded(*x)[lane] {
            Lane::K(k) => k & !F32_NEG_ZERO != 0 && f32::from_bits(k).is_finite(),
            _ => false,
        })
    }

    /// What NIR's constant folding can make of each lane `s` reads
    /// ([`Lane`]): the bits of a literal, an `fneg`, a product or a sum of
    /// constants (rounded as fp32, as NIR does), and of a local whose
    /// stores all write that constant; otherwise whether the lane may still
    /// be a constant NIR folds (`konst`) and a -0.0 among them (`neg0`). An
    /// input, a uniform or a texel is none. An operation is one when all
    /// its operands may be (`abs`, `min`, a conversion of constants: not
    /// modelled), or when Mesa's rules can make it one from a zero (a
    /// product, a fused product or a dot product with a zero lane, a select,
    /// a sum of a value and its own negation). It may be a -0.0 when an
    /// operand may be negative or -0.0 (a product also with a zero
    /// constant; a select only through the operand it picks). A
    /// local is the union of its stores, a loop's run to a fixed point
    /// ([`Assumed`]).
    ///
    /// The walk is cut at a depth of 12 and at 8 locals folded at once
    /// (the lanes then may be anything); [`Tree::fill_folds`] keeps every
    /// value's lanes the walk found whole, so that a chain deeper than that
    /// (terrain fs 1637's noise, inlined four times: its `step(h,
    /// vec4(0.0))` reads `h` through some 60 operations and 20 locals) is
    /// folded to its end.
    fn fold(&self, s: Src, depth: usize, assumed: &Assumed) -> ([Lane; 4], Reach) {
        let (v, r) = self.fold_value(s.val.0 as usize, depth, assumed);
        (core::array::from_fn(|i| v[s.swizzle[i] as usize & 3]), r)
    }

    /// [`Tree::fold`] of `s` from the top, with the lanes
    /// [`Tree::fill_folds`] kept.
    fn folded(&self, s: Src) -> [Lane; 4] {
        self.fold(s, 0, &Assumed::NONE).0
    }

    /// Fold every value from the first, each one's operands mostly folded
    /// before it, and keep the lanes of each whose walk was whole and read
    /// no [`Assumed`] local: what [`Tree::fold`] makes of it with no cut.
    /// A value cut on the way (a local whose later stores were not folded
    /// yet) is folded again in the next round, at most four.
    fn fill_folds(&self) {
        for f in self.folds {
            f.set(None);
        }
        for _ in 0..4 {
            let mut cut = false;
            for id in 0..self.folds.len() {
                if self.folds[id].get().is_none() {
                    cut |= self.fold_value(id, 0, &Assumed::NONE).1.cut;
                }
            }
            if !cut {
                break;
            }
        }
    }

    /// The lanes of value `id` ([`Tree::fold`]), unswizzled, and what the
    /// walk under it read.
    fn fold_value(&self, id: usize, depth: usize, assumed: &Assumed) -> ([Lane; 4], Reach) {
        const UNKNOWN: [Lane; 4] = [Lane::Var { konst: true, neg0: true, zero: true }; 4];
        const NONE: [Lane; 4] = [Lane::Var { konst: false, neg0: false, zero: false }; 4];
        if let Some(v) = self.folds.get(id).and_then(Cell::get) {
            return (v, Reach::WHOLE);
        }
        if depth > 12 {
            return (UNKNOWN, Reach::CUT);
        }
        let Some(op) = self.instrs.get(id) else { return (UNKNOWN, Reach::WHOLE) };
        let mut reach = Reach::WHOLE;
        let v = match *op {
            IrOp::ConstF32(v) => v.map(Lane::K),
            /* an int or a bool constant: its bits (a bool is 0 or 1), as
             * [`Tree::exact_lane`] reads them; the operation reading a
             * lane says its type, and no float rule reads an int's or a
             * bool's lane */
            IrOp::ConstI32(k) => k.map(|x| Lane::K(x as u32)),
            IrOp::ConstBool(k) => k.map(|x| Lane::K(u32::from(x))),
            IrOp::LoadInput { .. }
            | IrOp::LoadUniform { .. }
            | IrOp::LoadUniformIdx { .. }
            | IrOp::Tex { .. }
            | IrOp::TexSize { .. } => NONE,
            /* `float(-7)`, `float(true)` of a literal: the float NIR folds
             * it to */
            IrOp::Alu(op @ (AluOp::I2f | AluOp::B2f), [a, ..])
                if matches!(
                    (op, self.instrs.get(a.val.0 as usize)),
                    (AluOp::I2f, Some(IrOp::ConstI32(_))) | (AluOp::B2f, Some(IrOp::ConstBool(_)))
                ) =>
            {
                core::array::from_fn(|i| {
                    let l = a.swizzle[i] as usize & 3;
                    Lane::K(match self.instrs.get(a.val.0 as usize) {
                        Some(&IrOp::ConstI32(k)) => (k[l] as f32).to_bits(),
                        Some(&IrOp::ConstBool(k)) if k[l] => 0x3f80_0000,
                        _ => 0,
                    })
                })
            }
            /* a negated zero is -0.0, and only a zero is */
            IrOp::Alu(AluOp::Fneg, [a, ..]) => {
                let (v, r) = self.fold(a, depth + 1, assumed);
                reach = reach.and(r);
                v.map(|l| match l {
                    Lane::K(x) => Lane::K(x ^ F32_NEG_ZERO),
                    Lane::Var { konst, zero, .. } => Lane::Var { konst, neg0: zero, zero },
                    Lane::Bot => Lane::Bot,
                })
            }
            IrOp::Alu(op, srcs) => {
                let n = op.arity();
                let mut lanes = [UNKNOWN; 3];
                for (k, l) in lanes.iter_mut().enumerate().take(n) {
                    let (v, r) = self.fold(srcs[k], depth + 1, assumed);
                    reach = reach.and(r);
                    *l = v;
                }
                /* `a + -a` (nir_opt_algebraic.py's `fadd(a, fneg(a))` is 0.0) */
                let neg_of = |q: Src, of: Src| matches!(self.instrs.get(q.val.0 as usize), Some(&IrOp::Alu(AluOp::Fneg, [t, ..])) if t.val == of.val);
                let cancel = op == AluOp::Fadd && (neg_of(srcs[0], srcs[1]) || neg_of(srcs[1], srcs[0]));
                let product =
                    matches!(op, AluOp::Fmul | AluOp::Ffma | AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 | AluOp::Bcsel);
                core::array::from_fn(|i| {
                    let l: [Lane; 3] = core::array::from_fn(|k| lanes[k][i]);
                    let l = &l[..n];
                    /* a value a loop has not made yet ([`Assumed`]) */
                    if l.contains(&Lane::Bot) {
                        return Lane::Bot;
                    }
                    /* a select on a known condition is the arm it picks,
                     * whatever the other one folds to (`atan`'s expansion
                     * selects `x` or `rcp(x)` on `|x| <= 1.0`, and `rcp`
                     * of a zero is left unknown: NIR folds the select once
                     * its condition is a constant) */
                    if let (AluOp::Bcsel, [Lane::K(c), t, e]) = (op, l) {
                        return if *c != 0 { *t } else { *e };
                    }
                    if let Some(k) = self.exact_lane(op, l) {
                        return k;
                    }
                    let maybe_const = |x: &Lane| matches!(x, Lane::K(_) | Lane::Var { konst: true, .. });
                    let zero_k = |x: &Lane| matches!(x, Lane::K(k) if k & !F32_NEG_ZERO == 0);
                    let konst = l.iter().all(maybe_const) || cancel || (product && l.iter().any(zero_k));
                    let sign = |x: &Lane| match x {
                        Lane::K(k) => k & F32_NEG_ZERO != 0,
                        Lane::Var { neg0, .. } => *neg0,
                        Lane::Bot => false,
                    };
                    /* a product is -0.0 with a zero and a negative factor:
                     * a -0.0 operand, a negative constant or a zero constant
                     * (by an unknown constant); a select is one of its
                     * operands; a sum of a value and its negation is 0.0
                     * (`+0.0`); anything else from a negative constant;
                     * and only with a factor that may be a zero: a factor
                     * no fold makes zero (a nonzero constant, a union of
                     * nonzero constants and run-time values) gives none */
                    let neg0 = konst
                        && match op {
                            AluOp::Bcsel => l.iter().skip(1).any(|x| x.may_be_neg0()),
                            _ if cancel || never_neg0(op) => false,
                            _ if product => l.iter().any(|x| sign(x) || zero_k(x)) && l.iter().any(|x| x.may_be_zero()),
                            _ => l.iter().any(sign),
                        };
                    /* the lane may fold to a zero: a product with a factor
                     * that may, a select with an arm that may, anything
                     * else that may fold at all */
                    let zero = konst
                        && match op {
                            AluOp::Bcsel => l.iter().skip(1).any(|x| x.may_be_zero()),
                            AluOp::Fmul => l.iter().any(|x| x.may_be_zero()),
                            _ => true,
                        };
                    Lane::Var { konst, neg0, zero }
                })
            }
            /* a local is the union of its stores. A store that reads the
             * local itself (a loop's `z = -z;`) reads what the stores make
             * so far: from nothing ([`Lane::Bot`]) the union is run again
             * until it no longer changes, as an unrolled loop's values are
             * the stores' in turn. One that does not settle, or a local
             * past the assumption table, is unknown */
            IrOp::LoadLocal { local, .. } => {
                if let Some((k, v)) = assumed.get(local.0) {
                    return (v, Reach { assumed: 1 << k, cut: false });
                }
                if let Some(stores) = self.reaching_stores(id) {
                    let mut v = [Lane::Var { konst: false, neg0: false, zero: false }; 4];
                    for (l, st) in stores.iter().enumerate() {
                        if let Some(src) = st {
                            let (x, r) =
                                self.fold(Src { val: src.val, swizzle: [src.swizzle[l]; 4] }, depth + 1, assumed);
                            reach = reach.and(r);
                            v[l] = x[0];
                        }
                    }
                    if reach == Reach::WHOLE {
                        if let Some(f) = self.folds.get(id) {
                            f.set(Some(v));
                        }
                    }
                    return (v, reach);
                }
                /* the slot this local takes in the table: what the walk
                 * read of it is the fixed point's own */
                let own = !(1u8 << assumed.n.min(7));
                let mut v = [Lane::Bot; 4];
                let mut settled = None;
                for _ in 0..8 {
                    let Some(inner) = assumed.with(local.0, v) else { return (UNKNOWN, Reach::CUT) };
                    let (next, r) = self.stores_of(local, depth, &inner);
                    reach = reach.and(Reach { assumed: r.assumed & own, cut: r.cut });
                    if next == v {
                        settled = Some(v);
                        break;
                    }
                    v = next;
                }
                match settled {
                    /* a lane no store writes has no value */
                    Some(v) => {
                        v.map(|l| if l == Lane::Bot { Lane::Var { konst: false, neg0: false, zero: false } } else { l })
                    }
                    None => return (UNKNOWN, Reach::CUT),
                }
            }
            _ => UNKNOWN,
        };
        if reach == Reach::WHOLE {
            if let Some(f) = self.folds.get(id) {
                f.set(Some(v));
            }
        }
        (v, reach)
    }

    /// A lane of `op` on constant lanes `l`, as NIR's constant folding
    /// computes it (`nir_opcodes.py`'s constant expressions, fp32): the
    /// float arithmetic and rounding, the int and bool operations and
    /// conversions, the compares and a select whose condition is known.
    /// `None`: an operand is no constant, or the operation is not folded
    /// here (the dot products and `any`/`all` reduce lanes, `idiv`/`imod`,
    /// the unsigned ones). A NaN, a zero whose sign NIR's folding may give
    /// otherwise (`fmin`/`fmax` of two zeros, `fsign` of -0.0, an `ffma`
    /// that gives a zero, `rcp(0.0)`), and in a mediump fragment shader a
    /// result fp16 may round to a zero, is a constant of unknown sign. A
    /// sum and a product keep their fp32 bits, infinities too, as the
    /// rule read them before (deqp_constop_cf_inf_fs). The random dEQP
    /// shaders' constant globals (`tan` as `sin(x) * rcp(cos(x))`, `abs`,
    /// `sign`, `int(..)` arithmetic) before a compare: the
    /// `neg_zero_variable` shape of mali-deqp-families.md.
    fn exact_lane(&self, op: AluOp, l: &[Lane]) -> Option<Lane> {
        use crate::shaderc::online::fmath;
        use AluOp::*;
        let mut k = [0u32; 3];
        for (d, x) in k.iter_mut().zip(l) {
            let Lane::K(v) = *x else { return None };
            *d = v;
        }
        let (a, b, c) = (k[0], k[1], k[2]);
        let (fa, fb, fc) = (f32::from_bits(a), f32::from_bits(b), f32::from_bits(c));
        let (ia, ib) = (a as i32, b as i32);
        let unknown = Lane::Var { konst: true, neg0: true, zero: true };
        let float = |r: f32| -> Lane {
            let fp16 = self.m.stage == crate::shaderc::SHC_STAGE_FRAGMENT && !self.highp_fragment;
            if r.is_nan() || (fp16 && r != 0.0 && r.abs() < 5.960_464_5e-8) {
                return unknown;
            }
            Lane::K(r.to_bits())
        };
        let finite = |x: f32| x.is_finite();
        let zero = |x: f32| x == 0.0;
        let boolean = |x: bool| Lane::K(u32::from(x));
        Some(match op {
            /* as before this rule: the fp32 bits, whatever they are */
            Fadd => Lane::K((fa + fb).to_bits()),
            Fmul => Lane::K((fa * fb).to_bits()),
            /* an exact zero factor by a finite one plus a zero: the
             * product is that zero, fused or not, and an exact zero sum is
             * -0.0 of two -0.0s alone (`atan(0.0)`'s `ffma(|x|, p, 0.0)`) */
            Ffma if ((zero(fa) && finite(fb)) || (zero(fb) && finite(fa))) && zero(fc) => {
                Lane::K((a ^ b) & c & F32_NEG_ZERO)
            }
            /* `fmaf` (`mesa_fold::fma32`); a zero result's sign is the
             * rounding's */
            Ffma if zero(mesa_fold::fma32(fa, fb, fc)) => unknown,
            Ffma => float(mesa_fold::fma32(fa, fb, fc)),
            Fmin | Fmax if zero(fa) && zero(fb) => unknown,
            Fmin => float(fa.min(fb)),
            Fmax => float(fa.max(fb)),
            Fabs => Lane::K(a & !F32_NEG_ZERO),
            /* `fsign` keeps a zero as it is (nir_opcodes.py:242): +0.0
             * stays +0.0; a -0.0 is left unknown */
            Fsign if a == 0 => Lane::K(0),
            Fsign if zero(fa) || !finite(fa) => unknown,
            Fsign => float(if fa > 0.0 { 1.0 } else { -1.0 }),
            Frcp if zero(fa) => unknown,
            Frcp => float(1.0 / fa),
            Ffloor => float(fmath::floor(fa)),
            Fceil => float(fmath::ceil(fa)),
            Ftrunc => float(fmath::trunc(fa)),
            Ffract => float(fa - fmath::floor(fa)),
            Flt | Fle | Feq | Fne if !finite(fa) || !finite(fb) => return None,
            Flt => boolean(fa < fb),
            Fle => boolean(fa <= fb),
            Feq => boolean(fa == fb),
            Fne => boolean(fa != fb),
            Iadd => Lane::K(ia.wrapping_add(ib) as u32),
            Imul => Lane::K(ia.wrapping_mul(ib) as u32),
            Ineg => Lane::K(ia.wrapping_neg() as u32),
            Imin => Lane::K(ia.min(ib) as u32),
            Imax => Lane::K(ia.max(ib) as u32),
            Iand => Lane::K(a & b),
            Ior => Lane::K(a | b),
            Ixor => Lane::K(a ^ b),
            Inot => Lane::K(!a),
            Ilt => boolean(ia < ib),
            Ile => boolean(ia <= ib),
            Ieq => boolean(ia == ib),
            Ine => boolean(ia != ib),
            I2f => float(ia as f32),
            B2f => float(if a != 0 { 1.0 } else { 0.0 }),
            B2i => Lane::K(u32::from(a != 0)),
            F2i if !finite(fa) || !(-2_147_483_648.0..2_147_483_648.0).contains(&fa) => return None,
            F2i => Lane::K(fmath::trunc(fa) as i32 as u32),
            F2b => boolean(fa != 0.0),
            I2b => boolean(a != 0),
            Bnot => boolean(a == 0),
            Bcsel => Lane::K(if a != 0 { b } else { c }),
            _ => {
                return match (l, libm_of(op)) {
                    ([Lane::K(x)], Some(f)) => Some(self.libm_lane(f, f32::from_bits(*x))),
                    _ => None,
                };
            }
        })
    }

    /// A lane of built-in `f` on the constant `x`, as Mesa folds it
    /// ([`mesa_fold::fold_glsl`]: `sqrt`, `inversesqrt`, `exp2`, `log2`,
    /// `sin` and `cos` fold to the same bits in the GLSL IR folder
    /// and in NIR's, docs/notes/mali-libm-fold.md 1.1 and 1.2). The bits
    /// only decide the -0.0 rules; no word is made of them. A result that
    /// is not finite, or one a mediump fragment shader's fp16 may round to
    /// a zero or an infinity (Mesa folds it there in fp16, 1.3), stays a
    /// constant of unknown sign. The `mainbuiltin` shape of
    /// deqp_negzero_* (`log2(float(18.625))`, `sqrt(float(6))` beside a
    /// compare: negzero N2).
    fn libm_lane(&self, f: mesa_fold::Libm, x: f32) -> Lane {
        let r = mesa_fold::fold_glsl(f, x, 0.0);
        let fp16 = self.m.stage == crate::shaderc::SHC_STAGE_FRAGMENT && !self.highp_fragment;
        /* fp16's smallest subnormal and largest finite value */
        let a = r.abs();
        if !r.is_finite() || (fp16 && r != 0.0 && (a < 5.960_464_5e-8 || a > 65504.0)) {
            return Lane::Var { konst: true, neg0: true, zero: true };
        }
        Lane::K(r.to_bits())
    }

    /// Value `s` reads an input, a uniform or a texel somewhere under it
    /// (through a local's stores too): it is no constant expression, as
    /// [`Tree::fill_varies`] found.
    fn varies(&self, s: Src) -> bool {
        self.varying.get(s.val.0 as usize).copied().unwrap_or(true)
    }

    /// [`Tree::varies`] of every value, and per local whether a store
    /// writes it a value that varies (or at an index that does): run to a
    /// fixed point, so that a local read before its stores (a loop's) and a
    /// chain of any depth (the constant globals of
    /// `shaders.random.all_features.fragment.13`, some 20 operations and
    /// locals deep: deqp_negzero_constglobal_*) are walked whole. A local
    /// read again under its own stores adds nothing.
    fn fill_varies(&mut self) {
        let n = self.instrs.len();
        if self.varying.len() < n {
            return;
        }
        self.varying.fill(false);
        loop {
            let mut grew = false;
            for i in 0..n {
                let op = self.instrs[i];
                let (v, local) = match op {
                    IrOp::LoadInput { .. }
                    | IrOp::LoadUniform { .. }
                    | IrOp::LoadUniformIdx { .. }
                    | IrOp::Tex { .. }
                    | IrOp::TexSize { .. } => (true, None),
                    IrOp::LoadLocal { local, index, .. } => {
                        let l = self.varying.get(n + local.0 as usize).copied().unwrap_or(true);
                        (l || index.is_some_and(|x| self.varies(x)), None)
                    }
                    IrOp::StoreLocal { local, .. } => {
                        let mut v = false;
                        op.for_each_src(|x| v |= self.varies(x));
                        (false, v.then_some(n + local.0 as usize))
                    }
                    _ => {
                        let mut v = false;
                        op.for_each_src(|x| v |= self.varies(x));
                        (v, None)
                    }
                };
                if v && !self.varying[i] {
                    self.varying[i] = true;
                    grew = true;
                }
                if let Some(l) = local {
                    if let Some(x) = self.varying.get_mut(l) {
                        if !*x {
                            *x = true;
                            grew = true;
                        }
                    }
                }
            }
            if !grew {
                break;
            }
        }
    }

    /// The union of what the stores of `local` write in each lane, with
    /// the locals of `assumed` read as it holds them ([`Tree::fold`]).
    fn stores_of(
        &self,
        local: crate::shaderc::online::ir::LocalId,
        depth: usize,
        assumed: &Assumed,
    ) -> ([Lane; 4], Reach) {
        let mut reach = Reach::WHOLE;
        let v = core::array::from_fn(|l| {
            let mut seen = Lane::Bot;
            for st in self.instrs.iter() {
                let IrOp::StoreLocal { local: to, src, write_mask, .. } = *st else { continue };
                if to != local || write_mask & (1 << l) == 0 {
                    continue;
                }
                let lane = Src { val: src.val, swizzle: [src.swizzle[l]; 4] };
                let (x, r) = self.fold(lane, depth + 1, assumed);
                reach = reach.and(r);
                let x = x[0];
                seen = match (seen, x) {
                    (Lane::Bot, x) | (x, Lane::Bot) => x,
                    (Lane::K(a), Lane::K(b)) if a == b => Lane::K(a),
                    (a, b) => Lane::Var {
                        konst: a.maybe_const() || b.maybe_const(),
                        neg0: a.may_be_neg0() || b.may_be_neg0(),
                        zero: a.may_be_zero() || b.may_be_zero(),
                    },
                };
            }
            seen
        });
        (v, reach)
    }

    /// Constant `c` is read by compares alone, each of which reads only
    /// its `-0.0` lanes (`Some(true)`); `Some(false)`: another reader, or a
    /// compare reading another lane; `None`: no reader.
    fn zero_for_compares(&self, c: usize) -> Option<bool> {
        let IrOp::ConstF32(v) = self.instrs[c] else { return Some(false) };
        let mut read = false;
        for (j, op) in self.instrs.iter().enumerate() {
            match *op {
                IrOp::Alu(AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne, s) => {
                    let w = usize::from(self.comps[j]).clamp(1, 4);
                    for x in &s[..2] {
                        if x.val.0 as usize == c {
                            read = true;
                            if !x.swizzle[..w].iter().all(|&l| v[l as usize & 3] == F32_NEG_ZERO) {
                                return Some(false);
                            }
                        }
                    }
                }
                o => {
                    let mut reads = false;
                    o.for_each_src(|x| reads |= x.val.0 as usize == c);
                    if reads {
                        return Some(false);
                    }
                }
            }
        }
        read.then_some(true)
    }
}

/// The bits of `-0.0` in fp32.
const F32_NEG_ZERO: u32 = 0x8000_0000;

/// `build_asin`'s polynomial as the front end writes it (builtin_call.rs
/// `asin`: `c0` to `c3`).
const ASIN_COEFFS: [f32; 4] = [-0.018_729_3, 0.074_261, -0.212_114_4, 1.570_728_8];

/// `nir_atan`'s polynomial as the front end writes it (builtin_call.rs
/// `ATAN_COEFFS`), the first coefficient first.
const ATAN_COEFFS: [f32; 6] = [-0.012_132_321_5, 0.053_681_377, -0.117_350_32, 0.193_892_5, -0.332_675_64, 0.999_979_3];

/// The value GLSL gives a lane of the one-argument float built-in `name`
/// (`arity` its arguments) on a constant ([`Tree::const_builtins`]):
/// `asin`, `acos`, `atan`, `tan`, `sin` and `cos`; `None` for any other,
/// and per lane
/// where this build cannot give it. Mesa calls the C library of the host
/// it runs on (ir_expression_operation.py:568-572; glibc 2.44 on the
/// reference host), whose `asinf`, `acosf` and `atanf` are CORE-MATH's,
/// correctly rounded, and whose `sinf` and `cosf` are Arm's. Where the
/// build carries the port of those (`mali::snir`'s fold_libm, through the
/// code generator's table, as varying_use.rs reads it: `host-test` and
/// `mali-shader-nir`) the lane is glibc's own. Elsewhere `asin`, `acos`
/// and `atan` are [`mesa_fold::fold_glsl`]'s f64 evaluation rounded once,
/// which is the correctly rounded value but where the f64 error crosses a
/// rounding boundary (mesa_fold.rs, level 2), and `sin`, `cos` and `tan`
/// take `sinf` and `cosf` where `fold_float` gives their bits (below 120
/// in magnitude).
fn const_libm(name: &str, arity: u8) -> Option<fn(f32) -> Option<f32>> {
    if arity != 1 {
        return None;
    }
    Some(match name {
        /* `sin(theta) / cos(theta)`, one float division */
        "tan" => |x| Some(libm_c("sin", x)? / libm_c("cos", x)?),
        "sin" => |x| libm_c("sin", x),
        "cos" => |x| libm_c("cos", x),
        "asin" => |x| libm_c("asin", x),
        "acos" => |x| libm_c("acos", x),
        "atan" => |x| libm_c("atan", x),
        _ => return None,
    })
}

/// glibc 2.44's `<name>f` of `x` ([`const_libm`]): the port the code
/// generator's table carries.
#[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir), not(test)))]
fn libm_c(name: &str, x: f32) -> Option<f32> {
    let c = &super::mali_codegen::codegen().libm;
    Some(match name {
        "sin" => (c.sinf)(x),
        "cos" => (c.cosf)(x),
        "asin" => (c.asinf)(x),
        "acos" => (c.acosf)(x),
        "atan" => (c.atanf)(x),
        _ => return None,
    })
}

/// `<name>f` of `x` without the port ([`const_libm`]; this crate's unit
/// tests hold no code generator either).
#[cfg(not(all(feature = "gpu-mali", any(feature = "host-test", mali_snir), not(test))))]
fn libm_c(name: &str, x: f32) -> Option<f32> {
    use crate::shaderc::online::fold::fold_float;
    use mesa_fold::Libm;
    let op = match name {
        "asin" => return Some(mesa_fold::fold_glsl(Libm::Asin, x, 0.0)),
        "acos" => return Some(mesa_fold::fold_glsl(Libm::Acos, x, 0.0)),
        "atan" => return Some(mesa_fold::fold_glsl(Libm::Atan, x, 0.0)),
        "sin" => AluOp::Fsin,
        "cos" => AluOp::Fcos,
        _ => return None,
    };
    fold_float(op, x.to_bits(), 0, 0).map(f32::from_bits)
}

/// The built-in Mesa folds with the host libm that unary `op` is
/// ([`Tree::libm_lane`]); `None` for any other op.
fn libm_of(op: AluOp) -> Option<mesa_fold::Libm> {
    use mesa_fold::Libm;
    Some(match op {
        AluOp::Fsqrt => Libm::Sqrt,
        AluOp::Frsq => Libm::Rsq,
        AluOp::Fexp2 => Libm::Exp2,
        AluOp::Flog2 => Libm::Log2,
        AluOp::Fsin => Libm::Sin,
        AluOp::Fcos => Libm::Cos,
        _ => return None,
    })
}

/// One lane of a compare operand as NIR's constant folding can make it
/// ([`Tree::fold`]): a constant's bits, or a value of no known constant,
/// with whether NIR may still fold it to a constant (`konst`) and to -0.0
/// (`neg0`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lane {
    K(u32),
    Var {
        konst: bool,
        neg0: bool,
        /// It may fold to +0.0 or -0.0 (`konst` too).
        zero: bool,
    },
    /// No value yet: a local's lane no store has made, while
    /// [`Tree::fold`] runs a loop's stores to their fixed point.
    Bot,
}

/// Operation `op` never gives a float `-0.0`, whatever its operands, as
/// NIR's constant folding computes it: a conversion to float of an int or a
/// bool (`+0.0` at most), a value that is no float (a compare, an integer or
/// a boolean operation, a conversion to int or bool), and `abs`,
/// `inversesqrt` (`-inf` of `-0.0`), `exp2` (`+0.0` at most), `log2` (`+0.0`
/// of `1.0` only) and `cos` (never exactly zero). The front end's
/// `float(b) + 0.001` of a folded compare `b`, `inversesqrt(exp(5.0 + p))`
/// (deqp_negzero_constglobal_*): Mesa folds them to a constant that is not
/// `-0.0`.
fn never_neg0(op: AluOp) -> bool {
    use AluOp::*;
    matches!(
        op,
        B2f | I2f
            | U2f
            | Fabs
            | Frsq
            | Fexp2
            | Flog2
            | Fcos
            | Flt
            | Fle
            | Feq
            | Fne
            | Ilt
            | Ile
            | Ieq
            | Ine
            | Ult
            | Ule
            | Iadd
            | Imul
            | Idiv
            | Imod
            | Ineg
            | Ishl
            | Ishr
            | Iand
            | Ior
            | Ixor
            | Udiv
            | Umod
            | Ushr
            | Imin
            | Imax
            | Umin
            | Umax
            | Inot
            | B2i
            | F2i
            | F2u
            | F2b
            | I2b
            | Bnot
            | Bany
            | Ball
    )
}

/// The locals [`Tree::fold`] is folding, each with what its stores make
/// so far: a store that reads one of them reads that.
#[derive(Clone, Copy)]
struct Assumed {
    ids: [u32; 8],
    lanes: [[Lane; 4]; 8],
    n: usize,
}

impl Assumed {
    const NONE: Assumed = Assumed { ids: [0; 8], lanes: [[Lane::Bot; 4]; 8], n: 0 };

    /// The slot of local `id` and what it holds.
    fn get(&self, id: u32) -> Option<(usize, [Lane; 4])> {
        self.ids[..self.n].iter().position(|&x| x == id).map(|k| (k, self.lanes[k]))
    }

    /// This table and local `id` holding `v`; `None` when it is full.
    fn with(&self, id: u32, v: [Lane; 4]) -> Option<Assumed> {
        let mut a = *self;
        if a.n == a.ids.len() {
            return None;
        }
        a.ids[a.n] = id;
        a.lanes[a.n] = v;
        a.n += 1;
        Some(a)
    }
}

/// What a walk of [`Tree::fold`] read besides lanes: the slots of
/// [`Assumed`] it read (a bit each), and whether it was cut short (too
/// deep, too many locals at once, a loop that did not settle). Only a
/// whole walk that read no slot is what the value is, and is kept
/// ([`Tree::fill_folds`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Reach {
    assumed: u8,
    cut: bool,
}

impl Reach {
    const WHOLE: Reach = Reach { assumed: 0, cut: false };
    const CUT: Reach = Reach { assumed: 0, cut: true };

    fn and(self, o: Reach) -> Reach {
        Reach { assumed: self.assumed | o.assumed, cut: self.cut || o.cut }
    }
}

impl Lane {
    /// The lane is, or may fold to, a constant.
    fn maybe_const(self) -> bool {
        matches!(self, Lane::K(_) | Lane::Var { konst: true, .. })
    }

    /// The lane is, or may fold to, +0.0 or -0.0.
    fn may_be_zero(self) -> bool {
        match self {
            Lane::K(x) => x & !F32_NEG_ZERO == 0,
            Lane::Var { zero, .. } => zero,
            Lane::Bot => false,
        }
    }

    /// The lane is, or may fold to, -0.0.
    fn may_be_neg0(self) -> bool {
        match self {
            Lane::K(x) => x == F32_NEG_ZERO,
            Lane::Var { neg0, .. } => neg0,
            Lane::Bot => false,
        }
    }
}

/// [`remap_srcs`] with a mutable closure.
fn remap_srcs_mut(op: &mut IrOp, f: &mut impl FnMut(&mut Src)) {
    let cell = core::cell::RefCell::new(f);
    remap_srcs(op, &|s: &mut Src| (cell.borrow_mut())(s));
}

/// Every source `op` reads, through `f`.
fn remap_srcs(op: &mut IrOp, f: &impl Fn(&mut Src)) {
    match op {
        IrOp::Alu(_, s) => s.iter_mut().for_each(f),
        IrOp::StoreOutput { src, .. } => f(src),
        IrOp::StoreLocal { index, src, .. } => {
            if let Some(i) = index {
                f(i);
            }
            f(src);
        }
        IrOp::LoadLocal { index: Some(i), .. } => f(i),
        IrOp::LoadUniformIdx { index, .. } => f(index),
        IrOp::Tex { coord, lod, .. } => {
            f(coord);
            match lod {
                crate::shaderc::online::ir::TexLod::Bias(x)
                | crate::shaderc::online::ir::TexLod::Lod(x)
                | crate::shaderc::online::ir::TexLod::Fetch(x) => f(x),
                crate::shaderc::online::ir::TexLod::Grad { ddx, ddy } => {
                    let (mut a, mut b) = (Src::id(*ddx), Src::id(*ddy));
                    f(&mut a);
                    f(&mut b);
                    *ddx = a.val;
                    *ddy = b.val;
                }
                crate::shaderc::online::ir::TexLod::Implicit => {}
            }
        }
        IrOp::TexSize { lod, .. } => f(lod),
        _ => {}
    }
}

/// The post-order of record `k`'s tree: operand 0, operand 1, the record.
fn post_order(rec: &[(u32, [Child; 2])], k: usize, out: &mut [Child], n: &mut usize) -> Result<(), MaliError> {
    for c in rec[k].1 {
        match c {
            Child::E(e) => post_order(rec, e, out, n)?,
            l => {
                *out.get_mut(*n).ok_or(MaliError::Rebalance)? = l;
                *n += 1;
            }
        }
    }
    *out.get_mut(*n).ok_or(MaliError::Rebalance)? = Child::E(k);
    *n += 1;
    Ok(())
}

/// `tree_to_vine` (opt_rebalance_tree.cpp:70-99) from record 0.
fn tree_to_vine(rec: &mut [(u32, [Child; 2])]) -> usize {
    let mut size = 0usize;
    let mut vine_tail = Child::E(0);
    let mut remainder = Some(rec[0].1[1]);
    while let Some(r) = remainder {
        let left = match r {
            Child::E(k) => match rec[k].1[0] {
                Child::E(l) => Some(l),
                Child::L(_) => None,
            },
            Child::L(_) => None,
        };
        match (left, r) {
            (Some(t), Child::E(rk)) => {
                /* rotate */
                rec[rk].1[0] = rec[t].1[1];
                rec[t].1[1] = r;
                remainder = Some(Child::E(t));
                if let Child::E(vt) = vine_tail {
                    rec[vt].1[1] = Child::E(t);
                }
            }
            _ => {
                /* move vine_tail down one */
                vine_tail = r;
                remainder = match r {
                    Child::E(k) => Some(rec[k].1[1]),
                    Child::L(_) => None,
                };
                size += 1;
            }
        }
    }
    size
}

/// `compression` (:101-113).
fn compression(rec: &mut [(u32, [Child; 2])], count: usize) {
    let mut scanner = 0usize;
    for _ in 0..count {
        let Child::E(child) = rec[scanner].1[1] else { return };
        rec[scanner].1[1] = rec[child].1[1];
        let Child::E(s) = rec[scanner].1[1] else { return };
        scanner = s;
        rec[child].1[1] = rec[scanner].1[0];
        rec[scanner].1[0] = Child::E(child);
    }
}

/// `vine_to_tree` (:115-123).
fn vine_to_tree(rec: &mut [(u32, [Child; 2])], size: usize) {
    let mut n = size as isize - 1;
    let mut m = n / 2;
    while m > 0 {
        compression(rec, m as usize);
        n -= m + 1;
        m = n / 2;
    }
}

#[cfg(test)]
#[path = "glsl_tests.rs"]
mod tests;
