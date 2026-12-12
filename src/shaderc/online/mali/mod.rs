// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali-G610's (Valhall, arch 10) shader back end, first slice
//! (driver/docs/nanopc-t6-mali.md, milestone L3): the shapes of the
//! triangle programs, compiled to the bytes Mesa 26.2.1 makes for them.
//!
//! The shared front end runs in full, so a shader that is not valid GLSL ES
//! is refused with the front end's own verdict, as on every GPU. A valid
//! shader then goes through Mesa's Valhall pipeline, transcribed pass by
//! pass for the ops this slice selects:
//!
//! 1. [`select`] (a vertex shader, from [`nir`], its ALU operations through
//!    [`emit`], `bi_emit_alu`) and [`nir_fs`] (a fragment shader, on the same
//!    graph, selected through [`emit`]): the IR to BIR as Mesa selects it
//!    (the viewport transform, the IDVS split, the per-word output stores;
//!    the fp16 colour's vectorised arithmetic, ATEST and BLEND; the general
//!    lowering, S1; an `if` flattened by `nir_opt_peephole_select` or kept
//!    as blocks of [`bir`], `emit_if`: `BRANCHZ` to the else side, the
//!    jump, the phis at the join, S5);
//! 2. [`opt`]: the BIR passes after selection (the fneg/fabs modifier
//!    propagation, DCE, `FADD_IMM`), and [`fau`]: the push constants (blend
//!    constants, sysvals, then promoted immediates) and every constant's
//!    form;
//! 3. [`sched`]: the pre-RA pressure scheduler;
//! 4. [`ra`]: LCRA in the split register file (32 work registers);
//! 5. [`flow`]: message slots, flow waits, `.end`, last-use marks;
//! 6. [`pack`]: the blend-shader call, the words, the 128-byte padding.
//!
//! A vertex shader yields two programs from one source, as Mesa's IDVS
//! split does: the position variant at offset 0 and the varying variant
//! after it (empty when the shader writes no varying). The bytes are the
//! reference's: the tests compare every word with the shim driver's
//! programs (Mesa 26.2.1 on drm-shim) and pin the named differences from
//! the board's Mesa 25.0.7. What this slice does not take is refused with
//! a message of the "... is not lowered yet" class, one per gap
//! ([`MaliError`]); it is `-ENOTSUP`, never `-EINVAL`: the shader is not at
//! fault.
//!
//! The record a compile produces carries the program's facts beside the
//! code ([`MaliShader`], the `ShcShader::priv_` of this back end): preload
//! masks, work register counts, the secondary offset, the FAU words and the
//! attribute and varying layout, what the frame builder (src/mali/) puts
//! in the shader program descriptor and the push constants.

/// The order the front end sums `m * v` in for this back end
/// ([`super::ir::MatOrder`]): Mesa's GLSL path, the shim reference's.
pub const MAT_TIMES_VEC_ORDER: super::ir::MatOrder = super::ir::MatOrder::MesaGlsl;

mod andtree;
pub mod bir;
pub mod blend;
pub mod blend_nir;
mod blend_nir_rules;
mod cfdead;
pub mod emit;
pub mod fau;
pub mod flow;
pub mod glsl;
/// A crate of its own (`yakogl-mali-isa`, isa/ here), under its old name:
/// it reads nothing of this crate.
pub use yakogl_mali_isa as isa;
pub mod link;
pub mod motion;
pub mod nir;
pub mod nir_fs;
pub mod opt;
pub mod pack;
pub mod preload;
pub mod ra;
pub mod sched;
pub mod select;
/// The shader NIR (docs/notes/mali-shader-nir.md): built for tests and
/// `host-test`, and in a product with `mali-shader-nir` (its section 7.4).
#[cfg(any(test, feature = "host-test", feature = "mali-shader-nir"))]
pub mod snir;
pub mod vec16;

use super::arena::Arena;
use super::codegen::{Blocks, CompileError, Token, Which};
use crate::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use bir::{Ins, Prog};
pub use select::UboRow;

/// An invariant of the back end that did not hold: a compiler defect, not a
/// gap and not a verdict on the shader.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Defect {
    IrIndex,
    FauOverflow,
    BranchBeforeRa,
    Schedule,
    Vector,
    DualSource(u16),
    Unallocated,
    Flow,
    Operand,
    OperandName,
    OperandUnset,
    Encode,
    /// `pack` was handed a code buffer shorter than a padded program of
    /// [`bir::MAX_INSTRS`] ([`MAX_CODE_WORDS`] is sized for two).
    CodeBuffer,
    /// A program's last word packed as zero (`pack`: the `.end` word never
    /// is).
    ZeroLastWord,
    /// The scheduler was handed more instructions than [`bir::MAX_INSTRS`],
    /// which a [`bir::Prog`] cannot hold.
    ScheduleTable,
    /// A pseudo-op (`FABSNEG`) reached the packer: `opt::lower_opt_instructions`
    /// lowers every one first.
    PseudoOp,
    /// The Z/S preload program was asked for with neither plane
    /// (`preload::zs`).
    PreloadPlanes,
    /// A moved expression holds an operation `motion::encode` has no number
    /// for (`motion::OPS`): `motion::flag` marks only those movable.
    MovedOp,
    /// `nir_fs::lane_tree` was asked for a pair of lanes while that pair's
    /// own `vectorise` was still open (`nir_fs::pair_node`): a cycle, or
    /// pairs nested deeper than it tracks.
    LaneCycle,
    /// A shader NIR fold of an operation `snir::fold::eval` does not
    /// translate (`fold::REFUSED`): `nir_opt_constant_folding` refuses such
    /// an operation by name before its walk, and the passes whose builder
    /// folds (`constant_fold_alu`) build none.
    FoldRefused,
}

/// Why the Valhall back end did not produce code: one variant per gap, each
/// with its own message ([`MaliError::message`], also its `Debug` form,
/// which is what the compile log prints). Every gap's message ends "is not
/// lowered yet"; [`MaliError::Defect`] is the one that does not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MaliError {
    /// A blend variant: the Mali blends through its blend descriptor, and
    /// a blend shader (for the modes the descriptor cannot express) is not
    /// lowered.
    BlendVariantNotLowered,
    ControlFlow,
    /// A fragment shader whose own compile is refused for control flow and
    /// compiles only with its varyings read as undefs (Mesa's link of a
    /// vertex shader that never writes them, [`compile_linked_blocks`]),
    /// linked with a vertex shader that writes one of them: raised at the
    /// link ([`program_reads`]), never by a compile.
    ControlFlowAtLink,
    Arithmetic,
    IntValue,
    /// A uniform of a type the back end does not read (not a float, vec2,
    /// vec3, vec4 or mat4).
    UniformType,
    UniformArray,
    /// A uniform read at an index chosen at run time, other than the one
    /// form referenced (nir_fs.rs: a mediump fragment shader's vec4 array
    /// at the block's start, indexed by an int uniform, read once).
    UniformIndexed,
    /// A vertex shader uniform that is not highp (Mesa keeps it as fp16)
    /// other than the lowered shapes (nir.rs `fp16_uniform`: a float,
    /// vec2, vec3, vec4 or mat4, neither an array nor a struct member).
    /// No ES 1.00 source reaches it since plan #402 lower-vsuniarr made
    /// every struct member, an array on its path or not, an fp32 word
    /// (tests.rs `unreachable_from_es100`); the guard stays.
    UniformPrecision,
    /// A mediump fragment shader's uniform other than the referenced shape
    /// (one vec4 read in its own lane pairs, Mesa's fp16 block). A highp
    /// shader reads its block as fp32 FAU words (nir_fs.rs `uniform_load`).
    FsUniform,
    /// A fragment shader whose float values are not all of one width
    /// ([`FsPrecision`]): Mesa computes the highp ones in fp32 and the
    /// mediump and lowp ones in fp16, converting where they meet.
    MixedPrecision,
    /// A value the code generator reads the precision class of has none
    /// (ir.rs `Prec::Unknown`): the front end folded or shared it where
    /// Mesa keeps it apart (docs/notes/mali-precision-frontend.md section
    /// 2.2), or a pass dropped the tables. Refused rather than built at
    /// 32 bits.
    PrecisionUnknown,
    /// fp16 arithmetic on gl_FragCoord in a form no reference draws:
    /// gl_FragCoord is mediump in GLSL ES 1.00 (builtin_variables.cpp:
    /// 1333-1335), so Mesa lowers an operation whose other operands are
    /// constants or such results to fp16 (lower_precision.cpp:295-312;
    /// docs/notes/mali-fragcoord-mediump.md). Lowered: x and y in order in
    /// a mediump shader (prec_84), and in a highp one a compare of one lane
    /// (fbload_predif_fs_coord) and `floor`, `fract` of x and y (prec_82);
    /// any other operation, lane or pairing is this gap. An operation with
    /// a highp operand, or a copy to a highp variable first (femtovg's
    /// `ditherNoise(gl_FragCoord.xy)`), is fp32.
    FragCoordMediump,
    /// More uniform words than the FAU's 128 (Mesa loads the rest from the
    /// UBO).
    UboFallback,
    /// A uniform block of more rows (uniforms and mediump array elements)
    /// than the layout's table (select.rs `MAX_LAYOUT_ROWS`) or of a load
    /// past the push's 512-word table (fau.rs `push_ubo`), or a block the
    /// program loads of more rows than the record keeps for the frame
    /// (`MAX_UBO_ROWS`).
    UboRowsFull,
    /// A constant product in a shape Mesa's algebraic rules move or fold:
    /// a constant times a product with a constant (GLSL IR's
    /// `reassociate_constant`), `fneg(fneg(a))`, a constant in a front-end
    /// `ffma`.
    ArithConstant,
    /// A `-0.0` a compare reads that another value reads too, or that the
    /// compare reads through a variable (glsl.rs `Tree::neg_zero_compares`):
    /// Mesa's rule makes the compare's operand 0.0 (nir_opt_algebraic.py:
    /// 771-776) after copy propagation; the IR has no +0.0 of its own there.
    NegZeroShared,
    /// A chain GLSL's `do_rebalance_tree` may reassociate.
    Rebalance,
    /// A constant operation whose value is not a plain float.
    ConstantFold,
    /// A front-end `ffma` of a vertex shader that is not a matrix
    /// product's (the fragment stage lowers every `ffma`, nir_fs.rs).
    FusedMultiplyAdd,
    /// An invariant output.
    Invariant,
    /// A vertex shader look-up other than 2D or cube look-ups at a level (a
    /// size query), or a lowp or mediump sampler's texels read by a
    /// mediump operation other than a product or sum (fp16 in Mesa), or
    /// by one where a copy of the look-up was built fp32 first.
    TexVertex,
    /// A fragment shader look-up other than `texture2D(sampler2D, vec2)`
    /// (a bias, a level, a projection, a cube map, a texture size).
    TexKind,
    /// A fragment shader look-up beside another in a form only a lone one
    /// takes (a mediump computed coordinate, a cube map), or more look-ups
    /// than [`nir_fs::MAX_LOOK_UPS`].
    TexCount,
    /// A coordinate other than a vec2 varying read whole or two constants.
    TexCoord,
    /// A cube look-up through an element of a sampler array other than
    /// the first: Mesa numbers the array's elements together, the
    /// descriptor index here counts the samplers read.
    TexArrayElement,
    /// A varying read both as a coordinate and in the colour's arithmetic.
    TexCoordShared,
    /// The look-up's lanes other than in its own pairs, in order.
    TexLanes,
    /// A highp sampler (Mesa keeps its look-up 32-bit).
    TexHighp,
    /// A discard other than a highp shader's `if (a < b) discard;` with no
    /// else (nir_fs.rs `Fs::discard`): an unconditional one (`demote`'s
    /// `DISCARD.f32 0, 0 .eq`), one in a block with other statements, one
    /// behind an integer compare, a side of nothing but discards under
    /// another `if` (the GL front end's `iand` of the conditions), a
    /// mediump shader's.
    DiscardForm,
    /// A loop in a form no reference draws. Unrolled (nir_fs.rs
    /// `walk_loop`, a constant bound): more than 32 passes, a body too
    /// large, a second `break` behind a run-time condition. Kept (a
    /// run-time bound, `walk_kept_loop`, a highp shader's): no `break` or
    /// more than two, a `continue` other than `if (c) { step; continue; }`
    /// at the body's top, a body that always breaks or writes the colour.
    LoopForm,
    /// A loop Mesa keeps (a run-time bound) in a mediump fragment shader
    /// (nir_fs.rs `walk_kept_loop`): Mesa carries its fp16 values across
    /// the back edge as 16-bit vectors, whole-word `MOV.i32` copies and
    /// `MKVEC.v2i16` swizzles (intloop_loop_nested.expect.json), and the
    /// mediump selection (`select`) has no blocks.
    LoopMediump,
    /// A `break` or `continue` behind a run-time condition in a loop a
    /// mediump fragment shader unrolls (nir_fs.rs `walk_if16`): Mesa's
    /// `complex_unroll` ladder of `ICMP_OR` and `MUX.v2i16` over fp16
    /// pairs (intloop_contloops.expect.json, words 0-39).
    GuardMediump,
    /// A loop in a vertex shader (nir.rs `build` walks straight code):
    /// Mesa keeps it as blocks, its mediump values fp16
    /// (intloop_loop_nested_vs.expect.json's varying program).
    LoopVertex,
    IndexedLocal,
    SpecialInput,
    NoPosition,
    /// A gl_Position lane left unwritten.
    PositionLane,
    /// A vertex shader varying at location 16 or above (the selector keeps
    /// 16 varying slots).
    VaryingLocation,
    VaryingForm,
    /// A varying lane that reads no attribute (a constant or a uniform
    /// alone): Mesa's link moves or rewrites it.
    VaryingNotFromAttribute,
    /// Two varying lanes of equal value: Mesa's link merges them.
    VaryingDuplicate,
    /// A vertex shader whose active attributes take more locations than
    /// there are attribute records, built without the link's locations:
    /// its code waits for them ([`deferred_vertex`]).
    AttribLocationsAtLink,
    /// A variant (a sampler-state key, a varying order) of a stage the
    /// shader NIR path compiled for a program (snir/product.rs): the old
    /// path does not compile it again.
    ProgramVariant,
    /// A program's stage of the shader NIR path linked with a stage of the
    /// old path ([`MaliShader::program`]): their varying layouts are not
    /// each other's.
    ProgramMixed,
    /// A fragment colour of more vectorised operations and operands than
    /// nir_fs.rs keeps.
    FragmentTooLarge,
    /// A fragment colour operand in a place no reference draws
    /// (nir_fs.rs `ADMITTED`).
    FsOperandForm,
    FragOutput,
    /// An integer colour output other than a `uvec4` declared `highp`, the
    /// one a Mesa reference draws (`FsPrecision::of`).
    IntColour,
    /// A fragment shader that writes no colour.
    NoColour,
    Interpolation,
    ColourForm,
    ColourPair,
    /// A fragment shader's varying load of a form no reference draws: a
    /// mediump varying beside a colour lane whose precision decides the
    /// load and is not measured, the lanes of an aligned pair converted
    /// apart, or conversions out of the order Mesa makes them (nir_fs.rs
    /// `kept_whole`, `select`).
    FsVaryingLoad,
    /// A pair of a varying lane and the constant 0.0, which Mesa selects as
    /// `U16_TO_U32` (bi_lower_mkvec_swz.c:256-257), an op not transcribed.
    ColourZeroHalf,
    /// A constant fp16 does not hold: one a mediump tree reads that rounds
    /// to no normal fp16 (Mesa's `_mesa_float_to_half` makes a subnormal,
    /// a zero or an infinity, which no reference draws; a normal one is
    /// rounded to nearest even, mixprec_hello.expect.json), or an inexact
    /// colour or point size constant of a highp shader or a vertex stage.
    Fp16Inexact,
    FauFull,
    Spill,
    /// More local variables than the selector's table (select.rs).
    TooManyLocals,
    /// More IR values than the selector's table (select.rs).
    TooManyValues,
    /// More distinct immediates outside the table than the constant
    /// histogram holds (fau.rs).
    TooManyConstants,
    /// A program longer than [`bir::MAX_INSTRS`].
    InstrTableFull,
    /// A program defining more than [`bir::MAX_NODES`] SSA values.
    ValueTableFull,
    /// A shader of more blocks than [`bir::MAX_BLOCKS`] or more `if`s than
    /// [`nir::MAX_IFS`].
    BlockTableFull,
    /// An `if` whose condition is not a comparison's value (a constant, a
    /// boolean operator's result), or an `if` after a `return`.
    IfForm,
    /// A comparison no reference draws (`!=`, an integer `==` or `!=`).
    CompareForm,
    /// A shape Mesa's algebraic rules rewrite into a form no reference
    /// draws: `max(x, 0.0)` (`fclamp_pos`), `clamp(x, -1.0, 1.0)`
    /// (`fsat_signed`), a negated `float(bool)` in a product.
    AlgebraicForm,
    /// An integer constant that the ISA's table holds only as a byte or a
    /// half, read by U32_TO_F32 or S32_TO_F32: Mesa packs the source's
    /// widen (valhall.c gives these sources one), which Arm's description
    /// fixes to none on v9-10 (isa-v9-v14.xml:17105, :20334, `widen0`
    /// `exact="none"`), so the packer cannot write Mesa's word.
    ConvertWiden,
    /// More expressions than the record holds, or one larger, moved by
    /// Mesa's link into the vertex shader (motion.rs).
    MovedTooLarge,
    /// A form only the shader NIR path makes, which Mesa lowers to an
    /// instruction the BIR does not have: a byte vector (`MKVEC.v4i8`,
    /// `SWZ.v4i8`) that `bi_lower_mkvec_swz` makes `V2U8_TO_V2U16` or
    /// `LSHIFT_OR.v4i8` (bi_lower_mkvec_swz.c:131-166),
    /// or a 16-bit `MUX` of whole words that `va_lower_isel` makes
    /// `CSEL.v2u16` (va_lower_isel.c:112-116).
    BirLacksOp,
    /// A vertex shader whose attribute numbering the walk cannot model:
    /// a lane's fold that Mesa's back end makes after it numbers the
    /// attribute locations (nir.rs `build`, docs/notes/mali-builtin-inputs.md
    /// "Attribute records"), where the walk without that fold refuses, or
    /// where the fold makes a varying lane a constant that Mesa's link
    /// keeps computed and the attribute numbering depends on the fold.
    AttributeNumbering,
    /// More uniform rows than the record's 16-bit count (#7106; a capacity,
    /// not a gap, like `OutOfScratch`).
    TooManyUniforms,
    /// The scratch arena ran out (reported as capacity, not as a gap).
    OutOfScratch,
    Defect(Defect),
}

