// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Buffer objects belong to the share group and their bindings to the context
//! (ES 3.0 2.6.1 and appendix D; issue #31166). A buffer deleted in one
//! context loses its name for the whole group and its bindings in that
//! context; the object lives on, with its bytes, while another context of the
//! group has it on a binding point, a vertex attribute or an indexed point, or
//! in a vertex array or transform feedback object, bound or not (D.1.2). Its
//! slot is given to no new buffer before the last of them lets go, which
//! gives the storage back, and so does the end of the context that holds it.
//!
//! The back end is a stand-in that keeps what the last draw reads: the first
//! vertex, the indices and the uniform words. Freed storage is overwritten and
//! never reused. The GL core is the real one. The uniform-buffer and transform
//! feedback cases are ES 3.0 only; the others run on the ES 2.0 report too.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_buffer_share_group
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-powervr,shaderc-online,report-es2

#![cfg(all(feature = "host-test", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend, GLES_SURF_RGBA8888};
use yakogl::gl::buffer::*;
use yakogl::gl::buffer_table;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext, GROUP_NONE};
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vao::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ------------------------------------- */

/// What the last draw reads.
#[derive(Clone, Debug, Default)]
struct Read {
    vertex: [f32; 4],
    indices: Vec<u16>,
    /// The uniform words of both stages and the uniform-buffer ranges the
    /// shaders read in place.
    uniforms: Vec<f32>,
}

static SEEN: Mutex<Option<Read>> = Mutex::new(None);
/// The storages in use, by address.
static LIVE: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}

/// `n` values at `cpu`, or at the device address `gpu` (the stand-in's
/// storage has the same address for both) where the CPU view is null.
///
/// # Safety
/// The one that is used holds `n` values.
unsafe fn words<T: Copy>(cpu: *const c_void, gpu: u64, n: usize) -> Vec<T> {
    let p = if cpu.is_null() { gpu as *const T } else { cpu as *const T };
    if p.is_null() {
        return Vec::new();
    }
    // SAFETY: the caller's contract.
    (0..n).map(|i| unsafe { p.add(i).read_unaligned() }).collect()
}

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a live job whose pointers hold what it says.
    unsafe {
        let d = &*d;
        let a = &d.attribs[0];
        let mut r = Read::default();
        r.vertex.copy_from_slice(&words::<f32>(a.cpu, a.buffer_gpu + u64::from(a.offset), 4));
        if d.index_size == 2 {
            r.indices = words(d.index_cpu, d.index_buf_gpu, d.index_count as usize);
        }
        r.uniforms = words(d.vs_uniform_cpu, 0, d.vs_uniform_dwords.into());
        r.uniforms.extend(words::<f32>(d.fs_uniform_cpu, 0, d.fs_uniform_dwords.into()));
        for u in d.vs_ubos[..d.num_vs_ubos.into()].iter().chain(&d.fs_ubos[..d.num_fs_ubos.into()]) {
            r.uniforms.extend(words::<f32>(u.cpu, u.gpu, u.bytes as usize / 4));
        }
        *lock(&SEEN) = Some(r);
    }
    0
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-buffer-share-group".as_ptr() as *const c_char,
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

unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    /* on a page, as a back end that lays storage out itself asks */
    let words = vec![0u64; (size + 4096).div_ceil(8)];
    let base = Box::leak(words.into_boxed_slice()).as_mut_ptr() as usize;
    let cpu = base.next_multiple_of(4096) as *mut c_void;
    lock(&LIVE).push(cpu as u64);
    // SAFETY: `out` is the core's.
    unsafe { *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu } };
    0
}
unsafe extern "C" fn o_gpu_free(m: *mut OsalGpuMem) -> i32 {
    // SAFETY: a storage `o_gpu_alloc` made, whose memory is never given back.
    let m = unsafe { &mut *m };
    let mut live = lock(&LIVE);
    let at = live.iter().position(|&g| g == m.gpu).expect("a storage is freed once");
    live.remove(at);
    // SAFETY: as above, `size` bytes.
    unsafe { core::ptr::write_bytes(m.cpu as *mut u8, 0xee, m.size) };
    0
}
unsafe extern "C" fn o_cache(_cpu: *mut c_void, _n: usize) {}

