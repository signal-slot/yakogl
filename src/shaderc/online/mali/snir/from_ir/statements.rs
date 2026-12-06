// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Statement forms that ast_to_hir rewrites before glsl_to_nir (issue
//! #25303). Paths under `src/compiler/glsl/` of Mesa 26.2.1.
//!
//! A global's initializer (`Origin::GlobalInit`). In ES a global's
//! initializer is a constant expression, and ast_to_hir assigns its
//! folded value (ast_to_hir.cpp:4793-4873, `rhs = constant_value`); a
//! `const` global's reads are that constant where GLSL folds them
//! (glsl_const.rs). The assignment is `do_assignment` with an r-value
//! (:4887-4892): `assignment_tmp = K; g = assignment_tmp;`
//! (:1083-1092). glsl_to_nir puts the global instructions in a function of
//! their own (glsl_to_nir.cpp:221-233, `is_tmp_globals_wrapper`), which
//! the link calls first in `main` and inlines; the GLSL passes do not
//! graft its temporary. The variable's constant initializer is the same
//! constant (:4904). `nir_lower_variable_initializers` (gl_nir_linker.c
//! :148) stores, at the top of each function, the shader's variables'
//! initializers in declaration order (only `main`) and then the
//! function's locals', each time from the function's top
//! (nir_lower_variable_initializers.c:66, :110-119), so the locals' come
//! first. In `main` after inlining:
//!
//! 1. `main`'s locals' initializers and its `const_temp`s
//!    ([`Tx::initializers`]);
//! 2. each global's constant initializer, in declaration order;
//! 3. the `const_temp`s of the global instructions (the inlined function's
//!    locals, in the order made);
//! 4. the global instructions, each `assignment_tmp = K; g =
//!    assignment_tmp;`, in the source's order ([`Tx::global_init`]);
//! 5. the body of `main`.
//!
//! The front end stores the global's initializer at the top of `main` in
//! that order; [`glsl_const::fold`] makes its value the constant.

use super::*;
use crate::shaderc::online::ir::{GlslPrecision, LocalId};

/// The globals' constant initializers, in declaration order (the order of
/// their `Origin::GlobalInit` stores): (local, the constant's lanes). The
/// store's value is a constant once [`glsl_const::fold`] folded it; any
/// other is refused.
pub(super) fn global_initializers<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [(u32, [u32; 4])], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let mut out = AVec::new();
    for (i, op) in m.instrs.iter().enumerate() {
        let (Some(Origin::GlobalInit { .. }), &Op::StoreLocal { local, index, src, write_mask }) =
            (m.origin_of(ValueId(i as u32)), op)
        else {
            continue;
        };
        let comps = m.locals.get(local.0 as usize).map_or(0, |d| d.ty.comps);
        let full = (1u8 << comps.clamp(1, 4)) - 1;
        let Some((_, _, b)) = super::int_bool::konst(m, src.val) else {
            return Err(shape("a global's initializer that is no constant (GLSL folds it, ast_to_hir.cpp:4841-4873)"));
        };
        if index.is_some() || write_mask & full != full {
            return Err(shape("a global's initializer of part of a variable"));
        }
        let lanes = src.swizzle.map(|c| b[usize::from(c & 3)] as u32);
        out.push(arena, (local.0, lanes)).map_err(oom)?;
    }
    Ok(out.into_slice())
}

/// A value read through a swizzle of a swizzle (`Splat::Chain`) is
/// refused by name: GLSL's two `ir_swizzle`s are two `mov`s
/// (glsl_to_nir.cpp:2623-2628), which the IR composes into one. A value
/// [`glsl_const::fold`] made a constant is read as the constant.
pub(super) fn chains(m: &Module<'_>) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        if m.splat_of(v) == Some(Splat::Chain) && !int_bool::is_konst(m, v) {
            return Err(shape("a swizzle of a swizzle (GLSL's two ir_swizzles; the IR composes them)"));
        }
    }
    Ok(())
}

