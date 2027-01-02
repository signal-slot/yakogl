// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! gl_test case 262 `vsfscost` built with `VSFSCOST_NXP_WINDOW`
//! (driver/tools/pvrlab/gl_test_vsfscost.inc): its two runs of an arm write
//! the two sets of vertex-window words it names. A draw with one vertex
//! output writes NXP's `VS_HALTI5_OUTPUT_COUNT` (0x870) 0x0801 and
//! `VS_HALTI5_UNK008A0` (0x8A0) 0x01008005 in the `nxp` run, and today's
//! words in the `ours` runs before and after it. On the i.MX 8M Nano NXP's
//! words are the default, so there both runs write them and the case compares
//! nothing.
//!
//! The knob's modes are the case's own, read from its table `vfc_words`, and
//! the shaders are the case's `T` arm with no varyings, whose lines the test
//! looks for in the .inc file. A run of an arm is a warm-up draw and three
//! timed ones, each ended by glFinish, as in the case.
//!
//! The case's two arms of glmark2 terrain's shape (the STM32MP257F-DK image)
//! have a test of their own: their shader text, read from the .inc file,
//! compiles, links and draws, and with the DK's profile (`vivante-st`) the
//! programs are about as long as terrain's. `--nocapture` prints the sizes.
//! So does the third arm's vertex program, which reads two textures and is
//! drawn without indices, with the textured fragment shader.
//! With that profile the case itself also runs, its C file built with `cc` over
//! the real library: with CONFIG_GL_TEST_MP2_VSFS_RING every padding draw and
//! every large draw has the vertices and the `VS_OUTPUT_COUNT` the case says,
//! and each printed sum is that of the draws in the command stream; without the
//! option it draws and prints nothing of the sweeps.
//! That profile's row runs these tests alone: the knob of the other one is the
//! GC7000UL's, and the case stops the DK's build with `VSFSCOST_NXP_WINDOW`.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/vivante_loop_hang_knob.rs). What the words cost on the GPU is the
//! board's to say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-imx8mn,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online,test-knobs
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_vsfscost_window
//! cargo test --no-default-features --features host-test,vivante-imx8mn,shaderc-online,test-knobs --test gc_vsfscost_window
//! cargo test --no-default-features --features host-test,vivante-st,shaderc-online,test-knobs --test gc_vsfscost_window
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::{glDrawArrays, glDrawElements};
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glGetError, glViewport};
use yakogl::gl::texture::{glActiveTexture, glBindTexture, glGenTextures, glTexImage2D, glTexParameteri};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribIPointer, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
#[cfg(not(feature = "vivante-st"))]
use yakogl::vivante::knob_loop_hang::{gc_debug_set_loop_hang, mode, STREAM};
#[cfg(not(feature = "vivante-st"))]
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// One test at a time: the back end and the OSAL pointer are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        /* leaked, not freed: a static of the library that still names the
         * block must find memory (tests/gc_npot_repeat.rs) */
        match p.allocs.remove(&m.gpu) {
            Some(a) => core::mem::forget(a),
            None if !m.impl_.is_null() => {
                p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu))
            }
            None => {}
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The stream is kept and its fence raised; every kick completes at once.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        let words = words.to_vec();
        p.kicks.push(words);
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/* ---- the case ---------------------------------------------------------------------- */

const CASE: &str = include_str!("../driver/tools/pvrlab/gl_test_vsfscost.inc");

#[cfg(not(feature = "vivante-st"))]
/// The case's table `vfc_words`, one `{ mode, "name" },` a line.
fn case_words() -> Vec<(i32, &'static str)> {
    let table = CASE.split("} vfc_words[] = {\n").nth(1).expect("the table vfc_words");
    table
        .lines()
        .map_while(|l| l.trim().strip_prefix("{ ")?.strip_suffix(" },"))
        .map(|l| {
            let (mode, name) = l.split_once(", ").expect("a mode and a name");
            (mode.parse().expect("a number"), name.trim_matches('"'))
        })
        .collect()
}

#[cfg(not(feature = "vivante-st"))]
/// The `T` vertex shader with no varyings, as `vfc_make_vs` puts it together.
const VS: &str = "#version 300 es\nprecision highp float;\nuniform mat4 u_m;\nuniform float u_z;\n\
                  uniform vec4 u_a;\nin vec2 a_xy;\nin ivec2 a_aux;\n\
                  void main() {\n    vec4 a = u_a + u_z * vec4(vec2(a_aux), a_xy);\n    \
                  gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * a;\n}\n";
