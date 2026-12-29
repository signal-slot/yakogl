<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree row 39 (image 40) at 19526ee6

commit: 19526ee6f9f7ab882dba4f0ee9583cad13a4b529

Plan #337 item rerun-fixes2 (issues #313, #1285): the rerun of the tree row that holds the five `pvr-3d-projected-lod` cases (`tools/cts/am62p-gles3-families/pvr-3d-projected-lod.txt`), on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 00:47 to 00:51 (the runner host's clock, UTC). The commit was origin/main's tip at the run and contains the family's fix c7f56f721 (`pvr: a mipmapped native 3D draw runs the plane-gradient program, not the one-level variant`, host test `tests/pvr_3d_projected.rs`). `tools/cts/gles3-rerun-rows.py --case 'dEQP-GLES3.functional.texture.mipmap.3d.projected.*'` names row 39 (img40, 12 cases) as the only row with them.

Commands, from a checkout of the commit: the image line `DEQP_MODULE=gles3 TREE_ROWS=39 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-19526ee6 19526ee6` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply), then the board line `BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=build/deqp/am62p-gles3-19526ee6 TREE_TAG=19526ee6 TREE_ROWS=39 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-19526ee6`: the two lines `TREE_ROWS=39 RUN_BOUND=900 BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh am62p gles3` prints, run by hand so that the board was not held during the build. The console came from the leased serial bridge. Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`.

Image (zephyr.bin sha256, build line `tree=19526ee6f table=6c5b8a70`):

```
img40-19526ee6 bfe7dc8834b2b4c4905ef758ad04f9492db2d26b0d52a13d534065e97e864a27
```

## Verdict line (tools/board.sh, verbatim)

```
board.sh am62p img40-19526ee6 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=172s
```

The image ended with `deqp: summary: 894 cases begun, 894 with a result, 0 without`. No GPU reset line, no watchdog end; the board rebooted once, by design (the image resets back into Linux).

## Against the last run of this row

Against `2026-12-24-am62p-gles3-bcd80684-rows39-44` (img40), case by case over the 894 cases, exactly five change, each from Fail to Pass: `texture.mipmap.3d.projected.linear_nearest_mirror`, `nearest_linear_clamp`, `nearest_linear_repeat`, `nearest_nearest_clamp` and `nearest_nearest_repeat`. All twelve `texture.mipmap.3d.projected` cases pass. Every other case has the status it had.

## Span

From the first to the last `Test case` line (host relay clock): 67 s. `back_after` is in the verdict line.

Board state: the U-Boot environment (`fw_printenv`) and the checksums of the files under `/boot` were taken before the row and compared after it; both were identical, and the stage directory held only the file it held before.

Redaction: the console carries U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow node and the banner's console device by hand). `imx95-redact-check.py --check` is clean over this slice. The capture's time stamp at the start of each console line is dropped.
