// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PPU flop reset of the STM32MP257F's GCNANOULTRA31_VIP2 (model 0x8000,
//! revision 0x6205, customer 0x15): a small OpenCL-mode compute job that
//! loads, combines and stores a 64x6 u8 image on both shader cores, so that
//! the cores' temporaries and EVIS flops start from a known state after a
//! power-on (plan #548, issue #29705; docs/notes/stm32mp257f-dk-lane-z.md).
//!
//! Ported from ST's galcore 6.4.21 (github.com/STMicroelectronics/
//! gcnano-binaries, branch gcnano-6.4.21-binaries, commit c981b560,
//! `gcnano-driver-stm32mp/hal/kernel/arch/`, dual MIT/GPL, read under MIT):
//!
//! - `gc_hal_kernel_hardware_func_flop_reset.c` :1879-1983
//!   (`gckHARDWARE_ResetFlopWithPPU`): the job's parameters, the three
//!   buffers and the input fill;
//! - the same file :962-1060 (`_ProgramPPUInstruction`, the program at
//!   :995-1031) with its encoder :455-912 (`_SETBITS`,
//!   `gckPPU_SetInstructionType`,
//!   `gckPPU_IsEndOfBB`, `gckPPU_AddOpCode`, `gckPPU_SetDestination`,
//!   `gckPPU_GetPixel`, `gckPPU_SetEVIS`, `gckPPU_SetSource`,
//!   `gckPPU_SetUniform`, `gckPPU_SetTempReg`): the four instructions;
//! - the same file :1063-1854 (`_ProgramPPUCommand`): the command words;
//! - `gc_hal_kernel_hardware_func_flop_reset_config.h` :98-102: the image
//!   size, the fill word and the buffer limits;
//! - `gc_hal_kernel_hardware_func.c` :3423-3553 (`_FuncValidate_FlopReset`,
//!   forced on for customer 0x15; `_FuncInit_FlopReset`);
//! - the part's row of `hal/kernel/inc/gc_feature_database.h` (both
//!   GCNANOULTRA31_VIP2 rows, eco 0 and 1): `NumShaderCores` 2,
//!   `REG_Halti5` 1, `SH_END_OF_BB` 0.
//!
//! Register names are the etna_viv rnndb's (Mesa 26.2.1 src/etnaviv/hw/,
//! MIT); the Linux etnaviv kernel driver (GPL) is not a source of this file.
//!
//! **Pure.** No `use` of this crate or of any other: the file builds words
//! from three GPU addresses and nothing else, so that the user-space back
//! end (through `yakogl_core::gpu::vivante::flop_reset`) and the bare-metal
//! driver crate (`yakogl-drivers`, which has no dependencies and so cannot
//! depend on this crate) both compile this one file; the driver would take
//! it with `#[path]`, as `src/core/util.rs` takes the driver's
//! `errno_numbers.rs`. Nothing calls it yet.
//!
//! **What the caller does.** It allocates the three buffers
//! ([`INPUT_BYTES`], [`OUTPUT_BYTES`], [`SHADER_BYTES`], each aligned to
//! [`BUFFER_ALIGN`], about 1 KiB together), writes [`INPUT_IMAGE`] into the
//! input and [`FlopResetJob::instructions`] into the shader buffer, makes
//! both visible to the GPU, puts [`FlopResetJob::commands`] into the ring
//! and waits for it as for any other submit. The job ends with the GPU in
//! OpenCL mode with the PPU's shader states loaded: it does not restore
//! `GL_API_MODE`. The caller's context init after it does (yakogl's
//! `emit_context_init` writes `GL_API_MODE` OPENGL and `SH_CONFIG` first).
//! galcore ends the buffer with the wait/link front end's END
//! (`gckWLFE_End`, :1828-1831); here the caller links it into its own ring.

