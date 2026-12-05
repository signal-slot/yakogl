<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gl_test ES 3.0 cases 196-205 at 5b557b96

Plan #400, item tip-gltest. Verdin AM62P (PowerVR BXS-4-64), build
5b557b96d4a8b681461d707b8c0e20655c41a794 (origin/main), built from a detached
worktree. This run supersedes the one at 78a736df
(`tools/cts/log/2026-12-am62p-gles3-78a736df/README-gltest.md`).

Image: gl_test, `CONFIG_GL_TEST_CASES=196,...,205`
(`tools/cts/common-images.sh --cases`, build 2 min 57 s), sha256
72738052a0ffa82a3ceb671fb051e1a387bdb3fc586231ba745e0234d6d280f7.
Run: `tools/board.sh am62p tree` on a one-row table (the GT row of
`tools/cts/common-tree.txt`), `BOARD_BOOT=uboot-mmc`, `RUN_BOUND=900`,
`RETURN_BOUND=240`, 2026-12-04. One boot; run time 96 s from start to verdict
(06:53:14 to 06:54:50 UTC), back after 80 s. Verdict line: `board.sh am62p GT rc=0
verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all
resets=0 record=absent back_after=80s`. Case lines:
`tools/cts/am62p-gltest-es3-verdicts.py`, exit 0. `gl_test: all: 0 of 10
cases failed (10 passed; 0 timed out)`, GPU recoveries 0. Raw console:
gitignored `records/am62p/`.

case 196 occl 5b557b96 PASS verdict=done resets=0
case 197 vtxgrid 5b557b96 PASS verdict=done resets=0
case 198 a2cconst 5b557b96 PASS verdict=done resets=0
case 199 es3trunc 5b557b96 PASS verdict=done resets=0
case 200 intrt 5b557b96 PASS verdict=done resets=0
case 201 usamp 5b557b96 PASS verdict=done resets=0
case 202 blitconv 5b557b96 PASS verdict=done resets=0
case 203 tfcap 5b557b96 PASS verdict=done resets=0
case 204 srgb 5b557b96 PASS verdict=done resets=0
case 205 mappbo 5b557b96 PASS verdict=done resets=0
