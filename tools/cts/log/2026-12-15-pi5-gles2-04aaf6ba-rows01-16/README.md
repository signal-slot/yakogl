# Pi 5 dEQP-GLES2 tree, rows 1-16 (V3D 7.1) at 04aaf6ba

Plan #379 item tree-tex-a2 (issue #7): rows 1 to 16 (counted from 1) of the
31 of `tools/cts/pi5-full-tree.txt`, from one `origin/main` commit after the
7.1 texture path (it contains `0198ce921` and `3fd63d1ef`). They ran on the
Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) on 2026-12-15, 04:38:43 to
06:41:00 UTC (host clock of the session; `tools/board.sh`'s `===` lines).
Rows 17 to 31 are tree-tex-b2's, at the same commit, as a slice of their own.

## What ran, against what

- Commit: `04aaf6ba` (`04aaf6baa61fef1b1a0e186ce1f2e5acc67548b7`,
  `origin/main` when the session started; main's last nightly gate before
  it was green). No image carries a prediction commit.
- Images `AL`, `D`, `E`, `F1`, `FB1`, `FB2`, `FF`, `H`, `LA`, `MISC`, `PO`,
  `NS`, `RT`, `S1`, `S2` and `S3`: rows 1-16 of
  `tools/cts/pi5-full-tree.txt` (`TREE_ROWS=0-15`, `board.sh` counts from
  0), built with `tools/cts/pi5-deqp-images.sh` (rpi_5, stage-1 tree from
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK`,
  `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2), every build rc 0. Build stamp
  of each image `V3D_BUILD=04aaf6baa`, `zephyr: af17c0c8aa2a`; each
  11252176 bytes.

| image | sha256 |
|---|---|
| AL | `1c5b25578ef8cec5d75b379b11267bb62192089c5ecface821a73d6a237d1217` |
| D | `f252638c8a2032d39d7f7f87481b29ead6fddb383d86e754feb2269da2513da8` |
| E | `c813fe83c4b438330922f87e54e3218cbc089326fbf9cb8545ba3862d2d301da` |
| F1 | `bcd253ff0b70f35c043d0ef178d091771f687197218aa54f327fa1e3f3c0360a` |
| FB1 | `d79076704acebb30b7b82dab099de822f2fb50b389f1627727f531e63047dbfd` |
| FB2 | `88682923beb2d6a5a4c6ab9f4bce412188b16c621b27a02f73d2587661e9b692` |
| FF | `7fb132407a766aba7fc37a8736844c28bc5b20d19978c530037a4e5b03e52e3e` |
| H | `026d922d57f2f8df1dd2733a9217cf586fd190f6a377aa92e424bdb41758356e` |
| LA | `2fca07a4565d0e90da7a015a1391dd7d3626439edef8138ad67e9cb972b10382` |
| MISC | `9d1c5ece349ece384ee8e104b1569d6a5e2c1541dcbb04d073e9853678ccb42a` |
| PO | `0624e8bf89336feab460d46f42b9ad2551f4c2ac1d07f51c6d1184747e8a5bfd` |
| NS | `7c6c2b6c67f5af6ddb62e14efeaba84e604f8d571327b81a5254fa4d4bc22605` |
| RT | `701153631a2ca54fa6e5d917bdd5793c7c4a4e5be6aa4e7fb27328ab57e5571a` |
| S1 | `3ac5fd53c308bcb3ddfd8af4691e867c1fbe046500cdd1226e2671ce50181b84` |
| S2 | `f78f3ebfcb537778d0ae7a2127b14fe8c2e80dfb90ea39f62a1f66877d7433f6` |
| S3 | `e7267775c16f6202fe979b1ad79b3f86eff5d2def3a7b9f44289e8fbd17fab44` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=0-15
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One tryboot per image; the board returned to Linux by itself
  after each (the image's PM watchdog). A first start of the same command,
  made before the image directory existed, refused row AL at once (`no
  image`, rc 3, nothing staged, no reboot); its `tree.txt` was moved out of
  `<outdir>` and the command started again once AL was built. The later
  images were still being built while the first rows ran (`board.sh` waits
  for each row's `.built` line).
- Console: the farm's console lease held the serial bridge, so `board.sh` ran
  in its file mode. The console file was filled by
  `tools/cts/imx8mp-glmark2-console-relay.py --from-now`, which read the
  leased console's MCP server (`serial_read`, contiguous offsets) for the
  whole session and appended its bytes; it ended with `lost 0` (no byte
  dropped by the server's buffer). The consoles are therefore whole: every
  case of the sixteen images has its result line, and the slice is
  `listed=all`. Each image's `deqp: summary` line says `0 without` a
  result; none ended `INCOMPLETE` or `STOPPED`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 AL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=414s
board.sh pi5 D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=424s
board.sh pi5 E rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=426s
board.sh pi5 F1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=424s
board.sh pi5 FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=423s
board.sh pi5 FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=420s
board.sh pi5 FF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=419s
board.sh pi5 H rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=417s
board.sh pi5 LA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=414s
board.sh pi5 MISC rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=415s
board.sh pi5 PO rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=419s
board.sh pi5 NS rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=416s
board.sh pi5 S1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=423s
board.sh pi5 S2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=415s
board.sh pi5 S3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=428s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.
`resets=0` on every row. After the last row the board was in Linux with
`get_throttled` `0x0` and no `yakogl-*` image or `tryboot.txt` on
`/boot/firmware`.

## The images' own end lines

```
v3d_deqp: build 04aaf6baa DONE, all passed: 57 cases, P 57 F 0 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE: 305 cases, P 303 F 2 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, all passed: 453 cases, P 453 F 0 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, all passed: 1923 cases, P 1923 F 0 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, all passed: 392 cases, P 392 F 0 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE: 319 cases, P 303 F 16 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, none failed: 5 cases, P 2 F 0 R 0 N 0 other 3
v3d_deqp: build 04aaf6baa DONE, none failed: 654 cases, P 651 F 0 R 0 N 0 other 3
v3d_deqp: build 04aaf6baa DONE, all passed: 19 cases, P 19 F 0 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, none failed: 60 cases, P 44 F 0 R 0 N 16 other 0
v3d_deqp: build 04aaf6baa DONE, all passed: 14 cases, P 14 F 0 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, none failed: 642 cases, P 633 F 0 R 0 N 9 other 0
v3d_deqp: build 04aaf6baa DONE: 200 cases, P 163 F 37 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, all passed: 2949 cases, P 2949 F 0 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, all passed: 1910 cases, P 1910 F 0 R 0 N 0 other 0
v3d_deqp: build 04aaf6baa DONE, all passed: 2188 cases, P 2188 F 0 R 0 N 0 other 0
```

(AL, D, E, F1, FB1, FB2, FF, H, LA, MISC, PO, NS, RT, S1, S2, S3 in that
order.) Every image: `osal(v3d71): ... failed 0; MMU faults 0; recoveries
0; ... hung: none`. An image runs every case of its filter in the dEQP
tree, which can be more than the mustpass names the table counts (PO 14,
FB1 392).

## Cause of every case that did not pass

`python3 -I tools/cts/pi5-refusals.py` on the sixteen consoles (families
file at `04aaf6ba`) names the non-pass cases of D, MISC and NS as expected
and reports those of FB2 and RT as `NEW` (exit 1, "5 new or missing"). No
`no-texture` refusal is left in these images. Against the `2026-12-14`
slice at `02d37ba7`, no case went from Pass to anything else; 407 cases
went from Fail to Pass (FB2 283, RT 109, D 5, E 10).

- **Fail, 2 cases of D** (`shaders.builtin_variable.fragcoord_xyz`,
  `...pointcoord`): `uniform71::Refusal::FragCoordY`, the `fragcoord-y` row
  of `tools/cts/pi5-family-refusals.txt`: `draw refused: uniform71:
  gl_FragCoord/gl_PointCoord y transform (contents 0x10000 / 0x10002): the
  draw gives no framebuffer y transform`. As at `02d37ba7`.
- **Fail, 37 cases of RT** (`shaders.random.texture.fragment.*`), all
  `Draw: glGetError() returned GL_INVALID_OPERATION at
  glsRandomShaderCase.cpp:611`: the same `fragcoord-y` refusal. It is printed
  once, in `fragment.0` (`contents 0x10000`); the image's `log: 0 causes
  logged once, 36 repeats not printed` holds the other 36. At `02d37ba7`
  these cases failed on `no-texture`; they now reach the next refusal. The
  families file has no RT scope for `fragcoord-y` (a families change, not a
  new cause).
- **Fail, 2 cases of FB2** (`fbo.render.repeated_clear.tex2d_rgb`,
  `...tex2d_rgba`): `table71tex`: `draw refused: table71tex: V3D 7.1: a
  texture's tiled copy is not 4 KiB aligned inside the V3D's 32-bit address
  space`, printed once in `tex2d_rgb` (`Got unexpected error` after eight
  `glDrawElements was not recorded (-134)`). `tex2d_rgba` fails `Got
  unexpected error` with no line of its own; the image's `log: ... 31
  repeats not printed` holds the repeats. New: no families row names it.
- **Fail, 14 cases of FB2**, `Image comparison failed`, no draw refused:
  `fbo.render.recreate_stencilbuffer.no_rebind_<fmt>_depth_component16_stencil_index8`
  and `fbo.render.shared_depthbuffer.<fmt>_depth_component16_stencil_index8`
  for the seven colour formats (`rbo_bgra`, `rbo_rgb565`, `rbo_rgb5_a1`,
  `rbo_rgba4`, `tex2d_bgra`, `tex2d_rgb`, `tex2d_rgba`). Only the
  combination of a separate DEPTH_COMPONENT16 and STENCIL_INDEX8
  renderbuffer fails: the same cases with a stencil buffer alone, a depth
  buffer alone, `rebind_*`, and `recreate_depthbuffer.*` with both
  attachments pass. New: a rendering defect, not a refusal (at `02d37ba7`
  these cases failed earlier, on `no-texture`).
- **NotSupported, 16 cases of MISC** (`multisample.*`):
  `NoMultisampleBuffers`, the `multisample` row: `No multisample buffers`.
- **NotSupported, 9 cases of NS**
  (`negative_api.texture.compressedtexsubimage2d_*`): `NoCompressedFormats`,
  the `compressed-formats` row: `No suitable compressed formats found`.
- **QualityWarning, 3 cases of H**: `rasterization.interpolation.basic.lines`,
  `...projected.lines` and `...projected.lines_wide`, `Interpolation was
  calculated using projected coordinateds` (dEQP's spelling). Not a refusal.
- **CompatibilityWarning, 3 cases of FF** (`flush_finish.finish`,
  `finish_wait`, `flush`): `Suspicious performance behavior`, a timing
  verdict of dEQP's flush/finish measurement. Not a refusal.

AL, E, F1, FB1, LA, PO, S1, S2 and S3 pass every case.

## Files

`<LABEL>.console.txt` for each of the sixteen images: the row's console
from `*** Booting Zephyr OS` to the image's end line, as `board.sh` stored
it (`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub
has rewritten the dotted CTS version in the `dEQP Core` line to a
documentation address (`192.0.2.1`); nothing else is changed. `cases.tsv`:
read from the sixteen consoles by `python3 -I tools/cts/slices.py cases`.
The raw run directories (the refused first start among them) stay under
`records/` on the host (gitignored).
