// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Pi 4's 294 `dEQP-GLES3.functional.shaders.texture_functions.*` Fail
//! rows at b1b5b845 (images S32a and S32b of tools/cts/pi4-gles3-tree.txt,
//! consoles tools/cts/log/2026-11-pi4-gles3-b1b5b845-rows46-60/), each
//! program built on the V3D 4.2 online compiler from dEQP's own sources
//! (plan #428 item fix-texfunc, issue #1261). HOST-ONLY: no board ran this.
//!
//! On the board 278 of the 294 were compile refusals: S32a's 260 "Failed to
//! compile shader program" and S32b's 18 "Shader failed". The console gives
//! the code generator's reason for each:
//!
//! | reason at b1b5b845 (`Program(NotYet(..))`)  | cases | removed by |
//! |---|---:|---|
//! | "a texture look-up other than 2D or cube"    | 174 | 8ae0a44b (2D-array and 3D look-ups, the offset forms, texelFetch) |
//! | "a texture look-up with gradients"           |  55 | 79b98f34 (textureGrad as an explicit level) |
//! | "a shadow look-up"                           |  31 | 06bd7bc5 (shadow look-ups end to end) |
//! | "textureSize of a 3D or array sampler"       |  18 | 8ae0a44b (their textureSize) |
//!
//! The other 16 (S32b "Got unexpected texture size", the 2D and cube
//! `texturesize.*` cases) compiled on the board and answered a wrong size:
//! dEQP's "with lod base" rows set GL_TEXTURE_BASE_LEVEL 1, and the size
//! words carried level 0's numbers. 9fd2209e and 8e285d55 (the size words
//! at the bind's base level) with d243aefe (the draw fills
//! `GlesTextureBind::base_level`) fixed that; tests/es3_texsize_base_level_v3d.rs,
//! `..._vs_v3d.rs`, `..._int_v3d.rs` and `..._shadow_v3d.rs` pin it at the
//! draw. The 3D and 2D-array draws also needed the job builder's words 46/47
//! (298fe11c, tests/es3_texsize3d_v3d.rs).
//!
//! The host dEQP run at c0dba023 (`MODULE=gles3 tools/cts/host-deqp-run.sh
//! --gpu=v3d shaders.texture_functions.`, HOST-ONLY) began all 560 cases;
//! it had 0 compile refusals on cases that should build (the 118 refusals are
//! all on `invalid.*` cases dEQP passed: "no form of this texture look-up
//! takes these arguments" 116, "expected a type" 2), no draw refusal and no
//! GL error. Its 442 Fail verdicts are black read-backs: the LINUX OSAL keeps
//! the command stream, so they are no verdicts.
//!
//! This file pins that:
//!
//! * `the_table_is_deqps_sources`: [`CASES`] rebuilds the 294 programs with
//!   dEQP's generator (VK-GL-CTS 93bca01 es3fShaderTextureFunctionTests.cpp,
//!   `ShaderTextureFunctionCase::initShaderSources` and
//!   `TextureSizeCase::genVertexShaderSource` / `genFragmentShaderSource`);
//!   the sources' FNV-1a digest is the one of the `<ShaderSource>` texts the
//!   host run logged, byte for byte;
//! * `the_board_refused_programs_build`: the 278 compile on the V3D, each
//!   reason's count as on the board;
//! * `the_size_answer_programs_build`: the 16 compile too;
//! * `texture_size_answers_deqps_sizes`: every fragment `texturesize.*`
//!   program, run on the QPU interpreter (sim.rs) over dEQP's 36 sizes (level,
//!   base level, the cube's square-only and the 2D's valid-level skips),
//!   answers white when `u_texSize` is dEQP's expectation and not white when
//!   one lane of it is off by one. The size words hold the base level's size,
//!   as the draw writes them (`texture_units`, src/v3d/backend.rs). A 3D
//!   texture's depth is minified, a 2D array's layer count is not.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_texfunc_v3d
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target, V3dProgram};
use yakogl::shaderc::online::v3d::select::{
    QUNIFORM_TEXTURE_ARRAY_SIZE, QUNIFORM_TEXTURE_DEPTH, QUNIFORM_TEXTURE_HEIGHT, QUNIFORM_TEXTURE_WIDTH,
    QUNIFORM_UNIFORM,
};
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, LANES};
use yakogl::shaderc::online::{lower, sema};

/// The board's reason for a row at b1b5b845.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Board {
    /// `NotYet("a texture look-up other than 2D or cube")`
    OtherDim,
    /// `NotYet("a texture look-up with gradients")`
    Grad,
    /// `NotYet("a shadow look-up")`
    Shadow,
    /// `NotYet("textureSize of a 3D or array sampler")`
    Size3dArray,
    /// compiled; "Got unexpected texture size"
    SizeAnswer,
}
use Board::{
    Grad as GRAD, OtherDim as OTHER_DIM, Shadow as SHADOW, Size3dArray as SIZE_3D_ARRAY, SizeAnswer as SIZE_ANSWER,
};

