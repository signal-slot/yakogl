# Pi 5 dEQP-GLES2 tree, images S5f, T1, TV, T2, T3, T4 and TF of rows 17-31 (V3D 7.1) at 2dc11192

Plan #570 item board-rows17-31 (issue #7): the seven images of rows 17 to
31 (counted from 1) of `tools/cts/pi5-full-tree.txt` that plan #570's
fixes change: `S5f` (row 18), `T1` (21), `TV` (22), `T2` (23), `T3` (24),
`T4` (25) and `TF` (27). They were built from `origin/main` commit
`2dc11192d`, the commit of the `2026-12-22-pi5-gles2-2dc11192-rows01-16`
slice, which contains all five of the plan's `v3d71:` fixes (that slice's
README lists them).

They ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from
2026-12-22 13:15:17 to 14:10:12 (host clock of the session, UTC;
`tools/board.sh`'s `===` lines). The other eight images of rows 17-31 are
those of the `2026-12-20-pi5-gles2-05f6abcc-rows17-31` slice; plan #570
changed none of their cases.

## What ran, against what

- Commit: `2dc11192` (`2dc11192d26a9de2b22ad2a9c9d1bcce23d75ad7`). No
  image carries a prediction commit.
- Images built with `tools/cts/pi5-deqp-images.sh --keep-going
  tools/cts/pi5-full-tree.txt <dir> S5f T1 TV T2 T3 T4 TF` (rpi_5,
  `DEQP_MODULE` gles2), stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout, every build rc 0. Build stamp of each image
  `V3D_BUILD=2dc11192d`, `zephyr: af17c0c8aa2a`.

| image | sha256 |
|---|---|
| S5f | `db1a7edc6b5489cfb0a8260b4f141c1ba10fa3588f24d70133319904543a19d3` |
| T1 | `aa60b3564109e0971cd9105c0a7ab91fec19e946c75f79a72b5e1f800117b94b` |
| TV | `af7d84931372456a4e0b3b833100d947b304d5332c878c79a163136c6d047a4a` |
| T2 | `f0d7578490847bf45438d448cb067e97f5fc6ffc3a20b82794645944cd4d788a` |
| T3 | `eddbc6d9f583ac77df6e5abb10a569187c33b7c0f2fd5fe9d0d99ffc290f1f8a` |
| T4 | `c973a0c5c1eed99fbe99f0119fef82050b131ade50f45f7509248e3164c45aa9` |
| TF | `fce175b5d57dad770dffb92ab997b331646402edcb809112a401cce92e7fec3a` |

- Command (names only, no values): `BOARD_UART=<host:port>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=17,20-24,26
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One tryboot per image; the board came back to Linux by itself
  after each (the image's PM watchdog).
- Console: `board.sh` read the leased console's serial bridge itself, so the
  capture is the bridge's (`console.raw`, `console.ts`), not the file mode.
  The consoles are whole: every case of the seven images has its result
  line, the slice is `listed=all`, and every image's `deqp: summary` line
  says `0 without` a result.
- Before the run the board still held what interrupted attempts of this
  same item had left (a staged image, the changed `tryboot.txt` with its
  `.yk-orig` backup, and that attempt's board lease); they were removed with
  the UNDO line `board.sh` prints, before the first row. After the last row
  the board was in Linux with `get_throttled` `0x0` and nothing of the run
  left in `/boot/firmware`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 S5f rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 T1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=417s
board.sh pi5 TV rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 T2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=419s
board.sh pi5 T3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=423s
board.sh pi5 T4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 TF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.
`result=legacy:v3d_deqp_DONE` (T1) is the end line of an image with a case
that did not pass.

## The images' own end lines

```
v3d_deqp: build 2dc11192d DONE, all passed: 100 cases, P 100 F 0 R 0 N 0 other 0
v3d_deqp: build 2dc11192d DONE: 134 cases, P 133 F 1 R 0 N 0 other 0
v3d_deqp: build 2dc11192d DONE, all passed: 90 cases, P 90 F 0 R 0 N 0 other 0
v3d_deqp: build 2dc11192d DONE, all passed: 248 cases, P 248 F 0 R 0 N 0 other 0
v3d_deqp: build 2dc11192d DONE, all passed: 304 cases, P 304 F 0 R 0 N 0 other 0
v3d_deqp: build 2dc11192d DONE, all passed: 69 cases, P 69 F 0 R 0 N 0 other 0
v3d_deqp: build 2dc11192d DONE, all passed: 20 cases, P 20 F 0 R 0 N 0 other 0
```

(S5f, T1, TV, T2, T3, T4, TF in that order.) Every image: `osal(v3d71):
... failed 0; MMU faults 0; recoveries 0; ... hung: none` and `log: 0
causes logged once, 0 repeats not printed`. No console prints `draw
refused` or `not recorded`.

## Against the 05f6abcc slice

Every case that did not pass at `05f6abcc` in these seven images passes
now, except one: T1's
`dEQP-GLES2.functional.texture.completeness.cube.not_positive_level_0`
still fails with `Image comparison failed` (no refusal, no GL error). The
rest of `completeness.cube.*`, TF's
`shaders.texture_functions.vertex.texturecubelod`, TV's 2D vertex-texture
cases (no longer refused for the data arena) and TV's
`texture.vertex.cube.wrap.repeat_repeat` and
`texture.vertex.cube.filtering.linear_mipmap_linear_{linear,nearest}_repeat`
pass. No case left Pass.

## Files

`<LABEL>.console.txt` for each of the seven images: the row's console from
`*** Booting Zephyr OS` to the image's end line, as `board.sh` stored it
(`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub has
rewritten the dotted CTS version in the `dEQP Core` line to a documentation
address (`192.0.2.1`); nothing else is changed. `cases.tsv`: read from the
seven consoles by `python3 -I tools/cts/slices.py cases`. The raw run
directories stay under `records/` on the host (gitignored).
