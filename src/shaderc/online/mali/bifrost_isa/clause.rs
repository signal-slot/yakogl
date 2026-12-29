// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost/bi_pack.c (the packer),
//    src/panfrost/compiler/bifrost/bifrost.h (the header, register block, format
//    and constant layouts, bi_clause_formats, bifrost_reg_ctrl_lut),
//    src/panfrost/compiler/bifrost/bi_layout.c (bi_ec0_packed, bi_clause_quadwords,
//    bi_block_offset), src/panfrost/compiler/bifrost/bir.c (bi_next_clause),
//    src/panfrost/compiler/bifrost/compiler.h (bi_clause, bi_tuple, bi_registers,
//    bi_last_instr_in_clause), src/panfrost/compiler/bifrost/bifrost_compile.c
//    (bi_pack_clauses), src/panfrost/compiler/bifrost/bi_quirks.h (BIFROST_LIMITED_CLPER)
// Upstream-Copyright: Copyright (C) 2020 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The Bifrost clause packer: scheduled clauses to the bytes of a program,
//! as Mesa 26.2.1's `bi_pack.c` writes them.
//!
//! A clause is one to eight tuples, each an FMA and an ADD instruction (a
//! missing one is a NOP) with the register block that serves them: two read
//! ports (slots 0 and 1), slot 2 (a third read, or a write) and slot 3 (a
//! write), the FAU index, and the control field that says which of slots 2
//! and 3 read or write. A tuple's block carries the writes of the tuple
//! before it; the first tuple's carries those of the last. The tuples, the
//! clause header and the embedded constants are cut into 128-bit quadwords
//! by the format table of the tuple count ([`CLAUSE_FORMATS`]); the
//! constants that do not ride in the instruction quadwords follow two to a
//! quadword. A program is its blocks' clauses in order, a branch's
//! PC-relative constant fixed up to the byte distance of its target block,
//! then zeros for the prefetcher.
//!
//! What a clause carries ([`Clause`], [`Tuple`], [`Instruction`]) is what
//! Mesa's packer reads of its `bi_clause` after scheduling and register
//! allocation: each instruction as the table's op with its modifier options
//! and immediates, its sources as registers or the selectors that are not
//! registers (the FAU halves, the previous tuple's results, the FMA's
//! result in the same tuple), its staging register and destination; the
//! tuple's FAU index; the clause's constants (already merged into 64-bit
//! words, with their top bits set for the constant modes, as
//! `bi_schedule.c` leaves them), the index of the PC-relative one, the
//! branch target, and the header fields the scheduler and the scoreboard
//! pass decide. The register ports are not given: the packer assigns them
//! from the sources and destinations as Mesa's `bi_assign_slots` does, so
//! that a register allocation that Mesa's packer can serve packs the same.
//!
//! Each place where Mesa asserts or reaches `UNREACHABLE` is a [`PackError`];
//! so are two where Mesa writes without looking: a branch to its own block
//! after an earlier block with clauses (`bi_block_offset` then counts every
//! earlier block), and a branch target on a clause that is not the last of
//! its block (Mesa ignores it).

use alloc::vec::Vec;

use crate::{encode, EncodeError, Instr, Op, Unit, MAX_IMMS, MAX_MODS, MAX_SRCS, OPS};

/// A source of an instruction: a register, which the packer serves from a
/// read port of the tuple's register block, or one of the selectors that
/// are not registers (bifrost.h `enum bifrost_packed_src`, 3 to 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Src {
    /// A register, r0 to r63.
    Reg(u8),
    /// Selector 3: zero on FMA (`#0`), the FMA's result of the same tuple
    /// on ADD (`t`). Mesa also writes it for a source that is neither a
    /// register nor a selector (a null source).
    Stage,
    /// Selector 4: the low 32 bits of the tuple's FAU entry (a uniform pair,
    /// an embedded constant or a special value, by the tuple's FAU index).
    FauLo,
    /// Selector 5: its high 32 bits.
    FauHi,
    /// Selector 6: the previous tuple's FMA result (`t0`).
    PassFma,
    /// Selector 7: the previous tuple's ADD result (`t1`).
    PassAdd,
}

impl Src {
    /// The selector of a source that is not a register.
    pub const fn selector(self) -> Option<u8> {
        match self {
            Src::Reg(_) => None,
            Src::Stage => Some(3),
            Src::FauLo => Some(4),
            Src::FauHi => Some(5),
            Src::PassFma => Some(6),
            Src::PassAdd => Some(7),
        }
    }

    /// The source a selector of 3 to 7 is.
    pub const fn from_selector(sel: u8) -> Option<Src> {
        Some(match sel {
            3 => Src::Stage,
            4 => Src::FauLo,
            5 => Src::FauHi,
            6 => Src::PassFma,
            7 => Src::PassAdd,
            _ => return None,
        })
    }
}

/// One instruction of a tuple: the op (an index into [`OPS`], whose unit
/// is the slot it fills), its modifier options and immediates in the
/// table's order (as [`Instr`]), its sources in the table's order (the
/// slots past the op's sources are not read), and its registers outside the
/// sources.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Instruction {
    pub op: u16,
    pub mods: [u8; MAX_MODS],
    pub imms: [u32; MAX_IMMS],
    pub srcs: [Src; MAX_SRCS],
    /// The first staging register an op that reads staging registers reads
    /// (Mesa's source 0; the clause header's staging register). `None`:
    /// Mesa's null source, which leaves the header's field to another
    /// tuple. Not read for an op that reads none.
    pub staging: Option<u8>,
    /// The destination register (Mesa's destination 0), `None` for none or
    /// for a result only the next tuple reads (`t0`, `t1`). For an op that
    /// writes staging registers it is the first of them (the header's
    /// staging register); `ATEST` writes it both ways.
    pub dest: Option<u8>,
    /// `BLEND` only: the render target whose return address the packer
    /// reports (Mesa's `blend_target`).
    pub blend_target: u8,
}

impl Instruction {
    /// The op with each modifier at its default ([`Instr::new`]), no
    /// immediate, every source [`Src::Stage`], no staging register or
    /// destination.
    pub fn new(op: u16) -> Instruction {
        let i = Instr::new(op);
        Instruction {
            op,
            mods: i.mods,
            imms: i.imms,
            srcs: [Src::Stage; MAX_SRCS],
            staging: None,
            dest: None,
            blend_target: 0,
        }
    }

    pub fn op(&self) -> &'static Op {
        &OPS[self.op as usize]
    }
}

/// One tuple: the FAU index of its register block and its two
/// instructions; `None` packs a NOP.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tuple {
    pub fau_idx: u8,
    pub fma: Option<Instruction>,
    pub add: Option<Instruction>,
}

