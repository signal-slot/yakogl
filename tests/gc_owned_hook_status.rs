// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (Vivante; host only), issue #24: a read or a write of tiled
//! storage that moved no texels is GL_OUT_OF_MEMORY, not a picture of zeros
//! or of old memory.
//!
//! The GL core moves the texels of owned storage through two hooks,
//! `read_texels` and `write_texels`, which answer whether they did. The
//! stand-in OSAL makes each of them fail:
//!
//! - a read: the GL core's own wait for the GPU is answered without the kick
//!   having completed, so the hook waits for it again, and that wait fails.
//!   glReadPixels, glBlitFramebuffer, glCopyTexSubImage2D and
//!   glGenerateMipmap raise the error and leave their destination as it was;
//! - a write: the storage has no CPU view. glTexImage2D, glTexSubImage2D, a
//!   decoded glCompressedTexImage2D and glCopyTexSubImage2D raise the error.
//!
//! Each command also runs with nothing failing: it then writes its
//! destination, so an untouched one is the failure's doing.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_hook_status
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::Mutex;
use yakogl::backend::{
    owned_layout, read_texels, write_texels, GlesTextureBind, TexelRect, GLES_TEXBIND_OWNED, GLES_TEXFMT_RGBA8,
    GLES_TEXTYPE_2D,
};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};

/* ---- the stand-in OSAL --------------------------------------------------- */

#[derive(Default)]
struct Platform {
    bump: u64,
    fence: i64,
    /// The newest fence that reads as complete.
    done: i64,
    /// Waits that are still answered 0, without completing their kick; the
    /// ones after them fail. `None`: every wait completes its kick.
    good_waits: Option<usize>,
    /// Waits that failed.
    failed: usize,
    /// Fresh memory has no CPU view.
    no_view: bool,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// Memory is never given back: a static of the library that still names a
/// block must find memory.
unsafe extern "C" fn p_gpu_alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 28 {
        return -12;
    }
    let mem = Vec::leak(vec![0u64; size.div_ceil(8)]).as_mut_ptr() as *mut c_void;
    let (gpu, no_view) = with_platform(|p| {
        /* one bump over every heap: no two blocks share an address */
        let at = p.bump;
        p.bump += (size as u64).next_multiple_of(4096);
        (heap + 0x1000 + at, p.no_view)
    });
    let cpu = if no_view { core::ptr::null_mut() } else { mem };
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: mem } };
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; a freed one is cleared.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        match &mut p.good_waits {
            None => p.done = p.done.max(fence),
            Some(0) => {
                p.failed += 1;
                return -110;
            }
            Some(n) => *n -= 1,
        }
        0
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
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
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// `case` on a fresh back end and platform, with a context current.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| *p = Platform { bump: p.bump, ..Platform::default() });
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        yakogl::gl::context::gl_context_create(64, 64)
    };
    assert!(!ctx.is_null(), "a context");
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    with_platform(|p| (p.good_waits, p.no_view) = (None, false));
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    gc_shutdown();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL helpers ----------------------------------------------------------- */

const SIDE: GLsizei = 16;
const BYTES: usize = (SIDE * SIDE * 4) as usize;
const UNTOUCHED: u8 = 0xee;

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// A bound 16x16 RGBA8 texture, every texel of every level `value`.
fn texture(levels: GLsizei, value: u8) -> GLuint {
    let mut tex = 0;
    let texels = [value; BYTES];
    // SAFETY: plain GL calls; the texels outlive the uploads.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, levels, GL_RGBA8, SIDE, SIDE);
        for l in 0..levels {
            let w = SIDE >> l;
            glTexSubImage2D(GL_TEXTURE_2D, l, 0, 0, w, w, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        }
    }
    assert_eq!(err(), GL_NO_ERROR);
    tex
}

fn framebuffer(tex: GLuint) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    fb
}

/// A framebuffer, left bound, whose image a clear renders into: a read of it
/// waits for that kick. (The stand-in GPU draws nothing: the texels stay.)
fn rendered(value: u8) -> GLuint {
    let fb = framebuffer(texture(1, value));
    // SAFETY: a plain GL call.
    unsafe { glClear(GL_COLOR_BUFFER_BIT) };
    assert_eq!(err(), GL_NO_ERROR);
    fb
}

/// Every byte texture `tex` stores.
fn stored(tex: GLuint) -> Vec<u8> {
    let c = yakogl::gl::context::current().expect("the context");
    let m = &c.objs_ref().textures[tex as usize].mem;
    assert!(!m.cpu.is_null());
    // SAFETY: the storage's CPU view; nothing writes it during the copy.
    unsafe { core::slice::from_raw_parts(m.cpu as *const u8, m.size) }.to_vec()
}

