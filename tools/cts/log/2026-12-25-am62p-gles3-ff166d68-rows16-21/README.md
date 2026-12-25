<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 16-21 (images 17-22) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049d-r16: rows 16-21 of `tools/cts/am62p-gles3-tree.txt` (`shaders.operator` from `binary_operator.right_shift_assign_result` to `sequence`, `unary_operator`, `shaders.precision`, `preprocessor`, `qualification_order`, `random`, `return`, `scoping`, `struct`, `switch`, `swizzle_math_operations`, `swizzles`, `texture_functions`, `uniform_block`, `state_query`, `texture.compressed`, and `texture.filtering` 2d, 2d_array and the mustpass `3d.combinations`). Run on the Verdin AM62P (PowerVR BXS-4-64) on 2026-12-25 from 14:30 to 14:55 (host clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the image line that `board-stage.sh am62p gles3` prints: `DEQP_MODULE=gles3 TREE_ROWS=16-21 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68`. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`. `am62p-gles3-preflight.sh --commit ff166d684 --rows 16-21` printed `preflight: all ok` before the board run.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=16-21`, `TREE_IMAGE_DIR`, `TREE_TAG=ff166d68`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`, the board line that `board-stage.sh am62p gles3` prints. The runner was main's at cbc6b6f3a, because the console-file mode is newer than the image commit. The table, the mustpass list, the stage-1 scripts and the image scripts are the same files at both commits.

Console: the console-file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e); `meta.txt` of each row says `console_capture=file`. The session held the console lease. The file was fed by a small reader that appended the raw bytes of the leased serial bridge, which connected forwards into the task machine; it held one connection for the whole session, with no reconnect. The times in such a capture are the times of the reads, so the per-line stamps were left out of the console files below (each starts with a three-line SPDX and title header), and this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=ff166d684`, Zephyr `af17c0c8aa2a`):

```
img17-ff166d68 e50a4a44161a3c80d4e2444781831eda864561e7f4a8d9d26fd7eee95ea4adc7
img18-ff166d68 db1b8be0fe4944a004e43658690b53ae1065e0c55d63240f9b7104959b49d6b0
img19-ff166d68 dac84ab712d7399112a3aee71a5eeeba339364cbea3825ceaaada55dc389aa92
img20-ff166d68 d49192b15e19670b05744bed6b93ad500282aa2731ecb63115c6d4e3283a1e1e
img21-ff166d68 f3f45c34c2dbb376f0ae8b63cb69fb933ec6c1c8b289d1c24402803bf79b3e7b
img22-ff166d68 9ce063d43b76a554b622890112ae689785294a57fd954f2da5a4e81c9d807f5f
```

## Verdict lines (tools/board.sh, verbatim)

The tree (rows 16-21):

```
board.sh am62p img17-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=197s
board.sh am62p img18-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=149s
board.sh am62p img19-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=157s
board.sh am62p img20-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=149s
board.sh am62p img21-ff166d68 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=233s lost=69
board.sh am62p img22-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=141s
```

Row 20 (img21) once more, as `board.sh`'s header says for `done_lossy` (rerun the row until the capture is whole), with `TREE_ROWS=20` into a record of its own:

```
board.sh am62p img21-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=253s
```

The first img21 run's image counted all its cases (`deqp: summary: 1890 cases begun, 1890 with a result, 0 without`), but its console lost one run of bytes in the fast `texture.compressed.astc.endpoint_value_ldr` NotSupported cases: one `Test case` line is cut and spliced into the next, and 69 result lines are missing. The reader appended every byte its connection received, so the bytes were lost before the task machine. That console is not in this slice; `img21-ff166d68.console.txt` is the rerun's, which `deqp-uart-tally.py --lost` reads whole.

Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)` and ended with its own `deqp: summary` with 0 cases left without a result. No image printed a GPU reset line or reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. No other reboot happened. Both `board.sh tree` runs exited 0.

Board state: the U-Boot environment (`fw_printenv`) and the sha256 of every file under `/boot` and the stage directory were taken before the first row and again after the rerun. Both were identical.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>`. The tools were `tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow and banner words. `imx95-redact-check.py --check` is clean over this slice. The few bytes a reset leaves on the line before U-Boot SPL's banner are kept as the bridge gave them.
