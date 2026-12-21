// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): a draw with a bound texture that did not change costs
//! what a draw with no texture costs (issue #30666).
//!
//! On the Armadillo-X2, gl_test case 261 timed the GL core's texture step at
//! 5.3 us a draw with no texture and 111.8 us with one unchanged 2x2 RGBA8
//! texture bound (tools/cts/log/2026-12-20-x2-gltest-4da2cc23-ferate/). Two
//! causes, both per draw and both whatever changed:
//!
//! 1. The GL core walked every binding of both stages for the 128-bit plane
//!    key (draw.rs `wide128_planes_of`) whenever the program samples a
//!    texture, and built the key by a fold that copied the ~170-byte key
//!    twice a unit, 64 times a draw. Now a draw that binds no texture sampled
//!    as two planes answers "no key" at once.
//! 2. The back end built a new 256-byte descriptor in the frame arena and
//!    wrote every slot's sampler words, descriptor address and INVALIDATE at
//!    every draw. Now an unchanged descriptor keeps its copy (dedup.rs
//!    `descriptor`) and the texture state is a state group written only when
//!    its words change, as Mesa's etnaviv writes it only when dirty. The
//!    texture cache is still flushed before every draw (backend.rs
//!    `emit_flushes`), which is what a texture whose texels changed needs.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every allocation in host memory and every
//! submitted stream, with the words of each texture descriptor the stream
//! points a slot at and the first texels that descriptor's level 0 holds, as
//! they were at the submit. Every case below draws its sequence twice, with
//! the state skip on and off (`dedup::set_enabled`), and checks that each
//! draw sees the same sampler registers and the same descriptor words either
//! way; then what the case is about:
//!
//! * unchanged: after the first draw of a stream, no texture register is
//!   written, no descriptor is placed, the stream words a draw are the
//!   untextured draw's, and no plane key is walked (an RGBA32F texture, the
//!   control, walks one a draw);
//! * glTexSubImage2D between two draws: the second samples the new texels,
//!   behind a texture-cache flush;
//! * render to the texture, then sample it: the sampling draw is behind a
//!   texture-cache flush that follows the render;
//! * a sampler parameter change, a unit change, and a program with other
//!   samplers: the next draw writes the new state.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_texture_step
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::{glDrawElements, wide128_key_walks};
use yakogl::gl::framebuffer::{glBindFramebuffer, glCheckFramebufferStatus, glFramebufferTexture2D, glGenFramebuffers};
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glGetUniformLocation, glLinkProgram,
    glUniform1i, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glGetError, glPixelStorei, glViewport};
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::dedup;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

struct Alloc {
    mem: Box<[u64]>,
}

/// One submitted stream, and what its descriptors held at the submit.
struct Kick {
    words: Vec<u32>,
    /// By descriptor address: the descriptor's words, and the first four
    /// words its level 0 holds.
    descs: BTreeMap<u32, (Vec<u32>, Vec<u32>)>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Kick>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end, the state cache and
/// `g_backend` are process-global.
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
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        /* leaked, not freed: a static of the library that still names the
         * block must find memory (tests/gc_npot_repeat.rs) */
        match p.allocs.remove(&m.gpu) {
            Some(a) => core::mem::forget(a.mem),
            None if !m.impl_.is_null() => {
                p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu))
            }
            None => {}
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Is `reg` one of the slots' NTE_DESCRIPTOR_ADDR?
fn is_descriptor_addr(reg: u32) -> bool {
    (0..32).any(|i| reg == nte_descriptor_addr(i))
}

/// `n` words of the stand-in's memory at `gpu` (empty if no allocation
/// holds them all).
fn read_words(allocs: &BTreeMap<u64, Alloc>, gpu: u64, n: usize) -> Vec<u32> {
    let Some((base, a)) = allocs.range(..=gpu).next_back() else { return Vec::new() };
    let off = (gpu - base) as usize;
    if off + 4 * n > a.mem.len() * 8 {
        return Vec::new();
    }
    // SAFETY: inside the allocation (checked just above).
    unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off) as *const u32, n) }.to_vec()
}

