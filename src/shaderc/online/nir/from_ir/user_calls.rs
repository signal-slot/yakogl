// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Calls to the shader's own functions (#11251 item F), as Mesa 26.2.1 has
//! them at the translation's point (paths under `src/compiler/glsl/`
//! unless named).
//!
//! ast_to_hir keeps a call as an `ir_call` whose result goes to a new
//! temporary `<name>_retval` (ast_function.cpp:672-693), the callee a
//! function of its own that the GLSL passes optimise apart from its callers
//! (`do_common_optimization` runs per function; a call ends a basic block,
//! ir_basic_block.cpp:79-82). glsl_to_nir makes the call
//! (glsl_to_nir.cpp:1807-1890): a `return_tmp` for the result, then for
//! each parameter a variable `param` that an `in` or `inout` parameter
//! stores its argument in (one that holds a sampler has none, it is the
//! argument's deref, :1829-1832), the call,
//! the copy back of each `out` and `inout` parameter to its argument and
//! last `<name>_retval = return_tmp`. In the callee a parameter's read is
//! a read of that variable (:2850-2867) and `return e` stores `e` in the
//! call's `return_tmp` (:870-891). `gl_nir_inline_functions`
//! (gl_nir_linker.c:142-151) stores each function's constant initializers
//! at its own top (`nir_lower_variable_initializers`), lowers the returns
//! (`nir_lower_returns`) and inlines the calls (`nir_inline_functions`):
//! the callee's body takes the call's place, its variables the caller's,
//! its initializers after the parameters' stores. All of this is before
//! the first `nir_lower_vars_to_ssa`, where the translation's NIR is
//! compared.
//!
//! The front end inlines a call itself (lower.rs `inline`): an `in`
//! parameter the body never assigns is a name for its argument's value,
//! and the call's value is the value of the body's `return`. Its record
//! ([`ir::UserCall`]) says where each part of the call is. [`expand`]
//! makes a module with Mesa's variables from it, before anything else of
//! the translation reads the module (a GLSL pass works inside a function,
//! so it must see the variables too):
//!
//! - each parameter a variable of its own (a parameter the front end gave
//!   a local keeps it), whose stores come after the arguments' own
//!   statements (a nested call's), in the parameters' order, each argument
//!   made at its store ([`super::glsl_ir::defer_rhs`] moves it there);
//! - each operation of the body that reads a parameter reads the variable
//!   (one `load_deref` per operand, as glsl_to_nir has one per
//!   `ir_dereference_variable`); a built-in's call reads it once for each
//!   of its arguments ([`Origin::Builtin`]'s arguments, which its
//!   expansion's steps read too); the terms of a matrix product of it
//!   share one read, which the product's translation makes one per column
//!   ([`product_before`]);
//! - the body's `return e` stores `e` in `return_tmp`; after the copies
//!   back, `<name>_retval` is stored from it, and the caller's read of the
//!   call's value is a read of `<name>_retval`. A built-in's call returned
//!   bare (`return all(...)`) is first stored in the built-in's own
//!   `<b>_retval`, which `return_tmp` is stored from ([`bare_retval`]);
//!   a one-lane parameter of a constant argument read as an operation's
//!   operand is a scalar operand ([`Emit::scalar_reads`]).
//!
//! The walk ([`Calls`]) then has the body apart: the edges of GLSL's basic
//! blocks around it (cf.rs `steps`) and its own initializers at its top
//! (cf.rs `Tx::walk`, vars.rs `Tx::initializers`).
//!
//! `lower_precision` (precision.rs) runs on these variables as Mesa's does
//! on GLSL IR, which leaves a parameter at 32 bits (lower_precision.cpp
//! :1018-1030): a parameter's read records the class of the read's
//! expression (a mediump tree reads it through `f2fmp`), and the module
//! has the temporaries `lower_variables_visitor` adds for a call
//! (:1283-1350, :1173-1199): a mediump float result goes to a 32-bit
//! `lowerp` and `<name>_retval` is a 16-bit temporary stored `f2fmp` of it
//! after the call (graftable, an assignment's); an `out` or `inout`
//! argument that is a 16-bit local is copied through a `lowerp`; `return
//! t` of a 16-bit local returns through a `lowerp`.
//!
//! A `return` before the end of a function: the front end stores each
//! return's value in a result slot, which is glsl_to_nir's `return_tmp`
//! here, and moves what follows an `if` whose branch returns into its
//! other branch, as `nir_lower_returns` does when the `if` is not in a
//! loop and no branch returns on some paths only (nir_lower_returns.c
//! :151-174). That pass also keeps a `return` flag, an immediate false at
//! the callee's top (before its initializers) and true after each return
//! before the end (:212-232), which [`Tx::call_body`] makes; a return that
//! GLSL's do_if_simplification left last has none. A vector constructor
//! of fewer lanes returned keeps ast_to_hir's `vec_ctor`, which no graft
//! moves into a bare return value (of a mediump value a 16-bit temporary,
//! returned through a 32-bit `lowerp` as a 16-bit local is), and a 16-bit
//! local returned whole its `lowerp`. A built-in's call returned bare
//! with a mediump or lowp float value is the same: its `<b>_retval` is a
//! 16-bit temporary, returned through a `lowerp` ([`bare_half`]). An `if`
//! whose two branches return (`if (c) return a; else return b;`) is one
//! return in each branch: each stores `return_tmp` and sets the flag.
//!
//! A function that returns a matrix by one final `return e`: lower_jumps'
//! return value, `return_tmp` and `<name>_retval` are copies of the whole
//! matrix that nir_lower_vars_to_ssa removes, so the record has no value
//! ([`UserCall::ret`] None) and the caller reads the columns the body
//! made; `e`'s literal negation is from_ir/locals.rs's `mat_op_to_vec`
//! temporary.
//!
//! A return before the end of a function is a node where it stands, which
//! cf.rs gives GLSL's passes and `lower_returns` lowers as
//! `nir_lower_returns` does, after `do_lower_jumps`; a value's is its store
//! into the result slot right before.
//!
//! A function that returns a structure (ES 1.00) by one final `return e`:
//! `e` fills the front end's run for `return_tmp`, copied whole to the run
//! for `<name>_retval` after the copies back, which the caller's
//! assignment copies ([`crate::shaderc::online::ir::RetRun`]; the copies
//! are aggregates.rs's).
//!
//! A body of no instruction (`vec4 f(vec4 a) { return a.yzwx; }`, `int
//! f(int a) { return a; }`): the front end has the call's value as the
//! argument's under the body's swizzle, and the caller's swizzle of the
//! call composed with it. The parameter's store, its read through the
//! body's swizzle into `return_tmp` and `<name>_retval` are made as for
//! any body; the caller's read of `<name>_retval` takes the lanes of the
//! returned value it read ([`ret_lanes`]). Nested calls (`f(f(x).xy)`)
//! share the argument's value: the last call made is the one its caller
//! reads ([`Emit::call_value`]). The record of that value holds the body's
//! and the callers' composed reads (a swizzle of a swizzle, a lane read
//! into several), which GLSL has as reads of `param` and `<name>_retval`:
//! the new reads get their own form ([`Emit::set_read_form`]), the
//! argument's read the constructor's of a one-lane value or none.
//!
//! A function with a path that ends without a `return` (`float f(float
//! x) { if (x > 0.0) return -x; }`): `return_tmp` is not written on that
//! path, which `nir_lower_vars_to_ssa` reads as an undefined value. The
//! front end gives its result slot a zero ahead of the body (lower.rs
//! `inline_with_slot`, [`Origin::NoReturn`]): a store and its constant
//! that stand before the body with later value ids ([`unreturned_zero`],
//! which [`place`] lets be) and that the translation does not make
//! ([`unreturned`]).
//!
//! Refused by name: what the record names (a
//! structure or a matrix returned before the end, a value returned before
//! the end of a function called as a statement, an `out` or `inout` matrix
//! parameter
//! (an `in` one is matrix_params.rs's, a structure or an array one
//! local_arrays.rs's: one `param` copied whole), an
//! argument of `out` that is no whole variable, a structure or array
//! result in ES 3.00, a matrix result computed in another class than the
//! function's, a function of a value with no `return`), a read
//! of a parameter the front end folded (a constant argument), and the
//! shapes where the IR shares one value between two of these places (but
//! nested calls of bodies of no instruction).
//!
//! A parameter that holds a sampler has no variable: glsl_to_nir's call
//! parameter is the uniform's deref, which inlining puts where the body
//! reads it, and the front end has those reads as the uniform's own. An
//! `int` parameter that indexes an array of one element at run time is
//! read for the `deref_array`, which the front end has as element 0 with
//! no compare ([`Emit::dropped_index`]: the read stays, unread).

use super::super::{CfId, CfKind};
use super::*;
use crate::shaderc::online::ir::{CallParam, CallRead, LocalId, Range, Type as IrType, UserCall, VarDecl};

/// What a local of the expanded module is to a call ([`expand`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Role {
    /// The source's variable or the front end's temporary.
    None,
    /// glsl_to_nir's `param`: NIR's variable, never a GLSL one, so no GLSL
    /// pass sees it (glsl_ir.rs).
    Param,
    /// glsl_to_nir's `return_tmp`: NIR's too.
    Return,
    /// ast_to_hir's `<name>_retval`: GLSL's temporary, which only the call
    /// writes (no `ir_assignment`, so nothing grafts it).
    Retval,
    /// The source's variable an `out` or `inout` parameter is copied back
    /// to: the call writes it, no `ir_assignment`, and reads it, so
    /// do_tree_grafting never grafts it (opt_tree_grafting.cpp:389-401).
    OutArg,
}

impl Role {
    /// A variable of the call's own, no source's.
    pub(super) fn of_call(self) -> bool {
        matches!(self, Role::Param | Role::Return | Role::Retval)
    }
}

/// The body of one call in the expanded module: its values `body..tail`.
/// The parameters' stores come right before `body`; `return_tmp`'s store
/// (of a function with a value) is the body's last value.
///
/// The call itself is the values `start..end`: from the first value of its
/// parameters' stores to the store of `<name>_retval` from `return_tmp`
/// (of a call without a value, to the last copy back). The read of
/// `<name>_retval` and what `lower_precision` adds after the call come
/// after `end`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Body {
    pub body: u32,
    pub tail: u32,
    pub start: u32,
    pub end: u32,
}

/// The calls of an expanded module, for the translation.
#[derive(Clone, Copy, Debug)]
pub(super) struct Calls<'a> {
    /// The bodies, outermost first among those that nest.
    pub bodies: &'a [Body],
    /// Each local's [`Role`], by [`LocalId`].
    pub roles: &'a [Role],
}

impl Calls<'_> {
    pub(super) const NONE: Calls<'static> = Calls { bodies: &[], roles: &[] };
}

/// The locals the front end gave a call's parameters, which its record
/// names ([`CallParam::Slot`], [`CallParam::Run`]): Mesa's `param`
/// variables, not the source's ([`super::super::scope::owns`] counts them apart).
pub fn is_param_slot(m: &Module<'_>, l: usize) -> bool {
    m.user_calls
        .iter()
        .flat_map(|c| c.params.iter())
        .any(|p| matches!(*p, CallParam::Slot { local, .. } if local.0 as usize == l))
        || super::local_arrays::is_run_param(m, l)
}

/// For each local, the innermost call whose body declares it
/// ([`UserCall::locals`]), or [`NO_CALL`] for one of `main`'s body: two
/// locals of one entry are declared in one function's copy, not in two
/// calls' copies of the callee's variables, which share its names.
pub fn declaring_calls<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a mut [u32], PassError> {
    let owner = arena.alloc_filled(m.locals.len(), NO_CALL).map_err(oom)?;
    for (k, c) in m.user_calls.iter().enumerate() {
        let end = (c.locals[1] as usize).min(owner.len());
        let Some(own) = owner.get_mut(c.locals[0] as usize..end) else { continue };
        for o in own {
            /* of the calls that hold it, the one whose locals start last */
            if m.user_calls.get(*o as usize).is_none_or(|x| x.locals[0] <= c.locals[0]) {
                *o = k as u32;
            }
        }
    }
    Ok(owner)
}

/// No call, in the tables by call.
const NO_CALL: u32 = u32::MAX;

fn oom<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// The pieces of the walk ([`Tx::close_piece`]): each call `main` makes,
/// whose variables go to SSA when it is built (lower_vars_to_ssa.rs
/// `lower_closed`).
pub(super) struct Pieces<'a> {
    /// The bodies ([`Calls::bodies`]); none when the walk lowers nothing
    /// ahead of the whole pass.
    bodies: &'a [Body],
    /// By [`LocalId`]: the one outermost call (of [`Calls::bodies`]) whose
    /// values ([`Body::start`] to [`Body::end`]) hold every `LoadLocal`
    /// and `StoreLocal` of the local, [`Pieces::NOT_ONE`] for a local
    /// `main` or two such calls name, or that no instruction names.
    owner: &'a [u32],
    /// The piece being built.
    open: Option<Open>,
    /// `lower_closed`'s table and the variables listed for it
    /// ([`Tx::close_piece`]), of every piece in turn: a table for each
    /// carved the arena's free blocks up.
    room: AVec<'a, super::super::lower_vars_to_ssa::Closing>,
    left: AVec<'a, u32>,
}

/// The piece being built ([`Tx::open_piece`]).
#[derive(Clone, Copy)]
struct Open {
    /// The call ([`Calls::bodies`]).
    call: u32,
    /// The creation number (`Shader::next_var_number`) of the first
    /// variable made in it, and the block it starts in.
    lo: u32,
    from: BlockId,
    /// How many of [`Tx::stmts`] and [`Tx::lowerps`] were made before it.
    stmts: usize,
    lowerps: usize,
    /// The variables made in the call's body, once that is built: the
    /// first's creation number, one past the last's.
    body: Option<(u32, u32)>,
}

impl<'a> Pieces<'a> {
    const NOT_ONE: u32 = u32::MAX;

    /// The pieces of module `m` with the bodies `bodies`; none unless `on`.
    pub(super) fn new(m: &Module<'_>, bodies: &'a [Body], on: bool, arena: &Arena<'a>) -> Result<Self, PassError> {
        let none = Pieces { bodies: &[], owner: &[], open: None, room: AVec::new(), left: AVec::new() };
        if !on || bodies.is_empty() {
            return Ok(none);
        }
        const UNNAMED: u32 = u32::MAX - 1;
        let owner = arena.alloc_filled(m.locals.len(), UNNAMED).map_err(oom)?;
        /* the outermost call of each value: of the calls that hold it, the
         * one whose body starts first */
        let outer = arena.alloc_filled(m.instrs.len(), Self::NOT_ONE).map_err(oom)?;
        for (k, b) in bodies.iter().enumerate() {
            let Some(values) = outer.get_mut(b.start as usize..b.end as usize) else { continue };
            for o in values {
                if bodies.get(*o as usize).is_none_or(|x| b.body < x.body) {
                    *o = k as u32;
                }
            }
        }
        for (op, &outer) in m.instrs.iter().zip(outer.iter()) {
            let (Op::LoadLocal { local, .. } | Op::StoreLocal { local, .. }) = *op else { continue };
            if let Some(o) = owner.get_mut(local.0 as usize) {
                *o = if *o == UNNAMED || *o == outer { outer } else { Self::NOT_ONE };
            }
        }
        // SAFETY: the latest allocation, which nothing refers to.
        unsafe { arena.give_back(outer) };
        Ok(Pieces { bodies, owner, ..none })
    }
}

/// What [`expand`] asks of the module for every call, worked out once from
/// the module it is given, which it only reads: walked again for each call,
/// they took time with the square of the calls (issue #36500).
struct Facts<'a> {
    /// By value: [`Facts::COND`], [`Facts::ARG`], [`Facts::ZERO`].
    is: &'a mut [u8],
    /// The calls with a value: the value and the call, in order.
    valued: &'a [(u32, u32)],
}

/// The facts only the plan of the calls asks for, given back before the
/// new module is made.
struct PlanFacts<'a> {
    /// By node ([`Module::nodes`]), of the nodes under the body: the least
    /// and greatest value the node holds ([`span`]), and how many
    /// instructions.
    span: &'a mut [(u32, u32)],
    count: &'a mut [u32],
    /// By value: the first and the last instruction that reads it, (MAX, 0)
    /// for none.
    readers: &'a mut [(u32, u32)],
}

impl PlanFacts<'_> {
    /// Whether the caller reads the value `v` of the call `c` after it.
    fn read_after(&self, facts: &Facts<'_>, c: &UserCall<'_>, v: ValueId) -> bool {
        let (first, last) = self.readers.get(v.0 as usize).copied().unwrap_or((u32::MAX, 0));
        let read = first <= last && (first < c.start || last >= c.end);
        read || facts.marked(v, Facts::ARG | Facts::COND)
    }
}

impl<'a> Facts<'a> {
    /// The value is an `if`'s condition.
    const COND: u8 = 1;
    /// The origin table's arguments name the value.
    const ARG: u8 = 2;
    /// The value is a result slot's zero ([`Facts::unreturned_zero`]).
    const ZERO: u8 = 4;

