// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the many-cube draws of dEQP-GLES3
//! texture.units on the back end's owned tiled storage (issue #24,
//! docs/notes/gc-tiled-storage.md).
//!
//! With the tiled twin (src/vivante/tiled_copy.rs) every mipmapped cube a
//! draw samples takes one of its 16 entries and part of its 16 MiB budget:
//! sixteen cubes in the fragment stage and one more in the vertex stage want
//! seventeen, and the draw is refused (GL_OUT_OF_MEMORY with the owned
//! path off); texture.units.all_units.only_cube.4
//! filled the X2's 128 MiB GPU pool (`gc-pool-oom-cube4`). With
//! `vivante::owned::set_enabled(true)` each such cube is one TILED resource
//! the back end owns, laid out by `vivante::owned::layout_of`, and sampled
//! where it is. This file checks, on the stand-in OSAL of
//! tests/es3_gc_units_cube.rs:
//!
//! - (a) a draw that samples sixteen mipmapped RGBA8 cubes in the fragment
//!   stage and a seventeenth in the vertex stage is recorded, not refused
//!   (`gc_refused_draws`), and every one of its seventeen descriptors is a
//!   TILED cube whose level addresses are its own texture's storage at the
//!   owned layout's offsets;
//! - (b) texture.units.all_units.only_cube.4 as es3fTextureUnitTests.cpp
//!   draws it (VK-GL-CTS 93bca01: the random plan of
//!   tests/v3d_units_cube_mem.rs over GL_MAX_TEXTURE_IMAGE_UNITS units):
//!   every cube's storage is one allocation of its owned layout's bytes, the
//!   live pool after the uploads is the context's bytes plus the sum of
//!   those layouts, it stays under the X2's 128 MiB carve-out
//!   (driver/samples/zephyr/deqp/boards/armadillo_x2_mimx8ml8_a53.conf),
//!   and the draw is recorded and sampled from that storage.
//!
//! In both, the draw makes no tiled copy. tiled_copy.rs keeps no public
//! counter of its entries, so "no copy" is what a copy cannot happen
//! without: its `refresh` allocates every copy in the data heap
//! (`osal::gpu_alloc(heap_data())`) and adds the CPU tile pass to the back
//! end's `carveout_cpu_bytes` (`yakogl_gc_fallback_stats`). Each program is
//! drawn once with no texture bound first (its code and the frame's own
//! buffers); after that, during each draw there is no data-heap allocation
//! and no free, that counter does not move, every descriptor names the
//! texture's own storage, and a repeated draw allocates nothing at all. (The
//! first draw of (b) with its cubes bound uploads a shader variant for their
//! formats: code in the shader heap, counted in the pool.)
//!
//! The vertex-sampled plain 2D texture (a twin today, item tiled-vs2d) is
//! not here: the vertex stage samples a mipmapped cube.
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_units
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_RGBA8, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::mipmap::{yakogl_gc_fallback_stats, YakoglGcFallbackStats};
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_gc_units_cube.rs), counting ------- */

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
    /// Allocations and frees since the platform was made, every heap.
    allocated: u64,
    freed: u64,
    /// Allocations in the data heap, where a tiled copy is made
    /// (tiled_copy.rs `refresh`, `heap_data()`).
    data_allocated: u64,
    /// Bytes live, every heap (the X2's one carve-out holds them all), and
    /// their high-water.
    live: u64,
    peak: u64,
}

/// The back end's data heap (src/vivante/backend.rs `GC_HEAP_DATA`): buffers,
/// textures, render targets and the tiled copies.
const DATA_HEAP: u64 = 0x4000_0000;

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
        p.allocated += 1;
        p.data_allocated += u64::from(heap_base == DATA_HEAP);
        p.live += size as u64;
        p.peak = p.peak.max(p.live);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if m.impl_.is_null() {
            return;
        }
        match p.allocs.remove(&m.gpu) {
            Some(a) => {
                p.freed += 1;
                p.live -= a.size as u64;
                /* leaked, not dropped: addresses keep counting up, so a
                 * descriptor naming freed memory is seen, not read */
                core::mem::forget(a.mem);
            }
            None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on (as tests/gc_tiled_storage_upload.rs), and a fresh 64x64
/// context. The platform starts empty, so its tally is this case's.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        let bump = core::mem::take(&mut p.bump);
        *p = Platform { bump, ..Platform::default() };
    });
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage */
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
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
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
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut log = vec![0u8; 4096];
        let mut len: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut len, log.as_mut_ptr() as *mut c_char);
        assert_eq!(ok, 1, "{text} did not compile: {}", String::from_utf8_lossy(&log[..len.max(0) as usize]));
        s
    }
}

