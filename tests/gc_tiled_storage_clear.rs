// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): glClear / glClearBufferfv of a level,
//! face, layer or slice of a texture whose storage the back end owns, and
//! the render shapes the back end refuses on an owned level (issue #24,
//! docs/notes/gc-tiled-storage.md section 6 row 10).
//!
//! Every level and layer of the texture is first filled with a texel pattern
//! of its own through glTexSubImage*. A clear of the attached level is then
//! recorded, the frame is finished, and the storage is read back with
//! `owned::read_rect`: the cleared layer holds the clear colour, every other
//! level and layer still holds its pattern. The same for a draw with two
//! colour targets, the owned level and a plain 2D texture, and for an owned
//! RGBA32F level (128-bit, refused by the in-place render).
//!
//! The host OSAL runs no GPU: a clear or draw the GPU would execute leaves
//! the stand-in's memory as it was. A case whose texels come out wrong only
//! for that reason is `#[ignore]`d with it; the board's session shows them.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_clear
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};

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

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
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
    yakogl::backend::HOST_DRAW_TARGETS.store(0, core::sync::atomic::Ordering::Relaxed);
    yakogl::gl::framebuffer::HOST_R32F_RT.store(false, core::sync::atomic::Ordering::Relaxed);
    yakogl::backend::HOST_FLOAT_RT_FORMATS.store(0, core::sync::atomic::Ordering::Relaxed);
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

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Rgba8,
    Rgba32F,
}

impl Fmt {
    fn bpp(self) -> u32 {
        match self {
            Fmt::Rgba8 => 4,
            Fmt::Rgba32F => 16,
        }
    }
    fn internal(self) -> GLenum {
        match self {
            Fmt::Rgba8 => GL_RGBA8,
            Fmt::Rgba32F => GL_RGBA32F,
        }
    }
    fn ty(self) -> GLenum {
        match self {
            Fmt::Rgba8 => GL_UNSIGNED_BYTE,
            Fmt::Rgba32F => GL_FLOAT,
        }
    }
}

#[derive(Clone, Copy)]
struct Tex {
    target: GLenum,
    kind: Kind,
    fmt: Fmt,
    w: u32,
    h: u32,
    /// An array's layers or a 3D texture's depth; 1 for a cube and a 2D texture.
    layers: u32,
    levels: u8,
    /// The attached level and layer (a cube's face, an array's layer, a 3D
    /// texture's slice).
    level: u8,
    layer: u32,
}

const fn tex(target: GLenum, kind: Kind, fmt: Fmt, (w, h, layers, levels): (u32, u32, u32, u8), at: (u8, u32)) -> Tex {
    Tex { target, kind, fmt, w, h, layers, levels, level: at.0, layer: at.1 }
}

const TEX2D: Tex = tex(GL_TEXTURE_2D, Kind::Tex2D, Fmt::Rgba8, (16, 16, 1, 3), (1, 0));
const CUBE: Tex = tex(GL_TEXTURE_CUBE_MAP, Kind::Cube, Fmt::Rgba8, (16, 16, 1, 5), (1, 3));
const ARRAY: Tex = tex(GL_TEXTURE_2D_ARRAY, Kind::Array2D, Fmt::Rgba8, (32, 16, 4, 4), (0, 2));
const VOLUME: Tex = tex(GL_TEXTURE_3D, Kind::Tex3D, Fmt::Rgba8, (16, 8, 4, 3), (0, 1));
const TEX2D_F: Tex = tex(GL_TEXTURE_2D, Kind::Tex2D, Fmt::Rgba32F, (16, 16, 1, 3), (1, 0));
const ARRAY_F: Tex = tex(GL_TEXTURE_2D_ARRAY, Kind::Array2D, Fmt::Rgba32F, (16, 8, 3, 3), (0, 1));

