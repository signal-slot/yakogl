// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! A GC7000 program whose two stages are each within the default-uniform
//! limits the GL reports links, though together they need more constant
//! registers than the one file the stages share (issue #24, the
//! program-level half of gc-default-uniform-overflow;
//! docs/notes/gc-uniform-budget.md).
//!
//! The GC7000UL's constant file is 320 registers for both stages
//! (`vivante::regs::GC_NUM_CONSTANTS`); the GL reports 384 vec4 per stage
//! and ES 3.0 asks for at least 256 (vertex) and 224 (fragment). A stage over
//! the file on its own already reads the end of its default block from
//! memory (select.rs `select_from`); the link now compiles the fragment
//! shader again to take only what the vertex stage leaves it
//! (online/backend.rs `link_checked`), and, when the fragment stage's
//! literals and driver slots alone need more than that, the vertex shader
//! for the program to leave them room (`vs_for_constant_file`, through
//! `compile_vs_linked`). A pair that fits is not compiled again.
//!
//! Each test goes through the GL API: each stage sums a large `vec4` array
//! of its own, most terms multiplied by a `vec4` literal no other term
//! shares (one constant register each); the program links; the draw hands
//! over both stage arrays with the values set; both stages' code is run on
//! them (tests/common's interpreter of encoded GC7000 instructions) and must
//! produce the sums those values give, and the two constant files must fit
//! the one file.
//!
//! The host does not run silicon: that the GC7000UL reads the spilled
//! registers the same is a board measurement (issue #24).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_program_budget_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run_mem, Run};
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::{decode, isa::Instr, listing};
use yakogl::shaderc::{
    ShcShader, SHC_VIV_CONST_LITERAL, SHC_VIV_CONST_UBO_ADDR, SHC_VIV_CONST_UNIFORM, SHC_VIV_CONST_UNUSED,
};

/* ---- a context on the host: the smallest OSAL and back end that make one --- */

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

/// One stage as a draw handed it over: the compiled code, its constant file's
/// description, the registers the test reads or sets, the uniform rows and
/// the stage's uniform array.
#[derive(Clone, Default)]
struct Stage {
    code: Vec<u32>,
    contents: Vec<u8>,
    data: Vec<u32>,
    /// (name, dword offset, dwords) of each uniform row.
    rows: Vec<(String, u16, u16)>,
    block: Vec<u32>,
    /// Registers of the stage's inputs, by name.
    inputs: Vec<(String, u8)>,
    pos_out: u8,
    color_out: u8,
}

/// The last draw's two stages.
static DRAWN: Mutex<Option<(Stage, Stage)>> = Mutex::new(None);

fn text_of(name: &[c_char]) -> String {
    name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

unsafe fn stage_of(sh: *const ShcShader, cpu: *const c_void, dwords: u16) -> Stage {
    let Some(sh) = sh.as_ref() else { return Stage::default() };
    Stage {
        code: core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize).to_vec(),
        contents: sh.viv.const_contents().to_vec(),
        data: sh.viv.const_data().to_vec(),
        rows: sh.uniform_table().iter().map(|u| (text_of(&u.name), u.dword_off, u.dwords)).collect(),
        block: if cpu.is_null() {
            Vec::new()
        } else {
            core::slice::from_raw_parts(cpu as *const u32, usize::from(dwords)).to_vec()
        },
        inputs: sh.viv.in_[..usize::from(sh.viv.num_in)].iter().map(|io| (text_of(&io.name), io.reg)).collect(),
        pos_out: sh.viv.vs_pos_out_reg,
        color_out: sh.viv.ps_color_out_reg,
    }
}

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let vs = stage_of(d.vs, d.vs_uniform_cpu, d.vs_uniform_dwords);
    let fs = stage_of(d.fs, d.fs_uniform_cpu, d.fs_uniform_dwords);
    *DRAWN.lock().unwrap_or_else(|e| e.into_inner()) = Some((vs, fs));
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
    name: c"es3-program-budget-gc".as_ptr() as *const c_char,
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
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(64, 64).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source and a log buffer.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut log = [0 as c_char; 1024];
        glGetShaderInfoLog(s, 1024, core::ptr::null_mut(), log.as_mut_ptr());
        assert_eq!(ok, 1, "compile failed: {}\n{text}", core::ffi::CStr::from_ptr(log.as_ptr()).to_string_lossy());
        s
    }
}

