// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob: where the online compiler puts a literal, which of the
//! lane-z lowerings it applies and, in some modes, which extra state the
//! STM32MP257F-DK's frames write, so that one image can run each arm of a
//! board A/B and each step can be measured again. It was built to test an f20
//! float literal read wrong in lane z (plan #426). The board refuted that
//! cause: the fault was per boot, and the GPU's flop-reset job at the ring
//! init is what makes lanes z and w right
//! (docs/notes/stm32mp257f-dk-lane-z.md, sections 2 and 6.14).
//!
//! The built part's profile says where a float literal goes
//! ([`super::profile::ChipProfile::reads_lane_z_literals`], through
//! [`super::READS_LANE_Z_LITERALS`]): true on the i.MX8MP's
//! GC7000UL (an f20 immediate in the instruction, `build::Src::imm_f32`),
//! false on the STM32MP257F (the constant file). The knob overrides it, for
//! the shaders compiled after it is set:
//!
//! - [`LANE_Z_LITERALS_PROFILE`] (0, the default): the profile's placement,
//!   the profile's fragment `mul`/`mad` split
//!   ([`super::profile::ChipProfile::fs_mul_zw_split`], through
//!   [`super::FS_ZW_SPLIT`]: on the ST row only, see mode 4) and the
//!   profile's vertex split
//!   ([`super::profile::ChipProfile::vs_mul_zw_split`], through
//!   [`super::VS_ZW_SPLIT`]: on the ST row only, see mode 11). The
//!   profile's dot-product lowering
//!   ([`super::profile::ChipProfile::dp_mul_mad`], see mode 12) and vertex
//!   output split ([`super::profile::ChipProfile::vs_out_zw_split`], see
//!   mode 13) are off on every row. So on the ST row mode 0 is mode 11 with
//!   mode 2's literal placement: the integer literals of the wide-mask
//!   sites stay s20 immediates. The two splits are there for speed, not for
//!   the values (docs/notes/stm32mp257f-dk-lane-z.md, section 6.14);
//! - [`LANE_Z_LITERALS_IMMEDIATE`] (1): every float literal an f20
//!   immediate, as on the i.MX8MP, and no split on any row;
//! - [`LANE_Z_LITERALS_CONSTANT_FILE`] (2): every float literal in the
//!   constant file, as on the ST row, and no split on any row (the ST row's
//!   compile before the split became its default). No dEQP-GLES2 case
//!   was worse under it on the DK with the ring-init flop reset on (slices
//!   tools/cts/log/2026-12-29-mp2-gles2-f521b3ae-splitsoff*);
//! - [`LANE_Z_LITERALS_CONSTANT_FILE_INT`] (3): mode 2, and the integer
//!   literals of the wide-mask sites too (plan #375's lane-z-int-knob): a
//!   `ConstI32` / `ConstBool` operand (`Sel::int_literal_src`) and the s20
//!   constants of the `B2i`, `I2b` and `Ineg` lowerings
//!   (`shaderc::online::vivante::builtins::int_literal_of`) are read from the constant file
//!   instead of an s20 immediate. No profile does this; it exists so that a
//!   board run can A/B the integer immediates (s20, u20 after
//!   `legal_copy`). The lane-z note finds that they are not a cause (section
//!   6.4). The all-ones "true" of a `cmp` (`builtins::compare`, `-1:s20`)
//!   stays an immediate: the refuted f20 reading set bits 8-10, which
//!   all-ones has set already. Pinned in tests/vivante_st_int_literals.rs.
//! - [`LANE_Z_FS_ZW_SPLIT`] (4): mode 3, and no fragment-shader `mul` or
//!   `mad` writes lane z or w (plan #443's lanez-zw-split). The host studies
//!   of the DK-only dEQP-GLES2 Fails name that one predicate for the
//!   fragment_ops.interaction.basic_shader cases, the colour-texture class
//!   (the `* u_colorScale` of dEQP's TextureRenderer) and most of the
//!   shader arithmetic, and no literal placement touches it. Under mode 4
//!   such an instruction computes its z and w lanes in x and y of a spare
//!   register and a `mov` copies them into place
//!   (`shaderc::online::vivante::zw_split`, after allocation, on the
//!   encoded fragment program; one more temporary when a shader has such
//!   an instruction). Vertex shaders compile as under mode 3 (unsplit, on
//!   the ST row too, so an A/B against mode 11 stays possible). The board
//!   session dk-arith-mode3 (plan #443) found that the split removes the
//!   DK's fragment arithmetic, colour-texture and interaction Fails, so the
//!   ST row's profile now splits by default (mode 0); mode 4 still forces
//!   it on any row, with mode 3's literal placement. The driver's
//!   internal shaders and the precompiled table are not compiled online,
//!   so the mode does not reach them. Pinned in
//!   tests/vivante_lane_z_zw_split.rs.
//! - [`LANE_Z_VS_ZW_SPLIT`] (11, debug name `vs-zw-split`): mode 4, and no
//!   vertex-shader `mul` or `mad` that writes a temporary writes lane z or
//!   w either (plan #443's vs-split, for residual-study's vertex-stage
//!   Fails: refract, side_effects, faceforward, the dynamic-loop `_vertex`
//!   cases). The same rewrite as mode 4's on the encoded vertex program
//!   (`shaderc::online::vivante::vs_split`); a write of the position, the
//!   point size or a varying stays as it was. One more temporary when a
//!   vertex shader has such an instruction. The plan named it mode 8, which
//!   plan #548 had taken (and mode 10 is fs-dp-split). The board session
//!   dk-residual-1011 (plan #443) ran it against mode 4 on the DK: it
//!   removed the vertex-stage residual Fails and broke nothing, so the ST
//!   row's profile now splits vertex shaders by default too (mode 0); mode
//!   11 still forces it on any row, with mode 4's literal placement. Pinned
//!   in tests/vivante_lane_z_vs_split.rs (the knob) and
//!   tests/vivante_st_vs_split_default.rs (the ST default).
//! - [`LANE_Z_DUAL16_SH_CONFIG`] (5): the shaders compile as under mode 0,
//!   and on the ST row (`profile::GCNANOULTRA31_VIP2_ST`, GC8000 customer
//!   0x15) the draw state sets the dual16 bits: `SH_CONFIG` = RTNE_ROUNDING
//!   | DUAL16 (0x6, where every profile writes 0x2) at the context init and
//!   at both stages' code pointers, and `PS_INPUT_COUNT` bit 16 (plan #443's
//!   dual16-study, hypothesis H2: the row lists
//!   `gcFEATURE_BIT_SH_DUAL16_SAMPLEMASK_ZW`, and a fragment program run in
//!   dual16 might take lanes z/w differently). The bit names are Mesa
//!   etnaviv's (`VIVS_SH_CONFIG_DUAL16`, `VIVS_PS_INPUT_COUNT_DUAL16`,
//!   state_3d.xml.h); Mesa never sets either, so nothing documents what the
//!   core does with them: a diagnostic A/B mode, under which every gl_test
//!   case run on the DK failed, with GPU resets (slice
//!   tools/cts/log/2026-12-23-mp2-gltest-820b658f-lanezab).
//!   The mode is read when the state is written (the draw and the frame's
//!   context init), not when a shader compiles. Every other row, the
//!   i.MX8MP's GC7000UL included, writes the words of mode 0. Pinned in
//!   tests/vivante_dual16_knob.rs.
//! - [`LANE_Z_PS_MSAA_CONFIG_INIT`] (6): the shaders compile as under mode
//!   0, and the frame's context init writes one more state word before its
//!   `PS_MSAA_CONFIG` = 0xffff6fff: Mesa's context-init `PS_MSAA_CONFIG` =
//!   0x6706f67f (etnaviv_context.c, `etna_reset_gpu_state`, written when
//!   `MSAA_FRAGMENT_OPERATION` is set, as it is on both the ST and the NXP
//!   row). Its write masks are clear, so it writes the sample mask (0xf),
//!   the sample-mask enable (0) and the sample-coverage fields (invert 0,
//!   value 16, coverage 0), which yakogl's word leaves at their power-on
//!   values. Plan #443's dual16-study, hypothesis H1 (its arm A1): those
//!   fields are the one sample-mask state yakogl leaves unwritten where
//!   Mesa writes it, and the DK's lane-z excess is a 4-bit pattern that
//!   changes per power-on. Every row writes the word under this mode (Mesa
//!   writes it on both), so the i.MX8MP / X2 run can be a control. A
//!   diagnostic A/B mode; on the DK its gl_test arm read exactly as mode 0's
//!   (slice tools/cts/log/2026-12-23-mp2-gltest-820b658f-lanezab). The mode
//!   is read when the context init is written (the frame's open), not when
//!   a shader compiles. Pinned in tests/vivante_dual16_h1_knob.rs.
//! - [`LANE_Z_FLOP_RESET`] (7): the shaders compile as under mode 0, and on
//!   the ST row (`profile::GCNANOULTRA31_VIP2_ST`) every frame's stream
//!   opens with galcore's PPU flop-reset job ([`super::flop_reset`], its
//!   three buffers in the frame arena) before the context init, which puts
//!   `GL_API_MODE` back to OPENGL (plan #548's flop-reset-knob; issue
//!   #29705, docs/notes/stm32mp257f-dk-lane-z.md sections 5 and 6.1: galcore
//!   and Linux etnaviv run the job at every power-on of this part, yakogl
//!   never did). The reset is expected to stick until the GPU powers off,
//!   so an A/B runs mode 7 after every other arm. Every other row, the
//!   i.MX8MP's GC7000UL included, writes the words of mode 0. A diagnostic
//!   A/B mode. The flop reset it applies was confirmed on the DK, and the
//!   ring init now runs the same job by default
//!   (docs/notes/stm32mp257f-dk-lane-z.md, section 6.14). The mode is read
//!   when a frame opens, not when a shader compiles. Pinned in
//!   tests/vivante_flop_reset_knob.rs.
//! - [`LANE_Z_VS_8B8_INIT`] (8) and [`LANE_Z_USC_CONTROL_INIT`] (9): the
//!   shaders compile as under mode 0, and on the ST row
//!   (`profile::GCNANOULTRA31_VIP2_ST`) the frame's context init writes one
//!   more state word right after `SH_CONFIG`: mode 8 `VS_HALTI5_UNK008B8`
//!   (0x08B8) = 0x330, mode 9 `GL_USC_CONTROL` (0x3884) = 0x20000 (UNK16 2,
//!   L1 cache ratio 0). ST's galcore context buffer (gcnano-binaries
//!   c981b560, gc_hal_kernel_context.c:2013-2023 and :1909-1926) writes both;
//!   Mesa and yakogl never do (plan #548's knob-modes-89; issue #29705
//!   candidates 3 and 4, docs/notes/stm32mp257f-dk-lane-z.md section 6.1).
//!   0x330 is the vendor's value for the DK: galcore sets bits 8 and 9
//!   always, and bits 4 and 5 unless small batch is in use, which needs the
//!   feature bit SMALLBATCH; both database rows of the DK's GPU have it 0.
//!   Every other row writes the words of mode 0. Diagnostic A/B modes. The
//!   GPU keeps both registers and mode 0 writes neither, so a mode 0 arm
//!   after mode 8 or 9 is not a clean baseline. The board slice
//!   tools/cts/log/2026-12-30-mp2-gltest-b59d5578-splitsoff ran both modes,
//!   mode 8 with its former value 0x300. The slice
//!   tools/cts/log/2027-01-01-mp2-gltest-b4363be9-vsfs-ab ran 0x330: no
//!   effect of mode 8 was seen, and mode 9 changed the time of long programs
//!   a lot. Mode 9 was measured there only on top of mode 8's word. Read when
//!   the context init is written. Pinned in tests/vivante_usc_vs_knob.rs.
//! - [`LANE_Z_FS_DP_SPLIT`] (10, debug name `fs-dp-split`): mode 4, and no
//!   fragment-shader dot product (`dp2`, `dp3`, `dp4`: GLSL `dot`,
//!   `length`, `distance`, `normalize`, `vec4 * mat4`) writes lane z or w
//!   either (plan #443's dp-split, for residual-study's R1: the DK Fails
//!   where a dot product writes those lanes, which the `mul`/`mad` split
//!   does not reach). Such a dot product writes its value to `T.x` of mode
//!   4's spare register and a `mov` copies it into every lane it wrote
//!   (`shaderc::online::vivante::dp_split`, after mode 4's split). The
//!   plan named it mode 7, which plan #548 had taken. No profile does
//!   this; a diagnostic A/B mode, which on the DK added a failure of gl_test
//!   case 47 and did not repair case 182 (slice
//!   tools/cts/log/2026-12-23-mp2-gltest-820b658f-lanezab). Pinned in
//!   tests/vivante_lane_z_dp_split.rs.
//! - [`LANE_Z_DP_MUL_MAD`] (12, debug name `dp-mul-mad`): mode 11, and no
//!   `dp3` or `dp4` is left in a fragment or a vertex shader: each becomes
//!   a `mul` and `mad` chain in `T.x` of the split's spare register, one
//!   source lane per line from the highest down, and a `mov` of `T.x` into
//!   every lane the dot product wrote (plan #443's r1-h1-knob, r1-study's
//!   H1: a `dp3`/`dp4` multiplies the z and w lanes of its sources in the
//!   ALU's own lanes z and w whatever lanes it writes, so moving its
//!   destination, mode 10, cannot help; Mesa etnaviv emits no dot product
//!   for the R1 shaders, it folds the constant ones and computes `vec4 *
//!   mat4` as a `mul`/`mad` chain, highest component first). A `dp2` stays
//!   as it is (lanes x and y only).
//!   `shaderc::online::vivante::dp_split::lower_dp_encoded`, after the
//!   `mul`/`mad` splits; one more temporary when a shader has one. The
//!   board session dk-mode12-session (plan #443) ran it against mode 0 on
//!   the DK: every residual arithmetic case passed under it at both boot
//!   levels, and the ST row's profile lowered its dot products
//!   by default until the ring-init flop reset made that unnecessary and a
//!   glmark2 A/B showed that it costs time
//!   (docs/notes/stm32mp257f-dk-lane-z.md, section 6.14); mode 12 forces it
//!   on any row, with mode 4's literal placement. Modes 11 and 13 do not
//!   lower (an A/B against 12). Pinned in
//!   tests/vivante_lane_z_r1_lowering.rs (the knob) and
//!   tests/vivante_st_r1_default.rs (the ST default keeps its dot
//!   products).
//! - [`LANE_Z_VS_OUT_SPLIT`] (13, debug name `vs-out-split`): mode 11, and
//!   the vertex split treats the shader's output registers (the position,
//!   the point size, the varyings) like temporaries, so no vertex `mul` or
//!   `mad` writes lane z or w of any register
//!   (`shaderc::online::vivante::vs_split`, called with no output
//!   registers). Plan #443's vs-out-split, for vs-fsat-study's finding: the
//!   wrong vertex values of the DK's gl_test case 182, which change from boot
//!   to boot, come from vertex `mul`/`mad` writes to lanes z/w of an output
//!   register, which mode 11 (and the ST default) leaves as they were. The
//!   rewrite keeps every value: the lanes are computed in `T.xy` and a `mov`
//!   copies them into the output's z and w. The board session
//!   dk-mode13-session (plan #443, slices
//!   tools/cts/log/2026-12-24-mp2-gltest-d19a6da4-mode13 and
//!   2026-12-24-mp2-gles2-d19a6da4-mode13) ran it on the DK: case 182's
//!   vertex saturate read right on every boot, and the
//!   sequence.side_effects vec4 vertex cases passed on high-level boots,
//!   and the ST row's profile split the outputs by default until the
//!   ring-init flop reset made that unnecessary and a glmark2 A/B showed
//!   that it costs time (docs/notes/stm32mp257f-dk-lane-z.md, section
//!   6.14); mode 13 forces it on any row, with mode 4's literal placement
//!   and no lowering. Modes 11 and 12 leave the outputs as they were (an
//!   A/B against 13). Pinned in
//!   tests/vivante_lane_z_vs_out_split.rs (the knob) and
//!   tests/vivante_st_vs_out_split_default.rs (the ST default leaves them).
//!
//! Any other value reads as 0. Modes 0-2 move only the float literals; the
//! integer immediates are left as they are. Modes 1-3 leave every `mul` and
//! `mad` where it was on every row; mode 0 and modes 5-9 compile as the
//! profile does (the fragment split and the split of the vertex temporaries,
//! on the ST row only); modes 4 and 10 leave every vertex shader
//! unsplit on every row; modes 11-13 split both stages on every row (mode
//! 13 the vertex outputs too, and modes 11 and 12 leave the outputs on
//! every row); only mode 12 lowers the dot products, and every other mode
//! leaves them on every row. Modes 0-4 and 10-13 write the draw state as it
//! was before the knob, every mode but 6 writes the context init as it was before it, and
//! every mode but 7 opens a frame with the context init.
//!
//! The knob's name and how a board session selects it: the C setter
//! `gc_debug_set_lane_z_literals(mode)` (returns the previous mode) exists
//! only in a library built with the crate's `test-knobs` feature
//! (CONFIG_YAKOGL_TEST_KNOBS in a Zephyr image, YAKOGL_TEST_KNOBS in a CMake
//! build). gl_test's Vivante arm (driver/tools/pvrlab/gl_test.c,
//! `lane_z_arms`) runs the selected cases once under each of its arms (0,
//! 5, 6, 0, 7, 0: mode 7 after every other arm, and a last 0 that shows
//! whether the flop reset stuck); the
//! DK image asks for it with CONFIG_GL_TEST_MP2_LANE_Z_AB=y beside
//! CONFIG_GL_TEST_MP2_CASES (for example "189" or "47,182,189"), and each
//! case prints its usual verdict line after a "gl_test: lane-z arm N <name>"
//! line. A shader is compiled under the mode that stands when it compiles;
//! the compile cache keeps one record per mode
//! (`shaderc::online::backend`'s switches) and the precompiled table stands
//! aside while the knob is not 0.
//!
//! Without `test-knobs` nothing sets the knob outside the host tests, and
//! [`f20_literals`], [`fs_zw_split`], [`vs_zw_split`], [`vs_out_split`] and
//! [`dp_mul_mad`] are the profile's
//! constants: the library's output is the profile's. In the `host-test`
//! build the mode is per thread ([`set_mode`]), so a test that sets it moves no other test's
//! compile. The setter is pinned in tests/vivante_lane_z_knob.rs, a compile
//! under each mode in tests/vivante_st_profile.rs.

