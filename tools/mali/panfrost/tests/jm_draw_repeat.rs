// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A glDrawElements or glDrawArrays that is the last one again (src/gl/draw_repeat.rs)
//! leaves in the GPU's memory what the same draw leaves when it is built:
//! one list of GL calls is run in two processes over the G31 mock, one of
//! which builds every draw, and every page of every buffer is compared at
//! the end of each step. The list changes each thing that a draw is made of
//! between two draws, and says whether the draw after the change is a
//! repeated one.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_draw_repeat`, with and
//! without `--features report-es2`

use std::ffi::{c_void, CString};
use std::fmt::Write as _;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::{draw_repeats, glDrawArrays, glDrawElements, incomplete_texture_draws, DRAW_STATE};
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::vertex::*;
use yakogl_mali_panfrost::mock_g31;

/// Which of the two runs a process is: `1` repeats draws, `0` builds them.
const RUN: &str = "JM_DRAW_REPEAT_RUN";

const VS: &str = "attribute vec4 p;\nattribute vec4 a;\nuniform vec4 off;\nuniform float scale[2];\n\
                  varying vec4 v;\nvoid main() { gl_Position = p * scale[1] + off; v = a; }\n";
const FS: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\n\
                  void main() { gl_FragColor = v * tint; }\n";
const FS_OTHER: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\n\
                        void main() { gl_FragColor = v * tint + v.yxwz; }\n";
/// A fragment shader that reads no varying.
const FS_PLAIN: &str = "precision highp float;\nuniform vec4 tint;\nvoid main() { gl_FragColor = tint; }\n";
/// gl_DepthRange, which every draw writes into the program's uniforms.
const FS_RANGE: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\n\
                        void main() { gl_FragColor = v * tint * gl_DepthRange.far; }\n";
/// gl_FragCoord, whose push words are made for each draw.
const FS_COORD: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\n\
                        void main() { gl_FragColor = v * tint + gl_FragCoord; }\n";
const VS_POINT: &str = "attribute vec4 p;\nattribute vec4 a;\nuniform vec4 off;\nuniform float scale[2];\n\
    varying vec4 v;\nvoid main() { gl_Position = p * scale[1] + off; gl_PointSize = p.x; v = a; }\n";

/// A pair whose link moves fragment uniforms into the vertex shader, beside
/// its own (tools/mali/testdata/v7/pairs/moved_beside_uniforms).
const VS_MOVED: &str = "attribute highp vec4 p;\nattribute highp vec4 a;\nuniform highp mat4 u_mvp;\n\
    uniform highp float u_bias;\nvarying highp vec4 v_color;\nvarying highp vec2 v_pos;\n\
    void main (void)\n{\n    gl_Position = u_mvp * p;\n    v_color = a + u_bias;\n    v_pos = p.xy;\n}\n";
const FS_MOVED: &str = "precision highp float;\nvarying highp vec4 v_color;\nvarying highp vec2 v_pos;\n\
    uniform highp vec3 u_unmoved;\nuniform highp vec4 u_scale;\nuniform highp float u_add[3];\n\
    void main (void)\n{\n    gl_FragColor = vec4(v_color.xyz * u_scale.xyz + u_unmoved * fract(v_pos.x), \
    v_pos.y + u_add[1]);\n}\n";
const FS_TEXTURE: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\nuniform sampler2D t;\n\
                          void main() { gl_FragColor = texture2D(t, v.xy) * tint; }\n";

/// The setter of a uniform type, and how many values one of the type takes.
#[derive(Clone, Copy)]
enum Set {
    F(unsafe extern "C" fn(i32, i32, *const f32), usize),
    I(unsafe extern "C" fn(i32, i32, *const i32), usize),
    #[cfg(not(feature = "report-es2"))]
    U(unsafe extern "C" fn(i32, i32, *const u32), usize),
    M(unsafe extern "C" fn(i32, i32, u8, *const f32), usize),
}

/// Every uniform type but the samplers: its name, a float of a `$` of the
/// type that every column and the first and last row reach, its setter.
const TYPES: &[(&str, &str, Set)] = &[
    ("float", "$", Set::F(glUniform1fv, 1)),
    ("vec2", "($.x - $.y * 3.0)", Set::F(glUniform2fv, 2)),
    ("vec3", "($.x - $.y * $.z)", Set::F(glUniform3fv, 3)),
    ("vec4", "($.x * $.y - $.z * $.w)", Set::F(glUniform4fv, 4)),
    ("int", "float($)", Set::I(glUniform1iv, 1)),
    ("ivec2", "float($.x - $.y * 3)", Set::I(glUniform2iv, 2)),
    ("ivec3", "float($.x - $.y * $.z)", Set::I(glUniform3iv, 3)),
    ("ivec4", "float($.x * $.y - $.z * $.w)", Set::I(glUniform4iv, 4)),
    ("bool", "float($)", Set::I(glUniform1iv, 1)),
    ("bvec2", "(float($.x) - float($.y) * 3.0)", Set::I(glUniform2iv, 2)),
    ("bvec3", "(float($.x) - float($.z) * 3.0)", Set::I(glUniform3iv, 3)),
    ("bvec4", "(float($.x) - float($.w) * 3.0)", Set::I(glUniform4iv, 4)),
    ("mat2", "($[0].x - $[1].y * 3.0)", Set::M(glUniformMatrix2fv, 4)),
    ("mat3", "($[0].x - $[1].y * $[2].z)", Set::M(glUniformMatrix3fv, 9)),
    ("mat4", "($[0].x * $[1].y - $[2].z * $[3].w)", Set::M(glUniformMatrix4fv, 16)),
];
#[cfg(not(feature = "report-es2"))]
const TYPES_ES3: &[(&str, &str, Set)] = &[
    ("uint", "float($)", Set::U(glUniform1uiv, 1)),
    ("uvec2", "float($.x + $.y * 3u)", Set::U(glUniform2uiv, 2)),
    ("uvec3", "float($.x + $.y * $.z)", Set::U(glUniform3uiv, 3)),
    ("uvec4", "float($.x * $.y + $.z * $.w)", Set::U(glUniform4uiv, 4)),
    ("mat2x3", "($[0].x - $[1].z * 3.0)", Set::M(glUniformMatrix2x3fv, 6)),
    ("mat3x2", "($[0].x - $[1].y * $[2].y)", Set::M(glUniformMatrix3x2fv, 6)),
    ("mat2x4", "($[0].x - $[1].w * 3.0)", Set::M(glUniformMatrix2x4fv, 8)),
    ("mat4x2", "($[0].x * $[1].y - $[2].x * $[3].y)", Set::M(glUniformMatrix4x2fv, 8)),
    ("mat3x4", "($[0].x - $[1].y * $[2].w)", Set::M(glUniformMatrix3x4fv, 12)),
    ("mat4x3", "($[0].x * $[1].y - $[2].z * $[3].z)", Set::M(glUniformMatrix4x3fv, 12)),
];

/// The bytes of every buffer, as a line a page that is not zero.
fn memory() -> String {
    mock_g31::with(|m| {
        let mut out =
            format!("{} kicks, {} draws of an incomplete texture\n", m.kicks.len(), incomplete_texture_draws());
        for (gpu, bytes, _) in &m.bufs {
            for (k, page) in bytes.chunks(4096).enumerate() {
                let words = page.as_chunks::<8>().0.iter().map(|w| u64::from_le_bytes(*w));
                let h = words.fold(0u64, |h, w| (h.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95));
                if h != 0 {
                    writeln!(out, "{:#x} {h:016x}", gpu + 4096 * k as u64).unwrap();
                }
            }
        }
        out
    })
}

/// A run of the list.
struct Run {
    repeats: bool,
    /// The draw of a step: glDrawElements' or glDrawArrays'.
    plain: unsafe fn(),
    out: String,
    /// The fields of `DRAW_STATE` a step changed.
    changed: Vec<&'static str>,
    /// Those a step gave a value with which a draw leaves nothing.
    gone: Vec<&'static str>,
}

/// What the draw after a change is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Then {
    /// The last draw again.
    Repeated,
    /// Built, and the one after it is a repeated one.
    Built,
    /// Built, and so is every one after it.
    Always,
}
use Then::*;

/// The vertices one after another, from the third on.
unsafe fn sequence() {
    glDrawArrays(GL_TRIANGLES, 2, 6);
}

unsafe fn elements() {
    glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, null());
}

impl Run {
    fn indexed(&self) -> bool {
        std::ptr::fn_addr_eq(self.plain, elements as unsafe fn())
    }

    /// How many draws `f` repeated.
    fn repeated(&mut self, f: impl FnOnce()) -> u32 {
        draw_repeats(self.repeats);
        f();
        draw_repeats(self.repeats)
    }

    /// A step: two draws, `set`, two draws, in one frame but for what `set`
    /// ends.
    fn step(&mut self, name: &str, then: Then, set: impl FnOnce()) {
        self.step_of(name, then, set, self.plain);
    }

    fn step_of(&mut self, name: &str, then: Then, set: impl FnOnce(), draw: unsafe fn()) {
        self.step_from(name, then, self.plain, set, draw);
    }

    /// The same, the two draws before `set` being `first`'s.
    fn step_from(&mut self, name: &str, then: Then, first: unsafe fn(), set: impl FnOnce(), draw: unsafe fn()) {
        // SAFETY: GL's calls on the current context.
        unsafe {
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            first();
            first();
            assert_eq!(glGetError(), GL_NO_ERROR, "before {name}");
            set();
            self.two(name, then, draw);
            glFlush();
            writeln!(self.out, "== {name}: error {:#x}\n{}", glGetError(), memory()).unwrap();
        }
    }

    /// Two draws, and which of them are repeated.
    unsafe fn two(&mut self, name: &str, then: Then, draw: unsafe fn()) {
        let n = [self.repeated(|| draw()), self.repeated(|| draw())];
        let expected = match then {
            _ if !self.repeats => [0, 0],
            Repeated => [1, 1],
            Built => [0, 1],
            Always => [0, 0],
        };
        assert_eq!(n, expected, "{name}: the draws repeated after it");
    }

