// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's code generator as the front end names it: the table of its
//! entry points, and the values that cross the table.
//!
//! The Valhall code generator (mali/) is a layer above the front end: it
//! reads the IR, the arena and the reflection, and the front end reaches it
//! only here. [`MaliCodegen`] is a table of function pointers, one entry
//! per call the front end makes (`codegen`'s compiles, `backend`'s link and
//! its questions about a record), and [`codegen`] is the build's table:
//! this crate declares the symbol and the code generator's crate
//! (`yakogl-shaderc-mali`) defines it, as `g_backend` is declared in
//! `yakogl-core` and defined where the GPU's table is. The entries are
//! pointers, not a generic parameter: a generic entry would be compiled
//! where it is instantiated, which is not here.
//!
//! What crosses the table is defined here, so that the front end's
//! signatures, record keys and refusals name it without naming the code
//! generator: why it refused ([`MaliError`], which a
//! `codegen::BackEndError` holds), the constant varying lanes of a link
//! ([`VaryingConsts`], [`FsConsts`]), what a program's vertex shader is
//! built for ([`ProgramReads`]) and the sources of a program
//! ([`Sources`]). The code generator re-exports each under the name it has
//! there (`mali::MaliError`, `mali::link::VaryingConsts`, ...).

use core::ffi::c_char;

use super::arena::Arena;
use super::codegen::{Blocks, CompileError};
#[cfg(any(feature = "host-test", mali_snir))]
use super::lower::Lowered;
use crate::shaderc::{ShcAttribMap, ShcShader};

/// The order the front end sums `m * v` in on the Mali
/// ([`super::ir::MatOrder`]): Mesa's GLSL path, the shim reference's. A
/// constant of the build and no entry of the table: the lowering reads it
/// in every compile.
pub const MAT_TIMES_VEC_ORDER: super::ir::MatOrder = super::ir::MatOrder::MesaGlsl;

/// The generic varyings a stage may have (the selector keeps 16 varying
/// locations, mali/nir.rs).
pub const MAX_VARYINGS: usize = 16;

