// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a depth texture is sampled from its
//! owned SUPER_TILED D24S8 storage, with and without
//! GL_TEXTURE_COMPARE_MODE, as Mesa's etnaviv samples a depth resource
//! (issue #24, item depth-owned-sample, docs/notes/gc-tiled-storage.md).
//!
//! The GL core binds a depth texture as `GLES_TEXBIND_OWNED_DEPTH` with its
//! R32F format over storage laid out by `owned::layout_of(.., GLES_TEXFMT_D24S8,
//! ..)`. For a 2D texture, a cube and a 2D array, each with a plain and a
//! shadow sampler, this file draws one quad that samples it, decodes the
//! kick stream, and checks that slot 0's descriptor
//!
//! - names TEXTURE_FORMAT_D24X8 (no FORMAT_EXT), TILED addressing and
//!   HALIGN SUPER_TILED (Mesa's halign of a super-tiled resource);
//! - has LINEAR_STRIDE and SLICE of level 0 of the depth layout, and every
//!   level's address inside the texture's own allocation, at the layout's
//!   offset;
//! - is read under SAMP_CTRL0's COMPARE_ENABLE and the function exactly when
//!   a fixed-point depth texture is compared, and without it for a
//!   DEPTH_COMPONENT32F one (its shadow look-ups compare in the shader,
//!   `vivante::texture::float_depth_compare`);
//!
//! and that no copy was made: no other
//! allocation holds the storage's first D24S8 words or the R32F texels, and
//! the storage is unchanged by the draw.
//!
//! The 64x64 GL_DEPTH_COMPONENT texture of `tools/vivante/testdata/
//! depth-view.golden` (Mesa 26.2.1 etnaviv sampling glmark2 shadow's depth
//! texture) has Mesa's descriptor words but
//! for its address and ASTC0: our owned depth texture is that resource.
//!
//! A depth texture a draw rendered into is followed too (glmark2 shadow's
//! shape, a depth pass and then a draw that samples its depth):
//!
//! - the depth pass draws SUPER_TILED into the texture's own storage and the
//!   sampling draw's descriptor names that very surface;
//! - the storage of a texture deleted while the kick that samples it is
//!   recorded or in flight is freed once, and what the back end tells the
//!   OSAL by then makes it hold the memory until that kick completed;
//! - a context in the slot of a destroyed one inherits none of its
//!   render-into marks (#25433).
//!
//! The host OSAL runs no GPU; the pictures are the board's to say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_depth_sample
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_D24S8, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::depth_sample::GC_TEX_FORMAT_D24X8;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs) ------------ */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    /// The last fence handed out; `kicks[f - 1]` is fence `f`'s stream.
    fence: i64,
    /// The last fence a wait completed.
    done: i64,
    /// Kicks complete only when waited for (otherwise as they are submitted).
    slow: bool,
    /// The waits for a fence that had not completed.
    waits: usize,
    /// The back end records a frame (OSAL_QUERY_GC_FRAME_OPEN).
    frame_open: bool,
    /// Every free: the allocation, and the fence the board's OSAL holds it
    /// for (src/osal/gc_frees.h): the next kick's while a frame is recorded,
    /// else the last one submitted.
    frees: Vec<(u64, i64)>,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

impl Platform {
    fn completed(&self) -> i64 {
        if self.slow {
            self.done
        } else {
            self.fence
        }
    }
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
        let held_for = p.fence + i64::from(p.frame_open);
        p.frees.push((m.gpu, held_for));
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

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        if fence > p.completed() {
            p.waits += 1;
        }
        p.done = p.done.max(fence.min(p.fence));
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed())
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null() {
        // SAFETY: the back end passes a u32 (an in-parameter).
        let open = unsafe { *(out as *const u32) } != 0;
        with_platform(|p| p.frame_open = open);
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS {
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a
/// fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    rig(case);
}

/// [`on_gc7000`] for a caller that holds SERIAL.
fn rig(case: impl FnOnce()) {
    with_platform(|p| {
        p.slow = false;
        p.frame_open = false;
        p.frees.clear();
    });
    // SAFETY: the caller holds SERIAL; the tables are statics.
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
        /* leaked, not freed, as in gc_tiled_storage_upload.rs */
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

/// [`quad`], finished: the last kick's writes.
fn draw(sampler: &str, look: &str) -> Vec<(u32, u32)> {
    let kicks0 = with_platform(|p| p.kicks.len());
    quad(sampler, look);
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let stream = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "the quad produced no kick");
        p.kicks.last().cloned().unwrap()
    });
    writes(&stream)
}

