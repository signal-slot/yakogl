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
//! them; `ir::Module::uniform_rank` gives each row its declaration's place
//! in the source, by which the rows are declared here, the samplers among
//! the others. A uniform of a structure type is one variable of its type,
//! declared at its first row (uniform_structs.rs). A row the translation
//! does not make a variable of is not declared: a member of a structure
//! the front end has no record of the type of (Mesa's variable is the
//! whole struct), a built-in's, a sampler other than a
//! `sampler2D` or a `samplerCube`, a uniform of a type other than float,
//! int or bool; nor the compatibility built-in uniforms Mesa declares for a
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
use super::tex::sampler_dim_of;
use super::vars::uniform_type;
use super::*;

impl Tx<'_, '_, '_, '_> {
    /// Each uniform of the module's table that is a float, int or bool
    /// variable, or a `sampler2D` or `samplerCube` (tex.rs), made in the
    /// order of the source's declarations (`Module::uniform_rank`; the
    /// table lists the samplers last) before the body is walked;
    /// [`Tx::uniform_var`] and [`Tx::sampler_var`] then find it made. A
    /// module with no record of the places declares the block's uniforms
    /// in the table's order, and tex.rs refuses a look-up beside a read of
    /// one.
    pub(super) fn declare_uniforms(&mut self) -> Result<(), PassError> {
        let m = self.m;
        let ranked = m.uniform_rank.len() == m.uniforms.len();
        let mut order = AVec::new();
        for u in 0..m.uniforms.len() {
            order.push(self.arena, u).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        }
        if ranked {
            /* a struct's rows keep the table's order */
            order.as_mut_slice().sort_unstable_by_key(|&u| (m.uniform_rank[u], u));
        }
        for &u in order.as_slice() {
            let d = m.uniforms[u];
            /* a uniform of a structure type, at its first row
             * (uniform_structs.rs) */
            let structure = m.aggregates.iter().find_map(|x| match *x {
                crate::shaderc::online::ir::Aggregate::Uniform { first, ty } if usize::from(first) == u => Some(ty),
                _ => None,
            });
            if let Some(ty) = structure.filter(|_| ranked) {
                self.uniform_struct_var(u as u16, ty)?;
                continue;
            }
            if d.inner > 1 || d.name.contains('.') || d.name.starts_with("gl_") {
                continue;
            }
            if d.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK {
                if let Some(dim) = sampler_dim_of(d.gl_type).filter(|_| ranked) {
                    self.sampler_var(u, dim)?;
                }
                continue;
            }
            /* a float, an int or a bool one (int_bool.rs), in one order */
            let Some((_, rows, cols, base)) = uniform_type(d.gl_type) else { continue };
            self.uniform_var(u, rows, cols, base)?;
        }
        Ok(())
    }
}