#[cfg(not(feature = "vivante-st"))]
/// `vfc_make_fs` with no chain step and no varyings.
const FS: &str = "#version 300 es\nprecision highp float;\nuniform vec4 u_b;\n\
                  out vec4 o;\nvoid main() {\n    vec4 a = u_b;\n    o = a;\n}\n";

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

#[cfg(not(feature = "vivante-st"))]
/// The values a stream loads into `reg`, in its order.
fn loads(words: &[u32], reg: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                for k in 0..count {
                    if (w & 0xffff) * 4 + 4 * k as u32 == reg {
                        out.push(words[i + 1 + k]);
                    }
                }
                /* a header and its words, padded to an even number */
                i += (1 + count).next_multiple_of(2);
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            _ => i += 2, /* STALL and its token; a NOP and its pad */
        }
    }
    out
}

#[cfg(not(feature = "vivante-st"))]
/// `(0x870, 0x8A0)` of a one-output draw: the build's default, which on the
/// i.MX 8M Nano is NXP's, and NXP's.
const OURS: (u32, u32) = if cfg!(feature = "vivante-imx8mn") { NXP } else { (0x1001, 0x1101_000e) };
#[cfg(not(feature = "vivante-st"))]
const NXP: (u32, u32) = (0x0801, 0x0100_8005);

#[cfg(not(feature = "vivante-st"))]
#[test]
fn each_run_of_a_one_output_arm_writes_the_words_it_names() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let words = case_words();
    assert_eq!(words, [(0, "ours"), (4, "nxp")]);
    assert_eq!((GC_VS_HALTI5_OUTPUT_COUNT, GC_VS_HALTI5_UNK008A0), (0x870, 0x8a0));
    /* the shaders above are the case's */
    for line in [
        "uniform vec4 u_a;\\nin vec2 a_xy;\\nin ivec2 a_aux;\\n",
        "    vec4 a = u_a + u_z * vec4(vec2(a_aux), a_xy);\\n",
        "    gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * a;\\n}\\n",
    ] {
        assert!(CASE.contains(line), "the case's shader has no {line:?}");
    }
    assert_eq!(mode(), STREAM, "off by default");

    // SAFETY: the tables are statics; one test, one thread.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        yakogl::gl::context::gl_context_create(64, 64)
    };
    assert!(!ctx.is_null(), "context pool exhausted");

    let xy: [f32; 8] = [0.0, 0.0, 8.0, 0.0, 0.0, 2.0, 8.0, 2.0];
    let aux: [i16; 8] = [0, 0, 1, 0, 2, 0, 3, 0];
    let index: [u16; 6] = [0, 1, 2, 1, 3, 2];
    // SAFETY: plain GL calls in the context made above; glBufferData copies
    // the indices, the attribute arrays outlive the draws.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        let a_xy = glGetAttribLocation(p, c"a_xy".as_ptr()) as GLuint;
        let a_aux = glGetAttribLocation(p, c"a_aux".as_ptr()) as GLuint;
        glVertexAttribPointer(a_xy, 2, GL_FLOAT, 0, 0, xy.as_ptr() as *const c_void);
        glVertexAttribIPointer(a_aux, 2, GL_SHORT, 0, aux.as_ptr() as *const c_void);
        glEnableVertexAttribArray(a_xy);
        glEnableVertexAttribArray(a_aux);
        let mut ib = 0;
        glGenBuffers(1, &mut ib);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
        let bytes = core::mem::size_of_val(&index) as GLsizeiptr;
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, bytes, index.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glViewport(0, 0, 64, 64);
        glFinish();
    }

    let refused = yakogl::vivante::backend::gc_refused_draws();
    /* two arms in a row, each under every word set: `ours` is looked at
     * before and after an `nxp` run */
    for run in 0..2 * words.len() {
        let (knob, name) = words[run % words.len()];
        gc_debug_set_loop_hang(knob);
        with_platform(|p| p.kicks.clear());
        for _ in 0..4 {
            // SAFETY: as above.
            unsafe {
                glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
                glFinish();
            }
        }
        let kicks = with_platform(|p| core::mem::take(&mut p.kicks));
        assert_eq!(kicks.len(), 4, "run {run} {name}: one submit a draw");
        let want = if name == "nxp" { NXP } else { OURS };
        for (draw, kick) in kicks.iter().enumerate() {
            let got = (loads(kick, GC_VS_HALTI5_OUTPUT_COUNT), loads(kick, GC_VS_HALTI5_UNK008A0));
            assert_eq!(got, (vec![want.0], vec![want.1]), "run {run} {name}, draw {draw}");
        }
    }
    gc_debug_set_loop_hang(STREAM);
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR);
    assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "no draw refused");

    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- the arms of terrain's shape --------------------------------------------------- */

