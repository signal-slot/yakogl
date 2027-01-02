// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A stand-in OSAL for the GC7000 back end with two copies of every
//! allocation, as a non-coherent CPU cache gives: the CPU view, which
//! `OsalGpuMem::cpu` points at, and the device view, which is all the GPU
//! sees. `cache_flush` copies CPU to device, `cache_invd` copies device to
//! CPU, and nothing else moves a byte between them, so a missing flush leaves
//! the device with old texels and a missing invalidate leaves the CPU with
//! them. A kick's stream is read from the device view.
//!
//! Both copy exactly the bytes asked for, not whole cache lines: a range that
//! is short by less than a line is seen.
//!
//! A test file takes it with `#[path = "common/two_copy_gc.rs"] mod
//! two_copy_gc;` under a `#![cfg]` of at least `host-test`, `gpu-vivante` and
//! `shaderc-online`, and runs each case in [`on_gc7000`].

/* each test file uses part of the platform */
#![allow(dead_code)]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

struct Alloc {
    cpu: Box<[u64]>,
    dev: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the cases: the OSAL pointer, the back end and `g_backend` are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

impl Platform {
    /// The allocation holding GPU address `gpu` and the offset of `gpu` in it,
    /// when `n` bytes from there stay inside.
    fn at_gpu(&self, gpu: u64, n: usize) -> Option<(u64, usize)> {
        let (&base, a) = self.allocs.range(..=gpu).next_back()?;
        let off = (gpu - base) as usize;
        (off.checked_add(n)? <= a.size).then_some((base, off))
    }

    /// Move `n` bytes at CPU address `cpu` from one view to the other.
    fn cache(&mut self, what: &str, cpu: *mut c_void, n: usize, to_device: bool) {
        let at = cpu as usize;
        let found = self.allocs.values_mut().find_map(|a| {
            let off = at.checked_sub(a.cpu.as_ptr() as usize)?;
            (off < a.size).then_some((a, off))
        });
        let Some((a, off)) = found.filter(|(a, off)| off + n <= a.size) else {
            self.faults.push(format!("{what} of {n} bytes that are not inside one allocation"));
            return;
        };
        let (c, d) = (a.cpu.as_mut_ptr() as *mut u8, a.dev.as_mut_ptr() as *mut u8);
        let (from, to) = if to_device { (c, d) } else { (d, c) };
        // SAFETY: `off + n` is inside both boxes (checked above), which are two allocations.
        unsafe { core::ptr::copy_nonoverlapping(from.add(off), to.add(off), n) };
    }
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut cpu = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let dev = cpu.clone();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let ptr = cpu.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu: ptr, gpu, phys: gpu, size, impl_: ptr } };
        p.allocs.insert(gpu, Alloc { cpu, dev, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| match p.allocs.remove(&m.gpu) {
        /* leaked, not freed: a stale CPU pointer stays readable */
        Some(a) => {
            core::mem::forget(a.cpu);
        }
        None if m.impl_.is_null() => {}
        None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache_flush(cpu: *mut c_void, n: usize) {
    with_platform(|p| p.cache("cache_flush", cpu, n, true));
}

unsafe extern "C" fn p_cache_invd(cpu: *mut c_void, n: usize) {
    with_platform(|p| p.cache("cache_invd", cpu, n, false));
}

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
        let stream = p.at_gpu(k.stream_gpu, k.stream_bytes as usize);
        /* the device's copy of the stream starts with a command, not with the
         * zero of memory nobody flushed */
        let first = stream.map(|(base, off)| p.allocs[&base].dev[off / 8]);
        if first.is_none_or(|w| w == 0) {
            p.faults.push(format!("the device sees no stream at 0x{:x}", k.stream_gpu));
            return -22;
        }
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
    cache_flush: Some(p_cache_flush),
    cache_invd: Some(p_cache_invd),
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

/// A resource of `bytes` bytes in a heap of its own, above the back end's.
pub fn alloc(bytes: usize) -> OsalGpuMem {
    let mut m = OsalGpuMem::ZERO;
    // SAFETY: a writable descriptor.
    let r = unsafe { p_gpu_alloc(0xc000_0000, bytes, 0, &mut m) };
    assert_eq!(r, 0, "a resource's allocation");
    m
}

/// GPU addresses of the live allocations, with their sizes.
pub fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// `n` bytes at `gpu` as the GPU sees them.
pub fn device(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, off) = p.at_gpu(gpu, n).unwrap_or_else(|| panic!("no allocation holds 0x{gpu:x}+{n}"));
        // SAFETY: inside the device copy (`at_gpu` checked).
        unsafe { core::slice::from_raw_parts((p.allocs[&base].dev.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

/// The GPU writes `bytes` at `gpu`: the device view changes, the CPU view
/// does not until it is invalidated.
pub fn gpu_writes(gpu: u64, bytes: &[u8]) {
    with_platform(|p| {
        let (base, off) = p.at_gpu(gpu, bytes.len()).unwrap_or_else(|| panic!("no allocation holds 0x{gpu:x}"));
        let dev = p.allocs.get_mut(&base).unwrap().dev.as_mut_ptr() as *mut u8;
        // SAFETY: inside the device copy (`at_gpu` checked).
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), dev.add(off), bytes.len()) };
    });
}

/// Run `case` with the Vivante back end up on the two-copy OSAL and a fresh
/// 64x64 context.
pub fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the cases; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.cpu);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}