static OSAL: OsalOps = OsalOps {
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

/* ---- contexts --------------------------------------------------------------- */

static SERIAL: Mutex<()> = Mutex::new(());

/// One test at a time, on the stand-ins.
fn rig() -> MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &BACKEND;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
    }
    g
}

/// A context, destroyed when the value goes.
struct Ctx(*mut GlContext);

impl Ctx {
    /// A new context in share group `group` (`GROUP_NONE`: its own), current.
    fn new(group: u8) -> Ctx {
        const SIDE: u32 = 16;
        let mut m = OsalGpuMem::ZERO;
        // SAFETY: a live descriptor of a surface of SIDE x SIDE RGBA8888
        // texels, never freed.
        let c = unsafe {
            assert_eq!(o_gpu_alloc(0, (SIDE * SIDE * 4) as usize, 0, &mut m), 0);
            context::gl_context_create_for_surface(&mut m, SIDE, SIDE, GLES_SURF_RGBA8888, 1, group)
        };
        assert!(!c.is_null(), "no context");
        Ctx(c)
    }

    fn group(&self) -> u8 {
        // SAFETY: live until the drop.
        unsafe { (*self.0).group }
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

/* ---- GL plumbing ------------------------------------------------------------ */

const OLD: [f32; 4] = [0.25, 0.5, 0.75, 1.0];
const NEW: [f32; 4] = [-0.25, -0.5, -0.75, 1.0];

fn error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// A new buffer with `data`, bound to nothing.
fn buffer<T: Copy>(data: &[T]) -> GLuint {
    let mut b = 0;
    // SAFETY: room for one name; `data` is valid for its size.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glBufferData(GL_ARRAY_BUFFER, size_of_val(data) as GLsizeiptr, data.as_ptr().cast(), GL_STATIC_DRAW);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
    }
    assert_eq!(error(), GL_NO_ERROR, "a buffer");
    b
}

/// A new buffer of three equal vertices.
fn vertices(v: [f32; 4]) -> GLuint {
    buffer(&[v; 3])
}

fn bind(target: GLenum, b: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindBuffer(target, b) };
}

fn delete(b: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteBuffers(1, &b) };
}

fn is_buffer(b: GLuint) -> bool {
    // SAFETY: a plain GL call.
    unsafe { glIsBuffer(b) == GL_TRUE_B }
}

fn geti(pname: GLenum) -> GLuint {
    let mut v = [-1; 4];
    // SAFETY: room for what any query here writes.
    unsafe { glGetIntegerv(pname, v.as_mut_ptr()) };
    v[0] as GLuint
}

/// The buffer vertex attribute 0 names.
fn attrib_buffer() -> GLuint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetVertexAttribiv(0, GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING, &mut v) };
    v as GLuint
}

/// The address of buffer `b`'s storage.
fn storage(c: &Ctx, b: GLuint) -> u64 {
    buffer_table::live(c.group(), b).expect("a buffer").mem.gpu
}

fn is_live(storage: u64) -> bool {
    lock(&LIVE).contains(&storage)
}

/// Attribute 0 reads buffer `b`, which is then bound to no other point.
fn attach(b: GLuint) {
    // SAFETY: plain GL calls; the pointer is an offset into the buffer.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glBindBuffer(GL_ARRAY_BUFFER, 0);
    }
    assert_eq!(error(), GL_NO_ERROR, "attach");
}

fn gen_array() -> GLuint {
    let mut v = 0;
    // SAFETY: room for one name.
    unsafe { glGenVertexArraysOES(1, &mut v) };
    assert_ne!(v, 0);
    v
}

fn bind_array(v: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindVertexArrayOES(v) };
}

const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";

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

