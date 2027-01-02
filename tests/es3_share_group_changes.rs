// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! What one context of a share group changes in a shared object is what the
//! other one draws with (ES 3.0 appendix D.3): context B draws, context A
//! changes the object and calls glFinish, B binds or attaches the object again
//! and draws. The lifetime of shared objects is the es3_*_share_group tests'.
//!
//! Each change meets a run of equal draws in B, because state that a draw
//! keeps from the one before it is where such a change could be missed. In the
//! `mali-bifrost` build the back end under the GL core is the real one, as a
//! Mali-G31 (arch 7), the only one that records "the last draw again"
//! (src/gl/draw_repeat.rs): there every run of draws of a program without
//! samplers and uniform blocks is asserted to have taken that way ([`steady`]).
//! Elsewhere the back end is a stand-in.
//!
//! Either way a draw is judged by the [`GlesDraw`] handed over, followed to
//! the bytes it names. A repeated draw is the same record brought up to date.
//! Freed storage is overwritten and never reused.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_share_group_changes
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-bifrost

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{GlesDraw, GLES_SURF_RGBA8888};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext, GROUP_NONE};
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- what a draw reads ------------------------------------------------------ */

/// The first texture bind of a draw.
#[derive(Clone, Debug, PartialEq)]
struct Sampled {
    size: (u32, u32),
    levels: u8,
    incomplete: bool,
    mag_linear: bool,
    /// All of its storage, every level.
    bytes: Vec<u8>,
}

/// What a draw reads and where it renders.
#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    /// The first three vertices of the first input.
    vertices: [[f32; 4]; 3],
    /// The bytes of the buffer they are in.
    vertex_store: u64,
    indices: Vec<u16>,
    /// The smallest and the largest index, for a back end that asks.
    bounds: Option<[u32; 2]>,
    /// The uniform words of both stages, and the uniform blocks.
    uniforms: Vec<f32>,
    texture: Option<Sampled>,
    fragment_code: Vec<u32>,
    target: (u64, u32, u32),
}

/// The record of the last draw the back end got, which lives in a static of
/// the GL core: a repeated draw updates it in place.
static RECORD: Mutex<Option<usize>> = Mutex::new(None);
/// The storages in use: (address, bytes).
static LIVE: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `n` values at `cpu`, or at the device address `gpu` (the same address here)
/// where the CPU view is null.
///
/// # Safety
/// The one that is used holds `n` values, or is null.
unsafe fn words<T: Copy>(cpu: *const c_void, gpu: u64, n: usize) -> Vec<T> {
    let p = if cpu.is_null() { gpu as *const T } else { cpu as *const T };
    if p.is_null() {
        return Vec::new();
    }
    // SAFETY: the caller's contract.
    (0..n).map(|i| unsafe { p.add(i).read_unaligned() }).collect()
}

/// The bytes of the storage in use at `gpu`.
fn storage_size(gpu: u64) -> usize {
    lock(&LIVE).iter().find(|s| s.0 == gpu).expect("a storage in use").1
}

/// # Safety
/// `d` is a draw the GL core made, whose pointers hold what it says.
unsafe fn followed(d: &GlesDraw) -> Drawn {
    // SAFETY: the caller's contract; no storage is ever unmapped.
    unsafe {
        let a = &d.attribs[0];
        let vertices = core::array::from_fn(|i| {
            let at = u64::from(a.offset) + i as u64 * u64::from(a.stride);
            let v = words::<f32>(core::ptr::null(), a.buffer_gpu + at, 4);
            v.try_into().expect("a vertex in a buffer")
        });
        let mut uniforms = words(d.vs_uniform_cpu, 0, d.vs_uniform_dwords.into());
        uniforms.extend(words::<f32>(d.fs_uniform_cpu, 0, d.fs_uniform_dwords.into()));
        for u in d.vs_ubos[..d.num_vs_ubos.into()].iter().chain(&d.fs_ubos[..d.num_fs_ubos.into()]) {
            uniforms.extend(words::<f32>(u.cpu, u.gpu, u.bytes as usize / 4));
        }
        let texture = d.textures[..d.num_textures.into()].first().map(|t| Sampled {
            size: (t.width, t.height),
            levels: t.mip_levels,
            incomplete: t.incomplete != 0,
            mag_linear: t.linear_filter != 0,
            bytes: if t.incomplete != 0 {
                Vec::new()
            } else {
                words(core::ptr::null(), t.base_gpu, storage_size(t.base_gpu))
            },
        });
        Drawn {
            vertices,
            vertex_store: a.buffer_bytes,
            indices: words(d.index_cpu, d.index_buf_gpu, d.index_count as usize),
            bounds: d.index_bounds_valid.then_some([d.index_min, d.index_max]),
            uniforms,
            texture,
            fragment_code: words((*d.fs).usc.cast(), 0, (*d.fs).usc_dw as usize),
            target: (d.target_gpu, d.target_w, d.target_h),
        }
    }
}

