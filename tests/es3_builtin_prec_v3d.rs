// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 54 dEQP-GLES3 `shaders.builtin_functions.precision` Fails of the Pi 4
//! (V3D) at 02a2ed23 (images S03a4b, S03a5b, S03a7b;
//! `tools/cts/log/2026-11-pi4-gles3-02a2ed23-aborts-b/`), plan #428 item
//! fix-builtin. HOST-ONLY.
//!
//! The cases are `matrixcompmult`, `outerproduct` and `transpose` of `mat4`,
//! `mat4x2` and `mat4x3`, at lowp, mediump and highp, in the vertex and the
//! fragment stage (3 x 3 x 3 x 2 = 54). dEQP reports them as "Shader
//! compilation failed at glsBuiltinPrecisionTests.cpp:4967", but the V3D
//! compiler builds every one of them: the refusal is the GL core's link
//! check, `link error: fragment output at location 3 ends at 4, beyond the 3
//! draw buffers` (src/gl/program.rs). The shader executor writes a result
//! with four columns as four `uvecN` outputs at locations 0..3, and V3D
//! answered three draw targets (`DRAW_TARGETS`, src/core/backend.rs). That
//! limit was plan #368's (the mrt4 work, docs/notes/v3d-refusals.md section
//! G); V3D answers four since plan #505 (docs/notes/mrt4-v3d-pvr.md section
//! 6.2). This file holds the compiler's side of the same 54 programs, so
//! that nothing else stands between them and a Pass:
//!
//! - `all_54_programs_link_exactly_when_four_draw_targets_are_answered`:
//!   the verdict of the build's own count, through glCompileShader and
//!   glLinkProgram, for each of the 54: at 4 (the V3D's count) a link, at 3
//!   the board's old link error (the test follows `backend::draw_targets()`).
//! - `all_54_programs_link_with_four_draw_targets` (`test-knobs` only): the
//!   same programs with the count `v3d_debug_set_draw_targets(4)` answers
//!   (the board's `CONFIG_V3D_DEQP_MRT4` image calls the same knob).
//! - `all_54_programs_compute_their_values_on_the_qpu_interpreter`: each
//!   pair is compiled by the V3D back end (`compile_program`, four render
//!   targets) and run on the QPU interpreter (`v3d::sim`), the vertex shader
//!   first and its VPM rows handed to the fragment shader as the flat
//!   varyings they are. The 16 lanes' TLB words are compared bit for bit
//!   with the products (or the copies) computed in f32 on the CPU.
//!
//! The shaders are what VK-GL-CTS 93bca01's `glsShaderExecUtil.cpp` writes
//! for these specs (`generateVertexShader`, `generatePassthroughVertexShader`,
//! `generateFragmentShader`, `generatePassthroughFragmentShader` with
//! `useIntOutputs`, which ES contexts take: `hasFloatRenderTargets` is true
//! only for desktop GL).
//!
//! Without `test-knobs` the file runs in the V3D whole-suite row of
//! tools/check.sh; the knob test runs with the second line.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_builtin_prec_v3d
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs --test es3_builtin_prec_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::{CStr, CString};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::v3d::chain::{compile_program, Code, Prim, Target, V3dProgram};
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, VsInputs, LANES};
use yakogl::shaderc::online::{lower, sema};

/* ---- the 54 cases ------------------------------------------------------- */

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    MatrixCompMult,
    OuterProduct,
    Transpose,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StageKind {
    Vertex,
    Fragment,
}

/// A GLSL type: `cols` columns of `rows` components (a vector is one column).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ty {
    cols: usize,
    rows: usize,
}

impl Ty {
    fn glsl(self) -> String {
        match (self.cols, self.rows) {
            (1, r) => format!("vec{r}"),
            (c, r) if c == r => format!("mat{c}"),
            (c, r) => format!("mat{c}x{r}"),
        }
    }
    fn is_matrix(self) -> bool {
        self.cols > 1
    }
    fn len(self) -> usize {
        self.cols * self.rows
    }
}

#[derive(Clone, Copy, Debug)]
struct Case {
    op: Op,
    /// The result: 4 columns of 4, 2 or 3 rows (`mat4`, `mat4x2`, `mat4x3`).
    out: Ty,
    prec: &'static str,
    stage: StageKind,
}

