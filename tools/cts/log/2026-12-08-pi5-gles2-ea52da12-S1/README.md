# Pi 5 dEQP-GLES2 image S1 (V3D 7.1) at ea52da12

Plan #430 item deqp11d (item 11 part 1 of `docs/notes/rpi5-deqp-glmark2.md`
section 7; issue #7). The image was run on the Raspberry Pi 5 (BCM2712,
V3D 7.1) on 2026-12-08, 01:46:51 to 01:54:20 UTC (board clock).

## What ran, against what

- Commit: `ea52da12` (`ea52da1295d19cf6edda814dcc15efccee12a307`, `origin/main`). All five images of this
  session (D, E, S1, S2, S3) were built from it; none carries a prediction
  commit.
- Image `S1` of `tools/cts/pi5-full-tree.txt`, row 13 (0-based),
  built with `tools/cts/pi5-deqp-images.sh` (rpi_5, stage-1 tree from
  `deps-env.sh --build --board rpi_5`, `-DYAKOGL_WERROR=ON`). Image sha256
  `60fbc74f1172e5598495692bb331d715023c21aa43b070b57600ed6d74559107`, 10857384 bytes; build stamp `V3D_BUILD=ea52da129`,
  `zephyr: af17c0c8aa2a`.
- Command: `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board>
  TREE_IMAGE_DIR=<dir> TREE_ROWS=13 RUN_BOUND=3000 tools/board.sh pi5 tree
  tools/cts/pi5-full-tree.txt <outdir>`.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 S1 rc=4 verdict=done_lossy boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=413s lost=2949
```

`done_lossy`, `lost=2949`, `record=absent` are the console file's, not the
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
v3d_deqp: build ea52da129 DONE, all passed: 2949 cases, P 2949 F 0 R 0 N 0 other 0
deqp: done: 2949 passed, 0 failed, 0 not supported, 0 warnings, complete=1
```

2949 cases in 104450 ms (the image's own time, record at the end of its
first minute or two after boot, well before the 250 s watchdog). Row time
(`back_after`): see the verdict line.

## Cause of every case that did not pass

None: the image reports no case that did not pass.

## Files

`S1.console.txt`: the copied console text above. `cases.tsv`: read from
it by `python3 -I tools/cts/slices.py cases` (non-pass cases only). The raw
run directory stays under `records/rpi5/` on the host (gitignored).
