// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The depth/stencil resolve blit from a 4x FBO to a 1x FBO of the same
//! depth/stencil format on the Mali (G610), through the GL API, on the host
//! (mali-msaa-ds-resolve-tests). The GL-core version is
//! tests/es3_msaa_ds_resolve.rs.
//!
//! A depth ramp (and a stencil reference) is drawn into a 4x RGBA8 +
//! DEPTH24_STENCIL8 framebuffer; NEAREST, same rectangle, it is blitted with
//! DEPTH, STENCIL and both bits into a 1x one, whose planes are checked
//! (sample 0 of each pixel, the Z/S write-back of a 4x frame) and whose
//! colour a depth-only or stencil-only blit must not touch. Then a draw in
//! the 1x framebuffer with the depth test (GL_LESS) or the stencil test
//! (GL_EQUAL) on shows the resolved values decide which pixels pass.
//! The rig is that of tests/es3_msaa_mali_invalidate_ds.rs (the REAL Mali
//! back end over a mock OSAL whose submit runs a GPU model), copied because
//! that file is not a module of this one, plus a depth/stencil unit in the
//! model (`Model`): draws write the interpolated depth and the stencil
//! reference at sample 0, and the tests the test sets (LESS, EQUAL) gate the
//! colour. HOST-ONLY: the model, not the G610, executes the descriptors
//! (BOARD-UNVERIFIED).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_mali_ds_resolve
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

/// What the model's depth/stencil unit does for the draws that follow.
#[derive(Clone, Copy, Default)]
struct Model {
    /// A sample passes only where its depth is below the stored one (GL_LESS).
    depth_less: bool,
    /// A sample passes only where the stored stencil equals this.
    stencil_eq: Option<u8>,
    /// Sample 0 of a pixel a draw passes takes this stencil (GL_REPLACE).
    stencil_write: Option<u8>,
    /// Depth writes are off (glDepthMask(GL_FALSE)): a passing sample keeps its depth.
    keep_depth: bool,
}

static MODEL: Mutex<Model> =
    Mutex::new(Model { depth_less: false, stencil_eq: None, stencil_write: None, keep_depth: false });

/// The clip-space z of triangle `tri` at clip-space (x, y), w being 1.
fn depth_at(tri: &[f32; 16], x: f32, y: f32) -> f32 {
    let (x0, y0, x1, y1, x2, y2) = (tri[0], tri[1], tri[4], tri[5], tri[8], tri[9]);
    let det = (y1 - y2) * (x0 - x2) + (x2 - x1) * (y0 - y2);
    let l0 = ((y1 - y2) * (x - x2) + (x2 - x1) * (y - y2)) / det;
    let l1 = ((y2 - y0) * (x - x2) + (x0 - x2) * (y - y2)) / det;
    l0 * tri[2] + l1 * tri[6] + (1.0 - l0 - l1) * tri[10]
}

/// The Mali's rotated 4x grid, as fractions of a pixel.
const SAMPLE_POS: [(f32, f32); 4] = [(0.375, 0.125), (0.875, 0.375), (0.125, 0.625), (0.625, 0.875)];

