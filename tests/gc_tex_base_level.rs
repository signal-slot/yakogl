// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): the texture descriptor
//! starts at GL_TEXTURE_BASE_LEVEL (family gc-mipmap-base-level,
//! tools/cts/x2-gles3-families/gc-mipmap-base-level.txt; issue #24).
//!
//! `build_descriptor` wrote `texdesc_baselod_base(0)` whatever the texture's
//! base level, so a texture whose base level is above 0 sampled its chain
//! from level 0 (dEQP-GLES3 texture.mipmap.{2d,cube}.base_level). It now
//! writes Mesa's BASELOD (etnaviv_texture_desc.c:198-199): BASELOD the bound
//! base level (`GlesTextureBind::base_level`, `bind_base_level`), MAXLOD the
//! last level the binding hands over (cut at GL_TEXTURE_MAX_LEVEL), never
//! below the base level; SIZE and LOG_SIZE_EXT are the base level's extent
//! (etnaviv_texture_desc.c:155-158); the level addresses stay level 0's
//! chain (docs/notes/gc-texture-lod.md).
//!
//! Each case draws one quad through the GL API on the stand-in OSAL and
//! reads slot 0's descriptor from the submitted stream: base levels 0, 1 and
//! 2, with and without GL_TEXTURE_MAX_LEVEL, a base level above the maximum
//! level under a filter without mipmaps, an immutable texture whose base
//! level is clamped to its last level, and a cube map.
//!
//! HOST-ONLY: the command stream on the host back end, never pictures and
//! not a board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tex_base_level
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

/// The 16x16 RGBA8 texture's side.
const SIZE: u32 = 16;
/// Its full chain: 16, 8, 4, 2, 1.
const LEVELS: u32 = 5;

/// A mutable `target` texture on unit 0 with every level of the 16x16 chain
/// (each face of a cube), filtered `min` / NEAREST.
fn mutable_texture(target: GLenum, min: GLenum) -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: plain GL calls; `texels` holds the largest level.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
        for l in 0..LEVELS {
            let s = SIZE >> l;
            let texels = vec![(l as u8 + 1) * 40; (s * s * 4) as usize];
            let faces: &[GLenum] = if target == GL_TEXTURE_CUBE_MAP {
                &[
                    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
                    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
                    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
                    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
                    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
                    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
                ]
            } else {
                &[GL_TEXTURE_2D]
            };
            for &f in faces {
                glTexImage2D(
                    f,
                    l as GLint,
                    GL_RGBA as GLint,
                    s as GLsizei,
                    s as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    texels.as_ptr().cast(),
                );
            }
        }
        no_error("glTexImage2D");
        param(target, GL_TEXTURE_MIN_FILTER, min as GLint);
        param(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    t
}

fn param(target: GLenum, pname: GLenum, v: GLint) {
    // SAFETY: a plain GL call on the bound texture.
    unsafe { glTexParameteri(target, pname, v) };
    no_error("glTexParameteri");
}

fn word(desc: &[u32], off: u32) -> u32 {
    desc[off as usize / 4]
}

/// Level `l`'s address in `desc`.
fn lod_addr(desc: &[u32], l: u32) -> u32 {
    word(desc, texdesc_lod_addr(l))
}

/// `desc` names base level `base` and maximum level `max` of a 16x16 chain,
/// and the base level's extent.
fn check(desc: &[u32], base: u32, max: u32, what: &str) {
    let baselod = word(desc, GC_TEXDESC_BASELOD);
    assert_eq!(
        baselod,
        texdesc_baselod_base(base) | texdesc_baselod_max(max),
        "{what}: BASELOD 0x{baselod:08x}: base {base}, max {max}"
    );
    let s = SIZE >> base;
    assert_eq!(word(desc, GC_TEXDESC_SIZE), texdesc_size_width(s) | texdesc_size_height(s), "{what}: SIZE {s}x{s}");
    let log = (4 - base) << 8;
    assert_eq!(word(desc, GC_TEXDESC_LOG_SIZE_EXT), log | (log << 16), "{what}: LOG_SIZE_EXT log2 {s} in 8.8");
}

/// The level addresses `0..=last` of `desc` are those of `chain` (level 0's
/// chain, whichever level is the base) and each is non-zero.
fn same_chain(desc: &[u32], chain: &[u32], last: u32, what: &str) {
    for l in 0..=last {
        assert_ne!(lod_addr(desc, l), 0, "{what}: level {l} has an address");
        assert_eq!(lod_addr(desc, l), lod_addr(chain, l), "{what}: level {l}'s address is level 0's chain's");
    }
}

