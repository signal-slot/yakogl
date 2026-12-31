// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which stages step 1 of the shader NIR takes: the classifier of
//! docs/notes/mali-shader-nir.md, section 1.
//!
//! A stage is in the class when its values are floats, and the int and
//! bool values of GLSL ES 1.00 (from_ir/int_bool.rs: an int or a bool has
//! no 16-bit form on panfrost), with look-ups
//! (from_ir/tex.rs), in `if`s, loops with `break`
//! and `continue`, and `discard` (from_ir/cf.rs), with no system value but
//! gl_FragCoord, gl_FrontFacing and gl_PointCoord (from_ir/sysvals.rs).
//! An invariant output is in the class (from_ir/invariant.rs: Mesa's
//! `propagate_invariance` and `exact`). Every other stage is a
//! [`PassError::Refused`] that names the first condition it breaks, so a count over
//! the references says why each stage is out.
//!
//! Two conditions are not in the note's table; they come from Mesa's NIR
//! at the `ssa` point (the note's section 7.2), read on the drm-shim dumps
//! of the committed pairs, and from the note's own guard list (section 5):
//!
//! - A local of more than one slot (an array or a struct; the front end
//!   gives each element and leaf a local of its own under the
//!   declaration's name, lower.rs `alloc_var`) is out: Mesa indexes such
//!   a variable with a `mov` of a constant, not a constant, so
//!   `nir_lower_vars_to_ssa` treats the access as indirect and keeps the
//!   variable (pair `algfold_189_half`); copy propagation comes later. A
//!   matrix local, written whole only (`Origin::Column`), is the
//!   translation's (from_ir/locals.rs), and so is a local the front end
//!   records an array or structure of (`Module::aggregates`) and an array
//!   output it holds in locals (from_ir/aggregates.rs), a structure or
//!   array parameter of a call among them (from_ir/local_arrays.rs), and
//!   so is an `in` matrix parameter, its argument copied to it whole
//!   (from_ir/matrix_params.rs), which the body may write by column.
//! - A `return` is allowed anywhere the front end keeps one: the end of
//!   `main`, and where the source has it (lower.rs `keeps_returns`, with
//!   the origin table); `nir_lower_returns` takes it (from_ir/cf.rs
//!   `lower_returns`).
//!
//! What the program's link does to a stage (`nir_opt_varyings`, row L5 of
//! the note's section 5) is no condition: the class is a condition on the
//! stage before the link, and the pipeline links the two translated stages
//! itself (pipeline/link.rs `link_stages`), so the link's motion and constants
//! are its own, not facts taken from the old path.
//!
//! A varying or an attribute declared mediump or lowp is in the class (M3a):
//! at the `ssa` point only its variable's precision qualifier shows it
//! (from_ir/io_precision.rs); its read or store becomes 16-bit later, in
//! `nir_lower_mediump_io` (bifrost_nir.c:914-916).
//!
//! A mediump or lowp value is in the class (M3b): `lower_precision`'s
//! 16-bit trees and their conversions, its 16-bit compares and bool
//! conversions, its lowered built-in calls and look-ups, and its locals
//! and uniforms stored at 16 bits (from_ir/precision.rs), by Mesa's own
//! classes (`Module::mesa_prec`), mediump matrix locals among them
//! (from_ir/locals.rs).

use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::ir::{
    AluOp, GlslPrecision, IoSlot, Module, Node, Op, Prec, ScalarType, TexDim, TexLod, ValueId, ValueKind,
};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

use super::from_ir::int_or_bool;
use super::{MaliError, PassError};

/// The pass name of the classifier's refusals.
pub const PASS: &str = "scope::owns";

/// Whether step 1 takes the stage `m` (the front end's module, before
/// `glsl::passes_nir`); `fp16` says whether a uniform is declared mediump
/// or lowp. What it takes of `arena` it gives back.
pub fn owns(m: &Module<'_>, fp16: &dyn Fn(&str) -> bool, arena: &Arena<'_>) -> Result<(), PassError> {
    let several = several_slots(m, arena)?;
    let owned = owns_with(m, fp16, several);
    // SAFETY: the answer refers to nothing of it.
    unsafe { arena.give_back(several) };
    owned
}