impl MaliError {
    /// Every gap, for the tests that check the messages are distinct. A
    /// slice, so that a new gap adds its own line and no count.
    pub const GAPS: &'static [MaliError] = &[
        MaliError::BlendVariantNotLowered,
        MaliError::ControlFlow,
        MaliError::ControlFlowAtLink,
        MaliError::Arithmetic,
        MaliError::IntValue,
        MaliError::UniformType,
        MaliError::UniformArray,
        MaliError::UniformIndexed,
        MaliError::UniformPrecision,
        MaliError::FsUniform,
        MaliError::MixedPrecision,
        MaliError::PrecisionUnknown,
        MaliError::FragCoordMediump,
        MaliError::UboFallback,
        MaliError::UboRowsFull,
        MaliError::ArithConstant,
        MaliError::NegZeroShared,
        MaliError::Rebalance,
        MaliError::ConstantFold,
        MaliError::FusedMultiplyAdd,
        MaliError::Invariant,
        MaliError::TexVertex,
        MaliError::TexKind,
        MaliError::TexCount,
        MaliError::TexCoord,
        MaliError::TexArrayElement,
        MaliError::TexCoordShared,
        MaliError::TexLanes,
        MaliError::TexHighp,
        MaliError::DiscardForm,
        MaliError::LoopForm,
        MaliError::LoopMediump,
        MaliError::GuardMediump,
        MaliError::LoopVertex,
        MaliError::IndexedLocal,
        MaliError::SpecialInput,
        MaliError::NoPosition,
        MaliError::PositionLane,
        MaliError::VaryingLocation,
        MaliError::VaryingForm,
        MaliError::VaryingNotFromAttribute,
        MaliError::VaryingDuplicate,
        MaliError::FragmentTooLarge,
        MaliError::FsOperandForm,
        MaliError::FragOutput,
        MaliError::IntColour,
        MaliError::NoColour,
        MaliError::Interpolation,
        MaliError::ColourForm,
        MaliError::ColourPair,
        MaliError::FsVaryingLoad,
        MaliError::ColourZeroHalf,
        MaliError::Fp16Inexact,
        MaliError::FauFull,
        MaliError::Spill,
        MaliError::TooManyLocals,
        MaliError::TooManyValues,
        MaliError::TooManyConstants,
        MaliError::InstrTableFull,
        MaliError::ValueTableFull,
        MaliError::BlockTableFull,
        MaliError::IfForm,
        MaliError::CompareForm,
        MaliError::AlgebraicForm,
        MaliError::ConvertWiden,
        MaliError::MovedTooLarge,
        MaliError::BirLacksOp,
        MaliError::AttributeNumbering,
        MaliError::AttribLocationsAtLink,
        MaliError::ProgramVariant,
        MaliError::ProgramMixed,
    ];

    /// The log text of each gap.
    pub const fn message(self) -> &'static str {
        match self {
            MaliError::BlendVariantNotLowered => "a Mali blend shader variant is not lowered yet",
            MaliError::ControlFlow => "Valhall: control flow (if, a loop, a return before the end) is not lowered yet",
            MaliError::ControlFlowAtLink => {
                "Valhall: control flow in a fragment shader that only a never-written varying's undef removes, linked with a vertex shader that writes that varying, is not lowered yet"
            }
            MaliError::Arithmetic => {
                "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet"
            }
            MaliError::IntValue => "Valhall: an integer or boolean value is not lowered yet",
            MaliError::UniformType => {
                "Valhall: a uniform other than a float, vec2, vec3, vec4 or mat4 is not lowered yet"
            }
            MaliError::UniformArray => "Valhall: a uniform array is not lowered yet",
            MaliError::UniformIndexed => {
                "Valhall: a uniform read at a run-time index other than a float array's element or a mediump fragment shader's vec4 array first in the block read once, indexed by an int uniform, is not lowered yet"
            }
            MaliError::UniformPrecision => {
                "Valhall: a vertex shader uniform that is not highp (Mesa's fp16 uniform), other than a float, vec2, vec3, vec4 or mat4 that is neither an array nor a struct member, is not lowered yet"
            }
            MaliError::FsUniform => {
                "Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp, is not lowered yet"
            }
            MaliError::MixedPrecision => {
                "Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered yet"
            }
            MaliError::PrecisionUnknown => {
                "Valhall: a value whose precision class the front end does not know (a folded constant a full-width built-in reads, a constant shared at two widths) is not lowered yet"
            }
            MaliError::FragCoordMediump => {
                "Valhall: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract of x and y is not lowered yet"
            }
            MaliError::UboFallback => {
                "Valhall: a uniform past the FAU's 128 words (Mesa loads it from the UBO) is not lowered yet"
            }
            MaliError::UboRowsFull => {
                "Valhall: a uniform block of more than 256 rows (uniforms and array elements) or 512 words, or a loaded one of more than 32 rows, is not lowered yet"
            }
            MaliError::NegZeroShared => {
                "Valhall: a -0.0 that a comparison reads through a variable, or that another value reads too (Mesa's rules make it 0.0 there), is not lowered yet"
            }
            MaliError::ArithConstant => {
                "Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is not lowered yet"
            }
            MaliError::Rebalance => {
                "Valhall: three or more additions or multiplications in a chain (GLSL's do_rebalance_tree reassociates such a tree) is not lowered yet"
            }
            MaliError::ConstantFold => {
                "Valhall: a constant operation on or to a value that is not a finite normal float is not lowered yet"
            }
            MaliError::FusedMultiplyAdd => {
                "Valhall: a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet"
            }
            MaliError::Invariant => {
                "Valhall: an invariant output (Mesa keeps its arithmetic exact, unfused) is not lowered yet"
            }
            MaliError::TexVertex => {
                "Valhall: a vertex shader texture look-up other than 2D or cube look-ups at a level (a size query), or its fp16 texels read by a mediump operation other than a product or sum, is not lowered yet"
            }
            MaliError::TexKind => {
                "Valhall: a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map, a size query) is not lowered yet"
            }
            MaliError::TexCount => {
                "Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet"
            }
            MaliError::TexCoord => {
                "Valhall: a texture coordinate other than a vec2 varying read whole or two constants is not lowered yet"
            }
            MaliError::TexArrayElement => {
                "Valhall: a cube map look-up through a sampler array element other than the first is not lowered yet"
            }
            MaliError::TexCoordShared => {
                "Valhall: a varying read both as a texture coordinate and in the colour's arithmetic is not lowered yet"
            }
            MaliError::TexLanes => {
                "Valhall: a texture result's lanes other than its own pairs in order (a swizzle, a lane alone) is not lowered yet"
            }
            MaliError::TexHighp => {
                "Valhall: a highp sampler (Mesa keeps its look-up 32-bit) is not lowered yet"
            }
            MaliError::DiscardForm => {
                "Valhall: a discard other than a highp fragment shader's `if (a < b) discard;` with no else (an unconditional one, one among other statements, one under another if, a mediump shader's) is not lowered yet"
            }
            MaliError::LoopForm => {
                "Valhall: a loop past Mesa's unroll limits or with two run-time breaks, or a kept loop with more than two breaks, a continue other than the step's at its top or the colour written inside, is not lowered yet"
            }
            MaliError::LoopMediump => {
                "Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge) is not lowered yet"
            }
            MaliError::GuardMediump => {
                "Valhall: a break or continue behind a run-time condition in a loop a mediump fragment shader unrolls (Mesa's ladder of fp16 selects) is not lowered yet"
            }
            MaliError::LoopVertex => "Valhall: a loop in a vertex shader is not lowered yet",
            MaliError::IndexedLocal => "Valhall: an indexed local variable is not lowered yet",
            MaliError::SpecialInput => {
                "Valhall: a built-in input (gl_FragCoord, gl_FrontFacing, gl_PointCoord, gl_VertexID, gl_InstanceID) is not lowered yet"
            }
            MaliError::NoPosition => "Valhall: a vertex shader that leaves gl_Position unwritten is not lowered yet",
            MaliError::PositionLane => "Valhall: a gl_Position lane left unwritten is not lowered yet",
            MaliError::VaryingLocation => "Valhall: a vertex shader varying at location 16 or above is not lowered yet",
            MaliError::VaryingForm => "Valhall: a varying lane left unwritten is not lowered yet",
            MaliError::VaryingNotFromAttribute => {
                "Valhall: a varying lane computed from no attribute (a constant or a uniform alone, which Mesa's link moves or rewrites) is not lowered yet"
            }
            MaliError::VaryingDuplicate => {
                "Valhall: two varying lanes of equal value (Mesa's link merges them) is not lowered yet"
            }
            MaliError::AttribLocationsAtLink => {
                "Valhall: a vertex shader whose active attributes take more than 16 locations, without the link's locations (glBindAttribLocation), is not lowered yet"
            }
            MaliError::ProgramVariant => {
                "Valhall: a variant of a stage the shader NIR path compiled for its program is not lowered yet"
            }
            MaliError::ProgramMixed => {
                "Valhall: a stage of a shader NIR program linked with a stage of the old path is not lowered yet"
            }
            MaliError::FsOperandForm => {
                "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet"
            }
            MaliError::FragmentTooLarge => {
                "Valhall: a fragment colour of more than 255 vectorised operations and operands is not lowered yet"
            }
            MaliError::FragOutput => "Valhall: a fragment output other than gl_FragColor is not lowered yet",
            MaliError::IntColour => {
                "Valhall: an integer colour output other than one declared `highp uvec4` (an ivec4, int or uint, fewer lanes, or a uvec4 mediump or highp only by `precision highp int`) is not lowered yet"
            }
            MaliError::NoColour => "Valhall: a fragment shader that leaves gl_FragColor unwritten is not lowered yet",
            MaliError::Interpolation => "Valhall: a flat, centroid or noperspective varying is not lowered yet",
            MaliError::ColourForm => {
                "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"
            }
            MaliError::ColourPair => "Valhall: a colour pair of a constant then a varying lane is not lowered yet",
            MaliError::FsVaryingLoad => {
                "Valhall: a fragment varying load or conversion of a form no reference draws (a colour lane of unmeasured precision beside a mediump varying, an aligned pair converted apart, lanes converted out of Mesa's order) is not lowered yet"
            }
            MaliError::ColourZeroHalf => {
                "Valhall: a colour pair of a varying lane and 0.0 (Mesa's U16_TO_U32) is not lowered yet"
            }
            MaliError::Fp16Inexact => {
                "Valhall: a constant fp16 does not hold (past its normal range, or a highp colour or point size constant not exactly) is not lowered yet"
            }
            MaliError::FauFull => "Valhall: a program whose sysvals overflow the FAU is not lowered yet",
            MaliError::Spill => {
                "Valhall: a program needing more than the split file's 32 work registers (the full file, spilling) is not lowered yet"
            }
            MaliError::TooManyLocals => "Valhall: a shader with more than 256 local variables is not lowered yet",
            MaliError::TooManyValues => {
                "Valhall: a shader of more than 2048 IR values (or 1536 instructions before selection) is not lowered yet"
            }
            MaliError::TooManyConstants => {
                "Valhall: a program with more than 64 distinct immediates outside the table is not lowered yet"
            }
            MaliError::InstrTableFull => {
                "Valhall: a program longer than the back end's 1536-instruction table (or a block longer than 512) is not lowered yet"
            }
            MaliError::ValueTableFull => {
                "Valhall: a program defining more than the back end's 1536 SSA values is not lowered yet"
            }
            MaliError::BlockTableFull => {
                "Valhall: a shader of more than 128 basic blocks or 32 ifs is not lowered yet"
            }
            MaliError::IfForm => {
                "Valhall: an if whose condition is not a comparison (a constant, a boolean operator) is not lowered yet"
            }
            MaliError::CompareForm => {
                "Valhall: a comparison other than <, <=, >, >= and == of floats and < of ints (no reference draws it) is not lowered yet"
            }
            MaliError::AlgebraicForm => {
                "Valhall: a shape Mesa's algebraic rules rewrite without a reference (max(x, 0.0), clamp(x, -1.0, 1.0), a negated float(bool) in a product) is not lowered yet"
            }
            MaliError::ConvertWiden => {
                "Valhall: an integer-to-float conversion of a constant the ISA's table holds only as a byte or a half is not lowered yet"
            }
            MaliError::MovedTooLarge => {
                "Valhall: more than 4 fragment expressions, or one of more than 8 operations, that Mesa's link moves into the vertex shader is not lowered yet"
            }
            MaliError::BirLacksOp => {
                "Valhall: a form that lowers to V2U8_TO_V2U16, LSHIFT_OR.v4i8 or CSEL.v2u16 is not lowered yet"
            }
            MaliError::AttributeNumbering => {
                "Valhall: a vertex shader whose attribute numbering waits for a fold Mesa's back end makes after it numbers the locations, of a form the walk does not model, is not lowered yet"
            }
            MaliError::TooManyUniforms => "Valhall: a shader with more than 65535 uniform rows does not fit the record",
            MaliError::OutOfScratch => "Valhall: the scratch arena ran out",
            MaliError::Defect(_) => "Valhall back end defect: an invariant of the pipeline did not hold",
        }
    }
}

impl core::fmt::Debug for MaliError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.message())?;
        if let MaliError::Defect(d) = self {
            write!(f, " ({d:?})")?;
        }
        Ok(())
    }
}

impl From<bir::Full> for MaliError {
    fn from(f: bir::Full) -> MaliError {
        match f {
            bir::Full::Instrs => MaliError::InstrTableFull,
            bir::Full::Values => MaliError::ValueTableFull,
            bir::Full::Blocks => MaliError::BlockTableFull,
        }
    }
}

fn refused(e: MaliError) -> CompileError {
    match e {
        MaliError::OutOfScratch => CompileError::OutOfMemory { which: Which::Scratch, left: 0 },
        e => CompileError::BackEnd(super::codegen::BackEndError::Mali(e)),
    }
}

/// The second program of a vertex shader (Mesa's `secondary_*` fields of
/// `pan_shader_info::vs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Secondary {
    /// Byte offset of the varying program from the start of the code.
    pub offset: u32,
    pub preload: u64,
    pub work_reg_count: u8,
}

/// Where a varying slot lives (`enum pan_varying_section`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Position,
    Generic,
}

/// One slot of a vertex shader's varying layout (`pan_varying_slot`): the
/// output (None = gl_Position, else the varying location), its 32-bit
/// components, its section and byte offset in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VaryingSlot {
    pub varying: Option<u8>,
    pub comps: u8,
    pub section: Section,
    pub offset: u16,
    /// The components in the layout, from `offset` on: every one of a
    /// vertex output, the ones a fragment shader reads (Mesa's link keeps
    /// only those, `compact_varyings`, nir_fs.rs `layout`).
    pub mask: u8,
}

/// [`MaliShader::magic`]'s value ("MALI").
pub const MALI_RECORD_MAGIC: u32 = 0x494c_414d;

/// What a compiled stage needs from the frame beside its code. `'k` is the
/// life of the memory the slices live in: the shader record's keep extent
/// for a record [`MaliShader::of`] finds, which is as long as the
/// `ShcShader` it is read from is held (the keep memory of a freed record
/// is the next compile's).
#[derive(Clone, Copy, Debug)]
pub struct MaliShader<'k> {
    /// [`MALI_RECORD_MAGIC`]: what [`MaliShader::of`] checks before it reads
    /// the rest.
    pub magic: u32,
    pub stage: u32,
    /// The registers the hardware preloads, bit n = rn (`info.preload`).
    pub preload: u64,
    /// `info.work_reg_count` (32: the split file).
    pub work_reg_count: u8,
    /// The varying program, when the vertex shader has one.
    pub secondary: Option<Secondary>,
    /// Vertex, with a gl_PointSize write: the byte offset of the position
    /// program without the point size store (Mesa's `no_psiz_offset`, the
    /// one a draw that is not of points runs, pan_cmdstream.c), after the
    /// position program that has it.
    pub no_psiz_offset: Option<u32>,
    /// The push constants, one 32-bit word each, in FAU order (slot = word
    /// / 2). A trace pads the block to whole slots with a zero word.
    pub fau: &'k [fau::FauWord],
    /// Vertex: (GL location, attribute record) of each attribute read.
    pub attributes: &'k [(u8, u8)],
    /// Vertex: the varying layout; fragment: the varyings read, as the
    /// vertex layout's generic slots.
    pub varyings: &'k [VaryingSlot],
    /// Fragment: colour output 0 is written as fp16 (`blend[0].type` =
    /// `nir_type_float16`).
    pub colour_f16: bool,
    /// Fragment: the colour outputs the program writes, bit i = render
    /// target i (Mesa's `outputs_written >> FRAG_RESULT_DATA0`; gl_FragColor
    /// and `layout(location = 0)` are bit 0), each its own `BLEND` on
    /// `blend_descriptor_<i>` (nir_fs.rs `Fs::targets`). What the frame's
    /// `ShaderMeta::colour_outputs` takes (src/mali/frame.rs: DCD1's render
    /// target mask, the targets the draw needs); 0 for a vertex shader.
    pub colour_outputs: u32,
    /// Fragment: a varying is read in part ([`VaryingSlot::mask`]), so the
    /// program's vertex shader is built for these reads
    /// ([`compile_vs_for_reads`], at glLinkProgram).
    pub compacted: bool,
    /// Fragment: the expressions Mesa's link moves into the program's
    /// vertex shader (motion.rs), which is built for them too; vertex: the
    /// ones it was built for (none for a shader compiled alone).
    pub moved: &'k [motion::Moved],
    /// The sampler binding whose texture and sampler the stage's look-up
    /// reads at descriptor index [`nir_fs::TEX_INDEX`] of the stage's
    /// texture and sampler tables, if the shader makes one (a vertex
    /// shader's: both IDVS programs read the vertex tables). The first of
    /// [`MaliShader::samplers`].
    pub sampler: Option<u8>,
    /// The sampler bindings at descriptor indices 0, 1, .. of the stage's
    /// texture and sampler tables, one per sampler the program reads, in
    /// binding order (texmore_2: `u_tex0`, `u_tex1`; case149_vsunits:
    /// `u_s0` .. `u_s15` of a vertex shader; each look-up's handle names
    /// its index, [`nir_fs::tex_handle`]).
    pub samplers: &'k [u8],
    /// Bit i: the look-up at descriptor index i ([`MaliShader::samplers`]
    /// `[i]`) is a cube map's (`TEX_SINGLE ... .cube`), whose texture
    /// descriptor must be a cube's: the draw refuses a unit with no
    /// complete cube map for it, in either stage (src/mali/backend.rs
    /// `stage_texture`).
    pub cube_samplers: u64,
    /// Bit i: the cube look-up at descriptor index i reads the cube as the
    /// 2D array of its six faces (`TEX_SINGLE ... .2d.array_enable` at the
    /// face's layer: a vertex stage's in a build that reports ES 2.0,
    /// [`vertex_cubes_as_layers`], docs/notes/mali-cube-noseam.md), so its
    /// texture descriptor must be that view of the cube (src/mali/backend.rs
    /// `stage_texture`). A subset of [`MaliShader::cube_samplers`].
    pub cube_layers: u64,
    /// Fragment: the uniform block the program loads from memory (an
    /// `LD_PKA` of a uniform array element at a run-time index), in Mesa's
    /// packed layout ([`select::UboLayout`]'s rows), which the frame uploads
    /// as UBO 0 of the stage's resource table; empty when every uniform
    /// read is a pushed FAU word (Mesa's `ubo_mask` bit 0 clear).
    pub ubo: &'k [UboRow],
    /// Fragment: the shader's quads need their helper invocations (an
    /// implicit-LOD look-up: NIR's `needs_coarse_quad_helper_invocations`,
    /// which Mesa folds into `contains_barrier`, pan_compiler.c:276).
    pub helper_threads: bool,
    /// Fragment: the program discards (`info.fs.can_discard`, NIR's
    /// `uses_discard`, pan_compiler.c:255): the draw runs it even with no
    /// colour written, keeps forward pixel kill off, marks the coverage
    /// modified and updates depth/stencil late (src/mali/frame.rs,
    /// docs/notes/mali-discard.md).
    pub can_discard: bool,
    /// Fragment: the shader alone, refused for control flow, compiled with
    /// every varying lane it declares as an undef ([`compile_linked_blocks`]).
    /// The record only answers glCompileShader: its code is the program's
    /// only beside a vertex shader that never writes those varyings, and
    /// the link then compiles the program's fragment shader again (with the
    /// vertex shader's lanes or the zero list), so a link that would keep
    /// this record is refused ([`program_reads`],
    /// [`MaliError::ControlFlowAtLink`]).
    pub undef_inputs: bool,
    /// The program both stages were compiled for by the shader NIR path
    /// (snir/product.rs, feature `mali-shader-nir`): the same non-zero key
    /// in the program's two records, whose varying layout is in their
    /// words, so the link pairs them as they are (link.rs `pair`). 0 for a
    /// record of the old path.
    pub program: u64,
    /// The stage alone, refused by the old path with this refusal, in the
    /// shader NIR path's class (`snir::product::owns_alone`): the record
    /// has no code and answers glCompileShader only. Mesa compiles at
    /// glLinkProgram, so the verdict waits for the link: the program
    /// through the shader NIR path, or refused there with this refusal
    /// (online/backend.rs `vs_for_fragment`). None for every other record.
    pub awaits_program: Option<MaliError>,
}

impl MaliShader<'_> {
    /// The preloaded r48-r63 as the frame builder's `ShaderMeta::preload`
    /// takes them (`info.preload >> 48`, src/mali/frame.rs).
    pub fn preload_r48_r63(&self) -> u32 {
        (self.preload >> 48) as u32
    }

    /// The FAU register's 64-bit slot count (`fau()` in src/mali/frame.rs:
    /// the words rounded up to whole slots).
    pub fn fau_slots(&self) -> usize {
        self.fau.len().div_ceil(2)
    }

    /// The record of a stage this back end compiled, or None for a record
    /// of another origin or a freed one. The online back end's cache takes
    /// `priv_` for its own record when it publishes a shader and keeps this
    /// back end's pointer beside it (`online::backend::backend_priv`), which
    /// is where the GL core's copies lead. The record and its slices are
    /// borrowed for as long as `sh` is: they live in the shader's keep
    /// extent, which is freed only after its last holder lets go.
    pub fn of(sh: &ShcShader) -> Option<&MaliShader<'_>> {
        let p = super::backend::backend_priv(sh) as *const MaliShader<'static>;
        if p.is_null() || p.align_offset(core::mem::align_of::<MaliShader>()) != 0 {
            return None;
        }
        // SAFETY: an aligned pointer into the keep region, from a live cache
        // record or a code generator's tagged `priv_` (backend_priv returns
        // nothing else); this back end is the only producer of such a
        // record, written by `record` in the extent of the shader that
        // points at it. The magic is a check of that, not the proof.
        let r = unsafe { &*p };
        (r.magic == MALI_RECORD_MAGIC).then_some(r)
    }
}

