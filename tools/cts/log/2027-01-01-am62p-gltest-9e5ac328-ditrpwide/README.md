<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-am62p-gltest-9e5ac328-ditrpwide

Verdin AM62P, gl_test case 272 (`ditrpwide`: one `ditrp` that iterates more than four components) alone, in
a boot of its own; plan #278 item am62p-compiler-fixes-board (issue #1199).
`driver/tools/pvrlab/README.md`, "Case 272", says how to read it.

Commit `9e5ac3285bd6ff5766bb5f4bb21c9a6aa5d4f244` (origin/main), the first that has
the five PowerVR compiler fixes of the session's glmark2 slices. GT image sha256
`ca966f4055786587162f48e0ac5e1e996db043beaea5bcf573c83e5b157750ba`.
Built in a detached worktree of that commit, no local change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`);
`tools/board.sh` was the one of `9e5ac328` for every run of the session (the
same bytes at `18f31577`). The console was captured by board.sh from the leased
bridge.
The transfer-queue mipmap chain is on (also the default); index reuse and
twiddled maps are off.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh --cases 272 am62p tools/cts/common-tree.txt <img-dir> GT
# overlay (-DEXTRA_CONF_FILE):
#   CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin records/am62p/gltest-9e5ac328-272 GT
```

```
board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=87s
```

The case's lines, less the `drawing` ones:

```
gl_test: ditrpwide: 5 components: PASS: 0 of 262144 pixels differ, 0 narrow pixels not the expected value
gl_test: ditrpwide: 8 components: PASS: 0 of 262144 pixels differ, 0 narrow pixels not the expected value
gl_test: ditrpwide: 14 components: PASS: 0 of 262144 pixels differ, 0 narrow pixels not the expected value
gl_test: ditrpwide: mixed widths: PASS: 0 of 262144 pixels differ, 0 narrow pixels not the expected value
gl_test: ditrpwide: 16 components: PASS: 0 of 262144 pixels differ, 0 narrow pixels not the expected value
gl_test: ditrpwide: long: PASS: 0 of 262144 pixels differ, 0 narrow pixels not the expected value
gl_test: ditrpwide: time: narrow 2003 us, wide 1284 us 3D busy a frame (median of 15, 20 against 4 ditrp a pixel, 512x512): wide/narrow 0.64
gl_test: ditrpwide: 6 of 6 forms compared, 0 failed
gl_test: case 272 ditrpwide: PASS
```
