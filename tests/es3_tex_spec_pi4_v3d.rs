// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Pi 4's dEQP-GLES3 texture.specification (17) and texture.format (8)
//! Fails at 87881c78 (plan #428 item fix-tex-spec; consoles in
//! tools/cts/log/2026-11-pi4-gles3-87881c78-tex1/T05a and
//! tools/cts/log/2026-11-pi4-gles3-87881c78-tex2/T06, T10-T13, every one
//! "Image comparison failed"). HOST-ONLY: nothing here ran on a board.
//!
//! All 25 rows are GL_RGBA32F, and one cause covers them: the GL core held a
//! GL_RGBA32F texture as RGBA16F halves on the V3D (`sized_format` /
//! `rgba32f_own_class`, src/gl/texture.rs), while dEQP fills a 32-bit float
//! texture with values up to +-1e5 (tcuTextureUtil's float channel range; the
//! half maximum is 65504) and its reference keeps the floats whole. Every
//! upload path (image, sub-image, storage, unpack buffer, unpack parameters)
//! encodes into the class the specification chose, so they all stored
//! infinities and lost the low mantissa bits. The other 32-bit float names
//! (GL_RG32F, GL_RGB32F) already took the 128-bit class (es3_formats
//! `F32_ST`) and pass on the board, as do rgba32i / rgba32ui and rgba16f, so
//! the TMU side (type RGBA32F, 32-bit return, NEAREST) is the measured one.
//! The fix opts the V3D into the class for GL_RGBA32F too, as the GC7000UL
//! and the PowerVR (ecd9743e) do.
//!
//! The rows, by upload path (each test below names its own):
//!
//! * glTexImage2D/3D with data: format.sized.{2d,2d_array,3d,cube}.rgba32f_{pot,npot}
//!   (8), basic_teximage2d.rgba32f_{2d,cube}, basic_teximage3d.rgba32f_{2d_array,3d};
//! * glTexSubImage2D/3D over an image with data: basic_texsubimage2d.rgba32f_{2d,cube},
//!   basic_texsubimage3d.rgba32f_3d;
//! * glTexStorage2D/3D, then glTexSubImage: texstorage2d.format.rgba32f_{2d,cube},
//!   texstorage3d.format.rgba32f_3d;
//! * a pixel unpack buffer: teximage2d_pbo.rgba32f_cube,
//!   texsubimage2d_pbo.rgba32f_{2d,cube}, texsubimage3d_pbo.rgba32f_{2d_array,3d};
//! * unpack parameters: texsubimage{2d,3d}_unpack_params.rgba32f_complex.
//!
//! What each test checks, through the GL entry points over a recording
//! stand-in back end (the rig of tests/es3_rgba32f_paths_v3d.rs, with the V3D table's layout
//! answers): the class
//! the draw binds (GLES_TEXFMT_RGBA32F), every texel of the bound level 0
//! (layer or face 0) as the 32-bit words of the uploaded floats, and the
//! texture shader state the V3D back end makes of that bind
//! (`v3d::texture::state`, with the real driver/src/v3d/v3d_tex.c layout code
//! built by this test as tests/v3d_texture_state_at.rs builds it): TMU type
//! RGBA32F, swizzle XYZW, the 32-bit TMU output, NEAREST, and no refusal for
//! a look-up compiled for that output. What it does not show: the picture the
//! TMU makes (the board verdict is plan #428 step 3).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_tex_spec_pi4_v3d
//! ```
#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-v3d",
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use core::ffi::{c_char, c_int, c_void};
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::backend::*;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::v3d::ffi::{V3dTexLayout, V3dTexState, V3D_SWIZZLE_ALPHA, V3D_SWIZZLE_BLUE, V3D_SWIZZLE_GREEN};
use yakogl::v3d::ffi::{V3D_SWIZZLE_RED, V3D_TEXTURE_DATA_FORMAT_RGBA32F};
use yakogl::v3d::texture;