/// The stream is kept with its descriptors and their first texels, and its
/// fence raised; every kick completes at once.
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
        let words = read_words(&p.allocs, k.stream_gpu, k.stream_bytes as usize / 4);
        if words.is_empty() {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        }
        let mut descs = BTreeMap::new();
        walk(
            &words,
            |r, v| {
                if is_descriptor_addr(r) {
                    descs.entry(v).or_insert_with(|| {
                        let d = read_words(&p.allocs, u64::from(v), GC_TEXDESC_BYTES / 4);
                        let lod0 = d.get(texdesc_lod_addr(0) as usize / 4).copied().unwrap_or(0);
                        let texels = read_words(&p.allocs, u64::from(lod0), 4);
                        (d, texels)
                    });
                }
            },
            || {},
        );
        p.kicks.push(Kick { words, descs });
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

/// Run `case` on the real Vivante back end over the stand-in OSAL and a
/// fresh 64x64 context, with the state skip `on` or off. The stand-in
/// starts empty and hands out the same addresses as at the last start, so
/// two runs of one GL sequence get the same streams once the GL core's
/// staging exists: the draw path keeps its index and attribute staging in
/// a file static for the life of the process (draw.rs `DrawState`), so the
/// first run in a process allocates blocks a later run reuses
/// ([`same_either_way`] runs a warm-up first). The caller holds SERIAL.
fn with_backend<R>(on: bool, case: impl FnOnce() -> R) -> R {
    with_platform(|p| *p = Platform::default());
    // SAFETY: the caller's SERIAL guard serialises the tests.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    dedup::set_enabled(on);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    dedup::set_enabled(true);
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    match r {
        Ok(r) => {
            assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
            r
        }
        Err(e) => std::panic::resume_unwind(e),
    }
}

/* ---- GL plumbing ------------------------------------------------------------------- */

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
        assert_eq!(ok, 1, "the shader compiles");
        s
    }
}

const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
/// gl_test case 261's `fer_fs_tex_src`: one look-up at a constant coordinate.
const FS_TEX: &str = "#version 300 es\nprecision highp float;\nuniform sampler2D s;\nout vec4 o;\n\
                      void main() { o = texture(s, vec2(0.5)); }\n";
const FS_FLAT: &str =
    "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(0.0, 1.0, 0.0, 1.0); }\n";
const FS_TWO: &str = "#version 300 es\nprecision highp float;\nuniform sampler2D s;\nuniform sampler2D u;\n\
                      out vec4 o;\nvoid main() { o = texture(s, vec2(0.5)) + texture(u, vec2(0.25)); }\n";

/// A linked program of [`VS`] and `fs`, in use, its samplers on units
/// `units` in declaration order (`s`, then `u`).
fn program(fs: &str, units: &[GLint]) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        for (name, &unit) in [c"s", c"u"].iter().zip(units) {
            glUniform1i(glGetUniformLocation(p, name.as_ptr()), unit);
        }
        no_error("the program");
        p
    }
}

/// A 2x2 RGBA8 texture of `texel` everywhere on the active unit, NEAREST
/// (case 261's).
fn texture(texel: u32) -> GLuint {
    let texels = [texel; 4];
    let mut t: GLuint = 0;
    // SAFETY: plain GL calls; `texels` is alive across them.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    no_error("the texture");
    t
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
static INDICES: [u16; 6] = [0, 1, 2, 2, 1, 3];

/// The quad as attribute 0, from client memory, into the context's own
/// 64x64 surface.
fn quad() {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
    }
}

/// One glDrawElements of the quad (case 261 draws with glDrawElements).
fn draw() {
    // SAFETY: a plain GL call; INDICES is a static.
    unsafe { glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, INDICES.as_ptr() as *const c_void) };
    no_error("the draw");
}

fn finish() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
}

fn take_kicks() -> Vec<Kick> {
    with_platform(|p| core::mem::take(&mut p.kicks))
}

/* ---- reading the streams ------------------------------------------------------------ */

/// Walk a stream's commands: `f(reg, value)` for every register a
/// LOAD_STATE writes, `draw()` at every DRAW_INSTANCED.
fn walk(words: &[u32], mut f: impl FnMut(u32, u32), mut draw: impl FnMut()) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if let Some(&v) = words.get(i + 1 + k) {
                        f(base + 4 * k as u32, v);
                    }
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                draw();
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
}

