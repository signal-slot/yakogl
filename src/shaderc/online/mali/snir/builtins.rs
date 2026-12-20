// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the bodies of normalize, length,
//    reflect, mix, step, smoothstep, pow, cross, clamp, distance, faceforward and refract)
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_builder.cpp (clamp, lrp)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The bodies Mesa's GLSL compiler gives the ES 2 float built-ins of step
//! 1's class, as they stand when glsl_to_nir runs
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

/// The body built for a call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Body {
    /// `x * rsq(dot(x, x))` of a vector (builtin_functions.cpp:7176-7187).
    Normalize,
    /// `sign(x)`, normalize of a float (:7180-7181).
    NormalizeFloat,
    /// `sqrt(dot(x, x))` (:7121-7129), the dot of a float a multiplication
    /// (ir_builder.cpp:200-208).
    Length,
    /// `I - 2.0 * (dot(N, I) * N)` (:7217-7227), of vectors or floats.
    Reflect,
    /// `abs(p0 - p1)` of floats; of vectors `p = p0 - p1`, a temporary,
    /// then `sqrt(dot(p, p))` (:7132-7147).
    Distance,
    /// `if (dot(Nref, I) < 0.0) return N; else return -N;` (:7203-7214),
    /// inlined as an `if` that assigns the call's return variable.
    Faceforward,
    /// `n_dot_i = dot(N, I)`, `k = 1.0 - eta * (eta * (1.0 - n_dot_i *
    /// n_dot_i))`, temporaries, then `if (k < 0.0) return 0.0; else return
    /// eta * I - (eta * n_dot_i + sqrt(k)) * N;` (:7230-7256).
    Refract,
    /// `lrp(x, y, a)` (:6723-6733), glsl_to_nir's `flrp` (glsl_to_nir.cpp
    /// :2576-2577).
    Mix,
    /// `t = sat((x - edge0) / (edge1 - edge0))`, then `t * (t * (3.0 - 2.0 *
    /// t))` (builtin_functions.cpp:6804-6824; the clamp is a saturate).
    Smoothstep,
    /// `pow(x, y)` (:6646-6650), glsl_to_nir's `fpow` (glsl_to_nir.cpp:2455).
    Pow,
    /// `a.yzx * b.zxy - a.zxy * b.yzx` (builtin_functions.cpp:7160-7173).
    Cross,
    /// `clamp(x, 0.0, 1.0)`: `min(max(x, 0.0), 1.0)` (:6709-6720,
    /// ir_builder.cpp:211-214), a saturate after `do_algebraic`.
    ClampSat,
    /// `clamp(x, minVal, maxVal)` of bounds that are no constants:
    /// `min(max(x, minVal), maxVal)`.
    ClampMinMax,
    /// `log(x)`: GLSL's `ir_unop_log` (:6656-6660), which glsl_to_nir
    /// makes `nir_fmul_imm(nir_flog2(x), 1.0 / M_LOG2E)`
    /// (glsl_to_nir.cpp:2178).
    Log,
    /// `exp(x)`: GLSL's `ir_unop_exp`, glsl_to_nir's
    /// `nir_fexp2(nir_fmul_imm(x, M_LOG2E))` (glsl_to_nir.cpp:2177).
    Exp,
    /// `step(edge, x)`: a temporary `t` of x's type, each lane its own
    /// assignment `t.i = b2f(x.i >= edge.i)` (`edge` whole when a float),
    /// then `t` (builtin_functions.cpp:6758-6801).
    Step,
}

/// What [`plan`] reads of one argument.
#[derive(Clone, Copy, Debug)]
pub(super) struct Arg {
    /// Its GLSL width: 1 for a float.
    pub width: u8,
    /// Its value, lane by lane over `width`, when it is a constant.
    pub konst: Option<[f32; 4]>,
    /// Its expression is a GLSL multiplication (`a * b`).
    pub product: bool,
    /// Its expression is a GLSL `min` or `max`.
    pub minmax: bool,
}

