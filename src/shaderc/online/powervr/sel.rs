// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2024 Imagination Technologies Ltd.
// SPDX-FileCopyrightText: 2025 Imagination Technologies Ltd.
// Derived from Mesa 26.2.1 src/imagination/pco/ (MIT).
// The upstream part stays under its licence (LICENSES/MIT.txt); our
// changes are Apache-2.0. See NOTICE.
//! What selection hands the USC builder.
//!
//! Agreed between gles2-core (who produces these) and pvrgpu-platform (who
//! consumes them) before either half was written, because the GC7000's
//! equivalent seam cost a morning when each side widened its own end of it.
//!
//! The GC7000's equivalent is `vivante::alloc::SelInstr`, and the two are
//! deliberately not the same type. `docs/online-shaderc/usc-seam.md` fixes
//! that: a union would have to be wide enough for both machines, and every
//! field only one of them uses is a field the other's back end can read by
//! mistake.
//!
//! # Why this is group-level and carries no phases
//!
//! A USC instruction is a group: a header and up to one operation per
//! pipeline phase. `min` is four operations across three phases -- two `mbyp`
//! moving the sources into internal registers, a `tst`, a `movc`
//! ([`super::builtins`]). The obvious design is therefore to let selection
//! say which operation goes in which phase.
//!
//! That would be wrong, and the reason is worth stating because it is the
//! whole argument for this file's shape. Every internal register in that
//! group -- `ft0`, `ft1`, `ftt`, `is1..is4` -- is wired by the SHAPE, not by
//! selection. Which value feeds `src0` is selection's decision; that `src0`
//! reaches phase 2 through an `mbyp` into `ft0`, because phase 2 can only read
//! internal registers, is a fact about the machine. If [`SelGroup`] carried
//! phases, selection would be re-deriving what [`super::builtins::shape`]
//! already knows, and the first time the two disagreed the builder would emit
//! a well-formed group computing something else -- which is exactly the
//! failure the seam document refused the union type for.
//!
//! So selection says *what to compute*, and everything phase-shaped is
//! derived below this seam. A pleasant consequence: the two back ends' select
//! layers end up structurally alike, and the divergence lives entirely in the
//! machine half.
//!
//! # Three places this differs from the GC7000's, each for a measured reason
//!
//! **There is no `cond` field.** On the GC7000 `Cond` rides the instruction.
//! Here the comparison is `tst_op`, a field of the `tst` operation *inside*
//! the group, and the group's identity is already the [`AluOp`] -- `Flt`
//! means `tst_op = l`. A separate `cond` would be a second place to say one
//! thing. It would also invite selection to reach for one of the ten
//! `tst_op` values (`z gz gez c e g ge ne l le`) that the ~52-op kernel has
//! no operation for.
//!
//! **Sources carry a floor modifier as well as negate and absolute.** On this
//! machine all three are source modifiers (`s0flr`/`s1flr`/`s2flr`, beside
//! `s0neg` and `s0abs`; `docs/online-shaderc/isa.md`), and pco declares
//! `fneg`, `fabs` and `fflr` as pseudo operations that it folds into the
//! consumer. If `flr` were not expressible on the operand, the folded form
//! could not be represented at all and every `floor` would cost an `mbyp`.
//!
//! **A source can name the shared (uniform) register file directly.** The
//! source bank enum in the generated tables is `special | temp | vtxin |
//! coeff | shared | coeff_alt | idx0 | idx1`, so a uniform read costs no
//! instruction, as on the GC7000. Two narrower banks exist -- `regbank1 =
//! special | temp` and `regbank2 = special | temp | vtxin | coeff` -- so some
//! slots in some instruction forms cannot name `shared`, and the builder will
//! have to insert an `mbyp` when a shape puts a shared operand in such a
//! slot. That is the builder's problem by design: selection states the
//! operand and this side takes the consequences.
//!
//! # What is deliberately not here yet
//!
//! Write masks and repeat counts (`movwm` exists in the corpus, 1,312 times,
//! and the destination section has `w0p`/`w1p`), and the texture path
//! (`smp`, 5,488). They are absent because nothing in this file could say
//! what they mean yet without guessing, and a field that selection fills in
//! from a guess is worse than a field that is missing: the missing one
//! refuses to compile. They go in when the builder needs them and the tables
//! say what they encode.

use super::builtins::{shape, Shape};
use crate::shaderc::online::ir::{AluOp, TexDim};

/// A virtual register, before allocation. Numbered by selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VReg(pub u32);

/// The register files a source may name.
///
/// These are the names the generated `regbank` enum uses
/// (`isa_tables::ENUMS`), not a reinterpretation of them, so that a reader
/// can grep one against the other. `coeff_alt`, `idx0` and `idx1` exist in
/// the hardware enum and are absent here because nothing in the kernel
/// produces them yet; when indexed addressing arrives, `idx0`/`idx1` are
/// where it goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bank {
    /// Ordinary temporaries; what an allocated [`VReg`] becomes.
    Temp,
    /// The uniform/shared file. Readable as a source, so a uniform costs no
    /// instruction of its own.
    Shared,
    /// Vertex inputs (attributes).
    VtxIn,
    /// Iterator coefficients: how a fragment shader reads its varyings.
    Coeff,
    /// The special file: the constants and hardware values the ISA names.
    Special,
    /// Indexed access through index register 0. The register index is
    /// `idxbank | offset << 3` (Mesa `pco_map_reg_index`): `idxbank` 3 is
    /// the shared file, so index `3 | k << 3` reads `shared[idx0 + k]`;
    /// `idxbank` 5 names the index register itself, so writing index 5 sets
    /// it. See [`IDX_SELF`] and [`idx_shared`].
    Idx0,
}

/// The `Bank::Idx0` register index that names the index register itself.
pub const IDX_SELF: u16 = 5;

/// The `Bank::Idx0` register index that reads `shared[idx0 + offset]`.
pub const fn idx_shared(offset: u16) -> u16 {
    3 | offset << 3
}

