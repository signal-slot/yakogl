// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The triangle's shader programs as Mesa 26.2.1 compiles them for the
//! Mali-G31 (Bifrost, arch 7): fixed input of `pf_tri` until this tree's
//! Bifrost back end produces them. No compiler work is done here.
//!
//! Source: `tools/mali/panfrost/tri/pf_tri.vert` and `pf_tri.frag`
//! (GLSL ES 1.00: `pos` and `col` in, `v_col` out; the fragment shader
//! writes `v_col`).
//!
//! Tool and command: Mesa 26.2.1's gallium panfrost driver on its drm-shim
//! presenting the board's G31 (tools/mali/drm_shim_ref.sh with the board
//! register patch of branch work/zero2w-shim-board-values, `run --gpu
//! g31`, PAN_MESA_DEBUG=trace,dump), which draws the program once
//! (tools/mali/gl_ref.py, 64x64 RGBA8 framebuffer object). The words are the
//! bytes of the dumped shader buffer at GPU VA 0xf7ffc000: the position
//! program at +0 (0xa0 bytes), the varying program at +0xc0 (0x30 bytes),
//! the fragment program at +0x180 (0x20 bytes). `tri_ref.sh` draws them
//! again with Mesa and compares pandecode's disassembly of pf_tri's code
//! buffer with that trace's, line by line (README.md, "pf_tri").
//!
//! The metadata is the trace's Renderer State descriptors: both vertex
//! programs 32 registers per thread, preloads r58/r59 (position result
//! address, position program only), r61 (vertex id), r62 (instance id);
//! the fragment program 32 registers, coverage preloaded, one LD_VAR
//! message preload (varying 0, F16, four components), wait dependency 6.
//! Neither program holds a GPU address: the position program reads its
//! attribute through attribute record 0 and its viewport transform from the
//! push uniforms (FAU u0..u2: scale and offset of x, y, z, the FMAs of its
//! last clause); the varying program reads attribute record 1 and stores it
//! through varying record 1; the fragment program blends through the blend
//! descriptor that follows its Renderer State.

/// The position program (IDVS position shader: `LD_ATTR_IMM.f32.v4` of
/// attribute 0, the perspective divide, the viewport FMAs with u0..u2,
/// `ST_CVT.v4` to the position buffer).
pub const VS_POSITION: [u8; 0xa0] = hex(b"4a000020021ccb8023e000c0080880002b00c3306818cb80038001c008080030\
      034000005c18cb80bf0000000000000071000000000000700c00000000000000\
      284000304018cb80a3000400000080012100c30028c00720906507008030043201\
      004120864006209065070864d901246180820008000b0090650f0480400058c98241\
      2008000b009065070064d901bc5e4082508818cb80237c020100000047");

/// Where the varying program starts in the code buffer (Mesa's layout,
/// kept so that the secondary shader pointer is the trace's offset).
pub const VS_VARYING_OFFSET: u64 = 0xc0;

/// The varying program (`LEA_ATTR_IMM` of varying record 1, `LD_ATTR_IMM`
/// of attribute 1, `ST_CVT.v4`).
pub const VS_VARYING: [u8; 0x30] = hex(b"4e000020021ccb80232100c0080080104a000020021ccb8023e100c0680880304e00\
      8200021ecb80237a020060008001");

/// The vertex binary's size with the prefetcher's padding of each program
/// (`bi_pack_clauses`, bifrost_compile.c:4258-4265): the position program
/// padded to 0xc0, the varying one to 0xa0 (the "code size" of the trace's
/// shader-db lines, 192 and 160).
pub const VS_BINARY_BYTES: usize = 0x160;

/// Where the fragment program starts in the code buffer.
pub const FS_OFFSET: u64 = 0x180;

/// The fragment binary's size with its padding ("code size" 144).
pub const FS_BINARY_BYTES: usize = 0x90;

/// The fragment program (`ATEST`, then `BLEND` of the preloaded varying to
/// render target 0 through blend descriptor 0).
pub const FS: [u8; 0x20] = hex(b"4e053c1ff81ecb80073f02c08c0f464b4e0830cc6b18cb8083a5020004004002");

/// The code buffer's bytes: the three programs at Mesa's offsets, zeros
/// between and after (the shader buffer is one 4 KiB page, as Mesa's).
pub fn code() -> Vec<u8> {
    let mut c = vec![0u8; 4096];
    c[..VS_POSITION.len()].copy_from_slice(&VS_POSITION);
    let v = VS_VARYING_OFFSET as usize;
    c[v..v + VS_VARYING.len()].copy_from_slice(&VS_VARYING);
    let f = FS_OFFSET as usize;
    c[f..f + FS.len()].copy_from_slice(&FS);
    c
}

/// The position program's push uniforms for a `w` x `h` viewport at the
/// origin and depth range [0, 1]: (scale x, offset x), (scale y, offset y),
/// (scale z, offset z), one 64-bit FAU slot each, as the FMAs read them
/// (`u0.w0`, `u0.w1`, ...). Mesa's viewport scale and offset sysvals
/// (src/gallium/drivers/panfrost/pan_cmdstream.c:1060-1082); the dump's
/// words for 64x64 are 32.0 32.0 32.0 32.0 0.5 0.5.
pub fn vs_push(w: u32, h: u32) -> [u8; 24] {
    let half_w = w as f32 / 2.0;
    let half_h = h as f32 / 2.0;
    let words = [half_w, half_w, half_h, half_h, 0.5, 0.5];
    let mut b = [0u8; 24];
    for (o, v) in b.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *o = v.to_le_bytes();
    }
    b
}

/// `N` bytes from hex digits (whitespace allowed), at compile time.
pub(crate) const fn hex<const N: usize>(s: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    let mut i = 0;
    let mut n = 0;
    let mut hi: i32 = -1;
    while i < s.len() {
        let c = s[i];
        i += 1;
        let v = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b' ' | b'\n' | b'\\' => continue,
            _ => panic!("not a hex digit"),
        };
        if hi < 0 {
            hi = v as i32;
        } else {
            out[n] = ((hi as u8) << 4) | v;
            n += 1;
            hi = -1;
        }
    }
    assert!(n == N && hi < 0, "hex length");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_the_dumped_clauses() {
        // A Bifrost clause is 16-byte words; each program ends with the
        // clause whose header has the end-of-shader bit (the trace's "eos").
        assert_eq!(VS_POSITION.len() % 16, 0);
        assert_eq!(VS_VARYING.len() % 16, 0);
        assert_eq!(FS.len() % 16, 0);
        // The first bytes of each clause as the trace prints them.
        assert_eq!(&VS_POSITION[..4], &[0x4a, 0, 0, 0x20]);
        assert_eq!(&VS_VARYING[..4], &[0x4e, 0, 0, 0x20]);
        assert_eq!(&FS[..4], &[0x4e, 0x05, 0x3c, 0x1f]);
        let c = code();
        assert_eq!(&c[0xc0..0xc4], &[0x4e, 0, 0, 0x20]);
        assert_eq!(&c[0x180..0x184], &[0x4e, 0x05, 0x3c, 0x1f]);
    }

    #[test]
    fn push_words_are_the_dumps() {
        // f7fe31d0 in the dump: 00000042 x4, 0000003f x2.
        let b = vs_push(64, 64);
        let mut want = Vec::new();
        for v in [32.0f32, 32.0, 32.0, 32.0, 0.5, 0.5] {
            want.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(b.to_vec(), want);
    }
}
