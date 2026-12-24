// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! This code generator as the front end calls it: the table
//! `online::mali_codegen` declares ([`MaliCodegen`]), with this module's
//! functions for its entries.

use super::{MaliError, MaliShader, ProgramReads};
use crate::shaderc::online::codegen::CompileError;
use crate::shaderc::online::mali_codegen::MaliCodegen;
use crate::shaderc::online::store;
use crate::shaderc::{ShcShader, SHC_STAGE_FRAGMENT};

/// The table of this code generator: the symbol `yakogl-shaderc` declares
/// and reads (`mali_codegen::codegen`).
#[no_mangle]
pub static yakogl_shaderc_mali_codegen: MaliCodegen = MaliCodegen {
    compile_linked_blocks: super::compile_linked_blocks,
    compile_vs_for_reads: super::compile_vs_for_reads,
    vs_constants: super::vs_constants,
    fs_constants: super::fs_constants,
    compile_fs_for_vs: super::compile_fs_for_vs,
    compile_vs_mapped_blocks: super::compile_vs_mapped_blocks,
    link: super::link::link_shaders_mali,
    fragment_reads,
    program_reads,
    reads_at_vertex_locations: super::reads_at_vertex_locations,
    #[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
    compile_program_stage,
    #[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
    compile_arch7_program: super::compile_arch7_program,
    #[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
    awaits_program,
    #[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
    libm: {
        use super::snir::fold_libm as c;
        crate::shaderc::online::mali_codegen::FoldLibm {
            expf: c::expf,
            logf: c::logf,
            exp2f: c::exp2f,
            log2f: c::log2f,
            sinf: c::sinf,
            cosf: c::cosf,
            asinf: c::asinf,
            acosf: c::acosf,
            atanf: c::atanf,
            powf: c::powf,
            atan2f: c::atan2f,
        }
    },
};

/// [`super::fragment_reads`] of `sh`'s record.
fn fragment_reads(sh: &ShcShader) -> Option<Result<ProgramReads, MaliError>> {
    MaliShader::of(sh).map(super::fragment_reads)
}

/// [`super::program_reads`] of fragment shader `fs`'s record and its
/// source, in the compiler's scratch.
fn program_reads(fs: &ShcShader, fs_glsl: &[u8]) -> Option<Result<ProgramReads, CompileError>> {
    MaliShader::of(fs)
        .filter(|r| r.stage == SHC_STAGE_FRAGMENT)
        .map(|r| store::with_scratch(|a| super::program_reads(r, fs_glsl, a)).unwrap_or(Err(CompileError::Reentered)))
}

/// [`super::compile_program_stage`]. A refusal is the old path's cue to
/// compile the program; with `mali-shader-nir` it also carries the shader
/// NIR path's own reason, which the link reports ([`MaliError::ShaderNir`]).
#[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
fn compile_program_stage<'s>(
    stage: u32,
    src: super::snir::product::Sources<'_>,
    program: u64,
    scratch: &'s crate::shaderc::online::arena::Arena<'s>,
    keep: &'static crate::shaderc::online::arena::Arena<'static>,
) -> Result<(ShcShader, crate::shaderc::online::codegen::Blocks<'s>), Option<MaliError>> {
    super::compile_program_stage(stage, src, program, scratch, keep).map_err(|e| {
        if !cfg!(feature = "mali-shader-nir") {
            return None;
        }
        Some(match e {
            super::snir::PassError::Mali(m) => m,
            super::snir::PassError::Refused { pass, shape } => MaliError::ShaderNir { pass, shape, old: None },
        })
    })
}

/// The refusal `sh`'s record waits for its program with
/// ([`MaliShader::awaits_program`]).
#[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
fn awaits_program(sh: &ShcShader) -> Option<MaliError> {
    MaliShader::of(sh).and_then(|r| r.awaits_program)
}
