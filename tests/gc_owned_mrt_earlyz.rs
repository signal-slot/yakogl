// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured stand-in: the Armadillo-X2): a draw into
//! several owned TILED colour targets (`backend::owned_mrt`) takes Mesa's
//! early-depth rule as a draw into one owned target does (issue #24, item
//! owned-mrt-earlyz, after early-depth-study).
//!
//! Mesa 26.2.1's `etna_update_zsa` (`etnaviv_state.c:1001-1074`) reads the
//! layout of the first bound colour target only ("Stop after the first
//! render target", `:1010-1023`) and denies early depth when it is linear.
//! An owned MRT draw renders its first target TILED in place, so Mesa's
//! words for it are the words of a single tiled target: the RA_EARLY_DEPTH
//! word and the PE_DEPTH_CONFIG EARLY_Z / DISABLE_ZS bits of
//! `tools/vivante/testdata/tiled-ez.golden` (cs_golden mode 30, a 64x64
//! texture, a D24S8 depth, one GL_LEQUAL depth-writing quad, no stencil, no
//! discard, no gl_FragDepth), which this file draws again with two owned
//! RGBA8 textures and an owned D24S8 depth texture.
//!
//! It also checks what stays "never":
//!
//! - the same draw with the stencil test on (stencil early depth waits for a
//!   board measurement, early-depth-study);
//! - the same draw beside a depth renderbuffer, which an owned MRT draw
//!   keeps row-linear (`draw_one`): a depth layout Mesa never has beside a
//!   TILED target and no board has run with early depth.
//!
//! The real GL core and Vivante back end run over a stand-in OSAL (host
//! memory, the kicks' streams kept), as in tests/gc_tiled_ez_golden.rs.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_mrt_earlyz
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
use yakogl::vivante::early_z::draw_early_z;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

const GOLDEN: &str = include_str!("../tools/vivante/testdata/tiled-ez.golden");

/* ---- the stand-in OSAL: host memory and the streams ---------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end, the owned switch
/// and `g_backend` are process-global.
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
        p.allocs.insert(gpu, mem);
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
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        p.kicks.push(words);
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

/* ---- the streams ------------------------------------------------------------ */

/// Each register's value at every DRAW_INSTANCED of the stream (its last
/// write before it), one map per draw.
fn at_draws(words: &[u32]) -> Vec<BTreeMap<u32, u32>> {
    let (mut regs, mut out) = (BTreeMap::new(), Vec::new());
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if let Some(v) = words.get(i + 1 + k) {
                        regs.insert(base + 4 * k as u32, *v);
                    }
                }
                i += 1 + count;
                i += i % 2; /* the pad of an even-length run */
            }
            GC_OP_DRAW_INSTANCED => {
                out.push(regs.clone());
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1, /* NOP */
        }
    }
    out
}

/// Each register's value at the golden's first DRAW_INSTANCED, read from
/// `cs_decode.py`'s print (as tests/gc_tiled_ez_golden.rs reads it).
fn golden_at_draw() -> BTreeMap<u32, u32> {
    let mut regs = BTreeMap::new();
    for l in GOLDEN.lines() {
        if l.starts_with("DRAW_INSTANCED") {
            return regs;
        }
        if !l.starts_with("LOAD_STATE") {
            continue;
        }
        let mut it = l.split_whitespace().skip(1);
        let reg = u32::from_str_radix(it.next().unwrap().trim_start_matches("0x"), 16).unwrap();
        let vals = it.skip_while(|t| !t.starts_with("count=")).skip(1).take_while(|t| t.starts_with("0x"));
        for (k, t) in vals.enumerate() {
            regs.insert(reg + 4 * k as u32, u32::from_str_radix(&t[2..], 16).unwrap());
        }
    }
    panic!("the golden has no DRAW_INSTANCED");
}

/* ---- the rig ------------------------------------------------------------------ */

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

const VS: &str = "#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
/// Two outputs, no discard, no gl_FragDepth: mode 30's program for two targets.
const FS: &str = "#version 300 es\nprecision mediump float;\n\
                  layout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
                  void main() { o0 = vec4(0.5, 0.25, 0.125, 1.0); o1 = vec4(0.125, 0.25, 0.5, 1.0); }\n";

