// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D: what a draw and a clear write into a colour attachment whose format
//! has fewer channels than the surface that holds it: `GL_R8` and `GL_RG8`
//! (kept as RGBA8888 texels) and `GL_RG16F` (kept as RGBA16F), as textures
//! (narrowed to the format's channels) and as renderbuffers (as before).
//! HOST-ONLY: the back end is a stand-in that records
//! the `GlesDraw` the GL core hands it and what `v3d::state` makes of it
//! (`job_state`'s `colormask`, the word COLOR_WRITE_MASKS is built from, and
//! `clear_words`, the TLB clear colour); no GPU runs and no picture is read.
//!
//! The rows are dEQP-GLES3.functional.fbo.render.* on the Pi 4
//! (docs/notes/v3d-fbo-render.md section 7.1, cause F2):
//! `shared_colorbuffer.tex2d_{r8,rg8,rg16f}*` and
//! `shared_colorbuffer_clear.tex2d_{r8,rg8,rg16f}` draw `vec4` colours and
//! clear with glClearColor values that have green and blue, into a texture
//! that has neither, and then sample the texture on the window. The store has
//! all four channels and the sampler reads them, so a green or blue the draw
//! or the clear wrote comes back where ES 3.0 (3.8.13, table 3.11) reads 0.
//! The V3D build of the GL core therefore limits the write mask of such a
//! texture to the format's channels and clears the others to 0
//! (`framebuffer::fb_target_channel_mask_n`, `NARROW_COLOR_RT`), as it does
//! for the R and RG integer textures (tests/es3_narrow_int_rt_v3d.rs). A
//! renderbuffer of the same formats is never sampled and glReadPixels fills
//! the channels it lacks (tests/es3_r8_readback.rs), so it keeps the mask and
//! the clear it had; tests/es3_mrt4_formats_v3d.rs pins its clear words.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_fbo_render_pi4_v3d
//! ```
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::v3d::state;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// What the back end was handed by one call, and what the V3D made of it.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    do_clear: bool,
    /// The clear is a quad (a scissor box or a partial glColorMask).
    quad: bool,
    clear_rgba: [f32; 4],
    /// `state::clear_words` of the clear: the TLB clear colour's words.
    clear_words: [u32; 4],
    target: u64,
    format: u8,
    /// `state::refusal` / `state::unsupported`.
    refused: Option<&'static str>,
    /// `state::job_state`'s `colormask`, when the V3D takes the draw.
    colormask: Option<u32>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let refused = state::refusal(d).or_else(|| state::unsupported(d));
    let colormask = if d.index_count != 0 { state::job_state(d).ok().map(|st| st.colormask) } else { None };
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        do_clear: d.do_clear,
        quad: state::colour_needs_quad(d),
        clear_rgba: d.clear_rgba,
        clear_words: state::clear_words(d.target_format, d.clear_rgba),
        target: d.target_gpu,
        format: d.target_format,
        refused,
        colormask,
    });
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-fbo-render-pi4".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(128, 128).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_BLEND);
        glDisable(GL_SCISSOR_TEST);
        glColorMask(1, 1, 1, 1);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/// Everything the back end was handed since the last call, oldest first.
fn seen() -> Vec<Seen> {
    core::mem::take(&mut *SEEN.lock().unwrap())
}

/* ---- the formats ---------------------------------------------------------- */

/// A colour format of the fbo.render rows: its dEQP name, the sized internal
/// format with the transfer pair glTexImage2D takes for it, the surface the
/// V3D draws it as, and the channels a draw writes into that surface (bit 0
/// R .. 3 A; alpha is out for every format here that has none, `state.rs`'s
/// own rule).
struct Fmt {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    ty: GLenum,
    surf: u8,
    written: u32,
    /// Green and blue of the format: a clear keeps the application's value
    /// in a channel the format has and writes 0 in one it lacks.
    green: bool,
    blue: bool,
}

const fn fmt(
    name: &'static str,
    (internal, format, ty): (GLenum, GLenum, GLenum),
    surf: u8,
    written: u32,
    (green, blue): (bool, bool),
) -> Fmt {
    Fmt { name, internal, format, ty, surf, written, green, blue }
}

