// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGenerateMipmap's chain on the PowerVR transfer queue,
//! `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP` (the crate feature `pvr-tq-mipmap`
//! here and in yakogl-drivers; candidate 8, path A, of
//! docs/notes/am62p-slow-terrain.md and docs/notes/pvr-tq-mipmap.md), is on
//! by default on the AM62P's SoC and off elsewhere (no Cargo default
//! feature), and a build without it makes a chain with render kicks.
//!
//! Two contracts:
//!
//! - the build: the Kconfig entry is a bool inside `if YAKOGL_DRV_GPU_PVR`
//!   whose one default is `y if SOC_AM62P54_A53`; the two CMake lists and the C archive's turn
//!   that one symbol into the two crate features, and no manifest names the
//!   feature among its defaults. The driver's C file and the OSAL's two
//!   query cases are behind the symbol. (The Kconfig, the CMake lists and
//!   the manifests are compiled in with `include_str!`.)
//! - the behaviour, on the REAL PowerVR backend (`yakogl_backend_pvr`) over
//!   a platform written here, as tests/depth_resolve_pvr_backend.rs has it:
//!   GPU memory is host memory, the command generators are stand-ins, and
//!   the platform keeps a log of every submit, wait and query.
//!   * Without the feature (the first row below): a chain is one render
//!     kick a level above 0 and the platform is asked neither of the two
//!     transfer queries, whatever it would answer.
//!   * With it (the second row): a platform that takes the chain gets one
//!     query for all levels behind the kick that rendered level 0 and no
//!     level kick; nothing is waited for at glGenerateMipmap; the next
//!     render kick, a finish and the free fence wait for the chain. A
//!     platform that refuses the chain, or has no such query, gets the
//!     render kicks of the build without the feature. A chain that does
//!     not complete is said once and ends the transfer path.
//!
//! HOST-ONLY: what the GPU writes into the levels is not seen here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_tq_mipmap
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap --test pvr_tq_mipmap
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap

#![cfg(all(
    feature = "host-test",
    feature = "gpu-powervr",
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
/* the stand-ins take the C generators' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::render::{PvrRenderKick, PvrRenderStatic};
#[cfg(feature = "pvr-tq-mipmap")]
use yakogl::osal::OsalPvrTqLevel;
use yakogl::osal::{
    osal_set_ops, OsalGpuMem, OsalOps, OsalPvrTqChain, OsalPvrTqWait, OSAL_QUERY_PVR_TQ_CHAIN, OSAL_QUERY_PVR_TQ_WAIT,
    OSAL_QUERY_RENDER_STATIC,
};
use yakogl::pvr::backend::*;
use yakogl::pvr::ffi::*;

/* ---- the build ---------------------------------------------------------------- */

const KCONFIG: &str = include_str!("../driver/zephyr/Kconfig");
const DRIVER_CMAKE: &str = include_str!("../driver/zephyr/CMakeLists.txt");
const LIB_CMAKE: &str = include_str!("../zephyr/CMakeLists.txt");
const CAPI_CMAKE: &str = include_str!("../capi/yakogl_capi.cmake");
const DRIVER_CARGO: &str = include_str!("../driver/rust/Cargo.toml");
const ROOT_CARGO: &str = include_str!("../Cargo.toml");
const CAPI_CARGO: &str = include_str!("../capi/Cargo.toml");
const PVR_CARGO: &str = include_str!("../src/pvr/Cargo.toml");
const DRIVER_C: &str = include_str!("../driver/src/pvr_tq_mip.c");
const OSAL_C: &str = include_str!("../src/osal/zephyr.c");
const OSAL_H: &str = include_str!("../src/osal/osal_internal.h");

const SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_TQ_MIPMAP";
const FEATURE: &str = "pvr-tq-mipmap";
const CMAKE_VAR: &str = "YAKOGL_PVR_TQ_MIPMAP";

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
fn the_knob_is_a_bool_on_by_default_on_the_am62p_with_the_powervr_driver() {
    let e = entry(SYMBOL);
    assert!(e.iter().any(|l| l.trim().starts_with("bool ")), "{SYMBOL} is a bool: {e:?}");
    assert_eq!(attrs(&e, "default "), ["y if SOC_AM62P54_A53"], "{SYMBOL} is on by default on the AM62P only");
    assert!(attrs(&e, "select ").is_empty() && attrs(&e, "imply ").is_empty(), "{e:?}");
    assert_eq!(open_ifs(SYMBOL), ["YAKOGL_DRV_GPU_PVR"], "{SYMBOL} is visible only with the PowerVR driver");
    // Nothing else in the Kconfig turns it on.
    for l in KCONFIG.lines().map(str::trim) {
        let sets = l.starts_with("select ") || l.starts_with("imply ") || l.starts_with("default y");
        assert!(!(sets && l.contains(SYMBOL)), "`{l}` sets {SYMBOL}");
    }
}

