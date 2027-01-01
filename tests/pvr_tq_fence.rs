// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The render kick that follows a glGenerateMipmap chain on the PowerVR
//! transfer queue waits for the chain on the GPU instead of the CPU:
//! `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_FENCE` (the crate feature `pvr-tq-fence`
//! here and in yakogl-drivers; issue #1199), off by default, beside the
//! chain's own option (`pvr-tq-mipmap`, tests/pvr_tq_mipmap.rs).
//!
//! Without it the back end waits for the kick that made level 0 and then for
//! the chain before it submits the next render kick (`Backend::tq_settle`).
//! With it that kick is submitted at once and names the transfer fence of
//! the newest chain in flight (`PvrRenderKick::tq_after`); the driver queues
//! the kick's fragment commands behind a FENCE on it, and its geometry too
//! when the kick says so (`tq_geom`: a vertex shader of the frame samples a
//! chain still in flight). The driver's side is tested where its commands
//! are (driver/rust/src/gpu/pvr/render.rs, "the chain's fence").
//!
//! Two contracts:
//!
//! - the build: the Kconfig entry is a bool inside `if YAKOGL_DRV_GPU_PVR`
//!   with no default (so n) that depends on the chain's option; the two
//!   CMake lists and the C archive's turn that one symbol into the two crate
//!   features, and no manifest names the feature among its defaults or has
//!   another feature turn it on.
//! - the behaviour, on the real EGL, GL core and PowerVR back end over the
//!   recording platform of tests/common/pvr_egl_rig.rs (a kick completes
//!   when something waits for it, or when the test says so), with the two
//!   transfer queries answered here (a chain completes when it is waited
//!   for, or when the test says so):
//!   * with the option (the first row): the kick after a chain goes out
//!     with no wait and names the chain's fence, every kick while a chain is
//!     in flight does, and with two chains in flight it is the newer; the
//!     geometry is named only for a vertex shader that samples a chain in
//!     flight; a chain seen complete is not named; glFinish, glReadPixels
//!     and an upload to the chain's texture still wait on the CPU, a chain
//!     drawn with render kicks after all waits first, and the storage of a
//!     deleted texture is kept for the next kick, which is behind the chain;
//!   * without it (the second row): the kick after a chain is waited for on
//!     the CPU and names nothing, as tests/pvr_tq_mipmap.rs has it.
//!
//! HOST-ONLY: what the GPU does with the fences is not seen here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-tq-fence --test pvr_tq_fence
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap --test pvr_tq_fence
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-tq-fence
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", feature = "pvr-tq-mipmap"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;

use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{
    ops, osal_set_ops, OsalOps, OsalPvrTqChain, OsalPvrTqWait, OSAL_QUERY_PVR_TQ_CHAIN, OSAL_QUERY_PVR_TQ_WAIT,
};

/* ---- the build ---------------------------------------------------------------- */

const KCONFIG: &str = include_str!("../driver/zephyr/Kconfig");
const DRIVER_CMAKE: &str = include_str!("../driver/zephyr/CMakeLists.txt");
const LIB_CMAKE: &str = include_str!("../zephyr/CMakeLists.txt");
const CAPI_CMAKE: &str = include_str!("../capi/yakogl_capi.cmake");
const DRIVER_CARGO: &str = include_str!("../driver/rust/Cargo.toml");
const ROOT_CARGO: &str = include_str!("../Cargo.toml");
const CAPI_CARGO: &str = include_str!("../capi/Cargo.toml");
const PVR_CARGO: &str = include_str!("../src/pvr/Cargo.toml");

const SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_TQ_FENCE";
const CHAIN_SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_TQ_MIPMAP";
const FEATURE: &str = "pvr-tq-fence";
const CMAKE_VAR: &str = "YAKOGL_PVR_TQ_FENCE";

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
fn one_symbol_becomes_the_two_crate_features_and_no_manifest_has_them_on() {
    assert_eq!(
        cmake_if(DRIVER_CMAKE, "driver/zephyr/CMakeLists.txt", &format!("CONFIG_{SYMBOL}")),
        [format!("list(APPEND _yd_features {FEATURE})")]
    );
    assert_eq!(
        cmake_if(LIB_CMAKE, "zephyr/CMakeLists.txt", &format!("CONFIG_{SYMBOL}")),
        [format!("set({CMAKE_VAR} ON)"), "else()".to_string(), format!("set({CMAKE_VAR} OFF)")]
    );
    assert_eq!(
        cmake_if(CAPI_CMAKE, "capi/yakogl_capi.cmake", CMAKE_VAR),
        [format!("list(APPEND _features \"{FEATURE}\")")]
    );
    for (file, text) in [
        ("driver/zephyr/CMakeLists.txt", DRIVER_CMAKE),
        ("zephyr/CMakeLists.txt", LIB_CMAKE),
        ("capi/yakogl_capi.cmake", CAPI_CMAKE),
    ] {
        let named = text.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains(FEATURE)).count();
        assert!(named <= 1, "{file} names {FEATURE} in one place");
        assert!(!text.contains(&format!("set({CMAKE_VAR} ON)")) || file == "zephyr/CMakeLists.txt", "{file}");
    }
    // the manifests: the feature exists down the chain, is no default, and
    // no other feature turns it on
    for (file, manifest, line) in [
        ("driver/rust/Cargo.toml", DRIVER_CARGO, format!("{FEATURE} = [\"pvr\"]")),
        ("Cargo.toml", ROOT_CARGO, format!("{FEATURE} = [\"yakogl-pvr?/{FEATURE}\"]")),
        ("capi/Cargo.toml", CAPI_CARGO, format!("{FEATURE} = [\"yakogl/{FEATURE}\"]")),
        ("src/pvr/Cargo.toml", PVR_CARGO, format!("{FEATURE} = []")),
    ] {
        assert!(manifest.lines().any(|l| l.trim() == line), "{file} has no `{line}`");
        assert!(!default_features(manifest).contains(FEATURE), "{file}'s default features name {FEATURE}");
        let users = manifest.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains(FEATURE)).count();
        assert_eq!(users, 1, "{file}: only its own line names {FEATURE}");
    }
}

/* ---- the transfer queue, in front of the rig's platform -------------------------- */

/// Linux's numbers, the host build's (src/core/util.rs).
const EAGAIN: i32 = 11;
const EBUSY: i32 = 16;

/// How long the back end waits for a chain (`TQ_WAIT_US`).
const TQ_WAIT_US: u32 = 2_000_000;

/// What the transfer queue was asked, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tq {
    /// A chain: the texture, the render kick it runs after, the fence it
    /// got (0: refused), and the answer.
    Chain { base_gpu: u64, after: u32, fence: u32, rc: i32 },
    /// A wait for a transfer fence that had to wait (a look is not kept),
    /// and the render kicks submitted by then.
    Wait { fence: u32, submitted: i64 },
}