/// The back end's fixed tables, each with its capacity: what one compile
/// may hold. A shader that needs more is refused by its own gap, never
/// truncated; how much of each the compiles so far used is the high-water
/// mark ([`high_water`]), logged each time it rises, so the tables are sized
/// from measurement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Table {
    /// The front end's IR values (nir.rs and select.rs `MAX_VALUES`).
    IrValues,
    /// The front end's local variables (`MAX_LOCALS`).
    Locals,
    /// The vertex program's NIR instructions (nir.rs `MAX_NODES`).
    NirNodes,
    /// One program's BIR instructions (bir.rs `MAX_INSTRS`).
    Instrs,
    /// One program's SSA values (bir.rs `MAX_NODES`).
    Values,
    /// A shader's push words (fau.rs `FAU_MAX_WORDS`).
    FauWords,
    /// One program's distinct immediates outside the table (fau.rs
    /// `MAX_CONSTANTS`).
    Constants,
    /// A stage's rows in the block layout, one per uniform or mediump
    /// array element (select.rs `MAX_LAYOUT_ROWS`).
    UboRows,
    /// A fragment colour's vectorised nodes (nir_fs.rs `MAX_PAIR_NODES`).
    FragPairNodes,
}

impl Table {
    pub const ALL: [Table; 9] = [
        Table::IrValues,
        Table::Locals,
        Table::NirNodes,
        Table::Instrs,
        Table::Values,
        Table::FauWords,
        Table::Constants,
        Table::UboRows,
        Table::FragPairNodes,
    ];

    /// The name the log line gives it.
    pub const fn label(self) -> &'static str {
        match self {
            Table::IrValues => "IR values",
            Table::Locals => "locals",
            Table::NirNodes => "NIR instructions",
            Table::Instrs => "BIR instructions",
            Table::Values => "BIR values",
            Table::FauWords => "FAU words",
            Table::Constants => "immediates",
            Table::UboRows => "uniform rows",
            Table::FragPairNodes => "fragment pair nodes",
        }
    }

    pub const fn capacity(self) -> usize {
        match self {
            Table::IrValues => nir::MAX_VALUES,
            Table::Locals => nir::MAX_LOCALS,
            Table::NirNodes => nir::MAX_NODES,
            Table::Instrs => bir::MAX_INSTRS,
            Table::Values => bir::MAX_NODES,
            Table::FauWords => fau::FAU_MAX_WORDS,
            Table::Constants => fau::MAX_CONSTANTS,
            Table::UboRows => select::MAX_LAYOUT_ROWS,
            Table::FragPairNodes => nir_fs::MAX_PAIR_NODES,
        }
    }
}

/// The most of each [`Table`] any compile has used, in [`Table::ALL`]'s
/// order.
static HIGH_WATER: [core::sync::atomic::AtomicUsize; Table::ALL.len()] =
    [const { core::sync::atomic::AtomicUsize::new(0) }; Table::ALL.len()];

/// The most of `t` any compile has used since boot.
pub fn high_water(t: Table) -> usize {
    HIGH_WATER[t as usize].load(core::sync::atomic::Ordering::Relaxed)
}

/// What one compile used of each table: noted as it goes, published once
/// when the compile ends, refused or not ([`Marks::publish`]).
#[derive(Clone, Copy, Default)]
struct Marks([usize; Table::ALL.len()]);

impl Marks {
    fn note(&mut self, t: Table, used: usize) {
        let m = &mut self.0[t as usize];
        *m = (*m).max(used);
    }

    /// One program's instructions and values.
    fn prog(&mut self, p: &Prog<'_>) {
        self.note(Table::Instrs, p.peak);
        self.note(Table::Values, p.ssa_alloc as usize);
    }

    /// Raise each table's high-water mark to this compile's use, with a log
    /// line for each one that rose.
    fn publish(&self) {
        for t in Table::ALL {
            let used = self.0[t as usize];
            let was = HIGH_WATER[t as usize].fetch_max(used, core::sync::atomic::Ordering::Relaxed);
            if used > was {
                crate::glog!("mali shaderc table '{}': high-water {} of {}", t.label(), used, t.capacity());
            }
        }
    }
}

/// One program after every pass: its words (padding included), preload and
/// work registers.
struct Compiled {
    words: usize,
    preload: u64,
    work_reg_count: u8,
}

/// Run the passes after selection on `p`, writing the words into `out`.
fn finish(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    ubo: &select::UboLayout,
    scratch: &Arena<'_>,
    out: &mut [u64],
    marks: &mut Marks,
) -> Result<Compiled, MaliError> {
    let r = finish_passes(p, fau_layout, fragment, ubo, scratch, out, marks);
    marks.prog(p);
    marks.note(Table::FauWords, fau_layout.count);
    r
}

fn finish_passes(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    ubo: &select::UboLayout,
    scratch: &Arena<'_>,
    out: &mut [u64],
    marks: &mut Marks,
) -> Result<Compiled, MaliError> {
    fau::push_ubo(p, fau_layout, fragment, ubo)?;
    /* bifrost_compile.c `bi_compile_variant_nir`, in its order */
    opt::mod_prop_forward(p)?;
    opt::mod_prop_backward(p);
    opt::dce(p);
    finish_tail(p, fau_layout, fragment, scratch, out, marks)
}

/// [`finish_passes`] for the shader NIR path (docs/notes/mali-shader-nir.md,
/// section 6.2 item 4): first [`early_passes_nir`], then the same tail
/// ([`finish_tail`]).
#[cfg(any(test, feature = "host-test", feature = "mali-shader-nir"))]
#[cfg_attr(
    not(any(test, feature = "mali-shader-nir")),
    expect(dead_code, reason = "the shader NIR selector's tests (snir/select_tests.rs) call it")
)]
fn finish_passes_nir(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    ubo: &select::UboLayout,
    scratch: &Arena<'_>,
    out: &mut [u64],
    marks: &mut Marks,
) -> Result<Compiled, MaliError> {
    early_passes_nir(p, fau_layout, fragment, ubo, scratch)?;
    finish_tail(p, fau_layout, fragment, scratch, out, marks)
}

/// The passes Mesa runs between selection and the modifier propagation,
/// which the walks' BIR does not need (bifrost_compile.c:4443-4471,
/// [`opt::lower_swizzle`], [`opt::copy_prop`] and [`opt::constant_fold`]),
/// the propagation, and its first `bi_opt_cse` with a DCE on each side.
/// Mesa's `optimize` is on, its `pushable_ubos` set, and the arch-7
/// preload block does not run (arch 10).
#[cfg(any(test, feature = "host-test", feature = "mali-shader-nir"))]
fn early_passes_nir(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    ubo: &select::UboLayout,
    scratch: &Arena<'_>,
) -> Result<(), MaliError> {
    opt::lower_swizzle(p)?;
    fau::push_ubo(p, fau_layout, fragment, ubo)?;
    opt::copy_prop(p, scratch, true)?;
    while opt::constant_fold(p)? {
        opt::copy_prop(p, scratch, false)?;
    }
    opt::mod_prop_forward(p)?;
    opt::mod_prop_backward(p);
    opt::dce(p);
    opt::cse(p);
    opt::dce(p);
    Ok(())
}

/// The passes from `bi_opt_reorder_push` on (bifrost_compile.c:4472 to
/// the packing), the same for both paths, `bi_iterator_schedule` (:4561)
/// included. The walks' kept loops carry a pass counter Mesa has not
/// (nir_fs.rs `loop_cap_limit`, a deliberate deviation); its words are
/// no iterator and an iterator does not move past them
/// ([`sched::iterator_schedule`]), so tests.rs pins them (`CapEdit`) as
/// the walks place them.
fn finish_tail(
    p: &mut Prog<'_>,
    fau_layout: &mut fau::Layout,
    fragment: bool,
    scratch: &Arena<'_>,
    out: &mut [u64],
    marks: &mut Marks,
) -> Result<Compiled, MaliError> {
    fau::reorder_push(p, fau_layout)?;
    opt::lower_opt_instructions(p);
    opt::lower_mkvec_swz(p)?;
    opt::lower_isel(p)?;
    opt::fuse_add_imm(p);
    opt::fuse_cmp(p);
    marks.note(Table::Constants, fau::lower_constants(p, fau_layout, true)?);
    opt::lower_branch(p);
    if fragment {
        flow::analyze_helper_requirements(p);
    }
    sched::iterator_schedule(p)?;
    sched::pressure_schedule(p, scratch)?;
    if p.n == 0 {
        return Ok(Compiled { words: 0, preload: 0, work_reg_count: 0 });
    }
    let work_reg_count = ra::allocate(p, scratch)?;
    opt::control_flow(p);
    flow::assign_slots(p);
    flow::insert_flow_control_nops(p, fragment)?;
    flow::merge_flow(p, fragment);
    flow::mark_last(p);
    let preload = flow::preload_mask(p, fragment);
    if fragment {
        pack::lower_blend(p)?;
    }
    let words = pack::pack(p, out)?;
    Ok(Compiled { words, preload, work_reg_count })
}

/// The position program without its point size store, packed into `out`
/// (bifrost_compile.c:4724-4750): the store is removed, a NOP keeping its
/// flow control in its place when it had any (`bi_before_instr(write)`:
/// in the store's own block, also when it ended a block of a program with
/// control flow); nothing is scheduled again. The words written, 0 for a
/// program with no point size store.
fn no_psiz_copy(p: &mut Prog<'_>, out: &mut [u64]) -> Result<usize, MaliError> {
    if !remove_psiz_write(p)? {
        return Ok(0);
    }
    pack::pack(p, out)
}

/// [`no_psiz_copy`]'s edit: the first point size store removed, a NOP with
/// its flow control in its place; false when there is none.
fn remove_psiz_write(p: &mut Prog<'_>) -> Result<bool, MaliError> {
    let Some(at) = p.as_slice().iter().position(|i| matches!(i.op, bir::Op::StoreI16 { .. })) else {
        return Ok(false);
    };
    let (flow, block) = (p.as_slice()[at].flow, p.as_slice()[at].block);
    p.remove(at);
    if flow != bir::flow::NONE {
        p.insert_in(at, Ins::nop(flow), block)?;
    }
    Ok(true)
}

/// The longest code one stage makes: three programs of [`bir::MAX_INSTRS`]
/// (the position program, its no_psiz copy, the varying program), each
/// padded.
const MAX_CODE_WORDS: usize = 3 * (bir::MAX_INSTRS + 18);

/// The attribute records a vertex shader may read (the frame builder's
/// `MAX_ATTRIBUTES`).
const MAX_ATTRIBUTES: usize = 16;

/// A stage's code and record, before they are copied to keep.
pub struct StageCode<'s> {
    pub code: &'s [u64],
    pub info: MaliShader<'static>,
    fau: fau::Layout,
    /// The uniform block the program loads ([`MaliShader::ubo`]; empty
    /// when it loads none).
    ubo: select::UboLayout,
    attributes: [(u8, u8); MAX_ATTRIBUTES],
    nattr: usize,
    /// What the vertex shader's program drew on ([`nir::Prod`], a bit
    /// each): the population tests.rs references.
    pub prods: u32,
    /// The rows of emit.rs the fragment graph selected ([`emit::bit`]).
    pub rows: u128,
    /// What this compile used of each [`Table`], in [`Table::ALL`]'s order.
    pub marks: [usize; Table::ALL.len()],
    /// The position slot, then the generic varyings.
    varyings: [VaryingSlot; 1 + select::MAX_VARYINGS],
    nvar: usize,
    /// The expressions moved into the vertex shader ([`MaliShader::moved`]).
    moved: [motion::Moved; motion::MAX_MOVED],
    nmoved: usize,
    /// The stage's sampler bindings ([`MaliShader::samplers`]).
    samplers: [u8; nir_fs::MAX_LOOK_UPS],
    nsamplers: usize,
}

fn prog<'s>(scratch: &Arena<'s>) -> Result<Prog<'s>, MaliError> {
    let ins = scratch.alloc_filled(bir::MAX_INSTRS, Ins::NOP).map_err(|_| MaliError::OutOfScratch)?;
    Ok(Prog::new(ins))
}

/// The width of a fragment shader's float values. Mesa takes it from GLSL
/// precision in its GLSL front end: `lower_precision` lowers a mediump or
/// lowp operation to fp16 and leaves a highp one at fp32 (compiler/glsl/
/// lower_precision.cpp:295-312, `handle_precision`; run for an ES stage
/// with the fp16 cap, glsl_parser_extras.cpp:2487-2491), and it retypes a
/// mediump temporary but no shader input (:1023-1060), so a varying keeps
/// its declared precision. The rule here is per shader: the default float
/// precision in force at `main` picks the path (highp: fp32 lanes,
/// nir_fs.rs `select_highp`; otherwise the fp16 pairs), and a value of the
/// other width is refused ([`MaliError::MixedPrecision`]) where the path
/// would compute it at the wrong one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FsPrecision {
    /// The default float precision at `main` is highp.
    pub highp: bool,
    /// A local, a global, a parameter or a function's result is declared
    /// at the other width, or a precision statement in a block changes it.
    pub mixed: bool,
    /// The varying locations declared at the other width (bit n: location
    /// n).
    pub other: u32,
    /// The sampler bindings declared highp (bit n: binding n), set by the
    /// compile from the declarations: a cube look-up of one is 32-bit in a
    /// highp shader (nir_fs.rs `walk_nodes`).
    pub highp_samplers: u32,
    /// The float uniforms a mediump shader keeps fp32 (bit k: the module's
    /// uniform k), set by the compile from the declarations: one declared
    /// highp, a struct's member and `gl_DepthRange`'s (lower_precision
    /// retypes a plain float variable of a lower precision only,
    /// lower_precision.cpp:1022-1035). The walk reads each lane at 32 bits
    /// and narrows it (`f2fmp`, fshighp_color's `V2F32_TO_V2F16 r0, u2.w0,
    /// u2.w1`).
    pub fp32_uniforms: u64,
    /// The colour is an ES 3.00 output declared highp: Mesa stores it at
    /// fp32 (`blend[0].type` = `nir_type_float32`, `BLEND.v4.f32`), where
    /// gl_FragColor (mediump in ES 1.00) and a mediump output are fp16
    /// (case114_f.expect.json, alu_divloop.expect.json).
    pub colour_f32: bool,
    /// The colour is an ES 3.00 output declared `highp uvec4`: Mesa stores
    /// its four words as they are (`nir_type_uint32`, `BLEND.v4.u32`) and
    /// tests the constant alpha 1.0 (fbload_fbload_int.expect.json's
    /// `ATEST ... 0x3F800000`).
    pub colour_u32: bool,
    /// gl_FragCoord is highp: the shader is ES 3.00 or later, where Mesa
    /// declares the built-in highp, and mediump in ES 1.00
    /// (builtin_variables.cpp:1333-1335, `frag_coord_precision`;
    /// docs/notes/mali-fragcoord-mediump.md 1).
    pub frag_coord_highp: bool,
    /// The locals a mediump ES 1.00 shader declares highp, by the FNV-1a
    /// hash of their names ([`name_hash`]; at most four): not [`mixed`]
    /// yet, for the walk keeps a highp local that only copies gl_FragCoord
    /// (glmark2's `highp vec2 FragCoord = gl_FragCoord.xy`, nir_fs.rs
    /// `highp_copy`) and marks any other mixed.
    ///
    /// [`mixed`]: FsPrecision::mixed
    pub highp_locals: [u64; 4],
    /// A mediump ES 1.00 shader declares a global `const` float highp:
    /// not [`mixed`] yet, for the walk keeps one whose every highp
    /// operation is a tree of highp constants GLSL folds at fp32
    /// (deqp_vsconst_fsdiv_highp_mat2's `const highp mat2 in0 / in1`,
    /// nir_fs.rs `highp_consts_fold`) and marks any other mixed.
    ///
    /// [`mixed`]: FsPrecision::mixed
    pub highp_consts: bool,
    /// The vertex shader's constant varying lanes Mesa's link propagates
    /// into this shader, at this shader's varying locations
    /// ([`link::FsConsts`]; none for a shader compiled alone).
    pub consts: link::FsConsts,
    /// `highp` comes from the declarations alone: no default float
    /// precision, every float declared highp ([`FsPrecision::of`]). The
    /// highp path does not take every such shader yet (a varying read bare
    /// by an operation before its load is placed: deqp_arith_matrix
    /// _storeout_fs_highp's `IrIndex`, which a `precision highp float` gives
    /// at the tip too), so one it refuses is compiled under the rule before
    /// it ([`FsPrecision::of_explicit`]) and keeps that refusal.
    pub implicit_highp: bool,
}

impl FsPrecision {
    /// Colour output 0 is stored as fp16 (`MaliShader::colour_f16`, Mesa's
    /// `blend[0].type` = `nir_type_float16`): neither a highp float nor an
    /// integer output. The one rule the record, and through it the blend
    /// shader's key (src/mali/blend.rs `shader_key`), takes the type from.
    pub fn colour_f16(&self) -> bool {
        !self.colour_f32 && !self.colour_u32
    }

