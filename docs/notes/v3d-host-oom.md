<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D host dEQP-GLES3 GL_OUT_OF_MEMORY rows: the host carve-out, not a leak

All numbers HOST-ONLY (Linux OSAL, compile/link/GL-error outcomes only; no
render verdict is quoted). Read at `3e5216d1b`, with the 13 `GL_OUT_OF_MEMORY`
rows of the V3D host table measured at `26d1c4a2`
(`docs/es3/host-gles3-notpass.tsv`).

## The rows

| rows | message | group |
| ---: | --- | --- |
| 8 | `Draw: ... GL_OUT_OF_MEMORY` (es3fTextureUnitTests.cpp:1184) | `texture.units.8_units.{mixed.7,only_cube.1,2,3,5,6,7,9}` |
| 3 | `Set cube map image data: ... GL_OUT_OF_MEMORY` (:1054) | `texture.units.8_units.only_cube.{4,8}`, `all_units.only_cube.0` |
| 2 | `Failed to set up framebuffer object: ... GL_OUT_OF_MEMORY` (glsShaderExecUtil.cpp:670) | `builtin_functions.precision.matrixcompmult.lowp_vertex.mat4`, `outerproduct.mediump_fragment.mat2` |

## The 11 texture.units rows: the host's default heap is the Pi 4 board's
default, which the Pi 4 dEQP image does not use

The host V3D OSAL (`src/osal/linux.c`, "the V3D" section) takes its GPU
memory from `YAKOGL_V3D_CARVEOUT_BYTES`, default 50,331,648 (48 MiB, the
Kconfig default and `driver/zephyr/lib/board/rpi4/app.conf`), and the tiled
copies from `YAKOGL_V3D_TILED_COPIES_BYTES`; `tools/cts/host-deqp-run.sh`
sets the latter to 16,777,216 (16 MiB) only. The Pi 4 images that run
`texture.units` (T14, T14a) are built with
`driver/samples/zephyr/deqp/texture-2048.conf`: 117,440,512 bytes (112 MiB)
of carve-out and 33,554,432 (32 MiB) of tiled copies, because
`tests/v3d_units_cube_mem.rs` shows these cubes need more than 48 MiB (its
replay of `8_units.only_cube.3`, .4 and .8 finds no room at 72 MiB; the
smallest carve-out holding every replayed case is 105 MiB). So the host row
is the board's own known memory need, run with the board's default instead
of the image's.

Measured at the tip, `MODULE=gles3 GPU=v3d tools/cts/host-deqp-run.sh
texture.units.8_units.only_cube` (default settings):

- 9 of 9 cases `ResourceError` `GL_OUT_OF_MEMORY` (6 draw, 3 cube upload).
  Each ResourceError ends dEQP's process and the runner resumes in a fresh
  one, so every case ran first in its own process: 12 refusals in the first
  process of the run, e.g. 2,117,632, 1,576,960, 3,149,824, 6,295,552 bytes
  asked with "0 frees held"; the carve-out line reads "20,096,256 bytes used
  at close, 48,992,256 at most, of 49,803,264". No leak: the 20 MiB at close
  is the binner tile pool and tile state sized at init for a 4096x4096
  target (texture-2048.conf's account: 2,629,632 + 4,194,304
  bytes) plus the context; the high-water is one case's own textures and
  tiled copies.
- The same filter with `YAKOGL_V3D_CARVEOUT_BYTES=117440512
  YAKOGL_V3D_TILED_COPIES_BYTES=33554432` (the image's values):
  `texture.units.8_units` (50 cases) and `texture.units.all_units.only_cube`
  (1 case): 0 `GL_OUT_OF_MEMORY`, 0 `ResourceError`. (All 51 end in "Image
  comparison failed": the Linux OSAL reads black, a render verdict with no
  meaning.)

So the rows are a host artefact of the setting, they are not a library
leak, and the board has the same need, which its image meets with the conf
above; the board's own OOM rows are plan #428's and not touched here.

The fix, if the host table should match the image, is in
`tools/cts/host-deqp-run.sh` (export the two settings for `GPU=v3d` the way
it already exports the tiled-copies one); that file is outside this item.

## The 2 builtin_functions rows: not reproduced at the tip

Neither `matrixcompmult.lowp_vertex.mat4` nor
`outerproduct.mediump_fragment.mat2` refuses with `GL_OUT_OF_MEMORY` at the
tip:

- alone, default settings: 0 refusals, carve-out high-water 20,623,872 and
  22,165,504 bytes of 49,803,264, with the 112 MiB settings the same;
- inside their 100-case chunks (lines 10701-10800 and 10901-11000 of the
  union mustpass list, fresh process each): 0 refusals, high-water
  24,575,488 and 22,493,184 bytes of 49,803,264.

(The 3 and 1 `Shader compilation failed` of those groups are the
compile-side rows of the table, not memory.) A framebuffer set up for a
`builtin_functions` draw needs a few hundred KiB, far under the free run
(25 MiB at the tip), so a refusal there needs the heap to have been nearly
full already; at `26d1c4a2` the chunk boundaries (a chunk resumed after an
earlier ResourceError starts its process on other cases) and an older
library could have left it so. Without a reproduction these two are not
attributed to a library defect: they are listed as stale until the V3D run
of this plan (`docs/es3/host-gles3-part-v3d.tsv`) says whether they come
back.