#[derive(Default)]
struct Queue {
    /// The transfer fence handed out last, and reached.
    seq: u32,
    done: u32,
    /// The next chains asked for are answered -EBUSY.
    refuse: u32,
    /// ... but only while a chain is in flight (the ring has no room yet).
    refuse_while_busy: bool,
    asked: Vec<Tq>,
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
            with_queue(|q| {
                let refused = q.refuse != 0 && (!q.refuse_while_busy || q.done < q.seq);
                let rc = if refused {
                    q.refuse -= 1;
                    -EBUSY
                } else {
                    q.seq += c.levels - 1;
                    c.fence = q.seq;
                    0
                };
                q.asked.push(Tq::Chain { base_gpu: c.base_gpu, after: c.after, fence: c.fence, rc });
                rc
            })
        }
        OSAL_QUERY_PVR_TQ_WAIT if out_sz == size_of::<OsalPvrTqWait>() => {
            // SAFETY: the caller's buffer is an OsalPvrTqWait (the size says so).
            let w = unsafe { &mut *(out as *mut OsalPvrTqWait) };
            let submitted = fences().0;
            with_queue(|q| {
                if q.done >= w.fence {
                    return 0;
                }
                if w.timeout_us == 0 {
                    return -EAGAIN;
                }
                assert_eq!(w.timeout_us, TQ_WAIT_US);
                q.asked.push(Tq::Wait { fence: w.fence, submitted });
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

fn asked() -> Vec<Tq> {
    with_queue(|q| q.asked.clone())
}

/// The chains taken: (the kick each runs after, its fence).
fn chains() -> Vec<(u32, u32)> {
    asked()
        .iter()
        .filter_map(|a| match *a {
            Tq::Chain { after, fence, rc: 0, .. } => Some((after, fence)),
            _ => None,
        })
        .collect()
}

/// The waits for a transfer fence that had to wait.
fn tq_waits() -> Vec<Tq> {
    asked().into_iter().filter(|a| matches!(a, Tq::Wait { .. })).collect()
}

/// The transfer queue finishes every chain it took; nothing waited.
#[cfg(feature = "pvr-tq-fence")]
fn chains_complete() {
    with_queue(|q| q.done = q.seq);
}

/* ---- programs and targets ------------------------------------------------------ */

/// The sizes of the test's targets: a kick's size says which it renders.
/// `A` and `B` have mipmap chains, `OUT` is where the readers draw.
const A: u32 = 4;
#[cfg(feature = "pvr-tq-fence")]
const B: u32 = 8;
const OUT: u32 = 80;

/// A vertex shader that samples unit 0, as terrain's reads its height map.
#[cfg(feature = "pvr-tq-fence")]
const VS_SAMPLES: &str = "attribute vec4 p;\nuniform sampler2D t;\nvarying vec2 uv;\n\
    void main() { uv = p.xy; gl_Position = p + texture2DLod(t, p.xy, 0.0); }\n";
const VS_PLAIN: &str = "attribute vec4 p;\nvarying vec2 uv;\nvoid main() { uv = p.xy; gl_Position = p; }\n";
const FS_FLAT: &str = "precision mediump float;\nvarying vec2 uv;\n\
    void main() { gl_FragColor = vec4(uv, 0.5, 1.0); }\n";
#[cfg(feature = "pvr-tq-fence")]
const FS_SAMPLES: &str = "precision mediump float;\nuniform sampler2D t;\nvarying vec2 uv;\n\
    void main() { gl_FragColor = texture2D(t, uv); }\n";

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
        p
    }
}

/// A mipmapped target of `size`: (texture, framebuffer object).
fn chain_target(size: u32) -> (GLuint, GLuint) {
    let t = texture(size);
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    (t, fbo(t))
}

/// What every case starts from: the rig (context A current) with the
/// transfer queue in front, a target to draw into and the programs,
/// everything submitted so far complete and forgotten.
struct Scene {
    _r: Rig,
    out: (GLuint, GLuint),
    flat: GLuint,
    #[cfg(feature = "pvr-tq-fence")]
    vs_samples: GLuint,
    #[cfg(feature = "pvr-tq-fence")]
    fs_samples: GLuint,
}

fn scene() -> Scene {
    let r = rig(Setup::TODAY);
    with_transfer_queue();
    vertices();
    let out = texture(OUT);
    let s = Scene {
        out: (out, fbo(out)),
        flat: program(VS_PLAIN, FS_FLAT),
        #[cfg(feature = "pvr-tq-fence")]
        vs_samples: program(VS_SAMPLES, FS_FLAT),
        #[cfg(feature = "pvr-tq-fence")]
        fs_samples: program(VS_PLAIN, FS_SAMPLES),
        _r: r,
    };
    settle();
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

/// A mipmapped target with its chain's storage there: the first chain
/// allocates the levels, and is complete before the test's own.
fn settled_chain_target(size: u32) -> (GLuint, GLuint) {
    let t = chain_target(size);
    generate_mipmap(t.0);
    settle();
    t
}

/// Submit what is recorded; nothing completes.
fn flush() {
    // SAFETY: a plain GL call.
    unsafe { glFlush() };
}

/// Render 3 vertices with the flat program into target `t` of `size`, after
/// a clear: one frame, left open.
fn render(s: &Scene, t: (GLuint, GLuint), size: u32) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, t.1);
        glUseProgram(s.flat);
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    clear();
    draw(3, size);
}

/// Draw `n` vertices with `prog` sampling `tex` into [`OUT`], after a clear.
fn draw_out(s: &Scene, prog: GLuint, tex: GLuint, n: u32) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, s.out.1);
        glUseProgram(prog);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
    }
    clear();
    draw(n, OUT);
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

