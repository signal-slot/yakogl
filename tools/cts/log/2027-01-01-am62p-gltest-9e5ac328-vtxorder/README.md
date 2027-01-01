<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-am62p-gltest-9e5ac328-vtxorder

Verdin AM62P, gl_test case 273 (`vtxorder`: a vertex shader reads the finished render of the same frame) alone, in
a boot of its own; plan #278 item am62p-compiler-fixes-board (issue #1199).
`driver/tools/pvrlab/README.md`, "Case 273", says how to read it.

Commit `9e5ac3285bd6ff5766bb5f4bb21c9a6aa5d4f244` (origin/main), the first that has
the five PowerVR compiler fixes of the session's glmark2 slices. GT image sha256
`c43df295481eac3ecadba605ebf4813e605dd4fb4305f99e04ece75ac8c57a58`.
Built in a detached worktree of that commit, no local change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`);
`tools/board.sh` was the one of `9e5ac328` for every run of the session (the
same bytes at `18f31577`). The console was captured by board.sh from the leased
bridge.
The transfer-queue mipmap chain is on (also the default); index reuse and
twiddled maps are off.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh --cases 273 am62p tools/cts/common-tree.txt <img-dir> GT
# overlay (-DEXTRA_CONF_FILE):
#   CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin records/am62p/gltest-9e5ac328-273 GT
```

```
board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=78s
```

The case's lines, less the `drawing` ones:

```
gl_test: vtxorder: slow pass: 8 layers, 96 ms alone
gl_test: vtxorder: one map: PASS: 0 of 1966080 pixels wrong, 0 of them the previous frame's (30 frames)
gl_test: vtxorder: two maps: PASS: 0 of 1966080 pixels wrong, 0 of them the previous frame's (30 frames)
gl_test: vtxorder: mipmapped map: PASS: 0 of 1966080 pixels wrong, 0 of them the previous frame's (30 frames)
gl_test: case 273 vtxorder: PASS
```

The slow pass alone is far longer than the 20 ms the case asks for, so it was
still running when the grid's geometry could have started.
