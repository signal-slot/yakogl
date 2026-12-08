// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: layers of a 2D array texture rendered into through a framebuffer
//! (glFramebufferTextureLayer) and then sampled by a `sampler2DArray`
//! program never send the TPU to an address outside the texture, and each
//! layer reads back what was drawn into it -- for RGBA8, RGBA16F, an R/RG
//! integer format (RG16I) and a 16-byte one (RGBA32UI).
//!
//! The defect (AM62P dEQP-GLES3 at 472630df, tree row 1: 32
//! fbo.color.tex2darray.* Fail and 102 GPU hang recoveries): a program the
//! online compiler built for the TPU's own 2D array (`pvr_native_array`, on
//! by default since 02c5c9af) reaches its layer by the texture address
//! override (`smp` `tao`): `base + clamp(layer, 0, depth) * layer_size`,
//! with `depth` IMAGE_WORD1 bits 4..14 (descriptor dword 2), `layer_size`
//! image meta dword 4 and `base` meta dwords 5 and 6
//! (select.rs `array_layer_addr`). Only the twiddled copy's descriptor
//! (GLES_TEXTYPE_2D_ARRAY_TWIDDLED) published dwords 5 and 6. When the draw
//! hands such a program the stacked image instead (GLES_TEXTYPE_2D_ARRAY:
//! at 472630df whenever the layer was rendered in the open frame, which is
//! dEQP's order; at the tip for a framebuffer that holds the array, or when
//! no copy can be made), the base was 0 and the layer size the whole
//! stacked image's: the TPU fetched from a small unmapped address, a TCU
//! fault and a GPU hang recovery per draw. Now the stacked image's
//! descriptor publishes its own address in dwords 5 and 6 and a layer size
//! of 0, so such a program reads the image the image words describe, inside
//! the texture (the stacked program reads none of the three dwords).
//!
//! A stand-in back end models the frame, as tests/pvr_fbo_tex3d_slices.rs
//! does: a draw is recorded into the open frame (`kick_id`), and `flush`
//! submits it, which "renders" by writing, on the CPU, each target the
//! frame's draws named, texel by texel at the target's row pitch, with the
//! pattern of that draw. Each sampling draw's binding 0 is packed with the
//! PowerVR's own descriptor builder (`pvr::backend::texture_descriptor`,
//! what `pvr_backend_draw` packs) inside the draw.
//!
//! What it cannot see: the GPU's sampling of the descriptor.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_fbo_tex2darray_layers
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{
    draw_pitch, GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA16I,
    GLES_TEXFMT_RGBA32UI, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_2D_ARRAY_TWIDDLED,
};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::native_array;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::pvr::backend::texture_descriptor;
use yakogl::shaderc::{pvr_set_native_array, PVR_NATIVE_ARRAY_DEFAULT};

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
    layers: u16,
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

fn seen_of(t: &GlesTextureBind) -> Seen {
    Seen {
        type_: t.type_,
        format: t.format,
        layers: t.layers,
        stride: t.stride_texels,
        base_gpu: t.base_gpu,
        bytes: t.bytes,
        desc: texture_descriptor(t).to_vec(),
    }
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
        let s = seen_of(&d.textures[0]);
        f.seen.push(s);
    }
    if d.target_gpu != 0 {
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
    b.name = c"pvr-fbo-tex2darray-layers".as_ptr() as *const c_char;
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
/// Every allocation is remembered, so a test can ask which one an address
/// falls in.
static ALLOCS: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());

unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice());
    let cpu = mem.as_mut_ptr() as *mut c_void;
    ALLOCS.lock().unwrap_or_else(|e| e.into_inner()).push((cpu as u64, size));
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

/// The allocation holding `addr`, as (start, end).
fn allocation_of(addr: u64) -> Option<(u64, u64)> {
    let a = ALLOCS.lock().unwrap_or_else(|e| e.into_inner());
    a.iter().find(|(s, n)| addr >= *s && addr < s + *n as u64).map(|(s, n)| (*s, s + *n as u64))
}

/// One test at a time: the back end, the OSAL, the GL core, the compiler's
/// arena and the native switch are process-wide.
static SERIAL: Mutex<()> = Mutex::new(());

/// The context `start` made, freed at the end of the test (pass or fail),
/// and the native-array switch put back at its default.
struct Ctx(*mut yakogl::gl::context::GlContext);