/// One row: the board's reason, the case name after
/// `dEQP-GLES3.functional.shaders.texture_functions.`, the sampler type,
/// the coordinate's precision and type, the gradient type (empty: none),
/// and the look-up as dEQP writes it with `{c}` the coordinate, `{x}` / `{y}`
/// the gradients and `{l}` the level or bias (the stage's own names are put
/// in by [`sources`]); `size` is a `texturesize.*` case.
type Row = (Board, &'static str, &'static str, &'static str, &'static str, &'static str);

/// The Pi 4's texture_functions Fail rows of the Pi 4 slices (`slices.py state --board pi4 --set gles3`),
/// sorted by name (generated from the host run's .qpa logs).
#[rustfmt::skip]
static CASES: [Row; 294] = [
    (OTHER_DIM, "texelfetch.isampler2darray_fragment", "isampler2DArray", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.isampler2darray_vertex", "isampler2DArray", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.isampler3d_fragment", "isampler3D", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.isampler3d_vertex", "isampler3D", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.sampler2darray_fixed_fragment", "sampler2DArray", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.sampler2darray_fixed_vertex", "sampler2DArray", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.sampler2darray_float_fragment", "sampler2DArray", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.sampler2darray_float_vertex", "sampler2DArray", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.sampler3d_fixed_fragment", "sampler3D", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.sampler3d_fixed_vertex", "sampler3D", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.sampler3d_float_fragment", "sampler3D", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.sampler3d_float_vertex", "sampler3D", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.usampler2darray_fragment", "usampler2DArray", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.usampler2darray_vertex", "usampler2DArray", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.usampler3d_fragment", "usampler3D", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetch.usampler3d_vertex", "usampler3D", "highp vec3", "", "texelFetch(u_sampler, ivec3({c}), int({l}))"),
    (OTHER_DIM, "texelfetchoffset.isampler2darray_fragment", "isampler2DArray", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec2(-8, 7))"),
    (OTHER_DIM, "texelfetchoffset.isampler2darray_vertex", "isampler2DArray", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec2(-8, 7))"),
    (OTHER_DIM, "texelfetchoffset.isampler3d_fragment", "isampler3D", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec3(3, -8, 7))"),
    (OTHER_DIM, "texelfetchoffset.isampler3d_vertex", "isampler3D", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec3(3, -8, 7))"),
    (OTHER_DIM, "texelfetchoffset.sampler2darray_fixed_fragment", "sampler2DArray", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec2(-8, 7))"),
    (OTHER_DIM, "texelfetchoffset.sampler2darray_fixed_vertex", "sampler2DArray", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec2(-8, 7))"),
    (OTHER_DIM, "texelfetchoffset.sampler2darray_float_fragment", "sampler2DArray", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec2(7, -8))"),
    (OTHER_DIM, "texelfetchoffset.sampler2darray_float_vertex", "sampler2DArray", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec2(7, -8))"),
    (OTHER_DIM, "texelfetchoffset.sampler3d_fixed_fragment", "sampler3D", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texelfetchoffset.sampler3d_fixed_vertex", "sampler3D", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texelfetchoffset.sampler3d_float_fragment", "sampler3D", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec3(7, 3, -8))"),
    (OTHER_DIM, "texelfetchoffset.sampler3d_float_vertex", "sampler3D", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec3(7, 3, -8))"),
    (OTHER_DIM, "texelfetchoffset.usampler2darray_fragment", "usampler2DArray", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec2(7, -8))"),
    (OTHER_DIM, "texelfetchoffset.usampler2darray_vertex", "usampler2DArray", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec2(7, -8))"),
    (OTHER_DIM, "texelfetchoffset.usampler3d_fragment", "usampler3D", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texelfetchoffset.usampler3d_vertex", "usampler3D", "highp vec3", "", "texelFetchOffset(u_sampler, ivec3({c}), int({l}), ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texture.isampler2darray_bias_fragment", "isampler2DArray", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texture.isampler2darray_fragment", "isampler2DArray", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.isampler2darray_vertex", "isampler2DArray", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.isampler3d_bias_fragment", "isampler3D", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texture.isampler3d_fragment", "isampler3D", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.isampler3d_vertex", "isampler3D", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler2darray_bias_fixed_fragment", "sampler2DArray", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texture.sampler2darray_bias_float_fragment", "sampler2DArray", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texture.sampler2darray_fixed_fragment", "sampler2DArray", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler2darray_fixed_vertex", "sampler2DArray", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler2darray_float_fragment", "sampler2DArray", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler2darray_float_vertex", "sampler2DArray", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler2darrayshadow_fragment", "sampler2DArrayShadow", "highp vec4", "", "texture(u_sampler, {c})"),
    (SHADOW, "texture.sampler2dshadow_bias_fragment", "sampler2DShadow", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (SHADOW, "texture.sampler2dshadow_fragment", "sampler2DShadow", "highp vec3", "", "texture(u_sampler, {c})"),
    (SHADOW, "texture.sampler2dshadow_vertex", "sampler2DShadow", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler3d_bias_fixed_fragment", "sampler3D", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texture.sampler3d_bias_float_fragment", "sampler3D", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texture.sampler3d_fixed_fragment", "sampler3D", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler3d_fixed_vertex", "sampler3D", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler3d_float_fragment", "sampler3D", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.sampler3d_float_vertex", "sampler3D", "highp vec3", "", "texture(u_sampler, {c})"),
    (SHADOW, "texture.samplercubeshadow_bias_fragment", "samplerCubeShadow", "highp vec4", "", "texture(u_sampler, {c}, {l})"),
    (SHADOW, "texture.samplercubeshadow_fragment", "samplerCubeShadow", "highp vec4", "", "texture(u_sampler, {c})"),
    (SHADOW, "texture.samplercubeshadow_vertex", "samplerCubeShadow", "highp vec4", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.usampler2darray_bias_fragment", "usampler2DArray", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texture.usampler2darray_fragment", "usampler2DArray", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.usampler2darray_vertex", "usampler2DArray", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.usampler3d_bias_fragment", "usampler3D", "highp vec3", "", "texture(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texture.usampler3d_fragment", "usampler3D", "highp vec3", "", "texture(u_sampler, {c})"),
    (OTHER_DIM, "texture.usampler3d_vertex", "usampler3D", "highp vec3", "", "texture(u_sampler, {c})"),
    (GRAD, "texturegrad.isampler2d_fragment", "isampler2D", "highp vec2", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.isampler2d_vertex", "isampler2D", "highp vec2", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.isampler2darray_fragment", "isampler2DArray", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.isampler2darray_vertex", "isampler2DArray", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.isampler3d_fragment", "isampler3D", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.isampler3d_vertex", "isampler3D", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.isamplercube_vertex", "isamplerCube", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.sampler2d_fixed_fragment", "sampler2D", "highp vec2", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.sampler2d_fixed_vertex", "sampler2D", "highp vec2", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.sampler2d_float_fragment", "sampler2D", "highp vec2", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.sampler2d_float_vertex", "sampler2D", "highp vec2", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler2darray_fixed_fragment", "sampler2DArray", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler2darray_fixed_vertex", "sampler2DArray", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler2darray_float_fragment", "sampler2DArray", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler2darray_float_vertex", "sampler2DArray", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler2darrayshadow_fragment", "sampler2DArrayShadow", "highp vec4", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler2darrayshadow_vertex", "sampler2DArrayShadow", "highp vec4", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (SHADOW, "texturegrad.sampler2dshadow_fragment", "sampler2DShadow", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (SHADOW, "texturegrad.sampler2dshadow_vertex", "sampler2DShadow", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler3d_fixed_fragment", "sampler3D", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler3d_fixed_vertex", "sampler3D", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler3d_float_fragment", "sampler3D", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.sampler3d_float_vertex", "sampler3D", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.samplercube_fixed_fragment", "samplerCube", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.samplercube_fixed_vertex", "samplerCube", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.samplercube_float_fragment", "samplerCube", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.samplercube_float_vertex", "samplerCube", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.usampler2d_fragment", "usampler2D", "highp vec2", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.usampler2d_vertex", "usampler2D", "highp vec2", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.usampler2darray_fragment", "usampler2DArray", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.usampler2darray_vertex", "usampler2DArray", "highp vec3", "vec2", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.usampler3d_fragment", "usampler3D", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "texturegrad.usampler3d_vertex", "usampler3D", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.usamplercube_fragment", "usamplerCube", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegrad.usamplercube_vertex", "usamplerCube", "highp vec3", "vec3", "textureGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "texturegradoffset.isampler2d_fragment", "isampler2D", "highp vec2", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "texturegradoffset.isampler2d_vertex", "isampler2D", "highp vec2", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturegradoffset.isampler2darray_fragment", "isampler2DArray", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturegradoffset.isampler2darray_vertex", "isampler2DArray", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturegradoffset.isampler3d_fragment", "isampler3D", "highp vec3", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texturegradoffset.isampler3d_vertex", "isampler3D", "highp vec3", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    (GRAD, "texturegradoffset.sampler2d_fixed_fragment", "sampler2D", "highp vec2", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "texturegradoffset.sampler2d_fixed_vertex", "sampler2D", "highp vec2", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "texturegradoffset.sampler2d_float_fragment", "sampler2D", "highp vec2", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (GRAD, "texturegradoffset.sampler2d_float_vertex", "sampler2D", "highp vec2", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (OTHER_DIM, "texturegradoffset.sampler2darray_fixed_fragment", "sampler2DArray", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturegradoffset.sampler2darray_fixed_vertex", "sampler2DArray", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturegradoffset.sampler2darray_float_fragment", "sampler2DArray", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (OTHER_DIM, "texturegradoffset.sampler2darray_float_vertex", "sampler2DArray", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (OTHER_DIM, "texturegradoffset.sampler2darrayshadow_fragment", "sampler2DArrayShadow", "highp vec4", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (OTHER_DIM, "texturegradoffset.sampler2darrayshadow_vertex", "sampler2DArrayShadow", "highp vec4", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (SHADOW, "texturegradoffset.sampler2dshadow_fragment", "sampler2DShadow", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (SHADOW, "texturegradoffset.sampler2dshadow_vertex", "sampler2DShadow", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturegradoffset.sampler3d_fixed_fragment", "sampler3D", "highp vec3", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texturegradoffset.sampler3d_fixed_vertex", "sampler3D", "highp vec3", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texturegradoffset.sampler3d_float_fragment", "sampler3D", "highp vec3", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(3, -8, 7))"),
    (OTHER_DIM, "texturegradoffset.sampler3d_float_vertex", "sampler3D", "highp vec3", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(7, 3, -8))"),
    (GRAD, "texturegradoffset.usampler2d_fragment", "usampler2D", "highp vec2", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (GRAD, "texturegradoffset.usampler2d_vertex", "usampler2D", "highp vec2", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (OTHER_DIM, "texturegradoffset.usampler2darray_fragment", "usampler2DArray", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (OTHER_DIM, "texturegradoffset.usampler2darray_vertex", "usampler2DArray", "highp vec3", "vec2", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (OTHER_DIM, "texturegradoffset.usampler3d_fragment", "usampler3D", "highp vec3", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(3, -8, 7))"),
    (OTHER_DIM, "texturegradoffset.usampler3d_vertex", "usampler3D", "highp vec3", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(7, 3, -8))"),
    (OTHER_DIM, "texturelod.sampler2darray_fixed_fragment", "sampler2DArray", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texturelod.sampler2darray_fixed_vertex", "sampler2DArray", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texturelod.sampler2darray_float_fragment", "sampler2DArray", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texturelod.sampler2darray_float_vertex", "sampler2DArray", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (SHADOW, "texturelod.sampler2dshadow_fragment", "sampler2DShadow", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (SHADOW, "texturelod.sampler2dshadow_vertex", "sampler2DShadow", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texturelod.sampler3d_fixed_fragment", "sampler3D", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texturelod.sampler3d_fixed_vertex", "sampler3D", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texturelod.sampler3d_float_fragment", "sampler3D", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texturelod.sampler3d_float_vertex", "sampler3D", "highp vec3", "", "textureLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "texturelodoffset.isampler2darray_fragment", "isampler2DArray", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturelodoffset.isampler2darray_vertex", "isampler2DArray", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturelodoffset.isampler3d_fragment", "isampler3D", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec3(3, -8, 7))"),
    (OTHER_DIM, "texturelodoffset.isampler3d_vertex", "isampler3D", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec3(3, -8, 7))"),
    (OTHER_DIM, "texturelodoffset.sampler2darray_fixed_fragment", "sampler2DArray", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturelodoffset.sampler2darray_fixed_vertex", "sampler2DArray", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturelodoffset.sampler2darray_float_fragment", "sampler2DArray", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(7, -8))"),
    (OTHER_DIM, "texturelodoffset.sampler2darray_float_vertex", "sampler2DArray", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(7, -8))"),
    (SHADOW, "texturelodoffset.sampler2dshadow_fragment", "sampler2DShadow", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(-8, 7))"),
    (SHADOW, "texturelodoffset.sampler2dshadow_vertex", "sampler2DShadow", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(-8, 7))"),
    (OTHER_DIM, "texturelodoffset.sampler3d_fixed_fragment", "sampler3D", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texturelodoffset.sampler3d_fixed_vertex", "sampler3D", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "texturelodoffset.sampler3d_float_fragment", "sampler3D", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec3(7, 3, -8))"),
    (OTHER_DIM, "texturelodoffset.usampler2darray_fragment", "usampler2DArray", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec2(7, -8))"),
    (OTHER_DIM, "texturelodoffset.usampler3d_fragment", "usampler3D", "highp vec3", "", "textureLodOffset(u_sampler, {c}, {l}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureoffset.isampler2darray_bias_fragment", "isampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(-8, 7), {l})"),
    (OTHER_DIM, "textureoffset.isampler2darray_fragment", "isampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(7, -8))"),
    (OTHER_DIM, "textureoffset.isampler2darray_vertex", "isampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(-8, 7))"),
    (OTHER_DIM, "textureoffset.isampler3d_bias_fragment", "isampler3D", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec3(3, -8, 7), {l})"),
    (OTHER_DIM, "textureoffset.sampler2darray_bias_fixed_fragment", "sampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(-8, 7), {l})"),
    (OTHER_DIM, "textureoffset.sampler2darray_bias_float_fragment", "sampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(7, -8), {l})"),
    (OTHER_DIM, "textureoffset.sampler2darray_fixed_fragment", "sampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(7, -8))"),
    (OTHER_DIM, "textureoffset.sampler2darray_fixed_vertex", "sampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(-8, 7))"),
    (OTHER_DIM, "textureoffset.sampler2darray_float_fragment", "sampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(7, -8))"),
    (OTHER_DIM, "textureoffset.sampler2darray_float_vertex", "sampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(-8, 7))"),
    (SHADOW, "textureoffset.sampler2dshadow_bias_fragment", "sampler2DShadow", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(-8, 7), {l})"),
    (SHADOW, "textureoffset.sampler2dshadow_fragment", "sampler2DShadow", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(7, -8))"),
    (SHADOW, "textureoffset.sampler2dshadow_vertex", "sampler2DShadow", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(-8, 7))"),
    (OTHER_DIM, "textureoffset.sampler3d_bias_fixed_fragment", "sampler3D", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec3(-8, 7, 3), {l})"),
    (OTHER_DIM, "textureoffset.sampler3d_bias_float_fragment", "sampler3D", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec3(7, 3, -8), {l})"),
    (OTHER_DIM, "textureoffset.sampler3d_fixed_vertex", "sampler3D", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureoffset.sampler3d_float_vertex", "sampler3D", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec3(3, -8, 7))"),
    (OTHER_DIM, "textureoffset.usampler2darray_bias_fragment", "usampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(7, -8), {l})"),
    (OTHER_DIM, "textureoffset.usampler2darray_fragment", "usampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(7, -8))"),
    (OTHER_DIM, "textureoffset.usampler2darray_vertex", "usampler2DArray", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec2(-8, 7))"),
    (OTHER_DIM, "textureoffset.usampler3d_bias_fragment", "usampler3D", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec3(-8, 7, 3), {l})"),
    (OTHER_DIM, "textureoffset.usampler3d_vertex", "usampler3D", "highp vec3", "", "textureOffset(u_sampler, {c}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureproj.isampler3d_bias_fragment", "isampler3D", "highp vec4", "", "textureProj(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureproj.isampler3d_fragment", "isampler3D", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (OTHER_DIM, "textureproj.isampler3d_vertex", "isampler3D", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (SHADOW, "textureproj.sampler2dshadow_bias_fragment", "sampler2DShadow", "highp vec4", "", "textureProj(u_sampler, {c}, {l})"),
    (SHADOW, "textureproj.sampler2dshadow_fragment", "sampler2DShadow", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (SHADOW, "textureproj.sampler2dshadow_vertex", "sampler2DShadow", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (OTHER_DIM, "textureproj.sampler3d_bias_fixed_fragment", "sampler3D", "highp vec4", "", "textureProj(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureproj.sampler3d_bias_float_fragment", "sampler3D", "highp vec4", "", "textureProj(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureproj.sampler3d_fixed_fragment", "sampler3D", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (OTHER_DIM, "textureproj.sampler3d_fixed_vertex", "sampler3D", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (OTHER_DIM, "textureproj.sampler3d_float_fragment", "sampler3D", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (OTHER_DIM, "textureproj.sampler3d_float_vertex", "sampler3D", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (OTHER_DIM, "textureproj.usampler3d_bias_fragment", "usampler3D", "highp vec4", "", "textureProj(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureproj.usampler3d_fragment", "usampler3D", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (OTHER_DIM, "textureproj.usampler3d_vertex", "usampler3D", "highp vec4", "", "textureProj(u_sampler, {c})"),
    (GRAD, "textureprojgrad.isampler2d_vec3_fragment", "isampler2D", "highp vec3", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.isampler2d_vec3_vertex", "isampler2D", "highp vec3", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.isampler2d_vec4_fragment", "isampler2D", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.isampler2d_vec4_vertex", "isampler2D", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "textureprojgrad.isampler3d_fragment", "isampler3D", "highp vec4", "vec3", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "textureprojgrad.isampler3d_vertex", "isampler3D", "highp vec4", "vec3", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.sampler2d_vec3_fixed_fragment", "sampler2D", "highp vec3", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.sampler2d_vec3_fixed_vertex", "sampler2D", "highp vec3", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.sampler2d_vec3_float_fragment", "sampler2D", "highp vec3", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.sampler2d_vec3_float_vertex", "sampler2D", "highp vec3", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.sampler2d_vec4_fixed_fragment", "sampler2D", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.sampler2d_vec4_fixed_vertex", "sampler2D", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.sampler2d_vec4_float_fragment", "sampler2D", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.sampler2d_vec4_float_vertex", "sampler2D", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (SHADOW, "textureprojgrad.sampler2dshadow_fragment", "sampler2DShadow", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (SHADOW, "textureprojgrad.sampler2dshadow_vertex", "sampler2DShadow", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "textureprojgrad.sampler3d_fixed_fragment", "sampler3D", "highp vec4", "vec3", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "textureprojgrad.sampler3d_fixed_vertex", "sampler3D", "highp vec4", "vec3", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "textureprojgrad.sampler3d_float_fragment", "sampler3D", "highp vec4", "vec3", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "textureprojgrad.sampler3d_float_vertex", "sampler3D", "highp vec4", "vec3", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.usampler2d_vec3_fragment", "usampler2D", "highp vec3", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.usampler2d_vec3_vertex", "usampler2D", "highp vec3", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.usampler2d_vec4_fragment", "usampler2D", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgrad.usampler2d_vec4_vertex", "usampler2D", "highp vec4", "vec2", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "textureprojgrad.usampler3d_fragment", "usampler3D", "highp vec4", "vec3", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (OTHER_DIM, "textureprojgrad.usampler3d_vertex", "usampler3D", "highp vec4", "vec3", "textureProjGrad(u_sampler, {c}, {x}, {y})"),
    (GRAD, "textureprojgradoffset.isampler2d_vec3_fragment", "isampler2D", "highp vec3", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "textureprojgradoffset.isampler2d_vec3_vertex", "isampler2D", "highp vec3", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "textureprojgradoffset.isampler2d_vec4_fragment", "isampler2D", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "textureprojgradoffset.isampler2d_vec4_vertex", "isampler2D", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (OTHER_DIM, "textureprojgradoffset.isampler3d_fragment", "isampler3D", "highp vec4", "vec3", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureprojgradoffset.isampler3d_vertex", "isampler3D", "highp vec4", "vec3", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    (GRAD, "textureprojgradoffset.sampler2d_vec3_fixed_fragment", "sampler2D", "highp vec3", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "textureprojgradoffset.sampler2d_vec3_fixed_vertex", "sampler2D", "highp vec3", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "textureprojgradoffset.sampler2d_vec3_float_fragment", "sampler2D", "highp vec3", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (GRAD, "textureprojgradoffset.sampler2d_vec3_float_vertex", "sampler2D", "highp vec3", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (GRAD, "textureprojgradoffset.sampler2d_vec4_fixed_fragment", "sampler2D", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "textureprojgradoffset.sampler2d_vec4_fixed_vertex", "sampler2D", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (GRAD, "textureprojgradoffset.sampler2d_vec4_float_fragment", "sampler2D", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (GRAD, "textureprojgradoffset.sampler2d_vec4_float_vertex", "sampler2D", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (SHADOW, "textureprojgradoffset.sampler2dshadow_fragment", "sampler2DShadow", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (SHADOW, "textureprojgradoffset.sampler2dshadow_vertex", "sampler2DShadow", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(-8, 7))"),
    (OTHER_DIM, "textureprojgradoffset.sampler3d_fixed_fragment", "sampler3D", "highp vec4", "vec3", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureprojgradoffset.sampler3d_fixed_vertex", "sampler3D", "highp vec4", "vec3", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureprojgradoffset.sampler3d_float_fragment", "sampler3D", "highp vec4", "vec3", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(3, -8, 7))"),
    (OTHER_DIM, "textureprojgradoffset.sampler3d_float_vertex", "sampler3D", "highp vec4", "vec3", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(7, 3, -8))"),
    (GRAD, "textureprojgradoffset.usampler2d_vec3_fragment", "usampler2D", "highp vec3", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (GRAD, "textureprojgradoffset.usampler2d_vec3_vertex", "usampler2D", "highp vec3", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (GRAD, "textureprojgradoffset.usampler2d_vec4_fragment", "usampler2D", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (GRAD, "textureprojgradoffset.usampler2d_vec4_vertex", "usampler2D", "highp vec4", "vec2", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec2(7, -8))"),
    (OTHER_DIM, "textureprojgradoffset.usampler3d_fragment", "usampler3D", "highp vec4", "vec3", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(3, -8, 7))"),
    (OTHER_DIM, "textureprojgradoffset.usampler3d_vertex", "usampler3D", "highp vec4", "vec3", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(7, 3, -8))"),
    (SHADOW, "textureprojlod.sampler2dshadow_fragment", "sampler2DShadow", "highp vec4", "", "textureProjLod(u_sampler, {c}, {l})"),
    (SHADOW, "textureprojlod.sampler2dshadow_vertex", "sampler2DShadow", "highp vec4", "", "textureProjLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureprojlod.sampler3d_fixed_fragment", "sampler3D", "highp vec4", "", "textureProjLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureprojlod.sampler3d_fixed_vertex", "sampler3D", "highp vec4", "", "textureProjLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureprojlod.sampler3d_float_fragment", "sampler3D", "highp vec4", "", "textureProjLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureprojlod.sampler3d_float_vertex", "sampler3D", "highp vec4", "", "textureProjLod(u_sampler, {c}, {l})"),
    (OTHER_DIM, "textureprojlodoffset.isampler3d_fragment", "isampler3D", "highp vec4", "", "textureProjLodOffset(u_sampler, {c}, {l}, ivec3(3, -8, 7))"),
    (SHADOW, "textureprojlodoffset.sampler2dshadow_fragment", "sampler2DShadow", "highp vec4", "", "textureProjLodOffset(u_sampler, {c}, {l}, ivec2(-8, 7))"),
    (SHADOW, "textureprojlodoffset.sampler2dshadow_vertex", "sampler2DShadow", "highp vec4", "", "textureProjLodOffset(u_sampler, {c}, {l}, ivec2(-8, 7))"),
    (OTHER_DIM, "textureprojlodoffset.sampler3d_fixed_fragment", "sampler3D", "highp vec4", "", "textureProjLodOffset(u_sampler, {c}, {l}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureprojlodoffset.sampler3d_fixed_vertex", "sampler3D", "highp vec4", "", "textureProjLodOffset(u_sampler, {c}, {l}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureprojlodoffset.sampler3d_float_fragment", "sampler3D", "highp vec4", "", "textureProjLodOffset(u_sampler, {c}, {l}, ivec3(7, 3, -8))"),
    (OTHER_DIM, "textureprojlodoffset.usampler3d_fragment", "usampler3D", "highp vec4", "", "textureProjLodOffset(u_sampler, {c}, {l}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureprojoffset.isampler3d_vertex", "isampler3D", "highp vec4", "", "textureProjOffset(u_sampler, {c}, ivec3(7, 3, -8))"),
    (SHADOW, "textureprojoffset.sampler2dshadow_bias_fragment", "sampler2DShadow", "highp vec4", "", "textureProjOffset(u_sampler, {c}, ivec2(-8, 7), {l})"),
    (SHADOW, "textureprojoffset.sampler2dshadow_fragment", "sampler2DShadow", "highp vec4", "", "textureProjOffset(u_sampler, {c}, ivec2(7, -8))"),
    (SHADOW, "textureprojoffset.sampler2dshadow_vertex", "sampler2DShadow", "highp vec4", "", "textureProjOffset(u_sampler, {c}, ivec2(-8, 7))"),
    (OTHER_DIM, "textureprojoffset.sampler3d_fixed_vertex", "sampler3D", "highp vec4", "", "textureProjOffset(u_sampler, {c}, ivec3(-8, 7, 3))"),
    (OTHER_DIM, "textureprojoffset.sampler3d_float_vertex", "sampler3D", "highp vec4", "", "textureProjOffset(u_sampler, {c}, ivec3(3, -8, 7))"),
    (OTHER_DIM, "textureprojoffset.usampler3d_vertex", "usampler3D", "highp vec4", "", "textureProjOffset(u_sampler, {c}, ivec3(-8, 7, 3))"),
    (SIZE_ANSWER, "texturesize.isampler2d_fragment", "isampler2D", "", "", "size"),
    (SIZE_ANSWER, "texturesize.isampler2d_vertex", "isampler2D", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.isampler2darray_fragment", "isampler2DArray", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.isampler2darray_vertex", "isampler2DArray", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.isampler3d_fragment", "isampler3D", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.isampler3d_vertex", "isampler3D", "", "", "size"),
    (SIZE_ANSWER, "texturesize.isamplercube_fragment", "isamplerCube", "", "", "size"),
    (SIZE_ANSWER, "texturesize.isamplercube_vertex", "isamplerCube", "", "", "size"),
    (SIZE_ANSWER, "texturesize.sampler2d_fixed_fragment", "sampler2D", "", "", "size"),
    (SIZE_ANSWER, "texturesize.sampler2d_fixed_vertex", "sampler2D", "", "", "size"),
    (SIZE_ANSWER, "texturesize.sampler2d_float_fragment", "sampler2D", "", "", "size"),
    (SIZE_ANSWER, "texturesize.sampler2d_float_vertex", "sampler2D", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler2darray_fixed_fragment", "sampler2DArray", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler2darray_fixed_vertex", "sampler2DArray", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler2darray_float_fragment", "sampler2DArray", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler2darray_float_vertex", "sampler2DArray", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler2darrayshadow_fragment", "sampler2DArrayShadow", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler2darrayshadow_vertex", "sampler2DArrayShadow", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler3d_fixed_fragment", "sampler3D", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler3d_fixed_vertex", "sampler3D", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler3d_float_fragment", "sampler3D", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.sampler3d_float_vertex", "sampler3D", "", "", "size"),
    (SIZE_ANSWER, "texturesize.samplercube_fixed_fragment", "samplerCube", "", "", "size"),
    (SIZE_ANSWER, "texturesize.samplercube_fixed_vertex", "samplerCube", "", "", "size"),
    (SIZE_ANSWER, "texturesize.samplercube_float_fragment", "samplerCube", "", "", "size"),
    (SIZE_ANSWER, "texturesize.samplercube_float_vertex", "samplerCube", "", "", "size"),
    (SIZE_ANSWER, "texturesize.usampler2d_fragment", "usampler2D", "", "", "size"),
    (SIZE_ANSWER, "texturesize.usampler2d_vertex", "usampler2D", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.usampler2darray_fragment", "usampler2DArray", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.usampler2darray_vertex", "usampler2DArray", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.usampler3d_fragment", "usampler3D", "", "", "size"),
    (SIZE_3D_ARRAY, "texturesize.usampler3d_vertex", "usampler3D", "", "", "size"),
    (SIZE_ANSWER, "texturesize.usamplercube_fragment", "usamplerCube", "", "", "size"),
    (SIZE_ANSWER, "texturesize.usamplercube_vertex", "usamplerCube", "", "", "size"),
];

/// dEQP's vertex and fragment sources for `row`.
fn sources(row: &Row) -> (String, String) {
    let &(_, name, sampler, cpt, gt, expr) = row;
    let vtx = name.ends_with("_vertex");
    if expr == "size" {
        let n = if sampler.contains("3D") || sampler.contains("Array") { 3 } else { 2 };
        let decl =
            format!("uniform highp {sampler} u_sampler;\nuniform highp ivec{n} u_texSize;\nuniform highp int u_lod;\n");
        let test =
            "(textureSize(u_sampler, u_lod) == u_texSize ? vec4(1.0, 1.0, 1.0, 1.0) : vec4(0.0, 0.0, 0.0, 1.0));\n";
        let mut v = String::from("#version 300 es\nin highp vec4 a_position;\n");
        let mut f = String::from("#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n");
        if vtx {
            v += "out mediump vec4 v_color;\n";
            v += &decl;
            f += "in mediump vec4 v_color;\n";
        } else {
            f += &decl;
        }
        v += "void main()\n{\n";
        f += "void main()\n{\n";
        if vtx {
            v += "    v_color = ";
            v += test;
            f += "    o_color = v_color;\n";
        } else {
            f += "    o_color = ";
            f += test;
        }
        v += "    gl_Position = a_position;\n}\n";
        f += "}\n";
        return (v, f);
    }
    let (cp, ct) = cpt.split_once(' ').expect("precision and type");
    let (grad, lod) = (expr.contains("{x}"), expr.contains("{l}"));
    let shadow = sampler.contains("Shadow");
    let names: [(&str, &str); 4] = if vtx {
        [("{c}", "a_in0"), ("{x}", "a_in1"), ("{y}", "a_in2"), ("{l}", "a_in1")]
    } else {
        [("{c}", "v_texCoord"), ("{x}", "v_gradX"), ("{y}", "v_gradY"), ("{l}", "v_lodBias")]
    };
    let call = names.iter().fold(expr.to_string(), |s, (k, n)| s.replace(k, n));
    let mut v = format!("#version 300 es\nin highp vec4 a_position;\nin {cp} {ct} a_in0;\n");
    if grad {
        v += &format!("in {cp} {gt} a_in1;\nin {cp} {gt} a_in2;\n");
    } else if lod {
        v += &format!("in {cp} float a_in1;\n");
    }
    let mut f = String::from("#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n");
    if vtx {
        v += "out mediump vec4 v_color;\n";
        f += "in mediump vec4 v_color;\n";
    } else {
        v += &format!("out {cp} {ct} v_texCoord;\n");
        f += &format!("in {cp} {ct} v_texCoord;\n");
        if grad {
            v += &format!("out {cp} {gt} v_gradX;\nout {cp} {gt} v_gradY;\n");
            f += &format!("in {cp} {gt} v_gradX;\nin {cp} {gt} v_gradY;\n");
        }
        if lod {
            v += &format!("out {cp} float v_lodBias;\n");
            f += &format!("in {cp} float v_lodBias;\n");
        }
    }
    let uniforms =
        format!("uniform highp {sampler} u_sampler;\nuniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n");
    let op = format!("vec4({call}{};\n", if shadow { ", 0.0, 0.0, 1.0)" } else { ")*u_scale + u_bias" });
    if vtx {
        v += &uniforms;
    } else {
        f += &uniforms;
    }
    v += "\nvoid main()\n{\n\tgl_Position = a_position;\n";
    f += "\nvoid main()\n{\n";
    if vtx {
        v += &format!("\tv_color = {op}");
        f += "\to_color = v_color;\n";
    } else {
        f += &format!("\to_color = {op}");
        v += "\tv_texCoord = a_in0;\n";
        if grad {
            v += "\tv_gradX = a_in1;\n\tv_gradY = a_in2;\n";
        } else if lod {
            v += "\tv_lodBias = a_in1;\n";
        }
    }
    v += "}\n";
    f += "}\n";
    (v, f)
}

/// Compile `row`'s program and hand it, with the fragment shader's
/// uniforms `(name, dword offset)`, to `then`.
fn with_program<R>(row: &Row, then: impl FnOnce(&V3dProgram<'_>, &[(&str, u16)]) -> R) -> Result<R, String> {
    let (vs, fs) = sources(row);
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let vs = a.alloc_str(&vs).unwrap();
    let fs = a.alloc_str(&fs).unwrap();
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, vs).map_err(|e| format!("vertex: {}", e.msg))?;
    let f = lower::compile_to_ir(&a, sema::Stage::Fragment, fs).map_err(|e| format!("fragment: {}", e.msg))?;
    let p = compile_program(&v.module, &f.module, Prim::Triangles, Target { vpm_size: 65536 }, &a)
        .map_err(|e| format!("program: {e:?}"))?;
    let block: Vec<(&str, u16)> = f.module.uniforms.iter().map(|u| (u.name, u.dword_off)).collect();
    Ok(then(&p, &block))
}

/// The rows the board refused (`want` true) or the size-answer rows
/// (`want` false) that the V3D does not build, with the error.
fn not_built(refused: bool) -> (usize, Vec<String>) {
    let rows: Vec<&Row> = CASES.iter().filter(|r| (r.0 != SIZE_ANSWER) == refused).collect();
    let bad = rows.iter().filter_map(|r| with_program(r, |_, _| ()).err().map(|e| format!("{}: {e}", r.1))).collect();
    (rows.len(), bad)
}

#[test]
fn the_table_is_deqps_sources() {
    /* FNV-1a 64 over every row's vertex then fragment source, in table
     * order: the same digest over the <ShaderSource> texts of the host run
     * at c0dba023 (147,748 bytes) */
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut bytes = 0;
    for row in &CASES {
        let (v, f) = sources(row);
        bytes += v.len() + f.len();
        for b in v.bytes().chain(f.bytes()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    assert_eq!((bytes, h), (147_748, 0x7167_d490_04db_1577), "dEQP's sources, byte for byte");
    let names: Vec<&str> = CASES.iter().map(|r| r.1).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(names, sorted, "sorted, no case twice");
    let count = |b: Board| CASES.iter().filter(|r| r.0 == b).count();
    assert_eq!(
        [count(OTHER_DIM), count(GRAD), count(SHADOW), count(SIZE_3D_ARRAY), count(SIZE_ANSWER)],
        [174, 55, 31, 18, 16],
        "the board's reasons at b1b5b845"
    );
}

#[test]
fn the_board_refused_programs_build() {
    let (n, bad) = not_built(true);
    assert_eq!(n, 278);
    assert!(bad.is_empty(), "{} of {n} still refused:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn the_size_answer_programs_build() {
    let (n, bad) = not_built(false);
    assert_eq!(n, 16);
    assert!(bad.is_empty(), "{} of {n} refused:\n{}", bad.len(), bad.join("\n"));
}

/// dEQP's `TextureSizeCase` table (es3fShaderTextureFunctionTests.cpp
/// 1366-1411): texture size, lod, base level, expected size.
const SIZES: [([i32; 3], i32, i32, [i32; 3]); 36] = [
    ([1, 2, 1], 1, 0, [1, 1, 1]),
    ([1, 2, 1], 0, 0, [1, 2, 1]),
    ([1, 3, 2], 0, 0, [1, 3, 2]),
    ([1, 3, 2], 1, 0, [1, 1, 1]),
    ([100, 31, 18], 0, 0, [100, 31, 18]),
    ([100, 31, 18], 1, 0, [50, 15, 9]),
    ([100, 31, 18], 2, 0, [25, 7, 4]),
    ([100, 31, 18], 3, 0, [12, 3, 2]),
    ([100, 31, 18], 4, 0, [6, 1, 1]),
    ([100, 31, 18], 5, 0, [3, 1, 1]),
    ([100, 31, 18], 6, 0, [1, 1, 1]),
    ([100, 128, 32], 0, 0, [100, 128, 32]),
    ([100, 128, 32], 1, 0, [50, 64, 16]),
    ([100, 128, 32], 2, 0, [25, 32, 8]),
    ([100, 128, 32], 3, 0, [12, 16, 4]),
    ([100, 128, 32], 4, 0, [6, 8, 2]),
    ([100, 128, 32], 5, 0, [3, 4, 1]),
    ([100, 128, 32], 6, 0, [1, 2, 1]),
    ([100, 128, 32], 7, 0, [1, 1, 1]),
    ([128, 64, 32], 0, 0, [128, 64, 32]),
    ([128, 64, 32], 1, 0, [64, 32, 16]),
    ([128, 64, 32], 2, 0, [32, 16, 8]),
    ([128, 64, 32], 3, 0, [16, 8, 4]),
    ([128, 64, 32], 4, 0, [8, 4, 2]),
    ([128, 64, 32], 5, 0, [4, 2, 1]),
    ([128, 64, 32], 6, 0, [2, 1, 1]),
    ([128, 64, 32], 7, 0, [1, 1, 1]),
    ([1, 1, 1], 0, 0, [1, 1, 1]),
    ([64, 64, 64], 0, 0, [64, 64, 64]),
    ([64, 64, 64], 1, 0, [32, 32, 32]),
    ([64, 64, 64], 2, 0, [16, 16, 16]),
    ([64, 64, 64], 3, 0, [8, 8, 8]),
    ([64, 64, 64], 4, 0, [4, 4, 4]),
    // with lod base
    ([100, 31, 18], 3, 1, [6, 1, 1]),
    ([128, 64, 32], 3, 1, [8, 4, 2]),
    ([64, 64, 64], 1, 1, [16, 16, 16]),
];

/// Run `p`'s fragment program with `u_texSize` = `want`, `u_lod` = `lod`
/// and the size words `words` (width, height, depth, layers); the first TLB
/// pair's lane 0 and the second's.
fn run_size(p: &V3dProgram<'_>, block: &[(&str, u16)], words: [u32; 4], want: [i32; 3], lod: i32) -> (u32, u32) {
    let off = |n: &str| usize::from(block.iter().find(|u| u.0 == n).unwrap_or_else(|| panic!("no {n}")).1);
    let mut dwords = [0u32; 8];
    for (i, w) in want.iter().enumerate() {
        dwords[off("u_texSize") + i] = *w as u32;
    }
    dwords[off("u_lod")] = lod as u32;
    let stream: Vec<u32> =
        p.fs.code
            .uniforms
            .iter()
            .map(|u| match u.contents {
                0 => u.data,
                QUNIFORM_UNIFORM => dwords[u.data as usize],
                QUNIFORM_TEXTURE_WIDTH => words[0],
                QUNIFORM_TEXTURE_HEIGHT => words[1],
                QUNIFORM_TEXTURE_DEPTH => words[2],
                QUNIFORM_TEXTURE_ARRAY_SIZE => words[3],
                k => panic!("uniform contents {k} not modelled here"),
            })
            .collect();
    let inputs = FsInputs {
        w: [1.0f32.to_bits(); LANES],
        w_centroid: [1.0f32.to_bits(); LANES],
        z: [0; LANES],
        x: [0; LANES],
        y: [0; LANES],
        back_facing: [false; LANES],
        varyings: Vec::new(),
    };
    let env = Env { threads: p.fs.threads, ..Env::default() };
    let o = sim::run(p.fs.code.words, &stream, &Inputs::Fragment(Box::new(inputs)), &env).expect("the run");
    (o.tlb[0].value[0].expect("r, g"), o.tlb[1].value[0].expect("b, a"))
}

#[test]
fn texture_size_answers_deqps_sizes() {
    /* f16 1.0 in both halves: white; the TLB takes mediump as f16 pairs */
    const WHITE: (u32, u32) = (0x3c00_3c00, 0x3c00_3c00);
    let mut runs = 0;
    for row in CASES.iter().filter(|r| r.5 == "size" && r.1.ends_with("_fragment")) {
        let sampler = row.2;
        let (cube, vol, array) = (sampler.contains("Cube"), sampler.contains("3D"), sampler.contains("Array"));
        with_program(row, |p, block| {
            for (size, lod, base, expected) in SIZES {
                let [w, h, d] = size;
                /* dEQP's skips (testTextureSize): a cube only square, a 2D
                 * or 2D array only where a side is left at lod + base */
                if cube && w != h {
                    continue;
                }
                if !cube && !vol && (w >> (lod + base)) == 0 && (h >> (lod + base)) == 0 {
                    continue;
                }
                let minify = |x: i32| (x >> base).max(1) as u32;
                /* the size words at the bind's base level (src/v3d/backend.rs
                 * texture_units); a 2D array's layers are never minified */
                let words = [minify(w), minify(h), if vol { minify(d) } else { 1 }, if array { d as u32 } else { 1 }];
                let want = if array { [expected[0], expected[1], d] } else { expected };
                let tag = format!("{}: {size:?} lod {lod} base {base}", row.1);
                assert_eq!(run_size(p, block, words, want, lod), WHITE, "{tag}: dEQP's size answers white");
                for lane in 0..if vol || array { 3 } else { 2 } {
                    let mut off = want;
                    off[lane] += 1;
                    assert_ne!(run_size(p, block, words, off, lod), WHITE, "{tag}: lane {lane} one off is not white");
                }
                runs += 1;
            }
        })
        .unwrap_or_else(|e| panic!("{}: {e}", row.1));
    }
    assert!(runs > 300, "{runs} size runs");
}
