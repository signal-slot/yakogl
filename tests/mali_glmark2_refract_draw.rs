// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test (plan #508 refract-draw-test): glmark2-es2's refract
//! scene with its real programs, read from the glmark2 corpus (GPL-3.0 text
//! that is never committed: `build/glmark2-host/shaders/` or
//! `GLMARK2_CORPUS`; with none each test prints a SKIP line, and a named
//! directory without the files fails).
//!
//! The scene has two passes, and each is one pair:
//!
//! - the depth pass: vertex shader 37f4 and fragment shader 928e (the
//!   normal as colour; one matrix, no sampler);
//! - the refraction pass: vertex shader 7215 and fragment shader 3fae (three
//!   samplers, `DistanceMap`, `NormalMap` and `ImageMap`, and four matrices).
//!
//! Each test compiles and links its pair, checks the active uniforms and
//! attributes against what the shaders declare, sets the scene up as
//! glmark2 does (attribute locations asked after the link, textures on
//! units 0..2) and draws once. Level reached: link plus draw submission, as
//! in `tests/mali_glmark2_bump_draw.rs`: the host has no Mali OSAL, so the
//! stand-in hands the draw to `mali_draw`, which ends at `-ENODEV`; no shader
//! executes and no pixel is written.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `GLMARK2_CORPUS` and `GLMARK2_SRC` set, and fails on a SKIP
//! line. The other test rows keep the skip (docs/ci.md, section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_refract_draw
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::backend::{mali_draw, yakogl_backend_mali};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENODEV;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u8; size].into_boxed_slice()).as_mut_ptr();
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

/// What the back end was handed for the draw's texture, and what the Mali
/// made of the draw.
#[derive(Clone, Debug)]
#[allow(dead_code)]
struct Seen {
    num_textures: u8,
    /// (unit, width, height, incomplete, base_gpu) of each bound texture.
    tex: Vec<(u8, u32, u32, u8, u64)>,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let mali = mali_draw(d);
    let tex = d.textures[..d.num_textures as usize]
        .iter()
        .map(|t| (t.unit, t.width, t.height, t.incomplete, t.base_gpu))
        .collect();
    SEEN.lock().unwrap().push(Seen { num_textures: d.num_textures, tex, mali });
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

/// An RGBA8 texture as the colour attachment of a framebuffer.
fn target(w: i32, h: i32) -> (GLuint, GLuint) {
    let (mut fbo, mut tex) = (0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, w, h);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    (fbo, tex)
}

/// Two triangles over the whole target: position (xyz) and a normal.
static POS: [f32; 18] =
    [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0];
static NRM: [f32; 18] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];

/// A 2x2 RGBA texture on unit `unit`, nearest filtering; returns its name.
fn texture(unit: GLenum, texels: &[u8; 16]) -> GLuint {
    let mut t = 0;
    // SAFETY: room for one name; the texels cover 2x2 RGBA.
    unsafe {
        glGenTextures(1, &mut t);
        glActiveTexture(unit);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
    }
    assert_eq!(err(), GL_NO_ERROR, "the texture");
    t
}

fn finish(fbo: GLuint, tex: GLuint, extra: &[GLuint]) {
    // SAFETY: names this test made.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
        for t in extra {
            glDeleteTextures(1, t);
        }
    }
}

fn loc(p: GLuint, name: &core::ffi::CStr) -> GLint {
    // SAFETY: plain GL call.
    unsafe { glGetUniformLocation(p, name.as_ptr()) }
}

/// The corpus file of `stage` (`vert` or `frag`) whose name carries `hash`;
/// `None` when there is no corpus. A file is named after the first scene of
/// the run that hands the text to the compiler (`<scene>-<hash>`), and the
/// depth pass's pair is the shadow scene's too: a whole run names it
/// `shadow-`, a run of the refract entry alone `refract-`. So the hash finds
/// it, whatever the scene.
fn corpus_shader(stage: &str, hash: &str) -> Option<String> {
    let named = std::env::var_os("GLMARK2_CORPUS");
    let dir = match &named {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("build/glmark2-host/shaders"),
    };
    let suffix = format!(".{stage}.glsl");
    let found = std::fs::read_dir(&dir).ok().and_then(|rd| {
        rd.flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .find(|n| n.split_once('-').is_some_and(|(_, rest)| rest.starts_with(hash)) && n.ends_with(&suffix))
    });
    match found {
        Some(f) => Some(std::fs::read_to_string(dir.join(f)).expect("a corpus shader")),
        None => {
            assert!(named.is_none(), "GLMARK2_CORPUS={} has no <scene>-{hash}*{suffix}", dir.display());
            None
        }
    }
}