/// The colour the second draws write (the model paints what `draw` hands it).
const COLOUR: [f32; 4] = [0.25, 0.5, 0.75, 1.0];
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
    use yakogl::ds_retention::depth_unorm24;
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
    /// ([`run_frame`]). The depth/stencil plane is executed by [`Model`].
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
        /* the depth/stencil words: sample 0 of each pixel (ZS.MSAA SINGLE),
         * from the buffer when the frame preloads them, else the clears */
        let m = *MODEL.lock().unwrap();
        let mut words: Vec<u32> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                match (&zs, params.pre_frame_1 != PrePostFrameShaderMode::NEVER) {
                    (Some(z), true) => u32::from_le_bytes(read::<4>(z.base + u64::from(y * z.row_stride + 4 * x))),
                    _ => depth_unorm24(params.z_clear) | (params.s_clear & 0xff) << 24,
                }
            })
            .collect();
        /* the draws: a covered sample that passes the model's tests takes the
         * colour the test handed; sample 0 of a pixel writes depth/stencil */
        for tri in tris {
            for y in 0..h {
                for x in 0..w {
                    let word = words[(y * w + x) as usize];
                    let mut wrote = None;
                    for (s, sample) in tile[(y * w + x) as usize][..n].iter_mut().enumerate() {
                        let (cx, cy) = if n == 4 {
                            sample_at(x, y, s, w, h)
                        } else {
                            ((x as f32 + 0.5) / w as f32 * 2.0 - 1.0, (y as f32 + 0.5) / h as f32 * 2.0 - 1.0)
                        };
                        if !covered(tri, cx, cy) {
                            continue;
                        }
                        let d = depth_unorm24(((depth_at(tri, cx, cy) + 1.0) * 0.5).clamp(0.0, 1.0));
                        let pass = (!m.depth_less || d < (word & 0xff_ffff))
                            && m.stencil_eq.is_none_or(|r| (word >> 24) as u8 == r);
                        if !pass {
                            continue;
                        }
                        *sample = bytes([tri[12], tri[13], tri[14], tri[15]]);
                        if s == 0 {
                            wrote = Some(d);
                        }
                    }
                    if let Some(d) = wrote {
                        let st = m.stencil_write.map_or(word >> 24, u32::from);
                        words[(y * w + x) as usize] = if m.keep_depth { word & 0xff_ffff } else { d } | st << 24;
                    }
                }
            }
        }
        if let Some(z) = &zs {
            for (i, word) in words.iter().enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                put(z.base + u64::from(y * z.row_stride + 4 * x), word.to_le_bytes());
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

    /// Records the ids the back end is told are gone, then runs the Mali's.
    unsafe extern "C" fn w_gone(id: u32) {
        GONE.lock().unwrap().push(id);
        mali_attachment_gone(id);
    }

    /// # Safety
    /// The caller holds the file's lock.
    pub unsafe fn install() {
        /* one colour target: this file draws into one at a time */
        backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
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
    *MODEL.lock().unwrap() = Model::default();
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

/* ---- depth/stencil resolve ------------------------------------------------ */

/// A depth ramp over the whole target: clip z = clip x, so the depth of a
/// sample at pixel column x is (x + dx) / 8 (w = 1, the default range).
static RAMP: [f32; 12] = [-1.0, -1.0, -1.0, 1.0, 3.0, -1.0, 3.0, 1.0, -1.0, 3.0, -1.0, 1.0];

/// The ramp's depth at sample 0 of column `x` (offset 0.375 of a pixel).
fn ramp0(x: usize) -> f32 {
    (x as f32 + 0.375) / 8.0
}

/// What the destination's colour, depth and stencil are cleared to before a
/// blit, so a plane the blit must leave alone is told from one it writes.
const DST_COLOUR: [f32; 4] = [0.5, 0.25, 0.0, 1.0];
const DST_DEPTH: f32 = 0.25;
const DST_STENCIL: u8 = 0x33;
/// The stencil reference the 4x draws write.
const REF: u8 = 7;

/// The Mali's 8x8 depth plane of object `id` (`mali_depth_resolve`).
fn mali_depth(id: u32) -> Vec<f32> {
    let mut v = vec![-1.0f32; 64];
    // SAFETY: 8 rows of 8 floats.
    let rc = unsafe { yakogl::mali::backend::mali_depth_resolve(id, v.as_mut_ptr(), 8, 8, 8) };
    assert_eq!(rc, 0, "the Mali holds the depth of 0x{id:x}");
    v
}

/// The Mali's 8x8 stencil plane of object `id` (`mali_stencil_resolve`).
fn mali_stencil(id: u32) -> Vec<u8> {
    let mut v = vec![0xa5u8; 64];
    // SAFETY: 8 rows of 8 bytes.
    let rc = unsafe { yakogl::mali::backend::mali_stencil_resolve(id, v.as_mut_ptr(), 8, 8, 8) };
    assert_eq!(rc, 0, "the Mali holds the stencil of 0x{id:x}");
    v
}

/// One step of a 24-bit depth.
const D24_STEP: f32 = 1.0 / 16_777_215.0;

fn assert_depth(got: &[f32], want: impl Fn(usize, usize) -> f32, what: &str) {
    for y in 0..8 {
        for x in 0..8 {
            let (g, w) = (got[y * 8 + x], want(x, y));
            assert!((g - w).abs() <= 2.0 * D24_STEP, "{what}: depth ({x},{y}) {g} want {w}");
        }
    }
}

fn assert_stencil(got: &[u8], want: impl Fn(usize, usize) -> u8, what: &str) {
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(got[y * 8 + x], want(x, y), "{what}: stencil ({x},{y})");
        }
    }
}

