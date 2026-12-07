// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: a slice of a 3D texture rendered into through a framebuffer
//! (glFramebufferTextureLayer) is the slice a `sampler3D` then reads, on the
//! grid of slices (`pvr_native_3d` 0, the default) and on the TPU's own
//! volume (`pvr_native_3d` 1), for a float format (RGBA8) and an R/RG
//! integer one (RG16I). This is the host test of docs/es3/fbo-fix-designs.md
//! sections 4 and 5, the AM62P's 24 dEQP-GLES3 fbo.color.tex3d.* fails
//! (0b7f92af2:docs/es3/am62p-gles3-notpass.tsv).
//!
//! Neither section designs a code change of its own: section 4 moves the
//! lines with the native-3D switch (a decision of its own, not this test's)
//! once a board A/B says the grid is at fault, and section 5 needs fbo-rint's
//! R/RG integer alpha to reach both 3D arms of the descriptor, which it does
//! (src/pvr/backend.rs `int_store_alpha`). What this file pins is that the
//! host path is right on both arms, so a board that still fails points at
//! the GPU's own sampling of the grid (RC15) and not at the render-to-slice:
//!
//! - (a) grid arm: each slice's render target is the grid's sub-rectangle
//!   (column z % 2, row z / 2 of a 2 x 2 grid of 32x32 slices, at the grid's
//!   64-texel pitch); the sampling bind is the grid (GLES_TEXTYPE_3D,
//!   64x64), and its descriptor's texaddr, stride, width and height are the
//!   grid's; glReadPixels of each slice's framebuffer reads what was drawn
//!   into it; and the online compiler's slice select for r = (z + 0.5) / 4,
//!   run in the byte model (tests/usc_exec) over that descriptor, samples
//!   the grid at column z % 2, row z / 2.
//! - (b) native arm: the twiddled copy is made again after each render (the
//!   copy count moves), and copy texel (x, y, z) equals the grid's slice z
//!   texel (x, y), the rendered slices and the untouched ones alike.
//! - section 5: the RG16I texture is kept in RGBA16I and its descriptor's
//!   swizzle reads (r, g) from the texel, b from the texel (the 0 the draw
//!   stored there) and alpha as ONE, on both arms (the assertion
//!   tests/pvr_rg_int_targets.rs makes for 2D); RGBA8 keeps the identity.
//!
//! A stand-in back end models the frame, as tests/es3_pvr_3d_rt.rs does: a
//! draw is recorded into the open frame (`kick_id`), and `flush` submits it,
//! which "renders" by writing, on the CPU, each target the frame's draws
//! named, texel by texel at the target's row pitch, with the pattern the
//! test set for that draw. Each draw's texture binds are packed with the
//! PowerVR's own descriptor builder (`pvr::backend::texture_descriptor`,
//! what `pvr_backend_draw` packs) inside the draw, where a native volume's
//! view is recorded.
//!
//! What it cannot see: the GPU's sampling of the descriptor.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_fbo_tex3d_slices
//! ```
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{
    draw_pitch, GlesDraw, GlesHeap, YakoglBackend, GLES_TEXFMT_RGBA16I, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_3D,
    GLES_TEXTYPE_3D_TWIDDLED,
};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::native_vol;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::pvr::backend::texture_descriptor;
use yakogl::shaderc::online::powervr::chain::compile_vertex;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{pvr_set_native_3d, PVR_NATIVE_3D_DEFAULT, SHC_UNIFORM_NO_BLOCK};

mod usc_exec;

/* ------------------------------------------------------- the stand-in -- */

/// What one rendering draw writes over its target when its frame is
/// submitted: `bpp` bytes per texel, texel (x, y) being `texel(tag, x, y)`.
#[derive(Clone, Copy)]
struct Fill {
    bpp: u32,
    tag: u8,
    texel: fn(u8, u32, u32) -> [u8; 16],
}

/// A recorded render: (target address, width, height, row pitch in texels,
/// the fill).
type Target = (u64, u32, u32, u32, Fill);

