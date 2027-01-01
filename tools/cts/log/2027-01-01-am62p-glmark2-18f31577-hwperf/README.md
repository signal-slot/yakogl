<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-18f31577-hwperf

Verdin AM62P, glmark2 `-b terrain` with the PowerVR HWPerf drain of terrain's
first 8 frames, plan #278 item
am62p-compiler-fixes-board (issue #1199). Arm A: `18f31577`, the parent of the earliest of the five fixes (`bb1b352b1`).
The other slices of the session:
`2027-01-01-am62p-glmark2-18f31577`,
`2027-01-01-am62p-glmark2-18f31577-rerun`,
`2027-01-01-am62p-glmark2-18f31577-hang`,
`2027-01-01-am62p-glmark2-9e5ac328`,
`2027-01-01-am62p-glmark2-9e5ac328-rerun`,
`2027-01-01-am62p-glmark2-9e5ac328-hwperf`.

The five PowerVR compiler fixes between the arms: `bb1b352b1` (uniforms read in
place by fmad and fmul), `91a63fded` (a colour built in the registers it is
packed from), `4a9037500` (packed vertex attributes), `c0e646a2e` (texture
fetches share their data block), `9e5ac3285` (a uniform array read at a known
index).

Commit `18f31577b7d53c7f93de4aed5f0cfecf743e49e1` (origin/main). GM image sha256
`d6a64939969244301a84f863cb2b3c6ac7c08bc5b8b63c943d1a65d79b0bad52`.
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
#   CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
#   CONFIG_GLMARK2_ARGS="-b terrain"
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-18f31577-hwperf GM
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0005,6104003f,00258320 back_after=89s unsupported=0
```

Files: `GM.console.txt` (the run's console), `hwperf-decode.txt`
(`tools/pvr-hwperf/decode.py --core-mhz 800 --open-questions` over it),
`cases.tsv` (`slices.py cases`). The drains print between frames, so the
scene's frame time here is not a score.

GPU time of each task of a frame, mean of terrain's frames 2 to 8 (drains 3 to
9), in ms. Every frame has 8 render kicks and 43 transfer jobs (`3dtq`), and
every task has its line: nothing dropped (`fw_drops=0`, `dropped=0`). The log
does not name passes; the names rest on the kick order and the durations, as in
`docs/notes/pvr-terrain-heavy-kick.md`.

| kick | `ta` | `3d` |
|---|---|---|
| 1: height map (noise) | 0.061 | 6.764 |
| 2: normal map | 0.147 | 0.271 |
| 3: terrain draw | 14.883 | 17.351 |
| 4 | 0.060 | 0.439 |
| 5 | 0.060 | 0.319 |
| 6 | 0.107 | 2.448 |
| 7 | 0.098 | 3.331 |
| 8 | 0.101 | 3.354 |

Transfer jobs: 4.263 ms a frame. All tasks of a frame: 54.056 ms.

Each of the 8 drained frames has one 20 ms re-post line, in both arms. No wait
timed out and the GPU did not recover.