/// The profile's placement ([`super::READS_LANE_Z_LITERALS`]).
pub const LANE_Z_LITERALS_PROFILE: i32 = 0;
/// Every float literal an f20 immediate (`build::Src::imm_f32`).
pub const LANE_Z_LITERALS_IMMEDIATE: i32 = 1;
/// Every float literal in the constant file.
pub const LANE_Z_LITERALS_CONSTANT_FILE: i32 = 2;
/// Every float literal and the wide-mask integer literals in the constant
/// file. Never a profile's placement: a test mode only.
pub const LANE_Z_LITERALS_CONSTANT_FILE_INT: i32 = 3;
/// [`LANE_Z_LITERALS_CONSTANT_FILE_INT`], and no fragment-shader `mul` or
/// `mad` writes lane z or w on any row. The ST row's default compile has the
/// split too, with its own literal placement (mode 2's); a test mode.
pub const LANE_Z_FS_ZW_SPLIT: i32 = 4;
/// [`LANE_Z_FS_ZW_SPLIT`], and no vertex-shader `mul` or `mad` that writes a
/// temporary writes lane z or w either (`vs-zw-split`), on any row. The ST
/// row's default compile has both splits too, with its own literal placement
/// (mode 2's); a test mode.
pub const LANE_Z_VS_ZW_SPLIT: i32 = 11;
/// The compile of [`LANE_Z_LITERALS_PROFILE`], and on the ST row the dual16
/// bits of `SH_CONFIG` and `PS_INPUT_COUNT` (dual16-study H2). Never a
/// profile's state: a test mode only.
pub const LANE_Z_DUAL16_SH_CONFIG: i32 = 5;
/// The compile of [`LANE_Z_LITERALS_PROFILE`], and Mesa's context-init
/// `PS_MSAA_CONFIG` word written before yakogl's (dual16-study H1), on
/// every row. Never a profile's state: a test mode only.
pub const LANE_Z_PS_MSAA_CONFIG_INIT: i32 = 6;
/// The compile of [`LANE_Z_LITERALS_PROFILE`], and on the ST row the PPU
/// flop-reset job at the open of every frame, before the context init.
/// Never a profile's state: a test mode only.
pub const LANE_Z_FLOP_RESET: i32 = 7;
/// The compile of [`LANE_Z_LITERALS_PROFILE`], and on the ST row
/// `VS_HALTI5_UNK008B8` = 0x330 in the context init. A test mode only.
pub const LANE_Z_VS_8B8_INIT: i32 = 8;
/// The compile of [`LANE_Z_LITERALS_PROFILE`], and on the ST row
/// `GL_USC_CONTROL` = 0x20000 in the context init. A test mode only.
pub const LANE_Z_USC_CONTROL_INIT: i32 = 9;
/// [`LANE_Z_FS_ZW_SPLIT`], and no fragment-shader dot product writes lane z
/// or w either (`fs-dp-split`). Never a profile's compile: a test mode only.
pub const LANE_Z_FS_DP_SPLIT: i32 = 10;
/// [`LANE_Z_VS_ZW_SPLIT`], and every fragment- and vertex-shader `dp3` and
/// `dp4` computed as a `mul`/`mad` chain in lane x (`dp-mul-mad`,
/// r1-study's H1), on any row. No profile's default compile; a test mode.
pub const LANE_Z_DP_MUL_MAD: i32 = 12;
/// [`LANE_Z_VS_ZW_SPLIT`], and the vertex split takes the output registers
/// too: no vertex `mul` or `mad` writes lane z or w of any register
/// (`vs-out-split`, vs-fsat-study), on any row. No profile's default
/// compile; a test mode.
pub const LANE_Z_VS_OUT_SPLIT: i32 = 13;

