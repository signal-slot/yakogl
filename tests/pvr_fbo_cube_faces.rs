// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Each of a cube map's six faces rendered through a framebuffer object on
//! the PowerVR, then sampled from framebuffer 0 by a `samplerCube` program:
//! dEQP-GLES3.functional.fbo.color.texcube.* (20 AM62P Fail lines,
//! docs/es3/fbo-fix-designs.md section 3).
//!
//! The case specifies the six faces with `glTexImage2D(..., NULL)`,
//! attaches each face in turn to one framebuffer, clears it and draws a flat
//! colour, binds framebuffer 0 and samples the cube. The program the online
//! compiler builds samples the TPU's own cube (`pvr_native_cube`, on by
//! default), so the draw must hand it the twiddled copy
//! (`gl::native_cube`) made from what the six renders left. The design's
//! four assertions, for RGBA8, RGBA16F and RGBA32I cubes of 64x64:
//!
//! - (a) the bind that reaches the back end is
//!   `GLES_TEXTYPE_CUBE_TWIDDLED_PROBE` whenever the program's record has
//!   `native_cube & 1`: never a stacked image under a native program;
//! - (b) `native_cube::copies()` went up by one after the six face renders;
//! - (c) face k, texel (x, y) of the copy at the twiddled index equals what
//!   face k's render left in the stacked storage (and that is face k's own
//!   render, not another face's);
//! - (d) the texture-state words of that bind equal the words of the same
//!   cube uploaded on the CPU (the path the CPU-uploaded cube tests pin,
//!   tests/pvr_int_cube.rs), the image address aside.
//!
//! The host has no GPU: a stand-in back end models the frame (a draw is
//! recorded into the open frame, `flush` submits it) and stands in for the
//! pixel engine by writing, at submit, a texel pattern of its own for each
//! face target the frame's draws named -- distinct per face, per texel and
//! per byte, at the draw's pitch and the format's bytes per texel.
//! `pvr::backend::texture_descriptor` is the real PowerVR descriptor
//! builder, called on every binding the stand-in is handed.
//!
//! Outcome on the host (2026-11-30, at 8ec15154): all four hold for the three
//! formats, so the design's src/pvr changes (the refusal and the
//! `CUBE_TWIDDLED_PROBE` descriptor arm) are not called for. Suspect 1 of
//! the design (the open frame kept the stacked image) was fixed in src/gl by
//! bd36ddd2 (tests/pvr_cube_rt.rs); with that flush taken out again, (a)
//! fails here. Suspects 2 (stamp, wait) and 3 (descriptor) are ruled out by
//! (b), (c) and (d). If the 20 board lines still fail on a build with
//! bd36ddd2, the next step is the design's board A/B with
//! `DEQP_PVR_NATIVE_CUBE=0`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_fbo_cube_faces
//! ```
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    draw_pitch, gles_surf_bytes_per_pixel, gles_texfmt_bytes, GlesDraw, GlesHeap, YakoglBackend, GLES_TEXTYPE_CUBE,
    GLES_TEXTYPE_CUBE_TWIDDLED_PROBE,
};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlTexture};
use yakogl::gl::draw::*;
use yakogl::gl::es3::glClearBufferiv;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::native_cube;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ------------------------------------------------------- the stand-in -- */

/// A descriptor's dwords (`pvr::backend::texture_descriptor`).
type Desc = [u32; 20]; /* TEX_DESC_DWORDS */

/// What a test reads of binding 0 of a draw that drew (`GlesTextureBind`
/// holds a CPU pointer, which a static cannot).
#[derive(Clone, Copy, Debug)]
struct Seen {
    type_: u8,
    format: u8,
    base_gpu: u64,
    bytes: u32,
    /// The real PowerVR descriptor of the binding with its image address
    /// zeroed, so two cubes' words compare.
    desc: Desc,
}

/// A colour target of the open frame: (address, width, height, pitch in
/// texels, bytes per texel, the face the test was painting, if any).
type Target = (u64, u32, u32, u32, u32, Option<u32>);

