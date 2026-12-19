// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): the texture
//! descriptor's base-level words are Mesa etnaviv's for base levels 0, 1 and
//! 3 of a 2D, a cube and a 3D texture (family gc-mipmap-base-level,
//! tools/cts/x2-gles3-families/gc-mipmap-base-level.txt; issue #24).
//!
//! Mesa 26.2.1's `etna_texture_desc_fill` (etnaviv_texture_desc.c:155-205)
//! writes, for a view whose first level is `base`:
//! - BASELOD = BASELOD(base) | MAXLOD(min(last_level, res last_level));
//! - SIZE and LOG_SIZE_EXT = the base level's width and height;
//! - VOLUME and 3D_CONFIG's depth = the base level's depth (a 3D texture's
//!   depth halves with the level, every other target's is 1);
//! - LINEAR_STRIDE, SLICE and the level addresses = level 0's, whatever the
//!   base level.
//!
//! Each case specifies a full mutable chain through the GL API, draws one
//! quad per base level on the stand-in OSAL and compares slot 0's
//! descriptor with those words. The level addresses are compared for 2D and
//! cube only: a 3D texture's level 2 and up are fix-gc-3d-lod-addr's.
//! `tests/gc_tex_base_level.rs` holds GL_TEXTURE_MAX_LEVEL and the
//! immutable clamp.
//!
//! HOST-ONLY: the command stream on the host back end, never pictures and
//! not a board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_base_level_gc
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
    /// Slot 0's descriptor at each draw of each kick, copied at submit time.
    descs: Vec<Vec<u32>>,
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

/// Slot 0's descriptor at each DRAW_INSTANCED of one stream, read now,
/// before the frame arena that holds it is reused.
fn descs_of(p: &Platform, words: &[u32]) -> Vec<Vec<u32>> {
    let mut addr = None;
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if base + 4 * k as u32 == nte_descriptor_addr(0) {
                        addr = words.get(i + 1 + k).copied();
                    }
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                if let Some(b) = addr.and_then(|a| p.bytes(u64::from(a), GC_TEXDESC_BYTES)) {
                    out.push(dwords(&b));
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
        let d = descs_of(p, &dwords(&b));
        p.descs.extend(d);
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
        p.descs.clear();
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
        "#version 300 es\nprecision mediump float;\nprecision mediump sampler3D;\nuniform {sampler} s;\nin vec2 uv;\nout vec4 o;\n\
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

/// One quad with program `p` sampling unit 0: slot 0's descriptor.
fn draw(p: GLuint) -> Vec<u32> {
    let n0 = with_platform(|p| p.descs.len());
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
        assert_eq!(p.descs.len(), n0 + 1, "one textured draw");
        p.descs.last().cloned().unwrap()
    })
}

fn param(target: GLenum, pname: GLenum, v: GLint) {
    // SAFETY: a plain GL call on the bound texture.
    unsafe { glTexParameteri(target, pname, v) };
    no_error("glTexParameteri");
}

fn word(desc: &[u32], off: u32) -> u32 {
    desc[off as usize / 4]
}

/// A texture of `target` sized `w` x `h` x `d` at level 0 (`d` 1 but for
/// 3D; `w` = `h` for a cube).
#[derive(Clone, Copy)]
struct Shape {
    target: GLenum,
    w: u32,
    h: u32,
    d: u32,
}

impl Shape {
    /// The full chain's level count.
    fn levels(&self) -> u32 {
        32 - self.w.max(self.h).max(self.d).leading_zeros()
    }

    /// Mesa's `u_minify`.
    fn minify(v: u32, l: u32) -> u32 {
        (v >> l).max(1)
    }

    /// The GLSL sampler and the coordinate that reads unit 0.
    fn sampler(&self) -> (&'static str, &'static str) {
        match self.target {
            GL_TEXTURE_CUBE_MAP => ("samplerCube", "vec3(uv * 2.0 - 1.0, 1.0)"),
            GL_TEXTURE_3D => ("sampler3D", "vec3(uv, 0.5)"),
            _ => ("sampler2D", "uv"),
        }
    }
}

/// Mesa's `etna_log2_fixp88` of a power of two: log2 in 8.8.
fn log2_fixp88(v: u32) -> u32 {
    assert!(v.is_power_of_two(), "{v} is a power of two here");
    v.trailing_zeros() << 8
}

