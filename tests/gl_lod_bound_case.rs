// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! gl_test case 284 (`lodbound`, driver/tools/pvrlab/gl_test_lod_bound.inc)
//! against `src/gl/lod_bound.rs`: the level bounds in the case's table are
//! the ones the module computes for the draws the case makes.
//!
//! The case's file is compiled as it is, behind a stand-in for the GL calls
//! it makes, and run. Each draw hands this test the uniforms, the vertices,
//! the texture's levels and the filter in force. From those the module's
//! bound is computed and compared with the table's `rho` and `bound`, so a
//! change of either side alone fails here. The vertex and fragment shader are
//! encoded by hand as `mag_proof`'s expressions, and their text is pinned.
//!
//! The stand-in also draws, as a GPU with a given rho and LOD error would, to
//! show what the case can tell apart: it passes on every GPU the bound holds
//! for and fails on those that need a wider `LOD_MARGIN` or `SpecUpper`.
//! Nothing here says what a real GPU does; only a board run does.
//!
//! gate: test host-test,gpu-powervr
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr --test gl_lod_bound_case
//! ```
#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../src/gl/mag_proof.rs"]
mod mag_proof;

#[allow(dead_code)]
#[path = "../src/gl/lod_bound.rs"]
mod lod_bound;

use core::any::Any;
use core::ffi::{c_char, c_int, c_void, CStr};
use lod_bound::*;
use mag_proof::{
    AttribSource, DrawState, Expr, FragmentStage, Program, TextureSize, UniformValue, VertexStage, Viewport,
};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

// ---- the case, compiled behind a stand-in GL ----

/// What the case needs of gl_test.c and of GL. A call it does not know does
/// not link (`-Wl,-z,defs`).
const SHIM: &str = r#"
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <GLES2/gl2.h>

struct seen {
	const char *vs, *fs;
	float uniform[4][2];            /* u_px, u_py, u_tx, u_ty */
	const float *quad;              /* six vec2 */
	uint32_t colour[16], size[16];  /* each level's one colour and side */
	int levels, min, mag, view[4];
};
typedef void (*draw_fn)(void *to, const struct seen *s, uint32_t *px);
typedef void (*line_fn)(void *to, const char *line);

static struct seen g;
static draw_fn g_draw;
static line_fn g_line;
static void *g_to;
static uint32_t g_px[256 * 256];
static GLuint g_tex;
static GLenum g_error;

static void line(const char *f, ...) __attribute__((format(printf, 1, 2)));
static void line(const char *f, ...)
{
	char b[512];
	va_list ap;

	va_start(ap, f);
	vsnprintf(b, sizeof(b), f, ap);
	va_end(ap);
	g_line(g_to, b);
}
#define pr_info line
#define BAD(c) do { if (c) { line("stand-in: %s: %s", __func__, #c); g_error = GL_INVALID_OPERATION; } } while (0)

static bool gl_test_check(bool ok, uint32_t got, uint32_t want) { (void)got; (void)want; return ok; }
static void free_all_objects(void) {}
static bool check_gl_error(const char *w) { (void)w; return g_error == GL_NO_ERROR; }
static GLuint link_program(const char *vs, const char *fs) { g.vs = vs; g.fs = fs; return 1; }

