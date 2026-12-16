// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL core's half of the GC7000UL's sRGB8_ALPHA8 colour buffers on the
//! host (family `gc-srgb-target`, tools/cts/x2-gles3-families/; issue #24;
//! docs/es3/srgb.md 3.2, 6.1).
//!
//! The GC7000UL's pixel engine draws the sRGB surface as A8R8G8B8, the
//! RGBA8888 surface's format plus the encode bit, so whatever it renders
//! into an `SRGB8_ALPHA8` image lies B,G,R,A in memory, as RGBA8 does on
//! this GPU (`YakoglBackend::rt_rgba8888_is_bgra`). The GL core must read
//! such an image back in that order: glReadPixels hands back R,G,B,A of the
//! stored (encoded) bytes, and glBlitFramebuffer decodes an sRGB source's
//! red, green and blue to linear and encodes an sRGB destination's (ES 3.0.6
//! 4.3.3; the formulas of docs/es3/srgb.md's appendix), alpha a linear byte,
//! in the pixel engine's order on both sides. A renderbuffer has done so
//! since 1a3d6a910; a texture level takes the order through
//! `texture::take_pe_order` when a draw first renders into it, which this
//! file pins for the sRGB class too.
//!
//! No GPU runs: the stand-in back end has the GC7000's channel order and
//! stores a clear as its pixel engine does (the clear colour clamped, red,
//! green and blue encoded for the sRGB surface, in B,G,R,A); every value
//! read back is checked against the ES 3.0 formulas computed here in f64.
//! Whether the board's PE encodes and blends as Mesa's etnaviv relies on is
//! the board's question (docs/es3/srgb.md B1, B4), not this file's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_srgb_target
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the ES 3.0 formulas (docs/es3/srgb.md appendix), in f64 ------------- */

/// 8-bit sRGB to linear (ES 3.0.6 3.8.16).
fn decode(i: u8) -> f64 {
    let c = i as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear to 8-bit sRGB (ES 3.0.6 4.1.8): clamped, the nearest byte.
fn encode(l: f64) -> u8 {
    let l = l.clamp(0.0, 1.0);
    let s = if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5).floor() as u8
}

/// A linear value as an unsigned normalised byte.
fn unorm(l: f64) -> u8 {
    (l.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

/* ---- a context on the host with the GC7000's channel order --------------- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// A clear as the GC7000's pixel engine stores it into an RGBA8888 or an
/// sRGB surface (both A8R8G8B8): the colour clamped to [0, 1], red, green
/// and blue encoded for the sRGB surface, the bytes B,G,R,A. The row pitch
/// is the width (every image here is 4 wide); a scissor keeps the clear to
/// its columns. Other targets are left alone.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if !d.do_clear {
        return 0;
    }
    let n = (d.num_targets as usize).max(1);
    for i in 0..n {
        let (gpu, w, h, format) = if d.num_targets == 0 {
            (d.target_gpu, d.target_w, d.target_h, d.target_format)
        } else {
            let t = &d.targets[i];
            (t.gpu, t.w, t.h, t.format)
        };
        if gpu == 0 || (d.clear_target_mask != 0 && d.clear_target_mask & (1 << i) == 0) {
            continue;
        }
        let srgb = backend::gles_surf_is_srgb(format);
        if !srgb && format != backend::GLES_SURF_RGBA8888 {
            continue;
        }
        let c = d.clear_rgba.map(|v| v as f64);
        let ch = |k: usize| if srgb { encode(c[k]) } else { unorm(c[k]) };
        let px = [ch(2), ch(1), ch(0), unorm(c[3])];
        /* the scissor's columns (the tests scissor whole columns only) */
        let (x0, x1) = if d.scissor {
            (d.scissor_rect[0].max(0) as u32, (d.scissor_rect[0] + d.scissor_rect[2]).max(0) as u32)
        } else {
            (0, w)
        };
        let base = gpu as *mut u8;
        for y in 0..h {
            for x in x0..x1.min(w) {
                core::ptr::copy_nonoverlapping(px.as_ptr(), base.add(((y * w + x) * 4) as usize), 4);
            }
        }
    }
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The GC7000's answer where it matters here: its RGBA8888 (and so sRGB)
/// target is B,G,R,A.
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"gc-srgb-target".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: true,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const W: GLsizei = 4;
const H: GLsizei = 2;

/// A framebuffer, bound to both targets, with a `format` renderbuffer of
/// W x H on colour attachment 0.
fn rb_fbo(format: GLenum) -> GLuint {
    let (mut rb, mut fb) = (0, 0);
    // SAFETY: room for one name each.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, format, W, H);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    }
    fb
}

/// A framebuffer, bound to both targets, with level 0 of a W x H 2D
/// texture of `internalformat` on colour attachment 0; its texels are
/// `texels` (R,G,B,A, as the application gives them) or none.
fn tex_fbo(internalformat: GLenum, texels: Option<&[u8]>) -> GLuint {
    let (mut t, mut fb) = (0, 0);
    let p = texels.map_or(core::ptr::null(), |s| s.as_ptr() as *const c_void);
    // SAFETY: room for one name each; `texels` holds W x H RGBA texels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, internalformat as GLint, W, H, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
    }
    fb
}

