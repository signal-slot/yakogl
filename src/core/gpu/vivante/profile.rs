// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What one Vivante part is, as this backend needs to know it: the ids, the
//! limits and the feature bits of its hardware database row, and the line
//! width range the GL core reports for it.
//!
//! Three parts of the same family: the i.MX8MP's GC7000UL, which the backend
//! was written for, the i.MX 8M Nano's GC7000UL of revision 0x6203 (below),
//! and the STM32MP257F's
//! `GCNANOULTRA31_VIP2` (model 0x8000, revision 0x6205, product 0x80003,
//! eco 0, read on the board under ST's Linux, issue #1281). Every value is
//! from Mesa 26.2.1's copies of the vendors' databases (tag mesa-26.2.1):
//! NXP's `src/etnaviv/hwdb/nxp/gc_feature_database.h`, the `gc7000ULN_v123`
//! entry at :18839, and ST's `src/etnaviv/hwdb/st/gc_feature_database.h`,
//! the `GCNANOULTRA31_VIP2` entry at :4720. The comparison is section 3 of
//! docs/notes/pre-study-stm32mp257f-dk.md.
//!
//! The i.MX 8M Nano's part (model 0x7000, revision 0x6203, product 0x70003,
//! eco 0, customer 0x4, read from its registers on the 8M Nano EVK,
//! docs/notes/pre-study-imx8mn-evk.md section 1.2) is NXP's `gc7000ULN_v122`
//! entry at :17945 of the same file; it differs from the i.MX8MP's row in
//! the revision, the customer id and four bits no field here holds
//! (docs/notes/imx8mn-gc-differences.md).
//!
//! The backend is built for one part, [`ACTIVE`]: the i.MX8MP's, the
//! STM32MP257F's with the `vivante-st` feature, or the i.MX 8M Nano's with
//! the `vivante-imx8mn` feature (Cargo.toml; the two exclude each other).
//! Nothing carries the GPU's identity to the backend at run time yet, so the
//! part is chosen when the library is built.

use core::ffi::CStr;

