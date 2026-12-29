// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2), HOST-ONLY: a 128-bit
//! 3D texture (GL_RGBA32F, GL_RGBA32UI, GL_RGBA32I) places its levels and
//! its second plane by Mesa's volume rule.
//!
//! A 128-bit texture is sampled as two G32R32 planes (R,G and B,A) from its
//! owned 4x4-tiled storage (src/vivante/owned.rs, wide_target.rs). Mesa 26.2.1
//! etnaviv sizes a level of such a resource in setup_miptree
//! (etnaviv_resource.c:311-346) on the 64-bit twin's layer_stride_l, twice
//! (`mip->size *= 2`), with `depth_l = u_minify(depth0, l)` slices for a 3D
//! resource; the next level starts `align(2 * layer_stride_l, 64) * depth_l`
//! bytes on, and the companion descriptor's LOD_ADDR(l) is the level plus
//! `etna_resource_level_second_plane_offset` = `size * depth / 2` =
//! `layer_stride_l * depth_l` (etnaviv_resource.h:91-94,
//! etnaviv_texture_desc.c:404-411). The copy used to keep the level-0 depth
//! at every level of a 128-bit volume, so level 1 and up of plane 1, and
//! level 2 and up of both planes, were not where Mesa puts them.
//!
//! The expected offsets come from Mesa's rule alone, here. The host does not
//! render, so "sampling" is reading what the texture unit fetches: every
//! texel of every slice of every level, in both planes, at LOD_ADDR(l) +
//! k * layer_stride_l, 4x4-tiled, must be the texel uploaded there.
//!
//! No GPU runs (the stand-in OSAL of tests/es3_tex3d_lod_addr_gc.rs). Not in
//! a `report-es2` build (no 3D textures and no 128-bit formats in ES 2.0).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_tex3d_wide128_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA32I, GLES_TEXFMT_RGBA32UI, GLES_TEXTYPE_3D};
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
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;

fn align16(v: u32) -> u32 {
    (v + 15) & !15
}

fn align4(v: u32) -> u32 {
    (v + 3) & !3
}

fn level_dims(w: u32, h: u32, l: u32) -> (u32, u32) {
    ((w >> l).max(1), (h >> l).max(1))
}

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
        /* owned tiled storage, before any texture has storage */
        yakogl::vivante::owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
        yakogl::vivante::owned::set_enabled(false);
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

/* ---- Mesa's 128-bit volume layout --------------------------------------- */

/// One 128-bit 3D texture of the test.
struct Volume {
    name: &'static str,
    w: u32,
    h: u32,
    d: u32,
    levels: u32,
    class: u8,
    ifmt: GLenum,
    fmt: GLenum,
    ty: GLenum,
    sampler: &'static str,
}

const VOLUMES: [Volume; 3] = [
    /* a full chain, the depth halving with the face */
    Volume {
        name: "8x8x8 RGBA32F",
        w: 8,
        h: 8,
        d: 8,
        levels: 4,
        class: GLES_TEXFMT_RGBA32F,
        ifmt: GL_RGBA32F,
        fmt: GL_RGBA,
        ty: GL_FLOAT,
        sampler: "sampler3D",
    },
    /* deeper than wide: the chain goes on past 1x1 */
    Volume {
        name: "4x4x16 RGBA32UI",
        w: 4,
        h: 4,
        d: 16,
        levels: 5,
        class: GLES_TEXFMT_RGBA32UI,
        ifmt: GL_RGBA32UI,
        fmt: GL_RGBA_INTEGER,
        ty: GL_UNSIGNED_INT,
        sampler: "usampler3D",
    },
    /* NPOT and an odd depth: padded tiles, u_minify of 5 is 2, then 1 */
    Volume {
        name: "6x5x5 RGBA32I",
        w: 6,
        h: 5,
        d: 5,
        levels: 3,
        class: GLES_TEXFMT_RGBA32I,
        ifmt: GL_RGBA32I,
        fmt: GL_RGBA_INTEGER,
        ty: GL_INT,
        sampler: "isampler3D",
    },
];

