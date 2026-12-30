// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the bodies of normalize, length,
//    reflect, mix, step, smoothstep, pow, cross, clamp, mod, radians and degrees)
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_builder.cpp (clamp, lrp)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The bodies Mesa's GLSL compiler gives the ES 2 float built-ins of step
//! 1's class, as they stand when glsl_to_nir runs: one file of builtins/
//! for each built-in, and here what they share
//! (docs/notes/mali-shader-nir.md, section 4.2; step S10c). The
//! translation ([`super::from_ir`]) builds one where the origin table says
//! a call is (`ir::Origin::Builtin`), from the call's arguments, instead of
//! the front end's expansion.
//!
//! What Mesa does to a call before NIR (paths under `src/compiler/glsl/`
//! of Mesa 26.2.1):
//!
//! - A call whose arguments are all constant expressions is evaluated
//!   (ast_function.cpp:656-665): the call is a constant, made one before
//!   the translation (glsl_const.rs), with GLSL's other constant folding.
//! - Any other call is a call to the body of `builtin_functions.cpp`,
//!   whose return value goes to a `<name>_retval` temporary
//!   (ast_function.cpp:667-687). `lower_builtins` inlines it at compile
//!   time (lower_builtins.cpp:53-65), and, the callee being a built-in,
//!   replaces each read of an `in` parameter with a copy of the argument's
//!   expression (opt_function_inlining.cpp:102-125, :229-247): an argument
//!   the body reads three times is three copies of its expression, each
//!   made where the body reads it ([`Site::param`]).
//! - `do_common_optimization` runs once after (glsl_parser_extras.cpp
//!   :2493-2497, :2291). Its `do_tree_grafting` moves the `_retval`
//!   assignment into the one read at the call, so the body's expression
//!   stands in the caller's; a temporary of the body read more than once
//!   (smoothstep's `t`) stays a `compiler_temp` assigned in a statement
//!   of its own before the caller's ([`Site::temp`]). Its `do_algebraic`
//!   makes `min(max(x, 0.0), 1.0)` a saturate (opt_algebraic.cpp:291-356),
//!   which turns `clamp` with those bounds, and smoothstep's own clamp,
//!   into `fsat`.
//!
//! Each body is Mesa's tree in glsl_to_nir's order: the operands of an
//! operation in order, each a whole subtree, the operation last. A scalar
//! operand of a vector operation is broadcast (nir_builder.c:115-120).
//! `fp_math_ctrl` is glsl_to_nir's for each operation: `fsat`, `fmin` and
//! `fmax` preserve NaN and infinity (glsl_to_nir.cpp:2165-2168,
//! :2496-2516), the others are fast math (:1901).
//!
//! What another GLSL pass would do to a body together with its arguments
//! or its reader is not modelled: [`plan`] refuses those shapes by name
//! (`do_algebraic`'s `reassociate_constant`, opt_algebraic.cpp:175-226,
//! :266-283,
//! moving a constant across the body; `do_rebalance_tree` and
//! `do_minmax_prune` on a reduction or a min and max that runs into the
//! body).

use super::{fp, AluSrc, DefId, NirOp, PassError, VarId};

/* One file of builtins/ per built-in: its name, its `Kind` (which of its
 * bodies), and `plan`, `reads` and `build` of it. A new built-in is its
 * file, its `mod` line here (a plain one, which rustfmt follows) and its
 * line of `bodies!` below, both in name order. */
pub(super) mod acos;
pub(super) mod asin;
pub(super) mod atan;
pub(super) mod clamp;
pub(super) mod cross;
pub(super) mod degrees;
pub(super) mod dfdx;
pub(super) mod dfdy;
pub(super) mod distance;
pub(super) mod exp;
pub(super) mod faceforward;
pub(super) mod fmod;
pub(super) mod fwidth;
pub(super) mod iabs;
pub(super) mod isign;
pub(super) mod length;
pub(super) mod log;
pub(super) mod mix;
pub(super) mod normalize;
pub(super) mod pow;
pub(super) mod radians;
pub(super) mod reflect;
pub(super) mod refract;
pub(super) mod smoothstep;
pub(super) mod step;
pub(super) mod tan;

