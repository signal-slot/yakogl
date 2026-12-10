<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree, rows 1-6 at 5b557b96, native 3D (PowerVR default)

One board session on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-10.
Plan #400, item tip-r0a: rows 1-6 of `tools/cts/am62p-gles3-tree.txt`
(`TREE_ROWS=0-5`, labels `img1-5b557b96` .. `img6-5b557b96`), `RUN_BOUND=900`,
`RETURN_BOUND=240`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`,
`BOARD_BOOT=uboot-mmc`; `YAKOGL_MSAA_FBO`, `DEQP_PVR_NATIVE_3D` and
`DEQP_PVR_INSTANCE_DIVISOR` unset (library defaults: native 3D on). Images
built from a clean detached worktree at 5b557b96d with the gles3 stage 1
(VK-GL-CTS 93bca01).

commit: 5b557b96

Every image ended by its own `deqp: summary` with 0 cases without a result
(`complete=1`), so no console line was lost: every mustpass case of rows 1-6
has a result. Row numbers are the 1-based table positions check-tree-log.py
reads.

## Verdict lines (tools/board.sh, verbatim)

row 1: board.sh am62p img1-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=175s
row 2: board.sh am62p img2-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=211s
row 3: board.sh am62p img3-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=190s
row 4: board.sh am62p img4-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=275s
row 5: board.sh am62p img5-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=154s
row 6: board.sh am62p img6-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=205s

Resets: 0 GPU recoveries in every row; the board came back after each row
inside the 600 s RTI watchdog (`back_after` above).

## Cases per row (dEQP's statuses, mustpass cases of the row)

| row | image | Pass | Fail | NotSupported | QualityWarning | CompatibilityWarning |
|---|---|---|---|---|---|---|
| 1 | img1-5b557b96 | 1701 | 0 | 0 | 0 | 0 |
| 2 | img2-5b557b96 | 1640 | 10 | 255 | 0 | 0 |
| 3 | img3-5b557b96 | 1598 | 17 | 68 | 0 | 0 |
| 4 | img4-5b557b96 | 1975 | 0 | 0 | 0 | 0 |
| 5 | img5-5b557b96 | 1330 | 156 | 157 | 0 | 0 |
| 6 | img6-5b557b96 | 1532 | 16 | 0 | 5 | 4 |

## cases.tsv lists the not-pass cases only (listed=notpass)

The run gave every case of the six rows a result, but `cases.tsv` names only
the cases whose result is not Pass (`slice.txt`: `listed=notpass`). The other
AM62P dEQP-GLES3 slices of the default build are `listed=notpass`, and one of
them (`2026-12-04-am62p-gles3-77956ef0-notpass`) is at a later commit than
5b557b96; `slices.py` refuses a group in which a `listed=notpass` slice is
newer than a `listed=all` one. The passing cases of rows 1-6 are every other
mustpass case the six rows select (the table above counts them).

One consequence, in `slices.py state` for the default build: a case an older
not-pass slice names and this run passed keeps the older status. In rows 1-6
that is one case, `dEQP-GLES3.functional.fragment_out.random.34` (Fail at
ab961f4e, Pass here). A later `listed=all` run of these rows at a commit newer
than 77956ef0 replaces it.

## What the record is read from

`cases.tsv` was read from the six images' dEQP consoles (`deqp: <Status>
<case>` lines; the message is the case's `  <Status> (<message>)` line). The
redacted consoles were not kept with the slice. The board session's raw run
directories stay under the gitignored `records/am62p/` of the host that ran
it.