impl Case {
    fn name(&self) -> String {
        let op = match self.op {
            Op::MatrixCompMult => "matrixcompmult",
            Op::OuterProduct => "outerproduct",
            Op::Transpose => "transpose",
        };
        let st = match self.stage {
            StageKind::Vertex => "vertex",
            StageKind::Fragment => "fragment",
        };
        format!("{op}.{}_{st}.{}", self.prec, self.out.glsl())
    }
    /// The argument types (glsBuiltinPrecisionTests.cpp: `MatrixCompMult`,
    /// `OuterProduct<Rows, Cols>` = (vecRows, vecCols), `Transpose` of the
    /// transposed type).
    fn inputs(&self) -> Vec<Ty> {
        let o = self.out;
        match self.op {
            Op::MatrixCompMult => vec![o, o],
            Op::OuterProduct => vec![Ty { cols: 1, rows: o.rows }, Ty { cols: 1, rows: o.cols }],
            Op::Transpose => vec![Ty { cols: o.rows, rows: o.cols }],
        }
    }
    fn statement(&self) -> &'static str {
        match self.op {
            Op::MatrixCompMult => "out0 = matrixCompMult(in0, in1);",
            Op::OuterProduct => "out0 = outerProduct(in0, in1);",
            Op::Transpose => "out0 = transpose(in0);",
        }
    }
}

fn cases() -> Vec<Case> {
    let mut v = Vec::new();
    for op in [Op::MatrixCompMult, Op::OuterProduct, Op::Transpose] {
        for prec in ["highp", "lowp", "mediump"] {
            for stage in [StageKind::Fragment, StageKind::Vertex] {
                for rows in [4, 2, 3] {
                    v.push(Case { op, out: Ty { cols: 4, rows }, prec, stage });
                }
            }
        }
    }
    assert_eq!(v.len(), 54);
    v
}

/* ---- the executor's shaders (glsShaderExecUtil.cpp at 93bca01) ----------- */

fn input_names(c: &Case) -> Vec<(String, Ty)> {
    c.inputs().into_iter().enumerate().map(|(i, t)| (format!("in{i}"), t)).collect()
}

/// `generateFragShaderOutputDecl` + `generateFragShaderOutAssign` for the one
/// matrix output `out0`, `useIntOutputs`: one `uvec<rows>` per column at
/// locations 0..cols.
fn frag_outputs(c: &Case, value: &str) -> (String, String) {
    let mut decl = String::new();
    let mut assign = String::new();
    for k in 0..c.out.cols {
        decl += &format!("layout(location = {k}) out highp uvec{} o_out0_{k};\n", c.out.rows);
        assign += &format!("\to_out0_{k} = floatBitsToUint({value}[{k}]);\n");
    }
    (decl, assign)
}

/// The fragment-stage executor: the passthrough vertex shader and the
/// fragment shader that runs the statement.
fn fragment_pair(c: &Case) -> (String, String) {
    let p = c.prec;
    let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\n");
    let mut body = String::new();
    for (n, t) in input_names(c) {
        vs += &format!("in {p} {} a_{n};\nflat out {p} {} vtx_out_{n};\n", t.glsl(), t.glsl());
        body += &format!("\tvtx_out_{n} = a_{n};\n");
    }
    vs += &format!("\nvoid main (void)\n{{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n{body}}}\n");

    let mut fs = String::from("#version 300 es\n");
    for (n, t) in input_names(c) {
        fs += &format!("flat in {p} {} vtx_out_{n};\n", t.glsl());
    }
    let (decl, assign) = frag_outputs(c, "out0");
    fs += &decl;
    fs += "\nvoid main (void)\n{\n";
    for (n, t) in input_names(c) {
        fs += &format!("\t{p} {} {n} = vtx_out_{n};\n", t.glsl());
    }
    fs += &format!("\t{p} {} out0;\n\t{}\n{assign}}}\n", c.out.glsl(), c.statement());
    (vs, fs)
}

