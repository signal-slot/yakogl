// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The identity registers of the GPUs the host tests model: the offset from
//! the GPU's base and the value, one table per GPU. A mock takes a table
//! and runs the same sequences over it; nothing in the kernel side reads
//! these tables, it reads the registers ([`super::ident`]).

use super::{
    GPU_AS_PRESENT, GPU_CORE_FEATURES, GPU_ID, GPU_L2_FEATURES, GPU_L2_PRESENT, GPU_MEM_FEATURES, GPU_MMU_FEATURES,
    GPU_SHADER_PRESENT, GPU_TILER_FEATURES, GPU_TILER_PRESENT,
};

/// The RK3588's Mali-G610 as the NanoPC-T6 reads it: panthor's probe line
/// under Armbian (2026-10-18/19, super's module doc) and `GPU_ID` read with
/// the GPU active. `CORE_FEATURES` was not in that line: its variant byte is
/// 0 because Mesa 26.2.1 knows the RK3588's GPU as the G610, whose one row
/// is variant 0 (src/panfrost/model/pan_model.c:88, matched exactly by
/// `pan_get_model`, :139-149); the upper bits are assumed 0.
pub const G610: [(usize, u32); 10] = [
    (GPU_ID, super::G610_GPU_ID),
    (GPU_L2_FEATURES, 0x0712_0306),
    (GPU_CORE_FEATURES, 0),
    (GPU_TILER_FEATURES, 0x809),
    (GPU_MEM_FEATURES, 0x301),
    (GPU_MMU_FEATURES, 0x2830),
    (GPU_AS_PRESENT, 0xff),
    (GPU_SHADER_PRESENT, 0x50005),
    (GPU_TILER_PRESENT, 1),
    (GPU_L2_PRESENT, 1),
];

/// The i.MX 95's Mali-G310. Its sources, in docs/notes/mali-gpu-model.md:
///
/// - `GPU_ID` 0xac74_0001: panthor's probe line on an i.MX 95 in the
///   review of "drm/panthor: Add i.MX95 support" (dri-devel and
///   linux-arm-kernel, February 2025,
///   <https://lists.freedesktop.org/archives/dri-devel/2025-February/493478.html>
///   and its replies): "mali-g310 id 0xac74 major 0x0 minor 0x0 status 0x1",
///   where id is `GPU_ID >> 16` (panthor_hw.c:101-104 at v6.18 prints the same
///   fields). 0xac74 is arch 10.12 revision 7, product 4, which Mesa 26.2.1's
///   model table names G310 (src/panfrost/model/pan_model.c:91-95,
///   `PAN_PROD_ID(10, 12, 4)`), and panthor too (panthor_hw.c:25-26).
/// - `L2_FEATURES` 0x0711_0306, `TILER_FEATURES` 0x809, `MEM_FEATURES` 0x1:
///   the "Features: L2:0x7110306 Tiler:0x809 Mem:0x1" of a boot log in the
///   same thread.
///
/// - `CORE_FEATURES` 0x1, `SHADER_PRESENT` 0x1, `MMU_FEATURES` 0x2830,
///   `AS_PRESENT` 0xff, `COHERENCY_FEATURES` 0: read on the i.MX 95 board
///   (docs/notes/mali-g310-vs-g610.md, "Not measurable on the host"; the
///   same note's `TILER_FEATURES` 0x809 and `L2_FEATURES` 0x0711_0306 agree
///   with the thread's log above).
/// - The OK3572-C's kbase (docs/notes/ok3572-c-board-reads.md U7/U8) read
///   `RAW_GPU_ID` 0xacb4_1000 and core mask 0x1: also one core, so both G310
///   boards agree on `SHADER_PRESENT` 0x1 (the mock keeps the i.MX 95's
///   `GPU_ID`; the RK3572's is another revision of the same product).
/// - `TILER_PRESENT` 1 and `L2_PRESENT` 1 are not read by name anywhere;
///   they follow `TILER_FEATURES`/`MEM_FEATURES` (one tiler, one L2 slice).
///
/// All of them are in [`G310_ASSUMED`], which says where each came from.
pub const G310: [(usize, u32); 10] = [
    (GPU_ID, G310_GPU_ID),
    (GPU_L2_FEATURES, 0x0711_0306),
    (GPU_CORE_FEATURES, G310_ASSUMED.core_features),
    (GPU_TILER_FEATURES, 0x809),
    (GPU_MEM_FEATURES, 0x1),
    (GPU_MMU_FEATURES, G310_ASSUMED.mmu_features),
    (GPU_AS_PRESENT, G310_ASSUMED.as_present),
    (GPU_SHADER_PRESENT, G310_ASSUMED.shader_present),
    (GPU_TILER_PRESENT, G310_ASSUMED.tiler_present),
    (GPU_L2_PRESENT, G310_ASSUMED.l2_present),
];

/// The G310's `GPU_ID` (see [`G310`]): arch 10.12 r7, product 4, r0p0
/// status 1.
pub const G310_GPU_ID: u32 = 0xac74_0001;

/// The G310 mock's register values and where each was measured (the name
/// is kept from when they were guesses; none is a guess any more).
pub struct Assumed {
    /// `CORE_FEATURES` 0x1 (i.MX 95): variant 1, Mesa's G310v2 (the larger
    /// tile buffer), not v1.
    pub core_features: u32,
    /// `MMU_FEATURES` 0x2830 (i.MX 95): 48 VA / 40 PA bits.
    pub mmu_features: u32,
    /// `AS_PRESENT` 0xff (i.MX 95): eight address spaces.
    pub as_present: u32,
    /// `SHADER_PRESENT` 0x1 (i.MX 95; the OK3572-C's core mask is 0x1 too):
    /// one core, not the G610's 0x50005, so a mask copied from the T6 shows.
    pub shader_present: u32,
    /// One tiler, one L2: inferred from `TILER_FEATURES`/`MEM_FEATURES`,
    /// not read by name.
    pub tiler_present: u32,
    pub l2_present: u32,
}

/// See [`Assumed`].
pub const G310_ASSUMED: Assumed = Assumed {
    core_features: 0x1,
    mmu_features: 0x2830,
    as_present: 0xff,
    shader_present: 0x1,
    tiler_present: 1,
    l2_present: 1,
};
