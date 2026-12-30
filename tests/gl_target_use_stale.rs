// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Storage no kick has used does not look busy because the object's old
//! storage was.
//!
//! - A GL_R8 texture held narrow moves to RGBA8 storage when it is attached
//!   to a framebuffer (`texture::widen_for_render`, a copy on the CPU). A kick
//!   that sampled the narrow texels does not use the new storage: the first
//!   render into it on a back end with B,G,R,A targets, a glTexSubImage2D and
//!   a glTexImage2D neither wait nor move it. A draw that uses it does count.
//! - A renderbuffer given new storage under a pending render keeps its
//!   render-into mark (`framebuffer::RB_TARGET_USE`). Only the texel hooks'
//!   binding carries that mark, and every reader finishes the GPU first, so a
//!   read of the new storage waits as often as one of a new renderbuffer.
//! - The old storage of either goes to the OSAL's deferred free: it is not
//!   handed out again while a kick reads or writes it.
//!
//! The stand-in OSAL and back end are those of
//! tests/gl_texture_respec_busy.rs: a kick reads the textures of its draws,
//! and writes its targets, only when it completes. The tests of `mod vivante`
//! run on the Vivante back end itself: its storage is widened by
//! `widen_owned`, and its `read_texels` hook is the one that asks for the
//! renderbuffer's mark.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_target_use_stale
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_target_use_stale
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{gles_texfmt_bit, GlesDraw, GlesHeap, YakoglBackend, GLES_TEXFMT_R8, TEST_EXTRA_SAMPLED};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the model: allocations, waits, and what each kick read and wrote ----- */

/// What a render leaves in every byte of its target.
const RENDERED: u8 = 0xee;

/// A draw's memory: the storage it samples and the texture it renders into
/// (address, bytes), when it has them.
#[derive(Clone, Copy)]
struct Use {
    sampled: Option<(u64, usize)>,
    target: Option<(u64, usize)>,
}

#[derive(Default)]
struct Model {
    allocs: u32,
    /// Allocations served from a freed storage.
    reused: u32,
    /// Freed storages, `(size, address, kick)`: reusable once kick `kick`
    /// (the one being recorded at the free) has completed.
    freed: Vec<(usize, u64, u32)>,
    /// Calls that waited for a kick (`wait_kick`, `finish`).
    waits: u32,
    submitted: u32,
    completed: u32,
    recording: bool,
    open: Vec<Use>,
    in_flight: Vec<Vec<Use>>,
    /// The bytes each sampling draw read, in order.
    read: Vec<Vec<u8>>,
}

impl Model {
    fn complete_one(&mut self) {
        for u in self.in_flight.remove(0) {
            // SAFETY: host test: a GPU address is the CPU address of a storage
            // that is never released, only reused once the kicks that may use
            // it are done (m_gpu_free); the sizes are the storage's or less.
            unsafe {
                if let Some((gpu, n)) = u.sampled {
                    self.read.push(core::slice::from_raw_parts(gpu as *const u8, n).to_vec());
                }
                if let Some((gpu, n)) = u.target {
                    core::ptr::write_bytes(gpu as *mut u8, RENDERED, n);
                }
            }
        }
        self.completed += 1;
    }

    fn submit(&mut self) {
        if self.recording {
            self.in_flight.push(core::mem::take(&mut self.open));
            self.submitted += 1;
            self.recording = false;
        }
    }

    fn complete_to(&mut self, kick: u32) {
        while self.completed < kick.min(self.submitted) {
            self.complete_one();
        }
    }
}

