// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a render into a level, face, layer or
//! slice of a texture whose storage the back end owns lands in its tiles,
//! and so does a glCopyTexSubImage* (issue #24,
//! docs/notes/gc-tiled-storage.md section 2 rows 6, 9 and 10, section 5 row
//! 3).
//!
//! With `vivante::owned::set_enabled(true)` a cube, a 2D array and a 3D
//! texture are one TILED resource (16x4 padding, Mesa's `setup_miptree`).
//! For a framebuffer whose colour attachment is face 3 of level 1 of a
//! mipmapped cube, layer 2 of a 2D array and slice 1 of a 3D texture, this
//! file checks that
//!
//! - the draw programs the pixel engine for a TILED surface at the layer's
//!   place in the layout: PE_PIPE_COLOR_ADDR the storage plus the layout's
//!   level offset and layer step, PE_COLOR_STRIDE the level's 16-padded row
//!   (wider than the level where it is narrower than 16), no SUPER_TILED
//!   bit, PE_LOGIC_OP SINGLE_BUFFER(2) (Mesa's for a tiled target), and a
//!   depth renderbuffer beside it super-tiled;
//! - nothing is copied: no resolve-engine copy names the storage, no 32-bit
//!   or 64-bit shadow, no tiled copy of the texture, no allocation;
//! - the draw that samples the texture next is in the same kick, after the
//!   colour flush of the target change, reads the descriptor of the owned
//!   resource at the same addresses, and nothing waited on the CPU before
//!   glFinish.
//!
//! glCopyTexSubImage2D into an odd rectangle of a cube face and
//! glCopyTexSubImage3D into one of an array layer write the source's
//! pixels into the tiles of that rectangle and touch no other byte.
//!
//! The host OSAL runs no GPU, so what the pixel engine writes there is the
//! board's to show (the X2 session of plan #583).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_render
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE};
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
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_gc_units_cube.rs) -------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
    /// CPU waits for a fence (`wait`).
    waits: u32,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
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
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| p.waits += 1);
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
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
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    let b = read_gpu(gpu, n * 4);
    let (words, _) = b.as_chunks::<4>();
    words.iter().map(|c| u32::from_le_bytes(*c)).collect()
}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage, and for every test of this file */
        owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(false);
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing -------------------------------------------------------- */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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

/* ---- the textures ------------------------------------------------------- */

/// One owned texture and the layer of the level a framebuffer attaches.
#[derive(Clone, Copy)]
struct Tex {
    target: GLenum,
    kind: Kind,
    type_: u8,
    w: u32,
    h: u32,
    /// An array's layers or a 3D texture's depth; 1 for a cube.
    layers: u32,
    levels: u8,
    /// The attached level and layer (a cube's face, an array's layer, a 3D
    /// texture's slice).
    level: u8,
    layer: u32,
    sampler: &'static str,
    coord: &'static str,
}

impl Tex {
    fn layout(&self) -> Layout {
        owned::owned_layout(self.kind, 4, self.w, self.h, self.layers, self.levels, owned::PAD_X).expect("a layout")
    }
}

/// Level 1 is 8x8: its 16-padded row is twice the level's.
const CUBE: Tex = Tex {
    target: GL_TEXTURE_CUBE_MAP,
    kind: Kind::Cube,
    type_: GLES_TEXTYPE_CUBE,
    w: 16,
    h: 16,
    layers: 1,
    levels: 5,
    level: 1,
    layer: 3,
    sampler: "samplerCube",
    coord: "vec3(0.3, -0.9, 0.2)",
};

const ARRAY: Tex = Tex {
    target: GL_TEXTURE_2D_ARRAY,
    kind: Kind::Array2D,
    type_: GLES_TEXTYPE_2D_ARRAY,
    w: 32,
    h: 16,
    layers: 4,
    levels: 4,
    level: 0,
    layer: 2,
    sampler: "sampler2DArray",
    coord: "vec3(0.3, 0.5, 2.0)",
};

const VOLUME: Tex = Tex {
    target: GL_TEXTURE_3D,
    kind: Kind::Tex3D,
    type_: GLES_TEXTYPE_3D,
    w: 16,
    h: 8,
    layers: 4,
    levels: 3,
    level: 0,
    layer: 1,
    sampler: "sampler3D",
    coord: "vec3(0.3, 0.5, 0.375)",
};

