// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A static mipmapped RGBA8 2D texture is sampled from a twiddled copy
//! (src/pvr/twiddled_copy.rs; the feature `pvr-twiddled-maps`, Kconfig
//! `YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS`, off by default; fix 3 of
//! docs/notes/pvr-terrain-heavy-kick.md).
//!
//! On the real EGL, GL core and PowerVR back end over the recording platform
//! of tests/common/pvr_egl_rig.rs. Each draw's texture descriptor is read
//! back with the binding it was built from
//! (`pvr::backend::last_stage_descriptors`).
//!
//! Without the feature:
//! - every descriptor of a mipmapped texture, draw after draw and after
//!   each of the events below, is the one the binding alone gives
//!   (`texture_descriptor`): the STRIDE image at the storage's address.
//!
//! With it:
//! - the layout ([`twiddled_copy::twiddle`]): every texel of every level of
//!   square, wide and tall chains is where an own transcription of the
//!   TPU's walk reads it, no two texels share a place, the rest is zero;
//! - the descriptor: the binding that finds the texels unchanged for the
//!   [`QUIET_BINDS`]th time is described as a TEXTYPE_2D image over the
//!   copy, with the chain's levels, and every word but the two image words
//!   is the storage descriptor's; every texel of every level read back from
//!   the copy through that descriptor's layout equals the strided original
//!   and what was uploaded;
//! - each event that drops a copy, after which the draw is described from
//!   the storage again: glTexSubImage2D, glTexImage2D of a level,
//!   glTexImage2D at another size, glCopyTexSubImage2D, glCopyTexImage2D,
//!   glGenerateMipmap (whose kicks the next copy waits for), an attachment
//!   to a framebuffer (with and without a render), an EGLImage, and
//!   glDeleteTextures;
//! - a copy there is no memory for: the draw samples the storage, and the
//!   copy is not asked for again until the texels change;
//! - the bounds: the copies together stay under [`MAX_TOTAL_BYTES`], and a
//!   ninth texture takes the slot unused longest;
//! - a draw without a mipmap filter is described from the storage and the
//!   copy stays; textures the module leaves alone (`source_ok`, `draw_ok`,
//!   one condition at a time, and a NPOT texture through GL).
//!
//! HOST-ONLY: the platform draws nothing; what the TPU reads from a
//! twiddled RGBA8 2D image is the board's to show.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_twiddled_copy
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-twiddled-maps --test pvr_twiddled_copy
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-twiddled-maps
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::c_void;

use yakogl::backend::GlesTextureBind;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::glUseProgram;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::pvr::backend::{last_stage_descriptors, texture_descriptor};

type Desc = (GlesTextureBind, [u32; 20]);

/// The levels of a `w` x `h` chain, to 1x1.
fn levels(w: u32, h: u32) -> u32 {
    32 - w.max(h).leading_zeros()
}

fn side(s: u32, l: u32) -> u32 {
    (s >> l).max(1)
}

/// The texel uploaded at (x, y) of level `l`; `seed` gives other bytes.
fn texel(seed: u8, l: u32, x: u32, y: u32) -> [u8; 4] {
    [seed.wrapping_add(l as u8), x as u8, y as u8, ((x >> 8) ^ (y >> 8) ^ 0x80) as u8]
}

fn level_bytes(seed: u8, w: u32, h: u32, l: u32) -> Vec<u8> {
    let (lw, lh) = (side(w, l), side(h, l));
    (0..lh).flat_map(|y| (0..lw).flat_map(move |x| texel(seed, l, x, y))).collect()
}

fn upload_level(seed: u8, w: u32, h: u32, l: u32) {
    let px = level_bytes(seed, w, h, l);
    // SAFETY: plain GL calls; `px` holds the level.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_2D,
            l as GLint,
            GL_RGBA as GLint,
            side(w, l) as GLsizei,
            side(h, l) as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        );
    }
}

/// Upload every level of the bound texture.
fn upload(seed: u8, w: u32, h: u32) {
    for l in 0..levels(w, h) {
        upload_level(seed, w, h, l);
    }
    assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
}

/// A `w` x `h` RGBA8 texture with its whole chain uploaded, trilinear,
/// left bound to unit 0.
fn mipmapped(seed: u8, w: u32, h: u32) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
    }
    upload(seed, w, h);
    t
}

