// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The life of a 4x RGBA8 renderbuffer on the Mali (Valhall G610) under
//! `msaa-fbo`, through the GL API, on the host (mali-msaa-life-tests):
//! draw and resolve; delete the renderbuffer while it is attached (to the
//! bound framebuffer, and to one that is not bound) and watch its slot of
//! the sample store go; store it again at a new size, at 1x and back at 4x,
//! where the first frame must not preload the old samples; and a loop of 64
//! create / draw / resolve / delete rounds that keeps the store bounded.
//! One colour target only.
//!
//! The sample store is keyed on `GlesDraw::target_id` / `target_gen`
//! (mali-msaa-key, `sample_id` in src/mali/backend.rs) and a slot is freed
//! by `mali_attachment_gone` (deletion, respecification, a whole
//! invalidate). The back end exposes no count of its slots, so the tests
//! observe them through the mock OSAL: the slot's memory is the colour
//! frame's `Writeback MSAA` LAYERED buffer, and `gpu::live` says whether
//! the OSAL still holds it; `gpu::live_count` counts every live buffer.
//!
//! The rig is that of tests/es3_msaa_mali.rs (the REAL Mali back end over a
//! mock OSAL whose submit runs a GPU model of the frame descriptors; no
//! shader is run, a covered sample takes the test shader's constant), copied
//! because that file is not a module of this one; its helpers take a size.
//! It needs `msaa-fbo`. HOST-ONLY: the model, not the G610, executes the
//! descriptors (BOARD-UNVERIFIED).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_mali_life
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo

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
    /// `GlesDraw::target_id` / `target_gen`: the renderbuffer behind
    /// colour target 0, the Mali's sample store key.
    target: (u32, u32),
    /// `GlesDraw::target_ids[k]` / `target_gens[k]` of each of
    /// `targets[..num_targets]`: the sample store key of each colour target.
    ids: Vec<(u32, u32)>,
    /// What `mali_draw` answered ([`TAKEN`] for a draw it takes, `-ENOTSUP`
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
/// What the model gives render targets 1.. of a frame of several (the
/// rig's; this file draws one colour target only).
const COLOUR_1: [f32; 4] = [0.75, 0.25, 0.5, 1.0];

/// What the test's shaders write to render target `rt`.
fn rt_colour(rt: usize) -> [f32; 4] {
    if rt == 0 {
        COLOUR
    } else {
        COLOUR_1
    }
}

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

/* ---- the real Mali over a mock OSAL and a GPU model ---------------------- */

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
        /// Render target 0 (`rts[0]`).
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
        /* render target 0, then each of targets 1.. of a frame of several
         * (cleared: the frame builder preloads target 0 only) */
        for (i, rt) in rts.iter().enumerate().skip(1) {
            assert!(preload.is_none(), "a frame of several targets preloads none");
            let mut tile = vec![[rt.clear.color_0.to_le_bytes(); 4]; (w * h) as usize];
            draw_tile(&mut tile, tris, w, h, n, rt_colour(i));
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
        draw_tile(&mut tile, tris, w, h, n, COLOUR);
        write_back(&rt, &tile, w, h, n);
        if let Some(z) = zs {
            run_zs(&params, &z, tris);
        }
        Frame { params, rt, rts, zs, preload, draws: tris.len() }
    }

    /// The frame's linear D24S8 write-back (`ZS.MSAA` SINGLE: sample 0 of
    /// each pixel): each word starts from the buffer when the frame preloads
    /// depth/stencil (pre frame 1; the model takes both planes back, so a
    /// test that relies on the values preloads both or neither) and from the
    /// frame's `Z Clear` / `S Clear` otherwise; then every triangle whose
    /// sample 0 of the pixel it covers writes depth 0.5 (the triangles' z 0
    /// at the default depth range). So the tests that read the values draw
    /// with a depth test the triangle passes and depth writes on, and no
    /// stencil writes.
    fn run_zs(params: &FramebufferParameters, z: &ZsTarget, tris: &[[f32; 12]]) {
        use yakogl::ds_retention::depth_unorm24;
        assert_eq!(z.msaa, Msaa::SINGLE);
        let (w, h, n) = (params.width, params.height, params.sample_count);
        let preload = params.pre_frame_1 != PrePostFrameShaderMode::NEVER;
        let clear = depth_unorm24(params.z_clear) | (params.s_clear & 0xff) << 24;
        for y in 0..h {
            for x in 0..w {
                let at = z.base + u64::from(y * z.row_stride + 4 * x);
                let mut word = if preload { u32::from_le_bytes(read::<4>(at)) } else { clear };
                let (cx, cy) = if n == 4 {
                    sample_at(x, y, 0, w, h)
                } else {
                    ((x as f32 + 0.5) / w as f32 * 2.0 - 1.0, (y as f32 + 0.5) / h as f32 * 2.0 - 1.0)
                };
                if tris.iter().any(|t| covered(t, cx, cy)) {
                    word = (word & 0xff00_0000) | depth_unorm24(0.5);
                }
                put(at, word.to_le_bytes());
            }
        }
    }

    /// The D24S8 word at GPU address `gpu`.
    pub fn zs_word(gpu: u64) -> u32 {
        u32::from_le_bytes(read::<4>(gpu))
    }

    /// The draws into one render target's tile buffer: a covered sample
    /// takes the shader's constant for that target, `colour`.
    fn draw_tile(tile: &mut [[[u8; 4]; 4]], tris: &[[f32; 12]], w: u32, h: u32, n: usize, colour: [f32; 4]) {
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
                            *sample = bytes(colour);
                        }
                    }
                }
            }
        }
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

    /// How many buffers are allocated (not given back to `gpu_free`).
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
        ids: (0..n).map(|k| (d.target_ids[k], d.target_gens[k])).collect(),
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
        glViewport(0, 0, 8, 8);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    DEPTH_ASKED.lock().unwrap().clear();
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
        }
    }
}