fn link(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

fn geti(pname: GLenum) -> u32 {
    let mut v: GLint = 0;
    // SAFETY: one GLint out.
    unsafe { glGetIntegerv(pname, &mut v) };
    v as u32
}

fn fallback_cpu_bytes() -> u64 {
    let mut s = YakoglGcFallbackStats::default();
    // SAFETY: a valid out-parameter.
    assert_eq!(unsafe { yakogl_gc_fallback_stats(&mut s) }, 0);
    s.carveout_cpu_bytes
}

static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// What one draw did to the pool, the back end and the stream.
struct Drawn {
    /// The draw's kick: its register writes.
    stream: Vec<(u32, u32)>,
    allocated: u64,
    data_allocated: u64,
    freed: u64,
    refused: u32,
    cpu_bytes: u64,
}

/// One quad with `prog`, its sampler `name(u)` on unit `u` for each of
/// `units`: glDrawArrays and glFinish, and what happened meanwhile.
fn draw(prog: GLuint, units: u32, name: impl Fn(u32) -> String) -> Drawn {
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(prog);
        for u in 0..units {
            let n = CString::new(name(u)).unwrap();
            let at = glGetUniformLocation(prog, n.as_ptr());
            assert!(at >= 0, "the program has {}", name(u));
            glUniform1i(at, u as GLint);
        }
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
    }
    no_error("the draw's state");
    let (kicks0, alloc0, data0, free0) = with_platform(|p| (p.kicks.len(), p.allocated, p.data_allocated, p.freed));
    let (refused0, cpu0) = (gc_refused_draws(), fallback_cpu_bytes());
    // SAFETY: plain GL calls.
    unsafe {
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    no_error("draw");
    let (stream, allocated, data_allocated, freed) = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "the quad produced no kick");
        (writes(p.kicks.last().unwrap()), p.allocated - alloc0, p.data_allocated - data0, p.freed - free0)
    });
    Drawn {
        stream,
        allocated,
        data_allocated,
        freed,
        refused: gc_refused_draws().wrapping_sub(refused0),
        cpu_bytes: fallback_cpu_bytes() - cpu0,
    }
}

/// Bind `names[u]` to unit `u`, every `u`.
fn bind_units(names: &[(GLenum, GLuint)]) {
    for (u, &(target, name)) in names.iter().enumerate() {
        // SAFETY: plain GL calls.
        unsafe {
            glActiveTexture(GL_TEXTURE0 + u as GLenum);
            glBindTexture(target, name);
        }
    }
    no_error("binding the units");
}

/// Draw once with `prog` and no texture bound (every sampler on the black
/// texel), then bind `names` again: the first draw of a program uploads its
/// code and makes the frame's own buffers, which no later draw does, so the
/// draws after this one allocate only what their textures take -- and an
/// owned texture takes nothing.
fn warm_up(prog: GLuint, names: &[(GLenum, GLuint)], name: impl Fn(u32) -> String) {
    let none: Vec<(GLenum, GLuint)> = names.iter().map(|&(target, _)| (target, 0)).collect();
    bind_units(&none);
    let r = draw(prog, names.len() as u32, name);
    assert_eq!(r.refused, 0, "the warm-up draw is recorded");
    bind_units(names);
}

/// The words of slot `slot`'s descriptor in the stream, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

fn word(d: &[u32], reg: u32) -> u32 {
    d[reg as usize / 4]
}

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> BTreeMap<u64, usize> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// The allocation `f` made, which must be one: the storage of the texture
/// it specified, `bytes` long.
fn storage_of(what: &str, bytes: u32, f: impl FnOnce()) -> u64 {
    let before = allocations();
    f();
    let new: Vec<(u64, usize)> = allocations().into_iter().filter(|(g, _)| !before.contains_key(g)).collect();
    assert_eq!(
        new,
        [(new.first().map_or(0, |a| a.0), bytes as usize)],
        "{what}: one allocation, of its owned layout's {bytes} bytes"
    );
    new[0].0
}

