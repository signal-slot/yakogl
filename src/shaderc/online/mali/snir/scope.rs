// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which stages step 1 of the shader NIR takes: the classifier of
//! docs/notes/mali-shader-nir.md, section 1.
//!
//! A stage is in the class when its body is one block of float values, all
//! at full precision, with no look-up, no discard, no system value, no
//! invariant output and nothing the link moves. Every other stage is a
//! [`PassError::Refused`] that names the first condition it breaks, so a count over
//! the references says why each stage is out.
//!
//! Three conditions are not in the note's table; they come from Mesa's NIR
//! at the `ssa` point (the note's section 7.2), read on the drm-shim dumps
//! of the committed pairs, and from the note's own guard list (section 5):
//!
//! - A varying or an attribute declared mediump or lowp is out (row L4's
//!   guard, M3): `nir_lower_mediump_io` makes its read or store 16-bit,
//!   and the IR does not tell lowp from mediump, which Mesa prints.
//! - A local of more than one slot (a matrix, an array or a struct; the
//!   front end gives each column, element and leaf a local of its own under
//!   the declaration's name, lower.rs `alloc_var`) is out: Mesa indexes such
//!   a variable with a `mov` of a constant, not a constant, so
//!   `nir_lower_vars_to_ssa` treats the access as indirect and keeps the
//!   variable (pair `algfold_189_half`); copy propagation comes later.
//! - A `return` is allowed as the last node of `main` only: the front end
//!   ends every `main` with one, and `nir_lower_returns` removes it.

use crate::shaderc::online::ir::{AluOp, IoKind, IoSlot, Module, Node, Op, Prec, ValueId, ValueKind};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

use super::PassError;

/// The pass name of the classifier's refusals.
pub const PASS: &str = "scope::owns";

/// What the program's link does to the stage (the facts the old path takes
/// from `tests/mali_ref/mod.rs` `compile_pair`): step 1 takes only a stage
/// the link changes nothing in, because `nir_opt_varyings` is not ported
/// (the note's section 5, row L5).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Link {
    /// Expressions of the fragment shader the link moves into the vertex
    /// shader (motion.rs).
    pub moved: usize,
    /// The vertex shader stores a constant lane the link gives the
    /// fragment shader (mod.rs `fs_constants`).
    pub vs_constants: bool,
}

/// Whether step 1 takes the stage `m` (the front end's module, before
/// `glsl::passes_nir`), under the link facts `link`; `fp16` says whether a
/// uniform is declared mediump or lowp.
pub fn owns(m: &Module<'_>, link: &Link, fp16: &dyn Fn(&str) -> bool) -> Result<(), PassError> {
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
            Node::If { .. } => return out("control flow: an if"),
            Node::Loop { .. } => return out("control flow: a loop"),
            Node::Break | Node::Continue => return out("control flow: a break or continue"),
        }
    }
    if !m.has_prec() {
        return out("no precision tables");
    }
    for (i, op) in m.instrs.iter().enumerate() {
        owns_op(m, op)?;
        /* what owns_op lets through makes a float value or none */
        if !matches!(op, Op::StoreOutput { .. } | Op::StoreLocal { .. }) {
            match m.prec_of(ValueId(i as u32)) {
                Prec::High => {}
                Prec::Unknown => return out("a value of unknown precision (Prec::Unknown)"),
                Prec::Medium => return out("a mediump value"),
                Prec::None => return out("a float value with no precision class"),
            }
        }
    }
    for (l, d) in m.locals.iter().enumerate() {
        if d.ty.scalar != crate::shaderc::online::ir::ScalarType::F32 {
            return out("an int or bool local");
        }
        if d.array_len > 1 {
            return out("a local array");
        }
        match m.local_prec.get(l) {
            Some(Prec::High) => {}
            Some(Prec::Unknown) => return out("a local of unknown precision (Prec::Unknown)"),
            _ => return out("a mediump local"),
        }
        /* a matrix, an array or a struct: several locals of one name */
        if !d.name.is_empty() && m.locals[l + 1..].iter().any(|e| core::ptr::eq(e.name, d.name)) {
            return out("a local of several slots (a matrix, array or struct)");
        }
    }
    if m.uniforms.iter().any(|u| fp16(u.name)) {
        return out("a mediump or lowp uniform");
    }
    if m.uses_discard {
        return out("discard");
    }
    if m.uses_front_facing {
        return out("gl_FrontFacing");
    }
    /* glsl_to_nir makes a call's parameters and return value variables,
     * which nir_inline_functions (gl_nir_linker.c:142-151) keeps until
     * nir_lower_vars_to_ssa; the inlined IR has no trace of them */
    if m.inlined_calls {
        return out("a user-defined function call (Mesa's parameter and return variables)");
    }
    /* a varying or an attribute declared mediump or lowp: its store or
     * read becomes 16-bit in nir_lower_mediump_io (bifrost_nir.c:914-916),
     * which is M3 (the note's section 5, row L4); the built-ins keep
     * their own precision (gl_FragColor is mediump, builtin_variables.cpp
     * :1371) */
    let io = |d: &crate::shaderc::online::ir::IoDecl<'_>| {
        matches!(d.kind, IoKind::Attribute | IoKind::Varying) && d.prec != Prec::High
    };
    if m.inputs.iter().chain(m.outputs).any(io) {
        return out("a mediump or lowp varying or attribute (nir_lower_mediump_io, M3)");
    }
    if m.outputs.iter().any(|o| o.is_invariant()) {
        return out("an invariant output");
    }
    if link.moved != 0 {
        return out("the link moves an expression (nir_opt_varyings)");
    }
    if link.vs_constants {
        return out("the link gives the fragment shader a vertex constant (nir_opt_varyings)");
    }
    Ok(())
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
                _ => return out("an int or bool uniform"),
            }
        }
        Op::ConstI32(_) | Op::ConstBool(_) => return out("an int or bool constant"),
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
        Op::Tex { .. } | Op::TexSize { .. } => return out("a texture look-up"),
        Op::Discard => return out("discard"),
        Op::Alu(a, _) => {
            use AluOp::*;
            match a {
                Fadd | Fmul | Ffma | Fmin | Fmax | Fneg | Fabs | Fsign | Frcp | Frsq | Fsqrt | Fexp2 | Flog2 | Fsin
                | Fcos | Ffloor | Fceil | Ftrunc | Ffract | Fdot2 | Fdot3 | Fdot4 => {}
                Fddx | Fddy => return out("a derivative"),
                Flt | Fle | Feq | Fne => return out("a float compare"),
                _ => return out("an int or bool operation"),
            }
        }
    }
    Ok(())
}
