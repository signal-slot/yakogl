// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Uniform-value variants (issue #29236): the PowerVR's draws take the
//! program's vertex shader compiled with the uniform word its branches read
//! as the value the draw has, through the public GL API on the host.
//!
//! Mapbox's line shader reads a mask from a uniform block and branches on
//! each bit; Streets draws its lines with three masks (0x0, 0x90, 0x1). The
//! shader here is ours, in that shape (`tests/pvr_line_vs_cost.rs`'s). Each
//! draw's vertex shader is run on the byte model (`tests/usc_exec`) and its
//! outputs compared with what the GLSL defines; the general shader, drawn
//! past the cap, is held to the same values. Pinned: one compile per value,
//! the variant found again for a value seen before, the general shader past
//! the cap and for a value that saves too little, the program's values
//! changing too often switching the keying off, a buffer write between two
//! draws seen, no word of a block copied on the CPU, the heap block given
//! back with the program.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_uniform_variants
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test pvr_uniform_variants
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

mod usc_exec;

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{gles_attribf_bit, GlesDraw, GlesHeap, YakoglBackend, GLES_ATTRIBF_RAW};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::backend::{uni_key_of, vtx_key_of};
use yakogl::shaderc::{ShcShader, UniKey, VtxKey};

/* ---- a context on the host ------------------------------------------------ */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    /* a page at least, as the Zephyr OSAL rounds */
    let mem = Box::leak(vec![0u8; size.next_multiple_of(4096)].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out =
        OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size: mem.len(), impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem { cpu: core::ptr::null_mut(), gpu: 0, phys: 0, size: 0, impl_: core::ptr::null_mut() };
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

/// What the back end was handed for one draw.
#[derive(Clone, Copy)]
struct Drawn {
    /// The draw's vertex shader (a copy; its record lives while the program
    /// or the variant holds it).
    vs: ShcShader,
    uni: UniKey,
    vtx: VtxKey,
}

// SAFETY: the shader's pointers are into the compiler's keep region; the
// tests that read them are serialised by `context`.
unsafe impl Send for Drawn {}

static DRAWS: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the draw and its vertex shader are valid for the call.
    let vs = *(*d).vs;
    DRAWS.lock().unwrap().push(Drawn { vs, uni: uni_key_of(&vs), vtx: vtx_key_of(&vs) });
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

/// A PowerVR-shaped back end: float32 as it lies, and raw words.
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"pvr-uniform-variants".as_ptr() as *const c_char,
    native_attrib_formats: gles_attribf_bit(GLES_ATTRIBF_RAW),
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

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: all tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    DRAWS.lock().unwrap().clear();
    g
}

