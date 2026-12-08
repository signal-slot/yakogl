// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glInvalidateFramebuffer and glInvalidateSubFramebuffer on a 4x framebuffer
//! object of the Mali (Valhall G610), each followed by another draw and a
//! glBlitFramebuffer resolve into a 1x target read back, through the GL API,
//! on the host (mali-msaa-invalidate-tests).
//!
//! The cases are those of tests/es3_msaa_pvr_invalidate.rs on the rig of
//! tests/es3_msaa_mali.rs (the REAL Mali back end over a mock OSAL whose
//! submit runs a GPU model of the frame descriptors; no shader is run, a
//! covered sample takes the colour the test hands `draw`), copied because
//! that file is not a module of this one. It needs `msaa-fbo`.
//!
//! What the GL core does (src/gl/framebuffer.rs `multisample_contents_gone`):
//! a whole-attachment glInvalidateFramebuffer tells the back end that each
//! named 4x renderbuffer's contents are gone (`YakoglBackend::attachment_gone`,
//! here `mali_attachment_gone`, keyed on the renderbuffer's id), and the Mali
//! frees the sample-store slot kept under it; the next frame with no whole
//! clear then preloads the renderbuffer's resolved image into every sample
//! from a fresh slot, never the dropped samples. glInvalidateSubFramebuffer
//! keeps everything (a sub-rectangle may, ES 3.0 4.5.1): the next frame still
//! loads the samples. What is checked: no GL error, no crash, the ids the
//! back end was told are gone, the slot an invalidate frees, the frames that
//! preload what, and that the region drawn after the invalidate resolves to
//! the draw's colour. Checks stay on the colour resolve and the depth-test
//! state; the depth/stencil plane through `ds_write` is
//! tests/es3_msaa_mali.rs's, not this file's.
//!
//! ES 3.0 4.5.1 leaves the invalidated contents undefined, so nothing here
//! asserts a pixel that only the invalidated contents could give (where the
//! model happens to survive the resolved image into every sample, the test
//! says so and does not pin it); every case matches the specification today,
//! so no test is `#[ignore]`d. HOST-ONLY: the model, not the G610, executes
//! the descriptors (BOARD-UNVERIFIED).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_mali_invalidate
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo

#![cfg(feature = "msaa-fbo")]
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]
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

/// What `mali_draw` answers for a draw it takes: the mock's queue.
const TAKEN: i32 = 0;

/// What the back end was handed by one draw, and what the Mali made of it.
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
    /// What `mali_draw` answered ([`TAKEN`] for a draw it takes).
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
/// The ids `depth_resolve` was asked for.
static DEPTH_ASKED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// The ids `attachment_gone` was told, in order.
static GONE: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// The triangle the next draws rasterise in the model (clip space xyzw x3,
/// then the colour the model paints a covered sample with).
static TRIANGLE: Mutex<[f32; 16]> = Mutex::new([0.0; 16]);

/// The Mali's rotated 4x grid, as fractions of a pixel.
const SAMPLE_POS: [(f32, f32); 4] = [(0.375, 0.125), (0.875, 0.375), (0.125, 0.625), (0.625, 0.875)];

/// The colour the second draws write (the model paints what `draw` hands it).
const COLOUR: [f32; 4] = [0.25, 0.5, 0.75, 1.0];
/// The colour the model paints render target 1 (the second fragment output).
const RT1_COLOUR: [f32; 4] = [0.75, 0.25, 0.5, 1.0];
/// The colour the first draws write, before the invalidate.
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

