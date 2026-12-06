<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the expected dEQP-GLES2 refusals, by mustpass group

Date 2026-11-07. Plan #327 item `mali-gles2-forecast`, for the first
dEQP-GLES2 run of the `gpu-mali` back end on the NanoPC-T6 (issues #20 and
#7). A forecast made before any board result, from the source alone: no board
run, `gh` was not run, no file but this note changed.

**Derived from main `0a922ae299ce`** (`tools/cts/imx8mp-gles3-merge.py merges
Armadillo-X2 three-word rows`). `src/mali/`, `src/shaderc/online/mali/` and
`tools/cts/gles2-mustpass.txt` are byte-identical in the main tip `81bfac76`
that `0a922ae2` is an ancestor of, so the counts hold there too. When
`src/mali/**` or `src/shaderc/online/mali/**` move, the causes (section 2)
move with them; the counts are only as old as that commit.

**Measured baseline: the first whole tree on the board** (2026-11-12/13, the
seven `tools/cts/log/*-t6-gles2-*` slices from main `a50d87b5`, `1bd2074f`,
`4ecefc7b` and `9b5daae8`; `mali-deqp-tally.py --tally` over those seven
slices gives the tables this note cites): 5,260 Pass, 10,898 Fail, 971
NotSupported, 33 ResourceError, 3 QualityWarning, 0 Lost. Forecast: 5,970
pass. No chunk hung, crashed or faulted. Section 2's "measured" column and
section 6 set that measurement against the forecast; sections 1 to 5 are the
forecast as it was made.

The current result, with each case's own refusal, is
`docs/es2-cts-failures.md` section M.
This note is not redone for it; the per-case list there replaces the
forecast as the work order.

## What this is for

Plan #309 owns the back end's *known refusals*: what the Mali back end or its
shader compiler rejects on purpose with a named error. The board results will
show many non-Pass cases. This note lets the tally tell (a) a refusal that is
already known and owned from (b) a new failure cause that needs a new issue
(section 4). It is a forecast, not a measurement: it says which *class* of
refusal a group will hit, not which of the compiler's ~60 `MaliError` variants
the first refusal will be (the compiler stops at the first gap). Every count
below is the count of mustpass names matched by the rules of section 5; the
rules are what the forecast stands on, and the board decides.

## 1. By mustpass group

Group level as the tree tables use it: the top-level group, and
`fragment_ops.*`, `shaders.*`, `texture.*` by their second level. 17,165
cases, 76 groups. Columns: **pass** = likely pass; **refused** = a named
refusal is expected (the causes of section 2); **hang** = hang-risk
(section 3); **fail** = a known FAIL, not a refusal (section 2, cause
`MATRIX_ATTRIB`).

| group | cases | pass | refused | hang | fail | refused by cause |
|---|---:|---:|---:|---:|---:|---|
| `attribute_location` | 57 | 33 | 0 | 0 | 24 | |
| `buffer` | 49 | 49 | 0 | 0 | 0 | |
| `clip_control` | 8 | 8 | 0 | 0 | 0 | |
| `clipping` | 602 | 602 | 0 | 0 | 0 | |
| `color_clear` | 19 | 19 | 0 | 0 | 0 | |
| `debug_marker` | 3 | 3 | 0 | 0 | 0 | |
| `default_vertex_attrib` | 40 | 24 | 0 | 0 | 16 | |
| `depth_range` | 28 | 28 | 0 | 0 | 0 | |
| `depth_stencil_clear` | 11 | 11 | 0 | 0 | 0 | |
| `dither` | 20 | 20 | 0 | 0 | 0 | |
| `draw` | 101 | 101 | 0 | 0 | 0 | |
| `extensions` | 1 | 1 | 0 | 0 | 0 | |
| `fbo` | 709 | 709 | 0 | 0 | 0 | |
| `flush_finish` | 5 | 5 | 0 | 0 | 0 | |
| `fragment_ops.blend` | 1060 | 215 | 845 | 0 | 0 | BLEND_SHADER 845 |
| `fragment_ops.depth` | 8 | 8 | 0 | 0 | 0 | |
| `fragment_ops.depth_stencil` | 621 | 621 | 0 | 0 | 0 | |
| `fragment_ops.interaction` | 100 | 100 | 0 | 0 | 0 | |
| `fragment_ops.random` | 100 | 100 | 0 | 0 | 0 | |
| `fragment_ops.scissor` | 17 | 17 | 0 | 0 | 0 | |
| `fragment_ops.stencil` | 17 | 17 | 0 | 0 | 0 | |
| `implementation_limits` | 16 | 16 | 0 | 0 | 0 | |
| `lifetime` | 33 | 33 | 0 | 0 | 0 | |
| `light_amount` | 19 | 0 | 19 | 0 | 0 | ARITH 19 |
| `multisample` | 16 | 16 | 0 | 0 | 0 | |
| `multisampled_render_to_texture` | 1 | 1 | 0 | 0 | 0 | |
| `negative_api` | 246 | 246 | 0 | 0 | 0 | |
| `polygon_offset` | 10 | 10 | 0 | 0 | 0 | |
| `prerequisite` | 3 | 3 | 0 | 0 | 0 | |
| `rasterization` | 52 | 52 | 0 | 0 | 0 | |
| `read_pixels` | 8 | 8 | 0 | 0 | 0 | |
| `render_target` | 1 | 1 | 0 | 0 | 0 | |
| `renderer` | 1 | 1 | 0 | 0 | 0 | |
| `shader_api` | 38 | 38 | 0 | 0 | 0 | |
| `shaders.algorithm` | 4 | 0 | 4 | 0 | 0 | CONTROL_FLOW 4 |
| `shaders.builtin_variable` | 22 | 0 | 22 | 0 | 0 | INT_VALUE 16, SPECIAL_INPUT 4, FS_OPERAND 2 |
| `shaders.conditionals` | 41 | 20 | 21 | 0 | 0 | CONTROL_FLOW 21 |
| `shaders.constant_expressions` | 462 | 0 | 462 | 0 | 0 | ARITH 430, FS_OPERAND 32 |
| `shaders.constants` | 79 | 0 | 79 | 0 | 0 | FS_OPERAND 63, INT_VALUE 16 |
| `shaders.conversions` | 524 | 54 | 470 | 0 | 0 | INT_VALUE 400, FS_OPERAND 70 |
| `shaders.declarations` | 6 | 6 | 0 | 0 | 0 | |
| `shaders.discard` | 25 | 0 | 25 | 0 | 0 | DISCARD_FORM 25 |
| `shaders.fragdata` | 7 | 1 | 6 | 0 | 0 | FRAG_OUTPUT 6 |
| `shaders.function` | 4 | 0 | 4 | 0 | 0 | CONTROL_FLOW 4 |
| `shaders.functions` | 256 | 83 | 173 | 0 | 0 | FS_OPERAND 131, CONTROL_FLOW 22, INT_VALUE 16, ARITH 4 |
| `shaders.indexing` | 568 | 0 | 568 | 0 | 0 | INDEXED_LOCAL 472, VARYING_FORM 64, UNIFORM_INDEXED 32 |
| `shaders.invalid_implicit_conversions` | 256 | 256 | 0 | 0 | 0 | |
| `shaders.invariance` | 36 | 0 | 36 | 0 | 0 | INVARIANT 36 |
| `shaders.keywords` | 95 | 95 | 0 | 0 | 0 | |
| `shaders.linkage` | 49 | 23 | 26 | 0 | 0 | UNIFORM_TYPE 26 |
| `shaders.loops` | 625 | 0 | 417 | 208 | 0 | LOOP_VERTEX 312, LOOP_FORM 105 |
| `shaders.matrix` | 738 | 0 | 738 | 0 | 0 | ARITH 618, UNIFORM_TYPE 120 |
| `shaders.misc` | 2 | 0 | 2 | 0 | 0 | ARITH 2 |
| `shaders.operator` | 2949 | 0 | 2949 | 0 | 0 | ARITH 1792, INT_VALUE 1050, CONTROL_FLOW 107 |
| `shaders.preprocessor` | 516 | 516 | 0 | 0 | 0 | |
| `shaders.qualification_order` | 34 | 23 | 11 | 0 | 0 | FS_OPERAND 11 |
| `shaders.random` | 1898 | 0 | 1898 | 0 | 0 | ARITH 1098, CONTROL_FLOW 300, INT_VALUE 300, TEX_KIND 200 |
| `shaders.reserved_operators` | 24 | 24 | 0 | 0 | 0 | |
| `shaders.return` | 38 | 0 | 38 | 0 | 0 | CONTROL_FLOW 38 |
| `shaders.scoping` | 76 | 44 | 32 | 0 | 0 | FS_OPERAND 32 |
| `shaders.struct` | 102 | 0 | 102 | 0 | 0 | FS_OPERAND 42, CONTROL_FLOW 36, UNIFORM_TYPE 24 |
| `shaders.swizzles` | 648 | 0 | 648 | 0 | 0 | FS_OPERAND 648 |
| `shaders.texture_functions` | 17 | 1 | 16 | 0 | 0 | TEX_KIND 8, TEX_VERTEX 8 |
| `shading_language_version` | 1 | 1 | 0 | 0 | 0 | |
| `state_query` | 396 | 396 | 0 | 0 | 0 | |
| `texture.completeness` | 40 | 40 | 0 | 0 | 0 | |
| `texture.filtering` | 248 | 248 | 0 | 0 | 0 | |
| `texture.format` | 36 | 36 | 0 | 0 | 0 | |
| `texture.mipmap` | 112 | 88 | 24 | 0 | 0 | TEX_KIND 24 |
| `texture.size` | 74 | 74 | 0 | 0 | 0 | |
| `texture.specification` | 192 | 192 | 0 | 0 | 0 | |
| `texture.vertex` | 90 | 45 | 45 | 0 | 0 | TEX_VERTEX 45 |
| `texture.wrap` | 15 | 15 | 0 | 0 | 0 | |
| `uniform_api` | 1267 | 0 | 1267 | 0 | 0 | UNIFORM_TYPE 919, FS_OPERAND 348 |
| `vendor` | 1 | 1 | 0 | 0 | 0 | |
| `version` | 1 | 1 | 0 | 0 | 0 | |
| `vertex_arrays` | 571 | 571 | 0 | 0 | 0 | |
| **total** | **17165** | **5970** | **10947** | **208** | **40** | |

5970 + 10947 + 208 + 40 = 17165. The "likely pass" column is the weakest
claim of the note. Part of it never reaches the back end: the negative
compile tests the shared front end rejects whatever the GPU (`shaders.
invalid_implicit_conversions`, `keywords`, `reserved_operators`,
`declarations`, the `invalid` names of `preprocessor`, `functions`,
`scoping`, `conditionals`, `linkage`, `qualification_order`, and the
valid preprocessor cases that render a constant colour: 1,146 cases in the
`shaders.*` groups that are pass). The rest is GL-core work with the default dEQP shaders (a
position and a colour or texture coordinate through a varying), where the
sweep's PASS set (`bfa0fd1d8:tools/cts/RESULTS.md`, 'Mali', 132 of 256) is the
evidence: clearing, the frame, 2D and cube textures, depth/stencil, culling,
float attributes. It rests on three assumptions no board has checked:

- The GL core converts what the back end does not store natively. The back
  end takes float32 attributes only (`native_attrib_formats`,
  `src/mali/backend.rs`: `NOT_BUILT_ATTRIBUTE`), textures stored as RGBA8,
  sRGB8_A8, R32F or ETC2 (`texel_format`, `NOT_BUILT_TEXTURE_FORMAT`) and
  targets RGBA8888, XRGB8888, RGB565 or RGBA16F
  (`NOT_BUILT_TARGET_FORMAT`). `vertex_arrays` (571, byte/short/fixed
  inputs), `texture.format` (36), `texture.wrap` and `fbo` (RGBA4, RGB5_A1
  renderbuffers) are forecast to pass on the premise that the core widens
  them. If it does not, those groups move to refused with the three messages
  above (they are `src/mali` strings, not `MaliError`).
- The context has no multisampled config, so `multisample` (16) and
  `multisampled_render_to_texture` (1) run single-sampled or are reported
  NotSupported by dEQP, not refused (`NOT_BUILT_SAMPLES` takes 1 or 4).
- The default dEQP shaders of the non-shader groups are inside the compiler's
  references. `light_amount` (lighting arithmetic) is the one non-shader group
  forecast refused for its own shaders.

## 2. The refusal causes

Messages are the exact strings of `MaliError::message`
(`src/shaderc/online/mali/mod.rs`) or the named constant in `src/mali/`.
"Source" is the file and function that produces the error first (a cause may
have more producers: `grep -n 'MaliError::<Variant>'`). A compile refusal is
`-ENOTSUP` at link time, so the GL program fails to link and dEQP reports it
as a link/compile failure; a frame refusal (`mali frame:` and `mali:` strings)
is raised at the draw. The cases count is from section 1; "owner" is plan #309
for every refusal in `src/mali/**` or `src/shaderc/online/mali/**` (its scope),
"none yet" where no plan or issue is known to hold the cause. #309's own item
list was not read (no `gh`): the owner column is the scope, not a checked
assignment.

| cause | message | source | cases | measured | owner |
|---|---|---|---:|---:|---|
| `ARITH` (`MaliError::Arithmetic`) | `Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `alu32_lanes` (vertex: `vec16.rs` `chunk`) | 3963 | 1670 | plan #309 |
| `INT_VALUE` (`IntValue`) | `Valhall: an integer or boolean value is not lowered yet` | `src/shaderc/online/mali/nir.rs` `build` (vertex); `nir_fs.rs` `mask_op` (fragment) | 1798 | 5181 | plan #309 |
| `FS_OPERAND` (`FsOperandForm`) | `Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `vectorise` | 1379 | 0 | plan #309 |
| `UNIFORM_TYPE` (`UniformType`) | `Valhall: a uniform other than a float, vec2, vec3, vec4 or mat4 is not lowered yet` | `src/shaderc/online/mali/nir.rs` `build` | 1089 | 0 | plan #309 |
| `BLEND_SHADER` | `mali frame: a blend shader into a target other than RGBA8 at 1x or 4x, or one the blend shader compiler refuses, is not built yet` (`NOT_BUILT_BLEND_SHADER`; the 845 forecast and the 828 measured were with the earlier text, `a blend shader other than a constant colour's ...`; every blend shader of `fragment_ops.blend` is built since: docs/notes/mali-blend-shaders.md section 6) | `src/mali/frame.rs` `check_draw` | 845 | 828 | plan #309 |
| `CONTROL_FLOW` (`ControlFlow`) | `Valhall: control flow (if, a loop, a return before the end) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `walk` | 532 | 0 | plan #309 |
| `INDEXED_LOCAL` (`IndexedLocal`) | `Valhall: an indexed local variable is not lowered yet` | `src/shaderc/online/mali/glsl.rs` `passes` | 472 | 0 | plan #309 |
| `LOOP_VERTEX` (`LoopVertex`) | `Valhall: a loop in a vertex shader is not lowered yet` | `src/shaderc/online/mali/nir.rs` `build` | 312 | 64 | plan #309 |
| `TEX_KIND` (`TexKind`) | `Valhall: a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map, a size query) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `sampler_index` | 232 | 193 | plan #309 |
| `LOOP_FORM` (`LoopForm`) | `Valhall: a loop past Mesa's unroll limits or with two run-time breaks, or a kept loop with more than two breaks, a continue other than the step's at its top or the colour written inside, is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `walk_passes` | 105 | 59 | plan #309 |
| `VARYING_FORM` (`VaryingForm`) | `Valhall: a varying lane left unwritten is not lowered yet` | `src/shaderc/online/mali/motion.rs` `apply` | 64 | 0 | plan #309 |
| `TEX_VERTEX` (`TexVertex`) | `Valhall: a vertex shader texture look-up other than one 2D look-up at a level (a second one, a size query) is not lowered yet` | `src/shaderc/online/mali/nir.rs` `build` | 53 | 0 | plan #309 |
| `INVARIANT` (`Invariant`) | `Valhall: an invariant output (Mesa keeps its arithmetic exact, unfused) is not lowered yet` | `src/shaderc/online/mali/nir.rs` `build` | 36 | 36 | plan #309 |
| `UNIFORM_INDEXED` (`UniformIndexed`) | `Valhall: a uniform read at a run-time index other than a float array's element or a mediump fragment shader's vec4 array first in the block read once, indexed by an int uniform, is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `walk_nodes` | 32 | 0 | plan #309 |
| `DISCARD_FORM` (`DiscardForm`) | `Valhall: a discard other than a highp fragment shader's \`if (a < b) discard;\` with no else (an unconditional one, one among other statements, one under another if, a mediump shader's) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `discard` | 25 | 0 | plan #309 |
| `FRAG_OUTPUT` (`FragOutput`) | `Valhall: a fragment output other than gl_FragColor is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `layout` | 6 | 0 | plan #309 |
| `SPECIAL_INPUT` (`SpecialInput`) | `Valhall: a built-in input (gl_FragCoord, gl_FrontFacing, gl_PointCoord, gl_VertexID, gl_InstanceID) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` `layout` | 4 | 0 | plan #309 |
| `MATRIX_ATTRIB` (a FAIL, not a refusal) | none: pixels wrong. `verdict case 63 matattr: FAIL ... got 0xff800000 want 0xff804000`, matrix attribute columns 1..n read 0 | `ce0507154:tools/cts/RESULTS.md` 'Mali' (a draw, not a refusal) | 40 | 0 as a pixel FAIL | none yet (issue #32 holds the symptom) |
| `COLOUR_FORM` (`ColourForm`) | `Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` | 0 | 736 | plan #309 |
| `CONSTANT_FOLD` (`ConstantFold`) | `Valhall: a constant operation on or to a value that is not a finite normal float is not lowered yet` | `src/shaderc/online/mali/nir.rs`, `nir_fs.rs` | 0 | 708 | plan #309 |
| `VARYING_DUPLICATE` (`VaryingDuplicate`) | `Valhall: two varying lanes of equal value (Mesa's link merges them) is not lowered yet` | `src/shaderc/online/mali/nir.rs` | 0 | 602 | plan #309 |
| `VARYING_NO_ATTRIB` (`VaryingNotFromAttribute`) | `Valhall: a varying lane computed from no attribute (a constant or a uniform alone, which Mesa's link moves or rewrites) is not lowered yet` | `src/shaderc/online/mali/nir.rs`, `nir_fs.rs` | 0 | 304 | plan #309 |
| `ALGEBRAIC_FORM` (`AlgebraicForm`) | `Valhall: a shape Mesa's algebraic rules rewrite without a reference (max(x, 0.0), clamp(x, -1.0, 1.0), a negated float(bool) in a product) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` | 0 | 239 | plan #309 |
| `POSITION_LANE` (`PositionLane`) | `Valhall: a gl_Position lane left unwritten is not lowered yet` | `src/shaderc/online/mali/nir.rs` | 0 | 208 | plan #309 |
| `NEG_ZERO_SHARED` (`NegZeroShared`) | `Valhall: a -0.0 that a comparison reads through a variable, or that another value reads too (Mesa's rules make it 0.0 there), is not lowered yet` | `src/shaderc/online/mali/glsl.rs` | 0 | 196 | plan #309 |
| `UNIFORM_PRECISION` (`UniformPrecision`) | `Valhall: a vertex shader uniform that is not highp (Mesa's fp16 uniform), other than a float, vec2, vec3, vec4 or mat4 that is neither an array nor a struct member, is not lowered yet` | `src/shaderc/online/mali/nir.rs` | 0 | 175 | plan #309 |
| `TOO_MANY_LOCALS` (`TooManyLocals`) | `Valhall: a shader with more than 32 local variables is not lowered yet` | `src/shaderc/online/mali/nir.rs`, `nir_fs.rs` | 0 | 149 | plan #309 |
| `LOOP_MEDIUMP` (`LoopMediump`) | `Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` | 0 | 124 | plan #309 |
| `ARITH_CONSTANT` (`ArithConstant`) | `Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is not lowered yet` | `src/shaderc/online/mali/glsl.rs`, `nir.rs`, `nir_fs.rs` | 0 | 92 | plan #309 |
| `MIXED_PRECISION` (`MixedPrecision`) | `Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` | 0 | 28 | plan #309 (#4496) |
| `COLOUR_ZERO_HALF` (`ColourZeroHalf`) | `Valhall: a colour pair of a varying lane and 0.0 (Mesa's U16_TO_U32) is not lowered yet` | `src/shaderc/online/mali/nir_fs.rs` | 0 | 24 | plan #309 |
| `ZS_ELSEWHERE` | `mali: a depth or stencil object drawn in another framebuffer's depth/stencil pair whose buffer no longer holds it is not built yet` (`NOT_BUILT_ZS_ELSEWHERE`; the measured 35 were refused with the earlier text, `...pair is not built yet`; since ce1fa529 the 35 `fbo.render.{shared_depthbuffer,recreate_depthbuffer,recreate_stencilbuffer}.*_depth_component16_stencil_index8` cases are drawn, expected Pass, not yet confirmed on the board; only a plane whose buffer is gone is still refused, see `docs/notes/mali-zs-sharing.md`) | `src/mali/backend.rs` | 0 | 35 | plan #309 |
| **refusals** | | | **10947** | **11651** | |

The refusal cases sum to 10947: the sixteen `MaliError` rows are 10102,
plus `BLEND_SHADER` 845. `MATRIX_ATTRIB` is the 40
cases of `attribute_location` and `default_vertex_attrib` whose names carry
`mat`; they are not in the 10947.

The "measured" column is the board's first whole tree (see the baseline at
the top): the non-Pass cases of the chunks whose `yakogl-mali-exit` line
names that cause as its `first_refused`, Fail and NotSupported together
(the tally of the seven slices, by the chunk's first refusal). The library
names only the first refusal of a chunk, so a column count is where the cause
stops a
chunk first, not how many shaders it refuses; a cause with 0 may still
refuse shaders behind another. The rows from `COLOUR_FORM` down were added
from the measurement (forecast 0). The measured column sums to 11651:
10,788 compiler refusals, `BLEND_SHADER` 828 and `ZS_ELSEWHERE` 35. The 40
`MATRIX_ATTRIB` cases did not fail on pixels: 12 pass, and the 28 that fail are refused
first (`VaryingDuplicate`, `ColourZeroHalf`), or give `GL_INVALID_OPERATION`
at the draw.

The rows are the *class* a group is expected to hit. The same shader may be
refused by a sibling variant of the same family (`Arithmetic` instead of
`FsOperandForm`, `MixedPrecision` for a mediump/highp mix, `CompareForm`,
`IfForm`, `AlgebraicForm`, `FragmentTooLarge`, ...). All of those messages
end `is not lowered yet` and are plan #309's by scope; see section 4.

## 3. Hang-risk: 208 cases

All 208 are the fragment-stage loops whose bound is not a constant, in
`shaders.loops`:

| group | cases |
|---|---:|
| `do_while_dynamic_iterations.*_fragment` | 34 |
| `for_dynamic_iterations.*_fragment` | 35 |
| `while_dynamic_iterations.*_fragment` | 35 |
| `do_while_uniform_iterations.*_fragment` | 34 |
| `for_uniform_iterations.*_fragment` | 35 |
| `while_uniform_iterations.*_fragment` | 35 |
| total | 208 |

(The earlier, unrecorded forecast said "about 210"; the count by name is
208.) Why they are a risk: a highp fragment loop with a run-time bound
compiles (`loops-rt`; sweep cases 45 and 98 PASS) as a *kept* loop whose only
exit is the GLSL condition, copied from Mesa. A wrong exit leaves the shader
running until panthor's job timeout kills the group: case 104 (`divloop`) did
that on this board (`verdict case 104 divloop: FAULT work lost 2`, one
`panthor ... job timeout` per run, GPU usable afterwards;
`docs/notes/mali-loop-board-failures.md`, `docs/notes/mali-panthor-kmsg.md`).
Each such case in a dEQP chunk is therefore a possible job timeout, and the
chunk is the unit that survives it (`tools/cts/mali-deqp-run.sh`: a hang or
a fault moves the chunk to `hang` or `fault` and the board stays usable over
ssh). A mediump loop is refused first (`LoopMediump`, "a loop Mesa keeps ...
in a mediump fragment shader"), so the real number of hangs is at most 208
and likely smaller; those that are refused instead count under `LOOP_FORM`
by the rule "the first message that matches is not new" (section 4), not as
new causes. The loop cap that gl_test expects (`UNIFORM_LOOP_CAP` 4096 in
the other back ends) is described in `mali-loop-board-failures.md`; whether
the Mali back end has it at this commit is for the loop work to say, not for
this note.

The 312 vertex-stage loops (`*_vertex`) are not hang-risks: the compiler
refuses every loop in a vertex shader (`LOOP_VERTEX`). The 105 fragment
loops with constant iteration counts and the one `custom` case are counted
refused (`LOOP_FORM`: the unroll limits); a small one that fits would pass,
which is a forecast miss, not a new cause. Nothing else is a hang-risk: the
other refused groups never reach the GPU, and the likely-pass groups run
the shapes the sweep already passes. Two further places a chunk could stick
that are not forecast: a draw with a kept loop in a likely-pass group, and
panthor's own reset (see the kmsg note), both visible in the chunk's status.

## 4. Reading this against the board results

A non-Pass is a **known cause** (no new issue) when it matches a row of
section 2 by message, whatever group it falls in:

1. The case's message is a `MaliError` message (ends `is not lowered yet`,
   whichever of the ~60 variants), or one of the `src/mali/` constants
   (`mali: ...`, `mali frame: ... is not built yet`). That is #309's scope.
   If the group was forecast pass, it is a forecast miss: record it under
   the group, not as a cause. Cite the variant in the tally so that #309
   gets the count per variant.
2. A fragment loop in `shaders.loops` that ends as a chunk `hang`, `fault`
   or a `job timeout` line is the hang-risk of section 3, not a new cause,
   unless it is outside those 208 names.
3. A case of `attribute_location` or `default_vertex_attrib` with `mat` in
   its name that fails on pixels is `MATRIX_ATTRIB` (#32).

A non-Pass is a **new cause** (a new issue, one per cause) when:

- it is a Fail with no refusal message (wrong pixels, a GL error, a bad
  query) in a group forecast pass: a defect of the GL core or the frame, not
  a gap;
- it is a refusal whose message is in neither `MaliError::message` nor the
  `src/mali` constants;
- it is a crash of `deqp-gles2`, a `fault` chunk whose panthor lines name an
  MMU, firmware or GPU fault (not a job timeout), or a reset not preceded by
  a case of section 3;
- it is a `Fail` in the negative compile tests (the front end accepts what
  GLSL ES 1.00 forbids, or rejects what it allows): not Mali, a front-end
  bug on every back end.

A forecast pass that becomes a refusal moves the cases between groups of
this note, not between owners. Add the new causes to this note's table
when they are opened as issues, so that the next run reads the new list.

## 5. How the counts were made

A throwaway script (not committed) read `tools/cts/gles2-mustpass.txt` (17,165
distinct names, checked) and put every name in exactly one of four outcomes:
pass, refused with one cause, hang-risk, known FAIL. The groups of section 1
are the first one or two components after `dEQP-GLES2.functional.`. The
rules, in the order they apply:

- **Negative compile tests** (pass): any name with `invalid` or `illegal` in
  it after the group; the groups `invalid_implicit_conversions`,
  `reserved_operators`, `keywords`, `declarations`; `shaders.linkage`
  names not starting `uniform_struct`; all of `shaders.preprocessor` (valid
  preprocessor tests render a constant colour; low confidence).
- **`shaders.loops`**: `_vertex` is `LOOP_VERTEX`; a `_fragment` name with
  `dynamic_iterations` or `uniform_iterations` is hang-risk; the remaining
  fragment names (constant iterations, `custom`) are `LOOP_FORM`.
- **`shaders.operator`**: `int_compare` `INT_VALUE`; `selection` and `sequence`
  `CONTROL_FLOW`; a name with an `int`, `ivec`, `uint`, `bool` or `bvec` word
  `INT_VALUE`; the rest `ARITH`. **`shaders.random`**: `conditionals`
  `CONTROL_FLOW`, `texture` `TEX_KIND`, `scalar_conversion` `INT_VALUE`, the
  rest `ARITH`. **`shaders.matrix`**: `uniform` with `mat2` or `mat3`
  `UNIFORM_TYPE`, the rest `ARITH`. **`shaders.swizzles`**: `FS_OPERAND`.
  **`shaders.indexing`**: `varying_array` `VARYING_FORM`, `uniform_array`
  `UNIFORM_INDEXED`, the rest `INDEXED_LOCAL`. **`shaders.conversions`**,
  **`constants`**: an int/bool word `INT_VALUE`, else `FS_OPERAND`.
  **`shaders.constant_expressions`**: `builtin_functions` `ARITH`, else
  `FS_OPERAND`. **`shaders.functions`**: `control_flow` `CONTROL_FLOW`,
  `datatypes` with an int/bool word `INT_VALUE`, `overloading.builtin_*`
  `ARITH`, the rest `FS_OPERAND`. **`shaders.struct`**: `dynamic` or `loop`
  `CONTROL_FLOW`, `uniform.*` `UNIFORM_TYPE`, the rest `FS_OPERAND`.
  `conditionals`, `return`, `algorithm`, `function`: `CONTROL_FLOW`;
  `discard`: `DISCARD_FORM`; `invariance`: `INVARIANT`; `fragdata`:
  `FRAG_OUTPUT`; `texture_functions`: `TEX_VERTEX` for `_vertex`, else
  `TEX_KIND`; `builtin_variable`: `fragcoord*`, `frontfacing*`
  `SPECIAL_INPUT`, `max_*` `INT_VALUE`, else `FS_OPERAND`; `scoping`,
  `qualification_order`, `misc` and the rest: `FS_OPERAND` (`ARITH` for
  `misc`).
- **`fragment_ops.blend`**, modelled on `src/mali/blend.rs` (`needs_shader`:
  `can_fixed_function`, then the constant colour's channels differ; `builds`:
  the few shaders the back end makes). `equation_src_func_dst_func` (630):
  a case needs a blend shader when a factor is SRC_ALPHA_SATURATE, or the
  factors are neither the same base up to an invert nor ONE/ZERO (the
  `dst_color`/`src_color` pair is the 2src form and is fixed function), or
  it reads `CONSTANT_COLOR` (assumption: dEQP's blend colour has distinct
  channels, so the constant is not homogeneous). The few it needs and
  `blend::builds` makes (ADD, the factors ZERO, ONE, the constant colour or its
  inverse, one of them the constant, not the same twice) are pass; the
  rest are `BLEND_SHADER`. Result: 206 pass, 424 refused.
  `rgb_func_alpha_func` (421): all `BLEND_SHADER`, a guess: the names do
  not give the fixed side, and separate colour/alpha factors need a shader
  unless they match. `rgb_equation_alpha_equation` (9): pass (fixed
  function). The other `fragment_ops` groups are pass.
- **`texture.vertex`**: `2d` pass, `cube` `TEX_VERTEX`. Other `texture.*`
  names with `bias` or `projected`: `TEX_KIND` (24, all in `mipmap`); the
  rest pass, cube included (sweep case 113 passes a cube look-up; the
  message does list "a cube map", so a cube miss is a known cause).
- **`uniform_api`**: a name with a type word outside float, vec2, vec3, vec4,
  mat4 (int, bool, ivec, bvec, sampler, mat2, mat3) or in `random`:
  `UNIFORM_TYPE`; the rest `FS_OPERAND` (the generated value checks compare
  and branch). The `info_query` cases only need a link, so the count is an
  upper bound for refusals only if the shader reads the uniform; they are
  counted refused.
- **`light_amount`**: `ARITH`. `attribute_location` and
  `default_vertex_attrib`: a `mat` in the name is `MATRIX_ATTRIB`. All other
  groups: pass.

The largest uncertainties, in cases: `rgb_func_alpha_func` 421 (blend shader
or fixed function), `uniform_api` 1267 (link-only cases may pass), the
`shaders.operator` and `shaders.random` float cases (about 2,900 are
`ARITH` by group, some may be `FsOperandForm`, `MixedPrecision` or even
compile), and the pass forecast of the GL-core groups (section 1).

## 6. Measured against the forecast (the 2026-11-12/13 measurement)

This section, and the counts of sections 1 and 2 that it quotes (for example
`ZS_ELSEWHERE` 35 and `BLEND_SHADER` 828), are the 2026-11-12/13 measurement
of the first tree, kept as it was. Section 7 is the forecast after plan #373's
host fixes; it does not replace these lines.

The first whole tree (the baseline at the top) has 5,260 Pass against the
5,970 forecast. By section 4's rules every refusal message the board
returned is known: 19 `MaliError` variants and two `src/mali` constants
(section 2, "measured"), all plan #309's. Section 1's groups where the
measured Pass differs from the forecast pass:

| group | cases | forecast pass | measured Pass | why |
|---|---:|---:|---:|---|
| `vertex_arrays` | 571 | 571 | 0 | refused at link: `VaryingNotFromAttribute`, `VaryingDuplicate` (the default dEQP shaders) |
| `shaders.preprocessor` | 516 | 516 | 256 | 260 refused (`IntValue` and `UniformPrecision` first in their chunks) |
| `texture.filtering` | 248 | 248 | 136 | 112 refused at link (`TexKind` first) |
| `texture.specification` | 192 | 192 | 86 | 106 refused at link (`ColourForm` first) |
| `draw` | 101 | 101 | 0 | refused at link (`VaryingNotFromAttribute` first) |
| `fragment_ops.interaction` | 100 | 100 | 0 | 97 refused at link, 2 `GL_INVALID_OPERATION`, 1 `GL_OUT_OF_MEMORY` |
| `fragment_ops.random` | 100 | 100 | 0 | `GL error` 29, wrong image 71, in a chunk with 273 refusals |
| `texture.size` | 74 | 74 | 32 | 42 refused at link (`TexKind` first) |
| `fbo` | 709 | 709 | 672 | 35 `ZS_ELSEWHERE`, 2 wrong pixels (`stencil_clear.rbo_rgb565_*`) |
| `negative_api` | 246 | 246 | 213 | 9 accepted NotSupported, 24 after a refused link |
| `texture.completeness` | 40 | 40 | 19 | 21 refused at link (`TexKind` first) |
| `shaders.linkage` | 49 | 23 | 4 | 45 refused (`UniformPrecision` first) |
| `texture.format` | 36 | 36 | 18 | 18 refused at link (`TexKind` first) |
| `fragment_ops.scissor` | 17 | 17 | 0 | refused at link |
| `default_vertex_attrib`, `attribute_location`, `state_query`, `flush_finish`, `texture.mipmap`, `shader_api` | 648 | 584 | 536 | refused at link or after it; `texture.mipmap.cube.bias.linear_*` 2 wrong pixels |
| `shaders.operator` | 2949 | 0 | 367 | forecast all refused; 367 compile and pass |
| `shaders.matrix` | 738 | 0 | 187 | the same; 24 `*_vertex` draws fail with `GL_OUT_OF_MEMORY` |
| `shaders.random` | 1898 | 0 | 119 | the same |

More groups pass more than the forecast says: `shaders.constant_expressions`
(+51), `shaders.loops` (+48), `texture.vertex` (+29, while its 16
`cube` cases with a mip filter or a clamp or mirror wrap fail on pixels with
no refusal), `shaders.constants` (+25), `fragment_ops.blend` (+17),
`shaders.indexing` (+15), `shaders.return` (+14), `shaders.struct` (+10) and
five smaller ones.

`clip_control`, `multisample` and `multisampled_render_to_texture` (25) are
the accepted NotSupported of `docs/es2-cts-failures.md` section C, and
`rasterization` has the 3 accepted QualityWarnings; the forecast counted
them as pass.

Section 3's 208 hang-risk loops (row `T6S3R08`) were all refused at link,
`PositionLane` first, and reported NotSupported by dEQP, so no kept loop with
a run-time bound reached the GPU. No chunk hung, crashed or faulted.

Section 4's new causes, from the measurement (rows 4, 5 and 14 of
`docs/es2-cts-failures.md` section M.1; M.3 has their history): draws that fail with `GL_OUT_OF_MEMORY` (33 ResourceError),
wrong pixels of `texture.vertex.cube` with no refusal (16), and 4 wrong
pixels no refusal explains. The 164 GL errors and missing pixels in chunks
with refusals (cause 4 there) wait for a per-case refusal record.

## 7. After plan #373's host fixes (forecast, 2026-11-21)

**These are forecasts, not board results.** No board ran for this section;
nothing here is a Pass or a Fail that dEQP reported. Sections 1 to 6 keep the
2026-11-12/13 numbers.

**Baseline.** The per-row counts "before" are the tree at `37305608`
(`tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608/results.tsv`, rows
mapped to labels by `tools/cts/mali-gles2-tree.txt`), the same compiler and
frame code as the 2026-11-12/13 measurement for these causes. "Before" of
a refused case is read from `refusals.tsv` of those slices: `compiler` below
is a refusal of the online Mali compiler (section 2's M.2 families), which
plan #373 does not touch.

**Which build.** The board's `report-es2` build (`libGLESv2` with the feature
`report-es2`, the ES 2.0 context dEQP-GLES2 runs on) is the relevant one. Two
fixes only take effect there: the depth/stencil sharing of cause 5 (the host
tests of `tests/mali_zs_sharing.rs` run in the default ES 3 build, so they pin
the sequences, and `src/mali/backend_tests.rs` the descriptor) and the cube
samplers and the magnification switch of causes 7 and 8
(`ea40c2b7` is `report-es2` only; `tests/mali_vcube_magswitch.rs`
runs its fix cases there). A rerun with a plain build would not show them.

**Fixes that these rows depend on** (commit; pin; design note):

| cause | commit | pin | note |
|---|---|---|---|
| 3 blend shaders | `961cbf77`, `e33ef7b1`, `b5f882ea` | `tests/mali_blend_states.rs`, `tests/mali_blend_words.rs` (`a2482523`), `src/mali/frame_blend_tests.rs` | `mali-blend-shaders.md` |
| 4 refusal line | `fc195a8d`, `b48f3b49` (runner) | `tests/mali_fragment_random.rs` (`07952272`) | `mali-frame-refusals.md` |
| 5 depth/stencil sharing | `e918e015` | `tests/mali_zs_sharing.rs` (`4cc135c1`), `src/mali/backend_tests.rs` | `mali-zs-sharing.md` |
| 6 draw-limit counting | `b2585cf2` | `tests/mali_draw_oom.rs` (`69cee8fe`), `src/mali/program_tests.rs` | `mali-draw-limits.md` |
| 7 vertex cube samplers, magnification | `0afaf24d`, `ea40c2b7` | `tests/mali_cube_samplers.rs` (`ce63b181`), `tests/mali_vcube_magswitch.rs` (`90a000ac`) | `mali-cube-textures.md` |
| 8 rgb565 alpha write, fragment cube sampler | `0c3a7729` | `tests/mali_rgb565_stencil.rs` (`239b538d`), lib test `fragment_cube_samplers_follow_the_context` | `mali-frame-formats.md` |
| cube completeness | `c50f2c41` | `tests/mali_cube_complete.rs` | `docs/es2-cts-failures.md` M.3 row 6 |
| attribute records (row 8) | `24c04082` | `tests/mali_attr_gap.rs` (`2ead3e12`), `tests/mali_draw_inval.rs` (`57030909`) | `mali-attribute-records.md` |
| texturecubelod | (the cause 7 sampler) | `tests/mali_vcube_lod.rs` (`3c52c60a`) | `mali-cube-textures.md` |

**How the numbers were made.** "Pass" below counts the cases whose refusal or
GL error is gone as passing; that is the upper bound the host can state. A
case drawn unrefused can still differ in pixels, which only the board shows
(the pins check descriptors, GL errors and `draws_refused`, not frames). The
"Fail" of the same row is then the compiler refusals plus whatever pixel
differences remain. No cargo command was run for this section: the pins are
cited as they stand in the tree, not replayed. The dEQP generator seeds of
`fragment_ops.random`, `shaders.random` and `interaction` are not reproduced
by the pins (their headers say so), so those rows are ranges.

| row | cases | 11-15 Pass / Fail / other | forecast Pass | forecast Fail | refusal left | supported by |
|---|---:|---|---:|---:|---|---|
| `T6S2R01` blend `equation_src_func_dst_func` (part) | 400 | 125 / 275 / 0 | 400 | 0 | none | `961cbf77`; `mali_blend_states`, `mali_blend_words` |
| `T6S2R02` blend (rest) | 239 | 88 / 151 / 0 | 239 | 0 | none | same |
| `T6S2R03` blend `rgb_func_alpha_func.dst` | 196 | 10 / 186 / 0 | 196 | 0 | none | same |
| `T6S2R04` blend `.src`, depth, depth_stencil | 400 | 184 / 216 / 0 | 400 | 0 | none | same; the 175 non-blend cases already Pass |
| `T6S2R06` stencil ops, interaction, random, scissor, stencil | 288 | 71 / 216 / 1 | up to 174 | at least 114 | 97 `interaction` and 17 `scissor` compiler refusals | `24c04082`, `b2585cf2`, `mali_draw_inval`, `mali_draw_oom`, `mali_fragment_random`, `mali_blend_states` |
| `T6S1R06` `fbo.render` | 319 | 282 / 37 / 0 | 319 | 0 | none | `e918e015` (35), `0c3a7729` (2); `mali_zs_sharing`, `mali_rgb565_stencil` |
| `T6S1R11` `texture.completeness` | 40 | 24 / 16 / 0 | 40 | 0 | none | `c50f2c41`; `mali_cube_complete` |
| `T6S1R14` `texture.mipmap` | 112 | 102 / 10 / 0 | 108 | 4 | 4 compiler refusals | `0afaf24d`, `0c3a7729`; `mali_cube_samplers`, `fragment_cube_samplers_follow_the_context` |
| `T6S1R17` `texture.vertex` | 90 | 74 / 16 / 0 | 90 | 0 | none | `0afaf24d` (10), `ea40c2b7` (6); `mali_cube_samplers`, `mali_vcube_magswitch` |
| `T6S3R11` matrix add, div, ... | 270 | 63 / 189 / 18 | up to 81 | at least 189 | 189 compiler refusals | `b2585cf2`; `mali_draw_oom` |
| `T6S3R12` matrix mul, ... | 324 | 85 / 239 / 0 | 85 | 239 | compiler refusals | unchanged (no fix reaches it) |
| `T6S3R13` matrix sub, ... | 144 | 39 / 99 / 6 | up to 45 | at least 99 | 99 compiler refusals | `b2585cf2`; `mali_draw_oom` |
| `T6S3R14` random `all_features` | 198 | 4 / 194 / 0 | 4 | 194 | compiler refusals | unchanged |
| `T6S3R15` random `basic_expression` | 300 | 30 / 266 / 4 | up to 39 | at least 261 | 261 compiler refusals; `vertex.96` and others may stay | `b2585cf2`, `24c04082`; `mali_draw_oom`, `mali_draw_inval` |
| `T6S3R16` random `comparison_ops` | 100 | 8 / 92 / 0 | 8 | 92 | compiler refusals | unchanged |
| `T6S3R17` random `conditionals` | 300 | 24 / 276 / 0 | 24 | 276 | compiler refusals | unchanged |
| `T6S3R18` random `exponential` | 200 | 3 / 197 / 0 | 3 | 197 | compiler refusals | unchanged |
| `T6S3R19` random `scalar_conversion` | 300 | 27 / 272 / 1 | up to 29 | at least 271 | 271 compiler refusals | `b2585cf2`, `24c04082` |
| `T6S3R20` random `swizzle` | 100 | 9 / 90 / 1 | up to 10 | at least 90 | 90 compiler refusals | `b2585cf2` |
| `T6S3R21` random `texture` | 200 | 10 / 190 / 0 | up to 11 | at least 189 | 189 compiler refusals | `24c04082`; `mali_draw_inval` (`texture.vertex.19`) |
| `T6S3R22` random `trigonometric` | 200 | 3 / 197 / 0 | 3 | 197 | compiler refusals | unchanged |
| `T6S4R01` algorithm ... constant_expressions (part) | 395 | 65 / 328 / 2 | up to 67 | at least 326 | compiler refusals | `b2585cf2`; `mali_draw_oom` (the 2 `conditionals.*_assignment_to_matrix`) |
| `T6S4R02` constant_expressions, conversions | 365 | 32 / 333 / 0 | 32 | 333 | compiler refusals | unchanged |
| `T6S4R03` conversions | 378 | 60 / 318 / 0 | 60 | 318 | compiler refusals | unchanged |
| `T6S4R04` discard, fragdata, function ... | 292 | 89 / 195 / 0 (8 NotSupported) | 89 | 195 | compiler refusals | unchanged |
| `T6S4R05` invalid_implicit_conversions ... | 387 | 351 / 36 / 0 | 351 | 36 | compiler refusals | unchanged |
| `T6S4R06` linkage, misc, preprocessor | 383 | 208 / 175 / 0 | 208 | 175 | compiler refusals | unchanged |
| `T6S4R07` preprocessor, ... | 356 | 162 / 183 / 0 (11 NotSupported) | 162 | 183 | compiler refusals | unchanged |
| `T6S4R08` struct, texture_functions | 119 | 20 / 75 / 0 (24 NotSupported) | up to 21 | at least 74 | compiler refusals | `0afaf24d`, `ea40c2b7`; `mali_vcube_lod` (`texturecubelod`) |

Notes on the rows.

- Rows `T6S2R01` to `R04`: the 828 `fragment_ops.blend` cases failed with
  `NOT_BUILT_BLEND_SHADER` (275 + 151 + 186 + 216). Blend states of a
  fixed-function equation and a blend shader both draw; the pin
  `mali_blend_states` shows no refusal for any state and `mali_blend_words`
  equals Mesa's descriptor and shader (`pan_blend_ref`). A case that stays
  Fail would be a pixel difference, not a refusal. The three
  `rgb_equation_alpha_equation` cases of `R02` already pass.
- `T6S2R06`: the 3 `interaction` cases not refused at link (`3` a
  `ResourceError`, `11` and `66` `GL_INVALID_OPERATION`) draw after
  `b2585cf2` and `24c04082`, as `tests/mali_draw_oom.rs` and
  `tests/mali_draw_inval.rs` show on reduced shapes. The 100
  `fragment_ops.random` cases were Fail in a chunk with refusals; the host
  replay (M.3 row 2) put them with the blend refusal, so they follow `R01` to
  `R04`. The ceiling "up to 174" is 71 + 3 + 100. The plan's
  `fragrandom-words` item compared the 100 descriptors with Mesa's rules and
  named four small differences (two depth, a dither bit, the 0.5 blend
  constant); none is a refusal, and whether they change pixels is not settled
  (`fragrandom-diffs`), so some of the 100 may stay Fail on pixels.
  `scissor` and the 97 `interaction` compiler refusals stay.
- `T6S1R06`: 35 cause-5 cases and 2 `stencil_clear.rbo_rgb565_*` cases are
  the 37 non-Pass; both fixes are in `report-es2` only for cause 5. The D16 +
  S8 pair is accepted by the ES 2.0 core, where Mesa's ES 3 context reports
  it unsupported (M.3 row 3); the board decides if dEQP agrees.
- `T6S1R14`: the 6 cube mipmap cases (`basic`, `bias`, `projected`, each
  `linear_linear` and `linear_nearest`) are forecast Pass. There is no ES 2.0
  drm-shim reference for them (`MESA_PAN_TREE` has no drm-shim build; M.3
  row 9), so the board is the first pixel check. The 4 compiler refusals of
  the row stay.
- `T6S1R17`: the 10 `wrap.*` and `linear_mipmap_linear_*` cases follow
  `0afaf24d`, the 6 `nearest_mipmap_*_linear_*` cases need `ea40c2b7`.
- Matrix and `shaders.random` rows: the 33 former `ResourceError`
  cases (18 + 6 in `R11`/`R13`, 4 + 1 + 1 in `R15`/`R19`/`R20`, 2 in
  `T6S4R01`, 1 in `T6S2R06`) drew `-EINVAL` from the frame's varying count; after
  `b2585cf2` they draw. Whether the fragment shader writes Mesa's folded
  constants is for the board. "Up to" counts them as Pass.
- The `GL_INVALID_OPERATION` draws of `shaders.random` (`basic_expression`
  `vertex.{53,85,90,95,96}`, `scalar_conversion.vertex.53`,
  `texture.vertex.19`) are in the "up to" figures: `mali_draw_inval` pins
  reduced shapes, not the generator's seeds, and M.3 row 8 says `vertex.96`
  and others may stay. The rerun's per-case refusal line (`fc195a8d`, tally
  `--per-case`) names any that stay.