/// A program whose attribute `p` is 0, linked after `before`.
fn program_with(vs: &str, fs: &str, before: impl Fn(GLuint)) -> GLuint {
    let mut ok = 0;
    // SAFETY: plain GL calls.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        before(p);
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        p
    };
    assert_eq!((ok, error()), (1, GL_NO_ERROR), "the program");
    p
}

fn program() -> GLuint {
    program_with(VS, FS, |_| ())
}

/// What `call`, a draw with `program`, reads.
fn read(program: GLuint, call: impl Fn()) -> Read {
    *lock(&SEEN) = None;
    // SAFETY: plain GL calls.
    unsafe {
        glViewport(0, 0, 16, 16);
        glUseProgram(program);
    }
    call();
    assert_eq!(error(), GL_NO_ERROR, "draw");
    lock(&SEEN).clone().expect("the draw reached the back end")
}

/// The first vertex a draw of attribute 0's array reads.
fn drawn(program: GLuint) -> [f32; 4] {
    // SAFETY: a plain GL call.
    read(program, || unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) }).vertex
}

static CLIENT: [[f32; 4]; 3] = [[0.0, 0.0, 0.0, 1.0]; 3];

/// The indices a draw reads from the element array buffer, its vertices from
/// client memory.
fn drawn_indices(program: GLuint) -> Vec<u16> {
    // SAFETY: plain GL calls; CLIENT is a static of three vertices.
    read(program, || unsafe {
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, CLIENT.as_ptr().cast());
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null());
    })
    .indices
}

/* ---- the tests -------------------------------------------------------------- */

/// (a), (d), (e): the array of a draw in the other context.
#[test]
fn a_context_draws_the_vertex_buffer_another_one_deleted() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let program = program();
    let old = vertices(OLD);
    let b = Ctx::new(a.group());
    attach(old);
    assert_eq!(drawn(program), OLD);

    a.current();
    attach(old);
    bind(GL_ARRAY_BUFFER, old);
    bind(GL_ELEMENT_ARRAY_BUFFER, old);
    let kept = storage(&a, old);
    delete(old);
    assert_eq!((geti(GL_ARRAY_BUFFER_BINDING), geti(GL_ELEMENT_ARRAY_BUFFER_BINDING), attrib_buffer()), (0, 0, 0));
    assert!(!is_buffer(old), "the name goes at once");
    let new = vertices(NEW);

    b.current();
    assert!(!is_buffer(old) || old == new, "in the whole group");
    assert_eq!(drawn(program), OLD, "the draw reads the deleted buffer, not the one made after it");
    assert_ne!(old, new, "the object is in use, so its slot is not given out again");
    delete(old);
    assert_eq!(drawn(program), OLD, "a second delete names nothing");

    assert!(is_live(kept));
    attach(new);
    assert!(!is_live(kept), "the last holder let go");
    assert_eq!(drawn(program), NEW);
    assert_eq!(vertices(OLD), old, "and the slot is free");
    assert_eq!(error(), GL_NO_ERROR);
}

/// (b): the element array buffer.
#[test]
fn a_context_draws_the_indices_another_one_deleted() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let program = program();
    let old = buffer(&[0u16, 1, 2]);
    let b = Ctx::new(a.group());
    bind(GL_ELEMENT_ARRAY_BUFFER, old);
    a.current();
    let kept = storage(&a, old);
    delete(old);
    let new = buffer(&[2u16, 1, 0]);
    b.current();
    assert_eq!(drawn_indices(program), [0, 1, 2]);
    bind(GL_ELEMENT_ARRAY_BUFFER, new);
    assert!(!is_live(kept), "the last holder let go");
    assert_eq!(drawn_indices(program), [2, 1, 0]);
    assert_eq!(error(), GL_NO_ERROR);
}