/// What a test reads of a binding (`GlesTextureBind` holds a CPU pointer,
/// which a static cannot), and the descriptor packed for it.
#[derive(Clone, Debug)]
struct Seen {
    type_: u8,
    format: u8,
    no_alpha: u8,
    layers: u16,
    width: u32,
    height: u32,
    stride: u32,
    base_gpu: u64,
    bytes: u32,
    desc: Vec<u32>,
}

/// The stand-in's frames: the open one's id, the renders it holds, and what
/// the GL core asked of it.
struct Frames {
    open: u32,
    submitted: u32,
    finished: u32,
    /// The pattern the next rendering draw writes (set by the test).
    fill: Option<Fill>,
    /// Renders in the open frame.
    targets: Vec<Target>,
    /// Every render recorded, in order.
    rendered: Vec<Target>,
    /// Binding 0 of every draw that sampled.
    seen: Vec<Seen>,
}

static FRAMES: Mutex<Frames> = Mutex::new(Frames {
    open: 1,
    submitted: 0,
    finished: 0,
    fill: None,
    targets: Vec::new(),
    rendered: Vec::new(),
    seen: Vec::new(),
});

fn frames() -> MutexGuard<'static, Frames> {
    FRAMES.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" fn s_init() -> i32 {
    0
}
unsafe extern "C" fn s_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn s_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let mut f = frames();
    if d.num_textures > 0 {
        let t = &d.textures[0];
        f.seen.push(Seen {
            type_: t.type_,
            format: t.format,
            no_alpha: t.no_alpha,
            layers: t.layers,
            width: t.width,
            height: t.height,
            stride: t.stride_texels,
            base_gpu: t.base_gpu,
            bytes: t.bytes,
            desc: texture_descriptor(t).to_vec(),
        });
    } else if d.target_gpu != 0 {
        if let Some(fill) = f.fill {
            let r = (d.target_gpu, d.target_w, d.target_h, draw_pitch(d), fill);
            f.targets.push(r);
            f.rendered.push(r);
        }
    }
    0
}
unsafe extern "C" fn s_flush() -> i32 {
    let mut f = frames();
    if f.targets.is_empty() {
        return 0;
    }
    for (gpu, w, h, pitch, fill) in core::mem::take(&mut f.targets) {
        let bpp = fill.bpp as usize;
        for y in 0..h {
            for x in 0..w {
                let at = gpu + u64::from((y * pitch + x) * fill.bpp);
                // SAFETY: the target is GL-core storage the OSAL below
                // allocated: `h` rows of `w` texels, `pitch` texels apart.
                let px = core::slice::from_raw_parts_mut(at as *mut u8, bpp);
                px.copy_from_slice(&(fill.texel)(fill.tag, x, y)[..bpp]);
            }
        }
    }
    f.submitted = f.open;
    f.open += 1;
    0
}
unsafe extern "C" fn s_finish() -> i32 {
    let mut f = frames();
    f.finished = f.submitted;
    0
}
unsafe extern "C" fn s_kick_id() -> u32 {
    frames().open
}
unsafe extern "C" fn s_kick_pending(id: u32) -> bool {
    let f = frames();
    id > f.finished && id <= f.submitted
}

/* Built from zero with the fields this file uses set, so a field another
 * change adds to YakoglBackend or OsalOps needs no edit here (CLAUDE.md,
 * "Two green pull requests, red main"). */
static STAND_IN: YakoglBackend = {
    // SAFETY: YakoglBackend is a pointer, Options of fn pointers, bools and
    // integers, for which all-zero is a valid value (null, None, false, 0).
    let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
    b.name = c"pvr-fbo-tex3d-slices".as_ptr() as *const c_char;
    b.init = Some(s_init);
    b.draw = Some(s_draw);
    b.flush = Some(s_flush);
    b.finish = Some(s_finish);
    b.kick_id = Some(s_kick_id);
    b.kick_pending = Some(s_kick_pending);
    b.heap_base = Some(s_heap_base);
    b.max_instance_divisor = 1;
    b
};