/// One part: its database row as far as this backend reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChipProfile {
    /// The backend's name (`YakoglBackend::name`).
    pub name: &'static CStr,
    /// `GL_RENDERER`, NUL-terminated: "Vivante <chip> (YakoGL)".
    pub renderer: &'static [u8],
    /// `ChipID`, `ChipRevision`, `ProductID`: what [`lookup`] matches.
    pub model: u32,
    pub revision: u32,
    pub product: u32,
    /// `EcoID` and `CustomerID` of the entry cited. The lookup does not
    /// match them: the i.MX8MP's two entries (eco 0 and 1) and ST's two
    /// (eco 0 and 1, :4720 and :5651) read the same in every field here,
    /// and neither board's customer id was read.
    pub eco: u32,
    pub customer: u32,

    /// `gcFEATURE_VALUE_InstructionCount`.
    pub instructions: u32,
    /// `gcFEATURE_VALUE_TempRegisters`.
    pub temp_registers: u32,
    /// `gcFEATURE_VALUE_NumberOfConstants`, vec4 registers of both stages
    /// ([`super::GC_NUM_CONSTANTS`]).
    pub constants: u32,
    /// `gcFEATURE_VALUE_VaryingCount` (`vivante::state::GC_MAX_VARYINGS`).
    pub varyings: u32,
    /// `gcFEATURE_VALUE_Streams` ([`super::GC_MAX_VERTEX_ELEMENTS`]: bounds
    /// both the streams and the vertex elements the back end programs).
    pub streams: u32,
    /// `gcFEATURE_VALUE_NumPixelPipes`.
    pub pixel_pipes: u32,
    /// `gcFEATURE_VALUE_NumShaderCores`.
    pub shader_cores: u32,
    /// `gcFEATURE_VALUE_ThreadCount`.
    pub threads: u32,

    /// `gcFEATURE_BIT_REG_NonPowerOfTwo`: the texture unit samples an NPOT
    /// texture with any wrap mode ([`super::NON_POWER_OF_TWO`]).
    pub non_power_of_two: bool,
    /// `gcFEATURE_BIT_WIDELINE_TRIANGLE_EMU`: wide lines are drawn as
    /// triangles by the driver, so Mesa reports a line width of 1.0 at most
    /// (`etnaviv_screen.c:366-368`). Kept as the hwdb bit only: nothing reads
    /// it, and [`Self::line_width_range`] is the part's measured range (the
    /// ST part, which sets it, draws wide lines with the wide-line registers).
    pub wideline_triangle_emu: bool,
    /// `gcFEATURE_BIT_SH_NO_ONECONST_LIMIT`: one instruction may read two
    /// different uniforms (Mesa `etnaviv_screen.c:893-894`). Our compiler
    /// obeys the stricter rule everywhere, which stays valid where it is set.
    pub no_oneconst_limit: bool,
    /// The core reads a float literal encoded in an instruction source (an
    /// f20 immediate, `shaderc::online::vivante::build::Src::imm_f32`) right
    /// in every lane. True on the i.MX8MP row, whose board runs read f20
    /// literals right. False on the STM32MP257F row: a source study
    /// (docs/notes/stm32mp257f-dk-p9.md, "Cause of the DK-only failures")
    /// proposed that about half the threads there read the payload in lane z
    /// with bits 8-10 set (0.5 as 0.9375, 1.0 as 1.875, 8.0 as 15.0), but
    /// docs/notes/stm32mp257f-dk-lane-z.md records that this f20-immediate
    /// cause was refuted on the board; what makes lanes z and w right there
    /// is the GPU's flop-reset job at the ring init. The DK sweeps were run
    /// with this field false. Where it is false the online compiler reads every
    /// float literal from the constant file instead (`select::SelectOptions`);
    /// the integer immediates are not changed by it. Not a hardware database
    /// bit: no row names it.
    pub reads_lane_z_literals: bool,
    /// No fragment-shader `mul` or `mad` writes lane z or w: the online
    /// compiler computes those lanes in x and y of a spare temporary and a
    /// `mov` copies them into place (`shaderc::online::vivante::zw_split`,
    /// [`super::FS_ZW_SPLIT`]). A MEASURED BEHAVIOUR, not a hardware database
    /// bit, and on the STM32MP257F it is there for SPEED: glmark2's terrain
    /// gains much more from it than refract loses (lane-z knob mode 3 against
    /// 4, slices tools/cts/log/2026-12-30-mp2-glmark2-60ad6e9c-lanez-ladder-3
    /// and -4). It came in as a fix for wrong z and w lanes, which the GPU's
    /// flop-reset job at the ring init has made unnecessary
    /// (docs/notes/stm32mp257f-dk-lane-z.md, section 6.14). Vertex shaders
    /// have their own field, [`Self::vs_mul_zw_split`].
    pub fs_mul_zw_split: bool,
    /// No vertex-shader `mul` or `mad` that writes a temporary writes lane z
    /// or w: the same lowering on the vertex program
    /// (`shaderc::online::vivante::vs_split`, [`super::VS_ZW_SPLIT`]); a
    /// write of the position, the point size or a varying stays as it was. A
    /// MEASURED BEHAVIOUR, not a hardware database bit, and on the
    /// STM32MP257F it is there for SPEED: over glmark2's scenes the geometric
    /// mean of the frame-time ratios with and without it is below 1 (terrain
    /// gains, refract loses; lane-z knob mode 11 against 4, slices
    /// tools/cts/log/2026-12-30-mp2-glmark2-08ae0984-vssplit-4 and
    /// -vssplit-11). No case needs it for its values
    /// (docs/notes/stm32mp257f-dk-lane-z.md, section 6.14).
    pub vs_mul_zw_split: bool,
    /// No `dp3` or `dp4` is left in a fragment or a vertex shader: each is
    /// a `mul`/`mad` chain in lane x of the splits' spare temporary and a
    /// `mov` into the lanes it wrote
    /// (`shaderc::online::vivante::dp_split::lower_dp_encoded`, read through
    /// `knobs_lane_z::dp_mul_mad`). No row does it: only the lane-z knob's
    /// mode 12 turns it on. It was the STM32MP257F's fix for wrong dot
    /// products over lanes z and w. With the GPU's flop-reset job at the ring
    /// init no dEQP-GLES2 case is worse without it (slices
    /// tools/cts/log/2026-12-29-mp2-gles2-f521b3ae-splitsoff*), and it makes
    /// terrain and refract slower (mode 11 against 12, slices
    /// tools/cts/log/2026-12-30-mp2-glmark2-60ad6e9c-lanez-ladder-11 and -12;
    /// docs/notes/stm32mp257f-dk-lane-z.md, section 6.14).
    pub dp_mul_mad: bool,
    /// The vertex split ([`Self::vs_mul_zw_split`]) takes the output
    /// registers too: no vertex `mul` or `mad` writes lane z or w of any
    /// register, the position, the point size and the varyings included
    /// (`shaderc::online::vivante::vs_split`, handed no output registers;
    /// read through `knobs_lane_z::vs_out_split`). No row does it: only the
    /// lane-z knob's mode 13 turns it on. It was the STM32MP257F's fix for
    /// gl_test case 182. With the GPU's flop-reset job at the ring init that
    /// case reads right without it (slice
    /// tools/cts/log/2026-12-30-mp2-gltest-b59d5578-splitsoff), and it makes
    /// terrain and refract slower (mode 11 against 13, slices
    /// tools/cts/log/2026-12-30-mp2-glmark2-60ad6e9c-lanez-ladder-11 and -13;
    /// docs/notes/stm32mp257f-dk-lane-z.md, section 6.14).
    pub vs_out_zw_split: bool,

    /* The bits below are in the rows and Mesa maps none of them (no
     * ETNA_FEATURE in etna_hwdb.c); nothing here reads them. They are kept
     * so a difference between the parts' conformance results has a list to
     * be checked against (pre-study section 3). */
    /// `gcFEATURE_BIT_SH_NO_INDEX_CONST_ON_A0`: by its name, constants
    /// cannot be read through the address register.
    pub no_index_const_on_a0: bool,
    /// `gcFEATURE_BIT_SH_MOVAI_MOVAR_UNUSED_COMPONENTS_WRITE_DIRTY_DATA_FIX`:
    /// by its name, a partial-component address register write leaves the
    /// other components alone. Set on the i.MX8MP, absent on the ST part.
    pub movai_movar_dirty_data_fix: bool,
    /// `gcFEATURE_BIT_SH_TEXLD_U_FIX`.
    pub texld_u_fix: bool,
    /// `gcFEATURE_BIT_TX_BORDER_CLAMP_FIX`.
    pub tx_border_clamp_fix: bool,
    /// `gcFEATURE_BIT_REG_Evis`.
    pub evis: bool,
    /// `gcFEATURE_BIT_FE_DRAW_DIRECT`.
    pub fe_draw_direct: bool,
    /// `gcFEATURE_BIT_MULTIVIEW_RENDER`.
    pub multiview_render: bool,
    /// `gcFEATURE_BIT_PE_ADVANCE_BLEND_PART0`.
    pub pe_advance_blend_part0: bool,
    /// `gcFEATURE_BIT_TX_UNNORMALIZED_COORD`.
    pub tx_unnormalized_coord: bool,

    /// `GL_ALIASED_LINE_WIDTH_RANGE`, min and max.
    pub line_width_range: [f32; 2],
}

