<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 0-5 (images 1-6) at bcd80684

commit: bcd80684379b4b0cb931a641aa9dedfbd8a8e703

Plan #337 item tree-r0 (issue #313): the first part of the whole-tree dEQP-GLES3 run on one origin/main commit, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-11 to 2026-12-12 (board clock, UTC). The other rows of `tools/cts/am62p-gles3-tree.txt` are run at the same commit by the later items of the plan, each as its own slice.

Command: `TREE_ROWS=0-5 RUN_BOUND=900 tools/cts/board-stage.sh am62p gles3` (`BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RETURN_BOUND=240`; `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`. Then rows 4-5 were run again with `TREE_ROWS=4-5` (same images; see below).

Images (zephyr.bin sha256, build line `tree=bcd806843 table=6c5b8a70`):

```
img1-bcd80684 803a2d8f720391d1d9cb2ad274f2d4181c9b875f64675d04bb042d2f065a61c0
img2-bcd80684 968fd3fe566cc9fc2e6862474d608dee61ae190c35482e5757b45d6db752a6f8
img3-bcd80684 7f0a936a645386bbccbbd41a14935b20f79024fe8536b162fac451f89c725284
img4-bcd80684 827718cc5b3a3f373db5f2714be50018259fe78ec3a4b67a7b4c4f8e6c82cbc2
img5-bcd80684 78acef8bf341337963fbbd7c283c482dbb8de058907dae1314bfd952cb30b288
img6-bcd80684 829db99683edd51e720254dc7daa6063d8d6133a0bca6e66d98bf0919dde4317
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img1-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=166s
board.sh am62p img2-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=210s
board.sh am62p img3-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=195s
board.sh am62p img4-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=288s
board.sh am62p img5-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=154s
board.sh am62p img6-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=195s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result, and no GPU reset line was printed.

Rows replaced in this session, kept out of the slice: the first runs of img5 and img6 (00:01 and 00:16) read `verdict=no_reset` (the console capture stopped at 00:02:35 in the middle of `fragment_out.basic`, while the board itself reset and was back in Linux about a minute later) and `verdict=done_lossy lost=59` (59 Pass lines missing from the capture, by the image's own counters). Both are serial-bridge capture losses, not board results. In between, two attempts were refused before any reboot because the bridge answered "busy": the lease's serial MCP connection held the single-client bridge. The two rows' consoles here are from the rerun at 01:04-01:11.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, and the Toradex banner's SoM and carrier serial numbers as `<serial>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
