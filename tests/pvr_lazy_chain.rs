// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A glGenerateMipmap chain that no draw can sample is not built:
//! `CONFIG_YAKOGL_DRV_GPU_PVR_LAZY_CHAIN` (the crate feature
//! `pvr-lazy-chain`; issue #1199, docs/notes/lazy-mip-chain.md), off by
//! default, beside the transfer-queue chain's own option (`pvr-tq-mipmap`,
//! tests/pvr_tq_mipmap.rs) and with or without the GPU fence
//! (`pvr-tq-fence`, tests/pvr_tq_fence.rs).
//!
//! With it the PowerVR back end leaves a chain the transfer queue would take
//! pending at its glGenerateMipmap (src/pvr/lazy_chain.rs) and queues it
//! before the first use that can see a level above 0.
//!
//! Two contracts:
//!
//! - the build: the Kconfig entry is a bool inside `if YAKOGL_DRV_GPU_PVR`
//!   with no default (so n) that depends on the chain's option; the
//!   library's CMake list and the C archive's turn that one symbol into the
//!   crate feature, the driver's list does not name it (the driver is the
//!   same), and no manifest names the feature among its defaults or has
//!   another feature turn it on.
//! - the behaviour, on the real EGL, GL core, online compiler and PowerVR
//!   back end over the recording platform of tests/common/pvr_egl_rig.rs,
//!   with the two transfer queries answered here (each chain asked is kept
//!   with the render kicks submitted by then):
//!   * with the option (the first two rows): glmark2 terrain's frame, in
//!     its pass order and at its sizes, queues four chains and 35 blits a
//!     frame, not five and 43: the second bloom target's chain, which the
//!     overlay samples magnified, is never queued and is dropped by the
//!     target's next glGenerateMipmap. A later minified draw of such a
//!     texture queues its chain first, and before the kick of a render
//!     into level 0 recorded meanwhile. Each other use queues it first: a
//!     look-up with a bias, in the vertex stage, in a program the converter
//!     cannot express, under a perspective position; a changed filter; a
//!     draw of another context; glTexSubImage2D, glCopyTexSubImage2D and
//!     glCopyTexImage2D into the texture; a render into an attached level
//!     and glReadPixels of it; the submit of a render into level 0;
//!     glCompressedTexImage2D over the texture in the storage it has (in
//!     new storage it drops the chain). glDeleteTextures drops the chain.
//!     A proven draw that repeats runs the proof once. A chain the queue
//!     refuses when it is built is drawn with render kicks, or filtered on
//!     the CPU when a frame that renders its level 0 again is open.
//!   * the converter's limits (src/pvr/lazy_chain.rs, `MAX_DEPTH`,
//!     `STAGE_NODES` and `MAX_NAME`), on a thread with the smallest stack a
//!     product gives the thread that draws: a sum or a run of statements of
//!     several thousand terms, a text nested deeper than a value may be, a
//!     doubled value read many times, and a stage with an identifier longer
//!     than `MAX_NAME` (a uniform of 100 KB read through a short variable
//!     many times, whose copies would be tens of megabytes) are programs
//!     the converter does not express (their chains are built), and cost
//!     neither the stack nor the heap; a nine-tap blur is expressed.
//!   * without it (the third row): every chain is queued at its call, as
//!     tests/pvr_tq_mipmap.rs has it; terrain's frame is five chains and 43
//!     blits.
//!
//! HOST-ONLY: what the GPU writes into the levels is not seen here; "the
//! right level 0" is shown by the order of the chain and the kicks.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain --test pvr_lazy_chain
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain,pvr-tq-fence --test pvr_lazy_chain
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap --test pvr_lazy_chain
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain,pvr-tq-fence
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", feature = "pvr-tq-mipmap"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;

use yakogl::gl::consts::*;
#[cfg(feature = "pvr-lazy-chain")]
use yakogl::gl::egl::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{
    ops, osal_set_ops, OsalOps, OsalPvrTqChain, OsalPvrTqWait, OSAL_QUERY_PVR_TQ_CHAIN, OSAL_QUERY_PVR_TQ_WAIT,
};
#[cfg(feature = "pvr-lazy-chain")]
use yakogl::pvr::lazy_chain::{self, Counters};

/* ---- the build ---------------------------------------------------------------- */

const KCONFIG: &str = include_str!("../driver/zephyr/Kconfig");
const DRIVER_CMAKE: &str = include_str!("../driver/zephyr/CMakeLists.txt");
const LIB_CMAKE: &str = include_str!("../zephyr/CMakeLists.txt");
const CAPI_CMAKE: &str = include_str!("../capi/yakogl_capi.cmake");
const DRIVER_CARGO: &str = include_str!("../driver/rust/Cargo.toml");
const ROOT_CARGO: &str = include_str!("../Cargo.toml");
const CAPI_CARGO: &str = include_str!("../capi/Cargo.toml");
const PVR_CARGO: &str = include_str!("../src/pvr/Cargo.toml");
const CAPI_LIB: &str = include_str!("../capi/src/lib.rs");

const SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_LAZY_CHAIN";
const CHAIN_SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_TQ_MIPMAP";
const FEATURE: &str = "pvr-lazy-chain";
const CMAKE_VAR: &str = "YAKOGL_PVR_LAZY_CHAIN";

/// The lines of the `config <name>` entry: from its header to the next
/// top-level line that is not part of it.
fn entry<'a>(name: &str) -> Vec<&'a str> {
    let header = format!("config {name}");
    let mut lines = KCONFIG.lines().skip_while(|l| l.trim_end() != header);
    let first = lines.next().unwrap_or_else(|| panic!("no `{header}` in driver/zephyr/Kconfig"));
    let mut out = vec![first];
    out.extend(lines.take_while(|l| l.is_empty() || l.starts_with('\t') || l.starts_with(' ')));
    out
}

/// The attribute lines of an entry that start with `word`, trimmed, without
/// the word.
fn attrs<'a>(lines: &[&'a str], word: &str) -> Vec<&'a str> {
    lines.iter().filter_map(|l| l.trim().strip_prefix(word)).map(str::trim).collect()
}

/// The `if` blocks open at the entry of `name` (top-level `if` and `endif`).
fn open_ifs(name: &str) -> Vec<String> {
    let at = format!("config {name}");
    let mut stack = Vec::new();
    for l in KCONFIG.lines() {
        if l.trim_end() == at {
            return stack;
        }
        if let Some(cond) = l.strip_prefix("if ") {
            stack.push(cond.trim().to_string());
        } else if l.starts_with("endif") {
            stack.pop().expect("an endif without an if in driver/zephyr/Kconfig");
        }
    }
    panic!("no `{at}` in driver/zephyr/Kconfig");
}

