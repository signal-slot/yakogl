// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The program records (src/mali/jm/program.rs `ProgramInfo`) of the
//! shader pairs the jm tests draw, as Mesa 26.2.1's Bifrost compiler
//! describes each program (its `pan_shader_info`, as the Renderer States of
//! Mesa's own frames show it, and the shaderdb lines BIFROST_MESA_DEBUG
//! prints): shared by tests/jm_tri.rs and tests/jm_ref.rs.

#![allow(dead_code)]

use yakogl::mali::draw::{PushWord, StageInfo, Sysval, UboRow};
use yakogl::mali::genxml::v7::{Format, RegisterFileFormat, RgbComponentOrder};
use yakogl::mali::jm::program::{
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
        attribute_types: &[],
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
        blend_returns: [0; MAX_BLEND_TYPES],
        untyped_colour_outputs: false,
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
        attribute_types: &[],
        varyings: &FS_VARYINGS,
        secondary: None,
        idvs: false,
        wait_6: true,
        blend_returns: [0; MAX_BLEND_TYPES],
        untyped_colour_outputs: false,
        can_fpk: true,
        ..vs
    };
    fs.messages[0] =
        MessagePreload { enabled: true, fp16: true, varying_index: 0, num_components: 4, ..MessagePreload::default() };
    fs.blend_types[0] = RegisterFileFormat::F16;
    (
        Program { binary: code, serial: None, info: vs },
        Program { binary: code + tri_shaders::FS_OFFSET, serial: None, info: fs },
    )
}

/// gl_Position, gl_PointSize and v_col: jm_ref/psiz.vert's records.
const PSIZ_VARYINGS: [Varying; 3] = [
    Varying { slot: VaryingSlot::Position, format: 0, offset: 0 },
    Varying { slot: VaryingSlot::PointSize, format: 0, offset: 0 },
    Varying { slot: VaryingSlot::Generic(0), format: RGBA32F, offset: 0 },
];

/// jm_ref/psiz.vert: pf_tri.vert writing gl_PointSize too, which a Bifrost
/// IDVS pair cannot (`bi_should_idvs`, bifrost_nir.c:1181-1184): one
/// program, drawn by a vertex job and a tiler job, preloading the vertex
/// and instance ids; its fragment program pf_tri's.
pub fn psiz(code: u64) -> (Program<'static>, Program<'static>) {
    let (mut vs, fs) = pf_tri(code);
    vs.info.info = stage_info(&VS_SYSVALS, &VS_PUSH, 3, 0);
    vs.info.varyings = &PSIZ_VARYINGS;
    vs.info.idvs = false;
    vs.info.secondary = None;
    vs.info.preload = 1 << 61 | 1 << 62;
    (vs, fs)
}

/// jm_ref/uniforms.vert's push words: the viewport's, then mvp's 16 and
/// offs's 4 dwords of its uniform storage as they are (26 words, 13 FAU
/// slots); it reads mvp's columns at a run-time index from its uniform
/// block (UBO 0: mvp and offs, 80 bytes, as the stage's whole storage).
const UNI_VS_PUSH: [PushWord; 26] = {
    let mut p = [PushWord::Constant(0); 26];
    let mut i = 0;
    while i < 6 {
        p[i] = VS_PUSH[i];
        i += 1;
    }
    while i < 26 {
        p[i] = PushWord::Uniform { dword: i - 6 };
        i += 1;
    }
    p
};
const UNI_VS_UBO: [UboRow; 2] =
    [UboRow { dword: 0, word: 0, comps: 16, halves: false }, UboRow { dword: 16, word: 16, comps: 4, halves: false }];
