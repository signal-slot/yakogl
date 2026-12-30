<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree row 42 (image 43) at c550adfa

commit: c550adfa25add86610fb1b2af04630a1bf3329e1

Plan #337 item rerun-r42-depth (issue #313): row 42 of `tools/cts/am62p-gles3-tree.txt` (`texture.size.*`, `texture.specification.*`, `texture.swizzle.*`, `texture.units.*`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-30 18:17 to 18:22 (UTC). The commit was the tip of `origin/main` and contains b5cdc27ce, which restores the [0, 1] clamp of float depth uploads. The twelve `texture.specification` cases of `depth_component32f` and `depth32f_stencil8` uploads (2D and 2D array) that fail in the slice of rows 28-48 at b1f028f3 all pass here.

## What ran

```
TREE_ROWS=42 tools/cts/board-stage.sh am62p gles3
```

with `DEQP_WORK` from `tools/cts/deps-env.sh am62p`. The gles3 stage 1 beside it was built just before by `cts-build-zephyr.sh MODULE=gles3` from a checkout of the same commit, with the dependency layout's host VK-GL-CTS (93bca01) as `CTS`, and the stage reused it. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. The stage ran `tools/board.sh am62p tree` with `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`; the console was the leased console's bridge (`BOARD_UART`).

Image (zephyr.bin sha256, build line `tree=c550adfa2 table=6c5b8a70`):

```
img43-c550adfa 014e510d9a59eaad028750189ab8503971d263fd9a44556ed5d860f3b5d1b332
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img43-c550adfa rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=282s
deqp: done: 1483 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 1483 cases begun, 1483 with a result, 0 without
```

The row ran once, and the capture was whole (no `lost=` on the verdict line). The tally found 0 GPU reset lines, and `board-stage-lossy.py` found no `done_lossy` row. The board returned through its own reset, with a new `boot_id`. The runner printed its `UNDO:` line before changing its U-Boot variables and put them back as they were before the run. Its one-shot image was staged in its stage directory, `/var/yakogl`, and removed again (read back).

The row has no Fail, no NotSupported and no case without a result.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the cases of the console, each once.

Redaction: line timestamps, carriage returns and NUL bytes are dropped. U-Boot's boot device node in its `Booting bootflow` line is `<bootdev>`, the Toradex banner's SoM and carrier serial numbers are `<serial>`, the login banner's host is `<board-host>` and its console device is `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by script). `imx95-redact-check.py --check` is clean over this slice.