impl Bank {
    /// The name the generated `regbank` enum gives this file.
    pub const fn isa_name(self) -> &'static str {
        match self {
            Bank::Temp => "temp",
            Bank::Shared => "shared",
            Bank::VtxIn => "vtxin",
            Bank::Coeff => "coeff",
            Bank::Special => "special",
            Bank::Idx0 => "idx0",
        }
    }

    /// The value the encoding carries for this file.
    ///
    /// NOT `self as u32`. The declaration order above is ours and the
    /// hardware's is `special temp vtxin coeff shared`, so the cast agrees
    /// for `VtxIn` and `Coeff` only. Until this existed the builder wrote the cast:
    /// every temporary destination was encoded as a special register and
    /// every uniform read as a temporary, and the "decode back" check passed
    /// because it translated the expected value with the same cast
    /// (usc-backend, 2026-09-23). Looked up by name in the generated table
    /// so that there is one source for the numbering, and
    /// `hw_values_are_the_isa_tables_values` holds the two together.
    pub fn hw(self) -> u32 {
        const BY_NAME: [(Bank, u32); 6] = [
            (Bank::Special, 0),
            (Bank::Temp, 1),
            (Bank::VtxIn, 2),
            (Bank::Coeff, 3),
            (Bank::Shared, 4),
            (Bank::Idx0, 6),
        ];
        let mut i = 0;
        while BY_NAME[i].0 != self {
            i += 1;
        }
        BY_NAME[i].1
    }

    /// The file a hardware bank value names, if it is one of ours.
    pub fn from_hw(v: u32) -> Option<Bank> {
        [Bank::Special, Bank::Temp, Bank::VtxIn, Bank::Coeff, Bank::Shared, Bank::Idx0]
            .into_iter()
            .find(|b| b.hw() == v)
    }
}

/// The operand type, as the ISA's `tst_type` field spells it.
///
/// Seven values in three bits, and NOT the GC7000's eight: there is no `F16`
/// here and the encodings differ, which is one concrete reason the two
/// machines' selection types are not one type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum OpType {
    F32 = 0,
    U16 = 1,
    S16 = 2,
    U8 = 3,
    S8 = 4,
    U32 = 5,
    S32 = 6,
}

/// The per-source modifiers. All three are encoded on the source, not as
/// instructions, so folding them is free and NOT folding them costs an
/// `mbyp` each.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Mods {
    pub neg: bool,
    pub abs: bool,
    /// `floor`. The GC7000 has a floor *instruction*; this machine has a
    /// modifier, which is why `Ffloor` is `Shape::Modifier` in
    /// [`super::builtins`].
    pub flr: bool,
}

/// One operand of a group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelSrc {
    /// A value this compilation produced; the allocator places it.
    Virtual { v: VReg, mods: Mods },
    /// A register selection did not choose and the allocator must not move:
    /// an attribute, a varying's coefficient, a shared-file uniform.
    Fixed { bank: Bank, reg: u16, mods: Mods },
    /// A literal. The USC encodes these inside the instruction (the corpus's
    /// `bbyp0bm_imm32`, 33,013 of them), so an immediate is an operand rather
    /// than a constant-file entry the caller must first materialise.
    Imm(u32),
}

/// Where a group writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelDst {
    /// A temporary the allocator places.
    Virtual(VReg),
    /// A register the generator chose and the allocator must not move: a
    /// vertex output's slot, the fragment colour. Allocate *around* these.
    Fixed { bank: Bank, reg: u16 },
}

/// What a group computes.
///
/// Almost always a kernel [`AluOp`]. [`SelOp::Copy`] is the exception, and it
/// is here because the machine has an operation the kernel does not: the USC's
/// move is `mbyp`, which is not an `AluOp` and never will be -- the IR has no
/// copy operation because a copy is not a computation.
///
/// Selection needs one anyway. A store into a local slot whose value the
/// preceding groups just computed is retargeted and costs nothing, but a
/// genuine copy is left over, and over the corpus that is 101 of the 533
/// sources -- more than the texture path, the varyings, the dots and control
/// flow together (gles2-core, 2026-09-22).
///
/// The alternative selection offered was `Fadd x, 0.0`, and it is worth
/// recording why it was refused rather than just which way the ruling went:
/// it is correct for every float except `-0.0`, which it turns into `+0.0`.
/// A defect that is right on all but one input is the kind that reaches a
/// board and never fails there.
/// How a [`SelOp::Sample`] chooses its level: `smp`'s `lodm`, with `pplod`
/// when the data block carries a word for it (after the coordinates, as
/// pco_nir_tex.c pco_emit_nir_smp orders the block).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SmpLod {
    /// The hardware's own level, from the coordinates' derivatives
    /// (`lodm = normal`, no data word).
    Implicit,
    /// `textureLod`: the word replaces the level (`lodm = replace`, `pplod`).
    Replace,
    /// `texture(s, p, bias)`: the word is added to the implicit level
    /// (`lodm = bias`, `pplod`).
    Bias,
    /// The level from gradients the data block carries after the
    /// coordinates, d/dx then d/dy of each coordinate in turn (`lodm =
    /// gradients`, no `pplod`; pco_emit_nir_smp's order). The gradients come
    /// from the [`SelOp::SampleGrad`] groups right before the sample.
    Gradients,
}

impl SmpLod {
    /// Whether the data block carries one word for the level (`pplod`).
    pub fn in_block(self) -> bool {
        matches!(self, SmpLod::Replace | SmpLod::Bias)
    }
}

/// The data word [`lookup_word`] keeps behind the option's niche, so that a
/// zero offset is still `Some`: the word is stored XORed with this one, a
/// word no offset produces -- u = 16, outside the -8..7 the front end lets
/// through (builtin_call, MIN/MAX_PROGRAM_TEXEL_OFFSET) -- so the stored
/// value is never zero. The fields fill all 16 bits (u 0..5, v 6..11, w
/// 12..15 -- rogue_hw_defs.h ROGUE_SMP_LOOKUP_*), which leaves no bit for a
/// mark once a 3D look-up's `w` is used.
pub const LOOKUP_NICHE: u16 = 0x0010;

/// The lookup word of a constant texel offset (`textureOffset`'s), as
/// [`SelOp::Sample`] carries it: u in bits 0..5, v in 6..11, each truncated
/// to its width as pco's bitfield_insert does (pco_nir_tex.c:306-322).
pub fn lookup_word(du: i8, dv: i8) -> core::num::NonZeroU16 {
    lookup_word_3d(du, dv, 0)
}

