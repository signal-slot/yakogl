// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the sampler carries GL_TEXTURE_MIN_LOD and
//! GL_TEXTURE_MAX_LOD.
//!
//! `write_sampler` (src/vivante/texture.rs) wrote SAMP_LOD_MINMAX as min 0,
//! max 0xfff whatever the texture or the sampler object held, so every
//! dEQP-GLES3 `texture.mipmap.*.{min,max}_lod` case drew the unclamped level
//! (tools/cts/x2-gles3-families/gc-mipmap-lod-range.txt). It now writes the
//! range in the register's 5.8 fixed point as Mesa's etnaviv does
//! (etnaviv_texture_desc.c:86-123): clamped to [-16, 15 + 255/256], the
//! minimum never below 0, the maximum at least 1/64 of a level when the
//! minifying and magnifying filters differ.
//!
//! The host read-back is black, so the tests draw one mipmapped quad through
//! the GL API on a stand-in OSAL and pin the SAMP_LOD_MINMAX word of the
//! kick's command stream: set on the texture, on a sampler object, GL's
//! defaults, values outside the field, and beside GL_TEXTURE_BASE_LEVEL (the
//! range is relative to the base level, so the word does not move with it).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_lod_range_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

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

/* ---- GL plumbing -------------------------------------------------------- */

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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
        assert_eq!(ok, 1, "the shader compiles");
        s
    }
}

fn program() -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nuniform sampler2D s;\nout vec4 o;\nvoid main() { o = texture(s, vec2(0.5, 0.5)); }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// Where the LOD range is set, and to what.
#[derive(Clone, Copy, Debug)]
enum Lod {
    /// nothing: GL's defaults (-1000, 1000)
    Default,
    /// GL_TEXTURE_MIN_LOD / MAX_LOD on the texture object
    Texture(f32, f32),
    /// on a sampler object bound to unit 0 (the texture holds (0.25, 0.75),
    /// which the sampler object overrides)
    Sampler(f32, f32),
}

/// What one draw wrote: SAMP_LOD_MINMAX of slot 0, and BASELOD's base field
/// of its descriptor.
struct Drawn {
    minmax: u32,
    base: u32,
}

/// An 8x8 RGBA8 texture with its four levels on unit 0, the filters
/// `min_filter` / `mag_filter`, GL_TEXTURE_BASE_LEVEL `base_level`, the LOD
/// range as `lod` says, and one quad drawn.
fn draw_once(min_filter: GLenum, mag_filter: GLenum, base_level: GLint, lod: Lod) -> Drawn {
    let mut out = None;
    on_gc7000(|| {
        let p = program();
        let kicks0 = with_platform(|p| p.kicks.len());
        // SAFETY: plain GL calls; the images and QUAD are alive across them.
        unsafe {
            let mut t: GLuint = 0;
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            for level in 0..4 {
                let side = 8 >> level;
                let image = vec![0x40u8 * level as u8 + 0x10; (side * side * 4) as usize];
                glTexImage2D(
                    GL_TEXTURE_2D,
                    level,
                    GL_RGBA8 as GLint,
                    side,
                    side,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    image.as_ptr().cast(),
                );
            }
            no_error("upload");
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min_filter as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, mag_filter as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, base_level);
            match lod {
                Lod::Default => {}
                Lod::Texture(min, max) => {
                    glTexParameterf(GL_TEXTURE_2D, GL_TEXTURE_MIN_LOD, min);
                    glTexParameterf(GL_TEXTURE_2D, GL_TEXTURE_MAX_LOD, max);
                }
                Lod::Sampler(min, max) => {
                    glTexParameterf(GL_TEXTURE_2D, GL_TEXTURE_MIN_LOD, 0.25);
                    glTexParameterf(GL_TEXTURE_2D, GL_TEXTURE_MAX_LOD, 0.75);
                    let mut s: GLuint = 0;
                    glGenSamplers(1, &mut s);
                    glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, min_filter as GLint);
                    glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, mag_filter as GLint);
                    glSamplerParameterf(s, GL_TEXTURE_MIN_LOD, min);
                    glSamplerParameterf(s, GL_TEXTURE_MAX_LOD, max);
                    glBindSampler(0, s);
                }
            }
            no_error("sampler state");
            glViewport(0, 0, 64, 64);
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            no_error("draw");
            glFinish();
            /* the unit's sampler binding outlives the context (the next
             * context of the same index finds it), so unbind it here */
            glBindSampler(0, 0);
        }
        let stream = with_platform(|p| (p.kicks.len() > kicks0).then(|| p.kicks.last().cloned().unwrap()));
        let stream = writes(&stream.expect("the draw produced a kick"));
        let last = |reg: u32| stream.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v);
        let minmax = last(nte_descriptor_samp_lod_minmax(0)).expect("the kick writes slot 0's SAMP_LOD_MINMAX");
        let addr = last(nte_descriptor_addr(0)).expect("the kick writes slot 0's descriptor address");
        let desc = words_at(u64::from(addr), GC_TEXDESC_BYTES / 4);
        let base = desc[GC_TEXDESC_BASELOD as usize / 4] & 0xf;
        out = Some(Drawn { minmax, base });
    });
    out.expect("the case ran")
}