fn shader(kind: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(kind);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// A linked program, in use; `names` bound to locations 0, 1, ...
fn program(vs: &str, fs: &str, names: &[&str]) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        for (i, n) in names.iter().enumerate() {
            let n = CString::new(*n).unwrap();
            glBindAttribLocation(p, i as GLuint, n.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        glUseProgram(p);
        p
    }
}

/// A buffer object holding `data`, bound to `target`.
fn buffer(target: GLenum, data: &[u32]) -> GLuint {
    // SAFETY: plain GL calls; `data` outlives glBufferData.
    unsafe {
        let mut b = 0;
        glGenBuffers(1, &mut b);
        glBindBuffer(target, b);
        glBufferData(target, (data.len() * 4) as GLsizeiptr, data.as_ptr() as *const c_void, GL_DYNAMIC_DRAW);
        b
    }
}

/// One point drawn: what the back end was handed.
fn draw() -> Drawn {
    // SAFETY: plain GL calls.
    unsafe {
        glDrawArrays(GL_POINTS, 0, 1);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    let mut all = DRAWS.lock().unwrap();
    assert_eq!(all.len(), 1, "one draw reached the back end");
    all.pop().unwrap()
}

fn f(v: f32) -> u32 {
    v.to_bits()
}

fn name(n: &[c_char]) -> String {
    n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/* ---- the byte model -------------------------------------------------------- */

/// One vertex of `sh` on the byte model: its outputs by varying name.
/// `uniforms` by name (the default block), `blocks` the bytes of each block
/// in declaration order, `attribs` by name.
fn run(
    sh: &ShcShader,
    uniforms: &[(&str, &[u32])],
    blocks: &[&[u32]],
    attribs: &[(&str, &[u32])],
) -> BTreeMap<String, [u32; 4]> {
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    let need = (sh.uniform_dwords as usize + 64).max(inp.shared.len());
    let fill = inp.shared[0];
    inp.shared.resize(need, fill);
    // SAFETY: the record's rows live as long as the compile's keep.
    let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
    for (n, v) in uniforms {
        let u = rows.iter().find(|u| name(&u.name) == *n).unwrap_or_else(|| panic!("{n}"));
        for (k, x) in v.iter().enumerate() {
            inp.shared[u.dword_off as usize + k] = *x;
        }
    }
    /* the block pairs, when the stage reads blocks in place: the array's at
     * ubo_addr_off1 - 1, then one per block (tests/pvr_line_vs_cost.rs) */
    if let Some(rec) = yakogl::shaderc::online::backend::pvr_ubo_record(sh) {
        let pair = rec.ubo_addr_off1 as usize - 1;
        let array = 0x0000_0080_0000_0000u64;
        let addr = |k: u64| 0x0000_0081_0000_0000u64 + k * 0x10_0000;
        inp.shared[pair] = array as u32;
        inp.shared[pair + 1] = (array >> 32) as u32;
        for k in 0..rec.blocks as usize {
            let a = addr(k as u64);
            inp.shared[pair + 2 + 2 * k] = a as u32;
            inp.shared[pair + 3 + 2 * k] = (a >> 32) as u32;
        }
        inp.mem.push((array, inp.shared[..sh.uniform_dwords as usize].to_vec()));
        for (k, b) in blocks.iter().enumerate() {
            inp.mem.push((addr(k as u64), b.to_vec()));
        }
    }
    assert!(blocks.is_empty() || yakogl::shaderc::online::backend::pvr_ubo_record(sh).is_some());
    for a in &sh.attribs[..sh.num_attribs as usize] {
        let (_, v) = attribs.iter().find(|(n, _)| *n == name(&a.name)).unwrap_or_else(|| panic!("{}", name(&a.name)));
        for (k, x) in v.iter().enumerate() {
            inp.vtxin[a.vi_reg as usize + k] = *x;
        }
    }
    let out =
        usc_exec::run_binary(&sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>(), &inp, true)
            .expect("the model runs it");
    let at = |o: u32| -> [u32; 4] { core::array::from_fn(|c| out.get(&(o + c as u32)).copied().unwrap_or(0)) };
    let mut by_name: BTreeMap<String, [u32; 4]> =
        sh.varyings[..sh.num_varyings as usize].iter().map(|v| (name(&v.name), at(u32::from(v.vtxout_off)))).collect();
    /* gl_Position: the vertex record's first four dwords */
    by_name.insert("gl_Position".into(), at(0));
    by_name
}

/* ---- a mask in a uniform block (GLSL ES 3.00) ------------------------------ */

/// Mapbox's `readLinePaintProperties` cut to five properties
/// (`tests/pvr_line_vs_cost.rs`): a mask and a block size in header row 0,
/// each property's offset in a header lane, a property read under its mask
/// bit.
#[cfg(not(feature = "report-es2"))]
const LINE_VS: &str = "#version 300 es
precision highp float;
layout(std140) uniform Header { uvec4 header[3]; } u_h;
layout(std140) uniform Props { vec4 props[64]; } u_p;
uniform vec4 u_fallback;
in float a_feature_index;
in ivec2 a_pos;
out vec4 v_color;
out vec4 v_floats;
vec4 readColor(uint base, bool dd, uint off, vec4 fb) {
    if (!dd) return fb;
    vec4 v = u_p.props[base + off];
    return vec4(v.xy, v.x * 2.0, v.y * 0.5);
}
float readFloat(uint base, bool dd, uint off, float fb) {
    if (!dd) return fb;
    vec4 s = u_p.props[base + off];
    return s.x + s.y;
}
void main() {
    uint mask = u_h.header[0][0];
    uint blockSize = u_h.header[0][2];
    uint base = uint(a_feature_index) * blockSize;
    v_color = readColor(base, (mask & (1u << 0u)) != 0u, u_h.header[0][3], u_fallback);
    v_floats = vec4(
        readFloat(base, (mask & (1u << 1u)) != 0u, u_h.header[1][0], u_fallback.x),
        readFloat(base, (mask & (1u << 2u)) != 0u, u_h.header[1][1], u_fallback.y),
        readFloat(base, (mask & (1u << 3u)) != 0u, u_h.header[1][2], u_fallback.z),
        readFloat(base, (mask & (1u << 4u)) != 0u, u_h.header[1][3], u_fallback.w));
    gl_Position = vec4(vec2(a_pos), float(u_h.header[2].x), 1.0);
}
";

#[cfg(not(feature = "report-es2"))]
const LINE_FS: &str = "#version 300 es
precision mediump float;
in vec4 v_color;
in vec4 v_floats;
out vec4 o;
void main() { o = v_color + v_floats; }
";

/// The header: mask, block size and the five offsets, then row 2.
#[cfg(not(feature = "report-es2"))]
fn header(mask: u32) -> [u32; 12] {
    [mask, 0, 6, 1, 2, 3, 4, 5, f(7.5), 0, 0, 0]
}

/// 64 vec4s, element e = (e*1000 + 517.0, -(e*3 + 0.25), e, 0).
#[cfg(not(feature = "report-es2"))]
fn props() -> Vec<u32> {
    (0..64u32).flat_map(|e| [f(e as f32 * 1000.0 + 517.0), f(-(e as f32 * 3.0 + 0.25)), f(e as f32), 0]).collect()
}

#[cfg(not(feature = "report-es2"))]
const FALLBACK: [f32; 4] = [-1.0, -2.0, -3.0, -4.0];

/// The outputs the GLSL defines for `mask`, feature 2 (base 12).
#[cfg(not(feature = "report-es2"))]
fn want(mask: u32) -> BTreeMap<String, [u32; 4]> {
    let p = props();
    let el = |e: usize| [f32::from_bits(p[4 * e]), f32::from_bits(p[4 * e + 1])];
    let base = 2 * 6;
    let color = if mask & 1 != 0 {
        let [x, y] = el(base + 1);
        [x, y, x * 2.0, y * 0.5].map(f)
    } else {
        FALLBACK.map(f)
    };
    let floats: [u32; 4] = core::array::from_fn(|k| {
        if mask & (2 << k) != 0 {
            let [x, y] = el(base + 2 + k);
            f(x + y)
        } else {
            f(FALLBACK[k])
        }
    });
    /* (3, -4), the header's row 2 lane 0 (7.5's bits) as a uint */
    let pos = [3.0f32, -4.0, f(7.5) as f32, 1.0].map(f);
    BTreeMap::from([("v_color".into(), color), ("v_floats".into(), floats), ("gl_Position".into(), pos)])
}

/// A program of [`LINE_VS`] with its two blocks bound and one vertex,
/// feature 2 at (3, -4); the header buffer, whose mask [`set_mask`] writes.
#[cfg(not(feature = "report-es2"))]
fn line_program() -> (GLuint, GLuint) {
    use yakogl::gl::es3::glBindBufferBase;
    let p = program(LINE_VS, LINE_FS, &["a_feature_index", "a_pos"]);
    // SAFETY: plain GL calls; the names are NUL-terminated.
    unsafe {
        let hb = buffer(GL_UNIFORM_BUFFER, &header(0));
        let pb = buffer(GL_UNIFORM_BUFFER, &props());
        for (k, n, b) in [(0u32, c"Header", hb), (1, c"Props", pb)] {
            let i = glGetUniformBlockIndex(p, n.as_ptr());
            glUniformBlockBinding(p, i, k);
            glBindBufferBase(GL_UNIFORM_BUFFER, k, b);
        }
        let l = glGetUniformLocation(p, c"u_fallback".as_ptr());
        glUniform4f(l, FALLBACK[0], FALLBACK[1], FALLBACK[2], FALLBACK[3]);
        let vb = buffer(GL_ARRAY_BUFFER, &[f(2.0), 3, (-4i32) as u32]);
        glVertexAttribPointer(0, 1, GL_FLOAT, GL_FALSE as GLboolean, 12, core::ptr::null());
        glVertexAttribIPointer(1, 2, GL_INT, 12, 4 as *const c_void);
        glEnableVertexAttribArray(0);
        glEnableVertexAttribArray(1);
        let _ = vb;
        (p, hb)
    }
}

/// The header's mask word written with glBufferSubData.
#[cfg(not(feature = "report-es2"))]
fn set_mask(hb: GLuint, mask: u32) {
    // SAFETY: plain GL calls; 4 bytes of a 48-byte buffer.
    unsafe {
        glBindBuffer(GL_UNIFORM_BUFFER, hb);
        glBufferSubData(GL_UNIFORM_BUFFER, 0, 4, &mask as *const u32 as *const c_void);
    }
}

/// The outputs of a draw's vertex shader for `mask` in the header.
#[cfg(not(feature = "report-es2"))]
fn outputs(d: &Drawn, mask: u32) -> BTreeMap<String, [u32; 4]> {
    let h = header(mask);
    let p = props();
    let fb = FALLBACK.map(f);
    run(&d.vs, &[("u_fallback", &fb)], &[&h, &p], &[("a_feature_index", &[f(2.0)]), ("a_pos", &[3, (-4i32) as u32])])
}

/// The three masks Streets draws its lines with, each twice: one variant
/// compiled per mask, keyed on the header's word 0 with the mask the buffer
/// holds at the draw, found again the second time (the same code), and
/// computing what the GLSL defines; much shorter than the program's own
/// shader. No word of a block is copied on the CPU (the stage reads its
/// blocks in place: the key's one word is read, not copied). Revert check:
/// with `uvar::for_draw` answering `None`, every draw has no uniform key.
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_block_mask_takes_one_variant_per_value() {
    let _g = context();
    let (blocks0, compiled0) = uniform_variant_counts();
    let copied0 = block_words_copied();
    let (p, hb) = line_program();
    let mut first: BTreeMap<u32, Drawn> = BTreeMap::new();
    for (k, mask) in [0u32, 0x90, 0x1, 0, 0x90, 0x1].into_iter().enumerate() {
        set_mask(hb, mask);
        let d = draw();
        assert_eq!(d.uni.n, 1, "mask {mask:#x}: one word keyed");
        assert_eq!(d.uni.value[0], mask, "the value the buffer holds at the draw");
        assert_eq!(d.vtx, VtxKey::NONE, "the arrays are read as they lie");
        assert_eq!(outputs(&d, mask), want(mask), "mask {mask:#x}");
        let (_, compiled) = uniform_variant_counts();
        assert_eq!(compiled - compiled0, (k + 1).min(3) as u32, "draw {k}: one compile per value");
        match first.get(&mask) {
            Some(f) => assert_eq!(f.vs.usc, d.vs.usc, "mask {mask:#x}: the variant found again"),
            None => {
                first.insert(mask, d);
            }
        }
    }
    assert_eq!(uniform_variant_counts().0, blocks0 + 1, "one heap block for the program");
    assert_eq!(block_words_copied(), copied0, "no block word copied on the CPU");
    // SAFETY: plain GL calls.
    unsafe { glDeleteProgram(p) };
    stop_using();
    assert_eq!(uniform_variant_counts().0, blocks0, "the block goes with the program");
}

/// glDeleteProgram of the current program frees it once it stops being
/// current: use program 0.
fn stop_using() {
    // SAFETY: plain GL call.
    unsafe { glUseProgram(0) };
}

/// Four values fill the program's slots; a fifth, while they are all in
/// use, draws with the general shader (no compile), which computes the same
/// values. Once the others have gone unused for 64 draws, a new value takes
/// the oldest slot; after eight such replacements the program keys no more,
/// not even a value it holds a variant for. Revert check: without the idle
/// test in `variant_for` the fifth value compiles.
#[test]
#[cfg(not(feature = "report-es2"))]
fn past_the_cap_the_general_shader_draws() {
    let _g = context();
    let (p, hb) = line_program();
    let (_, c0) = uniform_variant_counts();
    let compiled = || uniform_variant_counts().1 - c0;
    /* bits 8.. are not properties: every value computes mask 0's outputs
     * but is a key of its own */
    for k in 0..4u32 {
        set_mask(hb, 0x100 << k);
        assert_eq!(draw().uni.value[0], 0x100 << k);
    }
    assert_eq!(compiled(), 4);
    set_mask(hb, 0x1001);
    let d = draw();
    assert!(d.uni.is_none(), "all four slots in use: the general shader");
    assert_eq!(compiled(), 4, "and no compile");
    assert_eq!(outputs(&d, 0x1001), want(0x1001), "the general shader computes the same");
    assert!(d.vs.usc_dw * 7 >= draw_with(hb, 0x100).vs.usc_dw * 8, "the variant is an eighth shorter at least");
    /* 0x100 used for 64 draws: the other three are idle, the new value
     * takes the oldest */
    let mut next = 0x2000u32;
    for round in 0..8 {
        for _ in 0..64 {
            draw_with(hb, 0x100);
        }
        let d = draw_with(hb, next);
        assert_eq!(d.uni.value[0], next, "round {round}: an idle slot taken");
        assert_eq!(compiled(), 5 + round);
        next += 1;
    }
    let d = draw_with(hb, 0x100);
    assert!(d.uni.is_none(), "eight replacements: the program keys no more");
    let d = draw_with(hb, next);
    assert!(d.uni.is_none());
    assert_eq!(compiled(), 12);
    assert_eq!(outputs(&d, next), want(next));
    // SAFETY: plain GL calls.
    unsafe { glDeleteProgram(p) };
    stop_using();
}

#[cfg(not(feature = "report-es2"))]
fn draw_with(hb: GLuint, mask: u32) -> Drawn {
    set_mask(hb, mask);
    draw()
}

/// `a_pos` from an array of shorts, which the PowerVR's fetch moves as raw
/// words for the vertex shader to decode (issue #29188): the uniform-value
/// variant is compiled for that vertex-input key too, so the draw keeps
/// both. Revert check: `uvar::for_draw` compiling with `VtxKey::NONE`
/// fails here (the draw's shader has no vertex-input key).
#[test]
#[cfg(not(feature = "report-es2"))]
fn the_variant_also_decodes_the_raw_arrays() {
    let _g = context();
    let (p, hb) = line_program();
    // SAFETY: plain GL calls: feature 2 and (3, -4) as two shorts.
    unsafe {
        let packed = (3u32 & 0xffff) | ((-4i32 as u32) << 16);
        let vb = buffer(GL_ARRAY_BUFFER, &[f(2.0), packed]);
        let _ = vb;
        glVertexAttribPointer(0, 1, GL_FLOAT, GL_FALSE as GLboolean, 8, core::ptr::null());
        glVertexAttribIPointer(1, 2, GL_SHORT, 8, 4 as *const c_void);
    }
    for mask in [0u32, 0x90] {
        let d = draw_with(hb, mask);
        assert_eq!(d.uni.value[0], mask);
        assert!(!d.vtx.is_none(), "the short array is keyed");
        let h = header(mask);
        let pr = props();
        let fb = FALLBACK.map(f);
        let packed = (3u32 & 0xffff) | ((-4i32 as u32) << 16);
        let got =
            run(&d.vs, &[("u_fallback", &fb)], &[&h, &pr], &[("a_feature_index", &[f(2.0)]), ("a_pos", &[packed])]);
        assert_eq!(got, want(mask), "mask {mask:#x}");
    }
    // SAFETY: plain GL calls.
    unsafe { glDeleteProgram(p) };
    stop_using();
}

/* ---- a default-block word (GLSL ES 1.00) ----------------------------------- */

/// Steps of the chain mode 0 skips: long enough that the test and branch
/// around it are less than an eighth of the shader.
const CHAIN: usize = 48;

/// A mode word in the default block: mode 0 skips a long chain, any other
/// mode runs it.
fn mode_vs() -> String {
    format!(
        "uniform int u_mode;
uniform vec4 u_a;
attribute vec4 a_p;
varying vec4 v;
void main() {{
    vec4 r = a_p;
    if (u_mode != 0) {{ {} }}
    v = r;
    gl_Position = r;
}}
",
        "r = r * u_a + vec4(1.0); ".repeat(CHAIN)
    )
}
const MODE_FS: &str = "precision mediump float; varying vec4 v; void main() { gl_FragColor = v; }";

/// `v` for `mode`, a_p (1, 2, 3, 4), u_a 0.5: each step one rounding,
/// fused or not (the product by 0.5 is exact).
fn mode_want(mode: i32) -> [u32; 4] {
    let mut r = [1.0f32, 2.0, 3.0, 4.0];
    if mode != 0 {
        for _ in 0..CHAIN {
            r = r.map(|x| x * 0.5 + 1.0);
        }
    }
    r.map(f)
}

/// A default-block word is keyed from the program's uniform array (what
/// glUniform1i wrote). Mode 0 drops the chain: a variant. Mode 1 keeps it:
/// its variant saves only the test, less than an eighth, so the key is
/// kept as "no gain" and the draw takes the general shader, without a
/// second compile. Both compute what the GLSL defines. Revert check:
/// without the "no gain" test in `variant_for`, mode 1's draws have a key.
#[test]
fn a_default_uniform_word_is_keyed_and_a_value_that_saves_little_is_not() {
    let _g = context();
    let p = program(&mode_vs(), MODE_FS, &["a_p"]);
    let (_, c0) = uniform_variant_counts();
    // SAFETY: plain GL calls.
    let mode = unsafe {
        glUniform4f(glGetUniformLocation(p, c"u_a".as_ptr()), 0.5, 0.5, 0.5, 0.5);
        let vb = buffer(GL_ARRAY_BUFFER, &[f(1.0), f(2.0), f(3.0), f(4.0)]);
        let _ = vb;
        glVertexAttribPointer(0, 4, GL_FLOAT, GL_FALSE as GLboolean, 16, core::ptr::null());
        glEnableVertexAttribArray(0);
        glGetUniformLocation(p, c"u_mode".as_ptr())
    };
    let set = |m: i32| {
        // SAFETY: plain GL call on the current program.
        unsafe { glUniform1i(mode, m) }
    };
    let ua = [f(0.5); 4];
    let run_v = |d: &Drawn, m: u32| {
        let o = run(&d.vs, &[("u_mode", &[m]), ("u_a", &ua)], &[], &[("a_p", &[f(1.0), f(2.0), f(3.0), f(4.0)])]);
        assert_eq!(o["v"], o["gl_Position"]);
        o["v"]
    };
    set(0);
    let d0 = draw();
    assert_eq!(d0.uni.n, 1, "u_mode keyed");
    assert_eq!(d0.uni.value[0], 0);
    assert!(d0.vtx.is_none(), "a float array is read as it lies");
    assert_eq!(run_v(&d0, 0), mode_want(0));
    assert_eq!(uniform_variant_counts().1 - c0, 1);
    set(1);
    let d1 = draw();
    assert!(d1.uni.is_none(), "mode 1 saves less than an eighth: the general shader");
    assert_eq!(run_v(&d1, 1), mode_want(1));
    assert!(d0.vs.usc_dw * 8 <= d1.vs.usc_dw * 7, "mode 0's variant is an eighth shorter at least");
    assert_eq!(uniform_variant_counts().1 - c0, 2, "mode 1 was compiled once");
    let d1 = draw();
    assert!(d1.uni.is_none());
    assert_eq!(uniform_variant_counts().1 - c0, 2, "and not again");
    set(0);
    assert_eq!(draw().vs.usc, d0.vs.usc, "mode 0's variant found again");
    // SAFETY: plain GL calls.
    unsafe { glDeleteProgram(p) };
    stop_using();
}

/* ---- room for the application's shaders ------------------------------------ */

/// The keep region's free bytes now.
#[cfg(not(feature = "report-es2"))]
fn keep_free() -> usize {
    use yakogl::shaderc::online::store;
    store::keep_size() - store::keep_in_use()
}

/// A vertex shader object of [`LINE_VS`]'s code, its own text (and so its
/// own record) by `k`; `None` when glCompileShader refused it.
#[cfg(not(feature = "report-es2"))]
fn filler(k: usize) -> Option<GLuint> {
    let text = CString::new(format!("{LINE_VS}// filler {k}\n")).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(GL_VERTEX_SHADER);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok == 1 {
            Some(s)
        } else {
            glDeleteShader(s);
            None
        }
    }
}

/// A variant only makes a draw faster; the application's shader is not
/// optional (issue #29236: on the board, three variants of Streets' line
/// shader filled the keep region and the next application shader was
/// refused, so a program was never linked and its draws were lost).
///
/// The three masks build their variants while the region has room. The
/// application then fills the region with shaders (each fits as it is),
/// and compiles and links one more program, which fits only in the
/// variants' room: it compiles and links, the variants given back. The
/// masks then draw what the GLSL defines with the program's own shader:
/// with the region this full a variant is not built (it would take the
/// reserve the compiler keeps for the draw's own compiles). Revert check:
/// with `draw::with_keep_room` running the compile once, the last
/// program's vertex shader is refused for want of keep room.
#[test]
#[cfg(not(feature = "report-es2"))]
fn the_applications_shaders_take_the_room_of_variants() {
    let _g = context();
    let evicted0 = variants_evicted();
    let (p, hb) = line_program();
    let in_use0 = yakogl::shaderc::online::store::keep_in_use();
    for mask in [0u32, 0x90, 0x1] {
        let d = draw_with(hb, mask);
        assert_eq!(d.uni.n, 1, "mask {mask:#x}: a variant");
        assert_eq!(outputs(&d, mask), want(mask), "mask {mask:#x}");
    }
    let held = yakogl::shaderc::online::store::keep_in_use() - in_use0;
    assert!(held > 0, "the variants hold keep bytes");

    /* one filler's bytes, then as many more as the free bytes hold */
    let free = keep_free();
    let first = filler(0).expect("the first filler fits");
    let one = free - keep_free();
    assert!(one > 0);
    let mut fillers = vec![first];
    for k in 1..free / one {
        fillers.push(filler(k).unwrap_or_else(|| panic!("filler {k} refused: {} bytes free", keep_free())));
    }
    assert_eq!(variants_evicted(), evicted0, "the fillers fitted as they were");
    assert!(keep_free() < one && keep_free() + held >= one, "one more vertex shader fits only in the variants' room");

    /* one more program: compiled and linked */
    let extra = program(&format!("{LINE_VS}// one more\n"), LINE_FS, &["a_feature_index", "a_pos"]);
    assert!(variants_evicted() > evicted0, "the variants gave their room back");
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(p) };

    /* the masks draw right again, with the program's own shader */
    let (_, compiled0) = uniform_variant_counts();
    for mask in [0u32, 0x90, 0x1] {
        let d = draw_with(hb, mask);
        assert!(d.uni.is_none(), "mask {mask:#x}: no variant in the reserve");
        assert_eq!(outputs(&d, mask), want(mask), "mask {mask:#x} after the fill");
    }
    assert_eq!(uniform_variant_counts().1, compiled0, "and none compiled");

    // SAFETY: plain GL calls.
    unsafe {
        for s in fillers {
            glDeleteShader(s);
        }
        glDeleteProgram(extra);
        glDeleteProgram(p);
    }
    stop_using();
}
