// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glBufferData to a buffer a pending kick reads takes fresh pages, and no
//! kick reads those: the next write to the buffer (glBufferSubData, a map,
//! glCopyBufferSubData) goes into them in place, with no second move
//! (docs/notes/gl-buffer-update.md). The pages the kick reads are handed
//! back to the OSAL's deferred free and keep their bytes until it completes.
//!
//! The stand-in OSAL and back end are as in tests/gl_buffer_retired_reuse.rs:
//! a kick reads the vertex bytes of its draws only when it completes, one
//! kick stays in flight, and a freed storage is handed out again (cleared)
//! only once the kicks that may read it are done. A move shows as a
//! gpu_alloc and a read of GPU storage (`cache_invd`); a storage written or
//! reused too early shows as wrong bytes at a draw.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_buffer_data_busy
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_buffer_data_busy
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
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the model: counters, kicks and what each kick drew ------------------- */

/// Bytes of the vertex buffer: 256 vertices of one vec3.
const VERTS: usize = 256;
const BYTES: usize = VERTS * 12;

#[derive(Default)]
struct Model {
    allocs: u32,
    /// Freed storages, `(size, address, kick)`: reusable once kick `kick`
    /// (the one being recorded at the free) has completed.
    freed: Vec<(usize, u64, u32)>,
    /// Bytes `cache_invd` was asked for: the bytes read from GPU storage.
    invd_bytes: usize,
    submitted: u32,
    completed: u32,
    recording: bool,
    open: Vec<u64>,
    in_flight: Vec<Vec<u64>>,
    drawn: Vec<Vec<u8>>,
}

impl Model {
    fn complete_one(&mut self) {
        for gpu in self.in_flight.remove(0) {
            let mut v = vec![0u8; BYTES];
            // SAFETY: host test: the GPU address is the CPU address of a
            // storage that is never released, only reused once the kicks
            // that may read it are done (m_gpu_free).
            unsafe { core::ptr::copy_nonoverlapping(gpu as *const u8, v.as_mut_ptr(), BYTES) };
            self.drawn.push(v);
        }
        self.completed += 1;
    }

    fn flush(&mut self, keep: u32) {
        if self.recording {
            self.in_flight.push(core::mem::take(&mut self.open));
            self.submitted += 1;
            self.recording = false;
        }
        while self.submitted - self.completed > keep {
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
        Some(m.freed.swap_remove(at).1 as *mut u8)
    });
    let p = reuse.unwrap_or_else(|| Box::leak(vec![0u8; size].into_boxed_slice()).as_mut_ptr());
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
unsafe extern "C" fn m_flush(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_invd(_cpu: *mut c_void, n: usize) {
    with(|m| m.invd_bytes += n);
}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let a = &d.attribs[0];
    assert!(d.num_attribs == 1 && a.buffer_gpu != 0 && a.cpu_bytes == 0, "the array is fetched in place");
    with(|m| {
        m.open.push(a.buffer_gpu + a.offset as u64);
        m.recording = true;
    });
    0
}
unsafe extern "C" fn b_flush() -> i32 {
    with(|m| m.flush(1));
    0
}
unsafe extern "C" fn b_finish() -> i32 {
    with(|m| m.flush(0));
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
    cache_flush: Some(m_flush),
    cache_invd: Some(m_invd),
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
    name: c"gl-buffer-data-busy".as_ptr() as *const c_char,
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
    max_index_size: 0,
};

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context, with every kick completed.
fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with(|m| m.drawn.clear());
    g
}

const VS: &str = "attribute vec3 a;\nvoid main() { gl_Position = vec4(a, 1.0); }\n";
const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";

fn program() -> GLuint {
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
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"a".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        p
    }
}

/* ---- the tests ------------------------------------------------------------ */

fn bytes(seed: u8, n: usize) -> Vec<u8> {
    (0..n).map(|i| seed.wrapping_add((i % 251) as u8)).collect()
}