/* ---- the layout code: the real C, as tests/v3d_texture_state_at.rs loads it ---- */

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// `driver/src/v3d/v3d_tex.c` and the Mesa tiling it includes, as a shared
/// object of this test's own, reached through the handle only (RTLD_LOCAL).
fn lib() -> *mut c_void {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_tex_spec_pi4_v3d");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_tex-{}.so", std::process::id()));
        /* the compiler's own temporary files next to the object */
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .args(["-Idriver/src/v3d", "-Idriver/src/v3d/generated"])
            .args(["-Ithird_party/mesa-26.2.1/src/broadcom", "-Ithird_party/mesa-26.2.1/src"])
            .arg("-Ithird_party/mesa-26.2.1/include")
            .args(["driver/src/v3d/v3d_tex.c", "driver/src/v3d/v3d_tiling_mesa.c", "-lm", "-o"])
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "driver/src/v3d/v3d_tex.c builds");
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a path of a library this test just built; RTLD_NOW.
        let h = unsafe { dlopen(path.as_ptr(), 2) };
        assert!(!h.is_null(), "the layout code loads");
        let _ = std::fs::remove_file(&so);
        h as usize
    }) as *mut c_void
}

fn sym(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    // SAFETY: a handle `lib` made and a NUL-terminated name.
    let p = unsafe { dlsym(lib(), c.as_ptr()) };
    assert!(!p.is_null(), "{name} in v3d_tex.c");
    p
}

/// The trampolines: the library's `extern "C"` texture functions
/// (src/v3d/ffi.rs), each handed to the real C.
macro_rules! trampoline {
    ($name:ident ( $($arg:ident : $ty:ty),* ) $(-> $ret:ty)?) => {
        #[no_mangle]
        unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the C function's own signature, as src/v3d/ffi.rs declares it.
            let f: unsafe extern "C" fn($($ty),*) $(-> $ret)? =
                unsafe { std::mem::transmute(sym(stringify!($name))) };
            // SAFETY: the library's call, passed on.
            unsafe { f($($arg),*) }
        }
    };
}

/* The signatures are src/v3d/ffi.rs's, kept as written (see
 * tests/depth_resolve_v3d.rs: rustfmt releases wrap these differently). */
#[rustfmt::skip]
mod trampolines {
    use super::*;

    trampoline!(v3d_tex_layout(width: u32, height: u32, levels: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_state_from_layout(s: *mut V3dTexState, l: *const V3dTexLayout));
}

/* ---- a context on the host: the smallest OSAL and a recording back end ---- */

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

/// The first binding of every draw since the last take, with the bytes of
/// its level 0 (layer or face 0: `height` rows `stride_texels` texels apart,
/// at the texel size of the bound class), read from the memory the OSAL
/// handed the GL core (its GPU address is the host pointer).
struct Seen(GlesTextureBind, Vec<u8>);
// SAFETY: the bind's pointers are never dereferenced by the test.
unsafe impl Send for Seen {}
static DRAWS: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a live job.
    let d = unsafe { &*d };
    let b = d.textures[0];
    let n = (b.height * b.stride_texels * gles_texfmt_bytes(b.format)) as usize;
    // SAFETY: base_gpu is the address m_gpu_alloc gave (a leaked host
    // allocation holding at least level 0 of the first layer).
    let texels = unsafe { core::slice::from_raw_parts(b.base_gpu as *const u8, n) }.to_vec();
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).push(Seen(b, texels));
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

/// A recording stand-in with the layout answers of the V3D 4.2 table
/// (`yakogl_backend_v3d`, src/v3d/backend.rs): the TMU samples cubes, arrays
/// and 3D textures itself, so the GL core stacks the layers and binds one
/// layer's size with the layer count. The sampled classes are the V3D's
/// (`gpu-v3d`).
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-tex-spec-pi4-v3d".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: true,
    native_layered_textures: true,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: true,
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
            g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(16, 16).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        glActiveTexture(GL_TEXTURE0);
        glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
        set_unpack(TIGHT);
        while glGetError() != GL_NO_ERROR {}
    }
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "compile: {text}");
        s
    }
}

const VS: &str =
    "#version 300 es\nin vec4 p;\nout vec3 v;\nvoid main() { v = vec3(p.xy * 0.5 + 0.5, 0.5); gl_Position = p; }\n";

