// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The G31 mock OSAL of the GL path's host runs (tests/gl_tri.rs,
//! tests/gl_ref.rs, `pf_gltest --mock`): it answers as the Orange Pi Zero
//! 2W's panfrost does (GPU_ID 0x70930000, TILER_FEATURES 0x209, one core,
//! 512 threads, no THREAD_TLS_ALLOC; src/osal.rs) and keeps every buffer
//! and every kick, and logs as the panfrost OSAL does. No GPU runs the
//! kicks: a read-back reads what the CPU wrote. A kick whose job chains a
//! GPU could not run (src/jm_check.rs) is refused, and its frame is lost. A
//! `map_phys` window is the buffer that holds it, as the panfrost OSAL's.
//! Freed buffers are kept (their bytes are walked after a run), so a
//! process's memory only grows.

use std::ffi::c_void;
use std::sync::Mutex;

use crate::tri::HEAP_BYTES;
use yakogl::osal::mali::{
    OsalMaliGpu, OsalMaliJmHeap, OsalMaliJobKick, OsalMaliThreads, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_JM_HEAP,
    OSAL_QUERY_MALI_THREADS,
};
use yakogl::osal::{OsalGpuMem, OsalOps};

pub const GPU_ID: u32 = 0x7093_0000;
pub const TILER_FEATURES: u32 = 0x209;
pub const HEAP_GPU: u64 = 0x8000_0000;

/// What the mock keeps: each buffer (GPU VA, its memory, the flags) in
/// allocation order, and each kick.
pub struct Mock {
    next: u64,
    pub bufs: Vec<(u64, &'static mut [u8], u32)>,
    pub kicks: Vec<OsalMaliJobKick>,
    /// With [`install_with_display`]: each buffer shown (its GPU VA), and the
    /// kicks submitted by then.
    pub shown: Vec<(u64, usize)>,
    /// The bytes of the buffers not freed, and the most there were. A free
    /// counts at once: a real OSAL holds a buffer until its last kick is done.
    pub live: usize,
    /// The most [`Mock::live`] may be: an allocation past it is refused, as by
    /// a heap that is full. And how many were.
    pub heap: usize,
    pub refused: usize,
    /// So many kicks from here on are refused, as by a kernel that lost the
    /// GPU.
    pub lose: usize,
    /// `m_map_phys`'s windows, which are no memory of their own.
    windows: Vec<(u64, usize)>,
    pub peak: usize,
}

static MOCK: Mutex<Option<Mock>> = Mutex::new(None);

pub fn with<R>(f: impl FnOnce(&mut Mock) -> R) -> R {
    let mut g = MOCK.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(|| Mock {
        next: 0x1000_0000,
        bufs: Vec::new(),
        kicks: Vec::new(),
        shown: Vec::new(),
        live: 0,
        heap: usize::MAX,
        refused: 0,
        lose: 0,
        windows: Vec::new(),
        peak: 0,
    }))
}

unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    use yakogl::shaderc::online::store;
    let scratch: &'static mut [u8] = Box::leak(vec![0u8; crate::osal::SCRATCH_BYTES].into_boxed_slice());
    let keep: &'static mut [u64] = Box::leak(vec![0u64; store::KEEP_BYTES / 8].into_boxed_slice());
    // SAFETY: both are leaked; only the compiler touches them.
    unsafe {
        store::shc_online_lend_scratch(scratch.as_mut_ptr(), scratch.len());
        store::shc_online_lend_keep(keep.as_mut_ptr().cast(), store::KEEP_BYTES);
    }
    0
}

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    let len = size.next_multiple_of(4096);
    let full = with(|m| {
        let full = len > m.heap.saturating_sub(m.live);
        m.refused += usize::from(full);
        full
    });
    if full {
        return -12;
    }
    let words: &'static mut [u64] = Box::leak(vec![0u64; len / 8].into_boxed_slice());
    // SAFETY: the leaked words, viewed as bytes.
    let mem: &'static mut [u8] = unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), len) };
    let cpu = mem.as_mut_ptr();
    let gpu = with(|m| {
        let gpu = m.next;
        m.next += len as u64 + 0x1_0000;
        m.bufs.push((gpu, mem, flags));
        m.live += len;
        m.peak = m.peak.max(m.live);
        gpu
    });
    /* `impl_` is the OSAL's handle, never null for a live buffer (the GL
     * layer tells an allocated texture by it, framebuffer.rs
     * `attachment_storage`): the CPU address stands for it */
    // SAFETY: the caller's out-parameter.
    unsafe { *out = OsalGpuMem { cpu: cpu.cast(), gpu, phys: gpu, size: len, impl_: cpu.cast() } };
    0
}

