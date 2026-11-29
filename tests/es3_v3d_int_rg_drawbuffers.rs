// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D (Raspberry Pi 4): an R or RG integer texture drawn as its wide store
//! behind glDrawBuffers gaps (attachment 2 or 3 with NONE before it), with the
//! format's channel mask, per-RT masks beside other targets and changing lists
//! (docs/notes/v3d-format-matrix.md G2 and G3; `fb_target_n`,
//! `fb_target_channel_mask_n` in src/gl/framebuffer.rs, `per_target_masks` in
//! src/gl/draw.rs).
//!
//! What it cannot see: the GPU. The back end here is a stand-in that records
//! what `state::refusal`, `state::unsupported` and `state::job_state` make of
//! each draw; nothing is rasterized and nothing here is verified on hardware.
//!
//! At this tip a draw whose list starts with GL_NONE ({NONE, NONE,
//! ATTACHMENT2}) is refused by name ("draw buffer 0 is GL_NONE while a later
//! draw buffer is written", src/v3d/state.rs `unsupported`, review R-09).
//! The cases pin that refusal, check what the GL core hands (the wide store,
//! the format's mask) and what `state::draw_buffer_order` makes of it (the
//! RT the back end is to use); the "is drawn" halves are `#[ignore]`d with
//! that cause. Draws whose list starts with ATTACHMENT0 are taken.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_v3d_int_rg_drawbuffers
//! ```

#![allow(dead_code)]
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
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
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::v3d::state;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// One colour target as the back end was handed it: (gpu, w, h, format).
type Target = (u64, u32, u32, u8);

/// The job state's colour-mask and blend words of a draw the V3D takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Job {
    /// RT 0's mask (and every RT's without `rt_colormask_own`).
    colormask: u32,
    rt_colormask_own: bool,
    /// RT n (1..3) at bits 4(n-1)..4(n-1)+3.
    rt_colormask: u32,
    blend: bool,
    rt_blend_own: bool,
    /// Bit n: RT n blends.
    rt_blend_mask: u32,
}

impl Job {
    /// The mask RT `k` writes.
    fn rt(&self, k: usize) -> u32 {
        if k == 0 || !self.rt_colormask_own {
            self.colormask
        } else {
            (self.rt_colormask >> (4 * (k - 1))) & 0xf
        }
    }
}

fn job_of(st: &yakogl::v3d::ffi::V3dJobState) -> Job {
    Job {
        colormask: st.colormask,
        rt_colormask_own: st.rt_colormask_own,
        rt_colormask: st.rt_colormask,
        blend: st.blend_enabled,
        rt_blend_own: st.rt_blend_own,
        rt_blend_mask: st.rt_blend_mask,
    }
}

/// What the back end was handed by one call, and what the V3D made of it.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `targets[..num_targets]`: (gpu, w, h, format).
    targets: Vec<Target>,
    /// `targets[..num_targets]`'s `out_shift`.
    shifts: Vec<u8>,
    color_mask: u8,
    /// The job state of a draw the V3D takes.
    job: Option<Job>,
    /// `state::refusal` / `state::unsupported`, or the job builder's reason.
    refused: Option<&'static str>,
    /// For a list whose draw buffer 0 is GL_NONE: `state::draw_buffer_order`'s
    /// draw (the job's RTs in draw-buffer order, RT n = draw buffer n), its
    /// targets and the job state built from it.
    ordered: Option<(Vec<Target>, Result<Job, &'static str>)>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

fn targets_of(d: &GlesDraw) -> Vec<Target> {
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    d.targets[..n].iter().map(|t| (t.gpu, t.w, t.h, t.format)).collect()
}

/// Records each draw; nothing is rasterized.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    let draws = d.index_count != 0;
    let refused = state::refusal(d).or_else(|| state::unsupported(d)).or_else(|| {
        if draws {
            state::job_state(d).err()
        } else {
            None
        }
    });
    let job = if draws && refused.is_none() { state::job_state(d).ok().map(|st| job_of(&st)) } else { None };
    let ordered = state::draw_buffer_order(d).map(|o| (targets_of(&o), state::job_state(&o).map(|st| job_of(&st))));
    SEEN.lock().unwrap().push(Seen {
        draws,
        targets: targets_of(d),
        shifts: d.targets[..n].iter().map(|t| t.out_shift).collect(),
        color_mask: d.color_mask,
        job,
        refused,
        ordered,
    });
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-v3d-int-rg-drawbuffers".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
};

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glColorMask(1, 1, 1, 1);
        glDisable(GL_BLEND);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/* ---- the twelve formats -------------------------------------------------- */

