<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR: the mat3/mat4 transform_feedback.array_element shaders exceed the varying limit

The dEQP-GLES3 `transform_feedback.array_element.{separate,interleaved}.*.*_mat3*`
and `*_mat4*` fragment shaders read 21 or 28 varying vectors. That is more than
the PowerVR can iterate (16) and more than the GL reports (MAX_VARYING_VECTORS
15). The refusal is legitimate. The defect was that it came at compile
(`Usc(TooManyFragmentVaryings)`), where dEQP expects a link failure; since
the fix of section 3 the fragment shader compiles and the link refuses the
program. This note explains why, gives the boundary that
`tests/pvr_tf_mat_varyings.rs` pins, and describes the fix.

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
`vec4`s compiles to code, and one reading 17 waits for the link, which refuses
it (section 3).

## 3. The fix: the refusal at link

On the vertex side the pattern already existed. A vertex shader that declares
more attribute locations than the hardware has compiles to a record with no
code (`layout_at_link`, `deferred_vertex` in `src/shaderc/online/codegen.rs`).
The link then decides: for these shapes the GL link has more attributes than
locations, which `attribs_unfit` in `src/gl/program.rs` refuses. The fragment
side now does the same, in the PowerVR back end alone (the commit
"pvr online: transform_feedback array_element mat3/mat4 varyings link", after
the pin 9dc82bbd0):

1. `compile_powervr` (`src/shaderc/online/codegen.rs`) turns the chain's
   `TooManyFragmentVaryings` for a fragment shader with no blend key into
   `deferred_fragment`: a record with no code, no varying rows and
   `layout_at_link` set. `layout_at_link` is reused for the fragment stage
   rather than a new `ShcShader` field (the C layout is pinned by
   `src/abi_layout.rs`); its doc comment in `src/core/shaderc.rs` names the
   fragment meaning. The GL core reads the field only on the vertex shader
   (`link_attrib_layout`), so `src/gl` needs no change. glCompileShader
   reports COMPILE_STATUS true.
2. `online_link` (`src/shaderc/online/backend.rs`), before the source-level
   rules, refuses a program whose fragment shader has `layout_at_link`: -EINVAL
   and the log "the fragment shader reads more varying vectors than the
   PowerVR iterates (16; GL_MAX_VARYING_VECTORS is 15)". The fix site is
   `online_link`, not `link_by_sources`: the latter is reached only past the
   precompiled verdict and recompiles the fragment shader with its zero list,
   which would hit the same limit again. `pvr_vs_for_fragment` builds no
   program vertex shader for such a fragment shader (it returns 1).

For the dEQP shapes the GL link already fails earlier, in
`link_attrib_layout` (22 or 29 attributes against MAX_VERTEX_ATTRIBS 16), so
the program's log names MAX_VERTEX_ATTRIBS and `isProgramSupported` makes the
case NotSupported, the verdict to expect for every mat3/mat4 array_element
case on the board (AM62P tree row 45). `online_link`'s check is the refusal
for a pair whose attributes fit (the 17-`vec4` fragment shader of the test).
Each captured varying keeps its declaration in both stages (`v_varA[3]` at
location 0, `v_varB[4]` at 3 x C, R components a column), which the test
reads from the front end's reflection.

Not done: `reflect::varying_budget` still returns early for every ES 3.00
pair (the `vs.es3() || fs.es3()` test in `src/shaderc/online/reflect.rs`), so
the GLSL ES 3.00 section 11 count is still not a link rule of its own; the
record is what refuses. Packing a mat3x2 or mat4x2 array's vec2 columns two to
a row would bring some shapes under 16, but no ES 3.0 program needs it (they
all exceed MAX_VERTEX_ATTRIBS).
