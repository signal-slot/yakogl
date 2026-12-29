// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2), HOST-ONLY: the level
//! addresses (LOD_ADDR) of a mipmapped 3D texture are those of its owned
//! tiled storage.
//!
//! A mipmapped 3D texture is one TILED resource the back end owns
//! (`vivante::owned`, switched on here as tests/gc_tiled_storage_*.rs do).
//! Level `l` holds `max(depth >> l, 1)` slices of `layer_stride` bytes each
//! and starts on 64 bytes; `owned::layout_of(GLES_TEXTYPE_3D, ..)` says
//! where, and the descriptor's LOD_ADDR(l) is that offset from the base
//! (Mesa etnaviv_texture_desc.c:205). The old twin's layout (4x4 padding,
//! Mesa's setup_miptree rule) no longer applies: the owned padding is 16.
//! What the test is for stays: every level's base address in the
//! descriptor is right, level 2 and up included (the trace of
//! tools/cts/x2-gles3-families/gc-units-3d.txt and texture.mipmap.3d), and
//! the first texel of every slice of every level sits where the texture unit
//! fetches it.
//!
//! The twin-only test (`volume_tiled_layout`) is gone with the twin's
//! layout; `layout_of` replaces it. No GPU runs (the stand-in OSAL of
//! tests/es3_wide128_layers_gc.rs). Not in a `report-es2` build (no 3D
//! textures in ES 2.0).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_tex3d_lod_addr_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_R8UI, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_3D};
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
use yakogl::vivante::owned::{self, Layout};
use yakogl::vivante::regs::*;

fn level_dims(w: u32, h: u32, l: u32) -> (u32, u32) {
    ((w >> l).max(1), (h >> l).max(1))
}

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_reuse.rs) ---------------- */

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

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The words of slot `slot`'s descriptor in the last kick, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

/// One quad sampling unit 0 with program `p`: the last kick's writes.
fn draw(p: GLuint) -> Vec<(u32, u32)> {
    let kicks0 = with_platform(|p| p.kicks.len());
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
    let stream = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "the quad produced no kick");
        p.kicks.last().cloned().unwrap()
    });
    writes(&stream)
}
/* ---- Mesa's volume layout ------------------------------------------------ */

/// One 3D texture of the test: its size, level count, GL internal format,
/// format, type and bytes a texel.
struct Volume {
    name: &'static str,
    w: u32,
    h: u32,
    d: u32,
    levels: u32,
    texfmt: u8,
    ifmt: GLenum,
    fmt: GLenum,
    ty: GLenum,
    bpp: u32,
    sampler: &'static str,
}

const VOLUMES: [Volume; 3] = [
    /* dEQP texture.units' 3D textures: 32x32x32 with a full chain */
    Volume {
        name: "32x32x32 RGBA8",
        w: 32,
        h: 32,
        d: 32,
        levels: 6,
        texfmt: GLES_TEXFMT_RGBA8,
        ifmt: GL_RGBA8,
        fmt: GL_RGBA,
        ty: GL_UNSIGNED_BYTE,
        bpp: 4,
        sampler: "sampler3D",
    },
    /* slices below 64 bytes: Mesa aligns each slice's share to 64 */
    Volume {
        name: "8x8x8 R8UI",
        w: 8,
        h: 8,
        d: 8,
        levels: 4,
        texfmt: GLES_TEXFMT_R8UI,
        ifmt: GL_R8UI,
        fmt: GL_RED_INTEGER,
        ty: GL_UNSIGNED_BYTE,
        bpp: 1,
        sampler: "usampler3D",
    },
    /* deeper than wide: the chain goes on past 1x1 (chain_levels_3d) */
    Volume {
        name: "4x4x16 RGBA8",
        w: 4,
        h: 4,
        d: 16,
        levels: 5,
        texfmt: GLES_TEXFMT_RGBA8,
        ifmt: GL_RGBA8,
        fmt: GL_RGBA,
        ty: GL_UNSIGNED_BYTE,
        bpp: 4,
        sampler: "sampler3D",
    },
];

/// The owned layout of the volume: the question the GL core asks.
fn owned_layout(v: &Volume) -> Layout {
    owned::layout_of(GLES_TEXTYPE_3D, v.texfmt, v.w, v.h, v.d, v.levels as u8)
        .unwrap_or_else(|| panic!("{}: not owned", v.name))
}