fn decoded(st: &Stage) -> Vec<Instr> {
    st.code.chunks(4).map(|c| decode::decode_instr(&c.try_into().expect("four dwords")).expect("decodes")).collect()
}

fn listed(code: &[Instr]) -> Vec<String> {
    code.iter()
        .enumerate()
        .map(|(k, ins)| {
            let mut t = String::new();
            listing::instr_text(&mut t, k, ins).expect("lists");
            t
        })
        .collect()
}

/* ---- the program ------------------------------------------------------------ */

/// The one constant file of the GC7000UL, shared by the two stages.
const FILE_REGS: usize = 320;
/// Where the interpreter's memory holds a stage's array.
const UBO_BASE: u32 = 0x4000_0000;

/// One stage's shape: `vecs` elements of its array, the first `lits` of them
/// multiplied by a literal of their own.
#[derive(Clone, Copy, Debug)]
struct Shape {
    vecs: usize,
    lits: usize,
}

/// The two stages' shapes; the vertex array is `va`, the fragment one `fa`.
#[derive(Clone, Copy, Debug)]
struct Pair {
    vs: Shape,
    fs: Shape,
}

/// Literal `k` of a stage (`seed` apart per stage): no two literals of a
/// stage share a value.
fn lit(seed: usize, k: usize) -> [f32; 4] {
    core::array::from_fn(|l| (4 * k + l + 1 + seed) as f32)
}

/// Element `k`, lane `l` of a stage's array: small integers, so every sum
/// below is exact in f32.
fn elem(seed: usize, k: usize, l: usize) -> f32 {
    ((4 * k + l + seed) % 13 + 1) as f32
}

const VS_SEED: usize = 0;
const FS_SEED: usize = 5;

fn terms(name: &str, seed: usize, s: Shape) -> String {
    let mut body = String::new();
    for k in 0..s.vecs {
        if k < s.lits {
            let [a, b, c, d] = lit(seed, k);
            body += &format!("    s += {name}[{k}] * vec4({a:.1}, {b:.1}, {c:.1}, {d:.1});\n");
        } else {
            body += &format!("    s += {name}[{k}];\n");
        }
    }
    body
}

fn vs_source(s: Shape) -> String {
    format!(
        "#version 300 es\nin vec4 a_position;\nuniform highp vec4 va[{}];\nvoid main() {{\n    vec4 s = a_position;\n{}\
         \x20   gl_Position = s;\n}}\n",
        s.vecs,
        terms("va", VS_SEED, s)
    )
}

fn fs_source(s: Shape) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nuniform highp vec4 fa[{}];\nout vec4 o_color;\nvoid main() {{\n\
         \x20   vec4 s = vec4(0.0);\n{}    o_color = s;\n}}\n",
        s.vecs,
        terms("fa", FS_SEED, s)
    )
}

const POSITION: [f32; 4] = [0.5, -0.25, 0.125, 1.0];

/// A stage's sum as GLSL computes it, from `start`.
fn expected(seed: usize, s: Shape, start: [f32; 4]) -> [f32; 4] {
    core::array::from_fn(|l| {
        let mut v = start[l];
        for k in 0..s.vecs {
            v += if k < s.lits { elem(seed, k, l) * lit(seed, k)[l] } else { elem(seed, k, l) };
        }
        v
    })
}

/// The default-uniform vectors the GL reports for `pname`.
fn limit(pname: GLenum) -> usize {
    let mut n: GLint = 0;
    // SAFETY: plain GL call.
    unsafe { glGetIntegerv(pname, &mut n) };
    usize::try_from(n).expect("a positive limit")
}

/// Link the program, or the link's log.
fn link(pair: Pair) -> Result<GLuint, String> {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, &vs_source(pair.vs)));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs_source(pair.fs)));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0 as c_char; 1024];
        glGetProgramInfoLog(p, 1024, core::ptr::null_mut(), log.as_mut_ptr());
        if ok != 1 {
            return Err(core::ffi::CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned());
        }
        Ok(p)
    }
}

