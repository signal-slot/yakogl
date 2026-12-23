// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the draws of dEQP-GLES3 texture.units
//! that mix many cube maps with 2D textures, or that come after a case
//! whose cubes are gone, sample every cube from its own owned TILED storage
//! (issue #24, docs/notes/gc-tiled-storage.md).
//!
//! The families `gc-units-cube-mixed` (all_units.mixed.3 and .7,
//! all_units.only_cube.1-3) and `gc-units-cube-residual` (all_units.only_cube.0,
//! 2_units.only_cube.3) failed on the X2 with 'Image comparison failed'
//! while each cube was sampled from a tiled copy under a shared budget
//! (src/vivante/tiled_copy.rs): the copies of one draw pushed each other out
//! and the descriptors of the units whose copy was gone named the linear
//! storage. With `vivante::owned::set_enabled(true)` a cube, and any texture
//! of 8-byte or 16-byte texels, is its own TILED resource, as in Mesa's
//! etnaviv. For each shape this file checks, on the stand-in OSAL, that
//!
//! - every sampler slot's descriptor names the storage of the texture on its
//!   unit: TYPE and ADDRESSING TILED, and level `l`'s address the storage's
//!   base plus the layout's offset of level `l`, every level holding that
//!   texture's own texels (the companion slot of a 128-bit cube at each
//!   level's second plane);
//! - no address of a descriptor is outside a live allocation, or inside the
//!   storage of a texture that was deleted or redefined;
//! - no allocation other than a texture's own owned storage holds its texels
//!   tiled: no tiled copy was made.
//!
//! The cases each test stands for:
//!
//! - `cubes_mixed_with_2d_textures_on_all_units`: all_units.mixed.3, .7
//!   (cubes and 2D textures of several formats on all sixteen units);
//! - `fourteen_cubes_in_one_draw`: all_units.only_cube.0-3 (many 128-wide
//!   cubes of RGBA16F, RGB9_E5, RG16UI, RGBA8 and R8_SNORM in one draw);
//! - `an_r8_snorm_and_an_rgb32f_cube`: 2_units.only_cube.3;
//! - `a_case_after_deleted_cubes_samples_only_its_own`: the residual shape,
//!   a texture.units case run after another whose cubes were deleted, and a
//!   cube redefined at another size between two draws.
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_cube_mixed
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashSet};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    GLES_TEXFMT_R8_SNORM, GLES_TEXFMT_RG16UI, GLES_TEXFMT_RGB9E5, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F,
    GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE,
};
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

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs) -------------- */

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

/// One texture of a texture.units case: what GL is told.
#[derive(Clone, Copy)]
struct Spec {
    cube: bool,
    internal: GLenum,
    format: GLenum,
    data_type: GLenum,
    /// The storage format the GL core gives the back end.
    texfmt: u8,
    /// Bytes of one texel as uploaded, and as stored.
    up_bpp: u32,
    st_bpp: u32,
    size: u32,
    /// "samplerCube", "usampler2D", ...
    sampler: &'static str,
}