static MODEL: Mutex<Option<Model>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Model) -> R) -> R {
    f(MODEL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Model::default))
}

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let reuse = with(|m| {
        m.allocs += 1;
        let done = m.completed;
        let at = m.freed.iter().position(|&(s, _, k)| s == size && k <= done)?;
        m.reused += 1;
        Some(m.freed.swap_remove(at).1 as *mut u8)
    });
    let p = reuse.unwrap_or_else(|| Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut u8);
    core::ptr::write_bytes(p, 0, size);
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    let m_ = &*mem;
    if !m_.impl_.is_null() {
        with(|m| {
            let kick = m.submitted + 1; /* the kick being recorded */
            m.freed.push((m_.size, m_.gpu, kick));
        });
    }
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let sampled = (d.num_textures != 0).then(|| (d.textures[0].base_gpu, d.textures[0].bytes as usize));
    /* the window is SURFACE x SURFACE; the tests' texture targets are not */
    let target = (d.target_w != SURFACE).then_some((d.target_gpu, d.target_w as usize * d.target_h as usize * 4));
    with(|m| {
        m.open.push(Use { sampled, target });
        m.recording = true;
    });
    0
}
unsafe extern "C" fn b_flush() -> i32 {
    with(|m| {
        m.submit();
        m.complete_to(m.submitted.saturating_sub(1));
    });
    0
}
unsafe extern "C" fn b_finish() -> i32 {
    with(|m| {
        m.waits += 1;
        m.submit();
        m.complete_to(m.submitted);
    });
    0
}
unsafe extern "C" fn b_wait_kick(kick: u32) -> i32 {
    with(|m| {
        m.waits += 1;
        m.complete_to(kick);
    });
    0
}
unsafe extern "C" fn b_kick_id() -> u32 {
    with(|m| m.submitted + 1)
}
unsafe extern "C" fn b_kick_pending(id: u32) -> bool {
    with(|m| id != 0 && id > m.completed && (id <= m.submitted || (id == m.submitted + 1 && m.recording)))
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

const TABLE: YakoglBackend = YakoglBackend {
    name: c"gl-target-use-stale".as_ptr() as *const c_char,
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
    flush: Some(b_flush),
    finish: Some(b_finish),
    finish_previous: None,
    kick_id: Some(b_kick_id),
    kick_pending: Some(b_kick_pending),
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: Some(b_wait_kick),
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
    max_index_size: 0,
};

static BACKEND: YakoglBackend = TABLE;
/// The same with B,G,R,A render targets (`texture::take_pe_order`).
static BACKEND_BGRA: YakoglBackend = YakoglBackend { rt_rgba8888_is_bgra: true, ..TABLE };

static LOCK: Mutex<()> = Mutex::new(());
const SURFACE: u32 = 8;

/// A context of the test's own on `table`; the tests run one at a time.
struct Ctx {
    ctx: *mut GlContext,
    _lock: MutexGuard<'static, ()>,
}

fn context(table: &'static YakoglBackend) -> Ctx {
    let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    with(|m| *m = Model::default());
    /* the GC7000's sampler is not told the narrow class */
    TEST_EXTRA_SAMPLED.store(gles_texfmt_bit(GLES_TEXFMT_R8), Relaxed);
    // SAFETY: the tables are statics; the lock serialises the tests.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = table;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        gl_context_create(SURFACE, SURFACE)
    };
    assert!(!ctx.is_null());
    Ctx { ctx, _lock: lock }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        // SAFETY: the context made in `context`.
        unsafe {
            glFinish();
            gl_context_destroy(self.ctx);
        }
        TEST_EXTRA_SAMPLED.store(0, Relaxed);
    }
}

const VS: &str = "attribute vec3 a;\nvoid main() { gl_Position = vec4(a, 1.0); }\n";
const FS_2D: &str =
    "precision mediump float;\nuniform sampler2D t;\nvoid main() { gl_FragColor = texture2D(t, vec2(0.5)); }\n";
const FS_PLAIN: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";

fn program(fs: &str) -> GLuint {
    let shader = |kind: GLenum, text: &str| -> GLuint {
        let text = CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(kind);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{text:?} did not compile");
            s
        }
    };
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        p
    }
}

/* ---- the scene ------------------------------------------------------------ */

/// The images' side; none has the window's size.
const SIDE: u32 = 16;
const TEXELS: usize = (SIDE * SIDE) as usize;

/// A vertex buffer, a framebuffer and the two programs.
struct Scene {
    sample: GLuint,
    plain: GLuint,
    fb: GLuint,
}