impl Tex {
    fn layout(&self) -> Layout {
        owned::owned_layout(self.kind, self.fmt.bpp(), self.w, self.h, self.layers, self.levels, owned::PAD_X)
            .expect("a layout")
    }
    fn size(&self, l: u32) -> (u32, u32) {
        ((self.w >> l).max(1), (self.h >> l).max(1))
    }
    /// Layers of level `l`.
    fn layers_at(&self, l: u32) -> u32 {
        match self.kind {
            Kind::Cube => 6,
            Kind::Array2D => self.layers,
            Kind::Tex3D => (self.layers >> l).max(1),
            Kind::Tex2D => 1,
        }
    }
}

/// Texel (x, y) of layer `layer` of level `l`: names all four, so no two
/// layers or levels hold the same bytes and none holds the clear colour.
fn pattern(t: &Tex, l: u32, layer: u32, x: u32, y: u32) -> Vec<u8> {
    let key = [(l * 16 + layer) as u8 + 1, x as u8 + 1, y as u8 + 1];
    match t.fmt {
        Fmt::Rgba8 => vec![key[0], key[1], key[2], 0x5a],
        Fmt::Rgba32F => key.iter().map(|&k| f32::from(k)).chain([0.5]).flat_map(f32::to_le_bytes).collect(),
    }
}

/// The clear colour and the bytes of one texel of it.
const CLEAR: [f32; 4] = [1.0, 0.0, 0.25, 0.0];

fn clear_texel(fmt: Fmt) -> Vec<u8> {
    match fmt {
        Fmt::Rgba8 => vec![255, 0, 64, 0],
        Fmt::Rgba32F => CLEAR.iter().flat_map(|f| f.to_le_bytes()).collect(),
    }
}

fn image(t: &Tex, l: u32, layer: u32) -> Vec<u8> {
    let (w, h) = t.size(l);
    (0..h).flat_map(|y| (0..w).flat_map(move |x| pattern(t, l, layer, x, y))).collect()
}

/// The storage and, for the expectation, what every texel should hold.
type Expect = BTreeMap<(u32, u32), Vec<u8>>;

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// Make `t` on unit 0 with glTexStorage2D/3D and fill every level and layer
/// with [`pattern`] through glTexSubImage*. Returns its name and storage.
fn make(t: &Tex) -> (GLuint, u64) {
    let before = allocations();
    let mut name: GLuint = 0;
    let (w, h, d, n) = (t.w as GLsizei, t.h as GLsizei, t.layers as GLsizei, GLsizei::from(t.levels));
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        match t.kind {
            Kind::Cube | Kind::Tex2D => glTexStorage2D(t.target, n, t.fmt.internal(), w, h),
            _ => glTexStorage3D(t.target, n, t.fmt.internal(), w, h, d),
        }
        no_error("glTexStorage");
        glTexParameteri(t.target, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(t.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        for l in 0..u32::from(t.levels) {
            let (lw, lh) = t.size(l);
            for layer in 0..t.layers_at(l) {
                let img = image(t, l, layer);
                let (li, lw, lh) = (l as GLint, lw as GLsizei, lh as GLsizei);
                let p = img.as_ptr().cast::<c_void>();
                match t.kind {
                    Kind::Cube => glTexSubImage2D(
                        GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer,
                        li,
                        0,
                        0,
                        lw,
                        lh,
                        GL_RGBA,
                        t.fmt.ty(),
                        p,
                    ),
                    Kind::Tex2D => glTexSubImage2D(t.target, li, 0, 0, lw, lh, GL_RGBA, t.fmt.ty(), p),
                    _ => glTexSubImage3D(t.target, li, 0, 0, layer as GLint, lw, lh, 1, GL_RGBA, t.fmt.ty(), p),
                }
            }
        }
        no_error("glTexSubImage");
    }
    let bytes = t.layout().bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < 2 * bytes).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for the texture: {new:x?}");
    (name, new[0].0)
}

/// Every texel of every level and layer of the storage at `gpu`, untiled.
fn contents(t: &Tex, gpu: u64) -> Expect {
    let layout = t.layout();
    let storage = read_gpu(gpu, layout.bytes as usize);
    let bpp = t.fmt.bpp() as usize;
    let mut out = Expect::new();
    for l in 0..u32::from(t.levels) {
        let (w, h) = t.size(l);
        for layer in 0..t.layers_at(l) {
            let mut dst = vec![0u8; w as usize * h as usize * bpp];
            owned::read_rect(&layout, &storage, l as u8, layer, 0, 0, w, h, &mut dst, w as usize * bpp);
            out.insert((l, layer), dst);
        }
    }
    out
}

