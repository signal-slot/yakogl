// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The values of a reduced dEQP-GLES3.functional.ubo.random.
//! nested_structs_instance_arrays.16 on V3D 4.2 (issue #339). HOST-ONLY.
//!
//! The case failed with "Image compare failed" because of a register
//! allocation fault in `allocate_from` (src/shaderc/online/v3d/alloc.rs).
//! On V3D 4.2 an `ldvary` leaves the varying's C term in r5 until a later
//! FADD reads it. Since 205bf675e the allocator works on an operation order
//! made before allocation, which could put a uniform load between the two;
//! the load was given r5 too, and the FADD added the uniform instead of the
//! C term. 1f389f2a8 repaired it with the `c_pending` marks.
//! tests/es2_v3d_conv_cterm.rs guards the same fault through two ES 2.0
//! shaders; this one is the uniform-block shape.
//!
//! The fault depends on the order of the operations, and close variants of
//! the program below did not show it: do not edit the shader text. Without
//! the `c_pending` condition the green channel is -3.0 instead of 1.0.
//!
//! The block is bound and uploaded through the GL API, and the fragment
//! program runs on the QPU interpreter (`sim::run`) over the dwords the
//! draw handed the back end. The test also scans the fragment code: from an
//! `ldvary` to the word that reads its C term from r5, no word writes r5.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d_ubo_random_nested16
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "gpu-v3d", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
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
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target, V3dProgram};
use yakogl::shaderc::online::v3d::isa::{add_op_args, mul_op_args, num_src, Instr, Mux};
use yakogl::shaderc::online::v3d::listing::write_instr;
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Varying, LANES};
use yakogl::shaderc::online::{lower, sema};

const FS: &str = "#version 300 es
in mediump float v_vtxResult;
layout(location = 0) out mediump vec4 o;
layout(std140) uniform B { highp vec4 u; };
void main() {
  highp float r = u.w == 1.0 ? 1.0 : 0.0;
  r *= u.x + 2.0 + 1.0;
  r *= u.y - 3.0 + 1.0;
  o = vec4(1.0, v_vtxResult * r, r, 1.0);
}
";

const VS: &str = "#version 300 es
in highp vec4 a_position;
out mediump float v_vtxResult;
void main (void)
{
    gl_Position = a_position;
    v_vtxResult = a_position.w;
}
";

/// The block's `vec4 u`.
const U: [f32; 4] = [-2.0, 3.0, 5.0, 1.0];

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

/// The fragment stage's block of dwords as the last draw handed it over.
static DRAWN: Mutex<Option<Vec<u32>>> = Mutex::new(None);

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    assert!(!d.fs_uniform_cpu.is_null(), "a fragment block");
    let fs = core::slice::from_raw_parts(d.fs_uniform_cpu as *const u32, usize::from(d.fs_uniform_dwords));
    *DRAWN.lock().unwrap() = Some(fs.to_vec());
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
    name: c"v3d-ubo-random-nested16".as_ptr() as *const c_char,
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

/* ---- the GL side: link, bind, upload, draw --------------------------------- */

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls on one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "the shader compiles:\n{text}");
        s
    }
}

/// Draws `VS` + `FS` with `U` bound as block `B`, and returns the fragment
/// stage's block the back end was handed.
fn gl_draw() -> Vec<u32> {
    static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    static IDX: [u16; 6] = [0, 1, 2, 2, 1, 3];
    // SAFETY: both tables are statics, and one test calls this once; every
    // pointer a GL call is given outlives the call and holds what is asked.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &BACKEND;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert!(!yakogl::gl::context::gl_context_create(64, 64).is_null());
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glUseProgram(p);
        let mut buf = 0u32;
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_UNIFORM_BUFFER, buf);
        let size = core::mem::size_of_val(&U) as GLsizeiptr;
        glBufferData(GL_UNIFORM_BUFFER, size, U.as_ptr() as *const c_void, GL_STATIC_DRAW);
        let k = glGetUniformBlockIndex(p, c"B".as_ptr());
        assert_ne!(k, GL_INVALID_INDEX, "block B");
        glUniformBlockBinding(p, k, 0);
        glBindBufferBase(GL_UNIFORM_BUFFER, 0, buf);
        let a = glGetAttribLocation(p, c"a_position".as_ptr());
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(a as u32, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(a as u32);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw");
    }
    DRAWN.lock().unwrap().take().expect("a draw reached the back end")
}

/* ---- the V3D side: compile, resolve the stream, run on the interpreter ----- */

