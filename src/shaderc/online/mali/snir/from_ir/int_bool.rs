// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Int and bool values (#11251, item D, "M2"): int and bool constants,
//! uniforms and locals, the conversions, the compares and their
//! reductions, the logic and the integer arithmetic of GLSL ES 1.00, as
//! glsl_to_nir makes them (paths under `src/compiler/glsl/` of Mesa
//! 26.2.1).
//!
//! The types, as glsl_to_nir gives them: an int is 32 bits, a bool 1 bit
//! (`glsl_get_bit_size`, so a bool variable is read 1-bit wide, a bool
//! constant is a 1-bit `load_const`). panfrost has no 16-bit int
//! (pan_screen.c:591 `caps->int16 = false`), so no int value is lowered
//! by precision; an int uniform declared mediump is still the M3 guard's
//! ([`scope::owns`]).
//!
//! The operations (glsl_to_nir.cpp:2145-2614), with `fp_math_ctrl` as each
//! case sets it (the builder keeps the flags an opcode takes,
//! `nir_op_valid_fp_math_ctrl`):
//!
//! - `ir_binop_less` / `ir_binop_gequal`: `flt`, `fge` (`ilt`, `ige` on
//!   ints), `preserve_inf` (:2443-2460). GLSL IR has no `>` or `<=`:
//!   ast_to_hir swaps the operands (ast_to_hir.cpp:1574-1582), so `a > b`
//!   is `less(b, a)` and `a <= b` is `gequal(b, a)`, `b` evaluated first.
//!   The front end's `Flt(x, y)` is `x < y` and its `Fle(x, y)` is `x <=
//!   y`, built for `>=` and `<=` with the source's operands in the same
//!   swap; so `Fle(x, y)` is `fge(y, x)`. The IR keeps the source's order
//!   of evaluation (left, then right), which for `>` and `<=` is not
//!   GLSL's: the right operand's instructions are moved ahead
//!   ([`Tx::reorder`]).
//! - `ir_binop_equal` / `nequal` and `all_equal` / `any_nequal`: `feq`,
//!   `fneu` (`preserve_nan | preserve_inf`), `ieq`, `ine`; on vectors
//!   `ball_fequalN`, `bany_fnequalN`, `ball_iequalN`, `bany_inequalN`
//!   (:2463-2510). ast_to_hir makes `==` and `!=` `all_equal` and
//!   `any_nequal` (`do_comparison`); the front end makes a component
//!   compare and a `Ball` or `Bany` of it, which is that one operation.
//! - `ir_unop_logic_not`: `inot`; `&&`, `||`, `^^`: `iand`, `ior`, `ixor`
//!   (:2152, :2426-2434), when ast_to_hir makes them an expression: `&&`
//!   and `||` are an `if` when the right operand needs statements
//!   (ast_to_hir.cpp:1664-1730), which cf.rs builds.
//! - `ir_binop_add`, `sub`, `mul`, `div` on ints: `iadd`, `isub`, `imul`,
//!   `idiv` (:2375-2421); `ir_unop_neg`: `ineg` (:2155-2158).
//! - The built-ins (builtin_functions.cpp:7664-7733): `lessThan`,
//!   `lessThanEqual`, `greaterThan`, `greaterThanEqual`, `equal`,
//!   `notEqual` are one compare of their parameters each, swapped for
//!   `lessThanEqual` and `greaterThan` as the operators are; `not` is
//!   `logic_not`; `any(v)` and `all(v)` are `any_nequal(v, false)` and
//!   `all_equal(v, true)`, the constant of `v`'s lanes read after `v`.
//! - The conversions (`int()`, `float()`, `bool()` of one value, which
//!   ast_function makes one `ir_unop` of conversion, `convert_component`):
//!   `nir_type_convert` (:2245-2252): `i2f32`, `f2i32`, `b2f32`,
//!   `b2i32`; to bool, `fneu x, 0.0` and `ine x, 0`, the zero a
//!   `load_const` of the operand's width made after the operand
//!   (nir_builder.c:679-697), no `fp_math_ctrl`. A constructor converts
//!   each argument at its own width (ast_function.cpp:2421-2425), and a
//!   conversion of constants is a constant (`glsl_const::fold`).
//!
//! What the IR has in place of GLSL's, and the shapes refused by name
//! ([`int_bool`]):
//!
//! - A bool uniform is read as an int and made a bool with `I2b` (lower.rs
//!   `bool_from_block`); glsl_to_nir reads the bool variable, 1 bit: the
//!   `I2b` is the read itself.
//! - A `Bcsel` the origin table calls a `?:` (`Origin::Select`) is an `if`
//!   in GLSL IR (ast_to_hir.cpp:1985-2010), cf.rs's. Any other `Bcsel` is
//!   refused: a matrix or struct `==` folds its columns with one where
//!   GLSL has `logic_and`.
//! - `&&` or `||` whose right operand needs statements in ast_to_hir (a
//!   call, a vector constructor): an `if`, cf.rs's.
//! - `any` or `all` of a vector the front end does not read whole: the
//!   argument's width is not kept.
//! - A conversion of a variable stored once with constants and no
//!   declaration's mark: a global `const`, which GLSL folds where it is
//!   read; the IR does not tell a global from a local.
//! - A constructor whose value nothing reads (an expression statement):
//!   GLSL discards it.
//! - The ES 3.00 integer operations (`%`, shifts, the bitwise operators
//!   on ints, `uint`): not built.

