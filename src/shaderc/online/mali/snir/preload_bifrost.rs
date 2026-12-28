// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2021 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/gallium/drivers/panfrost/pan_fb_preload.c
//    (pan_preload_get_shader :375-575, its programs as the arch-7 pipeline
//    leaves them)
// Upstream-Copyright: Copyright (C) 2020-2021 Collabora, Ltd. (pan_fb_preload.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The arch-7 (Bifrost, the Mali-G31) frame shaders that load a kept
//! colour target or depth/stencil buffer into the tile buffers before a
//! frame's draws (`pan_preload_get_shader`, pan_fb_preload.c:375-575,
//! for single-sampled 2D surfaces), compiled by our own Bifrost
//! compile ([`compile_bifrost`]) as arch 10's are by the Valhall back end
//! (super::super::preload).
//!
//! Mesa builds each program in NIR, not GLSL, and compiles it with
//! `is_blit` and no IDVS. The NIR built here is the program as the
//! arch-7 pipeline leaves it for the selection, the form Mesa printed for
//! each (`BIFROST_MESA_DEBUG=shaders,internal`; the committed prints are
//! tools/mali/testdata/v7/internal/<name>.fs.nir, drawn by
//! tools/mali/panfrost/internal_ref.py, which comes with the driver half): the pixel's coordinate as
//! an `LD_VAR` of input 0 (two fp32 components: a message the compile
//! preloads), then
//!
//! - colour (`FRAG_RESULT_DATA<rt>;float`, `;uint` or `;int`, one a kept
//!   target): a `texs_2d_pan` (`texc0_pan` of an integer one) of each
//!   target's texture at LOD 0, each stored through its target's blend
//!   descriptor with no ATEST (`is_blit`: `skip_atest`,
//!   bifrost_nir.c:929-939);
//! - depth (`FRAG_RESULT_DEPTH;float`), stencil (`FRAG_RESULT_STENCIL;uint`)
//!   or both, in that order from texture 0: the depth view's red through a
//!   `texs_2d_pan`, the stencil view's green through a `texc0_pan` (a
//!   `uint` look-up is no TEXS, `bi_lower_texs`), then ATEST of the
//!   coverage with alpha 1.0 and ZS_EMIT of the planes
//!   (pan_nir_lower_fs_outputs.c:140-176).
//!
//! The tests (preload_bifrost_tests.rs) hold each program's NIR to Mesa's
//! print, and its compile's three prints and bytes to Mesa's.

extern crate alloc;

use alloc::vec::Vec;

use yakogl_mali_bi_ir::early::{FauLayout, MessagePreload};

use super::compile_bifrost::compile_bifrost;
use super::pan_lower_tex::{texc_txl_zero_2d, texs_txl_flags};
use super::select_bifrost::{Idvs, Options};
use super::{
    AluSrc, AluType, Builder, DefId, IoSemantics, Ix, NirIndex, NirIntrinsic, NirOp, PassError, Shader, Stage,
};
use crate::shaderc::online::arena::Arena;

type R<T> = Result<T, PassError>;

const PASS: &str = "the arch-7 frame shaders";

fn oom<E>(_: E) -> PassError {
    PassError::Mali(super::super::MaliError::OutOfScratch)
}

/// `INTERP_MODE_SMOOTH` (shader_enums.h).
const INTERP_MODE_SMOOTH: i32 = 1;
/// `VARYING_SLOT_VAR0`: the coordinate's location.
const VARYING_SLOT_VAR0: u8 = 32;
/// `FRAG_RESULT_DEPTH`, `_STENCIL`, `_DATA0` (shader_enums.h).
const FRAG_RESULT_DEPTH: u8 = 0;
const FRAG_RESULT_STENCIL: u8 = 1;
const FRAG_RESULT_DATA0: u8 = 4;

/// The most targets a colour program loads: ES 3.0's four, of the
/// hardware's eight.
pub const COLOUR_TARGETS: usize = 4;