/// The rig with the page's framebuffer bound and a program in use that
/// samples unit 0.
struct Scene {
    _rig: Rig,
    page: Page,
}

fn scene(setup: Setup) -> Scene {
    let rig = rig(setup);
    let page = page();
    let p = program_tex();
    // SAFETY: a plain GL call.
    unsafe { glUseProgram(p) };
    Scene { _rig: rig, page }
}

/// Draw with `tex` on unit 0 into the page; the draw's descriptor of it.
fn sample(tex: GLuint) -> Desc {
    // SAFETY: plain GL calls.
    unsafe { glBindTexture(GL_TEXTURE_2D, tex) };
    draw(6, PAGE);
    let d = last_stage_descriptors();
    assert_eq!(d.len(), 1, "one sampler");
    assert_ne!(d[0].0.content_gen, 0, "the application's texture, not the fallback");
    d[0]
}

fn word(d: &Desc, i: usize) -> u64 {
    u64::from(d.1[2 * i]) | u64::from(d.1[2 * i + 1]) << 32
}

/// TEXSTATE_IMAGE_WORD1's texaddr (either word: bits 16..53, in words).
fn texaddr(d: &Desc) -> u64 {
    ((word(d, 1) >> 16) & 0x3F_FFFF_FFFF) << 2
}

/// The descriptor is the one the binding alone gives: the STRIDE image at
/// the storage's address.
fn is_storage(d: &Desc) -> bool {
    d.1 == texture_descriptor(&d.0) && word(d, 0) & 7 != 1 && texaddr(d) == d.0.base_gpu
}

/* ---- the option off --------------------------------------------------------------- */

#[cfg(not(feature = "pvr-twiddled-maps"))]
#[test]
fn without_the_option_every_descriptor_is_the_storage_s() {
    let s = scene(Setup::TODAY);
    for (w, h) in [(64, 64), (128, 32), (32, 128), (512, 512)] {
        let t = mipmapped(1, w, h);
        let first = sample(t);
        assert!(is_storage(&first), "{w}x{h}: {:x?}", first.1);
        assert_eq!((first.0.width, first.0.height, u32::from(first.0.mip_levels)), (w, h, levels(w, h)));
        for _ in 0..8 {
            let d = sample(t);
            assert_eq!(d.1, first.1, "{w}x{h}: the same words draw after draw");
        }
        /* after a write, a chain made again and an attachment too */
        let px = level_bytes(9, 4, 4, 0);
        // SAFETY: plain GL calls; `px` holds the box.
        unsafe {
            glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
            glGenerateMipmap(GL_TEXTURE_2D);
        }
        for _ in 0..4 {
            assert!(is_storage(&sample(t)));
        }
        let f = fbo(t);
        // SAFETY: plain GL calls.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, s.page.fbo) };
        for _ in 0..4 {
            assert!(is_storage(&sample(t)));
        }
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteFramebuffers(1, &f);
            glDeleteTextures(1, &t);
        }
    }
}

/* ---- the option on ---------------------------------------------------------------- */

#[cfg(feature = "pvr-twiddled-maps")]
mod on {
    use super::*;
    use yakogl::backend::{GLES_TEXFMT_RGB565, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE};
    use yakogl::gl::egl::*;
    use yakogl::gl::egl_consts::*;
    use yakogl::gl::state::glFinish;
    use yakogl::pvr::twiddled_copy::{self as tc, SrcLevel, MAX_TOTAL_BYTES, QUIET_BINDS, SLOTS};

    /// Bytes of the platform's memory at a GPU address.
    fn mem(gpu: u64, n: usize) -> Vec<u8> {
        read_u16s(gpu, n.div_ceil(2)).into_iter().flat_map(u16::to_le_bytes).take(n).collect()
    }

    /// The storage's texel (x, y) of level `l`, as the STRIDE word has the TPU
    /// walk it: the levels one after another, rows the level's width apart.
    fn storage_off(w: u32, h: u32, l: u32, x: u32, y: u32) -> usize {
        let before: u32 = (0..l).map(|k| side(w, k) * side(h, k)).sum();
        ((before + y * side(w, l) + x) * 4) as usize
    }

