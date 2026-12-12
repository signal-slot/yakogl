// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021, 2025 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_inline_sysval.c (passes and guards)
// Upstream-Copyright: Copyright (C) 2021, 2025 Valve Corporation (nir_inline_sysval.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_inline_sysval`, as the vertex shader's compile calls it.

use super::super::metadata;
use super::super::nir_builder;
use super::super::{Builder, Cursor, Kind, NirIntrinsic, Shader};
use super::R;

/// The sysvals `nir_inline_sysval` is called with on a vertex shader.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Sysval {
    NoperspectiveVaryings,
    ShaderOutput,
}

/// `nir_inline_sysval` (nir_inline_sysval.c:13-31): every load of the
/// sysval becomes a constant of its size made before it.
pub(super) fn inline_sysval(sh: &mut Shader, which: Sysval, value: u64) -> R<bool> {
    let op = match which {
        Sysval::NoperspectiveVaryings => NirIntrinsic::LoadNoperspectiveVaryingsPan,
        Sysval::ShaderOutput => NirIntrinsic::LoadShaderOutputPan,
    };
    nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op: o, .. } = sh.instr(i).kind else { return Ok(false) };
        if o != op {
            return Ok(false);
        }
        let d = sh.instr(i).def;
        let bits = sh.def(d).bits;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        let c = b.imm(bits, value)?;
        /* nir_def_replace */
        sh.def_rewrite_uses(d, c);
        sh.instr_remove(i);
        Ok(true)
    })
}
