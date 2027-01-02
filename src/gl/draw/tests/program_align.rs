// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! What `alloc_program` asks the allocator for, on every back end: plain
//! data, with an alignment on the Vivante back end alone
//! (tests/gc_program_align.rs has the draws that reach it there).

use super::*;
use crate::osal::{osal_set_ops, OsalOps, OSAL_MEM_ALIGN_SHIFT};

static ASKED: AtomicU32 = AtomicU32::new(u32::MAX);

unsafe extern "C" fn recording_alloc(_heap: u64, _size: usize, flags: u32, _out: *mut OsalGpuMem) -> i32 {
    ASKED.store(flags, Ordering::Relaxed);
    0
}

static RECORDING: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(recording_alloc),
    gpu_free: None,
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: None,
    cache_invd: None,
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

#[test]
fn only_the_vivante_back_end_asks_for_an_alignment_of_program_code() {
    /* the rig for its guard; its OSAL is put back before it goes */
    let _gl = Gl::new(16, 16);
    let mock = osal::ops().expect("the rig's OSAL");
    // SAFETY: the guard is held; both tables are statics.
    unsafe { osal_set_ops(&RECORDING) };
    let mut m = OsalGpuMem::ZERO;
    let rc = alloc_program(64, &mut m);
    // SAFETY: as above.
    unsafe { osal_set_ops(mock) };
    assert_eq!(rc, 0);
    let align = if cfg!(feature = "gpu-vivante") { 8 << OSAL_MEM_ALIGN_SHIFT } else { 0 };
    assert_eq!(ASKED.load(Ordering::Relaxed), OSAL_MEM_DATA | align);
}
