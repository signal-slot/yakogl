// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D's facts that the backend contract reads. The back end
//! (`yakogl::v3d`) re-exports each under the path it has there.

/// This backend draws into a framebuffer with no colour attachment
/// (`backend::DEPTH_ONLY_TARGETS`): `target_gpu` 0 opens a job with target
/// address 0, whose tiles load and store no render target (v3d_job.h
/// `v3d_job_target::address`), as Mesa's v3d does for a job with no colour
/// buffer (v3dx_rcl.c:315-321, nr_cbufs 0). The depth/stencil buffer is
/// kept and stored as for any target.
pub const DRAWS_WITHOUT_COLOUR: bool = true;

/// Whether this GPU renders with a depth image and a stencil image that are
/// different images (GL_EXT_separate_depth_stencil, ES 3.0 4.4.4.2). False:
/// such a framebuffer is GL_FRAMEBUFFER_UNSUPPORTED in ES 2.0 too, as Mesa's
/// etnaviv answers it; dEQP accepts that as NotSupported.
pub const SEPARATE_DEPTH_STENCIL: bool = true;
