<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 ms4 image at 614034c1

commit: 614034c19848c02c0e1bc57664f13798fc42fca7

Plan #337 item rerun-es2-inactive, issue #313. The MS4 image of
`tools/cts/am62p-ms4-tree.txt` (EGL config rgba8888d24s8ms4,
`dEQP-GLES2.functional.multisample.*`), built from the same commit and measured
on the Verdin AM62P in the same session as the whole-tree slice
`2026-12-30-am62p-gles2-614034c1`.

## What ran

The two commands of the `ms4` arm of `tools/cts/board-stage.sh`, run by hand:
`tools/cts/am62p-deqp-images.sh tools/cts/am62p-ms4-tree.txt`, then
`tools/board.sh am62p tree` with `BOARD_BOOT=uboot-mmc`, `TREE_IMAGE_DIR` and
`BOARD_UART` (the leased serial bridge), then `tools/cts/board-stage-lossy.py`.
`ms4.console.txt` is the run's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by
`tools/cts/slices.py cases`.

## Image sha256 (first 16 hex)

```
img1 rc=0 bin=31e77fd7265cce6f
```

## board.sh verdict line

```
board.sh am62p MS4 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
```

`board-stage-lossy: ok: no done_lossy row in 1 image row(s)`
