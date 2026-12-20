# Pi 5 dEQP-GLES2 tree, rows 17-31 (V3D 7.1) at 05f6abcc

Plan #379 item tree05f6-b (issue #7): rows 17 to 31 (counted from 1) of the
31 of `tools/cts/pi5-full-tree.txt`, from `origin/main` commit
`05f6abccc`, which contains the 7.1 texture path `0198ce921` and the
gl_FragCoord y words `3fd63d1ef` (`git merge-base --is-ancestor`, both
checked). They ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10)
on 2026-12-20 from 10:44:22 to 12:51:01 (host clock of the session, UTC;
`tools/board.sh`'s `===` lines and `meta.txt`). Rows 1 to 16 are
tree05f6-a's slice `2026-12-20-pi5-gles2-05f6abcc-rows01-16`, at the same
commit.

## What ran, against what

- Commit: `05f6abcc` (`05f6abcccfb9dfe4e6376b8c1ac0eb30b16cb1b5`). No
  image carries a prediction commit.
- Images `S4`, `S5f`, `S5v`, `SMALL`, `T1`, `TV`, `T2`, `T3`,
  `T4`, `T5`, `TF`, `U1`, `VA`, `DR` and `XT`: rows 17-31 of
  `tools/cts/pi5-full-tree.txt` (`TREE_ROWS=16-30`, `board.sh` counts
  from 0), built in a worktree at that commit with
  `tools/cts/pi5-deqp-images.sh tools/cts/pi5-full-tree.txt <dir> S4 S5f S5v
  SMALL T1 TV T2 T3 T4 T5 TF U1 VA DR XT` (rpi_5, stage-1 tree made the same
  day by `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the
  same worktree, `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2), every build
  rc 0. Build stamp of each image `V3D_BUILD=05f6abccc`, `zephyr:
  af17c0c8aa2a`.

| image | sha256 |
|---|---|
| S4 | `04d68d147dd0b034d3bf6e4adb029f4c1fc89fad19d409cb8be372540e883310` |
| S5f | `785e018fafbf37b77cb1565bf4fa3fa987d34755f71ed4c2280eaae61f4b98cf` |
| S5v | `778e3d2a9a6695e0260ffb25c6bd2e862904c058a4bfe2397ab290544fac96bd` |
| SMALL | `91d002abfdddf20b0df023486dcb7d6870c0ae8aae92d68afabbe507377d2c5e` |
| T1 | `730c324af80fd4a5908ea51bcbe58ae9df93d9102b246e6330d9b08e44956ed8` |
| TV | `19668f71c5e244a923dd9d33382b9d9534a5b0d66425c1fe338c92f85a75a041` |
| T2 | `21aa09cb795147f4468cd1c5a55e65a204bd141ac7f74d36600a64fe454221e7` |
| T3 | `a1e2ccbfd897eae57cf73927a2f95efa3ec0c6c17b740a1a961167a6f6f7a56b` |
| T4 | `29ab883f743e544ee71a0fed9f38cdff144d2f2275612ac7aea00820047465ab` |
| T5 | `ba1d93ab043d4c2a802d3a2c7a210ee27a13bd94e26f68f7f1f039090e888a58` |
| TF | `c6b39cdaef83facd0256155b3f785ecbbe6d1010fbf20c5399fd929b6201815a` |
| U1 | `6456a88edd62f0acf363953e85f9147999e7a71636003c5a40273e5d54adde60` |
| VA | `f2ad61962b05e48e484fa0e41c996452338b60ca6c2ea67ab7c2b358aea07c65` |
| DR | `4c5f1ea11a2be45bb741130a26009a40442c26d719ec60b92edf42030ee77424` |
| XT | `7f65e31e3f23751e2d93554c16480ce4d3b4081ff6d019e78701828b1c7b6e9a` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=<rows>
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`, `board.sh` from `main` at `d05445c4` (the images are
  `05f6abcc`'s). One tryboot per image; the board came back to Linux by
  itself after each (the image's PM watchdog). The later images were still
  being built while the first rows ran.
- The chain ran in three parts, each row once to its end:
  - `TREE_ROWS=16-30` ran S4 to T2 and then stopped before booting T3
    (rc 3, `/boot/firmware/yakogl-T3.bin exists (a run that did not clean
    up)`): an image staged on 2026-12-16 by an earlier session, of another
    sha256, never removed. It was renamed aside on the board (not
    deleted) and the chain went on.
  - `TREE_ROWS=23-30` ran T3 to U1 and stopped before booting VA (rc 3,
    the pre-check's `the board has sessions from other machines`): an ssh
    login from another farm address with another key, opened and closed
    within one second as Linux came back after U1 (the board's sshd
    journal). Nothing else touched the board.
  - `TREE_ROWS=27-30` ran U1 a second time (the row was counted wrongly
    when resuming) and then VA, DR and XT. The two U1 runs gave the same
    end line; the slice keeps the first.
- Console: the farm's console lease held the serial bridge, so `board.sh`
  ran in its file mode. The file was filled by
  `tools/cts/imx8mp-glmark2-console-relay.py --from-now`, which read the
  leased console's MCP server (`serial_read`, contiguous offsets) from
  before the first reboot until the last `board.sh` had exited, and ended
  with `lost 0`. The consoles are whole: every case of the fifteen images
  has its result line, the slice is `listed=all`, and every image's
  `deqp: summary` line says `0 without` a result.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 S4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=419s
board.sh pi5 S5f rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=416s
board.sh pi5 S5v rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 SMALL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 T1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=420s
board.sh pi5 TV rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=417s
board.sh pi5 T2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=420s
board.sh pi5 T3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=420s
board.sh pi5 T4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=418s
board.sh pi5 T5 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 TF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=416s
board.sh pi5 U1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 VA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=423s
board.sh pi5 DR rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 XT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.
After the last row the board was in Linux with `get_throttled` `0x0`
(also after every row).

## The images' own end lines

```
v3d_deqp: build 05f6abccc DONE, all passed: 2027 cases, P 2027 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 100 cases, P 87 F 13 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 100 cases, P 100 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 227 cases, P 227 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 134 cases, P 117 F 17 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 90 cases, P 42 F 48 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 248 cases, P 167 F 81 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 304 cases, P 298 F 6 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 69 cases, P 45 F 24 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 7 cases, P 7 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 20 cases, P 17 F 3 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 1267 cases, P 1267 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 571 cases, P 571 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 101 cases, P 101 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, none failed: 12 cases, P 3 F 0 R 0 N 9 other 0
```

(S4, S5f, S5v, SMALL, T1, TV, T2, T3, T4, T5, TF, U1, VA, DR, XT in that
order.) Every image: `osal(v3d71): ... failed 0; MMU faults 0; recoveries
0; ... hung: none`.

## Against the 02d37ba7 slice

Against `2026-12-14-pi5-gles2-02d37ba7-rows17-31` (the same 5277 cases):
797 cases went Fail -> Pass (the texture path took the old `no-texture`
refusal in T1, TV, T2, T3, T4, T5, TF, S5f and U1, and SMALL's six
`depth_range` cases of the `depth-scale` refusal pass), no case left Pass,
192 Fail stay Fail with a new cause each (below), and XT's 9 NotSupported
are as before.

## Cause of every case that did not pass

`python3 -I tools/cts/pi5-refusals.py LABEL=<console>...` on the fifteen
consoles (families file of `d05445c4`, main when the slice was made) names
XT's as expected and reports the others as `NEW`: the `no-texture` scopes
it knew are gone. The console prints each refusal site once an image
(`log: 0 causes logged once, <n> repeats not printed`), so the refusal
line below names the first case of its kind; the later ones are its
repeats.

- **Fail, 128 cases of S5f, T1, T2, T3, T4 and TF**, the `fragcoord-y`
  refusal line `draw refused: uniform71: gl_FragCoord/gl_PointCoord y transform (contents 0x10000): the draw gives
  no framebuffer y transform`, then `glDrawElements was not recorded
  (-134)`:
  - S5f: 13 cases of `shaders.random.all_features.fragment.*` (`Draw:
    glGetError() returned GL_INVALID_OPERATION at
    glsRandomShaderCase.cpp:611`), printed in `fragment.0`, 12 repeats,
    as RT's in rows 1-16.
  - The cube-map texture cases: T2 81 `texture.filtering.cube.*` (every
    case whose minification filter is LINEAR or LINEAR_MIPMAP_* or whose
    magnification filter is LINEAR; the others pass; printed in
    `linear_linear_clamp_etc1`, 80 repeats), T3 6
    `texture.mipmap.cube.{basic,bias,projected}.linear_*` (5 repeats), T4
    24 `texture.size.cube.<size>_<fmt>` without `_mipmap` (23 repeats), TF
    `shaders.texture_functions.fragment.texturecube` and
    `...texturecube_bias` (1 repeat), T1
    `texture.completeness.cube.empty_object` and `...extra_level` (1
    repeat). The texture tests' shaders (`glsTextureTestUtil.cpp`) read no
    gl_FragCoord or gl_PointCoord, so these cube-map draws reach the
    fragcoord-y refusal by another way than S5f's and RT's: a cause of its
    own, not looked at further here.
- **Fail, 15 cases of T1** (`texture.completeness.cube.format_mismatch_*`,
  `missing_level_*`, `not_positive_level_0`, `npot_size_level_*`):
  `Image comparison failed`. The image's one repeat is `extra_level`'s
  (`Set vertex attributes: glGetError() returned GL_INVALID_OPERATION`), so
  these draws were not refused: the picture of an incomplete cube map
  differs from dEQP's (not looked at further here).
- **Fail, 48 cases of TV** (45 `texture.vertex.2d.{filtering,wrap}.*`, 3
  `texture.vertex.cube.*`): `Image comparison failed` on draws refused
  with `draw refused: the draw's arrays do not fit the job's data arena`
  (printed in `texture.vertex.2d.filtering.linear_linear_clamp`, 179
  repeats), then `glDrawElements was not recorded (-12)`.
- **Fail, 1 case of TF** (`shaders.texture_functions.vertex.texturecubelod`):
  `Fail` (the image comparison), no draw refused.
- **NotSupported, 8 cases of XT** (`clip_control.*`): `Required extension
  EXT_clip_control is not supported`, the `clip-control` family.
- **NotSupported, 1 case of XT**
  (`multisampled_render_to_texture.readpixels`): the `msrtt` family.

S4, S5v, SMALL, T5, U1, VA and DR pass every case.

## Files

`<LABEL>.console.txt` for each of the fifteen images: the row's console
from `*** Booting Zephyr OS` to the image's end line, as `board.sh` stored
it (`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub
has rewritten the dotted CTS version in the `dEQP Core` line to a
documentation address (`192.0.2.1`); nothing else is changed. `cases.tsv`:
read from the fifteen consoles by `python3 -I tools/cts/slices.py cases`.
The raw run directories stay under `records/` on the host (gitignored).
