// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR's facts that the GL core reads: how a colour surface is laid
//! out in the pixel output registers, the render-target class it is compiled
//! for, the per-target key list and the MRT layout. The back end
//! (`yakogl::pvr`) re-exports each under the path it has there.

use crate::backend::{
    gles_surf_int_layout, gles_surf_is_srgb, gles_surf_rt_class, GlesIntLayout, GLES_SURF_RGB10_A2, GLES_SURF_RGBA16F,
    GLES_SURF_RGBA32F,
};

/// Where up to four colour targets go: output registers or tile buffers, and
/// the end-of-tile program that emits them.
pub mod mrt_layout;
/// The per-target key list of a draw's colour targets and its mixed key
/// (docs/notes/pvr-int-mixed-targets.md, sections 2.1, 3 and 5).
pub mod target_keys;

/// This backend draws into a framebuffer with no colour attachment
/// (`backend::DEPTH_ONLY_TARGETS`): a draw with `target_gpu` 0 and a depth or
/// stencil attachment opens a frame whose kick is a z-only render
/// (`flush`: one end-of-tile emit with an empty-tile PBE state that
/// stores nothing, and `CR_ISP_ZLSCTL.zonlyrender`), as Mesa's pvr renders
/// a pass with no colour attachment. The depth/stencil buffer is stored as
/// for any frame.
pub const DRAWS_WITHOUT_COLOUR: bool = true;

/// Whether this GPU can render with the depth and the stencil attachment
/// being different images. The GC7000 has one depth/stencil buffer (one
/// D24S8 image), so it cannot: a framebuffer with separate depth and stencil
/// images is GL_FRAMEBUFFER_UNSUPPORTED there, in ES 2.0 as in ES 3.0
/// (Mesa's etnaviv does the same). The other back ends keep their behaviour:
/// ES 3.0 refuses separate images anyway (4.4.4.2), ES 2.0 allows them.
pub const SEPARATE_DEPTH_STENCIL: bool = true;

/// GL_RGBA32F's pixel as the PowerVR draws it: four 32-bit lanes moved as
/// bits, RGBA32UI's layout (`ShcIntRt` 4 x 32, one output register a
/// channel). The online compiler's integer pack copies a 32-bit channel as
/// it is (`powervr::chain::insert_int_channels`), so a float output lands
/// in its register unconverted, and the clear's raw dwords are the floats'
/// bits (`pack_clear_int`). Mesa stores the format the same way: a
/// 32-bit component is an 8-per-channel source (pvr_arch_job_common.c:
/// 50-52) in pack mode F32F32F32F32 (pvr_arch_formats.c:257). Never
/// blended: the GL core refuses a blended draw into a 32-bit float buffer
/// (EXT_color_buffer_float without GL_EXT_float_blend).
pub const RGBA32F_LANES: GlesIntLayout = GlesIntLayout { channels: 4, bits: 32, signed: false };

/// The raw lanes a surface's colour is drawn, cleared and loaded in: an
/// integer surface's layout, and [`RGBA32F_LANES`] for RGBA32F; `None` for
/// every other surface.
pub const fn raw_layout(fmt: u8) -> Option<GlesIntLayout> {
    if fmt == GLES_SURF_RGBA32F {
        return Some(RGBA32F_LANES);
    }
    gles_surf_int_layout(fmt)
}

/// Is the surface unsigned normalised but accumulated as four halves in two
/// output dwords: the sRGB target (its linear colour, gamma-encoded by the
/// PBE on store) and RGB10_A2 (Mesa's `to_pbe_format`,
/// pco_nir_pvfio.c:103-104: R10G10B10A2_UNORM is written as
/// R16G16B16A16_FLOAT, which the PBE packs A2R10B10G10)? Its clear colour is
/// clamped to [0, 1] and packed as halves, and its shader class is
/// [`rt_class`]'s sRGB one.
#[doc(hidden)]
pub const fn unorm_halves(fmt: u8) -> bool {
    gles_surf_is_srgb(fmt) || fmt == GLES_SURF_RGB10_A2
}

/// The 32-bit pixel output registers a surface's colour takes: the packed
/// dwords of an integer surface ([`ShcIntRt::dwords`], what its program
/// writes), two for RGBA16F's four halves and for an sRGB target's (its
/// linear F16 accumulation), one for every other.
pub fn surf_out_dwords(fmt: u8) -> u32 {
    match raw_layout(fmt) {
        Some(l) => crate::shaderc::ShcIntRt { channels: l.channels, bits: l.bits, signed: l.signed }.dwords(),
        None if fmt == GLES_SURF_RGBA16F || unorm_halves(fmt) => 2,
        None => 1,
    }
}

/// The render-target class (`SHC_RT_*`) a fragment shader drawing into a
/// surface of format `fmt` is compiled for on the PowerVR: the GL core's
/// [`gles_surf_rt_class`], but [`SHC_RT_SRGB`](crate::shaderc::SHC_RT_SRGB)
/// for RGB10_A2 as for SRGB8_ALPHA8. That class's output is the one Mesa
/// gives an R10G10B10A2_UNORM attachment (pco_nir_pvfio.c:103-104, the
/// R16G16B16A16_FLOAT pack: four halves in two dwords), with the source of a
/// blend and the blended colour clamped to [0, 1] as the unsigned normalised
/// target needs (ES 3.0.6 4.1.7); the compiler builds it from the blend key
/// `shc_blend_key_target(SHC_RT_SRGB, masked)` (`powervr::blend`). Only the
/// PBE differs from the sRGB target's: the pack mode and no gamma
/// (`pbe_emit_words`, `pbe_reg_words`). The GL core's own table still
/// says the one-dword class for RGB10_A2; its draw path asks this function
/// for a single target (`gl::draw::target_rt_class`), and beside other
/// targets the draw is refused by name (docs/es3/pvr-formats.md section 10.1).
pub const fn rt_class(fmt: u8) -> u32 {
    if fmt == GLES_SURF_RGB10_A2 {
        crate::shaderc::SHC_RT_SRGB
    } else {
        gles_surf_rt_class(fmt)
    }
}
