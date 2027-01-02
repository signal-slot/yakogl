// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The contract between the GLSL ES 1.00 front end and the code generator.
//!
//! **`docs/online-shaderc/ir.md` is the contract; this file implements it.**
//! Change the document and this file together, never one alone. Three people
//! write against it: the front end (M2) builds a [`Module`], the code
//! generator (M3) reads it, and the instruction encoders (M1) are what the
//! code generator emits through.
//!
//! The five decisions, in the document's words and its order:
//!
//! 1. **Vector values, 1 to 4 components, with a swizzle on every operand.**
//!    The first target is the GC7000, a vec4 machine with write masks and
//!    swizzles; the PowerVR USC is scalar. Scalarising a vector IR is a
//!    mechanical per-component expansion, while re-vectorising a scalar one is
//!    a pattern-matching pass over sequences that no longer say they belong
//!    together. One IR serves both only if the vector form is the stored one.
//! 2. **Structured control flow, and no phi nodes.** GLSL has no `goto`, so
//!    the parser's tree is kept ([`Node`]). Values are SSA within
//!    straight-line code; anything that crosses control flow goes through a
//!    [`LocalId`] slot with [`Op::LoadLocal`] / [`Op::StoreLocal`], and the
//!    code generator gives each slot a register.
//! 3. **The front end inlines every call.** ES 1.00 forbids recursion, so
//!    there is one body and no call stack.
//! 4. **Matrices, structs and arrays are not IR types.** A matrix is its
//!    columns; a struct uniform is flattened (that is what
//!    `ShcUniform::inner` encodes); arrays survive only as
//!    [`Op::LoadUniformIdx`] and as [`LocalId`] slots with an index.
//! 5. **No heap.** Every node is POD, every reference is an index, every list
//!    is a flat slice in the caller's arena (`super::arena`, lent by
//!    `super::store::with_scratch`). Nothing here may be stored in a
//!    `ShcShader`: what a shader keeps is copied into `store::keep()` by
//!    `super::abi`.

use super::arena::{AVec, Arena, ArenaError};

/// An SSA value: the result of the instruction with the same index.
///
/// There is one instruction array ([`Module::instrs`]); `ValueId(i)` is the
/// value that `instrs[i]` produced. An instruction that produces no value (a
/// store, a discard) is simply never referred to by one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ValueId(pub u32);

/// A mutable slot: where a value that crosses control flow lives, instead of a
/// phi node. Indexes [`Module::locals`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LocalId(pub u32);

/// An instruction, by index into [`Module::instrs`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InstrId(pub u32);

/// The scalar type a value's components hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScalarType {
    F32,
    I32,
    /// GLSL ES 3.00 `uint`: the same 32 bits as `I32`; the opcode (`Udiv`,
    /// `Ult`, `U2f`, ...) says where the two differ.
    U32,
    /// GLSL `bool`: 0 or 1 in an integer lane.
    Bool,
}

/// A value's type: a scalar kind and 1 to 4 components.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Type {
    pub scalar: ScalarType,
    /// 1..4.
    pub comps: u8,
}

impl Type {
    pub const fn new(scalar: ScalarType, comps: u8) -> Type {
        Type { scalar, comps }
    }
    pub const F32X4: Type = Type::new(ScalarType::F32, 4);
}

/// The identity swizzle: component *i* reads component *i*.
pub const SWIZZLE_IDENTITY: [u8; 4] = [0, 1, 2, 3];
/// Every component reads component 0 — how a scalar feeds a vector operation.
pub const SWIZZLE_SPLAT0: [u8; 4] = [0, 0, 0, 0];

/// One use of a value, with the swizzle that selects its components.
///
/// No negate or absolute-value modifiers: the back ends fold those into the
/// instruction they emit, where the hardware has a bit for it, rather than the
/// IR carrying a form of every operand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Src {
    pub val: ValueId,
    /// One source component per destination component.
    pub swizzle: [u8; 4],
}

impl Src {
    /// `val` read straight through.
    pub const fn id(val: ValueId) -> Src {
        Src { val, swizzle: SWIZZLE_IDENTITY }
    }
    /// Component 0 of `val`, broadcast.
    pub const fn splat(val: ValueId) -> Src {
        Src { val, swizzle: SWIZZLE_SPLAT0 }
    }
}

/// A shader input or output, named the way the hardware and the table key
/// them: attributes and varyings by **location**, the rest by what they are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IoSlot {
    /// Vertex input at this location.
    Attrib(u8),
    /// Inter-stage varying at this location: a vertex output or a fragment
    /// input, according to the stage.
    Varying(u8),
    /// `gl_Position`.
    Position,
    /// `gl_PointSize`.
    PointSize,
    /// `gl_FragColor` / `gl_FragData[n]`.
    FragColor(u8),
    /// `gl_FragDepth` (ES 3.00; here so the type need not change).
    FragDepth,
    /// `gl_FragCoord`.
    FragCoord,
    /// `gl_FrontFacing`.
    FrontFacing,
    /// `gl_PointCoord`.
    PointCoord,
    /// `gl_VertexID` (ES 3.00): one int lane, vertex stage.
    VertexId,
    /// `gl_InstanceID` (ES 3.00): one int lane, vertex stage.
    InstanceId,
}

/// A sampler's dimensionality (ES 3.00 section 4.1.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TexDim {
    D2,
    D3,
    Cube,
    /// A 2D array texture; the layer is the coordinate's z.
    D2Array,
}

/// How a look-up chooses its level of detail.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TexLod {
    /// From the derivatives; fragment only. The front end never hands one
    /// to a vertex module: an implicit look-up there is `Lod(0.0)`, the base
    /// level (ES 3.00 section 8.8).
    Implicit,
    /// The implicit level plus a bias, one float lane; fragment only.
    Bias(Src),
    /// An explicit level, one float lane.
    Lod(Src),
    /// Explicit gradients, each read with the identity swizzle at the
    /// coordinate's base width: 2 lanes for D2 and D2Array, 3 for D3 and
    /// Cube. Two ids rather than two `Src`s keeps `Op` at 32 bytes; with
    /// two `Src`s it is 40, on every instruction of every module.
    Grad { ddx: ValueId, ddy: ValueId },
    /// `texelFetch`: integer coordinates and this integer level, no
    /// filtering and no wrap. There is no cube fetch in ES 3.00.
    Fetch(Src),
}

/// The five look-up shapes of GLSL ES 1.00, which were the whole of IR v0's
/// `TexKind` (IR v1 replaced it with `Op::Tex`'s orthogonal fields).
///
/// A back end that has only these asks [`Op::es100_tex`], which maps the new
/// fields back one to one and answers `None` for every other shape -- so it
/// refuses those by name while the ES 1.00 forms compile exactly as before.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Es100Tex {
    /// `texture2D(s, vec2)`: `{D2, Implicit}`.
    Tex2D,
    /// `texture2D(s, vec2, float bias)`: `{D2, Bias}`; fragment only.
    Tex2DBias,
    /// `texture2DLod(s, vec2, float lod)`: `{D2, Lod}`.
    Tex2DLod,
    /// `texture2DProj`: `{D2, proj, Implicit}`, the divisor in lane w.
    Tex2DProj,
    /// `textureCube(s, vec3)`: `{Cube, Implicit}`.
    TexCube,
}

/// The order in which the front end sums a matrix times a vector, `m * v`:
/// the terms `m[j] * v[j]`, one `Fmul` and N-1 `Ffma`. Every order pairs
/// column j with component j; the order is the rounding of the sum, and
/// each back end declares the one its reference compiler uses
/// (`MAT_TIMES_VEC_ORDER` in its module, chosen in `online/mod.rs`), so
/// the bytes it is compared against can be met.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MatOrder {
    /// `fmul(m[N-1], v[N-1])`, then `ffma(m[j], v[j], _)` for j = N-2 down
    /// to 0: the shipped GC7000 blob's sequence (`hello.vert`: `mul` of
    /// column 3, then three `mad`s against z, y, x).
    HighestColumnFirst,
    /// `fmul(m[1], v[1])`, then `ffma(m[0], v[0], _)`, then `ffma(m[j],
    /// v[j], _)` for j = 2 up to N-1: Mesa's GLSL path, which sums the
    /// columns from the first (lower_mat_op_to_vec.cpp:165-178: `r = m[0] *
    /// v.x; r += m[1] * v.y; ...`), after NIR's late fusion turned each
    /// `fadd(fmul(a, b), c)` into `ffma(a, b, c)` with the first sum taking
    /// its first operand's product (nir_opt_algebraic.py:3816, the
    /// commutative match tried in source order first). Measured on the Mali
    /// shim reference tools/mali/testdata/sel_u_mat4.expect.json.
    MesaGlsl,
}

/// The opcode kernel: what the front end lowers the whole ES 1.00 builtin
/// library to, and what a back end implements.
///
/// `ir.md`'s table, in its order. Everything else — `mat*vec`, `pow`, `mod`,
/// `clamp`, `mix`, `step`, `smoothstep`, `atan`, `asin`, `acos`,
/// `matrixCompMult`, the relational vector builtins — is expanded by the front
/// end and is deliberately absent.
///
/// The dot products are the exception that proves the rule: they stay because
/// the GC7000 has `DP2`, `DP3` and `DP4` natively (measured, from the
/// extracted instruction set), and expanding one into a multiply-add chain
/// only to recognise it again in the code generator is the pattern-matching
/// pass that decision 1 exists to avoid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AluOp {
    /* float arithmetic */
    Fadd,
    Fmul,
    /// `a * b + c`.
    Ffma,
    Fmin,
    Fmax,
    Fneg,
    Fabs,
    Fsign,
    /* float transcendental */
    Frcp,
    Frsq,
    Fsqrt,
    Fexp2,
    Flog2,
    Fsin,
    Fcos,
    /* float rounding */
    Ffloor,
    Fceil,
    Ftrunc,
    Ffract,
    /* derivatives; fragment only */
    Fddx,
    Fddy,
    /* dot products: native on the GC7000 */
    Fdot2,
    Fdot3,
    Fdot4,
    /* float compare -> Bool */
    Flt,
    Fle,
    Feq,
    Fne,
    /* integer */
    Iadd,
    Imul,
    Idiv,
    Imod,
    Ineg,
    Ishl,
    Ishr,
    Iand,
    Ior,
    Ixor,
    /* integer compare -> Bool */
    Ilt,
    Ile,
    Ieq,
    Ine,
    /* conversions */
    B2f,
    B2i,
    F2i,
    I2f,
    F2b,
    I2b,
    /* boolean */
    Bnot,
    /// True when any component is true.
    Bany,
    /// True when every component is true.
    Ball,
    /// `cond ? a : b`, component-wise; both arms evaluated.
    Bcsel,
    /* ES 3.00. `Iadd`, `Imul`, `Ineg`, `Ishl`, `Iand`, `Ior`, `Ixor`, `Ieq`
     * and `Ine` serve `uint` too (the bits are the same); these are where
     * signed and unsigned differ, and the two the language added. */
    /// Unsigned division. Like `Idiv` it is an IR op on both GPUs even where
    /// neither has one: each back end expands it its own way.
    Udiv,
    Umod,
    /// Logical shift right (`Ishr` is arithmetic).
    Ushr,
    Ult,
    Ule,
    Imin,
    Imax,
    Umin,
    Umax,
    /// Bitwise `~`.
    Inot,
    U2f,
    F2u,
}

impl AluOp {
    /// How many components the RESULT has, given the widest operand.
    ///
    /// Almost every operation here is component-wise, so the result is as
    /// wide as its operands. The exceptions are the two kinds that REDUCE:
    /// a dot product and the boolean folds, which read a vector and produce
    /// one lane.
    ///
    /// It lives on the opcode because that is where it is true. A back end
    /// that estimates the width instead has to walk forward through the
    /// program guessing, and over-estimates `a.xy + b.xy` as four whenever
    /// the producers were `vec4` -- the swizzle carries four lanes whatever
    /// the type said, which is the same ambiguity that has cost this
    /// compiler elsewhere: a swizzle answers for a width AND for a repeat.
    pub const fn result_comps(self, operand_comps: u8) -> u8 {
        use AluOp::*;
        match self {
            Fdot2 | Fdot3 | Fdot4 | Ball | Bany => 1,
            _ => operand_comps,
        }
    }

    /// How many sources this operation reads.
    ///
    /// The code generator uses it to check an instruction before selecting for
    /// it: an operation given the wrong number of sources would otherwise read
    /// a stale slot, which is a plausible value and therefore a wrong picture.
    pub fn arity(self) -> usize {
        use AluOp::*;
        match self {
            Fneg | Fabs | Fsign | Frcp | Frsq | Fsqrt | Fexp2 | Flog2 | Fsin | Fcos | Ffloor | Fceil | Ftrunc
            | Ffract | Fddx | Fddy | Ineg | B2f | B2i | F2i | I2f | F2b | I2b | Bnot | Bany | Ball | Inot | U2f
            | F2u => 1,
            Ffma | Bcsel => 3,
            _ => 2,
        }
    }
}