/// (e): every binding point holds the buffer, and its rebinding lets go.
#[test]
fn every_binding_point_of_another_context_holds_the_buffer() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let b = Ctx::new(a.group());
    let es3 = [
        GL_PIXEL_PACK_BUFFER,
        GL_PIXEL_UNPACK_BUFFER,
        GL_COPY_READ_BUFFER,
        GL_COPY_WRITE_BUFFER,
        GL_UNIFORM_BUFFER,
        GL_TRANSFORM_FEEDBACK_BUFFER,
    ];
    let es3 = if cfg!(feature = "report-es2") { &es3[..0] } else { &es3[..] };
    for &target in [GL_ARRAY_BUFFER, GL_ELEMENT_ARRAY_BUFFER].iter().chain(es3) {
        a.current();
        let old = vertices(OLD);
        b.current();
        bind(target, old);
        a.current();
        let kept = storage(&a, old);
        delete(old);
        assert!(is_live(kept), "{target:#x} holds it");
        let new = vertices(NEW);
        assert_ne!(new, old, "{target:#x}");
        b.current();
        /* the object can still be used through the binding */
        // SAFETY: OLD holds 16 bytes.
        unsafe { glBufferSubData(target, 16, 16, NEW.as_ptr().cast()) };
        // SAFETY: a live storage of 48 bytes.
        assert_eq!(unsafe { words::<[f32; 4]>(core::ptr::null(), kept, 3) }, [OLD, NEW, OLD], "{target:#x}");
        bind(target, 0);
        assert!(!is_live(kept), "{target:#x} let go");
        delete(new);
        assert_eq!(error(), GL_NO_ERROR);
    }
}

/// (c): a vertex array object that is not bound.
#[test]
fn a_vertex_array_of_another_context_holds_the_buffers() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let program = program();
    let (old, indices) = (vertices(OLD), buffer(&[0u16, 1, 2]));
    let b = Ctx::new(a.group());
    let v = gen_array();
    bind_array(v);
    attach(old);
    bind(GL_ELEMENT_ARRAY_BUFFER, indices);
    bind_array(0);
    a.current();
    let kept = [storage(&a, old), storage(&a, indices)];
    delete(old);
    delete(indices);
    let new = [vertices(NEW), buffer(&[2u16, 1, 0])];
    assert!(!new.contains(&old) && !new.contains(&indices));
    b.current();
    bind_array(v);
    // SAFETY: the indices are in the element array buffer.
    let r = read(program, || unsafe { glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, core::ptr::null()) });
    assert_eq!((r.vertex, r.indices), (OLD, vec![0, 1, 2]));
    bind_array(0);
    assert!(kept.iter().all(|&k| is_live(k)));
    // SAFETY: one name.
    unsafe { glDeleteVertexArraysOES(1, &v) };
    assert!(!kept.iter().any(|&k| is_live(k)), "the array was the last holder");
    assert_eq!(error(), GL_NO_ERROR);
}

/// The deleted name bound again is a new buffer; the holders in the other
/// context follow the deleted one to the slot it moves to.
#[test]
fn the_holders_of_another_context_follow_when_the_name_is_bound_again() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let program = program();
    let old = vertices(OLD);
    let b = Ctx::new(a.group());
    let v = gen_array();
    bind_array(v);
    attach(old);
    bind_array(0);
    attach(old);
    bind(GL_ARRAY_BUFFER, old);
    a.current();
    let kept = storage(&a, old);
    delete(old);
    // SAFETY: three vertices.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, old);
        glBufferData(GL_ARRAY_BUFFER, 48, [NEW; 3].as_ptr().cast(), GL_STATIC_DRAW);
    }
    assert!(is_buffer(old), "a new buffer under the old name");
    b.current();
    assert!(is_buffer(old));
    assert_eq!(drawn(program), OLD, "the live attribute");
    bind_array(v);
    assert_eq!(drawn(program), OLD, "the array object");
    bind_array(0);

    /* let go one by one: the array object, the attribute, the binding */
    // SAFETY: one name.
    unsafe { glDeleteVertexArraysOES(1, &v) };
    // SAFETY: an offset into the bound buffer, no client memory.
    unsafe { glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null()) };
    assert!(is_live(kept));
    bind(GL_ARRAY_BUFFER, old);
    assert!(is_live(kept), "the attribute holds it");
    // SAFETY: as above.
    unsafe { glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null()) };
    assert!(!is_live(kept));
    assert_eq!(drawn(program), NEW);
    assert_eq!(error(), GL_NO_ERROR);
}