/// dEQP's renderQuad over `sampler` on unit 0: one draw.
fn draw_sampling(sampler: &str) {
    let fs = format!(
        "#version 300 es\nprecision highp float;\nprecision highp {sampler};\nuniform {sampler} s;\n\
         in vec3 v;\nout vec4 o;\nvoid main() {{ o = texture(s, v); }}\n"
    );
    let fs = if sampler == "sampler2D" { fs.replace("texture(s, v)", "texture(s, v.xy)") } else { fs };
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, &fs));
    const QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link {sampler}");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glViewport(0, 0, 16, 16);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glUseProgram(0);
        glDeleteProgram(p);
    }
    assert_eq!(err(), GL_NO_ERROR, "the quad over {sampler}");
}

/* ------------------------------------------------------------------------ */

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    D2,
    Array,
    D3,
    Cube,
}

impl Shape {
    fn target(self) -> GLenum {
        match self {
            Shape::D2 => GL_TEXTURE_2D,
            Shape::Array => GL_TEXTURE_2D_ARRAY,
            Shape::D3 => GL_TEXTURE_3D,
            Shape::Cube => GL_TEXTURE_CUBE_MAP,
        }
    }
    fn sampler(self) -> &'static str {
        match self {
            Shape::D2 => "sampler2D",
            Shape::Array => "sampler2DArray",
            Shape::D3 => "sampler3D",
            Shape::Cube => "samplerCube",
        }
    }
    fn layered(self) -> bool {
        matches!(self, Shape::Array | Shape::D3)
    }
}

/// The size of a texture: width, height, layers (1 for 2D and cube; a cube
/// is square).
#[derive(Clone, Copy, Debug)]
struct Size(usize, usize, usize);

const POT: Size = Size(8, 8, 2);
const NPOT: Size = Size(7, 5, 3);
const CUBE_POT: Size = Size(8, 8, 1);
const CUBE_NPOT: Size = Size(7, 7, 1);

/// The texel dEQP-like data puts at (x, y, layer) for a fill `seed`: beyond
/// the half range in both signs, a third (not a half's), and below the half
/// range; distinct per texel so a misplaced row or texel shows.
fn texel(x: usize, y: usize, l: usize, seed: usize) -> [f32; 4] {
    let k = (x + 16 * y + 256 * l + 4096 * seed) as f32;
    [1.0e5 - k, -1.0e5 + k, (k + 1.0) / 3.0, 1.0e-8 * (k + 1.0)]
}

/// The unpack state of an upload: the source holds `row_length` texels a row,
/// `image_height` rows an image, and the region starts `skip_*` in.
#[derive(Clone, Copy, Debug)]
struct Unpack {
    row_length: usize,
    image_height: usize,
    skip_pixels: usize,
    skip_rows: usize,
    skip_images: usize,
    alignment: GLint,
}

/// The defaults (0 means "the region's own").
const TIGHT: Unpack =
    Unpack { row_length: 0, image_height: 0, skip_pixels: 0, skip_rows: 0, skip_images: 0, alignment: 4 };
/// texsubimage3d_unpack_params.rgba32f_complex's shape: every parameter set.
const COMPLEX: Unpack =
    Unpack { row_length: 11, image_height: 12, skip_pixels: 2, skip_rows: 3, skip_images: 1, alignment: 8 };
/// texsubimage2d_unpack_params.rgba32f_complex's: no image parameters.
const COMPLEX_2D: Unpack = Unpack { image_height: 0, skip_images: 0, ..COMPLEX };

fn set_unpack(u: Unpack) {
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ROW_LENGTH, u.row_length as GLint);
        glPixelStorei(GL_UNPACK_IMAGE_HEIGHT, u.image_height as GLint);
        glPixelStorei(GL_UNPACK_SKIP_PIXELS, u.skip_pixels as GLint);
        glPixelStorei(GL_UNPACK_SKIP_ROWS, u.skip_rows as GLint);
        glPixelStorei(GL_UNPACK_SKIP_IMAGES, u.skip_images as GLint);
        glPixelStorei(GL_UNPACK_ALIGNMENT, u.alignment);
    }
}

