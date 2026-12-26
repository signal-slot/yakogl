<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-26-am62p-glmark2-194c1738: glmark2's 33 scenes on the AM62P (common stage, GM row)

commit: 194c17389ebf713927c3072031d1702cf873016a

Post-promote stage `tools/cts/board-stage.sh am62p common` on the Verdin AM62P
(PowerVR BXS-4-64), 2026-12-26 (board clock), board and console leased
together. Image built from `origin/main` at this commit, no commit on top
(zephyr `af17c0c8aa2a`, `sample: build tree=194c17389 table=6c5b8a70`).

## Verdict, as `tools/board.sh` printed it

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0216,6184003f,00258320 back_after=425s unsupported=0
```

Image sha256 `65f7a633d8cf1d4ca80249088caad78c80cf3cf1187308a523441b9a6f9d2a16`. glmark2 score 534; 33 scenes ran, 0 failed, 0 unsupported; GL errors raised 0; GPU resets 0. Pictures against the am62p column: 27 match, 6 mismatch (desktop blur, buffer interleave=true, jellyfish, terrain, refract, conditionals vertex-steps=5); the probes are in the console's `glmark2-picture:` lines.

## Files

- `GM.console.txt`: the Zephyr part of the record's `console.txt` (sample build
  line to the end of the run), board hostname redacted.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from the console.
