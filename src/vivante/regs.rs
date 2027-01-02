// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2026 Wladimir J. van der Laan
// SPDX-FileCopyrightText: 2012-2026 Christian Gmeiner
// SPDX-FileCopyrightText: 2012-2026 Lucas Stach
// SPDX-FileCopyrightText: 2012-2026 Russell King
// Register addresses and encodings derived from the etna_viv rnndb
// headers as shipped in Mesa 26.2.1 src/etnaviv/hw/ (MIT).
// The upstream part stays under its licence (LICENSES/MIT.txt); our
// changes are Apache-2.0. See NOTICE.
//! The Vivante GC7000 registers and command words this backend writes, for
//! the i.MX8MP's GC7000UL (model 0x7000, revision 0x6204, HALTI5).
//!
//! The GPU has no firmware: the host builds a command stream in memory and
//! the front end fetches it. A command is one of a handful of opcodes in the
//! top five bits of its first word; LOAD_STATE carries N consecutive register
//! values. Every command occupies an even number of words.
//!
//! Only the registers the backend programs are here, in address order, with
//! the fields it uses. The addresses and encodings were read from Mesa's
//! etnaviv register descriptions (the generated headers under
//! `src/etnaviv/hw`, from rnndb) and its driver; nothing here is copied from
//! a vendor header. What each one is for is in VIVANTE_NOTES.md.
#![allow(dead_code)]

/// `LOAD_STATE <reg>, <count>` [, fixed-point values]. The register address
/// is in words, hence the `>> 2`.
pub const fn load_state(reg: u32, count: u32, fixp: bool) -> u32 {
    GC_OP_LOAD_STATE | if fixp { 0x0400_0000 } else { 0 } | (count << 16) | (reg >> 2)
}

/// DRAW_INSTANCED: three words plus a pad.
pub const fn draw_instanced_hdr(indexed: bool, prim: u32, instances_lo: u32) -> u32 {
    GC_OP_DRAW_INSTANCED | if indexed { 0x0010_0000 } else { 0 } | (prim << 16) | (instances_lo & 0xffff)
}

pub const fn draw_instanced_count(instances_hi: u32, vertices: u32) -> u32 {
    (instances_hi << 24) | (vertices & 0x00ff_ffff)
}

/// `STALL <from>, <to>`: hold the front end until `to` has drained.
pub const fn stall_token(from: u32, to: u32) -> u32 {
    from | (to << 8)
}

/// The output mode of render target `rt` (PS_CONTROL_EXT).
pub const fn ps_output_mode(rt: u32, x: u32) -> u32 {
    (x & 0x7) << (4 * rt)
}

/* Render targets 1..7 (MRT): the 8-RT bank, which a HALTI2+ core uses
 * (Mesa etnaviv: num_rts = 8, etnaviv_emit.c); index rt - 1. State names
 * and addresses from state_3d.xml.h. */
/// RT `rt`'s address for pixel pipe `pipe` (one pipe on this core).
pub const fn pe_rt_addr_8_pipe(rt: u32, pipe: u32) -> u32 {
    0x00014800 + 0x20 * (rt - 1) + 4 * pipe
}
/// RT `rt`'s stride, format and tiling.
pub const fn pe_rt_config_8(rt: u32) -> u32 {
    0x00014900 + 4 * (rt - 1)
}
pub const fn rt_config_stride(x: u32) -> u32 {
    x & 0xffff
}
pub const fn rt_config_format(x: u32) -> u32 {
    (x & 0x3f) << 20
}
/// RT 1..7's sRGB encode (`RT_CONFIG_SRGB`, state_3d.xml.h:151); RT0's is
/// in PE_LOGIC_OP ([`GC_PE_LOGIC_OP_SRGB`]).
pub const GC_RT_CONFIG_SRGB: u32 = 0x4000_0000;
/// A supertiled RT 1..7 (`RT_CONFIG_SUPER_TILED`, state_3d.xml.h:149); RT0's
/// is [`GC_PE_COLOR_FORMAT_SUPER_TILED`].
pub const GC_RT_CONFIG_SUPER_TILED: u32 = 0x1000_0000;
/// The same on a CACHE128B256BPERLINE core (`RT_CONFIG_SUPER_TILED_NEW`,
/// state_3d.xml.h:147); RT0's is [`GC_PE_COLOR_FORMAT_SUPER_TILED_NEW`].
pub const GC_RT_CONFIG_SUPER_TILED_NEW: u32 = 0x0400_0000;
/// RT `rt`'s colour mask and overwrite hint.
pub const fn pe_halti5_rt_colormask(rt: u32) -> u32 {
    0x00014920 + 4 * (rt - 1)
}
pub const fn pe_halti5_rt_colormask_components(x: u32) -> u32 {
    (x & 0xf) << 4
}
pub const GC_PE_HALTI5_RT_COLORMASK_OVERWRITE: u32 = 0x00000100;
/// RT `rt`'s blend (PE_ALPHA_CONFIG's layout).
pub const fn pe_halti5_rt_alpha_config(rt: u32) -> u32 {
    0x00014960 + 4 * (rt - 1)
}
/// RT `rt`'s constant blend colour, B and G halves (PE_ALPHA_COLOR_EXT0's
/// layout; rnndb PE_HALTI5_RT_ALPHA_COLOR_EXT0, index rt - 1).
pub const fn pe_halti5_rt_alpha_color_ext0(rt: u32) -> u32 {
    0x00014980 + 4 * (rt - 1)
}
/// RT `rt`'s constant blend colour, R and A halves (PE_ALPHA_COLOR_EXT1's
/// layout; rnndb PE_HALTI5_RT_ALPHA_COLOR_EXT1, index rt - 1).
pub const fn pe_halti5_rt_alpha_color_ext1(rt: u32) -> u32 {
    0x000149a0 + 4 * (rt - 1)
}
/// The unorm saturate of render target `rt` (PS_CONTROL), RT0's bit shifted.
pub const fn ps_control_saturate_rt(rt: u32) -> u32 {
    GC_PS_CONTROL_SATURATE_RT0 << rt
}

// gc_regs.h - the Vivante GC7000 registers and command words this backend
// writes, for the i.MX8MP's GC7000UL (model 0x7000, revision 0x6204, HALTI5).
// The GPU has no firmware: the host builds a command stream in memory and the
// front end fetches it. A command is one of a handful of opcodes in the top
// five bits of its first word; LOAD_STATE carries N consecutive register
// values. Every command occupies an even number of words.
// Only the registers the backend programs are listed, in address order, with
// the fields it uses. The addresses and encodings were read from Mesa's
// etnaviv register descriptions (the generated headers under
// src/etnaviv/hw, from rnndb) and its driver; nothing here is copied from a
// vendor header. What
// each one is for is in VIVANTE_NOTES.md and the pre-board map
// docs/notes/imx8mp-draw-state.md.

// ---- command stream ----------------------------------------------------

pub const GC_OP_LOAD_STATE: u32 = 0x08000000;
pub const GC_OP_NOP: u32 = 0x18000000;
pub const GC_OP_DRAW_INSTANCED: u32 = 0x60000000;
pub const GC_OP_STALL: u32 = 0x48000000;

// LOAD_STATE <reg>, <count> [, fixed-point values]. The register address is
// in words, hence the >> 2.

// DRAW_INSTANCED: three words plus a pad.

// A submit ends by writing GL_EVENT (below): the interrupt that reports the
// event id is the fence. Linking the stream into a ring is the OSAL's job.

// STALL <from>, <to>: hold the front end until `to` has drained.
pub const GC_SYNC_FE: u32 = 0x01;
pub const GC_SYNC_RA: u32 = 0x05;
pub const GC_SYNC_PE: u32 = 0x07;

// primitive types (DRAW_INSTANCED)
pub const GC_PRIM_POINTS: u32 = 1;
pub const GC_PRIM_LINES: u32 = 2;
pub const GC_PRIM_LINE_STRIP: u32 = 3;
pub const GC_PRIM_TRIANGLES: u32 = 4;
pub const GC_PRIM_TRIANGLE_STRIP: u32 = 5;
pub const GC_PRIM_TRIANGLE_FAN: u32 = 6;
pub const GC_PRIM_LINE_LOOP: u32 = 7;

// ---- front end: vertex and index streams --------------------------------

pub const GC_FE_INDEX_STREAM_BASE_ADDR: u32 = 0x00000644;
pub const GC_FE_INDEX_STREAM_CONTROL: u32 = 0x00000648;
pub const GC_INDEX_TYPE_U8: u32 = 0x00000000;
pub const GC_INDEX_TYPE_U16: u32 = 0x00000001;
pub const GC_INDEX_TYPE_U32: u32 = 0x00000002;
pub const GC_FE_PRIMITIVE_RESTART_INDEX: u32 = 0x00000674;
// gl_VertexID / gl_InstanceID: which register the front end writes them to
pub const GC_FE_HALTI5_ID_CONFIG: u32 = 0x000007c4;
pub const GC_ID_CONFIG_VERTEX_ID_ENABLE: u32 = 0x00000001;
pub const GC_ID_CONFIG_INSTANCE_ID_ENABLE: u32 = 0x00000002;
pub const fn id_config_vertex_id_reg(x: u32) -> u32 {
    (x & 0xff) << 8
}
pub const fn id_config_instance_id_reg(x: u32) -> u32 {
    (x & 0xff) << 16
}
pub const GC_FE_HALTI5_UNK007D8: u32 = 0x000007d8;

// HALTI2+ vertex streams: one base address, stride and instance divisor each
pub const fn nfe_vertex_streams_base_addr(i: u32) -> u32 {
    0x00014600 + 4 * i
}
pub const fn nfe_vertex_streams_control(i: u32) -> u32 {
    0x00014640 + 4 * i
}
pub const fn vertex_stream_stride(x: u32) -> u32 {
    x & 0xff
}
pub const fn nfe_vertex_streams_vertex_divisor(i: u32) -> u32 {
    0x00014680 + 4 * i
}

