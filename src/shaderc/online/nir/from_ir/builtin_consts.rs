// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Built-in constants (`gl_MaxDrawBuffers` and the others of ES 1.00
//! section 7.4) as Mesa reads them.
//!
//! The front end gives a read of one the integer itself, a constant of its
//! own that the origin table marks (`Origin::BuiltinConstant`, lower.rs
//! `builtin_constant`). GLSL makes each a `const` variable of the
//! driver's limit (Mesa 26.2.1 builtin_variables.cpp `add_const`:
//! `ir_var_auto`, `mediump int`, the limit its constant value and its
//! constant initializer) and reads it through a dereference
//! (ast_to_hir.cpp:2104-2122). glsl_to_nir declares it a `shader_temp`
//! with that initializer (glsl_to_nir.cpp:479-483, :673-676);
//! `nir_lower_variable_initializers` (gl_nir_linker.c:148) stores the
//! initializer at the top of `main` with the shader's other variables',
//! and `nir_lower_global_vars_to_local` makes it a `function_temp` of
//! `main`. Constant folding resolves the read once `nir_lower_vars_to_ssa`
//! has made it the stored constant.
//!
//! So at the translation's point (mod.rs) a read is `deref_var` of the
//! constant's variable and `load_deref`; every read of one constant reads
//! the one variable. The initializers are the shader variables' first:
//! the built-in constants the shader reads, in the reverse of the order
//! `generate_constants` declares them (builtin_variables.cpp:731-769;
//! the linker brings each built-in it uses to the head of the list), then
//! the source's globals (statements.rs). Both orders were read on
//! drm-shim prints of Mesa 26.2.1 (tests/mali_snir_builtinconst.rs).
//!
//! The value is the front end's limit, this driver's (reflect.rs
//! `builtin_constant`), which is what a program reads from
//! `glGetIntegerv` too; Mesa's driver has limits of its own, so a program
//! compared with Mesa's words has the literal Mesa's limit makes it.
//!
//! A built-in constant read where GLSL evaluates the expression (a
//! constructor's or a call's argument, a `const` initializer) is no read
//! of the variable: [`glsl_const::fold`] has made that expression a
//! constant before the translation, and the constant read is the folded
//! one, not this one.

use super::*;

/// The ES 1.00 built-in constants in the order `generate_constants`
/// declares them (Mesa 26.2.1 builtin_variables.cpp:734-769, the
/// `is_version(410, 100)` branch for ES and its `gl_MaxVaryingVectors`).
const DECLARED: [&str; 8] = [
    "gl_MaxVertexAttribs",
    "gl_MaxVertexTextureImageUnits",
    "gl_MaxCombinedTextureImageUnits",
    "gl_MaxTextureImageUnits",
    "gl_MaxDrawBuffers",
    "gl_MaxVertexUniformVectors",
    "gl_MaxFragmentUniformVectors",
    "gl_MaxVaryingVectors",
];

/// `add_const`'s precision: `GLSL_PRECISION_MEDIUM`
/// (builtin_variables.cpp:501-505).
const MEDIUMP: u8 = 2;

/// The value `v`'s built-in constant: its place in [`DECLARED`], or None
/// for a value of no built-in constant. A constant of ES 3.00 alone is
/// refused by name.
pub(super) fn builtin_constant(m: &Module<'_>, v: ValueId) -> Result<Option<usize>, PassError> {
    let Some(Origin::BuiltinConstant { id }) = m.origin_of(v) else { return Ok(None) };
    let name = Origin::builtin_constant_name(id).unwrap_or("");
    match DECLARED.iter().position(|n| *n == name) {
        Some(k) => Ok(Some(k)),
        None => Err(shape("a built-in constant of ES 3.00 (not built)")),
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The variable of the built-in constant [`DECLARED`]`[k]`, made at
    /// its first read: a `mediump int` temporary of its name.
    fn builtin_constant_var(&mut self, k: usize) -> Result<VarId, PassError> {
        let name = DECLARED[k];
        if let Some(var) = self.builtin_constant_made(k) {
            return Ok(var);
        }
        Ok(self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type::vec(BaseType::Int, 1),
            precision: MEDIUMP,
            location: -1,
            location_frac: 0,
            driver_location: 0,
            interpolation: 0,
            centroid: false,
            name,
        })?)
    }

    /// The variable of [`DECLARED`]`[k]` if a read made it (a source's
    /// name cannot begin with `gl_`, ES 1.00 section 3.8).
    fn builtin_constant_made(&self, k: usize) -> Option<VarId> {
        (0..self.b.sh.num_vars()).map(VarId).find(|&v| {
            let var = self.b.sh.var(v);
            var.mode == mode::FUNCTION_TEMP && var.name == DECLARED[k]
        })
    }

    /// A read of the built-in constant [`DECLARED`]`[k]` (the IR value
    /// `v`, of `n` lanes where it is read): `deref_var` of its variable
    /// and `load_deref`, a scalar; a read in more lanes is GLSL's
    /// constructor or swizzle of it, which the reader makes.
    pub(super) fn builtin_constant_read(&mut self, v: ValueId, k: usize, n: u8) -> Result<Val, PassError> {
        if n > 1 && self.m.splat_of(v).is_none_or(|s| s == Splat::None) {
            return Err(shape("a built-in constant read in several lanes (not built)"));
        }
        let var = self.builtin_constant_var(k)?;
        let deref = self.b.deref_var(var)?;
        let def = self.load_deref(deref, 1)?;
        Ok(Val { def, swz: [0; 4] })
    }

    /// `nir_lower_variable_initializers` of the built-in constants the
    /// translation read, at the builder's place: before the globals'
    /// initializers (vars.rs `Tx::initializers_of`), the last declared
    /// first.
    pub(super) fn builtin_constant_initializers(&mut self) -> Result<(), PassError> {
        for k in (0..DECLARED.len()).rev() {
            let Some(var) = self.builtin_constant_made(k) else { continue };
            let value = self.builtin_constant_value(k)?;
            let deref = self.b.deref_var(var)?;
            let c = self.b.load_const(32, &[u64::from(value as u32)])?;
            self.store_deref(deref, c, 1, 1)?;
        }
        Ok(())
    }

    /// The value the front end gave the reads of [`DECLARED`]`[k]`.
    fn builtin_constant_value(&self, k: usize) -> Result<i32, PassError> {
        for (i, op) in self.m.instrs.iter().enumerate() {
            if let (Ok(Some(x)), Op::ConstI32(b)) = (builtin_constant(self.m, ValueId(i as u32)), op) {
                if x == k {
                    return Ok(b[0]);
                }
            }
        }
        Err(shape("a built-in constant's variable with no read"))
    }
}
