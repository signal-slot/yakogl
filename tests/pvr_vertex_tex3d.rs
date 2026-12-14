// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: a 3D texture sampled in a *vertex* shader goes through the native
//! 3D path, not the grid of slices (family RC15-3d,
//! tools/cts/am62p-gles3-families/RC15-3d.txt: the AM62P's 56
//! dEQP-GLES3.functional.texture.vertex.3d.* "Image comparison failed" at
//! df957890, where `pvr_native_3d` still defaulted to 0). The default has
//! been on since 00d2b81d; this is the host test that the vertex stage takes
//! it too.
//!
//! The shader is dEQP's `Vertex3DTextureCase` shape (es3fVertexTextureTests):
//! `v_color = textureLod(u_sampler, a_texCoord, u_lod)` on a `sampler3D`,
//! drawn as an indexed quad grid through the GL core to a stand-in back end
//! that keeps the draw's vertex-stage texture bind and the vertex record.
//! For a POT (8x4x4) and an NPOT (5x3x7) RGBA8 volume with their whole mip
//! chain, over REPEAT / MIRRORED_REPEAT / CLAMP_TO_EDGE and the nearest and
//! linear (mip) filters, it checks:
//!
//! - the vertex record says native 3D (`native_cube` bit 2) and the vertex
//!   code holds one `smp` with `dmn` 3d, `lodm` replace (the look-up's
//!   `u_lod`), four channels -- not two 2D slice samples mixed;
//! - the bind is the twiddled volume (`GLES_TEXTYPE_3D_TWIDDLED`) at the
//!   texture's own size, depth and level count, and the PowerVR's descriptor
//!   builder writes TEXTYPE_3D, the level count, the LOD range, the mip
//!   filter bit and the addrmode_u/v/w words for S, T and R;
//! - a CPU model of the TPU's nearest look-up (wrap, then level's texel
//!   index) over the copy the bind points at (`native_vol::copy`, read
//!   through `twiddle3d` at each level's offset) finds the texel the
//!   texture was uploaded with, at each level, so the copy's contents and
//!   the coordinates the descriptor implies agree;
//! - with `pvr_native_3d` off, the same shader is the grid of slices (the
//!   control: a grid bind, no bit 2, the R axis clamped, two `smp`).
//!
//! The USC byte model (tests/usc_exec) has no native-3D filtering of its own
//! (its `dmn` 3d is the cube's face mapping), so the sampled *values* are
//! checked on the copy, not through the program.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_vertex_tex3d
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", feature = "host-test", not(feature = "report-es2")))]
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_TEXTYPE_3D, GLES_TEXTYPE_3D_TWIDDLED,
    GLES_WRAP_CLAMP_TO_EDGE, GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_REPEAT,
};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::native_vol::{level_texel_off, physical_extent, twiddle3d, twiddle_extent};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::pvr::backend::texture_descriptor;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::{pvr_set_native_3d, ShcShader, PVR_NATIVE_3D_DEFAULT};

/* ---- the stand-in back end ---- */

/// What one draw's vertex stage carried.
#[derive(Clone, Copy)]
struct Seen {
    vs_tex: GlesTextureBind,
    num_vs_tex: u8,
    vs_uniforms: [u32; 32],
    vs: *const ShcShader,
}

// SAFETY: `vs` names the linked program's shader, read on the thread that
// made it while the context lives.
unsafe impl Send for Seen {}

static DRAWS: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn s_init() -> i32 {
    0
}
unsafe extern "C" fn s_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn s_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0; /* a clear */
    }
    let mut vs_uniforms = [0u32; 32];
    if !d.vs_uniform_cpu.is_null() {
        let n = (d.vs_uniform_dwords as usize).min(32);
        vs_uniforms[..n].copy_from_slice(core::slice::from_raw_parts(d.vs_uniform_cpu as *const u32, n));
    }
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).push(Seen {
        vs_tex: d.vs_textures[0],
        num_vs_tex: d.num_vs_textures,
        vs_uniforms,
        vs: d.vs,
    });
    0
}
unsafe extern "C" fn s_ok() -> i32 {
    0
}
unsafe extern "C" fn s_kick_id() -> u32 {
    1
}
unsafe extern "C" fn s_kick_pending(_id: u32) -> bool {
    false
}