/// The bytes of texel (level, slice): one value per pair, all channels.
fn texel(level: u32, slice: u32, bpp: u32) -> Vec<u8> {
    (0..bpp).map(|c| (level * 41 + slice * 7 + c * 3 + 1) as u8).collect()
}

fn upload(v: &Volume) {
    // SAFETY: plain GL calls; each image holds the texels of the level it names.
    unsafe {
        let mut t: GLuint = 0;
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_3D, t);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        let layout = owned_layout(v);
        for l in 0..v.levels {
            let d = layout.level[l as usize].layers;
            let (lw, lh) = level_dims(v.w, v.h, l);
            let mut img = Vec::new();
            for k in 0..d {
                for _ in 0..lw * lh {
                    img.extend(texel(l, k, v.bpp));
                }
            }
            glTexImage3D(
                GL_TEXTURE_3D,
                l as GLint,
                v.ifmt as GLint,
                lw as GLsizei,
                lh as GLsizei,
                d as GLsizei,
                0,
                v.fmt,
                v.ty,
                img.as_ptr().cast(),
            );
        }
    }
    no_error("upload");
}

/// A program sampling unit 0 with `ty` (`sampler3D` or `usampler3D`).
fn program(ty: &str) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nprecision highp {ty};\nuniform {ty} s;\nout vec4 o;\nvoid main() {{ o = vec4(texture(s, vec3(0.5))); }}\n"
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

/// The descriptor of one draw of `v`.
fn draw_descriptor(v: &Volume) -> Vec<u32> {
    upload(v);
    let stream = draw(program(v.sampler));
    descriptor(&stream, 0).unwrap_or_else(|| panic!("{}: no descriptor in slot 0", v.name))
}

/* ---- the tests ----------------------------------------------------------- */

/// The owned layout of a volume: `max(depth >> l, 1)` slices a level, every
/// level on 64 bytes, in order and without overlap, and nothing past the chain.
#[test]
fn the_owned_volume_layout_is_consistent() {
    for v in &VOLUMES {
        let lay = owned_layout(v);
        assert_eq!(u32::from(lay.levels), v.levels, "{}: levels", v.name);
        let mut end = 0u32;
        for l in 0..v.levels {
            let lv = &lay.level[l as usize];
            assert_eq!(lv.layers, (v.d >> l).max(1), "{}: level {l} depth", v.name);
            assert_eq!(u64::from(lv.off) % owned::LEVEL_ALIGN, 0, "{}: level {l} on 64 bytes", v.name);
            assert!(lv.off >= end, "{}: level {l} overlaps the one before", v.name);
            assert_eq!(lv.padded_width, (lv.width + 15) & !15, "{}: level {l} padded to 16", v.name);
            end = lv.off + lv.layer_stride * lv.layers;
        }
        assert!(end <= lay.bytes, "{}: the storage holds the last level", v.name);
        assert!(lay.level[v.levels as usize..].iter().all(|l| l.off == 0), "{}: no level past the chain", v.name);
    }
}

/// Through the GL API: the descriptor's sixteen level addresses are Mesa's
/// offsets from LOD_ADDR(0), level 2 and up included, and the first texel
/// of every slice of every level sits where the texture unit fetches it.
#[test]
fn a_mipmapped_3d_texture_has_its_owned_level_addresses() {
    for v in &VOLUMES {
        on_gc7000(|| {
            let lay = owned_layout(v);
            let d = draw_descriptor(v);
            let what = v.name;
            assert_eq!(
                d[GC_TEXDESC_CONFIG0 as usize / 4] & texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                "{what}: sampled from its tiled storage"
            );
            assert_eq!(
                d[GC_TEXDESC_SLICE as usize / 4],
                lay.level[0].layer_stride,
                "{what}: SLICE is level 0's layer stride"
            );
            let a0 = d[texdesc_lod_addr(0) as usize / 4];
            for l in 0..v.levels {
                let lv = &lay.level[l as usize];
                let a = d[texdesc_lod_addr(l) as usize / 4];
                assert_eq!(a - a0, lv.off, "{what}: LOD_ADDR({l}) is the layout's level offset");
                for k in 0..lv.layers {
                    let got = read_gpu(u64::from(a + k * lv.layer_stride), v.bpp as usize);
                    assert_eq!(got, texel(l, k, v.bpp), "{what}: level {l} slice {k}: its first texel");
                }
            }
        });
    }
}