impl Scene {
    fn new() -> Self {
        let mut s = Scene { sample: program(FS_2D), plain: program(FS_PLAIN), fb: 0 };
        let mut vbo: GLuint = 0;
        // SAFETY: plain GL calls; room for one name each, 36 bytes of data.
        unsafe {
            glGenBuffers(1, &mut vbo);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(GL_ARRAY_BUFFER, 36, [0f32; 9].as_ptr() as *const c_void, GL_STATIC_DRAW);
            glVertexAttribPointer(0, 3, GL_FLOAT, GL_FALSE_B, 12, core::ptr::null());
            glEnableVertexAttribArray(0);
            glGenFramebuffers(1, &mut s.fb);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        }
        no_error("the scene");
        s
    }

    /// A draw to the window that samples the bound texture.
    fn sample(&self) {
        self.draw(0, self.sample);
    }

    /// A draw into whatever the framebuffer object has attached.
    fn render(&self) {
        self.draw(self.fb, self.plain);
    }

    fn draw(&self, fb: GLuint, program: GLuint) {
        // SAFETY: plain GL calls; the array reads the vertex buffer.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glUseProgram(program);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        no_error("the draw");
    }

    /// Texture `tex` becomes the framebuffer object's colour attachment.
    fn attach(&self, tex: GLuint) {
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, self.fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        no_error("the attachment");
    }

    /// A new bound renderbuffer with storage, the framebuffer object's
    /// colour attachment.
    fn renderbuffer(&self) {
        let mut rb: GLuint = 0;
        // SAFETY: plain GL calls; room for one name.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            rb_storage();
            glBindFramebuffer(GL_FRAMEBUFFER, self.fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        no_error("the renderbuffer");
    }

    /// glReadPixels of the framebuffer object.
    fn read(&self) -> Vec<u8> {
        let mut px = vec![0x55u8; TEXELS * 4];
        let side = SIDE as GLsizei;
        // SAFETY: `px` holds the image.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, self.fb);
            glReadPixels(0, 0, side, side, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        no_error("glReadPixels");
        px
    }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}");
}

/// Storage for the bound renderbuffer.
fn rb_storage() {
    // SAFETY: a plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIDE as GLsizei, SIDE as GLsizei) };
    no_error("glRenderbufferStorage");
}

/// The bound texture's level 0: GL_R8, every texel `value`.
fn r8_image(value: u8) {
    let (data, side) = (vec![value; TEXELS], SIDE as GLsizei);
    let p = data.as_ptr() as *const c_void;
    // SAFETY: `p` holds the image.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_R8 as GLint, side, side, 0, GL_RED, GL_UNSIGNED_BYTE, p) };
    no_error("glTexImage2D");
}

/// Every texel of the bound texture becomes `value`.
fn r8_sub_image(value: u8) {
    let (data, side) = (vec![value; TEXELS], SIDE as GLsizei);
    let p = data.as_ptr() as *const c_void;
    // SAFETY: `p` holds the image.
    unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, side, side, GL_RED, GL_UNSIGNED_BYTE, p) };
    no_error("glTexSubImage2D");
}

/// A new bound GL_R8 texture of `value`.
fn r8_texture(value: u8) -> GLuint {
    let mut tex: GLuint = 0;
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    r8_image(value);
    tex
}

/// GL_R8 texels of `value` as the RGBA8 store holds them.
fn wide(value: u8) -> Vec<u8> {
    [value, 0, 0, 0xff].repeat(TEXELS)
}

fn flush() {
    // SAFETY: plain GL call: one kick stays in flight.
    unsafe { glFlush() };
}

/// Wait for every kick and give what each draw sampled.
fn finish() -> Vec<Vec<u8>> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    with(|m| core::mem::take(&mut m.read))
}

/// `(gpu_alloc calls, waits)` that `f` makes.
fn cost(f: impl FnOnce()) -> (u32, u32) {
    let before = with(|m| (m.allocs, m.waits));
    f();
    with(|m| (m.allocs - before.0, m.waits - before.1))
}

/* ---- a GL_R8 texture that becomes a render target -------------------------- */

/// A GL_R8 texture of 1s, sampled by a kick that is pending (`submitted`, or
/// the open frame), then attached: the texels move without a wait.
fn sampled_then_attached(s: &Scene, submitted: bool) -> GLuint {
    let tex = r8_texture(1);
    s.sample();
    if submitted {
        flush();
    }
    assert_eq!(cost(|| s.attach(tex)), (1, 0), "submitted {submitted}: moved to RGBA8 storage, no wait");
    tex
}