    /// A step whose draws leave nothing after `set`, and are seen again after
    /// `back`: two draws, `set`, two, `back`, two, in one frame. `fields` are
    /// the state that `set` gives a value with which a draw leaves nothing,
    /// by which the step is named when `name` is empty.
    fn gone(
        &mut self,
        fields: &[&'static str],
        name: &str,
        then: [Then; 2],
        set: impl FnOnce(),
        draw: unsafe fn(),
        back: impl FnOnce(),
    ) {
        self.gone.extend(fields);
        let name = format!("{}{name} leaves nothing", fields.join(" "));
        // SAFETY: GL's calls on the current context.
        unsafe {
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            (self.plain)();
            (self.plain)();
            assert_eq!(glGetError(), GL_NO_ERROR, "before {name}");
            set();
            self.two(&name, then[0], draw);
            let error = glGetError();
            writeln!(self.out, "== {name}, before it is seen again: error {error:#x}\n{}", memory()).unwrap();
            back();
            while glGetError() != GL_NO_ERROR {}
            self.two(&format!("{name}, then is seen again"), then[1], self.plain);
            glFlush();
            writeln!(self.out, "== {name}: error {:#x}\n{}", glGetError(), memory()).unwrap();
        }
    }

    /// A step that changes `fields` of the state, which a draw is built for.
    fn state(&mut self, fields: &[&'static str], set: impl FnOnce()) {
        self.changed.extend(fields);
        self.step(&fields.join(" "), Built, set);
    }
}

unsafe fn program(vs: &str, fs: &str) -> u32 {
    try_program(vs, fs).unwrap()
}

/// A program in use, or why it does not link.
unsafe fn try_program(vs: &str, fs: &str) -> Result<u32, String> {
    let p = glCreateProgram();
    for (kind, text) in [(GL_VERTEX_SHADER, vs), (GL_FRAGMENT_SHADER, fs)] {
        let s = glCreateShader(kind);
        let text = CString::new(text).unwrap();
        glShaderSource(s, 1, &text.as_ptr(), null());
        glCompileShader(s);
        glAttachShader(p, s);
    }
    glBindAttribLocation(p, 0, c"p".as_ptr());
    glBindAttribLocation(p, 1, c"a".as_ptr());
    try_link(p).map(|()| p)
}

/// `p` linked, in use, its uniforms set.
unsafe fn link(p: u32) {
    try_link(p).unwrap();
}

unsafe fn try_link(p: u32) -> Result<(), String> {
    glLinkProgram(p);
    let mut ok = 0;
    glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
    if ok != 1 {
        let (mut n, mut log) = (0, [0u8; 512]);
        glGetProgramInfoLog(p, 512, &mut n, log.as_mut_ptr().cast());
        return Err(String::from_utf8_lossy(&log[..n as usize]).into_owned());
    }
    glUseProgram(p);
    uniforms(p, 0.5);
    Ok(())
}

unsafe fn uniforms(p: u32, v: f32) {
    let at = |name: &std::ffi::CStr| glGetUniformLocation(p, name.as_ptr());
    glUniform4f(at(c"off"), v, 0.25, 0.0, 1.0);
    glUniform1fv(at(c"scale[0]"), 2, [3.0f32, 5.0].as_ptr());
    glUniform4f(at(c"tint"), 0.125, 0.375, v, 0.875);
}

fn data<T>(v: &[T]) -> (isize, *const c_void) {
    (std::mem::size_of_val(v) as isize, v.as_ptr().cast())
}

unsafe fn buffer<T>(target: u32, v: &[T]) -> u32 {
    let mut b = 0;
    glGenBuffers(1, &mut b);
    glBindBuffer(target, b);
    let (n, p) = data(v);
    glBufferData(target, n, p, GL_STATIC_DRAW);
    b
}

unsafe fn arrays(at: usize) {
    for l in 0..2 {
        glEnableVertexAttribArray(l);
        glVertexAttribPointer(l, 4, GL_FLOAT, 0, 32, (at + 16 * l as usize) as *const c_void);
    }
}

fn numbers(first: f32) -> Vec<f32> {
    (0..256).map(|k| first + k as f32).collect()
}

const INDICES: [u16; 24] = [0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7, 9, 8, 7, 1, 2, 3, 0, 1, 2, 3, 4, 5];

/// A context, not yet current, of `share`'s group unless that is null, and
/// its surface.
unsafe fn context(version: i32, share: *mut c_void) -> (*mut c_void, *mut c_void) {
    let dpy = eglGetDisplay(null_mut());
    assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
    let attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
    let (mut cfg, mut n) = (null_mut(), 0);
    assert!(eglChooseConfig(dpy, attribs.as_ptr(), &mut cfg, 1, &mut n) == 1 && n == 1);
    let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
    let ctx = eglCreateContext(dpy, cfg, share, [EGL_CONTEXT_CLIENT_VERSION, version, EGL_NONE].as_ptr());
    (ctx, surf)
}

unsafe fn current((ctx, surf): (*mut c_void, *mut c_void)) {
    assert_eq!(eglMakeCurrent(eglGetDisplay(null_mut()), surf, surf, ctx), 1);
}

/// A framebuffer of colour, depth and stencil, bound.
unsafe fn framebuffer() -> u32 {
    let (mut fbo, mut rb) = (0, [0; 2]);
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glGenRenderbuffers(2, rb.as_mut_ptr());
    for (r, format) in rb.into_iter().zip([GL_RGBA8, GL_DEPTH24_STENCIL8_OES]) {
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
    }
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb[0]);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb[1]);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb[1]);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    glViewport(0, 0, 64, 64);
    fbo
}

/// An EGLImage of a native pixmap `w` by `w`, in the memory of a renderbuffer
/// made for it.
#[cfg(not(feature = "report-es2"))]
unsafe fn pixmap(w: u32) -> *mut c_void {
    let mut r = 0;
    glGenRenderbuffers(1, &mut r);
    glBindRenderbuffer(GL_RENDERBUFFER, r);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w as i32, w as i32);
    let phys = mock_g31::with(|m| m.bufs.last().expect("the storage just made").0);
    let mut native =
        GlesNativeWindow { phys, width: w, height: w, stride_bytes: 4 * w, format: GLES_NATIVE_FORMAT_RGBA8888 };
    let of = (&raw mut native).cast();
    let img = eglCreateImageKHR(eglGetDisplay(null_mut()), null_mut(), EGL_NATIVE_PIXMAP_KHR as _, of, null());
    assert!(!img.is_null());
    img
}

/// The program, the arrays, the indices and the framebuffer of every step.
unsafe fn scene() -> [u32; 4] {
    let fbo = framebuffer();
    let p = program(VS, FS);
    let vbo = buffer(GL_ARRAY_BUFFER, &numbers(100.0));
    let ibo = buffer(GL_ELEMENT_ARRAY_BUFFER, &INDICES);
    arrays(0);
    [p, vbo, ibo, fbo]
}

/// Every field of the state that a draw is made of.
unsafe fn state_steps(r: &mut Run, [p, vbo, ibo, fbo]: [u32; 4]) {
    r.state(&["viewport"], || glViewport(1, 2, 60, 50));
    r.state(&["depth_range"], || glDepthRangef(0.25, 0.75));
    r.state(&["depth_test"], || glEnable(GL_DEPTH_TEST));
    r.state(&["depth_func"], || glDepthFunc(GL_GEQUAL));
    r.state(&["depth_mask"], || glDepthMask(0));
    glDepthMask(1);
    r.state(&["blend"], || glEnable(GL_BLEND));
    r.state(&["blend_src"], || glBlendFuncSeparate(GL_SRC_ALPHA, GL_ZERO, GL_ONE, GL_ZERO));
    r.state(&["blend_dst"], || glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE, GL_ONE, GL_ZERO));
    r.state(&["blend_src_a"], || glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE, GL_DST_ALPHA, GL_ZERO));
    r.state(&["blend_dst_a"], || glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE, GL_DST_ALPHA, GL_ONE));
    r.state(&["blend_eq"], || glBlendEquationSeparate(GL_FUNC_SUBTRACT, GL_FUNC_ADD));
    r.state(&["blend_eq_a"], || glBlendEquationSeparate(GL_FUNC_SUBTRACT, GL_FUNC_REVERSE_SUBTRACT));
    glBlendFunc(GL_CONSTANT_COLOR, GL_ONE);
    r.state(&["blend_color"], || glBlendColor(0.5, 0.25, 0.75, 1.0));
    r.state(&["blend_color"], || glBlendColor(0.5, 0.25, 0.75, 0.0));
    glDisable(GL_BLEND);
    r.state(&["cull_face"], || glEnable(GL_CULL_FACE));
    r.state(&["cull_mode"], || glCullFace(GL_FRONT));
    r.state(&["front_face"], || glFrontFace(GL_CW));
    r.state(&["scissor_test"], || glEnable(GL_SCISSOR_TEST));
    r.state(&["scissor"], || glScissor(3, 4, 40, 41));
    glDisable(GL_SCISSOR_TEST);
    r.state(&["stencil_test"], || glEnable(GL_STENCIL_TEST));
    for (face, names) in [
        (
            GL_FRONT,
            ["stencil_func", "stencil_ref", "stencil_mask", "stencil_sfail", "stencil_dpfail", "stencil_dppass"],
        ),
        (
            GL_BACK,
            [
                "stencil_back_func",
                "stencil_back_ref",
                "stencil_back_mask",
                "stencil_back_sfail",
                "stencil_back_dpfail",
                "stencil_back_dppass",
            ],
        ),
    ] {
        r.state(&names[0..1], || glStencilFuncSeparate(face, GL_LESS, 0, 0xffff_ffff));
        r.state(&names[1..2], || glStencilFuncSeparate(face, GL_LESS, 7, 0xffff_ffff));
        r.state(&names[2..3], || glStencilFuncSeparate(face, GL_LESS, 7, 0x3f));
        r.state(&names[3..4], || glStencilOpSeparate(face, GL_INCR, GL_KEEP, GL_KEEP));
        r.state(&names[4..5], || glStencilOpSeparate(face, GL_INCR, GL_DECR, GL_KEEP));
        r.state(&names[5..6], || glStencilOpSeparate(face, GL_INCR, GL_DECR, GL_INVERT));
    }
    r.state(&["stencil_writemask"], || glStencilMaskSeparate(GL_FRONT, 0x0f));
    r.state(&["stencil_back_writemask"], || glStencilMaskSeparate(GL_BACK, 0xf0));
    glStencilMask(0xff);
    glDisable(GL_STENCIL_TEST);
    r.state(&["color_writemask"], || glColorMask(1, 0, 1, 1));
    r.state(&["color_writemask"], || glColorMask(0, 0, 0, 0));
    glColorMask(1, 1, 1, 1);
    r.state(&["line_width"], || glLineWidth(2.0));
    r.state(&["polygon_offset_fill"], || glEnable(GL_POLYGON_OFFSET_FILL));
    r.state(&["polygon_offset_factor"], || glPolygonOffset(1.5, 0.0));
    r.state(&["polygon_offset_units"], || glPolygonOffset(1.5, 2.5));
    r.state(&["sample_alpha_to_coverage"], || glEnable(GL_SAMPLE_ALPHA_TO_COVERAGE));
    glDisable(GL_SAMPLE_ALPHA_TO_COVERAGE);
    r.state(&["sample_coverage"], || glEnable(GL_SAMPLE_COVERAGE));
    r.state(&["sample_coverage_value"], || glSampleCoverage(0.5, 0));
    r.state(&["sample_coverage_invert"], || glSampleCoverage(0.5, 1));
    glDisable(GL_SAMPLE_COVERAGE);
    r.state(&["cur_program"], || _ = program(VS, FS_OTHER));
    glUseProgram(p);
    r.state(&["bound_framebuffer"], || _ = framebuffer());
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    #[cfg(not(feature = "report-es2"))]
    {
        r.changed.extend(["primitive_restart", "rasterizer_discard"]);
        /* which only indices have */
        let restart = if r.indexed() { Always } else { Built };
        r.step("primitive restart", restart, || glEnable(GL_PRIMITIVE_RESTART_FIXED_INDEX));
        glDisable(GL_PRIMITIVE_RESTART_FIXED_INDEX);
        r.step("rasterizer discard", Always, || glEnable(GL_RASTERIZER_DISCARD));
        glDisable(GL_RASTERIZER_DISCARD);
    }
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
}

