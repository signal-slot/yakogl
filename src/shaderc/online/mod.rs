// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The in-process ("online") shader compiler: a GLSL ES 1.00 front end that
//! runs on the target.
//!
//! [`super::offline`] looks a shader's text up by SHA-256 in a table built on
//! a host, which cannot serve a shader an application writes at run time, as
//! dEQP-GLES2 does on every case and any real ES 2.0 application may. This
//! module is the compiler itself, in the library.
//!
//! # What lives here
//!
//! * [`arena`] -- the memory model. There is no allocator: the caller lends
//!   the compiler a `&mut [u8]` and every node lives in it.
//! * [`store`] -- the two buffers the back end lends the compiler: the
//!   per-compile scratch, and the one a compiled shader's USC and reflection
//!   live in, which outlives the compile because the `ShcShader` the GL core
//!   keeps points into it, and is freed per shader when the GL core releases
//!   its last copy.
//! * [`lexer`] -- GLSL ES 1.00 tokens.
//! * [`pp`] -- the preprocessor: directives, conditionals, macros.
//! * [`ast`] -- the syntax tree the parser builds.
//! * [`parser`] -- recursive descent to that tree.
//! * [`sema`] -- the ES 1.00 type system over that tree.
//! * [`lower`] -- the tree to [`ir::Module`], and `compile_to_ir`: the whole
//!   front end behind one call.
//! * [`precision`] -- Mesa's GLSL ES precision class of every expression,
//!   which the lowering records per value for the Mali back end.
//! * [`reflect`] -- the uniform, attribute and varying rows the GL core
//!   reads, in the offline table's own field shapes.
//! * [`ir`] -- the contract between the front end and the code generator.
//! * [`select`] -- instruction selection: the IR to instructions in virtual
//!   registers (that GPU only).
//! * [`abi`] -- the `ShcShader` assembly for the GC7000 (that GPU only).
//! * [`codegen`] -- GLSL text to a `ShcShader`, and why a compile failed.
//! * [`backend`] -- `struct shc_backend`: what the GL core calls, the
//!   compiled-shader cache, and the selection that makes this `g_shaderc`.
//!
//! Still to come: the lowering from the syntax tree to the IR the code
//! generator consumes, and the built-in function library it expands.
//! `docs/online-shaderc/frontend.md`, `ir.md`, `backend.md`, `isa.md` and
//! `gc7000-isa.md` are the design records.
//!
//! # Diagnostics
//!
//! dEQP checks that an invalid shader *fails to compile*, and reads
//! `glGetShaderInfoLog`. The front end therefore reports every rejection as
//! an [`Error`], which formats as glslang's own shape -- `0:5: 'x' : message`
//! -- so an application that scrapes the log sees what it saw before.
//!
//! # The GPU half
//!
//! The same module owns the instruction set the front end will be compiled
//! down to, because a compiler that cannot write the machine's instructions
//! is not a compiler:
//!
//! * [`vivante`] -- the Vivante GC7000 instruction set, the first target:
//!   a fixed 128-bit instruction, decoded and re-encoded.
//! * [`powervr`] -- the PowerVR Rogue USC instruction set, the reference:
//!   variable-length instruction groups, phases, and the padding rules.
//! * [`v3d`] -- the Broadcom V3D 4.2 QPU instruction set: a 64-bit word, an
//!   add and a mul operation issued together. The V3D's only product path;
//!   its words are packed and unpacked by Mesa's own `qpu_pack.c` (through
//!   FFI, compiled by build.rs), gated by the Mesa v3d corpus and Mesa's
//!   answer on every field combination. Only in a `gpu-v3d` build.
//!
//! Each carries its own generated tables and its own gate, and each gate is a
//! round trip over that GPU's offline blob table: decode every blob into
//! instructions, write them back, and require the bytes to be identical.
//!
//! `docs/online-shaderc/isa.md` and `gc7000-isa.md` are the design records
//! for this half ("The codec in Rust and how it is measured") and
//! `docs/online-shaderc/isa-coverage.md` what the PowerVR table's shaders
//! actually use.
//!

