<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# T6 sweep at main f1cecbd3: panthor-gltest --sweep x2

Board: NanoPC-T6 (RK3588, Mali-G610 MC4, panthor, kernel
6.18.65-current-rockchip64), the board's own Armbian, not Zephyr; the
second T6 (nanopc-t6-2). boot_id unchanged over both runs (`c09922c8-…`).
2026-12-17, about 23:14 UTC (run 1) and shortly after (run 2).

Code: origin/main `f1cecbd33`, nothing on top, clean worktree. The binary
printed `panthor-gltest: build f1cecbd33`. Reference record:
`2026-12-11-t6-sweep-750dec0b` (main `750dec0b9`), left unchanged.

How it ran: `tools/mali/panthor/run-on-board.sh panthor-gltest --sweep`
twice (`DMESG_TAIL_S=1`), cross toolchain `MALI_DEQP_TOOLCHAIN` of
`tools/cts/deps-env.sh --build --board nanopc_t6` first on PATH.
`tools/cts/mali-board-state.sh snapshot` before and after, then `compare`:
/boot unchanged (431 files), modules unchanged (116), U-Boot env not
readable (not compared), boot_id unchanged. Raw logs stay out of the tree.
Kernel lines: 0 between the run markers and 0 in the 1 s after, both runs.
Both runs exited 0.

## 1. Sweep, two runs

`sweep-1.verdicts.txt` and `sweep-2.verdicts.txt`: the 256 verdict lines and
the summary of each run, identical.

    panthor-gltest: 256 case(s) run: NO-CASE 50, PASS 191, REFUSED 4, SKIP 11

## 2. Cases that differ from 750dec0b9 (12)

`tools/cts/mali-sweep-tally.py --against` lists twelve.

| Case | 750dec0b9 | f1cecbd33 |
|---|---|---|
| 77 transc | REFUSED compile | PASS |
| 106 mrt3 | REFUSED draw (several targets, no whole clear) | REFUSED draw (a GL_NONE draw buffer between colour targets) |
| 163 drawbuf0 | REFUSED draw | PASS |
| 228 | FAIL (negapi_readpix_fmt) | SKIP (no name) |
| 241 es3_precision_int | REFUSED compile | PASS |
| 242 es3_precision_uint | REFUSED compile | PASS |
| 245 mrt4 | REFUSED draw (colour clear of several targets) | REFUSED draw (a GL_NONE draw buffer between colour targets) |
| 250 miplevels | FAIL | PASS |
| 252 | SKIP (spillprobe) | SKIP (tqprobe) |
| 253 to 255 | SKIP (spillprobe) | NO-CASE |

Still REFUSED: 106 and 245 (draw, GL_NONE draw buffer between colour
targets) and 226, 227 (compile, mixed fp32/fp16 fragment shader). FAIL: none.
FAULT: none.
