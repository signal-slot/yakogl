// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The memory descriptor both Mali OSALs' entries fill (ffi::rk3588's
//! `yd_t6_osal_*`, ffi::h618's `yd_h618_osal_*`).

use core::ffi::c_void;
use core::mem::size_of;

/// `struct osal_gpu_mem` (include/gles_osal.h), which this crate cannot
/// import from the library: the same fields at the same offsets.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct OsalGpuMem {
    pub cpu: *mut c_void,
    pub gpu: u64,
    pub phys: u64,
    pub size: usize,
    pub impl_: *mut c_void,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<OsalGpuMem>() == 40);
