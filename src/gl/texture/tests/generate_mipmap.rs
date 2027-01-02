// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGenerateMipmap.

use super::*;

#[test]
fn generate_mipmap_box_filters_with_round_half_up() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    /* R per 2x2 block: {1,2,2,2} {1,1,1,2} / {1,1,2,2} {255 x4}; G = 100; B = 16 x; A = 255 */
    let r: [[u8; 4]; 4] = [[1, 2, 1, 1], [2, 2, 1, 2], [1, 1, 255, 255], [2, 2, 255, 255]];
    let mut img = Vec::new();
    for row in &r {
        for (x, rv) in row.iter().enumerate() {
            img.extend_from_slice(&[*rv, 100, 16 * x as u8, 255]);
        }
    }
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &img);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, name);
    /* R: 7/4 = 1.75 -> 2, 5/4 = 1.25 -> 1, 6/4 = 1.5 -> 2, 255; B: (0+16)/2 = 8, (32+48)/2 = 40 */
    assert_eq!(s[64..80], [2, 100, 8, 255, 1, 100, 40, 255, 2, 100, 8, 255, 255, 100, 40, 255]);
    /* level 2 filters level 1: R (2+1+2+255)/4 = 65, B (8+40+8+40)/4 = 24 */
    assert_eq!(s[80..84], [65, 100, 24, 255]);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.levels, t.chain_levels), (3, 3));
}

/// A backend that makes the chain itself (`YakoglBackend::generate_mipmap`
/// answering 1: the V3D's render image, filled by the TFU): glGenerateMipmap
/// filters nothing and moves no stamp, the record says the whole chain
/// exists, and the chain is asked back (`return_mipmap_chain`) once,
/// before the next CPU write of the texels. A backend answering 0 keeps
/// the CPU filter and is asked nothing back.
#[test]
fn generate_mipmap_delegated_to_the_backend_filters_nothing_and_asks_the_chain_back_once() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let img: Vec<u8> = (0..4 * 4 * 4).map(|i| i as u8).collect();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &img);
    let before = storage(&gl, name);
    let stamp = gl.ctx().objs_ref().textures[name as usize].content_gen;
    gl.answer_generate_mipmap(1);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let calls = gl.mipmap_generates();
    assert_eq!(calls.len(), 1);
    assert_eq!((calls[0].levels, calls[0].b.width, calls[0].b.height, calls[0].b.content_gen), (3, 4, 4, stamp));
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!(calls[0].b.base_gpu, t.mem.gpu);
    assert!(t.chain_in_backend);
    assert_eq!((t.levels, t.levels_written, t.chain_levels), (3, 3, 3));
    assert_eq!((t.level_defined, t.level_bad), (0b111, 0));
    assert_eq!(t.content_gen, stamp, "nothing was written: the stamp stays");
    assert_eq!(storage(&gl, name)[64..84], before[64..84], "levels 1 and 2 of the storage are untouched");
    assert!(gl.chain_returns().is_empty());
    /* a CPU write asks for the chain first, once */
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let back = gl.chain_returns();
    assert_eq!(back.len(), 1);
    assert_eq!((back[0].levels, back[0].b.width, back[0].b.base_gpu), (3, 4, calls[0].b.base_gpu));
    assert!(!gl.ctx().objs_ref().textures[name as usize].chain_in_backend);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert!(gl.chain_returns().is_empty(), "nothing to ask back twice");
    /* answering 0: the CPU filters as before, and nothing is asked back */
    gl.answer_generate_mipmap(0);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.mipmap_generates().len(), 1, "asked, and refused");
    assert!(!gl.ctx().objs_ref().textures[name as usize].chain_in_backend);
    assert_ne!(storage(&gl, name)[64..68], before[64..68], "the CPU filtered level 1");
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert!(gl.chain_returns().is_empty());
    /* a new level 0 lays the storage out again: the backend's chain is
     * forgotten with it (the backend dropped its image with the storage) */
    gl.answer_generate_mipmap(1);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert!(gl.ctx().objs_ref().textures[name as usize].chain_in_backend);
    tex_image(0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert!(!gl.ctx().objs_ref().textures[name as usize].chain_in_backend);
}