/// The extra context-init state word `part` writes under `mode` right after
/// `SH_CONFIG`: `Some((register, value))` only for modes 8 and 9 on the ST
/// row (its model, revision, product and customer), `None` otherwise.
pub const fn st_init_word_for(part: &super::profile::ChipProfile, mode: i32) -> Option<(u32, u32)> {
    let st = &super::profile::GCNANOULTRA31_VIP2_ST;
    if !(part.model == st.model
        && part.revision == st.revision
        && part.product == st.product
        && part.customer == st.customer)
    {
        return None;
    }
    match mode {
        LANE_Z_VS_8B8_INIT => Some((0x0000_08B8, 0x0000_0330)),
        LANE_Z_USC_CONTROL_INIT => Some((0x0000_3884, 0x0002_0000)),
        _ => None,
    }
}

/// [`st_init_word_for`] for the built part under the knob as it stands: what
/// `vivante::backend`'s `emit_context_init` asks.
pub fn st_init_word() -> Option<(u32, u32)> {
    st_init_word_for(super::profile::ACTIVE, mode())
}

/// Whether the context init writes Mesa's `PS_MSAA_CONFIG` word before
/// yakogl's under `mode`: true only for [`LANE_Z_PS_MSAA_CONFIG_INIT`], on
/// every row.
pub const fn ps_msaa_config_init_for(mode: i32) -> bool {
    mode == LANE_Z_PS_MSAA_CONFIG_INIT
}