/// One of the twelve R and RG integer formats.
#[derive(Clone, Copy)]
struct Row {
    name: &'static str,
    ifmt: GLenum,
    channels: u8,
    signed: bool,
    /// The format's own surface (the renderbuffer's).
    surf: u8,
}

const fn row(name: &'static str, ifmt: GLenum, channels: u8, signed: bool, surf: u8) -> Row {
    Row { name, ifmt, channels, signed, surf }
}

const ROWS: [Row; 12] = [
    row("R8I", GL_R8I, 1, true, GLES_SURF_R8I),
    row("R8UI", GL_R8UI, 1, false, GLES_SURF_R8UI),
    row("RG8I", GL_RG8I, 2, true, GLES_SURF_RG8I),
    row("RG8UI", GL_RG8UI, 2, false, GLES_SURF_RG8UI),
    row("R16I", GL_R16I, 1, true, GLES_SURF_R16I),
    row("R16UI", GL_R16UI, 1, false, GLES_SURF_R16UI),
    row("RG16I", GL_RG16I, 2, true, GLES_SURF_RG16I),
    row("RG16UI", GL_RG16UI, 2, false, GLES_SURF_RG16UI),
    row("R32I", GL_R32I, 1, true, GLES_SURF_R32I),
    row("R32UI", GL_R32UI, 1, false, GLES_SURF_R32UI),
    row("RG32I", GL_RG32I, 2, true, GLES_SURF_RG32I),
    row("RG32UI", GL_RG32UI, 2, false, GLES_SURF_RG32UI),
];

impl Row {
    fn ty(&self) -> &'static str {
        if self.signed {
            "ivec4"
        } else {
            "uvec4"
        }
    }
}

/* ---- attachments, a program, a draw ------------------------------------- */