// HALTI5 vertex elements: format in CONFIG0, extent in CONFIG1
pub const fn nfe_generic_attrib_config0(i: u32) -> u32 {
    0x00017800 + 4 * i
}
pub const fn attrib_type(x: u32) -> u32 {
    x & 0xf
}
pub const fn attrib_endian(x: u32) -> u32 {
    (x & 0x3) << 4
}
pub const fn attrib_stream(x: u32) -> u32 {
    (x & 0xf) << 8
}
/// components, 4 encodes as 0
pub const fn attrib_num(x: u32) -> u32 {
    (x & 0x3) << 12
}
pub const fn attrib_normalize(x: u32) -> u32 {
    (x & 0x3) << 14
}
pub const GC_NORMALIZE_OFF: u32 = 0;
pub const GC_NORMALIZE_SIGN_EXTEND: u32 = 1;
pub const GC_NORMALIZE_ON: u32 = 2;
pub const fn attrib_start(x: u32) -> u32 {
    (x & 0xff) << 16
}
pub const fn nfe_generic_attrib_scale(i: u32) -> u32 {
    0x00017a00 + 4 * i
}
pub const fn nfe_generic_attrib_config1(i: u32) -> u32 {
    0x00017a80 + 4 * i
}
pub const fn attrib_end(x: u32) -> u32 {
    x & 0xff
}
pub const GC_ATTRIB_NONCONSECUTIVE: u32 = 0x00000800;
/// the whole array, cleared at reset
pub const GC_NFE_GENERIC_ATTRIB_COUNT: usize = 32;

// vertex element data types
pub const GC_DATA_TYPE_BYTE: u32 = 0x0;
pub const GC_DATA_TYPE_UNSIGNED_BYTE: u32 = 0x1;
pub const GC_DATA_TYPE_SHORT: u32 = 0x2;
pub const GC_DATA_TYPE_UNSIGNED_SHORT: u32 = 0x3;
pub const GC_DATA_TYPE_FLOAT: u32 = 0x8;
pub const GC_DATA_TYPE_FIXED: u32 = 0xb;
/// Pure-integer elements, signed and unsigned alike: the fetch widens them to
/// 32-bit integers, sign-extended under GC_NORMALIZE_SIGN_EXTEND (Mesa 26.2.1
/// `src/etnaviv/hw/state.xml.h:70-71` FE_DATA_TYPE_BYTE_I / SHORT_I;
/// `etnaviv_format.c:90-91,102-103`; `etnaviv_translate.h:406-414`).
pub const GC_DATA_TYPE_BYTE_I: u32 = 0xe;
pub const GC_DATA_TYPE_SHORT_I: u32 = 0xf;

// ---- vertex shader ------------------------------------------------------

pub const GC_VS_OUTPUT_COUNT: u32 = 0x00000804;
pub const GC_VS_INPUT_COUNT: u32 = 0x00000808;
pub const fn vs_input_count_count(x: u32) -> u32 {
    x & 0x1f
}
pub const fn vs_input_count_unk8(x: u32) -> u32 {
    (x & 0x1f) << 8
}
pub const GC_VS_INPUT_COUNT_ID_ENABLE: u32 = 0x80000000;
pub const GC_VS_TEMP_REGISTER_CONTROL: u32 = 0x0000080c;
pub const fn temp_register_num(x: u32) -> u32 {
    x & 0x3f
}
pub const GC_VS_LOAD_BALANCING: u32 = 0x00000830;
/// in vec4 registers
pub const GC_VS_UNIFORM_BASE: u32 = 0x00000864;
pub const GC_VS_INST_ADDR: u32 = 0x0000086c;
pub const GC_SH_ICACHE_CONTROL: u32 = 0x00000868;
pub const GC_SH_ICACHE_ENABLE: u32 = 0x00000001;
pub const GC_VS_HALTI5_OUTPUT_COUNT: u32 = 0x00000870;
pub const GC_VS_NEWRANGE_LOW: u32 = 0x00000874;
pub const GC_PS_NEWRANGE_LOW: u32 = 0x0000087c;
pub const GC_VS_HALTI1_UNK00884: u32 = 0x00000884;
/// VS_HALTI5_UNK008B8: for the DK galcore's context buffer writes 0x330 (bits 4|5|8|9, small batch off); lane-z knob mode 8 only.
pub const GC_VS_HALTI5_UNK008B8: u32 = 0x000008B8;
/// GL_USC_CONTROL: galcore writes UNK16 = 2, L1 cache ratio 0, i.e. 0x20000; lane-z knob mode 9 and the [loop] hang knob's mode 8 only.
pub const GC_GL_USC_CONTROL: u32 = 0x00003884;
pub const GC_VS_ICACHE_PREFETCH: u32 = 0x0000088c;
pub const GC_VS_HALTI5_UNK008A0: u32 = 0x000008a0;
pub const GC_VS_SAMPLER_BASE: u32 = 0x000008a8;
pub const GC_VS_ICACHE_INVALIDATE: u32 = 0x000008b0;
pub const GC_VS_ICACHE_INVALIDATE_ALL: u32 = 0x0000001f;
pub const GC_VS_HALTI5_RANGE_HIGH: u32 = 0x000008bc;
// the vertex shader's input registers, four per word
pub const fn vs_halti5_input(i: u32) -> u32 {
    0x000008c0 + 4 * i
}
pub const GC_VS_HALTI5_INPUT_LEN: usize = 8;
// the vertex shader's output registers, four per word: position first, then
// one per varying, then point size
pub const fn vs_halti5_output(i: u32) -> u32 {
    0x000008e0 + 4 * i
}
pub const GC_VS_HALTI5_OUTPUT_LEN: usize = 8;
pub const GC_VS_ICACHE_COUNT: u32 = 0x00015604;
pub const GC_SH_CONFIG: u32 = 0x00015600;
pub const GC_SH_CONFIG_RTNE_ROUNDING: u32 = 0x00000002;
/// `VIVS_SH_CONFIG_DUAL16` (state_3d.xml.h); Mesa never sets it. Written
/// only under the lane-z knob's mode 5 on the ST row
/// (`knobs_lane_z::LANE_Z_DUAL16_SH_CONFIG`).
pub const GC_SH_CONFIG_DUAL16: u32 = 0x00000004;

// ---- primitive assembly -------------------------------------------------

/// 16.16 fixed point
pub const GC_PA_VIEWPORT_SCALE_X: u32 = 0x00000a00;
pub const GC_PA_VIEWPORT_SCALE_Y: u32 = 0x00000a04;
/// float
pub const GC_PA_VIEWPORT_SCALE_Z: u32 = 0x00000a08;
/// 16.16 fixed point
pub const GC_PA_VIEWPORT_OFFSET_X: u32 = 0x00000a0c;
pub const GC_PA_VIEWPORT_OFFSET_Y: u32 = 0x00000a10;
/// float
pub const GC_PA_VIEWPORT_OFFSET_Z: u32 = 0x00000a14;
/// float, half the width
pub const GC_PA_LINE_WIDTH: u32 = 0x00000a18;
/// float, half the size
pub const GC_PA_POINT_SIZE: u32 = 0x00000a1c;
pub const GC_PA_SYSTEM_MODE: u32 = 0x00000a28;
pub const GC_PA_SYSTEM_MODE_PROVOKING_VERTEX_LAST: u32 = 0x00000001;
pub const GC_PA_SYSTEM_MODE_HALF_PIXEL_CENTER: u32 = 0x00000010;
pub const GC_PA_W_CLIP_LIMIT: u32 = 0x00000a2c;
pub const GC_PA_ATTRIBUTE_ELEMENT_COUNT: u32 = 0x00000a30;
pub const fn pa_attribute_element_count_count(x: u32) -> u32 {
    (x & 0xff) << 8
}
pub const GC_PA_CONFIG: u32 = 0x00000a34;
pub const GC_PA_CONFIG_POINT_SIZE_ENABLE: u32 = 0x00000004;
pub const GC_PA_CONFIG_POINT_SPRITE_ENABLE: u32 = 0x00000010;
pub const GC_PA_CONFIG_CULL_FACE_OFF: u32 = 0x00000000;
pub const GC_PA_CONFIG_CULL_FACE_CW: u32 = 0x00000100;
pub const GC_PA_CONFIG_CULL_FACE_CCW: u32 = 0x00000200;
pub const GC_PA_CONFIG_FILL_SOLID: u32 = 0x00002000;
pub const GC_PA_CONFIG_SHADE_MODEL_FLAT: u32 = 0x00000000;
pub const GC_PA_CONFIG_SHADE_MODEL_SMOOTH: u32 = 0x00010000;
pub const GC_PA_CONFIG_WIDE_LINE: u32 = 0x00400000;
pub const GC_PA_WIDE_LINE_WIDTH0: u32 = 0x00000a38;
pub const GC_PA_WIDE_LINE_WIDTH1: u32 = 0x00000a3c;
pub const GC_PA_VIEWPORT_UNK00A80: u32 = 0x00000a80;
pub const GC_PA_VIEWPORT_UNK00A84: u32 = 0x00000a84;
pub const GC_PA_FLAGS: u32 = 0x00000a88;
pub const GC_PA_ZFARCLIPPING: u32 = 0x00000a8c;
// four bits per varying: how many components it has
pub const fn pa_varying_num_components(i: u32) -> u32 {
    0x00000a90 + 4 * i
}
pub const GC_PA_VS_OUTPUT_COUNT: u32 = 0x00000aa8;

// ---- setup engine: scissor, clip, depth bias ----------------------------

/// 16.16 fixed point
pub const GC_SE_SCISSOR_LEFT: u32 = 0x00000c00;
pub const GC_SE_SCISSOR_TOP: u32 = 0x00000c04;
pub const GC_SE_SCISSOR_RIGHT: u32 = 0x00000c08;
pub const GC_SE_SCISSOR_BOTTOM: u32 = 0x00000c0c;
/// float: polygon offset factor
pub const GC_SE_DEPTH_SCALE: u32 = 0x00000c10;
/// float: polygon offset units
pub const GC_SE_DEPTH_BIAS: u32 = 0x00000c14;
pub const GC_SE_CONFIG: u32 = 0x00000c18;
/// 16.16 fixed point
pub const GC_SE_CLIP_RIGHT: u32 = 0x00000c20;
pub const GC_SE_CLIP_BOTTOM: u32 = 0x00000c24;
// Mesa rounds the scissor and clip rectangles outwards by these amounts, and
// the two are not the same number: the clip gets 0xffff, the scissor gets
// 0x1119 across and 0x1111 down (ETNA_SE_SCISSOR_MARGIN_RIGHT / _BOTTOM in
// etnaviv_internal.h). They look arbitrary because they are -- they came from
// the hardware, not from arithmetic.
//
// Both scissor margins used to be 0xffff here, copied from the clip. That is
// almost a whole pixel of extra fraction: on a 64-wide target it put the
// scissor's right edge at 64.99998 instead of 64.067, so a fragment at x = 64
// passed a test meant to stop at 64.
pub const GC_SE_SCISSOR_MARGIN_RIGHT: u32 = 0x0000_1119;
pub const GC_SE_SCISSOR_MARGIN_BOTTOM: u32 = 0x0000_1111;
pub const GC_SE_CLIP_MARGIN: u32 = 0x0000ffff;

