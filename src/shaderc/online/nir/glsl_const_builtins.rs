// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2010-2015 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the bodies of radians, degrees,
//    step, smoothstep, mix and matrixCompMult)
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_expression_operation.py (the C expressions of
//    mul, sub, div, min, max, gequal, b2f and lrp)
// Upstream-Copyright: Copyright (C) 2010-2015 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The constant calls of `radians`, `degrees`, `step`, `smoothstep`, `mix`
//! and `matrixCompMult` as GLSL evaluates them (glsl_const.rs, the
//! module's doc): `ast_function.cpp` runs the built-in's body on the
//! constant arguments (`ir_function_signature::constant_expression_value`,
//! ir_constant_expression.cpp:1170-1240), each `ir_expression` of it the C
//! expression of ir_expression_operation.py on `float`, rounded once per
//! operation, in the body's order. A float argument of a vector call is
//! broadcast (the operation's scalar operand, `c0`/`c1`/`c2` of 0).

use crate::shaderc::online::ir::{AluOp, Module, Op, Src, ValueId};

/// `MIN2` and `MAX2` (src/util/macros.h), GLSL's `min` and `max`
/// (ir_expression_operation.py), so a NaN operand gives the other one.
fn min2(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}

fn max2(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}

/// `x`'s lanes `0..w`, each `f` of the arguments' lanes.
fn each(x: &[[f32; 4]], w: usize, f: &dyn Fn(&[f32; 3]) -> f32) -> [f32; 4] {
    let mut r = [0f32; 4];
    for c in 0..w.min(4) {
        let mut a = [0f32; 3];
        for (j, xj) in x.iter().enumerate().take(3) {
            a[j] = xj[c];
        }
        r[c] = f(&a);
    }
    r
}

/// The constant call of the built-in `name` on the arguments' lanes `x`
/// (over the result's `w` lanes): `None` for a built-in this file does not
/// evaluate.
pub(super) fn call(name: &str, x: &[[f32; 4]], w: usize) -> Option<[f32; 4]> {
    Some(match (name, x.len()) {
        /* `mul(x, IMM_FP(type, 0.0174532925f))` (builtin_functions.cpp
         * :6486-6495): the literal rounded to float, which is the float
         * 0.017453292 names */
        ("radians", 1) => each(x, w, &|a| a[0] * 0.017_453_292_f32),
        /* `mul(x, IMM_FP(type, 57.29578f))` (:6497-6505) */
        ("degrees", 1) => each(x, w, &|a| a[0] * 57.295_78_f32),
        /* `b2f(gequal(x, edge))`, lane by lane (:6758-6795) */
        ("step", 2) => each(x, w, &|a| if a[1] >= a[0] { 1.0 } else { 0.0 }),
        /* `t = clamp((x - edge0) / (edge1 - edge0), 0.0, 1.0)`, then
         * `t * (t * (3.0 - 2.0 * t))` (:6805-6825); ir_builder's clamp is
         * `min(max(a, b), c)` */
        ("smoothstep", 3) => each(x, w, &|a| {
            let t = min2(max2((a[2] - a[0]) / (a[1] - a[0]), 0.0), 1.0);
            t * (t * (3.0 - 2.0 * t))
        }),
        /* `lrp(x, y, a)` (:6723-6733): `x * (1.0f - a) + (y * a)`
         * (ir_expression_operation.py, lrp) */
        ("mix", 3) => each(x, w, &|a| a[0] * (1.0 - a[2]) + a[1] * a[2]),
        _ => return None,
    })
}

/// One column of a constant `matrixCompMult(x, y)`: the column `v` the
/// front end made is `fmul(x[i], y[i])` (lower.rs), and the body assigns
/// `z[i] = mul(x[i], y[i])` (builtin_functions.cpp:7260-7273), so the
/// column is the product of its two operands' lanes. `lanes` reads a
/// source's constant lanes; `Err` passes its refusal or no-constant on.
pub(super) fn matrix_comp_mult<E>(
    m: &Module<'_>,
    v: ValueId,
    w: usize,
    lanes: &dyn Fn(Src) -> Result<[f32; 4], E>,
) -> Option<Result<[f32; 4], E>> {
    let Some(&Op::Alu(AluOp::Fmul, [a, b, _])) = m.def(v) else { return None };
    let x = match (lanes(a), lanes(b)) {
        (Ok(a), Ok(b)) => [a, b],
        (Err(e), _) | (_, Err(e)) => return Some(Err(e)),
    };
    Some(Ok(each(&x, w, &|a| a[0] * a[1])))
}