/// Pointer-valued device addresses: a test reads texels through `base_gpu`.
unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice());
    let cpu = mem.as_mut_ptr() as *mut c_void;
    *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu };
    0
}
unsafe extern "C" fn o_gpu_free(_m: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn o_cache(_cpu: *mut c_void, _n: usize) {}

static OSAL: OsalOps = {
    // SAFETY: OsalOps is Options of fn pointers, for which all-zero is None.
    let mut o: OsalOps = unsafe { core::mem::zeroed() };
    o.gpu_alloc = Some(o_gpu_alloc);
    o.gpu_free = Some(o_gpu_free);
    o.cache_flush = Some(o_cache);
    o.cache_invd = Some(o_cache);
    o
};

/// One test at a time: the back end, the OSAL, the GL core, the compiler's
/// arena and the native switch are process-wide.
static SERIAL: Mutex<()> = Mutex::new(());

/// The context `start` made, freed at the end of the test (pass or fail),
/// and the native-3D switch put back at its default.
struct Ctx(*mut yakogl::gl::context::GlContext);

impl Drop for Ctx {
    fn drop(&mut self) {
        pvr_set_native_3d(PVR_NATIVE_3D_DEFAULT);
        // SAFETY: the context `start` made.
        unsafe { yakogl::gl::context::gl_context_destroy(self.0) };
    }
}

/// A fresh 16x16 context on the stand-in with the native-3D switch at
/// `native` (it is read when a shader compiles, so the programs are made
/// after this); the guard serialises the tests.
fn start(native: bool) -> (MutexGuard<'static, ()>, Ctx) {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; both tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &STAND_IN;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        pvr_set_native_3d(i32::from(native));
        let ctx = yakogl::gl::context::gl_context_create(16, 16);
        assert!(!ctx.is_null(), "context pool exhausted");
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
        ctx
    };
    {
        let mut f = frames();
        /* a fresh frame: a render mark an earlier test left on a texture
         * slot this context reuses names a kick already done */
        let open = f.open + 1;
        *f = Frames {
            open,
            submitted: open - 1,
            finished: open - 1,
            fill: None,
            targets: Vec::new(),
            rendered: Vec::new(),
            seen: Vec::new(),
        };
    }
    (g, Ctx(ctx))
}

/* ---------------------------------------------------------- the formats -- */

/// Side of a slice and the slice count: dEQP's tex3d cases' shape, small.
/// The GL core tiles 4 slices in a 2 x 2 grid (texture.rs grid_cols_for).
const SIDE: u32 = 32;
const DEPTH: u32 = 4;
const COLS: u32 = 2;

/// One format of the test: its GL names, the store class the PowerVR keeps
/// it in and that class's bytes per texel, what a render writes and what
/// the upload holds.
struct Fmt {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    type_: GLenum,
    store: u8,
    bpp: u32,
    integer: bool,
    /// The store's texel a render with `tag` leaves at (x, y).
    render: fn(u8, u32, u32) -> [u8; 16],
    /// The upload's texel (x, y) of slice z, in the GL format's own bytes.
    upload: fn(u32, u32, u32) -> Vec<u8>,
}

/// RGBA8: (tag, x, y, 0xff).
fn rgba8_render(tag: u8, x: u32, y: u32) -> [u8; 16] {
    let mut t = [0; 16];
    t[..4].copy_from_slice(&[tag, x as u8, y as u8, 0xff]);
    t
}
fn rgba8_upload(x: u32, y: u32, z: u32) -> Vec<u8> {
    vec![0x80 + z as u8, 0x40 + x as u8, 0x20 + y as u8, 0xf0 - z as u8]
}

/// RG16I in its RGBA16I store: r = -tag * 256 - x, g = y + 1000, b and a 0
/// (dEQP writes 0 into the channels the format lacks; the PBE stores all
/// four lanes of the class).
fn rg16i_render(tag: u8, x: u32, y: u32) -> [u8; 16] {
    let r = -(i32::from(tag) * 256) - x as i32;
    let g = y as i32 + 1000;
    let mut t = [0; 16];
    t[0..2].copy_from_slice(&(r as i16).to_le_bytes());
    t[2..4].copy_from_slice(&(g as i16).to_le_bytes());
    t
}
fn rg16i_upload(x: u32, y: u32, z: u32) -> Vec<u8> {
    let r = (z * 100 + x) as i16;
    let g = -(y as i16) - 7;
    [r.to_le_bytes(), g.to_le_bytes()].concat()
}

