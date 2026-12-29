<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 39-43 (images 40-44) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r39: rows 39-43 of `tools/cts/am62p-gles3-tree.txt` (texture.filtering.cube, texture.format and texture.mipmap; texture.shadow.2d; texture.shadow.2d_array and cube; texture.size, specification, swizzle and units; texture.vertex), on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 01:19 to 01:35 (the task machine's clock, UTC). The other rows of the table are run at the same commit by the other t71 items of the plan, each as its own slice.

Images: built from a checkout of the commit with the image line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 YAKOGL_MSAA_FBO= DEQP_PVR_NATIVE_3D= DEQP_PVR_INSTANCE_DIVISOR= TREE_ROWS=39-43 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (the arms empty, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout into the dependency layout's `deqp-stage1-am62p-gles3` (it was not there yet on this task machine). `tools/cts/am62p-gles3-preflight.sh --commit 71b4dafc... --rows 39-43` passed every check before the board was touched.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout, with `TREE_ROWS=39-43`, `TREE_IMAGE_DIR`, `TREE_TAG=71b4dafc`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240` (the board line `board-stage.sh am62p gles3` prints), then `board-stage-lossy.py` over the record (`ok: no done_lossy row in 5 image row(s)`). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e); `meta.txt` of each row says `console_capture=file`. The file was filled by `tools/am62p_netboot_uart.py capture` reading the leased console's bridge as the lease forwards it to the task machine, as in the ff166d68 rows 44-48 slice; `meta.txt`'s `console=` line still names the `serial_read` route, the only one the runner knows. The times of such a capture are when the bytes reached the task machine, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=71b4dafc6 table=6c5b8a70`):

```
img40-71b4dafc 3fbe142ff27af28f5fd884ba66faa936f7a16e82d34b6ac83bcd39682103bf1a
img41-71b4dafc 4106e8038a152a885b3f251c1fe2e0e61dcf46a722b2301ec32c518139b7eef2
img42-71b4dafc 7bcb27115b4468890f4229e71ba0bd93f7a6837718d162a5d8b9a3b50b517c38
img43-71b4dafc cf5521de3d9824a23bfab8554db8f1759a09e305f82687234cffc967e59869be
img44-71b4dafc 9b79de4e7f7ab00f052a22163922b1d7e9567bb465104cb4335ac55960207500
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img40-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=172s
board.sh am62p img41-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=90s
board.sh am62p img42-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img43-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=274s
board.sh am62p img44-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=169s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result, and no GPU reset line was printed. No image reached the 600 s RTI watchdog: each returned through its own reset after its summary. No row was run twice, none was re-split and none was left unrun. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened. `cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names exactly the cases `am62p-deqp-images.sh --cases` lists for rows 39-43, each with a result.

Board state after the last row: Linux was back, the stage directory held no one-shot image, the one-shot variable was empty, and `yako_src`/`yako_file` were what they were before the first row.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow node and the banner's console device as the ff166d68 slices do). `imx95-redact-check.py --check` is clean over this slice. The capture's time stamp at the start of each console line is dropped.
