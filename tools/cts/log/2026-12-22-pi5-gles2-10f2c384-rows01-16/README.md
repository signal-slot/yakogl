# Pi 5 dEQP-GLES2 tree, images D, FB2 and RT of rows 1-16 (V3D 7.1) at 10f2c384

Plan #570 item board2-rows01-16 (issue #7): the three images of rows 1 to 16
(counted from 1) of `tools/cts/pi5-full-tree.txt` that plan #570's fixes
change: `D` (row 2), `FB2` (row 6) and `RT` (row 13), rerun from an
`origin/main` commit that also holds the cube-l0 fix (`6dc336df7`, the
unbound-unit six-face stand-in) beside the five earlier fixes
(`4a2399cc4` tv-data-arena, `784281186` zs-d16-s8, `1fa803732` fragcoord-y,
`4c4431d7e` cube-completeness, `634855bed` no-texture RT). Every one is an
ancestor of the commit (`git merge-base --is-ancestor`).

Commit: `10f2c3846` (`10f2c38462528f67092e2f3bab07e553802f6c91`). Ran on the
Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-22 16:44:30 to
17:07:57 (host clock of the session, UTC). Rows 17-31 are board2-rows17-31's,
a slice of their own at the same commit.

## What ran

Images built with `tools/cts/pi5-deqp-images.sh tools/cts/pi5-full-tree.txt
<dir> D FB2 RT` (rpi_5, `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2), stage-1
tree made the same day by `tools/cts/deps-env.sh --build --board rpi_5
DEQP_WORK`; every build rc 0, build stamp `V3D_BUILD=10f2c3846`.

| image | sha256 |
|---|---|
| D | `409692284bdfc035dab6ca4c66be598d3d26722f419ccb9878795063d7d2dacf` |
| FB2 | `0e04d16b73b9c2fb058a52b5b6dabccc5ab560d3bdd998d3f6a4d57080d96bc3` |
| RT | `03116c1b3402df65f07b23212525ebbbafd6cf30b57a7155c67ac1e3c3aa484c` |

Command (names only): `BOARD_UART=<host:port> BOARD_HOST=<user@board>
TREE_IMAGE_DIR=<dir> TREE_ROWS=1,5,12 RUN_BOUND=3000 tools/board.sh pi5 tree
tools/cts/pi5-full-tree.txt <outdir>`. One tryboot per image; the board came
back to Linux by itself after each. `board.sh` read the console from the
serial bridge itself. Every `deqp: summary` line says `0 without` a result.
After the last row the board was in Linux with `get_throttled` `0x0` and no
`yakogl-<LABEL>.bin` or `.yk-orig` left in `/boot/firmware`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=422s
board.sh pi5 FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=414s
board.sh pi5 RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
```

## The images' own end lines

```
v3d_deqp: build 10f2c3846 DONE, all passed: 305 cases, P 305 F 0 R 0 N 0 other 0
v3d_deqp: build 10f2c3846 DONE, all passed: 319 cases, P 319 F 0 R 0 N 0 other 0
v3d_deqp: build 10f2c3846 DONE, all passed: 200 cases, P 200 F 0 R 0 N 0 other 0
```

(D, FB2, RT in that order.) No case of the three images left Pass; the
unbound-unit change of the cube-l0 fix shows no difference in RT.

## Files

`<LABEL>.console.txt`: the row's console from `*** Booting Zephyr OS` to the
image's end line, as `board.sh` stored it (CR removed, three `#` lines added;
`board.sh`'s scrub rewrote the dotted CTS version to `192.0.2.1`).
`cases.tsv`: read from the consoles by `python3 -I tools/cts/slices.py cases`.
