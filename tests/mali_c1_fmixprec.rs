// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of the host measure's contract F-MIXPREC (plan #494,
//! item fix-c1-fmixprec; `src/shaderc/online/mali/nir_fs/mixprec.rs`): the
//! operator suite's `highp float res = kernel(in0)` of a highp varying's
//! lane, taken by the mediump `color`. Mesa computes the kernel at fp32 and
//! narrows where `color` takes it; the walk refused the shader as
//! MixedPrecision at the kernel's operand (`Fs::fp16_operand`) and at the
//! highp local's store (`highp_locals_copy`), though the rows it builds for
//! a varying's lane are those. They compile when the kernel is scalar and
//! its result reaches nothing but stores down to the mediump variable:
//! `sin`, `cos`, `log2`, `exp2`, `pow`, and `acos`'s polynomial (any
//! width), whose result the walk narrowed already.
//!
//! The `deqp_c1_fmixprec_*` references are the dEQP programs of the host
//! run (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`), drawn with
//! `tools/mali/deqp_ref.sh` (the shim, `--uniform-values`) twice with the
//! same bytes. The other six are committed references of the same
//! programs, byte for byte (drawn again here, the same words).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fmixprec
//! ```
//!
//! The two gate rows run the same file. With `mali-shader-nir` the shader
//! NIR path compiles the programs the old walks refuse below; the refusal
//! pins run only without it.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// One test per case: the test's name, then the reference
/// (`dEQP-GLES2.functional.shaders.operator.` the case's prefix).
macro_rules! pinned {
    ($($(#[$doc:meta])* $test:ident => $name:literal;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                mali_ref::assert_matches($name);
            }
        )*
    };
}

pinned! {
    /// `angle_and_trigonometry.acos.highp_float_fragment`: the polynomial
    /// at fp32, narrowed once, held by the highp `res`.
    acos_hp => "deqp_arith_op_angle_acos_fs_highp";
    /// `angle_and_trigonometry.acos.highp_vec2_fragment`.
    acos_vec2_hp => "deqp_c1_fmixprec_acos_vec2_hp";
    /// `angle_and_trigonometry.acos.highp_vec3_fragment`.
    acos_vec3_hp => "deqp_c1_fmixprec_acos_vec3_hp";
    /// `angle_and_trigonometry.acos.highp_vec4_fragment`.
    acos_vec4_hp => "deqp_c1_fmixprec_acos_vec4_hp";
    /// `angle_and_trigonometry.cos.highp_float_fragment`.
    cos_hp => "deqp_arith_op_angle_cos_fs_highp";
    /// `angle_and_trigonometry.sin.highp_float_fragment`.
    sin_hp => "deqp_arith_op_angle_sin_fs_highp";
    /// `exponential.exp2.highp_float_fragment`.
    exp2_hp => "deqp_highpfs_hp_exp2_float";
    /// `exponential.log2.highp_float_fragment`.
    log2_hp => "deqp_arith_op_exponential_log2_fs_highp";
    /// `exponential.pow.highp_float_fragment`: `exp2(in1 * log2(in0))`,
    /// both operands highp varyings' lanes.
    pow_hp => "deqp_arith_op_exponential_pow_fs_highp";
}

#[cfg(not(mali_snir))]
const VS: &str = "attribute highp vec4 a_position; attribute highp vec4 a_in0; varying highp vec4 v_in0; \
                  void main() { gl_Position = a_position; v_in0 = a_in0; }";

/// The fragment shader `body` makes with the highp varying `v_in0` is
/// still refused (as a mix of precisions, or by a gap that stands before
/// it): no words are made for it.
#[cfg(not(mali_snir))]
fn refused(body: &str) {
    let fs = format!("varying highp vec4 v_in0; void main() {{ {body} }}");
    assert!(mali_ref::compile_pair(VS, &fs).is_err(), "compiled: {fs}");
}

/// A highp reader of the kernel's result is fp32 arithmetic in Mesa's
/// program: no rows of this rule for it, so the shader stays refused.
/// (`sin`, `cos`, `log2` and `pow` with a highp reader are the highp
/// island's since plan #402 lower-mixprec-old, nir_fs/fold.rs `hp32_op`;
/// `exp2` alone is not the island's.)
#[test]
#[cfg(not(mali_snir))]
fn a_highp_reader_of_the_kernel_stays_refused() {
    refused(
        "highp float in0 = v_in0.z; highp float res = exp2(in0); res = res * 2.0; \
         mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0); color.x = res; gl_FragColor = color;",
    );
    refused(
        "highp float in0 = v_in0.z; highp float res = acos(in0); highp float t = res + in0; \
         mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0); color.x = t; gl_FragColor = color;",
    );
}

/// A vector kernel's narrowings are paired another way: not this rule's.
/// (A vector `sin`, `cos`, `log2` or `pow` is the highp island's,
/// deqp_highpfs_hp_sin_vec2 in tests/mali_deqp_c/mali_deqp_highpfs.rs; a vector `exp2`
/// has no rule, deqp_highpfs_hp_exp2_vec2.)
#[test]
#[cfg(not(mali_snir))]
fn a_vector_kernel_stays_refused() {
    refused(
        "highp vec2 in0 = v_in0.wy; highp vec2 res = exp2(in0); \
         mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0); color.yz = res; gl_FragColor = color;",
    );
}

/// With `mali-shader-nir` the shader NIR path compiles the same two
/// programs (a highp reader of `exp2`'s result, a vector `exp2`) that the
/// old walks refuse above. No Mesa reference of them is in the tree, so
/// here they only compile.
#[cfg(mali_snir)]
#[test]
fn the_shader_nir_path_compiles_what_the_old_walks_refuse() {
    let vs = "attribute highp vec4 a_position; attribute highp vec4 a_in0; varying highp vec4 v_in0; \
              void main() { gl_Position = a_position; v_in0 = a_in0; }";
    for body in [
        "highp float in0 = v_in0.z; highp float res = exp2(in0); res = res * 2.0; \
         mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0); color.x = res; gl_FragColor = color;",
        "highp vec2 in0 = v_in0.wy; highp vec2 res = exp2(in0); \
         mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0); color.yz = res; gl_FragColor = color;",
    ] {
        let fs = format!("varying highp vec4 v_in0; void main() {{ {body} }}");
        if let Err(e) = mali_ref::compile_pair(vs, &fs) {
            panic!("the shader NIR path refuses: {fs}: {e}");
        }
    }
}