static STAND_IN: YakoglBackend = {
    // SAFETY: a pointer, Options of fn pointers, bools and integers: all-zero
    // is null, None, false, 0 (a field another change adds needs no edit).
    let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
    b.name = c"pvr-vertex-tex3d".as_ptr() as *const c_char;
    b.init = Some(s_init);
    b.draw = Some(s_draw);
    b.flush = Some(s_ok);
    b.finish = Some(s_ok);
    b.kick_id = Some(s_kick_id);
    b.kick_pending = Some(s_kick_pending);
    b.heap_base = Some(s_heap_base);
    b.max_instance_divisor = 1;
    b
};

/// Pointer-valued device addresses: the test reads the copy through them.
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
    // SAFETY: OsalOps is Options of fn pointers; all-zero is None.
    let mut o: OsalOps = unsafe { core::mem::zeroed() };
    o.gpu_alloc = Some(o_gpu_alloc);
    o.gpu_free = Some(o_gpu_free);
    o.cache_flush = Some(o_cache);
    o.cache_invd = Some(o_cache);
    o
};

/// One test at a time: the back end, the OSAL, the GL core and the native-3D
/// switch are process-wide.
static SERIAL: Mutex<()> = Mutex::new(());

struct Ctx(*mut yakogl::gl::context::GlContext);

impl Drop for Ctx {
    fn drop(&mut self) {
        pvr_set_native_3d(PVR_NATIVE_3D_DEFAULT);
        // SAFETY: the context `start` made.
        unsafe { yakogl::gl::context::gl_context_destroy(self.0) };
    }
}

fn start() -> (std::sync::MutexGuard<'static, ()>, Ctx) {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    assert!(
        std::env::var_os("YAKOGL_PVR_NATIVE_3D").is_none(),
        "run without YAKOGL_PVR_NATIVE_3D: this test pins the default"
    );
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    pvr_set_native_3d(PVR_NATIVE_3D_DEFAULT);
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &STAND_IN;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        let ctx = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!ctx.is_null(), "context pool exhausted");
        ctx
    };
    (g, Ctx(ctx))
}

/* ---- the dEQP shape ---- */

const VS: &str = "#version 300 es\n\
                  in highp vec2 a_position;\n\
                  in highp vec3 a_texCoord;\n\
                  uniform highp sampler3D u_sampler;\n\
                  uniform highp float u_lod;\n\
                  out mediump vec4 v_color;\n\
                  void main()\n\
                  {\n\
                  \x20   gl_Position = vec4(a_position, 0.0, 1.0);\n\
                  \x20   v_color = textureLod(u_sampler, a_texCoord, u_lod);\n\
                  }\n";
const FS: &str = "#version 300 es\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\n\
                  in mediump vec4 v_color;\nvoid main() { dEQP_FragColor = v_color; }\n";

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

fn program() -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// Texel (x, y, z) of level `l`: no two texels of a volume are alike.
fn texel(l: u32, x: u32, y: u32, z: u32) -> [u8; 4] {
    [x as u8, y as u8, z as u8, 0x80 | l as u8]
}

fn levels_of(w: u32, h: u32, d: u32) -> u32 {
    32 - w.max(h).max(d).leading_zeros()
}

/// A `w x h x d` RGBA8 volume with its whole chain (glTexImage3D per level,
/// as glu::Texture3D::upload does).
fn volume(w: u32, h: u32, d: u32) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls; each level's data outlives its glTexImage3D.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_3D, t);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        for l in 0..levels_of(w, h, d) {
            let (lw, lh, ld) = twiddle_extent(w, h, d, l);
            let mut px = Vec::new();
            for z in 0..ld {
                for y in 0..lh {
                    for x in 0..lw {
                        px.extend_from_slice(&texel(l, x, y, z));
                    }
                }
            }
            glTexImage3D(
                GL_TEXTURE_3D,
                l as GLint,
                GL_RGBA8 as GLint,
                lw as GLsizei,
                lh as GLsizei,
                ld as GLsizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
        }
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    t
}

