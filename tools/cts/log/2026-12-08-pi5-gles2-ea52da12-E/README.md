# Pi 5 dEQP-GLES2 image E (V3D 7.1) at ea52da12

Plan #430 item deqp11d (item 11 part 1 of `docs/notes/rpi5-deqp-glmark2.md`
section 7; issue #7). The image was run on the Raspberry Pi 5 (BCM2712,
V3D 7.1) on 2026-12-08, 01:38:58 to 01:46:34 UTC (board clock).

## What ran, against what

- Commit: `ea52da12` (`ea52da1295d19cf6edda814dcc15efccee12a307`, `origin/main`). All five images of this
  session (D, E, S1, S2, S3) were built from it; none carries a prediction
  commit.
- Image `E` of `tools/cts/pi5-full-tree.txt`, row 2 (0-based),
  built with `tools/cts/pi5-deqp-images.sh` (rpi_5, stage-1 tree from
  `deps-env.sh --build --board rpi_5`, `-DYAKOGL_WERROR=ON`). Image sha256
  `88334eea4703fc34274086cacda145f0fc1021a23524240ffb879222b9211703`, 10857384 bytes; build stamp `V3D_BUILD=ea52da129`,
  `zephyr: af17c0c8aa2a`.
- Command: `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board>
  TREE_IMAGE_DIR=<dir> TREE_ROWS=2 RUN_BOUND=3000 tools/board.sh pi5 tree
  tools/cts/pi5-full-tree.txt <outdir>`.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 E rc=4 verdict=done_lossy boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=418s lost=453
```

`done_lossy`, `lost=453`, `record=absent` are the console file's, not the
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
v3d_deqp: build ea52da129 DONE: 453 cases, P 443 F 10 R 0 N 0 other 0
deqp: done: 443 passed, 10 failed, 0 not supported, 0 warnings, complete=1
```

453 cases in 15622 ms (the image's own time, record at the end of its
first minute or two after boot, well before the 250 s watchdog). Row time
(`back_after`): see the verdict line.

## Cause of every case that did not pass

- the ten `struct.uniform.sampler_*` cases (#439 to #448): #439 prints
  `draw refused: V3D 7.1: the table samples no texture in this build (the
  texture path is host-test only)`; the `log:` line says `9 repeats not
  printed`, so the other nine carry the same refusal. All end `Fail (draw:
  glGetError() returned GL_INVALID_OPERATION at
  glsShaderRenderCase.cpp:742)`.

## Files

`E.console.txt`: the copied console text above. `cases.tsv`: read from
it by `python3 -I tools/cts/slices.py cases` (non-pass cases only). The raw
run directory stays under `records/rpi5/` on the host (gitignored).