/// What a value is by its GLSL type, the thing [`Prec`]'s rule is stated
/// by: an int value has no float width and records [`Prec::None`]; a
/// float or a bool value has one, which Mesa decides
/// (docs/notes/mali-precision.md).
///
/// The kind comes from the instruction ([`Op::value_kind`]), not from the
/// opcode alone: `Iand`, `Ior` and `Ixor` serve int `&`, `|`, `^` and bool
/// `&&`, `||`, `^^`, and `Bcsel` selects any kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueKind {
    /// No value: a store or a discard.
    Void,
    /// An int or a uint, or bits an integer operation made (the pack
    /// and unpack built-ins work a float's bits with integer operations).
    Int,
    Float,
    Bool,
}

impl ValueKind {
    /// The kind of a value whose components are `s`.
    pub const fn of_scalar(s: ScalarType) -> ValueKind {
        match s {
            ScalarType::F32 => ValueKind::Float,
            ScalarType::I32 | ScalarType::U32 => ValueKind::Int,
            ScalarType::Bool => ValueKind::Bool,
        }
    }

    /// The kind of a value the uniform block holds for the GL type `t`:
    /// int, uint and their vectors are Int; so is a bool, which the GL
    /// core stores as 0 or 1 and the lowering makes a bool with `I2b`
    /// (lower.rs `bool_from_block`); anything else is a float.
    pub const fn of_block_gl_type(t: u16) -> ValueKind {
        match t {
            0x1404 | 0x1405 | 0x8B53..=0x8B55 | 0x8DC6..=0x8DC8 | 0x8B56..=0x8B59 => ValueKind::Int,
            _ => ValueKind::Float,
        }
    }

    /// The kind of the shader input `slot`, `decl` its declaration (an
    /// attribute's or a varying's, by its GL type).
    pub fn of_input(slot: IoSlot, decl: Option<&IoDecl<'_>>) -> ValueKind {
        match slot {
            IoSlot::Attrib(_) | IoSlot::Varying(_) => match decl.map(|d| d.gl_type) {
                Some(0x1404 | 0x1405 | 0x8B53..=0x8B55 | 0x8DC6..=0x8DC8) => ValueKind::Int,
                _ => ValueKind::Float,
            },
            IoSlot::VertexId | IoSlot::InstanceId => ValueKind::Int,
            IoSlot::FrontFacing => ValueKind::Bool,
            IoSlot::FragCoord
            | IoSlot::PointCoord
            | IoSlot::Position
            | IoSlot::PointSize
            | IoSlot::FragColor(_)
            | IoSlot::FragDepth => ValueKind::Float,
        }
    }
}

impl AluOp {
    /// The kind of value this operation makes, `src` its sources' kinds
    /// (those past [`AluOp::arity`] are not read).
    ///
    /// No wildcard arm: a new opcode does not compile until it is given a
    /// kind here.
    pub fn result_kind(self, src: [ValueKind; 3]) -> ValueKind {
        use AluOp::*;
        match self {
            Fadd | Fmul | Ffma | Fmin | Fmax | Fneg | Fabs | Fsign | Frcp | Frsq | Fsqrt | Fexp2 | Flog2 | Fsin
            | Fcos | Ffloor | Fceil | Ftrunc | Ffract | Fddx | Fddy | Fdot2 | Fdot3 | Fdot4 | B2f | I2f | U2f => {
                ValueKind::Float
            }
            Flt | Fle | Feq | Fne | Ilt | Ile | Ieq | Ine | Ult | Ule | F2b | I2b | Bnot | Bany | Ball => {
                ValueKind::Bool
            }
            Iadd | Imul | Idiv | Imod | Ineg | Ishl | Ishr | Udiv | Umod | Ushr | Imin | Imax | Umin | Umax | Inot
            | B2i | F2i | F2u => ValueKind::Int,
            /* `&&`, `||`, `^^` when both sides are bools; otherwise int
             * bits (an int's, or a float's in the pack built-ins). The
             * lowering never mixes a bool with a non-bool here (sema gives
             * `&&` two bools, `&` two integers), so "both" and "either"
             * agree on every module it makes; the corpus test asserts that
             * (precision.rs `every_value_of_the_corpus_has_its_kind_s_class`) */
            Iand | Ior | Ixor => {
                if src[0] == ValueKind::Bool && src[1] == ValueKind::Bool {
                    ValueKind::Bool
                } else {
                    ValueKind::Int
                }
            }
            /* the sides' kind; sides of two kinds (unpackHalf2x16 selects
             * a float or a float's bits made by integer operations) are
             * bits: Int */
            Bcsel => {
                if src[1] == src[2] {
                    src[1]
                } else {
                    ValueKind::Int
                }
            }
        }
    }
}

/// One instruction. Every arithmetic operation is component-wise.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    /// Four float lanes, as raw bits so that the type stays `Eq`.
    ConstF32([u32; 4]),
    ConstI32([i32; 4]),
    ConstBool([bool; 4]),
    /// `AluOp` over its sources; unused source slots are ignored, per
    /// [`AluOp::arity`].
    Alu(AluOp, [Src; 3]),
    /// `comps` dwords of the stage's uniform block, starting at `dword_off`.
    LoadUniform {
        dword_off: u16,
        comps: u8,
    },
    /// A dynamically indexed uniform: element `index` of an array of `len`
    /// elements `stride_dw` dwords apart, starting at `base_dw`.
    ///
    /// The index is clamped to `[0, len)`. ES 2.0 leaves an out-of-range index
    /// undefined, and reading elsewhere in the constant file — where another
    /// shader's uniforms or a sampler's properties sit — is not an acceptable
    /// "undefined".
    LoadUniformIdx {
        base_dw: u16,
        stride_dw: u16,
        len: u16,
        index: Src,
        comps: u8,
    },
    /// Read a shader input.
    LoadInput {
        slot: IoSlot,
        comps: u8,
    },
    /// Write a shader output.
    StoreOutput {
        slot: IoSlot,
        src: Src,
    },
    /// Read a slot; `index` for an array.
    LoadLocal {
        local: LocalId,
        index: Option<Src>,
        comps: u8,
    },
    /// Write a slot, under a write mask (bit 0 = x ... bit 3 = w).
    StoreLocal {
        local: LocalId,
        index: Option<Src>,
        src: Src,
        write_mask: u8,
    },
    /// Sample a texture (ir.md, "Textures").
    ///
    /// `coord` lanes: D2 xy; D3 and Cube xyz; D2Array xy and the layer in z,
    /// a float the back end rounds and clamps (ES 3.00 section 8.8). A
    /// shadow reference follows in z for D2 and in w for Cube and D2Array.
    /// `proj` (D2 and D3 only) puts the divisor in w, always. A `Fetch`
    /// coordinate is integer lanes of the base width.
    ///
    /// The value is four lanes of `ret` (F32, I32 or U32), or one F32 lane
    /// for a shadow look-up. `offset` is a constant, never on a Cube.
    Tex {
        dim: TexDim,
        shadow: bool,
        proj: bool,
        ret: ScalarType,
        sampler: u8,
        coord: Src,
        lod: TexLod,
        offset: Option<[i8; 3]>,
    },
    /// `textureSize(s, lod)`: an int vector, two lanes for D2 and Cube and
    /// three for D3 and D2Array. `lod` is one int lane.
    TexSize {
        sampler: u8,
        dim: TexDim,
        lod: Src,
    },
    /// `discard`; fragment only.
    Discard,
}

/// A run of [`Node`]s: `nodes[first .. first + len]`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Range {
    pub first: u32,
    pub len: u32,
}

impl Range {
    pub const EMPTY: Range = Range { first: 0, len: 0 };
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// The structure the parser kept: a tree, not a control-flow graph.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Node {
    Instr(InstrId),
    If {
        cond: Src,
        then_: Range,
        else_: Range,
    },
    Loop {
        body: Range,
        /// The loop is a GLSL `do B while (c)`. Its body already ends in
        /// the test, so the flag changes nothing in how the loop runs; it
        /// is Mesa's `ir_loop::do_while` (ast_to_hir.cpp:7418-7421, made
        /// `nir_loop::do_while` at glsl_to_nir.cpp:793), which
        /// `nir_opt_loop` reads (nir_opt_loop.c:366-368: such a loop has
        /// its initial break not peeled). The Mali shader NIR carries it
        /// (docs/notes/mali-shader-nir.md, section 4.7); no walk reads it.
        do_while: bool,
    },
    Break,
    Continue,
    /// `return` from `main`: its last node; with [`Module::origin`] also
    /// where the source has one, last in its branch, its block or its
    /// loop's body, which the Mali shader NIR lowers as Mesa does (nir/
    /// from_ir/cf.rs `lower_returns`). Without it the front end writes such
    /// a return as branches and a flag of its own (lower.rs `lower_run`).
    Return,
}

impl Op {
    /// The kind of value this instruction makes ([`ValueKind`]). `src`
    /// gives an earlier value's kind, `local` a slot's, `input` an input's
    /// and `uniform` the kind of the uniform-block dword it is given. The
    /// one place the kind is decided, for the front end that records
    /// [`Prec`] and for whatever checks it ([`Module::value_kind`]).
    pub fn value_kind(
        &self,
        src: impl Fn(ValueId) -> ValueKind,
        local: impl Fn(LocalId) -> ValueKind,
        input: impl Fn(IoSlot) -> ValueKind,
        uniform: impl Fn(u16) -> ValueKind,
    ) -> ValueKind {
        match *self {
            Op::ConstF32(_) => ValueKind::Float,
            Op::ConstI32(_) => ValueKind::Int,
            Op::ConstBool(_) => ValueKind::Bool,
            Op::Alu(a, s) => {
                let n = a.arity();
                let k = |i: usize| if i < n { src(s[i].val) } else { ValueKind::Void };
                a.result_kind([k(0), k(1), k(2)])
            }
            Op::LoadUniform { dword_off, .. } => uniform(dword_off),
            Op::LoadUniformIdx { base_dw, .. } => uniform(base_dw),
            Op::LoadInput { slot, .. } => input(slot),
            Op::LoadLocal { local: l, .. } => local(l),
            Op::Tex { ret, .. } => ValueKind::of_scalar(ret),
            Op::TexSize { .. } => ValueKind::Int,
            Op::StoreOutput { .. } | Op::StoreLocal { .. } | Op::Discard => ValueKind::Void,
        }
    }

    /// The component count this instruction's own fields STATE, or `None`
    /// when they state none.
    ///
    /// The `Load*` ops and `Tex` carry the count they read, and the two
    /// kinds of ALU that REDUCE produce one lane whatever they read. An
    /// ordinary `Alu` states nothing: its width is the checker's type, which
    /// only the front end has, and which it records in [`Module::comps`].
    ///
    /// This is the same rule the lowering uses when it fills that table, and
    /// it lives here so there is one copy of it.
    pub const fn stated_comps(&self) -> Option<u8> {
        match *self {
            Op::LoadUniform { comps, .. }
            | Op::LoadUniformIdx { comps, .. }
            | Op::LoadInput { comps, .. }
            | Op::LoadLocal { comps, .. } => Some(comps),
            Op::Tex { shadow: true, .. } => Some(1),
            Op::Tex { .. } | Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) => Some(4),
            Op::TexSize { dim: TexDim::D2 | TexDim::Cube, .. } => Some(2),
            Op::TexSize { .. } => Some(3),
            Op::Alu(op, _) if op.result_comps(4) == 1 => Some(1),
            _ => None,
        }
    }

    /// One of GLSL ES 1.00's five look-ups as an `Op::Tex`: the inverse of
    /// [`Op::es100_tex`]. `extra` is the bias or the level for the two forms
    /// that take one, and ignored otherwise.
    pub const fn es100(kind: Es100Tex, sampler: u8, coord: Src, extra: Option<Src>) -> Op {
        let (dim, proj, lod) = match (kind, extra) {
            (Es100Tex::Tex2DBias, Some(b)) => (TexDim::D2, false, TexLod::Bias(b)),
            (Es100Tex::Tex2DLod, Some(l)) => (TexDim::D2, false, TexLod::Lod(l)),
            (Es100Tex::Tex2DProj, _) => (TexDim::D2, true, TexLod::Implicit),
            (Es100Tex::TexCube, _) => (TexDim::Cube, false, TexLod::Implicit),
            _ => (TexDim::D2, false, TexLod::Implicit),
        };
        Op::Tex { dim, shadow: false, proj, ret: ScalarType::F32, sampler, coord, lod, offset: None }
    }

    /// An `Op::Tex` that is one of GLSL ES 1.00's five look-ups, as that
    /// shape and its bias or level (`None` for the forms that take neither).
    /// `None` for every other operation and every other look-up.
    pub const fn es100_tex(&self) -> Option<(Es100Tex, Option<Src>)> {
        let Op::Tex { dim, shadow: false, proj, ret: ScalarType::F32, lod, offset: None, .. } = *self else {
            return None;
        };
        Some(match (dim, proj, lod) {
            (TexDim::D2, false, TexLod::Implicit) => (Es100Tex::Tex2D, None),
            (TexDim::D2, false, TexLod::Bias(b)) => (Es100Tex::Tex2DBias, Some(b)),
            (TexDim::D2, false, TexLod::Lod(l)) => (Es100Tex::Tex2DLod, Some(l)),
            (TexDim::D2, true, TexLod::Implicit) => (Es100Tex::Tex2DProj, None),
            (TexDim::Cube, false, TexLod::Implicit) => (Es100Tex::TexCube, None),
            _ => return None,
        })
    }

    /// Call `f` with every source this operation reads, of every kind.
    ///
    /// Exhaustive on purpose -- no wildcard arm -- so an operation added
    /// later cannot be missed by a pass that counts uses. A count that
    /// missed one read gave a value to a store as if it had no other reader
    /// (select.rs `uses_of`, 2026-09-24). An `If` node's condition is a read
    /// too, and lives in the node tree, not here.
    pub fn for_each_src(&self, mut f: impl FnMut(Src)) {
        match *self {
            Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) => {}
            Op::Alu(o, srcs) => srcs[..o.arity()].iter().for_each(|s| f(*s)),
            Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::Discard => {}
            Op::LoadUniformIdx { index, .. } => f(index),
            Op::StoreOutput { src, .. } => f(src),
            Op::LoadLocal { index, .. } => index.into_iter().for_each(&mut f),
            Op::StoreLocal { index, src, .. } => {
                index.into_iter().for_each(&mut f);
                f(src);
            }
            Op::Tex { .. } | Op::TexSize { .. } => {
                let (srcs, n) = self.tex_srcs();
                srcs[..n].iter().flatten().for_each(|s| f(*s));
            }
        }
    }

    /// Every source a texture operation reads -- the coordinate and the
    /// level's operands -- for the passes that walk uses. Empty for any
    /// other operation.
    pub fn tex_srcs(&self) -> ([Option<Src>; 4], usize) {
        let id = |v: ValueId| Some(Src::id(v));
        match *self {
            Op::Tex { coord, lod, .. } => match lod {
                TexLod::Implicit => ([Some(coord), None, None, None], 1),
                TexLod::Bias(x) | TexLod::Lod(x) | TexLod::Fetch(x) => ([Some(coord), Some(x), None, None], 2),
                TexLod::Grad { ddx, ddy } => ([Some(coord), id(ddx), id(ddy), None], 3),
            },
            Op::TexSize { lod, .. } => ([Some(lod), None, None, None], 1),
            _ => ([None; 4], 0),
        }
    }
}

