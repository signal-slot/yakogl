// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The built-in calls: which ones the translation builds ([`ONE_OPCODE`],
//! [`BODIES`], [`origins`]), the plan of each built body ([`calls`]) and
//! the body built at the call from builtins.rs ([`Tx::call`],
//! [`CallSite`]).

/* the scope this code had in the one file: the parent's imports and items */
use super::super::nir_builder::{channel, vec};
use super::int_bool::{self, is_konst};
use super::*;

/// The built-ins whose front-end expansion is one opcode, the opcode of
/// Mesa's body (builtin_functions.cpp: `sin(x)` is `ir_unop_sin`, ...),
/// which glsl_to_nir makes as this translation does (`any` and `all` with
/// the constant of their bodies). A one-lane `dot` is
/// an `fmul` in both (`_dot`, and builtin_call.rs `dot_of`).
pub(in super::super) const ONE_OPCODE: &[&str] = &[
    "sin",
    "cos",
    "exp2",
    "log2",
    "sqrt",
    "inversesqrt",
    "abs",
    "sign",
    "floor",
    "ceil",
    "fract",
    "min",
    "max",
    "dot",
    /* the compares of vectors and `not` (int_bool.rs): `greaterThan(a,
     * b)` is `less(b, a)` as `a > b` is; `any` and `all` are one opcode
     * with a constant (int_bool.rs `Tx::reduction_call`) */
    "lessThan",
    "lessThanEqual",
    "greaterThan",
    "greaterThanEqual",
    "equal",
    "notEqual",
    "not",
    "any",
    "all",
    /* a matrix's columns each one `fmul`: the front end records one call
     * per column (lower.rs), Mesa's body assigns `z[i] = x[i] * y[i]`
     * column by column (builtin_functions.cpp `_matrixCompMult`) */
    "matrixCompMult",
];

/// The call to `name` whose result is `v` is one opcode of the front end's
/// too ([`ONE_OPCODE`]): `abs` and `sign` of an int are not (the IR has no
/// such operation: `max(x, -x)` and `clamp(x, -1, 1)`, builtin_call.rs
/// `integer_common`), so they are bodies of builtins.rs.
pub(super) fn one_opcode(m: &Module<'_>, v: ValueId, name: &str) -> bool {
    ONE_OPCODE.contains(&name) && !(matches!(name, "abs" | "sign") && int_bool::int_or_bool(m, v))
}

/// The built-ins whose Mesa body builtins.rs builds ([`builtins::plan`]
/// takes the overloads): the ones with a file under builtins/.
const BODIES: &[&str] = builtins::NAMES;

/// The module has its origin table, and no call to a built-in whose Mesa
/// body the translation does not build, refused by the built-in's name:
/// its result's value in the table.
pub(super) fn origins(m: &Module<'_>) -> Result<(), PassError> {
    if m.origin.len() != m.instrs.len() || m.splat.len() != m.instrs.len() {
        return Err(shape("no origin table (the front end did not record it, or a pass rebuilt the module)"));
    }
    for (i, o) in m.origin.iter().enumerate() {
        let Origin::Builtin { id, args, .. } = *o else { continue };
        let name = builtin_call::builtin_name(id).unwrap_or("");
        /* a look-up's sampler is an argument too: GLSL does not evaluate
         * it (tex.rs) */
        if one_opcode(m, ValueId(i as u32), name) || tex::LOOK_UPS.contains(&name) {
            continue;
        }
        /* ast_function.cpp:656-665: GLSL evaluates the call, whatever its
         * body */
        let srcs = m.origin_args_of(args);
        if !srcs.is_empty() && srcs.iter().all(|a| constant_expr(m, a.val, 0)) {
            return Err(shape(CONSTANT_CALL));
        }
        if !BODIES.contains(&name) {
            return Err(shape(builtin_shape(name)));
        }
    }
    Ok(())
}

/// The refusal of a call of constant arguments alone: GLSL evaluates it
/// (ast_function.cpp:656-665), which [`glsl_const::fold`] does before the
/// translation ([`shader_of`]); a module it did not see is refused.
const CONSTANT_CALL: &str = "a call of constant arguments alone (GLSL evaluates it; glsl_const::fold did not run)";

/// A call whose body is built ([`calls`]): its result `r`, the body, the
/// result's width, its arguments in `Module::origin_args` and the GLSL
/// width of each.
#[derive(Clone, Copy, Debug)]
pub(super) struct Call {
    pub(super) r: u32,
    pub(super) body: Body,
    pub(super) width: u8,
    pub(super) args: (u32, u8),
    pub(super) widths: [u8; 4],
    /// The arguments the source wrote as a swizzle (`Origin::Builtin`).
    pub(super) swizzled: u8,
}

impl Call {
    /// The body starts with a statement of its own ([`builtins::first`]).
    pub(super) fn has_first(&self) -> bool {
        builtins::has_first(self.body, self.width, self.widths[0])
    }
}

/// The value `v` and what it is made of is constants alone.
pub(super) fn constant_expr(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
    match m.def(v) {
        Some(Op::ConstF32(_) | Op::ConstI32(_)) => true,
        Some(&Op::Alu(a, s)) if depth < 16 => s[..a.arity()].iter().all(|x| constant_expr(m, x.val, depth + 1)),
        _ => false,
    }
}