/// Whether the context init written now writes Mesa's `PS_MSAA_CONFIG`
/// word first: the knob as it stands. What `vivante::backend`'s
/// `emit_context_init` asks.
pub fn ps_msaa_config_init() -> bool {
    ps_msaa_config_init_for(mode())
}

/// Whether a float literal may be an f20 immediate under `mode`: the
/// profile's answer for [`LANE_Z_LITERALS_PROFILE`] and any unknown value.
pub const fn f20_literals_for(mode: i32) -> bool {
    match mode {
        LANE_Z_LITERALS_IMMEDIATE => true,
        LANE_Z_LITERALS_CONSTANT_FILE | LANE_Z_LITERALS_CONSTANT_FILE_INT | LANE_Z_FS_ZW_SPLIT => false,
        LANE_Z_FS_DP_SPLIT => false,
        _ => super::READS_LANE_Z_LITERALS,
    }
}

/// Whether an integer literal at a wide-mask site may be an s20 immediate
/// under `mode`: false only for [`LANE_Z_LITERALS_CONSTANT_FILE_INT`] and
/// [`LANE_Z_FS_ZW_SPLIT`]; every profile and every other mode keeps the
/// immediates.
pub const fn s20_literals_for(mode: i32) -> bool {
    !matches!(mode, LANE_Z_LITERALS_CONSTANT_FILE_INT | LANE_Z_FS_ZW_SPLIT) && mode != LANE_Z_FS_DP_SPLIT
}