/// What a target's channels are loaded and stored as
/// (`pan_preload_get_key`'s view type, pan_fb_preload.c:700-742: the pure
/// integer formats' own, float for every other).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColourType {
    Float,
    Uint,
    Int,
}

impl ColourType {
    fn alu(self) -> AluType {
        match self {
            ColourType::Float => AluType::FLOAT32,
            ColourType::Uint => AluType::UINT32,
            ColourType::Int => AluType::INT32,
        }
    }
}

/// Which frame shader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// The colour targets kept, each by its type, at its index.
    Colour([Option<ColourType>; COLOUR_TARGETS]),
    /// The depth/stencil buffer's planes named.
    DepthStencil { z: bool, s: bool },
}

/// A compiled frame shader and what the frame builder reads of Mesa's
/// `pan_shader_info` for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BifrostPreload {
    /// The program, with the compile's prefetch padding.
    pub code: Vec<u8>,
    pub work_reg_count: u32,
    pub preload: u64,
    pub messages: [MessagePreload; 2],
    pub wait_6: bool,
    pub wait_7: bool,
    /// `bifrost.blend[rt].type` (`nir_alu_type`, 0 for a target not
    /// written).
    pub blend_types: [u8; 8],
    /// `info.outputs_written` (bit `FRAG_RESULT_*`).
    pub outputs_written: u64,
    /// `texture_count` and `sampler_count`: the last texture used plus one
    /// (pan_compiler.c:305-306; Mesa sets `textures_used` for each
    /// surface, pan_fb_preload.c:540-541).
    pub textures: u32,
}

/// The coordinate: `load_var_pan` of input 0, two fp32 components, and
/// its x and y (what precedes every program's look-ups). `index` is the
/// constant 0 the load takes.
fn coordinate(b: &mut Builder, index: DefId, bary: DefId) -> R<(DefId, DefId)> {
    let io = IoSemantics { location: VARYING_SLOT_VAR0, num_slots: 1, ..Default::default() };
    let ix = [Ix::Set(NirIndex::DestType, AluType::FLOAT32.0 as i32), Ix::Io(io)];
    let coord = b.intrinsic(NirIntrinsic::LoadVarPan, 2, 32, &[index, bary], &ix).map_err(oom)?;
    let x = b.alu_comps(NirOp::Mov, 1, &[AluSrc::swz(coord, &[0])]).map_err(oom)?;
    let y = b.alu_comps(NirOp::Mov, 1, &[AluSrc::swz(coord, &[1])]).map_err(oom)?;
    Ok((x, y))
}

fn barycentric(b: &mut Builder) -> R<DefId> {
    b.intrinsic(NirIntrinsic::LoadBarycentricPixel, 0, 32, &[], &[Ix::Set(NirIndex::InterpMode, INTERP_MODE_SMOOTH)])
        .map_err(oom)
}

/// A float look-up of texture `texture` at LOD 0 (`texs_2d_pan`).
fn texs(b: &mut Builder, x: DefId, y: DefId, texture: u32) -> R<DefId> {
    let ix =
        [Ix::Set(NirIndex::DestType, AluType::FLOAT32.0 as i32), Ix::Set(NirIndex::Flags, texs_txl_flags(texture, 0))];
    b.intrinsic(NirIntrinsic::Texs2dPan, 0, 32, &[x, y], &ix).map_err(oom)
}

/// An integer look-up at LOD 0 whose channels `mask` are read (`texc0_pan`
/// of the descriptor `desc`, which names the texture).
fn texc(b: &mut Builder, x: DefId, y: DefId, desc: DefId, ty: AluType, mask: u32) -> R<DefId> {
    let (_, flags) = texc_txl_zero_2d(ty, 0, 0, mask);
    let ix = [Ix::Set(NirIndex::DestType, ty.0 as i32), Ix::Set(NirIndex::Flags, flags)];
    b.intrinsic(NirIntrinsic::Texc0Pan, 0, 32, &[x, y, desc], &ix).map_err(oom)
}

