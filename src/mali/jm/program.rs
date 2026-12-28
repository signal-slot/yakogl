// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A compiled stage as the arch-7 (Bifrost, job manager) frame builder takes
//! it: the arch-free [`StageInfo`] of src/mali/draw.rs and what Mesa's
//! `pan_shader_info` holds beside it for Bifrost (the `bifrost` union and
//! the fields `pan_shader_prepare_rsd` reads, Mesa 26.2.1
//! src/panfrost/lib/pan_shader.h:138-214), plus the varying records the
//! v7 varying descriptors need (`info->varyings.formats`,
//! `panfrost_bi_emit_varying_descs`, src/gallium/drivers/panfrost/
//! pan_cmdstream.c:2740-2826).
//!
//! The compiler fills it: Mesa 26.2.1's Bifrost compiler today (the
//! tables of tools/mali/panfrost/src/tri_shaders.rs), this tree's
//! `compile_bifrost` later (branch work/zero2w-bifrost-compile: its
//! `Compiled` record carries `work_reg_count`, `ubo_mask`, `tls_size`,
//! `messages`, `wait_6`, `wait_7` and `secondary_enable`, which are the
//! fields of the same names here).

use super::super::draw::StageInfo;
use super::super::genxml::v7::RegisterFileFormat;

/// The stage a program runs as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Vertex,
    Fragment,
}

/// The scalar type of a vertex input
/// ([`ProgramInfo::attribute_types`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributeBase {
    Float,
    Int,
    Uint,
}

/// Where a varying record points (`panfrost_bi_emit_varying`,
/// pan_cmdstream.c:2705-2738): gl_Position and gl_PointSize go to their
/// own buffers, every other varying to the general buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaryingSlot {
    /// `VARYING_SLOT_POS`: the position buffer, `SNAP_4` (a vertex
    /// shader's record), or the fragment coordinate (a fragment shader's,
    /// not built here).
    Position,
    /// `VARYING_SLOT_PSIZ`: the point size buffer, R16F.
    PointSize,
    /// A generic varying, by location.
    Generic(u8),
}

/// One varying record of a stage, in the order the shader indexes them
/// (`pan_varying_layout_slot_at`): its slot, and for a generic one its
/// format word (`pan_varying_format` of its type and components, as the
/// v7 `MALI_PACK_FMT`) and its byte offset in a vertex's part of the
/// general buffer (a vertex shader's layout; 0 for a fragment shader's).
/// A fragment shader's generic record takes the offset of the vertex
/// shader's record of the same location and its format is
/// `pan_varying_format` of the fragment's own base type with the vertex
/// shader's size and count (the link, pan_cmdstream.c:2780-2801): the
/// caller gives that format here, and the builder takes the offset from
/// the vertex shader's record. One the vertex shader does not write is a
/// constant (`MALI_CONSTANT`, :2729-2730).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Varying {
    pub slot: VaryingSlot,
    pub format: u32,
    pub offset: u32,
}

/// `struct bifrost_message_preload` (Mesa 26.2.1 src/panfrost/compiler/
/// bifrost/bifrost.h): a message the hardware issues before a fragment
/// shader starts, packed by `pan_pack_message_preload`
/// (pan_shader.h:110-136).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessagePreload {
    pub enabled: bool,
    /// A VAR_TEX message (a varying sampled as a texture coordinate);
    /// else LD_VAR.
    pub texture: bool,
    /// The registers are F16, else F32.
    pub fp16: bool,
    pub varying_index: u32,
    pub texture_index: u32,
    pub num_components: u32,
    pub skip: bool,
    pub zero_lod: bool,
}

/// A vertex shader's IDVS varying program (`info->vs.secondary_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Secondary {
    /// Byte offset from the binary's start (`secondary_offset`).
    pub offset: u32,
    pub work_reg_count: u32,
    /// The registers it preloads (`secondary_preload`, bit n: rn).
    pub preload: u64,
}

