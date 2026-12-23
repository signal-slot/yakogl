<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-pi5-glmark2-0e958d2a: glmark2's 33 scenes on the Raspberry Pi 5 through the V3D 7.1 table, off-screen

commit: 0e958d2a8c345477560f54472be2256da21b9077

Plan #379 item c7-board9 (items 5 and 13 of docs/notes/rpi5-deqp-glmark2.md
section 7; issue #7). Run on the Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on
2026-12-23 (UTC), with the board, its console and its HDMI capture leased
together. The results are read from the console; the NanoKVM screenshot only
confirmed the board was back at its Linux login prompt afterwards.

## What ran, against what

- Commit: `0e958d2a` (`0e958d2a8c345477560f54472be2256da21b9077`), a commit
  of `origin/main` whose gate.yml run on main, 51186703501
  (`workflow_dispatch`, every row), completed with conclusion `success`. It
  contains `b673db4c8`, `78b13c462`, `355651ffe`, `3fd63d1ef` and
  `d317fef42`. Built and run from it exactly, no commit on top.
- Image: `driver/samples/zephyr/glmark2` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`,
  `-DGLMARK2_SRC=<GLMARK2_SRC>`); `CONFIG_GLMARK2_ARGS="--off-screen"` from
  `boards/rpi_5.conf`, so it renders into an 800x600 stand-in buffer and shows
  nothing on HDMI. Image sha256
  `7fdee0db69b54d05ae5c75ccbf61c9b548bd0476f1daa21661a14f86f5751eb4`,
  13617016 bytes; build line at boot `sample: build tree=0e958d2a8
  table=6c5b8a70`, `zephyr: af17c0c8aa2a`. `GL_RENDERER: Broadcom V3D 7.1
  (YakoGL)`.
- Commands (knob names only):
  1. `PI5_COMMON_GM=1 BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 common`;
  2. `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> PI5_COMMON_GM=1
     tools/cts/board-stage.sh pi5 common`: built GM and GT, ran both rows
     (`TREE_IMAGE_DIR=build/common/pi5-0e958d2a tools/board.sh pi5 tree
     tools/cts/common-tree.txt records/pi5/common-0e958d2a`);
  3. the GM row again, alone, from the same image:
     `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> TREE_ROWS=0
     tools/cts/cts-common.sh pi5 run build/common/pi5-0e958d2a
     records/pi5/common-0e958d2a-gm2`. This slice is that run's record
     (`records/pi5/common-0e958d2a-gm2/20261223-0430-GM-7fdee0db`).
- The farm leased the console to the session, so `board.sh` ran in its
  console-file mode. The session agent filled the file from the console MCP's
  `serial_read` replies through `tools/console_unescape.py --json`, every
  byte from the reboot into the image to `board: holding 20 s, then the
  reset`.
- Why the rerun: in step 2's GM row the session agent copied one reply with
  one wrong figure (the `glmark2-mem: entry 11 before setup` line reads
  carve-out used 14625536 where the console said 18819840; same length, so
  the helper's byte count did not catch it). The line is a memory
  diagnostic, not a scene result, and that row's verdict is the same as this
  one's, but its console is not a faithful copy, so it is not this slice.

## Verdict, as `tools/board.sh` printed it

This slice's run (step 3):

```
board.sh pi5 GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f026d,7184003f,0f258320 back_after=538s unsupported=0
```

Step 2's GM row printed the same line with `back_after=531s`, and its
console the same `glmark2: score 621: 33 scenes ran, 0 failed, 0
unsupported (33 list entries)`.

The image's own end lines: `glmark2: score 621: 33 scenes ran, 0 failed, 0
unsupported (33 list entries)`, `glmark2: 800x600 off-screen, shown no, GPU
resets 0, GL errors recorded 4`, `glmark2: PASS`.

## Scenes that did not pass

`cases.tsv` is `slices.py cases`'s reading of the console: a scene with a
frame time is `Pass`. That means the scene ran to its end, not that it drew
right. glmark2's own count is 0 failed. The scenes below ran, but a draw was
refused or the picture probe shows the frame empty:

| scene | picture (`glmark2-picture`) | cause (console) |
|---|---|---|
| `[desktop] effect=shadow:windows=4` (entry 16) | all probes `000000ff`, `black yes` | `osal(v3d71): out of GPU memory for 1921024 bytes`, then `draw refused: table71tex: V3D 7.1: out of GPU memory for a texture's tiled copy`; `glDrawArrays was not recorded (-134)`, GL error 0x502 (glmark2's list: entry 16). Entry 15 (`desktop` blur) ends with 88513280 of 100134912 carve-out bytes in use (other scenes end near 14.6 MB), so entry 16 starts with a longest free run of 3260416 bytes |
| `[shadow] <default>` (entry 23) | centre `a0a0a0ff`, corners black, `black no` | `draw refused: texglue71: texture glue 7.1: compare code 0x18 is not one` (the depth-compare sampler of the shadow pass) |
| `[refract] <default>` (entry 24) | all probes `000000ff`, `black yes` | no refusal line and no GL error in the console, but the refusal was not absent: `count_refusal` (`src/v3d/table71.rs`) logs each reason once per log epoch, so the board printed the compare-code 0x18 refusal at entry 23 (shadow) and suppressed refract's identical one; the host harness shows refract refused for compare code 0x18 too |

Not counted as non-pass, named for completeness:

- `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;`: all five probes `000000ff`,
  mean `0 0 1`, `black no`. A Laplacian edge filter, whose output is mostly
  black. No refusal; not judged without a reference picture.
- `[conditionals]` x3, `[function]` x2, `[loop]` x3 (entries 25-32): drawn
  pictures (corner probes `2c2c2cff`..`fdfdfdff`, `black no`), no refusal.
- Before the first scene: `E: invalid file name!!` and `GL error 0x506 in
  glClear` (glmark2's list: `0x506 in glClear, entry 255`, the canvas set-up
  before entry 0).
- `yakogl: program N has no uniform '...'` (`ModelViewMatrix`, `NormalMap`,
  `HeightMap`, `FragmentLoops`, the fog uniforms): uniforms the compiled
  programs do not use.
- The end line `yakogl: draws refused 0` counts something other than the two
  refusal lines above.

## Files

- `GM.console.txt`: the Zephyr part of the record's `console.txt`, from the
  sample's build line to the board's hold after `glmark2: PASS`, each line
  with the UTC time `board.sh` read it. The boot loader's lines and the
  Linux boot after the reset are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GM.console.txt`
  (33 scenes and the score; value = ms a frame).
