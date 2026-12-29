// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2018 Broadcom
// SPDX-FileCopyrightText: 2019 Collabora Ltd.
// SPDX-FileCopyrightText: 1999 Precision Insight, Inc.
// SPDX-FileCopyrightText: 2000 VA Linux Systems, Inc.
// Upstream: Mesa 26.2.1 include/drm-uapi/panfrost_drm.h (the structures, the
//    ioctl numbers and the constants this crate uses)
// Upstream: Mesa 26.2.1 include/drm-uapi/drm.h (the DRM core ioctls)
// Upstream-Copyright: Copyright © 2014-2018 Broadcom (panfrost_drm.h)
// Upstream-Copyright: Copyright © 2019 Collabora ltd. (panfrost_drm.h)
// Upstream-Copyright: Copyright 1999 Precision Insight, Inc., Cedar Park, Texas.
//    (drm.h)
// Upstream-Copyright: Copyright 2000 VA Linux Systems, Inc., Sunnyvale,
//    California. (drm.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The panfrost uAPI: the structures and ioctl numbers this crate uses.
//!
//! Each item names its line in Mesa 26.2.1's `panfrost_drm.h` (the header
//! third_party/mesa-26.2.1/include/drm-uapi/panfrost_drm.h vendors). The
//! sizes, the offsets, the ioctl numbers and the constants are pinned by the
//! tests below against what a C compiler gives for that header
//! (uapi_pins.c, uapi_pins.sh, uapi_pins.expected).
//!
//! Left out, because nothing here calls them: `PERFCNT_ENABLE`/`_DUMP`
//! (unstable, behind a module parameter, panfrost_drm.h:43-50),
//! `SET_LABEL_BO`, `JM_CTX_CREATE`/`_DESTROY`, `SYNC_BO`, `QUERY_BO_INFO`
//! and the core-dump records.
//!
//! The header is newer than Linux v6.18's: its `drm_panfrost_submit` has
//! `jm_ctx_handle` and `pad` (panfrost_drm.h:93-101), which v6.18 lacks, so
//! the SUBMIT ioctl number encodes 48 bytes where v6.18's encodes 40. The DRM
//! core takes the size from the caller's number, copies that many bytes in
//! and zero-fills or ignores the difference to the driver's size (Linux
//! v6.18 drivers/gpu/drm/drm_ioctl.c:854-892), and `jm_ctx_handle` 0 is "the
//! default context" (panfrost_drm.h:94-96): the 48-byte form submits on both.

/// `_IOC` for the DRM ioctls (`'d'`), as `asm-generic/ioctl.h` packs it:
/// direction in bits 31:30, size in 29:16, type in 15:8, number in 7:0.
const fn ioc(dir: u32, nr: u32, size: usize) -> u32 {
    assert!(size < (1 << 14));
    (dir << 30) | ((size as u32) << 16) | ((b'd' as u32) << 8) | nr
}
const IOC_WRITE: u32 = 1;
const IOC_READWRITE: u32 = 3;
const fn iowr<T>(nr: u32) -> u32 {
    ioc(IOC_READWRITE, nr, core::mem::size_of::<T>())
}
const fn iow<T>(nr: u32) -> u32 {
    ioc(IOC_WRITE, nr, core::mem::size_of::<T>())
}

/// drm.h:1297.
pub const DRM_COMMAND_BASE: u32 = 0x40;

// ---- DRM core (drm.h) ----

/// `struct drm_version` (drm.h:137).
#[repr(C)]
#[derive(Debug)]
pub struct DrmVersion {
    pub version_major: i32,
    pub version_minor: i32,
    pub version_patchlevel: i32,
    pub name_len: usize,
    pub name: *mut u8,
    pub date_len: usize,
    pub date: *mut u8,
    pub desc_len: usize,
    pub desc: *mut u8,
}

/// `struct drm_gem_close` (drm.h:599).
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmGemClose {
    pub handle: u32,
    pub pad: u32,
}

/// `struct drm_syncobj_create` (drm.h:894).
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmSyncobjCreate {
    pub handle: u32,
    pub flags: u32,
}

/// `struct drm_syncobj_destroy` (drm.h:900).
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmSyncobjDestroy {
    pub handle: u32,
    pub pad: u32,
}

/// drm.h:924-925.
pub const DRM_SYNCOBJ_WAIT_FLAGS_WAIT_ALL: u32 = 1 << 0;
pub const DRM_SYNCOBJ_WAIT_FLAGS_WAIT_FOR_SUBMIT: u32 = 1 << 1;

