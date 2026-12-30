// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online
//! The tier probe (`shaderc::precompiled::probe`, docs/notes/tier-probe.md):
//! with `YAKOGL_TIER_PROBE_DIR` set, a host-test process records what it
//! asks of the precompiled table, whether its build has one or not.
//!
//! Each case runs in a process of its own (this binary again, `child`), as
//! the variable is read once. The expected lines are the same in a build
//! with a table and in one without: that the two write the same questions is
//! what the record is for. In a build with a table every row it hands out
//! must also be among the lines.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test tier_probe
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test tier_probe
//! ```
//!
//! and, with `YAKOGL_PRECOMPILED_TABLE` naming the GPU's gl_test_es100 table,
//! with `precompiled-shaders` added to each.

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    any(feature = "gpu-powervr", feature = "gpu-vivante")
))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeSet;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::es3::{glGetProgramBinary, glProgramBinary};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::glGetError;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::precompiled;
use yakogl::shaderc::sha256::sha256;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const PROBE_DIR: &str = "YAKOGL_TIER_PROBE_DIR";
/// The case `child` runs, and the file it says what it saw in.
const CASE: &str = "TIER_PROBE_TEST_CASE";
const OUT: &str = "TIER_PROBE_TEST_OUT";

/// A program of the gl_test_es100 app, so of both GPUs' tables.
const VS: &str = include_str!("../tools/shaders/gl_test_es100/uv.vert");
const FS: &str = include_str!("../tools/shaders/gl_test_es100/texture.frag");

fn hex(key: &[u8; 32]) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

fn find_line(stage: u32, text: &str) -> String {
    format!("find {} {stage} 0", hex(&sha256(text.as_bytes())))
}

/* ---- a context on the host (the rig of es3_program_binary.rs) ------------- */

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
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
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
    name: c"tier-probe".as_ptr() as *const c_char,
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

/* ---- the child: one case in a process of its own --------------------------- */

