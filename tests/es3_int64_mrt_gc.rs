// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the dEQP-GLES3 `fragment_out` draws of
//! family `gc-int64-mrt-beside` (`tools/cts/x2-gles3-families/
//! gc-int64-mrt-beside.txt`, issue #24), replayed through the GL core as
//! dEQP issues them: a 64-bit integer colour target (RG32I/UI, RGBA16I/UI)
//! beside other draw buffers, drawn with `glDrawElements`. On the X2 slices
//! of 9bc82915 every one of them failed with "glDrawElements: glGetError()
//! returned GL_INVALID_OPERATION at es3fFragmentOutputTests.cpp:810": the
//! back end refused the draw (-ENOTSUP) because the GL core handed it a CPU
//! view of attachment 0 only.
//!
//! The hardware can draw them with every target tiled (PE_LOGIC_OP
//! SINGLE_BUFFER, docs/notes/gc-int64-mixed-targets.md), and every colour
//! renderbuffer is one owned TILED resource (`vivante::owned`). This file
//! pins that the framebuffers of the family's cases are complete and that
//! their clears and draws are taken without a GL error, reach the pixel
//! engine with every target tiled, and render each target into its own
//! storage, with no shadow (`src/vivante/wide_target.rs`):
//!
//! - the `array.{int,uint}` cases: three 64x64 attachments of one 64-bit
//!   format, written through one fragment output array;
//! - the `random.N` cases: a 64-bit integer target beside 8-, 16- and
//!   32-bit integer and normalised targets at 128x64 (RG32I + R8I + RGB8 is
//!   `random.12`, the shape the rule's cause names).
//!
//! What the PE stores is the board's to show; the GPU here is a stand-in
//! OSAL that keeps every stream (as tests/es3_int_rt_mrt_gc.rs, without its
//! PE model). RGBA32I/UI, which have no PE format and are refused by name,
//! are not this family (fix-gc-rgba32-int-target).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_int64_mrt_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store is one static for the process: every test
/// takes this one lock.
static STORE: Mutex<()> = Mutex::new(());

/// The value of `#define <name>` in driver/src/vivante/hw/state_3d.xml.h.
fn rnndb(name: &str) -> u32 {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/state_3d.xml.h");
    let text = std::fs::read_to_string(path).expect("the vendored rnndb header");
    let line = text
        .lines()
        .find(|l| l.split_whitespace().nth(1) == Some(name) && l.starts_with("#define"))
        .unwrap_or_else(|| panic!("{name} is in state_3d.xml.h"));
    let v = line.split_whitespace().nth(2).expect("a value");
    u32::from_str_radix(v.trim_start_matches("0x"), 16).expect("hex")
}