/// Whether a fragment shader's `mul`s and `mad`s are kept out of lanes z
/// and w under `mode`: true for [`LANE_Z_FS_ZW_SPLIT`], false for the
/// literal arms 1-3 (an A/B against the split), and the profile's answer
/// ([`super::FS_ZW_SPLIT`], true on the ST row only) for
/// [`LANE_Z_LITERALS_PROFILE`] and every other value.
pub const fn fs_zw_split_for(mode: i32) -> bool {
    match mode {
        LANE_Z_VS_ZW_SPLIT | LANE_Z_DP_MUL_MAD | LANE_Z_VS_OUT_SPLIT => true,
        LANE_Z_FS_ZW_SPLIT => true,
        LANE_Z_FS_DP_SPLIT => true,
        LANE_Z_LITERALS_IMMEDIATE | LANE_Z_LITERALS_CONSTANT_FILE | LANE_Z_LITERALS_CONSTANT_FILE_INT => false,
        _ => super::FS_ZW_SPLIT,
    }
}

/// Whether a fragment shader's dot products are kept out of lanes z and w
/// under `mode`: true only for [`LANE_Z_FS_DP_SPLIT`]; no profile does it.
pub const fn fs_dp_split_for(mode: i32) -> bool {
    mode == LANE_Z_FS_DP_SPLIT
}