/// Clear depth and stencil of the bound framebuffer, carried out at once.
fn clear_ds(depth: f32, stencil: u8) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearDepthf(depth);
        glClearStencil(GLint::from(stencil));
        glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

fn clear_colour(c: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(c[0], c[1], c[2], c[3]);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// The 4x source: cleared (depth 1, stencil 0), then the ramp drawn with
/// depth writes (GL_ALWAYS) and, with `stencil`, a HALF draw that replaces
/// the stencil by [`REF`] where sample 0 is covered (x + y < 8).
fn source(stencil: bool) -> Fbo {
    let fbo = ds_framebuffer();
    clear_black();
    program();
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_ALWAYS);
    }
    let s = draw(&RAMP, RED);
    assert_eq!((s.samples, s.mali), (4, TAKEN), "{s:?}");
    if stencil {
        // SAFETY: plain GL calls.
        unsafe {
            glDepthMask(0);
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, GLint::from(REF), 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        }
        {
            let mut m = MODEL.lock().unwrap();
            m.stencil_write = Some(REF);
            m.keep_depth = true;
        }
        let s = draw(&HALF, RED);
        assert_eq!((s.samples, s.mali), (4, TAKEN), "{s:?}");
    }
    // SAFETY: plain GL calls.
    unsafe {
        glDepthMask(1);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    *MODEL.lock().unwrap() = Model::default();
    fbo
}

/// A 1x destination of the same formats, cleared to the DST_* values.
fn destination() -> Fbo {
    let dst = {
        let mut fb = 0;
        // SAFETY: room for one name; plain GL call.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
        }
        let mut fbo = Fbo { fb, rbs: Vec::new() };
        for (format, point) in [(GL_RGBA8, GL_COLOR_ATTACHMENT0), (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT)] {
            let (e, rb) = storage(0, format);
            assert_eq!(e, GL_NO_ERROR);
            fbo.rbs.push(rb);
            // SAFETY: a renderbuffer this test made.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb) };
        }
        let buf = [GL_COLOR_ATTACHMENT0];
        // SAFETY: plain GL calls.
        unsafe {
            glDrawBuffers(1, buf.as_ptr());
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        }
        fbo
    };
    clear_colour(DST_COLOUR);
    clear_ds(DST_DEPTH, DST_STENCIL);
    dst
}

/// Blit 8x8 NEAREST of `mask` from `read` to `dst`; the GL error.
fn ds_blit(read: &Fbo, dst: &Fbo, mask: GLbitfield) -> GLenum {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, mask, GL_NEAREST);
    }
    err()
}

fn assert_colour_untouched(dst: &Fbo, what: &str) {
    let c = bytes(DST_COLOUR);
    for (i, p) in read_pixels(dst.fb).iter().enumerate() {
        assert_eq!(*p, c, "{what}: colour ({},{})", i % 8, i / 8);
    }
}

/// Bind `dst` for drawing with the state of a test of the resolved planes.
fn bind(dst: &Fbo) {
    // SAFETY: a framebuffer this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, dst.fb) };
}

