// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the bodies of normalize, length,
//    reflect, mix, step, smoothstep, pow, cross, clamp, tan and atan)
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_builder.cpp (clamp, lrp)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_atan, nir_atan2)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.h (nir_copysign)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc. (nir_builtin_builder.c, nir_builtin_builder.h)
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
    /// `sqrt(dot(x, x))` of a vector (:7121-7129).
    Length,
    /// `I - 2.0 * (dot(N, I) * N)` of vectors (:7217-7227).
    Reflect,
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
    /// `sin(theta) / cos(theta)` (builtin_functions.cpp:6511-6519).
    Tan,
    /// `ir_unop_atan` of the parameter (:6656), which glsl_to_nir makes
    /// with `nir_atan` (glsl_to_nir.cpp:2370-2372,
    /// nir_builtin_builder.c:250-298): [`atan`].
    Atan,
    /// `ir_binop_atan2` of the parameters `y` and `x` (builtin_functions.cpp
    /// :6867-6871), which glsl_to_nir makes with `nir_atan2`
    /// (glsl_to_nir.cpp:2568-2569, nir_builtin_builder.c:300-393):
    /// [`atan2`].
    Atan2,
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
        ("normalize", _) => return Err("a call to normalize of a float (Mesa's body is sign(x), not translated yet)"),
        ("length", [x]) if (2..=4).contains(&x.width) && width == 1 => Body::Length,
        ("length", _) => return Err("a call to length of a float (Mesa's body is sqrt(x * x), not translated yet)"),
        ("reflect", [i, n]) if vector(i) && vector(n) => {
            /* `2.0 * (dot(N, I) * N)`: reassociate_constant swaps the 2.0
             * with a constant N or a constant inside a product N */
            if n.product || n.konst.is_some() {
                return Err("a call to reflect whose N is a product or a constant (GLSL's reassociate_constant \
                            moves the body's 2.0)");
            }
            Body::Reflect
        }
        ("reflect", _) => return Err("a call to reflect of floats (Mesa's body is not translated yet)"),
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
        ("tan", [x]) if x.width == width => Body::Tan,
        /* the one-argument overload; atan(y, x) is ir_binop_atan2 */
        ("atan", [x]) if x.width == width => Body::Atan,
        ("atan", [y, x]) if y.width == width && x.width == width => Body::Atan2,
        _ => return Err("a call to a built-in of an overload whose Mesa body is not translated"),
    };
    Ok(body)
}

/// How many times the body reads parameter `k` (each read a copy of the
/// argument's expression).
pub(super) fn reads(body: Body, k: usize) -> u8 {
    match (body, k) {
        (Body::Normalize, _) => 3,
        (Body::Length | Body::Reflect | Body::Cross | Body::Tan, _) => 2,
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
    /// A `load_const` of one component of `bits` bits whose value is `v`
    /// (`nir_imm_intN_t`, `nir_imm_floatN_t` of a value made by
    /// [`imm_float`]): a constant glsl_to_nir's builder makes, not an
    /// `ir_constant`.
    fn load_const(&mut self, bits: u8, v: u64) -> Result<Val, PassError>;
    /// A read of the temporary `t`.
    fn read(&mut self, t: VarId) -> Result<Val, PassError>;
    /// Where the call's expression starts, after any statement of its own.
    fn expression(&mut self);
    /// The body is `lower_precision`'s lowered copy (from_ir/precision.rs):
    /// its values are 16-bit.
    fn lowered(&self) -> bool;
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
        2 => NirOp::Fdot2,
        3 => NirOp::Fdot3,
        _ => NirOp::Fdot4,
    };
    op(s, o, 0, &[a, b])
}

const MINMAX: u8 = fp::PRESERVE_NAN | fp::PRESERVE_INF;

/// `nir_const_value_for_float` of `x` at `bits` (nir.c): an fp16 one by
/// `_mesa_float_to_half` of the float.
fn imm_float(x: f32, bits: u8) -> u64 {
    if bits == 16 {
        u64::from(super::fold_helpers::float_to_half(x))
    } else {
        u64::from(x.to_bits())
    }
}