/// Whether a fragment shader compiled now keeps its dot products out of
/// lanes z and w: what codegen asks, after the `mul`/`mad` split.
pub fn fs_dp_split() -> bool {
    fs_dp_split_for(mode())
}

/// Whether every `dp3` and `dp4` of a fragment or a vertex shader becomes a
/// `mul`/`mad` chain in lane x under `mode`: true for [`LANE_Z_DP_MUL_MAD`],
/// false for the literal arms 1-3 and the split modes
/// [`LANE_Z_FS_ZW_SPLIT`], [`LANE_Z_FS_DP_SPLIT`], [`LANE_Z_VS_ZW_SPLIT`]
/// and [`LANE_Z_VS_OUT_SPLIT`] (an A/B against the lowering), and the
/// profile's answer ([`super::profile::ChipProfile::dp_mul_mad`] of
/// [`super::profile::ACTIVE`], false on every row) for
/// [`LANE_Z_LITERALS_PROFILE`] and every other value.
pub const fn dp_mul_mad_for(mode: i32) -> bool {
    match mode {
        LANE_Z_DP_MUL_MAD => true,
        LANE_Z_LITERALS_IMMEDIATE | LANE_Z_LITERALS_CONSTANT_FILE | LANE_Z_LITERALS_CONSTANT_FILE_INT => false,
        LANE_Z_FS_ZW_SPLIT | LANE_Z_FS_DP_SPLIT | LANE_Z_VS_ZW_SPLIT | LANE_Z_VS_OUT_SPLIT => false,
        _ => super::profile::ACTIVE.dp_mul_mad,
    }
}

/// Whether a shader compiled now (either stage) computes its `dp3`s and
/// `dp4`s as `mul`/`mad` chains in lane x: what codegen asks, after the
/// `mul`/`mad` splits.
pub fn dp_mul_mad() -> bool {
    dp_mul_mad_for(mode())
}