/// One indexed quad grid with the volume bound: wrap S/T/R, the filters and
/// `u_lod`, one glDrawElements. Returns the vertex-stage state of the draw.
fn cell(prog: GLuint, tex: GLuint, wrap: [GLenum; 3], min: GLenum, mag: GLenum, lod: f32) -> Seen {
    const POS: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
    const TC: [f32; 12] = [-0.3, -0.3, 1.5, 1.3, -0.3, 0.2, -0.3, 1.3, 0.8, 1.3, 1.3, 1.1];
    const IDX: [u16; 6] = [0, 1, 2, 1, 3, 2];
    let before = DRAWS.lock().unwrap_or_else(|e| e.into_inner()).len();
    // SAFETY: plain GL calls; the arrays outlive the draw.
    unsafe {
        glUseProgram(prog);
        glViewport(0, 0, 64, 64);
        let p = glGetAttribLocation(prog, c"a_position".as_ptr());
        let t = glGetAttribLocation(prog, c"a_texCoord".as_ptr());
        assert!(p >= 0 && t >= 0, "the case's attributes");
        glEnableVertexAttribArray(p as GLuint);
        glVertexAttribPointer(p as GLuint, 2, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(t as GLuint);
        glVertexAttribPointer(t as GLuint, 3, GL_FLOAT, 0, 0, TC.as_ptr() as *const c_void);
        glUniform1f(glGetUniformLocation(prog, c"u_lod".as_ptr()), lod);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_3D, tex);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_WRAP_S, wrap[0] as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_WRAP_T, wrap[1] as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_WRAP_R, wrap[2] as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, mag as GLint);
        glUniform1i(glGetUniformLocation(prog, c"u_sampler".as_ptr()), 0);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
        assert_eq!(glGetError(), GL_NO_ERROR, "the stand-in takes every draw");
        glFinish();
    }
    let all = DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(all.len(), before + 1, "one draw");
    all[before]
}

/* ---- reading the draw ---- */

/// The `smp` fields (dmn, lodm, chan) of every sample in the vertex code.
fn smps(vs: &ShcShader) -> Vec<(String, String, u32)> {
    let image: Vec<u8> = vs.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
    let name = |field: &str, v: u32| {
        yakogl::shaderc::online::powervr::isa_tables::ENUMS
            .iter()
            .find(|e| e.name == field)
            .and_then(|e| e.elems.iter().find(|(x, _)| *x == v))
            .map(|(_, n)| n.to_string())
            .unwrap_or_else(|| format!("?{v}"))
    };
    let (mut off, mut out) = (0usize, Vec::new());
    while off < image.len() {
        let g = decode_group(&image, off).expect("decodes");
        for (_, ph, r) in g.instrs() {
            if ops_for(r, ph).any(|o| o.name == "smp") {
                out.push((
                    name("dmn", r.get("dmn").unwrap_or(0)),
                    name("lodm", r.get("lodm").unwrap_or(0)),
                    r.get("chan").unwrap_or(0),
                ));
            }
        }
        off += g.total;
    }
    out
}

fn word(w: &[u32], at: usize) -> u64 {
    w[at] as u64 | (w[at + 1] as u64) << 32
}

/// texstate.xml: SAMPLER_WORD0's (minlod, maxlod, mipfilter, addrmode u, v,
/// w); IMAGE_WORD0's textype and API size less one; IMAGE_WORD1's levels and
/// depth less one.
struct Words {
    textype: u64,
    size: (u64, u64),
    levels: u64,
    depth: u64,
    sampler: (u64, u64, u64, u64, u64, u64),
}

fn words(w: &[u32]) -> Words {
    let (i0, i1, s) = (word(w, 0), word(w, 2), word(w, 8));
    Words {
        textype: i0 & 7,
        size: ((i0 >> 34) & 0x3fff, (i0 >> 48) & 0x3fff),
        levels: i1 & 0xf,
        depth: (i1 >> 4) & 0x7ff,
        sampler: ((s >> 13) & 0x3ff, (s >> 23) & 0x3ff, (s >> 40) & 1, (s >> 41) & 7, (s >> 44) & 7, (s >> 56) & 7),
    }
}

const TEXTYPE_3D: u64 = 2;
/// texstate.xml ADDRMODE: REPEAT 0, FLIP 1, CLAMP_TO_EDGE 2.
const WRAPS: [(GLenum, u8, u64); 3] = [
    (GL_REPEAT, GLES_WRAP_REPEAT, 0),
    (GL_MIRRORED_REPEAT, GLES_WRAP_MIRRORED_REPEAT, 1),
    (GL_CLAMP_TO_EDGE, GLES_WRAP_CLAMP_TO_EDGE, 2),
];
/// (min filter, bind's mip_filter, descriptor mipfilter bit, mipmapped).
const FILTERS: [(GLenum, u8, u64, bool); 4] = [
    (GL_NEAREST, 0, 0, false),
    (GL_LINEAR, 0, 0, false),
    (GL_NEAREST_MIPMAP_NEAREST, 1, 0, true),
    (GL_LINEAR_MIPMAP_LINEAR, 2, 1, true),
];
/// POT and NPOT (3x7x5 and 17x9x5 are dEQP's own sizes).
const SIZES: [(u32, u32, u32); 3] = [(8, 4, 4), (5, 3, 7), (17, 9, 5)];