/// The PowerVR Rogue USC instruction set and code generator. Its code
/// generator is in a `gpu-powervr` build only (`powervr/mod.rs`); two of its
/// passes, the loop unroll and the attribute map, are in every build of the
/// compiler, because the V3D and Mali code generators run them too.
pub mod powervr;
/// The Broadcom V3D 4.2 compiler: the QPU instruction set (through Mesa's
/// `qpu_pack.c`) and the back end. Only in a `gpu-v3d` build: the C it links
/// stays out of the PowerVR and GC7000 images.
#[cfg(feature = "gpu-v3d")]
pub mod v3d;
/// The Vivante GC7000 instruction set and code generator. Its code generator
/// is in a `gpu-vivante` build only (`vivante/mod.rs`); the instruction
/// codec is in every build of the compiler, because `yakogl-tools etna-dis`
/// (a `gpu-powervr` build) disassembles GC7000 binaries with it.
pub mod vivante;

/// The `ShcShader` assembly for the GC7000 (`docs/online-shaderc/gc7000-abi.md`).
#[cfg(feature = "gpu-vivante")]
pub mod abi;
pub mod arena;
pub mod ast;
/// `struct shc_backend` for this compiler: the GL core's three entry points,
/// the compiled-shader cache, and the selection that makes it `g_shaderc`.
pub mod backend;
/// Which flat uniform dword is a uniform-block member and where it lies in
/// its bound buffer: the PowerVR's and the GC7000's code generators read
/// block members in place through it.
#[cfg(any(feature = "gpu-powervr", feature = "gpu-vivante"))]
pub mod block_rows;
/// GLSL built-in functions to IR opcodes -- the language half. The machine
/// half, opcodes to GC7000 instructions, is `vivante::builtins`.
pub mod builtin_call;
/// The pipeline from GLSL text to a `ShcShader`, and why a compile failed.
pub mod codegen;
/// Branches on a constant condition folded, and the code only they kept
/// alive removed (every back end but the Mali's, which runs Mesa's passes).
pub mod dead_branch;
/// The reference evaluator: the lowering's tests, `yakogl-tools online-eval`,
/// the host tests that compare what the back end emits against what the IR
/// means (`tests/backend_differential.rs`), and the transform-feedback
/// capture (`gl/tf_capture.rs`), which is why it is in every build that can
/// report ES 3.0. The oracle half (textures, `std` floats) is `host-test`
/// only.
#[cfg(any(test, feature = "host-test", not(feature = "report-es2")))]
pub mod eval;
/// The float functions the evaluator's capture computes with (no libm), and
/// the Mali back end's constant folds of built-ins (`mesa_fold`).
#[cfg(any(test, feature = "host-test", not(feature = "report-es2"), feature = "gpu-mali"))]
pub mod fmath;
/// Float operations on constants, folded exactly (the V3D's `prepare` and the
/// USC's `select`).
#[doc(hidden)]
pub mod fold;
/// Mesa's GLSL compiler passes that reshape an expression tree before NIR
/// sees it (`do_rebalance_tree`, `reassociate_constant`), on the IR: the
/// Mali's code generator and the shader NIR's `from_ir` run them. Only in a
/// `gpu-mali` build, as the error they return (`mali_codegen::MaliError`).
#[cfg(feature = "gpu-mali")]
#[doc(hidden)]
pub mod glsl;
/// Integer division and remainder by a constant: Mesa's
/// `nir_opt_idiv_const` forms once, for the shader NIR's pass and for the
/// code generators not on it yet (issue #31114).
pub mod idiv_const;
/// The contract between the front end and the code generator.
pub mod ir;
/// Discards that only uniforms decide: what a draw can know about a
/// fragment shader's discards before it starts (every back end that
/// compiles from the IR).
pub mod kill_guard;
pub mod lexer;
/// Which local lanes are live where (the slots a kept loop carries).
pub mod local_live;
/// Sampler-state variants in the IR: the look-ups whose code depends on the
/// bound sampler's filters, and the c = 0.5 remap of an explicit level.
pub mod lodkey;
pub mod loop_count;
pub mod lower;
/// The Mali's code generator as the front end names it: the table of its
/// entry points and the values that cross it. Only in a `gpu-mali` build.
/// The code generator itself (the Arm Mali-G610's Valhall back end, mali/
/// here) is the crate `yakogl-shaderc-mali`, a layer above this one, which
/// the library names `shaderc::online::mali`.
#[cfg(feature = "gpu-mali")]
pub mod mali_codegen;
/// The constant fold of GLSL built-ins with Mesa 26.2.1's bits
/// (docs/notes/mali-libm-fold.md), on `fmath`; the Mali front end's -0.0
/// rules read it (`mali/glsl.rs`). Its NIR, fp16 and `fma` folds wait for
/// their callers (cfold CF1 in `mali/nir.rs`, constprod K4; the note's
/// section 5).
#[cfg(feature = "gpu-mali")]
#[allow(dead_code, reason = "fold_nir, fold_nir_f16 and fma32 have no caller until CF1 and K4")]
#[doc(hidden)]
pub mod mesa_fold;
pub mod parser;
pub mod pp;
pub mod precision;
pub mod reflect;
/// The two buffers the back end lends the compiler.
/// Instruction selection: the IR to GC7000 instructions in virtual registers
/// (the code generator's front half).
#[cfg(feature = "gpu-vivante")]
pub mod select;
pub mod sema;
pub mod store;
/// The texture model `eval` and the V3D interpreter share (dEQP's rules,
/// from v3d-tex's C ports in tools/v3d).
#[cfg(any(test, feature = "host-test"))]
pub mod texref;
/// The `ShcShader` assembly for the V3D: a stage's reflection, and the
/// linked program's three QPU programs (`docs/online-shaderc/v3d-backend.md`).
#[cfg(feature = "gpu-v3d")]
pub mod v3d_abi;
/// Which varyings Mesa's GLSL IR still names when the link starts, from
/// the tree (the Mali shader NIR's link reads it).
pub mod varying_use;
/// Vertex-input variants in the IR: an attribute's source format decoded
/// from the raw words the vertex fetch moved (`shaderc::VtxKey`). Only the
/// PowerVR's code generator decodes.
#[cfg(feature = "gpu-powervr")]
pub mod vtxfmt;

