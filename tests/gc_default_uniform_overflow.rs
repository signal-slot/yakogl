// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! A GC7000 stage whose default-block uniforms and literals do not fit the
//! constant file reads the end of its default block from memory
//! (gc-default-uniform-overflow, issue #24).
//!
//! The GC7000UL's constant file is 320 registers, shared by the two stages
//! (`vivante::regs::GC_NUM_CONSTANTS`). GL lets a stage have 384 vec4 of
//! default-block uniforms (src/gl/context.rs `MAX_UNIFORM_DWORDS`), and the
//! literals a stage folds go into the same file, so dEQP-GLES3
//! uniform_api.random.83's vertex stage needed more registers than there are
//! and the link refused it. Selection now selects such a stage again with
//! the last registers of its default block left out of the file
//! (select.rs `select_from`, `Sel::uniform_block`): they are read with
//! `load` from the per-draw copy of the stage's uniform array, through the
//! address slot (`SHC_VIV_CONST_UBO_ADDR`), as a user block's members are.
//! A stage that fits is selected once and does not change.
//!
//! Each test goes through the GL API: a vertex shader of a large `vec4`
//! array, a `float` array and a `mat2` read whole, most terms multiplied by a
//! `vec4` literal of four lanes no other literal shares (one constant register
//! each); the program links; the draw hands over the stage array with the
//! values set; the code is run on it (tests/common's interpreter of encoded
//! GC7000 instructions) and must produce the sum those values give.
//!
//! The host does not run silicon: that the GC7000UL reads the spilled
//! registers the same was measured on the Armadillo-X2 (issue #24).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_default_uniform_overflow
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run_mem, Run};
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::*;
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
    name: c"gc-default-uniform-overflow".as_ptr() as *const c_char,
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

/* ---- the shader ----------------------------------------------------------- */

/// Constant registers one stage may take: the GC7000UL's whole file.
const FILE_REGS: usize = 320;
/// Where the interpreter's memory holds the stage's array.
const UBO_BASE: u32 = 0x4000_0000;
/// Elements of the `uf` float array.
const FLOATS: usize = 8;

/// The program's shape: `vecs` elements of `ua`, the first `lits` of them
/// multiplied by a literal of their own.
#[derive(Clone, Copy)]
struct Shape {
    vecs: usize,
    lits: usize,
}

/// Over the file: 240 + 8 + 1 uniform registers and 130 literal registers.
const OVER: Shape = Shape { vecs: 240, lits: 130 };
/// Well under it.
const UNDER: Shape = Shape { vecs: 100, lits: 40 };

/// Literal `k`'s four lanes: no two literals share a value.
fn lit(k: usize) -> [f32; 4] {
    core::array::from_fn(|l| (4 * k + l + 1) as f32)
}

/// `ua[k]`, lane `l`: small integers, so every sum below is exact in f32.
fn ua(k: usize, l: usize) -> f32 {
    ((4 * k + l) % 13 + 1) as f32
}

fn uf(i: usize) -> f32 {
    (i * 3 + 2) as f32
}

const UM: [f32; 4] = [1000.0, 2000.0, 3000.0, 4000.0];

fn vs_source(s: Shape) -> String {
    let mut body = String::new();
    for k in 0..s.vecs {
        if k < s.lits {
            let [a, b, c, d] = lit(k);
            body += &format!("    s += ua[{k}] * vec4({a:.1}, {b:.1}, {c:.1}, {d:.1});\n");
        } else {
            body += &format!("    s += ua[{k}];\n");
        }
    }
    for i in 0..FLOATS {
        body += &format!("    s += vec4(uf[{i}]);\n");
    }
    format!(
        "#version 300 es\nin vec4 a_position;\nuniform highp vec4 ua[{}];\nuniform highp float uf[{FLOATS}];\n\
         uniform highp mat2 um;\nout highp vec4 v;\nvoid main() {{\n    vec4 s = a_position;\n{body}\
         \x20   s += vec4(um[0], um[1]);\n    gl_Position = s;\n    v = s;\n}}\n",
        s.vecs
    )
}

const FS: &str = "#version 300 es\nprecision highp float;\nin highp vec4 v;\nout vec4 o_color;\n\
     void main() { o_color = v; }\n";

const POSITION: [f32; 4] = [0.5, -0.25, 0.125, 1.0];

