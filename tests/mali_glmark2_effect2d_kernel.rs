// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The convolution pattern of glmark2's effect2d scene on the Mali back end,
//! through the GL API on the host: a fragment shader samples a texture at the
//! centre texel and at neighbour offsets of one texel (1/width, 1/height),
//! weights the samples with constants and draws a full-screen quad. Here the
//! texture is NPOT (13x7 RGBA8), GL_NEAREST and GL_CLAMP_TO_EDGE, and the
//! kernel has three taps (the centre and one neighbour along each axis),
//! averaged. glmark2's own effect2d shader is not used (the lowering trains
//! cover it); the shader is the same shape with fewer taps, one the Mali
//! online compiler accepts.
//!
//! The real Mali back end runs over a mock OSAL; no GPU runs. The mock draw
//! hook plays the GPU's part: for every pixel of the draw's target it samples
//! the texture the draw was handed (base address, row pitch, size) *as the
//! draw's texture descriptor says* (nearest or bilinear, clamp or repeat),
//! averages the three taps and writes the result at the draw's target address
//! and pitch. So the test checks what the back end controls: the storage the
//! draw samples (an upload of 13x7 texels at 4-byte rows), the descriptor
//! (size, pitch, wrap, filter, no mips), the target, and that the draw is
//! accepted with GL_NO_ERROR. The shader's arithmetic is not checked by the
//! mock; the read-back is compared, texel for texel and exactly, with an
//! independent integer reference of GL_NEAREST with GL_CLAMP_TO_EDGE.
//!
//! Two target sizes: 13x7 (one pixel per texel, so every edge texel's tap
//! leaves the texture and must clamp) and 32x20 (pixel centres are not texel
//! centres, so a GL_LINEAR descriptor would give other values than
//! GL_NEAREST). Two kernels, so that all four edges clamp: left and up
//! neighbours, right and down neighbours.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_effect2d_kernel
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, YakoglBackend};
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
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OsalMaliKick, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/* ---- the Mali over a mock OSAL ------------------------------------------ */

const GPU: OsalMaliGpu = OsalMaliGpu::T6;
const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

static FENCES: AtomicI64 = AtomicI64::new(0);

/// Buffers made so far: (GPU VA, CPU address, bytes). Each VA is its number
/// times 16 MiB, far from any CPU address.
static BUFFERS: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr().cast::<c_void>();
    let mut b = BUFFERS.lock().unwrap();
    let gpu = 0x40_0000_0000 + (b.len() as u64 + 1) * (16 << 20);
    b.push((gpu, cpu as usize, size));
    *out = OsalGpuMem { cpu, gpu, phys: 0, size, impl_: cpu };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem::ZERO;
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

/// The CPU address of `n` bytes at GPU VA `gpu`, inside one buffer.
fn cpu_of(gpu: u64, n: usize) -> Option<usize> {
    let b = BUFFERS.lock().unwrap();
    let &(g, cpu, size) = b.iter().find(|&&(g, _, s)| (g..g + s as u64).contains(&gpu))?;
    let off = (gpu - g) as usize;
    (off + n <= size).then_some(cpu + off)
}

unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    if len == core::mem::size_of::<OsalMaliKick>() {
        let _ = *kick.cast::<OsalMaliKick>();
    }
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
        OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => *out.cast::<OsalMaliHeap>() = HEAP,
        _ => return -ENOTSUP,
    }
    0
}

/// The OSAL's log hook: the library only calls it as `log("%s", line)`.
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
    // SAFETY: see `m_log`: the same calling convention for these arguments.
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