/// A bound framebuffer and what was attached to it; dropped, it unbinds and
/// deletes them.
struct Fbo {
    fb: GLuint,
    tex: Vec<GLuint>,
    rbs: Vec<GLuint>,
    /// Width of the attached level (the read-back's size).
    w: GLsizei,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteTextures(self.tex.len() as GLsizei, self.tex.as_ptr());
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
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

/// Make `fs` (with the trivial vertex shader) current.
fn program(fs: &str) {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(GL_FRAGMENT_SHADER, fs);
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

/// Draw one triangle; what the back end was handed (None: no draw reached it)
/// and the GL error the call left.
fn draw() -> (Option<Seen>, GLenum) {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    SEEN.lock().unwrap().clear();
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    let e = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    (s.into_iter().rev().find(|s| s.draws), e)
}

/// A texture of format `r` (TEXTURE_2D, 8x8) at `att`.
fn attach_tex(f: &mut Fbo, ifmt: GLenum, att: GLenum) {
    let mut name = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexStorage2D(GL_TEXTURE_2D, 1, ifmt, 8, 8);
        glFramebufferTexture2D(GL_FRAMEBUFFER, att, GL_TEXTURE_2D, name, 0);
    }
    f.tex.push(name);
    assert_eq!(err(), GL_NO_ERROR, "attach {ifmt:#x} at {att:#x}");
}

fn fbo_empty() -> Fbo {
    let mut fb = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    Fbo { fb, tex: vec![], rbs: vec![], w: 8 }
}

fn draw_buffers(list: &[GLenum]) {
    // SAFETY: the list outlives the call.
    unsafe { glDrawBuffers(list.len() as GLsizei, list.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR, "glDrawBuffers {list:x?}");
}

fn own_mask(r: &Row) -> u8 {
    (1u8 << r.channels) - 1
}

fn val(r: &Row) -> &'static str {
    if r.signed {
        "ivec4(1, -2, 3, -4)"
    } else {
        "uvec4(1u, 2u, 3u, 4u)"
    }
}

/// Outputs at the given locations: (location, type, value).
fn program_outs(outs: &[(u32, &str, &str)]) {
    let mut s = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    for (l, t, _) in outs {
        s += &format!("layout(location = {l}) out highp {t} o{l};\n");
    }
    s += "void main() {\n";
    for (l, _, v) in outs {
        s += &format!("o{l} = {v};\n");
    }
    s += "}\n";
    program(&s);
}

const NONE: GLenum = GL_NONE;
const A0: GLenum = GL_COLOR_ATTACHMENT0;
const A2: GLenum = GL_COLOR_ATTACHMENT0 + 2;
const A3: GLenum = GL_COLOR_ATTACHMENT0 + 3;
const RGBA8_VAL: &str = "vec4(0.25, 0.5, 0.75, 1.0)";

/// R8I, RG16UI and RG32I: one of each size, both signs, one and two channels.
const SUBSET: [Row; 3] = [ROWS[0], ROWS[7], ROWS[10]];

/// The V3D's named refusal of a draw whose draw buffer 0 is GL_NONE
/// (src/v3d/state.rs `unsupported`, review R-09).
const LEADING_NONE: &str = "draw buffer 0 is GL_NONE while a later draw buffer is written";

/// Why the "is drawn" cases of a list starting with GL_NONE are ignored.
const LEADING_NONE_DEFECT: &str = "defect: the V3D refuses a draw whose glDrawBuffers list starts with GL_NONE \
     (src/v3d/state.rs unsupported, review R-09): state::draw_buffer_order puts the job's RTs in draw-buffer \
     order, but src/v3d/backend.rs draw_call does not apply it yet";

/// A draw the V3D takes: no GL error, no refusal, a job state.
fn taken(what: &str, seen: Option<Seen>, e: GLenum) -> (Seen, Job) {
    assert_eq!(e, GL_NO_ERROR, "{what}");
    let s = seen.unwrap_or_else(|| panic!("{what}: the back end saw no draw"));
    assert_eq!(s.refused, None, "{what}");
    let j = s.job.unwrap_or_else(|| panic!("{what}: no job state"));
    (s, j)
}

/// A draw whose list starts with GL_NONE, at the tip: the GL core hands it
/// with the first written attachment as target 0 (`out_shift` the gap), the
/// V3D refuses it by name, and `state::draw_buffer_order` gives the draw the
/// back end is to make of it. Returns the draw, the reordered targets and
/// the reordered draw's job state.
fn refused_by_name(what: &str, seen: Option<Seen>, e: GLenum) -> (Seen, Vec<Target>, Job) {
    assert_eq!(e, GL_NO_ERROR, "{what}");
    let s = seen.unwrap_or_else(|| panic!("{what}: the back end saw no draw"));
    assert_eq!(s.refused, Some(LEADING_NONE), "{what}");
    let (t, j) = s.ordered.clone().unwrap_or_else(|| panic!("{what}: no draw-buffer order"));
    let j = j.unwrap_or_else(|e| panic!("{what}: the reordered draw has no job state: {e}"));
    (s, t, j)
}

/// `t` is the wide (four-channel) integer store of `r`, with memory.
fn is_wide_of(r: &Row, t: Target, what: &str) {
    assert_ne!(t.0, 0, "{what}: a store");
    let l = backend::gles_surf_int_layout(t.3).unwrap_or_else(|| panic!("{what}: not an integer surface"));
    let want = backend::gles_surf_int_layout(r.surf).unwrap();
    assert_eq!((l.bits, l.signed, l.channels), (want.bits, want.signed, 4), "{what}: {}", gles_surf_name(t.3));
    assert_eq!((t.1, t.2), (8, 8), "{what}: the attached level's size");
}

/// The int texture alone at attachment `at` (2 or 3) behind GL_NONE gaps, as
/// the GL core hands it and as the back end is to draw it (RT `at`).
fn check_alone(r: &Row, at: usize, app: u8, what: &str, seen: Option<Seen>, e: GLenum) -> Seen {
    let (s, t, j) = refused_by_name(what, seen, e);
    assert_eq!(s.targets.len(), 1, "{what}: one target, the gaps before it dropped");
    assert_eq!(s.shifts[0] as usize, at, "{what}: out_shift");
    is_wide_of(r, s.targets[0], what);
    assert_eq!(s.color_mask, app & own_mask(r), "{what}: the application's mask AND the format's channels");
    assert_eq!(t.len(), at + 1, "{what}: RTs up to draw buffer {at}");
    for (k, rt) in t.iter().enumerate().take(at) {
        assert_eq!(rt.0, 0, "{what}: RT {k} has no colour buffer");
    }
    is_wide_of(r, t[at], what);
    for k in 1..GLES_MAX_TARGETS {
        let want = if k == at { u32::from(app & own_mask(r)) } else { 0 };
        assert_eq!(j.rt(k), want, "{what}: RT {k}'s mask ({j:?})");
    }
    assert!(!j.blend, "{what}");
    s
}

/// The int texture at 3 beside RGBA8 at 0, {ATTACHMENT0, NONE, NONE,
/// ATTACHMENT3}, with the application's mask `app`.
fn check_beside(r: &Row, app: u8, what: &str, seen: Option<Seen>, e: GLenum) -> Job {
    let (s, j) = taken(what, seen, e);
    assert_eq!(s.targets.len(), 4, "{what}: targets up to the highest draw buffer");
    assert!(s.shifts.iter().all(|&x| x == 0), "{what}: no shift ({:?})", s.shifts);
    assert_ne!(s.targets[0].0, 0, "{what}");
    assert_eq!(s.targets[0].3, GLES_SURF_RGBA8888, "{what}: RT 0 is RGBA8 ({})", gles_surf_name(s.targets[0].3));
    assert_eq!(s.targets[1].0, 0, "{what}: gap 1 has no memory");
    assert_eq!(s.targets[2].0, 0, "{what}: gap 2 has no memory");
    is_wide_of(r, s.targets[3], what);
    assert_eq!(j.rt(0), u32::from(app), "{what}: RT 0 the application's mask ({j:?})");
    assert!(j.rt_colormask_own, "{what}: a mask of its own per RT");
    assert_eq!((j.rt(1), j.rt(2)), (0, 0), "{what}: the gaps write nothing ({j:?})");
    assert_eq!(j.rt(3), u32::from(app & own_mask(r)), "{what}: RT 3 the format's channels ({j:?})");
    j
}

fn color_mask(m: u8) {
    // SAFETY: plain GL call.
    unsafe { glColorMask(m & 1, (m >> 1) & 1, (m >> 2) & 1, (m >> 3) & 1) };
}

/// Partial application masks: R,B,A; G alone; R,G; B,A (nothing of an R/RG
/// format).
const PARTIAL: [u8; 4] = [0b1101, 0b0010, 0b0011, 0b1100];

/// Case 1, all twelve: the texture only at ATTACHMENT2, {NONE, NONE,
/// ATTACHMENT2}. Complete; the GL core hands the wide store with the
/// format's channels; the RT the back end uses (RT 2 by draw-buffer order)
/// writes those channels only and RT 0, 1 and 3 nothing. At the tip the
/// draw is refused by name (pinned here; the "is drawn" half is ignored).
#[test]
fn case1_alone_at_attachment_2_is_the_wide_store_with_the_format_mask() {
    let _g = context();
    for r in ROWS {
        let mut f = fbo_empty();
        attach_tex(&mut f, r.ifmt, A2);
        draw_buffers(&[NONE, NONE, A2]);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}", r.name);
        program_outs(&[(2, r.ty(), val(&r))]);
        let (seen, e) = draw();
        check_alone(&r, 2, 0xf, &format!("{} at attachment 2", r.name), seen, e);
    }
}