/// The bytes of a program's moved expressions at most, as the code
/// generator encodes them (`mali::motion::MAX_BYTES`, which it holds equal
/// to this).
pub const MAX_MOVED_BYTES: usize = 300;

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
    /// `pack` was handed a code buffer shorter than the padded program
    /// (`pack::padded_words`), or a run's words were not where its arena
    /// put them (snir/product.rs `Codes`). A stage's code grows in the
    /// scratch arena to its programs' length (mod.rs `pack_into`): only
    /// the fixed buffers of the preload and blend programs are sized
    /// ahead.
    CodeBuffer,
    /// A program's last word packed as zero (`pack`: the `.end` word never
    /// is).
    ZeroLastWord,
    /// The scheduler's tables were short: a DAG node's children, a capped
    /// loop's values (`sched::Cap`) or the iterators' list.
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
    /// vertex shader that never writes them, `compile_linked_blocks`),
    /// linked with a vertex shader that writes one of them: raised at the
    /// link (`program_reads`), never by a compile.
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
    /// (`FsPrecision`): Mesa computes the highp ones in fp32 and the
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
    /// past the push's 512-word table (fau.rs `push_ubo`); the record keeps
    /// every row of a block the program loads (`MAX_UBO_ROWS`).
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
    /// than `nir_fs::MAX_LOOK_UPS`.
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
    /// its code waits for them (`deferred_vertex`).
    AttribLocationsAtLink,
    /// A variant (a sampler-state key, a varying order) of a stage the
    /// shader NIR path compiled for a program (snir/product.rs): the old
    /// path does not compile it again.
    ProgramVariant,
    /// A program's stage of the shader NIR path linked with a stage of the
    /// old path (`MaliShader::program`): their varying layouts are not
    /// each other's.
    ProgramMixed,
    /// A variant of a stage (a zero list, a blend key, a varying order) on
    /// an arch-7 Mali: the stage's record there is the front end's
    /// reflection, and the program is compiled at the link alone
    /// ([`arch7_gpu`]).
    Arch7Variant,
    /// A fragment colour of more vectorised operations and operands than
    /// nir_fs.rs keeps.
    FragmentTooLarge,
    /// A fragment colour operand in a place no reference draws
    /// (nir_fs.rs `ADMITTED`).
    FsOperandForm,
    FragOutput,
    /// An integer colour output no Mesa reference draws: a mediump or lowp
    /// one of more than one lane, or one beside an output of another type
    /// (`FsPrecision::of`).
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
    /// A program longer than its fixed instruction table (the preload and
    /// blend programs', `bir::MAX_INSTRS`; a compile's program grows in
    /// the scratch arena, bir.rs `Prog::new_in`), or a block longer than
    /// the pre-RA scheduler's `u16` indices reach (sched.rs
    /// `MAX_BLOCK_INSTRS`).
    InstrTableFull,
    /// A program defining more than `bir::MAX_NODES` SSA values (the
    /// range of its `u16` index; no table is sized by it).
    ValueTableFull,
    /// A shader of more blocks than `bir::MAX_BLOCKS` or more `if`s than
    /// `nir::MAX_IFS`.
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
    /// instruction the BIR does not have. The three its message names are
    /// lowered since plan #494 item mali-birlacks (`V2U8_TO_V2U16`,
    /// `LSHIFT_OR.v4i8`, `CSEL.v2u16`: mali/opt.rs `mkvec_v4i8`,
    /// `lower_isel`); what still raises it is `S32_TO_F32` of an
    /// `S16_TO_S32`, Mesa's `S16_TO_F32` (mali/opt.rs `small_int_to_f32`).
    /// The message keeps its text: the dEQP refusal families match it
    /// (tools/cts/*-gles2-families.txt, BIR_LACKS_OP).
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
    /// With `mali-shader-nir` only (mali/entry.rs): the shader NIR path's
    /// own refusal of a program, the pass and the shape it stopped at,
    /// reported first, and the message of the old path's refusal the stage
    /// waited with after it (`old`, when there is one: [`MaliError::after`]).
    ShaderNir {
        pass: &'static str,
        shape: &'static str,
        old: Option<&'static str>,
    },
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
        MaliError::Arch7Variant,
    ];

    /// This refusal with the old path's refusal `old` after it, when this
    /// is the shader NIR path's own (every other refusal stands alone).
    pub const fn after(self, old: MaliError) -> MaliError {
        match self {
            MaliError::ShaderNir { pass, shape, .. } => MaliError::ShaderNir { pass, shape, old: Some(old.message()) },
            other => other,
        }
    }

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
                "Valhall: a uniform block of more than 256 rows (uniforms and array elements) or 4096 words is not lowered yet"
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
            MaliError::Arch7Variant => {
                "arch 7: a variant of a stage outside its program's link (a zero list, a blend key, a varying order) is not lowered yet"
            }
            MaliError::FsOperandForm => {
                "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet"
            }
            MaliError::FragmentTooLarge => {
                "Valhall: a fragment colour of more than 1024 vectorised operations and operands is not lowered yet"
            }
            MaliError::FragOutput => "Valhall: a fragment output other than gl_FragColor is not lowered yet",
            MaliError::IntColour => {
                "Valhall: an integer colour output of more than one lane at mediump or lowp precision (the fragment shader's default int precision), or beside an output of another type, is not lowered yet"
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
                "Valhall: a program longer than the back end's 1536-instruction table is not lowered yet"
            }
            MaliError::ValueTableFull => {
                "Valhall: a program defining more than the back end's 65535 SSA values (its 16-bit value index) is not lowered yet"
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
            MaliError::ShaderNir { .. } => "Valhall: a shape the shader NIR path refuses is not lowered yet",
        }
    }
}

impl core::fmt::Debug for MaliError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.message())?;
        if let MaliError::Defect(d) = self {
            write!(f, " ({d:?})")?;
        }
        if let MaliError::ShaderNir { pass, shape, old } = self {
            write!(f, " ({pass}: {shape})")?;
            if let Some(old) = old {
                write!(f, "; the old path's refusal: {old}")?;
            }
        }
        Ok(())
    }
}