/// What the back end was given for one draw.
#[derive(Clone, Copy, Debug)]
struct Seen {
    index_count: u32,
    target_gpu: u64,
    target_w: u32,
    target_h: u32,
    target_pitch: u32,
    num_textures: u8,
    tex_incomplete: u8,
    tex_base_gpu: u64,
    tex_w: u32,
    tex_h: u32,
    tex_stride: u32,
    tex_mips: u8,
    tex_mip_filter: u8,
    tex_linear: u8,
    tex_min_linear: u8,
    tex_wrap: (u8, u8),
    tex_bgra: u8,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
/// The kernel of the draw the mock GPU plays next: three tap offsets in
/// texels; `None` plays nothing.
static TAPS: Mutex<Option<[(i32, i32); 3]>> = Mutex::new(None);

/// The texture: NPOT in both axes.
const W: usize = 13;
const H: usize = 7;

/// The centre, the left neighbour and the neighbour one row up: column 0 and
/// row H-1 clamp.
const LEFT_UP: [(i32, i32); 3] = [(0, 0), (-1, 0), (0, 1)];
/// The centre, the right neighbour and the neighbour one row down: column
/// W-1 and row 0 clamp.
const RIGHT_DOWN: [(i32, i32); 3] = [(0, 0), (1, 0), (0, -1)];

/// One texture coordinate to a texel index, as the wrap mode says.
fn wrap(i: i32, n: i32, mode: u8) -> usize {
    match mode {
        backend::GLES_WRAP_CLAMP_TO_EDGE => i.clamp(0, n - 1) as usize,
        backend::GLES_WRAP_REPEAT => i.rem_euclid(n) as usize,
        m => panic!("wrap mode {m} is not one this test sets"),
    }
}

/// The mock GPU's sampler: `src` (W x H texels) at (u, v), with the filter
/// and the wrap modes of the draw's descriptor.
fn sample(src: &[[u8; 4]], u: f32, v: f32, linear: bool, ws: u8, wt: u8) -> [f32; 4] {
    let (fx, fy) = (u * W as f32, v * H as f32);
    let at = |x: i32, y: i32| src[wrap(y, H as i32, wt) * W + wrap(x, W as i32, ws)];
    if !linear {
        return at(fx.floor() as i32, fy.floor() as i32).map(f32::from);
    }
    let (x0, y0) = ((fx - 0.5).floor(), (fy - 0.5).floor());
    let (ax, ay) = (fx - 0.5 - x0, fy - 0.5 - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let mut out = [0f32; 4];
    for (dx, dy, k) in
        [(0, 0, (1.0 - ax) * (1.0 - ay)), (1, 0, ax * (1.0 - ay)), (0, 1, (1.0 - ax) * ay), (1, 1, ax * ay)]
    {
        let t = at(x0 + dx, y0 + dy);
        for c in 0..4 {
            out[c] += k * f32::from(t[c]);
        }
    }
    out
}

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let dr = &*d;
    let mali = yakogl::mali::backend::mali_draw(d);
    let t = &dr.textures[0];
    let pitch = if dr.target_pitch != 0 { dr.target_pitch } else { dr.target_w };
    let seen = Seen {
        index_count: dr.index_count,
        target_gpu: dr.target_gpu,
        target_w: dr.target_w,
        target_h: dr.target_h,
        target_pitch: pitch,
        num_textures: dr.num_textures,
        tex_incomplete: t.incomplete,
        tex_base_gpu: t.base_gpu,
        tex_w: t.width,
        tex_h: t.height,
        tex_stride: t.stride_texels,
        tex_mips: t.mip_levels,
        tex_mip_filter: t.mip_filter,
        tex_linear: t.linear_filter,
        tex_min_linear: t.min_linear,
        tex_wrap: (t.wrap_s, t.wrap_t),
        tex_bgra: t.bgra,
        mali,
    };
    SEEN.lock().unwrap().push(seen);
    let taps = *TAPS.lock().unwrap();
    let Some(taps) = taps else { return mali };
    if mali == 0 && dr.index_count == 6 && dr.target_gpu != 0 && (t.width, t.height) == (W as u32, H as u32) {
        /* the GPU's part: the kernel over the sampled texture, sampled as
        the descriptor says */
        let (tw, th, stride) = (dr.target_w as usize, dr.target_h as usize, t.stride_texels as usize);
        let sp = cpu_of(t.base_gpu, 4 * (stride * (H - 1) + W)).expect("the source texture's buffer");
        let dp = cpu_of(dr.target_gpu, 4 * (pitch as usize * (th - 1) + tw)).expect("the target's buffer");
        let mut src = vec![[0u8; 4]; W * H];
        for y in 0..H {
            for x in 0..W {
                src[y * W + x] = *((sp + 4 * (y * stride + x)) as *const [u8; 4]);
            }
        }
        /* a magnified draw uses the mag filter, a 1:1 draw may use either */
        let linear = t.linear_filter != 0 || (tw == W && th == H && t.min_linear != 0);
        for y in 0..th {
            for x in 0..tw {
                let (u, v) = ((x as f32 + 0.5) / tw as f32, (y as f32 + 0.5) / th as f32);
                let mut acc = [0f32; 4];
                for (ox, oy) in taps {
                    let s =
                        sample(&src, u + ox as f32 / W as f32, v + oy as f32 / H as f32, linear, t.wrap_s, t.wrap_t);
                    for c in 0..4 {
                        acc[c] += s[c];
                    }
                }
                *((dp + 4 * (y * pitch as usize + x)) as *mut [u8; 4]) = acc.map(|a| (a / 3.0).round() as u8);
            }
        }
    }
    mali
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

const N: GLsizei = 32;

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
        // SAFETY: the Mali table copied bit for bit with only `draw`
        // replaced; the OSAL and the copy are leaked; the lock serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            let mut b: YakoglBackend = core::ptr::read(&yakogl::mali::backend::yakogl_backend_mali);
            b.draw = Some(b_draw);
            backend::g_backend = Box::leak(Box::new(b));
            assert_eq!(yakogl::mali::backend::mali_init(), 0);
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(N as u32, N as u32).is_null());
            glViewport(0, 0, N, N);
        }
    });
    SEEN.lock().unwrap().clear();
    *TAPS.lock().unwrap() = None;
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn ok(what: &str) {
    // SAFETY: plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: glGetError 0x{e:x}");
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
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n as usize]));
        s
    }
}

