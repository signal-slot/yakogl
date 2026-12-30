<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-reterminal-gles3-2de0097a-order: Pi 4 dEQP-GLES3 order at 2de0097a, measured on the reTerminal (CM4)

commit: 2de0097a08b1dc766417768e6ebafb9286cb435e

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-30-reterminal-pi4-gles3-2de0097a-order` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #634, item `v3d-order-run`, issue #33909: did the V3D 4.2 change of the
order and end of shader programs (bae2d4959, follow-up b27fa115b) break
discard, alpha to coverage, sample coverage, gl_FragDepth, fragment outputs or
vertex shaders? The images were built from origin/main 2de0097a0, which holds
both commits. Not repeated here: no earlier V3D 4.2 slice at a commit with the
change holds any of these cases (the Pi 4 glmark2 and gl_test slices do not
run dEQP).

## Case patterns

Image O3F:

```
dEQP-GLES3.functional.shaders.discard.*,dEQP-GLES3.functional.shaders.fragdepth.*,dEQP-GLES3.functional.multisample.*alpha_to_coverage,dEQP-GLES3.functional.multisample.*sample_coverage*
```

Image O3O:

```
dEQP-GLES3.functional.fragment_out.*
```

Image O3V:

```
dEQP-GLES3.functional.shaders.arrays.*_vertex,dEQP-GLES3.functional.shaders.conditionals.*_vertex,dEQP-GLES3.functional.shaders.functions.*_vertex,dEQP-GLES3.functional.shaders.return.*_vertex,dEQP-GLES3.functional.shaders.struct.*_vertex
```

## Result

| image | cases run | of them in gles3-mustpass.txt | Pass | NotSupported | other |
|---|---|---|---|---|---|
| O3F (discard, fragdepth, multisample) | 71 | 70 | 57 | 14 | 0 |
| O3O (fragment_out) | 940 | 940 | 825 | 115 | 0 |
| O3V (vertex shaders: arrays, conditionals, functions, return, struct) | 401 | 388 | 401 | 0 | 0 |
| all | 1412 | 1398 | 1283 | 129 | 0 |

By group: discard 25 Pass; fragdepth 18 Pass (17 of the list and
`write.fragcoord_z`); multisample fbo_4_samples 7 Pass, fbo_max_samples 7
Pass, fbo_8_samples 7 NotSupported, default_framebuffer 7 NotSupported (the
image's default framebuffer has one sample). The 14 cases outside the
mustpass list are `fragdepth.write.fragcoord_z` and 13 vertex cases that the
`*_vertex` patterns also select.

**No case broke.** No case failed, crashed or gave no result; no image reset
the GPU (0 recoveries, 0 MMU faults).

## Comparison with earlier results

Every one of the 1412 cases had a result at a V3D 4.2 commit before the
change, and each has the same status here (1283 Pass, 129 NotSupported).
The 129 NotSupported cases, against the newest earlier slice that holds each:

| cases | reason the image printed | earlier slice |
|---|---|---|
| 115 `fragment_out.*` | Unsupported attachment format | `2026-12-24-reterminal-gles3-55c2211e-mrt4flip-fr1` (48), `-fr2` (67) |
| 7 `multisample.fbo_8_samples.*` | GL_RGBA8 takes at most 4 samples | `2026-12-27-reterminal-gles3-57a0fa1c-msaa-ms2` |
| 7 `multisample.default_framebuffer.*` | No multisample buffers | `2026-12-14-pi4-gles3-61366b85-fixed-a` (measured on the Raspberry Pi 4) |

## Verdict lines (as `tools/board.sh` printed them) and the images' end lines

```
board.sh reterminal O3F rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
v3d_deqp: build 2de0097a0 DONE, none failed: 71 cases, P 57 F 0 R 0 N 14 other 0
board.sh reterminal O3O rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
v3d_deqp: build 2de0097a0 DONE, none failed: 940 cases, P 825 F 0 R 0 N 115 other 0
board.sh reterminal O3V rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
v3d_deqp: build 2de0097a0 DONE, all passed: 401 cases, P 401 F 0 R 0 N 0 other 0
```

## Images

```
O3F rc=0 sha256=5892aade3d0bf72d08c63de22cf4461f5c1cc1eec391aea7f127dc6b8b95841f build=2de0097a0
O3O rc=0 sha256=4ef56afe64197fe19a5ad3c5533e3b7bc3ba180dfaf744939ca64d4451f800e8 build=2de0097a0
O3V rc=0 sha256=3ef8a08ba2e4a227ceda51bd75f42c1ecc7f13cc35f29c688c705515b71509ad build=2de0097a0
```

## How it was built and run

- Stage 1: `tools/cts/deps-env.sh --build --board rpi_4b DEQP_WORK` (gles2);
  `MODULE=gles3 BOARD=rpi_4b tools/cts/cts-build-zephyr.sh` (gles3).
  VK-GL-CTS at 93bca01, `RUSTUP_TOOLCHAIN=nightly`.
- Stage 2: `DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh <table> <img-dir>` (the builder adds `msaa-fbo.conf`) from a clean checkout; the table is the one given under
  "Case patterns", one `# image <LABEL>:` line before each filter.
- Run: `RUN_BOUND=1800 BOARD_MUSTPASS=<repo>/tools/cts/gles3-mustpass.txt TREE_IMAGE_DIR=<img-dir>
  tools/board.sh reterminal tree <table> <records-dir>`, with `BOARD_HOST`
  and `BOARD_UART` (the console's RFC 2217 URL) from the environment.

## Files

- `<LABEL>.console.txt`: the UART console of each image, from the firmware's
  first line to the image's `v3d_deqp: build ... DONE` line, with the host
  clock prefix, carriage returns and NUL bytes removed, the root PARTUUID
  replaced by `<partuuid>` and dotted quads redacted by `tools/board.sh`.
  The Linux shutdown before the tryboot and the login after the watchdog
  reset are not kept.
- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