    /// The TPU's walk of a twiddled 2D image, transcribed here on its own: the
    /// levels one after another, each a full power-of-two level, and inside a
    /// level the bits of y and x interleaved (y the lower) as far as the
    /// shorter side goes, the longer side's other bits above them.
    fn tpu_off(w: u32, h: u32, l: u32, x: u32, y: u32) -> usize {
        let before: u32 = (0..l).map(|k| side(w, k) * side(h, k)).sum();
        let (lw, lh) = (side(w, l), side(h, l));
        let n = lw.min(lh).trailing_zeros();
        let mut i = 0u32;
        for b in 0..n {
            i |= ((y >> b) & 1) << (2 * b);
            i |= ((x >> b) & 1) << (2 * b + 1);
        }
        let rest = if lw > lh { x >> n } else { y >> n };
        ((before + (i | rest << (2 * n))) * 4) as usize
    }

    /* ---- the layout ----------------------------------------------------------- */

    /// A chain stored as the GL core stores it, rows `pad` texels wider
    /// than the level.
    fn strided(seed: u8, w: u32, h: u32, pad: u32) -> (Vec<u8>, Vec<SrcLevel>) {
        let (mut bytes, mut lv) = (Vec::new(), Vec::new());
        for l in 0..levels(w, h) {
            let (lw, lh) = (side(w, l), side(h, l));
            lv.push(SrcLevel { off: bytes.len() as u32, pitch: lw + pad });
            for y in 0..lh {
                for x in 0..lw + pad {
                    bytes.extend(if x < lw { texel(seed, l, x, y) } else { [0xEE; 4] });
                }
            }
        }
        (bytes, lv)
    }

    #[test]
    fn every_texel_of_every_level_is_where_the_tpu_reads_it() {
        for (w, h) in [(1, 1), (2, 1), (1, 2), (8, 4), (4, 8), (64, 64), (128, 32), (32, 128), (1, 16), (256, 2)] {
            for pad in [0, 3] {
                let (src, lv) = strided(7, w, h, pad);
                let bytes = tc::copy_bytes(w, h) as usize;
                assert_eq!(bytes % 4096, 0);
                assert_eq!(lv.len() as u32, tc::chain_levels(w, h));
                let mut dst = vec![0x55u8; bytes + 8];
                assert!(tc::twiddle(&src, &lv, w, h, &mut dst), "{w}x{h}");
                let mut taken = vec![false; bytes / 4];
                for l in 0..levels(w, h) {
                    for y in 0..side(h, l) {
                        for x in 0..side(w, l) {
                            let o = tpu_off(w, h, l, x, y);
                            assert_eq!(o, tc::texel_off(w, h, l, x, y) as usize, "{w}x{h} level {l} ({x}, {y})");
                            assert_eq!(dst[o..o + 4], texel(7, l, x, y), "{w}x{h} level {l} ({x}, {y})");
                            assert!(!core::mem::replace(&mut taken[o / 4], true), "two texels at {o}");
                        }
                    }
                }
                /* the chain is packed from the start; the rest is zero,
                 * and nothing past the copy is written */
                let texels = taken.iter().filter(|&&t| t).count();
                assert!(taken[..texels].iter().all(|&t| t), "{w}x{h}: no hole in the chain");
                assert!(dst[texels * 4..bytes].iter().all(|&b| b == 0));
                assert_eq!(dst[bytes..], [0x55; 8]);
            }
        }
    }

    #[test]
    fn a_chain_that_is_not_whole_or_not_there_is_not_copied() {
        let (src, lv) = strided(1, 8, 4, 0);
        let mut dst = vec![0x55u8; tc::copy_bytes(8, 4) as usize];
        let untouched = |d: &[u8]| d.iter().all(|&b| b == 0x55);
        assert!(!tc::twiddle(&src, &lv[..3], 8, 4, &mut dst) && untouched(&dst), "a level short");
        assert!(!tc::twiddle(&src[..src.len() - 1], &lv, 8, 4, &mut dst) && untouched(&dst), "a source a byte short");
        assert!(!tc::twiddle(&src, &lv, 8, 4, &mut dst[..4095]) && untouched(&dst), "a copy too small");
        assert!(!tc::twiddle(&src, &lv, 6, 4, &mut dst) && untouched(&dst), "a NPOT size");
        let mut narrow = lv.clone();
        narrow[0].pitch = 7;
        assert!(!tc::twiddle(&src, &narrow, 8, 4, &mut dst) && untouched(&dst), "rows narrower than the level");
        assert!(tc::twiddle(&src, &lv, 8, 4, &mut dst));
    }

