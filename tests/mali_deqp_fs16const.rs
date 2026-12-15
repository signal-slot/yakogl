// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_fs16const_*` reference
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim`; `tools/mali/nir_refs.sh` wrote the `.nir.sha`)
//! against the Mali online compiler: the programs of
//! `dEQP-GLES2.functional.shaders.random.scalar_conversion.{fragment,combined}.40`
//! and `random.texture.fragment.88`, as tools/cts/deqp-es2-programs.sh
//! captured them at VK-GL-CTS 93bca01.
//!
//! The three were refused as `MaliError::FragCoordMediump` (the catch-all
//! of `Fs::alu16`; none reads gl_FragCoord): a two-lane fp16 product or sum
//! over a narrowed integer's float against two different constants. Mesa
//! packs the pair's two constants into one FAU word: fragment.40's
//! `MKVEC.v2i16 r1, u4.w0.h0, r1^.h0` then `FMA.v2f16 r1, r1^, u4.w1,
//! r2^.neg` with `u4.w1 = 0xb800ba00` (-0.75, -0.5); texture.88's
//! `FADD_IMM.v2f16 r0, r0^, #0x42004000` (2.0, 3.0). `alu16` now makes the
//! pair of constants a `vec2` of two halves, which the selection reads as
//! that one word.
//!
//! The two scalar_conversion cases also subtract `b * a` of a mediump
//! varying: one-lane fp16 products of varying lanes beside the narrowed
//! pair. That route converts the varying lanes (`V2F32_TO_V2F16`) and pairs
//! the one-lane operations (`vectorize16`), the vector `vec2(1.75, f)` right
//! before the `FMA.v2f16` that reads it (`nir_move_copies`), so the FMA of
//! lanes x and y pushes its two constants first (`u3.w0`, `u3.w1`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fs16const
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references, each byte-equal.
const MATCHED: &[&str] = &["scalar_conversion_fragment_40", "scalar_conversion_combined_40", "texture_fragment_88"];

#[test]
fn every_reference_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_fs16const_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = MATCHED.iter().map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_fs16const_* reference has a test");
}

/// `vec4(-4, 3.25, 1.75, f) * vec4(e, -1, -0.75, -0.5) - b * a`, `f =
/// float(g)` of a mediump int uniform: `u4.w1 = 0xb800ba00`.
#[test]
fn scalar_conversion_fragment_40() {
    mali_ref::assert_matches("deqp_fs16const_scalar_conversion_fragment_40");
}

/// The same fragment shader beside the case's computing vertex shader.
#[test]
fn scalar_conversion_combined_40() {
    mali_ref::assert_matches("deqp_fs16const_scalar_conversion_combined_40");
}

/// `gl_FragColor + vec4(float(b), float(-2.5), int(7.0), a)`, `b =
/// float(int(d.y))`: the pair of the narrowed `float(b)` and a constant
/// plus two different constants, `FADD_IMM.v2f16 r0, r0^, #0x42004000`.
#[test]
fn texture_fragment_88() {
    mali_ref::assert_matches("deqp_fs16const_texture_fragment_88");
}