/// The image's width in u8 texels (`PPU_IMAGE_XSIZE`, config.h :98).
pub const IMAGE_WIDTH: u32 = 64;
/// The image's height (`PPU_IMAGE_YSIZE`, config.h :99).
pub const IMAGE_HEIGHT: u32 = 6;
/// The row pitch in bytes: one byte per texel (`stride = PPU_IMAGE_XSIZE * 1`,
/// flop_reset.c :1917).
pub const IMAGE_STRIDE: u32 = IMAGE_WIDTH;
/// The input image's bytes (`_ProgramPPUInput`, :363-412).
pub const INPUT_BYTES: usize = (IMAGE_STRIDE * IMAGE_HEIGHT) as usize;
/// The output image's bytes (`_ProgramPPUOutput`, :415-452); galcore does
/// not write it before the job.
pub const OUTPUT_BYTES: usize = INPUT_BYTES;
/// The shader's words (`MAX_PPU_INSTRUCTION_COUNT`, config.h :101): four
/// instructions of four words.
pub const INSTRUCTION_WORDS: usize = 16;
/// The shader buffer's bytes.
pub const SHADER_BYTES: usize = INSTRUCTION_WORDS * 4;
/// The alignment galcore asks of each buffer (`_AllocateVideoMemory`,
/// :100-161, `gckKERNEL_AllocateVideoMemory(Kernel, 64, ...)`).
pub const BUFFER_ALIGN: usize = 64;
/// The three buffers together.
pub const TOTAL_BYTES: usize = INPUT_BYTES + OUTPUT_BYTES + SHADER_BYTES;
/// The input's fill, every word (`PPU_IMAGE_DATA`, config.h :100;
/// `_ProgramPPUInput` :389-390).
pub const INPUT_FILL: u32 = 0x0101_0101;
/// The input image as words.
pub const INPUT_IMAGE: [u32; INPUT_BYTES / 4] = [INPUT_FILL; INPUT_BYTES / 4];

/// The part's shader cores (`database->NumShaderCores`, :1915; the
/// GCNANOULTRA31_VIP2 rows: 2). The store's EVIS range is divided by it.
pub const NUM_SHADER_CORES: u32 = 2;
/// The temporaries the program uses (`*RegCount = 0x3`, :1045), written to
/// `PS_TEMP_REGISTER_CONTROL`.
pub const TEMP_REGISTERS: u32 = 3;
/// The image's data type in the instructions (`dataType = 0x7`, :1884): u8.
pub const DATA_TYPE_U8: u32 = 0x7;
/// `CL_KICKER`'s word: writing it starts the workgroups (:1687).
pub const CL_KICKER_KICK: u32 = 0xbada_beeb;

/// The command words' length: LOAD_STATEs, two semaphore/stall pairs and
/// their padding (galcore's buffer holds `MAX_PPU_COMMAND_NUM` = 128).
pub const COMMAND_WORDS: usize = 118;

/// The GPU addresses of the job's three buffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlopResetBuffers {
    /// [`INPUT_BYTES`] filled with [`INPUT_IMAGE`].
    pub input: u32,
    /// [`OUTPUT_BYTES`] the store writes.
    pub output: u32,
    /// [`SHADER_BYTES`] holding [`FlopResetJob::instructions`].
    pub shader: u32,
}

/// How the four instructions are encoded: the two inputs of galcore's
/// encoder that depend on the build and the hardware database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PpuEncoding {
    /// `gckPPU_AddOpCode` writes the data type into the instruction-type
    /// bits (`gckPPU_SetInstructionType`, :589-607) unless it is
    /// `GCREG_SH_INSTRUCTION_TYPE_INVALID`. galcore 6.4.21 passes u8.
    pub set_instruction_type: bool,
    /// The database's `SH_END_OF_BB` (`gckPPU_IsEndOfBB`, :610-686): 0 in
    /// both GCNANOULTRA31_VIP2 rows.
    pub end_of_bb: bool,
}

/// galcore 6.4.21 on this part: the type set, no end-of-BB bits.
pub const PPU_ENCODING_GALCORE: PpuEncoding = PpuEncoding { set_instruction_type: true, end_of_bb: false };
/// The same encoder with the instruction type left unset and `SH_END_OF_BB`
/// on. Its sixteen words are the ones Linux etnaviv's flop reset uploads
/// for this model and revision (computed here from galcore's encoder, and
/// compared by hand with that table for plan #548, not copied from it). It
/// exists for a board A/B of the two encodings; no board run has chosen
/// between them.
pub const PPU_ENCODING_TYPELESS_END_OF_BB: PpuEncoding = PpuEncoding { set_instruction_type: false, end_of_bb: true };

/// The job: what goes into the ring and what goes into the shader buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlopResetJob {
    pub commands: [u32; COMMAND_WORDS],
    pub instructions: [u32; INSTRUCTION_WORDS],
}

