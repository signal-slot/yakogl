<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 27-30 (images 28-31) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r27 (issue #1285): the `texture.filtering.3d.formats` `linear_mipmap_linear` cases rgb9_e5, rgba4, rgba8 and rgba8_snorm of `tools/cts/am62p-gles3-tree.txt`, one case an image, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 05:39 to 05:47 (host clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=27-30 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; `CONFIG_DEQP_PVR_NATIVE_3D=-1` in each image). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout of 71b4dafc, with `TREE_ROWS=27-30`, `TREE_IMAGE_DIR`, `TREE_TAG`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The file was written by `tools/am62p_netboot_uart.py capture` connected to the leased console bridge for the whole session (the serial MCP was not used), so the bytes and their times are those of a bridge capture; `meta.txt` of each row says `console_capture=file`.

Images (zephyr.bin sha256, build line `tree=71b4dafc6 table=6c5b8a70`):

```
img28-71b4dafc cc4605d8e049833ad7d0f7b897ac1d8e3def1f03f96e7f6f016a4b9745c6f278
img29-71b4dafc 83664987fb173293fa7dbb7387475c89417f1ca2c11063f07371fc3aab8aec7b
img30-71b4dafc 8d1fd4933e1367e9d8e5cb7dd4b1c8bb58867b6078a25ad3b70f00cdd3b3aefa
img31-71b4dafc b2a2205a25a88a66687c157d70ad750431cd2e481b4fa2c19e6d2538616cc99d
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img28-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
board.sh am62p img29-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=83s
board.sh am62p img30-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=83s
board.sh am62p img31-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
```

Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)`, ran its one case to `Pass` within about a second of its `Test case` line, and ended with its own `deqp: summary: 1 cases begun, 1 with a result, 0 without`. No GPU reset line was printed and no image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. (The `reset=yes` of the `display link` line is the DSI host reset of the display bring-up, not a GPU reset.) Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened and no row was rerun.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the two banner words by hand). `imx95-redact-check.py --check` is clean over this slice.