    /* ---- which textures and draws ---------------------------------------------- */

    fn bind_of(w: u32, h: u32) -> GlesTextureBind {
        static TEXELS: u8 = 0;
        GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            type_: GLES_TEXTYPE_2D,
            layers: 1,
            base_gpu: 0x80_0000_5000,
            width: w,
            height: h,
            stride_texels: w,
            bytes: w * h * 4,
            linear_filter: 1,
            min_linear: 1,
            mip_filter: 2,
            mip_levels: levels(w, h) as u8,
            content_gen: 5,
            cpu: &raw const TEXELS as *const c_void,
            ..GlesTextureBind::ZERO
        }
    }

    #[test]
    fn each_condition_on_the_texture_and_on_the_draw_stands_alone() {
        let t = bind_of(512, 512);
        assert!(tc::source_ok(&t) && tc::draw_ok(&t));
        assert!(tc::source_ok(&bind_of(128, 32)) && tc::source_ok(&bind_of(1024, 1024)));
        let not_a_source = [
            ("another format", GlesTextureBind { format: GLES_TEXFMT_RGB565, ..t }),
            ("a cube", GlesTextureBind { type_: GLES_TEXTYPE_CUBE, ..t }),
            ("layers", GlesTextureBind { layers: 6, ..t }),
            ("the back end's own layout", GlesTextureBind { owned: 1, ..t }),
            ("B,G,R,A", GlesTextureBind { bgra: 1, ..t }),
            ("a depth read from the buffer", GlesTextureBind { depth_id: 3, ..t }),
            ("an EGLImage's storage", GlesTextureBind { content_gen: 0, ..t }),
            ("a render target", GlesTextureBind { target_kick: 9, ..t }),
            ("no CPU view", GlesTextureBind { cpu: core::ptr::null(), ..t }),
            ("a NPOT width", GlesTextureBind { width: 500, stride_texels: 500, ..t }),
            ("a NPOT height", GlesTextureBind { height: 300, ..t }),
            ("rows wider than the texture", GlesTextureBind { stride_texels: 1024, ..t }),
            ("under MIN_TEXELS", bind_of(32, 64)),
            ("a chain over MAX_TOTAL_BYTES", bind_of(2048, 2048)),
        ];
        for (why, b) in &not_a_source {
            assert!(!tc::source_ok(b), "{why}");
        }
        assert!(tc::copy_bytes(2048, 2048) > MAX_TOTAL_BYTES && tc::copy_bytes(1024, 2048) <= MAX_TOTAL_BYTES);
        assert!(tc::source_ok(&bind_of(1024, 2048)));
        let not_a_draw = [
            ("an incomplete texture", GlesTextureBind { incomplete: 1, ..t }),
            ("a base level", GlesTextureBind { base_level: 1, ..t }),
            ("no mipmap filter", GlesTextureBind { mip_filter: 0, ..t }),
            ("a chain cut short", GlesTextureBind { mip_levels: 9, ..t }),
            ("one level", GlesTextureBind { mip_levels: 1, ..t }),
        ];
        for (why, b) in &not_a_draw {
            assert!(tc::source_ok(b) && !tc::draw_ok(b), "{why}");
        }
    }

    /* ---- the descriptor --------------------------------------------------------- */

    /// The descriptor points at a copy: its address.
    fn copy_of(d: &Desc) -> Option<u64> {
        (!is_storage(d)).then(|| texaddr(d))
    }

    /// `d` is a TEXTYPE_2D image over a copy that holds, at every place the
    /// TPU reads, the texel the storage holds -- and `seed`'s upload, when
    /// given. Every word but the image words is the storage descriptor's.
    fn reads_the_storage(d: &Desc, seed: Option<u8>) {
        let (b, w) = (&d.0, &d.1);
        let st = texture_descriptor(b);
        let (iw0, iw1) = (word(d, 0), word(d, 1));
        let st0 = u64::from(st[0]) | u64::from(st[1]) << 32;
        let st1 = u64::from(st[2]) | u64::from(st[3]) << 32;
        assert_eq!(iw0 & 7, 1, "TEXTYPE_2D");
        assert_ne!(st0 & 7, 1, "the storage's is the STRIDE type");
        assert_eq!(iw0 & !7, st0 & !7, "the format, the swizzle and the size");
        assert_eq!((((iw0 >> 34) & 0x3fff) as u32 + 1, ((iw0 >> 48) & 0x3fff) as u32 + 1), (b.width, b.height));
        let n = levels(b.width, b.height);
        assert_eq!(((iw1 & 0xf) as u32, (iw1 >> 15) & 1), (n, 1), "the chain's levels, mipmaps_present");
        assert_eq!(((iw1 >> 4) & 0x7ff, iw1 >> 60), (0, 0), "one layer, base level 0");
        assert_eq!((iw1 >> 59) & 1, (st1 >> 59) & 1, "alpha_msb as the storage's word");
        assert_eq!(w[4..], st[4..], "the meta, the sampler and the gather words");
        let copy = texaddr(d);
        assert_ne!(copy, b.base_gpu);
        assert_eq!(copy % 4096, 0);
        let bytes = tc::copy_bytes(b.width, b.height) as usize;
        let (c, s) = (mem(copy, bytes), mem(b.base_gpu, storage_off(b.width, b.height, n, 0, 0)));
        for l in 0..n {
            for y in 0..side(b.height, l) {
                for x in 0..side(b.width, l) {
                    let (co, so) = (tpu_off(b.width, b.height, l, x, y), storage_off(b.width, b.height, l, x, y));
                    assert_eq!(c[co..co + 4], s[so..so + 4], "level {l} ({x}, {y})");
                    if let Some(seed) = seed {
                        assert_eq!(c[co..co + 4], texel(seed, l, x, y), "level {l} ({x}, {y}) as uploaded");
                    }
                }
            }
        }
    }

    /// Draw until the texture's copy is made: the bindings before the
    /// [`QUIET_BINDS`]th are described from the storage.
    fn until_copy(tex: GLuint, seed: Option<u8>) -> Desc {
        copy_after(tex, 0, seed)
    }

    /// [`until_copy`] for texels that `seen` bindings have found already.
    fn copy_after(tex: GLuint, seen: u32, seed: Option<u8>) -> Desc {
        for i in seen + 1..QUIET_BINDS {
            assert!(is_storage(&sample(tex)), "binding {i} after the texels changed");
        }
        let d = sample(tex);
        reads_the_storage(&d, seed);
        d
    }

    #[test]
    fn the_third_quiet_binding_is_described_from_a_copy_that_holds_every_texel() {
        for setup in [Setup::TODAY, Setup::PARKS] {
            let _s = scene(setup);
            assert_eq!(tc::counters(), tc::Counters::default(), "a new back end starts with nothing");
            let mut held = 0;
            for (i, (w, h)) in [(64, 64), (128, 32), (32, 128), (512, 512)].into_iter().enumerate() {
                let t = mipmapped(i as u8 + 1, w, h);
                let d = until_copy(t, Some(i as u8 + 1));
                held += tc::copy_bytes(w, h);
                let c = tc::counters();
                assert_eq!((c.copies, c.dropped, c.refused, c.bytes), (i as u32 + 1, 0, 0, held));
                /* and stays: the same words, no other copy */
                let served = allocations();
                for _ in 0..4 {
                    assert_eq!(sample(t).1, d.1);
                }
                assert_eq!((tc::counters().copies, allocations()), (i as u32 + 1, served));
                reads_the_storage(&sample(t), Some(i as u8 + 1));
            }
        }
    }

    #[test]
    fn a_draw_without_a_mipmap_filter_reads_the_storage_and_the_copy_stays() {
        let _s = scene(Setup::TODAY);
        let t = mipmapped(3, 64, 64);
        let d = until_copy(t, Some(3));
        // SAFETY: a plain GL call.
        unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint) };
        assert!(is_storage(&sample(t)));
        assert_eq!(tc::counters().dropped, 0);
        // SAFETY: a plain GL call.
        unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint) };
        assert_eq!(sample(t).1, d.1, "the copy at once");
        assert_eq!(tc::counters().copies, 1);
    }

    #[test]
    fn a_npot_texture_and_a_small_one_are_left_alone() {
        let _s = scene(Setup::TODAY);
        for (w, h) in [(96, 64), (32, 32)] {
            let t = mipmapped(1, w, h);
            for _ in 0..3 * QUIET_BINDS {
                let d = sample(t);
                assert!(is_storage(&d), "{w}x{h}");
                assert_eq!(u32::from(d.0.mip_levels), levels(w, h), "{w}x{h}: its chain is walked");
            }
        }
        assert_eq!(tc::counters(), tc::Counters::default());
    }

    /* ---- what drops a copy -------------------------------------------------------- */

    /// A scene with one 64x64 texture sampled from its copy.
    fn with_copy() -> (Scene, GLuint, Desc) {
        let s = scene(Setup::TODAY);
        let t = mipmapped(1, 64, 64);
        let d = until_copy(t, Some(1));
        (s, t, d)
    }

    /// The copy is gone: the next draw reads the storage.
    fn dropped(t: GLuint, drops: u32) {
        assert!(is_storage(&sample(t)), "the draw after reads the storage");
        let c = tc::counters();
        assert_eq!((c.dropped, c.bytes), (drops, 0));
    }

    #[test]
    fn an_upload_into_a_level_drops_the_copy() {
        let (_s, t, _) = with_copy();
        let px = level_bytes(40, 8, 8, 0);
        // SAFETY: plain GL calls; `px` holds the box.
        unsafe {
            glTexSubImage2D(GL_TEXTURE_2D, 0, 16, 24, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void)
        };
        dropped(t, 1);
        /* the next copy holds the box */
        let d = copy_after(t, 1, None);
        let o = tpu_off(64, 64, 0, 16 + 3, 24 + 5);
        assert_eq!(mem(copy_of(&d).unwrap(), o + 4)[o..], texel(40, 0, 3, 5));
        /* glTexImage2D of one level of the chain, at its size */
        upload_level(50, 64, 64, 2);
        dropped(t, 2);
        let d = copy_after(t, 1, None);
        let o = tpu_off(64, 64, 2, 9, 4);
        assert_eq!(mem(copy_of(&d).unwrap(), o + 4)[o..], texel(50, 2, 9, 4));
    }

    #[test]
    fn a_texture_written_before_every_draw_never_gets_a_copy() {
        let _s = scene(Setup::TODAY);
        let t = mipmapped(1, 64, 64);
        for i in 0..4 * QUIET_BINDS {
            let px = level_bytes(i as u8, 2, 2, 0);
            // SAFETY: plain GL calls; `px` holds the box.
            unsafe {
                glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void)
            };
            assert!(is_storage(&sample(t)));
        }
        assert_eq!(tc::counters(), tc::Counters::default());
    }

    #[test]
    fn storage_specified_again_at_another_size_drops_the_copy() {
        let (_s, t, _) = with_copy();
        upload(2, 128, 128);
        let c = tc::counters();
        assert_eq!((c.dropped, c.bytes), (1, 0), "with the storage, before any draw");
        let d = until_copy(t, Some(2));
        assert_eq!((d.0.width, d.0.height), (128, 128));
        assert_eq!(tc::counters().bytes, tc::copy_bytes(128, 128));
    }

    #[test]
    fn a_copy_into_the_texture_drops_the_copy() {
        let (_s, t, _) = with_copy();
        // SAFETY: plain GL calls; the page is the read framebuffer.
        unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 8, 8, 0, 0, 16, 16) };
        assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
        dropped(t, 1);
        copy_after(t, 1, None);
        // SAFETY: plain GL calls; the page is the read framebuffer.
        unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 0, 0, 64, 64, 0) };
        assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
        assert!(is_storage(&sample(t)), "the draw after reads the storage");
        assert_eq!(tc::counters().dropped, 2);
        copy_after(t, 1, None);
    }

    #[test]
    fn a_chain_made_again_drops_the_copy_and_the_next_one_waits_for_its_kicks() {
        let (_s, t, _) = with_copy();
        // SAFETY: a plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
        let c = tc::counters();
        assert_eq!((c.dropped, c.bytes), (1, 0), "at the call: the back end draws the levels, no stamp moves");
        let chain = fences().0;
        for i in 1..QUIET_BINDS {
            assert!(is_storage(&sample(t)), "binding {i} after the chain");
        }
        assert!(fences().1 < chain, "the chain's kicks are still in flight: {:?}", fences());
        let d = sample(t);
        assert!(fences().1 >= chain, "the copy was read after the chain's last kick: {:?}", fences());
        reads_the_storage(&d, None);
        /* the call alone drops the copy: a chain the back end makes with
         * no draw of its own (the transfer queue's, which this platform
         * does not have) binds the storage nowhere. Here it is asked for a
         * chain of one level, which it refuses before any draw. */
        let drops = tc::counters().dropped;
        // SAFETY: the binding of the draw above, live for the call.
        assert_eq!(unsafe { yakogl::pvr::backend::pvr_generate_mipmap(&d.0, 1) }, 0);
        let c = tc::counters();
        assert_eq!((c.dropped, c.bytes), (drops + 1, 0));
        assert!(is_storage(&sample(t)));
        /* a chain made before every draw: never a copy */
        let copies = tc::counters().copies;
        for _ in 0..3 * QUIET_BINDS {
            // SAFETY: a plain GL call.
            unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
            assert!(is_storage(&sample(t)));
        }
        assert_eq!(tc::counters().copies, copies);
    }

    #[test]
    fn an_attachment_to_a_framebuffer_drops_the_copy() {
        let (s, t, _) = with_copy();
        let back = || {
            // SAFETY: a plain GL call.
            unsafe { glBindFramebuffer(GL_FRAMEBUFFER, s.page.fbo) }
        };
        /* attached, nothing rendered: no copy while it is */
        let f = fbo(t);
        back();
        dropped(t, 1);
        for _ in 0..2 * QUIET_BINDS {
            assert!(is_storage(&sample(t)), "attached");
        }
        assert_eq!(tc::counters().copies, 1);
        /* detached with its texels as they were: a copy again */
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, f);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, 0, 0);
        }
        back();
        until_copy(t, Some(1));
        /* a level above 0 attached */
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, f);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 3);
        }
        back();
        dropped(t, 2);
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, f);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, 0, 0);
        }
        back();
        until_copy(t, Some(1));
        /* rendered into and detached: a render target from then on */
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, f);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
            glBindTexture(GL_TEXTURE_2D, 0);
        }
        clear();
        draw(6, 64);
        // SAFETY: plain GL calls.
        unsafe {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, 0, 0);
            glDeleteFramebuffers(1, &f);
        }
        back();
        let d = sample(t);
        assert!(is_storage(&d));
        assert_ne!(d.0.target_kick, 0, "the render's stamp");
        assert_eq!(tc::counters().dropped, 3);
        for _ in 0..3 * QUIET_BINDS {
            assert!(is_storage(&sample(t)), "rendered into");
        }
        assert_eq!(tc::counters().copies, 3);
    }

    #[test]
    fn an_egl_image_of_the_texture_drops_the_copy() {
        let (s, t, _) = with_copy();
        // SAFETY: plain EGL calls with the live current context.
        let img = unsafe {
            eglCreateImageKHR(
                s._rig.dpy,
                eglGetCurrentContext(),
                EGL_GL_TEXTURE_2D_KHR as EGLenum,
                t as usize as EGLClientBuffer,
                core::ptr::null(),
            )
        };
        assert!(!img.is_null(), "an image of the texture: {:?}", logs());
        // SAFETY: plain GL calls.
        unsafe { glBindTexture(GL_TEXTURE_2D, t) };
        draw(6, PAGE);
        let d = last_stage_descriptors();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].0.content_gen, 0, "an image's storage has no stamp");
        assert_eq!(d[0].1, texture_descriptor(&d[0].0), "the storage's descriptor");
        let c = tc::counters();
        assert_eq!((c.dropped, c.bytes), (1, 0));
        for _ in 0..3 * QUIET_BINDS {
            draw(6, PAGE);
            let d = last_stage_descriptors();
            assert_eq!(d[0].1, texture_descriptor(&d[0].0));
        }
        assert_eq!(tc::counters().copies, 1);
    }

    #[test]
    fn a_deleted_texture_s_copy_goes_with_it() {
        let (_s, t, d) = with_copy();
        let old = copy_of(&d).unwrap();
        forget();
        // SAFETY: a plain GL call.
        unsafe { glDeleteTextures(1, &t) };
        let c = tc::counters();
        assert_eq!((c.dropped, c.bytes), (1, 0));
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert!(
            events().iter().any(|e| matches!(e, Ev::Free { gpu, .. } if *gpu == old)),
            "the copy's memory went back: {:x?}",
            events()
        );
        /* a texture that takes the address starts anew, with its texels */
        let t2 = mipmapped(77, 64, 64);
        let d2 = until_copy(t2, Some(77));
        assert_eq!(tc::counters().copies, 2);
        assert_eq!(d2.0.width, 64);
    }

    /* ---- no memory, and the bounds ---------------------------------------------- */

    #[test]
    fn a_copy_there_is_no_memory_for_leaves_the_draw_on_the_storage() {
        let _s = scene(Setup::TODAY);
        let t = mipmapped(1, 128, 32);
        for _ in 1..QUIET_BINDS {
            assert!(is_storage(&sample(t)));
        }
        refuse_alloc(tc::copy_bytes(128, 32) as usize);
        assert!(is_storage(&sample(t)), "the draw the copy was due at");
        assert_eq!(allocation_refusals_left(), 0, "the copy was asked for");
        let c = tc::counters();
        assert_eq!((c.copies, c.refused, c.bytes), (0, 1, 0));
        /* not asked for again while the texels stand */
        refuse_alloc(tc::copy_bytes(128, 32) as usize);
        for _ in 0..3 * QUIET_BINDS {
            assert!(is_storage(&sample(t)));
        }
        assert_eq!(allocation_refusals_left(), tc::copy_bytes(128, 32) as usize);
        refuse_alloc(0);
        /* new texels: tried again, and made */
        upload_level(5, 128, 32, 1);
        until_copy(t, None);
        let c = tc::counters();
        assert_eq!((c.copies, c.refused, c.dropped), (1, 1, 0));
    }

    #[test]
    fn the_copies_together_stay_under_the_bound() {
        let _s = scene(Setup::TODAY);
        let one = tc::copy_bytes(1024, 1024);
        let fit = MAX_TOTAL_BYTES / one;
        assert_eq!(fit, 2, "two 1024x1024 chains fit, a third does not");
        let t: Vec<GLuint> = (0..=fit).map(|i| mipmapped(i as u8, 1024, 1024)).collect();
        for &t in &t[..fit as usize] {
            assert!(copy_of(&until_copy(t, None)).is_some());
        }
        for _ in 0..3 * QUIET_BINDS {
            assert!(is_storage(&sample(t[fit as usize])), "the one over the bound");
        }
        let c = tc::counters();
        assert_eq!((c.copies, c.refused, c.bytes), (fit, 1, fit * one));
        assert!(c.bytes <= MAX_TOTAL_BYTES);
        /* the others keep theirs */
        assert!(copy_of(&sample(t[0])).is_some() && copy_of(&sample(t[1])).is_some());
    }

    #[test]
    fn one_texture_more_than_the_slots_takes_the_slot_unused_longest() {
        let _s = scene(Setup::TODAY);
        let t: Vec<GLuint> = (0..=SLOTS).map(|i| mipmapped(i as u8, 64, 64)).collect();
        for &t in &t[..SLOTS] {
            until_copy(t, None);
        }
        let one = tc::copy_bytes(64, 64);
        assert_eq!(tc::counters().bytes, SLOTS as u32 * one);
        /* the first was used longest ago */
        assert!(is_storage(&sample(t[SLOTS])));
        let c = tc::counters();
        assert_eq!((c.dropped, c.bytes), (1, (SLOTS as u32 - 1) * one));
        for &t in &t[2..SLOTS] {
            assert!(copy_of(&sample(t)).is_some(), "the others keep theirs");
        }
        for i in 2..QUIET_BINDS {
            assert!(is_storage(&sample(t[SLOTS])), "binding {i}");
        }
        reads_the_storage(&sample(t[SLOTS]), None);
        assert!(is_storage(&sample(t[0])), "the first starts anew");
    }
}
