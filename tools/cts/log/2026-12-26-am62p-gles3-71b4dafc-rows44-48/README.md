<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 44-48 (images 45-49) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r44: the last five rows of `tools/cts/am62p-gles3-tree.txt` (texture.wrap; transform_feedback and ubo; ubo and uniform_api.info_query; uniform_api and vertex_array_objects; vertex_arrays and info) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 07:06 to 07:25 (UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=44-48 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` (`CFLAGS=-O2 CXXFLAGS=-O2`, as `board-stage.sh` builds it) from the same checkout. `am62p-gles3-preflight.sh --commit 71b4dafc... --rows 44-48` passed its table and image checks (the generator's table, every mustpass case matched once, 5 images built at 71b4dafc) before the board was taken; its environment checks were set on the run's command line below.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout of 71b4dafc, with `TREE_ROWS=44-48`, `TREE_IMAGE_DIR`, `TREE_TAG=71b4dafc`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e); `meta.txt` of each row says `console_capture=file`. The file was filled by `tools/am62p_netboot_uart.py capture` reading the leased console's bridge as the lease forwards it to the task machine (the serial MCP server did not hold it), as in the ff166d68 slice of these rows: they print 400 to 700 KB each. `meta.txt`'s `console=` line still names the `serial_read` route, the only one the runner knows. The times in such a capture are the times the bytes reached the task machine, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=71b4dafc6 table=6c5b8a70`):

```
img45-71b4dafc 9d9dab6da5f56cc8fdcd1a5eabf2a43ebc8f91d9fe02191b39732572f4bdf9d3
img46-71b4dafc 131337e09cb4eb19478741b24b966d056295ceae86c94932907debb86666635a
img47-71b4dafc 61c5177b5e9acf6c8b4cfa7b3ed4916fd880f0f5217d4810968af5f2387113ee
img48-71b4dafc d63548ba8c779b45bfd3233b365d7ec0d5d74ebfa4ccf3de8bfc7c456e6b1a25
img49-71b4dafc e16bc35e6de0706729c8ebe27839d5125cb4bac6588d1c490b27f681476353d7
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img45-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=171s
board.sh am62p img46-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=249s
board.sh am62p img47-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=234s
board.sh am62p img48-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=156s
board.sh am62p img49-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=205s
```

The tree ended rc=0 in one pass: no row was run twice, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own `sample done (0): resetting the SoC`, far from the 600 s RTI watchdog. No GPU reset line was printed. No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names exactly the cases `am62p-deqp-images.sh --cases` lists for rows 44-48, each once and each with a result.

Board state after the last row: Linux was back, the stage directory held no one-shot image and the one-shot variable was empty.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. The capture's time stamp at the start of each console line is dropped, and so are carriage returns and NUL bytes.