fn with_program<R>(f: impl FnOnce(&V3dProgram<'_>) -> R) -> R {
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let v = a.alloc_str(VS).expect("arena");
    let fr = a.alloc_str(FS).expect("arena");
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, v).unwrap_or_else(|e| panic!("the VS lowers: {}", e.msg));
    let fr = lower::compile_to_ir(&a, sema::Stage::Fragment, fr).unwrap_or_else(|e| panic!("the FS lowers: {}", e.msg));
    let p = compile_program(&v.module, &fr.module, Prim::Triangles, Target { vpm_size: 65536 }, &a)
        .unwrap_or_else(|e| panic!("the program compiles: {e:?}"));
    f(&p)
}

/// The four components of lane 0's colour write (two words of f16 pairs),
/// with W = 1 and `v_vtxResult` = vary * W + C = 1 (vary 0, C 1), so that
/// the value comes from the C term.
fn fs_colour(p: &V3dProgram<'_>, block: &[u32]) -> Result<[f32; 4], String> {
    let stream =
        p.fs.code
            .uniforms
            .iter()
            .map(|u| match u.contents {
                0 => Ok(u.data),
                1 => Ok(block[u.data as usize]),
                c => Err(format!("uniform contents {c} (data {:#x}) not modelled by this test", u.data)),
            })
            .collect::<Result<Vec<u32>, String>>()?;
    let one = [1.0f32.to_bits(); LANES];
    let zero = [0u32; LANES];
    assert_eq!(p.fs.input_slots.len(), 1, "one varying");
    let varyings = vec![Varying { vary: zero, c: one }];
    let inputs = FsInputs { w: one, w_centroid: one, z: zero, x: zero, y: zero, back_facing: [false; LANES], varyings };
    let env = Env { threads: p.fs.threads, ..Env::default() };
    let o = sim::run(p.fs.code.words, &stream, &Inputs::Fragment(Box::new(inputs)), &env).map_err(|e| e.to_string())?;
    let w: Vec<u32> = o.tlb.iter().filter(|w| w.config.is_none()).filter_map(|w| w.value[0]).collect();
    if w.len() != 2 {
        return Err(format!("{} colour words written: {:#x?}", w.len(), o.tlb));
    }
    Ok(core::array::from_fn(|c| {
        let h = if c % 2 == 0 { w[c / 2] & 0xffff } else { w[c / 2] >> 16 };
        sim::half_to_f32(h as u16)
    }))
}

/// The `ldvary` words (index into the fragment code) after which r5 is
/// written before the C term is read from it, or never read: the `ldvary`
/// puts the C term there, and a plain `ldunif`, another `ldvary` or an ALU
/// write to magic r5 (waddr 5) replaces it.
fn c_term_clobbers(p: &V3dProgram<'_>) -> (usize, Vec<usize>) {
    let mut total = 0;
    let mut bad = Vec::new();
    /* the ldvary whose C term is in r5 or on its way there, unread */
    let mut pending: Option<usize> = None;
    for (w, i) in p.fs.code.instrs.iter().enumerate() {
        let Instr::Alu(alu) = i else { continue };
        let (add, mul) = (&alu.add, &alu.mul);
        let add_n = num_src(add_op_args(add.op));
        let mul_n = num_src(mul_op_args(mul.op));
        let reads_r5 =
            [(add_n >= 1, add.a.mux), (add_n >= 2, add.b.mux), (mul_n >= 1, mul.a.mux), (mul_n >= 2, mul.b.mux)]
                .iter()
                .any(|&(used, m)| used && m == Mux::R5);
        /* a read takes r5 as it was before this word's writes land */
        if reads_r5 && pending.is_some_and(|k| w >= k + 2) {
            pending = None;
        }
        let writes_r5 = alu.sig.ldunif || (add.magic && add.waddr == 5) || (mul.magic && mul.waddr == 5);
        if writes_r5 || alu.sig.ldvary {
            bad.extend(pending.take());
        }
        if alu.sig.ldvary {
            total += 1;
            pending = Some(w);
        }
    }
    bad.extend(pending);
    (total, bad)
}

fn listing(p: &V3dProgram<'_>) -> Vec<String> {
    p.fs.code
        .instrs
        .iter()
        .map(|i| {
            let mut s = String::new();
            write_instr(&mut s, i).unwrap();
            s
        })
        .collect()
}

#[test]
fn a_uniform_block_load_does_not_take_r5_from_a_varyings_c_term() {
    let block = gl_draw();
    assert_eq!(block, U.map(f32::to_bits), "the block the draw handed over");
    with_program(|p| {
        let ops = listing(p);
        /* Mesa 26.2.1 gives (1, 1, 1, 1) too */
        assert_eq!(fs_colour(p, &block), Ok([1.0; 4]), "{ops:#?}");
        let (ldvarys, bad) = c_term_clobbers(p);
        assert_eq!(ldvarys, 1, "{ops:#?}");
        assert!(bad.is_empty(), "ldvary words whose C term is replaced before it is read: {bad:?}\n{ops:#?}");
    })
}