static const char *const uniforms[] = { "u_px", "u_py", "u_tx", "u_ty", "u_tex" };
GLint glGetUniformLocation(GLuint p, const GLchar *n)
{
	for (int i = 0; i < 5; i++)
		if (p == 1 && !strcmp(n, uniforms[i]))
			return i;
	return -1;
}
void glUniform1i(GLint l, GLint v) { BAD(l != 4 || v != 0); }
void glUniform2f(GLint l, GLfloat x, GLfloat y)
{
	BAD(l < 0 || l > 3);
	g.uniform[l & 3][0] = x;
	g.uniform[l & 3][1] = y;
}
GLint glGetAttribLocation(GLuint p, const GLchar *n) { return p == 1 && !strcmp(n, "a_pos") ? 0 : -1; }
void glVertexAttribPointer(GLuint i, GLint n, GLenum t, GLboolean norm, GLsizei stride, const void *p)
{
	BAD(i != 0 || n != 2 || t != GL_FLOAT || norm || stride);
	g.quad = p;
}
void glEnableVertexAttribArray(GLuint i) { BAD(i != 0); }
void glDisableVertexAttribArray(GLuint i) { BAD(i != 0); }
void glBindBuffer(GLenum t, GLuint b) { BAD(t != GL_ARRAY_BUFFER || b != 0); }
void glGenTextures(GLsizei n, GLuint *t) { for (GLsizei i = 0; i < n; i++) t[i] = 1 + (GLuint)i; }
void glDeleteTextures(GLsizei n, const GLuint *t) { (void)n; (void)t; }
void glGenFramebuffers(GLsizei n, GLuint *f) { BAD(n != 1); *f = 1; }
void glDeleteFramebuffers(GLsizei n, const GLuint *f) { (void)n; (void)f; }
void glBindFramebuffer(GLenum t, GLuint f) { (void)t; (void)f; }
void glBindTexture(GLenum t, GLuint n) { BAD(t != GL_TEXTURE_2D); g_tex = n; }
void glFramebufferTexture2D(GLenum t, GLenum a, GLenum tt, GLuint n, GLint l)
{
	BAD(t != GL_FRAMEBUFFER || a != GL_COLOR_ATTACHMENT0 || tt != GL_TEXTURE_2D || n != 2 || l);
}
GLenum glCheckFramebufferStatus(GLenum t) { (void)t; return GL_FRAMEBUFFER_COMPLETE; }
/* texture 1 is the sampled one, texture 2 the target */
void glTexImage2D(GLenum t, GLint l, GLint i, GLsizei w, GLsizei h, GLint b, GLenum f, GLenum ty, const void *p)
{
	const uint32_t *px = p;

	BAD(t != GL_TEXTURE_2D || i != GL_RGBA || f != GL_RGBA || ty != GL_UNSIGNED_BYTE || b || w != h);
	if (g_tex == 2) {
		BAD(w != 256 || l || p);
		return;
	}
	BAD(l != g.levels || l > 15 || !p);
	for (GLsizei k = 1; k < w * h; k++)
		if (px[k] != px[0]) {
			BAD("a level of more than one colour");
			break;
		}
	g.colour[l & 15] = px[0];
	g.size[l & 15] = (uint32_t)w;
	g.levels = l + 1;
}
void glTexParameteri(GLenum t, GLenum n, GLint v)
{
	(void)t;
	if (g_tex == 2)
		return;
	BAD(n != GL_TEXTURE_MIN_FILTER && n != GL_TEXTURE_MAG_FILTER);
	*(n == GL_TEXTURE_MIN_FILTER ? &g.min : &g.mag) = v;
}
void glViewport(GLint x, GLint y, GLsizei w, GLsizei h)
{
	g.view[0] = x; g.view[1] = y; g.view[2] = w; g.view[3] = h;
}
void glDisable(GLenum c) { BAD(c != GL_DITHER); }
void glClearColor(GLfloat r, GLfloat gr, GLfloat b, GLfloat a) { BAD(r || gr || b || a); }
void glClear(GLbitfield m) { BAD(m != GL_COLOR_BUFFER_BIT); memset(g_px, 0, sizeof(g_px)); }
void glUseProgram(GLuint p) { (void)p; }
void glDeleteProgram(GLuint p) { (void)p; }
void glDrawArrays(GLenum m, GLint first, GLsizei n)
{
	BAD(m != GL_TRIANGLES || first || n != 6);
	g_draw(g_to, &g, g_px);
}
void glReadPixels(GLint x, GLint y, GLsizei w, GLsizei h, GLenum f, GLenum t, void *p)
{
	BAD(x || y || w != 256 || h != 256 || f != GL_RGBA || t != GL_UNSIGNED_BYTE);
	if (w == 256 && h == 256)
		memcpy(p, g_px, sizeof(g_px));
}

#include "gl_test_lod_bound.inc"

int shim_run(draw_fn draw, line_fn l, void *to)
{
	memset(&g, 0, sizeof(g));
	g_error = GL_NO_ERROR;
	g_draw = draw;
	g_line = l;
	g_to = to;
	return case_lodbound();
}
/* Draw n of the run, in the case's order: its row and its filter. */
int shim_row(uint32_t n, const char **name, float *rho, uint32_t *bound)
{
	const struct lb_draw *d = &lb_draws[n / LB_FILTERS % LB_DRAWS];

	*name = d->name;
	*rho = d->rho;
	*bound = d->bound[n % LB_FILTERS];
	return (int)(LB_DRAWS * LB_FILTERS);
}
"#;