/// (e): the context that holds the buffer goes, and the one that deleted it.
#[test]
fn a_context_that_goes_lets_go_of_a_deleted_buffer() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (bound, attached, arrayed) = (vertices(OLD), vertices(OLD), vertices(OLD));
    let named = vertices(OLD);
    let b = Ctx::new(a.group());
    let v = gen_array();
    bind_array(v);
    attach(arrayed);
    bind_array(0);
    attach(attached);
    bind(GL_ELEMENT_ARRAY_BUFFER, named);
    bind(GL_ARRAY_BUFFER, bound);
    a.current();
    let kept = [bound, attached, arrayed].map(|h| storage(&a, h));
    for h in [bound, attached, arrayed] {
        delete(h);
    }
    assert!(kept.iter().all(|&k| is_live(k)));
    drop(b);
    a.current();
    assert!(!kept.iter().any(|&k| is_live(k)), "no context holds them any more");
    assert!(is_buffer(named) && is_live(storage(&a, named)), "a buffer with a name stays");

    /* the same slots again: a new context holds nothing of the old one's */
    let again = [vertices(NEW), vertices(NEW), vertices(NEW)];
    assert_eq!(again, [bound, attached, arrayed]);
    let b = Ctx::new(a.group());
    assert_eq!((geti(GL_ARRAY_BUFFER_BINDING), attrib_buffer()), (0, 0));
    attach(again[0]);

    /* the context that deletes a buffer goes before the one that holds it */
    a.current();
    let kept = storage(&a, again[0]);
    delete(again[0]);
    drop(a);
    b.current();
    assert!(is_live(kept), "the holder is still there");
    attach(named);
    assert!(!is_live(kept));
    let named = storage(&b, named);
    drop(b);
    assert!(!is_live(named), "the group's buffers go with its last context");
}

/// A deleted buffer the group's last context still holds goes once, with the
/// group, and marks no buffer of the next one.
#[test]
fn a_reused_group_slot_marks_no_buffer_as_deleted() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (group, old) = (a.group(), vertices(OLD));
    let b = Ctx::new(group);
    attach(old);
    a.current();
    let kept = storage(&a, old);
    delete(old);
    drop(a);
    drop(b);
    assert!(!is_live(kept));
    let a = Ctx::new(GROUP_NONE);
    let new = vertices(NEW);
    assert_eq!((a.group(), new), (group, old), "the slots are used again, or this proves nothing");
    let kept = storage(&a, new);
    bind(GL_ARRAY_BUFFER, new);
    assert_eq!(storage(&a, new), kept, "the name is still that buffer");
    delete(new);
    assert!(!is_live(kept));
    assert_eq!(error(), GL_NO_ERROR);
}

/// (f): the same number in another share group is another buffer.
#[test]
fn a_context_of_another_group_is_not_affected() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let pa = program();
    let ours = vertices(OLD);
    attach(ours);
    let b = Ctx::new(GROUP_NONE);
    assert_ne!(a.group(), b.group());
    let pb = program();
    let theirs = vertices(NEW);
    assert_eq!(ours, theirs, "one number in both groups, or this proves nothing");
    attach(theirs);
    a.current();
    let kept = storage(&a, ours);
    delete(ours);
    assert!(!is_live(kept), "a holder of the same number in another group does not keep it");
    assert_eq!(vertices(OLD), ours);
    b.current();
    assert!(is_buffer(theirs));
    assert_eq!((attrib_buffer(), drawn(pb)), (theirs, NEW));
    a.current();
    attach(ours);
    drop(b);
    a.current();
    assert_eq!(drawn(pa), OLD);
    assert_eq!(error(), GL_NO_ERROR);
}

