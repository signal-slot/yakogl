<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 11-15 (images 12-16) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049e-r11: rows 11-15 of `tools/cts/am62p-gles3-tree.txt` (`shaders.indexing` to `shaders.operator.binary_operator.right_shift_assign_effect`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-25 12:53 to 13:11 (UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=11-15 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `am62p-gles3-preflight.sh --commit ff166d68 --rows 11-15` was all ok before the board was taken.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=11-15`, `TREE_IMAGE_DIR`, `TREE_TAG=ff166d68`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at cbc6b6f3a (the console file mode is newer than the image commit; the table and the mustpass list are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file (a row's console is 0.4 to 0.8 MB, more than hand-made appends carry); it reported 0 bytes lost from the lease's buffer. `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img12-ff166d68 cc1b9ba1604d24fa097dbe3cd402c1da120260098f45a9b53b0ce78fed21e5d1
img13-ff166d68 62987874233109be93cc2a2f7846ca5b66fd650db600e2f50cc974ee2493e496
img14-ff166d68 6b744308f3b79098a3d276d18afcd6085e6cd93deda9cef6f196f7ef553beac0
img15-ff166d68 830e967562dd91effb339a4dfe130ef9e897a9b1151f644531123d654b2fbad1
img16-ff166d68 0ea1c89e408b618744580474ce21dfe7579e3f12ba7a717eec53cd48ebd59988
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img12-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=182s
board.sh am62p img13-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=164s
board.sh am62p img14-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=177s
board.sh am62p img15-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=183s
board.sh am62p img16-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=197s
```

The tree ended rc=0 in one pass: no row was run twice, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own reset, far from the 600 s RTI watchdog. No GPU reset line was printed. No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the five rows, each once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
