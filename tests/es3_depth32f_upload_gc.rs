// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): a GL_FLOAT depth upload into a DEPTH_COMPONENT32F or
//! DEPTH32F_STENCIL8 texture stores the depth clamped to [0, 1] (ES 3.0.6
//! 3.8.3, "For depth component groups, the depth value is clamped to
//! [0, 1]"; issue #24).
//!
//! Depths from -1.5 to 2.0 go in through glTexImage2D, glTexSubImage2D,
//! glTexStorage2D with glTexSubImage2D, and the 2D-array forms of the three,
//! and every stored texel is read back:
//!
//! - on a table the back end does not own storage for (the GC7000's table
//!   under a stand-in name: `hook_owned_layout` answers for the GC7000's
//!   own table alone), from the GL core's linear R32F chain, bit for bit.
//!   This is the case that fails without the GL core's clamp, and it is
//!   every other back end's storage;
//! - on the GC7000's table, through `read_texels`. The owned D24S8 storage
//!   clamps by itself, so this half holds with or without the GL core's
//!   clamp.
//!
//! The host OSAL runs no GPU.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_depth32f_upload_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, GlesTextureBind, TexelAspect, TexelRect, GLES_TEXBIND_OWNED_DEPTH, GLES_TEXFMT_R32F, GLES_TEXTYPE_2D,
    GLES_TEXTYPE_2D_ARRAY,
};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::names;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_depth_gl.rs) --------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: usize,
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
        p.allocs.insert(gpu, Alloc { mem });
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
        p.kicks += 1;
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
/// 64x64 context. With `owned_on` the table is the GC7000's, which owns a
/// depth texture's storage; without it the table is a copy of it under a
/// stand-in name, for which the back end owns nothing, so the GL core keeps
/// its linear R32F chain.
fn on_gc7000<R>(owned_on: bool, case: impl FnOnce() -> R) -> R {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics or
    // leaked, and a table is plain data (no Drop).
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        if !owned_on {
            /* before any texture has storage */
            let mut t: yakogl::backend::YakoglBackend = core::ptr::read(yakogl::backend::g_backend);
            t.name = c"GC7000 rig, linear storage".as_ptr();
            yakogl::backend::g_backend = Box::leak(Box::new(t));
        }
        let c = context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_tiled_storage_upload.rs */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    match r {
        Err(e) => std::panic::resume_unwind(e),
        Ok(v) => {
            assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
            v
        }
    }
}

/* ---- the cases ---------------------------------------------------------- */

const SIDE: usize = 4;
const LAYERS: usize = 3;
const TEXELS: usize = SIDE * SIDE;

/// The depth uploaded at texel `i` of layer `k`: -1.5 to 2.0 over one image,
/// rotated from layer to layer.
fn uploaded(k: usize, i: usize) -> f32 {
    -1.5 + 3.5 * ((i + 5 * k) % TEXELS) as f32 / (TEXELS - 1) as f32
}

/// How the texels get in.
#[derive(Clone, Copy, Debug)]
enum Path {
    /// glTexImage2D/3D with the depths
    Image,
    /// glTexImage2D/3D without data, then glTexSubImage2D/3D
    SubImage,
    /// glTexStorage2D/3D, then glTexSubImage2D/3D
    Storage,
}

