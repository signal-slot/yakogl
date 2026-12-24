<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree row 39 (image 40) at 2d1c4df9

commit: 2d1c4df9fa8277a13084806c7e1052335ae6dd3d

Plan #337 item rerun-postc-fixes (issue #313): a rerun, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 22:10 to 22:13 (board clock, UTC), of the tree row the projected-LOD fix d6393ead1 (pvr online: textureProj on a native 3D texture takes the exact projected LOD (M8), family pvr-3d-projected-lod) reaches: row 39 of `tools/cts/am62p-gles3-tree.txt` (texture.filtering.cube, texture.format, texture.mipmap), which holds the 12 mustpass `texture.mipmap.3d.projected.*` cases. The commit is origin/main's tip when the session started; it contains d6393ead1, which landed after C (bcd80684, whole-tree slice `2026-12-24-am62p-gles3-bcd80684-rows39-44`).

Result: the 894 cases of the row give, case for case, the same status as at C (861 Pass, 28 NotSupported, 5 Fail). The five Fails are the same five `texture.mipmap.3d.projected` cases as at C (`linear_nearest_mirror`, `nearest_linear_clamp`, `nearest_linear_repeat`, `nearest_nearest_clamp`, `nearest_nearest_repeat`, each 'Image verification failed'); the other seven projected cases pass, as they did at C. So d6393ead1 does not flip the family's cases on the board. No case hung: the row ran to its summary with no watchdog reset (#1285 is not involved; the row has no texture.filtering.3d case).

Commands, from a checkout of the commit: the two lines `TREE_ROWS=1,39 tools/cts/board-stage.sh am62p gles3` prints (`BOARD_STAGE_DRY_RUN=1`), each run by hand so that the board was not held during the image build. Rows 1 and 39 were built and run together; each row is its own slice. The image line: `DEQP_MODULE=gles3 YAKOGL_MSAA_FBO= DEQP_PVR_NATIVE_3D= DEQP_PVR_INSTANCE_DIVISOR= TREE_ROWS=1,39 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-2d1c4df9 2d1c4df9` (the arms unset, so the library and gles3 defaults apply: native 3D and native 2D arrays on, msaa-fbo on; `RUSTUP_TOOLCHAIN=nightly` as the stage exports it). The board line: `BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=build/deqp/am62p-gles3-2d1c4df9 TREE_TAG=2d1c4df9 TREE_ROWS=1,39 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-2d1c4df9`, with the console taken from the leased serial bridge (`BOARD_UART` from the lease's console host and port), then the stage's `board-stage-lossy.py` over the record (no `done_lossy` row). Stage 1: the layout's DEQP_WORK (`deps-env.sh --build --board am62p DEQP_WORK`) and beside it the gles3 stage 1, built by `cts-build-zephyr.sh MODULE=gles3` as board-stage.sh builds it, both VK-GL-CTS 93bca01, built for this session.

Image (zephyr.bin sha256, build line `tree=2d1c4df9f table=6c5b8a70`):

```
img40-2d1c4df9 0d8076a5f222336ac893e42ccb71c053ae47c99441f9f93a75b221b228104713
```

## Verdict line (tools/board.sh, verbatim)

```
board.sh am62p img40-2d1c4df9 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=149s
```

The image ended with its own `deqp: summary` (894 cases begun, 894 with a result, 0 without), and no GPU reset line was printed.

Board state: the U-Boot environment (`fw_printenv`) and the checksums of the files under `/boot` and the stage directory were taken before the first row and compared after the last: both identical (the runner put its own `yako_file` back itself). The board reboots once per row by design; no other reboot happened, no row was run twice.

Redaction: the console carries U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, and the Toradex banner's SoM and carrier serial numbers as `<serial>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