/// s_cubeFaceTargets: uploadCubeTexture gives each face's levels in this order.
const CUBE_FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
];

/// Every level of every face of the cube bound to the active unit, as
/// uploadCubeTexture gives them, each from `data`.
fn upload_cube(size: u32, levels: u32, (internal, format, type_): (GLenum, GLenum, GLenum), data: &[u8]) {
    // SAFETY: plain GL calls; `data` holds level 0 of a face.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        for &face in &CUBE_FACES {
            for l in 0..levels {
                let s = (size >> l).max(1) as GLsizei;
                glTexImage2D(face, l as GLint, internal as GLint, s, s, 0, format, type_, data.as_ptr().cast());
            }
        }
    }
}

/// Check that `d`, a descriptor of the draw, is a TILED cube whose every
/// level is `layout`'s in the storage at `base`.
fn assert_owned_cube(what: &str, d: &[u32], layout: &Layout, base: u64) {
    assert_eq!(
        word(d, GC_TEXDESC_CONFIG0) & (texdesc_type(0xf) | texdesc_addressing_mode(0x3)),
        texdesc_type(GC_TEX_TYPE_CUBE_MAP) | texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "{what}: a TILED cube"
    );
    for l in 0..layout.levels {
        assert_eq!(
            u64::from(word(d, texdesc_lod_addr(u32::from(l)))),
            base + u64::from(layout.level[l as usize].off),
            "{what}: level {l} in its own storage, at the owned layout's offset"
        );
    }
}

/* ---- (a) sixteen cubes and a vertex cube in one draw ---------------------- */

/// The fragment stage's cubes: GL_MAX_TEXTURE_IMAGE_UNITS on the GC7000.
const FS_CUBES: u32 = 16;
/// Each cube's face size and levels (a full chain).
const A_SIZE: u32 = 64;
const A_LEVELS: u32 = 7;

#[test]
fn sixteen_fragment_cubes_and_a_vertex_cube_are_drawn_from_owned_storage() {
    on_gc7000(|| {
        assert_eq!(geti(GL_MAX_TEXTURE_IMAGE_UNITS), FS_CUBES, "the fragment stage's units");
        assert!(geti(GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS) >= 1, "a vertex texture unit");
        assert!(geti(GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS) > FS_CUBES, "a unit for the vertex cube");
        let layout = owned::layout_of(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA8, A_SIZE, A_SIZE, 6, A_LEVELS as u8)
            .expect("an RGBA8 mipmapped cube is owned");
        assert_eq!(layout.kind, Kind::Cube);
        let data = vec![0x5au8; (A_SIZE * A_SIZE * 4) as usize];
        let (mut bases, mut names) = (Vec::new(), Vec::new());
        for u in 0..=FS_CUBES {
            let base = storage_of(&format!("cube {u}"), layout.bytes, || {
                // SAFETY: plain GL calls.
                unsafe {
                    let mut t: GLuint = 0;
                    glGenTextures(1, &mut t);
                    glActiveTexture(GL_TEXTURE0 + u);
                    glBindTexture(GL_TEXTURE_CUBE_MAP, t);
                    names.push((GL_TEXTURE_CUBE_MAP, t));
                    upload_cube(A_SIZE, A_LEVELS, (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE), &data);
                    let min = GL_LINEAR_MIPMAP_NEAREST as GLint;
                    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, min);
                    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
                }
                no_error(&format!("cube {u}"));
            });
            bases.push(base);
        }
        let vs = "#version 300 es\nin highp vec4 a_position;\nuniform highp samplerCube s16;\n\
                  out highp vec4 v_c;\nvoid main() {\n  gl_Position = a_position;\n\
                  v_c = textureLod(s16, vec3(0.3, 0.5, 0.7), 1.0);\n}\n";
        let mut fs = String::from("#version 300 es\nprecision highp float;\nin highp vec4 v_c;\n");
        for u in 0..FS_CUBES {
            fs += &format!("uniform highp samplerCube s{u};\n");
        }
        fs += "out vec4 o;\nvoid main() {\n  vec3 d = vec3(0.3, 0.5, 0.7);\n  o = v_c";
        for u in 0..FS_CUBES {
            fs += &format!(" + texture(s{u}, d)");
        }
        fs += ";\n}\n";
        let prog = link(vs, &fs);
        warm_up(prog, &names, |u| format!("s{u}"));
        /* twice: the second draw finds the first one's kick completed */
        for pass in 0..2 {
            let r = draw(prog, FS_CUBES + 1, |u| format!("s{u}"));
            assert_eq!(r.refused, 0, "pass {pass}: the draw is recorded, not refused");
            assert_eq!((r.allocated, r.freed), (0, 0), "pass {pass}: no pool allocation or free: no tiled copy");
            assert_eq!(r.cpu_bytes, 0, "pass {pass}: no CPU tile pass over the carve-out: no tiled copy");
            let vs_base = r.stream.iter().rev().find(|(reg, _)| *reg == GC_VS_SAMPLER_BASE).map(|w| w.1);
            assert_eq!(vs_base, Some(FS_CUBES), "pass {pass}: the vertex stage's slots follow the fragment's");
            /* unit u holds cube u: the fragment stage's in slots 0-15, the
             * vertex stage's (unit 16) in its first slot, 16 */
            for (slot, base) in bases.iter().enumerate() {
                let slot = slot as u32;
                let d =
                    descriptor(&r.stream, slot).unwrap_or_else(|| panic!("pass {pass}: a descriptor in slot {slot}"));
                assert_owned_cube(&format!("pass {pass} slot {slot} (cube {slot})"), &d, &layout, *base);
            }
        }
    });
}

