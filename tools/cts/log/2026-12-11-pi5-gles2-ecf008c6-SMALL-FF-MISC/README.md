# Pi 5 dEQP-GLES2 images SMALL, FF and MISC (V3D 7.1) at ecf008c6

Plan #379 item deqp10c (item 10 of `docs/notes/rpi5-deqp-glmark2.md`
section 7, slice form; issue #7). The three images ran on the Raspberry Pi 5
itself (BCM2712 D0, V3D 7.1.10) on 2026-12-11, 15:28:48 to 15:51:52 UTC
(host clock of the session; `tools/board.sh`'s `started=` / `ended=`).

## What ran, against what

- Commit: `ecf008c6` (`ecf008c6436c4059abc1a50b0ab717119f79419f`,
  `origin/main` when the session started). All three images were built from
  it; none carries a prediction commit.
- Images `FF`, `MISC` and `SMALL` of `tools/cts/pi5-full-tree.txt`
  (rows 6, 9 and 19, 0-based), built with `tools/cts/pi5-deqp-images.sh`
  (rpi_5, stage-1 tree from `tools/cts/deps-env.sh --build --board rpi_5
  DEQP_WORK`, `-DYAKOGL_WERROR=ON`, `DEQP_MODULE` gles2). Build stamp of each
  image `V3D_BUILD=ecf008c64`, `zephyr: af17c0c8aa2a`; each 10861480 bytes.

| image | sha256 |
|---|---|
| FF | `7f9579d4b2f1b44e05c079606da61e9f823e44b2fda78e36e1321e48cf2a70fa` |
| MISC | `872927c085b091b9bacb52e524a1afc90df2d870e6cd42b1c25159710fb3fd30` |
| SMALL | `c939f19e01b9fa50df692cf81d96d83b7b30dd8d783f0fa691b7f232271f1783` |

- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=6,9,19
  RUN_BOUND=3000 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt
  <outdir>`. One tryboot per image; the board returned to Linux by itself
  after each (the image's PM watchdog, ~250 s after boot).
- Console: the farm's console lease held the serial bridge, so `board.sh` ran
  in its file mode. After each reboot the session waited for `Booting Zephyr
  OS` on the leased console, then appended every byte from that line to the
  image's end line (`v3d_deqp: build ... DONE`) through
  `tools/console_unescape.py --json --since <offset>`, contiguously (no gap).
  The consoles here are therefore whole: every case of the three images has
  its result line, and the slice is `listed=all`.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 FF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=417s
board.sh pi5 MISC rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=417s
board.sh pi5 SMALL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=426s
```

`record=absent` is expected: the dEQP image prints no `yk-record` line.
`resets=0` on every row; the tree exited 0. `get_throttled` read `0x0` before
and after each row; each row's staged image was removed and `tryboot.txt` put
back (read back by `board.sh`).

## The images' own end lines

```
v3d_deqp: build ecf008c64 DONE, none failed: 5 cases, P 2 F 0 R 0 N 0 other 3
v3d_deqp: build ecf008c64 DONE, none failed: 60 cases, P 44 F 0 R 0 N 16 other 0
v3d_deqp: build ecf008c64 DONE: 227 cases, P 221 F 6 R 0 N 0 other 0
```

(FF, MISC, SMALL in that order.) Every image: `osal(v3d71): ... failed 0;
MMU faults 0; recoveries 0; ... hung: none`. FF's 5 cases took 165630 ms in
the image; MISC's 60 took 1995 ms; SMALL's 227 took 8226 ms.

## Cause of every case that did not pass

- **Fail, 6 cases of SMALL**: `depth_range.compare.{half_to_half,
  one_to_one, zero_to_zero}` and `depth_range.write.{half_to_half,
  one_to_one, zero_to_zero}`. The console's refusal line is `yakogl/v3d71:
  draw refused: draw71: V3D 7.1: a depth range whose Z scale is under 0.01
  (it needs the no-guardband clipper packet)` (printed once, the image's
  `log:` line counts the 5 repeats), then `glDrawElements was not recorded
  (-134)` and `GL error 0x502`. This is `Refusal71::DepthScaleTooSmall`,
  returned at `src/v3d/draw71.rs:1503-1504` (message at line 565): a
  `glDepthRangef(n, f)` with `n == f` gives Z scale 0, which 7.1 draws only
  with the no-guardband clipper packet the table does not write yet. It is
  the `depth-scale` row of `tools/cts/pi5-family-refusals.txt`.
- **NotSupported, 16 cases of MISC**: every `multisample.*` case, `No
  multisample buffers`: the platform offers no multisample config. dEQP's own
  verdict, not a driver refusal; the `multisample` row of
  `pi5-family-refusals.txt`.
- **CompatibilityWarning, 3 cases of FF**: `flush_finish.finish`,
  `finish_wait` and `flush`, `Suspicious performance behavior`. A timing
  verdict, not a refusal and not a Fail: the V3D 7.1 OSAL submits
  synchronously (a second submit finishes the first,
  `src/osal/zephyr_v3d71.c:45-46`), which is the likely reason dEQP sees no
  difference between flushing and waiting (not proven by this run), and the
  cases' heavy draws make 25 render jobs
  take about 1200 ms each (`osal(v3d71): job N render took 1200 ms (slow;
  past 1000 ms)`). `flush_finish.flush_wait` and `wait` pass. The same three
  warnings as the deqp10b run of 2026-12-05.

No other case did not pass. No refusal outside `pi5-family-refusals.txt`'s
list appeared.

## Files

`SMALL.console.txt`, `FF.console.txt`, `MISC.console.txt`: each row's
console from `Booting Zephyr OS` to the image's end line, as `board.sh`
stored it (`console.raw`, CR removed, three `#` lines added). `board.sh`'s
scrub has rewritten the dotted CTS version in the `dEQP Core` line to a
documentation address (`192.0.2.1`); nothing else is changed. `cases.tsv`:
read from the three consoles by `python3 -I tools/cts/slices.py cases`
(292 cases). The raw run directories stay under `records/rpi5/` on the host
(gitignored).