/// The header's flow control (bifrost.h `enum bifrost_flow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Flow {
    /// End of the shader; the packer writes it for a clause with no next
    /// clause, whatever the clause says.
    End = 0,
    NbtbPc = 1,
    NbtbUnconditional = 2,
    Nbtb = 3,
    BtbUnconditional = 4,
    BtbNone = 5,
    WeUnconditional = 6,
    We = 7,
}

impl Flow {
    pub const fn from_bits(v: u8) -> Flow {
        match v & 7 {
            0 => Flow::End,
            1 => Flow::NbtbPc,
            2 => Flow::NbtbUnconditional,
            3 => Flow::Nbtb,
            4 => Flow::BtbUnconditional,
            5 => Flow::BtbNone,
            6 => Flow::WeUnconditional,
            _ => Flow::We,
        }
    }
}

/// The header's message type (bifrost.h `enum bifrost_message_type`; 11
/// is reserved).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MessageType {
    None = 0,
    Varying = 1,
    Attribute = 2,
    Tex = 3,
    Vartex = 4,
    Load = 5,
    Store = 6,
    Atomic = 7,
    Barrier = 8,
    Blend = 9,
    Tile = 10,
    ZStencil = 12,
    Atest = 13,
    Job = 14,
    Bit64 = 15,
}

impl MessageType {
    pub const fn from_bits(v: u8) -> Option<MessageType> {
        Some(match v {
            0 => MessageType::None,
            1 => MessageType::Varying,
            2 => MessageType::Attribute,
            3 => MessageType::Tex,
            4 => MessageType::Vartex,
            5 => MessageType::Load,
            6 => MessageType::Store,
            7 => MessageType::Atomic,
            8 => MessageType::Barrier,
            9 => MessageType::Blend,
            10 => MessageType::Tile,
            12 => MessageType::ZStencil,
            13 => MessageType::Atest,
            14 => MessageType::Job,
            15 => MessageType::Bit64,
            _ => return None,
        })
    }
}

/// A scheduled clause (compiler.h `bi_clause`, the fields the packer reads).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Clause {
    /// One to eight.
    pub tuples: Vec<Tuple>,
    /// The embedded constants as 64-bit words, in the order the FAU indices
    /// name them (`bi_constant_field`), their low four bits in the FAU
    /// indices that read them and their top four bits set for the
    /// constant modes (`bi_apply_constant_modifiers`). The packer reads
    /// `constant_count` of them and, for a last constant quadword that is
    /// half used, the word after (which `bi_apply_constant_modifiers` may
    /// have given top bits).
    pub constants: [u64; 8],
    pub constant_count: u8,
    /// The PC-relative constant: the branch offset goes into its high 32
    /// bits, and as index 0 it is the M field's PC mode (4).
    pub pcrel_idx: Option<u8>,
    /// The block the clause's last instruction branches to; read on the
    /// last clause of a block only (others refuse it).
    pub branch_target: Option<usize>,
    /// The scoreboard slot of the clause's message (0 to 7).
    pub scoreboard_id: u8,
    /// The slots a clause before this one waits on before it (the header of
    /// each clause whose next clause this is).
    pub dependencies: u8,
    pub flow_control: Flow,
    /// Whether the hardware may prefetch the next clause (written only when
    /// there is one).
    pub next_clause_prefetch: bool,
    /// Whether the clause before this one waits for the messages to read
    /// their staging registers (written in the header of each clause whose
    /// next clause this is).
    pub staging_barrier: bool,
    pub message_type: MessageType,
    /// Terminate discarded threads.
    pub td: bool,
    /// Flush to zero (the header's `ftz_hsa`).
    pub ftz: bool,
}

impl Clause {
    /// A clause of these tuples with no constant and every header field
    /// zero.
    pub fn new(tuples: Vec<Tuple>) -> Clause {
        Clause {
            tuples,
            constants: [0; 8],
            constant_count: 0,
            pcrel_idx: None,
            branch_target: None,
            scoreboard_id: 0,
            dependencies: 0,
            flow_control: Flow::End,
            next_clause_prefetch: false,
            staging_barrier: false,
            message_type: MessageType::None,
            td: false,
            ftz: false,
        }
    }
}

/// A block: its clauses and the blocks control may go to after it (Mesa's
/// `successors`; the header of its last clause is made from their first
/// clauses).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Block {
    pub clauses: Vec<Clause>,
    pub successors: [Option<usize>; 2],
}

/// A program: its blocks in layout order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Shader {
    pub blocks: Vec<Block>,
}

/// What the packer needs of the GPU and the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// The GPU has only the old form of `CLPER.i32` (`CLPER_OLD.i32`):
    /// BIFROST_LIMITED_CLPER, set for the G71, G72 and G31
    /// (bi_quirks.h `bifrost_get_quirks`).
    pub limited_clper: bool,
    /// A blend shader: no `BLEND` return address is collected.
    pub is_blend: bool,
}

impl Target {
    /// The target of a GPU_ID (bi_quirks.h: arch major/minor 6.0, 6.2, 7.0).
    pub const fn for_gpu_id(gpu_id: u32, is_blend: bool) -> Target {
        let maj_min = ((gpu_id >> 28) << 4) | ((gpu_id >> 24) & 0xf);
        Target { limited_clper: matches!(maj_min, 0x60 | 0x62 | 0x70), is_blend }
    }
}

/// Where a refusal is: block, clause in the block, tuple in the clause.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loc {
    pub block: usize,
    pub clause: usize,
    pub tuple: Option<usize>,
}