/* ---- (b) texture.units.all_units.only_cube.4 --------------------------------- */

/* de::Random and deUint32Hash (VK-GL-CTS 93bca01, framework/delibs), as
 * tests/v3d_units_cube_mem.rs replays them */

/// `deUint32Hash` (deInt32.h `deInt32Hash`): the cases' seeds.
fn de_hash(a: u32) -> u32 {
    let mut k = a;
    k = (k ^ 61) ^ (k >> 16);
    k = k.wrapping_add(k << 3);
    k ^= k >> 4;
    k = k.wrapping_mul(0x27d4_eb2d);
    k ^ (k >> 15)
}

/// `de::Random` (deRandom.c, deRandom.hpp): xorshift128.
struct Rnd {
    x: u32,
    y: u32,
    z: u32,
    w: u32,
}

impl Rnd {
    fn new(seed: u32) -> Rnd {
        Rnd {
            x: (seed as i32).wrapping_neg() as u32 ^ 123_456_789,
            y: 362_436_069u32.wrapping_mul(seed),
            z: 521_288_629 ^ (seed >> 7),
            w: 88_675_123 ^ (seed << 3),
        }
    }

    fn u32(&mut self) -> u32 {
        let w = self.w;
        let t = self.x ^ (self.x << 11);
        self.x = self.y;
        self.y = self.z;
        self.z = w;
        self.w = (w ^ (w >> 19)) ^ (t ^ (t >> 8));
        self.w
    }

    fn float(&mut self) -> f32 {
        (self.u32() & 0x0fff_ffff) as f32 / (0x0fff_ffffu32 + 1) as f32
    }

    /// `getInt(min, max)`, both inclusive.
    fn int(&mut self, min: i32, max: i32) -> i32 {
        min + (self.u32() % ((max as u32).wrapping_sub(min as u32) + 1)) as i32
    }

    /// `shuffle`: Fisher-Yates from the back, `j = getInt(0, i)`.
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.int(0, i as i32) as usize;
            v.swap(i, j);
        }
    }
}

/* es3fTextureUnitTests.cpp */