/// Level 0 of `t` rendered and its chain asked for, as terrain does: the
/// kick that rendered level 0, in flight, and the chain's fence.
fn render_then_chain(s: &Scene, t: (GLuint, GLuint), size: u32) -> (i64, u32) {
    let before = chains().len();
    render(s, t, size);
    generate_mipmap(t.0);
    let c = chains();
    assert_eq!(c.len(), before + 1, "the chain went to the transfer queue: {:?} {:?}", asked(), logs());
    let (after, fence) = c[before];
    assert_eq!(kicks_of(size).last().map(|k| k.fence), Some(i64::from(after)), "behind level 0's kick: {:?}", kicks());
    (i64::from(after), fence)
}

/// The one kick that renders a target of `size`.
fn kick_of(size: u32) -> Kick {
    let k = kicks_of(size);
    assert_eq!(k.len(), 1, "one kick of {size}: {:?}", kicks());
    k[0].clone()
}

fn waits() -> Vec<Ev> {
    events().into_iter().filter(|e| matches!(e, Ev::Wait(_))).collect()
}

/// (`tq_after`, `tq_geom`) of a kick.
fn named(k: &Kick) -> (u32, u32) {
    (k.k.tq_after, k.k.tq_geom)
}

/* ---- without the option: the wait on the CPU, as before ------------------------- */

/// The build without `pvr-tq-fence`: the kick after a chain goes out only
/// once the kick that made level 0 and the chain have been waited for, and
/// it names no transfer fence.
#[cfg(not(feature = "pvr-tq-fence"))]
#[test]
fn without_the_option_the_next_kick_waits_on_the_cpu_and_names_nothing() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, fence) = render_then_chain(&s, a, A);
    assert!(waits().is_empty() && tq_waits().is_empty(), "nothing waits at glGenerateMipmap: {:?}", events());
    draw_out(&s, s.flat, 0, 3);
    flush();
    let out = kick_of(OUT);
    assert_eq!(named(&out), (0, 0), "no fence on the GPU");
    assert_eq!(waits(), [Ev::Wait(level0)], "{:?}", events());
    // the chain was waited for before the kick went out
    assert_eq!(tq_waits(), [Tq::Wait { fence, submitted: level0 }], "{:?}", asked());
    assert_eq!(out.fence, level0 + 1);
    // every kick of the run names nothing
    assert!(kicks().iter().all(|k| named(k) == (0, 0)), "{:?}", kicks());
}

/* ---- with the option ------------------------------------------------------------- */

/// The kick after a chain is submitted with no wait on the CPU and names
/// the chain's fence; its geometry is not held (no vertex shader samples
/// the chain).
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn the_kick_after_a_chain_is_submitted_without_a_wait_and_names_the_chains_fence() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, fence) = render_then_chain(&s, a, A);
    assert_ne!(fence, 0);
    // the kick that rendered level 0 went out before any chain was in flight
    assert_eq!(named(&kick_of(A)), (0, 0));
    draw_out(&s, s.flat, 0, 3);
    flush();
    let out = kick_of(OUT);
    assert_eq!(out.fence, level0 + 1, "the next kick");
    assert_eq!(named(&out), (fence, 0), "the fragment commands wait for the chain, the geometry does not");
    assert!(waits().is_empty(), "no render kick is waited for: {:?}", events());
    assert!(tq_waits().is_empty(), "the chain is not waited for on the CPU: {:?}", asked());
    assert_eq!(fences(), (level0 + 1, level0 - 1), "both kicks are in flight");
}

/// Every kick that goes out while the chain is in flight names it, whatever
/// it draws: the chain's first blit is fenced on the render fence word
/// holding the kick that made level 0, which no later kick may pass first.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn every_kick_while_the_chain_is_in_flight_names_it_and_none_after_it_completed() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, fence) = render_then_chain(&s, a, A);
    for _ in 0..3 {
        draw_out(&s, s.flat, 0, 3);
        flush();
    }
    let outs = kicks_of(OUT);
    assert_eq!(outs.len(), 3);
    assert!(outs.iter().all(|k| named(k) == (fence, 0)), "{outs:?}");
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());
    // the GPU finishes the kicks and the chain; nothing waited
    complete_all();
    chains_complete();
    draw_out(&s, s.flat, 0, 3);
    flush();
    let last = kicks_of(OUT).pop().unwrap();
    assert_eq!(last.fence, level0 + 4);
    assert_eq!(named(&last), (0, 0), "a chain seen complete is not named");
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());
}