/// The texture state registers: VS_SAMPLER_BASE, every slot's sampler
/// words and descriptor address, and the INVALIDATE.
fn is_texture_reg(r: u32) -> bool {
    r == GC_VS_SAMPLER_BASE
        || r == GC_NTE_DESCRIPTOR_INVALIDATE
        || (0..32).any(|i| {
            [
                nte_descriptor_addr(i),
                nte_descriptor_tx_ctrl(i),
                nte_descriptor_samp_ctrl0(i),
                nte_descriptor_samp_ctrl1(i),
                nte_descriptor_samp_lod_minmax(i),
                nte_descriptor_samp_lod_bias(i),
                nte_descriptor_samp_anisotropy(i),
            ]
            .contains(&r)
        })
}

/// What one draw of a stream saw and what was written for it.
#[derive(Clone, Debug)]
struct Drawn {
    /// The texture registers as the stream had loaded them at the draw,
    /// a descriptor address replaced by the descriptor's words and its
    /// first texels.
    state: BTreeMap<u32, Vec<u32>>,
    /// Texture registers written since the draw before (or the stream's
    /// start).
    texture_writes: usize,
    /// FLUSH_CACHE writes with the texture bit since the draw before.
    texture_flushes: usize,
    /// Stream words since the draw before.
    words: usize,
}

/// Every draw of every kick, in order.
fn drawn(kicks: &[Kick]) -> Vec<Drawn> {
    let mut out = Vec::new();
    for k in kicks {
        let mut regs = BTreeMap::<u32, u32>::new();
        let (mut writes, mut flushes, mut last) = (0usize, 0usize, 0usize);
        let mut i = 0usize;
        while i < k.words.len() {
            let w = k.words[i];
            let len = match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => 1 + ((w >> 16) & 0x3ff) as usize,
                GC_OP_DRAW_INSTANCED => 4,
                GC_OP_STALL => 2,
                _ => 1,
            };
            let end = (i + len).min(k.words.len());
            let mut is_draw = false;
            walk(
                &k.words[i..end],
                |r, v| {
                    if is_texture_reg(r) {
                        regs.insert(r, v);
                        writes += 1;
                    }
                    if r == GC_GL_FLUSH_CACHE && v & GC_FLUSH_TEXTURE != 0 {
                        flushes += 1;
                    }
                },
                || is_draw = true,
            );
            if is_draw {
                let state = regs
                    .iter()
                    .map(|(&r, &v)| {
                        let words = match k.descs.get(&v) {
                            Some((d, t)) if is_descriptor_addr(r) => d.iter().chain(t).copied().collect(),
                            _ => vec![v],
                        };
                        (r, words)
                    })
                    .collect();
                out.push(Drawn {
                    state,
                    texture_writes: core::mem::take(&mut writes),
                    texture_flushes: core::mem::take(&mut flushes),
                    words: end - last,
                });
                last = end;
            }
            i = end;
        }
    }
    out
}

/// Run `sequence` with the skip on and off; each draw must see the same
/// texture state (registers, descriptor words, first texels) either way.
/// The draws of the run with the skip on are returned.
fn same_either_way(sequence: impl Fn()) -> Vec<Drawn> {
    /* The warm-up allocates the GL core's process-lived staging, so the two
     * runs compared below get the same addresses whichever test of this
     * file ran first in the process, or none (one process a test). */
    with_backend(true, || {
        sequence();
        take_kicks()
    });
    let all = drawn(&with_backend(false, || {
        sequence();
        take_kicks()
    }));
    let skipped = drawn(&with_backend(true, || {
        sequence();
        take_kicks()
    }));
    assert_eq!(all.len(), skipped.len(), "the same draws");
    for (i, (a, s)) in all.iter().zip(&skipped).enumerate() {
        assert_eq!(a.state, s.state, "draw {i}: the texture state with the skip off, then on");
    }
    skipped
}

/// Slot `slot`'s descriptor words and first texels at a draw.
fn descriptor(d: &Drawn, slot: u32) -> &[u32] {
    d.state.get(&nte_descriptor_addr(slot)).map_or(&[], |v| v.as_slice())
}