/// Record one quad into the window whose fragment shader declares `sampler`
/// as `s` on unit 0 and writes `look` (a vec4).
fn quad(sampler: &str, look: &str) {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {sampler} s;\nout vec4 o;\nvoid main() {{ o = {look}; }}\n"
    );
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, 64, 64);
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
}

/// The words of slot `slot`'s descriptor in a kick's writes, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

fn word(d: &[u32], reg: u32) -> u32 {
    d[reg as usize / 4]
}

/// What the GL core holds for texture name `tex`: its storage (GPU address,
/// size) and its level offsets.
struct Storage {
    gpu: u64,
    size: usize,
    level_off: Vec<u32>,
}

fn storage(tex: GLuint) -> Storage {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Texture, tex).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    Storage { gpu: t.mem.gpu, size: t.mem.size, level_off: t.level_off.to_vec() }
}

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/* ---- the depth textures ------------------------------------------------- */

/// One depth texture of this file and the look-up that samples it.
#[derive(Clone, Copy, Debug)]
struct Case {
    target: GLenum,
    type_: u8,
    /// GL_DEPTH_COMPONENT24 (fixed point) or GL_DEPTH_COMPONENT32F.
    internal: GLenum,
    w: u32,
    h: u32,
    /// An array's layers; 1 otherwise (a cube's six faces are `images`).
    layers: u32,
    levels: u8,
    /// GL_COMPARE_REF_TO_TEXTURE with GL_LEQUAL.
    compare: bool,
    sampler: &'static str,
    look: &'static str,
}

impl Case {
    /// Images every level holds: six faces, the array's layers, or one.
    fn images(&self) -> u32 {
        match self.type_ {
            GLES_TEXTYPE_CUBE => 6,
            _ => self.layers,
        }
    }

    /// The back end's answer to the GL core about this depth texture.
    fn layout(&self) -> Layout {
        owned::layout_of(self.type_, GLES_TEXFMT_D24S8, self.w, self.h, self.images(), self.levels)
            .expect("a depth texture of this type is owned")
    }

    fn float(&self) -> bool {
        self.internal == GL_DEPTH_COMPONENT32F
    }
}

/// The depth of image `k` of level `l` at (x, y): a ramp inside (0, 1),
/// exact in f32 and in 24 bits.
fn depth(l: u32, k: u32, x: u32, y: u32) -> f32 {
    ((l * 8 + k) * 4096 + y * 64 + x + 1) as f32 / 262_144.0
}

/// Level `l`'s images, image after image, as GL takes them.
fn level_texels(c: &Case, l: u32) -> Vec<f32> {
    let (w, h) = ((c.w >> l).max(1), (c.h >> l).max(1));
    (0..c.images()).flat_map(|k| (0..h).flat_map(move |y| (0..w).map(move |x| depth(l, k, x, y)))).collect()
}

