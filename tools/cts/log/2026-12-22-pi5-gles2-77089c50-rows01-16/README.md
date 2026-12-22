# Pi 5 dEQP-GLES2 tree, images D, FB2 and RT of rows 1-16 (V3D 7.1) at 77089c50

Plan #570 item board2-rows01-16 (issue #7): the three images of rows 1 to
16 (counted from 1) of the 31 of `tools/cts/pi5-full-tree.txt` that plan
#570's fixes change: `D` (row 2), `FB2` (row 6) and `RT` (row 13). They
were built from `origin/main` commit `77089c50d`, which contains the cube-l0
fix and the five earlier `v3d71:` fixes (`git merge-base --is-ancestor`,
each checked):

- `4a2399cc4` the first draw of a job stages arrays the data arena cannot
  take in GPU memory of its own (tv-data-arena)
- `784281186` each depth and stencil object keeps a buffer and a history of
  its own (zs-d16-s8-shared-history)
- `1fa803732` draws get their framebuffer y transform (fragcoord-y)
- `4c4431d7e` an incomplete cube samples black on all six faces, and an
  ES 2.0 cube keeps GL's wraps (cube-completeness-image)
- `634855bed` random.texture pairs record with no refusal after
  fragcoord-y (no-texture RT), with `tests/v3d71_random_texture.rs`
- `6dc336df7` a unit with no binding samples six black faces, so an
  imageless cube reads (0,0,0,1) (cube-l0)

They ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from
2026-12-22 19:21:30 to 19:44:45 (host clock of the session, UTC;
`tools/board.sh`'s `===` lines). The other thirteen images of rows 1-16
are those of the `2026-12-20-pi5-gles2-05f6abcc-rows01-16` slice; plan
#570 changed none of their cases. Rows 17-31 are board2-rows17-31's, as a
slice of their own.

## What ran, against what

- Commit: `77089c50` (`77089c50d8ac0ec8c069d964e628df2b97f338ae`). No
  image carries a prediction commit.
- Images built with `tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> D FB2 RT` (rpi_5, `-DYAKOGL_WERROR=ON`,
  `DEQP_MODULE` gles2), stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout, every build rc 0. Build stamp of each image
  `V3D_BUILD=77089c50d`, `zephyr: af17c0c8aa2a`.

| image | sha256 |
|---|---|
| D | `f01b2e74b1a8c2cfa25ece8c6d287337d79d5c6eaf5191603d73fe324faa4b3d` |
| FB2 | `8d893a172a89d2e9846729bfd8116d864554ac3446e36a7ea55e6971c3b0e537` |
| RT | `39485bb233a85042012096fde4ffad6443d6b838c593c1dc7be30ffa9d73a1ca` |

- Command (names only, no values): `BOARD_UART=<host:port>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=1,5,12
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One tryboot per image; the board came back to Linux by itself
  after each (the image's PM watchdog).
- Console: `board.sh` read the leased console's serial bridge itself, so
  the capture is the bridge's (`console.raw`, `console.ts`). The consoles
  are whole: every case of the three images has its result line, the slice
  is `listed=all`, and every image's `deqp: summary` line says `0 without`
  a result.
- After the last row the board was in Linux with `get_throttled` `0x0` and
  no `tryboot.txt.yk-orig` left in `/boot/firmware`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=421s
board.sh pi5 FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=425s
board.sh pi5 RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.

## The images' own end lines

```
v3d_deqp: build 77089c50d DONE, all passed: 305 cases, P 305 F 0 R 0 N 0 other 0
v3d_deqp: build 77089c50d DONE, all passed: 319 cases, P 319 F 0 R 0 N 0 other 0
v3d_deqp: build 77089c50d DONE, all passed: 200 cases, P 200 F 0 R 0 N 0 other 0
```

(D, FB2, RT in that order.) Every image: `osal(v3d71): ... failed 0; MMU
faults 0; recoveries 0; ... hung: none` and `log: 0 causes logged once, 0
repeats not printed`. No console prints `draw refused` or `not recorded`.

## Files

`<LABEL>.console.txt` for each of the three images: the row's console from
`*** Booting Zephyr OS` to the image's end line, as `board.sh` stored it
(`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub has
rewritten the dotted CTS version in the `dEQP Core` line to a documentation
address (`192.0.2.1`); nothing else is changed. `cases.tsv`: read from the
three consoles by `python3 -I tools/cts/slices.py cases`. The raw run
directories stay under `records/` on the host (gitignored).
