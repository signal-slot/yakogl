# Pi 5 dEQP-GLES2 images PO, T1, TV, T2, T3, T4 and T5 (V3D 7.1) at 686abdc8

Plan #379 item deqp12b (item 12 part 2 of `docs/notes/rpi5-deqp-glmark2.md`
section 7, slice form; issue #7). The seven images ran on the Raspberry Pi 5
itself (BCM2712 D0, V3D 7.1.10) on 2026-12-12, 14:01:20 to 14:54:52 UTC
(host clock of the session; `tools/board.sh`'s `started=` / `ended=`).

## What ran, against what

- Commit: `686abdc8` (`686abdc82c3d466482f9967b96ca2a3e1ad8cba1`), deqp12a's
  `origin/main` commit (the F1/VA/DR/H/FB1/FB2/NS/XT slice beside this one).
  All seven images were built from it; none carries a prediction commit.
- Images `PO`, `T1`, `TV`, `T2`, `T3`, `T4` and `T5` of
  `tools/cts/pi5-full-tree.txt` (rows 10, 20, 21, 22, 23, 24 and 25,
  0-based), built with `tools/cts/pi5-deqp-images.sh` (rpi_5, stage-1 tree
  from `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK`,
  `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2; `T5` with the table's
  `texture-2048.conf`). Build stamp of each image `V3D_BUILD=686abdc82`,
  `zephyr: af17c0c8aa2a`; each 10869672 bytes, `T4` 10873768.

| image | sha256 |
|---|---|
| PO | `edb86cc87409cc555b9430e2389e2a624bddb3c2ddf199a5c81cf818dfcc6510` |
| T1 | `fbb3f491316e23cc22e53ba25c90cdfc3018698b84a13ea50a6ccd0a9d377deb` |
| TV | `2d0225b00d273aae522c0193855a7cee75c91e395305171bb5cce933db21b9a6` |
| T2 | `c29ce4595eaf1b5b80dbba84f0dab0c203aecddc90fc7c8125d590baeb4dbf5d` |
| T3 | `4b33bd20a2df7d9a41e615b37ad17957827edd58f3612e044bbc44847e9ed856` |
| T4 | `a1e98be734d635fbed38862e417e60653ecc10cffa6b5bb0d4086cfaea6724ca` |
| T5 | `22a12ba4e79ba066be96d58baac15c18d1c1796c07f359450b3ab7c28dd98287` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir>
  TREE_ROWS=10,20,21,22,23,24,25 RUN_BOUND=3000 tools/board.sh pi5 tree
  tools/cts/pi5-full-tree.txt <outdir>`. One tryboot per image; the board
  returned to Linux by itself after each (the image's PM watchdog, ~250 s
  after boot).
- Console: the farm's console lease held the serial bridge, so `board.sh` ran
  in its file mode. For each row the session found the row's `*** Booting
  Zephyr OS` line on the leased console, waited for the image's end line
  (`v3d_deqp: build ... DONE`) and appended every byte from the boot line
  to that end line, contiguously. Each row's span was cut out of one
  `serial_read` reply (or, for PO, copied from it) and its length checked
  against the console offsets of the boot and end lines before it went
  through `tools/console_unescape.py --json`; every segment's byte count
  equals its offset span. The consoles are therefore whole: every case of
  the seven images has its result line, and the slice is `listed=all`. No
  row ended `done_lossy`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 PO rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=414s
board.sh pi5 T1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=420s
board.sh pi5 TV rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=416s
board.sh pi5 T2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=415s
board.sh pi5 T3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=427s
board.sh pi5 T4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=459s
board.sh pi5 T5 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=413s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.
`resets=0` on every row. `get_throttled` read `0x0` before and after each
row; each row's staged image was removed and `tryboot.txt` put back (read
back by `board.sh`). The tree ended with exit 0.

## The images' own end lines

```
v3d_deqp: build 686abdc82 DONE, all passed: 14 cases, P 14 F 0 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE: 134 cases, P 0 F 134 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE: 90 cases, P 0 F 90 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE: 248 cases, P 0 F 248 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE: 304 cases, P 0 F 304 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE: 69 cases, P 0 F 69 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE: 7 cases, P 0 F 7 R 0 N 0 other 0
```

(PO, T1, TV, T2, T3, T4, T5 in that order.) Every image's `deqp: summary`
line has as many cases with a result as cases begun; none ended
`INCOMPLETE` or `STOPPED`. Every image: `osal(v3d71): ... failed 0; MMU
faults 0; recoveries 0; ... hung: none`. An image runs every case of its
filter in the dEQP tree, which can be more than the mustpass names the table
counts (T1 134, PO 14).

## Cause of every case that did not pass

`python3 -I tools/cts/pi5-refusals.py` on the seven consoles of this slice
(families file at `686abdc8`, after refusals-fix) names every non-pass as
expected: `pi5-refusals: 0 new or missing`, exit 0. No NEW line, so no new
refusal cause.

- **Fail, every case of T1, TV, T2, T3, T4 and T5** (`texture.*`):
  `REF_NO_TEXTURES`, the `no-texture` row of
  `tools/cts/pi5-family-refusals.txt`. Each image's console prints the
  refusal line `yakogl/v3d71: draw refused: V3D 7.1: the table samples no
  texture in this build (the texture path is host-test only)` once, in its
  first case; every textured draw is then not recorded (`glDrawElements was
  not recorded (-134)`, `GL error 0x502`) and dEQP sees
  `GL_INVALID_OPERATION` or a picture without the texture. The driver
  logged no other cause (`log: 0 causes logged once`, the rest repeats of
  the same refusal). The message dEQP gives depends on where it checks the
  error, not on another cause:
  - T1: 79 `Set vertex attributes: glGetError() returned
    GL_INVALID_OPERATION`, 36 `glReadPixels(): ...`, 19 `Image comparison
    failed`;
  - TV: 90 `Image comparison failed`;
  - T2: 136 `Set vertex attributes: ...`, 112 `Draw: ...`;
  - T3: 192 `Image comparison failed`, 112 `Set vertex attributes: ...`;
  - T4: 44 `Set texturing state: ...`, 25 `Image comparison failed`;
  - T5: 7 `Image comparison failed`.
- PO passes every case.

T3's console also has a link refusal before its first case: `yakogl-refusal:
form=1` and `glLinkProgram(2): online shaderc: fragment varying 'v_color' is
not declared in the vertex shader; GLSL ES 1.00 section 4.3.5 ...`. It is
printed during the image's set-up, outside every case, so no case result
comes from it; the reTerminal's T3 console (V3D 4.2,
`2026-12-12-reterminal-gles2-f2750216-rows15-28`) has the same line at the
same place, so it is the shared GL front end's link check, not a V3D 7.1
cause.

## Files

`PO.console.txt`, `T1.console.txt`, `TV.console.txt`, `T2.console.txt`,
`T3.console.txt`, `T4.console.txt`, `T5.console.txt`: each row's console
from `*** Booting Zephyr OS` to the image's end line, as `board.sh` stored
it (`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub
has rewritten the dotted CTS version in the `dEQP Core` line to a
documentation address (`192.0.2.1`); nothing else is changed.
`cases.tsv`: read from the seven consoles by `python3 -I
tools/cts/slices.py cases`. The raw run directories stay under `records/` on
the host (gitignored).
