// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Lifetime of a Mali 4x renderbuffer's sample-store slot, through the GL
//! API, on the host (mali-msaa-life-tests, after mali-msaa-key).
//!
//! The rig is the `msaa-fbo` one of tests/es3_msaa_mali.rs: the REAL Mali
//! back end over a mock OSAL whose submit runs a GPU model of the frames'
//! descriptors (HOST-ONLY, BOARD-UNVERIFIED). The sample store is keyed on
//! `GlesDraw::target_id`/`target_gen` and a slot is freed by
//! `mali_attachment_gone` (deletion, respecification, whole-attachment
//! invalidate). The mock's `gpu::live` says whether a store is still
//! allocated, so the tests observe the slot's life through the OSAL:
//!
//! * a draw and its resolve;
//! * a 4x renderbuffer deleted while still attached;
//! * re-storage at a new size, at 1x, and back at 4x: the first frame after
//!   it preloads the new storage into every sample, never stale samples;
//! * 64 create/draw/delete rounds keep the store bounded.
//!
//! One colour target only (MRT is mali-msaa-mrt). The file needs `msaa-fbo`
//! (without it the Mali keeps no 4x FBOs and the file is empty):
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_mali_life
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-mali",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]
#![allow(dead_code)]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, *};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context::GlContext;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::backend::mali_draw;

#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `targets[..num_targets]`: (gpu, format).
    targets: Vec<(u64, u8)>,
    /// `GlesDraw::target_gpu`.
    gpu: u64,
    /// `GlesDraw::samples`.
    samples: u8,
    /// `GlesDraw::depth_id`.
    depth_id: u32,
    /// `GlesDraw::target_id` / `target_gen`: the renderbuffer behind
    /// colour target 0, the Mali's sample store key.
    target: (u32, u32),
    /// What `mali_draw` answered (0 for a draw it takes, `-ENOTSUP`
    /// a refusal by name).
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
/// The ids `depth_resolve` was asked for.
static DEPTH_ASKED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// The triangle the next draws rasterise in the model (clip space xyzw x3).
static TRIANGLE: Mutex<[f32; 12]> = Mutex::new([0.0; 12]);

/// The Mali's rotated 4x grid, as fractions of a pixel (both models).
const SAMPLE_POS: [(f32, f32); 4] = [(0.375, 0.125), (0.875, 0.375), (0.125, 0.625), (0.625, 0.875)];

/// The colour the test's fragment shader writes.
const COLOUR: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

