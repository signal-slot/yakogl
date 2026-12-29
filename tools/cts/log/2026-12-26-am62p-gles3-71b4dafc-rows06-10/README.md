<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 6-10 (images 7-11) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r6: rows 6-10 of `tools/cts/am62p-gles3-tree.txt` (`shaders.builtin_functions.precision` to `shaders.functions`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 04:15 to 04:47 (UTC). The other rows of the table are run at the same commit by the other t71 items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=6-10 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; the script printed `YAKOGL_MSAA_FBO=1 (default)`). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `am62p-gles3-preflight.sh --commit 71b4dafc --rows 6-10` was all ok before the run.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout with `TREE_ROWS=6-10`, `TREE_IMAGE_DIR`, `TREE_TAG=71b4dafc`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file; it reported 0 bytes lost from the lease's buffer. `meta.txt` of each row says `console_capture=file`; its `console=` line still names the `console_unescape.py` route, the only one the runner knows. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, image build `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=71b4dafc6`):

```
img7-71b4dafc 7a5c5109b8ff6c935430f287cef8858d347ce77c3db5f51957a49f300f8803d8
img8-71b4dafc f38fc318dd4aeea539306231ab9f47553642b42db4db44c7a356fea08cd90a93
img9-71b4dafc a7ed9b0d66e22b60e50f2e67867b7ae059eb89c9a1263d382fb098df6b72be98
img10-71b4dafc acbef3b936b30edae8d2becd927560877b78b367ad5cd9d39b691aa015ca2ba7
img11-71b4dafc c9920e987bb2028b6c98a0a3206719939b0cfd3566eaf3dc4b37be6161c8eefa
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img7-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=472s
board.sh am62p img8-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=419s
board.sh am62p img9-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=481s
board.sh am62p img10-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=231s
board.sh am62p img11-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=164s
```

The tree ended `TREE-EXIT` in one pass: no row was run twice, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own reset inside the 600 s RTI watchdog. No GPU reset line was printed. No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the five rows, each once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. The capture's time stamp at the start of each console line is dropped; carriage returns and NUL bytes are dropped.
