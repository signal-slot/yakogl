// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGenerateMipmap on the Mali arch 10 (CSF, Valhall) back end is drawn by
//! the GPU (src/mali/mipmap.rs, plan #634 item mali-mipmap): the passes of a
//! chain, their order against the draws before and after, and every cause
//! the chain is left to the GL core's CPU filter for.
//!
//! The rig is that of tests/es3_msaa_mali_order.rs: the REAL Mali back end
//! over a mock OSAL whose buffers have GPU addresses of their own and whose
//! submit runs a model of the stream. The model follows the register moves;
//! every RUN_IDVS is a draw, known by the texture and sampler its fragment
//! resource table names; every RUN_FRAGMENT is a frame, known by its
//! framebuffer descriptor. A frame starts from its clear colour (or, with a
//! preload, from what its target holds); a draw that samples a texture is
//! taken as the mipmap quad (the target's texel centres, one bilinear
//! CLAMP_TO_EDGE sample each of the plane the descriptor names); a draw that
//! samples none fills the target with [`FILL`]. No shader runs.
//! HOST-ONLY: the model, not the G610, executes the descriptors
//! (BOARD-UNVERIFIED; the board run is item t6-mip-run).
//!
//! What it pins:
//!
//! - a chain is one frame a level, each level's target at its place in the
//!   storage on the chain's row pitch, sampling the level above alone
//!   (one level, LINEAR, CLAMP_TO_EDGE), all in one kick, and the levels
//!   hold the box filter of level 0; a NPOT chain follows the floor rule;
//!   an RGB565 upload is RGBA8 storage and takes the same path;
//! - order: the chain's frames follow, in the same kick, the frame whose
//!   draw rendered level 0, and a later draw that samples the texture is in
//!   a later kick; glGenerateMipmap submits one kick and waits for nothing;
//!   a chain that does not fit what its frame left of the stream goes on in
//!   the next kick, every level still drawn in order;
//! - the CPU's next write of a level waits for the chain's kick
//!   (`return_mipmap_chain`);
//! - each fallback answers 0, counts under its own name
//!   (`mipmap::refusals`) and draws nothing: another format, another
//!   texture type, a chain the back end does not lay out, rows or an
//!   address off 64 bytes, a level's draw refused, a kick that does not
//!   submit, and a back end without its mipmap program, through GL, where
//!   the CPU filter then makes the chain as before.
//!
//! The arch-7 fallback is not reached here, since this rig brings arch 10
//! up: tools/mali/panfrost/tests/gl_caps.rs has it, on the mock G31 over the
//! real bring-up (an arch-7 GPU's table has no entry, src/mali/backend.rs
//! `jm_table`, so glGenerateMipmap there is the CPU filter and counts
//! nothing, and the entry called all the same answers 0 under
//! `mipmap::NOT_ARCH10`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_generate_mipmap
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesTextureBind, *};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::backend::mipmap;
use yakogl::mali::backend::{mali_counters, mali_init, mali_shutdown};
use yakogl::mali::cs::Instr;
use yakogl::mali::genxml::v10::*;
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OsalMaliKick, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/// What the model writes for a draw that samples no texture.
const FILL: [u8; 4] = [64, 128, 191, 255];

/* ---- the mock OSAL and the model ----------------------------------------- */

const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

static ALLOCS: AtomicU64 = AtomicU64::new(0);
/// Fences handed out, and the newest the OSAL says completed.
static FENCES: AtomicI64 = AtomicI64::new(0);
static COMPLETED: AtomicI64 = AtomicI64::new(0);
/// A kick completes only when it is waited for.
static LAG: AtomicBool = AtomicBool::new(false);
/// Every wait times out.
static WAIT_FAILS: AtomicBool = AtomicBool::new(false);
/// Every submit fails.
static SUBMIT_FAILS: AtomicBool = AtomicBool::new(false);
/// Waits the OSAL was asked for.
static WAITS: AtomicU64 = AtomicU64::new(0);
/// Every live buffer: (GPU VA, CPU address, size).
static BUFFERS: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());
/// Every frame the model executed, in order.
static FRAMES: Mutex<Vec<Frame>> = Mutex::new(Vec::new());

/// The texture a draw's fragment stage samples, as its descriptors say.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sampled {
    /// Level 0's plane.
    gpu: u64,
    row_stride: u32,
    w: u32,
    h: u32,
    levels: u32,
    linear: bool,
    clamp: bool,
    mipmapped: bool,
}

/// One frame (RUN_FRAGMENT) as the model read and executed it.
#[derive(Clone, Debug)]
struct Frame {
    /// The submit that held it, counted from 1.
    kick: i64,
    gpu: u64,
    row_stride: u32,
    w: u32,
    h: u32,
    preload: bool,
    /// Its draws: the texture each samples, if any.
    draws: Vec<Option<Sampled>>,
}

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let n = ALLOCS.fetch_add(1, Ordering::Relaxed) + 1;
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8).max(1)].into_boxed_slice()).as_mut_ptr() as usize;
    let gpu = 0x40_0000_0000 + n * (16 << 20);
    BUFFERS.lock().unwrap().push((gpu, cpu, size));
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu: cpu as *mut c_void, gpu, phys: 0, size, impl_: gpu as *mut c_void } };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor. The buffer stays readable: a kick
    // the model has yet to run may name it.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}
unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    if SUBMIT_FAILS.load(Ordering::Relaxed) {
        return -5;
    }
    assert_eq!(len, core::mem::size_of::<OsalMaliKick>());
    // SAFETY: the back end's kick descriptor.
    let k = unsafe { &*kick.cast::<OsalMaliKick>() };
    let fence = FENCES.fetch_add(1, Ordering::Relaxed) + 1;
    execute(k.stream_gpu, k.stream_bytes as usize, fence);
    if !LAG.load(Ordering::Relaxed) {
        COMPLETED.store(fence, Ordering::Relaxed);
    }
    fence
}
unsafe extern "C" fn m_wait(fence: i64, _timeout_us: i64) -> i32 {
    WAITS.fetch_add(1, Ordering::Relaxed);
    if WAIT_FAILS.load(Ordering::Relaxed) {
        return -110;
    }
    COMPLETED.fetch_max(fence, Ordering::Relaxed);
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    COMPLETED.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    // SAFETY: the caller's buffer of `sz` bytes.
    unsafe {
        match what {
            OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => {
                *out.cast::<OsalMaliGpu>() = OsalMaliGpu::T6
            }
            OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => {
                *out.cast::<OsalMaliHeap>() = HEAP
            }
            _ => return -ENOTSUP,
        }
    }
    0
}
/// The library only calls the log hook as `log("%s", line)`.
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: a NUL-terminated line.
    eprintln!("osal log: {}", unsafe { core::ffi::CStr::from_ptr(line) }.to_string_lossy());
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    // SAFETY: see `m_log`: a two-pointer function has the variadic one's
    // calling convention for these arguments.
    log: Some(unsafe {
        core::mem::transmute::<
            unsafe extern "C" fn(*const c_char, *const c_char),
            unsafe extern "C" fn(*const c_char, ...),
        >(m_log)
    }),
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The CPU address of `len` bytes at GPU address `gpu`.
fn cpu_of(gpu: u64, len: usize) -> *mut u8 {
    let b = BUFFERS.lock().unwrap();
    let &(base, cpu, _) = b
        .iter()
        .find(|&&(base, _, size)| gpu >= base && gpu + len as u64 <= base + size as u64)
        .unwrap_or_else(|| panic!("no buffer holds 0x{gpu:x}+{len}"));
    (cpu + (gpu - base) as usize) as *mut u8
}

fn read<const N: usize>(gpu: u64) -> [u8; N] {
    // SAFETY: a live buffer holds the range (`cpu_of`).
    unsafe { core::ptr::read_unaligned(cpu_of(gpu, N) as *const [u8; N]) }
}

fn put(gpu: u64, p: [u8; 4]) {
    // SAFETY: a live buffer holds the range (`cpu_of`).
    unsafe { core::ptr::write_unaligned(cpu_of(gpu, 4) as *mut [u8; 4], p) }
}

/// The texture and sampler of the fragment stage's resource table at the
/// SRT register value `srt` (table 4 the textures, table 3 the samplers:
/// src/mali/frame.rs `TABLE_TEXTURE`, `TABLE_SAMPLER`), if it has one.
fn sampled_of(srt: u64) -> Option<Sampled> {
    let table = srt & !63;
    if table == 0 {
        return None;
    }
    let entry = |i: u64| Resource::unpack(&read::<{ Resource::LENGTH }>(table + i * Resource::LENGTH as u64)).unwrap();
    let (textures, samplers) = (entry(4), entry(3));
    if textures.address == 0 || textures.size == 0 {
        return None;
    }
    let tex = Texture::unpack(&read::<{ Texture::LENGTH }>(textures.address)).unwrap();
    let plane = GenericPlane::unpack(&read::<32>(tex.surfaces)).unwrap();
    let s = Sampler::unpack(&read::<{ Sampler::LENGTH }>(samplers.address)).unwrap();
    Some(Sampled {
        gpu: plane.pointer,
        row_stride: plane.row_stride,
        w: tex.width,
        h: tex.height,
        levels: tex.levels,
        linear: !s.minify_nearest && !s.magnify_nearest,
        clamp: s.wrap_mode_s == WrapMode::CLAMP_TO_EDGE && s.wrap_mode_t == WrapMode::CLAMP_TO_EDGE,
        mipmapped: s.mipmap_mode != MipmapMode::NONE,
    })
}

