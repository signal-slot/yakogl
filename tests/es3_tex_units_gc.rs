// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3 `texture.units.*` uploads on the GC7000UL host back end.
//!
//! The 33 `texture.units` rows of docs/es3/host-gles3-notpass.tsv (taken at
//! 26d1c4a2) answered GL_INVALID_OPERATION at "Set 2d/3d/2d array/cube image
//! data" (es3fTextureUnitTests.cpp:1026/1054/1083/1111): RGBA32UI / RGBA32I
//! were not in `GC_SAMPLED_TEXFMTS`; 8f019dae put the three 128-bit classes
//! there. This test uploads, through the GL API on several texture units,
//! every format the units test picks (8-bit normalized, integer and float
//! RGBA, including the 128-bit RGBA32UI / RGBA32I / RGBA32F) into 2D, 3D,
//! 2D-array and cube textures and asserts GL_NO_ERROR for each upload.
//!
//! HOST-ONLY: API verdicts on the host back end, never pictures and not a
//! board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_tex_units_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::{glActiveTexture, glBindTexture, glGenTextures, glTexImage2D, glTexImage3D};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::yakogl_backend_vivante;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every kick accepted ------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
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
        with_platform(|p| p.allocs.remove(&m.gpu));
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
        if k.magic != GC_KICK_MAGIC || !p.allocs.contains_key(&k.stream_gpu) {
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context; the lock serialises the tests.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_mrt4_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- the uploads ----------------------------------------------------------- */

/// (name, internalformat, format, type, bytes a texel): the formats of
/// es3fTextureUnitTests' random textures and the integer / float ones the
/// 33 rows were about.
const FORMATS: &[(&str, GLenum, GLenum, GLenum, usize)] = &[
    ("RGBA8", GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
    ("RGB8", GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE, 3),
    ("RG8", GL_RG8, GL_RG, GL_UNSIGNED_BYTE, 2),
    ("R8", GL_R8, GL_RED, GL_UNSIGNED_BYTE, 1),
    ("RGBA8UI", GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, 4),
    ("RGBA8I", GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, 4),
    ("RGBA16UI", GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT, 8),
    ("RGBA16I", GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT, 8),
    ("RGBA32UI", GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, 16),
    ("RGBA32I", GL_RGBA32I, GL_RGBA_INTEGER, GL_INT, 16),
    ("RGBA16F", GL_RGBA16F, GL_RGBA, GL_FLOAT, 16),
    ("RGBA32F", GL_RGBA32F, GL_RGBA, GL_FLOAT, 16),
];

const CUBE_FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
];

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// Upload every format into a 2D, 3D, 2D-array and cube texture, each on its
/// own unit starting at `first_unit`, and assert no GL error.
fn upload_all(first_unit: u32) {
    const N: i32 = 8;
    let data = vec![0u8; (N * N * 4) as usize * 16];
    while err() != GL_NO_ERROR {}
    for (name, ifmt, fmt, ty, _bpp) in FORMATS {
        let (ifmt, fmt, ty) = (*ifmt as GLint, *fmt, *ty);
        for (k, target) in
            [GL_TEXTURE_2D, GL_TEXTURE_3D, GL_TEXTURE_2D_ARRAY, GL_TEXTURE_CUBE_MAP].into_iter().enumerate()
        {
            let mut tex = 0;
            // SAFETY: room for one name; `data` holds more than N*N*4 texels of 16 bytes.
            unsafe {
                glActiveTexture(GL_TEXTURE0 + first_unit + k as u32);
                glGenTextures(1, &mut tex);
                glBindTexture(target, tex);
                let p = data.as_ptr() as *const c_void;
                match target {
                    GL_TEXTURE_2D => glTexImage2D(target, 0, ifmt, N, N, 0, fmt, ty, p),
                    GL_TEXTURE_CUBE_MAP => {
                        for face in CUBE_FACES {
                            glTexImage2D(face, 0, ifmt, N, N, 0, fmt, ty, p);
                        }
                    }
                    _ => glTexImage3D(target, 0, ifmt, N, N, 4, 0, fmt, ty, p),
                }
            }
            assert_eq!(err(), GL_NO_ERROR, "{name}: upload to target {target:#x} on unit {}", first_unit + k as u32);
        }
    }
}

#[test]
fn units_uploads_answer_no_error() {
    on_gc7000(|| upload_all(0));
}

#[test]
fn units_uploads_answer_no_error_on_the_upper_units() {
    on_gc7000(|| upload_all(4));
}