    /// The precision of fragment shader `src`, whose IR is `m`.
    pub fn of<'s>(m: &ir_mod::Module<'_>, src: &'s str, scratch: &Arena<'s>) -> Result<FsPrecision, MaliError> {
        Self::of_with(m, src, scratch, true)
    }

    /// [`FsPrecision::of`] without the implicit highp of a shader with no
    /// default precision ([`FsPrecision::implicit_highp`]): the rule that
    /// was in force before it, which the compile falls back to.
    pub fn of_explicit<'s>(
        m: &ir_mod::Module<'_>,
        src: &'s str,
        scratch: &Arena<'s>,
    ) -> Result<FsPrecision, MaliError> {
        Self::of_with(m, src, scratch, false)
    }

    fn of_with<'s>(
        m: &ir_mod::Module<'_>,
        src: &'s str,
        scratch: &Arena<'s>,
        implicit: bool,
    ) -> Result<FsPrecision, MaliError> {
        use super::ast::{BaseType, Decl, DeclId, Precision, StorageQualifier};
        let defect = |_| MaliError::Defect(Defect::IrIndex);
        let pre = super::pp::preprocess(scratch, src).map_err(defect)?;
        let ast = super::parser::parse(scratch, pre.tokens).map_err(defect)?;
        let ast = super::parser::resolve_io(scratch, ast, super::sema::Stage::Fragment).map_err(defect)?;
        let float = |b: &BaseType<'_>| matches!(b, BaseType::Float | BaseType::Vec(_) | BaseType::Mat(..));
        let integer =
            |b: &BaseType<'_>| matches!(b, BaseType::Int | BaseType::IVec(_) | BaseType::Uint | BaseType::UVec(_));
        /* the default in force at each function's definition; main's picks */
        let mut dflt = Precision::Default;
        let mut at_main = None;
        let mut at_fns = [false; 4];
        for d in ast.top_level() {
            match *d {
                Decl::Precision { precision, base: BaseType::Float, .. } => dflt = precision,
                Decl::Function { name: "main", body: Some(_), .. } => at_main = Some(dflt),
                Decl::Function { body: Some(_), .. } => at_fns[dflt as usize] = true,
                _ => {}
            }
        }
        /* no default float precision, and every float the shader declares
         * (a varying, a local or a constant at least) declared highp: each
         * operation is highp, which lower_precision leaves at fp32, so the
         * shader is the highp path's (dEQP's `const highp mat2 in0`, `varying
         * highp float v_coords`, `highp mat2 res`:
         * deqp_misc_constmat_mat2_highp's `FMA.f32` and `FADD.f32 .h0`) */
        let no_default = implicit
            && at_main.unwrap_or(dflt) == Precision::Default
            && !ast.decls.iter().any(|d| matches!(d, Decl::Precision { base: BaseType::Float, .. }));
        let all_highp = no_default && {
            let mut named = 0usize;
            /* a matrix varying's too (deqp_fclane_mat_vec_lanes,
             * _mat_elem_pairs, _mat_cols_sum: its slots' loads stand first,
             * nir_fs.rs `matrix_slot`, and a matrix local is not grafted,
             * `grafted_locals`) */
            let all = ast.decls.iter().all(|d| match *d {
                Decl::Var { storage, ty, .. } if float(&ty.base) => {
                    named += usize::from(storage != StorageQualifier::Uniform);
                    ty.precision == Precision::High
                }
                Decl::Function { ret, .. } if float(&ret.base) => ret.precision == Precision::High,
                _ => true,
            });
            all && named > 0 && ast.params.iter().all(|p| !float(&p.ty.base) || p.ty.precision == Precision::High)
        };
        let highp = at_main.unwrap_or(dflt) == Precision::High || all_highp;
        let other = |p: Precision| p != Precision::Default && (p == Precision::High) != highp;
        /* a function defined under the other default computes at its width */
        let mixed =
            [Precision::Low, Precision::Medium, Precision::High].into_iter().any(|p| at_fns[p as usize] && other(p));
        let mut f = FsPrecision {
            highp,
            mixed,
            frag_coord_highp: pre.version >= 300,
            implicit_highp: all_highp && at_main.unwrap_or(dflt) != Precision::High,
            ..FsPrecision::default()
        };
        let mut dflt = Precision::Default;
        for d in ast.top_level() {
            match *d {
                Decl::Precision { precision, base: BaseType::Float, .. } => dflt = precision,
                Decl::Var { storage: StorageQualifier::FragOut, ty, .. } if float(&ty.base) => {
                    let p = if ty.precision == Precision::Default { dflt } else { ty.precision };
                    f.colour_f32 |= p == Precision::High;
                }
                /* an integer output. The one a Mesa reference draws is a
                 * `uvec4` declared `highp` (fbload_int.frag's `o_color`,
                 * intuni_intrt.frag's `o_v`): Mesa stores its words as
                 * computed, `BLEND.v4.u32` (fbload_fbload_int.expect.json).
                 * Any other has no reference and is refused by name, never
                 * taken for a float colour: an `ivec4` (`BLEND.v4.i32`), an
                 * `int`, `uint` or narrower vector, a `mediump` or `lowp`
                 * one, and a `uvec4` that is highp only through `precision
                 * highp int` (the same type, but no reference shows Mesa's
                 * words for it) */
                Decl::Var { storage: StorageQualifier::FragOut, ty, .. } if integer(&ty.base) => {
                    if ty.base != BaseType::UVec(4) || ty.precision != Precision::High {
                        return Err(MaliError::IntColour);
                    }
                    f.colour_u32 = true;
                }
                Decl::Var { storage: StorageQualifier::Varying, ty, name, .. } if float(&ty.base) => {
                    let p = if ty.precision == Precision::Default { dflt } else { ty.precision };
                    let decl = m.inputs.iter().find(|i| i.kind == ir_mod::IoKind::Varying && i.name == name);
                    if let Some(i) = decl.filter(|_| other(p)) {
                        f.other |= 1u32.checked_shl(i.location as u32).ok_or(MaliError::VaryingLocation)?;
                    }
                }
                _ => {}
            }
        }
        /* every other declaration, at any scope: the varyings are above, a
         * uniform is FsUniform's, an ES 3.00 output the colour's */
        let mut nhighp = 0;
        for (i, d) in ast.decls.iter().enumerate() {
            f.mixed |= match *d {
                /* a highp local of a mediump ES 1.00 shader: the walk's to
                 * judge ([`FsPrecision::highp_locals`]) */
                Decl::Var { storage: StorageQualifier::None, ty, name, .. }
                    if float(&ty.base)
                        && ty.precision == Precision::High
                        && !highp
                        && pre.version < 300
                        && nhighp < f.highp_locals.len()
                        && !ast.top.contains(&DeclId(i as u32)) =>
                {
                    f.highp_locals[nhighp] = name_hash(name);
                    nhighp += 1;
                    false
                }
                /* a global highp `const` of a mediump ES 1.00 shader: the
                 * walk's to judge ([`FsPrecision::highp_consts`]) */
                Decl::Var { storage: StorageQualifier::Const, ty, .. }
                    if float(&ty.base)
                        && ty.precision == Precision::High
                        && !highp
                        && pre.version < 300
                        && ast.top.contains(&DeclId(i as u32)) =>
                {
                    f.highp_consts = true;
                    false
                }
                Decl::Var { storage: StorageQualifier::None | StorageQualifier::Const, ty, .. } => {
                    float(&ty.base) && other(ty.precision)
                }
                Decl::Function { ret, .. } => float(&ret.base) && other(ret.precision),
                Decl::Precision { precision, base: BaseType::Float, .. } => {
                    !ast.top.contains(&DeclId(i as u32)) && other(precision)
                }
                _ => false,
            };
        }
        /* a named highp parameter of a mediump ES 1.00 shader is a highp
         * local to the walk, judged as one ([`FsPrecision::highp_locals`],
         * the same four slots): its value folds or is a highp copy
         * (deqp_mixprec2_hp_out_param). An unnamed one, or one past the
         * slots, has no reference: the shader is mixed */
        for p in ast.params.iter().filter(|p| float(&p.ty.base) && other(p.ty.precision)) {
            match p.name {
                Some(name)
                    if p.ty.precision == Precision::High
                        && !highp
                        && pre.version < 300
                        && nhighp < f.highp_locals.len() =>
                {
                    f.highp_locals[nhighp] = name_hash(name);
                    nhighp += 1;
                }
                _ => f.mixed = true,
            }
        }
        Ok(f)
    }
}

/// The FNV-1a hash of a local's name ([`FsPrecision::highp_locals`]); never
/// 0, the table's empty entry.
pub fn name_hash(name: &str) -> u64 {
    let h = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    h.max(1)
}

/// Compile one stage's IR (the code and the facts; the record is made by
/// [`compile_linked_blocks`]).
///
/// `precision` is each uniform's declared precision (the front end's
/// `reflect::uniform_decls`): Mesa keeps a mediump or lowp uniform as fp16
/// (`LowerPrecisionFloat16Uniforms`), so a vertex shader's must be highp
/// and a fragment shader's is the fp16 block. `fs` is a fragment shader's
/// float precision ([`FsPrecision::of`]).
pub fn compile_module<'s>(
    m: &ir_mod::Module<'_>,
    precision: &[super::reflect::UniformDecl<'_>],
    fs: FsPrecision,
    scratch: &Arena<'s>,
) -> Result<StageCode<'s>, MaliError> {
    compile_module_on(m, precision, fs, None, &[], None, scratch)
}

/// [`compile_module`] of a vertex shader for a program: `reads` are the
/// program's fragment shader's (its record's generic varyings: location
/// and component mask), and only those components are stored, as Mesa's
/// link compacts them; `moved` the fragment shader's expressions the link
/// moves here (motion.rs).
pub fn compile_module_for<'s>(
    m: &ir_mod::Module<'_>,
    precision: &[super::reflect::UniformDecl<'_>],
    reads: Option<&[(u8, u8)]>,
    moved: &[motion::Moved],
    scratch: &Arena<'s>,
) -> Result<StageCode<'s>, MaliError> {
    compile_module_on(m, precision, FsPrecision::default(), reads, moved, None, scratch)
}

/// [`compile_module`] and [`compile_module_for`] in one; `order` a
/// fragment shader's varyings in its program's vertex order (link.rs
/// [`link::VaryingOrder`]).
fn compile_module_on<'s>(
    m: &ir_mod::Module<'_>,
    precision: &[super::reflect::UniformDecl<'_>],
    fs: FsPrecision,
    reads: Option<&[(u8, u8)]>,
    moved: &[motion::Moved],
    order: Option<link::VaryingOrder>,
    scratch: &Arena<'s>,
) -> Result<StageCode<'s>, MaliError> {
    /* GLSL's do_rebalance_tree and do_algebraic, ahead of NIR (glsl.rs);
     * a mediump or lowp uniform is fp16 storage, as for the walks */
    let fp16 = |name: &str| {
        use super::ast::Precision;
        precision.iter().any(|u| u.name == name && matches!(u.precision, Precision::Medium | Precision::Low))
    };
    /* the `if`s Mesa leaves no trace of, ahead of everything (cfdead.rs);
     * a varying the program's fragment shader does not read is dead in a
     * vertex shader, unless the link moves an expression here that may */
    let varying = |loc: u8| !moved.is_empty() || reads.is_none_or(|r| r.iter().any(|&(l, mask)| l == loc && mask != 0));
    let folded = cfdead::pass(m, &varying, scratch)?.map(|f| f.module(m));
    let m = folded.as_ref().unwrap_or(m);
    let rw = glsl::passes(m, m.stage == SHC_STAGE_FRAGMENT && fs.highp, &fp16, scratch)?;
    let rewritten = rw.map(|(instrs, shape)| shape.module(instrs, m));
    let m = rewritten.as_ref().unwrap_or(m);
    let mut marks = Marks::default();
    if m.instrs.len() <= Table::IrValues.capacity() {
        marks.note(Table::IrValues, m.instrs.len());
    }
    if m.locals.len() <= Table::Locals.capacity() {
        marks.note(Table::Locals, m.locals.len());
    }
    let r = compile_stage(m, precision, fs, reads, moved, order, scratch, &mut marks);
    marks.publish();
    r.map(|sc| StageCode { marks: marks.0, ..sc })
}

/// The declared precision of uniform `name` (a row of the front end's
/// module), from the interface's declarations: a plain uniform's own, or a
/// member's of a struct uniform (`u_fill.matrix`), which the struct's
/// spelling carries (reflect.rs `UniformDecl::ty`: `struct Fill{highp mat4
/// matrix;...}`). A member of a nested struct or of an array of structs has
/// none here.
fn uniform_precision(decls: &[super::reflect::UniformDecl<'_>], name: &str) -> Option<super::ast::Precision> {
    use super::ast::Precision;
    if let Some(u) = decls.iter().find(|u| u.name == name) {
        return Some(u.precision);
    }
    let (base, member) = name.split_once('.')?;
    /* the built-in's members are highp (GLSL ES 1.00 section 7.5; the
     * front end appends them as rows of their own, depthrange_vs) */
    if base == "gl_DepthRange" {
        return Some(Precision::High);
    }
    if member.contains(['.', '[']) {
        return None;
    }
    /* an array of structs' element (`u_lights[0].position`,
     * deqp_unitype_vsmat3_light): the array's declaration */
    let base = base.split_once('[').map_or(base, |(b, _)| b);
    let ty = decls.iter().find(|u| u.name == base)?.ty;
    let ty = if ty.ends_with(']') { ty.rsplit_once('[').map_or(ty, |(t, _)| t) } else { ty };
    let body = ty.strip_prefix("struct ")?.split_once('{')?.1.strip_suffix('}')?;
    if body.contains('{') {
        return None;
    }
    /* an array member is declared `m2[3]` (deqp_uniarray_struct) */
    let named = |m: &str| m.split_whitespace().last().and_then(|t| t.split('[').next()) == Some(member);
    let m = body.split(';').find(|m| named(m))?;
    match m.split_whitespace().next()? {
        "highp" => Some(Precision::High),
        "mediump" => Some(Precision::Medium),
        "lowp" => Some(Precision::Low),
        _ => Some(Precision::Default),
    }
}

/// The declared precision of struct member `name` (`u_var.m1.ms2[0].mss0`)
/// at any depth: the struct uniform's spelling holds its nested structs'
/// bodies (reflect.rs `UniformDecl::ty`: `struct structType{mediump mat4
/// m0;struct subStructType{mediump mat2 ms0;..} m1;..}`), an array's index
/// left out of the path. For the vertex walk's mediump matrix members
/// (nir.rs `member16`; deqp_vsuniarr_nested_mat), beside
/// [`uniform_precision`], which looks up one level.
fn member_precision(decls: &[super::reflect::UniformDecl<'_>], name: &str) -> Option<super::ast::Precision> {
    use super::ast::Precision;
    fn strip(seg: &str) -> &str {
        seg.split_once('[').map_or(seg, |(b, _)| b).trim()
    }
    let mut path = name.split('.');
    let base = strip(path.next()?);
    let mut ty = decls.iter().find(|u| u.name == base)?.ty.trim();
    let mut prec = None;
    for seg in path {
        let seg = strip(seg);
        let body = ty.strip_prefix("struct ")?;
        let open = body.find('{')?;
        let close = body.rfind('}')?;
        let body = &body[open + 1..close];
        /* the members at depth 0, each `[prec] type name[n]` or `struct
         * T{..} name[n]` */
        let mut found = None;
        let (mut depth, mut start) = (0i32, 0usize);
        for (i, ch) in body.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                ';' if depth == 0 => {
                    let mem = body[start..i].trim();
                    start = i + 1;
                    let decl = mem.rsplit_once(|c: char| c == '}' || c.is_whitespace()).map_or(mem, |(_, d)| d);
                    if strip(decl) == seg {
                        found = Some(mem);
                        break;
                    }
                }
                _ => {}
            }
        }
        let mem = found?;
        if mem.starts_with("struct ") {
            let end = mem.rfind('}')?;
            ty = &mem[..=end];
            prec = None;
        } else {
            prec = Some(match mem.split_whitespace().next()? {
                "highp" => Precision::High,
                "mediump" => Precision::Medium,
                "lowp" => Precision::Low,
                _ => Precision::Default,
            });
            ty = "";
        }
    }
    prec
}

/// `gl_type` is not an int, uint or bool (scalar or vector) uniform: those
/// are one 32-bit word at any precision (Mesa's `LowerPrecisionFloat16Uniforms`
/// touches float uniforms only), so only a float one can make a highp shader
/// mixed. `GL_BOOL_VEC4` (0x8B59) is a bool vector too (the range once ended
/// at `bvec3`, so a `bvec4` uniform counted as float). An unknown type counts
/// as float.
fn is_float_uniform(gl_type: u16) -> bool {
    !matches!(gl_type, 0x1404 | 0x1405 | 0x8B53..=0x8B59 | 0x8DC6..=0x8DC8)
}

/// A mediump fragment shader's walk `f` reads two words of a struct's float
/// members that are not next to each other in the block. Mesa keeps the
/// members fp32 and loads each word the shader reads alone; two loads of
/// neighbouring words are joined (`nir_opt_load_store_vectorize`), and only
/// then are their narrowings one `V2F32_TO_V2F16` (linkage.uniform_struct:
/// `val.a`, `val.b`, `V2F32_TO_V2F16.discard r0, u2.w1, u2.w0`). Words apart
/// are narrowed alone (linkage.uniform_struct_vec4's `val.b.y + val.a.x`:
/// `FADD.f32 r0.h0, u2.w0, 0x0.neg` and `FADD.f32 r1.h0, u2.w1, 0x0.neg`).
/// The routes of a colour of booleans and of integers' floats pair them
/// anyway: a value Mesa's, words not. A built-in's members (`gl_DepthRange`)
/// are not a struct uniform's here, nor a bool or bvec member's words: Mesa
/// reads each one whole as an operand of the `LSHIFT_AND/OR.i32` chains,
/// with no narrowing to pair (deqp_fsunif5_struct_in_array_fs). With `bools`
/// a `bvec4` member's words count as before (`Fs::bool_words_apart`).
fn reads_member_words_apart(m: &ir_mod::Module<'_>, f: &nir_fs::Fs<'_>, bools: bool) -> bool {
    let member = |d: u16| {
        m.uniforms.iter().any(|u| {
            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                && u.name.contains('.')
                && !u.name.starts_with("gl_")
                && (is_float_uniform(u.gl_type) || (bools && u.gl_type == 0x8B59))
                && d >= u.dword_off
                && d < u.dword_off + u.dwords.max(1)
        })
    };
    let mut words = [0u16; 4];
    let mut n = 0;
    for &id in &f.nir.order[..f.nir.len] {
        if let nir::Kind::Uniform { dword, .. } = f.nir.nodes[id as usize].kind {
            if member(dword) && !words[..n].contains(&dword) {
                /* more words than any reference reads */
                if n == words.len() {
                    return true;
                }
                words[n] = dword;
                n += 1;
            }
        }
    }
    words[..n].sort_unstable();
    words[..n].windows(2).any(|w| w[1] != w[0] + 1)
}