/// Case 1 drawn: no draw into {NONE, NONE, ATTACHMENT2} may be refused.
#[test]
#[ignore = "defect: the V3D refuses a draw whose glDrawBuffers list starts with GL_NONE (src/v3d/state.rs unsupported, review R-09): state::draw_buffer_order puts the job's RTs in draw-buffer order, but src/v3d/backend.rs draw_call does not apply it yet"]
fn case1_alone_at_attachment_2_is_drawn() {
    let _g = context();
    for r in ROWS {
        let mut f = fbo_empty();
        attach_tex(&mut f, r.ifmt, A2);
        draw_buffers(&[NONE, NONE, A2]);
        program_outs(&[(2, r.ty(), val(&r))]);
        let (seen, e) = draw();
        taken(&format!("{} at attachment 2 ({LEADING_NONE_DEFECT})", r.name), seen, e);
    }
}

/// Case 4 at attachment 2 alone, all twelve: a partial glColorMask ANDed
/// with the format's channels, at the GL core and at RT 2.
#[test]
fn case4_partial_mask_alone_at_attachment_2_is_anded_with_the_format_mask() {
    let _g = context();
    for r in ROWS {
        let mut f = fbo_empty();
        attach_tex(&mut f, r.ifmt, A2);
        draw_buffers(&[NONE, NONE, A2]);
        program_outs(&[(2, r.ty(), val(&r))]);
        for m in PARTIAL {
            color_mask(m);
            let (seen, e) = draw();
            check_alone(&r, 2, m, &format!("{} at attachment 2, glColorMask {m:#06b}", r.name), seen, e);
        }
        color_mask(0xf);
    }
}

