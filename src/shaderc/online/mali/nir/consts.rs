// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The constants the walk and its rules compare and make.

pub(super) const F32_ZERO: u32 = 0;
pub(super) const F32_NEG_ZERO: u32 = 0x8000_0000;
pub(super) const F32_ONE: u32 = 0x3f80_0000;
pub(super) const F32_MINUS_ONE: u32 = 0xbf80_0000;
pub(super) const F32_TWO: u32 = 0x4000_0000;
pub(super) const F32_MINUS_TWO: u32 = 0xc000_0000;
pub(super) const F32_THREE: u32 = 0x4040_0000;
/// `MAX_W_RECIP_ABS` (nir_lower_viewport_transform.c:33): 2^15.
pub(super) const W_RECIP_MIN: u32 = 0xc700_0000;
pub(super) const W_RECIP_MAX: u32 = 0x4700_0000;
/// 1.0 / 16.0 and 16.0 * 256.0, `build_sfixed_8_8`'s factors.
pub(in super::super) const LOD_DIV16: u32 = 0x3d80_0000;
pub(in super::super) const LOD_8_8: u32 = 0x4580_0000;
/// 0.5: `build_cube_coord2_face`'s `0.5 / max{x, y, z}` and its addend.
pub(super) const F32_HALF: u32 = 0x3f00_0000;
/// `BITFIELD_MASK(29)`: the S coordinate's bits of the cube descriptor,
/// the face index above them (`build_cube_desc`).
pub(in super::super) const CUBE_S_MASK: u32 = 0x1fff_ffff;
/// The face word's shift (`CUBEFACE2_V9`: the face index in bits 29-31,
/// above [`CUBE_S_MASK`]).
pub(super) const CUBE_FACE_SHIFT: u32 = 29;
/// 1.0 in fp16: `nir_lower_point_size`'s minimum (bifrost_nir.c passes
/// 1.0 and no maximum).
pub(super) const F16_ONE: u32 = 0x3c00;
/// 2.0 in fp16: bifrost_nir_algebraic.py's late `fmul(a, 2.0)` on a
/// mediump product ([`late_rules`]).
pub(super) const F16_TWO: u32 = 0x4000;