fn compile_stage<'s>(
    m: &ir_mod::Module<'_>,
    precision: &[super::reflect::UniformDecl<'_>],
    fs: FsPrecision,
    reads: Option<&[(u8, u8)]>,
    moved: &[motion::Moved],
    order: Option<link::VaryingOrder>,
    scratch: &Arena<'s>,
    marks: &mut Marks,
) -> Result<StageCode<'s>, MaliError> {
    use super::ast::Precision;
    let prec = |name: &str| precision.iter().find(|u| u.name == name).map(|u| u.precision);
    let out = scratch.alloc_filled(MAX_CODE_WORDS, 0u64).map_err(|_| MaliError::OutOfScratch)?;
    let mut layout = fau::Layout::EMPTY;
    let empty = MaliShader {
        magic: MALI_RECORD_MAGIC,
        stage: m.stage,
        preload: 0,
        work_reg_count: 0,
        secondary: None,
        no_psiz_offset: None,
        fau: &[],
        attributes: &[],
        varyings: &[],
        colour_f16: false,
        colour_outputs: 0,
        compacted: false,
        moved: &[],
        sampler: None,
        samplers: &[],
        cube_samplers: 0,
        cube_layers: 0,
        helper_threads: false,
        can_discard: false,
        ubo: &[],
        undef_inputs: false,
        program: 0,
        awaits_program: None,
    };
    let none = VaryingSlot { varying: None, comps: 0, section: Section::Position, offset: 0, mask: 0 };
    let mut sc = StageCode {
        code: &[],
        info: empty,
        fau: fau::Layout::EMPTY,
        ubo: select::UboLayout::NONE,
        attributes: [(0, 0); MAX_ATTRIBUTES],
        nattr: 0,
        varyings: [none; 1 + select::MAX_VARYINGS],
        nvar: 0,
        prods: 0,
        rows: 0,
        marks: [0; Table::ALL.len()],
        moved: [motion::Moved::NONE; motion::MAX_MOVED],
        nmoved: 0,
        samplers: [0; nir_fs::MAX_LOOK_UPS],
        nsamplers: 0,
    };
    let total = if m.stage == SHC_STAGE_VERTEX {
        if moved.len() > motion::MAX_MOVED {
            return Err(MaliError::MovedTooLarge);
        }
        sc.moved[..moved.len()].copy_from_slice(moved);
        sc.nmoved = moved.len();
        /* a struct uniform's members too (es100/texfill.vert's `u_fill`);
         * only a plain uniform is fp16 (lower_precision.cpp:1026-1031 asks
         * for a float base type: a struct keeps its members fp32) */
        let prec = |name: &str| uniform_precision(precision, name);
        let fp16 = |name: &str| {
            precision.iter().any(|u| u.name == name && matches!(u.precision, Precision::Medium | Precision::Low))
        };
        /* and a struct's mediump or lowp member, which the walk narrows
         * where it is a matrix (nir.rs `member16`; its storage stays fp32,
         * `fp16_uniform`) */
        let fp16m = |name: &str| {
            fp16(name)
                || name.contains('.')
                    && matches!(
                        prec(name).or_else(|| member_precision(precision, name)),
                        Some(Precision::Medium | Precision::Low)
                    )
        };
        let mut vs = nir::build(m, scratch, reads, moved, &fp16m)?;
        marks.note(Table::NirNodes, vs.n);
        let ubo = select::UboLayout::vs(m, &vs)?;
        /* the narrowings of mediump struct-member words that read one
         * joined load become pairs (nir.rs `pair_narrowings`) */
        nir::pair_narrowings(&mut vs, &ubo)?;
        marks.note(Table::UboRows, ubo.rows());
        /* an `LD_PKA` reads the block from memory: the frame uploads it in
         * this layout (uniarray_vs) */
        if select::UboLayout::loaded(&vs) {
            sc.ubo = ubo.kept()?;
        }
        /* an fp16 uniform is lowered (nir.rs `fp16_uniform`), and a struct's
         * member is fp32 whatever its precision (lower_precision.cpp:1029-1031
         * asks for a float base type; vsstruct_partial's `val.a` is `u5.w1`,
         * its `f2f32(f2fmp(x))` folded), a nested struct's too, an array
         * on its path or not (deqp_vsunif_struct_int's `s.b.b`;
         * deqp_unif2_arr_struct_array's `s[0].b[1].b[0]`, its mediump reads
         * narrowed where read, nir.rs `vs_is_member32`): any other uniform
         * not highp has no reference */
        for u in m.uniforms.iter().filter(|u| ubo.word(u.dword_off).is_some()) {
            let member = u.name.contains('.');
            /* a bool has no precision (GLSL ES 1.00 section 4.5.2: the
             * qualifier applies to floats and ints) and is a 32-bit word
             * of 0 / ~0 in Mesa (`UniformBooleanTrue`), whatever the
             * stage: deqp_intval_uniapi_bool_vs's `u_var` (plan #377
             * lower-intval-2) */
            let bool = nir::bool_type(u.gl_type as u32);
            /* an int is a 32-bit word whatever its precision (`caps->int16`
             * is false, pan_screen.c:591: lower_precision narrows no
             * integer): a mediump int read only as an fp16 array's run-time
             * index (deqp_uniarray_dyn_vec{2,3,4}_vs's `ui_zero`, the
             * `LSHIFT_OR.i32 r1, u5.w1, ..` of its pushed word) */
            let index = nir::index16_only(&vs, u.dword_off);
            /* and as a value: a mediump int / ivec is the same raw word
             * (deqp_loops_vs_for_uni's `uniform mediump int ui_three`,
             * `u5.w1` read in place; plan #387 intval-vs16, vs16-2) */
            let int = nir::int_type(u.gl_type as u32);
            if !member
                && !bool
                && !index
                && !int
                && !matches!(prec(u.name), Some(Precision::High))
                && ubo.half(u.dword_off).is_none()
            {
                return Err(MaliError::UniformPrecision);
            }
        }
        sc.prods = vs.prods;
        let mut p = prog(scratch)?;
        let sel = select::vs_variant(&mut p, &mut vs, 0, &ubo, scratch);
        marks.prog(&p);
        sel?;
        let pos = finish(&mut p, &mut layout, false, &ubo, scratch, out, marks)?;
        let no_psiz = no_psiz_copy(&mut p, &mut out[pos.words..])?;
        if no_psiz > 0 {
            sc.info.no_psiz_offset = Some((pos.words * 8) as u32);
        }
        let pos_words = pos.words + no_psiz;
        let mut p = prog(scratch)?;
        if vs.nvar > 0 {
            let sel = select::vs_variant(&mut p, &mut vs, 1, &ubo, scratch);
            marks.prog(&p);
            sel?;
        }
        let var = finish(&mut p, &mut layout, false, &ubo, scratch, &mut out[pos_words..], marks)?;
        sc.info.preload = pos.preload;
        sc.info.work_reg_count = pos.work_reg_count;
        /* the bindings by descriptor index (`nir::build` ranks them, as
         * the fragment's) */
        for (index, sampler) in vs.bound_samplers() {
            let i = usize::from(index);
            let slot = sc.samplers.get_mut(i).ok_or(MaliError::Defect(Defect::IrIndex))?;
            *slot = sampler;
            sc.nsamplers = sc.nsamplers.max(i + 1);
        }
        sc.info.sampler = sc.samplers[..sc.nsamplers].first().copied();
        for index in vs.cube_samplers() {
            sc.info.cube_samplers |= 1u64.checked_shl(u32::from(index)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
        for index in vs.cube_layers() {
            sc.info.cube_layers |= 1u64.checked_shl(u32::from(index)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
        if var.words > 0 {
            sc.info.secondary = Some(Secondary {
                offset: (pos_words * 8) as u32,
                preload: var.preload,
                work_reg_count: var.work_reg_count,
            });
        }
        /* the attribute records: one per location Mesa numbers, in
         * location order (`nir::Nir::counted`: the locations read, and one
         * whose load only the back end's late fold removes, vsattr_latefold's
         * `d`, which keeps its record and its descriptor with no load;
         * `nir::Nir::attribute_record`); a matrix takes one location per
         * column, each its own record (other_63_matattr: mat4 `a_xf` at 1
         * is records 1..4; vsattr_matcol: a mat2's unread column 0 takes
         * none). Two attributes the link bound to one location
         * (`compile_vs_mapped_blocks`) are two declarations of it and one
         * record: it is listed once. */
        let mut listed = 0u64;
        for d in m.inputs.iter() {
            let ir_mod::IoSlot::Attrib(base) = d.slot() else { continue };
            for loc in (0..glsl::columns(d.gl_type)).filter_map(|c| base.checked_add(c)) {
                let bit = 1u64.checked_shl(u32::from(loc)).unwrap_or(0);
                if vs.counted & bit & !listed != 0 {
                    listed |= bit;
                    let slot = sc.attributes.get_mut(sc.nattr).ok_or(MaliError::Defect(Defect::IrIndex))?;
                    *slot = (loc, vs.attribute_record(loc)?);
                    sc.nattr += 1;
                }
            }
        }
        sc.varyings[0] = VaryingSlot { varying: None, comps: 4, section: Section::Position, offset: 0, mask: 0xf };
        sc.nvar = 1;
        for (k, (v, &mask)) in vs.varyings[..vs.nvar].iter().zip(&vs.masks).enumerate() {
            /* an output the program's fragment shader does not read is not
             * in the layout: Mesa's link removes it (nir_opt_varyings.c
             * `remove_dead_varyings`), and the frame counts what is listed
             * as the varyings written */
            if mask == 0 {
                continue;
            }
            /* one record per run of its words ([`nir::runs`]) */
            let words: [Option<u8>; 4] =
                core::array::from_fn(|c| (mask & (1 << c) != 0).then_some(vs.lane_words[k][c]));
            let (runs, nruns) = nir::runs(words);
            for &(offset, mask) in &runs[..nruns] {
                *sc.varyings.get_mut(sc.nvar).ok_or(MaliError::VaryingLocation)? = VaryingSlot {
                    varying: Some(v.location),
                    comps: mask.count_ones() as u8,
                    section: Section::Generic,
                    offset,
                    mask,
                };
                sc.nvar += 1;
            }
        }
        pos_words + var.words
    } else {
        let mut fs = fs;
        for u in m.uniforms.iter().filter(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK) {
            if matches!(prec(u.name), Some(Precision::High)) {
                fs.highp_samplers |= 1u32.checked_shl(u32::from(u.binding)).unwrap_or(0);
            }
        }
        /* a highp output of a mediump shader: an fp32 store of fp16 values
         * (no reference) */
        if (fs.colour_f32 || fs.colour_u32) && !fs.highp {
            return Err(MaliError::MixedPrecision);
        }
        /* the float uniforms a mediump shader keeps fp32: declared highp, a
         * struct's member (lower_precision.cpp:1029-1031 asks for a float
         * base type) or a built-in's (`gl_DepthRange`, highp) */
        let fp32 =
            |name: &str| name.contains('.') || matches!(uniform_precision(precision, name), Some(Precision::High));
        if !fs.highp {
            for (k, u) in m.uniforms.iter().enumerate() {
                let float = matches!(u.gl_type, 0x1406 | 0x8B50..=0x8B52 | 0x8B5A..=0x8B5C);
                if u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK && float && fp32(u.name) {
                    fs.fp32_uniforms |= 1u64.checked_shl(k as u32).ok_or(MaliError::FsUniform)?;
                }
            }
        }
        /* a mediump colour of vector arithmetic under one flattened `if`
         * (case 142): Mesa's chunked program (vec16.rs), not the lane walk's */
        let highp = |name: &str| fp32(name);
        if !fs.highp && !fs.mixed {
            if let Some(g) = vec16::program(m, scratch, &highp)? {
                let mut p = prog(scratch)?;
                let mut rows = 0u128;
                let sel = vec16::select(&mut p, &g, &mut rows);
                marks.prog(&p);
                sel?;
                marks.note(Table::UboRows, g.ubo.rows());
                let c = finish(&mut p, &mut layout, true, &g.ubo, scratch, out, marks)?;
                sc.info.preload = c.preload;
                sc.info.work_reg_count = c.work_reg_count;
                sc.info.colour_f16 = fs.colour_f16();
                sc.info.colour_outputs = 1;
                sc.rows = rows;
                sc.code = &out[..c.words];
                sc.fau = layout;
                return Ok(sc);
            }
        }
        let mut f = nir_fs::walk(m, scratch, fs)?;
        /* the link's code motion (motion.rs): a highp shader's graph is
         * the linker's; a mediump shader converts its float inputs first
         * (lower_precision), which stops their chains, but not an integer
         * one's (case 89's flat `uint`, whose `float(v_idx) / 4.0` is
         * fp32, intbool_89_flatlast): motion.rs takes no fp16 node */
        motion::move_into_producer(&mut f, m)?;
        sc.moved = f.moved;
        sc.nmoved = f.nmoved;
        for t in f.look_ups() {
            let decl = m
                .uniforms
                .iter()
                .find(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK && u.binding == t.sampler);
            /* a highp shader's look-up takes it at 32 bits */
            let taken = fs.highp;
            if !taken && decl.is_some_and(|u| matches!(prec(u.name), Some(Precision::High))) {
                return Err(MaliError::TexHighp);
            }
        }
        nir_fs::layout(&mut f, m, order)?;
        let mut p = prog(scratch)?;
        let sel = if fs.highp {
            /* the fp32 uniform block; a uniform declared at the other
             * precision is Mesa's fp16 one (LowerPrecisionFloat16Uniforms) */
            let ubo = select::UboLayout::fs32(m, &f.nir)?;
            for u in m.uniforms.iter().filter(|u| ubo.word(u.dword_off).is_some()) {
                /* a struct member without a qualifier has the default in
                 * force, highp here (case 55's `u_clear.first`) */
                let member = || {
                    uniform_precision(precision, u.name)
                        .map(|p| if p == Precision::Default { Precision::High } else { p })
                };
                f.mixed |=
                    is_float_uniform(u.gl_type) && !matches!(prec(u.name).or_else(member), Some(Precision::High));
            }
            nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo)
        } else if nir_fs::mask_colour(&f) || nir_fs::array_look_ups(&f) {
            /* a mediump shader's colour of masks: the fp16 uniform block
             * (case 72's `u_in`, its fp16 half read by `F16_TO_S32`; case
             * 112's bool, a word) */
            let highp = |name: &str| fp32(name);
            nir_fs::fuse16(&mut f);
            nir_fs::vectorise_int_sources(&mut f)
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::bool_colour(&f) {
            /* a mediump shader's colour of booleans with fp16 compares on
             * varying lanes (dEQP's `isOk` chains, deqp_intval_reslib_*): the
             * lanes converted as `nir_lower_mediump_io` does, then a highp
             * shader's program with the fp16 lanes paired. The block is
             * laid out as the walk reads it: a struct's float member fp32
             * (`FsPrecision::fp32_uniforms`), not fp16 halves the code would
             * read as fp32 words (linkage.uniform_struct) */
            let highp = |name: &str| fp32(name);
            let member = if reads_member_words_apart(m, &f, false) { Err(MaliError::FsUniform) } else { Ok(()) };
            f.bool_words_apart = reads_member_words_apart(m, &f, true);
            member
                .and_then(|()| nir_fs::convert_inputs16(&mut f, matrix_inputs(m)))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::int_colour16(&f) {
            /* a mediump shader's colour of integers' floats, narrowed where
             * they are stored and paired by the colour's arithmetic (dEQP's
             * operator suite, deqp_intval_opfs_add_int_mediump): a highp
             * shader's program; the block as the walk reads it, as above */
            let highp = |name: &str| fp32(name);
            let member = if reads_member_words_apart(m, &f, false) { Err(MaliError::FsUniform) } else { Ok(()) };
            member
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::int_sum_colour16(&f) {
            /* a mediump shader's fp32 sum of an integer's float and widened
             * fp16 uniforms, narrowed where a mediump variable takes it,
             * beside fp16 lanes on varying lanes (deqp_mixprec2_struct_nested):
             * the lanes converted as `nir_lower_mediump_io` does, then a
             * highp shader's program */
            let highp = |name: &str| fp32(name);
            nir_fs::fuse16_lanes(&mut f);
            nir_fs::int_sum_order(&mut f);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::loop16(&f) {
            /* a mediump shader's kept loop (docs/notes/mali-deqp-loops.md
             * section 10): a highp shader's blocks, its carried pairs two
             * 16-bit `vec2` phis, the varying lanes an fp16 operation reads
             * converted as `nir_lower_mediump_io` does (the dynamic bound's
             * `int(v_one + 0.5)`), without the pairing and the code motion
             * of a colour of booleans' route (`inputs16`: the body's `vec2`s
             * stay where their local is stored) */
            let highp = |name: &str| fp32(name);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .map(|()| f.inputs16 = false)
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::read16(&f) {
            /* a mediump shader's loop unrolled by the local array it reads
             * (docs/notes/mali-deqp-loops.md section 15): the passes'
             * guards flattened as a highp shader's regions, the varying
             * lanes converted as `nir_lower_mediump_io` does */
            let highp = |name: &str| fp32(name);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::guarded16(&f) || nir_fs::kept16(&f) || nir_fs::frag32(&f) {
            /* a mediump shader's unrolled loop with run-time guards: the
             * graph's regions flattened as a highp shader's, its fp16 nodes
             * paired afterwards (cflow_71_deadloop); or its `if`s with a
             * look-up under them, kept as blocks with a branch
             * (cflow_148_texbranch); or a mediump ES 3.00 shader's fp32
             * island of the highp gl_FragCoord (case 218 shadowcmp) */
            let highp = |name: &str| fp32(name);
            select::UboLayout::fs16(m, &f.nir, &highp)
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else if nir_fs::multi16(&f) {
            /* a mediump shader's look-ups beside another at computed
             * coordinates (TEX_MULTI, gm2_texmulti_1..3: desktop blur's
             * passes): the varying lanes converted as `nir_lower_mediump_io`
             * does, then a highp shader's program with each coordinate a
             * pair and the colour's fp16 lanes paired */
            let highp = |name: &str| fp32(name);
            nir_fs::convert_inputs16(&mut f, matrix_inputs(m))
                .and_then(|()| select::UboLayout::fs16(m, &f.nir, &highp))
                .and_then(|ubo| nir_fs::select_highp(&mut p, &mut f, &ubo, scratch).map(|()| ubo))
        } else {
            /* the fp16 uniform block (LowerPrecisionFloat16Uniforms); a
             * uniform declared highp is Mesa's fp32 one, refused */
            let highp = |name: &str| fp32(name);
            select::UboLayout::fs16(m, &f.nir, &highp)
                .and_then(|ubo| nir_fs::select(&mut p, &mut f, &ubo).map(|()| ubo))
        };
        marks.note(Table::NirNodes, f.nir.n);
        marks.note(Table::FragPairNodes, f.npairs);
        marks.prog(&p);
        let ubo = sel?;
        /* a value of the other width, when no other gap stood first */
        if f.mixed {
            return Err(MaliError::MixedPrecision);
        }
        marks.note(Table::UboRows, ubo.rows());
        let c = finish(&mut p, &mut layout, true, &ubo, scratch, out, marks)?;
        sc.info.preload = c.preload;
        sc.info.work_reg_count = c.work_reg_count;
        sc.info.colour_f16 = fs.colour_f16();
        sc.info.colour_outputs = f.colour_outputs();
        sc.info.compacted = f.compacted;
        /* the bindings by descriptor index ([`nir_fs::layout`] numbers them:
         * a look-up's sampler, a `textureSize`'s) */
        for (index, sampler) in f.bound_samplers() {
            let i = usize::from(index);
            let slot = sc.samplers.get_mut(i).ok_or(MaliError::Defect(Defect::IrIndex))?;
            *slot = sampler;
            sc.nsamplers = sc.nsamplers.max(i + 1);
        }
        sc.info.sampler = sc.samplers[..sc.nsamplers].first().copied();
        for (_, t) in f.live_look_ups().filter(|(_, t)| t.cube.is_some()) {
            sc.info.cube_samplers |= 1u64.checked_shl(u32::from(t.index)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
        /* a program with an `LD_PKA` reads the block from memory: the frame
         * uploads it in this layout (Mesa's `ubo_mask` bit 0) */
        if f.nubo > 0 {
            sc.ubo = ubo.kept()?;
        }
        /* a look-up takes its LOD from the derivatives, unless it is a
         * cube's at a given level (`txl` has no implicit
         * derivative: 0dce654a8:tools/mali/board-ref/2026-10-24-mesa-refs4/mesa/
         * mesa-es3cube.pandecode, `Requires helper threads: false`) or a
         * `texelFetch` (`TEX_FETCH` is none of `bi_instr_uses_helpers`';
         * fbload_fbload.trace, `Requires helper threads: false`). A
         * derivative reads the quad's other lanes (`CLPER`, a helper user
         * of `bi_instr_uses_helpers`, flow.rs): NIR's `ddx` / `ddy` set the
         * same `needs_quad_helper_invocations` as an implicit-LOD look-up
         * (nir_gather_info.c; docs/notes/mali-derivatives.md 6.5) */
        let deriv = [nir::Alu::Fddx, nir::Alu::Fddy]
            .iter()
            .any(|&op| f.rows & emit::bit(emit::Row { op, bits: 16, width: 1 }) != 0);
        sc.info.helper_threads = f.live_look_ups().any(|(_, t)| t.computed()) || deriv;
        sc.info.can_discard = f.discards > 0;
        sc.rows = f.rows;
        for r in &f.reads[..f.nreads] {
            sc.varyings[sc.nvar] = VaryingSlot {
                varying: Some(r.location),
                comps: r.mask.count_ones() as u8,
                section: Section::Generic,
                offset: r.offset,
                mask: r.mask,
            };
            sc.nvar += 1;
        }
        c.words
    };
    sc.code = &out[..total];
    sc.fau = layout;
    Ok(sc)
}

use super::ir as ir_mod;

/// Per instruction of `m`: it lies in the side of an `if` that Mesa's
/// compile removes, so nothing it loads is read. `do_common_optimization`
/// (glsl_parser_extras.cpp:2291, from `opt_shader` at :2496) runs
/// `do_if_simplification` (:2598), which puts the side an `if` of a constant
/// condition takes in its place and drops the other
/// (opt_if_simplification.cpp:87-98): `if (0 != 0) { c += a; }` reads no
/// `a`. The condition is constant when [`const_lane`] folds it; one it does
/// not fold keeps both sides, so a load is dropped only where Mesa drops it.
fn dead_sides<'s>(m: &ir_mod::Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], CompileError> {
    let dead = scratch
        .alloc_filled(m.instrs.len(), false)
        .map_err(|_| CompileError::OutOfMemory { which: Which::Scratch, left: scratch.left() })?;
    for node in m.nodes {
        if let ir_mod::Node::If { cond, then_, else_ } = *node {
            match const_lane(m, cond.val, cond.swizzle[0], 0) {
                Some(0) => mark_dead(m, then_, dead),
                Some(_) => mark_dead(m, else_, dead),
                None => {}
            }
        }
    }
    Ok(dead)
}

/// Marks every instruction of the nodes in `r`, and of the blocks nested in
/// them, in `dead`.
fn mark_dead(m: &ir_mod::Module<'_>, r: ir_mod::Range, dead: &mut [bool]) {
    for node in m.nodes_of(r) {
        match *node {
            ir_mod::Node::Instr(id) => {
                if let Some(d) = dead.get_mut(id.0 as usize) {
                    *d = true;
                }
            }
            ir_mod::Node::If { then_, else_, .. } => {
                mark_dead(m, then_, dead);
                mark_dead(m, else_, dead);
            }
            ir_mod::Node::Loop { body, .. } => mark_dead(m, body, dead),
            ir_mod::Node::Break | ir_mod::Node::Continue | ir_mod::Node::Return => {}
        }
    }
}

/// Lane `lane` of value `v` when the front end's constants alone make it,
/// the bits as the IR keeps them (a bool's true is all ones): GLSL's
/// `constant_expression_value` on the IR's form of the condition. A float
/// operation folds as `fold_float` (fold.rs) does (exactly, or not at all);
/// anything else that is not an integer or bool operation below, and any
/// load, is not constant (None). `depth` bounds the walk.
fn const_lane(m: &ir_mod::Module<'_>, v: ir_mod::ValueId, lane: u8, depth: u8) -> Option<u32> {
    use ir_mod::AluOp as A;
    let b = |c: bool| if c { u32::MAX } else { 0 };
    let lane = usize::from(lane & 3);
    match *m.instrs.get(v.0 as usize)? {
        ir_mod::Op::ConstF32(x) => Some(x[lane]),
        ir_mod::Op::ConstI32(x) => Some(x[lane] as u32),
        ir_mod::Op::ConstBool(x) => Some(b(x[lane])),
        ir_mod::Op::Alu(op, srcs) if depth < 32 => {
            let mut k = [0u32; 3];
            for (k, s) in k.iter_mut().zip(srcs).take(op.arity()) {
                *k = const_lane(m, s.val, s.swizzle[lane], depth + 1)?;
            }
            let (x, y, z) = (k[0], k[1], k[2]);
            let (i, j) = (x as i32, y as i32);
            Some(match op {
                A::Ieq => b(x == y),
                A::Ine => b(x != y),
                A::Ilt => b(i < j),
                A::Ile => b(i <= j),
                A::Iand => x & y,
                A::Ior => x | y,
                A::Ixor => x ^ y,
                A::Inot => !x,
                A::Bnot => b(x == 0),
                A::Iadd => i.wrapping_add(j) as u32,
                A::Imul => i.wrapping_mul(j) as u32,
                A::Ineg => i.wrapping_neg() as u32,
                A::Imin => i.min(j) as u32,
                A::Imax => i.max(j) as u32,
                A::B2i => u32::from(x != 0),
                A::I2b => b(x != 0),
                A::Bcsel => {
                    if x != 0 {
                        y
                    } else {
                        z
                    }
                }
                _ => super::fold::fold_float(op, x, y, z)?,
            })
        }
        _ => None,
    }
}

/// The record of a compiled stage: the front end's reflection, the code in
/// `usc` (as 32-bit words, little endian, the position program first) and
/// the [`MaliShader`] in `priv_`, all in keep.
fn record(
    stage: u32,
    l: &super::lower::Lowered<'_>,
    at_front_end: bool,
    sc: &StageCode<'_>,
    scratch: &Arena<'_>,
    keep: &'static Arena<'static>,
) -> Result<ShcShader, CompileError> {
    let oom_keep = |_| CompileError::OutOfMemory { which: Which::Keep, left: keep.left() };
    let m = &l.module;
    let mut sh = ShcShader::ZERO;
    let dwords = keep.alloc_filled(sc.code.len() * 2, 0u32).map_err(oom_keep)?;
    for (k, w) in sc.code.iter().enumerate() {
        dwords[2 * k] = *w as u32;
        dwords[2 * k + 1] = (*w >> 32) as u32;
    }
    sh.usc = dwords.as_ptr();
    sh.usc_dw = dwords.len() as u32;
    sh.meta_off = crate::shaderc::SHC_NO_META;
    sh.vs_psize_off = crate::shaderc::SHC_NO_PSIZE;
    sh.blend_consts_off = crate::shaderc::SHC_NO_BLEND_CONSTS;
    /* The varyings, by name, as the link pairs and checks them. A fragment
     * shader lists the ones it statically uses (a load anywhere in its IR,
     * taken or not: v3d_abi.rs has the rule and its source), not the ones
     * its code reads: the link checks the type of a varying read only under
     * `if (false)` (dEQP shaders.linkage.varying_type_mismatch_1). The
     * program's vertex shader is built for the reads of the code
     * (`fragment_reads`), never from this list. */
    let listed = |io: &&ir_mod::IoDecl<'_>| {
        io.kind == ir_mod::IoKind::Varying
            && (stage == SHC_STAGE_VERTEX
                || m.instrs.iter().any(
                    |op| matches!(op, ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Varying(l), .. } if *l == io.location),
                ))
    };
    let ios = if stage == SHC_STAGE_VERTEX { m.outputs } else { m.inputs };
    let mut n = 0usize;
    for io in ios.iter().filter(listed) {
        /* at most 16: a location of 16 or above is refused (VaryingLocation) */
        let dst = sh.varyings.get_mut(n).ok_or(refused(MaliError::Defect(Defect::IrIndex)))?;
        crate::util::set_name(&mut dst.name, io.name.as_bytes());
        dst.location = io.location;
        dst.components = io.components;
        dst.interp = io.interp;
        n += 1;
    }
    sh.num_varyings = n as u8;
    if stage == SHC_STAGE_VERTEX {
        /* The active attributes, as glGetActiveAttrib and glGetAttribLocation
         * report them: the ones the shader statically reads (a load anywhere
         * in its IR, taken or not: ES 2.0 2.10.4, the rule of the other back
         * ends, `ShcAttribBinding::active`), less the loads in the side of an
         * `if` whose condition is a constant expression and that side is not
         * the one taken (Mesa's compile drops it first, [`dead_sides`]), in
         * declaration order. Not the ones the code reads: the program's
         * vertex shader is built for its fragment shader's reads
         * (`vs_for_fragment`) and loads no attribute that feeds only a
         * varying the link removed (gl_test case 1: `v_color = a_color`
         * under a fragment shader that reads no varying). Such an attribute
         * has a row here and no record: the GL core stages it and the frame
         * builder, which goes by the records (`MaliShader::attributes`,
         * src/mali/backend.rs `vertex_attributes`), leaves it. A location
         * with a record always has its row (the back end's late fold keeps
         * a record whose load it removed).
         *
         * A matrix is one row at its base location, the GL core stages each
         * column at vi_reg + k (gl/draw.rs `vertex_inputs`): a column read
         * beyond column 0 finds its matrix by the column range
         * (docs/notes/mali-attribute-records.md).
         *
         * `vi_reg` is the front end's location, which the records name.
         * `location` is the GL location (the GL core's default index for
         * the attribute): in an ES 1.00 shader an attribute that is not
         * active takes none, so the active ones take the locations from 0
         * in declaration order, as the GL core's own layout does
         * (gl/program.rs `attrib_layout`). Mesa removes the attributes
         * nothing reads before it assigns any location
         * (gl_nir_linker.c:4103-4108, `remove_dead_varyings_pre_linking`,
         * :1183-1191, then `gl_assign_attribute_or_color_locations`). An ES
         * 3.00 shader keeps the front end's locations: there Mesa assigns
         * them to the attributes declared (the same lines, by the ES 3.2
         * aliasing rule), and a `layout(location)` is the front end's
         * location already (dEQP-GLES2 attribute_location.bind_aliasing.
         * max_inactive_*: 32 declared, 16 active, #11307). A shader
         * compiled with the link's locations ([`compile_vs_mapped_blocks`])
         * keeps them too: they are the GL locations.
         *
         * Two attributes the link bound to one location (ES 1.00 allows it
         * when no path reads both) have one row: the first, which covers
         * the location's columns; a row whose columns earlier rows cover
         * all is left out. The GL core stages each location once from it,
         * the frame builder finds the location's record there, and the GL
         * core answers glGetActiveAttrib from the link's map then
         * (gl/program.rs `active_entries`). */
        let dead = dead_sides(m, scratch)?;
        let mut n = 0usize;
        let mut next = 0u8;
        /* one bit a location: a front-end location counts every declared
         * column, so 32 mat4 reach 127 */
        let mut covered = 0u128;
        for a in l.reflection.attribs.iter() {
            let width = glsl::columns(a.gl_type);
            let columns = a.location..a.location.saturating_add(width);
            let recorded = sc.attributes[..sc.nattr].iter().any(|(loc, _)| columns.contains(loc));
            if !statically_read(m, dead, a) && !recorded {
                continue;
            }
            let span = columns.clone().fold(0u128, |s, c| s | 1u128.checked_shl(u32::from(c)).unwrap_or(0));
            if span != 0 && span & !covered == 0 {
                continue;
            }
            covered |= span;
            let dst = sh.attribs.get_mut(n).ok_or(refused(MaliError::Defect(Defect::IrIndex)))?;
            crate::util::set_name(&mut dst.name, a.name.as_bytes());
            dst.location = if at_front_end { a.location } else { next };
            dst.components = a.components;
            dst.vi_reg = a.location;
            dst.format = 0;
            dst.gl_type = a.gl_type;
            next = next.saturating_add(width);
            n += 1;
        }
        sh.num_attribs = n as u8;
    } else {
        sh.num_outputs = 1;
    }
    let rows = super::reflect::uniform_rows(&l.reflection, scratch)
        .map_err(|_| CompileError::OutOfMemory { which: Which::Scratch, left: 0 })?;
    if !rows.is_empty() {
        let kept = keep.alloc_copy(rows).map_err(oom_keep)?;
        sh.uniforms = kept.as_ptr();
        sh.num_uniforms = u16::try_from(kept.len()).map_err(|_| refused(MaliError::TooManyUniforms))?;
    }
    sh.uniform_dwords = l.reflection.uniform_dwords;
    let fau = keep.alloc_copy(sc.fau.as_slice()).map_err(oom_keep)?;
    let attributes = keep.alloc_copy(&sc.attributes[..sc.nattr]).map_err(oom_keep)?;
    let varyings = keep.alloc_copy(&sc.varyings[..sc.nvar]).map_err(oom_keep)?;
    let moved = keep.alloc_copy(&sc.moved[..sc.nmoved]).map_err(oom_keep)?;
    let ubo = keep.alloc_copy(sc.ubo.as_slice()).map_err(oom_keep)?;
    let samplers = keep.alloc_copy(&sc.samplers[..sc.nsamplers]).map_err(oom_keep)?;
    let info = MaliShader { fau, attributes, varyings, moved, ubo, samplers, ..sc.info };
    let rec = keep.alloc_copy(core::slice::from_ref(&info)).map_err(oom_keep)?;
    /* tagged: a record that has not been through the cache (the cache keeps
     * this pointer beside its own record when it publishes the shader) */
    sh.priv_ = super::backend::codegen_priv(rec.as_ptr() as *const core::ffi::c_void);
    Ok(sh)
}

/// Does a vertex stage read a cube map as the 2D array of its six faces
/// (`cube_noseam`, docs/notes/mali-cube-noseam.md)? In a build that reports
/// ES 2.0 only, the board's dEQP-GLES2 library: there a LINEAR tap wraps
/// inside the face the direction selects (ES 2.0 3.7.5), which the Mali's
/// cube look-up does not do and its 2D-array look-up does. It is the build's
/// choice and no sampler-state variant: the draw's filters choose the view's
/// wrap modes instead (src/mali/backend.rs `cube_as_layers`). An ES 3
/// context's cubes are seamless, which the cube look-up is.
pub(super) fn vertex_cubes_as_layers() -> bool {
    #[cfg(test)]
    match tests::CUBE_LAYERS.load(core::sync::atomic::Ordering::Relaxed) {
        0 => {}
        v => return v == 1,
    }
    crate::REPORT_ES2
}

/// Whether vertex module `m` reads attribute `a` (any of its columns) in a
/// load outside the sides of an `if` that `dead` marks ([`dead_sides`]):
/// an active attribute of the program ([`record`]).
fn statically_read(m: &ir_mod::Module<'_>, dead: &[bool], a: &super::reflect::AttribRow<'_>) -> bool {
    let columns = a.location..a.location.saturating_add(glsl::columns(a.gl_type));
    m.instrs.iter().zip(dead.iter()).any(|(op, dead)| {
        !dead && matches!(op, ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Attrib(l), .. } if columns.contains(l))
    })
}

/// The front end (`codegen::lower_source`), then the c = 0.5 remap of a
/// sampler-state variant (`lodkey::remap_mag_switch`, `lod <= 0.5 ? -1.0 :
/// lod` on the explicit levels of the key's bindings): the ES 2.0
/// magnification switch the hardware, switching at 0, does not make
/// (docs/notes/mali-cube-textures.md, section (k)). The key is set by the
/// online back end around a variant's compile only (`online_sampler_variant`)
/// and asked for only in a build that reports ES 2.0 (`sensitivity_of`), so
/// every other compile is the front end's module unchanged.
fn lower_source<'a>(
    stage: u32,
    glsl: &[u8],
    zero: &[&str],
    scratch: &Arena<'a>,
) -> Result<super::lower::Lowered<'a>, CompileError> {
    let l = super::codegen::lower_source(stage, glsl, zero, scratch)?;
    super::lodkey::remap_mag_switch(scratch, l, crate::shaderc::compile_lod_key().mag_switch)
        .map_err(|e| CompileError::Rejected { line: e.line, tok: Token::new(e.tok), msg: e.msg })
}

/// One stage: the front end's verdict, then the Valhall pipeline.
///
/// A fragment shader (no varying-order key) refused for control flow is
/// compiled again with varying lanes read as undefs, what Mesa's link makes
/// of a varying the vertex shader declares and never writes
/// (nir_opt_varyings.c `remove_dead_varyings`, then `nir_opt_undef` folds
/// the select: deqp_varylink_unwritten's `if (u_false) gl_FragColor =
/// vec4(var); else gl_FragColor = vec4(1.0);` is the constant):
///
/// - with a zero list (the link's compile of the program's fragment
///   shader, `zero` the varyings its vertex shader never writes), those
///   varyings are the undefs. Only when the compile with them read as 0 is
///   refused, so every shader that compiled before keeps its code.
/// - alone (no zero list), every varying it declares is one. When that
///   compiles, the record answers glCompileShader and is marked
///   [`MaliShader::undef_inputs`]: Mesa compiles a fragment shader only for
///   its program, so the refusal waits for the link, which compiles the
///   program's fragment shader again or refuses ([`program_reads`]).
///
/// Every other refusal stands, as does this one when the undefs do not
/// lift it.
///
/// With `mali-shader-nir`, a shader object's compile (no zero list, no
/// variant key) the old path refuses is kept for the link when the shader
/// NIR path may own the stage ([`awaiting_record`]).
pub fn compile_linked_blocks<'s>(
    stage: u32,
    glsl: &[u8],
    blend_key: u32,
    zero: &[&str],
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    #[cfg(feature = "mali-shader-nir")]
    let mark = scratch.used();
    let r = compile_linked_blocks_old(stage, glsl, blend_key, zero, scratch, keep);
    #[cfg(feature = "mali-shader-nir")]
    if let Err(CompileError::BackEnd(super::codegen::BackEndError::Mali(e))) = r {
        if blend_key == 0 && zero.is_empty() {
            // SAFETY: nothing the refused compile made is referred to any
            // more: the refusal is a value.
            unsafe { scratch.reset_to(mark) };
            if snir::product::owns_alone(stage, glsl, scratch) {
                return awaiting_record(stage, glsl, e, scratch, keep);
            }
        }
    }
    r
}

/// The record of a stage alone that the old path refused with `e` and the
/// shader NIR path may own ([`MaliShader::awaits_program`]): no code, the
/// front end's reflection, so glCompileShader succeeds and the GL core
/// asks for the program at glLinkProgram, as Mesa compiles there.
#[cfg(feature = "mali-shader-nir")]
#[inline(never)]
fn awaiting_record<'s>(
    stage: u32,
    glsl: &[u8],
    e: MaliError,
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(stage, glsl, &[], scratch)?;
    let st = if stage == SHC_STAGE_VERTEX { super::sema::Stage::Vertex } else { super::sema::Stage::Fragment };
    let src = core::str::from_utf8(glsl).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let src = scratch.alloc_str(src).map_err(|_| refused(MaliError::OutOfScratch))?;
    let decls = super::reflect::interface(scratch, st, src).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let mut sc = snir::product::stage_code(stage, &[], fau::Layout::EMPTY);
    sc.info.awaits_program = Some(e);
    let sh = record(stage, &l, decls.es3(), &sc, scratch, keep)?;
    let blocks = (l.reflection.blocks, l.reflection.block_members, [l.reflection.uniforms, &[][..]]);
    Ok((sh, blocks))
}

/// One stage of program `src` compiled by the shader NIR path
/// (snir/product.rs), its record marked with `program`
/// ([`MaliShader::program`]): the vertex shader at the attribute
/// locations of `src.map` when the link decided them (as
/// [`compile_vs_mapped_blocks`]), or the fragment shader. `Err`: the path's
/// refusal, after which the old path compiles the program as before.
#[cfg(feature = "mali-shader-nir")]
pub fn compile_program_stage<'s>(
    stage: u32,
    src: snir::product::Sources<'_>,
    program: u64,
    scratch: &'s Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), snir::PassError> {
    let p = snir::product::compile_program(src, scratch)?;
    let mut sc = if stage == SHC_STAGE_VERTEX { p.vs } else { p.fs };
    sc.info.program = program;
    let glsl = if stage == SHC_STAGE_VERTEX { src.vs } else { src.fs };
    let front = |_| snir::PassError::Refused { pass: "the product's record", shape: "the front end refuses the stage" };
    let l = lower_source(stage, glsl, &[], scratch).map_err(front)?;
    let st = if stage == SHC_STAGE_VERTEX { super::sema::Stage::Vertex } else { super::sema::Stage::Fragment };
    let text = core::str::from_utf8(glsl).map_err(|_| snir::PassError::Mali(MaliError::Defect(Defect::IrIndex)))?;
    let text = scratch.alloc_str(text).map_err(|_| snir::PassError::Mali(MaliError::OutOfScratch))?;
    let decls = super::reflect::interface(scratch, st, text)
        .map_err(|_| snir::PassError::Mali(MaliError::Defect(Defect::IrIndex)))?;
    let (l, at_front_end) = match src.map.filter(|_| stage == SHC_STAGE_VERTEX) {
        None => (l, decls.es3()),
        Some(map) => {
            let module = scratch
                .alloc_copy(core::slice::from_ref(&l.module))
                .map_err(|_| snir::PassError::Mali(MaliError::OutOfScratch))?;
            let (m, rows) = super::powervr::abi::with_attrib_map(scratch, &module[0], l.reflection.attribs, map)
                .map_err(|_| snir::PassError::Refused { pass: "the product's record", shape: "the attribute map" })?;
            let reflection = super::reflect::Reflection { attribs: rows, ..l.reflection };
            (super::lower::Lowered { module: *m, reflection }, true)
        }
    };
    let rec = |_| snir::PassError::Refused { pass: "the product's record", shape: "the record does not fit" };
    let sh = record(stage, &l, at_front_end, &sc, scratch, keep).map_err(rec)?;
    let blocks = (l.reflection.blocks, l.reflection.block_members, [l.reflection.uniforms, &[][..]]);
    Ok((sh, blocks))
}

/// [`compile_linked_blocks`] as the old path alone makes it.
pub fn compile_linked_blocks_old<'s>(
    stage: u32,
    glsl: &[u8],
    blend_key: u32,
    zero: &[&str],
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(stage, glsl, zero, scratch)?;
    /* the only variant key the Mali takes: a fragment shader for its
     * vertex shader's varying order (link.rs `VaryingOrder`) */
    let order = match (blend_key, link::VaryingOrder::of_key(blend_key)) {
        (0, _) => None,
        (_, Some(o)) if stage == SHC_STAGE_FRAGMENT => Some(o),
        _ => return Err(refused(MaliError::BlendVariantNotLowered)),
    };
    let compiled = compile_lowered(stage, glsl, l, order, link::FsConsts::NONE, false, scratch, keep);
    match compiled {
        Err(e) if stage == SHC_STAGE_FRAGMENT && order.is_none() && e == refused(MaliError::ControlFlow) => {
            match fs_undef_inputs(glsl, zero, scratch) {
                Ok(Some((l, consts))) => {
                    compile_lowered(stage, glsl, l, None, consts, zero.is_empty(), scratch, keep).map_err(|_| e)
                }
                _ => Err(e),
            }
        }
        r => r,
    }
}

/// Fragment shader `glsl` lowered with no zero list, and its varying lanes
/// as undefs ([`link::VaryingConsts::push_undef`], at its own locations):
/// those of the varyings named in `zero`, or every varying it declares when
/// `zero` is empty ([`compile_linked_blocks`]). None when that is no lane,
/// or more than [`link::MAX_CONSTS`].
fn fs_undef_inputs<'s>(
    glsl: &[u8],
    zero: &[&str],
    scratch: &Arena<'s>,
) -> Result<Option<(super::lower::Lowered<'s>, link::FsConsts)>, CompileError> {
    let l = lower_source(SHC_STAGE_FRAGMENT, glsl, &[], scratch)?;
    let mut c = link::VaryingConsts::NONE;
    let undef =
        |io: &&ir_mod::IoDecl<'_>| io.kind == ir_mod::IoKind::Varying && (zero.is_empty() || zero.contains(&io.name));
    for io in l.module.inputs.iter().filter(undef) {
        for comp in 0..io.components {
            c.push_undef(io.location, comp);
        }
    }
    if c.full() || c.as_slice().is_empty() {
        return Ok(None);
    }
    Ok(Some((l, c.at_fragment(Some))))
}