fn bytes(rgba: [f32; 4]) -> [u8; 4] {
    rgba.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

fn covered(tri: &[f32; 12], x: f32, y: f32) -> bool {
    let p: Vec<(f32, f32)> = (0..3).map(|i| (tri[i * 4], tri[i * 4 + 1])).collect();
    let e = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
    let (w0, w1, w2) = (e(p[0], p[1]), e(p[1], p[2]), e(p[2], p[0]));
    (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0) || (w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0)
}

/// The clip-space position of sample `s` of pixel (x, y) in a w x h target.
fn sample_at(x: u32, y: u32, s: usize, w: u32, h: u32) -> (f32, f32) {
    let (dx, dy) = SAMPLE_POS[s];
    ((x as f32 + dx) / w as f32 * 2.0 - 1.0, (y as f32 + dy) / h as f32 * 2.0 - 1.0)
}

#[cfg(feature = "msaa-fbo")]
mod gpu {
    use super::*;
    use std::sync::atomic::{AtomicI64, AtomicU64};
    use yakogl::mali::backend::{mali_depth_resolve, mali_init};
    use yakogl::mali::cs::Instr;
    use yakogl::mali::genxml::v10::*;
    use yakogl::osal::mali::{
        OsalMaliGpu, OsalMaliHeap, OsalMaliKick, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP,
    };
    use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
    use yakogl::util::ENOTSUP;

    /// The OSAL's answers: the board's (panthor-frame on the T6), as
    /// tests/mali_recreate_colour.rs has them.
    const GPU: OsalMaliGpu = OsalMaliGpu::T6;
    const HEAP: OsalMaliHeap =
        OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

    /// Buffers made so far: each one's GPU VA is its number times 16 MiB,
    /// far from any CPU address.
    static ALLOCS: AtomicU64 = AtomicU64::new(0);
    static FENCES: AtomicI64 = AtomicI64::new(0);
    /// Every live buffer: (GPU VA, CPU address, size).
    static BUFFERS: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());
    /// Freed buffers, the last freed handed back (zeroed) to the next
    /// allocation of its size: a renderbuffer specified again at its size comes back at the
    /// address it had, the case keying by address must survive.
    static FREED: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());
    /// The application triangles drawn and not yet executed, in draw order:
    /// each RUN_IDVS of a stream takes the next.
    static PENDING: Mutex<Vec<[f32; 12]>> = Mutex::new(Vec::new());
    /// Every frame the model executed.
    pub static FRAMES: Mutex<Vec<Frame>> = Mutex::new(Vec::new());

    unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        let recycled = {
            let mut f = FREED.lock().unwrap();
            f.iter().rposition(|b| b.2 == size).map(|i| f.remove(i))
        };
        let (gpu, cpu) = match recycled {
            Some((gpu, cpu, _)) => {
                core::ptr::write_bytes(cpu as *mut u8, 0, size);
                (gpu, cpu)
            }
            None => {
                let n = ALLOCS.fetch_add(1, Ordering::Relaxed) + 1;
                assert!(size <= 16 << 20);
                let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as usize;
                (0x40_0000_0000 + n * (16 << 20), cpu)
            }
        };
        BUFFERS.lock().unwrap().push((gpu, cpu, size));
        *out = OsalGpuMem { cpu: cpu as *mut c_void, gpu, phys: 0, size, impl_: gpu as *mut c_void };
        0
    }
    unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
        let gpu = (*mem).gpu;
        if gpu != 0 {
            let mut b = BUFFERS.lock().unwrap();
            if let Some(i) = b.iter().position(|e| e.0 == gpu) {
                FREED.lock().unwrap().push(b.remove(i));
            }
        }
        *mem = OsalGpuMem::ZERO;
        0
    }
    unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
    unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
        0
    }
    unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
        assert_eq!(len, core::mem::size_of::<OsalMaliKick>());
        let k = &*kick.cast::<OsalMaliKick>();
        execute(k.stream_gpu, k.stream_bytes as usize);
        FENCES.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
        0
    }
    unsafe extern "C" fn m_completed() -> i64 {
        FENCES.load(Ordering::Relaxed)
    }
    unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
        match what {
            OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => *out.cast::<OsalMaliGpu>() = GPU,
            OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => {
                *out.cast::<OsalMaliHeap>() = HEAP
            }
            _ => return -ENOTSUP,
        }
        0
    }
    /// The library only calls the log hook as `log("%s", line)`.
    unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
        eprintln!("osal log: {}", core::ffi::CStr::from_ptr(line).to_string_lossy());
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
        // SAFETY: see `m_log`: a two-pointer function has the variadic
        // one's calling convention for these arguments.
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

    fn pixel(gpu: u64) -> [u8; 4] {
        read::<4>(gpu)
    }

    fn put(gpu: u64, p: [u8; 4]) {
        // SAFETY: a live buffer holds the range (`cpu_of`).
        unsafe { core::ptr::write_unaligned(cpu_of(gpu, 4) as *mut [u8; 4], p) }
    }

    /// The colour preload of a frame, as its DCD 0 and texture say.
    #[derive(Clone, Copy, Debug)]
    pub struct Preload {
        pub flags: DcdFlags0,
        /// `Texture.Sample count` (the count).
        pub samples: u32,
        pub plane: GenericPlane,
    }

    /// One frame (RUN_FRAGMENT) as the model read and executed it.
    #[derive(Clone, Debug)]
    pub struct Frame {
        pub params: FramebufferParameters,
        pub rt: RgbRenderTarget,
        pub zs: Option<ZsTarget>,
        pub preload: Option<Preload>,
        /// The application triangles it rasterised.
        pub draws: usize,
    }

    const LINEAR_ZS: [&str; 13] = [
        "ZS.Write Format",
        "ZS.Block Format",
        "ZS.MSAA",
        "ZS.Clean Tile Write Enable",
        "ZS.Base",
        "ZS.Row Stride",
        "ZS.Surface Stride",
        "S.Write Format",
        "S.Block Format",
        "S.MSAA",
        "S.Base",
        "S.Row Stride",
        "S.Surface Stride",
    ];

    /// Run the stream at `gpu` as the GPU would, for what the tests read:
    /// the register moves are followed, every RUN_IDVS takes the next
    /// pending triangle, every RUN_FRAGMENT reads its framebuffer descriptor
    /// and executes the frame ([`run_frame`]).
    fn execute(gpu: u64, len: usize) {
        let raw = read_vec(gpu, len);
        let mut regs = [0u32; 128];
        let mut tris = Vec::new();
        for w in raw.as_chunks::<8>().0 {
            match Instr::decode(u64::from_le_bytes(*w)) {
                Ok(Instr::Move48(m)) => {
                    regs[m.destination as usize] = m.immediate as u32;
                    regs[m.destination as usize + 1] = (m.immediate >> 32) as u32;
                }
                Ok(Instr::Move32(m)) => regs[m.destination as usize] = m.immediate,
                Ok(Instr::RunIdvs(_)) => {
                    let mut p = PENDING.lock().unwrap();
                    assert!(!p.is_empty(), "a RUN_IDVS with no application draw pending");
                    tris.push(p.remove(0));
                }
                Ok(Instr::RunFragment(_)) => {
                    let ptr = u64::from(regs[40]) | u64::from(regs[41]) << 32;
                    let f = run_frame(ptr, &core::mem::take(&mut tris));
                    FRAMES.lock().unwrap().push(f);
                }
                _ => {}
            }
        }
    }

    fn read_vec(gpu: u64, len: usize) -> Vec<u8> {
        // SAFETY: a live buffer holds the range (`cpu_of`).
        unsafe { core::slice::from_raw_parts(cpu_of(gpu, len), len).to_vec() }
    }

    /// One frame of the framebuffer pointer `ptr`: its tile buffer started,
    /// drawn and written back as the descriptors say.
    fn run_frame(ptr: u64, tris: &[[f32; 12]]) -> Frame {
        let fbd = ptr & !0x3f;
        let params = FramebufferParameters::unpack(&read::<64>(fbd)).unwrap();
        let ext = fbd + Framebuffer::LENGTH as u64;
        let zs = (ptr & 2 != 0).then(|| ZsCrcExtension::unpack_as(&read::<64>(ext), &LINEAR_ZS).unwrap().zs);
        let rt_at = ext + if ptr & 2 != 0 { 64 } else { 0 };
        let rt = RgbRenderTarget::unpack_as(&read::<64>(rt_at), &["Writeback Format"]).unwrap();
        let preload = (params.pre_frame_0 != PrePostFrameShaderMode::NEVER).then(|| {
            let dcd = Draw::unpack(&read::<{ Draw::LENGTH }>(params.frame_shader_dcds)).unwrap();
            let table = dcd.shader.resources & !63;
            let entry = Resource::unpack(&read::<{ Resource::LENGTH }>(table + 3 * Resource::LENGTH as u64)).unwrap();
            let tex = Texture::unpack(&read::<{ Texture::LENGTH }>(entry.address)).unwrap();
            let plane = GenericPlane::unpack(&read::<32>(tex.surfaces)).unwrap();
            Preload { flags: dcd.flags_0, samples: tex.sample_count, plane }
        });
        let (w, h, n) = (params.width, params.height, params.sample_count as usize);
        assert!(n == 1 || n == 4, "{n} samples");
        /* the tile buffer: its start */
        let mut tile: Vec<[[u8; 4]; 4]> = (0..w * h)
            .map(|i| {
                let (x, y) = (u64::from(i % w), u64::from(i / w));
                match preload {
                    Some(p) => {
                        let at = |s: u64| {
                            pixel(
                                p.plane.pointer
                                    + s * u64::from(p.plane.slice_stride)
                                    + y * u64::from(p.plane.row_stride)
                                    + 4 * x,
                            )
                        };
                        if p.samples == 4 {
                            [at(0), at(1), at(2), at(3)]
                        } else {
                            [at(0); 4]
                        }
                    }
                    None => [rt.clear.color_0.to_le_bytes(); 4],
                }
            })
            .collect();
        /* the draws: a covered sample takes the shader's constant */
        for tri in tris {
            for y in 0..h {
                for x in 0..w {
                    for (s, sample) in tile[(y * w + x) as usize][..n].iter_mut().enumerate() {
                        let (cx, cy) = if n == 4 {
                            sample_at(x, y, s, w, h)
                        } else {
                            ((x as f32 + 0.5) / w as f32 * 2.0 - 1.0, (y as f32 + 0.5) / h as f32 * 2.0 - 1.0)
                        };
                        if covered(tri, cx, cy) {
                            *sample = bytes(COLOUR);
                        }
                    }
                }
            }
        }
        /* the writeback */
        let b = rt.writeback_buffer;
        for y in 0..h {
            for x in 0..w {
                let px = tile[(y * w + x) as usize];
                let at = |s: u64| b.base + s * u64::from(b.surface_stride) + u64::from(y * b.row_stride + 4 * x);
                match rt.writeback_msaa {
                    Msaa::LAYERED => {
                        assert_eq!(n, 4);
                        for (s, v) in px.iter().enumerate() {
                            put(at(s as u64), *v);
                        }
                    }
                    Msaa::AVERAGE => {
                        let mut v = [0u8; 4];
                        for (c, o) in v.iter_mut().enumerate() {
                            let sum: u32 = px[..n].iter().map(|s| u32::from(s[c])).sum();
                            *o = ((sum + n as u32 / 2) / n as u32) as u8;
                        }
                        put(at(0), v);
                    }
                    Msaa::SINGLE => put(at(0), px[0]),
                    m => panic!("writeback MSAA {m:?}"),
                }
            }
        }
        Frame { params, rt, zs, preload, draws: tris.len() }
    }

    unsafe extern "C" fn w_draw(d: *const GlesDraw) -> i32 {
        let d = &*d;
        let rc = mali_draw(d);
        if rc == 0 && d.index_count != 0 {
            PENDING.lock().unwrap().push(*TRIANGLE.lock().unwrap());
        }
        super::record(d, rc);
        rc
    }

    unsafe extern "C" fn w_depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
        DEPTH_ASKED.lock().unwrap().push(id);
        mali_depth_resolve(id, dst, w, h, pitch)
    }

    /// # Safety
    /// The caller holds the file's lock.
    pub unsafe fn install() {
        backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
        osal_set_ops(&OSAL);
        // SAFETY: a table of entry points and plain values; the copy is
        // leaked, so it outlives every call through it.
        let mut t = unsafe { core::ptr::read(&yakogl::mali::backend::yakogl_backend_mali) };
        assert_eq!(t.max_samples, 4, "msaa-fbo turns the Mali's 4x framebuffer objects on");
        t.draw = Some(w_draw);
        t.depth_resolve = Some(w_depth_resolve);
        backend::g_backend = Box::leak(Box::new(t));
        assert_eq!(mali_init(), 0);
    }

    /// Forget what earlier tests left: the frames and any triangle.
    pub fn reset() {
        FRAMES.lock().unwrap().clear();
        PENDING.lock().unwrap().clear();
    }

    pub fn frames() -> Vec<Frame> {
        FRAMES.lock().unwrap().clone()
    }

    /// Whether the buffer at `gpu` is allocated (not given back to
    /// `gpu_free`).
    pub fn live(gpu: u64) -> bool {
        BUFFERS.lock().unwrap().iter().any(|b| b.0 == gpu)
    }

    /// How many buffers are allocated now.
    pub fn live_count() -> usize {
        BUFFERS.lock().unwrap().len()
    }
}