/// The trimmed lines of the CMake `if(<cond>)` block of `text`, `else()`
/// included, up to its `endif()`.
fn cmake_if<'a>(text: &'a str, file: &str, cond: &str) -> Vec<&'a str> {
    let head = format!("if({cond})");
    let at = text.find(&head).unwrap_or_else(|| panic!("{file} has no `{head}`"));
    assert_eq!(text.matches(&head).count(), 1, "{file} has one `{head}`");
    text[at..].lines().skip(1).take_while(|l| l.trim() != "endif()").map(str::trim).collect()
}

/// The `default = [...]` list of a manifest's `[features]`, as text.
fn default_features(manifest: &str) -> String {
    let at = manifest.find("\ndefault = [").map_or(manifest.len(), |a| a + 1);
    manifest[at..].split_inclusive(']').next().unwrap_or("").to_string()
}

#[test]
fn the_knob_is_a_bool_that_is_off_by_default_and_needs_the_chains_option() {
    let e = entry(SYMBOL);
    assert!(e.iter().any(|l| l.trim().starts_with("bool ")), "{SYMBOL} is a bool: {e:?}");
    assert!(attrs(&e, "default ").is_empty(), "{SYMBOL} has no default, so it is n: {e:?}");
    assert_eq!(attrs(&e, "depends on "), [CHAIN_SYMBOL], "{SYMBOL} needs the transfer-queue chain");
    assert!(attrs(&e, "select ").is_empty() && attrs(&e, "imply ").is_empty(), "{e:?}");
    assert_eq!(open_ifs(SYMBOL), ["YAKOGL_DRV_GPU_PVR"], "{SYMBOL} is visible only with the PowerVR driver");
    // Nothing else in the Kconfig turns it on.
    for l in KCONFIG.lines().map(str::trim) {
        let sets = l.starts_with("select ") || l.starts_with("imply ") || l.starts_with("default ");
        assert!(!(sets && l.contains(SYMBOL)), "`{l}` sets {SYMBOL}");
    }
}

#[test]
fn one_symbol_becomes_the_librarys_feature_and_no_manifest_has_it_on() {
    assert_eq!(
        cmake_if(LIB_CMAKE, "zephyr/CMakeLists.txt", &format!("CONFIG_{SYMBOL}")),
        [format!("set({CMAKE_VAR} ON)"), "else()".to_string(), format!("set({CMAKE_VAR} OFF)")]
    );
    assert_eq!(
        cmake_if(CAPI_CMAKE, "capi/yakogl_capi.cmake", CMAKE_VAR),
        [format!("list(APPEND _features \"{FEATURE}\")")]
    );
    for (file, text) in [("zephyr/CMakeLists.txt", LIB_CMAKE), ("capi/yakogl_capi.cmake", CAPI_CMAKE)] {
        let named = text.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains(FEATURE)).count();
        assert!(named <= 1, "{file} names {FEATURE} in one place");
        assert!(!text.contains(&format!("set({CMAKE_VAR} ON)")) || file == "zephyr/CMakeLists.txt", "{file}");
    }
    // the driver is the same with and without it
    assert!(!DRIVER_CMAKE.contains(SYMBOL) && !DRIVER_CMAKE.contains(FEATURE), "driver/zephyr/CMakeLists.txt");
    assert!(!DRIVER_CARGO.contains(FEATURE), "driver/rust/Cargo.toml");
    // the manifests: the feature exists down the chain, is no default, and
    // no other feature turns it on
    for (file, manifest, line) in [
        ("Cargo.toml", ROOT_CARGO, format!("{FEATURE} = [\"yakogl-pvr?/{FEATURE}\"]")),
        ("capi/Cargo.toml", CAPI_CARGO, format!("{FEATURE} = [\"yakogl/{FEATURE}\"]")),
        ("src/pvr/Cargo.toml", PVR_CARGO, format!("{FEATURE} = []")),
    ] {
        assert!(manifest.lines().any(|l| l.trim() == line), "{file} has no `{line}`");
        assert!(!default_features(manifest).contains(FEATURE), "{file}'s default features name {FEATURE}");
        let users = manifest.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains(FEATURE)).count();
        assert_eq!(users, 1, "{file}: only its own line names {FEATURE}");
    }
    // the feature allocates: the C archive has its allocator with it
    assert!(
        CAPI_LIB.contains(&format!("#[cfg(any(feature = \"mali-bifrost\", feature = \"{FEATURE}\"))]\nmod heap {{")),
        "capi/src/lib.rs: the global allocator comes with {FEATURE}"
    );
}

/* ---- the transfer queue, in front of the rig's platform -------------------------- */

/// Linux's number, the host build's (src/core/util.rs).
const EAGAIN: i32 = 11;
const EIO: i32 = 5;

/// One chain the transfer queue was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Chain {
    base_gpu: u64,
    /// Level 0's size.
    size: (u32, u32),
    /// The blits: the levels above 0.
    blits: u32,
    /// The render kick it runs after.
    after: i64,
    /// The last render kick submitted when it was asked.
    submitted: i64,
    /// Where level 1 starts in the storage.
    level1_off: u32,
}

#[derive(Default)]
struct Queue {
    /// The transfer fence handed out last, and reached.
    seq: u32,
    done: u32,
    asked: Vec<Chain>,
    /// The queue takes no chain (the driver's answer is an error).
    refuses: bool,
}

static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);
static RIG_OPS: AtomicPtr<OsalOps> = AtomicPtr::new(core::ptr::null_mut());

fn with_queue<R>(f: impl FnOnce(&mut Queue) -> R) -> R {
    let mut g = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Queue::default))
}

