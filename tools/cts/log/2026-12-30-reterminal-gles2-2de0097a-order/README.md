<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-reterminal-gles2-2de0097a-order: Pi 4 dEQP-GLES2 order at 2de0097a, measured on the reTerminal (CM4)

commit: 2de0097a08b1dc766417768e6ebafb9286cb435e

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-30-reterminal-pi4-gles2-2de0097a-order` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #634, item `v3d-order-run`, issue #33909: did the V3D 4.2 change of the
order and end of shader programs (bae2d4959, follow-up b27fa115b) break
discard, alpha to coverage, sample coverage, gl_FragDepth, fragment outputs or
vertex shaders? The images were built from origin/main 2de0097a0, which holds
both commits. Not repeated here: no earlier V3D 4.2 slice at a commit with the
change holds any of these cases (the Pi 4 glmark2 and gl_test slices do not
run dEQP).

## Case patterns

Image O2D:

```
dEQP-GLES2.functional.shaders.discard.*
```

## Result

25 cases run (all of `dEQP-GLES2.functional.shaders.discard` in
gles2-mustpass.txt): 25 Pass, 0 of any other status. **No case broke.** Every
one of them also passed in its newest earlier V3D 4.2 slice from a commit
before the change. 0 GPU recoveries, 0 MMU faults.

## Verdict lines (as `tools/board.sh` printed them) and the images' end lines

```
board.sh reterminal O2D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
v3d_deqp: build 2de0097a0 DONE, all passed: 25 cases, P 25 F 0 R 0 N 0 other 0
```

## Images

```
O2D rc=0 sha256=bdfe0a26e14af1faf120b5d034c46477c144cf16832503c1d5cf10a1b4da7ee0 build=2de0097a0
```

## How it was built and run

- Stage 1: `tools/cts/deps-env.sh --build --board rpi_4b DEQP_WORK` (gles2);
  `MODULE=gles3 BOARD=rpi_4b tools/cts/cts-build-zephyr.sh` (gles3).
  VK-GL-CTS at 93bca01, `RUSTUP_TOOLCHAIN=nightly`.
- Stage 2: `tools/cts/pi4-deqp-images.sh <table> <img-dir>` from a clean checkout; the table is the one given under
  "Case patterns", one `# image <LABEL>:` line before each filter.
- Run: `RUN_BOUND=900 BOARD_MUSTPASS=<repo>/tools/cts/gles2-mustpass.txt TREE_IMAGE_DIR=<img-dir>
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