/// `nir_atan` (nir_builtin_builder.c:250-298) of `y`, in its order, fast
/// math (glsl_to_nir's `fp_math_ctrl` of an expression that is not exact,
/// glsl_to_nir.cpp:1901). Its constants are the builder's `load_const`s of
/// `y`'s bit size; the sign fix-up is `nir_copysign`'s integer form
/// (nir_builtin_builder.h:147-165: Bifrost has integers).
fn atan<S: Site>(s: &mut S, y: Val) -> Result<Val, PassError> {
    atan_ctrl(s, y, 0)
}

/// [`atan`] of the builder's `fp_math_ctrl` `ctrl` (nir_atan2's, which
/// calls it).
fn atan_ctrl<S: Site>(s: &mut S, y: Val, ctrl: u8) -> Result<Val, PassError> {
    let bits = if s.lowered() { 16 } else { 32 };
    let abs = op(s, NirOp::Fabs, ctrl, &[y])?;
    /* nir_fle_imm: `1.0 >= |y|` */
    let one = s.load_const(bits, imm_float(1.0, bits))?;
    let le_1 = op(s, NirOp::Fge, ctrl, &[one, abs])?;
    let rcp = op(s, NirOp::Frcp, ctrl, &[y])?;
    let u = op(s, NirOp::Bcsel, ctrl, &[le_1, y, rcp])?;
    /* `coeffs[]`, Mesa's float literals -0.0121323213173444f,
     * 0.0536813784310406f, -0.1173503194786851f, 0.1938924977115610f,
     * -0.3326756418091246f and 0.9999793128310355f, as the f32s they are */
    const COEFFS: [f32; 6] = [-0.012_132_321_5, 0.053_681_377, -0.117_350_32, 0.193_892_5, -0.332_675_64, 0.999_979_3];
    let x_2 = op(s, NirOp::Fmul, ctrl, &[u, u])?;
    let mut res = s.load_const(bits, imm_float(COEFFS[0], bits))?;
    for &c in &COEFFS[1..] {
        /* nir_ffma_weak_imm2 */
        let k = s.load_const(bits, imm_float(c, bits))?;
        res = op(s, NirOp::FfmaWeak, ctrl, &[res, x_2, k])?;
    }
    /* `nir_bcsel(b, le_1, imm(0), imm(-M_PI_2))`: the arguments as GCC
     * evaluates them, the last first */
    let half_pi = s.load_const(bits, imm_float(-core::f64::consts::FRAC_PI_2 as f32, bits))?;
    let zero = s.load_const(bits, imm_float(0.0, bits))?;
    let bias = op(s, NirOp::Bcsel, ctrl, &[le_1, zero, half_pi])?;
    let abs_u = op(s, NirOp::Fabs, ctrl, &[u])?;
    let tmp = op(s, NirOp::FfmaWeak, ctrl, &[abs_u, res, bias])?;
    /* nir_copysign: `(x & ~sign) | (y & sign)` */
    let sign = 1u64 << (bits - 1);
    let ms = s.load_const(bits, sign)?;
    let mv = s.load_const(bits, sign - 1)?;
    let ys = op(s, NirOp::Iand, ctrl, &[y, ms])?;
    let xv = op(s, NirOp::Iand, ctrl, &[tmp, mv])?;
    op(s, NirOp::Ior, ctrl, &[xv, ys])
}

