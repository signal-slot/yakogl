// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A pending glGenerateMipmap chain is built only up to the highest level a
//! draw can read: `CONFIG_YAKOGL_DRV_GPU_PVR_CHAIN_LEVELS` (the crate
//! feature `pvr-chain-levels`; issue #1199), off by default, beside the lazy
//! chain's option (`pvr-lazy-chain`, tests/pvr_lazy_chain.rs) and the
//! transfer-queue chain's (`pvr-tq-mipmap`, tests/pvr_tq_mipmap.rs), with or
//! without the GPU fence (`pvr-tq-fence`).
//!
//! With it a draw that samples a texture whose chain is pending
//! (src/pvr/lazy_chain.rs) asks src/gl/lod_bound.rs for the highest level
//! its look-ups can read; the PowerVR back end queues the levels up to it
//! and the chain stays pending with them.
//!
//! Two contracts:
//!
//! - the build: the Kconfig entry is a bool inside `if YAKOGL_DRV_GPU_PVR`
//!   with no default (so n) that depends on the lazy chain's option; the
//!   library's CMake list and the C archive's turn that one symbol into the
//!   crate feature, the driver's list does not name it, and no manifest
//!   names the feature among its defaults or has another feature turn it on.
//! - the behaviour, on the real EGL, GL core, online compiler and PowerVR
//!   back end over the recording platform of tests/common/pvr_egl_rig.rs,
//!   with the two transfer queries answered here (each chain asked is kept
//!   with its levels and the render kicks submitted by then):
//!   * in every row: what one steady frame of glmark2's terrain and of its
//!     refract queues, with the programs as glmark2 builds them (the blur
//!     passes' texts are src/scene-terrain/blur-renderer.cpp's). Without
//!     either option terrain is five chains and 43 level blits; with the
//!     lazy chain alone four and 35; with both four queued chains and five
//!     blits. Refract is one chain of every level in all three: its look-up
//!     of the mipmapped texture has a coordinate that reads another
//!     look-up.
//!   * with the option (the first two rows): terrain's five chains are
//!     built to levels 2, 1, 0, 1 and 1. A later draw that can read a
//!     higher level queues the levels between, from the highest one built,
//!     behind the kick that rendered level 0 and before the kick of a
//!     render into level 0 recorded meanwhile; the submit of such a render
//!     queues every missing level first, and so do a draw nothing bounds
//!     and a CPU write. The next glGenerateMipmap starts from level 0
//!     again. The level follows the min filter. A draw that repeats asks
//!     the bound once. A queue that refuses levels gets none: all that are
//!     missing are drawn with render kicks from the highest level built, or
//!     filtered on the CPU when a frame that renders level 0 again is open.
//!     glmark2's blur text is expressed, `abs` and the division by a
//!     constant expression included. Without `std` the bound's `log2` is
//!     this tree's own, shown never below the library's here.
//!
//! HOST-ONLY: what the GPU writes into the levels is not seen here, nor
//! which level its LOD unit reads; "the right source" is shown by the
//! levels of each chain asked and its order among the kicks. The time test
//! prints what a frame costs on this host and asserts nothing about it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain,pvr-chain-levels --test pvr_chain_levels
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain,pvr-chain-levels,pvr-tq-fence --test pvr_chain_levels
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain --test pvr_chain_levels
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap --test pvr_chain_levels
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain,pvr-chain-levels
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain,pvr-chain-levels,pvr-tq-fence
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap,pvr-lazy-chain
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
#[cfg(feature = "pvr-lazy-chain")]
use yakogl::pvr::lazy_chain;