/// Why a program does not pack; each is a Mesa assertion or `UNREACHABLE`
/// unless it says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackError {
    /// The instruction word does not encode (`bi_pack_<op>`).
    Encode { at: Loc, unit: Unit, err: EncodeError },
    /// The op is not of the slot's unit (`Cannot pack instruction as`).
    Unit { at: Loc, op: u16 },
    /// FMA sources 0 and 1 take no selector 2 (bi_pack_fma's assertion).
    FmaPort2 { at: Loc, src: usize },
    /// A register past r63.
    Register { at: Loc, reg: u8 },
    /// A register source the read ports do not serve (`Failed to find a
    /// free slot`, `Tried to access register with no port`).
    NoPort { at: Loc, reg: u8 },
    /// The FMA of the previous tuple writes slot 2 while slot 2 reads
    /// (bi_pack.c:137).
    ReadAndWriteSlot2 { at: Loc },
    /// No register control mode for the slots (`Invalid slot assignment`),
    /// or read ports 0 and 1 out of order (bi_pack.c:204-205, which the
    /// port flip before it rules out).
    RegisterMode { at: Loc },
    /// The first tuple's mode has bit 3 set (bi_pack.c:187).
    FirstTupleMode { at: Loc },
    /// Slots 2 and 3 must name the same register in this mode and do not
    /// (bi_pack.c:238), or must differ and do not (bi_pack.c:247).
    Slots23 { at: Loc, equal: bool },
    /// A staging register that is both read and written is not the
    /// destination (bi_pack.c:337).
    StagingNotDest { at: Loc },
    /// `CLPER_OLD.i32` on a GPU without the quirk, or `CLPER.i32` on one
    /// with it (bi_pack.c:615-617).
    Clper { at: Loc },
    /// No tuple, or more than eight.
    TupleCount { at: Loc },
    /// The constants need a quadword the tuple count's layout has no place
    /// for (bi_pack.c:404-407), or `constant_count` is past 8.
    Constants { at: Loc },
    /// A header field past its width: the scoreboard slot (3 bits) or a
    /// staging register (6 bits).
    HeaderField { at: Loc },
    /// A branch target with no PC-relative constant (bi_pack.c:383), or a
    /// PC-relative index past 7.
    PcrelIdx { at: Loc },
    /// A branch target or successor past the last block.
    NoBlock { at: Loc, block: usize },
    /// The last clause of a block has no instruction in its last two tuples
    /// (`bi_last_instr_in_clause`).
    NoLastInstruction { at: Loc },
    /// Not Mesa's: a branch target on a clause that is not the last of its
    /// block, which Mesa ignores.
    BranchNotLast { at: Loc },
    /// Not Mesa's: a branch to its own block after an earlier block with
    /// clauses; Mesa's `bi_block_offset` would count every earlier block.
    SelfBranch { at: Loc },
    /// A `BLEND` return address for a render target past 7, a second one
    /// for the same target, or one not 8-byte aligned (bi_pack.c:679-683).
    BlendReturn { at: Loc, target: u8 },
    /// The last clause is longer than the 128 bytes the prefetcher reads
    /// past it (`BIFROST_SHADER_PREFETCH - final_clause` would wrap).
    FinalClause { bytes: usize },
    /// A subword of a quadword format that does not exist or names a tuple
    /// past the clause's (the assertions of bi_pack_literal, bi_pack_upper,
    /// bi_pack_tuple_bits).
    Subword,
}

/// A packed tuple: 78 bits, the register block (35), the FMA word (23) and
/// the ADD word (20) (bi_pack.c:344-347).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PackedTuple {
    pub lo: u64,
    pub hi: u64,
}

/// A subword of a quadword format (bifrost.h `enum bi_clause_subword`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subword {
    /// A 3-bit literal.
    Literal(u8),
    /// The bits of a tuple that the subword's place takes.
    Tuple(u8),
    /// The clause header.
    Header,
    /// Zero.
    Reserved,
    /// Embedded constant 0.
    Constant,
    /// The M field (the mode of embedded constant 0).
    M,
    /// The Z bit of the last instruction quadword: 1 when no constant
    /// quadword follows (bi_pack.c:650; bifrost.h's comment says the
    /// opposite, Mesa's packer and disassembler agree on this).
    Z,
    /// The top three bits of a tuple.
    Upper(u8),
    /// The top three bits of tuples 2 and 3, and of 5 and 6.
    Upper23,
    Upper56,
}

/// One quadword format (bifrost.h `struct bi_clause_format`): its number,
/// its quadword index in the clause, the three tag fields (2, 3 and 3
/// bits), and the four subwords (60, 15, 30 and 15 bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClauseFormat {
    pub format: u8,
    pub pos: u8,
    pub tag_1: Subword,
    pub tag_2: Subword,
    pub tag_3: Subword,
    pub s0_s3: Subword,
    pub s4: Subword,
    pub s5_s6: Subword,
    pub s7: Subword,
}

/// One row of the format table, in bifrost.h's order of fields.
macro_rules! fmt {
    ($format:expr, $pos:expr, $t1:expr, $t2:expr, $t3:expr, $s03:expr, $s4:expr, $s56:expr, $s7:expr) => {
        ClauseFormat {
            format: $format,
            pos: $pos,
            tag_1: $t1,
            tag_2: $t2,
            tag_3: $t3,
            s0_s3: $s03,
            s4: $s4,
            s5_s6: $s56,
            s7: $s7,
        }
    };
}

/// bifrost.h `bi_clause_formats`.
pub const CLAUSE_FORMATS: [ClauseFormat; 14] = {
    use Subword::{Constant as EC, Header as H, Literal as L, Reserved as R, Tuple as T, Upper as U, M, Z};
    [
        fmt!(0, 0, L(0), L(5), U(0), T(0), T(0), H, H),
        fmt!(0, 0, Z, L(1), U(0), T(0), T(0), H, H),
        fmt!(1, 1, Z, L(0), L(3), T(1), T(1), R, U(1)),
        fmt!(2, 1, L(0), L(4), U(1), T(1), T(1), T(2), T(2)),
        fmt!(3, 2, Z, L(0), L(4), EC, M, T(2), U(2)),
        fmt!(4, 2, L(0), L(0), L(1), T(3), T(3), T(2), Subword::Upper23),
        fmt!(4, 2, Z, L(0), L(5), T(3), T(3), T(2), Subword::Upper23),
        fmt!(5, 2, L(2), U(3), U(2), T(3), T(3), T(2), EC),
        fmt!(6, 3, Z, L(2), U(4), T(4), T(4), EC, EC),
        fmt!(7, 3, L(1), L(4), U(4), T(4), T(4), T(5), T(5)),
        fmt!(8, 4, Z, L(0), L(6), EC, M, T(5), U(5)),
        fmt!(9, 4, Z, L(0), L(7), T(6), T(6), T(5), Subword::Upper56),
        fmt!(10, 4, L(3), U(6), U(5), T(6), T(6), T(5), EC),
        fmt!(11, 5, Z, L(3), U(7), T(7), T(7), EC, EC),
    ]
};

/// The formats of a clause of n tuples, by quadword (bi_pack.c:632-639).
pub const FORMATS_BY_COUNT: [&[u8]; 8] =
    [&[1], &[0, 2], &[0, 3, 4], &[0, 3, 6], &[0, 3, 7, 8], &[0, 3, 5, 9, 10], &[0, 3, 5, 9, 11], &[0, 3, 5, 9, 12, 13]];

/// The position field of a constant quadword, by tuple count and constant
/// quadword (bi_pack.c:399-401); 0 past the layout but for one tuple's
/// first.
pub const CONSTANT_POS: [[u8; 3]; 8] =
    [[0, 0, 0], [1, 0, 0], [3, 0, 0], [2, 5, 0], [4, 8, 0], [7, 11, 14], [6, 10, 13], [9, 12, 0]];

/// The tags of a constant quadword: more follow, or it is the last
/// (bifrost.h BIFROST_FMTC_CONSTANTS, BIFROST_FMTC_FINAL).
pub const FMTC_CONSTANTS: u8 = 0b0011;
pub const FMTC_FINAL: u8 = 0b0111;