#[test]
fn depth_only_resolve_copies_sample_0_and_leaves_stencil_and_colour() {
    let _g = context();
    let src = source(true);
    let dst = destination();
    assert_eq!(ds_blit(&src, &dst, GL_DEPTH_BUFFER_BIT), GL_NO_ERROR);
    let did = rb_ds_id(dst.rbs[1]);
    assert_depth(&mali_depth(did), |x, _| ramp0(x), "resolved depth");
    assert_stencil(&mali_stencil(did), |_, _| DST_STENCIL, "untouched by a depth-only blit");
    assert_colour_untouched(&dst, "depth-only blit");
}

#[test]
fn stencil_only_resolve_copies_sample_0_and_leaves_depth_and_colour() {
    let _g = context();
    let src = source(true);
    let dst = destination();
    assert_eq!(ds_blit(&src, &dst, GL_STENCIL_BUFFER_BIT), GL_NO_ERROR);
    let did = rb_ds_id(dst.rbs[1]);
    assert_stencil(&mali_stencil(did), |x, y| if x + y < 8 { REF } else { 0 }, "resolved stencil");
    assert_depth(&mali_depth(did), |_, _| DST_DEPTH, "untouched by a stencil-only blit");
    assert_colour_untouched(&dst, "stencil-only blit");
}

#[test]
fn depth_and_stencil_resolve_together() {
    let _g = context();
    let src = source(true);
    let dst = destination();
    assert_eq!(ds_blit(&src, &dst, GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT), GL_NO_ERROR);
    let did = rb_ds_id(dst.rbs[1]);
    assert_depth(&mali_depth(did), |x, _| ramp0(x), "resolved depth");
    assert_stencil(&mali_stencil(did), |x, y| if x + y < 8 { REF } else { 0 }, "resolved stencil");
    assert_colour_untouched(&dst, "depth + stencil blit");
    /* the source keeps its planes */
    let sid = rb_ds_id(src.rbs[1]);
    assert_depth(&mali_depth(sid), |x, _| ramp0(x), "source depth");
}

/// The resolved depth decides which pixels a later GL_LESS draw at depth 0.5
/// passes in the 1x destination: the columns whose ramp depth is above 0.5.
#[test]
fn resolved_depth_decides_the_depth_test() {
    let _g = context();
    let src = source(false);
    let dst = destination();
    assert_eq!(ds_blit(&src, &dst, GL_DEPTH_BUFFER_BIT), GL_NO_ERROR);
    bind(&dst);
    program();
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
    }
    MODEL.lock().unwrap().depth_less = true;
    let s = draw(&FULL, COLOUR);
    assert_eq!((s.samples, s.mali), (1, TAKEN), "{s:?}");
    let want = bytes(COLOUR);
    let old = bytes(DST_COLOUR);
    for (i, p) in read_pixels(dst.fb).iter().enumerate() {
        let (x, y) = (i % 8, i / 8);
        let pass = ramp0(x) > 0.5;
        assert_eq!(*p, if pass { want } else { old }, "pixel ({x},{y}) passes {pass}");
    }
}

/// The resolved stencil decides which pixels a later GL_EQUAL draw passes.
#[test]
fn resolved_stencil_decides_the_stencil_test() {
    let _g = context();
    let src = source(true);
    let dst = destination();
    assert_eq!(ds_blit(&src, &dst, GL_STENCIL_BUFFER_BIT), GL_NO_ERROR);
    bind(&dst);
    program();
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_EQUAL, GLint::from(REF), 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
    }
    MODEL.lock().unwrap().stencil_eq = Some(REF);
    let s = draw(&FULL, COLOUR);
    assert_eq!((s.samples, s.mali), (1, TAKEN), "{s:?}");
    let want = bytes(COLOUR);
    let old = bytes(DST_COLOUR);
    for (i, p) in read_pixels(dst.fb).iter().enumerate() {
        let (x, y) = (i % 8, i / 8);
        assert_eq!(*p, if x + y < 8 { want } else { old }, "pixel ({x},{y})");
    }
}