#[test]
fn one_symbol_becomes_the_two_crate_features_and_no_manifest_has_them_on() {
    // the driver crate's feature
    assert_eq!(
        cmake_if(DRIVER_CMAKE, "driver/zephyr/CMakeLists.txt", &format!("CONFIG_{SYMBOL}")),
        [format!("list(APPEND _yd_features {FEATURE})")]
    );
    // the library's: the image's CMake sets the variable from the same
    // symbol, and the C archive's CMake turns the variable into the feature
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
        // nothing but those blocks names the feature or sets the variable
        let named = text.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains(FEATURE)).count();
        assert!(named <= 1, "{file} names {FEATURE} in one place");
        assert!(!text.contains(&format!("set({CMAKE_VAR} ON)")) || file == "zephyr/CMakeLists.txt", "{file}");
    }
    // the manifests: the feature exists down the chain and is no default
    for (file, manifest, line) in [
        ("driver/rust/Cargo.toml", DRIVER_CARGO, format!("{FEATURE} = [\"pvr\"]")),
        ("Cargo.toml", ROOT_CARGO, format!("{FEATURE} = [\"yakogl-pvr?/{FEATURE}\"]")),
        ("capi/Cargo.toml", CAPI_CARGO, format!("{FEATURE} = [\"yakogl/{FEATURE}\"]")),
        ("src/pvr/Cargo.toml", PVR_CARGO, format!("{FEATURE} = []")),
    ] {
        assert!(manifest.lines().any(|l| l.trim() == line), "{file} has no `{line}`");
        assert!(!default_features(manifest).contains(FEATURE), "{file}'s default features name {FEATURE}");
        // and no other feature of the manifest turns it on
        let users = manifest.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains(FEATURE)).count();
        assert_eq!(users, 1, "{file}: only its own line names {FEATURE}");
    }
}

#[test]
fn without_the_symbol_the_c_side_has_no_transfer_chain() {
    // The driver's file: nothing is defined before the symbol's #ifdef, and
    // the #ifdef runs to the file's end.
    let guard = format!("#ifdef CONFIG_{SYMBOL}\n");
    let at = DRIVER_C.find(&guard).expect("driver/src/pvr_tq_mip.c is behind the symbol");
    let before: Vec<&str> =
        DRIVER_C[..at].lines().filter(|l| !l.is_empty() && !l.starts_with(['/', ' ', '#'])).collect();
    assert!(before.is_empty(), "code before the guard: {before:?}");
    assert!(DRIVER_C.trim_end().ends_with(&format!("#endif /* CONFIG_{SYMBOL} */")));
    // Inside it nothing opens a nested block: no `#else` and no second branch leaves the guard early.
    let inside = &DRIVER_C[at + guard.len()..];
    assert_eq!((inside.matches("\n#if").count(), inside.matches("\n#endif").count()), (0, 1), "the guard's nesting");
    assert!(!inside.contains("\n#else") && !inside.contains("\n#elif"));
    // The OSAL: the two query cases sit between the symbol's #ifdef and its
    // #endif, and their numbers are the library's.
    let z = &OSAL_C[OSAL_C.find("static int z_query(").expect("a query op")..];
    let z = &z[..z.find("\n}\n").expect("the function's end")];
    let open = z.find(&guard).expect("z_query's transfer cases are behind the symbol");
    let close = open + z[open..].find("#endif").expect("the guard's end");
    for id in ["OSAL_QUERY_PVR_TQ_CHAIN", "OSAL_QUERY_PVR_TQ_WAIT"] {
        assert_eq!(z.matches(id).count(), 1, "z_query names {id} once");
        let pos = z.find(id).unwrap();
        assert!(open < pos && pos < close, "{id} is inside the guard");
    }
    for line in [
        format!("#define OSAL_QUERY_PVR_TQ_CHAIN {OSAL_QUERY_PVR_TQ_CHAIN}u\n"),
        format!("#define OSAL_QUERY_PVR_TQ_WAIT {OSAL_QUERY_PVR_TQ_WAIT}u\n"),
    ] {
        assert!(OSAL_H.contains(&line), "osal_internal.h has {line:?}");
    }
    // No other query of the header has either number.
    for n in [OSAL_QUERY_PVR_TQ_CHAIN, OSAL_QUERY_PVR_TQ_WAIT] {
        let same = OSAL_H
            .lines()
            .filter(|l| l.starts_with("#define OSAL_QUERY_") && l.split_whitespace().nth(2) == Some(&format!("{n}u")))
            .count();
        assert_eq!(same, 1, "query number {n} is used once");
    }
}

/* ---- the platform ------------------------------------------------------------ */

/* The PowerVR's heap layout (src/pvr/backend.rs, HEAP_*_BASE): init refuses
 * a platform that answers another. */
const HEAP_GENERAL_BASE: u64 = 0x80_0000_0000;
const HEAP_PDS_BASE: u64 = 0xDA_0000_0000;
const HEAP_USC_BASE: u64 = 0xE0_0000_0000;
const HEAPS: [u64; 3] = [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE];

