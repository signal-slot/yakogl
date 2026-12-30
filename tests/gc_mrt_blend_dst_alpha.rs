// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the blend factors that read destination alpha follow
//! each draw buffer's own alpha, not attachment 0's (issue #24).
//!
//! A colour buffer without alpha reads destination alpha 1 (ES 3.0 4.1.7),
//! so GL_DST_ALPHA is ONE there, and GL_ONE_MINUS_DST_ALPHA and
//! GL_SRC_ALPHA_SATURATE are ZERO. `emit_pe_state` made that rewrite once,
//! from attachment 0's width, and gave every target the same word: beside an
//! RGB8 attachment 0 an RGBA8 one ignored its alpha, and an RGB8 one beside
//! an RGBA8 attachment 0 read the stored byte. Each target has a word of its
//! own, PE_ALPHA_CONFIG for RT0 and PE_HALTI5_RT_ALPHA_CONFIG(n - 1) for RT
//! n, and Mesa fills each from its own format (st_atom_blend.c
//! `fix_xrgb_alpha`, etnaviv_blend.c).
//!
//! The stand-in GPU keeps the register state and copies the blend and
//! colour-mask words of every hardware target at each DRAW.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_mrt_blend_dst_alpha
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store and the back end are process-global.
static STORE: Mutex<()> = Mutex::new(());

const W: u32 = 64;
const H: u32 = 64;

/* ---- the stand-in OSAL: host memory and the register state --------------- */

/// One hardware target of a DRAW: its blend word and its COMPONENTS mask.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Target {
    blend: u32,
    mask: u32,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The register state, as every stream so far has written it.
    state: HashMap<u32, u32>,
    /// The hardware targets of every DRAW so far.
    runs: Vec<Vec<Target>>,
    /// `target_alpha_bits_rt[1]` forced on the draws handed over.
    force_bits: Option<u8>,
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

/// The targets of the DRAW the state describes.
fn run_draw(p: &mut Platform) {
    let get = |r: u32| p.state.get(&r).copied().unwrap_or(0);
    let run = (0..((get(GC_PS_CONTROL) >> 8) & 7) + 1)
        .map(|rt| match rt {
            0 => Target { blend: get(GC_PE_ALPHA_CONFIG), mask: (get(GC_PE_COLOR_FORMAT) >> 8) & 0xf },
            _ => {
                Target { blend: get(pe_halti5_rt_alpha_config(rt)), mask: (get(pe_halti5_rt_colormask(rt)) >> 4) & 0xf }
            }
        })
        .collect();
    p.runs.push(run);
}