use super::super::glsl_const::K;
use super::*;
use crate::shaderc::online::ir::ValueKind;

/// The base type, bit size and lanes (zero past the constant's width) of
/// the IR constant `v`.
pub(super) fn konst(m: &Module<'_>, v: ValueId) -> Option<(BaseType, u8, [u64; 4])> {
    Some(match *m.def(v)? {
        Op::ConstF32(b) => (BaseType::Float, 32, b.map(u64::from)),
        Op::ConstI32(b) => (BaseType::Int, 32, b.map(|x| u64::from(x as u32))),
        Op::ConstBool(b) => (BaseType::Bool, 1, b.map(u64::from)),
        _ => return None,
    })
}

/// The value `v` is a constant of the IR (a float, an int or a bool).
pub(in super::super) fn is_konst(m: &Module<'_>, v: ValueId) -> bool {
    konst(m, v).is_some()
}

/// `glsl_get_bit_size` of a variable of base `base`: 1 for a bool, else 32.
pub(super) fn bits_of(base: BaseType) -> u8 {
    if base == BaseType::Bool {
        1
    } else {
        32
    }
}

/// (components, rows, columns, base) of an int or bool GL type (a uniform's
/// `gl_type`).
pub(super) fn int_bool_type(gl_type: u16) -> Option<(u8, u8, u8, BaseType)> {
    Some(match gl_type {
        0x1404 => (1, 1, 1, BaseType::Int),
        0x8B53 => (2, 2, 1, BaseType::Int),
        0x8B54 => (3, 3, 1, BaseType::Int),
        0x8B55 => (4, 4, 1, BaseType::Int),
        0x8B56 => (1, 1, 1, BaseType::Bool),
        0x8B57 => (2, 2, 1, BaseType::Bool),
        0x8B58 => (3, 3, 1, BaseType::Bool),
        0x8B59 => (4, 4, 1, BaseType::Bool),
        _ => return None,
    })
}

/// A vector constructor of fewer lanes than the value it converts
/// ([`Tx::convert`]) inside an `if`'s condition: GLSL's `vec_ctor` is not
/// grafted there (cf.rs `cond_marks`), and the translation makes no such
/// variable.
pub(super) fn narrow_in_conds(m: &Module<'_>, conds: &[u8]) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        let Op::Alu(AluOp::I2f | AluOp::F2i | AluOp::B2f | AluOp::B2i | AluOp::F2b | AluOp::I2b, s) = *op else {
            continue;
        };
        if m.splat_of(s[0].val) == Some(Splat::Narrow)
            && width(m, ValueId(i as u32)) > 1
            && conds.get(i) == Some(&super::cf::IN_COND)
        {
            return Err(shape(
                "a vector constructor of a converted wider vector in a condition (GLSL's vec_ctor; not built)",
            ));
        }
    }
    Ok(())
}

/// The base type of a local of scalar type `s`.
pub(super) fn local_base(s: ScalarType) -> BaseType {
    match s {
        ScalarType::F32 => BaseType::Float,
        ScalarType::I32 => BaseType::Int,
        ScalarType::U32 => BaseType::Uint,
        ScalarType::Bool => BaseType::Bool,
    }
}

/// The base type of the value `v`: an int's, a bool's or else a float's.
pub(super) fn base_of(m: &Module<'_>, v: ValueId) -> BaseType {
    match kind(m, v, 0) {
        Some(ValueKind::Int) => BaseType::Int,
        Some(ValueKind::Bool) => BaseType::Bool,
        _ => BaseType::Float,
    }
}

