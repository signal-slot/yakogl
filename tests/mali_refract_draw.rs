// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test of glmark2's refract texture drawn minified on the Mali
//! back end after D-NPOTMIP (plan #367, issues #32 and #20): an NPOT RGBA
//! image of refract's size (1600x1200, `RefractRenderTarget` at glmark2's
//! default 800x600 canvas, both sides NPOT) is uploaded, glGenerateMipmap
//! builds its chain, GL_LINEAR_MIPMAP_LINEAR (or GL_LINEAR_MIPMAP_NEAREST)
//! minifies it, and one quad per level is drawn with a viewport of that
//! level's size (`max(1600 >> l, 1)` x `max(1200 >> l, 1)`, coordinates 0..1,
//! so the quad's level of detail is `l`), levels 0 to 10. The shaders are
//! written for this test and compile clean on the Mali compiler at the tip.
//!
//! Level reached: draw submission. The host has no Mali OSAL, so the
//! stand-in back end (the one of `tests/mali_npot_mip.rs`) hands each draw to
//! `mali_draw`, which takes it and ends at `-ENODEV`; no shader runs and no
//! pixel is written, so glReadPixels of a quad is only checked to raise no
//! error. What a minified quad would read back on a board is the level it
//! samples (at its own size every fragment lands on a texel centre of level
//! `l`), so the pixels are checked where the Mali would fetch them: through
//! the descriptor `host_texture_of` builds for the draw's binding (as
//! `mali_draw` builds it on the board), the texels at level `l`'s address
//! and pitch are read back and compared with that level's expected average
//! (a 1-texel checker averages to one grey from level 1 down; two halves keep
//! their sides). `tests/mali_npot_mip.rs` pins the descriptor's layout
//! (addresses, pitch, level count); this test pins the draw: every draw is
//! taken with no GL error, its viewport and texture binding, and what the
//! levels it samples hold.
//!
//! Not a tools/check.sh row.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_refract_draw
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::arena::Pool;
use yakogl::mali::backend::{host_texture_of, mali_draw, yakogl_backend_mali};
use yakogl::mali::frame::SampledTexture;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENODEV;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u8; size].into_boxed_slice()).as_mut_ptr();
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

/// What the back end was handed for a draw: the sampled texture's binding,
/// the viewport and target, and what the Mali made of it.
#[derive(Clone, Copy)]
struct Seen {
    bind: GlesTextureBind,
    viewport: [i32; 4],
    target: (u32, u32),
    mali: i32,
}

// SAFETY: the binding's pointer is only read on the test's own thread, under LOCK.
unsafe impl Send for Seen {}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 || d.num_textures == 0 {
        return 0;
    }
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen {
        bind: d.textures[0],
        viewport: d.viewport,
        target: (d.target_w, d.target_h),
        mali,
    });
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

/// The Mali's table with the stand-in's own entries (a draw that records, a
/// heap base, no hardware to start or wait for).
fn stand_in() -> &'static YakoglBackend {
    let m = &yakogl_backend_mali;
    Box::leak(Box::new(YakoglBackend {
        name: m.name,
        native_attrib_formats: m.native_attrib_formats,
        rt_rgba8888_is_bgra: m.rt_rgba8888_is_bgra,
        mip_level_align: m.mip_level_align,
        compressed_blocks_in_rows: m.compressed_blocks_in_rows,
        native_layered_textures: m.native_layered_textures,
        front_facing_shader_variant: m.front_facing_shader_variant,
        etc1_decoded_at_upload: m.etc1_decoded_at_upload,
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
        max_instance_divisor: m.max_instance_divisor,
        wait_kick: None,
        samples_texel_copies: m.samples_texel_copies,
        attachment_gone: None,
        depth_resolve: None,
        query_begin: None,
        query_end: None,
        query_result: None,
        generate_mipmap: m.generate_mipmap,
        return_mipmap_chain: m.return_mipmap_chain,
        linear_row_align: m.linear_row_align,
        uniforms_host_only: m.uniforms_host_only,
        ds_write: None,
        stencil_resolve: None,
        max_samples: m.max_samples,
    }))
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = stand_in();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n as usize]));
        s
    }
}

const VERT: &str = "attribute vec2 a_pos;
attribute vec2 a_uv;
varying mediump vec2 v_uv;
void main()
{
    gl_Position = vec4(a_pos, 0.0, 1.0);
    v_uv = a_uv;
}
";
const FRAG: &str = "precision mediump float;
uniform sampler2D u_tex;
varying mediump vec2 v_uv;
void main()
{
    gl_FragColor = texture2D(u_tex, v_uv);
}
";

fn program() -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, VERT), shader(GL_FRAGMENT_SHADER, FRAG));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glBindAttribLocation(p, 1, c"a_uv".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"u_tex".as_ptr()), 0);
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/// refract's colour texture at glmark2's default canvas: 800x600 times 2.
const W: u32 = 1600;
const H: u32 = 1200;
/// floor(log2(1600)) + 1: 1600, 800, 400, 200, 100, 50, 25, 12, 6, 3, 1.
const LEVELS: u32 = 11;