macro_rules! bodies {
    ($($m:ident => $V:ident,)*) => {
        /// The body built for a call: the built-in and which of its bodies.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub(super) enum Body {
            $($V($m::Kind),)*
            /// One opcode (call.rs `ONE_OPCODE`), which the operation itself
            /// makes, not [`build`].
            Opcode,
        }

        /// The built-ins that have a file here.
        pub(super) const NAMES: &[&str] = &[$($m::NAME,)*];

        /// The body of a call to `name` of `width` lanes (the result's) with
        /// `args`, or the refusal's text. `scaled`: the call is an operand of a
        /// GLSL multiplication whose other operand is a constant.
        pub(super) fn plan(name: &str, width: u8, args: &[Arg], scaled: bool) -> Result<Body, &'static str> {
            $(if name == $m::NAME {
                return $m::plan(width, args, scaled).map(Body::$V);
            })*
            Err(NO_OVERLOAD)
        }

        /// How many times the body reads parameter `k` (each read a copy of the
        /// argument's expression).
        pub(super) fn reads(body: Body, k: usize) -> u8 {
            match body {
                $(Body::$V(kind) => $m::reads(kind, k),)*
                Body::Opcode => 1,
            }
        }

        /// Build `body` at `s`: the call's value, of `width` lanes.
        pub(super) fn build<S: Site>(s: &mut S, body: Body, width: u8) -> Result<Val, PassError> {
            match body {
                $(Body::$V(kind) => $m::build(s, kind, width),)*
                Body::Opcode => Err(PassError::Refused { pass: "glsl_to_nir", shape: NO_OVERLOAD }),
            }
        }
    };
}

bodies! {
    acos => Acos,
    asin => Asin,
    atan => Atan,
    clamp => Clamp,
    cross => Cross,
    degrees => Degrees,
    dfdx => Dfdx,
    dfdy => Dfdy,
    distance => Distance,
    exp => Exp,
    faceforward => Faceforward,
    fmod => Fmod,
    fwidth => Fwidth,
    iabs => Iabs,
    isign => Isign,
    length => Length,
    log => Log,
    mix => Mix,
    normalize => Normalize,
    pow => Pow,
    radians => Radians,
    reflect => Reflect,
    refract => Refract,
    smoothstep => Smoothstep,
    step => Step,
    tan => Tan,
}

/// Parameter `k` of `body` is read only inside the `if` the body builds
/// ([`Site::branch`]): in its condition or in its branches. GLSL's
/// `do_tree_grafting` grafts into an `if`'s condition only when the
/// condition is the variable itself (opt_tree_grafting.cpp:243-252: it
/// does not visit the condition's operands) and not into its branches,
/// another basic block; so a local read there once stays a variable.
pub(super) fn in_if(body: Body, k: usize) -> bool {
    match body {
        Body::Faceforward(kind) => faceforward::in_if(kind, k),
        /* refract reads each parameter in its temporaries too */
        _ => false,
    }
}

/// The first statement of `body` made at `s`, when it is what reads the
/// parameters: its temporary, which [`build`] then reads.
pub(super) fn first<S: Site>(s: &mut S, body: Body, width: u8) -> Result<Option<VarId>, PassError> {
    match body {
        Body::Distance(_) if s.arg_width(0) > 1 => distance::first(s).map(Some),
        Body::Smoothstep(_) => smoothstep::first(s, width).map(Some),
        Body::Step(_) if width > 1 => step::first(s, width).map(Some),
        _ => Ok(None),
    }
}

/// `body`, of `width` lanes with a first argument of `arg`, has such a
/// statement ([`first`]).
pub(super) fn has_first(body: Body, width: u8, arg: u8) -> bool {
    match body {
        Body::Smoothstep(_) => true,
        Body::Distance(_) => arg > 1,
        Body::Step(_) => width > 1,
        _ => false,
    }
}

/// A call inside argument `k` of `body` is a statement of its own ahead of
/// the body's: its `<name>_retval` is read more than once, or inside the
/// body's `if` only, so no tree grafting moves it (call.rs
/// `Tx::retval_args`).
pub(super) fn holds_calls(body: Body, k: usize) -> bool {
    reads(body, k) >= 2 || in_if(body, k)
}

/// The built-ins whose vector arguments are as wide as their dot product,
/// not as their float result (length's and distance's).
pub(super) const DOT_WIDE: &[&str] = &[distance::NAME, length::NAME];

/// The built-ins of the files here with an overload that takes a float
/// beside vectors (`_mix_lrp` with a float `a`, `refract`'s `eta`, ..).
const FLOAT_ARGS: &[&str] = &[clamp::NAME, fmod::NAME, mix::NAME, refract::NAME, smoothstep::NAME, step::NAME];

/// Whether a call to `name` may take a float for a vector: a constant of
/// one value in every lane is then read as one (`clamp(v, 0.0, 1.0)`);
/// every other overload has the vector `pow(v, vec3(2.0))` writes.
pub(super) fn takes_float(name: &str) -> bool {
    FLOAT_ARGS.contains(&name)
}