/// [`compile_linked_blocks`] past the front end: `consts` are the vertex
/// shader's constant lanes a fragment shader takes ([`compile_fs_for_vs`]);
/// `undef_inputs` marks the record ([`MaliShader::undef_inputs`]).
#[allow(clippy::too_many_arguments)]
fn compile_lowered<'s>(
    stage: u32,
    glsl: &[u8],
    l: super::lower::Lowered<'s>,
    order: Option<link::VaryingOrder>,
    consts: link::FsConsts,
    undef_inputs: bool,
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    if stage == SHC_STAGE_VERTEX {
        if let Some(deferred) = deferred_vertex(&l, keep, scratch)? {
            let blocks = (l.reflection.blocks, l.reflection.block_members, [l.reflection.uniforms, &[][..]]);
            return Ok((deferred, blocks));
        }
    }
    let st = if stage == SHC_STAGE_VERTEX { super::sema::Stage::Vertex } else { super::sema::Stage::Fragment };
    let src = core::str::from_utf8(glsl).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let src = scratch.alloc_str(src).map_err(|_| refused(MaliError::OutOfScratch))?;
    let decls = super::reflect::interface(scratch, st, src).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let fs = if stage == SHC_STAGE_FRAGMENT {
        FsPrecision { consts, ..FsPrecision::of(&l.module, src, scratch).map_err(refused)? }
    } else {
        FsPrecision::default()
    };
    let sc = match compile_module_on(&l.module, decls.uniforms, fs, None, &[], order, scratch) {
        Err(_) if fs.implicit_highp => {
            let fs = FsPrecision { consts, ..FsPrecision::of_explicit(&l.module, src, scratch).map_err(refused)? };
            compile_module_on(&l.module, decls.uniforms, fs, None, &[], order, scratch)
        }
        /* a vertex shader refused for an `if` that only a varying's store
         * keeps (cfdead.rs): Mesa compiles a vertex shader for its program
         * alone, where the link has removed the varyings the fragment
         * shader does not read, so the refusal waits for the link. The
         * record answers glCompileShader as the program of a fragment
         * shader that reads none (deqp_cfdead_vs_unread_nested); the link
         * builds the program's vertex shader for its fragment shader's
         * reads, and refuses there when a read keeps the `if` */
        Err(MaliError::ControlFlow) if stage == SHC_STAGE_VERTEX => {
            compile_module_on(&l.module, decls.uniforms, fs, Some(&[]), &[], order, scratch)
                .map_err(|_| MaliError::ControlFlow)
        }
        r => r,
    }
    .map_err(refused)?;
    let sc = StageCode { info: MaliShader { undef_inputs, ..sc.info }, ..sc };
    let sh = record(stage, &l, decls.es3(), &sc, scratch, keep)?;
    let blocks = (l.reflection.blocks, l.reflection.block_members, [l.reflection.uniforms, &[][..]]);
    Ok((sh, blocks))
}