const fn spec(cube: bool, f: (GLenum, GLenum, GLenum, u8, u32, u32, &'static str), size: u32) -> Spec {
    let (internal, format, data_type, texfmt, up_bpp, st_bpp, sampler) = f;
    Spec { cube, internal, format, data_type, texfmt, up_bpp, st_bpp, size, sampler }
}

/* (internal, format, type, texfmt, upload bpp, storage bpp, sampler prefix) */
type Fmt = (GLenum, GLenum, GLenum, u8, u32, u32, &'static str);
const RGBA8: Fmt = (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, GLES_TEXFMT_RGBA8, 4, 4, "");
const RGBA16F: Fmt = (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, GLES_TEXFMT_RGBA16F, 8, 8, "");
const RGB9E5: Fmt = (GL_RGB9_E5, GL_RGB, GL_UNSIGNED_INT_5_9_9_9_REV, GLES_TEXFMT_RGB9E5, 4, 4, "");
const R8SN: Fmt = (GL_R8_SNORM, GL_RED, GL_BYTE, GLES_TEXFMT_R8_SNORM, 1, 1, "");
const RG16UI: Fmt = (GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT, GLES_TEXFMT_RG16UI, 4, 4, "u");
const RGB32F: Fmt = (GL_RGB32F, GL_RGB, GL_FLOAT, GLES_TEXFMT_RGBA32F, 12, 16, "");

impl Spec {
    fn levels(&self) -> u8 {
        (32 - self.size.leading_zeros()) as u8
    }

    fn faces(&self) -> u32 {
        if self.cube {
            6
        } else {
            1
        }
    }

    /// The back end's layout of the storage, or `None` for a texture the GL
    /// core keeps linear (a plain 2D texture of narrower texels).
    fn layout(&self) -> Option<Layout> {
        let type_ = if self.cube { GLES_TEXTYPE_CUBE } else { GLES_TEXTYPE_2D };
        let layers = if self.cube { 6 } else { 1 };
        owned::layout_of(type_, self.texfmt, self.size, self.size, layers, self.levels())
    }

    fn sampler_type(&self, prefix: &str) -> String {
        format!("{prefix}sampler{}", if self.cube { "Cube" } else { "2D" })
    }
}

/// The bytes of texel (x, y) of `face` of level `l` of texture `id`, as
/// uploaded: they name all of those, so a texel of another texture, level or
/// face is seen. Never all zero; finite halves and floats.
fn texel_up(s: &Spec, id: u32, l: u32, face: u32, x: u32, y: u32) -> Vec<u8> {
    let tag = id * 128 + l * 8 + face;
    match s.up_bpp {
        1 => {
            /* one byte cannot name all of them: a hash of them, so that the
             * 16 bytes of a tile are no other tile's or row's */
            let mut h =
                u64::from(id) << 40 | u64::from(l) << 32 | u64::from(face) << 24 | u64::from(y) << 12 | u64::from(x);
            for m in [0xff51_afd7_ed55_8ccd_u64, 0xc4ce_b9fe_1a85_ec53] {
                h = (h ^ h >> 33).wrapping_mul(m);
            }
            /* never 0, and never 0x80: an SNORM -128 is stored as -127 (both -1.0) */
            let v = ((h ^ h >> 33) % 254) as u32 + 1;
            vec![(v + u32::from(v >= 0x80)) as u8]
        }
        4 => vec![tag as u8, (tag >> 8) as u8 | 0x40, (x + 1) as u8, (y + 1) as u8],
        8 => [tag, x, y, 0x2a].iter().flat_map(|v| ((0x3c00 + v) as u16).to_le_bytes()).collect(),
        _ => [tag, x, y].iter().flat_map(|v| (1.0 + *v as f32).to_le_bytes()).collect(),
    }
}

/// The same texel as stored: RGB32F gains its alpha of 1.0.
fn texel_st(s: &Spec, id: u32, l: u32, face: u32, x: u32, y: u32) -> Vec<u8> {
    let mut t = texel_up(s, id, l, face, x, y);
    if s.st_bpp == 16 && s.up_bpp == 12 {
        t.extend(1.0f32.to_le_bytes());
    }
    t
}

/// Plane 0 of the first 4x4 tile of `face` of level 0 as a TILED resource
/// holds it (the same at any horizontal padding: the first tile starts the
/// layer): the key a tiled copy would hold too.
fn first_tile(s: &Spec, id: u32, face: u32) -> Vec<u8> {
    let pb = s.st_bpp.min(8) as usize;
    (0..4).flat_map(|y| (0..4).flat_map(move |x| texel_st(s, id, 0, face, x, y)[..pb].to_vec())).collect()
}

/// A texture made on a unit: its spec, its GL name, the tag of its texels
/// and the storage its uploads allocated.
struct Made {
    s: Spec,
    id: u32,
    name: GLuint,
    unit: u32,
    /// The owned storage's base and the layout, for an owned texture.
    owned: Option<(u64, Layout)>,
    /// Every allocation the texture's uploads made (its linear chain, for a
    /// texture the GL core keeps).
    allocs: Vec<(u64, usize)>,
}

fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

fn is_live(gpu: u64) -> bool {
    with_platform(|p| p.allocs.range(..=gpu).next_back().is_some_and(|(b, a)| gpu < b + a.size as u64))
}

fn inside(gpu: u64, allocs: &[(u64, usize)]) -> bool {
    allocs.iter().any(|(b, n)| gpu >= *b && gpu < b + *n as u64)
}

/// Upload every level and face of `s` (tag `id`) into the texture named
/// `name` on `unit`, a level and face at a time, as texture.units does.
/// `prev` is the owned storage the texture had before, which a smaller
/// redefinition may keep.
fn upload_into(s: &Spec, id: u32, name: GLuint, unit: u32, prev: Option<(u64, usize)>) -> Made {
    let before = allocations();
    let target = if s.cube { GL_TEXTURE_CUBE_MAP } else { GL_TEXTURE_2D };
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glActiveTexture(GL_TEXTURE0 + unit);
        glBindTexture(target, name);
        for l in 0..u32::from(s.levels()) {
            let n = (s.size >> l).max(1);
            for face in 0..s.faces() {
                let img: Vec<u8> =
                    (0..n).flat_map(|y| (0..n).flat_map(move |x| texel_up(s, id, l, face, x, y))).collect();
                let t = if s.cube { GL_TEXTURE_CUBE_MAP_POSITIVE_X + face } else { GL_TEXTURE_2D };
                let (ni, li) = (n as GLsizei, l as GLint);
                glTexImage2D(t, li, s.internal as GLint, ni, ni, 0, s.format, s.data_type, img.as_ptr().cast());
                no_error(&format!("texture {id}: glTexImage2D level {l} face {face}"));
            }
        }
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    }
    no_error("texture parameters");
    let allocs: Vec<(u64, usize)> = allocations().into_iter().filter(|a| !before.contains(a)).collect();
    let owned = s.layout().map(|layout| {
        let bytes = layout.bytes as usize;
        let st: Vec<_> = allocs.iter().filter(|a| a.1 >= bytes && a.1 < bytes + 4096).collect();
        match (st.len(), prev) {
            (1, _) => (st[0].0, layout),
            (0, Some((base, size))) if size >= bytes && is_live(base) => (base, layout),
            _ => panic!("texture {id}: one allocation of the layout's {bytes} bytes, or its earlier one: {allocs:x?}"),
        }
    });
    if s.layout().is_none() {
        assert!(!allocs.is_empty(), "texture {id}: its uploads allocated its linear storage");
    }
    Made { s: *s, id, name, unit, owned, allocs }
}

fn make(s: &Spec, id: u32, unit: u32) -> Made {
    let mut name: GLuint = 0;
    // SAFETY: plain GL call.
    unsafe { glGenTextures(1, &mut name) };
    upload_into(s, id, name, unit, None)
}

fn delete(m: &Made) {
    // SAFETY: plain GL call.
    unsafe { glDeleteTextures(1, &m.name) };
    no_error("glDeleteTextures");
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// A program that sums one look-up of every texture of `ts`, sampler `s<i>`
/// on its unit, as texture.units' fragment shader does.
fn program(ts: &[Made]) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let mut fs = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    for (i, m) in ts.iter().enumerate() {
        let prefix = if m.s.sampler.is_empty() { "" } else { m.s.sampler };
        fs += &format!("uniform highp {} s{i};\n", m.s.sampler_type(prefix));
    }
    fs += "out vec4 o;\nvoid main() {\n  o = vec4(0.0)";
    for (i, m) in ts.iter().enumerate() {
        let c = if m.s.cube { "vec3(0.3, 0.5, 0.7)" } else { "vec2(0.3, 0.5)" };
        fs += &format!(" + vec4(texture(s{i}, {c}))");
    }
    fs += ";\n}\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed:\n{fs}");
        p
    }
}