fn record(d: &GlesDraw, mali: i32) {
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        targets: d.targets[..n].iter().map(|t| (t.gpu, t.format)).collect(),
        gpu: d.target_gpu,
        samples: d.samples,
        depth_id: d.depth_id,
        target: (d.target_id, d.target_gen),
        mali,
    });
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static CTX: Mutex<usize> = Mutex::new(0);

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above
        // serialises the tests.
        unsafe {
            #[cfg(feature = "msaa-fbo")]
            gpu::install();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            let c = yakogl::gl::context::gl_context_create(8, 8);
            assert!(!c.is_null());
            *CTX.lock().unwrap() = c as usize;
        }
    });
    set_window_samples(1);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_DEPTH_TEST);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    DEPTH_ASKED.lock().unwrap().clear();
    #[cfg(feature = "msaa-fbo")]
    gpu::reset();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

/// The window's sample count, as an EGL surface of the 4x config sets it
/// (`default_samples`); the lock of `context()` is held by the caller.
fn set_window_samples(n: u8) {
    let c = *CTX.lock().unwrap() as *mut GlContext;
    // SAFETY: the context `context()` made; the tests take turns.
    unsafe { (*c).default_samples = n };
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}
/* ---- framebuffers, the program, the draw ------------------------------- */

struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