/// Make the texture (a 2D one, or a 2D array of [`LAYERS`]) and upload into it.
fn make(internal: GLenum, array: bool, path: Path) -> GLuint {
    let stencil = internal == GL_DEPTH32F_STENCIL8;
    let (format, type_) =
        if stencil { (GL_DEPTH_STENCIL, GL_FLOAT_32_UNSIGNED_INT_24_8_REV) } else { (GL_DEPTH_COMPONENT, GL_FLOAT) };
    let layers = if array { LAYERS } else { 1 };
    let mut data: Vec<u32> = Vec::new();
    for k in 0..layers {
        for i in 0..TEXELS {
            data.push(uploaded(k, i).to_bits());
            if stencil {
                data.push(0x5a);
            }
        }
    }
    let px: *const c_void = data.as_ptr().cast();
    let (s, d, i) = (SIDE as GLsizei, LAYERS as GLsizei, internal as GLint);
    let target = if array { GL_TEXTURE_2D_ARRAY } else { GL_TEXTURE_2D };
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; `data` holds `layers` images of (format, type).
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
        match (path, array) {
            (Path::Image, false) => glTexImage2D(target, 0, i, s, s, 0, format, type_, px),
            (Path::Image, true) => glTexImage3D(target, 0, i, s, s, d, 0, format, type_, px),
            (Path::SubImage, false) => {
                glTexImage2D(target, 0, i, s, s, 0, format, type_, core::ptr::null());
                glTexSubImage2D(target, 0, 0, 0, s, s, format, type_, px);
            }
            (Path::SubImage, true) => {
                glTexImage3D(target, 0, i, s, s, d, 0, format, type_, core::ptr::null());
                glTexSubImage3D(target, 0, 0, 0, 0, s, s, d, format, type_, px);
            }
            (Path::Storage, false) => {
                glTexStorage2D(target, 1, internal, s, s);
                glTexSubImage2D(target, 0, 0, 0, s, s, format, type_, px);
            }
            (Path::Storage, true) => {
                glTexStorage3D(target, 1, internal, s, s, d);
                glTexSubImage3D(target, 0, 0, 0, 0, s, s, d, format, type_, px);
            }
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "0x{internal:x} array {array} {path:?}");
    }
    name
}

/// Layer `k` of level 0 of texture `name` as stored: its R32F texels (the
/// GL core's linear chain) or what `read_texels` gives of the owned D24S8
/// storage.
fn stored(name: GLuint, array: bool, k: usize, owned_on: bool) -> Vec<f32> {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Texture, name).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    let mut got = vec![0u8; TEXELS * 4];
    if owned_on {
        let b = GlesTextureBind {
            format: GLES_TEXFMT_R32F,
            type_: if array { GLES_TEXTYPE_2D_ARRAY } else { GLES_TEXTYPE_2D },
            layers: if array { LAYERS as u16 } else { 1 },
            base_gpu: t.mem.gpu,
            cpu: t.mem.cpu as *const c_void,
            width: SIDE as u32,
            height: SIDE as u32,
            bytes: t.mem.size as u32,
            mip_levels: 1,
            owned: GLES_TEXBIND_OWNED_DEPTH,
            ..GlesTextureBind::ZERO
        };
        let r = TexelRect {
            level: 0,
            layer: k as u32,
            x: 0,
            y: 0,
            w: SIDE as u32,
            h: SIDE as u32,
            aspect: TexelAspect::Depth,
        };
        // SAFETY: `got` holds SIDE rows of SIDE 4-byte depths; `b` names live storage.
        unsafe { read_texels(&b, &r, got.as_mut_ptr(), (SIDE * 4) as u32) };
    } else {
        let pitch = t.level_pitch_at(0) as usize * 4;
        for (y, row) in got.as_chunks_mut::<{ SIDE * 4 }>().0.iter_mut().enumerate() {
            let off = t.level_off[0] as usize + (k * SIDE + y) * pitch;
            assert!(off + row.len() <= t.mem.size, "the row lies in the storage");
            // SAFETY: inside the texture's live mapping (checked just above).
            unsafe {
                core::ptr::copy_nonoverlapping((t.mem.cpu as *const u8).add(off), row.as_mut_ptr(), row.len());
            }
        }
    }
    got.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

fn every_upload_path(owned_on: bool) {
    on_gc7000(owned_on, || {
        for internal in [GL_DEPTH_COMPONENT32F, GL_DEPTH32F_STENCIL8] {
            for array in [false, true] {
                for path in [Path::Image, Path::SubImage, Path::Storage] {
                    let name = make(internal, array, path);
                    for k in 0..if array { LAYERS } else { 1 } {
                        let want: Vec<u32> = (0..TEXELS)
                            .map(|i| {
                                let z = uploaded(k, i).clamp(0.0, 1.0);
                                /* the owned storage holds 24 bits */
                                if owned_on { owned::z32_of(owned::z24_of(z)) } else { z }.to_bits()
                            })
                            .collect();
                        let got: Vec<u32> = stored(name, array, k, owned_on).iter().map(|z| z.to_bits()).collect();
                        assert_eq!(got, want, "0x{internal:x} array {array} {path:?}, layer {k}");
                    }
                }
            }
        }
    });
}

#[test]
fn a_float_depth_upload_is_stored_clamped() {
    every_upload_path(false);
}

#[test]
fn a_float_depth_upload_into_owned_storage_is_stored_clamped() {
    every_upload_path(true);
}
