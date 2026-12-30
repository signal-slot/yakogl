// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 frame builder: Bifrost on the job manager (the Mali-G31 of
//! the Orange Pi Zero 2W, panfrost's uAPI), over the inputs of
//! src/mali/draw.rs that the arch-10 builder (src/mali/frame.rs) takes too.
//! The design is docs/notes/mali-arch7-backend.md.
//!
//! | module | what it does |
//! | --- | --- |
//! | [`program`] | a compiled Bifrost stage as the builder's input |
//! | [`job`] | the job chain (`pan_jc_add_job`) |
//! | [`frame`] | the frame: tiler heap and context, local storage, framebuffer, fragment job, the kick's data |
//! | [`draw`] | one draw: its descriptors and its jobs |
//! | [`packed`] | the descriptors draws repeat, packed once |
//! | [`repeat`] | the blocks of the draw before, given to a draw that has the same |
//! | [`texture`] | a stage's texture and sampler tables |
//! | [`target`] | a colour target's layout in the words of the descriptors |
//! | [`preload`] | the frame shaders that load a kept target and depth/stencil buffer |

pub mod draw;
pub mod frame;
pub mod job;
pub mod packed;
pub mod preload;
pub mod program;
pub mod repeat;
pub mod target;
pub mod texture;

pub use frame::gpu_threads;
