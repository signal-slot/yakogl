// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A texture a pending kick samples or renders into takes new storage when
//! its image is specified again, and no kick uses that: the next
//! glTexSubImage2D writes it without a wait, and the next glTexImage2D in
//! place. The storage the kick uses goes to the OSAL's deferred free and
//! keeps its bytes until the kick completes. Storage that is kept (a cube
//! face of the same size, a level above 0) keeps its use, and a write waits.
//!
//! The stand-in OSAL and back end are as in tests/gl_buffer_data_busy.rs: a
//! kick reads the textures of its draws, and writes its targets, only when it
//! completes; one kick stays in flight after a glFlush; a freed storage is
//! handed out again (cleared) only once the kicks that may use it are done.
//! A storage written or reused too early shows as wrong bytes at a draw.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_texture_respec_busy
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_texture_respec_busy
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::*;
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"gl-texture-respec-busy".as_ptr() as *const c_char,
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

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
const SURFACE: u32 = 8;

/// The one context, with every kick completed.
fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(SURFACE, SURFACE).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with(|m| m.read.clear());
    g
}

const VS: &str = "attribute vec3 a;\nvoid main() { gl_Position = vec4(a, 1.0); }\n";
const FS_2D: &str =
    "precision mediump float;\nuniform sampler2D t;\nvoid main() { gl_FragColor = texture2D(t, vec2(0.5)); }\n";
const FS_CUBE: &str =
    "precision mediump float;\nuniform samplerCube t;\nvoid main() { gl_FragColor = textureCube(t, vec3(1.0)); }\n";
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

/// The image formats, one for each place that gives a level 0 new storage.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// glTexImage2D / glTexSubImage2D.
    Rgba,
    /// glCompressedTexImage2D / glCompressedTexSubImage2D.
    Etc2,
}

const KINDS: [Kind; 2] = [Kind::Rgba, Kind::Etc2];
/// The textures' side at first; no texture has the window's size.
const SIDE: u32 = 16;

impl Kind {
    fn bytes(self, side: u32) -> usize {
        (side * side) as usize * if self == Kind::Rgba { 4 } else { 1 }
    }

