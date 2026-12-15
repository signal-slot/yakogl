// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): the sampler carries
//! GL_TEXTURE_MIN_LOD / GL_TEXTURE_MAX_LOD (family gc-mipmap-lod-range,
//! tools/cts/x2-gles3-families/gc-mipmap-lod-range.txt; issue #24).
//!
//! `write_sampler` wrote SAMP_LOD_MINMAX as min 0, max 0xfff whatever the
//! texture or sampler object held, so dEQP-GLES3
//! texture.mipmap.{2d,3d,cube}.{min_lod,max_lod} drew the unclamped level.
//! It now writes Mesa's word (etnaviv_texture_desc.c:86-91, :117-123): the
//! minimum raised to 0, each value clamped to [-16, 15 + 255/256] and
//! packed as signed 8.8 truncated into its 16-bit half, the maximum raised
//! to 4/256 when the min and mag filters differ
//! (docs/notes/gc-texture-lod.md section 4).
//!
//! Each case draws one quad through the GL API on the stand-in OSAL and
//! reads slot 0's SAMP_LOD_MINMAX from the submitted stream: GL's default
//! range, integer and fractional ranges on a texture, the clamps, the
//! mixed-filter floor, a sampler object over the texture's range, a 3D
//! texture and a cube map.
//!
//! HOST-ONLY: the command stream on the host back end, never pictures and
//! not a board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_sampler_lod_range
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

/* ---- the stand-in OSAL: host memory, and the streams the back end submits ---- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// Slot 0's SAMP_LOD_MINMAX at each draw of each kick.
    lods: Vec<u32>,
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

impl Platform {
    /// `n` bytes at GPU address `gpu`, if one live allocation holds them all.
    fn bytes(&self, gpu: u64, n: usize) -> Option<Vec<u8>> {
        let (base, a) = self.allocs.range(..=gpu).next_back()?;
        let off = (gpu - base) as usize;
        if off + n > a.size {
            return None;
        }
        // SAFETY: inside the allocation (checked just above).
        Some(unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec())
    }
}

fn dwords(b: &[u8]) -> Vec<u32> {
    b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
}

/// Slot 0's SAMP_LOD_MINMAX as it stands at each DRAW_INSTANCED of one
/// stream.
fn lods_of(words: &[u32]) -> Vec<u32> {
    let mut lod = None;
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if base + 4 * k as u32 == nte_descriptor_samp_lod_minmax(0) {
                        lod = words.get(i + 1 + k).copied();
                    }
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                if let Some(l) = lod {
                    out.push(l);
                }
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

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
        let Some(b) = p.bytes(k.stream_gpu, k.stream_bytes as usize) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        p.lods.extend(lods_of(&dwords(&b)));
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

/* ---- a fresh context, back end and OSAL per case ---- */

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
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed: addresses keep counting up (gc_npot_repeat.rs) */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        p.lods.clear();
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing ---- */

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
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// A program sampling unit 0 through `sampler` at `coord`.
fn program(sampler: &str, coord: &str) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nout vec2 uv;\nvoid main() { uv = p.xy * 0.5 + 0.5; gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision mediump float;\nuniform {sampler} s;\nin vec2 uv;\nout vec4 o;\n\
         void main() {{ o = texture(s, {coord}); }}\n"
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One quad with program `p` sampling unit 0: slot 0's SAMP_LOD_MINMAX.
fn draw(p: GLuint) -> u32 {
    let n0 = with_platform(|p| p.lods.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    with_platform(|p| {
        assert_eq!(p.lods.len(), n0 + 1, "one textured draw");
        *p.lods.last().unwrap()
    })
}

/// The 16x16 (16^3) RGBA8 texture's side.
const SIZE: u32 = 16;
/// Its full chain: 16, 8, 4, 2, 1.
const LEVELS: u32 = 5;

const CUBE_FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
];

/// A complete `target` texture on unit 0 with every level of the 16 chain,
/// filtered `min` / `mag`.
fn texture(target: GLenum, min: GLenum, mag: GLenum) -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: plain GL calls; `texels` holds the largest level.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
        for l in 0..LEVELS {
            let s = SIZE >> l;
            let n = s as GLsizei;
            let depth = if target == GL_TEXTURE_3D { s } else { 1 };
            let texels = vec![(l as u8 + 1) * 40; (s * s * depth * 4) as usize];
            let px = texels.as_ptr().cast();
            let (lv, fmt) = (l as GLint, GL_RGBA as GLint);
            match target {
                GL_TEXTURE_3D => glTexImage3D(target, lv, fmt, n, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, px),
                GL_TEXTURE_CUBE_MAP => {
                    for f in CUBE_FACES {
                        glTexImage2D(f, lv, fmt, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
                    }
                }
                _ => glTexImage2D(target, lv, fmt, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, px),
            }
        }
        no_error("glTexImage");
        param(target, GL_TEXTURE_MIN_FILTER, min as GLint);
        param(target, GL_TEXTURE_MAG_FILTER, mag as GLint);
    }
    t
}

fn param(target: GLenum, pname: GLenum, v: GLint) {
    // SAFETY: a plain GL call on the bound texture.
    unsafe { glTexParameteri(target, pname, v) };
    no_error("glTexParameteri");
}

/// GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD of the texture bound to `target`.
fn tex_lod(target: GLenum, min: f32, max: f32) {
    // SAFETY: plain GL calls on the bound texture.
    unsafe {
        glTexParameterf(target, GL_TEXTURE_MIN_LOD, min);
        glTexParameterf(target, GL_TEXTURE_MAX_LOD, max);
    }
    no_error("glTexParameterf LOD");
}

/// The SAMP_LOD_MINMAX word of a range in 1/256 of a level.
fn word(min: u32, max: u32) -> u32 {
    samp_lod_min(min) | samp_lod_max(max)
}

