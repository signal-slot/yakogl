<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 34-38 (images 35-39) at 87f17408

commit: 87f17408d0e54fc2a153d86a275d16af9a247683

Plan #337 item rerun-3d-b2 (issues #313, #1285): rows 34-38 of `tools/cts/am62p-gles3-tree.txt` on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-28 02:39 to 02:49 (UTC). Row 34 holds the `texture.filtering.3d.sizes.*` cases that are not `linear_mipmap_linear` (22 cases). Rows 35-38 hold one `3d.sizes.*_linear_mipmap_linear` case each (`128x32x64`, `32x64x16`, `3x7x5`, `4x8x8`). The commit is the one rerun-3d-a and rerun-3d-b1 used (`2026-12-26-am62p-gles3-87f17408-rows05-05`, `-rows20-29`, `2026-12-27-am62p-gles3-87f17408-rows30-33`). It contains c7f56f721 and is an ancestor of `origin/main`.

Images: built from a checkout of the commit with `DEQP_MODULE=gles3 TREE_ROWS=34-38 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-87f17408 87f17408`. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout, from the dependency layout's VK-GL-CTS.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout, with `TREE_ROWS=34-38`, `TREE_IMAGE_DIR`, `TREE_TAG=87f17408`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md`, "The console under a farm console lease (console file)"). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file. It reported no lost bytes. Those times are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=87f17408d table=6c5b8a70`):

```
img35-87f17408 1c5ee923dc5e4e3da284ebb96a5b405e0589528b6649969adac701e6bc13b596
img36-87f17408 75e111e6a6109c96073d53536ff1d632ca9e0ab7b8100c610cdc65f1a8c2ba89
img37-87f17408 9b622b8de450d440f9d33e6791000250aa9918ac5db21ad0a95c396ee593bb75
img38-87f17408 195d0bdaed1ed0500cca86844d3a785677aef45520402f6b7aedfed35a1ff7db
img39-87f17408 d46d3550dbd1b0c9d92d85b11860f2cafc0b5942b988d262f7c2ae20b2217b23
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img35-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img36-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img37-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=89s
board.sh am62p img38-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=75s
board.sh am62p img39-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
```

Each row ran once, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1` and `pvr_native_array=1` (the library's defaults). Each ended `complete=1` with its own `deqp: summary` line showing 0 cases without a result, and returned through its own reset, inside the 600 s RTI watchdog. The tally found 0 GPU reset lines in every record. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. The runner printed its `UNDO:` line before each change of its U-Boot variables and put them back as they were before the run. No one-shot image was left in the board's stage directory.

#1285 (`docs/notes/pvr-3d-mipmap-hang.md`): no hang. The four `3d.sizes.*_linear_mipmap_linear` cases of rows 35-38 each ended through their own reset in under 90 s, far inside the watchdog, with no GPU reset, and all four pass. Every case of the five rows passes. The slice has no Fail, no NotSupported and no case without a result.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as the five rows' case filters matched against the mustpass, each once.

Redaction: the consoles were redacted the same way as the rows 30-33 slice. U-Boot's boot device node in its `Booting bootflow` line is `<bootdev>`, the Toradex banner's SoM and carrier serial numbers are `<serial>`, the login banner's host is `<board-host>` and its console device is `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