/// The first texel slot `slot` samples at a draw.
fn first_texel(d: &Drawn, slot: u32) -> u32 {
    descriptor(d, slot).get(GC_TEXDESC_BYTES / 4).copied().unwrap_or(0)
}

fn reg(d: &Drawn, r: u32) -> u32 {
    d.state.get(&r).and_then(|v| v.first().copied()).unwrap_or(0)
}

const GREEN: u32 = 0xff00_ff00;
const RED: u32 = 0xff00_00ff;
const DRAWS: usize = 8;

/* ---- the cases ---------------------------------------------------------------------- */

/// Case 261's shape: the same textured quad drawn over and over in one
/// stream. After the first draw nothing of the texture is written again,
/// and a draw costs the stream words an untextured one does.
///
/// Deliberate break: `dedup::set_enabled(false)` (every draw writes its
/// 16 texture words and places a descriptor again).
#[test]
fn an_unchanged_bound_texture_writes_no_texture_state_after_the_first_draw() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (walks, descs) = with_backend(true, || {
        texture(GREEN);
        program(FS_TEX, &[0]);
        quad();
        draw();
        let walks = wide128_key_walks();
        dedup::reset_counts();
        for _ in 1..DRAWS {
            draw();
        }
        let r = (wide128_key_walks() - walks, dedup::descriptor_counts());
        finish();
        let _ = take_kicks();
        r
    });
    assert_eq!(walks, 0, "no 128-bit texture bound: no plane key walked");
    assert_eq!(descs, (0, DRAWS as u32 - 1), "(placed, kept): the first draw's descriptor serves the rest");

    let tex = same_either_way(|| {
        texture(GREEN);
        program(FS_TEX, &[0]);
        quad();
        for _ in 0..DRAWS {
            draw();
        }
        finish();
    });
    let flat = drawn(&with_backend(true, || {
        program(FS_FLAT, &[]);
        quad();
        for _ in 0..DRAWS {
            draw();
        }
        finish();
        take_kicks()
    }));
    assert_eq!((tex.len(), flat.len()), (DRAWS, DRAWS), "one stream of the draws each");
    assert!(tex[0].texture_writes > 0, "the first draw writes the texture state");
    assert_eq!(first_texel(&tex[0], 0), GREEN, "slot 0 samples the texture");
    for (i, (t, f)) in tex.iter().zip(&flat).enumerate().skip(1) {
        assert_eq!(t.texture_writes, 0, "draw {i}: no texture register written");
        assert_eq!(t.words, f.words, "draw {i}: the stream words of an untextured draw");
        assert_eq!(t.texture_flushes, 1, "draw {i}: the texture cache flushed, as at every draw");
    }
}

/// The control of the case above: a texture sampled as two planes (RGBA32F)
/// still walks the plane key at every draw.
#[test]
fn a_128_bit_texture_still_walks_the_plane_key() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let walks = with_backend(true, || {
        let texels = [0.5f32; 16];
        // SAFETY: plain GL calls; `texels` is alive across them.
        unsafe {
            let mut t: GLuint = 0;
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA32F as GLint, 2, 2, 0, GL_RGBA, GL_FLOAT, texels.as_ptr().cast());
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        }
        program(FS_TEX, &[0]);
        quad();
        let walks = wide128_key_walks();
        for _ in 0..DRAWS {
            draw();
        }
        let n = wide128_key_walks() - walks;
        finish();
        n
    });
    assert_eq!(walks, DRAWS as u32, "one plane key a draw");
}

/// glTexSubImage2D between two draws: the descriptor may stay, the texels
/// do not -- the second draw samples the new ones, behind a texture-cache
/// flush.
#[test]
fn a_sub_image_between_draws_is_sampled() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = same_either_way(|| {
        texture(GREEN);
        program(FS_TEX, &[0]);
        quad();
        draw();
        draw();
        let red = [RED; 4];
        // SAFETY: plain GL calls; `red` is alive across them.
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, red.as_ptr().cast()) };
        no_error("glTexSubImage2D");
        draw();
        draw();
        finish();
    });
    assert_eq!(d.len(), 4);
    assert_eq!((first_texel(&d[0], 0), first_texel(&d[1], 0)), (GREEN, GREEN), "before the update");
    assert_eq!((first_texel(&d[2], 0), first_texel(&d[3], 0)), (RED, RED), "after the update");
    assert!(d[2].texture_flushes >= 1, "the texture cache is flushed before the first draw after the update");
}