/// Whether embedded constant 0 rides in the instruction quadwords of a
/// clause of this many tuples (bi_layout.c `bi_ec0_packed`).
pub const fn ec0_packed(tuple_count: usize) -> bool {
    matches!(tuple_count, 3 | 5 | 6 | 8)
}

/// The quadwords of a clause (bi_layout.c `bi_clause_quadwords`).
pub fn clause_quadwords(tuple_count: usize, constant_count: usize) -> usize {
    let x = tuple_count;
    let y = x - if x >= 7 {
        2
    } else if x >= 4 {
        1
    } else {
        0
    };
    let mut constants = constant_count;
    if x != 4 && x != 7 && x >= 3 && constants > 0 {
        constants -= 1;
    }
    y + constants.div_ceil(2)
}

/// The top four bits of the FAU index of embedded constant `idx` (the
/// 64-bit constant, two to a constant quadword); the low four are the
/// constant's own (bifrost.h:597-604 `bi_constant_field`).
pub const fn constant_field(idx: usize) -> Option<u8> {
    const VALUES: [u8; 6] = [4, 5, 6, 7, 2, 3];
    if idx < 6 {
        Some(VALUES[idx] << 4)
    } else {
        None
    }
}

/// An operation of slot 2 or 3 (bifrost.h `enum bifrost_reg_op`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum RegOp {
    #[default]
    Idle = 0,
    Read = 1,
    Write = 2,
    WriteLo = 3,
    WriteHi = 4,
}

/// What slots 2 and 3 do (bifrost.h `struct bifrost_reg_ctrl_23`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Slot23 {
    pub slot2: RegOp,
    pub slot3: RegOp,
    /// Slot 3's write is the FMA's.
    pub slot3_fma: bool,
}

const fn s23(slot2: RegOp, slot3: RegOp, slot3_fma: bool) -> Slot23 {
    Slot23 { slot2, slot3, slot3_fma }
}

/// bifrost.h `bifrost_reg_ctrl_lut`: the register control modes (an entry
/// Mesa leaves out is all idle and not FMA, which no assignment is).
pub const REG_CTRL_LUT: [Slot23; 32] = {
    use RegOp::{Idle as I, Read as R, Write as W, WriteHi as WH, WriteLo as WL};
    [
        s23(I, I, false),
        s23(R, WL, true),
        s23(R, WH, true),
        s23(R, W, true),
        s23(R, WL, false),
        s23(R, WH, false),
        s23(R, W, false),
        s23(WL, WL, false),
        s23(WL, WH, false),
        s23(WL, W, false),
        s23(WH, WL, false),
        s23(WH, WH, false),
        s23(WH, W, false),
        s23(W, WL, false),
        s23(W, WH, false),
        s23(W, W, false),
        s23(I, I, true),
        s23(I, W, true),
        s23(I, WL, true),
        s23(I, WH, true),
        s23(R, I, false),
        s23(I, W, false),
        s23(I, WL, false),
        s23(I, WH, false),
        s23(WL, WH, false),
        s23(I, I, false),
        s23(WH, WL, false),
        s23(I, I, true),
        s23(I, I, false),
        s23(I, I, false),
        s23(I, I, false),
        s23(I, I, false),
    ]
};

/// bifrost.h `BIFROST_IDLE_1` and `BIFROST_IDLE`.
const MODE_IDLE_1: u8 = 16;
const MODE_IDLE: u8 = 27;

/// A tuple's register block (compiler.h `bi_registers`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Registers {
    pub slot: [u8; 4],
    /// Slots 0 and 1 read.
    pub enabled: [bool; 2],
    pub slot23: Slot23,
    pub fau_idx: u8,
    /// The block of the first tuple: its writes are the last tuple's.
    pub first_instruction: bool,
}

/// The register control mode of a block (bi_pack.c `bi_pack_register_mode`).
fn register_mode(r: &Registers, at: Loc) -> Result<u8, PackError> {
    if r.slot23.slot2 == RegOp::Idle && r.slot23.slot3 == RegOp::Idle {
        return Ok(if r.first_instruction { MODE_IDLE_1 } else { MODE_IDLE });
    }
    // Mesa's memcmp also compares the padding of the LUT's entries and of
    // the tuple's (both zero); the unlisted entries (all idle, not FMA)
    // are never asked for, idle being taken above.
    REG_CTRL_LUT.iter().position(|e| *e == r.slot23).map(|i| i as u8).ok_or(PackError::RegisterMode { at })
}

/// The 35 bits of a register block (bi_pack.c `bi_pack_registers`).
pub fn pack_registers(regs: Registers, at: Loc) -> Result<u64, PackError> {
    let mut regs = regs;
    let mode = register_mode(&regs, at)?;
    let (ctrl, r2_equals_r3) = if regs.first_instruction {
        if mode & 0x8 != 0 {
            return Err(PackError::FirstTupleMode { at });
        }
        ((mode & 0x7) | ((mode & 0x10) >> 1), !(regs.slot23.slot2 != RegOp::Idle && regs.slot23.slot3 != RegOp::Idle))
    } else {
        (mode & 0xf, mode & 0x10 != 0)
    };
    let (s_ctrl, reg0, reg1);
    if regs.enabled[1] {
        // bi_flip_slots ran before: slot 1 above slot 0 (the 63-x trick
        // needs it; equal registers share one port and never get here).
        if regs.slot[1] <= regs.slot[0] || !regs.enabled[0] {
            return Err(PackError::RegisterMode { at });
        }
        if regs.slot[0] > 31 {
            regs.slot[0] = 63 - regs.slot[0];
            regs.slot[1] = 63 - regs.slot[1];
        }
        s_ctrl = ctrl;
        reg1 = regs.slot[1];
        reg0 = regs.slot[0];
    } else {
        s_ctrl = 0;
        let mut r1 = ctrl << 2;
        let mut r0 = 0;
        if regs.enabled[0] {
            r1 |= regs.slot[0] >> 5;
            r0 = regs.slot[0] & 0b11111;
        } else {
            r1 |= 1 << 1;
        }
        reg1 = r1;
        reg0 = r0;
    }
    let both = regs.slot23.slot2 != RegOp::Idle && regs.slot23.slot3 != RegOp::Idle;
    if r2_equals_r3 {
        if regs.slot[3] != regs.slot[2] && both {
            return Err(PackError::Slots23 { at, equal: true });
        }
        if regs.slot23.slot2 != RegOp::Idle {
            regs.slot[3] = regs.slot[2];
        } else {
            regs.slot[2] = regs.slot[3];
        }
    } else if !regs.first_instruction && regs.slot[2] == regs.slot[3] {
        return Err(PackError::Slots23 { at, equal: false });
    }
    // struct bifrost_regs: fau_idx 8, reg3 6, reg2 6, reg0 5, reg1 6, ctrl 4.
    Ok(u64::from(regs.fau_idx)
        | u64::from(regs.slot[3]) << 8
        | u64::from(regs.slot[2]) << 14
        | u64::from(reg0) << 20
        | u64::from(reg1) << 25
        | u64::from(s_ctrl) << 31)
}