/// Case 2: the int texture at ATTACHMENT3 beside an RGBA8 texture at
/// ATTACHMENT0, {ATTACHMENT0, NONE, NONE, ATTACHMENT3}: drawn, RT 0 RGBA8
/// with four channels, RT 3 the wide store with the format's channels, the
/// gaps nothing.
#[test]
fn case2_attachment_3_beside_rgba8_at_0_each_rt_its_own_mask_and_format() {
    let _g = context();
    for r in SUBSET {
        let mut f = fbo_empty();
        attach_tex(&mut f, GL_RGBA8, A0);
        attach_tex(&mut f, r.ifmt, A3);
        draw_buffers(&[A0, NONE, NONE, A3]);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}", r.name);
        program_outs(&[(0, "vec4", RGBA8_VAL), (3, r.ty(), val(&r))]);
        let (seen, e) = draw();
        let j = check_beside(&r, 0xf, &format!("{} at attachment 3 beside RGBA8 at 0", r.name), seen, e);
        assert!(!j.blend, "{}", r.name);
    }
}

/// Case 3: glDrawBuffers changing between draws on one FBO (RGBA8 at 0, the
/// int texture at 3): the targets, formats and masks follow each draw's list.
#[test]
fn case3_draw_buffers_changing_between_draws_move_format_and_mask() {
    let _g = context();
    for r in SUBSET {
        let mut f = fbo_empty();
        attach_tex(&mut f, GL_RGBA8, A0);
        attach_tex(&mut f, r.ifmt, A3);
        let both = [(0, "vec4", RGBA8_VAL), (3, r.ty(), val(&r))];
        program_outs(&both);

        // a. both, with gaps
        draw_buffers(&[A0, NONE, NONE, A3]);
        let (seen, e) = draw();
        check_beside(&r, 0xf, &format!("{} step a: both", r.name), seen, e);

        // b. the RGBA8 texture alone: no integer target, no format mask left
        draw_buffers(&[A0]);
        let (seen, e) = draw();
        let what = format!("{} step b: RGBA8 alone", r.name);
        let (s, j) = taken(&what, seen, e);
        assert_eq!(s.targets.len(), 1, "{what}");
        assert_eq!(s.targets[0].3, GLES_SURF_RGBA8888, "{what}: {}", gles_surf_name(s.targets[0].3));
        assert_eq!(s.color_mask, 0xf, "{what}: the integer target's mask does not stay");
        assert_eq!((j.colormask, j.rt_colormask_own), (0xf, false), "{what}: one target, one mask ({j:?})");

        // c. the int texture alone behind three gaps (refused by name at the tip)
        draw_buffers(&[NONE, NONE, NONE, A3]);
        let (seen, e) = draw();
        check_alone(&r, 3, 0xf, &format!("{} step c: int alone at 3", r.name), seen, e);

        // d. both again: the per-RT masks come back
        draw_buffers(&[A0, NONE, NONE, A3]);
        let (seen, e) = draw();
        check_beside(&r, 0xf, &format!("{} step d: both again", r.name), seen, e);

        // e. RGBA8 at 0 with the int texture left out of the list
        draw_buffers(&[A0, NONE, NONE, NONE]);
        let (seen, e) = draw();
        let what = format!("{} step e: {{A0, NONE, NONE, NONE}}", r.name);
        let (s, j) = taken(&what, seen, e);
        assert_eq!(s.targets[0].3, GLES_SURF_RGBA8888, "{what}");
        assert!(s.targets[1..].iter().all(|t| t.0 == 0), "{what}: nothing past RT 0 has memory ({:?})", s.targets);
        assert_eq!(j.rt(0), 0xf, "{what}");
        for k in 1..s.targets.len() {
            assert_eq!(j.rt(k), 0, "{what}: RT {k} writes nothing ({j:?})");
        }
    }
}