/// Whether the draw state of `part` sets the dual16 bits under `mode`: true
/// only for [`LANE_Z_DUAL16_SH_CONFIG`] on the ST row (its model, revision,
/// product and customer); every other mode and every other row writes the
/// words it wrote before the mode existed.
pub const fn dual16_sh_config_for(part: &super::profile::ChipProfile, mode: i32) -> bool {
    let st = &super::profile::GCNANOULTRA31_VIP2_ST;
    mode == LANE_Z_DUAL16_SH_CONFIG
        && part.model == st.model
        && part.revision == st.revision
        && part.product == st.product
        && part.customer == st.customer
}

/// Whether a frame of `part` opens with the PPU flop-reset job under `mode`:
/// true only for [`LANE_Z_FLOP_RESET`] on the ST row (its model, revision,
/// product and customer); every other mode and every other row opens a
/// frame as it did before the mode existed.
pub const fn flop_reset_for(part: &super::profile::ChipProfile, mode: i32) -> bool {
    let st = &super::profile::GCNANOULTRA31_VIP2_ST;
    mode == LANE_Z_FLOP_RESET
        && part.model == st.model
        && part.revision == st.revision
        && part.product == st.product
        && part.customer == st.customer
}

/// Whether the frame opened now starts with the PPU flop-reset job: the
/// built part ([`super::profile::ACTIVE`]) under the knob as it stands. What
/// `vivante::backend`'s `frame_open` asks.
pub fn flop_reset() -> bool {
    flop_reset_for(super::profile::ACTIVE, mode())
}

/// Whether the state written now sets the dual16 bits: the built part
/// ([`super::profile::ACTIVE`]) under the knob as it stands. What
/// `vivante::shader::sh_config` and the fragment stage's `PS_INPUT_COUNT`
/// ask.
pub fn dual16_sh_config() -> bool {
    dual16_sh_config_for(super::profile::ACTIVE, mode())
}

/// Whether a float literal compiled now may be an f20 immediate: what
/// `shaderc::online::select::SelectOptions::now` hands selection.
pub fn f20_literals() -> bool {
    f20_literals_for(literal_mode_for(mode()))
}

/// Whether a wide-mask integer literal compiled now may be an s20
/// immediate: what `SelectOptions::now` hands selection (`s20_literals`).
pub fn s20_literals() -> bool {
    s20_literals_for(literal_mode_for(mode()))
}

/// Whether a fragment shader compiled now keeps its `mul`s and `mad`s out
/// of lanes z and w: what `SelectOptions::now` hands codegen
/// (`fs_zw_split`), which splits after allocation.
pub fn fs_zw_split() -> bool {
    fs_zw_split_for(mode())
}

/// The mode whose literal placement `mode` compiles with: mode 4
/// ([`LANE_Z_FS_ZW_SPLIT`]) for [`LANE_Z_VS_ZW_SPLIT`],
/// [`LANE_Z_DP_MUL_MAD`] and [`LANE_Z_VS_OUT_SPLIT`], `mode` itself for
/// every other value. [`f20_literals`] and [`s20_literals`] ask
/// [`f20_literals_for`] and [`s20_literals_for`] with it, so those two
/// answer for the literal modes and not for modes 11-13.
pub const fn literal_mode_for(mode: i32) -> i32 {
    if mode == LANE_Z_VS_ZW_SPLIT || mode == LANE_Z_DP_MUL_MAD || mode == LANE_Z_VS_OUT_SPLIT {
        LANE_Z_FS_ZW_SPLIT
    } else {
        mode
    }
}

/// Whether a vertex shader's `mul`s and `mad`s that write temporaries are
/// kept out of lanes z and w under `mode`: true for [`LANE_Z_VS_ZW_SPLIT`],
/// [`LANE_Z_DP_MUL_MAD`] and [`LANE_Z_VS_OUT_SPLIT`], false for the literal arms 1-3 and for the fragment-only split modes
/// [`LANE_Z_FS_ZW_SPLIT`] and [`LANE_Z_FS_DP_SPLIT`] (an A/B against the
/// vertex split), and the profile's answer ([`super::VS_ZW_SPLIT`], true on
/// the ST row only) for [`LANE_Z_LITERALS_PROFILE`] and every other value.
pub const fn vs_zw_split_for(mode: i32) -> bool {
    match mode {
        LANE_Z_VS_ZW_SPLIT | LANE_Z_DP_MUL_MAD | LANE_Z_VS_OUT_SPLIT => true,
        LANE_Z_LITERALS_IMMEDIATE | LANE_Z_LITERALS_CONSTANT_FILE | LANE_Z_LITERALS_CONSTANT_FILE_INT => false,
        LANE_Z_FS_ZW_SPLIT | LANE_Z_FS_DP_SPLIT => false,
        _ => super::VS_ZW_SPLIT,
    }
}