/// The GL texture of `c` on unit 0, every level uploaded through GL, NEAREST
/// filtered, clamped.
fn upload(c: &Case) -> GLuint {
    let mut tex = 0;
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(c.target, tex);
        for l in 0..u32::from(c.levels) {
            let (w, h) = ((c.w >> l).max(1), (c.h >> l).max(1));
            let all = level_texels(c, l);
            /* DEPTH_COMPONENT24 takes UNSIGNED_INT, 32F takes FLOAT */
            let ints: Vec<u32> = all.iter().map(|d| (f64::from(*d) * f64::from(u32::MAX)) as u32).collect();
            let (ty, px): (GLenum, *const c_void) =
                if c.float() { (GL_FLOAT, all.as_ptr().cast()) } else { (GL_UNSIGNED_INT, ints.as_ptr().cast()) };
            let (wi, hi, li, int) = (w as GLsizei, h as GLsizei, l as GLint, c.internal as GLint);
            match c.type_ {
                GLES_TEXTYPE_CUBE => {
                    for face in 0..6u32 {
                        let at = (face * w * h) as usize * 4;
                        let p = (px as *const u8).add(at).cast();
                        glTexImage2D(
                            GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                            li,
                            int,
                            wi,
                            hi,
                            0,
                            GL_DEPTH_COMPONENT,
                            ty,
                            p,
                        );
                    }
                }
                GLES_TEXTYPE_2D_ARRAY => {
                    let n = c.layers as GLsizei;
                    glTexImage3D(c.target, li, int, wi, hi, n, 0, GL_DEPTH_COMPONENT, ty, px);
                }
                _ => glTexImage2D(c.target, li, int, wi, hi, 0, GL_DEPTH_COMPONENT, ty, px),
            }
            no_error(&format!("{c:?}: level {l}"));
        }
        let min = if c.levels > 1 { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(c.target, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(c.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(c.target, GL_TEXTURE_MAX_LEVEL, GLint::from(c.levels) - 1);
        glTexParameteri(c.target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(c.target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        if c.compare {
            glTexParameteri(c.target, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
            glTexParameteri(c.target, GL_TEXTURE_COMPARE_FUNC, GL_LEQUAL as GLint);
        }
    }
    no_error(&format!("{c:?}"));
    tex
}

/// SAMP_CTRL0 of slot 0 in a kick's writes.
fn samp_ctrl0(stream: &[(u32, u32)]) -> u32 {
    stream.iter().rev().find(|(r, _)| *r == nte_descriptor_samp_ctrl0(0)).expect("slot 0's SAMP_CTRL0").1
}

/// The whole case: upload, draw, decode, and look for a copy.
fn check(c: &Case) -> Vec<u32> {
    let layout = c.layout();
    assert_eq!(layout.pad_x, owned::SUPER_PAD, "the depth layout is SUPER_TILED (64x64 padding)");
    let name = upload(c);
    let s = storage(name);
    assert_eq!(s.gpu % u64::from(layout.align), 0, "{c:?}: the storage starts on the layout's alignment");
    assert!(s.size >= layout.bytes as usize, "{c:?}: the storage holds the layout's {} bytes", layout.bytes);
    for l in 0..usize::from(c.levels) {
        assert_eq!(s.level_off[l], layout.level[l].off, "{c:?}: level {l}'s offset is the depth layout's");
    }
    let before = read_gpu(s.gpu, layout.bytes as usize);
    let allocs_before = allocations();

    let stream = draw(c.sampler, c.look);
    let d = descriptor(&stream, 0).expect("a descriptor in slot 0");

    /* the format: D24X8 over the D24S8 words, not the binding's R32F */
    let c0 = word(&d, GC_TEXDESC_CONFIG0);
    let c1 = word(&d, GC_TEXDESC_CONFIG1);
    assert_eq!(c0 & texdesc_format(0x1f), texdesc_format(GC_TEX_FORMAT_D24X8), "{c:?}: FORMAT D24X8");
    assert_eq!(c1 & texdesc_format_ext(0x3f), 0, "{c:?}: no FORMAT_EXT (not EXT_R32F)");
    assert_eq!(
        c0 & texdesc_addressing_mode(0x3),
        texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "{c:?}: ADDRESSING TILED"
    );
    assert_eq!(c1 & texdesc_halign(0x7), texdesc_halign(GC_TEXTURE_HALIGN_SUPER_TILED), "{c:?}: HALIGN SUPER_TILED");
    let hw_type = match c.type_ {
        GLES_TEXTYPE_CUBE => GC_TEX_TYPE_CUBE_MAP,
        GLES_TEXTYPE_2D_ARRAY => GC_TEX_TYPE_3D,
        _ => GC_TEX_TYPE_2D,
    };
    assert_eq!(c0 & texdesc_type(0x7), texdesc_type(hw_type), "{c:?}: TYPE");

    /* the levels: the storage's own, where the depth layout puts them */
    assert_eq!(word(&d, GC_TEXDESC_LINEAR_STRIDE), layout.level[0].pitch, "{c:?}: LINEAR_STRIDE");
    assert_eq!(word(&d, GC_TEXDESC_SLICE), layout.level[0].layer_stride, "{c:?}: SLICE");
    for l in 0..u32::from(c.levels) {
        let a = u64::from(word(&d, texdesc_lod_addr(l)));
        assert_eq!(a, s.gpu + u64::from(layout.level[l as usize].off), "{c:?}: level {l}'s address");
        assert!(a >= s.gpu && a < s.gpu + s.size as u64, "{c:?}: level {l} inside the texture's allocation");
    }

    /* the compare: the engine's for a fixed-point depth, the shader's for a
     * float one, none without GL_TEXTURE_COMPARE_MODE */
    let sc0 = samp_ctrl0(&stream);
    let engine = c.compare && !c.float();
    assert_eq!(sc0 & GC_SAMP_COMPARE_ENABLE != 0, engine, "{c:?}: COMPARE_ENABLE");
    if engine {
        /* GL_LEQUAL: compare_op & 7 is the function's offset from GL_NEVER */
        let func = samp_compare_func(GC_COMPARE_FUNC[(GL_LEQUAL - GL_NEVER) as usize]);
        assert_eq!(sc0 & samp_compare_func(0x7), func, "{c:?}: COMPARE_FUNC LEQUAL");
    }
    assert_eq!(sc0 & GC_SAMP_INT_FILTER, 0, "{c:?}: no INT_FILTER on a depth format");

    /* no copy: no new allocation holding the
     * storage's first words or the R32F texels, the storage untouched */
    let d24 = before[..16].to_vec();
    assert!(d24.iter().any(|b| *b != 0), "the storage's first words hold depths");
    let r32f: Vec<u8> = level_texels(c, 0)[..4].iter().flat_map(|v| v.to_le_bytes()).collect();
    for (a, size) in allocations() {
        if a == s.gpu {
            continue;
        }
        let mem = read_gpu(a, size);
        for (key, what) in [(&d24, "D24S8 words"), (&r32f, "R32F texels")] {
            assert!(
                !mem.windows(key.len()).any(|w| w == key.as_slice()),
                "{c:?}: the allocation at 0x{a:x} ({size} bytes) holds the texture's {what}: a copy"
            );
        }
    }
    let grown: Vec<_> = allocations().into_iter().filter(|a| !allocs_before.contains(a)).collect();
    assert!(
        grown.iter().all(|(_, size)| *size < layout.bytes as usize),
        "{c:?}: the draw allocated something the size of the texture: {grown:?}"
    );
    assert_eq!(read_gpu(s.gpu, layout.bytes as usize), before, "{c:?}: the storage after the draw");
    /* the next case's texels are this one's: its storage goes first */
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteTextures(1, &name);
        glFinish();
    }
    no_error("delete");
    d
}

const TEX2D: Case = Case {
    target: GL_TEXTURE_2D,
    type_: GLES_TEXTYPE_2D,
    internal: GL_DEPTH_COMPONENT24,
    w: 16,
    h: 16,
    layers: 1,
    levels: 5,
    compare: false,
    sampler: "sampler2D",
    look: "vec4(texture(s, vec2(0.3, 0.6)).x)",
};

const SHADOW2D: Case =
    Case { compare: true, sampler: "sampler2DShadow", look: "vec4(texture(s, vec3(0.3, 0.6, 0.5)))", ..TEX2D };

const CUBE: Case = Case {
    target: GL_TEXTURE_CUBE_MAP,
    type_: GLES_TEXTYPE_CUBE,
    internal: GL_DEPTH_COMPONENT24,
    w: 8,
    h: 8,
    layers: 1,
    levels: 4,
    compare: false,
    sampler: "samplerCube",
    look: "vec4(texture(s, vec3(0.3, 0.5, 0.7)).x)",
};

const SHADOW_CUBE: Case =
    Case { compare: true, sampler: "samplerCubeShadow", look: "vec4(texture(s, vec4(0.3, 0.5, 0.7, 0.5)))", ..CUBE };

const ARRAY: Case = Case {
    target: GL_TEXTURE_2D_ARRAY,
    type_: GLES_TEXTYPE_2D_ARRAY,
    internal: GL_DEPTH_COMPONENT24,
    w: 8,
    h: 4,
    layers: 3,
    levels: 4,
    compare: false,
    sampler: "sampler2DArray",
    look: "vec4(texture(s, vec3(0.3, 0.6, 1.0)).x)",
};

const SHADOW_ARRAY: Case = Case {
    compare: true,
    sampler: "sampler2DArrayShadow",
    look: "vec4(texture(s, vec4(0.3, 0.6, 1.0, 0.5)))",
    ..ARRAY
};

#[test]
fn a_2d_depth_texture_is_sampled_from_its_owned_storage() {
    on_gc7000(|| {
        check(&TEX2D);
    });
}

#[test]
fn a_2d_depth_texture_is_compared_from_its_owned_storage() {
    on_gc7000(|| {
        check(&SHADOW2D);
    });
}

#[test]
fn a_depth_cube_is_sampled_and_compared_from_its_owned_storage() {
    on_gc7000(|| {
        check(&CUBE);
        check(&SHADOW_CUBE);
    });
}

#[test]
fn a_depth_array_is_sampled_and_compared_from_its_owned_storage() {
    on_gc7000(|| {
        check(&ARRAY);
        check(&SHADOW_ARRAY);
    });
}

/// A DEPTH_COMPONENT32F texture under a compare: the same D24X8 descriptor,
/// without the engine's compare (the shader compares, unclamped).
#[test]
fn a_float_depth_texture_is_compared_by_the_shader_on_its_owned_storage() {
    on_gc7000(|| {
        for c in [SHADOW2D, SHADOW_CUBE, SHADOW_ARRAY] {
            check(&Case { internal: GL_DEPTH_COMPONENT32F, ..c });
        }
    });
}

/* ---- Mesa's words for the same resource --------------------------------- */

/// Slot 0's descriptor of `tools/vivante/testdata/depth-view.golden`
/// (`+0x<off> <name> 0x<word>` under `==== texture descriptor, slot 0`),
/// offset -> word; the words it leaves out are 0.
fn golden_descriptor() -> BTreeMap<u32, u32> {
    let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16).unwrap();
    let mut slot = None;
    let mut desc = BTreeMap::new();
    for l in include_str!("../tools/vivante/testdata/depth-view.golden").lines() {
        if let Some(rest) = l.strip_prefix("==== texture descriptor, slot ") {
            slot = rest.split_whitespace().next().map(|s| s.parse::<u32>().unwrap());
        } else if let Some(rest) = l.trim_start().strip_prefix("+0x") {
            if slot == Some(0) {
                let mut it = rest.split_whitespace();
                let off = hex(it.next().unwrap());
                desc.insert(off, hex(it.nth(1).unwrap()));
            }
        }
    }
    assert!(!desc.is_empty(), "the golden has slot 0's descriptor");
    desc
}

/// The golden's texture (64x64 GL_DEPTH_COMPONENT, one level, NEAREST,
/// clamped) owned here: every descriptor word is Mesa's but LOD_ADDR[0]
/// (an address) and ASTC0 (Mesa's constant, never written here). Mesa's
/// golden is an ES 2.0 luminance look-up, (d, d, d, 1): the swizzle G = B =
/// RED gives the same on ES 3.0's (d, 0, 0, 1).
#[test]
fn the_owned_depth_descriptor_is_mesas_for_the_golden_texture() {
    const ASTC0: u32 = 0x58;
    let c = Case {
        internal: GL_DEPTH_COMPONENT24,
        w: 64,
        h: 64,
        levels: 1,
        look: "vec4(texture(s, vec2(0.5)).x)",
        ..TEX2D
    };
    let golden = golden_descriptor();
    on_gc7000(|| {
        let layout = c.layout();
        let name = upload(&c);
        // SAFETY: plain GL calls on the bound texture.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_SWIZZLE_G, GL_RED as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_SWIZZLE_B, GL_RED as GLint);
        }
        no_error("swizzle");
        let s = storage(name);
        let stream = draw(c.sampler, c.look);
        let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
        assert_eq!(u64::from(d[0]), s.gpu + u64::from(layout.level[0].off), "LOD_ADDR[0]: the owned level 0");
        for off in (0..GC_TEXDESC_BYTES as u32).step_by(4) {
            if off == texdesc_lod_addr(0) || off == ASTC0 {
                continue;
            }
            let mesa = golden.get(&off).copied().unwrap_or(0);
            assert_eq!(
                d[off as usize / 4],
                mesa,
                "descriptor +0x{off:02x}: ours 0x{:08x}, Mesa's 0x{mesa:08x}",
                d[off as usize / 4]
            );
        }
    });
}

/* ---- a depth texture a draw rendered into -------------------------------- */

/// glmark2 shadow's depth map: one level, NEAREST, clamped.
const MAP: Case = Case { w: 64, h: 64, levels: 1, ..TEX2D };

/// Render into depth texture `tex` of [`MAP`]'s size beside an RGBA8 colour
/// texture: a depth clear and a depth-tested quad, recorded and not flushed.
/// The window is bound again afterwards and `tex` is on unit 0. The
/// framebuffer's name.
fn depth_pass(tex: GLuint) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(0.5); }\n";
    let (w, h) = (MAP.w as GLsizei, MAP.h as GLsizei);
    let (mut colour, mut fb) = (0, 0);
    // SAFETY: plain GL calls; null texel data; QUAD is a static.
    unsafe {
        glGenTextures(1, &mut colour);
        glBindTexture(GL_TEXTURE_2D, colour);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glUseProgram(p);
        glViewport(0, 0, w, h);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
        glClear(GL_DEPTH_BUFFER_BIT);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glDisable(GL_DEPTH_TEST);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, tex);
    }
    no_error("the depth pass");
    fb
}

