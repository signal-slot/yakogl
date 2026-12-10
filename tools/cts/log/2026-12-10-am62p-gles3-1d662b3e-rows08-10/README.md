<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 images 8-10 (precision matrixcompmult, outerproduct, transpose rows) at 1d662b3e

commit: 1d662b3e2a69dd95cc76b0432ede7ec16489f1e6

Plan #337 item rerun-spill (issue #313): the tile-buffer spill family's rows rerun at an origin/main commit that has the spill fix (11514517c, the store takes its dword from the register after the address pair), on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-10. Command: `TREE_ROWS=7-9 RUN_BOUND=900 BOARD_BOOT=uboot-mmc tools/cts/board-stage.sh am62p gles3` (images counted from 1, TREE_ROWS from 0); gles3 stage 1 = VK-GL-CTS 93bca01 built by cts-build-zephyr.sh MODULE=gles3.

Single-case gl_test 251 on the same commit (`tools/cts/common-images.sh --cases 251`, one image, run before these rows):

```
04:41:32 gl_test:   spill bad pixels (drawn shapes) = 0  want 0  ok  [check 1]
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img8-1d662b3e rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=411s
board.sh am62p img9-1d662b3e rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=470s
board.sh am62p img10-1d662b3e rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=217s
```

Redaction: the `*.console.txt` files carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>` (the redaction scan reads the node name as an e-mail address), and the Toradex banner's SoM and carrier serial numbers as `Serial# <serial>` (`Carrier: Toradex Dahlia V1.1C, Serial# <serial>`, rewritten by `python3 -I tools/cts/imx95-redact-check.py --fix`; `tools/cts/console-redact.py` takes `serial#` only with `:` or `=`, so it left the carrier banner's form as it was). `imx95-redact-check.py --check` and `check-redaction.py --files` are clean over this slice.
