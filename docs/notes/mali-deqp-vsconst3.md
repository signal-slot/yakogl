<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): the vertex-shader non-finite constant refusal at the tip, and its Mesa 26.2.1 reference

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: study** (plan #402, item `ref-vsconst-next`; issue #20). Nothing under
`src/` changed. The reference is `tools/mali/testdata/deqp_vsconst3_random_vertex56`,
pinned by `tests/mali_deqp_vsconst3.rs`. Measured HOST-ONLY at the tip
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
| `random_vertex56` | `shaders.random.all_features.vertex.56` verbatim from the `.qpa` (integer constant folding beside `log2(log2(...))`, `log`, `exp`, `asin(1.0)` of constants; passthrough fragment shader) | this text |

Made with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim` on
the drm-shim built from `mesa-26.2.1.tar.xz`. The program is refused at the
tip, so the test is `#[ignore]`d and `refusals_pinned` holds the text. No
`.nir.sha`, no cut-down minimal pair was made (the refusing operation inside
the 40-line shader was not isolated; a lowering item should bisect it).