/* ---- the platform ----------------------------------------------------------- */

unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    /* on a page, as a back end that lays storage out itself asks */
    let words = vec![0u64; (size + 4096).div_ceil(8)];
    let base = Box::leak(words.into_boxed_slice()).as_mut_ptr() as usize;
    let cpu = base.next_multiple_of(4096) as *mut c_void;
    lock(&LIVE).push((cpu as u64, size));
    // SAFETY: `out` is the core's.
    unsafe { *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu } };
    0
}
unsafe extern "C" fn o_gpu_free(m: *mut OsalGpuMem) -> i32 {
    // SAFETY: a live allocation of `o_gpu_alloc`, whose block is leaked.
    unsafe {
        core::ptr::write_bytes((*m).cpu as *mut u8, 0xee, (*m).size);
        lock(&LIVE).retain(|s| s.0 != (*m).gpu);
    }
    0
}
unsafe extern "C" fn o_cache(_cpu: *mut c_void, _n: usize) {}

const OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(o_gpu_alloc),
    gpu_free: Some(o_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(o_cache),
    cache_invd: Some(o_cache),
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

/// The stand-in back end.
#[cfg(not(feature = "mali-bifrost"))]
mod platform {
    use super::*;
    use yakogl::backend::{GlesHeap, YakoglBackend};

    unsafe extern "C" fn b_ok() -> i32 {
        0
    }
    unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
        0x1000_0000
    }
    unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
        *lock(&RECORD) = Some(d as usize);
        0
    }

    static OPS: OsalOps = OSAL;
    static BACKEND: YakoglBackend = YakoglBackend {
        name: c"es3-share-group-changes".as_ptr(),
        native_attrib_formats: 0,
        rt_rgba8888_is_bgra: false,
        mip_level_align: 0,
        compressed_blocks_in_rows: false,
        native_layered_textures: false,
        front_facing_shader_variant: false,
        etc1_decoded_at_upload: false,
        init: Some(b_ok),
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
        max_index_size: 0,
    };

    pub fn install() {
        // SAFETY: statics; the caller holds the tests' lock.
        unsafe {
            osal_set_ops(&OPS);
            yakogl::backend::g_backend = &BACKEND;
        }
    }

    pub fn uninstall() {}

    /// No back end here repeats a draw.
    pub fn repeats() -> Option<u32> {
        None
    }
}

/// The Mali back end on a Mali-G31 whose jobs finish at once.
#[cfg(feature = "mali-bifrost")]
mod platform {
    use super::*;
    use core::sync::atomic::{AtomicI64, Ordering};
    use yakogl::backend::{self, YakoglBackend};
    use yakogl::mali::backend::yakogl_backend_mali;
    use yakogl::osal::mali::{OsalMaliGpu, OsalMaliJmHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_JM_HEAP};

    static FENCE: AtomicI64 = AtomicI64::new(0);