/// gl_Position as GLSL computes it.
fn expected(s: Shape) -> [f32; 4] {
    core::array::from_fn(|l| {
        let mut v = POSITION[l];
        for k in 0..s.vecs {
            v += if k < s.lits { ua(k, l) * lit(k)[l] } else { ua(k, l) };
        }
        for i in 0..FLOATS {
            v += uf(i);
        }
        v + UM[l]
    })
}

/// Link the program, or the link's log.
fn link(s: Shape) -> Result<GLuint, String> {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, &vs_source(s)));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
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

/// Set every uniform and draw; the two stages as the back end got them.
fn draw(p: GLuint, s: Shape) -> (Stage, Stage) {
    static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    static IDX: [u16; 6] = [0, 1, 2, 2, 1, 3];
    let vecs: Vec<f32> = (0..s.vecs).flat_map(|k| (0..4).map(move |l| ua(k, l))).collect();
    let floats: Vec<f32> = (0..FLOATS).map(uf).collect();
    // SAFETY: plain GL calls; the arrays outlive the calls.
    unsafe {
        glUseProgram(p);
        glUniform4fv(glGetUniformLocation(p, c"ua".as_ptr()), s.vecs as GLsizei, vecs.as_ptr());
        glUniform1fv(glGetUniformLocation(p, c"uf".as_ptr()), FLOATS as GLsizei, floats.as_ptr());
        glUniformMatrix2fv(glGetUniformLocation(p, c"um".as_ptr()), 1, 0, UM.as_ptr());
        assert_eq!(glGetError(), GL_NO_ERROR, "the uniforms are set");
        let loc = glGetAttribLocation(p, c"a_position".as_ptr());
        assert!(loc >= 0);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(loc as u32, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(loc as u32);
        *DRAWN.lock().unwrap() = None;
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
        glDisableVertexAttribArray(loc as u32);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw is accepted");
    }
    DRAWN.lock().unwrap().take().expect("the draw reached the back end")
}

/// The row named `name` (or its first element's), as (offset, dwords).
fn row(st: &Stage, name: &str) -> (usize, usize) {
    st.rows
        .iter()
        .find(|(n, _, _)| n == name || n == &format!("{name}[0]"))
        .map(|(_, off, dw)| (usize::from(*off), usize::from(*dw)))
        .unwrap_or_else(|| panic!("a row for {name}: {:?}", st.rows))
}

/// The values the draw staged in the stage array are those set.
fn check_staged(st: &Stage, s: Shape) {
    let (a, _) = row(st, "ua");
    for k in 0..s.vecs {
        for l in 0..4 {
            assert_eq!(f32::from_bits(st.block[a + 4 * k + l]), ua(k, l), "ua[{k}] lane {l} staged");
        }
    }
    let (f, dw) = row(st, "uf");
    let stride = dw / FLOATS;
    for i in 0..FLOATS {
        assert_eq!(f32::from_bits(st.block[f + stride * i]), uf(i), "uf[{i}] staged");
    }
    let (m, dw) = row(st, "um");
    let col = dw / 2;
    let got = [st.block[m], st.block[m + 1], st.block[m + col], st.block[m + col + 1]].map(f32::from_bits);
    assert_eq!(got, UM, "um staged");
}

/// The uniform dwords the constant file holds.
fn in_file(st: &Stage) -> Vec<u32> {
    st.contents.iter().zip(&st.data).filter(|(c, _)| **c == SHC_VIV_CONST_UNIFORM).map(|(_, d)| *d).collect()
}

/// Run the vertex stage's code on the draw's array, as the back end stages
/// it; gl_Position.
fn run_vertex(st: &Stage) -> [f32; 4] {
    let mut file = vec![[0u32; 4]; st.contents.len().div_ceil(4).max(1)];
    for (k, (c, d)) in st.contents.iter().zip(&st.data).enumerate() {
        file[k / 4][k % 4] = match *c {
            SHC_VIV_CONST_UNUSED => 0,
            SHC_VIV_CONST_LITERAL => *d,
            SHC_VIV_CONST_UNIFORM => st.block[*d as usize],
            SHC_VIV_CONST_UBO_ADDR => UBO_BASE,
            other => panic!("constant kind {other} is not modelled by this test"),
        };
    }
    let mut init = [[0u32; 4]; 128];
    let reg = st.inputs.iter().find(|(n, _)| n == "a_position").expect("the attribute's register").1;
    init[usize::from(reg)] = POSITION.map(f32::to_bits);
    let mut mem = st.block.clone();
    mem.extend([0u32; 4]);
    match run_mem(&decoded(st), &init, &file, &[(UBO_BASE, &mem)]) {
        Run::Done { regs, killed } => {
            assert!(!killed, "no discard");
            regs[usize::from(st.pos_out)].map(f32::from_bits)
        }
        Run::Unsupported(why) => panic!("the interpreter cannot run it: {why}"),
    }
}

/* ---- the tests ------------------------------------------------------------- */

/// Over the file: the program links, the end of the default block is read
/// with `load` from the stage array, the rest stays in the file, and the
/// stage computes what the values set give.
#[test]
fn a_default_block_past_the_constant_file_is_read_from_memory() {
    let _g = context();
    let p = link(OVER).unwrap_or_else(|log| panic!("the program links: {log}"));
    let (vs, fs) = draw(p, OVER);
    check_staged(&vs, OVER);
    let (vregs, fregs) = (vs.contents.len().div_ceil(4), fs.contents.len().div_ceil(4));
    println!("constant registers: vertex {vregs}, fragment {fregs}");
    assert!(vregs + fregs <= FILE_REGS, "the two files fit: vertex {vregs}, fragment {fregs}");

    /* the uniforms in the file are the block's start, every one below every
     * uniform left out of it: the spill is from the end */
    let kept = in_file(&vs);
    let used = vs.rows.iter().map(|(_, off, dw)| usize::from(*off) + usize::from(*dw)).max().unwrap();
    assert!(vs.block.len() >= used, "the draw hands over {} dwords of {used}", vs.block.len());
    let first_out = (0..used as u32).find(|d| !kept.contains(d)).expect("some uniform dword left the file");
    assert!(kept.iter().all(|d| *d < first_out), "the file holds the block's start only: {first_out}");
    assert!(first_out > 0, "not the whole block left the file");

    /* every `load` takes its base from the one address slot */
    let addr: Vec<usize> = (0..vs.contents.len()).filter(|&k| vs.contents[k] == SHC_VIV_CONST_UBO_ADDR).collect();
    assert_eq!(addr.len(), 1, "one slot for the stage array's address");
    let base = format!("u{}.{}", addr[0] / 4, ["x", "y", "z", "w"][addr[0] % 4].repeat(4));
    let text = listed(&decoded(&vs));
    let loads: Vec<&String> = text.iter().filter(|l| l.contains(" load.")).collect();
    let spilled_regs = (used - first_out as usize).div_ceil(4);
    assert!(loads.len() >= spilled_regs.min(1), "loads for the spilled registers:\n{text:#?}");
    for l in &loads {
        assert!(l.contains(&format!(", {base},")), "a load whose base is not {base}: {l}");
    }
    assert!(!fs.contents.contains(&SHC_VIV_CONST_UBO_ADDR), "the fragment stage reads nothing from memory");

    assert_eq!(run_vertex(&vs), expected(OVER), "gl_Position");
    // SAFETY: plain GL call.
    unsafe { glDeleteProgram(p) };
}

/// Under the file: every uniform in the constant file, no address slot and
/// no `load`, as before the spill existed.
#[test]
fn a_default_block_that_fits_stays_in_the_constant_file() {
    let _g = context();
    let p = link(UNDER).unwrap_or_else(|log| panic!("the program links: {log}"));
    let (vs, _) = draw(p, UNDER);
    check_staged(&vs, UNDER);
    assert!(!vs.contents.contains(&SHC_VIV_CONST_UBO_ADDR), "no address slot");
    let text = listed(&decoded(&vs));
    assert!(!text.iter().any(|l| l.contains(" load.")), "no load:\n{text:#?}");
    let kept = in_file(&vs);
    for (name, off, dw) in &vs.rows {
        for d in u32::from(*off)..u32::from(*off) + u32::from(*dw) {
            /* a padding lane of a float array element is not described */
            if name.starts_with("uf") && (d - u32::from(*off)) % (u32::from(*dw) / FLOATS as u32) != 0 {
                continue;
            }
            if name.starts_with("um") && (d - u32::from(*off)) % (u32::from(*dw) / 2) >= 2 {
                continue;
            }
            assert!(kept.contains(&d), "{name}: dword {d} in the file");
        }
    }
    assert_eq!(run_vertex(&vs), expected(UNDER), "gl_Position");
    // SAFETY: plain GL call.
    unsafe { glDeleteProgram(p) };
}