pub use backend::{select_once, SHC_ONLINE};

/// The matrix-product order the selected back end declares
/// ([`ir::MatOrder`]), which the front end (`lower.rs`) reads: the one GPU
/// of the build chooses it here, where its module is chosen.
#[cfg(feature = "gpu-mali")]
pub(crate) const MAT_TIMES_VEC_ORDER: ir::MatOrder = mali_codegen::MAT_TIMES_VEC_ORDER;
#[cfg(feature = "gpu-v3d")]
pub(crate) const MAT_TIMES_VEC_ORDER: ir::MatOrder = v3d::MAT_TIMES_VEC_ORDER;
#[cfg(feature = "gpu-vivante")]
pub(crate) const MAT_TIMES_VEC_ORDER: ir::MatOrder = vivante::MAT_TIMES_VEC_ORDER;
#[cfg(feature = "gpu-powervr")]
pub(crate) const MAT_TIMES_VEC_ORDER: ir::MatOrder = powervr::MAT_TIMES_VEC_ORDER;

/// The one triangle sample's shader texts through this compiler (the gate
/// that they are GLSL ES 1.00 it builds). On the Mali they run where the
/// code generator is (mali/lib.rs).
#[cfg(all(test, not(feature = "gpu-mali")))]
mod triangle_sample_tests;

/// One rejection: where, what token, and why.
///
/// Heap-free by construction: `msg` is a `&'static str` chosen from a fixed
/// set and `tok` borrows the source, so building a diagnostic allocates
/// nothing and cannot itself fail.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Error<'a> {
    /// 1-based line in the text the application passed to `glShaderSource`.
    pub line: u32,
    /// The offending token's spelling, or "" when the error is not at one
    /// (end of file, a whole directive).
    pub tok: &'a str,
    /// What is wrong, in the info log's words.
    pub msg: &'static str,
}

impl<'a> Error<'a> {
    pub fn new(line: u32, tok: &'a str, msg: &'static str) -> Error<'a> {
        Error { line, tok, msg }
    }
}

/// The front end's result type.
pub type R<'a, T> = Result<T, Error<'a>>;

impl From<arena::ArenaError> for Error<'_> {
    fn from(_: arena::ArenaError) -> Self {
        /* The scratch buffer is the caller's to size, so this is a message
         * about the compile as a whole and belongs at line 0 with no token.
         * It is a distinct message from any language error: "your shader is
         * wrong" and "my buffer is too small" must never read the same. */
        Error { line: 0, tok: "", msg: "compiler scratch buffer exhausted" }
    }
}
