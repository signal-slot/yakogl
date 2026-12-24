// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_builder.h.py (the
//    generated bi_<op>_to builders: an instruction zeroed, its operands, the
//    defaults it sets)
// Upstream-Copyright: Copyright (C) 2020 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! What a generated `bi_<op>_to` builder makes (bi_builder.h.py): the
//! instruction zeroed, its destinations and sources, and the modifiers the
//! builder sets itself. Of those, the generated file sets two kinds: the
//! rounding of the conversions whose ISA entry has `rtz` (`.round =
//! BI_ROUND_RTZ`), and the `zext` of the narrow loads (`LOAD.i8`,
//! `.i16`, `.i24`); the float ops' `bi_round_mode` is `BI_ROUND_NONE`
//! (zero) unless the shader asks for round-to-zero float controls, which no
//! GLES shader does.

use crate::early::{opt, set_md};
use crate::{modifier, opc, Index, Instr};

/// The ops whose builder sets `round = BI_ROUND_RTZ` (bi_builder.h.py
/// `rtz`; the list is the generated file's).
const RTZ: [u16; 12] = [
    opc::F16_TO_S32,
    opc::F16_TO_U32,
    opc::F32_TO_S32,
    opc::F32_TO_U32,
    opc::S16_TO_S32,
    opc::S8_TO_S32,
    opc::U16_TO_U32,
    opc::U8_TO_U32,
    opc::V2F16_TO_V2S16,
    opc::V2F16_TO_V2U16,
    opc::V2S8_TO_V2S16,
    opc::V2U8_TO_V2U16,
];

/// `bi_<op>_to(b, dest..., src...)`: the instruction the builder inserts.
pub fn new(op: u16, dest: &[Index], src: &[Index]) -> Instr {
    let mut i = Instr::new(op);
    i.dest.extend_from_slice(dest);
    i.src.extend_from_slice(src);
    if RTZ.contains(&op) {
        set_md(&mut i, modifier::ROUND, opt(modifier::ROUND, "rtz"));
    }
    if matches!(op, opc::LOAD_I8 | opc::LOAD_I16 | opc::LOAD_I24) {
        set_md(&mut i, modifier::EXTEND, opt(modifier::EXTEND, "zext"));
    }
    i
}

/// [`new`] with modifiers by name.
pub fn with(mut i: Instr, mods: &[(u8, &str)]) -> Instr {
    for &(m, o) in mods {
        set_md(&mut i, m, opt(m, o));
    }
    i
}

/// [`new`] with immediates, in the op's order.
pub fn imms(mut i: Instr, v: &[u32]) -> Instr {
    i.imms[..v.len()].copy_from_slice(v);
    i
}