/// Every texel of every level and layer as the GL core hands it back
/// (glReadPixels of each attached layer): what an application sees, whatever
/// byte order the storage is in.
fn pixels(t: &Tex, name: GLuint) -> Expect {
    let fbo = new_fbo();
    let bpp = t.fmt.bpp() as usize;
    let mut out = Expect::new();
    for l in 0..u32::from(t.levels) {
        let (w, h) = t.size(l);
        for layer in 0..t.layers_at(l) {
            let u = Tex { level: l as u8, layer, ..*t };
            attach(&u, name, fbo, GL_COLOR_ATTACHMENT0);
            let mut dst = vec![0u8; w as usize * h as usize * bpp];
            // SAFETY: plain GL calls; `dst` holds the level's texels.
            unsafe {
                glReadBuffer(GL_COLOR_ATTACHMENT0);
                glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, t.fmt.ty(), dst.as_mut_ptr().cast());
            }
            no_error("glReadPixels");
            out.insert((l, layer), dst);
        }
    }
    // SAFETY: plain GL call.
    unsafe { glDeleteFramebuffers(1, &fbo) };
    out
}

/// What the storage holds when every layer has its pattern but the attached
/// one, which is `clear` (or its pattern for `None`).
fn expected(t: &Tex, cleared: Option<&[u8]>) -> Expect {
    let mut out = Expect::new();
    for l in 0..u32::from(t.levels) {
        for layer in 0..t.layers_at(l) {
            let img = match cleared {
                Some(c) if l == u32::from(t.level) && layer == t.layer => {
                    let (w, h) = t.size(l);
                    c.repeat(w as usize * h as usize)
                }
                _ => image(t, l, layer),
            };
            out.insert((l, layer), img);
        }
    }
    out
}

/// Compare two [`Expect`]s and name the first level and layer that differs.
/// `only`: compare just the attached layer (`Some(true)`) or every other one
/// (`Some(false)`); `None` for all.
fn same(t: &Tex, got: &Expect, want: &Expect, what: &str, only: Option<bool>) {
    let bpp = t.fmt.bpp() as usize;
    for (k, w) in want {
        if only.is_some_and(|o| o != (*k == (u32::from(t.level), t.layer))) {
            continue;
        }
        let g = &got[k];
        if g != w {
            let at = g.iter().zip(w).position(|(a, b)| a != b).unwrap() / bpp;
            let (lw, _) = t.size(k.0);
            panic!(
                "{what}: level {} layer {}: texel ({}, {}) is {:02x?}, want {:02x?}",
                k.0,
                k.1,
                at as u32 % lw,
                at as u32 / lw,
                &g[at * bpp..(at + 1) * bpp],
                &w[at * bpp..(at + 1) * bpp]
            );
        }
    }
}

/// A framebuffer whose colour attachment `att` is `t`'s attached layer of
/// its attached level; left bound.
fn attach(t: &Tex, name: GLuint, fbo: GLuint, att: GLenum) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        let level = GLint::from(t.level);
        match t.kind {
            Kind::Cube => {
                glFramebufferTexture2D(GL_FRAMEBUFFER, att, GL_TEXTURE_CUBE_MAP_POSITIVE_X + t.layer, name, level)
            }
            Kind::Tex2D => glFramebufferTexture2D(GL_FRAMEBUFFER, att, GL_TEXTURE_2D, name, level),
            _ => glFramebufferTextureLayer(GL_FRAMEBUFFER, att, name, level, t.layer as GLint),
        }
        no_error("attach");
    }
}

fn new_fbo() -> GLuint {
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL call.
    unsafe { glGenFramebuffers(1, &mut fbo) };
    fbo
}

fn complete() {
    // SAFETY: plain GL call.
    let s = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(s, GL_FRAMEBUFFER_COMPLETE, "the framebuffer is complete");
}