/// s_testSizedInternalFormats in order, each with its transfer format and
/// type (glu::getTransferFormat), its client bytes a texel, whether
/// glu::isGLInternalColorFormatFilterable holds, and its sampler prefix.
#[rustfmt::skip]
const FORMATS: [(GLenum, GLenum, GLenum, usize, bool, &str); 49] = [
    (GL_RGBA32F, GL_RGBA, GL_FLOAT, 16, false, ""),
    (GL_RGBA32I, GL_RGBA_INTEGER, GL_INT, 16, false, "i"),
    (GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, 16, false, "u"),
    (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, 8, true, ""),
    (GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT, 8, false, "i"),
    (GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT, 8, false, "u"),
    (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4, true, ""),
    (GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, 4, false, "i"),
    (GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, 4, false, "u"),
    (GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, 4, true, ""),
    (GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, 4, true, ""),
    (GL_RGB10_A2UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT_2_10_10_10_REV, 4, false, "u"),
    (GL_RGBA4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, 2, true, ""),
    (GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1, 2, true, ""),
    (GL_RGBA8_SNORM, GL_RGBA, GL_BYTE, 4, true, ""),
    (GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE, 3, true, ""),
    (GL_RGB565, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, 2, true, ""),
    (GL_R11F_G11F_B10F, GL_RGB, GL_UNSIGNED_INT_10F_11F_11F_REV, 4, true, ""),
    (GL_RGB32F, GL_RGB, GL_FLOAT, 12, false, ""),
    (GL_RGB32I, GL_RGB_INTEGER, GL_INT, 12, false, "i"),
    (GL_RGB32UI, GL_RGB_INTEGER, GL_UNSIGNED_INT, 12, false, "u"),
    (GL_RGB16F, GL_RGB, GL_HALF_FLOAT, 6, true, ""),
    (GL_RGB16I, GL_RGB_INTEGER, GL_SHORT, 6, false, "i"),
    (GL_RGB16UI, GL_RGB_INTEGER, GL_UNSIGNED_SHORT, 6, false, "u"),
    (GL_RGB8_SNORM, GL_RGB, GL_BYTE, 3, true, ""),
    (GL_RGB8I, GL_RGB_INTEGER, GL_BYTE, 3, false, "i"),
    (GL_RGB8UI, GL_RGB_INTEGER, GL_UNSIGNED_BYTE, 3, false, "u"),
    (GL_SRGB8, GL_RGB, GL_UNSIGNED_BYTE, 3, true, ""),
    (GL_RGB9_E5, GL_RGB, GL_UNSIGNED_INT_5_9_9_9_REV, 4, true, ""),
    (GL_RG32F, GL_RG, GL_FLOAT, 8, false, ""),
    (GL_RG32I, GL_RG_INTEGER, GL_INT, 8, false, "i"),
    (GL_RG32UI, GL_RG_INTEGER, GL_UNSIGNED_INT, 8, false, "u"),
    (GL_RG16F, GL_RG, GL_HALF_FLOAT, 4, true, ""),
    (GL_RG16I, GL_RG_INTEGER, GL_SHORT, 4, false, "i"),
    (GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT, 4, false, "u"),
    (GL_RG8, GL_RG, GL_UNSIGNED_BYTE, 2, true, ""),
    (GL_RG8I, GL_RG_INTEGER, GL_BYTE, 2, false, "i"),
    (GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE, 2, false, "u"),
    (GL_RG8_SNORM, GL_RG, GL_BYTE, 2, true, ""),
    (GL_R32F, GL_RED, GL_FLOAT, 4, false, ""),
    (GL_R32I, GL_RED_INTEGER, GL_INT, 4, false, "i"),
    (GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, 4, false, "u"),
    (GL_R16F, GL_RED, GL_HALF_FLOAT, 2, true, ""),
    (GL_R16I, GL_RED_INTEGER, GL_SHORT, 2, false, "i"),
    (GL_R16UI, GL_RED_INTEGER, GL_UNSIGNED_SHORT, 2, false, "u"),
    (GL_R8, GL_RED, GL_UNSIGNED_BYTE, 1, true, ""),
    (GL_R8I, GL_RED_INTEGER, GL_BYTE, 1, false, "i"),
    (GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE, 1, false, "u"),
    (GL_R8_SNORM, GL_RED, GL_BYTE, 1, true, ""),
];

const WRAPS: [GLenum; 3] = [GL_CLAMP_TO_EDGE, GL_REPEAT, GL_MIRRORED_REPEAT];
const MIN_FILTERS: [GLenum; 6] = [
    GL_NEAREST,
    GL_LINEAR,
    GL_NEAREST_MIPMAP_NEAREST,
    GL_LINEAR_MIPMAP_NEAREST,
    GL_NEAREST_MIPMAP_LINEAR,
    GL_LINEAR_MIPMAP_LINEAR,
];
/// s_testNearestMinFilters: a mipmapped texture that is not filterable.
const NEAREST_MIN_FILTERS: [GLenum; 2] = [GL_NEAREST, GL_NEAREST_MIPMAP_NEAREST];
const MAG_FILTERS: [GLenum; 2] = [GL_NEAREST, GL_LINEAR];