/// The error of `glRenderbufferStorageMultisample(.., samples, format, 8, 8)`
/// on a fresh renderbuffer, and the renderbuffer.
fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, 8, 8);
    }
    (err(), rb)
}

/// A bound 8x8 framebuffer with a renderbuffer of `samples` on colour 0 and,
/// when `depth` is set, a depth attachment of the same count. A storage error
/// comes back as `Err(error)`.
fn framebuffer(samples: GLsizei, depth: bool) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL call.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let mut fbo = Fbo { fb, rbs: Vec::new() };
    let attachments = [(GL_RGBA8, GL_COLOR_ATTACHMENT0), (GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT)];
    for (format, point) in attachments.iter().take(if depth { 2 } else { 1 }) {
        let (e, rb) = storage(samples, *format);
        fbo.rbs.push(rb);
        if e != GL_NO_ERROR {
            return Err(e);
        }
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, *point, GL_RENDERBUFFER, rb) };
    }
    let buf = [GL_COLOR_ATTACHMENT0];
    // SAFETY: plain GL calls.
    unsafe {
        glDrawBuffers(1, buf.as_ptr());
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{samples} samples");
    }
    Ok(fbo)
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

/// The current program: one float output, `COLOUR`.
fn program() {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n",
    );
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
    }
}

