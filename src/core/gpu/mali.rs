// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali-G610's facts that the backend contract and the GL core read. The
//! back end (`yakogl::mali`) re-exports each under the path it has there.

/// A framebuffer with no colour attachment is drawn
/// (`backend::DEPTH_ONLY_TARGETS`): the GL core reports it complete and
/// hands its draws over with `target_gpu` 0 at the depth/stencil size. Each
/// is recorded into a frame with no colour surface, Mesa 26.2.1 panfrost's
/// frame of `nr_cbufs` 0 (`frame::begin_frame_depth_only`: one dummy
/// render target, Write Enable off; the draws' blend off and render target
/// mask 0), whose depth/stencil is written back to its pair's buffer as any
/// frame's, so a later pass samples the depth texture through
/// `mali_depth_resolve` (docs/notes/mali-depth-only.md).
pub const DRAWS_WITHOUT_COLOUR: bool = true;

/// The texel formats this backend samples (`backend::sampled_texfmts`):
/// none, until the texture descriptor (`genxml::v10::Texture`, `Plane`) is
/// written by a draw.
pub const SAMPLED_TEXFMTS: u32 = 0;

/// The integer colour surfaces it renders (`backend::INTEGER_RT_FORMATS`):
/// none.
pub const INTEGER_RT_FORMATS: u32 = 0;

/// Colour targets one draw writes (`backend::DRAW_TARGETS`): four, ES 3.0's
/// minimum and the most the GL core carries. The hardware has eight
/// (`MALI_BIFROST_BLEND_MAX_RT`, v10.xml:1034; Mesa 26.2.1's `pan_get_max_cbufs`,
/// src/gallium/drivers/panfrost/pan_screen.c:700-701). This is what the GL
/// core reports as GL_MAX_COLOR_ATTACHMENTS / GL_MAX_DRAW_BUFFERS, so
/// glFramebufferTexture2D(GL_COLOR_ATTACHMENT1) is not GL_INVALID_ENUM
/// (docs/notes/mali-mrt-attachments.md). A draw of several opens a frame of
/// them all (`frame::begin_frame_targets`, `colour_targets`).
pub const DRAW_TARGETS: usize = 4;

/// Vertex-stage texture units (`backend::GLES_VS_TEX_UNITS`): 16, the most
/// the GL core binds; a vertex shader reads one of them (its look-up's
/// `MaliShader::sampler`, bound in the vertex resource table). Mesa
/// 26.2.1 gives every stage PIPE_MAX_SAMPLERS samplers
/// (src/gallium/drivers/panfrost/pan_screen.c:593;
/// src/gallium/include/pipe/p_state.h:68, 32).
pub const VS_TEX_UNITS: usize = 16;

/// The largest point size (`gl::state` POINT_SIZE_MAX): Mesa's
/// `max_point_size` for this GPU, 4095.9375 (Mesa 26.2.1,
/// src/gallium/drivers/panfrost/pan_screen.c:913-916, one assignment chain
/// that ends in `max_point_size` and `max_point_size_aa`; the
/// Primitive Size descriptor's float, v10.xml:2166).
pub const POINT_SIZE_MAX: f32 = 4095.9375;