fn program(vs: &str, fs: &str) -> GLuint {
    let v = shader(GL_VERTEX_SHADER, vs);
    let f = shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link");
        p
    }
}

const VS: &str = "attribute vec4 p;\nvarying vec2 uv;\nvoid main() { gl_Position = p; uv = p.xy * 0.5 + 0.5; }\n";

/// Three taps, averaged: the centre texel (the varying itself) and two
/// neighbours at constant offsets of one texel (1/W, 1/H) from the varying.
/// glmark2's effect2d has the same shape with nine taps and a kernel of
/// constants. The offsets are in the text, as effect2d's are.
fn fs_kernel(taps: [(i32, i32); 3]) -> String {
    let at = |(ox, oy): (i32, i32)| {
        if (ox, oy) == (0, 0) {
            "texture2D(tex, uv)".to_string()
        } else {
            format!("texture2D(tex, uv + vec2({:.7}, {:.7}))", ox as f32 / W as f32, oy as f32 / H as f32)
        }
    };
    format!(
        "precision mediump float;\nuniform sampler2D tex;\nvarying vec2 uv;\nvoid main() {{\n  vec4 c = {} * 0.3333333 + {} * 0.3333333 + {} * 0.3333333;\n  gl_FragColor = c;\n}}\n",
        at(taps[1]),
        at(taps[0]),
        at(taps[2])
    )
}

/// A full-viewport quad as two triangles.
fn quad(what: &str) -> Seen {
    let p: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    static IDX: [u16; 6] = [0, 2, 1, 2, 1, 3];
    SEEN.lock().unwrap().clear();
    let before = backend::draws_refused();
    // SAFETY: `p` and `IDX` outlive the draw, which `glFinish` completes.
    let e = unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, p.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
        glFinish();
        glGetError()
    };
    assert_eq!(e, GL_NO_ERROR, "{what}: glGetError 0x{e:x}, draws {:?}", SEEN.lock().unwrap());
    assert_eq!(backend::draws_refused(), before, "{what}: a draw was refused");
    let s = SEEN.lock().unwrap().iter().rev().find(|s| s.index_count == 6).copied();
    let s = s.unwrap_or_else(|| panic!("{what}: the draw did not reach the back end"));
    assert_eq!(s.mali, 0, "{what}: mali_draw refused");
    s
}

/// The texture's texels: every channel differs between any two neighbours
/// along both axes and between the two ends of each row and column, so a
/// wrong neighbour, a wrong row pitch or a repeat instead of a clamp shows.
fn pattern() -> Vec<[u8; 4]> {
    (0..W * H)
        .map(|i| {
            let (x, y) = (i % W, i / W);
            [(3 + x * 19) as u8, (5 + y * 37) as u8, (11 + x * 7 + y * 23) as u8, (250 - x * 9 - y * 13) as u8]
        })
        .collect()
}

