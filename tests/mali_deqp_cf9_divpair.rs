// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cf9_divpair_*` (plan #494, item
//! fix-cf9-divpair, contract CF9 of design-colourform-owners): a quotient
//! pair beside a splat reciprocal (`v / s` of a `vec4` or a matrix by a
//! `float`) whose dividend is not the load's first pair in order, the
//! refusal "a gl_FragColor lane other than the varying's own lane or a
//! constant" at `divided_pair` (src/shaderc/online/mali/nir_fs/lanes.rs).
//! Each pair is a dEQP-GLES2 `shaders.matrix.div` or
//! `shaders.operator.binary_operator.div*` fragment case's verbatim (the
//! host dEQP program set of VK-GL-CTS 93bca01), drawn with
//! `tools/mali/deqp_ref.sh` (drm-shim, `--uniform-values`):
//!
//! ```text
//! reference      dEQP-GLES2.functional.shaders.*
//! vec4_div_*    operator.binary_operator.div.{lowp,mediump}_vec4_float_fragment
//! vec4_divae_*  operator.binary_operator.div_assign_effect.*_vec4_float_fragment
//! vec4_divar_*  operator.binary_operator.div_assign_result.*_vec4_float_fragment
//! mat3_const_*  matrix.div.const_{lowp,mediump}_mat3_float_fragment (lp: program ae84df61ca5f019e)
//! mat3_uniform_* matrix.div.uniform_{lowp,mediump}_mat3_float_fragment
//! mat4_const_*  matrix.div.const_{lowp,mediump}_mat4_float_fragment
//! mat4_dyn_lp   matrix.div.dynamic_lowp_mat4_float_fragment
//! ```
//!
//! [`LOWERED`] are byte-equal. The others stay refused at the same site,
//! each for a cause outside `divided_pair` (the `#[ignore]`d tests and
//! [`still_refused`]): `vec4_diva*` multiply the quotient by a constant,
//! which Mesa moves onto the dividend before the reciprocal; `mat4_const_*`
//! sum `1.0 * r` terms, which Mesa folds to bare reciprocals and adds; the
//! dividend of `mat4_dyn_lp` is two lanes of two columns (`Leaf::Pack`).
//! `contract` checks every `deqp_cf9_divpair_*` reference on disk
//! (`mali_ref::assert_contract`). The lowering that lifts one adds it to
//! [`LOWERED`] and drops its `#[ignore]` in the same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cf9_divpair
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references byte-equal now, without the `deqp_cf9_divpair_` prefix.
const LOWERED: &[&str] =
    &["vec4_div_lp", "vec4_div_mp", "mat3_const_lp", "mat3_const_mp", "mat3_uniform_lp", "mat3_uniform_mp"];

/// The references still refused at `divided_pair`.
const REFUSED: &[&str] = &[
    "vec4_divae_lp",
    "vec4_divae_mp",
    "vec4_divar_lp",
    "vec4_divar_mp",
    "mat4_const_lp",
    "mat4_const_mp",
    "mat4_dyn_lp",
];

/// The contract of every `deqp_cf9_divpair_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_cf9_divpair_", LOWERED, &[]);
}

/// Each of [`REFUSED`] is refused as the colour form, never compiled to
/// other words than Mesa's.
#[test]
fn still_refused() {
    for n in REFUSED {
        mali_ref::assert_refused_ref(
            &format!("deqp_cf9_divpair_{n}"),
            "a gl_FragColor lane other than the varying's own lane or a constant",
        );
    }
}

macro_rules! byte_equal {
    ($($n:ident),* $(,)?) => {$(
        #[test]
        fn $n() {
            mali_ref::assert_matches(concat!("deqp_cf9_divpair_", stringify!($n)));
        }
    )*};
}

macro_rules! refused {
    ($($n:ident),* $(,)?) => {$(
        #[test]
        #[ignore = "refused as a gap; checked by contract and still_refused"]
        fn $n() {
            mali_ref::assert_matches(concat!("deqp_cf9_divpair_", stringify!($n)));
        }
    )*};
}

/* `v_in0.yzwx / v_in1.x`: the load's pairs, (x, y) through `.h10`, each
 * times the reciprocal's `.h00`, then the colour's two `MKVEC.v2i16` */
byte_equal!(vec4_div_lp, vec4_div_mp);
/* `res[0] + res[1] + res[2]` of a constant or a uniform `mat3` over a
 * float: the columns' sum, then one `FMA.v2f16 r, r0.h00, sum` */
byte_equal!(mat3_const_lp, mat3_const_mp, mat3_uniform_lp, mat3_uniform_mp);
refused!(vec4_divae_lp, vec4_divae_mp, vec4_divar_lp, vec4_divar_mp, mat4_const_lp, mat4_const_mp, mat4_dyn_lp);