/// Draws that leave nothing in the target, each between draws that do: what
/// is recorded of the last visible one is not theirs to repeat, nor is it
/// again once they are seen.
unsafe fn gone_steps(r: &mut Run, [p, vbo, ibo, fbo]: [u32; 4]) {
    const SEEN: Then = Built;
    let plain = r.plain;
    /* no pixel: the back end records no job */
    for (name, [x, y, w, h]) in [
        (" beside the target", [64, 0, 8, 8]),
        (" below it", [0, -8, 8, 8]),
        (" of no width", [0, 0, 0, 64]),
        (" of no height", [0, 0, 64, 0]),
    ] {
        let set = || glViewport(x, y, w, h);
        r.gone(&["viewport"], name, [Always, SEEN], set, plain, || glViewport(0, 0, 64, 64));
        let set = || {
            glEnable(GL_SCISSOR_TEST);
            glScissor(x, y, w, h);
        };
        r.gone(&["scissor_test", "scissor"], name, [Always, SEEN], set, plain, || glDisable(GL_SCISSOR_TEST));
    }
    r.gone(
        &["viewport", "scissor"],
        " that do not meet",
        [Always, SEEN],
        || {
            glViewport(0, 0, 8, 8);
            glEnable(GL_SCISSOR_TEST);
            glScissor(32, 32, 8, 8);
        },
        plain,
        || {
            glViewport(0, 0, 64, 64);
            glDisable(GL_SCISSOR_TEST);
        },
    );
    /* no polygon, no fragment: the GL core records nothing */
    let cull = || {
        glEnable(GL_CULL_FACE);
        glCullFace(GL_FRONT_AND_BACK);
    };
    let uncull = || {
        glDisable(GL_CULL_FACE);
        glCullFace(GL_BACK);
    };
    r.gone(&["cull_face", "cull_mode"], "", [Always, SEEN], cull, plain, uncull);
    /* a clear that such a draw brings to the back end, the draw another call's */
    unsafe fn triangle() {
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    let clear_and_cull = || {
        glClear(GL_COLOR_BUFFER_BIT);
        cull();
    };
    r.gone(&[], "glDrawArrays with a clear before it", [Always, SEEN], clear_and_cull, triangle, uncull);
    /* drawn, and every fragment or its value dropped: a job as any */
    let depth = || {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_NEVER);
    };
    r.gone(&["depth_test", "depth_func"], "", [Built, SEEN], depth, plain, || {
        glDisable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
    });
    for (face, name) in [(GL_FRONT, "stencil_func"), (GL_BACK, "stencil_back_func")] {
        let set = || {
            glEnable(GL_STENCIL_TEST);
            glStencilFuncSeparate(face, GL_NEVER, 0, 0xff);
        };
        r.gone(&["stencil_test", name], "", [Built, SEEN], set, plain, || {
            glDisable(GL_STENCIL_TEST);
            glStencilFuncSeparate(face, GL_ALWAYS, 0, 0xff);
        });
    }
    let masks = |on: u8| {
        glColorMask(on, on, on, on);
        glDepthMask(on);
        glStencilMask(0xff * u32::from(on));
    };
    let fields = ["color_writemask", "depth_mask", "stencil_writemask", "stencil_back_writemask"];
    r.gone(&fields, "", [Built, SEEN], || masks(0), plain, || masks(1));
    let blend = || {
        glEnable(GL_BLEND);
        glBlendFuncSeparate(GL_ZERO, GL_ONE, GL_ZERO, GL_ONE);
    };
    let fields = ["blend", "blend_src", "blend_dst", "blend_src_a", "blend_dst_a"];
    r.gone(&fields, "", [Built, SEEN], blend, plain, || {
        glDisable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ZERO);
    });
    for (value, invert) in [(0.0, 0), (1.0, 1)] {
        let set = || {
            glEnable(GL_SAMPLE_COVERAGE);
            glSampleCoverage(value, invert);
        };
        let fields = ["sample_coverage", "sample_coverage_value", "sample_coverage_invert"];
        r.gone(&fields, &format!(" {value}"), [Built, SEEN], set, plain, || {
            glDisable(GL_SAMPLE_COVERAGE);
            glSampleCoverage(1.0, 0);
        });
    }
    /* no program, a program that did not link, no whole framebuffer */
    r.gone(&["cur_program"], " 0", [Always, SEEN], || glUseProgram(0), plain, || glUseProgram(p));
    let q = program(VS, FS);
    let mut shaders = [0; 2];
    glGetAttachedShaders(q, 2, null_mut(), shaders.as_mut_ptr());
    let unlink = || {
        glDetachShader(q, shaders[0]);
        glLinkProgram(q);
    };
    r.gone(&["cur_program"], " not linked again", [Always, SEEN], unlink, plain, || glUseProgram(p));
    glDeleteProgram(q);
    for size in [None, Some(0)] {
        let set = || {
            framebuffer();
            let mut rb = 0;
            if let Some(n) = size {
                glGenRenderbuffers(1, &mut rb);
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, n, n);
            }
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, 0);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, 0);
            assert_ne!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        };
        let back = || glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        r.gone(&["bound_framebuffer"], &format!(" of {size:?}"), [Always, SEEN], set, plain, back);
    }
    #[cfg(not(feature = "report-es2"))]
    {
        let set = || glEnable(GL_RASTERIZER_DISCARD);
        r.gone(&["rasterizer_discard"], "", [Always, SEEN], set, plain, || glDisable(GL_RASTERIZER_DISCARD));
        unsafe fn no_instance() {
            yakogl::gl::draw::glDrawElementsInstanced(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, null(), 0);
        }
        unsafe fn no_instance_in_turn() {
            yakogl::gl::draw::glDrawArraysInstanced(GL_TRIANGLES, 2, 6, 0);
        }
        let draw = if r.indexed() { no_instance as unsafe fn() } else { no_instance_in_turn };
        r.gone(&[], "no instance", [Always, Repeated], || (), draw, || ());
    }
    /* the call's own: what never was a draw leaves the last one the last */
    if r.indexed() {
        unsafe fn no_index() {
            glDrawElements(GL_TRIANGLES, 0, GL_UNSIGNED_SHORT, null());
        }
        r.gone(&[], "no index", [Always, SEEN], || (), no_index, || ());
        unsafe fn negative() {
            glDrawElements(GL_TRIANGLES, -1, GL_UNSIGNED_SHORT, null());
        }
        r.gone(&[], "a negative count", [Always, Repeated], || (), negative, || ());
        unsafe fn no_mode() {
            glDrawElements(0x77, 6, GL_UNSIGNED_SHORT, null());
        }
        r.gone(&[], "no primitive", [Always, Repeated], || (), no_mode, || ());
        unsafe fn no_type() {
            glDrawElements(GL_TRIANGLES, 6, GL_FLOAT, null());
        }
        r.gone(&[], "no index type", [Always, Repeated], || (), no_type, || ());
        unsafe fn past() {
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, 4096 as *const c_void);
        }
        r.gone(&[], "indices past the buffer", [Always, SEEN], || (), past, || ());
        /* one array, two indices: a line, a triangle short of a vertex */
        unsafe fn short() {
            glDrawElements(GL_TRIANGLES, 2, GL_UNSIGNED_SHORT, null());
        }
        r.gone(&[], "a triangle of two indices", [Repeated, Repeated], || (), short, || ());
    } else {
        unsafe fn no_vertex() {
            glDrawArrays(GL_TRIANGLES, 2, 0);
        }
        r.gone(&[], "no vertex", [Always, SEEN], || (), no_vertex, || ());
        unsafe fn negative() {
            glDrawArrays(GL_TRIANGLES, 2, -1);
        }
        r.gone(&[], "a negative count", [Always, Repeated], || (), negative, || ());
        unsafe fn before() {
            glDrawArrays(GL_TRIANGLES, -1, 6);
        }
        r.gone(&[], "a negative first", [Always, Repeated], || (), before, || ());
        unsafe fn no_mode() {
            glDrawArrays(0x77, 2, 6);
        }
        r.gone(&[], "no primitive", [Always, Repeated], || (), no_mode, || ());
        unsafe fn past() {
            glDrawArrays(GL_TRIANGLES, 4096, 6);
        }
        r.gone(&[], "a first past the buffer", [Always, SEEN], || (), past, || ());
        /* short of a triangle, and triangles and strips are one draw's */
        unsafe fn short() {
            glDrawArrays(GL_TRIANGLES, 2, 2);
        }
        r.gone(&[], "a triangle of two vertices", [Repeated, Repeated], || (), short, || ());
        unsafe fn short_strip() {
            glDrawArrays(GL_TRIANGLE_STRIP, 2, 2);
        }
        r.gone(&[], "a strip of two vertices", [Repeated, Repeated], || (), short_strip, || ());
        unsafe fn short_fan() {
            glDrawArrays(GL_TRIANGLE_FAN, 2, 1);
        }
        r.gone(&[], "a fan of one vertex", [Repeated, Repeated], || (), short_fan, || ());
    }
    r.gone(&[], "arrays past the buffer", [Always, SEEN], || arrays(4096), plain, || arrays(0));

    /* the heap is full: the draw whose varyings want more of it is refused,
     * and the frame before it is submitted */
    let wide = [0u16, 30_000, 1, 2, 3, 4];
    let (big, far) = (buffer(GL_ARRAY_BUFFER, &vec![0.5f32; 8 * 30_001]), buffer(GL_ELEMENT_ARRAY_BUFFER, &wide));
    let bind = |v: u32, i: u32| {
        glBindBuffer(GL_ARRAY_BUFFER, v);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, i);
        arrays(0);
    };
    bind(vbo, ibo);
    let indexed = r.indexed();
    let full = || {
        bind(big, far);
        if !indexed {
            /* more vertices than any draw before, from as few bytes */
            for l in 0..2 {
                glVertexAttribPointer(l, 4, GL_FLOAT, 0, 4, null());
            }
        }
        mock_g31::with(|m| m.heap = m.live);
    };
    unsafe fn far_on() {
        glDrawArrays(GL_TRIANGLES, 0, 90_000);
    }
    let draw = if indexed { plain } else { far_on };
    r.gone(&[], "a full heap", [Always, SEEN], full, draw, || {
        mock_g31::with(|m| m.heap = usize::MAX);
        bind(vbo, ibo);
    });
    /* a kick that the kernel refuses: its frame is lost, the next one whole */
    for (name, lose) in [("glFlush", glFlush as unsafe extern "C" fn()), ("glFinish", glFinish)] {
        r.gone(
            &[],
            &format!("{name} that fails"),
            [Built, Repeated],
            || {
                mock_g31::with(|m| m.lose = 1);
                lose();
                assert_eq!(mock_g31::with(|m| m.lose), 0, "{name}: no kick");
            },
            plain,
            || (),
        );
    }
}

/// What the arguments of the call and its buffers give.
unsafe fn draw_steps(r: &mut Run, [_, _, ibo, _]: [u32; 4]) {
    unsafe fn later() {
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, 12 as *const c_void);
    }
    r.step_of("other indices", Repeated, || (), later);
    unsafe fn fewer() {
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, 24 as *const c_void);
    }
    r.step_of("fewer indices", Repeated, || (), fewer);
    unsafe fn strip() {
        glDrawElements(GL_TRIANGLE_STRIP, 6, GL_UNSIGNED_SHORT, null());
    }
    r.step_of("a strip after triangles", Repeated, || (), strip);
    unsafe fn fan() {
        glDrawElements(GL_TRIANGLE_FAN, 5, GL_UNSIGNED_SHORT, null());
    }
    r.step_of("a fan after a strip", Repeated, || strip(), fan);
    unsafe fn dots() {
        glDrawElements(GL_POINTS, 6, GL_UNSIGNED_SHORT, null());
    }
    r.step_of("points", Built, || (), dots);
    r.step("triangles after points", Built, || dots());
    r.step_of("a strip after glDrawArrays", Built, || sequence(), strip);
    unsafe fn lines() {
        glDrawElements(GL_LINES, 6, GL_UNSIGNED_SHORT, null());
    }
    r.step_of("lines", Built, || (), lines);
    unsafe fn wide() {
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_INT, null());
    }
    let words = INDICES.map(u32::from);
    let u32s = if cfg!(feature = "report-es2") { Always } else { Built };
    r.step_of("u32 indices", u32s, || _ = buffer(GL_ELEMENT_ARRAY_BUFFER, &words), wide);
    unsafe fn bytes() {
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_BYTE, null());
    }
    r.step_of("u8 indices, which are copied", Always, || (), bytes);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
    unsafe fn none() {
        glDrawElements(GL_TRIANGLES, 0, GL_UNSIGNED_SHORT, null());
    }
    r.step_of("no index", Always, || (), none);
    unsafe fn past() {
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, 40 as *const c_void);
    }
    r.step_of("indices past the buffer", Always, || (), past);
    unsafe fn odd() {
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, 3 as *const c_void);
    }
    r.step_of("indices at an odd address", Always, || (), odd);
    r.step("client indices", Always, || glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0));
    glGetError();
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
}

/// Where the arrays lie and how their elements are written.
unsafe fn array_steps(r: &mut Run, [_, vbo, ..]: [u32; 4]) {
    r.step("the arrays further on", Repeated, || arrays(64));
    r.step("another buffer", Repeated, || {
        buffer(GL_ARRAY_BUFFER, &numbers(-7.0));
        arrays(4);
    });
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    arrays(0);
    r.step("another stride", Built, || glVertexAttribPointer(1, 4, GL_FLOAT, 0, 48, null()));
    r.step("another width", Built, || glVertexAttribPointer(1, 2, GL_FLOAT, 0, 48, null()));
    r.step("another type", Built, || glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 0, 48, null()));
    r.step("normalized", Built, || glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 48, null()));
    r.step("an array disabled", Always, || glDisableVertexAttribArray(1));
    r.step("a current value", Always, || glVertexAttrib4f(1, 1.0, 2.0, 3.0, 4.0));
    r.step("an array enabled", Built, || arrays(0));
    r.step("an array past its buffer", Always, || arrays(1024 - 16));
    arrays(0);
    let client = numbers(1.0);
    r.step("a client array", Always, || {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 32, client.as_ptr().cast());
    });
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    arrays(0);
}

/// Where the indices of [`indices_at`] begin, and how many they are.
static INDICES_AT: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

unsafe fn indices_at<const TYPE: u32>() {
    let [at, n] = [0, 1].map(|k| INDICES_AT[k].load(Relaxed));
    glDrawElements(GL_TRIANGLES, n as i32, TYPE, at as *const c_void);
}