/// `struct drm_syncobj_wait` (drm.h:928). `timeout_nsec` is absolute
/// CLOCK_MONOTONIC.
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmSyncobjWait {
    pub handles: u64,
    pub timeout_nsec: i64,
    pub count_handles: u32,
    pub flags: u32,
    pub first_signaled: u32,
    pub pad: u32,
    pub deadline_nsec: u64,
}

/// drm.h:1041, 1063, 1219, 1220, 1223.
pub const DRM_IOCTL_VERSION: u32 = iowr::<DrmVersion>(0x00);
pub const DRM_IOCTL_GEM_CLOSE: u32 = iow::<DrmGemClose>(0x09);
pub const DRM_IOCTL_SYNCOBJ_CREATE: u32 = iowr::<DrmSyncobjCreate>(0xbf);
pub const DRM_IOCTL_SYNCOBJ_DESTROY: u32 = iowr::<DrmSyncobjDestroy>(0xc0);
pub const DRM_IOCTL_SYNCOBJ_WAIT: u32 = iowr::<DrmSyncobjWait>(0xc3);

// ---- panfrost (panfrost_drm.h) ----

/// The ioctl ids (panfrost_drm.h:15-28): the ones this crate calls.
pub const DRM_PANFROST_SUBMIT: u32 = 0x00;
pub const DRM_PANFROST_WAIT_BO: u32 = 0x01;
pub const DRM_PANFROST_CREATE_BO: u32 = 0x02;
pub const DRM_PANFROST_MMAP_BO: u32 = 0x03;
pub const DRM_PANFROST_GET_PARAM: u32 = 0x04;
pub const DRM_PANFROST_GET_BO_OFFSET: u32 = 0x05;
pub const DRM_PANFROST_MADVISE: u32 = 0x08;

/// `PANFROST_JD_REQ_*` (panfrost_drm.h:52-53): `FS` sends the chain to the
/// fragment job slot; without it the chain goes to the vertex/tiler slot.
pub const PANFROST_JD_REQ_FS: u32 = 1 << 0;
pub const PANFROST_JD_REQ_CYCLE_COUNT: u32 = 1 << 1;

/// `struct drm_panfrost_submit` (panfrost_drm.h:60). `jc` is the GPU address
/// of the first job descriptor; `bo_handles` points at `bo_handle_count`
/// u32 handles of the buffers the chain references.
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmPanfrostSubmit {
    pub jc: u64,
    pub in_syncs: u64,
    pub in_sync_count: u32,
    pub out_sync: u32,
    pub bo_handles: u64,
    pub bo_handle_count: u32,
    pub requirements: u32,
    pub jm_ctx_handle: u32,
    pub pad: u32,
}

/// `struct drm_panfrost_wait_bo` (panfrost_drm.h:112). `timeout_ns` is
/// absolute (panfrost_drm.h:122).
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmPanfrostWaitBo {
    pub handle: u32,
    pub pad: u32,
    pub timeout_ns: i64,
}

/// `PANFROST_BO_*` (panfrost_drm.h:127-132). `WB_MMAP` cannot be combined
/// with `HEAP`.
pub const PANFROST_BO_NOEXEC: u32 = 1;
pub const PANFROST_BO_HEAP: u32 = 2;
pub const PANFROST_BO_WB_MMAP: u32 = 4;

/// `struct drm_panfrost_create_bo` (panfrost_drm.h:139). `offset` is
/// returned: the BO's GPU address in this file's address space, nonzero,
/// valid for the life of the handle (panfrost_drm.h:156-163).
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmPanfrostCreateBo {
    pub size: u32,
    pub flags: u32,
    pub handle: u32,
    pub pad: u32,
    pub offset: u64,
}

/// `struct drm_panfrost_mmap_bo` (panfrost_drm.h:178): returns the offset to
/// pass to mmap on the DRM fd.
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmPanfrostMmapBo {
    pub handle: u32,
    pub flags: u32,
    pub offset: u64,
}