struct Frames {
    open: u32,
    submitted: u32,
    finished: u32,
    /// Something was recorded into the open frame.
    drew: bool,
    targets: Vec<Target>,
    flushes: u32,
    seen: Vec<Seen>,
    /// The face the test is rendering into, written by the stand-in PE.
    paint: Option<u32>,
}

static FRAMES: Mutex<Frames> = Mutex::new(Frames {
    open: 1,
    submitted: 0,
    finished: 0,
    drew: false,
    targets: Vec::new(),
    flushes: 0,
    seen: Vec::new(),
    paint: None,
});

fn frames() -> std::sync::MutexGuard<'static, Frames> {
    FRAMES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Byte `b` of texel (x, y) of face `face`'s render: at every texel and
/// byte the six faces differ (41 * k mod 256 is not 0 for k in 1..6), and
/// it varies along x and y, so a misplaced texel shows.
fn painted(face: u32, x: u32, y: u32, b: u32) -> u8 {
    (face * 41 + x * 3 + y * 7 + b * 13 + 1) as u8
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
    f.drew = true;
    if d.target_gpu != 0 {
        let paint = f.paint;
        f.targets.push((
            d.target_gpu,
            d.target_w,
            d.target_h,
            draw_pitch(d),
            gles_surf_bytes_per_pixel(d.target_format),
            paint,
        ));
    }
    if d.index_count != 0 {
        let t = &d.textures[0];
        let desc = yakogl::pvr::backend::texture_descriptor(&yakogl::backend::GlesTextureBind { base_gpu: 0, ..*t });
        f.seen.push(Seen { type_: t.type_, format: t.format, base_gpu: t.base_gpu, bytes: t.bytes, desc });
    }
    0
}
unsafe extern "C" fn s_flush() -> i32 {
    let mut f = frames();
    f.flushes += 1;
    if !f.drew {
        return 0;
    }
    /* the frame renders: every face target it named gets that face's
     * pattern (the last draw into a target wins, as the PE's would) */
    for (gpu, w, h, pitch, bpp, paint) in core::mem::take(&mut f.targets) {
        let Some(face) = paint else { continue };
        for y in 0..h {
            for x in 0..w {
                for b in 0..bpp {
                    let at = ((y * pitch + x) * bpp + b) as usize;
                    // SAFETY: the target is GL-core storage the OSAL below
                    // allocated: `h` rows of `pitch` texels of `bpp` bytes.
                    *(gpu as *mut u8).add(at) = painted(face, x, y, b);
                }
            }
        }
    }
    f.drew = false;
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

/// The PowerVR's flags (src/pvr/backend.rs `yakogl_backend_pvr`), as
/// tests/pvr_cube_rt.rs's stand-in.
static STAND_IN: YakoglBackend = YakoglBackend {
    name: c"pvr-fbo-cube-faces stand-in".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(s_init),
    shutdown: None,
    draw: Some(s_draw),
    flush: Some(s_flush),
    finish: Some(s_finish),
    finish_previous: None,
    kick_id: Some(s_kick_id),
    kick_pending: Some(s_kick_pending),
    heap_base: Some(s_heap_base),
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

/* ---------------------------------------------------------------- OSAL -- */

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

/// One test at a time: the back end, the OSAL and the GL core are statics.
static SERIAL: Mutex<()> = Mutex::new(());

/// The context `start` made; a failing assertion still frees its slot.
struct Ctx(*mut context::GlContext);

impl Drop for Ctx {
    fn drop(&mut self) {
        // SAFETY: the context `start` made.
        unsafe { context::gl_context_destroy(self.0) };
    }
}

/// A fresh 16x16 context on the stand-in, the native cube at its default;
/// the guard serialises the tests.
fn start() -> (std::sync::MutexGuard<'static, ()>, Ctx) {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; both tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &STAND_IN;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        yakogl::shaderc::pvr_set_native_cube(yakogl::shaderc::PVR_NATIVE_CUBE_DEFAULT);
        let ctx = context::gl_context_create(16, 16);
        assert!(!ctx.is_null(), "context pool exhausted");
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
        ctx
    };
    {
        let mut f = frames();
        let open = f.open + 1;
        *f = Frames {
            open,
            submitted: open - 1,
            finished: open - 1,
            drew: false,
            targets: Vec::new(),
            flushes: 0,
            seen: Vec::new(),
            paint: None,
        };
    }
    (g, Ctx(ctx))
}

/* ------------------------------------------------------------ the GL -- */

/// A cube format of the test: GL's (internal format, format, type), the
/// fragment shaders that draw into a face and that sample the cube, and the
/// clear.
struct Fmt {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    ty: GLenum,
    integer: bool,
}

const FORMATS: [Fmt; 3] = [
    Fmt { name: "rgba8", internal: GL_RGBA8, format: GL_RGBA, ty: GL_UNSIGNED_BYTE, integer: false },
    Fmt { name: "rgba16f", internal: GL_RGBA16F, format: GL_RGBA, ty: GL_HALF_FLOAT, integer: false },
    Fmt { name: "rgba32i", internal: GL_RGBA32I, format: GL_RGBA_INTEGER, ty: GL_INT, integer: true },
];

const VS: &str = "#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
const FS_FLAT: &str = "#version 300 es\nprecision mediump float;\nuniform vec4 u_color;\nout vec4 o;\n\
                       void main() { o = u_color; }\n";
const FS_FLAT_INT: &str = "#version 300 es\nprecision highp int;\nuniform ivec4 u_color;\nout ivec4 o;\n\
                           void main() { o = u_color; }\n";
/* dEQP's texcube reads the cube by direction from a varying; a constant
 * direction keeps the program the same kind (one samplerCube) */
const FS_CUBE: &str = "#version 300 es\nprecision mediump float;\nuniform samplerCube s;\nout vec4 o;\n\
                       void main() { o = texture(s, vec3(0.0, 1.0, 0.0)); }\n";
const FS_CUBE_INT: &str = "#version 300 es\nprecision mediump float;\nuniform highp isamplerCube s;\nout vec4 o;\n\
                           void main() { o = vec4(texture(s, vec3(0.0, 1.0, 0.0))) / 100.0; }\n";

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
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed: {fs:?}");
        p
    }
}