/// The pending draw read the narrow texels of its time.
fn first_draw_read_ones(read: &[Vec<u8>], what: &str) {
    assert!(read[0][..TEXELS] == vec![1; TEXELS], "{what}: the draw before the move");
}

/// On B,G,R,A targets the first render converts the CPU's texels: they are
/// in the new storage, which no kick reads.
#[test]
fn the_first_render_into_a_widened_texture_does_not_wait() {
    for submitted in [false, true] {
        let _c = context(&BACKEND_BGRA);
        let s = Scene::new();
        sampled_then_attached(&s, submitted);
        /* the program's first draw allocates blocks of its own */
        assert_eq!(cost(|| s.render()).1, 0, "submitted {submitted}: waits");
        s.sample();
        let read = finish();
        first_draw_read_ones(&read, "render");
        assert!(read[1][..TEXELS * 4] == vec![RENDERED; TEXELS * 4], "the render is in the new storage");
    }
}

#[test]
fn a_sub_image_into_a_widened_texture_does_not_wait() {
    for submitted in [false, true] {
        let _c = context(&BACKEND);
        let s = Scene::new();
        sampled_then_attached(&s, submitted);
        assert_eq!(cost(|| r8_sub_image(9)), (0, 0), "submitted {submitted}: (allocations, waits)");
        s.sample();
        let read = finish();
        first_draw_read_ones(&read, "sub-image");
        assert!(read[1][..TEXELS * 4] == wide(9), "the second draw reads the new texels");
    }
}

#[test]
fn a_widened_texture_specified_again_keeps_its_unused_storage() {
    for submitted in [false, true] {
        let _c = context(&BACKEND);
        let s = Scene::new();
        sampled_then_attached(&s, submitted);
        assert_eq!(cost(|| r8_image(9)), (0, 0), "submitted {submitted}: (allocations, waits)");
        s.sample();
        let read = finish();
        first_draw_read_ones(&read, "image");
        assert!(read[1][..TEXELS * 4] == wide(9), "the second draw reads the new texels");
    }
}

/// A draw that samples or renders into the new storage makes it busy.
#[test]
fn a_use_of_the_widened_storage_is_waited_for() {
    for rendered in [false, true] {
        let _c = context(&BACKEND);
        let s = Scene::new();
        sampled_then_attached(&s, true);
        if rendered {
            s.render();
        } else {
            s.sample();
        }
        assert_eq!(cost(|| r8_sub_image(9)), (0, 1), "rendered {rendered}: (allocations, waits)");
        s.sample();
        let read = finish();
        first_draw_read_ones(&read, "use");
        if !rendered {
            assert!(read[1][..TEXELS * 4] == wide(1), "the draw reads the texels of its time");
        }
        assert!(read.last().unwrap()[..TEXELS * 4] == wide(9), "rendered {rendered}: the sub-image lands last");
    }
}

/// The narrow storage is not handed out again while a kick samples it, and
/// is once the kick is done.
#[test]
fn the_narrow_storage_is_left_alone_while_a_kick_reads_it() {
    let _c = context(&BACKEND);
    let s = Scene::new();
    let mut reused_narrow = false;
    let mut old: Vec<u64> = Vec::new();
    for f in 1..8u8 {
        let tex = r8_texture(f);
        s.sample();
        let before = with(|m| m.freed.len());
        s.attach(tex);
        let narrow = with(|m| m.freed[before..].iter().map(|x| x.1).collect::<Vec<_>>());
        assert_eq!(narrow.len(), 1, "frame {f}: the attachment frees the narrow storage");
        reused_narrow |= old.contains(&narrow[0]);
        old.push(narrow[0]);
        r8_sub_image(0x80 + f);
        flush();
    }
    assert!(reused_narrow, "narrow storage comes back once its kick is done");
    let read = finish();
    assert_eq!(read.len(), 7);
    for (r, f) in read.iter().zip(1..8u8) {
        assert!(r[..TEXELS] == vec![f; TEXELS], "draw {f} saw other texels than those of its time");
    }
}