fn level_size(t: &Tex, l: u32) -> (u32, u32) {
    ((t.w >> l).max(1), (t.h >> l).max(1))
}

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// Make `t` on unit 0 with glTexStorage2D/3D (RGBA8, every level), nearest
/// filtering. Returns its name and the storage: GPU address and size.
fn make(t: &Tex) -> (GLuint, u64, usize) {
    let before = allocations();
    let mut name: GLuint = 0;
    let (w, h, d, n) = (t.w as GLsizei, t.h as GLsizei, t.layers as GLsizei, GLsizei::from(t.levels));
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        match t.kind {
            Kind::Cube => glTexStorage2D(t.target, n, GL_RGBA8, w, h),
            _ => glTexStorage3D(t.target, n, GL_RGBA8, w, h, d),
        }
        no_error("glTexStorage");
        glTexParameteri(t.target, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(t.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    let bytes = t.layout().bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for the texture: {new:x?}");
    (name, new[0].0, new[0].1)
}

/// A framebuffer whose colour attachment is `t`'s attached layer of its
/// attached level; complete.
fn attach(t: &Tex, name: GLuint) -> GLuint {
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        let level = GLint::from(t.level);
        match t.kind {
            Kind::Cube => glFramebufferTexture2D(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + t.layer,
                name,
                level,
            ),
            _ => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, level, t.layer as GLint),
        }
        no_error("attach");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "the framebuffer is complete");
    }
    fbo
}

fn program(fs: &str) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// One full-viewport quad with program `p`.
fn quad(p: GLuint, w: u32, h: u32) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The index of the first write of `reg` with value `v` in `stream` from
/// `from` on.
fn find(stream: &[(u32, u32)], from: usize, reg: u32, pred: impl Fn(u32) -> bool) -> Option<usize> {
    stream.iter().enumerate().skip(from).find(|(_, (r, v))| *r == reg && pred(*v)).map(|(i, _)| i)
}