/* ---- registers (rnndb names; state addresses in bytes) ---- */

pub const VIVS_VS_OUTPUT_COUNT: u32 = 0x0804;
pub const VIVS_SH_ICACHE_CONTROL: u32 = 0x0868;
pub const VIVS_PS_NEWRANGE_LOW: u32 = 0x087c;
pub const VIVS_VS_HALTI5_UNK008A0: u32 = 0x08a0;
pub const VIVS_VS_ICACHE_INVALIDATE: u32 = 0x08b0;
pub const VIVS_CL_CONFIG: u32 = 0x0900;
pub const VIVS_CL_THREAD_ALLOCATION: u32 = 0x091c;
pub const VIVS_CL_KICKER: u32 = 0x0920;
pub const VIVS_CL_UNK00924: u32 = 0x0924;
pub const VIVS_CL_GLOBAL_WORK_OFFSET_X: u32 = 0x092c;
pub const VIVS_CL_GLOBAL_WORK_OFFSET_Y: u32 = 0x0934;
pub const VIVS_CL_GLOBAL_WORK_OFFSET_Z: u32 = 0x093c;
/// Six consecutive states: the workgroup counts X, Y, Z (minus one) and the
/// workgroup sizes X, Y, Z (minus one, bits 9:0).
pub const VIVS_CL_WORKGROUP_COUNT_X: u32 = 0x0940;
pub const VIVS_CL_GLOBAL_SCALE_X: u32 = 0x0958;
pub const VIVS_CL_GLOBAL_SCALE_Y: u32 = 0x095c;
pub const VIVS_CL_GLOBAL_SCALE_Z: u32 = 0x0960;
pub const VIVS_PA_VS_OUTPUT_COUNT: u32 = 0x0aa8;
pub const VIVS_PS_INPUT_COUNT: u32 = 0x1008;
pub const VIVS_PS_TEMP_REGISTER_CONTROL: u32 = 0x100c;
pub const VIVS_PS_UNIFORM_BASE: u32 = 0x1024;
pub const VIVS_PS_INST_ADDR: u32 = 0x1028;
pub const VIVS_PS_CONTROL_EXT: u32 = 0x1030;
pub const VIVS_PS_ICACHE_PREFETCH: u32 = 0x1048;
pub const VIVS_PS_SAMPLER_BASE: u32 = 0x1058;
pub const VIVS_PS_VARYING_NUM_COMPONENTS0: u32 = 0x1080;
pub const VIVS_PS_HALTI5_RANGE_HIGH: u32 = 0x1090;
pub const VIVS_PS_ICACHE_COUNT: u32 = 0x1094;
pub const VIVS_TS_FLUSH_CACHE: u32 = 0x1650;
pub const VIVS_GL_SEMAPHORE_TOKEN: u32 = 0x3808;
pub const VIVS_GL_FLUSH_CACHE: u32 = 0x380c;
pub const VIVS_GL_VARYING_TOTAL_COMPONENTS: u32 = 0x381c;
pub const VIVS_GL_API_MODE: u32 = 0x384c;
pub const VIVS_GL_HALTI5_SH_SPECIALS: u32 = 0x3888;
pub const VIVS_SH_CONFIG: u32 = 0x15600;
/// The HALTI5 uniform file: c0 at +0, c1 at +0x10, c2.. at +0x20.
pub const VIVS_SH_HALTI5_UNIFORMS: u32 = 0x36000;

pub const GL_API_MODE_OPENCL: u32 = 0x2;
pub const SH_CONFIG_RTNE_ROUNDING: u32 = 0x2;
pub const SH_ICACHE_CONTROL_ENABLE: u32 = 0x1;
pub const TS_FLUSH_CACHE_FLUSH: u32 = 0x1;
pub const FLUSH_DEPTH: u32 = 1 << 0;
pub const FLUSH_COLOR: u32 = 1 << 1;
pub const FLUSH_SHADER_L1: u32 = 1 << 5;
pub const FLUSH_UNK10: u32 = 1 << 10;
pub const FLUSH_UNK11: u32 = 1 << 11;
/// `SYNC_RECIPIENT_FE` (1) to `SYNC_RECIPIENT_PE` (7): FROM in 4:0, TO in
/// 12:8, the token of the semaphore and of the stall.
pub const SEMAPHORE_FE_TO_PE: u32 = 0x01 | (0x07 << 8);

