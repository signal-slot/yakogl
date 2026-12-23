// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GC7000's SAMP_CTRL0 depth compare, through the vivante crate's public
//! encoder (`vivante::texture::emit_textures`): `GlesTextureBind::compare_op`
//! in, the SAMP_CTRL0 word out of the recorded command stream. The expected
//! values are written from GL's meaning (op = GL function - GL_NEVER) and the
//! hardware's register layout (COMPARE_ENABLE bit 17, COMPARE_FUNC bits
//! 18-20), not read back from the encoder's table.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --lib shadow_compare
//! ```

use crate::backend::{GlesDraw, GlesTextureBind, GLES_TEXFMT_R32F, GLES_TEXFMT_RGBA8};
use crate::osal::OsalGpuMem;
use crate::shaderc::ShcShader;
use crate::vivante::cmd::GcCmd;
use crate::vivante::regs::nte_descriptor_samp_ctrl0;
use crate::vivante::state::{GcDraw, GcFrame};
use crate::vivante::texture::emit_textures;

const ENABLE: u32 = 1 << 17;
const FUNC_SHIFT: u32 = 18;
const COMPARE_BITS: u32 = ENABLE | 7 << FUNC_SHIFT;
/// Mesa's TEXTURE_COMPARE_FUNC_* values for GL_NEVER .. GL_ALWAYS
/// (common_3d.xml.h: NEVER 7, LESS 2, EQUAL 4, LEQUAL 0, GREATER 3,
/// NOTEQUAL 5, GEQUAL 1, ALWAYS 6).
const HW_FOR_GL: [u32; 8] = [7, 2, 4, 0, 3, 5, 1, 6];

/// The state cache (`vivante::dedup`) is process-global: one test at a time,
/// and a draw that finds its words kept writes none.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn ctrl0(t: GlesTextureBind) -> u32 {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    crate::vivante::dedup::invalidate();
    let mut cmd = vec![0u32; 4096];
    let mut arena = vec![0u64; 8192];
    let mut f = GcFrame::ZERO;
    f.w = GcCmd { words: cmd.as_mut_ptr(), used: 0, cap: cmd.len() as u32, overflow: false };
    f.arena = OsalGpuMem {
        cpu: arena.as_mut_ptr().cast(),
        gpu: 0x1000_0000,
        phys: 0x1000_0000,
        size: arena.len() * 8,
        impl_: core::ptr::null_mut(),
    };
    let (gl, vs, fs) = (GlesDraw::ZERO, ShcShader::ZERO, ShcShader::ZERO);
    let texs = [t];
    let mut d = GcDraw::new(&gl, &vs, &fs);
    d.textures = &texs;
    assert_eq!(emit_textures(&mut f, &d), 0);
    assert!(!f.w.overflow);
    let reg = nte_descriptor_samp_ctrl0(0);
    let words = &cmd[..f.w.used as usize];
    let mut found = None;
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == 0x0800_0000 {
            let count = ((w >> 16) & 0x3ff) as usize;
            for k in 0..count {
                if (w & 0xffff) * 4 + 4 * k as u32 == reg {
                    found = Some(words[i + 1 + k]);
                }
            }
            i += 1 + count;
        } else {
            i += 1;
        }
    }
    found.expect("SAMP_CTRL0 of slot 0 was written")
}

fn depth(compare_op: u8) -> GlesTextureBind {
    GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        width: 4,
        height: 4,
        stride_texels: 4,
        bytes: 64,
        mip_levels: 1,
        base_gpu: 0x2000_0000,
        linear_filter: 1,
        min_linear: 1,
        compare_op,
        ..GlesTextureBind::ZERO
    }
}

#[test]
fn shadow_compare_writes_enable_and_function_from_compare_op() {
    for (op, hw) in HW_FOR_GL.into_iter().enumerate() {
        for fixed in [0u8, 8] {
            let w = ctrl0(depth(op as u8 | fixed));
            assert_eq!(w & COMPARE_BITS, ENABLE | hw << FUNC_SHIFT, "GL_NEVER + {op}, fixed {fixed}");
        }
    }
}

#[test]
fn shadow_compare_off_is_bit_for_bit_the_word_without_it() {
    let off = ctrl0(depth(16));
    assert_eq!(off & COMPARE_BITS, 0);
    assert_eq!(ctrl0(depth(16 | 8)), off);
    for op in 0..8u8 {
        assert_eq!(ctrl0(depth(op | 8)) & !COMPARE_BITS, off, "op {op}: only the compare bits differ");
    }
    /* an RGBA8 bind never compares, whatever its compare_op */
    let rgba = |op| ctrl0(GlesTextureBind { format: GLES_TEXFMT_RGBA8, ..depth(op) });
    for op in 0..8u8 {
        assert_eq!(rgba(op), rgba(16), "RGBA8, op {op}");
        assert_eq!(rgba(op) & COMPARE_BITS, 0);
    }
}