/// The refusal of an overload no file here takes.
const NO_OVERLOAD: &str = "a call to a built-in of an overload whose Mesa body is not translated";

/// The refusal of a call to radians or degrees that is a factor of
/// another product, or of a product: GLSL's `reassociate_constant`
/// (opt_algebraic.cpp:175-226) moves the body's constant across it.
const REASSOC: &str = "a call to radians or degrees in a product, or of one (GLSL's reassociate_constant moves its \
                       constant)";

/// A genType argument of a call of `width` lanes, or a float one of a
/// vector call.
fn gen(a: &Arg, width: u8) -> bool {
    a.width == width || a.width == 1
}

/// The scalar type of an argument: which overload the call is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Of {
    Float,
    Int,
    Uint,
    Bool,
}

/// What [`plan`] reads of one argument.
#[derive(Clone, Copy, Debug)]
pub(super) struct Arg {
    /// Its GLSL width: 1 for a float.
    pub width: u8,
    /// Its scalar type.
    pub of: Of,
    /// Its value, lane by lane over `width`, when it is a constant.
    pub konst: Option<[f32; 4]>,
    /// The bits of its value, lane by lane over `width`, when it is an int
    /// or uint constant.
    pub bits: Option<[u32; 4]>,
    /// Its expression is a GLSL multiplication (`a * b`).
    pub product: bool,
    /// Its expression is a GLSL `min` or `max`.
    pub minmax: bool,
}

/// A value of the body: its source and its width (1 for a float, which an
/// operation of more lanes reads broadcast).
#[derive(Clone, Copy, Debug)]
pub(super) struct Val {
    pub src: AluSrc,
    pub width: u8,
}

/// Where a body is built: the translation of the call.
pub(super) trait Site {
    /// A read of parameter `k`: a copy of the argument's expression, made
    /// here.
    fn param(&mut self, k: usize) -> Result<Val, PassError>;
    /// A float constant of the body (`IMM_FP`, builtin_functions.cpp:6362,
    /// a float of the type's base): an `ir_constant`, so a `const_temp`
    /// read here (glsl_to_nir.cpp:2833-2847).
    fn imm(&mut self, x: f32) -> Result<Val, PassError>;
    /// glsl_to_nir's own constant (`nir_fmul_imm`'s, nir_builder.h): a
    /// `load_const` of `x` at the bit size of `like`, made here. Unlike
    /// [`Site::imm`] it is not a GLSL constant: no `const_temp`, no deref
    /// read, always one lane; the bit size follows `like` (a half when
    /// `like` is one), not the type of the body.
    fn nir_imm(&mut self, x: f64, like: Val) -> Result<Val, PassError>;
    /// The operation `op` of `comps` lanes over `srcs`, read as given.
    fn alu(&mut self, op: NirOp, ctrl: u8, comps: u8, srcs: &[AluSrc]) -> Result<DefId, PassError>;
    /// `nir_ddx` of `v`, or `nir_ddy` (`y`): panfrost's `scalarize_ddx`
    /// makes one intrinsic a lane and a vector of them (`nir_build_deriv`,
    /// nir_builder.h:2202-2222).
    fn derivative(&mut self, y: bool, v: Val) -> Result<Val, PassError>;
    /// `nir_swizzle` of `v` (an `ir_swizzle`, a `mov`).
    fn swizzle(&mut self, v: Val, lanes: &[u8]) -> Result<Val, PassError>;
    /// A `compiler_temp` of `comps` lanes, assigned `rhs` in a statement of
    /// its own before the caller's statement (ir_factory::make_temp,
    /// ir_builder.cpp:38-46: an `ir_var_temporary`, no precision).
    fn temp(&mut self, comps: u8, rhs: impl FnOnce(&mut Self) -> Result<Val, PassError>) -> Result<VarId, PassError>;
    /// A `compiler_temp` of `comps` lanes, each lane assigned `lane(i)` (a
    /// float) in a statement of its own (`assign(t, rhs, 1 << i)`), in
    /// lane order, before the caller's statement.
    fn temp_lanes(
        &mut self,
        comps: u8,
        lane: impl FnMut(&mut Self, u8) -> Result<Val, PassError>,
    ) -> Result<VarId, PassError>;
    /// A float constant of `comps` lanes, each `x` (`ir_constant::zero`
    /// of a vector type): a `const_temp` read here.
    fn imm_vec(&mut self, x: f32, comps: u8) -> Result<Val, PassError>;
    /// The call's return variable `name` (`<callee>_retval`, an
    /// `ir_var_temporary` of `comps` lanes, ast_function.cpp:667-687)
    /// assigned in an `if` of its own before the caller's statement: the
    /// body's `if_tree(cond, ret(a), ret(b))` after
    /// `replace_return_with_assignment` (opt_function_inlining.cpp:51-69).
    /// The condition is evaluated right before the `if`
    /// (glsl_to_nir.cpp:801-808), each branch is one assignment.
    fn branch(
        &mut self,
        name: &'static str,
        comps: u8,
        cond: impl FnOnce(&mut Self) -> Result<Val, PassError>,
        then_: impl FnOnce(&mut Self) -> Result<Val, PassError>,
        else_: impl FnOnce(&mut Self) -> Result<Val, PassError>,
    ) -> Result<VarId, PassError>;
    /// A read of the temporary `t`.
    fn read(&mut self, t: VarId) -> Result<Val, PassError>;
    /// Where the call's expression starts, after any statement of its own.
    fn expression(&mut self);
    /// The body is `lower_precision`'s lowered copy (from_ir/precision.rs):
    /// its values are 16-bit.
    fn lowered(&self) -> bool;
    /// The GLSL width of argument `k` (1 for a float).
    fn arg_width(&self, k: usize) -> u8;
    /// `v`, a parameter's read, is a precision conversion of the
    /// argument (`f2fmp` or `f2f32`, precision.rs).
    fn converted(&self, v: Val) -> bool;
    /// glsl_to_nir's own integer constant (`nir_imm_intN_t`) of
    /// `nir_copysign`'s masks at the bit size of `like`: the sign bit, or
    /// with `rest` every other bit. A `load_const` of one lane made here.
    fn nir_imm_sign(&mut self, like: Val, rest: bool) -> Result<Val, PassError>;
}

