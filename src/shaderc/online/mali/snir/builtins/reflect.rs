// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of reflect)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `I - 2.0 * (dot(N, I) * N)` of vectors or floats (builtin_functions.cpp
//! :7217-7227).

use super::{dot, op, refused, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "reflect";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [i, n] if i.width == width && n.width == width => {
            /* floats: do_rebalance_tree reads into a product, and a
             * second constant in the reduction stops it */
            if width == 1 && (i.product || i.konst.is_some()) {
                return Err("a call to reflect of floats whose I is a product or a constant (GLSL's \
                            do_rebalance_tree)");
            }
            /* `2.0 * (dot(N, I) * N)`: reassociate_constant swaps the 2.0
             * with a constant N or a constant inside a product N */
            if n.product || n.konst.is_some() {
                return Err("a call to reflect whose N is a product or a constant (GLSL's reassociate_constant \
                            moves the body's 2.0)");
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
pub(super) fn build<S: Site>(s: &mut S, _: Kind, width: u8) -> Result<Val, PassError> {
    s.expression();
    if width == 1 {
        return build_float(s);
    }
    let i = s.param(0)?;
    let two = s.imm(2.0)?;
    let (n, i2) = (s.param(1)?, s.param(0)?);
    let d = dot(s, n, i2)?;
    let n2 = s.param(1)?;
    let m = op(s, NirOp::Fmul, 0, &[d, n2])?;
    let m = op(s, NirOp::Fmul, 0, &[two, m])?;
    op(s, NirOp::Fsub, 0, &[i, m])
}

/// Of floats: `2.0 * ((N * I) * N)` is one reduction of `*`, which
/// do_rebalance_tree makes `(2.0 * N) * (I * N)`
/// (opt_rebalance_tree.cpp:255-275), unless a precision conversion of an
/// argument (lower_precision runs before it, glsl_parser_extras.cpp
/// :2491-2497) is an operation of another kind in the tree (:202-256).
fn build_float<S: Site>(s: &mut S) -> Result<Val, PassError> {
    let i = s.param(0)?;
    let two = s.imm(2.0)?;
    let n = s.param(1)?;
    if s.converted(n) {
        return Err(refused(
            "a call to reflect of floats whose N lower_precision converts (do_rebalance_tree leaves the body's \
             product)",
        ));
    }
    let l = op(s, NirOp::Fmul, 0, &[two, n])?;
    let (i2, n2) = (s.param(0)?, s.param(1)?);
    if s.converted(i2) {
        return Err(refused(
            "a call to reflect of floats whose I lower_precision converts (do_rebalance_tree leaves the body's \
             product)",
        ));
    }
    let r = op(s, NirOp::Fmul, 0, &[i2, n2])?;
    let m = op(s, NirOp::Fmul, 0, &[l, r])?;
    op(s, NirOp::Fsub, 0, &[i, m])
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
            &vs("gl_Position = vec4(reflect(a.x * u.y, u.x));"),
            "a call to reflect of floats whose I",
        );
        refused(
            SHC_STAGE_VERTEX,
            &vs("gl_Position = vec4(reflect(a.xyz, vec3(0.0, 0.0, 1.0)), 1.0);"),
            "a call to reflect whose N is a product or a constant",
        );
        refused(
            SHC_STAGE_VERTEX,
            &vs("gl_Position = vec4(reflect(a.xyz, u.xyz * a.w), 1.0);"),
            "a call to reflect whose N is a product or a constant",
        );
    }
}
