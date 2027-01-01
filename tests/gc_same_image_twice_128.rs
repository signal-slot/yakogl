// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): one 128-bit image on two draw buffers
//! is drawn (issue #24; `backend::owned_mrt`). A 128-bit colour target is
//! two planes, R,G and B,A, each its own pixel-engine target: the ordinary
//! places first, in draw-buffer order, then the B,A planes in the same order
//! (`backend::hw_target_list`). So one RGBA32UI level on draw buffers 0 and
//! 1 is four targets, the third and fourth naming the same memory as the
//! first and second.
//!
//! This file draws through GL and checks every target's recorded address,
//! stride and format, RT_COUNT, each target's output mode and that no GL
//! error is raised, for:
//!
//! - one RGBA32UI level on GL_COLOR_ATTACHMENT0 and 1: four targets;
//! - two layers of one RGBA32UI 2D array, which are different images: four
//!   targets at four addresses;
//! - the level twice and an RGBA8 texture on attachment 2: five targets.
//!   The back end has eight (`GC_MAX_HW_TARGETS`) and GL gives at most four
//!   attachments, so no such draw runs out of targets.
//!
//! The stand-in GPU executes nothing: what the PE stores at two targets with
//! one address is undefined in ES 3.0 when the outputs differ.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_same_image_twice_128
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_refused_draws, GC_MAX_HW_TARGETS};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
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
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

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

/// Run `case` with the Vivante back end up on the stand-in OSAL, owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* owned tiled storage, before any texture has storage */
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
        /* leaked, not freed, as tests/es3_int_rt_gc.rs: an address a static
         * still names must stay memory */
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

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

fn program(fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/* ---- the cases ----------------------------------------------------------- */

const W: u32 = 20;
const H: u32 = 12;
const LAYERS: u32 = 3;

/// The row pitch of one 8-byte plane of a 16-padded level, and of an RGBA8
/// level: computed here from the size alone.
const PLANE_PITCH: u32 = W.next_multiple_of(16) * 8;
const RGBA8_PITCH: u32 = W.next_multiple_of(16) * 4;
/// One layer of one plane.
const PLANE_LAYER: u32 = PLANE_PITCH * H.next_multiple_of(4);

/// The GPU address of texture `name`'s storage.
fn storage_gpu(name: GLuint) -> u64 {
    let ctx = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Texture, name).expect("a texture");
    ctx.texture_object(slot).expect("a texture object").mem.gpu
}

/// A one-level `W` x `H` 2D texture.
fn texture_2d(internal: GLenum) -> GLuint {
    let mut tex = 0;
    // SAFETY: plain GL calls; no pixels.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, internal, W as GLsizei, H as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexStorage2D");
    tex
}

/// A new framebuffer, bound.
fn framebuffer() {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
}

fn attach_2d(i: u32, tex: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i, GL_TEXTURE_2D, tex, 0) }
}

/// A fragment shader of `outputs` (`uvec4` or `vec4`) at locations 0 up,
/// every output a value of its own.
fn fragment_shader(outputs: &[&str]) -> String {
    let mut decl = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    let mut body = String::new();
    for (i, ty) in outputs.iter().enumerate() {
        let b = 16 * i as u32;
        decl += &format!("layout(location = {i}) out {ty} o{i};\n");
        body += &if *ty == "uvec4" {
            format!(" o{i} = uvec4({}u, {}u, {}u, {}u);", b + 1, b + 2, b + 3, b + 4)
        } else {
            format!(" o{i} = vec4(0.2, 0.4, 0.6, 1.0);")
        };
    }
    format!("{decl}void main() {{{body} }}\n")
}

/// Enable `outputs.len()` draw buffers on the bound framebuffer and draw the
/// quad; the writes of the streams submitted. The draw raises no GL error and
/// is not refused.
fn draw(what: &str, outputs: &[&str]) -> Vec<(u32, u32)> {
    let bufs: Vec<GLenum> = (0..outputs.len() as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
    // SAFETY: plain GL calls; the array outlives the call.
    unsafe {
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the framebuffer");
    let prog = program(&fragment_shader(outputs));
    let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the draw");
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: glFinish");
    }
    assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "{what}: nothing refused");
    let w: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
    assert!(!w.is_empty(), "{what}: the draw is recorded and submitted");
    w
}

/// What one hardware target must be.
#[derive(Clone, Copy)]
enum Target {
    /// One plane of a 128-bit image.
    Plane(u64),
    /// An RGBA8 image.
    Rgba8(u64),
}