/* ---- the stand-in OSAL: host memory and every stream ---------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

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
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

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

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else { return -22 };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 128x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(128, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_int_rt_mrt_gc.rs: an address a
         * static still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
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

fn program(fs: &str) -> GLuint {
    const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed:\n{fs}");
        p
    }
}

/// What an attachment's clear and output are: signed or unsigned integer,
/// or normalised (float).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Int,
    Uint,
    Float,
}

/// One colour attachment of a case: its format, its kind, and the bytes a
/// pixel of its storage holds on this back end.
#[derive(Clone, Copy)]
struct Att {
    internal: GLenum,
    kind: Kind,
    bytes: u32,
}

const fn att(internal: GLenum, kind: Kind, bytes: u32) -> Att {
    Att { internal, kind, bytes }
}

/// A framebuffer of `atts` at colour attachments 0.. (renderbuffers of
/// `w` x `h`), every one a draw buffer, which must be complete; the
/// renderbuffers.
fn framebuffer(atts: &[Att], w: u32, h: u32) -> Vec<GLuint> {
    let mut rbs = Vec::new();
    // SAFETY: plain GL calls.
    unsafe {
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, a) in atts.iter().enumerate() {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, a.internal, w as GLsizei, h as GLsizei);
            assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorage({:#x})", a.internal);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
            rbs.push(rb);
        }
        let bufs: Vec<GLenum> = (0..atts.len() as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "framebuffer complete");
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer");
    rbs
}

/// dEQP clears each attachment with the clear of its kind before it draws.
fn clear_each(atts: &[Att]) {
    for (i, a) in atts.iter().enumerate() {
        // SAFETY: plain GL calls; each value array holds four channels.
        unsafe {
            match a.kind {
                Kind::Int => glClearBufferiv(GL_COLOR, i as GLint, [-1, 2, -3, 4].as_ptr()),
                Kind::Uint => glClearBufferuiv(GL_COLOR, i as GLint, [1, 2, 3, 4].as_ptr()),
                Kind::Float => glClearBufferfv(GL_COLOR, i as GLint, [0.25, 0.5, 0.75, 1.0].as_ptr()),
            }
        }
        assert_eq!(err(), GL_NO_ERROR, "glClearBuffer of attachment {i}");
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
static INDICES: [u16; 6] = [0, 1, 2, 2, 1, 3];

/// Draw the quad with `fs` by `glDrawElements` (as dEQP's
/// es3fFragmentOutputTests.cpp:810), finish, and return the error and the
/// writes of the streams submitted since.
fn draw_elements(fs: &str, w: u32, h: u32) -> (GLenum, Vec<(u32, u32)>) {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD and INDICES are statics.
    let e = unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(program(fs));
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, INDICES.as_ptr() as *const c_void);
        let e = glGetError();
        glFinish();
        e
    };
    (e, with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect()))
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// Bytes untiled out of shadows since init.
fn untiled() -> u64 {
    yakogl::vivante::wide_target::counts().1
}

/// SINGLE_BUFFER of the stream's PE_LOGIC_OP.
fn single_buffer(w: &[(u32, u32)]) -> u32 {
    let logic = last(w, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP");
    let mask = rnndb("VIVS_PE_LOGIC_OP_SINGLE_BUFFER__MASK");
    (logic & mask) >> mask.trailing_zeros()
}

/// The GPU address of renderbuffer `rb`'s storage.
fn storage(rb: GLuint) -> u64 {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, rb).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object").mem.gpu
}

/// The colour address the stream writes for hardware target `rt`.
fn target_addr(w: &[(u32, u32)], rt: u32) -> u64 {
    let reg = if rt == 0 { pe_pipe_color_addr(0) } else { pe_rt_addr_8_pipe(rt, 0) };
    u64::from(last(w, reg).expect("the target's address"))
}

/// One family case: clear every attachment, draw with `fs`, and check that
/// the draw was taken, reached the PE with every target tiled (SINGLE_BUFFER
/// 3 with a target of 16 bits or fewer a pixel, Mesa's value, else 2), each
/// into its own storage.
fn case(name: &str, atts: &[Att], w: u32, h: u32, fs: &str) {
    on_gc7000(|| {
        let rbs = framebuffer(atts, w, h);
        clear_each(atts);
        let untiled0 = untiled();
        let (e, ws) = draw_elements(fs, w, h);
        assert_ne!(e, GL_INVALID_OPERATION, "{name}: glDrawElements is refused (the X2 failure)");
        assert_eq!(e, GL_NO_ERROR, "{name}: glDrawElements");
        assert!(
            ws.iter().any(|&(r, _)| r == GC_PE_COLOR_FORMAT || r == pe_pipe_color_addr(0)),
            "{name}: the draw reached the pixel engine"
        );
        let narrow = atts.iter().any(|a| a.bytes <= 2);
        assert_eq!(single_buffer(&ws), if narrow { 3 } else { 2 }, "{name}: every target tiled");
        for (rt, &rb) in rbs.iter().enumerate() {
            assert_eq!(target_addr(&ws, rt as u32), storage(rb), "{name}: RT{rt} renders into its storage");
        }
        assert_eq!(untiled(), untiled0, "{name}: no shadow");
    });
}

/* ---- the family's cases ---------------------------------------------------- */

