<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-15-pi5-glmark2-04aaf6ba: glmark2's 33 scenes on the Raspberry Pi 5 through the V3D 7.1 table, off-screen

commit: 04aaf6baa61fef1b1a0e186ce1f2e5acc67548b7

Plan #379 item gm71-tex2 (items 5 and 13 of docs/notes/rpi5-deqp-glmark2.md
section 7; issue #7), the retry of gm71-tex. Run on the Raspberry Pi 5
(BCM2712 D0, V3D 7.1.10) on 2026-12-15 (UTC), with the board, its console
and its HDMI capture leased together. The results are read from the console;
the NanoKVM screenshot only confirmed the board was back at its Linux login
prompt afterwards.

## What ran, against what

- Commit: `04aaf6ba` (`04aaf6baa61fef1b1a0e186ce1f2e5acc67548b7`), the tip
  of `origin/main` when the session started, no commit on top. It contains
  `0198ce921` (the product table samples textures through the real texture
  path) and `3fd63d1ef` (the uniform stream gives the gl_FragCoord y
  transform words). The last nightly gate on main (`06f5da628`,
  2026-12-14) was green.
- Image: `driver/samples/zephyr/glmark2` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`,
  `-DGLMARK2_SRC=<GLMARK2_SRC>`); `CONFIG_GLMARK2_ARGS="--off-screen"` from
  `boards/rpi_5.conf`, so it renders into an 800x600 stand-in buffer and shows
  nothing on HDMI. Image sha256
  `4f2b726a344968cfaeb2f8bc211a0208b5769c5cdba6299183ba48a226ede791`,
  13497528 bytes; build line at boot `sample: build tree=04aaf6baa
  table=6c5b8a70`, `zephyr: af17c0c8aa2a`. `GL_RENDERER: Broadcom V3D 7.1
  (YakoGL)`.
- Commands (knob names only):
  1. `PI5_COMMON_GM=1 BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 common`
     (output below);
  2. `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> PI5_COMMON_GM=1
     tools/cts/board-stage.sh pi5 common`: built GM and GT, ran both rows
     (`TREE_IMAGE_DIR=build/common/pi5-04aaf6ba tools/board.sh pi5 tree
     tools/cts/common-tree.txt records/pi5/common-04aaf6ba`);
  3. the GM row again, alone, from the same image:
     `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> TREE_ROWS=0
     tools/cts/cts-common.sh pi5 run build/common/pi5-04aaf6ba
     records/pi5/common-04aaf6ba-gm2`. This slice is that run's record
     (`records/pi5/common-04aaf6ba-gm2/20261215-0337-GM-4f2b726a`).
- The farm leased the console to the session, so `board.sh` ran in its
  console-file mode. The session agent filled the file from the console MCP's
  `serial_read` replies through `tools/console_unescape.py --json`, every
  byte from the reboot into the image to past `glmark2: PASS`. Each reply
  was first unescaped into a staging file and appended only when its byte
  count matched the reply's.

### The dry run

```
board-stage.sh: dry run: no stale one-shot images to clear: the Pi 5 boots by tryboot, nothing is staged on its eMMC
board-stage.sh: pi5 common at 04aaf6ba (dry run: nothing is built or run)
board-stage.sh: pi5 common: GM (glmark2) is built and run (PI5_COMMON_GM=1)
board-stage.sh$ tools/cts/cts-common.sh pi5 build build/common/pi5-04aaf6ba GM GT
  GM glmark2 -b rpi_5 -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON -DGLMARK2_SRC=<GLMARK2_SRC>
  GT gl_test -b rpi_5 -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON
board-stage.sh$ env TREE_ROWS= tools/cts/cts-common.sh pi5 run build/common/pi5-04aaf6ba records/pi5/common-04aaf6ba
  -> TREE_ROWS= TREE_IMAGE_DIR=build/common/pi5-04aaf6ba tools/board.sh pi5 tree tools/cts/common-tree.txt records/pi5/common-04aaf6ba (rows: GM GT; the tally is not run: common-tally.py has no pi5 arm)