fn reg_of(src: Src, at: Loc) -> Result<Option<u8>, PackError> {
    match src {
        Src::Reg(r) if r >= 64 => Err(PackError::Register { at, reg: r }),
        Src::Reg(r) => Ok(Some(r)),
        _ => Ok(None),
    }
}

/// bi_pack.c `bi_assign_slot_read`.
fn assign_slot_read(regs: &mut Registers, reg: u8, at: Loc) -> Result<(), PackError> {
    for i in 0..2 {
        if regs.slot[i] == reg && regs.enabled[i] {
            return Ok(());
        }
    }
    if regs.slot[2] == reg && regs.slot23.slot2 == RegOp::Read {
        return Ok(());
    }
    for i in 0..2 {
        if !regs.enabled[i] {
            regs.slot[i] = reg;
            regs.enabled[i] = true;
            return Ok(());
        }
    }
    // Slot 3 is never assigned before the reads, so a third register
    // always takes slot 2 here; Mesa's fourth overwrites it and fails at
    // bi_get_src_slot on the third. Refused at once.
    if regs.slot23.slot3 == RegOp::Idle && regs.slot23.slot2 != RegOp::Read {
        regs.slot[2] = reg;
        regs.slot23.slot2 = RegOp::Read;
        return Ok(());
    }
    Err(PackError::NoPort { at, reg })
}

/// The register sources an instruction reads through the ports, in Mesa's
/// order (its sources but an ADD's staging source; `BLEND`'s pseudo
/// source is not one of the table's).
fn port_reads(ins: &Instruction) -> impl Iterator<Item = Src> + '_ {
    ins.srcs[..ins.op().srcs.len()].iter().copied()
}

/// bi_pack.c `bi_assign_slots`, `bi_flip_slots` and the FAU index: the
/// register block of `now`, whose writes are `prev`'s.
pub fn assign_slots(now: &Tuple, prev: &Tuple, first: bool, at: Loc) -> Result<Registers, PackError> {
    let mut regs = Registers::default();
    for ins in now.fma.iter().chain(now.add.iter()) {
        for s in port_reads(ins) {
            if let Some(r) = reg_of(s, at)? {
                assign_slot_read(&mut regs, r, at)?;
            }
        }
    }
    if let Some(add) = &prev.add {
        let write_dreg = add.op().staging.write;
        if add.op().dests > 0 && (!write_dreg || is_op(add, "ATEST")) {
            if let Some(d) = add.dest {
                check_reg(d, at)?;
                regs.slot[3] = d;
                regs.slot23.slot3 = RegOp::Write;
            }
        }
    }
    if let Some(fma) = &prev.fma {
        if let Some(d) = fma.dest.filter(|_| fma.op().dests > 0) {
            check_reg(d, at)?;
            if regs.slot23.slot3 != RegOp::Idle {
                if regs.slot23.slot2 != RegOp::Idle {
                    return Err(PackError::ReadAndWriteSlot2 { at });
                }
                regs.slot[2] = d;
                regs.slot23.slot2 = RegOp::Write;
            } else {
                regs.slot[3] = d;
                regs.slot23.slot3 = RegOp::Write;
                regs.slot23.slot3_fma = true;
            }
        }
    }
    regs.fau_idx = now.fau_idx;
    regs.first_instruction = first;
    if regs.enabled[0] && regs.enabled[1] && regs.slot[1] < regs.slot[0] {
        regs.slot.swap(0, 1);
    }
    Ok(regs)
}

fn check_reg(r: u8, at: Loc) -> Result<(), PackError> {
    if r >= 64 {
        return Err(PackError::Register { at, reg: r });
    }
    Ok(())
}

fn is_op(ins: &Instruction, name: &str) -> bool {
    ins.op().name == name
}

/// bi_pack.c `bi_get_src_slot`.
fn src_selector(regs: &Registers, src: Src, at: Loc) -> Result<u8, PackError> {
    let Src::Reg(r) = src else {
        return Ok(src.selector().unwrap());
    };
    if regs.slot[0] == r && regs.enabled[0] {
        Ok(0)
    } else if regs.slot[1] == r && regs.enabled[1] {
        Ok(1)
    } else if regs.slot[2] == r && regs.slot23.slot2 == RegOp::Read {
        Ok(2)
    } else {
        Err(PackError::NoPort { at, reg: r })
    }
}

fn nop(unit: Unit) -> u16 {
    OPS.iter().position(|o| o.unit == unit && o.name == "NOP").expect("the table has both NOPs") as u16
}

/// One instruction word (bi_packer.c.py `bi_pack_fma` / `bi_pack_add`).
fn pack_word(ins: Option<&Instruction>, unit: Unit, regs: &Registers, at: Loc) -> Result<u32, PackError> {
    let i = match ins {
        None => Instr::new(nop(unit)),
        Some(ins) => {
            let op = ins.op();
            if op.unit != unit {
                return Err(PackError::Unit { at, op: ins.op });
            }
            let mut i = Instr { op: ins.op, mods: ins.mods, srcs: [0; MAX_SRCS], imms: ins.imms };
            for (s, src) in ins.srcs[..op.srcs.len()].iter().enumerate() {
                // bi_pack_add passes three sources and a fourth of 0.
                if unit == Unit::Add && s == 3 {
                    continue;
                }
                i.srcs[s] = src_selector(regs, *src, at)?;
                if unit == Unit::Fma && s < 2 && i.srcs[s] == 2 {
                    return Err(PackError::FmaPort2 { at, src: s });
                }
            }
            i
        }
    };
    encode(&i).map(|p| p.word).map_err(|err| PackError::Encode { at, unit, err })
}

/// The clause state the tuples set: the header's staging register.
struct TupleState {
    staging_register: u8,
}

