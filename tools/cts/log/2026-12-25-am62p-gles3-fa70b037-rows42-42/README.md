<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree row 42 (image 43) at fa70b037

commit: fa70b037ba5ce39ef485f812a8278a42f5398cfd

Plan #337 item rerun-r42-r45 (issue #313): a rerun of row 42 of `tools/cts/am62p-gles3-tree.txt` (texture.size, texture.specification, texture.swizzle and texture.units) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-25 21:18 to 21:24 (the runner's clock, UTC), at the newest origin/main commit, which contains fbb66a2bb (the USC program block covers the instruction prefetch past its end), the fix named for the two `all_units.mixed` Fails of family pvr-units-mixed-array-3d. `tools/cts/gles3-rerun-rows.py --case 'dEQP-GLES3.functional.texture.units.all_units.mixed.*'` names row 42 (img43). Row 45 (family pvr-tf-fragment-varyings) was not run: the commit of fix-tf-mat-link ('pvr online: transform_feedback array_element mat3/mat4 varyings link') is not on origin/main at this commit.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=42 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> fa70b037` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; the console prints `pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1`, each the library's default). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `tools/cts/am62p-gles3-preflight.sh --commit fa70b037... --rows 42` passed every check before the board was touched.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=42`, `TREE_IMAGE_DIR`, `TREE_TAG=fa70b037`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints, with the runner of the same commit. Console: the runner's own bridge capture (`BOARD_UART` from the console lease, forwarded to the task machine; the lease's serial MCP server was not used during the run, so the bridge was free).

Image (zephyr.bin sha256, build line `tree=v0.1.0-8957-gfa70b037b table=6c5b8a70`, zephyr af17c0c8aa2a):

```
img43-fa70b037 0b57a33744ab769528b6b39e84a50a8ae22275e5d147b78068a13788f6c8eef9
```

## Verdict line (tools/board.sh, verbatim)

```
board.sh am62p img43-fa70b037 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=288s
```

The image's own counters: `deqp: done: 1483 passed, 0 failed, 0 not supported, 0 warnings, complete=1` and `deqp: summary: 1483 cases begun, 1483 with a result, 0 without`. `dEQP-GLES3.functional.texture.units.all_units.mixed.0` and `.8` Pass. The console has no GPU reset or recovery line, no `CONTEXT_RESET` and no page fault; the image did not reach the 600 s RTI watchdog (it returned through its own `sample done (0): resetting the SoC`, 288 s after the reboot into it). The only watchdog lines are Linux's own on its way down into the row (`watchdog0: watchdog did not stop!`). Span from the first to the last `Test case` line: 21:19:40 to 21:22:46. The board rebooted twice, both by design (into the image, and the image's reset back into Linux).

`cases.tsv` names exactly the 1483 mustpass cases `am62p-deqp-images.sh --cases` lists for row 42, each with a result.

Board state after the row: Linux was back, the stage directory held only its stock `default.bin` (sha256 the same as before the run), the one-shot image was removed (read back), `fw_printenv` printed the same 55 lines as before the run, and the runner had put its U-Boot variables back as they were.

Redaction: the console carries U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow node and the banner's console device by hand). `imx95-redact-check.py --check` is clean over this slice. The capture's time stamp at the start of each console line is dropped.