/* ---- a renderbuffer given new storage --------------------------------------- */

/// glRenderbufferStorage under a pending render: neither it nor the next
/// draw waits, glReadPixels waits as it does for a renderbuffer no kick ever
/// rendered into, and the render lands in the old storage.
#[test]
fn new_renderbuffer_storage_waits_no_more_than_a_new_renderbuffer() {
    for submitted in [false, true] {
        for draw in [false, true] {
            let mut seen = Vec::new();
            for fresh in [false, true] {
                let _c = context(&BACKEND);
                let s = Scene::new();
                s.renderbuffer();
                s.render();
                if submitted {
                    flush();
                }
                let storage = cost(|| if fresh { s.renderbuffer() } else { rb_storage() });
                assert_eq!(storage, (1, 0), "submitted {submitted}, fresh {fresh}: new storage, no wait");
                if draw {
                    assert_eq!(cost(|| s.render()), (0, 0), "submitted {submitted}, fresh {fresh}: the draw");
                }
                let mut px = Vec::new();
                let read = cost(|| px = s.read());
                let want = if draw { RENDERED } else { 0 };
                assert!(px == vec![want; TEXELS * 4], "submitted {submitted}, fresh {fresh}, draw {draw}: pixels");
                seen.push(read);
            }
            assert_eq!(seen[0], seen[1], "submitted {submitted}, draw {draw}: glReadPixels (allocations, waits)");
        }
    }
}

/// The storage a kick renders into is not handed out again while it does: a
/// texture of the same size specified meanwhile keeps its texels.
#[test]
fn the_old_renderbuffer_storage_is_left_alone_while_a_kick_writes_it() {
    let _c = context(&BACKEND);
    let s = Scene::new();
    s.renderbuffer();
    let mut held: Vec<u64> = Vec::new();
    let mut reused = false;
    for f in 0..8 {
        let targets = |uses: &[Use]| uses.iter().filter_map(|u| u.target.map(|t| t.0)).collect::<Vec<_>>();
        let pending = with(|m| m.in_flight.iter().flat_map(|k| targets(k)).collect::<Vec<_>>());
        s.render();
        let gpu = with(|m| targets(&m.open)[0]);
        assert!(!pending.contains(&gpu), "frame {f}: storage a kick still renders into was handed out");
        reused |= held.contains(&gpu);
        held.push(gpu);
        flush();
        rb_storage();
    }
    assert!(reused, "storage comes back once its kick is done");
    assert!(s.read() == vec![0; TEXELS * 4], "no render of an old storage shows in the new one");
}

/* ---- the Vivante back end itself -------------------------------------------- */