/// The largest number of colour targets a fragment shader's blend types
/// are listed for (`info.bifrost.blend[8]`).
pub const MAX_BLEND_TYPES: usize = 8;

/// What the arch-7 descriptors need of one compiled stage.
#[derive(Clone, Copy, Debug)]
pub struct ProgramInfo<'a> {
    pub stage: Stage,
    /// The arch-free part: sysvals, push words, uniform block, varyings and
    /// their bytes (the general buffer's stride, `generic_size_B`),
    /// outputs, what it writes.
    pub info: StageInfo<'a>,
    /// `work_reg_count`: the registers the program uses.
    pub work_reg_count: u32,
    /// `preload`: the registers the hardware preloads (bit n: rn).
    pub preload: u64,
    /// `attribute_count`: a vertex shader's attribute records.
    pub attribute_count: u32,
    /// The scalar type each record's variable has: the type of the record's
    /// format (`draw.rs`); a record past the slice is a float's.
    pub attribute_types: &'a [AttributeBase],
    /// The varying records ([`Varying`]): a vertex shader's written, a
    /// fragment shader's read. Their count is the Renderer State's
    /// `Varying count` (`varyings.formats.count`).
    pub varyings: &'a [Varying],
    /// `ubo_count`: the uniform buffers the shader names, the sysval
    /// buffer (UBO 1, `PAN_UBO_SYSVALS`) among them when it has sysvals.
    pub ubo_count: u32,
    /// `texture_count`, `sampler_count`.
    pub texture_count: u32,
    pub sampler_count: u32,
    /// `vs.idvs`: the vertex shader was compiled as an IDVS pair (position
    /// and varying programs), drawn by one Indexed Vertex job; otherwise a
    /// vertex job and a tiler job (`GENX(jm_launch_draw)`, Mesa 26.2.1
    /// pan_jm.c:951-1027).
    pub idvs: bool,
    /// `vs.secondary_enable` with its offset, registers and preload.
    pub secondary: Option<Secondary>,
    /// `bifrost.messages`, `bifrost.wait_6`, `bifrost.wait_7`.
    pub messages: [MessagePreload; 2],
    pub wait_6: bool,
    pub wait_7: bool,
    /// `bifrost.blend[i].type` as the register format of the blend
    /// descriptor of target i (`pan_blend_type_from_nir`).
    pub blend_types: [RegisterFileFormat; MAX_BLEND_TYPES],
    /// `bifrost.blend[i].return_offset`: the byte offset in the program
    /// where a blend shader of target i returns, 0 when the target's
    /// `BLEND` ends the program (the descriptor's return value is then 0,
    /// which ends the thread; `panfrost_emit_blend`, Mesa 26.2.1
    /// src/gallium/drivers/panfrost/pan_cmdstream.c:378-382).
    pub blend_returns: [u32; MAX_BLEND_TYPES],
    /// `fs.untyped_color_outputs`: the colours are words of the target's
    /// own base type, whatever the program calls them
    /// ([`super::target::register_format`]).
    pub untyped_colour_outputs: bool,
    /// `fs.can_fpk`: forward pixel kill allowed by the shader.
    pub can_fpk: bool,
    /// `fs.early_fragment_tests`.
    pub early_fragment_tests: bool,
    /// `tls_size`: the bytes of thread-local storage a thread uses.
    pub tls_size: u32,
}

impl ProgramInfo<'_> {
    /// `fau.count` halved, rounded up: the 64-bit FAU slots the Renderer
    /// State's `Uniform count` names (`pan_shader_prepare_bifrost_rsd`,
    /// pan_shader.h:141-142).
    pub fn uniform_count(&self) -> u32 {
        self.info.push.len().div_ceil(2) as u32
    }
}

/// A program in GPU memory: its binary's address and its info.
#[derive(Clone, Copy, Debug)]
pub struct Program<'a> {
    pub binary: u64,
    /// The link it is of: two programs of one stage with one serial have
    /// the same info. None for a program nobody numbers.
    pub serial: Option<core::num::NonZeroU32>,
    pub info: ProgramInfo<'a>,
}
