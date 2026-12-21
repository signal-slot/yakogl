// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of cross)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `a.yzx * b.zxy - a.zxy * b.yzx` (builtin_functions.cpp:7160-7173).

use super::{op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "cross";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [a, b] if width == 3 && a.width == 3 && b.width == 3 => {
            if a.product || b.product {
                return Err("a call to cross of a product (GLSL's do_rebalance_tree reads through the body's \
                            swizzle)");
            }
            Ok(Kind)
        }
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    2
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let a = s.param(0)?;
    let a = s.swizzle(a, &[1, 2, 0])?;
    let b = s.param(1)?;
    let b = s.swizzle(b, &[2, 0, 1])?;
    let l = op(s, NirOp::Fmul, 0, &[a, b])?;
    let a = s.param(0)?;
    let a = s.swizzle(a, &[2, 0, 1])?;
    let b = s.param(1)?;
    let b = s.swizzle(b, &[1, 2, 0])?;
    let r = op(s, NirOp::Fmul, 0, &[a, b])?;
    op(s, NirOp::Fsub, 0, &[l, r])
}

#[cfg(test)]
mod tests {
    use super::super::super::from_ir_tests::{refused, vs};
    use crate::shaderc::SHC_STAGE_VERTEX;

    /// The overloads and arguments refused by name.
    #[test]
    fn shapes_outside_the_rules_are_refused_by_name() {
        refused(
            SHC_STAGE_VERTEX,
            &vs("gl_Position = vec4(cross(a.xyz * u.x, u.xyz), 1.0);"),
            "a call to cross of a product",
        );
    }
}
