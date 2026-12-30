// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2010-2015 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_expression_operation.py (the C expressions of the
//    float operations)
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_constant_expression.cpp (dot_f)
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the bodies of mod, clamp, dot,
//    length, normalize and reflect)
// Upstream-Copyright: Copyright (C) 2010-2015 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The constants Mesa's GLSL front end evaluates before NIR, on the front
//! end's module (docs/notes/mali-shader-nir.md, section 4.2 and question
//! Q1; step S10d).
//!
//! `ast_to_hir` evaluates an expression where the language makes it a
//! constant, and nowhere else (paths under `src/compiler/glsl/` of Mesa
//! 26.2.1):
//!
//! - each argument of a call (a texture look-up's too) or a constructor
//!   that is a constant expression is that constant (`process_parameters`,
//!   ast_function.cpp:60-64; a constructor's, :2442-2448);
//! - a call to a built-in whose arguments are all constant is evaluated,
//!   its body run on them (ast_function.cpp:656-665,
//!   `ir_function_signature::constant_expression_value`,
//!   ir_constant_expression.cpp:1170-1240); a constructor of constants is
//!   one constant (ast_function.cpp:2452-2453);
//! - a `const` variable's initializer is the folded constant
//!   (ast_to_hir.cpp:4841-4873), and any declaration's initializer that is
//!   a constant expression is also the variable's constant initializer
//!   (:4904), which nir_lower_variable_initializers stores at the top of
//!   the function.
//!
//! An operator is not evaluated: `x * -2.0` is `ir_binop_mul` of
//! `ir_unop_neg` of the literal (the parser makes `-2.0` a unary minus of
//! `2.0`, and `ast_neg` builds the `ir_expression`, ast_to_hir.cpp:1504-1513,
//! without a fold), and no GLSL pass of `do_common_optimization`
//! (glsl_parser_extras.cpp:2597-2612) folds constants; NIR folds it later
//! (`nir_opt_constant_folding`). [`fold`] rewrites the module where GLSL
//! evaluates (a folded value becomes `ConstF32`, its operands that nothing
//! else reads too, so the translation makes none of them); the translation
//! builds every other operation of constants as it builds any operation.
//!
//! The value is GLSL's own, bit for bit: each float operation is the C
//! expression of ir_expression_operation.py on `float` (an IEEE single
//! operation, rounded once; `core`'s `f32` arithmetic is the same on the
//! host and on the device), `floorf`, `ceilf` and `sqrtf` exact
//! (`fmath`). The functions Mesa takes from the host's libm (`sinf`,
//! `cosf`, `exp2f`, `log2f`, `expf`, `logf`, `powf`, `asinf`, `acosf`,
//! `atanf`, `atan2f`) are glibc 2.44's own, bit for bit (fold_libm.rs). A
//! NaN result is refused (its bits are the host's); an infinite or
//! subnormal one is kept, as Mesa's `ir_constant` keeps it
//! (ir_constant_expression.cpp:689-870 stores the C result as it is, and
//! glsl_to_nir its bits).
//!
//! An int's and a bool's operations and the conversions are computed on
//! the bits (from_ir/int_bool.rs `constant_value`), and a folded int or
//! bool value is a `ConstI32` or `ConstBool` (`const_op`).

use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::builtin_call;
use crate::shaderc::online::fmath;
use crate::shaderc::online::ir::{AluOp, MatRhs, Module, Op, Origin, Prec, Splat, Src, ValueId};

use super::super::MaliError;
use super::fold_libm;
use super::glsl_const_builtins as builtins;
use super::PassError;

/// The pass name of a refusal here.
pub const PASS: &str = "glsl_const";

/// What GLSL's `constant_expression_value` makes of one value.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum K {
    /// No constant expression.
    No,
    /// A constant expression, its lanes as float bits (past the value's
    /// width, zero).
    Yes([u32; 4]),
    /// A constant expression whose value is not computed here: the
    /// refusal, raised where GLSL evaluates it.
    Refused(&'static str),
}

impl K {
    /// A constant expression, evaluated or not.
    pub(super) fn is_const(self) -> bool {
        self != K::No
    }

    /// The value where GLSL evaluates it: `None` for no constant
    /// expression, the refusal for one not computed here.
    fn needed(self) -> Result<Option<[u32; 4]>, PassError> {
        match self {
            K::No => Ok(None),
            K::Yes(b) => Ok(Some(b)),
            K::Refused(what) => Err(shape(what)),
        }
    }
}

fn shape(what: &'static str) -> PassError {
    PassError::Refused { pass: PASS, shape: what }
}

/// The lanes of value `v`: the exact width where the front end recorded
/// one (`Module::lanes`), else its width table's.
fn width(m: &Module<'_>, v: ValueId) -> usize {
    usize::from(m.lanes_of(v).unwrap_or_else(|| m.comps_of(v)).clamp(1, 4))
}

/// What the module does with each of its locals, found in one walk of the
/// instructions ([`Locals::of`]): the evaluation below asks it at every
/// read of a local, and a walk of the module at each made a link's time
/// the square of the program's length.
pub(super) struct Locals<'a> {
    of: &'a [LocalUse],
    /// By instruction, a store's or a load's: the next one to the same
    /// local, [`NONE`] none.
    next: &'a [u32],
}

/// One local of [`Locals`].
#[derive(Clone, Copy)]
struct LocalUse {
    /// The first store that is its `const` initializer.
    init: u32,
    /// The first and the last store.
    first: u32,
    last: u32,
    stores: u32,
    /// The first and the last load.
    first_read: u32,
    last_read: u32,
    reads: u32,
}

const NONE: u32 = u32::MAX;

impl<'a> Locals<'a> {
    pub(super) fn of(m: &Module<'_>, arena: &Arena<'a>) -> Result<Self, PassError> {
        let oom = |_| PassError::Mali(MaliError::OutOfScratch);
        let none =
            LocalUse { init: NONE, first: NONE, last: NONE, stores: 0, first_read: NONE, last_read: NONE, reads: 0 };
        let of = arena.alloc_filled(m.locals.len(), none).map_err(oom)?;
        let next = arena.alloc_filled(m.instrs.len(), NONE).map_err(oom)?;
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::StoreLocal { local, index, .. } => {
                    let Some(l) = of.get_mut(local.0 as usize) else { continue };
                    l.stores += 1;
                    if l.first == NONE {
                        l.first = i as u32;
                    } else {
                        next[l.last as usize] = i as u32;
                    }
                    l.last = i as u32;
                    let konst = matches!(
                        m.origin_of(ValueId(i as u32)),
                        Some(
                            Origin::Init { konst: true }
                                | Origin::GlobalInit { konst: true }
                                | Origin::Column { konst: true, .. }
                                | Origin::Whole { konst: true, .. },
                        )
                    );
                    if konst && index.is_none() && l.init == NONE {
                        l.init = i as u32;
                    }
                }
                Op::LoadLocal { local, .. } => {
                    if let Some(l) = of.get_mut(local.0 as usize) {
                        l.reads += 1;
                        if l.first_read == NONE {
                            l.first_read = i as u32;
                        } else {
                            next[l.last_read as usize] = i as u32;
                        }
                        l.last_read = i as u32;
                    }
                }
                _ => {}
            }
        }
        Ok(Locals { of, next })
    }

    /// Give the tables back to `arena`, the latest first.
    pub(super) fn release(self, arena: &Arena<'a>) {
        // SAFETY: the tables are this value's alone (private, and handed
        // out through borrows of it only), and it is consumed.
        unsafe {
            arena.give_back(self.next);
            arena.give_back(self.of);
        }
    }

    /// The local's `const` initializer: the store recorded
    /// `Origin::Init { konst: true }`, a `const` global's
    /// (`Origin::GlobalInit { konst: true }`), the column's of a `const`
    /// matrix (`Origin::Column { konst: true }`, from_ir/mat_ctor.rs), or the
    /// slot's of a `const` structure (`Origin::Whole { konst: true }`,
    /// from_ir/aggregates.rs).
    fn const_init(&self, m: &Module<'_>, local: u32) -> Option<Src> {
        match m.instrs.get(self.of.get(local as usize)?.init as usize) {
            Some(&Op::StoreLocal { src, .. }) => Some(src),
            _ => None,
        }
    }

    /// The store whose right-hand side `do_tree_grafting` moves to the read
    /// `v` when it is a constant expression (opt_tree_grafting.cpp:389-395): a
    /// local of `main` (no global) written whole once before `v`, read once.
    /// A constant reads no variable, so no assignment between them stops it.
    fn grafted_store(&self, m: &Module<'_>, v: ValueId) -> Option<Src> {
        let Some(&Op::LoadLocal { local, index: None, .. }) = m.def(v) else { return None };
        let l = self.of.get(local.0 as usize)?;
        if local.0 < u32::from(m.global_locals) || l.stores != 1 || l.reads != 1 || l.first >= v.0 {
            return None;
        }
        let Some(&Op::StoreLocal { index: None, src, write_mask, .. }) = m.instrs.get(l.first as usize) else {
            return None;
        };
        let full = (1u8 << m.locals.get(local.0 as usize)?.ty.comps.clamp(1, 4)) - 1;
        (write_mask & full == full).then_some(src)
    }

    /// The stores to the local, in order.
    pub(super) fn stores(&self, local: u32) -> impl Iterator<Item = usize> + '_ {
        self.from(self.of.get(local as usize).map_or(NONE, |l| l.first))
    }

    /// The loads of the local, in order.
    pub(super) fn loads(&self, local: u32) -> impl Iterator<Item = usize> + '_ {
        self.from(self.of.get(local as usize).map_or(NONE, |l| l.first_read))
    }

    fn from(&self, first: u32) -> impl Iterator<Item = usize> + '_ {
        core::iter::successors(Some(first), |&i| self.next.get(i as usize).copied())
            .take_while(|&i| i != NONE)
            .map(|i| i as usize)
    }
}

/// [`K`] of every value of `m`: in value order, again while a value read
/// one made after it. The result is all that stays allocated.
pub(super) fn evaluate<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a mut [K], PassError> {
    evaluate_with(m, arena, false)
}

/// [`evaluate`] as GLSL's passes after `do_tree_grafting` see the values
/// (`do_common_optimization` grafts before `do_algebraic`,
/// glsl_parser_extras.cpp:2601-2605): the read of a local GLSL grafts is
/// its right-hand side ([`Locals::grafted_store`]).
pub(super) fn evaluate_grafted<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a mut [K], PassError> {
    evaluate_with(m, arena, true)
}

fn evaluate_with<'a>(m: &Module<'_>, arena: &Arena<'a>, grafted: bool) -> Result<&'a mut [K], PassError> {
    let table = || arena.alloc_filled(m.instrs.len(), K::No).map_err(|_| PassError::Mali(MaliError::OutOfScratch));
    /* the result lies under the work, which goes back above it */
    let k = table()?;
    let locals = Locals::of(m, arena)?;
    /* the grafts come after ast_to_hir: a constructor is a constant where
     * its arguments were constants before them ([`value`]) */
    if grafted {
        let base = table()?;
        fixpoint(m, &locals, None, base);
        fixpoint(m, &locals, Some(base), k);
        // SAFETY: `base` was made here, and `k` holds plain values.
        unsafe { arena.give_back(&*base) };
    } else {
        fixpoint(m, &locals, None, k);
    }
    locals.release(arena);
    Ok(k)
}

/// [`K`] of every value of `m` into `k`, which is [`K::No`] throughout.
fn fixpoint(m: &Module<'_>, locals: &Locals<'_>, base: Option<&[K]>, k: &mut [K]) {
    /* GLSL's passes (`glsl::passes_nir`'s rebalance and reassociation)
     * can make a value read one made after it: again until nothing
     * changes, each round computing at least one more value */
    loop {
        let mut changed = false;
        for i in 0..m.instrs.len() {
            let x = value(m, locals, k, ValueId(i as u32), base);
            changed |= x != k[i];
            k[i] = x;
        }
        if !changed {
            return;
        }
    }
}

/// The lanes of the source `s` (through its swizzle) where it is a
/// constant expression.
fn lanes(k: &[K], s: Src) -> Result<[f32; 4], K> {
    match k.get(s.val.0 as usize).copied().unwrap_or(K::No) {
        K::Yes(b) => Ok(s.swizzle.map(|c| f32::from_bits(b[c as usize & 3]))),
        other => Err(other),
    }
}

