// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/gallium/drivers/panfrost/pan_nir_lower_res_indices.c (passes and
//    guards)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (pan_nir_lower_res_indices.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `panfrost_nir_lower_res_indices` on v9 and up.

use super::super::lower_tex;
use super::super::metadata;
use super::super::nir_builder;
use super::super::{Kind, NirIndex, NirIntrinsic, Shader, TexSrcType};
use super::{refuse, R};

/// `PAN_TABLE_ATTRIBUTE`, `PAN_TABLE_SAMPLER`, `PAN_TABLE_TEXTURE`
/// (pan_context.h:335-345).
const PAN_TABLE_ATTRIBUTE: i32 = 1;
const PAN_TABLE_SAMPLER: u32 = 3;
const PAN_TABLE_TEXTURE: u32 = 4;

/// `pan_res_handle` (pan_compiler.h:626-633).
fn pan_res_handle(table: u32, index: u32) -> u32 {
    table << 24 | index
}

/// `panfrost_nir_lower_res_indices` on v9 and up (`va_lower_res_indices`,
/// pan_nir_lower_res_indices.c:243-249): an input load's base becomes the
/// attribute table's handle (`va_lower_input_intrin`, :180-196), and a
/// `load_ubo`'s index the UBO table's (`va_lower_load_ubo_intrin`,
/// :198-209: `pan_nir_res_handle` of table 0 at index 0 is the index
/// itself, `nir_iadd_imm` and `nir_ior_imm` of 0 make nothing, yet the
/// source is rewritten, which moves it to the end of its def's uses),
/// and a texture look-up's indices the texture and sampler tables'
/// handles (`va_lower_tex`, :125-155; a look-up without a sampler takes
/// sampler 0). Refused: a texture or sampler index at a run-time offset,
/// which gl_nir_lower_samplers refuses first.
pub(super) fn lower_res_indices(sh: &mut Shader) -> R<bool> {
    const PASS: &str = "panfrost_nir_lower_res_indices";
    nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| match sh.instr(i).kind {
        Kind::Tex(n) => {
            if sh.tex_src_index(i, TexSrcType::TextureOffset).is_some()
                || sh.tex_src_index(i, TexSrcType::SamplerOffset).is_some()
            {
                return refuse(PASS, "a texture or sampler index at a run-time offset");
            }
            let need_sampler = lower_tex::need_sampler(sh.tex(n).op);
            let tex = sh.tex_mut(n);
            tex.texture_index = pan_res_handle(PAN_TABLE_TEXTURE, tex.texture_index);
            tex.sampler_index = pan_res_handle(PAN_TABLE_SAMPLER, if need_sampler { tex.sampler_index } else { 0 });
            Ok(true)
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput, .. } => {
            let base = sh.index(i, NirIndex::Base).unwrap_or(0);
            sh.set_index(i, NirIndex::Base, PAN_TABLE_ATTRIBUTE << 24 | base);
            Ok(true)
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadUbo, .. } => {
            let s = sh.instr_src(i, 0);
            let d = sh.src_def(s);
            sh.src_rewrite(s, d);
            Ok(true)
        }
        _ => Ok(false),
    })
}