/// Linux's numbers, the host build's (src/core/util.rs).
const EAGAIN: i32 = 11;
const EBUSY: i32 = 16;
const ENOTSUP: i32 = 95;
const ETIMEDOUT: i32 = 110;

struct Alloc {
    /// u64 backing: every u32 view of it is aligned.
    _mem: Box<[u64]>,
}

/// What the platform was asked, in order.
#[derive(Clone, Debug, PartialEq)]
enum Ev {
    /// A render kick, with the fence it got.
    Submit(i64),
    /// A wait for a render fence.
    Wait(i64),
    /// OSAL_QUERY_PVR_TQ_CHAIN, as asked, and the answer.
    Chain(Box<OsalPvrTqChain>, i32),
    /// OSAL_QUERY_PVR_TQ_WAIT: the fence, the timeout, and the answer.
    TqWait(u32, u32, i32),
}

/// How the platform answers the two transfer queries.
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(not(feature = "pvr-tq-mipmap"), allow(dead_code))] // every answer is built, whoever asks
enum Tq {
    /// As an OSAL built without the option: -ENOTSUP.
    #[default]
    None,
    /// The chain is taken; its blits complete when they are waited for.
    Takes,
    /// The chain is refused (no room yet).
    Refuses,
    /// The chain is taken and never completes.
    Hangs,
}

#[derive(Default)]
struct Platform {
    bump: [u64; 3],
    allocs: BTreeMap<u64, Alloc>,
    /// Submits so far: the last fence.
    fence: i64,
    tq: Tq,
    /// The transfer context's last fence handed out, and the last reached.
    tq_seq: u32,
    tq_done: u32,
    events: Vec<Ev>,
    log: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let Some(h) = HEAPS.iter().position(|&b| b == heap_base) else { return -22 };
    with_platform(|p| {
        if size == 0 || size > 1 << 30 {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = heap_base + 0x1000 + p.bump[h];
        p.bump[h] += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { _mem: mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| p.allocs.remove(&m.gpu));
    }
    0
}

unsafe extern "C" fn p_gpu_write(mem: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if m.cpu.is_null() || off.checked_add(n).is_none_or(|e| e > m.size) {
        return -22;
    }
    // SAFETY: inside the allocation (checked above).
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, (m.cpu as *mut u8).add(off), n) };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<PvrRenderKick>() {
        return -22;
    }
    with_platform(|p| {
        p.fence += 1;
        p.events.push(Ev::Submit(p.fence));
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| p.events.push(Ev::Wait(fence)));
    0
}

/// Every render kick completes at once, as on src/osal/linux.c.
unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    match what {
        OSAL_QUERY_RENDER_STATIC if out_sz == size_of::<PvrRenderStatic>() => {
            let st = PvrRenderStatic {
                eot_doutu_src0: 0x1234,
                event_pixel_pds_info: 0x55,
                eot_doutu_src0_n: [0, 0x1001, 0x1002, 0x1003, 0x1004],
                event_pixel_pds_info_n: [0, 0x61, 0x62, 0x63, 0x64],
                eot_doutu_src0_tb_n: [0, 0x2001, 0x2002, 0x2003, 0x2004],
                event_pixel_pds_info_tb_n: [0, 0x71, 0x72, 0x73, 0x74],
                eot_doutu_src0_tb4_k: [0, 0x2004, 0x3002, 0x3003],
                tile_buffer_gpu: [
                    HEAP_GENERAL_BASE + 0x3E00_0000,
                    HEAP_GENERAL_BASE + 0x3E00_8000,
                    HEAP_GENERAL_BASE + 0x3E01_0000,
                ],
                border_gpu: HEAP_GENERAL_BASE + 0x3F00_0000,
                heap_base: HEAPS,
            };
            // SAFETY: the caller's buffer is a PvrRenderStatic (the size says so).
            unsafe { *(out as *mut PvrRenderStatic) = st };
            0
        }
        OSAL_QUERY_PVR_TQ_CHAIN if out_sz == size_of::<OsalPvrTqChain>() => {
            // SAFETY: the caller's buffer is an OsalPvrTqChain (the size says so).
            let c = unsafe { &mut *(out as *mut OsalPvrTqChain) };
            with_platform(|p| {
                let asked = *c;
                let rc = match p.tq {
                    Tq::None => -ENOTSUP,
                    Tq::Refuses => -EBUSY,
                    Tq::Takes | Tq::Hangs => {
                        p.tq_seq += c.levels - 1;
                        c.fence = p.tq_seq;
                        0
                    }
                };
                p.events.push(Ev::Chain(Box::new(asked), rc));
                rc
            })
        }
        OSAL_QUERY_PVR_TQ_WAIT if out_sz == size_of::<OsalPvrTqWait>() => {
            // SAFETY: the caller's buffer is an OsalPvrTqWait (the size says so).
            let w = unsafe { &mut *(out as *mut OsalPvrTqWait) };
            with_platform(|p| {
                let rc = if p.tq == Tq::None {
                    -ENOTSUP
                } else if p.tq_done >= w.fence {
                    0
                } else if w.timeout_us == 0 {
                    -EAGAIN
                } else if p.tq == Tq::Hangs {
                    -ETIMEDOUT
                } else {
                    p.tq_done = w.fence;
                    0
                };
                w.completed = p.tq_done;
                p.events.push(Ev::TqWait(w.fence, w.timeout_us, rc));
                rc
            })
        }
        _ => -22,
    }
}

