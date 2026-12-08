# Pi 5 dEQP-GLES2 image D (V3D 7.1) at ea52da12

Plan #430 item deqp11d (item 11 part 1 of `docs/notes/rpi5-deqp-glmark2.md`
section 7; issue #7). The image was run on the Raspberry Pi 5 (BCM2712,
V3D 7.1) on 2026-12-08, 01:30:50 to 01:38:24 UTC (board clock).

## What ran, against what

- Commit: `ea52da12` (`ea52da1295d19cf6edda814dcc15efccee12a307`, `origin/main`). All five images of this
  session (D, E, S1, S2, S3) were built from it; none carries a prediction
  commit.
- Image `D` of `tools/cts/pi5-full-tree.txt`, row 1 (0-based),
  built with `tools/cts/pi5-deqp-images.sh` (rpi_5, stage-1 tree from
  `deps-env.sh --build --board rpi_5`, `-DYAKOGL_WERROR=ON`). Image sha256
  `bad67ddbd805c4177a5d5bd370502febdda9230408d6383f8e81aa7ad1b30763`, 10861480 bytes; build stamp `V3D_BUILD=ea52da129`,
  `zephyr: af17c0c8aa2a`.
- Command: `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board>
  TREE_IMAGE_DIR=<dir> TREE_ROWS=1 RUN_BOUND=3000 tools/board.sh pi5 tree
  tools/cts/pi5-full-tree.txt <outdir>`.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 D rc=4 verdict=done_lossy boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=417s lost=304
```

`done_lossy`, `lost=305`, `record=absent` are the console file's, not the
board's: the leased console's bridge takes one client, so `board.sh` ran in
its file mode and the file was filled by hand from the console's MCP
`serial_read` / `serial_expect`. The image prints about 0.3 KB for each
passing case and a 115200 baud console of this run is far beyond what a
session can copy by hand (the five images are some 6 MB), so the file holds
only the text that was read and copied: the case blocks of every case that
did not pass, and the end of the run (the totals, the image's own
`v3d_deqp: build ea52da129 DONE` line). The slice is therefore
`listed=notpass`: `cases.tsv` names the cases that did not pass and an
empty one means that the image's own `deqp: done:` line reports no failure.
No board step failed: `resets=0`, the board came back to Linux, the staged
image was removed and `tryboot.txt` put back.

## The image's own end line and totals

```
v3d_deqp: build ea52da129 DONE: 305 cases, P 298 F 7 R 0 N 0 other 0
deqp: done: 298 passed, 7 failed, 0 not supported, 0 warnings, complete=1
```

305 cases in 10550 ms (the image's own time, record at the end of its
first minute or two after boot, well before the 250 s watchdog). Row time
(`back_after`): see the verdict line.

## Cause of every case that did not pass

- `builtin_variable.fragcoord_xyz` (#7) and `builtin_variable.pointcoord`
  (#25): the console's own refusal line for each is `yakogl/v3d71: draw
  refused: uniform71: gl_FragCoord/gl_PointCoord y transform (contents
  0x10000 / 0x10002) is not given on 7.1 yet`; the draw is not recorded
  (-134) and glGetError returns GL_INVALID_OPERATION. This is the
  gl_FragCoord/gl_PointCoord y transform, as predicted.
- `discard.basic_texture`, `discard.dynamic_loop_texture`,
  `discard.function_static_loop_texture`, `discard.function_texture`,
  `discard.static_loop_texture` (#78, #83, #91, #93, #98): the first prints
  `draw refused: V3D 7.1: the table samples no texture in this build (the
  texture path is host-test only)`; the image's `log:` line says `4 repeats
  not printed`, so the other four carry the same refusal without a line of
  their own. All five end `Fail (draw: glGetError() returned
  GL_INVALID_OPERATION at glsShaderRenderCase.cpp:742)`.

## Files

`D.console.txt`: the copied console text above. `cases.tsv`: read from
it by `python3 -I tools/cts/slices.py cases` (non-pass cases only). The raw
run directory stays under `records/rpi5/` on the host (gitignored).