#[derive(Clone, Copy, Debug)]
enum How {
    Clear,
    ClearBufferfv,
}

fn clear_with(how: How, drawbuffer: GLint) {
    // SAFETY: plain GL calls; `CLEAR` is four floats.
    unsafe {
        glClearColor(CLEAR[0], CLEAR[1], CLEAR[2], CLEAR[3]);
        match how {
            How::Clear => glClear(GL_COLOR_BUFFER_BIT),
            How::ClearBufferfv => glClearBufferfv(GL_COLOR, drawbuffer, CLEAR.as_ptr()),
        }
    }
    no_error("clear");
}

/// Fill `t`, attach its layer, clear it with `how`, finish, and compare the
/// storage with the expectation.
fn clear_case(t: &Tex, how: How, only: bool) {
    float_rt(t);
    let (name, gpu) = make(t);
    same(t, &contents(t, gpu), &expected(t, None), "after the uploads", None);
    let fbo = new_fbo();
    attach(t, name, fbo, GL_COLOR_ATTACHMENT0);
    complete();
    clear_with(how, 0);
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    same(t, &pixels(t, name), &expected(t, Some(&clear_texel(t.fmt))), &format!("after {how:?}"), Some(only));
}

/// The GL core follows GL_EXT_color_buffer_float for a 32-bit target (the
/// host knob; `on_gc7000` ends it with the context).
fn float_rt(t: &Tex) {
    if t.fmt == Fmt::Rgba32F {
        use core::sync::atomic::Ordering::Relaxed;
        yakogl::gl::framebuffer::HOST_R32F_RT.store(true, Relaxed);
        let bit = 1 << (yakogl::backend::GLES_SURF_RGBA32F - yakogl::backend::GLES_SURF_FLOAT_FIRST);
        yakogl::backend::HOST_FLOAT_RT_FORMATS.fetch_or(bit, Relaxed);
    }
}

/// For each shape a test that every other level and layer keeps its pattern
/// and one that the attached layer holds the clear colour.
macro_rules! clears {
    ($($name:ident: $tex:expr, $how:expr;)*) => {$(
        mod $name {
            use super::*;
            #[test]
            fn the_other_levels_and_layers_keep_their_texels() {
                on_gc7000(|| clear_case(&$tex, $how, false));
            }
            #[test]
            #[ignore = "the host OSAL runs no GPU: the clear is a GPU operation that leaves the stand-in's memory as it was; the X2 shows its texels"]
            fn the_attached_layer_holds_the_clear_colour() {
                on_gc7000(|| clear_case(&$tex, $how, true));
            }
        }
    )*};
}

clears! {
    clear_2d_level: TEX2D, How::Clear;
    clear_buffer_2d_level: TEX2D, How::ClearBufferfv;
    clear_cube_face: CUBE, How::Clear;
    clear_buffer_cube_face: CUBE, How::ClearBufferfv;
    clear_array_layer: ARRAY, How::Clear;
    clear_buffer_array_layer: ARRAY, How::ClearBufferfv;
    clear_3d_slice: VOLUME, How::Clear;
    clear_buffer_3d_slice: VOLUME, How::ClearBufferfv;
    clear_rgba32f_2d_level: TEX2D_F, How::Clear;
    clear_buffer_rgba32f_array_layer: ARRAY_F, How::ClearBufferfv;
}

/* ---- refused shapes ------------------------------------------------------ */

/// A plain RGBA8 2D texture (not owned: single level, 1 layer) made the
/// second colour target; its initial texels are zero.
fn plain_target(w: u32, h: u32) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8 as GLint,
            w as GLsizei,
            h as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    no_error("plain target");
    name
}

fn read_pixel(fbo: GLuint, att: GLenum, x: i32, y: i32) -> [u8; 4] {
    let mut px = [0u8; 4];
    // SAFETY: plain GL calls; four bytes of room.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo);
        glReadBuffer(att);
        glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
    }
    no_error("glReadPixels");
    px
}

fn program_mrt() -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 a;\nlayout(location = 1) out vec4 b;\nvoid main() { a = vec4(1.0, 0.0, 0.0, 1.0); b = vec4(0.0, 1.0, 0.0, 1.0); }\n";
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

