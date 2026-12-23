<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# T6 sweep at main 9d7ff6e0: panthor-gltest --sweep x2

Board: NanoPC-T6 (RK3588, Mali-G610 MC4, panthor, kernel
6.18.65-current-rockchip64), the board's own Armbian, not Zephyr; the
second T6 (nanopc-t6-2). boot_id unchanged (c09922c8-4043-4c4b-bfd9-3c3042e22ff3)
over both runs, from `tools/cts/mali-board-state.sh compare`.
2026-12-23, two runs one after the other.

Code: origin/main `9d7ff6e00`, nothing on top, clean worktree. The binary
printed `panthor-gltest: build 9d7ff6e00`. The commit holds every fix of
plan #449, including the masked or scissored clear of some targets of a
frame of several (`32cf2fe3b`, gl_test 245) and the mip gate headers.
Reference records: `2026-12-11-t6-sweep-750dec0b`,
`2026-12-17-t6-sweep-f1cecbd3` and `2026-12-23-t6-sweep-a11abb6f`, left
unchanged.

How it ran: `tools/mali/panthor/run-on-board.sh panthor-gltest --sweep`
twice (`DMESG_TAIL_S=1`), cross toolchain `MALI_DEQP_TOOLCHAIN` of
`tools/cts/deps-env.sh --build` first on PATH. `tools/cts/mali-board-state.sh
snapshot` before and after, then `compare`: /boot unchanged (431 files),
modules unchanged (116), U-Boot env not readable (not compared), boot_id
unchanged. Raw logs stay out of the tree. Kernel lines: 0 between the run
markers and 0 in the 1 s after (run 1 checked). Both runs exited 0.

## 1. Sweep, two runs

`sweep-1.verdicts.txt` and `sweep-2.verdicts.txt`: the verdict lines and the
summary of each run, identical (`cmp`). No REFUSED, FAIL or FAULT case.

## 2. Cases that differ from a11abb6f

| Case | a11abb6fa | 9d7ff6e00 |
|---|---|---|
| 245 mrt4 | REFUSED draw (`NOT_BUILT_TARGETS_CLEAR`) | PASS |

The plan's cases 77, 106, 163, 226, 227, 228, 241, 242, 245 and 250 are all
Pass in `cases.tsv`. The ten SKIP cases are probes and unsupported formats
that were SKIP before.