- Rows marked "unchanged" have no refusal that a plan #373 fix touches; the
  forecast is the baseline. Their `compiler` refusals are M.2's, owned by
  the compiler plans.

**Totals.** The compiler refusals and the Fail of the "unchanged" rows do not
move; only the rows a fix reaches gain Pass. This is not the whole tree: rows outside this list (for example
`default_vertex_attrib`, `shaders.operator.sequence`, the `negative_api`,
`state_query` and `shader_api` rows held for `apierr-fix`) are not forecast
here.

## 8. Verdin iMX95 (Mali-G310) (forecast, 2026-11-25)

**This is a forecast, not a board result.** It is written before plan #407's
iMX95 tree (images built at `e63ab28e`, rows `tools/cts/mali-gles2-tree.txt`)
has a tally, so the analysis can compare the measurement with it.

**Method.** (1) Take the T6's tree at `8ff01055` as the baseline. (2) Read
what the three compiler commits between `8ff01055` and `e63ab28e` say they
change (`git log 8ff01055..e63ab28e -- src/shaderc/online/mali` lists 15
commits; this forecast reads `a824ec97`, `d3876279` and `9fa5bbe0`, the
three the plan named), and look each affected case family up in the
baseline's `results.tsv`. (3) Add what the G310's hardware facts can change.
The compiler takes no GPU input (`mali-g310-vs-g610.md` section 5: 2381 of
2381 regions identical on the G310v2 and the G610), so every refusal is
expected to repeat. This was not run on the host or the board.