/// jm_ref/uniforms.frag's: the blend constants, then tint as fp16 halves
/// (mediump: Mesa's fp16 uniform words).
const UNI_FS_PUSH: [PushWord; 6] = [
    PushWord::Sysval { sysval: 0, component: 0 },
    PushWord::Sysval { sysval: 0, component: 1 },
    PushWord::Sysval { sysval: 0, component: 2 },
    PushWord::Sysval { sysval: 0, component: 3 },
    PushWord::UniformHalves { lo: 0, hi: Some(1) },
    PushWord::UniformHalves { lo: 2, hi: Some(3) },
];

/// jm_ref/uniforms.vert and .frag with gl_ref.py's `--uniform-values`
/// (mvp 16..31, offs 32..35, tint 48..51), each stage's uniform storage
/// its own uniforms in declaration order.
pub fn uniforms(code: u64) -> (Program<'static>, Program<'static>, (Vec<u32>, Vec<u32>)) {
    let (mut vs, mut fs) = pf_tri(code);
    vs.info.info.push = &UNI_VS_PUSH;
    vs.info.info.ubo = &UNI_VS_UBO;
    fs.info.info.push = &UNI_FS_PUSH;
    let f = |r: std::ops::Range<u32>| r.map(|x| (x as f32).to_bits()).collect::<Vec<u32>>();
    (vs, fs, (f(16..36), f(48..52)))
}

/// jm_ref/tls.frag: pf_tri.frag through a local array of 64 vec4s read at
/// a run-time index, which Mesa keeps in thread storage (512 bytes a
/// thread: 64 fp16 vec4s); it does not wait on dependency slot 6.
pub fn tls(code: u64) -> (Program<'static>, Program<'static>) {
    let (vs, mut fs) = pf_tri(code);
    fs.info.tls_size = 512;
    fs.info.wait_6 = false;
    (vs, fs)
}