/// `struct seen` of the shim.
#[repr(C)]
struct Seen {
    vs: *const c_char,
    fs: *const c_char,
    uniform: [[f32; 2]; 4],
    quad: *const f32,
    colour: [u32; 16],
    size: [u32; 16],
    levels: c_int,
    min: c_int,
    mag: c_int,
    view: [c_int; 4],
}

type DrawFn = unsafe extern "C" fn(*mut c_void, *const Seen, *mut u32);
type LineFn = unsafe extern "C" fn(*mut c_void, *const c_char);
type RunFn = unsafe extern "C" fn(DrawFn, LineFn, *mut c_void) -> c_int;
type RowFn = unsafe extern "C" fn(u32, *mut *const c_char, *mut f32, *mut u32) -> c_int;

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// The shim's two entry points. Its GL state is one set of statics: a run
/// holds `RUN`.
fn case() -> (RunFn, RowFn) {
    static L: OnceLock<(usize, usize)> = OnceLock::new();
    let (run, row) = *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gl_lod_bound_case");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let stem = dir.join(format!("shim-{}", std::process::id()));
        let (c, so) = (stem.with_extension("c"), stem.with_extension("so"));
        std::fs::write(&c, SHIM).expect("the shim is written");
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=gnu11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            /* its GL calls are its own, whatever else the process has loaded */
            .args(["-Wl,-Bsymbolic", "-Wl,-z,defs", "-Iinclude", "-Idriver/tools/pvrlab"])
            .arg(&c)
            .arg("-o")
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "gl_test_lod_bound.inc builds");
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a library this test just built (RTLD_NOW), and two names in it.
        let (h, run, row) = unsafe {
            let h = dlopen(path.as_ptr(), 2);
            assert!(!h.is_null(), "the shim loads");
            (h, dlsym(h, c"shim_run".as_ptr()), dlsym(h, c"shim_row".as_ptr()))
        };
        assert!(!h.is_null() && !run.is_null() && !row.is_null());
        let _ = (std::fs::remove_file(&so), std::fs::remove_file(&c));
        (run as usize, row as usize)
    });
    // SAFETY: the shim defines both with these signatures.
    unsafe { (std::mem::transmute::<usize, RunFn>(run), std::mem::transmute::<usize, RowFn>(row)) }
}

static RUN: Mutex<()> = Mutex::new(());

/// One line of the case's table, for one filter.
struct Row {
    name: String,
    rho: f64,
    bound: u32,
}

fn rows() -> Vec<Row> {
    let (_, row) = case();
    let get = |n: u32| {
        let (mut name, mut rho, mut bound) = (core::ptr::null(), 0.0, 0);
        // SAFETY: live out pointers; the name is a literal of the shim.
        let (count, name) = unsafe {
            let count = row(n, &mut name, &mut rho, &mut bound);
            (count as u32, CStr::from_ptr(name).to_str().unwrap().to_string())
        };
        (count, Row { name, rho: rho as f64, bound })
    };
    (0..get(0).0).map(|n| get(n).1).collect()
}

// ---- the draws as the module sees them ----

/// A draw as the case made it.
#[derive(Clone, Debug)]
struct Draw {
    uniform: [[f64; 2]; 4],
    quad: Vec<Vec<f64>>,
    levels: Vec<(u32, u32)>,
    filter: MinFilter,
}