/// The value `v` is an int or a bool (no float), from its operation alone.
pub(in super::super) fn int_or_bool(m: &Module<'_>, v: ValueId) -> bool {
    matches!(kind(m, v, 0), Some(ValueKind::Int | ValueKind::Bool))
}

/// The [`ValueKind`] of `v`, from its operation and, for an operation of
/// any kind (`&&` and the bitwise ones, `Bcsel`), its operands.
fn kind(m: &Module<'_>, v: ValueId, depth: u32) -> Option<ValueKind> {
    use AluOp::*;
    Some(match *m.def(v)? {
        Op::ConstF32(_) => ValueKind::Float,
        Op::ConstI32(_) => ValueKind::Int,
        Op::ConstBool(_) => ValueKind::Bool,
        Op::LoadLocal { local, .. } => ValueKind::of_scalar(m.locals.get(local.0 as usize)?.ty.scalar),
        Op::LoadUniform { dword_off, .. } => {
            let u = m.uniforms.iter().find(|u| {
                (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1)))
                    .contains(&u32::from(dword_off))
            })?;
            ValueKind::of_block_gl_type(u.gl_type)
        }
        Op::LoadInput { slot, .. } => ValueKind::of_input(slot, m.inputs.iter().find(|d| d.slot() == slot)),
        Op::Alu(Iand | Ior | Ixor, s) if depth < 32 => kind(m, s[0].val, depth + 1)?,
        Op::Alu(Bcsel, s) if depth < 32 => kind(m, s[1].val, depth + 1)?,
        Op::Alu(a, _) => a.result_kind([ValueKind::Int; 3]),
        _ => ValueKind::Void,
    })
}

/// The bool uniform's read `I2b` stands for, when its operand is one: the
/// uniform's declaration is a bool or a bool vector (lower.rs
/// `bool_from_block`).
fn bool_uniform(m: &Module<'_>, s: Src) -> bool {
    let Some(&Op::LoadUniform { dword_off, .. }) = m.def(s.val) else { return false };
    m.uniforms.iter().any(|u| {
        (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1))).contains(&u32::from(dword_off))
            && matches!(int_bool_type(u.gl_type), Some((.., BaseType::Bool)))
    })
}

/// The pass of the int and bool values before the walk: the refusals of
/// the module doc, and the compares a `Ball` or `Bany` reduces, which are
/// that reduction's operation (marked `absorbed`: not made, the reduction
/// reads their operands).
pub(super) fn int_bool(m: &Module<'_>, uses: &[u16], absorbed: &mut [bool]) -> Result<(), PassError> {
    use AluOp::*;
    for (i, op) in m.instrs.iter().enumerate() {
        let v = ValueId(i as u32);
        let origin = m.origin_of(v);
        /* a built-in's expansion is its body's (call.rs) */
        if matches!(origin, Some(Origin::Step | Origin::Builtin { .. })) {
            continue;
        }
        match *op {
            /* a `?:`: an if (cf.rs) */
            Op::Alu(Bcsel, _) if matches!(origin, Some(Origin::Select { .. })) => {}
            Op::Alu(Bcsel, _) => {
                return Err(shape(
                    "a select (?: is an if in GLSL IR, ast_to_hir.cpp:1985-2010, M4; a matrix or struct == is a \
                     logic_and)",
                ))
            }
            Op::Alu(
                Imod | Ishl | Ishr | Udiv | Umod | Ushr | Ult | Ule | Imin | Imax | Umin | Umax | Inot | U2f | F2u,
                _,
            ) => return Err(shape("an ES 3.00 integer operation (not built)")),
            Op::Alu(Ball | Bany, s) => {
                let c = s[0].val;
                let want = if matches!(op, Op::Alu(Ball, _)) { [Feq, Ieq] } else { [Fne, Ine] };
                let ok = matches!(m.def(c), Some(&Op::Alu(a, _)) if want.contains(&a))
                    && uses.get(c.0 as usize) == Some(&1)
                    && m.origin_of(c) == Some(Origin::Plain);
                if !ok {
                    return Err(shape("a reduction (Ball, Bany) of no compare of its own (not GLSL's == or !=)"));
                }
                absorbed[c.0 as usize] = true;
            }
            /* `&&` or `||` whose right operand GLSL evaluates in
             * statements: an if (cf.rs) */
            Op::Alu(Iand | Ior, _) if statement_logic(m, v) => {}
            /* glsl_const::fold makes a conversion of constants its value
             * (ast_function.cpp:2421-2445) */
            Op::Alu(I2f | F2i | B2f | B2i | F2b | I2b, s) if constant_tree(m, s[0].val, 0) => {
                return Err(shape("a conversion of a constant that glsl_const did not fold"))
            }
            /* a global `const` (ast_to_hir.cpp:4841-4873) is a constant
             * where GLSL reads it, and its conversion one too; the IR has
             * the global's store at the top of main with no mark, so
             * glsl_const does not know the value */
            Op::Alu(I2f | F2i | B2f | B2i | F2b | I2b, s) if reads_constant_store(m, s[0].val, 0) => {
                return Err(shape(
                    "a conversion of a variable stored once with a constant expression (a global const, which GLSL \
                     folds; the IR does not mark a global)",
                ))
            }
            _ => {}
        }
    }
    /* a constructor whose value nothing reads (an expression statement):
     * GLSL discards it, the IR keeps its temporary's stores */
    for (l, d) in m.locals.iter().enumerate() {
        let of = |op: &Op| matches!(*op, Op::LoadLocal { local, .. } | Op::StoreLocal { local, .. } if local.0 as usize == l);
        let read = m.instrs.iter().any(|op| matches!(*op, Op::LoadLocal { local, .. } if local.0 as usize == l));
        if d.name.is_empty() && !read && m.instrs.iter().any(of) {
            return Err(shape("a constructor whose value nothing reads (an expression statement GLSL discards)"));
        }
    }
    Ok(())
}

