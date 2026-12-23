<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# T6 sweep at main a11abb6f: panthor-gltest --sweep x2

Board: NanoPC-T6 (RK3588, Mali-G610 MC4, panthor, kernel
6.18.65-current-rockchip64), the board's own Armbian, not Zephyr; the
second T6 (nanopc-t6-2). boot_id unchanged (c09922c8-4043-4c4b-bfd9-3c3042e22ff3)
over both runs, from `tools/cts/mali-board-state.sh compare`.
2026-12-23, about 11:22 UTC (run 1) and 11:23 UTC (run 2).

Code: origin/main `a11abb6fa`, nothing on top, clean worktree. The binary
printed `panthor-gltest: build a11abb6fa`. The commit holds every fix of
plan #449 (fix-miplevels, fix-readpix-fmt, fix-drawbuf0-2, fix-mrt,
fix-mrt-gap-2, fix-transc, fix-uniformui-2, fix-precision-int, fix-rt-int32,
fix-precision-operands, fix-tex-int32, fix-228-msaa); `NOT_BUILT_TARGET_GAP`
is gone from its tree. Reference records: `2026-12-11-t6-sweep-750dec0b` and
`2026-12-17-t6-sweep-f1cecbd3`, left unchanged.

How it ran: `tools/mali/panthor/run-on-board.sh panthor-gltest --sweep`
twice (`DMESG_TAIL_S=1`), cross toolchain `MALI_DEQP_TOOLCHAIN` of
`tools/cts/deps-env.sh --build --board nanopc_t6` first on PATH.
`tools/cts/mali-board-state.sh snapshot` before and after, then `compare`:
/boot unchanged (431 files), modules unchanged (116), U-Boot env not
readable (not compared), boot_id unchanged. Raw logs stay out of the tree.
Kernel lines: 0 between the run markers and 0 in the 1 s after, both runs.
Both runs exited 0.

## 1. Sweep, two runs

`sweep-1.verdicts.txt` and `sweep-2.verdicts.txt`: the verdict lines and the
summary of each run, identical (`cmp`).

## 2. Cases that differ from f1cecbd33

`tools/cts/mali-sweep-tally.py --against` lists them.

| Case | f1cecbd33 | a11abb6fa |
|---|---|---|
| 106 mrt3 | REFUSED draw (a GL_NONE draw buffer between colour targets) | PASS |
| 223 msaarbo | SKIP | PASS |
| 226 negapi_uniformui | REFUSED compile (mixed fp32/fp16 fragment shader) | PASS |
| 227 negapi_uniformuiv | REFUSED compile (mixed fp32/fp16 fragment shader) | PASS |
| 228 negapi_readpix_fmt | SKIP (no name) | PASS |
| 245 mrt4 | REFUSED draw (a GL_NONE draw buffer between colour targets) | REFUSED draw (a colour clear of several targets other than one whole clear of every target before any draw) |
| 255 rt128probe | NO-CASE | SKIP |

Against 750dec0b9 the plan's cases 77, 106, 163, 226, 227, 228, 241, 242
and 250 are now PASS. Still REFUSED: 245 mrt4, a scissored or masked colour
clear of one target after a draw in a frame of several targets
(`NOT_BUILT_TARGETS_CLEAR`). FAIL: none. FAULT: none. The 4x cases 207, 208,
211 and 223 run on the msaa-fbo path and PASS.