/// The lanes of the source `s` (through its swizzle) where it is a
/// constant expression, as bits: an int's or a bool's
/// (from_ir/int_bool.rs) as well as a float's.
fn raw(k: &[K], s: Src) -> Result<[u32; 4], K> {
    match k.get(s.val.0 as usize).copied().unwrap_or(K::No) {
        K::Yes(b) => Ok(s.swizzle.map(|c| b[c as usize & 3])),
        other => Err(other),
    }
}

/// The value `v` is an int or a bool (from_ir/int_bool.rs).
fn int_or_bool(m: &Module<'_>, v: ValueId) -> bool {
    super::from_ir::int_or_bool(m, v)
}

/// [`K`] of `v`, its operands' known.
fn value(m: &Module<'_>, locals: &Locals<'_>, k: &[K], v: ValueId, base: Option<&[K]>) -> K {
    let grafted = base.is_some();
    let w = width(m, v);
    let done = |r: [f32; 4]| {
        let mut b = [0u32; 4];
        for c in 0..w {
            if r[c].is_nan() {
                return K::Refused("a constant expression whose value is NaN (Mesa stores the host's NaN bits)");
            }
            b[c] = r[c].to_bits();
        }
        K::Yes(b)
    };
    /* an int's or a bool's lanes are its bits; a float's are refused
     * when NaN */
    let done_raw = |b: [u32; 4]| if int_or_bool(m, v) { K::Yes(b) } else { done(b.map(f32::from_bits)) };
    match m.def(v) {
        Some(&Op::ConstF32(b)) => K::Yes(b),
        Some(&Op::ConstI32(b)) => K::Yes(b.map(|x| x as u32)),
        Some(&Op::ConstBool(b)) => K::Yes(b.map(u32::from)),
        /* a constructor's: the constant its arguments make when they are
         * all constant (ast_function.cpp:2452-2453) */
        Some(&Op::LoadLocal { local, index: None, comps })
            if m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()) =>
        {
            /* after the grafts ([`evaluate_grafted`]): ast_to_hir folded
             * the constructor where its arguments were constant expressions
             * (ast_function.cpp:2452-2453); else it is its `vec_ctor`
             * variable, written lane by lane, whose read is no constant
             * expression (`vec4(n, ..)` of a local `n` grafted later) */
            if let Some(b) = base {
                return b.get(v.0 as usize).copied().unwrap_or(K::No);
            }
            let mut r = [None::<u32>; 4];
            for i in locals.stores(local.0).take_while(|&i| i < v.0 as usize) {
                let Op::StoreLocal { index, src, write_mask, .. } = m.instrs[i] else { continue };
                if index.is_some() {
                    return K::No;
                }
                let x = match raw(k, src) {
                    Ok(x) => x,
                    Err(other) => return other,
                };
                for (c, lane) in r.iter_mut().enumerate() {
                    if write_mask >> c & 1 != 0 {
                        *lane = Some(x[c]);
                    }
                }
            }
            if r[..usize::from(comps.clamp(1, 4))].iter().any(Option::is_none) {
                return K::No;
            }
            done_raw(r.map(|x| x.unwrap_or(0)))
        }
        /* a `const` variable's read: its value (ir_constant_expression.cpp
         * :920-944, the variable's constant_value) */
        Some(&Op::LoadLocal { local, index: None, .. }) => match locals.const_init(m, local.0) {
            Some(s) if s.val.0 < v.0 => match raw(k, s) {
                Ok(r) => done_raw(r),
                Err(other) => other,
            },
            /* a grafted local's read, where GLSL's passes after the
             * grafting see it ([`evaluate_grafted`]) */
            _ => match locals.grafted_store(m, v).filter(|_| grafted) {
                Some(s) => raw(k, s).map_or(K::No, done_raw),
                None => K::No,
            },
        },
        Some(&Op::Alu(a, s)) => {
            let origin = match m.origin_of(v).unwrap_or(Origin::Plain) {
                /* a constructor's argument is its own operation
                 * (from_ir/statements.rs); one whose origin was lost is not
                 * evaluated */
                Origin::CtorArg { lost: false } => Origin::Plain,
                /* a division GLSL evaluates with the constructor
                 * (ast_function.cpp:2442-2453): `a / b` of the divisor the
                 * source had, as any division of constants here */
                Origin::CtorDiv { literal } => Origin::Div { literal },
                Origin::CtorArg { lost: true } => {
                    return K::Refused(
                        "a constructor's argument whose own origin the table lost (a matrix product, ++ or --)",
                    )
                }
                o => o,
            };
            match origin {
                /* a step of a built-in's expansion: no GLSL value */
                Origin::Step => return K::No,
                /* a vector relational built-in (lessThan .. notEqual, any,
                 * all, not; builtin_functions.cpp's bodies of one operation
                 * of ints or bools) is the compare or the logic the front
                 * end made of it, its operands in the built-in's order
                 * (greaterThan's exchanged as its `less` is): evaluated
                 * below as the operator is (from_ir/int_bool.rs
                 * `constant_value`) */
                Origin::Builtin { id, .. } if vector_relational(builtin_call::builtin_name(id).unwrap_or("")) => {}
                Origin::Builtin { id, args, .. } => {
                    let srcs = m.origin_args_of(args);
                    /* a column of matrixCompMult, all its columns constant
                     * (glsl_const_builtins.rs) */
                    if builtin_call::builtin_name(id) == Some("matrixCompMult") {
                        if let Some(other) = srcs.iter().map(|a| k[a.val.0 as usize]).find(|x| !matches!(x, K::Yes(_)))
                        {
                            return other;
                        }
                        return match builtins::matrix_comp_mult(m, v, w, &|s| lanes(k, s)) {
                            Some(Ok(r)) => done(r),
                            Some(Err(other)) => other,
                            None => K::Refused(constant_call("matrixCompMult")),
                        };
                    }
                    let name = builtin_call::builtin_name(id).unwrap_or("");
                    /* mix with a bool or a bvec: `csel(a, y, x)`, each lane
                     * bit for bit (ir_expression_operation.py, csel) */
                    if let (AluOp::Bcsel, "mix", &[x, y, c]) = (a, name, srcs) {
                        let (c, y, x) = match (raw(k, c), raw(k, y), raw(k, x)) {
                            (Ok(c), Ok(y), Ok(x)) => (c, y, x),
                            (Err(other), ..) | (_, Err(other), _) | (.., Err(other)) => return other,
                        };
                        return done_raw(core::array::from_fn(|i| if c[i] != 0 { y[i] } else { x[i] }));
                    }
                    if int_or_bool(m, v) {
                        let mut x = [[0u32; 4]; 4];
                        for (j, a) in srcs.iter().enumerate().take(4) {
                            match raw(k, *a) {
                                Ok(r) => x[j] = r,
                                Err(other) => return other,
                            }
                        }
                        return int_call(a, name, &x[..srcs.len().min(4)], w);
                    }
                    let mut x = [[0f32; 4]; 4];
                    for (j, a) in srcs.iter().enumerate().take(4) {
                        match lanes(k, *a) {
                            Ok(r) => x[j] = r,
                            Err(other) => return other,
                        }
                    }
                    return match call(m, v, name, &x[..srcs.len().min(4)], w) {
                        Ok(r) => done(r),
                        Err(what) => K::Refused(what),
                    };
                }
                _ => {}
            }
            /* an operation of ints or bools, or a conversion
             * (from_ir/int_bool.rs) */
            let mut si = s;
            if (origin, a) == (Origin::Sub, AluOp::Iadd) {
                si[1] = through(m, si[1]);
            }
            if let Some(r) = super::from_ir::constant_value(a, &si, origin, w, &|x| raw(k, x)) {
                return r;
            }
            /* a `?:` of a constant condition and operands of no side
             * effect: GLSL's value is the operand the condition's first
             * lane chooses (ast_to_hir.cpp:1973-1978, `result =
             * cond_val->value.b[0] ? op[1] : op[2]`), bit for bit, an
             * int's or a bool's as well as a float's */
            if let (AluOp::Bcsel, Origin::Select { .. }) = (a, origin) {
                let c = match raw(k, s[0]) {
                    Ok(c) => c,
                    Err(other) => return other,
                };
                return match raw(k, if c[0] != 0 { s[1] } else { s[2] }) {
                    Ok(r) => done_raw(r),
                    Err(other) => other,
                };
            }
            /* a term of a matrix product (from_ir's `mat_times_column`,
             * Mesa's order: the `fmul` of column 1, the `ffma` of column 0,
             * then of columns 2 up): GLSL's value of the whole product is
             * the mul template of ir_expression_operation.py, each lane a
             * sum from 0.0 of the products in column order, each product
             * and each sum rounded to `float` (no fusion) */
            if origin == Origin::MatVec {
                return mat_term(m, k, a, s, w).map_or_else(|other| other, done);
            }
            /* the operands GLSL's operation reads: through the front
             * end's negation of a subtraction and reciprocal of a
             * division, or the divisor the table kept */
            let mut s = s;
            let op = match (origin, a) {
                (Origin::Sub, AluOp::Fadd) => {
                    s[1] = through(m, s[1]);
                    Glsl::Sub
                }
                (Origin::Div { literal: None }, AluOp::Fmul) => {
                    s[1] = through(m, s[1]);
                    Glsl::Div
                }
                (Origin::Div { literal: Some(j) }, AluOp::Fmul) => {
                    let Some(d) = m.origin_args.get(j as usize) else { return K::No };
                    s[1] = Src { val: d.val, swizzle: s[1].swizzle.map(|c| d.swizzle[c as usize & 3]) };
                    Glsl::Div
                }
                /* a `?:`: GLSL's value of it (from_ir/cf.rs builds the if) */
                (Origin::Plain | Origin::Select { .. }, _) => Glsl::Op(a),
                /* `++` or `--`: GLSL's `x + 1.0` or `x - 1.0`
                 * (ast_to_hir.cpp:1358-1373), the IR's `x + 1.0` or
                 * `x + -1.0`, the same IEEE sum */
                (Origin::IncDec, AluOp::Fadd) => Glsl::Op(a),
                _ => Glsl::Lost,
            };
            let mut x = [[0f32; 4]; 3];
            for j in 0..a.arity() {
                match lanes(k, s[j]) {
                    Ok(r) => x[j] = r,
                    Err(other) => return other,
                }
            }
            match operation(op, &x, w) {
                Ok(r) => done(r),
                Err(what) => K::Refused(what),
            }
        }
        _ => K::No,
    }
}

/// The source `s`, which reads the front end's `fneg` of a subtraction or
/// `frcp` of a division, as a read of that operation's own operand.
fn through(m: &Module<'_>, s: Src) -> Src {
    let Some(&Op::Alu(_, [x, ..])) = m.def(s.val) else { return s };
    Src { val: x.val, swizzle: s.swizzle.map(|c| x.swizzle[c as usize & 3]) }
}

/// The value of the matrix product's term `a(s)` of `w` lanes
/// (`Origin::MatVec`), as GLSL's sum so far (ir_expression_operation.py's
/// mul template: `data.f[i+n*j] += op0[i+n*k] * op1[k+m*j]` for k up from
/// 0, from a zeroed `data`). The IR's `fmul` is column 1's product, a step
/// of no GLSL value of its own; the `ffma` that reads it adds column 0's:
/// `(0.0 + p0) + p1`; each later `ffma` adds its column's product to the
/// sum. A term whose vector is itself a matrix product's (`m1 * m2 * v`,
/// which the IR builds as `m1 * (m2 * v)`, GLSL as `(m1 * m2) * v`) is
/// refused.
fn mat_term(m: &Module<'_>, k: &[K], a: AluOp, s: [Src; 3], w: usize) -> Result<[f32; 4], K> {
    const LOST: K =
        K::Refused("a constant expression of an operation the IR does not keep (a matrix product, ++ or --)");
    let mat_vec = |v: ValueId| m.origin_of(v) == Some(Origin::MatVec);
    let (p, q) = (lanes(k, s[0])?, lanes(k, s[1])?);
    if mat_vec(s[1].val) {
        return Err(LOST);
    }
    let mut r = [0f32; 4];
    match a {
        AluOp::Fmul => {
            for c in 0..w {
                r[c] = p[c] * q[c];
            }
        }
        AluOp::Ffma => {
            let acc = lanes(k, s[2])?;
            let first = mat_vec(s[2].val) && matches!(m.def(s[2].val), Some(Op::Alu(AluOp::Fmul, _)));
            for c in 0..w {
                let t = p[c] * q[c];
                r[c] = if first { (0.0 + t) + acc[c] } else { acc[c] + t };
            }
        }
        _ => return Err(LOST),
    }
    Ok(r)
}