const LOAD_STATE_OP: u32 = 0x01 << 27;
const STALL_OP: u32 = 0x09 << 27;
/// The padding galcore writes after a LOAD_STATE of an even count
/// (:1194, :1245, :1273).
const PAD: u32 = 0xffff_ffff;

/// A LOAD_STATE header: `count` states from byte address `addr`.
pub const fn load_state(addr: u32, count: u32) -> u32 {
    LOAD_STATE_OP | ((count & 0x3ff) << 16) | ((addr >> 2) & 0xffff)
}

/// An image descriptor's fourth word (:1158-1193, :1209-1244): every field
/// galcore sets, as one word.
pub const IMAGE_DESCRIPTOR_CONFIG: u32 =
    (0x3 << 4) | (0x7 << 6) | (0x1 << 12) | (0x1 << 14) | (0x4 << 20) | (0x4 << 24) | (0x4 << 28);

/// The sixteen EVIS constants galcore loads at c2-c5 (:1251-1271): the
/// dp2x8's c3_512 operand and the store's configuration.
pub const EVIS_CONSTANTS: [u32; 16] = [
    0x5555_5555,
    0x0000_0000, // TCfg
    0x0123_4567,
    0x89ab_cdef,
    0x5555_5555,
    0x0123_4567,
    0x89ab_cdef, // BinSelect
    0x0000_0000, // AccumType, ConstantType, PostShift
    0x0000_0000,
    0x0000_0000,
    0x0000_0000,
    0x0000_0000,
    0x0000_0000,
    0x0000_0000,
    0x0000_0000,
    0x0000_0000, // Constant
];

/// `CL_CONFIG`: DIMENSIONS (1:0) 2, TRAVERSE_ORDER (6:4) 0, VALUE_ORDER
/// (26:24) as given (:1279-1288 with 2, :1552-1561 with 3).
pub const fn cl_config(value_order: u32) -> u32 {
    0x2 | ((value_order & 0x7) << 24)
}

/// The job's workgroup geometry (`gckHARDWARE_ResetFlopWithPPU`, :1931-1942).
const GLOBAL_SCALE_X: u32 = 4;
const GLOBAL_SCALE_Y: u32 = 1;
const GLOBAL_SCALE_Z: u32 = 0;
const GROUP_SIZE_X: u32 = 1;
const GROUP_SIZE_Y: u32 = 1;
const GROUP_SIZE_Z: u32 = 0;
/// `(groupSizeX * groupSizeY + numShaderCores * 4 - 1) / (numShaderCores * 4)`.
pub const THREAD_ALLOCATION: u32 = (GROUP_SIZE_X * GROUP_SIZE_Y).div_ceil(NUM_SHADER_CORES * 4);

struct Words {
    w: [u32; COMMAND_WORDS],
    n: usize,
}

impl Words {
    fn push(&mut self, v: u32) {
        self.w[self.n] = v;
        self.n += 1;
    }

    fn state(&mut self, addr: u32, v: u32) {
        self.push(load_state(addr, 1));
        self.push(v);
    }

    /// LOAD_STATE of `vals.len()` states, padded to an even word count.
    fn states(&mut self, addr: u32, vals: &[u32], pad: u32) {
        self.push(load_state(addr, vals.len() as u32));
        for &v in vals {
            self.push(v);
        }
        if vals.len().is_multiple_of(2) {
            self.push(pad);
        }
    }

    fn semaphore_stall(&mut self) {
        self.state(VIVS_GL_SEMAPHORE_TOKEN, SEMAPHORE_FE_TO_PE);
        self.push(STALL_OP);
        self.push(SEMAPHORE_FE_TO_PE);
    }
}