/// The string literals, one a line, that follow `start` in the case, joined.
fn case_text(start: &str) -> String {
    let body = CASE.split(start).nth(1).unwrap_or_else(|| panic!("the case has no {start:?}"));
    let text: String = body
        .lines()
        .skip_while(|l| !l.starts_with("\t\""))
        .map_while(|l| l.strip_prefix("\t\"")?.trim_end_matches([';', ',']).strip_suffix('"'))
        .collect();
    assert!(!text.is_empty(), "no text after {start:?}");
    text.replace("\\n", "\n")
}

/// The two fragment shaders, `terrain`'s and `terraintex`'s: a line of
/// `vfc_terrain_head` before `vfc_terrain_fs`.
fn terrain_fragment_shaders() -> [(&'static str, String); 2] {
    let (body, heads) = (case_text("vfc_terrain_fs[] ="), case_text("vfc_terrain_head[] = {"));
    let at = heads.rfind("#version").expect("a version line");
    assert!(at > 0 && heads[at..].contains("LAYER_TEXTURE"), "two heads, the textured one last: {heads:?}");
    [("terrain", format!("{}{body}", &heads[..at])), ("terraintex", format!("{}{body}", &heads[at..]))]
}

/// Instructions of one compile, 16 bytes each.
fn instructions(stage: u32, text: &str) -> u32 {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let src = CString::new(text).unwrap();
    let compile = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, a log of the size given.
    let rc = unsafe { compile(stage, src.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    sh.usc_dw / 4
}

#[test]
fn the_arms_of_terrains_shape_compile_and_draw() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let vs = case_text("vfc_terrain_vs[] =");
    let fragment = terrain_fragment_shaders();
    assert_eq!(vs.matches("\nout vec4 v").count(), 5, "five varyings");
    assert_eq!(fragment[0].1.matches("\nin vec4 v").count(), 5);
    /* the non-indexed arm's vertex program, with terraintex's fragment shader */
    let vtf = case_text("vfc_terrain_vtf_vs[] =");
    assert_eq!(vtf.matches("texture(").count(), 2, "two texture reads");
    assert_eq!(vtf.matches("\nout vec4 v").count(), 5);

    // SAFETY: the tables are statics; SERIAL keeps the other test out.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        yakogl::gl::context::gl_context_create(64, 64)
    };
    assert!(!ctx.is_null(), "context pool exhausted");

    /* glmark2 terrain's own programs on the DK's profile are 83 and 118
     * instructions (tests/gc_terrain_shader_count.rs prints them when it is
     * run with vivante-st); a tenth either way keeps the shape */
    let near = |n: u32, want: u32| n.abs_diff(want) * 10 <= want;
    let n_vs = instructions(SHC_STAGE_VERTEX, &vs);
    for (name, fs) in &fragment {
        let n_fs = instructions(SHC_STAGE_FRAGMENT, fs);
        println!("vsfscost {name} size: {n_vs} vertex, {n_fs} fragment instructions");
        if cfg!(feature = "vivante-st") {
            assert!(near(n_vs, 83) && near(n_fs, 118), "{name}: {n_vs} and {n_fs}: no longer terrain's shape");
        }
    }

    let n_vtf = instructions(SHC_STAGE_VERTEX, &vtf);
    println!("vsfscost terrainvtf size: {n_vtf} vertex instructions");
    if cfg!(feature = "vivante-st") {
        assert!(near(n_vtf, 83), "terrainvtf: {n_vtf}: no longer terrain's shape");
    }

    let refused = yakogl::vivante::backend::gc_refused_draws();
    let xy: [f32; 8] = [0.0, 0.0, 2.0, 0.0, 0.0, 1.0, 2.0, 1.0];
    let aux: [i16; 8] = [0, 0, 1, 0, 0, 1, 1, 1];
    let index: [u16; 6] = [0, 1, 2, 1, 3, 2];
    let texels = [0x5au8; 64 * 64 * 4];
    // SAFETY: plain GL calls in the context made above; the buffer and the
    // texture copy their data, the attribute arrays outlive the draws.
    unsafe {
        let mut tex = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        for level in 0..7 {
            let (side, data) = (64 >> level, texels.as_ptr() as *const c_void);
            glTexImage2D(GL_TEXTURE_2D, level, GL_RGBA as GLint, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, data);
        }
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        let mut ib = 0;
        glGenBuffers(1, &mut ib);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
        let bytes = core::mem::size_of_val(&index) as GLsizeiptr;
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, bytes, index.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glViewport(0, 0, 64, 64);
        for (name, fs) in &fragment {
            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, &vs));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "{name}: link failed");
            glUseProgram(p);
            let a_xy = glGetAttribLocation(p, c"a_xy".as_ptr()) as GLuint;
            let a_aux = glGetAttribLocation(p, c"a_aux".as_ptr()) as GLuint;
            glVertexAttribPointer(a_xy, 2, GL_FLOAT, 0, 0, xy.as_ptr() as *const c_void);
            glVertexAttribIPointer(a_aux, 2, GL_SHORT, 0, aux.as_ptr() as *const c_void);
            glEnableVertexAttribArray(a_xy);
            glEnableVertexAttribArray(a_aux);
            glFinish();
            with_platform(|p| p.kicks.clear());
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
            glFinish();
            assert_eq!(with_platform(|p| p.kicks.len()), 1, "{name}: the draw was submitted");
            assert_eq!(glGetError(), GL_NO_ERROR, "{name}");
        }
        /* one cell without indices, its two maps on units 1 and 2 */
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, &vtf));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fragment[1].1));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "terrainvtf: link failed");
        glUseProgram(p);
        for (unit, map) in [(1, c"u_height"), (2, c"u_bump")] {
            let mut t = 0;
            glGenTextures(1, &mut t);
            glActiveTexture(GL_TEXTURE0 + unit);
            glBindTexture(GL_TEXTURE_2D, t);
            let data = texels.as_ptr() as *const c_void;
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 64, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, data);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
            glUniform1i(glGetUniformLocation(p, map.as_ptr()), unit as GLint);
        }
        let list_xy: [f32; 12] = [0.0, 0.0, 3.0, 0.0, 0.0, 2.0, 3.0, 0.0, 3.0, 2.0, 0.0, 2.0];
        let list_aux: [i16; 12] = [0, 0, 1, 0, 0, 1, 1, 0, 1, 1, 0, 1];
        let a_xy = glGetAttribLocation(p, c"a_xy".as_ptr()) as GLuint;
        let a_aux = glGetAttribLocation(p, c"a_aux".as_ptr()) as GLuint;
        glVertexAttribPointer(a_xy, 2, GL_FLOAT, 0, 0, list_xy.as_ptr() as *const c_void);
        glVertexAttribIPointer(a_aux, 2, GL_SHORT, 0, list_aux.as_ptr() as *const c_void);
        glEnableVertexAttribArray(a_xy);
        glEnableVertexAttribArray(a_aux);
        glFinish();
        with_platform(|p| p.kicks.clear());
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        assert_eq!(with_platform(|p| p.kicks.len()), 1, "terrainvtf: the draw was submitted");
        assert_eq!(glGetError(), GL_NO_ERROR, "terrainvtf");
        assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "no draw refused");
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- the case itself, run on the host ---------------------------------------------- */