impl Draw {
    fn read(s: &Seen) -> Draw {
        // SAFETY: the shim passes the case's literals and its twelve floats.
        let (vs, fs, quad) =
            unsafe { (CStr::from_ptr(s.vs), CStr::from_ptr(s.fs), core::slice::from_raw_parts(s.quad, 12)) };
        assert_eq!(vs.to_str().unwrap(), VS, "program() encodes this text");
        assert_eq!(fs.to_str().unwrap(), FS, "program() encodes this text");
        assert_eq!(s.view, [0, 0, DST as c_int, DST as c_int]);
        // With GL_LINEAR a NEAREST_MIPMAP_* filter magnifies up to an LOD of
        // 0.5 (ES 2.0.25 3.7.8) and would hide a level.
        assert_eq!(s.mag, 0x2600, "GL_NEAREST");
        Draw {
            uniform: s.uniform.map(|u| u.map(f64::from)),
            quad: quad.chunks(2).map(|v| v.iter().map(|&x| x as f64).collect()).collect(),
            levels: (0..s.levels as usize).map(|i| (s.size[i], s.colour[i])).collect(),
            filter: match s.min {
                0x2701 => MinFilter::LinearMipmapNearest,
                0x2702 => MinFilter::NearestMipmapLinear,
                0x2703 => MinFilter::LinearMipmapLinear,
                other => panic!("min filter 0x{other:x}"),
            },
        }
    }

    fn linear(&self) -> bool {
        self.filter != MinFilter::LinearMipmapNearest
    }

    /// src/gl/lod_bound.rs on this draw.
    fn bound(&self, rho_model: RhoModel) -> (u32, f64) {
        let uniforms = ["u_px", "u_py", "u_tx", "u_ty"]
            .iter()
            .zip(&self.uniform)
            .map(|(n, u)| (n.to_string(), UniformValue::Vec(u.to_vec())))
            .collect();
        let side = self.levels[0].0;
        let draw = DrawState {
            viewport: Viewport { width: DST, height: DST },
            attributes: BTreeMap::from([("a_pos".to_string(), AttribSource::Vertices(self.quad.clone()))]),
            uniforms,
            texture: TextureSize { width: side, height: side },
        };
        let state = LodState { rho_model, ..LodState::es2(self.filter) };
        match bound_highest_level(&program(), "u_tex", &draw, &state) {
            LodBound::Highest { level, rho_bound } => (level, rho_bound),
            LodBound::Unknown(why) => panic!("no bound: {why:?}"),
        }
    }

    /// The attribute at window position (x, y), and the texels a pixel
    /// (du/dx, dv/dx, du/dy, dv/dy).
    fn inverse(&self) -> (impl Fn(f64, f64) -> [f64; 2], [f64; 4]) {
        let half = DST as f64 / 2.0;
        let [px, py, tx, ty] = self.uniform;
        let (a, b, c, d) = (px[0] * half, py[0] * half, px[1] * half, py[1] * half);
        let det = a * d - b * c;
        let m = [d / det, -b / det, -c / det, a / det];
        let size = self.levels[0].0 as f64;
        let g = |k: usize, col: usize| (m[col] * tx[k] + m[2 + col] * ty[k]) * size;
        let at = move |x: f64, y: f64| {
            let (x, y) = (x - half, y - half);
            [m[0] * x + m[1] * y, m[2] * x + m[3] * y]
        };
        (at, [g(0, 0), g(1, 0), g(0, 1), g(1, 1)])
    }
}

const DST: u32 = 256;

const VS: &str = "attribute vec2 a_pos;
uniform vec2 u_px;
uniform vec2 u_py;
uniform vec2 u_tx;
uniform vec2 u_ty;
varying vec2 v_uv;
void main() {
    v_uv = a_pos.x * u_tx + a_pos.y * u_ty + vec2(0.5);
    gl_Position = vec4(a_pos.x * u_px + a_pos.y * u_py, 0.0, 1.0);
}
";

const FS: &str = "precision highp float;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv);
}
";

/// `VS` and `FS` as `mag_proof`'s expressions.
fn program() -> Program {
    let add = |a, b| Expr::Add(Box::new(a), Box::new(b));
    let term = |i: usize, u: &str| {
        let pos = Expr::Attribute("a_pos".into(), 2);
        Expr::Mul(Box::new(Expr::Swizzle(Box::new(pos), vec![i])), Box::new(Expr::Uniform(u.into())))
    };
    let uv = add(add(term(0, "u_tx"), term(1, "u_ty")), Expr::Const(vec![0.5, 0.5]));
    Program {
        vertex: VertexStage {
            varyings: vec![("v_uv".into(), uv)],
            position: Expr::Construct(vec![add(term(0, "u_px"), term(1, "u_py")), Expr::Const(vec![0.0, 1.0])]),
        },
        fragment: FragmentStage {
            outputs: vec![Expr::Texture2D {
                sampler: "u_tex".into(),
                coord: Box::new(Expr::Varying("v_uv".into())),
                bias: None,
                lod: None,
            }],
        },
    }
}

