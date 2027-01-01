// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! GC7000 (i.MX8MP), issue #24: after a kick that did not reach the GPU, the
//! next draw writes GL_VARYING_COMPONENT_USE again. The back end keeps what
//! the register holds (`component_use_marked`, src/vivante/backend.rs) as it
//! records, so a stream that is lost leaves the register as the kick before
//! it did: after a point-coordinate draw, still marked, and a later generic
//! varying in those components would read the point coordinate.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every allocation in host memory and every stream
//! it is handed. A point-coordinate draw is submitted, a plain draw's kick is
//! lost, and the stream of the plain draw after it is decoded. The kick is
//! lost both ways `frame_submit` can lose one: `submit` returns an error, and
//! the OSAL has no `submit` at all.

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFlush, glGetError};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::GcKick;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL ------------------------------------------------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: u64,
    fence: i64,
    /// The next `submit` fails.
    fail_submit: bool,
    /// Every stream `submit` was handed, and whether it took it.
    streams: Vec<(Vec<u32>, bool)>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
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
        /* one bump over every heap: no two allocations share an address */
        let gpu = heap_base + 0x1000 + p.bump;
        p.bump += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor, cleared here (the OSAL
    // contract). The block itself is leaked: a static of the library that
    // still names it must find memory.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, _len: usize) -> i64 {
    // SAFETY: the back end passes a live GcKick.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        let mem = &p.allocs[&k.stream_gpu];
        // SAFETY: the allocation holds the stream's `stream_bytes` bytes.
        let words =
            unsafe { core::slice::from_raw_parts(mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        let taken = !core::mem::take(&mut p.fail_submit);
        p.streams.push((words, taken));
        if !taken {
            return -5;
        }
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

const fn table(submit: Option<unsafe extern "C" fn(*const c_void, usize) -> i64>) -> OsalOps {
    OsalOps {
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
        submit,
        wait: Some(p_wait),
        completed: Some(p_completed),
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
    }
}

static OSAL: OsalOps = table(Some(p_submit));
static OSAL_WITHOUT_SUBMIT: OsalOps = table(None);

/* ---- GL plumbing ------------------------------------------------------------------- */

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

fn program(fs: &str) -> GLuint {
    const VS: &str = "attribute vec4 p;\nvoid main() { gl_PointSize = 8.0; gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

const PLAIN_FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
const POINT_FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(gl_PointCoord, 0.0, 1.0); }\n";

static POINT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// One point with `prog`, then glFlush: one kick. What `submit` was handed
/// for it, if it was called: the stream and whether it was taken.
fn kick(prog: GLuint) -> Option<(Vec<u32>, bool)> {
    // SAFETY: plain GL calls on the bound array.
    unsafe {
        glUseProgram(prog);
        glDrawArrays(GL_POINTS, 0, 1);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw is recorded");
        glFlush();
        /* a lost kick may be reported; that is not this test's question */
        let _ = glGetError();
    }
    with_platform(|p| {
        let mut s = core::mem::take(&mut p.streams);
        assert!(s.len() <= 1, "one draw, one kick: {}", s.len());
        s.pop()
    })
}

/// The (register, value) of every GL_VARYING_COMPONENT_USE word the stream
/// loads.
fn component_use(words: &[u32]) -> Vec<(u32, u32)> {
    const USES: [u32; 4] = [
        GC_GL_VARYING_COMPONENT_USE0,
        GC_GL_VARYING_COMPONENT_USE1,
        GC_GL_VARYING_COMPONENT_USE2,
        GC_GL_VARYING_COMPONENT_USE3,
    ];
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    let reg = base + 4 * k as u32;
                    if USES.contains(&reg) {
                        out.push((reg, words[i + 1 + k]));
                    }
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

const ALL_GENERIC: [(u32, u32); 4] = [
    (GC_GL_VARYING_COMPONENT_USE0, GC_VARYING_COMPONENT_USE_GENERIC),
    (GC_GL_VARYING_COMPONENT_USE1, GC_VARYING_COMPONENT_USE_GENERIC),
    (GC_GL_VARYING_COMPONENT_USE2, GC_VARYING_COMPONENT_USE_GENERIC),
    (GC_GL_VARYING_COMPONENT_USE3, GC_VARYING_COMPONENT_USE_GENERIC),
];

/// A point-coordinate draw is submitted, `lose` loses a plain draw's kick,
/// and the plain draw after it must write all four words GENERIC.
fn after_a_lost_kick(lose: impl FnOnce(GLuint)) {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| *p = Platform { bump: p.bump, allocs: core::mem::take(&mut p.allocs), ..Platform::default() });
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    // SAFETY: plain GL calls; POINT is a static.
    unsafe {
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POINT.as_ptr() as *const c_void);
    }
    let point = program(POINT_FS);
    let plain = program(PLAIN_FS);

    let (marked, taken) = kick(point).expect("the point-coordinate draw's kick");
    assert!(taken);
    assert!(
        component_use(&marked).iter().any(|&(_, v)| v != GC_VARYING_COMPONENT_USE_GENERIC),
        "the point-coordinate draw marks its components: {:x?}",
        component_use(&marked)
    );

    lose(plain);

    let (next, taken) = kick(plain).expect("the kick after the lost one");
    assert!(taken);
    assert_eq!(component_use(&next), ALL_GENERIC, "the GPU still holds the point-coordinate marks");

    /* and once it has reached the GPU, never again */
    let (later, _) = kick(plain).expect("one more kick");
    assert_eq!(component_use(&later), [], "GENERIC is what the register holds now");

    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
}

#[test]
fn a_draw_after_a_failed_submit_writes_component_use_again() {
    after_a_lost_kick(|plain| {
        with_platform(|p| p.fail_submit = true);
        let (lost, taken) = kick(plain).expect("the plain draw's kick");
        assert!(!taken);
        /* the scenario: the write that would have cleared the marks is in the
         * stream that was lost */
        assert_eq!(component_use(&lost), ALL_GENERIC);
    });
}

#[test]
fn a_draw_after_a_kick_with_no_submit_op_writes_component_use_again() {
    after_a_lost_kick(|plain| {
        // SAFETY: the caller holds SERIAL; the table is a static.
        unsafe { osal_set_ops(&OSAL_WITHOUT_SUBMIT) };
        assert!(kick(plain).is_none(), "no submit to hand the stream to");
        // SAFETY: as above.
        unsafe { osal_set_ops(&OSAL) };
    });
}