/// An array and the indices at other places between two draws, up to the
/// border of what the GPU reads where it lies and beyond it: an address that
/// is no multiple of a component's size, the end of the store.
unsafe fn place_steps(r: &mut Run, [p, vbo, ibo, _]: [u32; 4]) {
    /* the bytes of a vertex buffer of `scene` */
    const STORE: usize = 1024;
    /* the last vertex the draw is held to: an indexed draw's indices are not
     * held to the array, only its first element is, in either way */
    let far = if r.indexed() { 0 } else { 7 * 32 };
    glUseProgram(p);
    let array = |ty: u32, stride: usize, at: usize| {
        glVertexAttribPointer(1, 4, ty, 0, stride as i32, at as *const c_void);
    };
    for (name, ty, unit) in [
        ("GL_FLOAT", GL_FLOAT, 4),
        ("GL_FIXED", GL_FIXED, 4),
        ("GL_SHORT", GL_SHORT, 2),
        ("GL_UNSIGNED_SHORT", GL_UNSIGNED_SHORT, 2),
        #[cfg(not(feature = "report-es2"))]
        ("GL_HALF_FLOAT", GL_HALF_FLOAT, 2),
        ("GL_BYTE", GL_BYTE, 1),
        ("GL_UNSIGNED_BYTE", GL_UNSIGNED_BYTE, 1),
    ] {
        let aligned = |at: usize, then: Then, or: Then| if at.is_multiple_of(unit) { then } else { or };
        for at in 1..=5 {
            array(ty, 32, 0);
            r.step(&format!("{name} at byte {at}"), aligned(at, Repeated, Always), || array(ty, 32, at));
            r.step(&format!("{name} from byte {at} to 0"), aligned(at, Repeated, Built), || array(ty, 32, 0));
        }
        for stride in [29, 30, 31, 33, 36] {
            array(ty, 32, 0);
            r.step(&format!("{name} of stride {stride}"), aligned(stride, Built, Always), || array(ty, stride, 0));
        }
        array(ty, 4 * unit, 0);
        r.step(&format!("{name} of stride 0, which is the same"), Repeated, || array(ty, 0, 0));
        r.step(&format!("{name} of its own size as the stride"), Repeated, || array(ty, 4 * unit, 0));
        let last = STORE - far - 4 * unit;
        array(ty, 32, 0);
        r.step(&format!("{name}, the last element of the store"), Repeated, || array(ty, 32, last));
        for over in [1, unit, 4 * unit, 1 << 32, usize::MAX - last] {
            array(ty, 32, 0);
            r.step(&format!("{name}, {over} bytes over the store"), Always, || array(ty, 32, last + over));
        }
        arrays(0);
    }
    #[cfg(not(feature = "report-es2"))]
    for (name, ty) in [
        ("GL_INT_2_10_10_10_REV", GL_INT_2_10_10_10_REV),
        ("GL_UNSIGNED_INT_2_10_10_10_REV", GL_UNSIGNED_INT_2_10_10_10_REV),
        ("GL_INT", GL_INT),
    ] {
        for at in [0, 2, 4] {
            arrays(0);
            r.step(&format!("{name} at byte {at}"), Always, || array(ty, 32, at));
        }
        r.step(&format!("{name}, and floats again"), Built, || arrays(0));
    }
    for at in [1, 2, 3] {
        arrays(0);
        r.step(&format!("both arrays at byte {at}"), Always, || arrays(at));
        arrays(0);
        r.step(&format!("another buffer, its arrays at byte {at}"), Always, || {
            buffer(GL_ARRAY_BUFFER, &numbers(-9.0));
            arrays(at);
        });
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
    }
    arrays(0);
    /* the store under the array, and under the indices, grown too small */
    let own = buffer(GL_ARRAY_BUFFER, &numbers(4.0));
    let need = 48 + far as isize;
    for (bytes, then) in [(need + 16, Repeated), (need, Repeated), (need - 1, Always), (16, Always), (0, Always)] {
        glBufferData(GL_ARRAY_BUFFER, 1024, numbers(4.0).as_ptr().cast(), GL_STATIC_DRAW);
        arrays(16);
        r.step(&format!("a store of {bytes} bytes under the arrays"), then, || {
            glBufferData(GL_ARRAY_BUFFER, bytes, numbers(5.0).as_ptr().cast(), GL_STATIC_DRAW);
        });
    }
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glDeleteBuffers(1, &own);
    arrays(0);
    if !r.indexed() {
        return;
    }
    let own = buffer(GL_ELEMENT_ARRAY_BUFFER, &INDICES);
    for (bytes, then) in [(12, Repeated), (11, Always), (0, Always)] {
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, 48, INDICES.as_ptr().cast(), GL_STATIC_DRAW);
        r.step(&format!("a store of {bytes} bytes under the indices"), then, || {
            glBufferData(GL_ELEMENT_ARRAY_BUFFER, bytes, INDICES.as_ptr().cast(), GL_STATIC_DRAW);
        });
    }
    glBufferData(GL_ELEMENT_ARRAY_BUFFER, 48, INDICES.as_ptr().cast(), GL_STATIC_DRAW);
    r.step("the indices' name gone", Always, || glDeleteBuffers(1, &own));
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);

    let place = |at: usize, n: usize| {
        INDICES_AT[0].store(at, Relaxed);
        INDICES_AT[1].store(n, Relaxed);
    };
    /* at an address that is no multiple of their size they are copied
     * (`INDEX_ADDR_ALIGN`) */
    for (at, n, then) in [
        (1, 6, Always),
        (3, 3, Always),
        (36, 6, Repeated),
        (37, 6, Always),
        (38, 6, Always),
        (0, 24, Repeated),
        (0, 25, Always),
        (48, 3, Always),
        (usize::MAX - 1, 3, Always),
    ] {
        place(0, 6);
        let draw = indices_at::<GL_UNSIGNED_SHORT>;
        r.step_from(&format!("{n} u16 indices at byte {at}"), then, draw, || place(at, n), draw);
    }
    #[cfg(not(feature = "report-es2"))]
    {
        let words = buffer(GL_ELEMENT_ARRAY_BUFFER, &INDICES.map(u32::from));
        for (at, n, then) in [
            (1, 6, Always),
            (2, 6, Always),
            (3, 6, Always),
            (4, 6, Repeated),
            (72, 6, Repeated),
            (73, 6, Always),
            (76, 6, Always),
            (0, 24, Repeated),
            (0, 25, Always),
        ] {
            place(0, 6);
            let draw = indices_at::<GL_UNSIGNED_INT>;
            r.step_from(&format!("{n} u32 indices at byte {at}"), then, draw, || place(at, n), draw);
        }
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
        glDeleteBuffers(1, &words);
    }
}

/// One uniform between two draws, of every type, in either stage, whole and
/// as one element of an array.
unsafe fn uniform_steps(r: &mut Run, _: [u32; 4]) {
    unsafe fn set(p: u32, name: &str, how: Set, v: usize) {
        let at = CString::new(name).unwrap();
        let at = glGetUniformLocation(p, at.as_ptr());
        assert!(at >= 0, "{name}");
        /* no two alike; for a bool every second one is zero */
        let v: [usize; 16] = std::array::from_fn(|k| (v + k) % 2 * (v + 2 * k + 1));
        match how {
            Set::F(f, n) => f(at, 1, v.map(|v| v as f32)[..n].as_ptr()),
            Set::I(f, n) => f(at, 1, v.map(|v| v as i32)[..n].as_ptr()),
            #[cfg(not(feature = "report-es2"))]
            Set::U(f, n) => f(at, 1, v.map(|v| v as u32)[..n].as_ptr()),
            Set::M(f, n) => f(at, 1, 0, v.map(|v| v as f32)[..n].as_ptr()),
        }
    }
    let p = program(VS_MOVED, FS_MOVED);
    set(p, "u_mvp", Set::M(glUniformMatrix4fv, 16), 1);
    for (k, (name, how)) in [
        ("u_scale", Set::F(glUniform4fv, 4)),
        ("u_add[1]", Set::F(glUniform1fv, 1)),
        ("u_unmoved", Set::F(glUniform3fv, 3)),
        ("u_bias", Set::F(glUniform1fv, 1)),
    ]
    .into_iter()
    .enumerate()
    {
        r.step(&format!("{name}, a moved uniform or beside one"), Repeated, || set(p, name, how, 3 + 2 * k));
        r.step(&format!("{name}, and the arrays further on"), Repeated, || {
            set(p, name, how, 4 + 2 * k);
            arrays(32 * (k + 1));
        });
        arrays(0);
    }
    let of = |r: &mut Run, types: &[(&str, &str, Set)], es3: bool| {
        for &(ty, float, how) in types {
            let f = |name: &str| float.replace('$', name);
            let (head, inn, out, varying, colour) = if es3 {
                ("#version 300 es\n", "in", "out", "in", "colour")
            } else {
                ("", "attribute", "varying", "varying", "gl_FragColor")
            };
            let vs = format!(
                "{head}{inn} vec4 p;\n{inn} vec4 a;\nuniform {ty} s;\nuniform {ty} u[3];\n{out} highp vec4 v;\n\
                 void main() {{ gl_Position = p * {} + vec4({}, {}, 0.0, 1.0); v = a; }}\n",
                f("s"),
                f("u[1]"),
                f("u[2]")
            );
            let fs = format!(
                "{head}precision highp float;\nprecision highp int;\n{varying} vec4 v;\nuniform {ty} x;\n\
                 uniform {ty} w[3];\n{}void main() {{ {colour} = v * {} + vec4({}, {}, 0.0, 1.0); }}\n",
                if es3 { "out vec4 colour;\n" } else { "" },
                f("x"),
                f("w[1]"),
                f("w[2]")
            );
            let p = match try_program(&vs, &fs) {
                Ok(p) => p,
                /* the arch-7 compiler has no matrix that is not square */
                Err(why) if ty.contains('x') && why.contains("a uniform of a type other than") => continue,
                Err(why) => panic!("{ty}: {why}"),
            };
            for (k, name) in ["s", "x", "u[1]", "u[2]", "w[1]", "w[2]"].into_iter().enumerate() {
                set(p, name, how, k);
            }
            for (k, name) in ["s", "x", "u[1]", "w[2]"].into_iter().enumerate() {
                let before = memory();
                r.step(&format!("{ty} {name}"), Repeated, || set(p, name, how, 7 + k));
                assert_ne!(before, memory(), "{ty} {name}");
            }
            glUseProgram(0);
            glDeleteProgram(p);
        }
    };
    of(r, TYPES, false);
    #[cfg(not(feature = "report-es2"))]
    of(r, TYPES_ES3, true);
}

/// The bytes at an address that the application keeps.
unsafe fn client_steps(r: &mut Run, [p, vbo, ibo, _]: [u32; 4]) {
    glUseProgram(p);
    let (mut client, mut words) = (numbers(1.0), INDICES);
    glBindBuffer(GL_ARRAY_BUFFER, 0);
    let (at, indices) = (client.as_mut_ptr(), words.as_mut_ptr());
    for l in 0..2 {
        glVertexAttribPointer(l, 4, GL_FLOAT, 0, 32, at.add(4 * l as usize).cast());
    }
    r.step("a client array written in place", Always, || at.write(-3.0));
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    arrays(0);
    if !r.indexed() {
        return;
    }
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
    let n = r.repeated(|| {
        for k in 0..4 {
            indices.write(k);
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, indices.cast());
        }
        glFlush();
    });
    assert_eq!(n, 0, "client indices written in place");
    writeln!(r.out, "== client indices written in place: error {:#x}\n{}", glGetError(), memory()).unwrap();
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
}

/// What glDrawArrays' arguments give.
unsafe fn sequence_steps(r: &mut Run, _: [u32; 4]) {
    unsafe fn first() {
        glDrawArrays(GL_TRIANGLES, 5, 6);
    }
    r.step_of("another first", Repeated, || (), first);
    unsafe fn count() {
        glDrawArrays(GL_TRIANGLES, 2, 24);
    }
    r.step_of("another count", Repeated, || (), count);
    unsafe fn strip() {
        glDrawArrays(GL_TRIANGLE_STRIP, 7, 10);
    }
    r.step_of("a strip", Repeated, || (), strip);
    unsafe fn fan() {
        glDrawArrays(GL_TRIANGLE_FAN, 0, 8);
    }
    r.step_of("a fan", Repeated, || (), fan);
    for (name, mode) in [("points", GL_POINTS), ("lines", GL_LINES), ("a line loop", GL_LINE_LOOP)] {
        r.step(&format!("triangles after {name}"), Built, || glDrawArrays(mode, 2, 6));
    }
    unsafe fn lines() {
        glDrawArrays(GL_LINE_STRIP, 2, 6);
    }
    r.step_of("a line strip after lines", Built, || glDrawArrays(GL_LINES, 2, 6), lines);
    glEnable(GL_CULL_FACE);
    r.step_of("a strip, culled", Repeated, || (), strip);
    r.step("both faces culled", Always, || glCullFace(GL_FRONT_AND_BACK));
    glCullFace(GL_BACK);
    glDisable(GL_CULL_FACE);
    /* 32 vertices lie in the buffer */
    unsafe fn last() {
        glDrawArrays(GL_TRIANGLES, 29, 3);
    }
    r.step_of("the buffer's last vertices", Repeated, || (), last);
    unsafe fn past() {
        glDrawArrays(GL_TRIANGLES, 30, 3);
    }
    r.step_of("a vertex past the buffer", Always, || (), past);
    unsafe fn far() {
        glDrawArrays(GL_TRIANGLES, i32::MAX, i32::MAX);
    }
    r.step_of("vertices far past the buffer", Always, || (), far);
    unsafe fn none() {
        glDrawArrays(GL_TRIANGLES, 2, 0);
    }
    r.step_of("no vertex", Always, || (), none);
    r.step("glDrawElements between", Built, || elements());
    r.step("a stride of none", Built, || glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, null()));
    arrays(0);
    r.step("no element buffer", Repeated, || glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0));
}