    unsafe extern "C" fn o_init(_arg: *mut c_void) -> i32 {
        0
    }
    unsafe extern "C" fn o_submit(_kick: *const c_void, _len: usize) -> i64 {
        FENCE.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "C" fn o_wait(_fence: i64, _timeout_us: i64) -> i32 {
        0
    }
    unsafe extern "C" fn o_completed() -> i64 {
        FENCE.load(Ordering::Relaxed)
    }
    unsafe extern "C" fn o_query(what: u32, out: *mut c_void, size: usize) -> i32 {
        // SAFETY: each arm writes an out-parameter of the size checked.
        unsafe {
            match what {
                OSAL_QUERY_MALI_GPU if size == size_of::<OsalMaliGpu>() => {
                    *out.cast::<OsalMaliGpu>() = OsalMaliGpu {
                        gpu_id: 0x7093_0000,
                        tiler_features: 0x209,
                        cs_reg_count: 0,
                        unpreserved_cs_reg_count: 0,
                        core_features: 0,
                    }
                }
                OSAL_QUERY_MALI_JM_HEAP if size == size_of::<OsalMaliJmHeap>() => {
                    *out.cast::<OsalMaliJmHeap>() = OsalMaliJmHeap { gpu: 0x8000_0000, size: 16 << 20 }
                }
                _ => return -95,
            }
        }
        0
    }

    static OPS: OsalOps = OsalOps {
        init: Some(o_init),
        submit: Some(o_submit),
        wait: Some(o_wait),
        completed: Some(o_completed),
        query: Some(o_query),
        ..OSAL
    };

    unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
        *lock(&RECORD) = Some(d as usize);
        let draw = yakogl_backend_mali.draw.expect("the back end draws");
        // SAFETY: the core's call, handed on.
        unsafe { draw(d) }
    }

    pub fn install() {
        // SAFETY: a plain read of the back end's table, whose entries are
        // functions and facts; the caller holds the tests' lock, and the table
        // and the operations are never freed.
        unsafe {
            osal_set_ops(&OPS);
            let table = YakoglBackend { draw: Some(b_draw), ..core::ptr::read(&yakogl_backend_mali) };
            backend::g_backend = Box::leak(Box::new(table));
        }
        assert_eq!(backend::init(), 0, "the Mali back end starts");
    }

    pub fn uninstall() {
        backend::shutdown();
    }

    /// The draws repeated since the last call.
    pub fn repeats() -> Option<u32> {
        Some(draw_repeats(true))
    }
}

/* ---- contexts --------------------------------------------------------------- */

/// The installed platform; one test at a time.
struct Rig(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Rig {
    fn new() -> Rig {
        static SERIAL: Mutex<()> = Mutex::new(());
        let g = lock(&SERIAL);
        platform::install();
        // SAFETY: a static; the lock serialises the tests.
        unsafe { yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE };
        Rig(g)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        platform::uninstall();
    }
}

/// A context, destroyed when the value goes.
struct Ctx(*mut GlContext);

impl Ctx {
    /// A new context in share group `group` (`GROUP_NONE`: its own), current,
    /// with `bits` set in the address of its window.
    fn new(group: u8, bits: u64) -> Ctx {
        const SIDE: u32 = 16;
        let mut m = OsalGpuMem::ZERO;
        // SAFETY: a live descriptor of a surface of SIDE x SIDE RGBA8888
        // texels, never freed.
        let c = unsafe {
            assert_eq!(o_gpu_alloc(0, (SIDE * SIDE * 4) as usize, 0, &mut m), 0);
            /* only the GPU would use this address */
            m.gpu |= bits;
            context::gl_context_create_for_surface(&mut m, SIDE, SIDE, GLES_SURF_RGBA8888, 1, group)
        };
        assert!(!c.is_null(), "no context");
        Ctx(c)
    }

    fn current(&self) {
        // SAFETY: live until the drop.
        unsafe { context::gl_context_set_current(self.0) };
    }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        // SAFETY: made by `new`, destroyed once.
        unsafe { context::gl_context_destroy(self.0) };
    }
}

/// Two contexts of one group, B current. B draws [`VERTICES`] of OLD with
/// [`INDICES`] from buffers; its programs' attribute `p` is 0.
struct Pair {
    a: Ctx,
    b: Ctx,
    vertices: GLuint,
    indices: GLuint,
    /* last: the back end goes after the contexts */
    _rig: Rig,
}