/// The vertex-stage executor: the vertex shader that runs the statement and
/// hands `out0` on in a flat varying, and the passthrough fragment shader.
fn vertex_pair(c: &Case) -> (String, String) {
    let p = c.prec;
    let o = c.out.glsl();
    let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\n");
    for (n, t) in input_names(c) {
        vs += &format!("in {p} {} a_{n};\n", t.glsl());
    }
    vs += &format!("flat out {p} {o} vtx_out_out0;\n\nvoid main (void)\n{{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n\n");
    for (n, t) in input_names(c) {
        vs += &format!("\t{p} {} {n} = a_{n};\n", t.glsl());
    }
    vs += &format!("\t{p} {o} out0;\n\t{}\n\tvtx_out_out0 = out0;\n}}\n", c.statement());

    let (decl, assign) = frag_outputs(c, "vtx_out_out0");
    let fs = format!("#version 300 es\nflat in {p} {o} vtx_out_out0;\n{decl}\nvoid main (void)\n{{\n{assign}}}\n");
    (vs, fs)
}

fn pair(c: &Case) -> (String, String) {
    match c.stage {
        StageKind::Fragment => fragment_pair(c),
        StageKind::Vertex => vertex_pair(c),
    }
}

/* ---- a GL context on the host -------------------------------------------- */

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
    name: c"es3-builtin-prec-v3d".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: None,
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

/// One lock for the file: the GL context and the compiler's arenas are
/// shared by the tests.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The GL context, answering the build's own draw-target count.
fn context() -> MutexGuard<'static, ()> {
    let g = lock();
    #[cfg(feature = "test-knobs")]
    yakogl::v3d::debug::v3d_debug_set_draw_targets(0);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    g
}

/// Compile one stage through glCompileShader: the shader, or its info log.
fn gl_shader(ty: GLenum, text: &str) -> Result<GLuint, String> {
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source; the log buffer is
    // NUL-terminated by the GL.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok == 1 {
            return Ok(s);
        }
        let mut buf = [0 as c_char; 512];
        glGetShaderInfoLog(s, buf.len() as GLsizei, core::ptr::null_mut(), buf.as_mut_ptr());
        glDeleteShader(s);
        Err(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
    }
}

/// Compile and link the case's pair through the GL: (link status, info log),
/// or the compile log of a stage that did not compile.
fn gl_link(c: &Case) -> Result<(GLint, String), String> {
    let (vs, fs) = pair(c);
    let v = gl_shader(GL_VERTEX_SHADER, &vs).map_err(|e| format!("VS: {e}\n{vs}"))?;
    let f = gl_shader(GL_FRAGMENT_SHADER, &fs).map_err(|e| format!("FS: {e}\n{fs}"))?;
    // SAFETY: plain GL calls; the log buffer is NUL-terminated by the GL.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut buf = [0 as c_char; 512];
        glGetProgramInfoLog(p, buf.len() as GLsizei, core::ptr::null_mut(), buf.as_mut_ptr());
        glDeleteProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        Ok((ok, CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()))
    }
}

#[test]
fn all_54_programs_link_exactly_when_four_draw_targets_are_answered() {
    let _g = context();
    let n = backend::draw_targets();
    for c in cases() {
        let (ok, log) = gl_link(&c).unwrap_or_else(|e| panic!("{}: a stage did not compile: {e}", c.name()));
        if n >= 4 {
            assert_eq!(ok, 1, "{}: {n} draw targets, the four columns link: {log:?}", c.name());
        } else {
            assert_eq!(ok, 0, "{}: {n} draw targets, the fourth column must not link", c.name());
            let want = format!("fragment output at location 3 ends at 4, beyond the {n} draw buffers");
            assert!(log.contains(&want), "{}: the board's link error: {log:?}", c.name());
        }
    }
}

#[cfg(feature = "test-knobs")]
#[test]
fn all_54_programs_link_with_four_draw_targets() {
    let _g = context();
    yakogl::v3d::debug::v3d_debug_set_draw_targets(4);
    let mut bad = Vec::new();
    for c in cases() {
        match gl_link(&c) {
            Ok((1, _)) => {}
            Ok((_, log)) => bad.push(format!("{}: link: {log}", c.name())),
            Err(e) => bad.push(format!("{}: {e}", c.name())),
        }
    }
    yakogl::v3d::debug::v3d_debug_set_draw_targets(0);
    assert!(bad.is_empty(), "{} of 54 do not build:\n{}", bad.len(), bad.join("\n"));
}

/* ---- the V3D back end on the QPU interpreter ------------------------------ */

