// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! What `eglCreateImage` and `eglCreateImageKHR` accept as a texture source
//! (EGL 1.5 section 3.9, EGL_KHR_gl_image; issue #24):
//!
//! - the attribute list is read up to EGL_NONE, as EGLAttrib by one entry
//!   point and as EGLint by the other: EGL_GL_TEXTURE_LEVEL and
//!   EGL_IMAGE_PRESERVED are taken, an unknown attribute is
//!   EGL_BAD_PARAMETER and a 3D texture's z-offset EGL_BAD_MATCH;
//! - a level the texture has no image of is EGL_BAD_MATCH; a level above 0
//!   that it has is EGL_BAD_PARAMETER, as only level 0 is made;
//! - level 0 of a texture with other levels needs a complete one, and a cube
//!   map needs level 0 of all six faces;
//! - a renderbuffer and a native pixmap ignore the level.
//!
//! On the GC7000UL the textures and renderbuffers are the back end's own
//! (tiled storage); on the other GPUs a stand-in table with linear storage.
//! No case draws.
//!
//! HOST-ONLY: not a board result.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test egl_image_source_rules
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_image_source_rules
//! ```

#![cfg(all(
    feature = "host-test",
    any(feature = "gpu-vivante", feature = "gpu-powervr"),
    feature = "shaderc-online",
    not(feature = "report-es2")
))]

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use std::sync::Mutex;
use yakogl::backend;
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform ----------------------------------------------- */

/// Zeroed memory, kept for the process: no address comes twice.
fn host_memory(size: usize) -> u64 {
    Box::leak(vec![0u64; size.div_ceil(8) + 512].into_boxed_slice()).as_mut_ptr().addr().next_multiple_of(4096) as u64
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = host_memory(size);
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p, phys: p, size, impl_: p as *mut c_void } };
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: as in `p_gpu_alloc`.
    unsafe { *out = OsalGpuMem { cpu: phys as *mut c_void, gpu: phys, phys, size, impl_: phys as *mut c_void } };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    0
}