/// The word Mesa's etnaviv writes for (min, max) in 1/256 of a level.
fn word(min: u32, max: u32) -> u32 {
    samp_lod_max(max) | samp_lod_min(min)
}

const MIPMAP: GLenum = GL_LINEAR_MIPMAP_NEAREST;

#[test]
fn the_texture_s_min_and_max_lod_reach_the_sampler() {
    for (min, max, want) in
        [(1.0, 2.5, word(0x100, 0x280)), (0.5, 3.0, word(0x80, 0x300)), (2.0, 2.0, word(0x200, 0x200))]
    {
        let d = draw_once(MIPMAP, GL_LINEAR, 0, Lod::Texture(min, max));
        assert_eq!(d.minmax, want, "MIN_LOD {min}, MAX_LOD {max} on the texture: 0x{:08x}", d.minmax);
    }
}

#[test]
fn a_sampler_object_s_range_overrides_the_texture_s() {
    let d = draw_once(MIPMAP, GL_LINEAR, 0, Lod::Sampler(1.5, 1.75));
    assert_eq!(d.minmax, word(0x180, 0x1c0), "the sampler object's range, not the texture's (0.25, 0.75)");
}

#[test]
fn gl_s_defaults_write_the_word_es2_always_wrote() {
    /* -1000 and 1000: min 0 (Mesa never writes a negative minimum), max
     * saturated to the field's 0xfff */
    let d = draw_once(MIPMAP, GL_LINEAR, 0, Lod::Default);
    assert_eq!(d.minmax, word(0, GC_SAMP_LOD_FP58_MAX));
}

#[test]
fn values_outside_the_field_saturate() {
    let d = draw_once(MIPMAP, GL_LINEAR, 0, Lod::Texture(-3.0, 20.0));
    assert_eq!(d.minmax, word(0, GC_SAMP_LOD_FP58_MAX), "a negative minimum is 0, 20 levels is 15 + 255/256");
    let d = draw_once(MIPMAP, GL_LINEAR, 0, Lod::Texture(40.0, 100.0));
    assert_eq!(d.minmax, word(GC_SAMP_LOD_FP58_MAX, GC_SAMP_LOD_FP58_MAX));
}

#[test]
fn a_zero_maximum_keeps_one_64th_when_min_and_mag_filters_differ() {
    /* Mesa's max_lod_min (etnaviv_texture_desc.c:119): 4 when the minifying
     * and magnifying filters differ, 0 when they agree */
    let d = draw_once(GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR, 0, Lod::Texture(0.0, 0.0));
    assert_eq!(d.minmax, word(0, 4), "NEAREST min, LINEAR mag");
    let d = draw_once(GL_LINEAR_MIPMAP_NEAREST, GL_LINEAR, 0, Lod::Texture(0.0, 0.0));
    assert_eq!(d.minmax, word(0, 0), "LINEAR min, LINEAR mag");
    /* a negative maximum is its 16-bit two's complement, as Mesa's unsigned
     * MAX2 leaves it: -2 levels */
    let d = draw_once(GL_LINEAR_MIPMAP_NEAREST, GL_LINEAR, 0, Lod::Texture(-1000.0, -2.0));
    assert_eq!(d.minmax, word(0, 0xfe00));
}

#[test]
fn the_range_is_relative_to_the_base_level() {
    /* GL's lambda is clamped to [MIN_LOD, MAX_LOD] before the base level is
     * added (ES 3.0.6 3.8.10.1): BASELOD carries the base level, the sampler
     * word stays the same */
    let at0 = draw_once(MIPMAP, GL_LINEAR, 0, Lod::Texture(1.0, 2.0));
    let at1 = draw_once(MIPMAP, GL_LINEAR, 1, Lod::Texture(1.0, 2.0));
    assert_eq!((at0.base, at1.base), (0, 1), "BASELOD's base field");
    assert_eq!(at0.minmax, word(0x100, 0x200));
    assert_eq!(at1.minmax, at0.minmax, "the base level does not move the range");
}