/// A texture of 4x4 texels, bound.
unsafe fn texture(first: u8) -> u32 {
    let mut t = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    image(4, first);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
    t
}

unsafe fn image(size: i32, first: u8) {
    let texels: Vec<u8> = (0..4 * size * size).map(|k| first.wrapping_add(k as u8)).collect();
    let at = texels.as_ptr().cast();
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, size, size, 0, GL_RGBA, GL_UNSIGNED_BYTE, at);
}

/// The level a vertex shader reads is an attribute's.
const VS_LEVEL: &str = "attribute vec4 p;\nattribute vec4 a;\nuniform vec4 off;\nuniform float scale[2];\n\
    uniform sampler2D m;\nvarying vec4 v;\nvoid main() { gl_Position = p * scale[1] + off; \
    v = a + texture2DLod(m, p.xy, a.x); }\n";
/// Two samplers in the fragment stage and one in the vertex stage.
const VS_LOOK_UP: &str = "attribute vec4 p;\nattribute vec4 a;\nuniform vec4 off;\nuniform float scale[2];\n\
                          uniform sampler2D m;\nvarying vec4 v;\n\
                          void main() { gl_Position = p * scale[1] + off + texture2D(m, a.xy); v = a; }\n";
const FS_TEXTURES: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\nuniform sampler2D t;\n\
                           uniform sampler2D u;\n\
                           void main() { gl_FragColor = texture2D(t, v.xy) * tint + texture2D(u, v.zw); }\n";
const FS_CUBE: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\nuniform samplerCube t;\n\
                       void main() { gl_FragColor = textureCube(t, v.xyz) * tint; }\n";

unsafe fn sampler(p: u32, name: &std::ffi::CStr, unit: i32) {
    glUniform1i(glGetUniformLocation(p, name.as_ptr()), unit);
}

/// A texture whose image has no texel, which makes it incomplete.
unsafe fn image_of_no_texel() -> u32 {
    let mut t = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, 0, 0, 0, GL_RGBA, GL_UNSIGNED_BYTE, null());
    t
}

/// What a draw samples.
unsafe fn texture_steps(r: &mut Run, [p, vbo, ibo, fbo]: [u32; 4]) {
    let q = program(VS, FS_TEXTURE);
    let other = texture(90);
    let t = texture(1);
    r.step("a texture", Repeated, || ());
    /* draws that leave nothing, with a texture, without one and with an
     * incomplete one, and the three in turn */
    let empty = image_of_no_texel();
    for bound in [t, 0, empty] {
        glBindTexture(GL_TEXTURE_2D, bound);
        gone_steps(r, [q, vbo, ibo, fbo]);
        for then in [t, 0, empty].into_iter().filter(|then| *then != bound) {
            let set = || {
                glViewport(64, 64, 8, 8);
                glBindTexture(GL_TEXTURE_2D, then);
            };
            let plain = r.plain;
            r.gone(&[], &format!("no pixel and texture {then} after {bound}"), [Always, Built], set, plain, || {
                glViewport(0, 0, 64, 64);
            });
            glBindTexture(GL_TEXTURE_2D, bound);
        }
    }
    glBindTexture(GL_TEXTURE_2D, t);
    r.step("a uniform beside a texture", Repeated, || uniforms(q, 3.0));
    r.write("glTexSubImage2D", || {
        glTexSubImage2D(GL_TEXTURE_2D, 0, 1, 1, 1, 2, GL_RGBA, GL_UNSIGNED_BYTE, [7u8; 8].as_ptr().cast());
    });
    r.write("glTexImage2D of the same size", || image(4, 50));
    r.write("glTexImage2D of another size", || image(8, 60));
    r.write("glGenerateMipmap", || glGenerateMipmap(GL_TEXTURE_2D));
    for k in 0..2 {
        /* a texture that only a repeated draw of the kick reads; its image
         * is given before, as a new one may be the target's */
        let own = [33, 43, 53, 63].map(|texels| texture(texels + k));
        glBindTexture(GL_TEXTURE_2D, t);
        let bind = |t: u32| glBindTexture(GL_TEXTURE_2D, t);
        r.write_after(
            &format!("glTexSubImage2D on the texture of a repeated draw, {k}"),
            || bind(own[0]),
            || glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 2, GL_RGBA, GL_UNSIGNED_BYTE, [8u8; 8].as_ptr().cast()),
        );
        r.write_after(
            &format!("glTexImage2D on the texture of a repeated draw, {k}"),
            || bind(own[1]),
            || image(4, 71 + k),
        );
        r.write_after(
            &format!("glGenerateMipmap on the texture of a repeated draw, {k}"),
            || bind(own[2]),
            || glGenerateMipmap(GL_TEXTURE_2D),
        );
        r.write_after(
            &format!("glDeleteTextures and its name again, {k}"),
            || bind(own[3]),
            || {
                glDeleteTextures(1, &own[3]);
                assert_eq!(texture(99 + k), own[3]);
            },
        );
    }
    glBindTexture(GL_TEXTURE_2D, t);
    for (name, value) in [
        (GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR),
        (GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST),
        (GL_TEXTURE_MIN_FILTER, GL_LINEAR),
        (GL_TEXTURE_MAG_FILTER, GL_NEAREST),
        (GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE),
        (GL_TEXTURE_WRAP_T, GL_MIRRORED_REPEAT),
    ] {
        r.step(&format!("glTexParameteri {name:#x} {value:#x}"), Repeated, || {
            glTexParameteri(GL_TEXTURE_2D, name, value as i32);
        });
    }
    r.step("another texture bound", Repeated, || glBindTexture(GL_TEXTURE_2D, other));
    glBindTexture(GL_TEXTURE_2D, t);
    let plain = r.plain;
    r.step("another texture for one draw, then the first again", Repeated, || {
        glBindTexture(GL_TEXTURE_2D, other);
        plain();
        glBindTexture(GL_TEXTURE_2D, t);
    });
    glBindTexture(GL_TEXTURE_2D, other);
    r.step("another texture and arrays elsewhere", Repeated, || {
        glBindTexture(GL_TEXTURE_2D, t);
        arrays(32);
    });
    arrays(0);
    r.step("the sampler on another unit", Repeated, || {
        glActiveTexture(GL_TEXTURE1);
        glBindTexture(GL_TEXTURE_2D, other);
        glActiveTexture(GL_TEXTURE0);
        sampler(q, c"t", 1);
    });
    r.step("a texture on the unit no sampler reads", Repeated, || glBindTexture(GL_TEXTURE_2D, other));
    glBindTexture(GL_TEXTURE_2D, t);
    sampler(q, c"t", 0);
    r.step("no texture", Repeated, || glBindTexture(GL_TEXTURE_2D, 0));
    let mut empty = 0;
    glGenTextures(1, &mut empty);
    r.step("a texture with no image", Repeated, || glBindTexture(GL_TEXTURE_2D, empty));
    r.step("a texture after none", Repeated, || glBindTexture(GL_TEXTURE_2D, t));
    r.step("an incomplete texture", Repeated, || {
        glBindTexture(GL_TEXTURE_2D, other);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as i32);
    });
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
    for (k, format) in [GL_ALPHA, GL_LUMINANCE, GL_LUMINANCE_ALPHA, GL_RGB].into_iter().enumerate() {
        let mut one = 0;
        glGenTextures(1, &mut one);
        let old = [t, other][k % 2];
        glBindTexture(GL_TEXTURE_2D, one);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as i32);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as i32);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let texels = [k as u8 + 5; 5 * 3 * 4];
        glTexImage2D(GL_TEXTURE_2D, 0, format as i32, 5, 3, 0, format, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
        glBindTexture(GL_TEXTURE_2D, old);
        r.step(&format!("a texture of format {format:#x}"), Repeated, || glBindTexture(GL_TEXTURE_2D, one));
        r.step(&format!("a texture after one of format {format:#x}"), Repeated, || glBindTexture(GL_TEXTURE_2D, old));
    }
    glBindTexture(GL_TEXTURE_2D, t);
    #[cfg(not(feature = "report-es2"))]
    {
        use yakogl::gl::es3::{glBindSampler, glGenSamplers, glSamplerParameteri};
        let mut o = 0;
        glGenSamplers(1, &mut o);
        r.step("a sampler object with a mipmap filter", Repeated, || glBindSampler(0, o));
        glBindSampler(0, 0);
        /* one level, which that filter makes incomplete */
        glBindTexture(GL_TEXTURE_2D, other);
        r.step("a sampler object", Repeated, || glBindSampler(0, o));
        r.step("its filter, for a texture of one level", Repeated, || {
            glSamplerParameteri(o, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
        });
        r.step("glSamplerParameteri", Repeated, || {
            glSamplerParameteri(o, GL_TEXTURE_WRAP_S, GL_MIRRORED_REPEAT as i32);
        });
        r.step("no sampler object", Repeated, || glBindSampler(0, 0));
        glBindTexture(GL_TEXTURE_2D, t);
        for (name, value) in [
            (GL_TEXTURE_SWIZZLE_R, GL_BLUE),
            (GL_TEXTURE_BASE_LEVEL, 0),
            (GL_TEXTURE_MAX_LEVEL, 0),
            (GL_TEXTURE_MIN_LOD, 1),
            (GL_TEXTURE_MAX_LOD, 2),
        ] {
            r.step(&format!("glTexParameteri {name:#x}"), Repeated, || {
                glTexParameteri(GL_TEXTURE_2D, name, value as i32);
            });
        }
        r.step("a depth texture", Always, || {
            let mut one = 0;
            glGenTextures(1, &mut one);
            glBindTexture(GL_TEXTURE_2D, one);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as i32);
            let (format, kind) = (GL_DEPTH_COMPONENT, GL_UNSIGNED_INT);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_DEPTH_COMPONENT24 as i32, 4, 4, 0, format, kind, null());
        });
        glBindTexture(GL_TEXTURE_2D, t);
    }
    /* a texture some frame drew into, then as the source */
    let fbo = framebuffer();
    let layer = texture(0);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, layer, 0);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, 0);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, 0);
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glBindTexture(GL_TEXTURE_2D, t);
    let draw_into = |target: u32| {
        glBindFramebuffer(GL_FRAMEBUFFER, target);
        glClearColor(0.5, 0.25, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glUseProgram(p);
        sequence();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glUseProgram(q);
    };
    draw_into(fbo);
    r.step("a texture that was drawn into", Repeated, || glBindTexture(GL_TEXTURE_2D, layer));
    r.step("the texture drawn into between two draws", Built, || draw_into(fbo));
    r.step("a texture that is the target", Built, || {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glBindTexture(GL_TEXTURE_2D, layer);
    });
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glDeleteFramebuffers(1, &fbo);
    glBindTexture(GL_TEXTURE_2D, t);

    let two = program(VS_LOOK_UP, FS_TEXTURES);
    for (unit, name, texels) in [(0, c"m", 14), (1, c"t", 24), (2, c"u", 34)] {
        glActiveTexture(GL_TEXTURE0 + unit);
        texture(texels);
        sampler(two, name, unit as i32);
    }
    r.step("three samplers", Repeated, || ());
    for (unit, name) in [(0, "the vertex stage's"), (1, "the first of two"), (2, "the second of two")] {
        glActiveTexture(GL_TEXTURE0 + unit);
        let mut was = 0;
        glGetIntegerv(GL_TEXTURE_BINDING_2D, &mut was);
        let next = texture(44 + unit as u8);
        glBindTexture(GL_TEXTURE_2D, was as u32);
        r.step(&format!("{name} texture"), Repeated, || glBindTexture(GL_TEXTURE_2D, next));
        r.step(&format!("none for {name}"), Repeated, || glBindTexture(GL_TEXTURE_2D, 0));
        r.step(&format!("{name} texture after none"), Repeated, || glBindTexture(GL_TEXTURE_2D, next));
    }
    r.step("two samplers of one texture", Repeated, || sampler(two, c"t", 2));
    r.step("the units exchanged", Repeated, || {
        sampler(two, c"t", 0);
        sampler(two, c"m", 1);
    });
    glActiveTexture(GL_TEXTURE0);

    /* a look-up at a level that is not constant: an ES 2.0 build has another
     * shader for a texture magnified with GL_LINEAR and minified with
     * GL_NEAREST_MIPMAP_* (`draw_lod_key`) */
    let level = program(VS_LEVEL, FS);
    texture(14);
    glGenerateMipmap(GL_TEXTURE_2D);
    sampler(level, c"m", 0);
    let then = if cfg!(feature = "report-es2") { Always } else { Repeated };
    for (min, mag) in [(GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR), (GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST)] {
        r.step(&format!("a level's filters {min:#x} {mag:#x}"), then, || {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, mag as i32);
        });
    }

    let cube = program(VS, FS_CUBE);
    let cubes = [20u8, 120].map(|first| {
        let mut c = 0;
        glGenTextures(1, &mut c);
        glBindTexture(GL_TEXTURE_CUBE_MAP, c);
        for face in 0..6 {
            let texels = [first + face as u8; 4 * 4 * 4];
            let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
            glTexImage2D(face, 0, GL_RGBA as i32, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        }
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
        c
    });
    sampler(cube, c"t", 0);
    r.step("another cube map", Repeated, || glBindTexture(GL_TEXTURE_CUBE_MAP, cubes[0]));
    r.step("no cube map", Repeated, || glBindTexture(GL_TEXTURE_CUBE_MAP, 0));
    r.step("a cube map after none", Repeated, || glBindTexture(GL_TEXTURE_CUBE_MAP, cubes[1]));
    #[cfg(not(feature = "report-es2"))]
    for (name, target, kind) in
        [("2D array", GL_TEXTURE_2D_ARRAY, "sampler2DArray"), ("3D", GL_TEXTURE_3D, "sampler3D")]
    {
        let vs = format!("#version 300 es\n{}", VS.replace("attribute", "in").replace("varying", "out"));
        let fs = format!(
            "#version 300 es\nprecision highp float;\nprecision highp {kind};\nin vec4 v;\nuniform vec4 tint;\n\
             uniform {kind} t;\nout vec4 c;\nvoid main() {{ c = texture(t, v.xyz) * tint; }}\n"
        );
        program(&vs, &fs);
        let [first, _] = [5u8, 77].map(|first| {
            let mut c = 0;
            glGenTextures(1, &mut c);
            glBindTexture(target, c);
            let texels = [first; 4 * 4 * 4 * 3];
            glTexImage3D(target, 0, GL_RGBA8 as i32, 4, 4, 3, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
            glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
            c
        });
        /* the slices of a 3D texture are copied for every draw */
        let then = if target == GL_TEXTURE_3D { Always } else { Repeated };
        r.step(&format!("another {name} texture"), then, || glBindTexture(target, first));
        let none = if target == GL_TEXTURE_3D { Built } else { Repeated };
        r.step(&format!("no {name} texture"), none, || glBindTexture(target, 0));
        r.step(&format!("a {name} texture after none"), then, || glBindTexture(target, first));
    }
    /* the textures say nothing of a program that samples none; what it draws
     * into may be one */
    glUseProgram(p);
    r.step("a texture that no sampler reads", Repeated, || glBindTexture(GL_TEXTURE_2D, t));
    let fbo = framebuffer();
    let target = texture(0);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, target, 0);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, 0);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, 0);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    r.write("glTexSubImage2D on the target", || {
        glTexSubImage2D(GL_TEXTURE_2D, 0, 1, 1, 1, 2, GL_RGBA, GL_UNSIGNED_BYTE, [9u8; 8].as_ptr().cast());
    });
    r.write("glTexImage2D on the target", || image(4, 3));
    r.write("a larger glTexImage2D on the target", || image(16, 5));
    r.write("another texture as the target", || {
        let t = texture(0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
    });
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glDeleteFramebuffers(1, &fbo);
}