/// The colour program's NIR: the look-up of each kept target in turn, the
/// textures counted over the kept ones, then a BLEND each through the
/// target's own descriptor. A `uint` or `int` look-up is no TEXS: its
/// descriptor (every channel) is a constant, made ahead of the coordinate's
/// 0 for the first texture, at its look-up for a later one.
fn colour_nir(sh: &mut Shader, targets: &[Option<ColourType>; COLOUR_TARGETS]) -> R<()> {
    let at = sh.before_impl();
    let mut b = Builder::at(sh, at);
    let kept = || targets.iter().enumerate().filter_map(|(rt, t)| t.map(|t| (rt as u8, t)));
    let bary = barycentric(&mut b)?;
    let desc = |b: &mut Builder, ty: AluType, texture: u32| {
        b.imm(32, u64::from(texc_txl_zero_2d(ty, texture, 0, 0xf).0)).map_err(oom)
    };
    let mut early = match kept().next() {
        Some((_, t)) if t != ColourType::Float => Some(desc(&mut b, t.alu(), 0)?),
        _ => None,
    };
    let zero = b.imm(32, 0).map_err(oom)?;
    let (x, y) = coordinate(&mut b, zero, bary)?;
    let mut texels = [zero; COLOUR_TARGETS];
    for (texture, (_, t)) in kept().enumerate() {
        texels[texture] = match t {
            ColourType::Float => texs(&mut b, x, y, texture as u32)?,
            _ => {
                let d = match early.take() {
                    Some(d) => d,
                    None => desc(&mut b, t.alu(), texture as u32)?,
                };
                texc(&mut b, x, y, d, t.alu(), 0xf)?
            }
        };
    }
    let cov = b.intrinsic(NirIntrinsic::LoadCumulativeCoveragePan, 0, 32, &[], &[]).map_err(oom)?;
    for (texture, (rt, t)) in kept().enumerate() {
        let base = [Ix::Set(NirIndex::Base, i32::from(rt))];
        let desc = b.intrinsic(NirIntrinsic::LoadBlendDescriptorPan, 0, 64, &[], &base).map_err(oom)?;
        let io = IoSemantics { location: FRAG_RESULT_DATA0 + rt, num_slots: 1, ..Default::default() };
        let ix = [Ix::Io(io), Ix::Set(NirIndex::SrcType, t.alu().0 as i32)];
        b.intrinsic(NirIntrinsic::BlendPan, 0, 0, &[cov, desc, texels[texture]], &ix).map_err(oom)?;
    }
    Ok(())
}

/// The depth/stencil program's NIR, of the planes `z` and `s`. Mesa's
/// order of its constants is kept: the stencil descriptor of a
/// stencil-only program ahead of the coordinate's 0, that of both planes
/// after the depth look-up.
fn zs_nir(sh: &mut Shader, z: bool, s: bool) -> R<()> {
    let at = sh.before_impl();
    let mut b = Builder::at(sh, at);
    let bary = barycentric(&mut b)?;
    let desc = |b: &mut Builder, texture: u32| {
        b.imm(32, u64::from(texc_txl_zero_2d(AluType::UINT32, texture, 0, 0b10).0)).map_err(oom)
    };
    let early = if s && !z { Some(desc(&mut b, 0)?) } else { None };
    let zero = b.imm(32, 0).map_err(oom)?;
    let (x, y) = coordinate(&mut b, zero, bary)?;
    let depth = if z { Some(texs(&mut b, x, y, 0)?) } else { None };
    let stencil = if s {
        let d = match early {
            Some(d) => d,
            None => desc(&mut b, 1)?,
        };
        Some(texc(&mut b, x, y, d, AluType::UINT32, 0b10)?)
    } else {
        None
    };
    let cov = b.intrinsic(NirIntrinsic::LoadCumulativeCoveragePan, 0, 32, &[], &[]).map_err(oom)?;
    let one = b.imm_f32(1.0).map_err(oom)?;
    let cov = b.intrinsic(NirIntrinsic::AtestPan, 0, 32, &[cov, one], &[]).map_err(oom)?;
    let s_val = match stencil {
        Some(t) => b.alu_comps(NirOp::Mov, 1, &[AluSrc::swz(t, &[1])]).map_err(oom)?,
        None => zero,
    };
    let z_val = match depth {
        Some(t) => b.alu_comps(NirOp::Mov, 1, &[AluSrc::swz(t, &[0])]).map_err(oom)?,
        None => zero,
    };
    let flags = i32::from(z) << FRAG_RESULT_DEPTH | i32::from(s) << FRAG_RESULT_STENCIL;
    b.intrinsic(NirIntrinsic::ZsEmitPan, 0, 32, &[cov, z_val, s_val], &[Ix::Set(NirIndex::Flags, flags)])
        .map_err(oom)?;
    Ok(())
}