/// The calls of [`BODIES`]: each one's body planned (builtins.rs
/// [`builtins::plan`]), its expansion's values marked [`Chain::Step`]
/// (never made), the values of its arguments [`Chain::Arg`] (made where
/// the body reads them), and `uses` as Mesa has them: an argument read
/// once by each copy, the expansion's reads gone. In value order, so a
/// call inside another's argument is planned first.
pub(super) fn calls<'a>(
    m: &Module<'_>,
    uses: &mut [u16],
    chain: &mut [Chain],
    arena: &Arena<'a>,
    out: &mut AVec<'a, Call>,
) -> Result<(), PassError> {
    let is_const = |v: ValueId| is_konst(m, v);
    for i in 0..m.instrs.len() {
        let Some(Origin::Builtin { id, args, swizzled, .. }) = m.origin_of(ValueId(i as u32)) else { continue };
        let name = builtin_call::builtin_name(id).unwrap_or("");
        /* a call nothing reads is dropped (statements.rs) */
        if one_opcode(m, ValueId(i as u32), name) || tex::LOOK_UPS.contains(&name) || chain[i] == Chain::Dead {
            continue;
        }
        let srcs = m.origin_args_of(args);
        if srcs.is_empty() || srcs.len() > 4 || srcs.len() != usize::from(args.1) {
            return Err(shape(builtin_shape(name)));
        }
        /* ast_function.cpp:656-665: GLSL evaluates the call */
        if srcs.iter().all(|a| constant_expr(m, a.val, 0)) {
            return Err(shape(CONSTANT_CALL));
        }
        let Some(width) = m.lanes_of(ValueId(i as u32)).filter(|w| (1..=4).contains(w)) else {
            return Err(shape("a built-in's result of no known width"));
        };
        let Some(&Op::Alu(ra, rs)) = m.def(ValueId(i as u32)) else {
            return Err(shape("a built-in's result that is no operation of its expansion"));
        };
        /* the expansion: the Step values the result is made of, down to
         * the arguments and constants */
        let mut steps = [0u32; 64];
        let mut n = 0;
        let mut stack = [ValueId(0); 64];
        let mut sp = 0;
        for x in &rs[..ra.arity()] {
            stack[sp] = x.val;
            sp += 1;
        }
        /* the float overload of a `DOT_WIDE` one has no dot product */
        let mut dot = 1u8;
        while sp > 0 {
            sp -= 1;
            let v = stack[sp];
            if srcs.iter().any(|a| a.val == v) || is_const(v) || steps[..n].contains(&v.0) {
                continue;
            }
            if m.origin_of(v) != Some(Origin::Step) {
                return Err(shape("a built-in's expansion that reads a value other than its arguments"));
            }
            let Some(&Op::Alu(a, s)) = m.def(v) else {
                return Err(shape("a built-in's expansion that reads a value other than its arguments"));
            };
            dot = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                AluOp::Fdot4 => 4,
                _ => dot,
            };
            if n == steps.len() || sp + 3 > stack.len() {
                return Err(shape("a built-in's expansion of more than 64 values"));
            }
            steps[n] = v.0;
            n += 1;
            for x in &s[..a.arity()] {
                stack[sp] = x.val;
                sp += 1;
            }
        }
        /* the GLSL width of each argument: a vector one is the call's
         * (length's, its dot product's); a float one is read in one lane
         * into every lane, a scalar operand in the splat table (a constant:
         * by its swizzle, when the built-in has such an overload) */
        let gw = if builtins::DOT_WIDE.contains(&name) { dot } else { width };
        let of = |v: ValueId| match (int_bool::base_of(m, v), ra) {
            (BaseType::Float, _) => builtins::Of::Float,
            (BaseType::Bool, _) => builtins::Of::Bool,
            (_, AluOp::Umin | AluOp::Umax) => builtins::Of::Uint,
            _ => builtins::Of::Int,
        };
        let none = builtins::Of::Float;
        let mut plan_args =
            [builtins::Arg { width: 0, of: none, konst: None, bits: None, product: false, minmax: false }; 4];
        let mut widths = [0u8; 4];
        for (k, a) in srcs.iter().enumerate() {
            let lanes = &a.swizzle[..usize::from(gw.clamp(1, 4))];
            let one = lanes.iter().all(|&c| c == lanes[0]);
            let scalar = gw == 1
                || (one
                    && ((is_const(a.val) && builtins::takes_float(name)) || m.splat_of(a.val) == Some(Splat::Scalar)));
            let w = if scalar { 1 } else { gw };
            let bits = match m.def(a.val) {
                Some(&Op::ConstI32(b)) => Some(a.swizzle.map(|c| b[c as usize & 3] as u32)),
                _ => None,
            };
            let konst = match m.def(a.val) {
                Some(&Op::ConstF32(bits)) => {
                    let mut f = [0f32; 4];
                    for (c, x) in f.iter_mut().enumerate().take(usize::from(w)) {
                        *x = f32::from_bits(bits[a.swizzle[c] as usize & 3]);
                    }
                    Some(f)
                }
                _ => None,
            };
            let (product, minmax) = match m.def(a.val) {
                Some(&Op::Alu(AluOp::Fmul, _)) => (m.origin_of(a.val) == Some(Origin::Plain), false),
                Some(&Op::Alu(AluOp::Fmin | AluOp::Fmax, _)) => (false, true),
                Some(&Op::Alu(a, _)) if int_bool::int_minmax(a) => (false, true),
                _ => (false, false),
            };
            plan_args[k] = builtins::Arg { width: w, of: of(a.val), konst, bits, product, minmax };
            widths[k] = w;
        }
        /* read by a GLSL product of a constant (`c * normalize(x)`) */
        let scaled = (0..m.instrs.len()).any(|j| match m.instrs[j] {
            Op::Alu(AluOp::Fmul, s) => {
                m.origin_of(ValueId(j as u32)) == Some(Origin::Plain)
                    && (0..2).any(|k| s[k].val.0 as usize == i && is_const(s[1 - k].val))
            }
            _ => false,
        });
        let body = builtins::plan(name, width, &plan_args[..srcs.len()], scaled).map_err(shape)?;
        /* the expansion's reads are gone; its values have no other reader */
        let mut drop = |s: &[Src]| {
            for x in s {
                if let Some(u) = uses.get_mut(x.val.0 as usize) {
                    *u = u.saturating_sub(1);
                }
            }
        };
        drop(&rs[..ra.arity()]);
        for &v in &steps[..n] {
            if let Some(&Op::Alu(a, s)) = m.def(ValueId(v)) {
                drop(&s[..a.arity()]);
            }
        }
        for &v in &steps[..n] {
            if uses[v as usize] != 0 {
                return Err(shape("a value of a built-in's expansion read outside the call"));
            }
            chain[v as usize] = Chain::Step;
        }
        /* each copy of an argument reads it once (a value passed twice is
         * one) */
        for (k, a) in srcs.iter().enumerate() {
            if is_const(a.val) || chain[a.val.0 as usize] == (Chain::Arg { call: i as u32, k: k as u8 }) {
                continue;
            }
            if srcs[..k].iter().any(|b| b.val == a.val) {
                continue;
            }
            if uses[a.val.0 as usize] != 0 {
                return Err(shape("an argument of a built-in read outside the call"));
            }
            uses[a.val.0 as usize] = 1;
            let mut ops = [0u32; 8];
            let n = mark_arg(m, uses, chain, out.as_slice(), a.val, (i as u32, k as u8), &body, &mut ops)?;
            for &r in &ops[..n] {
                let Some(Origin::Builtin { args, .. }) = m.origin_of(ValueId(r)) else { continue };
                let width = m.lanes_of(ValueId(r)).unwrap_or(1);
                out.push(arena, Call { r, body: Body::Opcode, width, args, widths: [0; 4], swizzled: 0 })
                    .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
            }
        }
        out.push(arena, Call { r: i as u32, body, width, args, widths, swizzled })
            .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    }
    Ok(())
}

