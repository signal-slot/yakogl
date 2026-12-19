// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! The GC7000 reads a user uniform block from memory, so one block may be
//! ES 3.0's 16384 bytes (`GL_MAX_UNIFORM_BLOCK_SIZE`, src/gl/context.rs).
//!
//! The constant file of the GC7000UL is 320 registers, shared by the two
//! stages. A block member is not copied into it: the code generator reads it
//! with `load` from the range bound to its block (select.rs `member_read`
//! for a constant offset, `LoadUniformIdx` for a run-time index; the
//! address is the block's `SHC_VIV_CONST_UBO_ADDR` slot, data `k + 1`, the
//! back end fills), as Mesa's etnaviv reads every user block
//! (docs/notes/gc-ubo-const-limit.md §9). A 16384-byte block is 4096
//! dwords, more than three times the file.
//!
//! Each test goes through the GL API: the limit queries, then a program whose
//! block is 1024 vec4 (std140: 16384 bytes; five members, since reflect.rs
//! `fit_u8` holds one array to 255 elements) and which reads the block's last
//! dword, `e[3].w`, by a constant and by a uniform index. The program
//! links; the draw hands the back end the range bound to the block and no
//! member in the stage array; the code holds `load`s from the block's slot
//! and no constant slot names a dword of the block. The stage's code is
//! then run on the draw's range and array (tests/common's interpreter of
//! encoded GC7000 instructions, which refuses a `load` outside its memory)
//! and must produce the values uploaded to the buffer. A last program holds
//! twelve such blocks in one stage, the combined limit: each block has its
//! own slot, and every member is `load`ed from inside its own block.
//!
//! The host does not run silicon: that a `load` at these offsets reads the
//! same on the GC7000UL is a board measurement (issue #24).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ubo_memory_load
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run_mem, Run};
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, GlesUbo, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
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
    /// `shaderc::block_reads_in_place` of the stage.
    in_place: Option<u16>,
    /// The dwords of the range the draw hands over for each block.
    ubos: Vec<Vec<u32>>,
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