/// The reference, in integers: GL_NEAREST with GL_CLAMP_TO_EDGE (or, for the
/// control, GL_REPEAT) for a `tw` x `th` target, three taps averaged and
/// rounded to 8 bits.
fn reference(src: &[[u8; 4]], taps: [(i32, i32); 3], tw: usize, th: usize, mode: u8) -> Vec<[u8; 4]> {
    let mut out = vec![[0u8; 4]; tw * th];
    for y in 0..th {
        for x in 0..tw {
            /* the texel under the pixel centre: floor((x + 0.5) * W / tw) */
            let (cx, cy) = (((2 * x + 1) * W / (2 * tw)) as i32, ((2 * y + 1) * H / (2 * th)) as i32);
            let mut sum = [0u32; 4];
            for (ox, oy) in taps {
                let t = src[wrap(cy + oy, H as i32, mode) * W + wrap(cx + ox, W as i32, mode)];
                for c in 0..4 {
                    sum[c] += u32::from(t[c]);
                }
            }
            out[y * tw + x] = sum.map(|s| ((2 * s + 3) / 6) as u8);
        }
    }
    out
}

/// The 13x7 RGBA texture: GL_NEAREST, GL_CLAMP_TO_EDGE, one level.
fn source(data: &[[u8; 4]]) -> GLuint {
    assert_eq!(data.len(), W * H);
    let mut tex = 0;
    // SAFETY: room for one name; `data` holds W*H RGBA texels (4-byte rows,
    // so GL_UNPACK_ALIGNMENT does not matter).
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            W as GLsizei,
            H as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            data.as_ptr().cast(),
        );
    }
    ok("source texture");
    tex
}

/// An empty `tw` x `th` RGBA texture and an FBO with it as the only
/// attachment.
fn target(tw: usize, th: usize) -> (GLuint, GLuint) {
    let (mut tex, mut fbo) = (0, 0);
    // SAFETY: room for one name each; no data.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            tw as GLsizei,
            th as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        let st = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        assert_eq!(st, GL_FRAMEBUFFER_COMPLETE, "colour-only FBO: status 0x{st:x}");
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    ok("target");
    (tex, fbo)
}

fn read_back(fbo: GLuint, tw: usize, th: usize) -> Vec<[u8; 4]> {
    let mut px = vec![[0u8; 4]; tw * th];
    // SAFETY: room for tw*th RGBA texels.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glReadPixels(0, 0, tw as GLsizei, th as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    ok("read back");
    px
}

/// The kernel draw: the 13x7 texture sampled by a full-screen quad into a
/// `tw` x `th` FBO texture. Checks the descriptor the Mali draw recorded and
/// returns it with the read-back.
fn kernel_draw(taps: [(i32, i32); 3], tw: usize, th: usize, what: &str) -> (Seen, Vec<[u8; 4]>) {
    let tex = source(&pattern());
    let (_dst, fbo) = target(tw, th);
    let p = program(VS, &fs_kernel(taps));
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glViewport(0, 0, tw as GLsizei, th as GLsizei);
        glUseProgram(p);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
        glUniform1i(glGetUniformLocation(p, c"tex".as_ptr()), 0);
    }
    ok(&format!("{what}: setup"));
    *TAPS.lock().unwrap() = Some(taps);
    let d = quad(what);
    *TAPS.lock().unwrap() = None;
    assert_ne!(d.target_gpu, 0, "{what}: draws to the FBO's texture");
    assert_eq!((d.target_w, d.target_h), (tw as u32, th as u32), "{what}: target size");
    assert!(d.target_pitch >= tw as u32, "{what}: target pitch {}", d.target_pitch);
    assert_ne!(d.tex_base_gpu, d.target_gpu, "{what}: samples the source, not its own target");
    assert_eq!(d.num_textures, 1, "{what}: one texture");
    assert_eq!(d.tex_incomplete, 0, "{what}: an NPOT texture with GL_NEAREST and clamp is complete");
    assert_eq!((d.tex_w, d.tex_h), (W as u32, H as u32), "{what}: texture size");
    assert!(d.tex_stride >= W as u32, "{what}: texture row pitch {}", d.tex_stride);
    assert_eq!(d.tex_mips, 1, "{what}: one level");
    assert_eq!(d.tex_mip_filter, 0, "{what}: GL_NEAREST has no mip filter");
    assert_eq!((d.tex_linear, d.tex_min_linear), (0, 0), "{what}: GL_NEAREST for mag and min");
    assert_eq!(d.tex_wrap, (backend::GLES_WRAP_CLAMP_TO_EDGE, backend::GLES_WRAP_CLAMP_TO_EDGE), "{what}: wrap");
    assert_eq!(d.tex_bgra, 0, "{what}: RGBA byte order");
    let got = read_back(fbo, tw, th);
    // SAFETY: plain GL calls; the names are this test's.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(p);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
        glDeleteTextures(1, &_dst);
    }
    ok(&format!("{what}: teardown"));
    (d, got)
}

