// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! `fragment_ops.interaction.basic_shader` cases of contracts F-FO-OB
//! (`.6`, `.26`), F-FO-MA (`.95`) and F-FO-MB (`.80`) (plan #494, item
//! fix-c1-fobasic; `src/shaderc/online/mali/nir_fs/fo_basic.rs`), which the
//! operand-form gate of `select` refused (`FsOperandForm`).
//!
//! - `.6` and `.26`: `x - vec4(.., lane, k)`. Mesa negates the `vec2` of
//!   the lane and `k` whole, a source modifier of the colour word's sum
//!   (`FADD.v2f16 r1, r2^, r1^.neg`), where the pair graph held the late
//!   rule's product by `(-1.0, 1.0)` (`Op@AddB`).
//! - `.95`: `vec2(c.z, 1.0) + vec2(2.0, -0.0)` once the link folds `c.w`.
//!   Mesa's `fadd(x, -0.0)` is `x`, so the lane's sum is alone
//!   (`FADD.v2f16 r0, r0^.h00, 0x40000000.h11`) and the word packs it with
//!   1.0, which ATEST reads (`Mk@AddA`).
//! - `.80`: the old walks refuse it, the shader NIR path gives Mesa's words
//!   (see [`bs80`]).
//!
//! The same two forms make three more programs byte-equal:
//! `shaders.random.conditionals.{combined,fragment}.93` and
//! `shaders.random.swizzle.fragment.40`. Every other program of the
//! dEQP-GLES2 corpus (`deqp-es2-programs-da11eb6b`) compiles to the same
//! words as before, or is refused as before.
//!
//! The references are the corpus' programs byte for byte. `deqp_c1_fobasic_*`
//! were drawn with `tools/mali/deqp_ref.sh --instrument shim`;
//! `deqp_posvary_flat_sep_kau_bs26` and `deqp_fsopform_ma_inter_95` were
//! already committed.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fobasic
//! ```
//!
//! The two gate rows run the same file. Without `mali-shader-nir` the old
//! walks compile `.6`, `.26` and `.95` byte-equal and refuse `.80` as an
//! operand form. With the feature (the second gate row) the shader NIR path
//! compiles all four byte-equal to Mesa, `.80` included; the refusal arm of
//! `bs80` runs only without it.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// What every `MaliError::FsOperandForm` refusal says.
const OPERAND_FORM: &str = "a fragment shader operand of a form or in a place no reference draws";

/// One test per case lowered: the test's name, then the reference.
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
    /// `basic_shader.26` (F-FO-OB): `b - vec4(0.5, -7.5, e, -6.75)`,
    /// `MKVEC.v2i16 r1, r1^.h0, u2.w0.h0` of `(e, -6.75)`, then `FADD.v2f16
    /// r1, r2^, r1^.neg`.
    bs26 => "deqp_posvary_flat_sep_kau_bs26";
    /// `basic_shader.95` (F-FO-MA).
    bs95 => "deqp_fsopform_ma_inter_95";
    /// `shaders.random.conditionals.combined.93`.
    cond_comb93 => "deqp_c1_fobasic_cond_comb93";
    /// `shaders.random.conditionals.fragment.93`.
    cond_frag93 => "deqp_c1_fobasic_cond_frag93";
    /// `shaders.random.swizzle.fragment.40`.
    swz_frag40 => "deqp_c1_fobasic_swz_frag40";
}

/// `basic_shader.6` (F-FO-OB): `d - vec4(-3.5, c, b, a)`. The fragment
/// program is Mesa's (`MKVEC.v2i16 r0, r0^.h0, u2.w0.h0` of `(b, -7.0)`,
/// `FADD.v2f16 r0, u2.w1, r0^.neg`). The vertex program is not: Mesa builds
/// the varying `b = float(f) - float(-3)` of a mediump int uniform at fp16
/// (`FADD.f32 r0.h0`, `FADD.v2f16 r0, r0^.h00, u6.w0`, `F16_TO_F32`), ours
/// at fp32 (`FADD_IMM.f32`). That is a vertex cause, not this item's: a
/// vertex program that is Mesa's too is printed, not a failure.
/// With `mali-shader-nir` the shader NIR path builds the whole program,
/// its flat varying included (plan #494 item flat-vary-b), and both stages
/// are Mesa's.
#[test]
fn bs6() {
    let r = mali_ref::Reference::load("deqp_c1_fobasic_bs6");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("basic_shader.6 compiles");
    let d = mali_ref::differences(&r, &pair);
    assert!(d.iter().all(|m| !m.starts_with("fs")), "basic_shader.6's fragment program differs:\n{}", d.join("\n"));
    if cfg!(mali_snir) {
        assert!(d.is_empty(), "basic_shader.6 differs on the shader NIR path:\n{}", d.join("\n"));
    } else if d.is_empty() {
        println!("basic_shader.6 is byte-equal now: pin it whole");
    }
}

/// `basic_shader.80` (F-FO-MB): `k * k`. The old walks (without
/// `mali-shader-nir`) refuse it as an operand form; the shader NIR path
/// (with the feature) gives Mesa's words and this test byte-compares it.
/// The old walks' refusal: the `vec2(k.z, 0.5)` squared (`Mk@MulB`) is ours alone. `k.w` is
/// 0.5 on both sides of the vertex shader's if; our link folds it into the
/// fragment shader. Mesa's link runs before the if is flattened, so its
/// vertex shader stores `k.w` and its fragment shader loads all four lanes
/// (`LD_VAR_BUF_IMM.f32.slot0.v4`, `V2F32_TO_V2F16 r1, r2^, r3^`, `FMA.v2f16
/// r1, r1^, r1^, 0x0.neg`). Making the old walks match is the link's work.
/// Admitted with other words than Mesa's, it fails; byte-equal, it is
/// printed (`mali_ref::assert_held`).
#[test]
fn bs80() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches("deqp_c1_fobasic_bs80");
        return;
    }
    mali_ref::assert_held("deqp_c1_fobasic_bs80", OPERAND_FORM);
}
