<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 6-10 (images 7-11) at bcd80684

commit: bcd80684379b4b0cb931a641aa9dedfbd8a8e703

Plan #337 item tree-r6 (issue #313): the second part of the whole-tree dEQP-GLES3 run on one origin/main commit, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-23 19:59 to 20:33 (board clock, UTC). The commit is the one of the first part, `2026-12-11-am62p-gles3-bcd80684-rows00-05`. The other rows of `tools/cts/am62p-gles3-tree.txt` are run at the same commit by the other items of the plan, each as its own slice.

Command: `TREE_ROWS=6-10 RUN_BOUND=900 tools/cts/board-stage.sh am62p gles3`, from a checkout of the commit (`BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RETURN_BOUND=240`; `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`. Then row 10 was run again with the stage's own `tools/board.sh am62p tree` line and `TREE_ROWS=10` (same image; see below).

Images (zephyr.bin sha256, build line `tree=bcd806843 table=6c5b8a70`):

```
img7-bcd80684 50dc7f1e317cff9b5cc65075fe0596ac6a84ad0542c592d5900940a571303be4
img8-bcd80684 b36e4ed876d3af8aab0e099ee6d9cd0121e0a342bbbacddd80c5593bd8885773
img9-bcd80684 0d75e3d73aeddb0c47baa2739c2285f85c9e23750bc414274a59d2aa2790ddf9
img10-bcd80684 e74b3c0e57529ab3f30e6ef7fc725ccab2a3a99aaf660f75cadda2711afcb12a
img11-bcd80684 1d5577218425e03af727ce438b6c05b65bfceaa2a52c4ac74256e9f6f8a4f683
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img7-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=471s
board.sh am62p img8-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=410s
board.sh am62p img9-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=478s
board.sh am62p img10-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=216s
board.sh am62p img11-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=157s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result, and no GPU reset line was printed. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened.

Row replaced in this session, kept out of the slice: the first run of img11 (20:27) read `verdict=done_lossy lost=14` (14 result lines missing from the console capture, by the image's own counters; its `deqp: summary` was whole and no reset was printed). That is a serial-capture loss, not a board result. The row's console here is from the one rerun at 20:30-20:33, with the same image.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, and the Toradex banner's SoM and carrier serial numbers as `<serial>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
