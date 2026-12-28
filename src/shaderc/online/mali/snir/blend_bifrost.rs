// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2019-2025 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/gallium/drivers/panfrost/pan_blend_cso.c
//    (GENX(pan_blend_get_shader_locked) :59-132, the compile's inputs)
// Upstream-Copyright: Copyright (C) 2018 Alyssa Rosenzweig and Copyright (C) 2019-2025
//    Collabora, Ltd. (pan_blend_cso.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The arch-7 (Bifrost, the Mali-G31) blend shader of a blend key: the
//! NIR `GENX(pan_blend_create_shader)` builds (`blend_nir::build_snir`,
//! the same builder arch 10's shader-NIR path takes), through the passes
//! `GENX(pan_blend_get_shader_locked)` runs on it (pan_blend_cso.c:93-117,
//! [`pipeline::blend_on`] on arch 7), and our Bifrost compile
//! ([`compile_bifrost`]) with Mesa's inputs: `is_blend`, the sysval UBO the
//! only pushable one (the blend constants, `pan_lower_blend_constants`), no
//! IDVS.
//!
//! The program returns to the fragment shader through the link register
//! (`JUMP r48`): the draw's blend descriptor names this program and the
//! fragment shader's return address (src/mali/jm/draw.rs).
//!
//! What is built: a single-sampled fp16 or fp32 colour into the targets of
//! [`Target`] (RGBA8, RGB565, XRGB8888 UNORM, sRGB RGBA8). A 4x key, whose NIR reads
//! the sample, is refused by name: no Mesa reference of it on arch 7 is
//! held. The tests (blend_bifrost_tests.rs) hold each key's NIR, the
//! compile's three prints and its bytes to Mesa's
//! (tools/mali/testdata/v7/internal/blend_*, which
//! tools/mali/panfrost/internal_ref.py draws on the drm-shim).

extern crate alloc;

use alloc::vec::Vec;

use yakogl_mali_bi_ir::early::FauLayout;

use super::super::blend_nir::{build_snir, Key};
use super::compile_bifrost::compile_bifrost;
use super::pipeline;
use super::select_bifrost::{Idvs, Options};
use super::{PassError, Shader, Stage};
use crate::shaderc::online::arena::Arena;

type R<T> = Result<T, PassError>;

const PASS: &str = "the arch-7 blend shaders";

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn oom<E>(_: E) -> PassError {
    PassError::Mali(super::super::MaliError::OutOfScratch)
}

/// A compiled blend shader: what the draw's blend descriptor and the
/// shader's upload read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BifrostBlend {
    /// The program, with the prefetcher's zero padding.
    pub code: Vec<u8>,
    /// `info.work_reg_count`.
    pub work_reg_count: u32,
}

/// The keys this module builds.
fn check(key: &Key) -> R<()> {
    if key.samples != 1 {
        return refuse("a multisampled blend shader (no arch-7 reference held)");
    }
    if key.mask & 0xf == 0 {
        return refuse("a blend shader that writes no channel");
    }
    Ok(())
}

/// The blend shader's NIR for `key`, built into `sh` (an empty fragment
/// shader) and lowered by the arch-7 pipeline, as the selection takes it;
/// `trace` sees each pass.
pub fn build_nir(sh: &mut Shader, key: Key, trace: pipeline::Trace) -> R<()> {
    check(&key)?;
    build_snir(sh, key)?;
    pipeline::blend_on(sh, trace, 7)
}

/// The selection's options of a blend shader on `gpu_id`.
pub fn options(gpu_id: u32) -> Options {
    Options { gpu_id, idvs: Idvs::None, outputs_written: 0, fau: FauLayout::default(), is_blend: true }
}

/// The blend shader of `key` for the arch-7 GPU `gpu_id`, built and
/// compiled in `scratch` (given back after).
pub fn compile(key: Key, gpu_id: u32, scratch: &Arena<'_>) -> R<BifrostBlend> {
    if gpu_id >> 28 != 7 {
        return refuse("a GPU that is not arch 7");
    }
    check(&key)?;
    let room = scratch.left() & !7;
    let buf = scratch.alloc_filled(room, 0u8).map_err(oom)?;
    let r = {
        let a = Arena::new(&mut buf[..]);
        compile_in(&a, key, gpu_id)
    };
    // SAFETY: `buf` is the scratch's latest allocation, and nothing made in
    // its arena is alive.
    unsafe { scratch.give_back(buf) };
    r
}

fn compile_in(a: &Arena<'_>, key: Key, gpu_id: u32) -> R<BifrostBlend> {
    let mut sh = Shader::new(a, Stage::Fragment).map_err(oom)?;
    build_nir(&mut sh, key, None)?;
    let mut opts = options(gpu_id);
    let c = compile_bifrost(&mut sh, &mut opts, None)
        .map_err(|_| PassError::Refused { pass: PASS, shape: "the Bifrost compile refused a blend shader" })?;
    Ok(BifrostBlend { code: c.code, work_reg_count: c.work_reg_count })
}