const TARGET: Target = Target { vpm_size: 65536 };

/// The uniform stream: constants as they are; the viewport scales and
/// offsets (contents 2..=5) 1.0.
fn uniforms_of(c: &Code<'_>) -> Vec<u32> {
    c.uniforms
        .iter()
        .map(|u| match u.contents {
            0 => u.data,
            2..=5 => 1.0f32.to_bits(),
            k => panic!("uniform contents {k} not modelled by this test"),
        })
        .collect()
}

/// Component `r` of column `k` of input `i`, lane `l`: distinct, no
/// denormals, signs mixed, and products that round in f32.
fn value(i: usize, k: usize, r: usize, l: usize) -> f32 {
    let base = 1.0 + 0.3 * i as f32 + 1.7 * k as f32 + 0.45 * r as f32 + 0.11 * l as f32;
    if (i + k + r).is_multiple_of(2) {
        base
    } else {
        -base / 3.0
    }
}

/// What the case writes for lane `l`: column-major, `out.len()` words,
/// computed in f32 on the CPU (matrixCompMult and outerProduct are one
/// multiply per component, transpose a copy).
fn expected(c: &Case, l: usize) -> Vec<u32> {
    let o = c.out;
    let mut w = Vec::with_capacity(o.len());
    for k in 0..o.cols {
        for r in 0..o.rows {
            let v = match c.op {
                Op::MatrixCompMult => value(0, k, r, l) * value(1, k, r, l),
                /* in0 is the column vector (rows), in1 the row vector (cols) */
                Op::OuterProduct => value(0, 0, r, l) * value(1, 0, k, l),
                /* in0 is the transposed type: its column r, row k */
                Op::Transpose => value(0, r, k, l),
            };
            w.push(v.to_bits());
        }
    }
    w
}

/// Run the vertex shader of `p` with the case's attributes and return the
/// VPM rows it wrote (row index -> lanes).
fn run_vs(c: &Case, p: &V3dProgram<'_>) -> Result<Vec<Option<[u32; LANES]>>, String> {
    /* Locations by declaration: a_position at 0, then each input's columns. */
    let position = [0.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits()];
    let mut by_loc_lanes: Vec<Vec<[u32; 4]>> = vec![vec![position; LANES]];
    for (i, t) in c.inputs().into_iter().enumerate() {
        for k in 0..t.cols {
            let lanes: Vec<[u32; 4]> = (0..LANES)
                .map(|l| core::array::from_fn(|r| if r < t.rows { value(i, k, r, l).to_bits() } else { 0 }))
                .collect();
            by_loc_lanes.push(lanes);
        }
    }
    let used: Vec<(u8, u8)> = p.attributes.iter().filter_map(|e| e.1.map(|r| (e.0, r))).collect();
    let mut rows: Vec<[u32; LANES]> = Vec::new();
    for (rec, &(loc, r)) in used.iter().enumerate() {
        assert_eq!(usize::from(r), rec, "records in ascending location: {:?}", p.attributes);
        let col = by_loc_lanes.get(usize::from(loc)).ok_or(format!("location {loc} beyond the declarations"))?;
        let size = usize::from(p.vs.vattr_sizes[rec]);
        rows.extend((0..size).map(|comp| -> [u32; LANES] { core::array::from_fn(|l| col[l][comp]) }));
    }
    let env = Env { threads: p.vs.threads, ..Env::default() };
    let o = sim::run(p.vs.code.words, &uniforms_of(&p.vs.code), &Inputs::Vertex(VsInputs { vpm: rows }), &env)
        .map_err(|e| format!("VS run: {e}"))?;
    Ok(o.vpm_out)
}

