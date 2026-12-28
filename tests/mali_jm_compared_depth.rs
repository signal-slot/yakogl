// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The depth textures a shadow look-up reads on a job manager's Mali (arch
//! 7), each described in place by `texture_of` (src/mali/backend.rs) with
//! nothing copied:
//!
//! - a float depth, R32F words, as Z32 under a compare: its reference is not
//!   clamped (`compared_float_depth`);
//! - a fixed-point depth as the Z24X8 UNORM words the GL core stores it in
//!   (`backend::fixed_depth_texfmt`), whose compare clamps the reference to
//!   [0, 1] (ES 3.0.6 3.8.15.1), with a compare or without.
//!
//! A command stream frontend's GPU has both in R32F and reads that whatever
//! the compare is. The descriptors are held to Mesa's by the scenes
//! tex_shadow and tex_shadow24 (tools/mali/panfrost/tests/gl_ref.rs); how
//! the words come about is src/gl's (draw/tests/textures.rs). One test, alone
//! in its process: which GPU is at hand is a process-wide switch.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_jm_compared_depth
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali"))]

use yakogl::backend::*;
use yakogl::mali::arena::Pool;
use yakogl::mali::backend::host_texture_of;
use yakogl_core::gpu::mali::set_job_manager;

const R32F: u32 = yakogl::mali::genxml::v10::Format::R32F.0;
const Z32: u32 = 0x4c;
const Z24X8: u32 = 0x4d;
const POOL: u64 = 0x10_0000;
const TEXELS: u64 = 0x20_0000;

/// GL_LESS and GL_NONE as `GlesTextureBind::compare_op` has them, and its
/// bit of a fixed-point depth.
const LESS: u8 = 1;
const NONE: u8 = 16;
const FIXED: u8 = 8;

#[test]
fn a_depth_texture_is_read_in_place_in_its_own_format() {
    /* a 2x2 array of three layers, rows of 16 texels (64 bytes) */
    let texels = [0u32; 16 * 2 * 3];
    let mut memory = vec![0u8; 0x1000];
    let mut describe = |format: u8, compare_op: u8| {
        let bind = GlesTextureBind {
            format,
            type_: GLES_TEXTYPE_2D_ARRAY,
            layers: 3,
            base_gpu: TEXELS,
            width: 2,
            height: 2 * 3,
            stride_texels: 16,
            bytes: size_of_val(&texels) as u32,
            compare_op,
            cpu: texels.as_ptr().cast(),
            ..GlesTextureBind::ZERO
        };
        let mut pool = Pool::new("data", POOL, &mut memory).unwrap();
        let t = host_texture_of(&bind, &mut pool).unwrap();
        assert_eq!((t.level[0].gpu, t.level[0].row_stride, t.faces), (TEXELS, 64, 3), "in place");
        t.format >> 12 & 0xff
    };

    set_job_manager(true);
    assert_eq!(fixed_depth_texfmt(), GLES_TEXFMT_Z24X8);
    assert_eq!(describe(GLES_TEXFMT_R32F, LESS), Z32, "a float depth under a compare");
    assert_eq!(describe(GLES_TEXFMT_R32F, NONE), R32F, "a float depth, or a colour, without one");
    for op in [LESS | FIXED, NONE | FIXED] {
        assert_eq!(describe(GLES_TEXFMT_Z24X8, op), Z24X8, "a fixed-point depth");
    }

    set_job_manager(false);
    assert_eq!(fixed_depth_texfmt(), GLES_TEXFMT_R32F);
    for op in [LESS, LESS | FIXED] {
        assert_eq!(describe(GLES_TEXFMT_R32F, op), R32F, "a command stream frontend's");
    }
}