impl Drop for Ctx {
    fn drop(&mut self) {
        pvr_set_native_array(PVR_NATIVE_ARRAY_DEFAULT);
        // SAFETY: the context `start` made.
        unsafe { yakogl::gl::context::gl_context_destroy(self.0) };
    }
}

/// A fresh 16x16 context on the stand-in with the native-array switch on
/// (it is read when a shader compiles, so the programs are made after
/// this); the guard serialises the tests.
fn start() -> (MutexGuard<'static, ()>, Ctx) {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; both tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &STAND_IN;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        pvr_set_native_array(1);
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

/// Side of a layer and the layer count.
const SIDE: u32 = 16;
const LAYERS: u32 = 4;

/// One format of the test: its GL names, the store class the PowerVR keeps
/// it in and that class's bytes per texel, what a render writes and what
/// the upload holds (already in the store's class).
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
    /// The upload's texel (x, y) of layer l, in the GL format's own bytes.
    upload: fn(u32, u32, u32) -> Vec<u8>,
    /// [`Fmt::upload`] in the store's class.
    stored: fn(u32, u32, u32) -> Vec<u8>,
}

/// A store texel of `n` bytes: byte k is `tag ^ (x * 7 + y * 13 + k)`.
fn pattern(n: usize, tag: u8, x: u32, y: u32) -> [u8; 16] {
    let mut t = [0; 16];
    for (k, b) in t.iter_mut().enumerate().take(n) {
        *b = tag ^ (x as u8).wrapping_mul(7).wrapping_add((y as u8).wrapping_mul(13)).wrapping_add(k as u8);
    }
    t
}

fn rgba8_render(tag: u8, x: u32, y: u32) -> [u8; 16] {
    pattern(4, tag, x, y)
}
fn rgba8_upload(x: u32, y: u32, l: u32) -> Vec<u8> {
    vec![0x80 + l as u8, 0x40 + x as u8, 0x20 + y as u8, 0xf0 - l as u8]
}

fn rgba16f_render(tag: u8, x: u32, y: u32) -> [u8; 16] {
    pattern(8, tag, x, y)
}
/// Half floats l + x/32, y/32, 0.5, 1.0.
fn rgba16f_upload(x: u32, y: u32, l: u32) -> Vec<u8> {
    let h = |v: f32| half(v).to_le_bytes();
    [h(l as f32 + x as f32 / 32.0), h(y as f32 / 32.0), h(0.5), h(1.0)].concat()
}
/// An f32 to an IEEE half (exact for the values used here).
fn half(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    if v == 0.0 {
        return sign;
    }
    let e = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let m = ((b >> 13) & 0x3ff) as u16;
    sign | ((e as u16) << 10) | m
}

/// RG16I in its RGBA16I store: r = -tag * 256 - x, g = y + 1000, b and a 0.
fn rg16i_render(tag: u8, x: u32, y: u32) -> [u8; 16] {
    let r = -(i32::from(tag) * 256) - x as i32;
    let g = y as i32 + 1000;
    let mut t = [0; 16];
    t[0..2].copy_from_slice(&(r as i16).to_le_bytes());
    t[2..4].copy_from_slice(&(g as i16).to_le_bytes());
    t
}
fn rg16i_upload(x: u32, y: u32, l: u32) -> Vec<u8> {
    let r = (l * 100 + x) as i16;
    let g = -(y as i16) - 7;
    [r.to_le_bytes(), g.to_le_bytes()].concat()
}
/// The GL core's expansion of a two-channel integer upload: b 0, a 1.
fn rg16i_stored(x: u32, y: u32, l: u32) -> Vec<u8> {
    [rg16i_upload(x, y, l), 0i16.to_le_bytes().to_vec(), 1i16.to_le_bytes().to_vec()].concat()
}

fn rgba32ui_render(tag: u8, x: u32, y: u32) -> [u8; 16] {
    pattern(16, tag, x, y)
}
fn rgba32ui_upload(x: u32, y: u32, l: u32) -> Vec<u8> {
    [l * 0x0101_0101 + 7, x + 0x1000, y + 0x20000, 0xdead_0000 + l].iter().flat_map(|v| v.to_le_bytes()).collect()
}