/// What an MRT case checks.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// Every other level and layer of the owned texture keeps its pattern.
    Others,
    /// The owned level is red and the plain target green.
    Targets,
    /// No GL error was raised by the clears, the draw and glFinish.
    NoError,
}

/// Every GL error pending.
fn errors() -> Vec<GLenum> {
    // SAFETY: plain GL calls.
    std::iter::from_fn(|| match unsafe { glGetError() } {
        GL_NO_ERROR => None,
        e => Some(e),
    })
    .collect()
}

/// The owned level of `t` on colour attachment 0 and a plain texture on
/// attachment 1; both cleared with glClearBufferfv, then a draw with two
/// outputs. The back end refuses an owned level beside another target
/// (`owned_target_refusal`), so the errors are collected and judged by
/// `part`, not at each call.
fn mrt_case(t: &Tex, part: Part) {
    float_rt(t);
    /* the back end answers four draw targets, as the board image does */
    yakogl::backend::HOST_DRAW_TARGETS.store(4, core::sync::atomic::Ordering::Relaxed);
    let (name, _gpu) = make(t);
    let (lw, lh) = t.size(u32::from(t.level));
    let second = plain_target(lw, lh);
    let fbo = new_fbo();
    attach(t, name, fbo, GL_COLOR_ATTACHMENT0);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, second, 0);
        let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
        glDrawBuffers(2, bufs.as_ptr());
    }
    no_error("draw buffers");
    complete();
    // SAFETY: plain GL calls; `CLEAR` is four floats.
    unsafe {
        glClearColor(CLEAR[0], CLEAR[1], CLEAR[2], CLEAR[3]);
        glClearBufferfv(GL_COLOR, 0, CLEAR.as_ptr());
        glClearBufferfv(GL_COLOR, 1, CLEAR.as_ptr());
    }
    let p = program_mrt();
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, lw as GLsizei, lh as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    let errs = errors();
    match part {
        Part::NoError => assert!(errs.is_empty(), "GL errors {errs:x?} for an owned level beside a second target"),
        Part::Others => {
            same(t, &pixels(t, name), &expected(t, None), "the owned texture after the MRT frame", Some(false))
        }
        Part::Targets => {
            let red = match t.fmt {
                Fmt::Rgba8 => vec![255, 0, 0, 255],
                Fmt::Rgba32F => [1.0f32, 0.0, 0.0, 1.0].iter().flat_map(|f| f.to_le_bytes()).collect(),
            };
            same(t, &pixels(t, name), &expected(t, Some(&red)), "the owned target after the MRT draw", Some(true));
            for (x, y) in [(0, 0), (lw as i32 - 1, lh as i32 - 1)] {
                assert_eq!(read_pixel(fbo, GL_COLOR_ATTACHMENT1, x, y), [0, 255, 0, 255], "second target ({x}, {y})");
            }
        }
    }
}

macro_rules! mrts {
    ($($name:ident: $tex:expr;)*) => {$(
        mod $name {
            use super::*;
            #[test]
            fn the_other_levels_and_layers_keep_their_texels() {
                on_gc7000(|| mrt_case(&$tex, Part::Others));
            }
            #[test]
            #[ignore = "the back end refuses an owned level beside another colour target (owned_target_refusal) and the GL core has no fallback: the clear and the draw end in GL_INVALID_OPERATION"]
            fn no_gl_error_is_raised() {
                on_gc7000(|| mrt_case(&$tex, Part::NoError));
            }
            #[test]
            #[ignore = "the back end refuses an owned level beside another colour target (owned_target_refusal) and the GL core has no fallback: nothing is drawn (and the host OSAL runs no GPU)"]
            fn both_targets_hold_what_was_drawn() {
                on_gc7000(|| mrt_case(&$tex, Part::Targets));
            }
        }
    )*};
}

mrts! {
    mrt_cube_face_and_a_plain_target: CUBE;
    mrt_array_layer_and_a_plain_target: ARRAY;
    mrt_rgba32f_2d_level_and_a_plain_target: TEX2D_F;
}