/// The recorded words of every hardware target are `want`, in order.
fn check_targets(what: &str, w: &[(u32, u32)], want: &[Target]) {
    let control = last(w, GC_PS_CONTROL).expect("PS_CONTROL");
    assert_eq!((control >> 8) & 7, want.len() as u32 - 1, "{what}: RT_COUNT");
    let modes = last(w, GC_PS_CONTROL_EXT).expect("PS_CONTROL_EXT");
    for (rt, &t) in want.iter().enumerate() {
        let rt = rt as u32;
        let (gpu, pitch, format, mode) = match t {
            Target::Plane(a) => (a, PLANE_PITCH, GC_PE_FORMAT_G32R32F, GC_PS_OUTPUT_MODE_UIF32),
            Target::Rgba8(a) => (a, RGBA8_PITCH, GC_PE_FORMAT_A8R8G8B8, GC_PS_OUTPUT_MODE_NORMAL),
        };
        let gpu = gpu as u32;
        assert_eq!((modes >> (4 * rt)) & 7, mode, "{what}: RT{rt}'s output mode");
        if rt == 0 {
            assert_eq!(last(w, pe_pipe_color_addr(0)), Some(gpu), "{what}: RT0's address");
            assert_eq!(last(w, pe_pipe_color_addr(1)), Some(gpu), "{what}: RT0's address, second pipe");
            assert_eq!(last(w, GC_PE_COLOR_STRIDE), Some(pitch), "{what}: RT0's stride");
            let color = last(w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
            assert_eq!((color >> 24) & 0x7f, format, "{what}: RT0's format (FORMAT_EXT)");
            assert_eq!(color & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "{what}: RT0 TILED");
        } else {
            assert_eq!(last(w, pe_rt_addr_8_pipe(rt, 0)), Some(gpu), "{what}: RT{rt}'s address");
            let config = rt_config_stride(pitch) | rt_config_format(format);
            assert_eq!(last(w, pe_rt_config_8(rt)), Some(config), "{what}: RT{rt}'s stride and format");
        }
    }
    let logic = last(w, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP");
    assert_eq!(logic & pe_logic_op_single_buffer(3), pe_logic_op_single_buffer(2), "{what}: SINGLE_BUFFER(2)");
}

/// The first `n` targets' output registers (PS_OUTPUT_REG, then _REG2, a byte
/// each) differ: every output and plane has its own value.
fn check_output_registers(what: &str, w: &[(u32, u32)], n: usize) {
    let words = [last(w, GC_PS_OUTPUT_REG).expect("PS_OUTPUT_REG"), last(w, GC_PS_OUTPUT_REG2).unwrap_or(0)];
    let mut regs: Vec<u32> = (0..n).map(|rt| (words[rt / 4] >> (8 * (rt % 4))) & 0x7f).collect();
    regs.sort_unstable();
    regs.dedup();
    assert_eq!(regs.len(), n, "{what}: one output register a target ({words:x?})");
}

/// One level on two draw buffers: each plane's address is in two targets.
#[test]
fn one_rgba32ui_level_on_two_draw_buffers() {
    on_gc7000(|| {
        let what = "one level twice";
        let tex = texture_2d(GL_RGBA32UI);
        framebuffer();
        attach_2d(0, tex);
        attach_2d(1, tex);
        let w = draw(what, &["uvec4", "uvec4"]);

        let layout = owned::owned_layout(owned::Kind::Tex2D, 16, W, H, 1, 1, owned::PAD_X).expect("a layout");
        let rg = storage_gpu(tex) + u64::from(layout.level[0].off);
        let ba = rg + u64::from(PLANE_LAYER);
        use Target::Plane;
        check_targets(what, &w, &[Plane(rg), Plane(rg), Plane(ba), Plane(ba)]);
        check_output_registers(what, &w, 4);
    });
}

/// Two layers of one array are two images: four addresses.
#[test]
fn two_layers_of_one_rgba32ui_array() {
    on_gc7000(|| {
        let what = "layers 0 and 2";
        let mut tex = 0;
        // SAFETY: plain GL calls; no pixels.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
            glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA32UI, W as GLsizei, H as GLsizei, LAYERS as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR, "{what}: glTexStorage3D");
        framebuffer();
        // SAFETY: plain GL calls.
        unsafe {
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, 0);
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + 1, tex, 0, 2);
        }
        let w = draw(what, &["uvec4", "uvec4"]);

        /* the level's R,G layers, then its B,A layers */
        let base = storage_gpu(tex);
        let rg = |layer: u32| base + u64::from(layer * PLANE_LAYER);
        let ba = |layer: u32| rg(LAYERS + layer);
        use Target::Plane;
        check_targets(what, &w, &[Plane(rg(0)), Plane(rg(2)), Plane(ba(0)), Plane(ba(2))]);
        check_output_registers(what, &w, 4);
    });
}

/// The level twice and an RGBA8 target: five hardware targets of the eight,
/// the RGBA8 one in its draw buffer's place, before both B,A planes.
#[test]
fn one_rgba32ui_level_twice_beside_rgba8() {
    on_gc7000(|| {
        let what = "one level twice and RGBA8";
        let wide = texture_2d(GL_RGBA32UI);
        let narrow = texture_2d(GL_RGBA8);
        framebuffer();
        attach_2d(0, wide);
        attach_2d(1, wide);
        attach_2d(2, narrow);
        let w = draw(what, &["uvec4", "uvec4", "vec4"]);

        let rg = storage_gpu(wide);
        let ba = rg + u64::from(PLANE_LAYER);
        use Target::{Plane, Rgba8};
        let want = [Plane(rg), Plane(rg), Rgba8(storage_gpu(narrow)), Plane(ba), Plane(ba)];
        assert!(want.len() <= GC_MAX_HW_TARGETS);
        check_targets(what, &w, &want);
        check_output_registers(what, &w, want.len());
    });
}
