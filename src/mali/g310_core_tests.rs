// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What a G310's small `SHADER_PRESENT` does to the sizes the driver derives
//! through `core_id_range` (docs/notes/mali-g310-vs-g610.md, section 5): the
//! thread-local storage buffer ([`tls_total_bytes`]) and the occlusion query
//! block. The masks are the iMX95's G310 (0x1), a two-core G310 (0x3) and the
//! G610's 0x50005 as the control.
//!
//! The rule is Mesa 26.2.1's: `pan_query_core_id_range` is the highest
//! present core's id plus one (src/panfrost/lib/pan_props.c:48-55),
//! `pan_get_total_stack_size` is `ALIGN_POT(size, 16)` rounded to a power of
//! two times `thread_tls_alloc` times `core_id_range` (pan_scratch.c:56-65),
//! and `panfrost_create_query` sizes a query `8 * core_id_range`
//! (src/gallium/drivers/panfrost/pan_context.c:689). The vendored tree
//! (third_party/mesa-26.2.1) holds only the genxml and compiler parts of
//! panfrost, so those lines are cited as frame.rs and backend.rs cite them,
//! not read here.
//!
//! WLS: frame.rs builds no workgroup storage (`local_storage` says "no
//! workgroup memory"), so there is no WLS size to check yet.

use super::frame::*;

/// (name, SHADER_PRESENT, core_id_range by Mesa's rule)
const MASKS: [(&str, u64, u32); 4] =
    [("g310 imx95", 0x1, 1), ("g310 two cores", 0x3, 2), ("g310 sparse", 0x5, 3), ("g610 t6", 0x50005, 19)];
const MAX_THREADS: u32 = 2048;

#[test]
fn core_id_range_follows_the_highest_present_core() {
    for (name, present, range) in MASKS {
        assert_eq!(GpuThreads::of(MAX_THREADS, present).core_id_range, range, "{name}");
    }
}

#[test]
fn per_core_instances_are_the_max_threads_on_arch_10() {
    for (name, present, _) in MASKS {
        assert_eq!(GpuThreads::of(1024, present).per_core, 1024, "{name}");
    }
}

#[test]
fn tls_total_scales_with_core_id_range() {
    // 40 bytes a thread: aligned to 48, rounded up to 64.
    for (name, present, range) in MASKS {
        let t = GpuThreads::of(MAX_THREADS, present);
        let want = 64 * MAX_THREADS as usize * range as usize;
        assert_eq!(tls_total_bytes(40, t), Some(want), "{name}");
        assert_eq!(tls_total_bytes(0, t), Some(0), "{name}");
    }
}

#[test]
fn tls_stack_shift_does_not_depend_on_the_cores() {
    assert_eq!([0, 1, 16, 17, 32, 33, 40, 64, 65].map(tls_stack_shift), [0, 0, 0, 1, 1, 2, 2, 2, 3]);
}

#[test]
fn a_g310_buffer_is_smaller_than_the_t6s() {
    let g310 = tls_total_bytes(128, GpuThreads::of(MAX_THREADS, 0x1)).unwrap();
    let t6 = tls_total_bytes(128, GpuThreads::of(MAX_THREADS, 0x50005)).unwrap();
    assert_eq!(g310 * 19, t6);
}

#[test]
fn tls_total_overflow_is_none() {
    let t = GpuThreads { per_core: u32::MAX, core_id_range: 64 };
    assert_eq!(tls_total_bytes(u32::MAX, t), None);
}

/// `QUERY_BLOCK_BYTES` is private to backend.rs and is a fixed `8 * 64`, not
/// derived from `shader_present`; it is read from the source text. A block
/// must hold Mesa's `8 * core_id_range` for every mask.
#[test]
fn the_query_block_holds_mesas_size_for_every_mask() {
    let src = include_str!("backend.rs");
    let line = src.lines().find(|l| l.starts_with("const QUERY_BLOCK_BYTES: usize =")).expect("QUERY_BLOCK_BYTES");
    assert_eq!(line, "const QUERY_BLOCK_BYTES: usize = 8 * 64;");
    let block = 8 * 64;
    for (name, present, range) in MASKS {
        let mesa = 8 * GpuThreads::of(MAX_THREADS, present).core_id_range as usize;
        assert_eq!(mesa, 8 * range as usize, "{name}");
        assert!(mesa <= block, "{name}");
    }
    // the most a 64-bit mask can name
    assert_eq!(8 * GpuThreads::of(MAX_THREADS, u64::MAX).core_id_range as usize, block);
}