/// The constant lanes one program's vertex shader may propagate: an ES 2
/// program has at most 4 * `MAX_VARYINGS` of them, and dEQP's
/// random.scalar_conversion.combined.37 stores 19 in seven varyings
/// (deqp_posvaryres_rnd_scalar37: Mesa propagates every one, no varying
/// program is left).
pub const MAX_CONSTS: usize = 32;

/// The component tag of a flat lane in [`VaryingConsts`]
/// ([`VaryingConsts::push_flat`]).
const FLAT_LANE: u8 = 0x80;

/// The component tag of a lane equal to another in [`VaryingConsts`]
/// ([`VaryingConsts::push_equal`]).
const EQUAL_LANE: u8 = 0x40;

/// The component tag of a lane the vertex shader never writes in
/// [`VaryingConsts`] ([`VaryingConsts::push_undef`]).
const UNDEF_LANE: u8 = 0x20;

/// A vertex shader's varying lanes that are constants: Mesa's link
/// propagates each into the fragment shader's read of it and removes the
/// lane from the layout (nir_opt_varyings.c:2880-2900,
/// `propagate_uniform_expressions`; case114_f.expect.json: `v_dir =
/// vec3(1.0, ..)`, the fragment shader's `CUBEFACE1.discard r2,
/// 0x3F800000, r0, r1` and its `.v2` load of the two lanes left). The
/// fragment shader is compiled with them (mod.rs `compile_fs_for_vs`),
/// then the vertex shader for its reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VaryingConsts {
    /// (location, component, fp32 bits).
    at: [(u8, u8, u32); MAX_CONSTS],
    n: usize,
    full: bool,
}

impl Default for VaryingConsts {
    fn default() -> Self {
        VaryingConsts::NONE
    }
}

impl VaryingConsts {
    pub const NONE: VaryingConsts = VaryingConsts { at: [(0, 0, 0); MAX_CONSTS], n: 0, full: false };

    /// Lane `comp` of varying `location` is the constant `bits`; past
    /// [`MAX_CONSTS`] the set is [`VaryingConsts::full`].
    pub fn push(&mut self, location: u8, comp: u8, bits: u32) {
        match self.at.get_mut(self.n) {
            Some(e) => {
                *e = (location, comp, bits);
                self.n += 1;
            }
            None => self.full = true,
        }
    }

    /// More constant lanes than [`MAX_CONSTS`]: a program the link step
    /// does not build (mod.rs `vs_constants` refuses it).
    pub fn full(&self) -> bool {
        self.full
    }

    /// The constant of lane `comp` of varying `location`, if it is one.
    pub fn get(&self, location: u8, comp: u8) -> Option<u32> {
        self.as_slice().iter().find(|e| e.0 == location && e.1 == comp).map(|e| e.2)
    }

    /// Lane `comp` of varying `location` is computed from uniforms alone
    /// (no attribute, no look-up): Mesa's link keeps it a varying but
    /// promotes it to flat (nir_opt_varyings.c:4964-5002), so the fragment
    /// shader loads it `.src_flat32` (varyconst_117_uniidxf.expect.json).
    /// Kept beside the constants, its component tagged [`FLAT_LANE`] and
    /// no bits, so that [`VaryingConsts::get`] never finds it and the
    /// record key (backend.rs `LinkConsts::key`) holds it.
    pub fn push_flat(&mut self, location: u8, comp: u8) {
        self.push(location, comp | FLAT_LANE, 0);
    }

    /// Lane `comp` of varying `location` is a flat lane ([`push_flat`]).
    ///
    /// [`push_flat`]: VaryingConsts::push_flat
    pub fn flat(&self, location: u8, comp: u8) -> bool {
        self.as_slice().iter().any(|e| e.0 == location && e.1 == comp | FLAT_LANE)
    }