/// Render into `t`'s attached layer, then sample `t` in the window, then
/// glFinish; check the words of both draws and that nothing was copied.
fn render_then_sample(t: &Tex, depth: bool) {
    let layout = t.layout();
    let (name, gpu, size) = make(t);
    let l = u32::from(t.level);
    let (lw, lh) = level_size(t, l);
    let lv = layout.level[usize::from(t.level)];
    let at = gpu + layout.layer_offset(t.level, t.layer) as u64;
    assert_eq!(at % 64, 0, "the attached layer starts on 64 bytes, as the PE needs");

    let fill = program(
        "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0, 0.5, 0.25, 1.0); }\n",
    );
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {} s;\nout vec4 o;\nvoid main() {{ o = textureLod(s, {}, {}.0); }}\n",
        t.sampler, t.coord, t.level
    );
    let sample = program(&fs);
    /* the GL core's chain is complete once every level exists */
    let fbo = attach(t, name);
    if depth {
        let mut rb: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, lw as GLsizei, lh as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "with its depth buffer");
            glEnable(GL_DEPTH_TEST);
        }
        no_error("depth buffer");
    }

    let (kicks0, waits0) = with_platform(|p| (p.kicks.len(), p.waits));
    let finishes0 = yakogl::vivante::backend::gc_finishes();
    let refused0 = yakogl::vivante::backend::gc_refused_draws();
    let wide0 = yakogl::vivante::wide_target::counts();

    quad(fill, lw, lh);
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_DEPTH_TEST);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(t.target, name);
        glUseProgram(sample);
        glUniform1i(glGetUniformLocation(sample, c"s".as_ptr()), 0);
    }
    quad(sample, 64, 64);

    /* recorded, not waited for: one open stream */
    assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused0, "no draw was refused");
    assert_eq!(
        with_platform(|p| (p.kicks.len(), p.waits)),
        (kicks0, waits0),
        "no kick and no CPU wait before glFinish"
    );
    assert_eq!(yakogl::vivante::backend::gc_finishes(), finishes0, "nothing finished the GPU before glFinish");
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let stream = with_platform(|p| {
        assert_eq!(p.kicks.len(), kicks0 + 1, "the render and the sampling draw are one kick");
        p.kicks.last().cloned().unwrap()
    });
    let s = writes(&stream);

    /* the render: TILED at the layer's place, the level's padded row */
    let r = find(&s, 0, pe_pipe_color_addr(0), |v| u64::from(v) == at)
        .unwrap_or_else(|| panic!("the render's colour address 0x{at:x} (level {l}, layer {})", t.layer));
    let last_before = |reg: u32| s[..r].iter().rev().find(|(x, _)| *x == reg).map(|(_, v)| *v);
    let stride = last_before(GC_PE_COLOR_STRIDE).expect("PE_COLOR_STRIDE before the address");
    assert_eq!(stride, lv.pitch, "PE_COLOR_STRIDE: the level's 16-padded row");
    assert_eq!(lv.pitch, lw.next_multiple_of(16) * 4);
    let fmt = last_before(GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
    assert_eq!(fmt & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "TILED, not super-tiled");
    let logic = s[r..].iter().find(|(x, _)| *x == GC_PE_LOGIC_OP).map(|(_, v)| *v).expect("PE_LOGIC_OP");
    assert_eq!(logic & pe_logic_op_single_buffer(3), pe_logic_op_single_buffer(2), "SINGLE_BUFFER(2)");
    assert!(find(&s, 0, pe_pipe_color_addr(1), |v| u64::from(v) == at).is_some(), "both pipes");
    if depth {
        let ds = last_before(GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
        assert_ne!(ds & GC_PE_DEPTH_SUPER_TILED, 0, "the depth buffer beside a TILED target is super-tiled");
    }

    /* the sampling draw: after the render, behind a colour flush, the
     * owned descriptor at the same storage */
    let other = find(&s, r, pe_pipe_color_addr(0), |v| u64::from(v) != at).expect("the window draw's target");
    assert!(
        find(&s, r, GC_GL_FLUSH_CACHE, |v| v & GC_FLUSH_COLOR != 0).is_some_and(|i| i < other),
        "the render's colour cache is flushed before the next target"
    );
    let di = (r..s.len()).rev().find(|&i| s[i].0 == nte_descriptor_addr(0)).expect("a descriptor after the render");
    let desc = s[di].1;
    let d = words_at(u64::from(desc), GC_TEXDESC_BYTES / 4);
    let word = |reg: u32| d[reg as usize / 4];
    assert_eq!(
        word(GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
        texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "the sampler reads the resource TILED"
    );
    /* the levels the draw samples (through the attached one) are the
     * storage's; a level past them is left unprogrammed */
    for k in 0..u32::from(t.levels) {
        let a = u64::from(word(texdesc_lod_addr(k)));
        if k <= l || a != 0 {
            assert_eq!(a, gpu + u64::from(layout.level[k as usize].off), "the sampler's level {k}: in the storage");
        }
    }
    assert!(
        find(&s, r, GC_GL_FLUSH_CACHE, |v| v & GC_FLUSH_TEXTURE != 0).is_some_and(|i| i < di),
        "the texture cache is flushed between the render and the sampling draw's descriptor"
    );

    /* nothing copied: no RS copy names the storage, no shadow, no tiled
     * copy, no allocation */
    let in_storage = |v: u32| (gpu..gpu + size as u64).contains(&u64::from(v));
    for reg in [GC_RS_SOURCE_ADDR, GC_RS_DEST_ADDR] {
        assert!(find(&s, 0, reg, in_storage).is_none(), "an RS copy names the storage (0x{reg:x})");
    }
    assert_eq!(yakogl::vivante::wide_target::counts(), wide0, "no 64-bit shadow tiled or untiled");
    let b = yakogl::backend::GlesTextureBind {
        format: GLES_TEXFMT_RGBA8,
        type_: t.type_,
        layers: if t.kind == Kind::Cube { 6 } else { t.layers as u16 },
        base_gpu: gpu,
        width: t.w,
        height: t.h,
        bytes: size as u32,
        mip_levels: t.levels,
        owned: 1,
        ..yakogl::backend::GlesTextureBind::ZERO
    };
    assert!(yakogl::vivante::tiled_copy::lookup(&b, 0).is_none(), "no tiled copy of the texture");
    /* the second round (programs, depth surface and stream made by the
     * first) allocates nothing: no copy of any kind is made per frame */
    let allocs1 = allocations();
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        if depth {
            glEnable(GL_DEPTH_TEST);
        }
    }
    quad(fill, lw, lh);
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_DEPTH_TEST);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    quad(sample, 64, 64);
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let s2 = with_platform(|p| writes(p.kicks.last().unwrap()));
    assert!(find(&s2, 0, pe_pipe_color_addr(0), |v| u64::from(v) == at).is_some(), "the second render, in place");
    let fresh: Vec<_> = allocations().into_iter().filter(|a| !allocs1.contains(a)).collect();
    assert!(fresh.is_empty(), "the second round allocated {fresh:x?}");
    // SAFETY: plain GL call.
    unsafe { glDeleteFramebuffers(1, &fbo) };
}