unsafe fn stage_of(sh: *const ShcShader, cpu: *const c_void, dwords: u16, ubos: &[GlesUbo]) -> Stage {
    let Some(sh) = sh.as_ref() else { return Stage::default() };
    Stage {
        in_place: yakogl::shaderc::block_reads_in_place(sh),
        ubos: ubos
            .iter()
            .map(|u| {
                if u.cpu.is_null() {
                    Vec::new()
                } else {
                    core::slice::from_raw_parts(u.cpu as *const u32, u.bytes as usize / 4).to_vec()
                }
            })
            .collect(),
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
    let vs = stage_of(d.vs, d.vs_uniform_cpu, d.vs_uniform_dwords, &d.vs_ubos[..usize::from(d.num_vs_ubos)]);
    let fs = stage_of(d.fs, d.fs_uniform_cpu, d.fs_uniform_dwords, &d.fs_ubos[..usize::from(d.num_fs_ubos)]);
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
    name: c"gc-ubo-memory-load".as_ptr() as *const c_char,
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

fn geti(pname: GLenum) -> i64 {
    let mut v: GLint = -1;
    // SAFETY: one integer out.
    unsafe { glGetIntegerv(pname, &mut v) };
    i64::from(v)
}

/* ---- the limits ------------------------------------------------------------ */

/// ES 3.0's minimum of one block's size, 16384 bytes (Table 6.33; dEQP-GLES3
/// `state_query.integers64.max_uniform_block_size_*`,
/// es3fInteger64StateQueryTests.cpp), through the three scalar queries.
#[test]
fn max_uniform_block_size_is_the_es3_minimum_or_more() {
    let _g = context();
    assert!(geti(GL_MAX_UNIFORM_BLOCK_SIZE) >= 16384, "glGetIntegerv: {}", geti(GL_MAX_UNIFORM_BLOCK_SIZE));
    let (mut wide, mut float) = (-1i64, -1.0f32);
    // SAFETY: one value out each.
    unsafe {
        glGetInteger64v(GL_MAX_UNIFORM_BLOCK_SIZE, &mut wide);
        glGetFloatv(GL_MAX_UNIFORM_BLOCK_SIZE, &mut float);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    assert!(wide >= 16384, "glGetInteger64v: {wide}");
    assert!(float >= 16384.0, "glGetFloatv: {float}");
    assert_eq!(wide, geti(GL_MAX_UNIFORM_BLOCK_SIZE), "the two integer queries agree");
}

/// The combined components follow ES 3.0's formula (section 2.11.4, dEQP's
/// `max_combined_*_uniform_components_*`): a stage's default block plus its
/// blocks at their largest, in 4-byte components.
#[test]
fn combined_uniform_components_cover_the_blocks_at_their_largest() {
    let _g = context();
    let block_components = geti(GL_MAX_UNIFORM_BLOCK_SIZE) / 4;
    for (combined, blocks, default_block) in [
        (GL_MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS, GL_MAX_VERTEX_UNIFORM_BLOCKS, GL_MAX_VERTEX_UNIFORM_COMPONENTS),
        (
            GL_MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS,
            GL_MAX_FRAGMENT_UNIFORM_BLOCKS,
            GL_MAX_FRAGMENT_UNIFORM_COMPONENTS,
        ),
    ] {
        let want = geti(blocks) * block_components + geti(default_block);
        assert!(geti(combined) >= want, "{combined:#x}: {} is below the formula's {want}", geti(combined));
    }
    assert!(geti(GL_MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS) >= 50176, "ES 3.0's minimum");
    assert!(geti(GL_MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS) >= 50048, "ES 3.0's minimum");
}

/* ---- the 16384-byte block -------------------------------------------------- */

/// The block: `vec4 a[255]; b[255]; c[255]; d[255]; e[4];`, 1024 vec4.
const MEMBERS: &str = "vec4 a[255]; vec4 b[255]; vec4 c[255]; vec4 d[255]; vec4 e[4];";
const BLOCK_BYTES: usize = 16384;
/// The first dword of `d` and of `e` in the buffer.
const D_DWORD: usize = 3 * 255 * 4;
const E_DWORD: usize = 4 * 255 * 4;
/// The block's last dword: `e[3].w`.
const LAST_DWORD: usize = BLOCK_BYTES / 4 - 1;
const _: () = assert!(E_DWORD + 3 * 4 + 3 == LAST_DWORD);
/// Where the interpreter's memory holds the stage's array.
const UBO_BASE: u32 = 0x4000_0000;
/// Where it holds the range of block `k`: `BLOCK_BASE + k * BLOCK_APART`.
const BLOCK_BASE: u32 = 0x5000_0000;
const BLOCK_APART: u32 = 0x0010_0000;

/// The block's read: its last dword by a constant index and by a uniform
/// index (`j`), and the first and the fourth array by another (`i`).
const READ: &str = "vec4(e[3].w, e[j].w, a[i].x, d[i].y)";

const VS_PLAIN: &str = "#version 300 es\nin vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
const FS_PLAIN: &str = "#version 300 es\nprecision highp float;\nout vec4 o_color;\n\
     void main() { o_color = vec4(1.0); }\n";

fn block_decl() -> String {
    format!("layout(std140) uniform Big {{ {MEMBERS} }};\nuniform highp int i;\nuniform highp int j;\nuniform highp vec4 tint;\n")
}

fn fs_block() -> String {
    format!(
        "#version 300 es\nprecision highp float;\n{}out vec4 o_color;\nvoid main() {{ o_color = {READ} + tint; }}\n",
        block_decl()
    )
}

fn vs_block() -> String {
    format!(
        "#version 300 es\nin vec4 a_position;\n{}void main() {{ gl_Position = a_position + {READ} + tint; }}\n",
        block_decl()
    )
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

/// The linked program of the two sources, its block bound to point 0.
fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0 as c_char; 1024];
        glGetProgramInfoLog(p, 1024, core::ptr::null_mut(), log.as_mut_ptr());
        assert_eq!(ok, 1, "link failed: {}", core::ffi::CStr::from_ptr(log.as_ptr()).to_string_lossy());
        let blk = glGetUniformBlockIndex(p, c"Big".as_ptr());
        assert_ne!(blk, GL_INVALID_INDEX, "the block is active");
        let mut size: GLint = 0;
        glGetActiveUniformBlockiv(p, blk, GL_UNIFORM_BLOCK_DATA_SIZE, &mut size);
        assert_eq!(size as usize, BLOCK_BYTES, "the block's std140 size");
        assert!(i64::from(size) <= geti(GL_MAX_UNIFORM_BLOCK_SIZE), "a block the limit allows");
        glUniformBlockBinding(p, blk, 0);
        assert_eq!(glGetError(), GL_NO_ERROR);
        p
    }
}

/// Dword `d` of the buffer: a float no two dwords share.
fn value(d: usize) -> f32 {
    d as f32 * 0.25 + 1.0
}

/// A buffer of the block's size bound to point 0, every dword [`value`].
fn bind_buffer() -> GLuint {
    let data: Vec<u8> = (0..BLOCK_BYTES / 4).flat_map(|d| value(d).to_le_bytes()).collect();
    let mut buf: GLuint = 0;
    // SAFETY: plain GL calls; the data outlives the upload.
    unsafe {
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_UNIFORM_BUFFER, buf);
        glBufferData(GL_UNIFORM_BUFFER, data.len() as GLsizeiptr, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glBindBufferBase(GL_UNIFORM_BUFFER, 0, buf);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    buf
}

const TINT: [f32; 4] = [100.0, 200.0, 300.0, 400.0];

/// Draw with `i` and `j` set; the two stages as the back end got them.
fn draw(p: GLuint, (i, j): (i32, i32)) -> (Stage, Stage) {
    static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    static IDX: [u16; 6] = [0, 1, 2, 2, 1, 3];
    // SAFETY: plain GL calls; the arrays are statics.
    unsafe {
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"i".as_ptr()), i);
        glUniform1i(glGetUniformLocation(p, c"j".as_ptr()), j);
        glUniform4fv(glGetUniformLocation(p, c"tint".as_ptr()), 1, TINT.as_ptr());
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

/// The rows of the block's members the stage reads, as (offset, dwords).
fn member_rows(st: &Stage) -> Vec<(u16, u16)> {
    let rows: Vec<(u16, u16)> = st
        .rows
        .iter()
        .filter(|(n, _, _)| ["a", "d", "e"].iter().any(|m| n == m || n.starts_with(&format!("{m}["))))
        .map(|(_, off, dwords)| (*off, *dwords))
        .collect();
    assert_eq!(rows.len(), 3, "a row for each member read: {:?}", st.rows);
    rows
}

/// What the code of the stage that declares the block must look like: the
/// members read with `load` from the block's address, none of their dwords
/// in the constant file; and the draw: the block's range, whole, and the
/// stage array only as far as the code reads it.
fn check_code(name: &str, st: &Stage) {
    let rows = member_rows(st);
    let dwords: usize = rows.iter().map(|r| usize::from(r.1)).sum();
    assert_eq!(dwords, (255 + 255 + 4) * 4, "{name}: the three arrays whole");
    assert_eq!(st.in_place.map(usize::from), Some(st.block.len()), "{name}: the array as far as the code reads it");
    assert_eq!(st.ubos.len(), 1, "{name}: one range, the block's");
    assert_eq!(st.ubos[0].len(), BLOCK_BYTES / 4, "{name}: the range holds the whole block");
    let in_file: Vec<u32> = st
        .contents
        .iter()
        .zip(&st.data)
        .filter(|(c, d)| {
            **c == SHC_VIV_CONST_UNIFORM
                && rows.iter().any(|r| (u32::from(r.0)..u32::from(r.0) + u32::from(r.1)).contains(d))
        })
        .map(|(_, d)| *d)
        .collect();
    assert!(in_file.is_empty(), "{name}: dwords of the block in the constant file: {in_file:?}");
    assert!(
        st.contents.len() < dwords,
        "{name}: a constant file of {} dwords cannot hold the members' {dwords}",
        st.contents.len()
    );
    let addr: Vec<usize> = (0..st.contents.len()).filter(|&k| st.contents[k] == SHC_VIV_CONST_UBO_ADDR).collect();
    assert_eq!(addr.len(), 1, "{name}: one slot for the block's address");
    assert_eq!(st.data[addr[0]], 1, "{name}: the slot of block 0's range, not of the stage array");
    /* `load dst, offset, base`: every one takes its base from the address
     * slot's register and lane */
    let code = decoded(st);
    let text = listed(&code);
    let base = format!("u{}.{}", addr[0] / 4, ["x", "y", "z", "w"][addr[0] % 4].repeat(4));
    let loads: Vec<&String> = text.iter().filter(|l| l.contains(" load.")).collect();
    assert!(loads.len() >= 4, "{name}: a load for the constant read and one for each indexed read:\n{text:#?}");
    for l in &loads {
        assert!(l.contains(&format!(", {base},")), "{name}: a load whose base is not {base}: {l}");
    }
}

/// Run the stage's code on the draw's ranges and array, as the back end
/// stages them: the constant file from its description, the array at
/// [`UBO_BASE`] with the four dwords a `load` of its last element may fetch
/// behind it, and block `k`'s range at `BLOCK_BASE + k * BLOCK_APART` with
/// nothing behind it, so a `load` past the block is refused.
fn run_stage(name: &str, st: &Stage, init: &[[u32; 4]]) -> Vec<[u32; 4]> {
    let mut file = vec![[0u32; 4]; st.contents.len().div_ceil(4).max(1)];
    for (k, (c, d)) in st.contents.iter().zip(&st.data).enumerate() {
        file[k / 4][k % 4] = match *c {
            SHC_VIV_CONST_UNUSED => 0,
            SHC_VIV_CONST_LITERAL => *d,
            SHC_VIV_CONST_UNIFORM => st.block[*d as usize],
            SHC_VIV_CONST_UBO_ADDR if *d == 0 => UBO_BASE,
            SHC_VIV_CONST_UBO_ADDR => BLOCK_BASE + (*d - 1) * BLOCK_APART,
            other => panic!("{name}: constant kind {other} is not modelled by this test"),
        };
    }
    let mut array = st.block.clone();
    array.extend([0u32; 4]);
    let mut mem: Vec<(u32, &[u32])> = vec![(UBO_BASE, &array)];
    for (k, r) in st.ubos.iter().enumerate() {
        mem.push((BLOCK_BASE + k as u32 * BLOCK_APART, r));
    }
    match run_mem(&decoded(st), init, &file, &mem) {
        Run::Done { regs, killed } => {
            assert!(!killed, "{name}: no discard");
            regs
        }
        Run::Unsupported(why) => panic!("{name}: the interpreter cannot run it: {why}"),
    }
}

/// `READ + tint` for the indexes `i` and `j` (each clamped into its array,
/// as the code clamps a run-time index).
fn expected((i, j): (i32, i32)) -> [f32; 4] {
    let (i, j) = (i.clamp(0, 254) as usize, j.clamp(0, 3) as usize);
    let read = [value(LAST_DWORD), value(E_DWORD + j * 4 + 3), value(i * 4), value(D_DWORD + i * 4 + 1)];
    core::array::from_fn(|l| read[l] + TINT[l])
}

/// The (`i`, `j`) pairs drawn with: both ends of each array, one between,
/// and one on each side outside.
const INDEXES: [(i32, i32); 6] = [(0, 3), (1, 0), (127, 2), (254, 3), (255, 4), (-1, -1)];

/// The block in the fragment stage.
#[test]
fn a_16384_byte_block_in_the_fragment_stage_is_loaded_from_memory() {
    let _g = context();
    let p = program(VS_PLAIN, &fs_block());
    let buf = bind_buffer();
    for index in INDEXES {
        let (vs, fs) = draw(p, index);
        check_code("fragment", &fs);
        assert!(!vs.contents.contains(&SHC_VIV_CONST_UBO_ADDR), "the vertex stage reads no block");
        let regs = run_stage("fragment", &fs, &[[0u32; 4]; 128]);
        let got = regs[usize::from(fs.color_out)].map(f32::from_bits);
        assert_eq!(got, expected(index), "o_color with (i, j) = {index:?}");
    }
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(1, &buf);
        glDeleteProgram(p);
    }
}

/// The block in the vertex stage.
#[test]
fn a_16384_byte_block_in_the_vertex_stage_is_loaded_from_memory() {
    let _g = context();
    let p = program(&vs_block(), FS_PLAIN);
    let buf = bind_buffer();
    const POSITION: [f32; 4] = [0.5, -0.25, 0.125, 1.0];
    for index in INDEXES {
        let (vs, fs) = draw(p, index);
        check_code("vertex", &vs);
        assert!(!fs.contents.contains(&SHC_VIV_CONST_UBO_ADDR), "the fragment stage reads no block");
        let mut init = [[0u32; 4]; 128];
        let reg = vs.inputs.iter().find(|(n, _)| n == "a_position").expect("the attribute's register").1;
        init[usize::from(reg)] = POSITION.map(f32::to_bits);
        let regs = run_stage("vertex", &vs, &init);
        let got = regs[usize::from(vs.pos_out)].map(f32::from_bits);
        let want: [f32; 4] = core::array::from_fn(|l| POSITION[l] + expected(index)[l]);
        assert_eq!(got, want, "gl_Position with (i, j) = {index:?}");
    }
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(1, &buf);
        glDeleteProgram(p);
    }
}

