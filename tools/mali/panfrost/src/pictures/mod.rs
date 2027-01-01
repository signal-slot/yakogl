// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Pictures of ordinary application shaders: the 36 effects of
//! tools/mali/testdata/app and the 30 of testdata/app30, each with its highp and its mediump shaders,
//! drawn as 512x512 scenes by one description over two GL implementations.
//! Others show what several render targets hold ([`targets`]), a highp varying
//! that shares its slot with a mediump one ([`slots`]), a constant whose name
//! another scope has too ([`names`]), and the slices of narrow 3D textures,
//! each drawn into ([`volumes`]).
//! Two are a lit ornament whose shaders are written in functions
//! ([`functions`]).
//! `pf_app` (src/bin/pf_app.rs) draws them with YakoGL, `mesa_app`
//! (src/bin/mesa_app.rs) with the system's EGL and GL ES; tools/mali/
//! panfrost/pictures.py compares the two sets on the host, and both
//! programs can page through them on the board's screen ([`kms`]).
//! README.md, "Pictures".

pub mod draw;
pub mod functions;
pub mod gl;
pub mod image;
pub mod kms;
pub mod math;
pub mod mesh;
pub mod run;
#[macro_use]
pub mod scenes;
pub mod names;
pub mod scenes30;
pub mod slots;
pub mod targets;
pub mod volumes;
