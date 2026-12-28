// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of refract)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `n_dot_i = dot(N, I)`, `k = 1.0 - eta * (eta * (1.0 - n_dot_i *
//! n_dot_i))`, temporaries, then `if (k < 0.0) return 0.0; else return
//! eta * I - (eta * n_dot_i + sqrt(k)) * N;` (builtin_functions.cpp
//! :7230-7256).

use super::{dot, op, Arg, NirOp, PassError, Site, Val, KONST_ARG, NO_OVERLOAD};

pub(super) const NAME: &str = "refract";

/// The body, by whether eta is a constant: `eta * (eta * d)` is then
/// `d * (eta * eta)` (opt_algebraic.cpp `reassociate_constant`), whose
/// product of two constants stays as it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind {
    konst: bool,
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        /* `dot(N, I)` of constants is one, and so is `eta * I`; a constant
         * eta goes into a product I */
        [i, n, eta]
            if i.konst.is_some() && (n.konst.is_some() || eta.konst.is_some()) || eta.konst.is_some() && i.product =>
        {
            Err(KONST_ARG)
        }
        [i, n, eta] if i.width == width && n.width == width && eta.width == 1 => {
            Ok(Kind { konst: eta.konst.is_some() })
        }
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`: I and N in n_dot_i and in
/// the result; eta twice in k, twice in the result.
pub(super) fn reads(_: Kind, k: usize) -> u8 {
    match k {
        0 | 1 => 2,
        2 => 4,
        _ => 1,
    }
}

/// Build the body at `s`: its two temporaries and its `if`, then the
/// return variable's read.
pub(super) fn build<S: Site>(s: &mut S, kind: Kind, width: u8) -> Result<Val, PassError> {
    let n_dot_i = s.temp(1, |s| {
        let (n, i) = (s.param(1)?, s.param(0)?);
        dot(s, n, i)
    })?;
    let k = s.temp(1, |s| {
        /* 1 - dot(N, I)^2 */
        let rest = |s: &mut S| {
            let one = s.imm(1.0)?;
            let (a, b) = (s.read(n_dot_i)?, s.read(n_dot_i)?);
            let sq = op(s, NirOp::Fmul, 0, &[a, b])?;
            op(s, NirOp::Fsub, 0, &[one, sq])
        };
        let one = s.imm(1.0)?;
        let m = if kind.konst {
            let d = rest(s)?;
            let (eta, eta2) = (s.param(2)?, s.param(2)?);
            let sq = op(s, NirOp::Fmul, 0, &[eta, eta2])?;
            op(s, NirOp::Fmul, 0, &[d, sq])?
        } else {
            let (eta, eta2) = (s.param(2)?, s.param(2)?);
            let d = rest(s)?;
            let m = op(s, NirOp::Fmul, 0, &[eta2, d])?;
            op(s, NirOp::Fmul, 0, &[eta, m])?
        };
        op(s, NirOp::Fsub, 0, &[one, m])
    })?;
    let r = s.branch(
        "refract_retval",
        width,
        |s| {
            let kk = s.read(k)?;
            let zero = s.imm(0.0)?;
            op(s, NirOp::Flt, 0, &[kk, zero])
        },
        |s| s.imm_vec(0.0, width),
        |s| {
            let (eta, i) = (s.param(2)?, s.param(0)?);
            let a = op(s, NirOp::Fmul, 0, &[eta, i])?;
            let eta = s.param(2)?;
            let nd = s.read(n_dot_i)?;
            let b = op(s, NirOp::Fmul, 0, &[eta, nd])?;
            let kk = s.read(k)?;
            let sq = op(s, NirOp::Fsqrt, 0, &[kk])?;
            let c = op(s, NirOp::Fadd, 0, &[b, sq])?;
            let n = s.param(1)?;
            let d = op(s, NirOp::Fmul, 0, &[c, n])?;
            op(s, NirOp::Fsub, 0, &[a, d])
        },
    )?;
    s.expression();
    s.read(r)
}