/// Compile and link one real pair the way glmark2 does (link first, the
/// attribute locations afterwards) and use it.
fn link(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetProgramInfoLog(p, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "the pair links: {}", String::from_utf8_lossy(&log[..n as usize]));
        glUseProgram(p);
        p
    }
}

/// The active uniforms as (name, type, size), sorted by name.
fn active_uniforms(p: GLuint) -> Vec<(String, GLenum, GLint)> {
    let mut n: GLint = 0;
    // SAFETY: plain GL call.
    unsafe { glGetProgramiv(p, GL_ACTIVE_UNIFORMS, &mut n) };
    let mut v = Vec::new();
    for i in 0..n as GLuint {
        let (mut len, mut size, mut ty, mut name) = (0, 0, 0, [0u8; 64]);
        // SAFETY: the buffer is 64 bytes and says so.
        unsafe { glGetActiveUniform(p, i, 64, &mut len, &mut size, &mut ty, name.as_mut_ptr().cast()) };
        v.push((String::from_utf8_lossy(&name[..len as usize]).into_owned(), ty, size));
    }
    v.sort();
    v
}

/// Every attribute the shader declares resolves, at distinct locations.
fn attribs(p: GLuint, names: &[&core::ffi::CStr]) -> Vec<GLint> {
    // SAFETY: plain GL calls.
    let a: Vec<GLint> = names.iter().map(|n| unsafe { glGetAttribLocation(p, n.as_ptr()) }).collect();
    assert!(a.iter().all(|l| *l >= 0), "the attributes resolve: {a:?}");
    assert!(a.iter().enumerate().all(|(i, l)| a.iter().skip(i + 1).all(|m| m != l)), "distinct locations: {a:?}");
    a
}

/// A 2x2 texture's id of each unit in `units`; returns the names.
fn textures(units: &[GLenum]) -> Vec<GLuint> {
    units
        .iter()
        .enumerate()
        .map(|(i, u)| {
            let c = 40 * (u8::try_from(i).unwrap() + 1);
            texture(*u, &[c, c, c, 255, c, 0, 0, 255, 0, c, 0, 255, 0, 0, c, 255])
        })
        .collect()
}

/// One draw of the quad with the normal on `nrm_loc`, position on `pos_loc`
/// (and nothing else: the shaders of this scene take two arrays).
fn draw_quad(fbo: GLuint, pos_loc: GLint, nrm_loc: GLint) -> Seen {
    SEEN.lock().unwrap().clear();
    // SAFETY: the arrays are static; the target is the framebuffer the draw goes to.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(pos_loc as GLuint, 3, GL_FLOAT, 0, 0, POS.as_ptr().cast());
        glEnableVertexAttribArray(pos_loc as GLuint);
        glVertexAttribPointer(nrm_loc as GLuint, 3, GL_FLOAT, 0, 0, NRM.as_ptr().cast());
        glEnableVertexAttribArray(nrm_loc as GLuint);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "the draw raises no GL error");
    let s = SEEN.lock().unwrap().last().expect("the draw reached the back end").clone();
    // SAFETY: both were enabled above.
    unsafe {
        glDisableVertexAttribArray(pos_loc as GLuint);
        glDisableVertexAttribArray(nrm_loc as GLuint);
    }
    s
}

