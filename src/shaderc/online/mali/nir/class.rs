// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The precision class of a value or a local.

use super::*;

/// The class of value `v` for a reader of precision (ir.rs `Prec`): a
/// value of no known class is refused ([`MaliError::PrecisionUnknown`]),
/// never read as "not Medium" and built at 32 bits.
pub(in super::super) fn class_of(m: &Module<'_>, v: ValueId) -> Result<Prec, MaliError> {
    match m.prec_of(v) {
        Prec::Unknown => Err({ std::eprintln!("CFTRACE PrecisionUnknown {}:{}", file!(), line!()); MaliError::PrecisionUnknown }),
        p => Ok(p),
    }
}

/// [`class_of`] for the vertex walk: a value no output reads
/// ([`Nir::ir_dead`]) and of no known class is read as High. What is built
/// for it is removed by [`dce`], so its width decides nothing, and Mesa
/// removes it too (deqp_constrnd_atan_zero_lanes_vs: `acos(atan(v_color))`
/// of a constant, stored to a local the shader overwrites). A live value of
/// no known class is still refused.
pub(super) fn vs_class_of(vs: &Nir<'_>, m: &Module<'_>, v: ValueId) -> Result<Prec, MaliError> {
    match m.prec_of(v) {
        Prec::Unknown if vs.ir_dead.get(v.0 as usize).copied().unwrap_or(false) => Ok(Prec::High),
        _ => class_of(m, v),
    }
}

/// [`class_of`] of local `l`'s storage.
pub(in super::super) fn local_class_of(m: &Module<'_>, l: ir::LocalId) -> Result<Prec, MaliError> {
    match m.local_prec_of(l) {
        Prec::Unknown => Err({ std::eprintln!("CFTRACE PrecisionUnknown {}:{}", file!(), line!()); MaliError::PrecisionUnknown }),
        p => Ok(p),
    }
}

/// Source `s` is mediump: a mediump value, or a load of a mediump local
/// (`in0 = a_in0.wy` of a `mediump vec2`, whose load the front end leaves
/// unclassed).
pub(super) fn medium_src(vs: &Nir<'_>, m: &Module<'_>, s: ir::Src) -> Result<bool, MaliError> {
    if vs_class_of(vs, m, s.val)? == Prec::Medium {
        return Ok(true);
    }
    match m.def(s.val) {
        Some(IrOp::LoadLocal { local, .. }) => Ok(local_class_of(m, *local)? == Prec::Medium),
        _ => Ok(false),
    }
}