const VERTICES: usize = 6;
const INDICES: [u16; 6] = [0, 1, 2, 0, 1, 2];

impl Pair {
    fn new() -> Pair {
        Pair::with_window_bits(0)
    }

    /// [`Pair::new`], with `bits` set in the address of both windows.
    fn with_window_bits(bits: u64) -> Pair {
        let rig = Rig::new();
        let a = Ctx::new(GROUP_NONE, bits);
        // SAFETY: live until the drop.
        let b = Ctx::new(unsafe { (*a.0).group }, bits);
        let (vertices, indices) = (buffer(&[OLD; VERTICES]), buffer(&INDICES));
        attach_array(0, vertices);
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, indices);
            glViewport(0, 0, 16, 16);
        }
        Pair { a, b, vertices, indices, _rig: rig }
    }

    /// A makes `change` and completes it; B is current again.
    fn a_changes(&self, change: impl FnOnce()) {
        self.a.current();
        change();
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert_eq!(error(), GL_NO_ERROR, "the change");
        self.b.current();
    }
}

/* ---- GL plumbing ------------------------------------------------------------ */

const OLD: [f32; 4] = [0.25, 0.5, 0.75, 1.0];
const NEW: [f32; 4] = [-0.25, -0.5, -0.75, 1.5];
/// The same as texels.
const OLD_BYTE: u8 = 0x40;
const NEW_BYTE: u8 = 0xa0;

fn error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn bytes_of<T: Copy>(v: &[T]) -> (GLsizeiptr, *const c_void) {
    (size_of_val(v) as GLsizeiptr, v.as_ptr().cast())
}

/// A new buffer with `data`.
fn buffer<T: Copy>(data: &[T]) -> GLuint {
    let mut b = 0;
    let (n, p) = bytes_of(data);
    // SAFETY: room for one name; `data` is valid for its size.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_COPY_WRITE_BUFFER, b);
        glBufferData(GL_COPY_WRITE_BUFFER, n, p, GL_STATIC_DRAW);
    }
    assert_eq!(error(), GL_NO_ERROR, "a buffer");
    b
}

/// Attribute `index` reads vertices of four floats from buffer `b`.
fn attach_array(index: GLuint, b: GLuint) {
    // SAFETY: plain GL calls; the pointer is an offset into the buffer.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glEnableVertexAttribArray(index);
        glVertexAttribPointer(index, 4, GL_FLOAT, 0, 0, core::ptr::null());
    }
    assert_eq!(error(), GL_NO_ERROR, "the array");
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    let mut ok: GLint = 0;
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        glShaderSource(s, 1, [text.as_ptr()].as_ptr(), core::ptr::null());
        glCompileShader(s);
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

const VS: &str = "#version 300 es\nin vec4 p;\nuniform vec4 off;\nvoid main() { gl_Position = p + off; }\n";
const FS: &str =
    "#version 300 es\nprecision highp float;\nuniform vec4 tint;\nout vec4 c;\nvoid main() { c = tint; }\n";
const FS_RELINKED: &str =
    "#version 300 es\nprecision highp float;\nuniform vec4 tint;\nuniform vec4 more;\nout vec4 c;\n\
                           void main() { c = tint * more; }\n";
const FS_BLOCK: &str = "#version 300 es\nprecision highp float;\nlayout(std140) uniform Block { vec4 tint; };\n\
                        out vec4 c;\nvoid main() { c = tint; }\n";
const FS_TEXTURE: &str = "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 c;\n\
                          void main() { c = texture(s, gl_FragCoord.xy * 0.0625); }\n";

/// Link `p` with attribute `p` at `location`.
fn link(p: GLuint, location: GLuint) {
    let mut ok = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glBindAttribLocation(p, location, c"p".as_ptr());
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
    }
    assert_eq!((ok, error()), (1, GL_NO_ERROR), "the program");
}

/// A program of [`VS`] and `fs`, current, and its fragment shader.
fn program(fs: &str) -> (GLuint, GLuint) {
    let fs = shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, fs);
        p
    };
    link(p, 0);
    use_program(p);
    (p, fs)
}