/// glBufferData of `data` to the array buffer.
fn buffer_data(data: &[u8]) {
    // SAFETY: plain GL call; `data` holds the bytes named.
    unsafe {
        glBufferData(GL_ARRAY_BUFFER, data.len() as GLsizeiptr, data.as_ptr() as *const c_void, GL_DYNAMIC_DRAW);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

/// A program and a vertex buffer holding `bytes(1, BYTES)`, bound and set up
/// as attribute 0.
struct Scene {
    program: GLuint,
    vbo: GLuint,
}

impl Scene {
    fn new() -> Self {
        let program = program();
        let mut vbo = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenBuffers(1, &mut vbo);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            buffer_data(&bytes(1, BYTES));
            glVertexAttribPointer(0, 3, GL_FLOAT, GL_FALSE_B, 12, core::ptr::null());
            glEnableVertexAttribArray(0);
            glUseProgram(program);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        Scene { program, vbo }
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        // SAFETY: plain GL calls.
        unsafe {
            glDisableVertexAttribArray(0);
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glDeleteBuffers(1, &self.vbo);
            glUseProgram(0);
            glDeleteProgram(self.program);
        }
    }
}

fn draw() {
    // SAFETY: plain GL call; the array reads the bound buffer.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, VERTS as GLsizei) };
}

/// Wait for every kick and give what each draw read.
fn finish() -> Vec<Vec<u8>> {
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    with(|m| core::mem::take(&mut m.drawn))
}

/// The writes that move a busy buffer, each of `[0, 64)` with `value`.
#[derive(Clone, Copy, Debug)]
enum Write {
    SubData,
    MapRange,
    MapOes,
    Copy,
}

/// A report-es2 build leaves `Copy` out: glCopyBufferSubData and
/// GL_COPY_READ_BUFFER are ES 3.0, so its ES 2.0 context refuses the target.
const WRITES: &[Write] = if cfg!(feature = "report-es2") {
    &[Write::SubData, Write::MapRange, Write::MapOes]
} else {
    &[Write::SubData, Write::MapRange, Write::MapOes, Write::Copy]
};

impl Write {
    fn apply(self, value: u8) {
        const N: usize = 64;
        let data = [value; N];
        // SAFETY: plain GL calls; a mapping holds at least N bytes until the unmap.
        unsafe {
            match self {
                Write::SubData => glBufferSubData(GL_ARRAY_BUFFER, 0, N as GLsizeiptr, data.as_ptr() as *const c_void),
                Write::MapRange => {
                    let p = glMapBufferRange(GL_ARRAY_BUFFER, 0, N as GLsizeiptr, GL_MAP_WRITE_BIT) as *mut u8;
                    assert!(!p.is_null());
                    core::ptr::copy_nonoverlapping(data.as_ptr(), p, N);
                    assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), GL_TRUE_B);
                }
                Write::MapOes => {
                    let p = glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES) as *mut u8;
                    assert!(!p.is_null());
                    core::ptr::copy_nonoverlapping(data.as_ptr(), p, N);
                    assert_eq!(glUnmapBufferOES(GL_ARRAY_BUFFER), GL_TRUE_B);
                }
                Write::Copy => {
                    let mut src = 0;
                    glGenBuffers(1, &mut src);
                    glBindBuffer(GL_COPY_READ_BUFFER, src);
                    glBufferData(GL_COPY_READ_BUFFER, N as GLsizeiptr, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
                    let before = with(|m| (m.allocs, m.invd_bytes));
                    glCopyBufferSubData(GL_COPY_READ_BUFFER, GL_ARRAY_BUFFER, 0, 0, N as GLsizeiptr);
                    /* the source is idle: reading it is not a move */
                    with(|m| m.invd_bytes = before.1);
                    assert_eq!(with(|m| m.allocs), before.0, "{self:?}: the buffer moved again");
                    glDeleteBuffers(1, &src);
                }
            }
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
    }
}

/// After glBufferData has moved a busy buffer to fresh pages, a write of any
/// kind goes into them: no allocation, no read of GPU storage. The draw from
/// before glBufferData still reads the old bytes, the one after the write the
/// new ones.
#[test]
fn a_write_after_buffer_data_on_a_busy_buffer_does_not_move_it_again() {
    for &write in WRITES {
        let _g = context();
        let _s = Scene::new();
        draw();
        let before = with(|m| m.allocs);
        buffer_data(&bytes(2, BYTES));
        assert_eq!(with(|m| m.allocs), before + 1, "{write:?}: the kick keeps the old pages");

        let before = with(|m| (m.allocs, m.invd_bytes));
        write.apply(0xa5);
        let after = with(|m| (m.allocs, m.invd_bytes));
        /* the copy's source buffer is one allocation of its own */
        let own = u32::from(matches!(write, Write::Copy));
        assert_eq!(after, (before.0 + own, before.1), "{write:?}: (gpu_alloc calls, bytes read from GPU storage)");

        draw();
        let mut new = bytes(2, BYTES);
        new[..64].fill(0xa5);
        assert!(finish() == [bytes(1, BYTES), new], "{write:?}: each draw reads the bytes of its time");
    }
}

/// The same after a glBufferData that leaves no storage (size 0) and one
/// that allocates it again: the pending use went with the old pages.
#[test]
fn buffer_data_of_size_zero_leaves_no_pending_use() {
    let _g = context();
    let _s = Scene::new();
    draw();
    buffer_data(&[]);
    buffer_data(&bytes(2, BYTES));
    let before = with(|m| (m.allocs, m.invd_bytes));
    Write::SubData.apply(0xa5);
    assert_eq!(with(|m| (m.allocs, m.invd_bytes)), before);
    assert!(finish() == [bytes(1, BYTES)]);
}

/// The pages the kick reads are not reused while it does: not by the next
/// glBufferData of this buffer, whose fresh pages a draw then reads (so a
/// write there moves the buffer), nor by the allocations after them. Each
/// draw reads the bytes of its time with its kick in flight.
#[test]
fn the_old_storage_is_left_alone_while_a_kick_reads_it() {
    let _g = context();
    let _s = Scene::new();
    let mut want = Vec::new();
    for f in 0..6u8 {
        draw();
        want.push(bytes(if f == 0 { 1 } else { 16 * f }, BYTES));
        if f > 0 {
            want.last_mut().unwrap()[..64].fill(f);
        }
        let next = 16 * (f + 1);
        buffer_data(&bytes(next, BYTES));
        Write::SubData.apply(f + 1);
        // SAFETY: plain GL call: eglSwapBuffers' flush, one kick stays in flight.
        unsafe { glFlush() };
    }
    let drawn = finish();
    assert_eq!(drawn.len(), want.len());
    for (f, (d, w)) in drawn.iter().zip(&want).enumerate() {
        assert!(d == w, "draw {f} saw other bytes than those of its time");
    }
}