/// A vertex shader whose active attributes take more locations than there
/// are attribute records ([`MAX_ATTRIBUTES`]; a matrix takes one a column):
/// its record with no code, and every declared attribute
/// (`layout_at_link`, `codegen::deferred_record`). None for any other.
///
/// Such a shader links only when glBindAttribLocation puts two of them on
/// one location (ES 1.00 allows it when no path reads both, ES 2.0 section
/// 2.10.4), so its code waits for the link's locations, and glLinkProgram
/// compiles it again with them ([`compile_vs_mapped_blocks`]). Mesa
/// compiles it there too: the state tracker builds the vertex program at
/// link, after the locations are assigned
/// (`M:compiler/glsl/gl_nir_linker.c:4108`), so two names on one location
/// are one input (`M:mesa/state_tracker/st_program.c:397, 423-424`). Built
/// with the attributes' own locations instead, the 17th read location's
/// record does not fit LD_ATTR_IMM's 4-bit index, and the packer failed as
/// `Defect(Encode)` (dEQP-GLES2 attribute_location.bind_aliasing.
/// max_cond_*: 32 declared and read, 16 locations, #11388).
///
/// Active is [`record`]'s rule ([`statically_read`]): an attribute read
/// only in a side of an `if` its constant condition does not take is not,
/// so max_inactive_* (32 declared, 16 active) keeps its code here.
fn deferred_vertex(
    l: &super::lower::Lowered<'_>,
    keep: &'static Arena<'static>,
    scratch: &Arena<'_>,
) -> Result<Option<ShcShader>, CompileError> {
    if !waits_for_link(l, scratch)? {
        return Ok(None);
    }
    let dead = dead_sides(&l.module, scratch)?;
    let active = |a: &super::reflect::AttribRow<'_>| statically_read(&l.module, dead, a);
    let attrib = |e| CompileError::BackEnd(super::codegen::BackEndError::Attrib(e));
    super::codegen::deferred_record(l.reflection.attribs, active, keep, attrib).map(Some)
}

/// Whether vertex shader `l`'s active attributes ([`statically_read`])
/// take more locations than there are attribute records
/// ([`deferred_vertex`]).
fn waits_for_link(l: &super::lower::Lowered<'_>, scratch: &Arena<'_>) -> Result<bool, CompileError> {
    let dead = dead_sides(&l.module, scratch)?;
    let locations: usize = l
        .reflection
        .attribs
        .iter()
        .filter(|a| statically_read(&l.module, dead, a))
        .map(|a| usize::from(glsl::columns(a.gl_type)))
        .sum();
    Ok(locations > MAX_ATTRIBUTES)
}

/// The varying lanes vertex shader `glsl` stores as constants, which Mesa's
/// link propagates into the program's fragment shader (nir_opt_varyings,
/// [`link::VaryingConsts`]), at the vertex shader's own varying locations:
/// what the shader object's own record leaves out
/// (codegen.rs `compile_vs_without_consts`). The program's fragment shader
/// takes them at its locations ([`fs_constants`]). The lanes of uniforms
/// alone ride along, marked flat (`VaryingConsts::flat`): the fragment
/// shader loads them `.src_flat32` (varyconst_117_uniidxf).
pub fn vs_constants(glsl: &[u8], scratch: &Arena<'_>) -> Result<link::VaryingConsts, CompileError> {
    let l = lower_source(SHC_STAGE_VERTEX, glsl, &[], scratch)?;
    lowered_vs_constants(&l, glsl, scratch)
}

/// [`vs_constants`] past the front end.
fn lowered_vs_constants<'s>(
    l: &super::lower::Lowered<'s>,
    glsl: &[u8],
    scratch: &Arena<'s>,
) -> Result<link::VaryingConsts, CompileError> {
    /* the fp16 uniforms as the program's build takes them
     * ([`compile_vs_for_reads`]); a source the interface does not read
     * has none */
    let decls = core::str::from_utf8(glsl)
        .ok()
        .and_then(|src| scratch.alloc_str(src).ok())
        .and_then(|src| super::reflect::interface(scratch, super::sema::Stage::Vertex, src).ok());
    let fp16 = |name: &str| {
        decls.as_ref().is_some_and(|d| {
            d.uniforms.iter().any(|u| {
                u.name == name && matches!(u.precision, super::ast::Precision::Medium | super::ast::Precision::Low)
            })
        })
    };
    /* built as for a fragment shader that reads nothing: no lane is stored,
     * so none is refused for what it holds */
    /* without the `if`s Mesa removes (cfdead.rs); every varying is kept,
     * the fragment shader's reads are not known here */
    let folded = cfdead::pass(&l.module, &|_| true, scratch).map_err(refused)?.map(|f| f.module(&l.module));
    let lm = folded.as_ref().unwrap_or(&l.module);
    let rw = glsl::passes(lm, false, &fp16, scratch).map_err(refused)?;
    let m = rw.map_or(*lm, |(instrs, shape)| shape.module(instrs, lm));
    /* and a struct's mediump matrix members, as `compile_stage` gives them
     * (nir.rs `member16`) */
    let fp16m = |name: &str| {
        fp16(name)
            || name.contains('.')
                && decls.as_ref().is_some_and(|d| {
                    matches!(
                        uniform_precision(d.uniforms, name).or_else(|| member_precision(d.uniforms, name)),
                        Some(super::ast::Precision::Medium | super::ast::Precision::Low)
                    )
                })
    };
    let vs = nir::build(&m, scratch, Some(&[]), &[], &fp16m).map_err(refused)?;
    if vs.consts.full() {
        return Err(refused(MaliError::VaryingNotFromAttribute));
    }
    Ok(vs.consts)
}

/// The varying `hit` picks among a stage's `ios`: its name and location.
/// The stages of a program are paired by name (each numbers its varyings in
/// its own declaration order).
fn varying_decl<'a>(ios: &[ir_mod::IoDecl<'a>], hit: impl Fn(&ir_mod::IoDecl<'a>) -> bool) -> Option<(&'a str, u8)> {
    ios.iter().find(|io| io.kind == ir_mod::IoKind::Varying && hit(io)).map(|io| (io.name, io.location))
}

/// The lanes of vertex shader `vs_glsl` that Mesa's link folds into
/// fragment shader `fs_glsl` ([`vs_constants`]), at the fragment shader's
/// varying locations, each varying paired by name
/// ([`link::VaryingConsts::at_fragment`]): the first step of the link that
/// builds both stages for the program. Then [`compile_fs_for_vs`] with them,
/// then [`compile_vs_for_reads`] with that fragment shader's reads, which no
/// longer hold the constant lanes (case114_f.expect.json).
///
/// None when the vertex shader stores no such lane: the link has nothing to
/// fold. `Some` of no lane when it stores some and the fragment shader
/// declares none of their varyings: the link removes those varyings, so
/// the program's vertex shader is built for the fragment shader's reads as
/// well (varyconst_names_undeclared).
pub fn fs_constants(
    vs_glsl: &[u8],
    fs_glsl: &[u8],
    scratch: &Arena<'_>,
) -> Result<Option<link::FsConsts>, CompileError> {
    let v = lower_source(SHC_STAGE_VERTEX, vs_glsl, &[], scratch)?;
    let consts = lowered_vs_constants(&v, vs_glsl, scratch)?;
    if consts.as_slice().is_empty() {
        return Ok(None);
    }
    let f = lower_source(SHC_STAGE_FRAGMENT, fs_glsl, &[], scratch)?;
    Ok(Some(consts.at_fragment(|loc| {
        let (name, _) = varying_decl(v.module.outputs, |io| io.location == loc)?;
        varying_decl(f.module.inputs, |io| io.name == name).map(|(_, l)| l)
    })))
}

/// A fragment shader for a program whose vertex shader stores `consts`
/// ([`fs_constants`]): each read of one of those lanes is the constant, as
/// after Mesa's link, and the varyings it reads are laid out without them
/// (the record's reads, compacted, are what [`compile_vs_for_reads`]
/// builds the program's vertex shader for).
pub fn compile_fs_for_vs<'s>(
    glsl: &[u8],
    consts: link::FsConsts,
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(SHC_STAGE_FRAGMENT, glsl, &[], scratch)?;
    compile_lowered(SHC_STAGE_FRAGMENT, glsl, l, None, consts, false, scratch, keep)
}

/// A vertex shader for a program whose fragment shader reads `reads` (its
/// record's generic varyings: location and component mask): only those
/// components are stored, compacted as Mesa's link does
/// ([`compile_module_for`]); `moved` are the fragment shader's moved
/// expressions as [`ProgramReads::moved`] carries them (motion.rs
/// `encode`), computed here and stored in their lanes.
pub fn compile_vs_for_reads<'s>(
    glsl: &[u8],
    reads: &[(u8, u8)],
    moved: &[u8],
    scratch: &Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(SHC_STAGE_VERTEX, glsl, &[], scratch)?;
    /* its glCompileShader record waits for the link's locations, and the
     * GL core compiles it again with them (`compile_vs_mapped_blocks`):
     * without them there is no program to build */
    if waits_for_link(&l, scratch)? {
        return Err(refused(MaliError::AttribLocationsAtLink));
    }
    let src = core::str::from_utf8(glsl).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let src = scratch.alloc_str(src).map_err(|_| refused(MaliError::OutOfScratch))?;
    let decls = super::reflect::interface(scratch, super::sema::Stage::Vertex, src)
        .map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let mut mv = [motion::Moved::NONE; motion::MAX_MOVED];
    let n = motion::decode(moved, &mut mv).map_err(refused)?;
    let sc = compile_module_for(&l.module, decls.uniforms, Some(reads), &mv[..n], scratch).map_err(refused)?;
    let sh = record(SHC_STAGE_VERTEX, &l, decls.es3(), &sc, scratch, keep)?;
    let blocks = (l.reflection.blocks, l.reflection.block_members, [l.reflection.uniforms, &[][..]]);
    Ok((sh, blocks))
}

/// What a program's vertex shader is built for ([`compile_vs_for_reads`]):
/// the fragment shader's reads (location, component mask) and its moved
/// expressions as bytes (motion.rs `encode`: the record key's form).
#[derive(Clone, Copy, Debug)]
pub struct ProgramReads {
    pub reads: [(u8, u8); select::MAX_VARYINGS],
    pub n: usize,
    pub moved: [u8; motion::MAX_BYTES],
    pub nmoved: usize,
}

impl ProgramReads {
    pub fn reads(&self) -> &[(u8, u8)] {
        &self.reads[..self.n]
    }

    pub fn moved(&self) -> &[u8] {
        &self.moved[..self.nmoved]
    }
}

/// The generic varyings a fragment shader's record reads and its moved
/// expressions, as [`compile_vs_for_reads`] takes them.
pub fn fragment_reads(r: &MaliShader<'_>) -> Result<ProgramReads, MaliError> {
    let mut out =
        ProgramReads { reads: [(0, 0); select::MAX_VARYINGS], n: 0, moved: [0; motion::MAX_BYTES], nmoved: 0 };
    for v in r.varyings.iter().filter(|v| v.section == Section::Generic) {
        let Some(loc) = v.varying else { continue };
        /* a varying in more than one run ([`nir::runs`]): one read of
         * every lane */
        if let Some(o) = out.reads[..out.n].iter_mut().find(|o| o.0 == loc) {
            o.1 |= v.mask;
        } else if let Some(o) = out.reads.get_mut(out.n) {
            *o = (loc, v.mask);
            out.n += 1;
        }
    }
    out.nmoved = motion::encode(r.moved, &mut out.moved)?;
    Ok(out)
}

/// The reads a program's vertex shader is built for when its fragment
/// shader `r` (of source `fs_glsl`) reads no vertex constant: the record's
/// reads ([`fragment_reads`]), and every other varying the fragment shader
/// still loads at link, whole.
///
/// Mesa's link removes an output the fragment shader does not load at that
/// point (nir_opt_varyings.c `remove_dead_varyings`), after the pre-link
/// optimisations (`gl_nir_opts`): dead code is gone (`nir_opt_dce`) and a
/// product with a constant zero is folded (nir_opt_algebraic.py:277-278),
/// but only where the constant operand is one zero in every lane. The
/// record's reads are those of the finished program, where the back end may
/// have folded a live load away (dEQP scalar_conversion.fragment_69:
/// `vec4(e, a, c, 0) * vec4(d, c, b, a)` is no product with a constant at
/// link, so the lane `e * 0.0` reads `e` there and Mesa's vertex shader
/// stores it; the back end folds the lane later). So a varying a live value
/// of the front end's IR loads ([`live_varying_loads`]) keeps its store; one
/// only dead code loads, or none, is removed.
///
/// A record compiled with its varyings as undefs ([`MaliShader::undef_inputs`])
/// is refused ([`MaliError::ControlFlowAtLink`]): it is asked for only when
/// the vertex shader stores no lane the link folds into it, so it writes a
/// varying the record took for an undef, and the fragment shader's own
/// refusal stands.
pub fn program_reads(r: &MaliShader<'_>, fs_glsl: &[u8], scratch: &Arena<'_>) -> Result<ProgramReads, CompileError> {
    if r.undef_inputs {
        return Err(refused(MaliError::ControlFlowAtLink));
    }
    let mut out = fragment_reads(r).map_err(refused)?;
    let f = lower_source(SHC_STAGE_FRAGMENT, fs_glsl, &[], scratch)?;
    let live = live_varying_loads(&f.module, scratch)?;
    for (loc, &mask) in live.iter().enumerate().filter(|(_, m)| **m != 0) {
        let loc = loc as u8;
        /* a varying the record reads keeps the record's lanes (Mesa
         * compacts what the fragment shader reads of it) */
        if out.reads().iter().any(|&(l, _)| l == loc) {
            continue;
        }
        /* a varying only an expression the link moved into the vertex
         * shader reads, which the record no longer loads: Mesa's
         * `try_move_postdominator` removes its store with the dead load
         * (nir_opt_varyings.c:4440-4494; deqp_mixprec3_hp2_sum's `v_in1`,
         * whose `.x` the moved `in0 + in1` took: the vertex shader stores
         * the sum alone). A load with another live use keeps its store
         * there, the dead use an undef: one the back end folds later
         * (route_folded_read's product with a constant of a zero lane)
         * keeps it here too, so a lane the front end's live IR reads more
         * often than the moved expressions do keeps the varying */
        let moved_lane = |c: u8| {
            let lane =
                |n: &motion::Node| matches!(*n, motion::Node::Lane { location, comp } if location == loc && comp == c);
            r.moved.iter().map(|m| m.nodes().iter().filter(|n| lane(n)).count()).sum::<usize>()
        };
        if (0..4u8).any(|c| moved_lane(c) != 0) {
            let reads = live_lane_reads(&f.module, loc, scratch)?;
            if (0..4u8).all(|c| usize::from(reads[c as usize]) <= moved_lane(c)) {
                continue;
            }
        }
        let slot = out.reads.get_mut(out.n).ok_or(refused(MaliError::VaryingLocation))?;
        *slot = (loc, mask);
        out.n += 1;
    }
    Ok(out)
}

/// The lanes of each varying location that a live value of module `m`
/// loads: a value is live when an output store, an `if` condition (a
/// discard's among them) or another live value reads it, or a local that a
/// live value loads stores it. A product Mesa folds to zero before its link
/// reads neither operand ([`zero_product`], and not an exact one,
/// [`exact_values`]). The liveness is flow-insensitive but for a colour
/// store of `main`'s own statements that a later one replaces
/// ([`nir_fs::live_values`]), and a store of the colour's own local that a
/// later one replaces on every path, across `if`s
/// ([`replaced_across_ifs`]): any other local's store overwritten later, or an
/// `if` of a constant condition, keeps what it reads. So it keeps at least
/// what Mesa's pre-link DCE keeps; a local nothing live loads, and what
/// only it reads, is dead (femtovg's `scissor` in the stencil program).
fn live_varying_loads(m: &ir_mod::Module<'_>, scratch: &Arena<'_>) -> Result<[u8; select::MAX_VARYINGS], CompileError> {
    with_live_values(m, scratch, |m, live, _| {
        let mut out = [0u8; select::MAX_VARYINGS];
        for (op, _) in m.instrs.iter().zip(live.iter()).filter(|(_, l)| **l) {
            if let ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Varying(loc), comps } = *op {
                let d = out.get_mut(loc as usize).ok_or(refused(MaliError::VaryingLocation))?;
                *d |= ((1u16 << comps.min(4)) - 1) as u8;
            }
        }
        Ok(out)
    })
}

/// `body` on module `m` as [`live_varying_loads`] sees it (Mesa's dead
/// `if`s removed, cfdead.rs) with its live values ([`nir_fs::live_values`],
/// a zero product Mesa folds before its link reading nothing: `body`'s
/// third argument, by instruction index).
fn with_live_values<R>(
    m: &ir_mod::Module<'_>,
    scratch: &Arena<'_>,
    body: impl FnOnce(&ir_mod::Module<'_>, &[bool], &dyn Fn(usize) -> bool) -> Result<R, CompileError>,
) -> Result<R, CompileError> {
    let oom = |_| CompileError::OutOfMemory { which: Which::Scratch, left: 0 };
    /* an `if` Mesa removes reads nothing (cfdead.rs) */
    let cf = cfdead::pass(m, &|_| true, scratch).map_err(refused)?.map(|f| f.module(m));
    let m = cf.as_ref().unwrap_or(m);
    let exact = exact_values(m, scratch)?;
    let zero = |i: usize| exact.get(i) == Some(&false) && zero_product(m, ir_mod::ValueId(i as u32));
    /* a store of an output's own local that a later one replaces on every
     * path before a live load reads nothing ([`replaced_across_ifs`]), to a
     * fixed point: each round's liveness frees the loads only such a store
     * read */
    let none = || CompileError::OutOfMemory { which: Which::Scratch, left: 0 };
    let dead = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    for _ in 0..=m.instrs.len() {
        let live = nir_fs::live_values(m, scratch, false, |i| zero(i) || dead[i]).ok_or_else(none)?;
        if !replaced_across_ifs(m, live, dead) {
            break;
        }
    }
    let folded = |i: usize| zero(i) || dead[i];
    let live = nir_fs::live_values(m, scratch, false, folded).ok_or_else(none)?;
    body(m, live, &folded)
}

/// What follows a node list nested in `if`s: the rest of each enclosing
/// list, innermost first ([`replaced_across_ifs`]).
struct After<'a> {
    rest: &'a [ir_mod::Node],
    up: Option<&'a After<'a>>,
}