/// The client memory (as floats) of a `w` x `h` x `layers` region laid out
/// as `u` says, `texel(x0 + x, y0 + y, l, seed)` in the region and 7.0 in
/// every float outside it. A GL_RGBA / GL_FLOAT texel is 16 bytes, so no
/// alignment up to 8 pads a row.
#[allow(clippy::too_many_arguments)]
fn source(w: usize, h: usize, layers: usize, x0: usize, y0: usize, seed: usize, u: Unpack) -> Vec<f32> {
    let row = if u.row_length == 0 { w } else { u.row_length };
    let image = if u.image_height == 0 { h } else { u.image_height };
    /* the last image's rows past its start: the skipped ones and the region */
    let rows = (u.skip_images + layers - 1) * image + u.skip_rows + h;
    let mut v = vec![7.0f32; rows * row * 4];
    for l in 0..layers {
        for y in 0..h {
            for x in 0..w {
                let t = ((u.skip_images + l) * image + u.skip_rows + y) * row + u.skip_pixels + x;
                v[t * 4..t * 4 + 4].copy_from_slice(&texel(x0 + x, y0 + y, l, seed));
            }
        }
    }
    v
}

/// Where the texels of an upload come from: client memory, or a pixel
/// unpack buffer holding the same bytes `PBO_OFFSET` in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    Client,
    Pbo,
}

const PBO_OFFSET: usize = 64;

/// The `data` argument of an upload of `src` from `from`: the client
/// pointer, or an unpack buffer bound with the bytes at `PBO_OFFSET` and the
/// offset as the pointer. The returned buffer name (0 for client memory) is
/// deleted by `unbind`.
fn data_of(src: &[f32], from: From) -> (*const c_void, GLuint) {
    if from == From::Client {
        return (src.as_ptr() as *const c_void, 0);
    }
    let mut bytes = vec![0xa5u8; PBO_OFFSET];
    bytes.extend(src.iter().flat_map(|f| f.to_ne_bytes()));
    let mut buf = 0;
    // SAFETY: plain GL calls; `bytes` is valid for its length.
    unsafe {
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_PIXEL_UNPACK_BUFFER, buf);
        glBufferData(
            GL_PIXEL_UNPACK_BUFFER,
            bytes.len() as GLsizeiptr,
            bytes.as_ptr() as *const c_void,
            GL_STATIC_DRAW,
        );
    }
    assert_eq!(err(), GL_NO_ERROR, "the unpack buffer");
    (PBO_OFFSET as *const c_void, buf)
}

fn unbind(buf: GLuint) {
    if buf != 0 {
        // SAFETY: plain GL calls on a name `data_of` made.
        unsafe {
            glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
            glDeleteBuffers(1, &buf);
        }
    }
}

/// glTexImage2D (each face of a cube) / glTexImage3D of the whole level 0,
/// `seed`'s texels from `from` laid out as `u`; NULL data where `seed` is None.
fn tex_image(shape: Shape, s: Size, seed: Option<usize>, from: From, u: Unpack) {
    let Size(w, h, l) = s;
    let layers = if shape.layered() { l } else { 1 };
    let src = seed.map(|seed| source(w, h, layers, 0, 0, seed, u));
    let (data, buf) = match &src {
        Some(src) => data_of(src, from),
        None => (core::ptr::null(), 0),
    };
    set_unpack(u);
    let (wi, hi, li, f) = (w as GLsizei, h as GLsizei, layers as GLsizei, GL_RGBA32F as GLint);
    // SAFETY: plain GL calls; `data` holds the region the unpack state names.
    unsafe {
        match shape {
            Shape::D2 => glTexImage2D(GL_TEXTURE_2D, 0, f, wi, hi, 0, GL_RGBA, GL_FLOAT, data),
            Shape::Array | Shape::D3 => glTexImage3D(shape.target(), 0, f, wi, hi, li, 0, GL_RGBA, GL_FLOAT, data),
            Shape::Cube => {
                for face in 0..6 {
                    glTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, 0, f, wi, hi, 0, GL_RGBA, GL_FLOAT, data);
                }
            }
        }
    }
    set_unpack(TIGHT);
    unbind(buf);
    assert_eq!(err(), GL_NO_ERROR, "{shape:?} {s:?} glTexImage from {from:?} {u:?}");
}