unsafe extern "C" fn query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    match what {
        OSAL_QUERY_PVR_TQ_CHAIN if out_sz == size_of::<OsalPvrTqChain>() => {
            // SAFETY: the caller's buffer is an OsalPvrTqChain (the size says so).
            let c = unsafe { &mut *(out as *mut OsalPvrTqChain) };
            let submitted = fences().0;
            with_queue(|q| {
                if q.refuses {
                    return -EIO;
                }
                q.seq += c.levels - 1;
                c.fence = q.seq;
                q.asked.push(Chain {
                    base_gpu: c.base_gpu,
                    size: (c.lv[0].w, c.lv[0].h),
                    blits: c.levels - 1,
                    after: i64::from(c.after),
                    submitted,
                    level1_off: c.lv[1].off,
                });
                0
            })
        }
        OSAL_QUERY_PVR_TQ_WAIT if out_sz == size_of::<OsalPvrTqWait>() => {
            // SAFETY: the caller's buffer is an OsalPvrTqWait (the size says so).
            let w = unsafe { &mut *(out as *mut OsalPvrTqWait) };
            with_queue(|q| {
                if q.done >= w.fence {
                    return 0;
                }
                if w.timeout_us == 0 {
                    return -EAGAIN;
                }
                q.done = w.fence;
                0
            })
        }
        _ => {
            // SAFETY: the rig's table, alive for the process.
            let rig_ops = unsafe { &*RIG_OPS.load(Ordering::Relaxed) };
            // SAFETY: the rig's own query, with the caller's arguments.
            unsafe { rig_ops.query.expect("the rig answers queries")(what, out, out_sz) }
        }
    }
}

/// Put the answers in front of the rig's platform (the rig holds the tests'
/// lock; the next rig installs its own table again).
fn with_transfer_queue() {
    let rig_ops = ops().expect("the rig set its table");
    RIG_OPS.store(rig_ops as *const OsalOps as *mut OsalOps, Ordering::Relaxed);
    *QUEUE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Queue::default());
    let table = Box::leak(Box::new(OsalOps { query: Some(query), ..*rig_ops }));
    // SAFETY: a leaked table; the tests are serialised by the rig's lock.
    unsafe { osal_set_ops(table) };
}

/// The chains asked for since the last [`settle`].
fn chains() -> Vec<Chain> {
    with_queue(|q| q.asked.clone())
}

/* ---- programs and targets ------------------------------------------------------ */

/// The sizes of the test's square targets: a kick's size says which it
/// renders. `T` has the chain; `OUT` is where the readers draw, at a
/// viewport of `OUT` (0.2 texel of `T` a pixel: magnified) or of `SMALL`
/// (2 texels a pixel: minified).
const T: u32 = 16;
const OUT: u32 = 80;
const SMALL: u32 = 8;

/// The quad's vertex shader, as glmark2's terrain-texture.vert is built: an
/// affine coordinate and a position with a constant w.
const VS_QUAD: &str = "attribute vec4 p;\nvarying vec2 uv;\n\
    void main() { uv = p.xy * 0.5 + 0.5; gl_Position = vec4(p.xy, 0.0, 1.0); }\n";
/// The same with the attribute's own w, which the proof cannot call constant.
const VS_W: &str = "attribute vec4 p;\nvarying vec2 uv;\nvoid main() { uv = p.xy * 0.5 + 0.5; gl_Position = p; }\n";
/// A vertex shader that samples unit 0, as terrain's reads its height map.
const VS_SAMPLES: &str = "attribute vec4 p;\nuniform sampler2D t;\nvarying vec2 uv;\n\
    void main() { uv = p.xy; gl_Position = vec4(p.xy, 0.0, 1.0) + texture2DLod(t, p.xy, 0.0) * 0.0; }\n";
const FS_FLAT: &str = "precision mediump float;\nvarying vec2 uv;\n\
    void main() { gl_FragColor = vec4(uv, 0.5, 1.0); }\n";
/// As glmark2's terrain-overlay.frag is built: one plain look-up, scaled.
const FS_TEX: &str = "precision mediump float;\nuniform sampler2D t;\nuniform float opacity;\nvarying vec2 uv;\n\
    void main() { vec4 texel = texture2D(t, uv); gl_FragColor = opacity * texel; }\n";
const FS_BIAS: &str = "precision mediump float;\nuniform sampler2D t;\nvarying vec2 uv;\n\
    void main() { gl_FragColor = texture2D(t, uv, 1.0); }\n";
/// A look-up under a branch: a program the converter cannot express.
const FS_BRANCH: &str = "precision mediump float;\nuniform sampler2D t;\nvarying vec2 uv;\n\
    void main() { if (uv.x > 0.5) gl_FragColor = texture2D(t, uv); else gl_FragColor = vec4(0.0); }\n";

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = std::ffi::CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile: {:?}", logs());
        s
    }
}

/// A program of the two sources whose sampler, if it has one, reads unit 0.
fn program(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links: {:?}", logs());
        glUseProgram(p);
        let t = glGetUniformLocation(p, c"t".as_ptr());
        if t >= 0 {
            glUniform1i(t, 0);
        }
        let o = glGetUniformLocation(p, c"opacity".as_ptr());
        if o >= 0 {
            glUniform1f(o, 0.6);
        }
        p
    }
}

/// A render target as glmark2's terrain makes them: an RGBA8 texture of
/// `size` with LINEAR_MIPMAP_LINEAR / LINEAR and CLAMP_TO_EDGE, in a
/// framebuffer object of the current context.
#[derive(Clone, Copy)]
struct Target {
    tex: GLuint,
    fbo: GLuint,
    size: (u32, u32),
}

fn target(size: (u32, u32)) -> Target {
    let (mut tex, mut fbo) = (0, 0);
    // SAFETY: room for one name each; a null image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            size.0 as GLsizei,
            size.1 as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        glBindTexture(GL_TEXTURE_2D, 0);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    Target { tex, fbo, size }
}

/// What every case starts from: the rig (context A current) with the
/// transfer queue in front, the programs, a target to draw into and a
/// target `t` with a chain. The transfer queue has taken a chain (so the
/// platform is known to have one), `t`'s levels are allocated, nothing is
/// pending and everything submitted is complete and forgotten.
/* the option's cases read every field; the rows without it, three */
#[cfg_attr(not(feature = "pvr-lazy-chain"), allow(dead_code))]
struct Scene {
    r: Rig,
    out: Target,
    t: Target,
    flat: GLuint,
    /// The quad with one plain look-up.
    tex: GLuint,
    bias: GLuint,
    branch: GLuint,
    w: GLuint,
    vs_samples: GLuint,
}