/// A mutable texture of `s` on unit 0 with every level of its chain (each
/// face of a cube), NEAREST_MIPMAP_NEAREST / NEAREST.
fn texture(s: Shape) -> GLuint {
    const FACES: [GLenum; 6] = [
        GL_TEXTURE_CUBE_MAP_POSITIVE_X,
        GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
        GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
        GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
        GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
        GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
    ];
    let mut t: GLuint = 0;
    // SAFETY: plain GL calls; `texels` holds the level it is passed for.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut t);
        glBindTexture(s.target, t);
        for l in 0..s.levels() {
            let (w, h) = (Shape::minify(s.w, l), Shape::minify(s.h, l));
            let d = if s.target == GL_TEXTURE_3D { Shape::minify(s.d, l) } else { 1 };
            let texels = vec![(l as u8 + 1) * 30; (w * h * d * 4) as usize];
            let (wi, hi, di) = (w as GLsizei, h as GLsizei, d as GLsizei);
            let fmt = GL_RGBA as GLint;
            let px = texels.as_ptr().cast();
            match s.target {
                GL_TEXTURE_3D => glTexImage3D(s.target, l as GLint, fmt, wi, hi, di, 0, GL_RGBA, GL_UNSIGNED_BYTE, px),
                GL_TEXTURE_CUBE_MAP => {
                    for f in FACES {
                        glTexImage2D(f, l as GLint, fmt, wi, hi, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
                    }
                }
                _ => glTexImage2D(s.target, l as GLint, fmt, wi, hi, 0, GL_RGBA, GL_UNSIGNED_BYTE, px),
            }
        }
    }
    no_error("level upload");
    param(s.target, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
    param(s.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    t
}

/// The words Mesa's `etna_texture_desc_fill` gives that depend on the base
/// level: (register offset, word, name).
fn mesa_base_words(s: Shape, base: u32) -> [(u32, u32, &'static str); 5] {
    let (w, h) = (Shape::minify(s.w, base), Shape::minify(s.h, base));
    let d = if s.target == GL_TEXTURE_3D { Shape::minify(s.d, base) } else { 1 };
    let last = s.levels() - 1;
    [
        (GC_TEXDESC_BASELOD, texdesc_baselod_base(base) | texdesc_baselod_max(last), "BASELOD"),
        (GC_TEXDESC_SIZE, texdesc_size_width(w) | texdesc_size_height(h), "SIZE"),
        (
            GC_TEXDESC_LOG_SIZE_EXT,
            texdesc_log_width(log2_fixp88(w)) | texdesc_log_height(log2_fixp88(h)),
            "LOG_SIZE_EXT",
        ),
        (GC_TEXDESC_VOLUME, log2_fixp88(d), "VOLUME"),
        (GC_TEXDESC_3D_CONFIG, texdesc_3d_depth(d), "3D_CONFIG"),
    ]
}

/// The words Mesa takes from level 0 whatever the base level.
const LEVEL0_WORDS: [(u32, &str); 5] = [
    (GC_TEXDESC_CONFIG0, "CONFIG0"),
    (GC_TEXDESC_CONFIG1, "CONFIG1"),
    (GC_TEXDESC_CONFIG2, "CONFIG2"),
    (GC_TEXDESC_LINEAR_STRIDE, "LINEAR_STRIDE"),
    (GC_TEXDESC_SLICE, "SLICE"),
];

/// Base levels 0, 1 and 3 of `s`: the base-level words are Mesa's, the
/// level-0 words do not move, and (`addrs`) neither does the level chain.
fn base_levels_0_1_3(s: Shape, addrs: bool) {
    on_gc7000(|| {
        texture(s);
        let (sampler, coord) = s.sampler();
        let p = program(sampler, coord);
        let mut first: Option<Vec<u32>> = None;
        for base in [0u32, 1, 3] {
            param(s.target, GL_TEXTURE_BASE_LEVEL, base as GLint);
            let d = draw(p);
            for (off, want, name) in mesa_base_words(s, base) {
                let got = word(&d, off);
                assert_eq!(got, want, "base {base}: {name} 0x{got:08x}, Mesa's 0x{want:08x}");
            }
            let Some(f) = &first else {
                first = Some(d);
                continue;
            };
            for (off, name) in LEVEL0_WORDS {
                assert_eq!(word(&d, off), word(f, off), "base {base}: {name} stays level 0's");
            }
            if addrs {
                for l in 0..s.levels() {
                    let a = word(&d, texdesc_lod_addr(l));
                    assert_ne!(a, 0, "base {base}: level {l} has an address");
                    assert_eq!(
                        a,
                        word(f, texdesc_lod_addr(l)),
                        "base {base}: level {l}'s address is level 0's chain's"
                    );
                }
            }
        }
    });
}

/* ---- the tests ---- */

/// A 32x16 2D texture (six levels): dEQP-GLES3 texture.mipmap.2d.base_level's
/// target.
#[test]
fn a_2d_texture_has_mesas_words_at_base_levels_0_1_3() {
    base_levels_0_1_3(Shape { target: GL_TEXTURE_2D, w: 32, h: 16, d: 1 }, true);
}

/// A 16x16 cube map (five levels): texture.mipmap.cube.base_level's target.
#[test]
fn a_cube_map_has_mesas_words_at_base_levels_0_1_3() {
    base_levels_0_1_3(Shape { target: GL_TEXTURE_CUBE_MAP, w: 16, h: 16, d: 1 }, true);
}

/// An 8x16x32 3D texture (six levels): texture.mipmap.3d.base_level's
/// target; its depth is the base level's too.
#[test]
fn a_3d_texture_has_mesas_words_at_base_levels_0_1_3() {
    base_levels_0_1_3(Shape { target: GL_TEXTURE_3D, w: 8, h: 16, d: 32 }, false);
}
