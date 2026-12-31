<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-am62p-gltest-b4639cc2

Verdin AM62P, gl_test case 270 (`uniinplace`: uniforms read in place by fmad
and fmul) alone, in a boot of its own; plan #278 item am62p-fence-step-board
(issue #1199). `driver/tools/pvrlab/README.md`, "Case 270", says how to read it.

Commit `b4639cc2ee3bf1499d0143c9ee1982407542759b` (origin/main). GT image sha256
`44427d10f69fc4525002e1a96785ea718c6804e1ba9fdd1e81491458d9d07e37`.
Built in a detached worktree of that commit, no local change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`);
`tools/board.sh` was the one of `b4639cc2` for every run of the session. The
console was captured by board.sh from the leased bridge.

```
tools/cts/common-images.sh --cases 270 am62p tools/cts/common-tree.txt <img-dir> GT
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin records/am62p/gltest-b4639cc2 GT
```

```
board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=80s
```

The case's lines, less the `drawing` ones; no program stopped the GPU:

```
gl_test: uniinplace: fmad slot 0: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: fmad slot 2: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: fmad slots 0 and 2, two registers: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: fmad slots 0 and 2, one register: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: fmul slot 0: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: negate: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: abs: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: negate of abs: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: long: PASS: 0 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: time: copy 4232 us, direct 1396 us 3D busy a frame (median of 15, 64 fmad a pixel, 512x512): direct/copy 0.32
gl_test: uniinplace: registers past sh255: WRAP: 262144 of 262144 pixels differ, 0 copy pixels not the expected value
gl_test: uniinplace: registers past sh255: first at (0,0) from the bottom left: direct 0x3fd82200 copy 0x40f62880 (float bits)
gl_test: uniinplace: 10 of 10 forms compared, 0 failed
gl_test: case 270 uniinplace: PASS
```
