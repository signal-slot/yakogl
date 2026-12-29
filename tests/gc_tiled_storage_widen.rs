// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): an owned R8 / RG8 texture that becomes
//! a render target is widened to RGBA8 through the back end's texel hooks,
//! and every level and layer keeps its texels (issue #24,
//! docs/notes/gc-tiled-storage.md section 6 row 9).
//!
//! `widen_for_render` moved a narrow texture's bytes as rows at its linear
//! offsets; an owned texture's bytes are tiles, so it is now read out level
//! by level and layer by layer through `read_texels`, widened to (r, 0, 0, 1)
//! / (r, g, 0, 1), and written into storage the back end lays out for RGBA8.
//!
//! The GC7000's own table holds GL_R8 as RGBA8 from the start (its levels
//! sit on 64 bytes, and its sampler is not told the narrow classes), so no
//! texture reaches that arm there today. The rig below stands in for a back
//! end that owns a layout and holds the narrow classes: the GC7000's table
//! with `mip_level_align` 0 and R8 / RG8 in the sampled mask
//! (`TEST_EXTRA_SAMPLED`). For an R8 2D texture, an RG8 cube and an R8 2D
//! array every level of every face or layer is uploaded with known texels,
//! one level is attached and cleared, and
//!
//! - every other level and layer holds its texels in the RGBA8 tiles
//!   (`owned::read_rect`);
//! - the storage is the RGBA8 layout's (one allocation of its bytes), and
//!   the descriptor of a draw that samples the texture is an RGBA8 one.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_widen
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_R8, GLES_TEXFMT_RG8};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_gc_units_cube.rs) -------------- */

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
    /// CPU waits for a fence (`wait`).
    waits: u32,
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
    with_platform(|p| p.waits += 1);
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        /* the GC7000's texture unit samples R8 / RG8 as RGBA8 and its levels
         * sit on 64 bytes, so no GL_R8 texture is held narrow there. The
         * widening is the GL core's for any back end that owns a layout and
         * holds the narrow classes: this table is the GC7000's with no level
         * alignment, and its sampled mask opens the two classes */
        let mut table = core::ptr::read(&yakogl::vivante::backend::yakogl_backend_vivante);
        table.mip_level_align = 0;
        yakogl::backend::g_backend = Box::leak(Box::new(table));
        yakogl::backend::TEST_EXTRA_SAMPLED.fetch_or(
            yakogl::backend::gles_texfmt_bit(GLES_TEXFMT_R8) | yakogl::backend::gles_texfmt_bit(GLES_TEXFMT_RG8),
            core::sync::atomic::Ordering::Relaxed,
        );
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage, and for every test of this file */
        owned::set_enabled(true);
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
    owned::set_enabled(false);
    yakogl::backend::TEST_EXTRA_SAMPLED.store(0, core::sync::atomic::Ordering::Relaxed);
    // SAFETY: the guard serialises the tests.
    unsafe { yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante };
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

/* ---- the textures ------------------------------------------------------- */

#[derive(Clone, Copy)]
struct Tex {
    target: GLenum,
    kind: Kind,
    /// GL_RED / GL_RG, and the bytes of a source texel.
    base: GLenum,
    channels: usize,
    w: u32,
    h: u32,
    /// An array's layers; 6 faces for a cube (as `owned_layout`'s layers: 1).
    layers: u32,
    levels: u8,
    /// The attached level and layer (a cube's face, an array's layer).
    level: u8,
    layer: u32,
    sampler: &'static str,
    coord: &'static str,
}

const TEX2D: Tex = Tex {
    target: GL_TEXTURE_2D,
    kind: Kind::Tex2D,
    base: GL_RED,
    channels: 1,
    w: 19,
    h: 13,
    layers: 1,
    levels: 5,
    level: 1,
    layer: 0,
    sampler: "sampler2D",
    coord: "vec2(0.3, 0.5)",
};

