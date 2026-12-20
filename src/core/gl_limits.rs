// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL limits the shader compiler and the back ends read beside the GL
//! core: what the queries report, what the link enforces and what the
//! shader's `gl_Max*` constants hold, so the three cannot disagree. The GL
//! core re-exports each (`yakogl::gl::context::MAX_VARYING_VECTORS`); use
//! those paths.

/// The GLES2 minimum (the value GL_MAX_VERTEX_ATTRIBS reports).
pub const MAX_VERTEX_ATTRIBS: usize = 16;
/// 384 vec4 per stage: Qt Quick 3D keeps its full light set when the RHI
/// reports >= 325 vec4, else it regenerates its material shaders at run time.
pub const MAX_UNIFORM_DWORDS: usize = 1536;
/// GL_MAX_VERTEX_UNIFORM_VECTORS and GL_MAX_FRAGMENT_UNIFORM_VECTORS: the
/// uniform block in vec4s. The link packs each stage's uniforms against these
/// (`shaderc::packing`, GLSL ES 1.00 Appendix A), the query answers with them
/// and the shader's gl_MaxVertexUniformVectors / gl_MaxFragmentUniformVectors
/// read them, so the three cannot disagree.
pub const MAX_VERTEX_UNIFORM_VECTORS: usize = MAX_UNIFORM_DWORDS / 4;
pub const MAX_FRAGMENT_UNIFORM_VECTORS: usize = MAX_UNIFORM_DWORDS / 4;
/// GL_MAX_TEXTURE_IMAGE_UNITS and gl_MaxTextureImageUnits: the samplers a
/// fragment shader may use. Every backend's per-draw fragment table holds
/// GLES_MAX_TEX_BINDS (16) bindings, and the link enforces this limit
/// (program.rs `check_sampler_counts`).
pub const CAP_TEXTURE_UNITS: usize = 16;
/// GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS and gl_MaxCombinedTextureImageUnits:
/// the GL texture units (glActiveTexture's range, a sampler uniform's range,
/// the per-unit binding arrays), which the vertex and fragment stages of one
/// program share (ES 2.0 6.2); the link enforces the sum of the two stages'
/// samplers against it. 32, ES 3.0's minimum (Table 6.32), on every GPU: a
/// unit is GL state only. The draw hands each backend compacted per-stage
/// bindings (draw.rs: `GlesTextureBind::unit` is the sampler binding, not the
/// GL unit), each stage under its own limit (CAP_TEXTURE_UNITS,
/// GLES_VS_TEX_UNITS), so no backend table is indexed by the unit. It was
/// 16, the fragment limit, and dEQP-GLES2 uniform_api reported 8 cases
/// "18/20/28 combined texture units required, 16 supported" on the Pi 4.
pub const CAP_COMBINED_TEXTURE_UNITS: usize = 32;
const _: () = assert!(CAP_TEXTURE_UNITS <= crate::backend::GLES_MAX_TEX_BINDS);
const _: () = assert!(CAP_TEXTURE_UNITS <= CAP_COMBINED_TEXTURE_UNITS);
const _: () = assert!(crate::backend::GLES_VS_TEX_UNITS <= CAP_COMBINED_TEXTURE_UNITS);
/* the sampler-unit tables are u8 (GlProgram fs_sampler_unit, vs_sampler_unit) */
const _: () = assert!(CAP_COMBINED_TEXTURE_UNITS <= 256);
/// GL_MAX_VARYING_VECTORS: what the GPU carries AND this driver programs --
/// the ES 3.0 caps are min(hardware, implemented), never a promise
/// (RESULTS.md at 275bb1519, "ES 3.0 conformance gaps"). The in-process
/// compiler's `gl_MaxVaryingVectors` reads this too, so the query and the
/// shader constant cannot disagree.
///
/// GC7000: 15. The part has 16 varyings (hwdb `varyings_count`, etnaviv's
/// max_varyings) and the vertex stage's 16 io rows (SHC_VIV_MAX_IO) carry
/// the position beside them, so 15 reach the fragment stage; since 6719382
/// the driver programs all of them. ES 3.0's minimum is 15.
#[cfg(feature = "gpu-vivante")]
pub const MAX_VARYING_VECTORS: usize = 15;
/// PowerVR: 15, ES 3.0's minimum, which is what the compiler and the back
/// end carry (tests/es3_pvr_varyings.rs builds and draws with it):
///
/// * the records and the fragment chain hold 16 varyings
///   (shaderc/mod.rs `ShcShader::varyings`, online/powervr/abi.rs `widths`,
///   online/powervr/chain.rs `comps`), and the PDS coefficient program
///   iterates 16 (pvr/ffi.rs PVR_PDS_COEFF_MAX_VARYINGS, pvr/backend.rs
///   `CoeffOnce::cv`);
/// * the USC's `ditr`/`ditrp` coefficient offset is 6 bits in units of 4
///   (online/powervr/isa_tables.rs `coff`, Shr2): 252 coefficients. A
///   fragment shader lays out W, then gl_FragCoord.z's and gl_PointCoord's
///   sets, then 16 coefficients per vec4 (online/powervr/fragment.rs
///   `coefficient_offsets`): the fifteenth vec4 starts at 240 with all
///   three present, a sixteenth would start at 256 and not encode;
/// * the PPP's varying count is 8 bits (Mesa csbgen rogue/ppp.xml
///   STATE_VARYING0 `f32_linear`) and the VDM's vertex output size 8 bits
///   in units of 4 dwords (rogue/vdm.xml VDM_STATE4 `vs_output_size`): 60
///   components and 64 dwords fit either.
///
/// Under `report-es2` 8, the ES 2.0 answer as it was (tests/es2_report_guard.rs).
#[cfg(all(feature = "gpu-powervr", not(feature = "report-es2")))]
pub const MAX_VARYING_VECTORS: usize = 15;
#[cfg(all(feature = "gpu-powervr", feature = "report-es2"))]
pub const MAX_VARYING_VECTORS: usize = 8;
/// V3D: 15, ES 3.0's minimum. The hardware takes 64 scalar fragment inputs
/// (Mesa v3d_limits.h V3D_MAX_FS_INPUTS), which is 16 vec4; 15 are what a
/// vertex shader's gl_Position leaves in the 16 the GL names. The compiler
/// packs one `ldvary` per component (es100/varyings15 builds the 60-component
/// fragment shader), the shader record carries the count, and the job builder
/// writes the flat/centroid flag words in groups of 24 inputs as Mesa's
/// `v3dx_emit_varying_flags` does (tests/es3_v3d_varyings.rs).
///
/// Under `report-es2` 8, the ES 2.0 answer as it was (tests/es2_report_guard.rs).
#[cfg(all(feature = "gpu-v3d", not(feature = "report-es2")))]
pub const MAX_VARYING_VECTORS: usize = 15;
#[cfg(all(feature = "gpu-v3d", feature = "report-es2"))]
pub const MAX_VARYING_VECTORS: usize = 8;
/// Mali-G610: 8, the ES 2.0 minimum, as the V3D's first cut: nothing has
/// been compiled for it yet. Mesa's panfrost takes 32 inputs a stage on
/// arch >= 9 (Mesa 26.2.1, src/gallium/drivers/panfrost/pan_screen.c:573).
#[cfg(feature = "gpu-mali")]
pub const MAX_VARYING_VECTORS: usize = 8;
/// Sampler bindings per fragment shader.
pub const CAP_SAMPLERS: usize = 16;
/// GL_MAX_DRAW_BUFFERS: the colour outputs one draw WRITES, which is what
/// the back end draws. The count comes from
/// [`crate::backend::draw_targets`]: `DRAW_TARGETS` in `src/core/backend.rs`
/// holds one arm per GPU. The query,
/// glDrawBuffers, glClearBuffer and the shader's gl_MaxDrawBuffers all read
/// this one function; arrays are sized by `gl::context::CAP_COLOR_ATTACHMENTS`.
pub fn max_draw_buffers() -> usize {
    crate::backend::draw_targets()
}
/// GL_MAX_VERTEX_OUTPUT_COMPONENTS and GL_MAX_FRAGMENT_INPUT_COMPONENTS:
/// four components per varying vector, per GPU with MAX_VARYING_VECTORS.
/// The shader's gl_MaxVertexOutputVectors / gl_MaxFragmentInputVectors are
/// these divided by four (ES 3.00 section 7.3), so raising one here moves
/// the shader's value with it.
///
/// V3D: 64, one vec4 more than the varyings: the VPM output record is sized by
/// what the fragment shader reads (the coordinate/vertex shader writes only
/// the components the linked fragment shader asks for), so a vertex shader
/// may declare 16 vec4 outputs as long as 15 are read.
///
/// PowerVR: 64 as well, ES 3.0's minimum (table 6.33). A `ShcShader` holds
/// 16 varying rows, the vertex output record is sized by the varyings the
/// vertex shader writes, and the coefficient program iterates only what the
/// fragment shader reads, at the offsets the link patched in
/// (src/pvr/backend.rs), so 16 vec4 outputs beside gl_Position and
/// gl_PointSize link and draw with 15 read; a 17th is refused when the
/// vertex shader compiles (src/shaderc/online/powervr/assemble.rs
/// `vertex_output_writes`). The 60 it used to report was a software choice,
/// not a hardware limit (tests/es3_pvr_vout64.rs).
///
/// GC7000UL: 64 as well. Position is not an `out[]` row, and a vertex shader
/// has up to `SHC_VIV_MAX_IO` (16) of them: sixteen vec4 outputs compile
/// (abi.rs `vs_load_balancing` bands 10..16, docs/notes/gc-vs-load-balancing.md)
/// and the draw programs VS_OUTPUT_COUNT for position and the outputs the
/// fragment shader reads (at most 15, MAX_VARYING_VECTORS); a seventeenth is
/// refused at compile (abi.rs `io_list`, `AbiError::TooManyIo`). Mesa's
/// etnaviv answers `max_vs_outputs * 4` with varyings at most
/// `max_vs_outputs - 1` (Mesa 26.2.1 etnaviv_screen.c:181, :963-968). The
/// 60 it reported was MAX_VARYING_VECTORS * 4, a software choice
/// (tests/es3_gc_vout64.rs, tests/gc_rc10_limits.rs).
#[cfg(all(any(feature = "gpu-v3d", feature = "gpu-powervr", feature = "gpu-vivante"), not(feature = "report-es2")))]
pub const MAX_VERTEX_OUTPUT_COMPONENTS: usize = 64;
#[cfg(not(all(
    any(feature = "gpu-v3d", feature = "gpu-powervr", feature = "gpu-vivante"),
    not(feature = "report-es2")
)))]
pub const MAX_VERTEX_OUTPUT_COMPONENTS: usize = MAX_VARYING_VECTORS * 4;
pub const MAX_FRAGMENT_INPUT_COMPONENTS: usize = MAX_VARYING_VECTORS * 4;
/// GL_MIN/MAX_PROGRAM_TEXEL_OFFSET, ES 3.0's minimum range: the values the
/// GL core reports, and the shader's gl_Min/MaxProgramTexelOffset.
pub const MIN_PROGRAM_TEXEL_OFFSET: i32 = -8;
pub const MAX_PROGRAM_TEXEL_OFFSET: i32 = 7;
/// Dwords the fragment uniform allocation keeps past the block, for a blend
/// variant's `glBlendColor` constants (`SHC_BLEND_CONSTS_DWORDS`).
pub const BLEND_CONSTS_DWORDS: usize = crate::shaderc::SHC_BLEND_CONSTS_DWORDS;