/// cs_golden mode 30's quad, a triangle strip at z 0.5.
static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// What the draw's depth/stencil attachment is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Depth {
    /// An owned D24S8 depth texture (`depth_owned_gpu`), as the depth
    /// attachment (and as the stencil one when `stencil` is set).
    OwnedTexture,
    /// A D24S8 renderbuffer as depth and stencil attachment.
    Renderbuffer,
}

/// Mode 30's frame with two owned 64x64 RGBA8 textures as colour
/// attachments 0 and 1 and `depth` as the depth (and stencil) attachment:
/// a depth clear, one GL_LEQUAL depth-writing quad (with the stencil test
/// on, func ALWAYS and op REPLACE, when `stencil`), glFinish. Returns the
/// registers at the frame's last draw, the quad.
fn frame(depth: Depth, stencil: bool) -> BTreeMap<u32, u32> {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        p.bump.clear();
        p.kicks.clear();
    });
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage */
        yakogl::vivante::owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(|| {
        let refused0 = yakogl::vivante::backend::gc_refused_draws();
        // SAFETY: plain GL calls; null texel data; QUAD is a static.
        unsafe {
            let mut fb = 0;
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            let mut t = [0; 2];
            glGenTextures(2, t.as_mut_ptr());
            for (k, &tex) in t.iter().enumerate() {
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 64, 64);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k as GLenum, GL_TEXTURE_2D, tex, 0);
            }
            match depth {
                Depth::OwnedTexture => {
                    let mut d = 0;
                    glGenTextures(1, &mut d);
                    glBindTexture(GL_TEXTURE_2D, d);
                    glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH24_STENCIL8, 64, 64);
                    let at = if stencil { GL_DEPTH_STENCIL_ATTACHMENT } else { GL_DEPTH_ATTACHMENT };
                    glFramebufferTexture2D(GL_FRAMEBUFFER, at, GL_TEXTURE_2D, d, 0);
                }
                Depth::Renderbuffer => {
                    let mut rb = 0;
                    glGenRenderbuffers(1, &mut rb);
                    glBindRenderbuffer(GL_RENDERBUFFER, rb);
                    glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, 64, 64);
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
                }
            }
            let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1];
            glDrawBuffers(2, bufs.as_ptr());
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            no_error("the framebuffer");
            glViewport(0, 0, 64, 64);

            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
            glBindAttribLocation(p, 0, c"a_pos".as_ptr());
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link failed");
            glUseProgram(p);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 16, QUAD.as_ptr() as *const c_void);

            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LEQUAL);
            glClear(GL_DEPTH_BUFFER_BIT);
            if stencil {
                glEnable(GL_STENCIL_TEST);
                glStencilFunc(GL_ALWAYS, 1, 0xff);
                glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
            }
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            no_error("the draw");
            glFinish();
        }
        no_error("the frame");
        assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused0, "{depth:?}: no draw was refused");
        let kicks = with_platform(|p| p.kicks.clone());
        let draws: Vec<_> = kicks.iter().flat_map(|k| at_draws(k)).collect();
        draws.last().cloned().unwrap_or_else(|| panic!("{depth:?}: no kick holds a draw ({} kicks)", kicks.len()))
    });
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    yakogl::vivante::owned::set_enabled(false);
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_tiled_ez_golden.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
        core::mem::take(&mut p.faults)
    });
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    r
}

/// The early-depth bits of PE_DEPTH_CONFIG, and its super-tiled bit.
const PE_EZ: u32 = GC_PE_DEPTH_EARLY_Z | GC_PE_DEPTH_DISABLE_ZS;

/// The draw is an owned MRT draw: both pipes of RT 0 and the 8-RT bank's
/// RT 1 are named, every target TILED (SINGLE_BUFFER(2)).
fn assert_two_tiled_targets(regs: &BTreeMap<u32, u32>, what: &str) {
    let sb = (regs[&GC_PE_LOGIC_OP] & pe_logic_op_single_buffer(3)) >> pe_logic_op_single_buffer(1).trailing_zeros();
    assert_eq!(sb, 2, "{what}: SINGLE_BUFFER(2), every target TILED");
    let rt0 = regs.get(&pe_pipe_color_addr(0)).copied();
    let rt1 = regs.get(&pe_rt_addr_8_pipe(1, 0)).copied();
    assert!(rt0.is_some() && rt1.is_some(), "{what}: RT0 and RT1 are named ({rt0:x?}, {rt1:x?})");
    assert_ne!(rt0, rt1, "{what}: each target has a place of its own");
}