    /// Lane `comp` of varying `location` is never written: the vertex
    /// shader declares the varying and stores nothing in it. Mesa's link
    /// makes the fragment shader's load of it an undef
    /// (nir_opt_varyings.c `remove_dead_varyings` on an output with no
    /// store, its loads `nir_undef`), which `nir_opt_undef` and
    /// `nir_opt_remove_phis` then fold away (deqp_varylink_unwritten: `if
    /// (u_false) c = vec4(var); else c = vec4(1.0);` is the constant). Kept
    /// beside the constants, its component tagged [`UNDEF_LANE`] and no
    /// bits, so that [`VaryingConsts::get`] never finds it.
    pub fn push_undef(&mut self, location: u8, comp: u8) {
        self.push(location, comp | UNDEF_LANE, 0);
    }

    /// Lane `comp` of varying `location` is never written ([`push_undef`]).
    ///
    /// [`push_undef`]: VaryingConsts::push_undef
    pub fn undef(&self, location: u8, comp: u8) -> bool {
        self.as_slice().iter().any(|e| e.0 == location && e.1 == comp | UNDEF_LANE)
    }

    /// Lane `comp` of varying `location` stores the value lane `of_comp`
    /// of varying `of_location` stores, the first such lane of the vertex
    /// shader: Mesa's link keeps one of equal lanes and reads the others
    /// from it (`deduplicate_outputs`, nir_opt_varyings.c:3253-3420), so
    /// the fragment shader lays them out as one ([`VaryingConsts::class`];
    /// nir_fs.rs `layout`). Kept beside the constants, its component tagged
    /// [`EQUAL_LANE`] and the other lane in the bits; past [`MAX_CONSTS`] it
    /// is dropped, not refused: the lanes are then laid out apart and the
    /// program's vertex shader refuses them by name (`VaryingDuplicate`).
    pub fn push_equal(&mut self, location: u8, comp: u8, of_location: u8, of_comp: u8) {
        if self.n < MAX_CONSTS {
            self.push(location, comp | EQUAL_LANE, u32::from(of_location) << 8 | u32::from(of_comp));
        }
    }

    /// The first lane of the vertex shader that stores the value lane `comp`
    /// of varying `location` stores ([`push_equal`]): itself, unless an
    /// earlier lane stores it too.
    ///
    /// [`push_equal`]: VaryingConsts::push_equal
    pub fn class(&self, location: u8, comp: u8) -> (u8, u8) {
        let e = self.as_slice().iter().find(|e| e.0 == location && e.1 == comp | EQUAL_LANE);
        e.map_or((location, comp), |e| ((e.2 >> 8) as u8, e.2 as u8))
    }

    pub fn as_slice(&self) -> &[(u8, u8, u32)] {
        &self.at[..self.n]
    }

    /// Lane `comp` of varying `location` is no constant after all
    /// ([`VaryingConsts::push`] undone; its flat or equal tags stay).
    pub fn remove(&mut self, location: u8, comp: u8) {
        if let Some(i) = self.as_slice().iter().position(|e| e.0 == location && e.1 == comp) {
            self.at.copy_within(i + 1..self.n, i);
            self.n -= 1;
        }
    }