/// Run the stream at `gpu` as the GPU would, for what the tests read.
fn execute(gpu: u64, len: usize, kick: i64) {
    // SAFETY: a live buffer holds the stream (`cpu_of`).
    let raw = unsafe { core::slice::from_raw_parts(cpu_of(gpu, len), len).to_vec() };
    let mut regs = [0u32; 128];
    let mut draws = Vec::new();
    for w in raw.as_chunks::<8>().0 {
        match Instr::decode(u64::from_le_bytes(*w)) {
            Ok(Instr::Move48(m)) => {
                regs[m.destination as usize] = m.immediate as u32;
                regs[m.destination as usize + 1] = (m.immediate >> 32) as u32;
            }
            Ok(Instr::Move32(m)) => regs[m.destination as usize] = m.immediate,
            Ok(Instr::RunIdvs(_)) => draws.push(sampled_of(u64::from(regs[4]) | u64::from(regs[5]) << 32)),
            Ok(Instr::RunFragment(_)) => {
                let ptr = u64::from(regs[40]) | u64::from(regs[41]) << 32;
                let f = run_frame(ptr, core::mem::take(&mut draws), kick);
                FRAMES.lock().unwrap().push(f);
            }
            _ => {}
        }
    }
}

/// One bilinear CLAMP_TO_EDGE sample of `s`'s level 0 at (`u`, `v`) texels.
fn bilinear(s: &Sampled, u: f32, v: f32) -> [u8; 4] {
    let at = |x: i64, y: i64| {
        let (x, y) = (x.clamp(0, i64::from(s.w) - 1) as u64, y.clamp(0, i64::from(s.h) - 1) as u64);
        read::<4>(s.gpu + y * u64::from(s.row_stride) + 4 * x)
    };
    let (x0, y0) = ((u - 0.5).floor(), (v - 0.5).floor());
    let (fx, fy) = (u - 0.5 - x0, v - 0.5 - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (p00, p10, p01, p11) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
    core::array::from_fn(|c| {
        let top = f32::from(p00[c]) * (1.0 - fx) + f32::from(p10[c]) * fx;
        let bottom = f32::from(p01[c]) * (1.0 - fx) + f32::from(p11[c]) * fx;
        (top * (1.0 - fy) + bottom * fy + 0.5) as u8
    })
}

fn run_frame(ptr: u64, draws: Vec<Option<Sampled>>, kick: i64) -> Frame {
    let fbd = ptr & !0x3f;
    let params = FramebufferParameters::unpack(&read::<64>(fbd)).unwrap();
    let ext = fbd + Framebuffer::LENGTH as u64;
    let rt_at = ext + if ptr & 2 != 0 { 64 } else { 0 };
    let rt = RgbRenderTarget::unpack_as(&read::<64>(rt_at), &["Writeback Format"]).unwrap();
    let preload = params.pre_frame_0 != PrePostFrameShaderMode::NEVER;
    let (w, h, b) = (params.width, params.height, rt.writeback_buffer);
    assert_eq!(params.sample_count, 1);
    let at = |x: u32, y: u32| b.base + u64::from(y) * u64::from(b.row_stride) + 4 * u64::from(x);
    /* the tile buffer, written back whole at the end: a draw reads its
     * texture as the frames before left it */
    let mut tile: Vec<[u8; 4]> = (0..w * h)
        .map(|i| if preload { read::<4>(at(i % w, i / w)) } else { rt.clear.color_0.to_le_bytes() })
        .collect();
    for d in &draws {
        for y in 0..h {
            for x in 0..w {
                tile[(y * w + x) as usize] = match d {
                    Some(s) => {
                        bilinear(s, (x as f32 + 0.5) / w as f32 * s.w as f32, (y as f32 + 0.5) / h as f32 * s.h as f32)
                    }
                    None => FILL,
                };
            }
        }
    }
    for (i, px) in tile.iter().enumerate() {
        put(at(i as u32 % w, i as u32 / w), *px);
    }
    Frame { kick, gpu: b.base, row_stride: b.row_stride, w, h, preload, draws }
}

/* ---- the table: the Mali's, its mipmap entry recorded -------------------- */

/// A `generate_mipmap` the GL core made: the binding, the chain's levels and
/// the Mali's answer.
static OFFERS: Mutex<Vec<(Bind, u32, i32)>> = Mutex::new(Vec::new());

/// A binding the GL core handed over (the pointer in it is not followed).
#[derive(Clone, Copy)]
struct Bind(GlesTextureBind);
// SAFETY: the copy's CPU pointer is carried, never read.
unsafe impl Send for Bind {}

unsafe extern "C" fn w_generate(b: *const GlesTextureBind, levels: u32) -> i32 {
    // SAFETY: the GL core's contract, passed on.
    let rc = unsafe { mipmap::mali_generate_mipmap(b, levels) };
    // SAFETY: the GL core hands a live binding.
    OFFERS.lock().unwrap().push((Bind(unsafe { *b }), levels, rc));
    rc
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            let mut t = core::ptr::read(&yakogl::mali::backend::yakogl_backend_mali);
            assert!(t.generate_mipmap.is_some() && t.return_mipmap_chain.is_some(), "the Mali's table has the entry");
            t.generate_mipmap = Some(w_generate);
            backend::g_backend = Box::leak(Box::new(t));
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(mali_init(), 0);
            assert!(!yakogl::gl::context::gl_context_create(64, 64).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_DEPTH_TEST);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    FRAMES.lock().unwrap().clear();
    OFFERS.lock().unwrap().clear();
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn frames() -> Vec<Frame> {
    FRAMES.lock().unwrap().clone()
}

fn offers() -> Vec<(Bind, u32, i32)> {
    OFFERS.lock().unwrap().clone()
}

/// (kicks, waits) of the back end.
fn counters() -> (u32, u32) {
    let (mut k, mut w) = (0, 0);
    // SAFETY: two writable integers.
    unsafe { mali_counters(&mut k, &mut w) };
    (k, w)
}

/* ---- GL helpers ---------------------------------------------------------- */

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
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
        p
    }
}