// ---- rasteriser ---------------------------------------------------------

pub const GC_RA_CONTROL: u32 = 0x00000e00;
pub const GC_RA_CONTROL_UNK0: u32 = 0x00000001;
pub const GC_RA_CONTROL_LAST_VARYING_2X: u32 = 0x00000002;
pub const GC_RA_EARLY_DEPTH: u32 = 0x00000e08;
pub const GC_RA_EARLY_DEPTH_TEST_ENABLE: u32 = 0x00000001;
pub const GC_RA_EARLY_DEPTH_FORWARD_Z: u32 = 0x01000000;
pub const GC_RA_EARLY_DEPTH_FORWARD_W: u32 = 0x04000000;
pub const GC_RA_EARLY_DEPTH_WRITE_DISABLE: u32 = 0x10000000;
/// always set; blob value
pub const GC_RA_EARLY_DEPTH_BASE: u32 = 0x00000030;
pub const GC_RA_UNK00E0C: u32 = 0x00000e0c;
pub const GC_RA_HDEPTH_CONTROL: u32 = 0x00000e20;

// ---- fragment shader ----------------------------------------------------

pub const GC_PS_OUTPUT_REG: u32 = 0x00001004;
/// Render targets 4..7's output registers, a byte each as
/// [`GC_PS_OUTPUT_REG`], each one's unorm saturate in bit 7 of its byte
/// (`VIVS_PS_OUTPUT_REG2`, state_3d.xml.h:677-693).
pub const GC_PS_OUTPUT_REG2: u32 = 0x0000102c;
pub const GC_PS_OUTPUT_REG2_SATURATE_RT4: u32 = 0x00000080;
pub const GC_PS_INPUT_COUNT: u32 = 0x00001008;
pub const fn ps_input_count_count(x: u32) -> u32 {
    x & 0x1f
}
pub const fn ps_input_count_unk8(x: u32) -> u32 {
    (x & 0x1f) << 8
}
/// `VIVS_PS_INPUT_COUNT_DUAL16` (state_3d.xml.h); Mesa never sets it.
/// Written only under the lane-z knob's mode 5 on the ST row
/// (`knobs_lane_z::LANE_Z_DUAL16_SH_CONFIG`).
pub const GC_PS_INPUT_COUNT_DUAL16: u32 = 0x00010000;
pub const GC_PS_TEMP_REGISTER_CONTROL: u32 = 0x0000100c;
pub const GC_PS_CONTROL: u32 = 0x00001010;
pub const GC_PS_CONTROL_SATURATE_RT0: u32 = 0x00000002;
pub const fn ps_control_rt_count(x: u32) -> u32 {
    (x & 0x7) << 8
}
/// in vec4 registers
pub const GC_PS_UNIFORM_BASE: u32 = 0x00001024;
pub const GC_PS_INST_ADDR: u32 = 0x00001028;
pub const GC_PS_CONTROL_EXT: u32 = 0x00001030;
pub const GC_PS_OUTPUT_MODE_NORMAL: u32 = 0;
/// A render target whose components are 32 bits wide. `COLOR_OUTPUT_MODE_UIF32`
/// in the rnndb header (`hw/state_3d.xml.h:131`).
pub const GC_PS_OUTPUT_MODE_UIF32: u32 = 2;
/// The integer modes (`COLOR_OUTPUT_MODE_*`, `hw/state_3d.xml.h:131,133-136`):
/// the shader's integer register stored as the target's integer channels,
/// unconverted. A2B10G10R10UI is the 10/10/10/2 one.
pub const GC_PS_OUTPUT_MODE_A2B10G10R10UI: u32 = 1;
pub const GC_PS_OUTPUT_MODE_U8: u32 = 3;
pub const GC_PS_OUTPUT_MODE_U16: u32 = 4;
pub const GC_PS_OUTPUT_MODE_I8: u32 = 5;
pub const GC_PS_OUTPUT_MODE_I16: u32 = 6;
pub const GC_PS_HALTI3_UNK0103C: u32 = 0x0000103c;
pub const GC_PS_ICACHE_PREFETCH: u32 = 0x00001048;
pub const GC_PS_MSAA_CONFIG: u32 = 0x00001054;
/// alpha-to-coverage, and the bit that stops it writing
pub const GC_PS_MSAA_ALPHA_TO_COVERAGE: u32 = 0x00001000;
pub const GC_PS_MSAA_ALPHA_TO_COVERAGE_MASK: u32 = 0x00008000;
/* The sample mask and sample coverage fields and their write masks
 * (etnaviv state_3d.xml.h: VIVS_PS_MSAA_CONFIG_*). A `_MASK` bit set leaves
 * its field as it was; cleared, the field is written. */
pub const GC_PS_MSAA_SAMPLE_MASK_FIELD: u32 = 0x0000000f;
pub const GC_PS_MSAA_SAMPLE_MASK_MASK: u32 = 0x00000080;
pub const GC_PS_MSAA_SAMPLE_MASK_ENABLE: u32 = 0x00000100;
pub const GC_PS_MSAA_SAMPLE_MASK_ENABLE_MASK: u32 = 0x00000800;
pub const GC_PS_MSAA_SAMPLE_COVERAGE_INVERT: u32 = 0x00010000;
pub const GC_PS_MSAA_SAMPLE_COVERAGE_INVERT_MASK: u32 = 0x00080000;
pub const GC_PS_MSAA_SAMPLE_COVERAGE_VALUE_FIELD: u32 = 0x01f00000;
pub const GC_PS_MSAA_SAMPLE_COVERAGE_VALUE_MASK: u32 = 0x08000000;
pub const GC_PS_MSAA_SAMPLE_COVERAGE: u32 = 0x10000000;
pub const GC_PS_MSAA_SAMPLE_COVERAGE_MASK: u32 = 0x80000000;
pub const GC_PS_SAMPLER_BASE: u32 = 0x00001058;
/// The first of the eight alpha-to-coverage dither words (state_3d.xml.h
/// VIVS_PS_ALPHA_TO_COVERAGE_DITHER(0); the 0x01058 in etnaviv_emit.c's
/// comment is PS_SAMPLER_BASE).
pub const GC_PS_ALPHA_TO_COVERAGE_DITHER: u32 = 0x00001060;
pub const fn ps_varying_num_components(i: u32) -> u32 {
    0x00001080 + 4 * i
}
pub const GC_PS_HALTI5_RANGE_HIGH: u32 = 0x00001090;
pub const GC_PS_ICACHE_COUNT: u32 = 0x00001094;

// ---- pixel engine -------------------------------------------------------