/// The renderbuffer's mark is read by the GC7000's `read_texels` alone
/// (`vivante::storage::owned_write_pending`), of a renderbuffer whose layout
/// the back end owns.
#[cfg(feature = "gpu-vivante")]
mod vivante {
    use super::*;
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};

    /// (next address, submitted, completed, waits): a kick completes only
    /// when it is waited for.
    static GPU: Mutex<(u64, i64, i64, u32)> = Mutex::new((0x1000, 0, 0, 0));

    fn gpu<R>(f: impl FnOnce(&mut (u64, i64, i64, u32)) -> R) -> R {
        f(&mut GPU.lock().unwrap_or_else(|e| e.into_inner()))
    }

    unsafe extern "C" fn alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
        let at = gpu(|g| {
            let at = g.0;
            g.0 += (size as u64).div_ceil(4096) * 4096;
            heap + at
        });
        *out = OsalGpuMem { cpu, gpu: at, phys: at, size, impl_: cpu };
        0
    }
    unsafe extern "C" fn free(mem: *mut OsalGpuMem) -> i32 {
        *mem = OsalGpuMem::ZERO;
        0
    }
    unsafe extern "C" fn submit(_kick: *const c_void, _len: usize) -> i64 {
        gpu(|g| {
            g.1 += 1;
            g.1
        })
    }
    unsafe extern "C" fn wait(fence: i64, _timeout_us: i64) -> i32 {
        gpu(|g| {
            g.3 += 1;
            g.2 = g.2.max(fence.min(g.1));
        });
        0
    }
    unsafe extern "C" fn completed() -> i64 {
        gpu(|g| g.2)
    }
    unsafe extern "C" fn query(what: u32, out: *mut c_void, n: usize) -> i32 {
        let known = (what == OSAL_QUERY_GC_FRAME_OPEN && n == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS;
        if known {
            0
        } else {
            -22
        }
    }

    static GC_OSAL: OsalOps = OsalOps {
        gpu_alloc: Some(alloc),
        gpu_free: Some(free),
        submit: Some(submit),
        wait: Some(wait),
        completed: Some(completed),
        query: Some(query),
        ..OSAL
    };

    /// Run `case` on a fresh context of the back end `table`.
    fn on_gc7000<R>(table: &'static YakoglBackend, case: impl FnOnce(&Scene) -> R) -> R {
        // SAFETY: the tables are statics; the caller holds the tests' lock.
        let ctx = unsafe {
            osal_set_ops(&GC_OSAL);
            yakogl::backend::g_backend = table;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(gc_init(), 0, "gc_init");
            gl_context_create(64, 64)
        };
        assert!(!ctx.is_null());
        let r = case(&Scene::new());
        // SAFETY: the context made above.
        unsafe {
            gl_context_destroy(ctx);
            gc_shutdown();
        }
        r
    }

    /// The waits of a glReadPixels after a render into a renderbuffer is
    /// submitted and pending, and the renderbuffer gets new storage
    /// (`fresh`: another renderbuffer takes its place).
    fn waits_of_a_read(fresh: bool) -> u32 {
        on_gc7000(&yakogl_backend_vivante, |s| {
            s.renderbuffer();
            s.render();
            flush();
            assert!(gpu(|g| g.1 > g.2), "the render is submitted and pending");
            let before = gpu(|g| g.3);
            if fresh {
                s.renderbuffer();
            } else {
                rb_storage();
            }
            assert_eq!(gpu(|g| g.3), before, "fresh {fresh}: new storage without a wait");
            s.read();
            gpu(|g| g.3) - before
        })
    }

    #[test]
    fn the_gc7000_reads_new_renderbuffer_storage_as_a_new_renderbuffers() {
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (kept, fresh) = (waits_of_a_read(false), waits_of_a_read(true));
        assert!(fresh > 0, "glReadPixels waits for the GPU's work");
        assert_eq!(kept, fresh, "waits of glReadPixels");
    }

    /// Storage the back end lays out is widened by `widen_owned`, whose
    /// allocation ends the use. No GC7000 texture is held narrow, so the
    /// table is its own without the level alignment that rules it out
    /// (tests/gc_tiled_storage_widen.rs).
    #[test]
    fn a_widened_owned_texture_is_written_and_rendered_without_a_wait() {
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        TEST_EXTRA_SAMPLED.store(gles_texfmt_bit(GLES_TEXFMT_R8), Relaxed);
        // SAFETY: a plain copy of the table, whose fields are all Copy.
        let mut table = unsafe { core::ptr::read(&yakogl_backend_vivante) };
        table.mip_level_align = 0;
        let table: &'static YakoglBackend = Box::leak(Box::new(table));
        for render in [false, true] {
            on_gc7000(table, |s| {
                let tex = r8_texture(1);
                let c = yakogl::gl::context::current().unwrap();
                let slot = yakogl::gl::names::slot_of(c, yakogl::gl::names::Kind::Texture, tex).unwrap();
                let narrow = |c: &GlContext| c.texture_object(slot).unwrap().texfmt == GLES_TEXFMT_R8;
                assert!(narrow(c), "held narrow");
                s.sample();
                flush();
                assert!(gpu(|g| g.1 > g.2), "the sampling kick is submitted and pending");
                let before = gpu(|g| g.3);
                s.attach(tex);
                assert!(!narrow(yakogl::gl::context::current().unwrap()), "moved to RGBA8 storage");
                if render {
                    s.render();
                } else {
                    r8_sub_image(9);
                }
                assert_eq!(gpu(|g| g.3), before, "render {render}: waits");
            });
        }
        TEST_EXTRA_SAMPLED.store(0, Relaxed);
    }
}