/// The GPU's sample on the CPU (`mip_step_gpu_sample`): on every even
/// step of a 64x48 chain it is the CPU's 2x2 box, byte for byte; on the
/// odd steps of glmark2's terrain chain (75 -> 37, 37 -> 18, 9 -> 4) and a
/// 3 -> 1 it is an independent f64 bilinear sample at each texel centre,
/// within 1 LSB, with the clamped edge texels pinned.
#[test]
fn the_gpu_sample_is_the_box_on_even_steps_and_bilinear_on_odd_ones() {
    let texel = |x: usize, y: usize, ch: usize| ((x * 37 + y * 101 + ch * 59 + x * y * 7) % 256) as u8;
    let level = |w: usize, h: usize| -> Vec<u8> {
        (0..h).flat_map(|y| (0..w).flat_map(move |x| (0..4).map(move |ch| texel(x, y, ch)))).collect()
    };
    /* even steps: the box of the CPU filter, (sum + 2) / 4 */
    let (mut w, mut h) = (64usize, 48usize);
    let mut src = level(w, h);
    while w > 1 && h > 1 && w % 2 == 0 && h % 2 == 0 {
        let (dw, dh) = (w / 2, h / 2);
        let mut buf = src.clone();
        buf.resize(src.len() + dw * dh * 4, 0);
        mip_step_gpu_sample(&mut buf, (0, w, w, h), (src.len(), dw, dw, dh));
        for y in 0..dh {
            for x in 0..dw {
                for ch in 0..4 {
                    let s = |xx: usize, yy: usize| u32::from(src[(yy * w + xx) * 4 + ch]);
                    let sum = s(2 * x, 2 * y) + s(2 * x + 1, 2 * y) + s(2 * x, 2 * y + 1) + s(2 * x + 1, 2 * y + 1);
                    assert_eq!(
                        u32::from(buf[src.len() + (y * dw + x) * 4 + ch]),
                        (sum + 2) / 4,
                        "{w}x{h} ({x},{y}) {ch}"
                    );
                }
            }
        }
        src = buf[src.len()..].to_vec();
        (w, h) = (dw, dh);
    }
    assert_eq!((w, h), (4, 3), "the even steps of 64x48 were all walked");
    /* odd steps, against f64; source rows at a wider pitch */
    for (w, h, dw, dh) in [(100, 75, 50, 37), (50, 37, 25, 18), (12, 9, 6, 4), (3, 2, 1, 1), (25, 18, 12, 9)] {
        let pitch = w + 3;
        let mut buf: Vec<u8> =
            (0..h).flat_map(|y| (0..pitch).flat_map(move |x| (0..4).map(move |ch| texel(x, y, ch)))).collect();
        let dst = buf.len();
        buf.resize(dst + dw * dh * 4, 0);
        mip_step_gpu_sample(&mut buf, (0, pitch, w, h), (dst, dw, dw, dh));
        let at = |x: i64, y: i64, ch: usize| {
            f64::from(texel(x.clamp(0, w as i64 - 1) as usize, y.clamp(0, h as i64 - 1) as usize, ch))
        };
        for y in 0..dh {
            for x in 0..dw {
                let sx = (x as f64 + 0.5) * w as f64 / dw as f64 - 0.5;
                let sy = (y as f64 + 0.5) * h as f64 / dh as f64 - 0.5;
                let (x0, y0) = (sx.floor() as i64, sy.floor() as i64);
                let (fx, fy) = (sx - sx.floor(), sy - sy.floor());
                for ch in 0..4 {
                    let want = (at(x0, y0, ch) * (1.0 - fx) + at(x0 + 1, y0, ch) * fx) * (1.0 - fy)
                        + (at(x0, y0 + 1, ch) * (1.0 - fx) + at(x0 + 1, y0 + 1, ch) * fx) * fy;
                    let got = f64::from(buf[dst + (y * dw + x) * 4 + ch]);
                    assert!((got - want).abs() <= 1.0, "{w}x{h} -> {dw}x{dh} ({x},{y}) {ch}: {got} vs {want}");
                }
            }
        }
        /* the last texel of a row reads the source's last column, clamped */
        let edge = |x: usize, y: usize| buf[dst + (y * dw + x) * 4];
        if (w, h) == (3, 2) {
            assert_eq!(
                edge(0, 0),
                (u32::from(texel(1, 0, 0)) + u32::from(texel(1, 1, 0))).div_ceil(2) as u8,
                "3x2 -> 1x1: column 1, the two rows"
            );
        }
        if (w, h) == (12, 9) {
            /* 9 -> 4: the last row's centre is source row 7.375, rows 7
             * and 8; 12 -> 6 even, columns 10 and 11 */
            let (a, b, c, d) = (texel(10, 7, 0), texel(11, 7, 0), texel(10, 8, 0), texel(11, 8, 0));
            let want = (f64::from(a) + f64::from(b)) / 2.0 * 0.625 + (f64::from(c) + f64::from(d)) / 2.0 * 0.375;
            assert!((f64::from(edge(5, 3)) - want).abs() <= 1.0, "{} vs {want}", edge(5, 3));
        }
    }
}

/// A backend that drew levels 1 ..= n itself and waited for them
/// (`generate_mipmap` answering 2 + n: the PowerVR's large levels): the
/// GL core leaves those levels as they are, filters the rest from level n
/// with the GPU's sample, keeps nothing in the backend and asks nothing
/// back. On a 6x5 chain (6x5, 3x2, 1x1) with level 1 drawn: level 2 is
/// the sample at (1, 0.5) of level 1 -- column 1, rows 0 and 1 -- not the
/// CPU's box of the four texels at the top-left.
#[test]
fn generate_mipmap_with_a_prefix_from_the_backend_filters_the_tail_with_the_gpus_sample() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let base: Vec<u8> = (0..30u8).flat_map(|i| [i * 8, 240 - i * 8, i * 3, 255 - i]).collect();
    tex_image(0, 6, 5, GL_RGBA, GL_UNSIGNED_BYTE, &base);
    /* the CPU's chain first: level 1 then holds texels the prefix keeps */
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(t.pot_chain);
    assert_eq!(t.chain_levels, 3);
    let (l1, l2) = (t.level_off[1] as usize, t.level_off[2] as usize);
    let p1 = t.level_pitch_at(1) as usize;
    let mut s = storage(&gl, name);
    /* a level 1 the "GPU" drew: other texels than the box made */
    for (i, v) in s[l1..l1 + p1 * 2 * 4].iter_mut().enumerate() {
        *v = (i * 29 % 251) as u8;
    }
    // SAFETY: the test texture's live CPU mapping, as `storage` read it.
    unsafe { core::ptr::copy_nonoverlapping(s.as_ptr(), t.mem.cpu as *mut u8, s.len()) };
    /* in memory, as the GPU's store leaves it */
    // SAFETY: the same mapping, whole.
    unsafe { osal::cache_flush(t.mem.cpu, t.mem.size) };
    gl.answer_generate_mipmap(2 + 1);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.mipmap_generates().len(), 2);
    let after = storage(&gl, name);
    assert_eq!(after[l1..l1 + p1 * 2 * 4], s[l1..l1 + p1 * 2 * 4], "level 1 is the backend's, untouched");
    for ch in 0..4 {
        let want = (u32::from(s[l1 + 4 + ch]) + u32::from(s[l1 + (p1 + 1) * 4 + ch])).div_ceil(2);
        assert_eq!(u32::from(after[l2 + ch]), want, "level 2 channel {ch}: column 1 of level 1, rows 0 and 1");
    }
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(!t.chain_in_backend, "nothing of the chain is the backend's");
    assert_eq!((t.levels, t.levels_written, t.level_bad), (3, 3, 0));
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert!(gl.chain_returns().is_empty(), "nothing to ask back");
    /* answers past the chain, or a prefix of none, are the CPU's whole
     * box filter (MipChain::from_answer) */
    assert_eq!(backend::MipChain::from_answer(2 + 3, 3), backend::MipChain::None);
    assert_eq!(backend::MipChain::from_answer(2, 3), backend::MipChain::None);
    assert_eq!(backend::MipChain::from_answer(2 + 2, 3), backend::MipChain::Prefix(2));
    assert_eq!(backend::MipChain::from_answer(-22, 3), backend::MipChain::None);
    assert_eq!(backend::MipChain::from_answer(1, 3), backend::MipChain::Whole);
}

