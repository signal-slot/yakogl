<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 16-21 (images 17-22) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049d-r16: rows 16-21 of `tools/cts/am62p-gles3-tree.txt`. They cover `shaders.operator` from `binary_operator.right_shift_assign_result` to `sequence`, then `unary_operator`, `shaders.precision`, `preprocessor`, `qualification_order`, `random`, `return`, `scoping`, `struct`, `switch`, `swizzle_math_operations`, `swizzles`, `texture_functions`, `uniform_block`, `state_query`, `texture.compressed`, and `texture.filtering` 2d, 2d_array and the mustpass `3d.combinations`. Run on the Verdin AM62P (PowerVR BXS-4-64) on 2026-12-25 from 20:17 to 20:37 (host clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the image line that `board-stage.sh am62p gles3` prints: `DEQP_MODULE=gles3 TREE_ROWS=16-21 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68`. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` for this session. Every image's `.config` passed `check-deqp-images.py --gles3`. `am62p-gles3-preflight.sh --commit ff166d684 --rows 16-21` printed `preflight: all ok` before the board run.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=16-21`, `TREE_IMAGE_DIR`, `TREE_TAG=ff166d68`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. This is the board line that `board-stage.sh am62p gles3` prints. The runner was main's at f97effd7f, because the console-file mode is newer than the image commit. The table, the mustpass list, the stage-1 scripts and the image scripts are the same files at both commits.

Console: the console-file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e); `meta.txt` of each row says `console_capture=file`. The session held the console lease. The file was not filled from `serial_read` replies. `tools/am62p_netboot_uart.py capture` wrote the raw bytes of the leased serial bridge into it. connected forwards that bridge into the task machine. The capture held one connection for the whole session, with no reconnect. The times in such a capture are the times of the reads, so the per-line stamps were left out of the console files below. Each console file starts with a three-line SPDX and title header. This record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=ff166d684`, Zephyr `af17c0c8aa2a`):

```
img17-ff166d68 691b3452765e3cc40d4851aa4557c5a00cc6b2e9c73e68daef39976d21eecbe3
img18-ff166d68 ff789ff9592f3698c4c8d6ab1f9deb530315972372b23309b75c8656c824c69d
img19-ff166d68 3cef463ad66b0a07e5db2f8a105b8359328302f90b31f611fe0c3584ac0929b3
img20-ff166d68 f1c9acc4b385ab42430e4f1bda2229e0ef16d36a370f336631bf4a7f7522ce27
img21-ff166d68 0745acafacd50e954f554ecf9c8526e89526586f9eec999ced1e141c462aa9d9
img22-ff166d68 b87773fc00147e8faff1972ff89a5cdd3e24c5476a64e15b7f2406249444161f
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img17-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=194s
board.sh am62p img18-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=148s
board.sh am62p img19-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=169s
board.sh am62p img20-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=151s
board.sh am62p img21-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=236s
board.sh am62p img22-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=146s
```

The `board.sh tree` run exited 0. `deqp-uart-tally.py --lost` reads every console whole (0 lost cases in each). Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)` and ended with its own `deqp: summary` with 0 cases left without a result. No image printed a GPU reset line or reached the 600 s RTI watchdog. Each returned through its own `sample done (0): resetting the SoC`. The `watchdog did not stop` lines at the start of each console come from Linux's shutdown before the row's reboot, not from the image. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. No other reboot happened. After the last row the board was back in Linux, with `yako_once` empty and no one-shot image left in the stage directory.

Redaction: in the consoles, U-Boot's boot device node in its `Booting bootflow` line reads `<bootdev>`. The Toradex banner's SoM and carrier serial numbers read `<serial>`. The login banner's host reads `<board-host>` and its console device reads `<uart>`. The tools were `tools/cts/console-redact.py` and `tools/cts/imx95-redact-check.py --fix`; the boot device and console device words were replaced afterwards. `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped. The few bytes a reset leaves on the line before U-Boot SPL's banner are kept as the bridge gave them.
