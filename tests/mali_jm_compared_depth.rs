// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The depth textures a shadow look-up reads on a job manager's Mali (arch
//! 7): the GL core keeps every depth texture as R32F words, and
//! `texture_of` (src/mali/backend.rs `compared_depth`) describes
//!
//! - a float depth in place, as Z32: its reference is not clamped;
//! - a fixed-point depth from a copy of Z24X8 UNORM words, whose compare
//!   clamps the reference to [0, 1] (ES 3.0.6 3.8.15.1), every level and
//!   layer of it;
//! - either one without a compare in place, as the R32F it is.
//!
//! A command stream frontend's GPU reads R32F in place whatever the compare
//! is. The descriptors are held to Mesa's by the scenes tex_shadow and
//! tex_shadow24 (tools/mali/panfrost/tests/gl_ref.rs); here are the copy's
//! words. One test, alone in its process: which GPU is at hand is a
//! process-wide switch.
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
fn a_compare_reads_the_depth_s_own_format() {
    /* a 2x2 array of three layers, rows of 16 texels (64 bytes) */
    let mut texels = [0f32; 16 * 2 * 3];
    let values = [0.0, 1.0, 0.5, 0.25, 1.0 / 65535.0, 65534.0 / 65535.0, 1.0 / 16_777_215.0, 0.75, 0.1, 0.2, 0.3, 0.9];
    for (i, v) in values.iter().enumerate() {
        texels[i / 2 * 16 + i % 2] = *v;
    }
    let bind = |compare_op: u8| GlesTextureBind {
        format: GLES_TEXFMT_R32F,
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
    let mut memory = vec![0u8; 0x1000];
    let mut describe = |op: u8| {
        let mut pool = Pool::new("data", POOL, &mut memory).unwrap();
        let t = host_texture_of(&bind(op), &mut pool).unwrap();
        (t.format >> 12 & 0xff, t.level[0], t.faces)
    };

    set_job_manager(true);
    let (format, level, faces) = describe(LESS);
    assert_eq!((format, level.gpu, level.row_stride, faces), (Z32, TEXELS, 64, 3), "a float depth in place");
    let (r32f, level, _) = describe(NONE | FIXED);
    assert_eq!(level.gpu, TEXELS, "no compare, in place");
    assert!(r32f != Z32 && r32f != Z24X8);
    let (format, copy, faces) = describe(LESS | FIXED);
    assert_eq!((format, copy.row_stride, faces), (Z24X8, 64, 3), "a fixed-point depth copied");

    set_job_manager(false);
    for op in [LESS, LESS | FIXED] {
        let (format, level, _) = describe(op);
        assert_eq!((format, level.gpu), (r32f, TEXELS), "a command stream frontend's");
    }

    let at = (copy.gpu - POOL) as usize;
    for (i, v) in values.iter().enumerate() {
        let o = at + i / 2 * 64 + i % 2 * 4;
        let word = u32::from_le_bytes(memory[o..o + 4].try_into().unwrap());
        assert_eq!(word, (f64::from(*v) * 16_777_215.0).round() as u32, "texel {i}, {v}");
    }
}