/// [`lookup_word`] of a 3D look-up: `dw` in bits 12..15 too, as pco inserts
/// a third offset component (pco_nir_tex.c:306-322). Each offset is held to
/// -8..7 first (the front end's range already), so the niche stays unused.
pub fn lookup_word_3d(du: i8, dv: i8, dw: i8) -> core::num::NonZeroU16 {
    let [du, dv, dw] = [du, dv, dw].map(|d| d.clamp(-8, 7) as u16);
    let word = (du & 0x3f) | ((dv & 0x3f) << 6) | ((dw & 0xf) << 12);
    core::num::NonZeroU16::new(word ^ LOOKUP_NICHE).expect("u is never 16")
}

/// The data word a [`lookup_word`] stands for.
pub fn lookup_bits(word: core::num::NonZeroU16) -> u32 {
    u32::from(word.get() ^ LOOKUP_NICHE)
}

/// Where the lookup word holds a multisampled image's sample index
/// (`MS_NUM`, read with `smp`'s `sno`): bits 16..18, above the offsets
/// (rogue_hw_defs.h ROGUE_SMP_LOOKUP_MS_NUM_START / _BITS, Mesa 26.2.1
/// src/imagination/include/hwdef/rogue_hw_defs.h:193-194).
pub const LOOKUP_MS_NUM_START: u32 = 16;
/// The width of [`LOOKUP_MS_NUM_START`]'s field.
pub const LOOKUP_MS_NUM_BITS: u32 = 3;