/// `command` with its read failing or not: the error it raises. A failing one
/// gets one wait answered, the GL core's, and meets the failure at the next,
/// which is the hook's.
fn run(failing: bool, command: impl FnOnce()) -> GLenum {
    assert_eq!(err(), GL_NO_ERROR, "the setup");
    with_platform(|p| {
        assert!(p.done < p.fence || !failing || p.fence == 0, "nothing was waited for yet");
        (p.good_waits, p.failed) = (failing.then_some(1), 0);
    });
    command();
    let (left, failed) = with_platform(|p| (p.good_waits.take(), p.failed));
    if failing {
        assert_eq!(left, Some(0), "the GL core's own wait was answered");
        assert_eq!(failed, 1, "one wait failed: the hook's");
    }
    err()
}

/* ---- reads that fail ------------------------------------------------------ */

#[test]
fn a_failed_read_leaves_the_pixels_of_gl_read_pixels() {
    for failing in [false, true] {
        on_gc7000(|| {
            rendered(0x31);
            let mut out = [UNTOUCHED; BYTES];
            let p = out.as_mut_ptr().cast();
            // SAFETY: `out` holds the 16x16 pixels.
            let e = run(failing, || unsafe { glReadPixels(0, 0, SIDE, SIDE, GL_RGBA, GL_UNSIGNED_BYTE, p) });
            let (want, value) = if failing { (GL_OUT_OF_MEMORY, UNTOUCHED) } else { (GL_NO_ERROR, 0x31) };
            assert_eq!(e, want, "failing: {failing}");
            assert!(out.iter().all(|&v| v == value), "failing: {failing}");
        });
    }
}

/// `command` copies the bound read framebuffer (0x31) into the texture it is
/// given (0x52): with the read failing it raises the error and the texture is
/// as it was.
fn copies(command: impl Fn(GLuint)) {
    for failing in [false, true] {
        on_gc7000(|| {
            let to = texture(1, 0x52);
            let before = stored(to);
            rendered(0x31);
            let e = run(failing, || command(to));
            assert_eq!(e, if failing { GL_OUT_OF_MEMORY } else { GL_NO_ERROR }, "failing: {failing}");
            if failing {
                assert!(stored(to) == before, "the destination is untouched");
            } else {
                /* (the storage is padded past the level) */
                let moved = stored(to).iter().filter(|&&v| v == 0x31).count();
                assert_eq!(moved, BYTES, "the control writes it");
            }
        });
    }
}

#[test]
fn a_failed_read_leaves_the_destination_of_gl_blit_framebuffer() {
    copies(|to| {
        let mut fb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, to, 0);
            glBlitFramebuffer(0, 0, SIDE, SIDE, 0, 0, SIDE, SIDE, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        }
    });
}

#[test]
fn a_failed_read_leaves_the_destination_of_gl_copy_tex_sub_image() {
    copies(|to| {
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, to);
            glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, SIDE, SIDE);
        }
    });
}

/// The GPU was asked for the chain and is not done; the CPU then filters
/// level 1 into the levels after it.
#[test]
fn a_failed_read_leaves_the_levels_of_gl_generate_mipmap() {
    for failing in [false, true] {
        on_gc7000(|| {
            let tex = texture(5, 0x52);
            let ones = [0x31u8; BYTES / 4];
            // SAFETY: plain GL calls; the texels outlive the upload.
            unsafe {
                let p = ones.as_ptr().cast();
                glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, SIDE / 2, SIDE / 2, GL_RGBA, GL_UNSIGNED_BYTE, p);
                glGenerateMipmap(GL_TEXTURE_2D);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 1);
            }
            let before = stored(tex);
            // SAFETY: a plain GL call.
            let e = run(failing, || unsafe { glGenerateMipmap(GL_TEXTURE_2D) });
            assert_eq!(e, if failing { GL_OUT_OF_MEMORY } else { GL_NO_ERROR }, "failing: {failing}");
            assert_eq!(stored(tex) == before, failing, "failing: {failing}");
        });
    }
}

/* ---- writes that fail ----------------------------------------------------- */

/// `f` with the storage it makes out of the CPU's reach.
fn without_a_view(f: impl FnOnce()) {
    with_platform(|p| p.no_view = true);
    f();
    with_platform(|p| p.no_view = false);
}