    /// These lanes at the varying locations of the program's fragment
    /// shader: `at` gives the fragment location of the varying at a vertex
    /// location, paired by name as Mesa's link pairs the stages, None when
    /// the fragment shader does not declare it. A location is each stage's
    /// own declaration order, so the two stages number one varying
    /// differently as soon as they declare their varyings in another order
    /// or the fragment shader declares fewer (varyconst_names_swap: `a, b`
    /// in the vertex shader, `b, a` in the fragment one).
    ///
    /// A lane of a varying the fragment shader does not declare is left
    /// out: no one reads it, the link removes it before it propagates or
    /// merges anything (`remove_dead_varyings`, nir_opt_varyings.c:2113,
    /// called at :5973, the two other passes at :6037-6041). So a lane
    /// equal to such a lane ([`VaryingConsts::push_equal`]) has lost the
    /// lane it was read from: the first lane of that value the fragment
    /// shader declares takes its place, and the later ones are read from
    /// that one.
    pub fn at_fragment(&self, at: impl Fn(u8) -> Option<u8>) -> FsConsts {
        let mut out = VaryingConsts::NONE;
        /* (a vertex lane the fragment shader does not declare, the first
         * declared lane of its value, at its fragment location) */
        let mut heads = [((0u8, 0u8), (0u8, 0u8)); MAX_CONSTS];
        let mut nheads = 0;
        for &(location, comp, bits) in self.as_slice() {
            let Some(l) = at(location) else { continue };
            if comp & EQUAL_LANE == 0 {
                /* a constant, a flat or an undef lane: `comp` holds the
                 * flat or undef tag */
                out.push(l, comp, bits);
                continue;
            }
            let (c, of) = (comp & !EQUAL_LANE, ((bits >> 8) as u8, bits as u8));
            let head = match at(of.0) {
                Some(of_l) => Some((of_l, of.1)),
                None => heads[..nheads].iter().find(|h| h.0 == of).map(|h| h.1),
            };
            match (head, heads.get_mut(nheads)) {
                (Some((of_l, of_c)), _) => out.push_equal(l, c, of_l, of_c),
                (None, Some(h)) => {
                    *h = (of, (l, c));
                    nheads += 1;
                }
                /* never: each head is a lane of this table, MAX_CONSTS at most */
                (None, None) => {}
            }
        }
        FsConsts(out)
    }
}

/// [`VaryingConsts`] at the varying locations of the program's fragment
/// shader: what that shader is compiled with (mod.rs `compile_fs_for_vs`)
/// and what its record key holds (backend.rs `LinkConsts::key`). Made by
/// [`VaryingConsts::at_fragment`] alone, so that no vertex location reaches
/// a fragment shader.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FsConsts(VaryingConsts);

impl FsConsts {
    pub const NONE: FsConsts = FsConsts(VaryingConsts::NONE);

    /// No lane of the vertex shader's reaches this fragment shader.
    pub fn is_empty(&self) -> bool {
        self.0.as_slice().is_empty()
    }

    /// [`VaryingConsts::get`], at the fragment shader's `location`.
    pub fn get(&self, location: u8, comp: u8) -> Option<u32> {
        self.0.get(location, comp)
    }

    /// [`VaryingConsts::flat`], at the fragment shader's `location`.
    pub fn flat(&self, location: u8, comp: u8) -> bool {
        self.0.flat(location, comp)
    }

    /// [`VaryingConsts::undef`], at the fragment shader's `location`.
    pub fn undef(&self, location: u8, comp: u8) -> bool {
        self.0.undef(location, comp)
    }

    /// [`VaryingConsts::class`], both lanes at the fragment shader's
    /// locations.
    pub fn class(&self, location: u8, comp: u8) -> (u8, u8) {
        self.0.class(location, comp)
    }

    /// Each lane as (fragment location, tagged component, bits): the record
    /// key's bytes.
    pub fn as_slice(&self) -> &[(u8, u8, u32)] {
        self.0.as_slice()
    }
}

