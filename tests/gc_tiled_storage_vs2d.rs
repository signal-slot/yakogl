// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a 2D texture the vertex stage samples
//! is sampled from its own TILED storage, with no tiled copy made per frame
//! (issue #24, docs/notes/gc-tiled-storage.md section 1 step B and section 5
//! row 6, docs/notes/gc-terrain-tiled-copy.md).
//!
//! On the GC7000 every uncompressed colour 2D
//! texture is one TILED resource (16x4 padding, Mesa's `setup_miptree`).
//! glmark2's terrain samples two 256x256 RGBA8 maps in its vertex shader
//! (the height map and the normal map); this file draws that shape and
//! checks that
//!
//! - the upload tiles the texels into the storage once, at glTexImage2D;
//! - the descriptor of every slot that samples a map, vertex stage or
//!   fragment stage, names that storage: TILED, HALIGN SIXTEEN, the 16-padded
//!   row as LINEAR_STRIDE, level 0 at the storage's base;
//! - a second frame of the same draw, the maps unchanged, records no
//!   resolve-engine copy, tiles nothing on the CPU (no cache flush of the
//!   storage, its bytes as they were), allocates nothing and makes no tiled
//!   copy of either map;
//! - a glTexSubImage2D between frames tiles its rectangle into the same
//!   storage and touches no other byte, and the next frame samples the
//!   storage at the same address;
//! - a render into a map (what terrain does every frame) lands in the
//!   storage in place and the vertex stage samples it there, in the same
//!   kick, with no copy;
//! - an EGLImage of such a texture shares its tiles as they are: the image
//!   carries the layout, no copy is made (tests/gc_tiled_storage_eglimage.rs
//!   checks its siblings).
//!
//! The host OSAL runs no GPU, so what the texture unit reads there is the
//! board's to show (the X2 session of plan #583).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_vs2d
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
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
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_render.rs), which also
 * records the CPU cache flushes ------------------------------------------ */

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
    /// Every `cache_flush`: CPU address and bytes.
    flushes: Vec<(usize, usize)>,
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

unsafe extern "C" fn p_flush(cpu: *mut c_void, n: usize) {
    with_platform(|p| p.flushes.push((cpu as usize, n)));
}

unsafe extern "C" fn p_invd(_cpu: *mut c_void, _n: usize) {}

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

/// eglInitialize's (the GPU is up already: `on_gc7000`).
unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_flush),
    cache_invd: Some(p_invd),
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

/// The CPU range of the stand-in's allocation at GPU address `gpu`.
fn cpu_range(gpu: u64) -> core::ops::Range<usize> {
    with_platform(|p| {
        let a = p.allocs.get(&gpu).unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let at = a.mem.as_ptr() as usize;
        at..at + a.size
    })
}

/// The cache flushes since `from` that touch the CPU range `r`.
fn flushes_into(from: usize, r: &core::ops::Range<usize>) -> Vec<(usize, usize)> {
    with_platform(|p| p.flushes[from..].iter().copied().filter(|&(at, n)| at < r.end && at + n > r.start).collect())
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
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage, and for every test of this file */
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
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        p.flushes.clear();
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

fn program(vs: &str, fs: &str) -> GLuint {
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

/// Terrain's shape: the vertex stage displaces by the height map and reads
/// the normal map (terrain.vert's `tDisplacement` and `tNormal`); the
/// fragment stage reads the normal map too, so one map is sampled by both
/// stages.
const VS_TERRAIN: &str = "attribute vec4 p;\n\
uniform sampler2D tDisplacement;\n\
uniform sampler2D tNormal;\n\
varying vec4 n;\n\
void main() {\n\
  vec2 uv = p.xy * 0.5 + 0.5;\n\
  float h = texture2D(tDisplacement, uv).r;\n\
  n = texture2D(tNormal, uv);\n\
  gl_Position = vec4(p.xy, h * 0.5, 1.0);\n\
}\n";
const FS_TERRAIN: &str = "precision mediump float;\n\
uniform sampler2D tNormal;\n\
varying vec4 n;\n\
void main() { gl_FragColor = n * texture2D(tNormal, vec2(0.25, 0.75)); }\n";

/// A draw into a map: one colour, as terrain's passes into its maps.
const VS_PLAIN: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS_PLAIN: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.5, 0.25, 0.125, 1.0); }\n";

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One full-viewport quad with program `p`.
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

/* ---- the maps ----------------------------------------------------------- */

