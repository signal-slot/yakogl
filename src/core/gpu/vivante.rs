// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GC7000's facts that the GL core and the shader compiler read: the
//! built part's profile and what follows from it, the constant file's size,
//! the lane-z literal knob and the 128-bit texture companions. The back end
//! (`yakogl::vivante`) re-exports each under the path it has there.

use crate::backend::{
    gles_texfmt_bit, GlesTextureBind, GLES_SURF_INT_FIRST, GLES_SURF_INT_LAST, GLES_SURF_RGBA32I, GLES_SURF_RGBA32UI,
    GLES_TEXFMT_R32F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA32I, GLES_TEXFMT_RGBA32UI,
};
use crate::shaderc::ShcShader;

/// The STM32MP257F part's PPU flop-reset job (galcore's), a pure builder
/// the back end and the driver crate can both compile.
pub mod flop_reset;
/// Whether a fragment shader's colour output tries `t1` first (a test
/// knob, off by default).
pub mod knob_colorout_t1;
/// The `[loop]` hang knob: one stream change at a time (a test knob, off by
/// default).
pub mod knob_loop_hang;
/// The vertex-output quarter knob of the STM32MP257F-DK's A/B run.
pub mod knob_vs_out_quarter;
/// Which float literals an instruction source may hold (the test knob over
/// [`READS_LANE_Z_LITERALS`]).
pub mod knobs_lane_z;
/// The parts this back end knows, and the one it is built for.
pub mod profile;
/// The two vertex-window words from a chip's shader cache sizes, as Mesa
/// main and NXP's driver give them (only the `[loop]` hang knob asks).
pub mod vs_window;

/// The constant file: vec4 registers, both stages. The back end's register
/// file has the same number among its registers (`vivante::regs`, a file
/// the tests also compile on its own), and src/vivante/shader.rs refuses a
/// build where the two differ.
pub const GC_NUM_CONSTANTS: u32 = 320;

pub const GC_MAX_VERTEX_ELEMENTS: usize = profile::ACTIVE.streams as usize;

/// Per stage; the two stages share one array.
pub const GC_MAX_SAMPLERS: usize = 16;

/// The alignment asked of the memory of a program's code, in bytes: by the GL
/// core (`gl::draw`) and by the Vivante back end for its own programs. About
/// speed only: code off this boundary runs, and an address that is not aligned
/// is taken as it is. On the STM32MP257F-DK a long program off it was slow and
/// read more memory, and on it was not; that programs lay next to each other
/// was not the cause (tools/cts/log/2027-01-02-mp2-glmark2-bf98472c-program-align).
/// Mesa starts a program on a 4096-byte page.
pub const PROGRAM_ALIGN: u32 = 256;

/// The integer colour surfaces this back end renders into (bit `format -
/// GLES_SURF_INT_FIRST`, `backend::INTEGER_RT_FORMATS`): all nineteen.
///
/// The 64-bit ones (`GC_INT_RT_64BPP`: RGBA16I/UI, RG32I/UI) are drawn as
/// RGBA16F is: the PE misplaces 64-bit pixels in a LINEAR target (gl_test
/// case 44, record `got 0x20000004 want 0x00c2073e`), so every such target
/// is an owned 4x4-tiled level (`vivante/owned.rs`) and a draw into one
/// renders it in place with PE_LOGIC_OP SINGLE_BUFFER(2). A draw with one
/// of them beside other draw buffers, of any pixel size, renders every
/// target in place in its owned level (`owned_mrt` in the back end); a draw
/// with such a target in linear storage is refused by `draw_one`.
///
/// The 128-bit ones ([`GC_INT_RT_PLANES`]: RGBA32I/UI), which the pixel
/// engine has no format for, are drawn as Mesa's etnaviv draws them: two
/// 64-bit `G32R32F` planes, two hardware targets, in the two planes of
/// the owned level (docs/notes/gc-128bit-render-targets.md,
/// docs/notes/gc-derivate-float-surface.md). One in linear storage is
/// refused by `draw_one`.
pub const GC_INTEGER_RT_FORMATS: u32 = (1u32 << (GLES_SURF_INT_LAST - GLES_SURF_INT_FIRST + 1)) - 1;

#[doc(hidden)]
pub const fn int_rt_bit(format: u8) -> u32 {
    1 << (format - GLES_SURF_INT_FIRST)
}

/// The integer surfaces the PE has no format for, drawn as two 64-bit
/// planes (bits as [`GC_INTEGER_RT_FORMATS`]).
pub const GC_INT_RT_PLANES: u32 = int_rt_bit(GLES_SURF_RGBA32I) | int_rt_bit(GLES_SURF_RGBA32UI);