/// A program that samples no texture (the model writes [`FILL`] for it).
fn plain_program() -> GLuint {
    program(
        "attribute vec4 p;\nvoid main() { gl_Position = p; }\n",
        "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.25, 0.5, 0.75, 1.0); }\n",
    )
}

/// A program that samples the texture of unit 0.
fn textured_program() -> GLuint {
    program(
        "attribute vec4 p;\nvarying vec2 uv;\nvoid main() { gl_Position = p; uv = p.xy * 0.5 + 0.5; }\n",
        "precision mediump float;\nuniform sampler2D t;\nvarying vec2 uv;\nvoid main() { gl_FragColor = texture2D(t, uv); }\n",
    )
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// One quad over the bound framebuffer; nothing is flushed.
fn draw_quad() {
    // SAFETY: `QUAD` is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(err(), GL_NO_ERROR, "the draw");
}

/// The texel of level 0 at (x, y) the tests upload.
fn texel(x: u32, y: u32) -> [u8; 4] {
    [(x * 7 + y * 3) as u8, (x * 5) as u8 ^ (y * 11) as u8, (255 - x - 2 * y) as u8, 255]
}

/// A bound 2D texture of `w` x `h` RGBA8 texels, [`texel`] each (or, `None`,
/// storage alone), minified through its mipmaps.
fn texture(w: u32, h: u32, filled: bool) -> GLuint {
    let px: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| texel(x, y))).collect();
    let mut t = 0;
    // SAFETY: room for one name; `px` holds w x h RGBA8 texels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let data = if filled { px.as_ptr() as *const c_void } else { core::ptr::null() };
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            w as GLsizei,
            h as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            data,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
    }
    assert_eq!(err(), GL_NO_ERROR, "the {w}x{h} texture");
    t
}

fn generate() {
    // SAFETY: plain GL call on the bound texture.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(err(), GL_NO_ERROR, "glGenerateMipmap");
}

fn delete_texture(t: GLuint) {
    // SAFETY: a name this test made.
    unsafe {
        glFinish();
        glDeleteTextures(1, &t);
    }
}

/// The levels of the chain of binding `b`: (address, width, height), each
/// level on 64 bytes after the one before, on level 0's pitch (the Mali's
/// `mip_level_align`; src/mali/backend.rs `level_at`).
fn chain_of(b: &GlesTextureBind, levels: u32) -> Vec<(u64, u32, u32)> {
    let pitch = u64::from(b.stride_texels) * 4;
    let mut off = 0u64;
    (0..levels)
        .map(|l| {
            off = off.next_multiple_of(64);
            let (w, h) = ((b.width >> l).max(1), (b.height >> l).max(1));
            let at = (b.base_gpu + off, w, h);
            off += pitch * u64::from(h);
            at
        })
        .collect()
}

/// Level `l` of the chain as the storage holds it, row by row.
fn level_texels(b: &GlesTextureBind, chain: &[(u64, u32, u32)], l: usize) -> Vec<[u8; 4]> {
    let (gpu, w, h) = chain[l];
    let pitch = u64::from(b.stride_texels) * 4;
    (0..h).flat_map(|y| (0..w).map(move |x| read::<4>(gpu + u64::from(y) * pitch + 4 * u64::from(x)))).collect()
}

/// The 2x2 box filter of a `w` x `h` level (round half up; a side of 1 is
/// not halved), the GL core's CPU filter on a power-of-two chain.
fn boxed(src: &[[u8; 4]], w: u32, h: u32) -> Vec<[u8; 4]> {
    let (dw, dh) = ((w / 2).max(1), (h / 2).max(1));
    let (sx, sy) = (if w > 1 { 2 } else { 1 }, if h > 1 { 2 } else { 1 });
    (0..dh)
        .flat_map(|y| (0..dw).map(move |x| (x, y)))
        .map(|(x, y)| {
            core::array::from_fn(|c| {
                let mut sum = 0u32;
                for j in 0..sy {
                    for i in 0..sx {
                        sum += u32::from(src[((y * sy + j) * w + x * sx + i) as usize][c]);
                    }
                }
                ((sum + sx * sy / 2) / (sx * sy)) as u8
            })
        })
        .collect()
}

