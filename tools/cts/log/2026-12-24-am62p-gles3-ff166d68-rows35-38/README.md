<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 35-38 (images 36-39) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049c-r35 (issue #1285): the last four `texture.filtering.3d.sizes` `linear_mipmap_linear` cases of `tools/cts/am62p-gles3-tree.txt`, one case an image, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 01:01 to 01:09 (board clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=35-38 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; `CONFIG_DEQP_PVR_NATIVE_3D=-1` in each image). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=35-38`, `TREE_IMAGE_DIR`, `TREE_TAG`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at 6f1ad7a69 (the console file mode is newer than the image commit; the table, the mustpass list and the image scripts are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e): the session held the console lease and appended its replies through `tools/console_unescape.py`; `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img36-ff166d68 6ae47fac16a3cc7940469969230cafaed8c8fd903bc60af0249accdeccd88fc0
img37-ff166d68 4bee049414b0637e1fb4e1a2f17f9506cf5b4f18c44e79c328f61288db76fc68
img38-ff166d68 03ec13517d7a3707ac55900ca172ed29e2605d0f5186f505a77786083c49811d
img39-ff166d68 9a34d217da765712e77381c9f496ba7443232eb3a488f3b163a626a5a3ebcce6
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img36-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=94s
board.sh am62p img37-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=89s
board.sh am62p img38-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=99s
board.sh am62p img39-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=99s
```

Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)`, ran its one case to `Pass`, and ended with its own `deqp: summary: 1 cases begun, 1 with a result, 0 without`. No GPU reset line was printed and no image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened and no row was rerun.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the two banner words by hand). `imx95-redact-check.py --check` is clean over this slice. The two bytes a reset leaves on the line before U-Boot SPL's banner are kept as the console MCP showed them.
