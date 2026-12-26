<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 44-48 (images 45-49) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049-r44: the last five rows of `tools/cts/am62p-gles3-tree.txt` (texture.wrap; transform_feedback and ubo; ubo; uniform_api and vertex_array_objects; vertex_arrays and info), on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-25 10:29 to 10:50 (the runner's clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=44-48 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; each console prints `pvr_native_3d=1 (... the library's default)`). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `tools/cts/am62p-gles3-preflight.sh --commit ff166d68... --rows 44-48` passed its table and image checks before the board was touched.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=44-48`, `TREE_IMAGE_DIR`, `TREE_TAG=ff166d68`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at 5987309a0 (the console file mode is newer than the image commit; the table and the mustpass list are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e); `meta.txt` of each row says `console_capture=file`. The file was filled by `tools/am62p_netboot_uart.py capture` reading the leased console's bridge as the lease forwards it to the task machine, not by `serial_read` replies passed through `tools/console_unescape.py`: these rows print 400 to 700 KB each, more than a relay through the agent can carry inside `RUN_BOUND`. `meta.txt`'s `console=` line still names the `serial_read` route, the only one the runner knows. The times in such a capture are the times the bytes reached the task machine, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img45-ff166d68 82f42d933ea2eeca24686b342c49d18bae4aadb34eb9a80193ec92f6215d4ad1
img46-ff166d68 b4e6dc60a6fc1279f8f65e271302d5ec0b6db996366e682f32c1793e94e02c6b
img47-ff166d68 d203ecccf44a05ad42d991b7b8a251e5cbc26b572b71dd632a590f7541905ccc
img48-ff166d68 f3a61dc1e737637ef1139d5c1ce0656a57d2ce56aee85295f18cbc58c4c404d8
img49-ff166d68 8613a88780241a6c39c3a89abef8ecf593ad64144c332b3a6022fb2bea9bb78f
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img45-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=163s
board.sh am62p img46-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=239s
board.sh am62p img47-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=194s
board.sh am62p img48-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img49-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=203s
```

Row 44 (img45) was run twice. Its first run, at 10:29, ended

```
board.sh am62p img45-ff166d68 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=165s lost=114
```

The image had run all of its cases (its own `deqp: summary: 1440 cases begun, 1440 with a result, 0 without`, the same `deqp: done` counters as the rerun), but the capture lacked result lines; the ones it lacked were NotSupported ones, which the image prints in long bursts (the astc formats of texture.wrap), and every Pass line was there. That is a loss on the console's way to the task machine, not a result (`tools/cts/README.md`, `done_lossy`), so the row was run again by itself (`TREE_ROWS=44`, a record directory of its own) at 10:47 and ended `done` with every result line; the console and the verdict line above are the rerun's. The lossy console is not in this slice. Rows 45-48 were run once.

Each image ended with its own `deqp: summary` with 0 cases left without a result, and no GPU reset line was printed. No image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened. `cases.tsv` names exactly the cases `am62p-deqp-images.sh --cases` lists for rows 44-48, each with a result.

Board state after the last row: Linux was back, the stage directory held no one-shot image, the one-shot variable was empty, and the runner had put its U-Boot variables back as they were before each run.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow node and the banner's console device by hand). `imx95-redact-check.py --check` is clean over this slice. The capture's time stamp at the start of each console line is dropped. The byte a reset leaves on the line before U-Boot SPL's banner is kept as the capture's text form shows it.