/// `fragment_out.array.{int,uint}.{rg32i,rg32ui,rgba16i,rgba16ui}_*`: three
/// 64x64 attachments of the one format, written through `out0[3]`, for each
/// output type dEQP pairs with the format.
#[test]
fn array_cases_of_three_64_bit_targets_draw() {
    let formats = [
        (GL_RG32I, Kind::Int, "rg32i", ["int", "ivec2", "ivec3", "ivec4"]),
        (GL_RG32UI, Kind::Uint, "rg32ui", ["uint", "uvec2", "uvec3", "uvec4"]),
        (GL_RGBA16I, Kind::Int, "rgba16i", ["int", "ivec2", "ivec3", "ivec4"]),
        (GL_RGBA16UI, Kind::Uint, "rgba16ui", ["uint", "uvec2", "uvec3", "uvec4"]),
    ];
    for (internal, kind, fmt, types) in formats {
        for ty in types {
            let fs = format!(
                "#version 300 es\nlayout(location = 0) out highp {ty} out0[3];\n\
                 void main() {{\n  out0[0] = {ty}(1);\n  out0[1] = {ty}(2);\n  out0[2] = {ty}(3);\n}}\n"
            );
            let a = att(internal, kind, 8);
            case(&format!("array {fmt}_highp_{ty}"), &[a, a, a], 64, 64, &fs);
        }
    }
}

/// `fragment_out.random.12`: RG32I + R8I + RGB8 at 128x64, the shape the
/// rule's cause names.
#[test]
fn random_12_rg32i_beside_r8i_and_rgb8_draws() {
    let fs = "#version 300 es\n\
              layout(location = 0) out highp ivec3 out0;\n\
              layout(location = 1) out highp ivec4 out1;\n\
              layout(location = 2) out mediump float out2;\n\
              void main() {\n  out0 = ivec3(-7, 8, 9);\n  out1 = ivec4(3);\n  out2 = 0.5;\n}\n";
    let atts = [att(GL_RG32I, Kind::Int, 8), att(GL_R8I, Kind::Int, 1), att(GL_RGB8, Kind::Float, 4)];
    case("random.12", &atts, 128, 64, fs);
}

/// `fragment_out.random.19`: RG32I + RG16I through `out0[2]`, RGBA8I at
/// location 2.
#[test]
fn random_19_rg32i_beside_rg16i_and_rgba8i_draws() {
    let fs = "#version 300 es\n\
              layout(location = 0) out lowp ivec2 out0[2];\n\
              layout(location = 2) out highp int out1;\n\
              void main() {\n  out0[0] = ivec2(1, -1);\n  out0[1] = ivec2(2, -2);\n  out1 = 5;\n}\n";
    let atts = [att(GL_RG32I, Kind::Int, 8), att(GL_RG16I, Kind::Int, 4), att(GL_RGBA8I, Kind::Int, 4)];
    case("random.19", &atts, 128, 64, fs);
}

/// `fragment_out.random.15`: RGBA8I + RGBA16I through `out0[2]`.
#[test]
fn random_15_rgba16i_beside_rgba8i_draws() {
    let fs = "#version 300 es\n\
              layout(location = 0) out lowp ivec2 out0[2];\n\
              void main() {\n  out0[0] = ivec2(1, 2);\n  out0[1] = ivec2(3, 4);\n}\n";
    let atts = [att(GL_RGBA8I, Kind::Int, 4), att(GL_RGBA16I, Kind::Int, 8)];
    case("random.15", &atts, 128, 64, fs);
}

/// `fragment_out.random.50`: R16UI + RGBA16UI + RG8, output arrays of one.
/// The RG8 renderbuffer is held in a 4-byte RGBA8 store on this back end.
#[test]
fn random_50_rgba16ui_beside_r16ui_and_rg8_draws() {
    let fs = "#version 300 es\n\
              layout(location = 0) out mediump uvec2 out0[1];\n\
              layout(location = 1) out lowp uvec3 out1;\n\
              layout(location = 2) out highp float out2[1];\n\
              void main() {\n  out0[0] = uvec2(7u, 8u);\n  out1 = uvec3(1u, 2u, 3u);\n  out2[0] = 0.25;\n}\n";
    let atts = [att(GL_R16UI, Kind::Uint, 2), att(GL_RGBA16UI, Kind::Uint, 8), att(GL_RG8, Kind::Float, 4)];
    case("random.50", &atts, 128, 64, fs);
}
