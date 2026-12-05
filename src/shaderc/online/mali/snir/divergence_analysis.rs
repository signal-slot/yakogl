// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Valve Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_divergence_analysis.c (MIT;
// holder from that file's header). The upstream part stays under its
// licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_custom_divergence_analysis(shader, nir_divergence_vertex)`: which
//! defs of a vertex shader may differ between the vertices of one
//! primitive. `nir_opt_varyings` runs it on the producer before it links
//! a fragment shader (nir_opt_varyings.c:6019-6026): a varying whose value
//! is the same in every vertex (not divergent) may become flat.
//!
//! The port covers one block, the shape every shader has at the link
//! (`gl_nir_opts` refuses control flow before it), and the instructions a
//! vertex shader has there; another is refused by name. Panfrost adds no
//! divergence options outside compute (bifrost_compile.h:157-160).

use super::{mode, DerefType, InstrId, Kind, NirIntrinsic, PassError, Shader, Stage, TexSrcType};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_divergence_analysis";

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// `nir_custom_divergence_analysis` (nir_divergence_analysis.c:1702-1712)
/// with `nir_divergence_vertex` on the vertex shader `sh`: each def's
/// `divergent`. The one block is not divergent (`visit_block`,
/// :1382-1415: only divergent control flow makes a block divergent), so
/// a caller reads no block. `nir_divergence_analysis_impl` requires the
/// block indices (:1666) and leaves every metadata but the divergence
/// (`nir_progress(true, impl, ~nir_metadata_divergence)`, :1684-1686).
pub fn vertex_divergence(sh: &mut Shader) -> R<()> {
    if sh.stage != Stage::Vertex {
        return refuse("a stage other than the vertex shader");
    }
    let b = sh.one_block(PASS)?;
    sh.index_blocks();
    let mut i = sh.block_first_instr(b);
    while !i.is_none() {
        /* visit_block's first visit marks every def not divergent first */
        let d = sh.instr(i).def;
        if !d.is_none() {
            let divergent = instr_divergence(sh, i)?;
            sh.def_mut(d).divergent = divergent;
        }
        i = sh.instr_next(i);
    }
    sh.progress(true, !super::metadata::DIVERGENCE);
    Ok(())
}

/// Whether a source's def is divergent (`src_divergent` without loop
/// invariance, :105-112).
fn src_divergent(sh: &Shader, i: InstrId, n: u32) -> bool {
    sh.def(sh.src_def(sh.instr_src(i, n))).divergent
}

/// `update_instr_divergence` (:1199-1251) of one instruction.
fn instr_divergence(sh: &Shader, i: InstrId) -> R<bool> {
    match sh.instr(i).kind {
        /* visit_def (:1182-1186): never divergent */
        Kind::LoadConst { .. } | Kind::Undef => Ok(false),
        /* visit_alu (:138-162) */
        Kind::Alu { op, .. } => Ok((0..op.info().num_inputs as u32).any(|n| src_divergent(sh, i, n))),
        /* visit_deref (:1253-1287) */
        Kind::Deref(dr) => match dr.deref_type {
            /* nir_variable_is_uniform (:1199-1251): the uniform modes */
            DerefType::Var => match sh.var(dr.var).mode {
                mode::UNIFORM | mode::MEM_UBO => Ok(false),
                _ => refuse("a deref of a variable other than a uniform"),
            },
            DerefType::Array => Ok(src_divergent(sh, i, 1) || src_divergent(sh, i, 0)),
            DerefType::Struct(_) | DerefType::ArrayWildcard => Ok(src_divergent(sh, i, 0)),
            _ => refuse("a cast or ptr_as_array deref"),
        },
        /* visit_tex (:1134-1180) */
        Kind::Tex(n) => {
            let t = *sh.tex(n);
            let mut divergent = false;
            for s in sh.instr_srcs(i) {
                let src = sh.def(sh.src_def(s)).divergent;
                divergent |= match sh.src(s).tex_src_type {
                    TexSrcType::SamplerDeref | TexSrcType::SamplerHandle | TexSrcType::SamplerOffset => {
                        src && t.sampler_non_uniform
                    }
                    TexSrcType::TextureDeref | TexSrcType::TextureHandle | TexSrcType::TextureOffset => {
                        src && t.texture_non_uniform
                    }
                    TexSrcType::Offset => return refuse("a texel offset (it sets offset_non_uniform)"),
                    _ => src,
                };
            }
            Ok(divergent || t.skip_helpers)
        }
        /* visit_intrinsic (:179-1132), the intrinsics of a vertex shader at
         * the link */
        Kind::Intrinsic { op, .. } => match op {
            /* :452-460: divergent in a vertex shader */
            NirIntrinsic::LoadInput => Ok(true),
            /* :665-683: a load is divergent when a source is (no
             * nir_divergence_uniform_load_tears) */
            NirIntrinsic::LoadDeref => Ok(src_divergent(sh, i, 0)),
            _ => refuse(op.name()),
        },
        _ => refuse("an instruction other than an ALU, a constant, an undef, a deref, a texture or an intrinsic"),
    }
}