/// A buffer deleted while mapped: what was written reaches the storage the
/// other context goes on reading, and the mapping is over.
#[test]
fn a_mapped_buffer_deleted_keeps_its_bytes_for_the_other_context() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let program = program();
    let old = vertices(OLD);
    let b = Ctx::new(a.group());
    attach(old);
    a.current();
    bind(GL_ARRAY_BUFFER, old);
    // SAFETY: the mapping holds the 48 bytes of the buffer.
    unsafe {
        let p = glMapBufferOES(GL_ARRAY_BUFFER, GL_WRITE_ONLY_OES) as *mut [f32; 4];
        assert!(!p.is_null());
        p.write_unaligned(NEW);
    }
    delete(old);
    let other = vertices(OLD);
    assert_ne!(other, old);
    b.current();
    assert_eq!(drawn(program), NEW);
    assert_eq!(error(), GL_NO_ERROR);
}

#[cfg(not(feature = "report-es2"))]
mod es3 {
    use super::*;
    use yakogl::gl::es3::*;

    const VS: &str = "#version 300 es\nin vec4 p;\nout vec4 v;\nvoid main() { v = p; gl_Position = p; }\n";
    const FS: &str = "#version 300 es\nprecision highp float;\nlayout(std140) uniform B { vec4 u; };\n\
                      in vec4 v;\nout vec4 c;\nvoid main() { c = u + v; }\n";

    fn point(target: GLenum, index: GLuint) -> GLuint {
        let mut v = [-1; 4];
        // SAFETY: room for the value.
        unsafe { glGetIntegeri_v(target, index, v.as_mut_ptr()) };
        v[0] as GLuint
    }

