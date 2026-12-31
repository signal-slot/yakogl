<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-am62p-glmark2-1c459e04

Verdin AM62P, glmark2's 33 default scenes at 800x600, plan #278 item
am62p-fence-step-board (issue #1199). Arm B: `1c459e04`: has the query-number fix (its own change) and the geometry fence (`fedfd0fc1`), not the step fold (`8541d3ba2`).
The other arms: `2026-12-31-am62p-glmark2-e125f7e4`, `2026-12-31-am62p-glmark2-b4639cc2`.

Commit `1c459e0430cee630d35da270a14c58c9c7db2035` (origin/main). GM image sha256
`b6ae6d87b9d900bc244bd9aa4ee512a1e5ab84b835bcae5ffcd51fd450a4a7ec`.
Built in a detached worktree of that commit, no local change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`);
`tools/board.sh` was the one of `b4639cc2` for every run of the session. The
console was captured by board.sh from the leased bridge.

```
tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-1c459e04 GM
```

```
  GLMARK2 (18) seq 1: score 566 status 1 (pass) scenes ran 33 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0236,6184003f,00258320 back_after=429s unsupported=0
```

glmark2 starts and runs all 33 scenes: the CPU exception of
`2026-12-31-am62p-glmark2-bfd80701` does not happen.

Terrain: 63993 us a frame (`glmark2-frame`); `frames 157 kicks 8008 waits 7985 wait.ns 9776229715 draws 9421 tiles 3530161 reposts 157 wait_timeouts 0`.
The one re-post a terrain frame is the 20 ms line `render: fence ... not moved
at 20 ms, re-posted 1 kick(s)`; all three arms have it. No wait timed out and the GPU did
not recover. The arms differ by more commits than the two named, so a
difference between two of them is not one change's alone.