/// One texel of the depth texture on unit 0 written by the CPU.
fn write_one_texel() {
    let texel = 0u32;
    let px = (&raw const texel).cast();
    // SAFETY: plain GL call; one GL_UNSIGNED_INT texel.
    unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, px) };
    no_error("glTexSubImage2D");
}

/// The last value a kick's writes give register `reg`.
fn last(stream: &[(u32, u32)], reg: u32) -> u32 {
    stream.iter().rev().find(|(r, _)| *r == reg).unwrap_or_else(|| panic!("register 0x{reg:x} is not written")).1
}

/// The depth pass draws super-tiled under SINGLE_BUFFER(2) straight into the
/// depth texture's storage, and the sampling draw's descriptor points at that
/// surface: LOD 0 is the pass's PE_PIPE_DEPTH_ADDR, LINEAR_STRIDE its row
/// stride, D24X8, TILED, HALIGN SUPER_TILED.
#[test]
fn a_sampled_owned_depth_texture_is_drawn_in_place_and_sampled_there() {
    on_gc7000(|| {
        let tex = upload(&MAP);
        let s = storage(tex);
        depth_pass(tex);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let pass = writes(&with_platform(|p| p.kicks.last().cloned()).expect("the depth pass's kick"));
        assert_ne!(last(&pass, GC_PE_DEPTH_CONFIG) & GC_PE_DEPTH_SUPER_TILED, 0, "the depth surface is super-tiled");
        assert_eq!((last(&pass, GC_PE_LOGIC_OP) >> 8) & 3, 2, "SINGLE_BUFFER(2): an owned (tiled) colour texture");
        let (addr, stride) = (last(&pass, pe_pipe_depth_addr(0)), last(&pass, GC_PE_DEPTH_STRIDE));
        assert_eq!(u64::from(addr), s.gpu + u64::from(MAP.layout().level[0].off), "drawn into the texture's storage");

        let d = descriptor(&draw(MAP.sampler, MAP.look), 0).expect("a descriptor in slot 0");
        assert_eq!(word(&d, texdesc_lod_addr(0)), addr, "LOD 0 is the surface the depth pass drew");
        assert_eq!(word(&d, GC_TEXDESC_LINEAR_STRIDE), stride, "LINEAR_STRIDE is the PE's depth row stride");
        let (c0, c1) = (word(&d, GC_TEXDESC_CONFIG0), word(&d, GC_TEXDESC_CONFIG1));
        assert_eq!(c0 & texdesc_format(0x1f), texdesc_format(GC_TEX_FORMAT_D24X8), "FORMAT D24X8");
        assert_eq!(c0 & texdesc_addressing_mode(0x3), texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED), "TILED");
        assert_eq!(c1 & texdesc_halign(0x7), texdesc_halign(GC_TEXTURE_HALIGN_SUPER_TILED), "HALIGN SUPER_TILED");
    });
}