/// An object deleted and its name given again, to another of its kind.
unsafe fn name_steps(r: &mut Run, [p, _, _, fbo]: [u32; 4]) {
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glViewport(0, 0, 64, 64);
    glUseProgram(p);
    let (vbo, ibo) = (buffer(GL_ARRAY_BUFFER, &numbers(11.0)), buffer(GL_ELEMENT_ARRAY_BUFFER, &INDICES));
    arrays(0);
    r.write("an array's name again", || {
        glDeleteBuffers(1, &vbo);
        assert_eq!(buffer(GL_ARRAY_BUFFER, &numbers(-40.0)), vbo);
        arrays(0);
    });
    let mut others = INDICES;
    others.reverse();
    r.write("the indices' name again", || {
        glDeleteBuffers(1, &ibo);
        assert_eq!(buffer(GL_ELEMENT_ARRAY_BUFFER, &others), ibo);
    });
    r.step("an array's name gone", Always, || glDeleteBuffers(1, &vbo));
    glGetError();
    assert_eq!(buffer(GL_ARRAY_BUFFER, &numbers(12.0)), vbo);
    arrays(0);

    let q = program(VS, FS);
    r.step("a program's name again", Built, || {
        glUseProgram(0);
        glDeleteProgram(q);
        assert_eq!(program(VS, FS_OTHER), q);
    });
    r.step("another shader linked into the program", Built, || {
        let (mut n, mut shaders) = (0, [0; 2]);
        glGetAttachedShaders(q, 2, &mut n, shaders.as_mut_ptr());
        assert_eq!(n, 2);
        let text = CString::new(FS_PLAIN).unwrap();
        for s in shaders {
            let mut kind = 0;
            yakogl::gl::shader::glGetShaderiv(s, GL_SHADER_TYPE, &mut kind);
            if kind as u32 == GL_FRAGMENT_SHADER {
                glShaderSource(s, 1, &text.as_ptr(), null());
                glCompileShader(s);
            }
        }
        link(q);
    });
    glUseProgram(p);

    let mine = framebuffer();
    r.step("a framebuffer's name again", Built, || {
        glDeleteFramebuffers(1, &mine);
        assert_eq!(framebuffer(), mine);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, 0);
    });
    let mut rb = 0;
    glGenRenderbuffers(1, &mut rb);
    let attach = |rb: u32, format: u32| {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    };
    attach(rb, GL_RGBA8);
    r.step("a renderbuffer's name again", Built, || {
        glDeleteRenderbuffers(1, &rb);
        let mut again = 0;
        glGenRenderbuffers(1, &mut again);
        assert_eq!(again, rb);
        attach(again, GL_RGB565);
    });
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
}

/// Vertex array objects, integer arrays and uniform blocks.
#[cfg(not(feature = "report-es2"))]
unsafe fn es3_steps(r: &mut Run, [p, vbo, ibo, _]: [u32; 4]) {
    use yakogl::gl::es3::glBindBufferBase;
    use yakogl::gl::vao::*;
    glUseProgram(p);
    let vao = |at: usize| {
        let mut a = 0;
        glGenVertexArrays(1, &mut a);
        glBindVertexArray(a);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        arrays(at);
        a
    };
    let first = vao(0);
    r.step("another vertex array object", Repeated, || _ = vao(32));
    glBindVertexArray(first);
    r.step("another vertex array object, its arrays at byte 34", Always, || _ = vao(34));
    r.step("and back", Built, || glBindVertexArray(first));
    r.step("a vertex array object's name again", Repeated, || {
        glDeleteVertexArrays(1, &first);
        assert_eq!(vao(16), first);
    });
    glBindVertexArray(0);

    program(
        "#version 300 es\nin vec4 p;\nin ivec4 a;\nflat out ivec4 v;\nvoid main() { gl_Position = p; v = a; }\n",
        "#version 300 es\nprecision highp float;\nflat in highp ivec4 v;\nout vec4 c;\nvoid main() { c = vec4(v); }\n",
    );
    glVertexAttribIPointer(1, 4, GL_INT, 32, 16 as *const c_void);
    r.step("an integer array further on", Repeated, || {
        glVertexAttribIPointer(1, 4, GL_INT, 32, 48 as *const c_void);
    });
    r.write("a float array for an integer input", || arrays(0));

    let q = program(
        "#version 300 es\nin vec4 p;\nin vec4 a;\nout vec4 v;\nvoid main() { gl_Position = p; v = a; }\n",
        "#version 300 es\nprecision highp float;\nin vec4 v;\nout vec4 c;\nuniform B { vec4 k; };\n\
         void main() { c = v * k; }\n",
    );
    glUniformBlockBinding(q, glGetUniformBlockIndex(q, c"B".as_ptr()), 0);
    let block = buffer(GL_UNIFORM_BUFFER, &numbers(2.0));
    let other = buffer(GL_UNIFORM_BUFFER, &numbers(20.0));
    glBindBufferBase(GL_UNIFORM_BUFFER, 0, block);
    r.step("glBufferSubData on a uniform block", Always, || {
        let v = numbers(-5.0);
        let (n, at) = data(&v[..4]);
        glBufferSubData(GL_UNIFORM_BUFFER, 0, n, at);
    });
    r.step("another uniform buffer", Always, || glBindBufferBase(GL_UNIFORM_BUFFER, 0, other));
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glUseProgram(p);
}

/// Writes to the buffers a recorded draw reads.
unsafe fn buffer_steps(r: &mut Run, _: [u32; 4]) {
    let more = [4u16, 5, 6, 9, 8, 1, 0, 11];
    for (target, name) in [(GL_ARRAY_BUFFER, "an array"), (GL_ELEMENT_ARRAY_BUFFER, "the indices")] {
        let (n, bytes) = data(&more);
        let floats = numbers(3.0);
        let (whole, all) = if target == GL_ARRAY_BUFFER { data(&floats) } else { data(&INDICES) };
        /* the frame that reads the bytes is submitted before they change,
         * or they go elsewhere: whichever it is, the draw is what it was */
        for (call, k) in [("glBufferSubData", 0), ("glBufferData", 1), ("a larger glBufferData", 2)] {
            r.write(&format!("{call} on {name}"), || match k {
                0 => glBufferSubData(target, 0, n, bytes),
                1 => glBufferData(target, whole, all, GL_STREAM_DRAW),
                _ => {
                    let (floats, words) = (numbers(5.0).repeat(3), INDICES.repeat(3));
                    let (n, p) = if target == GL_ARRAY_BUFFER { data(&floats) } else { data(&words) };
                    glBufferData(target, n, p, GL_STATIC_DRAW)
                }
            });
        }
        /* a buffer that only a repeated draw of the kick reads */
        let mut own = 0;
        glGenBuffers(1, &mut own);
        for k in 0..2 {
            r.write_after(
                &format!("glBufferSubData on {name} of a repeated draw, {k}"),
                || {
                    glBindBuffer(target, own);
                    glBufferData(target, whole, all, GL_STATIC_DRAW);
                    arrays(0);
                },
                || glBufferSubData(target, 0, n, bytes),
            );
        }
        #[cfg(not(feature = "report-es2"))]
        for (how, flags) in [
            ("glMapBufferRange", 0),
            ("glMapBufferRange, the buffer invalidated,", GL_MAP_INVALIDATE_BUFFER_BIT),
            ("glMapBufferRange, unsynchronized,", GL_MAP_UNSYNCHRONIZED_BIT),
        ] {
            r.write(&format!("{how} on {name}"), || {
                let p = glMapBufferRange(target, 0, whole, GL_MAP_WRITE_BIT | flags);
                assert!(!p.is_null());
                std::ptr::copy_nonoverlapping(all.cast::<u8>(), p.cast::<u8>(), whole as usize);
                assert_eq!(glUnmapBuffer(target), 1);
            });
        }
        #[cfg(not(feature = "report-es2"))]
        {
            let reads = target == GL_ARRAY_BUFFER || r.indexed();
            r.step(&format!("{name} mapped"), if reads { Always } else { Repeated }, || {
                assert!(!glMapBufferRange(target, 0, 16, GL_MAP_WRITE_BIT).is_null());
            });
            assert_eq!(glUnmapBuffer(target), 1);
        }
    }
    #[cfg(not(feature = "report-es2"))]
    {
        /* an array that no input reads */
        glVertexAttribPointer(5, 4, GL_FLOAT, 0, 0, null());
        r.step("an unread array mapped", Always, || {
            let b = buffer(GL_ARRAY_BUFFER, &numbers(0.0));
            glEnableVertexAttribArray(5);
            glVertexAttribPointer(5, 4, GL_FLOAT, 0, 0, null());
            assert!(!glMapBufferRange(GL_ARRAY_BUFFER, 0, 16, GL_MAP_WRITE_BIT).is_null() && b != 0);
        });
        assert_eq!(glUnmapBuffer(GL_ARRAY_BUFFER), 1);
        glDisableVertexAttribArray(5);
    }
}

impl Run {
    /// A write to a buffer between two draws: whether it ends the frame is
    /// not said here, only that both runs do the same.
    fn write(&mut self, name: &str, set: impl FnOnce()) {
        self.write_after(name, || (), set);
    }