/* ---- the tests ---- */

/// Base levels 0, 1 and 2 of a complete five-level 2D chain: BASELOD's base
/// is the level, its max the chain's last, SIZE the base level's, and the
/// level addresses do not move.
#[test]
fn base_level_zero_one_two_name_their_level() {
    on_gc7000(|| {
        mutable_texture(GL_TEXTURE_2D, GL_NEAREST_MIPMAP_NEAREST);
        let p = program("sampler2D", "uv");
        let first = draw(p);
        check(&first, 0, LEVELS - 1, "base 0");
        for base in [1, 2] {
            param(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, base as GLint);
            let d = draw(p);
            check(&d, base, LEVELS - 1, &format!("base {base}"));
            same_chain(&d, &first, LEVELS - 1, &format!("base {base}"));
        }
        param(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 0);
        assert_eq!(draw(p), first, "base 0 again: the first draw's descriptor");
    });
}

/// GL_TEXTURE_MAX_LEVEL with a base level: BASELOD's max is the maximum
/// level, the base the base level.
#[test]
fn max_level_bounds_the_range_from_the_base_level() {
    on_gc7000(|| {
        mutable_texture(GL_TEXTURE_2D, GL_LINEAR_MIPMAP_LINEAR);
        let p = program("sampler2D", "uv");
        let chain = draw(p);
        for (base, max) in [(0, 2), (1, 3), (2, 2), (1, 1000)] {
            param(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, base as GLint);
            param(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, max as GLint);
            let want = max.min(LEVELS - 1);
            let what = format!("base {base} max {max}");
            let d = draw(p);
            check(&d, base, want, &what);
            same_chain(&d, &chain, want, &what);
        }
    });
}

/// GL_TEXTURE_MAX_LEVEL below the base level under NEAREST (no mipmaps): the
/// texture is complete and samples the base level alone (ES 3.0.6 3.8.14),
/// so the range is that one level and its address is in the descriptor.
#[test]
fn a_max_level_below_the_base_level_reads_the_base_level_alone() {
    on_gc7000(|| {
        mutable_texture(GL_TEXTURE_2D, GL_NEAREST);
        let p = program("sampler2D", "uv");
        param(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        let chain = draw(p);
        param(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        param(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 2);
        param(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 0);
        let d = draw(p);
        check(&d, 2, 2, "base 2 max 0");
        same_chain(&d, &chain, 2, "base 2 max 0");
    });
}

/// An immutable three-level texture clamps GL_TEXTURE_BASE_LEVEL to its last
/// level (ES 3.0.6 3.8.10).
#[test]
fn an_immutable_texture_clamps_the_base_level_to_its_last_level() {
    on_gc7000(|| {
        let mut t: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glActiveTexture(GL_TEXTURE0);
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            glTexStorage2D(GL_TEXTURE_2D, 3, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
            for l in 0..3 {
                let s = SIZE >> l;
                let texels = vec![(l as u8 + 1) * 40; (s * s * 4) as usize];
                let n = s as GLsizei;
                glTexSubImage2D(GL_TEXTURE_2D, l, 0, 0, n, n, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
            }
        }
        no_error("glTexStorage2D");
        param(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        param(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        let p = program("sampler2D", "uv");
        check(&draw(p), 0, 2, "immutable base 0");
        param(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 1);
        check(&draw(p), 1, 2, "immutable base 1");
        param(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 7);
        check(&draw(p), 2, 2, "immutable base 7, clamped to 2");
    });
}

/// A cube map: dEQP-GLES3 texture.mipmap.cube.base_level's shape.
#[test]
fn a_cube_map_names_its_base_level() {
    on_gc7000(|| {
        mutable_texture(GL_TEXTURE_CUBE_MAP, GL_NEAREST_MIPMAP_NEAREST);
        let p = program("samplerCube", "vec3(uv * 2.0 - 1.0, 1.0)");
        let chain = draw(p);
        check(&chain, 0, LEVELS - 1, "cube base 0");
        param(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_BASE_LEVEL, 2);
        let d = draw(p);
        check(&d, 2, LEVELS - 1, "cube base 2");
        same_chain(&d, &chain, LEVELS - 1, "cube base 2");
    });
}