/// `glRenderbufferStorageMultisample(.., samples, GL_RGBA8, w, h)` on the
/// renderbuffer `rb` (bound by this call); its error.
fn store(rb: GLuint, samples: GLsizei, w: u32, h: u32) -> GLenum {
    // SAFETY: plain GL calls on a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w as GLsizei, h as GLsizei);
    }
    err()
}

/// A bound `w` x `h` framebuffer with an RGBA8 renderbuffer of `samples` on
/// colour 0, complete.
fn framebuffer(samples: GLsizei, w: u32, h: u32) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
    }
    assert_eq!(store(rb, samples, w, h), GL_NO_ERROR, "{samples} samples at {w}x{h}");
    let buf = [GL_COLOR_ATTACHMENT0];
    // SAFETY: a renderbuffer this test made; plain GL calls.
    unsafe {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        glDrawBuffers(1, buf.as_ptr());
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{samples} samples");
    }
    Fbo { fb, rbs: vec![rb] }
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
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
/// The lower-left half: an n x n target's pixels with x + y = n - 1 are cut
/// in two by its diagonal edge (two of the four samples).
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

/// Blit `read`'s colour (`w` x `h`) into a fresh single-sample framebuffer
/// of that size and return the GL error and its pixels.
fn resolve(read: &Fbo, w: u32, h: u32) -> (GLenum, Vec<[u8; 4]>) {
    let dst = framebuffer(0, w, h);
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, w as GLint, h as GLint, 0, 0, w as GLint, h as GLint, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    let e = err();
    let px = read_pixels(dst.fb, w, h);
    drop(dst);
    // SAFETY: a framebuffer this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, read.fb) };
    (e, px)
}

