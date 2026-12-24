// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The program records (src/mali/jm/program.rs `ProgramInfo`) of the
//! shader pairs the jm tests draw, as Mesa 26.2.1's Bifrost compiler
//! describes each program (its `pan_shader_info`, as the Renderer States of
//! Mesa's own frames show it, and the shaderdb lines BIFROST_MESA_DEBUG
//! prints): shared by tests/jm_tri.rs and tests/jm_ref.rs.

#![allow(dead_code)]

use yakogl_mali::mali::draw::{PushWord, StageInfo, Sysval};
use yakogl_mali::mali::genxml::v7::{Format, RegisterFileFormat, RgbComponentOrder};
use yakogl_mali::mali::jm::program::{
    MessagePreload, Program, ProgramInfo, Secondary, Stage, Varying, VaryingSlot, MAX_BLEND_TYPES,
};
use yakogl_mali_panfrost::tri_shaders;

pub const RGBA32F: u32 = Format::RGBA32F.0 << 12 | RgbComponentOrder::RGBA.0;

/// The vertex program's push words: the viewport scale and offset as
/// (scale x, offset x), (scale y, offset y), (scale z, offset z)
/// (tri_shaders.rs `vs_push`), slots 0 and 1 of its sysval block.
const VS_PUSH: [PushWord; 6] = [
    PushWord::Sysval { sysval: 0, component: 0 },
    PushWord::Sysval { sysval: 1, component: 0 },
    PushWord::Sysval { sysval: 0, component: 1 },
    PushWord::Sysval { sysval: 1, component: 1 },
    PushWord::Sysval { sysval: 0, component: 2 },
    PushWord::Sysval { sysval: 1, component: 2 },
];
const VS_SYSVALS: [Sysval; 2] = [Sysval::ViewportScale, Sysval::ViewportOffset];
/// The fragment program's: the blend constants, its first sysval slot.
const FS_PUSH: [PushWord; 4] = [
    PushWord::Sysval { sysval: 0, component: 0 },
    PushWord::Sysval { sysval: 0, component: 1 },
    PushWord::Sysval { sysval: 0, component: 2 },
    PushWord::Sysval { sysval: 0, component: 3 },
];
const FS_SYSVALS: [Sysval; 1] = [Sysval::BlendConstants];
/// v_col, location 0 of both stages, and gl_Position.
const VS_VARYINGS: [Varying; 2] = [
    Varying { slot: VaryingSlot::Position, format: 0, offset: 0 },
    Varying { slot: VaryingSlot::Generic(0), format: RGBA32F, offset: 0 },
];
const FS_VARYINGS: [Varying; 1] = [Varying { slot: VaryingSlot::Generic(0), format: RGBA32F, offset: 0 }];

pub fn stage_info<'a>(
    sysvals: &'a [Sysval],
    push: &'a [PushWord],
    varyings: u32,
    colour_outputs: u32,
) -> StageInfo<'a> {
    StageInfo {
        sysvals,
        push,
        ubo: &[],
        varyings,
        varying_bytes: if colour_outputs == 0 { 16 } else { 0 },
        no_psiz_offset: None,
        colour_outputs,
        samples_texture: false,
        requires_helper_threads: false,
        can_discard: false,
        uses_flat_shading: false,
        writes_depth: false,
        writes_stencil: false,
        writes_coverage: false,
        writes_global: false,
    }
}

/// The two programs as Mesa's compiler describes them (the trace's shader
/// info, as src/tri.rs `vertex_rsd` and `fragment_rsd` transcribe it):
/// both use at most 32 registers; the vertex shader is an IDVS pair whose
/// position program preloads the position result address and the vertex
/// and instance ids, its varying program the ids; the fragment shader
/// preloads v_col with an LD_VAR message (F16, four components) and waits
/// on dependency slot 6; its output is mediump (F16 registers).
pub fn pf_tri(code: u64) -> (Program<'static>, Program<'static>) {
    let vs = ProgramInfo {
        stage: Stage::Vertex,
        info: stage_info(&VS_SYSVALS, &VS_PUSH, 2, 0),
        work_reg_count: 32,
        preload: 1 << 58 | 1 << 59 | 1 << 61 | 1 << 62,
        attribute_count: 2,
        varyings: &VS_VARYINGS,
        ubo_count: 2,
        texture_count: 0,
        sampler_count: 0,
        idvs: true,
        secondary: Some(Secondary {
            offset: tri_shaders::VS_VARYING_OFFSET as u32,
            work_reg_count: 32,
            preload: 1 << 61 | 1 << 62,
        }),
        messages: [MessagePreload::default(); 2],
        wait_6: false,
        wait_7: false,
        blend_types: [RegisterFileFormat::F32; MAX_BLEND_TYPES],
        can_fpk: false,
        early_fragment_tests: false,
        tls_size: 0,
    };
    let mut fs = ProgramInfo {
        stage: Stage::Fragment,
        info: stage_info(&FS_SYSVALS, &FS_PUSH, 1, 1),
        work_reg_count: 32,
        preload: 0,
        attribute_count: 0,
        varyings: &FS_VARYINGS,
        secondary: None,
        idvs: false,
        wait_6: true,
        can_fpk: true,
        ..vs
    };
    fs.messages[0] =
        MessagePreload { enabled: true, fp16: true, varying_index: 0, num_components: 4, ..MessagePreload::default() };
    fs.blend_types[0] = RegisterFileFormat::F16;
    (Program { binary: code, info: vs }, Program { binary: code + tri_shaders::FS_OFFSET, info: fs })
}

/// The two programs of a scene's shader pair (paths as scenes.txt names
/// them) at `code`, and the two stages' GL uniform storage the scene sets
/// (gl_ref.py `--uniform-values`, or zeros); `None` for a pair without a
/// record here.
pub fn for_scene(vs: &str, fs: &str, code: u64) -> Option<(Program<'static>, Program<'static>, (Vec<u32>, Vec<u32>))> {
    match (vs, fs) {
        ("../tri/pf_tri.vert", "../tri/pf_tri.frag") => {
            let (v, f) = pf_tri(code);
            Some((v, f, (Vec::new(), Vec::new())))
        }
        _ => None,
    }
}
