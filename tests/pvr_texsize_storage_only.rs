// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A 2D texture made with glTexStorage2D and never filled keeps every level
//! glTexStorage2D named at bind time, so GL_TEXTURE_BASE_LEVEL above 0 is
//! sized from the base level on the PowerVR (ES 3.0.6 3.8.4: immutable
//! storage defines every level, its texels undefined; GLSL ES 3.00 8.8:
//! `textureSize(s, lod)` is level `level_base + lod`'s size).
//!
//! dEQP-GLES3 shaders.texture_functions.texturesize (`TextureSizeCase`,
//! es3fShaderTextureFunctionTests.cpp) makes its textures with
//! glTexStorage2D and uploads nothing: 10 AM62P rows on 2D samplers (family
//! gl-texsize-base-level) failed with "Got unexpected texture size". The
//! draw's level count (`gl::draw::sampling_fields`) stopped at the levels
//! written, which glTexStorage2D's layout leaves at 1, so the bind said one
//! level and `pvr::texture::base_level` clamped the base level to 0: the
//! descriptor was level 0's image and `textureSize` answered level `lod`'s
//! size. Now an immutable texture at a base level above 0 binds every
//! level of its storage; at base level 0 the bind is unchanged.
//!
//! Through the GL API on the host, a stand-in back end with the PowerVR's
//! layout fields (all zero, as `pvr::backend`'s table) keeps the 2D bind of
//! each draw. For storage-only textures of several formats and levels at
//! base levels 1, 2 and past the last level (clamped, 3.8.4), NEAREST and
//! NEAREST_MIPMAP_NEAREST:
//!
//! - the bind carries every level and the effective base level;
//! - the descriptor `pvr::backend::texture_descriptor` writes for it
//!   (IMAGE_WORD0, STRIDE_IMAGE_WORD1) is the base level's extent, with the
//!   levels counted from the base under a mipmap filter;
//! - `textureSize(s, lod)` of the program, run in the byte model
//!   (tests/usc_exec) over that descriptor, is level `base + lod`'s size.
//!
//! At base level 0 an immutable texture still binds the levels written: a
//! storage-only one its level 0, one filled in part (levels 0 to 2 of 5) the
//! three written (the clamp Qt's partly prefiltered light probes need).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_texsize_storage_only
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXTYPE_2D};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::pvr::backend::texture_descriptor;
use yakogl::shaderc::online::powervr::chain::compile_fragment;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{compiler_constants, SHC_UNIFORM_NO_BLOCK};

mod usc_exec;

/* ---- the stand-in back end: it keeps the first texture bind of the last draw */

struct Seen(Option<GlesTextureBind>);
// SAFETY: the bind's `cpu` pointer is only carried, never dereferenced
// through SEEN; the tests are serialised by SERIAL.
unsafe impl Send for Seen {}
static SEEN: Mutex<Seen> = Mutex::new(Seen(None));

unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a live job.
    let d = unsafe { &*d };
    assert!(d.num_textures >= 1, "the program samples one texture");
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(d.textures[0]);
    0
}

/* Every field not named here is zero, as in pvr::backend's own table for
 * the layout fields (mip_level_align, linear_row_align, ...), so a field
 * another change adds needs no edit here (CLAUDE.md, "Two green pull
 * requests, red main"). */
static BACKEND: YakoglBackend = {
    // SAFETY: YakoglBackend is a pointer, Options of fn pointers, bools and
    // integers, for which all-zero is a valid value.
    let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
    b.name = c"pvr-texsize-storage-only".as_ptr() as *const c_char;
    b.init = Some(b_init);
    b.draw = Some(b_draw);
    b.flush = Some(b_ok);
    b.finish = Some(b_ok);
    b.heap_base = Some(b_heap_base);
    b.max_instance_divisor = 1;
    b
};

unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice());
    let cpu = mem.as_mut_ptr() as *mut c_void;
    // SAFETY: `out` is the core's.
    unsafe { *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu } };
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

/// One case at a time: the GL context, the compiler's arena and its
/// switches are process-wide.
static SERIAL: Mutex<()> = Mutex::new(());

fn on_fresh_context(case: impl Fn()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &BACKEND;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL plumbing ------------------------------------------------------------ */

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

const VS: &str = "#version 300 es\nin vec4 p;\nout vec2 v;\nvoid main() { v = p.xy * 0.5 + 0.5; gl_Position = p; }\n";

/// The program of dEQP's case, fragment stage: `textureSize(s, il)`, and a
/// sample of `s` so the draw is a sampling one too.
fn fs(kind: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform highp {kind} s;\nuniform int il;\n\
         in vec2 v;\nout vec4 o;\nvoid main() {{ ivec2 t = textureSize(s, il); o = vec4(vec2(t), 0.0, 1.0) / 255.0 \
         + 0.0 * vec4(texture(s, v)); }}\n"
    )
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One quad with `kind`'s program over texture unit 0: the bind the draw
/// handed the back end.
fn draw_bind(kind: &str) -> GlesTextureBind {
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).0 = None;
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs(kind)));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glUniform1i(glGetUniformLocation(p, c"il".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).0.expect("the quad was drawn")
}