/// The job for the three buffers, its instructions in `encoding`
/// ([`PPU_ENCODING_GALCORE`] is galcore's).
pub fn flop_reset_job(buffers: FlopResetBuffers, encoding: PpuEncoding) -> FlopResetJob {
    let instructions = ppu_instructions(encoding);
    let inst_count = INSTRUCTION_WORDS as u32;
    let group_count_x = IMAGE_WIDTH.div_ceil(GLOBAL_SCALE_X);
    let group_count_y = IMAGE_HEIGHT.div_ceil(GLOBAL_SCALE_Y);
    let group_count_z: u32 = 0;
    let flush_all = FLUSH_DEPTH | FLUSH_COLOR | FLUSH_SHADER_L1 | FLUSH_UNK10 | FLUSH_UNK11;

    let mut c = Words { w: [0; COMMAND_WORDS], n: 0 };
    // :1104-1146: OpenCL mode, then FE waits for PE.
    c.state(VIVS_GL_API_MODE, GL_API_MODE_OPENCL);
    c.semaphore_stall();
    // :1147-1273: the image descriptors c0 (input) and c1 (output), then
    // the EVIS constants c2-c5.
    let size = (IMAGE_HEIGHT << 16) | IMAGE_WIDTH;
    c.states(VIVS_SH_HALTI5_UNIFORMS, &[buffers.input, IMAGE_STRIDE, size, IMAGE_DESCRIPTOR_CONFIG], PAD);
    c.states(VIVS_SH_HALTI5_UNIFORMS + 0x10, &[buffers.output, IMAGE_STRIDE, size, IMAGE_DESCRIPTOR_CONFIG], PAD);
    c.states(VIVS_SH_HALTI5_UNIFORMS + 0x20, &EVIS_CONSTANTS, PAD);
    // :1275-1399: the compute configuration and the program.
    c.state(VIVS_CL_CONFIG, cl_config(0x2));
    c.state(VIVS_VS_ICACHE_INVALIDATE, 0x1f);
    c.state(VIVS_PS_VARYING_NUM_COMPONENTS0, 0);
    c.state(VIVS_PS_TEMP_REGISTER_CONTROL, TEMP_REGISTERS);
    c.state(VIVS_PS_SAMPLER_BASE, 0);
    c.state(VIVS_PS_UNIFORM_BASE, 0);
    c.state(VIVS_PS_NEWRANGE_LOW, 0);
    c.state(VIVS_PS_HALTI5_RANGE_HIGH, inst_count / 4);
    c.state(VIVS_PS_INST_ADDR, buffers.shader);
    // :1401-1424: the HALTI5 branch (the part's `REG_Halti5` is 1).
    c.state(VIVS_SH_CONFIG, SH_CONFIG_RTNE_ROUNDING);
    // :1426-1561.
    c.state(VIVS_SH_ICACHE_CONTROL, SH_ICACHE_CONTROL_ENABLE);
    c.state(VIVS_PS_ICACHE_COUNT, inst_count / 4 - 1);
    c.state(VIVS_PS_INPUT_COUNT, 0x01 | (0x1f << 8));
    c.state(VIVS_VS_HALTI5_UNK008A0, 0);
    c.state(VIVS_PA_VS_OUTPUT_COUNT, 0);
    c.state(VIVS_GL_VARYING_TOTAL_COMPONENTS, 0);
    c.state(VIVS_PS_CONTROL_EXT, 0);
    c.state(VIVS_VS_OUTPUT_COUNT, 0x1);
    c.state(VIVS_GL_HALTI5_SH_SPECIALS, 0);
    c.state(VIVS_PS_ICACHE_PREFETCH, 0);
    c.state(VIVS_CL_CONFIG, cl_config(0x3));
    // :1563-1676: the workgroups.
    c.state(VIVS_CL_UNK00924, 0);
    c.state(VIVS_CL_THREAD_ALLOCATION, THREAD_ALLOCATION);
    c.state(VIVS_CL_GLOBAL_WORK_OFFSET_X, 0);
    c.state(VIVS_CL_GLOBAL_WORK_OFFSET_Y, 0);
    c.state(VIVS_CL_GLOBAL_WORK_OFFSET_Z, 0);
    c.state(VIVS_CL_GLOBAL_SCALE_X, GLOBAL_SCALE_X);
    c.state(VIVS_CL_GLOBAL_SCALE_Y, GLOBAL_SCALE_Y);
    c.state(VIVS_CL_GLOBAL_SCALE_Z, GLOBAL_SCALE_Z);
    // Six states and galcore's 0 as the padding word (:1659-1676); the
    // zero Z count and size wrap as galcore's do.
    c.states(
        VIVS_CL_WORKGROUP_COUNT_X,
        &[
            group_count_x.wrapping_sub(1),
            group_count_y.wrapping_sub(1),
            group_count_z.wrapping_sub(1),
            GROUP_SIZE_X.wrapping_sub(1) & 0x3ff,
            GROUP_SIZE_Y.wrapping_sub(1) & 0x3ff,
            GROUP_SIZE_Z.wrapping_sub(1) & 0x3ff,
        ],
        0,
    );
    // :1678-1821: kick, flush the shader caches, FE waits for PE, flush
    // everything, the tile status cache, and again.
    c.state(VIVS_CL_KICKER, CL_KICKER_KICK);
    c.state(VIVS_GL_FLUSH_CACHE, FLUSH_SHADER_L1 | FLUSH_UNK10 | FLUSH_UNK11);
    c.semaphore_stall();
    c.state(VIVS_GL_FLUSH_CACHE, flush_all);
    c.state(VIVS_GL_FLUSH_CACHE, flush_all);
    c.state(VIVS_TS_FLUSH_CACHE, TS_FLUSH_CACHE_FLUSH);
    c.state(VIVS_GL_FLUSH_CACHE, flush_all);
    assert!(c.n == COMMAND_WORDS);
    FlopResetJob { commands: c.w, instructions }
}