/// The value `v` reads a local of the source whose one store is a whole
/// store of constants that is not its declaration's initializer.
fn reads_constant_store(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
    match m.def(v) {
        Some(&Op::LoadLocal { local, index: None, .. }) => {
            let Some(d) = m.locals.get(local.0 as usize) else { return false };
            let full = (1u8 << d.ty.comps.clamp(1, 4)) - 1;
            let mut stores = m.instrs.iter().enumerate().filter_map(|(i, op)| match *op {
                Op::StoreLocal { local: l, src, write_mask, index: None } if l == local => Some((i, src, write_mask)),
                _ => None,
            });
            let (Some((i, src, mask)), None) = (stores.next(), stores.next()) else { return false };
            !d.name.is_empty()
                && mask & full == full
                && !matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Init { .. }))
                && constant_tree(m, src.val, 0)
        }
        Some(&Op::Alu(a, s)) if depth < 16 => s[..a.arity()].iter().any(|x| reads_constant_store(m, x.val, depth + 1)),
        _ => false,
    }
}

/// The value `v` is made of constants alone (floats, ints or bools).
pub(super) fn constant_tree(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
    match m.def(v) {
        Some(Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_)) => true,
        Some(&Op::Alu(a, s)) if depth < 16 => s[..a.arity()].iter().all(|x| constant_tree(m, x.val, depth + 1)),
        _ => false,
    }
}

/// The value `v` is an `&&` or `||` whose right operand ast_to_hir
/// evaluates in statements (ast_to_hir.cpp:1664-1730): an `if` into
/// `and_tmp` or `or_tmp` (cf.rs).
pub(super) fn statement_logic(m: &Module<'_>, v: ValueId) -> bool {
    match m.def(v) {
        Some(&Op::Alu(AluOp::Iand | AluOp::Ior, s)) => {
            kind(m, v, 0) == Some(ValueKind::Bool)
                && !matches!(m.origin_of(v), Some(Origin::Step | Origin::Builtin { .. }))
                && needs_statements(m, s[1].val, 0)
        }
        _ => false,
    }
}