/// `MIN2` and `MAX2` (src/util/macros.h:381-384), which the GLSL folder's
/// `min` and `max` are (ir_expression_operation.py:722-723).
fn min2(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}

fn max2(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}

/// `dot_f` (ir_constant_expression.cpp:45-54): a sum from `0`, product by
/// product, each rounded to `float`.
fn dot_f(a: &[f32; 4], b: &[f32; 4], n: usize) -> f32 {
    let mut r = 0.0f32;
    for c in 0..n {
        r += a[c] * b[c];
    }
    r
}

/// `sign` (ir_expression_operation.py:451): `float((x > 0) - (x < 0))`, so
/// `+0.0` for either zero and for NaN.
fn sign(x: f32) -> f32 {
    f32::from(u8::from(x > 0.0)) - f32::from(u8::from(x < 0.0))
}

/// A GLSL operation the IR's operation stands for.
#[derive(Clone, Copy)]
enum Glsl {
    /// The IR's own (`Origin::Plain`).
    Op(AluOp),
    /// `a - b` (`Origin::Sub`), of `a` and `b`.
    Sub,
    /// `a / b` (`Origin::Div`), of `a` and `b`.
    Div,
    /// One the IR does not keep (a matrix product's term, `++`, `--`).
    Lost,
}

/// The GLSL operation `op` on the lanes of its operands, as
/// ir_expression_operation.py's C expression on `float`.
fn operation(op: Glsl, x: &[[f32; 4]; 3], w: usize) -> Result<[f32; 4], &'static str> {
    let mut r = [0f32; 4];
    let lane = |f: &dyn Fn(f32, f32) -> f32| {
        let mut r = [0f32; 4];
        for c in 0..w {
            r[c] = f(x[0][c], x[1][c]);
        }
        r
    };
    let op = match op {
        Glsl::Sub => return Ok(lane(&|a, b| a - b)),
        Glsl::Div => return Ok(lane(&|a, b| a / b)),
        Glsl::Op(op) => op,
        Glsl::Lost => {
            return Err("a constant expression of an operation the IR does not keep (a matrix product, ++ or --)")
        }
    };
    match op {
        AluOp::Fneg => return Ok(lane(&|a, _| -a)),
        AluOp::Fadd => return Ok(lane(&|a, b| a + b)),
        AluOp::Fmul => return Ok(lane(&|a, b| a * b)),
        AluOp::Fabs => return Ok(lane(&|a, _| a.abs())),
        AluOp::Fsign => return Ok(lane(&|a, _| sign(a))),
        AluOp::Ffloor => return Ok(lane(&|a, _| fmath::floor(a))),
        AluOp::Fceil => return Ok(lane(&|a, _| fmath::ceil(a))),
        AluOp::Ffract => return Ok(lane(&|a, _| a - fmath::floor(a))),
        AluOp::Fsqrt => return Ok(lane(&|a, _| fmath::sqrt(a))),
        AluOp::Frsq => return Ok(lane(&|a, _| 1.0 / fmath::sqrt(a))),
        AluOp::Fmin => return Ok(lane(&|a, b| min2(a, b))),
        AluOp::Fmax => return Ok(lane(&|a, b| max2(a, b))),
        AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 => {
            let n = match op {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                _ => 4,
            };
            r[0] = dot_f(&x[0], &x[1], n);
        }
        _ => return Err("a constant expression of an operation not evaluated here (a front-end fusion or reciprocal)"),
    }
    Ok(r)
}

/// A call to the built-in `name` of ints or uints on constants (`x`, each
/// argument's bits over the result's `w` lanes), `a` the front end's
/// operation of the result, which tells an int's from a uint's: the C
/// expressions of ir_expression_operation.py (`ir_unop_abs`, `sign`,
/// `ir_binop_min`, `max`).
fn int_call(a: AluOp, name: &str, x: &[[u32; 4]], w: usize) -> K {
    let uint = matches!(a, AluOp::Umin | AluOp::Umax);
    let min = |p: u32, q: u32| if uint { p.min(q) } else { (p as i32).min(q as i32) as u32 };
    let max = |p: u32, q: u32| if uint { p.max(q) } else { (p as i32).max(q as i32) as u32 };
    let mut r = [0u32; 4];
    for (c, r) in r.iter_mut().enumerate().take(w) {
        *r = match (name, x) {
            ("abs", [x]) => (x[c] as i32).wrapping_abs() as u32,
            ("sign", [x]) => (x[c] as i32).signum() as u32,
            ("min", [x, y]) => min(x[c], y[c]),
            ("max", [x, y]) => max(x[c], y[c]),
            ("clamp", [x, lo, hi]) => min(max(x[c], lo[c]), hi[c]),
            _ => return K::Refused(constant_call(name)),
        };
    }
    K::Yes(r)
}

/// A call to the built-in `name` on constants (`x`, each argument's lanes
/// over the result's `w`, a float argument broadcast), its Mesa body run as
/// `ir_function_signature::constant_expression_value` runs it.
fn call(m: &Module<'_>, v: ValueId, name: &str, x: &[[f32; 4]], w: usize) -> Result<[f32; 4], &'static str> {
    let mut r = [0f32; 4];
    let each = |f: &dyn Fn(&[f32]) -> f32| {
        let mut r = [0f32; 4];
        for c in 0..w {
            let mut a = [0f32; 4];
            for (j, xj) in x.iter().enumerate() {
                a[j] = xj[c];
            }
            r[c] = f(&a[..x.len()]);
        }
        r
    };
    /* builtin_functions.cpp's bodies of one operation (UNOP, BINOP) */
    let unop = |op: AluOp| operation(Glsl::Op(op), &[x.first().copied().unwrap_or_default(), [0.0; 4], [0.0; 4]], w);
    match (name, x.len()) {
        ("abs", 1) => unop(AluOp::Fabs),
        ("sign", 1) => unop(AluOp::Fsign),
        ("floor", 1) => unop(AluOp::Ffloor),
        ("ceil", 1) => unop(AluOp::Fceil),
        ("fract", 1) => unop(AluOp::Ffract),
        ("sqrt", 1) => unop(AluOp::Fsqrt),
        ("inversesqrt", 1) => unop(AluOp::Frsq),
        ("min", 2) => Ok(each(&|a| min2(a[0], a[1]))),
        ("max", 2) => Ok(each(&|a| max2(a[0], a[1]))),
        /* `ir_binop_mod` (builtin_functions.cpp:6673-6677):
         * `x - y * floorf(x / y)` (ir_expression_operation.py:689) */
        ("mod", 2) => Ok(each(&|a| a[0] - a[1] * fmath::floor(a[0] / a[1]))),
        /* `min(max(x, minVal), maxVal)` (:6709-6720, ir_builder.cpp) */
        ("clamp", 3) => Ok(each(&|a| min2(max2(a[0], a[1]), a[2]))),
        /* a float's `dot` is a multiplication (builtin_functions.cpp
         * :7150-7157); a vector's `dot_f` of the IR's width */
        ("dot", 2) => {
            r[0] = match dot_width(m, v) {
                Some(1) => x[0][0] * x[1][0],
                Some(n) => dot_f(&x[0], &x[1], n),
                None => return Err("a constant call to dot of no known width"),
            };
            Ok(r)
        }
        /* `sqrt(dot(x, x))` (:7121-7129) */
        ("length", 1) => {
            let d = match m.def(v) {
                Some(&Op::Alu(AluOp::Fsqrt, [d, ..])) => dot_width(m, d.val),
                _ => None,
            };
            r[0] = match d {
                Some(1) => fmath::sqrt(x[0][0] * x[0][0]),
                Some(n) => fmath::sqrt(dot_f(&x[0], &x[0], n)),
                None => return Err("a constant call to length of no known width"),
            };
            Ok(r)
        }
        /* a vector's `x * rsq(dot(x, x))`, a float's `sign(x)`
         * (:7176-7187) */
        ("normalize", 1) if w == 1 => unop(AluOp::Fsign),
        ("normalize", 1) => {
            let q = 1.0 / fmath::sqrt(dot_f(&x[0], &x[0], w));
            Ok(each(&|a| a[0] * q))
        }
        /* `I - 2.0 * (dot(N, I) * N)` (:7217-7227) */
        ("reflect", 2) => {
            let d = if w == 1 { x[1][0] * x[0][0] } else { dot_f(&x[1], &x[0], w) };
            Ok(each(&|a| a[0] - 2.0 * (d * a[1])))
        }
        /* a float's `abs(p0 - p1)`; a vector's `p = p0 - p1`, then
         * `sqrt(dot(p, p))` (builtin_functions.cpp:7132-7147) */
        ("distance", 2) => {
            let d = match m.def(v) {
                Some(&Op::Alu(AluOp::Fsqrt, [d, ..])) => dot_width(m, d.val),
                _ => None,
            };
            let mut p = [0f32; 4];
            for c in 0..4 {
                p[c] = x[0][c] - x[1][c];
            }
            r[0] = match d {
                Some(1) => p[0].abs(),
                Some(n) => fmath::sqrt(dot_f(&p, &p, n)),
                None => return Err("a constant call to distance of no known width"),
            };
            Ok(r)
        }
        /* `dot(Nref, I) < 0.0 ? N : -N` (:7203-7214), a float's dot a
         * multiplication (ir_builder.cpp:200-208) */
        ("faceforward", 3) => {
            let d = if w == 1 { x[2][0] * x[1][0] } else { dot_f(&x[2], &x[1], w) };
            Ok(each(&|a| if d < 0.0 { a[0] } else { -a[0] }))
        }
        /* `k = 1.0 - eta * (eta * (1.0 - n_dot_i * n_dot_i))`, then `0.0`
         * when `k < 0.0`, else `eta * I - (eta * n_dot_i + sqrt(k)) * N`
         * (:7230-7256) */
        ("refract", 3) => {
            let eta = x[2][0];
            let nd = if w == 1 { x[1][0] * x[0][0] } else { dot_f(&x[1], &x[0], w) };
            let k = 1.0 - eta * (eta * (1.0 - nd * nd));
            if k < 0.0 {
                return Ok(r);
            }
            let q = eta * nd + fmath::sqrt(k);
            Ok(each(&|a| eta * a[0] - q * a[1]))
        }
        /* the host's libm (ir_expression_operation.py:455-458, :568-572,
         * :725, :752; libglsl's object calls the float functions): glibc
         * 2.44's own, bit for bit (fold_libm.rs, which
         * nir_opt_constant_folding's port runs too) */
        ("exp", 1) => Ok(each(&|a| fold_libm::expf(a[0]))),
        ("log", 1) => Ok(each(&|a| fold_libm::logf(a[0]))),
        ("exp2", 1) => Ok(each(&|a| fold_libm::exp2f(a[0]))),
        ("log2", 1) => Ok(each(&|a| fold_libm::log2f(a[0]))),
        ("pow", 2) => Ok(each(&|a| fold_libm::powf(a[0], a[1]))),
        ("sin", 1) => Ok(each(&|a| fold_libm::sinf(a[0]))),
        ("cos", 1) => Ok(each(&|a| fold_libm::cosf(a[0]))),
        /* ir_expression_operation.py:575, :578; fwidth the sum of two */
        ("dFdx" | "dFdy" | "fwidth", 1) => Ok(each(&|_| 0.0)),
        /* `sin(theta) / cos(theta)` (builtin_functions.cpp:6512-6519), a
         * float division of the two */
        ("tan", 1) => Ok(each(&|a| fold_libm::sinf(a[0]) / fold_libm::cosf(a[0]))),
        ("asin", 1) => Ok(each(&|a| fold_libm::asinf(a[0]))),
        ("acos", 1) => Ok(each(&|a| fold_libm::acosf(a[0]))),
        ("atan", 1) => Ok(each(&|a| fold_libm::atanf(a[0]))),
        /* `atan(y, x)`: atan2f(y, x) (:6866-6871, binop's operands in
         * order, :6454-6471) */
        ("atan", 2) => Ok(each(&|a| fold_libm::atan2f(a[0], a[1]))),
        /* radians, degrees, step, smoothstep and mix
         * (glsl_const_builtins.rs) */
        _ => builtins::call(name, x, w).ok_or_else(|| constant_call(name)),
    }
}

/// The built-in `name` is one of GLSL ES 1.00's vector relational
/// functions (section 8.6), each one compare or one logic operation.
fn vector_relational(name: &str) -> bool {
    matches!(
        name,
        "lessThan"
            | "lessThanEqual"
            | "greaterThan"
            | "greaterThanEqual"
            | "equal"
            | "notEqual"
            | "any"
            | "all"
            | "not"
    )
}

/// The lanes of a dot product the front end made for `v`: its `fdotN`, or
/// the `fmul` of a float's.
fn dot_width(m: &Module<'_>, v: ValueId) -> Option<usize> {
    match m.def(v) {
        Some(Op::Alu(AluOp::Fdot2, _)) => Some(2),
        Some(Op::Alu(AluOp::Fdot3, _)) => Some(3),
        Some(Op::Alu(AluOp::Fdot4, _)) => Some(4),
        Some(Op::Alu(AluOp::Fmul, _)) if width(m, v) == 1 => Some(1),
        _ => None,
    }
}

/// The refusal of a constant call to the built-in `name` whose body is not
/// run here.
fn constant_call(name: &str) -> &'static str {
    macro_rules! named {
        ($($n:literal),* $(,)?) => {
            match name {
                $($n => concat!("a constant call to ", $n, " (Mesa evaluates it; its body is not run here)"),)*
                _ => "a constant call to a built-in not evaluated here",
            }
        };
    }
    named!(
        "radians",
        "degrees",
        "step",
        "smoothstep",
        "mix",
        "distance",
        "cross",
        "faceforward",
        "refract",
        "matrixCompMult",
    )
}