const CUBE: Tex = Tex {
    target: GL_TEXTURE_CUBE_MAP,
    kind: Kind::Cube,
    base: GL_RG,
    channels: 2,
    w: 16,
    h: 16,
    layers: 1,
    levels: 5,
    level: 1,
    layer: 3,
    sampler: "samplerCube",
    coord: "vec3(0.3, -0.9, 0.2)",
};

const ARRAY: Tex = Tex {
    target: GL_TEXTURE_2D_ARRAY,
    kind: Kind::Array2D,
    base: GL_RED,
    channels: 1,
    w: 24,
    h: 10,
    layers: 3,
    levels: 4,
    level: 0,
    layer: 1,
    sampler: "sampler2DArray",
    coord: "vec3(0.3, 0.5, 1.0)",
};

fn level_size(t: &Tex, l: u32) -> (u32, u32) {
    ((t.w >> l).max(1), (t.h >> l).max(1))
}

/// Layers (faces) a level has: a cube's six, an array's, a 2D texture's one.
fn faces(t: &Tex) -> u32 {
    if t.kind == Kind::Cube {
        6
    } else {
        t.layers
    }
}

/// Channel `k` of texel (x, y) of `level`, `layer`: all different.
fn value(l: u32, layer: u32, x: u32, y: u32, k: usize) -> u8 {
    (1 + l * 41 + layer * 17 + x * 7 + y * 13 + k as u32 * 101) as u8
}

fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

fn level_bytes(t: &Tex, l: u32, layer: u32) -> Vec<u8> {
    let (w, h) = level_size(t, l);
    let mut v = Vec::new();
    for y in 0..h {
        for x in 0..w {
            for k in 0..t.channels {
                v.push(value(l, layer, x, y, k));
            }
        }
    }
    v
}