/// One cube of the case: its format (a row of `FORMATS`), wraps and filters.
#[derive(Clone, Copy, Debug)]
struct Cube {
    format: usize,
    wrap: [GLenum; 3],
    min: GLenum,
    mag: GLenum,
}

/// TextureUnitCase::init of an only_cube case over `units` units, the
/// case's index `idx` in its group: the cubes, and each unit's cube.
fn plan(units: usize, idx: u32) -> (Vec<Cube>, Vec<usize>) {
    let mut rnd = Rnd::new(de_hash(idx));
    let n = units as i32;
    let num = if rnd.float() < 0.7 { n } else { rnd.int((n - 2).max(1), n) } as usize;
    let mut cubes = Vec::new();
    for _ in 0..num {
        let format = rnd.int(0, FORMATS.len() as i32 - 1) as usize;
        let wrap = [0; 3].map(|_| WRAPS[rnd.int(0, 2) as usize]);
        let filterable = FORMATS[format].4;
        /* every size is a power of two: always mipmapped */
        let mag = if filterable { MAG_FILTERS[rnd.int(0, 1) as usize] } else { GL_NEAREST };
        let min =
            if filterable { MIN_FILTERS[rnd.int(0, 5) as usize] } else { NEAREST_MIN_FILTERS[rnd.int(0, 1) as usize] };
        /* the grid colour, once a face */
        for _ in 0..6 {
            let _rgb = rnd.u32() & 0x00ff_ffff;
        }
        cubes.push(Cube { format, wrap, min, mag });
    }
    let mut unit_tex: Vec<usize> = (0..num).collect();
    while unit_tex.len() < units {
        unit_tex.push(rnd.int(0, num as i32 - 1) as usize);
    }
    rnd.shuffle(&mut unit_tex);
    (cubes, unit_tex)
}

/// The case's cubes: 256x256, every level (es3fTextureUnitTests.cpp's
/// TEXTURE_CUBE_SIZE).
const B_SIZE: u32 = 256;
const B_LEVELS: u32 = 9;
/// The X2's GPU carve-out, which holds every heap
/// (armadillo_x2_mimx8ml8_a53.conf).
const X2_POOL: u64 = 128 << 20;