/// The three formats of cause F2: fewer channels than the surface.
const NARROW: [Fmt; 3] = [
    fmt("r8", (GL_R8, GL_RED, GL_UNSIGNED_BYTE), GLES_SURF_RGBA8888, 0b0001, (false, false)),
    fmt("rg8", (GL_RG8, GL_RG, GL_UNSIGNED_BYTE), GLES_SURF_RGBA8888, 0b0011, (true, false)),
    fmt("rg16f", (GL_RG16F, GL_RG, GL_HALF_FLOAT), GLES_SURF_RGBA16F, 0b0011, (true, false)),
];

/// The controls, which keep the mask and the clear they had: RGB formats in
/// the same two surfaces (only alpha is absent, and `state.rs` takes it out),
/// the four-channel formats, and R16F, a surface of its own that stores red
/// alone.
const CONTROLS: [Fmt; 5] = [
    fmt("rgb8", (GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE), GLES_SURF_RGBA8888, 0b0111, (true, true)),
    fmt("rgba8", (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE), GLES_SURF_RGBA8888, 0b1111, (true, true)),
    fmt("rgb16f", (GL_RGB16F, GL_RGB, GL_HALF_FLOAT), GLES_SURF_RGBA16F, 0b0111, (true, true)),
    fmt("rgba16f", (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT), GLES_SURF_RGBA16F, 0b1111, (true, true)),
    fmt("r16f", (GL_R16F, GL_RED, GL_HALF_FLOAT), GLES_SURF_R16F, 0b0111, (true, true)),
];

/* ---- framebuffers as fbo.render builds them ------------------------------ */

/// A 128x128 colour buffer of one format, a texture (`tex2d_*`) or a
/// renderbuffer (`rbo_*`), and the framebuffers that share it.
struct Shared {
    fbs: Vec<GLuint>,
    tex: GLuint,
    rbo: GLuint,
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(self.fbs.len() as GLsizei, self.fbs.as_ptr());
            glDeleteTextures(1, &self.tex);
            glDeleteRenderbuffers(1, &self.rbo);
            glFinish();
        }
    }
}

/// `n` framebuffers with one colour buffer of `f` on attachment 0 of each
/// (`SharedColorbufferClearsTest::render`: glTexImage2D with no data, or
/// glRenderbufferStorage); the first is left bound and is complete.
fn shared(f: &Fmt, texture: bool, n: usize) -> Shared {
    let mut s = Shared { fbs: vec![0; n], tex: 0, rbo: 0 };
    // SAFETY: room for the names asked for; no pixel data is passed.
    unsafe {
        if texture {
            glGenTextures(1, &mut s.tex);
            glBindTexture(GL_TEXTURE_2D, s.tex);
            glTexImage2D(GL_TEXTURE_2D, 0, f.internal as GLint, 128, 128, 0, f.format, f.ty, core::ptr::null());
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        } else {
            glGenRenderbuffers(1, &mut s.rbo);
            glBindRenderbuffer(GL_RENDERBUFFER, s.rbo);
            glRenderbufferStorage(GL_RENDERBUFFER, f.internal, 128, 128);
        }
        glGenFramebuffers(n as GLsizei, s.fbs.as_mut_ptr());
        for &fb in s.fbs.iter().rev() {
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            if texture {
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, s.tex, 0);
            } else {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, s.rbo);
            }
        }
        assert_eq!(err(), GL_NO_ERROR, "{}: storage and attach", f.name);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{}", f.name);
        glViewport(0, 0, 128, 128);
    }
    s
}

fn kind(texture: bool) -> &'static str {
    if texture {
        "tex2d"
    } else {
        "rbo"
    }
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

/// The current program writes one `vec4` with every channel set, as the
/// flat and texture shaders of `SharedColorbufferTest` do (plain colours,
/// not scaled into the format's channels).
fn flat_program() {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o0;\n\
         void main() { o0 = vec4(0.25, 1.0, 0.5, 1.0); }\n",
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
    }
}

/// Draw one triangle over the target; the draw the back end was handed.
fn draw(what: &str) -> Seen {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    seen();
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the draw");
    let s = seen().into_iter().rev().find(|s| s.draws).unwrap_or_else(|| panic!("{what}: the back end got no draw"));
    assert_eq!(s.refused, None, "{what}: the V3D takes the draw");
    s
}

/// glClear of the colour buffer with `rgba`, sent to the back end; the clears
/// it was handed (one, for one colour target).
fn clear(what: &str, rgba: [f32; 4]) -> Seen {
    seen();
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the clear");
    let got: Vec<Seen> = seen().into_iter().filter(|s| s.do_clear).collect();
    assert_eq!(got.len(), 1, "{what}: one colour clear reaches the back end: {got:?}");
    got.into_iter().next().unwrap()
}