/// The case's C file built for the DK and run over the library: its own count
/// of vertices x vertex outputs against the command stream's.
#[cfg(feature = "vivante-st")]
mod ring {
    use super::*;
    use core::ffi::{c_int, CStr};
    use std::fmt::Write;
    use std::path::PathBuf;
    use std::process::Command;
    use yakogl::vivante::regs::*;

    extern "C" {
        fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }

    /// The GL calls of the case, by name and address. One missing here stops
    /// dlopen, which names it.
    macro_rules! gl_calls {
        ($($module:ident :: { $($name:ident),* $(,)? }),* $(,)?) => {
            [$($((stringify!($name), yakogl::gl::$module::$name as *const c_void)),*),*]
        };
    }

    fn calls() -> Vec<(&'static str, *const c_void)> {
        gl_calls! {
            buffer::{glBindBuffer, glBufferData, glBufferSubData, glDeleteBuffers, glGenBuffers},
            draw::{glDrawArrays, glDrawElements},
            framebuffer::{
                glBindFramebuffer, glBindRenderbuffer, glCheckFramebufferStatus, glDeleteFramebuffers,
                glDeleteRenderbuffers, glFramebufferRenderbuffer, glFramebufferTexture2D, glGenFramebuffers,
                glGenRenderbuffers, glRenderbufferStorage,
            },
            program::{
                glAttachShader, glCreateProgram, glDeleteProgram, glGetAttribLocation, glGetProgramiv,
                glGetUniformBlockIndex, glGetUniformLocation, glLinkProgram, glUniform1f, glUniform1i, glUniform4f,
                glUniformBlockBinding, glUniformMatrix4fv, glUseProgram,
            },
            shader::{glCompileShader, glCreateShader, glDeleteShader, glGetShaderiv, glShaderSource},
            es3::{glBindBufferBase},
            state::{glClear, glClearColor, glDisable, glEnable, glFinish, glGetError, glViewport},
            texture::{
                glActiveTexture, glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D, glTexParameteri,
            },
            vertex::{
                glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribIPointer, glVertexAttribPointer,
            },
        }
        .to_vec()
    }