/// Set both arrays and draw; the two stages as the back end got them.
fn draw(p: GLuint, pair: Pair) -> (Stage, Stage) {
    static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    static IDX: [u16; 6] = [0, 1, 2, 2, 1, 3];
    let values =
        |seed, s: Shape| -> Vec<f32> { (0..s.vecs).flat_map(|k| (0..4).map(move |l| elem(seed, k, l))).collect() };
    let (va, fa) = (values(VS_SEED, pair.vs), values(FS_SEED, pair.fs));
    // SAFETY: plain GL calls; the arrays outlive the calls.
    unsafe {
        glUseProgram(p);
        glUniform4fv(glGetUniformLocation(p, c"va".as_ptr()), pair.vs.vecs as GLsizei, va.as_ptr());
        glUniform4fv(glGetUniformLocation(p, c"fa".as_ptr()), pair.fs.vecs as GLsizei, fa.as_ptr());
        assert_eq!(glGetError(), GL_NO_ERROR, "the uniforms are set");
        let loc = glGetAttribLocation(p, c"a_position".as_ptr());
        assert!(loc >= 0);
        glVertexAttribPointer(loc as u32, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(loc as u32);
        *DRAWN.lock().unwrap() = None;
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
        glDisableVertexAttribArray(loc as u32);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw is accepted");
    }
    DRAWN.lock().unwrap().take().expect("the draw reached the back end")
}

/// The array's row, as its dword offset.
fn row(st: &Stage, name: &str) -> usize {
    st.rows
        .iter()
        .find(|(n, _, _)| n == name || n == &format!("{name}[0]"))
        .map(|(_, off, _)| usize::from(*off))
        .unwrap_or_else(|| panic!("a row for {name}: {:?}", st.rows))
}

/// The values the draw staged in the stage's array are those set.
fn check_staged(st: &Stage, name: &str, seed: usize, s: Shape) {
    let a = row(st, name);
    for k in 0..s.vecs {
        for l in 0..4 {
            assert_eq!(f32::from_bits(st.block[a + 4 * k + l]), elem(seed, k, l), "{name}[{k}] lane {l} staged");
        }
    }
}

fn regs(st: &Stage) -> usize {
    st.contents.len().div_ceil(4)
}

/// Run a stage's code on the draw's array, as the back end stages it, with
/// `init` in its registers; output register `out`.
fn run_stage(st: &Stage, init: &[[u32; 4]; 128], out: u8) -> [f32; 4] {
    let mut file = vec![[0u32; 4]; regs(st).max(1)];
    for (k, (c, d)) in st.contents.iter().zip(&st.data).enumerate() {
        file[k / 4][k % 4] = match *c {
            SHC_VIV_CONST_UNUSED => 0,
            SHC_VIV_CONST_LITERAL => *d,
            SHC_VIV_CONST_UNIFORM => st.block[*d as usize],
            SHC_VIV_CONST_UBO_ADDR => UBO_BASE,
            other => panic!("constant kind {other} is not modelled by this test"),
        };
    }
    let mut mem = st.block.clone();
    mem.extend([0u32; 4]);
    match run_mem(&decoded(st), init, &file, &[(UBO_BASE, &mem)]) {
        Run::Done { regs, killed } => {
            assert!(!killed, "no discard");
            regs[usize::from(out)].map(f32::from_bits)
        }
        Run::Unsupported(why) => panic!("the interpreter cannot run it: {why}"),
    }
}

fn run_vertex(st: &Stage) -> [f32; 4] {
    let mut init = [[0u32; 4]; 128];
    let reg = st.inputs.iter().find(|(n, _)| n == "a_position").expect("the attribute's register").1;
    init[usize::from(reg)] = POSITION.map(f32::to_bits);
    run_stage(st, &init, st.pos_out)
}

fn run_fragment(st: &Stage) -> [f32; 4] {
    run_stage(st, &[[0u32; 4]; 128], st.color_out)
}

/// Does the stage read anything from memory (an address slot, a `load`)?
fn reads_memory(st: &Stage) -> bool {
    st.contents.contains(&SHC_VIV_CONST_UBO_ADDR) || listed(&decoded(st)).iter().any(|l| l.contains(" load."))
}

/// Link `pair`, draw it, and check both stages: the values staged, the two
/// files within the one, and each stage's result. The two stages.
fn linked_and_drawn(pair: Pair) -> (Stage, Stage) {
    let _g = context();
    let p = link(pair).unwrap_or_else(|log| panic!("{pair:?} links: {log}"));
    let (vs, fs) = draw(p, pair);
    check_staged(&vs, "va", VS_SEED, pair.vs);
    check_staged(&fs, "fa", FS_SEED, pair.fs);
    println!("{pair:?}: constant registers vertex {}, fragment {}", regs(&vs), regs(&fs));
    assert!(regs(&vs) + regs(&fs) <= FILE_REGS, "the two files fit: vertex {}, fragment {}", regs(&vs), regs(&fs));
    assert_eq!(run_vertex(&vs), expected(VS_SEED, pair.vs, POSITION), "gl_Position");
    assert_eq!(run_fragment(&fs), expected(FS_SEED, pair.fs, [0.0; 4]), "the fragment colour");
    // SAFETY: plain GL call.
    unsafe { glDeleteProgram(p) };
    (vs, fs)
}

/* ---- the tests ------------------------------------------------------------- */

/// 200 vec4 in each stage: each fits the file alone, the two do not; the
/// fragment stage reads the end of its array from memory.
#[test]
fn two_stages_of_200_vectors_link() {
    let (_, fs) = linked_and_drawn(Pair { vs: Shape { vecs: 200, lits: 40 }, fs: Shape { vecs: 200, lits: 40 } });
    assert!(reads_memory(&fs), "the fragment stage spilled");
}

/// ES 3.0's minimums, 256 vertex and 224 fragment vectors, link.
#[test]
fn the_es3_minimums_link() {
    linked_and_drawn(Pair { vs: Shape { vecs: 256, lits: 30 }, fs: Shape { vecs: 224, lits: 30 } });
}

/// The limits the GL reports for both stages, at once.
#[test]
fn the_reported_limits_link_together() {
    let (v, f) = {
        let _g = context();
        (limit(GL_MAX_VERTEX_UNIFORM_VECTORS), limit(GL_MAX_FRAGMENT_UNIFORM_VECTORS))
    };
    assert!(v >= 256 && f >= 224, "the ES 3.0 minimums are reported: {v}, {f}");
    linked_and_drawn(Pair { vs: Shape { vecs: v, lits: 20 }, fs: Shape { vecs: f, lits: 20 } });
}

/// A full vertex stage beside a fragment stage whose literals alone need
/// more than the vertex stage would leave: the vertex shader is the
/// program's own, compiled to leave them room.
#[test]
fn a_fragment_stage_of_literals_beside_a_full_vertex_stage_links() {
    let v = {
        let _g = context();
        limit(GL_MAX_VERTEX_UNIFORM_VECTORS)
    };
    let (vs, fs) = linked_and_drawn(Pair { vs: Shape { vecs: v, lits: 10 }, fs: Shape { vecs: 70, lits: 70 } });
    assert!(reads_memory(&vs), "the vertex stage spilled");
    assert!(regs(&fs) >= 70, "the fragment literals are in the file: {}", regs(&fs));
}

/// A pair that fits is not compiled again: neither stage reads memory, and
/// every uniform is in the file.
#[test]
fn a_pair_that_fits_is_unchanged() {
    let pair = Pair { vs: Shape { vecs: 100, lits: 20 }, fs: Shape { vecs: 100, lits: 20 } };
    let (vs, fs) = linked_and_drawn(pair);
    for (st, s) in [(&vs, pair.vs), (&fs, pair.fs)] {
        assert!(!reads_memory(st), "no address slot and no load:\n{:#?}", listed(&decoded(st)));
        let kept = st.contents.iter().filter(|c| **c == SHC_VIV_CONST_UNIFORM).count();
        assert_eq!(kept, 4 * s.vecs, "every uniform dword in the file");
    }
}
