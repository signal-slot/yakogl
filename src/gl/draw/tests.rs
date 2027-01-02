// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The tests of draw.rs: what they share; each topic is a file of tests/.

use super::*;
use crate::gl::{buffer::*, framebuffer::*, program::*, state::*, texture::*, vertex::*};
#[cfg(not(feature = "report-es2"))]
use crate::target_key::{gles_surf_target_key, shc_blend_key_is_mixed, shc_blend_key_mixed};
use crate::testutil::{CacheOp, MemEvent, RecordedDraw, TestGl, FILL, HEAP_DATA, HEAP_SHADER};
use std::vec::Vec;

use super::reset_for_tests as reset_draw_statics;

mod app_offsets;
mod attribute_conversion;
mod attribute_locations;
mod attributes;
mod blend_keys;
#[cfg(feature = "gpu-powervr")]
mod blend_variant_slots;
mod cache_maintenance;
mod clear_masks;
#[cfg(all(feature = "gpu-powervr", feature = "shaderc-online"))]
mod compiler_constants;
mod depth_stencil_identity;
mod enum_mapping;
mod error_paths;
mod fixed_function_record;
mod fixed_function_state;
mod front_facing;
mod incomplete_texture;
mod indices;
mod instanced;
mod no_cpu_view;
mod pending_clear;
mod program_align;
mod program_cache;
mod rendered_channel_order;
mod sampler_state_variants;
mod small_helpers;
mod target;
mod textures;
mod uniforms;
mod upstream_sync;
mod variant_blocks;
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
mod w128_swizzle;
mod wide128_variants;

struct Gl(TestGl);

impl Gl {
    fn new(w: u32, h: u32) -> Gl {
        let gl = TestGl::new(w, h);
        reset_draw_statics(true);
        Gl(gl)
    }
}

impl core::ops::Deref for Gl {
    type Target = TestGl;
    fn deref(&self) -> &TestGl {
        &self.0
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        reset_draw_statics(false); /* runs before the TestGl is dropped */
    }
}

/// An `isampler*` / `usampler*` reads the binding of its dimension:
/// the cube map, the 2D array, the 3D texture or the 2D texture of the
/// unit, as the float sampler of that dimension does (ES 3.0 2.11.9).
#[test]
fn an_integer_sampler_reads_the_binding_of_its_dimension() {
    for (t, want) in [
        (GL_INT_SAMPLER_2D, GL_SAMPLER_2D as u16),
        (GL_UNSIGNED_INT_SAMPLER_2D, GL_SAMPLER_2D as u16),
        (GL_INT_SAMPLER_3D, GL_SAMPLER_3D_T),
        (GL_UNSIGNED_INT_SAMPLER_3D, GL_SAMPLER_3D_T),
        (GL_INT_SAMPLER_CUBE, GL_SAMPLER_CUBE_T),
        (GL_UNSIGNED_INT_SAMPLER_CUBE, GL_SAMPLER_CUBE_T),
        (GL_INT_SAMPLER_2D_ARRAY, GL_SAMPLER_2D_ARRAY_T),
        (GL_UNSIGNED_INT_SAMPLER_2D_ARRAY, GL_SAMPLER_2D_ARRAY_T),
    ] {
        assert_eq!(binding_type(t as u16), want, "0x{t:x}");
    }
    /* the float ones are their own */
    for t in [GL_SAMPLER_2D as u16, GL_SAMPLER_CUBE_T, GL_SAMPLER_2D_ARRAY_SHADOW_T, GL_SAMPLER_3D_T] {
        assert_eq!(binding_type(t), t);
    }
}

/// Turns the attribute/index dump on for a scope (also when it panics).
struct AttribDump;

static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];

/// Does the linked vertex stage carry code of its own for the GL core to
/// upload? Not on the V3D: it compiles a program, not a stage, so its VS
/// record is reflection only (`usc_dw` 0, nothing uploaded, `vs_usc_gpu`
/// 0) and its three QPU programs travel in the FS record
/// (src/shaderc/online/v3d_abi.rs, `stage_shader` / `program_shader`).
const VS_HAS_OWN_CODE: bool = !cfg!(feature = "gpu-v3d");