/// The frames of one chain, as the module says a chain's are: one a level,
/// each into its level at the chain's pitch, started by a clear, with one
/// draw that samples the level above alone, LINEAR and CLAMP_TO_EDGE.
#[track_caller]
fn assert_chain_frames(f: &[Frame], b: &GlesTextureBind, chain: &[(u64, u32, u32)]) {
    assert_eq!(f.len(), chain.len() - 1, "one frame a level above 0");
    for (l, fr) in f.iter().enumerate().map(|(i, fr)| (i + 1, fr)) {
        let (gpu, w, h) = chain[l];
        assert_eq!((fr.gpu, fr.w, fr.h), (gpu, w, h), "level {l}'s target");
        assert_eq!(fr.row_stride, b.stride_texels * 4, "level {l} on the chain's pitch");
        assert!(!fr.preload, "level {l} starts from a clear, not from what it held");
        let (sgpu, sw, sh) = chain[l - 1];
        let want = Sampled {
            gpu: sgpu,
            row_stride: b.stride_texels * 4,
            w: sw,
            h: sh,
            levels: 1,
            linear: true,
            clamp: true,
            mipmapped: false,
        };
        assert_eq!(fr.draws, [Some(want)], "level {l} is one quad that samples level {}", l - 1);
        assert_eq!(fr.kick, f[0].kick, "the chain is one kick");
    }
}

/* ---- the path ------------------------------------------------------------ */

#[test]
fn a_chain_is_one_pass_a_level_in_one_kick_and_holds_the_box_filter() {
    let _g = context();
    let (made, refused) = mipmap::mip_chains();
    let t = texture(64, 32, true);
    let (kicks, waits) = counters();
    generate();
    assert_eq!(counters(), (kicks + 1, waits), "one kick, and no wait for it");
    let o = offers();
    assert_eq!(o.len(), 1, "one offer");
    let (Bind(b), levels, rc) = o[0];
    assert_eq!((levels, rc), (7, 1), "the whole chain is the back end's");
    assert_eq!(mipmap::mip_chains(), (made + 1, refused), "counted as a GPU chain");
    let chain = chain_of(&b, levels);
    assert_chain_frames(&frames(), &b, &chain);
    /* the levels in the storage: the box filter of level 0, to one step
     * (the GPU rounds the average its own way) */
    let mut want: Vec<[u8; 4]> = (0..32).flat_map(|y| (0..64).map(move |x| texel(x, y))).collect();
    assert_eq!(level_texels(&b, &chain, 0), want, "level 0 is as uploaded");
    for l in 1..levels as usize {
        let (_, w, h) = chain[l - 1];
        want = boxed(&want, w, h);
        let got = level_texels(&b, &chain, l);
        assert_eq!(got.len(), want.len());
        for (i, (g, w)) in got.iter().zip(&want).enumerate() {
            assert!((0..4).all(|c| g[c].abs_diff(w[c]) <= 1), "level {l} texel {i}: {g:?} want {w:?}");
        }
    }
    delete_texture(t);
}

#[test]
fn a_npot_chain_follows_the_floor_rule_down_to_one_texel() {
    let _g = context();
    let t = texture(100, 75, true);
    generate();
    let (Bind(b), levels, rc) = offers()[0];
    assert_eq!(rc, 1);
    /* 100x75, 50x37, 25x18, 12x9, 6x4, 3x2, 1x1 */
    assert_eq!(levels, 7);
    let chain = chain_of(&b, levels);
    let sizes: Vec<(u32, u32)> = chain.iter().map(|&(_, w, h)| (w, h)).collect();
    assert_eq!(sizes, [(100, 75), (50, 37), (25, 18), (12, 9), (6, 4), (3, 2), (1, 1)]);
    assert_chain_frames(&frames(), &b, &chain);
    delete_texture(t);
}

#[test]
fn an_rgb565_upload_is_rgba8_storage_and_takes_the_gpu_path() {
    let _g = context();
    let px = vec![0x7befu16; 16 * 16];
    let mut t = 0;
    // SAFETY: room for one name; `px` holds 16 x 16 565 texels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGB as GLint,
            16,
            16,
            0,
            GL_RGB,
            GL_UNSIGNED_SHORT_5_6_5,
            px.as_ptr() as *const c_void,
        );
    }
    assert_eq!(err(), GL_NO_ERROR);
    let (made, refused) = mipmap::mip_chains();
    generate();
    let o = offers();
    assert_eq!(o.len(), 1, "the GL core offers the chain");
    let (Bind(b), levels, rc) = o[0];
    assert_eq!((b.format, levels, rc), (GLES_TEXFMT_RGBA8, 5, 1));
    assert_eq!(mipmap::mip_chains(), (made + 1, refused));
    let chain = chain_of(&b, levels);
    assert_chain_frames(&frames(), &b, &chain);
    /* one colour everywhere stays that colour in every level */
    let first = level_texels(&b, &chain, 0)[0];
    assert_eq!(first[3], 255);
    for l in 1..levels as usize {
        assert!(level_texels(&b, &chain, l).iter().all(|p| *p == first), "level {l}");
    }
    delete_texture(t);
}

/* ---- order ---------------------------------------------------------------- */