/// Make `t` with glTexImage2D/3D of every level and layer, R8 or RG8.
fn make(t: &Tex) -> GLuint {
    let mut name: GLuint = 0;
    let internal = if t.channels == 1 { GL_R8 } else { GL_RG8 } as GLint;
    // SAFETY: plain GL calls; every source is a live Vec of its level's bytes.
    unsafe {
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        for l in 0..u32::from(t.levels) {
            let (w, h) = level_size(t, l);
            match t.kind {
                Kind::Tex2D => {
                    let px = level_bytes(t, l, 0);
                    glTexImage2D(
                        t.target,
                        l as GLint,
                        internal,
                        w as GLsizei,
                        h as GLsizei,
                        0,
                        t.base,
                        GL_UNSIGNED_BYTE,
                        px.as_ptr() as *const c_void,
                    );
                }
                Kind::Cube => {
                    for f in 0..6 {
                        let px = level_bytes(t, l, f);
                        glTexImage2D(
                            GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                            l as GLint,
                            internal,
                            w as GLsizei,
                            h as GLsizei,
                            0,
                            t.base,
                            GL_UNSIGNED_BYTE,
                            px.as_ptr() as *const c_void,
                        );
                    }
                }
                _ => {
                    let px: Vec<u8> = (0..t.layers).flat_map(|k| level_bytes(t, l, k)).collect();
                    glTexImage3D(
                        t.target,
                        l as GLint,
                        internal,
                        w as GLsizei,
                        h as GLsizei,
                        t.layers as GLsizei,
                        0,
                        t.base,
                        GL_UNSIGNED_BYTE,
                        px.as_ptr() as *const c_void,
                    );
                }
            }
            no_error("upload");
        }
        glTexParameteri(t.target, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(t.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    name
}

/// The widened texture's storage.
fn rgba8_storage(t: &Tex, layout: &owned::Layout, before: &[(u64, usize)]) -> (u64, usize) {
    let bytes = layout.bytes as usize;
    /* the texture's own storage: the smallest new allocation that holds the
     * layout (the stream and the descriptors are others) */
    allocations()
        .into_iter()
        .filter(|a| !before.contains(a) && a.1 >= bytes)
        .min_by_key(|a| a.1)
        .unwrap_or_else(|| panic!("an allocation of the RGBA8 layout's {bytes} bytes for a {:?}", t.kind))
}

fn program(fs: &str) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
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

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

fn quad(p: GLuint, w: u32, h: u32) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
}

/// Upload every level of `t` (R8 / RG8, narrow), attach one level and clear
/// it: the texture is widened. Then every other level and layer must still
/// hold its texels, in the RGBA8 owned storage, and a draw that samples the
/// texture reads an RGBA8 descriptor.
fn widen_keeps_texels(t: &Tex) {
    let name = make(t);
    let layout = owned::owned_layout(t.kind, 4, t.w, t.h, t.layers, t.levels, owned::PAD_X).expect("RGBA8 layout");
    let before = allocations();
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        let level = GLint::from(t.level);
        match t.kind {
            Kind::Cube => glFramebufferTexture2D(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + t.layer,
                name,
                level,
            ),
            Kind::Tex2D => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t.target, name, level),
            _ => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, level, t.layer as GLint),
        }
        no_error("attach");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "complete");
        glClearColor(0.0, 1.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    no_error("clear");

    /* sample it in the window: the descriptor is the widened format's */
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {} s;\nout vec4 o;\nvoid main() {{ o = textureLod(s, {}, {}.0); }}\n",
        t.sampler, t.coord, t.level
    );
    let sample = program(&fs);
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(t.target, name);
        glUseProgram(sample);
        glUniform1i(glGetUniformLocation(sample, c"s".as_ptr()), 0);
    }
    quad(sample, 64, 64);
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let stream = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "a kick");
        p.kicks.last().cloned().unwrap()
    });
    let s = writes(&stream);
    let di = s.iter().rposition(|(r, _)| *r == nte_descriptor_addr(0)).expect("a descriptor");
    let d = words_at(u64::from(s[di].1), GC_TEXDESC_BYTES / 4);
    let config0 = d[GC_TEXDESC_CONFIG0 as usize / 4];
    /* RGBA8's word (A8R8G8B8 for the pixel engine's order, A8B8G8R8 where a
     * layered texture swizzles it), not L8 (R8) or A8L8 (RG8) */
    let f = config0 & texdesc_format(0x1f);
    assert!(
        f == texdesc_format(GC_TEX_FORMAT_A8R8G8B8) || f == texdesc_format(GC_TEX_FORMAT_A8B8G8R8),
        "the descriptor is RGBA8's, not R8's or RG8's: format word 0x{f:x}"
    );

    /* the texels */
    let (gpu, size) = rgba8_storage(t, &layout, &before);
    let storage = read_gpu(gpu, size);
    for l in 0..u32::from(t.levels) {
        let (w, h) = level_size(t, l);
        for layer in 0..faces(t) {
            if l == u32::from(t.level) && layer == t.layer.min(faces(t) - 1) && t.kind != Kind::Tex2D {
                continue; /* the cleared layer */
            }
            if l == u32::from(t.level) && t.kind == Kind::Tex2D {
                continue;
            }
            let mut got = vec![0u8; (w * h * 4) as usize];
            owned::read_rect(&layout, &storage, l as u8, layer, 0, 0, w, h, &mut got, (w * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let at = ((y * w + x) * 4) as usize;
                    let r = value(l, layer, x, y, 0);
                    let g = if t.channels == 2 { value(l, layer, x, y, 1) } else { 0 };
                    /* the clear made the texture a render target of the pixel
                     * engine, whose RGBA8 is B,G,R,A (`take_pe_order`) */
                    assert_eq!(
                        &got[at..at + 4],
                        &[0, g, r, 255],
                        "{:?} level {l} layer {layer} texel ({x}, {y})",
                        t.kind
                    );
                }
            }
        }
    }
}

#[test]
fn an_r8_2d_texture_keeps_its_other_levels_when_a_level_is_attached() {
    on_gc7000(|| widen_keeps_texels(&TEX2D));
}

#[test]
fn an_rg8_cube_keeps_its_other_faces_and_levels_when_a_face_is_attached() {
    on_gc7000(|| widen_keeps_texels(&CUBE));
}

#[test]
fn an_r8_array_keeps_its_other_layers_and_levels_when_a_layer_is_attached() {
    on_gc7000(|| widen_keeps_texels(&ARRAY));
}