/// passthrough.vert (a_pos @0 -> vi0, a_color @1 -> vi4) + uniform_color.frag,
/// current, with a_pos fed from the client array TRI and a_color disabled.
fn basic(gl: &Gl) -> GLuint {
    let prog = gl.program("passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
    }
    prog
}

/// vid.vert (pos @0, colour from gl_VertexID) + vcolor.frag, wired like
/// [`basic`]. The table carries this fragment shader's float
/// render-target variants (`replace@f16x4` and friends,
/// `tools/shaders/precompiled.list`'s `for es300/*.frag` rule), so a
/// draw whose frame target is a float one finds its variant instead of
/// the silent variant refusal ([`refused_tri`]) a starter-set shader
/// would hit.
fn float_target_pair(gl: &Gl) -> GLuint {
    let prog = gl.program("vid.vert", "vcolor.frag");
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
    }
    prog
}

fn one(gl: &Gl) -> RecordedDraw {
    let mut v = gl.draws();
    assert_eq!(v.len(), 1, "exactly one draw expected");
    v.pop().unwrap()
}

/// A triangle the draw path refuses: no GL error, nothing reaches the
/// backend. Returns how many refusals it counted. (The GPUs that blend
/// in fixed function ask for no variant, so nothing there refuses.)
#[cfg(feature = "gpu-powervr")]
fn refused_tri(gl: &Gl) -> u32 {
    let before = crate::backend::draws_refused();
    // SAFETY: the arrays the fixtures set up are statics.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl.error(), GL_NO_ERROR, "a refusal is no GL error");
    assert!(gl.draws().is_empty(), "nothing reached the backend");
    crate::backend::draws_refused().wrapping_sub(before)
}

/// The blend key a draw of the context's state now takes: the facts
/// `blend_key` takes as the build works them out.
fn current_blend_key(c: &GlContext) -> u32 {
    let mut d = GlesDraw::ZERO;
    resolve_targets(c, &mut d);
    blend_key(c, d.num_targets > 1, disabled_channels(c))
}

fn draw_tri(gl: &Gl) -> RecordedDraw {
    // SAFETY: the arrays the fixtures set up are statics.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    one(gl)
}

/// A buffer object holding `bytes`, left bound to `target`.
fn buffer_with(target: GLenum, bytes: &[u8]) -> GLuint {
    let mut b: GLuint = 0;
    // SAFETY: valid out pointer; `bytes` covers the size passed.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(target, b);
        glBufferData(target, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
    }
    b
}

/// A w x h RGBA8 TEXTURE_2D of zero texels, left bound to the active unit.
fn texture_rgba(w: i32, h: i32) -> GLuint {
    let mut t: GLuint = 0;
    let texels = std::vec![0u8; (w * h * 4) as usize];
    // SAFETY: valid out pointer; `texels` holds the image (rows of 4n bytes need no alignment).
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            w,
            h,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr() as *const c_void,
        );
    }
    t
}

/// Detach a texture from the storage it borrows before the context goes:
/// gl_context_destroy would free it (a known bug, see
/// egl::tests::destroying_the_context_leaves_the_images_storage_alone).
fn forget_external(gl: &Gl, t: GLuint) {
    let t = &mut gl.ctx().objs().textures[t as usize];
    assert!(t.external);
    t.mem = OsalGpuMem::ZERO;
}

/// A framebuffer with an 8x8 RGBA8 colour texture, left bound. Returns (fbo, texture).
fn fbo_8x8() -> (GLuint, GLuint) {
    let tex = texture_rgba(8, 8);
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    (fbo, tex)
}

/// Sample `tex` in a draw to the default framebuffer: its binding.
fn sampled(gl: &Gl, tex: GLuint) -> GlesTextureBind {
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, tex);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.draws().pop().expect("the draw").draw.textures[0]
}

fn renderbuffer_8x8(internalformat: GLenum) -> GLuint {
    let mut rb: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, internalformat, 8, 8);
    }
    rb
}

fn f32s(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|c| f32::from_ne_bytes(*c)).collect()
}

fn u16s(b: &[u8]) -> Vec<u16> {
    b.as_chunks::<2>().0.iter().map(|c| u16::from_ne_bytes(*c)).collect()
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|f| f.to_bits()).collect()
}

