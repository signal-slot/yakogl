// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A texture smaller than a 4 KiB page gets a tiled copy the V3D 7.1 table
//! accepts (src/v3d/table71tex.rs, "Tiled copies": `copy_bytes`, `gpu32`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_small_copy
//! ```
//!
//! On the Raspberry Pi 5, gl_test cases 2 and 115 were refused at their
//! first draw with `REF_ADDRESS` (the board slice
//! tools/cts/log/2026-12-14-pi5-gltest-2425b754-tex/): the table asked the
//! OSAL for the layout's exact bytes, and the Zephyr OSAL's `z_gpu_alloc`
//! (src/osal/zephyr_v3d71.c) starts a request under a page on any 256-byte
//! granule, a request of a page or more on a page. The host rig
//! (tests/v3d71_table_rig/mod.rs) starts every allocation on a page, so no
//! host test met the refusal.
//!
//! Here the rig's `gpu_alloc` is wrapped with the Zephyr OSAL's placement
//! rule in its worst case ([`z_rule_alloc`]): a request under a page starts
//! one granule past a page. Checked, through the GL core's entry points:
//!
//! * the wrapped OSAL does place a small request off a page (the control:
//!   without it the tests below would pass on any table);
//! * a 2x2 RGBA8 texture is sampled: no refusal, no GL error, one job, its
//!   copy on a page, asked of the OSAL in whole pages, and the job's
//!   texture record names the copy's level 0;
//! * a 4x4 RGBA8 cube map (gl_test case 115's size), the same;
//! * `copy_bytes` is whole pages and never under the layout's size.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use v3d71_table_rig::{is_live, kicks, live_allocs, log_lines, logs_with, rig, Rig};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{self, osal_set_ops, OsalGpuMem, OsalOps, OSAL_MEM_DATA};
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};
use yakogl::v3d::table71tex::{copy_bytes, COPY_PAGE, REF_ADDRESS};
use yakogl::v3d::texture71;

/* ---- the OSAL: the rig's, with the Zephyr 7.1 OSAL's placement rule ------------------- */

/// `PAGE` and `GRANULE` of src/osal/zephyr_v3d71.c.
const PAGE: usize = 4096;
const GRANULE: usize = 256;

/// The rig's own ops, and what was asked of `gpu_alloc` since [`Gl::new`]:
/// (bytes asked, address given).
static BASE: OnceLock<&'static OsalOps> = OnceLock::new();
static ASKED: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());

/// `z_gpu_alloc`'s rule, `align = size >= PAGE ? PAGE / GRANULE : 1`, in its
/// worst case: a request under a page starts one granule past a page (the
/// rig's block is a granule longer and the allocation is its tail); a
/// request of a page or more is the rig's, on a page.
unsafe extern "C" fn z_rule_alloc(heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    let alloc = BASE.get().and_then(|o| o.gpu_alloc).expect("the rig's gpu_alloc");
    let small = size != 0 && size < PAGE;
    // SAFETY: the library's out-parameter, passed on.
    let rc = unsafe { alloc(heap, if small { size + GRANULE } else { size }, flags, out) };
    if rc != 0 {
        return rc;
    }
    // SAFETY: the rig filled `out`; a small block is `size + GRANULE` bytes.
    unsafe {
        let m = &mut *out;
        if small {
            m.cpu = (m.cpu as *mut u8).add(GRANULE) as *mut c_void;
            m.impl_ = m.cpu;
            m.gpu += GRANULE as u64;
            m.phys += GRANULE as u64;
            m.size = size;
        }
        ASKED.lock().unwrap_or_else(|e| e.into_inner()).push((size, m.gpu));
    }
    0
}

unsafe extern "C" fn z_rule_free(mem: *mut OsalGpuMem) -> i32 {
    let free = BASE.get().and_then(|o| o.gpu_free).expect("the rig's gpu_free");
    // SAFETY: the library's live allocation record; the rig finds a block by
    // its address alone, and a small one starts a granule below.
    unsafe {
        let mut m = OsalGpuMem { ..*mem };
        if m.gpu as usize % PAGE == GRANULE {
            m.gpu -= GRANULE as u64;
        }
        free(&mut m)
    }
}