/// Level `l`'s extent by the floor rule.
fn extent(l: u32) -> (u32, u32) {
    ((W >> l).max(1), (H >> l).max(1))
}

const A: [u8; 4] = [240, 16, 64, 255];
const B: [u8; 4] = [16, 240, 192, 255];
/// The average of `A` and `B`, every channel's (a + b) / 2.
const GREY: [u8; 4] = [128, 128, 128, 255];

/// A 1-texel checker of `A` and `B`: every 2x2 block of level 0 averages
/// to `GREY`.
fn checker() -> Vec<u8> {
    let mut v = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            v.extend_from_slice(if (x + y) & 1 == 0 { &A } else { &B });
        }
    }
    v
}

/// `A` on the left half, `B` on the right.
fn halves() -> Vec<u8> {
    let mut v = Vec::with_capacity((W * H * 4) as usize);
    for _ in 0..H {
        for x in 0..W {
            v.extend_from_slice(if x < W / 2 { &A } else { &B });
        }
    }
    v
}

/// refract's texture as glmark2 builds it: RGBA, `min` / GL_LINEAR,
/// clamped, the image, then glGenerateMipmap; on unit 0.
fn mipmapped(texels: &[u8], min: GLenum) -> GLuint {
    let mut tex = 0;
    // SAFETY: room for one name; the texels cover the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            W as GLsizei,
            H as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr().cast(),
        );
        assert_eq!(err(), GL_NO_ERROR, "the image");
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    assert_eq!(err(), GL_NO_ERROR, "glGenerateMipmap");
    tex
}

/// An RGBA8 colour target of level 0's size, on unit 1 so that unit 0 keeps
/// the sampled texture.
fn target() -> (GLuint, GLuint) {
    let (mut fbo, mut tex) = (0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glActiveTexture(GL_TEXTURE1);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            W as GLsizei,
            H as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glActiveTexture(GL_TEXTURE0);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    (fbo, tex)
}

/// Two triangles over the viewport, coordinates 0..1 across it.
static POS: [f32; 12] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 1.0];
static UV: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0];

/// Draw the quad minified onto level `l`'s size and read it back; what the
/// back end was given. Both the draw and the read must raise no error.
fn draw_level(l: u32) -> Seen {
    let (w, h) = extent(l);
    let mut px = vec![0u8; (w * h * 4) as usize];
    SEEN.lock().unwrap().clear();
    // SAFETY: the arrays are static and outlive the draw; `px` holds w x h
    // RGBA8 pixels at the default pack alignment (rows of 4-byte texels).
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, UV.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        assert_eq!(err(), GL_NO_ERROR, "level {l}: the draw");
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
    }
    assert_eq!(err(), GL_NO_ERROR, "level {l}: glReadPixels");
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    let s = *s.last().expect("the draw reached the back end");
    assert_eq!(s.mali, -ENODEV, "level {l}: the Mali takes the draw");
    assert_eq!(s.viewport, [0, 0, w as i32, h as i32], "level {l}: the viewport");
    assert_eq!(s.target, (W, H), "level {l}: the colour target");
    assert_eq!((s.bind.type_, s.bind.width, s.bind.height), (GLES_TEXTYPE_2D, W, H), "level {l}");
    assert_eq!((s.bind.mip_levels, s.bind.incomplete), (LEVELS as u8, 0), "level {l}: complete, every level");
    s
}

/// The texture the Mali describes for the draw's binding.
fn describe(s: &Seen) -> SampledTexture {
    let mut mem = vec![0u8; 1 << 20];
    let mut pool = Pool::new("data", 0x4000_0000, &mut mem).unwrap();
    host_texture_of(&s.bind, &mut pool).expect("the Mali describes the texture")
}

/// Level `l`'s texels where the Mali fetches them: the descriptor's address
/// and pitch for that level, `max(w >> l, 1)` x `max(h >> l, 1)`.
fn fetched(t: &SampledTexture, l: u32) -> Vec<[u8; 4]> {
    assert!(l < t.levels, "the descriptor names level {l}");
    let (w, h) = extent(l);
    let lv = t.level[l as usize];
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        // SAFETY: the stand-in's allocator hands out host memory and uses its
        // address as the GPU address; the GL core keeps the storage alive
        // while the texture exists, and each row is `w` texels at `row_stride`.
        let row = unsafe {
            core::slice::from_raw_parts(
                (lv.gpu + u64::from(y) * u64::from(lv.row_stride)) as *const u8,
                (w * 4) as usize,
            )
        };
        out.extend_from_slice(row.as_chunks::<4>().0);
    }
    out
}

/// The rounded average of `px`, per channel.
fn average(px: &[[u8; 4]]) -> [u8; 4] {
    let mut sum = [0u64; 4];
    for p in px {
        for c in 0..4 {
            sum[c] += u64::from(p[c]);
        }
    }
    let n = px.len() as u64;
    sum.map(|s| ((s + n / 2) / n) as u8)
}

fn near(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    (0..4).all(|c| a[c].abs_diff(b[c]) <= tol)
}