const RGBA8: Fmt = Fmt {
    name: "rgba8",
    internal: GL_RGBA8,
    format: GL_RGBA,
    type_: GL_UNSIGNED_BYTE,
    store: GLES_TEXFMT_RGBA8,
    bpp: 4,
    integer: false,
    render: rgba8_render,
    upload: rgba8_upload,
};

const RG16I: Fmt = Fmt {
    name: "rg16i",
    internal: GL_RG16I,
    format: GL_RG_INTEGER,
    type_: GL_SHORT,
    store: GLES_TEXFMT_RGBA16I,
    bpp: 8,
    integer: true,
    render: rg16i_render,
    upload: rg16i_upload,
};

/* ------------------------------------------------------------ the GL -- */

const VS: &str = "#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source and a log buffer.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut log = [0 as c_char; 1024];
        glGetShaderInfoLog(s, 1024, core::ptr::null_mut(), log.as_mut_ptr());
        assert_eq!(ok, 1, "compile: {}\n{text}", CStr::from_ptr(log.as_ptr()).to_string_lossy());
        s
    }
}

fn program(fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed\n{fs}");
        p
    }
}

/// dEQP's texture-to-FBO shape: a flat colour (an integer one for an
/// integer target).
fn write_program(fm: &Fmt) -> GLuint {
    if fm.integer {
        program(
            "#version 300 es\nprecision highp float;\nlayout(location=0) out highp ivec4 o;\n\
             void main() { o = ivec4(-3, 5, 0, 0); }\n",
        )
    } else {
        program(
            "#version 300 es\nprecision mediump float;\nout vec4 o;\n\
             void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n",
        )
    }
}

/// The FBO-to-window shape: the volume sampled with a `sampler3D` (an
/// `isampler3D` for an integer format) at slice 2's depth.
fn sample_program(fm: &Fmt) -> GLuint {
    let (s, conv) = if fm.integer { ("isampler3D", "vec4") } else { ("sampler3D", "") };
    program(&format!(
        "#version 300 es\nprecision highp float;\nuniform highp {s} s;\nout vec4 o;\n\
         void main() {{ o = {conv}(texture(s, vec3(0.5, 0.5, 0.625))); }}\n"
    ))
}

/// A full-viewport quad of `prog`, from a client array.
fn quad(prog: GLuint, w: u32, h: u32) {
    static POS: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glUseProgram(prog);
        let s = glGetUniformLocation(prog, c"s".as_ptr());
        if s >= 0 {
            glUniform1i(s, 0);
        }
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE as GLboolean, 0, POS.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw is accepted");
    }
}

/// A SIDE x SIDE x DEPTH texture of `fm`, one level, NEAREST, on unit 0,
/// each slice uploaded with its own texels.
fn volume(fm: &Fmt) -> GLuint {
    let data: Vec<u8> = (0..DEPTH)
        .flat_map(|z| (0..SIDE).flat_map(move |y| (0..SIDE).flat_map(move |x| (fm.upload)(x, y, z))))
        .collect();
    let mut t = 0;
    // SAFETY: plain GL calls; `data` outlives the glTexImage3D.
    unsafe {
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_3D, t);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexImage3D(
            GL_TEXTURE_3D,
            0,
            fm.internal as GLint,
            SIDE as GLsizei,
            SIDE as GLsizei,
            DEPTH as GLsizei,
            0,
            fm.format,
            fm.type_,
            data.as_ptr() as *const c_void,
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "{}: the volume is made", fm.name);
    }
    t
}

/// A framebuffer with slice `z` of `tex` as colour attachment 0, bound and
/// complete.
fn slice_fbo(tex: GLuint, z: u32, fm: &Fmt) -> GLuint {
    let mut fbo = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, z as GLint);
        assert_eq!(
            glCheckFramebufferStatus(GL_FRAMEBUFFER),
            GL_FRAMEBUFFER_COMPLETE,
            "{} slice {z}: colour-renderable",
            fm.name
        );
    }
    fbo
}