/// terrain's maps: 256x256 RGBA8, one level specified.
const SIZE: u32 = 256;

/// The levels the GL core lays a 256x256 2D texture out with: its whole
/// chain, whatever glTexImage2D specified (a later level fits in place).
const CHAIN: u8 = 9;

fn layout() -> Layout {
    owned::owned_layout(Kind::Tex2D, 4, SIZE, SIZE, 1, CHAIN, owned::PAD_X).expect("a layout")
}

/// Texel (x, y) of map `salt`: names the map and the texel.
fn texel(x: u32, y: u32, salt: u8) -> [u8; 4] {
    [x as u8, y as u8, salt, (x / 256 + y / 256 * 2) as u8 ^ 0xa5]
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of 4-byte
/// texels: tiles row-major, a tile's texels row-major.
fn tiled_at(x: u32, y: u32, tw: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * 4) as usize
}

/// The storage's bytes when texel (x, y) of level 0 is `at(x, y)` and the
/// levels below are unspecified (zero).
fn tiled_image(at: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let l = layout();
    let pw = l.level[0].padded_width;
    let mut v = vec![0u8; l.bytes as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let o = tiled_at(x, y, pw);
            v[o..o + 4].copy_from_slice(&at(x, y));
        }
    }
    v
}

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// One map.
struct Map {
    name: GLuint,
    gpu: u64,
    size: usize,
}

/// Make map `salt` on texture unit `unit` with glTexImage2D, linear
/// filtering as terrain's; returns its name and its storage.
fn make_map(unit: u32, salt: u8) -> Map {
    let before = allocations();
    let img: Vec<u8> = (0..SIZE).flat_map(|y| (0..SIZE).flat_map(move |x| texel(x, y, salt))).collect();
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; `img` holds SIZE x SIZE RGBA texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0 + unit);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            SIZE as GLint,
            SIZE as GLint,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            img.as_ptr().cast(),
        );
        glActiveTexture(GL_TEXTURE0);
    }
    no_error("glTexImage2D");
    let bytes = layout().bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for the map: {new:x?}");
    let (gpu, size) = new[0];
    assert_eq!(read_gpu(gpu, bytes), tiled_image(|x, y| texel(x, y, salt)), "map {salt}: tiled at the upload");
    Map { name, gpu, size }
}

/// The terrain program, its samplers on units 0 (height) and 1 (normal).
fn terrain_program() -> GLuint {
    let p = program(VS_TERRAIN, FS_TERRAIN);
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"tDisplacement".as_ptr()), 0);
        glUniform1i(glGetUniformLocation(p, c"tNormal".as_ptr()), 1);
    }
    no_error("terrain program");
    p
}

/// The two maps of terrain, height on unit 0 and normal on unit 1.
fn maps() -> [Map; 2] {
    [make_map(0, 1), make_map(1, 2)]
}

/// What one frame recorded.
struct Frame {
    /// The register writes of the frame's kicks.
    s: Vec<(u32, u32)>,
    /// Allocations made during the frame.
    fresh: Vec<(u64, usize)>,
    /// Cache flushes during the frame, all of them.
    flushes: usize,
}

/// Run `body`, then glFinish, and return what the kicks of that recorded.
fn frame(body: impl FnOnce()) -> Frame {
    let (kicks0, flushes0) = with_platform(|p| (p.kicks.len(), p.flushes.len()));
    let allocs0 = allocations();
    body();
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let s = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "the frame produced no kick");
        p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect()
    });
    let fresh = allocations().into_iter().filter(|a| !allocs0.contains(a)).collect();
    Frame { s, fresh, flushes: flushes0 }
}

