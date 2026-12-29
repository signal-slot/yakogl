// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP), HOST-ONLY: the image uploads of dEQP-GLES3
//! functional.texture.units (es3fTextureUnitTests.cpp:1026/1054/1083/1111,
//! 'Set 2d/3d/2d array/cube image data').
//!
//! 33 rows of that group answered GL_INVALID_OPERATION on GPU=vivante in the
//! host table taken at 26d1c4a2 (docs/es3/host-gles3-notpass.tsv): the
//! RGBA32UI / RGBA32I classes were not in `GC_SAMPLED_TEXFMTS`, and the GL
//! core refuses a store the back end cannot sample. The classes entered the
//! mask with 8f019dae; this test pins the result: on the Vivante back end
//! every class the group uploads is in the sampled mask, and a
//! glTexImage2D / 3D / 2D array / cube-face upload of each, at full size and
//! as a partial glTexSubImage, leaves no GL error.
//!
//! No GPU runs (the stand-in OSAL of tests/es3_wide128_subimage_gc.rs).
//! Not in a `report-es2` build.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_tex_units_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![allow(dead_code, unused_imports)]
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;
use yakogl::vivante::texture::wide128_sampled;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs) ---------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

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
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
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

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    let b = read_gpu(gpu, n * 4);
    let (words, _) = b.as_chunks::<4>();
    words.iter().map(|c| u32::from_le_bytes(*c)).collect()
}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
}

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        yakogl::vivante::owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::owned::set_enabled(false);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- the uploads -------------------------------------------------------- */

/// (name, class, internal format, format, type, bytes per texel)
const FORMATS: [(&str, u8, u32, GLenum, GLenum, usize); 8] = [
    ("RGBA8", GLES_TEXFMT_RGBA8, GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
    ("RGBA32F", GLES_TEXFMT_RGBA32F, GL_RGBA32F, GL_RGBA, GL_FLOAT, 16),
    ("RGBA32UI", GLES_TEXFMT_RGBA32UI, GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, 16),
    ("RGBA32I", GLES_TEXFMT_RGBA32I, GL_RGBA32I, GL_RGBA_INTEGER, GL_INT, 16),
    ("RGBA16UI", GLES_TEXFMT_RGBA16UI, GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT, 8),
    ("RGBA16I", GLES_TEXFMT_RGBA16I, GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT, 8),
    ("RGBA8UI", GLES_TEXFMT_RGBA8UI, GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, 4),
    ("RGBA8I", GLES_TEXFMT_RGBA8I, GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, 4),
];

const SIZE: u32 = 8;
const DEPTH: u32 = 3;

fn error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: GL error 0x{e:x}");
}

/// Upload and patch every texture shape with one format; no GL error allowed.
fn uploads(name: &str, ifmt: u32, fmt: GLenum, ty: GLenum, bpt: usize) {
    let img = vec![0x5au8; (SIZE * SIZE * DEPTH) as usize * bpt];
    let sub = vec![0xa5u8; (4 * 4 * 2) as usize * bpt];
    let p = img.as_ptr().cast();
    let sp = sub.as_ptr().cast();
    let (w, h, d) = (SIZE as GLsizei, SIZE as GLsizei, DEPTH as GLsizei);
    // SAFETY: plain GL calls; each source holds at least the texels named.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let mut t: GLuint = 0;

        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, w, h, 0, fmt, ty, p);
        error(&format!("{name} glTexImage2D"));
        glTexSubImage2D(GL_TEXTURE_2D, 0, 2, 2, 4, 4, fmt, ty, sp);
        error(&format!("{name} glTexSubImage2D"));

        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_CUBE_MAP, t);
        for face in 0..6 {
            glTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, 0, ifmt as GLint, w, h, 0, fmt, ty, p);
            error(&format!("{name} cube face {face}"));
        }
        glTexSubImage2D(GL_TEXTURE_CUBE_MAP_NEGATIVE_Z, 0, 2, 2, 4, 4, fmt, ty, sp);
        error(&format!("{name} cube glTexSubImage2D"));

        for (what, target) in [("3d", GL_TEXTURE_3D), ("2d array", GL_TEXTURE_2D_ARRAY)] {
            glGenTextures(1, &mut t);
            glBindTexture(target, t);
            glTexImage3D(target, 0, ifmt as GLint, w, h, d, 0, fmt, ty, p);
            error(&format!("{name} {what} glTexImage3D"));
            glTexSubImage3D(target, 0, 2, 2, 1, 4, 4, 2, fmt, ty, sp);
            error(&format!("{name} {what} glTexSubImage3D"));
        }
    }
}

#[test]
fn every_class_the_units_group_uploads_is_sampled_on_the_gc7000() {
    for (name, class, ..) in FORMATS {
        let bit = gles_texfmt_bit(class) as u64;
        assert!(
            yakogl::backend::GC_SAMPLED_TEXFMTS & bit != 0,
            "{name} is in GC_SAMPLED_TEXFMTS (without it the GL core refuses the upload)"
        );
    }
}

#[test]
fn the_image_data_of_the_units_group_leaves_no_gl_error() {
    on_gc7000(|| {
        for (name, class, ifmt, fmt, ty, bpt) in FORMATS {
            let bit = gles_texfmt_bit(class) as u64;
            assert!((sampled_texfmts() as u64) & bit != 0, "{name} is sampled on this back end");
            uploads(name, ifmt, fmt, ty, bpt);
        }
    });
}