/// The module as GLSL hands it to glsl_to_nir, where `ast_to_hir`
/// evaluates (the module's doc): each value GLSL evaluates is a
/// `ConstF32` of its value (its origin `Plain`), and every value only it
/// read is a dead `ConstF32` (made by no reader). `None`: nothing to fold.
/// A value GLSL evaluates that is not computed here is refused by name.
pub(super) fn fold<'a>(
    m: &Module<'a>,
    roles: &[super::from_ir::Role],
    bodies: &[super::from_ir::CallBody],
    arena: &Arena<'a>,
) -> Result<Option<Module<'a>>, PassError> {
    let n = m.instrs.len();
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let k = evaluate(m, arena)?;
    let is_literal = |v: ValueId| super::from_ir::is_konst(m, v);
    /* the value each folded value becomes, by value */
    let to = arena.alloc_filled(n, None::<[u32; 4]>).map_err(oom)?;
    for i in 0..n {
        let v = ValueId(i as u32);
        match (m.instrs[i], m.origin_of(v)) {
            (Op::Alu(..), Some(Origin::Builtin { args, .. })) => {
                let srcs = m.origin_args_of(args);
                if srcs.iter().all(|a| k[a.val.0 as usize].is_const()) {
                    /* the call is evaluated (ast_function.cpp:656-665) */
                    to[i] = k[i].needed()?;
                    continue;
                }
                /* each constant argument is its value (:60-64) */
                for a in srcs {
                    if !is_literal(a.val) {
                        if let Some(b) = k[a.val.0 as usize].needed()? {
                            to[a.val.0 as usize] = Some(b);
                        }
                    }
                }
            }
            /* a look-up's argument too (from_ir/tex.rs; the sampler is
             * no value of the table) */
            (Op::Tex { .. } | Op::TexSize { .. }, Some(Origin::Builtin { args, .. })) => {
                for a in m.origin_args_of(args) {
                    if !is_literal(a.val) {
                        if let Some(b) = k[a.val.0 as usize].needed()? {
                            to[a.val.0 as usize] = Some(b);
                        }
                    }
                }
            }
            /* a call's argument that is a constant expression is its
             * constant (`process_parameters`, ast_function.cpp:60-64):
             * the store of glsl_to_nir's `param` ahead of the body, not an
             * assignment of the body to it (from_ir/user_calls.rs) */
            (Op::StoreLocal { local, index: None, src, .. }, _)
                if roles.get(local.0 as usize) == Some(&super::from_ir::Role::Param)
                    && !is_literal(src.val)
                    && !bodies.iter().any(|b| (b.body..b.tail).contains(&(i as u32))) =>
            {
                if let Some(b) = k[src.val.0 as usize].needed()? {
                    to[src.val.0 as usize] = Some(b);
                }
            }
            /* a constructor's argument (a compiler temporary's store,
             * lower.rs `constructor`; :2442-2448) */
            (Op::StoreLocal { local, index: None, src, .. }, _)
                if m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()) && !is_literal(src.val) =>
            {
                if let Some(b) = k[src.val.0 as usize].needed()? {
                    to[src.val.0 as usize] = Some(b);
                }
            }
            /* a constructor of one argument the IR keeps as the argument
             * or a swizzle of it (:2442-2453; from_ir/statements.rs) */
            (_, Some(Origin::CtorArg { .. } | Origin::CtorDiv { .. })) => {
                to[i] = Some(
                    k[i].needed()?.ok_or(shape("a constructor's argument GLSL evaluates that is no constant here"))?,
                );
            }
            /* a constructor of one value of another type, a conversion
             * (ast_function.cpp:2421-2445): evaluated when its operand is
             * a constant expression (from_ir/int_bool.rs) */
            (Op::Alu(a, _), Some(Origin::Plain)) if super::from_ir::conversion(a) && k[i].is_const() => {
                to[i] = k[i].needed()?;
            }
            /* a `const` variable's initializer (ast_to_hir.cpp:4841-4873):
             * the whole right-hand side is the constant, its swizzle
             * included (`rhs = constant_value`, :4870), so the store reads
             * the swizzled lanes in order ([`initializer_lanes`]) */
            /* and any global's (ES, :4793-4796; statements.rs) */
            (Op::StoreLocal { src, .. }, Some(Origin::Init { konst: true } | Origin::GlobalInit { .. }))
                if !is_literal(src.val) =>
            {
                let b = k[src.val.0 as usize]
                    .needed()?
                    .ok_or(shape("a const variable whose initializer is no constant expression here"))?;
                to[src.val.0 as usize] = Some(initializer_lanes(m, src, b)?);
            }
            /* a column of a `const` matrix local's initializer that is an
             * expression (`const mat3 a = mat3(3.0) * mat3(4.0);`): the
             * whole right-hand side is the folded constant too
             * (ast_to_hir.cpp:4841-4873), each column its own
             * ([`const_matrix`]) */
            (Op::StoreLocal { src, .. }, _) if const_matrix(m, i) && !is_literal(src.val) => {
                let b = k[src.val.0 as usize]
                    .needed()?
                    .ok_or(shape("a const matrix whose initializer is no constant expression here"))?;
                to[src.val.0 as usize] = Some(initializer_lanes(m, src, b)?);
            }
            _ => {}
        }
    }
    let instrs = arena.alloc_copy(m.instrs).map_err(oom)?;
    let origin = arena.alloc_copy(m.origin).map_err(oom)?;
    /* a const initializer's store reads its folded value in order */
    let mut matrices = false;
    for (i, op) in instrs.iter_mut().enumerate() {
        if let (Op::StoreLocal { src, .. }, Some(Origin::Init { konst: true } | Origin::GlobalInit { .. })) =
            (&mut *op, m.origin_of(ValueId(i as u32)))
        {
            if !is_literal(src.val) {
                src.swizzle = [0, 1, 2, 3];
            }
        }
        /* and a const matrix's column store, of a constructor of
         * constants now (from_ir/locals.rs `local_constant`) */
        if let Op::StoreLocal { src, .. } = op {
            if const_matrix(m, i) {
                if !is_literal(src.val) {
                    src.swizzle = [0, 1, 2, 3];
                }
                if let Some(Origin::Column { rhs, .. }) = origin.get_mut(i) {
                    *rhs = MatRhs::Constructor;
                    matrices = true;
                }
            }
        }
    }
    ctor_arg_lanes(m, to, instrs);
    let gone = folded_away(m, to, arena)?;
    let vectors = product_vectors(m, to, gone, instrs, arena)?;
    swizzled_reads(m, to, gone, vectors, instrs)?;
    let mut changed = matrices;
    /* a folded value is read as its constant, not through the swizzles
     * the source wrote (from_ir/statements.rs `chains`), and so is a
     * literal a `const` or a global is initialized with */
    let splat = arena.alloc_copy(m.splat).map_err(oom)?;
    for (i, op) in m.instrs.iter().enumerate() {
        if let (&Op::StoreLocal { src, .. }, Some(Origin::Init { konst: true } | Origin::GlobalInit { .. })) =
            (op, m.origin_of(ValueId(i as u32)))
        {
            if let Some(x) = splat.get_mut(src.val.0 as usize).filter(|x| matches!(**x, Splat::Chain { .. })) {
                *x = x.chain_form();
            }
        }
    }
    for i in 0..n {
        if let Some(b) = to[i] {
            /* a float's, an int's or a bool's (from_ir/int_bool.rs) */
            instrs[i] = super::from_ir::const_op(m, ValueId(i as u32), b);
            if let Some(o) = origin.get_mut(i) {
                *o = Origin::Plain;
            }
            if let Some(x) = splat.get_mut(i).filter(|x| matches!(**x, Splat::Chain { .. })) {
                *x = x.chain_form();
            }
            changed = true;
        }
    }
    changed |= constructors(m, instrs, origin, splat);
    unread_const_matrices(m, instrs, origin);
    if !changed {
        return Ok(None);
    }
    dead(m, instrs, origin, arena)?;
    Ok(Some(Module { instrs, origin, splat, ..*m }))
}

/// The store `i` stores a column of a `const` matrix local of `main` whose
/// initializer is an expression (`Origin::Column { konst: true, rhs:
/// MatRhs::Expression }`): GLSL folds the whole right-hand side to one
/// `ir_constant` (ast_to_hir.cpp:4841-4873), the matrix product
/// (`ir_binop_mul` of two matrices, ir_expression_operation.py's mul
/// template, [`mat_term`]) and the other operations included, so the
/// assignment is the one of a constructor of constants (from_ir/locals.rs
/// `local_constant`). A global's stays as the front end made it.
fn const_matrix(m: &Module<'_>, i: usize) -> bool {
    matches!(
        (m.instrs.get(i), m.origin_of(ValueId(i as u32))),
        (
            Some(&Op::StoreLocal { local, index: None, .. }),
            Some(Origin::Column { konst: true, rhs: MatRhs::Expression, .. }),
        ) if local.0 >= u32::from(m.global_locals)
    )
}

/// A `const` matrix local of [`const_matrix`] whose every read the fold
/// made a constant (`mat4(a[1][1])` of a `const mat3 a`, a constructor
/// GLSL evaluates) is read by nothing: GLSL's dead code removes the
/// assignment of a variable no one reads (opt_dead_code.cpp:167), so its
/// column stores are made by nobody ([`kill_stores`]) and are no matrix
/// assignment any more. One read left keeps every column.
fn unread_const_matrices(m: &Module<'_>, instrs: &mut [Op], origin: &mut [Origin]) {
    let read =
        |instrs: &[Op], l: u32| instrs.iter().any(|op| matches!(*op, Op::LoadLocal { local, .. } if local.0 == l));
    for i in 0..m.instrs.len() {
        if !const_matrix(m, i) || !matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Column { col: 0, .. })) {
            continue;
        }
        /* the assignment's column stores, in order from column 0 */
        let mut locals = [0u32; 4];
        let mut n = 0;
        for j in i..m.instrs.len().min(i + 4) {
            match (m.instrs[j], m.origin_of(ValueId(j as u32))) {
                (Op::StoreLocal { local, .. }, Some(Origin::Column { col, konst: true, .. }))
                    if usize::from(col) == n && const_matrix(m, j) =>
                {
                    locals[n] = local.0;
                    n += 1;
                }
                _ => break,
            }
        }
        let locals = &locals[..n];
        if !locals.iter().any(|&l| read(m.instrs, l)) || locals.iter().any(|&l| read(instrs, l)) {
            continue;
        }
        for &l in locals {
            kill_stores(instrs, l as usize);
        }
        for o in origin.iter_mut().skip(i).take(n) {
            *o = Origin::Plain;
        }
    }
}