/// The block in both stages: each stage has its own address slot for the
/// block's range, and neither puts the block in the constant file, so the
/// two files together stay far below the registers the GPU has.
#[test]
fn a_16384_byte_block_in_both_stages_leaves_the_constant_file_free() {
    let _g = context();
    let p = program(&vs_block(), &fs_block());
    let buf = bind_buffer();
    let (vs, fs) = draw(p, (254, 3));
    check_code("vertex", &vs);
    check_code("fragment", &fs);
    let registers = vs.contents.len().div_ceil(4) + fs.contents.len().div_ceil(4);
    println!(
        "constant registers: vertex {}, fragment {}",
        vs.contents.len().div_ceil(4),
        fs.contents.len().div_ceil(4)
    );
    assert!(registers <= 320, "the two stages' constant files fit the GC7000UL: {registers} registers");
    let regs = run_stage("fragment", &fs, &[[0u32; 4]; 128]);
    assert_eq!(regs[usize::from(fs.color_out)].map(f32::from_bits), expected((254, 3)));
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(1, &buf);
        glDeleteProgram(p);
    }
}

/* ---- twelve blocks: a stage at the combined limit --------------------------- */

/// Blocks a stage may hold (GL_MAX_FRAGMENT_UNIFORM_BLOCKS, ES 3.0's twelve).
const BLOCKS: usize = 12;
/// What block `k`'s buffer holds more than block 0's, in every dword.
const BLOCK_STEP: f32 = 2048.0;