/// The record's native-cube bit of program `p`'s fragment shader.
fn native_cube_program(p: GLuint) -> bool {
    let c = context::current().expect("a current context");
    c.objs_ref().programs[context::obj_index(p)].rfs.native_cube & 1 != 0
}

/// The texture object of GL name `name`.
fn texture(name: GLuint) -> &'static GlTexture {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, name).expect("a texture name");
    c.texture_object(slot).expect("a texture object")
}

/// Side of the cube: one level (dEQP's texcube cases draw 64x64 faces).
const SIDE: u32 = 64;

/// A one-level SIDE x SIDE cube of `f` on unit 0; each face's data is
/// `data(face)`, or NULL (the fbo case's glTexImage2D(..., NULL)).
fn cube(f: &Fmt, data: Option<&dyn Fn(u32) -> Vec<u8>>) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls; each face's data outlives its glTexImage2D.
    unsafe {
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_CUBE_MAP, t);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        for face in 0..6 {
            let bytes = data.map(|d| d(face));
            let p = bytes.as_ref().map_or(core::ptr::null(), |b| b.as_ptr() as *const c_void);
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                0,
                f.internal as GLint,
                SIDE as GLsizei,
                SIDE as GLsizei,
                0,
                f.format,
                f.ty,
                p,
            );
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{}: the cube", f.name);
    }
    t
}

