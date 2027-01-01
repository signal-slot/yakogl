<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# T6 sweep at main 18f31577: panthor-gltest --sweep x2

Board: NanoPC-T6 (RK3588, Mali-G610 MC4, panthor, kernel
6.18.65-current-rockchip64), the board's own Armbian, not Zephyr; the
second T6 (nanopc-t6-2). boot_id unchanged
(`c09922c8-4043-4c4b-bfd9-3c3042e22ff3`) over both runs, from
`tools/cts/mali-board-state.sh compare`. 2027-01-01, two runs one after the
other.

Code: origin/main `18f31577b7d53c7f93de4aed5f0cfecf743e49e1`, nothing on
top, clean worktree, default shader NIR build. The binary printed
`panthor-gltest: build 18f31577b`. This is the commit pinned for the T6's
glmark2, sweep and dEQP-GLES2 tree records. Reference record, left unchanged:
`2026-12-24-t6-sweep-d5fbcede`.

How it ran: `panthor-gltest` built first, then
`tools/mali/panthor/run-on-board.sh panthor-gltest --sweep` twice
(`DMESG_TAIL_S=1`), cross toolchain `MALI_DEQP_TOOLCHAIN` of
`tools/cts/deps-env.sh --build` first on PATH.
`tools/cts/mali-board-state.sh snapshot` before run 1 and after run 2, then
`compare`:

```
mali-board-state: /boot unchanged (431 files, sha256 43bd376ead5c663c1bdf2328ddb3695375b6a941526fa1e1d3fefaf8c4281176)
mali-board-state: modules unchanged (116 modules, sha256 48a3893c1b1e2de3eb237ed24f5c21abd1d0e1a3cf75bece5cf186f82d9c0f7d)
mali-board-state: U-Boot env unavailable in both snapshots (fw_printenv missing or needs root; not compared)
mali-board-state: boot_id unchanged (c09922c8-4043-4c4b-bfd9-3c3042e22ff3)
```

Raw logs stay out of the tree. Kernel lines: 0 between the run markers and 0
in the 1 s after, in both runs, so no GPU fault line. Both runs exited 0.

## Sweep, two runs

`sweep-1.verdicts.txt` and `sweep-2.verdicts.txt`: the verdict lines and the
summary of each run, identical (`cmp`). Both end with

```
panthor-gltest: 256 case(s) run: NO-CASE 48, PASS 197, SKIP 11
```

No REFUSED, FAIL or FAULT case.

Against the reference record one line differs: case 88 `rsflip` was NO-CASE
there and is SKIP here. The case now exists and says why it does not run on
this GPU: `gl_test: case 88 rsflip: SKIP (the resolve engine is the
GC7000's)`.