/// Render into the texture, then sample it: the sampling draw is behind a
/// texture-cache flush written after the render.
#[test]
fn a_texture_rendered_into_is_sampled_behind_a_flush() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = same_either_way(|| {
        let flat = program(FS_FLAT, &[]);
        let tex = program(FS_TEX, &[0]);
        let t = texture(GREEN);
        quad();
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(tex);
            draw();
            let mut fb: GLuint = 0;
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            glViewport(0, 0, 2, 2);
            glUseProgram(flat);
            draw();
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glViewport(0, 0, 64, 64);
            glUseProgram(tex);
            draw();
            draw();
        }
        finish();
    });
    assert_eq!(d.len(), 4, "sample, render, sample twice");
    assert!(d[2].texture_flushes >= 1, "the sampling draw after the render flushes the texture cache");
    assert!(d[3].texture_flushes >= 1, "and so does every draw");
}

/// A sampler parameter change writes the new sampler word at the next draw.
#[test]
fn a_sampler_parameter_change_is_written() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = same_either_way(|| {
        texture(GREEN);
        program(FS_TEX, &[0]);
        quad();
        draw();
        draw();
        // SAFETY: plain GL calls.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_MIRRORED_REPEAT as GLint);
        }
        draw();
        draw();
        finish();
    });
    let ctrl0 = nte_descriptor_samp_ctrl0(0);
    assert_eq!(d[1].texture_writes, 0, "nothing changed before the parameters");
    assert_ne!(reg(&d[2], ctrl0), reg(&d[1], ctrl0), "the filters and the wrap reach SAMP_CTRL0");
    assert!(d[2].texture_writes > 0, "the draw after the change writes the texture state");
    assert_eq!(d[3].texture_writes, 0, "and the one after it nothing");
}

/// Another texture on another unit, the sampler pointed at it: the next
/// draw samples it.
#[test]
fn a_unit_change_is_written() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = same_either_way(|| {
        texture(GREEN);
        let p = program(FS_TEX, &[0]);
        quad();
        draw();
        // SAFETY: plain GL calls.
        unsafe {
            glActiveTexture(GL_TEXTURE1);
            texture(RED);
            glActiveTexture(GL_TEXTURE0);
            glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 1);
        }
        draw();
        draw();
        // SAFETY: a plain GL call.
        unsafe { glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0) };
        draw();
        finish();
    });
    let texels: Vec<u32> = d.iter().map(|x| first_texel(x, 0)).collect();
    assert_eq!(texels, [GREEN, RED, RED, GREEN], "slot 0 follows the sampler's unit");
    assert!(d[1].texture_writes > 0 && d[3].texture_writes > 0, "each change is written");
    assert_eq!(d[2].texture_writes, 0, "no change: nothing written");
}

/// A program with two samplers between draws of a program with one: its
/// draw programs both slots, and the draw after it goes back to one.
#[test]
fn a_program_with_other_samplers_is_written() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = same_either_way(|| {
        texture(GREEN);
        // SAFETY: plain GL calls.
        unsafe {
            glActiveTexture(GL_TEXTURE1);
            texture(RED);
            glActiveTexture(GL_TEXTURE0);
        }
        let one = program(FS_TEX, &[0]);
        let two = program(FS_TWO, &[1, 0]);
        quad();
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(one);
            draw();
            glUseProgram(two);
            draw();
            glUseProgram(one);
            draw();
        }
        finish();
    });
    assert_eq!(first_texel(&d[0], 0), GREEN, "one sampler: unit 0's texture");
    assert_eq!((first_texel(&d[1], 0), first_texel(&d[1], 1)), (RED, GREEN), "two samplers: units 1 and 0");
    assert_eq!(first_texel(&d[2], 0), GREEN, "back to one sampler");
    assert!(d[1].texture_writes > 0 && d[2].texture_writes > 0, "each program change is written");
}