/// What a program's vertex shader is built for (`compile_vs_for_reads`):
/// the fragment shader's reads (location, component mask) and its moved
/// expressions as bytes (motion.rs `encode`: the record key's form).
#[derive(Clone, Copy, Debug)]
pub struct ProgramReads {
    pub reads: [(u8, u8); MAX_VARYINGS],
    pub n: usize,
    pub moved: [u8; MAX_MOVED_BYTES],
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

/// Whether the link asks the shader NIR path (mali/snir/product.rs,
/// docs/notes/mali-shader-nir.md section 7.1) for a program. With
/// `mali-shader-nir` always: that is the product's route. A `host-test`
/// build without the feature carries the same route and takes it only on
/// a thread that turned it on ([`set_shader_nir_route`]), so that one
/// test binary checks the product the feature builds (the glmark2 board
/// build, tests/mali_glmark2_corpus.rs) while every other test keeps the
/// old path. Off by default; per thread, so tests in parallel do not race.
#[cfg(mali_snir)]
pub fn shader_nir_route() -> bool {
    true
}

#[cfg(all(feature = "host-test", not(mali_snir), not(target_os = "none")))]
std::thread_local! {
    /// [`shader_nir_route`] on this thread.
    static SHADER_NIR_ROUTE: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

/// [`shader_nir_route`] of a `host-test` build without `mali-shader-nir`:
/// this thread's switch.
#[cfg(all(feature = "host-test", not(mali_snir), not(target_os = "none")))]
pub fn shader_nir_route() -> bool {
    SHADER_NIR_ROUTE.with(|c| c.get())
}

/// A bare-metal `host-test` build has no thread-local switch: the old path.
#[cfg(all(feature = "host-test", not(mali_snir), target_os = "none"))]
pub fn shader_nir_route() -> bool {
    false
}

/// Turns this thread's route to the shader NIR path on or off
/// ([`shader_nir_route`]) and returns what it was. With `mali-shader-nir`
/// the route is always on and this changes nothing.
#[cfg(all(feature = "host-test", not(target_os = "none")))]
pub fn set_shader_nir_route(on: bool) -> bool {
    #[cfg(mali_snir)]
    {
        let _ = on;
        true
    }
    #[cfg(not(mali_snir))]
    SHADER_NIR_ROUTE.with(|c| c.replace(on))
}

/// The GPU the back end brought up, when it is an arch-7 Mali (Bifrost,
/// the job manager: the Mali-G31), else 0: the Valhall code generator's
/// GPU, every build's default. The back end reads the arch from GPU_ID at
/// its bring-up (src/mali/backend_jm.rs `bring_up`, `eglInitialize`),
/// before any shader is compiled, as Mesa picks its compiler from the
/// screen's GPU (docs/notes/mali-arch7-backend.md section 5).
static ARCH7_GPU: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Compile for the arch-7 GPU `gpu_id` from now on: a stage's record is
/// the front end's reflection, no code, and glLinkProgram compiles the
/// program for the GPU with the Bifrost compile (`MaliShader::arch7`);
/// no Valhall code is generated. 0 puts the Valhall code generator back.
pub fn set_arch7_gpu(gpu_id: u32) {
    ARCH7_GPU.store(gpu_id, core::sync::atomic::Ordering::Relaxed);
}

/// The arch-7 GPU the compiles are for ([`set_arch7_gpu`]), None on the
/// Valhall code generator's.
pub fn arch7_gpu() -> Option<u32> {
    match ARCH7_GPU.load(core::sync::atomic::Ordering::Relaxed) {
        0 => None,
        g => Some(g),
    }
}

/// The two sources of a program and its attribute map (gl/program.rs
/// `attrib_layout`, `None` when the link keeps the front end's locations).
#[cfg(any(feature = "host-test", mali_snir))]
#[derive(Clone, Copy)]
pub struct Sources<'p> {
    pub vs: &'p [u8],
    pub fs: &'p [u8],
    pub map: Option<&'p ShcAttribMap>,
}

/// A stage's code and its uniform-block table, or why there is none.
pub type StageResult<'s> = Result<(ShcShader, Blocks<'s>), CompileError>;

/// The C library functions Mesa folds a built-in of constants with, as
/// glibc 2.44 computes them (`mali::snir::fold_libm`): the link's scan of
/// the tree reads them (`varying_use`), where the shader NIR is built.
#[cfg(any(feature = "host-test", mali_snir))]
pub struct FoldLibm {
    pub expf: fn(f32) -> f32,
    pub logf: fn(f32) -> f32,
    pub exp2f: fn(f32) -> f32,
    pub log2f: fn(f32) -> f32,
    pub sinf: fn(f32) -> f32,
    pub cosf: fn(f32) -> f32,
    pub asinf: fn(f32) -> f32,
    pub acosf: fn(f32) -> f32,
    pub atanf: fn(f32) -> f32,
    pub powf: fn(f32, f32) -> f32,
    pub atan2f: fn(f32, f32) -> f32,
}

/// [`MaliCodegen::compile_linked_blocks`]: the stage, its source, the
/// blend key, the names to zero, the scratch and the keep region.
pub type CompileLinkedBlocks =
    for<'s> fn(u32, &[u8], u32, &[&str], &Arena<'s>, &'static Arena<'static>) -> StageResult<'s>;