/// Both options: the rows the option's own cases run in.
macro_rules! levels {
    ($($item:item)*) => {
        $(#[cfg(all(feature = "pvr-lazy-chain", feature = "pvr-chain-levels"))] $item)*
    };
}

/* ---- the build ---------------------------------------------------------------- */

const KCONFIG: &str = include_str!("../driver/zephyr/Kconfig");
const DRIVER_CMAKE: &str = include_str!("../driver/zephyr/CMakeLists.txt");
const LIB_CMAKE: &str = include_str!("../zephyr/CMakeLists.txt");
const CAPI_CMAKE: &str = include_str!("../capi/yakogl_capi.cmake");
const DRIVER_CARGO: &str = include_str!("../driver/rust/Cargo.toml");
const ROOT_CARGO: &str = include_str!("../Cargo.toml");
const CAPI_CARGO: &str = include_str!("../capi/Cargo.toml");
const PVR_CARGO: &str = include_str!("../src/pvr/Cargo.toml");
const PVR_MOD: &str = include_str!("../src/pvr/mod.rs");

const SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_CHAIN_LEVELS";
const LAZY_SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_LAZY_CHAIN";
const FEATURE: &str = "pvr-chain-levels";
const CMAKE_VAR: &str = "YAKOGL_PVR_CHAIN_LEVELS";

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
fn the_knob_is_a_bool_that_is_off_by_default_and_needs_the_lazy_chains_option() {
    let e = entry(SYMBOL);
    assert!(e.iter().any(|l| l.trim().starts_with("bool ")), "{SYMBOL} is a bool: {e:?}");
    assert!(attrs(&e, "default ").is_empty(), "{SYMBOL} has no default, so it is n: {e:?}");
    assert_eq!(attrs(&e, "depends on "), [LAZY_SYMBOL], "{SYMBOL} needs the lazy chain");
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
    // the bound's file is declared once in the back end's crate, beside the
    // proof whose types it reads, and only with the three features
    assert_eq!(PVR_MOD.matches("#[path = \"../gl/lod_bound.rs\"]").count(), 1);
    assert_eq!(PVR_MOD.matches("#[path = \"../gl/mag_proof.rs\"]").count(), 1);
    assert!(PVR_MOD.contains(&format!(
        "#[cfg(all(feature = \"{FEATURE}\", feature = \"pvr-lazy-chain\", feature = \"pvr-tq-mipmap\"))]\n\
         #[path = \"../gl/lod_bound.rs\"]\npub mod lod_bound;"
    )));
}

/* ---- the transfer queue, in front of the rig's platform -------------------------- */

/// Linux's number, the host build's (src/core/util.rs).
const EAGAIN: i32 = 11;
const EIO: i32 = 5;

/// One chain the transfer queue was asked for.
#[derive(Clone, Debug, PartialEq)]
struct Chain {
    base_gpu: u64,
    /// Each level of it, the source first: its offset in the storage and
    /// its size.
    lv: Vec<(u32, (u32, u32))>,
    /// The render kick it runs after.
    after: i64,
    /// The last render kick submitted when it was asked.
    submitted: i64,
}

impl Chain {
    /// The sizes of its levels, the source first.
    fn sizes(&self) -> Vec<(u32, u32)> {
        self.lv.iter().map(|l| l.1).collect()
    }

    /// The levels it makes.
    fn blits(&self) -> u32 {
        self.lv.len() as u32 - 1
    }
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
                    lv: c.lv[..c.levels as usize].iter().map(|l| (l.off, (l.w, l.h))).collect(),
                    after: i64::from(c.after),
                    submitted,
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

/// The sizes of the small cases' square targets: a kick's size says which
/// it renders. `T` has the chain (levels 16, 8, 4, 2, 1); `OUT` is where
/// the readers draw, at a viewport of `OUT` (0.2 texel of `T` a pixel:
/// magnified), of `T` (1 texel a pixel: the bound is level 1), of `HALF` (2
/// texels: level 2) or of `QUARTER` (4 texels: level 3).
const T: u32 = 16;
const OUT: u32 = 80;
levels! {
    const HALF: u32 = 8;
    const QUARTER: u32 = 4;
}

/// glmark2's data/shaders/terrain-texture.vert, as every pass of terrain
/// that draws a quad is built from it (MEDIUMP_OR_DEFAULT is mediump on
/// ES). The rig's attribute 0 is `position`.
const VS_QUAD: &str = "uniform vec2 uvOffset;\nuniform mediump vec2 uvScale;\nattribute vec3 position;\n\
    varying vec2 vUv;\n\
    void main()\n{\n    vUv = uvScale * (position.xy * 0.5 + 0.5) + uvOffset;\n    gl_Position = vec4( position, 1.0);\n}\n";
const FS_FLAT: &str = "precision mediump float;\nvarying vec2 vUv;\n\
    void main() { gl_FragColor = vec4(vUv, 0.5, 1.0); }\n";
/// glmark2's data/shaders/terrain-overlay.frag: one plain look-up, scaled.
const FS_OVERLAY: &str = "precision mediump float;\nuniform float opacity;\nuniform sampler2D tDiffuse;\n\
    varying vec2 vUv;\n\
    void main()\n{\n    vec4 texel = texture2D(tDiffuse, vUv);\n    gl_FragColor = opacity * texel;\n}\n";
/// A look-up with a bias: nothing bounds its level.
const FS_BIAS: &str = "precision mediump float;\nuniform sampler2D tDiffuse;\nvarying vec2 vUv;\n\
    void main() { gl_FragColor = texture2D(tDiffuse, vUv, 1.0); }\n";
/// As glmark2's data/shaders/light-refract.frag reads its NormalMap, the
/// texture refract makes a chain of: at a coordinate that reads the
/// DistanceMap look-up before it.
const FS_REFRACT: &str = "precision mediump float;\nuniform sampler2D DistanceMap;\nuniform sampler2D NormalMap;\n\
    varying vec2 vUv;\n\
    void main()\n{\n    const vec2 point_five = vec2(0.5);\n\
    vec4 distance_value = texture2D(DistanceMap, vUv);\n\
    vec3 back_position = vec3(vUv, 0.0) + vec3(0.25) * distance_value.x;\n\
    vec2 normcoord = back_position.st * point_five + point_five;\n\
    vec3 back_normal = texture2D(NormalMap, normcoord).xyz;\n\
    gl_FragColor = vec4(back_normal, 1.0);\n}\n";

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    H,
    V,
}

/// The fragment shader glmark2 builds for a blur pass: data/shaders/
/// terrain-blur.frag with the constants and the `$CONVOLUTION$` text of
/// src/scene-terrain/blur-renderer.cpp:75-147 (`create_blur_shaders`), for
/// a tilt shift that is not 1.0, which is terrain's case (0.0 for the bloom
/// passes, 0.5 for the tilt-shift ones). `step` is 1 / the source's size
/// along `dir`; the constants are printed as `std::fixed` prints them.
fn fs_blur(radius: usize, sigma: f32, dir: Dir, step: f32, tilt_shift: f32) -> String {
    let sigma = sigma.max(1.0);
    let s2 = 2.0 * sigma * sigma;
    let values: Vec<f32> =
        (0..=radius).map(|i| 1.0 / (std::f32::consts::PI * s2).sqrt() * (-((i * i) as f32) / s2).exp()).collect();
    let sum = 2.0 * values.iter().sum::<f32>() - values[0];
    let axis = if dir == Dir::H { "X" } else { "Y" };
    let mut text = String::from("precision mediump float;\n");
    text += &format!("const float TextureStep{axis} = {step:.6};\n");
    for (i, v) in values.iter().enumerate() {
        text += &format!("const float Kernel{i} = {:.6};\n", v / sum);
    }
    text += &format!("const float TiltShift = {tilt_shift:.6};\n");
    text += "uniform sampler2D Texture0;\n\nvarying vec2 vUv;\n\nvoid main(void)\n{\n    vec4 result;\n    \
             vec2 TextureCoord = vUv;\n\n";
    text +=
        &format!("float step{axis} = TextureStep{axis} * abs(TiltShift - TextureCoord.y) / abs(1.0 - TiltShift);\n");
    text += "result = \n";
    for i in 0..=2 * radius {
        let offset = i as i32 - radius as i32;
        let delta = if dir == Dir::H {
            format!("vec2({offset}.0 * stepX, 0.0)")
        } else {
            format!("vec2(0.0, {offset}.0 * stepY)")
        };
        text += &format!("texture2D(Texture0, TextureCoord + {delta}) * Kernel{} +\n", offset.abs());
    }
    text + "0.0 ;\n\n    gl_FragColor = vec4(result.xyz, 1.0);\n}\n"
}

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

/// A program of the quad's vertex shader and `fs`, with glmark2's uniform
/// values (the whole texture; the overlay's opacity); its first sampler
/// reads unit 0 and `NormalMap`, if it has one, unit 1.
fn program(fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, VS_QUAD), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links: {:?}", logs());
        glUseProgram(p);
        glUniform2f(glGetUniformLocation(p, c"uvScale".as_ptr()), 1.0, 1.0);
        glUniform2f(glGetUniformLocation(p, c"uvOffset".as_ptr()), 0.0, 0.0);
        for (name, unit) in [(c"tDiffuse", 0), (c"Texture0", 0), (c"DistanceMap", 0), (c"NormalMap", 1)] {
            let at = glGetUniformLocation(p, name.as_ptr());
            if at >= 0 {
                glUniform1i(at, unit);
            }
        }
        let o = glGetUniformLocation(p, c"opacity".as_ptr());
        if o >= 0 {
            glUniform1f(o, 0.6);
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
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
/* the option's cases read every field; the other rows, some */
#[cfg_attr(not(all(feature = "pvr-lazy-chain", feature = "pvr-chain-levels")), allow(dead_code))]
struct Scene {
    /// Held for its teardown.
    _r: Rig,
    out: Target,
    t: Target,
    flat: GLuint,
    /// The quad with one plain look-up.
    overlay: GLuint,
    bias: GLuint,
    /// `t`'s storage, and where each of its levels starts in it.
    base: u64,
    offs: Vec<u32>,
}

fn scene() -> Scene {
    let r = rig(Setup::TODAY);
    with_transfer_queue();
    vertices();
    let mut s = Scene {
        out: target((OUT, OUT)),
        t: target((T, T)),
        flat: program(FS_FLAT),
        overlay: program(FS_OVERLAY),
        bias: program(FS_BIAS),
        base: 0,
        offs: Vec::new(),
        _r: r,
    };
    /* the first chain of a target allocates its levels; the first chain
     * behind a render kick goes to the transfer queue at its call, option
     * or not; a draw nothing bounds makes sure none is left pending */
    for _ in 0..2 {
        render(&s, s.t);
        generate_mipmap(s.t.tex);
        sample(&s, s.bias, s.t.tex, T);
    }
    let whole = chains().pop().expect("the queue took the 16x16 chain");
    assert_eq!(whole.sizes(), [(16, 16), (8, 8), (4, 4), (2, 2), (1, 1)], "{:?}", logs());
    s.base = whole.base_gpu;
    s.offs = whole.lv.iter().map(|l| l.0).collect();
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

/* ---- glmark2 terrain's frame and refract's ---------------------------------------- */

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
    /// The blur programs, as src/scene-terrain.cpp:88-121 sets them up.
    p_bloom_h: GLuint,
    p_bloom_v: GLuint,
    p_tilt_h: GLuint,
    p_tilt_v: GLuint,
}

/// One pass as glmark2's renderers run it: bind the target, viewport, clear
/// (`clear`: the overlay loads its target instead), draw the quad with
/// `prog` sampling `src` when given, then glGenerateMipmap on the target
/// when `mip`.
fn pass(prog: GLuint, dst: Target, src: Option<Target>, clear_it: bool, mip: bool) {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, dst.fbo);
        glViewport(0, 0, dst.size.0 as GLsizei, dst.size.1 as GLsizei);
        glUseProgram(prog);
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
/// tilt-shift v into the window and the swap's submit. Each blur pass draws
/// with its own program; the terrain draw stands in with one plain look-up
/// of the height map (which has no chain).
fn terrain_frame(s: &Scene, t: &Terrain) {
    pass(s.flat, t.height, None, true, false);
    pass(s.flat, t.normal, None, true, false);
    pass(s.overlay, t.terrain, Some(t.height), true, true);
    pass(t.p_bloom_h, t.bloom_h, Some(t.terrain), true, true);
    pass(t.p_bloom_v, t.bloom_v, Some(t.bloom_h), true, true);
    pass(s.overlay, t.terrain, Some(t.bloom_v), false, true);
    pass(t.p_tilt_h, t.tilt, Some(t.terrain), true, true);
    pass(t.p_tilt_v, t.window, Some(t.tilt), true, false);
    flush();
}

/// Terrain's targets and programs, after the frames that allocate their
/// levels.
fn terrain(s: &Scene) -> Terrain {
    let (cw, ch) = (CANVAS.0 as f32, CANVAS.1 as f32);
    let t = Terrain {
        height: target(BLOOM),
        normal: target(BLOOM),
        terrain: target(CANVAS),
        bloom_h: target(BLOOM),
        bloom_v: target(BLOOM),
        tilt: target(CANVAS),
        window: target(CANVAS),
        p_bloom_h: program(&fs_blur(2, 4.0, Dir::H, 1.0 / cw, 0.0)),
        p_bloom_v: program(&fs_blur(2, 4.0, Dir::V, 1.0 / BLOOM.1 as f32, 0.0)),
        p_tilt_h: program(&fs_blur(4, 2.7, Dir::H, 1.0 / cw, 0.5)),
        p_tilt_v: program(&fs_blur(4, 2.7, Dir::V, 1.0 / ch, 0.5)),
    };
    for _ in 0..2 {
        terrain_frame(s, &t);
    }
    t
}

/// The chains one steady frame queues, over three frames.
fn steady(mut frame: impl FnMut()) -> Vec<Chain> {
    let mut frames = Vec::new();
    for _ in 0..3 {
        settle();
        frame();
        frames.push(chains());
    }
    let shape = |f: &[Chain]| f.iter().map(|c| (c.base_gpu, c.sizes())).collect::<Vec<_>>();
    assert!(frames.iter().all(|f| shape(f) == shape(&frames[0])), "a steady frame: {frames:?}");
    frames.swap_remove(0)
}

/// Refract's size for the texture it makes a chain of is twice the canvas
/// (src/scene-refract.cpp:177-178): 1600x1200, eleven levels.
const REFRACT: (u32, u32) = (1600, 1200);

struct Refract {
    /// In the place of the depth texture the distance look-up reads.
    distance: Target,
    normals: Target,
    window: Target,
    prog: GLuint,
}

/// Refract's frame (src/scene-refract.cpp:400-470): the back faces into the
/// depth target, whose colour texture gets its chain, then the draw into
/// the window that reads the depth at unit 0 and that texture at unit 1.
fn refract_frame(s: &Scene, r: &Refract) {
    pass(s.flat, r.normals, None, true, true);
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, r.window.fbo);
        glViewport(0, 0, r.window.size.0 as GLsizei, r.window.size.1 as GLsizei);
        glUseProgram(r.prog);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, r.distance.tex);
        glActiveTexture(GL_TEXTURE1);
        glBindTexture(GL_TEXTURE_2D, r.normals.tex);
    }
    clear();
    draw_3();
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, 0);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    flush();
}

