<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-18f31577-hang

Verdin AM62P, glmark2's 33 default scenes at 800x600, plan #278 item
am62p-compiler-fixes-board (issue #1199). Arm A: `18f31577`, the parent of the earliest of the five fixes (`bb1b352b1`).
The other slices of the session:
`2027-01-01-am62p-glmark2-18f31577`,
`2027-01-01-am62p-glmark2-18f31577-rerun`,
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
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-18f31577-1 GM
```

```
board.sh am62p GM rc=4 verdict=no_record boot=uboot-mmc row boot_verdict=done result=none resets=absent record=absent back_after=258s
```

No result: the image stopped after the 14th scene and the RTI watchdog reset the
board. The last line of the image is `glmark2-mem: entry 13 end`, printed after
`[effect2d]` with the 5x5 kernel. The next one due, `entry 14 before setup`, never
came; 20 s later the console has `rti_arm: the sample stopped saying it is alive;
the RTI resets the SoC`. There is no re-post, no fence timeout, no GPU recovery and
no CPU exception before it. Between the two lines the sample
(`driver/samples/zephyr/glmark2/src/main.cpp`, `log_scene_result` to
`before_scene_setup`) keeps the scene's values and steps to the next entry; it
draws nothing. The cause is not known.

The same image (same sha256) then ran all 33 scenes twice:
`2027-01-01-am62p-glmark2-18f31577` and its `-rerun`.
