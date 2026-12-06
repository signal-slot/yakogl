// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which stages step 1 of the shader NIR takes: the classifier of
//! docs/notes/mali-shader-nir.md, section 1.
//!
//! A stage is in the class when its values are floats, and the int and
//! bool values of GLSL ES 1.00 (from_ir/int_bool.rs: an int or a bool has
//! no 16-bit form on panfrost), with no look-up other than the ones the
//! translation builds ([`look_up_shape`]), in `if`s, loops with `break`
//! and `continue`, and `discard` (from_ir/cf.rs), with no system value, no
//! invariant output. Every other stage is a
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
//!   translation's (from_ir/locals.rs).
//! - A `return` is allowed as the last node of `main` only: the front end
//!   ends every `main` with one, and `nir_lower_returns` removes it.
//!
//! What the program's link does to a stage (`nir_opt_varyings`, row L5 of
//! the note's section 5) is no condition: the class is a condition on the
//! stage before the link, and the pipeline links the two translated stages
//! itself (pipeline.rs `link_stages`), so the link's motion and constants
//! are its own, not facts taken from the old path.
//!
//! A varying or an attribute declared mediump or lowp is in the class (M3a):
//! at the `ssa` point only its variable's precision qualifier shows it
//! (from_ir/io_precision.rs); its read or store becomes 16-bit later, in
//! `nir_lower_mediump_io` (bifrost_nir.c:914-916).
//!
//! A mediump or lowp value is in the class (M3b): `lower_precision`'s
//! 16-bit trees and their conversions, its lowered built-in calls and
//! look-ups, and its locals and uniforms stored at 16 bits
//! (from_ir/precision.rs). Out still: a 16-bit compare or bool
//! conversion, and a mediump matrix local.

use crate::shaderc::online::ir::{
    AluOp, GlslPrecision, IoSlot, Module, Node, Op, Origin, Prec, ScalarType, TexDim, TexLod, ValueId, ValueKind,
};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

use super::from_ir::int_or_bool;
use super::PassError;

/// The pass name of the classifier's refusals.
pub const PASS: &str = "scope::owns";

/// Whether step 1 takes the stage `m` (the front end's module, before
/// `glsl::passes_nir`); `fp16` says whether a uniform is declared mediump
/// or lowp.
pub fn owns(m: &Module<'_>, fp16: &dyn Fn(&str) -> bool) -> Result<(), PassError> {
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
            match m.prec_of(ValueId(i as u32)) {
                Prec::High => {}
                Prec::Unknown => return out("a value of unknown precision (Prec::Unknown)"),
                /* a value of a lowered tree, a lowered built-in call or a
                 * look-up of a mediump or lowp sampler (from_ir/precision.rs) */
                /* a 16-bit compare, `f162b` and `b2f16` (lower_precision.cpp
                 * :797-806) are not built */
                Prec::Medium if of_floats || matches!(op, Op::Alu(AluOp::B2f, _)) => {
                    return out("a mediump compare or bool conversion (16-bit compares, f162b, b2f16: not built)")
                }
                Prec::Medium => {}
                Prec::None => return out("a float value with no precision class"),
            }
        }
    }
    for (l, d) in m.locals.iter().enumerate() {
        let int_bool = match d.ty.scalar {
            ScalarType::F32 => false,
            ScalarType::I32 | ScalarType::Bool => true,
            ScalarType::U32 => return out("a uint local (ES 3.00)"),
        };
        if d.array_len > 1 {
            return out("a local array");
        }
        match m.local_prec.get(l) {
            _ if int_bool => {}
            /* a mediump local is stored at 16 bits (from_ir/precision.rs);
             * a matrix one of a whole variable (from_ir/locals.rs) is not
             * built */
            Some(Prec::Medium) if super::from_ir::is_matrix_local(m, l) => {
                return out("a mediump or lowp matrix local (16-bit, not built)")
            }
            Some(Prec::High | Prec::Medium) => {}
            Some(Prec::Unknown) => return out("a local of unknown precision (Prec::Unknown)"),
            _ => return out("a local of no precision class"),
        }
        /* an array or a struct: several locals of one name; a matrix
         * written whole is one variable (from_ir/locals.rs) */
        let several = m
            .locals
            .iter()
            .enumerate()
            .any(|(k, e)| k != l && core::ptr::eq(e.name, d.name) && super::from_ir::same_body(m, k, l));
        /* a call's parameter: each call's local is a variable of its own
         * (from_ir/user_calls.rs) */
        if !d.name.is_empty()
            && several
            && !super::from_ir::is_matrix_local(m, l)
            && !super::from_ir::is_param_slot(m, l)
        {
            return out("a local of several slots (an array, a struct, or a matrix written by column)");
        }
    }
    if mediump_full_width_call(m) {
        return out("a pow, asin or acos call of a mediump or lowp input (16-bit in Mesa, recorded 32-bit)");
    }
    if mediump_input_to_highp_local(m) {
        return out("a mediump or lowp input stored to a highp local (f2fmp then f2f32 in Mesa, not built)");
    }
    if mediump_compare(m) {
        return out("a compare or bool() of a mediump or lowp input (16-bit in Mesa, recorded 32-bit)");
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
    if m.uses_front_facing {
        return out("gl_FrontFacing");
    }
    if m.reads_builtin_constant {
        return out("a built-in constant (Mesa reads a const variable of its driver's limit)");
    }
    if m.returns_early {
        return out("control flow: a return before the end of main");
    }
    /* glsl_to_nir makes a call's parameters and return value variables,
     * which nir_inline_functions (gl_nir_linker.c:142-151) keeps until
     * nir_lower_vars_to_ssa; the inlined IR keeps them only in its record
     * of the calls (from_ir/user_calls.rs) */
    if m.inlined_calls && m.user_calls.is_empty() {
        return out("a user-defined function call (Mesa's parameter and return variables)");
    }
    if m.outputs.iter().any(|o| o.is_invariant()) {
        return out("an invariant output");
    }
    Ok(())
}