/// `upload` into a new bound texture, whose storage `storage` and `upload`
/// make: fine with a CPU view, GL_OUT_OF_MEMORY without one.
fn uploads(storage: impl Fn(), upload: impl Fn()) {
    let case = |want: GLenum| {
        let mut tex = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
        }
        storage();
        assert_eq!(err(), GL_NO_ERROR, "the storage");
        upload();
        assert_eq!(err(), want);
    };
    on_gc7000(|| {
        case(GL_NO_ERROR);
        without_a_view(|| case(GL_OUT_OF_MEMORY));
    });
}

fn immutable_storage() {
    // SAFETY: a plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, SIDE, SIDE) };
}

#[test]
fn an_upload_without_a_cpu_view_is_out_of_memory() {
    let texels = [0x31u8; BYTES];
    let p: *const c_void = texels.as_ptr().cast();
    // SAFETY (both): `texels` holds the 16x16 image.
    uploads(immutable_storage, || unsafe {
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, SIDE, SIDE, GL_RGBA, GL_UNSIGNED_BYTE, p)
    });
    uploads(
        || {},
        || unsafe {
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, SIDE, SIDE, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        },
    );
}

/// EAC is decoded by the GL core, into tiles.
#[test]
fn a_decoded_upload_without_a_cpu_view_is_out_of_memory() {
    let blocks = [0x5au8; 16 * 8];
    uploads(
        || {},
        // SAFETY: 4x4 blocks of 8 bytes.
        || unsafe {
            let (n, p) = (blocks.len() as GLsizei, blocks.as_ptr().cast());
            glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_R11_EAC, SIDE, SIDE, 0, n, p);
        },
    );
}

#[test]
fn a_copy_into_storage_without_a_cpu_view_is_out_of_memory() {
    uploads(
        || {
            /* the source is readable whatever the destination is */
            let blind = with_platform(|p| core::mem::take(&mut p.no_view));
            let mut to = 0;
            // SAFETY: plain GL calls; one writable integer.
            unsafe { glGetIntegerv(GL_TEXTURE_BINDING_2D, &mut to) };
            framebuffer(texture(1, 0x31));
            // SAFETY: a plain GL call.
            unsafe { glBindTexture(GL_TEXTURE_2D, to as GLuint) };
            with_platform(|p| p.no_view = blind);
            immutable_storage();
        },
        // SAFETY: a plain GL call.
        || unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, SIDE, SIDE) },
    );
}

/* ---- the hooks' own answers ------------------------------------------------ */

#[test]
fn the_hooks_say_whether_the_texels_moved() {
    on_gc7000(|| {
        let l = owned_layout(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, 16, 16, 1, 1).expect("an owned class");
        let mut storage = vec![0u64; (l.bytes as usize).div_ceil(8)];
        let b = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            type_: GLES_TEXTYPE_2D,
            layers: 1,
            mip_levels: 1,
            base_gpu: 0x1000_0000,
            cpu: storage.as_mut_ptr() as *const c_void,
            width: 16,
            height: 16,
            bytes: l.bytes,
            owned: GLES_TEXBIND_OWNED,
            ..GlesTextureBind::ZERO
        };
        let unmapped = GlesTextureBind { cpu: core::ptr::null(), ..b };
        let rect = |x, y, w, h| TexelRect { x, y, w, h, ..Default::default() };
        let inside = rect(3, 5, 7, 6);
        let texels: Vec<u8> = (0..7 * 6 * 4).collect();
        let mut out = vec![UNTOUCHED; texels.len()];
        let write = |b: &GlesTextureBind, r: &TexelRect| {
            // SAFETY: `texels` holds the largest rectangle inside the image.
            unsafe { write_texels(b, r, texels.as_ptr(), 7 * 4) }
        };
        let mut read = |b: &GlesTextureBind, r: &TexelRect| {
            // SAFETY: as above, for `out`.
            let ok = unsafe { read_texels(b, r, out.as_mut_ptr(), 7 * 4) };
            (ok, core::mem::replace(&mut out, vec![UNTOUCHED; texels.len()]))
        };
        let nothing = vec![UNTOUCHED; texels.len()];
        for (what, b, r) in [("no CPU view", &unmapped, inside), ("outside the image", &b, rect(10, 5, 7, 6))] {
            assert!(!write(b, &r), "write, {what}");
            assert_eq!(read(b, &r), (false, nothing.clone()), "read, {what}");
        }
        for empty in [rect(3, 5, 0, 6), rect(3, 5, 7, 0)] {
            assert!(write(&b, &empty), "an empty write");
            assert_eq!(read(&b, &empty), (true, nothing.clone()), "an empty read");
        }
        assert!(write(&b, &inside));
        assert_eq!(read(&b, &inside), (true, texels.clone()));
    });
}