#[test]
fn the_chain_follows_the_draw_into_level_0_in_its_kick_and_a_later_draw_is_a_later_kick() {
    let _g = context();
    let t = texture(32, 32, false);
    let plain = plain_program();
    let mut fb = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, 32, 32);
    }
    /* the draw that renders level 0 stays in the open frame */
    draw_quad();
    assert!(frames().is_empty(), "nothing is submitted by the draw");
    let (kicks, waits) = counters();
    generate();
    assert_eq!(counters(), (kicks + 1, waits), "the frame and its chain are one kick; nothing is waited for");
    let (Bind(b), levels, rc) = offers()[0];
    assert_eq!((levels, rc), (6, 1));
    let chain = chain_of(&b, levels);
    let f = frames();
    assert_eq!(f.len(), levels as usize, "the frame that rendered level 0, then a frame a level");
    assert_eq!((f[0].gpu, f[0].w, f[0].h), chain[0], "first the frame into level 0");
    assert_eq!(f[0].draws, [None], "with the application's draw");
    assert_chain_frames(&f[1..], &b, &chain);
    assert_eq!(f[0].kick, f[1].kick, "in the same kick");
    /* run in that order, every level holds what the draw rendered */
    for l in 0..levels as usize {
        assert!(
            level_texels(&b, &chain, l).iter().all(|p| *p == FILL),
            "level {l} is filtered from the draw's level 0"
        );
    }
    /* a later draw that samples the texture: a later kick, the whole chain */
    let textured = textured_program();
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, 64, 64);
    }
    draw_quad();
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let f = frames();
    assert_eq!(f.len(), levels as usize + 1);
    let last = &f[levels as usize];
    assert!(last.kick > f[0].kick, "the sampling draw is in a kick after the chain's");
    let s = last.draws.iter().flatten().next().expect("the draw samples the texture");
    assert_eq!((s.gpu, s.w, s.h, s.levels, s.mipmapped), (chain[0].0, 32, 32, levels, true));
    // SAFETY: names this test made.
    unsafe {
        glDeleteFramebuffers(1, &fb);
        glUseProgram(0);
        glDeleteProgram(plain);
        glDeleteProgram(textured);
    }
    delete_texture(t);
}

#[test]
fn a_second_chain_of_a_texture_rendered_again_is_its_frames_kick_again() {
    let _g = context();
    let t = texture(16, 16, true);
    generate();
    let first = frames();
    let plain = plain_program();
    let mut fb = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        glViewport(0, 0, 16, 16);
    }
    draw_quad();
    generate();
    let o = offers();
    assert_eq!(o.iter().map(|o| o.2).collect::<Vec<_>>(), [1, 1], "both chains are the GPU's");
    let (Bind(b), levels, _) = o[1];
    let chain = chain_of(&b, levels);
    let f = frames();
    let second = &f[first.len()..];
    assert_eq!(second[0].draws, [None], "the frame that rendered level 0 again");
    assert_chain_frames(&second[1..], &b, &chain);
    assert!(second[0].kick > first[0].kick && second[1].kick == second[0].kick);
    assert!(level_texels(&b, &chain, levels as usize - 1).iter().all(|p| *p == FILL));
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glUseProgram(0);
        glDeleteProgram(plain);
    }
    delete_texture(t);
}