/// A 2D texture of `levels` levels of `ifmt`, `w x h`, made with
/// glTexStorage2D and never filled, with `min_filter`, NEAREST
/// magnification and GL_TEXTURE_BASE_LEVEL `base`, bound to unit 0.
fn storage_only(ifmt: GLenum, w: u32, h: u32, levels: u32, min_filter: GLenum, base: u32) {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls on one name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexStorage2D(GL_TEXTURE_2D, levels as GLsizei, ifmt, w as GLsizei, h as GLsizei);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min_filter as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, base as GLint);
    }
    no_error("texture");
}

/* ---- the descriptor's fields (texstate.xml) ---------------------------------- */

fn word(w: &[u32], i: usize) -> u64 {
    u64::from(w[i]) | (u64::from(w[i + 1]) << 32)
}

fn bits(v: u64, lo: u32, hi: u32) -> u64 {
    (v >> lo) & ((1u64 << (hi - lo + 1)) - 1)
}

/// The linear image a descriptor states: (width, height, num_mip_levels),
/// from IMAGE_WORD0 width [34:47] and height [48:61] (each less one) and
/// STRIDE_IMAGE_WORD1 num_mip_levels [60:63].
fn image(desc: &[u32]) -> (u32, u32, u32) {
    let iw0 = word(desc, 0);
    let iw1 = word(desc, 2);
    assert_eq!(bits(iw0, 0, 2), 4, "TEXTYPE STRIDE: a linear 2D image");
    (bits(iw0, 34, 47) as u32 + 1, bits(iw0, 48, 61) as u32 + 1, bits(iw1, 60, 63) as u32)
}

/* ---- textureSize in the byte model ------------------------------------------ */

/// `textureSize(s, il)` of a fragment program on `kind` over descriptor
/// `desc`, run in the byte model: (x, y), each lane two bytes of a pixel.
fn texture_size(kind: &str, desc: &[u32], il: u32) -> [u32; 2] {
    let lane = |c: char| -> u32 {
        let src = format!(
            "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform highp {kind} s;\nuniform int il;\n\
             out vec4 o;\nvoid main() {{ int q = textureSize(s, il).{c}; int hi = q / 256; \
             o = vec4(float(q - hi * 256), float(hi), 0.0, 1.0) / 255.0; }}\n"
        );
        let px = store::with_scratch(|a| {
            let _keep = store::begin_keep().expect("keep");
            let text = a.alloc_str(&src).unwrap();
            let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
            let rec = compile_fragment(&l.module, &l.reflection, a).unwrap_or_else(|e| panic!("refused: {e:?}\n{src}"));
            // SAFETY: the record's code and uniform rows live in `keep`.
            let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
            let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
            let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            /* the shared file as the driver fills it: the sampler's
             * descriptor, then the uniform block */
            inp.shared[..desc.len()].copy_from_slice(desc);
            let base = desc.len();
            for u in rows.iter().filter(|u| u.dword_off != SHC_UNIFORM_NO_BLOCK) {
                let name: String = u.name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
                let value = if name == "il" { il } else { 0 };
                for k in 0..u.dwords as usize {
                    inp.shared[base + u.dword_off as usize + k] = value;
                }
            }
            /* and the numbers the code reads behind the block, as a draw appends them */
            let end = base + rec.uniform_dwords as usize;
            let consts = compiler_constants(&rec);
            inp.shared[end..end + consts.len()].copy_from_slice(consts);
            let out = usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("the byte model: {e}\n{src}"));
            *out.get(&0).expect("a pixel")
        })
        .unwrap();
        (px & 0xff) + ((px >> 8) & 0xff) * 256
    };
    [lane('x'), lane('y')]
}

/* ---- the checks ---------------------------------------------------------------- */

/// The formats of dEQP's 2D texturesize cases and others the PowerVR binds
/// as a linear 2D image, with the sampler kind that reads each.
const FORMATS: [(GLenum, &str); 7] = [
    (GL_RGBA8, "sampler2D"),
    (GL_RGBA8I, "isampler2D"),
    (GL_RGBA8UI, "usampler2D"),
    (GL_RGBA16F, "sampler2D"),
    (GL_R8, "sampler2D"),
    (GL_RG8, "sampler2D"),
    (GL_RGB565, "sampler2D"),
];