/// Marks in `dead` each store of an output's own local (the local an output
/// store loads whole: a `gl_FragColor` the shader reads back) in module
/// `m`'s `main`, in no loop, that on every path a later store of every lane
/// of that local replaces before a load of it that is `live`, and says
/// whether it marked one. Mesa's `nir_lower_vars_to_ssa` leaves such a
/// store's value no use but a phi nothing reads, and `nir_opt_dce` drops it
/// and what only it reads before the link, whatever the `if`s around it
/// (dEQP random.conditionals.fragment.2: `gl_FragColor = (..).tsqp; if (..)
/// { .. gl_FragColor = gl_FragColor.wzxy * j; } .. gl_FragColor = vec4(f,
/// e, d, c) * b + (a);`, Mesa's vertex shader stores `b` and `k` alone).
/// [`overwritten_stores`] and `nir_fs::replaced_stores` take a store and
/// its replacement in one list only. A replacing store in a nested `if` or
/// loop may not run and replaces nothing; a jump keeps every store.
fn replaced_across_ifs(m: &ir_mod::Module<'_>, live: &[bool], dead: &mut [bool]) -> bool {
    use ir_mod::{Node, Op};
    let own = |l: ir_mod::LocalId| {
        m.instrs.iter().any(|o| match *o {
            Op::StoreOutput { src, .. } => {
                matches!(m.def(src.val), Some(&Op::LoadLocal { local, index: None, .. }) if local == l)
            }
            _ => false,
        })
    };
    let whole = |l: ir_mod::LocalId, write_mask: u8| {
        m.locals.get(l.0 as usize).is_some_and(|d| {
            let all = (1u8 << d.ty.comps.min(4)) - 1;
            d.array_len == 1 && write_mask & all == all
        })
    };
    /* a live load of `l` or a jump anywhere in `nodes` */
    fn reads(m: &ir_mod::Module<'_>, nodes: &[Node], l: ir_mod::LocalId, live: &[bool]) -> bool {
        nodes.iter().any(|n| match *n {
            Node::Instr(id) => {
                matches!(m.instr(id), Some(&Op::LoadLocal { local, .. }) if local == l)
                    && live.get(id.0 as usize) == Some(&true)
            }
            Node::If { then_, else_, .. } => {
                reads(m, m.nodes_of(then_), l, live) || reads(m, m.nodes_of(else_), l, live)
            }
            Node::Loop { body, .. } => reads(m, m.nodes_of(body), l, live),
            Node::Break | Node::Continue | Node::Return => true,
        })
    }
    /* Some(true) when `rest` replaces `l` whole before a live load of it,
     * Some(false) when a live load or a jump comes first, None at its end */
    let replaced_in = |rest: &[Node], l: ir_mod::LocalId| {
        for n in rest {
            match *n {
                Node::Instr(id) => match m.instr(id) {
                    Some(&Op::LoadLocal { local, .. }) if local == l && live.get(id.0 as usize) == Some(&true) => {
                        return Some(false)
                    }
                    Some(&Op::StoreLocal { local, index: None, write_mask, .. })
                        if local == l && whole(l, write_mask) =>
                    {
                        return Some(true)
                    }
                    _ => {}
                },
                Node::If { .. } | Node::Loop { .. } if reads(m, core::slice::from_ref(n), l, live) => {
                    return Some(false)
                }
                Node::If { .. } | Node::Loop { .. } => {}
                Node::Break | Node::Continue | Node::Return => return Some(false),
            }
        }
        None
    };
    fn visit(
        m: &ir_mod::Module<'_>,
        nodes: &[Node],
        up: Option<&After<'_>>,
        own: &dyn Fn(ir_mod::LocalId) -> bool,
        replaced_in: &dyn Fn(&[Node], ir_mod::LocalId) -> Option<bool>,
        dead: &mut [bool],
        grew: &mut bool,
    ) {
        for (k, n) in nodes.iter().enumerate() {
            match *n {
                Node::Instr(id) => {
                    let Some(&Op::StoreLocal { local, index: None, .. }) = m.instr(id) else { continue };
                    if dead.get(id.0 as usize) != Some(&false) || !own(local) {
                        continue;
                    }
                    let mut verdict = replaced_in(&nodes[k + 1..], local);
                    let mut at = up;
                    while let (None, Some(a)) = (verdict, at) {
                        verdict = replaced_in(a.rest, local);
                        at = a.up;
                    }
                    if verdict == Some(true) {
                        dead[id.0 as usize] = true;
                        *grew = true;
                    }
                }
                Node::If { then_, else_, .. } => {
                    let after = After { rest: &nodes[k + 1..], up };
                    for r in [then_, else_] {
                        visit(m, m.nodes_of(r), Some(&after), own, replaced_in, dead, grew);
                    }
                }
                /* a store in a loop may be read in the next iteration */
                Node::Loop { .. } | Node::Break | Node::Continue | Node::Return => {}
            }
        }
    }
    let mut grew = false;
    visit(m, m.nodes_of(m.body), None, &own, &replaced_in, dead, &mut grew);
    grew
}

/// How often the live values of module `m` ([`with_live_values`]) read
/// each lane of varying `loc`, one count per lane (saturating): each live
/// source whose swizzle takes the lane from a load of `loc` once, and a
/// local such a store fills through the sources that read that local's
/// lanes instead of the store (`in1 = v_in1.x; ... in0 + in1` reads `.x`
/// once); a zero product Mesa folds before its link reads nothing. A source whose swizzle names the lane in a lane its value does
/// not have counts too: the count is never below the reads Mesa's load
/// keeps, so a varying is kept rather than dropped ([`program_reads`]).
fn live_lane_reads(m: &ir_mod::Module<'_>, loc: u8, scratch: &Arena<'_>) -> Result<[u8; 4], CompileError> {
    with_live_values(m, scratch, |m, live, folded| {
        let is_load = |v: ir_mod::ValueId| matches!(m.def(v), Some(ir_mod::Op::LoadInput { slot: ir_mod::IoSlot::Varying(l), .. }) if *l == loc);
        /* a folded zero product reads neither operand */
        let live_ops = || {
            m.instrs.iter().zip(live.iter()).enumerate().filter(|&(i, (_, l))| *l && !folded(i)).map(|(_, (op, _))| op)
        };
        /* each local's lanes that hold a lane of `loc`: lane `k` of the
         * local holds lane `local_lane[l][k]` */
        let mut local_lane = [[None::<u8>; 4]; 64];
        let mut other_locals = false;
        for op in live_ops() {
            if let ir_mod::Op::StoreLocal { local, index: None, src, write_mask } = *op {
                if is_load(src.val) {
                    match local_lane.get_mut(local.0 as usize) {
                        Some(lanes) => {
                            for (k, d) in lanes.iter_mut().enumerate().filter(|(k, _)| write_mask & 1 << k != 0) {
                                *d = Some(src.swizzle[k] & 3);
                            }
                        }
                        None => other_locals = true,
                    }
                }
            }
        }
        let mut out = [0u8; 4];
        let mut count = |c: u8| {
            if let Some(o) = out.get_mut(c as usize) {
                *o = o.saturating_add(1);
            }
        };
        for op in live_ops() {
            let filled = |local: ir_mod::LocalId| {
                local_lane.get(local.0 as usize).is_some_and(|l| l.iter().any(Option::is_some))
            };
            let store_to_lanes = matches!(*op, ir_mod::Op::StoreLocal { local, index: None, src, .. }
                if is_load(src.val) && filled(local));
            op.for_each_src(|s| {
                if is_load(s.val) {
                    if store_to_lanes {
                        return;
                    }
                    for c in 0..4u8 {
                        if s.swizzle.contains(&c) {
                            count(c);
                        }
                    }
                } else if let Some(ir_mod::Op::LoadLocal { local, index: None, .. }) = m.def(s.val) {
                    if let Some(lanes) = local_lane.get(local.0 as usize) {
                        for c in 0..4u8 {
                            if s.swizzle.iter().any(|&k| lanes[(k & 3) as usize] == Some(c)) {
                                count(c);
                            }
                        }
                    }
                }
            });
        }
        if other_locals {
            /* a local past the table: every lane kept */
            out = [u8::MAX; 4];
        }
        Ok(out)
    })
}

/// The stores of fragment module `m` that a later store overwrites whole
/// before anything reads them, one flag per instruction: Mesa's
/// `nir_lower_vars_to_ssa` and `nir_opt_dead_write_vars` leave them no use
/// before the link, so nothing they read is live and a varying only they
/// read is no varying. Two kinds: a store of an output that a later store
/// of it in `main`'s own node list replaces, no `if`, loop or jump between
/// them (deqp_varyload_tex110: four `gl_FragColor`
/// stores, the last a look-up of `f` alone, the vertex shader storing `f`
/// only; deqp_varyload_cond19's first `gl_FragColor` after an `if`, its
/// `l` and `k` no varyings), and a store of an output's own local (the local an output store
/// loads whole: a `gl_FragColor` the shader reads back) that a later one
/// replaces before any read (nir.rs `overwritten_stores`;
/// deqp_varyload_basic33: `gl_FragColor = ... * vec4(i, h, g, f) * ...;
/// gl_FragColor = vec4(-3.25 * a, ...)`, `a` and `b` its only varyings).
/// Other locals keep every store (the walk reads a local's stores in
/// order: deqp_mixprec3_hp_dot, _hp_vec3_fn).
pub(super) fn overwritten_stores<'s>(m: &ir_mod::Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], MaliError> {
    let out = scratch.alloc_filled(m.instrs.len(), false).map_err(|_| MaliError::OutOfScratch)?;
    /* a store of the body's own list replaced later in that list, no `if`,
     * loop or jump between them */
    let top = m.nodes_of(m.body);
    for (j, n) in top.iter().enumerate() {
        let ir_mod::Node::Instr(id) = *n else { continue };
        let Some(&ir_mod::Op::StoreOutput { slot, .. }) = m.instr(id) else { continue };
        let later = top[j + 1..].iter().map_while(|n| match *n {
            ir_mod::Node::Instr(x) => Some(x),
            _ => None,
        });
        if let Some(o) = out.get_mut(id.0 as usize) {
            *o = later
                .into_iter()
                .any(|x| matches!(m.instr(x), Some(&ir_mod::Op::StoreOutput { slot: s, .. }) if s == slot));
        }
    }
    /* the outputs' own locals */
    let own = |l: ir_mod::LocalId| {
        m.instrs.iter().any(|o| match *o {
            ir_mod::Op::StoreOutput { src, .. } => {
                matches!(m.instrs.get(src.val.0 as usize), Some(&ir_mod::Op::LoadLocal { local, index: None, .. }) if local == l)
            }
            _ => false,
        })
    };
    let locals = scratch.alloc_filled(m.instrs.len(), false).map_err(|_| MaliError::OutOfScratch)?;
    nir::overwritten_stores(m, m.nodes_of(m.body), scratch, locals)?;
    for (i, op) in m.instrs.iter().enumerate() {
        if let ir_mod::Op::StoreLocal { local, .. } = *op {
            out[i] |= locals[i] && own(local);
        }
    }
    Ok(out)
}

/// Whether Mesa 26.2.1 holds the output `d` invariant: the shader names
/// it, or it is a declared variable under `#pragma STDGL invariant(all)`.
/// Mesa gives the pragma to a variable where it applies the declaration's
/// qualifiers (ast_to_hir.cpp:4415-4418, `apply_type_qualifier_to_variable`),
/// and a built-in is made without one (builtin_variables.cpp reads no
/// `all_invariant`): under the pragma alone `gl_Position`, `gl_PointSize`,
/// `gl_FragColor` and `gl_FragData` stay as they are. A built-in is known
/// by its name, whose `gl_` no declared variable may have (section 3.7).
pub(crate) fn mesa_invariant(d: &ir_mod::IoDecl<'_>) -> bool {
    match d.invariant {
        ir_mod::Invariance::No => false,
        ir_mod::Invariance::Declared => true,
        ir_mod::Invariance::Pragma => !d.name.starts_with("gl_"),
    }
}

/// The values of module `m` Mesa computes exactly: those an invariant
/// output's store is computed from, through values and locals. An
/// assignment to an invariant variable is exact and keeps NaN
/// (glsl_to_nir.cpp:1899-1902), and every variable such an assignment
/// reads becomes invariant itself (propagate_invariance.cpp), so the
/// assignments to it are exact too. An `if` condition is no part of an
/// assignment and makes nothing exact.
fn exact_values<'s>(m: &ir_mod::Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], CompileError> {
    let oom = |_| CompileError::OutOfMemory { which: Which::Scratch, left: 0 };
    let exact = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    let exact_local = scratch.alloc_filled(m.locals.len(), false).map_err(oom)?;
    for (e, op) in exact.iter_mut().zip(m.instrs) {
        *e = matches!(*op, ir_mod::Op::StoreOutput { slot, .. }
            if m.outputs.iter().any(|d| d.slot() == slot && mesa_invariant(d)));
    }
    mark_reads(m, exact, exact_local, |_| false);
    Ok(exact)
}

/// Marks, to a fixed point, what the marked values of module `m` are
/// computed from: the sources of a marked value, and the stores to a local
/// (`local`) that a marked value loads. A marked value that `folded` is
/// true of reads none of its sources.
pub(super) fn mark_reads(
    m: &ir_mod::Module<'_>,
    marked: &mut [bool],
    local: &mut [bool],
    folded: impl Fn(usize) -> bool,
) {
    /* each round walks every instruction once */
    loop {
        let mut grew = false;
        for (i, op) in m.instrs.iter().enumerate() {
            if let ir_mod::Op::StoreLocal { local: l, .. } = *op {
                if marked.get(i) == Some(&false) && local.get(l.0 as usize) == Some(&true) {
                    marked[i] = true;
                    grew = true;
                }
            }
            if marked.get(i) != Some(&true) {
                continue;
            }
            if let ir_mod::Op::LoadLocal { local: l, .. } = *op {
                if let Some(l) = local.get_mut(l.0 as usize).filter(|l| !**l) {
                    *l = true;
                    grew = true;
                }
            }
            if folded(i) {
                continue;
            }
            op.for_each_src(|s| {
                if let Some(d) = marked.get_mut(s.val.0 as usize).filter(|d| !**d) {
                    *d = true;
                    grew = true;
                }
            });
        }
        if !grew {
            break;
        }
    }
}

/// Value `v` of fragment module `m` is a product Mesa folds to zero before
/// its link when it is not exact, so it reads neither operand there: a
/// float product with a constant operand that is `+0.0` in every lane or
/// `-0.0` in every lane (nir_opt_algebraic.py:277-278, `fmul(nsz,nnan)`
/// with `0.0` and with `-0.0`; uniarray_c's `c.y * 0.0`,
/// negmul_mediump_zero's `a2 * -0.0`). A constant of both signs matches
/// neither rule: the product reads its other operand at link, and the back
/// end folds its lanes later (route_zero_mixed_pairs). An exact product
/// keeps NaN, which `nnan` excludes (route_zero_invariant).
fn zero_product(m: &ir_mod::Module<'_>, v: ir_mod::ValueId) -> bool {
    let Some(&ir_mod::Op::Alu(ir_mod::AluOp::Fmul, [a, b, ..])) = m.instrs.get(v.0 as usize) else {
        return false;
    };
    let comps = m.comps_of(v).min(4) as usize;
    zero_sign(m, a, comps).is_some() || zero_sign(m, b, comps).is_some()
}

/// The sign bit of the constant zero that every one of the first `comps`
/// lanes `s` reads in module `m`, `None` when a lane is no constant zero or
/// two lanes differ in sign: a constant, or its negation (`-0.0` is the
/// front end's `fneg(0.0)`).
fn zero_sign(m: &ir_mod::Module<'_>, s: ir_mod::Src, comps: usize) -> Option<bool> {
    match m.instrs.get(s.val.0 as usize) {
        Some(ir_mod::Op::ConstF32(c)) => {
            let lane = |k: &u8| c.get(usize::from(*k)).copied();
            let first = s.swizzle.first().and_then(lane).filter(|b| b & 0x7fff_ffff == 0)?;
            s.swizzle.get(..comps)?.iter().all(|k| lane(k) == Some(first)).then_some(first != 0)
        }
        Some(&ir_mod::Op::Alu(ir_mod::AluOp::Fneg, [n, ..])) => {
            let swizzle = s.swizzle.map(|k| n.swizzle.get(usize::from(k)).copied().unwrap_or(k));
            zero_sign(m, ir_mod::Src { val: n.val, swizzle }, comps).map(|neg| !neg)
        }
        _ => None,
    }
}

/// `pr`, a fragment record's reads and moved expressions at fragment shader
/// `fs_glsl`'s varying locations, at vertex shader `vs_glsl`'s, each
/// varying paired by name as Mesa's link pairs them: the locations are each
/// stage's declaration order, so a pair that declares its varyings in
/// another order numbers them otherwise (case 19's tex pair: `Tint` is
/// fragment location 0 and vertex location 1, docs/notes/
/// mali-partial-varyings.md). The fragment shader's own inputs name the
/// locations (a moved expression may read one its record does not list).
/// None when a varying read is no vertex output of its name: the link
/// refuses the pair (not written by the vertex shader), there is no vertex
/// shader to build for it.
pub fn reads_at_vertex_locations(
    pr: &ProgramReads,
    fs_glsl: &[u8],
    vs_glsl: &[u8],
    scratch: &Arena<'_>,
) -> Result<Option<ProgramReads>, CompileError> {
    let f = lower_source(SHC_STAGE_FRAGMENT, fs_glsl, &[], scratch)?;
    let v = lower_source(SHC_STAGE_VERTEX, vs_glsl, &[], scratch)?;
    let at_vertex = |loc: u8| {
        let (name, _) = varying_decl(f.module.inputs, |io| io.location == loc)?;
        varying_decl(v.module.outputs, |io| io.name == name).map(|(_, l)| l)
    };
    let mut out = *pr;
    for r in &mut out.reads[..out.n] {
        let Some(loc) = at_vertex(r.0) else { return Ok(None) };
        r.0 = loc;
    }
    let mut mv = [motion::Moved::NONE; motion::MAX_MOVED];
    let n = motion::decode(pr.moved(), &mut mv).map_err(refused)?;
    for m in &mut mv[..n] {
        let Some(loc) = at_vertex(m.location) else { return Ok(None) };
        m.location = loc;
        for node in &mut m.nodes[..m.n as usize] {
            if let motion::Node::Lane { location, .. } = node {
                let Some(loc) = at_vertex(*location) else { return Ok(None) };
                *location = loc;
            }
        }
    }
    out.nmoved = motion::encode(&mv[..n], &mut out.moved).map_err(refused)?;
    Ok(Some(out))
}

/// The varying locations of the fragment shader `m` that are a matrix's
/// columns, one bit each ([`nir_fs::convert_inputs16`]).
fn matrix_inputs(m: &ir_mod::Module<'_>) -> u32 {
    m.inputs
        .iter()
        .filter(|d| d.kind == ir_mod::IoKind::Varying && glsl::columns(d.gl_type) > 1)
        .flat_map(|d| (0..glsl::columns(d.gl_type)).map(move |c| u32::from(d.location) + u32::from(c)))
        .fold(0, |b, l| b | 1u32.checked_shl(l).unwrap_or(0))
}

/// A vertex shader at the attribute locations the link chose (`map`,
/// gl/program.rs `attrib_layout`), for a program whose fragment shader
/// reads `reads` (location and component mask) with the moved expressions
/// `moved` ([`compile_vs_for_reads`]), or storing every output it writes
/// when `reads` is None (and `moved` empty).
///
/// Each attribute's loads, declaration and reflection row move to the map's
/// location (`powervr::abi::with_attrib_map`, the GC7000's and the V3D's
/// step): two names bound to one location (Mesa allows the alias for a
/// vertex input, `M:compiler/glsl/gl_nir_link_varyings.c:1224-1275`) load
/// one location, so they read one attribute record, numbered among the
/// read locations as any other ([`nir::Nir::attribute_record`]). That is Mesa's input: the state
/// tracker compiles the vertex program at link with the assigned
/// locations, a variable's location is its attribute's
/// (`M:compiler/glsl/gl_nir_linker.c:4108`), the inputs are numbered over
/// `inputs_read` (`M:mesa/state_tracker/st_program.c:397, 423-424`), and
/// one LD_ATTR_IMM a location serves both names (dEQP-GLES2
/// attribute_location.bind_aliasing.cond_*: `a_0` and `a_1` at location 1
/// are one `index:0x0` load, tools/mali/testdata/deqp_misc3_bind_*). The
/// record's rows are at the map's locations, one a location ([`record`]).
pub fn compile_vs_mapped_blocks<'s>(
    glsl: &[u8],
    map: &crate::shaderc::ShcAttribMap,
    reads: Option<&[(u8, u8)]>,
    moved: &[u8],
    scratch: &'s Arena<'s>,
    keep: &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), CompileError> {
    let l = lower_source(SHC_STAGE_VERTEX, glsl, &[], scratch)?;
    let module = scratch.alloc_copy(core::slice::from_ref(&l.module)).map_err(|_| refused(MaliError::OutOfScratch))?;
    let (m, rows) = super::powervr::abi::with_attrib_map(scratch, &module[0], l.reflection.attribs, map)
        .map_err(|e| CompileError::BackEnd(super::codegen::BackEndError::Attrib(e)))?;
    let l =
        super::lower::Lowered { module: *m, reflection: super::reflect::Reflection { attribs: rows, ..l.reflection } };
    let src = core::str::from_utf8(glsl).map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let src = scratch.alloc_str(src).map_err(|_| refused(MaliError::OutOfScratch))?;
    let decls = super::reflect::interface(scratch, super::sema::Stage::Vertex, src)
        .map_err(|_| refused(MaliError::Defect(Defect::IrIndex)))?;
    let mut mv = [motion::Moved::NONE; motion::MAX_MOVED];
    let n = motion::decode(moved, &mut mv).map_err(refused)?;
    let sc = compile_module_for(&l.module, decls.uniforms, reads, &mv[..n], scratch).map_err(refused)?;
    let sh = record(SHC_STAGE_VERTEX, &l, true, &sc, scratch, keep)?;
    let blocks = (l.reflection.blocks, l.reflection.block_members, [l.reflection.uniforms, &[][..]]);
    Ok((sh, blocks))
}

/* the test modules last: clippy's items_after_test_module (a newer clippy
 * than the gate host's flagged them at the top of the file) */
#[cfg(test)]
mod fs_transc_tests;
#[cfg(test)]
mod mixprec_tests;
#[cfg(test)]
mod tests;
/// The expect.json reader the tests share (the triangle sample's test too),
/// and the tests' linked route.
#[cfg(test)]
pub(crate) mod tests_ref {
    pub fn region_words(json: &str, name: &str) -> Vec<u64> {
        super::tests::region(json, name).expect("the region").words
    }
    /// The one linked route of the tests (the back end's entry points in
    /// the GL core's order), for the back end's own tests.
    pub(crate) use super::tests::link_records;
}