/// The `w` x `h` RGBA8 pixels of a framebuffer.
fn read_pixels(fb: GLuint, w: u32, h: u32) -> Vec<[u8; 4]> {
    let mut v = vec![[0u8; 4]; (w * h) as usize];
    // SAFETY: room for w x h RGBA8; a framebuffer this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// The resolved `pixels` of an `n` x `n` target over black after one half
/// was drawn ([`HALF`], or [`OTHER_HALF`] when `upper`): `COLOUR` exactly on
/// the pixels wholly inside, black wholly outside, and the mean of the two
/// (two of four samples, +-1) on the diagonal x + y = n - 1.
fn check_halves(pixels: &[[u8; 4]], n: usize, upper: bool, what: &str) {
    let colour = bytes(COLOUR);
    for y in 0..n {
        for x in 0..n {
            let p = pixels[y * n + x];
            let inside = if upper { x + y > n - 1 } else { x + y < n - 1 };
            if x + y == n - 1 {
                for c in 0..4 {
                    let half = i32::from(colour[c]) / 2;
                    assert!((i32::from(p[c]) - half).abs() <= 1, "{what}: edge pixel ({x},{y}) {p:?}");
                }
            } else if inside {
                assert_eq!(p, colour, "{what}: interior pixel ({x},{y})");
            } else {
                assert_eq!(p, [0; 4], "{what}: outside pixel ({x},{y})");
            }
        }
    }
}

fn assert_all(pixels: &[[u8; 4]], want: [u8; 4], what: &str) {
    for (i, p) in pixels.iter().enumerate() {
        assert_eq!(*p, want, "{what}: pixel {i}");
    }
}

/// The last two frames, those a 4x draw into the `h` rows high renderbuffer
/// at `rb` makes in one kick: the draw's frame writing its samples into the
/// sample store (Writeback MSAA LAYERED, one plane a sample of the
/// renderbuffer's rows), then the resolve frame reading them back each
/// sample its own and averaging them into the renderbuffer (AVERAGE at
/// `rb`). Returns the store's address: the slot's memory.
fn assert_kept_and_resolved(frames: &[gpu::Frame], rb: u64, h: u32) -> u64 {
    use yakogl::mali::genxml::v10::{Msaa, PrePostFrameShaderMode};
    use yakogl::msaa_hw::mali as hw;
    let [.., draw, resolve] = frames else { panic!("a draw frame and its resolve last: {frames:#?}") };
    let row = draw.rt.writeback_buffer.row_stride;
    let plane = hw::store_surface_stride(row, h).expect("a 64-byte row");
    assert_eq!((row, plane), (64, 64 * h), "8 or 16 RGBA8 texels on 64 bytes, {h} rows a plane");
    assert_eq!((draw.params.sample_count, draw.params.height), (4, h));
    assert_eq!(draw.rt.writeback_msaa.0, hw::ResolveMode::Layered.msaa());
    let store = draw.rt.writeback_buffer.base;
    assert_ne!(store, rb, "the samples are kept beside the renderbuffer, not in it");
    assert_eq!(draw.rt.writeback_buffer.surface_stride, plane);
    assert_eq!(resolve.draws, 0);
    assert_eq!(resolve.params.pre_frame_0, PrePostFrameShaderMode::ALWAYS);
    let p = resolve.preload.expect("the resolve reads the samples back");
    assert_eq!((p.samples, p.plane.pointer, p.plane.slice_stride), (4, store, plane));
    assert_eq!(resolve.rt.writeback_msaa, Msaa::AVERAGE);
    assert_eq!((resolve.rt.writeback_buffer.base, resolve.rt.writeback_buffer.surface_stride), (rb, 0));
    store
}

/// The first frame of `frames` starts from the renderbuffer's own resolved
/// image at `rb`, one value into every sample, not from kept samples.
fn assert_preloads_the_image(frames: &[gpu::Frame], rb: u64, what: &str) {
    let p = frames[0].preload.unwrap_or_else(|| panic!("{what}: a frame with no clear starts from the image"));
    assert_eq!((p.samples, p.plane.pointer), (1, rb), "{what}: the image into every sample, not stale samples");
    assert!(!p.flags.multisample_enable && !p.flags.evaluate_per_sample, "{what}");
}

fn delete_renderbuffer(rb: GLuint) {
    // SAFETY: one name this test made.
    unsafe { glDeleteRenderbuffers(1, &rb) };
    assert_eq!(err(), GL_NO_ERROR);
}

fn attachment_type() -> GLint {
    let mut v = -1;
    // SAFETY: one value; the bound framebuffer.
    unsafe {
        glGetFramebufferAttachmentParameteriv(
            GL_FRAMEBUFFER,
            GL_COLOR_ATTACHMENT0,
            GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE,
            &mut v,
        )
    };
    v
}

/* ---- the tests ------------------------------------------------------------ */

/// Draw and resolve, then delete the 4x renderbuffer while it is attached to
/// the bound framebuffer: GL detaches it there (ES 3.0 4.4.2.3) and, no
/// other framebuffer holding it, its storage goes; `mali_attachment_gone`
/// frees its slot at the deletion (the slot's memory is back with the OSAL
/// before any later draw or eviction), and the framebuffer is left with no
/// attachment.
#[test]
fn deleting_an_attached_4x_renderbuffer_frees_its_slot() {
    let _g = context();
    let mut fbo = framebuffer(4, 8, 8);
    program();
    clear_black();
    let s = draw(&HALF);
    assert_eq!((s.samples, s.mali), (4, TAKEN));
    assert_ne!(s.target.0, 0, "a renderbuffer has an identity");
    let store = assert_kept_and_resolved(&gpu::frames(), s.gpu, 8);
    let (e, px) = resolve(&fbo, 8, 8);
    assert_eq!(e, GL_NO_ERROR);
    check_halves(&px, 8, false, "the resolve before the deletion");
    assert!(gpu::live(store), "the slot holds the samples while the renderbuffer lives");
    // SAFETY: the framebuffer this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    delete_renderbuffer(fbo.rbs.remove(0));
    assert!(!gpu::live(store), "the deleted renderbuffer's slot is freed at the deletion");
    assert!(!gpu::live(s.gpu), "its storage is freed too");
    assert_eq!(attachment_type(), GL_NONE as GLint, "detached from the bound framebuffer");
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT);
}