/// The PowerVR's chain of a non-power-of-two image, laid out as its
/// power-of-two extent's (`pot_chain`: glmark2's 800x600 terrain), is
/// offered to the backend too (the PowerVR draws the levels into this
/// storage, src/pvr/backend.rs pvr_generate_mipmap): the bind carries
/// level 0's physical pitch, and a backend that answers 1 leaves the
/// storage's levels 1.. untouched until they are asked back.
#[test]
fn generate_mipmap_of_a_powervr_npot_chain_is_offered_to_the_backend() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let base: Vec<u8> = (0..30u8).flat_map(|i| [i * 8, 240 - i * 8, i, 255 - i]).collect();
    tex_image(0, 6, 5, GL_RGBA, GL_UNSIGNED_BYTE, &base);
    gl.answer_generate_mipmap(1);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(t.pot_chain && t.chain_in_backend);
    assert_eq!((t.chain_levels, t.levels, t.levels_written), (3, 3, 3));
    let calls = gl.mipmap_generates();
    assert_eq!(calls.len(), 1);
    let b = &calls[0].b;
    assert_eq!((calls[0].levels, b.width, b.height, b.stride_texels, b.base_gpu), (3, 6, 5, 8, t.mem.gpu));
    assert_eq!((b.format, b.bgra, b.layers), (GLES_TEXFMT_RGBA8, 0, 1));
    let s = storage(&gl, name);
    let l1 = t.level_off[1] as usize;
    assert!(s[l1..l1 + 16].iter().all(|&x| x == 0), "level 1 of the storage is as the clear left it");
    /* a CPU write asks the chain back first */
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.chain_returns().len(), 1);
    assert!(!gl.ctx().objs_ref().textures[name as usize].chain_in_backend);
}

/// A level above 0 attached to a framebuffer is rendered into and read
/// through the storage: attaching one asks a delegated chain back, and
/// glGenerateMipmap is not delegated while one is attached (ES 3.0
/// attaches levels above 0; ES 2.0 cannot).
#[test]
fn a_level_above_zero_attached_keeps_the_mip_chain_on_the_cpu() {
    if crate::REPORT_ES2 {
        return;
    }
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    gl.answer_generate_mipmap(1);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.mipmap_generates().len(), 1, "delegated with no level above 0 attached");
    assert!(gl.ctx().objs_ref().textures[name as usize].chain_in_backend);
    let mut fb = 0;
    // SAFETY: plain GL calls; `fb` receives one name.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 1);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.chain_returns().len(), 1, "attaching level 1 asks the chain back");
    assert!(!gl.ctx().objs_ref().textures[name as usize].chain_in_backend);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.mipmap_generates().is_empty(), "not delegated while level 1 is attached");
    assert!(!gl.ctx().objs_ref().textures[name as usize].chain_in_backend);
}

/// An sRGB texture's chain is filtered in linear space: red, green and
/// blue decoded, averaged and encoded (`gl::srgb`), alpha averaged as it
/// is -- a 2x2 of black and white is 188 (0.5 linear), not the 128 of
/// the RGBA8 box filter, which is what dEQP's linear-space reference
/// expects of a mipmapped sRGB texture.
#[test]
fn generate_mipmap_of_an_srgb_texture_averages_in_linear_space() {
    if crate::REPORT_ES2 {
        return;
    }
    let gl = TestGl::new(4, 4);
    let img = [0u8, 0, 0, 0, 255, 255, 255, 255, 255, 64, 0, 255, 0, 64, 255, 0];
    let mut level1 = [[0u8; 4]; 2];
    for (k, internal) in [GL_SRGB8_ALPHA8, GL_RGBA8].into_iter().enumerate() {
        let name = new_tex();
        // SAFETY: plain GL calls; `img` holds the 2x2 image.
        unsafe {
            glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&img));
            glGenerateMipmap(GL_TEXTURE_2D);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let t = &gl.ctx().objs_ref().textures[name as usize];
        let want = if k == 0 { GLES_TEXFMT_SRGB8_A8 } else { GLES_TEXFMT_RGBA8 };
        assert_eq!((t.texfmt, t.levels), (want, 2));
        let off = t.level_off[1] as usize;
        level1[k].copy_from_slice(&storage(&gl, name)[off..off + 4]);
    }
    let lin = |v: [u8; 4]| crate::gl::srgb::encode(v.iter().map(|&b| crate::gl::srgb::decode(b)).sum::<f32>() / 4.0);
    assert_eq!(level1[0], [lin([0, 255, 255, 0]), lin([0, 255, 64, 64]), lin([0, 255, 0, 255]), 128]);
    assert_eq!(level1[0], [188, 143, 188, 128], "worked: (0 + 1 + 1 + 0) / 4 = 0.5 linear is 188");
    assert_eq!(level1[1], [128, 96, 128, 128], "the RGBA8 box filter, for comparison");
}

