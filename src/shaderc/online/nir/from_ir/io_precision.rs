// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The precision qualifier of an input's or output's variable (M3a, the
//! note's section 4.6): what Mesa's `ssa` print shows on the `decl_var`
//! line, lowp kept apart from mediump.

use crate::shaderc::online::ir::{GlslPrecision, IoDecl};

use super::{shape, PassError};

/// The `glsl_precision` of the variable of `d`: glsl_to_nir.cpp:468
/// copies `ir_variable::data.precision`, which ast_to_hir.cpp:4222-4225
/// gives a declaration (`select_gles_precision`, :2764-2800: the qualifier
/// written, else the default in force) and builtin_variables.cpp a
/// built-in; the front end keeps it in [`IoDecl::precision`].
///
/// In an ES shader every float input and output has one. None is the
/// declaration of a struct member (the qualifier is the struct variable's,
/// and Mesa's variable is the struct) or a module no front end built.
pub(super) fn of(d: &IoDecl<'_>) -> Result<u8, PassError> {
    match d.precision {
        GlslPrecision::None => Err(shape("an input or output with no precision qualifier (a struct member)")),
        p => Ok(p as u8),
    }
}