/// The scratch surface for a 4x draw: twice the target on each axis, padded
/// to 64x64 supertiles.
/// This backend draws into a framebuffer with no colour attachment
/// (`backend::DEPTH_ONLY_TARGETS`): `target_gpu` 0 names
/// `ensure_no_colour_surface`'s surface, which is never written.
pub const DRAWS_WITHOUT_COLOUR: bool = true;

/// Whether this GPU renders with a depth image and a stencil image that are
/// different images (GL_EXT_separate_depth_stencil, ES 3.0 4.4.4.2). False:
/// such a framebuffer is GL_FRAMEBUFFER_UNSUPPORTED in ES 2.0 too, as Mesa's
/// etnaviv answers it; dEQP accepts that as NotSupported.
pub const SEPARATE_DEPTH_STENCIL: bool = false;

/// The part's NPOT support: the GC7000UL's NON_POWER_OF_TWO feature bit
/// (galcore's `gcFEATURE_BIT_REG_NonPowerOfTwo`, the NPOT bit of
/// chipMinorFeatures1) is set, so the texture unit samples a
/// non-power-of-two texture with any wrap mode. From Mesa 26.2.1's copy of
/// NXP's feature database, `src/etnaviv/hwdb/nxp/gc_feature_database.h`
/// (tag mesa-26.2.1): both entries matching the board's part (ChipID
/// 0x7000, ChipRevision 0x6204, ProductID 0x70003, EcoID 0x0 and 0x1,
/// CustomerID 0x11, both named `gc7000ULN_v123`, at :18841 and :19735)
/// set it to 1 (:19036 and :19930). The same entries read REG_Halti5 1
/// (:19172), REG_UnifiedSamplers 1 (:19090), REG_SeamlessCubeMap 1
/// (:19049), REG_LinearTextureSupport 1 (:19037) and NO_ASTC 1 (:19200):
/// a HALTI5 core with unified samplers, seamless cube maps and linear
/// textures, and no ASTC. Mesa's etnaviv driver turns that database bit
/// into its own NON_POWER_OF_TWO feature (`ETNA_FEATURE(REG_NonPowerOfTwo,
/// NON_POWER_OF_TWO)`, src/etnaviv/hwdb/etna_hwdb.c:65, same tag) and
/// claims GL_OES_texture_npot only where the feature is set
/// (docs/es2-cts-failures.md section H), so this is the hardware fact the
/// GC7000 build's claim rests on (`gl::state::NPOT_EXTENSION`;
/// tests/vivante_npot.rs pins it). The bit is the built part's
/// ([`profile::ACTIVE`]); the ST part's row sets it too.
pub const NON_POWER_OF_TWO: bool = profile::ACTIVE.non_power_of_two;

/// Whether the online compile of the built part may put a float literal in an
/// f20 immediate ([`profile::ChipProfile::reads_lane_z_literals`]): true on
/// the i.MX8MP's GC7000UL, false on the STM32MP257F (`vivante-st`). The
/// compile takes it as its default
/// (`shaderc::online::select::SelectOptions::BUILT`); false puts every float
/// literal in the constant file. False does not say that the ST part misreads
/// f20 literals: the board refuted that cause, and what makes lanes z and w
/// right there is the GPU's flop-reset job at the ring init
/// (docs/notes/stm32mp257f-dk-lane-z.md, section 6.14). The ST row keeps the
/// placement that its recorded DK sweeps ran with.
pub const READS_LANE_Z_LITERALS: bool = profile::ACTIVE.reads_lane_z_literals;

/// Whether the built part's fragment shaders keep every `mul` and `mad`
/// result out of lanes z and w ([`profile::ChipProfile::fs_mul_zw_split`]):
/// false on the i.MX8MP's GC7000UL, true on the STM32MP257F (`vivante-st`).
/// The online compile takes it as its default
/// (`knobs_lane_z::fs_zw_split`, read by `shaderc::online::codegen`).
pub const FS_ZW_SPLIT: bool = profile::ACTIVE.fs_mul_zw_split;

/// Whether the built part's vertex shaders keep every `mul` and `mad` that
/// writes a temporary out of lanes z and w
/// ([`profile::ChipProfile::vs_mul_zw_split`]): false on the i.MX8MP's
/// GC7000UL, true on the STM32MP257F (`vivante-st`). The online compile takes
/// it as its default (`knobs_lane_z::vs_zw_split`, read by
/// `shaderc::online::codegen`).
pub const VS_ZW_SPLIT: bool = profile::ACTIVE.vs_mul_zw_split;

/// `GL_ALIASED_LINE_WIDTH_RANGE` of a part (its profile's `line_width_range`).
pub const fn line_width_range_of(p: &profile::ChipProfile) -> [f32; 2] {
    p.line_width_range
}

