// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The built-in calls whose `<name>_retval` GLSL keeps (paths under
//! `src/compiler/glsl/` of Mesa 26.2.1).
//!
//! ast_to_hir makes a call's value a new temporary `<name>_retval`, which
//! the call writes (ast_function.cpp:667-693). `lower_builtins` inlines a
//! built-in's body (lower_builtins.cpp:53-65): its `return e` becomes the
//! assignment `<name>_retval = e` (ir_function_inlining's
//! `replace_return_with_assignment`, opt_function_inlining.cpp:66-90).
//! `do_tree_grafting` then moves that assignment's right-hand side into the
//! one read of `<name>_retval` where it can (opt_tree_grafting.cpp); where
//! it cannot, the variable stays, and glsl_to_nir stores it and loads it
//! (glsl_to_nir.cpp:1895-1947, `load_deref` of the read).
//!
//! The places this file builds:
//!
//! - A function's bare `return f(x)`: the grafting visitor has no case for
//!   `ir_return` (opt_tree_grafting.cpp:178-300), so `return f_retval`
//!   stays and glsl_to_nir's `ir_return` reads it (glsl_to_nir.cpp
//!   :870-891). user_calls.rs makes the variable in the expanded module
//!   ([`returned`], [`retval_name`]).

use super::*;

/// The built-in call whose result the value `v` is, when a function
/// returns it bare: its name. `None` for any other value.
pub(super) fn returned(m: &Module<'_>, v: ValueId) -> Option<&'static str> {
    match m.origin_of(v) {
        Some(Origin::Builtin { id, .. }) => builtin_call::builtin_name(id),
        _ => None,
    }
}

/// The refusal of a returned built-in call whose `<name>_retval` this
/// path does not build: a 16-bit one.
///
/// lower_precision makes a built-in's `_retval` mediump when its arguments
/// are (find_lowerable_rvalues_visitor::visit_leave(ir_call),
/// lower_precision.cpp:543-581), inlines the lowered body
/// (find_precision_visitor::visit_enter(ir_call), :860-893) and makes the
/// variable 16-bit; the return then converts it to the function's 32-bit
/// type. Not built.
pub(super) fn check_returned(m: &Module<'_>, v: ValueId, scalar: ScalarType) -> Result<(), PassError> {
    if scalar == ScalarType::F32 && m.prec_of(v) == Prec::Medium {
        return Err(shape("a mediump float built-in's call a function returns bare (its 16-bit _retval; not built)"));
    }
    Ok(())
}

/// `<name>_retval`: ast_to_hir's name of the call's temporary
/// (ast_function.cpp:670-672).
pub(super) fn retval_name<'a>(arena: &Arena<'a>, name: &str) -> Result<&'a str, PassError> {
    let mut buf = [0u8; 40];
    let suffix = b"_retval";
    let n = name.len();
    if n + suffix.len() > buf.len() {
        return Err(shape("a built-in's name longer than 32 bytes"));
    }
    buf[..n].copy_from_slice(name.as_bytes());
    buf[n..n + suffix.len()].copy_from_slice(suffix);
    let s = core::str::from_utf8(&buf[..n + suffix.len()]).map_err(|_| shape("a built-in's name not UTF-8"))?;
    arena.alloc_str(s).map_err(|_| PassError::Mali(MaliError::OutOfScratch))
}
