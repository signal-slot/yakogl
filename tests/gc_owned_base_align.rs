// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL: the storage the back end owns the layout of is allocated on the
//! layout's own alignment (issue #24).
//!
//! `vivante::owned` puts a texture of 8- or 16-byte texels on a page
//! (`WIDE_BASE_ALIGN`), and the board's pool gives 64 bytes unless a caller
//! asks for more (src/osal/zephyr_gc.c). The GL core did not ask, so the
//! i.MX8MP refused RG16F, RGBA16F and RGBA32I images with GL_OUT_OF_MEMORY,
//! while the host's stand-in allocators, which hand out whole pages, showed
//! nothing. The stand-in here gives a block 64 bytes and never by chance
//! more, unless `gpu_alloc`'s flags ask (`OSAL_MEM_ALIGN_SHIFT` in
//! include/gles_osal.h). On it:
//!
//! - RG16F, RGBA16F, RGBA16I, RGB16F and RGBA32I textures (2D, cube, 2D
//!   array, 3D; glTexStorage*, glTexImage2D, and the storage
//!   glGenerateMipmap lays out again) and renderbuffers are created without
//!   a GL error, on a page;
//! - RGBA8 storage and buffers ask for no more than 64 bytes; depth storage,
//!   SUPER_TILED, asks for a page too (`SUPER_BASE_ALIGN`,
//!   tests/gc_owned_depth_pictures.rs).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_base_align
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, WIDE_BASE_ALIGN};

/* ---- the stand-in OSAL: a pool that gives 64 bytes unless asked for more -- */

const POOL_ALIGN: u64 = 64;
const PAGE: u64 = 4096;

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    /// The alignment each allocation asked for, in order.
    asked: Vec<u64>,
    fence: i64,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The alignment `flags` ask for, as include/gles_osal.h defines it
/// (`osal_mem_align`): bits 8 to 12 hold its log2.
fn asked_of(flags: u32) -> u64 {
    1 << ((flags >> 8) & 0x1f)
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let align = asked_of(flags);
        p.asked.push(align);
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let next = p.bump.entry(heap_base).or_insert(heap_base + PAGE);
        let mut gpu = next.next_multiple_of(align.max(POOL_ALIGN));
        if align <= POOL_ALIGN && gpu.is_multiple_of(PAGE) {
            gpu += POOL_ALIGN; /* a page is given only to who asks for one */
        }
        *next = gpu + size as u64;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, owned
/// storage as every build has it (the default), and a fresh context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    assert!(owned::enabled(), "owned storage is the default");
    most_asked(); /* what the bring-up and the test before asked for */
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// The largest alignment asked for since the last call.
fn most_asked() -> u64 {
    with_platform(|p| core::mem::take(&mut p.asked).into_iter().max().unwrap_or(0))
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// (name, internal format, format, type) of the formats held in 8 or 16
/// bytes a texel.
const WIDE: [(&str, GLenum, GLenum, GLenum); 5] = [
    ("RG16F", GL_RG16F, GL_RG, GL_HALF_FLOAT),
    ("RGBA16F", GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT),
    ("RGBA16I", GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT),
    ("RGB16F", GL_RGB16F, GL_RGB, GL_HALF_FLOAT),
    ("RGBA32I", GL_RGBA32I, GL_RGBA_INTEGER, GL_INT),
];

fn texture(target: GLenum) -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
    }
    t
}

fn tex_mem(name: GLuint) -> OsalGpuMem {
    let ctx = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Texture, name).expect("a texture");
    ctx.texture_object(slot).expect("a texture object").mem
}

fn renderbuffer(internal: GLenum) -> OsalGpuMem {
    let mut rb: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, internal, 21, 9);
    }
    let ctx = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, rb).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object").mem
}

/// No GL error, and storage on a page.
fn on_a_page(what: &str, m: OsalGpuMem) {
    assert_eq!(err(), GL_NO_ERROR, "{what}: the GL error");
    assert!(!m.impl_.is_null(), "{what}: no storage");
    assert_eq!(m.gpu % u64::from(WIDE_BASE_ALIGN), 0, "{what}: the base {:#x}", m.gpu);
}