/// Check every descriptor the frame programs: each names one of `maps`'
/// storages with Mesa's words for an owned 256x256 RGBA8 2D texture, and
/// each map is named. Returns how many slots name each map.
fn descriptors(f: &Frame, maps: &[Map]) -> Vec<usize> {
    let l = layout();
    let mut named = vec![0usize; maps.len()];
    let mut seen = 0;
    for (slot, desc) in (0..32)
        .filter_map(|k| f.s.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(k)).map(|(_, v)| (k, u64::from(*v))))
    {
        if desc == 0 {
            continue;
        }
        seen += 1;
        let d = words_at(desc, GC_TEXDESC_BYTES / 4);
        let word = |reg: u32| d[reg as usize / 4];
        let lod0 = u64::from(word(texdesc_lod_addr(0)));
        let m = maps
            .iter()
            .position(|m| m.gpu == lod0)
            .unwrap_or_else(|| panic!("slot {slot}: level 0 at 0x{lod0:x}, which is no map's storage (a copy?)"));
        named[m] += 1;
        let m_gpu = maps[m].gpu;
        let c0 = word(GC_TEXDESC_CONFIG0);
        assert_eq!(c0 & texdesc_type(0x7), texdesc_type(GC_TEX_TYPE_2D), "slot {slot}: a 2D texture");
        assert_eq!(
            c0 & texdesc_addressing_mode(0x3),
            texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
            "slot {slot}: read TILED"
        );
        assert_eq!(
            word(GC_TEXDESC_CONFIG1) & texdesc_halign(0x7),
            texdesc_halign(GC_TEXTURE_HALIGN_SIXTEEN),
            "slot {slot}: HALIGN SIXTEEN, the 16x4 padding"
        );
        assert_eq!(word(GC_TEXDESC_LINEAR_STRIDE), l.level[0].pitch, "slot {slot}: the 16-padded row");
        assert_eq!(l.level[0].pitch, SIZE * 4);
        assert_eq!(
            word(GC_TEXDESC_SIZE),
            texdesc_size_width(SIZE) | texdesc_size_height(SIZE),
            "slot {slot}: the map's size"
        );
        assert_eq!(word(GC_TEXDESC_SLICE), l.level[0].layer_stride, "slot {slot}: SLICE, the layer stride");
        for k in 1..u32::from(CHAIN) {
            let a = u64::from(word(texdesc_lod_addr(k)));
            assert!(
                a == 0 || a == m_gpu + u64::from(l.level[k as usize].off),
                "slot {slot}: level {k} at 0x{a:x}, not in the storage's chain"
            );
        }
    }
    assert!(seen > 0, "the frame programs no descriptor");
    named
}

/// No resolve-engine copy names the storage of a map, and the frame made
/// no allocation a tiled copy of a map would take.
fn nothing_copied(f: &Frame, maps: &[Map], what: &str) {
    for m in maps {
        let in_storage = |v: u32| (m.gpu..m.gpu + m.size as u64).contains(&u64::from(v));
        for reg in [GC_RS_SOURCE_ADDR, GC_RS_DEST_ADDR] {
            assert!(
                !f.s.iter().any(|(r, v)| *r == reg && in_storage(*v)),
                "{what}: an RS copy names the map at 0x{:x} (0x{reg:x})",
                m.gpu
            );
        }
    }
    /* a tiled copy of a map's level 0 is at least that level's bytes; the
     * depth surface the pixel engine gets for a render into a map (no depth
     * attachment) is no copy */
    let level0 = (SIZE * SIZE * 4) as usize;
    let depth = |a: &(u64, usize)| {
        f.s.iter().any(|(r, v)| (*r == pe_pipe_depth_addr(0) || *r == pe_pipe_depth_addr(1)) && u64::from(*v) == a.0)
    };
    let copies: Vec<_> = f.fresh.iter().filter(|a| a.1 >= level0 && !depth(a)).collect();
    assert!(copies.is_empty(), "{what}: allocations the size of a tiled copy: {copies:x?}");
}

/// No CPU write reached a map since the frame began: no cache flush of its
/// storage, and its bytes are `want`'s.
fn nothing_tiled(f: &Frame, maps: &[Map], want: &[Vec<u8>], what: &str) {
    for (m, want) in maps.iter().zip(want) {
        let fl = flushes_into(f.flushes, &cpu_range(m.gpu));
        assert!(fl.is_empty(), "{what}: the CPU wrote the map at 0x{:x} ({fl:x?})", m.gpu);
        assert!(read_gpu(m.gpu, want.len()) == *want, "{what}: the map at 0x{:x} changed", m.gpu);
    }
}

/* ---- the cases ---------------------------------------------------------- */

