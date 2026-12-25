// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The OpenGL ES / EGL front end: the `gl*` and `egl*` entry points, the
//! context and object model, and the draw resolver that turns the current
//! state into one [`crate::backend::GlesDraw`].
//!
//! Conventions shared by the modules below:
//!  - an entry point takes the current context ONCE (`context::current()`)
//!    and passes `&mut GlContext` down; helpers never fetch it again;
//!  - object handles are 1-based indices into the context's tables
//!    (`GlContext::buffer(h)` etc. return `None` for 0 / out of range / free);
//!  - errors are recorded with `c.set_error(GL_INVALID_..., "glEntryPoint")`.

pub use yakogl_core::gl_consts as consts;
pub mod egl_consts;
pub use yakogl_core::gl_types as types;

pub mod context;

pub mod blit;
pub mod buffer;
pub mod buffer_table;
pub(crate) mod compile_note;
pub mod draw;
pub mod draw_buffers_indexed;
pub mod egl;
pub mod es3;
pub mod es3_formats;
pub mod etc1;
pub mod etc2;
pub mod etc2_store;
/// CPU decoding of the half-float and R11F_G11F_B10F colour buffers for
/// glReadPixels (plan #360).
pub mod float_pack;
pub mod framebuffer;
pub(crate) mod heap_name;
/// What the GL core asks the build's back end outside its table.
pub mod high_water;
pub mod hooks;
pub mod limits;
pub(crate) mod msaa;
pub(crate) mod msaa_resolve;
pub mod names;
pub mod native_array;
pub mod native_cube;
pub mod native_vol;
pub mod program;
/// ES 3.0 program binaries (G7): the kept binary, its copy and its load.
#[cfg(not(feature = "report-es2"))]
pub(crate) mod program_binary;
/// The host tests' query of the binary store.
#[cfg(all(feature = "host-test", not(feature = "report-es2")))]
pub use program_binary::kept_for as program_binary_kept_for;
pub mod program_binary_format;
/// The one console line of a refused compile or link (`yakogl-refusal:`).
pub mod refusal;
pub mod shader;
pub mod srgb;
pub mod state;
pub mod target_keys;
pub mod texture;
pub mod tf;
/// The transform-feedback capture: the vertex shader evaluated on the CPU
/// (`docs/es3/transform-feedback.md` section 4). Only where the evaluator is.
#[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
mod tf_capture;
pub mod timing;
pub mod vao;
pub mod vertex;

#[cfg(test)]
mod es3_format_tests;
#[cfg(test)]
mod es3_level_tests;
#[cfg(test)]
mod es3_pbo_tests;
#[cfg(test)]
mod fbo_combos_tests;
#[cfg(all(test, feature = "shaderc-online"))]
mod long_names_tests;
#[cfg(test)]
mod narrow_rg_tests;
#[cfg(test)]
mod pool_tests;
#[cfg(all(test, feature = "precompiled-shaders", not(feature = "shaderc-online"), not(mesa_reference)))]
mod precompiled_tests;
#[cfg(test)]
mod row_align_tests;
#[cfg(all(test, feature = "shaderc-online", not(feature = "report-es2")))]
mod tf_capture_tests;
#[cfg(test)]
mod tf_tests;