    /// The facts of `m`, whose instructions are each in one node: refused
    /// otherwise.
    fn new(m: &Module<'_>, arena: &Arena<'a>) -> Result<(Facts<'a>, PlanFacts<'a>), PassError> {
        let n = m.instrs.len();
        let mut valued = AVec::new();
        for (k, c) in m.user_calls.iter().enumerate() {
            if let Some(r) = c.ret {
                valued.push(arena, (r.val.0, k as u32)).map_err(oom)?;
            }
        }
        valued.as_mut_slice().sort_unstable();
        let mut f = Facts { is: arena.alloc_filled(n, 0).map_err(oom)?, valued: valued.into_slice() };
        let mut plan = PlanFacts {
            span: arena.alloc_filled(m.nodes.len(), (u32::MAX, 0)).map_err(oom)?,
            count: arena.alloc_filled(m.nodes.len(), 0).map_err(oom)?,
            readers: arena.alloc_filled(n, (u32::MAX, 0)).map_err(oom)?,
        };
        let seen = arena.alloc_filled(n, 0u8).map_err(oom)?;
        f.nodes(m, m.body, &mut plan, seen, 0)?;
        if seen.iter().any(|&s| s != 1) {
            return Err(shape("a call in a module whose instructions are not each in one node"));
        }
        // SAFETY: nothing refers to it after this.
        unsafe { arena.give_back(seen) };
        for (i, op) in m.instrs.iter().enumerate() {
            let zero = m.origin_of(ValueId(i as u32)) == Some(Origin::NoReturn);
            if zero && matches!(op, Op::StoreLocal { .. }) {
                f.is[i] |= Self::ZERO;
            }
            op.for_each_src(|s| {
                let v = s.val.0 as usize;
                if let Some(r) = plan.readers.get_mut(v) {
                    *r = join(*r, (i as u32, i as u32));
                    if zero && matches!(m.instrs[v], Op::ConstF32(_)) {
                        f.is[v] |= Self::ZERO;
                    }
                }
            });
        }
        for a in m.origin_args {
            f.mark(a.val, Self::ARG);
        }
        Ok((f, plan))
    }

    fn mark(&mut self, v: ValueId, what: u8) {
        if let Some(x) = self.is.get_mut(v.0 as usize) {
            *x |= what;
        }
    }

    fn marked(&self, v: ValueId, what: u8) -> bool {
        self.is.get(v.0 as usize).is_some_and(|x| x & what != 0)
    }

    /// The facts of the nodes of the list `r` and those under them, and how
    /// often each instruction is in one (`seen`); the list's own span and
    /// count.
    fn nodes(
        &mut self,
        m: &Module<'_>,
        r: Range,
        plan: &mut PlanFacts<'_>,
        seen: &mut [u8],
        depth: u32,
    ) -> Result<((u32, u32), u32), PassError> {
        if depth > 64 {
            return Err(shape("control flow nested deeper than 64"));
        }
        let mut all = ((u32::MAX, 0), 0);
        for (k, node) in m.nodes_of(r).iter().enumerate() {
            let (span, count) = match *node {
                Node::Instr(i) => {
                    if let Some(s) = seen.get_mut(i.0 as usize) {
                        *s = s.saturating_add(1);
                    }
                    ((i.0, i.0), 1)
                }
                Node::If { cond, then_, else_ } => {
                    self.mark(cond.val, Self::COND);
                    let t = self.nodes(m, then_, plan, seen, depth + 1)?;
                    let e = self.nodes(m, else_, plan, seen, depth + 1)?;
                    (join(t.0, e.0), t.1 + e.1)
                }
                Node::Loop { body, .. } => self.nodes(m, body, plan, seen, depth + 1)?,
                Node::Break | Node::Continue | Node::Return => ((u32::MAX, 0), 0),
            };
            let at = r.first as usize + k;
            (plan.span[at], plan.count[at]) = (span, count);
            all = (join(all.0, span), all.1 + count);
        }
        Ok(all)
    }

    /// Whether `node` is the front end's zero of a result slot a path
    /// leaves unwritten ([`Origin::NoReturn`]) or the constant made for it
    /// (a later statement of the list may read that constant too): made
    /// after the body and put before it (lower.rs `inline_with_slot`).
    fn unreturned_zero(&self, node: &Node) -> bool {
        matches!(*node, Node::Instr(i) if self.marked(ValueId(i.0), Self::ZERO))
    }

    /// The calls whose value is `v`, in their order.
    fn calls_of(&self, v: ValueId) -> impl Iterator<Item = usize> + '_ {
        let first = self.valued.partition_point(|x| x.0 < v.0);
        self.valued[first..].iter().take_while(move |x| x.0 == v.0).map(|x| x.1 as usize)
    }
}

/// What [`expand`] plans for one call of the record.
#[derive(Clone, Copy)]
struct Plan {
    /// The list of nodes that holds the call's nodes, and their place in
    /// it: the body's first, the copy back's first, one past the last.
    list: Range,
    at_body: usize,
    at_tail: usize,
    at_end: usize,
    /// The first of its parameters' new locals (`param` of each
    /// [`CallParam::Value`], in order), its `return_tmp` and
    /// `<name>_retval` (of a function with a value).
    params: u32,
    ret: u32,
    retval: u32,
    /// The caller reads the call's value.
    read: bool,
    /// A mediump or lowp float result (lower_precision.cpp:545-580,
    /// :1314-1333): the call's result goes to this 32-bit `lowerp`, and
    /// `<name>_retval`, a 16-bit temporary, is `f2fmp` of it after the
    /// call (u32::MAX: none).
    lowerp: u32,
    /// `return t` of the callee's 16-bit local `t` (:1173-1199): the
    /// 32-bit `lowerp` it is returned through (u32::MAX: none).
    ret_low: u32,
    /// The returns store `ret` themselves (the front end's result slot,
    /// [`UserCall::slot`]): no store of the value at the body's end.
    slot: bool,
    /// `return b(...)` of a built-in's call `b`: the built-in's
    /// `<b>_retval`, which the return reads ([`bare_retval`]; u32::MAX:
    /// none).
    bare: u32,
}

/// An `out` or `inout` argument that is a 16-bit local, which a 32-bit
/// parameter reads and writes through a 32-bit `lowerp`
/// (lower_precision.cpp:1283-1312): copied to it before the call, the
/// parameter copied back to it, and the local `f2fmp` of it after.
#[derive(Clone, Copy)]
struct Out {
    call: u32,
    slot: LocalId,
    target: LocalId,
    lowerp: u32,
    inout: bool,
    /// The copy back's store, made to `lowerp`.
    store: u32,
}