/* ---- the PPU instruction encoder (flop_reset.c :455-912) ---- */

/// galcore's `_SETBITS` over `hi:lo`.
const fn set(word: u32, hi: u32, lo: u32, value: u32) -> u32 {
    let mask = ((1u64 << (hi - lo + 1)) - 1) as u32;
    (word & !(mask << lo)) | ((value & mask) << lo)
}

/// Swizzle xyzw (`gcdVX_SWIZZLE`).
const SWIZZLE_XYZW: u32 = (1 << 2) | (2 << 4) | (3 << 6);
/// Swizzle xyyy (`gcdVX_SWIZZLE2(0, 1)`).
const SWIZZLE_XYYY: u32 = (1 << 2) | (1 << 4) | (1 << 6);
/// Write mask xyzw (`gcdVX_ENABLE`).
const ENABLE_XYZW: u32 = 0xf;

const SRC_TEMP: u32 = 0x0;
const SRC_UNIFORM: u32 = 0x2;
const SRC_TYPE_4: u32 = 0x4;

const OP_DP2X8: u32 = 0x45;
const DP2X8_EXT: u32 = 0x0b;
const OP_IMG_LOAD: u32 = 0x79;
const OP_IMG_STORE: u32 = 0x7a;

/// `gckPPU_GetPixel` (:779-799): the EVIS range's last component for a data type.
const fn pixel_end(data_type: u32) -> u32 {
    match data_type {
        0x3 | 0x6 => 7,
        _ => 15,
    }
}

/// `gckPPU_AddOpCode` (:689-738) with `gckPPU_SetInstructionType` and
/// `gckPPU_IsEndOfBB` for the three opcodes used here.
fn add_opcode(i: &mut [u32; 4], op: u32, ext: u32, data_type: u32, e: PpuEncoding) {
    i[0] = set(i[0], 5, 0, op & 0x3f);
    i[2] = set(i[2], 16, 16, (op >> 6) & 1);
    if op == OP_DP2X8 {
        i[0] = set(i[0], 15, 13, ext & 0x7);
        i[0] = set(i[0], 31, 31, (ext >> 3) & 1);
        i[1] = set(i[1], 1, 0, (ext >> 4) & 0x3);
    }
    if e.set_instruction_type {
        i[1] = set(i[1], 21, 21, data_type & 1);
        i[2] = set(i[2], 31, 30, (data_type >> 1) & 0x3);
    }
    // img_load, img_store and the default arm (dp2x8) all take this one:
    // field 10:6 becomes the low five bits of word 0 with bit 2 set.
    if e.end_of_bb {
        let bits = set(i[0], 2, 2, 1);
        i[0] = set(i[0], 10, 6, bits);
    }
}

/// `gckPPU_SetDestination` (:741-766).
fn destination(i: &mut [u32; 4], reg: u32, enable: u32) {
    i[0] = set(i[0], 12, 12, 1);
    i[0] = set(i[0], 22, 16, reg);
    i[0] = set(i[0], 26, 23, enable);
    i[0] = set(i[0], 11, 11, 0);
}