/// The clear colour's words as Mesa packs them for the surface
/// (`v3d::state::clear_words`): `rgba` with 0 in the green and blue the
/// format lacks, and alpha as the GL core rounds it for the format.
fn want_clear(f: &Fmt, rgba: [f32; 4], alpha: f32) -> ([f32; 4], [u32; 4]) {
    let c = [rgba[0], if f.green { rgba[1] } else { 0.0 }, if f.blue { rgba[2] } else { 0.0 }, alpha];
    (c, state::clear_words(f.surf, c))
}

/* ---- F2: a draw writes only the format's channels ------------------------- */

/// `shared_colorbuffer.tex2d_{r8,rg8,rg16f}*`: the draw into the texture is
/// the store's surface with COLOR_WRITE_MASKS limited to the channels the
/// format has. Before the fix the mask was 0b0111 (alpha alone taken out),
/// so the green and blue of the shader's colour went into the store and the
/// window draw sampled them back.
#[test]
fn a_narrow_texture_target_writes_only_its_channels() {
    let _g = context();
    flat_program();
    for f in &NARROW {
        let _fb = shared(f, true, 1);
        let s = draw(f.name);
        assert_eq!(s.format, f.surf, "tex2d_{}: drawn as the surface of its store", f.name);
        assert_eq!(s.colormask, Some(f.written), "tex2d_{}: COLOR_WRITE_MASKS", f.name);
    }
}

/// The renderbuffers of the same formats (`shared_colorbuffer.rbo_*`,
/// `color.blend.{r8,rg8,rg16f}_src_over`) are the same store and keep the
/// mask they had (alpha alone out): nothing samples a renderbuffer, and
/// glReadPixels fills the absent channels on its own (`framebuffer.rs`,
/// `absent_bits`).
#[test]
fn a_narrow_renderbuffer_target_keeps_its_write_mask() {
    let _g = context();
    flat_program();
    for f in &NARROW {
        let _fb = shared(f, false, 1);
        let s = draw(f.name);
        assert_eq!(s.format, f.surf, "rbo_{}: drawn as the surface of its store", f.name);
        assert_eq!(s.colormask, Some(0b0111), "rbo_{}: COLOR_WRITE_MASKS", f.name);
    }
}

/// A partial glColorMask is still the application's: the format's channels
/// limit it, they do not replace it.
#[test]
fn glcolormask_still_takes_channels_out_of_a_narrow_texture_target() {
    let _g = context();
    flat_program();
    for f in &NARROW {
        let _fb = shared(f, true, 1);
        // SAFETY: plain GL call.
        unsafe { glColorMask(0, 1, 1, 1) };
        let s = draw(f.name);
        // SAFETY: plain GL call.
        unsafe { glColorMask(1, 1, 1, 1) };
        assert_eq!(s.colormask, Some(f.written & 0b1110), "tex2d_{}: red masked off", f.name);
    }
}

/// The controls keep their mask: an RGB or RGBA format writes every channel
/// it has, and R16F is a surface of its own.
#[test]
fn the_other_formats_keep_their_write_mask() {
    let _g = context();
    flat_program();
    for f in &CONTROLS {
        for texture in [true, false] {
            let _fb = shared(f, texture, 1);
            let s = draw(f.name);
            assert_eq!(s.format, f.surf, "{}_{}", kind(texture), f.name);
            assert_eq!(s.colormask, Some(f.written), "{}_{}: COLOR_WRITE_MASKS", kind(texture), f.name);
        }
    }
}

/* ---- F2: a clear leaves 0 in the channels the format lacks ---------------- */

/// `shared_colorbuffer_clear.tex2d_{r8,rg8,rg16f}`: the first clear is
/// glClearColor(0, 0, 1, 1) over the whole texture. It stays a TLB clear (no
/// quad), and its colour words hold 0 for the blue (and for R8 the green) the
/// format lacks. Before the fix the words carried the application's blue.
#[test]
fn a_clear_of_a_narrow_texture_writes_zero_in_the_absent_channels() {
    let _g = context();
    for f in &NARROW {
        let what = format!("tex2d_{}", f.name);
        let _fb = shared(f, true, 1);
        let s = clear(&what, [0.6, 0.3, 1.0, 1.0]);
        let (rgba, words) = want_clear(f, [0.6, 0.3, 1.0, 1.0], s.clear_rgba[3]);
        assert_eq!(s.format, f.surf, "{what}");
        assert!(!s.quad, "{what}: the whole-buffer clear stays the TLB's");
        assert_eq!(s.clear_rgba, rgba, "{what}: the clear colour");
        assert_eq!(s.clear_words, words, "{what}: the TLB clear words");
    }
}