/// Whether a vertex shader compiled now keeps its temporaries' `mul`s and
/// `mad`s out of lanes z and w: what codegen asks, after allocation.
pub fn vs_zw_split() -> bool {
    vs_zw_split_for(mode())
}

/// Whether the vertex split under `mode` takes the output registers too
/// (every vertex `mul`/`mad` kept out of lanes z and w, the outputs'
/// included): true for [`LANE_Z_VS_OUT_SPLIT`], false for the literal arms
/// 1-3, the fragment-only split modes [`LANE_Z_FS_ZW_SPLIT`] and
/// [`LANE_Z_FS_DP_SPLIT`] (no vertex split at all) and the vertex split
/// modes [`LANE_Z_VS_ZW_SPLIT`] and [`LANE_Z_DP_MUL_MAD`] (an A/B against
/// 13), and the profile's answer
/// ([`super::profile::ChipProfile::vs_out_zw_split`] of
/// [`super::profile::ACTIVE`], false on every row) for
/// [`LANE_Z_LITERALS_PROFILE`] and every other value. Codegen asks it only
/// when [`vs_zw_split`] holds.
pub const fn vs_out_split_for(mode: i32) -> bool {
    match mode {
        LANE_Z_VS_OUT_SPLIT => true,
        LANE_Z_LITERALS_IMMEDIATE | LANE_Z_LITERALS_CONSTANT_FILE | LANE_Z_LITERALS_CONSTANT_FILE_INT => false,
        LANE_Z_FS_ZW_SPLIT | LANE_Z_FS_DP_SPLIT | LANE_Z_VS_ZW_SPLIT | LANE_Z_DP_MUL_MAD => false,
        _ => super::profile::ACTIVE.vs_out_zw_split,
    }
}

/// Whether a vertex shader compiled now splits the `mul`s and `mad`s that
/// write its output registers too: what codegen asks when it hands the
/// vertex split its output registers.
pub fn vs_out_split() -> bool {
    vs_out_split_for(mode())
}

/// The knob as it stands: [`LANE_Z_LITERALS_PROFILE`] unless a test set it.
/// Part of the compile cache's key, so a record compiled under one mode is
/// never handed back under another.
pub fn mode() -> i32 {
    #[cfg(feature = "host-test")]
    {
        MODE.with(|m| m.get())
    }
    #[cfg(all(feature = "test-knobs", not(feature = "host-test")))]
    {
        MODE.load(core::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(any(feature = "test-knobs", feature = "host-test")))]
    {
        LANE_Z_LITERALS_PROFILE
    }
}

#[cfg(feature = "host-test")]
std::thread_local! {
    static MODE: core::cell::Cell<i32> = const { core::cell::Cell::new(LANE_Z_LITERALS_PROFILE) };
}

#[cfg(all(feature = "test-knobs", not(feature = "host-test")))]
static MODE: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(LANE_Z_LITERALS_PROFILE);

/// Host tests: set the knob for this thread's compiles; returns the previous
/// mode.
#[cfg(feature = "host-test")]
pub fn set_mode(mode: i32) -> i32 {
    MODE.with(|m| m.replace(mode))
}

/// The C knob: set the lane-z literal placement for the shaders compiled
/// from now on (0 the profile's, 1 f20 immediates, 2 the constant file, 3
/// the constant file for the wide-mask integer literals too, 4 mode 3 with
/// every fragment-shader `mul` and `mad` kept out of lanes z and w, 5 the
/// dual16 `SH_CONFIG` and `PS_INPUT_COUNT` bits on the ST row, 6 Mesa's
/// context-init `PS_MSAA_CONFIG` word before yakogl's, 7 the PPU flop-reset
/// job at every frame's open on the ST row, 8 `VS_HALTI5_UNK008B8` = 0x330 and
/// 9 `GL_USC_CONTROL` = 0x20000 after `SH_CONFIG` on the ST row, 10 mode 4
/// with every fragment-shader dot product kept out of lanes z and w too, 11
/// mode 4 with the vertex `mul`/`mad` split too, 12 mode 11 with every
/// `dp3` and `dp4` of both stages computed as a `mul`/`mad` chain in lane
/// x, 13 mode 11 with the vertex outputs' `mul`s and `mad`s split too);
/// returns the previous mode, so a caller can put it back. A test knob: it
/// exists only with the `test-knobs` feature. In the host-test build it sets
/// the calling thread's mode, as [`set_mode`].
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_lane_z_literals(mode: i32) -> i32 {
    #[cfg(feature = "host-test")]
    {
        set_mode(mode)
    }
    #[cfg(not(feature = "host-test"))]
    {
        use core::sync::atomic::Ordering::Relaxed;
        /* single-threaded by contract: a load and a store, no swap, so a
         * core without atomic read-modify-write builds it too */
        let was = MODE.load(Relaxed);
        MODE.store(mode, Relaxed);
        was
    }
}