const FORMATS: [Fmt; 4] = [
    Fmt {
        name: "rgba8",
        internal: GL_RGBA8,
        format: GL_RGBA,
        type_: GL_UNSIGNED_BYTE,
        store: GLES_TEXFMT_RGBA8,
        bpp: 4,
        integer: false,
        render: rgba8_render,
        upload: rgba8_upload,
        stored: rgba8_upload,
    },
    Fmt {
        name: "rgba16f",
        internal: GL_RGBA16F,
        format: GL_RGBA,
        type_: GL_HALF_FLOAT,
        store: GLES_TEXFMT_RGBA16F,
        bpp: 8,
        integer: false,
        render: rgba16f_render,
        upload: rgba16f_upload,
        stored: rgba16f_upload,
    },
    Fmt {
        name: "rg16i",
        internal: GL_RG16I,
        format: GL_RG_INTEGER,
        type_: GL_SHORT,
        store: GLES_TEXFMT_RGBA16I,
        bpp: 8,
        integer: true,
        render: rg16i_render,
        upload: rg16i_upload,
        stored: rg16i_stored,
    },
    Fmt {
        name: "rgba32ui",
        internal: GL_RGBA32UI,
        format: GL_RGBA_INTEGER,
        type_: GL_UNSIGNED_INT,
        store: GLES_TEXFMT_RGBA32UI,
        bpp: 16,
        integer: true,
        render: rgba32ui_render,
        upload: rgba32ui_upload,
        stored: rgba32ui_upload,
    },
];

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
        let t = if fm.name.contains("ui") { "uvec4" } else { "ivec4" };
        program(&format!(
            "#version 300 es\nprecision highp float;\nlayout(location=0) out highp {t} o;\n\
             void main() {{ o = {t}(3, 5, 0, 0); }}\n"
        ))
    } else {
        program(
            "#version 300 es\nprecision mediump float;\nout vec4 o;\n\
             void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n",
        )
    }
}

/// The FBO-to-window shape: the array sampled with a `sampler2DArray` (an
/// integer one for an integer format) at layer `layer`, which the online
/// compiler builds for the TPU's own array (`pvr_native_array` on).
fn sample_program(fm: &Fmt, layer: u32) -> GLuint {
    let s = match (fm.integer, fm.name.contains("ui")) {
        (false, _) => "sampler2DArray",
        (true, true) => "usampler2DArray",
        (true, false) => "isampler2DArray",
    };
    program(&format!(
        "#version 300 es\nprecision highp float;\nuniform highp {s} s;\nout vec4 o;\n\
         void main() {{ o = vec4(texture(s, vec3(0.5, 0.5, {layer}.0))); }}\n"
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

/// A SIDE x SIDE x LAYERS array of `fm`, one level, NEAREST, on unit 0,
/// each layer uploaded with its own texels.
fn array(fm: &Fmt) -> GLuint {
    let data: Vec<u8> = (0..LAYERS)
        .flat_map(|l| (0..SIDE).flat_map(move |y| (0..SIDE).flat_map(move |x| (fm.upload)(x, y, l))))
        .collect();
    let mut t = 0;
    // SAFETY: plain GL calls; `data` outlives the glTexImage3D.
    unsafe {
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D_ARRAY, t);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexImage3D(
            GL_TEXTURE_2D_ARRAY,
            0,
            fm.internal as GLint,
            SIDE as GLsizei,
            SIDE as GLsizei,
            LAYERS as GLsizei,
            0,
            fm.format,
            fm.type_,
            data.as_ptr() as *const c_void,
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "{}: the array is made", fm.name);
    }
    t
}

/// A framebuffer with layer `l` of `tex` as colour attachment 0, bound and
/// complete.
fn layer_fbo(tex: GLuint, l: u32, fm: &Fmt) -> GLuint {
    let mut fbo = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, l as GLint);
        assert_eq!(
            glCheckFramebufferStatus(GL_FRAMEBUFFER),
            GL_FRAMEBUFFER_COMPLETE,
            "{} layer {l}: colour-renderable",
            fm.name
        );
    }
    fbo
}

/// Render into layer `l` of `tex` with the fill `tag`; the framebuffer is
/// left bound. Returns the render's target record.
fn render_layer(tex: GLuint, l: u32, fm: &Fmt, writer: GLuint, tag: u8) -> Target {
    layer_fbo(tex, l, fm);
    frames().fill = Some(Fill { bpp: fm.bpp, tag, texel: fm.render });
    let n = frames().rendered.len();
    quad(writer, SIDE, SIDE);
    let mut f = frames();
    f.fill = None;
    assert_eq!(f.rendered.len(), n + 1, "{} layer {l}: the draw renders", fm.name);
    *f.rendered.last().unwrap()
}