/// Walk one stream: every LOAD_STATE into the state, every DRAW noted.
fn execute(p: &mut Platform, words: &[u32]) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for (k, &v) in words.iter().skip(i + 1).take(count).enumerate() {
                    p.state.insert(base + 4 * k as u32, v);
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                run_draw(p);
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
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
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        execute(p, &words);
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

unsafe extern "C" fn t_draw(d: *const GlesDraw) -> i32 {
    let real = yakogl::vivante::backend::yakogl_backend_vivante.draw.expect("the GC7000 back end draws");
    // SAFETY: the GL core's draw, copied for the call.
    let mut own = unsafe { *d };
    if let Some(b) = with_platform(|p| p.force_bits) {
        own.target_alpha_bits_rt[1] = b;
    }
    // SAFETY: a live draw for the length of the call.
    unsafe { real(&own) }
}

/// A copy of the Vivante table whose `draw` is [`t_draw`].
fn table() -> *const YakoglBackend {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *TABLE.get_or_init(|| {
        // SAFETY: the table is plain data (pointers, function pointers and
        // integers, no Drop); the copy is a second table of the same entries.
        let mut t: YakoglBackend = unsafe { core::ptr::read(&yakogl::vivante::backend::yakogl_backend_vivante) };
        t.name = c"gc-mrt-blend-dst-alpha".as_ptr() as *const c_char;
        t.draw = Some(t_draw);
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    }) as *const YakoglBackend
}

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        p.state.clear();
        p.runs.clear();
        p.force_bits = None;
    });
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = table();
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
    with_platform(|p| {
        /* leaked, not freed: an address a static still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn link(vs: &str, fs: &str) -> GLuint {
    let compile = |ty: GLenum, src: &str| -> GLuint {
        let text = CString::new(src).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "compile failed:\n{src}");
            s
        }
    };
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, compile(GL_VERTEX_SHADER, vs));
        glAttachShader(p, compile(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed:\n{vs}\n{fs}");
        p
    }
}

/// A framebuffer of W x H renderbuffers of `formats` at attachments 0..,
/// bound; a 0 is a GL_NONE draw buffer with nothing attached.
fn framebuffer(formats: &[GLenum]) {
    // SAFETY: plain GL calls.
    unsafe {
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let mut bufs = Vec::new();
        for (k, &f) in formats.iter().enumerate() {
            let at = GL_COLOR_ATTACHMENT0 + k as u32;
            bufs.push(if f == 0 { GL_NONE } else { at });
            if f != 0 {
                let mut o = 0;
                glGenRenderbuffers(1, &mut o);
                glBindRenderbuffer(GL_RENDERBUFFER, o);
                glRenderbufferStorage(GL_RENDERBUFFER, f, W as GLsizei, H as GLsizei);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, o);
            }
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        assert_eq!(err(), GL_NO_ERROR, "{formats:x?}");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{formats:x?}");
    }
}

/// `n` draws into the framebuffer of `formats` with glBlendFunc(`func`): the
/// hardware targets of each.
fn blended(formats: &[GLenum], func: (GLenum, GLenum), n: usize, mut before: impl FnMut(usize)) -> Vec<Vec<Target>> {
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    let mut body = String::new();
    for k in 0..formats.len() {
        fs += &format!("layout(location = {k}) out vec4 o{k};\n");
        body += &format!("o{k} = vec4(0.5, 0.5, 0.5, 0.25);\n");
    }
    let prog = link(
        "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }\n",
        &format!("{fs}void main() {{\n{body}}}\n"),
    );
    let tri: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: plain GL calls; the client array outlives the draws.
    unsafe {
        glUseProgram(prog);
        glEnable(GL_BLEND);
        glBlendFunc(func.0, func.1);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, tri.as_ptr() as *const c_void);
        for i in 0..n {
            before(i);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        glFinish();
        assert_eq!(err(), GL_NO_ERROR, "{formats:x?}");
    }
    let r = with_platform(|p| core::mem::take(&mut p.runs));
    assert_eq!(r.len(), n, "{formats:x?}: one DRAW a draw");
    r
}

fn blends(run: &[Target]) -> Vec<u32> {
    run.iter().map(|t| t.blend).collect()
}

/// The blend word of glBlendFunc with these hardware factors, GL_FUNC_ADD.
fn word(src: u32, dst: u32) -> u32 {
    GC_PE_ALPHA_BLEND_ENABLE_COLOR
        | pe_alpha_src_func_color(src)
        | pe_alpha_dst_func_color(dst)
        | pe_alpha_src_func_alpha(src)
        | pe_alpha_dst_func_alpha(dst)
}

/// glBlendFunc, and the word of a target with alpha and of one without.
fn funcs() -> [((GLenum, GLenum), u32, u32); 4] {
    use {GC_BLEND_ONE as ONE, GC_BLEND_ZERO as ZERO};
    [
        ((GL_DST_ALPHA, GL_ONE), word(GC_BLEND_DST_ALPHA, ONE), word(ONE, ONE)),
        ((GL_ONE_MINUS_DST_ALPHA, GL_ONE), word(GC_BLEND_ONE_MINUS_DST_ALPHA, ONE), word(ZERO, ONE)),
        ((GL_SRC_ALPHA_SATURATE, GL_ONE), word(GC_BLEND_SRC_ALPHA_SATURATE, ONE), word(ZERO, ONE)),
        ((GL_DST_COLOR, GL_DST_ALPHA), word(GC_BLEND_DST_COLOR, GC_BLEND_DST_ALPHA), word(GC_BLEND_DST_COLOR, ONE)),
    ]
}

/// Each target's factors come from its own alpha, wherever it is: also where
/// a GL_NONE draw buffer makes the hardware target's number another than the
/// draw buffer's.
#[test]
fn the_factors_follow_each_targets_own_alpha() {
    /* (attachments, does each hardware target have alpha) */
    let cases: [(&[GLenum], &[bool]); 7] = [
        (&[GL_RGB8, GL_RGBA8], &[false, true]),
        (&[GL_RGBA8, GL_RGB8], &[true, false]),
        (&[GL_RGBA8, GL_RGBA8], &[true, true]),
        (&[GL_RGB8, GL_RGB8], &[false, false]),
        (&[GL_RGBA8, GL_RGB565, GL_RGBA4, GL_RGB8], &[true, false, true, false]),
        (&[GL_RGB8, 0, GL_RGBA8], &[false, true]),
        (&[0, GL_RGBA8, GL_RGB8], &[true, false]),
    ];
    for (formats, alpha) in cases {
        for (func, with, without) in funcs() {
            on_gc7000(|| {
                framebuffer(formats);
                let r = blended(formats, func, 1, |_| {});
                let want: Vec<u32> = alpha.iter().map(|&a| if a { with } else { without }).collect();
                assert_eq!(blends(&r[0]), want, "{formats:x?}, glBlendFunc{func:x?}");
            });
        }
    }
}

/// ONE, ZERO, ADD is no blending, and the blender must be off for it (a draw
/// with it on writes nothing on this part, `emit_pe_state`). Where a later
/// target's missing alpha makes the factors that, its blender is off and its
/// colour still written; the RGBA8 target beside it blends.
#[test]
fn factors_that_become_one_and_zero_turn_a_later_targets_blender_off() {
    use GC_BLEND_ONE_MINUS_DST_ALPHA as INV;
    let cases = [
        ((GL_DST_ALPHA, GL_ONE_MINUS_DST_ALPHA), word(GC_BLEND_DST_ALPHA, INV)),
        ((GL_DST_ALPHA, GL_ZERO), word(GC_BLEND_DST_ALPHA, GC_BLEND_ZERO)),
        ((GL_ONE, GL_ONE_MINUS_DST_ALPHA), word(GC_BLEND_ONE, INV)),
    ];
    for (func, with) in cases {
        on_gc7000(|| {
            let formats = [GL_RGBA8, GL_RGB8];
            framebuffer(&formats);
            let r = blended(&formats, func, 1, |_| {});
            assert_eq!(
                r[0],
                [Target { blend: with, mask: 0xf }, Target { blend: 0, mask: 0x7 }],
                "glBlendFunc{func:x?}"
            );
        });
    }
}

/// A draw with one attachment programs the words it always did, spelled out
/// as numbers here, and one target alone.
#[test]
fn a_draw_with_one_attachment_keeps_its_blend_words() {
    let cases: [((GLenum, GLenum), u32, u32); 5] = [
        ((GL_DST_ALPHA, GL_ONE), 0x0160_0161, 0x0110_0111),
        ((GL_ONE_MINUS_DST_ALPHA, GL_ONE), 0x0170_0171, 0x0100_0101),
        ((GL_SRC_ALPHA_SATURATE, GL_ONE), 0x01a0_01a1, 0x0100_0101),
        ((GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA), 0x0540_0541, 0x0540_0541),
        ((GL_ONE, GL_ZERO), 0, 0),
    ];
    for (func, rgba, rgb) in cases {
        for (format, want) in [(GL_RGBA8, rgba), (GL_RGB8, rgb), (GL_RGB565, rgb)] {
            on_gc7000(|| {
                framebuffer(&[format]);
                let r = blended(&[format], func, 1, |_| {});
                assert_eq!(blends(&r[0]), [want], "{format:x}, glBlendFunc{func:x?}");
            });
        }
    }
}

/// Two draws of one stream that differ in draw buffer 1's alpha width alone
/// each get their own blend word: the width is in the PE group's key.
#[test]
fn the_alpha_width_is_part_of_the_blend_words_key() {
    on_gc7000(|| {
        let formats = [GL_RGBA8, GL_RGBA8];
        framebuffer(&formats);
        let (func, with, without) = funcs()[0];
        let r = blended(&formats, func, 4, |i| with_platform(|p| p.force_bits = Some([8, 0, 0, 8][i])));
        let got: Vec<u32> = r.iter().map(|t| t[1].blend).collect();
        assert_eq!(got, [with, without, without, with]);
    });
}