/// Mark the values of argument `k` of the call at `call` of `body`, from `v`
/// down: [`Chain::Arg`]. A call inside it keeps its own arguments (planned
/// before, [`calls`]); a value of it read elsewhere too is refused (GLSL's
/// argument is a tree, copied whole).
///
/// A built-in of one opcode is a call too. Where the body makes the calls of
/// this argument statements of their own ([`builtins::holds_calls`]:
/// `length(max(d, 0.0))`), its operands are its own arguments, and it is
/// given in `ops` for a [`Call`] of its own; how many are. Elsewhere tree
/// grafting moves it back to where it stands, and it is an operation.
#[allow(clippy::too_many_arguments)]
fn mark_arg(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    done: &[Call],
    v: ValueId,
    (call, k): (u32, u8),
    body: &Body,
    ops: &mut [u32; 8],
) -> Result<usize, PassError> {
    let statements = builtins::holds_calls(*body, usize::from(k));
    let outer = call;
    let mut n = 0;
    let mut stack = [(ValueId(0), call, k); 64];
    stack[0].0 = v;
    let mut sp = 1;
    while sp > 0 {
        sp -= 1;
        let (w, mut call, k) = stack[sp];
        let i = w.0 as usize;
        if chain[i] != Chain::No {
            return Err(shape("a built-in's argument inside another construct (a matrix product or a call)"));
        }
        chain[i] = Chain::Arg { call, k };
        if done.iter().any(|c| c.r == w.0) {
            continue;
        }
        /* a matrix product: flattened ahead of the statement, the copy
         * reads its flattening_tmp (matrix.rs `mat_vec_chains`) */
        if m.origin_of(w) == Some(Origin::MatVec) {
            continue;
        }
        /* `u[i]`: its index is evaluated with it, wherever it is copied */
        if let Some(&Op::LoadUniformIdx { index, .. }) = m.def(w) {
            let x = index.val;
            if !is_konst(m, x) && uses[x.0 as usize] == 1 && chain[x.0 as usize] == Chain::No {
                if sp == stack.len() {
                    return Err(shape("a built-in's argument of more than 64 values"));
                }
                stack[sp] = (x, call, k);
                sp += 1;
            }
            continue;
        }
        let Some(&Op::Alu(a, s)) = m.def(w) else { continue };
        /* an opcode inside another one's operand is grafted there */
        let own = statements && call == outer && matches!(m.origin_of(w), Some(Origin::Builtin { .. }));
        if own {
            *ops.get_mut(n).ok_or(shape("a built-in's argument of more than 8 calls"))? = w.0;
            n += 1;
            call = w.0;
        }
        for (o, x) in s[..a.arity()].iter().enumerate() {
            if is_konst(m, x.val) {
                continue;
            }
            if uses[x.val.0 as usize] != 1 {
                return Err(shape("a built-in's argument with a shared value"));
            }
            if sp == stack.len() {
                return Err(shape("a built-in's argument of more than 64 values"));
            }
            stack[sp] = (x.val, call, if own { o as u8 } else { k });
            sp += 1;
        }
    }
    Ok(n)
}

/// The refusal of a call to the built-in `name` whose body is not built.
fn builtin_shape(name: &str) -> &'static str {
    macro_rules! named {
        ($($n:literal),* $(,)?) => {
            match name {
                $($n => concat!("a call to ", $n, " (Mesa's body is not translated yet, S10c)"),)*
                _ => "a call to a built-in outside GLSL ES 1.00's float library (S10c)",
            }
        };
    }
    named!(
        "radians",
        "degrees",
        "tan",
        "asin",
        "acos",
        "atan",
        "pow",
        "exp",
        "log",
        "mod",
        "clamp",
        "mix",
        "step",
        "smoothstep",
        "length",
        "distance",
        "cross",
        "normalize",
        "faceforward",
        "reflect",
        "refract",
        "matrixCompMult",
        "lessThan",
        "lessThanEqual",
        "greaterThan",
        "greaterThanEqual",
        "equal",
        "notEqual",
        "any",
        "all",
        "not",
        "dFdx",
        "dFdy",
        "fwidth",
        "texture2D",
        "texture2DProj",
        "texture2DLod",
        "texture2DProjLod",
        "textureCube",
        "textureCubeLod",
    )
}