/// A fragment program sampling one texture with an implicit LOD (its quads
/// need their helper threads), its coordinate the LD_VAR message's
/// `components` fp32 components of v_col; it does not wait on dependency
/// slot 6 (jm_ref/tex2d.frag: four, texcube.frag: three).
fn sampling_fs(mut fs: Program<'static>, components: u32) -> Program<'static> {
    fs.info.texture_count = 1;
    fs.info.sampler_count = 1;
    fs.info.info.samples_texture = true;
    fs.info.info.requires_helper_threads = true;
    fs.info.wait_6 = false;
    fs.info.messages[0] = MessagePreload {
        enabled: true,
        fp16: false,
        varying_index: 0,
        num_components: components,
        ..MessagePreload::default()
    };
    fs
}

/// v_col linked as the vec3 jm_ref/texcube.frag reads of it: RGB32F, 12
/// bytes a vertex (Mesa's link trims the components no stage reads).
const RGB32F: u32 = Format::RGB32F.0 << 12 | RgbComponentOrder::RGB1.0;
const CUBE_VS_VARYINGS: [Varying; 2] = [
    Varying { slot: VaryingSlot::Position, format: 0, offset: 0 },
    Varying { slot: VaryingSlot::Generic(0), format: RGB32F, offset: 0 },
];
const CUBE_FS_VARYINGS: [Varying; 1] = [Varying { slot: VaryingSlot::Generic(0), format: RGB32F, offset: 0 }];

/// A scene's vertex and fragment programs and their uniform storage.
pub type ScenePrograms = (Program<'static>, Program<'static>, (Vec<u32>, Vec<u32>));

/// The two programs of a scene's shader pair (paths as scenes.txt names
/// them) at `code`, and the two stages' GL uniform storage the scene sets
/// (gl_ref.py `--uniform-values`, or zeros); `None` for a pair without a
/// record here.
pub fn for_scene(vs: &str, fs: &str, code: u64) -> Option<ScenePrograms> {
    match (vs, fs) {
        ("../tri/pf_tri.vert", "../tri/pf_tri.frag") => {
            let (v, f) = pf_tri(code);
            Some((v, f, (Vec::new(), Vec::new())))
        }
        ("psiz.vert", "../tri/pf_tri.frag") => {
            let (v, f) = psiz(code);
            Some((v, f, (Vec::new(), Vec::new())))
        }
        ("uniforms.vert", "uniforms.frag") => Some(uniforms(code)),
        ("../tri/pf_tri.vert", "tls.frag") => {
            let (v, f) = tls(code);
            Some((v, f, (Vec::new(), Vec::new())))
        }
        ("../tri/pf_tri.vert", "tex2d.frag") => {
            let (v, f) = pf_tri(code);
            Some((v, sampling_fs(f, 4), (Vec::new(), Vec::new())))
        }
        ("../tri/pf_tri.vert", "texcube.frag") => {
            let (mut v, f) = pf_tri(code);
            v.info.varyings = &CUBE_VS_VARYINGS;
            v.info.info.varying_bytes = 12;
            let mut f = sampling_fs(f, 3);
            f.info.varyings = &CUBE_FS_VARYINGS;
            Some((v, f, (Vec::new(), Vec::new())))
        }
        /* jm_ref/tex2d_vs.vert: pf_tri.vert adding a texel it reads at
         * LOD 0 to the position */
        ("tex2d_vs.vert", "../tri/pf_tri.frag") => {
            let (mut v, f) = pf_tri(code);
            v.info.texture_count = 1;
            v.info.sampler_count = 1;
            v.info.info.samples_texture = true;
            Some((v, f, (Vec::new(), Vec::new())))
        }
        _ => None,
    }
}

/// The coordinate varying of Mesa's preload programs: RGB32F
/// (`pan_preload_emit_varying`, src/gallium/drivers/panfrost/
/// pan_fb_preload.c:761-784).
const PRELOAD_VARYINGS: [Varying; 1] =
    [Varying { slot: VaryingSlot::Generic(0), format: Format::RGB32F.0 << 12 | RgbComponentOrder::RGB1.0, offset: 0 }];

/// Mesa's colour preload program of a float target (`pan_preload_get_shader`,
/// pan_fb_preload.c:375-575, built with `is_blit` and no IDVS), as the
/// Renderer State of its G31 frames shows it (jm_ref/preload.mem, pre-frame
/// DCD 0): one texture and sampler, the coordinate's two fp32 components
/// by an LD_VAR message, at most 32 registers, no wait on dependency slot
/// 6, an fp32 output.
pub fn preload_colour(code: u64) -> Program<'static> {
    let mut info = ProgramInfo {
        stage: Stage::Fragment,
        info: stage_info(&[], &[], 1, 1),
        work_reg_count: 32,
        preload: 0,
        attribute_count: 0,
        attribute_types: &[],
        varyings: &PRELOAD_VARYINGS,
        ubo_count: 0,
        texture_count: 1,
        sampler_count: 1,
        idvs: false,
        secondary: None,
        messages: [MessagePreload::default(); 2],
        wait_6: false,
        wait_7: false,
        blend_types: [RegisterFileFormat::F32; MAX_BLEND_TYPES],
        blend_returns: [0; MAX_BLEND_TYPES],
        untyped_colour_outputs: false,
        can_fpk: false,
        early_fragment_tests: false,
        tls_size: 0,
    };
    info.info.samples_texture = true;
    info.messages[0] =
        MessagePreload { enabled: true, fp16: false, varying_index: 0, num_components: 2, ..MessagePreload::default() };
    Program { binary: code, serial: None, info }
}

/// Mesa's depth/stencil preload program (pre-frame DCD 1 of
/// jm_ref/preload_zs.mem): the colour one's coordinate, two textures and
/// samplers (depth, stencil), writing depth and stencil.
pub fn preload_zs(code: u64) -> Program<'static> {
    let mut p = preload_colour(code);
    p.info.info.colour_outputs = 0;
    p.info.info.writes_depth = true;
    p.info.info.writes_stencil = true;
    p.info.texture_count = 2;
    p.info.sampler_count = 2;
    p
}