/// The sRGB pair's storage: the RGBA8 bytes as uploaded (no conversion:
/// they are encoded already), in the sRGB class the samplers decode;
/// SRGB8 widened with alpha 255 and bound as having no alpha. Under the
/// ES 2.0 report glTexImage2D refuses both names, as it always did.
#[test]
fn srgb_textures_keep_their_bytes_in_the_srgb_class() {
    let gl = TestGl::new(4, 4);
    let rgba = [10u8, 120, 250, 77, 0, 1, 2, 3];
    let rgb = [10u8, 120, 250, 0, 1, 2];
    let a = new_tex();
    // SAFETY: plain GL calls; the arrays hold the 2x1 images.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_SRGB8_ALPHA8 as GLint, 2, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&rgba)) };
    if crate::REPORT_ES2 {
        assert_eq!(gl.error(), GL_INVALID_VALUE, "no sRGB format in ES 2.0 (GL_EXT_sRGB is not claimed)");
        return;
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let b = new_tex();
    // SAFETY: as above.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_SRGB8 as GLint, 2, 1, 0, GL_RGB, GL_UNSIGNED_BYTE, ptr(&rgb)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let ta = &gl.ctx().objs_ref().textures[a as usize];
    assert_eq!((ta.texfmt, ta.format), (GLES_TEXFMT_SRGB8_A8, GL_RGBA));
    assert_eq!(storage(&gl, a)[..8], rgba);
    let tb = &gl.ctx().objs_ref().textures[b as usize];
    assert_eq!((tb.texfmt, tb.format), (GLES_TEXFMT_SRGB8_A8, GL_RGB));
    assert_eq!(storage(&gl, b)[..8], [10, 120, 250, 255, 0, 1, 2, 255]);
    let bind = crate::gl::draw::texture_bind_2d(tb);
    assert_eq!((bind.format, bind.no_alpha), (GLES_TEXFMT_SRGB8_A8, 1));
}

#[test]
fn generate_mipmap_of_a_one_row_texture_averages_pairs() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let img: Vec<u8> = [10u8, 21, 30, 50].iter().flat_map(|v| [*v, 0, 255, 7]).collect();
    tex_image(0, 4, 1, GL_RGBA, GL_UNSIGNED_BYTE, &img);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    let s = storage(&gl, name);
    /* (10+21)/2 = 15.5 -> 16, (30+50)/2 = 40; then (16+40)/2 = 28 */
    assert_eq!(s[16..24], [16, 0, 255, 7, 40, 0, 255, 7]);
    assert_eq!(s[24..28], [28, 0, 255, 7]);
    assert_eq!(gl.ctx().objs().textures[name as usize].levels, 3);
}

/// gl_test's integer bilinear reference for one channel of destination
/// texel (x, y) of a `dw x dh` level made from the `w x h` one above
/// (`at(x, y)` reads it): source u = ((2i+1) n0 - n1) / (2 n1) per axis,
/// weights over 2 n1, rounded half up. The sample's f32 weights may sit
/// one LSB away (gl_test 250 tolerates one).
fn bilinear_ref(
    at: &dyn Fn(usize, usize) -> u64,
    (w, h): (usize, usize),
    (dw, dh): (usize, usize),
    x: usize,
    y: usize,
) -> i32 {
    let axis = |n0: usize, n1: usize, i: usize| {
        let (num, den) = ((2 * i + 1) * n0 - n1, 2 * n1);
        let lo = num / den;
        (lo, (lo + 1).min(n0 - 1), (num % den) as u64)
    };
    let (y0, y1, fy) = axis(h, dh, y);
    let (x0, x1, fx) = axis(w, dw, x);
    let (dx, dy) = (2 * dw as u64, 2 * dh as u64);
    let d = dx * dy;
    let sum = (dx - fx) * (dy - fy) * at(x0, y0)
        + fx * (dy - fy) * at(x1, y0)
        + (dx - fx) * fy * at(x0, y1)
        + fx * fy * at(x1, y1);
    ((2 * sum + d) / (2 * d)) as i32
}

/// gl_test 250 miplevels (record 2026-12-11-t6-sweep-750dec0b): the
/// generated 800x600 chain, levels 1..9, against the case's integer
/// bilinear reference (driver/tools/pvrlab/gl_test.c `miplevels_axis` /
/// `miplevels_compare`: texel i of n1 reads source u = ((2i+1) n0 - n1) /
/// (2 n1), weights over 2 n1 per axis, rounded half up). The odd steps
/// (75 -> 37 at levels 4..7, and 3 -> 1 at level 9) were a 2x2 box that
/// dropped the last texel.
#[test]
fn generate_mipmap_of_an_800x600_chain_is_the_bilinear_sample_on_odd_steps() {
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let name = new_tex();
    let mut seed = 0x2545_f491u32;
    let base: Vec<u8> = (0..800 * 600 * 4)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) as u8
        })
        .collect();
    tex_image(0, 800, 600, GL_RGBA, GL_UNSIGNED_BYTE, &base);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[name as usize];
    assert_eq!(t.chain_levels, 10);
    let (offs, pitches): (Vec<usize>, Vec<usize>) =
        (0..10u32).map(|l| (t.level_off[l as usize] as usize, t.level_pitch_at(l) as usize * 4)).unzip();
    let s = storage(&gl, name);
    let (mut w, mut h) = (800usize, 600usize);
    for l in 1..10 {
        let (dw, dh) = ((w / 2).max(1), (h / 2).max(1));
        let (src, sp) = (offs[l - 1], pitches[l - 1]);
        for y in 0..dh {
            for x in 0..dw {
                for c in 0..4 {
                    let at = |xx: usize, yy: usize| s[src + yy * sp + xx * 4 + c] as u64;
                    let want = bilinear_ref(&at, (w, h), (dw, dh), x, y);
                    let got = s[offs[l] + y * pitches[l] + x * 4 + c] as i32;
                    assert!((got - want).abs() <= 1, "level {l} ({x}, {y}) channel {c}: {got} vs {want}");
                }
            }
        }
        (w, h) = (dw, dh);
    }
}