/// Covers the whole target.
static FULL: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
/// The lower-left half: the 8x8 target's pixels with x + y = 7 are cut in
/// two by its diagonal edge (two of the four samples).
static HALF: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0];
/// The upper-right half, the other side of the same diagonal.
static OTHER_HALF: [f32; 12] = [1.0, 1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0];

/// Draw one triangle and hand back what the back end was given for it.
fn draw(tri: &'static [f32; 12]) -> Seen {
    SEEN.lock().unwrap().clear();
    *TRIANGLE.lock().unwrap() = *tri;
    // SAFETY: `tri` is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, tri.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

fn clear_black() {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 0.0, 0.0, 0.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
}

/// Blit `read`'s colour (and depth when `depth`) into a fresh single-sample
/// framebuffer of the same size and return the GL error and that framebuffer.
fn resolve_blit(read: &Fbo, depth: bool) -> (GLenum, Fbo) {
    let dst = framebuffer(0, depth).expect("a single-sample target");
    let mask = GL_COLOR_BUFFER_BIT | if depth { GL_DEPTH_BUFFER_BIT } else { 0 };
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, mask, GL_NEAREST);
    }
    (err(), dst)
}

/// The 8x8 RGBA8 pixels of a framebuffer.
fn read_pixels(fb: GLuint) -> Vec<[u8; 4]> {
    let mut v = vec![[0u8; 4]; 64];
    // SAFETY: room for 8x8 RGBA8; a framebuffer this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadPixels(0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one value; a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    v
}