/// Run the case's pair: the vertex shader, its varying rows handed to the
/// fragment shader as flat inputs, and the fragment shader's TLB words per
/// render target (rt -> lane -> words).
fn run_case(c: &Case) -> Result<Vec<Vec<Vec<u32>>>, String> {
    let (vs, fs) = pair(c);
    let _g = lock();
    let mut mem = vec![0u8; 64 << 20];
    let a = Arena::new(&mut mem);
    let vsrc = a.alloc_str(&vs).expect("arena");
    let fsrc = a.alloc_str(&fs).expect("arena");
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, vsrc).map_err(|e| format!("VS lowers: {}", e.msg))?;
    let f = lower::compile_to_ir(&a, sema::Stage::Fragment, fsrc).map_err(|e| format!("FS lowers: {}", e.msg))?;
    let p =
        compile_program(&v.module, &f.module, Prim::Triangles, TARGET, &a).map_err(|e| format!("compile: {e:?}"))?;

    let want_rt = (1u8 << c.out.cols) - 1;
    if p.fs.rt_mask != want_rt {
        return Err(format!("rt_mask {:#x}, want {want_rt:#x}", p.fs.rt_mask));
    }
    let vpm = run_vs(c, &p)?;
    let n = p.fs.num_inputs as usize;
    if vpm.len() < n {
        return Err(format!("{} VPM rows for {n} fragment inputs", vpm.len()));
    }
    let flat = u64::from(p.fs.flat_shade_flags) | u64::from(p.fs.flat_shade_flags_hi) << 32;
    let noise = [1000.0f32.to_bits(); LANES];
    let mut varyings = Vec::with_capacity(n);
    for (i, row) in vpm[vpm.len() - n..].iter().enumerate() {
        let row = row.ok_or(format!("varying row {i} never written"))?;
        if flat & (1 << i) == 0 {
            return Err(format!("fragment input {i} is not flat (flags {flat:#x})"));
        }
        /* a flat input's value is the C coefficient; the ldvary result is noise */
        varyings.push(Varying { vary: noise, c: row });
    }
    let inputs = FsInputs {
        w: [1.0f32.to_bits(); LANES],
        w_centroid: [1.0f32.to_bits(); LANES],
        z: [0; LANES],
        x: [0; LANES],
        y: [0; LANES],
        back_facing: [false; LANES],
        varyings,
    };
    let env = Env { threads: p.fs.threads, ..Env::default() };
    let o = sim::run(p.fs.code.words, &uniforms_of(&p.fs.code), &Inputs::Fragment(Box::new(inputs)), &env)
        .map_err(|e| format!("FS run: {e}"))?;

    /* Group the writes by render target: a 32-bit output's first write
     * carries its config through TLBU, (7 - rt) << 3. */
    let mut rts: Vec<Vec<Vec<u32>>> = vec![vec![Vec::new(); LANES]; 4];
    let mut cur: Option<usize> = None;
    for w in &o.tlb {
        if let Some(conf) = w.config {
            cur = Some(7 - ((conf >> 3) & 7) as usize);
        }
        let rt = cur.ok_or("a TLB write before any config")?;
        for (l, lane) in rts[rt].iter_mut().enumerate() {
            lane.push(w.value[l].ok_or(format!("rt {rt}: lane {l} undefined"))?);
        }
    }
    Ok(rts)
}

#[test]
fn all_54_programs_compute_their_values_on_the_qpu_interpreter() {
    let mut bad = Vec::new();
    for c in cases() {
        let rts = match run_case(&c) {
            Ok(r) => r,
            Err(e) => {
                bad.push(format!("{}: {e}", c.name()));
                continue;
            }
        };
        'lanes: for l in 0..LANES {
            let want = expected(&c, l);
            for (k, w) in want.chunks(c.out.rows).enumerate() {
                let got: &[u32] = rts[k].get(l).map_or(&[], Vec::as_slice);
                if got != w {
                    bad.push(format!("{}: lane {l} column {k}: got {got:#x?}, want {w:#x?}", c.name()));
                    break 'lanes;
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of 54 differ:\n{}", bad.len(), bad.join("\n"));
}

/// The executor's sources, so a reader can compare them with dEQP's log.
#[test]
fn the_generated_shaders_have_the_executors_shape() {
    let c = Case { op: Op::OuterProduct, out: Ty { cols: 4, rows: 3 }, prec: "mediump", stage: StageKind::Fragment };
    let (vs, fs) = pair(&c);
    assert!(vs.contains("in mediump vec3 a_in0;\nflat out mediump vec3 vtx_out_in0;"), "{vs}");
    assert!(fs.contains("layout(location = 3) out highp uvec3 o_out0_3;"), "{fs}");
    assert!(fs.contains("o_out0_3 = floatBitsToUint(out0[3]);"), "{fs}");
    assert!(c.out.is_matrix() && !c.inputs()[0].is_matrix());
}