#[test]
fn generate_mipmap_fills_every_level_of_a_32x64_chain_one_wide_tail_included() {
    /* dEQP's texture.mipmap.2d.generate.*_non_square: a 32x64 chain ends
     * 1x2, 1x1. glGenerateMipmap fills levels with the CPU box filter
     * through the texture's CPU view at GlTexture::level_pitch, never
     * through the PBE, so the 1-wide levels' one-texel rows are written
     * where the TPU reads them (and the attachment rule for a 1-wide
     * multi-row level does not apply). Offsets and pitches here are
     * spelled out, not taken from the code under test. */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let (w0, h0) = (32usize, 64usize);
    let mut lvl: Vec<Vec<[u8; 4]>> =
        (0..h0).map(|y| (0..w0).map(|x| [((x * 7 + y * 3) % 256) as u8, y as u8, x as u8, 255]).collect()).collect();
    let img: Vec<u8> = lvl.iter().flatten().flatten().copied().collect();
    tex_image(0, w0 as i32, h0 as i32, GL_RGBA, GL_UNSIGNED_BYTE, &img);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.levels, t.chain_levels), (7, 7));
    let s = storage(&gl, name);
    let (mut w, mut h, mut off) = (w0, h0, 0usize);
    for l in 0..7 {
        /* one texel a row at every level: 32..2 are their own width and
         * the 1x2, 1x1 tail is one texel, not a pair */
        let pitch = w;
        for (y, row) in lvl.iter().enumerate() {
            for (x, px) in row.iter().enumerate() {
                let o = off + (y * pitch + x) * 4;
                assert_eq!(&s[o..o + 4], px, "level {l} ({w}x{h}) texel ({x},{y})");
            }
        }
        off += pitch * h * 4;
        /* the next level: 2x2 (or 1x2 once one texel wide) box, rounded half up */
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let (sx, sy) = (if w > 1 { 2 } else { 1 }, if h > 1 { 2 } else { 1 });
        lvl = (0..nh)
            .map(|y| {
                (0..nw)
                    .map(|x| {
                        let mut px = [0u8; 4];
                        for (c, out) in px.iter_mut().enumerate() {
                            let mut sum = 0u32;
                            for j in 0..sy {
                                for i in 0..sx {
                                    sum += lvl[y * sy + j][x * sx + i][c] as u32;
                                }
                            }
                            let n = (sx * sy) as u32;
                            *out = ((sum + n / 2) / n) as u8;
                        }
                        px
                    })
                    .collect()
            })
            .collect();
        (w, h) = (nw, nh);
    }
}

#[test]
fn generate_mipmap_keeps_level_0() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    let s = storage(&gl, name);
    assert_eq!(s[..16], ramp(4)[..]);
    /* (1+5+9+13)/4 = 7 ... */
    assert_eq!(s[16..20], [7, 8, 9, 10]);
}

#[test]
fn generate_mipmap_of_a_one_column_texture_averages_rows() {
    /* uploads place the rows of a 1-wide level tex_pitch(1) = 2 texels
     * apart (tex_image_width_1_rows_are_a_texel_pair_apart); the filter
     * must read them there */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let img: Vec<u8> = [10u8, 30, 50, 70].iter().flat_map(|v| [*v, *v, *v, 255]).collect();
    tex_image(0, 1, 4, GL_RGBA, GL_UNSIGNED_BYTE, &img);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    let off = gl.ctx().objs().textures[name as usize].level_off[1] as usize;
    assert_eq!(storage(&gl, name)[off..off + 4], [20, 20, 20, 255]);
}

#[test]
fn generated_and_uploaded_one_column_levels_share_a_layout() {
    let gl = TestGl::new(4, 4);
    /* 2x4 of constant rows 10, 30, 50, 70: level 1 (1x2) is 20, 60; level 2 is 40 */
    let img: Vec<u8> = [10u8, 30, 50, 70].iter().flat_map(|v| [*v; 8]).collect();
    let a = new_tex();
    tex_image(0, 2, 4, GL_RGBA, GL_UNSIGNED_BYTE, &img);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    let b = new_tex();
    tex_image(0, 2, 4, GL_RGBA, GL_UNSIGNED_BYTE, &img);
    tex_image(1, 1, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[20, 20, 20, 20, 60, 60, 60, 60]);
    tex_image(2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, &[40, 40, 40, 40]);
    assert_eq!(storage(&gl, a), storage(&gl, b));
}

/// The PowerVR's NPOT chain on this PowerVR-shaped mock: glGenerateMipmap
/// of a 6x5 image lays its chain out as the 8x8 chain (`pot_chain_layout`:
/// levels 8x8, 4x4, 2x2 back to back, pitches 8, 4, 2), keeps level 0's
/// texels at the 8-texel pitch and box-filters 3x2 and 1x1 into the top
/// left of levels 1 and 2. In both versions: the ES 2.0 surface claims
/// GL_OES_texture_npot. Until 2026-10-08 the store kept level 0 alone
/// and GL's chain was only recorded (glmark2 terrain aliased on the
/// AM62P).
///
/// Revert check: `npot_mip_chains` without its PowerVR arm leaves
/// `chain_levels` 1 here.
#[test]
fn generate_mipmap_lays_the_powervr_npot_chain_out_as_its_pot_extent() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let base: Vec<u8> = (0..30u8).flat_map(|i| [i * 8, 240 - i * 8, i, 255 - i]).collect();
    tex_image(0, 6, 5, GL_RGBA, GL_UNSIGNED_BYTE, &base);
    assert_eq!(gl.ctx().objs().textures[name as usize].chain_levels, 1, "one level until asked");
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[name as usize];
    assert!(t.pot_chain);
    assert_eq!((t.chain_levels, t.levels, t.levels_written, t.chain_pitch), (3, 3, 3, 0));
    assert_eq!((t.level_defined, t.level_bad), (0b111, 0), "6x5, 3x2, 1x1");
    assert_eq!(t.level_off[..3], [0, 8 * 8 * 4, 8 * 8 * 4 + 4 * 4 * 4]);
    assert_eq!([t.level_pitch_at(0), t.level_pitch_at(1), t.level_pitch_at(2)], [8, 4, 2]);
    assert_eq!((t.level_pitch(6), t.level_pitch(3), t.level_pitch(1)), (8, 4, 2), "by GL's width");
    assert!(t.mem.size >= (8 * 8 + 4 * 4 + 2 * 2 + 1) * 4, "the whole 8x8 chain");
    let s = storage(&gl, name);
    for y in 0..5 {
        assert_eq!(s[y * 32..y * 32 + 24], base[y * 24..y * 24 + 24], "level 0 row {y} kept");
    }
    /* level 1 (6x5 -> 3x2, the height step odd) is the bilinear sample of
     * level 0, level 2 (3x2 -> 1x1) reads column 1 alone */
    let l1 = t.level_off[1] as usize;
    for y in 0..2 {
        for x in 0..3 {
            for c in 0..4 {
                let at = |xx: usize, yy: usize| base[(yy * 6 + xx) * 4 + c] as u64;
                let want = bilinear_ref(&at, (6, 5), (3, 2), x, y);
                let got = s[l1 + y * 16 + x * 4 + c] as i32;
                assert!((got - want).abs() <= 1, "level 1 ({x}, {y}) channel {c}: {got} vs {want}");
            }
        }
    }
    let l2 = t.level_off[2] as usize;
    for c in 0..4 {
        let at = |xx: usize, yy: usize| s[l1 + yy * 16 + xx * 4 + c] as u64;
        let want = bilinear_ref(&at, (3, 2), (1, 1), 0, 0);
        assert!((s[l2 + c] as i32 - want).abs() <= 1, "level 2 channel {c}");
    }
}