/// Two frames of terrain's draw with its maps unchanged: both sample the
/// maps' own storage, the second copies, tiles and allocates nothing.
#[test]
fn unchanged_vertex_maps_are_sampled_in_place_frame_after_frame() {
    on_gc7000(|| {
        let maps = maps();
        let want: Vec<Vec<u8>> = (1..=2).map(|s| tiled_image(|x, y| texel(x, y, s))).collect();
        let p = terrain_program();
        let refused0 = yakogl::vivante::backend::gc_refused_draws();

        let first = frame(|| quad(p, 64, 64));
        let named = descriptors(&first, &maps);
        assert!(named[0] >= 1, "the vertex stage's height map: {named:?}");
        assert!(named[1] >= 2, "the normal map, in the vertex and the fragment stage: {named:?}");
        nothing_copied(&first, &maps, "frame 1");
        nothing_tiled(&first, &maps, &want, "frame 1");

        let second = frame(|| quad(p, 64, 64));
        descriptors(&second, &maps);
        nothing_copied(&second, &maps, "frame 2");
        nothing_tiled(&second, &maps, &want, "frame 2");
        assert!(second.fresh.is_empty(), "frame 2 allocated {:x?}", second.fresh);
        assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused0, "no draw was refused");
    });
}

/// A glTexSubImage2D between two frames tiles its rectangle into the
/// map's storage, where the next frame samples it, and nothing else moves.
#[test]
fn a_texsubimage_between_frames_updates_the_tiles_in_place() {
    on_gc7000(|| {
        let maps = maps();
        let p = terrain_program();
        frame(|| quad(p, 64, 64));

        /* an odd rectangle across tile edges of the height map */
        let (x0, y0, w, h) = (13u32, 6u32, 7u32, 5u32);
        let patch = |x: u32, y: u32| [0xc0 | (x - x0) as u8, 0x30 | (y - y0) as u8, 0x77, 0xee];
        let rows: Vec<u8> = (y0..y0 + h).flat_map(|y| (x0..x0 + w).flat_map(move |x| patch(x, y))).collect();
        let flushes0 = with_platform(|p| p.flushes.len());
        let allocs0 = allocations();
        // SAFETY: plain GL calls; `rows` holds w x h RGBA texels.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, maps[0].name);
            glTexSubImage2D(
                GL_TEXTURE_2D,
                0,
                x0 as GLint,
                y0 as GLint,
                w as GLsizei,
                h as GLsizei,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                rows.as_ptr().cast(),
            );
        }
        no_error("glTexSubImage2D");
        let inside = |x: u32, y: u32| (x0..x0 + w).contains(&x) && (y0..y0 + h).contains(&y);
        let height = tiled_image(|x, y| if inside(x, y) { patch(x, y) } else { texel(x, y, 1) });
        assert!(read_gpu(maps[0].gpu, height.len()) == height, "the rectangle's tiles hold the new texels, alone");
        assert!(!flushes_into(flushes0, &cpu_range(maps[0].gpu)).is_empty(), "the written tiles are flushed");
        let fresh: Vec<_> = allocations().into_iter().filter(|a| !allocs0.contains(a)).collect();
        assert!(fresh.is_empty(), "the write allocated {fresh:x?}");

        let next = frame(|| quad(p, 64, 64));
        let named = descriptors(&next, &maps);
        assert!(named[0] >= 1, "the next frame samples the height map's storage: {named:?}");
        nothing_copied(&next, &maps, "the frame after the write");
        let want = [height, tiled_image(|x, y| texel(x, y, 2))];
        nothing_tiled(&next, &maps, &want, "the frame after the write");
    });
}