/// The constant a `const` variable's initializer is, of the value `b` the
/// store's source `src` reads: GLSL evaluates the whole right-hand side,
/// its swizzle included (ast_to_hir.cpp:4841-4873), so the constant holds
/// the lanes in the order the store reads them, and the store reads it in
/// order ([`fold`]). The value is the store's alone, else refused: it
/// becomes the swizzled constant.
fn initializer_lanes(m: &Module<'_>, src: Src, b: [u32; 4]) -> Result<[u32; 4], PassError> {
    if src.swizzle == [0, 1, 2, 3] {
        return Ok(b);
    }
    let mut readers = 0;
    for op in m.instrs {
        op.for_each_src(|s| readers += u32::from(s.val == src.val));
    }
    if readers != 1 {
        return Err(shape("a const initializer read through a swizzle from a value with other readers"));
    }
    Ok(src.swizzle.map(|l| b[usize::from(l & 3)]))
}

/// GLSL folds an argument as the source wrote it, its swizzle and its
/// constructor included; the IR reads the folded value through the
/// reader's swizzle. Each read of a folded value that is made (by an
/// operation or an output's store; a constructor's store takes its lanes
/// by itself, [`constructors`]; a built-in's body reads the argument as
/// the call has it) must read its first lanes in order, as a read of the
/// folded constant does, or one lane into several: a scalar operand stays
/// one (nir_build_alu broadcasts it), a constructor of one scalar
/// (`vec4(-1.0)`, `Splat::Ctor`) is a constant of all the lanes
/// (ast_function.cpp:2452-2453), read whole. Any other read is refused.
/// A reader the fold removes (`gone`, [`folded_away`]) reads nothing: GLSL
/// evaluates it with the read, the swizzle included. A matrix product's
/// vector ([`product_vectors`], `vectors`) is read as its temporary holds
/// it already.
fn swizzled_reads(
    m: &Module<'_>,
    to: &mut [Option<[u32; 4]>],
    gone: &[bool],
    vectors: &[bool],
    instrs: &mut [Op],
) -> Result<(), PassError> {
    for i in 0..instrs.len() {
        if gone[i] {
            continue;
        }
        /* a built-in's expansion is not made where the translation builds
         * Mesa's body, which reads the arguments themselves */
        let made = match m.origin_of(ValueId(i as u32)) {
            Some(Origin::Step) => false,
            Some(Origin::Builtin { id, .. }) => {
                super::from_ir::ONE_OPCODE.contains(&builtin_call::builtin_name(id).unwrap_or(""))
            }
            _ => true,
        };
        if !made {
            continue;
        }
        let (n, srcs): (usize, &mut [Src]) = match &mut instrs[i] {
            Op::Alu(a, s) => {
                let n = match a {
                    AluOp::Fdot2 => 2,
                    AluOp::Fdot3 => 3,
                    AluOp::Fdot4 => 4,
                    _ => width(m, ValueId(i as u32)),
                };
                let k = a.arity();
                (n, &mut s[..k])
            }
            Op::StoreOutput { src, .. } => (4, core::slice::from_mut(src)),
            _ => continue,
        };
        for x in srcs.iter_mut() {
            let v = x.val.0 as usize;
            let Some(b) = to.get(v).copied().flatten() else { continue };
            if vectors.get(v) == Some(&true) {
                continue;
            }
            let lanes = &x.swizzle[..n];
            if lanes.iter().enumerate().all(|(c, &l)| usize::from(l) == c) {
                continue;
            }
            let one = width(m, x.val) == 1 && lanes.iter().all(|&l| l == 0);
            match m.splat_of(x.val) {
                Some(Splat::Ctor) if one => {
                    to[v] = Some([b[0]; 4]);
                    x.swizzle = [0, 1, 2, 3];
                }
                Some(Splat::None | Splat::Scalar) if one => {}
                /* the value's one read: glsl_to_nir's `nir_swizzle` of
                 * the folded constant is a `mov` nir_opt_constant_folding
                 * makes a constant of the lanes read, in order; the value
                 * is that constant, read in order */
                _ if reads_of(m, x.val) == 1 => {
                    to[v] = Some(x.swizzle.map(|l| b[usize::from(l & 3)]));
                    x.swizzle = [0, 1, 2, 3];
                }
                _ => {
                    return Err(shape(
                        "a folded constant read through a swizzle (GLSL folds the swizzled value; not built)",
                    ))
                }
            }
        }
    }
    Ok(())
}

/// The vectors of matrix products GLSL evaluates, by value
/// (`u_m * exp2(c).zyx`, `exp2(c).zyx * u_m`, with `u_m` a uniform
/// matrix). GLSL folds the call and keeps the source's swizzle on it as an
/// `ir_swizzle` of the `ir_constant`; `do_mat_op_to_vec` stores that
/// operand, which is no dereference, in its `mat_op_to_vec` temporary
/// (lower_mat_op_to_vec.cpp:329-357) and reads the temporary for each term:
/// `get_element` of lane `j` for the column `j` of `m * v` (`do_mul_mat_vec`,
/// :156-178), the whole temporary for each `dot` of `v * m`
/// (`do_mul_vec_mat`, :184-208). glsl_to_nir's `nir_swizzle` of the
/// constant is a `mov` nir_opt_constant_folding makes a constant of the
/// lanes read, so the temporary holds the swizzled constant.
///
/// The front end has no temporary: its terms read the folded value
/// through the source's swizzle composed with their own (`fmul(m[1],
/// v.yyy)` for `.zyx`; `fdot3(v.zyx, m[j])`). When every read of a folded
/// vector is such a term of one product reading all of the vector's
/// lanes, the value becomes the swizzled constant and each term reads it
/// as it reads the temporary (lane `j` of column `j`; the dot's in order),
/// the form from_ir/matrix.rs `mat_vec_chains` builds. Any other read
/// stays for [`swizzled_reads`] to take or refuse.
fn product_vectors<'a>(
    m: &Module<'_>,
    to: &mut [Option<[u32; 4]>],
    gone: &[bool],
    instrs: &mut [Op],
    arena: &Arena<'a>,
) -> Result<&'a mut [bool], PassError> {
    let n = m.instrs.len();
    let done = arena.alloc_filled(n, false).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    for v in 0..n {
        let Some(b) = to[v] else { continue };
        let val = ValueId(v as u32);
        let w = width(m, val);
        if w < 2 || super::from_ir::is_konst(m, val) || reads_of(m, val) < 2 {
            continue;
        }
        let Some(lanes) = product_lanes(m, val, w, gone) else { continue };
        let mut l = [0u32; 4];
        for j in 0..w {
            l[j] = b[usize::from(lanes[j] & 3)];
        }
        to[v] = Some(l);
        done[v] = true;
        for (r, op) in instrs.iter_mut().enumerate() {
            let Op::Alu(a, s) = op else { continue };
            if s[..a.arity()].iter().all(|x| x.val != val) {
                continue;
            }
            match (*a, m.origin_of(ValueId(r as u32))) {
                (AluOp::Fmul | AluOp::Ffma, Some(Origin::MatVec)) => {
                    if let Some((_, _, j)) = super::from_ir::column_of(m, s[0].val) {
                        s[1].swizzle = [j; 4];
                    }
                }
                _ => s[0].swizzle = [0, 1, 2, 3],
            }
        }
    }
    Ok(done)
}

/// The lanes of `v` (a vector of `w` lanes) a matrix product's
/// `mat_op_to_vec` temporary holds, in its order, when every read of `v`
/// is a term of one product with a uniform matrix ([`product_vectors`]):
/// for `m * v`, the `MatVec` term of column `j` reads one lane, `lanes[j]`;
/// for `v * m`, each `fdot` of `v` and a column reads `v` through the one
/// swizzle `lanes`. `None` for any other read, a reader the fold removes,
/// or a product that reads other than `w` lanes (`u_m * c.xyx` of a
/// `vec2 c`: the temporary is not the value's width).
fn product_lanes(m: &Module<'_>, v: ValueId, w: usize, gone: &[bool]) -> Option<[u8; 4]> {
    let dot = match w {
        2 => AluOp::Fdot2,
        3 => AluOp::Fdot3,
        4 => AluOp::Fdot4,
        _ => return None,
    };
    let mut lanes = [0u8; 4];
    let mut seen = [false; 4];
    let mut matrix = None;
    let (mut terms, mut dots) = (0usize, 0usize);
    for (r, op) in m.instrs.iter().enumerate() {
        let mut reads = 0;
        op.for_each_src(|s| reads += usize::from(s.val == v));
        if reads == 0 {
            continue;
        }
        if reads != 1 || gone.get(r) != Some(&false) {
            return None;
        }
        let Op::Alu(a, s) = *op else { return None };
        match (a, m.origin_of(ValueId(r as u32))) {
            (AluOp::Fmul | AluOp::Ffma, Some(Origin::MatVec)) if s[1].val == v => {
                let (u, elem, j) = super::from_ir::column_of(m, s[0].val)?;
                let rw = width(m, ValueId(r as u32));
                let c = s[1].swizzle[0];
                let j = usize::from(j);
                if j >= w || seen[j] || usize::from(c) >= w || s[1].swizzle[..rw].iter().any(|&x| x != c) {
                    return None;
                }
                if *matrix.get_or_insert((u, elem)) != (u, elem) {
                    return None;
                }
                seen[j] = true;
                lanes[j] = c;
                terms += 1;
            }
            (a, Some(Origin::Plain)) if a == dot && s[0].val == v => {
                let (u, elem, _) = super::from_ir::column_of(m, s[1].val)?;
                if *matrix.get_or_insert((u, elem)) != (u, elem)
                    || s[0].swizzle[..w].iter().any(|&x| usize::from(x) >= w)
                {
                    return None;
                }
                if dots > 0 && lanes[..w] != s[0].swizzle[..w] {
                    return None;
                }
                lanes[..w].copy_from_slice(&s[0].swizzle[..w]);
                dots += 1;
            }
            _ => return None,
        }
    }
    let whole = (terms == w && dots == 0) || (terms == 0 && dots >= 2);
    whole.then_some(lanes)
}

/// The reads of the value `v` in the module, each source one.
fn reads_of(m: &Module<'_>, v: ValueId) -> usize {
    let mut reads = 0;
    for op in m.instrs {
        op.for_each_src(|s| reads += usize::from(s.val == v));
    }
    reads
}

/// The values the fold removes, by value: each value GLSL evaluates (`to`)
/// and, down from them, each value only removed ones read (as [`dead`]
/// finds them after the fold). A read of a folded value through a swizzle
/// inside such a value (`x.g` in a global's initializer `x.g + 1.0`, or in
/// an argument of a call GLSL evaluates) is part of the expression GLSL
/// evaluates whole (ir_swizzle's `constant_expression_value`), so no read
/// of it is made.
fn folded_away<'a>(m: &Module<'_>, to: &[Option<[u32; 4]>], arena: &Arena<'a>) -> Result<&'a mut [bool], PassError> {
    let n = m.instrs.len();
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let gone = arena.alloc_filled(n, false).map_err(oom)?;
    let uses = arena.alloc_filled(n, 0u16).map_err(oom)?;
    let read = arena.alloc_filled(n, false).map_err(oom)?;
    for (i, op) in m.instrs.iter().enumerate() {
        gone[i] = to[i].is_some();
        op.for_each_src(|s| {
            let Some(u) = uses.get_mut(s.val.0 as usize) else { return };
            read[s.val.0 as usize] = true;
            if !gone[i] {
                *u = u.saturating_add(1);
            }
        });
    }
    for i in (0..n).rev() {
        let value =
            matches!(m.instrs[i], Op::Alu(..) | Op::LoadLocal { .. } | Op::LoadUniform { .. } | Op::LoadInput { .. });
        if gone[i] || !value || !read[i] || uses[i] != 0 {
            continue;
        }
        gone[i] = true;
        m.instrs[i].for_each_src(|s| {
            if let Some(u) = uses.get_mut(s.val.0 as usize) {
                *u = u.saturating_sub(1);
            }
        });
    }
    Ok(gone)
}