/// The texture and its framebuffer are deleted with the draw that samples it recorded (`flushed`
/// false) or its kick in flight (true). Its storage is freed once, and the
/// OSAL, which holds a freed block for the kick being recorded while the back
/// end has a frame open and for the last one submitted otherwise, holds it
/// for the sampling kick: earlier, the GPU would read freed memory.
#[test]
fn a_texture_deleted_under_its_sampling_kick_is_freed_after_it() {
    for flushed in [false, true] {
        on_gc7000(|| {
            let tex = upload(&MAP);
            let base = storage(tex).gpu;
            let fb = depth_pass(tex);
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            with_platform(|p| (p.done, p.slow) = (p.fence, true));
            quad(MAP.sampler, MAP.look);
            /* the draw is in the open frame: the next kick handed out */
            let kick = with_platform(|p| p.fence) + 1;
            // SAFETY: plain GL calls; a name made above.
            unsafe {
                if flushed {
                    glFlush();
                    assert!(with_platform(|p| p.fence == kick && p.done < kick), "the sampling kick is in flight");
                }
                /* the framebuffer, not bound, would keep the image alive */
                glDeleteTextures(1, &tex);
                glDeleteFramebuffers(1, &fb);
            }
            no_error("the deletes");
            for _ in 0..4 {
                // SAFETY: plain GL calls.
                unsafe {
                    glClear(GL_COLOR_BUFFER_BIT);
                    glFinish();
                }
            }
            no_error("the frames after");
            let stream = writes(&with_platform(|p| p.kicks[kick as usize - 1].clone()));
            let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
            assert_eq!(
                u64::from(word(&d, texdesc_lod_addr(0))),
                base,
                "kick {kick} is the one that samples the texture"
            );
            let freed: Vec<i64> = with_platform(|p| p.frees.iter().filter(|f| f.0 == base).map(|f| f.1).collect());
            assert_eq!(freed.len(), 1, "flushed {flushed}: the storage is freed once: {freed:?}");
            assert_eq!(freed[0], kick, "flushed {flushed}: the storage is held for the kick that samples it");
        });
    }
}

