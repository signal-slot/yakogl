<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 35-38 (images 36-39) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r35 (issue #1285): the `texture.filtering.3d.sizes` `linear_mipmap_linear` cases 128x32x64, 32x64x16, 3x7x5 and 4x8x8 of `tools/cts/am62p-gles3-tree.txt`, one case an image, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-29 21:14 to 21:21 (host clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=35-38 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; `CONFIG_DEQP_PVR_NATIVE_3D=-1` in each image). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout of 71b4dafc, with `TREE_ROWS=35-38`, `TREE_IMAGE_DIR`, `TREE_TAG`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The file was written for the whole session by `tools/cts/imx8mp-glmark2-console-relay.py --from-now`, which reads the leased console's serial MCP server once a second (it ended with `relay: 56952 bytes, lost 0`); `meta.txt` of each row says `console_capture=file`. The times in the consoles are when `board.sh` read the file, so no timing claim finer than a few seconds is made from them.

Images (zephyr.bin sha256, build line `tree=71b4dafc6 table=6c5b8a70`):

```
img36-71b4dafc 84cd02cb4ebd428161c736b76eecce1802d85b5f8cea0f8e2dc554af4c618a7f
img37-71b4dafc 99c2ab2a020644e4def64ab888f2b14eed05641fbfa9cadb37c98aba530e43f8
img38-71b4dafc f19bb2794cfa5a8afeb7c7a67e20d46144d63d0106a71e44bf8d6b504395a9dc
img39-71b4dafc 495d0a114764649d07cc7998cc986f59a9691fb51cc5f40e0f572767f9b97a13
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img36-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
board.sh am62p img37-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
board.sh am62p img38-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=78s
board.sh am62p img39-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=80s
```

Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)`, ran its one case to `Pass` (the `Test case` line and the `deqp: Pass` line carry the same or the next second's stamp), and ended with its own `deqp: summary: 1 cases begun, 1 with a result, 0 without`. No GPU reset line was printed and no image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. (The `reset=yes` of the `display link` line is the DSI host reset of the display bring-up, not a GPU reset.) Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened, no capture lost bytes and no row was rerun.

Before the first row the board's stage directory held a one-shot image of another session's interrupted run (an `once-img6-*.bin` of another commit; `yako_once` was already empty). It was removed after `tools/board.sh am62p disarm`, as `tools/cts/README.md` section 2e says; it took no part in this run.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow node and the two banner words by hand). `imx95-redact-check.py --check` is clean over this slice.