#[test]
fn wide_textures_start_on_a_page() {
    on_gc7000(|| {
        for (name, internal, format, type_) in WIDE {
            // SAFETY: plain GL calls; no pixels are passed.
            unsafe {
                let t = texture(GL_TEXTURE_2D);
                glTexStorage2D(GL_TEXTURE_2D, 3, internal, 21, 9);
                on_a_page(&format!("{name} glTexStorage2D"), tex_mem(t));

                let t = texture(GL_TEXTURE_2D);
                for (w, h) in [(16, 16), (64, 32)] {
                    glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, w, h, 0, format, type_, core::ptr::null());
                    on_a_page(&format!("{name} glTexImage2D {w}x{h}"), tex_mem(t));
                }

                let t = texture(GL_TEXTURE_CUBE_MAP);
                glTexStorage2D(GL_TEXTURE_CUBE_MAP, 2, internal, 16, 16);
                on_a_page(&format!("{name} cube"), tex_mem(t));

                for target in [GL_TEXTURE_2D_ARRAY, GL_TEXTURE_3D] {
                    let t = texture(target);
                    glTexStorage3D(target, 1, internal, 12, 8, 3);
                    on_a_page(&format!("{name} target {target:#x}"), tex_mem(t));
                }
            }
        }
    });
}

#[test]
fn a_chain_laid_out_again_starts_on_a_page() {
    on_gc7000(|| {
        /* a non-power-of-two level 0 is one level until glGenerateMipmap
         * moves it into storage for the whole chain */
        let texels = [0x3800u16; 21 * 9 * 4];
        let t = texture(GL_TEXTURE_2D);
        // SAFETY: `texels` holds the image.
        unsafe {
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA16F as GLint,
                21,
                9,
                0,
                GL_RGBA,
                GL_HALF_FLOAT,
                texels.as_ptr() as *const c_void,
            );
            on_a_page("RGBA16F 21x9", tex_mem(t));
            let before = tex_mem(t).gpu;
            glGenerateMipmap(GL_TEXTURE_2D);
            on_a_page("RGBA16F 21x9 with its mipmaps", tex_mem(t));
            assert_ne!(tex_mem(t).gpu, before, "the chain was laid out again");
        }
    });
}

#[test]
fn wide_renderbuffers_start_on_a_page() {
    on_gc7000(|| {
        for (name, internal, ..) in WIDE {
            on_a_page(&format!("{name} renderbuffer"), renderbuffer(internal));
        }
    });
}

#[test]
fn everything_else_asks_for_no_page() {
    on_gc7000(|| {
        let mut buffer: GLuint = 0;
        // SAFETY: plain GL calls; no data is passed.
        unsafe {
            let t = texture(GL_TEXTURE_2D);
            glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 64, 64);
            assert!(!tex_mem(t).impl_.is_null());
            assert!(!renderbuffer(GL_RGBA8).impl_.is_null());
            glGenBuffers(1, &mut buffer);
            glBindBuffer(GL_ARRAY_BUFFER, buffer);
            glBufferData(GL_ARRAY_BUFFER, 8192, core::ptr::null(), GL_STATIC_DRAW);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert!(most_asked() <= POOL_ALIGN, "a page asked for storage that needs 64 bytes");
        /* depth storage is SUPER_TILED: a page, as the wide formats */
        // SAFETY: a plain GL call.
        unsafe {
            let t = texture(GL_TEXTURE_2D);
            glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT24, 64, 64);
            on_a_page("a depth texture", tex_mem(t));
        }
        on_a_page("a depth renderbuffer", renderbuffer(GL_DEPTH24_STENCIL8));
        assert_eq!(most_asked(), u64::from(owned::SUPER_BASE_ALIGN));
        renderbuffer(GL_RGBA16F);
        assert_eq!(most_asked(), u64::from(WIDE_BASE_ALIGN));
    });
}
