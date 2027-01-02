// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! D-NPOTMIP (plan #367, issues #32 and #20): the descriptor the Mali back end
//! builds for a non-power-of-two mipmapped texture (docs/notes/mali-npot-mip.md).
//!
//! The GL core is driven through the API into the stand-in back end of
//! `tests/mali_npot_mip_gl.rs`, which keeps the draw's texture binding;
//! `yakogl::mali::backend::host_texture_of` then describes it as `mali_draw`
//! does on the board (on the host `mali_draw` returns `-ENODEV` before it
//! builds any texture).
//!
//! What it pins:
//!
//! - glmark2's refract texture, 1600x1200 RGBA with glGenerateMipmap: 11
//!   levels (floor rule, 1600 .. 1), trilinear, every level in place at
//!   level 0's pitch on a 64-byte boundary, each level `max(w >> l, 1)` wide;
//! - a power-of-two chain describes the same way (the control);
//! - the NPOT chain of a 2D array and of a cube map is laid out the same way,
//!   each level's layers stacked;
//! - GL_TEXTURE_BASE_LEVEL at a level that GL has and the storage does not
//!   hold (an imported image after glGenerateMipmap, or with a level given to
//!   it) describes nothing outside the allocation.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_npot_mip
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::arena::Pool;
use yakogl::mali::backend::{host_texture_of, mali_draw, yakogl_backend_mali};
use yakogl::mali::frame::{FrameError, SampledTexture};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::mali_codegen::set_arch7_gpu;
use yakogl::util::ENODEV;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

/// What stands behind every allocation, and nowhere in a test's texels.
const GUARD: u8 = 0xa5;
const GUARD_BYTES: usize = 1 << 18;

/// Every allocation: its address and its size without the guard.
static ALLOCS: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());

/// `size` bytes of zeros, [`GUARD_BYTES`] of [`GUARD`] behind them, on 64
/// bytes as a platform's GPU memory is (on its pages).
fn guarded(size: usize) -> OsalGpuMem {
    let v = Box::leak(vec![GUARD; 63 + size + GUARD_BYTES].into_boxed_slice());
    let skip = (v.as_ptr() as usize).wrapping_neg() % 64;
    let v = &mut v[skip..];
    v[..size].fill(0);
    let p = v.as_mut_ptr();
    ALLOCS.lock().unwrap().push((p as u64, size));
    OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void }
}

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    *out = guarded(size);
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

/// What the back end was handed for the draw's texture, and what the Mali
/// made of the draw.
#[derive(Clone, Copy)]
struct Seen {
    bind: GlesTextureBind,
    mali: i32,
}

// SAFETY: the binding's pointer is only read on the test's own thread, under LOCK.
unsafe impl Send for Seen {}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 || d.num_textures == 0 {
        return 0;
    }
    let t = &d.textures[0];
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen { bind: *t, mali });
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

/// The Mali's table with the stand-in's own entries (a draw that records, a
/// heap base, no hardware to start or wait for).
fn stand_in() -> &'static YakoglBackend {
    let m = &yakogl_backend_mali;
    Box::leak(Box::new(YakoglBackend {
        name: m.name,
        native_attrib_formats: m.native_attrib_formats,
        rt_rgba8888_is_bgra: m.rt_rgba8888_is_bgra,
        mip_level_align: m.mip_level_align,
        compressed_blocks_in_rows: m.compressed_blocks_in_rows,
        native_layered_textures: m.native_layered_textures,
        front_facing_shader_variant: m.front_facing_shader_variant,
        etc1_decoded_at_upload: m.etc1_decoded_at_upload,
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
        max_instance_divisor: m.max_instance_divisor,
        wait_kick: None,
        samples_texel_copies: m.samples_texel_copies,
        attachment_gone: None,
        depth_resolve: None,
        query_begin: None,
        query_end: None,
        query_result: None,
        generate_mipmap: m.generate_mipmap,
        return_mipmap_chain: m.return_mipmap_chain,
        linear_row_align: m.linear_row_align,
        uniforms_host_only: m.uniforms_host_only,
        ds_write: None,
        stencil_resolve: None,
        max_samples: m.max_samples,
        max_index_size: 0,
    }))
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = stand_in();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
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
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n as usize]));
        s
    }
}