/// The built part's `GL_ALIASED_LINE_WIDTH_RANGE` ([`profile::ACTIVE`]):
/// [1.0, 16.0] on the i.MX8MP's GC7000UL, as the GL core reported before the
/// profile carried it, and on the STM32MP257F (`vivante-st`), as measured
/// there (Q11, record 20261125-1540-q11-be8802a9).
pub const LINE_WIDTH_RANGE: [f32; 2] = line_width_range_of(profile::ACTIVE);

/// The vec4 registers a shader's constant file takes: its dword count
/// rounded up, because the fragment stage starts on a whole register.
pub fn constant_registers(sh: &ShcShader) -> u32 {
    (sh.viv.const_count as u32).div_ceil(4)
}

/// Do the two stages' constant files fit the one file they share
/// ([`GC_NUM_CONSTANTS`] registers, the vertex stage's first)? `Err` holds
/// the two register counts. The link asks (shaderc/online/backend.rs);
/// nothing else stops a program whose literals push it past the file, since
/// the GL's uniform limits count uniforms only.
pub fn constant_files_fit(vs: &ShcShader, fs: &ShcShader) -> Result<(), (u32, u32)> {
    let (v, f) = (constant_registers(vs), constant_registers(fs));
    if v + f > GC_NUM_CONSTANTS {
        return Err((v, f));
    }
    Ok(())
}

/// Is `format` a class of 128-bit texels (RGBA32F, RGBA32UI, RGBA32I)? The
/// TE has no format for one; Mesa samples it as two G32R32 planes
/// (etnaviv_format.h:86-96, `format_is_128bit`).
pub fn is_wide128(format: u8) -> bool {
    matches!(format, GLES_TEXFMT_RGBA32F | GLES_TEXFMT_RGBA32UI | GLES_TEXFMT_RGBA32I)
}

/// Is `t` sampled as two G32R32 planes? A 128-bit class, complete, that the
/// sampled mask holds. GC_SAMPLED_TEXFMTS holds all three (gc-wide128-flip;
/// the compiler joins the two look-ups, docs/notes/gc-128bit-texture-sampling.md);
/// a host test that hides them (`TEST_HIDDEN_SAMPLED`) makes this false, and
/// such a binding samples the black texel, by name.
pub fn wide128_sampled(t: &GlesTextureBind) -> bool {
    t.incomplete == 0 && is_wide128(t.format) && crate::backend::sampled_texfmts() & gles_texfmt_bit(t.format) != 0
}

/// Do the shadow look-ups of `t` compare in the shader rather than in the
/// texture engine? A float depth texture (DEPTH_COMPONENT32F,
/// DEPTH32F_STENCIL8: the R32F class the GL core keeps every depth texture
/// in, `compare_op` bit 3 clear) under GL_COMPARE_REF_TO_TEXTURE
/// (`compare_op` bit 4 clear), complete, and sampled from its own storage
/// (`depth_id` 0: no depth object of the back end stands in for the texels).
/// The texture engine's compare clamps the reference, which ES 3.0.6
/// 3.8.15.1 does not do for float depth, so the shader compares, as Mesa's
/// etnaviv does (`shadow_compare_no_clamp`; docs/notes/gc-shadow-compare.md
/// sections 10 and 11).
///
/// The one rule both halves read: the GL core keys the unit's compare into
/// the stage's per-draw key (`Planes::cmp_mask`, the shader compares) when
/// this is true, and the back end then samples the texture's owned D24S8
/// storage as D24X8 with no engine compare (`vivante::texture`,
/// `vivante::owned_desc`). Only a build with the in-process compiler has the
/// key; without it the engine compares, as it does for fixed-point depth.
pub fn float_depth_compare(t: &GlesTextureBind) -> bool {
    t.format == GLES_TEXFMT_R32F && t.compare_op & (16 | 8) == 0 && t.incomplete == 0 && t.depth_id == 0
}

/// The descriptor slots the hardware has: one 32-entry array the two stages
/// share (`VS_SAMPLER_BASE`; Mesa etnaviv_texture.c:434-438).
pub const GC_HW_SAMPLER_SLOTS: u32 = 32;

/// The slot of the companion sampler of a stage's `rank`-th 128-bit binding
/// (in unit order), the stage's slots starting at `base` and its units
/// taking `count` of them: Mesa's unified packing, the companions right after
/// the stage's own slots (`etna_pack_unified_companions`, etnaviv_texture.c:
/// 301-322, `comp = nr` counting up). No GL unit can be there, so no binding
/// is ever displaced. `None` past the 32-slot array: the binding has no
/// companion and samples the black texel, by name (Mesa's `~0U`, with which
/// it skips the pair, etnaviv_texture_desc.c:505).
pub fn companion_slot(base: u32, count: u32, rank: u32) -> Option<u32> {
    let slot = base + count + rank;
    (slot < GC_HW_SAMPLER_SLOTS).then_some(slot)
}