/// The vertex stage takes the native volume: the record's bit 2, one `smp`
/// `dmn` 3d with a replaced level and four channels, the bind and the
/// descriptor words of the texture, for every size, wrap and filter.
#[test]
fn the_vertex_stage_samples_the_native_volume() {
    let (_g, _ctx) = start();
    let prog = program();
    for (w, h, d) in SIZES {
        let tex = volume(w, h, d);
        let n = levels_of(w, h, d);
        for (gs, bs, es) in WRAPS {
            for (gt, bt, et) in WRAPS {
                for (gr, br, er) in WRAPS {
                    for (min, bmip, dmip, mipped) in FILTERS {
                        let at = format!("{w}x{h}x{d} wrap {gs:#x} {gt:#x} {gr:#x} min {min:#x}");
                        let lod = 1.25;
                        let mag = if min == GL_NEAREST { GL_NEAREST } else { GL_LINEAR };
                        let s = cell(prog, tex, [gs, gt, gr], min, mag, lod);
                        // SAFETY: the linked program's vertex shader, live with the context.
                        let vs = unsafe { &*s.vs };
                        assert_eq!(vs.native_cube & 4, 4, "{at}: the vertex record says native 3D");
                        assert_eq!(smps(vs), [("3d".into(), "replace".into(), 4)], "{at}: one native 3D smp");
                        let names: Vec<_> = vs
                            .uniform_table()
                            .iter()
                            .map(|u| {
                                (
                                    u.dword_off,
                                    u.gl_type,
                                    unsafe { core::ffi::CStr::from_ptr(u.name.as_ptr()) }
                                        .to_string_lossy()
                                        .into_owned(),
                                )
                            })
                            .collect();
                        let lod_at = vs
                            .uniform_table()
                            .iter()
                            .find(|u| {
                                // SAFETY: the table's names are NUL-terminated.
                                unsafe { core::ffi::CStr::from_ptr(u.name.as_ptr()) }.to_bytes() == b"u_lod"
                            })
                            .unwrap_or_else(|| panic!("{at}: u_lod in {names:?}"))
                            .dword_off as usize;
                        assert_eq!(s.vs_uniforms[lod_at], lod.to_bits(), "{at}: u_lod reaches the block ({names:?})");
                        assert_eq!(s.num_vs_tex, 1, "{at}: one vertex-stage bind");
                        let t = s.vs_tex;
                        assert_eq!(t.type_, GLES_TEXTYPE_3D_TWIDDLED, "{at}: the twiddled volume, not the grid");
                        assert_eq!((t.wrap_s, t.wrap_t, t.wrap_r), (bs, bt, br), "{at}");
                        assert_eq!((t.mip_filter, t.linear_filter), (bmip, u8::from(mag == GL_LINEAR)), "{at}");
                        assert_eq!((t.width, t.height, u32::from(t.layers)), (w, h, d), "{at}: the API size");
                        let dw = words(&texture_descriptor(&t));
                        assert_eq!(dw.textype, TEXTYPE_3D, "{at}");
                        assert_eq!(dw.size, (u64::from(w - 1), u64::from(h - 1)), "{at}");
                        assert_eq!(dw.depth, u64::from(d - 1), "{at}");
                        assert_eq!((dw.sampler.3, dw.sampler.4, dw.sampler.5), (es, et, er), "{at}: addrmodes");
                        let want_levels = if mipped { u64::from(n) } else { 1 };
                        assert_eq!(dw.levels, want_levels, "{at}: level count");
                        assert_eq!(
                            (dw.sampler.0, dw.sampler.1, dw.sampler.2),
                            (0, (want_levels - 1) * 64, dmip),
                            "{at}: LOD range and mip filter"
                        );
                    }
                }
            }
        }
        // SAFETY: a name this test made.
        unsafe { glDeleteTextures(1, &tex) };
    }
}