/// Whether each local shares its name with another of the same body: a slot
/// of an array or a structure, or a matrix's column. Worked out once for
/// all: each local looked for among all took time with the square of the
/// inlined calls (issue #36500).
pub(super) fn several_slots<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [bool], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let n = m.locals.len();
    let several = arena.alloc_filled(n, false).map_err(oom)?;
    let body = super::from_ir::declaring_calls(m, arena)?;
    let order = arena.alloc_filled(n, 0u32).map_err(oom)?;
    for (l, o) in order.iter_mut().enumerate() {
        *o = l as u32;
    }
    /* one name is one text of the source: the same place of it */
    let key = |l: u32| {
        let name = m.locals[l as usize].name;
        (body[l as usize], name.as_ptr() as usize, name.len())
    };
    order.sort_unstable_by_key(|&l| key(l));
    for w in order.windows(2) {
        if key(w[0]) == key(w[1]) {
            several[w[0] as usize] = true;
            several[w[1] as usize] = true;
        }
    }
    // SAFETY: nothing refers to them after this.
    unsafe {
        arena.give_back(order);
        arena.give_back(body);
    }
    Ok(several)
}

/// [`owns`] with each local's [`several_slots`].
fn owns_with(m: &Module<'_>, fp16: &dyn Fn(&str) -> bool, several: &[bool]) -> Result<(), PassError> {
    let out = |what| Err(PassError::Refused { pass: PASS, shape: what });
    if m.stage != SHC_STAGE_VERTEX && m.stage != SHC_STAGE_FRAGMENT {
        return out("a stage other than vertex or fragment");
    }
    let nodes = m.nodes_of(m.body);
    for (k, n) in nodes.iter().enumerate() {
        match n {
            Node::Instr(_) => {}
            Node::Return if k + 1 == nodes.len() => {}
            Node::Return => return out("control flow: a return before the end of main"),
            /* from_ir/cf.rs, which refuses what it does not build by name */
            Node::If { .. } | Node::Loop { .. } | Node::Break | Node::Continue => {}
        }
    }
    if !m.has_prec() {
        return out("no precision tables");
    }
    /* A value's class is the one the translation builds it with: Mesa's
     * (`Module::mesa_prec`, from_ir/precision.rs `mesa_classes`), not the
     * old walk's table. That one records Unknown where the old walk has
     * no form for a rounding Mesa's NIR folds itself: the argument of a
     * mediump asin, pow or acos that is not known to vary (lower.rs
     * `full_width_args`; deqp_snsj_trig51's `gl_FragColor - vec4(c, -8,
     * b, a)`, a mediump Fadd, Medium in Mesa's table). A module without
     * Mesa's table keeps the old one; the translation refuses it. */
    let classes = super::from_ir::mesa_classes(m).ok();
    let classes = classes.as_ref().unwrap_or(m);
    for (i, op) in m.instrs.iter().enumerate() {
        owns_op(m, op)?;
        /* what owns_op lets through makes a float, an int or a bool value
         * or none (a store, a discard); an int or a bool has no 16-bit form on panfrost
         * (from_ir/int_bool.rs). A bool made of floats is not exempt:
         * lower_precision lowers a bool expression ("so that it will do
         * comparisons as 16-bit", lower_precision.cpp:156-169), its float
         * sources become f2fmp (:728-733, f2b :797-806), and the front
         * end records that tree's class on the bool (lower.rs
         * `instr_prec`) */
        let of_floats = matches!(op, Op::Alu(AluOp::F2b | AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne, _));
        if !matches!(op, Op::StoreOutput { .. } | Op::StoreLocal { .. } | Op::Discard)
            && (of_floats || !int_or_bool(m, ValueId(i as u32)))
        {
            match classes.prec_of(ValueId(i as u32)) {
                Prec::High => {}
                Prec::Unknown => return out("a value of unknown precision (Prec::Unknown)"),
                /* a value of a lowered tree, a lowered built-in call, a
                 * look-up of a mediump or lowp sampler, a 16-bit compare,
                 * `f162b` or `b2f16` (from_ir/precision.rs) */
                Prec::Medium => {}
                Prec::None => return out("a float value with no precision class"),
            }
        }
    }
    for (l, d) in m.locals.iter().enumerate() {
        let int_bool = match d.ty.scalar {
            ScalarType::F32 => false,
            ScalarType::I32 | ScalarType::U32 | ScalarType::Bool => true,
        };
        if d.array_len > 1 {
            return out("a local array");
        }
        match m.local_prec.get(l) {
            _ if int_bool => {}
            /* a mediump local is stored at 16 bits (from_ir/precision.rs) */
            Some(Prec::High | Prec::Medium) => {}
            Some(Prec::Unknown) => return out("a local of unknown precision (Prec::Unknown)"),
            _ => return out("a local of no precision class"),
        }
        /* an array or a struct: several locals of one name; a matrix
         * written whole is one variable (from_ir/locals.rs) */
        /* a call's parameter: each call's local is a variable of its own
         * (from_ir/user_calls.rs) */
        if !d.name.is_empty()
            && several[l]
            && !super::from_ir::is_matrix_local(m, l)
            && !super::from_ir::is_aggregate_slot(m, l)
            && !super::from_ir::is_param_slot(m, l)
            && !super::from_ir::is_uniform_copy_slot(m, l)
        {
            return out("a local of several slots (an array, a struct, or a matrix written by column)");
        }
    }
    /* `fp16` is what GLSL's passes read a uniform's storage by
     * (glsl.rs `Tree::leaf`), the uniforms' words what the translation
     * declares it by (from_ir/precision.rs `half_uniform`): one answer */
    for (u, d) in m.uniforms.iter().enumerate() {
        if ValueKind::of_block_gl_type(d.gl_type) != ValueKind::Float || d.name.contains('.') {
            continue;
        }
        let half = matches!(m.uniform_word_of(u), Some(GlslPrecision::Medium | GlslPrecision::Low));
        if half != fp16(d.name) {
            return out("a uniform whose precision the two records give apart");
        }
    }
    if m.folds_an_index {
        return out("an index the front end folded to a constant (GLSL indexes at run time by the index's read)");
    }
    /* glsl_to_nir makes a call's parameters and return value variables,
     * which nir_inline_functions (gl_nir_linker.c:142-151) keeps until
     * nir_lower_vars_to_ssa; the inlined IR keeps them only in its record
     * of the calls (from_ir/user_calls.rs) */
    if m.inlined_calls && m.user_calls.is_empty() {
        return out("a user-defined function call (Mesa's parameter and return variables)");
    }
    Ok(())
}