fn z_rule_ops() -> &'static OsalOps {
    static OPS: OnceLock<OsalOps> = OnceLock::new();
    OPS.get_or_init(|| {
        let base = *BASE.get_or_init(|| osal::ops().expect("the rig's OSAL"));
        OsalOps { gpu_alloc: Some(z_rule_alloc), gpu_free: Some(z_rule_free), ..*base }
    })
}

fn asked() -> Vec<(usize, u64)> {
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/* ---- the GL side ---------------------------------------------------------------------- */

const W: GLsizei = 64;
const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS_2D: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                     void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";
const FS_CUBE: &str = "precision mediump float;\nuniform samplerCube u_a;\nvarying vec2 v_uv;\n\
                       void main() { gl_FragColor = textureCube(u_a, vec3(v_uv, 1.0)); }\n\0";

struct Gl {
    ctx: *mut GlContext,
    /// The texture record arena (the table's fifth allocation at init).
    recs: u32,
    _rig: Rig,
}

impl Gl {
    fn new() -> Gl {
        let rig = rig();
        // SAFETY: the rig's lock makes this the only user of the OSAL; the
        // ops are a static.
        unsafe { osal_set_ops(z_rule_ops()) };
        ASKED.lock().unwrap_or_else(|e| e.into_inner()).clear();
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        let recs = asked().iter().find(|a| a.0 == table71::RECS_BYTES).expect("the record arena").1 as u32;
        // SAFETY: the OSAL and the table are installed.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        ASKED.lock().unwrap_or_else(|e| e.into_inner()).clear();
        Gl { ctx, recs, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

/// Compile and link `fs` with [`VS`], its sampler `u_a` on unit 0, and
/// bind a full-screen quad (position, uv).
unsafe fn program_and_quad(fs: &str) {
    let compile = |ty: GLenum, src: &str| {
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
    glUniform1i(glGetUniformLocation(prog, c"u_a".as_ptr()), 0);

    let v: [[f32; 6]; 6] = [
        [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, -1.0, 0.0, 1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
        [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
        [-1.0, 1.0, 0.0, 1.0, 0.0, 1.0],
    ];
    let mut vbo: GLuint = 0;
    glGenBuffers(1, &mut vbo);
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glBufferData(
        GL_ARRAY_BUFFER,
        core::mem::size_of_val(&v) as GLsizeiptr,
        v.as_ptr() as *const c_void,
        GL_STATIC_DRAW,
    );
    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 24, core::ptr::null());
    glVertexAttribPointer(1, 2, GL_FLOAT, 0, 24, 16usize as *const c_void);
    glEnableVertexAttribArray(0);
    glEnableVertexAttribArray(1);
}

fn texels(n: u32, w: u32, h: u32) -> Vec<u8> {
    (0..w * h).flat_map(|i| [i as u8, n as u8, 0x40, 0xff]).collect()
}

/// The one draw's job sampled one copy, accepted: no refusal, no GL error,
/// the copy of `layout_size` bytes on a page, asked of the OSAL in whole
/// pages, and named by the job's texture record.
fn the_copy_was_accepted(g: &Gl, what: &str, layout_size: u32) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{what}: {:?}", logs_with(REFUSAL_PREFIX));
    assert!(logs_with(REF_ADDRESS).is_empty(), "{what}: {:?}", logs_with(REF_ADDRESS));
    assert!((layout_size as usize) < PAGE, "{what}: a copy under a page is what this test is about");

    let ks = kicks();
    assert_eq!(ks.len(), 1, "{what}: one job");
    let copies = table71::texture_copies();
    assert_eq!(copies.len(), 1, "{what}: {copies:?}");
    let copy = copies[0];
    assert!(!copy.dead);
    assert_eq!(copy.bytes, layout_size as usize, "{what}: the layout's bytes");
    assert_ne!(copy.gpu, 0);
    assert_eq!(copy.gpu % COPY_PAGE, 0, "{what}: the copy at {:#x} starts on a page", copy.gpu);
    assert_eq!(table71::sampled_by(1), Some(vec![copy.gpu]), "{what}: the job samples the copy");

    /* what the table asked of the OSAL for it */
    let asks: Vec<_> = asked().into_iter().filter(|a| a.1 == u64::from(copy.gpu)).collect();
    assert_eq!(asks.len(), 1, "{what}: {:?}", asked());
    assert_eq!(asks[0].0, copy_bytes(layout_size), "{what}: asked in whole pages");
    assert_eq!(asks[0].0, PAGE);
    assert!(
        live_allocs().iter().any(|&(a, len)| a == copy.gpu && len == PAGE),
        "{what}: the copy's page is allocated: {:?}",
        live_allocs()
    );

    /* the texture record (the arena's first 24 bytes): bits 0..5 of its
     * first word are flags, the rest the base address, level 0 of the copy */
    let rec = ks[0].at(g.recs, 24);
    let w0 = u32::from_le_bytes(rec[0..4].try_into().unwrap());
    assert_eq!(w0 & !0x3f, copy.gpu, "{what}: the record's base pointer");
}

/* ---- the tests -------------------------------------------------------------------------- */

/// The control: the wrapped OSAL places as `z_gpu_alloc` does.
#[test]
fn the_osal_places_a_small_request_off_a_page() {
    let _g = Gl::new();
    let mut small = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc(0, 64, OSAL_MEM_DATA, &mut small), 0);
    assert_eq!(small.gpu as usize % PAGE, GRANULE, "under a page: on a granule, off the page ({:#x})", small.gpu);
    assert_eq!(small.size, 64);
    let mut page = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc(0, PAGE, OSAL_MEM_DATA, &mut page), 0);
    assert_eq!(page.gpu as usize % PAGE, 0, "a page or more: on a page ({:#x})", page.gpu);
    // SAFETY: both blocks are the test's own, of the sizes asked.
    unsafe {
        core::ptr::write_bytes(small.cpu as *mut u8, 0xa5, 64);
        core::ptr::write_bytes(page.cpu as *mut u8, 0x5a, PAGE);
    }
    let (small_at, page_at) = (small.gpu as u32 - GRANULE as u32, page.gpu as u32);
    assert!(is_live(small_at) && is_live(page_at));
    osal::gpu_free(&mut small);
    osal::gpu_free(&mut page);
    assert!(!is_live(small_at) && !is_live(page_at), "both frees reach the rig");
    assert!(logs_with("was refused").is_empty(), "{:?}", log_lines());
}

#[test]
fn a_2x2_rgba_texture_gets_an_accepted_copy_address() {
    let g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program_and_quad(FS_2D);
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let px = texels(1, 2, 2);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            2,
            2,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    let layout = texture71::layout(2, 2, 1, 4, 1).unwrap();
    the_copy_was_accepted(&g, "the 2x2 texture", layout.size);
}

#[test]
fn a_4x4_cube_map_gets_an_accepted_copy_address() {
    let g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program_and_quad(FS_CUBE);
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_CUBE_MAP, t);
        for f in 0..6 {
            let px = texels(f, 4, 4);
            let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f;
            glTexImage2D(face, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
        }
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    let layout = texture71::layout(4, 4, 1, 4, 6).unwrap();
    assert_eq!(layout.layers, 6);
    the_copy_was_accepted(&g, "the 4x4 cube map", layout.size);
}

#[test]
fn a_copy_is_asked_for_in_whole_pages() {
    for (size, want) in
        [(1u32, 4096usize), (16, 4096), (384, 4096), (4095, 4096), (4096, 4096), (4097, 8192), (20480, 20480)]
    {
        assert_eq!(copy_bytes(size), want, "{size}");
    }
    for size in (1..=3 * COPY_PAGE).step_by(61) {
        let n = copy_bytes(size);
        assert!(n >= size as usize && n.is_multiple_of(PAGE) && n - (size as usize) < PAGE, "{size}: {n}");
    }
}