/// Render into slice `z` of `tex` with the fill `tag`; the framebuffer is
/// left bound. Returns the render's target record.
fn render_slice(tex: GLuint, z: u32, fm: &Fmt, writer: GLuint, tag: u8) -> (GLuint, Target) {
    let fbo = slice_fbo(tex, z, fm);
    frames().fill = Some(Fill { bpp: fm.bpp, tag, texel: fm.render });
    let n = frames().rendered.len();
    quad(writer, SIDE, SIDE);
    let f = frames();
    assert_eq!(f.rendered.len(), n + 1, "{} slice {z}: the draw renders", fm.name);
    let r = *f.rendered.last().unwrap();
    (fbo, r)
}

/// Bind framebuffer 0 and draw with `sampler`: the bind it was handed.
fn sample(sampler: GLuint) -> Seen {
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    let n = frames().seen.len();
    quad(sampler, 16, 16);
    let f = frames();
    assert_eq!(f.seen.len(), n + 1, "the sampling draw binds the volume");
    f.seen.last().unwrap().clone()
}

/// `bpp` bytes at `addr` of host memory.
fn bytes_at(addr: u64, bpp: u32) -> Vec<u8> {
    // SAFETY: an address inside GL-core storage or a native copy, both host
    // memory the OSAL above allocated (the callers stay inside them).
    unsafe { core::slice::from_raw_parts(addr as *const u8, bpp as usize).to_vec() }
}

/// Texel (x, y) of slice z of the grid whose level 0 starts at `grid`.
fn grid_texel(grid: u64, fm: &Fmt, x: u32, y: u32, z: u32) -> Vec<u8> {
    let (cx, cy) = ((z % COLS) * SIDE, (z / COLS) * SIDE);
    bytes_at(grid + u64::from(((cy + y) * SIDE * COLS + cx + x) * fm.bpp), fm.bpp)
}

/// Texel (x, y, z) of the native copy `b` points at, where the TPU reads it.
fn copy_texel(b: &Seen, fm: &Fmt, x: u32, y: u32, z: u32) -> Vec<u8> {
    let at = native_vol::texel_index((SIDE, SIDE, DEPTH), 0, x, y, z) * fm.bpp;
    assert!(at + fm.bpp <= b.bytes, "inside the copy");
    bytes_at(b.base_gpu + u64::from(at), fm.bpp)
}

/// The upload's texel in the store's class: RGBA8 as it is; RG16I with
/// b 0 and a 1 (the GL core's expansion of a two-channel upload).
fn stored_upload(fm: &Fmt, x: u32, y: u32, z: u32) -> Vec<u8> {
    let u = (fm.upload)(x, y, z);
    if fm.integer {
        [u, 0i16.to_le_bytes().to_vec(), 1i16.to_le_bytes().to_vec()].concat()
    } else {
        u
    }
}

/* ---------------------------------------------------------- the words -- */

/// TEXSTATE_IMAGE_WORD0 (texstate.xml): textype [0:2], swiz0..3 at
/// [14:16], [11:13], [8:10], [5:7], width - 1 [34:47], height - 1 [48:61].
fn word0(d: &[u32]) -> u64 {
    u64::from(d[0]) | u64::from(d[1]) << 32
}
fn textype(d: &[u32]) -> u64 {
    word0(d) & 7
}
fn extent(d: &[u32]) -> (u64, u64) {
    let w = word0(d);
    (((w >> 34) & 0x3fff) + 1, ((w >> 48) & 0x3fff) + 1)
}
fn swizzle(d: &[u32]) -> [u64; 4] {
    let w = word0(d);
    [(w >> 14) & 7, (w >> 11) & 7, (w >> 8) & 7, (w >> 5) & 7]
}
/// TEXSTATE_STRIDE_IMAGE_WORD1 (texstate.xml:315-331): stride - 1 [0:14],
/// texaddr [16:53] in 4-byte units.
fn stride_word(d: &[u32]) -> (u64, u64) {
    let w = u64::from(d[2]) | u64::from(d[3]) << 32;
    ((w & 0x7fff) + 1, ((w >> 16) & ((1 << 38) - 1)) << 2)
}

/// texstate.xml's SWIZ values: SRC_CHAN0..3 are 0..3, SRC_ONE 4.
const CHAN: [u64; 4] = [0, 1, 2, 3];
const ONE: u64 = 4;