/// An int, uint or bool scalar or vector uniform's GL type.
fn int_uniform(gl_type: u16) -> bool {
    matches!(gl_type, 0x1404 | 0x1405 | 0x8B53..=0x8B59 | 0x8DC6..=0x8DC8)
}

/// The conditions of section 1 on one instruction.
fn owns_op(m: &Module<'_>, op: &Op) -> Result<(), PassError> {
    let out = |what| Err(PassError::Refused { pass: PASS, shape: what });
    match *op {
        Op::ConstF32(_) | Op::StoreOutput { .. } => {}
        Op::LoadUniform { dword_off, .. } => {
            let at = |u: &&crate::shaderc::online::ir::UniformDecl<'_>| {
                (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1)))
                    .contains(&u32::from(dword_off))
            };
            match m.uniforms.iter().find(at) {
                Some(u) if ValueKind::of_block_gl_type(u.gl_type) == ValueKind::Float => {}
                /* int, ivecN, bool, bvecN, uint, uvecN (from_ir/int_bool.rs) */
                Some(u) if int_uniform(u.gl_type) => {}
                _ => return out("a uniform with no declaration"),
            }
        }
        Op::ConstI32(_) | Op::ConstBool(_) => {}
        /* a float, int or bool scalar or vector array of its own variable
         * (from_ir/uniform_index.rs) */
        Op::LoadUniformIdx { base_dw, .. } => match m.uniforms.iter().find(|u| u.dword_off == base_dw) {
            Some(u)
                if (matches!(u.gl_type, 0x1406 | 0x8B50..=0x8B52) || int_uniform(u.gl_type))
                    && (!u.name.contains('.') || !u.name.starts_with("gl_")) => {}
            _ => return out("a uniform read at a run-time index"),
        },
        Op::LoadLocal { index: Some(_), .. } | Op::StoreLocal { index: Some(_), .. } => {
            return out("a local read or written at an index")
        }
        Op::LoadLocal { .. } | Op::StoreLocal { .. } => {}
        Op::LoadInput { slot, .. } => match slot {
            IoSlot::Attrib(_) if m.stage == SHC_STAGE_VERTEX => {}
            IoSlot::Varying(_) if m.stage == SHC_STAGE_FRAGMENT => {}
            /* the system values (from_ir/sysvals.rs) */
            IoSlot::FragCoord | IoSlot::FrontFacing | IoSlot::PointCoord if m.stage == SHC_STAGE_FRAGMENT => {}
            _ => return out("a system value input"),
        },
        /* from_ir/tex.rs */
        Op::Tex { .. } | Op::TexSize { .. } => {}
        /* demote (from_ir/cf.rs) */
        Op::Discard => {}
        Op::Alu(a, _) => {
            use AluOp::*;
            match a {
                Fadd | Fmul | Ffma | Fmin | Fmax | Fneg | Fabs | Fsign | Frcp | Frsq | Fsqrt | Fexp2 | Flog2 | Fsin
                | Fcos | Ffloor | Fceil | Ftrunc | Ffract | Fdot2 | Fdot3 | Fdot4 => {}
                /* dFdx, dFdy and fwidth (builtins/dfdx.rs) */
                Fddx | Fddy => {}
                /* the int and bool operations of GLSL ES 1.00
                 * (from_ir/int_bool.rs) */
                Flt | Fle | Feq | Fne | Iadd | Imul | Idiv | Ineg | Ilt | Ile | Ieq | Ine | B2f | B2i | F2i | I2f
                | F2b | I2b | Bnot | Bany | Ball | Bcsel | Iand | Ior | Ixor => {}
                /* and those of ES 3.00 */
                Imod | Udiv | Umod | Ishl | Ishr | Ushr | Ult | Ule | Imin | Imax | Umin | Umax | Inot | U2f | F2u => {}
            }
        }
    }
    Ok(())
}

/// The form of a look-up only GLSL ES 3.00 has, or `None` for one of ES
/// 1.00's (a float `sampler2D` or `samplerCube`, implicit, biased or at a
/// level, projective or not, with no offset). The translation builds both
/// (from_ir/tex.rs); arch 10's product leaves a stage with one of these to
/// its other path (snir/product.rs `es3_look_ups`).
pub fn look_up_shape(op: &Op) -> Option<&'static str> {
    match *op {
        Op::TexSize { .. } => Some("textureSize"),
        Op::Tex { shadow: true, .. } => Some("a shadow look-up"),
        Op::Tex { ret: ScalarType::I32 | ScalarType::U32, .. } => Some("a look-up of an integer texture"),
        Op::Tex { dim: TexDim::D3 | TexDim::D2Array, .. } => Some("a look-up of a 3D or 2D array texture"),
        Op::Tex { offset: Some(_), .. } => Some("a look-up with a texel offset"),
        Op::Tex { lod: TexLod::Grad { .. }, .. } => Some("a look-up with gradients"),
        Op::Tex { lod: TexLod::Fetch(_), .. } => Some("texelFetch"),
        _ => None,
    }
}