/// `text` through the back end, and the table's row it is, if it is one, as
/// the probe would name the question.
fn compile(stage: u32, text: &str, rows: &mut Vec<String>) -> ShcShader {
    let src = CString::new(text).unwrap();
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 256];
    // SAFETY: a NUL-terminated source, a real output and the log's length.
    let rc = unsafe { (SHC_ONLINE.compile.unwrap())(stage, src.as_ptr(), &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the source compiles");
    row(&out, rows);
    out
}

fn row(sh: &ShcShader, rows: &mut Vec<String>) {
    if let Some(r) = precompiled::view(sh) {
        rows.push(format!("find {} {} {}", hex(&r.sha), r.stage, r.blend_key));
    }
}

/// Both sources compiled twice and linked, through the back end alone.
fn compile_and_link(rows: &mut Vec<String>) {
    for _ in 0..2 {
        let vs = compile(SHC_STAGE_VERTEX, VS, rows);
        let mut fs = compile(SHC_STAGE_FRAGMENT, FS, rows);
        let mut log = [0 as c_char; 256];
        // SAFETY: two shaders this back end made, and the log's length.
        let rc = unsafe { (SHC_ONLINE.link.unwrap())(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
        assert_eq!(rc, 0, "the pair links");
        row(&fs, rows);
    }
}

/// A linked program of the two sources, through the GL entry points.
unsafe fn gl_program() -> GLuint {
    osal_set_ops(&OSAL);
    backend::g_backend = &BACKEND;
    yakogl::shaderc::g_shaderc = &SHC_ONLINE;
    assert!(!context::gl_context_create(16, 16).is_null());
    let p = glCreateProgram();
    for (kind, text) in [(GL_VERTEX_SHADER, VS), (GL_FRAGMENT_SHADER, FS)] {
        let src = CString::new(text).unwrap();
        let s = glCreateShader(kind);
        glShaderSource(s, 1, [src.as_ptr()].as_ptr(), core::ptr::null());
        glCompileShader(s);
        glAttachShader(p, s);
    }
    glLinkProgram(p);
    assert_eq!(program_int(p, GL_LINK_STATUS), GL_TRUE as GLint, "the program links");
    p
}

unsafe fn program_int(p: GLuint, name: GLenum) -> GLint {
    let mut v = -1;
    glGetProgramiv(p, name, &mut v);
    v
}

/// Not a check of its own: the parent tests below run it with a case. It
/// writes the probe's path (or `off`) and the rows the table handed out.
#[test]
fn child() {
    let Some(case) = std::env::var_os(CASE) else { return };
    let mut rows = Vec::new();
    match case.to_str().unwrap() {
        "compile" => compile_and_link(&mut rows),
        "table off" => {
            precompiled::shc_precompiled_set_enabled(0);
            compile_and_link(&mut rows);
        }
        "switch moved" => {
            yakogl::shaderc::shc_set_lod_variants(0, 0);
            compile_and_link(&mut rows);
        }
        // SAFETY: GL calls on this process's one context, from this thread.
        "gl link" => unsafe {
            let p = gl_program();
            assert!(program_int(p, GL_PROGRAM_BINARY_LENGTH) > 0, "the link kept a binary");
        },
        // SAFETY: as above; the buffer is as long as it is said to be.
        "gl get" => unsafe {
            let p = gl_program();
            let mut buf = vec![0u8; program_int(p, GL_PROGRAM_BINARY_LENGTH) as usize];
            let (mut n, mut format) = (0, 0);
            glGetProgramBinary(p, buf.len() as GLsizei, &mut n, &mut format, buf.as_mut_ptr().cast());
            assert_eq!((glGetError(), n as usize), (GL_NO_ERROR, buf.len()));
        },
        // SAFETY: as above.
        "gl load" => unsafe {
            let p = gl_program();
            /* any bytes in the one format: whether they load is the identity's to say */
            glProgramBinary(p, 0x6B47, [0u8; 128].as_ptr().cast(), 128);
            assert_eq!(program_int(p, GL_LINK_STATUS), GL_FALSE as GLint, "128 zeros are no binary");
        },
        other => panic!("no case {other}"),
    }
    let mut said = precompiled::probe::path().map_or(String::from("off"), |p| p.display().to_string());
    for r in rows {
        said += &format!("\n{r}");
    }
    std::fs::write(std::env::var_os(OUT).unwrap(), said).unwrap();
}

/* ---- the parent ------------------------------------------------------------ */

struct Ran {
    /// The probe's file as the child named it, or `off`.
    path: String,
    /// The rows the table handed out, as `find` lines.
    rows: BTreeSet<String>,
    /// The record, line by line (none when there is no file).
    lines: Vec<String>,
}

/// `case` in a fresh process, with the variable set to a directory that
/// does not exist yet (`Some(true)`), set to nothing (`Some(false)`) or unset.
fn run(case: &str, set: Option<bool>) -> Ran {
    let top = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "tier_probe-{}-{}-{set:?}",
        std::process::id(),
        case.replace(' ', "-")
    ));
    std::fs::create_dir_all(&top).unwrap();
    let (probe, out) = (top.join("probe"), top.join("out"));
    let exe = std::env::current_exe().unwrap();
    let mut cmd = Command::new(&exe);
    cmd.args(["--exact", "child", "--test-threads", "1"]).env(CASE, case).env(OUT, &out).env_remove(PROBE_DIR);
    if let Some(on) = set {
        cmd.env(PROBE_DIR, if on { probe.as_os_str() } else { "".as_ref() });
    }
    let done = cmd.output().unwrap();
    assert!(
        done.status.success(),
        "{case}: {}{}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );
    let said = std::fs::read_to_string(&out).unwrap();
    let mut said = said.lines().map(String::from);
    let path = said.next().unwrap();
    let mut lines = Vec::new();
    if probe.exists() {
        /* one directory, this executable's, with one file, the child's */
        let of_exe = probe.join(exe.file_name().unwrap());
        let files: Vec<PathBuf> = std::fs::read_dir(&of_exe).unwrap().map(|f| f.unwrap().path()).collect();
        assert_eq!(files, [PathBuf::from(&path)], "{case}: the record's place");
        assert_eq!(std::fs::read_dir(&probe).unwrap().count(), 1, "{case}: only this executable's directory");
        let text = std::fs::read_to_string(&files[0]).unwrap();
        assert!(text.ends_with('\n'), "{case}: whole lines");
        lines = text.lines().map(String::from).collect();
    }
    std::fs::remove_dir_all(&top).unwrap();
    Ran { path, rows: said.collect(), lines }
}

/// Unset, or set to nothing, the probe is off.
#[test]
fn without_the_variable_nothing_is_recorded() {
    for set in [None, Some(false)] {
        let ran = run("compile", set);
        assert_eq!(ran.path, "off", "{set:?}");
        assert!(ran.lines.is_empty(), "{set:?}");
    }
}

/// A compile records its key and a link its pair, each once however often
/// it is asked, and the same in a build with a table and in one without; and
/// every row a table hands out was asked for by a recorded line.
#[test]
fn a_compile_and_a_link_are_recorded_once_each() {
    let ran = run("compile", Some(true));
    let link = format!("link {} {} 0", hex(&sha256(VS.as_bytes())), hex(&sha256(FS.as_bytes())));
    for want in [find_line(SHC_STAGE_VERTEX, VS), find_line(SHC_STAGE_FRAGMENT, FS), link] {
        assert!(ran.lines.contains(&want), "no line '{want}' in {:#?}", ran.lines);
    }
    let distinct: BTreeSet<String> = ran.lines.iter().cloned().collect();
    assert_eq!(distinct.len(), ran.lines.len(), "a line twice: {:#?}", ran.lines);
    assert!(!distinct.contains("identity"), "no program binary was asked for");
    assert_eq!(ran.rows.is_empty(), precompiled::rows() == 0, "a table answers its own app's program");
    let unasked: Vec<&String> = ran.rows.difference(&distinct).collect();
    assert!(unasked.is_empty(), "rows the table handed out with no line: {unasked:#?}");
}

/// Where a table would not be consulted there is no question to record.
#[test]
fn a_table_that_would_not_be_consulted_is_not_asked() {
    for case in ["table off", "switch moved"] {
        let ran = run(case, Some(true));
        assert_ne!(ran.path, "off", "{case}: the probe is on");
        assert_eq!(ran.lines, [""; 0], "{case}");
    }
}

/// The build identity is recorded when a program binary leaves the library
/// or comes back, and not at a link, which every GL program goes through.
#[test]
fn the_build_identity_is_recorded_where_a_binary_shows_it() {
    for (case, want) in [("gl link", false), ("gl get", true), ("gl load", true)] {
        let ran = run(case, Some(true));
        assert!(ran.lines.contains(&find_line(SHC_STAGE_VERTEX, VS)), "{case}: the compiles are recorded");
        assert_eq!(ran.lines.iter().any(|l| l == "identity"), want, "{case}: {:#?}", ran.lines);
    }
}