/// A vertex shader that samples the chain's texture: the kick's geometry
/// waits for the chain too. A fragment shader that samples it, and a vertex
/// shader that samples another texture, leave the geometry alone.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn a_vertex_shader_that_samples_the_chain_makes_the_geometry_wait_for_it() {
    let s = scene();
    let a = settled_chain_target(A);
    let (_, fence) = render_then_chain(&s, a, A);
    draw_out(&s, s.vs_samples, a.0, 9);
    flush();
    assert_eq!(named(&kick_of(OUT)), (fence, 1), "the vertex stage samples the chain");
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());

    // the next frame's fragment shader samples it: the geometry is free
    draw_out(&s, s.fs_samples, a.0, 6);
    flush();
    assert_eq!(named(&kicks_of(OUT)[1]), (fence, 0), "a fragment shader's sample needs the fragment fence only");

    // a vertex shader that samples a texture with no chain in flight
    draw_out(&s, s.vs_samples, s.out.0, 9);
    // SAFETY: a plain GL call (the draw above is a feedback loop the GL
    // core may refuse; what it recorded is what counts here).
    unsafe { glGetError() };
    let other = texture(16);
    draw_out(&s, s.vs_samples, other, 9);
    flush();
    let last = kicks_of(OUT).pop().unwrap();
    assert_eq!(named(&last), (fence, 0), "the chain's texture is not what this vertex stage samples");
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());

    // the chain completes before the reader's kick is built: nothing named
    complete_all();
    chains_complete();
    draw_out(&s, s.vs_samples, a.0, 9);
    flush();
    assert_eq!(named(&kicks_of(OUT).pop().unwrap()), (0, 0));
}

/// Two chains in flight: each kick names the newest chain queued before it
/// (the transfer fence word is tested for equality, and holds the newest
/// chain's number until a chain queued after the kick runs), and a vertex
/// shader that samples the older chain still holds the geometry.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn with_two_chains_in_flight_a_kick_names_the_newer() {
    let s = scene();
    let a = settled_chain_target(A);
    let b = settled_chain_target(B);
    let (level0_a, fence_a) = render_then_chain(&s, a, A);
    let (level0_b, fence_b) = render_then_chain(&s, b, B);
    assert!(fence_b > fence_a && level0_b == level0_a + 1, "{:?}", asked());
    // the kick that rendered B's level 0 went out behind A's chain
    assert_eq!(named(&kick_of(B)), (fence_a, 0));
    draw_out(&s, s.vs_samples, a.0, 9);
    flush();
    let out = kick_of(OUT);
    assert_eq!(named(&out), (fence_b, 1), "the newer chain's fence, and the geometry held for the older chain");
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());

    // the older chain completes, the newer has not: a kick still names the
    // newer, and the vertex stage that samples the older is free
    with_queue(|q| q.done = fence_a);
    draw_out(&s, s.vs_samples, a.0, 9);
    flush();
    assert_eq!(named(&kicks_of(OUT)[1]), (fence_b, 0));
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());

    // a finish waits for the last kick and for both chains (the newer one,
    // which the transfer queue runs last)
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let last = fences().0;
    assert_eq!(waits(), [Ev::Wait(last)], "{:?}", events());
    assert_eq!(tq_waits(), [Tq::Wait { fence: fence_b, submitted: last }], "{:?}", asked());
}

/// A second chain of the same texture while its first is in flight: both
/// are queued, the kick between them is behind the first and the kick after
/// them behind the second.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn a_texture_mipmapped_again_while_its_chain_is_in_flight_queues_a_second_chain() {
    let s = scene();
    let a = settled_chain_target(A);
    let (_, fence1) = render_then_chain(&s, a, A);
    let (level0, fence2) = render_then_chain(&s, a, A);
    assert!(fence2 > fence1);
    let of_a = kicks_of(A);
    assert_eq!(of_a.iter().map(named).collect::<Vec<_>>(), [(0, 0), (fence1, 0)], "{of_a:?}");
    draw_out(&s, s.vs_samples, a.0, 9);
    flush();
    let out = kick_of(OUT);
    assert_eq!((out.fence, named(&out)), (level0 + 1, (fence2, 1)));
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());
}