/// Draw `sampler` into the framebuffer bound now: binding 0 as handed.
fn sample(sampler: GLuint) -> Seen {
    let n = frames().seen.len();
    quad(sampler, SIDE, SIDE);
    let f = frames();
    assert_eq!(f.seen.len(), n + 1, "the sampling draw binds the array");
    f.seen.last().unwrap().clone()
}

/// `n` bytes at `addr` of host memory.
fn bytes_at(addr: u64, n: u32) -> Vec<u8> {
    // SAFETY: an address inside GL-core storage or a native copy, both host
    // memory the OSAL above allocated (the callers stay inside them).
    unsafe { core::slice::from_raw_parts(addr as *const u8, n as usize).to_vec() }
}

/// Texel (x, y) of layer `l` of the one-level native copy `b` points at
/// (each layer a twiddled level 0, 4 KiB aligned; SIDE is a power of two,
/// so texel (0, 0) is first and (SIDE-1, SIDE-1) last).
fn copy_texel(b: &Seen, fm: &Fmt, l: u32, corner: bool) -> Vec<u8> {
    let layer = native_array::layer_bytes(SIDE, SIDE, fm.bpp, true);
    let at = l * layer + if corner { (SIDE * SIDE - 1) * fm.bpp } else { 0 };
    assert!(at + fm.bpp <= b.bytes, "inside the copy");
    bytes_at(b.base_gpu + u64::from(at), fm.bpp)
}

/* ---------------------------------------------------------- the words -- */

/// TEXSTATE_IMAGE_WORD0 (texstate.xml): width - 1 [34:47], height - 1
/// [48:61].
fn extent(d: &[u32]) -> (u64, u64) {
    let w = u64::from(d[0]) | u64::from(d[1]) << 32;
    (((w >> 34) & 0x3fff) + 1, ((w >> 48) & 0x3fff) + 1)
}

/// Every address a native-array program's `tao` can send the TPU to over
/// descriptor `d`, as select.rs `array_layer_addr` computes it: `base`
/// (meta dwords 5 and 6) + `layer` (clamped to 0 ..= `depth`, IMAGE_WORD1
/// bits 4..14 of dword 2) * `layer_size` (meta dword 4).
fn tao_addresses(d: &[u32]) -> Vec<u64> {
    let depth = (d[2] >> 4) & 0x7ff;
    let size = u64::from(d[4]);
    let base = u64::from(d[5]) | u64::from(d[6]) << 32;
    (0..=depth).map(|l| base.wrapping_add(u64::from(l) * size)).collect()
}

/// The bytes the image words of `b` cover from their start: its stride (or
/// width) times its height, at its store's texel size; for the twiddled
/// copy, one layer (meta dword 4).
fn image_span(b: &Seen, fm: &Fmt) -> u64 {
    if b.type_ == GLES_TEXTYPE_2D_ARRAY_TWIDDLED {
        u64::from(b.desc[4])
    } else {
        let (w, h) = extent(&b.desc);
        u64::from(b.stride).max(w) * h * u64::from(fm.bpp)
    }
}

/// The TCU fault of row 1 at 472630df: every layer address a native-array
/// program can reach over `b`'s descriptor is inside the memory `b` binds,
/// with the whole image the words describe after it.
fn check_no_fault(b: &Seen, fm: &Fmt, what: &str) {
    let (lo, hi) = allocation_of(b.base_gpu).unwrap_or_else(|| panic!("{} {what}: the bind is allocated", fm.name));
    let span = image_span(b, fm);
    for (l, a) in tao_addresses(&b.desc).into_iter().enumerate() {
        assert!(
            a >= lo && a.saturating_add(span) <= hi,
            "{} {what}: layer {l}'s address {a:#x} (+{span:#x} bytes) is outside the texture's memory \
             {lo:#x}..{hi:#x} (dwords 4..6 = {:#x} {:#x} {:#x}): a TCU fault on the GPU",
            fm.name,
            b.desc[4],
            b.desc[5],
            b.desc[6]
        );
    }
}

/* ------------------------------------------------------------ the tests -- */