/// A constructor of one argument GLSL evaluates (`Origin::CtorArg`,
/// ast_function.cpp:2442-2453) is a constant of the constructor's lanes:
/// `float(b.z)` of a `const vec4 b` is the scalar `b.z`, where the IR
/// reads the folded `b` through the swizzle. The value of one reader
/// becomes the lanes it reads, in order, and the reader reads it whole.
fn ctor_arg_lanes(m: &Module<'_>, to: &mut [Option<[u32; 4]>], instrs: &mut [Op]) {
    for v in 0..to.len() {
        let (Some(b), Some(Origin::CtorArg { .. } | Origin::CtorDiv { .. })) = (to[v], m.origin_of(ValueId(v as u32)))
        else {
            continue;
        };
        if let Some(lanes) = reader_lanes(m, instrs, v, b) {
            to[v] = Some(lanes);
        }
    }
}

/// The lanes of the constant `b` (the value `v`) its one reader reads, in
/// order, the reader's swizzle made the identity; None when it has more
/// readers, reads it in order already, or is no operation or whole store.
fn reader_lanes(m: &Module<'_>, instrs: &mut [Op], v: usize, b: [u32; 4]) -> Option<[u32; 4]> {
    let mut readers = (0..instrs.len()).filter(|&r| {
        let mut reads = false;
        instrs[r].for_each_src(|s| reads |= s.val.0 as usize == v);
        reads
    });
    let (Some(r), None) = (readers.next(), readers.next()) else { return None };
    let n = match instrs[r] {
        Op::Alu(a, _) => match a {
            AluOp::Fdot2 => 2,
            AluOp::Fdot3 => 3,
            AluOp::Fdot4 => 4,
            _ => width(m, ValueId(r as u32)),
        },
        Op::StoreLocal { local, write_mask, .. } => {
            let comps = m.locals.get(local.0 as usize).map_or(4, |d| usize::from(d.ty.comps.clamp(1, 4)));
            if write_mask & ((1 << comps) - 1) != (1 << comps) - 1 {
                return None;
            }
            comps
        }
        _ => return None,
    };
    let mut lanes = b;
    let mut moved = false;
    let mut narrow = |x: &mut Src| {
        if x.val.0 as usize == v && x.swizzle[..n].iter().enumerate().any(|(c, &l)| usize::from(l) != c) {
            for c in 0..n {
                lanes[c] = b[usize::from(x.swizzle[c] & 3)];
            }
            x.swizzle = [0, 1, 2, 3];
            moved = true;
        }
    };
    match &mut instrs[r] {
        Op::Alu(a, srcs) => {
            let k = a.arity();
            srcs[..k].iter_mut().for_each(&mut narrow);
        }
        Op::StoreLocal { src, .. } => narrow(src),
        _ => {}
    }
    moved.then_some(lanes)
}

/// A constructor whose arguments are all constants now is one constant
/// (ast_function.cpp:2452-2453): its compiler temporary's one read is it,
/// and a temporary whose reads are all folded (a constructor that is a
/// call's argument, [`fold`]) has its stores made by nobody. Whether any
/// changed.
fn constructors(m: &Module<'_>, instrs: &mut [Op], origin: &mut [Origin], splat: &mut [Splat]) -> bool {
    let mut changed = false;
    for (l, d) in m.locals.iter().enumerate() {
        if !d.name.is_empty() {
            continue;
        }
        let read_of = |op: &Op| matches!(*op, Op::LoadLocal { local, .. } if local.0 as usize == l);
        if !instrs.iter().any(read_of) {
            if m.instrs.iter().any(read_of) {
                kill_stores(instrs, l);
                changed = true;
            }
            continue;
        }
        let mut lanes = [None::<u32>; 4];
        let mut read = None;
        let mut reads = 0;
        let mut ok = true;
        for (i, op) in instrs.iter().enumerate() {
            match *op {
                Op::LoadLocal { local, index, comps } if local.0 as usize == l => {
                    reads += 1;
                    ok &= index.is_none() && (0..usize::from(comps)).all(|c| lanes.get(c).is_some_and(Option::is_some));
                    read = Some(i);
                }
                Op::StoreLocal { local, index, src, write_mask } if local.0 as usize == l => {
                    let konst = match instrs.get(src.val.0 as usize) {
                        Some(&Op::ConstF32(b)) => Some(b),
                        Some(&Op::ConstI32(b)) => Some(b.map(|x| x as u32)),
                        Some(&Op::ConstBool(b)) => Some(b.map(u32::from)),
                        _ => None,
                    };
                    ok &= read.is_none() && index.is_none() && konst.is_some();
                    for (c, lane) in lanes.iter_mut().enumerate() {
                        if write_mask >> c & 1 != 0 {
                            *lane = konst.map(|b| b[src.swizzle[c] as usize & 3]);
                        }
                    }
                }
                _ => {}
            }
        }
        let Some(r) = read else { continue };
        if !ok || reads != 1 {
            continue;
        }
        let mut b = lanes.map(|x| x.unwrap_or(0));
        /* a constructor GLSL evaluates as another's argument (`float(
         * vec4(..).z)`, `Origin::CtorArg`): the lanes its reader takes */
        let ctor_arg = matches!(m.origin_of(ValueId(r as u32)), Some(Origin::CtorArg { .. } | Origin::CtorDiv { .. }));
        if ctor_arg {
            if let Some(x) = reader_lanes(m, instrs, r, b) {
                b = x;
            }
        }
        instrs[r] = super::from_ir::const_op(m, ValueId(r as u32), b);
        if let Some(o) = origin.get_mut(r) {
            *o = Origin::Plain;
        }
        /* else a vector `ir_constant` of the constructor's width, read
         * whole and swizzled (from_ir/statements.rs `whole_constant`) */
        let n = d.ty.comps.clamp(1, 4);
        if let Some(x) = splat.get_mut(r).filter(|_| n > 1 && !ctor_arg) {
            let lanes = (0..n).fold(0u8, |a, k| a | k << (2 * k));
            /* read through a swizzle of a swizzle already: the constant
             * whole, the inner swizzle a second `mov` of it (`mid`);
             * three levels one record does not hold (refused by name) */
            let form = Splat::form_code(x.chain_form());
            *x = match (x.chain_lanes(), x.chain_mid()) {
                (Some((inner, k)), None) => {
                    let mid = (0..usize::from(k)).fold(0u8, |a, j| a | (inner[j] & 3) << (2 * j));
                    Splat::Chain { lanes, n, form, mid, mid_n: k }
                }
                _ if matches!(*x, Splat::Chain { .. }) => Splat::Chain { lanes: 0, n: 0, form, mid: 0, mid_n: 0 },
                _ => Splat::Chain { lanes, n, form, mid: 0, mid_n: 0 },
            };
        }
        kill_stores(instrs, l);
        changed = true;
    }
    changed
}

/// The stores to the local `l`, made by nobody (a `ConstF32` no reader
/// reads).
fn kill_stores(instrs: &mut [Op], l: usize) {
    for op in instrs.iter_mut() {
        if matches!(*op, Op::StoreLocal { local, .. } if local.0 as usize == l) {
            *op = Op::ConstF32([0; 4]);
        }
    }
}

/// The values the folds left without a reader that had one: each a
/// `ConstF32`, which no reader makes (the translation makes a constant at
/// its reads), down to their own operands.
fn dead(m: &Module<'_>, instrs: &mut [Op], origin: &mut [Origin], arena: &Arena<'_>) -> Result<(), PassError> {
    let n = instrs.len();
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let before = arena.alloc_filled(n, 0u16).map_err(oom)?;
    let now = arena.alloc_filled(n, 0u16).map_err(oom)?;
    for (uses, ops) in [(&mut *before, m.instrs), (&mut *now, &*instrs)] {
        for op in ops {
            op.for_each_src(|s| {
                if let Some(u) = uses.get_mut(s.val.0 as usize) {
                    *u = u.saturating_add(1);
                }
            });
        }
    }
    for i in (0..n).rev() {
        let value =
            matches!(instrs[i], Op::Alu(..) | Op::LoadLocal { .. } | Op::LoadUniform { .. } | Op::LoadInput { .. });
        if !value || before[i] == 0 || now[i] != 0 {
            continue;
        }
        instrs[i].for_each_src(|s| {
            if let Some(u) = now.get_mut(s.val.0 as usize) {
                *u = u.saturating_sub(1);
            }
        });
        instrs[i] = Op::ConstF32([0; 4]);
        /* no GLSL operation any more (an `a - b` the front end marked) */
        if let Some(o) = origin.get_mut(i) {
            *o = Origin::Plain;
        }
    }
    Ok(())
}

/// The constant initializer GLSL gives the local the store `v` (recorded
/// `Origin::Init`) initializes (ast_to_hir.cpp:4904): its right-hand
/// side's value when that is a constant expression, read through the
/// store's swizzle.
pub(super) fn initializer(m: &Module<'_>, k: &[K], v: ValueId) -> Result<Option<[u32; 4]>, PassError> {
    let Some(&Op::StoreLocal { src, .. }) = m.def(v) else { return Ok(None) };
    let Some(b) = k.get(src.val.0 as usize).copied().unwrap_or(K::No).needed()? else { return Ok(None) };
    Ok(Some(src.swizzle.map(|c| b[c as usize & 3])))
}

/// GLSL's `reassociate_constant` (opt_algebraic.cpp:175-226, :266-283)
/// takes any constant expression for a constant (`constant_expression_value`
/// of each operand, :256-262); `glsl::passes_nir` takes a literal only. A
/// sum or product with one constant operand and a sum or product of the
/// same kind for the other, where a constant expression that is no literal
/// is that operand or stands in the other's chain, is refused by name.
/// Integer sums and products too: `glsl::passes_nir` moves their literals
/// as well (`Tree::reassoc_op`), and [`reassociated_int`] has made their
/// exact constant expressions literals before this runs.
pub(super) fn reassociation(m: &Module<'_>, k: &[K], a: &Arena<'_>) -> Result<(), PassError> {
    let mut unread = Unread::new(m, a)?;
    let tree = |v: ValueId| match m.def(v) {
        Some(&Op::Alu(a @ (AluOp::Fadd | AluOp::Fmul | AluOp::Iadd | AluOp::Imul), s))
            if m.origin_of(v) == Some(Origin::Plain) =>
        {
            Some((a, s))
        }
        _ => None,
    };
    let konst = |v: ValueId| k.get(v.0 as usize).is_some_and(|x| x.is_const());
    let literal = |v: ValueId| matches!(m.def(v), Some(Op::ConstF32(_) | Op::ConstI32(_)));
    for i in 0..m.instrs.len() {
        let Some((a, s)) = tree(ValueId(i as u32)) else { continue };
        if unread.has(ValueId(i as u32)) {
            continue;
        }
        let c = [konst(s[0].val), konst(s[1].val)];
        /* the other way: GLSL sees both operands constant and moves
         * nothing, where glsl::passes_nir sees a literal and a tree of the
         * same operation with a literal in it, which it moves
         * (`(c1 * k) * c2`, `k` a `const` variable's read) */
        /* an integer sum or product whose value is computed here: every
         * leaf is a constant (a grafted local's, as the passes after the
         * grafting see it), and two's complement sums and products give
         * the same value in any order, so whatever either walk moves, NIR
         * folds the tree to that one constant (`int(false) + k + j.x` of a
         * local `int k = l.s;` and `const ivec3 l, j`,
         * random.all_features.vertex.61) */
        if matches!(a, AluOp::Iadd | AluOp::Imul) && matches!(k.get(i), Some(K::Yes(_))) {
            continue;
        }
        if c == [true, true] {
            for at in 0..2 {
                let other = s[1 - at].val;
                if !literal(s[at].val) || literal(other) || !chain_literal(&tree, &literal, a, other) {
                    continue;
                }
                return Err(shape(
                    "a literal times or plus a constant expression of the same operation with a literal in it \
                     (GLSL's reassociate_constant moves nothing of constants; glsl::passes_nir moves the literal)",
                ));
            }
            continue;
        }
        let at = match c {
            [true, false] => 0,
            [false, true] => 1,
            _ => continue,
        };
        /* the chain of `a` below the other operand: a constant expression
         * that is no literal in it, or any constant in it when this
         * operand is a constant expression that is no literal. A chain
         * with no constant moves nothing in GLSL either
         * (`reassociate_constant` returns false at its leaves,
         * opt_algebraic.cpp:204-216) and nothing in glsl::passes_nir,
         * which takes no such operand for a constant
         * (random.all_features.vertex.55's `(.. * z) * aa.agbr * ab`) */
        let outer_literal = literal(s[at].val);
        if !tree(s[1 - at].val).is_some_and(|(b, _)| b == a) {
            continue;
        }
        let mut hidden = false;
        let mut stack = [ValueId(0); 64];
        stack[0] = s[1 - at].val;
        let mut sp = 1;
        while sp > 0 && !hidden {
            sp -= 1;
            let Some((b, t)) = tree(stack[sp]) else { continue };
            if b != a {
                continue;
            }
            for x in &t[..2] {
                if konst(x.val) {
                    hidden |= !literal(x.val) || !outer_literal;
                } else if sp < stack.len() {
                    stack[sp] = x.val;
                    sp += 1;
                } else {
                    /* a chain deeper than the walk looks */
                    hidden |= !outer_literal;
                }
            }
        }
        if hidden {
            return Err(shape(
                "a constant expression that is no literal in a sum or product with a constant (GLSL's \
                 reassociate_constant moves it; glsl::passes_nir moves literals only)",
            ));
        }
    }
    Ok(())
}