/// The i.MX8MP's GC7000UL: NXP `gc7000ULN_v123` (:18839), the ids :18841-18845.
pub const GC7000UL_IMX8MP: ChipProfile = ChipProfile {
    name: c"Vivante GC7000UL (i.MX8MP)",
    renderer: b"Vivante GC7000UL (YakoGL)\0",
    model: 0x7000,                    // :18841
    revision: 0x6204,                 // :18842
    product: 0x70003,                 // :18843
    eco: 0,                           // :18844
    customer: 0x11,                   // :18845
    instructions: 512,                // :18852
    temp_registers: 64,               // :18849
    constants: 320,                   // :18853
    varyings: 16,                     // :18876
    streams: 16,                      // :18875
    pixel_pipes: 1,                   // :18866
    shader_cores: 2,                  // :18851
    threads: 512,                     // :18850
    non_power_of_two: true,           // :19036
    wideline_triangle_emu: false,     // :19297
    no_oneconst_limit: false,         // :19246
    reads_lane_z_literals: true,      // measured: the board's runs read f20 literals right
    fs_mul_zw_split: false,           // measured: the board's runs read mul/mad z and w right
    vs_mul_zw_split: false,           // measured: the board's runs read mul/mad z and w right
    dp_mul_mad: false,                // measured: the board's runs read dp3/dp4 right
    vs_out_zw_split: false,           // measured: the board's runs read varyings' z and w right
    no_index_const_on_a0: false,      // :19245
    movai_movar_dirty_data_fix: true, // :19645
    texld_u_fix: false,               // :19272
    tx_border_clamp_fix: false,       // :19291
    evis: false,                      // :19173
    fe_draw_direct: false,            // :19315
    multiview_render: false,          // :19314
    pe_advance_blend_part0: false,    // :19275
    tx_unnormalized_coord: false,     // :19317
    /* what the GL core reports (src/gl/state.rs GL_ALIASED_LINE_WIDTH_RANGE):
     * the wide-line registers are programmed (backend.rs GC_PA_CONFIG_WIDE_LINE) */
    line_width_range: [1.0, 16.0],
};