/// Terrain's frame: a render into each map, then the draw whose vertex
/// stage samples them, with no glFinish between. The renders land in the
/// maps' storage, TILED, and the draw samples it there: one kick, no copy,
/// and no allocation in the second frame.
#[test]
fn a_render_into_a_vertex_map_lands_in_place_and_is_sampled_there() {
    on_gc7000(|| {
        let maps = maps();
        let plain = program(VS_PLAIN, FS_PLAIN);
        let p = terrain_program();
        let fbos: Vec<GLuint> = maps
            .iter()
            .map(|m| {
                let mut fbo: GLuint = 0;
                // SAFETY: plain GL calls; the map is complete and RGBA8.
                unsafe {
                    glGenFramebuffers(1, &mut fbo);
                    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
                    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, m.name, 0);
                    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                    glBindFramebuffer(GL_FRAMEBUFFER, 0);
                }
                fbo
            })
            .collect();
        no_error("the maps' framebuffers");
        let refused0 = yakogl::vivante::backend::gc_refused_draws();
        let terrain_frame = || {
            let kicks0 = with_platform(|p| p.kicks.len());
            let finishes0 = yakogl::vivante::backend::gc_finishes();
            let f = frame(|| {
                for fbo in &fbos {
                    // SAFETY: plain GL call.
                    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, *fbo) };
                    quad(plain, SIZE, SIZE);
                }
                // SAFETY: plain GL call.
                unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
                quad(p, 64, 64);
                assert_eq!(
                    yakogl::vivante::backend::gc_finishes(),
                    finishes0,
                    "the draw after the renders waited for the GPU"
                );
            });
            assert_eq!(with_platform(|p| p.kicks.len()), kicks0 + 1, "the renders and the draw are one kick");
            f
        };

        for n in 1..=2 {
            let f = terrain_frame();
            let what = format!("frame {n}");
            for m in &maps {
                let r =
                    f.s.iter()
                        .position(|(r, v)| *r == pe_pipe_color_addr(0) && u64::from(*v) == m.gpu)
                        .unwrap_or_else(|| panic!("{what}: no render into the map at 0x{:x}", m.gpu));
                let stride = f.s[..r].iter().rev().find(|(x, _)| *x == GC_PE_COLOR_STRIDE).map(|(_, v)| *v);
                assert_eq!(stride, Some(layout().level[0].pitch), "{what}: the map's 16-padded row");
                let fmt = f.s[..r].iter().rev().find(|(x, _)| *x == GC_PE_COLOR_FORMAT).map(|(_, v)| *v);
                assert_eq!(fmt.expect("PE_COLOR_FORMAT") & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "{what}: TILED");
            }
            let named = descriptors(&f, &maps);
            assert!(named.iter().all(|n| *n >= 1), "{what}: the draw samples both maps' storage: {named:?}");
            nothing_copied(&f, &maps, &what);
            /* the first render into a map swaps its R and B bytes in place,
             * once for the texture's life (the GL core's `take_pe_order`,
             * the pixel engine's B,G,R,A order); from then on the CPU
             * touches the map no more */
            if n == 2 {
                for m in &maps {
                    let fl = flushes_into(f.flushes, &cpu_range(m.gpu));
                    assert!(fl.is_empty(), "{what}: the CPU wrote the map at 0x{:x} ({fl:x?})", m.gpu);
                }
                assert!(f.fresh.is_empty(), "frame 2 allocated {:x?}", f.fresh);
            }
        }
        assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused0, "no draw was refused");
    });
}

/// A 2D texture whose storage is tiled is an EGLImage source: the image
/// carries the layout and shares the tiles (docs/notes/gc-tiled-storage.md
/// section 6 row 16), allocating nothing; the texels stay where they are, in
/// the pixel engine's B,G,R,A order.
#[test]
fn an_eglimage_of_a_tiled_2d_texture_shares_its_tiles() {
    use yakogl::gl::egl::*;
    use yakogl::gl::egl_consts::*;
    on_gc7000(|| {
        // SAFETY: plain EGL calls with live handles; the lists are
        // EGL_NONE-terminated.
        unsafe {
            let dpy = eglGetDisplay(core::ptr::null_mut());
            assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
            let cfg_list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
            let mut cfg: EGLConfig = core::ptr::null_mut();
            let mut n = 0;
            assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1, "eglChooseConfig");
            assert_eq!(n, 1, "a pbuffer config");
            let pb = [EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE];
            let s = eglCreatePbufferSurface(dpy, cfg, pb.as_ptr());
            assert!(!s.is_null(), "a pbuffer");
            let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
            let c = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_list.as_ptr());
            assert!(!c.is_null(), "a context");
            assert_eq!(eglMakeCurrent(dpy, s, s, c), 1, "eglMakeCurrent");

            let m = make_map(0, 3);
            let allocs0 = allocations();
            let img = eglCreateImageKHR(
                dpy,
                c,
                EGL_GL_TEXTURE_2D as EGLenum,
                m.name as usize as EGLClientBuffer,
                core::ptr::null(),
            );
            assert!(!img.is_null(), "an EGLImage of the tiled texture: 0x{:x}", eglGetError());
            assert_eq!(allocations(), allocs0, "the image allocated nothing (no linear copy)");
            let bgra = |x, y| {
                let [r, g, b, a] = texel(x, y, 3);
                [b, g, r, a]
            };
            assert!(read_gpu(m.gpu, layout().bytes as usize) == tiled_image(bgra), "the same texels in place");
            assert_eq!(eglDestroyImageKHR(dpy, img), 1);

            assert_eq!(eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
            eglDestroyContext(dpy, c);
            eglDestroySurface(dpy, s);
            eglTerminate(dpy);
        }
    });
}
