// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PPU flop-reset job of the STM32MP257F's GCNANOULTRA31_VIP2
//! (src/core/gpu/vivante/flop_reset.rs, ported from ST's galcore 6.4.21,
//! `gc_hal_kernel_hardware_func_flop_reset.c`; plan #548, issue #29705).
//! The driver's ring init runs the job (`yakogl-drivers`,
//! `cmdbuf::flop_reset_run`, by default on the STM32MP257F-DK); this pins
//! what the builder returns.
//!
//! Pinned here:
//!
//! - the sixteen instruction words, under galcore's encoding and the
//!   typeless end-of-BB one, against a packer written here from the field
//!   layout of galcore's encoder (`gckPPU_*`), not through the module's
//!   functions; galcore's words also as literals;
//! - the two encodings differ only in the instruction-type and end-of-BB
//!   fields;
//! - the command words: every LOAD_STATE's address, count and values in
//!   galcore's order, the padding words, both FE->PE semaphore/stall pairs,
//!   the three buffer addresses in their places, no word left over, and no
//!   `GL_API_MODE` write after the OpenCL one (the caller restores it);
//! - the input image's bytes and the buffer sizes.
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante --test vivante_flop_reset_job
//!   cargo test --no-default-features --features host-test,vivante-st --test vivante_flop_reset_job
//!
//! gate: test host-test,gpu-vivante every-declared
//! gate: test host-test,vivante-st

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl_core::gpu::vivante::flop_reset::*;

/* ---- an independent packer of galcore's PPU encoding ---- */

/// One source operand: which of the three slots, the register, the swizzle
/// and galcore's source type (0 temp, 2 uniform, 4 the dp2x8's third).
#[derive(Clone, Copy)]
struct Src {
    slot: u8,
    reg: u32,
    swizzle: u32,
    kind: u32,
}

/// One instruction as galcore's `_ProgramPPUInstruction` describes it.
struct Inst {
    opcode: u32,
    ext: u32,
    data_type: u32,
    dst: Option<u32>,
    evis_end: u32,
    evis: u32,
    srcs: Vec<Src>,
}

/// `value` into bits `hi..=lo` of an all-zero field position.
fn field(hi: u32, lo: u32, value: u32) -> u32 {
    let width = hi - lo + 1;
    assert!(width == 32 || value < (1u32 << width), "value {value:#x} too wide for {hi}:{lo}");
    value << lo
}

/// Packs by OR-ing each field into its word. The fields of one instruction
/// never overlap but for bits 26:23 of word 0, the destination's write mask
/// and the EVIS start: galcore writes the start (always 0 here) last, so the
/// write mask never reaches the word, and this packer leaves the bits 0.
fn pack(i: &Inst, set_type: bool, end_of_bb: bool) -> [u32; 4] {
    let mut w = [0u32; 4];
    // Opcode: low six bits in word 0, bit 6 in word 2 bit 16.
    w[0] |= field(5, 0, i.opcode & 0x3f);
    w[2] |= field(16, 16, i.opcode >> 6);
    if i.opcode == 0x45 {
        // dp2x8's extended opcode: bits 2:0 in word 0 15:13, bit 3 in word
        // 0 bit 31, bits 5:4 in word 1 1:0.
        w[0] |= field(15, 13, i.ext & 7) | field(31, 31, (i.ext >> 3) & 1);
        w[1] |= field(1, 0, i.ext >> 4);
    }
    if set_type {
        w[1] |= field(21, 21, i.data_type & 1);
        w[2] |= field(31, 30, i.data_type >> 1);
    }
    if let Some(reg) = i.dst {
        // Destination valid (12), register (22:16), saturate (11) 0.
        w[0] |= field(12, 12, 1) | field(22, 16, reg);
    }
    w[0] |= field(30, 27, i.evis_end);
    w[1] |= field(10, 2, i.evis);
    for s in &i.srcs {
        match s.slot {
            0 => {
                w[1] |= field(11, 11, 1) | field(20, 12, s.reg) | field(29, 22, s.swizzle);
                w[2] |= field(5, 3, s.kind);
            }
            1 => {
                w[2] |= field(6, 6, 1) | field(15, 7, s.reg) | field(24, 17, s.swizzle);
                w[3] |= field(2, 0, s.kind);
            }
            _ => {
                w[3] |= field(3, 3, 1) | field(12, 4, s.reg) | field(21, 14, s.swizzle) | field(30, 28, s.kind);
            }
        }
    }
    if end_of_bb {
        // `gckPPU_IsEndOfBB` for img_load, img_store and dp2x8: bits 10:6
        // of word 0 take word 0's low five bits with bit 2 set. Those are
        // the opcode's low five bits here (bits 10:6 are clear until now).
        let low5 = (w[0] & 0x1f) | 0x4;
        w[0] |= field(10, 6, low5);
    }
    w
}

const XYZW: u32 = 0b11_10_01_00;
const XYYY: u32 = 0b01_01_01_00;
const U8: u32 = 7;