    /// The same, with `prepare` between the first draw and the repeated one.
    fn write_after(&mut self, name: &str, prepare: impl FnOnce(), set: impl FnOnce()) {
        // SAFETY: GL's calls on the current context.
        unsafe {
            glClear(GL_COLOR_BUFFER_BIT);
            let plain = self.plain;
            plain();
            prepare();
            let n = self.repeated(|| plain());
            assert_eq!(n, u32::from(self.repeats), "{name}");
            set();
            writeln!(self.out, "== {name}, before the draw\n{}", memory()).unwrap();
            plain();
            plain();
            glFlush();
            writeln!(self.out, "== {name}: error {:#x}\n{}", glGetError(), memory()).unwrap();
        }
    }
}

/// What comes between two draws: another program, another draw, a clear, a
/// link, the end of the frame, a query.
unsafe fn between_steps(r: &mut Run, [p, _, _, fbo]: [u32; 4]) {
    let other = if r.indexed() { sequence } else { elements };
    r.step("a draw of the other call", Built, || other());
    r.step("a clear", Built, || glClear(GL_COLOR_BUFFER_BIT));
    r.step("a scissored clear", Built, || {
        glEnable(GL_SCISSOR_TEST);
        glScissor(0, 0, 9, 9);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glDisable(GL_SCISSOR_TEST);
    });
    r.step("glFlush", Built, || glFlush());
    r.step("glFinish", Built, || glFinish());
    r.step("a read", Built, || {
        let mut v = [0u8; 4];
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr().cast());
    });
    r.step("a link", Built, || link(p));
    r.step("another program and back", Repeated, || {
        glUseProgram(0);
        glUseProgram(p);
    });
    framebuffer();
    let mut rb = 0;
    r.step("another colour buffer", Built, || {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 64, 64);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    });
    r.step("new storage of the colour buffer", Built, || {
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB565, 64, 64);
    });
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 64, 64);
    r.step("an incomplete framebuffer", Always, || {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, 0);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
    });
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    for (name, vs, fs) in [("no varying read", VS, FS_PLAIN), ("gl_DepthRange", VS, FS_RANGE)] {
        program(vs, fs);
        r.step(&format!("{name}: nothing"), Repeated, || ());
        r.step(&format!("{name}: the viewport"), Built, || glViewport(2, 2, 20, 30));
        r.step(&format!("{name}: the depth range"), Built, || glDepthRangef(0.0, 0.5));
        unsafe fn points() {
            glDrawElements(GL_POINTS, 5, GL_UNSIGNED_SHORT, 2 as *const c_void);
        }
        r.step_of(&format!("{name}: points"), Built, || (), points);
        glViewport(0, 0, 64, 64);
        glDepthRangef(0.0, 1.0);
    }
    program(VS, FS_COORD);
    r.step("gl_FragCoord", Always, || ());
    program(VS_POINT, FS);
    r.step("a point size, whose program has two jobs", Always, || ());
    glUseProgram(p);
    #[cfg(not(feature = "report-es2"))]
    {
        use yakogl::gl::es3::{glBeginQuery, glEndQuery, glGenQueries};
        let (plain, mut q) = (r.plain, [0; 2]);
        glGenQueries(2, q.as_mut_ptr());
        r.step("a query begun", Built, || glBeginQuery(GL_ANY_SAMPLES_PASSED, q[0]));
        r.step("a query ended", Built, || glEndQuery(GL_ANY_SAMPLES_PASSED));
        r.step("another query", Built, || {
            glBeginQuery(GL_ANY_SAMPLES_PASSED, q[0]);
            plain();
            glEndQuery(GL_ANY_SAMPLES_PASSED);
            glBeginQuery(GL_ANY_SAMPLES_PASSED, q[1]);
        });
        glEndQuery(GL_ANY_SAMPLES_PASSED);
    }
}

/// Changes that reach the second colour target alone, between two draws into
/// two: the first is an integer target, which no blend reaches, or a GL_NONE
/// draw buffer.
#[cfg(not(feature = "report-es2"))]
unsafe fn target_steps(r: &mut Run, [p, .., fbo]: [u32; 4]) {
    use yakogl::gl::es3::glClearBufferfv;
    let vs = VS.replace("attribute", "in").replace("varying", "out");
    let vs = format!("#version 300 es\n{vs}");
    let fs = |second: &str, value: &str| {
        format!(
            "#version 300 es\nprecision highp float;\nin vec4 v;\nuniform vec4 tint;\n\
             layout(location = 0) out highp uvec4 o0;\nlayout(location = 1) out {second} o1;\n\
             void main() {{ o0 = uvec4(v); o1 = {value}; }}\n"
        )
    };
    let q = program(&vs, &fs("vec4", "v * tint"));
    let points = [0, 1].map(|i| GL_COLOR_ATTACHMENT0 + i);
    let (mut two, mut rb) = (0, [0; 3]);
    glGenFramebuffers(1, &mut two);
    glBindFramebuffer(GL_FRAMEBUFFER, two);
    glGenRenderbuffers(3, rb.as_mut_ptr());
    for (r, format) in rb.into_iter().zip([GL_RGBA8UI, GL_RGBA8, GL_RGBA8]) {
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
    }
    let attach = |r: u32| glFramebufferRenderbuffer(GL_FRAMEBUFFER, points[1], GL_RENDERBUFFER, r);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, points[0], GL_RENDERBUFFER, rb[0]);
    attach(rb[1]);
    glDrawBuffers(2, points.as_ptr());
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    r.step("two targets: nothing", Repeated, || ());
    /* RGBA16F is blended by a shader */
    for (name, format) in [("RGBA8", GL_RGBA8), ("RGB10_A2", GL_RGB10_A2), ("RGBA16F", GL_RGBA16F)] {
        glBindRenderbuffer(GL_RENDERBUFFER, rb[1]);
        r.step(&format!("the second target: {name} storage"), Built, || {
            glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
        });
        r.step(&format!("the second target, {name}: GL_BLEND"), Built, || glEnable(GL_BLEND));
        r.step(&format!("the second target, {name}: glBlendFunc"), Built, || {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        });
        r.step(&format!("the second target, {name}: a blend that is none"), Built, || glBlendFunc(GL_ONE, GL_ZERO));
        glDisable(GL_BLEND);
        glDrawBuffers(2, [GL_NONE, points[1]].as_ptr());
        r.step(&format!("the second target, {name}: glColorMask"), Built, || glColorMask(1, 0, 1, 1));
        glColorMask(1, 1, 1, 1);
        glDrawBuffers(2, points.as_ptr());
    }
    r.step("the second draw buffer none", Built, || glDrawBuffers(2, [points[0], GL_NONE].as_ptr()));
    r.step("the second draw buffer back", Built, || glDrawBuffers(2, points.as_ptr()));
    r.step("another image at the second point", Built, || attach(rb[2]));
    let mut chain = 0;
    glGenTextures(1, &mut chain);
    glBindTexture(GL_TEXTURE_2D, chain);
    glTexStorage2D(GL_TEXTURE_2D, 2, GL_RGBA8, 128, 128);
    r.step("a level at the second point, whose rows are level 0's", Built, || {
        glFramebufferTexture2D(GL_FRAMEBUFFER, points[1], GL_TEXTURE_2D, chain, 1);
    });
    attach(rb[2]);
    let image = pixmap(64);
    glBindRenderbuffer(GL_RENDERBUFFER, rb[2]);
    r.step("the second target's storage is an image's", Built, || {
        glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, image);
    });
    r.step("no image at the second point", Built, || attach(0));
    attach(rb[1]);
    r.step("a clear of the second target", Built, || glClearBufferfv(GL_COLOR, 1, [0.25f32; 4].as_ptr()));
    glBindRenderbuffer(GL_RENDERBUFFER, rb[2]);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8UI, 64, 64);
    r.step("a second output of another type, and its target", Built, || {
        program(&vs, &fs("highp uvec4", "uvec4(v * tint)"));
        attach(rb[2]);
    });
    r.step("and back", Built, || {
        glUseProgram(q);
        attach(rb[1]);
    });
    glUseProgram(p);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
}

/// Instances, whose draws are always built, and arrays with a divisor.
#[cfg(not(feature = "report-es2"))]
unsafe fn instance_steps(r: &mut Run, _: [u32; 4]) {
    use yakogl::gl::draw::{glDrawArraysInstanced, glDrawElementsInstanced};
    unsafe fn many() {
        glDrawElementsInstanced(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, null(), 5);
    }
    unsafe fn one() {
        glDrawElementsInstanced(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, 12 as *const c_void, 1);
    }
    unsafe fn many_in_turn() {
        glDrawArraysInstanced(GL_TRIANGLES, 2, 6, 5);
    }
    unsafe fn one_in_turn() {
        glDrawArraysInstanced(GL_TRIANGLES, 7, 9, 1);
    }
    let (many, one) =
        if r.indexed() { (many as unsafe fn(), one as unsafe fn()) } else { (many_in_turn as _, one_in_turn as _) };
    r.step_of("instances", Always, || (), many);
    r.step("a draw after instances", Built, || many());
    r.step("a divisor", Built, || glVertexAttribDivisor(1, 3));
    r.step_of("instances with a divisor", Always, || (), many);
    r.step_of("one instance", Repeated, || (), one);
    glVertexAttribDivisor(1, 0);
}

/// Frames that end by themselves: thousands of draws, repeated and not, each
/// with many vertices now and then, so that the varyings grow, the
/// descriptors end the frame and a draw has to be made again in the next.
unsafe fn long_steps(r: &mut Run, [p, ..]: [u32; 4]) {
    glUseProgram(p);
    /* a state that changes at every draw, then no longer: the keeping, let go
     * meanwhile, begins again */
    let n = r.repeated(|| {
        for k in 0..60 {
            glPolygonOffset(0.0, k.min(40) as f32);
            elements();
        }
        glFlush();
    });
    assert!(!r.repeats || (11..19).contains(&n), "{n} of the last 19 draws repeated");
    writeln!(r.out, "== changed at every draw: error {:#x}\n{}", glGetError(), memory()).unwrap();
    glPolygonOffset(0.0, 0.0);
    let mut wide = vec![0u16; 6];
    wide.extend([0u16, 30_000, 1, 2, 3, 4]);
    buffer(GL_ARRAY_BUFFER, &vec![0.5f32; 8 * 30_001]);
    buffer(GL_ELEMENT_ARRAY_BUFFER, &wide);
    arrays(0);
    let n = r.repeated(|| {
        for k in 0..9000usize {
            if k % 700 == 699 {
                glViewport(0, 0, 64 - (k / 700) as i32, 64);
            }
            if k % 3 == 0 {
                uniforms(p, k as f32);
            }
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, (12 * usize::from(k % 50 == 49)) as *const c_void);
        }
        glFlush();
    });
    assert!(!r.repeats || n > 8900, "{n} of 9000 draws repeated");
    writeln!(r.out, "== long frames: error {:#x}\n{}", glGetError(), memory()).unwrap();
}

/// The same with glDrawArrays, from another vertex on each time, triangles
/// and strips in turn.
unsafe fn long_sequence(r: &mut Run, [p, ..]: [u32; 4]) {
    glUseProgram(p);
    buffer(GL_ARRAY_BUFFER, &vec![0.5f32; 8 * 30_001]);
    arrays(0);
    let n = r.repeated(|| {
        for k in 0..9000 {
            if k % 700 == 699 {
                glViewport(0, 0, 64 - k / 700, 64);
            }
            if k % 3 == 0 {
                uniforms(p, k as f32);
            }
            let mode = if k % 2 == 0 { GL_TRIANGLES } else { GL_TRIANGLE_STRIP };
            glDrawArrays(mode, k, if k % 50 == 49 { 21_000 } else { 6 });
        }
        glFlush();
    });
    assert!(!r.repeats || n > 8900, "{n} of 9000 draws repeated");
    writeln!(r.out, "== long frames in turn: error {:#x}\n{}", glGetError(), memory()).unwrap();
}

