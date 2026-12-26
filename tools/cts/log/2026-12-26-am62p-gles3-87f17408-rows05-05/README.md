<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree row 5 (image 6) at 87f17408

commit: 87f17408d0e54fc2a153d86a275d16af9a247683

Plan #337 item rerun-3d-a (issue #313): row 5 of `tools/cts/am62p-gles3-tree.txt` (`primitive_restart` to `shaders.builtin_functions.precision.acosh`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 21:37 to 21:40 (UTC). The commit is `origin/main`'s tip of that day and contains c7f56f721. Rows 20-29 ran in the same session and are the slice `2026-12-26-am62p-gles3-87f17408-rows20-29`.

Image: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=5,20-29 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-87f17408 87f17408` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` of the same checkout, with `TREE_ROWS`, `TREE_IMAGE_DIR`, `TREE_TAG=87f17408`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file; it reported 0 bytes lost from the lease's buffer over the session. `meta.txt` says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Image (zephyr.bin sha256, build line `tree=87f17408d table=6c5b8a70`):

```
img6-87f17408 b5047fc5539497054b92db0572b84aa31dd039cea4dc9f5506b94b2d0fb77422
```

## Verdict lines (tools/board.sh, verbatim)

The run this slice holds:

```
board.sh am62p img6-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=199s
```

The row ran twice. The first run (20:57 to 21:01 UTC, the same image) ended

```
board.sh am62p img6-87f17408 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=202s lost=239
```

The image itself finished there too (`complete=1`, its `deqp: summary` line with 0 cases without a result, the same `deqp: done` line as the rerun), but the capture lacked result lines the image counted: the console stream reached the lease's buffer with two pauses of 14 to 16 s during the fast `primitive_restart` cases, and the bytes of those spans never arrived (the relay itself lost none). That is a loss on the console transport before the lease, not a board event; the runner's rule for `done_lossy` is to run the row again, and the rerun's capture is whole (as many result lines seen as the image counted). The lossy record stays under `records/` and is not in this slice.

The image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own reset, inside the 600 s RTI watchdog. No GPU reset line was printed. The row boots its image through U-Boot and resets back into Linux, so the board reboots once per run by design. The runner printed its `UNDO:` line before each change of its U-Boot variables and put them back as they were before the run; no one-shot image was left in the board's stage directory.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the row, each once.

Redaction: the console carries U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
