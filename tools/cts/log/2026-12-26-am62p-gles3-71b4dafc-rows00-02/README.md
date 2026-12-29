<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 0-2 (images 1-3) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r0: rows 0-2 of `tools/cts/am62p-gles3-tree.txt` (`attribute_location` to `fragment_ops.blend.default_framebuffer`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 01:51 to 02:01 (UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of exactly the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=0-2 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `gen-am62p-gles3-tree.py --check` gave 49 images, and `am62p-gles3-preflight.sh --commit 71b4dafc --rows 0-2` was all ok before the board was taken.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout, with `TREE_ROWS=0-2`, `TREE_IMAGE_DIR`, `TREE_TAG=71b4dafc`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file; it reported 0 bytes lost from the lease's buffer. `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=71b4dafc6 table=6c5b8a70`):

```
img1-71b4dafc 913f31feb9d8ba4e65a61f2476283754aae2a0950fde8757e76bb9f30cab9139
img2-71b4dafc 3d717ee1a2e09ef5c5092df28418e2e208da78af974d01b70f11c58d9f522489
img3-71b4dafc 8e161239b315682e71465adad80cd4e8164f107e43f4534ee4a0640cfb69fb84
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img1-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=162s
board.sh am62p img2-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=211s
board.sh am62p img3-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=174s
```

The tree ended in one pass: no row was run twice, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own reset, far from the 600 s RTI watchdog. No GPU reset line was printed. No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the three rows, each once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