fn use_program(p: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glUseProgram(p) };
}

/// Set uniform `name` of the current program `p`.
fn uniform(p: GLuint, name: &core::ffi::CStr, v: [f32; 4]) {
    // SAFETY: plain GL calls; one vec4.
    unsafe {
        let at = glGetUniformLocation(p, name.as_ptr());
        assert!(at >= 0, "{name:?}");
        glUniform4fv(at, 1, v.as_ptr());
    }
    assert_eq!(error(), GL_NO_ERROR, "{name:?}");
}

/// A program without samplers and blocks, whose draws may be repeated; its
/// uniforms are of OLD.
fn plain_program() -> GLuint {
    let (p, _) = program(FS);
    uniform(p, c"off", OLD);
    uniform(p, c"tint", OLD);
    p
}

/// Draw the first three indices of the element array buffer.
fn elements() {
    // SAFETY: a plain GL call; an offset into the element buffer.
    unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) };
}

/// What three equal draws of the current context read, the same each time.
/// `repeated`: nothing in the way of the repeat path, which a back end that
/// has it must then take after the first draw.
fn steady(repeated: bool) -> Drawn {
    *lock(&RECORD) = None;
    platform::repeats();
    let [first, second, third] = core::array::from_fn(|_| {
        elements();
        assert_eq!(error(), GL_NO_ERROR, "draw");
        let d = lock(&RECORD).expect("the draw reached the back end");
        // SAFETY: the record of this draw, in a static of the GL core.
        unsafe { followed(&*(d as *const GlesDraw)) }
    });
    assert_eq!(first, second);
    assert_eq!(first, third);
    if let Some(n) = platform::repeats() {
        assert_eq!(n, if repeated { 2 } else { 0 }, "the draws that went as the last draw again");
    }
    first
}

/* ---- the window ------------------------------------------------------------- */

/// A window whose address has bit 42 set, as a host's can: its depth id has
/// there the bit that marks a depth texture, and its draws are repeated like
/// any window's.
#[test]
fn a_window_with_address_bit_42() {
    const BIT_42: u64 = 1 << 42;
    let _s = Pair::with_window_bits(BIT_42);
    plain_program();
    let drawn = steady(true);
    assert_ne!(drawn.target.0 & BIT_42, 0, "the window drawn into");
}

/* ---- buffers ---------------------------------------------------------------- */

#[derive(Clone, Copy, Debug)]
enum Change {
    SubData,
    /// glBufferData with twice the size, and with half of it.
    Larger,
    Smaller,
    Mapped,
}

const CHANGES: [Change; 4] = [Change::SubData, Change::Larger, Change::Smaller, Change::Mapped];

/// Write `data`, as long as what buffer `b` holds, by `how`.
fn write<T: Copy>(b: GLuint, data: &[T], how: Change) {
    const AT: GLenum = GL_COPY_WRITE_BUFFER;
    let twice = [data, data].concat();
    // SAFETY: plain GL calls; the slices are valid for their sizes, and the
    // mapping for the range asked for.
    unsafe {
        glBindBuffer(AT, b);
        let (n, p) = bytes_of(data);
        match how {
            Change::SubData => glBufferSubData(AT, 0, n, p),
            Change::Larger => {
                let (n, p) = bytes_of(&twice);
                glBufferData(AT, n, p, GL_STATIC_DRAW);
            }
            Change::Smaller => {
                let (n, p) = bytes_of(&data[..data.len() / 2]);
                glBufferData(AT, n, p, GL_STATIC_DRAW);
            }
            Change::Mapped => {
                let to = glMapBufferRange(AT, 0, n, GL_MAP_WRITE_BIT);
                assert!(!to.is_null(), "the mapping: {:#x}", error());
                core::ptr::copy_nonoverlapping(p.cast::<u8>(), to.cast::<u8>(), n as usize);
                assert_eq!(glUnmapBuffer(AT), GL_TRUE_B);
            }
        }
    }
}