/// glTexStorage2D / glTexStorage3D of one level.
fn tex_storage(shape: Shape, s: Size) {
    let Size(w, h, l) = s;
    // SAFETY: plain GL calls.
    unsafe {
        match shape {
            Shape::D2 | Shape::Cube => glTexStorage2D(shape.target(), 1, GL_RGBA32F, w as GLsizei, h as GLsizei),
            _ => glTexStorage3D(shape.target(), 1, GL_RGBA32F, w as GLsizei, h as GLsizei, l as GLsizei),
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{shape:?} {s:?} glTexStorage");
}

/// A region of a sub-image upload: offset (x, y, layer) and size (w, h, layers).
#[derive(Clone, Copy, Debug)]
struct Region(usize, usize, usize, usize, usize, usize);

/// glTexSubImage2D (each face) / glTexSubImage3D of `r`, `seed`'s texels at
/// their own (x, y) from `from` laid out as `u`.
fn tex_sub_image(shape: Shape, r: Region, seed: usize, from: From, u: Unpack) {
    let Region(x, y, z, w, h, l) = r;
    let layers = if shape.layered() { l } else { 1 };
    let src = source(w, h, layers, x, y, seed, u);
    let (data, buf) = data_of(&src, from);
    set_unpack(u);
    let (xi, yi, zi, wi, hi, li) = (x as GLint, y as GLint, z as GLint, w as GLsizei, h as GLsizei, layers as GLsizei);
    // SAFETY: plain GL calls; `data` holds the region the unpack state names.
    unsafe {
        match shape {
            Shape::D2 => glTexSubImage2D(GL_TEXTURE_2D, 0, xi, yi, wi, hi, GL_RGBA, GL_FLOAT, data),
            Shape::Array | Shape::D3 => {
                glTexSubImage3D(shape.target(), 0, xi, yi, zi, wi, hi, li, GL_RGBA, GL_FLOAT, data)
            }
            Shape::Cube => {
                for face in 0..6 {
                    glTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, 0, xi, yi, wi, hi, GL_RGBA, GL_FLOAT, data);
                }
            }
        }
    }
    set_unpack(TIGHT);
    unbind(buf);
    assert_eq!(err(), GL_NO_ERROR, "{shape:?} {r:?} glTexSubImage from {from:?} {u:?}");
}

/// A new texture of `shape` bound, NEAREST (32-bit floats do not filter in
/// ES 3.0 without GL_OES_texture_float_linear; dEQP's cases sample them so).
fn new_texture(shape: Shape) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(shape.target(), name);
        for p in [GL_TEXTURE_MIN_FILTER, GL_TEXTURE_MAG_FILTER] {
            glTexParameteri(shape.target(), p, GL_NEAREST as GLint);
        }
    }
    name
}

/// Draws over the bound texture `t` of `shape` once and deletes it; returns
/// the bind and the bytes of its level 0 (layer or face 0).
fn drawn(shape: Shape, t: GLuint) -> (GlesTextureBind, Vec<u8>) {
    draw_sampling(shape.sampler());
    // SAFETY: a name the caller made.
    unsafe { glDeleteTextures(1, &t) };
    let d = core::mem::take(&mut *DRAWS.lock().unwrap_or_else(|e| e.into_inner()));
    assert_eq!(d.len(), 1, "one draw of {shape:?}");
    let Seen(b, bytes) = d.into_iter().next().unwrap();
    (b, bytes)
}