/// `enum drm_panfrost_param` (panfrost_drm.h:193-239), by name, in the
/// header's order: entry `i` is parameter number `i`.
pub const PARAMS: [&str; 45] = [
    "GPU_PROD_ID",
    "GPU_REVISION",
    "SHADER_PRESENT",
    "TILER_PRESENT",
    "L2_PRESENT",
    "STACK_PRESENT",
    "AS_PRESENT",
    "JS_PRESENT",
    "L2_FEATURES",
    "CORE_FEATURES",
    "TILER_FEATURES",
    "MEM_FEATURES",
    "MMU_FEATURES",
    "THREAD_FEATURES",
    "MAX_THREADS",
    "THREAD_MAX_WORKGROUP_SZ",
    "THREAD_MAX_BARRIER_SZ",
    "COHERENCY_FEATURES",
    "TEXTURE_FEATURES0",
    "TEXTURE_FEATURES1",
    "TEXTURE_FEATURES2",
    "TEXTURE_FEATURES3",
    "JS_FEATURES0",
    "JS_FEATURES1",
    "JS_FEATURES2",
    "JS_FEATURES3",
    "JS_FEATURES4",
    "JS_FEATURES5",
    "JS_FEATURES6",
    "JS_FEATURES7",
    "JS_FEATURES8",
    "JS_FEATURES9",
    "JS_FEATURES10",
    "JS_FEATURES11",
    "JS_FEATURES12",
    "JS_FEATURES13",
    "JS_FEATURES14",
    "JS_FEATURES15",
    "NR_CORE_GROUPS",
    "THREAD_TLS_ALLOC",
    "AFBC_FEATURES",
    "SYSTEM_TIMESTAMP",
    "SYSTEM_TIMESTAMP_FREQUENCY",
    "ALLOWED_JM_CTX_PRIORITIES",
    "SELECTED_COHERENCY",
];

/// The parameter numbers the crate names (positions in [`PARAMS`]).
pub const DRM_PANFROST_PARAM_GPU_PROD_ID: u32 = 0;
pub const DRM_PANFROST_PARAM_GPU_REVISION: u32 = 1;
pub const DRM_PANFROST_PARAM_SHADER_PRESENT: u32 = 2;
pub const DRM_PANFROST_PARAM_CORE_FEATURES: u32 = 9;
pub const DRM_PANFROST_PARAM_TILER_FEATURES: u32 = 10;
pub const DRM_PANFROST_PARAM_MMU_FEATURES: u32 = 12;
pub const DRM_PANFROST_PARAM_MAX_THREADS: u32 = 14;
pub const DRM_PANFROST_PARAM_THREAD_TLS_ALLOC: u32 = 39;
pub const DRM_PANFROST_PARAM_SELECTED_COHERENCY: u32 = 44;

/// `enum drm_panfrost_gpu_coherency` (panfrost_drm.h:241-245).
pub const DRM_PANFROST_GPU_COHERENCY_ACE_LITE: u64 = 0;
pub const DRM_PANFROST_GPU_COHERENCY_ACE: u64 = 1;
pub const DRM_PANFROST_GPU_COHERENCY_NONE: u64 = 31;

/// `struct drm_panfrost_get_param` (panfrost_drm.h:247).
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmPanfrostGetParam {
    pub param: u32,
    pub pad: u32,
    pub value: u64,
}

/// `struct drm_panfrost_get_bo_offset` (panfrost_drm.h:258): the same
/// address CREATE_BO returned on this fd (panfrost_drm.h:253-257).
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmPanfrostGetBoOffset {
    pub handle: u32,
    pub pad: u32,
    pub offset: u64,
}

/// `PANFROST_MADV_*` (panfrost_drm.h:288-289).
pub const PANFROST_MADV_WILLNEED: u32 = 0;
pub const PANFROST_MADV_DONTNEED: u32 = 1;

/// `struct drm_panfrost_madvise` (panfrost_drm.h:291). `retained` is out:
/// whether the backing pages still exist.
#[repr(C)]
#[derive(Debug, Default)]
pub struct DrmPanfrostMadvise {
    pub handle: u32,
    pub madv: u32,
    pub retained: u32,
}