/// The built-ins and look-ups in an argument that a later block's call takes
/// (`step(clamp(x, 0.0, 1.0), f(y))`, `f` a function with an `if`): the
/// `<name>_retval` is assigned in the block that ends between them, and
/// do_tree_grafting stays inside a block, so each is a statement at its own
/// place ([`Tx::instr`]), not one ahead of the call ([`Tx::retval_args`]).
/// The end of a block that a built-in's own `if` makes is not looked at
/// here ([`super::cf::ends_a_block`]): that `if` is made with the call.
pub(super) fn arguments_of_a_later_block<'a>(
    m: &Module<'_>,
    chain: &[Chain],
    steps: &[super::cf::Step],
    arena: &Arena<'a>,
) -> Result<&'a [u32], PassError> {
    use super::cf::Step;
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let mut out = AVec::new();
    let block = arena.alloc_filled(m.instrs.len(), u32::MAX).map_err(oom)?;
    let mut n = 0;
    let mut own_if = false;
    for s in steps {
        match *s {
            Step::Instr(i) => {
                block[i as usize] = n;
                own_if = super::cf::ends_a_block(m, ValueId(i));
            }
            Step::Edge => {
                n += u32::from(!own_if);
                own_if = false;
            }
            Step::Folded | Step::Pick(_) => {}
        }
    }
    for (x, c) in chain.iter().enumerate() {
        let Chain::Arg { call, .. } = *c else { continue };
        let (from, to) = (block[x], block[call as usize]);
        if from < to && to != u32::MAX && super::glsl_ir::is_built_in(m, ValueId(x as u32)) {
            out.push(arena, x as u32).map_err(oom)?;
        }
    }
    // SAFETY: `block` was made here and `out` holds plain numbers.
    unsafe { arena.give_back(block) };
    Ok(out.into_slice())
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The body of the call `c` (builtins.rs), built here: its value. Where
    /// its expression starts is the value's first instruction (a
    /// statement of its own, smoothstep's, goes before the caller's).
    pub(super) fn call(&mut self, c: Call) -> Result<DefId, PassError> {
        if !self.argued.as_slice().contains(&c.r) {
            self.own_arguments(c)?;
        }
        let mark = self.mark(self.b.cursor);
        /* a lowered call's clamp reads its bounds through `f2fmp`, which
         * GLSL's saturate rule does not see (precision.rs) */
        let body =
            match c.body {
                Body::Clamp(
                    builtins::clamp::Kind::Sat | builtins::clamp::Kind::SatMin | builtins::clamp::Kind::SatMax,
                ) if self.medium(ValueId(c.r)) => Body::Clamp(builtins::clamp::Kind::MinMax),
                b => b,
            };
        let mut site = CallSite { t: self, c, mark };
        let v = builtins::build(&mut site, body, c.width)?;
        let mark = site.mark;
        if v.width != c.width {
            return Err(shape("a built-in's body of another width than its result"));
        }
        let def = if v.src.swizzle[..usize::from(v.width)].iter().enumerate().all(|(i, &l)| l as usize == i)
            && self.b.sh.def(v.src.def).comps == v.width
        {
            v.src.def
        } else {
            self.swizzle(v.src, v.width)?
        };
        self.first[c.r as usize] = self.made_since(mark);
        Ok(def)
    }

    /// The built-in calls and the look-ups inside an argument of `c` that the
    /// body reads more than once, or inside its `if` only, each made as a
    /// statement of its own before `c`'s body, and their `<name>_retval`s.
    /// GLSL makes every call a statement before the one that reads it,
    /// whose value is a read of its `<name>_retval` (ast_function.cpp
    /// `generate_call`); the inlining copies the argument where the body
    /// reads the parameter (opt_function_inlining.cpp:124-125), so the
    /// retval is read as often as the parameter, and do_tree_grafting
    /// moves it there only when that is once and outside an `if`
    /// (opt_tree_grafting.cpp; [`Tx::remake`] makes such a call at the
    /// read). `refract(i, n, distance(a, b))`: distance's statements come
    /// before refract's `n_dot_i`, which reads no eta.
    pub(super) fn retval_args(&mut self, c: Call) -> Result<(), PassError> {
        let m = self.m;
        for (k, a) in m.origin_args_of(c.args).iter().enumerate() {
            /* read once, a call stays a statement of its own when a block
             * ends between it and `c` (`refract` itself ends one); one that a
             * `lowerp` takes is made in that assignment ([`Tx::lowerp_args`]) */
            let each = builtins::holds_calls(c.body, k) && !super::lowerp_args::takes_lowerp(m, &c, k);
            self.retvals_where(*a, &|x| each || (x..c.r).any(|y| super::cf::ends_a_block(m, ValueId(y))))?;
        }
        Ok(())
    }

    /// The value `v` is a built-in with a body of its own, or a look-up.
    pub(super) fn is_call(&self, v: ValueId) -> bool {
        self.calls.iter().any(|c| c.r == v.0) || matches!(self.m.def(v), Some(Op::Tex { .. } | Op::TexSize { .. }))
    }

    /// The statements of the arguments of the built-in or look-up `v`, made
    /// here, ahead of the assignment that reads `v` and of that one's matrix
    /// products (`texture2D(s, refract(t, n, e)) + vec4(m * w, ..)`), and the
    /// same of an argument that is made in `v`'s own tree.
    pub(super) fn arguments_ahead(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        if let Some(c) = self.calls.iter().find(|c| c.r == v.0).copied() {
            self.own_arguments(c)?;
        } else {
            let l = *self.looks.iter().find(|l| l.r == v.0).ok_or(shape("a look-up that was not planned"))?;
            for (k, a) in m.origin_args_of(l.args).iter().enumerate() {
                let each = l.reads_twice() && k == 0;
                self.retvals_where(*a, &|x| each || (x..v.0).any(|y| super::cf::ends_a_block(m, ValueId(y))))?;
            }
            self.nested_ahead(l.args)?;
        }
        self.argued.push(self.arena, v.0).map_err(|_| PassError::Mali(MaliError::OutOfScratch))
    }

    /// The statements of the call `c`'s arguments, then its `lowerp`
    /// assignments, which come after all of them: `refract(normalize(a),
    /// normalize(abs(b)), e)` at 32 bits, `a` and `b` at 16, computes
    /// `abs(b)` ahead of both.
    fn own_arguments(&mut self, c: Call) -> Result<(), PassError> {
        self.retval_args(c)?;
        self.nested_ahead(c.args)?;
        self.lowerp_args(c)?;
        self.first_statement(c)
    }

    /// The first statement of the call `c`'s body ([`builtins::first`]),
    /// the matrix products it reads before it: GLSL leaves both where the
    /// call is and moves only the body's value to its reader.
    /// `vec4(distance(m * a, b), h.x, distance(m * c, d), 1.0)` makes both
    /// `p` ahead of the lanes.
    fn first_statement(&mut self, c: Call) -> Result<(), PassError> {
        let held = |t: &Self| {
            t.holder.rows().iter().any(|r| {
                let k = r.0 as usize;
                r.1 .0 == c.r && matches!(t.chain[k], Chain::Root(_)) && t.flat(k).is_none()
            })
        };
        if !c.has_first() {
            return Ok(());
        }
        if held(self) {
            let at = self.statement_start();
            let was = self.b.cursor;
            let unmade = self.same_place(was, at);
            self.b.cursor = at;
            self.held_products(ValueId(c.r))?;
            if !unmade {
                self.b.cursor = was;
            }
        }
        let mark = self.mark(self.b.cursor);
        let var = builtins::first(&mut CallSite { t: self, c, mark }, c.body, c.width)?;
        if let Some(var) = var {
            self.firsts.push(self.arena, (c.r, var)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        }
        Ok(())
    }

    /// [`Tx::arguments_ahead`] of the calls in the arguments `args` that are
    /// no statement of their own.
    fn nested_ahead(&mut self, args: (u32, u8)) -> Result<(), PassError> {
        for a in self.m.origin_args_of(args) {
            let (found, n) = self.calls_of(*a)?;
            for &x in &found[..n] {
                let made = self.retvals.as_slice().iter().any(|e| e.0 == x);
                if !made && !self.argued.as_slice().contains(&x) {
                    self.arguments_ahead(ValueId(x))?;
                }
            }
        }
        Ok(())
    }

    /// The calls of the argument `a`'s tree, each made as a statement
    /// before the current one ([`Tx::retval_statement`]), in the source's
    /// order. A call inside one of them is not of the tree: that one takes
    /// its own arguments.
    pub(super) fn retvals_of(&mut self, a: Src) -> Result<(), PassError> {
        self.retvals_where(a, &|_| true)
    }

    /// [`Tx::retvals_of`], of those calls that `stays` names.
    fn retvals_where(&mut self, a: Src, stays: &dyn Fn(u32) -> bool) -> Result<(), PassError> {
        let (found, n) = self.calls_of(a)?;
        for &x in found[..n].iter().filter(|&&x| stays(x)) {
            if self.ahead.contains(&x) && self.retvals.as_slice().iter().any(|e| e.0 == x) {
                continue;
            }
            self.retval_statement(x)?;
        }
        Ok(())
    }

    /// The calls and look-ups of the argument `a`'s tree in the source's
    /// order, not those inside one of them; how many.
    fn calls_of(&self, a: Src) -> Result<([u32; 8], usize), PassError> {
        let mut found = [0u32; 8];
        let mut n = 0;
        let mut stack = [a.val; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let w = stack[sp];
            if self.calls.iter().any(|x| x.r == w.0)
                || matches!(self.m.def(w), Some(Op::Tex { .. } | Op::TexSize { .. }))
            {
                if !found[..n].contains(&w.0) {
                    if n == found.len() {
                        return Err(shape("a built-in's argument of more than 8 calls"));
                    }
                    found[n] = w.0;
                    n += 1;
                }
                continue;
            }
            if matches!(self.chain[w.0 as usize], Chain::Root(_)) {
                continue;
            }
            if let Some((srcs, count)) = self.arg_operands(w) {
                for x in &srcs[..count] {
                    if sp == stack.len() {
                        return Err(shape("a built-in's argument of more than 64 values"));
                    }
                    stack[sp] = x.val;
                    sp += 1;
                }
            }
        }
        found[..n].sort_unstable();
        Ok((found, n))
    }

    /// The call at `x` made before the current statement and assigned to
    /// its `<name>_retval` ([`Tx::retval_args`]); [`Tx::remake`] reads
    /// the variable.
    fn retval_statement(&mut self, x: u32) -> Result<(), PassError> {
        /* after the previous statement, as `Site::temp` places one */
        self.retval_statement_at(x, self.statement_start())
    }

    /// [`Tx::retval_statement`] at the place `at`.
    pub(super) fn retval_statement_at(&mut self, x: u32, at: Cursor) -> Result<(), PassError> {
        let i = x as usize;
        let Some(Origin::Builtin { id, .. }) = self.m.origin_of(ValueId(x)) else {
            return Err(shape("a built-in's call of no origin"));
        };
        let name = builtin_call::builtin_name(id).ok_or(shape("a built-in of no name"))?;
        let mut full = [0u8; 40];
        let tail = b"_retval";
        if name.len() + tail.len() > full.len() {
            return Err(shape("a built-in of a long name"));
        }
        full[..name.len()].copy_from_slice(name.as_bytes());
        full[name.len()..name.len() + tail.len()].copy_from_slice(tail);
        let text = core::str::from_utf8(&full[..name.len() + tail.len()]).map_err(|_| shape("a built-in's name"))?;
        let text = self.arena.alloc_str(text).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        let was = self.b.cursor;
        let unmade = self.same_place(was, at);
        self.b.cursor = at;
        self.held_products(ValueId(x))?;
        let chain = self.chain[i];
        self.chain[i] = Chain::No;
        self.vals[i] = Val::NONE;
        self.first[i] = InstrId::NONE;
        let r = self.instr(ValueId(x));
        self.chain[i] = chain;
        r?;
        let made = self.vals[i].def;
        let d = self.b.sh.def(made);
        let (comps, bits) = (d.comps, d.bits);
        let (base, precision) = if bits == 16 {
            (BaseType::Float16, 2)
        } else {
            (int_bool::base_of(self.m, ValueId(x)), super::vars::HIGHP)
        };
        let var = self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type::vec(base, comps),
            precision,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name: text,
        })?;
        /* the assignment's left-hand side first (glsl_to_nir.cpp
         * `visit(ir_assignment *)`), before the call's own tree */
        let first = self.first[i];
        let deref = if first.is_none() {
            self.b.deref_var(var)?
        } else {
            let (d, _) = self.at(Cursor::BeforeInstr(first), |t| Ok(t.b.deref_var(var)?))?;
            d
        };
        self.store_deref(deref, made, comps, (1 << comps) - 1)?;
        self.end_statement()?;
        if !unmade {
            self.b.cursor = was;
        }
        match self.retvals.as_mut_slice().iter_mut().find(|e| e.0 == x) {
            Some(e) => e.1 = var,
            None => self.retvals.push(self.arena, (x, var)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?,
        }
        Ok(())
    }

    /// What the value `w` of an argument reads that is evaluated with it: an
    /// operation's operands, the index of `u[i]` when it is this argument's
    /// alone ([`mark_arg`]), or a grafted right-hand side's in it
    /// (glsl_ir.rs `own_index`). How many of them there are.
    fn arg_operands(&self, w: ValueId) -> Option<([Src; 3], usize)> {
        match self.m.def(w) {
            Some(&Op::LoadUniformIdx { index, .. })
                if matches!(self.chain[index.val.0 as usize], Chain::Arg { .. } | Chain::Graft(_)) =>
            {
                Some(([index; 3], 1))
            }
            Some(&Op::Alu(a, srcs)) => Some((srcs, a.arity())),
            _ => None,
        }
    }

    /// The operands `srcs` of a call of one opcode ([`Body::Opcode`]), its
    /// arguments, made ahead of the operation.
    pub(super) fn opcode_operands(&mut self, srcs: &[Src]) -> Result<(), PassError> {
        for x in srcs {
            if !is_konst(self.m, x.val) {
                self.remake(x.val)?;
            }
        }
        Ok(())
    }

    /// The value `i` read here from the temporary `var` that holds it.
    pub(super) fn read_temporary(&mut self, i: usize, var: VarId) -> Result<(), PassError> {
        if var.is_none() {
            return Err(shape("a matrix product read ahead of its flattening_tmp"));
        }
        let at = self.mark(self.b.cursor);
        let comps = self.b.sh.var(var).ty.vec;
        let d = self.b.deref_var(var)?;
        self.vals[i] = Val { def: self.load_deref(d, comps)?, swz: [0, 1, 2, 3] };
        self.first[i] = self.made_since(at);
        Ok(())
    }

    /// The matrix products in the right-hand side of the grafted local's
    /// store `s`, and of the locals grafted into it, read here
    /// ([`Tx::remake`]'s `flattening_tmp`).
    fn read_products(&mut self, s: usize) -> Result<(), PassError> {
        let m = self.m;
        let mut stack = [ValueId(0); 64];
        let mut sp = 0;
        let mut seen = [0u32; 64];
        let mut n = 0;
        if let Op::StoreLocal { src, .. } = m.instrs[s] {
            stack[0] = src.val;
            sp = 1;
        }
        while sp > 0 {
            sp -= 1;
            let w = stack[sp];
            if seen[..n].contains(&w.0) {
                continue;
            }
            if n == seen.len() {
                return Err(shape("a grafted right-hand side of more than 64 values"));
            }
            seen[n] = w.0;
            n += 1;
            let operands = if matches!(self.chain[w.0 as usize], Chain::Root(_)) {
                self.read_temporary(w.0 as usize, self.flat(w.0 as usize))?;
                None
            } else if self.calls.iter().any(|c| c.r == w.0) {
                /* its arguments are copies of their own */
                None
            } else if let Chain::GraftRead(st) = self.chain[w.0 as usize] {
                match m.instrs[st as usize] {
                    Op::StoreLocal { src, .. } => Some(([src; 3], 1)),
                    _ => None,
                }
            } else {
                self.arg_operands(w)
            };
            if let Some((srcs, count)) = operands {
                /* the first operand is read first */
                for x in srcs[..count].iter().rev() {
                    if sp == stack.len() {
                        return Err(shape("a grafted right-hand side of more than 64 values"));
                    }
                    stack[sp] = x.val;
                    sp += 1;
                }
            }
        }
        Ok(())
    }

    /// The values of the argument expression at `v` made again, in their
    /// order (GLSL reads a copy of the argument where the body reads the
    /// parameter, opt_function_inlining.cpp:229-247): each value of it
    /// through [`Tx::instr`], a call inside it with its own body.
    pub(super) fn remake(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let mut tree = [0u32; 64];
        let mut n = 0;
        let mut stack = [v; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let w = stack[sp];
            if matches!(m.def(w), Some(Op::ConstF32(_))) || tree[..n].contains(&w.0) {
                continue;
            }
            if n == tree.len() {
                return Err(shape("a built-in's argument of more than 64 values"));
            }
            tree[n] = w.0;
            n += 1;
            if self.calls.iter().any(|c| c.r == w.0) || matches!(self.chain[w.0 as usize], Chain::Root(_)) {
                continue;
            }
            if let Some((srcs, count)) = self.arg_operands(w) {
                for x in &srcs[..count] {
                    if sp == stack.len() {
                        return Err(shape("a built-in's argument of more than 64 values"));
                    }
                    stack[sp] = x.val;
                    sp += 1;
                }
            }
        }
        tree[..n].sort_unstable();
        for &w in &tree[..n] {
            let i = w as usize;
            let was = self.chain[i];
            /* a matrix product, flattened ahead of the statement
             * ([`Tx::held_products`]): each copy of the argument reads the
             * flattening_tmp in its own place. The statement's own read is
             * no use to a copy in a statement ahead of it
             * ([`Tx::retval_statement`]): it comes later */
            if matches!(was, Chain::Root(_)) {
                self.read_temporary(i, self.flat(i))?;
                continue;
            }
            /* a call made before the body ([`Tx::retval_args`]): a read
             * of its `<name>_retval` */
            if let Some(&(_, var)) = self.retvals.as_slice().iter().find(|e| e.0 == w) {
                self.read_temporary(i, var)?;
                continue;
            }
            /* a grafted local's read inside a look-up's or a built-in
             * body's argument (glsl_ir.rs `grafts`): its right-hand side */
            let graft = match m.def(ValueId(w)) {
                Some(&Op::LoadLocal { local, index: None, .. }) if matches!(was, Chain::Arg { .. }) => {
                    (0..m.instrs.len()).find(|&s| {
                        self.chain[s] == Chain::GraftStore
                            && matches!(m.instrs[s], Op::StoreLocal { local: l, .. } if l == local)
                    })
                }
                _ => None,
            };
            let at = self.mark(self.b.cursor);
            if let Some(s) = graft {
                self.read_products(s)?;
            }
            self.chain[i] = graft.map_or(Chain::No, |s| Chain::GraftRead(s as u32));
            self.vals[i] = Val::NONE;
            self.first[i] = InstrId::NONE;
            let r = self.instr(ValueId(w));
            self.chain[i] = was;
            r?;
            if graft.is_some() {
                /* the products' reads are the first of it */
                self.first[i] = self.made_since(at);
            }
        }
        Ok(())
    }
}