/// The bytes of a buffer of `bytes` after `how`.
fn size_after(bytes: usize, how: Change) -> u64 {
    (match how {
        Change::Larger => bytes * 2,
        Change::Smaller => bytes / 2,
        Change::SubData | Change::Mapped => bytes,
    }) as u64
}

#[test]
fn a_vertex_buffer() {
    for how in CHANGES {
        let s = Pair::new();
        plain_program();
        let before = steady(true);
        assert_eq!(before.vertices, [OLD; 3]);
        s.a_changes(|| write(s.vertices, &[NEW; VERTICES], how));
        attach_array(0, s.vertices);
        let size = size_after(size_of_val(&[NEW; VERTICES]), how);
        assert_eq!(steady(true), Drawn { vertices: [NEW; 3], vertex_store: size, ..before }, "{how:?}");
    }
}

#[test]
fn an_index_buffer() {
    for how in CHANGES {
        let s = Pair::new();
        plain_program();
        let before = steady(true);
        assert_eq!(before.indices, INDICES[..3]);
        /* the repeat path reads the bounds kept with the buffer */
        assert_eq!(before.bounds, platform::repeats().map(|_| [0, 2]));
        s.a_changes(|| write(s.indices, &[5u16, 3, 4, 5, 3, 4], how));
        // SAFETY: a plain GL call.
        unsafe { glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, s.indices) };
        let bounds = before.bounds.map(|_| [3, 5]);
        assert_eq!(steady(true), Drawn { indices: vec![5, 3, 4], bounds, ..before }, "{how:?}");
    }
}

#[test]
fn a_uniform_buffer() {
    for how in CHANGES {
        let s = Pair::new();
        program(FS_BLOCK);
        let ubo = buffer(&[OLD; 4]);
        // SAFETY: a plain GL call; the block's binding is 0.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ubo) };
        let before = steady(false).uniforms;
        assert!(before.contains(&OLD[0]), "{before:?}");
        s.a_changes(|| write(ubo, &[NEW; 4], how));
        // SAFETY: as above.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ubo) };
        let after = steady(false).uniforms;
        assert!(after.windows(4).any(|w| w == NEW), "{how:?}: {after:?}");
        assert!(!after.contains(&OLD[0]), "{how:?}: {after:?}");
    }
}

/* ---- programs --------------------------------------------------------------- */

#[test]
fn the_uniforms_of_a_program() {
    let s = Pair::new();
    let p = plain_program();
    let before = steady(true);
    let count = |d: &Drawn, v: [f32; 4]| d.uniforms.windows(4).filter(|w| *w == v).count();
    assert_eq!((count(&before, OLD), count(&before, NEW)), (2, 0), "one vec4 of each stage");
    for (name, left) in [(c"off", 1), (c"tint", 0)] {
        s.a_changes(|| {
            use_program(p);
            uniform(p, name, NEW);
        });
        use_program(p);
        let after = steady(true);
        assert_eq!((count(&after, OLD), count(&after, NEW)), (left, 2 - left), "{name:?}");
        assert_eq!(Drawn { uniforms: before.uniforms.clone(), ..after }, before, "{name:?}");
    }
}

/// The new link has another fragment shader and reads `p` from another
/// array; its uniforms start at 0.
#[test]
fn a_program_linked_again() {
    let s = Pair::new();
    let (p, old_fs) = program(FS);
    uniform(p, c"off", OLD);
    uniform(p, c"tint", OLD);
    attach_array(1, buffer(&[NEW; VERTICES]));
    let before = steady(true);
    assert_eq!(before.vertices, [OLD; 3]);
    s.a_changes(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glDetachShader(p, old_fs);
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS_RELINKED));
        }
        link(p, 1);
    });
    use_program(p);
    let after = steady(true);
    assert_eq!(after.vertices, [NEW; 3], "the array the new link reads");
    assert!(!after.uniforms.contains(&OLD[0]), "{:?}", after.uniforms);
    /* an arch-7 Mali's record names its code elsewhere */
    assert_eq!(after.fragment_code == before.fragment_code, cfg!(feature = "mali-bifrost"));

    /* and what A then sets in it, a uniform the old link did not have */
    s.a_changes(|| {
        use_program(p);
        uniform(p, c"more", NEW);
    });
    use_program(p);
    let set = steady(true);
    assert!(set.uniforms.windows(4).any(|w| w == NEW), "{:?}", set.uniforms);
    assert_eq!(set.fragment_code, after.fragment_code);
}