/// The bind, its texels and its V3D texture state: the 128-bit float class
/// with every texel of level 0 (layer 0) the 32-bit words `want(x, y)` gives,
/// and the record's TMU type RGBA32F, swizzle XYZW, the 32-bit TMU output,
/// NEAREST filters and no refusal for a look-up compiled for that output.
fn check(at: &str, shape: Shape, s: Size, b: &GlesTextureBind, bytes: &[u8], want: impl Fn(usize, usize) -> [f32; 4]) {
    let Size(w, h, l) = s;
    assert_eq!(b.format, GLES_TEXFMT_RGBA32F, "{at}: bound as the 128-bit float class, not RGBA16F halves");
    assert_eq!((b.width as usize, b.height as usize), (w, h), "{at}: one layer's level 0 size");
    let layers = match shape {
        Shape::D2 => 1,
        Shape::Cube => 6,
        _ => l,
    };
    assert_eq!(b.layers as usize, layers, "{at}: layers");
    assert_eq!(b.incomplete, 0, "{at}: complete");
    /* the converted upload: four 32-bit floats a texel, the bits as given */
    for y in 0..h {
        for x in 0..w {
            let o = (y * b.stride_texels as usize + x) * 16;
            let got: [u32; 4] =
                core::array::from_fn(|i| u32::from_ne_bytes(bytes[o + i * 4..o + i * 4 + 4].try_into().unwrap()));
            let exp = want(x, y).map(f32::to_bits);
            assert_eq!(got, exp, "{at}: texel ({x}, {y}) as the uploaded floats' bits");
        }
    }
    /* the texture state words the V3D back end makes of the bind */
    assert!(texture::return_32(b), "{at}: the 32-bit TMU output");
    assert_eq!(texture::refusal_for(b, true), None, "{at}: a look-up keyed ret32 samples it");
    let layout = texture::layout(b).expect("the TMU layout of the bind");
    assert_eq!(layout.cpp, 16, "{at}: tiled at 16 bytes a texel");
    let st = texture::state(b, &layout, 0x10_0000);
    assert_eq!(st.type_, V3D_TEXTURE_DATA_FORMAT_RGBA32F, "{at}: TMU type RGBA32F");
    let xyzw = [V3D_SWIZZLE_RED, V3D_SWIZZLE_GREEN, V3D_SWIZZLE_BLUE, V3D_SWIZZLE_ALPHA];
    assert_eq!(st.swizzle, xyzw, "{at}: swizzle XYZW");
    assert_eq!((st.width, st.height, st.depth as usize), (w as u32, h as u32, layers), "{at}: state size and depth");
    let smp = texture::sampler(b);
    assert!(smp.min_nearest && smp.mag_nearest, "{at}: NEAREST");
}

/* ------------------------------------------------------------------------ */

/// texture.format.sized.{2d,2d_array,3d,cube}.rgba32f_{pot,npot} (T05a 2,
/// T06 6) and texture.specification.basic_teximage2d.rgba32f_{2d,cube},
/// basic_teximage3d.rgba32f_{2d_array,3d} (T10 4): glTexImage2D/3D with the
/// texels in client memory.
#[test]
fn teximage_with_data_keeps_the_floats() {
    let _g = context();
    for shape in [Shape::D2, Shape::Array, Shape::D3, Shape::Cube] {
        let sizes = if shape == Shape::Cube { [CUBE_POT, CUBE_NPOT] } else { [POT, NPOT] };
        for s in sizes {
            let t = new_texture(shape);
            tex_image(shape, s, Some(0), From::Client, TIGHT);
            let (b, bytes) = drawn(shape, t);
            check(&format!("{shape:?} {s:?} glTexImage"), shape, s, &b, &bytes, |x, y| texel(x, y, 0, 0));
        }
    }
}

/// texture.specification.basic_texsubimage2d.rgba32f_{2d,cube} and
/// basic_texsubimage3d.rgba32f_3d (T10 3): a glTexImage with data, then
/// glTexSubImage of an inner region with other texels.
#[test]
fn texsubimage_over_an_image_keeps_the_floats() {
    let _g = context();
    for shape in [Shape::D2, Shape::Cube, Shape::D3] {
        let s = if shape == Shape::Cube { CUBE_POT } else { POT };
        let r = Region(2, 1, 0, 5, 4, 2);
        let t = new_texture(shape);
        tex_image(shape, s, Some(0), From::Client, TIGHT);
        tex_sub_image(shape, r, 1, From::Client, TIGHT);
        let (b, bytes) = drawn(shape, t);
        let inside = |x: usize, y: usize| (2..7).contains(&x) && (1..5).contains(&y);
        check(&format!("{shape:?} glTexSubImage over glTexImage"), shape, s, &b, &bytes, |x, y| {
            texel(x, y, 0, usize::from(inside(x, y)))
        });
    }
}

/// texture.specification.texstorage2d.format.rgba32f_{2d,cube} and
/// texstorage3d.format.rgba32f_3d (T12 3): glTexStorage2D/3D, then the
/// texels by glTexSubImage.
#[test]
fn texstorage_then_texsubimage_keeps_the_floats() {
    let _g = context();
    for shape in [Shape::D2, Shape::Cube, Shape::D3, Shape::Array] {
        let s = if shape == Shape::Cube { CUBE_NPOT } else { NPOT };
        let t = new_texture(shape);
        tex_storage(shape, s);
        tex_sub_image(shape, Region(0, 0, 0, s.0, s.1, s.2), 2, From::Client, TIGHT);
        let (b, bytes) = drawn(shape, t);
        check(&format!("{shape:?} glTexStorage + glTexSubImage"), shape, s, &b, &bytes, |x, y| texel(x, y, 0, 2));
    }
}