/// The NIR of frame shader `kept`, built into `sh` (a fragment shader
/// with an empty body).
pub fn build_nir(sh: &mut Shader, kept: Kept) -> R<()> {
    match kept {
        Kept::Colour(targets) if targets.iter().any(Option::is_some) => colour_nir(sh, &targets),
        Kept::Colour(_) => Err(PassError::Refused { pass: PASS, shape: "a colour preload of no target" }),
        Kept::DepthStencil { z, s } if z || s => zs_nir(sh, z, s),
        Kept::DepthStencil { .. } => {
            Err(PassError::Refused { pass: PASS, shape: "a depth/stencil preload of no plane" })
        }
    }
}

/// `info.outputs_written` of `kept`'s program.
pub fn outputs_written(kept: Kept) -> u64 {
    match kept {
        Kept::Colour(targets) => (0..COLOUR_TARGETS)
            .filter(|&rt| targets[rt].is_some())
            .map(|rt| 1 << (FRAG_RESULT_DATA0 as usize + rt))
            .sum(),
        Kept::DepthStencil { z, s } => u64::from(z) << FRAG_RESULT_DEPTH | u64::from(s) << FRAG_RESULT_STENCIL,
    }
}

/// Frame shader `kept` for the arch-7 GPU `gpu_id`, built and compiled in
/// `scratch` (given back after).
pub fn compile(kept: Kept, gpu_id: u32, scratch: &Arena<'_>) -> R<BifrostPreload> {
    if gpu_id >> 28 != 7 {
        return Err(PassError::Refused { pass: PASS, shape: "a GPU that is not arch 7" });
    }
    let buf = scratch.rest().map_err(oom)?;
    let r = {
        let a = Arena::new(&mut buf[..]);
        compile_in(&a, kept, gpu_id)
    };
    // SAFETY: `buf` is the scratch's latest allocation, and nothing made in
    // its arena is alive.
    unsafe { scratch.give_back(buf) };
    r
}

fn compile_in(a: &Arena<'_>, kept: Kept, gpu_id: u32) -> R<BifrostPreload> {
    let mut sh = Shader::new(a, Stage::Fragment).map_err(oom)?;
    build_nir(&mut sh, kept)?;
    let written = outputs_written(kept);
    let mut opts =
        Options { gpu_id, idvs: Idvs::None, outputs_written: written, fau: FauLayout::default(), is_blend: false };
    let c = compile_bifrost(&mut sh, &mut opts, None)
        .map_err(|_| PassError::Refused { pass: PASS, shape: "the Bifrost compile refused a frame shader" })?;
    let textures = match kept {
        Kept::Colour(targets) => targets.iter().flatten().count() as u32,
        Kept::DepthStencil { z, s } => u32::from(z) + u32::from(s),
    };
    Ok(BifrostPreload {
        code: c.code,
        work_reg_count: c.work_reg_count,
        preload: c.preload,
        messages: c.messages,
        wait_6: c.wait_6,
        wait_7: c.wait_7,
        blend_types: c.blend_types,
        outputs_written: written,
        textures,
    })
}