#[test]
fn all_units_only_cube_4_lives_in_its_owned_layouts_and_in_the_x2_pool() {
    on_gc7000(|| {
        let units = geti(GL_MAX_TEXTURE_IMAGE_UNITS) as usize;
        let (cubes, unit_tex) = plan(units, 4);
        let ctx = with_platform(|p| p.live);
        let data = vec![0x3cu8; (B_SIZE * B_SIZE * 16) as usize];
        let mut names = vec![0u32; cubes.len()];
        // SAFETY: one out array of that length.
        unsafe { glGenTextures(names.len() as GLsizei, names.as_mut_ptr()) };
        let mut bases: Vec<Option<(u64, Layout)>> = vec![None; cubes.len()];
        for (u, &c) in unit_tex.iter().enumerate() {
            // SAFETY: plain GL calls.
            unsafe {
                glActiveTexture(GL_TEXTURE0 + u as GLenum);
                glBindTexture(GL_TEXTURE_CUBE_MAP, names[c]);
            }
            if bases[c].is_some() {
                continue;
            }
            let cube = cubes[c];
            let (internal, format, type_, _, _, _) = FORMATS[cube.format];
            let before = allocations();
            // SAFETY: plain GL calls.
            unsafe {
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, cube.wrap[0] as GLint);
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_T, cube.wrap[1] as GLint);
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, cube.min as GLint);
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, cube.mag as GLint);
            }
            upload_cube(B_SIZE, B_LEVELS, (internal, format, type_), &data);
            no_error(&format!("cube {c} (0x{internal:x})"));
            let layout =
                owned::owned_layout(Kind::Cube, storage_bpp(internal), B_SIZE, B_SIZE, 1, B_LEVELS as u8, owned::PAD_X)
                    .expect("a layout");
            let new: Vec<(u64, usize)> = allocations().into_iter().filter(|(g, _)| !before.contains_key(g)).collect();
            assert_eq!(
                new.iter().map(|a| a.1).collect::<Vec<_>>(),
                [layout.bytes as usize],
                "cube {c} (0x{internal:x}): one allocation, of its owned layout's bytes"
            );
            bases[c] = Some((new[0].0, layout));
        }
        let bases: Vec<(u64, Layout)> = bases.into_iter().map(|b| b.expect("every cube is bound to a unit")).collect();
        let owned_bytes: u64 = bases.iter().map(|(_, l)| u64::from(l.bytes)).sum();
        let live = with_platform(|p| p.live);
        assert_eq!(live, ctx + owned_bytes, "the live pool: the context's bytes and every cube's owned layout");
        assert!(live < X2_POOL, "{live} bytes live: in the X2's {X2_POOL}-byte pool");

        let vs = "#version 300 es\nin highp vec4 a_position;\nout highp vec2 v_coord;\n\
                  void main() { gl_Position = a_position; v_coord = a_position.xy * 0.5 + 0.5; }\n";
        let mut fs =
            String::from("#version 300 es\nin highp vec2 v_coord;\nlayout(location = 0) out mediump vec4 o_color;\n");
        let mut body = String::from("void main() {\n  highp vec4 c = vec4(0.0);\n");
        for (u, &c) in unit_tex.iter().enumerate() {
            fs += &format!("uniform highp {}samplerCube u_sampler{u};\n", FORMATS[cubes[c].format].5);
            body += &format!("  c += vec4(texture(u_sampler{u}, vec3(v_coord * 2.0 - 1.0, 1.0)));\n");
        }
        fs += &body;
        fs += "  o_color = c;\n}\n";
        let prog = link(vs, &fs);
        let units_bound: Vec<(GLenum, GLuint)> = unit_tex.iter().map(|&c| (GL_TEXTURE_CUBE_MAP, names[c])).collect();
        warm_up(prog, &units_bound, |u| format!("u_sampler{u}"));
        /* The first draw with the cubes bound may upload a shader variant
         * for their formats (integer samplers, the 128-bit textures' two
         * planes): code, in the shader heap. Nothing in the data heap, where
         * a copy would be; the second draw allocates nothing at all. */
        let before_draws = with_platform(|p| p.live);
        let mut shader_bytes = 0;
        for pass in 0..2 {
            let live0 = with_platform(|p| p.live);
            let r = draw(prog, units as u32, |u| format!("u_sampler{u}"));
            assert_eq!(r.refused, 0, "pass {pass}: the draw is recorded, not refused");
            assert_eq!(
                (r.data_allocated, r.freed),
                (0, 0),
                "pass {pass}: no data-heap allocation, no free: no tiled copy"
            );
            if pass == 1 {
                assert_eq!(r.allocated, 0, "pass {pass}: no pool allocation at all");
            }
            assert_eq!(r.cpu_bytes, 0, "pass {pass}: no CPU tile pass over the carve-out: no tiled copy");
            for (u, &c) in unit_tex.iter().enumerate() {
                let d =
                    descriptor(&r.stream, u as u32).unwrap_or_else(|| panic!("pass {pass}: a descriptor in slot {u}"));
                let (base, layout) = &bases[c];
                assert_owned_cube(&format!("pass {pass} slot {u} (cube {c})"), &d, layout, *base);
            }
            shader_bytes += with_platform(|p| p.live) - live0;
        }
        let (live_after, peak) = with_platform(|p| (p.live, p.peak));
        assert_eq!(live_after, before_draws + shader_bytes, "the draws add shader code, no texel bytes");
        assert!(peak < X2_POOL, "the case's high-water, {peak} bytes, is in the X2's {X2_POOL}-byte pool");
    });
}

/// Bytes a texel of the storage the GL core gives the case's formats on the
/// GC7000 (the formats only_cube.4 draws; another is not this case's).
fn storage_bpp(internal: GLenum) -> u32 {
    match internal {
        GL_R16I => 2,
        GL_R8 | GL_RG8 | GL_RGB8 | GL_RGB565 | GL_RGBA4 | GL_R32I | GL_R32UI => 4,
        GL_RGB16F | GL_RGBA16UI => 8,
        GL_RGB32I | GL_RGB32UI => 16,
        _ => panic!("0x{internal:x} is not one of only_cube.4's formats"),
    }
}