/// dEQP's order (fbo.color.tex2darray): render into layers 0, 2 and 3
/// through a framebuffer each, no glFlush, then bind the default framebuffer
/// and sample. Each render targets its own layer of the stacked storage;
/// the sampling draw hands the native-array program the twiddled copy,
/// made from what was drawn; each layer reads back its render, layer 1 its
/// upload; and no layer address leaves the copy.
#[test]
fn each_layer_rendered_reads_back_what_was_drawn_into_it() {
    for fm in &FORMATS {
        let (_g, _ctx) = start();
        let writer = write_program(fm);
        let sampler = sample_program(fm, 2);
        let tex = array(fm);
        let drawn = [0u32, 2, 3];
        let targets: Vec<Target> =
            drawn.iter().map(|&l| render_layer(tex, l, fm, writer, 0x30 + l as u8 * 0x11)).collect();
        /* each layer's render target is that layer of level 0, SIDE rows
         * apart at the level's pitch */
        let (t0, _, _, pitch, _) = targets[0];
        for (k, &l) in drawn.iter().enumerate() {
            let (gpu, w, h, p, _) = targets[k];
            assert_eq!((w, h, p), (SIDE, SIDE, pitch), "{} layer {l}: the target is one layer", fm.name);
            assert_eq!(gpu - t0, u64::from(l * SIDE * pitch * fm.bpp), "{} layer {l}: its own rows", fm.name);
        }
        // SAFETY: plain GL call.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
        let n0 = native_array::copies();
        let b = sample(sampler);
        assert_eq!(b.type_, GLES_TEXTYPE_2D_ARRAY_TWIDDLED, "{}: the TPU's own array", fm.name);
        assert_eq!(b.format, fm.store, "{}: kept in its class", fm.name);
        assert_eq!(native_array::copies() - n0, 1, "{}: copied from the drawn image", fm.name);
        check_no_fault(&b, fm, "native copy");
        for l in 0..LAYERS {
            for (corner, (x, y)) in [(false, (0, 0)), (true, (SIDE - 1, SIDE - 1))] {
                let got = copy_texel(&b, fm, l, corner);
                let want = match drawn.iter().position(|&d| d == l) {
                    Some(_) => (fm.render)(0x30 + l as u8 * 0x11, x, y)[..fm.bpp as usize].to_vec(),
                    None => (fm.stored)(x, y, l),
                };
                assert_eq!(got, want, "{} layer {l} texel ({x}, {y})", fm.name);
            }
        }
    }
}

/// The stacked image handed to a native-array program: a framebuffer that
/// holds the array samples it in the frame that renders into it (a feedback
/// loop, undefined in GL, which src/gl/draw.rs answers with the stacked
/// image, as it did at 472630df for every layer rendered in the open frame).
/// Undefined values are allowed; a GPU fault is not: the descriptor's layer
/// addresses stay inside the texture. Fails without the fix (meta dwords 5
/// and 6 were 0).
#[test]
fn a_native_program_over_the_stacked_image_reads_inside_the_texture() {
    for fm in &FORMATS {
        let (_g, _ctx) = start();
        let writer = write_program(fm);
        let tex = array(fm);
        for l in [1u32, 3] {
            let sampler = sample_program(fm, l);
            render_layer(tex, l, fm, writer, 0x51);
            let n0 = native_array::copies();
            let b = sample(sampler);
            assert_eq!(b.type_, GLES_TEXTYPE_2D_ARRAY, "{} layer {l}: the stacked image (feedback loop)", fm.name);
            assert_eq!(native_array::copies() - n0, 0, "{} layer {l}: no copy", fm.name);
            assert_eq!(u32::from(b.layers), LAYERS, "{}: the layer count", fm.name);
            check_no_fault(&b, fm, &format!("stacked, layer {l} attached"));
        }
    }
}

/// The same rule on the descriptor alone, for every store class a 2D array
/// is kept in and a few shapes: a stacked bind's meta dwords 5 and 6 are its
/// own address and dword 4 is 0, so whatever layer a native-array program
/// asks for, the override is the image's own address.
#[test]
fn a_stacked_array_descriptor_points_a_layer_address_at_itself() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for fm in &FORMATS {
        for (w, h, layers) in [(16u32, 16u32, 4u16), (5, 3, 7), (64, 32, 256)] {
            let mut t = GlesTextureBind::ZERO;
            t.type_ = GLES_TEXTYPE_2D_ARRAY;
            t.format = fm.store;
            t.layers = layers;
            t.width = w;
            t.height = h * u32::from(layers);
            t.stride_texels = w;
            t.base_gpu = 0x80_1234_5000;
            t.bytes = w * h * u32::from(layers) * fm.bpp;
            t.mip_levels = 1;
            let d = texture_descriptor(&t);
            let want = t.base_gpu;
            for (l, a) in tao_addresses(&d).into_iter().enumerate() {
                assert_eq!(a, want, "{} {w}x{h}x{layers}: layer {l}'s address is the image's own", fm.name);
            }
        }
    }
}