    /// Level `level` of `target` specified as `side` x `side`, every byte
    /// `value` (no data: undefined).
    fn image(self, target: GLenum, level: GLint, side: u32, value: Option<u8>) {
        let data = value.map(|v| vec![v; self.bytes(side)]);
        let p = data.as_ref().map_or(core::ptr::null(), |d| d.as_ptr() as *const c_void);
        let (s, n) = (side as GLsizei, self.bytes(side) as GLsizei);
        // SAFETY: plain GL calls; `p` is null or holds the image.
        unsafe {
            match self {
                Kind::Rgba => {
                    glTexImage2D(target, level, GL_RGBA as GLint, s, s, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
                }
                Kind::Etc2 => {
                    glCompressedTexImage2D(target, level, GL_COMPRESSED_RGBA8_ETC2_EAC, s, s, 0, n, p);
                }
            }
            assert_eq!(glGetError(), GL_NO_ERROR, "{self:?} image");
        }
    }

    /// The 4x4 texels at the origin of level 0 of `target` become `value`.
    fn sub_image(self, target: GLenum, value: u8) {
        let data = vec![value; self.bytes(4)];
        let p = data.as_ptr() as *const c_void;
        // SAFETY: plain GL calls; `p` holds the image.
        unsafe {
            match self {
                Kind::Rgba => glTexSubImage2D(target, 0, 0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, p),
                Kind::Etc2 => {
                    let n = data.len() as GLsizei;
                    glCompressedTexSubImage2D(target, 0, 0, 0, 4, 4, GL_COMPRESSED_RGBA8_ETC2_EAC, n, p);
                }
            }
            assert_eq!(glGetError(), GL_NO_ERROR, "{self:?} sub-image");
        }
    }

    /// The stored bytes of a `side` x `side` image of `value` after
    /// [`Kind::sub_image`] of `sub`.
    fn stored(self, side: u32, value: u8, sub: u8) -> Vec<u8> {
        let mut v = vec![value; self.bytes(side)];
        match self {
            Kind::Rgba => (0..4).for_each(|y| v[y * side as usize * 4..][..16].fill(sub)),
            Kind::Etc2 => v[..16].fill(sub),
        }
        v
    }
}

/// A vertex buffer, a bound texture of `target` and a program that samples it.
struct Scene {
    target: GLenum,
    sample: GLuint,
    plain: GLuint,
    vbo: GLuint,
    tex: GLuint,
    fb: GLuint,
}

impl Scene {
    fn new(target: GLenum) -> Self {
        let sample = program(if target == GL_TEXTURE_2D { FS_2D } else { FS_CUBE });
        let mut s = Scene { target, sample, plain: program(FS_PLAIN), vbo: 0, tex: 0, fb: 0 };
        // SAFETY: plain GL calls; room for one name each, 36 bytes of data.
        unsafe {
            glGenBuffers(1, &mut s.vbo);
            glBindBuffer(GL_ARRAY_BUFFER, s.vbo);
            glBufferData(GL_ARRAY_BUFFER, 36, [0f32; 9].as_ptr() as *const c_void, GL_STATIC_DRAW);
            glVertexAttribPointer(0, 3, GL_FLOAT, GL_FALSE_B, 12, core::ptr::null());
            glEnableVertexAttribArray(0);
            glGenFramebuffers(1, &mut s.fb);
            glGenTextures(1, &mut s.tex);
            glBindTexture(target, s.tex);
            glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        s
    }

    /// A draw to the window that samples the texture.
    fn sample(&self) {
        // SAFETY: plain GL calls; the array reads the vertex buffer.
        unsafe {
            glUseProgram(self.sample);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
    }

    /// A draw into level 0 of the (2D) texture.
    fn render(&self) {
        // SAFETY: as `sample`.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, self.fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, self.tex, 0);
            glUseProgram(self.plain);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(self.target, 0);
            glDeleteTextures(1, &self.tex);
            glDeleteFramebuffers(1, &self.fb);
            glDisableVertexAttribArray(0);
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glDeleteBuffers(1, &self.vbo);
            glUseProgram(0);
            glDeleteProgram(self.sample);
            glDeleteProgram(self.plain);
        }
    }
}

fn flush() {
    // SAFETY: plain GL call: eglSwapBuffers' flush, one kick stays in flight.
    unsafe { glFlush() };
}

/// Wait for every kick and give what each draw sampled.
fn finish() -> Vec<Vec<u8>> {
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    with(|m| core::mem::take(&mut m.read))
}

/// `(gpu_alloc calls, waits)` that `f` makes.
fn cost(f: impl FnOnce()) -> (u32, u32) {
    let before = with(|m| (m.allocs, m.waits));
    f();
    with(|m| (m.allocs - before.0, m.waits - before.1))
}

/* ---- the tests ------------------------------------------------------------ */

/// The kick that samples the old texels is in the open frame or in flight,
/// the new image has the old size or a larger one, and comes with data or
/// without: the sub-image after it neither allocates nor waits.
#[test]
fn a_sub_image_after_a_busy_texture_is_specified_again_does_not_wait() {
    for kind in KINDS {
        for submitted in [false, true] {
            for side in [SIDE, 2 * SIDE] {
                for value in [Some(2), None] {
                    let what = format!("{kind:?}, submitted {submitted}, side {side}, data {value:?}");
                    let _g = context();
                    let s = Scene::new(GL_TEXTURE_2D);
                    kind.image(GL_TEXTURE_2D, 0, SIDE, Some(1));
                    s.sample();
                    if submitted {
                        flush();
                    }
                    assert_eq!(cost(|| kind.image(GL_TEXTURE_2D, 0, side, value)), (1, 0), "{what}: new storage");
                    assert_eq!(cost(|| kind.sub_image(GL_TEXTURE_2D, 9)), (0, 0), "{what}: (allocations, waits)");
                    s.sample();
                    let read = finish();
                    assert!(read[0][..kind.bytes(SIDE)] == vec![1; kind.bytes(SIDE)], "{what}: the first draw");
                    let new = kind.stored(side, value.unwrap_or(0), 9);
                    assert!(read[1][..new.len()] == new, "{what}: the second draw");
                }
            }
        }
    }
}

/// The same for a kick that renders into the texture. The render lands in
/// the old storage when its kick completes, not in the new texels.
#[test]
fn a_sub_image_after_a_busy_render_target_is_specified_again_does_not_wait() {
    for kind in KINDS {
        for submitted in [false, true] {
            let what = format!("{kind:?}, submitted {submitted}");
            let _g = context();
            let s = Scene::new(GL_TEXTURE_2D);
            Kind::Rgba.image(GL_TEXTURE_2D, 0, SIDE, None);
            s.render();
            if submitted {
                flush();
            }
            assert_eq!(cost(|| kind.image(GL_TEXTURE_2D, 0, SIDE, Some(2))), (1, 0), "{what}: new storage");
            assert_eq!(cost(|| kind.sub_image(GL_TEXTURE_2D, 9)), (0, 0), "{what}: (allocations, waits)");
            s.sample();
            let (read, new) = (finish(), kind.stored(SIDE, 2, 9));
            assert!(read[0][..new.len()] == new, "{what}: the draw reads the new texels");
        }
    }
}

/// The other calls that specify an image: glTexStorage2D, and glTexImage3D of
/// an array, whose own upload goes through the sub-image path.
#[cfg(not(feature = "report-es2"))]
#[test]
fn storage_from_tex_storage_and_tex_image_3d_has_no_use() {
    for rendered in [false, true] {
        let _g = context();
        let s = Scene::new(GL_TEXTURE_2D);
        Kind::Rgba.image(GL_TEXTURE_2D, 0, SIDE, Some(1));
        if rendered {
            s.render();
        } else {
            s.sample();
        }
        let side = SIDE as GLsizei;
        // SAFETY: a plain GL call.
        let storage = cost(|| unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, side, side) });
        assert_eq!(storage, (1, 0), "glTexStorage2D, rendered {rendered}: new storage");
        assert_eq!(cost(|| Kind::Rgba.sub_image(GL_TEXTURE_2D, 9)), (0, 0), "glTexStorage2D, rendered {rendered}");
        s.sample();
        let (read, want) = (finish(), Kind::Rgba.stored(SIDE, 0, 9));
        assert!(read.last().unwrap()[..want.len()] == want, "glTexStorage2D, rendered {rendered}");
    }