fn delete(tex: &[GLuint], fbo: GLuint, prog: GLuint) {
    // SAFETY: names the test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        for t in tex {
            glDeleteTextures(1, t);
        }
        glDeleteProgram(prog);
    }
    assert_eq!(err(), GL_NO_ERROR, "clean-up");
}

/// refract's filter: every level drawn minified reaches the Mali trilinear,
/// and the level it samples holds the checker's average: level 0 the checker
/// itself, levels 1 to 10 the grey every 2x2 block of it averages to.
#[test]
fn every_minified_level_of_the_npot_chain_holds_its_average() {
    let _g = context();
    let prog = program();
    let (fbo, dst) = target();
    let tex = mipmapped(&checker(), GL_LINEAR_MIPMAP_LINEAR);
    for l in 0..LEVELS {
        let s = draw_level(l);
        assert_eq!(s.bind.mip_filter, 2, "level {l}: linear between levels");
        let t = describe(&s);
        assert_eq!(t.levels, LEVELS);
        assert_eq!(t.mipmap, yakogl::mali::genxml::v10::MipmapMode::TRILINEAR);
        let px = fetched(&t, l);
        if l == 0 {
            let (w, _) = extent(0);
            for (i, p) in px.iter().enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                assert_eq!(*p, if (x + y) & 1 == 0 { A } else { B }, "level 0 texel ({x}, {y})");
            }
            assert!(near(average(&px), GREY, 1), "level 0 averages {:?}", average(&px));
        } else {
            assert_eq!(average(&px), GREY, "level {l} ({:?}) averages", extent(l));
            for (i, p) in px.iter().enumerate() {
                assert!(near(*p, GREY, 1), "level {l} texel {i} is {p:?}, not the checker's grey");
            }
        }
    }
    delete(&[tex, dst], fbo, prog);
}

/// Two halves keep their sides down the chain: exactly while a level's width
/// halves evenly (levels 0 to 5, 1600 .. 50 wide, the split on a texel
/// edge), then the left edge stays `A`-red and the right `B`-green to level
/// 9 (3 wide), and level 10's one texel is a mix of the two.
#[test]
fn the_halves_of_refracts_image_stay_apart_in_the_minified_levels() {
    let _g = context();
    let prog = program();
    let (fbo, dst) = target();
    let tex = mipmapped(&halves(), GL_LINEAR_MIPMAP_LINEAR);
    let whole = {
        let mid = [(A[0] as u16 + B[0] as u16) / 2, (A[1] as u16 + B[1] as u16) / 2, (A[2] as u16 + B[2] as u16) / 2];
        [mid[0] as u8, mid[1] as u8, mid[2] as u8, 255]
    };
    for l in 0..LEVELS {
        let s = draw_level(l);
        let t = describe(&s);
        let px = fetched(&t, l);
        let (w, h) = extent(l);
        if l <= 5 {
            for (i, p) in px.iter().enumerate() {
                let x = i as u32 % w;
                assert_eq!(*p, if x < w / 2 { A } else { B }, "level {l} texel ({x}, {})", i as u32 / w);
            }
        } else if l <= 9 {
            for y in 0..h {
                let (left, right) = (px[(y * w) as usize], px[(y * w + w - 1) as usize]);
                assert!(left[0] > right[0] && left[1] < right[1], "level {l} row {y}: {left:?} | {right:?}");
            }
        }
        /* every texel lies between A and B, whatever the reduction; ES 2.0
         * 3.7.11 leaves the filter of an NPOT level open ("a box filter is
         * recommended"), and the GL core's box pairs texels 2i and 2i + 1, so
         * an odd level (25, 3 wide) drops its last column and the levels
         * below lean to A (level 10 is 191, 65, 92); only levels 0 to 6,
         * whose widths halve evenly, keep the image's average exactly */
        for p in &px {
            assert!((0..3).all(|c| p[c] >= A[c].min(B[c]) && p[c] <= A[c].max(B[c])), "level {l}: {p:?}");
        }
        if l <= 6 {
            assert!(near(average(&px), whole, 1), "level {l} averages {:?}", average(&px));
        }
    }
    delete(&[tex, dst], fbo, prog);
}

/// glmark2's other minifying mipmap filter: GL_LINEAR_MIPMAP_NEAREST reaches
/// the Mali as the nearest level, still with all 11 levels, and the level a
/// minified quad picks holds the checker's grey.
#[test]
fn linear_mipmap_nearest_samples_the_nearest_level_of_the_chain() {
    let _g = context();
    let prog = program();
    let (fbo, dst) = target();
    let tex = mipmapped(&checker(), GL_LINEAR_MIPMAP_NEAREST);
    for l in [1, 4, 7, 10] {
        let s = draw_level(l);
        assert_eq!(s.bind.mip_filter, 1, "level {l}: the nearest level");
        let t = describe(&s);
        assert_eq!(t.levels, LEVELS);
        assert_eq!(t.mipmap, yakogl::mali::genxml::v10::MipmapMode::NEAREST);
        assert_eq!(average(&fetched(&t, l)), GREY, "level {l}");
    }
    delete(&[tex, dst], fbo, prog);
}