/// Interpolation of a fragment input (`ShcVarying::interp`).
pub const INTERP_SMOOTH: u8 = 0;
/// See [`INTERP_SMOOTH`].
pub const INTERP_NOPERSPECTIVE: u8 = 1;
/// See [`INTERP_SMOOTH`].
pub const INTERP_FLAT: u8 = 2;
/// `centroid` (ES 3.00): smooth, sampled at the centroid. A back end without
/// the distinction treats it as [`INTERP_SMOOTH`] and says so.
pub const INTERP_CENTROID: u8 = 3;

/// What a declared input or output is, for reflection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IoKind {
    Attribute,
    Varying,
    Position,
    PointSize,
    Colour,
    Depth,
}

/// How a declared input or output is `invariant` (GLSL ES 1.00 section
/// 4.6.1).
///
/// The two ways are kept apart because Mesa 26.2.1 does not treat them
/// alike: it applies `#pragma STDGL invariant(all)` where it applies a
/// declaration's qualifiers (ast_to_hir.cpp:4415-4418), which a built-in
/// variable never passes, so `gl_Position` and `gl_FragColor` are not
/// invariant there under the pragma alone. A back end that gives Mesa's
/// bytes reads the difference; one that follows the specification reads
/// [`IoDecl::is_invariant`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Invariance {
    /// Not invariant.
    No,
    /// The shader names the variable: `invariant gl_Position;`,
    /// `invariant varying ...`, `invariant v;` after `varying v;`.
    Declared,
    /// Only through `#pragma STDGL invariant(all)`, which section 4.6.1
    /// gives to every output.
    Pragma,
}

/// One declared shader input or output: the reflection beside the IR.
#[derive(Clone, Copy, Debug)]
pub struct IoDecl<'a> {
    pub name: &'a str,
    pub kind: IoKind,
    /// The location of an attribute or varying; ignored for the built-ins.
    pub location: u8,
    /// 1..4.
    pub components: u8,
    /// [`INTERP_SMOOTH`] and friends. Fragment inputs only.
    pub interp: u8,
    /// The GL enum (`GL_FLOAT_VEC4`, ...), as `ShcAttrib::gl_type` holds it.
    pub gl_type: u16,
    /// Whether the variable is `invariant` (GLSL ES 1.00 section 4.6.1),
    /// and by which of the two ways. On an output it asks every program
    /// that computes the value by the same expression from the same inputs
    /// for the same bits, so a back end must not let what ELSE the program
    /// computes change how it evaluates the value: no contraction of a
    /// product and its sum into one fused operation on the way to it
    /// (`powervr/prepare.rs` `fusion_pairs`). Recorded on inputs as
    /// declared, where nothing reads it.
    pub invariant: Invariance,
    /// The declared precision's class (docs/notes/mali-precision.md A.2):
    /// Medium for a mediump or lowp float, High for a highp one, None for
    /// an int. Recorded by the front end for the back end that lowers
    /// precision (a bare read of a mediump varying records High, so the
    /// read alone does not say it); [`Prec::None`] in a hand-built module.
    pub prec: Prec,
    /// The precision qualifier the declaration has, lowp kept apart from
    /// mediump: what Mesa's NIR prints on the variable. Only the Mali's
    /// shader NIR reads it; [`GlslPrecision::None`] in a hand-built module.
    pub precision: GlslPrecision,
    /// The variable is an array, this declaration one of its elements (or
    /// a column of one): an array of one element has one declaration, as a
    /// variable that is no array has. Only the Mali's shader NIR reads it.
    pub array: bool,
}

/// The precision qualifier of a declaration, as Mesa 26.2.1 keeps it on
/// the variable (`enum glsl_precision`, glsl_types.h:284-289; `ir_variable::data.
/// precision`, which glsl_to_nir.cpp:468 copies to the `nir_variable`):
/// the one written, else the default in force for the type
/// (`select_gles_precision`, ast_to_hir.cpp:2764-2800, called at :4222-4225),
/// else none (a bool, a struct). The built-ins have their own
/// (builtin_variables.cpp). The numbers are Mesa's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum GlslPrecision {
    #[default]
    None = 0,
    High = 1,
    Medium = 2,
    Low = 3,
}

impl IoDecl<'_> {
    /// Whether section 4.6.1 makes the variable invariant, by either way.
    pub fn is_invariant(&self) -> bool {
        self.invariant != Invariance::No
    }

    /// The slot the IR's loads or stores of this declaration name.
    pub fn slot(&self) -> IoSlot {
        match self.kind {
            IoKind::Attribute => IoSlot::Attrib(self.location),
            IoKind::Varying => IoSlot::Varying(self.location),
            IoKind::Position => IoSlot::Position,
            IoKind::PointSize => IoSlot::PointSize,
            IoKind::Colour => IoSlot::FragColor(self.location),
            IoKind::Depth => IoSlot::FragDepth,
        }
    }
}

/// One uniform addressable by name: the source-level half of
/// [`ShcUniform`](crate::shaderc::ShcUniform).
#[derive(Clone, Copy, Debug)]
pub struct UniformDecl<'a> {
    pub name: &'a str,
    /// Dword offset in the stage's uniform block, or
    /// [`SHC_UNIFORM_NO_BLOCK`](crate::shaderc::SHC_UNIFORM_NO_BLOCK) for a
    /// sampler, which lives in a descriptor rather than in the block.
    pub dword_off: u16,
    pub dwords: u16,
    pub gl_type: u16,
    /// The elements of an array, 1 for anything else ([`Self::is_array`]).
    pub array_len: u16,
    /// Samplers: the texture unit this binding names.
    pub binding: u8,
    /// Elements per outer index of a flattened array-of-structs member
    /// (0 = 1).
    pub inner: u8,
    /// Samplers: whether the program statically references this one.
    ///
    /// The offline path drops declared-but-unused samplers using the
    /// compiler's post-dead-code list; the front end can only answer
    /// "statically referenced". So it reports every declared sampler with this
    /// flag and the back end applies the filter — neither side pretending the
    /// two questions are the same (`ir.md`, "One known asymmetry").
    pub statically_used: bool,
    /// The declaration is an array, whatever its length: `array_len` is 1
    /// for `float f[1]` and for `float f`.
    pub is_array: bool,
}

/// The name of the local that holds a matrix constructor, or a call's
/// result, that a product reads (lower.rs `constructed_operand`): a
/// temporary of GLSL's, with no precision qualifier. No source variable can
/// have it.
pub const MATRIX_OPERAND: &str = "mat_ctor@";

/// The name of the local that holds a matrix constructor's computed
/// argument (lower.rs `matrix_of_computed`): GLSL's `mat_ctor_vec`, a
/// temporary with no precision qualifier. No source variable can have it.
pub const MATRIX_ARG: &str = "mat_ctor_vec@";

/// The name of the local that holds the computed scalar of a matrix
/// operation (lower.rs `matrix_scalar`): GLSL's `mat_op_to_vec`, as
/// [`MATRIX_OPERAND`] a temporary of no source name.
pub const MATRIX_SCALAR: &str = "mat_op_to_vec@";

/// The name of a variable of a matrix built-in's body (lower.rs
/// matrix_builtins.rs): a temporary of GLSL's with no precision qualifier.
/// No source variable can have it.
pub const BUILTIN_LOCAL: &str = "builtin@";

/// A slot values cross control flow through, instead of a phi node.
#[derive(Clone, Copy, Debug)]
pub struct VarDecl<'a> {
    /// The GLSL name, for diagnostics only; `""` for a compiler temporary.
    pub name: &'a str,
    pub ty: Type,
    /// 1 for a scalar slot; the element count for an array.
    pub array_len: u16,
}

/// GLSL ES precision lowering's verdict for one value (Mesa 26.2.1
/// `lower_precision.cpp`), recorded by the front end in [`Module::prec`]
/// and [`Module::local_prec`]. Only a back end that lowers precision reads
/// it (the Mali's, `docs/notes/mali-precision.md`); the instructions are
/// the same whatever it says.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Prec {
    /// Not recorded, or a value with no float or bool width (an int, a
    /// store).
    #[default]
    None,
    /// Computed, or stored, at full width.
    High,
    /// Inside a tree Mesa computes at 16 bits before NIR's folds (a
    /// lowered tree, a lowered built-in's body); for a local, stored at 16
    /// bits.
    Medium,
    /// No class is known: the module has no precision tables (a pass
    /// rebuilt it, [`Module::prec`]), or the front end had no class for
    /// the expression. A reader that lowers precision refuses it.
    Unknown,
}

