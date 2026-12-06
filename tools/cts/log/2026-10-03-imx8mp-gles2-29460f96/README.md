<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES2 whole tree at 29460f96

commit 29460f96e303992ab653b4fb8ad60b66ff8da2d9

The whole dEQP-GLES2 tree on the Verdin iMX8M Plus (GC7000UL), the 29
entries of `tools/cts/imx8mp-full-tree.txt`, run 2026-10-03 from
`29460f96` with `tools/board.sh imx8mp tree` (`tools/cts/README.md`, the
i.MX8MP part of section 2c). `results.tsv` is the tally `tools/board.sh
imx8mp tally` wrote: per entry the counts and the failing names. The raw
run directory stayed on the host that ran it and is not in the tree.

This file was `tools/cts/imx8mp-full-tree-29460f96.results.tsv` until it
became this slice (#25362), unchanged. It is the i.MX8MP baseline that
`mp2-p9-diff.py`, `mp2-deqp-compare.py`, `imx8mp-es2-regress.py` and
`imx8mp-gles3-sessions.py` read.

`slice.txt` says `result=none`: the table names its 19 failing cases (all
counted as `other`, warnings) without their status, so it gives no
per-case status for `cases.tsv`.