/// Which values are in a tree whose root nothing reads: an expression
/// statement (or a comma's left operand), of which ast_to_hir makes no
/// instruction (ast_to_hir.cpp:2206-2242, :2357-2358), so no GLSL pass sees
/// it and nothing of it is made (from_ir/statements.rs `dropped`).
///
/// One walk over the module notes each value's reader, and a question
/// climbs from reader to reader to the root. What it finds there is noted
/// on the way, so all the questions together climb each value once: asked
/// by a search of the module at each step, a sum of n terms took n * n * n
/// steps (69 s for 1,024 terms).
struct Unread<'a> {
    /// Of each value: [`Unread::ROOT`], [`Unread::READ`], or the ALU
    /// instruction that alone reads it, plus one.
    reader: &'a mut [u32],
}

impl<'a> Unread<'a> {
    /// Nothing reads it.
    const ROOT: u32 = 0;
    /// Something else than one ALU instruction reads it, or its tree's
    /// root.
    const READ: u32 = u32::MAX;

    fn new(m: &Module<'_>, a: &Arena<'a>) -> Result<Unread<'a>, PassError> {
        let reader =
            a.alloc_filled(m.instrs.len(), Self::ROOT).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        for (i, op) in m.instrs.iter().enumerate() {
            let me = if matches!(op, Op::Alu(..)) { i as u32 + 1 } else { Self::READ };
            op.for_each_src(|s| {
                if let Some(r) = reader.get_mut(s.val.0 as usize) {
                    *r = if *r == Self::ROOT || *r == me { me } else { Self::READ };
                }
            });
        }
        for nd in m.nodes {
            if let crate::shaderc::online::ir::Node::If { cond, .. } = *nd {
                if let Some(r) = reader.get_mut(cond.val.0 as usize) {
                    *r = Self::READ;
                }
            }
        }
        Ok(Unread { reader })
    }

    /// The tree `v` is in has a root nothing reads.
    fn has(&mut self, v: ValueId) -> bool {
        let climb = |r: &[u32], x: u32| r.get(x as usize).copied().unwrap_or(Self::READ);
        let (mut x, mut end) = (v.0, Self::READ);
        for _ in 0..self.reader.len() {
            end = climb(self.reader, x);
            if end == Self::ROOT || end == Self::READ {
                break;
            }
            x = end - 1;
        }
        if end != Self::ROOT {
            /* a ring of values, if there were one, has no root */
            end = Self::READ;
        }
        let mut x = v.0;
        while let Some(r) = self.reader.get_mut(x as usize) {
            let next = core::mem::replace(r, end);
            if next == Self::ROOT || next == Self::READ {
                break;
            }
            x = next - 1;
        }
        end == Self::ROOT
    }
}

/// The module with each constant expression that GLSL's
/// `reassociate_constant` (opt_algebraic.cpp:175-216, :266-283) moves
/// down a tree as a constant and that is no literal made the literal of
/// its value; `None`: no such operand. `k` is [`evaluate_grafted`]'s.
///
/// `handle_expression` takes an operand for a constant by its
/// `constant_expression_value` (:256-262), so `(7.625 + d) + -3.5 *
/// log2(4.0)` swaps `-3.5 * 2.0` with `7.625`: `(7.625 + -3.5 * 2.0) + d`,
/// which nir_opt_constant_folding makes `0.625 + d`
/// (random.all_features.vertex.55). `glsl::passes_nir` moves a literal
/// only ([`reassociation`] refuses the rest), so the operand is its value
/// before that pass: the same swap, and the same constant once NIR has
/// folded the pair. Taken only where that holds bit for bit:
///
/// - a highp `fadd` or `fmul` of the source (`Origin::Plain`) with one
///   constant operand, the other a tree of the same operation in which
///   GLSL's walk meets a literal first (the operand's partner after the
///   swap; a constant expression there stays refused);
/// - the operand is read by this operation alone and is a tree of
///   literals, `fadd`, `fmul` and `fneg` of one width: NIR folds each of
///   them in fp32 as [`evaluate`] does, rounding each step.
///
/// The other way round, at any precision: a literal operand, and the
/// constant expression GLSL's walk meets in the other tree is no literal
/// (`(x + (k * r) * q) + c` of `const vec4 r, q`, GLSL's `(c + (k * r) *
/// q) + x`, random.all_features.fragment.38). That operand, read once and
/// a tree of literals, `const` variables' reads, `fadd`, `fmul` and
/// `fneg`, is made the literal of its value, so the walk of
/// `glsl::passes_nir` meets it and makes GLSL's swap; NIR folds the pair in
/// fp32 before any narrowing, as it folds GLSL's.
///
/// A `const` variable's read, read by one operation, is made its literal
/// at either precision wherever it is the constant operand of such an
/// operation or a constant down the other operand's chain: GLSL's value is
/// the variable's folded one, a single constant as a literal is
/// (`n * -0.5 * m * m`, `const float m`, random.all_features.fragment.8).
pub(super) fn reassociated<'a>(m: &Module<'a>, k: &[K], arena: &Arena<'a>) -> Result<Option<Module<'a>>, PassError> {
    let n = m.instrs.len();
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let tree = |v: ValueId| match m.def(v) {
        Some(&Op::Alu(a @ (AluOp::Fadd | AluOp::Fmul), s)) if m.origin_of(v) == Some(Origin::Plain) => Some((a, s)),
        _ => None,
    };
    let konst = |v: ValueId| k.get(v.0 as usize).is_some_and(|x| x.is_const());
    let literal = |v: ValueId| matches!(m.def(v), Some(Op::ConstF32(_)));
    /* the operand GLSL's walk swaps with, from `v` down: operands[0]
     * before operands[1], a node of two constants moving nothing */
    fn meets(
        tree: &dyn Fn(ValueId) -> Option<(AluOp, [Src; 3])>,
        konst: &dyn Fn(ValueId) -> bool,
        a: AluOp,
        v: ValueId,
        depth: u32,
    ) -> Option<ValueId> {
        let (b, t) = tree(v)?;
        if b != a || depth > 64 {
            return None;
        }
        match (konst(t[0].val), konst(t[1].val)) {
            (true, true) => None,
            (true, false) => Some(t[0].val),
            (false, true) => Some(t[1].val),
            (false, false) => {
                meets(tree, konst, a, t[0].val, depth + 1).or_else(|| meets(tree, konst, a, t[1].val, depth + 1))
            }
        }
    }
    /* a tree of literals, `const` variables' reads (GLSL's folded
     * initializers, literals once GLSL's constant propagation ran),
     * `fadd`, `fmul` and `fneg` of `w` lanes */
    fn exact(m: &Module<'_>, locals: &Locals<'_>, v: ValueId, w: usize, depth: u32) -> bool {
        match m.def(v) {
            Some(Op::ConstF32(_)) => true,
            Some(&Op::LoadLocal { local, index: None, .. }) if depth > 0 && locals.const_init(m, local.0).is_some() => {
                true
            }
            /* a grafted local's read: its right-hand side, read whole
             * (do_tree_grafting runs before do_algebraic) */
            Some(&Op::LoadLocal { local, index: None, .. }) => match locals.grafted_store(m, v) {
                /* of the local's own class: no conversion between them */
                Some(s) if depth > 0 && depth < 16 && whole(m, s, w) && m.local_prec_of(local) == m.prec_of(s.val) => {
                    exact(m, locals, s.val, w, depth + 1)
                }
                _ => false,
            },
            Some(&Op::Alu(a @ (AluOp::Fadd | AluOp::Fmul | AluOp::Fneg), s)) if depth < 16 && width(m, v) == w => {
                let n = if a == AluOp::Fneg { 1 } else { 2 };
                s[..n].iter().all(|x| exact(m, locals, x.val, w, depth + 1))
            }
            _ => false,
        }
    }
    let locals = Locals::of(m, arena)?;
    let uses = arena.alloc_filled(n, 0u16).map_err(oom)?;
    for op in m.instrs {
        op.for_each_src(|s| {
            if let Some(u) = uses.get_mut(s.val.0 as usize) {
                *u = u.saturating_add(1);
            }
        });
    }
    /* a `const` variable's read, read by one operation */
    let const_read = |v: ValueId| {
        uses[v.0 as usize] == 1
            && matches!(m.def(v), Some(&Op::LoadLocal { local, index: None, .. }) if locals.const_init(m, local.0).is_some())
    };
    let mut to = None::<&'a mut [Op]>;
    let put = |c: ValueId, b: [u32; 4], to: &mut Option<&'a mut [Op]>| -> Result<(), PassError> {
        if to.is_none() {
            *to = Some(arena.alloc_copy(m.instrs).map_err(oom)?);
        }
        if let Some(instrs) = to.as_deref_mut() {
            instrs[c.0 as usize] = super::from_ir::const_op(m, c, b);
        }
        Ok(())
    };
    let make = |c: ValueId, to: &mut Option<&'a mut [Op]>| -> Result<(), PassError> {
        let Some(b) = k[c.0 as usize].needed()? else { return Ok(()) };
        put(c, b, to)
    };
    for i in 0..n {
        let v = ValueId(i as u32);
        let Some((a, s)) = tree(v) else { continue };
        /* both operands constant: GLSL's `handle_expression` moves nothing
         * here (it starts a walk only beside an operand that is no
         * constant, opt_algebraic.cpp:266-283) nor in a node below of two
         * constants (:197-198), and Mesa 26.2.1's do_common_optimization
         * folds no constant before do_algebraic, so glsl_to_nir reads the
         * tree as the source has it and NIR folds it in that order. Where
         * one operand is a literal and the other a tree of the same
         * operation with a literal in its chain, `glsl::passes_nir` would
         * move the literal ([`reassociation`]); the other operand made the
         * literal of NIR's value of it leaves `passes_nir` a node of two
         * literals, which it does not walk, and NIR folds the pair as it
         * folds GLSL's (`(vec4(r, ..) * p) * vec4(0.5, ..)` of `const vec4
         * p`, random.basic_expression.fragment.24) */
        if konst(s[0].val) && konst(s[1].val) {
            for at in 0..2 {
                let other = s[1 - at].val;
                if !literal(s[at].val) || literal(other) || !chain_literal(&tree, &literal, a, other) {
                    continue;
                }
                if uses[other.0 as usize] != 1 || !exact(m, &locals, other, width(m, other), 0) {
                    continue;
                }
                if let Some(b) = stepped(m, &locals, k, other, 0) {
                    put(other, b, &mut to)?;
                }
            }
            continue;
        }
        let at = match (konst(s[0].val), konst(s[1].val)) {
            (true, false) => 0,
            (false, true) => 1,
            _ => continue,
        };
        let own = s[at].val;
        /* a `const` variable's read, as the operand or down the other
         * operand's chain of `a`: GLSL's constant propagation makes it
         * the literal of the variable's folded value before
         * `do_algebraic` (its `constant_expression_value`,
         * ir_constant_expression.cpp:920-944, is the same value), and
         * glsl_to_nir's literal is what the translation makes of it, at
         * either precision (one value, converted once where the tree is
         * mediump, as a literal's is) */
        if tree(s[1 - at].val).is_some_and(|(b, _)| b == a) {
            if const_read(own) {
                make(own, &mut to)?;
            }
            let mut stack = [ValueId(0); 64];
            stack[0] = s[1 - at].val;
            let mut sp = 1;
            while sp > 0 {
                sp -= 1;
                let Some((b, t)) = tree(stack[sp]) else { continue };
                if b != a {
                    continue;
                }
                for x in &t[..2] {
                    if konst(x.val) {
                        if const_read(x.val) {
                            make(x.val, &mut to)?;
                        }
                    } else if sp < stack.len() {
                        stack[sp] = x.val;
                        sp += 1;
                    }
                }
            }
        }
        let Some(met) = meets(&tree, &konst, a, s[1 - at].val, 0) else { continue };
        /* the constant to make a literal: this operation's own (highp, or
         * at any precision a literal's negation, which no width rounds:
         * fp16 rounds to nearest even, symmetric about zero, so the half of
         * `-1.0` is the negated half of `1.0`; `float(-66.875) * float(d) *
         * -1.0 * af`, deqp_snsq_allf_f82), or, beside a literal of this
         * operation, the one GLSL's walk meets (any precision: GLSL swaps
         * the literal next to it, and NIR folds the pair in fp32 as it
         * folds the literal made of it). A `const` variable's read met
         * there was made its literal above (`(l * C) * (T * g)` of `const
         * vec4 l, g`, GLSL's `g * (T * (l * C))`,
         * random.all_features.vertex.14) */
        /* both a literal's negation (`(f * -0.25) * -1.25`: the parser
         * makes each `ir_unop_neg` of a literal, ast_to_hir.cpp:1504-1513):
         * GLSL swaps the outer one with the inner one's partner, `(-1.25 *
         * -0.25) * f`, and NIR folds the pair; each made its literal (the
         * same value at any width, as above), `glsl::passes_nir` makes the
         * same swap of two literals. The tree then holds two constants, so
         * it is no reduction for either (`is_reduction`,
         * opt_rebalance_tree.cpp:207-217; GLSL's, of a negation, is none
         * either: :248-253) */
        if negated_literal(m, s[at].val, 0)
            && negated_literal(m, met, 0)
            && uses[s[at].val.0 as usize] == 1
            && uses[met.0 as usize] == 1
        {
            make(met, &mut to)?;
            make(s[at].val, &mut to)?;
            continue;
        }
        let own_exact = m.prec_of(v) == Prec::High || negated_literal(m, s[at].val, 0);
        let c = if (literal(met) || const_read(met)) && own_exact {
            s[at].val
        } else if literal(s[at].val) || const_read(s[at].val) {
            /* a `const` variable's read was made its literal above */
            met
        } else {
            continue;
        };
        if literal(c) || const_read(c) || uses[c.0 as usize] != 1 || !exact(m, &locals, c, width(m, c), 0) {
            continue;
        }
        make(c, &mut to)?;
    }
    let Some(instrs) = to else { return Ok(None) };
    let origin = arena.alloc_copy(m.origin).map_err(oom)?;
    dead(m, instrs, origin, arena)?;
    Ok(Some(Module { instrs, origin, ..*m }))
}

