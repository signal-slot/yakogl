// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of faceforward)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `if (dot(Nref, I) < 0.0) return N; else return -N;`
//! (builtin_functions.cpp:7203-7214), inlined as an `if` that assigns the
//! call's return variable.

use super::{dot, op, Arg, NirOp, PassError, Site, Val, KONST_ARG, NO_OVERLOAD};

pub(super) const NAME: &str = "faceforward";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    if args.iter().any(|a| a.konst.is_some()) {
        return Err(KONST_ARG);
    }
    match args {
        [n, i, nref] if n.width == width && i.width == width && nref.width == width => Ok(Kind),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`: N in each branch.
pub(super) fn reads(_: Kind, k: usize) -> u8 {
    if k == 0 {
        2
    } else {
        1
    }
}

/// Whether GLSL grafts a local into the body's read of parameter `k`:
/// never. `dot(Nref, I)` is inside the `if`'s condition, which
/// `do_tree_grafting` does not enter unless the condition is the local
/// itself (opt_tree_grafting.cpp `visit_enter(ir_if *)`:
/// `visit_continue_with_parent`), and the `if` ends the basic block; `N`
/// is read in the branches, other blocks. A local argument stays where
/// its assignment is, and the body reads the variable.
pub(super) fn grafts(_: Kind, _k: usize) -> bool {
    false
}

/// Build the body at `s`: `if (dot(Nref, I) < 0.0) retval = N; else
/// retval = -N;`, then the return variable's read.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, width: u8) -> Result<Val, PassError> {
    let r = s.branch(
        "faceforward_retval",
        width,
        |s| {
            let (nref, i) = (s.param(2)?, s.param(1)?);
            let d = dot(s, nref, i)?;
            let zero = s.imm(0.0)?;
            op(s, NirOp::Flt, 0, &[d, zero])
        },
        |s| s.param(0),
        |s| {
            let n = s.param(0)?;
            op(s, NirOp::Fneg, 0, &[n])
        },
    )?;
    s.expression();
    s.read(r)
}
