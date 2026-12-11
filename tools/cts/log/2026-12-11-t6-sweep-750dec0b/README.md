<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# T6 sweep at main 750dec0b: panthor-gltest --sweep x2

Board: NanoPC-T6 (RK3588, Mali-G610 MC4, panthor 1.5.0, kernel
6.18.65-current-rockchip64), the board's own Armbian, not Zephyr; the
second T6 (nanopc-t6-2). boot_id unchanged over both runs (`c09922c8-…`):
before `c09922c8-4043-4c4b-bfd9-3c3042e22ff3`, after
`c09922c8-4043-4c4b-bfd9-3c3042e22ff3`. 2026-12-11, about 14:48 UTC (run 1)
and 14:49 UTC (run 2); the board had been up since 2026-12-10.

Code: origin/main `750dec0b9`, nothing on top, in a clean worktree
(`git describe --always --dirty` gives `750dec0b9`). The binary printed
`panthor-gltest: build 750dec0b9`. Reference record:
`2026-11-26-t6-sweep-d9efa418` (main `d9efa418`).

How it ran: `tools/mali/panthor/run-on-board.sh panthor-gltest --sweep`
twice (`DMESG_TAIL_S=1`), with the cross toolchain of
`tools/cts/deps-env.sh --build --board nanopc_t6 MALI_DEQP_TOOLCHAIN` first on
PATH. `tools/cts/mali-board-state.sh snapshot` before the first run and
after the second, then `compare`: /boot unchanged (431 files), modules
unchanged (116), U-Boot env not readable (not compared), boot_id unchanged.
Raw logs and dmesg captures stay out of the tree.

Kernel lines: 0 kernel messages between the run markers and 0 in the 1 s
after the end marker, in both runs. Both runs exited 1 (the runner's code
for a sweep with a FAIL line).

## 1. Sweep, two runs

`sweep-1.verdicts.txt` and `sweep-2.verdicts.txt`: the 256 verdict lines and
the summary of each run, identical (`cmp` exits 0; sha256
`8880dc8e2771f88b7fda297d6b73f17f0d92b7828f9410beaf2860617ab9304a`).

    panthor-gltest: 256 case(s) run: FAIL 2, NO-CASE 47, PASS 186, REFUSED 8, SKIP 13
    panthor-gltest: 256 case(s) run: FAIL 2, NO-CASE 47, PASS 186, REFUSED 8, SKIP 13

Against d9efa418 (`FAIL 1, NO-CASE 53, PASS 185, REFUSED 9, SKIP 8`):

| Class | d9efa418 | 750dec0b | Delta |
|---|---|---|---|
| PASS | 185 | 186 | +1 |
| REFUSED | 9 | 8 | -1 |
| FAIL | 1 | 2 | +1 |
| SKIP | 8 | 13 | +5 |
| NO-CASE | 53 | 47 | -6 |
| FAULT | 0 | 0 | 0 |

## 2. Cases that differ from d9efa418 (7)

`tools/cts/mali-sweep-tally.py --against` lists seven; the other 249 verdict
lines are byte-identical.

| Case | d9efa418 | 750dec0b |
|---|---|---|
| 128 uniidxj | REFUSED compile (fragment varying load or conversion) | PASS |
| 250 miplevels | NO-CASE | FAIL (new case) |
| 251 to 255 spillprobe | NO-CASE | SKIP (five new probe cases) |

128 is back in PASS. 250 miplevels: the case runs; its checks 1 to 3
pass (link, framebuffers complete, no GL error) and the verdict is rc -1
with no pixel check named. The log's mip-chain comparison against the
rounding references shows level 0 to 3 exact at 800x600 and levels 4 to 7
different (L4: 6065 pixels, max |d| 14; L5: 1268, max 7; L6: 214, max 3;
L7: 33, max 1); the 256x256 chain matches at every level.

Not PASS, NO-CASE or SKIP, 10 cases: FAIL 228 negapi_readpix_fmt and 250
miplevels; REFUSED 77 transc, 106 mrt3, 163 drawbuf0, 226 negapi_uniformui,
227 negapi_uniformuiv, 241 es3_precision_int, 242 es3_precision_uint, 245
mrt4, each with the same refusal text as at d9efa418. SKIP, 13: 97, 200,
201, 222, 223, 244, 246, 247, 251 to 255. FAULT: none.
