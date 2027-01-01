<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-18f31577

Verdin AM62P, glmark2's 33 default scenes at 800x600, plan #278 item
am62p-compiler-fixes-board (issue #1199). Arm A: `18f31577`, the parent of the earliest of the five fixes (`bb1b352b1`).
The other slices of the session:
`2027-01-01-am62p-glmark2-18f31577-rerun`,
`2027-01-01-am62p-glmark2-18f31577-hang`,
`2027-01-01-am62p-glmark2-9e5ac328`,
`2027-01-01-am62p-glmark2-9e5ac328-rerun`,
`2027-01-01-am62p-glmark2-18f31577-hwperf`,
`2027-01-01-am62p-glmark2-9e5ac328-hwperf`.

The five PowerVR compiler fixes between the arms: `bb1b352b1` (uniforms read in
place by fmad and fmul), `91a63fded` (a colour built in the registers it is
packed from), `4a9037500` (packed vertex attributes), `c0e646a2e` (texture
fetches share their data block), `9e5ac3285` (a uniform array read at a known
index).

Commit `18f31577b7d53c7f93de4aed5f0cfecf743e49e1` (origin/main). GM image sha256
`177c4fa99ecaba34ddd37e6e14014e2643ef446299bc64b913e1a67351de18d2`.
Built in a detached worktree of that commit, no local change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`);
`tools/board.sh` was the one of `9e5ac328` for every run of the session (the
same bytes at `18f31577`). The console was captured by board.sh from the leased
bridge.
The transfer-queue mipmap chain is on in both arms (also the default of both
commits); index reuse and twiddled maps are off.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
# overlay (-DEXTRA_CONF_FILE):
#   CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-18f31577-2 GM
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f023a,6184003f,00258320 back_after=425s unsupported=0
```

Terrain: 56266 us a frame (`glmark2-frame`);
`frames 178 kicks 1425 waits 1067 wait.ns 9702038340 draws 3027 tiles 1536972 reposts 178 wait_timeouts 0`.
The one re-post a terrain frame is the 20 ms line `render: fence ... not moved at
20 ms, re-posted 1 kick(s)`; both arms have it. No wait timed out and the GPU did
not recover.