/// A full-viewport quad of `prog`, from a client array.
fn quad(prog: GLuint, w: u32, h: u32) {
    static POS: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glUseProgram(prog);
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE as GLboolean, 0, POS.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

/// Render each face of `tex` through one framebuffer, attaching the faces
/// in turn as dEQP does: a clear, then a flat-colour quad. The stand-in
/// paints the face's pattern when the frame is submitted.
fn render_faces(f: &Fmt, tex: GLuint) {
    let flat = program(if f.integer { FS_FLAT_INT } else { FS_FLAT });
    let mut fbo = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        let loc = glGetUniformLocation(flat, c"u_color".as_ptr());
        for face in 0..6u32 {
            frames().paint = Some(face);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, tex, 0);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{}: face {face}", f.name);
            glViewport(0, 0, SIDE as GLsizei, SIDE as GLsizei);
            if f.integer {
                let v = [face as GLint, 1, 2, 3];
                glClearBufferiv(GL_COLOR, 0, v.as_ptr());
                glUseProgram(flat);
                glUniform4i(loc, face as GLint + 10, 20, 30, 40);
            } else {
                glClearColor(0.1 * face as f32, 0.2, 0.3, 1.0);
                glClear(GL_COLOR_BUFFER_BIT);
                glUseProgram(flat);
                glUniform4f(loc, 0.5, 0.1 * face as f32, 0.25, 1.0);
            }
            assert_eq!(glGetError(), GL_NO_ERROR, "{}: face {face} clear", f.name);
            quad(flat, SIDE, SIDE);
        }
        frames().paint = None;
        /* the default surface, no glFlush in between: dEQP's order */
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
}

/// Sample `tex` from framebuffer 0 with the format's samplerCube program;
/// returns binding 0 of the draw and whether its program samples natively.
fn sample(f: &Fmt, tex: GLuint) -> (Seen, bool) {
    let prog = program(if f.integer { FS_CUBE_INT } else { FS_CUBE });
    // SAFETY: plain GL calls.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_CUBE_MAP, tex);
        glUseProgram(prog);
        glUniform1i(glGetUniformLocation(prog, c"s".as_ptr()), 0);
    }
    let n = frames().seen.len();
    quad(prog, 16, 16);
    let f2 = frames();
    assert_eq!(f2.seen.len(), n + 1, "{}: the sampling draw drew", f.name);
    (*f2.seen.last().unwrap(), native_cube_program(prog))
}

/// Texel (x, y) of `face` of the one-level native copy `b` points at.
fn copy_texel(b: &Seen, face: u32, x: u32, y: u32) -> &'static [u8] {
    let bpp = gles_texfmt_bytes(b.format);
    let at = face * native_cube::face_bytes(SIDE, bpp, true) + twiddle(x, y, SIDE) * bpp;
    // SAFETY: the copy is `b.bytes` of host memory the OSAL above allocated.
    let mem = unsafe { core::slice::from_raw_parts(b.base_gpu as *const u8, b.bytes as usize) };
    &mem[at as usize..(at + bpp) as usize]
}

/// Texel (x, y) of `face` of level 0 in `t`'s stacked storage (level-major,
/// the six faces of a level stacked: `gl::native_cube::copy`'s source).
fn stacked_texel(t: &GlTexture, face: u32, x: u32, y: u32) -> &'static [u8] {
    let bpp = gles_texfmt_bytes(t.texfmt);
    let at = t.level_off[0] + ((face * SIDE + y) * t.level_pitch(SIDE) + x) * bpp;
    // SAFETY: the texture's own storage, which holds level 0's six faces.
    let mem = unsafe { core::slice::from_raw_parts(t.mem.cpu as *const u8, t.mem.size) };
    &mem[at as usize..(at + bpp) as usize]
}

/// Texel index of (x, y) in a `p`-square twiddled level: y is the low bit of
/// each pair, x the next (the walk of the crate-private
/// `texture::twiddle_index`, as tests/pvr_int_cube.rs).
fn twiddle(x: u32, y: u32, p: u32) -> u32 {
    let mut out = 0;
    for b in 0..p.max(1).trailing_zeros() {
        out |= ((y >> b) & 1) << (2 * b);
        out |= ((x >> b) & 1) << (2 * b + 1);
    }
    out
}