    /// Does a draw read `v` from its uniform block?
    fn block_is(program: GLuint, v: [f32; 4]) -> bool {
        attach(0);
        // SAFETY: plain GL calls; CLIENT is a static of three vertices.
        let r = read(program, || unsafe {
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, CLIENT.as_ptr().cast());
            glDrawArrays(GL_TRIANGLES, 0, 3);
        });
        r.uniforms.windows(4).any(|w| w == v)
    }

    /// (b), (d), (e): an indexed uniform-buffer point.
    #[test]
    fn a_uniform_block_reads_the_buffer_another_context_deleted() {
        let _rig = rig();
        let a = Ctx::new(GROUP_NONE);
        let program = program_with(VS, FS, |_| ());
        let old = buffer(&OLD);
        // SAFETY: a plain GL call.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, old) };
        let b = Ctx::new(a.group());
        // SAFETY: as above.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, old) };
        bind(GL_UNIFORM_BUFFER, 0); /* only the indexed point holds it */
        assert!(block_is(program, OLD));

        a.current();
        let kept = storage(&a, old);
        delete(old);
        assert_eq!((point(GL_UNIFORM_BUFFER_BINDING, 0), geti(GL_UNIFORM_BUFFER_BINDING)), (0, 0));
        let new = buffer(&NEW);
        b.current();
        assert!(block_is(program, OLD), "the block reads the deleted buffer");
        assert!(!block_is(program, NEW));

        /* the name bound again: the point follows the deleted buffer */
        a.current();
        bind(GL_ARRAY_BUFFER, old);
        b.current();
        assert!(block_is(program, OLD));
        assert!(is_live(kept));

        // SAFETY: a plain GL call.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, new) };
        assert!(!is_live(kept), "the last holder let go");
        assert!(block_is(program, NEW));
        assert_eq!(error(), GL_NO_ERROR);
    }

    /// A deleted buffer on uniform point 0 of the current context, which is
    /// the only holder: its name and its storage.
    fn only_on_a_point(a: &Ctx, b: &Ctx) -> (GLuint, u64) {
        a.current();
        let old = buffer(&OLD);
        b.current();
        // SAFETY: a plain GL call.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, old) };
        bind(GL_UNIFORM_BUFFER, 0);
        a.current();
        let kept = storage(a, old);
        delete(old);
        b.current();
        assert!(is_live(kept));
        (old, kept)
    }

    /// The call that replaces a point frees what only that point held, with
    /// no bind or delete after it.
    #[test]
    fn replacing_the_last_uniform_point_frees_a_deleted_buffer_at_once() {
        let _rig = rig();
        let a = Ctx::new(GROUP_NONE);
        let b = Ctx::new(a.group());
        let other = buffer(&[OLD, NEW]);
        let replace: [(&str, &dyn Fn(GLuint)); 4] = [
            // SAFETY: plain GL calls, here and below.
            ("Base", &|_| unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, other) }),
            ("Range", &|_| unsafe { glBindBufferRange(GL_UNIFORM_BUFFER, 0, other, 0, 16) }),
            ("Base of 0", &|_| unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, 0) }),
            /* the deleted name is a new buffer: the deleted one moves first */
            ("its name again", &|old| unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, old) }),
        ];
        for (what, call) in replace {
            let (old, kept) = only_on_a_point(&a, &b);
            call(old);
            assert!(!is_live(kept), "{what}");
            bind(GL_UNIFORM_BUFFER, 0);
            assert_eq!(error(), GL_NO_ERROR, "{what}");
        }
    }

    /// Two points of one context: the buffer goes with the second.
    #[test]
    fn a_deleted_buffer_stays_while_another_uniform_point_has_it() {
        let _rig = rig();
        let a = Ctx::new(GROUP_NONE);
        let other = buffer(&NEW);
        let b = Ctx::new(a.group());
        a.current();
        let old = buffer(&OLD);
        b.current();
        // SAFETY: plain GL calls.
        unsafe {
            glBindBufferBase(GL_UNIFORM_BUFFER, 0, old);
            glBindBufferBase(GL_UNIFORM_BUFFER, 1, old);
        }
        bind(GL_UNIFORM_BUFFER, 0);
        a.current();
        let kept = storage(&a, old);
        delete(old);
        b.current();
        // SAFETY: a plain GL call.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, other) };
        assert!(is_live(kept), "point 1 holds it");
        // SAFETY: as above.
        unsafe { glBindBufferRange(GL_UNIFORM_BUFFER, 1, other, 0, 16) };
        assert!(!is_live(kept));
        assert_eq!(error(), GL_NO_ERROR);
    }

    /// A vertex array of the context that replaces its point, or of the one
    /// that deleted the buffer, goes on holding it.
    #[test]
    fn a_deleted_buffer_stays_in_a_vertex_array_when_its_uniform_point_goes() {
        let _rig = rig();
        let a = Ctx::new(GROUP_NONE);
        let other = buffer(&NEW);
        let b = Ctx::new(a.group());
        for (what, arrayed_in) in [("the same context", &b), ("another context", &a)] {
            a.current();
            let old = buffer(&OLD);
            arrayed_in.current();
            let v = gen_array();
            bind_array(v);
            attach(old);
            bind_array(0);
            b.current();
            // SAFETY: a plain GL call.
            unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, old) };
            bind(GL_UNIFORM_BUFFER, 0);
            a.current();
            let kept = storage(&a, old);
            delete(old);
            b.current();
            // SAFETY: a plain GL call.
            unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, other) };
            assert!(is_live(kept), "{what}: the array holds it");
            arrayed_in.current();
            // SAFETY: one name.
            unsafe { glDeleteVertexArraysOES(1, &v) };
            assert!(!is_live(kept), "{what}");
            assert_eq!(error(), GL_NO_ERROR, "{what}");
        }
    }

    /// A new range of the buffer a point already has frees nothing, whether
    /// the buffer has its name or another point of another context holds it.
    #[test]
    fn a_range_change_on_the_same_buffer_frees_nothing() {
        let _rig = rig();
        let a = Ctx::new(GROUP_NONE);
        let program = program_with(VS, FS, |_| ());
        let b = Ctx::new(a.group());
        let old = buffer(&[OLD, NEW]);
        let kept = storage(&b, old);
        // SAFETY: plain GL calls.
        unsafe {
            glBindBufferRange(GL_UNIFORM_BUFFER, 0, old, 0, 32);
            glBindBufferRange(GL_UNIFORM_BUFFER, 0, old, 0, 16);
        }
        assert!(is_live(kept) && is_buffer(old));
        assert_eq!(point(GL_UNIFORM_BUFFER_BINDING, 0), old);
        assert!(block_is(program, OLD));

        a.current();
        // SAFETY: a plain GL call.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, old) };
        delete(old);
        b.current();
        assert!(is_live(kept), "the point of the other context holds it");
        assert!(block_is(program, OLD));
        assert_eq!(error(), GL_NO_ERROR);
    }

    /// (e): a context goes while an indexed point of it holds the buffer.
    #[test]
    fn a_context_that_goes_lets_go_of_its_indexed_points() {
        let _rig = rig();
        let a = Ctx::new(GROUP_NONE);
        let (uniform, feedback) = (buffer(&OLD), buffer(&OLD));
        let b = Ctx::new(a.group());
        // SAFETY: plain GL calls.
        unsafe {
            glBindBufferBase(GL_UNIFORM_BUFFER, 3, uniform);
            glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 1, feedback);
        }
        bind(GL_UNIFORM_BUFFER, 0);
        bind(GL_TRANSFORM_FEEDBACK_BUFFER, 0);
        a.current();
        let kept = [storage(&a, uniform), storage(&a, feedback)];
        delete(uniform);
        delete(feedback);
        assert!(kept.iter().all(|&k| is_live(k)));
        drop(b);
        assert!(!kept.iter().any(|&k| is_live(k)));
        a.current();
        assert_eq!([buffer(&NEW), buffer(&NEW)], [uniform, feedback], "and the slots are free");
        assert_eq!(error(), GL_NO_ERROR);
    }

    /// (c): a transform feedback object that is not bound captures into the
    /// deleted buffer, not into the one made after it.
    #[test]
    fn a_transform_feedback_object_of_another_context_holds_the_buffer() {
        let _rig = rig();
        let a = Ctx::new(GROUP_NONE);
        let fs = "#version 300 es\nprecision highp float;\nin vec4 v;\nout vec4 c;\nvoid main() { c = v; }\n";
        let program = program_with(VS, fs, |p| {
            // SAFETY: one NUL-terminated name.
            unsafe { glTransformFeedbackVaryings(p, 1, [c"v".as_ptr()].as_ptr(), GL_INTERLEAVED_ATTRIBS) }
        });
        let old = vertices(OLD);
        let b = Ctx::new(a.group());
        let mut t = 0;
        // SAFETY: room for one name.
        unsafe {
            glGenTransformFeedbacks(1, &mut t);
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, t);
            glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, old);
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, 0);
        }
        bind(GL_TRANSFORM_FEEDBACK_BUFFER, 0);
        a.current();
        let kept = storage(&a, old);
        delete(old);
        let new = vertices(NEW);
        assert_ne!(new, old);
        let other = storage(&a, new);

        b.current();
        // SAFETY: plain GL calls; CLIENT is a static of three vertices.
        unsafe {
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, t);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, CLIENT.as_ptr().cast());
            glUseProgram(program);
            glBeginTransformFeedback(GL_POINTS);
            glDrawArrays(GL_POINTS, 0, 3);
            glEndTransformFeedback();
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, 0);
            assert_eq!(error(), GL_NO_ERROR, "the capture");
            assert_eq!(words::<[f32; 4]>(core::ptr::null(), kept, 3), CLIENT);
            assert_eq!(words::<[f32; 4]>(core::ptr::null(), other, 3), [NEW; 3]);
            assert!(is_live(kept));
            glDeleteTransformFeedbacks(1, &t);
        }
        assert!(!is_live(kept), "the object was the last holder");
        assert_eq!(error(), GL_NO_ERROR);
    }
}