/// A storage-only texture `w x h` of `levels` levels at GL_TEXTURE_BASE_LEVEL
/// `asked` (above 0): the bind holds every level and the effective base level (the
/// last level when `asked` is past it, 3.8.4), the descriptor is that
/// level's image, and `textureSize(s, lod)` is level `base + lod`'s size.
fn check(ifmt: GLenum, kind: &str, (w, h): (u32, u32), levels: u32, min_filter: GLenum, asked: u32) {
    let what = format!("0x{ifmt:x} {kind} {w}x{h}, {levels} levels, base {asked}, min 0x{min_filter:x}");
    storage_only(ifmt, w, h, levels, min_filter, asked);
    let bind = draw_bind(kind);
    assert!(asked > 0, "base level 0 is base_level_0_keeps_level_0's");
    let base = asked.min(levels - 1);
    assert_eq!(bind.type_, GLES_TEXTYPE_2D, "{what}: a plain 2D bind");
    assert_eq!(u32::from(bind.mip_levels), levels, "{what}: the bind holds every level glTexStorage2D named");
    assert_eq!(u32::from(bind.base_level), base, "{what}: the bind's base level");
    let desc = texture_descriptor(&bind);
    let (iw, ih, nlev) = image(&desc);
    assert_eq!((iw, ih), ((w >> base).max(1), (h >> base).max(1)), "{what}: IMAGE_WORD0 is the base level's extent");
    let mip = min_filter != GL_NEAREST && min_filter != GL_LINEAR;
    assert_eq!(nlev, if mip { levels - base } else { 1 }, "{what}: the levels counted from the base");
    for lod in 0..levels - base {
        let want = [(w >> (base + lod)).max(1), (h >> (base + lod)).max(1)];
        assert_eq!(texture_size(kind, &desc, lod), want, "{what}: textureSize(s, {lod})");
    }
}

/// dEQP's "lod base" rows (lodBase 1, `lod + lodBase + 1` levels, NEAREST:
/// 100x31 lod 3, 128x64 lod 3, 64x64 lod 1) over every format, nothing
/// uploaded.
#[test]
fn deqps_lod_base_rows_size_from_level_1_without_an_upload() {
    on_fresh_context(|| {
        for (ifmt, kind) in FORMATS {
            for ((w, h), lod) in [((100, 31), 3), ((128, 64), 3), ((64, 64), 1)] {
                check(ifmt, kind, (w, h), lod + 1 + 1, GL_NEAREST, 1);
            }
        }
    });
}

/// Base level 2 and a base level past the last level (clamped to it), with
/// and without a mipmap filter.
#[test]
fn base_level_2_and_past_the_end_size_from_their_level() {
    on_fresh_context(|| {
        for min in [GL_NEAREST, GL_NEAREST_MIPMAP_NEAREST] {
            for (ifmt, kind) in [(GL_RGBA8, "sampler2D"), (GL_RGBA8UI, "usampler2D")] {
                check(ifmt, kind, (128, 64), 8, min, 2);
                check(ifmt, kind, (100, 31), 5, min, 2);
                check(ifmt, kind, (64, 64), 4, min, 9);
            }
        }
    });
}

/// Base level 0 of a storage-only texture binds level 0 alone, as before the
/// fix (the levels-written clamp), and is sized from level 0.
#[test]
fn base_level_0_keeps_level_0() {
    on_fresh_context(|| {
        for ((w, h), levels, min) in [((100, 31), 5, GL_NEAREST), ((128, 64), 8, GL_NEAREST_MIPMAP_NEAREST)] {
            storage_only(GL_RGBA8, w, h, levels, min, 0);
            let bind = draw_bind("sampler2D");
            assert_eq!((bind.mip_levels, bind.base_level), (1, 0), "{w}x{h}: the bind is level 0's");
            let desc = texture_descriptor(&bind);
            let (iw, ih, _) = image(&desc);
            assert_eq!((iw, ih), (w, h), "{w}x{h}: IMAGE_WORD0 is level 0's extent");
            assert_eq!(texture_size("sampler2D", &desc, 0), [w, h], "{w}x{h}: textureSize(s, 0)");
        }
    });
}

/// An immutable texture filled in part (levels 0 to 2 of 5, as Qt fills a
/// light probe's prefiltered levels) keeps the levels-written clamp: the
/// bind holds the three levels written.
#[test]
fn a_partly_filled_storage_still_stops_at_the_levels_written() {
    on_fresh_context(|| {
        let px = vec![0u8; 64 * 64 * 4];
        let mut name: GLuint = 0;
        // SAFETY: plain GL calls; `px` covers every level written.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_2D, name);
            glTexStorage2D(GL_TEXTURE_2D, 5, GL_RGBA8, 64, 64);
            for l in 0..3 {
                let s = 64 >> l;
                glTexSubImage2D(GL_TEXTURE_2D, l, 0, 0, s, s, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
            }
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        }
        no_error("texture");
        let bind = draw_bind("sampler2D");
        assert_eq!(bind.mip_levels, 3, "a partly filled storage binds the levels written");
    });
}