const VERT: &str = "attribute vec4 a_position;
varying mediump vec2 v_uv;
void main()
{
    gl_Position = a_position;
    v_uv = a_position.xy * 0.5 + 0.5;
}
";
const FRAG: &str = "precision mediump float;
uniform sampler2D u_tex;
varying mediump vec2 v_uv;
void main()
{
    gl_FragColor = texture2D(u_tex, v_uv);
}
";

fn program() {
    let (v, f) = (shader(GL_VERTEX_SHADER, VERT), shader(GL_FRAGMENT_SHADER, FRAG));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"u_tex".as_ptr()), 0);
    }
}

/// Covers the whole target.
static FULL: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

/// [`drawn`], with a program of the arch the Mali takes on the host.
fn draw() -> Seen {
    let s = drawn();
    assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");
    s
}

/// Draw one triangle with the bound texture on unit 0; what the back end was
/// given.
fn drawn() -> Seen {
    SEEN.lock().unwrap().clear();
    // SAFETY: `FULL` is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, FULL.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    *s.last().expect("the draw reached the back end")
}

/// A RGBA texture of `w` x `h`, trilinear, with glGenerateMipmap, on unit 0.
fn mipmapped(w: i32, h: i32) -> GLuint {
    let mut tex = 0;
    let texels = vec![0x80u8; (w * h * 4) as usize];
    // SAFETY: room for one name; the texels cover the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        assert_eq!(err(), GL_NO_ERROR, "the image");
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    assert_eq!(err(), GL_NO_ERROR, "glGenerateMipmap");
    tex
}

fn describe(s: &Seen) -> Result<SampledTexture, FrameError> {
    let mut mem = vec![0u8; 1 << 20];
    let mut pool = Pool::new("data", 0x4000_0000, &mut mem).unwrap();
    host_texture_of(&s.bind, &mut pool)
}

/// Every level in place: level 0 at `base_gpu`, the next on the next 64-byte
/// boundary after the rows of the one before, all on level 0's pitch, each
/// `max(w >> l, 1)` wide and `max(h >> l, 1)` high.
fn check_chain(s: &Seen, w: u32, h: u32, levels: u32) {
    let t = describe(s).expect("the Mali describes the texture");
    assert_eq!((t.width, t.height, t.levels), (w, h, levels));
    assert_eq!(t.mipmap, yakogl::mali::genxml::v10::MipmapMode::TRILINEAR);
    let pitch = s.bind.stride_texels * 4;
    assert_eq!(pitch % 64, 0);
    let base = s.bind.base_gpu;
    let mut at = 0u64;
    for (l, level) in t.level.iter().enumerate().take(levels as usize) {
        assert_eq!(level.gpu - base, at, "level {l}");
        assert_eq!(level.row_stride, pitch, "level {l} keeps level 0's pitch");
        let rows = (h >> l).max(1) as u64;
        at = (at + rows * u64::from(pitch)).next_multiple_of(64);
    }
}

/// refract's colour texture at glmark2's 800x600 canvas.
#[test]
fn refracts_npot_texture_keeps_all_11_levels() {
    let _g = context();
    program();
    let tex = mipmapped(1600, 1200);
    let s = draw();
    assert_eq!((s.bind.mip_levels, s.bind.mip_filter, s.bind.incomplete), (11, 2, 0));
    check_chain(&s, 1600, 1200, 11);
    // SAFETY: a name this test made.
    unsafe { glDeleteTextures(1, &tex) };
}

/// A small NPOT chain whose levels fall to 1 on one side first.
#[test]
fn a_tall_npot_chain_runs_to_1x1() {
    let _g = context();
    program();
    let tex = mipmapped(24, 40);
    let s = draw();
    assert_eq!(s.bind.mip_levels, 6, "40, 20, 10, 5, 2, 1");
    check_chain(&s, 24, 40, 6);
    // SAFETY: a name this test made.
    unsafe { glDeleteTextures(1, &tex) };
}