/// A read-back waits on the CPU: glReadPixels of the frame that follows the
/// chain waits for its kick, and a finish with no kick after the chain
/// waits for the kick that made level 0 and for the chain.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn a_read_back_and_a_finish_wait_for_the_chain_on_the_cpu() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, fence) = render_then_chain(&s, a, A);
    draw_out(&s, s.fs_samples, a.0, 6);
    let mut px = [0u8; 4];
    // SAFETY: room for one RGBA pixel.
    unsafe { glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
    assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
    let out = kick_of(OUT);
    assert_eq!(named(&out), (fence, 0), "the kick went out behind the chain");
    assert!(waits().contains(&Ev::Wait(out.fence)), "the read-back waits for its kick: {:?}", events());
    assert_eq!(tq_waits(), [Tq::Wait { fence, submitted: out.fence }], "and for the chain: {:?}", asked());
    assert_eq!(out.fence, level0 + 1);

    // a chain with no kick after it: the finish waits for both
    settle();
    let (level0, fence) = render_then_chain(&s, a, A);
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    assert_eq!(waits(), [Ev::Wait(level0)], "{:?}", events());
    assert_eq!(tq_waits(), [Tq::Wait { fence, submitted: level0 }], "{:?}", asked());
    // and the next kick names nothing
    draw_out(&s, s.flat, 0, 3);
    flush();
    assert_eq!(named(&kick_of(OUT)), (0, 0));
}

/// An upload to a level of the chain's texture waits for the chain on the
/// CPU before it writes, also when a later kick is already out.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn an_upload_to_the_chains_texture_waits_for_the_chain_on_the_cpu() {
    let s = scene();
    let a = settled_chain_target(A);
    let (_, fence) = render_then_chain(&s, a, A);
    draw_out(&s, s.flat, 0, 3);
    flush();
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());
    let px = [0u8; 4];
    // SAFETY: one RGBA texel for level 1.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, a.0);
        glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    }
    assert_eq!(gl_error(), GL_NO_ERROR, "{:?}", logs());
    let w = tq_waits();
    assert_eq!(w.len(), 1, "{:?}", asked());
    assert!(matches!(w[0], Tq::Wait { fence: f, .. } if f == fence), "{w:?}");
    assert!(!waits().is_empty(), "the kick the chain runs after is waited for first: {:?}", events());
}

/// Deleting the chain's texture while the chain is in flight: its storage
/// is kept for the next kick, and that kick is behind the chain on the GPU,
/// so the transfer queue is done with the memory before it is handed out
/// again. Once the chain has completed, a free waits for nothing more.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn the_storage_of_a_texture_deleted_under_its_chain_is_kept_for_the_kick_behind_the_chain() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, fence) = render_then_chain(&s, a, A);
    let base = asked()
        .iter()
        .find_map(|q| if let Tq::Chain { base_gpu, rc: 0, .. } = *q { Some(base_gpu) } else { None })
        .unwrap();
    assert_eq!(yakogl::pvr::backend::pvr_backend_free_fence(level0 as u32), level0 as u32 + 1);
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &a.1);
        glDeleteTextures(1, &a.0);
    }
    let frees: Vec<Ev> = events().into_iter().filter(|e| matches!(e, Ev::Free { .. })).collect();
    assert!(
        frees.contains(&Ev::Free { gpu: base, tag: level0 + 1 }),
        "the chain's storage is freed for the next kick: {frees:?}"
    );
    assert!(tq_waits().is_empty(), "the deletion itself does not wait: {:?}", asked());
    // the next kick, the one the storage is kept for, is behind the chain
    draw_out(&s, s.flat, 0, 3);
    flush();
    let out = kick_of(OUT);
    assert_eq!((out.fence, named(&out)), (level0 + 1, (fence, 0)));
    // the chain done: a free is kept for the last kick submitted only
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let last = fences().0 as u32;
    assert_eq!(yakogl::pvr::backend::pvr_backend_free_fence(last), last);
}

