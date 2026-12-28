// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali-G610's facts that the backend contract and the GL core read, and
//! the two conversions of a pushed word that the frame builder applies and
//! the code generator's tests repeat. The back end (`yakogl::mali`)
//! re-exports each under the path it has there.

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

/// Whether this GPU renders with a depth image and a stencil image that are
/// different images (GL_EXT_separate_depth_stencil, ES 3.0 4.4.4.2). False:
/// such a framebuffer is GL_FRAMEBUFFER_UNSUPPORTED in ES 2.0 too, as Mesa's
/// etnaviv answers it; dEQP accepts that as NotSupported.
pub const SEPARATE_DEPTH_STENCIL: bool = true;

/// The ES 3.0 texel classes this backend samples (`backend::sampled_texfmts`,
/// bit [`crate::backend::gles_texfmt_bit`]): RGBA32I and RGBA32UI, each
/// read in place as Mesa 26.2.1 panfrost reads R32G32B32A32_SINT/UINT on
/// v10 (`RGBA32I` / `RGBA32UI` in the RGBA order, pan_format.c:443, 547;
/// clump RAW128 by its 16-byte block, pan_texture.c:303-323;
/// `mali::backend::texel_format`). So glTexImage2D(GL_RGBA32I / GL_RGBA32UI)
/// is storage, and with [`INTEGER_RT_FORMATS`] a complete colour attachment
/// (gl_test 228). The GL core's own classes (RGBA8, the float trio) are
/// sampled too but not listed; no other ES 3.0 class is.
pub const SAMPLED_TEXFMTS: u32 =
    (1 << crate::backend::GLES_TEXFMT_RGBA32I) | (1 << crate::backend::GLES_TEXFMT_RGBA32UI);

/// The texel classes an arch-7 GPU samples (`backend::sampled_texfmts`, bit
/// [`crate::backend::gles_texfmt_bit`]): the GL core's own (RGBA8, the float
/// trio), which the formats that fall back to them ask for, and every ES 3.0
/// class in the format Mesa 26.2.1's v7 table gives its pipe format
/// (pan_format.c:231-241, 388-454, 528; `mali::backend::texel_format`), the
/// packed one- and two-channel ones included; and a fixed-point depth as the
/// Z24X8 UNORM words its compare needs (pan_format.c's Z24X8_UNORM row,
/// [`crate::backend::GLES_TEXFMT_Z24X8`]). Left out, with what the GL core
/// does instead:
///
/// - RGB10A2: a class in this set is a colour target too
///   (`backend::rt_format_drawable`), which src/mali/jm/ does not render yet;
///   GL_RGB10_A2 is held in RGBA8;
/// - R8 and RG8, L8, A8 and LA8, RGB565: held in RGBA8, in both reports.
pub const SAMPLED_TEXFMTS_JM: u64 = {
    use crate::backend::*;
    let classes = [
        GLES_TEXFMT_RGBA8,
        GLES_TEXFMT_SRGB8_A8,
        GLES_TEXFMT_RGBA16F,
        GLES_TEXFMT_R16F,
        GLES_TEXFMT_R32F,
        GLES_TEXFMT_Z24X8,
        GLES_TEXFMT_RGBA32F,
        GLES_TEXFMT_R11G11B10F,
        GLES_TEXFMT_RGB9E5,
        GLES_TEXFMT_RGB10A2UI,
        GLES_TEXFMT_R8_SNORM,
        GLES_TEXFMT_RG8_SNORM,
        GLES_TEXFMT_RGBA8_SNORM,
        GLES_TEXFMT_R8UI,
        GLES_TEXFMT_R8I,
        GLES_TEXFMT_RG8UI,
        GLES_TEXFMT_RG8I,
        GLES_TEXFMT_RGBA8UI,
        GLES_TEXFMT_RGBA8I,
        GLES_TEXFMT_R16UI,
        GLES_TEXFMT_R16I,
        GLES_TEXFMT_RG16UI,
        GLES_TEXFMT_RG16I,
        GLES_TEXFMT_RGBA16UI,
        GLES_TEXFMT_RGBA16I,
        GLES_TEXFMT_R32UI,
        GLES_TEXFMT_R32I,
        GLES_TEXFMT_RG32UI,
        GLES_TEXFMT_RG32I,
        GLES_TEXFMT_RGBA32UI,
        GLES_TEXFMT_RGBA32I,
        GLES_TEXFMT_ETC2_SRGB_RGB,
        GLES_TEXFMT_ETC2_SRGB_RGBA,
    ];
    let (mut m, mut i) = (0u64, 0);
    while i < classes.len() {
        m |= gles_texfmt_bit(classes[i]);
        i += 1;
    }
    m
};

/// The texel classes the GPU at hand samples: [`SAMPLED_TEXFMTS`], and
/// [`SAMPLED_TEXFMTS_JM`] on a job manager's.
pub fn sampled_texfmts() -> u64 {
    if job_manager() {
        SAMPLED_TEXFMTS_JM
    } else {
        SAMPLED_TEXFMTS as u64
    }
}

/// The integer colour surfaces it renders (`backend::INTEGER_RT_FORMATS`,
/// bit `format - GLES_SURF_INT_FIRST`): RGBA32I and RGBA32UI, each a RAW128
/// render target whose words the fragment shader's BLEND stores in its
/// output's register format (`frame::TargetFormat::Rgba32i`, `Rgba32ui`;
/// gl_test 241/242). A frame of one starts from a whole colour clear of it
/// (`mali::backend::NOT_BUILT_INT_LOAD`).
pub const INTEGER_RT_FORMATS: u32 = (1 << (crate::backend::GLES_SURF_RGBA32I - crate::backend::GLES_SURF_INT_FIRST))
    | (1 << (crate::backend::GLES_SURF_RGBA32UI - crate::backend::GLES_SURF_INT_FIRST));