/// texture.specification.teximage2d_pbo.rgba32f_cube (T11 1): glTexImage2D
/// of each face from a pixel unpack buffer, at an offset, with a row length
/// and skips (dEQP's PBO cases set both).
#[test]
fn teximage_from_an_unpack_buffer_keeps_the_floats() {
    let _g = context();
    for shape in [Shape::Cube, Shape::D2, Shape::Array, Shape::D3] {
        let s = if shape == Shape::Cube { CUBE_POT } else { POT };
        let u = if shape.layered() { COMPLEX } else { COMPLEX_2D };
        let t = new_texture(shape);
        tex_image(shape, s, Some(3), From::Pbo, u);
        let (b, bytes) = drawn(shape, t);
        check(&format!("{shape:?} glTexImage from an unpack buffer"), shape, s, &b, &bytes, |x, y| texel(x, y, 0, 3));
    }
}

/// texture.specification.texsubimage2d_pbo.rgba32f_{2d,cube} and
/// texsubimage3d_pbo.rgba32f_{2d_array,3d} (T13 4): glTexSubImage of an inner
/// region from a pixel unpack buffer over an image with data.
#[test]
fn texsubimage_from_an_unpack_buffer_keeps_the_floats() {
    let _g = context();
    for shape in [Shape::D2, Shape::Cube, Shape::Array, Shape::D3] {
        let s = if shape == Shape::Cube { CUBE_POT } else { POT };
        let u = if shape.layered() { COMPLEX } else { COMPLEX_2D };
        let t = new_texture(shape);
        tex_image(shape, s, Some(0), From::Client, TIGHT);
        tex_sub_image(shape, Region(1, 2, 0, 6, 5, 2), 4, From::Pbo, u);
        let (b, bytes) = drawn(shape, t);
        let inside = |x: usize, y: usize| (1..7).contains(&x) && (2..7).contains(&y);
        check(&format!("{shape:?} glTexSubImage from an unpack buffer"), shape, s, &b, &bytes, |x, y| {
            texel(x, y, 0, if inside(x, y) { 4 } else { 0 })
        });
    }
}

/// texture.specification.texsubimage2d_unpack_params.rgba32f_complex and
/// texsubimage3d_unpack_params.rgba32f_complex (T13 2): glTexSubImage from
/// client memory with row length, image height, skip pixels / rows / images
/// and alignment 8, over a NULL image.
#[test]
fn texsubimage_with_unpack_params_keeps_the_floats() {
    let _g = context();
    for (shape, u) in [(Shape::D2, COMPLEX_2D), (Shape::D3, COMPLEX), (Shape::Array, COMPLEX)] {
        let s = NPOT;
        let t = new_texture(shape);
        tex_image(shape, s, None, From::Client, TIGHT);
        tex_sub_image(shape, Region(0, 0, 0, s.0, s.1, s.2), 5, From::Client, u);
        let (b, bytes) = drawn(shape, t);
        check(&format!("{shape:?} glTexSubImage {u:?}"), shape, s, &b, &bytes, |x, y| texel(x, y, 0, 5));
    }
}

/// The rule that stays: a 32-bit float texture is not filterable in ES 3.0
/// (3.8.13; the V3D claims no GL_OES_texture_float_linear), so a LINEAR
/// filter leaves GL_RGBA32F incomplete in its 128-bit class as it does
/// GL_RG32F's; and glGenerateMipmap refuses it.
#[test]
fn rgba32f_is_still_not_filterable() {
    let _g = context();
    let t = new_texture(Shape::D2);
    tex_image(Shape::D2, POT, Some(0), From::Client, TIGHT);
    // SAFETY: plain GL calls.
    unsafe {
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(glGetError(), GL_INVALID_OPERATION, "glGenerateMipmap of GL_RGBA32F");
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
    }
    let (b, _) = drawn(Shape::D2, t);
    assert_eq!(b.format, GLES_TEXFMT_RGBA32F, "the class");
    assert_ne!(b.incomplete, 0, "LINEAR: incomplete");
}