fn internalformat(format: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, 1, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// The resolved `pixels` of a draw of the lower-left half over black:
/// `COLOUR` exactly where a pixel is wholly inside (`inside`), black where
/// wholly outside, and the mean of the two (two of four samples, +-1) on the
/// diagonal pixels `cut` names.
fn check_halves(pixels: &[[u8; 4]], inside: impl Fn(usize, usize) -> bool, cut: impl Fn(usize, usize) -> bool) {
    let colour = bytes(COLOUR);
    for y in 0..8 {
        for x in 0..8 {
            let p = pixels[y * 8 + x];
            if cut(x, y) {
                for c in 0..4 {
                    let half = i32::from(colour[c]) / 2;
                    assert!((i32::from(p[c]) - half).abs() <= 1, "edge pixel ({x},{y}) {p:?}");
                }
            } else if inside(x, y) {
                assert_eq!(p, colour, "interior pixel ({x},{y})");
            } else {
                assert_eq!(p, [0; 4], "outside pixel ({x},{y})");
            }
        }
    }
}

/// The last two frames, those a 4x draw into the renderbuffer at `rb` makes
/// in one kick: the
/// draw's frame writing its samples into the sample store (Writeback MSAA
/// LAYERED, one plane a sample of the renderbuffer's rows), then the resolve
/// frame reading them back each sample its own (a 4-sample texture over the
/// store, the DCD multisampled and run per sample, pre frame 0 ALWAYS) and
/// averaging them into the renderbuffer (AVERAGE at `rb`). Returns the
/// store's address.
#[cfg(feature = "msaa-fbo")]
fn assert_kept_and_resolved(frames: &[gpu::Frame], rb: u64) -> u64 {
    use yakogl::mali::genxml::v10::{Msaa, PrePostFrameShaderMode};
    use yakogl::msaa_hw::mali as hw;
    let [.., draw, resolve] = frames else { panic!("a draw frame and its resolve last: {frames:#?}") };
    let row = draw.rt.writeback_buffer.row_stride;
    let plane = hw::store_surface_stride(row, 8).expect("a 64-byte row");
    assert_eq!((row, plane), (64, 512), "8 RGBA8 texels on 64 bytes, 8 rows a plane");
    assert_eq!(draw.params.sample_count, 4);
    assert_eq!(
        (draw.params.sample_count, draw.params.sample_pattern.0),
        (4, hw::sample_words(4).unwrap().1),
        "the rotated 4x grid"
    );
    assert_eq!(draw.rt.writeback_msaa.0, hw::ResolveMode::Layered.msaa());
    let store = draw.rt.writeback_buffer.base;
    assert_ne!(store, rb, "the samples are kept beside the renderbuffer, not in it");
    assert_eq!(draw.rt.writeback_buffer.surface_stride, plane);
    assert_eq!(resolve.draws, 0);
    assert_eq!(resolve.params.pre_frame_0, PrePostFrameShaderMode::ALWAYS);
    let p = resolve.preload.expect("the resolve reads the samples back");
    assert_eq!((p.samples, p.plane.pointer, p.plane.slice_stride, p.plane.size), (4, store, plane, 4 * plane));
    assert!(p.flags.multisample_enable && p.flags.evaluate_per_sample);
    assert_eq!(resolve.rt.writeback_msaa, Msaa::AVERAGE);
    assert_eq!(resolve.rt.writeback_msaa.0, hw::resolve_mode(hw::FormatClass::Unorm).msaa());
    assert_eq!((resolve.rt.writeback_buffer.base, resolve.rt.writeback_buffer.surface_stride), (rb, 0));
    store
}

/// A 4x RGBA8 FBO drawn with a half-covered triangle: the storage is legal,
/// the draw reaches the Mali with `samples == 4`, which keeps its samples in
/// a slot of the sample store and resolves them into the renderbuffer in
/// the same kick (the words, [`assert_kept_and_resolved`]); the resolve blit
/// then copies that into a single-sample FBO, whose pixels (the GPU model's
/// execution of the words, [`gpu`]) are the half-covered edge: the colour
/// inside, black outside, half of it on the diagonal.

/* ---- helpers of this file ------------------------------------------------- */

/// The number of live mock buffers: the store's bound is read off it.
fn live_count() -> usize {
    gpu::live_count()
}

/// Draw `tri` into the bound 4x FBO and return what the Mali was given and
/// the address of the sample store that frame kept samples in.
fn draw_kept(tri: &'static [f32; 12]) -> (Seen, u64) {
    gpu::reset();
    let s = draw(tri);
    let store = assert_kept_and_resolved(&gpu::frames(), s.gpu);
    (s, store)
}

/// Store `samples` x `format` at `w` x `h` on the renderbuffer `rb` (bound
/// here) and return the GL error.
fn restore(rb: GLuint, samples: GLsizei, w: GLsizei, h: GLsizei) -> GLenum {
    // SAFETY: a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w, h);
    }
    err()
}