/// The library logs every line as `log("%s", line)` (`osal::log_str`), so a
/// two-pointer function takes it; on x86-64 and AArch64 Linux a variadic call
/// passes those two arguments as a plain one does.
unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: the library passes a NUL-terminated line.
    let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
    with_platform(|p| p.log.push(s));
}

type LogFn = unsafe extern "C" fn(*const c_char, ...);

/// The platform's table (made once, at run time: the log hook is a cast).
fn osal() -> &'static OsalOps {
    // SAFETY: see p_log2: the library only ever calls it with ("%s", line).
    let log = unsafe { core::mem::transmute::<unsafe extern "C" fn(*const c_char, *const c_char), LogFn>(p_log2) };
    Box::leak(Box::new(OsalOps {
        init: None,
        shutdown: None,
        gpu_alloc: Some(p_gpu_alloc),
        gpu_free: Some(p_gpu_free),
        mmu_map: None,
        map_phys: None,
        gpu_write: Some(p_gpu_write),
        gpu_read: None,
        cache_flush: Some(p_cache),
        cache_invd: Some(p_cache),
        submit: Some(p_submit),
        wait: Some(p_wait),
        completed: Some(p_completed),
        reg_read: None,
        reg_write: None,
        query: Some(p_query),
        log: Some(log),
        wait_vblank: None,
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    }))
}

/* ---- the PowerVR's command generators (driver/src/pvr, C), stood in for -------
 * Each writes words of the count the backend expects and returns it; the
 * same stand-ins the backend's unit tests link (src/pvr/backend_tests.rs). */

const W_TERM: u32 = 0xE000_0000;

#[no_mangle]
unsafe extern "C" fn pvr_ppp_build_block(
    _input: *const c_void,
    _st: *const c_void,
    out: *mut u32,
    out_count: *mut u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: the backend's buffer holds a PPP block (12 words here).
    unsafe {
        for i in 0..12 {
            *out.add(i) = 0x5050_5000 | i as u32;
        }
        *out_count = 12;
    }
    12
}

#[no_mangle]
unsafe extern "C" fn pvr_ppp_build_terminate_block(
    w: u32,
    h: u32,
    out: *mut u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: room for the terminate block.
    unsafe { core::ptr::copy_nonoverlapping([0x7E7E_0000, w, h].as_ptr(), out, 3) };
    3
}

