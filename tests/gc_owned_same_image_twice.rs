// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): one level of an owned texture on two
//! draw buffers is drawn, not refused (issue #24). ES 3.0 calls such a
//! framebuffer complete and leaves only the stored value undefined when the
//! two outputs differ; `backend::owned_mrt` names the one level, in place,
//! in both pixel-engine targets.
//!
//! This file draws one colour to both through GL and checks no error, both
//! targets' bank addresses and strides equal to the level's, and that a model
//! of the PE in the stand-in OSAL, which stores that colour 4x4-tiled at each
//! named target, is read back from both attachments.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_same_image_twice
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

const W: u32 = 20;
const H: u32 = 12;
/// The colour both outputs write, as RGBA8.
const COLOUR: [u8; 4] = [51, 102, 153, 255];

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_render.rs) -------------- */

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
    /// While set, every kick that draws tiled gets [`COLOUR`] stored 4x4-tiled
    /// over [`W`] x [`H`] into the surfaces of targets 0 and 1, as the board's
    /// PE would.
    model: bool,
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

/// Byte offset of pixel (x, y) in a 4x4-tiled surface `tw` pixels wide at
/// `bpp` bytes a pixel: written here from the hardware's layout, not taken
/// from the back end, so that a wrong address or copy there shows.
fn tiled_byte(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// Target `rt`'s address and stride in bytes as the writes name them: RT0
/// through PE_PIPE_COLOR_ADDR / PE_COLOR_STRIDE, the others through the 8-RT
/// bank.
fn surface(ws: &[(u32, u32)], rt: u32) -> Option<(u64, u32)> {
    if rt == 0 {
        Some((u64::from(last(ws, pe_pipe_color_addr(0))?), last(ws, GC_PE_COLOR_STRIDE)?))
    } else {
        Some((u64::from(last(ws, pe_rt_addr_8_pipe(rt, 0))?), rt_config_stride(last(ws, pe_rt_config_8(rt))?)))
    }
}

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
        let stream = words.to_vec();
        if p.model {
            let ws = writes(&stream);
            if single_buffer(&ws) == Some(2) {
                for rt in 0..2 {
                    let Some((addr, stride)) = surface(&ws, rt) else { continue };
                    let Some((base, a)) = p.allocs.range_mut(..=addr).next_back().map(|(g, a)| (*g, a)) else {
                        continue;
                    };
                    let off = (addr - base) as usize;
                    // SAFETY: the allocation's own bytes.
                    let bytes = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
                    for y in 0..H {
                        for x in 0..W {
                            let at = off + tiled_byte(x, y, stride / 4, 4);
                            if at + 4 <= bytes.len() {
                                /* A8R8G8B8: B, G, R, A in memory */
                                let [r, g, b, a] = COLOUR;
                                bytes[at..at + 4].copy_from_slice(&[b, g, r, a]);
                            }
                        }
                    }
                }
            }
        }
        p.kicks.push(stream);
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

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// PE_LOGIC_OP's SINGLE_BUFFER field of the writes.
fn single_buffer(ws: &[(u32, u32)]) -> Option<u32> {
    last(ws, GC_PE_LOGIC_OP)
        .map(|v| (v & pe_logic_op_single_buffer(3)) >> pe_logic_op_single_buffer(1).trailing_zeros())
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| p.model = false);
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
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
        p.model = false;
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

/// A program whose two fragment outputs write one colour, [`COLOUR`].
fn program() -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 a;\n\
              layout(location = 1) out vec4 b;\n\
              void main() { a = vec4(0.2, 0.4, 0.6, 1.0); b = vec4(0.2, 0.4, 0.6, 1.0); }\n";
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

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// The storage the texture just made took: the one new allocation of the
/// layout's size (its base is the allocation's, page-aligned here).
fn storage_of(before: &[(u64, usize)], layout: &Layout) -> u64 {
    let bytes = layout.bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for the texture: {new:x?}");
    new[0].0
}

/* ---- the test -------------------------------------------------------------- */

#[test]
fn one_owned_level_on_two_draw_buffers_is_drawn() {
    on_gc7000(|| {
        let layout = owned::owned_layout(Kind::Tex2D, 4, W, H, 1, 1, owned::PAD_X).expect("a layout");
        let before = allocations();
        let mut tex = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, W as GLsizei, H as GLsizei);
        }
        no_error("glTexStorage2D");
        let gpu = storage_of(&before, &layout) + u64::from(layout.level[0].off);

        let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1];
        let mut fbo = 0;
        // SAFETY: plain GL calls; the array outlives them.
        unsafe {
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            for a in bufs {
                glFramebufferTexture2D(GL_FRAMEBUFFER, a, GL_TEXTURE_2D, tex, 0);
            }
            glDrawBuffers(2, bufs.as_ptr());
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        }
        no_error("the framebuffer");

        let p = program();
        let refused = yakogl::vivante::backend::gc_refused_draws();
        with_platform(|p| p.model = true);
        let kicks = with_platform(|p| p.kicks.len());
        // SAFETY: plain GL calls; QUAD is a static.
        let e = unsafe {
            glViewport(0, 0, W as GLsizei, H as GLsizei);
            glUseProgram(p);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            let e = glGetError();
            glFinish();
            e
        };
        assert_eq!(e, GL_NO_ERROR, "the draw is not refused (0x{e:x})");
        assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "no draw was refused");
        with_platform(|p| p.model = false);

        let ws: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks..].iter().flat_map(|k| writes(k)).collect());
        assert_eq!(single_buffer(&ws), Some(2), "both targets tiled");
        let pitch = layout.level[0].pitch;
        for rt in 0..2 {
            assert_eq!(surface(&ws, rt), Some((gpu, pitch)), "RT{rt}: the level itself, in place");
        }

        for a in bufs {
            let mut buf = vec![0u8; (W * H * 4) as usize];
            // SAFETY: the buffer holds W * H RGBA8 pixels.
            unsafe {
                glReadBuffer(a);
                glReadPixels(0, 0, W as GLsizei, H as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, buf.as_mut_ptr().cast());
            }
            no_error("glReadPixels");
            assert!(buf.chunks(4).all(|px| px == COLOUR), "attachment 0x{a:x}: every texel has the colour");
        }
    });
}