/// glmark2 terrain's 800x600 RGBA8 chain, laid out by glGenerateMipmap
/// on the PowerVR-shaped mock, is Mesa's: its level offsets and pitches
/// equal [`mesa_pvr_chain`] level for level, and the storage holds the
/// whole 1024x1024 chain.
#[test]
fn the_powervr_800x600_chain_has_mesas_offsets() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 800, 600, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[name as usize];
    let (off, pitch, size) = mesa_pvr_chain(800, 600, 4);
    assert_eq!((t.chain_levels, t.pot_chain), (10, true));
    for l in 0..10 {
        assert_eq!(t.level_off[l], off[l], "level {l} offset");
        assert_eq!(t.level_pitch_at(l as u32), pitch[l], "level {l} pitch");
    }
    assert!(t.mem.size >= size as usize);
}

/// A NPOT cube map keeps its base level on the PowerVR's shape and,
/// since the texture.specification cube_57x57 cases
/// (tests/pvr_npot_cube.rs), the levels after it: the chain is laid out
/// packed ([`packed_npot_cube`]), level l the six faces of
/// max(6 >> l, 1) rows stacked right after level l - 1 (not at the
/// power-of-two step of the stacked height, 64 rows for 36), which the
/// native cube's copy re-lays for the TPU. Until then it kept its base
/// level alone.
#[test]
fn a_powervr_npot_cube_keeps_its_base_level() {
    let gl = TestGl::new(4, 4);
    let mut name: GLuint = 0;
    let face = ramp(36);
    // SAFETY: room for one name; plain GL calls with a 6x6 image per face.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_CUBE_MAP, name);
        for f in 0..6 {
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                6,
                6,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                ptr(&face),
            );
        }
        glGenerateMipmap(GL_TEXTURE_CUBE_MAP);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[name as usize];
    assert_eq!((t.chain_levels, t.levels, t.pot_chain), (3, 3, false));
    assert_eq!((t.level_defined, t.level_bad), (0b111, 0), "GL's chain recorded");
    assert!(packed_npot_cube_of(t));
    for l in 1..3u32 {
        let (_, ph) = level_size(t, l - 1);
        let prev = t.level_off[l as usize - 1] + t.level_pitch_at(l - 1) * ph * 6 * 4;
        assert_eq!(t.level_off[l as usize], prev, "level {l} right after level {}", l - 1);
    }
    /* level 1 face 2 (3x3) is face 2's 2x2 boxes, as for a 2D chain */
    // SAFETY: the storage's CPU view, which the generation wrote.
    let s = unsafe { core::slice::from_raw_parts(t.mem.cpu as *const u8, t.mem.size) };
    let at = |l: u32, f: u32, x: u32, y: u32| {
        (t.level_off[l as usize] + ((f * level_size(t, l).1 + y) * t.level_pitch_at(l) + x) * 4) as usize
    };
    for c in 0..4 {
        let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|&(x, y)| u32::from(s[at(0, 2, x, y) + c])).sum();
        assert_eq!(u32::from(s[at(1, 2, 0, 0) + c]), (sum + 2) / 4, "level 1 face 2 (0, 0) channel {c}");
    }
}

/// The level sizes of glmark2 terrain's 800x600 chain (GL_OES_texture_npot:
/// floor at every step, ten levels) and where each backend's layout puts
/// them. The GC7000's (`mip_level_align` 64): one 800-texel pitch, every
/// level 64-aligned, which 3200-byte rows already are. The V3D's
/// (packed, `native_layered_textures`): each level at its own pair-padded
/// pitch, a 1-wide level one texel a row. The PowerVR's (`pot_stack`):
/// Mesa pvr's layout of the 1024x1024 physical extent ([`mesa_pvr_chain`],
/// written from Mesa's rules and not from `chain_layout_npot`), for
/// 800x600 and the odd shapes 100x60 and 3x5 too.
/// Mesa 26.2.1 pvr's layout of a `w x h` image with a full mip chain, cpp
/// `bpp`, written from Mesa's rules (src/imagination/vulkan/pvr_image.c,
/// not vendored: docs/notes/pvr-render-pool.md records
/// them):
/// `pvr_image_plane_init_physical_extent` rounds the extent of a
/// multi-level image up to `util_next_power_of_two` per axis;
/// `pvr_image_plane_setup_mip_levels` gives level l `pitch = cpp *
/// u_minify(pw, l)` and `height_pitch = u_minify(ph, l)`, `offset =
/// layer_size` (then `layer_size += size`), and adds the levels to 1x1 to
/// the layer ("the hw calculates layer strides as if a full mip chain up
/// until 1x1x1 were present"). Returns (offset of each level, its pitch
/// in texels, the layer size).
fn mesa_pvr_chain(w: u32, h: u32, bpp: u32) -> (Vec<u32>, Vec<u32>, u32) {
    let u_minify = |v: u32, l: u32| (v >> l).max(1);
    let (pw, ph) = (w.next_power_of_two(), h.next_power_of_two());
    let (mut off, mut pitch, mut layer_size) = (Vec::new(), Vec::new(), 0u32);
    let mut l = 0;
    loop {
        let (lw, lh) = (u_minify(pw, l), u_minify(ph, l));
        off.push(layer_size);
        pitch.push(lw);
        layer_size += bpp * lw * lh;
        if lw == 1 && lh == 1 {
            return (off, pitch, layer_size);
        }
        l += 1;
    }
}