    /// What gl_test.c and Zephyr give the case: its helpers, a clock that
    /// stands still at `h_now` and counters that step by one value a reading.
    const PRELUDE: &str = r#"
#define GL_TEST_VIVANTE 1
#define __ZEPHYR__ 1
#define CONFIG_YAKOGL_STM32MP2 1
#define CONFIG_YAKOGL_STM32MP2_LIFETIME_S 100
#define CONFIG_GL_TEST_MP2_VSFS_TERRAIN 1
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <gc_render.h>
#include <GLES3/gl3.h>
#include "gles_shaderc.h"
#undef BUILD_ASSERT
#define BUILD_ASSERT(c) _Static_assert(c, #c)
void (*h_log)(const char *);
uint32_t h_now;
const struct shc_backend **h_shaderc;
#define g_shaderc (*h_shaderc)
__attribute__((format(printf, 1, 2))) static void h_print(const char *f, ...)
{
	char line[512];
	va_list ap;

	va_start(ap, f);
	vsnprintf(line, sizeof(line), f, ap);
	va_end(ap);
	h_log(line);
}
#define pr_info h_print
#define pr_err h_print
static uint32_t now_ms(void) { return h_now; }
static void h_perf(struct gc_render_perf *p)
{
	static uint32_t n;

	memset(p, 0, sizeof(*p));
	n++;
	p->gpu_busy_ns = n * 1000000ull;
	p->hi_read_bytes8 = n;
}
#define gc_render_perf(p) h_perf(p)
#define gc_render_perf_select(a, b) ((void)(a), (void)(b))
"#;

    const HELPERS: &str = r#"
static void free_all_objects(void) {}
static bool check_gl_error(const char *where)
{
	const GLenum e = glGetError();

	if (e)
		pr_err("GL error 0x%x after %s\n", e, where);
	return !e;
}
static GLuint compile(GLenum type, const char *src)
{
	const GLuint s = glCreateShader(type);
	GLint ok = 0;

	glShaderSource(s, 1, &src, NULL);
	glCompileShader(s);
	glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
	if (!ok)
		pr_err("did not compile: %s\n", src);
	return ok ? s : 0;
}
static GLuint link_program(const char *vs, const char *fs)
{
	const GLuint p = glCreateProgram(), v = compile(GL_VERTEX_SHADER, vs), f = compile(GL_FRAGMENT_SHADER, fs);
	GLint ok = 0;

	glAttachShader(p, v);
	glAttachShader(p, f);
	glLinkProgram(p);
	glGetProgramiv(p, GL_LINK_STATUS, &ok);
	return v && f && ok ? p : 0;
}
#include "driver/tools/pvrlab/gl_test_vsfscost.inc"
int h_case(void) { return case_vsfscost(); }
"#;