/// What the front end's lowering lost of one value, recorded in
/// [`Module::origin`] for the Mali shader NIR (docs/notes/mali-shader-nir.md,
/// section 4.4). Mesa's GLSL front end keeps each of these as its own
/// operation until NIR; the IR has the same arithmetic in other words.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Origin {
    /// The operation the source wrote, or a value the front end made with
    /// no other meaning.
    #[default]
    Plain,
    /// This `Fadd` (an int's: `Iadd`) is `a - b` (GLSL's `ir_binop_sub`):
    /// `srcs[0]` is `a`, `srcs[1]` the `Fneg` (`Ineg`) of `b` the front
    /// end made for it.
    Sub,
    /// This `Fmul` is `a / b` (GLSL's `ir_binop_div`): `srcs[0]` is `a`,
    /// `srcs[1]` the `Frcp` of `b`, or, where `b` was a constant, its
    /// reciprocal folded by the front end. `literal` is then the divisor
    /// as the source had it: the constant before the reciprocal, an index
    /// into [`Module::origin_args`].
    Div { literal: Option<u32> },
    /// This `Ffma` or `Fmul` is a term of a matrix times a vector
    /// ([`MatOrder`]).
    MatVec,
    /// This `Fadd` is `++` or `--`: `srcs[1]` is the constant one, or
    /// its `Fneg`. GLSL adds or subtracts a scalar `1.0` (Mesa 26.2.1
    /// ast_to_hir.cpp:1358-1373, `constant_one_for_inc_dec`) where the IR
    /// has a constant as wide as the variable, and a post form read as a
    /// value first copies the variable (`_post_incdec_tmp`, :1107-1112).
    IncDec,
    /// This value is the result of a call to the built-in `id`; `args` is
    /// (first, count) in [`Module::origin_args`]: the value arguments in
    /// order, a matrix as its columns (a sampler is no value and is not
    /// listed). The values between the arguments and the result are the
    /// front end's expansion of the built-in. `width` is the type
    /// checker's width of the first value argument (its components, 1 to
    /// 4; a matrix's, its column's), which the argument's `Src` does not
    /// keep where a swizzle repeats a lane: a projective look-up's vec3
    /// `P` is read as `P.xyzz` (builtin_call.rs `texture`), the same
    /// read as a vec4 `P.xyzz`. 0 where the call records no argument.
    /// Bit `k` of `swizzled`: the source wrote value argument `k` as a
    /// swizzle of a vector (`v.xyz`), an `ir_swizzle` in Mesa's GLSL IR
    /// even where it reads every lane in order, which the IR's read of `v`
    /// does not show.
    Builtin { id: BuiltinId, args: (u32, u8), width: u8, swizzled: u8 },
    /// A value of a built-in's expansion short of its result (the values
    /// between the arguments and the [`Origin::Builtin`] one): the front
    /// end's own step, no operation of GLSL's. GLSL inlines the built-in's
    /// body instead (Mesa 26.2.1 lower_builtins.cpp:53-65, opt_function_inlining.cpp:102-125), so a reader
    /// that rebuilds the body from the arguments makes none of these, and
    /// a pass that rewrites GLSL's operations leaves them alone.
    Step,
    /// This `StoreLocal` is the initializer of a local variable's
    /// declaration (`float x = e;`), not an assignment; `konst`: the
    /// variable is `const`. GLSL keeps a declaration's initializer that is
    /// a constant expression as the variable's constant initializer too
    /// (Mesa 26.2.1 ast_to_hir.cpp:4904, stored at the top of the function
    /// before NIR), and a `const` variable's is the folded constant itself
    /// (:4841-4873). Recorded for a local declared in a function body only.
    Init { konst: bool },
    /// This `StoreLocal` is the initializer of a global's declaration (a
    /// variable declared outside `main`, [`Module::global_locals`]);
    /// `konst`: the global is `const`. In ES, ast_to_hir folds a global's
    /// initializer, which must be a constant expression, and assigns the
    /// constant (Mesa 26.2.1 ast_to_hir.cpp:4793-4873); the variable's
    /// constant initializer is the same constant (:4904), and a `const`
    /// global's constant value too (:4870), which GLSL reads where it
    /// folds. The IR stores the initializer's operations.
    GlobalInit { konst: bool },
    /// This `StoreLocal` or `StoreOutput` writes column `col` of an
    /// assignment to a whole matrix variable (`m = e`, `m += e`, the
    /// initializer of `mat3 m = e`). GLSL keeps it as one `ir_assignment`
    /// of the matrix (Mesa 26.2.1 ast_to_hir.cpp `do_assignment`), which
    /// the IR stores column by column; `rhs` is the form the source gave
    /// its right-hand side. Not recorded for a column, element or member
    /// written alone (`m[1] = v`, `s.m = a`). `konst`: the store is the
    /// initializer of a `const` matrix's declaration (`const mat2 k =
    /// ...`), as [`Origin::Init`]'s and [`Origin::GlobalInit`]'s: GLSL
    /// lowers such a variable's stores and reads to 16 bits when it is
    /// mediump or lowp, while the front end stores it at 32.
    Column { col: u8, rhs: MatRhs, konst: bool },
    /// This read of a variable (`LoadUniform`, `LoadInput`, `LoadLocal`)
    /// is the vector of `v[k]`, `k` a constant: GLSL's `vector_extract`
    /// (Mesa 26.2.1 lower_vector_derefs.cpp), which glsl_to_nir builds
    /// apart from the swizzle `v.x` the IR also reads it as. The reader's
    /// swizzle names the lane. Not recorded for an index into a value
    /// that is no variable's read (`(a + b)[1]`).
    Element,
    /// This read of a variable is the value of an assignment used as an
    /// expression (`res = in0 *= in1`): GLSL assigns the right-hand side
    /// to a temporary `assignment_tmp`, the temporary to the variable, and
    /// reads the temporary (`do_assignment`, Mesa 26.2.1 ast_to_hir.cpp
    /// :1074-1093); the IR reads the variable again.
    AssignValue,
    /// This `Bcsel` is the source's `c ? a : b` with no side effect in
    /// either operand. GLSL makes it an `if` that stores the chosen operand
    /// in `conditional_tmp` (Mesa 26.2.1 ast_to_hir.cpp:1985-2010), each
    /// operand evaluated in its branch; the IR evaluates both and selects.
    /// `lanes` is its type's width, which `comps` and `lanes` of the
    /// value do not record.
    Select { lanes: u8 },
    /// This store is of a `for` loop's step or a `do`-`while` loop's test
    /// (`++i < n`), or of the copy of either the front end makes before a
    /// `continue`. GLSL keeps both in the loop's continue instructions
    /// (Mesa 26.2.1 ast_to_hir.cpp:7402-7403, :7417-7419), apart from its
    /// body; the IR has them at the end of the body.
    LoopStep,
    /// This constant, which nothing reads, is the place of a `return`, ahead
    /// of its [`Node::Return`] (which the last one of a body goes without): a node has no value number, and a
    /// reader tells by the numbers which call's body an item is in (from_ir/
    /// cf.rs `group_calls`).
    Return,
    /// This `Bcsel` is one of the selects the front end makes of a
    /// run-time index (`a[i]`, `s[i].f`, `m[i]`): each element read, then
    /// `ieq(i, k)` and a `Bcsel` per element but the last (lower.rs
    /// `select_among`). GLSL dereferences the one element instead
    /// (`ir_dereference_array` of a variable index, Mesa 26.2.1
    /// glsl_to_nir.cpp:2916-2929).
    Index,
    /// This `Bcsel` is one of the front end's per-element selects of a
    /// write at a run-time index (`a[i] = v`): each element read, then
    /// `ieq(i, k)`, `bcsel(eq, v, old)` and its store (lower.rs
    /// `store_among`). GLSL stores `v` to the one element instead, its
    /// left-hand side (the index's read first) before `v`
    /// (glsl_to_nir.cpp:1918-1919, :2916-2929).
    IndexStore,
    /// This `Bcsel` is the front end's write of one lane of a vector at a
    /// run-time index (`v[i] = x`): `bcsel(ieq(i, (0, 1, 2, 3)), x, v)`
    /// and its store (lower.rs, the lane write of `assign`). GLSL makes
    /// the same select: `lower_vector_derefs` turns the assignment into
    /// `v = vector_insert(v, x, i)` (Mesa 26.2.1
    /// lower_vector_derefs.cpp:129-134) and glsl_to_nir builds it with
    /// `nir_vector_insert` (glsl_to_nir.cpp:2564-2565),
    /// `nir_bcsel(nir_ieq(i, (0, 1, ..)), x, v)` (nir_builder.h:1010-1038).
    LaneStore,
    /// This `StoreLocal` is the front end's zero of the result slot of an
    /// inlined function with a path that ends without a `return` (lower.rs
    /// `inline_with_slot`; GLSL ES 1.00 section 6.1 leaves the value
    /// undefined). GLSL makes no assignment: glsl_to_nir's `return_tmp`
    /// stays unwritten on that path, which `nir_lower_vars_to_ssa` reads
    /// as an undefined value.
    NoReturn,
    /// This `StoreLocal` writes slot `slot` (counted from 0 in the order
    /// stored) of an assignment to a whole structure (`s = t`, `s =
    /// S(a, b)`, the initializer of `S s = ...`, `t.s = ...`). GLSL keeps
    /// it as one `ir_assignment` of the structure (a copy, or the copy of
    /// a constructor's `record_ctor`, ast_function.cpp:1965-1992), which
    /// the IR stores slot by slot; `rhs` is the form the source gave its
    /// right-hand side. `konst`: the store is the initializer of a `const`
    /// local structure's declaration (`const S s = S(..)`), whose value is
    /// the variable's constant value (Mesa 26.2.1 ast_to_hir.cpp
    /// :4841-4873), which GLSL reads where it folds, as
    /// [`Origin::Init`]'s `konst`.
    Whole { slot: u8, rhs: MatRhs, konst: bool },
    /// This value is the argument of a constructor of one argument that
    /// the IR keeps as the argument itself or a swizzle of it (`float(x)`,
    /// `vec3(v4)`, `vec4(s)`; lower.rs `convert`), and the argument is a
    /// constant expression that is no literal (`float(k)`, `k` a `const`).
    /// GLSL evaluates such a constructor to a constant (Mesa 26.2.1
    /// ast_function.cpp:2442-2453). `lost`: the value had an origin of its
    /// own the table no longer holds (`MatVec`, `IncDec`; a division is
    /// [`Origin::CtorDiv`]), so a reader that evaluates it refuses it.
    CtorArg { lost: bool },
    /// [`Origin::CtorArg`] of a value that is `a / b` ([`Origin::Div`],
    /// whose `literal` this keeps): `vec2(1.0 / 6.0, 1.0 / 3.0)`. GLSL
    /// evaluates the division where it evaluates the constructor
    /// (ast_function.cpp:2442-2453), a float division
    /// (ir_expression_operation.py, `ir_binop_div`), so a reader that
    /// evaluates it divides `a` by the divisor as the source had it.
    CtorDiv { literal: Option<u32> },
    /// This read of a variable is the value of `x++` or `x--` (the
    /// variable before the step): GLSL first copies the variable to a
    /// temporary `_post_incdec_tmp` and reads the copy (Mesa 26.2.1
    /// ast_to_hir.cpp:2058, `get_lvalue_copy` :1104-1118); the IR reads the
    /// variable before its store. (`++x` read as a value is
    /// [`Origin::AssignValue`] on the read after the store.)
    PostCopy,
    /// This `ConstI32` is a read of a built-in constant (`gl_MaxDrawBuffers`,
    /// ES 1.00 section 7.4), a constant of its own (lower.rs
    /// `builtin_constant`). GLSL reads a `const` variable of the driver's
    /// limit (Mesa 26.2.1 builtin_variables.cpp `add_const`), which
    /// constant folding resolves later. `id`: [`Origin::builtin_constant_name`].
    BuiltinConstant { id: u8 },
    /// This `StoreLocal` writes the element of an array local at an index
    /// the front end folded to a constant (lower.rs `plan_indices`): `a[i++]
    /// = x` where `i` is known. GLSL indexes the element at run time by the
    /// index's value: it copies `i` to `_post_incdec_tmp` before the step
    /// (Mesa 26.2.1 ast_to_hir.cpp:1104-1118) and dereferences the element
    /// by the copy's read (glsl_to_nir.cpp:2916-2929). `arg`: the place in
    /// [`Module::origin_args`] of the step's read of `i`, the value copied.
    FoldedIndex { arg: u32 },
    /// This read of a variable (`LoadInput`, `LoadLocal`, `LoadUniform`)
    /// is a column of a whole matrix given as an argument of a scalar or
    /// vector constructor (`vec4(m)`, lower.rs `assemble_with_matrices`).
    /// GLSL first assigns the matrix to a temporary `matrix_tmp` and reads
    /// that temporary's columns (Mesa 26.2.1 ast_function.cpp:2342-2365);
    /// the IR reads the variable's columns, as it does for `vec4(m[0],
    /// m[1])`, which reads no temporary.
    MatrixArg,
    /// This `ConstBool` is no value of the shader: nothing reads it. It
    /// marks where the inlined body of a function with an early `return`
    /// starts or ends among the nodes (lower.rs `mark_body_edge`), which
    /// the values alone do not say: a `return`, or an `if` or loop of
    /// jumps alone, holds no instruction. The Mali shader NIR removes it
    /// once it has the call's body (nir/from_ir/cf.rs `group_calls`).
    BodyEdge,
}

/// The built-in constants [`Origin::BuiltinConstant`] names, ES 1.00's then
/// ES 3.00's own.
const BUILTIN_CONSTANT_NAMES: [&str; 13] = [
    "gl_MaxVertexAttribs",
    "gl_MaxVertexUniformVectors",
    "gl_MaxVaryingVectors",
    "gl_MaxVertexTextureImageUnits",
    "gl_MaxCombinedTextureImageUnits",
    "gl_MaxTextureImageUnits",
    "gl_MaxFragmentUniformVectors",
    "gl_MaxDrawBuffers",
    "gl_MaxVertexOutputVectors",
    "gl_MaxFragmentInputVectors",
    "gl_MinProgramTexelOffset",
    "gl_MaxProgramTexelOffset",
    "gl_MaxDualSourceDrawBuffersEXT",
];

impl Origin {
    /// The `id` of [`Origin::BuiltinConstant`] for the constant `name`.
    pub fn builtin_constant_id(name: &str) -> Option<u8> {
        BUILTIN_CONSTANT_NAMES.iter().position(|n| *n == name).map(|i| i as u8)
    }

    /// The name of the built-in constant [`Origin::BuiltinConstant`] `id`.
    pub fn builtin_constant_name(id: u8) -> Option<&'static str> {
        BUILTIN_CONSTANT_NAMES.get(usize::from(id)).copied()
    }
}

/// One entry of [`Module::aggregates`]: the GLSL type of a local of
/// several slots of the source, which the IR keeps as one local per slot
/// under the declaration's name (lower.rs `alloc_var`): an array (each
/// element's slots in turn), a structure (each field's slots in
/// declaration order), or an array of either. GLSL keeps one variable of
/// that type, and so does glsl_to_nir.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aggregate<'a> {
    /// A declaration: its first slot, and its type (the index of the entry
    /// that describes it).
    Decl { first: LocalId, ty: u16 },
    /// The declaration from `first` is an argument's temporary
    /// (lower/argument_temporary.rs), GLSL's own variable and none of the
    /// source's: no candidate of tree grafting unless a constructor fills
    /// it.
    Temporary { first: LocalId },
    /// `len` elements of the type at entry `elem`.
    Array { len: u16, elem: u16 },
    /// A structure named `name`; its fields are the `fields` entries right
    /// after this one, in declaration order.
    Struct { name: &'a str, fields: u8 },
    /// A field of the structure before it: its name and type (an entry).
    Field { name: &'a str, ty: u16 },
    /// A scalar or vector of the slot type `ty`, or a matrix of `cols`
    /// columns of it (one slot per column); `word` is the precision
    /// qualifier Mesa gives it: a field's own, or the default in force
    /// where its structure was declared (ast_to_hir.cpp
    /// `select_gles_precision`), else the declaration's.
    Leaf { ty: Type, cols: u8, word: GlslPrecision },
}

/// The right-hand side of a matrix assignment ([`Origin::Column`]), as the
/// source wrote it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MatRhs {
    /// A variable's name (`m = a`): GLSL copies the variable
    /// (glsl_to_nir.cpp:1903-1913), or its value for a `const` one.
    Variable,
    /// A matrix constructor (`m = mat3(a, b, c)`).
    Constructor,
    /// Any other expression, or a compound assignment (`m += a` is
    /// `m = m + a`).
    Expression,
}