unsafe extern "C" fn p_query(_what: u32, _out: *mut c_void, _out_sz: usize) -> i32 {
    -22
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: Some(p_map_phys),
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: None,
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/* ---- the back end -------------------------------------------------------- */

#[cfg(feature = "gpu-vivante")]
fn backend_up() {
    // SAFETY: the tables are statics; the caller holds SERIAL.
    unsafe {
        backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
    }
}

#[cfg(feature = "gpu-vivante")]
fn backend_down() {
    yakogl::vivante::backend::gc_shutdown();
}

#[cfg(not(feature = "gpu-vivante"))]
fn backend_up() {
    use yakogl::backend::{YakoglBackend, GLES_HEAP_PROGRAM, GLES_HEAP_SHADER};

    unsafe extern "C" fn b_init() -> i32 {
        0
    }
    unsafe extern "C" fn b_heap_base(heap: u32) -> u64 {
        match heap {
            GLES_HEAP_SHADER => 0x1000_0000,
            GLES_HEAP_PROGRAM => 0x2000_0000,
            _ => 0x4000_0000,
        }
    }
    static BACKEND: YakoglBackend = YakoglBackend {
        name: c"egl_image_source_rules".as_ptr(),
        native_attrib_formats: 0,
        rt_rgba8888_is_bgra: false,
        mip_level_align: 0,
        compressed_blocks_in_rows: false,
        native_layered_textures: false,
        front_facing_shader_variant: false,
        etc1_decoded_at_upload: false,
        init: Some(b_init),
        shutdown: None,
        draw: None,
        flush: None,
        finish: None,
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
    // SAFETY: the table is a static; the caller holds SERIAL.
    unsafe { backend::g_backend = &BACKEND };
}

#[cfg(not(feature = "gpu-vivante"))]
fn backend_down() {}

/* ---- the application ----------------------------------------------------- */

/// The EGL state and the tables are the process's: one test at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// Run `case` with a current ES 3 context on a pbuffer.
fn with_context(case: impl FnOnce(EGLDisplay)) {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: one test at a time (SERIAL); the tables are static; the lists
    // are EGL_NONE-terminated and every pointer is live for its call.
    let dpy = unsafe {
        osal_set_ops(&OSAL);
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        backend_up();
        let dpy = eglGetDisplay(null_mut());
        assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
        let cfg_list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
        let (mut cfg, mut n) = (null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1);
        let pb = [EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE];
        let s = eglCreatePbufferSurface(dpy, cfg, pb.as_ptr());
        let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let c = eglCreateContext(dpy, cfg, null_mut(), ctx_list.as_ptr());
        assert_eq!(eglMakeCurrent(dpy, s, s, c), 1, "a current context");
        dpy
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(dpy)));
    // SAFETY: as above. eglTerminate destroys the surface and context.
    unsafe {
        eglMakeCurrent(dpy, null_mut(), null_mut(), null_mut());
        eglTerminate(dpy);
    }
    backend_down();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

const CUBE: u32 = EGL_GL_TEXTURE_CUBE_MAP_POSITIVE_X as u32;
const TEX_2D: u32 = EGL_GL_TEXTURE_2D as u32;

/// Level `level`, `size` texels square, of the texture bound for `target`.
fn level_image(target: GLenum, level: GLint, size: GLsizei) {
    // SAFETY: a plain GL call; null pixels only specify the level.
    unsafe {
        glTexImage2D(target, level, GL_RGBA as GLint, size, size, 0, GL_RGBA, GL_UNSIGNED_BYTE, null());
    }
    no_error("glTexImage2D");
}

/// A new texture, bound to `target`.
fn new_texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

/// A 2D texture with the levels `levels`, each of its chain's size from 8x8.
fn texture_2d(levels: &[GLint]) -> GLuint {
    let t = new_texture(GL_TEXTURE_2D);
    for &l in levels {
        level_image(GL_TEXTURE_2D, l, 8 >> l);
    }
    t
}

/// A cube map whose face f has the levels `levels(f)`, each of its chain's
/// size from 8x8.
fn cube(levels: impl Fn(u32) -> &'static [GLint]) -> GLuint {
    let t = new_texture(GL_TEXTURE_CUBE_MAP);
    for f in 0..6 {
        for &l in levels(f) {
            level_image(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, l, 8 >> l);
        }
    }
    t
}

/// The error of one create call, the image destroyed if one was made.
fn outcome(dpy: EGLDisplay, img: EGLImage) -> EGLint {
    // SAFETY: plain EGL calls; `img` is this display's.
    unsafe {
        let err = eglGetError();
        assert_eq!(img.is_null(), err != EGL_SUCCESS, "an image exactly when it succeeds: 0x{err:x}");
        if !img.is_null() {
            assert_eq!(eglDestroyImage(dpy, img), 1);
        }
        err
    }
}

/// eglCreateImageKHR and eglCreateImage of `buffer` with `list` (name and
/// value pairs, without the EGL_NONE; `None` is a null list): the one error
/// both give (EGL_SUCCESS: an image).
fn create(dpy: EGLDisplay, target: u32, buffer: EGLClientBuffer, list: Option<&[i32]>) -> EGLint {
    // SAFETY: a plain EGL call.
    let ctx = if target == EGL_NATIVE_PIXMAP_KHR as u32 { null_mut() } else { unsafe { eglGetCurrentContext() } };
    let narrow: Option<Vec<EGLint>> = list.map(|l| l.iter().copied().chain([EGL_NONE]).collect());
    let wide: Option<Vec<EGLAttrib>> = narrow.as_ref().map(|l| l.iter().map(|&v| v as EGLAttrib).collect());
    // SAFETY: `buffer` names an object of `target`'s kind or none; each list
    // is null or EGL_NONE-terminated.
    let khr = unsafe {
        let p = narrow.as_ref().map_or(null(), |l| l.as_ptr());
        outcome(dpy, eglCreateImageKHR(dpy, ctx, target, buffer, p))
    };
    // SAFETY: as above.
    let core = unsafe {
        let p = wide.as_ref().map_or(null(), |l| l.as_ptr());
        outcome(dpy, eglCreateImage(dpy, ctx, target, buffer, p))
    };
    assert_eq!(khr, core, "eglCreateImageKHR and eglCreateImage, {list:?}");
    core
}

fn of_texture(dpy: EGLDisplay, target: u32, name: GLuint, list: Option<&[i32]>) -> EGLint {
    create(dpy, target, name as usize as EGLClientBuffer, list)
}

fn level(dpy: EGLDisplay, target: u32, name: GLuint, level: i32) -> EGLint {
    of_texture(dpy, target, name, Some(&[EGL_GL_TEXTURE_LEVEL, level]))
}

/// Delete textures: a storage that was an image's holds its slot of the
/// image table while a texture uses it.
fn delete(names: &[GLuint]) {
    // SAFETY: `names.len()` names.
    unsafe { glDeleteTextures(names.len() as GLsizei, names.as_ptr()) };
}

/// Level 0 is a source however the list says so.
fn level_0_is_a_source(dpy: EGLDisplay, target: u32, name: GLuint) {
    let lists: [Option<&[i32]>; 6] = [
        None,
        Some(&[]),
        Some(&[EGL_GL_TEXTURE_LEVEL, 0]),
        Some(&[EGL_IMAGE_PRESERVED, 1]),
        Some(&[EGL_IMAGE_PRESERVED, 0, EGL_GL_TEXTURE_LEVEL, 0]),
        /* a name given twice takes its later value */
        Some(&[EGL_GL_TEXTURE_LEVEL, 1, EGL_GL_TEXTURE_LEVEL, 0]),
    ];
    for list in lists {
        assert_eq!(of_texture(dpy, target, name, list), EGL_SUCCESS, "target 0x{target:x}, {list:?}");
    }
}

/* ---- the cases ------------------------------------------------------------ */

#[test]
fn level_0_of_one_level_or_of_a_complete_texture_is_a_source() {
    with_context(|dpy| {
        /* [0, 1]: complete with the maximum level at 1 (EGL 1.5's levels x
         * to y) */
        for levels in [&[0][..], &[0, 1, 2, 3], &[0, 1]] {
            let t = texture_2d(levels);
            level_0_is_a_source(dpy, TEX_2D, t);
            delete(&[t]);
        }
        for f in 0..6 {
            let (one, full) = (cube(|_| &[0]), cube(|_| &[0, 1, 2, 3]));
            level_0_is_a_source(dpy, CUBE + f, one);
            level_0_is_a_source(dpy, CUBE + f, full);
            delete(&[one, full]);
        }
    });
}

#[test]
fn a_level_above_0_is_refused() {
    with_context(|dpy| {
        let full = texture_2d(&[0, 1, 2, 3]);
        for l in 1..4 {
            assert_eq!(level(dpy, TEX_2D, full, l), EGL_BAD_PARAMETER, "level {l}");
        }
        let full_cube = cube(|_| &[0, 1, 2, 3]);
        assert_eq!(level(dpy, CUBE, full_cube, 1), EGL_BAD_PARAMETER);
        /* the refusals left the textures as they were */
        level_0_is_a_source(dpy, TEX_2D, full);
        level_0_is_a_source(dpy, CUBE, full_cube);
        no_error("the refusals");
    });
}

#[test]
fn a_level_the_texture_does_not_have_is_a_bad_match() {
    with_context(|dpy| {
        let one = texture_2d(&[0]);
        let one_cube = cube(|_| &[0]);
        for l in [1, 3, 4, 16, 100, i32::MAX, -1] {
            assert_eq!(level(dpy, TEX_2D, one, l), EGL_BAD_MATCH, "level {l}");
            assert_eq!(level(dpy, CUBE, one_cube, l), EGL_BAD_MATCH, "cube level {l}");
        }
        assert_eq!(level(dpy, TEX_2D, texture_2d(&[0, 1, 2, 3]), 4), EGL_BAD_MATCH);
        /* an EGLAttrib is wider than an EGLint: 2^32 is not level 0 */
        #[cfg(target_pointer_width = "64")]
        {
            let list = [EGL_GL_TEXTURE_LEVEL as EGLAttrib, 1 << 32, EGL_NONE as EGLAttrib];
            // SAFETY: a texture name and an EGL_NONE-terminated list.
            let img = unsafe {
                eglCreateImage(dpy, eglGetCurrentContext(), TEX_2D, one as usize as EGLClientBuffer, list.as_ptr())
            };
            assert_eq!(outcome(dpy, img), EGL_BAD_MATCH);
        }
        /* a name that is no texture of the target stays a bad parameter */
        assert_eq!(level(dpy, TEX_2D, 999, 1), EGL_BAD_PARAMETER);
        assert_eq!(level(dpy, TEX_2D, 0, 1), EGL_BAD_PARAMETER);
        assert_eq!(level(dpy, TEX_2D, one_cube, 1), EGL_BAD_PARAMETER);
    });
}

#[test]
fn level_0_of_an_incomplete_texture_with_other_levels_is_refused() {
    with_context(|dpy| {
        /* a hole */
        let hole = texture_2d(&[0, 2]);
        assert_eq!(of_texture(dpy, TEX_2D, hole, None), EGL_BAD_PARAMETER);
        assert_eq!(level(dpy, TEX_2D, hole, 2), EGL_BAD_PARAMETER);
        assert_eq!(level(dpy, TEX_2D, hole, 1), EGL_BAD_MATCH);
        /* a level of another size */
        let odd = texture_2d(&[0]);
        level_image(GL_TEXTURE_2D, 1, 3);
        assert_eq!(of_texture(dpy, TEX_2D, odd, None), EGL_BAD_PARAMETER);
        /* no level 0 */
        let no_base = texture_2d(&[1]);
        assert_eq!(of_texture(dpy, TEX_2D, no_base, None), EGL_BAD_PARAMETER);
        assert_eq!(level(dpy, TEX_2D, no_base, 1), EGL_BAD_PARAMETER);
        /* nothing at all */
        assert_eq!(of_texture(dpy, TEX_2D, new_texture(GL_TEXTURE_2D), None), EGL_BAD_PARAMETER);
    });
}

#[test]
fn a_cube_with_a_missing_face_is_refused() {
    with_context(|dpy| {
        for missing in 0..6u32 {
            let t = cube(|_| &[]);
            for f in (0..6).filter(|&f| f != missing) {
                level_image(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, 0, 8);
            }
            for f in 0..6 {
                assert_eq!(of_texture(dpy, CUBE + f, t, None), EGL_BAD_PARAMETER, "face {f}, {missing} missing");
            }
            assert_eq!(level(dpy, CUBE, t, 1), EGL_BAD_MATCH);
            /* with the sixth face it is one */
            level_image(GL_TEXTURE_CUBE_MAP_POSITIVE_X + missing, 0, 8);
            level_0_is_a_source(dpy, CUBE + missing, t);
            delete(&[t]);
        }
        /* one face has a level the others lack */
        let t = cube(|f| if f == 2 { &[0, 1] } else { &[0] });
        assert_eq!(of_texture(dpy, CUBE, t, None), EGL_BAD_PARAMETER);
        assert_eq!(of_texture(dpy, CUBE + 2, t, None), EGL_BAD_PARAMETER);
        assert_eq!(level(dpy, CUBE, t, 1), EGL_BAD_PARAMETER);
    });
}

#[test]
fn other_attributes_are_refused_for_a_texture() {
    with_context(|dpy| {
        let t = texture_2d(&[0]);
        let c = cube(|_| &[0]);
        for (target, name) in [(TEX_2D, t), (CUBE, c)] {
            assert_eq!(of_texture(dpy, target, name, Some(&[EGL_WIDTH, 8])), EGL_BAD_PARAMETER);
            let list = [EGL_GL_TEXTURE_LEVEL, 0, 0x7fff_0000, 0];
            assert_eq!(of_texture(dpy, target, name, Some(&list)), EGL_BAD_PARAMETER);
            assert_eq!(of_texture(dpy, target, name, Some(&[EGL_GL_TEXTURE_ZOFFSET, 0])), EGL_BAD_MATCH);
            level_0_is_a_source(dpy, target, name);
        }
    });
}

#[test]
fn a_renderbuffer_and_a_native_pixmap_ignore_the_level() {
    with_context(|dpy| {
        let mut rb = 0;
        // SAFETY: room for one name; plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 16, 16);
        }
        no_error("renderbuffer storage");
        let pixmap = GlesNativeWindow {
            phys: host_memory(16 * 16 * 4),
            width: 16,
            height: 16,
            stride_bytes: 16 * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888,
        };
        let sources = [
            (EGL_GL_RENDERBUFFER as u32, rb as usize as EGLClientBuffer),
            (EGL_NATIVE_PIXMAP_KHR as u32, &pixmap as *const GlesNativeWindow as EGLClientBuffer),
        ];
        let lists: [Option<&[i32]>; 4] = [
            None,
            Some(&[EGL_IMAGE_PRESERVED, 1]),
            Some(&[EGL_GL_TEXTURE_LEVEL, 3]),
            Some(&[EGL_GL_TEXTURE_ZOFFSET, 1, EGL_WIDTH, 2]),
        ];
        for (target, buffer) in sources {
            for list in lists {
                assert_eq!(create(dpy, target, buffer, list), EGL_SUCCESS, "target 0x{target:x}, {list:?}");
            }
        }
    });
}