/// The STM32MP257F's GPU: ST `GCNANOULTRA31_VIP2` (:4720), the ids
/// :4722-4726; ST's own GL stack on the board names it "Vivante
/// GCNANOULTRA31_VIP2".
pub const GCNANOULTRA31_VIP2_ST: ChipProfile = ChipProfile {
    name: c"Vivante GCNANOULTRA31_VIP2 (STM32MP257F)",
    renderer: b"Vivante GCNANOULTRA31_VIP2 (YakoGL)\0",
    model: 0x8000,                     // :4722
    revision: 0x6205,                  // :4723
    product: 0x80003,                  // :4724
    eco: 0,                            // :4725
    customer: 0x15,                    // :4726, not read on the board (#1281)
    instructions: 512,                 // :4733
    temp_registers: 64,                // :4730
    constants: 320,                    // :4734
    varyings: 16,                      // :4757
    streams: 16,                       // :4756
    pixel_pipes: 1,                    // :4747
    shader_cores: 2,                   // :4732
    threads: 512,                      // :4731
    non_power_of_two: true,            // :4921
    wideline_triangle_emu: true,       // :5182
    no_oneconst_limit: true,           // :5131
    reads_lane_z_literals: false,      // measured: DK sweeps 2026-12-22-mp2-gles2-f2538b20 (stm32mp257f-dk-lane-z.md)
    fs_mul_zw_split: true,             // measured, for speed: lane-z mode 3 against 4 (stm32mp257f-dk-lane-z.md 6.14)
    vs_mul_zw_split: true,             // measured, for speed: lane-z mode 4 against 11 (stm32mp257f-dk-lane-z.md 6.14)
    dp_mul_mad: false,                 // measured: slower, lane-z mode 11 against 12 (stm32mp257f-dk-lane-z.md 6.14)
    vs_out_zw_split: false,            // measured: slower, lane-z mode 11 against 13 (stm32mp257f-dk-lane-z.md 6.14)
    no_index_const_on_a0: true,        // :5130
    movai_movar_dirty_data_fix: false, // :5553
    texld_u_fix: true,                 // :5157
    tx_border_clamp_fix: true,         // :5176
    evis: true,                        // :5058
    fe_draw_direct: true,              // :5200
    multiview_render: true,            // :5199
    pe_advance_blend_part0: true,      // :5160
    tx_unnormalized_coord: true,       // :5202
    /* measured, not Mesa's [1, 1] for an emulating core: the wide-line
     * registers draw every width 1..16 at the requested width on this part
     * (Q11, record 20261125-1540-q11-be8802a9), so wideline_triangle_emu
     * above is kept only as the hwdb bit */
    line_width_range: [1.0, 16.0],
};

