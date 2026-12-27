<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-27-pi5-glmark2-51eb3c08: glmark2's 33 scenes on the Raspberry Pi 5 through the V3D 7.1 table, off-screen

commit: 51eb3c0816b2b11f3de31fd1d5ff9efd9e8fcb2c

Plan #610 item c-common (docs/notes/rpi5-deqp-glmark2.md section 7,
item 14; issue #7). Run on the Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on
2026-12-27 (UTC), with the board and its console leased together. The
results are read from the console; no HDMI capture was used.

## What ran, against what

- Commit: `51eb3c08` (`51eb3c0816b2b11f3de31fd1d5ff9efd9e8fcb2c`), the plan's
  commit, at which the dEQP-GLES2 rows `2026-12-27-pi5-gles2-51eb3c08-*` ran.
  Built and run from a detached checkout of it exactly, no commit on top.
- Image: `driver/samples/zephyr/glmark2` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`,
  `-DGLMARK2_SRC=<GLMARK2_SRC>`, the tree `tools/cts/deps-env.sh --build
  GLMARK2_SRC` names); `CONFIG_GLMARK2_ARGS="--off-screen"` from
  `boards/rpi_5.conf`, so it renders into an 800x600 stand-in buffer and shows
  nothing on HDMI. Image sha256
  `7c68f0fe973a6828aaa8f91b95ec2143f9c6adc05cd4bbc4a8126a2e6d526219`,
  13641600 bytes; build line at boot `sample: build tree=51eb3c081
  table=6c5b8a70`, `zephyr: af17c0c8aa2a`.
  `GL_RENDERER: Broadcom V3D 7.1 (YakoGL)`.
- Commands (knob names only):
  1. `PI5_COMMON_GM=1 BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 common`;
  2. `BOARD_CONSOLE_LOG=<file> PI5_COMMON_GM=1 tools/cts/board-stage.sh pi5
     common` (`BOARD_HOST` from the lease): built GM and GT (the images built
     a moment before with the board given back were reused, same commit and
     arguments) and ran both rows (`TREE_IMAGE_DIR=build/common/pi5-51eb3c08
     tools/board.sh pi5 tree tools/cts/common-tree.txt
     records/pi5/common-51eb3c08`). This slice is the GM row's record
     (`records/pi5/common-51eb3c08/20261227-0959-GM-7c68f0fe`).
- The farm leased the console to the session, so `board.sh` ran in its
  console-file mode. The file was filled by a raw-TCP relay that appended
  every byte of the leased console's forwarded stream to it, from before the
  reboot into the image to after the board's return to Linux.
- `throttled_before=0x0`, `throttled_after=0x0`; the staged image was removed
  and `tryboot.txt` put back (read back), as `meta.txt` says.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f025e,7184003f,01258320 back_after=549s unsupported=0
```

The image's own end lines: `glmark2: score 606: 33 scenes ran, 0 failed, 0
unsupported (33 list entries)`, `glmark2: 800x600 off-screen, shown no, GPU
resets 0, GL errors recorded 1`, `glmark2: GL errors raised 1, draws that
sampled an incomplete texture 0`, `yakogl: draws refused 0`, `glmark2: PASS`.

## Scenes and pictures

`cases.tsv` is `slices.py cases`'s reading of the console: a scene with a
frame time is `Pass`, which means the scene ran to its end. Whether it drew
is read from its `glmark2-picture:` line in `GM.console.txt`; every scene's
line says `black no`, and no `V3D 7.1` refusal, `out of GPU memory` or GL
error 0x502 appears in the console.

Against `2026-12-25-pi5-glmark2-fa70b037`: the same statuses and frame
times within a few tenths of a percent. Eight picture lines are the same to
the byte; the others differ in `crc16` and, for some, in a probe or the mean
by a few steps, as a moving scene caught at another moment does. Those that
moved most:

- `[refract] <default>`: centre probe `784c8dff` (was `6054bcff`), mean
  `24 20 32` (was `24 20 31`); corners still `000000ff`.
- `[ideas] speed=duration`: corners `111111ff`/`121212ff` (were
  `070707ff`/`080808ff`), mean `19 19 20` (was `10 9 12`); bl still
  `000000ff`.
- `[desktop] blur-radius=5...`: bl probe `f0f0f0ff` (was `edededff`).

These are values, not a judgement of the picture: whether a scene draws
right is for the look by eye (plan #610 track B).

Named for completeness, not counted as non-pass:

- `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;`: all five probes `000000ff`, mean
  `0 0 1`, `black no`. A Laplacian edge filter, whose output is mostly black;
  no refusal.
- Before the first scene: `E: invalid file name!!` and `GL error 0x506 in
  glClear` (glmark2's list: `GL error 1 of 1: 0x506 in glClear, entry 255`,
  the canvas set-up before entry 0). It is the only GL error of the run.
- `yakogl: program N has no uniform '...'`: uniforms the compiled programs
  do not use.

## Files

- `GM.console.txt`: the Zephyr part of the record's `console.txt`, from the
  sample's build line to the board's hold after `glmark2: PASS`, each line
  with the UTC time `board.sh` read it. The boot loader's lines and the
  Linux boot after the reset are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GM.console.txt`
  (the scenes and the score; value = ms a frame).