/// The module `m` with Mesa's variables for its calls (the module doc),
/// or None for a module without a call. The values are numbered again in
/// the order of the nodes, every table carried; the calls' bodies and the
/// locals' roles are in the [`Calls`].
pub(super) fn expand<'a>(m: &Module<'a>, arena: &Arena<'a>) -> Result<Option<(Module<'a>, Calls<'a>)>, PassError> {
    if m.user_calls.is_empty() {
        return Ok(None);
    }
    let n = m.instrs.len();
    if m.origin.len() != n || m.splat.len() != n || m.prec.len() != n || m.lanes.len() != n {
        return Err(shape("a call in a module without its tables"));
    }
    if !m.knows_its_locals() {
        return Err(shape(super::call::UNKNOWN_LOCALS));
    }
    let calls = m.user_calls;
    for c in calls {
        if let Some(r) = c.refused {
            return Err(shape(r));
        }
        /* a parameter is never lowered (lower_precision.cpp:1018-1030) */
        let param16 = c.params.iter().any(|p| match *p {
            CallParam::Slot { local, .. } | CallParam::Matrix { first: local, .. } => {
                m.local_prec_of(local) == Prec::Medium
            }
            CallParam::Value { .. } | CallParam::Sampler | CallParam::Run { .. } => false,
        });
        if param16 {
            return Err(shape("a call with a 16-bit parameter's local (not a shape lower_precision makes)"));
        }
        /* a body of no instruction (`return a.yzwx`, the swizzle on the
         * call's value) is built: the parameter's store, its read through
         * the swizzle into `return_tmp`, the caller's read of
         * `<name>_retval` ([`Emit::call_value`]) */
        if c.body > c.tail {
            return Err(shape("a function whose body the IR ends before it starts"));
        }
    }
    /* every instruction in one node, once */
    let (facts, plan_facts) = &Facts::new(m, arena)?;
    check_values(m, facts, arena)?;
    /* the new locals: each value parameter's `param`, each function's
     * `return_tmp` and `<name>_retval` */
    let mut locals = AVec::new();
    locals.extend_from_slice(arena, m.locals).map_err(oom)?;
    let mut roles = AVec::new();
    for _ in 0..m.locals.len() {
        roles.push(arena, Role::None).map_err(oom)?;
    }
    let plans = arena.alloc_filled(calls.len(), None::<Plan>).map_err(oom)?;
    let moved = arena.alloc_filled(n, false).map_err(oom)?;
    let mut outs: AVec<'a, Out> = AVec::new();
    /* the 16-bit arrays passed through a `lowerp` (local_arrays.rs) */
    let mut lows: AVec<'a, super::local_arrays::LowRun<'a>> = AVec::new();
    let mut aggregates = AVec::new();
    aggregates.extend_from_slice(arena, m.aggregates).map_err(oom)?;
    let mut medium: AVec<'a, u32> = AVec::new();
    /* each `param`'s precision qualifier (glsl_to_nir keeps the
     * parameter's, glsl_to_nir.cpp:1807-1835) */
    let mut words: AVec<'a, (u32, crate::shaderc::online::ir::GlslPrecision)> = AVec::new();
    let half = |l: LocalId| m.local_prec_of(l) == Prec::Medium && m.locals[l.0 as usize].ty.scalar == ScalarType::F32;
    for (k, c) in calls.iter().enumerate() {
        let (list, at_body, at_tail, at_end) = place(m, facts, plan_facts, calls, c)?;
        let params = locals.len() as u32;
        for p in c.params {
            match *p {
                CallParam::Value { ty, word, .. } => {
                    words.push(arena, (locals.len() as u32, word)).map_err(oom)?;
                    push_local(arena, &mut locals, &mut roles, "param", ty, Role::Param)?;
                }
                CallParam::Slot { local, out, inout, word } => {
                    let l = local.0 as usize;
                    words.push(arena, (local.0, word)).map_err(oom)?;
                    let d = locals.as_slice()[l];
                    if d.array_len != 1 {
                        return Err(shape(
                            "a parameter of several slots (an out matrix, an array of structures or of matrices)",
                        ));
                    }
                    /* a fresh name: two calls' locals of one parameter are
                     * two variables (glsl.rs `same_run`) */
                    locals.as_mut_slice()[l].name = arena.alloc_str("param").map_err(oom)?;
                    roles.as_mut_slice()[l] = Role::Param;
                    if !out || inout {
                        /* the argument's store, made with the others */
                        let s = arg_store(m, c, list, at_body, local)?;
                        moved[s as usize] = true;
                    }
                }
                /* a structure or an array: the run is one variable, its
                 * copy in made with the other parameters' stores
                 * (local_arrays.rs) */
                CallParam::Run { first, slots, out, inout, word } => {
                    super::local_arrays::check(m, first, slots)?;
                    words.push(arena, (first.0, word)).map_err(oom)?;
                    let name = arena.alloc_str("param").map_err(oom)?;
                    for l in first.0 as usize..first.0 as usize + usize::from(slots) {
                        locals.as_mut_slice()[l].name = name;
                        roles.as_mut_slice()[l] = Role::Param;
                    }
                    let copy_in: &[(u32, u32)] = if !out || inout {
                        super::local_arrays::copy_in(m, arena, c, list, at_body, first, slots)?
                    } else {
                        &[]
                    };
                    for &(v, _) in super::local_arrays::copy_values(m, arena, c, copy_in)?.as_slice() {
                        moved[v as usize] = true;
                    }
                    for &(_, store) in copy_in {
                        moved[store as usize] = true;
                    }
                    let back: &[(u32, u32)] =
                        if out { super::local_arrays::copy_back(m, arena, c, first, slots)? } else { &[] };
                    /* a 16-bit array argument: its `lowerp`, made after
                     * the parameters' own variables */
                    if let Some(target) = super::local_arrays::low_argument(m, first, copy_in, back)? {
                        lows.push(
                            arena,
                            super::local_arrays::LowRun { call: k as u32, first, slots, target, lowerp: 0, back },
                        )
                        .map_err(oom)?;
                    }
                }
                /* an `in` matrix: the columns are one variable, its
                 * copy in (an assignment to the whole matrix, locals.rs)
                 * made with the other parameters' stores */
                CallParam::Matrix { first, cols, word } => {
                    /* an argument not built is refused here, before the
                     * module is made again */
                    let s0 = arg_store(m, c, list, at_body, first)?;
                    super::matrix_params::check_argument(m, s0 as usize)?;
                    words.push(arena, (first.0, word)).map_err(oom)?;
                    let name = arena.alloc_str("param").map_err(oom)?;
                    for j in 0..u32::from(cols) {
                        let l = (first.0 + j) as usize;
                        locals.as_mut_slice()[l].name = name;
                        roles.as_mut_slice()[l] = Role::Param;
                        let s = arg_store(m, c, list, at_body, LocalId(first.0 + j))?;
                        moved[s as usize] = true;
                    }
                }
                /* a parameter that holds a sampler (a sampler, or a
                 * structure or array of structures with one): glsl_to_nir
                 * makes no `param` of it, the call's parameter is the
                 * argument's deref, `deref_var` of the uniform
                 * (glsl_to_nir.cpp:1828-1832), and nir_inline_functions
                 * puts that deref where the body reads the parameter, before
                 * nir_lower_samplers. The front end binds the parameter to
                 * the uniform by name (lower.rs `Run::Uniform`): the body's
                 * reads of it are the uniform's own (a look-up's sampler, a
                 * member's load), as in a body that names the uniform, so
                 * nothing is made here */
                CallParam::Sampler => {}
            }
        }
        /* a mediump or lowp float result: `<name>_retval` is mediump
         * (find_lowerable_rvalues_visitor::visit_leave(ir_call)), lowered
         * (lower_variables_visitor::visit(ir_variable)) */
        let low = c.ret.is_some() && c.ret_prec == Prec::Medium && c.ret_ty.scalar == ScalarType::F32;
        /* a call made in a branch (a `?:` or a short circuit of a call,
         * an `if` with its side effects, lower.rs) is the same `lowerp`
         * and `<name>_retval` in that branch (glsl_ir.rs
         * `stored_in_two_lists` keeps the branch's slot its own) */
        /* the front end's result slot is the call's `return_tmp`; its
         * read at the body's end is no instruction of Mesa's (the call
         * reads it at its end) */
        /* a structure's value: two variables of the call's own, the
         * front end's copies whole ones (aggregates.rs) */
        if let Some(r) = c.ret_run {
            for (first, name, role) in [(r.tmp, "return_tmp", Role::Return), (r.retval, "retval", Role::Retval)] {
                super::local_arrays::check(m, first, u16::from(r.slots))?;
                let name = arena.alloc_str(name).map_err(oom)?;
                for l in first.0 as usize..first.0 as usize + usize::from(r.slots) {
                    locals.as_mut_slice()[l].name = name;
                    roles.as_mut_slice()[l] = role;
                }
            }
        }
        if let (Some(l), Some(v)) = (c.slot, c.ret) {
            let d = locals.as_slice()[l.0 as usize];
            if d.ty.comps != c.ret_ty.comps || !matches!(m.def(v.val), Some(&Op::LoadLocal { local, .. }) if local == l)
            {
                return Err(shape("a function's result slot of another shape than its value"));
            }
            locals.as_mut_slice()[l.0 as usize].name = arena.alloc_str("return_tmp").map_err(oom)?;
            roles.as_mut_slice()[l.0 as usize] = Role::Return;
            moved[v.val.0 as usize] = true;
        }
        let read = c.ret.is_some_and(|v| plan_facts.read_after(facts, c, v.val));
        let (ret, retval, lowerp) = match c.ret {
            Some(_) => {
                let r = match c.slot {
                    Some(l) => l.0,
                    None => {
                        let r = locals.len() as u32;
                        push_local(arena, &mut locals, &mut roles, "return_tmp", c.ret_ty, Role::Return)?;
                        r
                    }
                };
                if low && !read {
                    /* a call whose value nothing reads (`foo(x);`): its
                     * `<name>_retval = f2fmp(lowerp)` is an assignment to a
                     * variable nothing reads, which do_dead_code removes
                     * with the declaration (opt_dead_code.cpp:46-120); the
                     * call still writes `lowerp` */
                    let l = locals.len() as u32;
                    push_local(arena, &mut locals, &mut roles, "lowerp", c.ret_ty, Role::Retval)?;
                    (r, u32::MAX, l)
                } else if low {
                    /* the call writes `lowerp`; `<name>_retval` is GLSL's
                     * temporary of an assignment, grafted as any */
                    let l = locals.len() as u32;
                    push_local(arena, &mut locals, &mut roles, "lowerp", c.ret_ty, Role::Retval)?;
                    push_local(arena, &mut locals, &mut roles, "retval", c.ret_ty, Role::None)?;
                    medium.push(arena, l + 1).map_err(oom)?;
                    (r, l + 1, l)
                } else {
                    let l = locals.len() as u32;
                    push_local(arena, &mut locals, &mut roles, "retval", c.ret_ty, Role::Retval)?;
                    (r, l, u32::MAX)
                }
            }
            None => (u32::MAX, u32::MAX, u32::MAX),
        };
        /* `return t` of a 16-bit local: through a 32-bit `lowerp`, which
         * no graft takes (a bare return value is no graft's place) */
        let ret_low = match c.ret.filter(|_| c.slot.is_none()).and_then(|v| Some((v, m.def(v.val)?))) {
            Some((v, _)) if returned_call(m, facts, c, v).is_some() => {
                if returned_call(m, facts, c, v) == Some(true) {
                    let l = locals.len() as u32;
                    push_local(arena, &mut locals, &mut roles, "lowerp", c.ret_ty, Role::None)?;
                    l
                } else {
                    u32::MAX
                }
            }
            Some((v, &Op::LoadLocal { local, index: None, comps }))
                if half(local)
                    && comps == c.ret_ty.comps
                    && (0..usize::from(comps)).all(|i| usize::from(v.swizzle[i]) == i) =>
            {
                let l = locals.len() as u32;
                push_local(arena, &mut locals, &mut roles, "lowerp", c.ret_ty, Role::None)?;
                l
            }
            /* a 16-bit `vec_ctor` returned whole, the same ([`half_ctor`]) */
            Some((v, _)) if half_ctor(m, v, c.ret_ty) || bare_half(m, facts, c, v) => {
                let l = locals.len() as u32;
                push_local(arena, &mut locals, &mut roles, "lowerp", c.ret_ty, Role::None)?;
                l
            }
            _ => u32::MAX,
        };
        let bare = match c.ret.filter(|_| c.slot.is_none()) {
            Some(v) if bare_retval(m, facts, c, v) => {
                let l = locals.len() as u32;
                push_local(arena, &mut locals, &mut roles, "retval", c.ret_ty, Role::None)?;
                /* of a mediump value a mediump temporary, 16-bit */
                if bare_half(m, facts, c, v) {
                    medium.push(arena, l).map_err(oom)?;
                }
                l
            }
            _ => u32::MAX,
        };
        /* the `lowerp` of each 16-bit array argument, a variable of the
         * parameter's type */
        for r in lows.as_mut_slice().iter_mut().filter(|r| r.call == k as u32) {
            r.lowerp = locals.len() as u32;
            let name = arena.alloc_str("lowerp").map_err(oom)?;
            for l in r.first.0 as usize..r.first.0 as usize + usize::from(r.slots) {
                let d = locals.as_slice()[l];
                locals.push(arena, VarDecl { name, ..d }).map_err(oom)?;
                roles.push(arena, Role::Retval).map_err(oom)?;
            }
            let ty = m.aggregates.iter().find_map(|x| match *x {
                crate::shaderc::online::ir::Aggregate::Decl { first: f, ty } if f == r.first => Some(ty),
                _ => None,
            });
            let ty = ty.ok_or(shape("a structure or array parameter of no recorded type"))?;
            aggregates
                .push(arena, crate::shaderc::online::ir::Aggregate::Decl { first: LocalId(r.lowerp), ty })
                .map_err(oom)?;
        }
        /* the `out` and `inout` arguments of 16-bit locals */
        for p in c.params {
            let CallParam::Slot { local: slot, out: true, inout, .. } = *p else { continue };
            let back = (c.tail..c.end).find_map(|i| match m.instrs[i as usize] {
                Op::StoreLocal { local, src, index: None, .. }
                    if matches!(m.def(src.val), Some(&Op::LoadLocal { local: x, .. }) if x == slot) =>
                {
                    Some((i, local))
                }
                _ => None,
            });
            let Some((store, target)) = back else { continue };
            if !half(target) {
                continue;
            }
            let lowerp = locals.len() as u32;
            let ty = m.locals[slot.0 as usize].ty;
            push_local(arena, &mut locals, &mut roles, "lowerp", ty, Role::Retval)?;
            outs.push(arena, Out { call: k as u32, slot, target, lowerp, inout, store }).map_err(oom)?;
        }
        plans[k] = Some(Plan {
            list,
            at_body,
            at_tail,
            at_end,
            params,
            ret,
            retval,
            read,
            lowerp,
            ret_low,
            slot: c.slot.is_some(),
            bare,
        });
    }
    /* each call's copy of the callee's variables a name of its own, one
     * for each run of slots (glsl.rs `same_run`) */
    // SAFETY: the plans are made, and nothing else asks for these.
    unsafe {
        arena.give_back(plan_facts.readers);
        arena.give_back(plan_facts.count);
        arena.give_back(plan_facts.span);
    }
    let owner = declaring_calls(m, arena)?;
    let mut last = (NO_CALL, "", "");
    for (l, &k) in owner.iter().enumerate() {
        if k == NO_CALL {
            continue;
        }
        let d = locals.as_slice()[l];
        if d.name.is_empty() || roles.as_slice()[l] != Role::None {
            continue;
        }
        let name =
            if last.0 == k && core::ptr::eq(last.1, d.name) { last.2 } else { arena.alloc_str(d.name).map_err(oom)? };
        last = (k, d.name, name);
        locals.as_mut_slice()[l].name = name;
    }
    // SAFETY: read by the loop above alone.
    unsafe { arena.give_back(owner) };
    /* the variables the calls copy `out` parameters back to (a 16-bit
     * one is an assignment's, of its `lowerp`) */
    for c in calls {
        for i in c.tail..c.end {
            let Op::StoreLocal { local, src, .. } = m.instrs[i as usize] else { continue };
            if outs.as_slice().iter().any(|o| o.store == i)
                || lows.as_slice().iter().any(|r| r.back.iter().any(|b| b.1 == i))
            {
                continue;
            }
            let back = matches!(m.instrs.get(src.val.0 as usize), Some(&Op::LoadLocal { local: p, .. })
                if c.params.iter().any(|q| matches!(*q, CallParam::Slot { local: s, .. } if s == p))
                    || super::local_arrays::copies_back(c, p));
            if back && roles.as_slice()[local.0 as usize] == Role::None {
                roles.as_mut_slice()[local.0 as usize] = Role::OutArg;
            }
        }
    }
    /* the returns' `vec_ctor`s, constructors' temporaries (no name); one
     * of a mediump value a mediump temporary, 16-bit
     * (find_lowerable_rvalues_visitor::visit_leave(ir_assignment),
     * lower_variables_visitor::visit(ir_variable)) */
    let first = locals.len() as u32;
    for c in calls {
        let mut add = |v: Src| -> Result<(), PassError> {
            if needs_ctor(m, v, c.ret_ty.comps) {
                if half_ctor(m, v, c.ret_ty) {
                    medium.push(arena, locals.len() as u32).map_err(oom)?;
                }
                locals.push(arena, VarDecl { name: "", ty: c.ret_ty, array_len: 1 }).map_err(oom)?;
                roles.push(arena, Role::None).map_err(oom)?;
            }
            Ok(())
        };
        match (c.slot, c.ret) {
            (None, Some(v)) => add(v)?,
            (Some(l), _) => {
                for i in c.body..c.tail {
                    if let Op::StoreLocal { local, src, index: None, .. } = m.instrs[i as usize] {
                        if local == l {
                            add(src)?;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let ctors = (first, locals.len() as u32);
    /* each store of the result slot: the `<b>_retval` of a built-in's
     * value ([`bare_retval`]), and the `lowerp` of a 16-bit local read
     * whole (lower_precision.cpp:1173-1199), that `<b>_retval` and a
     * 16-bit `vec_ctor` among them */
    let first = locals.len() as u32;
    for c in calls {
        let Some(l) = c.slot else { continue };
        for i in c.body..c.tail {
            let Op::StoreLocal { local, src, index: None, .. } = m.instrs[i as usize] else { continue };
            if local != l {
                continue;
            }
            if bare_retval(m, facts, c, src) {
                if bare_half(m, facts, c, src) {
                    medium.push(arena, locals.len() as u32).map_err(oom)?;
                }
                push_local(arena, &mut locals, &mut roles, "retval", c.ret_ty, Role::None)?;
            }
            if low_return(m, facts, c, src) {
                push_local(arena, &mut locals, &mut roles, "lowerp", c.ret_ty, Role::None)?;
            }
        }
    }
    let lowps = (first, locals.len() as u32);
    let roles: &'a [Role] = roles.into_slice();
    let locals: &'a [VarDecl<'a>] = locals.into_slice();
    let mut local_prec = AVec::new();
    let mut local_word = AVec::new();
    let mut local_init = AVec::new();
    for l in 0..locals.len() {
        let old = l < m.locals.len();
        /* a call's own variable is declared with no initializer */
        local_init.push(arena, old && m.local_init_of(LocalId(l as u32)) == Some(true)).map_err(oom)?;
        /* glsl_to_nir's `return_tmp` is of the function's 32-bit type,
         * the front end's result slot of the shader's class */
        let p = if old && roles[l] != Role::Return { m.local_prec_of(LocalId(l as u32)) } else { Prec::High };
        local_prec.push(arena, p).map_err(oom)?;
        let word = if old { m.local_word_of(LocalId(l as u32)) } else { None };
        local_word.push(arena, word.unwrap_or(crate::shaderc::online::ir::GlslPrecision::None)).map_err(oom)?;
    }
    /* the first of a local named twice */
    for &(l, word) in words.as_slice().iter().rev() {
        local_word.as_mut_slice()[l as usize] = word;
    }
    /* a lowered `<name>_retval`: a mediump temporary, 16-bit */
    for &l in medium.as_slice() {
        local_prec.as_mut_slice()[l as usize] = Prec::Medium;
        local_word.as_mut_slice()[l as usize] = crate::shaderc::online::ir::GlslPrecision::Medium;
    }
    /* every parameter's read, in the front end's order */
    let mut reads = AVec::new();
    for (k, c) in calls.iter().enumerate() {
        for r in c.reads {
            reads.push(arena, (k as u32, *r)).map_err(oom)?;
        }
    }
    reads.as_mut_slice().sort_unstable_by_key(|r: &(u32, CallRead)| r.1.seq);
    let mut by_list = AVec::new();
    for (k, p) in plans.iter().enumerate() {
        if let Some(p) = p {
            by_list.push(arena, (p.list.first, k as u32)).map_err(oom)?;
        }
    }
    by_list.as_mut_slice().sort_unstable();
    let mut e = Emit {
        m,
        facts,
        by_list: by_list.as_slice(),
        arena,
        calls,
        plans,
        moved,
        outs: outs.as_slice(),
        lows: lows.as_slice(),
        roles,
        map: arena.alloc_filled(n, u32::MAX).map_err(oom)?,
        instrs: AVec::new(),
        comps: AVec::new(),
        lanes: AVec::new(),
        prec: AVec::new(),
        origin: AVec::new(),
        splat: AVec::new(),
        nodes: AVec::new(),
        open: AVec::new(),
        closed: arena.alloc_filled(calls.len(), u32::MAX).map_err(oom)?,
        bodies: arena.alloc_filled(calls.len(), Body { body: 0, tail: 0, start: 0, end: 0 }).map_err(oom)?,
        reads: reads.as_slice(),
        next_read: 0,
        ready: AVec::new(),
        group: AVec::new(),
        group_end: u32::MAX,
        args: arena.alloc_copy(m.origin_args).map_err(oom)?,
        args_set: arena.alloc_filled(m.origin_args.len(), false).map_err(oom)?,
        ctors,
        lowps,
        shared: None,
        product: None,
    };
    let body = e.list(m.body, 0)?;
    if e.map.contains(&u32::MAX) {
        return Err(shape("a call in a module whose instructions are not each in one node"));
    }
    if e.next_read != e.reads.len() {
        return Err(shape("a parameter's read the walk does not reach"));
    }
    /* a read no operation takes: the front end folded a constant argument
     * through the parameter (`b.w` of `vec4(0.0, 0.0, 0.0, 1.0)` a divisor
     * it takes the reciprocal of), or an expression with no effect; but
     * an `int` index of an array of one, whose `load_deref` stays unread
     * ([`Emit::dropped_index`]) */
    if e.ready.as_slice().iter().any(|r| r.2 != u32::MAX && !e.dropped_index(r.0, r.1)) {
        return Err(shape(
            "a parameter's read no operation takes (the front end folded a constant argument into its reader, or \
             GLSL drops the expression; Mesa reads the parameter's variable)",
        ));
    }
    /* the arguments the origin table names, at their new values */
    for (k, a) in e.args.iter_mut().enumerate() {
        if !e.args_set[k] {
            a.val = ValueId(e.map[a.val.0 as usize]);
        }
    }
    /* a structure or array parameter's copies are copies of a whole
     * variable (local_arrays.rs) */
    for (k, c) in calls.iter().enumerate() {
        let Some(p) = plans[k] else { continue };
        for q in c.params {
            let CallParam::Run { first, slots, out, inout, .. } = *q else { continue };
            let copy_in = if !out || inout {
                super::local_arrays::copy_in(m, arena, c, p.list, p.at_body, first, slots)?
            } else {
                &[]
            };
            let copy_back = if out { super::local_arrays::copy_back(m, arena, c, first, slots)? } else { &[] };
            for pairs in [copy_in, copy_back] {
                for (j, &(_, store)) in pairs.iter().enumerate() {
                    let slot = u8::try_from(j).map_err(|_| shape("a parameter of more than 255 slots"))?;
                    let x = e.map[store as usize] as usize;
                    e.origin.as_mut_slice()[x] =
                        Origin::Whole { slot, rhs: crate::shaderc::online::ir::MatRhs::Variable, konst: false };
                }
            }
        }
    }
    /* a matrix argument `u[0]` of a uniform array of one is the
     * variable's copy (matrix_params.rs `array_of_one`) */
    for (k, c) in calls.iter().enumerate() {
        let Some(p) = plans[k] else { continue };
        for q in c.params {
            let CallParam::Matrix { first, cols, .. } = *q else { continue };
            let s0 = arg_store(m, c, p.list, p.at_body, first)?;
            if !matches!(
                m.origin_of(ValueId(s0)),
                Some(Origin::Column { rhs: crate::shaderc::online::ir::MatRhs::Expression, .. })
            ) || !super::matrix_params::array_of_one(m, s0 as usize, cols)
            {
                continue;
            }
            for j in 0..u32::from(cols) {
                let s = arg_store(m, c, p.list, p.at_body, LocalId(first.0 + j))?;
                if let Some(Origin::Column { rhs, .. }) = e.origin.as_mut_slice().get_mut(e.map[s as usize] as usize) {
                    *rhs = crate::shaderc::online::ir::MatRhs::Variable;
                }
            }
        }
    }
    /* a function that returns its parameter through a swizzle (a body of
     * no instruction, `return a.yzwx`): the call's value is the
     * argument's under that swizzle, and the front end records a caller's
     * swizzle of the call (`f(v).xyz`) as a swizzle of a swizzle of the
     * argument (lower.rs `mark_chain`). GLSL reads `<name>_retval` there,
     * no swizzle of a swizzle: the argument's read keeps its other form */
    for c in calls {
        let Some(r) = c.ret else { continue };
        let comps = usize::from(c.ret_ty.comps.clamp(1, 4));
        let swizzled = r.swizzle[..comps].iter().enumerate().any(|(i, &l)| usize::from(l) != i);
        let empty = c.body >= c.tail && !(c.body..c.tail).contains(&r.val.0);
        if !empty || !swizzled {
            continue;
        }
        let x = e.map[r.val.0 as usize] as usize;
        if let Some(sp) = e.splat.as_mut_slice().get_mut(x) {
            *sp = sp.chain_form();
        }
    }
    /* the argument of a body of no instruction read whole by the
     * parameter's store, its value recorded with the body's and the
     * callers' reads: a one-lane value read into several lanes is a
     * constructor's (`f(vec4(s))`, ES has no swizzle of a scalar), a read
     * of distinct lanes no form. A value read elsewhere keeps its record. */
    let mut readers = AVec::new();
    for _ in 0..e.instrs.len() {
        readers.push(arena, 0u16).map_err(oom)?;
    }
    for op in e.instrs.as_slice() {
        op.for_each_src(|s| {
            if let Some(r) = readers.as_mut_slice().get_mut(s.val.0 as usize) {
                *r = r.saturating_add(1);
            }
        });
    }
    for c in calls.iter().filter(|c| c.body >= c.tail) {
        for p in c.params {
            let CallParam::Value { src, ty, .. } = *p else { continue };
            if is_constant(m, src.val) || m.comps_of(src.val) == 0 {
                continue;
            }
            let x = e.map[src.val.0 as usize] as usize;
            if readers.as_slice().get(x) != Some(&1) || facts.marked(src.val, Facts::COND) {
                continue;
            }
            let lanes = &src.swizzle[..usize::from(ty.comps.clamp(1, 4))];
            let form = if m.comps_of(src.val) == 1 && lanes.len() > 1 {
                Splat::Ctor
            } else if lanes.iter().enumerate().all(|(i, l)| !lanes[..i].contains(l)) {
                Splat::None
            } else {
                continue;
            };
            if let Some(sp) = e.splat.as_mut_slice().get_mut(x) {
                *sp = form;
            }
        }
    }
    /* the lists that name values, in the new numbers */
    let moved = |list: &[ValueId]| -> Result<&'a mut [ValueId], PassError> {
        let list = arena.alloc_copy(list).map_err(oom)?;
        for v in list.iter_mut() {
            v.0 = e.map[v.0 as usize];
        }
        Ok(list)
    };
    let returns = moved(m.returns)?;
    let degrees = moved(m.degrees)?;
    degrees.sort_unstable_by_key(|v| v.0);
    let Emit { instrs, comps, lanes, prec, origin, splat, nodes, bodies, args, .. } = e;
    let module = Module {
        instrs: instrs.into_slice(),
        comps: comps.into_slice(),
        lanes: lanes.into_slice(),
        prec: prec.into_slice(),
        origin: origin.into_slice(),
        splat: splat.into_slice(),
        origin_args: args,
        nodes: nodes.into_slice(),
        body,
        locals,
        local_prec: local_prec.into_slice(),
        local_word: local_word.into_slice(),
        local_init: local_init.into_slice(),
        aggregates: aggregates.into_slice(),
        user_calls: &[],
        returns,
        degrees,
        ..*m
    };
    Ok(Some((module, Calls { bodies, roles })))
}

/// A new local of one slot.
fn push_local<'a>(
    arena: &Arena<'a>,
    locals: &mut AVec<'a, VarDecl<'a>>,
    roles: &mut AVec<'a, Role>,
    name: &str,
    ty: IrType,
    role: Role,
) -> Result<(), PassError> {
    /* a name of its own (glsl.rs `same_run`; a local of no name is a
     * constructor's temporary, glsl_const.rs) */
    let name = arena.alloc_str(name).map_err(oom)?;
    locals.push(arena, VarDecl { name, ty, array_len: 1 }).map_err(oom)?;
    roles.push(arena, role).map_err(oom)
}

/// The values the record names, checked: a value parameter's argument is
/// made by its call's arguments, or is a parameter of a call whose body
/// holds this call (`g(x)` in `f`'s body), and is no other parameter of
/// its call; a call's value is made by its body, or is its own
/// parameter's, and is no other call's.
fn check_values(m: &Module<'_>, facts: &Facts<'_>, arena: &Arena<'_>) -> Result<(), PassError> {
    let calls = m.user_calls;
    /* for each value, the call whose argument made it, plus one (0: none) */
    let owner = arena.alloc_filled(m.instrs.len(), 0u32).map_err(oom)?;
    for (k, c) in calls.iter().enumerate() {
        for (j, p) in c.params.iter().enumerate() {
            let CallParam::Value { src, .. } = *p else { continue };
            let v = src.val.0;
            let own = (c.start..c.body).contains(&v);
            let outer = || {
                calls.iter().any(|o| {
                    o.body <= c.start
                        && c.end <= o.tail
                        && o.params.iter().any(|q| matches!(*q, CallParam::Value { src: s, .. } if s.val == src.val))
                })
            };
            if !own && !outer() {
                return Err(shape("a call's argument the IR shares with a value made before the call"));
            }
            let twice =
                c.params[j + 1..].iter().any(|q| matches!(*q, CallParam::Value { src: s, .. } if s.val == src.val));
            if twice {
                return Err(shape("a call whose two parameters the IR reads as one value"));
            }
            if own {
                owner[v as usize] = k as u32 + 1;
            }
        }
        if let Some(r) = c.ret {
            let v = r.val.0;
            let made = (c.body..c.tail).contains(&v);
            let param = owner.get(v as usize) == Some(&(k as u32 + 1));
            if !made && !param {
                return Err(shape("a function whose value the IR has from outside its body"));
            }
            /* a call of an empty body nested as another's argument
             * (`f(f(x))`): the inner call's value is the outer's argument,
             * read before the outer call ends ([`Emit::call_value`]) */
            let nested = |o: &UserCall<'_>, i: &UserCall<'_>| {
                o.start <= i.start
                    && i.end <= o.body
                    && o.params.iter().any(|q| matches!(*q, CallParam::Value { src: s, .. } if s.val == r.val))
            };
            /* `return g(x)`: the inner call's value is what the outer one
             * returns, read before the outer call ends */
            let returned = |o: &UserCall<'_>, i: &UserCall<'_>| o.body <= i.start && i.end <= o.tail;
            let shared = facts
                .calls_of(r.val)
                .filter(|&o| o != k)
                .map(|o| &calls[o])
                .any(|x| ![nested(x, c), nested(c, x), returned(x, c), returned(c, x)].contains(&true));
            if shared {
                return Err(shape("two calls whose values the IR has as one"));
            }
        }
    }
    // SAFETY: nothing refers to it after this.
    unsafe { arena.give_back(owner) };
    Ok(())
}

/// `v` is a constant of the IR (a float, an int or a bool one).
fn is_constant(m: &Module<'_>, v: ValueId) -> bool {
    matches!(m.def(v), Some(Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_)))
}

/// The front end's zeros of result slots ([`Origin::NoReturn`]): GLSL has
/// no assignment there, so the store is [`Chain::Dead`] and its constant
/// loses the read; `return_tmp` is undefined on a path without a `return`.
pub(super) fn unreturned(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) {
    for i in 0..m.instrs.len() {
        let Op::StoreLocal { src, .. } = m.instrs[i] else { continue };
        if m.origin_of(ValueId(i as u32)) != Some(Origin::NoReturn) {
            continue;
        }
        chain[i] = Chain::Dead;
        if let Some(u) = uses.get_mut(src.val.0 as usize) {
            *u = u.saturating_sub(1);
        }
    }
}

/// The place of the call `c`'s nodes: the list that holds them and, in
/// it, the first node of the body, of the copy back and one past the last.
fn place(
    m: &Module<'_>,
    facts: &Facts<'_>,
    plan: &PlanFacts<'_>,
    calls: &[UserCall<'_>],
    c: &UserCall<'_>,
) -> Result<(Range, usize, usize, usize), PassError> {
    let mut list = m.body;
    for _ in 0..64 {
        let nodes = m.nodes_of(list);
        let hit = hits(m, plan, list, c.start, c.end);
        let Some((k0, k1)) = hit.range else {
            return Err(shape("a call the IR has no instruction of"));
        };
        /* the whole call inside one if or loop: its list */
        if k0 == k1 {
            let (lo, hi) = plan.span[list.first as usize + k0];
            /* the call's values may be all an `if` or loop of the
             * caller holds, beside a jump of the caller's */
            let inside = !(c.start <= lo && hi < c.end) || callers(m, plan, calls, c, list.first as usize + k0);
            match nodes[k0] {
                Node::If { then_, else_, .. } if inside => {
                    let t = hits(m, plan, then_, c.start, c.end).range.is_some();
                    let e = hits(m, plan, else_, c.start, c.end).range.is_some();
                    list = match (t, e) {
                        (true, false) => then_,
                        (false, true) => else_,
                        _ => return Err(shape("a call the IR spreads over two branches")),
                    };
                    continue;
                }
                Node::Loop { body, .. } if inside => {
                    list = body;
                    continue;
                }
                _ => {}
            }
        }
        /* the nodes between hold the call's instructions alone, all of
         * them, the arguments, the body and the copy back in order */
        let mut count = 0;
        let mut at_body = None;
        let mut at_tail = None;
        let mut last = 0;
        for (k, node) in nodes.iter().enumerate().take(k1 + 1).skip(k0) {
            let (lo, hi) = plan.span[list.first as usize + k];
            if lo > hi {
                continue;
            }
            /* a result slot's zero: before the body, of later values */
            let zero = facts.unreturned_zero(node);
            if lo < c.start || hi >= c.end || (lo < last && !zero) {
                return Err(shape("a call whose instructions the IR mixes with others"));
            }
            for (bound, at) in [(c.body, &mut at_body), (c.tail, &mut at_tail)] {
                if lo >= bound && at.is_none() {
                    *at = Some(k);
                } else if lo < bound && hi >= bound {
                    return Err(shape("a call whose arguments, body and copy back the IR mixes"));
                }
            }
            if !zero {
                last = hi;
            }
            count += plan.count[list.first as usize + k];
        }
        if count != c.end - c.start {
            return Err(shape("a call whose instructions the IR spreads over several lists"));
        }
        let at_end = k1 + 1;
        return Ok((list, at_body.unwrap_or(at_end), at_tail.unwrap_or(at_end), at_end));
    }
    Err(shape("control flow nested deeper than 64"))
}

/// Whether the `if` or loop `node` ([`Module::nodes`]), which holds values of the call `c`
/// alone, is the caller's and not the body's: it holds the start of a body
/// that keeps its returns ([`Origin::BodyEdge`], which stands in the
/// body's own list); of a body that keeps none, it holds a jump that
/// leaves it, which is then not the body's (cf.rs `callers` is this of
/// the control flow's items).
fn callers(m: &Module<'_>, plan: &PlanFacts<'_>, calls: &[UserCall<'_>], c: &UserCall<'_>, node: usize) -> bool {
    /* a body that starts with a nested call shares its start, and the
     * edge there is the nested body's, which opens after it */
    let inner = calls.iter().any(|k| k.body == c.body && k.body < k.tail && k.seq[0] > c.seq[0]);
    if c.body < c.tail && m.origin_of(ValueId(c.body)) == Some(Origin::BodyEdge) && !inner {
        has_in(m, plan, node, c.body, c.body + 1)
    } else {
        jumps_out(m, calls, &m.nodes[node], false)
    }
}

/// Whether a list under `node` has a jump out of `node` that no nested
/// call's body holds (between that body's two edges): a `return`, or a
/// `break` or `continue` outside the loops under `node` (`in_loop`).
fn jumps_out(m: &Module<'_>, calls: &[UserCall<'_>], node: &Node, in_loop: bool) -> bool {
    let list = |r: Range, in_loop: bool| {
        let mut depth = 0u32;
        m.nodes_of(r).iter().any(|n| match *n {
            Node::Instr(i) if m.origin_of(ValueId(i.0)) == Some(Origin::BodyEdge) => {
                if calls.iter().any(|k| k.body == i.0 && k.body < k.tail) {
                    depth += 1;
                } else {
                    depth = depth.saturating_sub(1);
                }
                false
            }
            Node::Return => depth == 0,
            Node::Break | Node::Continue => depth == 0 && !in_loop,
            _ => depth == 0 && jumps_out(m, calls, n, in_loop),
        })
    };
    match *node {
        Node::If { then_, else_, .. } => list(then_, in_loop) || list(else_, in_loop),
        Node::Loop { body, .. } => list(body, true),
        _ => false,
    }
}

/// [`hits`]'s answer: the first and last node of a list that hold a value
/// of a range.
struct Hits {
    range: Option<(usize, usize)>,
}

fn hits(m: &Module<'_>, plan: &PlanFacts<'_>, list: Range, start: u32, end: u32) -> Hits {
    let mut range = None;
    for k in 0..m.nodes_of(list).len() {
        if has_in(m, plan, list.first as usize + k, start, end) {
            range = Some(match range {
                None => (k, k),
                Some((a, _)) => (a, k),
            });
        }
    }
    Hits { range }
}

/// Whether the node `node` ([`Module::nodes`]) holds a value of
/// `start..end`.
fn has_in(m: &Module<'_>, plan: &PlanFacts<'_>, node: usize, start: u32, end: u32) -> bool {
    let (lo, hi) = plan.span[node];
    if lo > hi || lo >= end || hi < start {
        return false;
    }
    /* its least or greatest value is one */
    if lo >= start || hi < end {
        return true;
    }
    let any = |r: Range| (0..m.nodes_of(r).len()).any(|k| has_in(m, plan, r.first as usize + k, start, end));
    match m.nodes[node] {
        Node::If { then_, else_, .. } => any(then_) || any(else_),
        Node::Loop { body, .. } => any(body),
        _ => false,
    }
}

/// The least and greatest value a node holds; (MAX, 0) for none.
fn span(m: &Module<'_>, node: &Node) -> (u32, u32) {
    let of = |r: Range| m.nodes_of(r).iter().map(|x| span(m, x)).fold((u32::MAX, 0), join);
    match *node {
        Node::Instr(i) => (i.0, i.0),
        Node::If { then_, else_, .. } => join(of(then_), of(else_)),
        Node::Loop { body, .. } => of(body),
        _ => (u32::MAX, 0),
    }
}

fn join(a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
    (a.0.min(b.0), a.1.max(b.1))
}

/// The store of an `in` or `inout` parameter's argument to its local: the
/// last store to it among the call's arguments, a node of the call's list.
fn arg_store(m: &Module<'_>, c: &UserCall<'_>, list: Range, at_body: usize, local: LocalId) -> Result<u32, PassError> {
    let nodes = m.nodes_of(list);
    nodes[..at_body]
        .iter()
        .rev()
        .find_map(|node| match *node {
            Node::Instr(i)
                if (c.start..c.body).contains(&i.0)
                    && matches!(m.instrs[i.0 as usize], Op::StoreLocal { local: l, index: None, .. } if l == local) =>
            {
                Some(i.0)
            }
            _ => None,
        })
        .ok_or(shape("a parameter whose argument's store the IR does not have at the call"))
}

/// The new module being made ([`expand`]).
struct Emit<'m, 'a> {
    m: &'m Module<'a>,
    facts: &'m Facts<'a>,
    /// The planned calls by the list that holds them ([`Plan::list`]): the
    /// list's first node and the call, in order.
    by_list: &'m [(u32, u32)],
    arena: &'m Arena<'a>,
    calls: &'a [UserCall<'a>],
    plans: &'m [Option<Plan>],
    /// The stores of parameters made with the others, not at their place.
    moved: &'m [bool],
    /// The `out` and `inout` arguments of 16-bit locals.
    outs: &'m [Out],
    /// The array arguments of 16-bit locals (local_arrays.rs).
    lows: &'m [super::local_arrays::LowRun<'a>],
    /// Each new local's role.
    roles: &'m [Role],
    /// Each old value's new one.
    map: &'m mut [u32],
    instrs: AVec<'a, Op>,
    comps: AVec<'a, u8>,
    lanes: AVec<'a, u8>,
    prec: AVec<'a, Prec>,
    origin: AVec<'a, Origin>,
    splat: AVec<'a, Splat>,
    nodes: AVec<'a, Node>,
    /// The calls whose body is being made, innermost last.
    open: AVec<'a, u32>,
    /// Each call's `<name>_retval` read once the call is made (u32::MAX:
    /// none yet).
    closed: &'m mut [u32],
    bodies: &'a mut [Body],
    /// Every parameter's read (call, read), in the front end's order, and
    /// the first not made yet.
    reads: &'m [(u32, CallRead)],
    next_read: usize,
    /// The reads made and not read yet: (call, parameter, new value).
    ready: AVec<'a, (u32, u8, u32)>,
    /// The parameters' reads of the built-in call being made: (old value,
    /// new read), until the value `group_end`.
    group: AVec<'a, (u32, u32)>,
    group_end: u32,
    /// The origin table's arguments, the new reads among them set.
    args: &'a mut [Src],
    args_set: &'m mut [bool],
    /// The locals of the returns' `vec_ctor`s, the next and the end
    /// ([`Emit::ctor_of_return`]).
    ctors: (u32, u32),
    /// The `lowerp`s of the result slot's stores, the same.
    lowps: (u32, u32),
    /// The parameter's read a run-time index's compares share
    /// ([`index_compare`]): (call, parameter, old value, new read), while
    /// the values of one dereference's selects are made, until the next
    /// read of the parameter (the next select's).
    shared: Option<(u32, u8, u32, u32)>,
    /// The parameter's read the instruction being made shares with the
    /// term before it of one matrix product ([`product_before`]): (old
    /// value, new read).
    product: Option<(u32, u32)>,
}