/// A plane's texel: G32R32, 8 bytes.
const PLANE_BPP: u32 = 8;

/// Mesa's setup_miptree for a 128-bit PIPE_TEXTURE_3D (array_size 1) with the
/// owned layout's 16-texel row padding: (offset, layer_stride, depth) of every level, layer_stride being
/// one plane's slice (the G32R32 twin's).
fn mesa_levels(v: &Volume) -> Vec<(u32, u32, u32)> {
    let (mut w, mut h, mut d) = (v.w, v.h, v.d);
    let mut size = 0u32;
    let mut out = Vec::new();
    for _ in 0..v.levels {
        let layer_stride = align16(w) * PLANE_BPP * align4(h);
        out.push((size, layer_stride, d));
        /* mip->size = layer_stride * 2 (format_is_128bit);
         * size += align(mip->size, 64) * depth */
        size += (2 * layer_stride).next_multiple_of(64) * d;
        w = (w >> 1).max(1);
        h = (h >> 1).max(1);
        d = (d >> 1).max(1);
    }
    out
}

/// etna_resource_level_second_plane_offset: `size * depth / 2`.
fn mesa_second_plane(layer_stride: u32, depth: u32) -> u32 {
    (2 * layer_stride * depth) / 2
}

/// The four words of texel (x, y) of slice `k` of level `l`: distinct for
/// every position, a finite float for RGBA32F.
fn texel(float: bool, l: u32, k: u32, x: u32, y: u32) -> [u32; 4] {
    let mut out = [0u32; 4];
    for (c, o) in out.iter_mut().enumerate() {
        let h = (l + 1).wrapping_mul(0x9e37_79b1)
            ^ (k + 1).wrapping_mul(0x85eb_ca6b)
            ^ (y * 64 + x + 1).wrapping_mul(0xc2b2_ae35)
            ^ (c as u32 + 1).wrapping_mul(0x27d4_eb2f);
        *o = if float { 0x3f80_0000 | (h & 0x007f_ffff) } else { h };
    }
    out
}