fn scene() -> Scene {
    let r = rig(Setup::TODAY);
    with_transfer_queue();
    vertices();
    let s = Scene {
        out: target((OUT, OUT)),
        t: target((T, T)),
        flat: program(VS_QUAD, FS_FLAT),
        tex: program(VS_QUAD, FS_TEX),
        bias: program(VS_QUAD, FS_BIAS),
        branch: program(VS_QUAD, FS_BRANCH),
        w: program(VS_W, FS_TEX),
        vs_samples: program(VS_SAMPLES, FS_FLAT),
        r,
    };
    /* the first chain of a target allocates its levels; the first chain
     * behind a render kick goes to the transfer queue at its call, option
     * or not; a minified draw makes sure none is left pending */
    for _ in 0..2 {
        render(&s, s.t);
        generate_mipmap(s.t.tex);
        sample(&s, s.tex, s.t.tex, SMALL);
    }
    settle();
    #[cfg(feature = "pvr-lazy-chain")]
    assert_eq!(lazy_chain::pending(), 0, "the scene leaves no chain pending: {:?}", logs());
    s
}

/// Everything recorded is submitted, completes, and is forgotten.
fn settle() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    complete_all();
    with_queue(|q| {
        q.done = q.seq;
        q.asked.clear();
    });
    forget();
}

/// Submit what is recorded; nothing completes.
fn flush() {
    // SAFETY: a plain GL call.
    unsafe { glFlush() };
}

/// Render 3 vertices with the flat program into `t` after a clear: one
/// frame, left open.
fn render(s: &Scene, t: Target) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, t.fbo);
        glUseProgram(s.flat);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, 0);
        glViewport(0, 0, t.size.0 as GLsizei, t.size.1 as GLsizei);
    }
    clear();
    draw_3();
}

fn draw_3() {
    // SAFETY: a plain GL call; the rig's vertices are bound.
    unsafe { yakogl::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
}

/// Draw with `prog` sampling `tex` into the out target at a viewport of
/// `viewport`, after a clear.
fn sample(s: &Scene, prog: GLuint, tex: GLuint, viewport: u32) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, s.out.fbo);
        glUseProgram(prog);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
        glViewport(0, 0, viewport as GLsizei, viewport as GLsizei);
    }
    clear();
    draw_3();
    // SAFETY: a plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, 0) };
}

fn generate_mipmap(tex: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, tex);
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
}

/// The last kick that rendered a target of `size`.
fn last_kick_of(size: u32) -> i64 {
    kicks_of(size).last().map(|k| k.fence).unwrap_or_else(|| panic!("no kick of {size}: {:?}", kicks()))
}

/* ---- glmark2 terrain's frame ---------------------------------------------------- */

const CANVAS: (u32, u32) = (800, 600);
const BLOOM: (u32, u32) = (256, 256);

struct Terrain {
    height: Target,
    normal: Target,
    terrain: Target,
    bloom_h: Target,
    bloom_v: Target,
    tilt: Target,
    /// In the window's place: the rig's surface is not the canvas's size.
    window: Target,
}

/// One pass as glmark2's renderers run it: bind the target, viewport, clear
/// (`clear`: the overlay loads its target instead), draw the quad sampling
/// `src` when given, then glGenerateMipmap on the target when `mip`.
fn pass(s: &Scene, dst: Target, src: Option<Target>, clear_it: bool, mip: bool) {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, dst.fbo);
        glViewport(0, 0, dst.size.0 as GLsizei, dst.size.1 as GLsizei);
        glUseProgram(if src.is_some() { s.tex } else { s.flat });
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, src.map_or(0, |t| t.tex));
    }
    if clear_it {
        clear();
    }
    draw_3();
    // SAFETY: a plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, 0) };
    if mip {
        generate_mipmap(dst.tex);
    }
}

/// Terrain's frame (glmark2 scene-terrain.cpp:332-339 and its renderers, as
/// tests/pvr_terrain_kicks.rs has it): height map and normal map, terrain
/// and its chain, bloom h and v and their chains, the overlay into the
/// terrain texture and its chain again, tilt-shift h and its chain, then
/// tilt-shift v into the window and the swap's submit. Each reader draws
/// the quad with one plain look-up of the pass before it; the overlay is
/// the one that magnifies (256x256 over 800x600), as in glmark2.
fn terrain_frame(s: &Scene, t: &Terrain) {
    pass(s, t.height, None, true, false);
    pass(s, t.normal, None, true, false);
    pass(s, t.terrain, Some(t.height), true, true);
    pass(s, t.bloom_h, Some(t.terrain), true, true);
    pass(s, t.bloom_v, Some(t.bloom_h), true, true);
    pass(s, t.terrain, Some(t.bloom_v), false, true);
    pass(s, t.tilt, Some(t.terrain), true, true);
    pass(s, t.window, Some(t.tilt), true, false);
    flush();
}

/// Terrain's targets, after the frames that allocate their levels.
fn terrain(s: &Scene) -> Terrain {
    let t = Terrain {
        height: target(BLOOM),
        normal: target(BLOOM),
        terrain: target(CANVAS),
        bloom_h: target(BLOOM),
        bloom_v: target(BLOOM),
        tilt: target(CANVAS),
        window: target(CANVAS),
    };
    for _ in 0..2 {
        terrain_frame(s, &t);
    }
    t
}

/// The chains one steady terrain frame queues, over three frames: each
/// chain's level-0 size and blits.
fn terrain_chains(s: &Scene, t: &Terrain) -> Vec<((u32, u32), u32)> {
    let mut frames = Vec::new();
    for _ in 0..3 {
        settle();
        terrain_frame(s, t);
        frames.push(chains().iter().map(|c| (c.size, c.blits)).collect::<Vec<_>>());
    }
    assert!(frames.iter().all(|f| *f == frames[0]), "a steady frame: {frames:?}");
    frames.swap_remove(0)
}

/* ---- without the option ----------------------------------------------------------- */

/// The build without `pvr-lazy-chain`: every chain is queued at its call,
/// behind the kick that rendered level 0, whatever samples it later.
#[cfg(not(feature = "pvr-lazy-chain"))]
#[test]
fn without_the_option_every_chain_is_queued_at_its_call() {
    let s = scene();
    render(&s, s.t);
    generate_mipmap(s.t.tex);
    let level0 = last_kick_of(T);
    let c = chains();
    assert_eq!(c.len(), 1, "{c:?} {:?}", logs());
    assert_eq!((c[0].size, c[0].blits, c[0].after, c[0].submitted), ((T, T), 4, level0, level0));
    sample(&s, s.tex, s.t.tex, OUT);
    flush();
    assert_eq!(chains().len(), 1, "the reader queues nothing");
}