#[test]
fn the_cpus_next_write_of_a_level_waits_for_the_chains_kick() {
    let _g = context();
    let t = texture(16, 16, true);
    LAG.store(true, Ordering::Relaxed);
    let waits = WAITS.load(Ordering::Relaxed);
    generate();
    let fence = FENCES.load(Ordering::Relaxed);
    assert_eq!(WAITS.load(Ordering::Relaxed), waits, "the chain's kick is not waited for by the call");
    assert!(COMPLETED.load(Ordering::Relaxed) < fence, "and is still running");
    let px = [9u8; 4 * 8 * 8];
    // SAFETY: `px` holds level 1's 8 x 8 RGBA8 texels.
    unsafe {
        glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    assert!(COMPLETED.load(Ordering::Relaxed) >= fence, "the write waited for the kick that draws the level");
    LAG.store(false, Ordering::Relaxed);
    COMPLETED.store(FENCES.load(Ordering::Relaxed), Ordering::Relaxed);
    let (Bind(b), levels, _) = offers()[0];
    let chain = chain_of(&b, levels);
    assert!(level_texels(&b, &chain, 1).iter().all(|p| *p == [9; 4]), "the CPU's texels are the level's");
    delete_texture(t);
}

#[test]
fn a_chain_that_does_not_fit_its_frames_stream_goes_on_in_the_next_kick() {
    let _g = context();
    let t = texture(8, 8, false);
    let plain = plain_program();
    let mut fb = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        glViewport(0, 0, 8, 8);
    }
    /* frames of more and more draws: where the room left after them is less
     * than the chain's, the stream goes out with the levels that fit and
     * the rest open the next slot */
    let mut split = 0;
    for n in 1300..2600 {
        FRAMES.lock().unwrap().clear();
        OFFERS.lock().unwrap().clear();
        for _ in 0..n {
            draw_quad();
        }
        let waits = counters().1;
        generate();
        let (Bind(b), levels, rc) = offers()[0];
        assert_eq!(rc, 1, "{n} draws: the chain is the GPU's");
        let chain = chain_of(&b, levels);
        let f = frames();
        /* the frames into level 0 (one, or the two a frame out of room for
         * its own draws became), then the chain's */
        let own = f.iter().take_while(|fr| fr.gpu == chain[0].0).count();
        assert!(own >= 1, "{n} draws");
        assert_eq!(f[..own].iter().map(|fr| fr.draws.len()).sum::<usize>(), n, "{n} draws: every draw ran first");
        let levels_f = &f[own..];
        assert_eq!(levels_f.len(), levels as usize - 1, "{n} draws: every level");
        for (l, fr) in levels_f.iter().enumerate().map(|(i, fr)| (i + 1, fr)) {
            assert_eq!((fr.gpu, fr.w, fr.h), chain[l], "{n} draws: level {l}");
            assert_eq!(fr.draws.len(), 1);
            assert_eq!(
                fr.draws[0].map(|s| s.gpu),
                Some(chain[l - 1].0),
                "{n} draws: level {l} samples level {}",
                l - 1
            );
        }
        assert!(f.windows(2).all(|w| w[0].kick <= w[1].kick));
        for l in 0..levels as usize {
            assert!(level_texels(&b, &chain, l).iter().all(|p| *p == FILL), "{n} draws: level {l}");
        }
        if levels_f.last().unwrap().kick != f[own - 1].kick {
            split += 1;
            /* a second kick, and a slot to open: at most the wait for the
             * kick that held that slot two kicks ago, none for the chain */
            assert!(counters().1 <= waits + 1, "{n} draws");
            if split == 3 {
                break;
            }
        }
        // SAFETY: plain GL call.
        unsafe { glFinish() };
    }
    assert!(split > 0, "some frame left less room than a chain takes");
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glUseProgram(0);
        glDeleteProgram(plain);
    }
    delete_texture(t);
}

/* ---- the fallbacks -------------------------------------------------------- */

/// The count of chains left to the CPU for `why`.
fn refused_for(why: &str) -> u32 {
    let k = mipmap::REFUSALS.iter().position(|r| *r == why).expect("a cause of REFUSALS");
    mipmap::refusals()[k]
}

/// Offer `b` to the Mali directly: it must answer 0, count the chain under
/// `why` alone, and draw nothing.
#[track_caller]
fn assert_refused(b: &GlesTextureBind, levels: u32, why: &str) {
    let (made, refused) = mipmap::mip_chains();
    let (n, kicks, drawn) = (refused_for(why), counters().0, frames().len());
    // SAFETY: a live binding.
    let rc = unsafe { mipmap::mali_generate_mipmap(b, levels) };
    assert_eq!(rc, 0, "'{why}' is the CPU filter's");
    assert_eq!(refused_for(why), n + 1, "counted under '{why}'");
    assert_eq!(mipmap::mip_chains(), (made, refused + 1), "and under nothing else");
    assert_eq!((counters().0, frames().len()), (kicks, drawn), "nothing is drawn for '{why}'");
}

/// The binding of a fresh 32x32 chain the Mali takes, and its texture.
fn good_bind() -> (GLuint, GlesTextureBind, u32) {
    let t = texture(32, 32, true);
    generate();
    let (Bind(b), levels, rc) = offers().pop().expect("the offer");
    assert_eq!(rc, 1, "the control: this binding is taken");
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    FRAMES.lock().unwrap().clear();
    (t, b, levels)
}

#[test]
fn what_the_path_does_not_take_is_refused_by_name_and_draws_nothing() {
    let _g = context();
    let (t, b, levels) = good_bind();
    /* a format */
    for format in [GLES_TEXFMT_RGBA16F, GLES_TEXFMT_R32F, GLES_TEXFMT_SRGB8_A8, GLES_TEXFMT_RGB565] {
        assert_refused(&GlesTextureBind { format, ..b }, levels, mipmap::NOT_RGBA8);
    }
    /* a target */
    assert_refused(&GlesTextureBind { type_: GLES_TEXTYPE_CUBE, layers: 6, ..b }, levels, mipmap::NOT_2D);
    assert_refused(&GlesTextureBind { type_: GLES_TEXTYPE_2D_ARRAY, layers: 4, ..b }, levels, mipmap::NOT_2D);
    assert_refused(&GlesTextureBind { type_: GLES_TEXTYPE_3D, layers: 4, ..b }, levels, mipmap::NOT_2D);
    /* a size or a layout */
    assert_refused(&b, 1, mipmap::NOT_A_CHAIN);
    assert_refused(&b, 0, mipmap::NOT_A_CHAIN);
    assert_refused(&b, 40, mipmap::NOT_A_CHAIN);
    assert_refused(&GlesTextureBind { width: 0, ..b }, levels, mipmap::NOT_A_CHAIN);
    assert_refused(&GlesTextureBind { height: 0, ..b }, levels, mipmap::NOT_A_CHAIN);
    assert_refused(&GlesTextureBind { stride_texels: 16, ..b }, levels, mipmap::NOT_A_CHAIN);
    /* an imported image's rows, or an address, off 64 bytes */
    assert_refused(&GlesTextureBind { stride_texels: 34, ..b }, levels, mipmap::NOT_ALIGNED);
    assert_refused(&GlesTextureBind { base_gpu: b.base_gpu + 4, ..b }, levels, mipmap::NOT_ALIGNED);
    assert_refused(&GlesTextureBind { base_gpu: 0, ..b }, levels, mipmap::NOT_ALIGNED);
    /* and the binding itself is still taken */
    let made = mipmap::mip_chains().0;
    // SAFETY: a live binding.
    assert_eq!(unsafe { mipmap::mali_generate_mipmap(&b, levels) }, 1);
    assert_eq!(mipmap::mip_chains().0, made + 1);
    delete_texture(t);
}