/// bi_pack.c `bi_pack_tuple` (with the CLPER check of `bi_pack_clause`).
fn pack_tuple(
    st: &mut TupleState,
    tuple: &Tuple,
    prev: &Tuple,
    first: bool,
    target: &Target,
    at: Loc,
) -> Result<PackedTuple, PackError> {
    let regs = assign_slots(tuple, prev, first, at)?;
    let reg = pack_registers(regs, at)?;
    let fma = pack_word(tuple.fma.as_ref(), Unit::Fma, &regs, at)?;
    let add = pack_word(tuple.add.as_ref(), Unit::Add, &regs, at)?;
    if let Some(a) = &tuple.add {
        let op = a.op();
        let sr_read = op.staging.read;
        let sr_write = op.staging.write && a.dest.is_some();
        if let Some(s) = a.staging.filter(|_| sr_read) {
            check_reg(s, at)?;
            st.staging_register = s;
            if sr_write && a.dest != a.staging {
                return Err(PackError::StagingNotDest { at });
            }
        } else if sr_write {
            st.staging_register = a.dest.unwrap();
        }
        if (op.name == "CLPER_OLD.i32" && !target.limited_clper) || (op.name == "CLPER.i32" && target.limited_clper) {
            return Err(PackError::Clper { at });
        }
    }
    let add = u64::from(add);
    Ok(PackedTuple { lo: reg | u64::from(fma) << 35 | (add & 0b11_1111) << 58, hi: add >> 6 })
}

/// bi_pack.c `bi_pack_literal`.
pub fn pack_literal(s: Subword) -> Result<u8, PackError> {
    match s {
        Subword::Literal(x) if x <= 7 => Ok(x),
        _ => Err(PackError::Subword),
    }
}

fn tuple_at(tuples: &[PackedTuple], val: u8) -> Result<PackedTuple, PackError> {
    tuples.get(val as usize).copied().ok_or(PackError::Subword)
}

fn clause_upper(tuples: &[PackedTuple], val: u8) -> Result<u8, PackError> {
    Ok((tuple_at(tuples, val)?.hi >> 11) as u8)
}

/// bi_pack.c `bi_pack_upper`: the top three bits of a tuple (bits 75-77).
pub fn pack_upper(s: Subword, tuples: &[PackedTuple]) -> Result<u8, PackError> {
    match s {
        Subword::Upper(x) if x <= 7 => clause_upper(tuples, x),
        _ => Err(PackError::Subword),
    }
}

/// bi_pack.c `bi_pack_tuple_bits`: `nbits` bits of a tuple from `offset`.
pub fn pack_tuple_bits(s: Subword, tuples: &[PackedTuple], offset: u32, nbits: u32) -> Result<u64, PackError> {
    let Subword::Tuple(val) = s else {
        return Err(PackError::Subword);
    };
    let t = tuple_at(tuples, val)?;
    if offset + nbits >= 78 || nbits > 64 {
        return Err(PackError::Subword);
    }
    let lo = t.lo >> offset;
    let hi = if offset == 0 {
        0
    } else if offset > 64 {
        t.hi >> (offset - 64)
    } else {
        t.hi << (64 - offset)
    };
    let mask = if nbits == 64 { u64::MAX } else { (1u64 << nbits) - 1 };
    Ok((lo | hi) & mask)
}

fn pack_lu(s: Subword, tuples: &[PackedTuple]) -> Result<u8, PackError> {
    match s {
        Subword::Upper(_) => pack_upper(s, tuples),
        _ => pack_literal(s),
    }
}

/// bi_pack.c `bi_pack_sync`: the tag byte.
pub fn pack_sync(t1: Subword, t2: Subword, t3: Subword, tuples: &[PackedTuple], z: bool) -> Result<u8, PackError> {
    let mut sync = pack_lu(t3, tuples)? | pack_lu(t2, tuples)? << 3;
    if t1 == Subword::Z {
        sync |= u8::from(z) << 6;
    } else {
        sync |= pack_literal(t1)? << 6;
    }
    Ok(sync)
}

fn pack_t_ec(s: Subword, tuples: &[PackedTuple], ec0: u64) -> Result<u64, PackError> {
    if s == Subword::Constant {
        Ok(ec0)
    } else {
        pack_tuple_bits(s, tuples, 0, 60)
    }
}

fn pack_subwords_56(
    s: Subword,
    tuples: &[PackedTuple],
    header: u64,
    ec0: u64,
    tuple_subword: u32,
) -> Result<u32, PackError> {
    Ok(match s {
        Subword::Header => (header & ((1 << 30) - 1)) as u32,
        Subword::Reserved => 0,
        Subword::Constant => ((ec0 >> 15) & ((1 << 30) - 1)) as u32,
        _ => pack_tuple_bits(s, tuples, tuple_subword * 15, 30)? as u32,
    })
}

#[allow(clippy::too_many_arguments)]
fn pack_subword(
    s: Subword,
    format: u8,
    tuples: &[PackedTuple],
    header: u64,
    ec0: u64,
    m0: u8,
    tuple_subword: u32,
) -> Result<u16, PackError> {
    Ok(match s {
        Subword::Header => (header >> 30) as u16,
        Subword::M => u16::from(m0),
        Subword::Constant => {
            if format == 5 || format == 10 {
                (ec0 & ((1 << 15) - 1)) as u16
            } else {
                (ec0 >> (15 + 30)) as u16
            }
        }
        Subword::Upper23 => u16::from(clause_upper(tuples, 2)?) << 12 | u16::from(clause_upper(tuples, 3)?) << 9,
        Subword::Upper56 => u16::from(clause_upper(tuples, 5)?) << 12 | u16::from(clause_upper(tuples, 6)?) << 9,
        Subword::Upper(_) => u16::from(pack_upper(s, tuples)?) << 12,
        _ => pack_tuple_bits(s, tuples, tuple_subword * 15, 15)? as u16,
    })
}

/// bi_pack.c `bi_pack_format`: one quadword of format `index` of
/// [`CLAUSE_FORMATS`], appended as two little-endian 64-bit words. `ec0`
/// is embedded constant 0 without its low four bits.
#[allow(clippy::too_many_arguments)]
pub fn pack_format(
    out: &mut Vec<u8>,
    index: usize,
    tuples: &[PackedTuple],
    header: u64,
    ec0: u64,
    m0: u8,
    z: bool,
) -> Result<(), PackError> {
    let f = CLAUSE_FORMATS.get(index).ok_or(PackError::Subword)?;
    let sync = pack_sync(f.tag_1, f.tag_2, f.tag_3, tuples, z)?;
    let s0_s3 = pack_t_ec(f.s0_s3, tuples, ec0)?;
    let s4 = pack_subword(f.s4, f.format, tuples, header, ec0, m0, 4)?;
    let s5_s6 = pack_subwords_56(f.s5_s6, tuples, header, ec0, if f.format == 2 || f.format == 7 { 0 } else { 3 })?;
    let s7 = pack_subword(f.s7, f.format, tuples, header, ec0, m0, 2)?;
    let lo = u64::from(sync) | (s0_s3 & ((1 << 56) - 1)) << 8;
    let hi = s0_s3 >> 56 | u64::from(s4) << 4 | u64::from(s5_s6) << 19 | u64::from(s7) << 49;
    out.extend_from_slice(&lo.to_le_bytes());
    out.extend_from_slice(&hi.to_le_bytes());
    Ok(())
}