/// How the source read a value that an operation reads in one lane into
/// several, recorded in [`Module::splat`] beside [`Module::origin`]: the IR
/// keeps only the operand's swizzle (`v * u.z`, `v * vec4(u.z)` and
/// `v * u.zzzz` all read `u` as `zzzz`), and Mesa's GLSL front end builds
/// each differently (glsl_to_nir.cpp:2623-2628 makes a `mov` of each
/// `ir_swizzle`; nir_build_alu broadcasts a scalar operand,
/// nir_builder.c:115-120). The fact belongs to the read, not to the
/// value's operation, which may have an origin of its own (`v * dot(a, b)`,
/// `v / w.w`), so it is a table of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Splat {
    /// Not read in one lane into several by a form recorded here.
    #[default]
    None,
    /// A scalar operand the operation applies to every lane: `v * s`,
    /// `v * u.z`, a scalar argument of a built-in (`mix(a, b, k)`).
    Scalar,
    /// A constructor of one scalar, an `ir_swizzle` of it to the
    /// constructor's width (ast_function.cpp:1526-1530): `vec4(s)`,
    /// `vec4(u.z)`.
    Ctor,
    /// A swizzle that names one lane more than once: `u.zz`, `u.zzzz`.
    Swizzle,
    /// Read in fewer lanes by a constructor (`vec3(v4)`, `int(v2)`,
    /// `bool(v3)`): GLSL converts the whole value at its own width, then
    /// takes the lanes (Mesa 26.2.1 ast_function.cpp:2410-2470,
    /// `dereference_component`, or a vector's `vec_ctor` assigned them,
    /// :1503-1625); the IR takes the lanes first, as it does for
    /// `int(v2.x)` and `v4.xyz`.
    Narrow,
    /// Read in two of these forms, or through a swizzle of a swizzle: the
    /// reader cannot tell which read is which.
    Mixed,
    /// Read through a swizzle of a value the source already swizzled or
    /// narrowed (`v.wzyx.x`, `ivec4(a, b, c, d).tq.x`, `v4.xyz.x`): GLSL
    /// has an `ir_swizzle` of an `ir_swizzle`, which glsl_to_nir makes two
    /// `mov`s (glsl_to_nir.cpp:2623-2628); the IR composes them into one
    /// swizzle. Recorded whatever the lanes read, and it absorbs any other
    /// form a value is also read in. `lanes` is the inner swizzle, two
    /// bits a lane, of `n` lanes (the inner value's width); `n` is 0 where
    /// the value is read through inner swizzles the record does not hold.
    /// `mid`, of `mid_n` lanes, is the second inner swizzle of a swizzle of
    /// a swizzle of a swizzle (`c.zxwy.wzyx.zywx`, three `mov`s), as lanes
    /// of the value like `lanes` (the two swizzles composed); `mid_n` is 0
    /// where there is none. `form` is the other form the value is also
    /// read in ([`Splat::chain_form`]).
    Chain { lanes: u8, n: u8, form: u8, mid: u8, mid_n: u8 },
}

impl Splat {
    /// The inner swizzle of a [`Splat::Chain`]: its lanes and their
    /// number, or `None` for another form or an unknown inner swizzle.
    pub fn chain_lanes(self) -> Option<([u8; 4], u8)> {
        match self {
            Splat::Chain { lanes, n: n @ 1..=4, .. } => Some(([0, 1, 2, 3].map(|k| lanes >> (2 * k) & 3), n)),
            _ => None,
        }
    }

    /// The second inner swizzle of a [`Splat::Chain`] of three swizzles
    /// (`mid`, as lanes of the value), or `None` for a chain of two or
    /// another form.
    pub fn chain_mid(self) -> Option<([u8; 4], u8)> {
        match self {
            Splat::Chain { n: 1..=4, mid, mid_n: m @ 1..=4, .. } => Some(([0, 1, 2, 3].map(|k| mid >> (2 * k) & 3), m)),
            _ => None,
        }
    }

    /// The form other than a chain the value is read in: a chain's `form`,
    /// any other form itself.
    pub fn chain_form(self) -> Splat {
        match self {
            Splat::Chain { form, .. } => match form {
                1 => Splat::Scalar,
                2 => Splat::Ctor,
                3 => Splat::Swizzle,
                4 => Splat::Mixed,
                5 => Splat::Narrow,
                _ => Splat::None,
            },
            s => s,
        }
    }

    /// The `form` of [`Splat::Chain`] that holds the form `s` (no chain).
    pub fn form_code(s: Splat) -> u8 {
        match s {
            Splat::Scalar => 1,
            Splat::Ctor => 2,
            Splat::Swizzle => 3,
            Splat::Mixed => 4,
            Splat::Narrow => 5,
            _ => 0,
        }
    }
}

/// What Mesa 26.2.1's GLSL IR has left of one varying when the link starts
/// (`varying_use.rs`): `remove_dead_varyings_pre_linking`
/// (gl_nir_linker.c:1182-1191) keeps a varying a dereference names, and
/// the compile-time passes before it remove some of the source's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum VaryingUse {
    /// Not recorded: no varying, or a module built without the record.
    #[default]
    Unrecorded,
    /// A statement the link keeps names it.
    Used,
    /// None does: the link removes it.
    Unused,
    /// The scan stopped at this shape, which it does not follow.
    Refused(&'static str),
}

/// A property of a module's values held as the rows (value id, property) of
/// those where it is not the default, by value id: what a table of one entry
/// per value ([`Module::origin`], [`Module::splat`]) says, in less memory
/// when few values have a property.
#[derive(Clone, Copy, Debug)]
pub struct Sparse<'a, T> {
    /// How many values the table had: a list is in step with a module of as
    /// many instructions, as a table is.
    values: usize,
    rows: &'a [(u32, T)],
}

impl<'a, T: Copy + Default + PartialEq> Sparse<'a, T> {
    /// The list of no value: a module without one.
    pub const NONE: Sparse<'a, T> = Sparse { values: 0, rows: &[] };

    /// What `table` says, in `arena`; `None` when the list would take no
    /// less memory than the table.
    pub fn of(table: &[T], arena: &Arena<'a>) -> Result<Option<Sparse<'a, T>>, ArenaError> {
        let some = |x: &T| *x != T::default();
        let n = table.iter().filter(|x| some(x)).count();
        if n * size_of::<(u32, T)>() >= size_of_val(table) {
            return Ok(None);
        }
        let mut rows = AVec::with_capacity(arena, n)?;
        for (i, x) in table.iter().enumerate().filter(|(_, x)| some(x)) {
            rows.push(arena, (i as u32, *x))?;
        }
        Ok(Some(Sparse { values: table.len(), rows: rows.into_slice() }))
    }

    /// The rows, by value id.
    pub fn rows(&self) -> &'a [(u32, T)] {
        self.rows
    }

    /// The property of the value `id` of a module of `values` instructions;
    /// `None` when the list is not in step with it, or no such value.
    fn get(&self, id: ValueId, values: usize) -> Option<T> {
        if self.values != values || id.0 as usize >= values {
            return None;
        }
        Some(self.rows.binary_search_by_key(&id.0, |r| r.0).map_or(T::default(), |k| self.rows[k].1))
    }
}

/// A built-in function, by its index in the front end's tables
/// (`builtin_call::builtin_name`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BuiltinId(pub u8);

/// One call of a user-defined function the front end inlined, recorded in
/// [`Module::user_calls`] with [`Module::origin`] only. The IR keeps no
/// trace of the call: an `in` parameter the body never assigns is a name
/// for its argument's value, and the result is the value of the `return`.
/// Mesa keeps the call until `nir_inline_functions` (gl_nir_linker.c
/// :142-151) and makes variables of both (glsl_to_nir.cpp:1812-1890):
/// this is what the Mali shader NIR rebuilds them from.
///
/// The call's instructions are the values `start..end`, in this order:
/// the arguments' evaluation (with a nested call's whole record), from
/// `body` the inlined body, from `tail` the copy back of the `out` and
/// `inout` parameters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UserCall<'a> {
    pub start: u32,
    pub body: u32,
    pub tail: u32,
    pub end: u32,
    /// The parameters, in the signature's order.
    pub params: &'a [CallParam],
    /// The value of the body's final `return`, which the caller reads as
    /// the call's value; `None` for a `void` function.
    pub ret: Option<Src>,
    /// The function's return type (of a scalar or vector function).
    pub ret_ty: Type,
    /// The class of the function's return type ([`Prec`]).
    pub ret_prec: Prec,
    /// The class of the call's expression where the caller reads it
    /// ([`Prec`], as an instruction of it records).
    pub prec: Prec,
    /// A shape the record does not describe, by name: the IR has it in
    /// another form (a result slot, a copy back through an element).
    pub refused: Option<&'static str>,
    /// Where the body starts, ends and the call ends in the order of the
    /// front end's steps ([`CallRead::seq`]), which a position among the
    /// values alone does not give: a read of a parameter, the start of a
    /// body and the end of another call may all fall before one value.
    pub seq: [u32; 3],
    /// The body's reads of its [`CallParam::Value`] parameters, in order
    /// (a nested call's arguments' reads included).
    pub reads: &'a [CallRead],
    /// The locals the body declares (a nested call's included), `first..
    /// end` of [`Module::locals`]: each call's copy of the callee's
    /// variables, of the callee's names.
    pub locals: [u32; 2],
    /// A function with a `return` before its end: the local each `return`
    /// stores its value in (the front end's result slot), whose read at
    /// the body's end is [`UserCall::ret`]. Each `return` but the last is a
    /// [`Node::Return`] in the body.
    pub slot: Option<LocalId>,
    /// A function that returns a structure (ES 1.00) by one final
    /// `return`: the value's variables.
    pub ret_run: Option<RetRun>,
}

/// The variables of a [`UserCall`]'s structure value, each a run of
/// `slots` locals of the type its [`Aggregate::Decl`] records: the body's
/// `return` fills the run from `tmp` (glsl_to_nir's `return_tmp`), which is
/// copied whole to the run from `retval` (`<name>_retval`) after the copy
/// back of the parameters; the caller reads that one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RetRun {
    pub tmp: LocalId,
    pub retval: LocalId,
    pub slots: u8,
}

/// One read of a [`CallParam::Value`] parameter by the source: the front
/// end makes no instruction of it (the operations read the argument's
/// value), and Mesa a `load_deref` of the parameter's variable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallRead {
    /// The next value the front end made after the read.
    pub at: u32,
    /// The read's place in the front end's steps ([`UserCall::seq`]).
    pub seq: u32,
    /// The parameter, by its place in [`UserCall::params`].
    pub param: u8,
    /// The read's [`Prec`]: its expression's, as an instruction that
    /// read the variable would record.
    pub prec: Prec,
}

/// One parameter of a [`UserCall`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CallParam {
    /// An `in` parameter the body never assigns: its argument's value,
    /// which the body's operations read in its place, and its type. Each
    /// variable parameter's `word` is its precision qualifier, written or
    /// the default in force (glsl_to_nir's `param` keeps it).
    Value { src: Src, ty: Type, word: GlslPrecision },
    /// A parameter in a local of one slot; `out` and `inout` say how it
    /// is copied: `inout` stores the argument before the body and both
    /// copy it back to the argument's variable after it.
    Slot { local: LocalId, out: bool, inout: bool, word: GlslPrecision },
    /// A structure or an array parameter in `slots` locals from
    /// `first`, one variable of the type its [`Aggregate::Decl`] records:
    /// `in` and `inout` copy the argument's variable to it slot by slot
    /// before the body, `out` and `inout` copy it back after.
    Run { first: LocalId, slots: u16, out: bool, inout: bool, word: GlslPrecision },
    /// An `in` matrix parameter in `cols` locals from `first`,
    /// one per column, one variable `param` of the matrix type: the
    /// argument is copied to it whole before the body, its column stores
    /// an assignment to the whole matrix ([`Origin::Column`]).
    Matrix { first: LocalId, cols: u8, word: GlslPrecision },
    /// A sampler, bound to its uniform by name: no variable (glsl_to_nir
    /// .cpp:1830-1832).
    Sampler,
}