/// Twelve blocks of 16384 bytes, every member of each read: as much block
/// data as GL_MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS allows beside a
/// small default block. Each block has its own address slot (data `k + 1`)
/// and range, and every member is `load`ed from inside its own block, so
/// no offset passes 16384 bytes.
#[test]
fn twelve_blocks_of_16384_bytes_in_one_stage_are_loaded_from_memory() {
    let _g = context();
    assert!(geti(GL_MAX_FRAGMENT_UNIFORM_BLOCKS) >= BLOCKS as i64);
    let mut body = String::new();
    for k in 0..BLOCKS {
        body += &format!(
            "    s += vec4(blk[{k}].a[i].x, blk[{k}].b[i].y, blk[{k}].c[i].z + blk[{k}].d[i].w, blk[{k}].e[3].w);\n"
        );
    }
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(std140) uniform Big {{ {MEMBERS} }} blk[{BLOCKS}];\n\
         uniform highp int i;\nout vec4 o_color;\nvoid main() {{\n    vec4 s = vec4(0.0);\n{body}    o_color = s;\n}}\n"
    );
    let mut bufs = [0 as GLuint; BLOCKS];
    // SAFETY: plain GL calls; each buffer's data outlives its upload.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS_PLAIN));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0 as c_char; 1024];
        glGetProgramInfoLog(p, 1024, core::ptr::null_mut(), log.as_mut_ptr());
        assert_eq!(ok, 1, "link failed: {}", core::ffi::CStr::from_ptr(log.as_ptr()).to_string_lossy());
        glGenBuffers(BLOCKS as GLsizei, bufs.as_mut_ptr());
        for (k, buf) in bufs.iter().enumerate() {
            let name = CString::new(format!("Big[{k}]")).unwrap();
            let blk = glGetUniformBlockIndex(p, name.as_ptr());
            assert_ne!(blk, GL_INVALID_INDEX, "block {k} is active");
            glUniformBlockBinding(p, blk, k as GLuint);
            let data: Vec<u8> =
                (0..BLOCK_BYTES / 4).flat_map(|d| (value(d) + k as f32 * BLOCK_STEP).to_le_bytes()).collect();
            glBindBuffer(GL_UNIFORM_BUFFER, *buf);
            glBufferData(GL_UNIFORM_BUFFER, data.len() as GLsizeiptr, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
            glBindBufferBase(GL_UNIFORM_BUFFER, k as GLuint, *buf);
        }
        assert_eq!(glGetError(), GL_NO_ERROR);
        p
    };
    for index in [0, 254] {
        static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
        static IDX: [u16; 6] = [0, 1, 2, 2, 1, 3];
        // SAFETY: plain GL calls; the arrays are statics.
        let fst = unsafe {
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"i".as_ptr()), index);
            let loc = glGetAttribLocation(p, c"a_position".as_ptr());
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glVertexAttribPointer(loc as u32, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
            glEnableVertexAttribArray(loc as u32);
            *DRAWN.lock().unwrap() = None;
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
            glDisableVertexAttribArray(loc as u32);
            assert_eq!(glGetError(), GL_NO_ERROR, "the draw is accepted");
            DRAWN.lock().unwrap().take().expect("the draw reached the back end").1
        };
        /* every member of every block has its row in the reflection */
        let members: usize =
            fst.rows.iter().filter(|(n, _, _)| n.starts_with("blk[")).map(|(_, _, dw)| usize::from(*dw)).sum();
        assert_eq!(members, BLOCKS * BLOCK_BYTES / 4, "the twelve blocks whole: {:?}", fst.rows.len());
        assert_eq!(fst.ubos.len(), BLOCKS, "a range for each block");
        assert!(fst.ubos.iter().all(|r| r.len() == BLOCK_BYTES / 4), "each range holds its whole block");
        assert_eq!(fst.in_place.map(usize::from), Some(fst.block.len()), "the array as far as the code reads it");
        let mut slots: Vec<u32> = fst
            .contents
            .iter()
            .zip(&fst.data)
            .filter(|(c, _)| **c == SHC_VIV_CONST_UBO_ADDR)
            .map(|(_, d)| *d)
            .collect();
        slots.sort();
        assert_eq!(slots, (1..=BLOCKS as u32).collect::<Vec<_>>(), "one address slot per block, none for the array");
        let in_file =
            fst.contents.iter().zip(&fst.data).filter(|(c, d)| **c == SHC_VIV_CONST_UNIFORM && **d >= 4).count();
        assert!(in_file < 8, "the blocks are not in the constant file: {in_file} uniform dwords past the first row");
        assert!(fst.contents.len().div_ceil(4) <= 320, "the constant file fits the GC7000UL");
        let i = index as usize;
        let mut want = [0.0f32; 4];
        for k in 0..BLOCKS {
            let v = |d: usize| value(d) + k as f32 * BLOCK_STEP;
            let (b, c) = (255 * 4, 2 * 255 * 4);
            want[0] += v(i * 4);
            want[1] += v(b + i * 4 + 1);
            want[2] += v(c + i * 4 + 2) + v(D_DWORD + i * 4 + 3);
            want[3] += v(LAST_DWORD);
        }
        let regs = run_stage("fragment", &fst, &[[0u32; 4]; 128]);
        assert_eq!(regs[usize::from(fst.color_out)].map(f32::from_bits), want, "o_color with i = {index}");
    }
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(BLOCKS as GLsizei, bufs.as_ptr());
        glDeleteProgram(p);
    }
}