/// `gckPPU_SetEVIS` (:802-819). Its start shares bits 26:23 with the
/// destination's write mask and is written after it.
fn evis(i: &mut [u32; 4], start: u32, end: u32, evis: u32) {
    i[0] = set(i[0], 26, 23, start);
    i[0] = set(i[0], 30, 27, end);
    i[1] = set(i[1], 10, 2, evis);
}

/// `gckPPU_SetSource` (:822-912), no negate, absolute or relative.
fn source(i: &mut [u32; 4], slot: u32, addr: u32, swizzle: u32, kind: u32) {
    match slot {
        0 => {
            i[1] = set(i[1], 11, 11, 1);
            i[1] = set(i[1], 20, 12, addr);
            i[1] = set(i[1], 29, 22, swizzle);
            i[1] = set(i[1], 30, 30, 0);
            i[1] = set(i[1], 31, 31, 0);
            i[2] = set(i[2], 2, 0, 0);
            i[2] = set(i[2], 5, 3, kind);
        }
        1 => {
            i[2] = set(i[2], 6, 6, 1);
            i[2] = set(i[2], 15, 7, addr);
            i[2] = set(i[2], 24, 17, swizzle);
            i[2] = set(i[2], 25, 25, 0);
            i[2] = set(i[2], 26, 26, 0);
            i[2] = set(i[2], 29, 27, 0);
            i[3] = set(i[3], 2, 0, kind);
        }
        _ => {
            i[3] = set(i[3], 3, 3, 1);
            i[3] = set(i[3], 12, 4, addr);
            i[3] = set(i[3], 21, 14, swizzle);
            i[3] = set(i[3], 22, 22, 0);
            i[3] = set(i[3], 23, 23, 0);
            i[3] = set(i[3], 27, 25, 0);
            i[3] = set(i[3], 30, 28, kind);
        }
    }
}

/// The program (`_ProgramPPUInstruction`, :995-1031), u8 images on
/// [`NUM_SHADER_CORES`] cores.
pub fn ppu_instructions(e: PpuEncoding) -> [u32; INSTRUCTION_WORDS] {
    let t = DATA_TYPE_U8;
    let mut out = [0u32; INSTRUCTION_WORDS];
    // img_load.u8 r1, c0, r0.xy and img_load.u8 r2, c0, r0.xy
    for (n, reg) in [1u32, 2].into_iter().enumerate() {
        let mut i = [0u32; 4];
        add_opcode(&mut i, OP_IMG_LOAD, 0, t, e);
        destination(&mut i, reg, ENABLE_XYZW);
        evis(&mut i, 0, pixel_end(t), 1);
        source(&mut i, 0, 0, SWIZZLE_XYZW, SRC_UNIFORM);
        source(&mut i, 1, 0, SWIZZLE_XYYY, SRC_TEMP);
        out[n * 4..n * 4 + 4].copy_from_slice(&i);
    }
    // dp2x8 r1, r1, r2, c3_512
    let mut i = [0u32; 4];
    add_opcode(&mut i, OP_DP2X8, DP2X8_EXT, t, e);
    destination(&mut i, 1, ENABLE_XYZW);
    evis(&mut i, 0, 7, t | (t << 3));
    source(&mut i, 0, 1, SWIZZLE_XYZW, SRC_TEMP);
    source(&mut i, 1, 2, SWIZZLE_XYZW, SRC_TEMP);
    source(&mut i, 2, 2, SWIZZLE_XYZW, SRC_TYPE_4);
    out[8..12].copy_from_slice(&i);
    // img_store.u8 r1, c2, r0.xy, r1 (galcore's comment; the image operand
    // is uniform 1, the output descriptor c1): each core stores its share
    // of the 16 components.
    let mut i = [0u32; 4];
    add_opcode(&mut i, OP_IMG_STORE, 0, t, e);
    evis(&mut i, 0, (pixel_end(t) + 1) / NUM_SHADER_CORES - 1, 1);
    source(&mut i, 0, 1, SWIZZLE_XYZW, SRC_UNIFORM);
    source(&mut i, 1, 0, SWIZZLE_XYYY, SRC_TEMP);
    source(&mut i, 2, 1, SWIZZLE_XYZW, SRC_TEMP);
    out[12..16].copy_from_slice(&i);
    out
}
