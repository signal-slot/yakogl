// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The uniform variables, declared in the order of the source
//! ([`Tx::declare_uniforms`]).
//!
//! glsl_to_nir visits GLSL IR's top-level list in order (`visit_exec_list`,
//! glsl_to_nir.cpp:186) and makes a variable of each `ir_variable` there
//! (`nir_visitor::visit(ir_variable *)`, :442-447), so every uniform the
//! source declares is a variable, in the order of the declarations, read or
//! not: GLSL's dead-code pass before the link keeps the globals
//! (`do_dead_code_unlinked`, opt_dead_code.cpp:166-182). The order matters:
//! the link places the uniforms in the order of their variables.
//!
//! The front end's table (`ir::Module::uniforms`, reflect.rs `reflect`) has
//! the block's uniforms in the order of the declarations, the samplers after
//! them. A structure's member rows are one variable of the structure's
//! type, declared where its first row stands (struct_uniforms.rs). A row
//! the translation does not make a variable of is not declared: a
//! built-in's, a sampler, a uniform of a type other than
//! float, int or bool; nor the compatibility built-in uniforms Mesa declares for a
//! shader with no `#version` (`gl_ModelViewProjectionMatrix` and the
//! others, builtin_variables.cpp:549, the ES 2 defaults leave
//! `compat_shader` set, glsl_parser_extras.cpp:96), which the table does
//! not have. A stage in the class reads none of them (the read is refused,
//! [`Tx::load`], or the stage is out, scope.rs), and Mesa removes a uniform
//! no instruction reads before anything places the uniforms
//! (`nir_remove_dead_variables` of `nir_var_uniform`,
//! gl_nir_linker.c:4146-4152; the pipeline's `vs_link_tail`), so leaving
//! one out changes no other variable's place. Its `decl_var` line is
//! missing from the print, which the comparison with Mesa drops (the
//! note's section 7.2).

/* the scope this code had in the one file: the parent's imports and items */
use super::vars::uniform_type;
use super::*;

impl Tx<'_, '_, '_, '_> {
    /// Each uniform of the module's table that is a float, int or bool
    /// variable, made in
    /// the table's order before the body is walked; [`Tx::uniform_var`]
    /// then finds it made.
    pub(super) fn declare_uniforms(&mut self) -> Result<(), PassError> {
        for (u, d) in self.m.uniforms.iter().enumerate() {
            /* a structure's variable where its first row stands
             * (struct_uniforms.rs); one the translation cannot build is
             * refused where it is read */
            if super::struct_uniforms::declares(self.m, u) {
                match self.struct_uniform_var(u) {
                    Ok(_) | Err(PassError::Refused { .. }) => continue,
                    Err(e) => return Err(e),
                }
            }
            if d.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK
                || d.inner > 1
                || d.name.contains('.')
                || d.name.starts_with("gl_")
            {
                continue;
            }
            /* a float, an int or a bool one (int_bool.rs), in one order */
            let Some((_, rows, cols, base)) = uniform_type(d.gl_type) else { continue };
            self.uniform_var(u, rows, cols, base)?;
        }
        Ok(())
    }
}