// ---- a GPU ----

/// How a GPU takes rho from the texel gradient.
#[derive(Clone, Copy, Debug)]
enum Rho {
    /// The specification's ideal, the longer axis' length.
    Ideal,
    /// The longer axis' |du| + |dv|: the most `RhoModel::AxisLength` allows.
    AxisSum,
    /// max(m_u, m_v): the least the specification allows.
    SpecLeast,
    /// m_u + m_v: the most the specification allows.
    SpecMost,
}

/// From the exact LOD to the one the unit uses.
type Lod = fn(f64) -> f64;

#[derive(Clone, Copy)]
struct Gpu {
    rho: Rho,
    lod: Lod,
    draws: bool,
}

const EXACT: Gpu = Gpu { rho: Rho::Ideal, lod: |l| l, draws: true };

/// Rounded to the nearest 2^-bits.
fn fixed(l: f64, bits: i32) -> f64 {
    let one = 2f64.powi(bits);
    (l * one).round() / one
}

impl Gpu {
    fn picture(&self, d: &Draw, px: &mut [u32]) {
        if !self.draws {
            return;
        }
        let (at, [ux, vx, uy, vy]) = d.inverse();
        let (mu, mv) = (ux.abs().max(uy.abs()), vx.abs().max(vy.abs()));
        let rho = match self.rho {
            Rho::Ideal => ux.hypot(vx).max(uy.hypot(vy)),
            Rho::AxisSum => (ux.abs() + vx.abs()).max(uy.abs() + vy.abs()),
            Rho::SpecLeast => mu.max(mv),
            Rho::SpecMost => mu + mv,
        };
        let last = d.levels.len() - 1;
        let lod = (self.lod)(rho.log2()).clamp(0.0, last as f64);
        // The two levels blended and the second one's weight.
        let (k, w) = if d.linear() {
            (lod.floor() as usize, lod.fract())
        } else if lod <= 0.0 {
            (0, 0.0)
        } else {
            // ES 3.0's rule: at k + 0.5 the higher level, as level_for_rho
            // has to assume.
            (((lod + 0.5).floor() as usize).min(last), 0.0)
        };
        let (a, b) = (d.levels[k].1.to_le_bytes(), d.levels[(k + 1).min(last)].1.to_le_bytes());
        let colour =
            u32::from_le_bytes(core::array::from_fn(|i| (a[i] as f64 * (1.0 - w) + b[i] as f64 * w).round() as u8));
        for (i, p) in px.iter_mut().enumerate() {
            let [x, y] = at((i % DST as usize) as f64 + 0.5, (i / DST as usize) as f64 + 0.5);
            if x.abs() <= 1.0 && y.abs() <= 1.0 {
                *p = colour;
            }
        }
    }
}

struct Run {
    gpu: Gpu,
    draws: Vec<Draw>,
    lines: Vec<String>,
    /// A panic in `on_draw`, which must not unwind through the C.
    panic: Option<Box<dyn Any + Send>>,
}

unsafe extern "C" fn on_draw(to: *mut c_void, s: *const Seen, px: *mut u32) {
    // SAFETY: `to` is run()'s Run; the shim passes its live state and target.
    let (run, s, px) =
        unsafe { (&mut *to.cast::<Run>(), &*s, core::slice::from_raw_parts_mut(px, (DST * DST) as usize)) };
    if run.panic.is_none() {
        run.panic = catch_unwind(AssertUnwindSafe(|| {
            let d = Draw::read(s);
            run.gpu.picture(&d, px);
            run.draws.push(d);
        }))
        .err();
    }
}

unsafe extern "C" fn on_line(to: *mut c_void, line: *const c_char) {
    // SAFETY: as above; a NUL-terminated line.
    let (run, line) = unsafe { (&mut *to.cast::<Run>(), CStr::from_ptr(line)) };
    run.lines.push(line.to_str().unwrap().trim_end().to_string());
}