/// The source `s` reads its value whole, its `w` lanes in order.
fn whole(m: &Module<'_>, s: Src, w: usize) -> bool {
    width(m, s.val) == w && (0..w).all(|i| usize::from(s.swizzle[i]) == i)
}

/// Whether `v` is a float literal's negation (`fneg` of a literal, or of
/// such a negation): its value is the same at any width.
fn negated_literal(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
    match m.def(v) {
        Some(&Op::Alu(AluOp::Fneg, s)) if depth < 16 => {
            matches!(m.def(s[0].val), Some(Op::ConstF32(_))) || negated_literal(m, s[0].val, depth + 1)
        }
        _ => false,
    }
}

/// Whether, in the chain of `a` from `v` down, a literal stands beside an
/// operand that is no literal: where both are literals the walk of
/// `reassociate_constant` (glsl.rs) stops and moves nothing, as GLSL's
/// (opt_algebraic.cpp:175-216).
fn chain_literal(
    tree: &dyn Fn(ValueId) -> Option<(AluOp, [Src; 3])>,
    literal: &dyn Fn(ValueId) -> bool,
    a: AluOp,
    v: ValueId,
) -> bool {
    let mut stack = [ValueId(0); 64];
    stack[0] = v;
    let mut sp = 1;
    while sp > 0 {
        sp -= 1;
        let Some((b, t)) = tree(stack[sp]) else { continue };
        if b != a || (literal(t[0].val) && literal(t[1].val)) {
            continue;
        }
        for x in &t[..2] {
            if literal(x.val) {
                return true;
            }
            if sp < stack.len() {
                stack[sp] = x.val;
                sp += 1;
            }
        }
    }
    false
}

/// NIR's value of the constant tree at `v` (literals, `const` variables'
/// reads, `fadd`, `fmul` and `fneg`; [`reassociated`]'s `exact`), in its
/// own lanes, as nir_opt_constant_folding makes it: each operation in fp32,
/// and in a tree lower_precision lowered (`Prec::Medium`,
/// lower_precision.cpp:725-752) each operand converted to fp16 and each
/// result rounded to it (`_mesa_float_to_half`, round to nearest even), so
/// the literal made of it converts to the same half.
fn stepped(m: &Module<'_>, locals: &Locals<'_>, k: &[K], v: ValueId, depth: u32) -> Option<[u32; 4]> {
    let half = |x: f32| crate::shaderc::online::mesa_fold::f16_to_f32(crate::shaderc::online::mesa_fold::f32_to_f16(x));
    /* a grafted local's read is its right-hand side, read whole
     * ([`reassociated`]'s `exact`) */
    if let (Some(Op::LoadLocal { local, index: None, .. }), Some(s)) = (m.def(v), locals.grafted_store(m, v)) {
        if locals.const_init(m, local.0).is_none() && depth < 16 {
            return stepped(m, locals, k, s.val, depth + 1);
        }
    }
    match m.def(v)? {
        Op::ConstF32(_) | Op::LoadLocal { .. } => match k.get(v.0 as usize)? {
            K::Yes(b) => Some(*b),
            _ => None,
        },
        &Op::Alu(a @ (AluOp::Fadd | AluOp::Fmul | AluOp::Fneg), s) if depth < 16 => {
            let medium = m.prec_of(v) == Prec::Medium;
            let n = if a == AluOp::Fneg { 1 } else { 2 };
            let mut x = [[0f32; 4]; 2];
            for (j, src) in s[..n].iter().enumerate() {
                let b = stepped(m, locals, k, src.val, depth + 1)?;
                x[j] = src.swizzle.map(|c| {
                    let l = f32::from_bits(b[c as usize & 3]);
                    if medium {
                        half(l)
                    } else {
                        l
                    }
                });
            }
            let mut out = [0u32; 4];
            for i in 0..4 {
                let r = match a {
                    AluOp::Fadd => x[0][i] + x[1][i],
                    AluOp::Fmul => x[0][i] * x[1][i],
                    _ => -x[0][i],
                };
                out[i] = if medium { half(r) } else { r }.to_bits();
            }
            Some(out)
        }
        _ => None,
    }
}

/// [`reassociated`] for an integer sum or product (`Origin::Plain` `iadd`
/// or `imul`): GLSL's `reassociate_constant` takes any type and any
/// constant expression for a constant (`constant_expression_value`,
/// opt_algebraic.cpp:256-262), so in `int(n) * i * r` with `const int i`
/// it swaps `r` with `int(n)` (random.conditionals.fragment.88). Each
/// constant expression that is no literal, met as an operand of such a
/// tree where one operand of a node is a constant and the other a tree of
/// the same operation, is made the literal of its value, so the walk of
/// `glsl::passes_nir` (`Tree::reassoc_op`) meets it as GLSL's does. Taken
/// only where NIR's value is GLSL's bit for bit: a `const` variable's read
/// (GLSL's constant propagation makes it that literal before glsl_to_nir)
/// or a tree of integer literals, `iadd`, `imul` and `ineg` (two's
/// complement arithmetic, the same in both folds); any other stays for
/// [`reassociation`] to refuse.
pub(super) fn reassociated_int<'a>(
    m: &Module<'a>,
    k: &[K],
    arena: &Arena<'a>,
) -> Result<Option<Module<'a>>, PassError> {
    let n = m.instrs.len();
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let tree = |v: ValueId| match m.def(v) {
        Some(&Op::Alu(a @ (AluOp::Iadd | AluOp::Imul), s)) if m.origin_of(v) == Some(Origin::Plain) => Some((a, s)),
        _ => None,
    };
    let konst = |v: ValueId| k.get(v.0 as usize).is_some_and(|x| x.is_const());
    /* a `const` variable's read, or a tree of integer literals, `iadd`,
     * `imul` and `ineg` */
    fn exact(m: &Module<'_>, locals: &Locals<'_>, v: ValueId, depth: u32) -> bool {
        match m.def(v) {
            Some(Op::ConstI32(_)) => true,
            Some(&Op::LoadLocal { local, index: None, .. }) => locals.const_init(m, local.0).is_some(),
            Some(&Op::Alu(a @ (AluOp::Iadd | AluOp::Imul | AluOp::Ineg), s)) if depth < 16 => {
                let n = if a == AluOp::Ineg { 1 } else { 2 };
                s[..n].iter().all(|x| exact(m, locals, x.val, depth + 1))
            }
            _ => false,
        }
    }
    let locals = Locals::of(m, arena)?;
    let uses = arena.alloc_filled(n, 0u16).map_err(oom)?;
    for op in m.instrs {
        op.for_each_src(|s| {
            if let Some(u) = uses.get_mut(s.val.0 as usize) {
                *u = u.saturating_add(1);
            }
        });
    }
    /* the literal `c` becomes, if it is one to make */
    let value = |c: ValueId| -> Result<Option<[u32; 4]>, PassError> {
        if matches!(m.def(c), Some(Op::ConstI32(_))) || uses[c.0 as usize] != 1 || !exact(m, &locals, c, 0) {
            return Ok(None);
        }
        k[c.0 as usize].needed()
    };
    let mut to = None::<&'a mut [Op]>;
    let make = |c: ValueId, to: &mut Option<&'a mut [Op]>| -> Result<(), PassError> {
        let Some(b) = value(c)? else { return Ok(()) };
        if to.is_none() {
            *to = Some(arena.alloc_copy(m.instrs).map_err(oom)?);
        }
        if let Some(instrs) = to.as_deref_mut() {
            instrs[c.0 as usize] = super::from_ir::const_op(m, c, b);
        }
        Ok(())
    };
    for i in 0..n {
        let Some((a, s)) = tree(ValueId(i as u32)) else { continue };
        /* both operands constant: GLSL moves nothing here
         * (opt_algebraic.cpp:266-283) nor below (each node of constants,
         * :197-198); made literals too, the walk of `glsl::passes_nir`
         * stops at them as GLSL's does, and [`reassociation`] has no
         * hidden constant to refuse */
        let at = match (konst(s[0].val), konst(s[1].val)) {
            (true, false) => 0,
            (false, true) => 1,
            (true, true) if tree(s[1].val).is_some_and(|(b, _)| b == a) => 0,
            (true, true) => 1,
            _ => continue,
        };
        if !tree(s[1 - at].val).is_some_and(|(b, _)| b == a) {
            continue;
        }
        make(s[at].val, &mut to)?;
        /* the constants down the other operand's chain of `a` */
        let mut stack = [ValueId(0); 64];
        stack[0] = s[1 - at].val;
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let Some((b, t)) = tree(stack[sp]) else { continue };
            if b != a {
                continue;
            }
            for x in &t[..2] {
                if konst(x.val) {
                    make(x.val, &mut to)?;
                } else if sp < stack.len() {
                    stack[sp] = x.val;
                    sp += 1;
                }
            }
        }
    }
    let Some(instrs) = to else { return Ok(None) };
    let origin = arena.alloc_copy(m.origin).map_err(oom)?;
    dead(m, instrs, origin, arena)?;
    Ok(Some(Module { instrs, origin, ..*m }))
}