fn refract(s: &Scene) -> Refract {
    let r = Refract {
        distance: target(BLOOM),
        normals: target(REFRACT),
        window: target(CANVAS),
        prog: program(FS_REFRACT),
    };
    pass(s.flat, r.distance, None, true, false);
    for _ in 0..2 {
        refract_frame(s, &r);
    }
    r
}

/// The sizes of a full chain below `size`.
fn chain_sizes(size: (u32, u32)) -> Vec<(u32, u32)> {
    let mut v = vec![size];
    while *v.last().unwrap() != (1, 1) {
        let (w, h) = *v.last().unwrap();
        v.push(((w / 2).max(1), (h / 2).max(1)));
    }
    v
}

/// Every row: the chains and the level blits of one steady frame of terrain
/// and of refract. (The report's table; `cargo test -- --nocapture` prints
/// it.)
#[test]
fn what_a_terrain_and_a_refract_frame_queue() {
    let s = scene();
    let t = terrain(&s);
    let c = steady(|| terrain_frame(&s, &t));
    let terrain_is: Vec<((u32, u32), u32)> = c.iter().map(|c| (c.lv[0].1, c.blits())).collect();
    let r = refract(&s);
    let rc = steady(|| refract_frame(&s, &r));
    let refract_is: Vec<((u32, u32), u32)> = rc.iter().map(|c| (c.lv[0].1, c.blits())).collect();
    let row = if cfg!(all(feature = "pvr-lazy-chain", feature = "pvr-chain-levels")) {
        "pvr-lazy-chain and pvr-chain-levels"
    } else if cfg!(feature = "pvr-lazy-chain") {
        "pvr-lazy-chain alone"
    } else {
        "both options off"
    };
    for (name, f) in [("terrain", &terrain_is), ("refract", &refract_is)] {
        println!(
            "{row}: {name}: {} chains queued, {} level blits a frame",
            f.len(),
            f.iter().map(|c| c.1).sum::<u32>()
        );
    }
    if cfg!(all(feature = "pvr-lazy-chain", feature = "pvr-chain-levels")) {
        assert_eq!(terrain_is, [(CANVAS, 2), (BLOOM, 1), (CANVAS, 1), (CANVAS, 1)], "{:?}", logs());
    } else if cfg!(feature = "pvr-lazy-chain") {
        assert_eq!(terrain_is, [(CANVAS, 9), (BLOOM, 8), (CANVAS, 9), (CANVAS, 9)], "{:?}", logs());
    } else {
        assert_eq!(terrain_is, [(CANVAS, 9), (BLOOM, 8), (BLOOM, 8), (CANVAS, 9), (CANVAS, 9)], "{:?}", logs());
    }
    /* refract: one chain of every level, whatever the options */
    assert_eq!(refract_is, [(REFRACT, 10)], "{:?}", logs());
    assert_eq!(rc[0].sizes(), chain_sizes(REFRACT));
}