/// The case on `gpu`: whether it passed, its draws and its lines.
fn run(gpu: Gpu) -> (bool, Vec<Draw>, Vec<String>) {
    let _one = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = Run { gpu, draws: Vec::new(), lines: Vec::new(), panic: None };
    // SAFETY: the callbacks take the Run passed here, alive for the call.
    let rc = unsafe { case().0(on_draw, on_line, (&raw mut r).cast()) };
    if let Some(p) = r.panic {
        resume_unwind(p);
    }
    assert!(!r.lines.iter().any(|l| l.starts_with("stand-in")), "{:#?}", r.lines);
    (rc == 0, r.draws, r.lines)
}

// ---- the tests ----

#[test]
fn the_tables_bounds_are_the_modules() {
    let (_, draws, _) = run(EXACT);
    let rows = rows();
    assert_eq!(draws.len(), rows.len(), "one draw a row and filter");
    let mut wrong = Vec::new();
    for (d, r) in draws.iter().zip(&rows) {
        let (level, rho) = d.bound(RhoModel::AxisLength);
        if level != r.bound || (rho - r.rho).abs() > 2e-6 {
            wrong.push(format!(
                "{}, {:?}: rho {} bound {} in the table; lod_bound.rs: rho {rho:.7} bound {level}",
                r.name, d.filter, r.rho, r.bound
            ));
        }
        // What the picture can show: 3 stands for every level from 3 up.
        assert!(r.bound < 3, "{}: a level above the bound has a colour of its own", r.name);
    }
    assert!(wrong.is_empty(), "the case and src/gl/lod_bound.rs differ:\n{}", wrong.join("\n"));
}

#[test]
fn every_quad_is_a_square_inside_the_target() {
    for d in run(EXACT).1 {
        let [[a, b], [c, e], ..] = d.uniform;
        let side = a.hypot(b) * DST as f64;
        // The case's cos and sin are a rotation's: the side stays whole.
        assert!((side - side.round()).abs() < 2e-4, "{d:?}: side {side}");
        assert!((a - e).abs() < 1e-7 && (b + c).abs() < 1e-7, "{d:?}");
        assert!(a.abs() + c.abs() <= 1.0 && b.abs() + e.abs() <= 1.0, "{d:?}");
    }
}

#[test]
fn each_level_has_a_channel_of_its_own() {
    let (_, draws, _) = run(EXACT);
    for d in &draws {
        let sizes: Vec<u32> = d.levels.iter().map(|l| l.0).collect();
        assert_eq!(sizes, [256, 128, 64, 32, 16, 8, 4, 2, 1], "a full chain");
        for (i, l) in d.levels.iter().enumerate() {
            assert_eq!(l.1, 0xff << (8 * i.min(3)), "level {i}");
        }
    }
}

#[test]
fn the_rows_named_under_are_just_below_a_border() {
    let (_, draws, _) = run(EXACT);
    let rows = rows();
    let filters = rows.iter().take_while(|r| r.name == rows[0].name).count();
    let mut seen = 0;
    for (d, r) in draws.chunks(filters).zip(rows.chunks(filters)) {
        if r[0].name.contains("under") {
            let crosses = d.iter().zip(r).any(|(d, r)| {
                level_for_rho(r.rho * 2f64.powf(0.002), &LodState::es2(d.filter), d.levels.len() as u32 - 1) > r.bound
            });
            assert!(crosses, "{}: 0.002 of a level more does not move the bound", r[0].name);
            seen += 1;
        }
    }
    assert!(seen > 0);
}

#[test]
fn the_case_passes_on_every_gpu_the_bound_holds_for() {
    for rho in [Rho::Ideal, Rho::AxisSum, Rho::SpecLeast] {
        let lods: [(&str, Lod); 6] = [
            ("exact", |l| l),
            ("8 bits", |l| fixed(l, 8)),
            ("4 bits", |l| fixed(l, 4)),
            ("3 bits", |l| fixed(l, 3)),
            ("+0.06", |l| l + 0.06),
            ("-0.06", |l| l - 0.06),
        ];
        for (name, lod) in lods {
            // An LOD that is too low on top of the least rho is no GPU the
            // `least` column is about.
            if matches!(rho, Rho::SpecLeast) && name == "-0.06" {
                continue;
            }
            let (ok, _, lines) = run(Gpu { rho, lod, draws: true });
            assert!(ok, "{rho:?}, LOD {name}: {lines:#?}");
        }
    }
}