/// A read of a one-lane mediump or lowp float variable stored at 32 bits
/// that the precision table puts in a 16-bit tree no 16-bit operation or
/// 16-bit variable reads (`float(b)` of a mediump `b`: the front end's scan takes the
/// constructor for an operation) is refused by name: ast_function.cpp
/// makes no operation of a constructor of one scalar of its own type, and
/// a lone dereference is not lowered (lower_precision.cpp:837-843). A
/// one-lane variable has no swizzle in ES, which would be lowered.
pub(super) fn lone_medium_reads(m: &Module<'_>) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        let v = ValueId(i as u32);
        let one = match *op {
            Op::LoadInput { slot, .. } => m.inputs.iter().any(|d| d.slot() == slot && d.gl_type == 0x1406),
            Op::LoadLocal { local, index: None, .. } => {
                m.locals.get(local.0 as usize).is_some_and(|d| {
                    !d.name.is_empty() && d.ty.scalar == ScalarType::F32 && d.ty.comps == 1 && d.array_len <= 1
                }) && m.local_prec_of(local) != Prec::Medium
                    && !half_const(m, local)
            }
            _ => false,
        };
        if !one || m.prec_of(v) != Prec::Medium {
            continue;
        }
        let mut sixteen = false;
        for (r, op) in m.instrs.iter().enumerate() {
            let mut reads = false;
            op.for_each_src(|s| reads |= s.val == v);
            sixteen |= reads
                && match *op {
                    Op::Alu(..) => m.prec_of(ValueId(r as u32)) == Prec::Medium,
                    /* a 16-bit variable, or a lane of a constructor's
                     * temporary: the constructor's `ir_swizzle` is
                     * lowered ([`lone_ctor_read`]) */
                    Op::StoreLocal { local, write_mask, .. } => {
                        m.local_prec_of(local) == Prec::Medium
                            || half_const(m, local)
                            || m.locals.get(local.0 as usize).is_some_and(|d| {
                                let full = (1u8 << d.ty.comps.clamp(1, 4)) - 1;
                                d.name.is_empty() && write_mask & full != full
                            })
                    }
                    _ => false,
                };
        }
        if !sixteen {
            return Err(shape(
                "a mediump variable of one lane read alone at 32 bits (float(b): GLSL's lone dereference, which \
                 lower_precision does not lower; the precision table has it in a tree)",
            ));
        }
    }
    Ok(())
}

/// The read `v` of a mediump or lowp float variable stored at 32 bits is
/// the whole right-hand side of a store to a vector constructor's 32-bit
/// temporary: `emit_inline_vector_constructor` assigns `ir_swizzle(arg)`
/// (ast_function.cpp:1621-1626), which is no lone dereference, so
/// `lower_precision` lowers it (lower_precision.cpp:837-856): `f2fmp` of
/// the read, the swizzle at 16 bits, and `f2f32` of the root, which the
/// store makes ([`Tx::convert_rhs`]). The front end's precision table has
/// the read at 32 bits.
pub(super) fn lone_ctor_read(m: &Module<'_>, v: ValueId) -> bool {
    if m.prec_of(v) == Prec::Medium || !medium_read(m, v) {
        return false;
    }
    let mut stored = false;
    let mut other = false;
    for op in m.instrs {
        match *op {
            Op::StoreLocal { local, index: None, src, write_mask } if src.val == v => {
                /* a constructor's lane: some of the temporary's lanes */
                let temp = m.locals.get(local.0 as usize).is_some_and(|d| {
                    d.name.is_empty()
                        && write_mask & ((1 << d.ty.comps.clamp(1, 4)) - 1) != (1 << d.ty.comps.clamp(1, 4)) - 1
                });
                stored |= temp && m.local_prec_of(local) != Prec::Medium;
                other |= !temp || m.local_prec_of(local) == Prec::Medium;
            }
            _ => op.for_each_src(|s| other |= s.val == v),
        }
    }
    stored && !other
}