/// Colour targets one draw writes (`backend::DRAW_TARGETS`): four, ES 3.0's
/// minimum and the most the GL core carries. The hardware has eight
/// (`MALI_BIFROST_BLEND_MAX_RT`, v10.xml:1034; Mesa 26.2.1's `pan_get_max_cbufs`,
/// src/gallium/drivers/panfrost/pan_screen.c:700-701). This is what the GL
/// core reports as GL_MAX_COLOR_ATTACHMENTS / GL_MAX_DRAW_BUFFERS, so
/// glFramebufferTexture2D(GL_COLOR_ATTACHMENT1) is not GL_INVALID_ENUM
/// (docs/notes/mali-mrt-attachments.md). A draw of several opens a frame of
/// them all (`frame::begin_frame_targets`, `colour_targets`).
pub const DRAW_TARGETS: usize = 4;

/// The GPU at hand is a job manager's, arch 7 (the Mali-G31): the back end
/// says so when its bring-up finds one (src/mali/backend_jm.rs) and takes it
/// back at its shutdown. The constants above are arch 10's; what differs on
/// arch 7 and is no entry of the back end's table (`mali::backend::jm_table`)
/// is asked through [`draw_targets`], [`renders_srgb`],
/// [`renders_rgb10a2`] and [`integer_rt_formats`].
static JOB_MANAGER: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// [`JOB_MANAGER`], from the back end's bring-up and shutdown.
pub fn set_job_manager(on: bool) {
    JOB_MANAGER.store(on, core::sync::atomic::Ordering::Relaxed);
}

/// Whether the GPU at hand is a job manager's ([`set_job_manager`]).
pub fn job_manager() -> bool {
    JOB_MANAGER.load(core::sync::atomic::Ordering::Relaxed)
}

/// The colour targets one draw writes on the GPU at hand: [`DRAW_TARGETS`],
/// and one on a job manager's, whose frame builder refuses a second one
/// (src/mali/arch.rs `NOT_BUILT_JM_TARGETS`).
pub fn draw_targets() -> usize {
    if job_manager() {
        1
    } else {
        DRAW_TARGETS
    }
}

/// Whether the GPU at hand renders into the sRGB surface
/// (`backend::GLES_SURF_SRGB8_A8`), encoding what it writes and blending in
/// linear space: a job manager's does (src/mali/jm/target.rs, the blend
/// unit's sRGB conversion); arch 10's frame builder has no sRGB target.
pub fn renders_srgb() -> bool {
    job_manager()
}

/// The integer colour surfaces the GPU at hand renders, as
/// [`INTEGER_RT_FORMATS`], arch 10's: every one on a job manager's, each raw
/// in the tile buffer (src/mali/jm/target.rs).
pub fn integer_rt_formats() -> u32 {
    use crate::backend::{GLES_SURF_INT_FIRST, GLES_SURF_INT_LAST};
    if job_manager() {
        (1 << (GLES_SURF_INT_LAST - GLES_SURF_INT_FIRST + 1)) - 1
    } else {
        INTEGER_RT_FORMATS
    }
}

/// Whether the GPU at hand takes a colour mask and a blend per target from
/// the GL core (`backend::state_per_target`): a job manager's does, in a
/// Blend descriptor a target (src/mali/jm/draw.rs). arch 10 could, by its own
/// Blend descriptors; its path reads the masks of the clear quad alone.
pub fn state_per_target() -> bool {
    job_manager()
}

/// Whether the GPU at hand renders the RGB10_A2 surface
/// (`backend::GLES_SURF_RGB10_A2`) whether or not it samples the class: a
/// job manager's does (src/mali/jm/target.rs).
pub fn renders_rgb10a2() -> bool {
    job_manager()
}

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

/// Component `c` of `gl_FbWposYTransform` for a draw into a target of
/// `height` rows stored top-down (`flip_y`) or bottom-up (the frame
/// builder's `PushWord::FbWposYTransform`).
pub fn fb_wpos_y_transform(flip_y: bool, height: u32, c: usize) -> f32 {
    let h = height as f32;
    let t = if flip_y { [-1.0, h, 1.0, 0.0] } else { [1.0, 0.0, -1.0, h] };
    t[c & 3]
}

/// `_mesa_float_to_half` (Mesa 26.2.1 src/util/half_float.c, the
/// round-to-nearest-even conversion) of an fp32 value's bits.
pub fn f32_to_f16(bits: u32) -> u16 {
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let man = bits & 0x7f_ffff;
    if exp == 0xff {
        return sign | if man != 0 { 0x7e00 } else { 0x7c00 };
    }
    /* the fp16 biased exponent */
    let e = exp - 127 + 15;
    if e >= 31 {
        return sign | 0x7c00;
    }
    let round = |q: u32, r: u32, half: u32| q + (r > half || (r == half && q & 1 == 1)) as u32;
    if e <= 0 {
        /* an fp16 subnormal; below half the smallest one it is zero */
        if e < -10 || exp == 0 {
            return sign;
        }
        let m = man | 0x80_0000;
        let shift = (14 - e) as u32;
        /* a carry to 0x400 is the smallest normal, encoded as it is */
        return sign | round(m >> shift, m & ((1 << shift) - 1), 1 << (shift - 1)) as u16;
    }
    /* a carry out of the mantissa bumps the exponent, up to inf */
    sign | round((e as u32) << 10 | man >> 13, man & 0x1fff, 0x1000) as u16
}
