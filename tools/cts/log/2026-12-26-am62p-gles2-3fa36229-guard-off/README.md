<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 fbo and color_clear, re-attach guard off, at 3fa36229

commit: 3fa36229f9501cce83b7d41092f311675028c221

Plan #518, item `board-guard-deqp` (issue #1006). The arm with the gl
re-attach guard **off**; its pair is `2026-12-26-am62p-gles2-3fa36229-guard-on`,
the same commit and the same case filter. Measured on the Verdin AM62P.

## What ran

One dEQP-GLES2 image, built from origin/main `3fa36229` with no change by
`tools/cts/am62p-deqp-images.sh` (stage 1 from `tools/cts/deps-env.sh --build DEQP_WORK --board am62p`),
filter file of one line `dEQP-GLES2.functional.fbo.*,dEQP-GLES2.functional.color_clear.*`:

```
tools/cts/am62p-deqp-images.sh <filters.txt> <out-dir> 3fa36229
```

- Kconfig: `# CONFIG_DEQP_REATTACH_SAME_KEEPS is not set` (resolved .config, the default); the console has no `gl_set_reattach_same_keeps` line.
- image sha256 `9e04e4264ce129b2761214c0dc204ec2ab6f4daa0474c5e63dc33c60773af5fc`, build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=3fa36229f`, Zephyr `af17c0c8aa2a`.

Run by `tools/board.sh am62p tree <filters.txt> <record dir>` with
`BOARD_BOOT=uboot-mmc`, `TREE_IMAGE_DIR`, `TREE_TAG=3fa36229`, `RUN_BOUND`,
`RETURN_BOUND` and `BOARD_UART=file:<path>`: the farm's console lease held
the serial bridge, so the console reached board.sh as a console file filled
from the console MCP (tools/cts/README.md, "The console under a farm console
lease (console file)"). The times in `img01.console.txt` are when the relay
appended the bytes, so no timing is read from this slice; `back_after` below
is the relay's time, not the image's.

`img01.console.txt` is the run's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by
`tools/cts/slices.py cases`.

## board.sh verdict line

```
board.sh am62p img1-3fa36229 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=848s
```

Resets: 0 GPU recoveries (board.sh's `resets=0`). The board boots the
image once and returns to Linux after it (one-shot route), as every
uboot-mmc row does.