/// The lookup word's `MS_NUM` bits for constant sample `sample`, truncated
/// to the field as pco's bitfield_insert does (pco_nir_tex.c:325-333).
/// The word is ORed with an offset's [`lookup_bits`] when the look-up has
/// both: one lookup word carries both.
pub fn lookup_ms_bits(sample: u32) -> u32 {
    (sample & ((1 << LOOKUP_MS_NUM_BITS) - 1)) << LOOKUP_MS_NUM_START
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelOp {
    /// A kernel operation. [`super::builtins::shape`] says how it is built.
    Alu(AluOp),
    /// Move `srcs[0]` to `dst`, bits unchanged -- `-0.0` and every NaN
    /// payload included. The builder emits `mbyp`, which is the operation it
    /// already emits for a [`Shape::Modifier`] no consumer would take, so
    /// nothing new appears on the machine side.
    Copy,
    /// A texture fetch, in two stages of the pipeline.
    ///
    /// As SELECTION emits it: sampler binding `binding`, the coordinate in
    /// `srcs[0..2]`, and the four results in the four consecutive virtual
    /// registers from `dst`. It never reaches the builder in that form: the
    /// chain expands it (`chain::expand_samples`) into moves filling the
    /// sample's data block, one resolved `Sample` and a [`SelOp::WaitData`].
    ///
    /// As the BUILDER takes it: `srcs` are the image descriptor (shared),
    /// the data block -- a run of [`SelOp::sample_data_words`] virtual
    /// registers, its first named -- and the sampler state (shared), and
    /// `dst` the first of the four result registers, as selection named it
    /// -- pco's `smp` operands.
    /// `proj`: `texture2DProj`, the hardware's projective form (`smp` with
    /// `proj`), whose selection form carries the divisor as `srcs[2]`.
    /// `lod`: how the level is chosen ([`SmpLod`]); a replaced level or a
    /// bias is carried as `srcs[2]`, never with `proj`.
    /// `fetch`: `texelFetch`, the coordinate in texels (`smp` with
    /// `nncoords`), always with `lod`.
    /// `offset`: `textureOffset` / `textureLodOffset`, the constant texel
    /// offset packed as the lookup word the data block ends with (`smp`
    /// with `soo`; u in bits 0..5, v in 6..11, rogue_hw_defs.h).
    /// `cube`: the TPU's own cube (`smp` `dmn` 3d, three coordinates, the
    /// descriptor a TEXTYPE_CUBE: `gl::native_cube`); the third coordinate
    /// comes from the [`SelOp::SampleZ`] right before it.
    /// `layer`: a 2D array sampled as Mesa's pco samples one (`smp` with
    /// `tao`, the texture address override): the layer's 64-bit address
    /// follows the level word in the data block, from the
    /// [`SelOp::SampleAddr`] before the sample (`gl::native_array`,
    /// docs/es3/pvr-2darray.md section 4). A level word is always present
    /// (a zero bias when the level is implicit, pco_nir_tex.c:288-294).
    /// `gather`: the four texels of the bilinear footprint, raw (`smp` with
    /// `sbmode` rawdata and one channel: pco's `tg4`, pco_trans_nir.c
    /// lower_smp, `dest = chans * 4`), in the four result registers as
    /// (i0, j0), (i1, j0), (i0, j1), (i1, j1) (the order pco's
    /// lower_tex_gather swizzles {2, 3, 1, 0} from); always with a replaced
    /// level (pco_nir_tex.c:645-649), for the shadow compare per texel.
    /// `ms`: one sample of a multisampled image (`smp` with `sno`): the
    /// sample index is `srcs[2]` of the selection form (a U32 register, or
    /// an immediate below 8), which the chain packs into the lookup word's
    /// `MS_NUM` field ([`LOOKUP_MS_NUM_START`]) beside any offset; the image
    /// descriptor says how many samples the image holds. Never with `proj`,
    /// a level word, gradients, `cube`, `layer` or `gather` (pco's
    /// multisample load has none of them, pvr_usc.c's transfer shader).
    /// Nothing selects it yet.
    Sample {
        binding: u8,
        proj: bool,
        lod: SmpLod,
        fetch: bool,
        /// The lookup word behind [`LOOKUP_NICHE`] ([`lookup_word`]), so
        /// that the option has a niche and this variant stays 10 bytes: a
        /// [`SelGroup`] is the arena's largest population, and two bytes
        /// more here put dEQP's light_amount.14omni past its budget
        /// (tests/usc_limits.rs deqp_shapes_that_ran_the_scratch_arena_out).
        offset: Option<core::num::NonZeroU16>,
        cube: bool,
        layer: bool,
        gather: bool,
        ms: bool,
    },
    /// The third coordinate of the cube [`SelOp::Sample`] that follows
    /// (`srcs[0]`): a group of its own so that liveness sees the read. The
    /// chain (`chain::expand_samples`) consumes it; it never reaches the
    /// builder.
    ///
    /// `vol`: the sample is a native 3D texture's (`gl::native_vol`, a
    /// TEXTYPE_3D descriptor): the same `smp` `dmn` 3d as the cube's, which
    /// the record tells apart (`native_cube` bit 2).
    SampleZ { vol: bool },
    /// A marker, no operands: the program asks a native texture's size
    /// (`textureSize` on a sampler3D, sampler2DArray or samplerCube compiled
    /// with the TPU's own kind, which reads the TEXTYPE_3D, the layered 2D or
    /// the TEXTYPE_CUBE image word's size and depth), so the draw must bind
    /// the twiddled copy that word describes even when nothing samples it:
    /// the stacked image's word holds the whole stack's height and no depth.
    /// Read by `chain::native_flags` (`native_cube` bit 0 for `Cube`, 1 for
    /// `D2Array`, 2 for `D3`) and dropped by `chain::expand_samples`; it
    /// never reaches the builder.
    NativeSize(TexDim),
    /// The layer address of the `layer` [`SelOp::Sample`] that follows:
    /// the low dword in `srcs[0]`, the high dword in `srcs[1]` (`smp`'s
    /// `tao` words). Consumed by the chain like [`SelOp::SampleZ`].
    SampleAddr,
    /// One coordinate's gradients for the [`SmpLod::Gradients`] sample that
    /// follows: d/dx in `srcs[0]`, d/dy in `srcs[1]`, one group per
    /// coordinate in coordinate order. Consumed by the chain
    /// (`chain::expand_samples`) like [`SelOp::SampleZ`].
    SampleGrad,
    /// Coefficient `term` (0 = A, the x slope; 1 = B, the y slope;
    /// `ROGUE_USC_COEFFICIENT_SET_*`) of a varying component's plane --
    /// `srcs[0]` is the component's input register -- or of the W plane when
    /// `srcs[0]` is `None`. Selection does not know where the coefficients
    /// sit; the chain (`chain::build_fragment_for`) turns it into a
    /// [`SelOp::Copy`] from the coefficient register.
    PlaneCoeff { term: u8 },
    /// Wait for data-return channel 0: `wdf`, after a sample or a
    /// [`SelOp::Ld`]. An `ld`'s destination counts as written HERE, not at
    /// the `ld`: nothing reads or writes it, or the `ld`'s address pair, in
    /// between (`verify::check_ld_waits`).
    WaitData,
    /// A uniform-block member read from memory (pco's `ld`, form
    /// `ld_immbl`, DRC 0, cache mode normal; `docs/notes/pvr-ubo-memory-load.md`
    /// §1, §2): `burst` dwords (1..=4, one IR load of at most a vec4) from
    /// the 64-bit byte address in the pair `srcs[0]`, `srcs[0] + 1` (low
    /// dword first) into the run `dst`, `dst + 1`, ..., `dst + burst - 1`
    /// ([`SelOp::dst_width`]). `srcs[0]` names the pair's first register: a
    /// temporary pair an [`SelOp::Add64`] wrote. The data arrives at the
    /// next [`SelOp::WaitData`].
    Ld { burst: u8 },
    /// The 64-bit address add, pco's `add64_32` with `.s` and no carry-in:
    /// `{dst, dst + 1} = {srcs[0], srcs[1]} + srcs[2]`, the low and high
    /// dwords of the block address in `srcs[0]` and `srcs[1]` (the shared
    /// pair `sh[ubo_addr_off1 - 1]`, `sh[ubo_addr_off1]`) and a 32-bit byte
    /// offset in `srcs[2]`: an immediate (`4 * dword_off`) or a run-time
    /// value. Writes a pair ([`SelOp::dst_width`] 2).
    Add64,
    /// Word `word` of sampler `binding`'s image state (`textureSize` reads
    /// its fields, as pco's usclib_tex_state_size does). Selection does not
    /// know where the descriptors sit; the chain (`chain::expand_samples`)
    /// turns it into a [`SelOp::Copy`] from that shared register, so it
    /// never reaches the builder.
    TexWord { binding: u8, word: u8 },
    /// A machine operation with no IR counterpart, which the fragment
    /// epilogue needs (`discard`'s ISP feedback, as pco builds it).
    Machine(MachineOp),
    /// The top of a loop kept as a loop: where its back edge lands. Emits
    /// nothing.
    LoopBegin,
    /// The back edge: `br if(p0)` to the matching [`SelOp::LoopBegin`].
    ///
    /// The only BACKWARD branch the builder emits (the other branches go
    /// forward past a branched `if`'s arm, [`SelOp::Pred`], where the
    /// execution mask decides). It must directly follow the
    /// [`MachineOp::LoopTest`] of the loop's own counter, which is the only
    /// thing that sets p0 for it: the counter is the same in every instance,
    /// so every instance takes the branch or none does. A data-dependent
    /// value never drives it -- divergent instances under a plain branch are
    /// what pco's `cnd*` execution-mask machinery exists for, and this path
    /// does not use it (`verify_loops` holds the rule).
    LoopEnd,
    /// An `if` arm's edge, as pco predicates an `if` (Mesa
    /// `src/imagination/pco/pco_cf.c`, `lower_if_pred_exec`, MIT, read and
    /// transcribed): after the `tstz.p0` of the condition
    /// ([`MachineOp::LoopTest`], p0 set where the condition is false), the
    /// groups up to [`PredArm::Else`] run `if(!p0)` (the then arm), those up
    /// to [`PredArm::End`] `if(p0)` (the else arm). Emits nothing. The arms'
    /// values are joined after `End` by the selects an if-conversion makes,
    /// on the same condition, so an arm that does not run leaves only
    /// values nothing reads; a group where the condition holds in no
    /// instance costs about nothing (gl_test 186/187 on the AM62P).
    ///
    /// The same markers delimit the arms of a BRANCHED `if` (pco_cf.c
    /// `lower_if_cond_exec`), told apart by the group before
    /// [`PredArm::Then`]: [`MachineOp::CndIf`] rather than the test. Its
    /// arms run under the execution mask and carry no condition; the
    /// assembler puts a `br` taken when no instance is active
    /// (`cf::branch_none_active`) before each arm that has groups, past it,
    /// and [`MachineOp::CndElse`] (right after `Else`) and
    /// [`MachineOp::CndIfEnd`] (right after `End`) switch the mask. The
    /// joins are the predicated form's: an instance the mask leaves out
    /// writes nothing, exactly as under a condition.
    Pred(PredArm),
}

/// Which edge of a predicated `if` a [`SelOp::Pred`] marks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PredArm {
    /// The then arm starts: its groups run where p0 is clear.
    Then,
    /// The else arm starts: its groups run where p0 is set.
    Else,
    /// Both arms are over: what follows runs everywhere.
    End,
}