/// The control: the same shape a power of two.
#[test]
fn a_pot_chain_describes_the_same_way() {
    let _g = context();
    program();
    let tex = mipmapped(1024, 512);
    let s = draw();
    assert_eq!(s.bind.mip_levels, 11);
    check_chain(&s, 1024, 512, 11);
    // SAFETY: a name this test made.
    unsafe { glDeleteTextures(1, &tex) };
}

/// The GL core lays the chain of a stack of faces or layers out by the same
/// rule, which the back end's `level_at` follows (src/mali/npot_mip_tests.rs):
/// a level's layers stacked on level 0's pitch, the next level on the next 64
/// bytes.
#[test]
fn an_npot_array_s_and_cube_s_chain_is_laid_out() {
    let _g = context();
    for (target, h, layers) in [(GL_TEXTURE_2D_ARRAY, 44, 5u32), (GL_TEXTURE_CUBE_MAP, 57, 6)] {
        let mut tex = 0;
        // SAFETY: room for one name; the storage is the GL core's.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(target, tex);
            if layers == 6 {
                glTexStorage2D(target, 6, GL_RGBA8, 57, h);
            } else {
                glTexStorage3D(target, 6, GL_RGBA8, 57, h, layers as GLsizei);
            }
        }
        assert_eq!(err(), GL_NO_ERROR, "the storage");
        let c = context::current().expect("a current context");
        let slot = names::slot_of(c, Kind::Texture, tex).expect("a texture name");
        let t = c.texture_object(slot).expect("a texture object");
        assert_eq!(t.levels, 6, "{layers} layers: 57, 28, 14, 7, 3, 1");
        let mut at = 0u32;
        for l in 0..6 {
            assert_eq!(t.level_off[l as usize], at, "{layers} layers, level {l}");
            assert_eq!(t.level_pitch_at(l), 64, "level 0's pitch");
            at = (at + layers * (h as u32 >> l).max(1) * 64 * 4).next_multiple_of(64);
        }
        // SAFETY: a name this test made.
        unsafe { glDeleteTextures(1, &tex) };
    }
}

/* ---- GL_TEXTURE_BASE_LEVEL and what the storage holds --------------------- */

/// The Mali-G31's GPU_ID.
const G31: u32 = 0x7093_0000;

/// The programs are the Mali-G31's while it lives (the arch-10 compile has no
/// look-up of an array or a 3D texture); how the back end describes a texture
/// is one function for both.
struct Arch7;

impl Arch7 {
    fn set() -> Arch7 {
        set_arch7_gpu(G31);
        Arch7
    }
}

impl Drop for Arch7 {
    fn drop(&mut self) {
        set_arch7_gpu(0);
    }
}

/// A program that looks `look_up` up in a sampler `u_tex` of type `kind`.
fn program_of(kind: &str, look_up: &str) {
    let vs = "#version 300 es\nin vec4 a_position;\nout vec3 v;\n\
              void main() { gl_Position = a_position; v = a_position.xyz; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nin vec3 v;\nuniform highp {kind} u_tex;\nout vec4 c;\n\
         void main() {{ c = texture(u_tex, {look_up}); }}\n"
    );
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, &fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{kind}: link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"u_tex".as_ptr()), 0);
    }
}

/// A new texture at `target` of unit 0, LINEAR without mipmaps, its base
/// level `base`.
fn unmipped(target: GLenum, base: i32) {
    let mut tex = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(target, tex);
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, base);
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// glGenerateMipmap from level 0, the one image the texture has, with the base
/// level `base` for the draw alone (a base level with no image is
/// GL_INVALID_OPERATION there, ES 3.0.6 3.8.10.5).
fn generate_from_level_0(target: GLenum, base: i32) {
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, 0);
        glGenerateMipmap(target);
        glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, base);
    }
}