/// `a && b` or `a || b` whose right operand has a side effect, as the
/// front end makes it (lower.rs `short_circuit`): `t = a; if (a) { ...;
/// t = b; }` for `&&` and `t = a; if (!a) { ...; t = b; }` for `||`, `t`
/// a bool temporary of no name, `a` read by the store and by the
/// condition. ast_to_hir (ast_to_hir.cpp:1664-1730) makes `if (a) { ...;
/// and_tmp = b; } else and_tmp = false;` and `if (a) or_tmp = true; else {
/// ...; or_tmp = b; }`: `a` read once, by the `if`, the temporary stored
/// in each branch as a `?:`'s is ([`Emit::list`] makes that).
#[derive(Clone, Copy)]
struct Short {
    and: bool,
    /// The store `t = a`, and `!a` of `||`.
    store: u32,
    not: Option<u32>,
    /// The `if`'s place in its list.
    at: usize,
    local: LocalId,
    /// `a`.
    cond: Src,
}

/// The short circuit ([`Short`]) whose store `t = a` is node `k` of
/// `nodes`.
fn short_circuit(m: &Module<'_>, nodes: &[Node], k: usize) -> Option<Short> {
    let &Node::Instr(store) = nodes.get(k)? else { return None };
    let &Op::StoreLocal { local, src, index: None, .. } = m.instr(store)? else { return None };
    let d = m.locals.get(local.0 as usize)?;
    if !d.name.is_empty() || d.ty.scalar != ScalarType::Bool || d.ty.comps != 1 {
        return None;
    }
    let (and, not, at) = match *nodes.get(k + 1)? {
        Node::If { cond, .. } if cond.val == src.val => (true, None, k + 1),
        Node::Instr(n) => match (m.instr(n)?, nodes.get(k + 2)?) {
            (&Op::Alu(AluOp::Bnot, s), &Node::If { cond, .. }) if s[0].val == src.val && cond.val.0 == n.0 => {
                /* `!a` is the condition's alone */
                let mut read = false;
                for op in m.instrs {
                    op.for_each_src(|x| read |= x.val.0 == n.0);
                }
                if read {
                    return None;
                }
                (false, Some(n.0), k + 2)
            }
            _ => return None,
        },
        _ => return None,
    };
    let &Node::If { then_, else_, .. } = nodes.get(at)? else { return None };
    /* the right operand's branch ends in the temporary's store; the
     * temporary is read right after the `if` */
    let last = m.nodes_of(then_).last()?;
    let stored = matches!(*last, Node::Instr(i)
        if matches!(m.instr(i), Some(&Op::StoreLocal { local: l, index: None, .. }) if l == local));
    let read = matches!(nodes.get(at + 1), Some(&Node::Instr(i))
        if matches!(m.instr(i), Some(&Op::LoadLocal { local: l, index: None, .. }) if l == local));
    (else_.len == 0 && stored && read).then_some(Short { and, store: store.0, not, at, local, cond: src })
}