/// `nir_atan2` (nir_builtin_builder.c:300-393) of `y` and `x`, in its
/// order: the operands of a call in C as GCC evaluates them, the last
/// first (as [`atan`]'s bias). Every operation preserves signed zeros and
/// infinities (:312-313), the nested [`atan`] too; the constants are the
/// builder's `load_const`s of the operands' bit size.
fn atan2<S: Site>(s: &mut S, y: Val, x: Val) -> Result<Val, PassError> {
    const CTRL: u8 = fp::PRESERVE_SIGNED_ZERO | fp::PRESERVE_INF;
    let bits = if s.lowered() { 16 } else { 32 };
    let zero = s.load_const(bits, imm_float(0.0, bits))?;
    let one = s.load_const(bits, imm_float(1.0, bits))?;
    let flip = op(s, NirOp::Fge, CTRL, &[zero, x])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let sv = op(s, NirOp::Bcsel, CTRL, &[flip, abs_x, y])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let t = op(s, NirOp::Bcsel, CTRL, &[flip, y, abs_x])?;
    /* `nir_bcsel(b, nir_fge_imm(b, nir_fabs(b, t), huge_val), imm(0.25),
     * one)`: the 0.25 first */
    let quarter = s.load_const(bits, imm_float(0.25, bits))?;
    let abs_t = op(s, NirOp::Fabs, CTRL, &[t])?;
    let huge = s.load_const(bits, imm_float(if bits >= 32 { 1e18 } else { 16384.0 }, bits))?;
    let big = op(s, NirOp::Fge, CTRL, &[abs_t, huge])?;
    let scale = op(s, NirOp::Bcsel, CTRL, &[big, quarter, one])?;
    let scaled_t = op(s, NirOp::Fmul, CTRL, &[t, scale])?;
    let rcp_scaled_t = op(s, NirOp::Frcp, CTRL, &[scaled_t])?;
    /* `nir_fmul(b, nir_fabs(b, nir_fmul(b, s, scale)), nir_fabs(b,
     * rcp_scaled_t))`: the second factor first */
    let abs_rcp = op(s, NirOp::Fabs, CTRL, &[rcp_scaled_t])?;
    let scaled_s = op(s, NirOp::Fmul, CTRL, &[sv, scale])?;
    let abs_s = op(s, NirOp::Fabs, CTRL, &[scaled_s])?;
    let abs_s_over_t = op(s, NirOp::Fmul, CTRL, &[abs_s, abs_rcp])?;
    /* `nir_feq(b, nir_fabs(b, x), nir_fabs(b, y))`: |y| first */
    let abs_y = op(s, NirOp::Fabs, CTRL, &[y])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let same = op(s, NirOp::Feq, CTRL, &[abs_x, abs_y])?;
    let tan = op(s, NirOp::Bcsel, CTRL, &[same, one, abs_s_over_t])?;
    /* `nir_ffma_weak_imm1(b, nir_b2fN(b, flip, bit_size), M_PI_2,
     * nir_atan(b, tan))`: the arctangent first */
    let at = atan_ctrl(s, tan, CTRL)?;
    let flipf = op(s, if bits == 16 { NirOp::B2f16 } else { NirOp::B2f32 }, CTRL, &[flip])?;
    let half_pi = s.load_const(bits, imm_float(core::f64::consts::FRAC_PI_2 as f32, bits))?;
    let arc = op(s, NirOp::FfmaWeak, CTRL, &[flipf, half_pi, at])?;
    /* `nir_bcsel(b, nir_flt(b, nir_fmin(b, y, rcp_scaled_t), zero),
     * nir_fneg(b, arc), arc)`: the negation first */
    let neg = op(s, NirOp::Fneg, CTRL, &[arc])?;
    let min = op(s, NirOp::Fmin, CTRL, &[y, rcp_scaled_t])?;
    let lt = op(s, NirOp::Flt, CTRL, &[min, zero])?;
    op(s, NirOp::Bcsel, CTRL, &[lt, neg, arc])
}

/// Build `body` at `s`: the call's value, of `width` lanes.
pub(super) fn build<S: Site>(s: &mut S, body: Body, width: u8) -> Result<Val, PassError> {
    if !matches!(body, Body::Smoothstep | Body::Step) {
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
        Body::Length => {
            let (a, b) = (s.param(0)?, s.param(0)?);
            let d = dot(s, a, b)?;
            op(s, NirOp::Fsqrt, 0, &[d])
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
        Body::Tan => {
            let x = s.param(0)?;
            let sin = op(s, NirOp::Fsin, 0, &[x])?;
            let x = s.param(0)?;
            let cos = op(s, NirOp::Fcos, 0, &[x])?;
            op(s, NirOp::Fdiv, 0, &[sin, cos])
        }
        Body::Atan => {
            let y = s.param(0)?;
            atan(s, y)
        }
        Body::Atan2 => {
            let y = s.param(0)?;
            let x = s.param(1)?;
            atan2(s, y, x)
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