/* ---- with the option --------------------------------------------------------------- */

levels! {

/// The last kick that rendered a target of `size`.
fn last_kick_of(size: u32) -> i64 {
    kicks_of(size).last().map(|k| k.fence).unwrap_or_else(|| panic!("no kick of {size}: {:?}", kicks()))
}

/// The storage of `t`'s texture: from a chain a draw nothing bounds queues.
fn base_of(s: &Scene, t: Target) -> u64 {
    settle();
    render(s, t);
    generate_mipmap(t.tex);
    sample(s, s.bias, t.tex, T);
    let c = chains();
    assert_eq!(c.len(), 1, "{c:?} {:?}", logs());
    assert_eq!(c[0].lv[0].1, t.size);
    settle();
    c[0].base_gpu
}

/// `t` rendered and its chain asked for: pending, nothing queued. The kick
/// that rendered level 0.
fn pending_chain(s: &Scene) -> i64 {
    render(s, s.t);
    generate_mipmap(s.t.tex);
    assert!(chains().is_empty(), "the chain is not queued at its call: {:?} {:?}", chains(), logs());
    assert_eq!(lazy_chain::pending(), 1, "{:?}", logs());
    last_kick_of(T)
}

/// `t`'s levels `from` ..= `to` as a chain asks for them: the source first.
fn part(s: &Scene, from: usize, to: usize) -> Vec<(u32, (u32, u32))> {
    (from..=to).map(|l| (s.offs[l], (T >> l, T >> l))).collect()
}

/// The done-when's first case. glmark2 terrain's five chains at 800x600 are
/// built to levels 2, 1, 0, 1 and 1: the terrain target's by the bloom's
/// horizontal blur (256x256 from 800x600), the first bloom target's by the
/// vertical blur (1:1), the second's not at all (the overlay magnifies),
/// the terrain target's again by the tilt shift's horizontal blur and the
/// tilt target's by the vertical one (both 1:1 with a slanted step).
#[test]
fn terrains_five_chains_are_built_to_levels_2_1_0_1_and_1() {
    let s = scene();
    let t = terrain(&s);
    let bases = [t.terrain, t.bloom_h, t.bloom_v, t.tilt].map(|x| base_of(&s, x));
    let [terrain_at, bloom_h_at, bloom_v_at, tilt_at] = bases;
    for _ in 0..2 {
        terrain_frame(&s, &t);
    }
    let (from, levels) = (lazy_chain::counters(), lazy_chain::levels_built());
    let c = steady(|| terrain_frame(&s, &t));
    let full = chain_sizes(CANVAS);
    let got: Vec<(u64, Vec<(u32, u32)>)> = c.iter().map(|c| (c.base_gpu, c.sizes())).collect();
    assert_eq!(
        got,
        [
            (terrain_at, full[..=2].to_vec()),          /* [0]: levels 1 and 2, for the bloom's h blur */
            (bloom_h_at, vec![(256, 256), (128, 128)]), /* [1]: level 1, for the bloom's v blur */
            (terrain_at, full[..=1].to_vec()),          /* [3]: level 1, for the tilt shift's h blur */
            (tilt_at, full[..=1].to_vec()),             /* [4]: level 1, for the tilt shift's v blur */
        ],
        "{:?}",
        logs()
    );
    /* [2]: nothing of the second bloom target's */
    assert!(c.iter().all(|c| c.base_gpu != bloom_v_at));
    /* each chain reads level 0 (offset 0), behind the last kick out */
    assert!(c.iter().all(|c| c.lv[0].0 == 0 && c.after == c.submitted), "{c:?}");
    assert_eq!(c.iter().map(Chain::blits).sum::<u32>(), 5);
    // three steady frames: five chains a frame left pending, five levels a
    // frame built, no chain built whole; each was dropped by its target's
    // next glGenerateMipmap. Every draw repeats one the frames before asked
    // about: the bound did not run.
    let n = lazy_chain::counters();
    assert_eq!(n.recorded - from.recorded, 15, "{:?}", logs());
    assert_eq!(n.built - from.built, 0);
    assert_eq!(n.dropped - from.dropped, 15);
    assert_eq!(n.proofs - from.proofs, 0);
    assert_eq!(lazy_chain::levels_built() - levels, 15);
    assert!(!logs().iter().any(|l| l.contains("stale")), "{:?}", logs());
}

/// The done-when's second case, its first half. A draw at 1 texel a pixel
/// queues level 1 alone; a later draw at 2 texels a pixel queues level 2,
/// made from level 1; one at 4 queues level 3 from level 2; one nothing
/// bounds queues the last level from level 3. Each is queued behind the
/// kick that rendered level 0 (the draws' own kicks are not submitted), and
/// a draw that needs no more than is built queues nothing.
#[test]
fn a_later_draw_that_needs_more_levels_gets_them_from_the_highest_one_built() {
    let s = scene();
    let level0 = pending_chain(&s);
    sample(&s, s.overlay, s.t.tex, OUT);
    assert!(chains().is_empty(), "a magnified draw: {:?}", chains());
    let want = [(T, 0, 1), (HALF, 1, 2), (T, 2, 2), (QUARTER, 2, 3), (HALF, 3, 3)];
    let mut queued = 0;
    for (viewport, from, to) in want {
        sample(&s, s.overlay, s.t.tex, viewport);
        if to > from {
            queued += 1;
            let c = chains();
            assert_eq!(c.len(), queued, "a draw at {viewport}: {c:?} {:?}", logs());
            let c = &c[queued - 1];
            assert_eq!((c.base_gpu, &c.lv), (s.base, &part(&s, from, to)), "a draw at {viewport}");
            assert_eq!((c.after, c.submitted), (level0, level0), "behind level 0's kick: {c:?}");
        }
        assert_eq!(chains().len(), queued, "a draw at {viewport}: {:?}", chains());
        assert_eq!(lazy_chain::pending(), 1, "the chain stays pending");
    }
    sample(&s, s.bias, s.t.tex, OUT);
    let c = chains();
    assert_eq!(c.len(), 4, "{c:?}");
    assert_eq!((c[3].base_gpu, &c[3].lv, c[3].after), (s.base, &part(&s, 3, 4), level0));
    assert_eq!(lazy_chain::pending(), 0, "every level is built");
    flush();
    assert!(last_kick_of(OUT) > level0);
    assert_eq!(chains().len(), 4);
    assert!(!logs().iter().any(|l| l.contains("stale")), "{:?}", logs());
}

/// The done-when's second case, its second half. Level 0 rendered again
/// after a draw had level 1 built, not yet submitted: a draw that needs
/// level 2 has it queued from level 1, and its change of target, which
/// submits that render, has the levels still missing queued from level 2
/// first. Every chain is asked before the second render's kick is out, so
/// every level is of the level 0 of the call.
#[test]
fn the_missing_levels_are_of_the_calls_level_0_when_level_0_is_rendered_again() {
    let s = scene();
    pending_chain(&s);
    sample(&s, s.overlay, s.t.tex, T);
    assert_eq!(chains()[0].lv, part(&s, 0, 1));
    /* a second render into level 0, recorded only (the change of target
     * submitted the first reader's kick) */
    render(&s, s.t);
    let out = fences().0;
    assert_eq!((kicks_of(T).len(), last_kick_of(OUT)), (1, out), "the second render is not submitted: {:?}", kicks());
    sample(&s, s.overlay, s.t.tex, HALF);
    flush();
    let c = chains();
    assert_eq!(c.len(), 3, "{c:?} {:?}", logs());
    assert_eq!(c[1].lv, part(&s, 1, 2), "the draw's level, from level 1");
    assert_eq!(c[2].lv, part(&s, 2, 4), "the rest, from level 2, for the submit");
    assert_eq!((c[1].after, c[2].after), (out, out), "behind the first reader's kick: {c:?}");
    assert_eq!(lazy_chain::pending(), 0);
    let again = kicks_of(T);
    assert_eq!(again.len(), 2, "the second render went out: {:?}", kicks());
    for c in &c {
        assert!(c.after == c.submitted && c.submitted < again[1].fence, "before the second render's kick: {c:?}");
    }
    assert!(!logs().iter().any(|l| l.contains("stale")), "{:?}", logs());
}

/// The submit of a render into level 0 with no draw in between queues the
/// levels missing (here all but level 1) before its kick.
#[test]
fn a_submitted_render_into_level_0_builds_the_missing_levels_first() {
    let s = scene();
    let level0 = pending_chain(&s);
    sample(&s, s.overlay, s.t.tex, T);
    render(&s, s.t);
    flush();
    let c = chains();
    assert_eq!(c.len(), 2, "{c:?} {:?}", logs());
    assert_eq!((&c[0].lv, c[0].after), (&part(&s, 0, 1), level0));
    assert_eq!(c[1].lv, part(&s, 1, 4));
    /* the reader's kick is out by then; the second render's is not */
    assert!(c[1].after == c[1].submitted && c[1].submitted < kicks_of(T)[1].fence, "{c:?} {:?}", kicks());
    assert_eq!(lazy_chain::pending(), 0);
}

/// A CPU write into the texture queues the levels missing before it, and
/// the texture's next glGenerateMipmap starts from level 0 again: the
/// levels a chain did not build are dropped with it.
#[test]
fn a_cpu_write_builds_the_missing_levels_and_the_next_call_starts_again() {
    let s = scene();
    let level0 = pending_chain(&s);
    sample(&s, s.overlay, s.t.tex, T);
    let texels = [0x7fu8; 4 * 4 * 4];
    // SAFETY: plain GL calls; `texels` holds the 4x4 RGBA8 block.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, s.t.tex);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    let c = chains();
    assert_eq!(c.len(), 2, "{c:?} {:?}", logs());
    assert_eq!(c[1].lv, part(&s, 1, 4));
    assert!(c[1].after >= level0 && c[1].after == c[1].submitted, "{c:?}");
    assert_eq!(kicks_of(T).len(), 1, "no kick wrote the texture meanwhile: {:?}", kicks());
    assert_eq!(lazy_chain::pending(), 0);
    settle();
    // the next call: levels 1 and 2 of the chain before it are built, the
    // rest dropped; the new chain's first levels are made from level 0
    let from = lazy_chain::counters();
    pending_chain(&s);
    sample(&s, s.overlay, s.t.tex, HALF);
    assert_eq!(chains()[0].lv, part(&s, 0, 2));
    render(&s, s.t);
    generate_mipmap(s.t.tex);
    let level0 = last_kick_of(T);
    assert_eq!(chains().len(), 1, "the call queues nothing: {:?}", chains());
    assert_eq!((lazy_chain::pending(), lazy_chain::counters().dropped - from.dropped), (1, 1));
    sample(&s, s.overlay, s.t.tex, T);
    let c = chains();
    assert_eq!(c.len(), 2, "the new chain's level 1 alone: {c:?}");
    assert_eq!((&c[1].lv, c[1].after), (&part(&s, 0, 1), level0));
}

/// The level follows the min filter of the texture: under
/// LINEAR_MIPMAP_NEAREST a 1:1 draw reads level 0 alone and one at 2 texels
/// a pixel level 1; under LINEAR (no mipmap filter) no draw reads a level
/// above 0. A filter changed after the call builds every level, as without
/// the option.
#[test]
fn the_level_follows_the_min_filter() {
    let s = scene();
    let filter = |f: GLenum| {
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, s.t.tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, f as GLint);
            glBindTexture(GL_TEXTURE_2D, 0);
        }
    };
    filter(GL_LINEAR_MIPMAP_NEAREST);
    let level0 = pending_chain(&s);
    sample(&s, s.overlay, s.t.tex, T);
    assert!(chains().is_empty(), "1:1 under a nearest mipmap filter: {:?}", chains());
    sample(&s, s.overlay, s.t.tex, HALF);
    assert_eq!(chains().iter().map(|c| c.lv.clone()).collect::<Vec<_>>(), [part(&s, 0, 1)]);
    /* the filter changes under the pending chain: everything missing */
    filter(GL_LINEAR_MIPMAP_LINEAR);
    sample(&s, s.overlay, s.t.tex, OUT);
    let c = chains();
    assert_eq!(c.len(), 2, "{c:?}");
    assert_eq!((&c[1].lv, c[1].after), (&part(&s, 1, 4), level0));
    assert_eq!(lazy_chain::pending(), 0);
    settle();
    filter(GL_LINEAR);
    pending_chain(&s);
    for viewport in [OUT, T, HALF, QUARTER] {
        sample(&s, s.overlay, s.t.tex, viewport);
    }
    assert!(chains().is_empty(), "no mipmap filter: {:?}", chains());
    assert_eq!(lazy_chain::pending(), 1);
    filter(GL_LINEAR_MIPMAP_LINEAR);
}

