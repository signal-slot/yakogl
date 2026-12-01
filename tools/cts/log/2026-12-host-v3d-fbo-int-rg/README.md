<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# Host dEQP-GLES3 `fbo` on GPU=v3d, before and after the R/RG integer textures (#1261)

HOST-ONLY: the library keeps the command stream and never draws, so only
compile, link and framebuffer-completeness verdicts count; no render verdict
is quoted here.

Plan #383, acceptance criterion c3. The twelve R/RG integer textures (R8I,
R8UI, RG8I, RG8UI, R16I, R16UI, RG16I, RG16UI, R32I, R32UI, RG32I, RG32UI)
became complete colour attachments on the V3D build.

Command (VK-GL-CTS 93bca01, `HOST_DEQP_CTS`), once per commit:

    GPU=v3d MODULE=gles3 tools/cts/host-deqp-run.sh dEQP-GLES3.functional.fbo.
    tools/cts/host-deqp-run.sh --compare-only=<before run>,<after run>

- before: fa85a8356; after: c36ea5aaf (the tip this slice was made on).
- 2028 of 2028 cases began in both runs.

| status       | before | after |
|--------------|-------:|------:|
| Pass         |    561 |   573 |
| Fail         |   1212 |  1200 |
| NotSupported |    255 |   255 |

Cases failing with "Framebuffer checked is incomplete, expected complete":
12 before (`before.incomplete.txt`, the twelve
`fbo.completeness.renderable.texture.color0.<format>` cases), 0 after
(`after.incomplete.txt`, empty).

`compare.txt`: 12 cases changed, all Fail -> Pass, none Pass -> non-Pass.

Files: `before.status.txt`, `after.status.txt` (one `case<TAB>status` line per
case, 2028 each, check with `wc -l`), `before.incomplete.txt` (12 lines),
`after.incomplete.txt` (0 lines), `compare.txt`.