/// The value `v` of `comps` lanes is a whole read of a 16-bit local.
fn half_read(m: &Module<'_>, v: Src, comps: u8) -> bool {
    matches!(m.def(v.val), Some(&Op::LoadLocal { local, index: None, comps: c })
        if c == comps
            && m.local_prec_of(local) == Prec::Medium
            && m.locals[local.0 as usize].ty.scalar == ScalarType::F32
            && (0..usize::from(comps)).all(|i| usize::from(v.swizzle[i]) == i))
}

/// A function's return value `v` of `comps` lanes is a vector
/// constructor of fewer lanes than its argument ([`Splat::Narrow`], of the
/// value or of a conversion's operand).
fn needs_ctor(m: &Module<'_>, v: Src, comps: u8) -> bool {
    let narrow = |v: ValueId| m.splat_of(v) == Some(Splat::Narrow);
    let converted = matches!(m.def(v.val), Some(&Op::Alu(a, s)) if super::int_bool::conversion(a) && narrow(s[0].val));
    comps > 1 && (narrow(v.val) || converted)
}

/// A function's return value `v` of the float type `ty` is a mediump
/// vector constructor of fewer lanes ([`needs_ctor`]): ast_to_hir's
/// `vec_ctor` is a mediump temporary, lowered to 16 bits, and `return
/// vec_ctor` goes through a 32-bit `lowerp` (lower_precision.cpp
/// :1173-1199).
fn half_ctor(m: &Module<'_>, v: Src, ty: IrType) -> bool {
    ty.scalar == ScalarType::F32 && needs_ctor(m, v, ty.comps) && m.prec_of(v.val) == Prec::Medium
}

/// One thing made at a place of a list ([`Emit::list`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Event {
    /// The parameters' stores; the body starts.
    Body(u32),
    /// `return_tmp`'s store; the body ends.
    Tail(u32),
    /// `<name>_retval = return_tmp`; the call ends.
    End(u32),
}

