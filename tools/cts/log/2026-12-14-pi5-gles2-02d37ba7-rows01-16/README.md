# Pi 5 dEQP-GLES2 tree, rows 1-16 (V3D 7.1) at 02d37ba7

Plan #379 item deqp14a (item 14 part 1 of `docs/notes/rpi5-deqp-glmark2.md`
section 7: the whole tree from one `origin/main` commit; issue #7). Rows 1 to
16 (counted from 1) of the 31 of `tools/cts/pi5-full-tree.txt` ran on the
Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) on 2026-12-14, 13:37:50 to
15:45:33 UTC (host clock of the session; `tools/board.sh`'s `===` lines).
Rows 17 to 31 are deqp14b's, at the same commit, as a slice of their own.

## What ran, against what

- Commit: `02d37ba7` (`02d37ba7ae21055072534117c9e2a5e0a520c7da`,
  `origin/main` when the session started). All 31 images of the table were
  built from it (the 15 of rows 17-31 for deqp14b); none carries a
  prediction commit.
- Images `AL`, `D`, `E`, `F1`, `FB1`, `FB2`, `FF`, `H`, `LA`, `MISC`, `PO`,
  `NS`, `RT`, `S1`, `S2` and `S3`: rows 1-16 of
  `tools/cts/pi5-full-tree.txt` (`TREE_ROWS=0-15`, `board.sh` counts from
  0), built with `tools/cts/pi5-deqp-images.sh` (rpi_5, stage-1 tree from
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK`,
  `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2). Build stamp of each image
  `V3D_BUILD=02d37ba7a`, `zephyr: af17c0c8aa2a`; each 10865576 bytes.

| image | sha256 |
|---|---|
| AL | `c4878f0420683c071744ff59596881f72b0a92b9e5f8ce5d54ea037947505f5a` |
| D | `ea4f29eef1612d1c7737e5ed886f4569deb27195cd949bcf4477b911580e8776` |
| E | `e59d222feaf4c24106dc5dacd42c4a885ec6b6cc0b85dc9a6be593dda268a496` |
| F1 | `7441f9193062504f2ac660d77d9d571e5c5f219eba5a0a65ab0b289990263c5e` |
| FB1 | `dcd01da8e41a9834ce7c1d7ec6e14eef4496d41d6deeabb8f40ce3a9b37d8a8f` |
| FB2 | `619dc18dd77c97a2b074461bc473fd3452b6b50fe953080111b1202a5a396e00` |
| FF | `63c6237cbb17af3c338bd281d1f6c6eb9f12fafb3c10f1a50b0819f740420e69` |
| H | `b3c66d9a7b0e7775f8bec6c7f42f64998f4bb303e84e0dba8982388df20989b0` |
| LA | `e40e5a482abe255e8ee40f04cea82a09a4f9851026f6a3f1d10365c9f0a300f3` |
| MISC | `9b18cefff292d5ee711410fb1b14ddd8b56b23bc40cd408b3a949182b6e0afad` |
| PO | `d24b855623e18164a7af6604af38023e18ec79d68253ebcad38d9beb4836534f` |
| NS | `e1f80a6550115b784ca1c4c0f42fb7c8c4ebee9d765b14329124e8f8cfde09cc` |
| RT | `b4cb34751a3332fd6c7915219cfb990f463dd593a2b28bf4c56266faee5e43ba` |
| S1 | `6452b6da4f8cdc66b1e3103f58f6aaa0f4074223dfe9d2faf9abc26dec166c6e` |
| S2 | `6e5fd48489b43f4070de9b915a072f52be032c0f9e16df593ee81a436a44446c` |
| S3 | `7f782aae4c15bf6665e05737392025277ea3c324c26275457f1f2c1c8705506e` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=0-15
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One tryboot per image; the board returned to Linux by itself
  after each (the image's PM watchdog, ~250 s after boot). The images were
  still being built while the first rows ran (`board.sh` waits for each
  row's `.built` line).
- The tree ran twice into the same `<outdir>` (resumable). The first pass
  ran AL, D, E and F1, then stopped before FB1: the ssh connection that
  writes `tryboot.txt` timed out in its banner exchange (`writing
  tryboot.txt failed (previous one put back)`, rc 3, nothing staged, the
  board stayed in Linux), as in the `2026-12-11` S4 slice. That FB1 attempt
  wrote only `meta.txt`; it was moved out of `<outdir>`, and the second
  pass, same command, ran FB1 to S3.
- Console: the farm's console lease held the serial bridge, so `board.sh` ran
  in its file mode. For each row the session read the leased console in
  replies of up to 256 KiB (contiguous, or overlapping a reply already
  relayed, never with a gap), took the bytes from the row's `*** Booting
  Zephyr OS` line to the image's end line (`v3d_deqp: build ... DONE`) and
  appended them to the console file. The consoles are therefore whole:
  every case of the sixteen images has its result line, and the slice is
  `listed=all`. Each console's `deqp:` result lines agree in number with
  the image's own `deqp: summary` line; no reply reported `truncated`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 AL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=419s
board.sh pi5 D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=414s
board.sh pi5 E rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=423s
board.sh pi5 F1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=414s
board.sh pi5 FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=419s
board.sh pi5 FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=426s
board.sh pi5 FF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=414s
board.sh pi5 H rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=424s
board.sh pi5 LA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 MISC rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=421s
board.sh pi5 PO rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 NS rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=420s
board.sh pi5 RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=423s
board.sh pi5 S1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=421s
board.sh pi5 S2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 S3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
```

(The tally `board.sh` ran at the end of the second pass, every run
recomputed from its files.) `record=absent` is expected: the dEQP image
prints no `yk-record` line. `resets=0` on every row. After the last row the
board was in Linux with `get_throttled` `0x0`, no `yakogl-*` image on
`/boot/firmware` and `tryboot.txt` as before.

## The images' own end lines

```
v3d_deqp: build 02d37ba7a DONE, all passed: 57 cases, P 57 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 305 cases, P 298 F 7 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 453 cases, P 443 F 10 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 1923 cases, P 1923 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 392 cases, P 392 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE: 319 cases, P 20 F 299 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, none failed: 5 cases, P 2 F 0 R 0 N 0 other 3
v3d_deqp: build 02d37ba7a DONE, none failed: 654 cases, P 651 F 0 R 0 N 0 other 3
v3d_deqp: build 02d37ba7a DONE, all passed: 19 cases, P 19 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, none failed: 60 cases, P 44 F 0 R 0 N 16 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 14 cases, P 14 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, none failed: 642 cases, P 633 F 0 R 0 N 9 other 0
v3d_deqp: build 02d37ba7a DONE: 200 cases, P 54 F 146 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 2949 cases, P 2949 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 1910 cases, P 1910 F 0 R 0 N 0 other 0
v3d_deqp: build 02d37ba7a DONE, all passed: 2188 cases, P 2188 F 0 R 0 N 0 other 0
```

(AL, D, E, F1, FB1, FB2, FF, H, LA, MISC, PO, NS, RT, S1, S2, S3 in that
order.) Every image's `deqp: summary` line has as many cases with a result
as cases begun; none ended `INCOMPLETE` or `STOPPED`. Every image:
`osal(v3d71): ... failed 0; MMU faults 0; recoveries 0; ... hung: none`.
An image runs every case of its filter in the dEQP tree, which can be more
than the mustpass names the table counts (PO 14, FB1 392).

## Cause of every case that did not pass

`python3 -I tools/cts/pi5-refusals.py` on the sixteen consoles (families
file at `02d37ba7`) names every non-pass but those of E as expected, and
reports E's ten as `NEW` (exit 1): the families file has no E scope for
`no-texture`. The cause is the same `no-texture` refusal (below); the same
ten cases failed the same way in the `2026-12-08` E slice at `ea52da12`.
No case of these sixteen images changed status against an earlier pi5
slice that has it.

- **Fail, 299 cases of FB2** (`fbo.render.*`), **146 of RT**
  (`shaders.random.texture.*`), **5 of D** (`shaders.discard.*_texture`)
  and **10 of E** (`shaders.struct.uniform.sampler_*`): `REF_NO_TEXTURES`,
  the `no-texture` row of `tools/cts/pi5-family-refusals.txt`. The console's
  refusal line, printed once an image, is `yakogl/v3d71: draw refused: V3D
  7.1: the table samples no texture in this build (the texture path is
  host-test only)`; each later draw of the same kind is not recorded
  (`glDrawElements was not recorded (-134)`) and dEQP sees
  `GL_INVALID_OPERATION` (the `log: ... repeats not printed` count of each
  image). FB2: 285 say `Got unexpected error`, 14
  (`shared_colorbuffer.*_stencil_index8`) `glCreateProgram(): glGetError()
  returned GL_INVALID_OPERATION at gluShaderProgram.cpp:239`, the pending
  error of the refused draw. RT: `Draw: glGetError() returned
  GL_INVALID_OPERATION at glsRandomShaderCase.cpp:611`. D and E:
  `draw: glGetError() returned GL_INVALID_OPERATION at
  glsShaderRenderCase.cpp:742`. E's ten are not yet in that row's scope:
  a families-file change, not a new cause.
- **Fail, 2 cases of D** (`shaders.builtin_variable.fragcoord_xyz`,
  `...pointcoord`): `uniform71::Refusal::FragCoordY`, the `fragcoord-y` row:
  `draw refused: uniform71: gl_FragCoord/gl_PointCoord y transform
  (contents 0x10000 / 0x10002): the draw gives no framebuffer y transform`.
- **NotSupported, 16 cases of MISC** (`multisample.*`):
  `NoMultisampleBuffers`, the `multisample` row: `No multisample buffers`
  (the config has no multisample buffers).
- **NotSupported, 9 cases of NS**
  (`negative_api.texture.compressedtexsubimage2d_*`): `NoCompressedFormats`,
  the `compressed-formats` row: `No suitable compressed formats found`.
- **QualityWarning, 3 cases of H**: `rasterization.interpolation.basic.lines`,
  `...projected.lines` and `...projected.lines_wide`, `Interpolation was
  calculated using projected coordinateds` (dEQP's spelling): line varyings
  interpolated in window space; dEQP accepts the result. Not a refusal.
- **CompatibilityWarning, 3 cases of FF** (`flush_finish.finish`,
  `finish_wait`, `flush`): `Suspicious performance behavior`, a timing
  verdict of dEQP's flush/finish measurement (the image logs render jobs of
  about 1200 ms while it measures), not a refusal.

AL, F1, FB1, LA, PO, S1, S2 and S3 pass every case.

## Files

`<LABEL>.console.txt` for each of the sixteen images: the row's console
from `*** Booting Zephyr OS` to the image's end line, as `board.sh` stored
it (`console.raw`, CR removed, three `#` lines added). `board.sh`'s scrub
has rewritten the dotted CTS version in the `dEQP Core` line to a
documentation address (`192.0.2.1`); nothing else is changed. `cases.tsv`:
read from the sixteen consoles by `python3 -I tools/cts/slices.py cases`.
The raw run directories (the refused FB1 attempt among them) stay under
`records/` on the host (gitignored).
