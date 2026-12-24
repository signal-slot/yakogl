// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Arm Mali-G610 backend of the NanoPC-T6 (RK3588; Valhall, arch 10),
//! the sibling of the V3D's, the GC7000's and the PowerVR's (`yakogl::v3d`,
//! `yakogl::vivante`, `yakogl::pvr`).
//!
//! The design is driver/docs/nanopc-t6-mali.md; milestone L2 (a GL draw
//! through this backend, our compiler and the panthor development OSAL)
//! was measured on the board on 2026-10-18.
//!
//! | module | what it does |
//! | --- | --- |
//! | [`arch`] | the back end's calls into a frame builder, by the GPU's arch |
//! | [`genxml`] | the descriptors and CS instructions, packed or refused |
//! | [`arena`] | bump arenas over (CPU mapping, GPU VA) pairs |
//! | [`cs`] | the command-stream encoder and decoder |
//! | [`draw`] | what a frame builder is given: the draw as GL state, no arch's descriptors |
//! | [`frame`] | one frame: its descriptors and its command stream |
//! | [`jm`] | the arch-7 (Bifrost, job manager) frame builder over the same draw inputs |
//! | [`model`] | the GPU's model (Mesa's table) and its tile-buffer budget |
//! | [`program`] | a Valhall record as the frame builder's meta |
//! | [`backend`] | the GL core's capability answers, the table, the submit through the OSAL |

#![cfg(feature = "gpu-mali")]

pub mod arch;
pub mod arena;
pub mod backend;
pub mod blend;
pub mod cs;
pub mod draw;
pub mod frame;
/// A crate of its own (`yakogl-mali-genxml`, src/mali/genxml/), under its
/// old name: it reads nothing of this crate.
pub use yakogl_mali_genxml as genxml;
pub mod jm;
pub mod model;
pub mod program;

#[cfg(test)]
mod blend_choice_tests;
#[cfg(test)]
mod frame_attrrec_tests;
#[cfg(test)]
mod frame_blend_tests;
#[cfg(test)]
mod frame_boolunif_tests;
#[cfg(test)]
mod frame_cull_tests;
#[cfg(test)]
mod frame_depthonly_tests;
#[cfg(test)]
mod frame_discard_tests;
#[cfg(test)]
mod frame_drawbuf0_tests;
#[cfg(test)]
mod frame_flip_tests;
#[cfg(test)]
mod frame_formats_tests;
#[cfg(test)]
mod frame_g310_tests;
#[cfg(test)]
mod frame_indexed_tests;
#[cfg(test)]
mod frame_instance_tests;
#[cfg(test)]
mod frame_mrt_preload_tests;
#[cfg(test)]
mod frame_mrt_tests;
#[cfg(test)]
mod frame_msaa_tests;
#[cfg(test)]
mod frame_noattr_tests;
#[cfg(test)]
mod frame_points_tests;
#[cfg(test)]
mod frame_polyoffset_tests;
#[cfg(test)]
mod frame_preload_tests;
#[cfg(test)]
mod frame_prims_tests;
#[cfg(test)]
mod frame_query_tests;
#[cfg(test)]
mod frame_room_tests;
#[cfg(test)]
mod frame_rt_int32_tests;
#[cfg(test)]
mod frame_split_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod frame_tex_tests;
#[cfg(test)]
mod frame_ubo_tests;
#[cfg(test)]
mod frame_uniarray_tests;
#[cfg(test)]
mod frame_zs_tests;
#[cfg(test)]
mod g310_core_tests;
/// The genxml crate's board-trace test: it reads [`trace`], so it is a test
/// of this crate.
#[cfg(test)]
mod genxml_board_tests;
#[cfg(test)]
mod trace;