/// A draw with the texture bound: every texel the Mali's descriptor names
/// lies in the texture's allocation, in place or in the copy made of it.
fn described_inside(what: &str) -> (GlesTextureBind, SampledTexture) {
    let bind = drawn().bind;
    let (at, size) = *ALLOCS
        .lock()
        .unwrap()
        .iter()
        .rfind(|(at, size)| (*at..=*at + *size as u64).contains(&bind.base_gpu))
        .unwrap_or_else(|| panic!("{what}: the texture's allocation"));
    const POOL: u64 = 0x4000_0000;
    let mut mem = vec![0u8; 1 << 20];
    let mut pool = Pool::new("data", POOL, &mut mem).unwrap();
    let t = host_texture_of(&bind, &mut pool).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    for l in 0..t.levels {
        let v = t.level[l as usize];
        let slices = if t.volume { (t.faces >> l).max(1) } else { t.faces };
        let bytes = u64::from(v.row_stride) * u64::from((t.height >> l).max(1)) * u64::from(slices);
        if (POOL..POOL + (1 << 20)).contains(&v.gpu) {
            let from = (v.gpu - POOL) as usize;
            assert!(!mem[from..from + bytes as usize].contains(&GUARD), "{what}: level {l} is a copy from outside");
        } else {
            let end = v.gpu + bytes;
            assert!(v.gpu >= at && end <= at + size as u64, "{what}: level {l} ends {} of {size} bytes", end - at);
        }
    }
    (bind, t)
}

/// The bound texture's storage imported, as glEGLImageTargetTexture2DOES
/// does; `mapped`: the CPU has a view of it.
fn import(w: u32, h: u32, mapped: bool) {
    let c = context::current().expect("a current context");
    let mut mem = guarded((w.next_multiple_of(2) * h * 4) as usize);
    if !mapped {
        mem.cpu = core::ptr::null_mut();
    }
    assert_eq!(texture_attach_external(c, &mem, w, h, GLES_SURF_RGBA8888), 0);
}

/// An imported image has one level. GL's chain exists after glGenerateMipmap
/// of an image the CPU has no view of, or a level of it after glTexImage2D,
/// and may be the base level: the storage has the image alone, which is what
/// the draw reads. With a view, glGenerateMipmap moves the texture to storage
/// with the whole chain, and the draw reads the base level GL names.
#[test]
fn a_base_level_the_storage_does_not_hold_reads_the_image() {
    let _g = context();
    let _arch7 = Arch7::set();
    program_of("sampler2D", "v.xy");
    /* 64: rows of 64-byte multiples, read in place; the others copied */
    for (w, h, mapped) in [(64, 64, false), (64, 64, true), (60, 37, true), (2, 2, true)] {
        for base in [1, 3, 5] {
            let what = format!("{w}x{h} imported, CPU view {mapped}, glGenerateMipmap, base level {base}");
            unmipped(GL_TEXTURE_2D, base);
            import(w, h, mapped);
            generate_from_level_0(GL_TEXTURE_2D, base);
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            let (bind, t) = described_inside(&what);
            if base < 32 - w.max(h).leading_zeros() as i32 {
                if mapped {
                    let (bw, bh) = ((w >> base).max(1), (h >> base).max(1));
                    assert_eq!((bind.incomplete, t.width, t.height), (0, bw, bh), "{what}");
                } else {
                    assert_eq!((bind.incomplete, t.width, t.height, t.levels), (0, w, h, 1), "{what}");
                }
            } else {
                assert_eq!((bind.incomplete, t.width, t.height), (1, 1, 1), "{what}: no such level");
            }
        }
    }
    let texels = [0x40u8; 30 * 18 * 4];
    unmipped(GL_TEXTURE_2D, 1);
    import(60, 37, true);
    let bytes = texels.as_ptr().cast();
    // SAFETY: the texels cover the level.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 1, GL_RGBA as GLint, 30, 18, 0, GL_RGBA, GL_UNSIGNED_BYTE, bytes) };
    assert_eq!(err(), GL_NO_ERROR);
    described_inside("60x37 imported, level 1 given, base level 1");
}

