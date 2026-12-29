<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 3-5 (images 4-6) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r3: rows 3-5 of `tools/cts/am62p-gles3-tree.txt` (`fragment_ops.blend.fbo_srgb` to `shaders.builtin_functions.precision.acosh`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 01:01 to 01:13 (UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=3-5 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `am62p-gles3-preflight.sh --commit 71b4dafc --rows 3-5` was all ok before the board was taken.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout of 71b4dafc, with `TREE_ROWS=3-5`, `TREE_IMAGE_DIR`, `TREE_TAG=71b4dafc`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file; it reported 0 bytes lost. `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=71b4dafc6 table=6c5b8a70`):

```
img4-71b4dafc eebf8bf15cd83b8062c52b221de4c05387b98b125eace09cea4c92c4ddb8c534
img5-71b4dafc 8137ef7b5e49efd56ac41d67a9201017490a8ae8efbe76cd0efcbeb0e4fea001
img6-71b4dafc 71e09338b821e9b99ec2e2263fa18dfbb9c671d99c2a987b1f717b218bdd2b4f
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img4-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=284s
board.sh am62p img5-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=159s
board.sh am62p img6-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=199s
```

The tree ended rc=0 in one pass: no row was run twice, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own reset, far from the 600 s RTI watchdog. No GPU reset line was printed. No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the three rows, each once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
