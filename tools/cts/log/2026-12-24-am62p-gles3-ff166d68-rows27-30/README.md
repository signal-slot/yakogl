<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 27-30 (images 28-31) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049d-r27 (issue #1285): the `texture.filtering.3d.formats` `linear_mipmap_linear` cases rgb9_e5, rgba4, rgba8 and rgba8_snorm of `tools/cts/am62p-gles3-tree.txt`, one case an image, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 08:50 to 09:00 (host clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=27-30 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; `CONFIG_DEQP_PVR_NATIVE_3D=-1` in each image). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=27-30`, `TREE_IMAGE_DIR`, `TREE_TAG`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at 89192e491 (the console file mode is newer than the image commit; the table, the mustpass list and the image scripts are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e): the session held the console lease and appended its replies through `tools/console_unescape.py`; `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends (img30 and img31 were appended in larger batches, so their `back_after` is later than the board's own return), so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img28-ff166d68 cf2636d3483e8dfac0552f7cb386185541a0d3f1055ec087d61efa7419fcd457
img29-ff166d68 609cdc633c4ae8e4d568214b25a0724fd99d1ac8a5ebb20b154893277a630c75
img30-ff166d68 041ed2510c4aad9c39f7c04d357659b10eafa1bf5c960ca2a219c93e2b011cd7
img31-ff166d68 0305196b494400031c08e5df6b0b6ddc660458069f346fa9b61f3ae1c6132fc7
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img28-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=94s
board.sh am62p img29-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=104s
board.sh am62p img30-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=143s
board.sh am62p img31-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=154s
```

Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)`, ran its one case to `Pass`, and ended with its own `deqp: summary: 1 cases begun, 1 with a result, 0 without`. No GPU reset line was printed and no image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened and no row was rerun.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the two banner words by hand). `imx95-redact-check.py --check` is clean over this slice. The bytes a reset leaves on the line before U-Boot SPL's banner are kept as the console MCP showed them.