/// [`MaliCodegen::compile_vs_for_reads`]: the vertex source, the fragment
/// shader's reads, its moved expressions, the scratch and the keep region.
pub type CompileVsForReads =
    for<'s> fn(&[u8], &[(u8, u8)], &[u8], &Arena<'s>, &'static Arena<'static>) -> StageResult<'s>;
/// [`MaliCodegen::fs_constants`]: the two sources and the scratch.
pub type FsConstants = fn(&[u8], &[u8], &Arena<'_>) -> Result<Option<FsConsts>, CompileError>;
/// [`MaliCodegen::compile_fs_for_vs`]: the fragment source, the vertex
/// shader's constant lanes at its varying locations, the scratch and the
/// keep region.
pub type CompileFsForVs = for<'s> fn(&[u8], FsConsts, &Arena<'s>, &'static Arena<'static>) -> StageResult<'s>;
/// [`MaliCodegen::compile_vs_mapped_blocks`]: the vertex source, the
/// attribute map, the fragment shader's reads if the link has them, its
/// moved expressions, the scratch and the keep region.
pub type CompileVsMappedBlocks = for<'s> fn(
    &[u8],
    &ShcAttribMap,
    Option<&[(u8, u8)]>,
    &[u8],
    &'s Arena<'s>,
    &'static Arena<'static>,
) -> StageResult<'s>;
/// [`MaliCodegen::fragment_reads`]: the fragment shader.
pub type FragmentReads = fn(&ShcShader) -> Option<Result<ProgramReads, MaliError>>;
/// [`MaliCodegen::program_reads`]: the fragment shader and its source.
pub type ProgramReadsOf = fn(&ShcShader, &[u8]) -> Option<Result<ProgramReads, CompileError>>;
/// [`MaliCodegen::reads_at_vertex_locations`]: the reads, the two sources
/// and the scratch.
pub type ReadsAtVertexLocations =
    fn(&ProgramReads, &[u8], &[u8], &Arena<'_>) -> Result<Option<ProgramReads>, CompileError>;
/// What [`MaliCodegen::compile_arch7_program`] asks of the link once it has
/// read the program's two sources, so that nothing reads them again: each
/// `false` ends the compile, and the link knows why.
#[cfg(any(feature = "host-test", mali_snir))]
pub trait Arch7Link {
    /// Whether the two stages link by the rules of their sources, on what
    /// the front end made of each: the first thing asked. What it allocates
    /// in `a` goes after it.
    fn rules<'a>(&mut self, a: &Arena<'a>, vs: &Lowered<'a>, fs: &Lowered<'a>) -> bool;
    /// Keep the tables of the program's record, whose rows `sh` has.
    fn keep(&mut self, sh: &ShcShader, b: Blocks<'_>) -> bool;
}

/// [`MaliCodegen::compile_arch7_program`]: the program's sources, the
/// arch-7 GPU, the link, the scratch and the keep region; the record, or
/// the refusal's name.
#[cfg(any(feature = "host-test", mali_snir))]
pub type CompileArch7Program =
    fn(Sources<'_>, u32, &mut dyn Arch7Link, &Arena<'_>, &'static Arena<'static>) -> Result<ShcShader, &'static str>;
/// [`MaliCodegen::compile_program_stage`]: the stage, the program's
/// sources, the program's mark on the record, the scratch and the keep
/// region.
/// `Err` is the shader NIR path's refusal when the build reports it
/// (feature `mali-shader-nir`), else None.
#[cfg(any(feature = "host-test", mali_snir))]
pub type CompileProgramStage = for<'s> fn(
    u32,
    Sources<'_>,
    u64,
    &'s Arena<'s>,
    &'static Arena<'static>,
) -> Result<(ShcShader, Blocks<'s>), Option<MaliError>>;

/// The Valhall code generator's entry points, as the front end calls them.
/// Each entry is the function of that name in `mali` unless it says
/// otherwise (mali/entry.rs).
pub struct MaliCodegen {
    /// One stage (`codegen::compile_linked_blocks`).
    pub compile_linked_blocks: CompileLinkedBlocks,
    /// A program's vertex shader for its fragment shader's reads and moved
    /// expressions (`codegen::compile_vs_for_reads`).
    pub compile_vs_for_reads: CompileVsForReads,
    /// The varying lanes a vertex shader stores as constants
    /// (`codegen::vs_constants`).
    pub vs_constants: fn(&[u8], &Arena<'_>) -> Result<VaryingConsts, CompileError>,
    /// Those lanes at the varying locations of the program's fragment
    /// shader (`codegen::fs_constants`).
    pub fs_constants: FsConstants,
    /// A program's fragment shader with those lanes folded into its reads
    /// (`codegen::compile_fs_for_vs`).
    pub compile_fs_for_vs: CompileFsForVs,
    /// A vertex shader at the attribute locations the link decided
    /// (`codegen::compile_vs_mapped_blocks`).
    pub compile_vs_mapped_blocks: CompileVsMappedBlocks,
    /// The link of two records (`mali::link::link_shaders_mali`, with its
    /// contract: `backend`'s link entry).
    pub link: unsafe fn(*const ShcShader, *mut ShcShader, *mut c_char, usize, &str) -> i32,
    /// `mali::fragment_reads` of the shader's record: what a program's
    /// vertex shader is built for. None when the shader is no record of the
    /// code generator.
    pub fragment_reads: FragmentReads,
    /// `mali::program_reads` of a fragment shader's record and its source,
    /// in the compiler's scratch (`CompileError::Reentered` when another
    /// compile holds it). None when the shader is no fragment record of
    /// the code generator.
    pub program_reads: ProgramReadsOf,
    /// Those reads at the vertex shader's varying locations
    /// (`mali::reads_at_vertex_locations`).
    pub reads_at_vertex_locations: ReadsAtVertexLocations,
    /// One stage of a program through the shader NIR path
    /// (`mali::compile_program_stage`); None when the path does not take
    /// the program.
    #[cfg(any(feature = "host-test", mali_snir))]
    pub compile_program_stage: CompileProgramStage,
    /// A program for an arch-7 Mali ([`arch7_gpu`]): both stages compiled
    /// by the Bifrost compile at glLinkProgram, as the record of the
    /// program's fragment shader (`mali::MaliShader::arch7`, the front
    /// end's reflection of the fragment source beside it). Err: the
    /// refusal's name, a link failure.
    #[cfg(any(feature = "host-test", mali_snir))]
    pub compile_arch7_program: CompileArch7Program,
    /// The refusal a record waits for its program with
    /// (`mali::MaliShader::awaits_program`); None for every other shader.
    #[cfg(any(feature = "host-test", mali_snir))]
    pub awaits_program: fn(&ShcShader) -> Option<MaliError>,
    /// The C library of the constant folds.
    #[cfg(any(feature = "host-test", mali_snir))]
    pub libm: FoldLibm,
}

#[cfg(not(test))]
extern "Rust" {
    /// The table of the build's code generator. `yakogl-shaderc-mali`
    /// defines it (mali/entry.rs), a crate above this one that every
    /// `gpu-mali` build of the library links; this crate reads it.
    static yakogl_shaderc_mali_codegen: MaliCodegen;
}

/// The build's code generator.
#[cfg(not(test))]
pub fn codegen() -> &'static MaliCodegen {
    // SAFETY: an immutable static of this type, defined once in the link
    // (mali/entry.rs).
    unsafe { &yakogl_shaderc_mali_codegen }
}

/// This crate's own unit tests have no code generator in their binary: the
/// tests that compile or link a shader on the Mali are declared in the code
/// generator's crate (mali/lib.rs), and one that reaches the table here
/// stops with that sentence.
#[cfg(test)]
pub fn codegen() -> &'static MaliCodegen {
    panic!(
        "yakogl-shaderc's unit tests hold no Mali code generator: a test that compiles or links a shader belongs to yakogl-shaderc-mali (src/shaderc/online/mali/lib.rs)"
    )
}