/// A window onto a buffer the caller allocated (`phys` is its GPU address,
/// as `m_alloc` gives it), as the panfrost OSAL's `map_phys`: the same GPU
/// address and the buffer's own memory; no buffer of its own. A range no
/// buffer holds is refused.
unsafe extern "C" fn m_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let found = with(|m| {
        m.bufs.iter_mut().find_map(|(gpu, mem, _)| {
            let at = crate::osal::window_in(*gpu, mem.len() as u64, phys, size as u64)?;
            Some(mem[at as usize..].as_mut_ptr())
        })
    });
    let Some(cpu) = found else { return -22 };
    with(|m| m.windows.push((phys, size)));
    // SAFETY: the caller's out-parameter; the buffer is leaked, so the
    // window's memory outlives it.
    unsafe { *out = OsalGpuMem { cpu: cpu.cast(), gpu: phys, phys, size, impl_: cpu.cast() } };
    0
}

/// A freed buffer stays (its bytes are read after the run).
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's buffer.
    if let Some(m) = unsafe { mem.as_mut() } {
        with(|k| match k.windows.iter().position(|w| *w == (m.gpu, m.size)) {
            Some(i) => drop(k.windows.swap_remove(i)),
            None => k.live -= m.size,
        });
        *m = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    if len != std::mem::size_of::<OsalMaliJobKick>() {
        return -22;
    }
    // SAFETY: a kick of the size checked.
    let k = unsafe { *kick.cast::<OsalMaliJobKick>() };
    with(|m| {
        if m.lose > 0 {
            m.lose -= 1;
            return -5;
        }
        if let Err(why) = crate::jm_check::check(&k, &m.bufs) {
            eprintln!("mock_g31: kick {} refused: {why}", m.kicks.len() + 1);
            return -22;
        }
        m.kicks.push(k);
        let n = m.kicks.len();
        if crate::kick_dump::wanted(n as i64) {
            let mut mem = crate::jm_walk::Memory::new();
            for (gpu, bytes, _) in &m.bufs {
                mem.add(*gpu, bytes.to_vec());
            }
            crate::kick_dump::print(n as i64, &k, &mem);
        }
        n as i64
    })
}

unsafe extern "C" fn m_wait(_id: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn m_completed() -> i64 {
    with(|m| m.kicks.len() as i64)
}

unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    // SAFETY: each arm writes an out-parameter of the size checked.
    unsafe {
        match what {
            OSAL_QUERY_MALI_GPU if sz == std::mem::size_of::<OsalMaliGpu>() => {
                *out.cast::<OsalMaliGpu>() = OsalMaliGpu {
                    gpu_id: GPU_ID,
                    tiler_features: TILER_FEATURES,
                    cs_reg_count: 0,
                    unpreserved_cs_reg_count: 0,
                    core_features: 0,
                };
            }
            OSAL_QUERY_MALI_JM_HEAP if sz == std::mem::size_of::<OsalMaliJmHeap>() => {
                *out.cast::<OsalMaliJmHeap>() = OsalMaliJmHeap { gpu: HEAP_GPU, size: HEAP_BYTES };
            }
            OSAL_QUERY_MALI_THREADS if sz == std::mem::size_of::<OsalMaliThreads>() => {
                *out.cast::<OsalMaliThreads>() = OsalMaliThreads { max_threads: 512, tls_alloc: 0, shader_present: 1 };
            }
            _ => return -95,
        }
    }
    0
}

pub static OPS: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: Some(m_map_phys),
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    log: crate::osal::LOG,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// A display that takes a buffer in a vertical blanking, as the Orange Pi Zero
/// 2W's board layer does: the call returns with the buffer on the screen.
unsafe extern "C" fn m_present(mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    // SAFETY: the library's buffer.
    let gpu = unsafe { (*mem).gpu };
    with(|m| {
        let n = m.kicks.len();
        m.shown.push((gpu, n));
    });
    0
}

static OPS_WITH_DISPLAY: OsalOps = OsalOps { present: Some(m_present), ..OPS };

/// [`install`] with a display, so that EGL double-buffers its windows.
pub fn install_with_display() {
    // SAFETY: as in `install`.
    unsafe { yakogl::osal::osal_set_ops(&OPS_WITH_DISPLAY) };
}

/// The mock installed as the library's OSAL.
pub fn install() {
    // SAFETY: OPS is a static.
    unsafe { yakogl::osal::osal_set_ops(&OPS) };
}