/// `DRM_IOCTL_PANFROST_*` (panfrost_drm.h:30-36): SUBMIT and WAIT_BO are
/// `DRM_IOW`, the rest `DRM_IOWR`.
pub const DRM_IOCTL_PANFROST_SUBMIT: u32 = iow::<DrmPanfrostSubmit>(DRM_COMMAND_BASE + DRM_PANFROST_SUBMIT);
pub const DRM_IOCTL_PANFROST_WAIT_BO: u32 = iow::<DrmPanfrostWaitBo>(DRM_COMMAND_BASE + DRM_PANFROST_WAIT_BO);
pub const DRM_IOCTL_PANFROST_CREATE_BO: u32 = iowr::<DrmPanfrostCreateBo>(DRM_COMMAND_BASE + DRM_PANFROST_CREATE_BO);
pub const DRM_IOCTL_PANFROST_MMAP_BO: u32 = iowr::<DrmPanfrostMmapBo>(DRM_COMMAND_BASE + DRM_PANFROST_MMAP_BO);
pub const DRM_IOCTL_PANFROST_GET_PARAM: u32 = iowr::<DrmPanfrostGetParam>(DRM_COMMAND_BASE + DRM_PANFROST_GET_PARAM);
pub const DRM_IOCTL_PANFROST_GET_BO_OFFSET: u32 =
    iowr::<DrmPanfrostGetBoOffset>(DRM_COMMAND_BASE + DRM_PANFROST_GET_BO_OFFSET);