/// The design's (a), (b) and (c) for one format; returns the bind for (d).
fn faces_rendered_through_an_fbo(f: &Fmt) -> Seen {
    let tex = cube(f, None);
    let bpp = gles_texfmt_bytes(texture(tex).texfmt);
    render_faces(f, tex);
    {
        let fr = frames();
        let faces: Vec<_> = fr.targets.iter().filter_map(|t| t.5).collect();
        assert!((0..6).all(|k| faces.contains(&k)), "{}: the six face renders are in the open frame", f.name);
        assert!(
            fr.targets.iter().filter(|t| t.5.is_some()).all(|t| t.4 == bpp),
            "{}: each face target has the cube's bytes per texel",
            f.name
        );
    }
    let n0 = native_cube::copies();
    let (b, native) = sample(f, tex);
    /* (a) */
    assert!(native, "{}: the online compiler builds the samplerCube program for the TPU's own cube", f.name);
    assert_eq!(
        b.type_, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE,
        "{}: (a) a native-cube program is handed the twiddled copy, never the stacked image ({GLES_TEXTYPE_CUBE})",
        f.name
    );
    /* (b) */
    assert_eq!(native_cube::copies() - n0, 1, "{}: (b) one copy after the six face renders", f.name);
    /* (c) */
    let t = texture(tex);
    for face in 0..6 {
        for y in 0..SIDE {
            for x in 0..SIDE {
                let want: Vec<u8> = (0..bpp).map(|b| painted(face, x, y, b)).collect();
                assert_eq!(stacked_texel(t, face, x, y), want, "{}: face {face} ({x}, {y}) stacked", f.name);
                assert_eq!(copy_texel(&b, face, x, y), want, "{}: (c) face {face} ({x}, {y}) of the copy", f.name);
            }
        }
    }
    b
}

#[test]
fn each_face_rendered_through_an_fbo_is_sampled_from_its_own_render() {
    let (_g, _ctx) = start();
    for f in &FORMATS {
        let rendered = faces_rendered_through_an_fbo(f);
        /* (d): the same cube uploaded on the CPU, sampled the same way */
        let bpp = gles_texfmt_bytes(rendered.format);
        let up = |face: u32| -> Vec<u8> { (0..SIDE * SIDE * bpp).map(|i| (i % 251 + face * 37) as u8).collect() };
        let tex = cube(f, Some(&up));
        let (uploaded, _) = sample(f, tex);
        assert_eq!(uploaded.type_, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, "{}: the uploaded cube", f.name);
        assert_eq!(uploaded.format, rendered.format, "{}: (d) one texel format", f.name);
        assert_eq!(uploaded.bytes, rendered.bytes, "{}: (d) one copy size", f.name);
        assert_eq!(uploaded.desc, rendered.desc, "{}: (d) the texture-state words of the rendered cube", f.name);
        /* the words say a cube of six faces (TEXSTATE_IMAGE_WORD0.textype,
         * bits 0..2, CUBE = 3; IMAGE_WORD1.depth [4:14] = 5) */
        assert_eq!(rendered.desc[0] & 7, 3, "{}: (d) textype CUBE", f.name);
        assert_eq!((rendered.desc[2] >> 4) & 0x7ff, 5, "{}: (d) six faces", f.name);
    }
}

#[test]
fn every_face_differs_from_its_neighbours() {
    /* the pattern the stand-in paints tells the faces apart at every
     * texel, so (c) cannot pass on a copy that swapped two faces */
    for x in 0..SIDE {
        for y in 0..SIDE {
            for a in 0..6 {
                for b in (a + 1)..6 {
                    assert_ne!(painted(a, x, y, 0), painted(b, x, y, 0), "faces {a} and {b} at ({x}, {y})");
                }
            }
        }
    }
}
