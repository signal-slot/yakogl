// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A deleted buffer's storage goes with the last context that holds it,
//! whatever the other contexts of the share group have called (ES 3.0
//! appendix D.1.3). Context A holds the buffer in a vertex array or transform
//! feedback object that is not bound, deletes it and is destroyed; context B
//! of the group has never bound or deleted a buffer, or is an EGLContext that
//! was never made current and so only a reference to the group.
//! es3_buffer_share_group has the contexts that use buffers themselves.
//!
//! Nothing is drawn: the storages the GL core has allocated are the result.
//! A storage is known by its address, and no address is used twice.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_buffer_orphan_share_group
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-bifrost

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend, GLES_SURF_RGBA8888};
use yakogl::gl::buffer::*;
use yakogl::gl::buffer_table;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext, GROUP_NONE};
use yakogl::gl::es3::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vao::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ------------------------------------- */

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

unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
    0
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-buffer-orphan-share-group".as_ptr() as *const c_char,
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

fn error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// A new buffer of 48 bytes, bound to nothing, and its storage.
fn buffer(c: &Ctx) -> (GLuint, u64) {
    let mut b = 0;
    // SAFETY: room for one name; no data is read.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glBufferData(GL_ARRAY_BUFFER, 48, core::ptr::null(), GL_STATIC_DRAW);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
    }
    assert_eq!(error(), GL_NO_ERROR, "a buffer");
    (b, buffer_table::live(c.group(), b).expect("a buffer").mem.gpu)
}

fn delete(b: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteBuffers(1, &b) };
    assert_eq!(error(), GL_NO_ERROR, "delete");
}

fn is_live(storage: u64) -> bool {
    lock(&LIVE).contains(&storage)
}

/// A kind of object that holds a buffer while it is not bound.
#[derive(Clone, Copy, Debug)]
enum Holder {
    Attribute,
    Elements,
    Feedback,
}

const HOLDERS: [Holder; 3] = [Holder::Attribute, Holder::Elements, Holder::Feedback];

/// A new object of the current context has `b`, and neither is bound.
fn hold(holder: Holder, b: GLuint) {
    let mut o = 0;
    // SAFETY: room for one name; the pointer is an offset into the buffer.
    unsafe {
        match holder {
            Holder::Attribute | Holder::Elements => {
                glGenVertexArraysOES(1, &mut o);
                glBindVertexArrayOES(o);
                if let Holder::Elements = holder {
                    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, b);
                } else {
                    glBindBuffer(GL_ARRAY_BUFFER, b);
                    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
                    glBindBuffer(GL_ARRAY_BUFFER, 0);
                }
                glBindVertexArrayOES(0);
            }
            Holder::Feedback => {
                glGenTransformFeedbacks(1, &mut o);
                glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, o);
                glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, b);
                glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, 0);
                glBindBuffer(GL_TRANSFORM_FEEDBACK_BUFFER, 0);
            }
        }
    }
    assert_ne!(o, 0, "{holder:?}");
    assert_eq!(error(), GL_NO_ERROR, "{holder:?}");
}

/// Context `a` holds a new buffer in an object only, and has deleted it.
fn deleted_and_held(a: &Ctx, holder: Holder) -> u64 {
    a.current();
    let (b, storage) = buffer(a);
    hold(holder, b);
    delete(b);
    assert!(is_live(storage), "{holder:?} holds it");
    storage
}

/* ---- the tests -------------------------------------------------------------- */

/// The fault: B has never called glBindBuffer or glDeleteBuffers.
#[test]
fn a_buffer_goes_with_its_holder_when_the_other_context_has_used_none() {
    let _rig = rig();
    for holder in HOLDERS {
        let a = Ctx::new(GROUP_NONE);
        let b = Ctx::new(a.group());
        let storage = deleted_and_held(&a, holder);
        drop(a);
        assert!(!is_live(storage), "{holder:?}: nothing refers to the buffer any more");
        b.current();
        /* B goes on with a whole table: the slot is a new buffer's */
        let (_, new) = buffer(&b);
        assert!(is_live(new), "{holder:?}");
        drop(b);
        assert!(!is_live(new), "{holder:?}: the group's end");
    }
}

/// The control: B has bound a buffer.
#[test]
fn a_buffer_goes_with_its_holder_when_the_other_context_has_used_one() {
    let _rig = rig();
    for holder in HOLDERS {
        let a = Ctx::new(GROUP_NONE);
        let b = Ctx::new(a.group());
        let (_, named) = buffer(&b);
        let storage = deleted_and_held(&a, holder);
        drop(a);
        assert!(!is_live(storage), "{holder:?}");
        assert!(is_live(named), "{holder:?}: a buffer with a name stays");
    }
}

/// B is an EGLContext that was never current: it has a reference to the share
/// group and no GL context.
#[test]
fn a_buffer_goes_with_its_holder_when_only_a_reference_to_the_group_is_left() {
    let _rig = rig();
    for holder in HOLDERS {
        let a = Ctx::new(GROUP_NONE);
        let group = context::gl_group_alloc(a.group());
        assert_eq!(group, a.group());
        let (_, named) = buffer(&a);
        let storage = deleted_and_held(&a, holder);
        drop(a);
        assert!(!is_live(storage), "{holder:?}");
        assert!(is_live(named), "{holder:?}: a buffer with a name stays");
        context::gl_group_release(group);
        assert!(!is_live(named), "{holder:?}: the group's end");
    }
}

/// The buffer stays while B holds it, in an object or on a binding point, and
/// goes when B does, though the context left then has used no buffer.
#[test]
fn a_buffer_stays_while_the_other_context_holds_it() {
    let _rig = rig();
    for holder in HOLDERS {
        for in_object in [true, false] {
            let a = Ctx::new(GROUP_NONE);
            let b = Ctx::new(a.group());
            a.current();
            let (name, storage) = buffer(&a);
            hold(holder, name);
            b.current();
            if in_object {
                hold(holder, name);
            } else {
                // SAFETY: a plain GL call.
                unsafe { glBindBuffer(GL_COPY_READ_BUFFER, name) };
            }
            a.current();
            delete(name);
            drop(a);
            assert!(is_live(storage), "{holder:?}, in an object: {in_object}: B holds it");
            let _idle = Ctx::new(b.group()); /* in the slot of A */
            assert!(is_live(storage), "{holder:?}, in an object: {in_object}: B still does");
            drop(b);
            assert!(!is_live(storage), "{holder:?}, in an object: {in_object}: B was the last");
        }
    }
}

/// A context of another share group, whose object has a buffer in the same
/// slot, neither keeps the deleted one nor loses its own.
#[test]
fn a_context_of_another_group_keeps_its_own_buffer_only() {
    let _rig = rig();
    for holder in HOLDERS {
        let other = Ctx::new(GROUP_NONE);
        let theirs = deleted_and_held(&other, holder);
        let a = Ctx::new(GROUP_NONE);
        let group = context::gl_group_alloc(a.group());
        assert_ne!(other.group(), group);
        let storage = deleted_and_held(&a, holder);
        drop(a);
        assert!(!is_live(storage), "{holder:?}");
        assert!(is_live(theirs), "{holder:?}");
        context::gl_group_release(group);
        assert!(is_live(theirs), "{holder:?}");
        drop(other);
        assert!(!is_live(theirs), "{holder:?}");
    }
}
