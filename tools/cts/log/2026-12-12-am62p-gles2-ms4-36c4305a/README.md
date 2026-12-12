<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 ms4 image at 36c4305a

commit: 36c4305a3372d922a4a32ecfcccf823a10d2d118

The MS4 image of `tools/cts/am62p-ms4-tree.txt` (EGL config
rgba8888d24s8ms4, `dEQP-GLES2.functional.multisample.*`) was built from
origin/main 36c4305a, in a worktree of that commit with no change, by
`tools/cts/board-stage.sh am62p ms4`, and run on the Verdin AM62P by
`tools/board.sh am62p tree`. DEQP_WORK (the stage-1 tree) was built by
`tools/cts/deps-env.sh --build --board am62p DEQP_WORK` from the same
worktree. The 1x images of `tools/cts/am62p-full-tree.txt` did not run in
this slice.

Image: `zephyr.bin` sha256
6587733753fce9de54236d56bd893112bb4a5afc5a122eea392015980d33008d, image build
YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=36c4305a3, Zephyr af17c0c8aa2a.
Run 20261212-0848-MS4-65877337, 2026-12-12 08:48:26 to 08:50:14 (host clock).

`ms4.console.txt` is the run's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by
`tools/cts/slices.py cases`.

## board.sh verdict line

```
board.sh am62p MS4 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
```

## board-stage.sh summary lines

```
board-stage.sh: am62p ms4 at 36c4305a (36c4305a3)
board-stage.sh: am62p ms4 at 36c4305a done
```

At 36c4305a `board-stage.sh` did not yet call `board-stage-lossy.py`; it was
run afterwards on the record with the tools of the main tip that committed
this slice:

```
board-stage-lossy: ok: no done_lossy row in 1 image row(s)
check-tree-log: ok, no done_lossy image and no lost console line in 1 image(s)
```