/// A call's body being built ([`Tx::call`]): builtins.rs reads the
/// parameters, makes the constants and operations, through it.
struct CallSite<'t, 'm, 's, 'r, 'a> {
    t: &'t mut Tx<'m, 's, 'r, 'a>,
    c: Call,
    /// The instruction before the call's expression ([`Site::expression`]).
    mark: InstrId,
}

impl Site for CallSite<'_, '_, '_, '_, '_> {
    fn param(&mut self, k: usize) -> Result<builtins::Val, PassError> {
        let t = &mut *self.t;
        let a = *t.m.origin_args_of(self.c.args).get(k).ok_or(shape("a built-in's argument"))?;
        let width = self.c.widths[k];
        let lanes = &a.swizzle[..usize::from(width.clamp(1, 4))];
        let src = match t.m.def(a.val) {
            /* `vec3(2.2)`, a vector constant that the front end reads in
             * one lane: every overload with a float here takes it as one
             * ([`builtins::takes_float`]) */
            Some(Op::ConstF32(b)) if width > 1 && lanes.iter().all(|&c| c == lanes[0]) => {
                let mut values = [u64::from(b[usize::from(lanes[0] & 3)]); 4];
                AluSrc::from(t.constant_read(BaseType::Float, &mut values[..lanes.len()])?)
            }
            _ if is_konst(t.m, a.val) => t.src(a, width)?,
            _ => {
                t.remake(a.val)?;
                t.src(a, width)?
            }
        };
        let swizzled = self.c.swizzled >> k & 1 != 0;
        let src = t.param_src_of(ValueId(self.c.r), a, width, src, swizzled)?;
        Ok(builtins::Val { src, width })
    }

    fn imm(&mut self, x: f32) -> Result<builtins::Val, PassError> {
        self.imm_vec(x, 1)
    }

    fn imm_vec(&mut self, x: f32, comps: u8) -> Result<builtins::Val, PassError> {
        let t = &mut *self.t;
        /* a lowered body's constant is fp16 (precision.rs) */
        let mut value = [u64::from(x.to_bits()); 4];
        let value = &mut value[..usize::from(comps.clamp(1, 4))];
        let base = if t.medium(ValueId(self.c.r)) {
            Tx::half_constant(value);
            BaseType::Float16
        } else {
            BaseType::Float
        };
        let var = t.const_temp(base, value)?;
        let d = t.b.deref_var(var)?;
        Ok(builtins::Val { src: AluSrc::from(t.load_deref(d, comps)?), width: comps })
    }

    fn nir_imm(&mut self, x: f64, like: builtins::Val) -> Result<builtins::Val, PassError> {
        let b = &mut self.t.b;
        let bits = b.sh.def(like.src.def).bits;
        /* nir_imm_floatN_t: the double as a float, then as a half */
        let def = super::super::io_vs::imm_float_n(b, x as f32, bits)?;
        Ok(builtins::Val { src: AluSrc::from(def), width: 1 })
    }

    fn alu(&mut self, op: NirOp, ctrl: u8, comps: u8, srcs: &[AluSrc]) -> Result<DefId, PassError> {
        let b = &mut self.t.b;
        b.fp_math_ctrl = ctrl;
        let out = b.alu_comps(op, comps, srcs);
        b.fp_math_ctrl = fp::FAST_MATH;
        Ok(out?)
    }

    fn derivative(&mut self, y: bool, v: builtins::Val) -> Result<builtins::Val, PassError> {
        let t = &mut *self.t;
        let n = usize::from(v.width);
        let whole = t.b.sh.def(v.src.def).comps == v.width
            && v.src.swizzle[..n].iter().enumerate().all(|(i, &c)| usize::from(c) == i);
        let x = if whole { v.src.def } else { t.swizzle(v.src, v.width)? };
        let bits = t.b.sh.def(x).bits;
        let op = if y { NirIntrinsic::Ddy } else { NirIntrinsic::Ddx };
        let ix = [Ix::Set(NirIndex::FpMathCtrl, i32::from(fp::FAST_MATH))];
        let mut lanes = [DefId::NONE; 4];
        for (c, l) in lanes.iter_mut().enumerate().take(n) {
            let x = channel(&mut t.b, x, c as u8)?;
            *l = t.b.intrinsic(op, 1, bits, &[x], &ix)?;
        }
        let def = if n == 1 { lanes[0] } else { vec(&mut t.b, &lanes[..n])? };
        Ok(builtins::Val { src: AluSrc::from(def), width: v.width })
    }

    fn swizzle(&mut self, v: builtins::Val, lanes: &[u8]) -> Result<builtins::Val, PassError> {
        let mut swz = [0u8; 4];
        for (x, &l) in swz.iter_mut().zip(lanes) {
            *x = v.src.swizzle[usize::from(l)];
        }
        let n = lanes.len() as u8;
        let def = self.t.swizzle(AluSrc::swz(v.src.def, &swz[..lanes.len()]), n)?;
        Ok(builtins::Val { src: AluSrc::from(def), width: n })
    }

    fn temp(
        &mut self,
        comps: u8,
        rhs: impl FnOnce(&mut Self) -> Result<builtins::Val, PassError>,
    ) -> Result<VarId, PassError> {
        /* made ahead already ([`Tx::first_statement`]) */
        if let Some(&(_, var)) = self.t.firsts.as_slice().iter().find(|f| f.0 == self.c.r) {
            return Ok(var);
        }
        /* before the caller's statement: after the previous one, as
         * Tx::lhs places a left-hand side */
        let at = self.t.statement_start();
        let was = self.t.b.cursor;
        let unmade = self.t.same_place(was, at);
        self.t.b.cursor = at;
        let var = if self.t.medium(ValueId(self.c.r)) {
            self.t.half_temp("compiler_temp", comps)?
        } else {
            self.t.temp("compiler_temp", comps, 0)?
        };
        let deref = self.t.b.deref_var(var)?;
        let v = rhs(self)?;
        if v.width != comps {
            return Err(shape("a built-in's temporary of another width than its value"));
        }
        let t = &mut *self.t;
        let value = t.swizzle(v.src, comps)?;
        t.store_deref(deref, value, comps, (1 << comps) - 1)?;
        t.end_statement()?;
        if !unmade {
            t.b.cursor = was;
        }
        Ok(var)
    }

    fn temp_lanes(
        &mut self,
        comps: u8,
        mut lane: impl FnMut(&mut Self, u8) -> Result<builtins::Val, PassError>,
    ) -> Result<VarId, PassError> {
        /* made ahead already ([`Tx::first_statement`]) */
        if let Some(&(_, var)) = self.t.firsts.as_slice().iter().find(|f| f.0 == self.c.r) {
            return Ok(var);
        }
        /* before the caller's statement, as [`Site::temp`] */
        let at = self.t.statement_start();
        let was = self.t.b.cursor;
        let unmade = self.t.same_place(was, at);
        self.t.b.cursor = at;
        let var = if self.t.medium(ValueId(self.c.r)) {
            self.t.half_temp("compiler_temp", comps)?
        } else {
            self.t.temp("compiler_temp", comps, 0)?
        };
        for i in 0..comps {
            let deref = self.t.b.deref_var(var)?;
            let v = lane(self, i)?;
            if v.width != 1 {
                return Err(shape("a built-in's lane of another width than a float"));
            }
            let t = &mut *self.t;
            /* glsl_to_nir spreads the written lane's value over the
             * variable's width (glsl_to_nir.cpp:1921-1947) */
            let value = t.swizzle(AluSrc::swz(v.src.def, &[v.src.swizzle[0]; 4][..usize::from(comps)]), comps)?;
            t.store_deref(deref, value, comps, 1 << i)?;
            t.end_statement()?;
        }
        if !unmade {
            self.t.b.cursor = was;
        }
        Ok(var)
    }

    fn branch(
        &mut self,
        name: &'static str,
        comps: u8,
        cond: impl FnOnce(&mut Self) -> Result<builtins::Val, PassError>,
        then_: impl FnOnce(&mut Self) -> Result<builtins::Val, PassError>,
        else_: impl FnOnce(&mut Self) -> Result<builtins::Val, PassError>,
    ) -> Result<VarId, PassError> {
        /* before the caller's statement, as `temp` */
        let at = self.t.statement_start();
        let was = self.t.b.cursor;
        let unmade = self.t.same_place(was, at);
        self.t.b.cursor = at;
        let var = if self.t.medium(ValueId(self.c.r)) {
            self.t.half_temp(name, comps)?
        } else {
            self.t.temp(name, comps, 0)?
        };
        let c = cond(self)?;
        let t = &mut *self.t;
        let c =
            if c.src.swizzle[0] == 0 && t.b.sh.def(c.src.def).comps == 1 { c.src.def } else { t.swizzle(c.src, 1)? };
        let old = match t.b.cursor {
            Cursor::BeforeBlock(b) | Cursor::AfterBlock(b) => b,
            Cursor::BeforeInstr(i) | Cursor::AfterInstr(i) => t.b.sh.instr(i).block,
        };
        let nif = t.b.push_if(c)?;
        t.split_head(old, nif);
        t.enter();
        let deref = self.t.b.deref_var(var)?;
        let v = then_(self)?;
        self.assign(deref, v, comps)?;
        self.t.b.push_else(nif);
        self.t.enter();
        let deref = self.t.b.deref_var(var)?;
        let v = else_(self)?;
        self.assign(deref, v, comps)?;
        let t = &mut *self.t;
        t.b.pop_if(nif);
        t.enter();
        if !unmade {
            t.b.cursor = was;
        }
        Ok(var)
    }

    fn read(&mut self, var: VarId) -> Result<builtins::Val, PassError> {
        let t = &mut *self.t;
        let comps = t.b.sh.var(var).ty.vec;
        let d = t.b.deref_var(var)?;
        Ok(builtins::Val { src: AluSrc::from(t.load_deref(d, comps)?), width: comps })
    }

    fn expression(&mut self) {
        self.mark = self.t.mark(self.t.b.cursor);
    }

    fn lowered(&self) -> bool {
        self.t.medium(ValueId(self.c.r))
    }

    fn arg_width(&self, k: usize) -> u8 {
        self.c.widths.get(k).copied().unwrap_or(1)
    }

    fn converted(&self, v: builtins::Val) -> bool {
        let sh = &self.t.b.sh;
        matches!(
            sh.instr(sh.def_instr(v.src.def)).kind,
            Kind::Alu { op: NirOp::F2fmp | NirOp::F2f32 | NirOp::F2f16, .. }
        )
    }

    fn nir_imm_sign(&mut self, like: builtins::Val, rest: bool) -> Result<builtins::Val, PassError> {
        let b = &mut self.t.b;
        let bits = b.sh.def(like.src.def).bits;
        let sign = 1u64 << (bits - 1);
        let def = b.imm(bits, if rest { sign - 1 } else { sign })?;
        Ok(builtins::Val { src: AluSrc::from(def), width: 1 })
    }
}