#[no_mangle]
unsafe extern "C" fn pvr_isp_build_scissor_word(
    xmin: u32,
    xmax: u32,
    ymin: u32,
    ymax: u32,
    out: *mut u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: room for the two scissor words.
    unsafe { core::ptr::copy_nonoverlapping([(xmin << 16) | xmax, (ymin << 16) | ymax].as_ptr(), out, 2) };
    2
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_ppp_state(dw: *mut u32, addr: u64, n: u32, _why: *mut PvrVdmFieldRefusal) -> i32 {
    // SAFETY: room for the words.
    unsafe { core::ptr::copy_nonoverlapping([0xA000_0000 | n, addr as u32].as_ptr(), dw, 2) };
    2
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_pds_state(
    dw: *mut u32,
    ps: *const PvrVdmPdsState,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: the backend's state.
    let ps = unsafe { *ps };
    // SAFETY: room for the words.
    unsafe { core::ptr::copy_nonoverlapping([0xB000_0000, ps.pds_data_offset, ps.pds_code_offset].as_ptr(), dw, 3) };
    3
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_vdm_state(
    dw: *mut u32,
    vs: *const PvrVdmVsState,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: the backend's state.
    let v = unsafe { *vs };
    let w = [0xB100_0000, v.vs_pds_data_offset, v.vs_pds_code_offset, v.vs_output_size_bytes, v.vs_input_size_bytes];
    // SAFETY: room for the words.
    unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), dw, 5) };
    5
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_index_list(
    dw: *mut u32,
    topology: u32,
    addr: u64,
    count: u32,
    why: *mut PvrVdmFieldRefusal,
) -> i32 {
    // SAFETY: as the instanced emitter.
    unsafe { pvr_vdm_emit_index_list_instanced(dw, topology, addr, count, 0, 2, why) }
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_index_list_instanced(
    dw: *mut u32,
    topology: u32,
    addr: u64,
    count: u32,
    instance_count: u32,
    _index_size: u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    let mut w = vec![0xC000_0000 | topology];
    if addr != 0 {
        w.push(addr as u32);
    }
    w.push(count);
    if instance_count > 1 {
        w.push(instance_count - 1);
    }
    // SAFETY: room for an index list (at most four words).
    unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), dw, w.len()) };
    w.len() as i32
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_terminate(dw: *mut u32) -> u32 {
    // SAFETY: room for one word.
    unsafe { *dw = W_TERM };
    1
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_kick_usc_program(
    fs_usc_exec_offset: u64,
    fs_temps: u32,
    _sample_rate: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderKickUscInfo,
) -> i32 {
    // SAFETY: the backend's buffers (8 data words, 1 code word) and record.
    unsafe {
        for i in 0..8 {
            *data_out.add(i) = 0x4B00_0000 | i as u32;
        }
        *data_out = fs_usc_exec_offset as u32;
        *code_out = fs_temps;
        *info = PvrPdsRenderKickUscInfo { data_size_dw: 8, code_size_dw: 1, doutu_offset: 0 };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_color_upload_program(
    color_buf_addr: u64,
    dma_dword_count: u32,
    _dest_offset: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderColorUploadInfo,
) -> i32 {
    // SAFETY: the backend's buffers and record.
    unsafe {
        core::ptr::copy_nonoverlapping([color_buf_addr as u32, dma_dword_count, 0].as_ptr(), data_out, 3);
        core::ptr::copy_nonoverlapping([0x0C0C_0000, 0].as_ptr(), code_out, 2);
        *info = PvrPdsRenderColorUploadInfo { data_size_dw: 3, code_size_dw: 2, temps_used: 1 };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_vertex_program_ids_base(
    _vs_usc_exec_offset: u64,
    _vs_temps: u32,
    streams: *const PvrPdsVertexStream,
    num_streams: u32,
    _has_slc_mcu_cache_controls: i32,
    _vertex_id_reg: u32,
    _instance_id_reg: u32,
    _instance_id_base: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderVertexInfo,
) -> i32 {
    let n = num_streams as usize;
    // SAFETY: the backend's streams, buffers (8 data words a stream, n + 2
    // code words) and record.
    unsafe {
        for i in 0..n {
            let s = *streams.add(i);
            let w = [s.address as u32, (s.address >> 32) as u32, s.stride, s.dma_size, s.dst_reg, s.per_instance, 0, 0];
            core::ptr::copy_nonoverlapping(w.as_ptr(), data_out.add(8 * i), 8);
        }
        for i in 0..n + 2 {
            *code_out.add(i) = 0x7C00_0000 | i as u32;
        }
        *info = PvrPdsRenderVertexInfo {
            data_size_dw: 8 * n as u32,
            code_size_dw: n as u32 + 2,
            temps_used: 1,
            ..Default::default()
        };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_coeff_program(
    _uses_w: i32,
    _uses_z: i32,
    _uses_pntc: i32,
    _varyings: *const c_void,
    num_varyings: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsCoeffInfo,
) -> i32 {
    let (nd, nc) = (2 * (num_varyings + 2) + 2, num_varyings + 2);
    // SAFETY: the backend's buffers and record.
    unsafe {
        for i in 0..nd as usize {
            *data_out.add(i) = 0xC0EF_0000 | i as u32;
        }
        for i in 0..nc as usize {
            *code_out.add(i) = 0xC0DE_0000 | i as u32;
        }
        *info = PvrPdsCoeffInfo { data_size_dw: nd, code_size_dw: nc, ..Default::default() };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_dma_program(
    kicks: *const PvrPdsDmaKick,
    num_kicks: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderColorUploadInfo,
) -> i32 {
    // SAFETY: the backend's kicks, buffers and record.
    unsafe {
        for i in 0..num_kicks as usize {
            let k = *kicks.add(i);
            core::ptr::copy_nonoverlapping(
                [k.address as u32, k.dwords, k.dest_offset].as_ptr(),
                data_out.add(3 * i),
                3,
            );
            *code_out.add(i) = 0xD0A0_0000 | i as u32;
        }
        *code_out.add(num_kicks as usize) = 0;
        *info = PvrPdsRenderColorUploadInfo { data_size_dw: 3 * num_kicks, code_size_dw: num_kicks + 1, temps_used: 1 };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_generate_pixel_event_tq(
    _doutu_src0: u64,
    emit_words: *const u32,
    _num_rt: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    data_size_dw: *mut u32,
    code_size_dw: *mut u32,
) -> i32 {
    // SAFETY: the backend's emit words, buffers and sizes.
    unsafe {
        core::ptr::copy_nonoverlapping([*emit_words, *emit_words.add(1), 0, 0].as_ptr(), data_out, 4);
        core::ptr::copy_nonoverlapping([0x0E0E_0000, 0].as_ptr(), code_out, 2);
        *data_size_dw = 4;
        *code_size_dw = 2;
    }
    0
}

/* ---- the context ------------------------------------------------------------- */

const CANVAS: (i32, i32) = (40, 30);
/// The texture: glmark2 terrain's size, whose chain is laid out as its
/// power-of-two extent (1024 x 1024 texels at level 0, 10 levels).
const TEX: (i32, i32) = (800, 600);

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

/// The one context and backend of the file, set up once; the tests take
/// turns. Each starts with every kick submitted and completed, no chain
/// pending, an empty log, and a platform that answers the transfer queries
/// as `tq` says.
fn rig(tq: Tq) -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_pvr;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            CTX = context::gl_context_create(CANVAS.0 as u32, CANVAS.1 as u32);
            assert!(!CTX.is_null(), "{:?}", logs());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with_platform(|p| {
        p.tq_done = p.tq_seq;
        p.tq = tq;
        p.events.clear();
        p.log.clear();
    });
    g
}

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn events() -> Vec<Ev> {
    with_platform(|p| p.events.clone())
}

/// Forget what was asked so far.
fn mark() {
    with_platform(|p| p.events.clear());
}

fn submits(ev: &[Ev]) -> Vec<i64> {
    ev.iter().filter_map(|e| if let Ev::Submit(f) = e { Some(*f) } else { None }).collect()
}

#[cfg(feature = "pvr-tq-mipmap")]
fn chains(ev: &[Ev]) -> Vec<(OsalPvrTqChain, i32)> {
    ev.iter().filter_map(|e| if let Ev::Chain(c, rc) = e { Some((**c, *rc)) } else { None }).collect()
}

fn transfer_queries(ev: &[Ev]) -> usize {
    ev.iter().filter(|e| matches!(e, Ev::Chain(..) | Ev::TqWait(..))).count()
}

fn chains_made() -> (u32, u32) {
    let (mut made, mut refused) = (0, 0);
    // SAFETY: two writable counters.
    unsafe { pvr_backend_mip_chains(&mut made, &mut refused) };
    (made, refused)
}

/// The levels of the chain GL defines for [`TEX`].
fn levels() -> usize {
    (TEX.0.max(TEX.1) as u32).ilog2() as usize + 1
}

/// An RGBA8 texture of [`TEX`] with its chain allocated, and a framebuffer
/// with its level 0 attached.
fn target() -> (GLuint, GLuint) {
    let (mut tex, mut fbo) = (0, 0);
    // SAFETY: room for one name each; a null image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, TEX.0, TEX.1, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        /* the first chain allocates the levels; whoever makes it, it is
         * done before the test's own chain is asked for */
        glGenerateMipmap(GL_TEXTURE_2D);
        glFinish();
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    (tex, fbo)
}

fn release(tex: GLuint, fbo: GLuint) {
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
        glFinish();
    }
}

/// Render level 0 (a clear of the whole texture, as terrain's noise pass
/// renders it), leaving the frame open, then ask for the chain as terrain
/// does: the texture bound, the framebuffer not. The platform's log starts
/// at the glGenerateMipmap.
fn render_then_chain(tex: GLuint, fbo: GLuint, shade: f32) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glViewport(0, 0, TEX.0, TEX.1);
        glClearColor(shade, 0.5, 0.25, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, tex);
        mark();
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
}

/// The next frame's first kick: a clear of the canvas, submitted.
fn next_kick() {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, CANVAS.0, CANVAS.1);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
}

/// A chain drawn with render kicks: the open frame that rendered level 0,
/// then one kick a level above 0, each the next fence, and nothing waited
/// for.
fn assert_render_kicks(ev: &[Ev], first: i64) {
    let kicks = submits(ev);
    let want: Vec<i64> = (first..first + levels() as i64).collect();
    assert_eq!(kicks, want, "level 0's frame and a kick a level above it: {ev:?}");
    assert!(!ev.iter().any(|e| matches!(e, Ev::Wait(_))), "nothing is waited for: {ev:?}");
}

/* ---- without the feature: the chain is today's -------------------------------- */

/// The default build asks the platform neither transfer query, even of a
/// platform that would take the chain, and draws a kick a level.
#[cfg(not(feature = "pvr-tq-mipmap"))]
#[test]
fn the_default_build_draws_a_kick_a_level_and_asks_no_transfer_query() {
    for tq in [Tq::Takes, Tq::None] {
        let _g = rig(tq);
        let (tex, fbo) = target();
        let (made, refused) = chains_made();
        let first = with_platform(|p| p.fence) + 1;
        render_then_chain(tex, fbo, 0.5);
        let ev = events();
        assert_render_kicks(&ev, first);
        assert_eq!(chains_made(), (made + 1, refused), "{:?}", logs());
        next_kick();
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert_eq!(transfer_queries(&events()), 0, "{:?}", events());
        assert_eq!(pvr_backend_free_fence(7), 7, "no frame open: a free waits for the last kick submitted");
        release(tex, fbo);
    }
}

/* ---- with the feature ----------------------------------------------------------- */

/// The chain of [`TEX`] as the backend lays it out (`mip_chain_layout`):
/// level l is max(1024 >> l, 1) texels a row by max(1024 >> l, 1) rows, each
/// level behind the one before, the GL extent in its top-left.
#[cfg(feature = "pvr-tq-mipmap")]
fn layout() -> Vec<OsalPvrTqLevel> {
    let mut off = 0;
    (0..levels() as u32)
        .map(|l| {
            let side = (1024u32 >> l).max(1);
            let lv = OsalPvrTqLevel {
                off,
                w: (TEX.0 as u32 >> l).max(1),
                h: (TEX.1 as u32 >> l).max(1),
                pitch: side,
                rows: side,
            };
            off += side * side * 4;
            lv
        })
        .collect()
}

/// A platform that takes the chain: one query for every level behind the
/// kick that rendered level 0, no level kick and no wait at
/// glGenerateMipmap; the next render kick goes out only after the chain.
#[cfg(feature = "pvr-tq-mipmap")]
#[test]
fn a_chain_goes_to_the_transfer_queue_behind_level_0s_kick_and_the_next_kick_waits_for_it() {
    let _g = rig(Tq::Takes);
    let (tex, fbo) = target();
    let (made, refused) = chains_made();
    let (first, fence_before) = with_platform(|p| (p.fence + 1, p.tq_seq));
    render_then_chain(tex, fbo, 0.5);
    let ev = events();
    // level 0's frame is the only kick
    assert_eq!(submits(&ev), [first], "{ev:?}");
    let asked = chains(&ev);
    assert_eq!(asked.len(), 1, "{ev:?}");
    let (c, rc) = asked[0];
    assert_eq!(rc, 0);
    assert_eq!((c.levels as usize, i64::from(c.after)), (levels(), first));
    assert_eq!(&c.lv[..levels()], &layout()[..]);
    assert!(c.lv[levels()..].iter().all(|l| *l == OsalPvrTqLevel::default()));
    assert!(c.base_gpu >= HEAP_GENERAL_BASE && c.base_gpu < HEAP_PDS_BASE);
    // the kick comes before the query, and nothing is waited for: no render
    // fence, and of the transfer queue at most a look
    assert_eq!(ev.iter().position(|e| matches!(e, Ev::Submit(_))), Some(0), "{ev:?}");
    assert!(!ev.iter().any(|e| matches!(e, Ev::Wait(_))), "{ev:?}");
    assert!(ev.iter().all(|e| !matches!(e, Ev::TqWait(_, us, _) if *us != 0)), "{ev:?}");
    assert_eq!(chains_made(), (made + 1, refused), "{:?}", logs());

    // The chain is part of kick `first`: memory freed now is held for the
    // next kick, and that kick is not out before the chain's fence.
    let fence = with_platform(|p| p.tq_seq);
    assert_eq!((fence - fence_before) as usize, levels() - 1, "a blit a level above 0");
    assert_eq!(pvr_backend_free_fence(first as u32), first as u32 + 1);
    mark();
    next_kick();
    let ev = events();
    let waited = ev.iter().position(|e| *e == Ev::TqWait(fence, 2_000_000, 0)).expect("the chain is waited for");
    let kicked = ev.iter().position(|e| *e == Ev::Submit(first + 1)).expect("the next kick");
    let after = ev.iter().position(|e| *e == Ev::Wait(first)).expect("the kick the chain runs after is waited for");
    assert!(after < waited && waited < kicked, "{ev:?}");
    assert_eq!(pvr_backend_free_fence(first as u32 + 1), first as u32 + 1, "the chain is done");
    release(tex, fbo);
}

/// A tall chain (32x64: level 5 is 1x2, one texel a row) goes as its levels
/// 1..=4, and the call waits for the kick and the chain: the GL core filters
/// the rest from level 4.
#[cfg(feature = "pvr-tq-mipmap")]
#[test]
fn a_tall_chain_goes_as_its_prefix_and_is_waited_for() {
    let _g = rig(Tq::Takes);
    let mut tex = 0;
    // SAFETY: room for one name; a null image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 32, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenerateMipmap(GL_TEXTURE_2D);
        glFinish();
    }
    next_kick();
    mark();
    let first = with_platform(|p| p.fence);
    // SAFETY: plain GL calls on the bound texture.
    unsafe {
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    let ev = events();
    let asked = chains(&ev);
    assert_eq!(asked.len(), 1, "{ev:?}");
    assert_eq!((asked[0].0.levels, asked[0].1), (5, 0), "{ev:?}");
    assert!(submits(&ev).is_empty(), "no level kick: {ev:?}");
    let fence = with_platform(|p| p.tq_seq);
    assert!(ev.contains(&Ev::TqWait(fence, 2_000_000, 0)), "after kick {first}, the chain is waited for: {ev:?}");
    // SAFETY: a name this test made.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, 0);
        glDeleteTextures(1, &tex);
        glFinish();
    }
}

/// With no kick after the chain, a finish waits for it, and so does the
/// GL core's hand-back before it touches the levels on the CPU.
#[cfg(feature = "pvr-tq-mipmap")]
#[test]
fn a_finish_and_a_cpu_read_of_the_levels_wait_for_the_chain() {
    let _g = rig(Tq::Takes);
    let (tex, fbo) = target();
    let first = with_platform(|p| p.fence) + 1;
    render_then_chain(tex, fbo, 0.25);
    let fence = with_platform(|p| p.tq_seq);
    mark();
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let ev = events();
    assert!(ev.contains(&Ev::Wait(first)) && ev.contains(&Ev::TqWait(fence, 2_000_000, 0)), "{ev:?}");
    assert!(submits(&ev).is_empty(), "{ev:?}");
    assert_eq!(pvr_backend_free_fence(first as u32), first as u32);

    // a second chain, then the levels handed back for a CPU write
    render_then_chain(tex, fbo, 0.75);
    let fence = with_platform(|p| p.tq_seq);
    assert_eq!(chains(&events()).len(), 1);
    mark();
    let px = [0u8; 4];
    // SAFETY: one RGBA texel for level 1.
    unsafe {
        glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    assert!(events().contains(&Ev::TqWait(fence, 2_000_000, 0)), "{:?}", events());
    release(tex, fbo);
}

/// A platform that refuses the chain, or has no such query (an OSAL built
/// without the option): the render kicks of the build without the feature.
#[cfg(feature = "pvr-tq-mipmap")]
#[test]
fn a_refused_chain_is_drawn_with_the_render_kicks_of_the_default_build() {
    for tq in [Tq::Refuses, Tq::None] {
        let _g = rig(tq);
        let (tex, fbo) = target();
        let (made, refused) = chains_made();
        let first = with_platform(|p| p.fence) + 1;
        render_then_chain(tex, fbo, 0.5);
        let ev = events();
        assert_render_kicks(&ev, first);
        let asked = chains(&ev);
        assert_eq!(asked.len(), 1, "{ev:?}");
        assert_ne!(asked[0].1, 0);
        // asked after level 0's frame went out, before the first level kick
        assert_eq!(ev.iter().position(|e| matches!(e, Ev::Chain(..))), Some(1), "{ev:?}");
        assert_eq!(chains_made(), (made + 1, refused), "{:?}", logs());
        mark();
        next_kick();
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert_eq!(transfer_queries(&events()), 0, "no chain is pending: {:?}", events());
        assert_eq!(pvr_backend_free_fence(7), 7);
        release(tex, fbo);
    }
}

/// A chain that does not complete is given up at the next kick, said once
/// and counted as a wait that timed out; later chains are render kicks and
/// the platform is not asked again. The backend keeps that for the life of
/// the process, so this runs in a process of its own
/// ([`a_chain_that_does_not_complete_ends_the_transfer_path`] starts it).
#[cfg(feature = "pvr-tq-mipmap")]
#[test]
#[ignore = "ends the process's transfer path: started by a_chain_that_does_not_complete_ends_the_transfer_path"]
fn alone_a_chain_that_does_not_complete() {
    let _g = rig(Tq::Takes);
    let (tex, fbo) = target();
    // This process has submitted no render kick before `target`'s chain: a
    // chain with no kick to run after is not the transfer queue's.
    assert!(chains(&events()).is_empty(), "{:?}", events());
    with_platform(|p| p.tq = Tq::Hangs);
    let first = with_platform(|p| p.fence) + 1;
    let timeouts = pvr_backend_wait_timeouts();
    render_then_chain(tex, fbo, 0.5);
    assert_eq!(chains(&events()).len(), 1);
    // the first chain the transfer queue takes is said (once a process)
    assert!(logs().iter().any(|l| l.contains("mipmap chains go to the transfer queue")), "{:?}", logs());
    let fence = with_platform(|p| p.tq_seq);
    mark();
    next_kick();
    let ev = events();
    assert!(ev.contains(&Ev::TqWait(fence, 2_000_000, -ETIMEDOUT)), "{ev:?}");
    assert_eq!(submits(&ev), [first + 1], "the kick still goes out: {ev:?}");
    assert_eq!(pvr_backend_wait_timeouts(), timeouts + 1);
    let said: Vec<String> = logs().into_iter().filter(|l| l.contains("did not complete")).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("chains are drawn with render kicks from here"), "{said:?}");

    // from here: render kicks, and no transfer query at all
    with_platform(|p| p.tq = Tq::Takes);
    let first = with_platform(|p| p.fence) + 1;
    render_then_chain(tex, fbo, 0.75);
    let ev = events();
    assert_render_kicks(&ev, first);
    assert_eq!(transfer_queries(&ev), 0, "{ev:?}");
    release(tex, fbo);
}

/// [`alone_a_chain_that_does_not_complete`] in a process of its own.
#[cfg(feature = "pvr-tq-mipmap")]
#[test]
fn a_chain_that_does_not_complete_ends_the_transfer_path() {
    let out = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--ignored", "--exact", "alone_a_chain_that_does_not_complete", "--test-threads=1"])
        .output()
        .expect("the test binary runs");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
}