/// A 4x renderbuffer deleted while attached to a framebuffer that is not
/// bound keeps its image (the name goes, the object stays until the
/// framebuffer lets go, ES 3.0 4.4.2.3): its slot stays too, and a later
/// draw into that framebuffer with no clear preloads the kept samples (the
/// other half over the first gives every sample the colour, the diagonal
/// included). Deleting the framebuffer then frees the slot.
#[test]
fn an_orphaned_4x_renderbuffer_keeps_its_slot_until_its_framebuffer_goes() {
    let _g = context();
    let mut fbo = framebuffer(4, 8, 8);
    program();
    clear_black();
    let first = draw(&HALF);
    let store = assert_kept_and_resolved(&gpu::frames(), first.gpu, 8);
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    delete_renderbuffer(fbo.rbs.remove(0));
    assert!(gpu::live(store), "the framebuffer still holds the renderbuffer: its samples stay");
    // SAFETY: the framebuffer this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(attachment_type(), GL_RENDERBUFFER as GLint);
    gpu::reset();
    let again = draw(&OTHER_HALF);
    assert_eq!(again.target, first.target, "the same renderbuffer and storage");
    let frames = gpu::frames();
    assert_eq!(assert_kept_and_resolved(&frames, again.gpu, 8), store, "the same slot");
    assert_eq!(frames[0].preload.map(|p| (p.samples, p.plane.pointer)), Some((4, store)), "the kept samples");
    let (e, px) = resolve(&fbo, 8, 8);
    assert_eq!(e, GL_NO_ERROR);
    assert_all(&px, bytes(COLOUR), "both halves, each sample its own");
    drop(fbo);
    assert_eq!(err(), GL_NO_ERROR);
    assert!(!gpu::live(store), "the slot goes when the last framebuffer lets the renderbuffer go");
    assert!(!gpu::live(first.gpu), "and the storage with it");
}

/// Storing the attached 4x renderbuffer again at a new size (16x16) gives it
/// a new `target_gen`: the old slot is freed at the respecification, the
/// framebuffer stays complete at the new size, and its first frame with no
/// clear preloads the new storage into every sample from a fresh slot of
/// the new layout, never the 8x8 samples.
#[test]
fn re_storing_at_a_new_size_does_not_preload_stale_samples() {
    let _g = context();
    let fbo = framebuffer(4, 8, 8);
    program();
    clear_black();
    let first = draw(&HALF);
    let old = assert_kept_and_resolved(&gpu::frames(), first.gpu, 8);
    assert_eq!(store(fbo.rbs[0], 4, 16, 16), GL_NO_ERROR);
    assert!(!gpu::live(old), "the old storage's slot is freed at the respecification");
    // SAFETY: the framebuffer this test made; plain GL call.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
        glViewport(0, 0, 16, 16);
    }
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    gpu::reset();
    /* no clear: only the new, zeroed storage may come back */
    let second = draw(&OTHER_HALF);
    assert_eq!((second.samples, second.target.0), (4, first.target.0), "the same renderbuffer at 4x");
    assert_ne!(second.target.1, first.target.1, "a new storage generation");
    let frames = gpu::frames();
    assert_eq!(frames[0].params.width, 16);
    let new = assert_kept_and_resolved(&frames, second.gpu, 16);
    assert!(gpu::live(new));
    assert_preloads_the_image(&frames, second.gpu, "the first frame at 16x16");
    let (e, px) = resolve(&fbo, 16, 16);
    assert_eq!(e, GL_NO_ERROR);
    check_halves(&px, 16, true, "the other half at 16x16, nothing of the 8x8 draw");
}