/// Resolve the bound 4x framebuffer `read` (`w` x `h`) into a fresh
/// single-sample one and return its pixels, bottom row first.
fn resolve_sized(read: &Fbo, w: GLint, h: GLint) -> Vec<[u8; 4]> {
    let mut fb = 0;
    let mut rb = 0;
    // SAFETY: plain GL calls on names this function makes and deletes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w, h);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, w, h, 0, 0, w, h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let mut v = vec![[0u8; 4]; (w * h) as usize];
    // SAFETY: room for w x h RGBA8.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void);
        glBindFramebuffer(GL_FRAMEBUFFER, read.fb);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(1, &rb);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// What a frame with no clear preloaded: the new storage into every sample.
fn assert_preloads_image(frames: &[gpu::Frame], image: u64) {
    let p = frames[0].preload.expect("a frame with no clear starts from the image");
    assert_eq!((p.samples, p.plane.pointer), (1, image), "the image into every sample, not stale samples");
    assert!(!p.flags.multisample_enable && !p.flags.evaluate_per_sample);
}

/* ---- tests ---------------------------------------------------------------- */

/// A draw and its resolve: the slot is live while the renderbuffer is, and
/// the blit copies the model's averaged edge.
#[test]
fn draw_and_resolve_keep_one_live_slot() {
    let _g = context();
    let fbo = framebuffer(4, false).expect("4 samples are legal storage");
    program();
    clear_black();
    let before = live_count();
    let (first, store) = draw_kept(&HALF);
    assert_ne!(first.target.0, 0, "a renderbuffer has an identity");
    assert!(gpu::live(store));
    let (e, dst) = resolve_blit(&fbo, false);
    assert_eq!(e, GL_NO_ERROR);
    check_halves(&read_pixels(dst.fb), |x, y| x + y < 7, |x, y| x + y == 7);
    drop(dst);
    // SAFETY: a framebuffer and a program this test made (dropping the
    // resolve target unbinds both).
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    program();
    /* a second draw reuses the slot (the kick's own buffers come and go) */
    let (again, store2) = draw_kept(&HALF);
    assert_eq!((again.target, store2), (first.target, store));
    assert!(gpu::live(store));
    assert!(live_count() > before, "the store and the renderbuffer's own memory");
}

/// Deleting the renderbuffer while it is still attached to the bound
/// framebuffer frees its slot at the deletion, and the framebuffer is then
/// incomplete (its attachment is gone).
#[test]
fn deleting_an_attached_renderbuffer_frees_its_slot() {
    let _g = context();
    let fbo = framebuffer(4, false).expect("4 samples are legal storage");
    program();
    clear_black();
    let (_, store) = draw_kept(&HALF);
    assert!(gpu::live(store));
    // SAFETY: the renderbuffer this test made, still attached.
    unsafe {
        glDeleteRenderbuffers(1, &fbo.rbs[0]);
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_ne!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "the attachment went");
        glGetError();
    }
    assert!(!gpu::live(store), "the slot is freed with the renderbuffer, not kept until eviction");
}

/// Re-storing at a new size (4x again): the old slot is freed, and the first
/// frame, with no clear, preloads the new storage into every sample from a
/// slot of the new size; the pixels are only that frame's.
#[test]
fn restore_at_a_new_size_starts_from_the_new_image() {
    let _g = context();
    let fbo = framebuffer(4, false).expect("4 samples are legal storage");
    program();
    clear_black();
    let (first, store) = draw_kept(&HALF);
    assert_eq!(restore(fbo.rbs[0], 4, 8, 16), GL_NO_ERROR);
    assert!(!gpu::live(store), "the old size's slot is freed at the re-storage");
    // SAFETY: the bound framebuffer this test made.
    unsafe { assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE) };
    gpu::reset();
    let second = draw(&FULL);
    assert_eq!(second.target.0, first.target.0, "the same renderbuffer");
    assert_ne!(second.target.1, first.target.1, "a new storage generation");
    assert_eq!(second.samples, 4);
    let frames = gpu::frames();
    let [.., draw_frame, _] = &frames[..] else { panic!("a draw frame and its resolve: {frames:#?}") };
    assert_eq!((draw_frame.params.width, draw_frame.params.height), (8, 16));
    assert_ne!(draw_frame.rt.writeback_buffer.base, store, "a slot of the new size");
    assert_preloads_image(&frames, second.gpu);
    let px = resolve_sized(&fbo, 8, 16);
    let colour = bytes(COLOUR);
    assert!(px.iter().all(|&p| p == colour), "the whole new image is the draw");
}

/// 4x, then 1x, then 4x again on one renderbuffer: the 1x storage frees the
/// slot and draws at one sample (no 4x frame, no slot), and the 4x storage
/// after it starts from the new image, not the samples of the first 4x
/// storage.
#[test]
fn four_x_one_x_four_x_never_reloads_stale_samples() {
    let _g = context();
    let fbo = framebuffer(4, false).expect("4 samples are legal storage");
    program();
    clear_black();
    let (first, store) = draw_kept(&HALF);
    let live_4x = live_count();
    /* 0 samples is plain storage; a request of 1 is rounded up to 4 */
    assert_eq!(restore(fbo.rbs[0], 0, 8, 8), GL_NO_ERROR);
    assert_eq!(rb_samples(fbo.rbs[0]), 0);
    assert!(!gpu::live(store), "a 1x storage keeps no 4x slot");
    clear_black();
    gpu::reset();
    let one = draw(&OTHER_HALF);
    assert_eq!(one.samples, 1);
    assert!(gpu::frames().iter().all(|f| f.params.sample_count == 1), "every frame at one sample");
    assert!(live_count() < live_4x, "no slot is allocated for a 1x frame");
    assert_eq!(restore(fbo.rbs[0], 4, 8, 8), GL_NO_ERROR);
    assert_eq!(rb_samples(fbo.rbs[0]), 4);
    gpu::reset();
    /* no clear: whatever comes back is the new storage's image */
    let (last, store2) = draw_kept(&HALF);
    assert_eq!(last.samples, 4);
    assert_ne!(last.target.1, first.target.1);
    assert!(gpu::live(store2));
    assert_preloads_image(&gpu::frames(), last.gpu);
    let (e, dst) = resolve_blit(&fbo, false);
    assert_eq!(e, GL_NO_ERROR);
    check_halves(&read_pixels(dst.fb), |x, y| x + y < 7, |x, y| x + y == 7);
}