/// Section 5: the swizzle each format's 3D descriptor reads, either arm.
fn check_swizzle(b: &Seen, fm: &Fmt, arm: &str) {
    assert_eq!(b.format, fm.store, "{} {arm}: kept in its four-channel class", fm.name);
    let want = if fm.integer {
        assert_eq!(b.no_alpha, 1, "{} {arm}: the GL core says the format has no alpha", fm.name);
        [CHAN[0], CHAN[1], CHAN[2], ONE]
    } else {
        CHAN
    };
    assert_eq!(swizzle(&b.desc), want, "{} {arm}: (r, g, b) from the texel, alpha as the format says", fm.name);
}

/* ------------------------------------------- the slice select, executed -- */

/// textureLod of a `sampler3D` at the uniform coordinate `c` in a vertex
/// shader (its outputs are exact float bits), compiled with the grid arm and
/// run in the byte model over descriptor `desc` with `layers` slices: the
/// four channels, and the record's `native_cube`.
fn grid_lookup(desc: &[u32], layers: u32, c: [f32; 3]) -> ([u32; 4], u8) {
    const SRC: &str = "#version 300 es\nprecision highp float;\nuniform highp sampler3D s;\n\
                       uniform highp vec3 c;\nin vec4 a;\nout vec4 v;\n\
                       void main() { gl_Position = a; v = textureLod(s, c, 0.0); }\n";
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(SRC).unwrap();
        let l = lower::compile_to_ir(a, Stage::Vertex, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_vertex(&l.module, &l.reflection, a).unwrap_or_else(|e| panic!("refused: {e:?}"));
        // SAFETY: the record's code and uniform rows live in `keep`.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let name_of =
            |n: &[c_char]| -> String { n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect() };
        let mut inp = usc_exec::sentinel_inputs(1.0e30);
        /* the shared file as the driver fills it: the sampler's descriptor,
         * then the uniform block by name */
        inp.shared[..desc.len()].copy_from_slice(desc);
        let base = desc.len();
        for u in rows.iter().filter(|u| u.dword_off != SHC_UNIFORM_NO_BLOCK) {
            for k in 0..u.dwords as usize {
                inp.shared[base + u.dword_off as usize + k] = match name_of(&u.name).as_str() {
                    "c" => c.get(k).copied().unwrap_or(0.0).to_bits(),
                    "pvr_layers_s" => (layers as f32).to_bits(),
                    _ => 0,
                };
            }
        }
        let out = usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("the byte model: {e}"));
        /* gl_Position is outputs 0..3; v follows */
        ([4u32, 5, 6, 7].map(|k| *out.get(&k).expect("an output")), rec.native_cube)
    })
    .unwrap()
}

/* ---------------------------------------------------------- the tests -- */

