# Pi 5 dEQP-GLES2 tree, rows 1-16 (V3D 7.1) at 05f6abcc

Plan #379 item tree05f6-a (issue #7): rows 1 to 16 (counted from 1) of the
31 of `tools/cts/pi5-full-tree.txt`, from `origin/main` commit
`05f6abccc`, which contains the 7.1 texture path `0198ce921` and the
gl_FragCoord y words `3fd63d1ef` (`git merge-base --is-ancestor`, both
checked). They ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10)
from 2026-12-19 23:59:17 to 2026-12-20 02:03:38 (host clock of the session,
UTC; `tools/board.sh`'s `===` lines). Rows 17 to 31 are tree05f6-b's, at
the same commit, as a slice of their own.

## What ran, against what

- Commit: `05f6abcc` (`05f6abcccfb9dfe4e6376b8c1ac0eb30b16cb1b5`). No
  image carries a prediction commit.
- Images `AL`, `D`, `E`, `F1`, `FB1`, `FB2`, `FF`, `H`, `LA`,
  `MISC`, `PO`, `NS`, `RT`, `S1`, `S2` and `S3`: rows 1-16 of
  `tools/cts/pi5-full-tree.txt` (`TREE_ROWS=0-15`, `board.sh` counts from
  0), built in a worktree at that commit with
  `tools/cts/pi5-deqp-images.sh tools/cts/pi5-full-tree.txt <dir> AL D E F1
  FB1 FB2 FF H LA MISC PO NS RT S1 S2 S3` (rpi_5, stage-1 tree made the same
  day by `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the
  same worktree, `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2), every build
  rc 0. Build stamp of each image `V3D_BUILD=05f6abccc`, `zephyr:
  af17c0c8aa2a`.

| image | sha256 |
|---|---|
| AL | `d5f2cebaebf48b5085273efc819b535c3b84646bcfa7f51140182dc1a1116887` |
| D | `123561bd047cd087ba365d8902a5d0580e63eb0e1317edec08bc472057cc04e2` |
| E | `e1297c5f2377958d81ea2a87d8433623a6ab14f03ee0d5aea9b6428f9da75630` |
| F1 | `c8b177b54768bbfdc02bda46570fffc4ef62e7ec168d9543c37448c9bef2ff1b` |
| FB1 | `b05301f4e708b91388aa297e6fa88075a9b33ffd82c0b8002283338fb580652d` |
| FB2 | `7a24c45b0c592eb2f53dcdf00d74ed9e80f23bd8d62a1a42f97b2c4cda5a9285` |
| FF | `f50213dc1a576f1a06494d684a1e5a24e95f634cfe75ae6c8f2d96010679aa94` |
| H | `775a805df825b8570aa93d98fbb8d9b8d62e4201c40c1cd7d0c9e095fa1ed59b` |
| LA | `f3e716daf11c789d9fd0577ab1a8593a8e984c987cf903fc888fcbf3fbb039da` |
| MISC | `5c73a4627aef791c57f0171e274be963a3b44c5ed056750d724c08cb94e15f4f` |
| NS | `13f51020fc7dba7621aeadc34b4ac28ca71728b490f6ddcadda6182b5a01b923` |
| PO | `400abba48707698c49ec219e81e2a36b1613b1327b6b8a669a39bf67fa37766b` |
| RT | `d3ea41a43fb8f39f003835a5b2a972bf3f76f44623f79aff5ccb96b9c3a2befa` |
| S1 | `b41efbab76ca5b992d6f5748ba357106cc780f88916b54f180d34f440a0d36b3` |
| S2 | `0298cb0ea733f9992fc5821591fa48a90a47bfd4a7adf6b32d7ac76ba3e7d477` |
| S3 | `24e419f85565ad92f8d087b11e46f8f82f0c51946326d82059dddaf9d2ab6dee` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=0-15
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One tryboot per image; the board came back to Linux by itself
  after each (the image's PM watchdog). The later images were still being
  built while the first rows ran (`board.sh` waits for each row's
  `.built` line).
- Console: the farm's console lease held the serial bridge, so `board.sh`
  ran in its file mode. The file was filled by
  `tools/cts/imx8mp-glmark2-console-relay.py --from-now`, which read the
  leased console's MCP server (`serial_read`, contiguous offsets) from
  before the first reboot until `board.sh` had exited, and ended with
  `lost 0`. The consoles are whole: every case of the sixteen images has
  its result line, the slice is `listed=all`, and every image's `deqp:
  summary` line says `0 without` a result.
- The HDMI capture showed a blank screen during a row (the dEQP image draws
  off screen); confirmation only.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 AL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=415s
board.sh pi5 D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=421s
board.sh pi5 E rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 F1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=423s
board.sh pi5 FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=413s
board.sh pi5 FF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=420s
board.sh pi5 H rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=415s
board.sh pi5 LA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 MISC rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 PO rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=413s
board.sh pi5 NS rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=418s
board.sh pi5 S1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 S2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
board.sh pi5 S3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=420s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.
After the last row the board was in Linux with `get_throttled` `0x0`.

## The images' own end lines

```
v3d_deqp: build 05f6abccc DONE, all passed: 57 cases, P 57 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 305 cases, P 303 F 2 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 453 cases, P 453 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 1923 cases, P 1923 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 392 cases, P 392 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE: 319 cases, P 305 F 14 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, none failed: 5 cases, P 2 F 0 R 0 N 0 other 3
v3d_deqp: build 05f6abccc DONE, none failed: 654 cases, P 651 F 0 R 0 N 0 other 3
v3d_deqp: build 05f6abccc DONE, all passed: 19 cases, P 19 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, none failed: 60 cases, P 44 F 0 R 0 N 16 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 14 cases, P 14 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, none failed: 642 cases, P 633 F 0 R 0 N 9 other 0
v3d_deqp: build 05f6abccc DONE: 200 cases, P 163 F 37 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 2949 cases, P 2949 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 1910 cases, P 1910 F 0 R 0 N 0 other 0
v3d_deqp: build 05f6abccc DONE, all passed: 2188 cases, P 2188 F 0 R 0 N 0 other 0
```

(AL, D, E, F1, FB1, FB2, FF, H, LA, MISC, PO, NS, RT, S1, S2, S3 in that
order.) Every image: `osal(v3d71): ... failed 0; MMU faults 0; recoveries
0; ... hung: none`. An image runs every case of its filter in the dEQP
tree, which can be more than the mustpass names the table counts (PO 14,
FB1 392).

## Cause of every case that did not pass

`python3 -I tools/cts/pi5-refusals.py LABEL=<console>...` on the sixteen
consoles (families file of `1b7bd7a2`, main when the slice was made) names those of
MISC and NS as expected and reports FB2's and RT's as `NEW`, as at
`04aaf6ba`. Against the `2026-12-15` slice at `04aaf6ba`, the only
change is FB2's `fbo.render.repeated_clear.tex2d_rgb` and `...tex2d_rgba`,
Fail -> Pass (the `table71tex` 4 KiB alignment refusal is gone); no case
left Pass.

- **Fail, 2 cases of D** (`shaders.builtin_variable.fragcoord_xyz`,
  `...pointcoord`): `draw refused: uniform71: gl_FragCoord/gl_PointCoord y
  transform (contents 0x10000 / 0x10002): the draw gives no framebuffer y
  transform`, the `fragcoord-y` family. Still refused with `3fd63d1ef` in
  the build.
- **Fail, 37 cases of RT** (`shaders.random.texture.fragment.*`), all
  `Draw: glGetError() returned GL_INVALID_OPERATION at
  glsRandomShaderCase.cpp:611`: the same `fragcoord-y` refusal, printed
  once in `fragment.0` (`contents 0x10000`); the image's `log: 0 causes
  logged once, 36 repeats not printed` holds the other 36.
- **Fail, 14 cases of FB2**, `Image comparison failed`, no draw refused:
  `fbo.render.recreate_stencilbuffer.no_rebind_<fmt>_depth_component16_stencil_index8`
  and `fbo.render.shared_depthbuffer.<fmt>_depth_component16_stencil_index8`
  for the seven colour formats: the `zs-d16-s8-shared-history` family.
- **NotSupported, 16 cases of MISC** (`multisample.*`): `No multisample
  buffers`, the `multisample` family.
- **NotSupported, 9 cases of NS**
  (`negative_api.texture.compressedtexsubimage2d_*`): `No suitable
  compressed formats found`, the `compressed-formats` family.
- **QualityWarning, 3 cases of H**: `rasterization.interpolation.basic.lines`,
  `...projected.lines`, `...projected.lines_wide` (`Interpolation was
  calculated using projected coordinateds`, dEQP's spelling). Not a refusal.
- **CompatibilityWarning, 3 cases of FF** (`flush_finish.finish`,
  `finish_wait`, `flush`): `Suspicious performance behavior`, a timing
  verdict. Not a refusal.

AL, E, F1, FB1, LA, PO, S1, S2 and S3 pass every case.

## Files

`<LABEL>.console.txt` for each of the sixteen images: the row's console
from `*** Booting Zephyr OS` to the image's end line, as `board.sh` stored
it (`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub
has rewritten the dotted CTS version in the `dEQP Core` line to a
documentation address (`192.0.2.1`); nothing else is changed. `cases.tsv`:
read from the sixteen consoles by `python3 -I tools/cts/slices.py cases`.
The raw run directories stay under `records/` on the host (gitignored).