/// The body of a call to `name` of `width` lanes (the result's) with
/// `args`, or the refusal's text. `scaled`: the call is an operand of a
/// GLSL multiplication whose other operand is a constant.
pub(super) fn plan(name: &str, width: u8, args: &[Arg], scaled: bool) -> Result<Body, &'static str> {
    let vector = |a: &Arg| (2..=4).contains(&a.width) && a.width == width;
    /* a genType argument, or a float one of a vector call */
    let gen = |a: &Arg| a.width == width || a.width == 1;
    let body = match (name, args) {
        ("normalize", [x]) if vector(x) => {
            /* `c * (x * rsq(..))`: reassociate_constant follows a product
             * in x (opt_algebraic.cpp:175-226) */
            if x.product && scaled {
                return Err("a call to normalize of a product, in a product with a constant (GLSL's \
                            reassociate_constant moves the constant into it)");
            }
            Body::Normalize
        }
        ("normalize", [x]) if width == 1 && x.width == 1 => Body::NormalizeFloat,
        ("length", [x]) if (1..=4).contains(&x.width) && width == 1 => Body::Length,
        ("reflect", [i, n]) if i.width == width && n.width == width => {
            /* floats: do_rebalance_tree reads into a product, and a
             * second constant in the reduction stops it */
            if width == 1 && (i.product || i.konst.is_some()) {
                return Err("a call to reflect of floats whose I is a product or a constant (GLSL's \
                            do_rebalance_tree)");
            }
            /* `2.0 * (dot(N, I) * N)`: reassociate_constant swaps the 2.0
             * with a constant N or a constant inside a product N */
            if n.product || n.konst.is_some() {
                return Err("a call to reflect whose N is a product or a constant (GLSL's reassociate_constant \
                            moves the body's 2.0)");
            }
            Body::Reflect
        }
        /* a constant argument: GLSL's constant folding and
         * reassociate_constant run into the body with it, which the
         * bodies here do not model */
        ("distance" | "faceforward" | "refract", _) if args.iter().any(|a| a.konst.is_some()) => {
            return Err("a call to distance, faceforward or refract with a constant argument (GLSL's constant \
                        folding runs into the body)")
        }
        ("distance", [p0, p1]) if width == 1 && (1..=4).contains(&p0.width) && p1.width == p0.width => Body::Distance,
        ("faceforward", [n, i, nref]) if n.width == width && i.width == width && nref.width == width => {
            Body::Faceforward
        }
        ("refract", [i, n, eta]) if i.width == width && n.width == width && eta.width == 1 => Body::Refract,
        ("mix", [x, y, a]) if x.width == width && y.width == width && gen(a) => Body::Mix,
        ("smoothstep", [e0, e1, x]) if x.width == width && gen(e0) && e1.width == e0.width => Body::Smoothstep,
        ("pow", [x, y]) if x.width == width && y.width == width => Body::Pow,
        ("log", [x]) if x.width == width => Body::Log,
        ("exp", [x]) if x.width == width => Body::Exp,
        ("step", [edge, x]) if x.width == width && gen(edge) => Body::Step,
        ("cross", [a, b]) if width == 3 && a.width == 3 && b.width == 3 => {
            if a.product || b.product {
                return Err("a call to cross of a product (GLSL's do_rebalance_tree reads through the body's \
                            swizzle)");
            }
            Body::Cross
        }
        ("clamp", [x, lo, hi]) if x.width == width && gen(lo) && hi.width == lo.width => {
            if x.minmax {
                return Err("a call to clamp of a min or max (GLSL's do_minmax_prune and do_rebalance_tree)");
            }
            let all = |a: &Arg, v: f32| a.konst.is_some_and(|k| k[..a.width as usize].iter().all(|&c| c == v));
            match (lo.konst, hi.konst) {
                /* is_zero and is_one compare as floats: -0.0 is zero */
                _ if all(lo, 0.0) && all(hi, 1.0) => Body::ClampSat,
                (None, None) => Body::ClampMinMax,
                _ => {
                    return Err("a call to clamp with constant bounds other than 0.0 and 1.0 (GLSL's \
                                do_minmax_prune and saturate rules)")
                }
            }
        }
        _ => return Err("a call to a built-in of an overload whose Mesa body is not translated"),
    };
    Ok(body)
}

