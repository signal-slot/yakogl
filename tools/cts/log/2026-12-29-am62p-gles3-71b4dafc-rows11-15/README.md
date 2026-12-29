<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 11-15 (images 12-16) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r11: rows 11-15 of `tools/cts/am62p-gles3-tree.txt` (`shaders.indexing` to `shaders.operator.binary_operator.right_shift_assign_effect`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-29 16:24 to 16:41 (UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of exactly the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=11-15 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `gen-am62p-gles3-tree.py --check` gave 49 images, and `am62p-gles3-preflight.sh --commit 71b4dafc --rows 11-15` was all ok before the first row.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout, with `TREE_ROWS=11-15`, `TREE_IMAGE_DIR`, `TREE_TAG=71b4dafc`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file; it reported 0 bytes lost from the lease's buffer. `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=71b4dafc6 table=6c5b8a70`):

```
img12-71b4dafc 4003e46aa0ea7d0110884f0a21c2ada4dbb9483b7a3df798f056e8afee481e6b
img13-71b4dafc da58a13f2f6f0a0c52aa2edd8e6f6cec10986ba21b5652cf208b12e3056b7fce
img14-71b4dafc ac86308ccb263504a7d2a4fc584749aa2b6b2d40c1acad423f82730c4a2f641a
img15-71b4dafc e576891d72bca8ebe24b4c1ec63eebebc3583170e2cfcea55cb09d506c3051be
img16-71b4dafc feb0b3ca1fae973c8c9637312875291e443426007173803e4d7d653743f7af05
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img12-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img13-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=156s
board.sh am62p img14-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=180s
board.sh am62p img15-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img16-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=193s
```

The tree ended in one pass: no row was run twice, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own reset, far from the 600 s RTI watchdog. No GPU reset line was printed. No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the five rows, each once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
