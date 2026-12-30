// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A user-space runner over panfrost's uAPI: the job-manager Malis under
//! Linux (the Mali-G31 of the Orange Pi Zero 2W), beside tools/mali/panthor
//! for the CSF ones (docs/notes/pre-study-orange-pi-zero-2w.md, section 7,
//! item 10). It never ships in an image.
//!
//! What it gives: [`dev::Device`] (open, GET_PARAM), [`dev::Bo`] (create at
//! the address the kernel chooses, CPU map, GET_BO_OFFSET, MADVISE,
//! WAIT_BO), [`dev::Syncobj`] and [`dev::Device::submit`]; [`job`]
//! hand-packs the job header and the Write Value job; [`uapi`] is the
//! header's structures and ioctl numbers. The binary `pf_probe` uses all of
//! them (README.md). [`osal`] is the library's development OSAL over them
//! (the `OsalOps` table a GL program installs); [`gl_tri`] is the GL
//! program the binary `pf_gl` runs over it. [`instrument`] is the refusal
//! instrument of a dEQP run, tools/mali/panthor-gles's own file, which the
//! binary `pf_deqp` installs. [`pictures`] is the scenes `pf_app` and
//! `mesa_app` draw with ordinary application shaders.

pub mod bundle;
pub mod dev;
pub mod frame;
pub mod gl_scene;
pub mod gl_tri;
#[path = "../../panthor-gles/src/instrument.rs"]
pub mod instrument;
pub mod jm_check;
pub mod jm_walk;
pub mod job;
pub mod kick_dump;
pub mod mock_g31;
pub mod opi_gl;
pub mod osal;
pub mod pictures;
pub mod tri;
pub mod tri_shaders;
pub mod uapi;

/// `git describe --always --dirty` of the tree this was built from
/// ("unknown" outside a git checkout).
pub const BUILD: &str = env!("YAKOGL_MALI_PANFROST_BUILD");