/// galcore's program (:995-1031) for u8 images on two shader cores.
fn program() -> Vec<Inst> {
    let load = |reg| Inst {
        opcode: 0x79,
        ext: 0,
        data_type: U8,
        dst: Some(reg),
        evis_end: 15,
        evis: 1,
        srcs: vec![Src { slot: 0, reg: 0, swizzle: XYZW, kind: 2 }, Src { slot: 1, reg: 0, swizzle: XYYY, kind: 0 }],
    };
    vec![
        load(1),
        load(2),
        Inst {
            opcode: 0x45,
            ext: 0x0b,
            data_type: U8,
            dst: Some(1),
            evis_end: 7,
            evis: U8 | (U8 << 3),
            srcs: vec![
                Src { slot: 0, reg: 1, swizzle: XYZW, kind: 0 },
                Src { slot: 1, reg: 2, swizzle: XYZW, kind: 0 },
                Src { slot: 2, reg: 2, swizzle: XYZW, kind: 4 },
            ],
        },
        Inst {
            opcode: 0x7a,
            ext: 0,
            data_type: U8,
            dst: None,
            // 16 components shared by two cores: 8 each, last index 7.
            evis_end: 16 / 2 - 1,
            evis: 1,
            srcs: vec![
                Src { slot: 0, reg: 1, swizzle: XYZW, kind: 2 },
                Src { slot: 1, reg: 0, swizzle: XYYY, kind: 0 },
                Src { slot: 2, reg: 1, swizzle: XYZW, kind: 0 },
            ],
        },
    ]
}

fn packed(set_type: bool, end_of_bb: bool) -> [u32; INSTRUCTION_WORDS] {
    let mut out = [0u32; INSTRUCTION_WORDS];
    for (n, i) in program().iter().enumerate() {
        out[n * 4..n * 4 + 4].copy_from_slice(&pack(i, set_type, end_of_bb));
    }
    out
}

#[test]
fn instructions_match_the_packer_in_both_encodings() {
    for e in [PPU_ENCODING_GALCORE, PPU_ENCODING_TYPELESS_END_OF_BB] {
        let got = ppu_instructions(e);
        let want = packed(e.set_instruction_type, e.end_of_bb);
        for (n, (g, w)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(g, w, "{e:?}: word {n}: got {g:#010x} want {w:#010x}");
        }
    }
}

#[test]
fn galcore_instruction_words() {
    // Hand-checked against galcore's encoder for the part's database row
    // (type u8, SH_END_OF_BB 0).
    #[rustfmt::skip]
    const WANT: [u32; INSTRUCTION_WORDS] = [
        0x7801_1039, 0x3920_0804, 0xc0a9_0050, 0x0000_0000, // img_load.u8 r1, c0, r0.xy
        0x7802_1039, 0x3920_0804, 0xc0a9_0050, 0x0000_0000, // img_load.u8 r2, c0, r0.xy
        0xb801_7005, 0x3920_18fc, 0xc1c9_0140, 0x4039_0028, // dp2x8 r1, r1, r2, c3_512
        0x3800_003a, 0x3920_1804, 0xc0a9_0050, 0x0039_0018, // img_store.u8 r1, c1, r0.xy, r1
    ];
    assert_eq!(ppu_instructions(PPU_ENCODING_GALCORE), WANT);
}

#[test]
fn encodings_differ_only_in_type_and_end_of_bb_fields() {
    let a = ppu_instructions(PPU_ENCODING_GALCORE);
    let b = ppu_instructions(PPU_ENCODING_TYPELESS_END_OF_BB);
    // Word 0 bits 10:6 (end of BB), word 1 bit 21 and word 2 bits 31:30
    // (the instruction type).
    let masks = [0x0000_07c0u32, 0x0020_0000, 0xc000_0000, 0];
    for n in 0..INSTRUCTION_WORDS {
        assert_eq!(a[n] & !masks[n % 4], b[n] & !masks[n % 4], "word {n}");
    }
    assert_ne!(a, b);
}

/* ---- the command words ---- */

#[derive(Debug, PartialEq, Eq)]
enum Cmd {
    /// LOAD_STATE: byte address, values.
    State(u32, Vec<u32>),
    /// STALL with its token.
    Stall(u32),
}

/// Splits the words into commands; checks every padding word on the way.
fn parse(words: &[u32]) -> Vec<Cmd> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let h = words[i];
        match h >> 27 {
            0x01 => {
                let count = ((h >> 16) & 0x3ff) as usize;
                let addr = (h & 0xffff) << 2;
                assert!(count > 0, "word {i}: LOAD_STATE of nothing");
                let vals = words[i + 1..i + 1 + count].to_vec();
                i += 1 + count;
                if (1 + count) % 2 == 1 {
                    // galcore pads with 0xffffffff, but with 0 after the
                    // workgroup states.
                    let pad = if addr == VIVS_CL_WORKGROUP_COUNT_X { 0 } else { 0xffff_ffff };
                    assert_eq!(words[i], pad, "word {i}: padding after {addr:#x}");
                    i += 1;
                }
                out.push(Cmd::State(addr, vals));
            }
            0x09 => {
                out.push(Cmd::Stall(words[i + 1]));
                i += 2;
            }
            op => panic!("word {i}: opcode {op:#x}"),
        }
    }
    assert_eq!(i, words.len(), "the last command runs past the words");
    out
}

