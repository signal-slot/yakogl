<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): the vertex-shader non-finite constant refusal at the tip, and its Mesa 26.2.1 reference

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: lowered** (plan #402, items `ref-vsconst-next`, then
`lower-vsconst3`; issue #20). The reference is `tools/mali/testdata/deqp_vsconst3_random_vertex56`,
pinned by `tests/mali_deqp_e/mali_deqp_vsconst3.rs`. Measured HOST-ONLY at the tip
`8ebe4fc8e` (2026-12-03). Follows `mali-deqp-vsconst.md` and `mali-deqp-vsconst2.md`.

## 1. Measure

`tools/mali/deqp-host-measure.sh --slice 2026-11-24-t6-gles2-S{1..4}-8ff01055`
over the 5,838 refused cases (features gpu-mali, shaderc-online,
no-shader-table; VK-GL-CTS `93bca01`). 8 cases first refuse with "a constant
operation on or to a value that is not a finite normal float" at the tip:

| Stage | Cases |
|---|--:|
| fragment shader | 7 (`random.trigonometric.fragment.{18,31,54,56,65,85}`, `random.all_features.fragment.40`) |
| vertex shader | **1** (`random.all_features.vertex.56`) |

The vertex-shader count was 144 Fail on the board at `8ff01055`; `lower-vsconst`
and the loop lowerings moved the rest on to other refusals. The one left,
`vertex.56` (board text: arithmetic, #367), is one shape (`random_mixed`).
No existing `deqp_*` vertex source is byte-equal to it. The fragment cases
are the shapes of `deqp_vsconst2_*` and `deqp_constres_*`, and are not drawn here.

## 2. The reference

| Reference | Source | Refusal at the tip |
|---|---|---|
| `random_vertex56` | `shaders.random.all_features.vertex.56` verbatim from the `.qpa` (integer constant folding beside `log2(log2(...))`, `log`, `exp`, `asin(1.0)` of constants; passthrough fragment shader) | none: byte-equal since `lower-vsconst3` (§3); was this text |

Made with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim` on
the drm-shim built from `mesa-26.2.1.tar.xz`. The program is refused at the
tip, so the test was `#[ignore]`d and `refusals_pinned` held the text. No
`.nir.sha` was made.

## 3. The lowering (`lower-vsconst3`)

`proto-vsconst3` bisected the refusal to any `log` or `log2` of a constant
`vec2` or `vec3` in a vertex shader, used or not; here
`const int b = int(... != log((vec2(63, 355))));`. Minimal form, refused before
and compiled after: `v_color = vec4(log2(vec2(63, 355)), h, 1.0);` (`h` a
`uniform mediump float`).

- The front end records the built-in's result and the constant `vec2` four
  lanes wide (`comps`); the constant's padding lanes are 0. The vertex walk's
  libm fold (`src/shaderc/online/mali/nir.rs`, the `libm_call` arm of `walk`)
  folded all four, and `log2(0) = -inf` refused with `ConstantFold`. Mesa's
  call has the argument's width and computes nothing for those lanes.
- Now a lane at or past the call's exact width (`ir::Module::lanes_of`) that
  folds to a non-finite or non-normal value becomes `Val::Undef`. A real
  `log2(0.0)` lane still refuses.
- `glsl::passes` dropped the exact-width table whenever it rewrote anything.
  `Shape::lanes` (`src/shaderc/online/mali/glsl.rs`) now carries it for a
  vertex shader's instructions the passes left unchanged (0, unknown, for a
  rewritten one); a fragment shader still gets none, so the fragment walk is
  unchanged.

Open: the `fold::fold_float` arm right after (refusing with `Arithmetic`) has
the same padding-lane exposure; no shader is known to hit it. A `log` that the
passes rewrote has no width and still refuses.
