<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree row 18 (image 19) at d1805d30

commit: d1805d300b8685f57238d65013fd5cc10e12ddbb

Plan #337 item rerun-r18b (issue #313): row 18 of `tools/cts/am62p-gles3-tree.txt` (`shaders.random.*`, `shaders.return.*`, `shaders.scoping.*`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-29 15:51 to 15:54 (UTC). The commit is an ancestor of `origin/main` and contains f58b2c137, the fix for `dEQP-GLES3.functional.shaders.random.all_features.vertex.28`. That case passes here.

Images: built from a checkout of the commit with `DEQP_MODULE=gles3 TREE_ROWS=18 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-d1805d30 d1805d30`. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout, with the dependency layout's host VK-GL-CTS (93bca01) as `CTS`.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout, with `TREE_ROWS=18`, `TREE_IMAGE_DIR`, `TREE_TAG=d1805d30`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. These are the image and board commands `tools/cts/board-stage.sh am62p gles3` runs; the stage itself was not used. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md`, "The console under a farm console lease (console file)"). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file. It reported no lost bytes. Those times are the times of the appends, so this record makes no timing claim finer than `back_after`.

Image (zephyr.bin sha256, build line `tree=d1805d300 table=6c5b8a70`):

```
img19-d1805d30 ca1f7ca8f4ccae42d4238e59e5bac08261b784f936b1d8c2b5406b66174bd03c
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img19-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=162s
deqp: done: 1932 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 1932 cases begun, 1932 with a result, 0 without
```

The row ran once, and the capture was whole (no `lost=` on the verdict line). The image printed `deqp: pvr_native_3d=1` and `pvr_native_array=1` (the library's defaults). The tally found 0 GPU reset lines, and `board-stage-lossy.py` found no `done_lossy` row. The board returned through its own reset. The runner printed its `UNDO:` line before changing its U-Boot variables and put them back as they were before the run. No one-shot image was left in the board's stage directory.

Every case of the row passes. The slice has no Fail, no NotSupported and no case without a result.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the cases of the console, each once.

Redaction: relay timestamps, carriage returns and NUL bytes are dropped. U-Boot's boot device node in its `Booting bootflow` line is `<bootdev>`, the Toradex banner's SoM and carrier serial numbers are `<serial>`, the login banner's host is `<board-host>` and its console device is `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by script). `imx95-redact-check.py --check` is clean over this slice.