/* ---- textures and samplers -------------------------------------------------- */

/// Level 0 of the bound texture: `w` x `h` texels of `v` in `format`.
fn image(format: GLenum, w: GLsizei, h: GLsizei, v: u8) {
    let texels = vec![v; (w * h * 4) as usize];
    let internal = if format == GL_RED { GL_R8 } else { GL_RGBA8 };
    let p = texels.as_ptr().cast();
    // SAFETY: a plain GL call; the texels are enough for either format, whose
    // rows are whole words.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, w, h, 0, format, GL_UNSIGNED_BYTE, p) };
    assert_eq!(error(), GL_NO_ERROR, "the image");
}

fn bind_texture(t: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, t) };
}

fn parameter(pname: GLenum, v: GLenum) {
    // SAFETY: a plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, pname, v as GLint) };
}

/// A 4x4 RGBA texture of one level of OLD, bound, sampled with no mipmaps.
fn texture() -> GLuint {
    let mut t = 0;
    // SAFETY: room for one name.
    unsafe { glGenTextures(1, &mut t) };
    bind_texture(t);
    image(GL_RGBA, 4, 4, OLD_BYTE);
    parameter(GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    parameter(GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    t
}

/// The texture of three equal draws.
fn sampled() -> Sampled {
    steady(false).texture.expect("the draw samples")
}

fn count(s: &Sampled, v: u8) -> usize {
    s.bytes.iter().filter(|&&b| b == v).count()
}

#[test]
fn the_texels_of_a_texture() {
    let s = Pair::new();
    program(FS_TEXTURE);
    let t = texture();
    let before = sampled();
    assert_eq!((before.size, count(&before, OLD_BYTE)), ((4, 4), 64));
    s.a_changes(|| {
        bind_texture(t);
        let texels = [NEW_BYTE; 2 * 4 * 4];
        let p = texels.as_ptr().cast();
        // SAFETY: a plain GL call; 2x4 RGBA texels.
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 2, 0, 2, 4, GL_RGBA, GL_UNSIGNED_BYTE, p) };
    });
    bind_texture(t);
    let after = sampled();
    assert_eq!((count(&after, OLD_BYTE), count(&after, NEW_BYTE)), (32, 32));
    assert_eq!(Sampled { bytes: before.bytes.clone(), ..after }, before);
}

#[test]
fn a_texture_of_another_size_and_format() {
    let s = Pair::new();
    program(FS_TEXTURE);
    let t = texture();
    sampled();
    for (format, w, h) in [(GL_RED, 8, 2), (GL_RGBA, 16, 8)] {
        s.a_changes(|| {
            bind_texture(t);
            image(format, w, h, NEW_BYTE);
        });
        bind_texture(t);
        let after = sampled();
        assert_eq!((after.size, after.incomplete), ((w as u32, h as u32), false));
        let components = if format == GL_RED { 1 } else { 4 };
        assert_eq!(count(&after, NEW_BYTE), (w * h * components) as usize, "{after:?}");
        assert_eq!(count(&after, OLD_BYTE), 0, "{after:?}");
    }
}

#[test]
fn a_parameter_that_completes_a_texture_or_not() {
    let s = Pair::new();
    program(FS_TEXTURE);
    let t = texture();
    assert!(!sampled().incomplete);
    let mipmapped = (GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST);
    let one_level = (GL_TEXTURE_MAX_LEVEL, 0);
    for ((pname, v), incomplete) in [(mipmapped, true), (one_level, false)] {
        s.a_changes(|| {
            bind_texture(t);
            parameter(pname, v);
        });
        bind_texture(t);
        assert_eq!(sampled().incomplete, incomplete, "{pname:#x}");
    }
}