pub const GC_PE_DEPTH_CONFIG: u32 = 0x00001400;
pub const GC_PE_DEPTH_MODE_NONE: u32 = 0x00000000;
pub const GC_PE_DEPTH_MODE_Z: u32 = 0x00000001;
pub const GC_PE_DEPTH_FORMAT_D16: u32 = 0x00000000;
pub const GC_PE_DEPTH_FORMAT_D24S8: u32 = 0x00000010;
pub const fn pe_depth_func(x: u32) -> u32 {
    (x & 0x7) << 8
}
pub const GC_PE_DEPTH_WRITE_ENABLE: u32 = 0x00001000;
pub const GC_PE_DEPTH_EARLY_Z: u32 = 0x00010000;
pub const GC_PE_DEPTH_UNK18: u32 = 0x00040000;
pub const GC_PE_DEPTH_DISABLE_ZS: u32 = 0x01000000;
// The depth surface is super-tiled, which is what Mesa describes for every
// depth buffer it makes: etna_layout_multiple gives ETNA_LAYOUT_SUPER_TILED a
// 64x64 padding, and ensure_depth() already allocates to exactly that.
pub const GC_PE_DEPTH_SUPER_TILED: u32 = 0x04000000;
/// float
pub const GC_PE_DEPTH_NEAR: u32 = 0x00001404;
/// float
pub const GC_PE_DEPTH_FAR: u32 = 0x00001408;
/// float: 2^bits - 1
pub const GC_PE_DEPTH_NORMALIZE: u32 = 0x0000140c;
pub const GC_PE_DEPTH_STRIDE: u32 = 0x00001414;
pub const GC_PE_STENCIL_OP: u32 = 0x00001418;
pub const fn pe_stencil_func_front(x: u32) -> u32 {
    x & 0x7
}
pub const fn pe_stencil_pass_front(x: u32) -> u32 {
    (x & 0x7) << 4
}
pub const fn pe_stencil_fail_front(x: u32) -> u32 {
    (x & 0x7) << 8
}
pub const fn pe_stencil_depth_fail_front(x: u32) -> u32 {
    (x & 0x7) << 12
}
pub const fn pe_stencil_func_back(x: u32) -> u32 {
    (x & 0x7) << 16
}
pub const fn pe_stencil_pass_back(x: u32) -> u32 {
    (x & 0x7) << 20
}
pub const fn pe_stencil_fail_back(x: u32) -> u32 {
    (x & 0x7) << 24
}
pub const fn pe_stencil_depth_fail_back(x: u32) -> u32 {
    (x & 0x7) << 28
}
pub const GC_PE_STENCIL_CONFIG: u32 = 0x0000141c;
pub const GC_PE_STENCIL_MODE_DISABLED: u32 = 0x00000000;
pub const GC_PE_STENCIL_MODE_ONE_SIDED: u32 = 0x00000001;
pub const GC_PE_STENCIL_MODE_TWO_SIDED: u32 = 0x00000002;
pub const fn pe_stencil_ref_front(x: u32) -> u32 {
    (x & 0xff) << 8
}
pub const fn pe_stencil_mask_front(x: u32) -> u32 {
    (x & 0xff) << 16
}
pub const fn pe_stencil_write_mask_front(x: u32) -> u32 {
    (x & 0xff) << 24
}
pub const GC_PE_ALPHA_OP: u32 = 0x00001420;
pub const GC_PE_ALPHA_BLEND_COLOR: u32 = 0x00001424;
pub const fn pe_blend_color_b(x: u32) -> u32 {
    x & 0xff
}
pub const fn pe_blend_color_g(x: u32) -> u32 {
    (x & 0xff) << 8
}
pub const fn pe_blend_color_r(x: u32) -> u32 {
    (x & 0xff) << 16
}
pub const fn pe_blend_color_a(x: u32) -> u32 {
    (x & 0xff) << 24
}
pub const GC_PE_ALPHA_CONFIG: u32 = 0x00001428;
pub const GC_PE_ALPHA_BLEND_ENABLE_COLOR: u32 = 0x00000001;
pub const fn pe_alpha_src_func_color(x: u32) -> u32 {
    (x & 0xf) << 4
}
pub const fn pe_alpha_dst_func_color(x: u32) -> u32 {
    (x & 0xf) << 8
}
pub const fn pe_alpha_eq_color(x: u32) -> u32 {
    (x & 0x7) << 12
}
pub const GC_PE_ALPHA_BLEND_SEPARATE_ALPHA: u32 = 0x00010000;
pub const fn pe_alpha_src_func_alpha(x: u32) -> u32 {
    (x & 0xf) << 20
}
pub const fn pe_alpha_dst_func_alpha(x: u32) -> u32 {
    (x & 0xf) << 24
}
pub const fn pe_alpha_eq_alpha(x: u32) -> u32 {
    (x & 0x7) << 28
}
pub const GC_PE_COLOR_FORMAT: u32 = 0x0000142c;
pub const fn pe_color_format_format(x: u32) -> u32 {
    x & 0xf
}
pub const fn pe_color_format_components(x: u32) -> u32 {
    (x & 0xf) << 8
}
pub const GC_PE_COLOR_FORMAT_OVERWRITE: u32 = 0x00010000;
/// A supertiled colour surface (etnaviv state_3d.xml.h: VIVS_PE_COLOR_FORMAT_SUPER_TILED).
pub const GC_PE_COLOR_FORMAT_SUPER_TILED: u32 = 0x0010_0000;
/// The same on a CACHE128B256BPERLINE core (VIVS_PE_COLOR_FORMAT_SUPER_TILED_NEW).
pub const GC_PE_COLOR_FORMAT_SUPER_TILED_NEW: u32 = 0x0000_2000;
pub const fn pe_color_format_format_ext(x: u32) -> u32 {
    (x & 0x7f) << 24
}
/// The write mask of the 4-bit FORMAT field (bit 4): set, FORMAT keeps its
/// value and FORMAT_EXT is the format. etnaviv_state.c:282-283 writes
/// `FORMAT_EXT(fmt) | FORMAT_MASK` for every format from R16F up
/// (state_3d.xml.h: VIVS_PE_COLOR_FORMAT_FORMAT_MASK 0x00000010).
pub const GC_PE_COLOR_FORMAT_FORMAT_MASK: u32 = 0x0000_0010;
/// The write mask of FORMAT_EXT itself (bit 31, VIVS_PE_COLOR_FORMAT_FORMAT_EXT_MASK).
/// Never set: with it the PE keeps its old FORMAT_EXT. This backend set it in
/// place of bit 4 until gl_test 44, so every float target was drawn in
/// whatever format the PE held (#6).
pub const GC_PE_COLOR_FORMAT_FORMAT_EXT_MASK: u32 = 0x8000_0000;
pub const GC_PE_COLOR_STRIDE: u32 = 0x00001434;
pub const GC_PE_HDEPTH_CONTROL: u32 = 0x00001454;
pub const fn pe_pipe_color_addr(i: u32) -> u32 {
    0x00001460 + 4 * i
}
pub const fn pe_pipe_depth_addr(i: u32) -> u32 {
    0x00001480 + 4 * i
}
pub const GC_PE_STENCIL_CONFIG_EXT: u32 = 0x000014a0;
pub const fn pe_stencil_ref_back(x: u32) -> u32 {
    x & 0xff
}
pub const GC_PE_LOGIC_OP: u32 = 0x000014a4;
pub const fn pe_logic_op_op(x: u32) -> u32 {
    x & 0xf
}
pub const fn pe_logic_op_single_buffer(x: u32) -> u32 {
    (x & 0x3) << 8
}
/// Bits 26:24, unnamed; Mesa sets 5 for a 4x target on a SMALL_MSAA core
/// (etnaviv_state.c). Bit 27 is its write mask, left clear.
pub const fn pe_logic_op_unk24(x: u32) -> u32 {
    (x & 0x7) << 24
}
/// The PE encodes what it writes to RT0 as sRGB (and decodes the destination
/// of a blend), for an sRGB colour target: `VIVS_PE_LOGIC_OP_SRGB`, Mesa
/// 26.2.1 src/etnaviv/hw/state_3d.xml.h:1149, written alone as Mesa writes
/// it (etnaviv_state.c:326-327).
pub const GC_PE_LOGIC_OP_SRGB: u32 = 0x8000_0000;
/// The mask of [`GC_PE_LOGIC_OP_SRGB`] (`..._SRGB_MASK`, :1148). Never set:
/// with it the PE keeps its old sRGB bit, as with
/// [`GC_PE_COLOR_FORMAT_FORMAT_EXT_MASK`]. This backend set it beside the
/// bit until the i.MX8MP dEQP-GLES3 run at 9bc82915 (gc-srgb-target), so no
/// sRGB target was ever encoded.
pub const GC_PE_LOGIC_OP_SRGB_MASK: u32 = 0x4000_0000;
/// always set; blob value
pub const GC_PE_LOGIC_OP_BASE: u32 = 0x000e4000;
pub const GC_LOGIC_OP_COPY: u32 = 0x0000000c;
pub const fn pe_dither(i: u32) -> u32 {
    0x000014a8 + 4 * i
}
/// two halves: B, G
pub const GC_PE_ALPHA_COLOR_EXT0: u32 = 0x000014b0;
/// two halves: R, A
pub const GC_PE_ALPHA_COLOR_EXT1: u32 = 0x000014b4;
pub const GC_PE_STENCIL_CONFIG_EXT2: u32 = 0x000014b8;
pub const fn pe_stencil_mask_back(x: u32) -> u32 {
    x & 0xff
}
pub const fn pe_stencil_write_mask_back(x: u32) -> u32 {
    (x & 0xff) << 8
}
pub const GC_PE_MEM_CONFIG: u32 = 0x000014bc;
pub const GC_PE_HALTI4_UNK014C0: u32 = 0x000014c0;

// colour surface formats (PE_COLOR_FORMAT_FORMAT)
pub const GC_PE_FORMAT_R5G6B5: u32 = 0x4;
pub const GC_PE_FORMAT_X8R8G8B8: u32 = 0x5;
pub const GC_PE_FORMAT_A8R8G8B8: u32 = 0x6;
// the extended set (PE_COLOR_FORMAT_FORMAT_EXT with FORMAT_MASK)
pub const GC_PE_FORMAT_R16F: u32 = 0x11;
pub const GC_PE_FORMAT_A16B16G16R16F: u32 = 0x13;
pub const GC_PE_FORMAT_R32F: u32 = 0x14;
pub const GC_PE_FORMAT_G32R32F: u32 = 0x15;
// GL_RGB10_A2's 10/10/10/2 unorm word, R in the low 10 bits and A in the top
// 2 (GL's UNSIGNED_INT_2_10_10_10_REV layout, no R/B swap): Mesa's
// R10G10B10A2_UNORM row (etnaviv_format.c:167, `PE_FORMAT_A2B10G10R10`),
// state_3d.xml.h:102; an extended format (>= R16F, etnaviv_state.c:281-283)
// gated on HALTI0 (etnaviv_screen.c:510-512), which the GC7000UL has.
pub const GC_PE_FORMAT_A2B10G10R10: u32 = 0x16;
// the integer ones (ES 3.0 integer render targets), state_3d.xml.h:104-111.
// One format serves the signed and the unsigned layout; the fragment stage's
// output mode (PS_CONTROL_EXT) says which. No 32-bit-channel integer and no
// 128-bit format exists in the enum (state_3d.xml.h:89-113).
pub const GC_PE_FORMAT_R8I: u32 = 0x17;
pub const GC_PE_FORMAT_G8R8I: u32 = 0x18;
pub const GC_PE_FORMAT_A8B8G8R8I: u32 = 0x19;
pub const GC_PE_FORMAT_R16I: u32 = 0x1a;
pub const GC_PE_FORMAT_G16R16I: u32 = 0x1b;
pub const GC_PE_FORMAT_A16B16G16R16I: u32 = 0x1c;
pub const GC_PE_FORMAT_A2B10G10R10UI: u32 = 0x1e;

// depth formats (PE_DEPTH_CONFIG_DEPTH_FORMAT): D24S8 is the only one with
// stencil, and the one this backend allocates.
pub const GC_DEPTH_BITS_D24S8: u32 = 24;

// blend factors (PE_ALPHA_CONFIG)
pub const GC_BLEND_ZERO: u32 = 0x0;
pub const GC_BLEND_ONE: u32 = 0x1;
pub const GC_BLEND_SRC_COLOR: u32 = 0x2;
pub const GC_BLEND_ONE_MINUS_SRC_COLOR: u32 = 0x3;
pub const GC_BLEND_SRC_ALPHA: u32 = 0x4;
pub const GC_BLEND_ONE_MINUS_SRC_ALPHA: u32 = 0x5;
pub const GC_BLEND_DST_ALPHA: u32 = 0x6;
pub const GC_BLEND_ONE_MINUS_DST_ALPHA: u32 = 0x7;
pub const GC_BLEND_DST_COLOR: u32 = 0x8;
pub const GC_BLEND_ONE_MINUS_DST_COLOR: u32 = 0x9;
pub const GC_BLEND_SRC_ALPHA_SATURATE: u32 = 0xa;
pub const GC_BLEND_CONSTANT_ALPHA: u32 = 0xb;
pub const GC_BLEND_ONE_MINUS_CONSTANT_ALPHA: u32 = 0xc;
pub const GC_BLEND_CONSTANT_COLOR: u32 = 0xd;
pub const GC_BLEND_ONE_MINUS_CONSTANT_COLOR: u32 = 0xe;
// blend equations: the GL order (add, subtract, reverse subtract, min, max)
pub const GC_BLEND_EQ_ADD: u32 = 0x0;

// stencil operations (PE_STENCIL_OP)
pub const GC_STENCIL_OP_KEEP: u32 = 0x0;
pub const GC_STENCIL_OP_ZERO: u32 = 0x1;
pub const GC_STENCIL_OP_REPLACE: u32 = 0x2;
pub const GC_STENCIL_OP_INCR: u32 = 0x3;
pub const GC_STENCIL_OP_DECR: u32 = 0x4;
pub const GC_STENCIL_OP_INVERT: u32 = 0x5;
pub const GC_STENCIL_OP_INCR_WRAP: u32 = 0x6;
pub const GC_STENCIL_OP_DECR_WRAP: u32 = 0x7;

