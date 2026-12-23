# Pi 5 dEQP-GLES2 tree, images S5f, T1, TV, T2, T3, T4 and TF of rows 17-31 (V3D 7.1) at 77089c50

Plan #570 item board2-rows17-31 (issue #7): the seven images of rows 17 to
31 (counted from 1) of `tools/cts/pi5-full-tree.txt` that plan #570's
fixes change: `S5f` (row 18), `T1` (21), `TV` (22), `T2` (23), `T3` (24),
`T4` (25) and `TF` (27). They were built from `origin/main` commit
`77089c50d`, the commit of the `2026-12-22-pi5-gles2-77089c50-rows01-16`
slice, which contains all six of the plan's `v3d71:` fixes, the cube-l0
fix included (that slice's README lists them).

They ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from
2026-12-23 02:01:32 to 02:49:44 (host clock of the session, UTC;
`tools/board.sh`'s capture start and stop times). The other eight images
of rows 17-31 are those of the `2026-12-20-pi5-gles2-05f6abcc-rows17-31`
slice; plan #570 changed none of their cases.

## What ran, against what

- Commit: `77089c50` (`77089c50d8ac0ec8c069d964e628df2b97f338ae`). No
  image carries a prediction commit.
- Images built with `YAKOGL_WERROR=ON tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> S5f T1 T2 T3 T4 TF TV` (rpi_5,
  `DEQP_MODULE` gles2), stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout, every build rc 0. Build stamp of each image
  `V3D_BUILD=77089c50d`, `zephyr: af17c0c8aa2a`.

| image | sha256 |
|---|---|
| S5f | `3660b851c74ee0dec0651e0508b2ecefcc366aaf57b8a6bd3a4ab24e8adb77ce` |
| T1 | `6dbacb9e64d613810e835619d0a35415a600768b1f9f35837e4c2e7cbc97e803` |
| TV | `956ed027ec80dba427c251600cbe4fdbca8af4799318697c3905acaa94d1c1e7` |
| T2 | `3e51977035efbff2c55a8decdac11eb43be759dd5fd78f45a1b6631644a386be` |
| T3 | `57f26d81ebd73733ab0ee7a993406472d93dccc651850bc5bae1598d4133f561` |
| T4 | `5ef04deb2da703158b4275d0bc2d3efb728bd1467fe43bb97447ac40eb68334e` |
| TF | `b0baa2f788679c788fbf3c81cf2343f45b52ef2ce1f068ca513c05cf3eb9c648` |

- Command (names only, no values): `BOARD_UART=<host:port>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=17,20-24,26
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One tryboot per image; the board came back to Linux by itself
  after each (the image's PM watchdog).
- Console: `board.sh` read the leased console's serial bridge itself, so
  the capture is the bridge's (`console.raw`, `console.ts`). The consoles
  are whole: every case of the seven images has its result line and the
  slice is `listed=all`.
- A first attempt of this item was interrupted before this run; `board.sh`
  took over its stale lock (`board_lock: stale record`) and the run above
  started from the first row.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 S5f rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 T1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 TV rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 T2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 T3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=423s
board.sh pi5 T4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=414s
board.sh pi5 TF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.

## The images' own end lines

```
v3d_deqp: build 77089c50d DONE, all passed: 100 cases, P 100 F 0 R 0 N 0 other 0
v3d_deqp: build 77089c50d DONE, all passed: 134 cases, P 134 F 0 R 0 N 0 other 0
v3d_deqp: build 77089c50d DONE, all passed: 90 cases, P 90 F 0 R 0 N 0 other 0
v3d_deqp: build 77089c50d DONE, all passed: 248 cases, P 248 F 0 R 0 N 0 other 0
v3d_deqp: build 77089c50d DONE, all passed: 304 cases, P 304 F 0 R 0 N 0 other 0
v3d_deqp: build 77089c50d DONE, all passed: 69 cases, P 69 F 0 R 0 N 0 other 0
v3d_deqp: build 77089c50d DONE, all passed: 20 cases, P 20 F 0 R 0 N 0 other 0
```

(S5f, T1, TV, T2, T3, T4, TF in that order.) `slices.py cases` reads every
case of the seven consoles as Pass.

## Against the 2dc11192 slice

T1's `dEQP-GLES2.functional.texture.completeness.cube.not_positive_level_0`,
the one case that still failed at `2dc11192`, now passes. No case left Pass.

## Files

`<LABEL>.console.txt` for each of the seven images: the row's console from
`*** Booting Zephyr OS` to the image's end line, as `board.sh` stored it
(`console.raw`, CR removed, three `#` lines added). `cases.tsv`: read from
the seven consoles by `python3 -I tools/cts/slices.py cases`. The raw run
directories stay under `records/` on the host (gitignored).