/// The machine operations [`SelOp::Machine`] carries. Each is a template in
/// `shapes.rs`, transcribed from pco.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MachineOp {
    /// `ubfe(value, offset, bits)`: the unsigned bit field.
    Ubfe,
    /// `pck.cov(x)`: the coverage mask alpha-to-coverage derives from `x`.
    PckCov,
    /// `savmsk.vm`: the fragment's sample coverage mask. No operand.
    SavMsk,
    /// `sin`/`cos` as pco builds them (`trans_trig`): `fred` part A of `x`
    /// (into `w1`), part B of `x` and part A, `fsinc` of part B (which also
    /// sets p0), and `psel_trig` of the `fsinc` result and part B.
    FredA(Trig),
    FredB(Trig),
    Fsinc(Trig),
    PselTrig,
    /// `alphatst(d, r, op)` (pco's `lower_alphatst`): p0 set when `r OP d`
    /// holds, `op` the compare function in bits 0..2 (Vulkan's
    /// VkCompareOp: 1 less, 2 equal, 4 greater). No destination. A backend
    /// operation on data-return channel 0, so a [`SelOp::WaitData`] follows
    /// it before p0 is read (pco_schedule.c puts a `wdf` after every user of
    /// a channel), then [`MachineOp::PselOne`].
    AlphaTst,
    /// `psel(p0, 1.0, 0.0)` (pco's `group_map(O_PSEL)`, as
    /// `lower_alphatst` builds it): 1.0 where p0 is set, 0.0 where it is
    /// clear. No operand.
    PselOne,
    /// `scmp(a, b)` (pco's `group_map(O_SCMP)`, NIR's `slt`/`sge`/`seq`/
    /// `sne`): 1.0 when `a <test> b` holds as floats, else 0.0, in one
    /// group and with no predicate. A shadow compare whose function the
    /// compile's key says (`shaderc::LodKey::compare_func`) is one of these
    /// in place of [`MachineOp::AlphaTst`], its wait and [`MachineOp::PselOne`].
    Scmp(FloatTest),
    /// `p0 = (x == 0)` and nothing else (`tstz.p0`, pco's own form of a
    /// predicate write): a loop's test, on `counter >= trip`, so p0 holds
    /// while the counter is below the trip count.
    LoopTest,
    /// `x >> n`, logical (`shift shr`).
    Ushr,
    /// `x == 0` as a boolean, all ones or zero (`tstz` into a register).
    Tstz,
    /// A move of a special-class register through S1 (`movs1`): the only
    /// way to read `x_p`, `y_p` and their sample twins.
    MovS1,
    /// `|x|` as a signed integer (`iadd32` with `s0abs`).
    Iabs,
    /// `clamp(x, 0.0, 1.0)`: `fadd(x, 0.0)` saturated (`fadd sat=1`), the
    /// one group pco makes of NIR's `fsat`, which nir_opt_algebraic forms
    /// from `fmin(fmax(x, 0.0), 1.0)` (prepare.rs [`fusion_pairs`]).
    ///
    /// [`fusion_pairs`]: super::prepare::fusion_pairs
    Fsat,
    /// A u32 to float, and a float to u32 rounding toward zero.
    U2f,
    F2u,
    /// `a >= b` as unsigned integers, a boolean.
    Uge,
    /// The high 32 bits of the unsigned 64-bit product (`imadd64`, w1).
    UmulHi,
    /// The execution mask (`powervr::cf`, pco's construction) around a loop
    /// whose instances may leave at different passes. Each reads the emc in
    /// `srcs[0]` and writes it back to `dst` -- `CndInit` reads special 0
    /// instead: it sets the emc up, every instance active (`cndst 1`).
    CndInit,
    /// A loop level entered (`cndst 2`).
    CndEnter,
    /// The instances whose p0 is clear -- the loop's test said they are
    /// done -- leave the loop's level (`cndsm p0_false`, by 2).
    CndLeave,
    /// The loop's end: p0 set while the instance is still in (`cndlt 2`),
    /// for the back edge.
    CndLoopEnd,
    /// A branched `if` entered (`cndst 1`): the instances whose p0 is
    /// clear -- the condition held, the then arm's -- stay active
    /// (`pcnd p0_false`).
    CndIf,
    /// [`MachineOp::CndIf`] for an `if` whose arms cannot be predicated (a
    /// nested `if`, a look-up, a varying read, a derivative...): the same
    /// `cndst 1 p0_false`, but `choose_if_lowering` never takes its mask
    /// out, since the predicated form is not one such arms have.
    CndIfMasked,
    /// The branched `if`'s other arm (`cndef 1`): the active instances and
    /// the inactive ones of this level change places.
    CndElse,
    /// The branched `if` left (`cndend 1`): every instance active again
    /// that was before it.
    CndIfEnd,
}

impl MachineOp {
    /// An execution-mask operation (`powervr::cf`): it reads the emc in
    /// `srcs[0]` (special 0 for [`MachineOp::CndInit`]), writes it back to
    /// `dst`, and runs in every instance whatever the mask.
    pub fn is_cnd(self) -> bool {
        matches!(
            self,
            MachineOp::CndInit
                | MachineOp::CndEnter
                | MachineOp::CndLeave
                | MachineOp::CndLoopEnd
                | MachineOp::CndIf
                | MachineOp::CndIfMasked
                | MachineOp::CndElse
                | MachineOp::CndIfEnd
        )
    }
}