/// The case's failing lines on `gpu`, as (draw, filter).
fn failures(gpu: Gpu, verdict: &str) -> Vec<String> {
    let (ok, _, lines) = run(gpu);
    assert!(!ok, "the case passes: {lines:#?}");
    let f: Vec<String> = lines.into_iter().filter(|l| l.contains(verdict)).collect();
    assert!(!f.is_empty(), "no line says {verdict}");
    f
}

#[test]
fn a_gpu_with_the_specifications_largest_rho_fails() {
    // What README.md says tells this GPU from one with a large LOD error:
    // the quads along the axes fail, by most of a level.
    let f = failures(Gpu { rho: Rho::SpecMost, ..EXACT }, "FAIL above the bound");
    for row in
        ["1:1, LINEAR_MIPMAP_NEAREST", "under level 0's, LINEAR_MIPMAP_LINEAR", "under 2:1, LINEAR_MIPMAP_LINEAR"]
    {
        assert!(f.iter().any(|l| l.contains(&format!("lodbound: {row}:"))), "{row}: {f:#?}");
    }
    assert!(f.iter().any(|l| l.contains("under 2:1, LINEAR_MIPMAP_LINEAR") && l.contains(": 0/16/239/0 of 255")));
    // SpecUpper is the model that holds there.
    for d in run(EXACT).1 {
        let (_, [ux, vx, uy, vy]) = d.inverse();
        let most = ux.abs().max(uy.abs()) + vx.abs().max(vy.abs());
        assert!(d.bound(RhoModel::SpecUpper).1 >= most - 1e-9);
    }
}

#[test]
fn a_lod_error_above_the_margin_fails() {
    // At the ideal rho the quads along the axes show it ...
    let f = failures(Gpu { lod: |l| l + 0.07, ..EXACT }, "FAIL above the bound");
    assert!(f.iter().any(|l| l.contains("lodbound: under 2:1, LINEAR_MIPMAP_LINEAR:")), "{f:#?}");
    assert!(!f.iter().any(|l| l.contains(" deg ")), "{f:#?}");
    // ... and at the largest rho of the model the rotated ones too.
    let f = failures(Gpu { rho: Rho::AxisSum, lod: |l| l + 0.07, draws: true }, "FAIL above the bound");
    for turn in ["45 deg", "22.5 deg"] {
        assert!(f.iter().any(|l| l.contains(&format!("{turn} under 2:1, LINEAR_MIPMAP_LINEAR:"))), "{f:#?}");
    }
    // An LOD of 2 fractional bits crosses only where the nearest level
    // changes: a trilinear fetch rounded up to a whole level gives the next
    // one no weight.
    let f = failures(Gpu { lod: |l| fixed(l, 2), ..EXACT }, "FAIL above the bound");
    assert!(f.iter().all(|l| l.contains("LINEAR_MIPMAP_NEAREST:")), "{f:#?}");
}

#[test]
fn a_gpu_that_never_minifies_or_draws_nothing_fails() {
    failures(Gpu { lod: |_| 0.0, ..EXACT }, "FAIL no minification");
    failures(Gpu { draws: false, ..EXACT }, "BAD PICTURE");
}

#[test]
fn level_ones_weight_in_the_steepest_terrain_row_tells_the_lod_bits() {
    // README.md's table: log2(1 + 8/600) is 0.0191 of a level.
    let weight = |lod: fn(f64) -> f64| -> String {
        let (_, _, lines) = run(Gpu { lod, ..EXACT });
        let l = lines.iter().find(|l| l.contains("terrain tilt-shift V, LINEAR_MIPMAP_LINEAR:")).unwrap();
        l.split("in a pixel: ").nth(1).unwrap().split('/').nth(1).unwrap().to_string()
    };
    assert_eq!(weight(|l| fixed(l, 4)), "0");
    assert_eq!(weight(|l| fixed(l, 5)), "8");
    assert_eq!(weight(|l| fixed(l, 6)), "4");
    assert_eq!(weight(|l| fixed(l, 7)), "4");
    assert_eq!(weight(|l| fixed(l, 8)), "5");
    assert_eq!(weight(|l| l), "5");
}