/// Storing the attached 4x renderbuffer again at 1x (0 samples) frees its slot and
/// draws single-sampled (no sample store, no resolve frame); storing it at
/// 4x once more starts a fresh slot whose first frame with no clear
/// preloads the new storage into every sample, not the samples of the
/// first 4x draw.
#[test]
fn re_storing_at_1x_and_back_at_4x_does_not_preload_stale_samples() {
    let _g = context();
    let fbo = framebuffer(4, 8, 8);
    program();
    clear_black();
    let first = draw(&HALF);
    let old = assert_kept_and_resolved(&gpu::frames(), first.gpu, 8);
    /* 0 samples: a request for 1 rounds up to the next count the Mali
     * keeps, 4 (ES 3.0 4.4.2.1) */
    assert_eq!(store(fbo.rbs[0], 0, 8, 8), GL_NO_ERROR);
    assert!(!gpu::live(old), "the 4x storage's slot is freed when it becomes 1x");
    // SAFETY: the framebuffer this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(geti(GL_SAMPLES), 0, "a single-sample framebuffer");
    gpu::reset();
    let one = draw(&HALF);
    assert_eq!(one.samples, 1);
    assert_ne!(one.target.1, first.target.1, "a new storage generation");
    let frames = gpu::frames();
    assert_eq!(frames.len(), 1, "a 1x draw is one frame, no resolve: {frames:#?}");
    assert_eq!(frames[0].params.sample_count, 1);
    assert_eq!(frames[0].rt.writeback_buffer.base, one.gpu, "written straight into the renderbuffer");
    assert_eq!(store(fbo.rbs[0], 4, 8, 8), GL_NO_ERROR);
    // SAFETY: the framebuffer this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(geti(GL_SAMPLES), 4);
    gpu::reset();
    /* no clear: the stale 4x samples were the lower half, so a reload of
     * them would colour the whole target */
    let back = draw(&OTHER_HALF);
    assert_eq!(back.samples, 4);
    assert_eq!(back.target.0, first.target.0, "the same renderbuffer");
    assert!(back.target.1 != first.target.1 && back.target.1 != one.target.1, "a third storage generation");
    let frames = gpu::frames();
    assert_kept_and_resolved(&frames, back.gpu, 8);
    assert_preloads_the_image(&frames, back.gpu, "the first frame back at 4x");
    let (e, px) = resolve(&fbo, 8, 8);
    assert_eq!(e, GL_NO_ERROR);
    check_halves(&px, 8, true, "back at 4x: the other half only");
}

/// 64 rounds of create, draw, resolve and delete of a 4x framebuffer and its
/// renderbuffer: every round gets a new renderbuffer identity, its slot is
/// freed when it is deleted, and the OSAL's live buffers come back to the
/// same count after each round, so the sample store stays bounded (it does
/// not wait for its least recently used eviction to let a slot go).
#[test]
fn a_loop_of_64_create_and_delete_keeps_the_store_bounded() {
    let _g = context();
    program();
    let mut ids = Vec::new();
    let mut base = None;
    for round in 0..64 {
        let fbo = framebuffer(4, 8, 8);
        clear_black();
        let s = draw(&HALF);
        assert_eq!(s.samples, 4, "round {round}");
        let store = assert_kept_and_resolved(&gpu::frames(), s.gpu, 8);
        assert!(gpu::live(store), "round {round}");
        let (e, px) = resolve(&fbo, 8, 8);
        assert_eq!(e, GL_NO_ERROR, "round {round}");
        check_halves(&px, 8, false, &format!("round {round}"));
        assert!(!ids.contains(&s.target), "round {round}: a new renderbuffer identity");
        ids.push(s.target);
        drop(fbo);
        assert_eq!(err(), GL_NO_ERROR);
        assert!(!gpu::live(store), "round {round}: the deleted renderbuffer's slot is freed");
        gpu::reset();
        let live = gpu::live_count();
        match base {
            None => base = Some(live),
            Some(b) => assert_eq!(live, b, "round {round}: the live buffers stay at the first round's count"),
        }
    }
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}