/// Case 3 drawn: the step with the int texture alone behind gaps may not be
/// refused.
#[test]
#[ignore = "defect: the V3D refuses a draw whose glDrawBuffers list starts with GL_NONE (src/v3d/state.rs unsupported, review R-09): state::draw_buffer_order puts the job's RTs in draw-buffer order, but src/v3d/backend.rs draw_call does not apply it yet"]
fn case3_int_alone_behind_gaps_between_other_draws_is_drawn() {
    let _g = context();
    for r in SUBSET {
        let mut f = fbo_empty();
        attach_tex(&mut f, GL_RGBA8, A0);
        attach_tex(&mut f, r.ifmt, A3);
        program_outs(&[(0, "vec4", RGBA8_VAL), (3, r.ty(), val(&r))]);
        draw_buffers(&[A0, NONE, NONE, A3]);
        let _ = draw();
        draw_buffers(&[NONE, NONE, NONE, A3]);
        let (seen, e) = draw();
        taken(&format!("{} int alone at 3 ({LEADING_NONE_DEFECT})", r.name), seen, e);
    }
}

/// Case 4 beside RGBA8: a partial glColorMask (ES 3.0 has no glColorMaski)
/// is RT 0's as given and RT 3's ANDed with the format's channels.
#[test]
fn case4_partial_mask_beside_rgba8_is_anded_per_target() {
    let _g = context();
    for r in SUBSET {
        let mut f = fbo_empty();
        attach_tex(&mut f, GL_RGBA8, A0);
        attach_tex(&mut f, r.ifmt, A3);
        draw_buffers(&[A0, NONE, NONE, A3]);
        program_outs(&[(0, "vec4", RGBA8_VAL), (3, r.ty(), val(&r))]);
        for m in PARTIAL {
            color_mask(m);
            let (seen, e) = draw();
            check_beside(&r, m, &format!("{} at 3 beside RGBA8, glColorMask {m:#06b}", r.name), seen, e);
        }
        color_mask(0xf);
    }
}

/// Under GL_BLEND (default ONE, ZERO), at the tip: beside RGBA8 the draw is
/// taken with blending for RT 0 only (per-RT BLEND_ENABLES, item
/// v3d-per-rt-blend-enable, merged), the masks as without blending; alone
/// behind gaps it is still refused, by the GL_NONE-first name, not by blend.
/// A later blend change may move these answers: then update this test.
#[test]
fn blend_beside_rgba8_blends_rt0_only_and_alone_is_refused_by_name() {
    let _g = context();
    for r in SUBSET {
        let mut f = fbo_empty();
        attach_tex(&mut f, GL_RGBA8, A0);
        attach_tex(&mut f, r.ifmt, A3);
        program_outs(&[(0, "vec4", RGBA8_VAL), (3, r.ty(), val(&r))]);
        // SAFETY: plain GL call.
        unsafe { glEnable(GL_BLEND) };
        for m in [0xf, 0b1101] {
            color_mask(m);
            draw_buffers(&[A0, NONE, NONE, A3]);
            let (seen, e) = draw();
            let what = format!("{} at 3 beside RGBA8, GL_BLEND, glColorMask {m:#06b}", r.name);
            let j = check_beside(&r, m, &what, seen, e);
            assert_eq!((j.blend, j.rt_blend_own, j.rt_blend_mask), (true, true, 0b0001), "{what}: {j:?}");
        }
        color_mask(0xf);
        draw_buffers(&[NONE, NONE, NONE, A3]);
        let (seen, e) = draw();
        let what = format!("{} alone at 3, GL_BLEND", r.name);
        assert_eq!(e, GL_NO_ERROR, "{what}");
        let s = seen.unwrap_or_else(|| panic!("{what}: the back end saw no draw"));
        assert_eq!(s.refused, Some(LEADING_NONE), "{what}");
        // SAFETY: plain GL call.
        unsafe { glDisable(GL_BLEND) };
    }
}