pub const DRM_IOCTL_PANFROST_MADVISE: u32 = iowr::<DrmPanfrostMadvise>(DRM_COMMAND_BASE + DRM_PANFROST_MADVISE);

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    // The pins are in uapi_pins.expected, the output of uapi_pins.c built
    // against Mesa 26.2.1's panfrost_drm.h and drm.h (uapi_pins.sh). Each
    // test lists the Rust side of one kind of line, in the file's order, and
    // the whole file must equal the lists.
    const PINS: &str = include_str!("../uapi_pins.expected");

    fn pinned(kind: &str) -> Vec<&'static str> {
        PINS.lines().filter(|l| l.split(' ').next() == Some(kind)).collect()
    }

    fn check(kind: &str, got: Vec<String>) {
        let want = pinned(kind);
        assert_eq!(
            got.len(),
            want.len(),
            "{kind}: Rust lists {} pins, uapi_pins.expected holds {}",
            got.len(),
            want.len()
        );
        for (g, w) in got.iter().zip(&want) {
            assert_eq!(g, w, "{kind} pin: Rust `{g}`, C compiler `{w}`");
        }
    }

    #[test]
    fn every_line_is_one_of_the_four_kinds() {
        for l in PINS.lines() {
            assert!(
                ["size", "offset", "ioctl", "const"].contains(&l.split(' ').next().unwrap_or("")),
                "uapi_pins.expected line {l:?}"
            );
        }
    }

    #[test]
    fn struct_sizes_are_the_c_compilers() {
        let got = [
            ("drm_version", size_of::<DrmVersion>()),
            ("drm_gem_close", size_of::<DrmGemClose>()),
            ("drm_syncobj_create", size_of::<DrmSyncobjCreate>()),
            ("drm_syncobj_destroy", size_of::<DrmSyncobjDestroy>()),
            ("drm_syncobj_wait", size_of::<DrmSyncobjWait>()),
            ("submit", size_of::<DrmPanfrostSubmit>()),
            ("wait_bo", size_of::<DrmPanfrostWaitBo>()),
            ("create_bo", size_of::<DrmPanfrostCreateBo>()),
            ("mmap_bo", size_of::<DrmPanfrostMmapBo>()),
            ("get_param", size_of::<DrmPanfrostGetParam>()),
            ("get_bo_offset", size_of::<DrmPanfrostGetBoOffset>()),
            ("madvise", size_of::<DrmPanfrostMadvise>()),
        ];
        check("size", got.iter().map(|(n, v)| format!("size   {n} {v}")).collect());
    }

    #[test]
    fn field_offsets_are_the_c_compilers() {
        let got = [
            ("struct drm_panfrost_submit.in_syncs", offset_of!(DrmPanfrostSubmit, in_syncs)),
            ("struct drm_panfrost_submit.out_sync", offset_of!(DrmPanfrostSubmit, out_sync)),
            ("struct drm_panfrost_submit.bo_handles", offset_of!(DrmPanfrostSubmit, bo_handles)),
            ("struct drm_panfrost_submit.requirements", offset_of!(DrmPanfrostSubmit, requirements)),
            ("struct drm_panfrost_submit.jm_ctx_handle", offset_of!(DrmPanfrostSubmit, jm_ctx_handle)),
            ("struct drm_panfrost_wait_bo.timeout_ns", offset_of!(DrmPanfrostWaitBo, timeout_ns)),
            ("struct drm_panfrost_create_bo.handle", offset_of!(DrmPanfrostCreateBo, handle)),
            ("struct drm_panfrost_create_bo.offset", offset_of!(DrmPanfrostCreateBo, offset)),
            ("struct drm_panfrost_mmap_bo.offset", offset_of!(DrmPanfrostMmapBo, offset)),
            ("struct drm_panfrost_get_param.value", offset_of!(DrmPanfrostGetParam, value)),
            ("struct drm_panfrost_get_bo_offset.offset", offset_of!(DrmPanfrostGetBoOffset, offset)),
            ("struct drm_panfrost_madvise.retained", offset_of!(DrmPanfrostMadvise, retained)),
        ];
        check("offset", got.iter().map(|(n, v)| format!("offset {n} {v}")).collect());
    }

    #[test]
    fn ioctl_numbers_are_the_c_compilers() {
        let got = [
            ("VERSION", DRM_IOCTL_VERSION),
            ("GEM_CLOSE", DRM_IOCTL_GEM_CLOSE),
            ("SYNCOBJ_CREATE", DRM_IOCTL_SYNCOBJ_CREATE),
            ("SYNCOBJ_DESTROY", DRM_IOCTL_SYNCOBJ_DESTROY),
            ("SYNCOBJ_WAIT", DRM_IOCTL_SYNCOBJ_WAIT),
            ("PANFROST_SUBMIT", DRM_IOCTL_PANFROST_SUBMIT),
            ("PANFROST_WAIT_BO", DRM_IOCTL_PANFROST_WAIT_BO),
            ("PANFROST_CREATE_BO", DRM_IOCTL_PANFROST_CREATE_BO),
            ("PANFROST_MMAP_BO", DRM_IOCTL_PANFROST_MMAP_BO),
            ("PANFROST_GET_PARAM", DRM_IOCTL_PANFROST_GET_PARAM),
            ("PANFROST_GET_BO_OFFSET", DRM_IOCTL_PANFROST_GET_BO_OFFSET),
            ("PANFROST_MADVISE", DRM_IOCTL_PANFROST_MADVISE),
        ];
        check("ioctl", got.iter().map(|(n, v)| format!("ioctl  {n} {v:#010x}")).collect());
    }

    #[test]
    fn constants_are_the_headers() {
        let mut got: Vec<String> = PARAMS.iter().enumerate().map(|(i, n)| format!("const  PARAM_{n} {i}")).collect();
        for (n, v) in [
            ("BO_NOEXEC", u64::from(PANFROST_BO_NOEXEC)),
            ("BO_HEAP", u64::from(PANFROST_BO_HEAP)),
            ("BO_WB_MMAP", u64::from(PANFROST_BO_WB_MMAP)),
            ("JD_REQ_FS", u64::from(PANFROST_JD_REQ_FS)),
            ("JD_REQ_CYCLE_COUNT", u64::from(PANFROST_JD_REQ_CYCLE_COUNT)),
            ("MADV_WILLNEED", u64::from(PANFROST_MADV_WILLNEED)),
            ("MADV_DONTNEED", u64::from(PANFROST_MADV_DONTNEED)),
            ("GPU_COHERENCY_ACE_LITE", DRM_PANFROST_GPU_COHERENCY_ACE_LITE),
            ("GPU_COHERENCY_ACE", DRM_PANFROST_GPU_COHERENCY_ACE),
            ("GPU_COHERENCY_NONE", DRM_PANFROST_GPU_COHERENCY_NONE),
        ] {
            got.push(format!("const  {n} {v}"));
        }
        check("const", got);
        for (n, v) in [
            ("GPU_PROD_ID", DRM_PANFROST_PARAM_GPU_PROD_ID),
            ("GPU_REVISION", DRM_PANFROST_PARAM_GPU_REVISION),
            ("SHADER_PRESENT", DRM_PANFROST_PARAM_SHADER_PRESENT),
            ("CORE_FEATURES", DRM_PANFROST_PARAM_CORE_FEATURES),
            ("TILER_FEATURES", DRM_PANFROST_PARAM_TILER_FEATURES),
            ("MMU_FEATURES", DRM_PANFROST_PARAM_MMU_FEATURES),
            ("MAX_THREADS", DRM_PANFROST_PARAM_MAX_THREADS),
            ("THREAD_TLS_ALLOC", DRM_PANFROST_PARAM_THREAD_TLS_ALLOC),
            ("SELECTED_COHERENCY", DRM_PANFROST_PARAM_SELECTED_COHERENCY),
        ] {
            assert_eq!(PARAMS[v as usize], n);
        }
    }
}