/// The build without `pvr-lazy-chain`: terrain's frame is five chains and
/// 43 blits (docs/notes/lazy-mip-chain.md, "The per-chain table").
#[cfg(not(feature = "pvr-lazy-chain"))]
#[test]
fn without_the_option_terrains_frame_is_five_chains_and_43_blits() {
    let s = scene();
    let c = terrain_chains(&s, &terrain(&s));
    assert_eq!(c, [(CANVAS, 9), (BLOOM, 8), (BLOOM, 8), (CANVAS, 9), (CANVAS, 9)]);
    assert_eq!(c.iter().map(|c| c.1).sum::<u32>(), 43);
}

/* ---- with the option --------------------------------------------------------------- */

/// The counters since `from`.
#[cfg(feature = "pvr-lazy-chain")]
fn since(from: Counters) -> Counters {
    let c = lazy_chain::counters();
    Counters {
        recorded: c.recorded - from.recorded,
        built: c.built - from.built,
        dropped: c.dropped - from.dropped,
        draws_proven: c.draws_proven - from.draws_proven,
        proofs: c.proofs - from.proofs,
    }
}

/// `t` rendered and its chain asked for: pending, nothing queued. The kick
/// that rendered level 0.
#[cfg(feature = "pvr-lazy-chain")]
fn pending_chain(s: &Scene) -> i64 {
    render(s, s.t);
    generate_mipmap(s.t.tex);
    assert!(chains().is_empty(), "the chain is not queued at its call: {:?} {:?}", chains(), logs());
    assert_eq!(lazy_chain::pending(), 1, "{:?}", logs());
    last_kick_of(T)
}

/// One chain was queued, for `t`, behind `level0`, when `submitted` was the
/// last kick out.
#[cfg(feature = "pvr-lazy-chain")]
fn assert_built(level0: i64, submitted: i64, why: &str) {
    let c = chains();
    assert_eq!(c.len(), 1, "{why}: one chain is queued: {c:?} {:?}", logs());
    assert_eq!((c[0].size, c[0].blits), ((T, T), 4), "{why}: the chain of the 16x16 target");
    assert!(c[0].after >= level0 && c[0].after == c[0].submitted, "{why}: behind the last kick out: {c:?}");
    assert_eq!(c[0].submitted, submitted, "{why}: queued before any later kick: {c:?} {:?}", kicks());
    assert_eq!(lazy_chain::pending(), 0, "{why}");
}

/// glmark2 terrain's frame: four chains and 35 blits, not five and 43. The
/// second bloom target's chain is not queued.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn terrains_second_bloom_target_builds_no_chain() {
    let s = scene();
    let t = terrain(&s);
    let from = lazy_chain::counters();
    let c = terrain_chains(&s, &t);
    assert_eq!(c, [(CANVAS, 9), (BLOOM, 8), (CANVAS, 9), (CANVAS, 9)], "{:?}", logs());
    assert_eq!(c.iter().map(|c| c.1).sum::<u32>(), 35);
    // three steady frames: every chain was left pending, four a frame were
    // built, and bloom v's was dropped by its next call (one is pending
    // before and after); the overlay was proven in every frame, and no
    // proof ran: each draw repeats one the warm-up frames asked about
    let n = since(from);
    assert_eq!(n, Counters { recorded: 15, built: 12, dropped: 3, draws_proven: 3, proofs: 0 }, "{:?}", logs());
    assert_eq!(lazy_chain::pending(), 1);
}

/// A texture sampled magnified keeps its chain pending across draws and
/// frames, and the proof runs once for the draw that repeats.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_magnified_reader_builds_nothing_and_is_proven_once() {
    let s = scene();
    let from = lazy_chain::counters();
    for _ in 0..3 {
        pending_chain(&s);
        sample(&s, s.tex, s.t.tex, OUT);
        sample(&s, s.tex, s.t.tex, OUT);
        flush();
    }
    assert!(chains().is_empty(), "{:?}", chains());
    let n = since(from);
    assert_eq!(n, Counters { recorded: 3, built: 0, dropped: 2, draws_proven: 6, proofs: 1 });
}

/// A minified draw after the magnified one queues the chain first, behind
/// the kick that rendered level 0 and before its own kick.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_later_minified_draw_builds_the_chain_first() {
    let s = scene();
    let level0 = pending_chain(&s);
    sample(&s, s.tex, s.t.tex, OUT);
    assert!(chains().is_empty());
    sample(&s, s.tex, s.t.tex, SMALL);
    assert_built(level0, level0, "a minified draw");
    assert_eq!(chains()[0].after, level0);
    flush();
    assert!(last_kick_of(OUT) > level0);
    assert_eq!(chains().len(), 1);
}

/// Level 0 rendered again after the call, not yet submitted: the minified
/// draw's chain is queued before that render's kick, so it reads the level
/// 0 of the call.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn the_chain_reads_the_level_0_of_its_call_when_level_0_is_rendered_again() {
    let s = scene();
    let level0 = pending_chain(&s);
    render(&s, s.t); /* a second render into level 0, recorded only */
    assert_eq!(fences().0, level0, "the second render is not submitted");
    sample(&s, s.tex, s.t.tex, SMALL);
    assert_built(level0, level0, "a minified draw while level 0 is rendered again");
    flush();
    assert_eq!(kicks_of(T).len(), 2, "the second render went out after the chain: {:?}", kicks());
}

/// The submit of a render into level 0 queues the chain first; the
/// texture's next glGenerateMipmap instead drops it.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_submitted_render_into_level_0_builds_the_chain_and_the_next_call_drops_it() {
    let s = scene();
    let level0 = pending_chain(&s);
    render(&s, s.t);
    flush();
    assert_built(level0, level0, "the submit of a render into level 0");
    settle();
    // the next call: the frame that renders level 0 is open at it
    let from = lazy_chain::counters();
    pending_chain(&s);
    render(&s, s.t);
    generate_mipmap(s.t.tex);
    assert!(chains().is_empty(), "{:?}", chains());
    assert_eq!(since(from), Counters { recorded: 2, dropped: 1, ..Counters::default() });
}

/// Each look-up the proof cannot call magnified queues the chain first.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_bias_a_branch_a_perspective_position_and_a_vertex_fetch_build_the_chain() {
    let s = scene();
    for (prog, why) in [
        (s.bias, "a look-up with a bias"),
        (s.branch, "a look-up under a branch"),
        (s.w, "a position whose w is the attribute's"),
        (s.vs_samples, "a look-up in the vertex stage"),
    ] {
        let level0 = pending_chain(&s);
        sample(&s, prog, s.t.tex, OUT);
        assert_built(level0, level0, why);
        settle();
    }
}