fn st(addr: u32, v: u32) -> Cmd {
    Cmd::State(addr, vec![v])
}

const BUFS: FlopResetBuffers = FlopResetBuffers { input: 0x1000_0040, output: 0x1000_0200, shader: 0x1000_0400 };

/// galcore's `_ProgramPPUCommand` (:1063-1854) for the job's parameters
/// (:1914-1942), written out with the addresses as literals.
fn galcore_commands(b: FlopResetBuffers) -> Vec<Cmd> {
    let sem = 0x0701;
    let flush_all = 0x0c23;
    let desc = 0x4440_51f0;
    let size = (6 << 16) | 64;
    vec![
        st(0x384c, 2),
        st(0x3808, sem),
        Cmd::Stall(sem),
        Cmd::State(0x36000, vec![b.input, 64, size, desc]),
        Cmd::State(0x36010, vec![b.output, 64, size, desc]),
        Cmd::State(
            0x36020,
            vec![
                0x5555_5555,
                0,
                0x0123_4567,
                0x89ab_cdef,
                0x5555_5555,
                0x0123_4567,
                0x89ab_cdef,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ],
        ),
        st(0x0900, 0x0200_0002),
        st(0x08b0, 0x1f),
        st(0x1080, 0),
        st(0x100c, 3),
        st(0x1058, 0),
        st(0x1024, 0),
        st(0x087c, 0),
        st(0x1090, 4),
        st(0x1028, b.shader),
        st(0x15600, 0x2),
        st(0x0868, 0x1),
        st(0x1094, 3),
        st(0x1008, 0x1f01),
        st(0x08a0, 0),
        st(0x0aa8, 0),
        st(0x381c, 0),
        st(0x1030, 0),
        st(0x0804, 1),
        st(0x3888, 0),
        st(0x1048, 0),
        st(0x0900, 0x0300_0002),
        st(0x0924, 0),
        st(0x091c, 1),
        st(0x092c, 0),
        st(0x0934, 0),
        st(0x093c, 0),
        st(0x0958, 4),
        st(0x095c, 1),
        st(0x0960, 0),
        Cmd::State(0x0940, vec![15, 5, 0xffff_ffff, 0, 0, 0x3ff]),
        st(0x0920, 0xbada_beeb),
        st(0x380c, 0x0c20),
        st(0x3808, sem),
        Cmd::Stall(sem),
        st(0x380c, flush_all),
        st(0x380c, flush_all),
        st(0x1650, 1),
        st(0x380c, flush_all),
    ]
}

#[test]
fn command_words_are_galcores_in_order() {
    for e in [PPU_ENCODING_GALCORE, PPU_ENCODING_TYPELESS_END_OF_BB] {
        let job = flop_reset_job(BUFS, e);
        assert_eq!(parse(&job.commands), galcore_commands(BUFS));
        assert_eq!(job.instructions, ppu_instructions(e));
    }
}

#[test]
fn buffer_addresses_land_where_galcore_puts_them() {
    let other = FlopResetBuffers { input: 0x2000_0000, output: 0x3000_0040, shader: 0x4000_0080 };
    let job = flop_reset_job(other, PPU_ENCODING_GALCORE);
    assert_eq!(parse(&job.commands), galcore_commands(other));
    for a in [other.input, other.output, other.shader] {
        assert_eq!(job.commands.iter().filter(|&&w| w == a).count(), 1, "{a:#x}");
    }
}

#[test]
fn api_mode_is_left_opencl() {
    let cmds = parse(&flop_reset_job(BUFS, PPU_ENCODING_GALCORE).commands);
    let modes: Vec<_> = cmds
        .iter()
        .filter_map(|c| match c {
            Cmd::State(a, v) if *a == VIVS_GL_API_MODE => Some(v.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(modes, vec![vec![GL_API_MODE_OPENCL]]);
    assert_eq!(cmds[0], st(VIVS_GL_API_MODE, GL_API_MODE_OPENCL));
}

#[test]
fn input_bytes_and_buffer_sizes() {
    let bytes: Vec<u8> = INPUT_IMAGE.iter().flat_map(|w| w.to_le_bytes()).collect();
    assert_eq!(bytes.len(), 64 * 6);
    assert!(bytes.iter().all(|&b| b == 0x01));
    assert_eq!(INPUT_BYTES, 64 * 6);
    assert_eq!(OUTPUT_BYTES, 64 * 6);
    assert_eq!(SHADER_BYTES, 16 * 4);
    assert_eq!(TOTAL_BYTES, INPUT_BYTES + OUTPUT_BYTES + SHADER_BYTES);
    const { assert!(TOTAL_BYTES <= 1024) };
    for n in [INPUT_BYTES, OUTPUT_BYTES, SHADER_BYTES] {
        assert_eq!(n % 4, 0);
    }
    assert_eq!(BUFFER_ALIGN, 64);
}