/// A draw that repeats asks the bound once, in this frame or a later one,
/// whether it builds levels or not.
#[test]
fn a_draw_that_repeats_asks_the_bound_once() {
    let s = scene();
    let from = lazy_chain::counters();
    for _ in 0..3 {
        pending_chain(&s);
        sample(&s, s.overlay, s.t.tex, T);
        sample(&s, s.overlay, s.t.tex, T);
        sample(&s, s.overlay, s.t.tex, OUT);
        flush();
        assert_eq!(chains().iter().map(|c| c.lv.clone()).collect::<Vec<_>>(), [part(&s, 0, 1)]);
        settle();
    }
    let n = lazy_chain::counters();
    /* two different draws (the viewport), each bounded once; each of the
     * nine draws left the chain pending, the first of a frame after its
     * level was queued */
    assert_eq!(n.proofs - from.proofs, 2);
    assert_eq!(n.draws_proven - from.draws_proven, 9);
    assert_eq!((n.recorded - from.recorded, n.built - from.built, n.dropped - from.dropped), (3, 0, 2));
}

/// The done-when's third case. The queue refuses the levels a draw asks
/// for, and no frame that renders the texture is open: every level missing
/// is drawn with render kicks, before the kick of the draw that reads them,
/// and the chain is pending no more. First for a chain with no level built
/// (all four levels, from level 0), then for one built to level 1 by a
/// queue that still took chains (levels 2 to 4, from level 1). The kicks of
/// a chain all have the size of its first level drawn (one HWRT set a
/// chain): 8x8 from level 0, 4x4 from level 1, so no kick renders the 8x8
/// level again.
#[test]
fn levels_the_queue_refuses_are_drawn_with_render_kicks_from_the_highest_level_built() {
    let s = scene();
    let level0 = pending_chain(&s);
    with_queue(|q| q.refuses = true);
    sample(&s, s.overlay, s.t.tex, T);
    flush();
    assert!(chains().is_empty(), "{:?}", chains());
    assert_eq!(lazy_chain::pending(), 0);
    let reader = last_kick_of(OUT);
    let k = kicks_of(HALF);
    assert_eq!(k.len(), 4, "levels 1 to 4 are rendered: {:?} {:?}", kicks(), logs());
    assert!(k.iter().all(|k| k.fence > level0 && k.fence < reader), "after level 0, before the reader: {:?}", kicks());
    assert_eq!(kicks().len(), 6, "level 0, the four levels, the reader: {:?}", kicks());
    assert!(!logs().iter().any(|l| l.contains("stale")), "{:?}", logs());
    with_queue(|q| q.refuses = false);
    settle();

    let level0 = pending_chain(&s);
    sample(&s, s.overlay, s.t.tex, T);
    assert_eq!(chains().iter().map(|c| c.lv.clone()).collect::<Vec<_>>(), [part(&s, 0, 1)]);
    let levels = lazy_chain::levels_built();
    with_queue(|q| q.refuses = true);
    sample(&s, s.overlay, s.t.tex, HALF);
    flush();
    assert_eq!(chains().len(), 1, "nothing more is queued: {:?}", chains());
    assert_eq!(lazy_chain::pending(), 0);
    assert_eq!(lazy_chain::levels_built() - levels, 3, "levels 2, 3 and 4");
    let reader = last_kick_of(OUT);
    assert!(kicks_of(HALF).is_empty(), "level 1 is the queue's: {:?}", kicks());
    let k = kicks_of(QUARTER);
    assert_eq!(k.len(), 3, "levels 2 to 4 are rendered: {:?} {:?}", kicks(), logs());
    assert!(k.iter().all(|k| k.fence > level0 && k.fence < reader), "after level 0, before the reader: {:?}", kicks());
    assert_eq!(kicks().len(), 6, "level 0, the two readers, the three levels: {:?}", kicks());
    assert!(!logs().iter().any(|l| l.contains("stale")), "{:?}", logs());
}