// ---- tile status (not used: no fast clear, no compression) --------------

pub const GC_TS_FLUSH_CACHE: u32 = 0x00001650;
pub const GC_TS_FLUSH: u32 = 0x00000001;
pub const GC_TS_MEM_CONFIG: u32 = 0x00001654;
pub const GC_TS_MEM_CONFIG_DEPTH_FAST_CLEAR: u32 = 0x0000_0001;
pub const GC_TS_MEM_CONFIG_COLOR_FAST_CLEAR: u32 = 0x0000_0002;
pub const GC_TS_MEM_CONFIG_DEPTH_16BPP: u32 = 0x0000_0008;
pub const GC_TS_MEM_CONFIG_DEPTH_AUTO_DISABLE: u32 = 0x0000_0010;
pub const GC_TS_MEM_CONFIG_COLOR_AUTO_DISABLE: u32 = 0x0000_0020;
pub const GC_TS_COLOR_STATUS_BASE: u32 = 0x0000_1658;
pub const GC_TS_COLOR_SURFACE_BASE: u32 = 0x0000_165c;
pub const GC_TS_COLOR_CLEAR_VALUE: u32 = 0x0000_1660;
pub const GC_TS_DEPTH_STATUS_BASE: u32 = 0x0000_1664;
pub const GC_TS_DEPTH_SURFACE_BASE: u32 = 0x0000_1668;
pub const GC_TS_DEPTH_CLEAR_VALUE: u32 = 0x0000_166c;
pub const GC_TS_DEPTH_AUTO_DISABLE_COUNT: u32 = 0x0000_1670;
pub const GC_TS_COLOR_AUTO_DISABLE_COUNT: u32 = 0x0000_1674;
pub const GC_TS_COLOR_CLEAR_VALUE_EXT: u32 = 0x0000_16bc;
/// TS_SAMPLER_CONFIG(i), _STATUS_BASE(i): the sampler's tile status.
pub const fn ts_sampler_config(i: u32) -> u32 {
    0x0000_1720 + 4 * i
}
pub const fn ts_sampler_status_base(i: u32) -> u32 {
    0x0000_1740 + 4 * i
}
pub const GC_TS_SAMPLER_CONFIG_ENABLE: u32 = 0x0000_0001;
/// PE_MEM_CONFIG: the colour / depth surface is read through its tile status.
pub const fn pe_mem_config_color_ts_mode(x: u32) -> u32 {
    (x & 1) << 24
}
pub const fn pe_mem_config_depth_ts_mode(x: u32) -> u32 {
    (x & 1) << 26
}

// ---- global -------------------------------------------------------------

pub const GC_GL_PIPE_SELECT: u32 = 0x00003800;
pub const GC_PIPE_3D: u32 = 0x00000000;
pub const GC_GL_EVENT: u32 = 0x00003804;
pub const GC_GL_SEMAPHORE_TOKEN: u32 = 0x00003808;
/// unused: the FE stalls itself
pub const GC_GL_STALL_TOKEN: u32 = 0x00003c00;
pub const GC_GL_FLUSH_CACHE: u32 = 0x0000380c;
pub const GC_FLUSH_DEPTH: u32 = 0x00000001;
pub const GC_FLUSH_COLOR: u32 = 0x00000002;
pub const GC_FLUSH_TEXTURE: u32 = 0x00000004;
pub const GC_FLUSH_TEXTUREVS: u32 = 0x00000010;
pub const GC_FLUSH_SHADER_L1: u32 = 0x00000020;
/// the two descriptor-cache bits
pub const GC_FLUSH_DESCRIPTOR: u32 = 0x00003000;
pub const GC_GL_MULTI_SAMPLE_CONFIG: u32 = 0x00003818;
pub const GC_MSAA_SAMPLES_NONE: u32 = 0x00000000;
pub const GC_MSAA_SAMPLES_4X: u32 = 0x00000002;
pub const fn msaa_enables(x: u32) -> u32 {
    (x & 0xf) << 4
}
pub const GC_GL_VARYING_TOTAL_COMPONENTS: u32 = 0x0000381c;
/// Where the pixel engine stores its running sample count (64 bits) when
/// `GC_GL_OCCLUSION_QUERY_CONTROL` is written: Mesa's state.xml.h
/// VIVS_GL_OCCLUSION_QUERY_ADDR (vendored at driver/src/vivante/hw/state.xml.h),
/// written by etnaviv_query_acc_occlusion.c's resume.
pub const GC_GL_OCCLUSION_QUERY_ADDR: u32 = 0x00003824;
/// Writing it makes the pixel engine store the count at the address above
/// (VIVS_GL_OCCLUSION_QUERY_CONTROL, etnaviv's suspend).
pub const GC_GL_OCCLUSION_QUERY_CONTROL: u32 = 0x00003830;
/// What etnaviv writes there: "the value used by the blob - but any random
/// value will work" (etnaviv_query_acc_occlusion.c, occlusion_suspend).
pub const GC_OQ_CONTROL_VALUE: u32 = 0x01df5e76;
pub const GC_GL_API_MODE: u32 = 0x0000384c;
pub const GC_API_MODE_OPENGL: u32 = 0x00000000;
pub const GC_GL_BUG_FIXES: u32 = 0x00003860;
pub const GC_GL_HALTI5_SH_SPECIALS: u32 = 0x00003888;
pub const GC_SH_SPECIALS_BASE: u32 = 0x7f7f0000;
pub const fn sh_specials_vs_psize_out(x: u32) -> u32 {
    x & 0x7f
}
pub const fn sh_specials_ps_pcoord_in(x: u32) -> u32 {
    (x & 0x7f) << 8
}
pub const GC_SH_SPECIALS_NO_PCOORD: u32 = 0x7f;
// two bits per varying component, sixteen components per word: what the
// rasteriser puts there (Mesa's state.xml.h VIVS_GL_VARYING_COMPONENT_USE,
// ..._USE2, ..._USE3; etnaviv_emit.c writes all four)
pub const GC_GL_VARYING_COMPONENT_USE0: u32 = 0x00003828;
pub const GC_GL_VARYING_COMPONENT_USE1: u32 = 0x0000382c;
pub const GC_GL_VARYING_COMPONENT_USE2: u32 = 0x00003838;
pub const GC_GL_VARYING_COMPONENT_USE3: u32 = 0x00003854;
pub const GC_VARYING_COMPONENT_USE_GENERIC: u32 = 0;
pub const GC_VARYING_COMPONENT_USE_POINTCOORD_X: u32 = 2;
pub const GC_VARYING_COMPONENT_USE_POINTCOORD_Y: u32 = 3;
// four bits per varying component: its interpolation mode
pub const fn gl_halti5_shader_attributes(i: u32) -> u32 {
    0x000038c0 + 4 * i
}
pub const GC_INTERP_SMOOTH: u32 = 0;
pub const GC_INTERP_NONPERSPECTIVE: u32 = 1;
pub const GC_INTERP_FLAT: u32 = 2;

// ---- texture descriptors (HALTI5) ---------------------------------------

pub const GC_NTE_DESCRIPTOR_CONTROL: u32 = 0x00014c40;
pub const GC_NTE_DESCRIPTOR_ENABLE: u32 = 0x00000001;
pub const GC_NTE_DESCRIPTOR_FLUSH: u32 = 0x00014c44;
pub const GC_NTE_DESCRIPTOR_INVALIDATE: u32 = 0x00014c48;
pub const GC_NTE_INVALIDATE_UNK29: u32 = 0x20000000;
pub const fn nte_invalidate_idx(x: u32) -> u32 {
    x & 0x3f
}
pub const fn nte_descriptor_addr(i: u32) -> u32 {
    0x00015c00 + 4 * i
}
pub const fn nte_descriptor_tx_ctrl(i: u32) -> u32 {
    0x00015e00 + 4 * i
}
pub const fn nte_descriptor_samp_ctrl0(i: u32) -> u32 {
    0x00016c00 + 4 * i
}
pub const fn samp_uwrap(x: u32) -> u32 {
    x & 0x7
}
pub const fn samp_vwrap(x: u32) -> u32 {
    (x & 0x7) << 3
}
pub const fn samp_wwrap(x: u32) -> u32 {
    (x & 0x7) << 6
}
pub const fn samp_min(x: u32) -> u32 {
    (x & 0x3) << 9
}
pub const fn samp_mip(x: u32) -> u32 {
    (x & 0x3) << 11
}
pub const fn samp_mag(x: u32) -> u32 {
    (x & 0x3) << 13
}
/// The texture engine compares the look-up's reference with the texel
/// (`VIVS_NTE_DESCRIPTOR_SAMP_CTRL0_COMPARE_ENABLE`, Mesa 26.2.1
/// src/etnaviv/hw/state_3d.xml.h:1974; set from the sampler's compare mode,
/// etnaviv_texture_desc.c:112). docs/notes/gc-shadow-compare.md 4.1.
pub const GC_SAMP_COMPARE_ENABLE: u32 = 0x00020000;
/// SAMP_CTRL0 `COMPARE_FUNC`, bits 18-20 (state_3d.xml.h:1975-1977), a
/// `TEXTURE_COMPARE_FUNC_*` value ([`GC_COMPARE_FUNC`]).
pub const fn samp_compare_func(x: u32) -> u32 {
    (x & 0x7) << 18
}
/// The hardware's compare function for `GlesTextureBind::compare_op & 7`
/// (GL's function less GL_NEVER: 0 NEVER, 1 LESS, 2 EQUAL, 3 LEQUAL,
/// 4 GREATER, 5 NOTEQUAL, 6 GEQUAL, 7 ALWAYS), by name as Mesa's
/// `translate_texture_compare` maps it (etnaviv_translate.h:549-571) onto
/// `TEXTURE_COMPARE_FUNC_*` (common_3d.xml.h:132-139: LEQUAL 0, GEQUAL 1,
/// LESS 2, GREATER 3, EQUAL 4, NOTEQUAL 5, ALWAYS 6, NEVER 7).
pub const GC_COMPARE_FUNC: [u32; 8] = [7, 2, 4, 0, 3, 5, 1, 6];
pub const GC_SAMP_CTRL0_UNK21: u32 = 0x00200000;
pub const GC_SAMP_INT_FILTER: u32 = 0x00800000;
pub const fn nte_descriptor_samp_ctrl1(i: u32) -> u32 {
    0x00016e00 + 4 * i
}
pub const GC_SAMP_CTRL1_UNK1: u32 = 0x00000002;
/// The sampler decodes sRGB red, green and blue to linear before it filters
/// (`VIVS_NTE_DESCRIPTOR_SAMP_CTRL1_SRGB`, Mesa 26.2.1
/// src/etnaviv/hw/state_3d.xml.h:1984; set for an sRGB view,
/// etnaviv_texture_desc.c:246-247).
pub const GC_SAMP_CTRL1_SRGB: u32 = 0x00000004;
pub const fn nte_descriptor_samp_lod_minmax(i: u32) -> u32 {
    0x00017000 + 4 * i
}
// The LOD range is 5.8 fixed point; 0xfff is the largest it holds, which is
// what GL_TEXTURE_MAX_LOD's default of 1000 saturates to.
pub const GC_SAMP_LOD_FP58_MAX: u32 = 0xfff;
pub const fn samp_lod_max(x: u32) -> u32 {
    x & 0xffff
}
pub const fn samp_lod_min(x: u32) -> u32 {
    (x & 0xffff) << 16
}
pub const fn nte_descriptor_samp_lod_bias(i: u32) -> u32 {
    0x00017200 + 4 * i
}
pub const fn nte_descriptor_samp_anisotropy(i: u32) -> u32 {
    0x00017400 + 4 * i
}