/// bi_pack.c `bi_pack_constants`: constant quadword `word_idx` of
/// `constant_words`.
pub fn pack_constants(
    out: &mut Vec<u8>,
    tuple_count: usize,
    constants: &[u64; 8],
    word_idx: usize,
    constant_words: usize,
    ec0_packed: bool,
    at: Loc,
) -> Result<(), PackError> {
    let index = (word_idx << 1) + usize::from(ec0_packed);
    let more = word_idx + 1 < constant_words;
    if !(1..=8).contains(&tuple_count) || word_idx >= 3 {
        return Err(PackError::Constants { at });
    }
    let pos = CONSTANT_POS[tuple_count - 1][word_idx];
    if pos == 0 && !(tuple_count == 1 && word_idx == 0) {
        return Err(PackError::Constants { at });
    }
    let tag = if more { FMTC_CONSTANTS } else { FMTC_FINAL };
    let (imm_1, imm_2) = (constants[index] >> 4, constants[index + 1] >> 4);
    let lo = u64::from(pos) | u64::from(tag) << 4 | imm_1 << 8;
    let hi = imm_1 >> 56 | imm_2 << 4;
    out.extend_from_slice(&lo.to_le_bytes());
    out.extend_from_slice(&hi.to_le_bytes());
    Ok(())
}

/// The clause header's fields (bifrost.h `struct bifrost_header`), as
/// bi_pack.c `bi_pack_header` fills them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub flush_to_zero: u8,
    pub suppress_inf: bool,
    pub suppress_nan: bool,
    pub float_exceptions: u8,
    pub flow_control: u8,
    pub terminate_discarded_threads: bool,
    pub next_clause_prefetch: bool,
    pub staging_barrier: bool,
    pub staging_register: u8,
    pub dependency_wait: u8,
    pub dependency_slot: u8,
    pub message_type: u8,
    pub next_message_type: u8,
}

impl Header {
    /// The 45 bits (zero1 5, flush_to_zero 2, suppress_inf, suppress_nan,
    /// float_exceptions 2, flow_control 3, zero2, td, ncph,
    /// staging_barrier, staging_register 6, dependency_wait 8,
    /// dependency_slot 3, message_type 5, next_message_type 5).
    pub fn bits(&self) -> u64 {
        u64::from(self.flush_to_zero & 3) << 5
            | u64::from(self.suppress_inf) << 7
            | u64::from(self.suppress_nan) << 8
            | u64::from(self.float_exceptions & 3) << 9
            | u64::from(self.flow_control & 7) << 11
            | u64::from(self.terminate_discarded_threads) << 15
            | u64::from(self.next_clause_prefetch) << 16
            | u64::from(self.staging_barrier) << 17
            | u64::from(self.staging_register & 63) << 18
            | u64::from(self.dependency_wait) << 24
            | u64::from(self.dependency_slot & 7) << 32
            | u64::from(self.message_type & 31) << 35
            | u64::from(self.next_message_type & 31) << 40
    }

    /// The fields of 45 header bits, and whether the two reserved fields
    /// are zero.
    pub fn from_bits(b: u64) -> (Header, bool) {
        let f = |pos: u32, size: u32| ((b >> pos) & ((1 << size) - 1)) as u8;
        let h = Header {
            flush_to_zero: f(5, 2),
            suppress_inf: f(7, 1) != 0,
            suppress_nan: f(8, 1) != 0,
            float_exceptions: f(9, 2),
            flow_control: f(11, 3),
            terminate_discarded_threads: f(15, 1) != 0,
            next_clause_prefetch: f(16, 1) != 0,
            staging_barrier: f(17, 1) != 0,
            staging_register: f(18, 6),
            dependency_wait: f(24, 8),
            dependency_slot: f(32, 3),
            message_type: f(35, 5),
            next_message_type: f(40, 5),
        };
        (h, f(0, 5) == 0 && f(14, 1) == 0 && b >> 45 == 0)
    }
}

/// bi_pack.c `bi_pack_header`.
fn pack_header(clause: &Clause, staging_register: u8, next_1: Option<&Clause>, next_2: Option<&Clause>) -> u64 {
    let mut dependency_wait = next_1.map_or(0, |c| c.dependencies) | next_2.map_or(0, |c| c.dependencies);
    if clause.message_type == MessageType::Barrier {
        dependency_wait |= 1 << 7;
    }
    let staging_barrier = next_1.is_some_and(|c| c.staging_barrier) || next_2.is_some_and(|c| c.staging_barrier);
    Header {
        flow_control: if next_1.is_none() && next_2.is_none() { Flow::End } else { clause.flow_control } as u8,
        terminate_discarded_threads: clause.td,
        next_clause_prefetch: clause.next_clause_prefetch && next_1.is_some(),
        staging_barrier,
        staging_register,
        dependency_wait,
        dependency_slot: clause.scoreboard_id,
        message_type: clause.message_type as u8,
        next_message_type: next_1.map_or(0, |c| c.message_type as u8),
        flush_to_zero: if clause.ftz { 2 } else { 0 },
        ..Header::default()
    }
    .bits()
}

/// bi_pack.c `bi_pack_clause`: the clause's quadwords, appended.
/// `constants` is the clause's, with the branch offset fixed up.
#[allow(clippy::too_many_arguments)]
fn pack_clause(
    clause: &Clause,
    constants: &[u64; 8],
    next_1: Option<&Clause>,
    next_2: Option<&Clause>,
    target: &Target,
    out: &mut Vec<u8>,
    at: Loc,
) -> Result<(), PackError> {
    let n = clause.tuples.len();
    if !(1..=8).contains(&n) {
        return Err(PackError::TupleCount { at });
    }
    if clause.scoreboard_id > 7 {
        return Err(PackError::HeaderField { at });
    }
    let mut st = TupleState { staging_register: 0 };
    let mut ins = [PackedTuple::default(); 8];
    for (i, slot) in ins.iter_mut().enumerate().take(n) {
        let prev = if i == 0 { n } else { i } - 1;
        let at = Loc { tuple: Some(i), ..at };
        *slot = pack_tuple(&mut st, &clause.tuples[i], &clause.tuples[prev], i == 0, target, at)?;
    }
    let ec0p = ec0_packed(n);
    let mut constant_count = usize::from(clause.constant_count);
    if constant_count > 8 {
        return Err(PackError::Constants { at });
    }
    if ec0p {
        constant_count = constant_count.max(1);
    }
    let constant_quads = (constant_count - usize::from(ec0p)).div_ceil(2);
    let header = pack_header(clause, st.staging_register, next_1, next_2);
    let ec0 = constants[0] >> 4;
    let m0 = if clause.pcrel_idx == Some(0) { 4 } else { 0 };
    let tuples = &ins[..n];
    let formats = FORMATS_BY_COUNT[n - 1];
    for (pos, &idx) in formats.iter().enumerate() {
        // bi_pack.c:645-647, true of the table.
        debug_assert_eq!(usize::from(CLAUSE_FORMATS[idx as usize].pos), pos);
        debug_assert_eq!(CLAUSE_FORMATS[idx as usize].tag_1 == Subword::Z, pos == formats.len() - 1);
        pack_format(out, idx as usize, tuples, header, ec0, m0, constant_quads == 0)?;
    }
    for pos in 0..constant_quads {
        pack_constants(out, n, constants, pos, constant_quads, ec0p, at)?;
    }
    Ok(())
}

