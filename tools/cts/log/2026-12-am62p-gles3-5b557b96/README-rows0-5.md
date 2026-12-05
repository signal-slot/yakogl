<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3, tree rows 0-5 at 5b557b96

commit: 5b557b96d4a8b681461d707b8c0e20655c41a794

One board run of rows 0-5 of `tools/cts/am62p-gles3-tree.txt` (table sha256
db3ff46b9f5e401e..., images img1-img6) on the Verdin AM62P, 2026-12-04, built
from 5b557b96d only by `tools/cts/board-stage.sh am62p gles3` with
`TREE_ROWS=0-5 RUN_BOUND=900 RETURN_BOUND=240 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`.
`YAKOGL_MSAA_FBO` unset (the 4x arm, the gles3 default) and `DEQP_PVR_NATIVE_3D`
unset (the library default, native 3D on). Raw redacted records:
`records/am62p/20261204-2111-gles3-rows0-5-5b557b96/` (gitignored).
Not-pass slice: `notpass-rows0-5.tsv` (688 lines: 199 Fail, 480 NotSupported,
9 QualityWarning). No row needed a re-split; no case is NoResult.

| row | image (sha256 prefix) | Pass | Fail | NotSupported | QualityWarning | NoResult | verdict | resets | board s (arm to back) |
|---|---|---|---|---|---|---|---|---|---|
| 0 | img1 (9c5eaa95) | 1701 | 0 | 0 | 0 | 0 | done_lossy | 0 | 156 |
| 1 | img2 (69f707b1) | 1640 | 10 | 255 | 0 | 0 | done | 0 | 202 |
| 2 | img3 (326589db) | 1598 | 17 | 68 | 0 | 0 | done | 0 | 181 |
| 3 | img4 (a7eb9ee2) | 1975 | 0 | 0 | 0 | 0 | done | 0 | 280 |
| 4 | img5 (cf1d1b09) | 1330 | 156 | 157 | 0 | 0 | done | 0 | 139 |
| 5 | img6 (42b9f659) | 1532 | 16 | 0 | 9 | 0 | done | 0 | 192 |
| total | | 9776 | 199 | 480 | 9 | 0 | | 0 | |

Every image ended with `complete=1` and "N cases begun, N with a result, 0 without".

Row 0 is `done_lossy`: the image's own counters say 1701 passed, 0 of anything else,
but the serial capture lost 197 `deqp: Pass` lines (all in `buffer.map`; one more
is garbled, `buffe.usage_hints.pixel_unpack_dynamic_draw`, a Pass of
`buffer.map.read.usage_hints.pixel_unpack_dynamic_draw`). board.sh's tally says
"the lost cases were: Pass 197". Those 198 cases are counted Pass here; the
slice's cases were read with `deqp-uart-tally.py --statuses` and those 198 NoResult
set to Pass. A rerun was not made (board.sh resumes a finished row).
Row 5's 9 QualityWarnings are rasterization (4 are dEQP's CompatibilityWarning,
counted as QualityWarning by gles3-notpass.py).

board.sh verdict lines:

```
row 00: board.sh am62p img1-5b557b96 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=156s lost=197
row 01: board.sh am62p img2-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=202s
row 02: board.sh am62p img3-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=181s
row 03: board.sh am62p img4-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=280s
row 04: board.sh am62p img5-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=139s
row 05: board.sh am62p img6-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=192s
```