/// The renderbuffers of the three formats are cleared with the
/// application's colour, as before.
#[test]
fn a_clear_of_a_narrow_renderbuffer_keeps_the_colour() {
    let _g = context();
    for f in &NARROW {
        let what = format!("rbo_{}", f.name);
        let _fb = shared(f, false, 1);
        let s = clear(&what, [0.6, 0.3, 1.0, 1.0]);
        assert!(!s.quad, "{what}: the whole-buffer clear stays the TLB's");
        assert_eq!(s.clear_rgba[..3], [0.6, 0.3, 1.0], "{what}: the clear colour");
    }
}

/// The controls are cleared with the application's colour, as before.
#[test]
fn a_clear_of_the_other_formats_keeps_the_colour() {
    let _g = context();
    for f in &CONTROLS {
        for texture in [true, false] {
            let what = format!("{}_{}", kind(texture), f.name);
            let _fb = shared(f, texture, 1);
            let s = clear(&what, [0.6, 0.3, 1.0, 1.0]);
            assert!(!s.quad, "{what}: the whole-buffer clear stays the TLB's");
            assert_eq!(s.clear_rgba[..3], [0.6, 0.3, 1.0], "{what}: the clear colour");
        }
    }
}

/// `SharedColorbufferClearsTest::render` for the three formats as textures:
/// one whole clear and four scissored clears through three framebuffers that
/// share the texture. Every clear the back end is handed, the TLB's and the
/// scissored quads alike, has 0 in the channels the format lacks, and all of
/// them land on the one texture.
#[test]
fn shared_colorbuffer_clear_writes_no_absent_channel_through_any_framebuffer() {
    let _g = context();
    /* (framebuffer index, clear colour, scissor box; None: the whole buffer) */
    type Step = (usize, [f32; 4], Option<[GLint; 4]>);
    const STEPS: [Step; 5] = [
        (0, [0.0, 0.0, 1.0, 1.0], None),
        (1, [0.6, 0.0, 0.0, 1.0], Some([10, 10, 64, 64])),
        (1, [0.0, 0.6, 0.0, 1.0], Some([60, 60, 40, 20])),
        (2, [0.0, 0.0, 0.6, 1.0], Some([20, 20, 100, 10])),
        (0, [0.6, 0.0, 0.6, 1.0], Some([20, 20, 5, 100])),
    ];
    for f in &NARROW {
        let fb = shared(f, true, 3);
        seen();
        for (i, rgba, scissor) in STEPS {
            // SAFETY: plain GL calls on names this test made.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, fb.fbs[i]);
                if let Some([x, y, w, h]) = scissor {
                    glEnable(GL_SCISSOR_TEST);
                    glScissor(x, y, w, h);
                }
                glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
                glClear(GL_COLOR_BUFFER_BIT);
            }
        }
        // SAFETY: plain GL calls.
        unsafe {
            glDisable(GL_SCISSOR_TEST);
            glFinish();
        }
        assert_eq!(err(), GL_NO_ERROR, "tex2d_{}", f.name);
        let clears: Vec<Seen> = seen().into_iter().filter(|s| s.do_clear).collect();
        assert_eq!(clears.len(), STEPS.len(), "tex2d_{}: one clear a glClear: {clears:?}", f.name);
        for (k, (s, (_, rgba, scissor))) in clears.iter().zip(STEPS).enumerate() {
            let what = format!("tex2d_{} clear {k}", f.name);
            let (want, words) = want_clear(f, rgba, s.clear_rgba[3]);
            assert_eq!(s.target, clears[0].target, "{what}: the shared texture");
            assert_eq!(s.format, f.surf, "{what}");
            assert_eq!(s.quad, scissor.is_some(), "{what}: a scissored clear is a quad");
            assert_eq!(s.clear_rgba, want, "{what}: the clear colour");
            assert_eq!(s.clear_words, words, "{what}: the clear words");
        }
    }
}