/// One stage's IR: what the front end hands the code generator.
///
/// Every field borrows the scratch arena of the compile that built it.
#[derive(Clone, Copy, Debug)]
pub struct Module<'a> {
    /// [`SHC_STAGE_VERTEX`](crate::shaderc::SHC_STAGE_VERTEX) or
    /// [`SHC_STAGE_FRAGMENT`](crate::shaderc::SHC_STAGE_FRAGMENT).
    pub stage: u32,
    /// Every instruction; `ValueId(i)` is what `instrs[i]` produced.
    pub instrs: &'a [Op],
    /// How many components each instruction's value has, indexed by the
    /// same `ValueId` as [`Module::instrs`].
    ///
    /// Read it through [`Module::comps_of`], never by indexing: this is a
    /// property map keyed by value id, not a second ordering of the
    /// program, and the one array whose ORDER means something is `nodes`.
    ///
    /// The front end knows the type at every node and the back ends do not,
    /// so recording it here is the difference between a width and an
    /// estimate. An empty table means an older or hand-built module; the
    /// accessor answers 4 there, which is what a back end assumed anyway.
    pub comps: &'a [u8],
    /// The exact width of each value, by the same `ValueId`, or 0 where
    /// the front end knows no exact width: what `comps` records, and also
    /// the widths the front end learned for the back end that lowers
    /// precision (docs/notes/mali-precision.md, D.1): every step of a
    /// built-in's expansion (one lane after a reduction), an increment's
    /// sum, a conversion. `comps` keeps 0 (unrecorded, read as 4) for
    /// those, the width every other back end was built against, so their
    /// code does not move. A step whose lanes all hold one scalar
    /// (`refract`'s `k`, `smoothstep`'s scalar edges) records 0: its
    /// width is neither the lanes it fills nor one. Read it through
    /// [`Module::lanes_of`]; the rule for passes that rebuild a module is
    /// [`Module::prec`]'s.
    pub lanes: &'a [u8],
    /// Every node of every block, in one array; a [`Range`] indexes it.
    pub nodes: &'a [Node],
    /// `main`'s body.
    pub body: Range,
    pub locals: &'a [VarDecl<'a>],
    /// How many of the first [`Module::locals`] are the shader's globals
    /// (a variable declared outside `main`) and their initializers'
    /// temporaries: the front end allocates them before `main`'s body
    /// (lower.rs `declare_globals`). GLSL's passes treat a global apart
    /// from a local (`do_tree_grafting` grafts no global,
    /// opt_tree_grafting.cpp:391-395); only the Mali back end reads it (the
    /// shader NIR, and the fragment walk's grafting, nir_fs/order.rs).
    pub global_locals: u16,
    /// Vertex attributes, or fragment inputs, in ascending location.
    pub inputs: &'a [IoDecl<'a>],
    /// Vertex outputs, or the fragment colour.
    pub outputs: &'a [IoDecl<'a>],
    /// Block members in declaration order, then the samplers. The order is
    /// load-bearing: `glGetActiveUniform` indices follow it.
    pub uniforms: &'a [UniformDecl<'a>],
    /// The stage's uniform block size, in dwords.
    pub uniform_dwords: u16,
    pub uses_discard: bool,
    pub uses_front_facing: bool,
    /// The body holds a user-defined function call, inlined. No back end
    /// needs it to compile the module; the Mali shader NIR refuses such a
    /// stage, because Mesa keeps the call's parameter and return variables
    /// until its first optimisation round and the inlined module cannot say
    /// where they were.
    pub inlined_calls: bool,
    /// The user-defined calls the front end inlined, in the order their
    /// bodies start ([`UserCall`]). Recorded with [`Module::origin`] only,
    /// empty otherwise; the values it names are the module's own, so a
    /// pass that renumbers them gives its module the rule of
    /// [`Module::prec`].
    pub user_calls: &'a [UserCall<'a>],
    /// The body reads a built-in constant (`gl_MaxTextureImageUnits`),
    /// which the IR has as the front end's integer. Mesa reads a `const`
    /// variable of its own driver's limit (builtin_variables.cpp
    /// `add_const`). Only the Mali shader NIR reads it, to refuse such a
    /// stage.
    pub reads_builtin_constant: bool,
    /// The front end took an array index that is no constant expression
    /// as the constant it knows (`int i = 4; a[i++] = x;`, lower.rs
    /// `plan_indices`). GLSL indexes such an element at run time, by the
    /// index's own read (Mesa 26.2.1 glsl_to_nir.cpp:2916-2929). Not set
    /// when every such index is one [`Origin::FoldedIndex`] records. Only
    /// the Mali shader NIR reads it, to refuse such a stage.
    pub folds_an_index: bool,
    /// The [`Prec`] of each instruction, by the same `ValueId` as
    /// [`Module::comps`]; for a `StoreOutput`, the output's declared
    /// precision. Read it through [`Module::prec_of`].
    ///
    /// The rule for every pass after the front end: the two tables
    /// describe `instrs` and `locals` exactly as the front end built them.
    /// A pass that renumbers, adds, removes or rewrites instructions, nodes
    /// or locals gives its module EMPTY tables (`prec: &[], local_prec:
    /// &[]`), unless it carries them along entry for entry (lodkey.rs's
    /// remap, lower.rs's `relocate` and `zero_varyings`, which replace one
    /// instruction by one of the same meaning). A module whose tables are
    /// not as long as `instrs` and `locals` has no precision
    /// ([`Module::has_prec`]), and every answer of [`Module::prec_of`] and
    /// [`Module::local_prec_of`] is then [`Prec::Unknown`]: a reader that
    /// lowers precision refuses it, and never indexes a stale table.
    pub prec: &'a [Prec],
    /// Whether each local is stored at 16 bits ([`Prec::Medium`]) or at
    /// full width, by [`LocalId`]. Read it through
    /// [`Module::local_prec_of`].
    pub local_prec: &'a [Prec],
    /// The [`Origin`] of each instruction, by the same `ValueId` as
    /// [`Module::comps`]. Read it through [`Module::origin_of`].
    ///
    /// Recorded only when the caller asks for it
    /// (`lower::compile_to_ir_with`): only the Mali shader NIR reads it,
    /// and no back end compiles from it. Empty otherwise, which costs the
    /// other compiles no scratch. The rule for passes that rebuild a
    /// module is [`Module::prec`]'s: an empty table, or one not as long as
    /// `instrs`, is unknown, and the reader refuses the stage.
    pub origin: &'a [Origin],
    /// [`Module::origin`] as a list, in its place: the Mali shader NIR's
    /// walk holds one (from_ir/mod.rs `translate_into`), so that the table
    /// does not lie under it. [`Sparse::NONE`] in every other module; no
    /// pass rebuilds a module that has one.
    pub origin_list: Sparse<'a, Origin>,
    /// The operands [`Origin::Div`] and [`Origin::Builtin`] name, in the
    /// order recorded.
    pub origin_args: &'a [Src],
    /// The [`Splat`] of each instruction's value, by the same `ValueId` as
    /// [`Module::origin`], recorded and kept with it (the same rule for a
    /// pass that rebuilds the module). Read it through
    /// [`Module::splat_of`].
    pub splat: &'a [Splat],
    /// [`Module::splat`] as a list, as [`Module::origin_list`] is.
    pub splat_list: Sparse<'a, Splat>,
    /// Whether Mesa's GLSL IR still names each varying when the link
    /// starts ([`VaryingUse`]), by index into the stage's varying side: a
    /// vertex shader's [`Module::outputs`], a fragment shader's
    /// [`Module::inputs`] (another declaration of those lists is
    /// [`VaryingUse::Unrecorded`]). Recorded with [`Module::origin`] only
    /// (`varying_use.rs`), empty otherwise; it describes the declarations,
    /// not the instructions, so a pass that rebuilds the instructions
    /// keeps it.
    pub varying_use: &'a [VaryingUse],
    /// The precision qualifier each local was declared with, by
    /// [`LocalId`]: Mesa's `ir_variable::data.precision`, which
    /// `select_gles_precision` gives a declaration (the qualifier written,
    /// else the default in force); [`GlslPrecision::None`] for a compiler
    /// temporary and a parameter. Recorded with [`Module::origin`] only,
    /// empty otherwise; read it through [`Module::local_word_of`]. A pass
    /// that rebuilds the locals gives its module the rule of
    /// [`Module::prec`].
    pub local_word: &'a [GlslPrecision],
    /// The precision qualifier each uniform was declared with, by index
    /// into [`Module::uniforms`] (as [`Module::local_word`] for a local;
    /// a struct's row has the struct variable's, none). Recorded with
    /// [`Module::origin`] only, empty otherwise; read it through
    /// [`Module::uniform_word_of`].
    pub uniform_word: &'a [GlslPrecision],
    /// The [`Prec`] of each instruction as Mesa's `lower_precision` gives
    /// it, by the same `ValueId` as [`Module::prec`], for the reader that
    /// builds Mesa's own NIR (the Mali shader NIR). It differs from
    /// [`Module::prec`] where that table records what the old Mali walk
    /// builds instead: the expansion of a lowered `pow`, `asin` or `acos`
    /// (one 32-bit NIR op there, a lowered built-in call in GLSL IR,
    /// lower_precision.cpp:527-541) and the arguments it marks for that.
    /// Recorded with [`Module::origin`] only, empty otherwise; the rule
    /// for a pass that rebuilds the instructions is [`Module::prec`]'s.
    pub mesa_prec: &'a [Prec],
    /// The GLSL types of the locals of several slots of the source (the
    /// matrices, arrays and structures), [`Aggregate`]. Recorded with [`Module::origin`] only, empty
    /// otherwise; it describes the locals, so a pass that rebuilds the
    /// locals gives its module the rule of [`Module::prec`].
    pub aggregates: &'a [Aggregate<'a>],
    /// Whether each local was declared with an initialiser (`int i = 0;`,
    /// not `int i; ... i = 0;`), by [`LocalId`]: a constant one is
    /// `ast_to_hir`'s `constant_initializer`, which Mesa stores at the top
    /// of the function (`nir_lower_variable_initializers`), so the local is
    /// registered before the others (mali/nir.rs `registration_order`).
    /// Empty when unknown (a module the front end did not build, or one a
    /// pass renumbered the locals of); a pass that adds locals and keeps
    /// the list makes it as long as them. Read it through
    /// [`Module::local_init_of`], which answers nothing for a list of
    /// another length: the shader NIR refuses such a stage
    /// (nir/from_ir/call.rs), `registration_order` takes every local as
    /// declared with its first store.
    pub local_init: &'a [bool],
    /// The value of each `return` of an inlined user function, in the
    /// order lowered: the value stored to the call's result slot, or the
    /// one the caller reads ([`UserCall::ret`]). Mesa's GLSL passes run on
    /// the function before it is inlined, where such a value is an
    /// `ir_return`'s rvalue, not an assignment's right-hand side (Mesa
    /// 26.2.1 opt_rebalance_tree.cpp:151-163); the Mali back end's GLSL
    /// passes read it (mali/glsl.rs `Tree::returned`). Recorded whatever
    /// [`Module::origin`]; the rule for a pass that renumbers the
    /// instructions is [`Module::prec`]'s, so read it only where
    /// [`Module::has_prec`].
    pub returns: &'a [ValueId],
    /// The `Fmul` of each call of the built-in `degrees` (builtin_call.rs
    /// expands it to `x * (180 / PI)`), ascending by `ValueId`. Mesa's
    /// `_degrees` multiplies by the literal `57.29578` (Mesa 26.2.1
    /// builtin_functions.cpp, `0x42652EE1`), one ulp above the IR's
    /// constant `0x42652EE0`, and keeps that literal as written; a
    /// source's own `x * (180.0 / 3.14159265)` folds to `0x42652EE0` in
    /// both. The IR cannot tell the two apart (the constant is shared,
    /// lower.rs `const_value`), so the front end names the call's product
    /// here. Recorded always (a shader without `degrees` has none); both
    /// Mali walks read it through [`Module::is_degrees`]: the vertex walk
    /// (mali/nir/alu32.rs) and the fragment walk
    /// (mali/nir_fs/instr_alu.rs), where `degrees_word` takes Mesa's word
    /// for the product and `degrees_restore` puts the constant's own lanes
    /// back. The ids are the front end's: a pass that renumbers the
    /// instructions leaves a list no reader may trust, and none of the
    /// passes ahead of the Mali walks renumbers.
    pub degrees: &'a [ValueId],
}