#[test]
fn an_800x600_npot_chain_is_laid_out_per_backend() {
    let sizes = [(800, 600), (400, 300), (200, 150), (100, 75), (50, 37), (25, 18), (12, 9), (6, 4), (3, 2), (1, 1)];
    assert_eq!(context::gl_mip_levels(800, 600), 10);
    /* GC7000 */
    let (off, levels, bytes, pitch) = chain_layout_npot(800, 600, 1, 4, false, 64, false, true).unwrap();
    assert_eq!((levels, pitch), (10, 800));
    let mut rows = 0;
    for (i, &(_, h)) in sizes.iter().enumerate() {
        assert_eq!(off[i], 3200 * rows, "GC7000 level {i}");
        rows += h;
    }
    assert_eq!(bytes, 3200 * rows);
    assert_eq!(rows, 1196);
    /* V3D */
    let (off, levels, bytes, pitch) = chain_layout_npot(800, 600, 1, 4, false, 0, false, true).unwrap();
    assert_eq!((levels, pitch), (10, 0));
    let mut at = 0;
    for (i, &(w, h)) in sizes.iter().enumerate() {
        assert_eq!(off[i], at, "V3D level {i}");
        let p = if w == 1 { 1 } else { tex_pitch(w) };
        at += p * h * 4;
    }
    assert_eq!(bytes, at);
    assert_eq!(at, 4 * (800 * 600 + 400 * 300 + 200 * 150 + 100 * 75 + 50 * 37 + 26 * 18 + 12 * 9 + 6 * 4 + 4 * 2 + 1));
    /* PowerVR: Mesa's offsets and sizes, GL's level count */
    for (w, h, levels) in [(800, 600, 10u8), (100, 60, 7), (3, 5, 3)] {
        let (off, lv, bytes, pitch) = chain_layout_npot(w, h, 1, 4, false, 0, true, true).unwrap();
        let (moff, mpitch, msize) = mesa_pvr_chain(w, h, 4);
        assert_eq!((lv, pitch), (levels, 0), "PowerVR {w}x{h}: levels, no chain pitch");
        assert_eq!(lv, context::gl_mip_levels(w, h));
        assert_eq!(off[..lv as usize], moff[..lv as usize], "PowerVR {w}x{h}: offsets");
        assert_eq!(bytes, msize, "PowerVR {w}x{h}: the layer, as if the chain went to 1x1");
        for l in 0..lv as u32 {
            let p = context::pot_chain_level_pitch(w, l);
            assert_eq!(p, mpitch[l as usize], "PowerVR {w}x{h} level {l} pitch");
            let (gw, gh) = ((w >> l).max(1), (h >> l).max(1));
            let (pw, ph) = ((w.next_power_of_two() >> l).max(1), (h.next_power_of_two() >> l).max(1));
            assert!(gw <= pw && gh <= ph, "GL's level {l} in the top left of the physical one");
        }
    }
    assert_eq!(mesa_pvr_chain(800, 600, 4).2, 5_592_404, "4 * (1024^2 + 512^2 + ... + 1)");
    /* one level without npot_chain, or for a stacked cube (6 layers) */
    assert_eq!(chain_layout_npot(800, 600, 1, 4, false, 0, true, false).unwrap().1, 1);
    assert_eq!(chain_layout_npot(6, 6, 6, 4, false, 0, true, true).unwrap().1, 1);
    assert_eq!(chain_layout(800, 600, 1, 4, false, 64, false).unwrap().1, 1);
    assert_eq!(chain_layout(800, 600, 1, 4, false, 0, false).unwrap().1, 1);
    /* a power-of-two size is the chain it always was */
    assert_eq!(chain_layout_npot(64, 32, 1, 4, false, 0, false, true), chain_layout(64, 32, 1, 4, false, 0, false));
}

/// A heap that refuses the chain: glGenerateMipmap of a 5x3 image is
/// GL_OUT_OF_MEMORY and the texture keeps level 0 (its storage, texels
/// and record), so it still samples and stays framebuffer-complete.
#[test]
fn generate_mipmap_refused_the_chain_keeps_level_0() {
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let name = new_tex();
    let base: Vec<u8> = (0..15u8).flat_map(|i| [i * 10, 200 - i * 10, 7, 255]).collect();
    tex_image(0, 5, 3, GL_RGBA, GL_UNSIGNED_BYTE, &base);
    let before = storage(&gl, name);
    let (gpu, defined) = {
        let t = &gl.ctx().objs_ref().textures[name as usize];
        (t.mem.gpu, t.level_defined)
    };
    let mut fb = 0u32;
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
    }
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    let allocs = gl.live_allocs();
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.live_allocs(), allocs, "nothing allocated, nothing freed");
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(!t.mem.impl_.is_null() && t.mem.gpu == gpu, "level 0's storage stays");
    assert_eq!((t.width, t.height, t.chain_levels, t.level_defined), (5, 3, 1, defined));
    assert_eq!(storage(&gl, name), before, "level 0's texels stay");
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
}

