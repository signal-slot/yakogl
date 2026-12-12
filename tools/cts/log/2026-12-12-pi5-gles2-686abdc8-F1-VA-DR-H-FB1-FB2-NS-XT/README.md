# Pi 5 dEQP-GLES2 images F1, VA, DR, H, FB1, FB2, NS and XT (V3D 7.1) at 686abdc8

Plan #379 item deqp12a (item 12 part 1 of `docs/notes/rpi5-deqp-glmark2.md`
section 7, slice form; issue #7). The eight images ran on the Raspberry Pi 5
itself (BCM2712 D0, V3D 7.1.10) on 2026-12-12, 08:20:14 to 09:32:09 UTC
(host clock of the session; `tools/board.sh`'s `started=` / `ended=`).

## What ran, against what

- Commit: `686abdc8` (`686abdc82c3d466482f9967b96ca2a3e1ad8cba1`,
  `origin/main` when the session started). All eight images were built from
  it; none carries a prediction commit.
- Images `F1`, `FB1`, `FB2`, `H`, `NS`, `VA`, `DR` and `XT` of
  `tools/cts/pi5-full-tree.txt` (rows 3, 4, 5, 7, 11, 28, 29 and 30,
  0-based), built with `tools/cts/pi5-deqp-images.sh` (rpi_5, stage-1 tree
  from `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK`,
  `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2). Build stamp of each image
  `V3D_BUILD=686abdc82`, `zephyr: af17c0c8aa2a`; each 10869672 bytes.

| image | sha256 |
|---|---|
| F1 | `c9e8f870040b76a81dcbe46bece87108538452d38f28d1eb39281ce438f5c1ea` |
| FB1 | `a7f6d401814b26761a35ab43f35e00e26ccaf820e2e1fe339f40d43fb5c72628` |
| FB2 | `85b6d06436b1696ac523cca549f1fbf0a90f351caaa9de734df24d8dcb623e2d` |
| H | `bc0f32d5ffaf953aeb4d4def8357cbacfd644e9a69d06c04814bb51111941c3e` |
| NS | `24c00845475aaf3fabcc56965d9f46eff43b8cbbedb22ad28084bc82226f55e6` |
| VA | `3be2e67fe015b65f97fd884214d238b9d80497d4e1385ca4f5dca41fe3610a36` |
| DR | `d85bf24a3fb398b57f565da23113ce6194bcf6b7f831eec1684a80fbb5bbe115` |
| XT | `fa458dc2b6eae62d4cc5a52b72c89e8c7f7c410125ba97e48610e4f89e662b3a` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir>
  TREE_ROWS=3,4,5,7,11,28,29,30 RUN_BOUND=3000 tools/board.sh pi5 tree
  tools/cts/pi5-full-tree.txt <outdir>`. One tryboot per image; the board
  returned to Linux by itself after each (the image's PM watchdog, ~250 s
  after boot).
- F1 ran twice. The first pass (08:20:14 to 08:27:56) ended
  `verdict=done_lossy ... lost=31`: the console that reached the leased
  console's MCP lacked 31 of F1's 1923 case results (cases 493 to 684, in a
  few bursts), and the bytes went missing in the middle of lines (for
  example a `deqp: Pass` line reading `...fragment_ops.bl.functional.fragment_ops.blend...`).
  The MCP's offsets were contiguous and the relay appended every byte it
  gave, so the bytes were lost before the MCP: between the Pi's UART and the
  serial bridge. The image itself counted 1923 cases, all Pass, the same
  as the second pass. That run directory was moved out of `<outdir>` and the
  same command with `TREE_ROWS=3` ran F1 again (09:24:35 to 09:32:09); the
  slice's F1 is the second pass, whose console is whole. The loss is a new
  cause of the console path (the session's report has an issue draft).
- Console: the farm's console lease held the serial bridge, so `board.sh` ran
  in its file mode. For each row the session found the row's `*** Booting
  Zephyr OS` line on the leased console, waited for the image's end line
  (`v3d_deqp: build ... DONE`) and appended every byte from the boot line
  to that end line through `tools/console_unescape.py --json`, contiguously
  (no gap; each reply's byte count checked). The consoles are therefore
  whole: every case of the eight images has its result line, and the slice
  is `listed=all`. Each console's `deqp:` result lines agree with the
  image's own totals.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 F1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=415s
board.sh pi5 FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=414s
board.sh pi5 FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=418s
board.sh pi5 H rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=413s
board.sh pi5 NS rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 VA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 DR rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
board.sh pi5 XT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=416s
```

(F1's line is the second pass's; the first pass printed
`board.sh pi5 F1 rc=4 verdict=done_lossy boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=422s lost=31`.)
`record=absent` is expected: the dEQP image prints no `yk-record` line.
`resets=0` on every row. `get_throttled` read `0x0` before and after each
row; each row's staged image was removed and `tryboot.txt` put back (read
back by `board.sh`).

## The images' own end lines

```
v3d_deqp: build 686abdc82 DONE, all passed: 1923 cases, P 1923 F 0 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE, all passed: 392 cases, P 392 F 0 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE: 319 cases, P 20 F 299 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE, none failed: 654 cases, P 651 F 0 R 0 N 0 other 3
v3d_deqp: build 686abdc82 DONE, none failed: 642 cases, P 633 F 0 R 0 N 9 other 0
v3d_deqp: build 686abdc82 DONE, all passed: 571 cases, P 571 F 0 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE, all passed: 101 cases, P 101 F 0 R 0 N 0 other 0
v3d_deqp: build 686abdc82 DONE, none failed: 12 cases, P 3 F 0 R 0 N 9 other 0
```

(F1, FB1, FB2, H, NS, VA, DR, XT in that order.) Every image's
`deqp: summary` line has as many cases with a result as cases begun; none
ended `INCOMPLETE` or `STOPPED`. Every image: `osal(v3d71): ... failed 0;
MMU faults 0; recoveries 0; ... hung: none`. F1's cases took 108441 ms in
the image, VA's 31101 ms, FB2's 28440 ms, the others under 23 s. An image
runs every case of its filter in the dEQP tree, which can be more than the
mustpass names the table counts (FB1 392).

## Cause of every case that did not pass

`python3 -I tools/cts/pi5-refusals.py` on the eight consoles (families file
at `0730faf6`, after refusals-fix) names every non-pass as expected:
`pi5-refusals: 0 new or missing`, exit 0. No NEW line, so no new refusal
cause.

- **Fail, 299 cases of FB2** (`fbo.render.*`): `REF_NO_TEXTURES`, the
  `no-texture` row of `tools/cts/pi5-family-refusals.txt`. The console's
  refusal line is `yakogl/v3d71: draw refused: V3D 7.1: the table samples
  no texture in this build (the texture path is host-test only)`, printed
  once (in the first case, `color.blend_npot_rbo_bgra`); the draw then is
  not recorded (`glDrawElements was not recorded (-134)`) and dEQP sees
  `GL_INVALID_OPERATION`. The driver logged no other cause (`log: 0 causes
  logged once, 718 repeats not printed`). 285 of the cases say `Got
  unexpected error`; 14 (`shared_colorbuffer.*_stencil_index8`) say
  `glCreateProgram(): glGetError() returned GL_INVALID_OPERATION at
  gluShaderProgram.cpp:239`: the same pending error from a refused draw,
  noticed at dEQP's next error check, which in those cases is the next
  program's creation. The 20 that pass are 16 `color_clear.rbo_*` and 4
  `shared_colorbuffer_clear.rbo_*` cases (clears into renderbuffers, no
  texture sampled).
- **NotSupported, 9 cases of NS**
  (`negative_api.texture.compressedtexsubimage2d_*`): `NoCompressedFormats`,
  the `compressed-formats` row: `No suitable compressed formats found` (the
  build exposes no compressed texture format).
- **NotSupported, 9 cases of XT**: 8 `clip_control.*`,
  `NoClipControlExtension` (`Required extension EXT_clip_control is not
  supported`), and `multisampled_render_to_texture.readpixels`,
  `NoMultisampledRenderToTexture` (`EXT_multisampled_render_to_texture is
  not supported at es2fMultisampledRenderToTextureTests.cpp:77`).
- **QualityWarning, 3 cases of H**: `rasterization.interpolation.basic.lines`,
  `rasterization.interpolation.projected.lines` and
  `...projected.lines_wide`, each `Interpolation was calculated using
  projected coordinateds` (dEQP's spelling). A timing/quality verdict, not
  a refusal (the checker counts it apart): dEQP accepts the result and
  notes that line varyings were interpolated in window space rather than
  perspective-correct.

F1, FB1, VA and DR pass every case; H fails none, NS and XT fail none.

## Files

`F1.console.txt`, `FB1.console.txt`, `FB2.console.txt`, `H.console.txt`,
`NS.console.txt`, `VA.console.txt`, `DR.console.txt`, `XT.console.txt`:
each row's console from `*** Booting Zephyr OS` to the image's end line, as
`board.sh` stored it (`console.raw`, CR removed, three `#` lines added).
`board.sh`'s scrub has rewritten the dotted CTS version in the `dEQP Core`
line to a documentation address (`192.0.2.1`); nothing else is changed.
`cases.tsv`: read from the eight consoles by `python3 -I tools/cts/slices.py
cases`. The raw run directories (the lossy first F1 pass among them) stay
under `records/` on the host (gitignored).