/// How many times the body reads parameter `k` (each read a copy of the
/// argument's expression).
pub(super) fn reads(body: Body, k: usize) -> u8 {
    match (body, k) {
        (Body::Normalize, _) => 3,
        (Body::Length | Body::Reflect | Body::Cross, _) => 2,
        /* N in each branch */
        (Body::Faceforward, 0) => 2,
        /* I and N in n_dot_i and in the result; eta twice in k, twice in
         * the result */
        (Body::Refract, 0 | 1) => 2,
        (Body::Refract, 2) => 4,
        (Body::Smoothstep, 0) => 2,
        (Body::ClampSat, 1 | 2) => 0,
        _ => 1,
    }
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
    /// `load_const` of `x` at the bit size of `like`, made here.
    fn nir_imm(&mut self, x: f64, like: Val) -> Result<Val, PassError>;
    /// The operation `op` of `comps` lanes over `srcs`, read as given.
    fn alu(&mut self, op: NirOp, ctrl: u8, comps: u8, srcs: &[AluSrc]) -> Result<DefId, PassError>;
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
}

/// An operation of glsl_to_nir: its width the widest operand's, a float
/// operand of a vector operation broadcast.
fn op<S: Site>(s: &mut S, op: NirOp, ctrl: u8, srcs: &[Val]) -> Result<Val, PassError> {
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

/// Build `body` at `s`: the call's value, of `width` lanes.
pub(super) fn build<S: Site>(s: &mut S, body: Body, width: u8) -> Result<Val, PassError> {
    if !matches!(body, Body::Smoothstep | Body::Step | Body::Faceforward | Body::Refract) && !distance_temp(s, body) {
        s.expression();
    }
    match body {
        Body::Normalize => {
            let x = s.param(0)?;
            let (a, b) = (s.param(0)?, s.param(0)?);
            let d = dot(s, a, b)?;
            let r = op(s, NirOp::Frsq, 0, &[d])?;
            op(s, NirOp::Fmul, 0, &[x, r])
        }
        Body::NormalizeFloat => {
            let x = s.param(0)?;
            op(s, NirOp::Fsign, 0, &[x])
        }
        Body::Distance => build_distance(s),
        Body::Faceforward => build_faceforward(s, width),
        Body::Refract => build_refract(s, width),
        Body::Length => {
            let (a, b) = (s.param(0)?, s.param(0)?);
            let d = dot(s, a, b)?;
            op(s, NirOp::Fsqrt, 0, &[d])
        }
        /* floats: `2.0 * ((N * I) * N)` is one reduction of `*`, which
         * do_rebalance_tree makes `(2.0 * N) * (I * N)`
         * (opt_rebalance_tree.cpp:255-275), unless a precision conversion
         * of an argument (lower_precision runs before it,
         * glsl_parser_extras.cpp:2491-2497) is an operation of another
         * kind in the tree (:202-256) */
        Body::Reflect if width == 1 => {
            let i = s.param(0)?;
            let two = s.imm(2.0)?;
            let n = s.param(1)?;
            if s.converted(n) {
                return Err(refused(
                    "a call to reflect of floats whose N lower_precision converts (do_rebalance_tree leaves the \
                     body's product)",
                ));
            }
            let l = op(s, NirOp::Fmul, 0, &[two, n])?;
            let (i2, n2) = (s.param(0)?, s.param(1)?);
            if s.converted(i2) {
                return Err(refused(
                    "a call to reflect of floats whose I lower_precision converts (do_rebalance_tree leaves the \
                     body's product)",
                ));
            }
            let r = op(s, NirOp::Fmul, 0, &[i2, n2])?;
            let m = op(s, NirOp::Fmul, 0, &[l, r])?;
            op(s, NirOp::Fsub, 0, &[i, m])
        }
        Body::Reflect => {
            let i = s.param(0)?;
            let two = s.imm(2.0)?;
            let (n, i2) = (s.param(1)?, s.param(0)?);
            let d = dot(s, n, i2)?;
            let n2 = s.param(1)?;
            let m = op(s, NirOp::Fmul, 0, &[d, n2])?;
            let m = op(s, NirOp::Fmul, 0, &[two, m])?;
            op(s, NirOp::Fsub, 0, &[i, m])
        }
        Body::Mix => {
            let (x, y, a) = (s.param(0)?, s.param(1)?, s.param(2)?);
            op(s, NirOp::Flrp, 0, &[x, y, a])
        }
        Body::Pow => {
            let (x, y) = (s.param(0)?, s.param(1)?);
            op(s, NirOp::Fpow, 0, &[x, y])
        }
        Body::Log => {
            let x = s.param(0)?;
            let l = op(s, NirOp::Flog2, 0, &[x])?;
            let k = s.nir_imm(1.0 / core::f64::consts::LOG2_E, l)?;
            op(s, NirOp::Fmul, 0, &[l, k])
        }
        Body::Exp => {
            let x = s.param(0)?;
            let k = s.nir_imm(core::f64::consts::LOG2_E, x)?;
            let m = op(s, NirOp::Fmul, 0, &[x, k])?;
            op(s, NirOp::Fexp2, 0, &[m])
        }
        Body::Cross => {
            let a = s.param(0)?;
            let a = s.swizzle(a, &[1, 2, 0])?;
            let b = s.param(1)?;
            let b = s.swizzle(b, &[2, 0, 1])?;
            let l = op(s, NirOp::Fmul, 0, &[a, b])?;
            let a = s.param(0)?;
            let a = s.swizzle(a, &[2, 0, 1])?;
            let b = s.param(1)?;
            let b = s.swizzle(b, &[1, 2, 0])?;
            let r = op(s, NirOp::Fmul, 0, &[a, b])?;
            op(s, NirOp::Fsub, 0, &[l, r])
        }
        Body::ClampSat => {
            let x = s.param(0)?;
            op(s, NirOp::Fsat, MINMAX, &[x])
        }
        Body::ClampMinMax => {
            let (x, lo) = (s.param(0)?, s.param(1)?);
            let m = op(s, NirOp::Fmax, MINMAX, &[x, lo])?;
            let hi = s.param(2)?;
            op(s, NirOp::Fmin, MINMAX, &[m, hi])
        }
        Body::Step => {
            /* `t` is of x's type, the call's; `gequal(swizzle(x, i, 1),
             * edge)` reads x first. A lowered body's `b2f` is of its
             * float16 type (lower_precision) */
            let b2f = if s.lowered() { NirOp::B2f16 } else { NirOp::B2f32 };
            let t = s.temp_lanes(width, |s, i| {
                let x = s.param(1)?;
                let x = if width == 1 { x } else { s.swizzle(x, &[i])? };
                let e = s.param(0)?;
                let e = if e.width == 1 { e } else { s.swizzle(e, &[i])? };
                let c = op(s, NirOp::Fge, 0, &[x, e])?;
                op(s, b2f, 0, &[c])
            })?;
            s.expression();
            s.read(t)
        }
        Body::Smoothstep => {
            /* `t` is of x's type, the call's */
            let t = s.temp(width, |s| {
                let (x, e0) = (s.param(2)?, s.param(0)?);
                let a = op(s, NirOp::Fsub, 0, &[x, e0])?;
                let (e1, e0) = (s.param(1)?, s.param(0)?);
                let b = op(s, NirOp::Fsub, 0, &[e1, e0])?;
                let q = op(s, NirOp::Fdiv, 0, &[a, b])?;
                /* `clamp(q, 0.0, 1.0)` of ir_builder (min2(max2(..)),
                 * builtin_functions.cpp's smoothstep); GLSL's saturate
                 * rule does not take the fp16 constants of a lowered
                 * body (Mesa's print of a mediump smoothstep) */
                if s.lowered() {
                    let zero = s.imm(0.0)?;
                    let m = op(s, NirOp::Fmax, MINMAX, &[q, zero])?;
                    let one = s.imm(1.0)?;
                    return op(s, NirOp::Fmin, MINMAX, &[m, one]);
                }
                op(s, NirOp::Fsat, MINMAX, &[q])
            })?;
            s.expression();
            let (t0, t1) = (s.read(t)?, s.read(t)?);
            let three = s.imm(3.0)?;
            let two = s.imm(2.0)?;
            let t2 = s.read(t)?;
            let m = op(s, NirOp::Fmul, 0, &[two, t2])?;
            let d = op(s, NirOp::Fsub, 0, &[three, m])?;
            let m = op(s, NirOp::Fmul, 0, &[t1, d])?;
            op(s, NirOp::Fmul, 0, &[t0, m])
        }
    }
}

/// Distance of vectors: its `p` is a temporary of the body
/// (builtin_functions.cpp:7141-7145) read twice, a statement of its own.
fn distance_temp<S: Site>(s: &mut S, body: Body) -> bool {
    body == Body::Distance && s.arg_width(0) > 1
}

/// `abs(p0 - p1)`, or `p = p0 - p1; sqrt(dot(p, p))`.
fn build_distance<S: Site>(s: &mut S) -> Result<Val, PassError> {
    let n = s.arg_width(0);
    let sub = |s: &mut S| {
        let (p0, p1) = (s.param(0)?, s.param(1)?);
        op(s, NirOp::Fsub, 0, &[p0, p1])
    };
    if n == 1 {
        let d = sub(s)?;
        return op(s, NirOp::Fabs, 0, &[d]);
    }
    let p = s.temp(n, sub)?;
    s.expression();
    let (a, b) = (s.read(p)?, s.read(p)?);
    let d = dot(s, a, b)?;
    op(s, NirOp::Fsqrt, 0, &[d])
}

/// `if (dot(Nref, I) < 0.0) retval = N; else retval = -N;`, then the
/// return variable's read.
fn build_faceforward<S: Site>(s: &mut S, width: u8) -> Result<Val, PassError> {
    let r = s.branch(
        "faceforward_retval",
        width,
        |s| {
            let (nref, i) = (s.param(2)?, s.param(1)?);
            let d = dot(s, nref, i)?;
            let zero = s.imm(0.0)?;
            op(s, NirOp::Flt, 0, &[d, zero])
        },
        |s| s.param(0),
        |s| {
            let n = s.param(0)?;
            op(s, NirOp::Fneg, 0, &[n])
        },
    )?;
    s.expression();
    s.read(r)
}

/// refract's two temporaries and its `if`, then the return variable's
/// read.
fn build_refract<S: Site>(s: &mut S, width: u8) -> Result<Val, PassError> {
    let n_dot_i = s.temp(1, |s| {
        let (n, i) = (s.param(1)?, s.param(0)?);
        dot(s, n, i)
    })?;
    let k = s.temp(1, |s| {
        let one = s.imm(1.0)?;
        let eta = s.param(2)?;
        let eta2 = s.param(2)?;
        let one2 = s.imm(1.0)?;
        let (a, b) = (s.read(n_dot_i)?, s.read(n_dot_i)?);
        let sq = op(s, NirOp::Fmul, 0, &[a, b])?;
        let d = op(s, NirOp::Fsub, 0, &[one2, sq])?;
        let m = op(s, NirOp::Fmul, 0, &[eta2, d])?;
        let m = op(s, NirOp::Fmul, 0, &[eta, m])?;
        op(s, NirOp::Fsub, 0, &[one, m])
    })?;
    let r = s.branch(
        "refract_retval",
        width,
        |s| {
            let kk = s.read(k)?;
            let zero = s.imm(0.0)?;
            op(s, NirOp::Flt, 0, &[kk, zero])
        },
        |s| s.imm_vec(0.0, width),
        |s| {
            let (eta, i) = (s.param(2)?, s.param(0)?);
            let a = op(s, NirOp::Fmul, 0, &[eta, i])?;
            let eta = s.param(2)?;
            let nd = s.read(n_dot_i)?;
            let b = op(s, NirOp::Fmul, 0, &[eta, nd])?;
            let kk = s.read(k)?;
            let sq = op(s, NirOp::Fsqrt, 0, &[kk])?;
            let c = op(s, NirOp::Fadd, 0, &[b, sq])?;
            let n = s.param(1)?;
            let d = op(s, NirOp::Fmul, 0, &[c, n])?;
            op(s, NirOp::Fsub, 0, &[a, d])
        },
    )?;
    s.expression();
    s.read(r)
}

/// A refusal of the translation (from_ir's pass) while a body is built.
fn refused(what: &'static str) -> PassError {
    PassError::Refused { pass: super::from_ir::PASS, shape: what }
}