```

## Verdict, as `tools/board.sh` printed it

This slice's run (the rerun, step 3), as the run printed it and as the tree
recomputed it from the run's files:

```
board.sh pi5 GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f6308,7184003f,0f258320 back_after=536s unsupported=0
```

The record decodes as `GLMARK2 (18) seq 1: score 25352 status 1 (pass)
scenes ran 33 failed 0 unsupported 0 size 800x600 off-screen`. Tryboot at
03:38:03, score line at 03:45:01, back on Linux 536 s after the tryboot, no
reset (UTC).

The first GM row (step 2,
`records/pi5/common-04aaf6ba/20261215-0319-GM-4f2b726a`) ran the same image
to the same end (`glmark2: score 25399: 33 scenes ran, 0 failed`). Its
verdict lines are not a result of the image:

```
board.sh pi5 GM rc=4 verdict=no_record boot=tryboot row boot_verdict=complete result=none resets=0 record=absent back_after=537s
board.sh pi5 GM rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=537s
```

The first line is the run's own. `board.sh` takes `glmark2: score N:` as the
end of a pi5 glmark2 image and stops the capture about 5 s later. The
image's `yk-record:` line and `glmark2: PASS` come about 1.9 KB after the
score line, and the session agent's next append reached the file after the
capture had stopped, so the record holds no `yk-record:` line. The second
line is the tree's recomputation: `verdict_line` uses the default pi5 end
expression, which lacks the glmark2 score line that `run_tryboot` adds only
for the run itself. Step 3 put the score, `yk-record:` and `glmark2: PASS`
lines into the file in one append. That run also has one copy error, in the
counters line of entry 19 (`interleave=false` where the console said
`interleave=true`, flagged by the helper's byte count), which is why it is
not this slice.

## Scenes that did not pass

`cases.tsv` is `slices.py cases`'s reading of the console: a scene with a
frame time is `Pass`. That means the scene ran to its end, not that it drew
right. glmark2's own count is 0 failed. The scenes below ran, but a draw was
refused or the picture probe shows the frame empty. Each is named here with
its console lines. `tools/cts/pi5-refusals.py` names nothing in a glmark2
console: it reads dEQP case lines only (`0 non-pass case(s) to name`).

| scene | picture (`glmark2-picture`) | cause (console) |
|---|---|---|
| `[desktop] effect=shadow:windows=4` | all probes `000000ff`, `black yes` | `yakogl/v3d71: draw refused: table71tex: V3D 7.1: a texture's tiled copy is not 4 KiB aligned inside the V3D's 32-bit address space`, then `osal(v3d71): out of GPU memory for 1920000 bytes` and `draw refused: table71tex: V3D 7.1: out of GPU memory for a texture's tiled copy`; `glDrawArrays was not recorded (-134)`, GL error 0x502. Entry 15 (`desktop` blur) ends with 88477440 of 100134912 carve-out bytes in use (other scenes end near 14.6 MB), so entry 16 starts with 3.2 MB free |
| `[shadow] <default>` | centre `a0a0a0ff`, corners black, `black no` | `draw refused: texglue71: texture glue 7.1: compare code 0x18 is not one` (the depth-compare sampler of the shadow pass) |
| `[refract] <default>` | all probes `000000ff`, `black yes` | no refusal line and no GL error in the scene: a black picture without a named cause |
| `[conditionals]` x3, `[function]` x2, `[loop]` x3 (entries 25-32) | all probes `00000000` (alpha 0 too), `black yes`, about 100,000 FPS | `draw refused: uniform71: gl_FragCoord/gl_PointCoord y transform (contents 0x10000): the draw gives no framebuffer y transform` (logged once, at entry 25). At `04aaf6ba` the product stream (`src/v3d/fill71.rs`, `uniform71::word`) still passes `Wpos::ABSENT`; `3fd63d1ef` gave the words to `word_y`/`fill_y`, which this path does not call |

Not counted as non-pass, named for completeness:

- `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;`: all five probes `000000ff`,
  mean `0 0 1`, `black no`. This is a Laplacian edge filter, whose output is
  mostly black. No refusal; not judged without a reference picture.
- Before the first scene: `E: invalid file name!!` and `GL error 0x506 in
  glClear` (glmark2's list: `0x506 in glClear, entry 255`, the canvas set-up
  before entry 0).
- `yakogl: program N has no uniform '...'` (`ModelViewMatrix`, `NormalMap`,
  `HeightMap`, the fog uniforms): uniforms the compiled programs do not use.
- The end line `yakogl: draws refused 0` counts something other than the
  refusal lines above. That needs looking at with them.

## Files

- `GM.console.txt`: the Zephyr part of the record's `console.txt`, from the
  sample's build line to the board's hold after `glmark2: PASS`, each line
  with the UTC time `board.sh` read it. The boot loader's lines and the
  Linux boot after the reset are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GM.console.txt`
  (33 scenes and the score; value = ms a frame).