    static LOG: Mutex<String> = Mutex::new(String::new());

    unsafe extern "C" fn log_line(s: *const c_char) {
        // SAFETY: the C side passes its own NUL-terminated buffer.
        let s = unsafe { CStr::from_ptr(s) };
        LOG.lock().unwrap().push_str(&s.to_string_lossy());
    }

    /// Build the case with or without the sweeps, run it at the uptime `now`
    /// (ms) and return its rc, its text and its submits.
    fn run_case(name: &str, sweeps: bool, now: u32) -> (i32, String, Vec<Vec<u32>>) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("gc_vsfscost_{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let (c, so) = (dir.join("case.c"), dir.join("case.so"));
        let calls = calls();
        let mut text = String::new();
        if sweeps {
            text.push_str("#define CONFIG_GL_TEST_MP2_VSFS_RING 1\n");
        }
        text.push_str(PRELUDE);
        for (f, _) in &calls {
            writeln!(text, "__typeof__({f}) *h_{f};\n#define {f} h_{f}").unwrap();
        }
        text.push_str(HELPERS);
        std::fs::write(&c, text).expect("the C file");
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=gnu11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror", "-Wl,-z,defs"])
            .args(["-I.", "-Iinclude", "-Idriver/src/vivante/host/shim", "-Idriver/src/vivante"])
            .arg(&c)
            .arg("-o")
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "the case builds");

        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a library this test just built, its pointers set before its
        // one entry point runs, with the types its text declares.
        let (rc, kicks) = unsafe {
            let h = dlopen(path.as_ptr(), 2);
            assert!(!h.is_null(), "{}", CStr::from_ptr(dlerror()).to_string_lossy());
            let sym = |n: &str| {
                let p = dlsym(h, CString::new(n).unwrap().as_ptr());
                assert!(!p.is_null(), "{n}");
                p
            };
            for (f, at) in &calls {
                *(sym(&format!("h_{f}")) as *mut *const c_void) = *at;
            }
            *(sym("h_log") as *mut *const c_void) = log_line as *const c_void;
            *(sym("h_now") as *mut u32) = now;
            *(sym("h_shaderc") as *mut *mut c_void) =
                core::ptr::addr_of_mut!(yakogl::shaderc::g_shaderc) as *mut c_void;
            let case: unsafe extern "C" fn() -> c_int = core::mem::transmute(sym("h_case"));

            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &yakogl_backend_vivante;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(gc_init(), 0, "gc_init");
            let ctx = yakogl::gl::context::gl_context_create(64, 64);
            assert!(!ctx.is_null(), "context pool exhausted");
            let refused = yakogl::vivante::backend::gc_refused_draws();
            glFinish();
            LOG.lock().unwrap().clear();
            with_platform(|p| p.kicks.clear());
            let rc = case();
            let kicks = with_platform(|p| core::mem::take(&mut p.kicks));
            assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "no draw refused");
            yakogl::gl::context::gl_context_destroy(ctx);
            gc_shutdown();
            (rc, kicks)
        };
        let _ = std::fs::remove_dir_all(&dir);
        let faults = with_platform(|p| core::mem::take(&mut p.faults));
        assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
        let text = core::mem::take(&mut *LOG.lock().unwrap());
        (rc, text, kicks)
    }

    /// A draw of a stream: its primitive, its vertices and VS_OUTPUT_COUNT.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Draw {
        prim: u32,
        vertices: u32,
        outputs: u32,
    }

    /// The draws of each submit. VS_OUTPUT_COUNT is written when it changes,
    /// so its value is carried along.
    fn draws(kicks: &[Vec<u32>]) -> Vec<Vec<Draw>> {
        let mut outputs = 0;
        kicks
            .iter()
            .map(|words| {
                let (mut out, mut i) = (Vec::new(), 0usize);
                while i < words.len() {
                    let w = words[i];
                    match w & 0xf800_0000 {
                        GC_OP_LOAD_STATE => {
                            let count = ((w >> 16) & 0x3ff) as usize;
                            for k in 0..count {
                                if (w & 0xffff) * 4 + 4 * k as u32 == GC_VS_OUTPUT_COUNT {
                                    outputs = words[i + 1 + k];
                                }
                            }
                            i += (1 + count).next_multiple_of(2);
                        }
                        GC_OP_DRAW_INSTANCED => {
                            let prim = (w >> 16) & 0xf;
                            out.push(Draw { prim, vertices: words[i + 1] & 0x00ff_ffff, outputs });
                            i += 4;
                        }
                        _ => i += 2,
                    }
                }
                out
            })
            .collect()
    }

    /// The number after `key` in a line.
    fn field(line: &str, key: &str) -> u32 {
        let rest = line.split(key).nth(1).unwrap_or_else(|| panic!("no {key:?} in {line:?}"));
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap_or_else(|_| panic!("no number after {key:?} in {line:?}"))
    }

    const LIST: u32 = 256 * 256 * 6;

    #[test]
    fn the_sweeps_print_the_sums_of_the_command_stream() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (rc, text, kicks) = run_case("ring", true, 0);
        assert_eq!(rc, 0, "{text}");
        for l in text.lines().filter(|l| l.contains("vsfscost ring") && l.contains("size")) {
            println!("{l}");
        }
        /* the sweeps end where the arms, indexed draws first, begin; no kick
         * holds two draws, and a kick without one (a clear) is left out */
        let drawn: Vec<Draw> = draws(&kicks)
            .into_iter()
            .filter(|k| !k.is_empty())
            .map(|k| {
                assert_eq!(k.len(), 1, "one draw a submit: {k:?}");
                k[0]
            })
            .collect();
        let lines: Vec<&str> = text.lines().filter(|l| l.contains("vsfscost ring") && l.contains(": sum ")).collect();
        let mut seen = drawn.iter();
        let mut sum = 0u32;
        let mut take = |want: Draw, what: &str| {
            let got = *seen.next().expect(what);
            assert_eq!(got, want, "{what}");
            let before = sum;
            sum += got.vertices * got.outputs;
            before
        };
        let sweeps = [("terrainvtf", 6, 1), ("terrainvtf", 6, 32), ("terrainvtf", 2, 1), ("terrainvtf", 4, 1)]
            .into_iter()
            .chain([("terrainvtf", 8, 1), ("T", 6, 1)]);
        let mut line = lines.iter();
        for (vs, outputs, pad) in sweeps {
            let large = Draw { prim: GC_PRIM_TRIANGLES, vertices: LIST, outputs };
            let points = Draw { prim: GC_PRIM_POINTS, vertices: pad, outputs: 1 };
            take(large, "the warm-up");
            for pass in 0..2 {
                let mut at = Vec::new();
                for n in 0..32 {
                    let l = line.next().expect("a line a draw");
                    let head = format!("gl_test: vsfscost ring {vs} o{outputs} pad{pad}: pass {pass} draw {n}: sum ");
                    assert!(l.starts_with(&head), "{l:?}, not {head:?}");
                    take(points, "the padding draw");
                    let before = take(large, "the large draw");
                    assert_eq!(field(l, ": sum "), before % 32, "{l:?}");
                    at.push(before % 32);
                }
                at.sort_unstable();
                at.dedup();
                assert_eq!(at.len(), if pad == 1 { 32 } else { 1 }, "{vs} o{outputs} pad{pad}: positions");
            }
        }
        assert!(line.next().is_none(), "no more lines");
        /* then the arms: a warm-up and 16 draws each */
        assert_eq!(seen.len(), 3 * 17, "the three arms follow");
    }

    #[test]
    fn a_pass_the_lifetime_may_cut_is_not_started() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (rc, text, _) = run_case("late", true, 76_000);
        assert_eq!(rc, -1, "an unfinished measurement fails");
        assert!(text.contains("pass 0 not started, the board's lifetime (100 s) is near"), "{text}");
        assert!(!text.contains(": sum "), "{text}");
    }

    #[test]
    fn without_the_option_there_is_no_sweep() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (rc, text, kicks) = run_case("plain", false, 0);
        assert_eq!(rc, 0, "{text}");
        assert!(!text.contains("vsfscost ring"), "{text}");
        let drawn: Vec<Draw> = draws(&kicks).concat();
        assert_eq!(drawn.len(), 3 * 17);
        assert!(drawn.iter().all(|d| d.prim == GC_PRIM_TRIANGLES && d.outputs == 6), "{drawn:?}");
    }
}