/// A 1x1 texture has one level, also after glGenerateMipmap: another base
/// level is no level of it.
#[test]
fn a_1x1_texture_s_base_level_above_0_is_no_level() {
    let _g = context();
    let _arch7 = Arch7::set();
    program_of("sampler2D", "v.xy");
    for (base, imported) in [(0, false), (1, false), (1, true), (9, true)] {
        let what = format!("1x1, imported {imported}, base level {base}");
        unmipped(GL_TEXTURE_2D, base);
        if imported {
            import(1, 1, true);
        } else {
            let t = [0x40u8; 4].as_ptr().cast();
            // SAFETY: one texel.
            unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, t) };
        }
        generate_from_level_0(GL_TEXTURE_2D, base);
        assert_eq!(err(), GL_NO_ERROR, "{what}");
        let (bind, t) = described_inside(&what);
        assert_eq!((bind.incomplete, t.width, t.height, t.levels), (u8::from(base > 0), 1, 1, 1), "{what}");
    }
}

/// The chains the storage holds: the base level is the one GL names, for a
/// 2D texture, an array, a cube map and a 3D texture, of immutable storage
/// (where a base level past the last is the last) and of glGenerateMipmap.
#[test]
fn a_base_level_the_storage_holds_is_the_one_described() {
    let _g = context();
    let _arch7 = Arch7::set();
    let size = |v: u32, base: i32| (v >> base).max(1);
    for (target, kind, look_up, depth) in [
        (GL_TEXTURE_2D, "sampler2D", "v.xy", 1u32),
        (GL_TEXTURE_2D_ARRAY, "sampler2DArray", "v", 5),
        (GL_TEXTURE_CUBE_MAP, "samplerCube", "v", 6),
        (GL_TEXTURE_3D, "sampler3D", "v", 5),
    ] {
        program_of(kind, look_up);
        let cube = target == GL_TEXTURE_CUBE_MAP;
        let (w, h) = (57u32, if cube { 57 } else { 44u32 });
        let (iw, ih, id) = (w as GLsizei, h as GLsizei, depth as GLsizei);
        for (immutable, base) in [(true, 0), (true, 2), (true, 5), (true, 9), (false, 2), (false, 5)] {
            let what = format!("{kind}, immutable {immutable}, base level {base}");
            unmipped(target, base);
            let texels = vec![0x40u8; (w * h * depth * 4) as usize];
            let p = texels.as_ptr();
            // SAFETY: the texels cover the images.
            unsafe {
                match (immutable, target) {
                    (true, GL_TEXTURE_2D | GL_TEXTURE_CUBE_MAP) => glTexStorage2D(target, 6, GL_RGBA8, iw, ih),
                    (true, _) => glTexStorage3D(target, 6, GL_RGBA8, iw, ih, id),
                    (false, GL_TEXTURE_2D | GL_TEXTURE_CUBE_MAP) => {
                        for face in 0..if cube { 6 } else { 1 } {
                            let t = if cube { GL_TEXTURE_CUBE_MAP_POSITIVE_X + face } else { target };
                            glTexImage2D(t, 0, GL_RGBA8 as GLint, iw, ih, 0, GL_RGBA, GL_UNSIGNED_BYTE, p.cast());
                        }
                    }
                    (false, _) => {
                        glTexImage3D(target, 0, GL_RGBA8 as GLint, iw, ih, id, 0, GL_RGBA, GL_UNSIGNED_BYTE, p.cast());
                    }
                }
                if !immutable {
                    generate_from_level_0(target, base);
                }
            }
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            let (bind, t) = described_inside(&what);
            let base = base.min(5);
            let faces = if target == GL_TEXTURE_3D { size(depth, base) } else { depth };
            assert_eq!(
                (bind.incomplete, t.width, t.height, t.faces),
                (0, size(w, base), size(h, base), faces),
                "{what}"
            );
        }
    }
}