/// What a context's draws read, changed or deleted by another context of its
/// group between two equal draws. eglMakeCurrent ends the frame, so the draw
/// after it is a built one.
unsafe fn group_steps(
    r: &mut Run,
    [p, ..]: [u32; 4],
    first: (*mut c_void, *mut c_void),
    beside: (*mut c_void, *mut c_void),
) {
    /* `set` in the other context, where the draws' objects are not bound */
    let there = |set: &dyn Fn()| {
        current(beside);
        set();
        assert_eq!(glGetError(), GL_NO_ERROR);
        current(first);
    };
    glUseProgram(p);
    let (vbo, ibo) = (buffer(GL_ARRAY_BUFFER, &numbers(7.0)), buffer(GL_ELEMENT_ARRAY_BUFFER, &INDICES));
    arrays(0);
    r.step("the other context made current and back", Built, || there(&|| ()));
    for (target, name, b) in [(GL_ARRAY_BUFFER, "the array", vbo), (GL_ELEMENT_ARRAY_BUFFER, "the indices", ibo)] {
        for (call, k) in [("glBufferSubData", 0), ("a larger glBufferData", 1), ("glDeleteBuffers", 2)] {
            r.step(&format!("{call} on {name} in the other context"), Built, || {
                there(&|| {
                    glBindBuffer(target, b);
                    let (floats, words) = (numbers(-3.0).repeat(3), INDICES.map(|i| i ^ 1).repeat(3));
                    let (n, at) = if target == GL_ARRAY_BUFFER { data(&floats) } else { data(&words) };
                    match k {
                        0 => glBufferSubData(target, 0, 32, at),
                        1 => glBufferData(target, n, at, GL_STATIC_DRAW),
                        _ => glDeleteBuffers(1, &b),
                    }
                });
            });
        }
    }
    buffer(GL_ARRAY_BUFFER, &numbers(8.0));
    buffer(GL_ELEMENT_ARRAY_BUFFER, &INDICES);
    arrays(0);

    let q = program(VS, FS_TEXTURE);
    let t = texture(5);
    let bind = || glBindTexture(GL_TEXTURE_2D, t);
    r.step("a texture of the group", Repeated, || ());
    let min = |v: u32| glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, v as i32);
    let calls: [(&str, &dyn Fn()); 8] = [
        ("glTexParameteri, a filter,", &|| min(GL_LINEAR)),
        ("glTexParameteri, a wrap,", &|| {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as i32);
        }),
        ("glTexParameteri that makes it incomplete", &|| min(GL_LINEAR_MIPMAP_LINEAR)),
        ("glGenerateMipmap", &|| glGenerateMipmap(GL_TEXTURE_2D)),
        ("glTexSubImage2D", &|| {
            glTexSubImage2D(GL_TEXTURE_2D, 0, 1, 1, 1, 2, GL_RGBA, GL_UNSIGNED_BYTE, [9u8; 8].as_ptr().cast());
        }),
        ("glTexImage2D of the same size", &|| image(4, 21)),
        ("glTexImage2D of another size", &|| image(8, 31)),
        ("glDeleteTextures", &|| glDeleteTextures(1, &t)),
    ];
    for (name, call) in calls {
        r.step(&format!("{name} in the other context"), Built, || {
            there(&|| {
                bind();
                call();
            });
        });
    }
    glBindTexture(GL_TEXTURE_2D, texture(6));

    r.step("glUniform in the other context", Built, || {
        there(&|| {
            glUseProgram(q);
            uniforms(q, 6.0);
        });
    });
    r.step("glLinkProgram in the other context", Built, || there(&|| link(q)));
    r.step("glDeleteProgram in the other context", Built, || {
        there(&|| {
            glUseProgram(0);
            glDeleteProgram(q);
        });
    });

    glUseProgram(p);
    let fbo = framebuffer();
    let mut colour = 0;
    glGetFramebufferAttachmentParameteriv(
        GL_FRAMEBUFFER,
        GL_COLOR_ATTACHMENT0,
        GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME,
        &mut colour,
    );
    r.step("glRenderbufferStorage of the target in the other context", Built, || {
        there(&|| {
            glBindRenderbuffer(GL_RENDERBUFFER, colour as u32);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB565, 64, 64);
        });
    });
    r.step("glDeleteRenderbuffers of the target in the other context", Built, || {
        there(&|| glDeleteRenderbuffers(1, &(colour as u32)));
    });
    glDeleteFramebuffers(1, &fbo);

    #[cfg(not(feature = "report-es2"))]
    group_es3_steps(r, &there);
}

/// The same for the objects that ES 3.0 adds.
#[cfg(not(feature = "report-es2"))]
unsafe fn group_es3_steps(r: &mut Run, there: &dyn Fn(&dyn Fn())) {
    use yakogl::gl::es3::*;
    framebuffer();
    program(VS, FS_TEXTURE);
    texture(11);
    let mut s = 0;
    glGenSamplers(1, &mut s);
    glBindSampler(0, s);
    glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_LINEAR as i32);
    r.step("a sampler object of the group", Repeated, || ());
    for (name, value) in [
        (GL_TEXTURE_MAG_FILTER, GL_NEAREST),
        (GL_TEXTURE_WRAP_T, GL_MIRRORED_REPEAT),
        (GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST),
    ] {
        r.step(&format!("glSamplerParameteri {name:#x} in the other context"), Built, || {
            there(&|| glSamplerParameteri(s, name, value as i32));
        });
    }
    r.step("glDeleteSamplers in the other context", Built, || there(&|| glDeleteSamplers(1, &s)));
    glBindSampler(0, 0);

    let q = program(
        "#version 300 es\nin vec4 p;\nin vec4 a;\nout vec4 v;\nvoid main() { gl_Position = p; v = a; }\n",
        "#version 300 es\nprecision highp float;\nin vec4 v;\nout vec4 c;\nuniform B { vec4 k; };\n\
         void main() { c = v * k; }\n",
    );
    glUniformBlockBinding(q, glGetUniformBlockIndex(q, c"B".as_ptr()), 0);
    let block = buffer(GL_UNIFORM_BUFFER, &numbers(4.0));
    glBindBufferBase(GL_UNIFORM_BUFFER, 0, block);
    for (call, k) in [("glBufferSubData", 0), ("glBufferData", 1), ("glDeleteBuffers", 2)] {
        r.step(&format!("{call} on a uniform block in the other context"), Always, || {
            there(&|| {
                glBindBuffer(GL_UNIFORM_BUFFER, block);
                let floats = numbers(-9.0);
                let (n, at) = data(&floats);
                match k {
                    0 => glBufferSubData(GL_UNIFORM_BUFFER, 0, 16, at),
                    1 => glBufferData(GL_UNIFORM_BUFFER, n, at, GL_STATIC_DRAW),
                    _ => glDeleteBuffers(1, &block),
                }
            });
        });
    }
}

/// Every step, with one of the two calls.
unsafe fn steps(r: &mut Run) {
    let plain = r.plain;
    let version = if cfg!(feature = "report-es2") { 2 } else { 3 };
    let (first, second) = (context(version, null_mut()), context(version, null_mut()));
    current(first);
    let s = scene();
    state_steps(r, s);
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    r.step("the window", Repeated, || ());
    /* kept beside the context's state: no field of it says so */
    #[cfg(not(feature = "report-es2"))]
    {
        r.step("the window's draw buffer none", Built, || glDrawBuffers(1, &GL_NONE));
        r.step("the window's draw buffer back", Built, || glDrawBuffers(1, &GL_BACK));
        r.step("the window's draw buffer back again", Repeated, || glDrawBuffers(1, &GL_BACK));
    }
    glBindFramebuffer(GL_FRAMEBUFFER, s[3]);
    glViewport(0, 0, 64, 64);
    glDepthRangef(0.0, 1.0);
    glDisable(GL_DEPTH_TEST);
    glDisable(GL_CULL_FACE);
    gone_steps(r, s);
    let p = s[0];
    r.step("nothing", Repeated, || ());
    r.step("a uniform", Repeated, || uniforms(p, 9.0));
    if r.indexed() {
        draw_steps(r, s);
    } else {
        sequence_steps(r, s);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, s[2]);
    }
    array_steps(r, s);
    place_steps(r, s);
    buffer_steps(r, s);
    between_steps(r, s);
    #[cfg(not(feature = "report-es2"))]
    target_steps(r, s);
    #[cfg(not(feature = "report-es2"))]
    instance_steps(r, s);
    uniform_steps(r, s);
    client_steps(r, s);
    texture_steps(r, s);
    #[cfg(not(feature = "report-es2"))]
    es3_steps(r, s);
    name_steps(r, s);
    glUseProgram(s[0]);
    glBindBuffer(GL_ARRAY_BUFFER, s[1]);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, s[2]);
    arrays(0);
    /* two contexts in turn, whose objects have the same names */
    current(second);
    let t = scene();
    assert_eq!(s, t);
    uniforms(t[0], 77.0);
    r.changed.extend(["index", "group"]);
    r.step("another context", Built, || {
        current(first);
        glUseProgram(s[0]);
        glBindFramebuffer(GL_FRAMEBUFFER, s[3]);
        plain();
        current(second);
    });
    r.step("another context's draw between two", Repeated, || {
        plain();
        current(first);
        plain();
    });
    if r.indexed() {
        long_steps(r, s);
    } else {
        long_sequence(r, s);
    }
    let dpy = eglGetDisplay(null_mut());
    let gone = |(ctx, surf)| assert_eq!((eglDestroyContext(dpy, ctx), eglDestroySurface(dpy, surf)), (1, 1));
    /* the library has room for two contexts */
    gone(second);
    let beside = context(version, first.0);
    group_steps(r, s, first, beside);
    assert_eq!(eglMakeCurrent(dpy, null_mut(), null_mut(), null_mut()), 1);
    gone(first);
    gone(beside);
    let left: Vec<_> = DRAW_STATE.iter().filter(|f| !r.changed.contains(f)).copied().collect();
    /* an arch-7 window has one sample; the ES 2.0 report has no ES 3.0 enables */
    let expected: &[&str] = if cfg!(feature = "report-es2") {
        &["default_samples", "primitive_restart", "rasterizer_discard"]
    } else {
        &["default_samples"]
    };
    assert_eq!(left, expected, "state that no step changes");
    /* what has no value with which a draw leaves nothing */
    const SEEN: &[&str] = &[
        "index",
        "group",
        "default_samples",
        "depth_range",
        "blend_eq",
        "blend_eq_a",
        "blend_color",
        "front_face",
        "stencil_ref",
        "stencil_mask",
        "stencil_sfail",
        "stencil_dpfail",
        "stencil_dppass",
        "stencil_back_ref",
        "stencil_back_mask",
        "stencil_back_sfail",
        "stencil_back_dpfail",
        "stencil_back_dppass",
        "line_width",
        "polygon_offset_fill",
        "polygon_offset_factor",
        "polygon_offset_units",
        "sample_alpha_to_coverage",
        "primitive_restart",
    ];
    let left: Vec<_> = DRAW_STATE.iter().filter(|f| !r.gone.contains(f) && !SEEN.contains(f)).copied().collect();
    let expected: &[&str] = if cfg!(feature = "report-es2") { &["rasterizer_discard"] } else { &[] };
    assert_eq!(left, expected, "state that no step gives a value that leaves nothing");
}

/// The list, and its text: a part a step, each the bytes of the memory after
/// it.
fn list(repeats: bool) -> String {
    mock_g31::install();
    let mut out = String::new();
    draw_repeats(repeats);
    for plain in [elements as unsafe fn(), sequence] {
        let mut r = Run { repeats, plain, out, changed: Vec::new(), gone: Vec::new() };
        // SAFETY: EGL's and GL's calls on this thread, their pointers live.
        unsafe { steps(&mut r) };
        out = r.out;
    }
    out
}

#[test]
fn a_repeated_draw_leaves_the_bytes_of_a_built_one() {
    if let Ok(run) = std::env::var(RUN) {
        std::fs::write(std::env::var(format!("{RUN}_OUT")).unwrap(), list(run == "1")).unwrap();
        return;
    }
    let [repeated, built] = ["1", "0"].map(|run| {
        let out = std::env::temp_dir().join(format!("jm_draw_repeat.{}.{run}", std::process::id()));
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_repeated_draw_leaves_the_bytes_of_a_built_one", "--nocapture"])
            .envs([(RUN, run), (concat!("JM_DRAW_REPEAT_RUN", "_OUT"), out.to_str().unwrap())])
            .status()
            .unwrap();
        assert!(status.success(), "the run with {RUN}={run}");
        let text = std::fs::read_to_string(&out).unwrap();
        std::fs::remove_file(out).unwrap();
        text
    });
    let steps = |s: &str| s.split("== ").map(str::to_string).collect::<Vec<_>>();
    let (repeated, built) = (steps(&repeated), steps(&built));
    assert_eq!(repeated.len(), built.len());
    assert!(repeated.len() > 60);
    for (a, b) in repeated.iter().zip(&built) {
        let name = a.lines().next().unwrap_or_default();
        let differ: Vec<_> = a.lines().zip(b.lines()).filter(|(a, b)| a != b).take(4).collect();
        assert!(a == b, "{name}: {differ:#?}");
    }
}