/// (a) The grid of slices, the switch off (its default): each slice renders
/// at its grid cell at the grid's pitch, reads back as drawn, and the
/// sampling bind and descriptor are the grid's.
fn grid_arm(fm: &Fmt) {
    let (_g, _ctx) = start(false);
    let writer = write_program(fm);
    let sampler = sample_program(fm);
    let tex = volume(fm);
    /* two slices, in two columns and two rows of the grid */
    let (fbo0, t0) = render_slice(tex, 0, fm, writer, 0x31);
    let (fbo3, t3) = render_slice(tex, 3, fm, writer, 0x52);
    let grid = t0.0;
    for (z, t) in [(0, t0), (3, t3)] {
        let want = grid + u64::from(((z / COLS) * SIDE * SIDE * COLS + (z % COLS) * SIDE) * fm.bpp);
        assert_eq!(t.0, want, "{} slice {z}: the target is the slice's grid cell", fm.name);
        assert_eq!((t.1, t.2, t.3), (SIDE, SIDE, SIDE * COLS), "{} slice {z}: the slice, at the grid's pitch", fm.name);
    }

    let b = sample(sampler);
    assert_eq!(b.type_, GLES_TEXTYPE_3D, "{}: the grid of slices", fm.name);
    assert_eq!(b.layers as u32, DEPTH, "{}: the slice count the shader is told", fm.name);
    assert_eq!((b.width, b.height, b.stride), (SIDE * COLS, SIDE * COLS, SIDE * COLS), "{}: the grid", fm.name);
    assert_eq!(b.base_gpu, grid, "{}: the image is the storage the slices were rendered into", fm.name);
    assert_eq!(textype(&b.desc), 4, "{}: TEXSTATE_TEXTYPE_STRIDE, one 2D image", fm.name);
    assert_eq!(extent(&b.desc), (u64::from(SIDE * COLS), u64::from(SIDE * COLS)), "{}: the grid's extent", fm.name);
    /* texaddr holds a 40-bit device address; the host's are pointers */
    let addr = grid & ((1 << 40) - 1);
    assert_eq!(stride_word(&b.desc), (u64::from(SIDE * COLS), addr), "{}: the grid's stride and address", fm.name);
    check_swizzle(&b, fm, "grid");

    /* On the grid the sampling draw is recorded into the frame that holds
     * the renders (the GL core submits nothing for it: the back end orders
     * the render passes of one frame). Once the frame is done, the grid
     * holds the renders at the slices' cells and the uploads elsewhere. */
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    for z in 0..DEPTH {
        for (x, y) in [(0, 0), (5, 9), (SIDE - 1, SIDE - 1)] {
            let want = match z {
                0 => (fm.render)(0x31, x, y)[..fm.bpp as usize].to_vec(),
                3 => (fm.render)(0x52, x, y)[..fm.bpp as usize].to_vec(),
                _ => stored_upload(fm, x, y, z),
            };
            assert_eq!(grid_texel(grid, fm, x, y, z), want, "{} slice {z} ({x}, {y}) in the grid", fm.name);
        }
    }

    /* glReadPixels of a slice's framebuffer reads that slice */
    for (fbo, z, tag) in [(fbo0, 0u32, 0x31u8), (fbo3, 3, 0x52)] {
        // SAFETY: plain GL calls; `px` holds one row of SIDE pixels of 16
        // bytes, the widest the read writes.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            let mut px = vec![0u8; (SIDE * 16) as usize];
            let y = 7;
            let (format, type_, out) =
                if fm.integer { (GL_RGBA_INTEGER, GL_INT, 16) } else { (GL_RGBA, GL_UNSIGNED_BYTE, 4) };
            glReadPixels(0, y as GLint, SIDE as GLsizei, 1, format, type_, px.as_mut_ptr() as *mut c_void);
            assert_eq!(glGetError(), GL_NO_ERROR, "{} slice {z}: the read is accepted", fm.name);
            for x in [0, 3, SIDE - 1] {
                let got = &px[(x * out) as usize..((x + 1) * out) as usize];
                let r = (fm.render)(tag, x, y);
                let want: Vec<u8> = if fm.integer {
                    /* RGBA_INTEGER / INT: r, g as stored, b 0, a 1 */
                    let r0 = i16::from_le_bytes([r[0], r[1]]) as i32;
                    let g0 = i16::from_le_bytes([r[2], r[3]]) as i32;
                    [r0, g0, 0, 1].iter().flat_map(|v| v.to_le_bytes()).collect()
                } else {
                    r[..4].to_vec()
                };
                assert_eq!(got, &want[..], "{} slice {z}: read back ({x}, {y})", fm.name);
            }
        }
    }
}

#[test]
fn the_grid_arm_renders_and_samples_each_slice_rgba8() {
    grid_arm(&RGBA8);
}

#[test]
fn the_grid_arm_renders_and_samples_each_slice_rg16i() {
    grid_arm(&RG16I);
}