/// A chain the transfer queue refuses while another is in flight is drawn
/// with render kicks: those read and write on the render queue what the
/// chain in flight may still write, so it is waited for on the CPU first.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn a_chain_drawn_with_render_kicks_after_all_waits_for_the_chains_in_flight() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, fence) = render_then_chain(&s, a, A);
    with_queue(|q| q.refuse = 2); // the ask and the one after the wait
    render(&s, a, A);
    forget();
    generate_mipmap(a.0);
    let refused = asked().iter().filter(|q| matches!(q, Tq::Chain { rc, .. } if *rc != 0)).count();
    assert_eq!(refused, 2, "asked, and once more after the wait: {:?}", asked());
    // the wait on the CPU: the kick of the chain in flight, then the chain,
    // before any level kick
    assert_eq!(waits(), [Ev::Wait(level0)], "{:?}", events());
    assert_eq!(tq_waits(), [Tq::Wait { fence, submitted: level0 + 1 }], "{:?}", asked());
    let of_a = kicks_of(A);
    assert_eq!(of_a.len(), 1, "the second level 0's kick: {of_a:?}");
    assert_eq!(named(&of_a[0]), (fence, 0), "it went out behind the first chain");
    // the level kicks (4x4: levels 1 and 2) name nothing: no chain is in flight
    let levels: Vec<Kick> = kicks().into_iter().filter(|k| k.fence > level0 + 1).collect();
    assert_eq!(levels.len(), 2, "{:?}", kicks());
    assert!(levels.iter().all(|k| named(k) == (0, 0)), "{levels:?}");
}

/// The transfer ring has no room behind the chains in flight: they are
/// waited for on the CPU and the chain is asked once more, and taken.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn a_chain_with_no_room_behind_the_chains_in_flight_waits_for_them_and_is_taken() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, fence1) = render_then_chain(&s, a, A);
    with_queue(|q| (q.refuse, q.refuse_while_busy) = (1, true));
    let (level0_2, fence2) = render_then_chain(&s, a, A);
    assert_eq!(level0_2, level0 + 1);
    assert_eq!(waits(), [Ev::Wait(level0)], "{:?}", events());
    assert_eq!(tq_waits(), [Tq::Wait { fence: fence1, submitted: level0 + 1 }], "{:?}", asked());
    assert_eq!(kicks().len(), 2, "no level kick: {:?}", kicks());
    // the second chain is in flight: the next kick names it
    draw_out(&s, s.flat, 0, 3);
    flush();
    assert_eq!(named(&kick_of(OUT)), (fence2, 0));
}

/// More chains than the back end keeps entries for (eight, here all behind
/// one kick: the texture is mipmapped again and again with no render in
/// between): the ninth waits on the CPU for the ones before it, and is
/// queued.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn more_chains_than_the_back_end_keeps_wait_for_the_ones_before() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, _) = render_then_chain(&s, a, A);
    for i in 1..8 {
        generate_mipmap(a.0);
        assert!(waits().is_empty() && tq_waits().is_empty(), "chain {i}: {:?} {:?}", events(), asked());
    }
    let eighth = *chains().last().unwrap();
    assert_eq!((chains().len(), i64::from(eighth.0)), (8, level0), "eight chains behind one kick: {:?}", asked());
    generate_mipmap(a.0);
    let ninth = *chains().last().unwrap();
    assert_eq!(chains().len(), 9, "{:?}", asked());
    assert_eq!(waits(), [Ev::Wait(level0)], "{:?}", events());
    assert_eq!(tq_waits(), [Tq::Wait { fence: eighth.1, submitted: level0 }], "{:?}", asked());
    draw_out(&s, s.flat, 0, 3);
    flush();
    assert_eq!(named(&kick_of(OUT)), (ninth.1, 0));
}

/// The back end's frame sets bound the kicks in flight (four here), chain
/// or not: the kick that needs the set of the kick a chain runs after
/// waits for that kick on the CPU, and the chain with it, as the chain is
/// part of that kick.
#[cfg(feature = "pvr-tq-fence")]
#[test]
fn a_frame_set_reused_under_a_chain_waits_for_its_kick_and_the_chain() {
    let s = scene();
    let a = settled_chain_target(A);
    let (level0, fence) = render_then_chain(&s, a, A);
    for _ in 0..3 {
        draw_out(&s, s.flat, 0, 3);
        flush();
    }
    assert!(waits().is_empty() && tq_waits().is_empty(), "{:?} {:?}", events(), asked());
    draw_out(&s, s.flat, 0, 3);
    flush();
    assert_eq!(waits(), [Ev::Wait(level0)], "{:?}", events());
    assert_eq!(tq_waits(), [Tq::Wait { fence, submitted: level0 + 3 }], "{:?}", asked());
    assert_eq!(named(&kicks_of(OUT)[3]), (0, 0), "the chain is complete: nothing to name");
}
