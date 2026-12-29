<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-am62p-glmark2-b593a1dd-hwperf-rering

Verdin AM62P, glmark2 `-b terrain` with the PowerVR HWPerf drain of terrain's first 8 frames, arm `hwperf-rering` of plan #518 item board-open-questions (#1199). Built from origin/main `b593a1dd` with no local change:

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt build/am62p-b593a1dd-hwperf-rering GM
# overlay (-DEXTRA_CONF_FILE):
#   CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
#   CONFIG_GLMARK2_ARGS="-b terrain"
#   CONFIG_YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS=y
BOARD_BOOT=uboot-mmc tools/board.sh am62p run build/am62p-b593a1dd-hwperf-rering/GM/zephyr/zephyr.bin records/am62p/glmark2-b593a1dd-hwperf-rering GM
```

Files: `GM.console.txt` (the run's console.txt), `hwperf-decode.txt` (`tools/pvr-hwperf/decode.py --core-mhz 800 --open-questions` over it), `cases.tsv` (`slices.py cases`). The drains print between frames, so the scene's frame time here is not a score. The verdict lines board.sh printed:

```
  GLMARK2 (18) seq 1: score 1 status 1 (pass) scenes ran 1 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
  verdict record: 594b1201 fc3f0001 6104003f 00258320
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0001,6104003f,00258320 back_after=88s unsupported=0
```
