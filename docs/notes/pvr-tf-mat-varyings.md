<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR: the mat3/mat4 transform_feedback.array_element shaders exceed the varying limit

The dEQP-GLES3 `transform_feedback.array_element.{separate,interleaved}.*.*_mat3*`
and `*_mat4*` fragment shaders read 21 or 28 varying vectors. That is more than
the PowerVR can iterate (16) and more than the GL reports (MAX_VARYING_VECTORS
15). The refusal is legitimate. The defect is that it comes at compile
(`Usc(TooManyFragmentVaryings)`), where dEQP expects a link failure. This note
explains why, gives the boundary that `tests/pvr_tf_mat_varyings.rs` pins, and
describes the fix, which lies outside the PowerVR back end.

## 1. The shapes

`ArrayElementCase` (VK-GL-CTS `modules/gles3/functional/es3fTransformFeedbackTests.cpp:1498-1509`)
declares `v_varA[3]` and `v_varB[4]` of the case's type. `genShaderSources`
(:354-458) gives the vertex shader one attribute per column of every element,
and gives the fragment shader a read of every column. The buffer mode
(separate or interleaved) only names the captured elements at link, so both
groups compile the same sources. So a matCxR case reads 7 x C vectors and
declares 1 + 7 x C attributes:

| types | varying vectors read | attributes |
| --- | --- | --- |
| mat2, mat2x3, mat2x4 | 14 | 15 |
| mat3x2, mat3, mat3x4 | 21 | 22 |
| mat4x2, mat4x3, mat4 | 28 | 29 |

The mat3 and mat4 rows exceed MAX_VERTEX_ATTRIBS (16). With a link failure,
dEQP's `isProgramSupported` (:254-277) counts the attributes and reports
NotSupported (:1034-1035). A compile failure is reported as "Compile failed"
(:1043), and that makes the case a Fail.

## 2. Where the limit is and why it is real

`build_fragment_with` in `src/shaderc/online/powervr/chain.rs` (the
`listed.len() > comps.len()` test) lists one iterator per varying vector the
fragment shader reads. A matrix column and an array element each count as one.
It refuses more than 16, and the 16 is not an arbitrary table size:

- the record (`ShcShader::varyings`, `src/core/shaderc.rs`) holds 16 rows, and
  the PDS coefficient program iterates at most 16
  (`PVR_PDS_COEFF_MAX_VARYINGS`);
- the `ditr` coefficient offset reaches 252 coefficients, 16 per vec4
  (`src/core/gl_limits.rs`, the PowerVR `MAX_VARYING_VECTORS` comment).

Reading 21 or 28 vectors cannot be built, whatever the packing. The mat2
shapes (14 vectors) compile, and the vertex and fragment records carry the
same 14 rows, packed from vertex-output dword 4. A fragment shader reading 16
`vec4`s compiles, and one reading 17 is refused.

## 3. The fix: the refusal at link

On the vertex side the pattern already exists. A vertex shader that declares
more attribute locations than the hardware has compiles to a record with no
code (`layout_at_link`, `deferred_vertex` in `src/shaderc/online/codegen.rs`).
The link then decides. For these shapes the GL link has more attributes than
locations, which `attribs_unfit` in `src/gl/program.rs` refuses (read from the
code, not run with these sources). The fragment side has no
such path. The fix:

1. In the PowerVR compile (`src/shaderc/online/codegen.rs`), a fragment shader
   whose chain refuses with `TooManyFragmentVaryings` compiles to a record
   with no code and a marker saying the link must refuse it (a new
   `ShcShader` field or a reuse of `layout_at_link` for the fragment stage,
   in `src/core/shaderc.rs`).
2. `link_online` / `link_by_sources` (`src/shaderc/online/backend.rs`) refuse
   that record as a link error naming MAX_VARYING_VECTORS. Better still,
   `reflect::varying_budget` gains the GLSL ES 3.00 section 11 count (inputs
   and outputs counted apart, flat and smooth in separate rows), so the rule
   rather than the record refuses. Today it passes every ES 3.00 pair
   (`src/shaderc/online/reflect.rs`, the `vs.es3() || fs.es3()` early return).

The verdict to expect afterwards is NotSupported for every mat3/mat4
array_element case. The `*_fragment_is_refused_*` assertions of
`tests/pvr_tf_mat_varyings.rs` then flip to "compiles".