/// A level above 0 uploaded before level 0 that lays the chain out again
/// (relayout_keeping_levels) leaves the texture and the level already
/// uploaded as they were when the new storage is refused, and when it could
/// not be cleared (no CPU view, a failed gpu_write): it may hold another
/// object's bytes.
#[test]
fn a_relayout_keeps_its_levels_when_refused_or_not_cleared() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    /* level 1 of 2x2: a 4x4 chain */
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    let (gpu, defined) = {
        let t = &gl.ctx().objs_ref().textures[name as usize];
        (t.mem.gpu, t.level_defined)
    };
    assert_eq!(defined, 0b10);
    let before = storage(&gl, name);
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    /* level 1 of 4x2: an 8x4 chain, refused */
    tex_image(1, 4, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(8));
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.mem.gpu, t.level_defined, t.width, t.height), (gpu, defined, 4, 4), "the texture as it was");
    assert_eq!(storage(&gl, name), before, "level 1's texels stay");

    gl.set_pool_budget(None);
    gl.set_cpu_mapping(false);
    let unmapped = new_tex();
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let gpu = gl.ctx().objs_ref().textures[unmapped as usize].mem.gpu;
    let before = storage(&gl, unmapped);
    let allocs = gl.live_allocs();
    gl.fail_gpu_write_in(1);
    tex_image(1, 4, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(8));
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.live_allocs(), allocs, "the new storage is returned");
    let t = &gl.ctx().objs_ref().textures[unmapped as usize];
    assert_eq!((t.mem.gpu, t.level_defined, t.width, t.height), (gpu, 0b10, 4, 4), "the texture as it was");
    assert_eq!(storage(&gl, unmapped), before, "level 1's texels stay");
}

/// On a backend that holds a NPOT chain (the GC7000's shape here; the
/// V3D's in v3d/backend_tests.rs): glGenerateMipmap of a 5x3 image lays
/// its chain out (5x3, 2x1, 1x1), keeps level 0's texels and
/// box-filters the rest from it; the texture's state survives.
#[test]
fn generate_mipmap_lays_a_npot_chain_out_where_the_backend_holds_one() {
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let name = new_tex();
    let base: Vec<u8> = (0..15u8).flat_map(|i| [i * 10, 200 - i * 10, 7, 255]).collect();
    tex_image(0, 5, 3, GL_RGBA, GL_UNSIGNED_BYTE, &base);
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_MIRRORED_REPEAT as GLint);
    }
    assert_eq!(gl.ctx().objs().textures[name as usize].chain_levels, 1, "one level until asked");
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[name as usize];
    assert_eq!((t.chain_levels, t.levels, t.levels_written), (3, 3, 3));
    assert_eq!((t.level_defined, t.level_bad, t.max_level), (0b111, 0, MAX_LEVEL_DEFAULT));
    assert_eq!((t.min_filter, t.wrap_s), (GL_NEAREST_MIPMAP_NEAREST, GL_MIRRORED_REPEAT));
    let pitch = t.level_pitch(5) as usize * 4;
    assert_eq!(pitch, 24, "the GC7000's one chain pitch, pair-padded");
    let (l1, l2) = (t.level_off[1] as usize, t.level_off[2] as usize);
    assert_eq!((l1 % 64, l2 % 64), (0, 0));
    let s = storage(&gl, name);
    for y in 0..3 {
        assert_eq!(s[y * pitch..y * pitch + 20], base[y * 20..y * 20 + 20], "level 0 row {y} kept");
    }
    /* level 1 (5x3 -> 2x1, both steps odd): the bilinear sample of level 0 */
    for x in 0..2 {
        for c in 0..4 {
            let at = |xx: usize, yy: usize| base[(yy * 5 + xx) * 4 + c] as u64;
            let want = bilinear_ref(&at, (5, 3), (2, 1), x, 0);
            assert!((s[l1 + x * 4 + c] as i32 - want).abs() <= 1, "level 1 ({x}, 0) channel {c}");
        }
    }
    assert_eq!(s[l2 + 3], 255, "level 2's alpha");
}

/// The application's own levels of a NPOT image (GL_OES_texture_npot):
/// on a backend that holds the chain, level 1 at GL's size lays it out
/// and its texels land there; on the PowerVR's shape it is recorded and
/// not held (`tex_image_level_on_npot_texture_follows_the_version`).
#[test]
fn a_npot_level_above_0_grows_the_chain_where_the_backend_holds_one() {
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let name = new_tex();
    tex_image(0, 6, 6, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(36));
    tex_image(1, 3, 3, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(9));
    tex_image(2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[name as usize];
    assert_eq!((t.chain_levels, t.levels, t.level_defined, t.level_bad), (3, 3, 0b111, 0));
    let (pitch, l1, l2) = (t.level_pitch(3) as usize * 4, t.level_off[1] as usize, t.level_off[2] as usize);
    let s = storage(&gl, name);
    assert_eq!(s[..24], ramp(36)[..24], "level 0 kept across the new layout");
    for y in 0..3 {
        assert_eq!(s[l1 + y * pitch..l1 + y * pitch + 12], ramp(9)[y * 12..y * 12 + 12], "level 1 row {y}");
    }
    assert_eq!(s[l2..l2 + 4], [1, 2, 3, 4]);
}

#[test]
fn generate_mipmap_errors() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL calls.
    unsafe {
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no texture bound");
        new_tex();
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no storage");
        glGenerateMipmap(BAD_TARGET);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glGenerateMipmap(GL_TEXTURE_3D);
        /* not an ES 2.0 target (`es3_only_texture_target`) */
        let want = if crate::REPORT_ES2 { GL_INVALID_ENUM } else { GL_INVALID_OPERATION };
        assert_eq!(gl.error(), want, "no 3D texture bound");
        glGenerateMipmap(GL_TEXTURE_CUBE_MAP);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no cube map bound");
    }
}