/// Sizes of the allocations made in the shader heap.
fn shader_allocs(ev: &[MemEvent]) -> Vec<usize> {
    ev.iter()
        .filter_map(|e| match e {
            MemEvent::Alloc { heap: HEAP_SHADER, size, .. } => Some(*size),
            _ => None,
        })
        .collect()
}

fn frees(ev: &[MemEvent]) -> Vec<u64> {
    ev.iter()
        .filter_map(|e| match e {
            MemEvent::Free { gpu } => Some(*gpu),
            _ => None,
        })
        .collect()
}

fn attrib(type_: GLenum, size: GLint, normalized: bool, integer: bool) -> GlVertexAttrib {
    GlVertexAttrib {
        enabled: true,
        buffer: 0,
        size,
        type_,
        normalized: normalized as GLboolean,
        stride: 0,
        offset: 0,
        divisor: 0,
        integer,
    }
}

/// attrib_component() of a float (non-integer) array, as the float it encodes.
fn comp(src: &[u8], type_: GLenum, normalized: bool) -> f32 {
    f32::from_bits(attrib_component(src, type_, normalized as GLboolean, false))
}

/// The in-process compiler as the back end for one test, put back after.
#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
struct OnlineBackEnd(*const crate::shaderc::ShcBackend);

/// A program of two sources through the GL, made current, its attribute
/// `p` fed the triangle.
#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
fn online_program(vs: &str, fs: &str) -> GLuint {
    use crate::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
    use std::ffi::CString;
    let (vs, fs) = (CString::new(vs).unwrap(), CString::new(fs).unwrap());
    // SAFETY: plain GL calls on handles this test owns; TRI is a static.
    unsafe {
        let sh = |kind: GLenum, t: &CString| {
            let s = glCreateShader(kind);
            let p: [*const core::ffi::c_char; 1] = [t.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            s
        };
        let p = glCreateProgram();
        glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
        glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
        let pos = glGetAttribLocation(p, c"p".as_ptr());
        assert!(pos >= 0);
        glVertexAttribPointer(pos as GLuint, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(pos as GLuint);
        p
    }
}

/// A 4x4 RGBA8 texture with its whole chain (three levels), bound to
/// `unit`, with these filters.
#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
fn mipmapped_texture(unit: GLuint, min: GLenum, mag: GLenum) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe { glActiveTexture(GL_TEXTURE0 + unit) };
    let t = texture_rgba(4, 4);
    // SAFETY: plain GL calls on the texture just bound.
    unsafe {
        glGenerateMipmap(GL_TEXTURE_2D);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, mag as GLint);
        glActiveTexture(GL_TEXTURE0);
    }
    t
}

#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
fn set_filters(t: GLuint, unit: GLuint, min: GLenum, mag: GLenum) {
    // SAFETY: plain GL calls.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + unit);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, mag as GLint);
        glActiveTexture(GL_TEXTURE0);
    }
}

/// The code a draw's stage runs, and the bytes at the USC address the
/// draw hands the backend (they must be that code).
#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
fn stage_code(gl: &Gl, d: &GlesDraw, fragment: bool) -> Vec<u32> {
    // SAFETY: the draw's shaders live in the program or its variant cache.
    let sh = unsafe { &*(if fragment { d.fs } else { d.vs }) };
    let gpu = if fragment { d.fs_usc_gpu } else { d.vs_usc_gpu };
    assert_eq!(gl.gpu_bytes(gpu, sh.usc_dw as usize * 4), dword_bytes(sh.usc_words()), "the uploaded code");
    sh.usc_words().to_vec()
}

/// The program's GPU cache row (the draw path's static state).
#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
fn prog_gpu(gl: &Gl, prog: GLuint) -> &'static ProgGpu {
    // SAFETY: single-threaded under the suite's guard; read between draws.
    unsafe { &STATE.get().pg[gl.ctx().group as usize][obj_index(prog)] }
}