/// The test of a [`MachineOp::Scmp`]: the four `tst` operations pco's
/// `to_tst_op_main` gives NIR's float compares (`slt`/`flt` less, `sge`/
/// `fge` greater or equal, `seq`/`feq` equal, `sne`/`fneu` not equal). The
/// other two orders are these with the operands swapped, as NIR has them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FloatTest {
    Lt,
    Ge,
    Eq,
    Ne,
}

/// Which function a `fred` reduces for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trig {
    Sin,
    Cos,
}

impl SelOp {
    /// How many operands this takes.
    pub fn arity(self) -> usize {
        match self {
            SelOp::Copy => 1,
            SelOp::Sample { .. } => 3,
            SelOp::WaitData
            | SelOp::LoopBegin
            | SelOp::LoopEnd
            | SelOp::TexWord { .. }
            | SelOp::Pred(_)
            | SelOp::NativeSize(_) => 0,
            SelOp::SampleZ { .. } | SelOp::PlaneCoeff { .. } | SelOp::Ld { .. } => 1,
            SelOp::SampleGrad | SelOp::SampleAddr => 2,
            SelOp::Add64 => 3,
            SelOp::Alu(op) => SelGroup::arity(op),
            SelOp::Machine(MachineOp::Ubfe) => 3,
            SelOp::Machine(MachineOp::PckCov | MachineOp::LoopTest | MachineOp::Tstz | MachineOp::MovS1) => 1,
            SelOp::Machine(MachineOp::Ushr | MachineOp::Uge | MachineOp::UmulHi | MachineOp::Scmp(_)) => 2,
            SelOp::Machine(MachineOp::Iabs | MachineOp::U2f | MachineOp::F2u | MachineOp::Fsat) => 1,
            SelOp::Machine(MachineOp::SavMsk | MachineOp::PselOne) => 0,
            SelOp::Machine(MachineOp::AlphaTst) => 3,
            SelOp::Machine(MachineOp::FredA(_) | MachineOp::Fsinc(_)) => 1,
            SelOp::Machine(MachineOp::FredB(_) | MachineOp::PselTrig) => 2,
            /* the emc (special 0 for the set-up) */
            SelOp::Machine(
                MachineOp::CndInit
                | MachineOp::CndEnter
                | MachineOp::CndLeave
                | MachineOp::CndLoopEnd
                | MachineOp::CndIf
                | MachineOp::CndIfMasked
                | MachineOp::CndElse
                | MachineOp::CndIfEnd,
            ) => 1,
        }
    }

    /// May a group carrying this reach the builder?
    pub fn is_buildable(self) -> bool {
        match self {
            SelOp::Copy
            | SelOp::Sample { .. }
            | SelOp::WaitData
            | SelOp::Machine(_)
            | SelOp::LoopBegin
            | SelOp::LoopEnd
            | SelOp::Pred(_) => true,
            SelOp::Ld { burst } => (1..=MAX_LD_BURST).contains(&burst),
            SelOp::Add64 => true,
            SelOp::Alu(op) => SelGroup::is_buildable(op),
            SelOp::TexWord { .. }
            | SelOp::SampleZ { .. }
            | SelOp::NativeSize(_)
            | SelOp::SampleGrad
            | SelOp::SampleAddr
            | SelOp::PlaneCoeff { .. } => false,
        }
    }

    /// How many consecutive registers a group carrying this writes from its
    /// `dst`: the run the allocator places as one block of temporaries
    /// (`alloc::allocate`). 1 for every operation but [`SelOp::Ld`] (its
    /// burst), [`SelOp::Add64`] (a pair) and [`SelOp::Sample`] (its four
    /// results, `chan` 4).
    pub fn dst_width(self) -> u32 {
        match self {
            SelOp::Ld { burst } => u32::from(burst.max(1)),
            SelOp::Add64 => 2,
            SelOp::Sample { .. } => 4,
            _ => 1,
        }
    }

    /// How many consecutive registers operand `slot` names from the one it
    /// carries: 2 for an [`SelOp::Ld`]'s address pair, the data words of a
    /// [`SelOp::Sample`]'s data block in slot 1 ([`SelOp::sample_data_words`];
    /// the builder's form, after `chain::expand_samples`), 1 otherwise.
    pub fn src_width(self, slot: usize) -> u32 {
        match (self, slot) {
            (SelOp::Ld { .. }, 0) => 2,
            (SelOp::Sample { .. }, 1) => self.sample_data_words(),
            _ => 1,
        }
    }

    /// How many words a [`SelOp::Sample`]'s data block holds, in
    /// `pco_emit_nir_smp`'s order (pco_nir_tex.c): the coordinates (three
    /// for a cube or a native 3D texture), the divisor or the level word,
    /// the gradients (d/dx and d/dy per coordinate), a layer's two address
    /// words, then the lookup word of an offset or a sample index. The
    /// `smp` flags tell the TPU which of them are there, and it reads no
    /// other word: pco pads its data vector with undefined values, which
    /// its allocator gives no register. 0 for any other operation.
    pub fn sample_data_words(self) -> u32 {
        let SelOp::Sample { proj, lod, offset, cube, layer, ms, .. } = self else { return 0 };
        let coords = 2 + u32::from(cube);
        let grads = if lod == SmpLod::Gradients { 2 * coords } else { 0 };
        coords + grads + u32::from(proj || lod.in_block()) + 2 * u32::from(layer) + u32::from(offset.is_some() || ms)
    }
}

/// The largest burst a [`SelOp::Ld`] carries: one IR load reads at most a
/// vec4 (`ir.rs` `comps`), and the immediate form reaches 16.
pub const MAX_LD_BURST: u8 = 4;

/// One instruction group, as selection describes it.
///
/// `op` is what the group computes; [`super::builtins::shape`] turns it into
/// the operations, phases and internal wiring. There is one of these per
/// kernel operation per component, with two exceptions on either side of the
/// seam: a [`Shape::Lower`] entry expands into several groups inside the
/// builder, and a [`Shape::SelectionExpands`] entry -- the dot products -- is
/// already gone before it gets here, because only selection knows the
/// components.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SelGroup {
    pub op: SelOp,
    pub ty: OpType,
    pub dst: Option<SelDst>,
    /// The EXTERNAL operands, in the kernel operation's own argument order --
    /// not in hardware slot order. The GC7000's hardware slot is not the
    /// operand ordinal either, and conflating the two was a real defect
    /// there; here the question does not arise at this level, because the
    /// shape assigns slots.
    pub srcs: [Option<SelSrc>; 3],
}