/// Whether a call to `pow`, `asin` or `acos` reads a mediump or lowp input.
///
/// Mesa's `lower_precision` makes a built-in call mediump when each
/// argument is a constant or mediump (`handle_call`, lower_precision.cpp
/// :527-541), so at the `ssa` point such a call works on 16-bit values
/// (`f2fmp` of its arguments). The front end's precision table records
/// these three at 32 bits (lower.rs, the full-width `fpow`, `asin`, `acos`
/// that Mesa runs later), so "a mediump value" does not see them. In a
/// stage that passes the other guards, an argument can be mediump only
/// through a mediump or lowp input; the guard takes any such read, also
/// beside a highp argument (a call Mesa keeps at 32 bits), as it cannot
/// tell a constant Mesa folds from a highp value. M3b's work (item C).
pub(super) fn mediump_full_width_call(m: &Module<'_>) -> bool {
    (0..m.instrs.len()).any(|i| match m.origin_of(ValueId(i as u32)) {
        Some(Origin::Builtin { id, args }) => {
            matches!(crate::shaderc::online::builtin_call::builtin_name(id), Some("pow" | "asin" | "acos"))
                && m.origin_args_of(args).iter().any(|a| mediump_input(m, a.val))
        }
        _ => false,
    })
}

/// Whether a float compare or a float's `bool()` reads a mediump or lowp
/// input.
///
/// `lower_precision` lowers a bool expression whose sources are mediump
/// ("so that it will do comparisons as 16-bit", lower_precision.cpp
/// :156-169): its float sources become `f2fmp` at the `ssa` point
/// (:728-733; `f2b` is `f162b`, :797-806). The front end records such a
/// bool with its tree's class, and "a mediump value" refuses a Medium one;
/// but an argument of a bool constructor records High (`bvec4(in0, b)`
/// with a mediump `in0`, pair `deqp_boolpix_bw_conv_vec2_bvec2_to_bvec4_vs`,
/// where Mesa lowers `f2b(in0)`). As [`mediump_full_width_call`], the
/// guard takes any such read, also beside a highp operand.
pub(super) fn mediump_compare(m: &Module<'_>) -> bool {
    m.instrs.iter().any(|op| match *op {
        Op::Alu(a @ (AluOp::F2b | AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne), s) => {
            s[..a.arity()].iter().any(|x| mediump_input(m, x.val))
        }
        _ => false,
    })
}