impl<'a> Module<'a> {
    /// An empty module for `stage`: what a builder starts from.
    pub const fn empty(stage: u32) -> Module<'a> {
        Module {
            stage,
            instrs: &[],
            comps: &[],
            lanes: &[],
            nodes: &[],
            body: Range::EMPTY,
            locals: &[],
            global_locals: 0,
            inputs: &[],
            outputs: &[],
            uniforms: &[],
            uniform_dwords: 0,
            uses_discard: false,
            uses_front_facing: false,
            inlined_calls: false,
            user_calls: &[],
            reads_builtin_constant: false,
            folds_an_index: false,
            prec: &[],
            local_prec: &[],
            origin: &[],
            origin_list: Sparse::NONE,
            origin_args: &[],
            splat: &[],
            splat_list: Sparse::NONE,
            varying_use: &[],
            local_word: &[],
            uniform_word: &[],
            mesa_prec: &[],
            aggregates: &[],
            local_init: &[],
            returns: &[],
            degrees: &[],
        }
    }

    /// The precision qualifier the uniform `u` (an index into
    /// [`Module::uniforms`]) was declared with ([`Module::uniform_word`]);
    /// `None` when the module has no table in step with its uniforms.
    pub fn uniform_word_of(&self, u: usize) -> Option<GlslPrecision> {
        if self.uniform_word.len() != self.uniforms.len() {
            return None;
        }
        self.uniform_word.get(u).copied()
    }

    /// The precision qualifier the local `l` was declared with
    /// ([`Module::local_word`]); `None` when the module has no table in
    /// step with its locals.
    pub fn local_word_of(&self, l: LocalId) -> Option<GlslPrecision> {
        if self.local_word.len() != self.locals.len() {
            return None;
        }
        self.local_word.get(l.0 as usize).copied()
    }

    /// The [`Origin`] of the value `id`; `None` when the module has no
    /// origin table or list in step with its instructions
    /// ([`Module::origin`], [`Module::origin_list`]), or no such value.
    pub fn origin_of(&self, id: ValueId) -> Option<Origin> {
        if self.origin.len() != self.instrs.len() {
            return self.origin_list.get(id, self.instrs.len());
        }
        self.origin.get(id.0 as usize).copied()
    }

    /// The [`Splat`] of the value `id`; `None` when the module has no
    /// table or list in step with its instructions ([`Module::splat`],
    /// [`Module::splat_list`]).
    pub fn splat_of(&self, id: ValueId) -> Option<Splat> {
        if self.splat.len() != self.instrs.len() {
            return self.splat_list.get(id, self.instrs.len());
        }
        self.splat.get(id.0 as usize).copied()
    }

    /// The operands `(first, count)` names in [`Module::origin_args`]
    /// (an [`Origin::Builtin`]'s arguments), or `&[]` past the table.
    pub fn origin_args_of(&self, (first, count): (u32, u8)) -> &'a [Src] {
        let first = first as usize;
        self.origin_args.get(first..first + usize::from(count)).unwrap_or(&[])
    }

    /// The exact width of the value `id` ([`Module::lanes`]): 1 to 4.
    /// `None` where the front end knows no exact width (the entry is 0, or
    /// the table is not in step with the instructions): a reader that
    /// needs one refuses, rather than take [`Module::comps_of`]'s
    /// over-estimate for it.
    pub fn lanes_of(&self, id: ValueId) -> Option<u8> {
        if self.lanes.len() != self.instrs.len() {
            return None;
        }
        self.lanes.get(id.0 as usize).copied().filter(|c| (1..=4).contains(c))
    }

    /// The module carries precision tables in step with its instructions
    /// and locals (the rule at [`Module::prec`]).
    pub fn has_prec(&self) -> bool {
        self.prec.len() == self.instrs.len() && self.local_prec.len() == self.locals.len()
    }

    /// The [`Prec`] of the value `id`; [`Prec::Unknown`] when the module
    /// has no precision ([`Module::has_prec`]) or no such value.
    pub fn prec_of(&self, id: ValueId) -> Prec {
        if !self.has_prec() {
            return Prec::Unknown;
        }
        self.prec.get(id.0 as usize).copied().unwrap_or(Prec::Unknown)
    }

    /// The [`ValueKind`] of `instrs[id]`, `earlier` the kinds of the
    /// values before it (each one this answered): [`Op::value_kind`] over
    /// this module's locals, inputs and uniforms.
    pub fn value_kind(&self, id: ValueId, earlier: &[ValueKind]) -> ValueKind {
        let Some(op) = self.instrs.get(id.0 as usize) else { return ValueKind::Void };
        op.value_kind(
            |v| earlier.get(v.0 as usize).copied().unwrap_or(ValueKind::Void),
            |l| self.locals.get(l.0 as usize).map_or(ValueKind::Void, |d| ValueKind::of_scalar(d.ty.scalar)),
            |slot| ValueKind::of_input(slot, self.inputs.iter().find(|d| d.slot() == slot)),
            |dw| {
                self.uniforms
                    .iter()
                    .find(|u| {
                        (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1)))
                            .contains(&u32::from(dw))
                    })
                    .map_or(ValueKind::Float, |u| ValueKind::of_block_gl_type(u.gl_type))
            },
        )
    }

    /// The [`Prec`] of the local `l`'s storage; [`Prec::Unknown`] when the
    /// module has no precision or no such local.
    pub fn local_prec_of(&self, l: LocalId) -> Prec {
        if !self.has_prec() {
            return Prec::Unknown;
        }
        self.local_prec.get(l.0 as usize).copied().unwrap_or(Prec::Unknown)
    }

    /// `id` is the product of a call of `degrees` ([`Module::degrees`])
    /// and still an `Fmul`.
    pub fn is_degrees(&self, id: ValueId) -> bool {
        self.degrees.binary_search_by_key(&id.0, |v| v.0).is_ok()
            && matches!(self.def(id), Some(Op::Alu(AluOp::Fmul, _)))
    }

    /// Whether local `l` was declared with an initialiser
    /// ([`Module::local_init`]); `None` when the module does not say (the
    /// list is not in step with the locals) or has no such local.
    pub fn local_init_of(&self, l: LocalId) -> Option<bool> {
        if self.local_init.len() != self.locals.len() {
            return None;
        }
        self.local_init.get(l.0 as usize).copied()
    }

    /// The lists of the locals ([`Module::local_prec`],
    /// [`Module::local_word`], [`Module::local_init`]) are in step with
    /// them: each says of every local what the front end recorded.
    pub fn knows_its_locals(&self) -> bool {
        let n = self.locals.len();
        self.local_prec.len() == n && self.local_word.len() == n && self.local_init.len() == n
    }

    /// The nodes of `r`, or `&[]` when it runs past the array.
    ///
    /// Out of range reads as empty rather than panicking: the IR arrives from
    /// another module, and a code generator that indexed it blindly would turn
    /// a front-end defect into a crash inside a GL call.
    /// How many components the value `id` has: 1 to 4.
    ///
    /// 4 when the module carries no width table, which is what a back end
    /// assumed before there was one -- an over-estimate, never a wrong
    /// narrow answer.
    pub fn comps_of(&self, id: ValueId) -> u8 {
        if let Some(&c) = self.comps.get(id.0 as usize) {
            if (1..=4).contains(&c) {
                return c;
            }
        }
        /* No recorded width: ask the instruction. A `LoadLocal` states the
         * count it reads and a reduction states 1, both exactly, so IR built
         * by hand -- a back end's unit test, with no table at all -- gets a
         * real answer for those rather than the blanket 4. */
        match self.instrs.get(id.0 as usize).and_then(Op::stated_comps) {
            Some(c) if (1..=4).contains(&c) => c,
            _ => 4,
        }
    }

    pub fn nodes_of(&self, r: Range) -> &'a [Node] {
        let first = r.first as usize;
        let end = first.saturating_add(r.len as usize);
        self.nodes.get(first..end).unwrap_or(&[])
    }

    /// The instruction `id` names, or `None` when it is out of range.
    pub fn instr(&self, id: InstrId) -> Option<&'a Op> {
        self.instrs.get(id.0 as usize)
    }

    /// The instruction that produced `v`, or `None` when it is out of range.
    pub fn def(&self, v: ValueId) -> Option<&'a Op> {
        self.instrs.get(v.0 as usize)
    }

    /// The w component of `gl_Position` when a vertex shader writes it as one
    /// compile-time constant on every path, as its bits; `None` otherwise.
    ///
    /// Strict on purpose: the last top-level `StoreOutput` of the position
    /// must come before any top-level `return`, no `if` or loop may store the
    /// position or return, and its w must resolve to a `ConstF32` lane --
    /// directly or through a local whose lane was last stored, at top level,
    /// with such a constant (the form `vec4(p, 0.0, 1.0)` lowers to). A lane
    /// an `if` or a loop may have stored, an indexed store, a uniform, an
    /// attribute, arithmetic: all `None`. A constant W makes every
    /// perspective-interpolated varying affine in screen space, which is
    /// what lets the PowerVR fragment program keep the TPU's own level
    /// (`shaderc::pvr_proj_lod`).
    pub fn constant_position_w(&self) -> Option<u32> {
        let src = self.last_top_level_store(IoSlot::Position)?;
        self.constant_lane(src, 3, 0)
    }

    /// The first `comps` lanes of output `slot` when the shader writes it as
    /// compile-time constants on every path, as their bits (lanes past
    /// `comps` 0); `None` otherwise. The same strict rule as
    /// [`Module::constant_position_w`], for each lane: what Mesa's
    /// `nir_opt_varyings` moves into the fragment shader as a constant
    /// (`pco_link_nir`, pco_nir.c), here only when the lowered IR shows it
    /// without any optimisation.
    pub fn constant_output(&self, slot: IoSlot, comps: u8) -> Option<[u32; 4]> {
        let src = self.last_top_level_store(slot)?;
        let mut bits = [0u32; 4];
        for (lane, b) in bits.iter_mut().enumerate().take(usize::from(comps.min(4))) {
            *b = self.constant_lane(src, lane, 0)?;
        }
        Some(bits)
    }

    /// The source of the last top-level `StoreOutput` to `slot`, when that
    /// store comes before any top-level `return` and no `if` or loop stores
    /// `slot` or returns; `None` otherwise.
    fn last_top_level_store(&self, slot: IoSlot) -> Option<Src> {
        let top = self.nodes_of(self.body);
        let mut last = None;
        for n in top {
            match *n {
                Node::Instr(id) => {
                    if let Some(Op::StoreOutput { slot: s, src }) = self.instr(id) {
                        if *s == slot {
                            last = Some(*src);
                        }
                    }
                }
                Node::Return => break,
                Node::If { then_, else_, .. } => {
                    if self.subtree_writes_or_returns(then_, slot) || self.subtree_writes_or_returns(else_, slot) {
                        return None;
                    }
                }
                Node::Loop { body, .. } => {
                    if self.subtree_writes_or_returns(body, slot) {
                        return None;
                    }
                }
                Node::Break | Node::Continue => return None,
            }
        }
        last
    }

    /// Does anything under `r` store output `slot`, or return?
    fn subtree_writes_or_returns(&self, r: Range, slot: IoSlot) -> bool {
        self.nodes_of(r).iter().any(|n| match *n {
            Node::Instr(id) => matches!(self.instr(id), Some(Op::StoreOutput { slot: s, .. }) if *s == slot),
            Node::Return => true,
            Node::If { then_, else_, .. } => {
                self.subtree_writes_or_returns(then_, slot) || self.subtree_writes_or_returns(else_, slot)
            }
            Node::Loop { body, .. } => self.subtree_writes_or_returns(body, slot),
            Node::Break | Node::Continue => false,
        })
    }

    /// Does anything under `r` store to `local` (any lane in `mask`, or
    /// through an index)?
    fn subtree_stores_local(&self, r: Range, local: LocalId, mask: u8) -> bool {
        self.nodes_of(r).iter().any(|n| match *n {
            Node::Instr(id) => matches!(
                self.instr(id),
                Some(Op::StoreLocal { local: l, index, write_mask, .. })
                    if *l == local && (index.is_some() || write_mask & mask != 0)
            ),
            Node::If { then_, else_, .. } => {
                self.subtree_stores_local(then_, local, mask) || self.subtree_stores_local(else_, local, mask)
            }
            Node::Loop { body, .. } => self.subtree_stores_local(body, local, mask),
            Node::Return | Node::Break | Node::Continue => false,
        })
    }

    /// Lane `lane` of `s` as a constant's bits, read at top level (see
    /// [`Module::constant_position_w`]). `depth` bounds the walk through
    /// locals.
    fn constant_lane(&self, s: Src, lane: usize, depth: u32) -> Option<u32> {
        if depth > 16 {
            return None;
        }
        let pick = usize::from(*s.swizzle.get(lane)?) % 4;
        match *self.def(s.val)? {
            Op::ConstF32(v) => Some(v[pick]),
            Op::LoadLocal { local, index: None, .. } => {
                let top = self.nodes_of(self.body);
                /* the load itself must be at top level */
                let at = top.iter().position(|n| matches!(n, Node::Instr(id) if id.0 == s.val.0))?;
                let bit = 1u8 << pick;
                let mut value = None;
                for n in &top[..at] {
                    match *n {
                        Node::Instr(id) => {
                            if let Some(Op::StoreLocal { local: l, index, src, write_mask }) = self.instr(id) {
                                if *l != local {
                                    continue;
                                }
                                if index.is_some() {
                                    value = None;
                                } else if write_mask & bit != 0 {
                                    value = self.constant_lane(*src, pick, depth + 1);
                                }
                            }
                        }
                        Node::If { then_, else_, .. } => {
                            if self.subtree_stores_local(then_, local, bit)
                                || self.subtree_stores_local(else_, local, bit)
                            {
                                value = None;
                            }
                        }
                        Node::Loop { body, .. } => {
                            if self.subtree_stores_local(body, local, bit) {
                                value = None;
                            }
                        }
                        Node::Return | Node::Break | Node::Continue => return None,
                    }
                }
                value
            }
            _ => None,
        }
    }

    /// The declared output of `kind`, if the shader has one.
    pub fn output_of_kind(&self, kind: IoKind) -> Option<&IoDecl<'a>> {
        self.outputs.iter().find(|o| o.kind == kind)
    }

    /// How many `f32` varying components a fragment shader reads in one
    /// interpolation class.
    ///
    /// PowerVR only: it sizes the USC coefficient allocation
    /// (`driver/docs/gpu-recipes/shader_toolchain.md`). The GC7000 has no
    /// coefficient registers — it wires the stages through `ShcViv`'s register
    /// lists — so the number means nothing there and is not compiled.
    #[cfg(not(feature = "gpu-vivante"))]
    pub fn varying_components(&self, interp: u8) -> u32 {
        self.inputs
            .iter()
            .filter(|i| i.kind == IoKind::Varying && i.interp == interp)
            .map(|i| i.components as u32)
            .sum()
    }

    /// True when the fragment shader needs the `1/w` iterator at `cf0..3`: any
    /// perspective-correct varying pulls it in, a shader with only flat inputs
    /// does not. This is `ShcShader::uses_w`, an allocation fact, which is why
    /// the front end does not report it. PowerVR only, as above.
    #[cfg(not(feature = "gpu-vivante"))]
    pub fn needs_w_iterator(&self) -> bool {
        self.stage == crate::shaderc::SHC_STAGE_FRAGMENT && self.varying_components(INTERP_SMOOTH) > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(feature = "gpu-vivante"))]
    use crate::shaderc::SHC_STAGE_FRAGMENT;
    use crate::shaderc::SHC_STAGE_VERTEX;

    #[test]
    fn a_list_answers_as_its_table() {
        let mut mem = [0u8; 4096];
        let a = Arena::new(&mut mem);
        let instrs = [Op::ConstI32([0; 4]); 9];
        let mut origin = [Origin::Plain; 9];
        (origin[0], origin[4], origin[8]) = (Origin::Sub, Origin::Step, Origin::Index);
        let mut splat = [Splat::None; 9];
        splat[3] = Splat::Ctor;
        let none = Module { instrs: &instrs, ..Module::empty(SHC_STAGE_VERTEX) };
        let table = Module { origin: &origin, splat: &splat, ..none };
        let origin_list = Sparse::of(&origin, &a).unwrap().unwrap();
        let splat_list = Sparse::of(&splat, &a).unwrap().unwrap();
        assert_eq!(origin_list.rows(), [(0, Origin::Sub), (4, Origin::Step), (8, Origin::Index)]);
        let list = Module { origin_list, splat_list, ..none };
        for v in (0..11).map(ValueId) {
            assert_eq!(list.origin_of(v), table.origin_of(v), "{v:?}");
            assert_eq!(list.splat_of(v), table.splat_of(v), "{v:?}");
            /* neither, or one of another module's length: unknown */
            let stale = Module { instrs: &instrs[..8], ..list };
            for m in [none, stale] {
                assert_eq!((m.origin_of(v), m.splat_of(v)), (None, None), "{v:?}");
            }
        }
        /* all default: a list of no row is no missing one */
        let plain = Sparse::of(&[Origin::Plain; 9], &a).unwrap().unwrap();
        assert_eq!(Module { origin_list: plain, ..none }.origin_of(ValueId(2)), Some(Origin::Plain));
        assert!(Sparse::of(&[Origin::Sub; 9], &a).unwrap().is_none(), "a list larger than its table");
    }

    /// IR v1's texture shape names its gradients by `ValueId` so that an
    /// `Op` stays 32 bytes: two `Src`s would make it 40, on every
    /// instruction of every module (ir.md, "Textures"). IR v0's was 28.
    #[test]
    fn an_op_is_32_bytes() {
        assert_eq!(core::mem::size_of::<Op>(), 32);
    }

    /// The ES 1.00 look-ups round-trip through IR v1's fields, and nothing
    /// else claims to be one of them.
    #[test]
    fn the_es100_look_ups_map_one_to_one() {
        let c = Src::id(ValueId(1));
        let x = Some(Src::id(ValueId(2)));
        for (k, extra) in [
            (Es100Tex::Tex2D, None),
            (Es100Tex::Tex2DBias, x),
            (Es100Tex::Tex2DLod, x),
            (Es100Tex::Tex2DProj, None),
            (Es100Tex::TexCube, None),
        ] {
            assert_eq!(Op::es100(k, 3, c, extra).es100_tex(), Some((k, extra)), "{k:?}");
        }
        let arr = Op::Tex {
            dim: TexDim::D2Array,
            shadow: false,
            proj: false,
            ret: ScalarType::F32,
            sampler: 0,
            coord: c,
            lod: TexLod::Implicit,
            offset: None,
        };
        assert_eq!(arr.es100_tex(), None, "a 2D array look-up is not an ES 1.00 shape");
        assert_eq!(Op::Discard.es100_tex(), None);
    }

    #[test]
    fn a_range_past_the_node_array_reads_as_empty() {
        /* A front-end defect must not become a panic inside glCompileShader:
         * the code generator walks ranges the other module numbered. */
        let m = Module::empty(SHC_STAGE_VERTEX);
        assert!(m.nodes_of(Range { first: 0, len: 9 }).is_empty());
        assert!(m.instr(InstrId(3)).is_none());
        assert!(m.def(ValueId(3)).is_none());
    }

    #[test]
    fn nodes_of_returns_exactly_its_range() {
        let nodes = [Node::Break, Node::Continue, Node::Return];
        let m = Module { nodes: &nodes, ..Module::empty(SHC_STAGE_VERTEX) };
        let got = m.nodes_of(Range { first: 1, len: 2 });
        assert_eq!(got, [Node::Continue, Node::Return]);
    }

    #[test]
    fn an_instruction_that_states_its_width_answers_without_a_table() {
        /* IR BUILT BY HAND -- a back end's unit test -- has no `comps`
         * table, and before this every value in it read as 4. The ops that
         * carry the count they read state it exactly, so the fallback is a
         * fact, not a guess: `LoadLocal { comps: 2 }` IS two lanes, and a
         * reduction IS one, whoever built the module.
         *
         * An ordinary `Alu` still answers 4, because its width is the
         * checker's type and only the front end has that. */
        let instrs = [
            Op::LoadLocal { local: LocalId(0), index: None, comps: 2 },
            Op::Alu(AluOp::Fdot4, [Src::id(ValueId(0)); 3]),
            Op::Alu(AluOp::Fadd, [Src::id(ValueId(0)); 3]),
        ];
        let m = Module { instrs: &instrs, comps: &[], ..Module::empty(SHC_STAGE_VERTEX) };
        assert_eq!(m.comps_of(ValueId(0)), 2, "a load states the count it reads");
        assert_eq!(m.comps_of(ValueId(1)), 1, "a reduction states one lane");
        assert_eq!(m.comps_of(ValueId(2)), 4, "an ordinary ALU states nothing: over-estimate");
    }

    #[test]
    fn a_precision_is_unknown_where_the_module_has_no_tables_in_step() {
        /* A hand-built module, or one a pass rebuilt (empty tables), or one
         * whose tables do not match its instructions, answers Unknown: a
         * refusal for a reader, never a guessed or a stale entry. */
        let instrs = [Op::ConstF32([0; 4]), Op::ConstF32([0; 4])];
        let locals = [VarDecl { name: "", ty: Type::new(ScalarType::F32, 1), array_len: 1 }];
        let m = Module { instrs: &instrs, locals: &locals, ..Module::empty(SHC_STAGE_VERTEX) };
        assert!(!m.has_prec());
        assert_eq!(m.prec_of(ValueId(0)), Prec::Unknown);
        assert_eq!(m.local_prec_of(LocalId(0)), Prec::Unknown);
        let prec = [Prec::High, Prec::Medium];
        let local_prec = [Prec::Medium];
        let m = Module { prec: &prec, local_prec: &local_prec, ..m };
        assert!(m.has_prec());
        assert_eq!(m.prec_of(ValueId(1)), Prec::Medium);
        assert_eq!(m.prec_of(ValueId(2)), Prec::Unknown, "past the table");
        assert_eq!(m.local_prec_of(LocalId(0)), Prec::Medium);
        assert_eq!(m.local_prec_of(LocalId(1)), Prec::Unknown, "past the table");
        /* stale: one instruction more than the table */
        let three = [Op::ConstF32([0; 4]); 3];
        let m = Module { instrs: &three, ..m };
        assert_eq!(m.prec_of(ValueId(0)), Prec::Unknown, "a table out of step is no table");
    }

    #[test]
    fn a_list_out_of_step_with_the_locals_says_nothing() {
        let d = VarDecl { name: "v", ty: Type::new(ScalarType::F32, 4), array_len: 1 };
        let (one, two) = ([d], [d; 2]);
        let m = Module {
            locals: &one,
            local_init: &[true],
            local_prec: &[Prec::High],
            local_word: &[GlslPrecision::None],
            ..Module::empty(SHC_STAGE_VERTEX)
        };
        assert!(m.knows_its_locals());
        assert_eq!(m.local_init_of(LocalId(0)), Some(true));
        assert_eq!(m.local_init_of(LocalId(1)), None, "no such local");
        /* a pass added a local and left the lists */
        let m = Module { locals: &two, ..m };
        assert!(!m.knows_its_locals());
        assert_eq!(m.local_init_of(LocalId(0)), None, "of an older list of locals");
    }

    #[test]
    fn a_recorded_width_beats_the_instruction() {
        /* The table is the front end's answer and it is the better one: it
         * knows `a.xy + b.xy` is two lanes, which the instruction cannot
         * say. The fallback must never override it. */
        let instrs = [Op::Alu(AluOp::Fadd, [Src::id(ValueId(0)); 3])];
        let m = Module { instrs: &instrs, comps: &[2], ..Module::empty(SHC_STAGE_VERTEX) };
        assert_eq!(m.comps_of(ValueId(0)), 2);
    }

    #[test]
    fn a_value_names_the_instruction_that_produced_it() {
        /* The one-array rule: ValueId(i) is what instrs[i] produced. If that
         * ever stops holding, every source in the IR points at the wrong
         * definition and nothing says so. */
        let instrs = [Op::ConstF32([0; 4]), Op::Alu(AluOp::Fadd, [Src::id(ValueId(0)); 3])];
        let m = Module { instrs: &instrs, ..Module::empty(SHC_STAGE_VERTEX) };
        assert_eq!(m.def(ValueId(0)), Some(&Op::ConstF32([0; 4])));
        assert!(matches!(m.def(ValueId(1)), Some(Op::Alu(AluOp::Fadd, _))));
    }

    #[test]
    fn arity_matches_the_operations_that_read_three_and_one() {
        /* Checked against the two that are not binary: an operation given the
         * wrong source count reads a stale slot, which is a plausible value
         * and therefore a wrong picture rather than a crash. */
        assert_eq!(AluOp::Ffma.arity(), 3);
        assert_eq!(AluOp::Bcsel.arity(), 3);
        assert_eq!(AluOp::Frcp.arity(), 1);
        assert_eq!(AluOp::Bnot.arity(), 1);
        assert_eq!(AluOp::Fadd.arity(), 2);
        assert_eq!(AluOp::Fdot3.arity(), 2);
    }

    #[test]
    fn the_dot_products_are_in_the_kernel() {
        /* ir.md's one correction to the original proposal, and the reason is
         * measured: the GC7000 has DP2/DP3/DP4 natively. If these ever leave
         * the kernel, the front end starts expanding them into multiply-add
         * chains that the code generator would have to recognise again. */
        for (op, n) in [(AluOp::Fdot2, 2), (AluOp::Fdot3, 3), (AluOp::Fdot4, 4)] {
            assert_eq!(op.arity(), 2, "a dot takes two vectors: {op:?} ({n} components)");
        }
    }

    #[test]
    fn a_swizzle_is_carried_on_every_source() {
        /* Decision 1: the vector form is what is stored. A source without a
         * swizzle would be a scalar IR wearing a vector's name. */
        let s = Src::id(ValueId(4));
        assert_eq!(s.swizzle, SWIZZLE_IDENTITY);
        assert_eq!(Src::splat(ValueId(4)).swizzle, SWIZZLE_SPLAT0);
    }

    #[test]
    fn io_slots_name_attributes_and_varyings_by_location() {
        /* The hardware and the offline table both key them by location, and
         * link() pairs the stages by name separately. A slot that carried a
         * declaration index instead would renumber whenever the front end
         * reordered its declarations. */
        assert_eq!(IoSlot::Attrib(2), IoSlot::Attrib(2));
        assert_ne!(IoSlot::Varying(0), IoSlot::Attrib(0));
        assert_ne!(IoSlot::FragColor(0), IoSlot::Position);
    }

    #[cfg(not(feature = "gpu-vivante"))]
    #[test]
    fn the_w_iterator_follows_the_interpolation_class_not_the_varying_count() {
        let flat = [IoDecl {
            name: "v_id",
            kind: IoKind::Varying,
            location: 0,
            components: 1,
            interp: INTERP_FLAT,
            gl_type: 0,
            invariant: Invariance::No,
            prec: Prec::None,
            precision: GlslPrecision::None,
            array: false,
        }];
        let m = Module { inputs: &flat, ..Module::empty(SHC_STAGE_FRAGMENT) };
        assert!(!m.needs_w_iterator(), "flat inputs alone need no w iterator");

        let smooth = [IoDecl {
            name: "v_uv",
            kind: IoKind::Varying,
            location: 1,
            components: 2,
            interp: INTERP_SMOOTH,
            gl_type: 0,
            invariant: Invariance::No,
            prec: Prec::None,
            precision: GlslPrecision::None,
            array: false,
        }];
        let m = Module { inputs: &smooth, ..Module::empty(SHC_STAGE_FRAGMENT) };
        assert!(m.needs_w_iterator(), "one perspective input is enough");
        assert_eq!(m.varying_components(INTERP_SMOOTH), 2);
    }
}