/// basic() with a_pos in a float VBO: nothing needs the vertex range.
fn basic_vbo(gl: &Gl) -> GLuint {
    let prog = basic(gl);
    buffer_with(GL_ARRAY_BUFFER, dword_bytes(&TRI));
    // SAFETY: plain GL calls; the pointer is a buffer offset.
    unsafe {
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glBindBuffer(GL_ARRAY_BUFFER, 0);
    }
    prog
}

/// uv.vert + texture.frag, current, a_pos from TRI, a_uv constant.
fn textured(gl: &Gl) -> GLuint {
    let prog = gl.program("uv.vert", "texture.frag");
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
    }
    prog
}

/// An enabled array with divisor 2 on an index the program does not read: an instanced draw then takes the
/// per-instance CPU path (one draw per instance) for every per-instance array, divisor 1 included.
fn force_per_draw_instances() {
    // SAFETY: plain GL calls; COLOURS is a static.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(7, 4, GL_FLOAT, 0, 0, COLOURS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(7);
        glVertexAttribDivisor(7, 2);
    }
}

/// cube.vert (pos vec2 @0) + `fs`, current, fed from QUAD2.
/// The table's cube.frag with its record's `native_cube` cleared: a
/// program that samples the stacked image, as the online compiler's are
/// with `pvr_native_cube` off. Since native cube step C the table's own
/// row is native (the draw would bind the TPU copy), and these tests are
/// about the stacked binding.
fn stacked_cube_prog(gl: &Gl) -> GLuint {
    let p = es3_prog(gl, "cube.frag");
    gl.ctx().objs().programs[obj_index(p)].rfs.native_cube = 0;
    p
}

/// cube.vert + `fs`, current, fed from QUAD2. Both shaders are
/// `#version 300 es`. A build that reports ES 2.0 and compiles online
/// refuses them at line 1 ("GLSL ES 3.00 source; this build reports
/// OpenGL ES 2.0", pinned by
/// `shaderc::online::pp::tests::es300_is_preprocessed_unless_the_build_reports_es2`),
/// so the tests that draw with them are ignored there, by name and
/// reason. The offline table takes the text whatever the build reports,
/// so a table build runs them.
fn es3_prog(gl: &Gl, fs: &str) -> GLuint {
    let prog = gl.program("cube.vert", fs);
    // SAFETY: plain GL calls; QUAD2 is a static.
    unsafe {
        glUseProgram(prog);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, QUAD2.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
    }
    prog
}

fn bind_new_tex(target: GLenum) -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
    }
    t
}

fn draw_strip(gl: &Gl) -> RecordedDraw {
    // SAFETY: the arrays the fixtures set up are statics.
    unsafe { glDrawArrays(GL_TRIANGLE_STRIP, 0, 4) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    one(gl)
}

/// Bind a framebuffer with one renderbuffer per internal format on
/// attachment 0.. (0 skips the attachment) and select the draw buffers.
#[cfg(not(feature = "report-es2"))]
fn mixed_fbo(gl: &Gl, fmts: &[GLenum], bufs: &[GLenum]) {
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    }
    for (i, f) in fmts.iter().enumerate() {
        if *f == 0 {
            continue;
        }
        let mut rb: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *f, 8, 8);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as GLenum, GL_RENDERBUFFER, rb);
        }
    }
    // SAFETY: `bufs` draw buffers.
    unsafe { glDrawBuffers(bufs.len() as i32, bufs.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
}

impl AttribDump {
    fn on() -> AttribDump {
        // SAFETY: tests are serialised by the TestGl the caller holds.
        unsafe { gl_debug_set_attrib_dump(1) };
        AttribDump
    }
}

impl Drop for AttribDump {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { gl_debug_set_attrib_dump(0) };
    }
}

#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
impl OnlineBackEnd {
    fn install() -> OnlineBackEnd {
        // SAFETY: the suite's guard serialises tests; restored on drop.
        let old = OnlineBackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        old
    }
}

#[cfg(all(feature = "shaderc-online", not(feature = "gpu-v3d")))]
impl Drop for OnlineBackEnd {
    fn drop(&mut self) {
        // SAFETY: restoring what was saved, under the suite's guard.
        unsafe { crate::shaderc::g_shaderc = self.0 };
    }
}

static COLOURS: [f32; 12] = [1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0];

static QUAD2: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