**Baseline** (`python3 -I tools/cts/mali-deqp-tally.py --tally` over
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`): 17,165 cases in 76
rows; 10,950 Pass, 5,706 Fail, 506 NotSupported, 3 QualityWarning. 5,829 of
the non-Pass are online-compiler refusals (issue #11251,
`docs/es2-cts-failures.md` section M).

**What the compiler commits change.**

| Commit | What it says | dEQP cases it reaches in the baseline | Effect |
|---|---|---|---|
| `a824ec97` | `glsl.rs` keeps the precision tables through a rewrite and stops a rebalance at a conversion; a value of no known class is refused (`PrecisionUnknown`) | none named. Its message finds no shader that turns from compiled to refused in the corpora it checked, and no refusal text moves | 0, with a small risk of a new refusal where a class is Unknown |
| `d3876279` | `b2i32` of a 16-bit mask widens the lane's own half (cause D1, issue #11306) | `conversions.*bvec*_to_ivec*_fragment`: 7 of the `bool`-to-`int` fragment cases are `Fail`, "Image comparison failed" (`bvec2_bvec2_to_ivec4`, `vec2_bvec2_to_ivec4`, `bvec2_to_ivec2`, `bvec3_to_ivec2`, `bvec3_to_ivec3`, `bvec4_to_ivec2`, `bvec4_to_ivec4`); the 4 of 5 D1 references now byte-equal are among them | Fail to Pass, 4 to 7 |
| `9fa5bbe0` | A struct's float member is fp32 words in a mediump fragment block; a read of two struct-member words apart is refused | `linkage.uniform_struct*`: 6 `Fail` "Image comparison failed" should draw (`uniform_struct`, `_fragment_only`, `_partial`, `_partial_vec4_float`, `_use_case_rip`, `_use_case_rip_sans_highp`); 6 more (`uniform_struct{,_fragment_only}_vec4{,_float,_vec3}`) go from wrong pixels to a refusal; 5 `_partial_*` Pass "by chance" and should stay | Fail to Pass, 3 to 6; 6 stay Fail with a new cause |

**Predicted tally for the compiler alone (the T6 at `e63ab28e`, and the
iMX95 if the hardware changes nothing):**

| Status | Baseline (T6 `8ff01055`) | Predicted iMX95 | Range |
|---|---:|---:|---:|
| Pass | 10,950 | 10,960 | 10,957 to 10,963 |
| Fail | 5,706 | 5,696 | 5,693 to 5,699 |
| NotSupported | 506 | 506 | 506 |
| QualityWarning | 3 | 3 | 3 |
| Total | 17,165 | 17,165 | |

The bounds add the two commits' Fail-to-Pass counts (4 to 7 and 3 to 6, so 7
to 13 more Pass); the centre is 10. NotSupported does not move: those 506
are extension and format refusals (`EXT_clip_control`, compressed formats,
`EXT_multisampled_render_to_texture`) and compiler refusals that dEQP
marks NotSupported; no commit changes them.

**What the hardware can change** (`mali-g310-vs-g610.md`: `GPU_ID`
`0xac740001`, `SHADER_PRESENT 0x1`, `CORE_FEATURES 0x1` (the G310v2: tile
buffers 16384 and 8192 bytes, half the G610's), `TILER_FEATURES 0x809`
(8 levels, as the G610's)):

- **Tile buffer.** The model's budget halves the tile only for frames of
  12 bytes a pixel or more (three or four targets, 4x MSAA). GLES2 has
  neither (`EXT_multisampled_render_to_texture` is NotSupported on the T6),
  and a 1x frame's tile is the 1024-pixel clamp on both. Expected: no
  difference. If one appears, look in `framebuffer*` and `fbo` rows.
- **One shader core.** `SHADER_PRESENT 0x1` drives the TLS/WLS sizes and
  the query block (sized for 64 ids). The families most likely to differ
  are the large-frame and heavy-shader rows (`shaders.random`, `loops`
  fragment loops, `texture.*`, `fragment_ops`): a differing result there
  is a size or timing fault, not a refusal. A Lost or hang case is the
  likelier form than a wrong pixel. The 208 fragment loops of section 3 are
  the hang risk, as on the T6; on one core a case that the T6 ran in time
  may take longer, so the rows near the lifetime are the first to lose
  cases.
- **Texture features.** `TEXTURE_FEATURES_0` of the G310 is not known on the
  host. The `NotSupported` "No suitable compressed formats found" (9 cases)
  and the compressed-texture rows are where a changed feature mask would
  show.
- **Constants still the G610's** (section 5 of the G310 note): the
  renderer name, `GL_RENDERER` "Arm Mali-G310v2 (YakoGL)" (dEQP reports it
  in `info.renderer`, no case compares it), and the frame tests' budgets.
  Not expected to change a case.
- **Pre-existing flakiness.** The T6's own run-to-run differences (a
  case passing in one session and not in another) are not a G310
  difference; compare the iMX95's rows with the T6's per-case, not only
  with the totals.

**Families expected to differ from the T6 baseline.** Compared with the
baseline: `conversions` (`bvec*_to_ivec*_fragment`, up to 7 more Pass) and
`linkage` (`uniform_struct*`, up to 6 more Pass, 6 changed refusals). From
the hardware, at low probability: `texture.*`, `fragment_ops`,
`shaders.loops` fragment rows and any row near the lifetime. Everywhere
else the iMX95 tally should equal the T6's case by case.

**What would falsify this.** More than 13 cases moving from Fail to Pass, or
any compiler refusal that differs between the boards (the compiler has no
GPU input), means a factor this section does not name. A Pass count below
10,950 would mean the G310 loses cases the T6 passes: look at the rows'
times and at `tools/cts/mali-fail-triage.py`'s causes first.

## What the note does not claim

- No case is claimed to pass because it compiles: compiling is necessary, not
  sufficient (a frame need or a wrong pixel still fails; see
  `tools/mali/sweep_predict.py`).
- The refusals are not claimed to be 10,947 distinct defects. Five families
  (`ARITH`, `INT_VALUE`, `FS_OPERAND`, `UNIFORM_TYPE`, `BLEND_SHADER`) hold
  9,074 of them; the compiler is a transcription of Mesa for the shapes the
  references draw (`src/shaderc/online/mali/mod.rs` header), so dEQP's
  generated shaders, which no reference draws, are the expected normal
  case, not a bug list.
- The fixes belong to plan #309 and later plans, not to the dEQP run.