/// The local `l` is a mediump or lowp float `const` (a local's or a
/// global's) that the front end stores at 32 bits (lower.rs `declare_var`:
/// where ast_to_hir folds a read of it, the read is the 32-bit constant).
/// `lower_variables_visitor` lowers the variable all the same
/// (lower_precision.cpp:1018-1060): its stores and reads are 16-bit ones.
pub(super) fn half_const(m: &Module<'_>, l: LocalId) -> bool {
    let Some(d) = m.locals.get(l.0 as usize) else { return false };
    if d.name.is_empty() || d.ty.scalar != ScalarType::F32 || m.local_prec_of(l) == Prec::Medium {
        return false;
    }
    if !matches!(m.local_word_of(l), Some(GlslPrecision::Medium | GlslPrecision::Low)) {
        return false;
    }
    m.instrs.iter().enumerate().any(|(i, op)| {
        matches!(*op, Op::StoreLocal { local, .. } if local == l)
            && matches!(
                m.origin_of(ValueId(i as u32)),
                Some(Origin::Init { konst: true } | Origin::GlobalInit { konst: true })
            )
    })
}

/// The value `v` reads a float variable declared mediump or lowp that is
/// stored at 32 bits (an input, or a local `lower_precision` keeps).
fn medium_read(m: &Module<'_>, v: ValueId) -> bool {
    let word = match m.def(v) {
        Some(&Op::LoadInput { slot, .. }) => m
            .inputs
            .iter()
            .find(|d| d.slot() == slot)
            .filter(|d| vars::float_type(d.gl_type).is_some())
            .map(|d| d.precision),
        /* a mediump local or uniform is stored at 16 bits, and its read
         * at 32 bits is the `f2f32` (precision.rs `narrow_read`) */
        Some(&Op::LoadLocal { local, .. }) => m
            .locals
            .get(local.0 as usize)
            .filter(|d| d.ty.scalar == ScalarType::F32 && !d.name.is_empty() && m.local_prec_of(local) != Prec::Medium)
            .and_then(|_| m.local_word_of(local)),
        _ => None,
    };
    matches!(word, Some(GlslPrecision::Medium | GlslPrecision::Low))
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The global instruction of a global's initializer, the store `v`:
    /// `do_assignment` with an r-value (ast_to_hir.cpp:1083-1092), the
    /// folded constant assigned to an `assignment_tmp` of the constant's
    /// type (no precision, ir_var_temporary), and the temporary to the
    /// global.
    pub(super) fn global_init(&mut self, v: ValueId) -> Result<(), PassError> {
        let Some(&Op::StoreLocal { local, .. }) = self.m.def(v) else {
            return Err(shape("a global's initializer that is no store"));
        };
        let &(_, lanes) =
            self.globals.iter().find(|g| g.0 == local.0).ok_or(shape("a global's initializer that is no store"))?;
        let var = self.local_var(local.0 as usize)?;
        let ty = self.b.sh.var(var).ty;
        /* the temporary has the constant's type: a 16-bit global's is a
         * float (lower_precision lowers the variable, not the constant) */
        let ty = if ty.base == BaseType::Float16 { Type { base: BaseType::Float, ..ty } } else { ty };
        let tmp = self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty,
            precision: 0,
            location: -1,
            location_frac: 0,
            driver_location: 0,
            interpolation: 0,
            name: "assignment_tmp",
        })?;
        let comps = ty.vec;
        let full = (1u8 << comps) - 1;
        /* assignment_tmp = K: the temporary's deref, then the constant's
         * `const_temp` read (glsl_to_nir.cpp:1918-1919, :2833-2847) */
        let deref = self.lhs(tmp)?;
        let k = self.const_temp(ty.base, &lanes.map(u64::from)[..usize::from(comps)])?;
        let d = self.b.deref_var(k)?;
        let value = self.load_deref(d, comps)?;
        self.store_deref(deref, value, comps, full)?;
        self.end_statement()?;
        /* g = assignment_tmp, `f2fmp` of it for a 16-bit global
         * (`lower_variables_visitor`, lower_precision.cpp:1160-1191) */
        let deref = self.lhs(var)?;
        let d = self.b.deref_var(tmp)?;
        let value = self.load_deref(d, comps)?;
        let value = self.convert_rhs(value, self.var_bits(var))?;
        self.store_deref(deref, value, comps, full)?;
        self.end_statement()?;
        /* the constants read so far are the global instructions' */
        self.wrapper_consts = self.consts.len();
        Ok(())
    }
}