/// A store of a read of an input declared mediump or lowp into a highp
/// local (`highp vec4 c = v;` of a mediump varying): Mesa's
/// lower_precision lowers the read and converts it back (`f2fmp`, then
/// `f2f32`), which from_ir/precision.rs does not build yet. Loops show it
/// most (dEQP's `highp float ndx`, `highp vec4 color = v_coord`).
pub(super) fn mediump_input_to_highp_local(m: &Module<'_>) -> bool {
    m.instrs.iter().any(|op| match *op {
        Op::StoreLocal { local, src, .. } => {
            /* a variable of the source: not a constructor's temporary, nor
             * the front end's local of an output */
            let named = m.locals.get(local.0 as usize).is_some_and(|d| {
                d.ty.scalar == ScalarType::F32 && !d.name.is_empty() && !m.outputs.iter().any(|o| o.name == d.name)
            });
            named && m.local_prec_of(local) == Prec::High && mediump_input(m, src.val)
        }
        _ => false,
    })
}

/// The value `v` is a read of an input declared mediump or lowp.
fn mediump_input(m: &Module<'_>, v: ValueId) -> bool {
    match m.def(v) {
        Some(&Op::LoadInput { slot, .. }) => m.inputs.iter().any(|d| d.slot() == slot && d.prec != Prec::High),
        _ => false,
    }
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
                /* int, ivecN, bool, bvecN (from_ir/int_bool.rs) */
                Some(u) if matches!(u.gl_type, 0x1404 | 0x8B53..=0x8B59) => {}
                _ => return out("a uint uniform (ES 3.00)"),
            }
        }
        Op::ConstI32(_) | Op::ConstBool(_) => {}
        Op::LoadUniformIdx { .. } => return out("a uniform read at a run-time index"),
        Op::LoadLocal { index: Some(_), .. } | Op::StoreLocal { index: Some(_), .. } => {
            return out("a local read or written at an index")
        }
        Op::LoadLocal { .. } | Op::StoreLocal { .. } => {}
        Op::LoadInput { slot, .. } => match slot {
            IoSlot::Attrib(_) | IoSlot::Varying(_)
                if ValueKind::of_input(slot, m.inputs.iter().find(|d| d.slot() == slot)) != ValueKind::Float =>
            {
                return out("an int input")
            }
            IoSlot::Attrib(_) if m.stage == SHC_STAGE_VERTEX => {}
            IoSlot::Varying(_) if m.stage == SHC_STAGE_FRAGMENT => {}
            IoSlot::FragCoord => return out("gl_FragCoord"),
            IoSlot::FrontFacing => return out("gl_FrontFacing"),
            IoSlot::PointCoord => return out("gl_PointCoord"),
            _ => return out("a system value input"),
        },
        Op::Tex { .. } | Op::TexSize { .. } => {
            if let Some(what) = look_up_shape(op) {
                return out(what);
            }
        }
        /* demote (from_ir/cf.rs) */
        Op::Discard => {}
        Op::Alu(a, _) => {
            use AluOp::*;
            match a {
                Fadd | Fmul | Ffma | Fmin | Fmax | Fneg | Fabs | Fsign | Frcp | Frsq | Fsqrt | Fexp2 | Flog2 | Fsin
                | Fcos | Ffloor | Fceil | Ftrunc | Ffract | Fdot2 | Fdot3 | Fdot4 => {}
                Fddx | Fddy => return out("a derivative"),
                /* the int and bool operations of GLSL ES 1.00
                 * (from_ir/int_bool.rs) */
                Flt | Fle | Feq | Fne | Iadd | Imul | Idiv | Ineg | Ilt | Ile | Ieq | Ine | B2f | B2i | F2i | I2f
                | F2b | I2b | Bnot | Bany | Ball | Bcsel | Iand | Ior | Ixor => {}
                _ => return out("an ES 3.00 integer operation"),
            }
        }
    }
    Ok(())
}

/// Why the look-up `op` is out of the class, or `None` for one the
/// translation builds (from_ir/tex.rs): a float `sampler2D` or
/// `samplerCube` look-up, implicit, biased or at a level, projective or
/// not, with no offset.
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