// filters (sampler MIN/MAG/MIP)
pub const GC_TEX_FILTER_NONE: u32 = 0;
pub const GC_TEX_FILTER_NEAREST: u32 = 1;
pub const GC_TEX_FILTER_LINEAR: u32 = 2;
// wrap modes
pub const GC_TEX_WRAP_REPEAT: u32 = 0;
pub const GC_TEX_WRAP_MIRROR_REPEAT: u32 = 1;
pub const GC_TEX_WRAP_CLAMP_TO_EDGE: u32 = 2;

// One texture descriptor: 256 bytes in GPU memory, addressed by
// NTE_DESCRIPTOR_ADDR. Only the words this backend writes are named.
pub const GC_TEXDESC_BYTES: usize = 256;
/// 16 mip addresses, the first at the descriptor's offset 0
pub const fn texdesc_lod_addr(lod: u32) -> u32 {
    4 * lod
}
// Each of those levels is fetched from a 64-byte boundary; Mesa aligns its own
// levels to ETNA_PE_ALIGNMENT, which is the same 64, for the same reason.
pub const GC_TEXDESC_LOD_ALIGN: usize = 64;
pub const GC_TEXDESC_CONFIG0: u32 = 0x40;
pub const fn texdesc_type(x: u32) -> u32 {
    x & 0x7
}
pub const fn texdesc_format(x: u32) -> u32 {
    (x & 0x1f) << 13
}
pub const fn texdesc_addressing_mode(x: u32) -> u32 {
    (x & 0x3) << 20
}
pub const GC_TEX_ADDRESSING_TILED: u32 = 0;
pub const GC_TEX_ADDRESSING_LINEAR: u32 = 3;
pub const GC_TEX_TYPE_2D: u32 = 2;
pub const GC_TEX_TYPE_3D: u32 = 3;
pub const GC_TEX_TYPE_CUBE_MAP: u32 = 5;
pub const GC_TEXDESC_SIZE: u32 = 0x44;
pub const fn texdesc_size_width(x: u32) -> u32 {
    x & 0xffff
}
pub const fn texdesc_size_height(x: u32) -> u32 {
    (x & 0xffff) << 16
}
pub const GC_TEXDESC_LINEAR_STRIDE: u32 = 0x48;
pub const GC_TEXDESC_CONFIG1: u32 = 0x4c;
pub const fn texdesc_format_ext(x: u32) -> u32 {
    x & 0x3f
}
pub const fn texdesc_swizzle_r(x: u32) -> u32 {
    (x & 0x7) << 8
}
pub const fn texdesc_swizzle_g(x: u32) -> u32 {
    (x & 0x7) << 12
}
pub const fn texdesc_swizzle_b(x: u32) -> u32 {
    (x & 0x7) << 16
}
pub const fn texdesc_swizzle_a(x: u32) -> u32 {
    (x & 0x7) << 20
}
pub const fn texdesc_halign(x: u32) -> u32 {
    (x & 0x7) << 26
}
/// HALIGN values (common_3d.xml.h TEXTURE_HALIGN_*): a TILED texture's rows
/// padded to 4 texels, or to 16 for the resolve engine.
pub const GC_TEXTURE_HALIGN_FOUR: u32 = 0;
pub const GC_TEXTURE_HALIGN_SIXTEEN: u32 = 1;
pub const GC_TEXTURE_HALIGN_SUPER_TILED: u32 = 2;
/// CONFIG1: the layers are an array, not the slices of a volume.
pub const GC_TEXDESC_TEXTURE_ARRAY: u32 = 0x0100_0000;
/// CONFIG1: a cube map filters seamlessly across face edges (ES 3.0 3.8.11
/// requires it): state_3d.xml.h VIVS_TE_SAMPLER_CONFIG1_SEAMLESS_CUBE_MAP /
/// Mesa texdesc_3d.xml.h TE_SAMPLER_CONFIG1_SEAMLESS_CUBE_MAP, supported by
/// the GC7000UL (chipMinorFeatures2_SEAMLESS_CUBE_MAP, common.xml.h).
pub const GC_TEXDESC_SEAMLESS_CUBE_MAP: u32 = 0x0200_0000;
pub const GC_TEXDESC_CONFIG2: u32 = 0x6c;
/// always set; blob value
pub const GC_TEXDESC_CONFIG2_BASE: u32 = 0x00030000;
/// CONFIG2: the texels of an integer format are signed 8- or 16-bit
/// channels, sign-extended (common_3d.xml.h TE_SAMPLER_CONFIG2_SIGNED_INT8 /
/// SIGNED_INT16; Mesa 26.2.1 etnaviv_texture_desc.c:187-189 sets them for a
/// pure signed-integer format of that channel width).
pub const GC_TEXDESC_CONFIG2_SIGNED_INT8: u32 = 0x00040000;
pub const GC_TEXDESC_CONFIG2_SIGNED_INT16: u32 = 0x00080000;
pub const GC_TEXDESC_BASELOD: u32 = 0x68;
pub const fn texdesc_baselod_base(x: u32) -> u32 {
    x & 0xf
}
pub const fn texdesc_baselod_max(x: u32) -> u32 {
    (x & 0xf) << 8
}
pub const GC_TEXDESC_LOG_SIZE_EXT: u32 = 0x74;
pub const fn texdesc_log_width(x: u32) -> u32 {
    x & 0xffff
}
pub const fn texdesc_log_height(x: u32) -> u32 {
    (x & 0xffff) << 16
}
pub const GC_TEXDESC_VOLUME: u32 = 0x78;
pub const GC_TEXDESC_SLICE: u32 = 0x7c;
pub const GC_TEXDESC_3D_CONFIG: u32 = 0x84;
pub const fn texdesc_3d_depth(x: u32) -> u32 {
    x & 0x3fff
}

// texel formats (TEXDESC_CONFIG0_FORMAT)
//
// Citations: `F` is Mesa 26.2.1 src/gallium/drivers/etnaviv/etnaviv_format.c
// (the etnaviv driver is not under third_party/; it is read from the same
// tag, commit da14d65e4499e66468094be52bff9ea0915a695e), `X` is
// src/etnaviv/hw/common_3d.xml.h. The `mesa_header` test below checks every
// value against driver/src/vivante/hw/common_3d.xml.h (X plus one SPDX line,
// so its line numbers are X's plus one).
/* one and two bytes a texel (Mesa etnaviv_format.c: A8_UNORM, L8_UNORM,
 * L8A8_UNORM; common_3d.xml.h TEXTURE_FORMAT_*), sampled as (0,0,0,A),
 * (L,L,L,1) and (L,L,L,A) with no swizzle */
