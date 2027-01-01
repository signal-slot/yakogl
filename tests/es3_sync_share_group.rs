// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Sync objects belong to the share group that made them (ES 3.0 2.6.1 and
//! appendix D):
//!
//! - a sync made in one context is seen, waited on, queried and deleted in
//!   another one of the group;
//! - another group does not see it: glIsSync answers GL_FALSE there, the wait,
//!   query and delete calls give GL_INVALID_VALUE and leave it alive;
//! - it outlives the context that made it while the group has one left;
//! - it goes with the last context of its group, and its slot is free again.
//!
//! The back end is a stand-in: the GL core is the real one.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_sync_share_group
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{GlesHeap, YakoglBackend, GLES_SURF_RGBA8888};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext, GROUP_NONE};
use yakogl::gl::es3::*;
use yakogl::gl::high_water::{self, Table};
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ------------------------------------- */

unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-sync-share-group".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_ok),
    shutdown: None,
    draw: None,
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
    // SAFETY: `out` is the core's.
    unsafe { *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu } };
    0
}
unsafe extern "C" fn o_gpu_free(_m: *mut OsalGpuMem) -> i32 {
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

    /// (context slot, share group).
    fn slots(&self) -> (u8, u8) {
        // SAFETY: live until the drop.
        unsafe { ((*self.0).index, (*self.0).group) }
    }

    fn group(&self) -> u8 {
        self.slots().1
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

fn fence() -> GLsync {
    // SAFETY: a plain GL call.
    let s = unsafe { glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0) };
    assert!(!s.is_null(), "no sync: {:#x}", error());
    s
}

fn is_sync(s: GLsync) -> bool {
    // SAFETY: glIsSync takes any value.
    unsafe { glIsSync(s) == GL_TRUE_B }
}

fn delete(s: GLsync) {
    // SAFETY: glDeleteSync takes any value.
    unsafe { glDeleteSync(s) };
}

fn client_wait(s: GLsync) -> GLenum {
    // SAFETY: the call takes any value as a sync.
    unsafe { glClientWaitSync(s, GL_SYNC_FLUSH_COMMANDS_BIT, 0) }
}

fn server_wait(s: GLsync) {
    // SAFETY: the call takes any value as a sync.
    unsafe { glWaitSync(s, 0, GL_TIMEOUT_IGNORED) };
}

/// (values written, GL_SYNC_STATUS); both -1 when the call wrote nothing.
fn status(s: GLsync) -> (GLsizei, GLint) {
    let (mut len, mut v) = (-1, -1);
    // SAFETY: one GLsizei and one GLint out.
    unsafe { glGetSynciv(s, GL_SYNC_STATUS, 1, &mut len, &mut v) };
    (len, v)
}

/// The current context has sync `s`: every call takes it. The back end keeps
/// no kicks, so the fence is signalled.
fn usable(s: GLsync) {
    assert!(is_sync(s));
    assert_eq!(client_wait(s), GL_ALREADY_SIGNALED);
    server_wait(s);
    assert_eq!(status(s), (1, GL_SIGNALED as GLint));
    assert_eq!(error(), GL_NO_ERROR);
}

/* ---- the tests -------------------------------------------------------------- */

#[test]
fn a_sync_is_seen_waited_on_and_deleted_in_the_whole_group() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let s = fence();
    let _b = Ctx::new(a.group());
    usable(s);
    delete(s);
    assert_eq!(error(), GL_NO_ERROR);
    assert!(!is_sync(s));
    a.current();
    assert!(!is_sync(s), "deleted for the whole group");
    delete(s);
    assert_eq!(error(), GL_INVALID_VALUE);
}

#[test]
fn another_group_does_not_see_it() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let s = fence();
    let c = Ctx::new(GROUP_NONE);
    assert_ne!(a.group(), c.group());

    assert!(!is_sync(s));
    assert_eq!(error(), GL_NO_ERROR);
    assert_eq!(client_wait(s), GL_WAIT_FAILED);
    assert_eq!(error(), GL_INVALID_VALUE);
    server_wait(s);
    assert_eq!(error(), GL_INVALID_VALUE);
    assert_eq!(status(s), (-1, -1), "nothing is written");
    assert_eq!(error(), GL_INVALID_VALUE);
    delete(s);
    assert_eq!(error(), GL_INVALID_VALUE);

    /* a sync of its own is another one */
    let own = fence();
    assert_ne!(own, s);
    usable(own);

    a.current();
    assert!(!is_sync(own));
    usable(s);
}

#[test]
fn a_sync_outlives_the_context_that_made_it() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let b = Ctx::new(a.group());
    a.current();
    let s = fence();
    drop(a);
    b.current();
    usable(s);
    delete(s);
    assert_eq!(error(), GL_NO_ERROR);
    assert!(!is_sync(s));
}

/// The sync table holds 8 (`gl::es3::MAX_SYNCS`); 4 groups of 3 are more, and
/// no group alone fills it. The default build has 2 contexts.
#[test]
fn the_syncs_of_a_group_go_with_its_last_context() {
    let _rig = rig();
    /* a group that stays keeps its sync through the others' ends */
    let keeper = Ctx::new(GROUP_NONE);
    let kept = fence();
    for _ in 0..4 {
        let _a = Ctx::new(GROUP_NONE);
        for _ in 0..3 {
            fence(); /* abandoned: the group ends with it */
        }
    }
    /* the high-water report's count of the table: the keeper's sync alone */
    assert_eq!(high_water::live(Table::Syncs, 0), 1);
    /* the group slot used again holds none of the ones before */
    let a = Ctx::new(GROUP_NONE);
    let old = fence();
    let group = a.group();
    drop(a);
    let a = Ctx::new(GROUP_NONE);
    assert_eq!(a.group(), group, "the slot is used again, or this proves nothing");
    assert!(!is_sync(old));
    assert_eq!(error(), GL_NO_ERROR);
    keeper.current();
    usable(kept);
}
