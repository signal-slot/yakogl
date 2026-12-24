<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree row 1 (image 2) at 2d1c4df9

commit: 2d1c4df9fa8277a13084806c7e1052335ae6dd3d

Plan #337 item rerun-postc-fixes (issue #313): a rerun, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 22:07 to 22:10 (board clock, UTC), of the tree row the fbo float completeness fix b5e6e7d8d (gl: unsized red/rg float textures are colour-renderable only with EXT_color_buffer_float, family gl-fbo-float-unsized-renderable) reaches: row 1 of `tools/cts/am62p-gles3-tree.txt` (draw, fbo.api/blit/color/completeness/depth), which holds the 226 mustpass `fbo.completeness.renderable.texture.*` cases that go through the fixed completeness check. The commit is origin/main's tip when the session started; it contains b5e6e7d8d, which landed after C (bcd80684, whole-tree slice `2026-12-11-am62p-gles3-bcd80684-rows00-05`).

The family's own two cases (`fbo.completeness.renderable.texture.color0.red_float` and `.rg_float`) are not in `tools/cts/gles3-mustpass.txt`, and the AM62P images run only mustpass cases, so no tree row runs them: this slice cannot show them flip. What it shows is that the 1905 mustpass cases of the row give, case for case, the same status as at C (1650 Pass, 255 NotSupported, no Fail).

Commands, from a checkout of the commit: the two lines `TREE_ROWS=1,39 tools/cts/board-stage.sh am62p gles3` prints (`BOARD_STAGE_DRY_RUN=1`), each run by hand so that the board was not held during the image build. Rows 1 and 39 were built and run together; each row is its own slice. The image line: `DEQP_MODULE=gles3 YAKOGL_MSAA_FBO= DEQP_PVR_NATIVE_3D= DEQP_PVR_INSTANCE_DIVISOR= TREE_ROWS=1,39 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-2d1c4df9 2d1c4df9` (the arms unset, so the library and gles3 defaults apply: native 3D and native 2D arrays on, msaa-fbo on; `RUSTUP_TOOLCHAIN=nightly` as the stage exports it). The board line: `BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=build/deqp/am62p-gles3-2d1c4df9 TREE_TAG=2d1c4df9 TREE_ROWS=1,39 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-2d1c4df9`, with the console taken from the leased serial bridge (`BOARD_UART` from the lease's console host and port), then the stage's `board-stage-lossy.py` over the record (no `done_lossy` row). Stage 1: the layout's DEQP_WORK (`deps-env.sh --build --board am62p DEQP_WORK`) and beside it the gles3 stage 1, built by `cts-build-zephyr.sh MODULE=gles3` as board-stage.sh builds it, both VK-GL-CTS 93bca01, built for this session.

Image (zephyr.bin sha256, build line `tree=2d1c4df9f table=6c5b8a70`):

```
img2-2d1c4df9 7dc3009a6367ed380834f8b4fa91703b026003a1ed5f166eb55f3bd15b4ad406
```

## Verdict line (tools/board.sh, verbatim)

```
board.sh am62p img2-2d1c4df9 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=200s
```

The image ended with its own `deqp: summary` (1905 cases begun, 1905 with a result, 0 without), and no GPU reset line was printed.

Board state: the U-Boot environment (`fw_printenv`) and the checksums of the files under `/boot` and the stage directory were taken before the first row and compared after the last: both identical (the runner put its own `yako_file` back itself). The board reboots once per row by design; no other reboot happened, no row was run twice.

Redaction: the console carries U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, and the Toradex banner's SoM and carrier serial numbers as `<serial>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