impl Tx<'_, '_, '_, '_> {
    /// A built-in's `if` ([`Site::branch`]) goes before the caller's
    /// statement, ahead of what that statement made already (a look-up's
    /// sampler `deref_var`, `texture2D(m0, refract(.., u).st ..)`), so the
    /// insertion splits the block `old` there and the instructions before
    /// the `if` move to a new block in front (cf_edit.rs
    /// `split_block_before_instr`, as Mesa's split_block_before_instr):
    /// the head of `old`'s list is that block now. [`Tx::start`] and the
    /// declarations placed at that head or after an instruction that moved
    /// ([`Tx::decls`]) follow it, as nir_lower_variable_initializers reads
    /// `nir_start_block` when it runs ([`Tx::initializers`]).
    fn split_head(&mut self, old: BlockId, nif: super::super::CfId) {
        let Cursor::AfterBlock(front) = self.b.sh.before_cf_node(nif) else { return };
        if front == old {
            return;
        }
        if self.start == old {
            self.start = front;
        }
        let sh = &self.b.sh;
        for d in self.decls.as_mut_slice() {
            if d.1 == old && (d.2.is_none() || sh.instr(d.2).block == front) {
                d.1 = front;
            }
        }
    }
}

impl CallSite<'_, '_, '_, '_, '_> {
    /// One branch's assignment of `v` to the return variable at `deref`.
    fn assign(&mut self, deref: DefId, v: builtins::Val, comps: u8) -> Result<(), PassError> {
        if v.width != comps {
            return Err(shape("a built-in's branch of another width than its return variable"));
        }
        let t = &mut *self.t;
        let value = t.swizzle(v.src, comps)?;
        t.store_deref(deref, value, comps, (1 << comps) - 1)?;
        t.end_statement()
    }
}