fn clear(fb: GLuint, c: [f32; 4]) {
    // SAFETY: plain GL calls on a framebuffer this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glClearColor(c[0], c[1], c[2], c[3]);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// Every pixel of `fb` as glReadPixels(RGBA, UNSIGNED_BYTE) gives it.
fn read(fb: GLuint) -> Vec<[u8; 4]> {
    let mut px = vec![0x77u8; (W * H * 4) as usize];
    // SAFETY: room for W x H RGBA pixels.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    px.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
}

fn blit(src: GLuint, dst: GLuint) {
    // SAFETY: plain GL calls on framebuffers this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
        glBlitFramebuffer(0, 0, W, H, 0, 0, W, H, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// A colour of distinct channels, so a red/blue swap shows: linear.
const LINEAR: [f32; 4] = [0.8, 0.4, 0.1, 0.6];

/// Its stored sRGB bytes in R,G,B,A (alpha linear).
fn encoded() -> [u8; 4] {
    let c = LINEAR.map(|v| v as f64);
    [encode(c[0]), encode(c[1]), encode(c[2]), unorm(c[3])]
}

/// Its RGBA8 bytes.
fn linear_bytes() -> [u8; 4] {
    LINEAR.map(|v| unorm(v as f64))
}

/// glReadPixels of an sRGB image the pixel engine rendered: the encoded
/// bytes in R,G,B,A, for a renderbuffer and for a texture level alike.
/// dEQP fbo.color.clear / tex2d / repeated_clear .srgb8_alpha8 read their
/// result this way.
#[test]
fn read_pixels_of_a_rendered_srgb_image_is_rgba_encoded() {
    let _g = context();
    for (name, fb) in [("renderbuffer", rb_fbo(GL_SRGB8_ALPHA8)), ("texture", tex_fbo(GL_SRGB8_ALPHA8, None))] {
        clear(fb, LINEAR);
        for p in read(fb) {
            assert_eq!(p, encoded(), "{name}: R,G,B,A of the encoded bytes");
        }
    }
}

/// A texture the CPU filled before the first draw into it: the draw takes
/// it to the pixel engine's order (`texture::take_pe_order`), so the
/// texels it does not cover read back as uploaded, R,G,B,A, the same as
/// for RGBA8; the cleared column reads its clear; and a sub-image upload
/// after the draw follows the order the texture is in now.
#[test]
fn an_uploaded_srgb_texture_keeps_its_texels_once_drawn_into() {
    let _g = context();
    let up: Vec<u8> = (0..W * H).flat_map(|i| [10 + i as u8, 100, 200, 255 - i as u8]).collect();
    for f in [GL_RGBA8, GL_SRGB8_ALPHA8] {
        let fb = tex_fbo(f, Some(&up));
        /* a scissored clear of the left column: the rest stays uploaded */
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SCISSOR_TEST);
            glScissor(0, 0, 1, H);
        }
        clear(fb, LINEAR);
        // SAFETY: plain GL call.
        unsafe { glDisable(GL_SCISSOR_TEST) };
        let got = read(fb);
        for (i, p) in got.iter().enumerate() {
            if i % W as usize != 0 {
                assert_eq!(p[..], up[i * 4..i * 4 + 4], "{f:#x}: texel {i} as uploaded");
            } else if f == GL_SRGB8_ALPHA8 {
                assert_eq!(*p, encoded(), "{f:#x}: texel {i} cleared, encoded");
            } else {
                assert_eq!(*p, linear_bytes(), "{f:#x}: texel {i} cleared");
            }
        }
        let texel = [1u8, 2, 3, 4];
        // SAFETY: the texture bound by tex_fbo; `texel` holds one RGBA texel.
        unsafe {
            glTexSubImage2D(GL_TEXTURE_2D, 0, 2, 1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, texel.as_ptr() as *const c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(read(fb)[(W + 2) as usize], texel, "{f:#x}: a sub-image upload after the draw");
    }
}

/// glBlitFramebuffer from a rendered sRGB image into RGBA8: red, green and
/// blue decoded to linear (then stored as unorm bytes), alpha a linear
/// byte; from RGBA8 into sRGB: encoded; sRGB to sRGB: the bytes. Each image
/// a renderbuffer or a texture level the pixel engine rendered, B,G,R,A in
/// memory. dEQP fbo.blit.conversion.srgb8_alpha8_to_* and
/// repeated_clear.blit.{rbo,tex2d}.srgb8_alpha8.
#[test]
fn blit_decodes_an_srgb_source_and_encodes_an_srgb_destination() {
    let _g = context();
    let e = encoded();
    let decoded = [unorm(decode(e[0])), unorm(decode(e[1])), unorm(decode(e[2])), e[3]];
    let srgb = |tex: bool| if tex { tex_fbo(GL_SRGB8_ALPHA8, None) } else { rb_fbo(GL_SRGB8_ALPHA8) };
    let rgba8 = |tex: bool| if tex { tex_fbo(GL_RGBA8, None) } else { rb_fbo(GL_RGBA8) };
    for (s_tex, d_tex) in [(false, false), (true, false), (false, true), (true, true)] {
        let what = format!("source {}, destination {}", ["rbo", "tex"][s_tex as usize], ["rbo", "tex"][d_tex as usize]);

        /* sRGB into RGBA8: decoded */
        let (s, d) = (srgb(s_tex), rgba8(d_tex));
        clear(s, LINEAR);
        clear(d, [0.0; 4]);
        blit(s, d);
        for p in read(d) {
            assert_eq!(p, decoded, "{what}: sRGB to RGBA8 decodes");
        }

        /* RGBA8 into sRGB: encoded */
        let (s, d) = (rgba8(s_tex), srgb(d_tex));
        clear(s, LINEAR);
        clear(d, [0.0; 4]);
        blit(s, d);
        let l = linear_bytes();
        let want = [encode(l[0] as f64 / 255.0), encode(l[1] as f64 / 255.0), encode(l[2] as f64 / 255.0), l[3]];
        for p in read(d) {
            assert_eq!(p, want, "{what}: RGBA8 to sRGB encodes");
        }

        /* sRGB into sRGB: the bytes */
        let (s, d) = (srgb(s_tex), srgb(d_tex));
        clear(s, LINEAR);
        clear(d, [0.0; 4]);
        blit(s, d);
        for p in read(d) {
            assert_eq!(p, e, "{what}: sRGB to sRGB keeps the bytes");
        }
    }
}