/// One quad with program `p` over the textures of `ts`: the last kick's writes.
fn draw(p: GLuint, ts: &[Made]) -> Vec<(u32, u32)> {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(p);
        for (i, m) in ts.iter().enumerate() {
            let name = CString::new(format!("s{i}")).unwrap();
            glUniform1i(glGetUniformLocation(p, name.as_ptr()), m.unit as GLint);
        }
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

/// The words of slot `slot`'s descriptor in the last kick, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

fn word(d: &[u32], reg: u32) -> u32 {
    d[reg as usize / 4]
}

/// The draw's checks: every slot's descriptor names one texture of `ts`
/// (its own storage, every level in it and holding that texture's texels),
/// each texture has its slot (and a 128-bit one its companion), no address
/// is dead or inside `gone`, and no tiled copy of any texture exists.
fn check_draw(what: &str, stream: &[(u32, u32)], ts: &[Made], gone: &[(u64, usize)]) {
    let mut primary = vec![0u32; ts.len()];
    let mut companion = vec![0u32; ts.len()];
    for slot in 0..32 {
        let Some(d) = descriptor(stream, slot) else { continue };
        let lod0 = u64::from(word(&d, texdesc_lod_addr(0)));
        let at = |slot_what: &str| format!("{what}: slot {slot} ({slot_what}, level 0 at 0x{lod0:x})");
        assert!(is_live(lod0), "{}: a dead address", at("any"));
        assert!(!inside(lod0, gone), "{}: inside the storage of a deleted or redefined texture", at("any"));
        /* whose: an owned base, or a plane of it, or a linear chain */
        let hit = ts.iter().enumerate().find_map(|(i, m)| match m.owned {
            Some((base, _)) if lod0 == base => Some((i, false)),
            Some((base, layout)) if layout.second_plane_offset(0).map(|p1| base + u64::from(p1)) == Some(lod0) => {
                Some((i, true))
            }
            Some(_) => None,
            None => inside(lod0, &m.allocs).then_some((i, false)),
        });
        let (i, second) = hit.unwrap_or_else(|| panic!("{}: no texture of the draw", at("?")));
        let m = &ts[i];
        let who = at(&format!("texture {} on unit {}", m.id, m.unit));
        if second {
            companion[i] += 1;
        } else {
            primary[i] += 1;
        }
        let want_type = if m.s.cube { GC_TEX_TYPE_CUBE_MAP } else { GC_TEX_TYPE_2D };
        assert_eq!(word(&d, GC_TEXDESC_CONFIG0) & texdesc_type(0xf), texdesc_type(want_type), "{who}: TYPE");
        assert_eq!(
            word(&d, GC_TEXDESC_SIZE),
            texdesc_size_width(m.s.size) | texdesc_size_height(m.s.size),
            "{who}: the level-0 size"
        );
        let Some((base, layout)) = m.owned else { continue };
        assert_eq!(
            word(&d, GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
            texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
            "{who}: ADDRESSING TILED"
        );
        assert_eq!(word(&d, GC_TEXDESC_SLICE), layout.level[0].layer_stride, "{who}: SLICE");
        let pb = layout.plane_bpp() as usize;
        let half = if second { pb..2 * pb } else { 0..pb };
        for l in 0..layout.levels {
            let lv = &layout.level[usize::from(l)];
            let plane = if second { layout.second_plane_offset(l).unwrap() } else { 0 };
            let a = u64::from(word(&d, texdesc_lod_addr(u32::from(l))));
            assert_eq!(a, base + u64::from(lv.off + plane), "{who}: level {l}'s address");
            assert!(is_live(a) && !inside(a, gone), "{who}: level {l} at a dead or stale address");
            for face in 0..m.s.faces() {
                let o = a + u64::from(face * lv.layer_stride);
                let want = texel_st(&m.s, m.id, u32::from(l), face, 0, 0)[half.clone()].to_vec();
                assert_eq!(read_gpu(o, pb), want, "{who}: level {l} face {face}'s first texel");
            }
        }
        for face in 0..m.s.faces() {
            let o = base + u64::from(face * layout.level[0].layer_stride);
            assert_eq!(read_gpu(o, 16 * pb), first_tile(&m.s, m.id, face), "{who}: face {face}'s first tile");
        }
    }
    for (i, m) in ts.iter().enumerate() {
        assert_eq!(primary[i], 1, "{what}: texture {} on unit {} has one slot", m.id, m.unit);
        let wide = m.owned.is_some_and(|(_, l)| l.bpp == 16);
        assert_eq!(companion[i], u32::from(wide), "{what}: texture {}'s companion slots", m.id);
    }
    no_tiled_copy(what, ts);
}

/// No allocation but a texture's own owned storage holds the first tile of
/// any face of it: neither a twin of an owned texture nor of a linear one.
fn no_tiled_copy(what: &str, ts: &[Made]) {
    let mut keys: Vec<(Vec<u8>, &Made)> = Vec::new();
    for m in ts {
        for face in 0..m.s.faces() {
            keys.push((first_tile(&m.s, m.id, face), m));
        }
    }
    let heads: HashSet<[u8; 16]> = keys.iter().map(|(k, _)| k[..16].try_into().unwrap()).collect();
    for (a, size) in allocations() {
        let mem = read_gpu(a, size);
        for off in (0..size.saturating_sub(15)).step_by(16) {
            let head: [u8; 16] = mem[off..off + 16].try_into().unwrap();
            if !heads.contains(&head) {
                continue;
            }
            for (k, m) in &keys {
                if mem[off..].starts_with(k) && m.owned.map(|(b, _)| b) != Some(a) {
                    panic!(
                        "{what}: the allocation at 0x{a:x} ({size} bytes) holds texture {}'s texels tiled at +0x{off:x}: a copy",
                        m.id
                    );
                }
            }
        }
    }
}

/// Make `specs` on units 0.., draw them twice (the second time the first
/// draw's kick has completed) and check both draws.
fn units_case(what: &str, specs: &[Spec], first_id: u32, gone: &[(u64, usize)]) -> Vec<Made> {
    let ts: Vec<Made> = specs.iter().enumerate().map(|(u, s)| make(s, first_id + u as u32, u as u32)).collect();
    let p = program(&ts);
    for pass in 0..2 {
        let stream = draw(p, &ts);
        check_draw(&format!("{what} draw {pass}"), &stream, &ts, gone);
    }
    ts
}

/* ---- the cases ---------------------------------------------------------- */

/// all_units.mixed.3 and .7: cube maps and 2D textures of several formats
/// on all sixteen fragment units of one draw. The plain RGBA8 2D textures
/// stay linear; the RGBA16F 2D ones are owned like the cubes.
#[test]
fn cubes_mixed_with_2d_textures_on_all_units() {
    on_gc7000(|| {
        let mut units: GLint = 0;
        // SAFETY: plain GL call.
        unsafe { glGetIntegerv(GL_MAX_TEXTURE_IMAGE_UNITS, &mut units) };
        assert_eq!(units, 16, "texture.units' all_units draws GL_MAX_TEXTURE_IMAGE_UNITS units");
        let cubes = [RGBA8, RGBA16F, RGB9E5, R8SN];
        let flats = [RGBA8, RGBA16F];
        let specs: Vec<Spec> = (0..16)
            .map(|u| match u % 2 {
                0 => spec(true, cubes[u / 2 % 4], 32 >> (u / 8)),
                _ => spec(false, flats[u / 2 % 2], 64 >> (u / 8)),
            })
            .collect();
        units_case("mixed", &specs, 1, &[]);
    });
}

/// all_units.only_cube.0-3: fourteen 128-wide cube maps in one draw, of the
/// formats those cases drew (RGBA16F, RGB9_E5, RG16UI, RGBA8, R8_SNORM).
/// Under the old budget these copies did not all fit.
#[test]
fn fourteen_cubes_in_one_draw() {
    on_gc7000(|| {
        let fmts = [RGBA16F, RGB9E5, RG16UI, RGBA8, R8SN];
        let specs: Vec<Spec> = (0..14).map(|u| spec(true, fmts[u % 5], 128)).collect();
        units_case("only_cube", &specs, 1, &[]);
    });
}

/// 2_units.only_cube.3: an R8_SNORM and an RGB32F cube map, the second
/// sampled as two G32R32 planes through a companion slot.
#[test]
fn an_r8_snorm_and_an_rgb32f_cube() {
    on_gc7000(|| {
        units_case("2_units", &[spec(true, R8SN, 64), spec(true, RGB32F, 64)], 1, &[]);
    });
}

/// The residual shape: texture.units runs its cases one after another in
/// one context. A case of many cubes is drawn and its textures deleted;
/// the next case's cubes, on the same units, are each sampled from their
/// own storage and never from the deleted ones'. Then one of them is
/// redefined at another size (all its levels and faces again): the next
/// draw names the new storage with the new size's level table, not the
/// earlier contents.
#[test]
fn a_case_after_deleted_cubes_samples_only_its_own() {
    on_gc7000(|| {
        let fmts = [RGBA16F, RGB9E5, RGBA8, R8SN];
        let first: Vec<Spec> = (0..12).map(|u| spec(true, fmts[u % 4], 64)).collect();
        let old = units_case("first case", &first, 1, &[]);
        let mut gone: Vec<(u64, usize)> = Vec::new();
        for m in &old {
            gone.extend(m.owned.map(|(b, l)| (b, l.bytes as usize)));
            delete(m);
        }
        let next = [spec(true, RGBA16F, 32), spec(false, RGBA8, 16), spec(true, R8SN, 16), spec(true, RGB9E5, 8)];
        let mut ts = units_case("next case", &next, 20, &gone);

        /* cube 0 again at another size and with other texels */
        let m = &ts[0];
        let (base, layout) = m.owned.expect("an RGBA16F cube is owned");
        let redefined = upload_into(&spec(true, RGBA16F, 16), 40, m.name, m.unit, Some((base, layout.bytes as usize)));
        /* a new allocation, or the earlier one rewritten in place: either
         * way its levels are the new size's and its texels the new ones */
        if redefined.owned.map(|o| o.0) != Some(base) {
            gone.push((base, layout.bytes as usize));
        }
        ts[0] = redefined;
        let p = program(&ts);
        for pass in 0..2 {
            let stream = draw(p, &ts);
            check_draw(&format!("after the redefinition, draw {pass}"), &stream, &ts, &gone);
        }
    });
}