/// The first clause from `block` on in layout order (bir.c
/// `bi_next_clause` with no clause).
fn first_clause_from(shader: &Shader, block: Option<usize>) -> Option<&Clause> {
    shader.blocks.get(block?..)?.iter().find_map(|b| b.clauses.first())
}

/// bi_layout.c `bi_block_offset`: quadwords from the start of clause
/// `clause` of block `start` to the start of block `target`.
fn block_offset(shader: &Shader, start: usize, clause: usize, target: usize) -> isize {
    let q = |c: &Clause| clause_quadwords(c.tuples.len(), usize::from(c.constant_count)) as isize;
    let mut ret = 0;
    if target > start {
        ret += shader.blocks[start].clauses[clause..].iter().map(q).sum::<isize>();
        ret += shader.blocks[start + 1..target].iter().flat_map(|b| &b.clauses).map(q).sum::<isize>();
    } else {
        ret -= shader.blocks[start].clauses[..clause].iter().map(q).sum::<isize>();
        for b in (0..start).rev() {
            ret -= shader.blocks[b].clauses.iter().map(q).sum::<isize>();
            if b == target {
                break;
            }
        }
    }
    ret
}

/// The last instruction of a clause (compiler.h `bi_last_instr_in_clause`).
fn has_last_instr(c: &Clause) -> bool {
    let n = c.tuples.len();
    let some = |t: &Tuple| t.add.is_some() || t.fma.is_some();
    some(&c.tuples[n - 1]) || (n >= 2 && some(&c.tuples[n - 2]))
}

/// What packing told besides the bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packed {
    /// The bytes of the last clause (bi_pack's return value).
    pub final_clause: usize,
    /// Per `BLEND` of a fragment shader followed by another clause of its
    /// block: its render target and the byte offset in `out` after its
    /// clause, the blend shader's return address (`bi_collect_blend_ret_addr`).
    pub blend_returns: Vec<(u8, usize)>,
}

/// bi_pack.c `bi_pack`: the clauses of every block in order, appended to
/// `out` (which may hold earlier programs: the return addresses count from
/// its start).
pub fn pack(shader: &Shader, target: &Target, out: &mut Vec<u8>) -> Result<Packed, PackError> {
    let mut packed = Packed::default();
    let mut previous_size = out.len();
    let nb = shader.blocks.len();
    for (bi, block) in shader.blocks.iter().enumerate() {
        for s in block.successors.iter().flatten() {
            if *s >= nb {
                return Err(PackError::NoBlock { at: Loc { block: bi, ..Loc::default() }, block: *s });
            }
        }
        let nc = block.clauses.len();
        for (ci, clause) in block.clauses.iter().enumerate() {
            let at = Loc { block: bi, clause: ci, tuple: None };
            let is_last = ci + 1 == nc;
            if !(1..=8).contains(&clause.tuples.len()) {
                return Err(PackError::TupleCount { at });
            }
            if clause.pcrel_idx.is_some_and(|p| p >= 8) {
                return Err(PackError::PcrelIdx { at });
            }
            let mut constants = clause.constants;
            // bi_assign_branch_offset, for the last clause of the block.
            if is_last {
                if !has_last_instr(clause) {
                    return Err(PackError::NoLastInstruction { at });
                }
                if let Some(t) = clause.branch_target {
                    if t >= nb {
                        return Err(PackError::NoBlock { at, block: t });
                    }
                    if t == bi && shader.blocks[..bi].iter().any(|b| !b.clauses.is_empty()) {
                        return Err(PackError::SelfBranch { at });
                    }
                    let p = clause.pcrel_idx.ok_or(PackError::PcrelIdx { at })?;
                    let bytes = (block_offset(shader, bi, ci, t) * 16) as i32;
                    let raw = (bytes as u32) & !0xF000_0000;
                    constants[p as usize] |= u64::from(raw) << 32;
                }
            } else if clause.branch_target.is_some() {
                return Err(PackError::BranchNotLast { at });
            }
            let (next_1, next_2) = if is_last {
                (first_clause_from(shader, block.successors[0]), first_clause_from(shader, block.successors[1]))
            } else {
                (Some(&block.clauses[ci + 1]), None)
            };
            previous_size = out.len();
            pack_clause(clause, &constants, next_1, next_2, target, out, at)?;
            if !is_last && !target.is_blend {
                if let Some(add) = &clause.tuples[clause.tuples.len() - 1].add {
                    if is_op(add, "BLEND") {
                        let loc = add.blend_target;
                        let offset = out.len();
                        if loc >= 8 || packed.blend_returns.iter().any(|&(t, _)| t == loc) || offset & 7 != 0 {
                            return Err(PackError::BlendReturn { at, target: loc });
                        }
                        packed.blend_returns.push((loc, offset));
                    }
                }
            }
        }
    }
    packed.final_clause = out.len() - previous_size;
    Ok(packed)
}

/// How many bytes the shader core prefetches past the start of the last
/// clause (bifrost_compile.c BIFROST_SHADER_PREFETCH).
pub const SHADER_PREFETCH: usize = 128;

/// A whole program (bifrost_compile.c `bi_pack_clauses`): [`pack`], then
/// zeros up to [`SHADER_PREFETCH`] bytes past the start of the last clause
/// when anything was packed. Also the first clause's waits on slots 6 and
/// 7, which a fragment shader's renderer state carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub packed: Packed,
    pub wait_6: bool,
    pub wait_7: bool,
}

pub fn pack_program(shader: &Shader, target: &Target, out: &mut Vec<u8>) -> Result<Program, PackError> {
    let offset = out.len();
    let packed = pack(shader, target, out)?;
    let first_deps = first_clause_from(shader, Some(0)).map_or(0, |c| c.dependencies);
    if packed.final_clause > SHADER_PREFETCH {
        return Err(PackError::FinalClause { bytes: packed.final_clause });
    }
    if out.len() > offset {
        out.resize(out.len() + SHADER_PREFETCH - packed.final_clause, 0);
    }
    Ok(Program { packed, wait_6: first_deps & (1 << 6) != 0, wait_7: first_deps & (1 << 7) != 0 })
}