/// ast_to_hir makes statements for the value `v` (the right operand of an
/// `&&` or `||`): it holds a call (a built-in's call, `ir_call`), or a
/// constructor's temporary's read (a vector constructor of a value that is
/// not constant, ast_function.cpp `emit_inline_vector_constructor`). A
/// variable's read or an operation of them is none.
fn needs_statements(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
    if depth > 32 {
        return true;
    }
    if matches!(m.origin_of(v), Some(Origin::Builtin { .. } | Origin::Step)) {
        return true;
    }
    match m.def(v) {
        Some(&Op::LoadLocal { local, .. }) => m.locals.get(local.0 as usize).is_none_or(|d| d.name.is_empty()),
        Some(&Op::Alu(a, s)) => s[..a.arity()].iter().any(|x| needs_statements(m, x.val, depth + 1)),
        _ => false,
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The nir_op and `fp_math_ctrl` of an int or bool operation (the
    /// module doc), its sources rewritten to GLSL's in `s`, and the lanes
    /// its sources are read over (a reduction's, its compare's).
    pub(super) fn int_bool_op(
        &mut self,
        v: ValueId,
        a: AluOp,
        s: &mut [Src; 3],
        comps: u8,
    ) -> Result<(NirOp, u8, u8), PassError> {
        use AluOp::*;
        let m = self.m;
        let inf = fp::PRESERVE_INF;
        let nan_inf = fp::PRESERVE_NAN | fp::PRESERVE_INF;
        Ok(match a {
            Flt => (NirOp::Flt, inf, comps),
            Fle => {
                *s = [s[1], s[0], s[0]];
                (NirOp::Fge, inf, comps)
            }
            Feq => (NirOp::Feq, nan_inf, comps),
            Fne => (NirOp::Fneu, nan_inf, comps),
            /* ir_binop_less and gequal set preserve_inf whatever the type;
             * the int compares take no fp_math_ctrl */
            Ilt => (NirOp::Ilt, inf, comps),
            Ile => {
                *s = [s[1], s[0], s[0]];
                (NirOp::Ige, inf, comps)
            }
            Ieq => (NirOp::Ieq, 0, comps),
            Ine => (NirOp::Ine, 0, comps),
            Ball | Bany => {
                /* the compare this reduces ([`int_bool`]): its operands,
                 * through the reduction's swizzle, over its lanes */
                let c = s[0];
                let Some(&Op::Alu(ca, cs)) = m.def(c.val) else { return Err(shape("a reduction of no compare")) };
                let n = width(m, c.val).clamp(1, 4);
                let float = matches!(ca, Feq | Fne);
                let op = match (a, float, n) {
                    (_, true, 1) => {
                        if a == Ball {
                            NirOp::Feq
                        } else {
                            NirOp::Fneu
                        }
                    }
                    (_, false, 1) => {
                        if a == Ball {
                            NirOp::Ieq
                        } else {
                            NirOp::Ine
                        }
                    }
                    (Ball, true, 2) => NirOp::BallFequal2,
                    (Ball, true, 3) => NirOp::BallFequal3,
                    (Ball, true, _) => NirOp::BallFequal4,
                    (Ball, false, 2) => NirOp::BallIequal2,
                    (Ball, false, 3) => NirOp::BallIequal3,
                    (Ball, false, _) => NirOp::BallIequal4,
                    (_, true, 2) => NirOp::BanyFnequal2,
                    (_, true, 3) => NirOp::BanyFnequal3,
                    (_, true, _) => NirOp::BanyFnequal4,
                    (_, false, 2) => NirOp::BanyInequal2,
                    (_, false, 3) => NirOp::BanyInequal3,
                    (_, false, _) => NirOp::BanyInequal4,
                };
                for k in 0..2 {
                    s[k] = Src { val: cs[k].val, swizzle: c.swizzle.map(|l| cs[k].swizzle[l as usize & 3]) };
                }
                s[2] = s[1];
                (op, if float { nan_inf } else { 0 }, n)
            }
            Bnot => (NirOp::Inot, 0, comps),
            Iand => (NirOp::Iand, 0, comps),
            Ior => (NirOp::Ior, 0, comps),
            Ixor => (NirOp::Ixor, 0, comps),
            Iadd if m.origin_of(v) == Some(Origin::Sub) => {
                s[1] = super::glsl_ir::through(m, s[1]);
                (NirOp::Isub, 0, comps)
            }
            Iadd => (NirOp::Iadd, 0, comps),
            Imul => (NirOp::Imul, 0, comps),
            Idiv => (NirOp::Idiv, 0, comps),
            Ineg => (NirOp::Ineg, inf, comps),
            _ => return Err(shape("an operation outside the step-1 class")),
        })
    }

    /// The int and bool operations made whole here, not by [`Tx::alu`]'s
    /// operand walk: a conversion ([`Tx::convert`]) and the built-ins `any`
    /// and `all` ([`Tx::reduction_call`]). None for another operation.
    pub(super) fn int_bool_whole(&mut self, v: ValueId, a: AluOp, s: [Src; 3]) -> Result<Option<DefId>, PassError> {
        if matches!(a, AluOp::Bany | AluOp::Ball) && matches!(self.m.origin_of(v), Some(Origin::Builtin { .. })) {
            return self.reduction_call(v, a, s).map(Some);
        }
        self.convert(v, a, s)
    }

    /// `any(v)` and `all(v)`: Mesa's bodies are `any_nequal(v, false)` and
    /// `all_equal(v, true)` (builtin_functions.cpp `_any`, `_all`), so
    /// `bany_inequalN` and `ball_iequalN` of `v` and a bool constant of
    /// its lanes, read after it (glsl_to_nir.cpp:2463-2510). The front end
    /// reads the argument with its last lane repeated past its width; an
    /// argument not read whole is refused (its width is not kept).
    fn reduction_call(&mut self, v: ValueId, a: AluOp, s: [Src; 3]) -> Result<DefId, PassError> {
        let m = self.m;
        let x = s[0];
        let n = width(m, x.val).clamp(1, 4);
        let whole = (0..usize::from(n)).all(|i| usize::from(x.swizzle[i]) == i);
        if n < 2 || !whole {
            return Err(shape("a call to any or all of a vector not read whole (its width is not kept)"));
        }
        let op = match (a, n) {
            (AluOp::Bany, 2) => NirOp::BanyInequal2,
            (AluOp::Bany, 3) => NirOp::BanyInequal3,
            (AluOp::Bany, _) => NirOp::BanyInequal4,
            (_, 2) => NirOp::BallIequal2,
            (_, 3) => NirOp::BallIequal3,
            (_, _) => NirOp::BallIequal4,
        };
        let mark = self.mark(self.b.cursor);
        let src = self.src(x, n)?;
        let lane = u64::from(a == AluOp::Ball);
        let var = self.const_temp(BaseType::Bool, &[lane; 4][..usize::from(n)])?;
        let deref = self.b.deref_var(var)?;
        let k = self.load_deref(deref, n)?;
        self.b.fp_math_ctrl = 0;
        let out = self.b.alu_comps(op, 0, &[src, AluSrc::from(k)]);
        self.b.fp_math_ctrl = fp::FAST_MATH;
        let f = if self.uses.get(x.val.0 as usize) == Some(&1) { self.first[x.val.0 as usize] } else { InstrId::NONE };
        self.first[v.0 as usize] = if f.is_none() { self.made_since(mark) } else { f };
        out.map_err(PassError::from)
    }

    /// A conversion (`I2f`, `F2i`, `B2f`, `B2i`, `F2b`, `I2b`; the module
    /// doc), made here; None for another operation. ast_function converts
    /// each argument of a constructor at the argument's own width
    /// (ast_function.cpp:2421-2425), and a vector of one scalar is then the
    /// `ir_swizzle` of the converted scalar (:1526-1530): an operand read
    /// in one lane into several by a constructor ([`Splat::Ctor`]) is
    /// converted in its lane, then swizzled to the width. A bool uniform's
    /// `I2b` is the read itself; any other conversion to bool is
    /// `nir_type_convert`'s `ine x, 0` or `fneu x, 0.0`, the zero of the
    /// operand's width made after the operand (nir_builder.c:679-697).
    fn convert(&mut self, v: ValueId, a: AluOp, s: [Src; 3]) -> Result<Option<DefId>, PassError> {
        use AluOp::*;
        let op = match a {
            I2f => NirOp::I2f32,
            F2i => NirOp::F2i32,
            B2f => NirOp::B2f32,
            B2i => NirOp::B2i32,
            F2b => NirOp::Fneu,
            I2b => NirOp::Ine,
            _ => return Ok(None),
        };
        let m = self.m;
        let comps = width(m, v);
        let x = s[0];
        let lanes = &x.swizzle[..usize::from(comps)];
        let ctor = comps > 1
            && lanes.iter().all(|&l| l == lanes[0])
            && !is_konst(m, x.val)
            && m.splat_of(x.val) == Some(Splat::Ctor);
        /* a constructor of fewer lanes than its argument converts the
         * whole argument, then takes the lanes (ast_function.cpp
         * :2410-2470): a scalar's `dereference_component` (:1216-1230), a
         * vector's `vec_ctor` assigned the lanes
         * (`emit_inline_vector_constructor`, :1503-1625), which
         * do_tree_grafting moves into its one read ([`narrow_in_conds`]) */
        let narrow = m.splat_of(x.val) == Some(Splat::Narrow);
        if narrow && a == I2b && bool_uniform(m, x) {
            return Err(shape("a constructor of a bool uniform's fewer lanes (not built)"));
        }
        let (x, whole) = if narrow { (Src::id(x.val), width(m, x.val)) } else { (x, 0) };
        let w = if ctor {
            1
        } else if narrow {
            whole
        } else {
            comps
        };
        let mark = self.mark(self.b.cursor);
        let src = self.src(x, w)?;
        /* a lowered tree's root read by the 32-bit conversion (precision.rs) */
        let src = self.widen_src(v, x.val, src)?;
        let d = if a == I2b && bool_uniform(m, x) {
            let whole = self.b.sh.def(src.def).comps == w
                && src.swizzle[..usize::from(w)].iter().enumerate().all(|(i, &c)| usize::from(c) == i);
            if whole {
                src.def
            } else {
                self.swizzle(src, w)?
            }
        } else if matches!(a, F2b | I2b) {
            /* nir_imm_zero of the operand's width (nir_builder.c:695) */
            let bits = self.b.sh.def(src.def).bits;
            let zero = self.b.load_const(bits, &[0; 4][..usize::from(w)])?;
            self.b.fp_math_ctrl = 0;
            let out = self.b.alu_comps(op, w, &[src, AluSrc::from(zero)]);
            self.b.fp_math_ctrl = fp::FAST_MATH;
            out?
        } else {
            self.b.alu_comps(op, w, &[src])?
        };
        let d = if ctor { self.swizzle(AluSrc::swz(d, &[0; 4][..usize::from(comps)]), comps)? } else { d };
        let d = if narrow { self.swizzle(AluSrc::swz(d, &s[0].swizzle[..usize::from(comps)]), comps)? } else { d };
        let f = if self.uses.get(x.val.0 as usize) == Some(&1) { self.first[x.val.0 as usize] } else { InstrId::NONE };
        self.first[v.0 as usize] = if f.is_none() { self.made_since(mark) } else { f };
        Ok(Some(d))
    }

    /// GLSL evaluates operand `k` of an operation after the operands
    /// before it, a whole subtree each; for `a > b` and `a <= b` the IR
    /// made `a`'s tree before `b`'s, GLSL's operand order is `b`, `a`
    /// (the module doc). Operand `k`, read by this operation alone and
    /// made, whose instructions all come before an earlier operand's
    /// first one, has its instructions moved to the builder's place (as
    /// [`Tx::reread`] moves a variable's read).
    pub(super) fn reorder(&mut self, s: [Src; 3], k: usize) -> Result<(), PassError> {
        let i = s[k].val.0 as usize;
        let own = matches!(
            self.m.def(s[k].val),
            Some(Op::Alu(..) | Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
        );
        /* a grafted local's read is its right-hand side, made at the read
         * (glsl_ir.rs `grafts`) */
        let made_here = matches!(self.chain[i], Chain::No | Chain::GraftRead(_));
        if !own || self.uses[i] != 1 || !made_here || self.first[i].is_none() {
            return Ok(());
        }
        let last = self.b.sh.def_instr(self.vals[i].def);
        let behind = (0..k).any(|j| {
            let y = s[j].val.0 as usize;
            self.uses.get(y) == Some(&1) && !self.first[y].is_none() && self.follows(self.first[y], last)
        });
        if !behind {
            return Ok(());
        }
        let mut at = self.b.cursor;
        let mut x = self.first[i];
        loop {
            let next = self.b.sh.instr_next(x);
            self.b.sh.instr_move(at, x)?;
            at = Cursor::AfterInstr(x);
            if x == last {
                break;
            }
            x = next;
        }
        self.b.cursor = at;
        Ok(())
    }
}

/// The IR constant of the bits `b` for a value of the kind `v` has (an
/// int, a bool or else a float): what [`glsl_const::fold`] writes for a
/// value GLSL evaluates.
pub(in super::super) fn const_op(m: &Module<'_>, v: ValueId, b: [u32; 4]) -> Op {
    match kind(m, v, 0) {
        Some(ValueKind::Int) => Op::ConstI32(b.map(|x| x as i32)),
        Some(ValueKind::Bool) => Op::ConstBool(b.map(|x| x != 0)),
        _ => Op::ConstF32(b),
    }
}

/// `ir_constant_expression`'s value of the int or bool operation `a` (or
/// a conversion to or from one) on `s`, as ir_expression_operation.py's C
/// expressions compute it (lanes of the result's width `w`; an int's bits
/// as `u32`, a bool's 0 or 1): None for an operation of floats alone,
/// which [`glsl_const`] evaluates itself. `lanes(s)` gives an operand's
/// lanes through its swizzle, or the operand's own [`K`] when it is none;
/// for `a - b` (`Origin::Sub`) `s[1]` is `b` already.
pub(in super::super) fn constant_value(
    a: AluOp,
    s: &[Src; 3],
    origin: Origin,
    w: usize,
    lanes: &dyn Fn(Src) -> Result<[u32; 4], K>,
) -> Option<K> {
    use AluOp::*;
    let float = |b: u32| f32::from_bits(b);
    let x = |k: usize| lanes(s[k]);
    let un = |f: &dyn Fn(u32) -> Result<u32, &'static str>| -> K {
        let a = match x(0) {
            Ok(a) => a,
            Err(other) => return other,
        };
        let mut r = [0u32; 4];
        for c in 0..w {
            match f(a[c]) {
                Ok(y) => r[c] = y,
                Err(what) => return K::Refused(what),
            }
        }
        K::Yes(r)
    };
    let bin = |f: &dyn Fn(u32, u32) -> Result<u32, &'static str>| -> K {
        let (a, b) = match (x(0), x(1)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(other), _) | (_, Err(other)) => return other,
        };
        let mut r = [0u32; 4];
        for c in 0..w {
            match f(a[c], b[c]) {
                Ok(y) => r[c] = y,
                Err(what) => return K::Refused(what),
            }
        }
        K::Yes(r)
    };
    let b = |t: bool| Ok(u32::from(t));
    let i = |u: u32| u as i32;
    Some(match a {
        /* `a - b` reads `b` through the front end's negation (through) */
        /* `a - b`: the caller reads `b` through the front end's
         * negation (glsl_const `through`) */
        Iadd if origin == Origin::Sub => bin(&|p, q| Ok(p.wrapping_sub(q))),
        Iadd => bin(&|p, q| Ok(p.wrapping_add(q))),
        Imul => bin(&|p, q| Ok(i(p).wrapping_mul(i(q)) as u32)),
        Idiv => bin(&|p, q| match (i(p), i(q)) {
            (_, 0) => Ok(0),
            (i32::MIN, -1) => Err("a constant int division that overflows (the host traps)"),
            (p, q) => Ok((p / q) as u32),
        }),
        Ineg => un(&|p| Ok(i(p).wrapping_neg() as u32)),
        I2f => un(&|p| Ok((i(p) as f32).to_bits())),
        F2i => un(&|p| {
            let f = float(p);
            /* C's (int) of a float out of range is undefined */
            if f.is_nan() || f >= 2_147_483_648.0 || f < -2_147_483_648.0 {
                Err("a constant float-to-int conversion out of the int range")
            } else {
                Ok(f as i32 as u32)
            }
        }),
        B2f => un(&|p| Ok(if p != 0 { 1.0f32 } else { 0.0 }.to_bits())),
        B2i => un(&|p| Ok(u32::from(p != 0))),
        F2b => un(&|p| b(float(p) != 0.0)),
        I2b => un(&|p| b(p != 0)),
        Flt => bin(&|p, q| b(float(p) < float(q))),
        Fle => bin(&|p, q| b(float(p) <= float(q))),
        Feq => bin(&|p, q| b(float(p) == float(q))),
        Fne => bin(&|p, q| b(float(p) != float(q))),
        Ilt => bin(&|p, q| b(i(p) < i(q))),
        Ile => bin(&|p, q| b(i(p) <= i(q))),
        Ieq => bin(&|p, q| b(p == q)),
        Ine => bin(&|p, q| b(p != q)),
        Iand => bin(&|p, q| Ok(p & q)),
        Ior => bin(&|p, q| Ok(p | q)),
        Ixor => bin(&|p, q| Ok(p ^ q)),
        Bnot => un(&|p| b(p == 0)),
        Ball | Bany => {
            let v = match x(0) {
                Ok(v) => v,
                Err(other) => return Some(other),
            };
            let r = if a == Ball { v.iter().all(|&l| l != 0) } else { v.iter().any(|&l| l != 0) };
            K::Yes([u32::from(r), 0, 0, 0])
        }
        _ => return None,
    })
}