/// "Never": what a draw outside Mesa's rule gets (`draw_early_z`): no RA
/// early test, the RA write disabled, no PE EARLY_Z.
fn assert_never(regs: &BTreeMap<u32, u32>, what: &str) {
    let never = draw_early_z(false);
    assert_eq!(regs[&GC_RA_EARLY_DEPTH], never.ra_word, "{what}: RA_EARLY_DEPTH stays 'never'");
    assert_eq!(regs[&GC_RA_EARLY_DEPTH] & GC_RA_EARLY_DEPTH_TEST_ENABLE, 0, "{what}: no RA early test");
    assert_ne!(regs[&GC_RA_EARLY_DEPTH] & GC_RA_EARLY_DEPTH_WRITE_DISABLE, 0, "{what}: RA write disabled");
    assert_eq!(regs[&GC_PE_DEPTH_CONFIG] & GC_PE_DEPTH_EARLY_Z, 0, "{what}: no PE EARLY_Z");
}

/* ---- the tests ---------------------------------------------------------------- */

/// Two owned targets and an owned depth texture: the early-depth words are
/// Mesa's for the same draw (the golden's: the first target is TILED, so
/// Mesa's rule is that of one tiled target), and the depth surface is
/// super-tiled as Mesa's.
#[test]
fn owned_two_target_depth_draw_takes_mesas_early_depth_words() {
    let g = golden_at_draw();
    let ours = frame(Depth::OwnedTexture, false);
    let what = "two owned targets, owned depth texture";
    assert_two_tiled_targets(&ours, what);
    assert_eq!(
        ours[&GC_RA_EARLY_DEPTH], g[&GC_RA_EARLY_DEPTH],
        "{what}: RA_EARLY_DEPTH is Mesa's ({:#010x} against {:#010x})",
        ours[&GC_RA_EARLY_DEPTH], g[&GC_RA_EARLY_DEPTH]
    );
    assert_ne!(ours[&GC_RA_EARLY_DEPTH] & GC_RA_EARLY_DEPTH_TEST_ENABLE, 0, "{what}: the RA tests early");
    assert_eq!(ours[&GC_RA_EARLY_DEPTH] & GC_RA_EARLY_DEPTH_WRITE_DISABLE, 0, "{what}: the RA writes early");
    let pe = ours[&GC_PE_DEPTH_CONFIG];
    assert_eq!(pe & PE_EZ, g[&GC_PE_DEPTH_CONFIG] & PE_EZ, "{what}: PE EARLY_Z and DISABLE_ZS are Mesa's");
    assert_eq!(pe & PE_EZ, PE_EZ, "{what}: PE EARLY_Z and DISABLE_ZS set");
    assert_ne!(pe & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: the depth surface is super-tiled, as Mesa's");
    assert_ne!(g[&GC_PE_DEPTH_CONFIG] & GC_PE_DEPTH_SUPER_TILED, 0, "Mesa: the depth surface is super-tiled");
}

/// The same draw with the stencil test on keeps "never": stencil early depth
/// is left until a board measurement (early-depth-study).
#[test]
fn owned_two_target_stencil_draw_is_unchanged() {
    let ours = frame(Depth::OwnedTexture, true);
    let what = "two owned targets, owned depth/stencil texture, stencil test";
    assert_two_tiled_targets(&ours, what);
    assert_never(&ours, what);
    assert_ne!(ours[&GC_PE_DEPTH_CONFIG] & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: the depth surface is super-tiled");
}

/// Beside a depth renderbuffer the owned MRT draw keeps its depth surface
/// row-linear, and with it "never": early depth on a row-linear depth beside
/// TILED colour is a state Mesa never has and no board has run.
#[test]
fn owned_two_target_draw_beside_a_row_linear_depth_is_unchanged() {
    for stencil in [false, true] {
        let ours = frame(Depth::Renderbuffer, stencil);
        let what = format!("two owned targets, depth renderbuffer, stencil test {stencil}");
        assert_two_tiled_targets(&ours, &what);
        assert_eq!(ours[&GC_PE_DEPTH_CONFIG] & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: the depth surface is row-linear");
        assert_never(&ours, &what);
    }
}