/// An operation of glsl_to_nir: [`nir_op`], where a negation, an absolute
/// value, a `<` and a `>=` preserve infinities whatever they are in
/// (glsl_to_nir.cpp:2152-2160, 2478-2496): without it `step(x, x + y)`
/// folds to `y >= 0.0`.
fn op<S: Site>(s: &mut S, op: NirOp, ctrl: u8, srcs: &[Val]) -> Result<Val, PassError> {
    let ctrl = match op {
        NirOp::Fneg | NirOp::Fabs | NirOp::Flt | NirOp::Fge => ctrl | fp::PRESERVE_INF,
        _ => ctrl,
    };
    nir_op(s, op, ctrl, srcs)
}

/// An operation of a body that NIR's own builder makes (`nir_asin`,
/// `nir_atan`: nir_builtin_builder.c), with the flags `ctrl` alone: its
/// width the widest operand's, a float operand of a vector operation
/// broadcast.
fn nir_op<S: Site>(s: &mut S, op: NirOp, ctrl: u8, srcs: &[Val]) -> Result<Val, PassError> {
    let width = srcs.iter().map(|v| v.width).max().unwrap_or(1);
    let mut a = [AluSrc::from(DefId::NONE); 3];
    for (x, v) in a.iter_mut().zip(srcs) {
        *x = if v.width == 1 && width > 1 {
            AluSrc::swz(v.src.def, &[v.src.swizzle[0]; 4][..width as usize])
        } else {
            v.src
        };
    }
    let out = if op.info().output_size == 0 { width } else { op.info().output_size };
    let def = s.alu(op, ctrl, out, &a[..srcs.len()])?;
    Ok(Val { src: AluSrc::from(def), width: out })
}

fn dot<S: Site>(s: &mut S, a: Val, b: Val) -> Result<Val, PassError> {
    let o = match a.width {
        /* ir_builder's dot of floats (ir_builder.cpp:200-208) */
        1 => NirOp::Fmul,
        2 => NirOp::Fdot2,
        3 => NirOp::Fdot3,
        _ => NirOp::Fdot4,
    };
    op(s, o, 0, &[a, b])
}

const MINMAX: u8 = fp::PRESERVE_NAN | fp::PRESERVE_INF;

/// A refusal of the translation (from_ir's pass) while a body is built.
fn refused(what: &'static str) -> PassError {
    PassError::Refused { pass: super::from_ir::PASS, shape: what }
}

/// The refusal of a call to distance, faceforward or refract whose constant
/// arguments GLSL folds in the body: two that meet in one operation, or
/// one that the body negates.
const KONST_ARG: &str =
    "a call to distance, faceforward or refract whose body GLSL's constant folding changes (its constant arguments)";