#[test]
fn a_render_into_face_3_of_level_1_of_a_mipmapped_cube_lands_in_its_tiles() {
    on_gc7000(|| render_then_sample(&CUBE, false));
}

#[test]
fn a_render_into_layer_2_of_a_2d_array_lands_in_its_tiles() {
    on_gc7000(|| render_then_sample(&ARRAY, false));
}

#[test]
fn a_render_with_a_depth_buffer_into_an_owned_layer_takes_it_super_tiled() {
    on_gc7000(|| render_then_sample(&ARRAY, true));
}

#[test]
fn a_render_into_slice_1_of_a_3d_texture_lands_in_its_tiles() {
    on_gc7000(|| render_then_sample(&VOLUME, false));
}

/* ---- glCopyTexSubImage* ------------------------------------------------ */

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of 4-byte
/// texels: tiles row-major, a tile's texels row-major.
fn tiled_at(x: u32, y: u32, tw: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * 4) as usize
}

/// Texel (x, y) of the copy source: names both, never zero.
fn src_texel(x: u32, y: u32) -> [u8; 4] {
    [x as u8 + 1, y as u8 + 1, 0x5a, 0xc3]
}

/// A 16x16 RGBA8 2D texture (linear, not owned) holding [`src_texel`], as
/// the colour attachment of a framebuffer that is left bound.
fn source() -> GLuint {
    let img: Vec<u8> = (0..16).flat_map(|y| (0..16).flat_map(move |x| src_texel(x, y))).collect();
    let mut name: GLuint = 0;
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls; `img` holds 16x16 texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, 16, 16, 0, GL_RGBA, GL_UNSIGNED_BYTE, img.as_ptr().cast());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "the source framebuffer");
    }
    no_error("source");
    fbo
}

/// Copy the source's rectangle at (`sx`, `sy`) into `t`'s layer `layer` of
/// level `level` at (`dx`, `dy`), `w` x `h`; the whole storage is then zero
/// but for that rectangle's tiles, which hold the source's pixels.
fn copy_into(t: &Tex, level: u8, layer: u32, (dx, dy): (u32, u32), (sx, sy): (u32, u32), (w, h): (u32, u32)) {
    let layout = t.layout();
    let (name, gpu, size) = make(t);
    source();
    let allocs0 = allocations();
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(t.target, name);
        let (l, dx, dy, sx, sy, w, h) =
            (GLint::from(level), dx as GLint, dy as GLint, sx as GLint, sy as GLint, w as GLsizei, h as GLsizei);
        match t.kind {
            Kind::Cube => glCopyTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer, l, dx, dy, sx, sy, w, h),
            _ => glCopyTexSubImage3D(t.target, l, dx, dy, layer as GLint, sx, sy, w, h),
        }
    }
    no_error("glCopyTexSubImage");
    let lv = layout.level[usize::from(level)];
    let mut want = vec![0u8; layout.bytes as usize];
    let base = layout.layer_offset(level, layer);
    for j in 0..h {
        for i in 0..w {
            let o = base + tiled_at(dx + i, dy + j, lv.padded_width);
            want[o..o + 4].copy_from_slice(&src_texel(sx + i, sy + j));
        }
    }
    assert_eq!(read_gpu(gpu, layout.bytes as usize), want, "the storage after the copy: the rectangle's tiles alone");
    let fresh: Vec<_> = allocations().into_iter().filter(|a| !allocs0.contains(a)).collect();
    assert!(fresh.is_empty(), "the copy allocated nothing: {fresh:x?}");
    assert!(size >= layout.bytes as usize);
}

#[test]
fn a_copy_into_an_odd_rectangle_of_a_cube_face_lands_in_its_tiles() {
    on_gc7000(|| copy_into(&CUBE, 1, 3, (3, 1), (2, 5), (5, 3)));
}

#[test]
fn a_copy_into_an_odd_rectangle_of_an_array_layer_lands_in_its_tiles() {
    on_gc7000(|| copy_into(&ARRAY, 1, 2, (5, 3), (1, 2), (7, 5)));
}

#[test]
fn a_copy_into_a_slice_of_a_3d_texture_lands_in_its_tiles() {
    on_gc7000(|| copy_into(&VOLUME, 1, 1, (1, 1), (6, 3), (5, 3)));
}