const IDENT: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// The pair glmark2 draws first, into the depth and normal maps: the normal
/// as the colour, no sampler.
#[test]
fn real_normal_pass_links_and_draws() {
    let (Some(vs), Some(fs)) = (corpus_shader("vert", "37f4"), corpus_shader("frag", "928e")) else {
        eprintln!("SKIP real_normal_pass_links_and_draws: no glmark2 corpus (tools/hostharness/glmark2/run.sh)");
        return;
    };
    let _g = context();
    let (fbo, tex) = target(8, 8);
    let p = link(&vs, &fs);
    let u = active_uniforms(p);
    assert_eq!(
        u.iter().map(|(n, _, _)| n.as_str()).collect::<Vec<_>>(),
        ["ModelViewProjectionMatrix"],
        "the pass's one uniform: {u:?}"
    );
    assert_eq!(u[0].1, GL_FLOAT_MAT4);
    let a = attribs(p, &[c"position", c"normal"]);
    let mvp = loc(p, c"ModelViewProjectionMatrix");
    assert!(mvp >= 0, "the matrix resolves");
    // SAFETY: the uniform belongs to the program in use.
    unsafe { glUniformMatrix4fv(mvp, 1, 0, IDENT.as_ptr()) };
    let s = draw_quad(fbo, a[0], a[1]);
    assert_eq!(s.num_textures, 0, "the pass samples nothing");
    assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");
    finish(fbo, tex, &[]);
}

/// The refraction pair: fs 3fae reads the distance map, the back-side normal
/// map and the image, on units 0, 1 and 2.
#[test]
fn real_refract_pair_links_and_draws() {
    let (Some(vs), Some(fs)) = (corpus_shader("vert", "7215"), corpus_shader("frag", "3fae")) else {
        eprintln!("SKIP real_refract_pair_links_and_draws: no glmark2 corpus (tools/hostharness/glmark2/run.sh)");
        return;
    };
    let _g = context();
    let (fbo, tex) = target(8, 8);
    let p = link(&vs, &fs);
    let u = active_uniforms(p);
    let mut want = vec![
        ("DistanceMap", GL_SAMPLER_2D),
        ("ImageMap", GL_SAMPLER_2D),
        ("LightMatrix", GL_FLOAT_MAT4),
        ("ModelViewMatrix", GL_FLOAT_MAT4),
        ("ModelViewProjectionMatrix", GL_FLOAT_MAT4),
        ("NormalMap", GL_SAMPLER_2D),
        ("NormalMatrix", GL_FLOAT_MAT4),
    ];
    want.sort();
    let got: Vec<(&str, GLenum)> = u.iter().map(|(n, t, _)| (n.as_str(), *t)).collect();
    assert_eq!(got, want, "the active uniforms are the ones the shaders declare");
    assert!(u.iter().all(|(_, _, s)| *s == 1), "no array: {u:?}");
    let a = attribs(p, &[c"position", c"normal"]);
    let units = [GL_TEXTURE0, GL_TEXTURE1, GL_TEXTURE2];
    let t = textures(&units);
    // SAFETY: the uniforms belong to the program in use.
    unsafe {
        for (i, n) in [c"DistanceMap", c"NormalMap", c"ImageMap"].into_iter().enumerate() {
            let l = loc(p, n);
            assert!(l >= 0, "{n:?} resolves");
            glUniform1i(l, i as GLint);
        }
        for n in [c"ModelViewProjectionMatrix", c"NormalMatrix", c"ModelViewMatrix", c"LightMatrix"] {
            let l = loc(p, n);
            assert!(l >= 0, "{n:?} resolves");
            glUniformMatrix4fv(l, 1, 0, IDENT.as_ptr());
        }
    }
    let s = draw_quad(fbo, a[0], a[1]);
    assert_eq!(s.num_textures, 3, "the three maps are the textures");
    let mut seen: Vec<(u8, u32, u32, u8)> = s.tex.iter().map(|x| (x.0, x.1, x.2, x.3)).collect();
    seen.sort();
    assert_eq!(seen, [(0, 2, 2, 0), (1, 2, 2, 0), (2, 2, 2, 0)], "units 0..2, 2x2, complete");
    let mut bases: Vec<u64> = s.tex.iter().map(|x| x.4).collect();
    bases.sort();
    bases.dedup();
    assert_eq!(bases.len(), 3, "three different textures in the Mali's hands");
    assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");
    finish(fbo, tex, &t);
}