/// A filter changed after the call: the draw queues the chain first, though
/// it magnifies.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_changed_filter_builds_the_chain() {
    let s = scene();
    for (pname, value, back) in [
        (GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR_MIPMAP_LINEAR),
        (GL_TEXTURE_WRAP_S, GL_REPEAT, GL_CLAMP_TO_EDGE),
    ] {
        let level0 = pending_chain(&s);
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, s.t.tex);
            glTexParameteri(GL_TEXTURE_2D, pname, value as GLint);
        }
        sample(&s, s.tex, s.t.tex, OUT);
        assert_built(level0, level0, "a changed parameter");
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, s.t.tex);
            glTexParameteri(GL_TEXTURE_2D, pname, back as GLint);
            glBindTexture(GL_TEXTURE_2D, 0);
        }
        settle();
    }
}

/// A draw of another context that shares the texture queues the chain
/// first, though it magnifies.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_draw_of_a_sharing_context_builds_the_chain() {
    let s = scene();
    let level0 = pending_chain(&s);
    // SAFETY: plain EGL and GL calls on the rig's objects.
    unsafe {
        assert_eq!(eglMakeCurrent(s.r.dpy, s.r.sb, s.r.sb, s.r.b), 1);
    }
    let submitted = fences().0; /* the switch may submit A's open frame */
    vertices();
    // SAFETY: plain GL calls; the programs and the texture are shared.
    unsafe {
        glUseProgram(s.tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, s.t.tex);
        glViewport(0, 0, OUT as GLsizei, OUT as GLsizei);
    }
    assert!(chains().is_empty(), "nothing yet: {:?}", chains());
    draw_3();
    assert_built(level0, submitted, "a draw of another context");
    // SAFETY: back to A for the rig's teardown.
    unsafe {
        assert_eq!(eglMakeCurrent(s.r.dpy, s.r.sa, s.r.sa, s.r.a), 1);
    }
}

/// The CPU writes into the texture: the chain is queued before each.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn an_upload_and_a_copy_into_the_texture_build_the_chain() {
    let s = scene();
    let texels = [0x7fu8; 4 * 4 * 4];
    for what in ["glTexSubImage2D level 0", "glTexSubImage2D level 1", "glCopyTexSubImage2D", "glCopyTexImage2D"] {
        let level0 = pending_chain(&s);
        // SAFETY: plain GL calls; `texels` holds the 4x4 RGBA8 block.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, s.out.fbo);
            glBindTexture(GL_TEXTURE_2D, s.t.tex);
            match what {
                "glTexSubImage2D level 0" => {
                    glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast())
                }
                "glTexSubImage2D level 1" => {
                    glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast())
                }
                "glCopyTexSubImage2D" => glCopyTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 0, 0, 4, 4),
                _ => glCopyTexImage2D(GL_TEXTURE_2D, 1, GL_RGBA, 0, 0, (T / 2) as GLsizei, (T / 2) as GLsizei, 0),
            }
            assert_eq!(glGetError(), GL_NO_ERROR, "{what}: {:?}", logs());
            glBindTexture(GL_TEXTURE_2D, 0);
        }
        let c = chains();
        assert_eq!(c.len(), 1, "{what}: the chain is queued: {c:?} {:?}", logs());
        assert_eq!((c[0].size, c[0].after), ((T, T), level0), "{what}: behind level 0's kick");
        assert_eq!(lazy_chain::pending(), 0, "{what}");
        settle();
    }
}

/// A level above 0 attached to a framebuffer: the chain is queued before
/// the kick of a render into it, and before glReadPixels of it.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_render_into_an_attached_level_and_a_read_of_it_build_the_chain() {
    let s = scene();
    let mut level1 = 0;
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenFramebuffers(1, &mut level1);
    }
    for read in [false, true] {
        let level0 = pending_chain(&s);
        let mut px = [0u8; 4];
        // SAFETY: plain GL calls; `px` holds one RGBA8 pixel.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, level1);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, s.t.tex, 1);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
            if read {
                glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
            } else {
                glUseProgram(s.flat);
                glViewport(0, 0, (T / 2) as GLsizei, (T / 2) as GLsizei);
                draw_3();
                glFlush();
            }
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, 0, 0);
        }
        let why = if read { "glReadPixels of level 1" } else { "a render into level 1" };
        assert_built(level0, level0, why);
        settle();
    }
}

/// glDeleteTextures drops a pending chain: nothing is queued for it, then
/// or later.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn deleting_the_texture_drops_the_chain() {
    let s = scene();
    pending_chain(&s);
    let from = lazy_chain::counters();
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, s.out.fbo);
        glDeleteFramebuffers(1, &s.t.fbo);
        glDeleteTextures(1, &s.t.tex);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    assert_eq!(lazy_chain::pending(), 0);
    assert_eq!(since(from), Counters { dropped: 1, ..Counters::default() });
    sample(&s, s.flat, 0, OUT);
    flush();
    assert!(chains().is_empty(), "{:?}", chains());
}

/// glCompressedTexImage2D over the texture, in the storage it has (every
/// kick that used it is complete): the chain is queued before the texture
/// is laid out again, so its blits never run over the new image. No later
/// draw queues anything for the texture.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_compressed_image_in_the_same_storage_builds_the_chain_before_the_layout_changes() {
    let s = scene();
    let level0 = pending_chain(&s);
    complete_all();
    let before = allocations();
    let blocks = [0u8; (T as usize / 4) * (T as usize / 4) * 8];
    // SAFETY: plain GL calls; `blocks` holds the 16x16 image's ETC1 blocks.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, s.out.fbo);
        glBindTexture(GL_TEXTURE_2D, s.t.tex);
        glCompressedTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_ETC1_RGB8_OES,
            T as GLsizei,
            T as GLsizei,
            0,
            blocks.len() as GLsizei,
            blocks.as_ptr().cast(),
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    assert_eq!(allocations(), before, "the texture kept its storage: {:?}", logs());
    assert_built(level0, level0, "glCompressedTexImage2D in the same storage");
    sample(&s, s.tex, s.t.tex, SMALL);
    flush();
    assert_eq!(chains().len(), 1, "nothing more is queued for the texture: {:?}", chains());
    assert_eq!(lazy_chain::pending(), 0);
}

