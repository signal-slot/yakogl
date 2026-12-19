<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-19-x2-gltest-02fab4a0

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin
i.MX8MP. PR #30043 (`work/viv-ubo-inplace`): GC7000 shaders read uniform
block members in place from the bound buffer, with no per-draw CPU copy of
the block. The common set (triangle, gl_test, glmark2) on that tree.

## What ran, against what

- commit: `02fab4a028c1330e6aef7d82a32e4bbd1962a112`, the PR head, one commit
  on top of origin/main `c551cae3b` (which is an ancestor of main). The
  origin/main tip when the run was made was `36e13f65ffa786e8e8a3d613bb5d266e1d493407`;
  no control image was built from it because nothing failed.
- Every image was built from a detached worktree of the PR head with
  `west build -p always -b armadillo_x2/mimx8ml8/a53 <sample> --
  -DZEPHYR_MODULES=<the gate's list> -DYAKOGL_DIR=<worktree> -DYAKOGL_WERROR=ON`
  (gl_test and glmark2 also `-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`; glmark2 also
  `-DGLMARK2_SRC=<glmark2 source>`). Each `.config` has `CONFIG_FPU_SHARING=y`.
  - `examples/triangle`: sha256
    `169678e53ad8d8cc9a3f69074a82201ab7b2a6a4c43a68642fbec57ea6459380`.
  - gl_test, default case list: sha256
    `4292d113fe17c61f8bcd5a3476a76f090a5d7d63c01d832dea00c47b2e882d81`.
  - glmark2, default scenes: sha256
    `9099fe3d64afd27c3f9aa903af8ba35517431e6fa8152685efb2a4698a19f111`.
- Run: `X2_KEEP_KEY=1 tools/board.sh x2 run <image> <dir> <name>` for each
  (kexec-dev, a development run, never a row), in the order triangle, gl_test,
  glmark2. The lease held the board by ssh only: no console was captured
  (`BOARD_UART` unset), so these runs have no console text and no
  `cases.tsv`. The results are the LPGPR1..3 record words and the runner's
  verdict lines. `tri.meta.txt`, `gt.meta.txt`, `gm.meta.txt` and the
  `*.snvs.txt` files are the runner's own meta and record files.

## Verdict lines (verbatim)

- `board.sh x2 tri-pr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PICTURE resets=unread record=594b0414,ff403f80,35706c4e back_after=88s`
- `board.sh x2 gt-pr rc=4 verdict=bad_record boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,ffff0107,ffff0031 back_after=34s`
- `board.sh x2 gm-pr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=unread record=594b120e,fc3f002f,6184003f back_after=387s unsupported=0`

The runner decodes the gl_test record as "passed 49, skipped 1, first
failing case none"; its `bad_record` is the default image's status-7 CASE
record, which the tally cannot read without a console (as in
`2026-12-19-x2-gltest-e630b07b`). The glmark2 record decodes as score 47,
33 scenes ran, 0 failed, 0 unsupported.

## What the runs show

- gl_test: no failing case. The record words are identical to those of the
  `=y` runs of `2026-12-19-x2-gltest-e630b07b`.
- triangle: the PICTURE record equals that of `2026-12-19-x2-gltest-e630b07b`.
- glmark2: score 47, 33 scenes, none failed, as in
  `2026-12-19-x2-gltest-e630b07b`.
- Not seen: no console, so a GPU fault line, a `draw refused` line or
  per-case text could not be read. Each board came back by ssh (88 s, 34 s,
  387 s) with the record complete, and the runner reported no reset error;
  `lost=8` in `gm.meta.txt` is a runner counter, not read further here.