/// Every output texel, exactly.
fn check_equal(got: &[[u8; 4]], want: &[[u8; 4]], tw: usize, what: &str) {
    assert_eq!(got.len(), want.len());
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert_eq!(g, w, "{what}: output texel ({}, {})", i % tw, i / tw);
    }
}

/// The reference tells a clamp from a repeat at the edges the kernel leaves
/// the texture by, and only there (so the draw tests below do test clamping).
#[test]
fn reference_tells_clamp_from_repeat_at_the_edges() {
    let src = pattern();
    for (taps, col, row) in [(LEFT_UP, 0, H - 1), (RIGHT_DOWN, W - 1, 0)] {
        let clamp = reference(&src, taps, W, H, backend::GLES_WRAP_CLAMP_TO_EDGE);
        let repeat = reference(&src, taps, W, H, backend::GLES_WRAP_REPEAT);
        for y in 0..H {
            for x in 0..W {
                let edge = x == col || y == row;
                assert_eq!(clamp[y * W + x] != repeat[y * W + x], edge, "({x}, {y})");
            }
        }
    }
}

/// One pixel per texel, the left and upper neighbours: column 0 and the top
/// row clamp.
#[test]
fn kernel_left_up_one_to_one() {
    let _g = context();
    let (_d, got) = kernel_draw(LEFT_UP, W, H, "left/up 13x7");
    let src = pattern();
    check_equal(&got, &reference(&src, LEFT_UP, W, H, backend::GLES_WRAP_CLAMP_TO_EDGE), W, "left/up 13x7");
    /* the corner whose two neighbours are both outside is the texel itself */
    assert_eq!(got[(H - 1) * W], src[(H - 1) * W], "the top left corner clamps on both axes");
}

/// One pixel per texel, the right and lower neighbours: column 12 and row 0
/// clamp.
#[test]
fn kernel_right_down_one_to_one() {
    let _g = context();
    let (_d, got) = kernel_draw(RIGHT_DOWN, W, H, "right/down 13x7");
    let src = pattern();
    check_equal(&got, &reference(&src, RIGHT_DOWN, W, H, backend::GLES_WRAP_CLAMP_TO_EDGE), W, "right/down 13x7");
    assert_eq!(got[W - 1], src[W - 1], "the bottom right corner clamps on both axes");
}

/// A 32x20 target: the quad magnifies the texture by factors that are not
/// whole, so pixel centres are off the texel centres and GL_NEAREST must pick
/// one texel for each tap (a GL_LINEAR descriptor would blend).
#[test]
fn kernel_magnified_nearest() {
    let _g = context();
    const TW: usize = 32;
    const TH: usize = 20;
    let src = pattern();
    for (taps, what) in [(LEFT_UP, "left/up 32x20"), (RIGHT_DOWN, "right/down 32x20")] {
        let (d, got) = kernel_draw(taps, TW, TH, what);
        assert_eq!((d.target_w, d.target_h), (TW as u32, TH as u32));
        check_equal(&got, &reference(&src, taps, TW, TH, backend::GLES_WRAP_CLAMP_TO_EDGE), TW, what);
    }
}

/// The mock's sampler does tell the filters apart at 32x20: bilinear
/// sampling of the same texels gives other values than the reference (so
/// `kernel_magnified_nearest` depends on the descriptor's filter).
#[test]
fn mock_sampler_tells_linear_from_nearest() {
    let src = pattern();
    let c = backend::GLES_WRAP_CLAMP_TO_EDGE;
    let (u, v) = (0.5 / 32.0, 0.5 / 20.0);
    assert_eq!(sample(&src, u, v, false, c, c), src[0].map(f32::from));
    let (u, v) = (10.5 / 32.0, 7.5 / 20.0);
    let near = sample(&src, u, v, false, c, c);
    assert_eq!(near, src[2 * W + 4].map(f32::from), "nearest: texel (4, 2)");
    let lin = sample(&src, u, v, true, c, c);
    /* red, green and blue move by whole steps between neighbours */
    assert!((0..3).all(|k| (lin[k] - near[k]).abs() > 1.0), "bilinear {lin:?} against nearest {near:?}");
}