impl<'a> Emit<'_, 'a> {
    /// The list `r`, made again with the calls' variables; its new range.
    fn list(&mut self, r: Range, depth: u32) -> Result<Range, PassError> {
        if depth > 64 {
            return Err(shape("control flow nested deeper than 64"));
        }
        let nodes = self.m.nodes_of(r);
        let mut out = AVec::new();
        /* the events of this list at each place, in the front end's
         * order of steps ([`UserCall::seq`]) */
        let mut events: AVec<'a, (usize, u32, Event)> = AVec::new();
        let here = self.by_list.partition_point(|x| x.0 < r.first);
        for &(_, k) in self.by_list[here..].iter().take_while(|x| x.0 == r.first) {
            let Some(p) = self.plans[k as usize].filter(|p| p.list == r) else { continue };
            let c = self.calls[k as usize];
            events.push(self.arena, (p.at_body, c.seq[0], Event::Body(k))).map_err(oom)?;
            events.push(self.arena, (p.at_tail, c.seq[1], Event::Tail(k))).map_err(oom)?;
            events.push(self.arena, (p.at_end, c.seq[2], Event::End(k))).map_err(oom)?;
        }
        events.as_mut_slice().sort_unstable_by_key(|e| (e.0, e.1));
        let events = events.as_slice();
        let mut ev = 0;
        let mut short: Option<Short> = None;
        for k in 0..=nodes.len() {
            /* the reads made before this node, and the events here, in
             * order: a read before the next value (an `if` or a loop:
             * before its first one, which is in a branch) */
            let (first, instr) = match nodes.get(k).map(|n| (span(self.m, n), n)) {
                /* a result slot's zero ([`unreturned_zero`]): made after
                 * the body and put before it, so the reads of the body
                 * have lower values than it; they go before their own
                 * readers, not all here ahead of the zero */
                Some((_, n)) if self.facts.unreturned_zero(n) => (0, false),
                /* a node of no value (an `if` of jumps alone): none */
                Some(((lo, hi), n)) if lo <= hi => (lo, matches!(n, Node::Instr(_))),
                _ => (0, false),
            };
            let last = events[ev..].iter().take_while(|e| e.0 == k).map(|e| e.1).max().unwrap_or(0);
            loop {
                let read = self.reads.get(self.next_read).copied().filter(|&(_, x)| {
                    x.at < first || (instr && x.at == first) || (nodes.get(k).is_none() && x.seq < last)
                });
                let event = events.get(ev).copied().filter(|e| e.0 == k);
                match (read, event) {
                    (Some((c, x)), e) if e.is_none_or(|e| x.seq < e.1) => self.make_read(c, x, &mut out)?,
                    (_, Some(e)) => {
                        self.event(e.2, &mut out)?;
                        ev += 1;
                    }
                    (None, None) => break,
                    (Some(_), None) => unreachable!("matched above"),
                }
            }
            let Some(&node) = nodes.get(k) else { break };
            /* a short circuit with a side effect, as ast_to_hir has it
             * ([`short_circuit`]): its store and its `!a` go, its `if`
             * stores the temporary in both branches */
            if let Some(s) = short_circuit(self.m, nodes, k) {
                short = Some(s);
            }
            if let Some(s) = short {
                match node {
                    Node::Instr(i) if i.0 == s.store || Some(i.0) == s.not => continue,
                    Node::If { then_, .. } if k == s.at => {
                        short = None;
                        let cond = self.operands(&[s.cond], &mut out)?[0];
                        let cond = Src { val: cond.val, swizzle: [cond.swizzle[0]; 4] };
                        let prec = self.m.prec_of(ValueId(s.store));
                        let ty = self.m.locals[s.local.0 as usize].ty;
                        /* the values in the branches' order */
                        let mut right = Range { first: 0, len: 0 };
                        let mut konst = Range { first: 0, len: 0 };
                        for constant in [!s.and, s.and] {
                            if constant {
                                let mut list = AVec::new();
                                let c = self.push(Op::ConstBool([!s.and; 4]), 0, 0, prec, Splat::None, &mut list)?;
                                self.map[s.store as usize] = self.next();
                                if let Some(not) = s.not {
                                    self.map[not as usize] = c;
                                }
                                self.store_as(s.local.0, ty, Src::id(ValueId(c)), prec, &mut list)?;
                                let first = self.nodes.len() as u32;
                                self.nodes.extend_from_slice(self.arena, list.as_slice()).map_err(oom)?;
                                konst = Range { first, len: list.len() as u32 };
                            } else {
                                right = self.list(then_, depth + 1)?;
                            }
                        }
                        let (then_, else_) = if s.and { (right, konst) } else { (konst, right) };
                        out.push(self.arena, Node::If { cond, then_, else_ }).map_err(oom)?;
                        continue;
                    }
                    _ => {}
                }
            }
            match node {
                Node::Instr(i) => {
                    if !self.moved[i.0 as usize] {
                        self.instr(i.0, &mut out)?;
                    }
                }
                Node::If { cond, then_, else_ } => {
                    /* `if (b)` of a parameter: its read is the next */
                    if self.param_of(cond.val.0).is_some() {
                        let Some(&(c, x)) = self.reads.get(self.next_read) else {
                            return Err(shape("a parameter's read the record does not have"));
                        };
                        self.make_read(c, x, &mut out)?;
                    }
                    let cond = self.operands(&[cond], &mut out)?[0];
                    let then_ = self.list(then_, depth + 1)?;
                    let else_ = self.list(else_, depth + 1)?;
                    out.push(self.arena, Node::If { cond, then_, else_ }).map_err(oom)?;
                }
                Node::Loop { body, do_while } => {
                    let body = self.list(body, depth + 1)?;
                    out.push(self.arena, Node::Loop { body, do_while }).map_err(oom)?;
                }
                other => out.push(self.arena, other).map_err(oom)?,
            }
        }
        let first = self.nodes.len() as u32;
        self.nodes.extend_from_slice(self.arena, out.as_slice()).map_err(oom)?;
        Ok(Range { first, len: out.len() as u32 })
    }

    /// The next value's number.
    fn next(&self) -> u32 {
        self.instrs.len() as u32
    }

    /// A new instruction with its tables; its value.
    fn push(
        &mut self,
        op: Op,
        comps: u8,
        lanes: u8,
        prec: Prec,
        splat: Splat,
        out: &mut AVec<'a, Node>,
    ) -> Result<u32, PassError> {
        let v = self.next();
        self.instrs.push(self.arena, op).map_err(oom)?;
        self.comps.push(self.arena, comps).map_err(oom)?;
        self.lanes.push(self.arena, lanes).map_err(oom)?;
        self.prec.push(self.arena, prec).map_err(oom)?;
        self.origin.push(self.arena, Origin::Plain).map_err(oom)?;
        self.splat.push(self.arena, splat).map_err(oom)?;
        out.push(self.arena, Node::Instr(crate::shaderc::online::ir::InstrId(v))).map_err(oom)?;
        Ok(v)
    }

    /// A read of the whole local `l` of `ty` for the old value `like`
    /// (its class and splat); its value.
    fn load(&mut self, l: u32, ty: IrType, like: ValueId, out: &mut AVec<'a, Node>) -> Result<u32, PassError> {
        let op = Op::LoadLocal { local: LocalId(l), index: None, comps: ty.comps };
        /* a swizzle of a swizzle recorded on the old value is the
         * argument's swizzle under the body's: the local is read through
         * the body's alone (statements.rs `chains`) */
        let splat = self.m.splat_of(like).unwrap_or(Splat::None).chain_form();
        self.push(op, ty.comps, ty.comps, self.m.prec_of(like), splat, out)
    }

    /// The value `new` (of the old `old`) a function returns, through
    /// `vec_ctor` when it is a vector constructor of fewer lanes than its
    /// argument ([`Splat::Narrow`]): ast_to_hir's temporary
    /// (ast_function.cpp:1503-1625), which no graft moves into a bare
    /// return value.
    fn ctor_of_return(&mut self, old: Src, new: Src, ty: IrType, out: &mut AVec<'a, Node>) -> Result<Src, PassError> {
        /* a parameter returned (`return a.yzwx`, a body of no
         * instruction): one swizzle of the parameter's variable, no
         * constructor; the forms the value is recorded in are its
         * callers' reads, which the front end composed with the body's
         * swizzle (a chain of the caller's swizzle and the body's) */
        let returned = self.param_of(old.val.0).is_some_and(|(k, _)| self.empty(k));
        /* a swizzle of a swizzle (statements.rs `chains`), a constructor of
         * fewer lanes of a swizzle among them: its `vec_ctor` is not made */
        if returned {
            return Ok(new);
        }
        if matches!(self.m.splat_of(old.val), Some(Splat::Chain { .. })) {
            return Err(shape("a returned value read through a swizzle of a swizzle (not built)"));
        }
        if !needs_ctor(self.m, old, ty.comps) {
            return Ok(new);
        }
        if self.ctors.0 >= self.ctors.1 {
            return Err(shape("a return's constructor of no local"));
        }
        let l = self.ctors.0;
        self.ctors.0 += 1;
        self.store(l, ty, new, old.val, out)?;
        let x = self.load(l, ty, old.val, out)?;
        Ok(Src::id(ValueId(x)))
    }

    /// The old store `i` to `local` of the new source `src`.
    fn push_store_of(&mut self, i: u32, local: LocalId, src: Src, out: &mut AVec<'a, Node>) -> Result<(), PassError> {
        let m = self.m;
        let v = ValueId(i);
        let Op::StoreLocal { write_mask, .. } = m.instrs[i as usize] else {
            return Err(shape("a return's store of no local"));
        };
        let op = Op::StoreLocal { local, index: None, src, write_mask };
        let x = self.next();
        self.instrs.push(self.arena, op).map_err(oom)?;
        self.comps.push(self.arena, m.comps_of(v)).map_err(oom)?;
        self.lanes.push(self.arena, m.lanes.get(i as usize).copied().unwrap_or(0)).map_err(oom)?;
        self.prec.push(self.arena, m.prec_of(v)).map_err(oom)?;
        self.origin.push(self.arena, m.origin_of(v).unwrap_or(Origin::Plain)).map_err(oom)?;
        self.splat.push(self.arena, m.splat_of(v).unwrap_or(Splat::None)).map_err(oom)?;
        out.push(self.arena, Node::Instr(crate::shaderc::online::ir::InstrId(x))).map_err(oom)?;
        self.map[i as usize] = x;
        Ok(())
    }

    /// [`Emit::load`] recording the class `prec`.
    fn load_as(
        &mut self,
        l: u32,
        ty: IrType,
        prec: Prec,
        like: ValueId,
        out: &mut AVec<'a, Node>,
    ) -> Result<u32, PassError> {
        let x = self.load(l, ty, like, out)?;
        if let Some(p) = self.prec.as_mut_slice().get_mut(x as usize) {
            *p = prec;
        }
        Ok(x)
    }

    /// [`Emit::store`] recording the class `prec`.
    fn store_as(
        &mut self,
        l: u32,
        ty: IrType,
        src: Src,
        prec: Prec,
        out: &mut AVec<'a, Node>,
    ) -> Result<(), PassError> {
        let op = Op::StoreLocal { local: LocalId(l), index: None, src, write_mask: (1 << ty.comps) - 1 };
        self.push(op, ty.comps, 0, prec, Splat::None, out)?;
        Ok(())
    }

    /// A whole store of `src` (already new) to the local `l` of `ty`.
    fn store(
        &mut self,
        l: u32,
        ty: IrType,
        src: Src,
        like: ValueId,
        out: &mut AVec<'a, Node>,
    ) -> Result<(), PassError> {
        let op = Op::StoreLocal { local: LocalId(l), index: None, src, write_mask: (1 << ty.comps) - 1 };
        self.push(op, ty.comps, 0, self.m.prec_of(like), Splat::None, out)?;
        Ok(())
    }

    /// The call `k`'s body has no instruction of its own: it returns a
    /// parameter, through a swizzle or whole.
    fn empty(&self, k: u32) -> bool {
        self.calls.get(k as usize).is_some_and(|c| c.body >= c.tail)
    }

    /// The `param` local of the call `k`'s parameter `j` (a value one)
    /// and its argument and type.
    fn param(&self, k: u32, j: u8) -> Option<(u32, Src, IrType)> {
        let p = self.plans.get(k as usize).copied().flatten()?;
        let c = self.calls.get(k as usize)?;
        let mut l = p.params;
        for (i, q) in c.params.iter().enumerate() {
            if let CallParam::Value { src, ty, .. } = *q {
                if i == usize::from(j) {
                    return Some((l, src, ty));
                }
                l += 1;
            }
        }
        None
    }

    /// The read `x` of the call `c`'s parameter: its `load_deref`, ready
    /// for the operation that reads it.
    fn make_read(&mut self, c: u32, x: CallRead, out: &mut AVec<'a, Node>) -> Result<(), PassError> {
        let (l, v, ty) = self.param(c, x.param).ok_or(shape("a parameter's read of no value parameter"))?;
        let id = self.load(l, ty, v.val, out)?;
        /* the read's class, not the argument's (the caller's) */
        if let Some(p) = self.prec.as_mut_slice().get_mut(id as usize) {
            *p = x.prec;
        }
        self.ready.push(self.arena, (c, x.param, id)).map_err(oom)?;
        self.next_read += 1;
        /* the next select's compares read this one ([`Emit::shared`]) */
        if self.shared.is_some_and(|s| s.0 == c && s.1 == x.param) {
            self.shared = None;
        }
        Ok(())
    }

    fn event(&mut self, e: Event, out: &mut AVec<'a, Node>) -> Result<(), PassError> {
        match e {
            Event::Body(k) => {
                let c = self.calls[k as usize];
                let Some(p) = self.plans[k as usize] else { return Ok(()) };
                self.bodies[k as usize].start = self.next();
                /* a 16-bit `inout` argument to its `lowerp` first, before the
                 * call (lower_precision.cpp:1300-1305) */
                for o in self.outs.iter().filter(|o| o.call == k && o.inout) {
                    let s = arg_store(self.m, &c, p.list, p.at_body, o.slot)?;
                    let Op::StoreLocal { src, .. } = self.m.instrs[s as usize] else {
                        return Err(shape("a parameter whose argument's store the IR does not have at the call"));
                    };
                    let ty = self.m.locals[o.slot.0 as usize].ty;
                    let x = self.operands(&[src], out)?[0];
                    self.store(o.lowerp, ty, x, src.val, out)?;
                }
                /* a 16-bit array to its `lowerp` element by element, the
                 * same (`convert_split_assignment`) */
                for q in c.params {
                    let CallParam::Run { first, slots, out: o, inout, .. } = *q else { continue };
                    let Some(r) = self.lows.iter().find(|r| r.call == k && r.first == first).copied() else {
                        continue;
                    };
                    if o && !inout {
                        continue;
                    }
                    let pairs = super::local_arrays::copy_in(self.m, self.arena, &c, p.list, p.at_body, first, slots)?;
                    for (j, &(load, _)) in pairs.iter().enumerate() {
                        self.instr(load, out)?;
                        let ty = self.m.locals[first.0 as usize + j].ty;
                        let x = Src::id(ValueId(self.map[load as usize]));
                        self.store_as(r.lowerp + j as u32, ty, x, Prec::High, out)?;
                    }
                }
                /* glsl_to_nir.cpp:1824-1854: each parameter's store, in
                 * order (an `out` one has none) */
                let mut l = p.params;
                for q in c.params {
                    match *q {
                        CallParam::Value { src, ty, .. } => {
                            let s = self.operands(&[src], out)?[0];
                            self.store(l, ty, s, src.val, out)?;
                            l += 1;
                        }
                        CallParam::Slot { local, out: o, inout, .. } if !o || inout => {
                            let s = arg_store(self.m, &c, p.list, p.at_body, local)?;
                            match self.outs.iter().find(|o| o.call == k && o.slot == local) {
                                Some(o) => {
                                    let ty = self.m.locals[local.0 as usize].ty;
                                    let like = ValueId(s);
                                    let x = self.load_as(o.lowerp, ty, Prec::High, like, out)?;
                                    self.map[s as usize] = self.next();
                                    self.store(local.0, ty, Src::id(ValueId(x)), like, out)?;
                                }
                                None => self.instr(s, out)?,
                            }
                        }
                        /* `nir_copy_deref(param, argument)`, lowered slot by
                         * slot (local_arrays.rs) */
                        CallParam::Run { first, slots, out: o, inout, .. } if !o || inout => {
                            let pairs =
                                super::local_arrays::copy_in(self.m, self.arena, &c, p.list, p.at_body, first, slots)?;
                            let low = self.lows.iter().find(|r| r.call == k && r.first == first).copied();
                            let values = super::local_arrays::copy_values(self.m, self.arena, &c, pairs)?;
                            for (j, &(load, store)) in pairs.iter().enumerate() {
                                match low {
                                    /* the argument is `lowerp` */
                                    Some(r) => {
                                        let l = LocalId(first.0 + j as u32);
                                        let ty = self.m.locals[l.0 as usize].ty;
                                        let x =
                                            self.load_as(r.lowerp + j as u32, ty, Prec::High, ValueId(load), out)?;
                                        self.push_store_of(store, l, Src::id(ValueId(x)), out)?;
                                    }
                                    None => {
                                        for &(v, _) in values.as_slice().iter().filter(|v| v.1 == j as u32) {
                                            self.instr(v, out)?;
                                        }
                                        self.instr(store, out)?;
                                    }
                                }
                            }
                        }
                        /* `nir_copy_deref(param, argument)` of a matrix:
                         * its column stores one after another, the
                         * assignment locals.rs makes whole */
                        CallParam::Matrix { first, cols, .. } => {
                            for j in 0..u32::from(cols) {
                                let s = arg_store(self.m, &c, p.list, p.at_body, LocalId(first.0 + j))?;
                                self.instr(s, out)?;
                            }
                        }
                        CallParam::Slot { .. } | CallParam::Sampler | CallParam::Run { .. } => {}
                    }
                }
                self.open.push(self.arena, k).map_err(oom)?;
                self.bodies[k as usize].body = self.next();
            }
            Event::Tail(k) => {
                let c = self.calls[k as usize];
                let Some(p) = self.plans[k as usize] else { return Ok(()) };
                /* glsl_to_nir.cpp:870-891, the callee's last statement; a
                 * 16-bit local returned through its `lowerp` */
                if let Some(v) = c.ret.filter(|_| !p.slot) {
                    let s = match self.returned_param(k, v)? {
                        Some(s) => s,
                        None => self.operands(&[v], out)?[0],
                    };
                    let s = self.ctor_of_return(v, s, c.ret_ty, out)?;
                    /* a built-in's value through its `<name>_retval` */
                    let s = if p.bare != u32::MAX {
                        self.store(p.bare, c.ret_ty, s, v.val, out)?;
                        Src::id(ValueId(self.load(p.bare, c.ret_ty, v.val, out)?))
                    } else {
                        s
                    };
                    let s = if p.ret_low != u32::MAX {
                        self.store(p.ret_low, c.ret_ty, s, v.val, out)?;
                        Src::id(ValueId(self.load_as(p.ret_low, c.ret_ty, Prec::High, v.val, out)?))
                    } else {
                        s
                    };
                    self.store(p.ret, c.ret_ty, s, v.val, out)?;
                }
                self.bodies[k as usize].tail = self.next();
                if self.open.pop() != Some(k) {
                    return Err(shape("calls the IR does not nest"));
                }
            }
            Event::End(k) => {
                let c = self.calls[k as usize];
                let Some(p) = self.plans[k as usize] else { return Ok(()) };
                /* glsl_to_nir.cpp:1883-1889: to `<name>_retval`, or to the
                 * `lowerp` of a 16-bit one */
                if let Some(v) = c.ret {
                    let t = self.load_as(p.ret, c.ret_ty, Prec::High, v.val, out)?;
                    let to = if p.lowerp != u32::MAX { p.lowerp } else { p.retval };
                    self.store_as(to, c.ret_ty, Src::id(ValueId(t)), Prec::High, out)?;
                }
                self.bodies[k as usize].end = self.next();
                /* after the call (lower_precision.cpp:1307-1333, each
                 * inserted right after it): `<name>_retval = f2fmp(lowerp)`,
                 * then the 16-bit arguments from their `lowerp`, the last
                 * parameter's first */
                if let (Some(v), true) = (c.ret, p.lowerp != u32::MAX && p.read) {
                    let t = self.load_as(p.lowerp, c.ret_ty, Prec::Medium, v.val, out)?;
                    self.store_as(p.retval, c.ret_ty, Src::id(ValueId(t)), Prec::Medium, out)?;
                }
                for o in self.outs.iter().rev().filter(|o| o.call == k) {
                    let ty = self.m.locals[o.slot.0 as usize].ty;
                    let t = self.load_as(o.lowerp, ty, Prec::Medium, ValueId(o.store), out)?;
                    self.store_as(o.target.0, ty, Src::id(ValueId(t)), Prec::Medium, out)?;
                }
                /* a 16-bit array from its `lowerp`, each element's
                 * assignment inserted right after the call: the last first */
                for r in self.lows.iter().rev().filter(|r| r.call == k) {
                    for (j, &(_, store)) in r.back.iter().enumerate().rev() {
                        let ty = self.m.locals[r.first.0 as usize + j].ty;
                        let t = self.load_as(r.lowerp + j as u32, ty, Prec::Medium, ValueId(store), out)?;
                        self.store_as(r.target.0 + j as u32, ty, Src::id(ValueId(t)), Prec::Medium, out)?;
                    }
                }
                if let (Some(v), true) = (c.ret, p.read) {
                    self.closed[k as usize] = self.load_as(p.retval, c.ret_ty, c.prec, v.val, out)?;
                }
                /* the result slot's read the front end made at the body's
                 * end, which the call's read stands for */
                if let (Some(v), true) = (c.ret, p.slot) {
                    self.map[v.val.0 as usize] = self.next().saturating_sub(1);
                }
            }
        }
        Ok(())
    }

    /// The call and parameter whose value the old value `v` is, of the
    /// innermost call whose body is being made that has it.
    fn param_of(&self, v: u32) -> Option<(u32, u8)> {
        for &k in self.open.as_slice().iter().rev() {
            let c = self.calls[k as usize];
            for (j, q) in c.params.iter().enumerate() {
                if matches!(*q, CallParam::Value { src, .. } if src.val.0 == v) {
                    return Some((k, j as u8));
                }
            }
        }
        None
    }

    /// The read of a parameter the terms of a matrix product share for the
    /// old value `v` ([`Emit::product`]), or a run-time index's compares
    /// ([`Emit::shared`]) when no read of it is ready: its call, parameter
    /// and new read.
    fn shared_read(&self, v: u32) -> Option<(u32, u8, u32)> {
        if let Some((_, x)) = self.product.filter(|p| p.0 == v) {
            return self.param_of(v).map(|(k, j)| (k, j, x));
        }
        let (k, j, old, x) = self.shared?;
        (old == v && self.ready_reads(k, j) == 0 && self.param_of(v) == Some((k, j))).then_some((k, j, x))
    }

    /// How many reads of the call `k`'s parameter `j` are ready.
    fn ready_reads(&self, k: u32, j: u8) -> usize {
        self.ready.as_slice().iter().filter(|r| r.0 == k && r.1 == j && r.2 != u32::MAX).count()
    }

    /// The reads ready of the call `k`'s parameter `j` that `n` operands of
    /// one operation take, in their order: the last `n` made (the
    /// operands' own operations took the reads made after them).
    fn take_reads(&mut self, k: u32, j: u8, n: usize) -> Result<[u32; 8], PassError> {
        let mut got = [u32::MAX; 8];
        let mut found = 0;
        let ready = self.ready.as_mut_slice();
        for r in ready.iter_mut().rev() {
            if found == n {
                break;
            }
            if r.0 == k && r.1 == j && r.2 != u32::MAX {
                found += 1;
                got[n - found] = r.2;
                r.2 = u32::MAX;
            }
        }
        if found != n {
            return Err(shape("a parameter's read the record does not have"));
        }
        Ok(got)
    }

    /// The old sources `srcs` of one operation read at this place, as new
    /// ones: a parameter's read of the innermost call whose body is being
    /// made, a call's value after it, else the value's new number.
    fn operands(&mut self, srcs: &[Src], out: &mut AVec<'a, Node>) -> Result<[Src; 8], PassError> {
        let _ = out;
        let mut new = [Src::id(ValueId(0)); 8];
        let mut keys = [None::<(u32, u8)>; 8];
        for (key, s) in keys.iter_mut().zip(srcs) {
            if !self.group.as_slice().iter().any(|g| g.0 == s.val.0) && self.shared_read(s.val.0).is_none() {
                *key = self.param_of(s.val.0);
            }
        }
        for (i, s) in srcs.iter().enumerate().take(8) {
            let v = s.val.0;
            new[i] = if let Some(&(_, x)) = self.group.as_slice().iter().find(|g| g.0 == v) {
                Src { val: ValueId(x), swizzle: s.swizzle }
            } else if let Some((k, j, x)) = self.shared_read(v) {
                let (_, arg, ty) = self.param(k, j).ok_or(shape("a parameter's read of no value parameter"))?;
                Src { val: ValueId(x), swizzle: param_lanes(arg, ty.comps, s.swizzle)? }
            } else if let Some((k, j)) = keys[i] {
                if keys[..i].contains(&keys[i]) {
                    continue;
                }
                let n = keys.iter().filter(|x| **x == Some((k, j))).count();
                let got = self.take_reads(k, j, n)?;
                let (_, arg, ty) = self.param(k, j).ok_or(shape("a parameter's read of no value parameter"))?;
                let mut g = 0;
                for (o, x) in srcs.iter().enumerate().take(8) {
                    if keys[o] != Some((k, j)) {
                        continue;
                    }
                    new[o] = Src { val: ValueId(got[g]), swizzle: param_lanes(arg, ty.comps, x.swizzle)? };
                    g += 1;
                }
                continue;
            } else if let Some(x) = self.call_value(s.val) {
                Src { val: ValueId(x), swizzle: s.swizzle }
            } else {
                match self.map.get(v as usize) {
                    Some(&x) if x != u32::MAX => Src { val: ValueId(x), swizzle: s.swizzle },
                    _ => return Err(shape("a value read before it is made (the IR's order of a call)")),
                }
            };
        }
        self.call_value_lanes(srcs, &keys, &mut new);
        Ok(new)
    }

    /// The caller's reads of calls' values in `new` (of the old `srcs`, the
    /// parameters' reads `keys`), through the lanes of `<name>_retval`
    /// that hold the returned value's lanes they read ([`ret_lanes`]):
    /// the front end composed the caller's swizzle with the returned
    /// value's. The caller's read of the variable of a body of no
    /// instruction, whose form the record of the argument's value does not
    /// hold: a read of several lanes or one is no form, a read of one lane
    /// into several stays as recorded.
    fn call_value_lanes(&mut self, srcs: &[Src], keys: &[Option<(u32, u8)>; 8], new: &mut [Src; 8]) {
        for (i, s) in srcs.iter().enumerate().take(8) {
            if keys[i].is_some() || self.group.as_slice().iter().any(|g| g.0 == s.val.0) {
                continue;
            }
            let Some(k) = self.value_call(s.val) else { continue };
            let c = self.calls[k];
            let Some(ret) = c.ret else { continue };
            if new[i].val.0 != self.closed[k] {
                continue;
            }
            new[i].swizzle = ret_lanes(ret, c.ret_ty.comps, s.swizzle);
            if self.empty(k as u32) {
                let n = usize::from(c.ret_ty.comps.clamp(1, 4));
                let lanes = new[i].swizzle;
                self.set_read_form(new[i].val.0, &lanes[..n], Splat::None);
            }
        }
    }

    /// An operation's operands `old` read as `new`: a one-lane parameter
    /// whose argument is a constant, read into several lanes. The body reads
    /// the parameter's variable; without a form of its own the read is a
    /// scalar operand ([`Splat::Scalar`]), as nir_build_alu broadcasts it.
    fn scalar_reads(&mut self, old: &[Src], new: &[Src]) {
        for (o, n) in old.iter().zip(new) {
            let konst = super::int_bool::is_konst(self.m, o.val);
            let read = self.instrs.as_slice().get(n.val.0 as usize).copied();
            let Some(Op::LoadLocal { comps: 1, index: None, .. }) = read else { continue };
            if !konst || self.param_of(o.val.0).is_none() {
                continue;
            }
            if let Some(x) = self.splat.as_mut_slice().get_mut(n.val.0 as usize) {
                if *x == Splat::None {
                    *x = Splat::Scalar;
                }
            }
        }
    }

    /// The read of `<name>_retval` of the call made whose value `v` is,
    /// with the call's returned value and its lanes. Calls nested as an
    /// argument of another whose bodies are empty share one value
    /// ([`check_values`]): the last made is the one read (the inner
    /// call's read is the outer call's argument, made before it ends).
    fn call_value(&self, v: ValueId) -> Option<u32> {
        self.value_call(v).map(|k| self.closed[k])
    }

    /// The call made whose value `v` is ([`Emit::call_value`]).
    fn value_call(&self, v: ValueId) -> Option<usize> {
        self.facts.calls_of(v).filter(|&k| self.closed[k] != u32::MAX).max_by_key(|&k| self.closed[k])
    }

    /// The form ([`Splat`]) of the new read `x` of a call's variable
    /// through `lanes`, where the record of the old value holds other
    /// reads' forms (a body of no instruction: the front end composed the
    /// body's and the callers' swizzles on the argument's value): none
    /// for a read of several lanes or of one, `broadcast` for a read of
    /// one lane into several. A broadcast of [`Splat::None`] keeps the
    /// record's form.
    fn set_read_form(&mut self, x: u32, lanes: &[u8], broadcast: Splat) {
        let one = lanes.len() > 1 && lanes.iter().all(|&l| l == lanes[0]);
        let form = match (one, broadcast) {
            (false, _) => Splat::None,
            (true, Splat::None) => return,
            (true, b) => b,
        };
        if let Some(sp) = self.splat.as_mut_slice().get_mut(x as usize) {
            *sp = form;
        }
    }

    /// The return `v` of the call `k` whose body has no instruction, of
    /// its parameter (`return a.wwww`): the parameter's read ready,
    /// through the lanes of its variable that hold the argument's lanes
    /// read ([`lanes_of`]: a lane the argument names twice, `f(vec4(s))`,
    /// is the same value in each place), one swizzle of it. None for
    /// another return (a body's value).
    fn returned_param(&mut self, k: u32, v: Src) -> Result<Option<Src>, PassError> {
        if !self.empty(k) {
            return Ok(None);
        }
        let Some((kk, j)) = self.param_of(v.val.0) else { return Ok(None) };
        let ready = self.ready.as_slice().iter().any(|r| r.0 == kk && r.1 == j && r.2 != u32::MAX);
        if kk != k || !ready {
            return Ok(None);
        }
        let got = self.take_reads(k, j, 1)?[0];
        let (_, arg, ty) = self.param(k, j).ok_or(shape("a parameter's read of no value parameter"))?;
        let swizzle = lanes_of(&arg.swizzle[..usize::from(ty.comps.clamp(1, 4))], v.swizzle);
        let n = usize::from(self.calls[k as usize].ret_ty.comps.clamp(1, 4));
        self.set_read_form(got, &swizzle[..n], Splat::Swizzle);
        Ok(Some(Src { val: ValueId(got), swizzle }))
    }

    /// The call `k`'s parameter `j` is an `int` of a value the front end
    /// does not know (no constant): a read of it no operation takes is
    /// the index of an array of one element, `u[ndx]` of `uniform S
    /// u[1]`, which the front end reads at element 0 (lower.rs
    /// `select_among` makes no compare of one element). glsl_to_nir reads
    /// `param` for the `deref_array` (glsl_to_nir.cpp:2850-2867); that
    /// read stays, the element's dereference is the IR's (the index of an
    /// array of one is 0 for every defined read, ES 1.00 5.7).
    fn dropped_index(&self, k: u32, j: u8) -> bool {
        self.param(k, j)
            .is_some_and(|(_, src, ty)| ty.scalar == ScalarType::I32 && ty.comps == 1 && !is_constant(self.m, src.val))
    }

    /// The next temporary of the result slots' stores ([`Emit::lowps`]).
    fn return_temp(&mut self) -> Result<u32, PassError> {
        if self.lowps.0 >= self.lowps.1 {
            return Err(shape("a return's temporary of no local"));
        }
        self.lowps.0 += 1;
        Ok(self.lowps.0 - 1)
    }

    /// The old instruction `i`, its sources read at this place.
    fn instr(&mut self, i: u32, out: &mut AVec<'a, Node>) -> Result<(), PassError> {
        let m = self.m;
        let v = ValueId(i);
        /* a built-in's call: its expansion's steps and its result read a
         * parameter its arguments name through the reads of its
         * arguments, taken ahead of the first of them */
        if i >= self.group_end {
            self.group = AVec::new();
            self.group_end = u32::MAX;
        }
        if self.group_end == u32::MAX {
            if let Some((b, (first, count))) = builtin_of(m, i) {
                let args: &[Src] =
                    m.origin_args.get(first as usize..(first + u32::from(count)) as usize).unwrap_or(&[]);
                let new = self.operands(args, out)?;
                for (j, a) in args.iter().enumerate() {
                    let x = new[j].val.0;
                    if self.param_of(a.val.0).is_some() {
                        if self.group.as_slice().iter().any(|g| g.0 == a.val.0) {
                            return Err(shape("a built-in's call that reads one parameter in two arguments"));
                        }
                        self.group.push(self.arena, (a.val.0, x)).map_err(oom)?;
                    }
                    /* the new variable holds the lanes in the order the
                     * front end composed: the argument's lanes are those of
                     * the new read, as an operation's are */
                    self.args[first as usize + j] = new[j];
                    self.args_set[first as usize + j] = true;
                }
                self.group_end = b + 1;
            }
        }
        let mut op = m.instrs[i as usize];
        /* a return's store to the result slot of a constructor's value */
        if let Op::StoreLocal { local, src, index: None, .. } = op {
            let slot = self.roles[local.0 as usize] == Role::Return;
            if let Some(&c) = self.calls.iter().find(|c| slot && c.slot == Some(local)) {
                let ty = self.m.locals[local.0 as usize].ty;
                let x = self.operands(&[src], out)?[0];
                let x = self.ctor_of_return(src, x, ty, out)?;
                /* a built-in's value through its `<b>_retval` */
                let x = if bare_retval(self.m, self.facts, &c, src) {
                    let l = self.return_temp()?;
                    self.store(l, ty, x, src.val, out)?;
                    Src::id(ValueId(self.load(l, ty, src.val, out)?))
                } else {
                    x
                };
                /* a 16-bit local returned through a `lowerp` */
                let x = if low_return(self.m, self.facts, &c, src) {
                    let l = self.return_temp()?;
                    self.store(l, ty, x, src.val, out)?;
                    Src::id(ValueId(self.load_as(l, ty, Prec::High, src.val, out)?))
                } else {
                    x
                };
                return self.push_store_of(i, local, x, out);
            }
        }
        /* the copy back of a 16-bit argument goes to its `lowerp` */
        if let (Some(o), Op::StoreLocal { local, .. }) = (self.outs.iter().find(|o| o.store == i), &mut op) {
            *local = LocalId(o.lowerp);
        }
        for r in self.lows {
            if let (Some(j), Op::StoreLocal { local, .. }) = (r.back.iter().position(|b| b.1 == i), &mut op) {
                *local = LocalId(r.lowerp + j as u32);
            }
        }
        let mut srcs = [Src::id(ValueId(0)); 8];
        let mut ns = 0;
        op.for_each_src(|s| {
            if let Some(x) = srcs.get_mut(ns) {
                *x = s;
            }
            ns += 1;
        });
        if ns > srcs.len() {
            return Err(shape("an instruction of more than 8 sources"));
        }
        /* a run-time index's compares share one read of a parameter
         * ([`index_compare`]); any other value ends the selects */
        let compare = index_compare(m, i);
        if !compare && !select_value(m, i) {
            self.shared = None;
        }
        self.product = product_before(m, i).and_then(|(vec, before, slot)| {
            let x = *self.map.get(before as usize)?;
            match self.instrs.as_slice().get(x as usize) {
                Some(Op::Alu(_, new)) => Some((vec, new[slot].val.0)),
                _ => None,
            }
        });
        /* a division by a constant multiplies by its reciprocal, and the
         * origin table names the divisor ([`Origin::Div`]). A parameter's
         * is its variable's read, taken here with the operation's own,
         * and the division is then one by a value: a reciprocal of the
         * read, which Mesa divides by */
        let divisor = match m.origin_of(v) {
            Some(Origin::Div { literal: Some(l) }) => {
                m.origin_args.get(l as usize).filter(|d| ns < srcs.len() && self.param_of(d.val.0).is_some()).copied()
            }
            _ => None,
        };
        let mut read = ns;
        if let Some(d) = divisor {
            srcs[ns] = d;
            read += 1;
        }
        let new = self.operands(&srcs[..read], out)?;
        self.product = None;
        if let Op::Alu(..) = op {
            self.scalar_reads(&srcs[..read], &new[..read]);
        }
        if let (true, Op::Alu(AluOp::Ieq, [a, ..])) = (compare, m.instrs[i as usize]) {
            if self.shared.is_none() {
                self.shared = self.param_of(a.val.0).map(|(k, j)| (k, j, a.val.0, new[0].val.0));
            }
        }
        let mut k = 0;
        map_srcs(&mut op, &mut |s| {
            if let Some(x) = new.get(k) {
                *s = *x;
            }
            k += 1;
        });
        let mut origin = m.origin_of(v).unwrap_or(Origin::Plain);
        let lanes = m.lanes.get(i as usize).copied().unwrap_or(0);
        if let (Some(_), Op::Alu(_, s)) = (divisor, &mut op) {
            let frcp = Op::Alu(AluOp::Frcp, [new[ns]; 3]);
            let r = Src::id(ValueId(self.push(frcp, m.comps_of(v), lanes, m.prec_of(v), Splat::None, out)?));
            (s[1], s[2]) = (r, r);
            origin = Origin::Div { literal: None };
        }
        let splat = m.splat_of(v).unwrap_or(Splat::None);
        let x = self.push(op, m.comps_of(v), lanes, m.prec_of(v), splat, out)?;
        if let Some(o) = self.origin.as_mut_slice().get_mut(x as usize) {
            *o = origin;
        }
        self.map[i as usize] = x;
        Ok(())
    }
}

