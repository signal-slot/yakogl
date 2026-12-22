# Pi 5 dEQP-GLES2 tree, images D, FB2 and RT of rows 1-16 (V3D 7.1) at 2dc11192

Plan #570 item board-rows01-16 (issue #7): the three images of rows 1 to 16
(counted from 1) of the 31 of `tools/cts/pi5-full-tree.txt` that plan
#570's fixes change: `D` (row 2), `FB2` (row 6) and `RT` (row 13). They
were built from `origin/main` commit `2dc11192d`, which contains all five
of the plan's `v3d71:` fixes (`git merge-base --is-ancestor`, each
checked):

- `4a2399cc4` the first draw of a job stages arrays the data arena cannot
  take in GPU memory of its own (tv-data-arena)
- `784281186` each depth and stencil object keeps a buffer and a history of
  its own (zs-d16-s8-shared-history)
- `1fa803732` draws get their framebuffer y transform (fragcoord-y)
- `4c4431d7e` an incomplete cube samples black on all six faces, and an
  ES 2.0 cube keeps GL's wraps (cube-completeness-image)
- `634855bed` random.texture pairs record with no refusal after
  fragcoord-y (no-texture RT), with `tests/v3d71_random_texture.rs`

They ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from
2026-12-22 07:01:20 to 07:28:18 (host clock of the session, UTC;
`tools/board.sh`'s `===` lines). The other thirteen images of rows 1-16
are those of the `2026-12-20-pi5-gles2-05f6abcc-rows01-16` slice; plan
#570 changed none of their cases. Rows 17-31 are board-rows17-31's, at the
same commit, as a slice of their own.

## What ran, against what

- Commit: `2dc11192` (`2dc11192d26a9de2b22ad2a9c9d1bcce23d75ad7`). No
  image carries a prediction commit.
- Images built with `tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> D FB2 RT` (rpi_5, `-DYAKOGL_WERROR=ON`,
  `DEQP_MODULE` gles2), stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout, every build rc 0. Build stamp of each image
  `V3D_BUILD=2dc11192d`, `zephyr: af17c0c8aa2a`.

| image | sha256 |
|---|---|
| D | `a44d6ae51775b2c3120c55538827f7ed72a457319e06e36e9919b91d87fb0e68` |
| FB2 | `63ebef41ebc58dd71c8c4dad0dde6a915ee31f7e25609df9280877de22d01310` |
| RT | `efe62d735da9c83332f960fe9d6d0b7f548f290671d91e47b08ceb8b9b3ce7dc` |

- Command (names only, no values): `BOARD_UART=<host:port>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=1,5,12
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One tryboot per image; the board came back to Linux by itself
  after each (the image's PM watchdog).
- Console: `board.sh` read the leased console's serial bridge itself (the
  console's MCP server held no connection to it in this session), so the
  capture is the bridge's (`console.raw`, `console.ts`), not the file mode.
  The consoles are whole: every case of the three images has its result
  line, the slice is `listed=all`, and every image's `deqp: summary` line
  says `0 without` a result.
- Before the run the board still held what an earlier, interrupted attempt
  of this same item had left (a staged `yakogl-D.bin`, the changed
  `tryboot.txt` with its `.yk-orig` backup, and that attempt's board lease);
  they were removed with the UNDO line `board.sh` prints, before the first
  row. After the last row the board was in Linux with `get_throttled`
  `0x0` and nothing of the run left in `/boot/firmware`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=421s
board.sh pi5 FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=423s
board.sh pi5 RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.

## The images' own end lines

```
v3d_deqp: build 2dc11192d DONE, all passed: 305 cases, P 305 F 0 R 0 N 0 other 0
v3d_deqp: build 2dc11192d DONE, all passed: 319 cases, P 319 F 0 R 0 N 0 other 0
v3d_deqp: build 2dc11192d DONE, all passed: 200 cases, P 200 F 0 R 0 N 0 other 0
```

(D, FB2, RT in that order.) Every image: `osal(v3d71): ... failed 0; MMU
faults 0; recoveries 0; ... hung: none` and `log: 0 causes logged once, 0
repeats not printed`. No console prints `draw refused` or `not recorded`.
An image runs every case of its filter in the dEQP tree, which can be more
than the mustpass names the table counts (D).

## Against the 05f6abcc slice

Every case these three images ran passes. The cases that did not pass at
`05f6abcc` now pass: D's `shaders.builtin_variable.fragcoord_xyz` and
`...pointcoord` (fragcoord-y), RT's `shaders.random.texture.fragment.*`
(the fragcoord-y refusal, then the no-texture RT refusals) and FB2's
`fbo.render.recreate_stencilbuffer.no_rebind_<fmt>_depth_component16_stencil_index8`
and `fbo.render.shared_depthbuffer.<fmt>_depth_component16_stencil_index8`
(zs-d16-s8-shared-history). No case left Pass.

## Files

`<LABEL>.console.txt` for each of the three images: the row's console from
`*** Booting Zephyr OS` to the image's end line, as `board.sh` stored it
(`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub has
rewritten the dotted CTS version in the `dEQP Core` line to a documentation
address (`192.0.2.1`); nothing else is changed. `cases.tsv`: read from the
three consoles by `python3 -I tools/cts/slices.py cases`. The raw run
directories stay under `records/` on the host (gitignored).