    let _g = context();
    let s = Scene::new(GL_TEXTURE_2D);
    let mut array: GLuint = 0;
    let texels = vec![1u8; 2 * Kind::Rgba.bytes(SIDE)];
    let image = || {
        let (side, p) = (SIDE as GLsizei, texels.as_ptr() as *const c_void);
        // SAFETY: a plain GL call; `texels` holds the two layers.
        unsafe {
            glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, GL_RGBA as GLint, side, side, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, p)
        };
    };
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenTextures(1, &mut array);
        glBindTexture(GL_TEXTURE_2D_ARRAY, array);
        image();
        glBindFramebuffer(GL_FRAMEBUFFER, s.fb);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, array, 0, 1);
        glUseProgram(s.plain);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    assert_eq!(cost(image), (1, 0), "glTexImage3D: new storage, its upload waits for nothing");
    assert_eq!(cost(image), (0, 0), "glTexImage3D again: in place");
    finish();
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteTextures(1, &array);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

/// New storage no draw used is not replaced by the next specification.
#[test]
fn a_second_specification_reuses_the_unused_storage() {
    for kind in KINDS {
        for rendered in [false, true] {
            let _g = context();
            let s = Scene::new(GL_TEXTURE_2D);
            if rendered {
                Kind::Rgba.image(GL_TEXTURE_2D, 0, SIDE, None);
                s.render();
            } else {
                kind.image(GL_TEXTURE_2D, 0, SIDE, Some(1));
                s.sample();
            }
            kind.image(GL_TEXTURE_2D, 0, SIDE, Some(2));
            let again = cost(|| kind.image(GL_TEXTURE_2D, 0, SIDE, Some(3)));
            assert_eq!(again, (0, 0), "{kind:?}, rendered {rendered}: (allocations, waits)");
            finish();
        }
    }
}