/// The term of a matrix product ahead of the term `i`, of the same vector:
/// the vector's value, that term and the vector's place in its operands.
/// The front end reads the vector once for all the terms: `m * v` is a
/// multiplication and an `Ffma` for each other column, each adding to the
/// one before ([`Origin::MatVec`]), `v * m` one dot product for each
/// column, one right after the other (lower.rs `columns_times_vec`,
/// `vec_times_mat`). GLSL reads it once for each column
/// (lower_mat_op_to_vec.cpp:157-208), which the translation of a product
/// makes from the one read (matrix.rs, vec_mat.rs), of a parameter's
/// variable as of any other. A `dot` the source wrote is a built-in's call.
fn product_before(m: &Module<'_>, i: u32) -> Option<(u32, u32, usize)> {
    let &Op::Alu(op, srcs) = m.def(ValueId(i))? else { return None };
    match (op, m.origin_of(ValueId(i))?) {
        (AluOp::Ffma, Origin::MatVec) => {
            let before = srcs[2].val;
            let &Op::Alu(_, [_, vec, _]) = m.def(before)? else { return None };
            (m.origin_of(before) == Some(Origin::MatVec) && vec.val == srcs[1].val).then_some((vec.val.0, before.0, 1))
        }
        (AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, Origin::Plain) => {
            let before = i.checked_sub(1)?;
            let &Op::Alu(dot, [vec, ..]) = m.def(ValueId(before))? else { return None };
            (dot == op && vec == srcs[0] && m.origin_of(ValueId(before)) == Some(Origin::Plain))
                .then_some((vec.val.0, before, 0))
        }
        _ => None,
    }
}

/// The lanes of `<name>_retval` a caller's read through `read` of the
/// call's returned value `ret` (of `comps` lanes) takes: the front end
/// composes the caller's swizzle with the returned value's (a body that
/// returns a swizzle of its parameter, `return a.yzwx`, has no
/// instruction of its own), the variable holds the returned lanes in
/// order. A lane the returned value names twice is the same value in each
/// place: the first is read.
fn ret_lanes(ret: Src, comps: u8, read: [u8; 4]) -> [u8; 4] {
    lanes_of(&ret.swizzle[..usize::from(comps.clamp(1, 4))], read)
}

/// The places in `lanes` (a variable's lanes, by the value's lane each
/// holds) of the value's lanes `read`: a lane's own place when it holds
/// the lane read (a read whole stays whole), else the first that does.
/// (An operation the front end records wider than its type, a `?:`, names
/// lanes the variable does not have, which nothing reads.)
fn lanes_of(lanes: &[u8], read: [u8; 4]) -> [u8; 4] {
    let mut out = [0u8; 4];
    for (i, (o, &r)) in out.iter_mut().zip(&read).enumerate() {
        *o = match lanes.get(i) {
            Some(&l) if l == r => i as u8,
            _ => lanes.iter().position(|&l| l == r).unwrap_or(0) as u8,
        };
    }
    out
}

/// The lanes of a parameter's variable a read of its argument `arg` (of
/// `comps` lanes) through `read` takes: the front end composes the
/// read's swizzle with the argument's (lower.rs `reswizzle`), the
/// variable holds the argument's lanes in order. (The return of a body of
/// no instruction reads it through [`lanes_of`], [`Emit::returned_param`].)
fn param_lanes(arg: Src, comps: u8, read: [u8; 4]) -> Result<[u8; 4], PassError> {
    let lanes = &arg.swizzle[..usize::from(comps.clamp(1, 4))];
    if lanes.iter().enumerate().any(|(i, l)| lanes[..i].contains(l)) {
        return Err(shape(
            "a parameter whose argument names one lane twice (the IR does not say which the body reads)",
        ));
    }
    Ok(lanes_of(lanes, read))
}

/// The old value `i` is a compare of a run-time index's select (lower.rs
/// `select_among`, [`Origin::Index`]): `ieq(index, k)`, the condition of
/// a `Bcsel` of that origin. The front end makes a select of every leaf
/// a dereference reads (each member of a structure copied whole,
/// `light = u[i]`), each with its own compares of the index, and records
/// one read of a parameter index for each select ([`UserCall::reads`]):
/// every compare of the select reads that one. GLSL evaluates the
/// dereference's index once (glsl_to_nir.cpp:2916-2929); the later
/// selects' reads are copies of it, which the translation does not make
/// (aggregate_uniform.rs `mark_copy`).
fn index_compare(m: &Module<'_>, i: u32) -> bool {
    matches!(m.instrs.get(i as usize), Some(Op::Alu(AluOp::Ieq, _)))
        && m.instrs.iter().enumerate().any(|(k, op)| {
            matches!(*op, Op::Alu(AluOp::Bcsel, [c, ..]) if c.val.0 == i)
                && m.origin_of(ValueId(k as u32)) == Some(Origin::Index)
        })
}

/// The old value `i` is one of the values a dereference's selects are
/// made of besides their compares: an element's read of a uniform, a
/// compare's constant, a select or the store of a slot of a structure
/// copied whole ([`index_compare`]).
fn select_value(m: &Module<'_>, i: u32) -> bool {
    let v = ValueId(i);
    match m.instrs.get(i as usize) {
        Some(Op::LoadUniform { .. } | Op::ConstI32(_)) => true,
        Some(Op::Alu(AluOp::Bcsel, _)) => m.origin_of(v) == Some(Origin::Index),
        Some(Op::StoreLocal { .. }) => matches!(m.origin_of(v), Some(Origin::Whole { .. })),
        _ => false,
    }
}

/// The built-in call whose expansion the value `i` starts: the result of
/// the steps right after it (or `i` itself), and its arguments.
fn builtin_of(m: &Module<'_>, i: u32) -> Option<(u32, (u32, u8))> {
    let mut j = i;
    loop {
        match m.origin_of(ValueId(j))? {
            Origin::Step => j += 1,
            Origin::Builtin { args, .. } => return Some((j, args)),
            _ => return None,
        }
    }
}

/// Call `f` on each source of `op`, in the order of `Op::for_each_src`.
fn map_srcs(op: &mut Op, f: &mut dyn FnMut(&mut Src)) {
    use crate::shaderc::online::ir::TexLod;
    match op {
        Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) => {}
        Op::Alu(o, srcs) => {
            let n = o.arity();
            srcs[..n].iter_mut().for_each(&mut *f);
        }
        Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::Discard => {}
        Op::LoadUniformIdx { index, .. } => f(index),
        Op::StoreOutput { src, .. } => f(src),
        Op::LoadLocal { index, .. } => {
            if let Some(x) = index {
                f(x);
            }
        }
        Op::StoreLocal { index, src, .. } => {
            if let Some(x) = index {
                f(x);
            }
            f(src);
        }
        Op::Tex { coord, lod, .. } => {
            f(coord);
            match lod {
                TexLod::Implicit => {}
                TexLod::Bias(x) | TexLod::Lod(x) | TexLod::Fetch(x) => f(x),
                TexLod::Grad { ddx, ddy } => {
                    for v in [ddx, ddy] {
                        let mut x = Src::id(*v);
                        f(&mut x);
                        *v = x.val;
                    }
                }
            }
        }
        Op::TexSize { lod, .. } => f(lod),
    }
}

/// [`Shader::const_records`].
#[cfg(any(test, feature = "host-test"))]
static CONST_RECORDS: [[core::sync::atomic::AtomicUsize; 2]; 2] =
    [const { [const { core::sync::atomic::AtomicUsize::new(0) }; 2] }; 2];