/// The i.MX 8M Nano's GC7000UL: NXP `gc7000ULN_v122` (:17945), the ids
/// :17947-17951, which are the ids read from the GPU's registers on the 8M
/// Nano EVK (docs/notes/pre-study-imx8mn-evk.md section 1.2: ChipID 0x7000,
/// ChipRevision 0x6203, ProductID 0x70003, EcoID 0, CustomerID 0x4). Every
/// hwdb value below equals the i.MX8MP's row; the six measured fields were
/// measured on the imx8mn (tools/cts/log/2026-12-27-imx8mn-gles2-6a32cc26)
/// and equal the i.MX8MP's (docs/notes/imx8mn-gc-differences.md, section
/// 4.1). Every field is written out; the
/// closing `..GC7000UL_IMX8MP` gives a measured field added to
/// [`ChipProfile`] later the i.MX8MP's value until it is measured on the
/// imx8mn, which is this part's rule for every measured field.
#[allow(clippy::needless_update)] // the base is for a field added later (above)
pub const GC7000UL_IMX8MN: ChipProfile = ChipProfile {
    name: c"Vivante GC7000UL (i.MX8MN)",
    renderer: b"Vivante GC7000UL (YakoGL)\0",
    model: 0x7000,                    // :17947, board: ChipID 0x020
    revision: 0x6203,                 // :17948, board: ChipRevision 0x024
    product: 0x70003,                 // :17949, board: ProductID 0x0a8
    eco: 0,                           // :17950, board: EcoID 0x0e8
    customer: 0x4,                    // :17951, board: CustomerID 0x030
    instructions: 512,                // :17958
    temp_registers: 64,               // :17955
    constants: 320,                   // :17959
    varyings: 16,                     // :17982
    streams: 16,                      // :17981; board: 8; 16 drew right: 2027-01-01-imx8mn-gltest-fa7426f5-streams16
    pixel_pipes: 1,                   // :17972
    shader_cores: 2,                  // :17957
    threads: 512,                     // :17956
    non_power_of_two: true,           // :18142
    wideline_triangle_emu: false,     // :18403
    no_oneconst_limit: false,         // :18352
    reads_lane_z_literals: true,      // measured on the imx8mn: f20 literals read right
    fs_mul_zw_split: false,           // measured on the imx8mn: fragment mul/mad z and w read right
    vs_mul_zw_split: false,           // measured on the imx8mn: vertex mul/mad z and w read right
    dp_mul_mad: false,                // measured on the imx8mn: dp3/dp4 read right
    vs_out_zw_split: false,           // measured on the imx8mn: vertex outputs' z and w read right
    no_index_const_on_a0: false,      // :18351
    movai_movar_dirty_data_fix: true, // :18751
    texld_u_fix: false,               // :18378
    tx_border_clamp_fix: false,       // :18397
    evis: false,                      // :18279
    fe_draw_direct: false,            // :18421
    multiview_render: false,          // :18420
    pe_advance_blend_part0: false,    // :18381
    tx_unnormalized_coord: false,     // :18423
    /* measured on the imx8mn: the wide cases pass
     * (tools/cts/log/2026-12-27-imx8mn-gles2-6a32cc26); wideline_triangle_emu
     * is 0, :18403, so the wide-line registers are what the back end programs */
    line_width_range: [1.0, 16.0],
    ..GC7000UL_IMX8MP
};

/// Every part this backend knows.
pub const PROFILES: [&ChipProfile; 3] = [&GC7000UL_IMX8MP, &GCNANOULTRA31_VIP2_ST, &GC7000UL_IMX8MN];

/* One part per build: the part features exclude each other, as src/core/lib.rs
 * refuses two GPUs. */
#[cfg(all(feature = "vivante-st", feature = "vivante-imx8mn"))]
compile_error!(
    "select at most one Vivante part feature: \"vivante-st\" (STM32MP257F) or \"vivante-imx8mn\" (i.MX 8M Nano); \
     neither is the i.MX8MP"
);

/// The part the backend is built for: the i.MX8MP's GC7000UL by default.
#[cfg(not(any(feature = "vivante-st", feature = "vivante-imx8mn")))]
pub const ACTIVE: &ChipProfile = &GC7000UL_IMX8MP;
/// The part the backend is built for: the STM32MP257F's GPU (`vivante-st`).
#[cfg(feature = "vivante-st")]
pub const ACTIVE: &ChipProfile = &GCNANOULTRA31_VIP2_ST;
/// The part the backend is built for: the i.MX 8M Nano's GC7000UL
/// (`vivante-imx8mn`).
#[cfg(all(feature = "vivante-imx8mn", not(feature = "vivante-st")))]
pub const ACTIVE: &ChipProfile = &GC7000UL_IMX8MN;

/// The profile of the part with these ids (`CHIP_MODEL`, `CHIP_REV`,
/// `CHIP_PRODUCT_ID`), or `None` for a part this backend does not know.
pub fn lookup(model: u32, revision: u32, product: u32) -> Option<&'static ChipProfile> {
    PROFILES.into_iter().find(|p| p.model == model && p.revision == revision && p.product == product)
}