fn upload(v: &Volume) {
    let float = v.class == GLES_TEXFMT_RGBA32F;
    // SAFETY: plain GL calls; each image holds the texels of the level it names.
    unsafe {
        let mut t: GLuint = 0;
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_3D, t);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        for (l, (_, _, d)) in mesa_levels(v).into_iter().enumerate() {
            let l = l as u32;
            let (lw, lh) = level_dims(v.w, v.h, l);
            let mut img = Vec::new();
            for k in 0..d {
                for y in 0..lh {
                    for x in 0..lw {
                        img.extend(texel(float, l, k, x, y).iter().flat_map(|w| w.to_le_bytes()));
                    }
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

/// A program sampling unit 0 with `ty` (`sampler3D`, `usampler3D`, ...).
fn program(ty: &str) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp {ty};\nuniform {ty} s;\nout vec4 o;\nvoid main() {{ o = vec4(texture(s, vec3(0.5))); }}\n"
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

/* ---- the tests ----------------------------------------------------------- */

/// The copy's layout and the second plane's offset are Mesa's rule, level by
/// level, from the public functions alone.
#[test]
fn the_128_bit_volume_layout_is_mesas() {
    for v in &VOLUMES {
        let lay = owned::layout_of(GLES_TEXTYPE_3D, v.class, v.w, v.h, v.d, v.levels as u8).expect("an owned volume");
        let mesa = mesa_levels(v);
        for (l, &(o, s, d)) in mesa.iter().enumerate() {
            let lv = lay.level[l];
            assert_eq!(lv.off, o, "{}: level {l}", v.name);
            assert_eq!(lv.layer_stride, s, "{}: level {l}: a plane's slice", v.name);
            assert_eq!(lv.layers, d, "{}: level {l}: depth", v.name);
            assert_eq!(lv.off as usize % GC_TEXDESC_LOD_ALIGN, 0, "{}: level {l} on 64 bytes", v.name);
            assert_eq!(
                lay.second_plane_offset(l as u8),
                Some(mesa_second_plane(s, d)),
                "{}: level {l}: plane 1 after the level's {d} slices of plane 0",
                v.name
            );
        }
        let (o, s, d) = *mesa.last().unwrap();
        assert_eq!(lay.bytes, o + (2 * s).next_multiple_of(64) * d, "{}: the storage ends with the last level", v.name);
    }
    /* the 8x8x8 chain by number: slices of 1024, 512, 512, 512 plane bytes,
     * depths 8, 4, 2, 1 */
    let v = &VOLUMES[0];
    let lay = owned::layout_of(GLES_TEXTYPE_3D, v.class, v.w, v.h, v.d, v.levels as u8).expect("an owned volume");
    assert_eq!((0..4).map(|l| lay.level[l].off).collect::<Vec<_>>(), [0, 0x4000, 0x5000, 0x5800]);
    assert_eq!((0..4).map(|l| lay.second_plane_offset(l).unwrap()).collect::<Vec<_>>(), [0x2000, 0x800, 0x400, 0x200]);
}

/// Through the GL API: both descriptors' level addresses are Mesa's, plane 1
/// `layer_stride_l * depth_l` after plane 0 at every level, and every texel
/// of every slice of every level sits in both planes where the texture unit
/// fetches it.
#[test]
fn a_mipmapped_128_bit_3d_texture_has_mesas_plane_addresses() {
    for v in &VOLUMES {
        on_gc7000(|| {
            upload(v);
            let stream = draw(program(v.sampler));
            let what = v.name;
            let d0 = descriptor(&stream, 0).unwrap_or_else(|| panic!("{what}: no descriptor in slot 0"));
            let d1 = descriptor(&stream, 1).unwrap_or_else(|| panic!("{what}: no companion descriptor in slot 1"));
            let float = v.class == GLES_TEXFMT_RGBA32F;
            for (p, d) in [&d0, &d1].into_iter().enumerate() {
                assert_eq!(
                    d[GC_TEXDESC_CONFIG0 as usize / 4] & texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                    texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                    "{what}: plane {p}: sampled from the owned tiled storage"
                );
                assert_eq!(
                    d[GC_TEXDESC_SLICE as usize / 4],
                    mesa_levels(v)[0].1,
                    "{what}: plane {p}: SLICE is level 0's plane slice"
                );
                assert_eq!(d[GC_TEXDESC_3D_CONFIG as usize / 4], texdesc_3d_depth(v.d), "{what}: plane {p}: depth");
            }
            let base = d0[texdesc_lod_addr(0) as usize / 4];
            for (l, (o, s, depth)) in mesa_levels(v).into_iter().enumerate() {
                let l = l as u32;
                let a0 = d0[texdesc_lod_addr(l) as usize / 4];
                let a1 = d1[texdesc_lod_addr(l) as usize / 4];
                assert_eq!(a0 - base, o, "{what}: LOD_ADDR({l}) is Mesa's level offset");
                assert_eq!(
                    a1 - a0,
                    mesa_second_plane(s, depth),
                    "{what}: level {l}: plane 1 at layer_stride * depth_l"
                );
                let (lw, lh) = level_dims(v.w, v.h, l);
                let tw = align16(lw);
                for k in 0..depth {
                    let p0 = words_at(u64::from(a0 + k * s), s as usize / 4);
                    let p1 = words_at(u64::from(a1 + k * s), s as usize / 4);
                    for y in 0..lh {
                        for x in 0..lw {
                            let i = (((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) as usize * 2;
                            let want = texel(float, l, k, x, y);
                            assert_eq!([p0[i], p0[i + 1]], want[..2], "{what}: level {l} slice {k} ({x}, {y}): R,G");
                            assert_eq!([p1[i], p1[i + 1]], want[2..], "{what}: level {l} slice {k} ({x}, {y}): B,A");
                        }
                    }
                }
            }
        });
    }
}