fn bytes(rgba: [f32; 4]) -> [u8; 4] {
    rgba.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

fn covered(tri: &[f32; 16], x: f32, y: f32) -> bool {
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

/* ---- the rig: the REAL Mali over a mock OSAL and a GPU model ------------- */

mod gpu {
    use super::*;
    use std::sync::atomic::{AtomicI64, AtomicU64};
    use yakogl::mali::backend::{mali_attachment_gone, mali_depth_resolve, mali_init};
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
    /// allocation of its size.
    static FREED: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());
    /// The application triangles drawn and not yet executed, in draw order:
    /// each RUN_IDVS of a stream takes the next.
    static PENDING: Mutex<Vec<[f32; 16]>> = Mutex::new(Vec::new());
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
        /// Every render target, `Render Target Count` of them.
        pub rts: Vec<RgbRenderTarget>,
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

    /// Run the stream at `gpu` as the GPU would: the register moves are
    /// followed, every RUN_IDVS takes the next pending triangle, every
    /// RUN_FRAGMENT reads its framebuffer descriptor and executes the frame
    /// ([`run_frame`]). The depth/stencil plane is unpacked, not executed.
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
    fn run_frame(ptr: u64, tris: &[[f32; 16]]) -> Frame {
        let fbd = ptr & !0x3f;
        let params = FramebufferParameters::unpack(&read::<64>(fbd)).unwrap();
        let ext = fbd + Framebuffer::LENGTH as u64;
        let zs = (ptr & 2 != 0).then(|| ZsCrcExtension::unpack_as(&read::<64>(ext), &LINEAR_ZS).unwrap().zs);
        let rt_at = ext + if ptr & 2 != 0 { 64 } else { 0 };
        let count = params.render_target_count.max(1) as u64;
        let rts: Vec<RgbRenderTarget> = (0..count)
            .map(|i| RgbRenderTarget::unpack_as(&read::<64>(rt_at + 64 * i), &["Writeback Format"]).unwrap())
            .collect();
        let rt = rts[0];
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
        /* targets 1.. of a frame of several: cleared, painted RT1_COLOUR */
        for rt in rts.iter().skip(1) {
            assert!(preload.is_none(), "a frame of several targets preloads none");
            let mut tile = vec![[rt.clear.color_0.to_le_bytes(); 4]; (w * h) as usize];
            for tri in tris {
                for y in 0..h {
                    for x in 0..w {
                        for (s, sample) in tile[(y * w + x) as usize][..n].iter_mut().enumerate() {
                            let (cx, cy) = sample_at(x, y, s, w, h);
                            if covered(tri, cx, cy) {
                                *sample = bytes(RT1_COLOUR);
                            }
                        }
                    }
                }
            }
            write_back(rt, &tile, w, h, n);
        }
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
        /* the draws: a covered sample takes the colour the test handed */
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
                            *sample = bytes([tri[12], tri[13], tri[14], tri[15]]);
                        }
                    }
                }
            }
        }
        write_back(&rt, &tile, w, h, n);
        Frame { params, rt, rts, zs, preload, draws: tris.len() }
    }

    /// One render target's writeback, by its `Writeback MSAA`.
    fn write_back(rt: &RgbRenderTarget, tile: &[[[u8; 4]; 4]], w: u32, h: u32, n: usize) {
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

    /// Records the ids the back end is told are gone, then runs the Mali's.
    unsafe extern "C" fn w_gone(id: u32) {
        GONE.lock().unwrap().push(id);
        mali_attachment_gone(id);
    }

    /// # Safety
    /// The caller holds the file's lock.
    pub unsafe fn install() {
        /* the Mali's own draw-buffer limit (`mali::backend::DRAW_TARGETS`) */
        backend::HOST_DRAW_TARGETS.store(yakogl::mali::backend::DRAW_TARGETS as u8, Ordering::Relaxed);
        osal_set_ops(&OSAL);
        // SAFETY: a table of entry points and plain values; the copy is
        // leaked, so it outlives every call through it.
        let mut t = unsafe { core::ptr::read(&yakogl::mali::backend::yakogl_backend_mali) };
        assert_eq!(t.max_samples, 4, "msaa-fbo turns the Mali's 4x framebuffer objects on");
        t.draw = Some(w_draw);
        t.depth_resolve = Some(w_depth_resolve);
        t.attachment_gone = Some(w_gone);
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
}

fn record(d: &GlesDraw, mali: i32) {
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        targets: d.targets[..n].iter().map(|t| (t.gpu, t.format)).collect(),
        gpu: d.target_gpu,
        samples: d.samples,
        depth_id: d.depth_id,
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
        glDisable(GL_STENCIL_TEST);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    DEPTH_ASKED.lock().unwrap().clear();
    GONE.lock().unwrap().clear();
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

/// A bound 8x8 framebuffer with a 4x RGBA8 renderbuffer on colour 0 and,
/// when `depth` is set, a 4x DEPTH_COMPONENT24 one of the same count.
fn framebuffer(samples: GLsizei, depth: bool) -> Fbo {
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
        assert_eq!(e, GL_NO_ERROR, "{samples} samples of {format:#x}");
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
    fbo
}

/// A bound 8x8 framebuffer of a 4x RGBA8 renderbuffer and a 4x
/// DEPTH24_STENCIL8 one on GL_DEPTH_STENCIL_ATTACHMENT.
fn ds_framebuffer() -> Fbo {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL call.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let mut fbo = Fbo { fb, rbs: Vec::new() };
    for (format, point) in [(GL_RGBA8, GL_COLOR_ATTACHMENT0), (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT)] {
        let (e, rb) = storage(4, format);
        assert_eq!(e, GL_NO_ERROR, "4x storage of {format:#x}");
        fbo.rbs.push(rb);
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb) };
    }
    let buf = [GL_COLOR_ATTACHMENT0];
    // SAFETY: plain GL calls.
    unsafe {
        glDrawBuffers(1, buf.as_ptr());
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    fbo
}

/// The id the GL core names renderbuffer `rb`'s contents under
/// (`attachment_gone`, `ds_object_id`): the colour renderbuffer's sample
/// store and the depth/stencil object share the form.
fn rb_ds_id(rb: GLuint) -> u32 {
    use yakogl::gl::names::{self, Kind};
    let c = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    yakogl::gl::context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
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

/// The current program: one float output (the model paints the colour
/// `draw` hands it, not this constant).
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
/// The lower-left half: on the 8x8 target the pixels with x + y < 7 are
/// wholly inside, those with x + y = 7 have two of their four samples in.
static HALF: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0];

/// Draw one triangle painting `colour` and hand back what the back end was
/// given for it.
fn draw(tri: &'static [f32; 12], colour: [f32; 4]) -> Seen {
    SEEN.lock().unwrap().clear();
    let mut t = [0.0; 16];
    t[..12].copy_from_slice(tri);
    t[12..].copy_from_slice(&colour);
    *TRIANGLE.lock().unwrap() = t;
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

/// A 4x draw, checked as such.
fn paint(tri: &'static [f32; 12], colour: [f32; 4]) -> Seen {
    program();
    let s = draw(tri, colour);
    assert_eq!((s.samples, s.mali), (4, TAKEN), "{s:?}");
    s
}

/// Clear the bound framebuffer's colour to black, carried out at once.
fn clear_black() {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 0.0, 0.0, 0.0);
        glClearDepthf(1.0);
        glClearStencil(0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// Blit `read`'s colour into a fresh single-sample framebuffer of the same
/// size and return the GL error and that framebuffer (left bound for
/// reading). The depth/stencil planes are not blitted: this file checks the
/// colour resolve only.
fn resolve_blit(read: &Fbo) -> (GLenum, Fbo) {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL calls.
    let dst = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let (e, rb) = storage(0, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        let buf = [GL_COLOR_ATTACHMENT0];
        glDrawBuffers(1, buf.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        Fbo { fb, rbs: vec![rb] }
    };
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_COLOR_BUFFER_BIT, GL_NEAREST);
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

/// The pixels a [`HALF`] draw of [`COLOUR`] paints wholly (x + y < 7): the
/// resolve of a region drawn after an invalidate must show them whatever the
/// invalidated contents became (ES 3.0 4.5.1). Pixels the draw only cuts,
/// and pixels it does not reach, are not compared.
fn assert_drawn_half(px: &[[u8; 4]], what: &str) {
    let c = bytes(COLOUR);
    for y in 0..8 {
        for x in 0..8 {
            if x + y < 7 {
                assert_eq!(px[y * 8 + x], c, "{what}: drawn pixel ({x},{y})");
            }
        }
    }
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

/* ---- invalidate helpers --------------------------------------------------- */

fn invalidate(atts: &[GLenum]) -> GLenum {
    // SAFETY: plain GL call; `atts` outlives it.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glInvalidateFramebuffer(GL_FRAMEBUFFER, atts.len() as GLsizei, atts.as_ptr());
    }
    err()
}

fn invalidate_sub(atts: &[GLenum], r: [GLint; 4]) -> GLenum {
    // SAFETY: plain GL call; `atts` outlives it.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glInvalidateSubFramebuffer(GL_FRAMEBUFFER, atts.len() as GLsizei, atts.as_ptr(), r[0], r[1], r[2], r[3]);
    }
    err()
}

/// The sample-store slot of the last frame that drew: where the Mali kept
/// the samples (its LAYERED write-back base).
fn last_store() -> u64 {
    gpu::frames().into_iter().rev().find(|f| f.draws != 0).expect("a frame that drew").rt.writeback_buffer.base
}

/// The frame the next `paint` makes is [`gpu::reset`]ed away and then
/// examined: it is the draw's frame (first) and its resolve (second).
fn assert_draw_and_resolve(frames: &[gpu::Frame], rb: u64) {
    use yakogl::mali::genxml::v10::Msaa;
    let [draw, resolve] = frames else { panic!("a draw frame and its resolve: {frames:#?}") };
    assert_eq!((draw.draws, draw.params.sample_count), (1, 4));
    assert_eq!(draw.rt.writeback_buffer.base, last_store(), "the slot the draw writes");
    assert_eq!(resolve.draws, 0);
    assert_eq!(resolve.rt.writeback_msaa, Msaa::AVERAGE);
    assert_eq!(resolve.rt.writeback_buffer.base, rb, "the resolve averages into the renderbuffer");
}

/// The whole colour attachment of a fresh, black, once-drawn 4x FBO:
/// `glInvalidateFramebuffer` names the renderbuffer's id gone, frees the
/// slot of samples it kept, and the next draw starts from the renderbuffer's
/// resolved image in every sample, never from the dropped samples; the
/// region that draw paints resolves to its colour with no GL error.
#[test]
fn colour_invalidate_then_partial_draw_and_resolve() {
    let _g = context();
    let fbo = framebuffer(4, false);
    clear_black();
    let first = paint(&FULL, RED);
    let store = last_store();
    assert!(gpu::live(store), "the draw keeps its samples");
    GONE.lock().unwrap().clear();
    assert_eq!(invalidate(&[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR);
    assert!(GONE.lock().unwrap().contains(&rb_ds_id(fbo.rbs[0])), "attachment_gone: {:?}", GONE.lock().unwrap());
    assert!(!gpu::live(store), "the invalidated renderbuffer's slot is freed");
    gpu::reset();
    let again = paint(&HALF, COLOUR);
    assert_eq!(again.gpu, first.gpu, "the same storage");
    let frames = gpu::frames();
    assert_draw_and_resolve(&frames, again.gpu);
    let p = frames[0].preload.expect("the next frame starts from the image, not the dropped samples");
    assert_eq!((p.samples, p.plane.pointer), (1, again.gpu), "the resolved image into every sample");
    assert!(!p.flags.multisample_enable && !p.flags.evaluate_per_sample);
    // (outside the half the surviving image shows through: today the model's
    // RED, an undefined value ES 3.0 4.5.1 allows, so it is not asserted.)
    let (e, dst) = resolve_blit(&fbo);
    assert_eq!(e, GL_NO_ERROR);
    assert_drawn_half(&read_pixels(dst.fb), "after a colour invalidate");
}

/// The resolve of an invalidated source, with no draw in between, is
/// accepted (the renderbuffer's resolved storage is there, its samples are
/// not), and a draw after that still reaches the Mali at 4 samples.
#[test]
fn invalidate_then_resolve_without_a_new_draw_is_accepted() {
    let _g = context();
    let fbo = framebuffer(4, false);
    clear_black();
    paint(&FULL, RED);
    GONE.lock().unwrap().clear();
    assert_eq!(invalidate(&[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR);
    assert!(GONE.lock().unwrap().contains(&rb_ds_id(fbo.rbs[0])), "attachment_gone: {:?}", GONE.lock().unwrap());
    let (e, _dst) = resolve_blit(&fbo);
    assert_eq!(e, GL_NO_ERROR);
    // SAFETY: a framebuffer this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(paint(&HALF, COLOUR).samples, 4);
}

/// Depth invalidation of a 4x colour+depth FBO: the back end is told the
/// depth renderbuffer's id gone and not the colour's, the colour slot
/// survives, and the next frame still loads the colour samples but loads no
/// depth (its planes went with the attachment; ES 3.0 4.5.1 leaves the
/// invalidated depth undefined, so starting it from the frame's clear value
/// is conformant and today's result). The depth-tested draw after it is a 4x
/// kick with a depth id, and the region it paints resolves to its colour.
#[test]
fn depth_invalidate_then_partial_draw_and_resolve() {
    use yakogl::mali::genxml::v10::PrePostFrameShaderMode;
    let _g = context();
    let fbo = framebuffer(4, true);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
    }
    clear_black();
    let first = paint(&FULL, RED);
    assert_ne!(first.depth_id, 0, "the draw carries the depth attachment");
    let store = last_store();
    assert!(gpu::live(store), "the colour samples are kept");
    GONE.lock().unwrap().clear();
    assert_eq!(invalidate(&[GL_DEPTH_ATTACHMENT]), GL_NO_ERROR);
    assert!(GONE.lock().unwrap().contains(&rb_ds_id(fbo.rbs[1])), "attachment_gone: {:?}", GONE.lock().unwrap());
    assert!(!GONE.lock().unwrap().contains(&rb_ds_id(fbo.rbs[0])), "colour kept: {:?}", GONE.lock().unwrap());
    assert!(gpu::live(store), "a depth invalidate keeps the colour slot");
    gpu::reset();
    let again = paint(&HALF, COLOUR);
    assert_ne!(again.depth_id, 0, "the draw after it still carries the depth");
    let frames = gpu::frames();
    assert_draw_and_resolve(&frames, again.gpu);
    let p = frames[0].preload.expect("the redraw loads the kept colour samples");
    assert_eq!((p.samples, p.plane.pointer), (4, store), "the colour samples, not the image");
    assert!(p.flags.multisample_enable && p.flags.evaluate_per_sample);
    assert_eq!(frames[0].params.pre_frame_1, PrePostFrameShaderMode::NEVER, "the gone depth is not loaded");
    // SAFETY: plain GL call.
    unsafe { glDisable(GL_DEPTH_TEST) };
    let (e, dst) = resolve_blit(&fbo);
    assert_eq!(e, GL_NO_ERROR);
    assert_drawn_half(&read_pixels(dst.fb), "after a depth invalidate");
}

/// Invalidating colour and depth together: both ids are told gone, the
/// colour slot goes, and the next frame starts from the image in every
/// sample and loads no depth; the drawn region resolves to its colour.
#[test]
fn colour_and_depth_invalidate_together() {
    use yakogl::mali::genxml::v10::PrePostFrameShaderMode;
    let _g = context();
    let fbo = framebuffer(4, true);
    clear_black();
    paint(&FULL, RED);
    let store = last_store();
    GONE.lock().unwrap().clear();
    assert_eq!(invalidate(&[GL_COLOR_ATTACHMENT0, GL_DEPTH_ATTACHMENT]), GL_NO_ERROR);
    let gone = GONE.lock().unwrap().clone();
    assert!(gone.contains(&rb_ds_id(fbo.rbs[0])) && gone.contains(&rb_ds_id(fbo.rbs[1])), "{gone:?}");
    assert!(!gpu::live(store));
    gpu::reset();
    let again = paint(&HALF, COLOUR);
    let frames = gpu::frames();
    assert_draw_and_resolve(&frames, again.gpu);
    let p = frames[0].preload.expect("the frame starts from the image");
    assert_eq!((p.samples, p.plane.pointer), (1, again.gpu));
    assert_eq!(frames[0].params.pre_frame_1, PrePostFrameShaderMode::NEVER);
    let (e, dst) = resolve_blit(&fbo);
    assert_eq!(e, GL_NO_ERROR);
    assert_drawn_half(&read_pixels(dst.fb), "after a colour+depth invalidate");
}

/// A whole-attachment invalidate of one side of a 4x DEPTH24_STENCIL8
/// attachment (`att` is GL_DEPTH_STENCIL_ATTACHMENT or GL_STENCIL_ATTACHMENT):
/// the back end is told the depth/stencil renderbuffer's id gone and not the
/// colour's; the colour slot survives and the next frame still loads the
/// colour samples; the stencil- (ALWAYS, REPLACE) and depth-tested draw
/// after it is a 4x kick with a depth id, and the region it paints resolves
/// to its colour. The stencil test and the depth test run against the
/// attachment's contents, which are undefined here; the state reaches the
/// back end as a 4x draw and the colour resolve is what the check reads
/// (the depth/stencil resolve through `ds_write` is tests/es3_msaa_mali.rs's).
fn ds_invalidate_then_partial_draw_and_resolve(att: GLenum) {
    let _g = context();
    let fbo = ds_framebuffer();
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
    }
    clear_black();
    paint(&FULL, RED);
    let store = last_store();
    assert!(gpu::live(store));
    GONE.lock().unwrap().clear();
    assert_eq!(invalidate(&[att]), GL_NO_ERROR);
    let gone = GONE.lock().unwrap().clone();
    /* the back end's entry carries no plane: it is told only when both
     * planes of the renderbuffer were named, one plane keeps the other */
    assert_eq!(gone.contains(&rb_ds_id(fbo.rbs[1])), att == GL_DEPTH_STENCIL_ATTACHMENT, "attachment_gone: {gone:?}");
    assert!(!gone.contains(&rb_ds_id(fbo.rbs[0])), "colour kept: {gone:?}");
    assert!(gpu::live(store), "a depth/stencil invalidate keeps the colour slot");
    gpu::reset();
    let again = paint(&HALF, COLOUR);
    assert_ne!(again.depth_id, 0);
    let frames = gpu::frames();
    assert_draw_and_resolve(&frames, again.gpu);
    let p = frames[0].preload.expect("the redraw loads the kept colour samples");
    assert_eq!((p.samples, p.plane.pointer), (4, store));
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    let (e, dst) = resolve_blit(&fbo);
    assert_eq!(e, GL_NO_ERROR);
    assert_drawn_half(&read_pixels(dst.fb), "after a depth/stencil invalidate");
}

#[test]
fn depth_stencil_invalidate_then_partial_draw_and_resolve() {
    ds_invalidate_then_partial_draw_and_resolve(GL_DEPTH_STENCIL_ATTACHMENT);
}

#[test]
fn stencil_invalidate_then_partial_draw_and_resolve() {
    ds_invalidate_then_partial_draw_and_resolve(GL_STENCIL_ATTACHMENT);
}

/// glInvalidateSubFramebuffer of a region keeps everything (the rectangle
/// may cover nothing, ES 3.0 4.5.1): no id is told gone, no slot is freed,
/// the next frame still loads the samples, and the resolve of the region
/// drawn after it shows the draw.
#[test]
fn invalidate_sub_framebuffer_then_draw_and_resolve() {
    let _g = context();
    let fbo = framebuffer(4, true);
    clear_black();
    paint(&FULL, RED);
    let store = last_store();
    GONE.lock().unwrap().clear();
    assert_eq!(invalidate_sub(&[GL_COLOR_ATTACHMENT0, GL_DEPTH_ATTACHMENT], [2, 2, 3, 3]), GL_NO_ERROR);
    assert!(GONE.lock().unwrap().is_empty(), "the Sub form tells nothing gone: {:?}", GONE.lock().unwrap());
    assert!(gpu::live(store), "the samples are kept");
    gpu::reset();
    let again = paint(&HALF, COLOUR);
    let frames = gpu::frames();
    assert_draw_and_resolve(&frames, again.gpu);
    let p = frames[0].preload.expect("the next frame still loads the samples");
    assert_eq!((p.samples, p.plane.pointer), (4, store));
    assert!(p.flags.multisample_enable && p.flags.evaluate_per_sample);
    let (e, dst) = resolve_blit(&fbo);
    assert_eq!(e, GL_NO_ERROR);
    let px = read_pixels(dst.fb);
    assert_drawn_half(&px, "after a sub invalidate");
    // the samples outside the draw (and outside the invalidated part)
    // survive the resolve: the first draw's RED shows there.
    for y in 0..8 {
        for x in 0..8 {
            if x + y > 7 {
                assert_eq!(px[y * 8 + x], bytes(RED), "surviving pixel ({x},{y})");
            }
        }
    }
}

/// Invalidate, then give the renderbuffer storage again at 4x: the whole
/// count survives, the framebuffer stays complete, and the draw into the new
/// storage resolves to its colour.
#[test]
fn invalidate_then_restorage_then_draw_and_resolve() {
    let _g = context();
    let fbo = framebuffer(4, false);
    clear_black();
    paint(&FULL, RED);
    let store = last_store();
    assert_eq!(invalidate(&[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR);
    assert!(!gpu::live(store));
    // SAFETY: the colour renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, fbo.rbs[0]);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, 8, 8);
        assert_eq!(glGetError(), GL_NO_ERROR);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(rb_samples(fbo.rbs[0]), 4);
    gpu::reset();
    let again = paint(&HALF, COLOUR);
    let frames = gpu::frames();
    assert_draw_and_resolve(&frames, again.gpu);
    let p = frames[0].preload.expect("new storage starts from its image");
    assert_eq!((p.samples, p.plane.pointer), (1, again.gpu));
    let (e, dst) = resolve_blit(&fbo);
    assert_eq!(e, GL_NO_ERROR);
    assert_drawn_half(&read_pixels(dst.fb), "after an invalidate and re-storage");
}

/// Two outputs: `o0` to location 0, `o1` to location 1 (the model paints
/// target 0 the colour `draw` hands it and target 1 [`RT1_COLOUR`]).
fn program_two() {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
         void main() { o0 = vec4(0.25, 0.5, 0.75, 1.0); o1 = vec4(0.75, 0.25, 0.5, 1.0); }\n",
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

/// Resolve blit of colour attachment `point` of `read` into a fresh 1x target.
fn resolve_blit_of(read: &Fbo, point: GLenum) -> (GLenum, Fbo) {
    let mut fb = 0;
    // SAFETY: plain GL calls on names this test made.
    let dst = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let (e, rb) = storage(0, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        Fbo { fb, rbs: vec![rb] }
    };
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(point);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    (err(), dst)
}

/// Invalidating GL_COLOR_ATTACHMENT1 of a 4x two-target FBO names only
/// renderbuffer 1 gone and frees only its slot; attachment 0's samples stay
/// and its resolve still shows the draw's half-covered triangle.
#[test]
fn invalidating_attachment1_leaves_attachment0_intact() {
    let _g = context();
    let mut fb = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let mut fbo = Fbo { fb, rbs: Vec::new() };
    for point in [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1] {
        let (e, rb) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        fbo.rbs.push(rb);
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb) };
    }
    let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    // SAFETY: plain GL calls; two draw buffers.
    unsafe {
        glDrawBuffers(2, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR);
    program_two();
    // SAFETY: plain GL calls (a frame of several targets starts from a clear).
    unsafe {
        glClearColor(0.0, 0.0, 0.0, 0.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    let s = draw(&HALF, COLOUR);
    assert_eq!((s.samples, s.mali, s.targets.len()), (4, TAKEN, 2), "{s:?}");
    let frames = gpu::frames();
    let draw_frame = frames.iter().rev().find(|f| f.draws != 0).expect("a frame that drew");
    assert_eq!(draw_frame.rts.len(), 2);
    let stores: Vec<u64> = draw_frame.rts.iter().map(|r| r.writeback_buffer.base).collect();
    assert_ne!(stores[0], stores[1]);
    assert!(stores.iter().all(|&g| gpu::live(g)), "both slots kept");

    GONE.lock().unwrap().clear();
    assert_eq!(invalidate(&[GL_COLOR_ATTACHMENT1]), GL_NO_ERROR);
    {
        let gone = GONE.lock().unwrap();
        assert!(gone.contains(&rb_ds_id(fbo.rbs[1])), "attachment 1 told gone: {gone:?}");
        assert!(!gone.contains(&rb_ds_id(fbo.rbs[0])), "attachment 0 not told gone: {gone:?}");
    }
    assert!(!gpu::live(stores[1]), "attachment 1's slot is freed");
    assert!(gpu::live(stores[0]), "attachment 0's slot survives");

    let (e, dst) = resolve_blit_of(&fbo, GL_COLOR_ATTACHMENT0);
    assert_eq!(e, GL_NO_ERROR);
    let px = read_pixels(dst.fb);
    let c = bytes(COLOUR);
    for y in 0..8 {
        for x in 0..8 {
            let p = px[y * 8 + x];
            if x + y == 7 {
                for k in 0..4 {
                    assert!((i32::from(p[k]) - i32::from(c[k]) / 2).abs() <= 1, "edge ({x},{y}) {p:?}");
                }
            } else if x + y < 7 {
                assert_eq!(p, c, "interior ({x},{y})");
            } else {
                assert_eq!(p, [0; 4], "outside ({x},{y})");
            }
        }
    }
    drop(dst);
    // The invalidated target's resolve is accepted (contents undefined).
    let (e, _dst1) = resolve_blit_of(&fbo, GL_COLOR_ATTACHMENT1);
    assert_eq!(e, GL_NO_ERROR);
}