#[test]
fn a_generated_mipmap_chain() {
    let s = Pair::new();
    program(FS_TEXTURE);
    let t = texture();
    parameter(GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST);
    assert!(sampled().incomplete, "no chain yet");
    for v in [OLD_BYTE, NEW_BYTE] {
        s.a_changes(|| {
            bind_texture(t);
            let texels = [v; 4 * 4 * 4];
            let p = texels.as_ptr().cast();
            // SAFETY: plain GL calls; 4x4 RGBA texels.
            unsafe {
                glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, p);
                glGenerateMipmap(GL_TEXTURE_2D);
            }
        });
        bind_texture(t);
        let after = sampled();
        assert_eq!((after.incomplete, after.levels), (false, 3));
        let other = if v == OLD_BYTE { NEW_BYTE } else { OLD_BYTE };
        assert_eq!((count(&after, v), count(&after, other)), ((16 + 4 + 1) * 4, 0), "every level: {after:?}");
    }
}

#[test]
fn a_sampler_parameter() {
    let s = Pair::new();
    program(FS_TEXTURE);
    texture();
    let mut sampler = 0;
    // SAFETY: room for one name.
    unsafe { glGenSamplers(1, &mut sampler) };
    let set = |pname, v: GLenum| {
        // SAFETY: a plain GL call.
        unsafe { glSamplerParameteri(sampler, pname, v as GLint) };
    };
    let bind = || {
        // SAFETY: a plain GL call.
        unsafe { glBindSampler(0, sampler) };
    };
    bind();
    set(GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    set(GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    let before = sampled();
    assert!(!before.incomplete && !before.mag_linear);
    s.a_changes(|| set(GL_TEXTURE_MAG_FILTER, GL_LINEAR));
    bind();
    assert_eq!(sampled(), Sampled { mag_linear: true, ..before });
    s.a_changes(|| set(GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR));
    bind();
    assert!(sampled().incomplete, "a mipmap filter on a texture of one level");
}

/* ---- attachments ------------------------------------------------------------ */

/// Colour attachment 0 of B's framebuffer gets storage of another size in A,
/// then none, then some again. `storage` specifies `name`, `attach` attaches
/// it to the bound framebuffer.
fn an_attachment(name: GLuint, s: &Pair, storage: impl Fn(GLsizei, GLsizei), attach: impl Fn()) {
    let status = || {
        // SAFETY: a plain GL call.
        unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
    };
    let mut fb = 0;
    plain_program();
    storage(16, 16);
    // SAFETY: room for one name.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    attach();
    assert_eq!((status(), error()), (GL_FRAMEBUFFER_COMPLETE, GL_NO_ERROR), "object {name}");
    let before = steady(true).target;
    assert_eq!((before.1, before.2), (16, 16));

    for (w, h) in [(8, 4), (0, 0), (32, 16)] {
        s.a_changes(|| storage(w, h));
        attach();
        if w == 0 {
            assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "no storage");
            elements();
            assert_eq!(error(), GL_INVALID_FRAMEBUFFER_OPERATION);
            continue;
        }
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
        let now = steady(true).target;
        assert_eq!((now.1, now.2), (w as u32, h as u32));
        assert!(storage_size(now.0) >= (w * h * 4) as usize, "the storage it has now");
    }
}

#[test]
fn the_storage_of_a_renderbuffer_attachment() {
    let s = Pair::new();
    let mut r = 0;
    // SAFETY: room for one name.
    unsafe { glGenRenderbuffers(1, &mut r) };
    // SAFETY: plain GL calls.
    let storage = |w, h| unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w, h);
    };
    // SAFETY: a plain GL call.
    let attach = || unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, r) };
    an_attachment(r, &s, storage, attach);
}

#[test]
fn the_storage_of_a_texture_attachment() {
    let s = Pair::new();
    let t = texture();
    let storage = |w, h| {
        bind_texture(t);
        image(GL_RGBA, w, h, OLD_BYTE);
    };
    // SAFETY: a plain GL call.
    let attach = || unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0) };
    an_attachment(t, &s, storage, attach);
}
