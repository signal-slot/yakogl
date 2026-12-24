<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 44-48 (images 45-49) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049-r44: the last five rows of `tools/cts/am62p-gles3-tree.txt` (texture.wrap; transform_feedback and ubo; ubo; uniform_api and vertex_array_objects; vertex_arrays and info), on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 21:37 to 21:58 (board clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=44-48 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `tools/cts/am62p-gles3-preflight.sh --commit ff166d68... --rows 44-48` was all ok before the board was touched.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=44-48`, `TREE_IMAGE_DIR`, `TREE_TAG=ff166d68`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at b4282dbb5 (the console file mode is newer than the image commit; the table, the mustpass list and the image scripts are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e); `meta.txt` of each row says `console_capture=file`. The file was filled by `tools/am62p_netboot_uart.py capture` reading the leased console's bridge as the lease forwards it to the task machine, not by `serial_read` replies passed through `tools/console_unescape.py`: these rows print 350 to 600 KB each, more than a relay through the agent can carry inside `RUN_BOUND`. `meta.txt`'s `console=` line still names the `serial_read` route, the only one the runner knows. The times in such a capture are the times the bytes reached the task machine, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img45-ff166d68 b55e1059b8e01ca29b2d28dabfcf8fa997982ebe9377191d508554118b4086e1
img46-ff166d68 a57a9be4bcc98baa51809713cfed98856aa9e636eee5725214ea071d3b81e184
img47-ff166d68 8fd468eb58540dc1fe4ed0f17b6ae308fb6f614d59e190395683615089c16434
img48-ff166d68 106324d61edff52727fd352178f99ca09165c6b1c80435e4dbf2093bbc0f0e72
img49-ff166d68 605f27f6ece7ef7f2cde06cd9489ca241fd8dde533a425310b1031c8fb1ddb3f
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img45-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=167s
board.sh am62p img46-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=235s
board.sh am62p img47-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=190s
board.sh am62p img48-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=140s
board.sh am62p img49-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=200s
```

Row 44 (img45) was run twice. Its first run, at 21:37, ended

```
board.sh am62p img45-ff166d68 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=170s lost=160
```

The image had run all of its cases (its own `deqp: summary: 1440 cases begun, 1440 with a result, 0 without`, the same `deqp: done` counters as the rerun), but the capture held 1,280 of the 1,440 result lines; by the image's counters the 160 lines it lacked were NotSupported ones, which the image prints in long bursts (the astc formats of texture.wrap). That is a loss on the console's way to the task machine, not a result (`tools/cts/README.md`, `done_lossy`), so the row was run again by itself (`TREE_ROWS=44`, a record directory of its own) at 21:55 and ended `done` with every result line; the console and the verdict line above are the rerun's. The lossy console is not in this slice. Rows 45-48 were run once.

Each image ended with its own `deqp: summary` with 0 cases left without a result, and no GPU reset line was printed. No image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened. `cases.tsv` names exactly the cases `am62p-deqp-images.sh --cases` lists for rows 44-48, each with a result.

Board state after the last row: Linux was back, the stage directory held no one-shot image, the one-shot variable was empty, and the runner had put its U-Boot variables back as they were before each run.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow node and the banner's console device by hand). `imx95-redact-check.py --check` is clean over this slice. The capture's time stamp at the start of each console line is dropped. The byte a reset leaves on the line before U-Boot SPL's banner is kept as the capture's text form shows it.