/// The TPU's wrap of one normalised coordinate to a texel index of `n` on
/// one axis for a NEAREST look-up (u = coordinate * n, floored, then the
/// address mode), as GLES 3.0 section 3.8.6 defines it.
fn wrap_index(c: f32, n: i32, mode: GLenum) -> i32 {
    let i = (c * n as f32).floor() as i32;
    match mode {
        GL_REPEAT => i.rem_euclid(n),
        GL_CLAMP_TO_EDGE => i.clamp(0, n - 1),
        _ => {
            let m = i.rem_euclid(2 * n);
            if m < n {
                m
            } else {
                2 * n - 1 - m
            }
        }
    }
}

/// A CPU model of the nearest look-up over the copy the vertex bind points
/// at: at each level, for coordinates inside and outside [0, 1] on every
/// axis, the texel the wrap picks is, read through `twiddle3d` at the
/// level's offset in the twiddled copy, the texel the texture was uploaded
/// with. A copy laid out differently (the grid's, or levels at the wrong
/// offset) would return another texel.
#[test]
fn the_copy_the_vertex_bind_points_at_holds_the_texels_a_nearest_lookup_finds() {
    let (_g, _ctx) = start();
    let prog = program();
    for (w, h, d) in SIZES {
        let tex = volume(w, h, d);
        let n = levels_of(w, h, d);
        let s = cell(prog, tex, [GL_REPEAT; 3], GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST, 0.0);
        let t = s.vs_tex;
        assert_eq!(t.type_, GLES_TEXTYPE_3D_TWIDDLED);
        let phys = physical_extent(w, h, d);
        let total = level_texel_off(phys, n) as usize * 4;
        // SAFETY: the stand-in's device address is the copy's host pointer,
        // which holds the whole chain (`copy_bytes`).
        let copy = unsafe { core::slice::from_raw_parts(t.base_gpu as *const u8, total) };
        for mode in [GL_REPEAT, GL_MIRRORED_REPEAT, GL_CLAMP_TO_EDGE] {
            for l in 0..n {
                let ext = twiddle_extent(w, h, d, l);
                for c in [[-0.3f32, 1.5, 0.2], [0.1, 0.9, 1.3], [0.55, -1.2, 0.8], [1.9, 0.4, -0.6]] {
                    let ix = wrap_index(c[0], ext.0 as i32, mode) as u32;
                    let iy = wrap_index(c[1], ext.1 as i32, mode) as u32;
                    let iz = wrap_index(c[2], ext.2 as i32, mode) as u32;
                    let at = (level_texel_off(phys, l) + twiddle3d(ix, iy, iz, ext)) as usize * 4;
                    assert_eq!(
                        copy[at..at + 4],
                        texel(l, ix, iy, iz),
                        "{w}x{h}x{d} mode {mode:#x} level {l} coord {c:?} -> ({ix}, {iy}, {iz})"
                    );
                }
            }
        }
        // SAFETY: a name this test made.
        unsafe { glDeleteTextures(1, &tex) };
    }
}

/// The control: with `pvr_native_3d` off the same vertex shader is the grid
/// of slices -- a grid bind, no bit 2, two 2D `smp`, R clamped -- which is
/// the arm the AM62P's texture.vertex.3d cases failed on at df957890.
#[test]
fn with_the_switch_off_the_vertex_stage_samples_the_grid_of_slices() {
    let (_g, _ctx) = start();
    pvr_set_native_3d(0);
    let prog = program();
    let tex = volume(8, 4, 4);
    let s = cell(prog, tex, [GL_REPEAT; 3], GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR, 0.0);
    // SAFETY: the linked program's vertex shader, live with the context.
    let vs = unsafe { &*s.vs };
    assert_eq!(vs.native_cube & 4, 0, "no native 3D in the record");
    let sm = smps(vs);
    assert_eq!(sm.len(), 2, "two slices mixed");
    assert!(sm.iter().all(|f| f.0 == "2d"));
    assert_eq!(s.vs_tex.type_, GLES_TEXTYPE_3D, "the grid bind");
    let dw = words(&texture_descriptor(&s.vs_tex));
    assert_ne!(dw.textype, TEXTYPE_3D);
    assert_eq!(dw.sampler.5, 2, "R is clamped on the grid");
    // SAFETY: a name this test made.
    unsafe { glDeleteTextures(1, &tex) };
}