#[test]
fn a_level_whose_draw_is_refused_leaves_the_chain_to_the_cpu() {
    let _g = context();
    let (t, b, levels) = good_bind();
    /* both frame slots hold a kick that does not complete, and no wait
     * returns: the first level's frame has no slot to open in */
    LAG.store(true, Ordering::Relaxed);
    for _ in 0..2 {
        // SAFETY: a live binding.
        assert_eq!(unsafe { mipmap::mali_generate_mipmap(&b, levels) }, 1, "a chain's kick takes a slot");
    }
    WAIT_FAILS.store(true, Ordering::Relaxed);
    FRAMES.lock().unwrap().clear();
    assert_refused(&b, levels, mipmap::LEVEL_REFUSED);
    WAIT_FAILS.store(false, Ordering::Relaxed);
    LAG.store(false, Ordering::Relaxed);
    COMPLETED.store(FENCES.load(Ordering::Relaxed), Ordering::Relaxed);
    /* the slots are free again: the next chain is drawn */
    // SAFETY: a live binding.
    assert_eq!(unsafe { mipmap::mali_generate_mipmap(&b, levels) }, 1);
    delete_texture(t);
}

#[test]
fn a_kick_that_does_not_submit_leaves_the_chain_to_the_cpu() {
    let _g = context();
    let (t, b, levels) = good_bind();
    let (made, refused) = mipmap::mip_chains();
    let n = refused_for(mipmap::NOT_SUBMITTED);
    SUBMIT_FAILS.store(true, Ordering::Relaxed);
    // SAFETY: a live binding.
    let rc = unsafe { mipmap::mali_generate_mipmap(&b, levels) };
    SUBMIT_FAILS.store(false, Ordering::Relaxed);
    assert_eq!(rc, 0);
    assert_eq!(refused_for(mipmap::NOT_SUBMITTED), n + 1);
    assert_eq!(mipmap::mip_chains(), (made, refused + 1));
    assert!(frames().is_empty(), "no frame ran");
    // SAFETY: a live binding.
    assert_eq!(unsafe { mipmap::mali_generate_mipmap(&b, levels) }, 1, "the next chain is drawn");
    delete_texture(t);
}

#[test]
fn without_its_program_the_cpu_filter_makes_the_chain_as_before() {
    let _g = context();
    /* bring the back end up again with no shader back end to compile the
     * quad's program with */
    // SAFETY: the lock serialises the tests; the tables are statics.
    unsafe {
        glFinish();
        mali_shutdown();
        yakogl::shaderc::g_shaderc = core::ptr::null();
        assert_eq!(mali_init(), 0);
    }
    let t = texture(16, 8, true);
    let (made, refused) = mipmap::mip_chains();
    let n = refused_for(mipmap::NO_PROGRAM);
    let kicks = counters().0;
    generate();
    let o = offers();
    assert_eq!(o.len(), 1, "the GL core offers the chain");
    let (Bind(b), levels, rc) = o[0];
    assert_eq!(rc, 0, "and the Mali leaves it");
    assert_eq!(refused_for(mipmap::NO_PROGRAM), n + 1);
    assert_eq!(mipmap::mip_chains(), (made, refused + 1));
    assert_eq!(counters().0, kicks, "no kick");
    assert!(frames().is_empty(), "no frame");
    /* the GL core's filter wrote the chain: the box filter, exactly */
    let chain = chain_of(&b, levels);
    let mut want: Vec<[u8; 4]> = (0..8).flat_map(|y| (0..16).map(move |x| texel(x, y))).collect();
    for l in 1..levels as usize {
        let (_, w, h) = chain[l - 1];
        want = boxed(&want, w, h);
        assert_eq!(level_texels(&b, &chain, l), want, "level {l} is the CPU's box filter");
    }
    delete_texture(t);
    // SAFETY: as above.
    unsafe {
        mali_shutdown();
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(mali_init(), 0);
    }
    /* with the program back, the GPU draws the next chain */
    let t = texture(16, 8, true);
    generate();
    assert_eq!(offers().last().map(|o| o.2), Some(1));
    delete_texture(t);
}