/// The first context leaves its depth texture rendered, settled by a CPU
/// write and undeleted; the back end starts again, and its kick count with
/// it. The texture the next context makes in that slot is not rendered at an
/// old kick, so a CPU write of it waits for nothing; and its own render, whose
/// kick has the first one's number, is not taken for settled already: the CPU
/// write after it waits (`framebuffer::reset_target_marks`).
#[test]
fn a_new_context_inherits_no_render_target_marks() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    /* (render kick, the kick the texels are settled for) of texture `tex` */
    let marks = |tex: GLuint| {
        let c = context::current().expect("a current context");
        let slot = names::slot_of(c, names::Kind::Texture, tex).expect("a texture name") as usize;
        (slot, texture_target_use(c, slot), depth_target(c, slot).resolved)
    };
    let mut old = (0, 0, 0);
    rig(|| {
        let tex = upload(&MAP);
        depth_pass(tex);
        write_one_texel();
        old = marks(tex);
        assert!(old.1 != 0 && old.1 == old.2, "rendered and settled: {old:?}");
    });
    rig(|| {
        with_platform(|p| (p.done, p.slow) = (p.fence, true));
        let tex = upload(&MAP);
        assert_eq!(marks(tex), (old.0, 0, 0), "the same slot, without the old marks");
        let waits = with_platform(|p| p.waits);
        write_one_texel();
        assert_eq!(with_platform(|p| p.waits), waits, "no kick writes this texture: nothing to wait for");

        depth_pass(tex);
        let (_, render, resolved) = marks(tex);
        assert_eq!(render, old.1, "the back end counts its kicks from the start again");
        assert_ne!(resolved, render, "the new render is not settled yet");
        write_one_texel();
        assert!(with_platform(|p| p.waits > waits && p.done == p.fence), "the CPU write waited for the render");
    });
}
