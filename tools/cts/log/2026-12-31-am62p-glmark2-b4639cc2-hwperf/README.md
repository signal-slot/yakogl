<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-am62p-glmark2-b4639cc2-hwperf

Verdin AM62P, glmark2 `-b terrain` with the PowerVR HWPerf drain of terrain's
first 8 frames, plan #278 item am62p-fence-step-board (issue #1199).
Arm C: `b4639cc2`, main's tip at the start of the session: has the geometry
fence (`fedfd0fc1`) and the step fold (`8541d3ba2`).

Commit `b4639cc2ee3bf1499d0143c9ee1982407542759b` (origin/main). GM image sha256
`9713631690eef5f1a0df510993d51c81522e3038860adaf94422e43db2a1410f`.
Built in a detached worktree of that commit, no local change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`);
`tools/board.sh` was the one of `b4639cc2` for every run of the session. The
console was captured by board.sh from the leased bridge.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
# overlay (-DEXTRA_CONF_FILE):
#   CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
#   CONFIG_GLMARK2_ARGS="-b terrain"
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-b4639cc2-hwperf GM
```

```
  GLMARK2 (18) seq 1: score 1 status 1 (pass) scenes ran 1 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0001,6104003f,00258320 back_after=96s unsupported=0
```

Files: `GM.console.txt` (the run's console), `hwperf-decode.txt`
(`tools/pvr-hwperf/decode.py --core-mhz 800 --open-questions` over it),
`cases.tsv` (`slices.py cases`). The drains print between frames, so the
scene's frame time here is not a score.

## When the terrain draw's geometry starts

After the `3d` tasks of both 256x256 maps have ended, in every drained frame.
Kicks as in `docs/notes/pvr-terrain-heavy-kick.md`: the longest `ta` task is
the terrain draw (seq 137, 188, ... 443), the two kicks before it are the
height map and the normal map. The log does not name passes; this rests on the
kick order and the durations. Frames 1 to 7 (drains 3 to 9):

| | value |
|---|---|
| terrain `ta` start after the height map's `3d` end | 0.575 to 0.584 ms |
| terrain `ta` start after the normal map's `3d` end | 0.174 to 0.180 ms |
| failed fence checks before the terrain `ta` (`ufo_fail`) | 5 or 6 |
| height map `3d`, mean | 6.76 ms |
| normal map `3d`, mean | 0.27 ms |
| terrain `ta`, mean | 14.88 ms |
| terrain `3d`, mean | 17.21 ms |

In `2026-12-23-am62p-glmark2-b593a1dd-hwperf`, before the fence, the terrain
`ta` started 7.0 to 7.1 ms before the end of the height map's `3d` and 7.6 ms before the
normal map's.

One 20 ms re-post line in each of the 8 drained frames, no fence timeout, no GPU recovery. The
decoder finds the waited kick not started at the re-post in all 8. Each drain
printed the cap of 80 kick lines, so a frame's last kicks have no line.