/// glCompressedTexImage2D over the texture while a kick that used it is in
/// flight takes new storage: the old storage's release drops the chain, and
/// nothing is queued, then or at a later draw.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_compressed_image_in_new_storage_drops_the_chain() {
    let s = scene();
    pending_chain(&s);
    let from = lazy_chain::counters();
    let blocks = [0u8; (T as usize / 4) * (T as usize / 4) * 8];
    // SAFETY: plain GL calls; `blocks` holds the 16x16 image's ETC1 blocks.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, s.out.fbo);
        glBindTexture(GL_TEXTURE_2D, s.t.tex);
        glCompressedTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_ETC1_RGB8_OES,
            T as GLsizei,
            T as GLsizei,
            0,
            blocks.len() as GLsizei,
            blocks.as_ptr().cast(),
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    assert_eq!(since(from), Counters { dropped: 1, ..Counters::default() }, "{:?}", logs());
    assert_eq!(lazy_chain::pending(), 0);
    sample(&s, s.tex, s.t.tex, SMALL);
    flush();
    assert!(chains().is_empty(), "{:?}", chains());
}

/// The queue refuses a pending chain when it is built, and no frame that
/// renders the texture is open: the levels are drawn with render kicks, as
/// a chain refused at its call is, before the kick of the draw that reads
/// them.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_chain_the_queue_refuses_at_its_build_is_drawn_with_render_kicks() {
    let s = scene();
    let level0 = pending_chain(&s);
    with_queue(|q| q.refuses = true);
    sample(&s, s.tex, s.t.tex, SMALL);
    flush();
    assert!(chains().is_empty(), "{:?}", chains());
    assert_eq!(lazy_chain::pending(), 0);
    let level1 = kicks_of(T / 2);
    assert!(!level1.is_empty(), "level 1 is rendered: {:?} {:?}", kicks(), logs());
    let reader = last_kick_of(OUT);
    assert!(
        level1.iter().all(|k| k.fence > level0 && k.fence < reader),
        "after level 0, before the reader: {:?}",
        kicks()
    );
    assert!(!logs().iter().any(|l| l.contains("stale")), "{:?}", logs());
}

/// The queue refuses a pending chain when it is built while a frame that
/// renders level 0 again is recorded and not submitted: render kicks would
/// submit that frame first, so the kicks out are waited for and the levels
/// are filtered on the CPU from the level 0 of the call. Level 1 of a flat
/// level 0 is that colour, and the second render's kick goes out after.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_chain_the_queue_refuses_while_level_0_is_rendered_again_is_filtered_on_the_cpu() {
    let s = scene();
    // where the texture and its level 1 are: from a chain the queue takes
    pending_chain(&s);
    sample(&s, s.tex, s.t.tex, SMALL);
    let took = chains()[0];
    settle();
    let texels = [0x40u8; (T * T * 4) as usize];
    // SAFETY: plain GL calls; `texels` holds the 16x16 RGBA8 image.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, s.t.tex);
        glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            0,
            0,
            T as GLsizei,
            T as GLsizei,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr().cast(),
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    settle();
    let words = (T / 2 * 4 / 2) as usize; /* level 1's first row, as 16-bit words */
    let level1 = took.base_gpu + u64::from(took.level1_off);
    assert!(read_u16s(level1, words).iter().all(|w| *w != 0x4040), "level 1 is not level 0's colour yet");
    /* the platform rasterises nothing: level 0 stays what was uploaded */
    let level0 = pending_chain(&s);
    render(&s, s.t);
    assert_eq!(fences().0, level0, "the second render is not submitted");
    with_queue(|q| q.refuses = true);
    sample(&s, s.tex, s.t.tex, SMALL);
    assert!(chains().is_empty(), "{:?}", chains());
    assert_eq!(lazy_chain::pending(), 0);
    assert!(kicks_of(T / 2).is_empty(), "no level is rendered: {:?}", kicks());
    assert_eq!(read_u16s(level1, words), vec![0x4040; words], "level 1 is filtered from level 0: {:?}", logs());
    assert!(!logs().iter().any(|l| l.contains("stale")), "{:?}", logs());
    flush();
    assert_eq!(kicks_of(T).len(), 2, "the second render went out after: {:?}", kicks());
}

/* ---- the converter's limits ---------------------------------------------------- */

/// The smallest stack a product gives a thread that compiles
/// (tests/expression_depth.rs), which is the thread that draws.
#[cfg(feature = "pvr-lazy-chain")]
const STACK: usize = 256 << 10;

/// `f` on a thread of [`STACK`] bytes: an overflow ends the test process.
#[cfg(feature = "pvr-lazy-chain")]
fn on_a_small_stack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    std::thread::Builder::new().stack_size(STACK).spawn(f).expect("a thread").join().expect("no panic")
}

/// A fragment stage with the uniforms `a` and `x0`, the sampler `t` and the
/// varying `uv`, whose main is `body`.
#[cfg(feature = "pvr-lazy-chain")]
fn fs_of(body: &str) -> String {
    format!(
        "precision mediump float;\nuniform sampler2D t;\nuniform float a;\nuniform float x0;\nvarying vec2 uv;\n\
         void main() {{\n{body}\n}}\n"
    )
}

/// Is the program of [`VS_QUAD`] and the fragment main `body` one the
/// converter expresses? Converted, proven, copied and dropped on a small
/// stack.
#[cfg(feature = "pvr-lazy-chain")]
fn expressed(body: String) -> bool {
    use yakogl::pvr::mag_proof as mp;
    on_a_small_stack(move || {
        let Some(program) = lazy_chain::convert(VS_QUAD.as_bytes(), fs_of(&body).as_bytes()) else {
            return false;
        };
        /* every walk a draw makes of the trees, and their copy and drop */
        let state = mp::DrawState {
            viewport: mp::Viewport { width: OUT, height: OUT },
            attributes: [("p".to_string(), mp::AttribSource::Range { min: vec![-1.0; 4], max: vec![1.0; 4] })]
                .into_iter()
                .collect(),
            uniforms: [
                ("a".to_string(), mp::UniformValue::Vec(vec![0.0])),
                ("x0".to_string(), mp::UniformValue::Vec(vec![1.0])),
            ]
            .into_iter()
            .collect(),
            texture: mp::TextureSize { width: T, height: T },
        };
        let _ = mp::prove_magnified(&program, "t", &state);
        drop(program.clone());
        true
    })
}