/// The queue refuses the levels a draw asks for while a frame that renders
/// level 0 again is recorded and not submitted: render kicks would submit
/// that frame first, so the kicks out are waited for and every missing
/// level is filtered on the CPU, from the highest level built. Level 1 was
/// the queue's (the platform rasterises nothing: it stays what the storage
/// held), level 2 of a flat level 1 is that colour, and the second render's
/// kick goes out after.
#[test]
fn levels_the_queue_refuses_while_level_0_is_rendered_again_are_filtered_on_the_cpu() {
    let s = scene();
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
        /* level 1, which the queue will be asked for: another colour */
        glTexSubImage2D(
            GL_TEXTURE_2D,
            1,
            0,
            0,
            HALF as GLsizei,
            HALF as GLsizei,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            [0x20u8; (HALF * HALF * 4) as usize].as_ptr().cast(),
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    settle();
    let row = |level: usize| read_u16s(s.base + u64::from(s.offs[level]), ((T >> level) * 4 / 2) as usize);
    assert!(row(1).iter().all(|w| *w == 0x2020), "level 1 is what was uploaded");
    assert!(row(2).iter().all(|w| *w != 0x2020), "level 2 is not level 1's colour yet");
    let level0 = pending_chain(&s);
    sample(&s, s.overlay, s.t.tex, T);
    assert_eq!(chains().iter().map(|c| c.lv.clone()).collect::<Vec<_>>(), [part(&s, 0, 1)]);
    render(&s, s.t);
    assert_eq!(kicks_of(T).len(), 1, "the second render is not submitted: {:?}", kicks());
    assert!(fences().0 >= level0);
    with_queue(|q| q.refuses = true);
    sample(&s, s.overlay, s.t.tex, HALF);
    assert_eq!(chains().len(), 1, "{:?}", chains());
    assert_eq!(lazy_chain::pending(), 0);
    assert!(kicks_of(QUARTER).is_empty() && kicks_of(HALF).is_empty(), "no level is rendered: {:?}", kicks());
    for level in 2..=4 {
        assert!(row(level).iter().all(|w| *w == 0x2020), "level {level} is filtered from level 1: {:?}", logs());
    }
    assert!(row(1).iter().all(|w| *w == 0x2020), "level 1 is left alone");
    assert!(!logs().iter().any(|l| l.contains("stale")), "{:?}", logs());
    flush();
    assert_eq!(kicks_of(T).len(), 2, "the second render went out after: {:?}", kicks());
}

/// glmark2's blur text is one the converter expresses with the option:
/// `abs` keeps its width and the division by `abs(1.0 - TiltShift)` is a
/// scale, so the bound sees through both. The five draws' levels, asked
/// directly, and the rho of the widest one.
#[test]
fn glmark2s_blur_text_is_expressed_and_bounded() {
    use yakogl::pvr::lod_bound::{bound_highest_level, LodBound, LodState, MinFilter};
    use yakogl::pvr::mag_proof as mp;
    let bound = |fs: &str, sampler: &str, viewport: (u32, u32), texture: (u32, u32)| {
        let program = lazy_chain::convert(VS_QUAD.as_bytes(), fs.as_bytes()).expect("the program is expressed");
        let vec2 = |x: f64, y: f64| mp::UniformValue::Vec(vec![x, y]);
        let state = mp::DrawState {
            viewport: mp::Viewport { width: viewport.0, height: viewport.1 },
            attributes: [("position".to_string(), mp::AttribSource::Range { min: vec![-1.0; 4], max: vec![1.0; 4] })]
                .into_iter()
                .collect(),
            uniforms: [
                ("uvScale".to_string(), vec2(1.0, 1.0)),
                ("uvOffset".to_string(), vec2(0.0, 0.0)),
                ("opacity".to_string(), mp::UniformValue::Vec(vec![0.6])),
            ]
            .into_iter()
            .collect(),
            texture: mp::TextureSize { width: texture.0, height: texture.1 },
        };
        bound_highest_level(&program, sampler, &state, &LodState::es2(MinFilter::LinearMipmapLinear))
    };
    let (cw, ch) = (CANVAS.0 as f32, CANVAS.1 as f32);
    let levels = [
        bound(&fs_blur(2, 4.0, Dir::H, 1.0 / cw, 0.0), "Texture0", BLOOM, CANVAS),
        bound(&fs_blur(2, 4.0, Dir::V, 1.0 / 256.0, 0.0), "Texture0", BLOOM, BLOOM),
        bound(FS_OVERLAY, "tDiffuse", CANVAS, BLOOM),
        bound(&fs_blur(4, 2.7, Dir::H, 1.0 / cw, 0.5), "Texture0", CANVAS, CANVAS),
        bound(&fs_blur(4, 2.7, Dir::V, 1.0 / ch, 0.5), "Texture0", CANVAS, CANVAS),
    ];
    assert_eq!(levels.iter().map(LodBound::level).collect::<Vec<_>>(), [Some(2), Some(1), Some(0), Some(1), Some(1)]);
    let LodBound::Highest { rho_bound, .. } = levels[0] else { unreachable!() };
    assert!((rho_bound - 800.0 / 256.0).abs() < 1e-3, "{rho_bound}");
    /* refract's look-up: nothing bounds it */
    assert_eq!(bound(FS_REFRACT, "NormalMap", CANVAS, REFRACT).level(), None);
}

/// The `log2` a build without `std` uses is never below the library's and
/// within 2^-38 of it, over many magnitudes and near every power of two;
/// its special values are the library's.
#[test]
fn the_no_std_log2_is_never_below_the_librarys() {
    use yakogl::pvr::lod_bound::log2_upper;
    let mut x = 1.0e-300f64;
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    while x < 1.0e300 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let jitter = 1.0 + (seed >> 11) as f64 / (1u64 << 53) as f64;
        for v in [x, x * jitter, f64::from_bits(x.to_bits() - 1), f64::from_bits(x.to_bits() + 1)] {
            let (mine, lib) = (log2_upper(v), v.log2());
            assert!(mine >= lib && mine - lib <= 4.0e-12, "log2({v:e}): {mine} against {lib}");
        }
        x *= 2.0f64.powf(0.37);
    }
    for k in -1074..1024 {
        /* the subnormal powers of two by their bits */
        let v = if k < -1022 { f64::from_bits(1 << (k + 1074)) } else { 2.0f64.powi(k) };
        let (mine, lib) = (log2_upper(v), v.log2());
        assert!(mine >= lib && mine - lib <= 4.0e-12, "log2(2^{k}): {mine} against {lib}");
    }
    assert_eq!(log2_upper(0.0), f64::NEG_INFINITY);
    assert_eq!(log2_upper(f64::INFINITY), f64::INFINITY);
    assert!(log2_upper(-1.0).is_nan() && log2_upper(f64::NAN).is_nan());
}

}

