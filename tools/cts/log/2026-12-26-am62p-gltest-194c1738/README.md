<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-26-am62p-gltest-194c1738: gl_test's 50 cases on the AM62P (common stage, GT row)

commit: 194c17389ebf713927c3072031d1702cf873016a

Post-promote stage `tools/cts/board-stage.sh am62p common` on the Verdin AM62P
(PowerVR BXS-4-64), 2026-12-26 (board clock), board and console leased
together. Image built from `origin/main` at this commit, no commit on top
(zephyr `af17c0c8aa2a`, `sample: build tree=194c17389 table=6c5b8a70`).

## Verdict, as `tools/board.sh` printed it

```
board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=97s
```

Image sha256 prefix `69134f50414aa3c5`. `gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out)`; GPU resets 0. The image prints no yk-record line. `cases.tsv` has 49 rows because case 20 prints an information line (`etc`), not a PASS line.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt` (sample build
  line to the end of the run), board hostname redacted.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from the console.