impl SelGroup {
    /// How many operands the kernel operation takes, from the IR's own
    /// definition rather than from how many `Some`s a caller happened to fill
    /// in.
    pub fn arity(op: AluOp) -> usize {
        use AluOp::*;
        match op {
            Ffma | Bcsel => 3,
            Fneg | Fabs | Fsign | Frcp | Frsq | Fsqrt | Fexp2 | Flog2 | Fsin | Fcos | Ffloor | Fceil | Ftrunc
            | Ffract | Fddx | Fddy | Ineg | Bnot | Bany | Ball | B2f | B2i | F2i | I2f | F2b | I2b => 1,
            _ => 2,
        }
    }

    /// May a group carrying this operation reach the builder?
    ///
    /// Selection calls this before emitting, so a refusal names the operation
    /// rather than surfacing as a malformed group later. It is the same
    /// question [`shape`] answers; this wrapper exists so selection does not
    /// have to match on [`Shape`], which is the builder's vocabulary.
    ///
    /// Two shapes answer no, for opposite reasons. [`Shape::Refused`] is "the
    /// machine cannot". [`Shape::SelectionExpands`] is "selection already
    /// did": a dot product must never arrive as a group, because three source
    /// slots cannot carry a `Fdot3`'s six operands, so the seam refuses it
    /// here rather than letting a half-filled group reach the builder.
    pub fn is_buildable(op: AluOp) -> bool {
        !matches!(shape(op), Shape::Refused(_) | Shape::SelectionExpands(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A [`SelGroup`] is the arena's largest population (one per kernel
    /// operation per component, thousands in dEQP's shapes), so its size is
    /// a budget: the `Sample` variant's two bytes of flags added in the 2D
    /// array and shadow work were paid for by packing the lookup word
    /// behind a niche ([`lookup_word`]); a byte more here puts
    /// light_amount.14omni past tests/usc_limits.rs's arena bound.
    #[test]
    fn a_group_is_no_larger_than_before_the_array_and_shadow_flags() {
        assert!(core::mem::size_of::<SelOp>() <= 10, "SelOp is {} bytes", core::mem::size_of::<SelOp>());
        assert!(core::mem::size_of::<SelGroup>() <= 44, "SelGroup is {} bytes", core::mem::size_of::<SelGroup>());
        let w = lookup_word(3, -2);
        assert_eq!(lookup_bits(w), 3 | (0x3e << 6));
        assert_eq!(lookup_bits(lookup_word(0, 0)), 0, "a zero offset is still Some");
        assert_eq!(lookup_bits(lookup_word_3d(-8, 7, -8)), 0x38 | (7 << 6) | (8 << 12));
        assert_eq!(lookup_bits(lookup_word_3d(-1, -1, -1)), 0xffff);
    }

    /// Every bank named here must be a name the generated ISA table uses.
    ///
    /// The enum is a transcription of the hardware's `regbank` field, and a
    /// transcription that drifts from its source is the failure this file
    /// would not otherwise notice: a `Bank` the encoder cannot map produces a
    /// refusal at build time, but a `Bank` that maps to the WRONG hardware
    /// value produces a shader that reads the wrong register file.
    #[test]
    fn every_bank_is_a_name_the_isa_table_has() {
        let table = super::super::isa_tables::ENUMS
            .iter()
            .find(|e| e.name == "regbank")
            .expect("the generated tables have no `regbank` enum");
        for (bank, name) in [
            (Bank::Temp, "temp"),
            (Bank::Shared, "shared"),
            (Bank::VtxIn, "vtxin"),
            (Bank::Coeff, "coeff"),
            (Bank::Special, "special"),
        ] {
            assert!(
                table.elems.iter().any(|(_, n)| *n == name),
                "{bank:?} claims to be `{name}`, which `regbank` does not contain"
            );
        }
    }

    /// The value [`Bank::hw`] encodes is the value the generated `regbank`
    /// enum gives the same NAME. The name check above could not catch the
    /// defect this exists for: every name was right and three values were not.
    #[test]
    fn hw_values_are_the_isa_tables_values() {
        let table = super::super::isa_tables::ENUMS
            .iter()
            .find(|e| e.name == "regbank")
            .expect("the generated tables have no `regbank` enum");
        let all = [Bank::Temp, Bank::Shared, Bank::VtxIn, Bank::Coeff, Bank::Special];
        for bank in all {
            let (v, _) = table
                .elems
                .iter()
                .find(|(_, n)| *n == bank.isa_name())
                .unwrap_or_else(|| panic!("{bank:?}: no `{}` in regbank", bank.isa_name()));
            assert_eq!(bank.hw(), *v, "{bank:?} encodes {} but the table says `{}` is {v}", bank.hw(), bank.isa_name());
            assert_eq!(Bank::from_hw(*v), Some(bank));
        }
        /* The cast the builder used to write disagrees for three of the five
         * (Temp, Shared, Special); if it ever agreed for all five this test
         * would be vacuous. */
        assert_eq!(all.iter().filter(|b| **b as u32 != b.hw()).count(), 3);
    }

    /// Selection must be able to express every operation the machine half can
    /// build, and no more. Both directions matter: an operation `shape()`
    /// knows but `is_buildable` rejects is a capability thrown away, and the
    /// reverse is a group the builder cannot finish.
    #[test]
    fn buildable_agrees_with_the_machine_half() {
        for op in ALL {
            let expected = !matches!(shape(*op), Shape::Refused(_) | Shape::SelectionExpands(_));
            assert_eq!(SelGroup::is_buildable(*op), expected, "{op:?}");
        }
        // Six operations may not reach the builder; if this set changes the
        // test should be read again rather than the list updated.
        let refused: Vec<_> = ALL.iter().filter(|o| !SelGroup::is_buildable(**o)).collect();
        assert_eq!(
            refused,
            vec![&AluOp::Ftrunc, &AluOp::Fdot2, &AluOp::Fdot3, &AluOp::Fdot4, &AluOp::Idiv, &AluOp::Imod],
            "the refusal set changed"
        );
        // ... and every one of them for the same reason: selection already
        // expanded it (trunc to nir lower_ftrunc's select, the dots to
        // fmul/fmad, the divides to nir_lower_idiv's sequence). None is "the
        // machine cannot" any more.
        for op in [AluOp::Ftrunc, AluOp::Fdot2, AluOp::Fdot3, AluOp::Fdot4, AluOp::Idiv, AluOp::Imod] {
            assert!(matches!(shape(op), Shape::SelectionExpands(_)), "{op:?}");
        }
    }

    /// The copy is buildable, takes one operand, and is NOT any kernel
    /// operation.
    ///
    /// The last clause is the point. If `SelOp::Copy` could be confused with
    /// an `AluOp`, the builder would look its shape up in `builtins` and find
    /// something -- the failure this variant exists to prevent is exactly a
    /// copy being emitted as `Fadd x, 0.0`, which is right for every float
    /// but `-0.0`.
    #[test]
    fn the_copy_is_its_own_operation_and_takes_one_source() {
        assert!(SelOp::Copy.is_buildable());
        assert_eq!(SelOp::Copy.arity(), 1);
        for op in ALL {
            assert_ne!(SelOp::Copy, SelOp::Alu(*op), "the copy collides with {op:?}");
        }
    }

    /// The uniform-block load's operations: `ld` writes its burst and reads
    /// a pair, `add64_32` writes a pair from three operands, and every other
    /// operation one register (a sample's block of four is the chain's, in
    /// fixed temporaries).
    #[test]
    fn the_load_ops_name_their_runs() {
        for burst in 1..=MAX_LD_BURST {
            let op = SelOp::Ld { burst };
            assert!(op.is_buildable());
            assert_eq!((op.arity(), op.dst_width(), op.src_width(0), op.src_width(1)), (1, u32::from(burst), 2, 1));
        }
        assert!(!SelOp::Ld { burst: 0 }.is_buildable());
        assert!(!SelOp::Ld { burst: MAX_LD_BURST + 1 }.is_buildable());
        assert!(SelOp::Add64.is_buildable());
        assert_eq!((SelOp::Add64.arity(), SelOp::Add64.dst_width()), (3, 2));
        assert!((0..3).all(|s| SelOp::Add64.src_width(s) == 1));
        for op in [SelOp::Copy, SelOp::WaitData, SelOp::Alu(AluOp::Fadd), SelOp::Machine(MachineOp::Ubfe)] {
            assert_eq!(op.dst_width(), 1, "{op:?}");
            assert!((0..3).all(|s| op.src_width(s) == 1), "{op:?}");
        }
        let s = SelOp::Sample {
            binding: 0,
            proj: false,
            lod: SmpLod::Implicit,
            fetch: false,
            offset: None,
            cube: false,
            layer: false,
            gather: false,
            ms: false,
        };
        /* four results; the data block reads only the words the flags
         * name: two coordinates, then each option's own */
        assert_eq!((s.dst_width(), s.src_width(0), s.src_width(1), s.src_width(2)), (4, 1, 2, 1));
        let with = |f: &dyn Fn(&mut SelOp)| {
            let mut o = s;
            f(&mut o);
            o.src_width(1)
        };
        let set = |o: &mut SelOp, p: bool, l: SmpLod, c: bool, y: bool, m: bool, off: bool| {
            if let SelOp::Sample { proj, lod, cube, layer, ms, offset, .. } = o {
                (*proj, *lod, *cube, *layer, *ms) = (p, l, c, y, m);
                *offset = if off { Some(lookup_word(1, -1)) } else { None };
            }
        };
        assert_eq!(with(&|o| set(o, true, SmpLod::Implicit, false, false, false, false)), 3, "x, y, q");
        assert_eq!(with(&|o| set(o, false, SmpLod::Bias, true, false, false, false)), 4, "x, y, z, bias");
        assert_eq!(with(&|o| set(o, false, SmpLod::Gradients, true, false, false, false)), 9, "x, y, z, 6 gradients");
        assert_eq!(with(&|o| set(o, false, SmpLod::Replace, false, true, false, true)), 6, "x, y, lod, lo, hi, lookup");
        assert_eq!(with(&|o| set(o, false, SmpLod::Implicit, false, false, true, false)), 3, "x, y, lookup");
        assert_eq!(SelOp::Copy.sample_data_words(), 0);
    }

    /// `SelOp`'s two questions must agree with `SelGroup`'s for every kernel
    /// operation, so wrapping an `AluOp` never changes the answer.
    #[test]
    fn wrapping_an_alu_op_answers_the_same_as_the_bare_one() {
        for op in ALL {
            assert_eq!(SelOp::Alu(*op).is_buildable(), SelGroup::is_buildable(*op), "{op:?}");
            assert_eq!(SelOp::Alu(*op).arity(), SelGroup::arity(*op), "{op:?}");
        }
    }

    /// Arity must match the shapes: a one-operand kernel operation whose
    /// shape reads two sources would leave the second unset.
    #[test]
    fn arity_never_exceeds_the_operand_array() {
        for op in ALL {
            let n = SelGroup::arity(*op);
            assert!((1..=3).contains(&n), "{op:?} has arity {n}");
        }
        assert_eq!(SelGroup::arity(AluOp::Ffma), 3);
        assert_eq!(SelGroup::arity(AluOp::Bcsel), 3);
        assert_eq!(SelGroup::arity(AluOp::Fadd), 2);
        assert_eq!(SelGroup::arity(AluOp::Frcp), 1);
    }

    use AluOp::*;
    const ALL: &[AluOp] = &[
        Fadd, Fmul, Ffma, Fmin, Fmax, Fneg, Fabs, Fsign, Frcp, Frsq, Fsqrt, Fexp2, Flog2, Fsin, Fcos, Ffloor, Fceil,
        Ftrunc, Ffract, Fddx, Fddy, Fdot2, Fdot3, Fdot4, Flt, Fle, Feq, Fne, Iadd, Imul, Idiv, Imod, Ineg, Ishl, Ishr,
        Iand, Ior, Ixor, Ilt, Ile, Ieq, Ine, B2f, B2i, F2i, I2f, F2b, I2b, Bnot, Bany, Ball, Bcsel,
    ];
}