/// A draw that uses the new storage makes the texture busy again.
#[test]
fn a_draw_with_the_new_storage_is_waited_for() {
    for kind in KINDS {
        let _g = context();
        let s = Scene::new(GL_TEXTURE_2D);
        kind.image(GL_TEXTURE_2D, 0, SIDE, Some(1));
        s.sample();
        kind.image(GL_TEXTURE_2D, 0, SIDE, Some(2));
        s.sample();
        assert_eq!(cost(|| kind.sub_image(GL_TEXTURE_2D, 9)), (0, 1), "{kind:?}: (allocations, waits)");
        let read = finish();
        let n = kind.bytes(SIDE);
        assert!(read[0][..n] == vec![1; n] && read[1][..n] == vec![2; n], "{kind:?}: each draw reads its texels");
    }
}

/// Storage that stays keeps its use: a cube face specified again at its size
/// and format leaves the other faces in the storage the kick samples, so the
/// next write waits. So does one after a level above 0 of a rendered texture.
#[test]
fn kept_storage_keeps_its_use() {
    for kind in KINDS {
        let _g = context();
        let s = Scene::new(GL_TEXTURE_CUBE_MAP);
        for f in 0..6 {
            kind.image(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, 0, SIDE, Some(1));
        }
        s.sample();
        flush();
        assert_eq!(cost(|| kind.image(GL_TEXTURE_CUBE_MAP_POSITIVE_X, 0, SIDE, None)), (0, 0), "{kind:?}: kept");
        assert_eq!(cost(|| kind.sub_image(GL_TEXTURE_CUBE_MAP_POSITIVE_X, 9)), (0, 1), "{kind:?}: waits");
        /* the draw may sample the library's own copy of the faces (native_cube) */
        assert!(!finish()[0].contains(&9), "{kind:?}: the draw reads the texels of its time");
    }

    let _g = context();
    let s = Scene::new(GL_TEXTURE_2D);
    Kind::Rgba.image(GL_TEXTURE_2D, 0, SIDE, None);
    s.render();
    flush();
    assert_eq!(cost(|| Kind::Rgba.image(GL_TEXTURE_2D, 1, SIDE / 2, None)), (0, 0));
    assert_eq!(cost(|| Kind::Rgba.sub_image(GL_TEXTURE_2D, 9)), (0, 1), "level 0 is still being rendered");
    s.sample();
    let (read, want) = (finish(), Kind::Rgba.stored(SIDE, RENDERED, 9));
    assert!(read[0][..want.len()] == want, "the sub-image lands over the render");
}

/// The storage a kick samples is not handed out again while it does: each
/// frame samples the texels of its time with its kick in flight, and storage
/// is reused once its kick is done.
#[test]
fn the_old_storage_is_left_alone_while_a_kick_reads_it() {
    for kind in KINDS {
        let _g = context();
        let s = Scene::new(GL_TEXTURE_2D);
        kind.image(GL_TEXTURE_2D, 0, SIDE, Some(0x40));
        kind.sub_image(GL_TEXTURE_2D, 0x80);
        let reused = with(|m| m.reused);
        for f in 1..8u8 {
            s.sample();
            kind.image(GL_TEXTURE_2D, 0, SIDE, Some(0x40 + f));
            assert_eq!(cost(|| kind.sub_image(GL_TEXTURE_2D, 0x80 + f)), (0, 0), "{kind:?} frame {f}");
            flush();
        }
        assert!(with(|m| m.reused) > reused, "{kind:?}: storage comes back once its kick is done");
        let read = finish();
        assert_eq!(read.len(), 7);
        for (f, r) in read.iter().enumerate() {
            let want = kind.stored(SIDE, 0x40 + f as u8, 0x80 + f as u8);
            assert!(r[..want.len()] == want, "{kind:?}: draw {f} saw other texels than those of its time");
        }
    }
}