#[cfg(any(test, feature = "host-test"))]
impl Shader<'_, '_> {
    /// What the list of `const_temp` records ([`Tx::consts`]) took in the
    /// last translation of each stage (the vertex shader's, the fragment
    /// shader's): the bytes of its buffer, which never shrinks, and the
    /// records left in it at the walk's end. For the test that bounds it
    /// (tests/mali_snir_arena_consts.rs).
    pub fn const_records() -> &'static [[core::sync::atomic::AtomicUsize; 2]; 2] {
        &CONST_RECORDS
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// `main`'s body, with `nir_lower_returns`' variable of it when a
    /// return before its end needs one ([`Tx::main_return_flag`] stores
    /// its false).
    pub(super) fn main_body(&mut self, list: &[super::cf::L<'a>]) -> Result<(), PassError> {
        if super::cf::sets_return(list) {
            self.open_return_flag()?;
        }
        self.walk(list)
    }

    /// `return = false` at the top of the impl (nir_lower_returns.c
    /// :220-224), ahead of the initializers, which are there already.
    pub(super) fn main_return_flag(&mut self) -> Result<(), PassError> {
        #[cfg(any(test, feature = "host-test"))]
        self.record_const_records();
        if self.ret_flags.as_slice().is_empty() {
            return Ok(());
        }
        self.b.cursor = Cursor::BeforeBlock(self.start);
        self.return_flag(false)
    }

    /// A body's `return` variable.
    fn open_return_flag(&mut self) -> Result<(), PassError> {
        let var = self.temp("return", 1, 0)?;
        self.b.sh.var_mut(var).ty.base = BaseType::Bool;
        self.ret_flags.push(self.arena, var).map_err(oom)
    }

    /// The body `body` of a call (cf.rs [`super::cf::L::Call`]): the
    /// callee's statements, then its constant initializers at its top,
    /// right after the parameters' stores (`nir_lower_variable_initializers`
    /// of the callee before `nir_inline_functions`, gl_nir_linker.c
    /// :147-150).
    pub(super) fn call_body(&mut self, body: u32, list: &[super::cf::L<'a>]) -> Result<(), PassError> {
        /* a call of `main`'s is a piece: the variables made from its
         * parameters' stores ([`Tx::piece_before`]), or from here when it
         * has none, to its end ([`Tx::close_piece`]) */
        let piece = self.region == 0 && !self.pieces.bodies.is_empty();
        if piece && self.pieces.open.is_none_or(|o| o.call != body || o.body.is_some()) {
            self.open_piece(body);
        }
        let (vars_lo, lowerps_lo) = (self.b.sh.next_var_number(), self.lowerps.len());
        /* `nir_lower_returns`' flag, false at the callee's top, before its
         * initializers (nir_lower_returns.c:220-224, `nir_before_impl`
         * after nir_lower_variable_initializers) */
        let flag = super::cf::sets_return(list);
        if flag {
            self.open_return_flag()?;
            self.return_flag(false)?;
            /* the first statement's left-hand side after it */
            self.end_statement()?;
        }
        let top = self.here();
        let before = match top {
            Cursor::BeforeBlock(b) => self.b.sh.cf(self.b.sh.block(b).cf).prev,
            _ => CfId::NONE,
        };
        let consts_lo = self.consts.len();
        let outer = self.region;
        self.region = body + 1;
        let r = self.walk(list);
        self.region = outer;
        if flag {
            self.ret_flags.pop();
        }
        r?;
        let after = self.b.cursor;
        let at = self.moved(top, before);
        self.b.cursor = at;
        self.initializers_of(body + 1)?;
        self.drop_consts(consts_lo, body + 1);
        /* against `at`, not `top`: a body that also ends with an `if` or a
         * loop leaves `after` at `top`, behind the split */
        if after != at {
            self.b.cursor = after;
        }
        if piece {
            /* the `lowerp` statements of the body are forgotten: their
             * instructions go with the piece */
            self.lowerps.truncate(lowerps_lo);
            if let Some(o) = &mut self.pieces.open {
                o.body = Some((vars_lo, self.b.sh.next_var_number()));
            }
            /* a call of nothing after its body ends here */
            if self.pieces.bodies.get(body as usize).is_none_or(|b| b.end <= b.tail) {
                self.close_piece()?;
            }
        }
        Ok(())
    }

    /// The body of the function `region` is finished, its initializers
    /// stored: its `const_temp` records, those of [`Tx::consts`] from `lo`
    /// on, are dropped, and the next body's take their room.
    ///
    /// A record made while the body was walked has the function it was made
    /// in (`Tx::const_temp`, the list's one push): this one, or a call's
    /// inside it, whose own end dropped it already. Only that function's
    /// [`Tx::initializers_of`] reads it, and no place in the list outlives
    /// that call of it. The one count kept over a body is
    /// [`Tx::wrapper_consts`], of the global instructions' records, which
    /// `main` makes and reads: a list no longer than that is left alone.
    fn drop_consts(&mut self, lo: usize, region: u32) {
        if lo < self.wrapper_consts {
            return;
        }
        debug_assert!(
            self.consts.as_slice().iter().skip(lo).all(|c| c.region == region),
            "a finished call's constants hold another function's"
        );
        self.consts.truncate(lo);
    }

    /// [`Shader::const_records`] of this translation, whose walk is over.
    #[cfg(any(test, feature = "host-test"))]
    fn record_const_records(&self) {
        let stage = usize::from(self.m.stage == SHC_STAGE_FRAGMENT);
        let bytes = self.consts.raw().1 * size_of::<Const>();
        for (to, x) in CONST_RECORDS[stage].iter().zip([bytes, self.consts.len()]) {
            to.store(x, core::sync::atomic::Ordering::Relaxed);
        }
    }

    /// A piece starts here: the call `call` of `main`'s
    /// ([`Tx::close_piece`]). One left open (a call whose end the walk did
    /// not meet where the module has it) lowers nothing.
    fn open_piece(&mut self, call: u32) {
        self.b.sh.piece_open();
        self.pieces.open = Some(Open {
            call,
            lo: self.b.sh.next_var_number(),
            from: self.block,
            stmts: self.stmts.len(),
            lowerps: self.lowerps.len(),
            body: None,
        });
    }

    /// `main`'s walk is about to make the value `i`: the first store of a
    /// call's own parameter, ahead of its body, starts the call's piece,
    /// so that the parameters' variables are the piece's.
    pub(super) fn piece_before(&mut self, i: u32) {
        if self.region != 0 || self.pieces.bodies.is_empty() {
            return;
        }
        let Some(&Op::StoreLocal { local, .. }) = self.m.def(ValueId(i)) else { return };
        let Some(&call) = self.pieces.owner.get(local.0 as usize) else { return };
        let ahead = self.pieces.bodies.get(call as usize).is_some_and(|b| (b.start..b.body).contains(&i));
        if ahead && self.pieces.open.is_none_or(|o| o.call != call) {
            self.open_piece(call);
        }
    }

    /// `main`'s walk made the value `i`: the last of a call
    /// ([`Body::end`]: the store of `<name>_retval` from `return_tmp`, or
    /// the last copy back) ends the call's piece.
    pub(super) fn piece_after(&mut self, i: u32) -> Result<(), PassError> {
        let Some(o) = self.pieces.open.filter(|o| o.body.is_some() && self.region == 0) else { return Ok(()) };
        if self.pieces.bodies.get(o.call as usize).is_some_and(|b| b.end == i + 1) {
            self.close_piece()?;
        }
        Ok(())
    }

    /// The open piece, a call of `main`'s, is built: its variables go to
    /// SSA now (lower_vars_to_ssa.rs `lower_closed`), and what they took
    /// of the shader's tables serves what is made next. Every inlined
    /// call's parameters' copies, locals and temporaries otherwise stay as
    /// derefs, loads and stores until the translation ends, which was most
    /// of what dEQP's uniform_api.random.3, .23 and .79 held at the walk's
    /// end.
    ///
    /// The piece's variables are of two kinds. Of those made in the body,
    /// all but a local an instruction outside the call's values names
    /// (`<name>_retval`, which its reader reads later; an argument of
    /// `out` that is `main`'s), by the module ([`Pieces::owner`]). Of those
    /// made around the body, where `main`'s own statements stand (the
    /// arguments' before it, the copies back and `<name>_retval`'s store
    /// after it), only a local every read and store of which is one of
    /// the call's values: its parameters, whose last read is in the body
    /// or a copy back, and `return_tmp`, whose one read is the store of
    /// `<name>_retval` just made. Every other variable made there is
    /// `main`'s (a `lowerp`, a `?:`'s temporary, a `const_temp`), which
    /// the walk may name again, and is left to the whole pass.
    ///
    /// So is the variable of a store the walk still holds
    /// ([`Tx::last_store`], the builder's place, a `lowerp` statement of
    /// `main`'s made in the piece). A statement whose first instruction
    /// goes starts at the next one ([`Tx::stmts`]).
    fn close_piece(&mut self) -> Result<(), PassError> {
        let pieces = &mut self.pieces;
        let Some(Open { call, lo, from, stmts: stmts_lo, lowerps: lowerps_lo, body }) = pieces.open.take() else {
            return Ok(());
        };
        /* a body of no record lowers nothing */
        let hi = if (call as usize) < pieces.bodies.len() { self.b.sh.next_var_number() } else { lo };
        let body = body.map_or((hi, hi), |(a, b)| (a.clamp(lo, hi), b.clamp(lo, hi)));
        /* of the variables made in the body, those left; of those made
         * around it, those not left: each by its creation number, which
         * says when it was made (its place in the table does not) */
        pieces.left.truncate(0);
        for (l, v) in self.locals.iter().enumerate() {
            if v.is_none() || *v == super::GAVE {
                continue;
            }
            let n = self.b.sh.var_number(*v);
            if !(lo..hi).contains(&n) {
                continue;
            }
            let own = pieces.owner.get(l) == Some(&call);
            #[cfg(any(test, feature = "host-test"))]
            let own = own || super::OWN_ALL.load(core::sync::atomic::Ordering::Relaxed);
            let listed = if (body.0..body.1).contains(&n) {
                !own
            } else {
                own && self.roles.get(l).is_some_and(|r| matches!(r, Role::Param | Role::Return))
            };
            if listed {
                pieces.left.push(self.arena, n).map_err(oom)?;
            }
        }
        let held = match self.b.cursor {
            Cursor::AfterInstr(i) | Cursor::BeforeInstr(i) => i,
            _ => InstrId::NONE,
        };
        let last = self.last_store;
        let lowerps = self.lowerps.as_slice().get(lowerps_lo..).unwrap_or(&[]);
        let stmts = self.stmts.as_mut_slice().get_mut(stmts_lo..).unwrap_or(&mut []);
        super::super::lower_vars_to_ssa::lower_closed(
            self.b.sh,
            (lo, hi),
            body,
            from,
            pieces.left.as_slice(),
            &|i| i == held || i == last || lowerps.iter().any(|l| l.holds(i)),
            &mut |i, next| {
                /* a statement that is this instruction alone, at its
                 * block's end, keeps it */
                if next.is_none() && stmts.iter().any(|e| e.2 == i) {
                    return false;
                }
                stmts.iter_mut().filter(|e| e.2 == i).for_each(|e| e.2 = next);
                true
            },
            &mut pieces.room,
        )?;
        self.give_slots(lo)
    }

    /// The variables the piece just closed lowered and no longer names
    /// (`lower_closed`'s table, by creation number from `lo`; empty for a
    /// piece that lowered nothing) give their places in the shader's
    /// table to the variables made next (lower_vars_to_ssa.rs
    /// `give_slots`): of uniform_api.random.23's six thousand variables,
    /// nine in ten are a finished call's.
    ///
    /// A place given away has another variable later, so nothing here may
    /// name it by its place any more. A local's entry is marked
    /// ([`super::GAVE`]): whoever reads it asks for the translation again
    /// without pieces, as a `deref_var` of a lowered variable does. A
    /// variable one of the walk's other tables names keeps its place:
    /// their readers look no mark up, and they are few.
    fn give_slots(&mut self, lo: u32) -> Result<(), PassError> {
        let room = self.pieces.room.as_mut_slice();
        if room.iter().all(|c| c.unnamed().is_none()) {
            return Ok(());
        }
        let sh = &mut *self.b.sh;
        let mut keep = |v: VarId| {
            if v.is_none() {
                return;
            }
            let at = sh.var_number(v).checked_sub(lo).map(|k| k as usize);
            if let Some(c) = at.and_then(|k| room.get_mut(k)) {
                c.keep();
            }
        };
        self.flat.rows().iter().for_each(|r| keep(r.1));
        self.consts.as_slice().iter().for_each(|c| keep(c.var));
        self.record_ctors.as_slice().iter().for_each(|r| keep(r.1));
        self.mat_consts.as_slice().iter().for_each(|r| keep(r.0));
        self.param_mat_consts.as_slice().iter().for_each(|r| keep(r.0));
        self.selected.as_slice().iter().for_each(|r| keep(r.1));
        self.retvals.as_slice().iter().for_each(|r| keep(r.1));
        self.flags.as_slice().iter().for_each(|&v| keep(v));
        self.ret_flags.as_slice().iter().for_each(|&v| keep(v));
        for v in self.uniforms.iter().chain(self.inputs.iter()).chain(self.outputs.iter()) {
            keep(*v);
        }
        for v in self.locals.iter_mut() {
            if v.is_none() || *v == super::GAVE {
                continue;
            }
            let at = sh.var_number(*v).checked_sub(lo).map(|k| k as usize);
            if at.and_then(|k| room.get(k)).is_some_and(|c| c.unnamed().is_some()) {
                *v = super::GAVE;
            }
        }
        super::super::lower_vars_to_ssa::give_slots(sh, room);
        Ok(())
    }

    /// `nir_store_var(return, nir_imm_bool(b))` of the innermost body's
    /// flag (nir_lower_returns.c:220-232): an immediate, no `const_temp`.
    pub(super) fn return_flag(&mut self, b: bool) -> Result<(), PassError> {
        let Some(&var) = self.ret_flags.as_slice().last() else {
            return Err(shape("a return flag outside a call's body"));
        };
        let value = self.b.load_const(1, &[u64::from(b)])?;
        let deref = self.b.deref_var(var)?;
        self.store_deref(deref, value, 1, 1)
    }

    /// The place `top` ([`Tx::here`]) after code was added there; `before`
    /// is the node before its block then. A body that starts with an `if`
    /// or a loop, in a block without instructions, splits the block, and
    /// the half before the node is a new one.
    fn moved(&self, top: Cursor, before: CfId) -> Cursor {
        let Cursor::BeforeBlock(b) = top else { return top };
        let sh = &self.b.sh;
        let mut c = sh.block(b).cf;
        while sh.cf(c).prev != before && !sh.cf(c).prev.is_none() {
            c = sh.cf(c).prev;
        }
        match sh.cf(c).kind {
            CfKind::Block(first) => Cursor::BeforeBlock(first),
            _ => top,
        }
    }

    /// The builder's place as one that code added after it does not move,
    /// but for [`Tx::moved`].
    fn here(&self) -> Cursor {
        match self.b.cursor {
            Cursor::AfterBlock(b) => {
                let last = self.b.sh.block_last_instr(b);
                if last.is_none() {
                    Cursor::BeforeBlock(b)
                } else {
                    Cursor::AfterInstr(last)
                }
            }
            c => c,
        }
    }
}

/// `return b(...)`, the value a function returns (`v`) a built-in's call:
/// ast_to_hir inlines the built-in at once (ast_function.cpp:672-693,
/// `ir_call::generate_inline`), which assigns its body's value to a new
/// temporary `<b>_retval`, and the return reads that variable. GLSL grafts
/// nothing into a return value (opt_tree_grafting.cpp has no
/// `ir_return`), so the variable stays: glsl_to_nir stores the built-in's
/// value in it and `return_tmp` from its read (glsl_to_nir.cpp:870-891),
/// one `mov` more at the `ssa` point than a value made in place. Made for
/// a value of 32 bits as is; a mediump or lowp float's `<b>_retval` is a
/// 16-bit temporary ([`bare_half`]) that lower_precision returns through
/// a 32-bit `lowerp` (lower_precision.cpp:1173-1199), as it does a 16-bit
/// local returned whole.
fn bare_retval(m: &Module<'_>, facts: &Facts<'_>, c: &UserCall<'_>, v: Src) -> bool {
    matches!(m.origin_of(v.val), Some(Origin::Builtin { .. })) && returned_call(m, facts, c, v).is_none()
}

/// The built-in's call `v` the function of the call `c` returns bare
/// ([`bare_retval`]) has a mediump or lowp float value: its `<b>_retval`
/// is stored at 16 bits.
fn bare_half(m: &Module<'_>, facts: &Facts<'_>, c: &UserCall<'_>, v: Src) -> bool {
    bare_retval(m, facts, c, v) && m.prec_of(v.val) == Prec::Medium && !super::int_bool::int_or_bool(m, v.val)
}

/// `return g(x)`: the value `v` the function of the call `c` returns is a
/// call's inside its body, whose `<g>_retval` the return reads; whether
/// that is a 16-bit temporary.
fn returned_call(m: &Module<'_>, facts: &Facts<'_>, c: &UserCall<'_>, v: Src) -> Option<bool> {
    let g = facts
        .calls_of(v.val)
        .map(|k| &m.user_calls[k])
        .filter(|g| c.body <= g.start && g.end <= c.tail)
        .max_by_key(|g| g.end)?;
    Some(g.ret_prec == Prec::Medium && g.ret_ty.scalar == ScalarType::F32)
}

/// The value `v` the function of the call `c` returns into its result slot
/// is a 16-bit variable of GLSL's read whole: returned through a `lowerp`.
fn low_return(m: &Module<'_>, facts: &Facts<'_>, c: &UserCall<'_>, v: Src) -> bool {
    returned_call(m, facts, c, v)
        .unwrap_or_else(|| half_read(m, v, c.ret_ty.comps) || half_ctor(m, v, c.ret_ty) || bare_half(m, facts, c, v))
}