fn check(got: u32, want: u32, what: &str) {
    assert_eq!(got, want, "{what}: SAMP_LOD_MINMAX 0x{got:08x}, want 0x{want:08x}");
}

/* ---- the tests ---- */

/// GL's default range (0, 1000): min 0, max saturated to the field's 0xfff,
/// the word this wrote for every binding before; setting it explicitly gives
/// the same word.
#[test]
fn the_default_range_is_zero_to_the_field_max() {
    on_gc7000(|| {
        texture(GL_TEXTURE_2D, GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST);
        let p = program("sampler2D", "uv");
        check(draw(p), word(0, GC_SAMP_LOD_FP58_MAX), "default");
        tex_lod(GL_TEXTURE_2D, -1000.0, 1000.0);
        check(draw(p), word(0, GC_SAMP_LOD_FP58_MAX), "explicit -1000..1000");
    });
}

/// Integer and fractional ranges on a texture, as dEQP's min_lod / max_lod
/// cells set them; a fraction under 1/256 truncates.
#[test]
fn the_texture_range_reaches_the_sampler() {
    on_gc7000(|| {
        texture(GL_TEXTURE_2D, GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR);
        let p = program("sampler2D", "uv");
        for (min, max, want) in [
            (1.0, 2.0, word(0x100, 0x200)),
            (0.5, 2.25, word(0x80, 0x240)),
            (-0.5, 3.0, word(0, 0x300)),
            (2.0, 2.0, word(0x200, 0x200)),
            (1.0 / 3.0, 4.0 + 1.0 / 3.0, word(0x55, 0x455)),
            (3.0, 1.0, word(0x300, 0x100)),
        ] {
            tex_lod(GL_TEXTURE_2D, min, max);
            check(draw(p), want, &format!("texture {min}..{max}"));
        }
    });
}

/// The clamps: a maximum past 15 + 255/256 is 0xfff, a minimum below 0 is
/// 0, a negative maximum is Mesa's signed 8.8 (-1 is 0xff00, -16 and below
/// 0xf000).
#[test]
fn the_range_is_clamped_to_the_field() {
    on_gc7000(|| {
        texture(GL_TEXTURE_2D, GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST);
        let p = program("sampler2D", "uv");
        for (min, max, want) in [
            (16.0, 100.0, word(0xfff, 0xfff)),
            (-20.0, 15.5, word(0, 0xf80)),
            (0.0, -1.0, word(0, 0xff00)),
            (0.0, -40.0, word(0, 0xf000)),
            (0.0, 0.0, word(0, 0)),
        ] {
            tex_lod(GL_TEXTURE_2D, min, max);
            check(draw(p), want, &format!("texture {min}..{max}"));
        }
    });
}

/// Mesa raises the maximum to 4/256 when the min and mag filters differ.
#[test]
fn mixed_filters_raise_a_zero_max_to_four() {
    on_gc7000(|| {
        texture(GL_TEXTURE_2D, GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST);
        let p = program("sampler2D", "uv");
        tex_lod(GL_TEXTURE_2D, 0.0, 0.0);
        check(draw(p), word(0, 4), "LINEAR min, NEAREST mag, max 0");
        tex_lod(GL_TEXTURE_2D, 0.0, 1.0);
        check(draw(p), word(0, 0x100), "LINEAR min, NEAREST mag, max 1");
        param(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        tex_lod(GL_TEXTURE_2D, 0.0, 0.0);
        check(draw(p), word(0, 0), "LINEAR min, LINEAR mag, max 0");
    });
}

/// A sampler object's range replaces the texture's while it is bound, and
/// the texture's comes back when it is unbound.
#[test]
fn a_sampler_object_range_replaces_the_texture_range() {
    on_gc7000(|| {
        texture(GL_TEXTURE_2D, GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST);
        tex_lod(GL_TEXTURE_2D, 1.0, 2.0);
        let p = program("sampler2D", "uv");
        check(draw(p), word(0x100, 0x200), "texture 1..2");
        let mut s: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenSamplers(1, &mut s);
            glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
            glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glBindSampler(0, s);
        }
        no_error("glBindSampler");
        check(draw(p), word(0, GC_SAMP_LOD_FP58_MAX), "sampler default");
        // SAFETY: plain GL calls.
        unsafe {
            glSamplerParameterf(s, GL_TEXTURE_MIN_LOD, 0.75);
            glSamplerParameterf(s, GL_TEXTURE_MAX_LOD, 3.5);
        }
        no_error("glSamplerParameterf");
        check(draw(p), word(0xc0, 0x380), "sampler 0.75..3.5");
        // SAFETY: a plain GL call.
        unsafe { glBindSampler(0, 0) };
        check(draw(p), word(0x100, 0x200), "texture 1..2 again");
    });
}

/// A 3D texture and a cube map: dEQP's 3d and cube groups.
#[test]
fn three_d_and_cube_textures_carry_their_range() {
    on_gc7000(|| {
        texture(GL_TEXTURE_3D, GL_NEAREST_MIPMAP_LINEAR, GL_NEAREST);
        tex_lod(GL_TEXTURE_3D, 1.5, 3.25);
        let p = program("mediump sampler3D", "vec3(uv, 0.5)");
        check(draw(p), word(0x180, 0x340), "3D 1.5..3.25");
        texture(GL_TEXTURE_CUBE_MAP, GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR);
        tex_lod(GL_TEXTURE_CUBE_MAP, 0.25, 1.75);
        let p = program("samplerCube", "vec3(uv * 2.0 - 1.0, 1.0)");
        check(draw(p), word(0x40, 0x1c0), "cube 0.25..1.75");
    });
}