/* ---- the CPU time a frame ---------------------------------------------------------- */

/// What a steady terrain frame costs on this host, in each row: printed,
/// nothing asserted (`cargo test -- --nocapture the_cpu_time`). The frame
/// is the rig's (3 vertices a pass, a platform that records), so the
/// difference between the rows is what the options' per-draw work adds.
#[test]
fn the_cpu_time_of_a_steady_terrain_frame_is_printed() {
    let s = scene();
    let t = terrain(&s);
    for _ in 0..8 {
        settle();
        terrain_frame(&s, &t);
    }
    #[cfg(feature = "pvr-lazy-chain")]
    let proofs = lazy_chain::counters().proofs;
    let mut ns = Vec::new();
    for _ in 0..400 {
        settle();
        let at = std::time::Instant::now();
        terrain_frame(&s, &t);
        ns.push(at.elapsed().as_nanos() as u64);
    }
    ns.sort_unstable();
    println!(
        "steady terrain frame on the host rig: median {} ns, fastest {} ns, of {}",
        ns[ns.len() / 2],
        ns[0],
        ns.len()
    );
    #[cfg(feature = "pvr-lazy-chain")]
    {
        assert_eq!(lazy_chain::counters().proofs, proofs, "no proof or bound runs in a steady frame");
        /* one draw of a pending texture asked about for the first time (a
         * viewport no draw had) against the same draw repeated: magnified
         * (the proof alone answers), then minified (with the option the
         * bound runs too, and the draws queue levels; without it the first
         * queues the chain) */
        for (what, viewports) in [("magnified", 20..60), ("minified", 2..16)] {
            let (mut first, mut again) = (Vec::new(), Vec::new());
            let before = lazy_chain::counters().proofs;
            for viewport in viewports.clone() {
                settle();
                render(&s, s.t);
                generate_mipmap(s.t.tex);
                for ns in [&mut first, &mut again] {
                    let at = std::time::Instant::now();
                    sample(&s, s.overlay, s.t.tex, viewport);
                    ns.push(at.elapsed().as_nanos() as u64);
                }
            }
            assert_eq!(lazy_chain::counters().proofs - before, viewports.len() as u32, "one proof a new draw");
            first.sort_unstable();
            again.sort_unstable();
            println!(
                "a {what} draw of a pending texture: median {} ns when first asked about, {} ns when it repeats",
                first[first.len() / 2],
                again[again.len() / 2]
            );
        }
    }
}