/// Mesa X:44, F:95
pub const GC_TEX_FORMAT_A8: u32 = 0x01;
/// Also Mesa's R8_UNORM texture word (F:88, `VT(R8_UNORM, UNSIGNED_BYTE, L8, R8)`).
/// Mesa X:45, F:96
pub const GC_TEX_FORMAT_L8: u32 = 0x02;
/// Mesa X:47, F:111
pub const GC_TEX_FORMAT_A8L8: u32 = 0x04;
/// Mesa X:50, F:155
pub const GC_TEX_FORMAT_A8R8G8B8: u32 = 0x07;
/// Mesa X:51, F:165
pub const GC_TEX_FORMAT_X8R8G8B8: u32 = 0x08;
/// Mesa X:52, F:421
pub const GC_TEX_FORMAT_A8B8G8R8: u32 = 0x09;
/// Mesa X:53, F:422
pub const GC_TEX_FORMAT_X8B8G8R8: u32 = 0x0a;
/// Mesa X:54, F:114
pub const GC_TEX_FORMAT_R5G6B5: u32 = 0x0b;
/// `TEXTURE_FORMAT_D24X8` (etnaviv_format.c:179-180 for X8Z24_UNORM and
/// S8_UINT_Z24_UNORM): a CONFIG0 format, the one an owned depth texture's
/// D24S8 words are sampled as (owned_desc.rs).
/// Mesa X:60, F:179
pub const GC_TEX_FORMAT_D24X8: u32 = 0x11;
/// R9G9B9E5_FLOAT (Mesa etnaviv_format.c:186): a CONFIG0 format, not an
/// extended one.
/// Mesa X:64, F:186
pub const GC_TEX_FORMAT_E5B9G9R9: u32 = 0x1d;
/// ETC1_RGB8 (Mesa etnaviv_format.c:237, `_T(ETC1_RGB8, ETC1, NONE)`): a
/// CONFIG0 format. ETC2_RGB8 is not this one, see `GC_TEX_FORMAT_EXT_NONE`.
/// Mesa X:65, F:237
pub const GC_TEX_FORMAT_ETC1: u32 = 0x1e;
// the extended set (TEXDESC_CONFIG1_FORMAT_EXT, with CONFIG0 format 0). Mesa
// writes these as `TEXTURE_FORMAT_EXT_x | EXT_FORMAT`; EXT_FORMAT is bit 31
// of its table word (etnaviv_format.h:35), the CONFIG0 field is then 0.
/// ETC2_RGB8 (Mesa etnaviv_format.c:244): "Extd. format NONE doubles as
/// ETC2_RGB8", so ETC2_RGB8 (and ETC2_SRGB8, which util_format_linear maps
/// to it) is EXT field 0 with CONFIG0 0, not TEXTURE_FORMAT_ETC1.
/// Mesa X:66, F:244
pub const GC_TEX_FORMAT_EXT_NONE: u32 = 0x00;
/// Mesa X:67, F:245
pub const GC_TEX_FORMAT_EXT_RGB8_PUNCHTHROUGH_ALPHA1_ETC2: u32 = 0x01;
/// Mesa X:68, F:246
pub const GC_TEX_FORMAT_EXT_RGBA8_ETC2_EAC: u32 = 0x02;
/// ETC2 R11 / RG11 (Mesa etnaviv_format.c:247-250). The signed one-channel
/// word is 0x0d, not next to the other three.
/// Mesa X:69, F:247
pub const GC_TEX_FORMAT_EXT_R11_EAC: u32 = 0x03;
/// Mesa X:70, F:249
pub const GC_TEX_FORMAT_EXT_RG11_EAC: u32 = 0x04;
/// Mesa X:71, F:250
pub const GC_TEX_FORMAT_EXT_SIGNED_RG11_EAC: u32 = 0x05;
/// Mesa X:79, F:248
pub const GC_TEX_FORMAT_EXT_SIGNED_R11_EAC: u32 = 0x0d;
/// R8G8_UNORM (Mesa etnaviv_format.c:118).
/// Mesa X:72, F:118
pub const GC_TEX_FORMAT_EXT_G8R8: u32 = 0x06;
/// Mesa X:73, F:106
pub const GC_TEX_FORMAT_EXT_R16F: u32 = 0x07;
/// R16G16_FLOAT (Mesa etnaviv_format.c:151).
/// Mesa X:74, F:151
pub const GC_TEX_FORMAT_EXT_G16R16F: u32 = 0x08;
/// Mesa X:75, F:205
pub const GC_TEX_FORMAT_EXT_A16B16G16R16F: u32 = 0x09;
/// Mesa X:76, F:140
pub const GC_TEX_FORMAT_EXT_R32F: u32 = 0x0a;
/// R32G32_FLOAT (Mesa etnaviv_format.c:213). Also the word of Mesa's
/// R32G32_SINT/UINT rows before the HALTI5 override (F:209-210) and the
/// plane format of the emulated 128-bit R32G32B32A32_FLOAT (F:233): the
/// G32R32 plane of a 128-bit class, two of which Mesa samples for RGBA32F
/// (docs/notes/gc-128bit-texture-sampling.md). The RGBA32UI / RGBA32I plane
/// is GC_TEX_FORMAT_EXT_G32R32I below.
/// Mesa X:77, F:213
pub const GC_TEX_FORMAT_EXT_G32R32F: u32 = 0x0b;
/* the ES 3.0 classes (docs/es3/gc-formats.md section 2; Mesa
 * etnaviv_format.c rows cited there) */
/// Mesa X:78, F:168
pub const GC_TEX_FORMAT_EXT_A2B10G10R10: u32 = 0x0c;
/// R8_SNORM (Mesa etnaviv_format.c:89), R8G8_SNORM (F:119), R8G8B8X8_SNORM
/// (F:158), R8G8B8A8_SNORM (F:156).
/// Mesa X:80, F:89
pub const GC_TEX_FORMAT_EXT_R8_SNORM: u32 = 0x0e;
/// Mesa X:81, F:119
pub const GC_TEX_FORMAT_EXT_G8R8_SNORM: u32 = 0x0f;
/// Mesa X:82, F:158
pub const GC_TEX_FORMAT_EXT_X8B8G8R8_SNORM: u32 = 0x10;
/// Mesa X:83, F:156
pub const GC_TEX_FORMAT_EXT_A8B8G8R8_SNORM: u32 = 0x11;
/// R8_UINT / R8_SINT (Mesa etnaviv_format.c:90-91) and R8G8_UINT / SINT
/// (F:120-121): one word for both signednesses.
/// Mesa X:85, F:90
pub const GC_TEX_FORMAT_EXT_R8I: u32 = 0x15;
/// Mesa X:86, F:120
pub const GC_TEX_FORMAT_EXT_G8R8I: u32 = 0x16;
/// Mesa X:87, F:159
pub const GC_TEX_FORMAT_EXT_A8B8G8R8I: u32 = 0x17;
/// R16_UINT / SINT (Mesa etnaviv_format.c:102-103) and R16G16_UINT / SINT
/// (F:147-148).
/// Mesa X:88, F:102
pub const GC_TEX_FORMAT_EXT_R16I: u32 = 0x18;
/// Mesa X:89, F:147
pub const GC_TEX_FORMAT_EXT_G16R16I: u32 = 0x19;
/// Mesa X:90, F:201
pub const GC_TEX_FORMAT_EXT_A16B16G16R16I: u32 = 0x1a;
/// Mesa X:91, F:187
pub const GC_TEX_FORMAT_EXT_B10G11R11F: u32 = 0x1b;
/// Mesa X:92, F:170
pub const GC_TEX_FORMAT_EXT_A2B10G10R10UI: u32 = 0x1c;
/// Mesa does not sample R8_UNORM with it (etnaviv_format.c:88 uses CONFIG0
/// L8); the word exists in the header (X:93) and no etnaviv_format.c row
/// names it.
/// Mesa X:93
pub const GC_TEX_FORMAT_EXT_R8: u32 = 0x21;
/// R32_SINT / R32_UINT (Mesa etnaviv_format.c:287-288): on HALTI5 and up
/// (the GC7000UL is HALTI5) translate_texture_format replaces the table's
/// EXT_R32F row (F:136-137) with this word.
/// Mesa X:95, F:288
pub const GC_TEX_FORMAT_EXT_R32I: u32 = 0x23;
/// R32G32_SINT / R32G32_UINT (Mesa etnaviv_format.c:289-290, the same HALTI5
/// override of the EXT_G32R32F rows at F:209-210). Mesa's emulated
/// R32G32B32A32_SINT/UINT rows (F:229-230) carry this word with G32R32F as
/// the render format.
/// Mesa X:96, F:290
pub const GC_TEX_FORMAT_EXT_G32R32I: u32 = 0x24;
// swizzles
pub const GC_SWIZZLE_R: u32 = 0;
pub const GC_SWIZZLE_G: u32 = 1;
pub const GC_SWIZZLE_B: u32 = 2;
pub const GC_SWIZZLE_A: u32 = 3;
pub const GC_SWIZZLE_0: u32 = 4;
pub const GC_SWIZZLE_1: u32 = 5;

// ---- the unified constant register file (HALTI5) ------------------------

/// the vertex stage's window
pub const GC_SH_HALTI5_UNIFORMS_VS: u32 = 0x00034000;
/// the fragment stage's window
pub const GC_SH_HALTI5_UNIFORMS_PS: u32 = 0x00036000;
/// vec4 registers, both stages
pub const GC_NUM_CONSTANTS: u32 = 320;

/* ---- multisampling: the sample positions the rasteriser needs ----------- *
 *
 * The values are the blob's, by way of Mesa; nothing is known about the
 * encoding beyond that 4x wants these sixteen words. */
pub const GC_RA_MULTISAMPLE_UNK00E04: u32 = 0x00000e04;
pub const fn ra_multisample_unk00e10(i: u32) -> u32 {
    0x00000e10 + 4 * i
}
pub const fn ra_centroid_table(i: u32) -> u32 {
    0x00000e40 + 4 * i
}

/* ---- the resolve engine ------------------------------------------------- *
 *
 * A separate block from the 3D pipe, driven by the same command stream: load
 * its registers, write GC_RS_KICKER, and it copies a rectangle. With
 * DOWNSAMPLE_X and DOWNSAMPLE_Y it averages each 2x2 group as it goes, which
 * is how a 4x multisampled surface becomes a single-sampled one here.
 *
 * The width must be a multiple of 16. Mesa calls abort() otherwise, with the
 * comment that the hardware scribbles over memory or hangs. */
pub const GC_RS_KICKER: u32 = 0x00001600;
/// any write kicks; the blob's
pub const GC_RS_KICKER_VALUE: u32 = 0xbeeb_beeb;
pub const GC_RS_CONFIG: u32 = 0x00001604;
pub const fn rs_source_format(x: u32) -> u32 {
    x & 0x1f
}
pub const GC_RS_DOWNSAMPLE_X: u32 = 0x00000020;
pub const GC_RS_DOWNSAMPLE_Y: u32 = 0x00000040;
pub const GC_RS_SOURCE_TILED: u32 = 0x00000080;
pub const fn rs_dest_format(x: u32) -> u32 {
    (x & 0x1f) << 8
}
pub const GC_RS_DEST_TILED: u32 = 0x00004000;
pub const GC_RS_SWAP_RB: u32 = 0x2000_0000;
/// Copy with the rows reversed (etnaviv state_3d.xml.h: VIVS_RS_CONFIG_FLIP).
/// Wired but never set by etnaviv; used only by the flip study.
pub const GC_RS_CONFIG_FLIP: u32 = 0x4000_0000;
pub const GC_RS_FLIP: u32 = 0x4000_0000;
pub const GC_RS_SOURCE_ADDR: u32 = 0x00001608;
pub const GC_RS_SOURCE_STRIDE: u32 = 0x0000160c;
/// A tiled source (etnaviv state_3d.xml.h: VIVS_RS_SOURCE_STRIDE_TILING).
pub const GC_RS_SOURCE_STRIDE_TILING: u32 = 0x8000_0000;
/// A supertiled source on a CACHE128B256BPERLINE core (VIVS_RS_SOURCE_STRIDE_SUPER_TILED_NEW).
pub const GC_RS_SOURCE_STRIDE_SUPER_TILED_NEW: u32 = 0x0800_0000;
pub const GC_RS_DEST_ADDR: u32 = 0x00001610;
pub const GC_RS_DEST_STRIDE: u32 = 0x00001614;
pub const GC_RS_WINDOW_SIZE: u32 = 0x00001620;
pub const fn rs_window_width(x: u32) -> u32 {
    x & 0xffff
}
pub const fn rs_window_height(x: u32) -> u32 {
    (x & 0xffff) << 16
}
pub const fn rs_dither(i: u32) -> u32 {
    0x00001630 + 4 * i
}
pub const GC_RS_CLEAR_CONTROL: u32 = 0x0000163c;
/* state_3d.xml.h VIVS_RS_CLEAR_CONTROL_BITS(0xffff), _MODE_ENABLED1 */
pub const GC_RS_CLEAR_CONTROL_BITS_ALL: u32 = 0x0000_ffff;
pub const GC_RS_CLEAR_CONTROL_MODE_ENABLED1: u32 = 0x0001_0000;
pub const fn rs_fill_value(i: u32) -> u32 {
    0x00001640 + 4 * i
}
pub const GC_RS_EXTRA_CONFIG: u32 = 0x000016a0;
/// RS_EXTRA_CONFIG TS_MODE: the source is read through its tile status.
pub const fn rs_extra_ts_mode(x: u32) -> u32 {
    (x & 1) << 24
}
pub const GC_RS_KICKER_INPLACE: u32 = 0x000016b0;
/// A tiled destination (VIVS_RS_DEST_STRIDE_TILING / _SUPER_TILED_NEW).
pub const GC_RS_DEST_STRIDE_TILING: u32 = 0x8000_0000;
pub const GC_RS_DEST_STRIDE_SUPER_TILED_NEW: u32 = 0x0800_0000;
/// CLEAR_CONTROL BITS(x): which bytes of the fill word the clear writes.
pub const fn rs_clear_bits(x: u32) -> u32 {
    x & 0xffff
}
pub const fn rs_extra_aa(x: u32) -> u32 {
    x & 0x3
}
pub const GC_RS_SINGLE_BUFFER: u32 = 0x000016b8;
pub const GC_RS_SINGLE_BUFFER_ENABLE: u32 = 0x00000001;
pub const fn rs_pipe_source_addr(i: u32) -> u32 {
    0x000016c0 + 4 * i
}
pub const fn rs_pipe_dest_addr(i: u32) -> u32 {
    0x000016e0 + 4 * i
}
pub const fn rs_pipe_offset(i: u32) -> u32 {
    0x00001700 + 4 * i
}

