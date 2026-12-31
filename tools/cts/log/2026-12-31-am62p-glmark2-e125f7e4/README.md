<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-am62p-glmark2-e125f7e4

Verdin AM62P, glmark2's 33 default scenes at 800x600, plan #278 item
am62p-fence-step-board (issue #1199). Arm A: `e125f7e4`, the parent of `fa95ec21b`: before the geometry fence (`fedfd0fc1`) and before the step fold (`8541d3ba2`).
The other arms: `2026-12-31-am62p-glmark2-1c459e04`, `2026-12-31-am62p-glmark2-b4639cc2`.

Commit `e125f7e4594dd0cf0cbaeb444c649e551e739586` (origin/main). GM image sha256
`1c08947fe2e55e18676b9682c346e4feafb61ce34e6d10e140c7f62d4a2a2f08`.
Built in a detached worktree of that commit, no local change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`);
`tools/board.sh` was the one of `b4639cc2` for every run of the session. The
console was captured by board.sh from the leased bridge.

```
tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-e125f7e4 GM
```

```
  GLMARK2 (18) seq 1: score 564 status 1 (pass) scenes ran 33 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0234,6184003f,00258320 back_after=417s unsupported=0
```

Terrain: 62923 us a frame (`glmark2-frame`); `frames 159 kicks 8110 waits 8087 draws 9541 tiles 3575107 reposts 159 wait_timeouts 0`.
The one re-post a terrain frame is the 20 ms line `render: fence ... not moved
at 20 ms, re-posted 1 kick(s)`; all three arms have it. No wait timed out and the GPU did
not recover. The arms differ by more commits than the two named, so a
difference between two of them is not one change's alone.