/// (a) The online compiler's slice select on the grid, executed: for r =
/// (z + 0.5) / 4 the look-up samples the grid at column z % 2, row z / 2,
/// at (x, y) inside that cell, over the descriptor the draw packs for the
/// grid.
#[test]
fn the_grid_arms_slice_select_lands_on_the_slices_cell() {
    let (_g, _ctx) = start(false);
    let fm = &RGBA8;
    let sampler = sample_program(fm);
    let _tex = volume(fm);
    let b = sample(sampler);
    assert_eq!(b.type_, GLES_TEXTYPE_3D);
    let (x, y) = (0.3f32, 0.6f32);
    let mut seen = Vec::new();
    for z in 0..DEPTH {
        let r = (z as f32 + 0.5) / DEPTH as f32;
        let (got, native) = grid_lookup(&b.desc, DEPTH, [x, y, r]);
        assert_eq!(native & 4, 0, "the grid arm's record asks for no native volume");
        /* the cell: u = (z % 2 + x) / 2, v = (z / 2 + y) / 2 of the grid */
        let u = ((z % COLS) as f32 + x) / COLS as f32;
        let v = ((z / COLS) as f32 + y) / (DEPTH / COLS) as f32;
        let want = [0, 1, 2, 3].map(|k| usc_exec::sample_model(b.desc[0], u.to_bits(), v.to_bits(), k));
        assert_eq!(got, want, "slice {z}: sampled at column {}, row {}", z % COLS, z / COLS);
        seen.push(got);
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), DEPTH as usize, "four slices, four different cells");
}

/// (b) The TPU's own volume, the switch on: the copy is made from the
/// rendered grid, made again after the next render, and holds the grid's
/// texels slice for slice.
fn native_arm(fm: &Fmt) {
    let (_g, _ctx) = start(true);
    let writer = write_program(fm);
    let sampler = sample_program(fm);
    let tex = volume(fm);
    let (_, t0) = render_slice(tex, 0, fm, writer, 0x31);
    let (_, t3) = render_slice(tex, 3, fm, writer, 0x52);
    let grid = t0.0;
    assert_eq!(
        t3.0 - grid,
        u64::from((SIDE * SIDE * COLS + SIDE) * fm.bpp),
        "{}: slice 3 renders at column 1, row 1 of the grid",
        fm.name
    );
    assert_eq!(t3.3, SIDE * COLS, "{}: at the grid's pitch", fm.name);

    let check_copy = |b: &Seen, rendered: &[(u32, u8)]| {
        assert_eq!(b.type_, GLES_TEXTYPE_3D_TWIDDLED, "{}: the native-3D program gets the TPU's volume", fm.name);
        assert_eq!(textype(&b.desc), 2, "{}: TEXSTATE_TEXTYPE_3D", fm.name);
        assert_eq!(extent(&b.desc), (u64::from(SIDE), u64::from(SIDE)), "{}: one slice's extent", fm.name);
        check_swizzle(b, fm, "native");
        for z in 0..DEPTH {
            for (x, y) in [(0, 0), (5, 9), (17, 2), (SIDE - 1, SIDE - 1)] {
                let g = grid_texel(grid, fm, x, y, z);
                assert_eq!(copy_texel(b, fm, x, y, z), g, "{} ({x}, {y}, {z}): the copy is the grid's", fm.name);
                let want = match rendered.iter().find(|(s, _)| *s == z) {
                    Some((_, tag)) => (fm.render)(*tag, x, y)[..fm.bpp as usize].to_vec(),
                    None => stored_upload(fm, x, y, z),
                };
                assert_eq!(g, want, "{} ({x}, {y}, {z}): what was drawn or uploaded", fm.name);
            }
        }
    };

    let n0 = native_vol::copies();
    let b = sample(sampler);
    assert_eq!(native_vol::copies() - n0, 1, "{}: copied from the drawn image", fm.name);
    check_copy(&b, &[(0, 0x31), (3, 0x52)]);

    /* a third render, into slice 2: the copy is stale and made again */
    render_slice(tex, 2, fm, writer, 0x73);
    let b2 = sample(sampler);
    assert_eq!(native_vol::copies() - n0, 2, "{}: the render moved the stamp, the copy is remade", fm.name);
    check_copy(&b2, &[(0, 0x31), (2, 0x73), (3, 0x52)]);

    /* sampled again with nothing rendered: the same copy */
    let b3 = sample(sampler);
    assert_eq!(native_vol::copies() - n0, 2, "{}: nothing moved, the copy is kept", fm.name);
    check_copy(&b3, &[(0, 0x31), (2, 0x73), (3, 0x52)]);
}

#[test]
fn the_native_arm_copies_each_rendered_slice_rgba8() {
    native_arm(&RGBA8);
}

#[test]
fn the_native_arm_copies_each_rendered_slice_rg16i() {
    native_arm(&RG16I);
}