/// RS surface formats; the same names the pixel engine uses, different codes.
pub const GC_RS_FORMAT_A4R4G4B4: u32 = 0x00000001;
pub const GC_RS_FORMAT_R5G6B5: u32 = 0x00000004;
pub const GC_RS_FORMAT_X8R8G8B8: u32 = 0x00000005;
pub const GC_RS_FORMAT_A8R8G8B8: u32 = 0x00000006;

/// TX_CTRL of a sampler descriptor (VIVS_NTE_DESCRIPTOR_TX_CTRL): the tile
/// status of the sampled surface.
pub const GC_TX_CTRL_TS_ENABLE: u32 = 0x0000_0002;
pub const fn tx_ctrl_ts_mode(x: u32) -> u32 {
    x & 1
}
pub const fn tx_ctrl_ts_index(x: u32) -> u32 {
    (x & 7) << 2
}

#[cfg(test)]
mod mesa_header {
    //! Every `GC_TEX_FORMAT_*` const is checked against the TEXTURE_FORMAT
    //! #define of Mesa 26.2.1's etnaviv hw/common_3d.xml.h.
    //! third_party/mesa-26.2.1 does not vendor etnaviv, so the reference is
    //! the copy the driver is written from,
    //! driver/src/vivante/hw/common_3d.xml.h (the same header plus an SPDX
    //! line).
    use std::collections::HashMap;

    fn header() -> HashMap<String, u32> {
        let text = include_str!("../../driver/src/vivante/hw/common_3d.xml.h");
        let mut defs = HashMap::new();
        for line in text.lines() {
            let mut it = line.split_whitespace();
            if it.next() != Some("#define") {
                continue;
            }
            let (Some(name), Some(val)) = (it.next(), it.next()) else {
                continue;
            };
            if let (Some(n), Some(hex)) = (name.strip_prefix("TEXTURE_FORMAT_"), val.strip_prefix("0x")) {
                defs.insert(n.to_string(), u32::from_str_radix(hex, 16).expect("hex"));
            }
        }
        defs
    }

    #[test]
    fn tex_format_consts_match_mesa() {
        let defs = header();
        let mut n = 0;
        for line in include_str!("regs.rs").lines() {
            let Some(rest) = line.strip_prefix("pub const GC_TEX_FORMAT_") else {
                continue;
            };
            let (name, rest) = rest.split_once(':').expect("const name");
            let val = rest
                .split_once("= 0x")
                .and_then(|(_, v)| v.split_once(';'))
                .map(|(v, _)| u32::from_str_radix(v, 16).expect("hex"))
                .expect("const value");
            let want = defs.get(name).unwrap_or_else(|| panic!("TEXTURE_FORMAT_{name} is not in Mesa's header"));
            assert_eq!(val, *want, "GC_TEX_FORMAT_{name}");
            n += 1;
        }
        assert!(n >= 39, "only {n} GC_TEX_FORMAT_* consts found");
    }

    /// Every tile-status, resolve-engine and sampler-TS constant of this
    /// file, and the supertiled bits of RT 1..7, against its define in
    /// driver/src/vivante/hw/state_3d.xml.h.
    #[test]
    fn ts_rs_consts_match_state_3d() {
        let text = include_str!("../../driver/src/vivante/hw/state_3d.xml.h");
        let mut defs: HashMap<String, u32> = HashMap::new();
        for line in text.lines() {
            let mut it = line.split_whitespace();
            if it.next() != Some("#define") {
                continue;
            }
            let (Some(name), Some(val)) = (it.next(), it.next()) else {
                continue;
            };
            if let Some(hex) = val.strip_prefix("0x") {
                if let Ok(v) = u32::from_str_radix(hex, 16) {
                    defs.insert(name.to_string(), v);
                }
            }
        }
        use super::*;
        let consts: &[(&str, u32)] = &[
            ("RT_CONFIG_SUPER_TILED", GC_RT_CONFIG_SUPER_TILED),
            ("RT_CONFIG_SUPER_TILED_NEW", GC_RT_CONFIG_SUPER_TILED_NEW),
            ("VIVS_TS_MEM_CONFIG_DEPTH_FAST_CLEAR", GC_TS_MEM_CONFIG_DEPTH_FAST_CLEAR),
            ("VIVS_TS_MEM_CONFIG_COLOR_FAST_CLEAR", GC_TS_MEM_CONFIG_COLOR_FAST_CLEAR),
            ("VIVS_TS_MEM_CONFIG_DEPTH_16BPP", GC_TS_MEM_CONFIG_DEPTH_16BPP),
            ("VIVS_TS_MEM_CONFIG_DEPTH_AUTO_DISABLE", GC_TS_MEM_CONFIG_DEPTH_AUTO_DISABLE),
            ("VIVS_TS_MEM_CONFIG_COLOR_AUTO_DISABLE", GC_TS_MEM_CONFIG_COLOR_AUTO_DISABLE),
            ("VIVS_TS_COLOR_STATUS_BASE", GC_TS_COLOR_STATUS_BASE),
            ("VIVS_TS_COLOR_SURFACE_BASE", GC_TS_COLOR_SURFACE_BASE),
            ("VIVS_TS_COLOR_CLEAR_VALUE", GC_TS_COLOR_CLEAR_VALUE),
            ("VIVS_TS_DEPTH_STATUS_BASE", GC_TS_DEPTH_STATUS_BASE),
            ("VIVS_TS_DEPTH_SURFACE_BASE", GC_TS_DEPTH_SURFACE_BASE),
            ("VIVS_TS_DEPTH_CLEAR_VALUE", GC_TS_DEPTH_CLEAR_VALUE),
            ("VIVS_TS_DEPTH_AUTO_DISABLE_COUNT", GC_TS_DEPTH_AUTO_DISABLE_COUNT),
            ("VIVS_TS_COLOR_AUTO_DISABLE_COUNT", GC_TS_COLOR_AUTO_DISABLE_COUNT),
            ("VIVS_TS_COLOR_CLEAR_VALUE_EXT", GC_TS_COLOR_CLEAR_VALUE_EXT),
            ("VIVS_TS_SAMPLER_CONFIG_ENABLE", GC_TS_SAMPLER_CONFIG_ENABLE),
            ("VIVS_RS_KICKER_INPLACE", GC_RS_KICKER_INPLACE),
            ("VIVS_RS_DEST_STRIDE_TILING", GC_RS_DEST_STRIDE_TILING),
            ("VIVS_RS_DEST_STRIDE_SUPER_TILED_NEW", GC_RS_DEST_STRIDE_SUPER_TILED_NEW),
            ("VIVS_RS_CLEAR_CONTROL_MODE_ENABLED1", GC_RS_CLEAR_CONTROL_MODE_ENABLED1),
            ("VIVS_RS_CLEAR_CONTROL_BITS__MASK", rs_clear_bits(u32::MAX)),
            ("VIVS_RS_EXTRA_CONFIG_TS_MODE__MASK", rs_extra_ts_mode(1)),
            ("VIVS_PE_MEM_CONFIG_COLOR_TS_MODE__MASK", pe_mem_config_color_ts_mode(1)),
            ("VIVS_PE_MEM_CONFIG_DEPTH_TS_MODE__MASK", pe_mem_config_depth_ts_mode(1)),
            ("VIVS_NTE_DESCRIPTOR_TX_CTRL_TS_ENABLE", GC_TX_CTRL_TS_ENABLE),
            ("VIVS_NTE_DESCRIPTOR_TX_CTRL_TS_MODE__MASK", tx_ctrl_ts_mode(1)),
            ("VIVS_NTE_DESCRIPTOR_TX_CTRL_TS_INDEX__MASK", tx_ctrl_ts_index(7)),
            ("VIVS_TS_SAMPLER_CONFIG(i0)", ts_sampler_config(0)),
            ("VIVS_TS_SAMPLER_STATUS_BASE(i0)", ts_sampler_status_base(0)),
        ];
        for (name, got) in consts {
            let want = match defs.get(*name) {
                Some(v) => *v,
                // the indexed defines are written `(0xNNNN + 0x4*(i0))`
                None => {
                    let line = text
                        .lines()
                        .find(|l| l.split_whitespace().nth(1) == Some(*name))
                        .unwrap_or_else(|| panic!("{name} is not in the header"));
                    let hex = line.split("(0x").nth(1).expect("indexed define").split_whitespace().next().unwrap();
                    u32::from_str_radix(hex, 16).expect("hex")
                }
            };
            assert_eq!(*got, want, "{name}");
        }
        assert_eq!(GC_TEXTURE_HALIGN_SUPER_TILED, 2);
        assert_eq!(ts_sampler_config(3), 0x1720 + 12);
        assert_eq!(ts_sampler_status_base(3), 0x1740 + 12);
    }
}