/// Re-storing at 4x with the same size, repeatedly: each round frees the
/// previous slot, so the store does not grow.
#[test]
fn repeated_restorage_keeps_one_slot() {
    let _g = context();
    let fbo = framebuffer(4, false).expect("4 samples are legal storage");
    program();
    clear_black();
    let (_, mut store) = draw_kept(&HALF);
    let live = live_count();
    for round in 0..8 {
        assert_eq!(restore(fbo.rbs[0], 4, 8, 8), GL_NO_ERROR);
        assert!(!gpu::live(store), "round {round}: the previous slot is freed");
        let (_, next) = draw_kept(&OTHER_HALF);
        store = next;
        assert_eq!(live_count(), live, "round {round}: the store stays at one slot");
    }
}

/// Create, draw, resolve and delete a 4x framebuffer 64 times: the number
/// of live buffers returns to where it started after each round, so the
/// store (a fixed pool, `MSAA_SLOTS`) never holds a deleted renderbuffer's
/// slot, and every round starts from its own storage.
#[test]
fn a_create_delete_loop_of_64_keeps_the_store_bounded() {
    let _g = context();
    program();
    let prog = geti(GL_CURRENT_PROGRAM) as GLuint;
    assert_ne!(prog, 0);
    /* round 0 makes what the back end keeps for good (its clear and
     * resolve programs, a command buffer): the bound is counted from there */
    {
        let fbo = framebuffer(4, false).expect("4 samples are legal storage");
        clear_black();
        draw_kept(&HALF);
        drop(fbo);
    }
    let base = live_count();
    let mut peak = base;
    for round in 0..64 {
        // SAFETY: the program made above (a dropped `Fbo` unbinds it).
        unsafe { glUseProgram(prog) };
        let fbo = framebuffer(4, false).expect("4 samples are legal storage");
        clear_black();
        let (_, store) = draw_kept(&HALF);
        peak = peak.max(live_count());
        let (e, dst) = resolve_blit(&fbo, false);
        assert_eq!(e, GL_NO_ERROR, "round {round}");
        check_halves(&read_pixels(dst.fb), |x, y| x + y < 7, |x, y| x + y == 7);
        drop(dst);
        drop(fbo);
        assert_eq!(err(), GL_NO_ERROR);
        assert!(!gpu::live(store), "round {round}: the slot is freed with the renderbuffer");
        assert_eq!(live_count(), base, "round {round}: nothing of the round is left");
    }
    assert!(peak <= base + 8, "a round holds a few buffers at most ({peak} over {base})");
}

/// The same loop with the framebuffer kept and the renderbuffer replaced
/// each round (delete while attached, a new one attached): the bound holds,
/// and no round preloads the deleted renderbuffer's samples.
#[test]
fn replacing_the_attached_renderbuffer_64_times_keeps_the_store_bounded() {
    let _g = context();
    let mut fbo = framebuffer(4, false).expect("4 samples are legal storage");
    program();
    clear_black();
    let (_, mut store) = draw_kept(&HALF);
    let live = live_count();
    for round in 0..64 {
        let mut rb = 0;
        // SAFETY: the renderbuffer this test made is replaced by a new one.
        unsafe {
            let old = fbo.rbs[0];
            glDeleteRenderbuffers(1, &old);
            glGenRenderbuffers(1, &mut rb);
        }
        assert_eq!(restore(rb, 4, 8, 8), GL_NO_ERROR);
        // SAFETY: the new renderbuffer, the bound framebuffer.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb) };
        assert!(!gpu::live(store), "round {round}: the deleted renderbuffer's slot is freed");
        gpu::reset();
        let (seen, next) = draw_kept(&OTHER_HALF);
        assert_preloads_image(&gpu::frames(), seen.gpu);
        store = next;
        assert_eq!(live_count(), live, "round {round}");
        fbo.rbs[0] = rb;
    }
}
