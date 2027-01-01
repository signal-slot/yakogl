<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-am62p-gltest-f2a4882c-rerun

Verdin AM62P, gl_test case 274 (`fetchgang`: several texture fetches behind
one wait) alone, in a boot of its own; the second of two runs of one image.
Plan #278 item am62p-fetch-gang-board (issue #1199).
`driver/tools/pvrlab/README.md`, "Case 274", says how to read it.

Commit `f2a4882c056650800e032a14fe366185c22abf5f` (origin/main). GT image sha256
`d7140efb095fdd418b18ecff14123e2ff92f963e4465d07aff78139233f8cc7b`.
Built in a detached worktree of that commit, no local change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`).
The console was captured by board.sh from the leased bridge; serial numbers are
replaced and the login prompt is left out.

```
tools/cts/common-images.sh --cases 274 am62p tools/cts/common-tree.txt <img-dir> GT
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin records/am62p/gltest-f2a4882c GT
```

```
board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=90s
```

The case's lines, less the `drawing` ones; no program stopped the GPU:

```
gl_test: fetchgang: quad: each 50: PASS: 0 of 262144 pixels are not the expected value
gl_test: fetchgang: quad: gang 50: PASS: 0 of 262144 pixels differ from each
gl_test: fetchgang: quad: each 255: PASS: 0 of 262144 pixels are not the expected value
gl_test: fetchgang: quad: pair 255: PASS: 0 of 262144 pixels differ from each
gl_test: fetchgang: quad: gang 255: PASS: 0 of 262144 pixels differ from each
gl_test: fetchgang: quad: split 255: PASS: 0 of 262144 pixels differ from each
gl_test: fetchgang: quad: alu 255: PASS: 0 of 262144 pixels are not the expected value
gl_test: fetchgang: quad: trivial: PASS: 0 of 262144 pixels are not the constant
gl_test: fetchgang: grid: each 50: PASS: 0 of 262144 pixels are not the expected value
gl_test: fetchgang: grid: gang 50: PASS: 0 of 262144 pixels differ from each
gl_test: fetchgang: grid: each 255: PASS: 0 of 262144 pixels are not the expected value
gl_test: fetchgang: grid: pair 255: PASS: 0 of 262144 pixels differ from each
gl_test: fetchgang: grid: gang 255: PASS: 0 of 262144 pixels differ from each
gl_test: fetchgang: grid: split 255: PASS: 0 of 262144 pixels differ from each
gl_test: fetchgang: grid: alu 255: PASS: 0 of 262144 pixels are not the expected value
gl_test: fetchgang: grid: trivial: PASS: 0 of 262144 pixels are not the constant
gl_test: fetchgang: time: quad: each 50: 3296 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: quad: gang 50: 3686 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: quad: each 255: 6158 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: quad: pair 255: 6059 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: quad: gang 255: 5621 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: quad: split 255: 5620 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: quad: alu 255: 5733 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: quad: trivial: 164 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: grid: each 50: 3744 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: grid: gang 50: 3970 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: grid: each 255: 8593 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: grid: pair 255: 8979 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: grid: gang 255: 8031 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: grid: split 255: 8031 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: grid: alu 255: 8115 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: time: grid: trivial: 762 us 3D busy a frame (median of 15, 512x512)
gl_test: fetchgang: saved: quad: gang 50: -390 us, -11.83 % of each 50
gl_test: fetchgang: saved: quad: pair 255: 99 us, 1.60 % of each 255
gl_test: fetchgang: saved: quad: gang 255: 537 us, 8.72 % of each 255
gl_test: fetchgang: saved: quad: split 255: 538 us, 8.73 % of each 255
gl_test: fetchgang: saved: grid: gang 50: -226 us, -6.03 % of each 50
gl_test: fetchgang: saved: grid: pair 255: -386 us, -4.49 % of each 255
gl_test: fetchgang: saved: grid: gang 255: 562 us, 6.54 % of each 255
gl_test: fetchgang: saved: grid: split 255: 562 us, 6.54 % of each 255
gl_test: fetchgang: edges: alu less trivial: quad 5569 us, grid 7353 us: grid/quad 1.32
gl_test: fetchgang: 16 of 16 pictures compared, 0 failed
gl_test: case 274 fetchgang: PASS
```