/// A sum as long as the limit allows is expressed; one of several thousand
/// terms is not, and costs no stack: the grammar nests it to the left
/// without a limit.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_sum_of_several_thousand_terms_is_not_expressed_and_takes_no_stack() {
    let sum = |terms: usize| format!("gl_FragColor = texture2D(t, uv + ({})) ;", vec!["a"; terms].join(" + "));
    let most = usize::from(lazy_chain::MAX_DEPTH) - 8;
    assert!(expressed(sum(most)), "a sum of {most} terms");
    assert!(!expressed(sum(5000)));
    // the terms look-ups: the first is left of every operator
    let taps = |n: usize| format!("gl_FragColor = {};", vec!["texture2D(t, uv)"; n].join(" + "));
    assert!(expressed(taps(9)));
    assert!(!expressed(taps(5000)));
}

/// Statements that each add to one variable nest as the sum does.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn several_thousand_statements_that_add_to_one_variable_are_not_expressed() {
    for step in ["x = x + a;", "x += a;", "x = a - x;"] {
        let body = |n: usize| format!("float x = x0;\n{}\ngl_FragColor = texture2D(t, uv * x);", step.repeat(n));
        assert!(expressed(body(16)), "16 of `{step}`");
        assert!(!expressed(body(5000)), "5000 of `{step}`");
    }
}

/// What nests in the text itself: the parser allows more levels than a
/// value may have.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn an_expression_nested_deeper_than_a_value_may_be_is_not_expressed() {
    for (open, close) in [("-(", ")"), ("abs(", ")"), ("vec2(", ").xx"), ("+(", ")")] {
        let body = |n: usize| format!("gl_FragColor = texture2D(t, uv * {}a{});", open.repeat(n), close.repeat(n));
        assert!(expressed(body(8)), "8 of `{open}`");
        assert!(!expressed(body(90)), "90 of `{open}`");
    }
}

/// A value doubled a few times and then read many times: each read is a
/// copy, and the stage's nodes are counted together, so the heap a hostile
/// text can take is bounded.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_doubled_value_read_many_times_is_not_expressed() {
    let body = |doubles: usize, reads: usize| {
        let mut b = String::from("float x = x0;\n");
        b += &"x = x * x;\n".repeat(doubles);
        for i in 0..reads {
            b += &format!("float y{i} = x;\nvec4 c{i} = texture2D(t, uv * x);\n");
        }
        b + "gl_FragColor = texture2D(t, uv);"
    };
    assert!(expressed(body(2, 4)));
    /* each doubled value is far below the stage's budget; the reads are not */
    assert!(!expressed(body(6, 400)));
    assert!(!expressed(body(6, 4000)));
    /* and doubling alone runs out of it */
    assert!(!expressed(body(40, 0)));
}

/// What the limits leave room for: a nine-tap blur, each tap at its own
/// offset and weight, added up in one variable.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_nine_tap_blur_is_expressed() {
    let mut body = String::from("vec4 sum = vec4(0.0);\n");
    for i in 0..9 {
        body += &format!("sum += texture2D(t, vec2(uv.x + {}.0 * a, uv.y)) * 0.{};\n", i - 4, i + 1);
    }
    assert!(expressed(body + "gl_FragColor = sum;"));
}

/// A node owns a copy of the name it reads, and GLSL ES 1.00 sets no limit
/// on an identifier's length: a uniform with a name of 100 KB, read once
/// into a short variable that is then read several hundred times, stays
/// inside the stage's nodes while its copies would be tens of megabytes. A
/// stage with an identifier longer than `MAX_NAME` is not expressed,
/// whatever the identifier names and in either stage; names up to the
/// limit are.
#[cfg(feature = "pvr-lazy-chain")]
#[test]
fn a_stage_with_a_very_long_identifier_is_not_expressed() {
    const MAX: usize = lazy_chain::MAX_NAME;
    let name = |len: usize| "n".repeat(len);
    /* the fragment stage of a uniform `u` read into `s`, which is read
     * `reads` times */
    let fs = |u: &str, reads: usize| {
        let mut body = format!("float s = {u};\nvec4 sum = vec4(0.0);\n");
        body += &"sum += texture2D(t, uv * s);\n".repeat(reads);
        format!(
            "precision mediump float;\nuniform sampler2D t;\nuniform float {u};\nvarying vec2 uv;\n\
             void main() {{\n{body}gl_FragColor = sum;\n}}\n"
        )
    };
    let converts = |vs: String, fs: String| {
        on_a_small_stack(move || lazy_chain::convert(vs.as_bytes(), fs.as_bytes()).map(|p| drop(p.clone())).is_some())
    };
    let quad = || VS_QUAD.to_string();
    /* ordinary names, and one as long as the limit allows */
    assert!(converts(quad(), fs("scale", 40)));
    assert!(converts(quad(), fs(&name(MAX), 40)));
    /* one byte more, and the 100 KB one: read once, copied many times */
    assert!(!converts(quad(), fs(&name(MAX + 1), 40)));
    assert!(!converts(quad(), fs(&name(100 << 10), 40)));
    assert!(!converts(quad(), fs(&name(100 << 10), 400)));
    /* a long name the stage never reads, a long local, a long function
     * called, and a macro that expands to a long name */
    let long = name(MAX + 1);
    let with = |decl: &str, body: &str| {
        format!(
            "precision mediump float;\nuniform sampler2D t;\nuniform float a;\nvarying vec2 uv;\n{decl}\n\
             void main() {{\n{body}\ngl_FragColor = texture2D(t, uv);\n}}\n"
        )
    };
    assert!(converts(quad(), with("", "float s = a;")));
    assert!(!converts(quad(), with(&format!("uniform float {long};"), "")));
    assert!(!converts(quad(), with("", &format!("float {long} = a;"))));
    assert!(!converts(quad(), with("", &format!("float s = {long}(a);"))));
    assert!(converts(quad(), with("#define M a", "float s = M;")));
    assert!(!converts(quad(), with(&format!("#define M {long}\nuniform float M;"), "float s = M;")));
    /* the vertex stage is held to the same limit */
    let vs = VS_QUAD.replacen("void main()", &format!("uniform float {long};\nvoid main()"), 1);
    assert_ne!(vs, VS_QUAD);
    assert!(!converts(vs, fs("scale", 4)));
}
